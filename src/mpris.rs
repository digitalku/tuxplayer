//! MPRIS: antarmuka D-Bus standar untuk pemutar media di Linux.
//!
//! Dengan ini TuxPlayer muncul di panel media GNOME, bisa dikontrol tombol
//! media di keyboard, dan oleh alat seperti `playerctl`. Spesifikasi:
//! <https://specifications.freedesktop.org/mpris-spec/latest/>
//!
//! Modul ini hanya mengurus D-Bus. Isinya (status, metadata, perintah)
//! datang dari [`Provider`], yang diimplementasikan oleh jendela.

use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::time::Duration;

use gtk::gio;
use gtk::glib::{self, Variant};
use gtk::prelude::*;

const BUS_NAME: &str = "org.mpris.MediaPlayer2.tuxplayer";
const OBJECT_PATH: &str = "/org/mpris/MediaPlayer2";
const ROOT_IFACE: &str = "org.mpris.MediaPlayer2";
const PLAYER_IFACE: &str = "org.mpris.MediaPlayer2.Player";
/// Dipakai saat belum ada media (nilai khusus dari spesifikasi MPRIS).
const NO_TRACK: &str = "/org/mpris/MediaPlayer2/TrackList/NoTrack";

const INTROSPECTION_XML: &str = r#"
<node>
  <interface name="org.mpris.MediaPlayer2">
    <method name="Raise"/>
    <method name="Quit"/>
    <property name="CanQuit" type="b" access="read"/>
    <property name="CanRaise" type="b" access="read"/>
    <property name="HasTrackList" type="b" access="read"/>
    <property name="Identity" type="s" access="read"/>
    <property name="DesktopEntry" type="s" access="read"/>
    <property name="SupportedUriSchemes" type="as" access="read"/>
    <property name="SupportedMimeTypes" type="as" access="read"/>
  </interface>
  <interface name="org.mpris.MediaPlayer2.Player">
    <method name="Next"/>
    <method name="Previous"/>
    <method name="Pause"/>
    <method name="PlayPause"/>
    <method name="Stop"/>
    <method name="Play"/>
    <method name="Seek"><arg direction="in" name="Offset" type="x"/></method>
    <method name="SetPosition">
      <arg direction="in" name="TrackId" type="o"/>
      <arg direction="in" name="Position" type="x"/>
    </method>
    <method name="OpenUri"><arg direction="in" name="Uri" type="s"/></method>
    <signal name="Seeked"><arg name="Position" type="x"/></signal>
    <property name="PlaybackStatus" type="s" access="read"/>
    <property name="Rate" type="d" access="readwrite"/>
    <property name="Metadata" type="a{sv}" access="read"/>
    <property name="Volume" type="d" access="readwrite"/>
    <property name="Position" type="x" access="read"/>
    <property name="MinimumRate" type="d" access="read"/>
    <property name="MaximumRate" type="d" access="read"/>
    <property name="CanGoNext" type="b" access="read"/>
    <property name="CanGoPrevious" type="b" access="read"/>
    <property name="CanPlay" type="b" access="read"/>
    <property name="CanPause" type="b" access="read"/>
    <property name="CanSeek" type="b" access="read"/>
    <property name="CanControl" type="b" access="read"/>
  </interface>
</node>
"#;

/// Perintah dari luar (panel GNOME, tombol media, `playerctl`).
#[derive(Debug)]
pub enum Command {
    Play,
    Pause,
    PlayPause,
    Stop,
    /// Maju/mundur relatif (negatif = mundur).
    SeekBy(i64),
    SetPosition(Duration),
    OpenUri(String),
    SetVolume(f64),
    Raise,
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Playing,
    Paused,
    Stopped,
}

impl Status {
    fn as_str(self) -> &'static str {
        match self {
            Status::Playing => "Playing",
            Status::Paused => "Paused",
            Status::Stopped => "Stopped",
        }
    }
}

/// Keadaan player yang dilaporkan lewat MPRIS. Posisi tidak termasuk:
/// itu dibaca langsung lewat [`Provider::position`] karena terus berubah.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub status: Status,
    /// Naik setiap kali berkas baru dibuka (untuk `mpris:trackid`).
    pub track_number: u32,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub url: Option<String>,
    pub length: Option<Duration>,
    /// 0.0–1.0
    pub volume: f64,
    pub can_play: bool,
    pub can_seek: bool,
}

impl Snapshot {
    fn track_id(&self) -> String {
        if self.can_play {
            format!("/io/github/tuxplayer/TuxPlayer/Track/{}", self.track_number)
        } else {
            NO_TRACK.to_owned()
        }
    }
}

pub trait Provider {
    fn snapshot(&self) -> Snapshot;
    fn position(&self) -> Option<Duration>;
    fn command(&self, command: Command);
}

struct Inner {
    provider: Weak<dyn Provider>,
    desktop_entry: String,
    connection: RefCell<Option<gio::DBusConnection>>,
    registrations: RefCell<Vec<gio::RegistrationId>>,
    owner_id: RefCell<Option<gio::OwnerId>>,
    /// Snapshot terakhir yang sudah diumumkan, untuk mengirim hanya
    /// properti yang berubah.
    last: RefCell<Option<Snapshot>>,
}

