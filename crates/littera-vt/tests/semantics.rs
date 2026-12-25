//! Grid and terminal semantics tests, driven by raw escape sequences.

use littera_vt::attrs::{BOLD, ITALIC, REVERSE, STRIKE};
use littera_vt::{Attrs, Color, CursorShape, Terminal, Underline};

fn term(rows: usize, cols: usize) -> Terminal {
    Terminal::with_history(rows, cols, 100)
}

fn feed(t: &mut Terminal, s: &str) {
    t.feed(s.as_bytes());
}

fn lines(t: &Terminal) -> Vec<String> {
    t.screen_lines()
}

// ------------------------------------------------------------------ basics

#[test]
fn prints_text_and_tracks_cursor() {
    let mut t = term(3, 10);
    feed(&mut t, "hola\r\nmundo");
    assert_eq!(lines(&t), vec!["hola", "mundo", ""]);
    assert_eq!((t.cursor.row, t.cursor.col), (1, 5));
}

#[test]
fn pending_wrap_then_wrap() {
    let mut t = term(2, 5);
    feed(&mut t, "abcde");
    assert_eq!(lines(&t), vec!["abcde", ""]);
    assert!(t.cursor.pending_wrap);
    assert_eq!(t.cursor.col, 4);

    feed(&mut t, "f");
    assert_eq!(lines(&t), vec!["abcde", "f"]);
    assert_eq!(t.cursor.row, 1);
    assert!(!t.cursor.pending_wrap);
    // The row that auto-wrapped is flagged for reflow/copy.
    assert!(t.grid_row(0).unwrap().wrapped);
}

#[test]
fn cr_overwrites_last_column_when_pending() {
    let mut t = term(2, 5);
    feed(&mut t, "abcde\rX");
    assert_eq!(lines(&t), vec!["Xbcde", ""]);
}

#[test]
fn wide_chars_take_two_cells() {
    let mut t = term(2, 6);
    feed(&mut t, "a中b");
    assert_eq!(lines(&t), vec!["a中b", ""]);
    assert_eq!(t.cell(0, 0).ch, 'a');
    assert_eq!(t.cell(0, 1).ch, '中');
    assert!(t.cell(0, 2).is_continuation());
    assert_eq!(t.cell(0, 3).ch, 'b');
    assert_eq!(t.cursor.col, 4);
}

#[test]
fn wide_char_wraps_when_only_one_cell_left() {
    let mut t = term(2, 3);
    feed(&mut t, "ab中");
    assert_eq!(lines(&t), vec!["ab", "中"]);
    assert_eq!(t.cell(0, 2).ch, ' ');
    assert_eq!(t.cell(1, 0).ch, '中');
}

#[test]
fn wide_char_overwrites_previous_wide() {
    let mut t = term(1, 6);
    feed(&mut t, "中文");
    feed(&mut t, "\x1b[1;2Hx");
    // Writing into the right half of 中 must clear its left half.
    assert_eq!(t.cell(0, 0).ch, ' ');
    assert_eq!(t.cell(0, 1).ch, 'x');
    assert_eq!(t.cell(0, 2).ch, '文');
    assert_eq!(lines(&t), vec![" x文"]);
}

#[test]
fn combining_marks_join_the_previous_cell() {
    let mut t = term(1, 10);
    feed(&mut t, "e\u{301}x");
    let cell = t.cell(0, 0);
    assert_eq!(t.cluster_str(cell.cluster), Some("e\u{301}"));
    assert_eq!(t.cell(0, 1).ch, 'x');
    assert_eq!(lines(&t), vec!["e\u{301}x"]);
}

// ------------------------------------------------------------------ cursor

