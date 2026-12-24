//! Packed color value.
//!
//! Top byte is a tag: 0 = indexed palette (0..255), 1 = default (theme),
//! 2 = RGB. Packing keeps a cell at 24 bytes.

use std::fmt;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Color(pub u32);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ColorKind {
    Indexed,
    Default,
    Rgb,
}

impl Color {
    pub const DEFAULT: Color = Color(0x0100_0000);

    pub const fn indexed(i: u8) -> Color {
        Color(i as u32)
    }

    pub const fn rgb(r: u8, g: u8, b: u8) -> Color {
        Color(0x0200_0000 | (r as u32) << 16 | (g as u32) << 8 | b as u32)
    }

    pub const fn is_default(self) -> bool {
        self.0 == Color::DEFAULT.0
    }

    pub const fn kind(self) -> ColorKind {
        match self.0 >> 24 {
            0 => ColorKind::Indexed,
            1 => ColorKind::Default,
            _ => ColorKind::Rgb,
        }
    }

    /// Palette index, valid only when `kind() == Indexed`.
    pub const fn index(self) -> u8 {
        self.0 as u8
    }

    /// RGB triple, valid only when `kind() == Rgb`.
    pub const fn to_rgb(self) -> (u8, u8, u8) {
        ((self.0 >> 16) as u8, (self.0 >> 8) as u8, self.0 as u8)
    }
}

impl Default for Color {
    fn default() -> Self {
        Color::DEFAULT
    }
}

impl fmt::Debug for Color {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.kind() {
            ColorKind::Default => write!(f, "Color::Default"),
            ColorKind::Indexed => write!(f, "Color::Indexed({})", self.index()),
            ColorKind::Rgb => {
                let (r, g, b) = self.to_rgb();
                write!(f, "Color::Rgb({r},{g},{b})")
            }
        }
    }
}

/// The 16 standard xterm palette entries.
pub const ANSI_16: [(u8, u8, u8); 16] = [
    (0x00, 0x00, 0x00),
    (0xcd, 0x00, 0x00),
    (0x00, 0xcd, 0x00),
    (0xcd, 0xcd, 0x00),
    (0x00, 0x00, 0xee),
    (0xcd, 0x00, 0xcd),
    (0x00, 0xcd, 0xcd),
    (0xe5, 0xe5, 0xe5),
    (0x7f, 0x7f, 0x7f),
    (0xff, 0x00, 0x00),
    (0x00, 0xff, 0x00),
    (0xff, 0xff, 0x00),
    (0x5c, 0x5c, 0xff),
    (0xff, 0x00, 0xff),
    (0x00, 0xff, 0xff),
    (0xff, 0xff, 0xff),
];

/// Resolve an indexed color to RGB using the standard xterm palette layout.
pub fn indexed_rgb(i: u8) -> (u8, u8, u8) {
    if i < 16 {
        ANSI_16[i as usize]
    } else if i < 232 {
        let i = i as u32 - 16;
        let steps = [0x00u8, 0x5f, 0x87, 0xaf, 0xd7, 0xff];
        let r = steps[(i / 36) as usize];
        let g = steps[((i / 6) % 6) as usize];
        let b = steps[(i % 6) as usize];
        (r, g, b)
    } else {
        let level = 8 + (i as u32 - 232) * 10;
        let level = level.min(255) as u8;
        (level, level, level)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packing_roundtrip() {
        assert_eq!(Color::default(), Color::DEFAULT);
        assert!(Color::DEFAULT.is_default());
        assert_eq!(Color::indexed(196).kind(), ColorKind::Indexed);
        assert_eq!(Color::indexed(196).index(), 196);
        assert_eq!(Color::rgb(1, 2, 3).to_rgb(), (1, 2, 3));
        assert_ne!(Color::rgb(0, 0, 0), Color::indexed(0));
    }

    #[test]
    fn palette_cube_and_gray() {
        assert_eq!(indexed_rgb(1), (0xcd, 0, 0));
        assert_eq!(indexed_rgb(16), (0, 0, 0));
        assert_eq!(indexed_rgb(231), (0xff, 0xff, 0xff));
        assert_eq!(indexed_rgb(232), (8, 8, 8));
        assert_eq!(indexed_rgb(255), (238, 238, 238));
    }
}
