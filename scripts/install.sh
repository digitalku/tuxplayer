#!/bin/sh
# Pasang TuxPlayer untuk pengguna ini saja (tanpa sudo), ke ~/.local:
#   scripts/install.sh            build release lalu pasang
#   scripts/install.sh uninstall  hapus lagi
# PREFIX bisa diganti, mis. PREFIX=/usr/local (yang itu butuh sudo).
set -eu

APP_ID=com.digitalku.tuxplayer
PREFIX=${PREFIX:-$HOME/.local}
root=$(cd "$(dirname "$0")/.." && pwd)

bin="$PREFIX/bin/tuxplayer"
desktop="$PREFIX/share/applications/$APP_ID.desktop"
icons="$PREFIX/share/icons/hicolor"

refresh() {
  command -v update-desktop-database >/dev/null &&
    update-desktop-database -q "$PREFIX/share/applications" || true
  command -v gtk4-update-icon-cache >/dev/null &&
    [ -f "$PREFIX/share/icons/hicolor/index.theme" ] &&
    gtk4-update-icon-cache -qtf "$PREFIX/share/icons/hicolor" || true
}

case "${1:-install}" in
  install)
    cargo build --release --locked --manifest-path "$root/Cargo.toml"
    install -Dm755 "$root/target/release/tuxplayer" "$bin"
    install -Dm644 "$root/data/$APP_ID.desktop" "$desktop"
    # Semua ukuran ikon (PNG, scalable, symbolic), dengan struktur foldernya.
    (cd "$root/data/icons/hicolor" && find . -path "*/apps/$APP_ID*" -type f) |
      while read -r icon; do
        install -Dm644 "$root/data/icons/hicolor/$icon" "$icons/$icon"
      done
    refresh
    echo "TuxPlayer terpasang di $PREFIX. Cari \"TuxPlayer\" di daftar aplikasi."
    case ":$PATH:" in
      *":$PREFIX/bin:"*) ;;
      *) echo "Catatan: $PREFIX/bin belum ada di PATH, jadi perintah 'tuxplayer' belum dikenal di terminal." ;;
    esac
    ;;
  uninstall)
    rm -f "$bin" "$desktop"
    find "$icons" -path "*/apps/$APP_ID*" -type f -delete 2>/dev/null || true
    refresh
    echo "TuxPlayer dihapus dari $PREFIX."
    ;;
  *) echo "pakai: install.sh [install|uninstall]" >&2; exit 2 ;;
esac
