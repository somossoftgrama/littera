//! Scrollback view, palette OSC 4/104/110/111/112, DECRQM, title stack and
//! alternate scroll mode tests.

use littera_vt::{Color, Terminal};

fn term(rows: usize, cols: usize) -> Terminal {
    Terminal::with_history(rows, cols, 100)
}

fn feed(t: &mut Terminal, s: &str) {
    t.feed(s.as_bytes());
}

/// Feed `n` numbered lines ("L0", "L1", ...) separated by CRLF, without a
/// trailing newline.
fn numbered_lines(t: &mut Terminal, n: usize) {
    let mut s = String::new();
    for i in 0..n {
        if i > 0 {
            s.push_str("\r\n");
        }
        s.push_str(&format!("L{i}"));
    }
    feed(t, &s);
}

fn view(t: &Terminal, row: usize) -> String {
    let r = t.display_row(row).expect("viewport row");
    t.row_text(r).trim_end().to_string()
}

fn responses(t: &mut Terminal) -> String {
    let bytes = t.take_responses();
    String::from_utf8(bytes).expect("utf-8 responses")
}

// ------------------------------------------------------------ scrollback view

#[test]
fn scroll_display_moves_and_clamps() {
    let mut t = term(3, 10);
    numbered_lines(&mut t, 6);
    assert_eq!(t.history_len(), 3);
    assert_eq!(t.display_offset(), 0);

    assert!(t.scroll_display(1));
    assert_eq!(t.display_offset(), 1);
    assert!(t.scroll_display(2));
    assert_eq!(t.display_offset(), 3);
    assert!(!t.scroll_display(1));
    assert_eq!(t.display_offset(), 3);

    assert!(t.scroll_display(-1));
    assert_eq!(t.display_offset(), 2);
    assert!(t.scroll_display(-10));
    assert_eq!(t.display_offset(), 0);
    assert!(!t.scroll_display(-1));
    assert!(!t.scroll_display(0));
    assert_eq!(t.display_offset(), 0);
}

#[test]
fn scroll_display_without_history_does_nothing() {
    let mut t = term(3, 10);
    feed(&mut t, "one");
    assert!(!t.scroll_display(1));
    assert_eq!(t.display_offset(), 0);
}

#[test]
fn alt_screen_does_not_scroll() {
    let mut t = term(3, 10);
    numbered_lines(&mut t, 6);
    feed(&mut t, "\x1b[?1049h");
    assert!(t.is_alt());
    assert!(!t.scroll_display(1));
    assert!(!t.scroll_display(2));
    assert_eq!(t.display_offset(), 0);

    feed(&mut t, "alt1\r\nalt2\r\nalt3\r\nalt4");
    assert_eq!(t.display_offset(), 0);
    assert!(!t.scroll_display(1));

    feed(&mut t, "\x1b[?1049l");
    assert_eq!(t.display_offset(), 0);
    assert!(t.scroll_display(1));
}

#[test]
fn entering_alt_screen_resets_offset() {
    let mut t = term(3, 10);
    numbered_lines(&mut t, 6);
    assert!(t.scroll_display(2));
    assert_eq!(t.display_offset(), 2);
    feed(&mut t, "\x1b[?47h");
    assert!(t.is_alt());
    assert_eq!(t.display_offset(), 0);
}

#[test]
fn new_output_pushes_and_anchors_view() {
    let mut t = term(3, 10);
    numbered_lines(&mut t, 6);
    assert_eq!(view(&t, 0), "L3");
    assert_eq!(view(&t, 2), "L5");
    assert!(t.scroll_display(2));
    assert_eq!(t.display_offset(), 2);
    // Offset 2 from 3 history rows starts at history line 1.
    assert_eq!(view(&t, 0), "L1");
    assert_eq!(view(&t, 1), "L2");
    assert_eq!(view(&t, 2), "L3");

    let before = t.history_len();
    feed(&mut t, "\r\nL6");
    assert_eq!(t.history_len(), before + 1);
    assert_eq!(t.display_offset(), 3);
    // The same content stays at the top of the viewport.
    assert_eq!(view(&t, 0), "L1");
    assert_eq!(view(&t, 1), "L2");
    assert_eq!(view(&t, 2), "L3");

    assert!(t.scroll_display(-3));
    assert_eq!(t.display_offset(), 0);
    assert_eq!(view(&t, 0), "L4");
    assert_eq!(view(&t, 1), "L5");
    assert_eq!(view(&t, 2), "L6");
}

