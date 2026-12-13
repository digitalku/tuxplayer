//! Mengambil frame video yang sedang tampil sebagai gambar.

use gtk::prelude::*;
use gtk::{gdk, graphene, gsk};

/// Render frame yang sedang tampil di `paintable` menjadi tekstur dengan
/// resolusi asli video (bukan ukuran jendela).
///
/// Lewat renderer GTK (bukan GStreamer), jadi tetap jalan walau frame ada
/// di memori GPU, dan yang tersalin persis yang dilihat user.
pub fn render_frame(paintable: &gdk::Paintable, renderer: &gsk::Renderer) -> Option<gdk::Texture> {
    // Ambil salinan beku dulu supaya frame tidak berganti di tengah render.
    let image = paintable.current_image();
    let width = image.intrinsic_width();
    let height = image.intrinsic_height();
    if width <= 0 || height <= 0 {
        return None;
    }

    let snapshot = gtk::Snapshot::new();
    image.snapshot(&snapshot, f64::from(width), f64::from(height));
    let node = snapshot.to_node()?;
    let viewport = graphene::Rect::new(0.0, 0.0, width as f32, height as f32);
    Some(renderer.render_texture(&node, Some(&viewport)))
}