pub struct Mpris {
    inner: Rc<Inner>,
}

impl Mpris {
    /// Daftarkan TuxPlayer di session bus. Kegagalan (mis. tanpa D-Bus)
    /// hanya dicatat: player tetap jalan tanpa MPRIS.
    pub fn new(provider: Weak<dyn Provider>, desktop_entry: &str) -> Self {
        let inner = Rc::new(Inner {
            provider,
            desktop_entry: desktop_entry.to_owned(),
            connection: RefCell::default(),
            registrations: RefCell::default(),
            owner_id: RefCell::default(),
            last: RefCell::default(),
        });

        let weak = Rc::downgrade(&inner);
        let owner_id = gio::bus_own_name(
            gio::BusType::Session,
            BUS_NAME,
            gio::BusNameOwnerFlags::DO_NOT_QUEUE,
            move |connection, _| {
                if let Some(inner) = weak.upgrade()
                    && let Err(err) = register(&inner, &connection)
                {
                    eprintln!("TuxPlayer: MPRIS gagal didaftarkan: {err}");
                }
            },
            |_, _| {},
            |_, name| eprintln!("TuxPlayer: nama D-Bus {name} tidak didapat, MPRIS nonaktif"),
        );
        inner.owner_id.replace(Some(owner_id));

        Self { inner }
    }

    /// Umumkan properti yang berubah (status, metadata, volume, ...).
    pub fn update(&self) {
        let Some(provider) = self.inner.provider.upgrade() else {
            return;
        };
        let now = provider.snapshot();
        let previous = self.inner.last.replace(Some(now.clone()));
        if previous.as_ref() == Some(&now) {
            return;
        }

        let changed = glib::VariantDict::new(None);
        let differs = |f: fn(&Snapshot) -> Variant| {
            previous.as_ref().is_none_or(|p| f(p) != f(&now))
        };
        for (name, getter) in PLAYER_CHANGEABLE {
            if differs(*getter) {
                changed.insert_value(name, &getter(&now));
            }
        }
        self.inner.emit(
            "org.freedesktop.DBus.Properties",
            "PropertiesChanged",
            &Variant::tuple_from_iter([
                PLAYER_IFACE.to_variant(),
                changed.end(),
                Vec::<String>::new().to_variant(),
            ]),
        );
    }

    /// Beri tahu bahwa posisi melompat (bukan karena diputar biasa).
    pub fn seeked(&self, position: Duration) {
        self.inner.emit(
            PLAYER_IFACE,
            "Seeked",
            &Variant::tuple_from_iter([micros(position).to_variant()]),
        );
    }
}

impl Drop for Mpris {
    fn drop(&mut self) {
        if let Some(connection) = self.inner.connection.take() {
            for id in self.inner.registrations.take() {
                let _ = connection.unregister_object(id);
            }
        }
        if let Some(owner_id) = self.inner.owner_id.take() {
            gio::bus_unown_name(owner_id);
        }
    }
}

impl Inner {
    fn emit(&self, interface: &str, signal: &str, parameters: &Variant) {
        if let Some(connection) = self.connection.borrow().as_ref() {
            let _ = connection.emit_signal(None, OBJECT_PATH, interface, signal, Some(parameters));
        }
    }
}

/// Properti interface Player yang bisa berubah, dengan cara membacanya.
type Getter = fn(&Snapshot) -> Variant;
const PLAYER_CHANGEABLE: &[(&str, Getter)] = &[
    ("PlaybackStatus", |s| s.status.as_str().to_variant()),
    ("Metadata", metadata),
    ("Volume", |s| s.volume.to_variant()),
    ("CanPlay", |s| s.can_play.to_variant()),
    ("CanPause", |s| s.can_play.to_variant()),
    ("CanSeek", |s| s.can_seek.to_variant()),
];

fn metadata(s: &Snapshot) -> Variant {
    let dict = glib::VariantDict::new(None);
    let track_id = glib::variant::ObjectPath::try_from(s.track_id())
        .unwrap_or_else(|_| glib::variant::ObjectPath::try_from(NO_TRACK).unwrap());
    dict.insert_value("mpris:trackid", &track_id.to_variant());
    if let Some(length) = s.length {
        dict.insert_value("mpris:length", &micros(length).to_variant());
    }
    if let Some(title) = &s.title {
        dict.insert_value("xesam:title", &title.to_variant());
    }
    if let Some(artist) = &s.artist {
        dict.insert_value("xesam:artist", &vec![artist.clone()].to_variant());
    }
    if let Some(url) = &s.url {
        dict.insert_value("xesam:url", &url.to_variant());
    }
    dict.end()
}

fn micros(d: Duration) -> i64 {
    i64::try_from(d.as_micros()).unwrap_or(i64::MAX)
}

