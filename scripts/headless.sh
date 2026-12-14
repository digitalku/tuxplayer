#!/bin/sh
# Menjalankan TuxPlayer di GNOME Shell headless, jauh dari desktop, dengan
# skrip TUXPLAYER_TEST (src/test_hook.rs), lalu mencetak baris TuxPlayer
# sendiri. Snapshot masuk ke $TMPDIR sebagai tuxplayer-<nama>.png.
#
#   scripts/headless.sh 'open:/path/video.mkv;wait:2;snap:main;quit'
#
# WAIT (detik, bawaan 15) adalah batas waktunya; langkah `quit` mengakhiri
# lebih cepat. MONITOR (bawaan 1440x900) ukuran layar virtualnya. Sesi D-Bus,
# runtime, config dan data-nya sendiri ada di $TMPDIR/tuxplayer-headless.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
work=${TMPDIR:-/tmp}/tuxplayer-headless
runtime=/run/user/$(id -u)/tuxplayer-headless
if [ -z "${INSIDE_HEADLESS:-}" ]; then
  mkdir -p "$work/config" "$work/data" "$work/cache" "$work/state" "$runtime"
  chmod 700 "$runtime"
  : >"$work/app.log"
  export XDG_RUNTIME_DIR="$runtime" XDG_CONFIG_HOME="$work/config" XDG_DATA_HOME="$work/data" \
    XDG_CACHE_HOME="$work/cache" XDG_STATE_HOME="$work/state"
  unset DBUS_SESSION_BUS_ADDRESS DISPLAY WAYLAND_DISPLAY
  INSIDE_HEADLESS=1 dbus-run-session -- "$0" "$@" >"$work/session.log" 2>&1 || true
  for m in doc gvfs; do fusermount3 -u -z "$runtime/$m" 2>/dev/null || true; done
  rm -rf "$runtime" 2>/dev/null || true
  grep -E '^tuxplayer:|panicked|Gtk-CRITICAL|Gtk-WARNING|Adwaita-WARNING' "$work/app.log" || true
  exit 0
fi

gnome-shell --headless --wayland --no-x11 --virtual-monitor "${MONITOR:-1440x900}" >"$work/shell.log" 2>&1 &
shell=$!
i=0
while [ ! -S "$runtime/wayland-0" ] && [ $i -lt 50 ]; do sleep 0.2; i=$((i + 1)); done
export WAYLAND_DISPLAY=wayland-0 GDK_BACKEND=wayland
# Aksen biru GNOME, bukan bawaan distro (ACCENT untuk menggantinya).
gsettings set org.gnome.desktop.interface accent-color "${ACCENT:-blue}" 2>/dev/null || true

# Tanpa server suara di sesi ini: matikan sink audio supaya playbin tidak gagal.
GST_PLUGIN_FEATURE_RANK=pulsesink:0,pipewiresink:0,alsasink:0,pipewireaudiosink:0 \
  TUXPLAYER_TEST="$1" "${TUXPLAYER_BIN:-$root/target/debug/tuxplayer}" >"$work/app.log" 2>&1 &
app=$!
i=0
while kill -0 "$app" 2>/dev/null && [ $i -lt $((${WAIT:-15} * 5)) ]; do sleep 0.2; i=$((i + 1)); done
kill "$app" 2>/dev/null || true
sleep 0.3
kill "$shell" 2>/dev/null || true
wait 2>/dev/null || true
