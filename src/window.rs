//! Jendela utama: headerbar, area video/audio, dan bar kontrol di bawah.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

use adw::prelude::*;
use anyhow::Result;
use gtk::{gdk, gio, glib};

use crate::capture;
use crate::mpris::{self, Mpris};
use crate::osd::Osd;
use crate::player::{Player, PlayerEvent};
use crate::preview::Preview;
use crate::settings;
use crate::properties;
use crate::time::{format_time, format_time_for_file};
use crate::tracks;

/// Selama jeda ini setelah user menggeser seek bar, timer tidak menimpa
/// posisi seek bar (supaya kenop tidak "loncat balik").
const USER_SEEK_GRACE: Duration = Duration::from_millis(400);

/// Saat menggeser seek bar, kita seek cepat ke keyframe terdekat sebagai
/// pratinjau, lalu seek akurat ke titik persisnya setelah geseran diam
/// selama jeda ini.
const ACCURATE_SEEK_DELAY: Duration = Duration::from_millis(150);

/// Lompatan tombol ⏪/⏩ dan panah kiri/kanan.
const SEEK_STEP: Duration = Duration::from_secs(5);

/// Perubahan volume per tekan panah atas/bawah.
const VOLUME_STEP: f64 = 0.05;

/// Volume disimpan ke berkas setelan setelah slider diam selama ini, supaya
/// menggeser slider tidak menulis berkas berkali-kali.
const VOLUME_SAVE_DELAY: Duration = Duration::from_millis(500);

/// Di layar penuh, kontrol dan kursor hilang setelah mouse diam selama ini.
const HIDE_CONTROLS_DELAY: Duration = Duration::from_millis(2500);

/// Aksi yang hanya berarti kalau ada media terbuka.
/// (`copy-frame` diatur terpisah: hanya aktif kalau ada stream video.)
const MEDIA_ACTIONS: &[&str] = &[
    "play-pause",
    "seek-backward",
    "seek-forward",
    "copy-timestamp",
    "audio-track",
    "subtitle-track",
    "cycle-audio",
    "cycle-subtitle",
    "playback-speed",
    "loop",
    "properties",
];

/// Pilihan Playback Speed (persen) dan labelnya di menu.
const SPEEDS: &[(i32, &str)] = &[
    (50, "0.5×"),
    (75, "0.75×"),
    (100, "Normal"),
    (125, "1.25×"),
    (150, "1.5×"),
    (200, "2×"),
];

/// Shortcut salin. Ditampilkan juga di menu klik kanan; accel-nya sendiri
/// dipasang di `main.rs` (`win.copy-frame(false)` dst).
pub const COPY_FRAME_ACCEL: &str = "<Control>c";
pub const COPY_TIMESTAMP_ACCEL: &str = "<Control><Shift>c";

/// Shortcut satu tombol. Dipasang di fase *capture* supaya tidak "dimakan"
/// widget yang sedang fokus (spasi menekan tombol, panah menggeser slider).
/// Ctrl+O dan Ctrl+Q dipasang sebagai accel aplikasi di `main.rs`.
const KEY_SHORTCUTS: &[(&str, &str)] = &[
    ("space", "win.play-pause"),
    ("k", "win.play-pause"),
    ("Left", "win.seek-backward"),
    ("Right", "win.seek-forward"),
    ("Up", "win.volume-up"),
    ("Down", "win.volume-down"),
    ("m", "win.toggle-mute"),
    ("a", "win.cycle-audio"),
    ("v", "win.cycle-subtitle"),
    ("f", "win.toggle-fullscreen"),
    ("F11", "win.toggle-fullscreen"),
    ("Escape", "win.leave-fullscreen"),
];

/// Daftar di dialog Keyboard Shortcuts, per bagian.
const SHORTCUT_HELP: &[(&str, &[(&str, &str)])] = &[
    (
        "Playback",
        &[
            ("Play / pause", "space"),
            ("Back 5 seconds", "Left"),
            ("Forward 5 seconds", "Right"),
            ("Volume up", "Up"),
            ("Volume down", "Down"),
            ("Mute", "m"),
        ],
    ),
    (
        "View",
        &[
            ("Fullscreen", "f"),
            ("Leave fullscreen", "Escape"),
        ],
    ),
    (
        "Tracks",
        &[
            ("Next audio track", "a"),
            ("Next subtitle", "v"),
        ],
    ),
    (
        "Copy",
        &[
            ("Copy screenshot", COPY_FRAME_ACCEL),
            ("Copy timestamp", COPY_TIMESTAMP_ACCEL),
        ],
    ),
    (
        "General",
        &[
            ("Open file", "<Control>o"),
            ("Keyboard shortcuts", "<Control>question"),
            ("Quit", "<Control>q"),
        ],
    ),
];

/// Dialog daftar pintasan keyboard (Ctrl+?).
pub fn shortcuts_dialog() -> adw::ShortcutsDialog {
    let dialog = adw::ShortcutsDialog::new();
    for &(title, items) in SHORTCUT_HELP {
        let section = adw::ShortcutsSection::new(Some(title));
        for &(label, accel) in items {
            section.add(adw::ShortcutsItem::new(label, accel));
        }
        dialog.add(section);
    }
    dialog
}

#[derive(Default)]
struct MediaInfo {
    file_name: String,
    uri: String,
    has_video: bool,
    /// Tag untuk seluruh berkas (mis. ID3 di MP3).
    title: Option<String>,
    artist: Option<String>,
    /// Tag milik satu stream. Di berkas audio ini judul lagu (Vorbis/FLAC),
    /// tapi di video biasanya cuma nama track ("Audio", "English").
    stream_title: Option<String>,
    stream_artist: Option<String>,
}

impl MediaInfo {
    fn display_title(&self) -> &str {
        let stream = if self.has_video { None } else { self.stream_title.as_deref() };
        self.title.as_deref().or(stream).unwrap_or(&self.file_name)
    }

    fn display_artist(&self) -> &str {
        let stream = if self.has_video { None } else { self.stream_artist.as_deref() };
        self.artist.as_deref().or(stream).unwrap_or("")
    }
}

pub struct Window {
    /// Referensi lemah ke `Rc` milik sendiri, untuk callback timer.
    weak_self: Weak<Self>,
    pub window: adw::ApplicationWindow,
    player: Player,

    toolbar: adw::ToolbarView,
    title: adw::WindowTitle,
    menu_button: gtk::MenuButton,
    toasts: adw::ToastOverlay,
    stack: gtk::Stack,
    audio_page: adw::StatusPage,
    context_menu: gtk::PopoverMenu,
    osd: Osd,

    controls: gtk::Box,
    play_button: gtk::Button,
    tracks_button: gtk::MenuButton,
    seek: gtk::Scale,
    preview: Preview,
    position_label: gtk::Label,
    duration_label: gtk::Label,
    mute_button: gtk::Button,
    volume: gtk::Scale,
    fullscreen_button: gtk::Button,

    /// Untuk tahu apakah pointer sedang di atas headerbar / bar kontrol
    /// (kalau ya, kontrol jangan disembunyikan).
    bar_hover: [gtk::EventControllerMotion; 2],

    media: RefCell<MediaInfo>,
    /// Naik setiap berkas baru dibuka (dipakai MPRIS sebagai id track).
    track_number: Cell<u32>,
    mpris: RefCell<Option<Mpris>>,
    /// Frame yang dibekukan saat klik kanan, supaya "Copy Screenshot"
    /// menyalin frame saat itu, bukan frame saat item menu diklik.
    context_frame: RefCell<Option<gdk::Texture>>,
    /// Posisi saat klik kanan, untuk nama berkas Save Screenshot As….
    context_position: Cell<Option<Duration>>,
    /// Label track untuk menu dan notifikasi.
    audio_labels: RefCell<Vec<String>>,
    text_labels: RefCell<Vec<String>>,
    /// Nama berkas subtitle eksternal yang terpasang (untuk label menu).
    external_subtitle: RefCell<Option<String>>,
    /// Pilih subtitle eksternal begitu track-nya muncul.
    select_external_subtitle: Cell<bool>,
    last_user_seek: Cell<Option<Instant>>,
    accurate_seek: RefCell<Option<glib::SourceId>>,
    hide_controls: RefCell<Option<glib::SourceId>>,
    last_pointer: Cell<(f64, f64)>,
    /// Penyimpanan volume yang sedang menunggu `VOLUME_SAVE_DELAY`.
    save_volume: RefCell<Option<glib::SourceId>>,
}

