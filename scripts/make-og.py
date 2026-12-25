#!/usr/bin/env python3
"""Render the Open Graph card for the littera landing page.

Builds a 1200x630 card on a dark background (#0b0e13) with a subtle radial
gradient and faint code glyphs, the app icon, the title, tagline, feature
chips and repo URL on the left, and the angled code showcase bleeding off the
right edge. Needs Pillow only.

Usage: python3 scripts/make-og.py
"""
import os
import random

from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
DOCS = os.path.join(ROOT, "docs")
IMAGES = os.path.join(DOCS, "images")
ICON_PATH = os.path.join(DOCS, "icon.png")
SHOWCASE_PATH = os.path.join(IMAGES, "showcase-code.png")
OUT_PATH = os.path.join(IMAGES, "og.png")
FONT_DIR = "/usr/share/fonts/truetype/dejavu/"

W, H = 1200, 630
MARGIN = 64
BG = (11, 14, 19)
BONE = (238, 240, 230)
MINT = (87, 215, 160)
TAGLINE_COLOR = (186, 192, 180)
URL_COLOR = (138, 146, 160)

# Left column may use up to PANEL_LEFT - TEXT_GUTTER; the showcase panel starts
# at PANEL_LEFT and is clipped by the right edge of the card.
PANEL_LEFT = 640
TEXT_LIMIT = PANEL_LEFT - 24

# Showcase geometry: source crop (keeps the built-in glow), scale, and the
# panel's position on the card. The panel's left edge in the source sits at
# x=175, y=195 (top) and y=760 (bottom).
SHOWCASE_CROP = (50, 70, 1450, 900)
SHOWCASE_SCALE = 0.66
SHOWCASE_PANEL_X = 640
SHOWCASE_PANEL_CENTER_Y = 315


def font(name, size):
    return ImageFont.truetype(os.path.join(FONT_DIR, name), size)


def build_background():
    """Dark base with a faint mint radial glow and a soft vignette."""
    sw, sh = 240, 126
    small = Image.new("RGB", (sw, sh))
    px = small.load()
    for y in range(sh):
        for x in range(sw):
            fx = x / (sw - 1) * W
            fy = y / (sh - 1) * H
            # mint glow behind the showcase panel
            d1 = ((fx - 870) ** 2 + (fy - 315) ** 2) ** 0.5
            g1 = max(0.0, 1.0 - d1 / 680.0) ** 2.2
            # neutral lift around the copy
            d2 = ((fx - 300) ** 2 + (fy - 300) ** 2) ** 0.5
            g2 = max(0.0, 1.0 - d2 / 840.0) ** 2.0
            # vignette: corners slightly darker
            d3 = ((fx - W / 2) ** 2 + (fy - H / 2) ** 2) ** 0.5
            v = max(0.0, 1.0 - (d3 / 780.0) ** 2)
            shade = 0.86 + 0.14 * v
            r = (BG[0] + 16 * g1 + 14 * g2) * shade
            g = (BG[1] + 48 * g1 + 17 * g2) * shade
            b = (BG[2] + 38 * g1 + 22 * g2) * shade
            px[x, y] = (min(255, int(r)), min(255, int(g)), min(255, int(b)))
    return small.resize((W, H), Image.BICUBIC).convert("RGBA")


def draw_glyphs(base):
    """Faint code characters sprinkled in a grid behind everything."""
    rng = random.Random(0xC0DE)
    symbols = "{}[]()<>;=+*:=>/-\\|&!?#$%^~_`'\".,"
    alnum = "abcdefghijklmnopqrstuvwxyz0123456789"
    glyph_font = font("DejaVuSansMono.ttf", 15)
    masks = {
        "slate": Image.new("L", (W, H), 0),
        "mint": Image.new("L", (W, H), 0),
    }
    draws = {k: ImageDraw.Draw(v) for k, v in masks.items()}
    step_x, step_y = 27, 29
    for y in range(4, H, step_y):
        for x in range(2, W, step_x):
            if rng.random() < 0.45:
                continue
            ch = rng.choice(symbols) if rng.random() < 0.78 else rng.choice(alnum)
            alpha = rng.randint(9, 26)
            if rng.random() < 0.12:
                alpha = rng.randint(28, 42)
            key = "mint" if rng.random() < 0.14 else "slate"
            jx = rng.randint(-2, 2)
            jy = rng.randint(-2, 2)
            draws[key].text((x + jx, y + jy), ch, font=glyph_font, fill=alpha)
    for key, color in (("slate", (120, 140, 172)), ("mint", MINT)):
        layer = Image.new("RGBA", (W, H), color + (0,))
        layer.putalpha(masks[key])
        base.alpha_composite(layer)


