use littera_input::{Key, Mods};
use littera_select::{Point, Selection, SelectionKind};
use littera_vi::{SelectionMode, ViAction, ViMode};
use littera_vt::Terminal;

const NONE: Mods = Mods::NONE;
const SHIFT: Mods = Mods {
    shift: true,
    ..Mods::NONE
};
const CTRL: Mods = Mods {
    ctrl: true,
    ..Mods::NONE
};

fn mk(rows: usize, cols: usize, lines: &[&str]) -> Terminal {
    let mut t = Terminal::with_history(rows, cols, 1000);
    for line in lines {
        t.feed(line.as_bytes());
        t.feed(b"\r\n");
    }
    t
}

fn vi_at(term: &mut Terminal, row: usize, col: usize) -> ViMode {
    term.cursor.row = row;
    term.cursor.col = col;
    let mut vi = ViMode::new();
    vi.enter(term);
    vi
}

fn press(vi: &mut ViMode, ch: char, term: &Terminal) -> ViAction {
    vi.key(Key::Char(ch), NONE, term)
}

fn pos(vi: &ViMode) -> Point {
    vi.cursor().expect("vi cursor")
}

#[test]
fn enter_uses_terminal_cursor_in_scrollback_space() {
    let mut t = mk(3, 10, &["line0", "line1", "line2", "line3", "line4"]);
    assert_eq!(t.history_len(), 3);
    let mut vi = ViMode::new();
    t.cursor.row = 1;
    t.cursor.col = 2;
    vi.enter(&t);
    assert!(vi.active());
    assert_eq!(pos(&vi), Point { line: 4, col: 2 });
}

#[test]
fn enter_without_history_is_viewport_row() {
    let mut t = mk(3, 10, &["abc"]);
    let vi = vi_at(&mut t, 0, 3);
    assert_eq!(pos(&vi), Point { line: 0, col: 3 });
}

#[test]
fn exit_clears_cursor_and_selection() {
    let mut t = mk(3, 10, &["abc"]);
    let mut vi = vi_at(&mut t, 0, 1);
    press(&mut vi, 'v', &t);
    assert!(vi.selection().is_some());
    vi.exit();
    assert!(!vi.active());
    assert!(vi.cursor().is_none());
    assert!(vi.selection().is_none());
    assert!(vi.selection_mode().is_none());
}

#[test]
fn inactive_keys_do_nothing() {
    let t = mk(3, 10, &["abc"]);
    let mut vi = ViMode::new();
    assert_eq!(vi.key(Key::Char('j'), NONE, &t), ViAction::None);
    assert_eq!(vi.key(Key::Escape, NONE, &t), ViAction::None);
    assert!(!vi.active());
}

#[test]
fn h_and_l_move_and_clamp_to_columns() {
    let mut t = mk(2, 5, &["abcdef"]);
    let mut vi = vi_at(&mut t, 0, 0);
    press(&mut vi, 'h', &t);
    assert_eq!(pos(&vi).col, 0);
    for _ in 0..10 {
        press(&mut vi, 'l', &t);
    }
    assert_eq!(pos(&vi).col, 4);
    press(&mut vi, 'h', &t);
    assert_eq!(pos(&vi).col, 3);
}

#[test]
fn j_and_k_move_and_clamp_to_buffer() {
    let mut t = mk(3, 10, &["a", "b", "c", "d"]);
    let hist = t.history_len();
    let total = hist + t.rows();
    let mut vi = vi_at(&mut t, 0, 0);
    for _ in 0..20 {
        press(&mut vi, 'k', &t);
    }
    assert_eq!(pos(&vi).line, 0);
    for _ in 0..50 {
        press(&mut vi, 'j', &t);
    }
    assert_eq!(pos(&vi).line, total - 1);
}

