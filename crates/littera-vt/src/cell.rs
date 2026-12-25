//! One grid cell: 24 bytes.

use crate::attrs::Attrs;

/// A continuation cell (`'\0'`) is the right half of a wide character.
pub const CONT: char = '\0';

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    pub ch: char,
    pub attrs: Attrs,
    /// 0 = no cluster; otherwise index+1 into the terminal's cluster pool.
    /// Used for base char + combining marks.
    pub cluster: u32,
}

impl Cell {
    pub fn new(ch: char, attrs: Attrs) -> Cell {
        Cell {
            ch,
            attrs,
            cluster: 0,
        }
    }

    /// Blank cell with the given attributes (background color matters for BCE).
    pub fn blank(attrs: Attrs) -> Cell {
        Cell {
            ch: ' ',
            attrs,
            cluster: 0,
        }
    }

    /// Right half of a wide character.
    pub fn continuation(attrs: Attrs) -> Cell {
        Cell {
            ch: CONT,
            attrs,
            cluster: 0,
        }
    }

    pub fn is_continuation(&self) -> bool {
        self.ch == CONT
    }

    pub fn is_blank(&self) -> bool {
        self.ch == ' ' && self.cluster == 0 && self.attrs.is_plain()
    }
}

impl Default for Cell {
    fn default() -> Self {
        Cell {
            ch: ' ',
            attrs: Attrs::default(),
            cluster: 0,
        }
    }
}

impl std::fmt::Debug for Cell {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Cell({:?}, {:?}, cluster={})",
            self.ch, self.attrs, self.cluster
        )
    }
}
