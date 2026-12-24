//! littera-vt: terminal state machine and grid, with no GUI dependency.
//!
//! Feed bytes from a pty (or any source) into [`Terminal::feed`]; read the
//! screen back with [`Terminal::screen_lines`]. Everything here is headless
//! and unit-testable.

pub mod attrs;
pub mod cell;
pub mod color;
pub mod grid;
pub mod modes;
pub mod terminal;

pub use attrs::{Attrs, Underline};
pub use cell::Cell;
pub use color::{indexed_rgb, Color};
pub use grid::{Grid, Row};
pub use modes::{MouseMode, Modes};
pub use terminal::{ClipboardReq, Cursor, CursorShape, PromptMark, Terminal};
