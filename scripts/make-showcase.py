#!/usr/bin/env python3
"""Turn flat terminal screenshots into angled hero images for the landing page.

Each input screenshot is placed on a perspective quad (tilted, right side a bit
smaller), with rounded corners, a faint mint glow and a soft shadow, on a
transparent canvas. Needs Pillow.

Usage: python3 scripts/make-showcase.py
"""
import os

from PIL import Image, ImageDraw, ImageFilter

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(ROOT, "docs", "images")
SRC = os.environ.get("SHOWCASE_SRC", "/tmp/show")

OUT_W, OUT_H = 1400, 860


def find_coeffs(dst_quad, src_quad):
    """Perspective coefficients mapping output quad back to source quad."""
    a, b = [], []
    for (x, y), (u, v) in zip(dst_quad, src_quad):
        a.append([x, y, 1, 0, 0, 0, -u * x, -u * y])
        a.append([0, 0, 0, x, y, 1, -v * x, -v * y])
        b.extend([u, v])
    import numpy as np  # optional; pure python fallback below
    sol = np.linalg.solve(np.array(a, dtype=float), np.array(b, dtype=float))
    return sol.tolist()


def find_coeffs_pure(dst_quad, src_quad):
    """Gaussian elimination fallback (no numpy)."""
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


def quad_for(idx: int):
    """Two slightly different tilts so the pair does not look cloned."""
    if idx % 2 == 0:
        # tilt up to the right, strong on Y, gentle on X (less keystone)
        return [(64, 138), (1330, 88), (1284, 650), (70, 712)]
    # the other tilt, for the second image
    return [(66, 96), (1332, 150), (1290, 712), (72, 690)]


def build(src_path: str, dst_path: str, idx: int):
    src = Image.open(src_path).convert("RGBA")
    w, h = src.size
    k = 3  # supersample for the mask edge
    mask = Image.new("L", (w * k, h * k), 0)
    ImageDraw.Draw(mask).rounded_rectangle([0, 0, w * k - 1, h * k - 1], radius=30 * k, fill=255)
    src.putalpha(mask.resize((w, h), Image.LANCZOS))

    quad = quad_for(idx)
    coeffs = find_coeffs_pure(quad, [(0, 0), (w, 0), (w, h), (0, h)])
    canvas = Image.new("RGBA", (OUT_W, OUT_H), (0, 0, 0, 0))

    warped = src.transform((OUT_W, OUT_H), Image.Transform.PERSPECTIVE, coeffs, Image.BICUBIC)

    # Faint mint glow: blurred copy of the alpha under the screen.
    glow = Image.new("RGBA", (OUT_W, OUT_H), (0, 0, 0, 0))
    glow.paste((88, 214, 160, 150), mask=warped.getchannel("A"))
    glow = glow.filter(ImageFilter.GaussianBlur(38))
    canvas.alpha_composite(glow)

    # Shadow: offset, blurred, small.
    shadow = Image.new("RGBA", (OUT_W, OUT_H), (0, 0, 0, 0))
    sa = warped.getchannel("A").point(lambda v: int(v * 0.9))
    shadow.paste((0, 0, 0, 255), mask=sa)
    shadow = shadow.filter(ImageFilter.GaussianBlur(30))
    canvas.alpha_composite(shadow, (18, 40))

    # The screen itself.
    canvas.alpha_composite(warped)

    # Thin rim light on the quad edges.
    rim = Image.new("RGBA", (OUT_W, OUT_H), (0, 0, 0, 0))
    d = ImageDraw.Draw(rim)
    d.line(quad + [quad[0]], fill=(150, 165, 195, 110), width=2)
    d.line([quad[0], quad[1]], fill=(215, 240, 255, 200), width=3)   # top edge catches the light
    d.line([quad[0], quad[3]], fill=(200, 225, 245, 150), width=3)   # left edge too
    rim = rim.filter(ImageFilter.GaussianBlur(1.2))
    canvas.alpha_composite(rim)

    # Crop the vertical dead space: keep full width (the glow bleeds sideways
    # anyway) but trim to the screen quad plus a small margin.
    solid = warped.getchannel("A").point(lambda v: 255 if v > 200 else 0).getbbox()
    if solid:
        top = max(0, solid[1] - 22)
        bottom = min(OUT_H, solid[3] + 22)
        canvas = canvas.crop((0, top, OUT_W, bottom))

    canvas.save(dst_path)
    print("wrote", dst_path, canvas.size)


def main():
    os.makedirs(OUT, exist_ok=True)
    pairs = [
        (os.path.join(SRC, "code.png"), os.path.join(OUT, "showcase-code.png"), 0),
        (os.path.join(SRC, "analysis.png"), os.path.join(OUT, "showcase-analysis.png"), 1),
    ]
    for src, dst, idx in pairs:
        if os.path.exists(src):
            build(src, dst, idx)
        else:
            print("missing", src)


if __name__ == "__main__":
    main()