#[test]
fn cup_and_cursor_motions() {
    let mut t = term(5, 10);
    feed(&mut t, "\x1b[3;4H");
    assert_eq!((t.cursor.row, t.cursor.col), (2, 3));
    feed(&mut t, "\x1b[2A");
    assert_eq!(t.cursor.row, 0);
    feed(&mut t, "\x1b[2B\x1b[3C");
    assert_eq!((t.cursor.row, t.cursor.col), (2, 6));
    feed(&mut t, "\x1b[100D\x1b[100A");
    assert_eq!((t.cursor.row, t.cursor.col), (0, 0));
}

#[test]
fn crlf_and_nel() {
    let mut t = term(4, 8);
    feed(&mut t, "abc\x1b[Edef");
    assert_eq!(lines(&t), vec!["abc", "def", "", ""]);
    assert_eq!((t.cursor.row, t.cursor.col), (1, 3));
}

#[test]
fn tabs_default_every_eight() {
    let mut t = term(1, 30);
    feed(&mut t, "a\tb");
    assert_eq!(lines(&t), vec!["a       b"]);
    feed(&mut t, "\x1b[Z");
    assert_eq!(t.cursor.col, 8);
    feed(&mut t, "\x1b[3g"); // clear all stops
    feed(&mut t, "\x1b[1;1H\x1b[2I");
    assert_eq!(t.cursor.col, 29);
}

#[test]
fn origin_mode_bounds_cursor_to_region() {
    let mut t = term(6, 10);
    feed(&mut t, "\x1b[2;4r\x1b[?6h");
    assert_eq!(t.cursor.row, 1);
    feed(&mut t, "\x1b[1;1H");
    assert_eq!(t.cursor.row, 1);
    feed(&mut t, "\x1b[99;1H");
    assert_eq!(t.cursor.row, 3);
    feed(&mut t, "\x1b[?6l\x1b[1;1H");
    assert_eq!(t.cursor.row, 0);
}

// ------------------------------------------------------------------ erase

#[test]
fn erase_display_modes() {
    let mut t = term(3, 6);
    feed(&mut t, "aaaaaa\r\nbbbbbb\r\ncccccc");
    feed(&mut t, "\x1b[2;3H\x1b[0J"); // cursor down, to end
    assert_eq!(lines(&t), vec!["aaaaaa", "bb", ""]);

    feed(&mut t, "\x1b[2J");
    assert_eq!(lines(&t), vec!["", "", ""]);

    feed(&mut t, "111111\r\n222222\r\n333333\x1b[2;4H\x1b[1J");
    assert_eq!(lines(&t), vec!["", "    22", "333333"]);

    feed(&mut t, "\x1b[H\x1b[2K");
    assert_eq!(lines(&t), vec!["", "    22", "333333"]);
}

#[test]
fn erase_line_modes() {
    let mut t = term(2, 6);
    feed(&mut t, "abcdef\x1b[1;3H\x1b[0K");
    assert_eq!(lines(&t), vec!["ab", ""]);
    feed(&mut t, "\x1b[1;4H\x1b[1K");
    assert_eq!(lines(&t), vec!["", ""]);
}

#[test]
fn erased_cells_take_pen_background() {
    let mut t = term(2, 6);
    feed(&mut t, "\x1b[44m\x1b[2Jx");
    let erased = t.cell(1, 0);
    assert_eq!(erased.ch, ' ');
    assert_eq!(erased.attrs.bg, Color::indexed(4));
}

#[test]
fn insert_and_delete_chars() {
    let mut t = term(1, 8);
    feed(&mut t, "abcdef\x1b[1;2H\x1b[2@");
    assert_eq!(lines(&t), vec!["a  bcdef"]);
    feed(&mut t, "\x1b[1;2H\x1b[3P");
    assert_eq!(lines(&t), vec!["acdef"]);
    feed(&mut t, "\x1b[1;1H\x1b[2X");
    assert_eq!(lines(&t), vec!["  def"]);
}

// ------------------------------------------------------------------ scroll

#[test]
fn linefeed_scrolls_and_pushes_history() {
    let mut t = term(3, 5);
    feed(&mut t, "a\r\nb\r\nc\r\nd\r\ne");
    assert_eq!(lines(&t), vec!["c", "d", "e"]);
    assert_eq!(t.history_lines(), vec!["a", "b"]);
}

