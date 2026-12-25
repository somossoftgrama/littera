//! Config file (TOML) for littera.
//!
//! Contract for phase 1: unknown keys warn but never fail; a missing file
//! means defaults; colors are `#rrggbb` strings; sizes are logical pixels.
//!
//! Parsing happens in two passes over the same `toml::Value` tree: a
//! validation pass that reports unknown keys, clamps out-of-range numbers and
//! checks colors, followed by a serde deserialization into [`Config`].

use std::path::{Path, PathBuf};

use littera_input::{Key, Mods};
use serde::Deserialize;

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default)]
pub struct FontConfig {
    /// Fallback list. Empty = system monospace.
    pub family: Vec<String>,
    pub size: f32,
    /// Multiplier over the font's natural line box.
    pub line_height: f32,
    pub ligatures: bool,
    /// Extra spacing around each cell, logical pixels.
    pub offset_x: f32,
    pub offset_y: f32,
    /// Nudge the glyph inside its cell, logical pixels.
    pub glyph_offset_x: f32,
    pub glyph_offset_y: f32,
    /// Draw bold text with the bright palette color.
    pub bold_bright: bool,
}

impl Default for FontConfig {
    fn default() -> Self {
        #[cfg(windows)]
        let family = vec!["Cascadia Mono".into(), "Cascadia Code".into()];
        #[cfg(target_os = "macos")]
        let family = vec!["SF Mono".into(), "Menlo".into()];
        #[cfg(not(any(windows, target_os = "macos")))]
        let family = Vec::new();
        FontConfig {
            family,
            size: 14.0,
            line_height: 1.25,
            ligatures: false,
            offset_x: 0.0,
            offset_y: 0.0,
            glyph_offset_x: 0.0,
            glyph_offset_y: 0.0,
            bold_bright: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default)]
pub struct ThemeConfig {
    pub foreground: String,
    pub background: String,
    pub cursor: String,
    pub selection: String,
    /// Optional 16-color overrides, `#rrggbb`.
    pub palette: Vec<String>,
}

impl Default for ThemeConfig {
    fn default() -> Self {
        ThemeConfig {
            foreground: "#d8d8d8".into(),
            background: "#141416".into(),
            cursor: "#d8d8d8".into(),
            selection: "#3a4a6a".into(),
            palette: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default)]
pub struct WindowConfig {
    pub padding_x: f32,
    pub padding_y: f32,
    pub title: String,
    pub opacity: f32,
    /// Windows 11 DWM backdrop: "none" | "mica" | "acrylic" | "tabbed".
    pub backdrop: String,
}

impl Default for WindowConfig {
    fn default() -> Self {
        WindowConfig {
            padding_x: 8.0,
            padding_y: 8.0,
            title: String::new(),
            opacity: 1.0,
            backdrop: "none".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default)]
pub struct CursorConfig {
    /// block | bar | underline
    pub style: String,
    pub blink: bool,
}

impl Default for CursorConfig {
    fn default() -> Self {
        CursorConfig {
            style: "block".into(),
            blink: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default)]
pub struct BellConfig {
    /// Shell command run when the bell rings; None disables it.
    pub command: Option<String>,
    /// Visual bell flash duration in milliseconds; 0 disables the flash.
    pub duration_ms: u64,
    pub color: String,
}

impl Default for BellConfig {
    fn default() -> Self {
        BellConfig {
            command: None,
            duration_ms: 0,
            color: "#ffffff".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default)]
pub struct MouseConfig {
    pub hide_when_typing: bool,
    /// Lines scrolled per wheel notch.
    pub scroll_multiplier: u32,
}

impl Default for MouseConfig {
    fn default() -> Self {
        MouseConfig {
            hide_when_typing: false,
            scroll_multiplier: 3,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default)]
pub struct SelectionConfig {
    /// Copy to the clipboard as soon as a selection is finished.
    pub save_to_clipboard: bool,
    /// Characters that separate semantic words for double click.
    pub semantic_escape_chars: String,
}

impl Default for SelectionConfig {
    fn default() -> Self {
        SelectionConfig {
            save_to_clipboard: false,
            semantic_escape_chars: ",|`\\\"' ()[]{}<>\\t".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default)]
pub struct HintsConfig {
    pub enabled: bool,
    pub alphabet: String,
}

impl Default for HintsConfig {
    fn default() -> Self {
        HintsConfig {
            enabled: true,
            alphabet: "jfkdlsahgurieowpq".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default)]
pub struct Config {
    pub font: FontConfig,
    /// Parsed from the `[colors]` TOML section.
    #[serde(rename = "colors")]
    pub theme: ThemeConfig,
    pub window: WindowConfig,
    pub cursor: CursorConfig,
    pub scrollback: usize,
    /// Shell command; None = platform default ($SHELL, /bin/sh, powershell).
    pub shell: Option<String>,
    pub term: String,
    /// `action = "keys"` pairs, e.g. `new_tab = "Ctrl+Shift+T"`.
    /// Parsed from the `[keys]` TOML table.
    #[serde(rename = "keys", deserialize_with = "deserialize_keys")]
    pub keybindings: Vec<(String, String)>,
    /// Extra config files merged before this one (later wins).
    pub import: Vec<String>,
    /// OSC 52 policy: "only_copy" | "disabled" | "copy_paste".
    pub osc52: String,
    /// Ask before closing a window that still has running children.
    pub confirm_exit: bool,
    /// Resize the window in whole-cell steps.
    pub resize_increments: bool,
    pub bell: BellConfig,
    pub mouse: MouseConfig,
    pub selection: SelectionConfig,
    pub hints: HintsConfig,
    /// Enable vi mode.
    pub vi: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            font: FontConfig::default(),
            theme: ThemeConfig::default(),
            window: WindowConfig::default(),
            cursor: CursorConfig::default(),
            scrollback: 10_000,
            shell: None,
            term: "xterm-256color".into(),
            keybindings: Vec::new(),
            import: Vec::new(),
            osc52: "only_copy".into(),
            confirm_exit: false,
            resize_increments: true,
            bell: BellConfig::default(),
            mouse: MouseConfig::default(),
            selection: SelectionConfig::default(),
            hints: HintsConfig::default(),
            vi: true,
        }
    }
}

#[derive(Debug)]
pub struct ConfigError {
    pub message: String,
}

impl ConfigError {
    fn new(message: impl Into<String>) -> ConfigError {
        ConfigError {
            message: message.into(),
        }
    }
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for ConfigError {}

/// `[keys]` is a TOML table of `action = "keys"`; serde needs a map to build
/// the `(action, keys)` vector.
fn deserialize_keys<'de, D>(deserializer: D) -> Result<Vec<(String, String)>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let map = std::collections::BTreeMap::<String, String>::deserialize(deserializer)?;
    Ok(map.into_iter().collect())
}

const ROOT_KEYS: &[&str] = &[
    "font",
    "colors",
    "window",
    "cursor",
    "scrollback",
    "shell",
    "term",
    "keys",
    "import",
    "osc52",
    "confirm_exit",
    "resize_increments",
    "vi",
    "bell",
    "mouse",
    "selection",
    "hints",
];
const FONT_KEYS: &[&str] = &[
    "family",
    "size",
    "line_height",
    "ligatures",
    "offset_x",
    "offset_y",
    "glyph_offset_x",
    "glyph_offset_y",
    "bold_bright",
];
const COLORS_KEYS: &[&str] = &["foreground", "background", "cursor", "selection", "palette"];
const WINDOW_KEYS: &[&str] = &["padding_x", "padding_y", "title", "opacity", "backdrop"];
const CURSOR_KEYS: &[&str] = &["style", "blink"];
const COLOR_KEYS: &[&str] = &["foreground", "background", "cursor", "selection"];
const BELL_KEYS: &[&str] = &["command", "duration_ms", "color"];
const MOUSE_KEYS: &[&str] = &["hide_when_typing", "scroll_multiplier"];
const SELECTION_KEYS: &[&str] = &["save_to_clipboard", "semantic_escape_chars"];
const HINTS_KEYS: &[&str] = &["enabled", "alphabet"];

/// Maximum nesting depth for `import` chains (the root file is depth 0).
const MAX_IMPORT_DEPTH: usize = 8;

/// Which mode a key binding applies to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindingMode {
    Vi,
    Search,
    Hints,
}

/// One mode condition of a binding: `required` is true for `Vi` and false for
/// the negated form `~Vi`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModeReq {
    pub mode: BindingMode,
    pub required: bool,
}

/// Parsed key binding: a key, its modifiers and optional mode conditions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    pub key: Key,
    pub mods: Mods,
    pub modes: Vec<ModeReq>,
}

/// Warn about every key of `table` that is not in `known`.
fn check_unknown(table: &toml::Table, section: &str, known: &[&str], warnings: &mut Vec<String>) {
    for key in table.keys() {
        if !known.contains(&key.as_str()) {
            warnings.push(format!("unknown key `{key}` in section `{section}`"));
        }
    }
}

/// Borrow a section as a table, or fail if the key exists with another type.
fn section_mut<'a>(
    table: &'a mut toml::Table,
    name: &str,
) -> Result<Option<&'a mut toml::Table>, ConfigError> {
    match table.get_mut(name) {
        None => Ok(None),
        Some(toml::Value::Table(t)) => Ok(Some(t)),
        Some(_) => Err(ConfigError::new(format!("{name}: expected a table"))),
    }
}

/// Check a field's type when present; the error names the full key path.
fn expect_type(
    table: &toml::Table,
    key: &str,
    path: &str,
    kind: &str,
    ok: impl Fn(&toml::Value) -> bool,
) -> Result<(), ConfigError> {
    if let Some(v) = table.get(key) {
        if !ok(v) {
            return Err(ConfigError::new(format!("{path}: expected {kind}")));
        }
    }
    Ok(())
}

/// Clamp a float field to `min..=max`, turning out-of-range values into
/// limits and recording a warning. Non-numbers are an error naming the key.
fn clamp_float(
    table: &mut toml::Table,
    path: &str,
    key: &str,
    min: f32,
    max: f32,
    default: f32,
    warnings: &mut Vec<String>,
) -> Result<(), ConfigError> {
    let Some(v) = table.get(key) else {
        return Ok(());
    };
    let n = match v {
        toml::Value::Integer(i) => *i as f64,
        toml::Value::Float(f) => *f,
        _ => return Err(ConfigError::new(format!("{path}: expected a number"))),
    };
    let nf = n as f32;
    if nf.is_nan() {
        warnings.push(format!(
            "{path}: value is not a number, using default {default}"
        ));
        table.insert(key.to_string(), toml::Value::Float(default as f64));
    } else if nf < min {
        warnings.push(format!(
            "{path}: value {nf} out of range {min}..={max}, clamped to {min}"
        ));
        table.insert(key.to_string(), toml::Value::Float(min as f64));
    } else if nf > max {
        warnings.push(format!(
            "{path}: value {nf} out of range {min}..={max}, clamped to {max}"
        ));
        table.insert(key.to_string(), toml::Value::Float(max as f64));
    }
    Ok(())
}

/// Negative padding is meaningless; clamp it to zero with a warning.
fn clamp_non_negative(
    table: &mut toml::Table,
    path: &str,
    key: &str,
    warnings: &mut Vec<String>,
) -> Result<(), ConfigError> {
    let Some(v) = table.get(key) else {
        return Ok(());
    };
    let n = match v {
        toml::Value::Integer(i) => *i as f64,
        toml::Value::Float(f) => *f,
        _ => return Err(ConfigError::new(format!("{path}: expected a number"))),
    };
    let nf = n as f32;
    if nf.is_nan() {
        warnings.push(format!("{path}: value is not a number, using default 0"));
        table.insert(key.to_string(), toml::Value::Float(0.0));
    } else if nf < 0.0 {
        warnings.push(format!("{path}: value {nf} out of range 0.., clamped to 0"));
        table.insert(key.to_string(), toml::Value::Float(0.0));
    }
    Ok(())
}

/// Clamp an integer field to `min..=max` with a warning. Non-integers are an
/// error naming the key.
fn clamp_int(
    table: &mut toml::Table,
    path: &str,
    key: &str,
    min: i64,
    max: i64,
    warnings: &mut Vec<String>,
) -> Result<(), ConfigError> {
    let Some(v) = table.get(key) else {
        return Ok(());
    };
    let n = match v {
        toml::Value::Integer(i) => *i,
        _ => return Err(ConfigError::new(format!("{path}: expected an integer"))),
    };
    if n < min {
        warnings.push(format!(
            "{path}: value {n} out of range {min}..={max}, clamped to {min}"
        ));
        table.insert(key.to_string(), toml::Value::Integer(min));
    } else if n > max {
        warnings.push(format!(
            "{path}: value {n} out of range {min}..={max}, clamped to {max}"
        ));
        table.insert(key.to_string(), toml::Value::Integer(max));
    }
    Ok(())
}

/// Require a hex color string when the key is present; the error names the key.
fn require_hex(table: &toml::Table, path: &str, key: &str) -> Result<(), ConfigError> {
    if let Some(v) = table.get(key) {
        let Some(s) = v.as_str() else {
            return Err(ConfigError::new(format!("{path}: expected a string")));
        };
        if parse_hex_color(s).is_none() {
            return Err(ConfigError::new(format!(
                "{path}: invalid color `{s}` (expected #rrggbb or #rgb)"
            )));
        }
    }
    Ok(())
}

/// Parse TOML text into the root table.
fn parse_toml(text: &str) -> Result<toml::Table, ConfigError> {
    match toml::from_str::<toml::Value>(text) {
        Ok(toml::Value::Table(t)) => Ok(t),
        Ok(_) => Err(ConfigError::new(
            "invalid TOML: document root is not a table",
        )),
        Err(e) => Err(ConfigError::new(format!("invalid TOML: {e}"))),
    }
}

/// Read and validate the `import` key: an array of path strings.
fn import_specs(table: &toml::Table) -> Result<Vec<String>, ConfigError> {
    match table.get("import") {
        None => Ok(Vec::new()),
        Some(toml::Value::Array(items)) => {
            let mut specs = Vec::with_capacity(items.len());
            for (i, item) in items.iter().enumerate() {
                let Some(s) = item.as_str() else {
                    return Err(ConfigError::new(format!("import[{i}]: expected a string")));
                };
                specs.push(s.to_string());
            }
            Ok(specs)
        }
        Some(_) => Err(ConfigError::new("import: expected an array of strings")),
    }
}

/// Merge `overlay` into `base`: tables merge recursively, any other value
/// replaces the previous one.
fn merge_table(base: &mut toml::Table, overlay: toml::Table) {
    for (key, value) in overlay {
        match (base.get_mut(&key), value) {
            (Some(toml::Value::Table(existing)), toml::Value::Table(new)) => {
                merge_table(existing, new);
            }
            (_, value) => {
                base.insert(key, value);
            }
        }
    }
}

fn home_dir() -> Option<PathBuf> {
    non_empty_env("HOME").or_else(|| non_empty_env("USERPROFILE"))
}

/// Expand a leading `~/` (or `~\`) to the user's home directory.
fn expand_tilde(spec: &str) -> PathBuf {
    if spec == "~" {
        if let Some(home) = home_dir() {
            return home;
        }
    } else if let Some(rest) = spec.strip_prefix("~/").or_else(|| spec.strip_prefix("~\\")) {
        if let Some(home) = home_dir() {
            return home.join(rest);
        }
    }
    PathBuf::from(spec)
}

/// Resolve an import path against the directory of the file that declares it.
fn resolve_import_path(base_dir: &Path, spec: &str) -> PathBuf {
    let expanded = expand_tilde(spec);
    if expanded.is_absolute() {
        expanded
    } else {
        base_dir.join(expanded)
    }
}

/// Parse a file and merge its imports (later ones win, the file itself is
/// applied last). Returns the merged table; the file's own `import` key is
/// kept, imported files' `import` keys are dropped before merging.
fn load_table(
    path: &Path,
    depth: usize,
    stack: &mut Vec<PathBuf>,
    warnings: &mut Vec<String>,
) -> Result<toml::Table, ConfigError> {
    let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if stack.iter().any(|p| p == &canonical) {
        warnings.push(format!(
            "import: cycle detected at `{}`, skipped",
            path.display()
        ));
        return Ok(toml::Table::new());
    }
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            warnings.push(format!(
                "import: file `{}` not found, skipped",
                path.display()
            ));
            return Ok(toml::Table::new());
        }
        Err(e) => return Err(ConfigError::new(format!("{}: {e}", path.display()))),
    };
    let table = if text.trim().is_empty() {
        toml::Table::new()
    } else {
        parse_toml(&text)
            .map_err(|e| ConfigError::new(format!("{}: {}", path.display(), e.message)))?
    };

    let specs = import_specs(&table)?;
    let base_dir = path.parent().unwrap_or_else(|| Path::new("."));
    stack.push(canonical);
    let mut merged = toml::Table::new();
    for spec in specs {
        let target = resolve_import_path(base_dir, &spec);
        if depth >= MAX_IMPORT_DEPTH {
            warnings.push(format!(
                "import: depth limit {MAX_IMPORT_DEPTH} reached, `{}` skipped",
                target.display()
            ));
            continue;
        }
        let mut child = load_table(&target, depth + 1, stack, warnings)?;
        child.remove("import");
        merge_table(&mut merged, child);
    }
    stack.pop();

    // The importing file wins over everything it imported.
    merge_table(&mut merged, table);
    Ok(merged)
}

