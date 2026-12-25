//! Translation from winit keyboard events into littera-input types, plus the
//! keybinding table (default actions, user overrides and per-mode filters).

use littera_input::{Key, KeyKind, Mods};
use winit::event::KeyEvent;
use winit::keyboard::{Key as WKey, KeyCode, ModifiersState, NamedKey, PhysicalKey};

/// Map a winit key event. `text` is the layout/IME text produced for the key.
/// Returns `None` for the key when the event is a bare modifier, dead key,
/// media key or unidentified key so callers never turn it into Escape.
pub fn translate(
    ev: &KeyEvent,
    mods: ModifiersState,
) -> (Option<Key>, Mods, KeyKind, Option<String>) {
    let kind = match ev.state {
        winit::event::ElementState::Pressed => {
            if ev.repeat {
                KeyKind::Repeat
            } else {
                KeyKind::Press
            }
        }
        winit::event::ElementState::Released => KeyKind::Release,
    };

    let text = ev.text.as_ref().map(|s| s.to_string());
    let key = translate_key(&ev.logical_key, ev.physical_key);

    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut m = Mods {
        shift: mods.shift_key(),
        ctrl: mods.control_key(),
        alt: mods.alt_key(),
        super_key: mods.super_key(),
        altgr: false,
    };
    // On Windows, AltGr arrives as Ctrl+Alt with printable text; treat it as
    // text input rather than a Ctrl+Alt chord. On Linux/macOS, Ctrl+Alt+letter
    // is a genuine chord (e.g. readline / emacs / tmux).
    #[cfg(windows)]
    if m.ctrl && m.alt && text.is_some() {
        m.ctrl = false;
        m.alt = false;
        m.altgr = true;
    }

    (key, m, kind, text)
}

fn translate_key(logical: &WKey, physical: PhysicalKey) -> Option<Key> {
    match logical {
        WKey::Character(s) => s.chars().next().map(Key::Char),
        WKey::Named(named) => Some(match named {
            NamedKey::Enter => Key::Enter,
            NamedKey::Tab => Key::Tab,
            NamedKey::Backspace => Key::Backspace,
            NamedKey::Escape => Key::Escape,
            NamedKey::Delete => Key::Delete,
            NamedKey::Insert => Key::Insert,
            NamedKey::Home => Key::Home,
            NamedKey::End => Key::End,
            NamedKey::PageUp => Key::PageUp,
            NamedKey::PageDown => Key::PageDown,
            NamedKey::ArrowUp => Key::Up,
            NamedKey::ArrowDown => Key::Down,
            NamedKey::ArrowLeft => Key::Left,
            NamedKey::ArrowRight => Key::Right,
            NamedKey::Space => Key::Char(' '),
            NamedKey::F1 => Key::F(1),
            NamedKey::F2 => Key::F(2),
            NamedKey::F3 => Key::F(3),
            NamedKey::F4 => Key::F(4),
            NamedKey::F5 => Key::F(5),
            NamedKey::F6 => Key::F(6),
            NamedKey::F7 => Key::F(7),
            NamedKey::F8 => Key::F(8),
            NamedKey::F9 => Key::F(9),
            NamedKey::F10 => Key::F(10),
            NamedKey::F11 => Key::F(11),
            NamedKey::F12 => Key::F(12),
            _ => return None,
        }),
        // Dead keys and unidentified keys carry no key; text (if any) wins.
        _ => fallback_from_physical(physical),
    }
}

fn fallback_from_physical(pk: PhysicalKey) -> Option<Key> {
    match pk {
        PhysicalKey::Code(code) => Some(match code {
            KeyCode::Enter | KeyCode::NumpadEnter => Key::Enter,
            KeyCode::Tab => Key::Tab,
            KeyCode::Backspace => Key::Backspace,
            KeyCode::Escape => Key::Escape,
            _ => return None,
        }),
        PhysicalKey::Unidentified(_) => None,
    }
}

// ---------------------------------------------------------------------------
// Actions and keybindings.
// ---------------------------------------------------------------------------