#[test]
fn scroll_region_leaves_outside_rows_alone() {
    let mut t = term(5, 5);
    feed(&mut t, "top\r\n1\r\n2\r\n3\r\nbot");
    feed(&mut t, "\x1b[2;4r\x1b[2;1H"); // region rows 2..4, cursor at row 2
    feed(&mut t, "\x1b[2S"); // scroll up 2 inside region
    let l = lines(&t);
    assert_eq!(l[0], "top");
    assert_eq!(l[4], "bot");
    assert_eq!(l[3], "");
    assert!(t.history_lines().is_empty());
}

#[test]
fn scroll_down_region() {
    let mut t = term(4, 5);
    feed(&mut t, "\x1b[2;3r\x1b[2;1H1\x1b[3;1H2\x1b[2;1H\x1b[T");
    let l = lines(&t);
    assert_eq!(l[1], "");
    assert_eq!(l[2], "1");
    assert_eq!(l[3], "");
}

#[test]
fn insert_and_delete_lines_stay_in_region() {
    let mut t = term(4, 6);
    feed(&mut t, "a\r\nb\r\nc\r\nd");
    feed(&mut t, "\x1b[2;3r\x1b[2;1H\x1b[L");
    let l = lines(&t);
    assert_eq!(l, vec!["a", "", "b", "d"]);
    feed(&mut t, "\x1b[2;1H\x1b[M");
    assert_eq!(lines(&t), vec!["a", "b", "", "d"]);
}

#[test]
fn reverse_index_scrolls_down_at_top() {
    let mut t = term(3, 5);
    feed(&mut t, "a\r\nb\r\nc\x1b[1;1H\x1bM");
    assert_eq!(lines(&t), vec!["", "a", "b"]);
    assert!(t.history_lines().is_empty());
}

#[test]
fn history_is_capped() {
    let mut t = Terminal::with_history(2, 5, 3);
    feed(&mut t, "1\r\n2\r\n3\r\n4\r\n5\r\n6\r\n7");
    assert_eq!(t.history_lines(), vec!["3", "4", "5"]);
}

#[test]
fn ed3_clears_scrollback() {
    let mut t = term(2, 5);
    feed(&mut t, "1\r\n2\r\n3\r\n4\x1b[3J");
    assert!(t.history_lines().is_empty());
    assert_eq!(lines(&t), vec!["3", "4"]);
}

// ------------------------------------------------------------------ modes

#[test]
fn alt_screen_roundtrip() {
    let mut t = term(2, 6);
    feed(&mut t, "main");
    feed(&mut t, "\x1b[?1049h");
    assert!(t.is_alt());
    feed(&mut t, "\x1b[Halt");
    assert_eq!(lines(&t), vec!["alt", ""]);

    feed(&mut t, "\x1b[?1049l");
    assert!(!t.is_alt());
    assert_eq!(lines(&t), vec!["main", ""]);
    assert_eq!((t.cursor.row, t.cursor.col), (0, 4));
}

#[test]
fn alt_screen_does_not_touch_history() {
    let mut t = term(2, 5);
    feed(&mut t, "\x1b[?1049h1\r\n2\r\n3\r\n4");
    assert!(t.history_lines().is_empty());
    feed(&mut t, "\x1b[?1049l");
}

#[test]
fn insert_mode_shifts_text() {
    let mut t = term(1, 8);
    feed(&mut t, "abcd\x1b[1;1H\x1b[4hX");
    assert_eq!(lines(&t), vec!["Xabcd"]);
    feed(&mut t, "\x1b[4lY");
    // Cursor is at col 1 after the insert: overwrite, not insert.
    assert_eq!(lines(&t), vec!["XYbcd"]);
}

