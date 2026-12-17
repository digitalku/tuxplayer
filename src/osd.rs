//! Indikator kecil di atas video saat shortcut ditekan (⏩ +5 s, 🔊 75 %),
//! lalu memudar sendiri.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gtk::glib;
use gtk::prelude::*;

/// Lama indikator tampil setelah tombol terakhir ditekan.
const SHOW_FOR: Duration = Duration::from_millis(800);

#[derive(Default)]
struct State {
    hide: RefCell<Option<glib::SourceId>>,
    /// Jumlah detik seek berturut-turut selama indikator masih tampil, supaya
    /// → → → tampil sebagai +15 s.
    seek_total: Cell<i64>,
}

pub struct Osd {
    revealer: gtk::Revealer,
    icon: gtk::Image,
    label: gtk::Label,
    state: Rc<State>,
}

impl Osd {
    pub fn new() -> Self {
        let icon = gtk::Image::builder().pixel_size(24).build();
        let label = gtk::Label::builder().css_classes(["numeric"]).build();
        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(10)
            .css_classes(["osd", "key-osd"])
            .build();
        content.append(&icon);
        content.append(&label);

        let revealer = gtk::Revealer::builder()
            .transition_type(gtk::RevealerTransitionType::Crossfade)
            .transition_duration(150)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Center)
            // Klik tetap sampai ke video di bawahnya.
            .can_target(false)
            .child(&content)
            .build();

        Self {
            revealer,
            icon,
            label,
            state: Rc::default(),
        }
    }

    /// Widget untuk `gtk::Overlay` di atas video.
    pub fn widget(&self) -> &gtk::Revealer {
        &self.revealer
    }

    /// Tampilkan ikon + teks, lalu sembunyikan setelah `SHOW_FOR`.
    pub fn show(&self, icon: Option<&str>, text: &str) {
        self.state.seek_total.set(0);
        self.present(icon, text);
    }

    /// Seek maju (`seconds > 0`) atau mundur, dijumlahkan dengan seek searah
    /// sebelumnya selama indikator masih tampil.
    pub fn show_seek(&self, seconds: i64) {
        let total = self.state.seek_total.get();
        let same_direction = total.signum() == seconds.signum();
        let total = if self.revealer.reveals_child() && same_direction {
            total + seconds
        } else {
            seconds
        };
        let (icon, sign) = if total >= 0 {
            ("media-seek-forward-symbolic", '+')
        } else {
            ("media-seek-backward-symbolic", '−')
        };
        self.present(Some(icon), &format!("{sign}{} s", total.unsigned_abs()));
        self.state.seek_total.set(total);
    }

    fn present(&self, icon: Option<&str>, text: &str) {
        self.icon.set_icon_name(icon);
        self.icon.set_visible(icon.is_some());
        self.label.set_label(text);
        self.revealer.set_reveal_child(true);

        if let Some(source) = self.state.hide.take() {
            source.remove();
        }
        let revealer = self.revealer.downgrade();
        let state = Rc::downgrade(&self.state);
        let source = glib::timeout_add_local_once(SHOW_FOR, move || {
            if let Some(state) = state.upgrade() {
                // Sumber ini sudah selesai: lupakan id-nya, jangan di-remove.
                state.hide.take();
                state.seek_total.set(0);
            }
            if let Some(revealer) = revealer.upgrade() {
                revealer.set_reveal_child(false);
            }
        });
        self.state.hide.replace(Some(source));
    }
}