#[test]
fn arrow_keys_move_like_hjkl() {
    let mut t = mk(3, 10, &["abc", "def"]);
    let mut vi = vi_at(&mut t, 0, 0);
    assert_eq!(vi.key(Key::Right, NONE, &t), ViAction::None);
    assert_eq!(pos(&vi), Point { line: 0, col: 1 });
    assert_eq!(vi.key(Key::Down, NONE, &t), ViAction::None);
    assert_eq!(pos(&vi).line, 1);
    assert_eq!(vi.key(Key::Left, NONE, &t), ViAction::None);
    assert_eq!(pos(&vi).col, 0);
    assert_eq!(vi.key(Key::Up, NONE, &t), ViAction::None);
    assert_eq!(pos(&vi).line, 0);
}

#[test]
fn w_moves_one_word_at_a_time_over_punctuation() {
    let mut t = mk(2, 20, &["foo.bar baz"]);
    let mut vi = vi_at(&mut t, 0, 0);
    press(&mut vi, 'w', &t);
    assert_eq!(pos(&vi).col, 3);
    press(&mut vi, 'w', &t);
    assert_eq!(pos(&vi).col, 4);
    press(&mut vi, 'w', &t);
    assert_eq!(pos(&vi).col, 8);
}

#[test]
fn w_crosses_into_the_next_line() {
    let mut t = mk(3, 10, &["abc", "def"]);
    let mut vi = vi_at(&mut t, 0, 0);
    press(&mut vi, 'w', &t);
    assert_eq!(pos(&vi), Point { line: 1, col: 0 });
}

#[test]
fn b_moves_to_previous_word_start() {
    let mut t = mk(2, 20, &["foo.bar baz"]);
    let mut vi = vi_at(&mut t, 0, 8);
    press(&mut vi, 'b', &t);
    assert_eq!(pos(&vi).col, 4);
    press(&mut vi, 'b', &t);
    assert_eq!(pos(&vi).col, 3);
    press(&mut vi, 'b', &t);
    assert_eq!(pos(&vi).col, 0);
}

#[test]
fn b_from_line_start_crosses_to_previous_line() {
    let mut t = mk(3, 10, &["abc", "def"]);
    let mut vi = vi_at(&mut t, 1, 0);
    press(&mut vi, 'b', &t);
    assert_eq!(pos(&vi), Point { line: 0, col: 0 });
}

#[test]
fn e_moves_to_word_end() {
    let mut t = mk(2, 20, &["foo.bar baz"]);
    let mut vi = vi_at(&mut t, 0, 0);
    press(&mut vi, 'e', &t);
    assert_eq!(pos(&vi).col, 2);
    let mut vi = vi_at(&mut t, 0, 4);
    press(&mut vi, 'e', &t);
    assert_eq!(pos(&vi).col, 6);
}

#[test]
fn e_skips_whitespace_to_next_word_end() {
    let mut t = mk(2, 20, &["foo, bar!"]);
    let mut vi = vi_at(&mut t, 0, 2);
    press(&mut vi, 'e', &t);
    assert_eq!(pos(&vi).col, 3);
    press(&mut vi, 'e', &t);
    assert_eq!(pos(&vi).col, 7);
}

#[test]
fn words_do_not_leave_the_buffer() {
    let mut t = mk(2, 5, &["ab"]);
    let mut vi = vi_at(&mut t, 0, 0);
    for _ in 0..10 {
        press(&mut vi, 'w', &t);
    }
    assert!(pos(&vi).line < t.history_len() + t.rows());
    assert!(pos(&vi).col < t.cols());
    for _ in 0..10 {
        press(&mut vi, 'b', &t);
    }
    assert_eq!(pos(&vi).col, 0);
}

#[test]
fn zero_moves_to_column_zero() {
    let mut t = mk(2, 12, &["  hello  "]);
    let mut vi = vi_at(&mut t, 0, 8);
    press(&mut vi, '0', &t);
    assert_eq!(pos(&vi).col, 0);
}

#[test]
fn caret_moves_to_first_non_blank() {
    let mut t = mk(2, 12, &["  hello  "]);
    let mut vi = vi_at(&mut t, 0, 7);
    press(&mut vi, '^', &t);
    assert_eq!(pos(&vi).col, 2);
}

