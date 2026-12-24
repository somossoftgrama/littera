use littera_hints::{label_for, press, scan, Hint, HintKind, HintPress, DEFAULT_ALPHABET};
use littera_select::Point;
use littera_vt::Terminal;

const ALL: [HintKind; 4] = [HintKind::Url, HintKind::Path, HintKind::Hash, HintKind::Ip];

fn term_with(text: &str, rows: usize, cols: usize) -> Terminal {
    let mut t = Terminal::new(rows, cols);
    t.feed(text.as_bytes());
    t
}

fn scan_default(t: &Terminal, kinds: &[HintKind]) -> Vec<Hint> {
    scan(
        t,
        t.history_len() - t.display_offset(),
        t.rows(),
        DEFAULT_ALPHABET,
        kinds,
    )
}

fn texts(hints: &[Hint]) -> Vec<&str> {
    hints.iter().map(|h| h.text.as_str()).collect()
}

fn fake_hint(label: &str) -> Hint {
    Hint {
        start: Point { line: 0, col: 0 },
        end: Point { line: 0, col: 0 },
        text: String::new(),
        label: label.to_string(),
        kind: HintKind::Url,
    }
}

// ----------------------------------------------------------------- URLs

#[test]
fn url_http_basic() {
    let t = term_with("visit http://example.com now", 3, 60);
    let hints = scan_default(&t, &ALL);
    assert_eq!(hints.len(), 1);
    assert_eq!(hints[0].kind, HintKind::Url);
    assert_eq!(hints[0].text, "http://example.com");
    assert_eq!(hints[0].start, Point { line: 0, col: 6 });
    assert_eq!(hints[0].end, Point { line: 0, col: 23 });
}

#[test]
fn url_https_with_path_and_query() {
    let t = term_with("https://example.com/docs/page?q=1", 3, 60);
    let hints = scan_default(&t, &ALL);
    assert_eq!(texts(&hints), vec!["https://example.com/docs/page?q=1"]);
    assert_eq!(hints[0].kind, HintKind::Url);
}

#[test]
fn url_trims_trailing_punctuation() {
    let t = term_with(
        "(http://a.com/x), https://b.org/y. ftp://c.net/z; http://d.io/w:",
        3,
        90,
    );
    let hints = scan_default(&t, &ALL);
    assert_eq!(
        texts(&hints),
        vec![
            "http://a.com/x",
            "https://b.org/y",
            "ftp://c.net/z",
            "http://d.io/w"
        ]
    );
}

#[test]
fn url_balanced_parentheses_are_kept() {
    let t = term_with("http://en.wikipedia.org/wiki/Foo_(bar)", 3, 60);
    let hints = scan_default(&t, &ALL);
    assert_eq!(texts(&hints), vec!["http://en.wikipedia.org/wiki/Foo_(bar)"]);
}

#[test]
fn url_quotes_and_angle_brackets_are_trimmed() {
    let t = term_with("<http://a.com> \"https://b.com\" 'ftp://c.com'", 3, 70);
    let hints = scan_default(&t, &ALL);
    assert_eq!(
        texts(&hints),
        vec!["http://a.com", "https://b.com", "ftp://c.com"]
    );
}

#[test]
fn url_www_form() {
    let t = term_with("open www.example.org/path.", 3, 60);
    let hints = scan_default(&t, &ALL);
    assert_eq!(texts(&hints), vec!["www.example.org/path"]);
    assert_eq!(hints[0].kind, HintKind::Url);
}

#[test]
fn url_mailto() {
    let t = term_with("mail mailto:user@example.com for info", 3, 60);
    let hints = scan_default(&t, &ALL);
    assert_eq!(texts(&hints), vec!["mailto:user@example.com"]);
}

#[test]
fn url_file_scheme() {
    let t = term_with("see file:///tmp/report.txt", 3, 60);
    let hints = scan_default(&t, &ALL);
    assert_eq!(texts(&hints), vec!["file:///tmp/report.txt"]);
}

#[test]
fn url_brackets_and_braces_are_trimmed() {
    let t = term_with("[http://a.com/x] {https://b.com/y}", 3, 60);
    let hints = scan_default(&t, &ALL);
    assert_eq!(texts(&hints), vec!["http://a.com/x", "https://b.com/y"]);
}

// ----------------------------------------------------------------- paths

