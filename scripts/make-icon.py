#!/usr/bin/env python3
"""Draw the littera icon from geometry and export PNG sizes plus a Windows .ico.

The same shapes are described in assets/icon.svg; keep the two in sync when the
design changes. Needs Pillow (`pip install pillow`).

Usage: python3 scripts/make-icon.py            # writes assets/icon-*.png and assets/icon.ico
"""
import os

from PIL import Image, ImageDraw

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ASSETS = os.path.join(ROOT, "assets")

BG_TOP = (27, 34, 48)          # #1b2230
BG_BOTTOM = (14, 17, 23)       # #0e1117
BORDER = (43, 51, 69, 255)     # #2b3345
GLYPH = (244, 238, 225)        # #f4eee1
CURSOR = (87, 215, 160)        # #57d7a0

# Geometry in a 256 unit box (same numbers as assets/icon.svg).
RADIUS = 56
# Monospace "l" (top-left flag, stem, bottom-right foot) plus a block cursor
# sitting on the same baseline. Optical centre is the middle of the 256 box.
FLAG = (73, 62, 99, 76)
STEM = (91, 62, 119, 194)
FOOT = (99, 180, 135, 194)
CURSOR_BOX = (139, 112, 183, 194)
CURSOR_RADIUS = 5


def gradient(size: int):
    img = Image.new("RGB", (size, size))
    px = img.load()
    for y in range(size):
        t = y / max(1, size - 1)
        c = tuple(round(BG_TOP[i] + (BG_BOTTOM[i] - BG_TOP[i]) * t) for i in range(3))
        for x in range(size):
            px[x, y] = c
    return img


def render(px: int) -> Image.Image:
    """Render the icon at `px` pixels with supersampling for clean edges."""
    ss = 4
    s = px * ss
    k = s / 256.0

    bg = gradient(s).convert("RGBA")
    mask = Image.new("L", (s, s), 0)
    ImageDraw.Draw(mask).rounded_rectangle([0, 0, s - 1, s - 1], radius=RADIUS * k, fill=255)
    img = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    img.paste(bg, (0, 0), mask)

    d = ImageDraw.Draw(img)
    for box in (FLAG, STEM, FOOT):
        d.rectangle([box[0] * k, box[1] * k, box[2] * k, box[3] * k], fill=GLYPH)
    d.rounded_rectangle(
        [CURSOR_BOX[0] * k, CURSOR_BOX[1] * k, CURSOR_BOX[2] * k, CURSOR_BOX[3] * k],
        radius=CURSOR_RADIUS * k,
        fill=CURSOR,
    )
    return img.resize((px, px), Image.LANCZOS)


def main():
    os.makedirs(ASSETS, exist_ok=True)
    sizes = [16, 24, 32, 48, 64, 128, 256]
    big = render(256)
    for size in sizes:
        img = big if size == 256 else render(size)
        img.save(os.path.join(ASSETS, f"icon-{size}.png"))
        print(f"assets/icon-{size}.png")
    big.save(os.path.join(ASSETS, "icon.ico"), sizes=[(s, s) for s in sizes])
    print("assets/icon.ico")


if __name__ == "__main__":
    main()
