"""The README's WebP images from the raw PNGs of readme-shots.ps1: crops, pairs and two animations.

    python readme_shots.py <raw dir> <out dir>

<raw dir>\\<shot>.txt.png are Start stills; <raw dir>\\lights and \\fold hold an animation's frames; the windows (the
colour picker, the font picker, Bar settings), captured on screen, are taken from <raw dir>\\..\\win when they are there.
"""

import sys
from pathlib import Path

from PIL import Image

raw, out = Path(sys.argv[1]), Path(sys.argv[2])
out.mkdir(parents=True, exist_ok=True)


def still(name):
    return Image.open(raw / f"{name}.txt.png").convert("RGB")


def scaled(im, k):
    return im.resize((round(im.width * k), round(im.height * k)), Image.LANCZOS)


def save(im, name):
    path = out / f"{name}.webp"
    im.save(path, "WEBP", lossless=True, quality=100, method=6)  # UI text stays sharp
    print(f"{path.name}: {im.width} x {im.height}, {path.stat().st_size // 1024} KB")


def frames(folder, box, k, count):
    files = sorted((raw / folder).glob("frame-*.png"))[:count]
    return [scaled(Image.open(f).convert("RGB").crop(box), k) for f in files]


def animation(name, ims, ms):
    path = out / f"{name}.webp"
    ims[0].save(path, "WEBP", save_all=True, append_images=ims[1:], duration=ms, loop=0, quality=85, method=6)
    print(f"{path.name}: {len(ims)} frames of {ims[0].width} x {ims[0].height}, {path.stat().st_size // 1024} KB")


# Start as a whole: the hero, and the same Start in four styles
save(still("hero"), "start")
for style, shot in [("win11-dark", "hero"), ("ruby", "style-ruby"), ("terminal", "style-terminal"), ("road", "style-road")]:
    save(scaled(still(shot), 0.6), f"style-{style}")

# what the pins look like with one setting changed: the same crop of each
PINS = (0, 60, 1240, 480)  # Pinned, then the first row of groups (the A-Z list on its own page)
TALL = (0, 60, 1240, 720)  # the same, deeper: big icons make taller tiles
CARDS = (305, 60, 1240, 880)  # the pins beside the A-Z column
for name, box in [
    ("colors-synthwave", CARDS),
    ("colors-one", CARDS),
    ("heads-inside", PINS),
    ("heads-above", PINS),
    ("icons-small", TALL),
    ("icons-huge", TALL),
    ("fonts-serif", PINS),
    ("fonts-mono", PINS),
]:
    save(scaled(still(name).crop(box), 0.6), name)

# Start's right-click menu on a tile, with Move to group open (the last of its frames: fully open)
menu = sorted((raw / "menu").glob("frame-*.png"))
if menu:
    save(scaled(Image.open(menu[-1]).convert("RGB").crop((300, 200, 1240, 800)), 0.75), "start-menu")

# the animations, 33 ms a frame (30 fps): RGB lighting going round the cards, and a group folding and opening again
animation("rgb-lighting", frames("lights", (0, 195, 1240, 965), 0.6, 60), 33)
animation("fold", frames("fold", (0, 0, 1240, 980), 0.55, 48), 33)

# the windows, when they were captured
win = raw.parent / "win"
for src, name in [
    ("color/picker-1.png", "color-picker"),
    ("fonts/picker-1.png", "font-picker"),
    ("settings/set-q-start.png", "settings-search"),
]:
    if (win / src).exists():
        save(Image.open(win / src).convert("RGB"), name)
