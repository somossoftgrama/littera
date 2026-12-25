//! Selection model and scrollback search. Pure logic over `Terminal`, no GUI.

use littera_vt::{Cell, Row, Terminal};

/// A cell position. `line` is absolute: 0 is the oldest scrollback line, the
/// first visible row is `term.history_len()`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Point {
    pub line: usize,
    pub col: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionKind {
    /// Rectangular block selection (Alt+drag).
    Block,
    /// Normal left-to-right / wrapped-line selection.
    Linear,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub start: Point,
    pub end: Point,
    pub kind: SelectionKind,
}

/// Resolve the character held by a cell, taking clusters into account.
/// Continuation cells (right half of a wide character) hold no text.
fn cell_char(term: &Terminal, cell: Cell) -> Option<char> {
    if cell.is_continuation() {
        return None;
    }
    match term.cluster_str(cell.cluster) {
        Some(s) => s.chars().next(),
        None => Some(cell.ch),
    }
}

/// Characters that make up a word for double-click selection.
fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | ':' | '~')
}

/// Word test for `word_at_with`: a word character is any character that is
/// not listed in `escape_chars`, not whitespace and not a control character.
/// An empty `escape_chars` therefore treats every non-blank character as part
/// of a word.
fn is_word_char_with(c: char, escape_chars: &str) -> bool {
    !escape_chars.contains(c) && !c.is_whitespace() && !c.is_control()
}

/// Text of cells `from..=to` in one row, skipping continuation cells. When
/// the range ends on a continuation cell it backs up to the wide character's
/// lead cell. Trailing blanks are left in place for the caller to trim.
fn row_segment(term: &Terminal, row: &Row, from: usize, to: usize) -> String {
    let mut to = to;
    if to > from && row.get(to).is_continuation() {
        to -= 1;
    }
    let mut s = String::new();
    if to < from {
        return s;
    }
    for col in from..=to {
        let cell = row.get(col);
        if cell.is_continuation() {
            continue;
        }
        match term.cluster_str(cell.cluster) {
            Some(c) => s.push_str(c),
            None => s.push(cell.ch),
        }
    }
    s
}

fn minmax(a: usize, b: usize) -> (usize, usize) {
    if a <= b { (a, b) } else { (b, a) }
}

/// Expand a word selection around `p` while `is_word` holds. Wide characters
/// are walked through their continuation cells, and a point on a continuation
/// cell resolves to the wide character's lead cell.
fn word_selection(term: &Terminal, p: Point, is_word: impl Fn(char) -> bool) -> Option<Selection> {
    let row = term.row_abs(p.line)?;
    let cols = term.cols();
    if cols == 0 || p.col >= cols {
        return None;
    }
    // Resolve the cell under the point; a continuation cell belongs to the
    // wide character whose lead cell is right before it.
    let mut lead = p.col;
    while lead > 0 && row.get(lead).is_continuation() {
        lead -= 1;
    }
    let c = cell_char(term, row.get(lead))?;
    if !is_word(c) {
        return None;
    }

    let mut start = lead;
    while start > 0 {
        let mut prev = start - 1;
        if row.get(prev).is_continuation() {
            if prev == 0 {
                break;
            }
            prev -= 1;
        }
        match cell_char(term, row.get(prev)) {
            Some(pc) if is_word(pc) => start = prev,
            _ => break,
        }
    }

    // The focus cell is included as-is, so a double click on the right half
    // of a wide character selects the whole character.
    let mut end = p.col.max(lead);
    loop {
        let next = end + 1;
        if next >= cols || next >= row.len() {
            break;
        }
        let cell = row.get(next);
        if cell.is_continuation() {
            // Right half of the wide character ending at cell `end`.
            end = next;
            continue;
        }
        match cell_char(term, cell) {
            Some(nc) if is_word(nc) => end = next,
            _ => break,
        }
    }

    Some(Selection {
        start: Point {
            line: p.line,
            col: start,
        },
        end: Point {
            line: p.line,
            col: end,
        },
        kind: SelectionKind::Linear,
    })
}

impl Selection {
    /// Build a selection from the drag anchor and the current focus; the
    /// result is normalized so `start <= end`.
    pub fn new(anchor: Point, focus: Point, kind: SelectionKind) -> Selection {
        let (start, end) = if anchor <= focus {
            (anchor, focus)
        } else {
            (focus, anchor)
        };
        Selection { start, end, kind }
    }