impl Config {
    /// Parse TOML. Unknown keys are reported in the returned warnings.
    /// `import` entries are kept but not expanded; use [`Config::load`] for that.
    pub fn parse(text: &str) -> Result<(Config, Vec<String>), ConfigError> {
        let mut warnings = Vec::new();
        if text.trim().is_empty() {
            return Ok((Config::default(), warnings));
        }
        let table = parse_toml(text)?;
        let config = Config::from_table(table, &mut warnings)?;
        Ok((config, warnings))
    }

    /// Validate a raw TOML table and deserialize it into a [`Config`].
    fn from_table(
        mut table: toml::Table,
        warnings: &mut Vec<String>,
    ) -> Result<Config, ConfigError> {
        // Report unknown keys before deserializing so they never fail.
        check_unknown(&table, "root", ROOT_KEYS, warnings);

        if let Some(font) = section_mut(&mut table, "font")? {
            check_unknown(font, "font", FONT_KEYS, warnings);
            if let Some(v) = font.get("family") {
                let valid = v
                    .as_array()
                    .map(|a| a.iter().all(|item| item.is_str()))
                    .unwrap_or(false);
                if !valid {
                    return Err(ConfigError::new(
                        "font.family: expected an array of strings",
                    ));
                }
            }
            clamp_float(font, "font.size", "size", 4.0, 64.0, 14.0, warnings)?;
            clamp_float(
                font,
                "font.line_height",
                "line_height",
                1.0,
                3.0,
                1.25,
                warnings,
            )?;
            expect_type(font, "ligatures", "font.ligatures", "a boolean", |v| {
                v.is_bool()
            })?;
            for key in ["offset_x", "offset_y", "glyph_offset_x", "glyph_offset_y"] {
                clamp_float(
                    font,
                    &format!("font.{key}"),
                    key,
                    -50.0,
                    50.0,
                    0.0,
                    warnings,
                )?;
            }
            expect_type(font, "bold_bright", "font.bold_bright", "a boolean", |v| {
                v.is_bool()
            })?;
        }

        if let Some(colors) = section_mut(&mut table, "colors")? {
            check_unknown(colors, "colors", COLORS_KEYS, warnings);
            for key in COLOR_KEYS {
                if let Some(v) = colors.get(*key) {
                    let Some(s) = v.as_str() else {
                        return Err(ConfigError::new(format!("colors.{key}: expected a string")));
                    };
                    if parse_hex_color(s).is_none() {
                        return Err(ConfigError::new(format!(
                            "colors.{key}: invalid color `{s}` (expected #rrggbb or #rgb)"
                        )));
                    }
                }
            }
            if let Some(v) = colors.get("palette") {
                let Some(arr) = v.as_array() else {
                    return Err(ConfigError::new(
                        "colors.palette: expected an array of 16 color strings",
                    ));
                };
                let mut bad = None;
                for (i, item) in arr.iter().enumerate() {
                    let Some(s) = item.as_str() else {
                        bad = Some(format!("colors.palette[{i}]: expected a string"));
                        break;
                    };
                    if parse_hex_color(s).is_none() {
                        bad = Some(format!(
                            "colors.palette[{i}]: invalid color `{s}` (expected #rrggbb or #rgb)"
                        ));
                        break;
                    }
                }
                let len = arr.len();
                if let Some(msg) = bad {
                    return Err(ConfigError::new(msg));
                }
                if len != 16 {
                    warnings.push(format!(
                        "colors.palette: expected exactly 16 colors, found {len}; palette ignored"
                    ));
                    colors.remove("palette");
                }
            }
        }

        if let Some(window) = section_mut(&mut table, "window")? {
            check_unknown(window, "window", WINDOW_KEYS, warnings);
            clamp_non_negative(window, "window.padding_x", "padding_x", warnings)?;
            clamp_non_negative(window, "window.padding_y", "padding_y", warnings)?;
            expect_type(window, "title", "window.title", "a string", |v| v.is_str())?;
            clamp_float(window, "window.opacity", "opacity", 0.1, 1.0, 1.0, warnings)?;
            if let Some(v) = window.get("backdrop") {
                let Some(s) = v.as_str() else {
                    return Err(ConfigError::new("window.backdrop: expected a string"));
                };
                if !matches!(s, "none" | "mica" | "acrylic" | "tabbed") {
                    warnings.push(format!(
                        "window.backdrop: unknown value \"{s}\", using \"none\""
                    ));
                    window.insert("backdrop".into(), toml::Value::String("none".into()));
                }
            }
        }

        if let Some(cursor) = section_mut(&mut table, "cursor")? {
            check_unknown(cursor, "cursor", CURSOR_KEYS, warnings);
            if let Some(v) = cursor.get("style") {
                let Some(s) = v.as_str() else {
                    return Err(ConfigError::new("cursor.style: expected a string"));
                };
                if !matches!(s, "block" | "bar" | "underline") {
                    return Err(ConfigError::new(format!(
                        "cursor.style: invalid value `{s}` (expected block, bar or underline)"
                    )));
                }
            }
            expect_type(cursor, "blink", "cursor.blink", "a boolean", |v| {
                v.is_bool()
            })?;
        }

        if let Some(bell) = section_mut(&mut table, "bell")? {
            check_unknown(bell, "bell", BELL_KEYS, warnings);
            expect_type(bell, "command", "bell.command", "a string", |v| v.is_str())?;
            clamp_int(bell, "bell.duration_ms", "duration_ms", 0, 5000, warnings)?;
            require_hex(bell, "bell.color", "color")?;
        }

        if let Some(mouse) = section_mut(&mut table, "mouse")? {
            check_unknown(mouse, "mouse", MOUSE_KEYS, warnings);
            expect_type(
                mouse,
                "hide_when_typing",
                "mouse.hide_when_typing",
                "a boolean",
                |v| v.is_bool(),
            )?;
            clamp_int(
                mouse,
                "mouse.scroll_multiplier",
                "scroll_multiplier",
                1,
                20,
                warnings,
            )?;
        }

        if let Some(selection) = section_mut(&mut table, "selection")? {
            check_unknown(selection, "selection", SELECTION_KEYS, warnings);
            expect_type(
                selection,
                "save_to_clipboard",
                "selection.save_to_clipboard",
                "a boolean",
                |v| v.is_bool(),
            )?;
            expect_type(
                selection,
                "semantic_escape_chars",
                "selection.semantic_escape_chars",
                "a string",
                |v| v.is_str(),
            )?;
        }

        if let Some(hints) = section_mut(&mut table, "hints")? {
            check_unknown(hints, "hints", HINTS_KEYS, warnings);
            expect_type(hints, "enabled", "hints.enabled", "a boolean", |v| {
                v.is_bool()
            })?;
            if let Some(v) = hints.get("alphabet") {
                let Some(s) = v.as_str() else {
                    return Err(ConfigError::new("hints.alphabet: expected a string"));
                };
                let mut seen = std::collections::BTreeSet::new();
                let mut duplicate = None;
                for ch in s.chars() {
                    if !seen.insert(ch) {
                        duplicate = Some(ch);
                        break;
                    }
                }
                let problem = if s.is_empty() {
                    Some("value is empty".to_string())
                } else {
                    duplicate.map(|ch| format!("duplicate character `{ch}`"))
                };
                if let Some(problem) = problem {
                    let default = HintsConfig::default().alphabet;
                    warnings.push(format!(
                        "hints.alphabet: {problem}, using default `{default}`"
                    ));
                    hints.insert("alphabet".to_string(), toml::Value::String(default));
                }
            }
        }

        if let Some(keys) = section_mut(&mut table, "keys")? {
            for (action, v) in keys.iter() {
                if !v.is_str() {
                    return Err(ConfigError::new(format!(
                        "keys.{action}: expected a string"
                    )));
                }
            }
        }

        clamp_int(
            &mut table,
            "scrollback",
            "scrollback",
            0,
            1_000_000,
            warnings,
        )?;
        expect_type(&table, "shell", "shell", "a string", |v| v.is_str())?;
        expect_type(&table, "term", "term", "a string", |v| v.is_str())?;
        import_specs(&table)?;

        if let Some(v) = table.get("osc52") {
            let Some(s) = v.as_str() else {
                return Err(ConfigError::new("osc52: expected a string"));
            };
            if !matches!(s, "only_copy" | "disabled" | "copy_paste") {
                warnings.push(format!(
                    "osc52: invalid value `{s}` (expected only_copy, disabled or copy_paste), using only_copy"
                ));
                table.insert("osc52".to_string(), toml::Value::String("only_copy".into()));
            }
        }
        expect_type(&table, "confirm_exit", "confirm_exit", "a boolean", |v| {
            v.is_bool()
        })?;
        expect_type(
            &table,
            "resize_increments",
            "resize_increments",
            "a boolean",
            |v| v.is_bool(),
        )?;
        expect_type(&table, "vi", "vi", "a boolean", |v| v.is_bool())?;

        let config: Config = table
            .try_into()
            .map_err(|e: toml::de::Error| ConfigError::new(format!("invalid config: {e}")))?;
        Ok(config)
    }

