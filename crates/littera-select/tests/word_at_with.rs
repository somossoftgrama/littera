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

// --------------------------------------------------------------- word_at_with

#[test]
fn word_at_with_slash_splits_paths() {
    let mut t = term(3, 20);
    feed(&mut t, "/usr/bin/env");
    // '/' is a separator, so the click selects one path component.
    let bin = Selection::word_at_with(&t, p(0, 5), "/").unwrap();
    assert_eq!(bin, linear(p(0, 5), p(0, 7)));
    assert_eq!(bin.text(&t), "bin");
    let env = Selection::word_at_with(&t, p(0, 9), "/").unwrap();
    assert_eq!(env, linear(p(0, 9), p(0, 11)));
    assert_eq!(env.text(&t), "env");
    // word_at keeps its default set, where '/' belongs to the word.
    let whole = Selection::word_at(&t, p(0, 9)).unwrap();
    assert_eq!(whole, linear(p(0, 0), p(0, 11)));
}

#[test]
fn word_at_with_click_on_separator_is_none() {
    let mut t = term(3, 20);
    feed(&mut t, "/usr/bin");
    assert_eq!(Selection::word_at_with(&t, p(0, 0), "/"), None);
    assert_eq!(Selection::word_at_with(&t, p(0, 4), "/"), None);
    // The same separator splits with several characters listed at once.
    let mut t2 = term(3, 20);
    feed(&mut t2, "KEY=value/path");
    let value = Selection::word_at_with(&t2, p(0, 6), "=/").unwrap();
    assert_eq!(value, linear(p(0, 4), p(0, 8)));
    assert_eq!(value.text(&t2), "value");
    let path = Selection::word_at_with(&t2, p(0, 10), "=/").unwrap();
    assert_eq!(path, linear(p(0, 10), p(0, 13)));
    assert_eq!(path.text(&t2), "path");
    assert_eq!(Selection::word_at_with(&t2, p(0, 3), "=/"), None);
    assert_eq!(Selection::word_at_with(&t2, p(0, 9), "=/"), None);
}

#[test]
fn word_at_with_default_set_still_splits_at_signs() {
    let mut t = term(3, 20);
    feed(&mut t, "a.b/c:d");
    // A custom set replaces the default one entirely: with '/' only, the
    // dots and colons stay inside the word.
    let s = Selection::word_at_with(&t, p(0, 0), "/").unwrap();
    assert_eq!(s, linear(p(0, 0), p(0, 2)));
    assert_eq!(s.text(&t), "a.b");
    let c = Selection::word_at_with(&t, p(0, 5), "/").unwrap();
    assert_eq!(c, linear(p(0, 4), p(0, 6)));
    assert_eq!(c.text(&t), "c:d");
}

#[test]
fn word_at_with_empty_escape_chars_takes_non_blank_run() {
    let mut t = term(3, 30);
    feed(&mut t, "a+b ~/.config-x_y:1.0");
    let plus = Selection::word_at_with(&t, p(0, 1), "").unwrap();
    assert_eq!(plus, linear(p(0, 0), p(0, 2)));
    assert_eq!(plus.text(&t), "a+b");
    let cfg = Selection::word_at_with(&t, p(0, 12), "").unwrap();
    assert_eq!(cfg, linear(p(0, 4), p(0, 20)));
    assert_eq!(cfg.text(&t), "~/.config-x_y:1.0");
    // The space still breaks the run even with an empty separator set.
    assert_eq!(Selection::word_at_with(&t, p(0, 3), ""), None);
    // And the '+' that word_at rejects is fair game now.
    let mut t2 = term(3, 10);
    feed(&mut t2, "a+b");
    assert_eq!(Selection::word_at(&t2, p(0, 1)), None);
    assert_eq!(Selection::word_at_with(&t2, p(0, 1), "+"), None);
    let run = Selection::word_at_with(&t2, p(0, 1), "").unwrap();
    assert_eq!(run, linear(p(0, 0), p(0, 2)));
    assert_eq!(run.text(&t2), "a+b");
}