/// Every command the app can bind to a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    NewTab,
    CloseTab,
    NextTab,
    PrevTab,
    Copy,
    Paste,
    SearchForward,
    SearchBackward,
    ScrollPageUp,
    ScrollPageDown,
    ScrollHalfPageUp,
    ScrollHalfPageDown,
    ScrollTop,
    ScrollBottom,
    IncreaseFontSize,
    DecreaseFontSize,
    ResetFontSize,
    ToggleViMode,
    Hints,
    Quit,
    ClearHistory,
    ToggleFullscreen,
    PrevPrompt,
    NextPrompt,
    RenameTab,
    MoveTabLeft,
    MoveTabRight,
}

impl Action {
    /// Name used in the `[keys]` config table.
    pub fn from_name(name: &str) -> Option<Action> {
        Some(match name {
            "new_tab" => Action::NewTab,
            "close_tab" => Action::CloseTab,
            "next_tab" => Action::NextTab,
            "prev_tab" => Action::PrevTab,
            "copy" => Action::Copy,
            "paste" => Action::Paste,
            "search_forward" => Action::SearchForward,
            "search_backward" => Action::SearchBackward,
            "scroll_page_up" => Action::ScrollPageUp,
            "scroll_page_down" => Action::ScrollPageDown,
            "scroll_half_page_up" => Action::ScrollHalfPageUp,
            "scroll_half_page_down" => Action::ScrollHalfPageDown,
            "scroll_top" => Action::ScrollTop,
            "scroll_bottom" => Action::ScrollBottom,
            "increase_font_size" => Action::IncreaseFontSize,
            "decrease_font_size" => Action::DecreaseFontSize,
            "reset_font_size" => Action::ResetFontSize,
            "toggle_vi_mode" => Action::ToggleViMode,
            "hints" => Action::Hints,
            "quit" => Action::Quit,
            "clear_history" => Action::ClearHistory,
            "toggle_fullscreen" => Action::ToggleFullscreen,
            "prev_prompt" => Action::PrevPrompt,
            "next_prompt" => Action::NextPrompt,
            "rename_tab" => Action::RenameTab,
            "move_tab_left" => Action::MoveTabLeft,
            "move_tab_right" => Action::MoveTabRight,
            _ => return None,
        })
    }
}

/// Modes a binding can be restricted to (`mode = "Vi"` / `"~Vi"` in `[keys]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindingMode {
    Vi,
    Search,
    Hints,
}

impl BindingMode {
    pub fn from_name(name: &str) -> Option<BindingMode> {
        match name.to_ascii_lowercase().as_str() {
            "vi" => Some(BindingMode::Vi),
            "search" => Some(BindingMode::Search),
            "hints" => Some(BindingMode::Hints),
            _ => None,
        }
    }
}

/// One mode condition. `required = true` means the binding only applies while
/// that mode is active; `false` means it only applies while it is inactive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModeReq {
    pub mode: BindingMode,
    pub required: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Binding {
    pub action: Action,
    pub key: Key,
    pub mods: Mods,
    pub modes: Vec<ModeReq>,
}

impl Binding {
    /// True when the binding's mode filters allow it in `mode` (None = plain
    /// terminal keyboard).
    fn applies_in(&self, mode: Option<BindingMode>) -> bool {
        self.modes
            .iter()
            .all(|req| (mode == Some(req.mode)) == req.required)
    }

    fn matches_key(&self, key: Key) -> bool {
        match (self.key, key) {
            (Key::Char(a), Key::Char(b)) => a.to_lowercase().eq(b.to_lowercase()),
            (a, b) => a == b,
        }
    }

    fn matches_mods(&self, mods: Mods) -> bool {
        self.mods.shift == mods.shift
            && self.mods.ctrl == mods.ctrl
            && self.mods.alt == mods.alt
            && self.mods.super_key == mods.super_key
    }
}

fn mods(ctrl: bool, shift: bool, alt: bool, super_key: bool) -> Mods {
    Mods {
        ctrl,
        shift,
        alt,
        super_key,
        altgr: false,
    }
}

struct B {
    action: Action,
    key: Key,
    mods: Mods,
}

