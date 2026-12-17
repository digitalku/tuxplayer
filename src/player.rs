//! Pembungkus tipis di atas GStreamer `playbin`.
//!
//! Video digambar oleh elemen `gtk4paintablesink`, yang menyediakan
//! `gdk::Paintable` untuk ditaruh di `gtk::Picture`.
//!
//! ## Ganti track dengan aman
//!
//! Di `playbin` (GStreamer 1.28), mengganti track audio/subtitle lalu seek
//! bisa membuat pipeline macet (deadlock antara `input-selector` dan
//! `textoverlay`/sink yang sedang menahan data):
//! - saat dijeda: seek apa pun setelah ganti track selalu macet;
//! - saat diputar: seek yang terlalu cepat setelah ganti track bisa macet.
//!
//! Karena itu ganti track saat dijeda diantrekan dan baru diterapkan saat
//! video diputar lagi, dan seek dalam `SWITCH_SETTLE` setelah ganti track
//! ditunda sampai jeda itu lewat.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use gst::prelude::*;
use gtk::{gdk, glib};

/// Waktu tunggu setelah ganti track sebelum seek aman dilakukan.
const SWITCH_SETTLE: Duration = Duration::from_millis(600);

/// Font subtitle teks (.srt, .vtt, subtitle teks di MKV). Tanpa ini
/// `textoverlay` jatuh ke font bawaan fontconfig yang serif. Keluarga font
/// berurutan sebagai cadangan: Cantarell ada di runtime Flatpak GNOME, Noto
/// Sans di kebanyakan distro. Ukurannya ikut diskalakan dengan lebar video
/// (`auto-resize` di `textoverlay`), jadi angka ini relatif, bukan piksel.
/// Subtitle .ass/.ssa tidak terpengaruh: gayanya dari berkasnya sendiri.
const SUBTITLE_FONT: &str = "Cantarell, Noto Sans, Sans Bold 16";

/// Kejadian dari GStreamer bus yang perlu diketahui UI.
#[derive(Debug)]
pub enum PlayerEvent {
    /// State `playbin` berubah (Playing, Paused, ...).
    StateChanged(gst::State),
    /// Media selesai di-preroll atau durasinya berubah: saatnya membaca
    /// durasi, jumlah stream, dan daftar track.
    MediaReady,
    /// Media sampai di akhir.
    EndOfStream,
    /// Metadata baru (judul, artis). `global = false` berarti tag milik
    /// satu stream saja, misalnya nama track "English" di dalam MKV.
    Tags {
        title: Option<String>,
        artist: Option<String>,
        global: bool,
    },
    Error(String),
}

/// Posisi dan status putar yang dipulihkan setelah pipeline dimuat ulang
/// (mis. saat subtitle eksternal dipasang).
#[derive(Clone, Copy)]
struct Restore {
    position: Duration,
    resume_playing: bool,
}

/// State yang juga dipakai oleh bus watch dan timer.
#[derive(Default)]
struct Shared {
    restore: Cell<Option<Restore>>,
    /// Pilihan track yang menunggu video diputar.
    pending_audio: Cell<Option<i32>>,
    pending_text: Cell<Option<Option<i32>>>,
    last_switch: Cell<Option<Instant>>,
    deferred_seek: RefCell<Option<glib::SourceId>>,
    /// Kecepatan putar selain 1×. Disimpan di sini karena setiap seek
    /// membawa kecepatannya sendiri: seek tanpa `rate` kembali ke 1×.
    rate: Cell<Option<f64>>,
}

impl Shared {
    fn cancel_deferred_seek(&self) {
        if let Some(source) = self.deferred_seek.take() {
            source.remove();
        }
    }

    fn rate(&self) -> f64 {
        self.rate.get().unwrap_or(1.0)
    }

    /// Dipanggil juga saat pipeline dimuat ulang untuk subtitle eksternal:
    /// kecepatan putar sengaja tidak ikut di-reset di sini.
    fn reset(&self) {
        self.restore.set(None);
        self.pending_audio.set(None);
        self.pending_text.set(None);
        self.last_switch.set(None);
        self.cancel_deferred_seek();
    }
}

