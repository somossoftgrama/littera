//! OSC 133 prompt mark tests: absolute lines, ordering and maintenance.

use littera_vt::{PromptMark, Terminal};

fn feed(t: &mut Terminal, s: &str) {
    t.feed(s.as_bytes());
}

fn mark(t: &mut Terminal, kind: char) {
    feed(t, &format!("\x1b]133;{}\x07", kind));
}

fn rows_of(t: &Terminal) -> Vec<PromptMark> {
    t.prompt_marks().to_vec()
}

#[test]
fn mark_on_screen_without_history() {
    let mut t = Terminal::with_history(5, 20, 100);
    mark(&mut t, 'A');
    feed(&mut t, "$ ls");
    assert_eq!(t.history_len(), 0);
    assert_eq!(
        rows_of(&t),
        vec![PromptMark {
            kind: b'A',
            row: 0,
            col: 0
        }]
    );
    assert_eq!(t.row_text(t.row_abs(0).unwrap()), "$ ls");
    assert_eq!(t.row_text(t.row_abs(t.marks[0].row).unwrap()), "$ ls");
}

#[test]
fn mark_keeps_absolute_line_after_100_lines() {
    let mut t = Terminal::with_history(5, 20, 100);
    mark(&mut t, 'A');
    feed(&mut t, "prompt\r\n");
    for i in 0..100 {
        feed(&mut t, &format!("line{}\r\n", i));
    }
    assert!(t.history_len() > 0);
    // The first line was absolute 0 and stays absolute 0.
    assert_eq!(t.marks.len(), 1);
    assert_eq!(t.marks[0].row, 0);
    assert_eq!(t.row_text(t.row_abs(0).unwrap()), "prompt");
}

#[test]
fn mark_created_mid_scrollback_tracks_abs_line() {
    let mut t = Terminal::with_history(4, 20, 100);
    for i in 0..30 {
        feed(&mut t, &format!("pre{}\r\n", i));
    }
    let expected = t.history_len() + t.cursor.row;
    feed(&mut t, "created\r\n");
    mark(&mut t, 'A');
    feed(&mut t, "here\r\n");
    assert_eq!(t.marks.last().unwrap().row, expected + 1);
    for i in 0..40 {
        feed(&mut t, &format!("post{}\r\n", i));
    }
    assert_eq!(t.marks.len(), 1);
    assert_eq!(t.marks[0].row, expected + 1);
    assert_eq!(t.row_text(t.row_abs(t.marks[0].row).unwrap()), "here");
}

#[test]
fn scroll_display_does_not_change_marks() {
    let mut t = Terminal::with_history(3, 10, 100);
    mark(&mut t, 'A');
    for i in 0..20 {
        feed(&mut t, &format!("l{}\r\n", i));
    }
    let before = rows_of(&t);
    assert!(t.scroll_display(5));
    assert_eq!(rows_of(&t), before);
    assert!(t.scroll_display(-3));
    assert_eq!(rows_of(&t), before);
    assert!(t.scroll_display(100));
    assert_eq!(rows_of(&t), before);
}

#[test]
fn history_limit_drops_old_marks_and_shifts_recent_ones() {
    let mut t = Terminal::with_history(3, 10, 4);
    mark(&mut t, 'A');
    feed(&mut t, "old\r\n");
    for i in 0..7 {
        feed(&mut t, &format!("x{}\r\n", i));
    }
    // Plenty of trimming happened: the origin mark fell off the front.
    assert!(t.marks.iter().all(|m| m.kind != b'A'));
    assert_eq!(t.history_len(), 4);

    mark(&mut t, 'C');
    feed(&mut t, "markerC\r\n");
    let c_row = t.marks.last().unwrap().row;
    assert_eq!(t.row_text(t.row_abs(c_row).unwrap()), "markerC");
    assert_eq!(c_row, t.history_len() + t.cursor.row - 1);

    for i in 0..2 {
        feed(&mut t, &format!("y{}\r\n", i));
    }
    let shifted = t.prompt_marks().iter().find(|m| m.kind == b'C').unwrap();
    assert_eq!(shifted.row, c_row - 2);
    assert_eq!(t.row_text(t.row_abs(shifted.row).unwrap()), "markerC");

    mark(&mut t, 'D');
    let marks = t.prompt_marks();
    assert_eq!(marks.len(), 2);
    assert!(marks.windows(2).all(|w| w[0].row <= w[1].row));
}

