//! Geometry for box drawing (U+2500..=U+257F), block elements
//! (U+2580..=U+259F), sextants (U+1FB00..=U+1FB3B) and powerline
//! (U+E0B0..=U+E0B3), drawn as quads/triangles in the foreground color instead
//! of font glyphs. Anything not covered here falls back to the font.
//!
//! Coordinates are physical pixels; the cell rectangle is `(x, y, w, h)`.
//! Fractional coordinates are cell fractions (0..1, y grows down) and are
//! snapped to whole pixels so adjacent cells share edges.

use super::{ATLAS_WHITE_UV, Vertex, color_to_vertex, mix_toward, push_quad};

// (up, down, left, right) arm weights for U+2500..=U+257F; 0=none, 1=light, 2=heavy, 3=double.
// Dashes and arcs are handled separately; their slots are zero.
static ARMS: [[u8; 4]; 0x80] = [
    [0, 0, 1, 1], // U+2500
    [0, 0, 2, 2], // U+2501
    [1, 1, 0, 0], // U+2502
    [2, 2, 0, 0], // U+2503
    [0, 0, 0, 0], // U+2504
    [0, 0, 0, 0], // U+2505
    [0, 0, 0, 0], // U+2506
    [0, 0, 0, 0], // U+2507
    [0, 0, 0, 0], // U+2508
    [0, 0, 0, 0], // U+2509
    [0, 0, 0, 0], // U+250A
    [0, 0, 0, 0], // U+250B
    [0, 1, 0, 1], // U+250C
    [0, 1, 0, 2], // U+250D
    [0, 2, 0, 1], // U+250E
    [0, 2, 0, 2], // U+250F
    [0, 1, 1, 0], // U+2510
    [0, 1, 2, 0], // U+2511
    [0, 2, 1, 0], // U+2512
    [0, 2, 2, 0], // U+2513
    [1, 0, 0, 1], // U+2514
    [1, 0, 0, 2], // U+2515
    [2, 0, 0, 1], // U+2516
    [2, 0, 0, 2], // U+2517
    [1, 0, 1, 0], // U+2518
    [1, 0, 2, 0], // U+2519
    [2, 0, 1, 0], // U+251A
    [2, 0, 2, 0], // U+251B
    [1, 1, 0, 1], // U+251C
    [1, 1, 0, 2], // U+251D
    [2, 1, 0, 1], // U+251E
    [1, 2, 0, 1], // U+251F
    [2, 2, 0, 1], // U+2520
    [2, 1, 0, 2], // U+2521
    [1, 2, 0, 2], // U+2522
    [2, 2, 0, 2], // U+2523
    [1, 1, 1, 0], // U+2524
    [1, 1, 2, 0], // U+2525
    [2, 1, 1, 0], // U+2526
    [1, 2, 1, 0], // U+2527
    [2, 2, 1, 0], // U+2528
    [2, 1, 2, 0], // U+2529
    [1, 2, 2, 0], // U+252A
    [2, 2, 2, 0], // U+252B
    [0, 1, 1, 1], // U+252C
    [0, 1, 2, 1], // U+252D
    [0, 1, 1, 2], // U+252E
    [0, 1, 2, 2], // U+252F
    [0, 2, 1, 1], // U+2530
    [0, 2, 2, 1], // U+2531
    [0, 2, 1, 2], // U+2532
    [0, 2, 2, 2], // U+2533
    [1, 0, 1, 1], // U+2534
    [1, 0, 2, 1], // U+2535
    [1, 0, 1, 2], // U+2536
    [1, 0, 2, 2], // U+2537
    [2, 0, 1, 1], // U+2538
    [2, 0, 2, 1], // U+2539
    [2, 0, 1, 2], // U+253A
    [2, 0, 2, 2], // U+253B
    [1, 1, 1, 1], // U+253C
    [1, 1, 2, 1], // U+253D
    [1, 1, 1, 2], // U+253E
    [1, 1, 2, 2], // U+253F
    [2, 1, 1, 1], // U+2540
    [1, 2, 1, 1], // U+2541
    [2, 2, 1, 1], // U+2542
    [2, 1, 2, 1], // U+2543
    [2, 1, 1, 2], // U+2544
    [1, 2, 2, 1], // U+2545
    [1, 2, 1, 2], // U+2546
    [2, 1, 2, 2], // U+2547
    [1, 2, 2, 2], // U+2548
    [2, 2, 2, 1], // U+2549
    [2, 2, 1, 2], // U+254A
    [2, 2, 2, 2], // U+254B
    [0, 0, 0, 0], // U+254C
    [0, 0, 0, 0], // U+254D
    [0, 0, 0, 0], // U+254E
    [0, 0, 0, 0], // U+254F
    [0, 0, 3, 3], // U+2550
    [3, 3, 0, 0], // U+2551
    [0, 1, 0, 3], // U+2552
    [0, 3, 0, 1], // U+2553
    [0, 3, 0, 3], // U+2554
    [0, 1, 3, 0], // U+2555
    [0, 3, 1, 0], // U+2556
    [0, 3, 3, 0], // U+2557
    [1, 0, 0, 3], // U+2558
    [3, 0, 0, 1], // U+2559
    [3, 0, 0, 3], // U+255A
    [1, 0, 3, 0], // U+255B
    [3, 0, 1, 0], // U+255C
    [3, 0, 3, 0], // U+255D
    [1, 1, 0, 3], // U+255E
    [3, 3, 0, 1], // U+255F
    [3, 3, 0, 3], // U+2560
    [1, 1, 3, 0], // U+2561
    [3, 3, 1, 0], // U+2562
    [3, 3, 3, 0], // U+2563
    [0, 1, 3, 3], // U+2564
    [0, 3, 1, 1], // U+2565
    [0, 3, 3, 3], // U+2566
    [1, 0, 3, 3], // U+2567
    [3, 0, 1, 1], // U+2568
    [3, 0, 3, 3], // U+2569
    [1, 1, 3, 3], // U+256A
    [3, 3, 1, 1], // U+256B
    [3, 3, 3, 3], // U+256C
    [0, 0, 0, 0], // U+256D
    [0, 0, 0, 0], // U+256E
    [0, 0, 0, 0], // U+256F
    [0, 0, 0, 0], // U+2570
    [0, 0, 0, 0], // U+2571
    [0, 0, 0, 0], // U+2572
    [0, 0, 0, 0], // U+2573
    [0, 0, 1, 0], // U+2574
    [1, 0, 0, 0], // U+2575
    [0, 0, 0, 1], // U+2576
    [0, 1, 0, 0], // U+2577
    [0, 0, 2, 0], // U+2578
    [2, 0, 0, 0], // U+2579
    [0, 0, 0, 2], // U+257A
    [0, 2, 0, 0], // U+257B
    [0, 0, 1, 2], // U+257C
    [1, 2, 0, 0], // U+257D
    [0, 0, 2, 1], // U+257E
    [2, 1, 0, 0], // U+257F
];

