use littera_select::{Point, Selection, SelectionKind};
use littera_vt::Terminal;

fn term(rows: usize, cols: usize) -> Terminal {
    Terminal::with_history(rows, cols, 100)
}

fn feed(t: &mut Terminal, s: &str) {
    t.feed(s.as_bytes());
}

fn p(line: usize, col: usize) -> Point {
    Point { line, col }
}

fn linear(a: Point, b: Point) -> Selection {
    Selection::new(a, b, SelectionKind::Linear)
}

fn block(a: Point, b: Point) -> Selection {
    Selection::new(a, b, SelectionKind::Block)
}

// --------------------------------------------------------------- linear text

#[test]
fn linear_simple_single_line() {
    let mut t = term(3, 20);
    feed(&mut t, "hello world");
    let s = linear(p(0, 0), p(0, 4));
    assert_eq!(s.text(&t), "hello");
}

#[test]
fn linear_single_cell_is_inclusive() {
    let mut t = term(3, 20);
    feed(&mut t, "hello");
    assert_eq!(linear(p(0, 2), p(0, 2)).text(&t), "l");
    assert_eq!(linear(p(0, 4), p(0, 4)).text(&t), "o");
}

#[test]
fn linear_multiple_lines() {
    let mut t = term(4, 20);
    feed(&mut t, "abc\r\ndef\r\nghi");
    assert_eq!(linear(p(0, 1), p(2, 1)).text(&t), "bc\ndef\ngh");
}

#[test]
fn linear_multiple_lines_inclusive_ends() {
    let mut t = term(4, 20);
    feed(&mut t, "abc\r\ndef");
    assert_eq!(linear(p(0, 0), p(1, 2)).text(&t), "abc\ndef");
}

#[test]
fn linear_trims_trailing_blanks_per_line() {
    let mut t = term(3, 12);
    feed(&mut t, "hi   \r\nbye   ");
    assert_eq!(linear(p(0, 0), p(0, 4)).text(&t), "hi");
    assert_eq!(linear(p(0, 0), p(1, 5)).text(&t), "hi\nbye");
}

#[test]
fn linear_negative_or_backwards_returns_empty() {
    let mut t = term(3, 10);
    feed(&mut t, "abc");
    let s = Selection {
        start: p(1, 0),
        end: p(0, 2),
        kind: SelectionKind::Linear,
    };
    assert_eq!(s.text(&t), "");
}

// ------------------------------------------------------------- wide characters

#[test]
fn wide_chars_skip_continuation_cells() {
    let mut t = term(3, 10);
    feed(&mut t, "a中b");
    assert_eq!(linear(p(0, 0), p(0, 3)).text(&t), "a中b");
}

#[test]
fn selection_ending_on_continuation_backs_up() {
    let mut t = term(3, 10);
    feed(&mut t, "a中b");
    assert_eq!(linear(p(0, 0), p(0, 2)).text(&t), "a中");
    assert_eq!(linear(p(0, 1), p(0, 2)).text(&t), "中");
}

#[test]
fn selection_starting_on_continuation_adds_no_text() {
    let mut t = term(3, 10);
    feed(&mut t, "a中b");
    assert_eq!(linear(p(0, 2), p(0, 3)).text(&t), "b");
}

#[test]
fn wide_chars_block_selection() {
    let mut t = term(3, 10);
    feed(&mut t, "a中b\r\nc中文");
    assert_eq!(block(p(0, 0), p(1, 3)).text(&t), "a中b\nc中文");
}

// ------------------------------------------------------------------ soft wrap

#[test]
fn soft_wrap_joins_lines_without_newline() {
    let mut t = term(3, 4);
    feed(&mut t, "abcdefgh");
    assert!(t.grid_row(0).unwrap().wrapped);
    assert!(!t.grid_row(1).unwrap().wrapped);
    assert_eq!(linear(p(0, 0), p(1, 3)).text(&t), "abcdefgh");
}

#[test]
fn soft_wrap_partial_range() {
    let mut t = term(3, 4);
    feed(&mut t, "abcdefgh");
    assert_eq!(linear(p(0, 2), p(1, 1)).text(&t), "cdef");
}

#[test]
fn soft_wrap_three_rows() {
    let mut t = term(4, 4);
    feed(&mut t, "abcdefghijkl");
    assert!(t.grid_row(0).unwrap().wrapped);
    assert!(t.grid_row(1).unwrap().wrapped);
    assert!(!t.grid_row(2).unwrap().wrapped);
    assert_eq!(linear(p(0, 0), p(2, 3)).text(&t), "abcdefghijkl");
}

#[test]
fn hard_newline_keeps_newline() {
    let mut t = term(3, 4);
    feed(&mut t, "abc\r\ndef");
    assert!(!t.grid_row(0).unwrap().wrapped);
    assert_eq!(linear(p(0, 0), p(1, 2)).text(&t), "abc\ndef");
}

// -------------------------------------------------------------------- history

