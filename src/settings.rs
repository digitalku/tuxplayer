//! Setelan yang diingat antar sesi, di `~/.config/tuxplayer/settings.ini`
//! (di Flatpak: `~/.var/app/com.digitalku.tuxplayer/config/tuxplayer/`).
//!
//! Sengaja berkas teks biasa, bukan GSettings, supaya `cargo run` dari
//! folder sumber jalan tanpa memasang skema dulu.

use std::path::PathBuf;

use gtk::glib;

const GROUP: &str = "player";
const VOLUME: &str = "volume";

fn path() -> PathBuf {
    glib::user_config_dir()
        .join("tuxplayer")
        .join("settings.ini")
}

/// Baca berkas setelan; kosong kalau belum ada atau rusak.
fn load() -> glib::KeyFile {
    let file = glib::KeyFile::new();
    let _ = file.load_from_file(path(), glib::KeyFileFlags::KEEP_COMMENTS);
    file
}

/// Volume terakhir (0.0–1.0, skala slider), kalau pernah disimpan.
pub fn volume() -> Option<f64> {
    let value = load().double(GROUP, VOLUME).ok()?;
    value.is_finite().then(|| value.clamp(0.0, 1.0))
}

pub fn save_volume(volume: f64) {
    let file = load();
    // Ditulis dua desimal: `set_double` menulis 17 digit (0.65000000000000002).
    file.set_string(GROUP, VOLUME, &format!("{:.2}", volume.clamp(0.0, 1.0)));
    let path = path();
    let result = match path.parent() {
        Some(dir) => std::fs::create_dir_all(dir).map_err(|e| e.to_string()),
        None => Ok(()),
    }
    .and_then(|()| file.save_to_file(&path).map_err(|e| e.to_string()));
    if let Err(err) = result {
        eprintln!("tuxplayer: could not save {}: {err}", path.display());
    }
}
