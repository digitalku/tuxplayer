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
//! key:NAMA           seperti shortcut keyboard win.NAMA (dengan indikator OSD)
//! hover:PECAHAN      mouse di atas seek bar, mis. hover:0.5 di tengahnya
//! menu               buka menu klik kanan di kiri atas video
//! leave              tutup pratinjau dan menu klik kanan
//! snappop:NAMA       simpan popover yang tampil (pratinjau / menu klik kanan)
//! size:LxT           ubah ukuran jendela
//! snap:NAMA          simpan jendela ke $TMPDIR/tuxplayer-NAMA.png, bersama
//!                    popover yang sedang tampil di posisinya
//! quit               tutup aplikasi
//! ```

use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gtk::prelude::*;
use gtk::{gdk, gio, glib, graphene};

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
        eprintln!("tuxplayer: script done");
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
                eprintln!("tuxplayer: action {action} failed: {err}");
            }
        }
        "key" => window.test_shortcut(&format!("win.{arg}")),
        "hover" => window.test_hover_seek(arg.parse().unwrap_or(0.5)),
        "menu" => window.test_context_menu(),
        "leave" => window.test_close_popovers(),
        "snappop" => match window.test_visible_popover().and_then(|p| snap(&p, arg)) {
            Some(path) => eprintln!("tuxplayer: snapshot {}", path.display()),
            None => eprintln!("tuxplayer: snapshot {arg} failed (no popover shown)"),
        },
        "size" => {
            if let Some((w, h)) = arg.split_once('x')
                && let (Ok(w), Ok(h)) = (w.parse(), h.parse())
            {
                window.window.set_default_size(w, h);
            }
        }
        "snap" => match snap_window(&window, arg) {
            Some(path) => eprintln!("tuxplayer: snapshot {}", path.display()),
            None => eprintln!("tuxplayer: snapshot {arg} failed"),
        },
        "quit" => {
            window.window.close();
            return;
        }
        other => eprintln!("tuxplayer: unknown step: {other}"),
    }

    glib::timeout_add_local_once(delay, move || run(window, steps));
}

fn snap(widget: &impl IsA<gtk::Widget>, name: &str) -> Option<PathBuf> {
    let snapshot = gtk::Snapshot::new();
    draw(&snapshot, widget);
    save(snapshot, widget, name)
}

/// Jendela beserta popover yang tampil (pratinjau seek bar, menu klik kanan).
/// Popover punya surface sendiri, jadi tidak ikut tergambar bersama jendela:
/// ia digambar di atasnya, di posisi yang dilaporkan compositor.
fn snap_window(window: &Window, name: &str) -> Option<PathBuf> {
    let win = &window.window;
    let snapshot = gtk::Snapshot::new();
    draw(&snapshot, win);
    if let Some(popover) = window.test_visible_popover()
        && let Some(popup) = popover
            .surface()
            .and_then(|s| s.downcast::<gdk::Popup>().ok())
    {
        let (win_x, win_y) = win.surface_transform();
        let (pop_x, pop_y) = popover.surface_transform();
        let x = f64::from(popup.position_x()) + pop_x - win_x;
        let y = f64::from(popup.position_y()) + pop_y - win_y;
        snapshot.save();
        snapshot.translate(&graphene::Point::new(x as f32, y as f32));
        draw(&snapshot, &popover);
        snapshot.restore();
    }
    save(snapshot, win, name)
}

fn draw(snapshot: &gtk::Snapshot, widget: &impl IsA<gtk::Widget>) {
    let paintable = gtk::WidgetPaintable::new(Some(widget));
    paintable.snapshot(snapshot, widget.width() as f64, widget.height() as f64);
}

fn save(snapshot: gtk::Snapshot, widget: &impl IsA<gtk::Widget>, name: &str) -> Option<PathBuf> {
    let node = snapshot.to_node()?;
    let renderer = widget.native()?.renderer()?;
    // Hanya area jendela: popover yang menjorok keluar dipotong.
    let viewport = graphene::Rect::new(0.0, 0.0, widget.width() as f32, widget.height() as f32);
    let texture: gdk::Texture = renderer.render_texture(&node, Some(&viewport));
    let path = glib::tmp_dir().join(format!("tuxplayer-{name}.png"));
    texture.save_to_png(&path).ok()?;
    Some(path)
}
