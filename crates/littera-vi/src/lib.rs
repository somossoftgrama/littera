//! Vi mode: a keyboard cursor over the viewport and scrollback.
//!
//! Pure state machine over `Terminal` and `littera-select`: the app feeds keys
//! and acts on the returned [`ViAction`]. Contract for phase 2.

use littera_input::{Key, Mods};
use littera_select::{Point, Selection, SelectionKind};
use littera_vt::Terminal;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionMode {
    Char,
    Line,
    Block,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ViAction {
    None,
    Exit,
    /// Copy this selection to the clipboard and leave vi mode.
    Copy(Selection),
    /// Open the URL under the cursor with the system opener.
    OpenUrl(String),
    /// The app should open its search footer in this direction.
    Search {
        backwards: bool,
    },
    SearchNext,
    SearchPrevious,
}

pub struct ViMode {
    active: bool,
    cursor: Option<Point>,
    anchor: Option<Point>,
    sel_mode: Option<SelectionMode>,
    selection: Option<Selection>,
    pending_g: bool,
}

fn selection_kind(mode: SelectionMode) -> SelectionKind {
    match mode {
        SelectionMode::Char | SelectionMode::Line => SelectionKind::Linear,
        SelectionMode::Block => SelectionKind::Block,
    }
}

/// Total number of lines reachable by the cursor: scrollback plus viewport.
fn total_lines(term: &Terminal) -> usize {
    (term.history_len() + term.rows()).max(1)
}

fn clamp_point(term: &Terminal, p: Point) -> Point {
    let last_line = total_lines(term) - 1;
    let last_col = term.cols().saturating_sub(1);
    Point {
        line: p.line.min(last_line),
        col: p.col.min(last_col),
    }
}

/// First visible line with the current display offset.
fn viewport_top(term: &Terminal) -> usize {
    term.history_len().saturating_sub(term.display_offset())
}

/// Character held by a cell; continuation cells and gaps read as blanks.
fn char_at(term: &Terminal, line: usize, col: usize) -> char {
    if col >= term.cols() {
        return ' ';
    }
    let Some(row) = term.row_abs(line) else {
        return ' ';
    };
    let cell = row.get(col);
    if cell.is_continuation() {
        return ' ';
    }
    match term.cluster_str(cell.cluster) {
        Some(s) => s.chars().next().unwrap_or(' '),
        None => cell.ch,
    }
}

fn is_space(c: char) -> bool {
    c.is_whitespace()
}

fn char_class(c: char) -> u8 {
    if is_space(c) {
        0
    } else if c.is_alphanumeric() || c == '_' {
        1
    } else {
        2
    }
}

fn is_bracket(c: char) -> bool {
    matches!(c, '(' | ')' | '[' | ']' | '{' | '}')
}

fn matching_bracket(c: char) -> Option<char> {
    Some(match c {
        '(' => ')',
        ')' => '(',
        '[' => ']',
        ']' => '[',
        '{' => '}',
        '}' => '{',
        _ => return None,
    })
}

fn line_selection(term: &Terminal, anchor: Point, focus: Point) -> Option<Selection> {
    let (lo, hi) = if anchor.line <= focus.line {
        (anchor, focus)
    } else {
        (focus, anchor)
    };
    let first = Selection::line_at(term, lo)?;
    let last = Selection::line_at(term, hi)?;
    Some(Selection {
        start: first.start,
        end: last.end,
        kind: SelectionKind::Linear,
    })
}

/// URL for the cell under `p`: OSC 8 link table first, then plain text.
fn url_at(term: &Terminal, p: Point) -> Option<String> {
    let row = term.row_abs(p.line)?;

    // OSC 8 hyperlink attached to the cell (or to the lead of a wide char).
    let mut cols = vec![p.col];
    if p.col > 0 {
        cols.push(p.col - 1);
    }
    for col in cols {
        let id = row.get(col).attrs.hyperlink;
        if id != 0 {
            if let Some(uri) = term.hyperlinks.get((id - 1) as usize) {
                if !uri.is_empty() {
                    return Some(uri.clone());
                }
            }
        }
    }

    // Plain-text URL covering the cursor column.
    let text = term.row_text(row);
    if text.is_empty() {
        return None;
    }
    let mut colmap: Vec<usize> = Vec::with_capacity(text.len());
    for (col, cell) in row.cells.iter().enumerate() {
        if cell.is_continuation() {
            continue;
        }
        let piece = match term.cluster_str(cell.cluster) {
            Some(s) => s.to_string(),
            None => cell.ch.to_string(),
        };
        colmap.extend(std::iter::repeat_n(col, piece.len()));
    }

    let bytes = text.as_bytes();
    let mut idx = 0;
    while idx < bytes.len() {
        let is_https = bytes[idx..].starts_with(b"https://");
        let is_http = !is_https && bytes[idx..].starts_with(b"http://");
        if !is_https && !is_http {
            idx += 1;
            continue;
        }
        let end = text[idx..]
            .find(char::is_whitespace)
            .map(|off| idx + off)
            .unwrap_or(text.len());
        let start_col = *colmap.get(idx)?;
        let end_col = *colmap.get(end.saturating_sub(1))?;
        if p.col >= start_col && p.col <= end_col {
            let raw = &text[idx..end];
            let trimmed = raw.trim_end_matches(|c: char| {
                matches!(
                    c,
                    '.' | ',' | ';' | ':' | '!' | '?' | ')' | ']' | '}' | '>' | '"' | '\'' | '`'
                )
            });
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
        idx = end.max(idx + 1);
    }
    None
}

impl ViMode {
    pub fn new() -> Self {
        ViMode {
            active: false,
            cursor: None,
            anchor: None,
            sel_mode: None,
            selection: None,
            pending_g: false,
        }
    }

    pub fn active(&self) -> bool {
        self.active
    }

    /// Enter vi mode with the cursor on the terminal's cursor position.
    pub fn enter(&mut self, term: &Terminal) {
        let line = term.history_len() + term.cursor.row;
        let p = Point {
            line,
            col: term.cursor.col,
        };
        self.active = true;
        self.cursor = Some(clamp_point(term, p));
        self.anchor = None;
        self.sel_mode = None;
        self.selection = None;
        self.pending_g = false;
    }

    pub fn exit(&mut self) {
        self.active = false;
        self.cursor = None;
        self.anchor = None;
        self.sel_mode = None;
        self.selection = None;
        self.pending_g = false;
    }

    /// Absolute cursor position while active.
    pub fn cursor(&self) -> Option<Point> {
        if self.active { self.cursor } else { None }
    }

    /// Move the vi cursor to `point` (clamped to the terminal) and update any
    /// active selection. No-op when vi mode is inactive.
    pub fn set_cursor(&mut self, point: Point, term: &Terminal) {
        if !self.active {
            return;
        }
        self.cursor = Some(clamp_point(term, point));
        self.refresh_selection(term);
    }

    /// Current selection while active.
    pub fn selection(&self) -> Option<Selection> {
        if self.active { self.selection } else { None }
    }

    pub fn selection_mode(&self) -> Option<SelectionMode> {
        if self.active { self.sel_mode } else { None }
    }

    /// Handle one key while in vi mode.
    pub fn key(&mut self, key: Key, mods: Mods, term: &Terminal) -> ViAction {
        if !self.active {
            return ViAction::None;
        }
        if self.cursor.is_none() {
            return ViAction::None;
        }

        if key == Key::Escape {
            self.pending_g = false;
            if self.sel_mode.is_some() {
                self.clear_selection();
                return ViAction::None;
            }
            self.exit();
            return ViAction::Exit;
        }

        if key == Key::Enter {
            self.pending_g = false;
            let p = self.cursor.unwrap_or(Point { line: 0, col: 0 });
            return match url_at(term, p) {
                Some(url) => ViAction::OpenUrl(url),
                None => ViAction::None,
            };
        }

        // Non-character keys: arrows, paging and line ends.
        match key {
            Key::Left => {
                return self.move_with(term, |_t, p| {
                    Some(Point {
                        col: p.col.saturating_sub(1),
                        ..p
                    })
                });
            }
            Key::Right => {
                let max = term.cols().saturating_sub(1);
                return self.move_with(term, |_, p| {
                    Some(Point {
                        col: (p.col + 1).min(max),
                        ..p
                    })
                });
            }
            Key::Up => {
                return self.move_with(term, |_t, p| {
                    Some(Point {
                        line: p.line.saturating_sub(1),
                        ..p
                    })
                });
            }
            Key::Down => {
                let max = total_lines(term) - 1;
                return self.move_with(term, |_, p| {
                    Some(Point {
                        line: (p.line + 1).min(max),
                        ..p
                    })
                });
            }
            Key::PageUp => {
                let step = term.rows().max(1);
                return self.move_with(term, |_t, p| {
                    Some(Point {
                        line: p.line.saturating_sub(step),
                        ..p
                    })
                });
            }
            Key::PageDown => {
                let step = term.rows().max(1);
                let max = total_lines(term) - 1;
                return self.move_with(term, |_, p| {
                    Some(Point {
                        line: (p.line + step).min(max),
                        ..p
                    })
                });
            }
            Key::Home => return self.move_to_col(term, 0),
            Key::End => return self.move_dollar(term),
            Key::Char(c) => {
                let ctrl = mods.ctrl;
                let ch = if ctrl {
                    c.to_ascii_lowercase()
                } else if mods.shift && c.is_ascii_lowercase() {
                    c.to_ascii_uppercase()
                } else {
                    c
                };

                if ctrl {
                    self.pending_g = false;
                    return match ch {
                        'u' => {
                            let half = (term.rows() / 2).max(1);
                            self.move_with(term, |_, p| {
                                Some(Point {
                                    line: p.line.saturating_sub(half),
                                    ..p
                                })
                            })
                        }
                        'd' => {
                            let half = (term.rows() / 2).max(1);
                            let max = total_lines(term) - 1;
                            self.move_with(term, |_, p| {
                                Some(Point {
                                    line: (p.line + half).min(max),
                                    ..p
                                })
                            })
                        }
                        'v' => {
                            self.toggle_selection(term, SelectionMode::Block);
                            ViAction::None
                        }
                        _ => ViAction::None,
                    };
                }

                match ch {
                    'g' => {
                        if self.pending_g {
                            self.pending_g = false;
                            self.move_with(term, |_, p| Some(Point { line: 0, ..p }))
                        } else {
                            self.pending_g = true;
                            ViAction::None
                        }
                    }
                    _ => {
                        self.pending_g = false;
                        match ch {
                            'h' => self.move_with(term, |_, p| {
                                Some(Point {
                                    col: p.col.saturating_sub(1),
                                    ..p
                                })
                            }),
                            'l' => {
                                let max = term.cols().saturating_sub(1);
                                self.move_with(term, |_, p| {
                                    Some(Point {
                                        col: (p.col + 1).min(max),
                                        ..p
                                    })
                                })
                            }
                            'j' => {
                                let max = total_lines(term) - 1;
                                self.move_with(term, |_, p| {
                                    Some(Point {
                                        line: (p.line + 1).min(max),
                                        ..p
                                    })
                                })
                            }
                            'k' => self.move_with(term, |_, p| {
                                Some(Point {
                                    line: p.line.saturating_sub(1),
                                    ..p
                                })
                            }),
                            'w' => self.move_with(term, |t, p| move_word_next(t, p)),
                            'b' => self.move_with(term, |t, p| move_word_prev(t, p)),
                            'e' => self.move_with(term, |t, p| move_word_end(t, p)),
                            '0' => self.move_to_col(term, 0),
                            '^' => self.move_caret(term),
                            '$' => self.move_dollar(term),
                            '%' => self.move_with(term, |t, p| match_bracket(t, p)),
                            'G' => {
                                let line = last_content_line(term);
                                self.move_with(term, |t, p| {
                                    Some(clamp_point(t, Point { line, ..p }))
                                })
                            }
                            'H' => {
                                let line = viewport_top(term);
                                self.move_with(term, |t, p| {
                                    Some(clamp_point(t, Point { line, ..p }))
                                })
                            }
                            'M' => {
                                let rows = term.rows().max(1);
                                let line = viewport_top(term) + (rows - 1) / 2;
                                self.move_with(term, |t, p| {
                                    Some(clamp_point(t, Point { line, ..p }))
                                })
                            }
                            'L' => {
                                let rows = term.rows().max(1);
                                let line = viewport_top(term) + rows - 1;
                                self.move_with(term, |t, p| {
                                    Some(clamp_point(t, Point { line, ..p }))
                                })
                            }
                            'v' => {
                                self.toggle_selection(term, SelectionMode::Char);
                                ViAction::None
                            }
                            'V' => {
                                self.toggle_selection(term, SelectionMode::Line);
                                ViAction::None
                            }
                            'y' => {
                                if let Some(sel) = self.selection.clone() {
                                    self.exit();
                                    ViAction::Copy(sel)
                                } else {
                                    ViAction::None
                                }
                            }
                            '/' => ViAction::Search { backwards: false },
                            '?' => ViAction::Search { backwards: true },
                            'n' => ViAction::SearchNext,
                            'N' => ViAction::SearchPrevious,
                            _ => ViAction::None,
                        }
                    }
                }
            }
            _ => {
                self.pending_g = false;
                ViAction::None
            }
        }
    }

    /// Re-clamp the cursor after the buffer changed (scrollback trimmed, resize).
    pub fn sync(&mut self, term: &Terminal) {
        if !self.active {
            return;
        }
        if let Some(p) = self.cursor {
            self.cursor = Some(clamp_point(term, p));
        }
        if let Some(a) = self.anchor {
            self.anchor = Some(clamp_point(term, a));
        }
        self.refresh_selection(term);
    }

    fn move_with<F>(&mut self, term: &Terminal, f: F) -> ViAction
    where
        F: FnOnce(&Terminal, Point) -> Option<Point>,
    {
        self.pending_g = false;
        if let Some(p) = self.cursor {
            if let Some(np) = f(term, p) {
                self.cursor = Some(clamp_point(term, np));
            }
            self.refresh_selection(term);
        }
        ViAction::None
    }

    fn move_to_col(&mut self, term: &Terminal, col: usize) -> ViAction {
        self.move_with(term, |t, p| Some(clamp_point(t, Point { col, ..p })))
    }

    fn move_caret(&mut self, term: &Terminal) -> ViAction {
        self.pending_g = false;
        if let Some(p) = self.cursor {
            let cols = term.cols();
            let mut target = 0;
            for col in 0..cols {
                if !is_space(char_at(term, p.line, col)) {
                    target = col;
                    break;
                }
            }
            self.cursor = Some(clamp_point(term, Point { col: target, ..p }));
            self.refresh_selection(term);
        }
        ViAction::None
    }

    fn move_dollar(&mut self, term: &Terminal) -> ViAction {
        self.pending_g = false;
        if let Some(p) = self.cursor {
            let mut target = 0;
            let Some(row) = term.row_abs(p.line) else {
                return ViAction::None;
            };
            for col in (0..term.cols()).rev() {
                let cell = row.get(col);
                if cell.is_continuation() {
                    continue;
                }
                if cell.ch != ' ' {
                    target = col;
                    break;
                }
            }
            self.cursor = Some(clamp_point(term, Point { col: target, ..p }));
            self.refresh_selection(term);
        }
        ViAction::None
    }

    fn clear_selection(&mut self) {
        self.anchor = None;
        self.sel_mode = None;
        self.selection = None;
    }

    fn toggle_selection(&mut self, term: &Terminal, mode: SelectionMode) {
        if self.sel_mode == Some(mode) {
            self.clear_selection();
            return;
        }
        self.anchor = self.cursor;
        self.sel_mode = Some(mode);
        self.refresh_selection(term);
    }

    fn refresh_selection(&mut self, term: &Terminal) {
        if let (Some(anchor), Some(mode), Some(focus)) = (self.anchor, self.sel_mode, self.cursor) {
            self.selection = match mode {
                SelectionMode::Char => Some(Selection::new(anchor, focus, SelectionKind::Linear)),
                SelectionMode::Block => Some(Selection::new(anchor, focus, SelectionKind::Block)),
                SelectionMode::Line => line_selection(term, anchor, focus),
            };
            if self.selection.is_none() {
                self.selection = Some(Selection::new(anchor, focus, selection_kind(mode)));
            }
        } else {
            self.selection = None;
        }
    }
}

impl Default for ViMode {
    fn default() -> Self {
        Self::new()
    }
}

/// Last line with content: with scrollback the last non-blank line of the
/// whole buffer, otherwise the last visible row.
fn last_content_line(term: &Terminal) -> usize {
    if term.history_len() == 0 {
        let rows = term.rows().max(1);
        return (viewport_top(term) + rows - 1).min(total_lines(term) - 1);
    }
    let last = total_lines(term) - 1;
    for line in (0..=last).rev() {
        if let Some(row) = term.row_abs(line) {
            if !term.row_text(row).trim().is_empty() {
                return line;
            }
        }
    }
    last
}

fn move_word_next(term: &Terminal, p: Point) -> Option<Point> {
    let cols = term.cols();
    let total = total_lines(term);
    let mut line = p.line;
    let mut col = p.col;

    let c = char_at(term, line, col);
    if !is_space(c) {
        let class = char_class(c);
        col += 1;
        while col < cols {
            let nc = char_at(term, line, col);
            if is_space(nc) || char_class(nc) != class {
                break;
            }
            col += 1;
        }
    }

    loop {
        while col < cols {
            let nc = char_at(term, line, col);
            if !is_space(nc) {
                return Some(Point { line, col });
            }
            col += 1;
        }
        if line + 1 >= total {
            return None;
        }
        line += 1;
        col = 0;
    }
}

fn move_word_prev(term: &Terminal, p: Point) -> Option<Point> {
    let cols = term.cols() as isize;
    let mut line = p.line;
    let mut col = p.col as isize - 1;

    loop {
        if col < 0 {
            if line == 0 {
                return None;
            }
            line -= 1;
            col = cols - 1;
        }
        let c = char_at(term, line, col as usize);
        if is_space(c) {
            col -= 1;
            continue;
        }
        let class = char_class(c);
        while col > 0 {
            let pc = char_at(term, line, (col - 1) as usize);
            if !is_space(pc) && char_class(pc) == class {
                col -= 1;
            } else {
                break;
            }
        }
        return Some(Point {
            line,
            col: col as usize,
        });
    }
}

fn move_word_end(term: &Terminal, p: Point) -> Option<Point> {
    let cols = term.cols();
    let total = total_lines(term);
    let mut line = p.line;
    let mut col = p.col as isize + 1;

    loop {
        if col >= cols as isize {
            if line + 1 >= total {
                return None;
            }
            line += 1;
            col = 0;
        }
        let c = char_at(term, line, col as usize);
        if is_space(c) {
            col += 1;
            continue;
        }
        let class = char_class(c);
        while (col as usize) + 1 < cols {
            let nc = char_at(term, line, col as usize + 1);
            if !is_space(nc) && char_class(nc) == class {
                col += 1;
            } else {
                break;
            }
        }
        return Some(Point {
            line,
            col: col as usize,
        });
    }
}

fn match_bracket(term: &Terminal, p: Point) -> Option<Point> {
    let cols = term.cols();
    let mut target = p.col;
    if !is_bracket(char_at(term, p.line, target)) {
        target = (p.col..cols).find(|&c| is_bracket(char_at(term, p.line, c)))?;
    }
    let open = char_at(term, p.line, target);
    let close = matching_bracket(open)?;
    let forward = matches!(open, '(' | '[' | '{');

    if forward {
        let mut depth = 0usize;
        for c in target..cols {
            let ch = char_at(term, p.line, c);
            if ch == open {
                depth += 1;
            } else if ch == close {
                if depth == 0 {
                    return None;
                }
                depth -= 1;
                if depth == 0 {
                    return Some(Point {
                        line: p.line,
                        col: c,
                    });
                }
            }
        }
    } else {
        let mut depth = 0usize;
        for c in (0..=target).rev() {
            let ch = char_at(term, p.line, c);
            if ch == open {
                depth += 1;
            } else if ch == close {
                if depth == 0 {
                    return None;
                }
                depth -= 1;
                if depth == 0 {
                    return Some(Point {
                        line: p.line,
                        col: c,
                    });
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_inactive() {
        let vi = ViMode::new();
        assert!(!vi.active());
        assert!(vi.cursor().is_none());
    }

    #[test]
    fn set_cursor_moves_and_clamps_when_active() {
        let mut t = Terminal::with_history(4, 10, 10);
        t.feed(b"one\r\ntwo\r\nthree");
        let mut vi = ViMode::new();
        vi.enter(&t);
        vi.set_cursor(Point { line: 1, col: 2 }, &t);
        assert_eq!(vi.cursor(), Some(Point { line: 1, col: 2 }));
        vi.set_cursor(Point { line: 99, col: 99 }, &t);
        assert_eq!(vi.cursor(), Some(Point { line: 3, col: 9 }));
    }
}