#[test]
fn caret_on_blank_line_goes_to_zero() {
    let mut t = mk(2, 12, &["", ""]);
    let mut vi = vi_at(&mut t, 1, 6);
    press(&mut vi, '^', &t);
    assert_eq!(pos(&vi).col, 0);
}

#[test]
fn dollar_moves_to_last_content_cell() {
    let mut t = mk(2, 12, &["  hello  "]);
    let mut vi = vi_at(&mut t, 0, 0);
    press(&mut vi, '$', &t);
    assert_eq!(pos(&vi).col, 6);
    let mut blank = mk(2, 12, &[""]);
    let mut vi = vi_at(&mut blank, 0, 5);
    press(&mut vi, '$', &blank);
    assert_eq!(pos(&vi).col, 0);
}

#[test]
fn gg_goes_to_first_line_of_buffer() {
    let mut t = mk(3, 10, &["l0", "l1", "l2", "l3", "l4"]);
    let mut vi = vi_at(&mut t, 2, 1);
    assert_eq!(press(&mut vi, 'g', &t), ViAction::None);
    assert_eq!(pos(&vi).line, 5);
    assert_eq!(press(&mut vi, 'g', &t), ViAction::None);
    assert_eq!(pos(&vi), Point { line: 0, col: 1 });
}

#[test]
fn pending_g_is_cleared_by_another_key() {
    let mut t = mk(3, 10, &["l0", "l1", "l2", "l3", "l4"]);
    let mut vi = vi_at(&mut t, 2, 0);
    press(&mut vi, 'g', &t);
    press(&mut vi, 'l', &t);
    assert_eq!(pos(&vi).line, 5);
    press(&mut vi, 'g', &t);
    assert_eq!(pos(&vi).line, 5);
}

#[test]
fn capital_g_goes_to_last_line_with_content_with_history() {
    let mut t = mk(3, 10, &["l0", "l1", "l2", "l3", "l4"]);
    assert_eq!(t.history_len(), 3);
    let mut vi = vi_at(&mut t, 2, 0);
    press(&mut vi, 'G', &t);
    assert_eq!(pos(&vi).line, 4);
}

#[test]
fn g_without_history_goes_to_last_visible_row() {
    let mut t = mk(3, 10, &["abc"]);
    assert_eq!(t.history_len(), 0);
    let mut vi = vi_at(&mut t, 0, 0);
    press(&mut vi, 'G', &t);
    assert_eq!(pos(&vi).line, 2);
}

#[test]
fn h_m_l_use_the_visible_rows_with_history() {
    let mut t = mk(3, 10, &["l0", "l1", "l2", "l3", "l4"]);
    let mut vi = vi_at(&mut t, 2, 0);
    press(&mut vi, 'H', &t);
    assert_eq!(pos(&vi).line, 3);
    press(&mut vi, 'M', &t);
    assert_eq!(pos(&vi).line, 4);
    press(&mut vi, 'L', &t);
    assert_eq!(pos(&vi).line, 5);
}

#[test]
fn ctrl_u_and_ctrl_d_move_half_a_page() {
    let mut t = mk(5, 10, &["l0", "l1", "l2", "l3", "l4", "l5", "l6", "l7"]);
    let hist = t.history_len();
    assert_eq!(hist, 4);
    let mut vi = vi_at(&mut t, 4, 0);
    assert_eq!(pos(&vi).line, 8);
    assert_eq!(vi.key(Key::Char('u'), CTRL, &t), ViAction::None);
    assert_eq!(pos(&vi).line, 6);
    assert_eq!(vi.key(Key::Char('u'), CTRL, &t), ViAction::None);
    assert_eq!(pos(&vi).line, 4);
    assert_eq!(vi.key(Key::Char('d'), CTRL, &t), ViAction::None);
    assert_eq!(pos(&vi).line, 6);
}