/// Default key table, in the order listed in docs/plan.md.
pub fn default_bindings() -> Vec<Binding> {
    let ctrl_shift = mods(true, true, false, false);
    let ctrl = mods(true, false, false, false);
    let shift = mods(false, true, false, false);
    let none = Mods::NONE;
    let list = [
        B {
            action: Action::NewTab,
            key: Key::Char('t'),
            mods: ctrl_shift,
        },
        B {
            action: Action::CloseTab,
            key: Key::Char('w'),
            mods: ctrl_shift,
        },
        B {
            action: Action::NextTab,
            key: Key::PageDown,
            mods: ctrl,
        },
        B {
            action: Action::PrevTab,
            key: Key::PageUp,
            mods: ctrl,
        },
        B {
            action: Action::Copy,
            key: Key::Char('c'),
            mods: ctrl_shift,
        },
        B {
            action: Action::Paste,
            key: Key::Char('v'),
            mods: ctrl_shift,
        },
        B {
            action: Action::SearchForward,
            key: Key::Char('f'),
            mods: ctrl_shift,
        },
        B {
            action: Action::SearchBackward,
            key: Key::Char('b'),
            mods: ctrl_shift,
        },
        B {
            action: Action::ScrollPageUp,
            key: Key::PageUp,
            mods: shift,
        },
        B {
            action: Action::ScrollPageDown,
            key: Key::PageDown,
            mods: shift,
        },
        B {
            action: Action::ScrollHalfPageUp,
            key: Key::PageUp,
            mods: ctrl_shift,
        },
        B {
            action: Action::ScrollHalfPageDown,
            key: Key::PageDown,
            mods: ctrl_shift,
        },
        B {
            action: Action::ScrollTop,
            key: Key::Home,
            mods: ctrl_shift,
        },
        B {
            action: Action::ScrollBottom,
            key: Key::End,
            mods: ctrl_shift,
        },
        B {
            action: Action::IncreaseFontSize,
            key: Key::Char('='),
            mods: ctrl,
        },
        // Accept Ctrl+`+`, Ctrl+Shift+`+` and Ctrl+Shift+`=` so zoom works on
        // US, Spanish and other layouts alike.
        B {
            action: Action::IncreaseFontSize,
            key: Key::Char('+'),
            mods: ctrl,
        },
        B {
            action: Action::IncreaseFontSize,
            key: Key::Char('+'),
            mods: ctrl_shift,
        },
        B {
            action: Action::IncreaseFontSize,
            key: Key::Char('='),
            mods: ctrl_shift,
        },
        B {
            action: Action::DecreaseFontSize,
            key: Key::Char('-'),
            mods: ctrl,
        },
        B {
            action: Action::ResetFontSize,
            key: Key::Char('0'),
            mods: ctrl,
        },
        B {
            action: Action::ToggleViMode,
            key: Key::Char(' '),
            mods: ctrl_shift,
        },
        B {
            action: Action::Hints,
            key: Key::Char('o'),
            mods: ctrl_shift,
        },
        B {
            action: Action::Quit,
            key: Key::Char('q'),
            mods: ctrl_shift,
        },
        B {
            action: Action::ClearHistory,
            key: Key::Char('k'),
            mods: ctrl_shift,
        },
        B {
            action: Action::ToggleFullscreen,
            key: Key::F(11),
            mods: none,
        },
        B {
            action: Action::PrevPrompt,
            key: Key::Up,
            mods: ctrl_shift,
        },
        B {
            action: Action::NextPrompt,
            key: Key::Down,
            mods: ctrl_shift,
        },
        B {
            action: Action::RenameTab,
            key: Key::F(2),
            mods: none,
        },
        B {
            action: Action::MoveTabLeft,
            key: Key::Left,
            mods: mods(true, true, true, false),
        },
        B {
            action: Action::MoveTabRight,
            key: Key::Right,
            mods: mods(true, true, true, false),
        },
    ];
    #[allow(unused_mut)]
    let mut bindings: Vec<Binding> = list
        .into_iter()
        .map(|b| Binding {
            action: b.action,
            key: b.key,
            mods: b.mods,
            modes: Vec::new(),
        })
        .collect();

    #[cfg(target_os = "macos")]
    {
        let cmd = mods(false, false, false, true);
        let cmd_shift = mods(false, true, false, true);
        let mac = [
            B {
                action: Action::NewTab,
                key: Key::Char('t'),
                mods: cmd,
            },
            B {
                action: Action::CloseTab,
                key: Key::Char('w'),
                mods: cmd,
            },
            B {
                action: Action::Copy,
                key: Key::Char('c'),
                mods: cmd,
            },
            B {
                action: Action::Paste,
                key: Key::Char('v'),
                mods: cmd,
            },
            B {
                action: Action::SearchForward,
                key: Key::Char('f'),
                mods: cmd,
            },
            B {
                action: Action::Quit,
                key: Key::Char('q'),
                mods: cmd,
            },
            B {
                action: Action::ClearHistory,
                key: Key::Char('k'),
                mods: cmd,
            },
            B {
                action: Action::IncreaseFontSize,
                key: Key::Char('='),
                mods: cmd,
            },
            B {
                action: Action::IncreaseFontSize,
                key: Key::Char('+'),
                mods: cmd,
            },
            B {
                action: Action::IncreaseFontSize,
                key: Key::Char('+'),
                mods: cmd_shift,
            },
            B {
                action: Action::DecreaseFontSize,
                key: Key::Char('-'),
                mods: cmd,
            },
            B {
                action: Action::ResetFontSize,
                key: Key::Char('0'),
                mods: cmd,
            },
            B {
                action: Action::PrevTab,
                key: Key::Char('{'),
                mods: cmd_shift,
            },
            B {
                action: Action::NextTab,
                key: Key::Char('}'),
                mods: cmd_shift,
            },
            B {
                action: Action::PrevTab,
                key: Key::Char('['),
                mods: cmd_shift,
            },
            B {
                action: Action::NextTab,
                key: Key::Char(']'),
                mods: cmd_shift,
            },
        ];
        bindings.extend(mac.into_iter().map(|b| Binding {
            action: b.action,
            key: b.key,
            mods: b.mods,
            modes: Vec::new(),
        }));
    }

    bindings
}