// Bitmask of filled sextants for U+1FB00..=U+1FB3B; bits 0..5 are sextant 1..6
// (1=top-left, 2=top-right, 3=mid-left, 4=mid-right, 5=bottom-left, 6=bottom-right).
static SEXTANTS: [u8; 0x3C] = [
    0x01, // U+1FB00 sextant-1
    0x02, // U+1FB01 sextant-2
    0x03, // U+1FB02 sextant-12
    0x04, // U+1FB03 sextant-3
    0x05, // U+1FB04 sextant-13
    0x06, // U+1FB05 sextant-23
    0x07, // U+1FB06 sextant-123
    0x08, // U+1FB07 sextant-4
    0x09, // U+1FB08 sextant-14
    0x0A, // U+1FB09 sextant-24
    0x0B, // U+1FB0A sextant-124
    0x0C, // U+1FB0B sextant-34
    0x0D, // U+1FB0C sextant-134
    0x0E, // U+1FB0D sextant-234
    0x0F, // U+1FB0E sextant-1234
    0x10, // U+1FB0F sextant-5
    0x11, // U+1FB10 sextant-15
    0x12, // U+1FB11 sextant-25
    0x13, // U+1FB12 sextant-125
    0x14, // U+1FB13 sextant-35
    0x16, // U+1FB14 sextant-235
    0x17, // U+1FB15 sextant-1235
    0x18, // U+1FB16 sextant-45
    0x19, // U+1FB17 sextant-145
    0x1A, // U+1FB18 sextant-245
    0x1B, // U+1FB19 sextant-1245
    0x1C, // U+1FB1A sextant-345
    0x1D, // U+1FB1B sextant-1345
    0x1E, // U+1FB1C sextant-2345
    0x1F, // U+1FB1D sextant-12345
    0x20, // U+1FB1E sextant-6
    0x21, // U+1FB1F sextant-16
    0x22, // U+1FB20 sextant-26
    0x23, // U+1FB21 sextant-126
    0x24, // U+1FB22 sextant-36
    0x25, // U+1FB23 sextant-136
    0x26, // U+1FB24 sextant-236
    0x27, // U+1FB25 sextant-1236
    0x28, // U+1FB26 sextant-46
    0x29, // U+1FB27 sextant-146
    0x2B, // U+1FB28 sextant-1246
    0x2C, // U+1FB29 sextant-346
    0x2D, // U+1FB2A sextant-1346
    0x2E, // U+1FB2B sextant-2346
    0x2F, // U+1FB2C sextant-12346
    0x30, // U+1FB2D sextant-56
    0x31, // U+1FB2E sextant-156
    0x32, // U+1FB2F sextant-256
    0x33, // U+1FB30 sextant-1256
    0x34, // U+1FB31 sextant-356
    0x35, // U+1FB32 sextant-1356
    0x36, // U+1FB33 sextant-2356
    0x37, // U+1FB34 sextant-12356
    0x38, // U+1FB35 sextant-456
    0x39, // U+1FB36 sextant-1456
    0x3A, // U+1FB37 sextant-2456
    0x3B, // U+1FB38 sextant-12456
    0x3C, // U+1FB39 sextant-3456
    0x3D, // U+1FB3A sextant-13456
    0x3E, // U+1FB3B sextant-23456
];