#[test]
fn page_up_and_down_move_a_full_page() {
    let mut t = mk(5, 10, &["l0", "l1", "l2", "l3", "l4", "l5", "l6", "l7"]);
    let mut vi = vi_at(&mut t, 4, 0);
    assert_eq!(vi.key(Key::PageUp, NONE, &t), ViAction::None);
    assert_eq!(pos(&vi).line, 3);
    assert_eq!(vi.key(Key::PageUp, NONE, &t), ViAction::None);
    assert_eq!(pos(&vi).line, 0);
    assert_eq!(vi.key(Key::PageDown, NONE, &t), ViAction::None);
    assert_eq!(pos(&vi).line, 5);
}

#[test]
fn percent_matches_parentheses_forward_and_backward() {
    let mut t = mk(2, 20, &["a (b [c] d) e"]);
    let mut vi = vi_at(&mut t, 0, 2);
    press(&mut vi, '%', &t);
    assert_eq!(pos(&vi).col, 10);
    press(&mut vi, '%', &t);
    assert_eq!(pos(&vi).col, 2);
}

#[test]
fn percent_without_bracket_does_not_move() {
    let mut t = mk(2, 20, &["plain text"]);
    let mut vi = vi_at(&mut t, 0, 3);
    press(&mut vi, '%', &t);
    assert_eq!(pos(&vi), Point { line: 0, col: 3 });
}

#[test]
fn v_starts_and_moves_char_selection() {
    let mut t = mk(3, 10, &["abcdef"]);
    let mut vi = vi_at(&mut t, 0, 4);
    assert_eq!(press(&mut vi, 'v', &t), ViAction::None);
    assert_eq!(vi.selection_mode(), Some(SelectionMode::Char));
    assert_eq!(
        vi.selection(),
        Some(Selection::new(
            Point { line: 0, col: 4 },
            Point { line: 0, col: 4 },
            SelectionKind::Linear
        ))
    );
    press(&mut vi, 'l', &t);
    assert_eq!(pos(&vi).col, 5);
    assert_eq!(
        vi.selection(),
        Some(Selection::new(
            Point { line: 0, col: 4 },
            Point { line: 0, col: 5 },
            SelectionKind::Linear
        ))
    );
    press(&mut vi, 'h', &t);
    press(&mut vi, 'h', &t);
    let sel = vi.selection().unwrap();
    assert_eq!(sel.start, Point { line: 0, col: 3 });
    assert_eq!(sel.end, Point { line: 0, col: 4 });
}

#[test]
fn v_toggles_char_selection_off() {
    let mut t = mk(3, 10, &["abc"]);
    let mut vi = vi_at(&mut t, 0, 1);
    press(&mut vi, 'v', &t);
    assert!(vi.selection().is_some());
    press(&mut vi, 'v', &t);
    assert!(vi.selection().is_none());
    assert!(vi.selection_mode().is_none());
}

#[test]
fn capital_v_selects_whole_lines() {
    let mut t = mk(3, 10, &["abc", "def"]);
    let mut vi = vi_at(&mut t, 1, 2);
    press(&mut vi, 'V', &t);
    assert_eq!(vi.selection_mode(), Some(SelectionMode::Line));
    let sel = vi.selection().unwrap();
    assert_eq!(sel.start, Point { line: 1, col: 0 });
    assert_eq!(sel.end, Point { line: 1, col: 2 });
    press(&mut vi, 'k', &t);
    let sel = vi.selection().unwrap();
    assert_eq!(sel.start, Point { line: 0, col: 0 });
    assert_eq!(sel.end, Point { line: 1, col: 2 });
}

#[test]
fn ctrl_v_selects_a_block() {
    let mut t = mk(3, 10, &["abcdef", "123456"]);
    let mut vi = vi_at(&mut t, 0, 2);
    assert_eq!(vi.key(Key::Char('v'), CTRL, &t), ViAction::None);
    assert_eq!(vi.selection_mode(), Some(SelectionMode::Block));
    press(&mut vi, 'l', &t);
    press(&mut vi, 'j', &t);
    let sel = vi.selection().unwrap();
    assert_eq!(
        sel,
        Selection::new(
            Point { line: 0, col: 2 },
            Point { line: 1, col: 3 },
            SelectionKind::Block
        )
    );
}

