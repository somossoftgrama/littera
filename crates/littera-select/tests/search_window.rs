use littera_select::{Match, Point, find_all, find_in, find_next, find_next_in};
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

/// Terminal with two scrollback lines and three visible ones:
/// 0 "one", 1 "two", 2 "three", 3 "four", 4 "five".
fn scrolled() -> Terminal {
    let mut t = term(3, 10);
    feed(&mut t, "one\r\ntwo\r\nthree\r\nfour\r\nfive");
    assert_eq!(t.history_len(), 2);
    t
}

// -------------------------------------------------------------------- find_in

#[test]
fn find_in_lists_only_the_screen_window() {
    let t = scrolled();
    let hist = t.history_len();
    // Whole buffer: line 0 "one", line 1 "two", line 3 "four".
    assert_eq!(
        find_all(&t, "o", true),
        vec![m(0, 0, 1), m(1, 2, 3), m(3, 1, 2)]
    );
    // Visible rows only.
    assert_eq!(find_in(&t, "o", hist, 3, true), vec![m(3, 1, 2)]);
    // Scrollback only: the first two rows.
    assert_eq!(find_in(&t, "o", 0, 2, true), vec![m(0, 0, 1), m(1, 2, 3)]);
    // A window that straddles history and screen keeps absolute line numbers.
    assert_eq!(find_in(&t, "o", 1, 3, true), vec![m(1, 2, 3), m(3, 1, 2)]);
}

#[test]
fn find_in_single_row_window() {
    let t = scrolled();
    assert_eq!(find_in(&t, "o", 0, 1, true), vec![m(0, 0, 1)]);
    assert_eq!(find_in(&t, "e", 2, 1, true), vec![m(2, 3, 4), m(2, 4, 5)]);
    assert_eq!(find_in(&t, "o", 3, 1, true), vec![m(3, 1, 2)]);
    assert_eq!(find_in(&t, "o", 2, 1, true), vec![]);
}

#[test]
fn find_in_stops_at_window_edges() {
    let mut t = term(4, 20);
    feed(&mut t, "cat\r\ndog\r\ncat\r\ndog");
    assert_eq!(find_in(&t, "cat", 0, 1, true), vec![m(0, 0, 3)]);
    assert_eq!(find_in(&t, "cat", 1, 1, true), vec![]);
    assert_eq!(find_in(&t, "cat", 1, 2, true), vec![m(2, 0, 3)]);
    // Even a wrapped row pair does not let a match cross the window edge.
    let mut w = term(4, 4);
    feed(&mut w, "abcdefgh");
    assert!(w.grid_row(0).unwrap().wrapped);
    assert_eq!(find_in(&w, "ef", 0, 1, true), vec![]);
    assert_eq!(find_in(&w, "ef", 1, 1, true), vec![m(1, 0, 2)]);
}

#[test]
fn find_in_window_past_the_buffer_is_empty() {
    let t = scrolled();
    assert_eq!(find_in(&t, "o", 50, 3, true), vec![]);
    assert_eq!(find_in(&t, "o", 10, 1, true), vec![]);
    assert_eq!(find_in(&t, "o", 2, 0, true), vec![]);
    assert_eq!(find_in(&t, "o", 0, 0, true), vec![]);
    // A window reaching past the last row simply stops there.
    assert_eq!(find_in(&t, "e", 4, 10, true), vec![m(4, 3, 4)]);
    assert_eq!(find_in(&t, "o", 4, 10, true), vec![]);
    // And a huge window over everything equals find_all.
    assert_eq!(find_in(&t, "o", 0, 100, true), find_all(&t, "o", true));
}

#[test]
fn find_in_empty_or_blank_needle_is_empty() {
    let t = scrolled();
    assert_eq!(find_in(&t, "", 0, 5, true), vec![]);
    assert_eq!(find_in(&t, "", 0, 5, false), vec![]);
    assert_eq!(find_in(&t, "   ", 0, 5, true), vec![]);
    assert_eq!(find_in(&t, " \t ", 2, 3, false), vec![]);
}

#[test]
fn find_in_respects_case_sensitivity() {
    let mut t = term(3, 20);
    feed(&mut t, "Foo\r\nfoo\r\nFOO");
    assert_eq!(
        find_in(&t, "foo", 0, 3, false),
        vec![m(0, 0, 3), m(1, 0, 3), m(2, 0, 3)]
    );
    assert_eq!(find_in(&t, "foo", 0, 3, true), vec![m(1, 0, 3)]);
    assert_eq!(find_in(&t, "FOO", 0, 3, true), vec![m(2, 0, 3)]);
    assert_eq!(find_in(&t, "FOO", 2, 1, false), vec![m(2, 0, 3)]);
    assert_eq!(find_in(&t, "foo", 0, 1, false), vec![m(0, 0, 3)]);
    assert_eq!(find_in(&t, "foo", 0, 1, true), vec![]);
}