#[test]
fn selection_in_history_only() {
    let mut t = term(3, 10);
    feed(&mut t, "one\r\ntwo\r\nthree\r\nfour\r\nfive");
    assert_eq!(t.history_len(), 2);
    assert_eq!(linear(p(0, 0), p(1, 2)).text(&t), "one\ntwo");
}

#[test]
fn selection_across_history_and_screen() {
    let mut t = term(3, 10);
    feed(&mut t, "one\r\ntwo\r\nthree\r\nfour\r\nfive");
    assert_eq!(linear(p(0, 1), p(3, 1)).text(&t), "ne\ntwo\nthree\nfo");
}

// ---------------------------------------------------------------------- block

#[test]
fn block_rectangle_columns_and_lines() {
    let mut t = term(5, 10);
    feed(&mut t, "abcd\r\nefgh\r\nijkl");
    assert_eq!(block(p(0, 1), p(2, 2)).text(&t), "bc\nfg\njk");
}

#[test]
fn block_reversed_drag_normalizes() {
    let mut t = term(5, 10);
    feed(&mut t, "abcd\r\nefgh\r\nijkl");
    assert_eq!(block(p(2, 2), p(0, 1)).text(&t), "bc\nfg\njk");
}

#[test]
fn block_trims_trailing_blanks() {
    let mut t = term(4, 10);
    feed(&mut t, "ab  \r\ncd  ");
    assert_eq!(block(p(0, 0), p(1, 3)).text(&t), "ab\ncd");
}

#[test]
fn block_ignores_wraps() {
    let mut t = term(4, 4);
    feed(&mut t, "abcdefgh");
    // Row 0 is "abcd", row 1 is "efgh"; the block takes columns 1..=2 of each.
    assert_eq!(block(p(0, 1), p(1, 2)).text(&t), "bc\nfg");
}

// ------------------------------------------------------------------- contains

#[test]
fn contains_linear_edges() {
    let mut t = term(5, 10);
    feed(&mut t, "abc\r\ndef\r\nghi");
    let s = linear(p(0, 1), p(2, 1));
    assert!(!s.contains(p(0, 0), &t));
    assert!(s.contains(p(0, 1), &t));
    assert!(s.contains(p(0, 9), &t));
    assert!(s.contains(p(1, 0), &t));
    assert!(s.contains(p(1, 7), &t));
    assert!(s.contains(p(2, 1), &t));
    assert!(!s.contains(p(2, 2), &t));
    assert!(!s.contains(p(3, 0), &t));
}

#[test]
fn contains_linear_single_line_bounds() {
    let mut t = term(4, 10);
    feed(&mut t, "abc\r\ndef");
    let s = linear(p(0, 1), p(0, 2));
    assert!(!s.contains(p(0, 0), &t));
    assert!(s.contains(p(0, 1), &t));
    assert!(s.contains(p(0, 2), &t));
    assert!(!s.contains(p(0, 3), &t));
    assert!(!s.contains(p(1, 1), &t));
}

#[test]
fn contains_missing_line_is_false() {
    let mut t = term(2, 10);
    feed(&mut t, "abc");
    let s = linear(p(0, 0), p(50, 3));
    assert!(!s.contains(p(51, 0), &t));
    assert!(s.contains(p(0, 0), &t));
}

#[test]
fn contains_block_rectangle() {
    let mut t = term(5, 10);
    feed(&mut t, "abcd\r\nefgh\r\nijkl");
    let s = block(p(0, 1), p(2, 2));
    assert!(s.contains(p(0, 1), &t));
    assert!(s.contains(p(1, 2), &t));
    assert!(s.contains(p(2, 2), &t));
    assert!(!s.contains(p(0, 0), &t));
    assert!(!s.contains(p(1, 3), &t));
    assert!(!s.contains(p(3, 1), &t));
    assert!(!s.contains(p(0, 5), &t));
}

#[test]
fn contains_wrapped_lines_are_contiguous() {
    let mut t = term(3, 4);
    feed(&mut t, "abcdefgh");
    let s = linear(p(0, 2), p(1, 1));
    assert!(!s.contains(p(0, 1), &t));
    assert!(s.contains(p(0, 3), &t));
    assert!(s.contains(p(1, 0), &t));
    assert!(s.contains(p(1, 1), &t));
    assert!(!s.contains(p(1, 2), &t));
}

// -------------------------------------------------------------------- word_at

#[test]
fn word_at_path_with_slashes() {
    let mut t = term(3, 20);
    feed(&mut t, "/usr/bin/env");
    let s = Selection::word_at(&t, p(0, 3)).unwrap();
    assert_eq!(s, linear(p(0, 0), p(0, 11)));
    assert_eq!(s.text(&t), "/usr/bin/env");
}

#[test]
fn word_at_special_chars() {
    let mut t = term(3, 30);
    feed(&mut t, "~/.config-x_y:1.0");
    let s = Selection::word_at(&t, p(0, 5)).unwrap();
    assert_eq!(s, linear(p(0, 0), p(0, 16)));
    assert_eq!(s.text(&t), "~/.config-x_y:1.0");
}