def compose_showcase(base):
    """Scale, shadow and place the angled showcase so it bleeds off the right."""
    src = Image.open(SHOWCASE_PATH).convert("RGBA")
    crop = src.crop(SHOWCASE_CROP)
    sw = round(crop.width * SHOWCASE_SCALE)
    sh = round(crop.height * SHOWCASE_SCALE)
    scaled = crop.resize((sw, sh), Image.LANCZOS)

    # Align the panel's left edge with PANEL_LEFT and centre it vertically.
    ox = round(SHOWCASE_PANEL_X - (175 - SHOWCASE_CROP[0]) * SHOWCASE_SCALE)
    panel_cy_in_crop = ((195 + 760) / 2.0) - SHOWCASE_CROP[1]
    oy = round(SHOWCASE_PANEL_CENTER_Y - panel_cy_in_crop * SHOWCASE_SCALE)

    # Drop shadow: only the opaque panel silhouette, blurred and offset.
    shadow = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    silhouette = scaled.getchannel("A").point(lambda v: 255 if v > 200 else 0)
    shadow.paste((0, 0, 0, 255), (ox + 10, oy + 26), silhouette)
    shadow = shadow.filter(ImageFilter.GaussianBlur(34))
    shadow.putalpha(shadow.getchannel("A").point(lambda v: int(v * 0.62)))
    base.alpha_composite(shadow)

    layer = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    layer.paste(scaled, (ox, oy))
    base.alpha_composite(layer)  # the canvas clips the right side cleanly
    return {"x": ox, "y": oy, "w": sw, "h": sh, "panel_left": SHOWCASE_PANEL_X}


def paste_icon(base, size, x, top):
    icon = Image.open(ICON_PATH).convert("RGBA").resize((size, size), Image.LANCZOS)

    shadow = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    shadow.paste((0, 0, 0, 255), (x, top + 8), icon.getchannel("A"))
    shadow = shadow.filter(ImageFilter.GaussianBlur(16))
    shadow.putalpha(shadow.getchannel("A").point(lambda v: int(v * 0.55)))
    base.alpha_composite(shadow)

    base.alpha_composite(icon, (x, top))
    return (x, top, x + size, top + size)


def rounded_label(draw, box, radius, fill, outline, width=2):
    draw.rounded_rectangle(box, radius=radius, fill=fill, outline=outline, width=width)