impl Window {
    pub fn new(app: &adw::Application) -> Result<Rc<Self>> {
        let player = Player::new()?;

        // ── Headerbar ────────────────────────────────────────────────
        let title = adw::WindowTitle::new("TuxPlayer", "");
        let open_button = gtk::Button::builder()
            .icon_name("document-open-symbolic")
            .tooltip_text("Open File (Ctrl+O)")
            .action_name("win.open")
            .focus_on_click(false)
            .build();

        let menu = gio::Menu::new();
        menu.append(Some("Keyboard Shortcuts"), Some("app.shortcuts"));
        menu.append(Some("About TuxPlayer"), Some("app.about"));
        let menu_button = gtk::MenuButton::builder()
            .icon_name("open-menu-symbolic")
            .tooltip_text("Main Menu")
            .menu_model(&menu)
            .primary(true)
            .focus_on_click(false)
            .build();

        let header = adw::HeaderBar::new();
        header.set_title_widget(Some(&title));
        header.pack_start(&open_button);
        header.pack_end(&menu_button);

        // ── Isi: kosong / video / audio ──────────────────────────────
        let empty_page = adw::StatusPage::builder()
            .icon_name("com.digitalku.tuxplayer-symbolic")
            .title("No Media")
            .description("Open an audio or video file, or drop one here")
            .child(
                &gtk::Button::builder()
                    .label("Open File")
                    .halign(gtk::Align::Center)
                    .css_classes(["pill", "suggested-action"])
                    .action_name("win.open")
                    .build(),
            )
            .build();

        let video = gtk::Picture::builder()
            .paintable(player.paintable())
            .content_fit(gtk::ContentFit::Contain)
            .hexpand(true)
            .vexpand(true)
            .css_classes(["video-view"])
            .build();

        let audio_page = adw::StatusPage::builder()
            .icon_name("audio-x-generic-symbolic")
            .build();

        // Area video bisa menerima fokus supaya fokus awal tidak jatuh ke
        // tombol Buka (yang lalu tampil dengan cincin fokus saat shortcut
        // keyboard dipakai).
        let stack = gtk::Stack::builder()
            .transition_type(gtk::StackTransitionType::Crossfade)
            .focusable(true)
            .build();
        stack.add_named(&empty_page, Some("empty"));
        stack.add_named(&video, Some("video"));
        stack.add_named(&audio_page, Some("audio"));

        // Indikator shortcut melayang di atas video, di bawah toast.
        let osd = Osd::new();
        let video_overlay = gtk::Overlay::new();
        video_overlay.set_child(Some(&stack));
        video_overlay.add_overlay(osd.widget());

        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&video_overlay));

        // Isi menu klik kanan dibuat ulang setiap kali dibuka.
        let context_menu = gtk::PopoverMenu::from_model(None::<&gio::MenuModel>);
        context_menu.set_has_arrow(false);
        context_menu.set_halign(gtk::Align::Start);
        context_menu.set_parent(&stack);

        // ── Bar kontrol (gaya YouTube) ───────────────────────────────
        //   ━━━━━━━━━━━━━━━━━●━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
        //   ⏪ ▶ ⏩  0:08 / 13:02                           CC 🔊━━● ⛶
        let seek = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 1.0, 1.0);
        seek.set_hexpand(true);
        seek.set_draw_value(false);
        seek.set_focus_on_click(false);
        seek.add_css_class("seek-bar");
        let preview = Preview::new(&seek)?;

        let play_button = control_button(
            "media-playback-start-symbolic",
            "Play (Space)",
            "win.play-pause",
        );
        let back_button = control_button(
            "media-seek-backward-symbolic",
            "Back 5 Seconds (←)",
            "win.seek-backward",
        );
        let forward_button = control_button(
            "media-seek-forward-symbolic",
            "Forward 5 Seconds (→)",
            "win.seek-forward",
        );

        let position_label = time_label();
        let duration_label = time_label();
        duration_label.add_css_class("dim-label");
        let time_separator = time_label();
        time_separator.set_label("/");
        time_separator.add_css_class("dim-label");
        let time_box = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        time_box.set_margin_start(6);
        time_box.append(&position_label);
        time_box.append(&time_separator);
        time_box.append(&duration_label);

        let start_box = gtk::Box::new(gtk::Orientation::Horizontal, 2);
        start_box.append(&back_button);
        start_box.append(&play_button);
        start_box.append(&forward_button);
        start_box.append(&time_box);

        let tracks_button = gtk::MenuButton::builder()
            .icon_name("media-view-subtitles-symbolic")
            .tooltip_text("Audio & Subtitle (A / V)")
            .css_classes(["flat", "circular"])
            .focus_on_click(false)
            .build();
        let mute_button = control_button(
            "audio-volume-high-symbolic",
            "Mute (M)",
            "win.toggle-mute",
        );
        let volume = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 1.0, VOLUME_STEP);
        // Volume terakhir dari sesi sebelumnya (bawaan: penuh).
        volume.set_value(settings::volume().unwrap_or(1.0));
        player.set_volume(volume.value());
        volume.set_draw_value(false);
        volume.set_focus_on_click(false);
        volume.set_width_request(90);
        volume.set_tooltip_text(Some("Volume (↑/↓)"));
        let fullscreen_button = control_button(
            "view-fullscreen-symbolic",
            "Fullscreen (F)",
            "win.toggle-fullscreen",
        );

        let end_box = gtk::Box::new(gtk::Orientation::Horizontal, 2);
        end_box.append(&tracks_button);
        end_box.append(&mute_button);
        end_box.append(&volume);
        end_box.append(&fullscreen_button);

        let buttons_row = gtk::CenterBox::new();
        buttons_row.set_start_widget(Some(&start_box));
        buttons_row.set_end_widget(Some(&end_box));

        // Jarak tepi lewat padding CSS (`.player-controls`), bukan margin,
        // supaya latar gradien di layar penuh menutup sampai tepi.
        let controls = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .css_classes(["player-controls"])
            .sensitive(false)
            .build();
        controls.append(&seek);
        controls.append(&buttons_row);

        let bar_hover = [
            gtk::EventControllerMotion::new(),
            gtk::EventControllerMotion::new(),
        ];
        header.add_controller(bar_hover[0].clone());
        controls.add_controller(bar_hover[1].clone());

        // ── Rangkai jendela ──────────────────────────────────────────
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&header);
        toolbar.add_bottom_bar(&controls);
        toolbar.set_bottom_bar_style(adw::ToolbarStyle::Raised);
        toolbar.set_content(Some(&toasts));

        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("TuxPlayer")
            .default_width(960)
            .default_height(600)
            .width_request(360)
            .height_request(300)
            .content(&toolbar)
            .build();
        GtkWindowExt::set_focus(&window, Some(&stack));

        // Jendela sempit: sisakan tempat untuk seek bar dan waktu.
        let narrow = adw::Breakpoint::new(
            adw::BreakpointCondition::parse("max-width: 520sp").expect("valid condition"),
        );
        for widget in [
            back_button.upcast_ref::<gtk::Widget>(),
            forward_button.upcast_ref(),
            volume.upcast_ref(),
        ] {
            narrow.add_setter(widget, "visible", Some(&false.to_value()));
        }
        window.add_breakpoint(narrow);

        let this = Rc::new_cyclic(|weak_self| Self {
            weak_self: weak_self.clone(),
            window,
            player,
            toolbar,
            title,
            menu_button,
            toasts,
            stack,
            audio_page,
            context_menu,
            osd,
            controls,
            play_button,
            tracks_button,
            seek,
            preview,
            position_label,
            duration_label,
            mute_button,
            volume,
            fullscreen_button,
            bar_hover,
            media: RefCell::default(),
            track_number: Cell::new(0),
            mpris: RefCell::default(),
            context_frame: RefCell::default(),
            context_position: Cell::new(None),
            audio_labels: RefCell::default(),
            text_labels: RefCell::default(),
            external_subtitle: RefCell::default(),
            select_external_subtitle: Cell::new(false),
            last_user_seek: Cell::new(None),
            accurate_seek: RefCell::new(None),
            hide_controls: RefCell::new(None),
            last_pointer: Cell::new((-1.0, -1.0)),
            save_volume: RefCell::new(None),
        });

        this.setup_actions();
        this.setup_shortcuts();
        this.setup_signals();
        this.setup_drop_target();
        this.set_media_actions_enabled(false);
        this.start_position_timer();
        this.update_volume_icon();

        let provider: Weak<dyn mpris::Provider> = Rc::downgrade(&this) as Weak<Self>;
        this.mpris
            .replace(Some(Mpris::new(provider, crate::APP_ID)));
        this.mpris_update();
        Ok(this)
    }

    // ── Aksi & shortcut ──────────────────────────────────────────────

    fn add_action(self: &Rc<Self>, name: &str, f: impl Fn(&Rc<Self>) + 'static) {
        let action = gio::SimpleAction::new(name, None);
        let weak = Rc::downgrade(self);
        action.connect_activate(move |_, _| {
            if let Some(this) = weak.upgrade() {
                f(&this);
            }
        });
        self.window.add_action(&action);
    }

    fn add_param_action(
        self: &Rc<Self>,
        name: &str,
        param: &glib::VariantTy,
        f: impl Fn(&Rc<Self>, &glib::Variant) + 'static,
    ) {
        let action = gio::SimpleAction::new(name, Some(param));
        let weak = Rc::downgrade(self);
        action.connect_activate(move |_, value| {
            if let (Some(this), Some(value)) = (weak.upgrade(), value) {
                f(&this, value);
            }
        });
        self.window.add_action(&action);
    }

    fn setup_actions(self: &Rc<Self>) {
        self.add_action("open", |this| this.show_open_dialog());
        self.add_action("play-pause", |this| this.player.toggle());
        self.add_action("seek-backward", |this| this.seek_relative(false));
        self.add_action("seek-forward", |this| this.seek_relative(true));
        self.add_action("volume-up", |this| this.change_volume(VOLUME_STEP));
        self.add_action("volume-down", |this| this.change_volume(-VOLUME_STEP));
        self.add_action("toggle-mute", |this| {
            this.player.set_muted(!this.player.is_muted());
            this.update_volume_icon();
            this.mpris_update();
        });
        self.add_action("toggle-fullscreen", |this| {
            this.window.set_fullscreened(!this.window.is_fullscreen());
        });
        self.add_action("leave-fullscreen", |this| this.window.unfullscreen());

        self.add_stateful_action("audio-track", 0, |this, index| {
            this.player.set_current_audio(index);
            let label = this.audio_labels.borrow().get(index as usize).cloned();
            this.notify_track_change(&format!("Audio: {}", label.unwrap_or_default()));
        });
        // -1 = subtitle mati.
        self.add_stateful_action("subtitle-track", -1, |this, index| {
            this.player
                .set_current_text((index >= 0).then_some(index));
            let label = this.text_labels.borrow().get(index as usize).cloned();
            match label {
                Some(label) if index >= 0 => {
                    this.notify_track_change(&format!("Subtitle: {label}"));
                }
                _ => this.notify_track_change("Subtitles off"),
            }
        });
        self.add_action("cycle-audio", |this| this.cycle_audio());
        self.add_action("cycle-subtitle", |this| this.cycle_subtitle());
        self.add_action("load-subtitle", |this| this.show_subtitle_dialog());

        // `true` = pakai frame yang dibekukan saat klik kanan.
        self.add_param_action("copy-frame", glib::VariantTy::BOOLEAN, |this, v| {
            this.copy_frame(v.get::<bool>().unwrap_or(false));
        });
        // Posisi dalam milidetik; negatif = posisi saat ini.
        self.add_param_action("copy-timestamp", glib::VariantTy::INT64, |this, v| {
            this.copy_timestamp(v.get::<i64>().unwrap_or(-1));
        });
        self.add_action("save-screenshot", |this| this.show_save_screenshot_dialog());
        self.add_action("show-in-files", |this| this.show_in_files());
        self.add_action("properties", |this| this.show_properties());

        // Persen: 100 = normal. Kembali ke 100 saat berkas baru dibuka.
        self.add_stateful_action("playback-speed", 100, |this, percent| {
            this.player.set_rate(f64::from(percent) / 100.0);
            let label = SPEEDS
                .iter()
                .find(|(p, _)| *p == percent)
                .map_or("", |(_, label)| label);
            this.osd.show(None, &format!("Speed: {label}"));
        });

        // Putar ulang dari awal begitu selesai (centang di menu klik kanan).
        let looping = gio::SimpleAction::new_stateful("loop", None, &false.to_variant());
        let weak = Rc::downgrade(self);
        looping.connect_activate(move |action, _| {
            let on = !action.state().and_then(|v| v.get::<bool>()).unwrap_or(false);
            action.set_state(&on.to_variant());
            if let Some(this) = weak.upgrade() {
                this.osd.show(None, if on { "Loop on" } else { "Loop off" });
            }
        });
        self.window.add_action(&looping);
    }

    fn is_looping(&self) -> bool {
        self.window
            .lookup_action("loop")
            .and_then(|a| a.state())
            .and_then(|v| v.get::<bool>())
            .unwrap_or(false)
    }

    /// Aksi radio bernilai `i32` untuk item menu pilihan track. State-nya
    /// ikut diperbarui saat diaktifkan.
    fn add_stateful_action(
        self: &Rc<Self>,
        name: &str,
        initial: i32,
        f: impl Fn(&Rc<Self>, i32) + 'static,
    ) {
        let action = gio::SimpleAction::new_stateful(
            name,
            Some(glib::VariantTy::INT32),
            &initial.to_variant(),
        );
        let weak = Rc::downgrade(self);
        action.connect_activate(move |action, value| {
            let (Some(this), Some(index)) = (weak.upgrade(), value.and_then(|v| v.get::<i32>()))
            else {
                return;
            };
            action.set_state(&index.to_variant());
            f(&this, index);
        });
        self.window.add_action(&action);
    }

    /// Ubah state aksi radio tanpa memicu aksinya (sinkron dengan player).
    fn set_action_state(&self, name: &str, value: i32) {
        if let Some(action) = self
            .window
            .lookup_action(name)
            .and_downcast::<gio::SimpleAction>()
        {
            action.set_state(&value.to_variant());
        }
    }

    fn set_action_enabled(&self, name: &str, enabled: bool) {
        if let Some(action) = self
            .window
            .lookup_action(name)
            .and_downcast::<gio::SimpleAction>()
        {
            action.set_enabled(enabled);
        }
    }

    fn set_media_actions_enabled(&self, enabled: bool) {
        for name in MEDIA_ACTIONS {
            self.set_action_enabled(name, enabled);
        }
        if !enabled {
            self.set_action_enabled("copy-frame", false);
            self.set_action_enabled("save-screenshot", false);
            self.set_action_enabled("load-subtitle", false);
            self.set_action_enabled("show-in-files", false);
        }
    }

    fn setup_shortcuts(self: &Rc<Self>) {
        let controller = gtk::ShortcutController::new();
        controller.set_propagation_phase(gtk::PropagationPhase::Capture);

        for &(accel, action) in KEY_SHORTCUTS {
            let trigger = gtk::ShortcutTrigger::parse_string(accel)
                .unwrap_or_else(|| panic!("invalid shortcut: {accel}"));
            let weak = Rc::downgrade(self);
            let callback = gtk::CallbackAction::new(move |_, _| {
                let Some(this) = weak.upgrade() else {
                    return glib::Propagation::Proceed;
                };
                // Biarkan menu dan dialog memakai tombolnya sendiri
                // (panah untuk navigasi, Esc untuk menutup, dst).
                let overlay_open = this.menu_button.is_active()
                    || this.tracks_button.is_active()
                    || this.context_menu.is_visible()
                    || this.window.visible_dialog().is_some();
                let pointless_escape =
                    action == "win.leave-fullscreen" && !this.window.is_fullscreen();
                if overlay_open || pointless_escape {
                    return glib::Propagation::Proceed;
                }
                match WidgetExt::activate_action(&this.window, action, None) {
                    Ok(()) => {
                        this.show_shortcut_osd(action);
                        glib::Propagation::Stop
                    }
                    Err(_) => glib::Propagation::Proceed,
                }
            });
            controller.add_shortcut(gtk::Shortcut::new(Some(trigger), Some(callback)));
        }

        self.window.add_controller(controller);
    }

    // ── Sinyal ───────────────────────────────────────────────────────

    fn setup_signals(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.player.connect_events(move |event| {
            if let Some(this) = weak.upgrade() {
                this.handle_player_event(event);
            }
        });

        // `change-value` hanya terpicu oleh user, bukan oleh `set_value`
        // dari timer, jadi aman dari umpan balik.
        let weak = Rc::downgrade(self);
        self.seek.connect_change_value(move |_, _, value| {
            if let Some(this) = weak.upgrade() {
                let target = Duration::from_secs_f64(value.max(0.0));
                this.user_seek(target);
            }
            glib::Propagation::Proceed
        });

        // Pratinjau frame saat mouse di atas seek bar.
        let seek_hover = gtk::EventControllerMotion::new();
        let weak = Rc::downgrade(self);
        seek_hover.connect_motion(move |_, x, _| {
            if let Some(this) = weak.upgrade() {
                this.show_seek_preview(x);
            }
        });
        let weak = Rc::downgrade(self);
        seek_hover.connect_leave(move |_| {
            if let Some(this) = weak.upgrade() {
                this.preview.hide();
            }
        });
        self.seek.add_controller(seek_hover);

        let weak = Rc::downgrade(self);
        self.volume.connect_value_changed(move |scale| {
            if let Some(this) = weak.upgrade() {
                this.player.set_volume(scale.value());
                if scale.value() > 0.0 && this.player.is_muted() {
                    this.player.set_muted(false);
                }
                this.update_volume_icon();
                this.mpris_update();
                this.schedule_save_volume();
            }
        });

        // Klik ganda di area video = layar penuh.
        let double_click = gtk::GestureClick::new();
        let weak = Rc::downgrade(self);
        double_click.connect_pressed(move |gesture, n_press, _, _| {
            if n_press == 2
                && let Some(this) = weak.upgrade()
            {
                gesture.set_state(gtk::EventSequenceState::Claimed);
                let _ = WidgetExt::activate_action(&this.window, "win.toggle-fullscreen", None);
            }
        });
        self.stack.add_controller(double_click);

        // Klik kanan = menu salin frame / timestamp.
        let right_click = gtk::GestureClick::builder()
            .button(gdk::BUTTON_SECONDARY)
            .build();
        let weak = Rc::downgrade(self);
        right_click.connect_pressed(move |gesture, _, x, y| {
            if let Some(this) = weak.upgrade() {
                gesture.set_state(gtk::EventSequenceState::Claimed);
                this.show_context_menu(x, y);
            }
        });
        self.stack.add_controller(right_click);

        // Gerakan mouse memunculkan kontrol di layar penuh.
        let motion = gtk::EventControllerMotion::new();
        let weak = Rc::downgrade(self);
        motion.connect_motion(move |_, x, y| {
            if let Some(this) = weak.upgrade() {
                // GTK kadang mengirim "motion" tanpa pointer bergerak
                // (mis. saat isi jendela berubah): abaikan.
                let (lx, ly) = this.last_pointer.replace((x, y));
                if (x - lx).abs() > 1.0 || (y - ly).abs() > 1.0 {
                    this.on_user_activity();
                }
            }
        });
        self.window.add_controller(motion);

        let weak = Rc::downgrade(self);
        self.window.connect_fullscreened_notify(move |_| {
            if let Some(this) = weak.upgrade() {
                this.on_fullscreen_changed();
            }
        });

        let weak = Rc::downgrade(self);
        self.window.connect_close_request(move |_| {
            if let Some(this) = weak.upgrade() {
                this.player.stop();
                this.save_settings_now();
                this.context_menu.unparent();
                this.preview.unparent();
                // Lepas nama D-Bus sekarang supaya hilang dari panel media.
                this.mpris.take();
            }
            glib::Propagation::Proceed
        });
    }

    fn setup_drop_target(self: &Rc<Self>) {
        let drop = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
        let weak = Rc::downgrade(self);
        drop.connect_drop(move |_, value, _, _| {
            let (Some(this), Ok(list)) = (weak.upgrade(), value.get::<gdk::FileList>()) else {
                return false;
            };
            // Belum ada playlist: berkas pertama saja yang diputar.
            match list.files().first() {
                Some(file) => {
                    this.open_file(file);
                    true
                }
                None => false,
            }
        });
        self.toolbar.add_controller(drop);
    }

    fn start_position_timer(self: &Rc<Self>) {
        let weak: Weak<Self> = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_millis(250), move || {
            let Some(this) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            this.update_position();
            glib::ControlFlow::Continue
        });
    }

    // ── Seek & volume ────────────────────────────────────────────────

    fn user_is_seeking(&self) -> bool {
        self.last_user_seek
            .get()
            .is_some_and(|t| t.elapsed() < USER_SEEK_GRACE)
    }

    fn cancel_accurate_seek(&self) {
        if let Some(pending) = self.accurate_seek.take() {
            pending.remove();
        }
    }

    /// Dipanggil saat user menggeser seek bar.
    fn user_seek(self: &Rc<Self>, target: Duration) {
        self.last_user_seek.set(Some(Instant::now()));
        self.position_label.set_label(&format_time(target));
        self.player.seek(target, false);

        self.cancel_accurate_seek();
        let weak = Rc::downgrade(self);
        let source = glib::timeout_add_local_once(ACCURATE_SEEK_DELAY, move || {
            if let Some(this) = weak.upgrade() {
                // Sumber ini sudah selesai: lupakan id-nya, jangan di-remove.
                this.accurate_seek.take();
                this.last_user_seek.set(Some(Instant::now()));
                this.player.seek(target, true);
                this.mpris_seeked(target);
            }
        });
        self.accurate_seek.replace(Some(source));
    }

    /// Posisi yang sedang ditampilkan. Kalau baru saja seek, posisi dari
    /// GStreamer bisa masih yang lama; pakai nilai seek bar supaya tekan →
    /// dua kali cepat = +10 detik.
    fn current_position(&self) -> Option<Duration> {
        if self.user_is_seeking() {
            Some(Duration::from_secs_f64(self.seek.value()))
        } else {
            self.player.position()
        }
    }

    /// Maju/mundur `SEEK_STEP`, tepat (bukan ke keyframe terdekat).
    fn seek_relative(&self, forward: bool) {
        let Some(current) = self.current_position() else { return };
        let target = if forward {
            current + SEEK_STEP
        } else {
            current.saturating_sub(SEEK_STEP)
        };
        self.seek_to(target);
    }

    /// Seek tepat ke `target` (dibatasi durasi) dan perbarui tampilan.
    fn seek_to(&self, target: Duration) {
        let target = match self.player.duration() {
            Some(duration) => target.min(duration),
            None => target,
        };
        self.cancel_accurate_seek();
        self.last_user_seek.set(Some(Instant::now()));
        self.seek.set_value(target.as_secs_f64());
        self.position_label.set_label(&format_time(target));
        self.player.seek(target, true);
        self.on_user_activity();
        self.mpris_seeked(target);
    }

    /// Waktu di titik `x` seek bar (dihitung dari area trough, sama seperti
    /// saat seek bar diklik), atau `None` kalau tidak bisa di-seek.
    fn seek_position_at(&self, x: f64) -> Option<Duration> {
        if !self.has_media() || !self.seek.is_sensitive() {
            return None;
        }
        let trough = self.seek.range_rect();
        if trough.width() <= 0 {
            return None;
        }
        let fraction = ((x - f64::from(trough.x())) / f64::from(trough.width())).clamp(0.0, 1.0);
        let adjustment = self.seek.adjustment();
        let seconds = adjustment.lower() + fraction * (adjustment.upper() - adjustment.lower());
        Some(Duration::from_secs_f64(seconds.max(0.0)))
    }

    fn show_seek_preview(&self, x: f64) {
        match self.seek_position_at(x) {
            Some(position) => {
                let has_video = self.media.borrow().has_video;
                let duration = Duration::from_secs_f64(self.seek.adjustment().upper().max(0.0));
                self.preview.show(x, position, duration, has_video);
            }
            None => self.preview.hide(),
        }
    }

    fn schedule_save_volume(&self) {
        if let Some(source) = self.save_volume.take() {
            source.remove();
        }
        let weak = self.weak_self.clone();
        let source = glib::timeout_add_local_once(VOLUME_SAVE_DELAY, move || {
            let Some(this) = weak.upgrade() else { return };
            // Sumber ini sudah selesai: lupakan id-nya, jangan di-remove.
            this.save_volume.take();
            settings::save_volume(this.volume.value());
        });
        self.save_volume.replace(Some(source));
    }

    /// Simpan sekarang setelan yang masih menunggu (saat jendela ditutup
    /// atau aplikasi keluar lewat Ctrl+Q).
    pub fn save_settings_now(&self) {
        if let Some(source) = self.save_volume.take() {
            source.remove();
            settings::save_volume(self.volume.value());
        }
    }

    // ── Indikator di layar ───────────────────────────────────────────

    /// Shortcut keyboard baru saja dijalankan: tampilkan hasilnya di atas
    /// video. Klik tombol di panel tidak perlu, hasilnya sudah terlihat.
    fn show_shortcut_osd(&self, action: &str) {
        let step = SEEK_STEP.as_secs() as i64;
        match action {
            "win.seek-forward" if self.has_media() => self.osd.show_seek(step),
            "win.seek-backward" if self.has_media() => self.osd.show_seek(-step),
            "win.volume-up" | "win.volume-down" | "win.toggle-mute" => self.show_volume_osd(),
            _ => {}
        }
    }

    fn show_volume_osd(&self) {
        let (icon, muted) = self.volume_icon();
        let text = if muted {
            "Muted".to_owned()
        } else {
            format!("{:.0} %", self.volume.value() * 100.0)
        };
        self.osd.show(Some(icon), &text);
    }

    fn change_volume(&self, delta: f64) {
        // `value-changed` di slider yang meneruskan ke player.
        self.volume.set_value((self.volume.value() + delta).clamp(0.0, 1.0));
        self.on_user_activity();
    }

    // ── Layar penuh & kontrol yang hilang sendiri ────────────────────

    fn on_fullscreen_changed(self: &Rc<Self>) {
        let fullscreen = self.window.is_fullscreen();
        // Di layar penuh video memenuhi layar; bar melayang di atasnya.
        self.toolbar.set_extend_content_to_top_edge(fullscreen);
        self.toolbar.set_extend_content_to_bottom_edge(fullscreen);
        // Bar transparan dengan gradien gelap (lihat `.fullscreen` di
        // style.css), supaya video tetap terlihat di belakangnya.
        self.toolbar.set_bottom_bar_style(if fullscreen {
            adw::ToolbarStyle::Flat
        } else {
            adw::ToolbarStyle::Raised
        });
        if fullscreen {
            self.toolbar.add_css_class("fullscreen");
        } else {
            self.toolbar.remove_css_class("fullscreen");
        }

        let (icon, tooltip) = if fullscreen {
            ("view-restore-symbolic", "Leave Fullscreen (F)")
        } else {
            ("view-fullscreen-symbolic", "Fullscreen (F)")
        };
        self.fullscreen_button.set_icon_name(icon);
        self.fullscreen_button.set_tooltip_text(Some(tooltip));

        if fullscreen {
            self.on_user_activity();
        } else {
            self.cancel_hide_controls();
            self.reveal_controls(true);
        }
    }

    /// Mouse bergerak / tombol ditekan: tampilkan kontrol, lalu sembunyikan
    /// lagi setelah diam sebentar (hanya di layar penuh).
    fn on_user_activity(&self) {
        if !self.window.is_fullscreen() {
            return;
        }
        self.reveal_controls(true);
        self.schedule_hide_controls();
    }

    fn schedule_hide_controls(&self) {
        self.cancel_hide_controls();
        let weak = self.weak_self.clone();
        let source = glib::timeout_add_local_once(HIDE_CONTROLS_DELAY, move || {
            let Some(this) = weak.upgrade() else { return };
            // Sumber ini sudah selesai: lupakan id-nya, jangan di-remove.
            this.hide_controls.take();
            let pointer_on_bars = this.bar_hover.iter().any(|c| c.contains_pointer());
            let menu_open = this.context_menu.is_visible()
                || this.menu_button.is_active()
                || this.tracks_button.is_active();
            if this.window.is_fullscreen()
                && this.player.is_playing()
                && !pointer_on_bars
                && !menu_open
            {
                this.reveal_controls(false);
            }
        });
        self.hide_controls.replace(Some(source));
    }

    fn cancel_hide_controls(&self) {
        if let Some(source) = self.hide_controls.take() {
            source.remove();
        }
    }

    fn reveal_controls(&self, reveal: bool) {
        self.toolbar.set_reveal_top_bars(reveal);
        self.toolbar.set_reveal_bottom_bars(reveal);
        self.window
            .set_cursor_from_name(if reveal { None } else { Some("none") });
    }

    // ── Track audio & subtitle ───────────────────────────────────────

    /// Baca ulang daftar track dari player dan bangun ulang menunya.
    fn refresh_tracks(&self) {
        let audio = tracks::track_labels(&self.player.audio_tracks());
        let text_tags = self.player.text_tracks();
        let mut text = tracks::track_labels(&text_tags);

        // Subtitle eksternal tidak punya tag bahasa: beri label nama
        // berkasnya, dan pilih begitu baru dipasang.
        if let Some(name) = self.external_subtitle.borrow().as_ref()
            && let Some(index) = tracks::external_track_index(&text_tags)
        {
            text[index] = name.clone();
            if self.select_external_subtitle.replace(false) {
                self.player.set_current_text(Some(index as i32));
            }
        }

        let menu = gio::Menu::new();
        menu.append_section(Some("Audio"), &radio_section("win.audio-track", &audio, None));
        menu.append_section(
            Some("Subtitles"),
            &radio_section("win.subtitle-track", &text, Some("Off")),
        );
        let load = gio::Menu::new();
        load.append(Some("Load Subtitles from File…"), Some("win.load-subtitle"));
        menu.append_section(None, &load);
        self.tracks_button.set_menu_model(Some(&menu));

        self.set_action_state("audio-track", self.player.current_audio());
        self.set_action_state("subtitle-track", self.player.current_text().unwrap_or(-1));
        self.audio_labels.replace(audio);
        self.text_labels.replace(text);
    }

    fn cycle_audio(&self) {
        let count = self.audio_labels.borrow().len() as i32;
        if count <= 1 {
            self.notify("There is only one audio track");
            return;
        }
        let next = (self.player.current_audio() + 1).rem_euclid(count);
        let _ = WidgetExt::activate_action(&self.window, "win.audio-track", Some(&next.to_variant()));
    }

    /// Mati → track 1 → track 2 → … → mati.
    fn cycle_subtitle(&self) {
        let count = self.text_labels.borrow().len() as i32;
        if count == 0 {
            self.notify("No subtitles");
            return;
        }
        let next = match self.player.current_text() {
            None => 0,
            Some(i) if i + 1 < count => i + 1,
            Some(_) => -1,
        };
        let _ = WidgetExt::activate_action(
            &self.window,
            "win.subtitle-track",
            Some(&next.to_variant()),
        );
    }

    fn show_subtitle_dialog(self: &Rc<Self>) {
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("Subtitles"));
        for extension in tracks::SUBTITLE_EXTENSIONS {
            filter.add_suffix(extension);
        }
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);

        let dialog = gtk::FileDialog::builder()
            .title("Load Subtitles")
            .modal(true)
            .filters(&filters)
            .default_filter(&filter)
            .build();

        let weak = Rc::downgrade(self);
        dialog.open(Some(&self.window), gio::Cancellable::NONE, move |result| {
            if let (Ok(file), Some(this)) = (result, weak.upgrade()) {
                this.load_subtitle(&file);
            }
        });
    }

    fn load_subtitle(&self, file: &gio::File) {
        let name = file
            .basename()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| file.uri().to_string());
        self.external_subtitle.replace(Some(name.clone()));
        self.select_external_subtitle.set(true);
        self.player.set_subtitle_uri(&file.uri());
        self.notify(&format!("Subtitles loaded: {name}"));
    }

    // ── Menu klik kanan & salin ke clipboard ─────────────────────────

    fn show_context_menu(&self, x: f64, y: f64) {
        if self.stack.visible_child_name().as_deref() == Some("empty") {
            return;
        }
        let Some(position) = self.current_position() else { return };

        let frame = self.capture_frame();
        let has_video = frame.is_some();
        self.context_frame.replace(frame);
        self.context_position.set(Some(position));

        let menu = gio::Menu::new();

        // Putar & tampilan.
        let section = gio::Menu::new();
        let play_label = if self.player.is_playing() { "Pause" } else { "Play" };
        section.append_item(&menu_item(play_label, "win.play-pause", Some("space")));
        if has_video {
            let label = if self.window.is_fullscreen() {
                "Leave Fullscreen"
            } else {
                "Fullscreen"
            };
            section.append_item(&menu_item(label, "win.toggle-fullscreen", Some("f")));
        }
        menu.append_section(None, &section);

        // Salin & simpan. Item gambar tidak muncul untuk berkas audio.
        let section = gio::Menu::new();
        if has_video {
            let item = menu_item("Copy Screenshot", "win.copy-frame", Some(COPY_FRAME_ACCEL));
            item.set_action_and_target_value(Some("win.copy-frame"), Some(&true.to_variant()));
            section.append_item(&item);
            section.append_item(&menu_item("Save Screenshot As…", "win.save-screenshot", None));
        }
        let label = format!("Copy Timestamp ({})", format_time(position));
        let item = menu_item(&label, "win.copy-timestamp", Some(COPY_TIMESTAMP_ACCEL));
        let millis = i64::try_from(position.as_millis()).unwrap_or(i64::MAX);
        item.set_action_and_target_value(Some("win.copy-timestamp"), Some(&millis.to_variant()));
        section.append_item(&item);
        menu.append_section(None, &section);

        // Track: sama dengan tombol subtitle di panel bawah.
        let section = gio::Menu::new();
        let audio = self.audio_labels.borrow();
        if audio.len() > 1 {
            section.append_submenu(Some("Audio"), &radio_section("win.audio-track", &audio, None));
        }
        if has_video {
            let subtitles =
                radio_section("win.subtitle-track", &self.text_labels.borrow(), Some("Off"));
            let load = gio::Menu::new();
            load.append(Some("Load Subtitles from File…"), Some("win.load-subtitle"));
            subtitles.append_section(None, &load);
            section.append_submenu(Some("Subtitles"), &subtitles);
        }
        if section.n_items() > 0 {
            menu.append_section(None, &section);
        }

        // Cara putar.
        let section = gio::Menu::new();
        let speeds = gio::Menu::new();
        for &(percent, label) in SPEEDS {
            let item = gio::MenuItem::new(Some(label), None);
            item.set_action_and_target_value(Some("win.playback-speed"), Some(&percent.to_variant()));
            speeds.append_item(&item);
        }
        section.append_submenu(Some("Playback Speed"), &speeds);
        section.append(Some("Loop"), Some("win.loop"));
        menu.append_section(None, &section);

        // Berkas.
        let section = gio::Menu::new();
        section.append(Some("Show in Files"), Some("win.show-in-files"));
        section.append(Some("Properties"), Some("win.properties"));
        section.append_item(&menu_item("Open File…", "win.open", Some("<Control>o")));
        menu.append_section(None, &section);

        self.context_menu.set_menu_model(Some(&menu));
        self.context_menu
            .set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
        // GTK menambahkan garis pemisah antar-bagian di idle sesudah model
        // dipasang, dan tidak mengukur ulang popover yang sudah tampil: kalau
        // langsung `popup()`, menu kurang tinggi 13 px per garis dan bagian
        // bawahnya harus di-scroll. Jadi tampilkan sesudah idle itu.
        let context_menu = self.context_menu.clone();
        glib::idle_add_local_once(move || context_menu.popup());
    }

    fn show_save_screenshot_dialog(self: &Rc<Self>) {
        // Frame dan posisi saat klik kanan, bukan saat item menu diklik.
        let position = self
            .context_position
            .take()
            .or_else(|| self.current_position())
            .unwrap_or_default();
        let Some(texture) = self.context_frame.take().or_else(|| self.capture_frame()) else {
            self.notify("There is no video to take a screenshot of");
            return;
        };

        let stem = {
            let media = self.media.borrow();
            std::path::Path::new(&media.file_name)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Screenshot".to_owned())
        };
        let dialog = gtk::FileDialog::builder()
            .title("Save Screenshot")
            .modal(true)
            .initial_name(format!("{stem} {}.png", format_time_for_file(position)))
            .build();
        if let Some(pictures) = glib::user_special_dir(glib::UserDirectory::Pictures) {
            dialog.set_initial_folder(Some(&gio::File::for_path(pictures)));
        }

        let weak = Rc::downgrade(self);
        dialog.save(Some(&self.window), gio::Cancellable::NONE, move |result| {
            // Error di sini biasanya berarti user menekan "Batal".
            let (Ok(file), Some(this)) = (result, weak.upgrade()) else { return };
            let bytes = texture.save_to_png_bytes();
            let saved = file.replace_contents(
                &bytes,
                None,
                false,
                gio::FileCreateFlags::REPLACE_DESTINATION,
                gio::Cancellable::NONE,
            );
            let name = file
                .basename()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            match saved {
                Ok(_) => this.notify(&format!("Screenshot saved as {name}")),
                Err(err) => this.notify(&format!("Could not save {name}: {}", err.message())),
            }
        });
    }

    fn show_in_files(self: &Rc<Self>) {
        let file = gio::File::for_uri(&self.media.borrow().uri);
        let weak = Rc::downgrade(self);
        gtk::FileLauncher::new(Some(&file)).open_containing_folder(
            Some(&self.window),
            gio::Cancellable::NONE,
            move |result| {
                if let (Err(err), Some(this)) = (result, weak.upgrade()) {
                    this.notify(&format!("Could not open the folder: {}", err.message()));
                }
            },
        );
    }

    fn show_properties(&self) {
        let (uri, has_video) = {
            let media = self.media.borrow();
            (media.uri.clone(), media.has_video)
        };
        properties::dialog(&self.player, &gio::File::for_uri(&uri), has_video)
            .present(Some(&self.window));
    }

    /// Frame yang sedang tampil, dalam resolusi asli video.
    fn capture_frame(&self) -> Option<gdk::Texture> {
        if !self.media.borrow().has_video {
            return None;
        }
        let renderer = self.window.renderer()?;
        capture::render_frame(self.player.paintable(), &renderer)
    }

    fn copy_frame(&self, use_context_frame: bool) {
        let frozen = if use_context_frame {
            self.context_frame.take()
        } else {
            None
        };
        match frozen.or_else(|| self.capture_frame()) {
            Some(texture) => {
                self.window.clipboard().set_texture(&texture);
                self.notify(&format!(
                    "Screenshot copied ({}×{})",
                    texture.width(),
                    texture.height()
                ));
            }
            None => self.notify("There is no video to take a screenshot of"),
        }
    }

    fn copy_timestamp(&self, millis: i64) {
        let position = match u64::try_from(millis) {
            Ok(ms) => Some(Duration::from_millis(ms)),
            Err(_) => self.current_position(),
        };
        let Some(position) = position else { return };
        let text = format_time(position);
        self.window.clipboard().set_text(&text);
        self.notify(&format!("Timestamp {text} copied"));
    }

    /// Saat dijeda, ganti track baru berlaku begitu video diputar lagi
    /// (lihat catatan di `player.rs`): beri tahu user.
    fn notify_track_change(&self, message: &str) {
        if self.player.is_playing() {
            self.notify(message);
        } else {
            self.notify(&format!("{message} (takes effect when playing)"));
        }
    }

    fn notify(&self, message: &str) {
        let toast = adw::Toast::builder().title(message).timeout(2).build();
        self.toasts.add_toast(toast);
    }

    // ── Membuka berkas ───────────────────────────────────────────────

    fn show_open_dialog(self: &Rc<Self>) {
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("Audio and Video"));
        filter.add_mime_type("audio/*");
        filter.add_mime_type("video/*");
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);

        let dialog = gtk::FileDialog::builder()
            .title("Open Media")
            .modal(true)
            .filters(&filters)
            .default_filter(&filter)
            .build();

        let weak = Rc::downgrade(self);
        dialog.open(Some(&self.window), gio::Cancellable::NONE, move |result| {
            // Error di sini biasanya berarti user menekan "Batal".
            if let (Ok(file), Some(this)) = (result, weak.upgrade()) {
                this.open_file(&file);
            }
        });
    }

    pub fn open_file(&self, file: &gio::File) {
        let file_name = file
            .basename()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| file.uri().to_string());

        *self.media.borrow_mut() = MediaInfo {
            file_name,
            uri: file.uri().to_string(),
            ..Default::default()
        };
        self.track_number.set(self.track_number.get() + 1);
        self.cancel_accurate_seek();
        self.update_title();
        self.reset_time_display();
        self.controls.set_sensitive(true);
        self.set_media_actions_enabled(true);
        self.set_action_enabled("copy-frame", false);
        self.set_action_enabled("save-screenshot", false);
        self.set_action_enabled("load-subtitle", false);
        // Hanya berkas lokal yang punya folder untuk dibuka.
        self.set_action_enabled("show-in-files", file.path().is_some());
        self.set_action_state("playback-speed", 100);
        self.context_frame.take();
        self.tracks_button.set_menu_model(None::<&gio::MenuModel>);
        self.stack.set_visible_child_name("video");
        self.preview.set_uri(Some(&file.uri()));

        // Subtitle dengan nama sama di folder yang sama ikut dimuat.
        let subtitle = file.path().and_then(|path| tracks::find_subtitle(&path));
        let subtitle_uri = subtitle.as_ref().map(|p| gio::File::for_path(p).uri());
        let subtitle_name = subtitle
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned());
        self.select_external_subtitle.set(subtitle_name.is_some());
        self.external_subtitle.replace(subtitle_name.clone());
        self.player
            .open_uri(&file.uri(), subtitle_uri.as_ref().map(|u| u.as_str()));
        if let Some(name) = subtitle_name {
            self.notify(&format!("Subtitles loaded: {name}"));
        }
        self.mpris_update();
    }

    // ── Kejadian dari player ─────────────────────────────────────────

    fn handle_player_event(&self, event: PlayerEvent) {
        self.handle_player_event_inner(event);
        self.mpris_update();
    }

    fn handle_player_event_inner(&self, event: PlayerEvent) {
        match event {
            PlayerEvent::StateChanged(state) => {
                self.update_play_button(state);
                // Saat dijeda di layar penuh, kontrol tetap terlihat.
                if state == gst::State::Playing {
                    self.on_user_activity();
                } else if self.window.is_fullscreen() {
                    self.cancel_hide_controls();
                    self.reveal_controls(true);
                }
            }
            PlayerEvent::MediaReady => {
                self.update_duration();
                let has_video = self.player.has_video();
                self.media.borrow_mut().has_video = has_video;
                self.set_action_enabled("copy-frame", has_video);
                self.set_action_enabled("save-screenshot", has_video);
                self.set_action_enabled("load-subtitle", has_video);
                self.refresh_tracks();
                self.update_title();
                self.stack
                    .set_visible_child_name(if has_video { "video" } else { "audio" });
            }
            PlayerEvent::Tags {
                title,
                artist,
                global,
            } => {
                let mut guard = self.media.borrow_mut();
                let media = &mut *guard;
                let (t, a) = if global {
                    (&mut media.title, &mut media.artist)
                } else {
                    (&mut media.stream_title, &mut media.stream_artist)
                };
                if title.is_some() {
                    *t = title;
                }
                if artist.is_some() {
                    *a = artist;
                }
                drop(guard);
                self.update_title();
            }
            PlayerEvent::EndOfStream => {
                // Loop: langsung dari awal lagi. Selain itu berhenti di
                // awal, siap diputar ulang dengan tombol play.
                if self.is_looping() {
                    self.player.seek(Duration::ZERO, true);
                    self.player.play();
                } else {
                    self.player.pause();
                    self.player.seek(Duration::ZERO, true);
                }
                self.mpris_seeked(Duration::ZERO);
            }
            PlayerEvent::Error(message) => {
                eprintln!("TuxPlayer: {message}");
                let first_line = message.lines().next().unwrap_or("The media could not be played");
                self.toasts.add_toast(adw::Toast::new(first_line));
                self.player.stop();
                self.preview.set_uri(None);
                self.controls.set_sensitive(false);
                self.set_media_actions_enabled(false);
                self.stack.set_visible_child_name("empty");
            }
        }
    }

    // ── Untuk test_hook ──────────────────────────────────────────────

    pub(crate) fn test_seek(&self, position: Duration) {
        self.seek_to(position);
    }

    /// Seolah mouse di atas seek bar pada `fraction` (0.0–1.0) lebarnya.
    pub(crate) fn test_hover_seek(&self, fraction: f64) {
        let trough = self.seek.range_rect();
        let x = f64::from(trough.x()) + fraction.clamp(0.0, 1.0) * f64::from(trough.width());
        self.show_seek_preview(x);
    }

    pub(crate) fn test_context_menu(&self) {
        let (w, h) = (self.stack.width(), self.stack.height());
        self.show_context_menu(f64::from(w) / 3.0, f64::from(h) / 6.0);
    }

    /// Tutup pratinjau seek bar dan menu klik kanan.
    pub(crate) fn test_close_popovers(&self) {
        self.preview.hide();
        self.context_menu.popdown();
    }

    /// Popover yang sedang tampil (pratinjau atau menu klik kanan).
    pub(crate) fn test_visible_popover(&self) -> Option<gtk::Popover> {
        [self.preview.popover(), self.context_menu.upcast_ref()]
            .into_iter()
            .find(|p| p.is_visible())
            .cloned()
    }

    pub(crate) fn test_shortcut(&self, action: &str) {
        match WidgetExt::activate_action(&self.window, action, None) {
            Ok(()) => self.show_shortcut_osd(action),
            Err(err) => eprintln!("tuxplayer: shortcut {action} failed: {err}"),
        }
    }

    pub(crate) fn test_set_playing(&self, playing: bool) {
        if playing {
            self.player.play();
        } else {
            self.player.pause();
        }
    }

    // ── MPRIS ────────────────────────────────────────────────────────

    fn has_media(&self) -> bool {
        self.controls.is_sensitive()
    }

    fn mpris_update(&self) {
        if let Some(mpris) = self.mpris.borrow().as_ref() {
            mpris.update();
        }
    }

    fn mpris_seeked(&self, position: Duration) {
        if let Some(mpris) = self.mpris.borrow().as_ref() {
            mpris.seeked(position);
        }
    }

    // ── Pembaruan tampilan ───────────────────────────────────────────

    fn update_title(&self) {
        let media = self.media.borrow();
        let title = media.display_title();
        let artist = media.display_artist();

        self.title.set_title(title);
        self.title.set_subtitle(artist);
        self.window.set_title(Some(&format!("{title} — TuxPlayer")));
        self.audio_page.set_title(title);
        // Deskripsi StatusPage berupa markup: "Tux & Teman" harus di-escape.
        self.audio_page
            .set_description(Some(&glib::markup_escape_text(artist)));
    }

    fn update_play_button(&self, state: gst::State) {
        let (icon, tooltip) = if state == gst::State::Playing {
            ("media-playback-pause-symbolic", "Pause (Space)")
        } else {
            ("media-playback-start-symbolic", "Play (Space)")
        };
        self.play_button.set_icon_name(icon);
        self.play_button.set_tooltip_text(Some(tooltip));
    }

    fn reset_time_display(&self) {
        self.seek.set_range(0.0, 1.0);
        self.seek.set_value(0.0);
        self.position_label.set_label(&format_time(Duration::ZERO));
        self.duration_label.set_label("--:--");
    }

    fn update_duration(&self) {
        match self.player.duration() {
            Some(duration) if !duration.is_zero() => {
                self.seek.set_range(0.0, duration.as_secs_f64());
                self.seek.set_sensitive(true);
                self.duration_label.set_label(&format_time(duration));
            }
            // Siaran langsung / durasi belum diketahui: tidak bisa di-seek.
            _ => {
                self.seek.set_sensitive(false);
                self.duration_label.set_label("--:--");
            }
        }
    }

    fn update_position(&self) {
        if self.user_is_seeking() {
            return;
        }
        if let Some(position) = self.player.position() {
            self.seek.set_value(position.as_secs_f64());
            self.position_label.set_label(&format_time(position));
        }
    }

    /// Ikon volume sekarang, dan apakah suaranya mati.
    fn volume_icon(&self) -> (&'static str, bool) {
        let value = self.volume.value();
        let muted = self.player.is_muted() || value <= 0.0;
        let icon = if muted {
            "audio-volume-muted-symbolic"
        } else if value < 0.34 {
            "audio-volume-low-symbolic"
        } else if value < 0.67 {
            "audio-volume-medium-symbolic"
        } else {
            "audio-volume-high-symbolic"
        };
        (icon, muted)
    }

    fn update_volume_icon(&self) {
        let (icon, muted) = self.volume_icon();
        self.mute_button.set_icon_name(icon);
        self.mute_button.set_tooltip_text(Some(if muted {
            "Unmute (M)"
        } else {
            "Mute (M)"
        }));
    }
}