    /// Load from a file, expanding `import` entries. A missing file yields
    /// defaults with no warning; a missing import is a warning.
    pub fn load(path: &Path) -> Result<(Config, Vec<String>), ConfigError> {
        match std::fs::metadata(path) {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok((Config::default(), Vec::new()));
            }
            Err(e) => return Err(ConfigError::new(format!("{}: {e}", path.display()))),
        }
        let mut warnings = Vec::new();
        let mut stack = Vec::new();
        let table = load_table(path, 0, &mut stack, &mut warnings)?;
        let config = Config::from_table(table, &mut warnings)?;
        Ok((config, warnings))
    }

    /// Platform default path: `$LITTERA_CONFIG`, then `$XDG_CONFIG_HOME/littera/config.toml`,
    /// `~/.config/littera/config.toml`, or `%APPDATA%\littera\config.toml` on Windows.
    pub fn default_path() -> Option<PathBuf> {
        if let Some(path) = non_empty_env("LITTERA_CONFIG") {
            return Some(path);
        }

        #[cfg(windows)]
        {
            let appdata = non_empty_env("APPDATA")?;
            Some(appdata.join("littera").join("config.toml"))
        }

        #[cfg(not(windows))]
        {
            if let Some(xdg) = non_empty_env("XDG_CONFIG_HOME") {
                return Some(xdg.join("littera").join("config.toml"));
            }
            let home = non_empty_env("HOME")?;
            #[cfg(target_os = "macos")]
            {
                let mac_path = home
                    .join("Library")
                    .join("Application Support")
                    .join("littera")
                    .join("config.toml");
                if mac_path.exists() {
                    return Some(mac_path);
                }
            }
            Some(home.join(".config").join("littera").join("config.toml"))
        }
    }
}