#[test]
fn path_absolute() {
    let t = term_with("cat /usr/local/bin/tool", 3, 60);
    let hints = scan_default(&t, &ALL);
    assert_eq!(hints.len(), 1);
    assert_eq!(hints[0].kind, HintKind::Path);
    assert_eq!(hints[0].text, "/usr/local/bin/tool");
    assert_eq!(hints[0].start, Point { line: 0, col: 4 });
    assert_eq!(hints[0].end, Point { line: 0, col: 22 });
}

#[test]
fn path_tilde() {
    let t = term_with("open ~/notes/todo.md", 3, 60);
    let hints = scan_default(&t, &ALL);
    assert_eq!(texts(&hints), vec!["~/notes/todo.md"]);
    assert_eq!(hints[0].kind, HintKind::Path);
}

#[test]
fn path_windows_backslash() {
    let t = term_with("run C:\\Users\\ana\\file.txt", 3, 60);
    let hints = scan_default(&t, &ALL);
    assert_eq!(texts(&hints), vec!["C:\\Users\\ana\\file.txt"]);
    assert_eq!(hints[0].kind, HintKind::Path);
}

#[test]
fn path_windows_forward_slash() {
    let t = term_with("run D:/work/data.csv", 3, 60);
    let hints = scan_default(&t, &ALL);
    assert_eq!(texts(&hints), vec!["D:/work/data.csv"]);
    assert_eq!(hints[0].kind, HintKind::Path);
}

#[test]
fn path_trailing_punctuation() {
    let t = term_with("(see /tmp/file.txt, and ~/dir/x).", 3, 60);
    let hints = scan_default(&t, &ALL);
    assert_eq!(texts(&hints), vec!["/tmp/file.txt", "~/dir/x"]);
}

#[test]
fn path_does_not_capture_urls() {
    let t = term_with("go to http://example.com/a/b/c", 3, 60);
    let hints = scan_default(&t, &[HintKind::Path]);
    assert!(hints.is_empty());
}

#[test]
fn path_requires_content_after_prefix() {
    let t = term_with("slash / and tilde ~/ here", 3, 60);
    let hints = scan_default(&t, &[HintKind::Path]);
    assert!(hints.is_empty());
}

// ----------------------------------------------------------------- hashes

#[test]
fn hash_short_seven_chars() {
    let t = term_with("commit abc1234 done", 3, 60);
    let hints = scan_default(&t, &ALL);
    assert_eq!(hints.len(), 1);
    assert_eq!(hints[0].kind, HintKind::Hash);
    assert_eq!(hints[0].text, "abc1234");
}

#[test]
fn hash_long_forty_chars() {
    let h = "0123456789abcdef0123456789abcdef01234567";
    assert_eq!(h.len(), 40);
    let t = term_with(&format!("sha {h} end"), 3, 60);
    let hints = scan_default(&t, &ALL);
    assert_eq!(texts(&hints), vec![h]);
}

#[test]
fn hash_uppercase_accepted() {
    let t = term_with("id DEADBEEF0123", 3, 60);
    let hints = scan_default(&t, &ALL);
    assert_eq!(texts(&hints), vec!["DEADBEEF0123"]);
}

#[test]
fn hash_all_digits_rejected() {
    let t = term_with("number 1234567890 here", 3, 60);
    let hints = scan_default(&t, &ALL);
    assert!(hints.is_empty());
}

#[test]
fn hash_length_bounds_enforced() {
    let six = "abcdef";
    let long = "0123456789abcdef0123456789abcdef012345678";
    assert_eq!(six.len(), 6);
    assert_eq!(long.len(), 41);
    let t = term_with(&format!("{six} middle {long}"), 3, 70);
    let hints = scan_default(&t, &ALL);
    assert!(hints.is_empty());
}

#[test]
fn hash_needs_non_alphanumeric_separators() {
    let t = term_with("xdeadbeef deadbeefg", 3, 60);
    let hints = scan_default(&t, &ALL);
    assert!(hints.is_empty());
}

// ----------------------------------------------------------------- IPs

#[test]
fn ipv4_plain() {
    let t = term_with("host 192.168.1.10 up", 3, 60);
    let hints = scan_default(&t, &ALL);
    assert_eq!(hints.len(), 1);
    assert_eq!(hints[0].kind, HintKind::Ip);
    assert_eq!(hints[0].text, "192.168.1.10");
    assert_eq!(hints[0].start, Point { line: 0, col: 5 });
    assert_eq!(hints[0].end, Point { line: 0, col: 16 });
}