#[test]
fn word_at_stops_at_spaces() {
    let mut t = term(3, 20);
    feed(&mut t, "foo bar baz");
    let s = Selection::word_at(&t, p(0, 5)).unwrap();
    assert_eq!(s, linear(p(0, 4), p(0, 6)));
    assert_eq!(s.text(&t), "bar");
    assert_eq!(Selection::word_at(&t, p(0, 3)), None);
    assert_eq!(Selection::word_at(&t, p(0, 7)), None);
}

#[test]
fn word_at_symbol_returns_none() {
    let mut t = term(3, 10);
    feed(&mut t, "a+b");
    assert_eq!(Selection::word_at(&t, p(0, 1)), None);
    let a = Selection::word_at(&t, p(0, 0)).unwrap();
    assert_eq!(a, linear(p(0, 0), p(0, 0)));
    let b = Selection::word_at(&t, p(0, 2)).unwrap();
    assert_eq!(b, linear(p(0, 2), p(0, 2)));
}

#[test]
fn word_at_on_continuation_cell() {
    let mut t = term(3, 10);
    feed(&mut t, "a 中 b");
    let from_cont = Selection::word_at(&t, p(0, 3)).unwrap();
    let from_lead = Selection::word_at(&t, p(0, 2)).unwrap();
    assert_eq!(from_cont, linear(p(0, 2), p(0, 3)));
    assert_eq!(from_lead, linear(p(0, 2), p(0, 3)));
    assert_eq!(from_cont.text(&t), "中");
}

#[test]
fn word_at_does_not_cross_rows() {
    let mut t = term(3, 10);
    feed(&mut t, "abc\r\ndef");
    let s = Selection::word_at(&t, p(0, 1)).unwrap();
    assert_eq!(s, linear(p(0, 0), p(0, 2)));
    assert_eq!(s.text(&t), "abc");
    let s = Selection::word_at(&t, p(1, 2)).unwrap();
    assert_eq!(s, linear(p(1, 0), p(1, 2)));
    assert_eq!(s.text(&t), "def");
}

#[test]
fn word_at_out_of_range_is_none() {
    let mut t = term(3, 10);
    feed(&mut t, "abc");
    assert_eq!(Selection::word_at(&t, p(99, 0)), None);
    assert_eq!(Selection::word_at(&t, p(0, 999)), None);
}

// -------------------------------------------------------------------- line_at

#[test]
fn line_at_single_row() {
    let mut t = term(4, 10);
    feed(&mut t, "abc\r\ndef");
    let s = Selection::line_at(&t, p(1, 1)).unwrap();
    assert_eq!(s, linear(p(1, 0), p(1, 2)));
    assert_eq!(s.text(&t), "def");
}

#[test]
fn line_at_wrap_two_rows() {
    let mut t = term(4, 4);
    feed(&mut t, "abcdef");
    let s = Selection::line_at(&t, p(0, 1)).unwrap();
    assert_eq!(s, linear(p(0, 0), p(1, 1)));
    assert_eq!(s.text(&t), "abcdef");
    let same = Selection::line_at(&t, p(1, 0)).unwrap();
    assert_eq!(s, same);
}

#[test]
fn line_at_wrap_three_rows() {
    let mut t = term(4, 4);
    feed(&mut t, "abcdefghij");
    let s = Selection::line_at(&t, p(1, 2)).unwrap();
    assert_eq!(s, linear(p(0, 0), p(2, 1)));
    assert_eq!(s.text(&t), "abcdefghij");
    let same = Selection::line_at(&t, p(2, 0)).unwrap();
    assert_eq!(s, same);
}

#[test]
fn line_at_stops_at_hard_newline() {
    let mut t = term(4, 4);
    feed(&mut t, "abcd\r\nefgh");
    let s = Selection::line_at(&t, p(0, 0)).unwrap();
    assert_eq!(s, linear(p(0, 0), p(0, 3)));
    assert_eq!(s.text(&t), "abcd");
}

#[test]
fn line_at_empty_row() {
    let t = term(3, 5);
    let s = Selection::line_at(&t, p(1, 0)).unwrap();
    assert_eq!(s, linear(p(1, 0), p(1, 0)));
    assert_eq!(s.text(&t), "");
    assert_eq!(Selection::line_at(&t, p(99, 0)), None);
}

#[test]
fn line_at_in_history() {
    let mut t = term(3, 10);
    feed(&mut t, "aaa\r\nbbb\r\nccc\r\nddd\r\neee");
    assert_eq!(t.history_len(), 2);
    let hist = Selection::line_at(&t, p(1, 1)).unwrap();
    assert_eq!(hist, linear(p(1, 0), p(1, 2)));
    assert_eq!(hist.text(&t), "bbb");
    let screen = Selection::line_at(&t, p(2, 0)).unwrap();
    assert_eq!(screen, linear(p(2, 0), p(2, 2)));
    assert_eq!(screen.text(&t), "ccc");
}
