use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Mutex;

use littera_config::{Config, parse_hex_color};

static ENV_LOCK: Mutex<()> = Mutex::new(());

/// Sets or removes an environment variable and restores the previous value on
/// drop, so serialized env tests leave no residue.
struct EnvVar {
    key: &'static str,
    saved: Option<OsString>,
}

impl EnvVar {
    fn set(key: &'static str, value: Option<&str>) -> EnvVar {
        let saved = std::env::var_os(key);
        unsafe {
            match value {
                Some(v) => std::env::set_var(key, v),
                None => std::env::remove_var(key),
            }
        }
        EnvVar { key, saved }
    }
}

impl Drop for EnvVar {
    fn drop(&mut self) {
        unsafe {
            match &self.saved {
                Some(v) => std::env::set_var(self.key, v),
                None => std::env::remove_var(self.key),
            }
        }
    }
}

fn temp_path(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("littera-config-{}-{name}", std::process::id()))
}

const FULL_CONFIG: &str = r##"
scrollback = 50000
shell = "/bin/zsh"
term = "screen-256color"

[font]
family = ["Fira Code", "monospace"]
size = 16.0
line_height = 1.4
ligatures = true

[colors]
foreground = "#010203"
background = "#0a0b0c"
cursor = "#ffffff"
selection = "#112233"
palette = [
  "#000000", "#cd0000", "#00cd00", "#cdcd00",
  "#0000ee", "#cd00cd", "#00cdcd", "#e5e5e5",
  "#7f7f7f", "#ff0000", "#00ff00", "#ffff00",
  "#5c5cff", "#ff00ff", "#00ffff", "#ffffff",
]

[window]
padding_x = 12.0
padding_y = 6.0
title = "Mi Terminal"
opacity = 0.9

[cursor]
style = "bar"
blink = true
"##;

#[test]
fn empty_input_gives_defaults_without_warnings() {
    let (cfg, warnings) = Config::parse("").unwrap();
    assert_eq!(cfg, Config::default());
    assert!(warnings.is_empty());
}

#[test]
fn comment_only_input_gives_defaults_without_warnings() {
    let (cfg, warnings) = Config::parse("# solo un comentario\n").unwrap();
    assert_eq!(cfg, Config::default());
    assert!(warnings.is_empty());
}

#[test]
fn full_config_parses_every_field() {
    let (cfg, warnings) = Config::parse(FULL_CONFIG).unwrap();
    assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");

    assert_eq!(
        cfg.font.family,
        vec!["Fira Code".to_string(), "monospace".to_string()]
    );
    assert_eq!(cfg.font.size, 16.0);
    assert_eq!(cfg.font.line_height, 1.4);
    assert!(cfg.font.ligatures);

    assert_eq!(cfg.theme.foreground, "#010203");
    assert_eq!(cfg.theme.background, "#0a0b0c");
    assert_eq!(cfg.theme.cursor, "#ffffff");
    assert_eq!(cfg.theme.selection, "#112233");
    assert_eq!(cfg.theme.palette.len(), 16);
    assert_eq!(cfg.theme.palette[0], "#000000");
    assert_eq!(cfg.theme.palette[15], "#ffffff");

    assert_eq!(cfg.window.padding_x, 12.0);
    assert_eq!(cfg.window.padding_y, 6.0);
    assert_eq!(cfg.window.title, "Mi Terminal");
    assert_eq!(cfg.window.opacity, 0.9);

    assert_eq!(cfg.cursor.style, "bar");
    assert!(cfg.cursor.blink);

    assert_eq!(cfg.scrollback, 50_000);
    assert_eq!(cfg.shell.as_deref(), Some("/bin/zsh"));
    assert_eq!(cfg.term, "screen-256color");
    assert!(cfg.keybindings.is_empty());
}

#[test]
fn keys_section_loads_two_bindings() {
    let text = r#"
[keys]
new_tab = "Ctrl+Shift+T"
close_tab = "Ctrl+Shift+W"
"#;
    let (cfg, warnings) = Config::parse(text).unwrap();
    assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");
    assert_eq!(cfg.keybindings.len(), 2);
    assert!(
        cfg.keybindings
            .contains(&("new_tab".to_string(), "Ctrl+Shift+T".to_string()))
    );
    assert!(
        cfg.keybindings
            .contains(&("close_tab".to_string(), "Ctrl+Shift+W".to_string()))
    );
}

#[test]
fn unknown_keys_warn_and_do_not_fail() {
    let text = r##"
bogus_root = 1

[font]
famlily = ["x"]
size = 15.0

[colors]
accent = "#ff0000"

[window]
border = 2

[cursor]
speed = 1

[keys]
new_tab = "Ctrl+Shift+T"
"##;
    let (cfg, warnings) = Config::parse(text).unwrap();
    assert_eq!(cfg.font.size, 15.0);
    assert_eq!(cfg.keybindings.len(), 1);
    assert_eq!(warnings.len(), 5, "warnings: {warnings:?}");

    let has = |key: &str, section: &str| {
        warnings
            .iter()
            .any(|w| w.contains(key) && w.contains(section))
    };
    assert!(has("bogus_root", "root"), "warnings: {warnings:?}");
    assert!(has("famlily", "font"), "warnings: {warnings:?}");
    assert!(has("accent", "colors"), "warnings: {warnings:?}");
    assert!(has("border", "window"), "warnings: {warnings:?}");
    assert!(has("speed", "cursor"), "warnings: {warnings:?}");
}

