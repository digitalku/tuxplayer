//! Pratinjau frame saat mouse di atas seek bar (gaya YouTube).
//!
//! Memakai `playbin` kedua yang terpisah dari player utama, selalu dijeda,
//! tanpa audio dan subtitle, jadi video yang sedang diputar tidak terganggu.
//! Pipeline baru dimuat saat seek bar pertama kali disorot.
//!
//! Seperti YouTube, gambarnya tidak mengikuti setiap frame: video dibagi
//! menjadi slot (durasi/200, 1–10 detik) dan gambar baru diminta hanya saat
//! mouse pindah slot. Label waktunya tetap mengikuti mouse. Gambar yang
//! sudah di-decode disimpan kecil per slot, jadi bolak-balik di seek bar
//! langsung tampil; selama gambar slot baru belum siap, gambar sebelumnya
//! tetap tampil (tidak berkedip).
//!
//! Gambar berganti paling cepat tiap `THROTTLE`: saat mouse digeser cepat,
//! slot yang hanya dilewati tidak ditampilkan semua (seperti YouTube), tapi
//! slot terakhir tempat mouse berhenti selalu tampil.
//!
//! Seek-nya ke keyframe terdekat (cepat, tapi bisa meleset beberapa detik
//! di video dengan keyframe jarang). Paling banyak satu seek berjalan: slot
//! yang diminta selama itu ditampung, dan hanya yang terakhir dijalankan.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

use anyhow::Result;
use gst::prelude::*;
use gtk::prelude::*;
use gtk::{gdk, glib};

use crate::capture;
use crate::player::{make_playbin, make_video_sink, seek_now, set_flag};
use crate::time::format_time;

/// Lebar gambar pratinjau; tingginya mengikuti rasio video.
const WIDTH: i32 = 176;

/// Jarak antar-gambar pratinjau: durasi dibagi ini, dibatasi `MIN_STEP`
/// sampai `MAX_STEP`.
const SLOTS: u32 = 200;
const MIN_STEP: Duration = Duration::from_secs(1);
const MAX_STEP: Duration = Duration::from_secs(10);

/// Batas jumlah gambar di cache (≈140 kB per gambar di layar 2×).
const CACHE_LIMIT: usize = 300;

/// Selang minimal antar-pergantian gambar saat mouse digeser.
const THROTTLE: Duration = Duration::from_millis(150);

/// Jarak pratinjau dari seek bar, ke atas.
const LIFT: i32 = 10;

struct Inner {
    playbin: gst::Element,
    /// Paintable sink pipeline pratinjau (tidak ditampilkan langsung: gambar
    /// diambil darinya per slot).
    paintable: gdk::Paintable,
    /// Seek bar; renderer-nya dipakai untuk memperkecil gambar.
    parent: glib::WeakRef<gtk::Widget>,

    /// Berkas yang dipratinjau (dimuat saat pertama dibutuhkan).
    uri: RefCell<Option<String>>,
    loaded: Cell<bool>,
    /// Pipeline gagal (codec tidak ada, dll): jangan dicoba lagi untuk
    /// berkas ini, cukup tampilkan waktunya.
    failed: Cell<bool>,
    step: Cell<Duration>,

    /// Sedang preroll atau seek: slot baru ditampung di `pending`.
    busy: Cell<bool>,
    pending: Cell<Option<u64>>,
    /// Slot yang sedang di-decode.
    decoding: Cell<Option<u64>>,
    /// Slot yang sedang ditampilkan / ditunggu gambarnya.
    wanted: Cell<Option<u64>>,
    /// Slot di bawah mouse yang belum boleh tampil karena `THROTTLE`.
    target: Cell<Option<u64>>,
    last_change: Cell<Option<Instant>>,
    throttle: RefCell<Option<glib::SourceId>>,
    cache: RefCell<HashMap<u64, gdk::Texture>>,

    popover: gtk::Popover,
    frame: gtk::Box,
    picture: gtk::Picture,
    label: gtk::Label,
}

pub struct Preview {
    inner: Rc<Inner>,
    _bus_watch: gst::bus::BusWatchGuard,
}

