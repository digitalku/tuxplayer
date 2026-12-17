//! Mengambil frame video yang sedang tampil sebagai gambar.

use gtk::prelude::*;
use gtk::{gdk, graphene, gsk};

/// Render frame yang sedang tampil di `paintable` menjadi tekstur dengan
/// resolusi asli video (bukan ukuran jendela).
///
/// Lewat renderer GTK (bukan GStreamer), jadi tetap jalan walau frame ada
/// di memori GPU, dan yang tersalin persis yang dilihat user.
pub fn render_frame(paintable: &gdk::Paintable, renderer: &gsk::Renderer) -> Option<gdk::Texture> {
    render(paintable, renderer, None)
}

/// Seperti `render_frame`, tapi diperkecil ke lebar `width` piksel (tinggi
/// mengikuti rasio video), untuk gambar pratinjau.
pub fn render_frame_scaled(
    paintable: &gdk::Paintable,
    renderer: &gsk::Renderer,
    width: i32,
) -> Option<gdk::Texture> {
    render(paintable, renderer, Some(width))
}

fn render(
    paintable: &gdk::Paintable,
    renderer: &gsk::Renderer,
    width: Option<i32>,
) -> Option<gdk::Texture> {
    // Ambil salinan beku dulu supaya frame tidak berganti di tengah render.
    let image = paintable.current_image();
    let (mut w, mut h) = (image.intrinsic_width(), image.intrinsic_height());
    if w <= 0 || h <= 0 {
        return None;
    }
    if let Some(target) = width.filter(|t| *t < w) {
        h = ((f64::from(target) * f64::from(h) / f64::from(w)).round() as i32).max(1);
        w = target;
    }

    let snapshot = gtk::Snapshot::new();
    image.snapshot(&snapshot, f64::from(w), f64::from(h));
    let node = snapshot.to_node()?;
    let viewport = graphene::Rect::new(0.0, 0.0, w as f32, h as f32);
    Some(renderer.render_texture(&node, Some(&viewport)))
}