#[test]
fn csi_scroll_up_anchors_view() {
    let mut t = term(3, 10);
    numbered_lines(&mut t, 6);
    assert!(t.scroll_display(2));
    assert_eq!(view(&t, 0), "L1");
    let before = t.history_len();
    feed(&mut t, "\x1b[2S");
    assert_eq!(t.history_len(), before + 2);
    assert_eq!(t.display_offset(), 4);
    assert_eq!(view(&t, 0), "L1");
    assert_eq!(view(&t, 1), "L2");
    assert_eq!(view(&t, 2), "L3");
}

#[test]
fn display_row_maps_history_and_screen() {
    let mut t = term(3, 10);
    numbered_lines(&mut t, 5);
    assert_eq!(t.history_len(), 2);
    assert_eq!(view(&t, 0), "L2");
    assert_eq!(view(&t, 1), "L3");
    assert_eq!(view(&t, 2), "L4");
    assert!(t.display_row(3).is_none());

    assert!(t.scroll_display(2));
    assert_eq!(view(&t, 0), "L0");
    assert_eq!(view(&t, 1), "L1");
    assert_eq!(view(&t, 2), "L2");

    assert!(!t.scroll_display(1));
    assert_eq!(t.display_offset(), 2);
}

#[test]
fn display_row_across_history_and_screen_boundary() {
    let mut t = term(4, 10);
    numbered_lines(&mut t, 6);
    assert_eq!(t.history_len(), 2);
    assert_eq!(view(&t, 0), "L2");
    assert_eq!(view(&t, 1), "L3");
    assert_eq!(view(&t, 2), "L4");
    assert_eq!(view(&t, 3), "L5");
    assert!(t.display_row(4).is_none());

    assert!(t.scroll_display(1));
    assert_eq!(t.display_offset(), 1);
    // History and screen rows meet at the viewport boundary.
    assert_eq!(view(&t, 0), "L1");
    assert_eq!(view(&t, 1), "L2");
    assert_eq!(view(&t, 2), "L3");
    assert_eq!(view(&t, 3), "L4");

    assert!(t.scroll_display(1));
    assert_eq!(view(&t, 0), "L0");
    assert_eq!(view(&t, 1), "L1");
    assert_eq!(view(&t, 2), "L2");
    assert_eq!(view(&t, 3), "L3");
}

#[test]
fn display_cursor_none_with_offset() {
    let mut t = term(3, 10);
    numbered_lines(&mut t, 6);
    assert_eq!(
        t.display_cursor(),
        Some((t.cursor.row, t.cursor.col))
    );
    assert!(t.scroll_display(1));
    assert_eq!(t.display_cursor(), None);
    assert!(t.scroll_display(-1));
    assert_eq!(
        t.display_cursor(),
        Some((t.cursor.row, t.cursor.col))
    );
}

#[test]
fn display_cursor_in_alt_screen() {
    let mut t = term(3, 10);
    numbered_lines(&mut t, 6);
    feed(&mut t, "\x1b[?1049h\x1b[2;3H");
    assert_eq!(t.display_cursor(), Some((1, 2)));
    let row = t.display_row(0).expect("alt row");
    assert_eq!(t.row_text(row).trim_end(), "");
}

#[test]
fn feed_does_not_reset_offset() {
    let mut t = term(3, 10);
    numbered_lines(&mut t, 6);
    assert!(t.scroll_display(2));
    feed(&mut t, "x");
    assert_eq!(t.display_offset(), 2);
    feed(&mut t, "\x1b]2;new title\x07");
    assert_eq!(t.title, "new title");
    assert_eq!(t.display_offset(), 2);
}

#[test]
fn resize_clamps_offset() {
    let mut t = term(3, 10);
    numbered_lines(&mut t, 9);
    assert_eq!(t.history_len(), 6);
    assert!(t.scroll_display(6));
    assert_eq!(t.display_offset(), 6);

    t.resize(5, 10);
    assert_eq!(t.history_len(), 4);
    assert_eq!(t.display_offset(), 4);

    t.resize(20, 10);
    assert_eq!(t.history_len(), 0);
    assert_eq!(t.display_offset(), 0);
    assert!(t.display_row(0).is_some());
}

#[test]
fn hard_reset_resets_offset() {
    let mut t = term(3, 10);
    numbered_lines(&mut t, 6);
    assert!(t.scroll_display(2));
    assert_eq!(t.display_offset(), 2);
    feed(&mut t, "\x1bc");
    assert_eq!(t.display_offset(), 0);
    assert_eq!(t.display_cursor(), Some((0, 0)));
}

// ------------------------------------------------------------ OSC palette