#[test]
fn no_history_discards_marks_and_shifts_the_rest() {
    let mut t = Terminal::with_history(3, 10, 0);
    mark(&mut t, 'A');
    feed(&mut t, "first\r\n");
    for i in 0..3 {
        feed(&mut t, &format!("n{}\r\n", i));
    }
    assert_eq!(t.history_len(), 0);
    assert!(t.marks.iter().all(|m| m.kind != b'A'));
    mark(&mut t, 'B');
    feed(&mut t, "live\r\n");
    let b = *t.marks.last().unwrap();
    assert_eq!(t.row_text(t.row_abs(b.row).unwrap()), "live");
    feed(&mut t, "m0\r\n");
    let shifted = t.prompt_marks().iter().find(|m| m.kind == b'B').unwrap();
    assert_eq!(shifted.row, b.row - 1);
    assert_eq!(t.row_text(t.row_abs(shifted.row).unwrap()), "live");
    // Two more lines push "live" and its mark out of the zero-history buffer.
    feed(&mut t, "m1\r\nm2\r\n");
    assert!(t.marks.iter().all(|m| m.kind != b'B'));
}

#[test]
fn alt_screen_clears_marks_and_does_not_restore_them() {
    let mut t = Terminal::with_history(4, 20, 100);
    mark(&mut t, 'A');
    feed(&mut t, "primary\r\n");
    mark(&mut t, 'D');
    assert_eq!(t.marks.len(), 2);

    feed(&mut t, "\x1b[?1049h");
    assert!(t.is_alt());
    assert!(t.prompt_marks().is_empty());
    // Marks reported on the alternate screen are ignored.
    mark(&mut t, 'A');
    assert!(t.prompt_marks().is_empty());

    feed(&mut t, "\x1b[?1049l");
    assert!(!t.is_alt());
    assert!(t.prompt_marks().is_empty());

    // Back on the primary screen new marks are accepted again.
    mark(&mut t, 'B');
    assert_eq!(t.prompt_marks().len(), 1);
    assert_eq!(t.prompt_marks()[0].kind, b'B');
}

#[test]
fn alt_modes_1047_and_47_also_clear_marks() {
    for seq in ["\x1b[?1047h", "\x1b[?47h"] {
        let mut t = Terminal::with_history(4, 20, 100);
        mark(&mut t, 'A');
        assert_eq!(t.prompt_marks().len(), 1);
        feed(&mut t, seq);
        assert!(t.is_alt());
        assert!(t.prompt_marks().is_empty());
        let exit = if seq.contains("1047") {
            "\x1b[?1047l"
        } else {
            "\x1b[?47l"
        };
        feed(&mut t, exit);
        assert!(!t.is_alt());
        assert!(t.prompt_marks().is_empty());
    }
}

#[test]
fn hard_reset_keeps_marks() {
    let mut t = Terminal::with_history(4, 20, 100);
    mark(&mut t, 'A');
    feed(&mut t, "kept\r\n");
    let before = rows_of(&t);
    feed(&mut t, "\x1bc");
    assert_eq!(rows_of(&t), before);
    // Hard reset clears the visible grid but keeps scrollback coordinates.
    assert_eq!(t.marks.len(), 1);
    assert_eq!(t.marks[0].row, before[0].row);
}

#[test]
fn decstbm_scroll_region_leaves_marks_untouched() {
    let mut t = Terminal::with_history(5, 10, 100);
    mark(&mut t, 'A');
    feed(&mut t, "top\r\n");
    let before = rows_of(&t);
    feed(&mut t, "\x1b[2;4r");
    feed(&mut t, "\x1b[4;1Habc\r\n\r\ndef\r\n\r\nghi");
    assert_eq!(rows_of(&t), before);
}

