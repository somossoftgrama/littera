//! Rows, grid and scrollback.
//!
//! Rows are stored trimmed: cells past `row.cells.len()` are plain blanks.
//! `Grid::resize` truncates and pads (used by the alternate screen);
//! `Grid::reflow_resize` re-wraps history and screen preserving logical lines.

use std::collections::VecDeque;

use unicode_width::UnicodeWidthChar;

use crate::cell::Cell;

#[derive(Clone, Default, Debug)]
pub struct Row {
    pub cells: Vec<Cell>,
    /// True when the next line continues this one (auto-wrap happened here).
    pub wrapped: bool,
}

impl Row {
    pub fn get(&self, col: usize) -> Cell {
        self.cells.get(col).copied().unwrap_or_default()
    }

    pub fn set(&mut self, col: usize, cell: Cell) {
        if col >= self.cells.len() {
            self.cells.resize(col + 1, Cell::default());
        }
        self.cells[col] = cell;
    }

    pub fn clear(&mut self) {
        self.cells.clear();
        self.wrapped = false;
    }

    pub fn truncate(&mut self, cols: usize) {
        if self.cells.len() > cols {
            self.cells.truncate(cols);
        }
    }

    /// Drop trailing plain blanks to keep rows small.
    pub fn trim(&mut self) {
        while let Some(c) = self.cells.last() {
            if c.is_blank() {
                self.cells.pop();
            } else {
                break;
            }
        }
    }

    pub fn len(&self) -> usize {
        self.cells.len()
    }

    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }
}

#[derive(Clone)]
pub struct Grid {
    pub rows: Vec<Row>,
    pub cols: usize,
    /// Scroll region, inclusive.
    pub top: usize,
    pub bottom: usize,
    pub history: VecDeque<Row>,
    pub history_limit: usize,
}

impl Grid {
    pub fn new(rows: usize, cols: usize, history_limit: usize) -> Grid {
        Grid {
            rows: vec![Row::default(); rows.max(1)],
            cols: cols.max(1),
            top: 0,
            bottom: rows.max(1) - 1,
            history: VecDeque::new(),
            history_limit,
        }
    }

    pub fn rows(&self) -> usize {
        self.rows.len()
    }

    pub fn row(&self, r: usize) -> &Row {
        &self.rows[r.min(self.rows.len() - 1)]
    }

    pub fn row_mut(&mut self, r: usize) -> &mut Row {
        let last = self.rows.len() - 1;
        &mut self.rows[r.min(last)]
    }

    /// Clear the visible area and reset the scroll region. History is kept.
    pub fn clear(&mut self) {
        for r in self.rows.iter_mut() {
            r.clear();
        }
        self.top = 0;
        self.bottom = self.rows.len() - 1;
    }

    pub fn reset_margins(&mut self) {
        self.top = 0;
        self.bottom = self.rows.len() - 1;
    }

    /// Erase `[from, to)` on a row with `blank`, fixing wide-char halves.
    pub fn erase_cells(&mut self, row: usize, from: usize, to: usize, blank: Cell) {
        if row >= self.rows.len() {
            return;
        }
        let to = to.min(self.cols);
        let from = from.min(to);
        if from >= to {
            return;
        }
        let r = &mut self.rows[row];
        if from == 0 && to >= self.cols && blank.is_blank() {
            r.clear();
            return;
        }
        // Do not leave a wide char's right half dangling at either edge.
        if from > 0 && r.get(from).is_continuation() {
            r.set(from - 1, blank);
        }
        if to < self.cols && r.get(to).is_continuation() {
            r.set(to, blank);
        }
        for c in from..to {
            r.set(c, blank);
        }
        if to >= self.cols {
            r.wrapped = false;
        }
        r.trim();
    }

    fn blank_row(&self, blank: Cell) -> Row {
        if blank.is_blank() {
            Row::default()
        } else {
            Row {
                cells: vec![blank; self.cols],
                wrapped: false,
            }
        }
    }

