#!/usr/bin/env python3
"""Turn flat terminal screenshots into angled "screen floating in the dark" images.

The perspective comes from a small pinhole camera (yaw, pitch, roll) so the
screen is a real 3D projection instead of an arbitrary trapezoid. No bezel, no
outline, no frame: just the rounded screen with a soft glass sheen. The shadow
is added in CSS with drop-shadow so it follows the tilted shape.

Usage: python3 scripts/make-showcase.py   (reads /tmp/show/{code,analysis}.png)
"""
import math
import os

from PIL import Image, ImageDraw

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(ROOT, "docs", "images")
SRC = os.environ.get("SHOWCASE_SRC", "/tmp/show")

OUT_W, OUT_H = 1500, 900
PAD = 46
CORNER_R = 26  # in source pixels (screenshot is 1000 px wide)

SCENES = [
    dict(src="code.png", dst="showcase-code.png", yaw=27.0, pitch=7.0, roll=-3.0),
    dict(src="analysis.png", dst="showcase-analysis.png", yaw=-25.0, pitch=-6.0, roll=2.5),
]


def rotate(x, y, yaw, pitch, roll):
    """Rotate a point around X (pitch), then Y (yaw), then Z (roll)."""
    cy, sy = math.cos(pitch), math.sin(pitch)
    y1 = y * cy
    z1 = y * sy
    cx, sx = math.cos(yaw), math.sin(yaw)
    x2 = x * cx + z1 * sx
    z2 = -x * sx + z1 * cx
    cz, sz = math.cos(roll), math.sin(roll)
    x3 = x2 * cz - y1 * sz
    y3 = x2 * sz + y1 * cz
    return x3, y3, z2


def project_corners(w, h, yaw, pitch, roll, dist):
    """Project the screen rectangle (centered at origin) onto the image plane."""
    pts = []
    for x, y in [(-w / 2, -h / 2), (w / 2, -h / 2), (w / 2, h / 2), (-w / 2, h / 2)]:
        px, py, pz = rotate(x, y, yaw, pitch, roll)
        k = dist / (dist - pz)  # pinhole camera, focal length equal to dist
        pts.append((px * k, py * k))
    return pts


def find_coeffs(dst_quad, src_quad):
    """Gaussian elimination: coefficients mapping output points back to source."""
    rows = []
    for (x, y), (u, v) in zip(dst_quad, src_quad):
        rows.append([x, y, 1, 0, 0, 0, -u * x, -u * y, u])
        rows.append([0, 0, 0, x, y, 1, -v * x, -v * y, v])
    n = 8
    for col in range(n):
        piv = max(range(col, n), key=lambda r: abs(rows[r][col]))
        rows[col], rows[piv] = rows[piv], rows[col]
        d = rows[col][col]
        rows[col] = [v / d for v in rows[col]]
        for r in range(n):
            if r != col and rows[r][col] != 0:
                f = rows[r][col]
                rows[r] = [rv - f * cv for rv, cv in zip(rows[r], rows[col])]
    return [rows[i][n] for i in range(n)]


def rounded_mask(w, h, radius, supersample=3):
    m = Image.new("L", (w * supersample, h * supersample), 0)
    ImageDraw.Draw(m).rounded_rectangle(
        [0, 0, w * supersample - 1, h * supersample - 1],
        radius=radius * supersample,
        fill=255,
    )
    return m.resize((w, h), Image.LANCZOS)


def glass_sheen(w, h):
    """Soft diagonal reflection (top-left) plus a gentle vignette at the corners."""
    small = 64

    g = Image.new("L", (small, small))
    px = g.load()
    for yy in range(small):
        for xx in range(small):
            t = 1.0 - (xx + yy) / (2.0 * small * 0.55)
            px[xx, yy] = int(max(0.0, t) * 30)
    sheen = Image.new("RGBA", (w, h), (255, 255, 255, 0))
    sheen.putalpha(g.resize((w, h), Image.BICUBIC))

    v = Image.new("L", (small, small))
    pv = v.load()
    for yy in range(small):
        for xx in range(small):
            dx = (xx / (small - 1) - 0.5) * 2
            dy = (yy / (small - 1) - 0.5) * 2
            r = min(1.0, math.hypot(dx, dy) / 1.25)
            pv[xx, yy] = int((r ** 2) * 30)
    dark = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    dark.putalpha(v.resize((w, h), Image.BICUBIC))
    return sheen, dark