#[test]
fn y_copies_selection_and_exits() {
    let mut t = mk(3, 10, &["abcdef"]);
    let mut vi = vi_at(&mut t, 0, 1);
    press(&mut vi, 'v', &t);
    press(&mut vi, 'l', &t);
    let expected = vi.selection().unwrap();
    assert_eq!(press(&mut vi, 'y', &t), ViAction::Copy(expected));
    assert!(!vi.active());
    assert!(vi.cursor().is_none());
}

#[test]
fn y_without_selection_returns_none() {
    let mut t = mk(3, 10, &["abc"]);
    let mut vi = vi_at(&mut t, 0, 1);
    assert_eq!(press(&mut vi, 'y', &t), ViAction::None);
    assert!(vi.active());
    assert_eq!(pos(&vi), Point { line: 0, col: 1 });
}

#[test]
fn escape_cancels_selection_before_exiting() {
    let mut t = mk(3, 10, &["abc"]);
    let mut vi = vi_at(&mut t, 0, 1);
    press(&mut vi, 'v', &t);
    assert_eq!(vi.key(Key::Escape, NONE, &t), ViAction::None);
    assert!(vi.selection().is_none());
    assert!(vi.selection_mode().is_none());
    assert!(vi.active());
}

#[test]
fn escape_without_selection_returns_exit() {
    let mut t = mk(3, 10, &["abc"]);
    let mut vi = vi_at(&mut t, 0, 1);
    assert_eq!(vi.key(Key::Escape, NONE, &t), ViAction::Exit);
    assert!(!vi.active());
}

#[test]
fn slash_and_question_request_search_direction() {
    let mut t = mk(2, 10, &["abc"]);
    let mut vi = vi_at(&mut t, 0, 0);
    assert_eq!(
        press(&mut vi, '/', &t),
        ViAction::Search { backwards: false }
    );
    assert_eq!(
        press(&mut vi, '?', &t),
        ViAction::Search { backwards: true }
    );
    assert_eq!(pos(&vi), Point { line: 0, col: 0 });
}

#[test]
fn n_and_capital_n_request_search_next_and_previous() {
    let mut t = mk(2, 10, &["abc"]);
    let mut vi = vi_at(&mut t, 0, 0);
    assert_eq!(press(&mut vi, 'n', &t), ViAction::SearchNext);
    assert_eq!(press(&mut vi, 'N', &t), ViAction::SearchPrevious);
    assert_eq!(vi.key(Key::Char('n'), SHIFT, &t), ViAction::SearchPrevious);
}

#[test]
fn enter_opens_osc8_hyperlink_under_cursor() {
    let mut t = Terminal::with_history(2, 20, 10);
    t.feed(b"\x1b]8;;https://example.com\x1b\\link\x1b]8;;\x1b\\");
    let mut vi = vi_at(&mut t, 0, 1);
    assert_eq!(
        vi.key(Key::Enter, NONE, &t),
        ViAction::OpenUrl("https://example.com".to_string())
    );
}

#[test]
fn enter_opens_plain_text_url_under_cursor() {
    let mut t = Terminal::with_history(2, 40, 10);
    t.feed(b"see https://example.com/a now");
    let mut vi = vi_at(&mut t, 0, 10);
    assert_eq!(
        vi.key(Key::Enter, NONE, &t),
        ViAction::OpenUrl("https://example.com/a".to_string())
    );
}

#[test]
fn enter_trims_trailing_punctuation_from_plain_url() {
    let mut t = Terminal::with_history(2, 40, 10);
    t.feed(b"(http://example.org/x).");
    let mut vi = vi_at(&mut t, 0, 5);
    assert_eq!(
        vi.key(Key::Enter, NONE, &t),
        ViAction::OpenUrl("http://example.org/x".to_string())
    );
}

#[test]
fn enter_without_url_returns_none() {
    let mut t = mk(2, 20, &["no links here"]);
    let mut vi = vi_at(&mut t, 0, 4);
    assert_eq!(vi.key(Key::Enter, NONE, &t), ViAction::None);
    assert!(vi.active());
}

