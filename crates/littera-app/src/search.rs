//! Scrollback search state: query editing, match list, focus and footer text.

use littera_render::{Footer, SearchView};
use littera_select::{Match, Point, find_all};
use littera_vt::Terminal;

#[derive(Clone, Debug, Default)]
pub struct SearchState {
    pub active: bool,
    pub query: String,
    /// `?` (up) instead of `/` (down).
    pub backwards: bool,
    pub case_sensitive: bool,
    /// All hits for `query`, oldest line first.
    pub matches: Vec<Match>,
    pub focused: Option<usize>,
    /// Query remembered after closing so vi `?`/`/` can reuse it.
    pub last_query: String,
}

impl SearchState {
    pub fn new() -> SearchState {
        SearchState::default()
    }

    /// Open the footer in the given direction, seeded with the last query.
    pub fn open(&mut self, backwards: bool, term: &Terminal) {
        self.active = true;
        self.backwards = backwards;
        let q = self.last_query.clone();
        self.query = q;
        self.refresh(term);
    }

    /// Open with an explicit query (CLI `--search`, vi seeded search) and
    /// focus the first hit.
    pub fn open_with(&mut self, text: &str, backwards: bool, term: &Terminal) {
        self.active = true;
        self.backwards = backwards;
        self.query = text.to_string();
        self.refresh(term);
        if !self.matches.is_empty() {
            self.focused = Some(0);
        }
    }

    /// Close the footer, keeping the query for the next open.
    pub fn close(&mut self) {
        self.active = false;
        self.last_query = self.query.clone();
    }

    /// Recompute the match list and clamp the focus to the view.
    pub fn refresh(&mut self, term: &Terminal) {
        self.matches = if self.query.is_empty() {
            Vec::new()
        } else {
            find_all(term, &self.query, self.case_sensitive)
        };
        if self.matches.is_empty() {
            self.focused = None;
            return;
        }
        // Prefer the first hit at or below the top of the view.
        let top = term.history_len().saturating_sub(term.display_offset());
        let pick = self
            .matches
            .iter()
            .position(|m| m.line >= top)
            .unwrap_or(self.matches.len() - 1);
        self.focused = Some(pick.min(self.matches.len() - 1));
    }

    pub fn insert(&mut self, c: char, term: &Terminal) {
        self.query.push(c);
        self.refresh(term);
    }

    pub fn backspace(&mut self, term: &Terminal) {
        if self.query.pop().is_some() {
            self.refresh(term);
        }
    }

    /// Move the focus one match forward (`forward = true`, Enter) or backward
    /// (Shift+Enter), wrapping around the list.
    pub fn step(&mut self, forward: bool) -> Option<Match> {
        let n = self.matches.len();
        if n == 0 {
            return None;
        }
        let idx = match self.focused {
            Some(i) if forward => (i + 1) % n,
            Some(i) => (i + n - 1) % n,
            None if forward => 0,
            None => n - 1,
        };
        self.focused = Some(idx);
        self.matches.get(idx).copied()
    }

    pub fn focused_match(&self) -> Option<Match> {
        self.focused.and_then(|i| self.matches.get(i)).copied()
    }

    /// Footer shown while the search is open: `/query` or `?query`, caret at
    /// the end and `n/m` on the right.
    pub fn footer(&self) -> Footer {
        let sigil = if self.backwards { '?' } else { '/' };
        let text = format!("{sigil}{}", self.query);
        let cursor = text.chars().count();
        let right = if self.matches.is_empty() {
            String::new()
        } else {
            format!(
                "{}/{}",
                self.focused.map(|i| i + 1).unwrap_or(0),
                self.matches.len()
            )
        };
        Footer {
            text,
            cursor,
            right,
        }
    }

    /// View state for the renderer; hit spans converted to inclusive points.
    pub fn view(&self) -> Option<SearchView> {
        if !self.active {
            return None;
        }
        Some(SearchView {
            matches: self
                .matches
                .iter()
                .map(|m| {
                    (
                        Point {
                            line: m.line,
                            col: m.start,
                        },
                        Point {
                            line: m.line,
                            col: m.end.saturating_sub(1),
                        },
                    )
                })
                .collect(),
            focused: self.focused,
        })
    }
}