def main():
    base = build_background()
    draw_glyphs(base)

    checks = []  # (label, bbox, x_cap) for the layout self-check.

    # ---- Showcase (right) -------------------------------------------------
    showcase = compose_showcase(base)

    # ---- Icon (left) ------------------------------------------------------
    icon_size = 104
    icon_top = 116
    icon_box = paste_icon(base, icon_size, MARGIN, icon_top)

    # ---- Chips: drawn before the text so the text sits cleanly on top -----
    chip_font = font("DejaVuSansMono.ttf", 21)
    chip_texts = ["Rust", "Linux + Windows", "4 MB", "MIT"]
    chip_h = 48
    chip_pad_x = 20
    chip_gap = 12
    chip_top = 379
    probe = ImageDraw.Draw(base)
    chip_widths = []
    for label in chip_texts:
        bb = probe.textbbox((0, 0), label, font=chip_font, anchor="ls")
        chip_widths.append((bb[2] - bb[0]) + chip_pad_x * 2)
    total_chips = sum(chip_widths) + chip_gap * (len(chip_texts) - 1)
    chips_right = MARGIN + total_chips

    shape_layer = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    sd = ImageDraw.Draw(shape_layer)
    chip_positions = []
    cx = MARGIN
    for label, cw in zip(chip_texts, chip_widths):
        box = (cx, chip_top, cx + cw, chip_top + chip_h)
        rounded_label(
            sd, box, chip_h // 2,
            fill=MINT + (18,), outline=MINT + (120,), width=2,
        )
        chip_positions.append((label, cx, cw))
        cx += cw + chip_gap
    base.alpha_composite(shape_layer)
    checks.append(("chips row", (MARGIN, chip_top, chips_right, chip_top + chip_h), TEXT_LIMIT))

    # ---- Text -------------------------------------------------------------
    title_font = font("DejaVuSansMono-Bold.ttf", 92)
    tagline_font = font("DejaVuSans.ttf", 31)
    url_font = font("DejaVuSansMono.ttf", 21)
    td = ImageDraw.Draw(base)

    title_x = MARGIN + icon_size + 24
    title_baseline = icon_top + icon_size // 2 + 37
    td.text((title_x, title_baseline), "littera", font=title_font, fill=BONE, anchor="ls")
    checks.append(("title", td.textbbox((title_x, title_baseline), "littera", font=title_font, anchor="ls"), TEXT_LIMIT))

    tag_lines = [
        "A terminal written in Rust.",
        "Small, sharp, keyboard-first.",
    ]
    tag_x = MARGIN
    tag_baselines = [280, 325]
    for line, by in zip(tag_lines, tag_baselines):
        td.text((tag_x, by), line, font=tagline_font, fill=TAGLINE_COLOR, anchor="ls")
        checks.append(("tagline", td.textbbox((tag_x, by), line, font=tagline_font, anchor="ls"), TEXT_LIMIT))

    for label, x0, cw in chip_positions:
        tx = x0 + cw // 2
        ty = chip_top + (chip_h + 16) // 2
        td.text((tx, ty), label, font=chip_font, fill=MINT, anchor="ms")
        checks.append(("chip:" + label, td.textbbox((tx, ty), label, font=chip_font, anchor="ms"), x0 + cw - 4))

    url = "github.com/somossoftgrama/littera"
    url_baseline = 508
    td.text((MARGIN, url_baseline), url, font=url_font, fill=URL_COLOR, anchor="ls")
    checks.append(("url", td.textbbox((MARGIN, url_baseline), url, font=url_font, anchor="ls"), TEXT_LIMIT))

    # ---- Layout self-check ------------------------------------------------
    failures = []
    for label, bb, x_cap in checks:
        if bb[0] < MARGIN - 1:
            failures.append("%s: left edge %d < %d" % (label, bb[0], MARGIN))
        if bb[2] > x_cap:
            failures.append("%s: right edge %d > %d" % (label, bb[2], x_cap))
        if bb[1] < 24:
            failures.append("%s: top edge %d < 24" % (label, bb[1]))
        if bb[3] > H - 24:
            failures.append("%s: bottom edge %d > %d" % (label, bb[3], H - 24))
        if bb[2] > showcase["panel_left"] and bb[1] < showcase["y"] + showcase["h"]:
            failures.append("%s: overlaps showcase panel" % label)

    x0, y0, x1, y1 = icon_box
    if x1 > MARGIN + icon_size + 1 or y1 > H - MARGIN:
        failures.append("icon: out of bounds")
    if x1 > showcase["panel_left"]:
        failures.append("icon: overlaps showcase panel")

    if failures:
        for f in failures:
            print("LAYOUT FAIL:", f)
        raise SystemExit(1)

    out = base.convert("RGB")
    assert out.size == (W, H) and out.mode == "RGB"
    os.makedirs(IMAGES, exist_ok=True)
    out.save(OUT_PATH, "PNG", optimize=True)
    size_kb = os.path.getsize(OUT_PATH) / 1024.0
    print("wrote %s (%dx%d %s, %.1f KB)" % (OUT_PATH, W, H, out.mode, size_kb))
    for label, bb, x_cap in checks:
        print("  %-28s bbox=%s" % (label, tuple(bb)))
    print("  showcase placed at x=%d y=%d (%dx%d), panel starts at x=%d" % (
        showcase["x"], showcase["y"], showcase["w"], showcase["h"], showcase["panel_left"]))


if __name__ == "__main__":
    main()