fn key_from_token(tok: &str) -> Option<Key> {
    let lower = tok.to_ascii_lowercase();
    let named = match lower.as_str() {
        "enter" | "return" => Some(Key::Enter),
        "tab" => Some(Key::Tab),
        "backspace" => Some(Key::Backspace),
        "escape" | "esc" => Some(Key::Escape),
        "delete" | "del" => Some(Key::Delete),
        "insert" | "ins" => Some(Key::Insert),
        "home" => Some(Key::Home),
        "end" => Some(Key::End),
        "pageup" | "page_up" | "pgup" => Some(Key::PageUp),
        "pagedown" | "page_down" | "pgdn" => Some(Key::PageDown),
        "up" => Some(Key::Up),
        "down" => Some(Key::Down),
        "left" => Some(Key::Left),
        "right" => Some(Key::Right),
        "space" => Some(Key::Char(' ')),
        "plus" => Some(Key::Char('+')),
        "minus" => Some(Key::Char('-')),
        "equals" | "equal" => Some(Key::Char('=')),
        "comma" => Some(Key::Char(',')),
        "period" => Some(Key::Char('.')),
        "slash" => Some(Key::Char('/')),
        "backslash" => Some(Key::Char('\\')),
        "semicolon" => Some(Key::Char(';')),
        "apostrophe" => Some(Key::Char('\'')),
        "grave" => Some(Key::Char('`')),
        "bracketleft" => Some(Key::Char('[')),
        "bracketright" => Some(Key::Char(']')),
        _ => None,
    };
    if named.is_some() {
        return named;
    }
    if let Some(rest) = lower.strip_prefix('f') {
        if let Ok(n) = rest.parse::<u8>() {
            if (1..=24).contains(&n) {
                return Some(Key::F(n));
            }
        }
    }
    let mut chars = tok.chars();
    let c = chars.next()?;
    if chars.next().is_none() {
        Some(Key::Char(c))
    } else {
        None
    }
}