/// Scroll the view so `line` (absolute) is inside the viewport.
pub fn reveal_line(term: &mut Terminal, line: usize) {
    let rows = term.rows();
    if rows == 0 {
        return;
    }
    let top = term.history_len().saturating_sub(term.display_offset());
    let bottom = top + rows;
    if line < top {
        term.scroll_display((top - line) as isize);
    } else if line >= bottom {
        term.scroll_display(-((line + 1 - bottom) as isize));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn term_with_lines() -> Terminal {
        let mut t = Terminal::new(6, 24);
        t.feed(b"alpha beta\r\nalpha\r\ngamma alpha\r\nalpha beta alpha\r\nend");
        t
    }

    #[test]
    fn opening_shows_an_empty_footer() {
        let t = term_with_lines();
        let mut s = SearchState::new();
        s.open(false, &t);
        assert!(s.active);
        assert_eq!(s.footer().text, "/");
        assert_eq!(s.footer().cursor, 1);
        assert_eq!(s.footer().right, "");
        assert!(s.matches.is_empty());
        assert!(s.focused.is_none());
        assert!(s.view().is_some());
    }

    #[test]
    fn typing_recomputes_matches_and_footer() {
        let t = term_with_lines();
        let mut s = SearchState::new();
        s.open(false, &t);
        for c in "alpha".chars() {
            s.insert(c, &t);
        }
        assert_eq!(s.matches.len(), 5);
        let f = s.footer();
        assert_eq!(f.text, "/alpha");
        assert_eq!(f.cursor, 6);
        assert_eq!(f.right, "1/5");
        assert!(s.focused.is_some());
    }

    #[test]
    fn backwards_uses_question_mark() {
        let t = term_with_lines();
        let mut s = SearchState::new();
        s.open(true, &t);
        s.insert('a', &t);
        assert_eq!(s.footer().text, "?a");
    }

    #[test]
    fn enter_cycles_forward_and_shift_enter_backward_with_wrap() {
        let t = term_with_lines();
        let mut s = SearchState::new();
        s.open_with("alpha", false, &t);
        assert_eq!(s.focused, Some(0));
        let first = s.focused_match().unwrap();
        let mut seen = vec![first];
        for _ in 0..4 {
            seen.push(s.step(true).unwrap());
        }
        assert_eq!(seen.len(), 5);
        // Every hit visited once and the next step wraps to the first.
        for (i, m) in seen.iter().enumerate() {
            assert_eq!(Some(*m), s.matches.get(i).copied());
        }
        assert_eq!(
            s.step(true).unwrap(),
            first,
            "five steps over five hits wraps to the first"
        );
        // Backward from index 0 goes to the last hit.
        s.focused = Some(0);
        let last = s.step(false).unwrap();
        assert_eq!(last, *s.matches.last().unwrap());
        // Forward from the last wraps to the first.
        let wrap = s.step(true).unwrap();
        assert_eq!(wrap, *s.matches.first().unwrap());
    }

    #[test]
    fn backspace_shrinks_the_query_and_recomputes() {
        let t = term_with_lines();
        let mut s = SearchState::new();
        s.open_with("alpha", false, &t);
        let all = s.matches.len();
        s.backspace(&t);
        assert_eq!(s.query, "alph");
        assert_eq!(s.matches.len(), all);
        for _ in 0..5 {
            s.backspace(&t);
        }
        assert_eq!(s.query, "");
        assert!(s.matches.is_empty());
        assert!(s.focused.is_none());
        let f = s.footer();
        assert_eq!(f.right, "");
    }

    #[test]
    fn close_remembers_the_query_for_the_next_open() {
        let t = term_with_lines();
        let mut s = SearchState::new();
        s.open_with("gamma", true, &t);
        assert_eq!(s.matches.len(), 1);
        s.close();
        assert!(!s.active);
        assert!(s.view().is_none());
        assert_eq!(s.last_query, "gamma");
        s.open(false, &t);
        assert_eq!(s.query, "gamma");
        assert_eq!(s.matches.len(), 1);
        assert_eq!(s.footer().text, "/gamma");
    }

    #[test]
    fn view_converts_exclusive_ends_to_inclusive_points() {
        let t = term_with_lines();
        let mut s = SearchState::new();
        s.open_with("beta", false, &t);
        let v = s.view().unwrap();
        assert_eq!(v.matches.len(), 2);
        let (start, end) = v.matches[0];
        assert_eq!(end.line, start.line);
        assert_eq!(end.col - start.col + 1, 4, "inclusive span of a 4 char hit");
        assert_eq!(v.focused, Some(0));
    }

    #[test]
    fn empty_or_blank_query_matches_nothing() {
        let t = term_with_lines();
        let mut s = SearchState::new();
        s.open_with("   ", false, &t);
        assert!(s.matches.is_empty());
        assert!(s.focused.is_none());
    }
}