/// Bagian menu berisi pilihan radio (`action` bernilai indeks track),
/// opsional diawali pilihan "mati" (indeks -1).
fn radio_section(action: &str, labels: &[String], off_label: Option<&str>) -> gio::Menu {
    let section = gio::Menu::new();
    if let Some(off) = off_label {
        let item = gio::MenuItem::new(Some(off), None);
        item.set_action_and_target_value(Some(action), Some(&(-1i32).to_variant()));
        section.append_item(&item);
    }
    for (index, label) in labels.iter().enumerate() {
        let item = gio::MenuItem::new(Some(label), None);
        item.set_action_and_target_value(Some(action), Some(&(index as i32).to_variant()));
        section.append_item(&item);
    }
    if labels.is_empty() && off_label.is_none() {
        section.append(Some("None"), None);
    }
    section
}

/// Item menu dengan shortcut-nya ditampilkan di kanan.
fn menu_item(label: &str, action: &str, accel: Option<&str>) -> gio::MenuItem {
    let item = gio::MenuItem::new(Some(label), Some(action));
    if let Some(accel) = accel {
        item.set_attribute_value("accel", Some(&accel.to_variant()));
    }
    item
}

fn control_button(icon: &str, tooltip: &str, action: &str) -> gtk::Button {
    gtk::Button::builder()
        .icon_name(icon)
        .tooltip_text(tooltip)
        .action_name(action)
        .css_classes(["flat", "circular"])
        // Klik tidak memindahkan fokus, supaya spasi/panah tetap jadi
        // shortcut player, bukan "tekan tombol terakhir yang diklik".
        .focus_on_click(false)
        .build()
}

