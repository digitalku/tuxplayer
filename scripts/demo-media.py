"""Membuat media demo untuk screenshot (scripts/screenshots.sh), tanpa
urusan lisensi: pemandangan senja buatan sendiri yang digeser pelan jadi
video, subtitle .srt di sebelahnya, dan satu lagu (bunyi ombak sintetis).

    python3 -I scripts/demo-media.py FOLDER
"""

import math
import random
import subprocess
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter

W, H = 2560, 1440


def lerp(a, b, t):
    return tuple(round(x + (y - x) * t) for x, y in zip(a, b))


def scene(path):
    img = Image.new("RGB", (W, H))
    d = ImageDraw.Draw(img)
    horizon = int(H * 0.62)

    # Langit: biru tua di atas, jingga dan kuning di dekat cakrawala.
    stops = [(0.0, (28, 32, 74)), (0.45, (122, 62, 112)), (0.78, (236, 118, 72)), (1.0, (255, 196, 110))]
    for y in range(horizon):
        t = y / horizon
        for (t0, c0), (t1, c1) in zip(stops, stops[1:]):
            if t0 <= t <= t1:
                d.line([(0, y), (W, y)], fill=lerp(c0, c1, (t - t0) / (t1 - t0)))
                break

    # Matahari dengan cahaya lembut.
    sun_x, sun_y, r = int(W * 0.62), horizon - 70, 120
    glow = Image.new("L", (W, H), 0)
    ImageDraw.Draw(glow).ellipse([sun_x - 420, sun_y - 420, sun_x + 420, sun_y + 420], fill=110)
    glow = glow.filter(ImageFilter.GaussianBlur(160))
    img.paste(Image.new("RGB", (W, H), (255, 214, 150)), mask=glow)
    d.ellipse([sun_x - r, sun_y - r, sun_x + r, sun_y + r], fill=(255, 236, 190))

    # Bukit di kejauhan, berlapis.
    rnd = random.Random(7)
    for layer, colour in enumerate([(150, 78, 96), (104, 52, 82), (62, 34, 64)]):
        base = horizon - 140 + layer * 55
        pts = [(0, H)]
        phase = rnd.uniform(0, 6)
        for x in range(0, W + 40, 40):
            y = base - 90 * math.sin(x / (420 + layer * 90) + phase) - 40 * math.sin(x / 150 + phase * 2)
            pts.append((x, y))
        pts.append((W, H))
        if layer == 2:
            pts = [(x, min(y, horizon)) for x, y in pts]
        d.polygon(pts, fill=colour)

    # Laut dengan pantulan matahari.
    for y in range(horizon, H):
        t = (y - horizon) / (H - horizon)
        d.line([(0, y), (W, y)], fill=lerp((214, 112, 92), (36, 34, 70), t ** 0.6))
    for i in range(160):
        y = horizon + 6 + i * 4.2
        spread = 30 + i * 3.2
        width = rnd.uniform(0.3, 1.0) * spread
        x = sun_x + rnd.uniform(-spread, spread) * 0.6
        shade = lerp((255, 226, 170), (230, 140, 100), i / 160)
        d.line([(x - width, y), (x + width, y)], fill=shade, width=3)

    img = img.filter(ImageFilter.GaussianBlur(1.2))
    img.save(path)


def srt(path):
    lines = [
        "Look, the sun is almost down.",
        "The waves are so calm this evening.",
        "Let's sit here for a while.",
        "I love the colour of the sky at dusk.",
        "Shall we come back tomorrow?",
    ]
    cues = []
    for i in range(30):
        start, end = i * 4, i * 4 + 2
        cues.append(
            f"{i + 1}\n00:{start // 60:02d}:{start % 60:02d},000 --> "
            f"00:{end // 60:02d}:{end % 60:02d},800\n{lines[i % len(lines)]}\n"
        )
    path.write_text("\n".join(cues), encoding="utf-8")


def ffmpeg(*args):
    subprocess.run(["ffmpeg", "-loglevel", "error", "-y", *args], check=True)


def main():
    out = Path(sys.argv[1])
    out.mkdir(parents=True, exist_ok=True)
    still = out / "sunset.png"
    scene(still)

    film = out / "Sunset at the Beach.mkv"
    seconds = 120
    frames = seconds * 30
    # Geser dan perbesar pelan dari gambar 2560x1440 ke 1920x1080.
    ffmpeg(
        "-loop", "1", "-i", str(still),
        "-f", "lavfi", "-i", "anoisesrc=color=brown:amplitude=0.08",
        "-filter_complex",
        f"[0]scale=2560:1440,zoompan=z='1+0.12*on/{frames}':x='iw/2-(iw/zoom/2)+on*0.08':"
        f"y='ih/2-(ih/zoom/2)':d={frames}:s=1920x1080:fps=30[v]",
        "-map", "[v]", "-map", "1", "-t", str(seconds),
        "-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-pix_fmt", "yuv420p",
        "-c:a", "libvorbis",
        "-metadata", "title=Sunset at the Beach",
        "-metadata:s:a:0", "language=eng",
        str(film),
    )
    srt(out / "Sunset at the Beach.srt")

    ffmpeg(
        "-f", "lavfi", "-i", "anoisesrc=color=pink:amplitude=0.1",
        "-t", "214", "-c:a", "libvorbis",
        "-metadata", "title=Morning Waves",
        "-metadata", "artist=Tux & Friends",
        "-metadata", "album=Coastline",
        str(out / "Morning Waves.ogg"),
    )
    still.unlink()
    print(f"demo media in {out}")


if __name__ == "__main__":
    main()