#[test]
fn several_kinds_kept_sorted_across_lines() {
    let mut t = Terminal::with_history(6, 20, 100);
    mark(&mut t, 'A');
    feed(&mut t, "cmd\r\n");
    mark(&mut t, 'B');
    feed(&mut t, "\r\n");
    mark(&mut t, 'C');
    feed(&mut t, "out\r\n");
    mark(&mut t, 'D');
    feed(&mut t, "\r\n");
    mark(&mut t, 'B');
    let marks = t.prompt_marks();
    let kinds: Vec<u8> = marks.iter().map(|m| m.kind).collect();
    assert_eq!(kinds, vec![b'A', b'B', b'C', b'D', b'B']);
    let rows: Vec<usize> = marks.iter().map(|m| m.row).collect();
    assert_eq!(rows, vec![0, 1, 2, 3, 4]);
}

#[test]
fn out_of_order_mark_is_inserted_sorted() {
    let mut t = Terminal::with_history(6, 20, 100);
    feed(&mut t, "a\r\nb\r\nc\r\nd");
    // Place marks on the last and first lines, out of order.
    mark(&mut t, 'D');
    feed(&mut t, "\x1b[1;1H");
    mark(&mut t, 'A');
    mark(&mut t, 'B');
    let marks = t.prompt_marks();
    let pairs: Vec<(u8, usize, usize)> = marks.iter().map(|m| (m.kind, m.row, m.col)).collect();
    assert_eq!(pairs, vec![(b'A', 0, 0), (b'B', 0, 0), (b'D', 3, 1)]);
}

#[test]
fn same_row_preserves_arrival_order() {
    let mut t = Terminal::with_history(3, 20, 100);
    feed(&mut t, "$ ");
    mark(&mut t, 'A');
    mark(&mut t, 'B');
    mark(&mut t, 'C');
    mark(&mut t, 'D');
    let kinds: Vec<u8> = t.prompt_marks().iter().map(|m| m.kind).collect();
    assert_eq!(kinds, vec![b'A', b'B', b'C', b'D']);
    assert!(t.prompt_marks().iter().all(|m| m.row == 0 && m.col == 2));
}

#[test]
fn reflow_resize_keeps_marks_sorted_and_in_bounds() {
    let mut t = Terminal::with_history(6, 20, 100);
    mark(&mut t, 'A');
    feed(&mut t, "a long line of text that wraps a lot\r\n");
    mark(&mut t, 'B');
    feed(&mut t, "second line\r\n");
    mark(&mut t, 'C');
    feed(&mut t, "third\r\n");
    mark(&mut t, 'D');

    for (rows, cols) in [(4, 8), (2, 3), (10, 40), (1, 5), (6, 20)] {
        t.resize(rows, cols);
        let max_abs = t.history_len() + rows - 1;
        let marks = t.prompt_marks();
        assert!(!marks.is_empty(), "marks vanished at {}x{}", rows, cols);
        for m in marks {
            assert!(
                m.row <= max_abs,
                "row {} > {} at {}x{}",
                m.row,
                max_abs,
                rows,
                cols
            );
        }
        assert!(marks.windows(2).all(|w| w[0].row <= w[1].row));
    }
}

#[test]
fn reflow_with_small_history_limit_drops_marks_consistently() {
    let mut t = Terminal::with_history(4, 20, 4);
    for i in 0..20 {
        feed(&mut t, &format!("line {}\r\n", i));
    }
    mark(&mut t, 'A');
    feed(&mut t, "tail\r\n");
    let before = t.prompt_marks().last().unwrap().row;
    assert!(before <= t.history_len() + t.rows() - 1);
    t.resize(3, 5);
    let max_abs = t.history_len() + t.rows() - 1;
    for m in t.prompt_marks() {
        assert!(m.row <= max_abs);
    }
    assert!(t.prompt_marks().windows(2).all(|w| w[0].row <= w[1].row));
}
