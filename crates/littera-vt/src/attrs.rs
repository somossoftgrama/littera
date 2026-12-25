//! Cell attributes (SGR state).

use crate::color::Color;

pub const BOLD: u16 = 1 << 0;
pub const DIM: u16 = 1 << 1;
pub const ITALIC: u16 = 1 << 2;
pub const BLINK: u16 = 1 << 3;
pub const REVERSE: u16 = 1 << 4;
pub const HIDDEN: u16 = 1 << 5;
pub const STRIKE: u16 = 1 << 6;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
#[repr(u8)]
pub enum Underline {
    #[default]
    None,
    Single,
    Double,
    Curly,
    Dotted,
    Dashed,
}

/// 16 bytes. `hyperlink` is an index into the terminal's link table, 0 = none.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Attrs {
    pub fg: Color,
    pub bg: Color,
    pub flags: u16,
    pub underline: Underline,
    pub hyperlink: u32,
}

impl Default for Attrs {
    fn default() -> Self {
        Attrs {
            fg: Color::DEFAULT,
            bg: Color::DEFAULT,
            flags: 0,
            underline: Underline::None,
            hyperlink: 0,
        }
    }
}

impl Attrs {
    pub const fn has(self, flag: u16) -> bool {
        self.flags & flag != 0
    }

    pub const fn is_plain(self) -> bool {
        self.fg.is_default()
            && self.bg.is_default()
            && self.flags == 0
            && matches!(self.underline, Underline::None)
            && self.hyperlink == 0
    }
}

impl std::fmt::Debug for Attrs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Attrs{{fg:{:?}, bg:{:?}, flags:{:#06x}, ul:{:?}}}",
            self.fg, self.bg, self.flags, self.underline
        )
    }
}