#[test]
fn ipv4_with_port() {
    let t = term_with("listen 10.0.0.5:8080 now", 3, 60);
    let hints = scan_default(&t, &ALL);
    assert_eq!(texts(&hints), vec!["10.0.0.5:8080"]);
    assert_eq!(hints[0].kind, HintKind::Ip);
}

#[test]
fn ipv4_invalid_octet_999_rejected() {
    let t = term_with("bad 192.168.999.1 addr", 3, 60);
    let hints = scan_default(&t, &ALL);
    assert!(hints.is_empty());
}

#[test]
fn ipv4_invalid_octet_256_rejected() {
    let t = term_with("bad 256.1.1.1 addr", 3, 60);
    let hints = scan_default(&t, &ALL);
    assert!(hints.is_empty());
}

#[test]
fn ipv4_five_octets_rejected() {
    let t = term_with("bad 1.2.3.4.5 addr", 3, 60);
    let hints = scan_default(&t, &ALL);
    assert!(hints.is_empty());
}

// ------------------------------------------------------------ generic

#[test]
fn plain_text_has_no_hints() {
    let t = term_with("just some ordinary words and numbers 42", 3, 60);
    let hints = scan_default(&t, &ALL);
    assert!(hints.is_empty());
}

#[test]
fn kinds_are_respected() {
    let t = term_with(
        "open http://a.com/x /tmp/file deadbeef 10.0.0.1",
        3,
        80,
    );
    let urls = scan_default(&t, &[HintKind::Url]);
    assert_eq!(texts(&urls), vec!["http://a.com/x"]);
    let paths = scan_default(&t, &[HintKind::Path]);
    assert_eq!(texts(&paths), vec!["/tmp/file"]);
    let hashes = scan_default(&t, &[HintKind::Hash]);
    assert_eq!(texts(&hashes), vec!["deadbeef"]);
    let ips = scan_default(&t, &[HintKind::Ip]);
    assert_eq!(texts(&ips), vec!["10.0.0.1"]);
    let combo = scan_default(&t, &[HintKind::Url, HintKind::Ip]);
    assert_eq!(texts(&combo), vec!["http://a.com/x", "10.0.0.1"]);
    assert!(scan_default(&t, &[]).is_empty());
}

#[test]
fn order_is_by_line_then_column() {
    let t = term_with(
        "hash deadbeef /tmp/file http://a.com\r\ndeadbeef1",
        4,
        80,
    );
    let hints = scan_default(&t, &ALL);
    assert_eq!(
        texts(&hints),
        vec!["deadbeef", "/tmp/file", "http://a.com", "deadbeef1"]
    );
    assert_eq!(hints[0].start.line, 0);
    assert_eq!(hints[1].start.line, 0);
    assert_eq!(hints[2].start.line, 0);
    assert_eq!(hints[3].start.line, 1);
    assert!(hints[0].start.col < hints[1].start.col);
    assert!(hints[1].start.col < hints[2].start.col);
}

#[test]
fn scan_window_limits_rows() {
    let t = term_with("http://a.com\r\nhttp://b.com\r\nhttp://c.com", 5, 50);
    let hints = scan(&t, 1, 2, DEFAULT_ALPHABET, &[HintKind::Url]);
    assert_eq!(texts(&hints), vec!["http://b.com", "http://c.com"]);
    assert_eq!(hints[0].start.line, 1);
    assert_eq!(hints[1].start.line, 2);
}

#[test]
fn max_200_hints() {
    let mut text = String::new();
    for row in 0..25 {
        if row > 0 {
            text.push_str("\r\n");
        }
        for col in 0..10 {
            if col > 0 {
                text.push(' ');
            }
            text.push_str("abcdef1");
        }
    }
    let t = term_with(&text, 30, 80);
    let hints = scan_default(&t, &[HintKind::Hash]);
    assert_eq!(hints.len(), 200);
    assert_eq!(hints[0].text, "abcdef1");
    assert_eq!(hints[199].text, "abcdef1");
}