#[test]
fn osc4_sets_palette_entries() {
    let mut t = term(2, 10);
    assert_eq!(t.palette_color(1), None);

    feed(&mut t, "\x1b]4;1;rgb:ff/00/80\x1b\\");
    assert_eq!(t.palette_color(1), Some(Color::rgb(255, 0, 128)));

    feed(&mut t, "\x1b]4;2;#010203\x1b\\");
    assert_eq!(t.palette_color(2), Some(Color::rgb(1, 2, 3)));

    feed(&mut t, "\x1b]4;10;rgb:12/34/56;11;#abcdef\x1b\\");
    assert_eq!(t.palette_color(10), Some(Color::rgb(0x12, 0x34, 0x56)));
    assert_eq!(t.palette_color(11), Some(Color::rgb(0xab, 0xcd, 0xef)));

    // Bad specs and out of range indexes are ignored.
    feed(&mut t, "\x1b]4;1;not-a-color\x1b\\");
    assert_eq!(t.palette_color(1), Some(Color::rgb(255, 0, 128)));
    feed(&mut t, "\x1b]4;999;#ffffff\x1b\\");
    assert_eq!(t.palette_color(255), None);
}

#[test]
fn osc4_queries_palette_entries() {
    let mut t = term(2, 10);
    feed(&mut t, "\x1b]4;1;rgb:ff/00/80\x1b\\");
    let _ = t.take_responses();

    feed(&mut t, "\x1b]4;1;?\x1b\\");
    assert_eq!(
        responses(&mut t),
        "\x1b]4;1;rgb:ffff/0000/8080\x1b\\"
    );

    // An untouched entry reports the built-in xterm palette color.
    feed(&mut t, "\x1b]4;3;?\x1b\\");
    assert_eq!(
        responses(&mut t),
        "\x1b]4;3;rgb:cdcd/cdcd/0000\x1b\\"
    );

    // Query and set pairs can be mixed in one OSC.
    feed(&mut t, "\x1b]4;2;#102030;1;?\x1b\\");
    assert_eq!(t.palette_color(2), Some(Color::rgb(0x10, 0x20, 0x30)));
    assert_eq!(
        responses(&mut t),
        "\x1b]4;1;rgb:ffff/0000/8080\x1b\\"
    );
}

#[test]
fn osc104_resets_all_or_selected_entries() {
    let mut t = term(2, 10);
    feed(&mut t, "\x1b]4;1;#010203;2;#040506\x1b\\");
    assert!(t.palette_color(1).is_some());
    assert!(t.palette_color(2).is_some());

    feed(&mut t, "\x1b]104;1\x1b\\");
    assert_eq!(t.palette_color(1), None);
    assert_eq!(t.palette_color(2), Some(Color::rgb(4, 5, 6)));

    feed(&mut t, "\x1b]4;1;#010203;3;#070809\x1b\\");
    assert!(t.palette_color(1).is_some());
    assert!(t.palette_color(3).is_some());

    feed(&mut t, "\x1b]104\x1b\\");
    assert_eq!(t.palette_color(1), None);
    assert_eq!(t.palette_color(2), None);
    assert_eq!(t.palette_color(3), None);
}

#[test]
fn osc110_111_112_reset_colors() {
    let mut t = term(2, 10);
    feed(&mut t, "\x1b]10;rgb:11/22/33\x1b\\");
    feed(&mut t, "\x1b]11;rgb:44/55/66\x1b\\");
    feed(&mut t, "\x1b]12;rgb:77/88/99\x1b\\");
    assert_eq!(t.default_fg, Color::rgb(0x11, 0x22, 0x33));
    assert_eq!(t.default_bg, Color::rgb(0x44, 0x55, 0x66));
    assert_eq!(t.cursor_color, Color::rgb(0x77, 0x88, 0x99));

    feed(&mut t, "\x1b]110\x1b\\");
    assert_eq!(t.default_fg, Color::rgb(0xd8, 0xd8, 0xd8));
    assert_eq!(t.default_bg, Color::rgb(0x44, 0x55, 0x66));

    feed(&mut t, "\x1b]111\x1b\\");
    assert_eq!(t.default_bg, Color::rgb(0x14, 0x14, 0x16));

    feed(&mut t, "\x1b]112\x1b\\");
    assert_eq!(t.cursor_color, Color::rgb(0xd8, 0xd8, 0xd8));
}

// ------------------------------------------------------------ DECRQM