fn register(inner: &Rc<Inner>, connection: &gio::DBusConnection) -> Result<(), glib::Error> {
    let node = gio::DBusNodeInfo::for_xml(INTROSPECTION_XML)?;
    let mut ids = Vec::new();

    for iface in [ROOT_IFACE, PLAYER_IFACE] {
        let info = node
            .lookup_interface(iface)
            .expect("interface ada di XML introspeksi");

        let weak = Rc::downgrade(inner);
        let weak_get = weak.clone();
        let weak_set = weak.clone();
        let id = connection
            .register_object(OBJECT_PATH, &info)
            .method_call(move |_, _, _, _, method, params, invocation| {
                let provider = weak.upgrade().and_then(|i| i.provider.upgrade());
                match provider.map(|p| handle_method(&*p, method, &params)) {
                    Some(Ok(())) => invocation.return_value(None),
                    Some(Err(message)) => {
                        invocation.return_dbus_error("org.freedesktop.DBus.Error.InvalidArgs", &message)
                    }
                    None => invocation
                        .return_dbus_error("org.freedesktop.DBus.Error.Failed", "TuxPlayer sedang ditutup"),
                }
            })
            .property(move |_, _, _, iface, name| {
                let Some(inner) = weak_get.upgrade() else {
                    return false.to_variant();
                };
                get_property(&inner, iface, name)
            })
            .set_property(move |_, _, _, _, name, value| {
                let provider = weak_set.upgrade().and_then(|i| i.provider.upgrade());
                match (name, provider) {
                    ("Volume", Some(p)) => {
                        if let Some(volume) = value.get::<f64>() {
                            p.command(Command::SetVolume(volume.clamp(0.0, 1.0)));
                        }
                        true
                    }
                    // Kecepatan putar belum didukung: hanya 1.0.
                    ("Rate", _) => true,
                    _ => false,
                }
            })
            .build()?;
        ids.push(id);
    }

    inner.registrations.replace(ids);
    inner.connection.replace(Some(connection.clone()));
    Ok(())
}

fn handle_method(provider: &dyn Provider, method: &str, params: &Variant) -> Result<(), String> {
    let command = match method {
        "Raise" => Command::Raise,
        "Quit" => Command::Quit,
        "Play" => Command::Play,
        "Pause" => Command::Pause,
        "PlayPause" => Command::PlayPause,
        "Stop" => Command::Stop,
        // Belum ada playlist.
        "Next" | "Previous" => return Ok(()),
        "Seek" => {
            let offset = params.child_value(0).get::<i64>().ok_or("Offset tidak valid")?;
            Command::SeekBy(offset)
        }
        "SetPosition" => {
            let track = params
                .child_value(0)
                .get::<glib::variant::ObjectPath>()
                .ok_or("TrackId tidak valid")?;
            let position = params.child_value(1).get::<i64>().ok_or("Position tidak valid")?;
            // Sesuai spesifikasi: abaikan kalau bukan track saat ini atau
            // posisinya negatif.
            if track.as_str() != provider.snapshot().track_id() || position < 0 {
                return Ok(());
            }
            Command::SetPosition(Duration::from_micros(position as u64))
        }
        "OpenUri" => {
            let uri = params.child_value(0).get::<String>().ok_or("Uri tidak valid")?;
            Command::OpenUri(uri)
        }
        other => return Err(format!("Metode tidak dikenal: {other}")),
    };
    provider.command(command);
    Ok(())
}

fn get_property(inner: &Inner, iface: &str, name: &str) -> Variant {
    if iface == ROOT_IFACE {
        return match name {
            "CanQuit" | "CanRaise" => true.to_variant(),
            "HasTrackList" => false.to_variant(),
            "Identity" => "TuxPlayer".to_variant(),
            "DesktopEntry" => inner.desktop_entry.to_variant(),
            "SupportedUriSchemes" => vec!["file", "http", "https"].to_variant(),
            "SupportedMimeTypes" => SUPPORTED_MIME_TYPES.to_vec().to_variant(),
            _ => false.to_variant(),
        };
    }

    let Some(provider) = inner.provider.upgrade() else {
        return false.to_variant();
    };
    let snapshot = provider.snapshot();
    match name {
        "Position" => micros(provider.position().unwrap_or_default()).to_variant(),
        "Rate" | "MinimumRate" | "MaximumRate" => 1.0f64.to_variant(),
        "CanGoNext" | "CanGoPrevious" => false.to_variant(),
        "CanControl" => true.to_variant(),
        _ => PLAYER_CHANGEABLE
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, getter)| getter(&snapshot))
            .unwrap_or_else(|| false.to_variant()),
    }
}

const SUPPORTED_MIME_TYPES: &[&str] = &[
    "audio/mpeg",
    "audio/flac",
    "audio/ogg",
    "audio/x-vorbis+ogg",
    "audio/opus",
    "audio/x-wav",
    "audio/aac",
    "audio/mp4",
    "video/mp4",
    "video/x-matroska",
    "video/webm",
    "video/ogg",
    "video/quicktime",
    "video/x-msvideo",
];