#[test]
fn wide_chars_before_url_have_cell_columns() {
    let t = term_with("中文 http://example.com", 3, 60);
    let hints = scan_default(&t, &[HintKind::Url]);
    assert_eq!(hints.len(), 1);
    assert_eq!(hints[0].text, "http://example.com");
    assert_eq!(hints[0].start, Point { line: 0, col: 5 });
    assert_eq!(hints[0].end, Point { line: 0, col: 22 });
}

#[test]
fn wide_chars_inside_path_end_on_continuation_cell() {
    let t = term_with("/中文/文件", 3, 40);
    let hints = scan_default(&t, &[HintKind::Path]);
    assert_eq!(hints.len(), 1);
    assert_eq!(hints[0].text, "/中文/文件");
    assert_eq!(hints[0].start, Point { line: 0, col: 0 });
    assert_eq!(hints[0].end, Point { line: 0, col: 9 });
}

#[test]
fn span_can_end_at_row_edge() {
    // The URL is exactly 18 chars on an 18-column row.
    let t = term_with("http://example.com", 2, 18);
    let hints = scan_default(&t, &[HintKind::Url]);
    assert_eq!(hints.len(), 1);
    assert_eq!(hints[0].text, "http://example.com");
    assert_eq!(hints[0].start, Point { line: 0, col: 0 });
    assert_eq!(hints[0].end, Point { line: 0, col: 17 });
}

// ------------------------------------------------------------ labels

#[test]
fn label_for_one_and_two_characters() {
    assert_eq!(label_for(0, "ab"), "a");
    assert_eq!(label_for(1, "ab"), "b");
    assert_eq!(label_for(2, "ab"), "ba");
    assert_eq!(label_for(3, "ab"), "bb");
    assert_eq!(label_for(0, DEFAULT_ALPHABET), "j");
    assert_eq!(label_for(16, DEFAULT_ALPHABET), "q");
    assert_eq!(label_for(17, DEFAULT_ALPHABET), "fj");
}

#[test]
fn label_for_empty_alphabet_uses_default() {
    assert_eq!(label_for(0, ""), label_for(0, DEFAULT_ALPHABET));
    assert_eq!(label_for(18, ""), label_for(18, DEFAULT_ALPHABET));
}

#[test]
fn label_for_three_characters_past_n_squared() {
    let l = label_for(4, "ab");
    assert_eq!(l.chars().count(), 3);
    let l2 = label_for(10, "ab");
    assert_eq!(l2.chars().count(), 3);
}

#[test]
fn scan_assigns_labels_in_order() {
    let t = term_with("http://a.com http://b.com http://c.com", 3, 70);
    let hints = scan(&t, 0, 3, "ab", &[HintKind::Url]);
    let labels: Vec<&str> = hints.iter().map(|h| h.label.as_str()).collect();
    assert_eq!(labels, vec!["a", "b", "ba"]);
}

// ------------------------------------------------------------ press

#[test]
fn press_empty_type_pending_all() {
    let hints = vec![fake_hint("a"), fake_hint("b"), fake_hint("ba")];
    assert_eq!(press(&hints, ""), HintPress::Pending(vec![0, 1, 2]));
    assert_eq!(press(&[], ""), HintPress::Pending(vec![]));
}

#[test]
fn press_multiple_matches_pending() {
    let hints = vec![fake_hint("a"), fake_hint("b"), fake_hint("ba")];
    assert_eq!(press(&hints, "b"), HintPress::Pending(vec![1, 2]));
}

#[test]
fn press_single_shorter_typed_pending() {
    let hints = vec![fake_hint("ba")];
    assert_eq!(press(&hints, "b"), HintPress::Pending(vec![0]));
}

#[test]
fn press_exact_label_done() {
    let hints = vec![fake_hint("a"), fake_hint("b"), fake_hint("ba")];
    assert_eq!(press(&hints, "ba"), HintPress::Done(2));
    assert_eq!(press(&hints, "a"), HintPress::Done(0));
}

#[test]
fn press_is_case_insensitive() {
    let hints = vec![fake_hint("AB")];
    assert_eq!(press(&hints, "a"), HintPress::Pending(vec![0]));
    assert_eq!(press(&hints, "Ab"), HintPress::Done(0));
}

#[test]
fn press_no_match_returns_none() {
    let hints = vec![fake_hint("a"), fake_hint("b")];
    assert_eq!(press(&hints, "z"), HintPress::None);
    assert_eq!(press(&hints, "abz"), HintPress::None);
}
