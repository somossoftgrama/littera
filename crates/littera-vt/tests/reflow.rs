//! Reflow tests: resizing re-wraps history and the primary screen while
//! preserving logical lines, wide characters, the cursor and history limits.

use std::time::Instant;

use littera_vt::Terminal;
use unicode_width::UnicodeWidthChar;

fn term(rows: usize, cols: usize) -> Terminal {
    Terminal::with_history(rows, cols, 100_000)
}

fn feed(t: &mut Terminal, s: &str) {
    t.feed(s.as_bytes());
}

/// Every stored row (history then visible screen) as text, joined across
/// soft-wraps and with trailing spaces trimmed per logical line.
fn logical_lines(t: &Terminal) -> Vec<String> {
    let total = t.history_len() + t.rows();
    let mut out = Vec::new();
    let mut cur = String::new();
    for i in 0..total {
        let row = t.row_abs(i).expect("row in history or screen");
        cur.push_str(&t.row_text(row));
        if !row.wrapped {
            out.push(cur.trim_end().to_string());
            cur.clear();
        }
    }
    if !cur.is_empty() {
        out.push(cur.trim_end().to_string());
    }
    out
}

/// Like `logical_lines`, dropping trailing blank padding lines so results can
/// be compared across heights.
fn logical_text(t: &Terminal) -> Vec<String> {
    let mut v = logical_lines(t);
    while v.last().is_some_and(|s| s.is_empty()) {
        v.pop();
    }
    v
}

#[test]
fn reflow_200_numbered_lines_roundtrip() {
    let mut t = term(24, 80);
    let mut expected = Vec::new();
    let mut input = String::new();
    for i in 0..200 {
        let filler = "x".repeat((i * 7) % 93);
        let line = format!("{i:03} {filler}");
        expected.push(line.trim_end().to_string());
        input.push_str(&line);
        input.push_str("\r\n");
    }
    feed(&mut t, &input);
    assert_eq!(logical_text(&t), expected);

    t.resize(24, 40);
    assert_eq!(logical_text(&t), expected);
    // The narrower grid really wrapped rows (history + screen hold more rows
    // than the original 200 hard lines).
    let rows_at_40 = t.history_len() + t.rows();
    assert!(rows_at_40 > 200, "expected wrapped rows, got {rows_at_40}");

    t.resize(24, 80);
    assert_eq!(logical_text(&t), expected);
}

#[test]
fn reflow_300_x_80_50_80() {
    let mut t = term(10, 80);
    let text = "X".repeat(300);
    feed(&mut t, &text);
    assert_eq!(logical_text(&t), vec![text.clone()]);

    t.resize(10, 50);
    assert_eq!(logical_text(&t), vec![text.clone()]);
    let screen = t.screen_lines();
    assert_eq!(screen[0], "X".repeat(50));
    assert_eq!(screen[5], "X".repeat(50));
    assert_eq!(screen[6], "");

    t.resize(10, 80);
    assert_eq!(logical_text(&t), vec![text]);
    let screen = t.screen_lines();
    assert_eq!(screen[0], "X".repeat(80));
    assert_eq!(screen[3], "X".repeat(60));
    assert_eq!(screen[4], "");
}

#[test]
fn reflow_cursor_keeps_logical_position() {
    let mut t = term(3, 10);
    feed(&mut t, "abcdef");
    assert_eq!((t.cursor.row, t.cursor.col), (0, 6));

    t.resize(3, 4);
    assert_eq!(t.screen_lines(), vec!["abcd", "ef", ""]);
    assert_eq!((t.cursor.row, t.cursor.col), (1, 2));
}

#[test]
fn reflow_preserves_pending_wrap_when_still_at_last_column() {
    let mut t = term(2, 4);
    feed(&mut t, "abcd");
    assert_eq!((t.cursor.row, t.cursor.col), (0, 3));
    assert!(t.cursor.pending_wrap);

    t.resize(2, 4);
    assert_eq!((t.cursor.row, t.cursor.col), (0, 3));
    assert!(t.cursor.pending_wrap);

    t.resize(2, 8);
    assert_eq!((t.cursor.row, t.cursor.col), (0, 3));
    assert!(!t.cursor.pending_wrap);
}

#[test]
fn reflow_keeps_wide_chars_whole() {
    let mut t = term(4, 4);
    feed(&mut t, "aaa中");
    assert_eq!(t.screen_lines()[0], "aaa");
    assert_eq!(t.screen_lines()[1], "中");
    // No dangling half of a wide character at the end of the first row.
    assert!(!t.cell(0, 3).is_continuation());
    assert_eq!(t.cell(1, 0).ch, '中');
    assert!(t.cell(1, 1).is_continuation());

    t.resize(4, 10);
    assert_eq!(t.screen_lines()[0], "aaa中");
    assert_eq!(t.cell(0, 3).ch, '中');
    assert!(t.cell(0, 4).is_continuation());
    assert_eq!(logical_text(&t), vec!["aaa中"]);
}

