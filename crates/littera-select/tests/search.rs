use littera_select::{Match, Point, find_all, find_next};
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

fn m(line: usize, start: usize, end: usize) -> Match {
    Match { line, start, end }
}

// ------------------------------------------------------------------- find_all

#[test]
fn find_all_multiple_matches_per_line() {
    let mut t = term(3, 30);
    feed(&mut t, "foo bar foo foo");
    assert_eq!(
        find_all(&t, "foo", true),
        vec![m(0, 0, 3), m(0, 8, 11), m(0, 12, 15)]
    );
}

#[test]
fn find_all_matches_on_several_lines() {
    let mut t = term(4, 20);
    feed(&mut t, "cat\r\ndog cat\r\ncat");
    assert_eq!(
        find_all(&t, "cat", true),
        vec![m(0, 0, 3), m(1, 4, 7), m(2, 0, 3)]
    );
}

#[test]
fn find_all_empty_needle_returns_nothing() {
    let mut t = term(3, 20);
    feed(&mut t, "foo bar");
    assert_eq!(find_all(&t, "", true), vec![]);
    assert_eq!(find_all(&t, "", false), vec![]);
}

#[test]
fn find_all_whitespace_only_needle_returns_nothing() {
    let mut t = term(3, 20);
    feed(&mut t, "foo bar");
    assert_eq!(find_all(&t, "   ", true), vec![]);
    assert_eq!(find_all(&t, " \t ", false), vec![]);
}

#[test]
fn find_all_no_match() {
    let mut t = term(3, 20);
    feed(&mut t, "foo bar");
    assert_eq!(find_all(&t, "baz", true), vec![]);
}

#[test]
fn find_all_case_sensitive() {
    let mut t = term(3, 20);
    feed(&mut t, "Foo foo FOO");
    assert_eq!(find_all(&t, "foo", true), vec![m(0, 4, 7)]);
}

#[test]
fn find_all_case_insensitive() {
    let mut t = term(3, 20);
    feed(&mut t, "Foo foo FOO");
    assert_eq!(
        find_all(&t, "foo", false),
        vec![m(0, 0, 3), m(0, 4, 7), m(0, 8, 11)]
    );
}

#[test]
fn find_all_case_insensitive_needle_uppercase() {
    let mut t = term(3, 20);
    feed(&mut t, "Foo foo FOO");
    assert_eq!(
        find_all(&t, "FOO", false),
        vec![m(0, 0, 3), m(0, 4, 7), m(0, 8, 11)]
    );
    assert_eq!(find_all(&t, "FOO", true), vec![m(0, 8, 11)]);
}

#[test]
fn find_all_does_not_cross_hard_lines() {
    let mut t = term(3, 20);
    feed(&mut t, "ab\r\ncd");
    assert_eq!(find_all(&t, "bc", true), vec![]);
    assert_eq!(find_all(&t, "cd", true), vec![m(1, 0, 2)]);
}

#[test]
fn find_all_does_not_cross_soft_wrap() {
    let mut t = term(4, 4);
    feed(&mut t, "abcdefgh");
    assert!(t.grid_row(0).unwrap().wrapped);
    // "de" straddles the wrapped boundary, so it is not a hit.
    assert_eq!(find_all(&t, "de", true), vec![]);
    // Each half is found on its own row.
    assert_eq!(find_all(&t, "abcd", true), vec![m(0, 0, 4)]);
    assert_eq!(find_all(&t, "ef", true), vec![m(1, 0, 2)]);
}

#[test]
fn find_all_uses_absolute_lines_with_history() {
    let mut t = term(3, 10);
    feed(&mut t, "alpha\r\nbeta\r\ngamma\r\ndelta\r\neps");
    assert_eq!(t.history_len(), 2);
    assert_eq!(
        find_all(&t, "a", true),
        vec![
            m(0, 0, 1),
            m(0, 4, 5),
            m(1, 3, 4),
            m(2, 1, 2),
            m(2, 4, 5),
            m(3, 4, 5)
        ]
    );
}