impl Preview {
    /// `parent` adalah seek bar; pratinjau muncul di atasnya.
    pub fn new(parent: &impl IsA<gtk::Widget>) -> Result<Self> {
        let (video_sink, paintable) = make_video_sink()?;
        let playbin = make_playbin(&video_sink)?;
        playbin.set_property("audio-sink", gst::ElementFactory::make("fakesink").build()?);
        set_flag(&playbin, "audio", false);
        set_flag(&playbin, "text", false);

        let picture = gtk::Picture::builder()
            .content_fit(gtk::ContentFit::Contain)
            .width_request(WIDTH)
            .height_request(WIDTH * 9 / 16)
            .build();
        // Gambar slot dirender 2× di layar HiDPI; Clamp membatasi lebarnya
        // supaya tetap `WIDTH` piksel logis.
        let clamp = adw::Clamp::builder()
            .maximum_size(WIDTH)
            .tightening_threshold(WIDTH)
            .child(&picture)
            .build();
        let frame = gtk::Box::builder()
            .css_classes(["seek-preview-frame"])
            .overflow(gtk::Overflow::Hidden)
            .build();
        frame.append(&clamp);
        let label = gtk::Label::builder()
            .css_classes(["numeric", "caption-heading"])
            .build();
        let content = gtk::Box::new(gtk::Orientation::Vertical, 4);
        content.append(&frame);
        content.append(&label);

        let popover = gtk::Popover::builder()
            .has_arrow(false)
            .autohide(false)
            .can_focus(false)
            .can_target(false)
            .position(gtk::PositionType::Top)
            .css_classes(["seek-preview"])
            .child(&content)
            .build();
        popover.set_offset(0, -LIFT);
        popover.set_parent(parent);

        let inner = Rc::new(Inner {
            playbin,
            paintable,
            parent: parent.upcast_ref::<gtk::Widget>().downgrade(),
            uri: RefCell::default(),
            loaded: Cell::new(false),
            failed: Cell::new(false),
            step: Cell::new(MIN_STEP),
            busy: Cell::new(false),
            pending: Cell::new(None),
            decoding: Cell::new(None),
            wanted: Cell::new(None),
            target: Cell::new(None),
            last_change: Cell::new(None),
            throttle: RefCell::default(),
            cache: RefCell::default(),
            popover,
            frame,
            picture,
            label,
        });

        let bus = inner.playbin.bus().expect("playbin always has a bus");
        let weak = Rc::downgrade(&inner);
        let bus_watch = bus
            .add_watch_local(move |_, msg| {
                let Some(inner) = weak.upgrade() else {
                    return glib::ControlFlow::Break;
                };
                match msg.view() {
                    gst::MessageView::AsyncDone(_) => on_async_done(&inner),
                    gst::MessageView::Error(err) => {
                        eprintln!("tuxplayer: preview: {}", err.error());
                        inner.failed.set(true);
                        inner.busy.set(false);
                        inner.pending.set(None);
                        inner.decoding.set(None);
                        let _ = inner.playbin.set_state(gst::State::Null);
                    }
                    _ => {}
                }
                glib::ControlFlow::Continue
            })
            .expect("a bus can only have one watch");

        Ok(Self {
            inner,
            _bus_watch: bus_watch,
        })
    }

    /// Berkas baru dibuka (atau `None`: tidak ada). Pipeline dan gambar
    /// lama dilepas; yang baru dimuat saat seek bar disorot.
    pub fn set_uri(&self, uri: Option<&str>) {
        let inner = &self.inner;
        self.hide();
        let _ = inner.playbin.set_state(gst::State::Null);
        inner.uri.replace(uri.map(str::to_owned));
        inner.loaded.set(false);
        inner.failed.set(false);
        inner.busy.set(false);
        inner.pending.set(None);
        inner.decoding.set(None);
        inner.wanted.set(None);
        inner.last_change.set(None);
        inner.cache.borrow_mut().clear();
        inner.picture.set_paintable(None::<&gdk::Paintable>);
        inner.picture.set_size_request(WIDTH, WIDTH * 9 / 16);
    }

    /// Tampilkan pratinjau untuk `position` di titik `x` seek bar. Tanpa
    /// video (berkas audio) yang tampil hanya waktunya.
    pub fn show(&self, x: f64, position: Duration, duration: Duration, has_video: bool) {
        let inner = &self.inner;
        inner.label.set_label(&format_time(position));
        let with_picture = has_video && !inner.failed.get();
        inner.frame.set_visible(with_picture);
        if with_picture {
            let step = (duration / SLOTS).clamp(MIN_STEP, MAX_STEP);
            if step != inner.step.replace(step) {
                inner.cache.borrow_mut().clear();
            }
            let slot = (position.as_secs_f64() / step.as_secs_f64()) as u64;
            change_slot(&self.inner, slot);
        }
        inner
            .popover
            .set_pointing_to(Some(&gdk::Rectangle::new(x as i32, 0, 1, 1)));
        if !inner.popover.is_visible() {
            inner.popover.popup();
        }
    }

    pub fn hide(&self) {
        cancel_throttle(&self.inner);
        let popover = &self.inner.popover;
        if popover.is_visible() {
            popover.popdown();
        }
    }

    /// Lepas popover dari seek bar (saat jendela ditutup).
    pub fn unparent(&self) {
        self.inner.popover.unparent();
    }

    /// Untuk test_hook: popover pratinjau.
    pub(crate) fn popover(&self) -> &gtk::Popover {
        &self.inner.popover
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        cancel_throttle(&self.inner);
        let _ = self.inner.playbin.set_state(gst::State::Null);
    }
}