#[test]
fn invalid_color_is_error_naming_the_key() {
    for (text, key) in [
        ("[colors]\nforeground = \"#12345\"\n", "foreground"),
        ("[colors]\nbackground = \"negro\"\n", "background"),
        ("[colors]\ncursor = 42\n", "cursor"),
    ] {
        let err = Config::parse(text).unwrap_err();
        assert!(
            err.message.contains(key),
            "error should name {key}: {}",
            err.message
        );
    }
}

#[test]
fn palette_invalid_color_is_error_naming_the_entry() {
    let text = r##"
[colors]
palette = [
  "#000000", "#cd0000", "#00cd00", "#cdcd00",
  "#zzzzzz", "#cd00cd", "#00cdcd", "#e5e5e5",
  "#7f7f7f", "#ff0000", "#00ff00", "#ffff00",
  "#5c5cff", "#ff00ff", "#00ffff", "#ffffff",
]
"##;
    let err = Config::parse(text).unwrap_err();
    assert!(err.message.contains("palette[4]"), "error: {}", err.message);
}

#[test]
fn out_of_range_values_are_clamped_with_warnings() {
    let text = r#"
scrollback = 2000000

[font]
size = 100.0
line_height = 0.5

[window]
padding_x = -4.0
opacity = 2.0
"#;
    let (cfg, warnings) = Config::parse(text).unwrap();
    assert_eq!(cfg.font.size, 64.0);
    assert_eq!(cfg.font.line_height, 1.0);
    assert_eq!(cfg.window.padding_x, 0.0);
    assert_eq!(cfg.window.opacity, 1.0);
    assert_eq!(cfg.scrollback, 1_000_000);

    for key in [
        "font.size",
        "font.line_height",
        "window.padding_x",
        "window.opacity",
        "scrollback",
    ] {
        assert!(
            warnings.iter().any(|w| w.contains(key)),
            "missing warning for {key}: {warnings:?}"
        );
    }

    let low = Config::parse("[font]\nsize = 1.0\n[window]\nopacity = 0.01\n").unwrap();
    assert_eq!(low.0.font.size, 4.0);
    assert_eq!(low.0.window.opacity, 0.1);
    assert!(low.1.iter().any(|w| w.contains("font.size")));
    assert!(low.1.iter().any(|w| w.contains("window.opacity")));
}

#[test]
fn negative_scrollback_is_clamped_to_zero() {
    let (cfg, warnings) = Config::parse("scrollback = -5\n").unwrap();
    assert_eq!(cfg.scrollback, 0);
    assert!(
        warnings.iter().any(|w| w.contains("scrollback")),
        "{warnings:?}"
    );
}

#[test]
fn broken_toml_is_an_error() {
    for text in ["[font\nsize = 14\n", "font = [\n", "size = = 3\n"] {
        let err = Config::parse(text).unwrap_err();
        assert!(
            err.message.contains("invalid TOML"),
            "unreadable error: {}",
            err.message
        );
        assert!(
            err.message.contains("line"),
            "error lacks position: {}",
            err.message
        );
    }
}

#[test]
fn wrong_type_is_an_error_naming_the_key() {
    let err = Config::parse("[font]\nsize = \"grande\"\n").unwrap_err();
    assert!(err.message.contains("font.size"), "error: {}", err.message);

    let err = Config::parse("[window]\ntitle = 5\n").unwrap_err();
    assert!(
        err.message.contains("window.title"),
        "error: {}",
        err.message
    );

    let err = Config::parse("scrollback = \"mucho\"\n").unwrap_err();
    assert!(err.message.contains("scrollback"), "error: {}", err.message);
}

#[test]
fn integer_values_are_accepted_for_float_fields() {
    let text = r#"
[font]
size = 16
line_height = 2

[window]
padding_x = 5
opacity = 1
"#;
    let (cfg, warnings) = Config::parse(text).unwrap();
    assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");
    assert_eq!(cfg.font.size, 16.0);
    assert_eq!(cfg.font.line_height, 2.0);
    assert_eq!(cfg.window.padding_x, 5.0);
    assert_eq!(cfg.window.opacity, 1.0);
}

#[test]
fn invalid_cursor_style_is_an_error() {
    let err = Config::parse("[cursor]\nstyle = \"beam\"\n").unwrap_err();
    assert!(
        err.message.contains("cursor.style"),
        "error: {}",
        err.message
    );
    assert!(err.message.contains("beam"), "error: {}", err.message);
}

#[test]
fn load_missing_file_returns_defaults_without_warnings() {
    let path = temp_path("missing/config.toml");
    let _ = std::fs::remove_file(&path);
    let (cfg, warnings) = Config::load(&path).unwrap();
    assert_eq!(cfg, Config::default());
    assert!(warnings.is_empty());
}

