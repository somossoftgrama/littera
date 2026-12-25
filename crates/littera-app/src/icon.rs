//! The window icon, drawn from the same geometry as `assets/icon.svg` so there
//! is no binary blob to keep in sync. A 256 unit design box is scaled to the
//! requested size and supersampled for smooth edges.

const SIZE: usize = 64;
const SS: usize = 4;

const BG_TOP: [f32; 3] = [27.0, 34.0, 48.0];
const BG_BOTTOM: [f32; 3] = [14.0, 17.0, 23.0];
const GLYPH: [u8; 3] = [244, 238, 225];
const CURSOR: [u8; 3] = [87, 215, 160];

const RADIUS: f32 = 56.0;
const FLAG: [f32; 4] = [73.0, 62.0, 99.0, 76.0];
const STEM: [f32; 4] = [91.0, 62.0, 119.0, 194.0];
const FOOT: [f32; 4] = [99.0, 180.0, 135.0, 194.0];
const CURSOR_BOX: [f32; 4] = [139.0, 112.0, 183.0, 194.0];
const CURSOR_RADIUS: f32 = 5.0;

/// Point inside a rounded rectangle (all values in design units).
fn in_rounded(x: f32, y: f32, b: [f32; 4], r: f32) -> bool {
    let cx = (b[0] + b[2]) * 0.5;
    let cy = (b[1] + b[3]) * 0.5;
    let hx = (b[2] - b[0]) * 0.5 - r;
    let hy = (b[3] - b[1]) * 0.5 - r;
    let px = (x - cx).abs() - hx;
    let py = (y - cy).abs() - hy;
    let outside = (px.max(0.0).powi(2) + py.max(0.0).powi(2)).sqrt();
    let inside = px.max(py).min(0.0);
    outside + inside <= 0.0
}

fn in_rect(x: f32, y: f32, b: [f32; 4]) -> bool {
    x >= b[0] && y >= b[1] && x <= b[2] && y <= b[3]
}

/// RGBA pixels of the icon at `size` x `size` (used for the window icon).
pub fn draw(size: usize) -> Vec<u8> {
    let mut out = vec![0u8; size * size * 4];
    let k = 256.0 / size as f32;
    for py in 0..size {
        for px in 0..size {
            let mut acc = [0.0f32; 4];
            for sy in 0..SS {
                for sx in 0..SS {
                    let x = (px as f32 + (sx as f32 + 0.5) / SS as f32) * k;
                    let y = (py as f32 + (sy as f32 + 0.5) / SS as f32) * k;
                    let sample = if in_rounded(x, y, [0.0, 0.0, 256.0, 256.0], RADIUS) {
                        let mut c = [0.0f32; 4];
                        let t = (y / 256.0).clamp(0.0, 1.0);
                        c[0] = BG_TOP[0] + (BG_BOTTOM[0] - BG_TOP[0]) * t;
                        c[1] = BG_TOP[1] + (BG_BOTTOM[1] - BG_TOP[1]) * t;
                        c[2] = BG_TOP[2] + (BG_BOTTOM[2] - BG_TOP[2]) * t;
                        c[3] = 255.0;
                        if in_rect(x, y, FLAG) || in_rect(x, y, STEM) || in_rect(x, y, FOOT) {
                            c = [GLYPH[0] as f32, GLYPH[1] as f32, GLYPH[2] as f32, 255.0];
                        } else if in_rounded(x, y, CURSOR_BOX, CURSOR_RADIUS) {
                            c = [CURSOR[0] as f32, CURSOR[1] as f32, CURSOR[2] as f32, 255.0];
                        }
                        c
                    } else {
                        [0.0, 0.0, 0.0, 0.0]
                    };
                    for i in 0..4 {
                        acc[i] += sample[i];
                    }
                }
            }
            let n = (SS * SS) as f32;
            let o = (py * size + px) * 4;
            for i in 0..4 {
                out[o + i] = (acc[i] / n).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

/// Window icon ready for `winit::window::Window::set_window_icon`.
pub fn window_icon() -> Option<winit::window::Icon> {
    winit::window::Icon::from_rgba(draw(SIZE), SIZE as u32, SIZE as u32).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_has_opaque_center_and_transparent_corners() {
        let data = draw(64);
        let at = |x: usize, y: usize| {
            let o = (y * 64 + x) * 4;
            [data[o], data[o + 1], data[o + 2], data[o + 3]]
        };
        assert_eq!(at(0, 0)[3], 0, "corner should be transparent");
        assert_eq!(at(32, 32)[3], 255, "centre should be opaque");
        // The cursor block sits right of centre in mint green.
        let c = at(40, 38);
        assert!(c[1] > 180 && c[1] > c[0], "cursor sample {c:?}");
    }

    #[test]
    fn every_size_produces_rgba() {
        for s in [16, 24, 32, 48] {
            assert_eq!(draw(s).len(), s * s * 4);
        }
    }
}