def build(scene):
    src_path = os.path.join(SRC, scene["src"])
    dst_path = os.path.join(OUT, scene["dst"])
    if not os.path.exists(src_path):
        print("missing", src_path)
        return

    im = Image.open(src_path).convert("RGBA")
    w, h = im.size
    im.putalpha(rounded_mask(w, h, CORNER_R))

    sheen, dark = glass_sheen(w, h)
    im = Image.alpha_composite(im, sheen)
    im = Image.alpha_composite(im, dark)

    # Inner hairline on the lit edges only (top and left): a glass edge, not a frame.
    edge = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    ed = ImageDraw.Draw(edge)
    ed.rounded_rectangle([1, 1, w - 2, h - 2], radius=CORNER_R - 1, outline=(255, 255, 255, 88), width=2)
    # fade the hairline out toward the bottom-right so only the lit sides show
    fade = Image.new("L", (w, h), 255)
    fp = fade.load()
    for yy in range(0, h, 2):
        for xx in range(0, w, 2):
            # lit top-left corner is brightest; the rest keeps a faint edge so the
            # silhouette still reads against a dark page
            t = max(0.42, 1.0 - (xx / w + yy / h) * 0.95)
            v = int(255 * t)
            fp[xx, yy] = v
            if xx + 1 < w:
                fp[xx + 1, yy] = v
            if yy + 1 < h:
                fp[xx, yy + 1] = v
                if xx + 1 < w:
                    fp[xx + 1, yy + 1] = v
    edge.putalpha(Image.composite(edge.getchannel("A"), Image.new("L", (w, h), 0), fade))
    im = Image.alpha_composite(im, edge)

    dist = 2.9 * w
    quad = project_corners(
        w, h,
        math.radians(scene["yaw"]),
        math.radians(scene["pitch"]),
        math.radians(scene["roll"]),
        dist,
    )

    # Fit the projected quad into the canvas with a uniform scale, centered.
    xs = [p[0] for p in quad]
    ys = [p[1] for p in quad]
    bw, bh = max(xs) - min(xs), max(ys) - min(ys)
    k = min((OUT_W - 2 * PAD) / bw, (OUT_H - 2 * PAD) / bh)
    cx, cy = (max(xs) + min(xs)) / 2, (max(ys) + min(ys)) / 2
    dst_quad = [((x - cx) * k + OUT_W / 2, (y - cy) * k + OUT_H / 2) for x, y in quad]

    coeffs = find_coeffs(dst_quad, [(0, 0), (w, 0), (w, h), (0, h)])
    warped = im.transform((OUT_W, OUT_H), Image.PERSPECTIVE, coeffs, Image.BICUBIC)

    canvas = Image.new("RGBA", (OUT_W, OUT_H), (0, 0, 0, 0))
    canvas.alpha_composite(warped)

    # Trim to the visible screen; shadow and glow come from CSS.
    bbox = warped.getchannel("A").point(lambda v: 255 if v > 40 else 0).getbbox()
    if bbox:
        pad = 8
        canvas = canvas.crop(
            (
                max(0, bbox[0] - pad),
                max(0, bbox[1] - pad),
                min(OUT_W, bbox[2] + pad),
                min(OUT_H, bbox[3] + pad),
            )
        )

    canvas.save(dst_path)
    print("wrote", dst_path, canvas.size)


def main():
    os.makedirs(OUT, exist_ok=True)
    for scene in SCENES:
        build(scene)


if __name__ == "__main__":
    main()