#[test]
fn load_reads_an_existing_file() {
    let path = temp_path("existing.toml");
    std::fs::write(&path, "[font]\nsize = 18.0\n").unwrap();
    let (cfg, warnings) = Config::load(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(cfg.font.size, 18.0);
    assert!(warnings.is_empty());
}

#[cfg(not(windows))]
#[test]
fn default_path_respects_littera_config_and_xdg() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let littera = EnvVar::set("LITTERA_CONFIG", Some("/tmp/littera-custom.toml"));
    let xdg = EnvVar::set("XDG_CONFIG_HOME", Some("/tmp/littera-xdg"));
    let _home = EnvVar::set("HOME", Some("/tmp/littera-home"));

    assert_eq!(
        Config::default_path(),
        Some(PathBuf::from("/tmp/littera-custom.toml"))
    );

    drop(littera);
    assert_eq!(
        Config::default_path(),
        Some(PathBuf::from("/tmp/littera-xdg/littera/config.toml"))
    );

    drop(xdg);
    // Runners may ship an ambient XDG_CONFIG_HOME; remove it explicitly so the
    // assertion is about the HOME fallback and not about the host environment.
    let _no_xdg = EnvVar::set("XDG_CONFIG_HOME", None);
    assert_eq!(
        Config::default_path(),
        Some(PathBuf::from(
            "/tmp/littera-home/.config/littera/config.toml"
        ))
    );
}

#[cfg(not(windows))]
#[test]
fn default_path_is_none_without_any_env() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _littera = EnvVar::set("LITTERA_CONFIG", None);
    let _xdg = EnvVar::set("XDG_CONFIG_HOME", None);
    let _home = EnvVar::set("HOME", None);
    assert_eq!(Config::default_path(), None);
}

#[test]
fn parse_hex_color_accepts_short_and_long_forms() {
    assert_eq!(parse_hex_color("#ff8800"), Some((255, 136, 0)));
    assert_eq!(parse_hex_color("#FF8800"), Some((255, 136, 0)));
    assert_eq!(parse_hex_color("#f80"), Some((255, 136, 0)));
    assert_eq!(parse_hex_color("#000"), Some((0, 0, 0)));
    assert_eq!(parse_hex_color("#fff"), Some((255, 255, 255)));

    for bad in [
        "ff8800", "#ff88", "#ff88001", "#gggggg", "#", "", "#12345", " #fff", "#ééé",
    ] {
        assert_eq!(parse_hex_color(bad), None, "should reject {bad:?}");
    }
}

#[test]
fn palette_with_sixteen_colors_is_kept() {
    let text = FULL_CONFIG;
    let (cfg, warnings) = Config::parse(text).unwrap();
    assert!(warnings.is_empty());
    assert_eq!(cfg.theme.palette.len(), 16);
    assert_eq!(cfg.theme.palette[1], "#cd0000");
    assert_eq!(cfg.theme.palette[15], "#ffffff");
}

#[test]
fn palette_with_wrong_length_warns_and_is_ignored() {
    let text = r##"
[colors]
palette = ["#000000", "#ff0000", "#00ff00"]
"##;
    let (cfg, warnings) = Config::parse(text).unwrap();
    assert!(cfg.theme.palette.is_empty());
    assert_eq!(warnings.len(), 1, "warnings: {warnings:?}");
    assert!(warnings[0].contains("palette"), "warnings: {warnings:?}");
    assert!(warnings[0].contains("16"), "warnings: {warnings:?}");
}

#[test]
fn example_config_is_valid_and_complete() {
    let text = include_str!("../examples/config.toml");
    let (cfg, warnings) = Config::parse(text).unwrap();
    assert!(warnings.is_empty(), "example config warnings: {warnings:?}");
    assert_eq!(cfg.font.size, 14.0);
    assert_eq!(cfg.font.family.len(), 5);
    assert_eq!(cfg.font.family[0], "Cascadia Mono");
    assert_eq!(cfg.font.family[1], "Cascadia Code");
    assert_eq!(cfg.theme.palette.len(), 16);
    assert_eq!(cfg.window.title, "littera");
    assert_eq!(cfg.window.backdrop, "none");
    assert_eq!(cfg.cursor.style, "block");
    assert_eq!(cfg.scrollback, 10_000);
    assert_eq!(cfg.shell, None);
    assert_eq!(cfg.term, "xterm-256color");
    assert_eq!(cfg.keybindings.len(), 2);
}

#[test]
fn window_backdrop_validates_known_values() {
    for val in ["none", "mica", "acrylic", "tabbed"] {
        let (cfg, warnings) = Config::parse(&format!("[window]\nbackdrop = \"{val}\"\n")).unwrap();
        assert!(warnings.is_empty(), "warnings for {val}: {warnings:?}");
        assert_eq!(cfg.window.backdrop, val);
    }
    let (cfg, warnings) = Config::parse("[window]\nbackdrop = \"glass\"\n").unwrap();
    assert_eq!(warnings.len(), 1);
    assert_eq!(cfg.window.backdrop, "none");
}