#[test]
fn autowrap_off_overwrites_last_column() {
    let mut t = term(2, 5);
    feed(&mut t, "\x1b[?7labcdefgh");
    assert_eq!(lines(&t), vec!["abcdh", ""]);
    // No pending wrap is left behind; re-enabling autowrap does not teleport.
    feed(&mut t, "\x1b[?7h");
    feed(&mut t, "Z");
    assert_eq!(lines(&t), vec!["abcdZ", ""]);
}

#[test]
fn decaln_fills_screen() {
    let mut t = term(2, 3);
    feed(&mut t, "abc\x1b#8");
    assert_eq!(lines(&t), vec!["EEE", "EEE"]);
}

// ------------------------------------------------------------------ sgr

#[test]
fn sgr_attributes_and_colors() {
    let mut t = term(1, 20);
    feed(&mut t, "\x1b[1;3;4;31;44;9mx");
    let a = t.cell(0, 0).attrs;
    assert!(a.has(BOLD) && a.has(ITALIC) && a.has(STRIKE));
    assert_eq!(a.underline, Underline::Single);
    assert_eq!(a.fg, Color::indexed(1));
    assert_eq!(a.bg, Color::indexed(4));
    assert!(!a.has(REVERSE));
}

#[test]
fn sgr_256_and_truecolor_and_reset() {
    let mut t = term(1, 20);
    feed(&mut t, "\x1b[38;5;200;48;2;10;20;30mx");
    let a = t.cell(0, 0).attrs;
    assert_eq!(a.fg, Color::indexed(200));
    assert_eq!(a.bg, Color::rgb(10, 20, 30));

    feed(&mut t, "\x1b[0my");
    let b = t.cell(0, 1).attrs;
    assert_eq!(b, Attrs::default());

    feed(&mut t, "\x1b[38:2::1:2:3;4:3mz");
    let c = t.cell(0, 2).attrs;
    assert_eq!(c.fg, Color::rgb(1, 2, 3));
    assert_eq!(c.underline, Underline::Curly);
}

#[test]
fn sgr_bright_colors() {
    let mut t = term(1, 4);
    feed(&mut t, "\x1b[91;102mx");
    let a = t.cell(0, 0).attrs;
    assert_eq!(a.fg, Color::indexed(9));
    assert_eq!(a.bg, Color::indexed(10));
}

// ------------------------------------------------------------------ save/restore

#[test]
fn decsc_decrc_and_1049_save() {
    let mut t = term(4, 10);
    feed(&mut t, "\x1b[2;3H\x1b[1m\x1b7\x1b[4;8H\x1b[0m\x1b8X");
    // Restored to (1,2); X lands there, coloured by the pen saved with DECSC.
    assert_eq!((t.cursor.row, t.cursor.col), (1, 3));
    assert_eq!(t.cell(1, 2).ch, 'X');
    assert!(t.cell(1, 2).attrs.has(BOLD));
    // Pen state also comes back: reset it, restore, and the next byte is bold.
    feed(&mut t, "\x1b[0m\x1b8Y");
    assert_eq!(t.cell(1, 2).ch, 'Y');
    assert!(t.cell(1, 2).attrs.has(BOLD));
}

#[test]
fn cursor_shape_sequence() {
    let mut t = term(2, 4);
    feed(&mut t, "\x1b[5 q");
    assert_eq!(t.cursor.shape, CursorShape::Bar);
    assert!(t.cursor.blink);
    feed(&mut t, "\x1b[4 q");
    assert_eq!(t.cursor.shape, CursorShape::Underline);
    assert!(!t.cursor.blink);
    feed(&mut t, "\x1b[?25l");
    assert!(!t.cursor.visible);
}

// ------------------------------------------------------------------ osc

