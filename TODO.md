# TODO TuxPlayer

## 1. Preview thumbnail saat hover di seek bar ✅ (2026-12-17)

`src/preview.rs`: `playbin` kedua yang terpisah dari pemutar utama, selalu
dijeda, tanpa audio dan subtitle. Tidak ada crate baru.

- [x] Pipeline baru dimuat saat seek bar pertama kali disorot (bukan saat berkas dibuka), dilepas
      (`Null`) saat berkas diganti, gagal diputar, atau jendela ditutup
- [x] Bertahap seperti YouTube (permintaan user 2026-12-17): video dibagi slot (durasi/200,
      1–10 detik); gambar baru diminta hanya saat mouse pindah slot, label waktu tetap mengikuti
      mouse. Gambar lama tetap tampil sampai yang baru siap (tidak berkedip)
- [x] Cache gambar kecil per slot (lebar 176 × skala layar, maks. 300 gambar): bolak-balik di
      seek bar langsung tampil. Dikosongkan saat berkas diganti
- [x] Seek ke keyframe terdekat. Seek kedua "tepat" saat mouse diam dibuang, karena membuat
      gambar meloncat dua kali; akibatnya di video dengan keyframe jarang gambar bisa meleset
      beberapa detik (YouTube juga tidak persis)
- [x] Paling banyak satu seek berjalan; slot yang diminta selama itu ditampung, hanya yang terakhir
      dijalankan (aman untuk video besar/4K)
- [x] Gambar diambil di idle sesudah `AsyncDone`, supaya bukan frame sebelumnya yang tertangkap
- [x] Popover 10 px lebih ke atas dari seek bar (`set_offset`)
- [x] Saat mouse digeser cepat, gambar berganti paling cepat tiap 150 ms (seperti YouTube, permintaan
      user 2026-12-17); slot tempat mouse berhenti selalu tampil. Label waktu tetap tanpa jeda
- [x] Posisi dari `range_rect()` (area trough), sama seperti saat seek bar diklik
- [x] Popover tanpa panah, lebar 176 px, tinggi ikut rasio video (`adw::Clamp`, karena ukuran
      natural `gtk::Picture` = ukuran asli video), label waktu di bawahnya
- [x] File audio dan pipeline yang gagal: hanya waktu yang tampil
- [x] Tetap tampil saat seek bar di-drag
- [ ] Coba di video panjang (film) dan 4K di laptop asli; cek terasa cukup cepat

## 2. Volume tersimpan setelah aplikasi ditutup ✅ (2026-12-17)

- [x] Modul `src/settings.rs`: `glib::KeyFile` di `glib::user_config_dir()/tuxplayer/settings.ini`,
      grup `[player]`, kunci `volume`, ditulis dua desimal (`volume=0.60`)
- [x] `Window::new` memuat volume tersimpan (bawaan 1.0), meneruskannya ke player, ikon ikut menyesuaikan
- [x] Simpan 500 ms setelah slider diam; juga langsung saat jendela ditutup dan saat
      `app.quit` (Ctrl+Q) lewat `connect_shutdown`
- [x] Volume dari MPRIS / media keys ikut tersimpan (lewat slider yang sama)
- [x] Mute tidak disimpan
- [x] Tes headless: tunggu lalu tutup, tutup langsung, Ctrl+Q langsung; buka lagi, slider di nilai tersimpan
- [ ] Cek di build Flatpak (`~/.var/app/com.digitalku.tuxplayer/config/tuxplayer/settings.ini`)

## 3. Subtitle lebih jelas: font sans, lebih besar ✅ (2026-12-17)

Penyebab: `playbin` tidak diberi font, jadi `textoverlay` jatuh ke font bawaan
fontconfig yang serif.

- [x] `subtitle-font-desc` = `"Cantarell, Noto Sans, Sans Bold 16"` di `Player::new` (`src/player.rs`).
      Cantarell ada di runtime Flatpak GNOME 51; di Ubuntu host tidak ada, jadi pakai Noto Sans
- [x] Ukuran: 24 terlalu besar (dua kali lipat); 16 ≈ 1,3× ukuran lama, sama besar di 480p, 720p
      dan 1080p karena `auto-resize`
- [x] Garis tepi dan bayangan: sudah menyala secara bawaan
- [x] ~~`shaded-background`~~: dicoba, tidak tergambar karena video lewat GPU (`glsinkbin`),
      jadi tidak dipakai
- [ ] Tes .ass/.ssa (seharusnya tetap memakai gaya dari berkasnya) dan subtitle teks di dalam MKV
- [ ] Cek tampilan Cantarell di build Flatpak; ambil ulang screenshot `docs/screenshots/` saat rilis
- [ ] Nanti (opsional): ukuran subtitle bisa diatur dari menu (Kecil/Sedang/Besar),
      disimpan di `settings.ini` yang sama dengan volume

## 4. Menu klik kanan lebih lengkap ✅ (2026-12-17)

`show_context_menu` di `src/window.rs`, per bagian dengan garis pemisah:
```
Play / Pause                Space
Fullscreen                  F            (hanya video)
─────────────────────────────
Copy Screenshot             Ctrl+C       (hanya video)
Save Screenshot As…                      (hanya video)
Copy Timestamp (0:04)       Shift+Ctrl+C
─────────────────────────────
Audio ▸                                  (kalau track audio > 1)
Subtitles ▸  (Off, track, Load Subtitles from File…; hanya video)
─────────────────────────────
Playback Speed ▸  0.5× / 0.75× / Normal / 1.25× / 1.5× / 2×
Loop (centang)
─────────────────────────────
Show in Files                            (hanya berkas lokal)
Properties
Open File…                  Ctrl+O
```