pub struct Player {
    playbin: gst::Element,
    paintable: gdk::Paintable,
    bus_watch: RefCell<Option<gst::bus::BusWatchGuard>>,
    shared: Rc<Shared>,
}

impl Player {
    pub fn new() -> Result<Self> {
        let (video_sink, paintable) = make_video_sink()?;
        let playbin = make_playbin(&video_sink)?;
        playbin.set_property("subtitle-font-desc", SUBTITLE_FONT);

        // Supaya suara tidak berubah nada saat diputar lebih cepat/lambat.
        if let Ok(scaletempo) = gst::ElementFactory::make("scaletempo").build() {
            playbin.set_property("audio-filter", &scaletempo);
        }

        Ok(Self {
            playbin,
            paintable,
            bus_watch: RefCell::new(None),
            shared: Rc::default(),
        })
    }

    /// Paintable berisi frame video, untuk `gtk::Picture`.
    pub fn paintable(&self) -> &gdk::Paintable {
        &self.paintable
    }

    /// Daftarkan penerima kejadian. Callback dijalankan di thread utama GTK.
    pub fn connect_events(&self, callback: impl Fn(PlayerEvent) + 'static) {
        let bus = self.playbin.bus().expect("playbin always has a bus");
        let playbin = self.playbin.downgrade();
        let shared = self.shared.clone();

        let guard = bus
            .add_watch_local(move |_, msg| {
                use gst::MessageView;

                let Some(playbin) = playbin.upgrade() else {
                    return glib::ControlFlow::Break;
                };
                let from_playbin = msg.src() == Some(playbin.upcast_ref::<gst::Object>());

                match msg.view() {
                    MessageView::Eos(_) => callback(PlayerEvent::EndOfStream),
                    MessageView::Error(err) => {
                        let mut text = err.error().to_string();
                        if let Some(debug) = err.debug() {
                            text.push_str(&format!("\n{debug}"));
                        }
                        callback(PlayerEvent::Error(text));
                    }
                    MessageView::StateChanged(s) if from_playbin => {
                        if s.current() == gst::State::Playing {
                            apply_pending_tracks(&playbin, &shared);
                        }
                        callback(PlayerEvent::StateChanged(s.current()));
                    }
                    MessageView::AsyncDone(_) => {
                        // Pipeline baru dimuat ulang: kembali ke posisi semula.
                        if let Some(r) = shared.restore.take() {
                            seek_now(&playbin, r.position, true, shared.rate());
                            if r.resume_playing {
                                let _ = playbin.set_state(gst::State::Playing);
                            }
                        }
                        callback(PlayerEvent::MediaReady);
                    }
                    MessageView::DurationChanged(_) => callback(PlayerEvent::MediaReady),
                    MessageView::Tag(tag) => {
                        let tags = tag.tags();
                        let title = tags.get::<gst::tags::Title>().map(|v| v.get().to_owned());
                        let artist = tags.get::<gst::tags::Artist>().map(|v| v.get().to_owned());
                        let global = tags.scope() == gst::TagScope::Global;
                        if title.is_some() || artist.is_some() {
                            callback(PlayerEvent::Tags {
                                title,
                                artist,
                                global,
                            });
                        }
                    }
                    _ => {}
                }
                glib::ControlFlow::Continue
            })
            .expect("a bus can only have one watch");

        self.bus_watch.replace(Some(guard));
    }

    /// Ganti media dan langsung putar, opsional dengan subtitle eksternal.
    pub fn open_uri(&self, uri: &str, subtitle_uri: Option<&str>) {
        self.shared.reset();
        self.shared.rate.set(None);
        let _ = self.playbin.set_state(gst::State::Null);
        self.playbin.set_property("uri", uri);
        // Selalu diset (juga ke None) supaya subtitle berkas sebelumnya
        // tidak ikut terbawa.
        self.playbin.set_property("suburi", subtitle_uri);
        set_flag(&self.playbin, "text", true);
        self.play();
    }

