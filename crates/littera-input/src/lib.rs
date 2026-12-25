//! Key and mouse encoding. Independent of winit and of any windowing library.
//!
//! The app translates winit events into [`Key`] + [`Mods`] + text and asks
//! this crate for the bytes to write into the pty.

use littera_vt::{Modes, MouseMode};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    Char(char),
    Enter,
    Tab,
    Backspace,
    Escape,
    Delete,
    Insert,
    Home,
    End,
    PageUp,
    PageDown,
    Up,
    Down,
    Left,
    Right,
    F(u8),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub super_key: bool,
    /// AltGr on Windows/Linux layouts (reported as ctrl+alt by some systems).
    pub altgr: bool,
}

impl Mods {
    pub const NONE: Mods = Mods {
        shift: false,
        ctrl: false,
        alt: false,
        super_key: false,
        altgr: false,
    };

    pub fn is_empty(self) -> bool {
        !(self.shift || self.ctrl || self.alt || self.super_key || self.altgr)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyKind {
    Press,
    Repeat,
    Release,
}

// Kitty keyboard protocol flags (CSI > flags u).
// Source: https://sw.kovidgoyal.net/kitty/keyboard-protocol/
const KITTY_DISAMBIGUATE: u32 = 1;
const KITTY_REPORT_EVENTS: u32 = 2;
const KITTY_REPORT_ALL: u32 = 8;
const KITTY_REPORT_TEXT: u32 = 16;

/// Encode a key event for the child program. Returns the bytes to write; an
/// empty vector means nothing should be sent.
///
/// `text` is the text the keyboard layout (or IME) produced for this key, if
/// any; it takes precedence over the raw key when no ctrl/alt is held.
///
/// Kitty keyboard protocol (https://sw.kovidgoyal.net/kitty/keyboard-protocol/):
///
/// Implemented flags:
/// - 1 (disambiguate): Escape, Enter, Tab, Backspace and printable keys with
///   ctrl/alt/super become `CSI ... u`. Functional keys keep their legacy
///   sequences (arrows, Home/End, F1-F12, Insert/Delete/PgUp/PgDn) because the
///   task's contract treats flag 1 as covering only the ambiguous keys and
///   modified text keys. Note that upstream kitty keeps Enter/Tab/Backspace as
///   legacy bytes under flag 1; we disambiguate them as requested here.
/// - 2 (report event types): appends `:1` press, `:2` repeat, `:3` release to
///   the modifiers field, and makes release events reportable. A release is
///   only emitted when the key is encoded as `CSI ... u`; legacy sequences have
///   no way to express a release.
/// - 8 (report all keys as escape codes): every key is encoded as `CSI ... u`,
///   including plain text keys and functional keys (using kitty's PUA codes).
/// - 16 (report associated text): appends `;cp1:cp2...` with the text code
///   points; implies `CSI ... u` for text-producing keys when flag 8 is off.
///
/// Not implemented:
/// - 4 (report alternate keys): no shifted-key / base-layout-key sub-fields.
/// - lock modifiers (caps lock, num lock) and hyper/meta modifier bits.
/// - modifier key events (Shift/Ctrl/Alt/Super pressed on their own).
///
/// Sources:
/// - Protocol and encoding: https://sw.kovidgoyal.net/kitty/keyboard-protocol/
/// - Functional key table (PUA numbers): section "Functional key definitions"
///   of the same document (ESCAPE 27, ENTER 13, TAB 9, BACKSPACE 127,
///   INSERT 57348, DELETE 57349, LEFT 57350, RIGHT 57351, UP 57352,
///   DOWN 57353, PAGE_UP 57354, PAGE_DOWN 57355, HOME 57356, END 57357,
///   F1 57364 ... F12 57375).
/// - Legacy ctrl mapping: section "Legacy ctrl mapping of ASCII keys" of the
///   same document (superset of the VT-100 table).
/// - Mouse: xterm SGR 1006 and legacy X10 encodings.
pub fn encode_key(
    key: Key,
    mods: Mods,
    kind: KeyKind,
    text: Option<&str>,
    modes: &Modes,
) -> Vec<u8> {
    let kitty = modes.kitty_keyboard;
    let report_events = kitty & KITTY_REPORT_EVENTS != 0;

    // (a) Without event reporting a release produces nothing.
    if kind == KeyKind::Release && !report_events {
        return Vec::new();
    }

    // AltGr is delivered as ctrl+alt by some platforms. When the layout
    // produced text, that pair belongs to the layout, not to a chord.
    let mut mods = mods;
    if mods.altgr {
        mods.ctrl = false;
        mods.alt = false;
    }

    let text = text.filter(|t| !t.is_empty());
    let char_key = matches!(key, Key::Char(_));
    let chord = mods.ctrl || mods.alt || mods.super_key;

    let flag_disambiguate = kitty & KITTY_DISAMBIGUATE != 0;
    let flag_all = kitty & KITTY_REPORT_ALL != 0;
    let flag_text = kitty & KITTY_REPORT_TEXT != 0;

    let ambiguous = matches!(key, Key::Escape | Key::Enter | Key::Tab | Key::Backspace);
    let produces_text = char_key && !mods.ctrl && !mods.alt;

    let kitty_csi_u = kitty != 0
        && (flag_all
            || (flag_disambiguate && (ambiguous || (char_key && chord)))
            || (flag_text && produces_text));

    if kitty_csi_u {
        if let Some(seq) = encode_kitty_functional(key, mods, kind, kitty) {
            return seq;
        }
        let Some(code) = kitty_key_code(key, mods) else {
            return Vec::new();
        };
        let mut fallback = String::new();
        let kitty_text = if flag_text && produces_text && kind != KeyKind::Release {
            match text {
                Some(t) => Some(t),
                None => {
                    if let Key::Char(c) = key {
                        fallback.push(c);
                        Some(fallback.as_str())
                    } else {
                        None
                    }
                }
            }
        } else {
            None
        };
        return kitty_sequence(code, mods, kind, kitty, kitty_text);
    }

    // Event reporting alone cannot express a release of a legacy sequence.
    if kind == KeyKind::Release {
        return Vec::new();
    }

    // Legacy encodings.
    match key {
        Key::Char(c) => encode_char(c, mods, text),
        Key::Enter => {
            let mut out = Vec::new();
            if mods.alt {
                out.push(0x1b);
            }
            // Ctrl+Enter is LF (readline's accept-line).
            out.push(if mods.ctrl { b'\n' } else { b'\r' });
            out
        }
        Key::Tab => {
            let mut out = Vec::new();
            if mods.alt {
                out.push(0x1b);
            }
            if mods.shift && !mods.ctrl && !mods.super_key {
                out.extend_from_slice(b"\x1b[Z");
            } else {
                out.push(b'\t');
            }
            out
        }
        Key::Backspace => {
            let mut out = Vec::new();
            if mods.alt {
                out.push(0x1b);
            }
            out.push(if mods.ctrl { 0x08 } else { 0x7f });
            out
        }
        Key::Escape => {
            let mut out = Vec::new();
            if mods.alt {
                out.push(0x1b);
            }
            out.push(0x1b);
            out
        }
        _ => {
            let m = xterm_modifiers(mods);

            // Arrows, Home and End: SS3 in application cursor mode, CSI
            // otherwise; any modifier switches to CSI 1;m X.
            if let Some(final_byte) = cursor_final(key) {
                let mut out = Vec::new();
                if m > 1 {
                    out.extend_from_slice(format!("\x1b[1;{}", m).as_bytes());
                } else if modes.app_cursor {
                    out.extend_from_slice(b"\x1bO");
                } else {
                    out.extend_from_slice(b"\x1b[");
                }
                out.push(final_byte);
                return out;
            }

            // Insert, Delete, PageUp, PageDown: CSI n ~ with optional ;m.
            if let Some(n) = tilde_number(key) {
                return if m > 1 {
                    format!("\x1b[{};{}~", n, m).into_bytes()
                } else {
                    format!("\x1b[{}~", n).into_bytes()
                };
            }

            if let Key::F(n) = key {
                if (1..=4).contains(&n) {
                    let letter = char::from(b'P' + (n - 1));
                    return if m > 1 {
                        format!("\x1b[1;{}{}", m, letter).into_bytes()
                    } else {
                        format!("\x1bO{}", letter).into_bytes()
                    };
                }
                let num = match n {
                    5 => 15,
                    6 => 17,
                    7 => 18,
                    8 => 19,
                    9 => 20,
                    10 => 21,
                    11 => 23,
                    12 => 24,
                    _ => return Vec::new(),
                };
                return if m > 1 {
                    format!("\x1b[{};{}~", num, m).into_bytes()
                } else {
                    format!("\x1b[{}~", num).into_bytes()
                };
            }

            Vec::new()
        }
    }
}

/// Legacy encoding of a printable key.
fn encode_char(c: char, mods: Mods, text: Option<&str>) -> Vec<u8> {
    // (b) Layout text wins when neither ctrl nor alt is held: respects the
    // keyboard layout, dead keys and IME composition.
    if !mods.ctrl && !mods.alt {
        if let Some(t) = text {
            return t.as_bytes().to_vec();
        }
        let mut buf = [0u8; 4];
        return c.encode_utf8(&mut buf).as_bytes().to_vec();
    }

    // (d) ctrl chords map to C0 control bytes.
    if mods.ctrl {
        if let Some(byte) = ctrl_byte(c) {
            let mut out = Vec::new();
            if mods.alt {
                out.push(0x1b);
            }
            out.push(byte);
            return out;
        }
    }

    // alt+char (or an unmapped ctrl chord) prefixes ESC.
    let mut out = Vec::new();
    if mods.alt {
        out.push(0x1b);
    }
    match text {
        Some(t) => out.extend_from_slice(t.as_bytes()),
        None => {
            let mut buf = [0u8; 4];
            out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
        }
    }
    out
}

/// ctrl mapping of ASCII keys, from the "Legacy ctrl mapping of ASCII keys"
/// table in the kitty keyboard protocol document (a superset of the VT-100
/// Table 3-5). Returns `None` for keys the table leaves untouched.
fn ctrl_byte(c: char) -> Option<u8> {
    Some(match c {
        'a'..='z' => c as u8 - b'a' + 1,
        'A'..='Z' => c as u8 - b'A' + 1,
        ' ' | '@' | '2' => 0x00,
        '3' => 0x1b,
        '4' => 0x1c,
        '5' => 0x1d,
        '6' => 0x1e,
        '7' | '/' => 0x1f,
        '8' | '?' => 0x7f,
        '9' => b'9',
        '0' => b'0',
        '1' => b'1',
        '[' => 0x1b,
        '\\' => 0x1c,
        ']' => 0x1d,
        '^' | '~' => 0x1e,
        '_' => 0x1f,
        _ => return None,
    })
}

/// xterm modifier parameter: 1 + shift + 2*alt + 4*ctrl + 8*super.
fn xterm_modifiers(mods: Mods) -> u8 {
    1 + u8::from(mods.shift)
        + 2 * u8::from(mods.alt)
        + 4 * u8::from(mods.ctrl)
        + 8 * u8::from(mods.super_key)
}

/// Kitty modifier parameter (same bit layout as xterm's).
fn kitty_modifiers(mods: Mods) -> u32 {
    u32::from(xterm_modifiers(mods))
}

fn cursor_final(key: Key) -> Option<u8> {
    match key {
        Key::Up => Some(b'A'),
        Key::Down => Some(b'B'),
        Key::Right => Some(b'C'),
        Key::Left => Some(b'D'),
        Key::Home => Some(b'H'),
        Key::End => Some(b'F'),
        _ => None,
    }
}

fn tilde_number(key: Key) -> Option<u32> {
    match key {
        Key::Insert => Some(2),
        Key::Delete => Some(3),
        Key::PageUp => Some(5),
        Key::PageDown => Some(6),
        _ => None,
    }
}

/// Encode functional keys (arrows, Home/End, Ins/Del/PgUp/PgDn, F1-F12)
/// according to the Kitty keyboard protocol functional key table:
/// - Arrows / Home / End / F1 / F2 / F4 use `CSI [1;mods:event] <letter>`
/// - Insert / Delete / PageUp / PageDown / F3 (13) / F5-F12 use `CSI <num>[;mods:event] ~`
fn encode_kitty_functional(key: Key, mods: Mods, kind: KeyKind, kitty: u32) -> Option<Vec<u8>> {
    let report_events = kitty & KITTY_REPORT_EVENTS != 0;
    let m = kitty_modifiers(mods);
    let need_event = report_events && kind != KeyKind::Press;
    let mod_field = |buf: &mut String| {
        if m > 1 || need_event {
            buf.push(';');
            buf.push_str(&m.to_string());
            if need_event {
                buf.push(':');
                buf.push_str(match kind {
                    KeyKind::Press => "1",
                    KeyKind::Repeat => "2",
                    KeyKind::Release => "3",
                });
            }
        }
    };

    let letter = match key {
        Key::Up => Some('A'),
        Key::Down => Some('B'),
        Key::Right => Some('C'),
        Key::Left => Some('D'),
        Key::Home => Some('H'),
        Key::End => Some('F'),
        Key::F(1) => Some('P'),
        Key::F(2) => Some('Q'),
        Key::F(4) => Some('S'),
        _ => None,
    };
    if let Some(ch) = letter {
        let mut s = String::from("\x1b[");
        if m > 1 || need_event {
            s.push('1');
            mod_field(&mut s);
        }
        s.push(ch);
        return Some(s.into_bytes());
    }

    let num = match key {
        Key::Insert => Some(2u32),
        Key::Delete => Some(3),
        Key::PageUp => Some(5),
        Key::PageDown => Some(6),
        Key::F(3) => Some(13),
        Key::F(5) => Some(15),
        Key::F(6) => Some(17),
        Key::F(7) => Some(18),
        Key::F(8) => Some(19),
        Key::F(9) => Some(20),
        Key::F(10) => Some(21),
        Key::F(11) => Some(23),
        Key::F(12) => Some(24),
        _ => None,
    };
    if let Some(n) = num {
        let mut s = format!("\x1b[{n}");
        mod_field(&mut s);
        s.push('~');
        return Some(s.into_bytes());
    }

    None
}

/// Kitty `unicode-key-code` for CSI u keys (printable chars, Esc, Enter, Tab,
/// Backspace). Functional keys are handled by `encode_kitty_functional`.
fn kitty_key_code(key: Key, mods: Mods) -> Option<u32> {
    Some(match key {
        Key::Char(c) => {
            // The protocol always reports the unshifted key.
            let base = if mods.shift && c.is_ascii_uppercase() {
                c.to_ascii_lowercase()
            } else {
                c
            };
            base as u32
        }
        Key::Escape => 27,
        Key::Enter => 13,
        Key::Tab => 9,
        Key::Backspace => 127,
        _ => return None,
    })
}

/// Build `CSI code:alt ; modifiers:event ; text-codepoints u`.
fn kitty_sequence(code: u32, mods: Mods, kind: KeyKind, kitty: u32, text: Option<&str>) -> Vec<u8> {
    let report_events = kitty & KITTY_REPORT_EVENTS != 0;
    let m = kitty_modifiers(mods);

    let mut text_field: Option<String> = None;
    if kitty & KITTY_REPORT_TEXT != 0 {
        if let Some(t) = text {
            // Associated text must not carry control codes (kitty spec).
            let cps: Vec<u32> = t
                .chars()
                .filter(|c| !c.is_control())
                .map(|c| c as u32)
                .collect();
            if !cps.is_empty() {
                text_field = Some(cps.iter().map(u32::to_string).collect::<Vec<_>>().join(":"));
            }
        }
    }

    let mut out = Vec::new();
    out.extend_from_slice(b"\x1b[");
    out.extend_from_slice(code.to_string().as_bytes());

    if m > 1 || report_events || text_field.is_some() {
        out.push(b';');
        if m > 1 || report_events {
            out.extend_from_slice(m.to_string().as_bytes());
        }
        if report_events {
            let event = match kind {
                KeyKind::Press => 1,
                KeyKind::Repeat => 2,
                KeyKind::Release => 3,
            };
            out.push(b':');
            out.extend_from_slice(event.to_string().as_bytes());
        }
    }
    if let Some(field) = text_field {
        out.push(b';');
        out.extend_from_slice(field.as_bytes());
    }
    out.push(b'u');
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseAction {
    Press,
    Release,
    Motion,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Middle,
    Right,
    WheelUp,
    WheelDown,
    WheelLeft,
    WheelRight,
    None,
}

/// Encode a mouse event when the child asked for mouse reporting. `col`/`row`
/// are 1-based cell coordinates. Returns `None` when reporting is off.
///
/// Modes:
/// - `MouseMode::Click`: press and release only; motion returns `None`.
/// - `MouseMode::Drag`: press, release, and motion while a button is held.
/// - `MouseMode::Move`: every motion, with or without a button (button 3 +
///   32 = 35 when no button is held).
///
/// Encoding: SGR 1006 (`CSI < b ; col ; row M` press/motion, `m` release)
/// when `modes.mouse_sgr` is set; otherwise legacy X10 (`CSI M` plus three
/// bytes, button 3 on release, coordinates clamped to 223).
pub fn encode_mouse(
    action: MouseAction,
    button: MouseButton,
    col: usize,
    row: usize,
    mods: Mods,
    modes: &Modes,
) -> Option<Vec<u8>> {
    if modes.mouse == MouseMode::None {
        return None;
    }

    if action == MouseAction::Motion {
        match modes.mouse {
            MouseMode::Click => return None,
            MouseMode::Drag if button == MouseButton::None => return None,
            _ => {}
        }
    } else if button == MouseButton::None {
        // A press or release with no button carries no meaning.
        return None;
    }

    let col = col.max(1);
    let row = row.max(1);

    // SGR mouse modifier bits: shift 4, alt 8, ctrl 16 (super is not encoded).
    let mod_bits = u8::from(mods.shift) * 4 + u8::from(mods.alt) * 8 + u8::from(mods.ctrl) * 16;

    if modes.mouse_sgr {
        let mut code = button_code(button);
        if action == MouseAction::Motion {
            code += 32;
        }
        code += mod_bits;
        let final_byte = if action == MouseAction::Release {
            b'm'
        } else {
            b'M'
        };
        let mut out = format!("\x1b[<{};{};{}", code, col, row).into_bytes();
        out.push(final_byte);
        Some(out)
    } else {
        // Legacy X10: release always reports button 3; coordinates clamp to
        // 223 so 32 + value stays inside a single byte.
        let mut code = match action {
            MouseAction::Release => 3,
            _ => button_code(button),
        };
        if action == MouseAction::Motion {
            code += 32;
        }
        code += mod_bits;
        let c = col.min(223) as u8;
        let r = row.min(223) as u8;
        Some(vec![0x1b, b'[', b'M', 32 + code, 32 + c, 32 + r])
    }
}

fn button_code(button: MouseButton) -> u8 {
    match button {
        MouseButton::Left => 0,
        MouseButton::Middle => 1,
        MouseButton::Right => 2,
        MouseButton::None => 3,
        MouseButton::WheelUp => 64,
        MouseButton::WheelDown => 65,
        MouseButton::WheelLeft => 66,
        MouseButton::WheelRight => 67,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Mods = Mods::NONE;
    const SHIFT: Mods = Mods {
        shift: true,
        ..Mods::NONE
    };
    const CTRL: Mods = Mods {
        ctrl: true,
        ..Mods::NONE
    };
    const ALT: Mods = Mods {
        alt: true,
        ..Mods::NONE
    };
    const SUPER: Mods = Mods {
        super_key: true,
        ..Mods::NONE
    };
    const ALTGR: Mods = Mods {
        ctrl: true,
        alt: true,
        altgr: true,
        ..Mods::NONE
    };
    const CTRL_SHIFT: Mods = Mods {
        ctrl: true,
        shift: true,
        ..Mods::NONE
    };
    const CTRL_ALT: Mods = Mods {
        ctrl: true,
        alt: true,
        ..Mods::NONE
    };
    const SHIFT_ALT: Mods = Mods {
        shift: true,
        alt: true,
        ..Mods::NONE
    };

    fn legacy() -> Modes {
        Modes::default()
    }

    fn app_cursor() -> Modes {
        Modes {
            app_cursor: true,
            ..Modes::default()
        }
    }

    fn kitty(flags: u32) -> Modes {
        Modes {
            kitty_keyboard: flags,
            ..Modes::default()
        }
    }

    fn key(key: Key, mods: Mods, text: Option<&str>, modes: &Modes) -> Vec<u8> {
        encode_key(key, mods, KeyKind::Press, text, modes)
    }

    fn kitty_event(key: Key, mods: Mods, kind: KeyKind, text: Option<&str>, flags: u32) -> Vec<u8> {
        encode_key(key, mods, kind, text, &kitty(flags))
    }

    #[test]
    fn mods_helper() {
        assert!(Mods::NONE.is_empty());
        assert!(
            !Mods {
                ctrl: true,
                ..Mods::NONE
            }
            .is_empty()
        );
    }

    // ---------- legacy text and control keys ----------

    #[test]
    fn plain_char_with_text() {
        assert_eq!(key(Key::Char('a'), NONE, Some("a"), &legacy()), b"a");
    }

    #[test]
    fn plain_char_without_text() {
        assert_eq!(key(Key::Char('z'), NONE, None, &legacy()), b"z");
    }

    #[test]
    fn ime_text_utf8() {
        let out = key(Key::Char(' '), NONE, Some("ñ"), &legacy());
        assert_eq!(out, "ñ".as_bytes());
        let out = key(Key::Char(' '), NONE, Some("漢字"), &legacy());
        assert_eq!(out, "漢字".as_bytes());
    }

    #[test]
    fn dead_key_composed_text() {
        assert_eq!(
            key(Key::Char('e'), NONE, Some("é"), &legacy()),
            "é".as_bytes()
        );
    }

    #[test]
    fn shifted_char_uses_text() {
        assert_eq!(key(Key::Char('a'), SHIFT, Some("A"), &legacy()), b"A");
    }

    #[test]
    fn altgr_text_is_not_a_ctrl_alt_chord() {
        // Windows reports AltGr as ctrl+alt; the layout text must win.
        assert_eq!(key(Key::Char('2'), ALTGR, Some("@"), &legacy()), b"@");
        assert_eq!(
            key(Key::Char('2'), ALTGR, Some("€"), &legacy()),
            "€".as_bytes()
        );
    }

    #[test]
    fn enter_variants() {
        assert_eq!(key(Key::Enter, NONE, None, &legacy()), b"\r");
        assert_eq!(key(Key::Enter, CTRL, None, &legacy()), b"\n");
        assert_eq!(key(Key::Enter, ALT, None, &legacy()), b"\x1b\r");
        assert_eq!(key(Key::Enter, CTRL_ALT, None, &legacy()), b"\x1b\n");
    }

    #[test]
    fn tab_variants() {
        assert_eq!(key(Key::Tab, NONE, None, &legacy()), b"\t");
        assert_eq!(key(Key::Tab, SHIFT, None, &legacy()), b"\x1b[Z");
        assert_eq!(key(Key::Tab, ALT, None, &legacy()), b"\x1b\t");
        assert_eq!(key(Key::Tab, CTRL, None, &legacy()), b"\t");
        assert_eq!(key(Key::Tab, SHIFT_ALT, None, &legacy()), b"\x1b\x1b[Z");
    }

    #[test]
    fn backspace_variants() {
        assert_eq!(key(Key::Backspace, NONE, None, &legacy()), b"\x7f");
        assert_eq!(key(Key::Backspace, CTRL, None, &legacy()), b"\x08");
        assert_eq!(key(Key::Backspace, ALT, None, &legacy()), b"\x1b\x7f");
    }

    #[test]
    fn escape_variants() {
        assert_eq!(key(Key::Escape, NONE, None, &legacy()), b"\x1b");
        assert_eq!(key(Key::Escape, ALT, None, &legacy()), b"\x1b\x1b");
        assert_eq!(key(Key::Escape, CTRL, None, &legacy()), b"\x1b");
    }

    #[test]
    fn ctrl_letters_map_to_c0() {
        let cases = [
            ('a', 0x01u8),
            ('b', 0x02),
            ('c', 0x03),
            ('d', 0x04),
            ('e', 0x05),
            ('f', 0x06),
            ('g', 0x07),
            ('h', 0x08),
            ('i', 0x09),
            ('j', 0x0a),
            ('k', 0x0b),
            ('l', 0x0c),
            ('m', 0x0d),
            ('n', 0x0e),
            ('o', 0x0f),
            ('p', 0x10),
            ('q', 0x11),
            ('r', 0x12),
            ('s', 0x13),
            ('t', 0x14),
            ('u', 0x15),
            ('v', 0x16),
            ('w', 0x17),
            ('x', 0x18),
            ('y', 0x19),
            ('z', 0x1a),
        ];
        for (c, byte) in cases {
            assert_eq!(
                key(Key::Char(c), CTRL, None, &legacy()),
                vec![byte],
                "ctrl+{c}"
            );
        }
    }

    #[test]
    fn ctrl_uppercase_letter_is_same_as_lowercase() {
        assert_eq!(key(Key::Char('C'), CTRL, None, &legacy()), vec![0x03]);
        assert_eq!(key(Key::Char('C'), CTRL_SHIFT, None, &legacy()), vec![0x03]);
    }

    #[test]
    fn ctrl_symbol_table() {
        let cases = [
            ('@', 0x00u8),
            ('[', 0x1b),
            ('\\', 0x1c),
            (']', 0x1d),
            ('^', 0x1e),
            ('_', 0x1f),
            ('?', 0x7f),
            (' ', 0x00),
            ('/', 0x1f),
        ];
        for (c, byte) in cases {
            assert_eq!(
                key(Key::Char(c), CTRL, None, &legacy()),
                vec![byte],
                "ctrl+{c:?}"
            );
        }
    }

    #[test]
    fn ctrl_digits_follow_kitty_table() {
        // From the kitty "Legacy ctrl mapping of ASCII keys" table.
        assert_eq!(key(Key::Char('2'), CTRL, None, &legacy()), vec![0x00]);
        assert_eq!(key(Key::Char('3'), CTRL, None, &legacy()), vec![0x1b]);
        assert_eq!(key(Key::Char('4'), CTRL, None, &legacy()), vec![0x1c]);
        assert_eq!(key(Key::Char('8'), CTRL, None, &legacy()), vec![0x7f]);
        assert_eq!(key(Key::Char('9'), CTRL, None, &legacy()), b"9");
        assert_eq!(key(Key::Char('1'), CTRL, None, &legacy()), b"1");
    }

    #[test]
    fn alt_char_prefixes_esc() {
        assert_eq!(key(Key::Char('a'), ALT, Some("a"), &legacy()), b"\x1ba");
        assert_eq!(key(Key::Char('1'), ALT, None, &legacy()), b"\x1b1");
    }

    #[test]
    fn alt_with_layout_text_prefixes_esc() {
        assert_eq!(
            key(Key::Char('n'), ALT, Some("ñ"), &legacy()),
            "\x1bñ".as_bytes()
        );
    }

    #[test]
    fn ctrl_alt_char_is_esc_plus_control_byte() {
        assert_eq!(
            key(Key::Char('a'), CTRL_ALT, None, &legacy()),
            vec![0x1b, 0x01]
        );
        assert_eq!(
            key(Key::Char('['), CTRL_ALT, None, &legacy()),
            vec![0x1b, 0x1b]
        );
    }

    #[test]
    fn unmapped_ctrl_char_is_left_untouched() {
        // Ctrl+é has no C0 mapping; xterm-like terminals send the char.
        assert_eq!(key(Key::Char('é'), CTRL, None, &legacy()), "é".as_bytes());
    }

    // ---------- legacy cursor and function keys ----------

    #[test]
    fn arrows_legacy_csi() {
        assert_eq!(key(Key::Up, NONE, None, &legacy()), b"\x1b[A");
        assert_eq!(key(Key::Down, NONE, None, &legacy()), b"\x1b[B");
        assert_eq!(key(Key::Right, NONE, None, &legacy()), b"\x1b[C");
        assert_eq!(key(Key::Left, NONE, None, &legacy()), b"\x1b[D");
    }

    #[test]
    fn arrows_app_cursor_ss3() {
        let modes = app_cursor();
        assert_eq!(key(Key::Up, NONE, None, &modes), b"\x1bOA");
        assert_eq!(key(Key::Down, NONE, None, &modes), b"\x1bOB");
        assert_eq!(key(Key::Right, NONE, None, &modes), b"\x1bOC");
        assert_eq!(key(Key::Left, NONE, None, &modes), b"\x1bOD");
    }

    #[test]
    fn home_end_legacy_and_app_cursor() {
        assert_eq!(key(Key::Home, NONE, None, &legacy()), b"\x1b[H");
        assert_eq!(key(Key::End, NONE, None, &legacy()), b"\x1b[F");
        let modes = app_cursor();
        assert_eq!(key(Key::Home, NONE, None, &modes), b"\x1bOH");
        assert_eq!(key(Key::End, NONE, None, &modes), b"\x1bOF");
    }

    #[test]
    fn arrows_with_modifiers_use_csi_1_m() {
        assert_eq!(key(Key::Up, SHIFT, None, &legacy()), b"\x1b[1;2A");
        assert_eq!(key(Key::Up, ALT, None, &legacy()), b"\x1b[1;3A");
        assert_eq!(key(Key::Up, CTRL, None, &legacy()), b"\x1b[1;5A");
        assert_eq!(key(Key::Up, SUPER, None, &legacy()), b"\x1b[1;9A");
        assert_eq!(key(Key::Left, CTRL_SHIFT, None, &legacy()), b"\x1b[1;6D");
        assert_eq!(key(Key::Right, CTRL_ALT, None, &legacy()), b"\x1b[1;7C");
        assert_eq!(key(Key::Down, SHIFT_ALT, None, &legacy()), b"\x1b[1;4B");
        assert_eq!(key(Key::End, CTRL, None, &legacy()), b"\x1b[1;5F");
        assert_eq!(key(Key::Home, ALT, None, &legacy()), b"\x1b[1;3H");
    }

    #[test]
    fn modified_arrows_ignore_app_cursor() {
        // CSI 1;m X is used even when DECCKM is active.
        let modes = app_cursor();
        assert_eq!(key(Key::Up, CTRL, None, &modes), b"\x1b[1;5A");
        assert_eq!(key(Key::Left, SHIFT, None, &modes), b"\x1b[1;2D");
    }

    #[test]
    fn insert_delete_page_keys() {
        assert_eq!(key(Key::Insert, NONE, None, &legacy()), b"\x1b[2~");
        assert_eq!(key(Key::Delete, NONE, None, &legacy()), b"\x1b[3~");
        assert_eq!(key(Key::PageUp, NONE, None, &legacy()), b"\x1b[5~");
        assert_eq!(key(Key::PageDown, NONE, None, &legacy()), b"\x1b[6~");
    }

    #[test]
    fn insert_delete_page_keys_with_modifiers() {
        assert_eq!(key(Key::Insert, SHIFT, None, &legacy()), b"\x1b[2;2~");
        assert_eq!(key(Key::Delete, CTRL, None, &legacy()), b"\x1b[3;5~");
        assert_eq!(key(Key::PageUp, ALT, None, &legacy()), b"\x1b[5;3~");
        assert_eq!(
            key(Key::PageDown, CTRL_SHIFT, None, &legacy()),
            b"\x1b[6;6~"
        );
    }

    #[test]
    fn f1_to_f4_ss3_and_modified() {
        assert_eq!(key(Key::F(1), NONE, None, &legacy()), b"\x1bOP");
        assert_eq!(key(Key::F(2), NONE, None, &legacy()), b"\x1bOQ");
        assert_eq!(key(Key::F(3), NONE, None, &legacy()), b"\x1bOR");
        assert_eq!(key(Key::F(4), NONE, None, &legacy()), b"\x1bOS");
        assert_eq!(key(Key::F(1), SHIFT, None, &legacy()), b"\x1b[1;2P");
        assert_eq!(key(Key::F(2), CTRL, None, &legacy()), b"\x1b[1;5Q");
        assert_eq!(key(Key::F(3), ALT, None, &legacy()), b"\x1b[1;3R");
        assert_eq!(key(Key::F(4), CTRL_ALT, None, &legacy()), b"\x1b[1;7S");
    }

    #[test]
    fn f5_to_f12_tilde_numbers() {
        let cases = [
            (5, "15"),
            (6, "17"),
            (7, "18"),
            (8, "19"),
            (9, "20"),
            (10, "21"),
            (11, "23"),
            (12, "24"),
        ];
        for (n, num) in cases {
            let expected = format!("\x1b[{}~", num).into_bytes();
            assert_eq!(key(Key::F(n), NONE, None, &legacy()), expected, "F{n}");
        }
    }

    #[test]
    fn f5_to_f12_with_modifiers() {
        assert_eq!(key(Key::F(5), CTRL, None, &legacy()), b"\x1b[15;5~");
        assert_eq!(key(Key::F(6), SHIFT, None, &legacy()), b"\x1b[17;2~");
        assert_eq!(key(Key::F(12), CTRL_ALT, None, &legacy()), b"\x1b[24;7~");
    }

    #[test]
    fn unknown_function_key_is_empty() {
        assert_eq!(key(Key::F(0), NONE, None, &legacy()), Vec::<u8>::new());
        assert_eq!(key(Key::F(13), NONE, None, &legacy()), Vec::<u8>::new());
    }

    #[test]
    fn release_is_dropped_without_event_reporting() {
        let modes = legacy();
        assert_eq!(
            encode_key(Key::Char('a'), NONE, KeyKind::Release, Some("a"), &modes),
            Vec::<u8>::new()
        );
        assert_eq!(
            encode_key(Key::Up, NONE, KeyKind::Release, None, &modes),
            Vec::<u8>::new()
        );
        assert_eq!(
            encode_key(Key::Escape, NONE, KeyKind::Release, None, &kitty(1 | 8)),
            Vec::<u8>::new()
        );
    }

    #[test]
    fn repeat_without_event_reporting_is_a_press() {
        assert_eq!(
            encode_key(Key::Char('a'), NONE, KeyKind::Repeat, Some("a"), &legacy()),
            b"a"
        );
        assert_eq!(
            encode_key(Key::Up, NONE, KeyKind::Repeat, None, &legacy()),
            b"\x1b[A"
        );
    }

    // ---------- kitty keyboard protocol ----------

    #[test]
    fn kitty_flag1_disambiguates_escape_enter_tab_backspace() {
        assert_eq!(
            kitty_event(Key::Escape, NONE, KeyKind::Press, None, 1),
            b"\x1b[27u"
        );
        assert_eq!(
            kitty_event(Key::Enter, NONE, KeyKind::Press, None, 1),
            b"\x1b[13u"
        );
        assert_eq!(
            kitty_event(Key::Tab, NONE, KeyKind::Press, None, 1),
            b"\x1b[9u"
        );
        assert_eq!(
            kitty_event(Key::Backspace, NONE, KeyKind::Press, None, 1),
            b"\x1b[127u"
        );
        assert_eq!(
            kitty_event(Key::Tab, SHIFT, KeyKind::Press, None, 1),
            b"\x1b[9;2u"
        );
    }

    #[test]
    fn kitty_flag1_ctrl_letter() {
        assert_eq!(
            kitty_event(Key::Char('c'), CTRL, KeyKind::Press, None, 1),
            b"\x1b[99;5u"
        );
        assert_eq!(
            kitty_event(Key::Char('a'), CTRL_SHIFT, KeyKind::Press, Some("A"), 1),
            b"\x1b[97;6u"
        );
    }

    #[test]
    fn kitty_flag1_alt_and_ctrl_alt_letters() {
        assert_eq!(
            kitty_event(Key::Char('a'), ALT, KeyKind::Press, None, 1),
            b"\x1b[97;3u"
        );
        assert_eq!(
            kitty_event(Key::Char('a'), CTRL_ALT, KeyKind::Press, None, 1),
            b"\x1b[97;7u"
        );
        assert_eq!(
            kitty_event(Key::Char('a'), SUPER, KeyKind::Press, None, 1),
            b"\x1b[97;9u"
        );
    }

    #[test]
    fn kitty_flag1_plain_char_stays_text() {
        assert_eq!(
            kitty_event(Key::Char('a'), NONE, KeyKind::Press, Some("a"), 1),
            b"a"
        );
        assert_eq!(
            kitty_event(Key::Char('a'), SHIFT, KeyKind::Press, Some("A"), 1),
            b"A"
        );
        assert_eq!(
            kitty_event(Key::Enter, NONE, KeyKind::Press, None, 0),
            b"\r"
        );
    }

    #[test]
    fn kitty_flag1_functional_keys_keep_legacy_form() {
        assert_eq!(
            kitty_event(Key::Up, NONE, KeyKind::Press, None, 1),
            b"\x1b[A"
        );
        assert_eq!(
            kitty_event(Key::Up, CTRL, KeyKind::Press, None, 1),
            b"\x1b[1;5A"
        );
        assert_eq!(
            kitty_event(Key::F(1), NONE, KeyKind::Press, None, 1),
            b"\x1bOP"
        );
        assert_eq!(
            kitty_event(Key::Delete, NONE, KeyKind::Press, None, 1),
            b"\x1b[3~"
        );
        assert_eq!(
            kitty_event(Key::F(5), SHIFT, KeyKind::Press, None, 1),
            b"\x1b[15;2~"
        );
    }

    #[test]
    fn kitty_flag1_respects_app_cursor_and_altgr() {
        let mut modes = kitty(1);
        modes.app_cursor = true;
        assert_eq!(key(Key::Up, NONE, None, &modes), b"\x1bOA");
        assert_eq!(key(Key::Escape, NONE, None, &modes), b"\x1b[27u");
        assert_eq!(key(Key::Char('2'), ALTGR, Some("@"), &kitty(1)), b"@");
    }

    #[test]
    fn kitty_flag2_event_types_with_flag1() {
        assert_eq!(
            kitty_event(Key::Char('c'), CTRL, KeyKind::Press, None, 1 | 2),
            b"\x1b[99;5:1u"
        );
        assert_eq!(
            kitty_event(Key::Char('c'), CTRL, KeyKind::Repeat, None, 1 | 2),
            b"\x1b[99;5:2u"
        );
        assert_eq!(
            kitty_event(Key::Char('c'), CTRL, KeyKind::Release, None, 1 | 2),
            b"\x1b[99;5:3u"
        );
        assert_eq!(
            kitty_event(Key::Escape, NONE, KeyKind::Press, None, 1 | 2),
            b"\x1b[27;1:1u"
        );
        assert_eq!(
            kitty_event(Key::Escape, NONE, KeyKind::Release, None, 1 | 2),
            b"\x1b[27;1:3u"
        );
    }

    #[test]
    fn kitty_flag2_release_of_unencoded_key_is_empty() {
        // Plain text keys are not CSI-u under flag 1|2, so their release
        // cannot be expressed.
        assert_eq!(
            kitty_event(Key::Char('a'), NONE, KeyKind::Release, Some("a"), 1 | 2),
            Vec::<u8>::new()
        );
        assert_eq!(
            kitty_event(Key::Char('a'), NONE, KeyKind::Press, Some("a"), 1 | 2),
            b"a"
        );
    }

    #[test]
    fn kitty_flag2_alone_keeps_legacy_encoding() {
        assert_eq!(
            kitty_event(Key::Char('a'), CTRL, KeyKind::Press, None, 2),
            vec![0x01]
        );
        assert_eq!(
            kitty_event(Key::Char('a'), CTRL, KeyKind::Repeat, None, 2),
            vec![0x01]
        );
        assert_eq!(
            kitty_event(Key::Char('a'), CTRL, KeyKind::Release, None, 2),
            Vec::<u8>::new()
        );
    }

    #[test]
    fn kitty_flag8_encodes_every_key() {
        assert_eq!(
            kitty_event(Key::Char('a'), NONE, KeyKind::Press, Some("a"), 8),
            b"\x1b[97u"
        );
        assert_eq!(
            kitty_event(Key::Enter, NONE, KeyKind::Press, None, 8),
            b"\x1b[13u"
        );
        assert_eq!(
            kitty_event(Key::Tab, NONE, KeyKind::Press, None, 8),
            b"\x1b[9u"
        );
        assert_eq!(
            kitty_event(Key::Backspace, NONE, KeyKind::Press, None, 8),
            b"\x1b[127u"
        );
        assert_eq!(
            kitty_event(Key::Escape, NONE, KeyKind::Press, None, 8),
            b"\x1b[27u"
        );
        assert_eq!(
            kitty_event(Key::Up, NONE, KeyKind::Press, None, 8),
            b"\x1b[A"
        );
        assert_eq!(
            kitty_event(Key::Left, NONE, KeyKind::Press, None, 8),
            b"\x1b[D"
        );
        assert_eq!(
            kitty_event(Key::Right, NONE, KeyKind::Press, None, 8),
            b"\x1b[C"
        );
        assert_eq!(
            kitty_event(Key::Down, NONE, KeyKind::Press, None, 8),
            b"\x1b[B"
        );
        assert_eq!(
            kitty_event(Key::Home, NONE, KeyKind::Press, None, 8),
            b"\x1b[H"
        );
        assert_eq!(
            kitty_event(Key::End, NONE, KeyKind::Press, None, 8),
            b"\x1b[F"
        );
        assert_eq!(
            kitty_event(Key::Insert, NONE, KeyKind::Press, None, 8),
            b"\x1b[2~"
        );
        assert_eq!(
            kitty_event(Key::Delete, NONE, KeyKind::Press, None, 8),
            b"\x1b[3~"
        );
        assert_eq!(
            kitty_event(Key::PageUp, NONE, KeyKind::Press, None, 8),
            b"\x1b[5~"
        );
        assert_eq!(
            kitty_event(Key::PageDown, NONE, KeyKind::Press, None, 8),
            b"\x1b[6~"
        );
        // Modifiers + release events on functional keys.
        assert_eq!(
            kitty_event(Key::Up, CTRL, KeyKind::Release, None, 8 | 2),
            b"\x1b[1;5:3A"
        );
        assert_eq!(
            kitty_event(Key::Delete, SHIFT, KeyKind::Repeat, None, 8 | 2),
            b"\x1b[3;2:2~"
        );
    }

    #[test]
    fn kitty_flag8_function_keys() {
        assert_eq!(
            kitty_event(Key::F(1), NONE, KeyKind::Press, None, 8),
            b"\x1b[P"
        );
        assert_eq!(
            kitty_event(Key::F(2), NONE, KeyKind::Press, None, 8),
            b"\x1b[Q"
        );
        assert_eq!(
            kitty_event(Key::F(3), NONE, KeyKind::Press, None, 8),
            b"\x1b[13~"
        );
        assert_eq!(
            kitty_event(Key::F(4), NONE, KeyKind::Press, None, 8),
            b"\x1b[S"
        );
        assert_eq!(
            kitty_event(Key::F(5), NONE, KeyKind::Press, None, 8),
            b"\x1b[15~"
        );
        assert_eq!(
            kitty_event(Key::F(10), NONE, KeyKind::Press, None, 8),
            b"\x1b[21~"
        );
        assert_eq!(
            kitty_event(Key::F(12), NONE, KeyKind::Press, None, 8),
            b"\x1b[24~"
        );
    }

    #[test]
    fn kitty_flag8_modifiers() {
        assert_eq!(
            kitty_event(Key::Char('a'), SHIFT, KeyKind::Press, Some("A"), 8),
            b"\x1b[97;2u"
        );
        assert_eq!(
            kitty_event(Key::Char('a'), CTRL_SHIFT, KeyKind::Press, Some("A"), 8),
            b"\x1b[97;6u"
        );
        assert_eq!(
            kitty_event(Key::Char('a'), CTRL_ALT, KeyKind::Press, None, 8),
            b"\x1b[97;7u"
        );
        assert_eq!(
            kitty_event(Key::Char('a'), SUPER, KeyKind::Press, None, 8),
            b"\x1b[97;9u"
        );
        assert_eq!(
            kitty_event(Key::Char('a'), SHIFT_ALT, KeyKind::Press, None, 8),
            b"\x1b[97;4u"
        );
        // Shifted uppercase keys report the unshifted codepoint.
        assert_eq!(
            kitty_event(Key::Char('A'), SHIFT, KeyKind::Press, Some("A"), 8),
            b"\x1b[97;2u"
        );
    }

    #[test]
    fn kitty_flag8_with_events() {
        assert_eq!(
            kitty_event(Key::Char('w'), NONE, KeyKind::Press, Some("w"), 8 | 2),
            b"\x1b[119;1:1u"
        );
        assert_eq!(
            kitty_event(Key::Char('w'), NONE, KeyKind::Repeat, Some("w"), 8 | 2),
            b"\x1b[119;1:2u"
        );
        assert_eq!(
            kitty_event(Key::Char('w'), NONE, KeyKind::Release, Some("w"), 8 | 2),
            b"\x1b[119;1:3u"
        );
        assert_eq!(
            kitty_event(Key::Up, CTRL, KeyKind::Press, None, 8 | 2),
            b"\x1b[1;5A"
        );
        assert_eq!(
            kitty_event(Key::Up, CTRL, KeyKind::Release, None, 8 | 2),
            b"\x1b[1;5:3A"
        );
    }

    #[test]
    fn kitty_flag8_without_events_has_no_event_type() {
        assert_eq!(
            kitty_event(Key::Char('w'), NONE, KeyKind::Press, Some("w"), 8 | 1),
            b"\x1b[119u"
        );
        assert_eq!(
            kitty_event(Key::Char('w'), NONE, KeyKind::Repeat, Some("w"), 8 | 1),
            b"\x1b[119u"
        );
        assert_eq!(
            kitty_event(Key::Char('w'), NONE, KeyKind::Release, Some("w"), 8 | 1),
            Vec::<u8>::new()
        );
    }

    #[test]
    fn kitty_flag8_with_text() {
        assert_eq!(
            kitty_event(Key::Char('a'), NONE, KeyKind::Press, Some("a"), 8 | 16),
            b"\x1b[97;;97u"
        );
        assert_eq!(
            kitty_event(Key::Char('a'), SHIFT, KeyKind::Press, Some("A"), 8 | 16),
            b"\x1b[97;2;65u"
        );
        // Multiple code points are colon separated.
        assert_eq!(
            kitty_event(Key::Char('a'), NONE, KeyKind::Press, Some("ab"), 8 | 16),
            b"\x1b[97;;97:98u"
        );
        // Release does not carry text.
        assert_eq!(
            kitty_event(
                Key::Char('a'),
                NONE,
                KeyKind::Release,
                Some("a"),
                8 | 16 | 2
            ),
            b"\x1b[97;1:3u"
        );
    }

    #[test]
    fn kitty_flag16_without_flag1_or_8() {
        // Flag 16 needs CSI u to carry the text, so text keys switch form.
        assert_eq!(
            kitty_event(Key::Char('a'), NONE, KeyKind::Press, Some("a"), 16),
            b"\x1b[97;;97u"
        );
        assert_eq!(
            kitty_event(Key::Char('a'), SHIFT, KeyKind::Press, Some("A"), 16),
            b"\x1b[97;2;65u"
        );
        assert_eq!(
            kitty_event(Key::Enter, NONE, KeyKind::Press, None, 16),
            b"\r"
        );
    }

    #[test]
    fn kitty_flag16_uses_char_when_text_is_absent() {
        assert_eq!(
            kitty_event(Key::Char('x'), NONE, KeyKind::Press, None, 8 | 16),
            b"\x1b[120;;120u"
        );
    }

    #[test]
    fn kitty_flag16_kitty_utf8_text() {
        assert_eq!(
            kitty_event(Key::Char('ñ'), NONE, KeyKind::Press, Some("ñ"), 8 | 16),
            b"\x1b[241;;241u"
        );
        assert_eq!(
            kitty_event(Key::Char(' '), NONE, KeyKind::Press, Some("漢字"), 8 | 16),
            b"\x1b[32;;28450:23383u"
        );
    }

    #[test]
    fn kitty_flag16_with_flag1_ctrl() {
        // ctrl+a has no associated text; flag 16 does not add a field.
        assert_eq!(
            kitty_event(Key::Char('a'), CTRL, KeyKind::Press, None, 1 | 16),
            b"\x1b[97;5u"
        );
    }

    #[test]
    fn kitty_all_flags_combined() {
        let flags = 1 | 2 | 8 | 16;
        assert_eq!(
            kitty_event(Key::Char('a'), SHIFT, KeyKind::Press, Some("A"), flags),
            b"\x1b[97;2:1;65u"
        );
        assert_eq!(
            kitty_event(Key::Char('a'), NONE, KeyKind::Repeat, Some("a"), flags),
            b"\x1b[97;1:2;97u"
        );
        assert_eq!(
            kitty_event(Key::Up, NONE, KeyKind::Release, None, flags),
            b"\x1b[1;1:3A"
        );
    }

    #[test]
    fn kitty_empty_kitty_value_is_legacy() {
        // kitty_keyboard == 0 behaves exactly like legacy.
        let modes = kitty(0);
        assert_eq!(key(Key::Char('a'), CTRL, None, &modes), vec![0x01]);
        assert_eq!(key(Key::Escape, NONE, None, &modes), b"\x1b");
        assert_eq!(key(Key::Up, NONE, None, &modes), b"\x1b[A");
    }

    // ---------- mouse ----------

    fn mouse_modes(mode: MouseMode, sgr: bool) -> Modes {
        Modes {
            mouse: mode,
            mouse_sgr: sgr,
            ..Modes::default()
        }
    }

    fn mouse(
        action: MouseAction,
        button: MouseButton,
        col: usize,
        row: usize,
        mods: Mods,
        modes: &Modes,
    ) -> Option<Vec<u8>> {
        encode_mouse(action, button, col, row, mods, modes)
    }

    #[test]
    fn mouse_disabled_returns_none() {
        let modes = mouse_modes(MouseMode::None, true);
        assert_eq!(
            mouse(MouseAction::Press, MouseButton::Left, 1, 1, NONE, &modes),
            None
        );
        let modes = mouse_modes(MouseMode::None, false);
        assert_eq!(
            mouse(MouseAction::Motion, MouseButton::None, 1, 1, NONE, &modes),
            None
        );
    }

    #[test]
    fn sgr_press_and_release() {
        let modes = mouse_modes(MouseMode::Click, true);
        assert_eq!(
            mouse(MouseAction::Press, MouseButton::Left, 10, 5, NONE, &modes),
            Some(b"\x1b[<0;10;5M".to_vec())
        );
        assert_eq!(
            mouse(MouseAction::Release, MouseButton::Left, 10, 5, NONE, &modes),
            Some(b"\x1b[<0;10;5m".to_vec())
        );
    }

    #[test]
    fn sgr_middle_and_right_buttons() {
        let modes = mouse_modes(MouseMode::Click, true);
        assert_eq!(
            mouse(MouseAction::Press, MouseButton::Middle, 2, 3, NONE, &modes),
            Some(b"\x1b[<1;2;3M".to_vec())
        );
        assert_eq!(
            mouse(MouseAction::Release, MouseButton::Right, 2, 3, NONE, &modes),
            Some(b"\x1b[<2;2;3m".to_vec())
        );
    }

    #[test]
    fn sgr_wheel_buttons() {
        let modes = mouse_modes(MouseMode::Click, true);
        assert_eq!(
            mouse(MouseAction::Press, MouseButton::WheelUp, 7, 8, NONE, &modes),
            Some(b"\x1b[<64;7;8M".to_vec())
        );
        assert_eq!(
            mouse(
                MouseAction::Press,
                MouseButton::WheelDown,
                7,
                8,
                NONE,
                &modes
            ),
            Some(b"\x1b[<65;7;8M".to_vec())
        );
        assert_eq!(
            mouse(
                MouseAction::Press,
                MouseButton::WheelLeft,
                7,
                8,
                NONE,
                &modes
            ),
            Some(b"\x1b[<66;7;8M".to_vec())
        );
        assert_eq!(
            mouse(
                MouseAction::Press,
                MouseButton::WheelRight,
                7,
                8,
                NONE,
                &modes
            ),
            Some(b"\x1b[<67;7;8M".to_vec())
        );
    }

    #[test]
    fn sgr_modifiers() {
        let modes = mouse_modes(MouseMode::Click, true);
        assert_eq!(
            mouse(MouseAction::Press, MouseButton::Left, 1, 1, SHIFT, &modes),
            Some(b"\x1b[<4;1;1M".to_vec())
        );
        assert_eq!(
            mouse(MouseAction::Press, MouseButton::Left, 1, 1, ALT, &modes),
            Some(b"\x1b[<8;1;1M".to_vec())
        );
        assert_eq!(
            mouse(MouseAction::Press, MouseButton::Left, 1, 1, CTRL, &modes),
            Some(b"\x1b[<16;1;1M".to_vec())
        );
        assert_eq!(
            mouse(
                MouseAction::Press,
                MouseButton::Left,
                1,
                1,
                CTRL_SHIFT,
                &modes
            ),
            Some(b"\x1b[<20;1;1M".to_vec())
        );
    }

    #[test]
    fn sgr_click_mode_ignores_motion() {
        let modes = mouse_modes(MouseMode::Click, true);
        assert_eq!(
            mouse(MouseAction::Motion, MouseButton::Left, 4, 4, NONE, &modes),
            None
        );
        assert_eq!(
            mouse(MouseAction::Motion, MouseButton::None, 4, 4, NONE, &modes),
            None
        );
    }

    #[test]
    fn sgr_drag_reports_motion_with_button() {
        let modes = mouse_modes(MouseMode::Drag, true);
        assert_eq!(
            mouse(MouseAction::Motion, MouseButton::Left, 4, 4, NONE, &modes),
            Some(b"\x1b[<32;4;4M".to_vec())
        );
        assert_eq!(
            mouse(MouseAction::Motion, MouseButton::Right, 4, 4, SHIFT, &modes),
            Some(b"\x1b[<38;4;4M".to_vec())
        );
        // Drag without a held button has nothing to drag.
        assert_eq!(
            mouse(MouseAction::Motion, MouseButton::None, 4, 4, NONE, &modes),
            None
        );
    }

    #[test]
    fn sgr_move_mode_reports_all_motion() {
        let modes = mouse_modes(MouseMode::Move, true);
        assert_eq!(
            mouse(MouseAction::Motion, MouseButton::Left, 4, 4, NONE, &modes),
            Some(b"\x1b[<32;4;4M".to_vec())
        );
        // No button held: button 3 + 32 = 35.
        assert_eq!(
            mouse(MouseAction::Motion, MouseButton::None, 4, 4, NONE, &modes),
            Some(b"\x1b[<35;4;4M".to_vec())
        );
    }

    #[test]
    fn sgr_release_ignores_modifier_motion_flag() {
        let modes = mouse_modes(MouseMode::Drag, true);
        assert_eq!(
            mouse(MouseAction::Release, MouseButton::Left, 4, 4, NONE, &modes),
            Some(b"\x1b[<0;4;4m".to_vec())
        );
    }

    #[test]
    fn legacy_press_and_release() {
        let modes = mouse_modes(MouseMode::Click, false);
        // 32 + button, 32 + col, 32 + row.
        assert_eq!(
            mouse(MouseAction::Press, MouseButton::Left, 10, 5, NONE, &modes),
            Some(b"\x1b[M\x20\x2a\x25".to_vec())
        );
        // Release always reports button 3 in X10.
        assert_eq!(
            mouse(MouseAction::Release, MouseButton::Left, 10, 5, NONE, &modes),
            Some(b"\x1b[M\x23\x2a\x25".to_vec())
        );
    }

    #[test]
    fn legacy_middle_right_and_wheel() {
        let modes = mouse_modes(MouseMode::Click, false);
        assert_eq!(
            mouse(MouseAction::Press, MouseButton::Middle, 1, 1, NONE, &modes),
            Some(b"\x1b[M\x21\x21\x21".to_vec())
        );
        assert_eq!(
            mouse(MouseAction::Press, MouseButton::Right, 1, 1, NONE, &modes),
            Some(b"\x1b[M\x22\x21\x21".to_vec())
        );
        assert_eq!(
            mouse(MouseAction::Press, MouseButton::WheelUp, 1, 1, NONE, &modes),
            Some(b"\x1b[M\x60\x21\x21".to_vec())
        );
        assert_eq!(
            mouse(
                MouseAction::Press,
                MouseButton::WheelDown,
                1,
                1,
                NONE,
                &modes
            ),
            Some(b"\x1b[M\x61\x21\x21".to_vec())
        );
    }

    #[test]
    fn legacy_drag_adds_motion_bit() {
        let modes = mouse_modes(MouseMode::Drag, false);
        assert_eq!(
            mouse(MouseAction::Motion, MouseButton::Left, 1, 1, NONE, &modes),
            Some(b"\x1b[M\x40\x21\x21".to_vec())
        );
        assert_eq!(
            mouse(
                MouseAction::Motion,
                MouseButton::Left,
                1,
                1,
                NONE,
                &mouse_modes(MouseMode::Click, false)
            ),
            None
        );
    }

    #[test]
    fn legacy_move_without_button() {
        let modes = mouse_modes(MouseMode::Move, false);
        // 3 + 32 + 32 = 0x43.
        assert_eq!(
            mouse(MouseAction::Motion, MouseButton::None, 1, 1, NONE, &modes),
            Some(b"\x1b[M\x43\x21\x21".to_vec())
        );
    }

    #[test]
    fn legacy_clamps_coordinates_to_223() {
        let modes = mouse_modes(MouseMode::Click, false);
        assert_eq!(
            mouse(
                MouseAction::Press,
                MouseButton::Left,
                500,
                300,
                NONE,
                &modes
            ),
            Some(b"\x1b[M\x20\xff\xff".to_vec())
        );
        assert_eq!(
            mouse(
                MouseAction::Press,
                MouseButton::Left,
                223,
                223,
                NONE,
                &modes
            ),
            Some(b"\x1b[M\x20\xff\xff".to_vec())
        );
        // SGR has no clamp.
        let sgr = mouse_modes(MouseMode::Click, true);
        assert_eq!(
            mouse(MouseAction::Press, MouseButton::Left, 500, 300, NONE, &sgr),
            Some(b"\x1b[<0;500;300M".to_vec())
        );
    }

    #[test]
    fn mouse_press_without_button_is_none() {
        let modes = mouse_modes(MouseMode::Move, true);
        assert_eq!(
            mouse(MouseAction::Press, MouseButton::None, 1, 1, NONE, &modes),
            None
        );
        assert_eq!(
            mouse(MouseAction::Release, MouseButton::None, 1, 1, NONE, &modes),
            None
        );
    }

    #[test]
    fn mouse_modifiers_legacy() {
        let modes = mouse_modes(MouseMode::Click, false);
        // ctrl adds 16: button byte = 32 + 0 + 16 = 48 (0x30).
        assert_eq!(
            mouse(MouseAction::Press, MouseButton::Left, 1, 1, CTRL, &modes),
            Some(b"\x1b[M\x30\x21\x21".to_vec())
        );
        assert_eq!(
            mouse(MouseAction::Release, MouseButton::Left, 1, 1, SHIFT, &modes),
            Some(b"\x1b[M\x27\x21\x21".to_vec())
        );
    }
}