/// True when `ch` is painted with geometry instead of a font glyph.
pub(crate) fn is_geometry(ch: char) -> bool {
    matches!(
        ch,
        '\u{2500}'..='\u{257f}'
            | '\u{2580}'..='\u{259f}'
            | '\u{1fb00}'..='\u{1fb3b}'
            | '\u{e0b0}'..='\u{e0b3}'
    )
}

#[derive(Clone, Copy)]
enum Axis {
    H,
    V,
}

/// One cell to paint with geometry.
pub(crate) struct GeomCell<'a> {
    pub verts: &'a mut Vec<Vertex>,
    pub width: f32,
    pub height: f32,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub fg: (u8, u8, u8),
    pub bg: (u8, u8, u8),
    pub srgb: bool,
}

impl<'a> GeomCell<'a> {
    fn fg_vertex(&self) -> [f32; 4] {
        color_to_vertex(self.fg, 1.0, self.srgb)
    }

    fn quad(&mut self, x: f32, y: f32, w: f32, h: f32, color: [f32; 4]) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        push_quad(
            self.verts,
            self.width,
            self.height,
            (x, y, w, h),
            color,
            (
                ATLAS_WHITE_UV,
                ATLAS_WHITE_UV,
                ATLAS_WHITE_UV,
                ATLAS_WHITE_UV,
            ),
        );
    }

    /// Fill a sub-rectangle in cell fractions, snapped to whole pixels.
    fn fill(&mut self, fx0: f32, fy0: f32, fx1: f32, fy1: f32) {
        let x0 = (self.x + fx0 * self.w).round();
        let y0 = (self.y + fy0 * self.h).round();
        let x1 = (self.x + fx1 * self.w).round();
        let y1 = (self.y + fy1 * self.h).round();
        let color = self.fg_vertex();
        self.quad(x0, y0, x1 - x0, y1 - y0, color);
    }

    /// Light stroke thickness, 1/8 of the cell with a 1px floor.
    fn thick_h(&self) -> f32 {
        (self.h / 8.0).round().max(1.0)
    }

    fn thick_v(&self) -> f32 {
        (self.w / 8.0).round().max(1.0)
    }

    /// Horizontal stroke centered on `cy`, snapped to whole pixels.
    fn hline(&mut self, cy: f32, x0: f32, x1: f32, t: f32) {
        let x0 = x0.round();
        let x1 = x1.round();
        if x1 <= x0 {
            return;
        }
        let top = (cy - t * 0.5).round();
        let color = self.fg_vertex();
        self.quad(x0, top, x1 - x0, t, color);
    }

    /// Vertical stroke centered on `cx`, snapped to whole pixels.
    fn vline(&mut self, cx: f32, y0: f32, y1: f32, t: f32) {
        let y0 = y0.round();
        let y1 = y1.round();
        if y1 <= y0 {
            return;
        }
        let left = (cx - t * 0.5).round();
        let color = self.fg_vertex();
        self.quad(left, y0, t, y1 - y0, color);
    }

    fn tri(&mut self, p: [(f32, f32); 3], color: [f32; 4]) {
        let w_inv = 1.0 / self.width.max(1.0);
        let h_inv = 1.0 / self.height.max(1.0);
        for (px, py) in p {
            self.verts.push(Vertex {
                pos: [px * w_inv * 2.0 - 1.0, 1.0 - py * h_inv * 2.0],
                color,
                uv: [ATLAS_WHITE_UV, ATLAS_WHITE_UV],
            });
        }
    }

    /// Rotated stroke from `p0` to `p1` with butt caps extended by half the
    /// thickness so polyline joints overlap.
    fn segment(&mut self, p0: (f32, f32), p1: (f32, f32), t: f32) {
        let dx = p1.0 - p0.0;
        let dy = p1.1 - p0.1;
        let len = (dx * dx + dy * dy).sqrt();
        if len < 0.001 {
            return;
        }
        let ux = dx / len;
        let uy = dy / len;
        let nx = -uy * t * 0.5;
        let ny = ux * t * 0.5;
        let ex = ux * t * 0.5;
        let ey = uy * t * 0.5;
        let a = (p0.0 - ex + nx, p0.1 - ey + ny);
        let b = (p1.0 + ex + nx, p1.1 + ey + ny);
        let c = (p1.0 + ex - nx, p1.1 + ey - ny);
        let d = (p0.0 - ex - nx, p0.1 - ey - ny);
        let color = self.fg_vertex();
        self.tri([a, b, c], color);
        self.tri([a, c, d], color);
    }

    /// Paint `ch`; returns false when there is no geometry for it and the
    /// caller should draw the font glyph instead.
    pub(crate) fn draw(&mut self, ch: char) -> bool {
        let cp = ch as u32;
        match cp {
            0x2500..=0x257F => self.draw_box(ch),
            0x2580..=0x259F => self.draw_block(cp),
            0x1FB00..=0x1FB3B => self.draw_sextant((cp - 0x1FB00) as usize),
            0xE0B0..=0xE0B3 => self.draw_powerline(ch),
            _ => false,
        }
    }

    fn draw_box(&mut self, ch: char) -> bool {
        let cp = ch as u32;
        let cx = self.x + self.w * 0.5;
        let cy = self.y + self.h * 0.5;
        let th = self.thick_h();
        let tv = self.thick_v();

        let dash = match cp {
            0x2504 => Some((Axis::H, 3, false)),
            0x2505 => Some((Axis::H, 3, true)),
            0x2506 => Some((Axis::V, 3, false)),
            0x2507 => Some((Axis::V, 3, true)),
            0x2508 => Some((Axis::H, 4, false)),
            0x2509 => Some((Axis::H, 4, true)),
            0x250A => Some((Axis::V, 4, false)),
            0x250B => Some((Axis::V, 4, true)),
            0x254C => Some((Axis::H, 2, false)),
            0x254D => Some((Axis::H, 2, true)),
            0x254E => Some((Axis::V, 2, false)),
            0x254F => Some((Axis::V, 2, true)),
            _ => None,
        };
        if let Some((axis, n, heavy)) = dash {
            let slot = 1.0 / (2 * n - 1) as f32;
            for i in 0..n {
                let a = i as f32 * 2.0 * slot;
                let b = a + slot;
                match axis {
                    Axis::H => {
                        let t = if heavy { (th * 2.0).max(th + 1.0) } else { th };
                        self.hline(cy, self.x + a * self.w, self.x + b * self.w, t);
                    }
                    Axis::V => {
                        let t = if heavy { (tv * 2.0).max(tv + 1.0) } else { tv };
                        self.vline(cx, self.y + a * self.h, self.y + b * self.h, t);
                    }
                }
            }
            return true;
        }

        // Rounded corners: quarter ellipse from one cell edge midpoint to the
        // adjacent one, centered on the cell center.
        let arc = match cp {
            0x256D => Some((1.0f32, 1.0f32)),
            0x256E => Some((-1.0, 1.0)),
            0x256F => Some((-1.0, -1.0)),
            0x2570 => Some((1.0, -1.0)),
            _ => None,
        };
        if let Some((sx, sy)) = arc {
            let hw = self.w * 0.5;
            let hh = self.h * 0.5;
            let t = tv.max(1.0);
            let steps = 6;
            let mut prev = (cx, cy + sy * hh);
            for i in 1..=steps {
                let theta = std::f32::consts::FRAC_PI_2 * (i as f32 / steps as f32);
                let p = (cx + sx * hw * theta.sin(), cy + sy * hh * theta.cos());
                self.segment(prev, p, t);
                prev = p;
            }
            return true;
        }

        // Diagonals have no table entry: let the font draw them.
        if matches!(cp, 0x2571..=0x2573) {
            return false;
        }
        let arms = ARMS[(cp - 0x2500) as usize];
        if arms.iter().all(|&a| a == 0) {
            return false;
        }
        self.draw_arms(arms);
        true
    }

    fn draw_arms(&mut self, arms: [u8; 4]) {
        let [up, down, left, right] = arms;
        let x0 = self.x;
        let x1 = self.x + self.w;
        let y0 = self.y;
        let y1 = self.y + self.h;
        let cx = self.x + self.w * 0.5;
        let cy = self.y + self.h * 0.5;
        let th = self.thick_h();
        let tv = self.thick_v();
        let heavy_h = (th * 2.0).max(th + 1.0);
        let heavy_v = (tv * 2.0).max(tv + 1.0);
        let has_horizontal = left != 0 || right != 0;
        let has_vertical = up != 0 || down != 0;
        let v_thick = if up == 2 || down == 2 { heavy_v } else { tv };
        let h_thick = if left == 2 || right == 2 { heavy_h } else { th };

        // Arms stop at the perpendicular stroke's edge when there is no
        // opposite arm, so corners stay square when the two strokes differ
        // in thickness.
        if left == 1 || left == 2 {
            let t = if left == 2 { heavy_h } else { th };
            let end = if right != 0 || !has_vertical {
                cx + t * 0.5
            } else {
                cx + v_thick * 0.5
            };
            self.hline(cy, x0, end, t);
        }
        if right == 1 || right == 2 {
            let t = if right == 2 { heavy_h } else { th };
            let start = if left != 0 || !has_vertical {
                cx - t * 0.5
            } else {
                cx - v_thick * 0.5
            };
            self.hline(cy, start, x1, t);
        }
        if up == 1 || up == 2 {
            let t = if up == 2 { heavy_v } else { tv };
            let end = if down != 0 || !has_horizontal {
                cy + t * 0.5
            } else {
                cy + h_thick * 0.5
            };
            self.vline(cx, y0, end, t);
        }
        if down == 1 || down == 2 {
            let t = if down == 2 { heavy_v } else { tv };
            let start = if up != 0 || !has_horizontal {
                cy - t * 0.5
            } else {
                cy - h_thick * 0.5
            };
            self.vline(cx, start, y1, t);
        }

        // Double strokes: two parallel lines. Corners and tees extend to the
        // matching stroke of the perpendicular double arm.
        let ox = (tv * 2.0).max(2.0);
        let oy = (th * 2.0).max(2.0);
        let vd = up == 3 || down == 3;
        if up == 3 && down == 3 && left == 3 && right == 3 {
            // Full double cross: both pairs run straight through.
            self.hline(cy - oy, x0, x1, th);
            self.hline(cy + oy, x0, x1, th);
            self.vline(cx - ox, y0, y1, tv);
            self.vline(cx + ox, y0, y1, tv);
            return;
        }
        if right == 3 {
            let s_upper = if vd { cx - ox } else { cx };
            let s_lower = if vd { cx + ox } else { cx };
            self.hline(cy - oy, s_upper, x1, th);
            self.hline(cy + oy, s_lower, x1, th);
        }
        if left == 3 {
            let e_upper = if vd { cx + ox } else { cx };
            let e_lower = if vd { cx - ox } else { cx };
            self.hline(cy - oy, x0, e_upper, th);
            self.hline(cy + oy, x0, e_lower, th);
        }
        if down == 3 {
            let (sl, sr) = if up == 3 {
                (cy, cy)
            } else if left == 3 && right == 3 {
                (cy - oy, cy - oy)
            } else if right == 3 {
                (cy - oy, cy + oy)
            } else if left == 3 {
                (cy + oy, cy - oy)
            } else {
                (cy, cy)
            };
            self.vline(cx - ox, sl, y1, tv);
            self.vline(cx + ox, sr, y1, tv);
        }
        if up == 3 {
            let (el, er) = if down == 3 {
                (cy, cy)
            } else if left == 3 && right == 3 {
                (cy + oy, cy + oy)
            } else if right == 3 {
                (cy + oy, cy - oy)
            } else if left == 3 {
                (cy - oy, cy + oy)
            } else {
                (cy, cy)
            };
            self.vline(cx - ox, y0, el, tv);
            self.vline(cx + ox, y0, er, tv);
        }
    }

    fn shade(&mut self, t: f32) {
        let rgb = mix_toward(self.bg, self.fg, t);
        let color = color_to_vertex(rgb, 1.0, self.srgb);
        let x = self.x.round();
        let y = self.y.round();
        let w = (self.x + self.w).round() - x;
        let h = (self.y + self.h).round() - y;
        self.quad(x, y, w, h, color);
    }

    fn draw_block(&mut self, cp: u32) -> bool {
        match cp {
            0x2580 => self.fill(0.0, 0.0, 1.0, 0.5),
            0x2581..=0x2588 => {
                // Lower one eighth .. full block.
                let eighths = cp - 0x2580;
                self.fill(0.0, 1.0 - eighths as f32 / 8.0, 1.0, 1.0);
            }
            0x2589..=0x258F => {
                // Left seven eighths .. left one eighth.
                let eighths = 0x2590 - cp;
                self.fill(0.0, 0.0, eighths as f32 / 8.0, 1.0);
            }
            0x2590 => self.fill(0.5, 0.0, 1.0, 1.0),
            0x2591 => self.shade(0.25),
            0x2592 => self.shade(0.5),
            0x2593 => self.shade(0.75),
            0x2594 => self.fill(0.0, 0.0, 1.0, 0.125),
            0x2595 => self.fill(0.875, 0.0, 1.0, 1.0),
            0x2596 => self.fill(0.0, 0.5, 0.5, 1.0),
            0x2597 => self.fill(0.5, 0.5, 1.0, 1.0),
            0x2598 => self.fill(0.0, 0.0, 0.5, 0.5),
            0x2599 => {
                self.fill(0.0, 0.0, 0.5, 0.5);
                self.fill(0.0, 0.5, 0.5, 1.0);
                self.fill(0.5, 0.5, 1.0, 1.0);
            }
            0x259A => {
                self.fill(0.0, 0.0, 0.5, 0.5);
                self.fill(0.5, 0.5, 1.0, 1.0);
            }
            0x259B => {
                self.fill(0.0, 0.0, 0.5, 0.5);
                self.fill(0.5, 0.0, 1.0, 0.5);
                self.fill(0.0, 0.5, 0.5, 1.0);
            }
            0x259C => {
                self.fill(0.0, 0.0, 0.5, 0.5);
                self.fill(0.5, 0.0, 1.0, 0.5);
                self.fill(0.5, 0.5, 1.0, 1.0);
            }
            0x259D => self.fill(0.5, 0.0, 1.0, 0.5),
            0x259E => {
                self.fill(0.5, 0.0, 1.0, 0.5);
                self.fill(0.0, 0.5, 0.5, 1.0);
            }
            0x259F => {
                self.fill(0.5, 0.0, 1.0, 0.5);
                self.fill(0.0, 0.5, 0.5, 1.0);
                self.fill(0.5, 0.5, 1.0, 1.0);
            }
            _ => return false,
        }
        true
    }

    fn draw_sextant(&mut self, idx: usize) -> bool {
        let Some(&mask) = SEXTANTS.get(idx) else {
            return false;
        };
        // Sextants fill a 2x3 grid: odd numbers left column, even right.
        const SLOTS: [(u8, f32, f32); 6] = [
            (1, 0.0, 0.0),
            (2, 1.0, 0.0),
            (4, 0.0, 1.0),
            (8, 1.0, 1.0),
            (16, 0.0, 2.0),
            (32, 1.0, 2.0),
        ];
        for (bit, col, row) in SLOTS {
            if mask & bit != 0 {
                self.fill(col * 0.5, row / 3.0, col * 0.5 + 0.5, (row + 1.0) / 3.0);
            }
        }
        true
    }

    fn draw_powerline(&mut self, ch: char) -> bool {
        let color = self.fg_vertex();
        let (x0, y0) = (self.x, self.y);
        let (x1, y1) = (self.x + self.w, self.y + self.h);
        let ym = y0 + self.h * 0.5;
        match ch {
            // Solid triangle pointing right.
            '\u{e0b0}' => self.tri([(x0, y0), (x0, y1), (x1, ym)], color),
            // Chevron pointing right.
            '\u{e0b1}' => {
                let band = self.h * 0.3;
                self.tri([(x0, y0), (x1, ym), (x0, y0 + band)], color);
                self.tri([(x0, y1), (x1, ym), (x0, y1 - band)], color);
            }
            // Solid triangle pointing left.
            '\u{e0b2}' => self.tri([(x1, y0), (x1, y1), (x0, ym)], color),
            // Chevron pointing left.
            '\u{e0b3}' => {
                let band = self.h * 0.3;
                self.tri([(x1, y0), (x0, ym), (x1, y0 + band)], color);
                self.tri([(x1, y1), (x0, ym), (x1, y1 - band)], color);
            }
            _ => return false,
        }
        true
    }
}