#[test]
fn find_all_in_history_and_screen_case_insensitive() {
    let mut t = term(3, 10);
    feed(&mut t, "One\r\nTWO\r\nthree\r\nfour\r\nfive");
    assert_eq!(t.history_len(), 2);
    assert_eq!(
        find_all(&t, "o", false),
        vec![m(0, 0, 1), m(1, 2, 3), m(3, 1, 2)]
    );
}

#[test]
fn find_all_wide_chars_map_to_columns() {
    let mut t = term(3, 10);
    feed(&mut t, "a中b中");
    // Columns: 0='a', 1='中', 2=continuation, 3='b', 4='中', 5=continuation.
    assert_eq!(find_all(&t, "中", true), vec![m(0, 1, 2), m(0, 4, 5)]);
}

#[test]
fn find_all_wide_needle_spans_columns() {
    let mut t = term(3, 10);
    feed(&mut t, "a中b");
    assert_eq!(find_all(&t, "中b", true), vec![m(0, 1, 4)]);
    assert_eq!(find_all(&t, "a中", true), vec![m(0, 0, 2)]);
}

#[test]
fn find_all_after_wide_char_columns() {
    let mut t = term(3, 10);
    feed(&mut t, "中文x");
    // Columns: 0='中', 1=cont, 2='文', 3=cont, 4='x'.
    assert_eq!(find_all(&t, "x", true), vec![m(0, 4, 5)]);
    assert_eq!(find_all(&t, "文x", true), vec![m(0, 2, 5)]);
}

#[test]
fn find_all_with_combining_cluster() {
    let mut t = term(3, 10);
    feed(&mut t, "e\u{0301}x");
    // The cluster is one cell holding a multi-byte string.
    assert_eq!(find_all(&t, "e\u{0301}", true), vec![m(0, 0, 1)]);
    assert_eq!(find_all(&t, "x", true), vec![m(0, 1, 2)]);
    assert_eq!(find_all(&t, "e\u{0301}x", true), vec![m(0, 0, 2)]);
}

#[test]
fn find_all_is_non_overlapping() {
    let mut t = term(3, 20);
    feed(&mut t, "aaaa");
    assert_eq!(find_all(&t, "aa", true), vec![m(0, 0, 2), m(0, 2, 4)]);
}

// ------------------------------------------------------------------ find_next

#[test]
fn find_next_forward_finds_next_match() {
    let mut t = term(3, 20);
    feed(&mut t, "foo bar foo");
    assert_eq!(
        find_next(&t, "foo", p(0, 4), false, true),
        Some(m(0, 8, 11))
    );
}

#[test]
fn find_next_forward_returns_match_exactly_at_from() {
    let mut t = term(3, 20);
    feed(&mut t, "foo bar foo");
    assert_eq!(
        find_next(&t, "foo", p(0, 8), false, true),
        Some(m(0, 8, 11))
    );
    assert_eq!(find_next(&t, "foo", p(0, 0), false, true), Some(m(0, 0, 3)));
}

#[test]
fn find_next_forward_wraps_to_start() {
    let mut t = term(3, 20);
    feed(&mut t, "foo bar foo");
    assert_eq!(find_next(&t, "foo", p(0, 9), false, true), Some(m(0, 0, 3)));
    assert_eq!(find_next(&t, "foo", p(2, 0), false, true), Some(m(0, 0, 3)));
}

#[test]
fn find_next_forward_across_lines() {
    let mut t = term(4, 20);
    feed(&mut t, "aaa\r\nbbb\r\nccc");
    assert_eq!(find_next(&t, "ccc", p(0, 0), false, true), Some(m(2, 0, 3)));
    assert_eq!(find_next(&t, "bbb", p(0, 1), false, true), Some(m(1, 0, 3)));
}