    /// Scroll the region up by `n` lines, filling vacated rows with `blank`.
    pub fn scroll_up_with(&mut self, n: usize, push_history: bool, blank: Cell) -> usize {
        let (top, bottom) = (self.top, self.bottom.min(self.rows.len() - 1));
        if top > bottom {
            return 0;
        }
        let n = n.min(bottom - top + 1);
        let mut dropped = 0usize;
        for _ in 0..n {
            let mut row = self.rows.remove(top);
            if push_history && top == 0 {
                // Trailing blanks in a soft-wrapped row are content: they sit
                // between this row and the next one when the line is reflowed.
                if !row.wrapped {
                    row.trim();
                }
                if self.history_limit > 0 {
                    self.history.push_back(row);
                    while self.history.len() > self.history_limit {
                        self.history.pop_front();
                        dropped += 1;
                    }
                } else {
                    // No scrollback: the line leaves the absolute space too.
                    dropped += 1;
                }
            }
            let fill = self.blank_row(blank);
            self.rows.insert(bottom, fill);
        }
        dropped
    }

    /// Scroll the region up by `n` lines. Lines leaving the top go to history
    /// when `push_history` is set (caller checks top == 0 and not alt screen).
    /// Returns the number of lines dropped from the front of the buffer: lines
    /// evicted by `history_limit`, or lines discarded when history is disabled
    /// (`history_limit == 0`). Callers use it to shift absolute coordinates.
    pub fn scroll_up(&mut self, n: usize, push_history: bool) -> usize {
        self.scroll_up_with(n, push_history, Cell::default())
    }

    pub fn scroll_down_with(&mut self, n: usize, blank: Cell) {
        let (top, bottom) = (self.top, self.bottom.min(self.rows.len() - 1));
        if top > bottom {
            return;
        }
        let n = n.min(bottom - top + 1);
        for _ in 0..n {
            self.rows.remove(bottom);
            let fill = self.blank_row(blank);
            self.rows.insert(top, fill);
        }
    }

    pub fn scroll_down(&mut self, n: usize) {
        self.scroll_down_with(n, Cell::default());
    }

    /// IL: insert `n` lines filled with `blank` at `at`, pushing lines below out of the region.
    pub fn insert_lines_with(&mut self, at: usize, n: usize, blank: Cell) {
        let bottom = self.bottom.min(self.rows.len() - 1);
        if at < self.top || at > bottom {
            return;
        }
        let n = n.min(bottom - at + 1);
        for _ in 0..n {
            self.rows.remove(bottom);
            let fill = self.blank_row(blank);
            self.rows.insert(at, fill);
        }
    }

    /// IL: insert `n` blank lines at `at`, pushing lines below out of the region.
    pub fn insert_lines(&mut self, at: usize, n: usize) {
        self.insert_lines_with(at, n, Cell::default());
    }

    /// DL: delete `n` lines at `at`, pulling lines below up and filling with `blank`.
    pub fn delete_lines_with(&mut self, at: usize, n: usize, blank: Cell) {
        let bottom = self.bottom.min(self.rows.len() - 1);
        if at < self.top || at > bottom {
            return;
        }
        let n = n.min(bottom - at + 1);
        for _ in 0..n {
            self.rows.remove(at);
            let fill = self.blank_row(blank);
            self.rows.insert(bottom, fill);
        }
    }

    /// DL: delete `n` lines at `at`, pulling lines below up.
    pub fn delete_lines(&mut self, at: usize, n: usize) {
        self.delete_lines_with(at, n, Cell::default());
    }

    pub fn insert_cells(&mut self, row: usize, col: usize, n: usize, blank: Cell) {
        if row >= self.rows.len() || col >= self.cols {
            return;
        }
        let n = n.min(self.cols - col);
        let r = &mut self.rows[row];
        // Shift right by n, keeping cols fixed.
        let len = r.cells.len().min(self.cols);
        if len > col {
            r.cells.resize(len + n, Cell::default());
            r.cells.copy_within(col..len, col + n);
            for c in col..col + n {
                r.cells[c] = blank;
            }
        }
        r.truncate(self.cols);
    }

