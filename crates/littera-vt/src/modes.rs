//! Terminal modes (DECSET/DECRST, SM/RM).

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum MouseMode {
    #[default]
    None,
    Click,
    Drag,
    Move,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Modes {
    pub autowrap: bool,
    pub origin: bool,
    pub insert: bool,
    pub cursor_visible: bool,
    pub cursor_blink: bool,
    pub alt_screen: bool,
    pub app_cursor: bool,
    pub app_keypad: bool,
    pub newline: bool,
    pub bracketed_paste: bool,
    pub mouse: MouseMode,
    /// SGR (1006) mouse encoding.
    pub mouse_sgr: bool,
    /// 1016 = SGR pixel mode.
    pub mouse_pixels: bool,
    /// 1007 = alternate scroll: wheel in the alternate screen sends arrow keys.
    pub alt_scroll: bool,
    pub focus: bool,
    /// Synchronized output (2026).
    pub sync_output: bool,
    /// Grapheme clustering (2027).
    pub unicode_mode: bool,
    /// Kitty keyboard protocol flags (CSI > flags u), 0 = legacy.
    pub kitty_keyboard: u32,
}

impl Default for Modes {
    fn default() -> Self {
        Modes {
            autowrap: true,
            origin: false,
            insert: false,
            cursor_visible: true,
            cursor_blink: false,
            alt_screen: false,
            app_cursor: false,
            app_keypad: false,
            newline: false,
            bracketed_paste: false,
            mouse: MouseMode::None,
            mouse_sgr: false,
            mouse_pixels: false,
            alt_scroll: false,
            focus: false,
            sync_output: false,
            unicode_mode: false,
            kitty_keyboard: 0,
        }
    }
}