    /// Pasang subtitle eksternal (.srt, .ass, ...). `playbin` hanya membaca
    /// `suburi` saat dimuat, jadi pipeline dimuat ulang lalu kembali ke
    /// posisi dan status putar semula.
    pub fn set_subtitle_uri(&self, uri: &str) {
        let restore = Restore {
            position: self.position().unwrap_or_default(),
            resume_playing: self.is_playing(),
        };
        self.shared.reset();
        let _ = self.playbin.set_state(gst::State::Ready);
        self.playbin.set_property("suburi", uri);
        set_flag(&self.playbin, "text", true);
        self.shared.restore.set(Some(restore));
        self.pause();
    }

    // ── Track audio & subtitle ───────────────────────────────────────

    /// Tag (bahasa, judul, codec) tiap track audio, urut sesuai indeks.
    pub fn audio_tracks(&self) -> Vec<Option<gst::TagList>> {
        self.stream_tags("n-audio", "get-audio-tags")
    }

    /// Tag tiap track subtitle. Urutannya tidak dijamin: subtitle eksternal
    /// bisa ada di mana saja (lihat `tracks::external_track_index`).
    pub fn text_tracks(&self) -> Vec<Option<gst::TagList>> {
        self.stream_tags("n-text", "get-text-tags")
    }

    fn stream_tags(&self, count_property: &str, signal: &str) -> Vec<Option<gst::TagList>> {
        let count = self.playbin.property::<i32>(count_property);
        (0..count)
            .map(|i| self.playbin.emit_by_name::<Option<gst::TagList>>(signal, &[&i]))
            .collect()
    }

    /// Track audio terpilih (termasuk yang masih antre).
    pub fn current_audio(&self) -> i32 {
        self.shared
            .pending_audio
            .get()
            .unwrap_or_else(|| self.playbin.property::<i32>("current-audio"))
    }

    pub fn set_current_audio(&self, index: i32) {
        if self.is_steadily_playing() {
            self.playbin.set_property("current-audio", index);
            self.shared.last_switch.set(Some(Instant::now()));
        } else {
            self.shared.pending_audio.set(Some(index));
        }
    }

    /// Track subtitle terpilih (termasuk yang masih antre). `None` = mati.
    pub fn current_text(&self) -> Option<i32> {
        self.shared.pending_text.get().unwrap_or_else(|| {
            let index = self.playbin.property::<i32>("current-text");
            (flag(&self.playbin, "text") && index >= 0).then_some(index)
        })
    }

    pub fn set_current_text(&self, index: Option<i32>) {
        if self.is_steadily_playing() {
            apply_text(&self.playbin, index);
            self.shared.last_switch.set(Some(Instant::now()));
        } else {
            self.shared.pending_text.set(Some(index));
        }
    }

    // ── Kontrol putar ────────────────────────────────────────────────

    pub fn play(&self) {
        let _ = self.playbin.set_state(gst::State::Playing);
    }

    pub fn pause(&self) {
        let _ = self.playbin.set_state(gst::State::Paused);
    }

    pub fn stop(&self) {
        self.shared.cancel_deferred_seek();
        let _ = self.playbin.set_state(gst::State::Null);
    }

    /// State yang sedang dituju (bukan yang sudah tercapai), supaya tombol
    /// play/pause tidak "telat" saat media masih buffering.
    pub fn is_playing(&self) -> bool {
        let (_, current, pending) = self.playbin.state(gst::ClockTime::ZERO);
        let target = if pending == gst::State::VoidPending {
            current
        } else {
            pending
        };
        target == gst::State::Playing
    }

    /// Sudah benar-benar Playing dan tidak sedang berganti state.
    fn is_steadily_playing(&self) -> bool {
        let (_, current, pending) = self.playbin.state(gst::ClockTime::ZERO);
        current == gst::State::Playing && pending == gst::State::VoidPending
    }

