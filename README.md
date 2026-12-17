# TuxPlayer

A video and music player for the Linux desktop, in the GNOME style (GTK 4 +
libadwaita), written in Rust on top of GStreamer.

## Features

- Plays video and audio. Open a file with the button, Ctrl+O, by dropping it
  on the window, or with `tuxplayer file.mkv`.
- Back and forward 5 seconds, volume, mute, fullscreen (the controls hide
  by themselves). Keys show what they did on the video, such as `+15 s` or
  `55 %`. The volume is remembered for next time.
- Hover the position bar to see a small preview of the video at that point.
- Right-click the video:
  - **Copy Screenshot**: the video picture on screen, at the video's own
    resolution and without the player's controls, on the clipboard (Ctrl+C).
    **Save Screenshot As…** saves it as a PNG.
  - **Copy Timestamp**: the minutes and seconds at that point, e.g. `12:34`
    (Ctrl+Shift+C).
  - Audio and subtitle track, **Playback Speed** (0.5× to 2×, the voice keeps
    its pitch), **Loop**, **Show in Files** and **Properties** (resolution,
    codecs, bitrate).
- Choose the audio and subtitle track (the subtitles button at the bottom
  right, or A / V). Subtitles beside the video (`film.srt`, `film.en.srt`,
  ...) load by themselves, and others can be loaded from a file (`.srt`,
  `.ass`, `.ssa`, `.vtt`, `.sub`).
- MPRIS: shows up in GNOME's media controls and works with the keyboard's
  media keys or `playerctl`.

## Keyboard shortcuts

The full list is under the menu → **Keyboard Shortcuts** (Ctrl+?).

| Key | Action |
|---|---|
| Space / K | Play / pause |
| ← / → | Back / forward 5 seconds |
| ↑ / ↓ | Volume |
| M | Mute |
| A / V | Next audio track / subtitle |
| F / F11, Esc | Fullscreen, leave it |
| Ctrl+C / Ctrl+Shift+C | Copy screenshot / timestamp |
| Ctrl+O, Ctrl+Q | Open file, quit |

## Build and install (Ubuntu)

The packages it needs:

```sh
sudo apt install build-essential pkgconf libgtk-4-dev libadwaita-1-dev \
  libgstreamer1.0-dev gstreamer1.0-gtk4 gstreamer1.0-gl \
  gstreamer1.0-plugins-good gstreamer1.0-plugins-bad \
  gstreamer1.0-plugins-ugly gstreamer1.0-libav
```

Rust 1.88 or newer (edition 2024), e.g. through [rustup](https://rustup.rs).

Run it straight from the source folder:

```sh
cargo run -- /path/to/video.mkv
```

Install it for this user (into `~/.local`, no sudo), with its icons and an
entry in the application list:

```sh
scripts/install.sh
```

Remove it again with `scripts/install.sh uninstall`.

## Screenshots

`scripts/screenshots.sh <scratch-folder>` makes demo media (a home-made
sunset scene, so no licensing to worry about), runs TuxPlayer in a headless
GNOME Shell through `scripts/headless.sh`, and writes
`docs/screenshots/*.png` (1100×760), which the metainfo uses.

## License

GPL-3.0-or-later.