/// Map a chord written with the old alias names (`Equal`, `Plus`, `PgUp`, ...)
/// onto the single syntax understood by `littera_config::parse_binding`.
fn normalize_chord(chord: &str) -> String {
    let (prefix, keys) = match chord.split_once(':') {
        Some((m, k)) => (format!("{m}:"), k.to_string()),
        None => (String::new(), chord.to_string()),
    };
    let mut parts: Vec<String> = Vec::new();
    let mut cur = String::new();
    for ch in keys.chars() {
        if ch == '+' {
            parts.push(std::mem::take(&mut cur));
        } else {
            cur.push(ch);
        }
    }
    parts.push(cur);
    let mapped: Vec<String> = parts
        .iter()
        .map(|p| {
            let tok = p.trim();
            let l = tok.to_ascii_lowercase();
            let alias = match l.as_str() {
                "" => "+",
                "equal" | "equals" => "=",
                "plus" => "+",
                "minus" => "-",
                "comma" => ",",
                "period" => ".",
                "slash" => "/",
                "backslash" => "\\",
                "semicolon" => ";",
                "apostrophe" => "'",
                "grave" => "`",
                "bracketleft" => "[",
                "bracketright" => "]",
                "return" => "Enter",
                "del" => "Delete",
                "ins" => "Insert",
                "pgup" | "page_up" => "PageUp",
                "pgdn" | "page_down" => "PageDown",
                _ => tok,
            };
            alias.to_string()
        })
        .collect();
    format!("{prefix}{}", mapped.join("+"))
}

/// Parse one binding spec such as `"Ctrl+Shift+T"` or `"Vi|~Search:Ctrl+Shift+F"`.
/// Several chords may be given separated by commas; each inherits the same mode
/// filters. Mode and key parsing is delegated to `littera_config::parse_binding`
/// so the app and the config file share one syntax.
pub fn parse_binding(spec: &str) -> Result<Vec<Binding>, String> {
    let mut out = Vec::new();
    for part in spec.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let norm = normalize_chord(part);
        let parsed = littera_config::parse_binding(&norm).map_err(|e| e.message)?;
        let modes: Vec<ModeReq> = parsed
            .modes
            .iter()
            .map(|r| ModeReq {
                mode: match r.mode {
                    littera_config::BindingMode::Vi => BindingMode::Vi,
                    littera_config::BindingMode::Search => BindingMode::Search,
                    littera_config::BindingMode::Hints => BindingMode::Hints,
                },
                required: r.required,
            })
            .collect();
        out.push(Binding {
            action: Action::NewTab,
            key: parsed.key,
            mods: parsed.mods,
            modes,
        });
    }
    if out.is_empty() {
        return Err(format!("empty binding `{spec}`"));
    }
    Ok(out)
}

/// Build the key table from the defaults plus the `[keys]` overrides.
/// Returns the table and human-readable warnings (bad actions or specs).
pub fn build_keymap(overrides: &[(String, String)]) -> (Vec<Binding>, Vec<String>) {
    let mut keymap = default_bindings();
    let mut warnings = Vec::new();
    for (name, spec) in overrides {
        let Some(action) = Action::from_name(name.trim()) else {
            warnings.push(format!("keys.{name}: unknown action"));
            continue;
        };
        // Expand comma-free specs with mode words that may contain commas?
        // parse_binding already handles comma-separated chords.
        match parse_binding(spec) {
            Ok(bindings) => {
                keymap.retain(|b| b.action != action);
                for mut b in bindings {
                    b.action = action;
                    keymap.push(b);
                }
            }
            Err(e) => warnings.push(format!("keys.{name}: {e}")),
        }
    }
    (keymap, warnings)
}

/// Find the action bound to `key` + `mods` in the given mode. Mode-specific
/// bindings win over global ones; later (user) bindings win over defaults.
pub fn lookup(
    keymap: &[Binding],
    key: Key,
    mods: Mods,
    mode: Option<BindingMode>,
) -> Option<Action> {
    let mut fallback = None;
    for b in keymap.iter().rev() {
        if !b.matches_key(key) || !b.matches_mods(mods) || !b.applies_in(mode) {
            continue;
        }
        if b.modes.is_empty() {
            if fallback.is_none() {
                fallback = Some(b.action);
            }
        } else {
            return Some(b.action);
        }
    }
    fallback
}

#[cfg(test)]
mod tests {
    use super::*;

    fn km() -> Vec<Binding> {
        build_keymap(&[]).0
    }

