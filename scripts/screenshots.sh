#!/bin/sh
# Mengambil screenshot untuk metainfo (docs/screenshots) dari media demo
# (scripts/demo-media.py), di GNOME Shell headless (scripts/headless.sh),
# 1100x760. Media demo dan snapshot mentah masuk ke $1 (folder scratch).
#
#   cargo build && scripts/screenshots.sh <scratch>
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
work=$(mkdir -p "${1:?folder scratch}" && cd "$1" && pwd)
cd "$root"

python3 -I scripts/demo-media.py "$work/demo"
film="$work/demo/Sunset at the Beach.mkv"
song="$work/demo/Morning Waves.ogg"

S="size:1100x760;wait:1;open:$film;wait:3;seek:41;wait:1.5;pause;wait:1;snap:player"
S="$S;seek:43.4;wait:1.5;action:copy-frame=false;wait:0.6;snap:copied;wait:2.5"
S="$S;open:$song;wait:2;seek:83;wait:1;pause;wait:1;snap:audio"
S="$S;action:app.shortcuts;wait:1;snap:shortcuts;quit"
TMPDIR="$work" WAIT=60 scripts/headless.sh "$S"

mkdir -p docs/screenshots
for n in player copied audio shortcuts; do
  python3 -I -c "import sys; from PIL import Image; Image.open(sys.argv[1]).save(sys.argv[2], optimize=True)" \
    "$work/tuxplayer-$n.png" "docs/screenshots/$n.png"
done
ls -l docs/screenshots