- [x] Save Screenshot As…: frame dan posisi saat klik kanan, nama bawaan `Judul 1m17s.png`
      di folder Pictures, `gtk::FileDialog` (portal di Flatpak)
- [x] Playback Speed: seek dengan `rate`; kecepatan dibawa semua seek berikutnya (termasuk loop dan
      muat ulang subtitle), kembali ke Normal saat berkas baru dibuka; `scaletempo` sebagai
      `audio-filter` supaya nada suara tidak berubah; OSD `Speed: 1.5×`
- [x] Loop: saat EOS seek ke 0 dan lanjut putar; berlaku sampai dimatikan (tidak ter-reset per berkas)
- [x] Show in Files: `gtk::FileLauncher::open_containing_folder`
- [x] Properties (`src/properties.rs`): nama, folder, ukuran, durasi; video: resolusi, fps,
      codec, bitrate; audio: codec, kanal, sample rate, bitrate. Baris yang tidak diketahui dilewati
- [x] Masalah GTK: garis pemisah antar-bagian dibuat di idle sesudah model dipasang dan popover
      tidak diukur ulang, jadi menu kurang 13 px per garis dan bagian bawahnya harus di-scroll.
      Diatasi dengan `popup()` di idle berikutnya
- [ ] Coba manual: simpan screenshot ke Pictures, Show in Files membuka Files dengan berkas terpilih,
      suara di 1.5× / 2× (nada tetap)

## 5. Ganti nama "Copy This Frame" jadi "Copy Screenshot" ✅ (2026-12-17)

"Frame" itu istilah teknis, orang awam bisa bingung. Nama "Copy Screenshot"
disetujui (2026-12-17). Nama aksi `win.copy-frame` di kode tetap.

- [x] Menu klik kanan: `Copy Screenshot`
- [x] Dialog shortcut: `Copy screenshot`
- [x] Toast: `Screenshot copied (1280×720)` dan `There is no video to take a screenshot of`
- [x] README: daftar fitur dan tabel shortcut
- [x] Metainfo: summary dan deskripsi
- [ ] Saat rilis 0.3.0: ambil ulang `docs/screenshots/copied.png` (toastnya masih "Frame copied"),
      baru ganti caption screenshot di metainfo, dan tulis di catatan rilis
- [x] Menu baru ikut: `Save Screenshot As…` (bagian dari fitur 4)

## 6. Panel kontrol bawah ringkas, transparan saat fullscreen ✅ (2026-12-17)

Bentuk gaya YouTube (dipilih 2026-12-17). Tinggi panel ~68 px (sebelumnya ~100 px):
```
━━━━━━━━━━━━━━●━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
⏪ ▶ ⏩  0:08 / 0:20                     CC 🔊━━● ⛶
```

- [x] Seek bar selebar panel di atas, satu baris tombol flat di bawah; waktu `posisi / durasi`
- [x] Tombol play di antara ⏪ dan ⏩ (permintaan user 2026-12-17)
- [x] Seek bar 3 px tanpa kenop, 6 px dan kenop muncul saat disorot/diklik (`.seek-bar` di
      `data/style.css`); ukuran kenop tetap, hanya opacity yang berubah, jadi posisi klik tidak bergeser
- [x] Tombol play tidak lagi besar (`.play-button` dihapus); jarak tepi lewat padding CSS
- [x] Jendela ≤ 520sp: tombol ⏪/⏩ dan slider volume disembunyikan (`adw::Breakpoint`)
- [x] Fullscreen: bar bawah `Flat` + class `fullscreen` di toolbarview: gradien gelap dari bawah
      (panel) dan dari atas (title bar); sembunyi otomatis tetap seperti dulu
- [ ] Ambil ulang screenshot di `docs/screenshots/` saat rilis

## 7. Indikator di layar saat shortcut keyboard ditekan ✅ (2026-12-17)

`src/osd.rs`, di `gtk::Overlay` di atas video (di bawah toast), class `osd` Adwaita.

- [x] → / ← : `⏩ +5 s` / `⏪ −5 s`, dijumlahkan selama masih tampil (→ → → = `+15 s`)
- [x] ↑ / ↓ / M : `🔊 55 %` / `Muted`, ikon sama dengan tombol volume
- [x] MPRIS (`playerctl`, panel media GNOME): SetVolume dan Seek juga memunculkan indikator
- [x] Klik tombol di panel tidak memunculkan indikator
- [x] Tampil 0,8 detik lalu memudar (crossfade 150 ms); ditekan lagi = timer diulang
- [x] Posisi di tengah video
- [x] Dipakai juga oleh Playback Speed dan Loop on/off
- [ ] Nanti (opsional): ganti track A / V lewat indikator ini, bukan toast

## Test hook baru (`src/test_hook.rs`)

`key:NAMA` (shortcut + OSD), `hover:PECAHAN` (pratinjau seek bar), `menu` (menu klik kanan),
`snappop:NAMA` (simpan popover yang tampil).

## Rilis 1.0.0 (2026-12-17)
- [x] Versi 1.0.0 (permintaan user), catatan rilis di metainfo
- [x] Screenshot diambil ulang: player, preview, menu, audio, shortcuts (`snap` kini ikut
      menggambar popover yang tampil; langkah `leave` menutupnya)
- [ ] Tes di build Flatpak