    #[test]
    fn defaults_cover_the_required_table() {
        let k = km();
        let find = |key, m| lookup(&k, key, m, None);
        let cs = mods(true, true, false, false);
        let c = mods(true, false, false, false);
        let s = mods(false, true, false, false);
        assert_eq!(find(Key::Char('T'), cs), Some(Action::NewTab));
        assert_eq!(find(Key::Char('w'), cs), Some(Action::CloseTab));
        assert_eq!(find(Key::PageDown, c), Some(Action::NextTab));
        assert_eq!(find(Key::PageUp, c), Some(Action::PrevTab));
        assert_eq!(find(Key::Char('c'), cs), Some(Action::Copy));
        assert_eq!(find(Key::Char('v'), cs), Some(Action::Paste));
        assert_eq!(find(Key::Char('f'), cs), Some(Action::SearchForward));
        assert_eq!(find(Key::Char('b'), cs), Some(Action::SearchBackward));
        assert_eq!(find(Key::PageUp, s), Some(Action::ScrollPageUp));
        assert_eq!(find(Key::PageDown, s), Some(Action::ScrollPageDown));
        assert_eq!(find(Key::PageUp, cs), Some(Action::ScrollHalfPageUp));
        assert_eq!(find(Key::PageDown, cs), Some(Action::ScrollHalfPageDown));
        assert_eq!(find(Key::Home, cs), Some(Action::ScrollTop));
        assert_eq!(find(Key::End, cs), Some(Action::ScrollBottom));
        assert_eq!(find(Key::Char('='), c), Some(Action::IncreaseFontSize));
        assert_eq!(find(Key::Char('+'), c), Some(Action::IncreaseFontSize));
        assert_eq!(find(Key::Char('+'), cs), Some(Action::IncreaseFontSize));
        assert_eq!(find(Key::Char('='), cs), Some(Action::IncreaseFontSize));
        assert_eq!(find(Key::Char('-'), c), Some(Action::DecreaseFontSize));
        assert_eq!(find(Key::Char('0'), c), Some(Action::ResetFontSize));
        assert_eq!(find(Key::Char(' '), cs), Some(Action::ToggleViMode));
        assert_eq!(find(Key::Char('o'), cs), Some(Action::Hints));
        assert_eq!(find(Key::Char('q'), cs), Some(Action::Quit));
        assert_eq!(find(Key::Char('k'), cs), Some(Action::ClearHistory));
        assert_eq!(find(Key::F(11), Mods::NONE), Some(Action::ToggleFullscreen));
        assert_eq!(find(Key::Up, cs), Some(Action::PrevPrompt));
        assert_eq!(find(Key::Down, cs), Some(Action::NextPrompt));
        assert_eq!(find(Key::F(2), Mods::NONE), Some(Action::RenameTab));
        let csa = mods(true, true, true, false);
        assert_eq!(find(Key::Left, csa), Some(Action::MoveTabLeft));
        assert_eq!(find(Key::Right, csa), Some(Action::MoveTabRight));
    }

    #[test]
    fn new_actions_have_config_names() {
        assert_eq!(Action::from_name("prev_prompt"), Some(Action::PrevPrompt));
        assert_eq!(Action::from_name("next_prompt"), Some(Action::NextPrompt));
        assert_eq!(Action::from_name("rename_tab"), Some(Action::RenameTab));
        assert_eq!(
            Action::from_name("move_tab_left"),
            Some(Action::MoveTabLeft)
        );
        assert_eq!(
            Action::from_name("move_tab_right"),
            Some(Action::MoveTabRight)
        );
    }

    #[test]
    fn unbound_keys_are_none() {
        let k = km();
        assert_eq!(lookup(&k, Key::Char('a'), Mods::NONE, None), None);
        assert_eq!(
            lookup(&k, Key::Char('c'), mods(true, false, false, false), None),
            None
        );
    }

    #[test]
    fn user_override_replaces_the_action() {
        let (k, w) = build_keymap(&[("new_tab".into(), "Ctrl+Alt+N".into())]);
        assert!(w.is_empty());
        let ca = mods(true, false, true, false);
        assert_eq!(lookup(&k, Key::Char('n'), ca, None), Some(Action::NewTab));
        assert_eq!(
            lookup(&k, Key::Char('T'), mods(true, true, false, false), None),
            None
        );
    }

    #[test]
    fn bad_overrides_warn_and_keep_defaults() {
        let (k, w) = build_keymap(&[
            ("nope".into(), "Ctrl+X".into()),
            ("copy".into(), "Ctrl+Meta+NoSuchKey".into()),
        ]);
        assert_eq!(w.len(), 2);
        assert_eq!(
            lookup(&k, Key::Char('c'), mods(true, true, false, false), None),
            Some(Action::Copy)
        );
    }