/// Mouse berada di `slot`. Kalau gambar terakhir berganti kurang dari
/// `THROTTLE` yang lalu, tunggu sampai selang itu lewat, lalu tampilkan slot
/// tempat mouse berada saat itu.
fn change_slot(inner: &Rc<Inner>, slot: u64) {
    inner.target.set(Some(slot));
    if inner.throttle.borrow().is_some() {
        return;
    }
    let wait = inner
        .last_change
        .get()
        .map(|t| THROTTLE.saturating_sub(t.elapsed()))
        .unwrap_or_default();
    if wait.is_zero() {
        apply_target(inner);
        return;
    }
    let weak = Rc::downgrade(inner);
    let source = glib::timeout_add_local_once(wait, move || {
        if let Some(inner) = weak.upgrade() {
            // Sumber ini sudah selesai: lupakan id-nya, jangan di-remove.
            inner.throttle.take();
            apply_target(&inner);
        }
    });
    inner.throttle.replace(Some(source));
}

fn apply_target(inner: &Inner) {
    let Some(slot) = inner.target.take() else {
        return;
    };
    if inner.wanted.replace(Some(slot)) != Some(slot) {
        inner.last_change.set(Some(Instant::now()));
        request(inner, slot);
    }
}

fn cancel_throttle(inner: &Inner) {
    if let Some(source) = inner.throttle.take() {
        source.remove();
    }
    inner.target.set(None);
}

/// Slot di bawah mouse berganti: tampilkan dari cache, atau minta di-decode
/// (gambar sebelumnya tetap tampil sampai yang baru siap).
fn request(inner: &Inner, slot: u64) {
    if let Some(texture) = inner.cache.borrow().get(&slot) {
        set_picture(inner, texture);
        return;
    }
    if inner.failed.get() {
        return;
    }
    if !inner.loaded.get() {
        let uri = inner.uri.borrow();
        let Some(uri) = uri.as_deref() else { return };
        inner.playbin.set_property("uri", uri);
        inner.loaded.set(true);
        inner.busy.set(true);
        inner.pending.set(Some(slot));
        if inner.playbin.set_state(gst::State::Paused).is_err() {
            inner.failed.set(true);
        }
        return;
    }
    if inner.busy.get() {
        inner.pending.set(Some(slot));
    } else {
        start_seek(inner, slot);
    }
}

fn start_seek(inner: &Inner, slot: u64) {
    let position = inner.step.get() * slot as u32;
    inner.decoding.set(Some(slot));
    // Seek yang ditolak tidak akan mengirim `AsyncDone`: jangan sampai
    // `busy` tertahan selamanya.
    let started = seek_now(&inner.playbin, position, false, 1.0);
    inner.busy.set(started);
    if !started {
        inner.decoding.set(None);
    }
}

/// Preroll atau seek selesai. Frame barunya diserahkan sink ke paintable
/// lewat main loop juga, jadi gambar diambil di idle sesudahnya (prioritas
/// lebih rendah), supaya bukan frame sebelumnya yang tertangkap.
fn on_async_done(inner: &Rc<Inner>) {
    let weak: Weak<Inner> = Rc::downgrade(inner);
    glib::idle_add_local_once(move || {
        let Some(inner) = weak.upgrade() else { return };
        if let Some(slot) = inner.decoding.take() {
            store_frame(&inner, slot);
        }
        inner.busy.set(false);
        if let Some(slot) = inner.pending.take()
            && inner.wanted.get() == Some(slot)
            && !inner.cache.borrow().contains_key(&slot)
        {
            start_seek(&inner, slot);
        }
    });
}

fn store_frame(inner: &Inner, slot: u64) {
    let Some(parent) = inner.parent.upgrade() else {
        return;
    };
    let Some(renderer) = parent.native().and_then(|n| n.renderer()) else {
        return;
    };
    let width = WIDTH * parent.scale_factor().max(1);
    let Some(texture) = capture::render_frame_scaled(&inner.paintable, &renderer, width) else {
        return;
    };
    let mut cache = inner.cache.borrow_mut();
    if cache.len() >= CACHE_LIMIT {
        cache.clear();
    }
    cache.insert(slot, texture.clone());
    drop(cache);
    if inner.wanted.get() == Some(slot) {
        set_picture(inner, &texture);
    }
}

/// Tinggi gambar ikut rasio video; video tegak dibatasi setinggi lebarnya.
fn set_picture(inner: &Inner, texture: &gdk::Texture) {
    let height = (f64::from(WIDTH) * f64::from(texture.height()) / f64::from(texture.width()))
        .round()
        .clamp(60.0, f64::from(WIDTH)) as i32;
    inner.picture.set_size_request(WIDTH, height);
    inner.picture.set_paintable(Some(texture));
}