    pub fn toggle(&self) {
        if self.is_playing() {
            self.pause();
        } else {
            self.play();
        }
    }

    pub fn position(&self) -> Option<Duration> {
        self.playbin
            .query_position::<gst::ClockTime>()
            .map(|t| Duration::from_nanos(t.nseconds()))
    }

    pub fn duration(&self) -> Option<Duration> {
        self.playbin
            .query_duration::<gst::ClockTime>()
            .map(|t| Duration::from_nanos(t.nseconds()))
    }

    /// Lompat ke posisi tertentu. `accurate = false` lebih cepat (meloncat
    /// ke keyframe terdekat), cocok saat menggeser seek bar.
    ///
    /// Kalau track baru saja diganti, seek ditunda sebentar (lihat catatan
    /// di atas modul). Seek yang lebih baru menggantikan yang masih antre.
    pub fn seek(&self, position: Duration, accurate: bool) {
        self.shared.cancel_deferred_seek();

        let wait = self
            .shared
            .last_switch
            .get()
            .map(|t| SWITCH_SETTLE.saturating_sub(t.elapsed()))
            .filter(|wait| !wait.is_zero());
        let Some(wait) = wait else {
            seek_now(&self.playbin, position, accurate, self.shared.rate());
            return;
        };

        let playbin = self.playbin.downgrade();
        let shared = Rc::downgrade(&self.shared);
        let source = glib::timeout_add_local_once(wait, move || {
            let Some(shared) = shared.upgrade() else { return };
            // Sumber ini sudah selesai: lupakan id-nya, jangan di-remove.
            shared.deferred_seek.take();
            if let Some(playbin) = playbin.upgrade() {
                seek_now(&playbin, position, accurate, shared.rate());
            }
        });
        self.shared.deferred_seek.replace(Some(source));
    }

    /// Ubah kecepatan putar (1.0 = normal; kembali ke 1× saat berkas baru
    /// dibuka): lewat seek tepat ke posisi sekarang dengan
    /// `rate` baru (ditunda dulu kalau track baru saja diganti).
    pub fn set_rate(&self, rate: f64) {
        self.shared
            .rate
            .set(((rate - 1.0).abs() > f64::EPSILON).then_some(rate));
        if let Some(position) = self.position() {
            self.seek(position, true);
        }
    }

    /// Caps dan tag stream video yang sedang diputar (untuk Properties).
    pub fn video_stream(&self) -> (Option<gst::Caps>, Option<gst::TagList>) {
        self.current_stream("current-video", "get-video-pad", "get-video-tags")
    }

    /// Caps dan tag track audio yang sedang diputar.
    pub fn audio_stream(&self) -> (Option<gst::Caps>, Option<gst::TagList>) {
        self.current_stream("current-audio", "get-audio-pad", "get-audio-tags")
    }

    fn current_stream(
        &self,
        current: &str,
        pad_signal: &str,
        tags_signal: &str,
    ) -> (Option<gst::Caps>, Option<gst::TagList>) {
        let index = self.playbin.property::<i32>(current);
        if index < 0 {
            return (None, None);
        }
        let caps = self
            .playbin
            .emit_by_name::<Option<gst::Pad>>(pad_signal, &[&index])
            .and_then(|pad| pad.current_caps());
        let tags = self
            .playbin
            .emit_by_name::<Option<gst::TagList>>(tags_signal, &[&index]);
        (caps, tags)
    }

    pub fn has_video(&self) -> bool {
        self.playbin.property::<i32>("n-video") > 0
    }

    /// Volume 0.0–1.0 dalam skala kubik (terasa lebih alami di telinga
    /// daripada skala linear yang dipakai `playbin`).
    pub fn set_volume(&self, cubic: f64) {
        let linear = cubic.clamp(0.0, 1.0).powi(3);
        self.playbin.set_property("volume", linear);
    }

    pub fn set_muted(&self, muted: bool) {
        self.playbin.set_property("mute", muted);
    }