#[test]
fn find_in_maps_wide_chars_and_clusters_to_columns() {
    let mut t = term(3, 10);
    feed(&mut t, "a中b\r\n中文x\r\nq中");
    assert_eq!(
        find_in(&t, "中", 0, 3, true),
        vec![m(0, 1, 2), m(1, 0, 1), m(2, 1, 2)]
    );
    assert_eq!(find_in(&t, "中", 1, 1, true), vec![m(1, 0, 1)]);
    assert_eq!(find_in(&t, "文x", 1, 1, true), vec![m(1, 2, 5)]);
    assert_eq!(find_in(&t, "x", 0, 1, true), vec![]);
    let mut c = term(3, 10);
    feed(&mut c, "e\u{0301}x\r\ne\u{0301}y");
    assert_eq!(
        find_in(&c, "e\u{0301}", 0, 2, true),
        vec![m(0, 0, 1), m(1, 0, 1)]
    );
    assert_eq!(find_in(&c, "e\u{0301}y", 1, 1, true), vec![m(1, 0, 2)]);
}

#[test]
fn find_in_is_non_overlapping_inside_window() {
    let mut t = term(3, 10);
    feed(&mut t, "aaaa\r\naaaa");
    assert_eq!(find_in(&t, "aa", 0, 1, true), vec![m(0, 0, 2), m(0, 2, 4)]);
    assert_eq!(find_in(&t, "aa", 1, 1, true), vec![m(1, 0, 2), m(1, 2, 4)]);
}

// --------------------------------------------------------------- find_next_in

#[test]
fn find_next_in_forward_and_backward_in_screen_window() {
    let t = scrolled();
    let hist = t.history_len();
    // Window 2..5 = "three", "four", "five"; the only 'o' is in "four".
    assert_eq!(
        find_next_in(&t, "o", p(2, 0), hist, 3, false, true),
        Some(m(3, 1, 2))
    );
    assert_eq!(
        find_next_in(&t, "o", p(4, 0), hist, 3, false, true),
        Some(m(3, 1, 2))
    );
    assert_eq!(
        find_next_in(&t, "o", p(3, 1), hist, 3, true, true),
        Some(m(3, 1, 2))
    );
    // Hits are inclusive on `from`, in both directions.
    assert_eq!(
        find_next_in(&t, "o", p(3, 1), hist, 3, false, true),
        Some(m(3, 1, 2))
    );
    assert_eq!(
        find_next_in(&t, "o", p(3, 2), hist, 3, true, true),
        Some(m(3, 1, 2))
    );
}

#[test]
fn find_next_in_wraps_inside_the_window_both_ways() {
    let t = scrolled();
    let hist = t.history_len();
    // 'e' hits in the window: (2,3), (2,4) in "three" and (4,3) in "five".
    assert_eq!(
        find_next_in(&t, "e", p(2, 0), hist, 3, false, true),
        Some(m(2, 3, 4))
    );
    assert_eq!(
        find_next_in(&t, "e", p(2, 5), hist, 3, false, true),
        Some(m(4, 3, 4))
    );
    assert_eq!(
        find_next_in(&t, "e", p(4, 4), hist, 3, false, true),
        Some(m(2, 3, 4))
    );
    assert_eq!(
        find_next_in(&t, "e", p(4, 2), hist, 3, true, true),
        Some(m(2, 4, 5))
    );
    assert_eq!(
        find_next_in(&t, "e", p(2, 3), hist, 3, true, true),
        Some(m(2, 3, 4))
    );
    // Backward from the top of the window wraps to its last hit, not to an
    // 'e' in scrollback, which find_next over the whole buffer would return.
    assert_eq!(
        find_next_in(&t, "e", p(2, 0), hist, 3, true, true),
        Some(m(4, 3, 4))
    );
    assert_eq!(find_next(&t, "e", p(2, 0), true, true), Some(m(0, 2, 3)));
}

#[test]
fn find_next_in_clamps_from_outside_the_window() {
    let t = scrolled();
    let hist = t.history_len();
    // 'e' in the window: (2,3), (2,4), (4,3).
    // From above the window: forward lands on the first hit, backward wraps
    // to the last one.
    assert_eq!(
        find_next_in(&t, "e", p(0, 0), hist, 3, false, true),
        Some(m(2, 3, 4))
    );
    assert_eq!(
        find_next_in(&t, "e", p(0, 0), hist, 3, true, true),
        Some(m(4, 3, 4))
    );
    // From below the window the same clamp applies.
    assert_eq!(
        find_next_in(&t, "e", p(99, 99), hist, 3, false, true),
        Some(m(2, 3, 4))
    );
    assert_eq!(
        find_next_in(&t, "e", p(99, 99), hist, 3, true, true),
        Some(m(4, 3, 4))
    );
    // A single hit window always returns that hit.
    assert_eq!(
        find_next_in(&t, "o", p(0, 0), hist, 3, true, true),
        Some(m(3, 1, 2))
    );
}

