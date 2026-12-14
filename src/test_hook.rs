//! Hook pengembangan: `TUXPLAYER_TEST` menjalankan urutan langkah pada
//! jendela dan menyimpan snapshot-nya, untuk screenshot dan pengecekan
//! tampilan tanpa menyentuh desktop (lihat `scripts/headless.sh`).
//! Langkah dipisah `;`:
//!
//! ```text
//! open:PATH          buka berkas
//! wait:DETIK         tunggu (boleh pecahan, mis. 0.5)
//! seek:DETIK         lompat ke posisi itu
//! play | pause       putar / jeda
//! action:NAMA        aktifkan win.NAMA atau app.NAMA (tanpa awalan: win.)
//! action:NAMA=VAR    ... dengan parameter GVariant, mis. copy-frame=false
//! size:LxT           ubah ukuran jendela
//! snap:NAMA          simpan jendela ke $TMPDIR/tuxplayer-NAMA.png
//! quit               tutup aplikasi
//! ```

use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gtk::prelude::*;
use gtk::{gdk, gio, glib};

use crate::window::Window;

/// Jalankan skrip dari `TUXPLAYER_TEST`, kalau ada.
pub fn start(window: &Rc<Window>) {
    let Ok(script) = std::env::var("TUXPLAYER_TEST") else {
        return;
    };
    let steps: VecDeque<String> = script
        .split(';')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    let weak = Rc::downgrade(window);
    // Beri jendela waktu untuk tampil dulu.
    glib::timeout_add_local_once(Duration::from_millis(500), move || {
        if let Some(window) = weak.upgrade() {
            run(window, steps);
        }
    });
}

fn run(window: Rc<Window>, mut steps: VecDeque<String>) {
    let Some(step) = steps.pop_front() else {
        eprintln!("tuxplayer: skrip selesai");
        return;
    };
    let (name, arg) = step.split_once(':').unwrap_or((step.as_str(), ""));
    let mut delay = Duration::from_millis(100);

    match name {
        "open" => window.open_file(&gio::File::for_path(arg)),
        "wait" => delay = Duration::from_secs_f64(arg.parse().unwrap_or(1.0)),
        "seek" => window.test_seek(Duration::from_secs_f64(arg.parse().unwrap_or(0.0))),
        "play" => window.test_set_playing(true),
        "pause" => window.test_set_playing(false),
        "action" => {
            let (action, param) = match arg.split_once('=') {
                Some((a, p)) => (a, glib::Variant::parse(None, p).ok()),
                None => (arg, None),
            };
            let action = if action.contains('.') {
                action.to_owned()
            } else {
                format!("win.{action}")
            };
            if let Err(err) = WidgetExt::activate_action(&window.window, &action, param.as_ref()) {
                eprintln!("tuxplayer: aksi {action} gagal: {err}");
            }
        }
        "size" => {
            if let Some((w, h)) = arg.split_once('x')
                && let (Ok(w), Ok(h)) = (w.parse(), h.parse())
            {
                window.window.set_default_size(w, h);
            }
        }
        "snap" => match snap(&window.window, arg) {
            Some(path) => eprintln!("tuxplayer: snapshot {}", path.display()),
            None => eprintln!("tuxplayer: snapshot {arg} gagal"),
        },
        "quit" => {
            window.window.close();
            return;
        }
        other => eprintln!("tuxplayer: langkah tidak dikenal: {other}"),
    }

    glib::timeout_add_local_once(delay, move || run(window, steps));
}

fn snap(window: &adw::ApplicationWindow, name: &str) -> Option<PathBuf> {
    let paintable = gtk::WidgetPaintable::new(Some(window));
    let snapshot = gtk::Snapshot::new();
    paintable.snapshot(&snapshot, window.width() as f64, window.height() as f64);
    let node = snapshot.to_node()?;
    let texture: gdk::Texture = window.renderer()?.render_texture(&node, None);
    let path = glib::tmp_dir().join(format!("tuxplayer-{name}.png"));
    texture.save_to_png(&path).ok()?;
    Some(path)
}