    #[test]
    fn mode_filters_gate_bindings() {
        let (k, w) = build_keymap(&[("copy".into(), "Vi:y".into())]);
        assert!(w.is_empty());
        assert_eq!(lookup(&k, Key::Char('y'), Mods::NONE, None), None);
        assert_eq!(
            lookup(&k, Key::Char('y'), Mods::NONE, Some(BindingMode::Search)),
            None
        );
        assert_eq!(
            lookup(&k, Key::Char('y'), Mods::NONE, Some(BindingMode::Vi)),
            Some(Action::Copy)
        );

        let (k, _) = build_keymap(&[("paste".into(), "~Vi:Ctrl+V".into())]);
        assert_eq!(
            lookup(&k, Key::Char('v'), mods(true, false, false, false), None),
            Some(Action::Paste)
        );
        assert_eq!(
            lookup(
                &k,
                Key::Char('v'),
                mods(true, false, false, false),
                Some(BindingMode::Vi)
            ),
            None
        );
        // The global default paste is gone too.
        assert_eq!(
            lookup(&k, Key::Char('v'), mods(true, true, false, false), None),
            None
        );
    }

    #[test]
    fn comma_separated_chords_share_modes() {
        let bs = parse_binding("Ctrl+Equal, Ctrl+Shift+Plus").unwrap();
        assert_eq!(bs.len(), 2);
        assert_eq!(bs[0].key, Key::Char('='));
        assert_eq!(bs[1].key, Key::Char('+'));
        assert!(bs[1].mods.ctrl && bs[1].mods.shift);
    }

    #[test]
    fn unmapped_keys_return_none_instead_of_escape() {
        use winit::keyboard::NativeKey;
        let pk_shift = PhysicalKey::Code(KeyCode::ShiftLeft);
        assert_eq!(translate_key(&WKey::Named(NamedKey::Shift), pk_shift), None);
        assert_eq!(
            translate_key(
                &WKey::Named(NamedKey::Control),
                PhysicalKey::Code(KeyCode::ControlLeft)
            ),
            None
        );
        assert_eq!(
            translate_key(
                &WKey::Named(NamedKey::Alt),
                PhysicalKey::Code(KeyCode::AltLeft)
            ),
            None
        );
        assert_eq!(
            translate_key(
                &WKey::Named(NamedKey::AltGraph),
                PhysicalKey::Code(KeyCode::AltRight)
            ),
            None
        );
        assert_eq!(
            translate_key(
                &WKey::Named(NamedKey::CapsLock),
                PhysicalKey::Code(KeyCode::CapsLock)
            ),
            None
        );
        assert_eq!(
            translate_key(
                &WKey::Named(NamedKey::Super),
                PhysicalKey::Code(KeyCode::SuperLeft)
            ),
            None
        );
        assert_eq!(
            translate_key(
                &WKey::Named(NamedKey::AudioVolumeUp),
                PhysicalKey::Code(KeyCode::AudioVolumeUp)
            ),
            None
        );
        assert_eq!(
            translate_key(&WKey::Dead(Some('´')), PhysicalKey::Code(KeyCode::Quote)),
            None
        );
        assert_eq!(
            translate_key(
                &WKey::Unidentified(NativeKey::Unidentified),
                PhysicalKey::Code(KeyCode::KeyA)
            ),
            None
        );
        assert_eq!(
            translate_key(
                &WKey::Character("".into()),
                PhysicalKey::Code(KeyCode::KeyA)
            ),
            None
        );

        // Real Escape and printable chars still map.
        assert_eq!(
            translate_key(
                &WKey::Named(NamedKey::Escape),
                PhysicalKey::Code(KeyCode::Escape)
            ),
            Some(Key::Escape)
        );
        assert_eq!(
            translate_key(
                &WKey::Character("B".into()),
                PhysicalKey::Code(KeyCode::KeyB)
            ),
            Some(Key::Char('B'))
        );
        assert_eq!(
            translate_key(
                &WKey::Character("á".into()),
                PhysicalKey::Code(KeyCode::KeyA)
            ),
            Some(Key::Char('á'))
        );
    }
}