#[test]
fn osc_title_and_cwd() {
    let mut t = term(2, 4);
    feed(&mut t, "\x1b]0;hola;mundo\x07");
    assert_eq!(t.title, "hola;mundo");
    feed(&mut t, "\x1b]2;otro\x1b\\");
    assert_eq!(t.title, "otro");
    feed(&mut t, "\x1b]7;file:///home/user/mi%20carpeta\x07");
    assert_eq!(t.cwd.as_deref(), Some("/home/user/mi carpeta"));
    feed(&mut t, "\x1b]7;file://localhost/tmp/ok\x07");
    assert_eq!(t.cwd.as_deref(), Some("/tmp/ok"));
    // Remote hosts and UNC paths are rejected.
    feed(&mut t, "\x1b]7;file://remote.example/elsewhere\x07");
    assert_eq!(t.cwd, None);
    feed(&mut t, "\x1b]7;file:////server/share\x07");
    assert_eq!(t.cwd, None);
    feed(&mut t, "\x1b]7;file://localhost/%5C%5Cserver%5Cshare\x07");
    assert_eq!(t.cwd, None);
}

#[test]
fn private_csi_intermediates_are_not_treated_as_public_sgr() {
    let mut t = term(2, 6);
    // Vim sends CSI >4;2m (modifyOtherKeys); it must not enable underline or dim.
    feed(&mut t, "\x1b[>4;2mA");
    let a = t.cell(0, 0).attrs;
    assert_eq!(a.flags, 0);
}

#[test]
fn linefeed_below_scroll_region_does_not_scroll_region() {
    let mut t = term(5, 4);
    feed(&mut t, "0\r\n1\r\n2\r\n3\r\n4");
    // Region is rows 2..3 (1-based), cursor moved to row 4 (below region).
    feed(&mut t, "\x1b[2;3r\x1b[4;1H\n");
    assert_eq!(t.cursor.row, 4);
    assert_eq!(t.cell(1, 0).ch, '1');
    assert_eq!(t.cell(2, 0).ch, '2');
}

#[test]
fn decsc_decrc_is_per_screen_preserves_charset_and_not_visibility() {
    let mut t = term(4, 10);
    // Select DEC line drawing on primary, save cursor, enter alt screen,
    // save a different cursor there, hide cursor, exit alt screen.
    feed(
        &mut t,
        "\x1b(0\x1b[2;3H\x1b[?1049h\x1b[4;8H\x1b7\x1b[?25l\x1b[?1049l",
    );
    assert_eq!((t.cursor.row, t.cursor.col), (1, 2));
    // Visibility must remain hidden (DECRC does not restore DECTCEM).
    assert!(!t.cursor.visible);
    // DEC line drawing charset was restored ('q' -> horizontal line '─').
    feed(&mut t, "q");
    assert_eq!(t.cell(1, 2).ch, '─');
}

#[test]
fn erase_to_eol_clears_wrapped_flag() {
    let mut t = term(2, 4);
    feed(&mut t, "abcdef");
    assert!(t.row_abs(0).unwrap().wrapped);
    feed(&mut t, "\x1b[1;2H\x1b[0K");
    assert!(!t.row_abs(0).unwrap().wrapped);
}

#[test]
fn ed3_shifts_prompt_marks_and_resets_display_offset() {
    let mut t = Terminal::with_history(2, 6, 50);
    feed(&mut t, "\x1b]133;A\x07l1\r\nl2\r\nl3\r\n\x1b]133;A\x07l4");
    assert!(t.history_len() >= 2);
    t.scroll_display(1);
    assert_eq!(t.display_offset(), 1);
    feed(&mut t, "\x1b[3J");
    assert_eq!(t.history_len(), 0);
    assert_eq!(t.display_offset(), 0);
    assert!(t.marks.iter().all(|m| m.row < t.rows()));
}

#[test]
fn osc_rejoins_semicolons_and_ignores_progress_9_4() {
    let mut t = term(2, 10);
    feed(&mut t, "\x1b]8;;https://a.test/p;q=1\x07X\x1b]8;;\x07");
    let id = t.cell(0, 0).attrs.hyperlink;
    assert_eq!(t.hyperlinks[(id - 1) as usize], "https://a.test/p;q=1");

    feed(&mut t, "\x1b]9;4;1;50\x07");
    assert_eq!(t.notify, None);

    feed(&mut t, "\x1b]9;part1;part2\x07");
    assert_eq!(t.notify.as_deref(), Some("part1;part2"));
}