    /// True when `p` lies inside the selected range (inclusive on both ends).
    /// For block selections the range is the rectangle spanning both points.
    /// A point on a line that does not exist is never contained.
    pub fn contains(&self, p: Point, term: &Terminal) -> bool {
        if term.row_abs(p.line).is_none() {
            return false;
        }
        match self.kind {
            SelectionKind::Block => {
                let (c0, c1) = minmax(self.start.col, self.end.col);
                p.line >= self.start.line && p.line <= self.end.line && p.col >= c0 && p.col <= c1
            }
            SelectionKind::Linear => {
                if p.line < self.start.line || p.line > self.end.line {
                    return false;
                }
                if p.line == self.start.line && p.col < self.start.col {
                    return false;
                }
                if p.line == self.end.line && p.col > self.end.col {
                    return false;
                }
                true
            }
        }
    }

    /// Selected text. Linear selections join wrapped lines without a newline
    /// (using `Row::wrapped`) and trim trailing blanks per line.
    pub fn text(&self, term: &Terminal) -> String {
        if self.start.line > self.end.line {
            return String::new();
        }
        let last_col = term.cols().saturating_sub(1);
        match self.kind {
            SelectionKind::Linear => {
                let mut out = String::new();
                for line in self.start.line..=self.end.line {
                    let Some(row) = term.row_abs(line) else {
                        break;
                    };
                    let from = if line == self.start.line {
                        self.start.col
                    } else {
                        0
                    }
                    .min(last_col);
                    let to = if line == self.end.line {
                        self.end.col.min(last_col)
                    } else if row.wrapped {
                        // Preserve trailing spaces at the wrap boundary (Row::trim
                        // drops trailing default cells even on wrapped lines).
                        last_col
                    } else {
                        row.len().saturating_sub(1).min(last_col)
                    };
                    let seg = row_segment(term, row, from, to);
                    if row.wrapped {
                        out.push_str(&seg);
                    } else {
                        out.push_str(seg.trim_end_matches(' '));
                        out.push('\n');
                    }
                }
                if out.ends_with('\n') {
                    out.pop();
                }
                out
            }
            SelectionKind::Block => {
                let (c0, c1) = minmax(self.start.col.min(last_col), self.end.col.min(last_col));
                let mut lines = Vec::new();
                for line in self.start.line..=self.end.line {
                    let Some(row) = term.row_abs(line) else {
                        break;
                    };
                    let seg = row_segment(term, row, c0, c1);
                    lines.push(seg.trim_end_matches(' ').to_string());
                }
                lines.join("\n")
            }
        }
    }

    /// Word under a point (for double click). Word chars: alphanumeric plus
    /// `_ - . / : ~`.
    pub fn word_at(term: &Terminal, p: Point) -> Option<Selection> {
        word_selection(term, p, is_word_char)
    }

    /// Word under a point with a caller supplied separator set. Every
    /// character in `escape_chars` splits words, on top of whitespace and
    /// control characters; any other character is a word character, so an
    /// empty `escape_chars` treats each run of non-blank text as a word.
    pub fn word_at_with(term: &Terminal, p: Point, escape_chars: &str) -> Option<Selection> {
        word_selection(term, p, |c| is_word_char_with(c, escape_chars))
    }

    /// Whole logical line under a point (for triple click), following wraps.
    pub fn line_at(term: &Terminal, p: Point) -> Option<Selection> {
        term.row_abs(p.line)?;

        let mut first = p.line;
        while first > 0 {
            match term.row_abs(first - 1) {
                Some(prev) if prev.wrapped => first -= 1,
                _ => break,
            }
        }

        let mut last = p.line;
        loop {
            let row = term.row_abs(last)?;
            if row.wrapped && term.row_abs(last + 1).is_some() {
                last += 1;
            } else {
                break;
            }
        }

        let last_row = term.row_abs(last)?;
        let mut end_col = 0;
        for (col, cell) in last_row.cells.iter().enumerate() {
            if cell.ch != ' ' {
                end_col = col;
            }
        }

        Some(Selection {
            start: Point {
                line: first,
                col: 0,
            },
            end: Point {
                line: last,
                col: end_col,
            },
            kind: SelectionKind::Linear,
        })
    }
}

/// A search hit. `end` is exclusive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Match {
    pub line: usize,
    pub start: usize,
    pub end: usize,
}

/// Row text plus, for every byte of that text, the cell column it came from.
/// Continuation cells contribute no bytes. When `fold` is set the text is
/// lowercased cell by cell so the byte-to-column map stays aligned.
fn row_haystack(term: &Terminal, row: &Row, fold: bool) -> (String, Vec<usize>) {
    let mut text = String::new();
    let mut cols = Vec::new();
    for (col, cell) in row.cells.iter().enumerate() {
        if cell.is_continuation() {
            continue;
        }
        let mut buf = [0u8; 4];
        let piece: &str = match term.cluster_str(cell.cluster) {
            Some(s) => s,
            None => cell.ch.encode_utf8(&mut buf),
        };
        if fold {
            for ch in piece.chars() {
                let lower: String = ch.to_lowercase().collect();
                cols.extend(std::iter::repeat_n(col, lower.len()));
                text.push_str(&lower);
            }
        } else {
            cols.extend(std::iter::repeat_n(col, piece.len()));
            text.push_str(piece);
        }
    }
    (text, cols)
}