fn non_empty_env(name: &str) -> Option<PathBuf> {
    match std::env::var_os(name) {
        Some(v) if !v.is_empty() => Some(PathBuf::from(v)),
        _ => None,
    }
}

/// Parse `#rrggbb` (or `#rgb`, expanded) into (r, g, b).
pub fn parse_hex_color(s: &str) -> Option<(u8, u8, u8)> {
    let hex = s.strip_prefix('#')?;
    if !hex.is_ascii() {
        return None;
    }
    fn nibble(b: u8) -> Option<u8> {
        match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            b'A'..=b'F' => Some(b - b'A' + 10),
            _ => None,
        }
    }
    let bytes = hex.as_bytes();
    match bytes.len() {
        6 => {
            let r = nibble(bytes[0])? * 16 + nibble(bytes[1])?;
            let g = nibble(bytes[2])? * 16 + nibble(bytes[3])?;
            let b = nibble(bytes[4])? * 16 + nibble(bytes[5])?;
            Some((r, g, b))
        }
        3 => {
            let r = nibble(bytes[0])? * 17;
            let g = nibble(bytes[1])? * 17;
            let b = nibble(bytes[2])? * 17;
            Some((r, g, b))
        }
        _ => None,
    }
}

/// Parse a key binding spec such as `Ctrl+Shift+T` or
/// `Vi|~Search:Ctrl+Shift+F`.
///
/// Modifiers: Ctrl/Control, Shift, Alt and Super/Cmd/Command/Win/Meta
/// (reported as `super_key`). Modes before the first `:` are separated by `|`
/// and a leading `~` negates them. Errors quote the original spec.
pub fn parse_binding(spec: &str) -> Result<Binding, ConfigError> {
    let trimmed = spec.trim();
    let fail = |reason: String| ConfigError::new(format!("invalid binding `{spec}`: {reason}"));
    if trimmed.is_empty() {
        return Err(fail("empty binding".into()));
    }

    let (modes_part, key_part) = match trimmed.split_once(':') {
        Some((modes, key)) => (Some(modes), key),
        None => (None, trimmed),
    };

    let mut modes = Vec::new();
    if let Some(modes_part) = modes_part {
        if modes_part.trim().is_empty() {
            return Err(fail("empty mode list".into()));
        }
        for raw in modes_part.split('|') {
            let item = raw.trim();
            if item.is_empty() {
                return Err(fail("empty mode".into()));
            }
            let (required, name) = match item.strip_prefix('~') {
                Some(rest) => (false, rest.trim()),
                None => (true, item),
            };
            let mode = match name.to_ascii_lowercase().as_str() {
                "vi" => BindingMode::Vi,
                "search" => BindingMode::Search,
                "hints" => BindingMode::Hints,
                _ => return Err(fail(format!("unknown mode `{name}`"))),
            };
            modes.push(ModeReq { mode, required });
        }
    }

    let key_part = key_part.trim();
    if key_part.is_empty() {
        return Err(fail("missing key".into()));
    }

    let mut tokens: Vec<&str> = key_part.split('+').collect();
    let key_token: String;
    if tokens.last() == Some(&"") {
        // A trailing separator means the key itself is '+': `Ctrl++` or `+`.
        tokens.pop();
        if tokens.last() == Some(&"") {
            tokens.pop();
            key_token = "+".to_string();
        } else if tokens.is_empty() {
            key_token = "+".to_string();
        } else {
            return Err(fail("missing key".into()));
        }
    } else {
        key_token = tokens.pop().unwrap_or("").trim().to_string();
    }

    let mut mods = Mods::NONE;
    for token in tokens {
        let token = token.trim();
        match token.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => mods.ctrl = true,
            "shift" => mods.shift = true,
            "alt" => mods.alt = true,
            "super" | "cmd" | "command" | "win" | "meta" => mods.super_key = true,
            "" => return Err(fail("empty modifier".into())),
            _ => return Err(fail(format!("unknown modifier `{token}`"))),
        }
    }

    let key = parse_key(&key_token).ok_or_else(|| fail(format!("unknown key `{key_token}`")))?;
    Ok(Binding { key, mods, modes })
}