#[test]
fn scroll_and_insert_lines_use_current_background() {
    let mut t = term(3, 4);
    feed(&mut t, "\x1b[41m\x1b[1;1H\x1b[1L");
    assert_eq!(t.cell(0, 0).attrs.bg, Color::indexed(1));
    feed(&mut t, "\x1b[42m\x1b[1S");
    assert_eq!(t.cell(2, 0).attrs.bg, Color::indexed(2));
}

#[test]
fn osc52_clipboard() {
    let mut t = term(2, 4);
    feed(&mut t, "\x1b]52;c;aGVsbG8=\x07");
    let c = t.clipboard.take().unwrap();
    assert_eq!(c.selection, 'c');
    assert_eq!(c.data, b"hello");
}

#[test]
fn osc8_hyperlinks_attach_to_cells() {
    let mut t = term(1, 10);
    feed(
        &mut t,
        "\x1b]8;;https://littera.dev\x1b\\link\x1b]8;;\x1b\\!",
    );
    let id = t.cell(0, 0).attrs.hyperlink;
    assert_ne!(id, 0);
    assert_eq!(t.hyperlinks[(id - 1) as usize], "https://littera.dev");
    assert_eq!(t.cell(0, 3).attrs.hyperlink, id);
    assert_eq!(t.cell(0, 4).attrs.hyperlink, 0);
}

#[test]
fn osc133_marks() {
    let mut t = term(3, 10);
    feed(
        &mut t,
        "\x1b]133;A\x07$ ls\r\n\x1b]133;B\x07\x1b]133;C\x07out\r\n\x1b]133;D;0\x07",
    );
    let kinds: Vec<u8> = t.marks.iter().map(|m| m.kind).collect();
    assert_eq!(kinds, b"ABCD");
    assert_eq!(t.marks[0].row, 0);
    assert_eq!(t.marks[3].row, 2);
}

#[test]
fn osc_color_query() {
    let mut t = term(2, 4);
    feed(&mut t, "\x1b]11;rgb:0000/0000/0000\x07\x1b]11;?\x07");
    let r = String::from_utf8(t.take_responses()).unwrap();
    assert_eq!(r, "\x1b]11;rgb:0000/0000/0000\x1b\\");
}

#[test]
fn osc_notify() {
    let mut t = term(2, 4);
    feed(&mut t, "\x1b]9;build done\x07");
    assert_eq!(t.notify.as_deref(), Some("build done"));
}

// ------------------------------------------------------------------ responses

#[test]
fn device_attributes_primary() {
    let mut t = term(2, 4);
    feed(&mut t, "\x1b[c");
    assert_eq!(t.take_responses(), b"\x1b[?62;1;2;6;9;15;22c");
    feed(&mut t, "\x1b[>c");
    assert_eq!(t.take_responses(), b"\x1b[>0;10;1c");
    feed(&mut t, "\x1b[>q");
    assert_eq!(t.take_responses(), b"\x1bP>|littera 0.1\x1b\\");
}

#[test]
fn dsr_cursor_position() {
    let mut t = term(5, 5);
    feed(&mut t, "\x1b[3;4H\x1b[6n");
    assert_eq!(t.take_responses(), b"\x1b[3;4R");
    feed(&mut t, "\x1b[?6n");
    assert_eq!(t.take_responses(), b"\x1b[?3;4R");
    feed(&mut t, "\x1b[5n");
    assert_eq!(t.take_responses(), b"\x1b[0n");
}

#[test]
fn window_size_report() {
    let mut t = term(24, 80);
    feed(&mut t, "\x1b[18t");
    assert_eq!(t.take_responses(), b"\x1b[8;24;80t");
}