/// Next hit at or after `from` (or before it when `backwards`), wrapping
/// around the whole buffer. `from` is inclusive: a hit starting exactly at
/// `from` is returned in both directions.
pub fn find_next(
    term: &Terminal,
    needle: &str,
    from: Point,
    backwards: bool,
    case_sensitive: bool,
) -> Option<Match> {
    let hits = find_all(term, needle, case_sensitive);
    next_hit(&hits, from, backwards)
}

/// Next hit inside rows `first_line..first_line + rows`, wrapping around the
/// window. `from` is inclusive, exactly like `find_next`. The window is the
/// only place searched: a `from` outside it clamps to the first or last hit
/// of the window depending on direction.
pub fn find_next_in(
    term: &Terminal,
    needle: &str,
    from: Point,
    first_line: usize,
    rows: usize,
    backwards: bool,
    case_sensitive: bool,
) -> Option<Match> {
    let hits = find_in(term, needle, first_line, rows, case_sensitive);
    next_hit(&hits, from, backwards)
}

/// Pick the hit at or after `from` (or before it when `backwards`), wrapping
/// around the hit list.
fn next_hit(hits: &[Match], from: Point, backwards: bool) -> Option<Match> {
    if hits.is_empty() {
        return None;
    }
    if backwards {
        hits.iter()
            .rev()
            .find(|m| (m.line, m.start) <= (from.line, from.col))
            .copied()
            .or_else(|| hits.last().copied())
    } else {
        hits.iter()
            .find(|m| (m.line, m.start) >= (from.line, from.col))
            .copied()
            .or_else(|| hits.first().copied())
    }
}

/// All hits, oldest line first. Matching is per row: a match never crosses a
/// row boundary, not even between soft-wrapped rows. An empty or all-blank
/// needle yields no hits.
pub fn find_all(term: &Terminal, needle: &str, case_sensitive: bool) -> Vec<Match> {
    find_rows(term, needle, 0, None, case_sensitive)
}

/// All hits in rows `first_line..first_line + rows`, oldest line first. Same
/// matching rules as `find_all`: per row, no crossing, empty or all-blank
/// needle yields no hits. Rows past the end of the buffer are skipped.
pub fn find_in(
    term: &Terminal,
    needle: &str,
    first_line: usize,
    rows: usize,
    case_sensitive: bool,
) -> Vec<Match> {
    find_rows(term, needle, first_line, Some(rows), case_sensitive)
}

/// Shared scan behind `find_all` and `find_in`. `rows` limits the walk to that
/// many rows starting at `first_line`; `None` scans to the end of the buffer.
fn find_rows(
    term: &Terminal,
    needle: &str,
    first_line: usize,
    rows: Option<usize>,
    case_sensitive: bool,
) -> Vec<Match> {
    let mut out = Vec::new();
    if needle.is_empty() || needle.chars().all(char::is_whitespace) {
        return out;
    }
    let needle = if case_sensitive {
        needle.to_string()
    } else {
        needle.to_lowercase()
    };
    let end = match rows {
        Some(n) => first_line.saturating_add(n),
        None => usize::MAX,
    };
    let mut line = first_line;
    while line < end {
        let Some(row) = term.row_abs(line) else {
            break;
        };
        let (hay, cols) = row_haystack(term, row, !case_sensitive);
        let mut pos = 0;
        while pos < hay.len() {
            let Some(off) = hay[pos..].find(needle.as_str()) else {
                break;
            };
            let start_byte = pos + off;
            let end_byte = start_byte + needle.len();
            if end_byte > cols.len() {
                break;
            }
            out.push(Match {
                line,
                start: cols[start_byte],
                end: cols[end_byte - 1] + 1,
            });
            pos = end_byte;
        }
        line += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_normalizes() {
        let s = Selection::new(
            Point { line: 5, col: 2 },
            Point { line: 1, col: 7 },
            SelectionKind::Linear,
        );
        assert_eq!(s.start, Point { line: 1, col: 7 });
        assert_eq!(s.end, Point { line: 5, col: 2 });
    }

    #[test]
    fn wrapped_line_preserves_trailing_space() {
        let mut t = Terminal::with_history(3, 6, 10);
        t.feed(b"hello world");
        let s = Selection::new(
            Point { line: 0, col: 0 },
            Point { line: 1, col: 4 },
            SelectionKind::Linear,
        );
        assert_eq!(s.text(&t), "hello world");
    }
}