/// Map one key token to a [`Key`]: a single printable character or a named
/// key. Returns `None` for unknown names.
fn parse_key(token: &str) -> Option<Key> {
    let lower = token.to_ascii_lowercase();
    let named = match lower.as_str() {
        "enter" => Some(Key::Enter),
        "tab" => Some(Key::Tab),
        "backspace" => Some(Key::Backspace),
        "escape" | "esc" => Some(Key::Escape),
        "delete" => Some(Key::Delete),
        "insert" => Some(Key::Insert),
        "home" => Some(Key::Home),
        "end" => Some(Key::End),
        "pageup" => Some(Key::PageUp),
        "pagedown" => Some(Key::PageDown),
        "up" => Some(Key::Up),
        "down" => Some(Key::Down),
        "left" => Some(Key::Left),
        "right" => Some(Key::Right),
        "space" => Some(Key::Char(' ')),
        _ => None,
    };
    if let Some(key) = named {
        return Some(key);
    }
    if let Some(digits) = lower.strip_prefix('f') {
        if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) {
            return digits
                .parse::<u8>()
                .ok()
                .filter(|n| (1..=12).contains(n))
                .map(Key::F);
        }
    }
    let mut chars = token.chars();
    let first = chars.next()?;
    if chars.next().is_none() {
        return Some(Key::Char(first));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_sane() {
        let c = Config::default();
        assert_eq!(c.font.size, 14.0);
        assert_eq!(c.scrollback, 10_000);
        assert_eq!(c.term, "xterm-256color");
    }
}