#[test]
fn kitty_keyboard_push_pop() {
    let mut t = term(2, 4);
    feed(&mut t, "\x1b[>1u");
    assert_eq!(t.modes.kitty_keyboard, 1);
    feed(&mut t, "\x1b[>3;2u");
    assert_eq!(t.modes.kitty_keyboard, 3);
    feed(&mut t, "\x1b[?u");
    assert_eq!(t.take_responses(), b"\x1b[?3u");
    feed(&mut t, "\x1b[<u");
    assert_eq!(t.modes.kitty_keyboard, 0);
}

#[test]
fn mode_flags_are_tracked() {
    let mut t = term(2, 4);
    feed(
        &mut t,
        "\x1b[?1h\x1b[?2004h\x1b[?1002h\x1b[?1006h\x1b[?1004h\x1b[?2026h\x1b[?2027h",
    );
    assert!(t.modes.app_cursor);
    assert!(t.modes.bracketed_paste);
    assert_eq!(t.modes.mouse, littera_vt::MouseMode::Drag);
    assert!(t.modes.mouse_sgr);
    assert!(t.modes.focus);
    assert!(t.modes.sync_output);
    assert!(t.modes.unicode_mode);
    feed(&mut t, "\x1b[?1002l\x1b[?2004l\x1b[?2026l");
    assert_eq!(t.modes.mouse, littera_vt::MouseMode::None);
    assert!(!t.modes.bracketed_paste);
    assert!(!t.modes.sync_output);
}

// ------------------------------------------------------------------ misc

#[test]
fn dec_line_drawing_charset() {
    let mut t = term(2, 8);
    feed(&mut t, "\x1b(0lqk\x1b(Bq");
    assert_eq!(lines(&t), vec!["┌─┐q", ""]);
}

#[test]
fn rep_repeats_last_char() {
    let mut t = term(1, 10);
    feed(&mut t, "a\x1b[4b");
    assert_eq!(lines(&t), vec!["aaaaa"]);
}

#[test]
fn soft_and_hard_reset() {
    let mut t = term(3, 6);
    feed(&mut t, "\x1b[2;3r\x1b[31mbase\x1b[?2004h");
    feed(&mut t, "\x1b[!p"); // DECSTR
    assert_eq!(t.pen, Attrs::default());
    assert!(!t.modes.bracketed_paste);
    assert_eq!((t.cursor.row, t.cursor.col), (0, 0));
    assert_eq!(t.grid_row(0).unwrap().get(0).ch, 'b');

    feed(&mut t, "\x1bc"); // RIS
    assert_eq!(lines(&t), vec!["", "", ""]);
    assert_eq!(t.cursor.row, 0);
}

#[test]
fn bell_counts() {
    let mut t = term(2, 4);
    feed(&mut t, "\x07\x07");
    assert_eq!(t.bell, 2);
}

#[test]
fn resize_keeps_content_and_clamps_cursor() {
    let mut t = term(4, 10);
    feed(&mut t, "hola\r\nmundo\x1b[4;9H");
    t.resize(2, 5);
    assert_eq!(lines(&t), vec!["hola", "mundo"]);
    assert_eq!((t.cursor.row, t.cursor.col), (1, 4));
    t.resize(3, 8);
    assert_eq!(t.size(), (3, 8));
}

#[test]
fn invalid_sequences_do_not_crash() {
    let mut t = term(3, 5);
    feed(
        &mut t,
        "\x1b[999;999H\x1b[999A\x1b[999@\x1b[;;;m\x1b]8;;\x1b\\\x1bPqignored\x1b\\ok",
    );
    assert_eq!(t.cell(2, 0).ch, ' ');
    assert!(lines(&t).join("").contains("ok"));
}

#[test]
fn utf8_split_across_feeds() {
    let mut t = term(1, 5);
    let bytes = "ñ".as_bytes();
    t.feed(&bytes[..1]);
    t.feed(&bytes[1..]);
    assert_eq!(lines(&t), vec!["ñ"]);
}
