use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use littera_config::{BindingMode, Config, ModeReq, parse_binding};
use littera_input::{Key, Mods};

static DIR_COUNTER: AtomicUsize = AtomicUsize::new(0);

fn temp_dir(tag: &str) -> PathBuf {
    let n = DIR_COUNTER.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!(
        "littera-config-phase2-{}-{tag}-{n}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_file(dir: &Path, name: &str, text: &str) -> PathBuf {
    let path = dir.join(name);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(&path, text).unwrap();
    path
}

fn has_warning(warnings: &[String], needle: &str) -> bool {
    warnings.iter().any(|w| w.contains(needle))
}

fn mods(ctrl: bool, shift: bool, alt: bool, super_key: bool) -> Mods {
    Mods {
        shift,
        ctrl,
        alt,
        super_key,
        altgr: false,
    }
}

// Root fields.

#[test]
fn new_root_keys_parse() {
    let text = r#"
osc52 = "copy_paste"
confirm_exit = true
resize_increments = false
vi = false
import = ["a.toml", "b.toml"]
"#;
    let (cfg, warnings) = Config::parse(text).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(cfg.osc52, "copy_paste");
    assert!(cfg.confirm_exit);
    assert!(!cfg.resize_increments);
    assert!(!cfg.vi);
    assert_eq!(cfg.import, vec!["a.toml".to_string(), "b.toml".to_string()]);
}

#[test]
fn new_fields_have_documented_defaults() {
    let (cfg, warnings) = Config::parse("").unwrap();
    assert!(warnings.is_empty());
    assert_eq!(cfg.osc52, "only_copy");
    assert!(!cfg.confirm_exit);
    assert!(cfg.resize_increments);
    assert!(cfg.vi);
    assert!(cfg.import.is_empty());
    assert_eq!(cfg.bell.command, None);
    assert_eq!(cfg.bell.duration_ms, 0);
    assert_eq!(cfg.bell.color, "#ffffff");
    assert!(!cfg.mouse.hide_when_typing);
    assert_eq!(cfg.mouse.scroll_multiplier, 3);
    assert!(!cfg.selection.save_to_clipboard);
    assert_eq!(cfg.selection.semantic_escape_chars, ",|`\\\"' ()[]{}<>\\t");
    assert!(cfg.hints.enabled);
    assert_eq!(cfg.hints.alphabet, "jfkdlsahgurieowpq");
    assert_eq!(cfg.font.offset_x, 0.0);
    assert_eq!(cfg.font.offset_y, 0.0);
    assert_eq!(cfg.font.glyph_offset_x, 0.0);
    assert_eq!(cfg.font.glyph_offset_y, 0.0);
    assert!(!cfg.font.bold_bright);
}

#[test]
fn new_font_fields_parse() {
    let text = r#"
[font]
offset_x = 1.5
offset_y = -2.0
glyph_offset_x = 0.5
glyph_offset_y = -0.5
bold_bright = true
"#;
    let (cfg, warnings) = Config::parse(text).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(cfg.font.offset_x, 1.5);
    assert_eq!(cfg.font.offset_y, -2.0);
    assert_eq!(cfg.font.glyph_offset_x, 0.5);
    assert_eq!(cfg.font.glyph_offset_y, -0.5);
    assert!(cfg.font.bold_bright);
}

// New sections.

#[test]
fn bell_section_parses() {
    let text = r##"
[bell]
command = "notify-send littera campana"
duration_ms = 250
color = "#f80"
"##;
    let (cfg, warnings) = Config::parse(text).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(
        cfg.bell.command.as_deref(),
        Some("notify-send littera campana")
    );
    assert_eq!(cfg.bell.duration_ms, 250);
    assert_eq!(cfg.bell.color, "#f80");
}

#[test]
fn mouse_section_parses() {
    let text = r#"
[mouse]
hide_when_typing = true
scroll_multiplier = 7
"#;
    let (cfg, warnings) = Config::parse(text).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert!(cfg.mouse.hide_when_typing);
    assert_eq!(cfg.mouse.scroll_multiplier, 7);
}

#[test]
fn selection_section_parses() {
    let text = r#"
[selection]
save_to_clipboard = true
semantic_escape_chars = " ,;"
"#;
    let (cfg, warnings) = Config::parse(text).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert!(cfg.selection.save_to_clipboard);
    assert_eq!(cfg.selection.semantic_escape_chars, " ,;");
}

#[test]
fn hints_section_parses() {
    let text = r#"
[hints]
enabled = false
alphabet = "asdfgh"
"#;
    let (cfg, warnings) = Config::parse(text).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert!(!cfg.hints.enabled);
    assert_eq!(cfg.hints.alphabet, "asdfgh");
}

// Validations.

#[test]
fn invalid_osc52_warns_and_falls_back_to_only_copy() {
    let (cfg, warnings) = Config::parse("osc52 = \"always\"\n").unwrap();
    assert_eq!(cfg.osc52, "only_copy");
    assert!(has_warning(&warnings, "osc52"), "{warnings:?}");
    assert!(has_warning(&warnings, "always"), "{warnings:?}");

    for value in ["only_copy", "disabled", "copy_paste"] {
        let (cfg, warnings) = Config::parse(&format!("osc52 = \"{value}\"\n")).unwrap();
        assert_eq!(cfg.osc52, value);
        assert!(warnings.is_empty(), "{value}: {warnings:?}");
    }
}

#[test]
fn scroll_multiplier_is_clamped() {
    let low = Config::parse("[mouse]\nscroll_multiplier = 0\n").unwrap();
    assert_eq!(low.0.mouse.scroll_multiplier, 1);
    assert!(
        has_warning(&low.1, "mouse.scroll_multiplier"),
        "{:?}",
        low.1
    );

    let high = Config::parse("[mouse]\nscroll_multiplier = 99\n").unwrap();
    assert_eq!(high.0.mouse.scroll_multiplier, 20);
    assert!(
        has_warning(&high.1, "mouse.scroll_multiplier"),
        "{:?}",
        high.1
    );

    let ok = Config::parse("[mouse]\nscroll_multiplier = 20\n").unwrap();
    assert_eq!(ok.0.mouse.scroll_multiplier, 20);
    assert!(ok.1.is_empty(), "{:?}", ok.1);
}

#[test]
fn bell_duration_is_clamped() {
    let low = Config::parse("[bell]\nduration_ms = -5\n").unwrap();
    assert_eq!(low.0.bell.duration_ms, 0);
    assert!(has_warning(&low.1, "bell.duration_ms"), "{:?}", low.1);

    let high = Config::parse("[bell]\nduration_ms = 9000\n").unwrap();
    assert_eq!(high.0.bell.duration_ms, 5000);
    assert!(has_warning(&high.1, "bell.duration_ms"), "{:?}", high.1);

    let ok = Config::parse("[bell]\nduration_ms = 5000\n").unwrap();
    assert_eq!(ok.0.bell.duration_ms, 5000);
    assert!(ok.1.is_empty(), "{:?}", ok.1);
}

#[test]
fn invalid_bell_color_is_an_error_naming_the_key() {
    for text in [
        "[bell]\ncolor = \"white\"\n",
        "[bell]\ncolor = \"#12345\"\n",
        "[bell]\ncolor = 7\n",
    ] {
        let err = Config::parse(text).unwrap_err();
        assert!(err.message.contains("bell.color"), "error: {}", err.message);
    }
}

#[test]
fn invalid_hints_alphabet_warns_and_uses_default() {
    let default = Config::default().hints.alphabet;

    let empty = Config::parse("[hints]\nalphabet = \"\"\n").unwrap();
    assert_eq!(empty.0.hints.alphabet, default);
    assert!(has_warning(&empty.1, "hints.alphabet"), "{:?}", empty.1);

    let dup = Config::parse("[hints]\nalphabet = \"abca\"\n").unwrap();
    assert_eq!(dup.0.hints.alphabet, default);
    assert!(has_warning(&dup.1, "hints.alphabet"), "{:?}", dup.1);
    assert!(has_warning(&dup.1, "duplicate"), "{:?}", dup.1);

    let ok = Config::parse("[hints]\nalphabet = \"abc\"\n").unwrap();
    assert_eq!(ok.0.hints.alphabet, "abc");
    assert!(ok.1.is_empty(), "{:?}", ok.1);
}

#[test]
fn font_offsets_are_clamped() {
    let text = r#"
[font]
offset_x = 100.0
offset_y = -100.0
glyph_offset_x = 51
glyph_offset_y = -51
"#;
    let (cfg, warnings) = Config::parse(text).unwrap();
    assert_eq!(cfg.font.offset_x, 50.0);
    assert_eq!(cfg.font.offset_y, -50.0);
    assert_eq!(cfg.font.glyph_offset_x, 50.0);
    assert_eq!(cfg.font.glyph_offset_y, -50.0);
    for key in [
        "font.offset_x",
        "font.offset_y",
        "font.glyph_offset_x",
        "font.glyph_offset_y",
    ] {
        assert!(has_warning(&warnings, key), "missing {key}: {warnings:?}");
    }

    let edges = Config::parse(
        "[font]\noffset_x = -50\noffset_y = 50\nglyph_offset_x = -50\nglyph_offset_y = 50\n",
    )
    .unwrap();
    assert!(edges.1.is_empty(), "{:?}", edges.1);
    assert_eq!(edges.0.font.offset_x, -50.0);
    assert_eq!(edges.0.font.glyph_offset_y, 50.0);
}

#[test]
fn unknown_keys_in_new_sections_warn() {
    let text = r#"
[bell]
volume = 3

[mouse]
speed = 2

[selection]
primary = true

[hints]
font = "mono"
"#;
    let (_, warnings) = Config::parse(text).unwrap();
    assert_eq!(warnings.len(), 4, "{warnings:?}");
    let has = |key: &str, section: &str| {
        warnings
            .iter()
            .any(|w| w.contains(key) && w.contains(section))
    };
    assert!(has("volume", "bell"), "{warnings:?}");
    assert!(has("speed", "mouse"), "{warnings:?}");
    assert!(has("primary", "selection"), "{warnings:?}");
    assert!(has("font", "hints"), "{warnings:?}");
}

#[test]
fn wrong_types_in_new_fields_are_errors_naming_the_key() {
    let cases = [
        ("osc52 = 1\n", "osc52"),
        ("confirm_exit = \"yes\"\n", "confirm_exit"),
        ("resize_increments = 1\n", "resize_increments"),
        ("vi = \"on\"\n", "vi"),
        ("import = \"a.toml\"\n", "import"),
        ("import = [1]\n", "import"),
        ("[font]\nbold_bright = 1\n", "font.bold_bright"),
        ("[font]\noffset_x = \"big\"\n", "font.offset_x"),
        ("[bell]\ncommand = 5\n", "bell.command"),
        ("[bell]\nduration_ms = \"largo\"\n", "bell.duration_ms"),
        (
            "[mouse]\nhide_when_typing = \"no\"\n",
            "mouse.hide_when_typing",
        ),
        (
            "[mouse]\nscroll_multiplier = 2.5\n",
            "mouse.scroll_multiplier",
        ),
        (
            "[selection]\nsave_to_clipboard = 1\n",
            "selection.save_to_clipboard",
        ),
        (
            "[selection]\nsemantic_escape_chars = 1\n",
            "selection.semantic_escape_chars",
        ),
        ("[hints]\nenabled = \"si\"\n", "hints.enabled"),
        ("[hints]\nalphabet = 3\n", "hints.alphabet"),
    ];
    for (text, key) in cases {
        let err = Config::parse(text).unwrap_err();
        assert!(err.message.contains(key), "text {text:?}: {}", err.message);
    }
}

// Key bindings.

#[test]
fn parse_binding_ctrl_shift_t() {
    let b = parse_binding("Ctrl+Shift+T").unwrap();
    assert_eq!(b.key, Key::Char('T'));
    assert_eq!(b.mods, mods(true, true, false, false));
    assert!(b.modes.is_empty());
}

#[test]
fn parse_binding_accepts_modifier_aliases() {
    for name in ["Ctrl", "Control", "ctrl", "CONTROL"] {
        let b = parse_binding(&format!("{name}+X")).unwrap();
        assert_eq!(b.key, Key::Char('X'));
        assert_eq!(b.mods, mods(true, false, false, false), "{name}");
    }
    for name in ["Super", "Cmd", "Command", "Win", "Meta", "super", "cmd"] {
        let b = parse_binding(&format!("{name}+K")).unwrap();
        assert_eq!(b.key, Key::Char('K'));
        assert_eq!(b.mods, mods(false, false, false, true), "{name}");
    }
    let all = parse_binding("Ctrl+Alt+Shift+Super+Z").unwrap();
    assert_eq!(all.key, Key::Char('Z'));
    assert_eq!(all.mods, mods(true, true, true, true));
}

#[test]
fn parse_binding_named_keys() {
    let cases = [
        ("Enter", Key::Enter),
        ("Tab", Key::Tab),
        ("Backspace", Key::Backspace),
        ("Escape", Key::Escape),
        ("Esc", Key::Escape),
        ("Delete", Key::Delete),
        ("Insert", Key::Insert),
        ("Home", Key::Home),
        ("End", Key::End),
        ("PageUp", Key::PageUp),
        ("PageDown", Key::PageDown),
        ("Up", Key::Up),
        ("Down", Key::Down),
        ("Left", Key::Left),
        ("Right", Key::Right),
    ];
    for (spec, key) in cases {
        let b = parse_binding(spec).unwrap();
        assert_eq!(b.key, key, "{spec}");
        assert!(b.mods.is_empty(), "{spec}");
    }
    let lower = parse_binding("shift+enter").unwrap();
    assert_eq!(lower.key, Key::Enter);
    assert_eq!(lower.mods, mods(false, true, false, false));
}

#[test]
fn parse_binding_function_keys() {
    for n in 1..=12u8 {
        let plain = parse_binding(&format!("F{n}")).unwrap();
        assert_eq!(plain.key, Key::F(n));
        assert!(plain.mods.is_empty());

        let lower = parse_binding(&format!("ctrl+f{n}")).unwrap();
        assert_eq!(lower.key, Key::F(n));
        assert!(lower.mods.ctrl);
    }
    let alt = parse_binding("Alt+F5").unwrap();
    assert_eq!(alt.key, Key::F(5));
    assert_eq!(alt.mods, mods(false, false, true, false));

    assert!(parse_binding("F13").is_err());
    assert!(parse_binding("F0").is_err());
}

#[test]
fn parse_binding_printable_characters() {
    assert_eq!(parse_binding("=").unwrap().key, Key::Char('='));
    assert_eq!(parse_binding("1").unwrap().key, Key::Char('1'));
    assert_eq!(parse_binding("a").unwrap().key, Key::Char('a'));
    assert_eq!(parse_binding("Space").unwrap().key, Key::Char(' '));
    assert_eq!(parse_binding("+").unwrap().key, Key::Char('+'));
    assert_eq!(parse_binding("é").unwrap().key, Key::Char('é'));

    let plus = parse_binding("Ctrl++").unwrap();
    assert_eq!(plus.key, Key::Char('+'));
    assert_eq!(plus.mods, mods(true, false, false, false));

    let equals = parse_binding("Ctrl+=").unwrap();
    assert_eq!(equals.key, Key::Char('='));
    assert!(equals.mods.ctrl);
}

#[test]
fn parse_binding_modes_and_negation() {
    let b = parse_binding("Vi|~Search:Ctrl+Shift+F").unwrap();
    assert_eq!(b.key, Key::Char('F'));
    assert_eq!(b.mods, mods(true, true, false, false));
    assert_eq!(
        b.modes,
        vec![
            ModeReq {
                mode: BindingMode::Vi,
                required: true
            },
            ModeReq {
                mode: BindingMode::Search,
                required: false
            },
        ]
    );

    let hints = parse_binding("Hints:Enter").unwrap();
    assert_eq!(hints.key, Key::Enter);
    assert_eq!(
        hints.modes,
        vec![ModeReq {
            mode: BindingMode::Hints,
            required: true
        }]
    );

    let negated = parse_binding("~Hints:Ctrl+1").unwrap();
    assert_eq!(negated.key, Key::Char('1'));
    assert_eq!(
        negated.modes,
        vec![ModeReq {
            mode: BindingMode::Hints,
            required: false
        }]
    );

    let two = parse_binding("search|vi:Esc").unwrap();
    assert_eq!(two.key, Key::Escape);
    assert_eq!(two.modes.len(), 2);
    assert_eq!(two.modes[0].mode, BindingMode::Search);
    assert_eq!(two.modes[1].mode, BindingMode::Vi);
}

#[test]
fn parse_binding_rejects_bad_specs_and_quotes_the_original() {
    let cases = [
        ("", "empty"),
        ("   ", "empty"),
        ("Ctrl+Banana", "unknown key"),
        ("Hyper+T", "unknown modifier"),
        ("F13", "unknown key"),
        ("Vi|Nope:Ctrl+F", "unknown mode"),
        (":Ctrl+F", "empty mode list"),
        ("Vi:", "missing key"),
        ("Ctrl+", "missing key"),
        ("Ctrl+Shift", "unknown key"),
        ("a+b", "unknown modifier"),
    ];
    for (spec, needle) in cases {
        let err = parse_binding(spec).unwrap_err();
        assert!(
            err.message.contains(&format!("`{spec}`")),
            "error should quote the original spec {spec:?}: {}",
            err.message
        );
        assert!(err.message.contains(needle), "{spec:?}: {}", err.message);
    }
}

#[test]
fn bindings_from_keys_section_are_valid_specs() {
    let text = r#"
[keys]
new_tab = "Ctrl+Shift+T"
search = "Vi|~Hints:Ctrl+Shift+F"
copy = "Ctrl+Shift+C"
"#;
    let (cfg, warnings) = Config::parse(text).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(cfg.keybindings.len(), 3);
    for (_, spec) in &cfg.keybindings {
        let binding = parse_binding(spec).unwrap_or_else(|e| panic!("{spec}: {e}"));
        assert!(!binding.mods.is_empty());
    }
}

// Imports.

#[test]
fn load_imports_in_order_and_merges_sections() {
    let dir = temp_dir("order");
    write_file(
        &dir,
        "main.toml",
        "import = [\"first.toml\", \"second.toml\"]\nterm = \"xterm-main\"\n",
    );
    write_file(
        &dir,
        "first.toml",
        "[font]\nsize = 12.0\n\n[window]\ntitle = \"first\"\n",
    );
    write_file(&dir, "second.toml", "[font]\nsize = 18.0\n");

    let (cfg, warnings) = Config::load(&dir.join("main.toml")).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(cfg.font.size, 18.0);
    assert_eq!(cfg.window.title, "first");
    assert_eq!(cfg.term, "xterm-main");
    assert_eq!(
        cfg.import,
        vec!["first.toml".to_string(), "second.toml".to_string()]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn importing_file_overrides_imported_values() {
    let dir = temp_dir("override");
    write_file(
        &dir,
        "base.toml",
        "[font]\nsize = 12.0\n\n[window]\ntitle = \"base\"\n",
    );
    write_file(
        &dir,
        "main.toml",
        "import = [\"base.toml\"]\n\n[font]\nsize = 22.0\n",
    );

    let (cfg, warnings) = Config::load(&dir.join("main.toml")).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(cfg.font.size, 22.0);
    assert_eq!(cfg.window.title, "base");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn nested_imports_resolve_relative_to_their_own_file() {
    let dir = temp_dir("nested");
    write_file(&dir, "main.toml", "import = [\"sub/a.toml\"]\n");
    write_file(
        &dir,
        "sub/a.toml",
        "import = [\"b.toml\"]\n\n[bell]\nduration_ms = 100\n",
    );
    write_file(
        &dir,
        "sub/b.toml",
        "[font]\nsize = 20.0\n\n[bell]\ncolor = \"#112233\"\n",
    );

    let (cfg, warnings) = Config::load(&dir.join("main.toml")).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(cfg.font.size, 20.0);
    assert_eq!(cfg.bell.color, "#112233");
    assert_eq!(cfg.bell.duration_ms, 100);
    // Only the root file's import list is kept.
    assert_eq!(cfg.import, vec!["sub/a.toml".to_string()]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn missing_import_warns_and_is_ignored() {
    let dir = temp_dir("missing");
    write_file(
        &dir,
        "main.toml",
        "import = [\"no-existe.toml\"]\n\n[font]\nsize = 16.0\n",
    );

    let (cfg, warnings) = Config::load(&dir.join("main.toml")).unwrap();
    assert_eq!(cfg.font.size, 16.0);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("import"), "{warnings:?}");
    assert!(warnings[0].contains("no-existe.toml"), "{warnings:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn import_cycles_warn_and_do_not_recurse_forever() {
    let dir = temp_dir("cycle");
    write_file(
        &dir,
        "a.toml",
        "import = [\"b.toml\"]\n\n[font]\nsize = 15.0\n",
    );
    write_file(
        &dir,
        "b.toml",
        "import = [\"a.toml\"]\n\n[window]\ntitle = \"b\"\n",
    );

    let (cfg, warnings) = Config::load(&dir.join("a.toml")).unwrap();
    assert_eq!(cfg.font.size, 15.0);
    assert_eq!(cfg.window.title, "b");
    assert!(has_warning(&warnings, "cycle"), "{warnings:?}");
    assert!(has_warning(&warnings, "a.toml"), "{warnings:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn import_depth_limit_is_eight() {
    // Allowed: root -> f1 -> ... -> f8 (depth 8) applies.
    let dir = temp_dir("depth-ok");
    write_file(&dir, "f0.toml", "import = [\"f1.toml\"]\n");
    for i in 1..8 {
        write_file(
            &dir,
            &format!("f{i}.toml"),
            &format!("import = [\"f{}.toml\"]\n", i + 1),
        );
    }
    write_file(&dir, "f8.toml", "[font]\nsize = 20.0\n");
    let (cfg, warnings) = Config::load(&dir.join("f0.toml")).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(cfg.font.size, 20.0);
    let _ = std::fs::remove_dir_all(&dir);

    // Rejected: root -> f1 -> ... -> f8 -> f9 (depth 9) is skipped.
    let dir = temp_dir("depth-limit");
    write_file(&dir, "f0.toml", "import = [\"f1.toml\"]\n");
    for i in 1..9 {
        write_file(
            &dir,
            &format!("f{i}.toml"),
            &format!("import = [\"f{}.toml\"]\n", i + 1),
        );
    }
    write_file(&dir, "f9.toml", "[font]\nsize = 20.0\n");
    let (cfg, warnings) = Config::load(&dir.join("f0.toml")).unwrap();
    assert_eq!(cfg.font.size, 14.0);
    assert!(has_warning(&warnings, "depth"), "{warnings:?}");
    assert!(has_warning(&warnings, "f9.toml"), "{warnings:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn parse_keeps_imports_unexpanded() {
    let text = "import = [\"no-existe.toml\"]\n\n[font]\nsize = 15.0\n";
    let (cfg, warnings) = Config::parse(text).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(cfg.import, vec!["no-existe.toml".to_string()]);
    assert_eq!(cfg.font.size, 15.0);
}

#[cfg(not(windows))]
#[test]
fn import_expands_tilde_to_home() {
    let dir = temp_dir("tilde");
    let home = dir.join("home");
    std::fs::create_dir_all(&home).unwrap();
    write_file(&home, "extra.toml", "[font]\nsize = 19.0\n");
    write_file(&dir, "main.toml", "import = [\"~/extra.toml\"]\n");

    let saved = std::env::var_os("HOME");
    unsafe { std::env::set_var("HOME", &home) };
    let result = Config::load(&dir.join("main.toml"));
    unsafe {
        match saved {
            Some(value) => std::env::set_var("HOME", value),
            None => std::env::remove_var("HOME"),
        }
    }

    let (cfg, warnings) = result.unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(cfg.font.size, 19.0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn example_config_covers_new_fields_and_sections() {
    let text = include_str!("../examples/config.toml");
    let (cfg, warnings) = Config::parse(text).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(cfg.osc52, "only_copy");
    assert!(!cfg.confirm_exit);
    assert!(cfg.resize_increments);
    assert!(cfg.vi);
    assert!(cfg.import.is_empty());
    assert_eq!(cfg.font.offset_x, 0.0);
    assert_eq!(cfg.font.offset_y, 0.0);
    assert_eq!(cfg.font.glyph_offset_x, 0.0);
    assert_eq!(cfg.font.glyph_offset_y, 0.0);
    assert!(!cfg.font.bold_bright);
    assert_eq!(cfg.bell.command, None);
    assert_eq!(cfg.bell.duration_ms, 0);
    assert_eq!(cfg.bell.color, "#ffffff");
    assert!(!cfg.mouse.hide_when_typing);
    assert_eq!(cfg.mouse.scroll_multiplier, 3);
    assert!(!cfg.selection.save_to_clipboard);
    assert_eq!(
        cfg.selection.semantic_escape_chars,
        Config::default().selection.semantic_escape_chars
    );
    assert!(cfg.hints.enabled);
    assert_eq!(cfg.hints.alphabet, Config::default().hints.alphabet);
}