#[test]
fn decrqm_private_bracketed_paste() {
    let mut t = term(2, 10);
    feed(&mut t, "\x1b[?2004$p");
    assert_eq!(responses(&mut t), "\x1b[?2004;2$y");

    feed(&mut t, "\x1b[?2004h");
    feed(&mut t, "\x1b[?2004$p");
    assert_eq!(responses(&mut t), "\x1b[?2004;1$y");

    feed(&mut t, "\x1b[?2004l");
    feed(&mut t, "\x1b[?2004$p");
    assert_eq!(responses(&mut t), "\x1b[?2004;2$y");
}

#[test]
fn decrqm_unknown_modes_report_zero() {
    let mut t = term(2, 10);
    feed(&mut t, "\x1b[?9999$p");
    assert_eq!(responses(&mut t), "\x1b[?9999;0$y");
    feed(&mut t, "\x1b[999$p");
    assert_eq!(responses(&mut t), "\x1b[999;0$y");
}

#[test]
fn decrqm_ansi_modes_4_and_20() {
    let mut t = term(2, 10);
    feed(&mut t, "\x1b[4$p");
    assert_eq!(responses(&mut t), "\x1b[4;2$y");
    feed(&mut t, "\x1b[4h\x1b[4$p");
    assert_eq!(responses(&mut t), "\x1b[4;1$y");
    feed(&mut t, "\x1b[4l\x1b[4$p");
    assert_eq!(responses(&mut t), "\x1b[4;2$y");

    feed(&mut t, "\x1b[20$p");
    assert_eq!(responses(&mut t), "\x1b[20;2$y");
    feed(&mut t, "\x1b[20h\x1b[20$p");
    assert_eq!(responses(&mut t), "\x1b[20;1$y");
}

#[test]
fn decrqm_reports_tracked_private_modes() {
    let mut t = term(2, 10);
    feed(&mut t, "\x1b[?7h\x1b[?1h\x1b[?1007h\x1b[?2026h");
    feed(&mut t, "\x1b[?7$p\x1b[?1$p\x1b[?1007$p\x1b[?2026$p");
    assert_eq!(
        responses(&mut t),
        "\x1b[?7;1$y\x1b[?1;1$y\x1b[?1007;1$y\x1b[?2026;1$y"
    );
}

// ------------------------------------------------------------ title stack

#[test]
fn title_stack_pushes_and_restores() {
    let mut t = term(2, 10);
    feed(&mut t, "\x1b]2;first\x07");
    feed(&mut t, "\x1b[22;0t");
    feed(&mut t, "\x1b]2;second\x07");
    feed(&mut t, "\x1b[22;0t");
    feed(&mut t, "\x1b]2;third\x07");
    assert_eq!(t.title, "third");

    feed(&mut t, "\x1b[23;0t");
    assert_eq!(t.title, "second");
    feed(&mut t, "\x1b[23;0t");
    assert_eq!(t.title, "first");
    // Empty stack: nothing changes.
    feed(&mut t, "\x1b[23;0t");
    assert_eq!(t.title, "first");
}

#[test]
fn title_stack_is_capped_at_16() {
    let mut t = term(2, 10);
    feed(&mut t, "\x1b]2;t0\x07\x1b[22;0t");
    for i in 1..=20 {
        feed(&mut t, &format!("\x1b]2;t{i}\x07\x1b[22;0t"));
    }
    assert_eq!(t.title, "t20");
    for expected in (5..=20).rev() {
        feed(&mut t, "\x1b[23;0t");
        assert_eq!(t.title, format!("t{expected}"));
    }
    let _ = responses(&mut t);
    feed(&mut t, "\x1b[23;0t");
    assert_eq!(t.title, "t5");
}

// ------------------------------------------------------------ modes

#[test]
fn mode_1007_toggles_alt_scroll() {
    let mut t = term(2, 10);
    assert!(!t.modes.alt_scroll);
    feed(&mut t, "\x1b[?1007h");
    assert!(t.modes.alt_scroll);
    feed(&mut t, "\x1b[?1007l");
    assert!(!t.modes.alt_scroll);
}

#[test]
fn ignored_private_modes_do_not_break() {
    let mut t = term(2, 10);
    feed(&mut t, "\x1b[?3h\x1b[?3l\x1b[?1005h\x1b[?1042h\x1b[?1042l");
    assert!(!t.modes.alt_scroll);
    assert!(t.modes.autowrap);
    feed(&mut t, "ok");
    assert_eq!(t.screen_lines()[0], "ok");
    feed(&mut t, "\x1b[?2004$p");
    assert_eq!(responses(&mut t), "\x1b[?2004;2$y");
}