    pub fn delete_cells(&mut self, row: usize, col: usize, n: usize, blank: Cell) {
        if row >= self.rows.len() || col >= self.cols {
            return;
        }
        let n = n.min(self.cols - col);
        let r = &mut self.rows[row];
        let len = r.cells.len().min(self.cols);
        if col < len {
            let end = (col + n).min(len);
            r.cells.copy_within(end..len, col);
            let new_len = len - (end - col);
            r.cells.truncate(new_len);
            // Pad with blanks to the end of the erased span.
            for c in new_len..(col + n).min(self.cols) {
                r.set(c, blank);
            }
        }
        r.trim();
    }

    pub fn resize(&mut self, rows: usize, cols: usize) {
        let rows = rows.max(1);
        let cols = cols.max(1);
        if self.rows.len() < rows {
            self.rows.resize_with(rows, Row::default);
        } else if self.rows.len() > rows {
            self.rows.truncate(rows);
        }
        if self.cols != cols {
            for r in self.rows.iter_mut() {
                r.truncate(cols);
            }
            for r in self.history.iter_mut() {
                r.truncate(cols);
                r.trim();
            }
            self.cols = cols;
        }
        self.top = 0;
        self.bottom = self.rows.len() - 1;
    }

    /// Reflow the grid to `rows` x `cols`, joining wrapped rows into logical
    /// lines and re-splitting them at the new width. History is reflowed too
    /// and capped at `history_limit`. Returns the new screen position of the
    /// cursor (`row`, `col`, `pending_wrap`) if one was supplied, plus the
    /// number of lines trimmed from the front of the history by
    /// `history_limit` (used to shift absolute coordinates).
    ///
    /// Cost is linear in the number of stored cells: each cell is copied a
    /// constant number of times.
    pub fn reflow_resize(
        &mut self,
        rows: usize,
        cols: usize,
        cursor: Option<(usize, usize)>,
    ) -> (Option<(usize, usize, bool)>, usize) {
        let new_rows = rows.max(1);
        let new_cols = cols.max(1);

        // Trailing blank screen rows are padding, not content: they are
        // dropped and regenerated at the bottom. Count the cursor row as
        // content so a trailing blank line (e.g. after `\n` in `tail -f`)
        // stays below the last printed line instead of overlapping it.
        let mut content_end: Option<usize> = None;
        for (i, row) in self.rows.iter().enumerate() {
            if !row.cells.is_empty() || row.wrapped {
                content_end = Some(i);
            }
        }
        if !self.history.is_empty() {
            if let Some((r, _)) = cursor {
                if r < self.rows.len() {
                    content_end = Some(content_end.map_or(r, |e| e.max(r)));
                }
            }
        }
        let screen_content = content_end.map(|e| e + 1).unwrap_or(0);
        let cursor_in_content = match cursor {
            Some((r, _)) => content_end.is_some_and(|e| r <= e),
            None => false,
        };

        let hist_len = self.history.len();
        let mut out: Vec<Row> = Vec::new();
        let mut cur: Vec<Cell> = Vec::new();
        let mut cursor_off: Option<usize> = None;
        let mut cursor_abs: Option<(usize, usize, bool)> = None;
        let mut prev_wrapped = false;
        let mut started = false;

        // Walk history then the content portion of the screen, joining rows
        // whose predecessor has `wrapped == true`.
        for idx in 0..(hist_len + screen_content) {
            let (row, is_cursor_row, cursor_col) = if idx < hist_len {
                let row = self.history.get(idx).unwrap();
                (row, false, 0)
            } else {
                let screen_row = idx - hist_len;
                let row = &self.rows[screen_row];
                let is_cursor =
                    cursor_in_content && cursor.map(|(r, _)| r == screen_row).unwrap_or(false);
                (row, is_cursor, cursor.map(|(_, c)| c).unwrap_or(0))
            };

            if !prev_wrapped || !started {
                if started {
                    let base = out.len();
                    let dest = wrap_into(&cur, new_cols, &mut out, cursor_off.take());
                    if let Some(d) = dest {
                        cursor_abs = Some((base + d.0, d.1, d.2));
                    }
                    cur.clear();
                }
                started = true;
            }

            let row_start = cur.len();
            cur.extend_from_slice(&row.cells);
            if is_cursor_row {
                // A cursor on the blank area after the last cell of a hard
                // line keeps its column by padding with blanks. On a wrapped
                // row we must not insert blanks in the middle of the logical
                // line, so clamp the offset to the row's stored cells.
                let col_off = if row.wrapped {
                    cursor_col.min(row.cells.len())
                } else {
                    if cursor_col > row.cells.len() {
                        cur.resize(row_start + cursor_col, Cell::default());
                    }
                    cursor_col
                };
                cursor_off = Some(row_start + col_off);
            }
            prev_wrapped = row.wrapped;
        }
        if started {
            let base = out.len();
            let dest = wrap_into(&cur, new_cols, &mut out, cursor_off.take());
            if let Some(d) = dest {
                cursor_abs = Some((base + d.0, d.1, d.2));
            }
        }

        let total = out.len();
        let mapped_cursor = if cursor_in_content {
            cursor_abs.and_then(|(abs_row, col, pending)| {
                let history_start = if total >= new_rows {
                    total - new_rows
                } else {
                    0
                };
                if abs_row < history_start {
                    // The cursor's logical line ended up in scrollback; keep
                    // it visible at the top edge.
                    Some((0, col.min(new_cols - 1), false))
                } else {
                    Some((
                        (abs_row - history_start).min(new_rows - 1),
                        col.min(new_cols - 1),
                        pending,
                    ))
                }
            })
        } else if let Some((r, c)) = cursor {
            // Cursor was on the blank padding below the content: stay that
            // many rows below the last content row, clamped to the screen.
            let below = r.saturating_sub(screen_content) + 1;
            let last_content = if total == 0 {
                None
            } else {
                Some(total.min(new_rows) - 1)
            };
            let new_row = match last_content {
                Some(i) => (i + below).min(new_rows - 1),
                None => (below - 1).min(new_rows - 1),
            };
            Some((new_row, c.min(new_cols - 1), false))
        } else {
            None
        };

        let mut trimmed = 0usize;
        if total >= new_rows {
            let hist_rows = total - new_rows;
            let screen = out.split_off(hist_rows);
            let mut new_hist: VecDeque<Row> = out.into();
            while new_hist.len() > self.history_limit {
                new_hist.pop_front();
                trimmed += 1;
            }
            self.history = new_hist;
            self.rows = screen;
        } else {
            let mut screen = out;
            while screen.len() < new_rows {
                screen.push(Row::default());
            }
            self.history.clear();
            self.rows = screen;
        }
        self.cols = new_cols;
        self.top = 0;
        self.bottom = self.rows.len() - 1;
        (mapped_cursor, trimmed)
    }
}