    pub fn is_muted(&self) -> bool {
        self.playbin.property::<bool>("mute")
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Sink video untuk `gtk::Picture`, plus paintable-nya. Kalau GTK memakai
/// OpenGL, sink dibungkus `glsinkbin` supaya frame tetap di GPU (tanpa
/// salin ke memori biasa).
pub(crate) fn make_video_sink() -> Result<(gst::Element, gdk::Paintable)> {
    let gtksink = gst::ElementFactory::make("gtk4paintablesink")
        .build()
        .context(
            "Plugin GStreamer `gtk4paintablesink` tidak ditemukan. \
             Pasang dengan: sudo apt install gstreamer1.0-gtk4",
        )?;
    let paintable = gtksink.property::<gdk::Paintable>("paintable");
    let has_gl = paintable
        .property::<Option<gdk::GLContext>>("gl-context")
        .is_some();
    let video_sink = if has_gl {
        gst::ElementFactory::make("glsinkbin")
            .property("sink", &gtksink)
            .build()
            .unwrap_or(gtksink)
    } else {
        gtksink
    };
    Ok((video_sink, paintable))
}

pub(crate) fn make_playbin(video_sink: &gst::Element) -> Result<gst::Element> {
    gst::ElementFactory::make("playbin")
        .property("video-sink", video_sink)
        .build()
        .context("The GStreamer element `playbin` was not found (gstreamer1.0-plugins-base)")
}

/// `accurate = false` lompat ke keyframe terdekat (cepat). `false` kalau
/// seek ditolak (mis. pipeline belum siap).
pub(crate) fn seek_now(
    playbin: &gst::Element,
    position: Duration,
    accurate: bool,
    rate: f64,
) -> bool {
    let flags = if accurate {
        gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE
    } else {
        gst::SeekFlags::FLUSH | gst::SeekFlags::KEY_UNIT | gst::SeekFlags::SNAP_NEAREST
    };
    let target = gst::ClockTime::from_nseconds(position.as_nanos() as u64);
    playbin
        .seek(
            rate,
            flags,
            gst::SeekType::Set,
            Some(target),
            gst::SeekType::None,
            gst::ClockTime::NONE,
        )
        .is_ok()
}

/// Terapkan pilihan track yang antre selama video dijeda.
fn apply_pending_tracks(playbin: &gst::Element, shared: &Shared) {
    let mut switched = false;
    if let Some(index) = shared.pending_audio.take() {
        playbin.set_property("current-audio", index);
        switched = true;
    }
    if let Some(index) = shared.pending_text.take() {
        apply_text(playbin, index);
        switched = true;
    }
    if switched {
        shared.last_switch.set(Some(Instant::now()));
    }
}

fn apply_text(playbin: &gst::Element, index: Option<i32>) {
    match index {
        Some(index) => {
            playbin.set_property("current-text", index);
            set_flag(playbin, "text", true);
        }
        None => set_flag(playbin, "text", false),
    }
}

/// Bit di properti `flags` (tipe `GstPlayFlags`, tidak punya binding Rust,
/// jadi diakses lewat nick-nya).
fn flag(playbin: &gst::Element, nick: &str) -> bool {
    let value = playbin.property_value("flags");
    glib::FlagsClass::with_type(value.type_())
        .is_some_and(|class| class.is_set_by_nick(&value, nick))
}

pub(crate) fn set_flag(playbin: &gst::Element, nick: &str, on: bool) {
    // Mengubah flags memicu konfigurasi ulang pipeline: lewati kalau sama.
    if flag(playbin, nick) == on {
        return;
    }
    let value = playbin.property_value("flags");
    let Some(class) = glib::FlagsClass::with_type(value.type_()) else {
        return;
    };
    let updated = if on {
        class.set_by_nick(value, nick)
    } else {
        class.unset_by_nick(value, nick)
    };
    if let Ok(updated) = updated {
        playbin.set_property_from_value("flags", &updated);
    }
}
