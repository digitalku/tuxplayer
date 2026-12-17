# TODO TuxPlayer

## 1. Preview thumbnail saat hover di seek bar (mirip YouTube)

Pipeline GStreamer kedua yang terpisah dari pemutar utama, jadi video yang
sedang diputar tidak terganggu. Tidak perlu crate baru.

**Pipeline preview (`src/preview.rs`, baru)**
- [ ] `playbin` kedua: `video-sink` = `gtk4paintablesink`, `audio-sink` = `fakesink`, subtitle mati
- [ ] `load(uri)` bersamaan dengan load video utama, lalu set ke Paused
- [ ] `seek_to(pos)` dengan `KEY_UNIT | FLUSH` (lompat ke keyframe, cepat)
- [ ] Hanya untuk file yang punya video (`n-video > 0`); file audio cukup tampil waktu saja
- [ ] Set ke `Null` saat file diganti atau jendela ditutup

**Hover di seek bar (`src/window.rs`)**
- [ ] `EventControllerMotion` di `gtk::Scale` (`seek`)
- [ ] Ubah x mouse jadi waktu lewat `range_rect()` (area trough), supaya akurat walau ada margin
- [ ] Debounce ~60–100 ms supaya tidak seek di setiap piksel
- [ ] Sembunyikan popup saat mouse keluar

**Popup**
- [ ] `gtk::Popover` tanpa panah: `gtk::Picture` (~160×90, rasio ikut video) + label waktu
- [ ] Ikuti x kursor (`set_pointing_to`), tidak keluar tepi jendela
- [ ] Gaya Adwaita di `data/style.css` (sudut membulat, bayangan tipis)

**Kasus khusus**
- [ ] Putuskan: popup tetap muncul atau tidak saat seek bar di-drag
- [ ] Video 4K: tahan seek berikutnya sampai frame sebelumnya selesai di-decode
- [ ] Fullscreen: popup muncul selama kontrol tampil

**Catatan:** seek ke keyframe membuat preview bisa meleset beberapa detik dari
posisi mouse. Alternatif nanti: thumbnail dibuat di awal (tiap ~10 detik) dan
di-cache, jadi hover instan tapi makan RAM dan proses latar belakang.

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

## 4. Menu klik kanan lebih lengkap

Sekarang isinya cuma Copy This Frame dan Copy Timestamp
(`show_context_menu` di `src/window.rs`). Usulan susunan, dipisah per bagian
dengan garis pemisah ala GNOME (`gio::Menu` per section). Semua usulan di bawah
disetujui (2026-12-17).

Bagian 1, pemutaran (aksinya sudah ada, tinggal dipasang):
- [ ] Play / Pause (`win.play-pause`), label berganti sesuai status
- [ ] Fullscreen / Leave Fullscreen (`win.toggle-fullscreen`)

Bagian 2, salin & simpan:
- [ ] Copy Screenshot (sudah ada, namanya diganti, lihat fitur 5)
- [ ] **Save Screenshot As…** (baru): simpan frame jadi PNG lewat `gtk::FileDialog`, nama bawaan
      `judul-1m17s.png` di folder Pictures. Pakai portal, jadi aman walau Flatpak cuma `host:ro`
- [ ] Copy Timestamp (sudah ada)

Bagian 3, track (aksinya sudah ada, sekarang cuma di tombol headerbar):
- [ ] Submenu Audio ▸ (radio `win.audio-track`), hanya kalau track audio > 1
- [ ] Submenu Subtitles ▸ (radio `win.subtitle-track` + Off) dan Load Subtitle File… (`win.load-subtitle`)

Bagian 4, fitur baru:
- [ ] **Playback Speed ▸** 0.5× / 0.75× / 1× / 1.25× / 1.5× / 2×: seek dengan `rate` di `playbin`,
      plus `scaletempo` sebagai `audio-filter` supaya suara tidak jadi cempreng; reset ke 1× saat ganti file
- [ ] **Loop** (centang): saat EOS, seek ke 0 dan lanjut putar

Bagian 5, berkas:
- [ ] **Show in Files** (baru): `gtk::FileLauncher::open_containing_folder`, lewat portal
- [ ] **Properties** (baru): dialog Adwaita berisi nama file, ukuran, durasi, resolusi, fps,
      codec video/audio, bitrate (dari caps dan tag GStreamer)
- [ ] Open File… (`win.open`)

Catatan:
- [ ] File audio: sembunyikan item frame, Fullscreen dan Properties bagian video
- [ ] Shortcut tampil di kanan item (atribut `accel`), seperti dua item yang sekarang
- [ ] Jangan sampai terlalu panjang: kalau terasa penuh, Open File dan Fullscreen boleh dibuang
      karena sudah ada di headerbar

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
- [ ] Menu baru ikut: `Save Screenshot As…` (bagian dari fitur 4)