#[test]
fn find_next_in_works_in_a_history_window() {
    let t = scrolled();
    // Window 0..2 = "one", "two"; hits: (0,0), (1,2).
    assert_eq!(
        find_next_in(&t, "o", p(0, 0), 0, 2, false, true),
        Some(m(0, 0, 1))
    );
    assert_eq!(
        find_next_in(&t, "o", p(0, 1), 0, 2, false, true),
        Some(m(1, 2, 3))
    );
    assert_eq!(
        find_next_in(&t, "o", p(1, 3), 0, 2, false, true),
        Some(m(0, 0, 1))
    );
    assert_eq!(
        find_next_in(&t, "o", p(0, 0), 0, 2, true, true),
        Some(m(0, 0, 1))
    );
    assert_eq!(
        find_next_in(&t, "o", p(1, 2), 0, 2, true, true),
        Some(m(1, 2, 3))
    );
    // The 'o' in the live screen is never visited from this window.
    assert_eq!(
        find_next_in(&t, "o", p(3, 0), 0, 2, false, true),
        Some(m(0, 0, 1))
    );
    assert_eq!(
        find_next_in(&t, "o", p(3, 0), 0, 2, true, true),
        Some(m(1, 2, 3))
    );
}

#[test]
fn find_next_in_returns_none_when_window_has_no_hits() {
    let t = scrolled();
    let hist = t.history_len();
    assert_eq!(find_next_in(&t, "zzz", p(2, 0), hist, 3, false, true), None);
    assert_eq!(find_next_in(&t, "zzz", p(2, 0), hist, 3, true, true), None);
    // "one" only exists in scrollback, outside the visible window.
    assert_eq!(find_next_in(&t, "one", p(2, 0), hist, 3, false, true), None);
    assert_eq!(find_next_in(&t, "one", p(2, 0), hist, 3, true, true), None);
    // Empty window, window past the end, empty and blank needles.
    assert_eq!(find_next_in(&t, "o", p(2, 0), hist, 0, false, true), None);
    assert_eq!(find_next_in(&t, "o", p(2, 0), 50, 3, false, true), None);
    assert_eq!(find_next_in(&t, "", p(2, 0), hist, 3, false, true), None);
    assert_eq!(find_next_in(&t, "  ", p(2, 0), hist, 3, true, false), None);
}

#[test]
fn find_next_in_respects_case_sensitivity() {
    let mut t = term(3, 20);
    feed(&mut t, "Foo\r\nfoo\r\nFOO");
    assert_eq!(
        find_next_in(&t, "foo", p(0, 0), 0, 3, false, false),
        Some(m(0, 0, 3))
    );
    assert_eq!(
        find_next_in(&t, "foo", p(0, 0), 0, 3, false, true),
        Some(m(1, 0, 3))
    );
    assert_eq!(
        find_next_in(&t, "foo", p(0, 1), 0, 3, false, false),
        Some(m(1, 0, 3))
    );
    assert_eq!(
        find_next_in(&t, "foo", p(1, 1), 0, 3, false, true),
        Some(m(1, 0, 3))
    );
    assert_eq!(
        find_next_in(&t, "foo", p(0, 0), 0, 3, true, true),
        Some(m(1, 0, 3))
    );
    assert_eq!(
        find_next_in(&t, "FOO", p(2, 1), 0, 3, false, false),
        Some(m(0, 0, 3))
    );
    // Case sensitivity keeps the window restriction.
    assert_eq!(
        find_next_in(&t, "foo", p(0, 0), 0, 1, true, false),
        Some(m(0, 0, 3))
    );
    assert_eq!(find_next_in(&t, "foo", p(0, 0), 0, 1, true, true), None);
}

#[test]
fn find_next_in_matches_wide_needles_inside_window() {
    let mut t = term(3, 10);
    feed(&mut t, "a中中b\r\nx中y\r\n中文");
    // Window 0..2: "a中中b" and "x中y".
    assert_eq!(
        find_next_in(&t, "中中", p(0, 0), 0, 2, false, true),
        Some(m(0, 1, 4))
    );
    assert_eq!(
        find_next_in(&t, "中", p(0, 2), 0, 2, false, true),
        Some(m(0, 3, 4))
    );
    assert_eq!(
        find_next_in(&t, "中", p(0, 3), 0, 2, false, true),
        Some(m(0, 3, 4))
    );
    assert_eq!(
        find_next_in(&t, "中", p(0, 4), 0, 2, false, true),
        Some(m(1, 1, 2))
    );
    // Backward from the bottom wraps within the window, not to the screen.
    assert_eq!(
        find_next_in(&t, "中", p(2, 3), 0, 2, true, true),
        Some(m(1, 1, 2))
    );
    // "中文" only lives on row 2, so each window either finds it or sees
    // nothing at all.
    assert_eq!(
        find_next_in(&t, "中文", p(0, 0), 2, 1, false, true),
        Some(m(2, 0, 3))
    );
    assert_eq!(find_next_in(&t, "中文", p(0, 0), 0, 2, false, true), None);
    assert_eq!(
        find_next_in(&t, "中中", p(0, 0), 0, 1, false, true),
        Some(m(0, 1, 4))
    );
    // A one-row window starting at row 1 only sees "x中y".
    assert_eq!(find_next_in(&t, "中中", p(0, 0), 1, 1, false, true), None);
}