/// Wrap one logical line into rows of width `cols`. Returns the destination of
/// `cursor_off` (a cell index inside `cells`) as `(row_in_line, col, pending)`.
/// Wide characters are kept whole: when one does not fit in the remaining
/// columns it moves to the next row and the current row is marked wrapped.
fn wrap_into(
    cells: &[Cell],
    cols: usize,
    out: &mut Vec<Row>,
    cursor_off: Option<usize>,
) -> Option<(usize, usize, bool)> {
    let mut row_cells: Vec<Cell> = Vec::new();
    let mut row_in_line = 0usize;
    let mut dest: Option<(usize, usize, bool)> = None;
    let mut i = 0usize;

    while i < cells.len() {
        let cell = cells[i];
        if cell.is_continuation() {
            if cursor_off == Some(i) {
                dest = Some((row_in_line, row_cells.len(), false));
            }
            i += 1;
            continue;
        }
        let raw = UnicodeWidthChar::width(cell.ch).unwrap_or(1);
        let width = if raw == 0 { 1 } else { raw };
        let phys = if width >= 2 { 2 } else { 1 };
        let has_cont = i + 1 < cells.len() && cells[i + 1].is_continuation();
        let src_len = if width == 2 && has_cont { 2 } else { 1 };

        if !row_cells.is_empty() && row_cells.len() + phys > cols {
            out.push(Row {
                cells: std::mem::take(&mut row_cells),
                wrapped: true,
            });
            row_in_line += 1;
        }

        let col = row_cells.len();
        if col == 0 && phys > cols {
            // A wide char in a one-column grid cannot be displayed; keep the
            // base cell without its continuation to avoid a dangling half.
            if let Some(off) = cursor_off {
                if off >= i && off < i + src_len {
                    dest = Some((row_in_line, 0, false));
                }
            }
            row_cells.push(cell);
            i += src_len;
            continue;
        }

        if let Some(off) = cursor_off {
            if off >= i && off < i + src_len {
                dest = Some((row_in_line, col + (off - i), false));
            }
        }
        row_cells.push(cell);
        if phys == 2 {
            if has_cont {
                row_cells.push(cells[i + 1]);
            } else {
                row_cells.push(Cell::continuation(cell.attrs));
            }
        }
        i += src_len;
    }

    let full = row_cells.len() >= cols;
    let end_col = if full { cols - 1 } else { row_cells.len() };
    let end_pending = full;
    if dest.is_none() {
        if let Some(off) = cursor_off {
            if off >= cells.len() {
                dest = Some((row_in_line, end_col, end_pending));
            } else {
                // Offset landed in a skipped gap (e.g. orphan continuation).
                dest = Some((
                    row_in_line,
                    row_cells.len().min(cols.saturating_sub(1)),
                    false,
                ));
            }
        }
    }
    out.push(Row {
        cells: row_cells,
        wrapped: false,
    });
    dest
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::attrs::Attrs;

    #[test]
    fn row_trims_blanks() {
        let mut r = Row::default();
        r.set(5, Cell::new('a', Attrs::default()));
        assert_eq!(r.len(), 6);
        r.set(5, Cell::default());
        r.trim();
        assert!(r.is_empty());
    }

    #[test]
    fn scroll_up_pushes_history_only_at_top() {
        let mut g = Grid::new(4, 10, 100);
        g.row_mut(0).set(0, Cell::new('a', Attrs::default()));
        g.scroll_up(1, true);
        assert_eq!(g.history.len(), 1);
        assert_eq!(g.history[0].get(0).ch, 'a');
        g.top = 1;
        g.scroll_up(1, true);
        assert_eq!(g.history.len(), 1);
    }

    #[test]
    fn erase_fixes_wide_char_halves() {
        let mut g = Grid::new(2, 10, 10);
        let a = Attrs::default();
        g.row_mut(0).set(0, Cell::new('中', a));
        g.row_mut(0).set(1, Cell::continuation(a));
        g.row_mut(0).set(2, Cell::new('x', a));
        g.erase_cells(0, 1, 2, Cell::default());
        assert_eq!(g.row(0).get(0).ch, ' ');
        assert_eq!(g.row(0).get(1).ch, ' ');
        assert_eq!(g.row(0).get(2).ch, 'x');
    }

    #[test]
    fn reflow_resize_preserves_trailing_cursor_line_with_history() {
        let mut g = Grid::new(3, 10, 100);
        let a = Attrs::default();
        // Push 2 lines into history and put content on rows 0 and 1,
        // leaving row 2 empty with the cursor on (2, 0) (like `tail -f`).
        for ch in ['1', '2'] {
            g.row_mut(0).set(0, Cell::new(ch, a));
            g.scroll_up(1, true);
        }
        g.row_mut(0).set(0, Cell::new('A', a));
        g.row_mut(1).set(0, Cell::new('B', a));
        let (mapped, _) = g.reflow_resize(3, 12, Some((2, 0)));
        assert_eq!(mapped, Some((2, 0, false)));
        assert_eq!(g.row(1).get(0).ch, 'B');
        assert!(g.row(2).is_empty(), "cursor row must stay blank below 'B'");
    }
}