fn time_label() -> gtk::Label {
    gtk::Label::builder()
        .label("0:00")
        .css_classes(["numeric", "caption-heading"])
        .build()
}

impl mpris::Provider for Window {
    fn snapshot(&self) -> mpris::Snapshot {
        let loaded = self.has_media();
        let media = self.media.borrow();
        let status = if !loaded {
            mpris::Status::Stopped
        } else if self.player.is_playing() {
            mpris::Status::Playing
        } else {
            mpris::Status::Paused
        };
        let artist = media.display_artist();
        mpris::Snapshot {
            status,
            track_number: self.track_number.get(),
            title: loaded.then(|| media.display_title().to_owned()),
            artist: (loaded && !artist.is_empty()).then(|| artist.to_owned()),
            url: loaded.then(|| media.uri.clone()),
            length: if loaded { self.player.duration() } else { None },
            volume: if self.player.is_muted() {
                0.0
            } else {
                self.volume.value()
            },
            can_play: loaded,
            can_seek: loaded && self.seek.is_sensitive(),
        }
    }

    fn position(&self) -> Option<Duration> {
        if self.has_media() {
            self.current_position()
        } else {
            None
        }
    }

    fn command(&self, command: mpris::Command) {
        use mpris::Command;

        let loaded = self.has_media();
        match command {
            Command::Play if loaded => self.player.play(),
            Command::Pause => self.player.pause(),
            Command::PlayPause if loaded => self.player.toggle(),
            Command::Stop if loaded => {
                self.player.pause();
                self.seek_to(Duration::ZERO);
            }
            Command::SeekBy(offset) if loaded => {
                self.osd.show_seek((offset as f64 / 1e6).round() as i64);
                if let Some(current) = self.current_position() {
                    let delta = Duration::from_micros(offset.unsigned_abs());
                    let target = if offset >= 0 {
                        current + delta
                    } else {
                        current.saturating_sub(delta)
                    };
                    self.seek_to(target);
                }
            }
            Command::SetPosition(position) if loaded => {
                if self.player.duration().is_none_or(|d| position <= d) {
                    self.seek_to(position);
                }
            }
            Command::OpenUri(uri) => self.open_file(&gio::File::for_uri(&uri)),
            // `value-changed` di slider yang meneruskan ke player.
            Command::SetVolume(volume) => {
                self.volume.set_value(volume);
                self.show_volume_osd();
            }
            Command::Raise => self.window.present(),
            Command::Quit => self.window.close(),
            _ => {}
        }
    }
}