#[test]
fn find_next_backward_finds_previous_match() {
    let mut t = term(3, 20);
    feed(&mut t, "foo bar foo");
    assert_eq!(find_next(&t, "foo", p(0, 9), true, true), Some(m(0, 8, 11)));
    assert_eq!(find_next(&t, "foo", p(0, 7), true, true), Some(m(0, 0, 3)));
}

#[test]
fn find_next_backward_returns_match_exactly_at_from() {
    let mut t = term(3, 20);
    feed(&mut t, "foo bar foo");
    assert_eq!(find_next(&t, "foo", p(0, 8), true, true), Some(m(0, 8, 11)));
    assert_eq!(find_next(&t, "foo", p(0, 0), true, true), Some(m(0, 0, 3)));
}

#[test]
fn find_next_backward_wraps_to_end() {
    let mut t = term(3, 20);
    feed(&mut t, "foo bar foo");
    assert_eq!(find_next(&t, "bar", p(0, 0), true, true), Some(m(0, 4, 7)));
    let mut t2 = term(4, 20);
    feed(&mut t2, "aaa\r\nbbb\r\nccc");
    assert_eq!(find_next(&t2, "bbb", p(0, 0), true, true), Some(m(1, 0, 3)));
}

#[test]
fn find_next_backward_across_lines() {
    let mut t = term(4, 20);
    feed(&mut t, "aaa\r\nbbb\r\nccc");
    assert_eq!(find_next(&t, "aaa", p(2, 0), true, true), Some(m(0, 0, 3)));
}

#[test]
fn find_next_no_match_returns_none() {
    let mut t = term(3, 20);
    feed(&mut t, "foo bar");
    assert_eq!(find_next(&t, "zzz", p(0, 0), false, true), None);
    assert_eq!(find_next(&t, "zzz", p(0, 0), true, true), None);
}

#[test]
fn find_next_empty_needle_returns_none() {
    let mut t = term(3, 20);
    feed(&mut t, "foo bar");
    assert_eq!(find_next(&t, "", p(0, 0), false, true), None);
    assert_eq!(find_next(&t, "  ", p(0, 0), true, false), None);
}

#[test]
fn find_next_respects_case_sensitivity() {
    let mut t = term(3, 20);
    feed(&mut t, "Foo foo FOO");
    assert_eq!(
        find_next(&t, "FOO", p(0, 0), false, true),
        Some(m(0, 8, 11))
    );
    assert_eq!(
        find_next(&t, "FOO", p(0, 0), false, false),
        Some(m(0, 0, 3))
    );
    assert_eq!(
        find_next(&t, "foo", p(0, 5), false, false),
        Some(m(0, 8, 11))
    );
    assert_eq!(find_next(&t, "foo", p(0, 5), false, true), Some(m(0, 4, 7)));
}

#[test]
fn find_next_uses_absolute_lines_with_history() {
    let mut t = term(3, 10);
    feed(&mut t, "three\r\ntwo\r\none\r\nfour\r\nfive");
    // History: line 0 = "three", line 1 = "two"; screen: 2 = "one",
    // 3 = "four", 4 = "five".
    assert_eq!(t.history_len(), 2);
    assert_eq!(find_next(&t, "o", p(0, 0), false, true), Some(m(1, 2, 3)));
    assert_eq!(find_next(&t, "o", p(2, 1), false, true), Some(m(3, 1, 2)));
    assert_eq!(find_next(&t, "o", p(3, 1), false, true), Some(m(3, 1, 2)));
    assert_eq!(find_next(&t, "o", p(3, 2), false, true), Some(m(1, 2, 3)));
    assert_eq!(
        find_next(&t, "three", p(0, 0), true, true),
        Some(m(0, 0, 5))
    );
    assert_eq!(
        find_next(&t, "three", p(4, 4), true, true),
        Some(m(0, 0, 5))
    );
    assert_eq!(find_next(&t, "four", p(0, 0), true, true), Some(m(3, 0, 4)));
    assert_eq!(
        find_next(&t, "four", p(0, 0), false, true),
        Some(m(3, 0, 4))
    );
}
