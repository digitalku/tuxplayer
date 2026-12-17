mod capture;
mod mpris;
mod osd;
mod player;
mod preview;
mod properties;
mod settings;
mod test_hook;
mod time;
mod tracks;
mod window;

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gdk, gio, glib};

use crate::window::Window;

const APP_ID: &str = "com.digitalku.tuxplayer";

/// Satu-satunya jendela aplikasi (dibuat saat pertama dibutuhkan).
type WindowSlot = Rc<RefCell<Option<Rc<Window>>>>;

fn main() -> glib::ExitCode {
    if let Err(err) = gst::init() {
        eprintln!("TuxPlayer: could not set up GStreamer: {err}");
        return glib::ExitCode::FAILURE;
    }

    // HANDLES_OPEN: `tuxplayer video.mkv` dan "Buka dengan" dari Files.
    // Kalau TuxPlayer sudah terbuka, berkas dikirim ke jendela yang ada.
    let app = adw::Application::builder()
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::HANDLES_OPEN)
        .build();

    let slot = WindowSlot::default();

    app.connect_startup(|app| {
        adw::StyleManager::default().set_color_scheme(adw::ColorScheme::PreferDark);
        load_css();
        setup_icons();
        setup_app_actions(app);
    });

    let s = slot.clone();
    app.connect_activate(move |app| {
        if let Some(win) = ensure_window(app, &s) {
            win.window.present();
        }
    });

    let s = slot.clone();
    app.connect_open(move |app, files, _hint| {
        if let Some(win) = ensure_window(app, &s) {
            if let Some(file) = files.first() {
                win.open_file(file);
            }
            win.window.present();
        }
    });

    // Ctrl+Q keluar tanpa `close-request`: simpan setelan yang tertunda.
    let s = slot.clone();
    app.connect_shutdown(move |_| {
        if let Some(win) = s.borrow().as_ref() {
            win.save_settings_now();
        }
    });

    app.run()
}

fn ensure_window(app: &adw::Application, slot: &WindowSlot) -> Option<Rc<Window>> {
    if let Some(win) = slot.borrow().as_ref() {
        return Some(win.clone());
    }
    match Window::new(app) {
        Ok(win) => {
            slot.replace(Some(win.clone()));
            test_hook::start(&win);
            Some(win)
        }
        Err(err) => {
            show_startup_error(app, &format!("{err:#}"));
            None
        }
    }
}

/// Jendela darurat kalau player tidak bisa dibuat (mis. plugin GStreamer
/// belum terpasang), supaya user yang membuka dari menu tetap tahu sebabnya.
fn show_startup_error(app: &adw::Application, message: &str) {
    eprintln!("TuxPlayer: {message}");
    let page = adw::StatusPage::builder()
        .icon_name("dialog-error-symbolic")
        .title("TuxPlayer Could Not Start")
        .description(glib::markup_escape_text(message))
        .build();
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&page));
    adw::ApplicationWindow::builder()
        .application(app)
        .title("TuxPlayer")
        .default_width(520)
        .default_height(360)
        .content(&toolbar)
        .build()
        .present();
}

/// Dijalankan dari folder sumber, ikon aplikasi belum terpasang.
fn setup_icons() {
    let dev = concat!(env!("CARGO_MANIFEST_DIR"), "/data/icons");
    if std::path::Path::new(dev).is_dir()
        && let Some(display) = gtk::gdk::Display::default()
    {
        gtk::IconTheme::for_display(&display).add_search_path(dev);
    }
}

fn load_css() {
    let provider = gtk::CssProvider::new();
    provider.load_from_string(include_str!("../data/style.css"));
    gtk::style_context_add_provider_for_display(
        &gdk::Display::default().expect("butuh display"),
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
}

fn setup_app_actions(app: &adw::Application) {
    let about = gio::SimpleAction::new("about", None);
    let a = app.clone();
    about.connect_activate(move |_, _| {
        let dialog = adw::AboutDialog::builder()
            .application_name("TuxPlayer")
            .application_icon(APP_ID)
            .version(env!("CARGO_PKG_VERSION"))
            .developer_name("Digitalku")
            .comments("A video and music player for GNOME, written in Rust with GTK 4 and GStreamer.")
            .license_type(gtk::License::Gpl30)
            .build();
        dialog.present(a.active_window().as_ref());
    });

    let shortcuts = gio::SimpleAction::new("shortcuts", None);
    let a = app.clone();
    shortcuts.connect_activate(move |_, _| {
        window::shortcuts_dialog().present(a.active_window().as_ref());
    });
    app.add_action(&shortcuts);
    app.set_accels_for_action("app.shortcuts", &["<Control>question"]);

    let quit = gio::SimpleAction::new("quit", None);
    let a = app.clone();
    quit.connect_activate(move |_, _| a.quit());

    app.add_action(&about);
    app.add_action(&quit);
    app.set_accels_for_action("app.quit", &["<Control>q"]);
    app.set_accels_for_action("win.open", &["<Control>o"]);
    app.set_accels_for_action("win.copy-frame(false)", &[window::COPY_FRAME_ACCEL]);
    app.set_accels_for_action(
        "win.copy-timestamp(int64 -1)",
        &[window::COPY_TIMESTAMP_ACCEL],
    );
}