#[test]
fn alt_screen_truncates_while_primary_reflows() {
    let mut t = term(4, 10);
    feed(&mut t, "abcdefghijklmnopqrstuvwxyz");
    assert_eq!(t.screen_lines()[0], "abcdefghij");
    assert_eq!(t.screen_lines()[1], "klmnopqrst");
    assert_eq!(t.screen_lines()[2], "uvwxyz");

    feed(&mut t, "\x1b[?1049h\x1b[H");
    assert!(t.is_alt());
    feed(&mut t, "ALT-LINE-THAT-IS-LONG");
    assert_eq!(t.screen_lines()[0], "ALT-LINE-T");

    t.resize(4, 40);
    assert!(t.is_alt());
    // Alternate screen rows are kept truncated/padded, not joined/re-wrapped.
    assert_eq!(t.screen_lines()[0], "ALT-LINE-T");
    assert_eq!(t.screen_lines()[1], "HAT-IS-LON");
    assert_eq!(t.screen_lines()[2], "G");
    assert_eq!(t.screen_lines()[3], "");

    feed(&mut t, "\x1b[?1049l");
    assert!(!t.is_alt());
    // The primary buffer was reflowed while the alternate screen was active.
    assert_eq!(t.screen_lines()[0], "abcdefghijklmnopqrstuvwxyz");
    assert_eq!(t.screen_lines()[1], "");
}

#[test]
fn reflow_respects_small_history_limit() {
    let mut t = Terminal::with_history(2, 5, 3);
    let mut input = String::new();
    for i in 0..20 {
        input.push_str(&format!("L{i:02}\r\n"));
    }
    feed(&mut t, &input);
    assert_eq!(t.history_len(), 3);

    for &(rows, cols) in &[(2usize, 3usize), (2, 8), (5, 2), (1, 12), (2, 5)] {
        t.resize(rows, cols);
        assert!(
            t.history_len() <= 3,
            "history grew to {} at {}x{}",
            t.history_len(),
            rows,
            cols
        );
        assert_eq!(t.rows(), rows);
        assert_eq!(t.cols(), cols);
    }
    let lines = logical_text(&t);
    assert_eq!(
        lines.last().map(String::as_str),
        Some("L19"),
        "tail was {lines:?}"
    );
}

#[test]
fn reflow_resets_scroll_region() {
    let mut t = term(4, 10);
    feed(&mut t, "l0\r\nl1\r\nl2\r\nl3");
    assert_eq!(t.history_len(), 0);

    // Confine scrolling to rows 2..3 and verify a newline at the bottom does
    // not push anything into history.
    feed(&mut t, "\x1b[2;3r\x1b[4;1H\n");
    assert_eq!(t.history_len(), 0);

    // Resizing resets the region to the full screen, even at the same size.
    t.resize(4, 10);
    feed(&mut t, "\x1b[4;1H\n");
    assert_eq!(t.history_len(), 1);
}

// ------------------------------------------------------- property test

struct Lcg(u64);

impl Lcg {
    fn new(seed: u64) -> Lcg {
        Lcg(seed)
    }

    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0
    }

    fn below(&mut self, n: u64) -> usize {
        ((self.next() >> 33) % n) as usize
    }
}

#[test]
fn reflow_property_random_text() {
    let start = Instant::now();
    let mut rng = Lcg::new(0x9e37_79b9_7f4a_7c15);

    for case in 0..200 {
        let init_rows = 4 + rng.below(24);
        let init_cols = 20 + rng.below(100);
        let mut t = Terminal::with_history(init_rows, init_cols, 100_000);

        let nlines = 1 + rng.below(30);
        let mut lines: Vec<String> = Vec::with_capacity(nlines);
        for _ in 0..nlines {
            let len = rng.below(160);
            let mut line = String::new();
            for _ in 0..len {
                let r = rng.below(100);
                if r < 78 {
                    line.push((b' ' + rng.below(95) as u8) as char);
                } else if r < 88 {
                    line.push('中');
                } else if r < 94 {
                    line.push('文');
                } else {
                    line.push('é');
                }
            }
            lines.push(line);
        }
        if let Some(last) = lines.last_mut() {
            if last.is_empty() {
                last.push('.');
            }
        }

        let input = lines.join("\r\n");
        feed(&mut t, &input);

        let mut expected: Vec<String> =
            lines.iter().map(|l| l.trim_end().to_string()).collect();
        while expected.last().is_some_and(|s| s.is_empty()) {
            expected.pop();
        }

        let rows = 1 + rng.below(30);
        let cols = 10 + rng.below(111); // 10..=120
        t.resize(rows, cols);

        let got = logical_text(&t);
        if got != expected {
            panic!(
                "case {case} changed logical text at {rows}x{cols} (initial {init_rows}x{init_cols})"
            );
        }
        assert_eq!(t.rows(), rows, "case {case}");
        assert_eq!(t.cols(), cols, "case {case}");
        // Wide characters stay whole: continuation cells always follow a wide
        // lead cell, a wide lead never sits at the last column without its
        // continuation, and no row exceeds the new width.
        for i in 0..t.history_len() + t.rows() {
            let row = t.row_abs(i).unwrap();
            assert!(row.cells.len() <= cols, "case {case} row {i} too wide");
            for (j, cell) in row.cells.iter().enumerate() {
                if cell.is_continuation() {
                    assert!(
                        j > 0 && UnicodeWidthChar::width(row.cells[j - 1].ch) == Some(2),
                        "case {case} row {i} col {j} has a dangling continuation"
                    );
                } else if UnicodeWidthChar::width(cell.ch) == Some(2) {
                    assert!(
                        j + 1 < row.cells.len() && row.cells[j + 1].is_continuation(),
                        "case {case} row {i} col {j} wide char is split"
                    );
                }
            }
        }
    }

    let elapsed = start.elapsed();
    println!("reflow property test: 200 cases in {elapsed:?}");
}