#[test]
fn unhandled_key_does_not_move() {
    let mut t = mk(3, 10, &["abc"]);
    let mut vi = vi_at(&mut t, 0, 1);
    assert_eq!(press(&mut vi, 'x', &t), ViAction::None);
    assert_eq!(pos(&vi), Point { line: 0, col: 1 });
    assert_eq!(vi.key(Key::F(1), NONE, &t), ViAction::None);
    assert_eq!(vi.key(Key::Delete, NONE, &t), ViAction::None);
    assert_eq!(pos(&vi), Point { line: 0, col: 1 });
}

#[test]
fn shift_distinguishes_uppercase_bindings() {
    let mut t = mk(3, 10, &["l0", "l1", "l2", "l3", "l4"]);
    let mut vi = vi_at(&mut t, 2, 1);
    // H skips to the top visible row, h moves left.
    press(&mut vi, 'h', &t);
    assert_eq!(pos(&vi), Point { line: 5, col: 0 });
    assert_eq!(vi.key(Key::Char('h'), SHIFT, &t), ViAction::None);
    // h with shift becomes H: top visible row keeps columns.
    assert_eq!(pos(&vi).line, 3);
    // V is line selection, v is char selection.
    press(&mut vi, 'v', &t);
    assert_eq!(vi.selection_mode(), Some(SelectionMode::Char));
    press(&mut vi, 'v', &t);
    press(&mut vi, 'V', &t);
    assert_eq!(vi.selection_mode(), Some(SelectionMode::Line));
    // g then G jumps to the last content line, not the first.
    press(&mut vi, 'g', &t);
    press(&mut vi, 'G', &t);
    assert_eq!(pos(&vi).line, 4);
}

#[test]
fn sync_clamps_cursor_col_after_resize() {
    let mut t = Terminal::with_history(3, 20, 10);
    t.feed(b"abcdefghijklmnop");
    let mut vi = vi_at(&mut t, 0, 15);
    assert_eq!(pos(&vi).col, 15);
    t.resize(3, 5);
    vi.sync(&t);
    assert!(pos(&vi).col < t.cols());
    assert_eq!(pos(&vi).col, 4);
}

#[test]
fn sync_clamps_cursor_after_history_trim_and_shrink() {
    let mut t = Terminal::with_history(3, 10, 2);
    for i in 0..5 {
        t.feed(format!("l{i}\r\n").as_bytes());
    }
    assert_eq!(t.history_len(), 2);
    let mut vi = vi_at(&mut t, 2, 3);
    press(&mut vi, 'k', &t);
    for i in 0..10 {
        t.feed(format!("x{i}\r\n").as_bytes());
    }
    vi.sync(&t);
    assert!(pos(&vi).line < t.history_len() + t.rows());
    assert!(pos(&vi).col < t.cols());

    t.resize(1, 4);
    vi.sync(&t);
    assert!(pos(&vi).line < t.history_len() + t.rows());
    assert!(pos(&vi).col < t.cols());
}

#[test]
fn sync_keeps_selection_valid_after_resize() {
    let mut t = Terminal::with_history(3, 10, 10);
    t.feed(b"abcdef\r\nghijkl");
    let mut vi = vi_at(&mut t, 1, 8);
    press(&mut vi, 'v', &t);
    press(&mut vi, 'k', &t);
    t.resize(3, 4);
    vi.sync(&t);
    let sel = vi.selection().expect("selection");
    assert!(sel.start.col < t.cols());
    assert!(sel.end.col < t.cols());
}

#[test]
fn selections_move_focus_and_keep_anchor() {
    let mut t = mk(3, 10, &["abc", "def"]);
    let mut vi = vi_at(&mut t, 0, 1);
    press(&mut vi, 'v', &t);
    press(&mut vi, 'j', &t);
    press(&mut vi, 'l', &t);
    let sel = vi.selection().unwrap();
    assert_eq!(sel.start, Point { line: 0, col: 1 });
    assert_eq!(sel.end, Point { line: 1, col: 2 });
    assert_eq!(pos(&vi), Point { line: 1, col: 2 });
}
