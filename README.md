# TuxPlayer

Pemutar video dan musik untuk desktop Linux, bergaya GNOME (GTK4 +
libadwaita), ditulis dengan Rust dan memakai GStreamer.

## Fitur

- Putar video dan audio; buka lewat tombol, Ctrl+O, seret berkas ke jendela,
  atau `tuxplayer berkas.mkv`.
- Maju/mundur 5 detik, volume, bisukan, layar penuh (kontrol hilang sendiri).
- Klik kanan di video:
  - **Salin Frame Ini**: gambar frame saat itu ke clipboard (Ctrl+C).
  - **Salin Timestamp**: menit dan detik saat itu, mis. `12:34` (Ctrl+Shift+C).
- Pilih track audio dan subtitle (tombol subtitle di kiri bawah, atau A / V).
  Subtitle di sebelah video (`film.srt`, `film.id.srt`, ...) dimuat otomatis,
  dan subtitle lain bisa dimuat dari berkas (`.srt`, `.ass`, `.ssa`, `.vtt`, `.sub`).
- MPRIS: muncul di panel media GNOME dan bisa dikontrol tombol media keyboard
  atau `playerctl`.

## Pintasan keyboard

Daftar lengkapnya ada di menu → **Pintasan Keyboard** (Ctrl+?).

| Tombol | Fungsi |
|---|---|
| Spasi / K | Putar / jeda |
| ← / → | Mundur / maju 5 detik |
| ↑ / ↓ | Volume |
| M | Bisukan |
| A / V | Ganti track audio / subtitle |
| F / F11, Esc | Layar penuh, keluar |
| Ctrl+C / Ctrl+Shift+C | Salin frame / timestamp |
| Ctrl+O, Ctrl+Q | Buka berkas, keluar |

## Build dan pasang (Ubuntu)

Paket yang dibutuhkan:

```sh
sudo apt install build-essential pkgconf libgtk-4-dev libadwaita-1-dev \
  libgstreamer1.0-dev gstreamer1.0-gtk4 gstreamer1.0-gl \
  gstreamer1.0-plugins-good gstreamer1.0-plugins-bad \
  gstreamer1.0-plugins-ugly gstreamer1.0-libav
```

Rust 1.88 atau lebih baru (edition 2024), mis. lewat [rustup](https://rustup.rs).

Jalankan langsung dari folder sumber:

```sh
cargo run -- /path/ke/video.mkv
```

Pasang untuk pengguna ini (ke `~/.local`, tanpa sudo), lengkap dengan ikon dan
entri di daftar aplikasi:

```sh
scripts/install.sh
```

Hapus lagi dengan `scripts/install.sh uninstall`.

## Screenshot

`scripts/screenshots.sh <folder-scratch>` membuat media demo (pemandangan
senja buatan sendiri, tanpa urusan lisensi), menjalankan TuxPlayer di GNOME
Shell headless lewat `scripts/headless.sh`, dan menulis
`docs/screenshots/*.png` (1100×760) yang dipakai metainfo.

## Lisensi

GPL-3.0-or-later.