#[test]
fn word_at_with_unicode_escape_chars() {
    let mut t = term(3, 10);
    feed(&mut t, "αβγδ");
    let alpha = Selection::word_at_with(&t, p(0, 0), "β").unwrap();
    assert_eq!(alpha, linear(p(0, 0), p(0, 0)));
    assert_eq!(alpha.text(&t), "α");
    let tail = Selection::word_at_with(&t, p(0, 2), "β").unwrap();
    assert_eq!(tail, linear(p(0, 2), p(0, 3)));
    assert_eq!(tail.text(&t), "γδ");
    assert_eq!(Selection::word_at_with(&t, p(0, 1), "β"), None);
}

#[test]
fn word_at_with_wide_character_and_continuation() {
    let mut t = term(3, 10);
    feed(&mut t, "a 中 b");
    let from_lead = Selection::word_at_with(&t, p(0, 2), "/").unwrap();
    let from_cont = Selection::word_at_with(&t, p(0, 3), "/").unwrap();
    assert_eq!(from_lead, linear(p(0, 2), p(0, 3)));
    assert_eq!(from_cont, linear(p(0, 2), p(0, 3)));
    assert_eq!(from_lead.text(&t), "中");
}

#[test]
fn word_at_with_wide_run_splits_only_at_escapes() {
    let mut t = term(3, 10);
    feed(&mut t, "中文x");
    // Columns: 0='中', 1=continuation, 2='文', 3=continuation, 4='x'.
    let all = Selection::word_at_with(&t, p(0, 3), "").unwrap();
    assert_eq!(all, linear(p(0, 0), p(0, 4)));
    assert_eq!(all.text(&t), "中文x");
    let x = Selection::word_at_with(&t, p(0, 4), "文").unwrap();
    assert_eq!(x, linear(p(0, 4), p(0, 4)));
    assert_eq!(x.text(&t), "x");
    assert_eq!(Selection::word_at_with(&t, p(0, 2), "文"), None);
}

#[test]
fn word_at_with_does_not_cross_rows() {
    let mut t = term(3, 10);
    feed(&mut t, "abc/def\r\ngh/i");
    let first = Selection::word_at_with(&t, p(0, 1), "/").unwrap();
    assert_eq!(first, linear(p(0, 0), p(0, 2)));
    assert_eq!(first.text(&t), "abc");
    let second = Selection::word_at_with(&t, p(1, 3), "/").unwrap();
    assert_eq!(second, linear(p(1, 3), p(1, 3)));
    assert_eq!(second.text(&t), "i");
}

#[test]
fn word_at_with_in_history_uses_absolute_lines() {
    let mut t = term(3, 20);
    feed(
        &mut t,
        "one/two\r\nthree/four\r\nfive/six\r\nseven/eight\r\nnine/ten",
    );
    assert_eq!(t.history_len(), 2);
    let hist = Selection::word_at_with(&t, p(1, 3), "/").unwrap();
    assert_eq!(hist, linear(p(1, 0), p(1, 4)));
    assert_eq!(hist.text(&t), "three");
    let screen = Selection::word_at_with(&t, p(3, 7), "/").unwrap();
    assert_eq!(screen, linear(p(3, 6), p(3, 10)));
    assert_eq!(screen.text(&t), "eight");
}

#[test]
fn word_at_with_out_of_range_or_blank_is_none() {
    let t = term(3, 10);
    assert_eq!(Selection::word_at_with(&t, p(0, 0), ""), None);
    assert_eq!(Selection::word_at_with(&t, p(99, 0), ""), None);
    assert_eq!(Selection::word_at_with(&t, p(0, 999), ""), None);
    let mut t2 = term(3, 10);
    feed(&mut t2, "a b");
    assert_eq!(Selection::word_at_with(&t2, p(0, 1), ""), None);
    assert_eq!(Selection::word_at_with(&t2, p(0, 1), " "), None);
}