## 6. Panel kontrol bawah lebih ringkas, transparan saat fullscreen

Sekarang panel bawah dua baris (seek bar, lalu baris tombol), tingginya sekitar
100 px, dan gayanya `Raised` (latar padat + bayangan), juga saat fullscreen.
Title bar sudah terlihat transparan di fullscreen karena gayanya `Flat`.

**Bentuk dipilih: gaya YouTube** (2026-12-17; opsi satu baris tidak dipakai).
Tinggi ~56 px:
```
━━━━━━━━━━━━━━●━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
[▶][⏪][⏩] 0:00 / 13:02              [CC][🔊 ━━●][⛶]
```

- [ ] Susun ulang `controls` di `Window::new` (`src/window.rs`): seek bar selebar panel di atas,
      lalu `CenterBox` satu baris: kiri play, ⏪, ⏩, label `0:00 / 13:02`; kanan CC, volume, fullscreen
- [ ] Gabung `position_label` dan `duration_label` jadi satu label `posisi / durasi`
- [ ] Seek bar tipis (~3 px) tanpa kenop, menebal (~5 px) dan kenop muncul saat di-hover
      (CSS pada `scale trough` / `slider` dengan class `:hover`); area klik tetap cukup tinggi
      supaya mudah diklik
- [ ] Kecilkan tombol: hapus ukuran 46 px `.play-button` di `data/style.css`, pakai ukuran tombol flat biasa
- [ ] Kurangi margin (`margin_top` 6, `margin_bottom` 10) dan spacing
- [ ] Jendela sempit: pakai `adw::Breakpoint` untuk menyembunyikan slider volume (cukup tombol mute)
      dan tombol ⏪/⏩, supaya seek bar tidak terlalu pendek
- [ ] Popup preview hover (fitur 1) disesuaikan dengan posisi seek bar yang baru

**Transparan saat fullscreen:**
- [ ] Di `on_fullscreen_changed`: `set_bottom_bar_style(Flat)` saat fullscreen, kembali `Raised` saat keluar
- [ ] Beri class CSS (mis. `.osd-bar`) saat fullscreen: gradien hitam transparan dari bawah ke atas
      (`linear-gradient(to top, rgba(0,0,0,0.7), transparent)`), teks dan ikon putih, supaya tetap
      terbaca di atas video yang terang
- [ ] Samakan gradien di title bar (dari atas ke bawah) supaya judul juga terbaca di video terang
- [ ] Tetap memakai sembunyi-otomatis yang sudah ada (`on_user_activity` / `schedule_hide_controls`)
- [ ] Tes: video terang dan gelap, jendela lebar dan sempit, file audio (panel tidak berubah aneh)
- [ ] Ambil ulang screenshot di `docs/screenshots/` dan metainfo

## 7. Indikator di layar saat shortcut keyboard ditekan

Sekarang panah kiri/kanan dan atas/bawah langsung bekerja tanpa tanda apa pun
di layar. Tambahkan indikator kecil (OSD) di atas video, lalu memudar sendiri.

Contoh tampilan:
```
→       ⏩ +5 s           ←       ⏪ −5 s
↑ / ↓   🔊 75 %           M       🔇 Muted  /  🔊 75 %
```

- [ ] Bungkus area video dengan `gtk::Overlay`; indikator berupa kotak bulat gelap
      transparan (class `osd` bawaan Adwaita) berisi ikon + teks
- [ ] Posisi: seek di kiri/kanan tengah (sesuai arah), volume di tengah atas; atau semua di
      tengah. Putuskan saat dicoba
- [ ] Muncul ~0,8 detik lalu memudar (`gtk::Revealer` dengan transisi crossfade); kalau
      ditekan lagi sebelum hilang, timer diulang
- [ ] Tekan berulang dijumlahkan selama indikator masih tampil: → → → jadi `⏩ +15 s`
- [ ] Sumber: shortcut keyboard (panah, M), dan sebaiknya juga media keys / MPRIS
      (`Command::SetVolume`). Klik tombol di panel tidak perlu, karena hasilnya sudah terlihat
- [ ] Volume tampil dalam persen sesuai posisi slider (skala kubik, sama dengan slider)
- [ ] Nanti ikut dipakai fitur lain: Playback Speed (`1.5×`), ganti track audio/subtitle
      (A / V, sekarang lewat toast), Loop on/off
- [ ] Untuk file audio indikator tetap muncul di atas halaman audio
- [ ] Tes: jendela biasa dan fullscreen, panel kontrol tampil dan tersembunyi

## Rilis
- [ ] Tes di build Flatpak
- [ ] Naikkan versi ke 0.3.0, catatan rilis di metainfo
