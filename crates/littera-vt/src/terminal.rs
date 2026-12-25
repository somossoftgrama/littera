//! The terminal state machine: parser handler, grid operations, responses.

use std::collections::{BTreeMap, HashMap};

use unicode_width::UnicodeWidthChar;
use vte::{Params, Perform};

use crate::attrs::*;
use crate::cell::Cell;
use crate::color::Color;
use crate::grid::{Grid, Row};
use crate::kitty_gfx::{
    ImagePlacement, KittyApcScanner, PendingKittyTransfer, ScanItem, TerminalImage,
    decode_base64_payload, decode_image, parse_kitty_apc, store_image,
};
use crate::modes::{Modes, MouseMode};

pub const DEFAULT_HISTORY: usize = 10_000;

/// Factory colors restored by OSC 110/111/112.
const FACTORY_FG: Color = Color::rgb(0xd8, 0xd8, 0xd8);
const FACTORY_BG: Color = Color::rgb(0x14, 0x14, 0x16);
const FACTORY_CURSOR: Color = Color::rgb(0xd8, 0xd8, 0xd8);

/// Maximum number of titles kept by the CSI 22/23 t stack.
const TITLE_STACK_LIMIT: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[repr(u8)]
pub enum CursorShape {
    #[default]
    Block,
    Underline,
    Bar,
}

#[derive(Clone, Copy, Debug)]
pub struct Cursor {
    pub row: usize,
    pub col: usize,
    /// A character was written in the last column; the next printable cell
    /// wraps first instead of overwriting.
    pub pending_wrap: bool,
    pub visible: bool,
    pub shape: CursorShape,
    pub blink: bool,
}

impl Default for Cursor {
    fn default() -> Self {
        Cursor {
            row: 0,
            col: 0,
            pending_wrap: false,
            visible: true,
            shape: CursorShape::Block,
            blink: false,
        }
    }
}

#[derive(Clone)]
struct SavedCursor {
    row: usize,
    col: usize,
    pen: Attrs,
    origin: bool,
    autowrap: bool,
    pending_wrap: bool,
    shape: CursorShape,
    charset: [u8; 4],
    shift_out: bool,
}

impl Default for SavedCursor {
    fn default() -> Self {
        SavedCursor {
            row: 0,
            col: 0,
            pen: Attrs::default(),
            origin: false,
            autowrap: true,
            pending_wrap: false,
            shape: CursorShape::Block,
            charset: [b'B'; 4],
            shift_out: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardReq {
    /// 'c' clipboard, 'p' primary.
    pub selection: char,
    pub data: Vec<u8>,
}

/// A prompt mark reported by OSC 133.
///
/// Marks only belong to the primary buffer. They are invalidated when the
/// alternate screen is entered and are never restored on exit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PromptMark {
    /// OSC 133 kind byte: 'A', 'B', 'C', 'D'.
    pub kind: u8,
    /// Absolute line in the primary buffer coordinate space, the same space
    /// used by `Terminal::row_abs`: 0 is the oldest scrollback line and the
    /// first visible row is `history_len()`. Shifts when history trims lines
    /// from the front and is clamped to the buffer on reflow resize.
    pub row: usize,
    /// Zero-based column where the mark was reported.
    pub col: usize,
}

pub struct Terminal {
    parser: vte::Parser,
    primary: Grid,
    alternate: Grid,
    alt: bool,
    pub cursor: Cursor,
    pub pen: Attrs,
    saved_primary: SavedCursor,
    saved_alt: SavedCursor,
    pub modes: Modes,
    pub title: String,
    pub cwd: Option<String>,
    pub bell: u32,
    pub tab_stops: Vec<bool>,
    responses: Vec<u8>,
    pub clipboard: Option<ClipboardReq>,
    pub notify: Option<String>,
    /// OSC 133 marks, always sorted by `PromptMark::row` ascending.
    pub marks: Vec<PromptMark>,
    pub hyperlinks: Vec<String>,
    link_map: HashMap<String, u32>,
    clusters: Vec<String>,
    cluster_map: HashMap<String, u32>,
    charset: [u8; 4],
    shift_out: bool,
    pub default_fg: Color,
    pub default_bg: Color,
    pub cursor_color: Color,
    palette: [Option<Color>; 256],
    display_offset: usize,
    title_stack: Vec<String>,
    last_print: Option<(char, usize)>,
    /// Kitty Graphics Protocol stored images keyed by image ID.
    pub images: BTreeMap<u32, TerminalImage>,
    /// Kitty Graphics Protocol placements in primary-buffer absolute coordinates.
    pub placements: Vec<ImagePlacement>,
    next_image_id: u32,
    kitty_apc: KittyApcScanner,
    kitty_pending: Option<PendingKittyTransfer>,
}

impl Terminal {
    pub fn new(rows: usize, cols: usize) -> Terminal {
        Terminal::with_history(rows, cols, DEFAULT_HISTORY)
    }

    pub fn with_history(rows: usize, cols: usize, history: usize) -> Terminal {
        let mut t = Terminal {
            parser: vte::Parser::new(),
            primary: Grid::new(rows, cols, history),
            alternate: Grid::new(rows, cols, 0),
            alt: false,
            cursor: Cursor::default(),
            pen: Attrs::default(),
            saved_primary: SavedCursor::default(),
            saved_alt: SavedCursor::default(),
            modes: Modes::default(),
            title: String::new(),
            cwd: None,
            bell: 0,
            tab_stops: Vec::new(),
            responses: Vec::new(),
            clipboard: None,
            notify: None,
            marks: Vec::new(),
            hyperlinks: Vec::new(),
            link_map: HashMap::new(),
            clusters: Vec::new(),
            cluster_map: HashMap::new(),
            charset: [b'B', b'B', b'B', b'B'],
            shift_out: false,
            default_fg: FACTORY_FG,
            default_bg: FACTORY_BG,
            cursor_color: FACTORY_CURSOR,
            palette: [None; 256],
            display_offset: 0,
            title_stack: Vec::new(),
            last_print: None,
            images: BTreeMap::new(),
            placements: Vec::new(),
            next_image_id: 1,
            kitty_apc: KittyApcScanner::default(),
            kitty_pending: None,
        };
        t.reset_tabs();
        t
    }

    // ---------------------------------------------------------------- basics

    pub fn rows(&self) -> usize {
        self.grid().rows.len()
    }

    pub fn cols(&self) -> usize {
        self.grid().cols
    }

    pub fn size(&self) -> (usize, usize) {
        (self.rows(), self.cols())
    }

    fn grid(&self) -> &Grid {
        if self.alt {
            &self.alternate
        } else {
            &self.primary
        }
    }

    fn grid_mut(&mut self) -> &mut Grid {
        if self.alt {
            &mut self.alternate
        } else {
            &mut self.primary
        }
    }

    /// Cell used by erase operations: background color only (BCE).
    fn erase_blank(&self) -> Cell {
        Cell::blank(Attrs {
            bg: self.pen.bg,
            ..Attrs::default()
        })
    }

    pub fn cell(&self, row: usize, col: usize) -> Cell {
        self.grid().row(row).get(col)
    }

    pub fn grid_row(&self, row: usize) -> Option<&Row> {
        self.grid().rows.get(row)
    }

    /// Number of lines kept in the primary scrollback.
    pub fn history_len(&self) -> usize {
        self.primary.history.len()
    }

    /// Row by absolute line: 0 is the oldest scrollback line, the first
    /// visible row is `history_len()`.
    pub fn row_abs(&self, abs: usize) -> Option<&Row> {
        let h = self.primary.history.len();
        if abs < h {
            self.primary.history.get(abs)
        } else {
            self.grid().rows.get(abs - h)
        }
    }

    /// Prompt marks sorted by absolute line ascending (same row keeps the
    /// order in which the marks arrived).
    pub fn prompt_marks(&self) -> &[PromptMark] {
        &self.marks
    }

    /// Push an OSC 133 mark on the primary screen, keeping the list ordered by
    /// absolute line. Marks reported while the alternate screen is active are
    /// ignored.
    fn push_mark(&mut self, kind: u8) {
        if self.alt {
            return;
        }
        let row = self.history_len().saturating_add(self.cursor.row);
        let mark = PromptMark {
            kind,
            row,
            col: self.cursor.col,
        };
        let idx = self.marks.partition_point(|m| m.row <= row);
        self.marks.insert(idx, mark);
    }

    /// Shift all marks up by `dropped` lines removed from the front of the
    /// primary buffer, discarding marks that fall below absolute line 0.
    fn shift_marks(&mut self, dropped: usize) {
        if dropped == 0 {
            return;
        }
        self.marks.retain_mut(|m| match m.row.checked_sub(dropped) {
            Some(row) => {
                m.row = row;
                true
            }
            None => false,
        });
        self.placements
            .retain_mut(|p| match p.abs_line.checked_sub(dropped) {
                Some(line) => {
                    p.abs_line = line;
                    true
                }
                None => false,
            });
    }

    pub fn is_alt(&self) -> bool {
        self.alt
    }

    // ---- display (scrollback view) -----------------------------------------
    // Contract for phase 2: implemented by the vt task.

    /// Lines the view is scrolled up from the bottom (0 = live screen).
    pub fn display_offset(&self) -> usize {
        self.display_offset
    }

    /// Scroll the view by `delta` lines, positive = up into history. Returns
    /// true when the view moved. Never scrolls the alternate screen.
    pub fn scroll_display(&mut self, delta: isize) -> bool {
        if self.alt {
            return false;
        }
        let max = self.history_len() as isize;
        let next = (self.display_offset as isize + delta).clamp(0, max) as usize;
        if next == self.display_offset {
            false
        } else {
            self.display_offset = next;
            true
        }
    }

    /// Row for a viewport row (0 = top of the view), honoring the offset.
    pub fn display_row(&self, row: usize) -> Option<&Row> {
        if self.alt {
            return self.alternate.rows.get(row);
        }
        if row >= self.rows() {
            return None;
        }
        let history_len = self.history_len();
        let abs = history_len
            .checked_sub(self.display_offset)?
            .checked_add(row)?;
        if abs < history_len {
            self.primary.history.get(abs)
        } else {
            self.primary.rows.get(abs - history_len)
        }
    }

    /// Cursor position relative to the viewport, or None when the view is
    /// scrolled away from the live screen.
    pub fn display_cursor(&self) -> Option<(usize, usize)> {
        if self.display_offset != 0 {
            return None;
        }
        if self.cursor.row < self.rows() && self.cursor.col < self.cols() {
            Some((self.cursor.row, self.cursor.col))
        } else {
            None
        }
    }

    /// Palette override set by the application (OSC 4), if any.
    pub fn palette_color(&self, idx: u8) -> Option<Color> {
        self.palette[idx as usize]
    }

    pub fn take_responses(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.responses)
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        if !self.kitty_apc.is_active() && !bytes.contains(&0x1b) {
            let mut parser = std::mem::replace(&mut self.parser, vte::Parser::new());
            parser.advance(self, bytes);
            self.parser = parser;
            return;
        }
        let items = self.kitty_apc.scan(bytes);
        for item in items {
            match item {
                ScanItem::Vt(chunk) => {
                    let mut parser = std::mem::replace(&mut self.parser, vte::Parser::new());
                    parser.advance(self, &chunk);
                    self.parser = parser;
                }
                ScanItem::KittyGfx(payload) => {
                    self.handle_kitty_gfx(&payload);
                }
            }
        }
    }

    fn kitty_reply(&mut self, id: u32, quiet: u8, result: Result<(), &str>) {
        match result {
            Ok(()) if quiet == 0 => {
                let s = format!("\x1b_Gi={id};OK\x1b\\");
                self.respond(s.as_bytes());
            }
            Err(err) if quiet < 2 => {
                let s = if id > 0 {
                    format!("\x1b_Gi={id};{err}\x1b\\")
                } else {
                    format!("\x1b_G;{err}\x1b\\")
                };
                self.respond(s.as_bytes());
            }
            _ => {}
        }
    }

    fn place_kitty_image(&mut self, image_id: u32, cols: usize, rows: usize, no_cursor_move: bool) {
        let abs_line = if self.alt {
            self.cursor.row
        } else {
            self.history_len().saturating_add(self.cursor.row)
        };
        let col = self.cursor.col;
        self.placements.push(ImagePlacement {
            image_id,
            abs_line,
            col,
            cols,
            rows,
        });
        if !no_cursor_move && rows > 0 {
            for _ in 0..rows {
                self.index();
            }
            self.cursor.col = 0;
        }
    }

    fn handle_kitty_gfx(&mut self, data: &[u8]) {
        let (p, payload_b64) = parse_kitty_apc(data);

        // Continuation chunk of an in-flight multi-chunk transfer (`m=1`).
        if let Some(mut pending) = self.kitty_pending.take() {
            let chunk = decode_base64_payload(payload_b64);
            if pending.raw_payload.len() + chunk.len() <= crate::kitty_gfx::MAX_APC_BYTES {
                pending.raw_payload.extend_from_slice(&chunk);
            }
            if p.more {
                self.kitty_pending = Some(pending);
                return;
            }
            self.finish_kitty_transfer(pending);
            return;
        }

        match p.action {
            b'd' => match p.delete {
                b'a' | b'A' => {
                    self.placements.clear();
                    if p.delete == b'A' {
                        self.images.clear();
                    }
                }
                b'i' | b'I' if p.id > 0 => {
                    self.placements.retain(|pl| pl.image_id != p.id);
                    if p.delete == b'I' {
                        self.images.remove(&p.id);
                    }
                }
                b'c' | b'C' => {
                    let abs_line = if self.alt {
                        self.cursor.row
                    } else {
                        self.history_len().saturating_add(self.cursor.row)
                    };
                    let cur_col = self.cursor.col;
                    self.placements.retain(|pl| {
                        let r_end = pl.abs_line.saturating_add(pl.rows.max(1));
                        let c_end = pl.col.saturating_add(pl.cols.max(1));
                        !(abs_line >= pl.abs_line
                            && abs_line < r_end
                            && cur_col >= pl.col
                            && cur_col < c_end)
                    });
                }
                _ => {}
            },
            b'p' => {
                if p.id > 0 && self.images.contains_key(&p.id) {
                    self.place_kitty_image(p.id, p.cols, p.rows, p.no_cursor_move);
                    self.kitty_reply(p.id, p.quiet, Ok(()));
                } else {
                    self.kitty_reply(p.id, p.quiet, Err("ENOENT:image not found"));
                }
            }
            b't' | b'T' => {
                if p.transmission != b'd' {
                    self.kitty_reply(
                        p.id,
                        p.quiet,
                        Err("ENOTSUP:only direct transmission supported"),
                    );
                    return;
                }
                let id = if p.id > 0 {
                    if p.id >= self.next_image_id {
                        self.next_image_id = p.id.saturating_add(1);
                    }
                    p.id
                } else {
                    let assigned = self.next_image_id.max(1);
                    self.next_image_id = assigned.saturating_add(1);
                    assigned
                };
                let transfer = PendingKittyTransfer {
                    action: p.action,
                    format: p.format,
                    compression: p.compression,
                    width: p.width,
                    height: p.height,
                    cols: p.cols,
                    rows: p.rows,
                    id,
                    quiet: p.quiet,
                    no_cursor_move: p.no_cursor_move,
                    raw_payload: decode_base64_payload(payload_b64),
                };
                if p.more {
                    self.kitty_pending = Some(transfer);
                } else {
                    self.finish_kitty_transfer(transfer);
                }
            }
            _ => {}
        }
    }

    fn finish_kitty_transfer(&mut self, t: PendingKittyTransfer) {
        match decode_image(&t.raw_payload, t.format, t.compression, t.width, t.height) {
            Ok((width, height, rgba)) => {
                let img = TerminalImage {
                    id: t.id,
                    width,
                    height,
                    rgba,
                };
                store_image(&mut self.images, &mut self.placements, img);
                if t.action == b'T' {
                    self.place_kitty_image(t.id, t.cols, t.rows, t.no_cursor_move);
                }
                self.kitty_reply(t.id, t.quiet, Ok(()));
            }
            Err(err) => {
                self.kitty_reply(t.id, t.quiet, Err(err));
            }
        }
    }

    /// Feed bytes stopping after a completed synchronized update (mode 2026).
    /// Returns the number of bytes consumed; the caller keeps the rest.
    pub fn feed_until_terminated(&mut self, bytes: &[u8]) -> usize {
        let mut parser = std::mem::replace(&mut self.parser, vte::Parser::new());
        let n = parser.advance_until_terminated(self, bytes);
        self.parser = parser;
        n
    }

    // ------------------------------------------------------------ text output

    pub fn cluster_str(&self, id: u32) -> Option<&str> {
        if id == 0 {
            None
        } else {
            self.clusters.get((id - 1) as usize).map(|s| s.as_str())
        }
    }

    fn intern_cluster(&mut self, s: String) -> u32 {
        const MAX_CLUSTERS: usize = 16_384;
        if let Some(&id) = self.cluster_map.get(&s) {
            return id;
        }
        if self.clusters.len() >= MAX_CLUSTERS {
            return 0;
        }
        self.clusters.push(s.clone());
        let id = self.clusters.len() as u32;
        self.cluster_map.insert(s, id);
        id
    }

    fn map_charset(&self, c: char) -> char {
        let set = if self.shift_out {
            self.charset[1]
        } else {
            self.charset[0]
        };
        if set == b'0' { dec_special(c) } else { c }
    }

    fn attach_combining(&mut self, c: char) {
        const MAX_CLUSTER_CHARS: usize = 16;
        let (r, mut col) = if self.cursor.pending_wrap {
            (self.cursor.row, self.cursor.col)
        } else if self.cursor.col > 0 {
            (self.cursor.row, self.cursor.col - 1)
        } else {
            return;
        };
        if self.grid().row(r).get(col).is_continuation() {
            if col == 0 {
                return;
            }
            col -= 1;
        }
        let cell = self.grid().row(r).get(col);
        let mut s = match self.cluster_str(cell.cluster) {
            Some(existing) => existing.to_string(),
            None => {
                let mut s = String::new();
                if cell.ch != crate::cell::CONT {
                    s.push(cell.ch);
                }
                s
            }
        };
        if s.chars().count() >= MAX_CLUSTER_CHARS {
            return;
        }
        s.push(c);
        let id = self.intern_cluster(s);
        if id != 0 {
            self.grid_mut().row_mut(r).set(
                col,
                Cell {
                    cluster: id,
                    ..cell
                },
            );
        }
    }

    /// Clear the halves of wide characters that a write would leave dangling.
    fn clear_wide_overlap(&mut self, row: usize, col: usize, w: usize) {
        let cols = self.cols();
        let r = self.grid_mut().row_mut(row);
        let cur = r.get(col);
        if cur.is_continuation() {
            if col > 0 {
                r.set(
                    col - 1,
                    Cell::blank(Attrs {
                        bg: cur.attrs.bg,
                        ..Attrs::default()
                    }),
                );
            }
        } else if w == 1 && UnicodeWidthChar::width(cur.ch).unwrap_or(0) == 2 && col + 1 < cols {
            r.set(
                col + 1,
                Cell::blank(Attrs {
                    bg: cur.attrs.bg,
                    ..Attrs::default()
                }),
            );
        }
        if col + w < cols && r.get(col + w).is_continuation() {
            let a = r.get(col + w).attrs;
            r.set(
                col + w,
                Cell::blank(Attrs {
                    bg: a.bg,
                    ..Attrs::default()
                }),
            );
        }
    }

    fn print(&mut self, c: char) {
        let c = self.map_charset(c);
        let w = UnicodeWidthChar::width(c).unwrap_or(0);
        if w == 0 {
            self.attach_combining(c);
            return;
        }
        let cols = self.cols();
        let rows = self.rows();
        if cols == 0 || rows == 0 || w > cols {
            return;
        }

        if self.cursor.pending_wrap {
            self.cursor.pending_wrap = false;
            if self.modes.autowrap {
                let r = self.cursor.row;
                self.grid_mut().row_mut(r).wrapped = true;
                self.cursor.col = 0;
                self.index();
            }
        }

        if w == 2 && self.cursor.col + 2 > cols {
            if self.modes.autowrap {
                let r = self.cursor.row;
                let c0 = self.cursor.col;
                // Only clear an existing cell at the leftover column; do not
                // store a new blank there, so soft-wrapped reflow can join the
                // rows without inventing a space.
                let had_cell = self.grid().row(r).len() > c0;
                let blank = self.erase_blank();
                let row = self.grid_mut().row_mut(r);
                if had_cell {
                    row.set(c0, blank);
                }
                row.wrapped = true;
                self.cursor.col = 0;
                self.index();
            } else {
                self.cursor.col = cols - 2;
            }
        }

        if self.modes.insert {
            let (r, col) = (self.cursor.row, self.cursor.col);
            let blank = self.erase_blank();
            self.grid_mut().insert_cells(r, col, w, blank);
        }

        let (r, col) = (self.cursor.row, self.cursor.col);
        let attrs = self.pen;
        if !self.modes.insert {
            self.clear_wide_overlap(r, col, w);
        }
        {
            let row = self.grid_mut().row_mut(r);
            row.set(
                col,
                Cell {
                    ch: c,
                    attrs,
                    cluster: 0,
                },
            );
            if w == 2 {
                row.set(col + 1, Cell::continuation(attrs));
            }
        }
        self.last_print = Some((c, w));

        let next = col + w;
        if next >= cols {
            self.cursor.col = cols - 1;
            // With autowrap off the cursor rests on the last column and the
            // next byte overwrites it, no wrap pending.
            self.cursor.pending_wrap = self.modes.autowrap;
        } else {
            self.cursor.col = next;
        }
    }

    // ---------------------------------------------------------- cursor motion

    fn clamp_cursor(&mut self) {
        let rows = self.rows();
        let cols = self.cols();
        self.cursor.row = self.cursor.row.min(rows - 1);
        self.cursor.col = self.cursor.col.min(cols - 1);
    }

    fn home(&mut self) {
        self.cursor.row = if self.modes.origin {
            self.grid().top
        } else {
            0
        };
        self.cursor.col = 0;
        self.cursor.pending_wrap = false;
    }

    fn index(&mut self) {
        let rows = self.rows();
        let bottom = self.grid().bottom.min(rows - 1);
        self.cursor.pending_wrap = false;
        if self.cursor.row == bottom {
            self.scroll_screen_up(1);
        } else if self.cursor.row + 1 < rows {
            self.cursor.row += 1;
        }
    }

    /// Scroll the visible region up by `lines`, pushing to history when on the
    /// primary screen with the scroll region at the top. An active scrollback
    /// view stays anchored on the same content.
    fn scroll_screen_up(&mut self, lines: usize) {
        let push = !self.alt && self.grid().top == 0;
        let pushed = if push {
            let g = self.grid();
            let top = g.top;
            let bottom = g.bottom.min(g.rows.len().saturating_sub(1));
            if top <= bottom && g.history_limit > 0 {
                lines.min(bottom - top + 1)
            } else {
                0
            }
        } else {
            0
        };
        let blank = self.erase_blank();
        let dropped = self.grid_mut().scroll_up_with(lines, push, blank);
        if dropped > 0 {
            self.shift_marks(dropped);
        }
        if pushed > 0 && self.display_offset > 0 {
            self.display_offset = (self.display_offset + pushed).min(self.history_len());
        }
    }

    fn reverse_index(&mut self) {
        self.cursor.pending_wrap = false;
        let top = self.grid().top;
        if self.cursor.row == top {
            let blank = self.erase_blank();
            self.grid_mut().scroll_down_with(1, blank);
        } else if self.cursor.row > 0 {
            self.cursor.row -= 1;
        }
    }

    fn cursor_up(&mut self, n: usize) {
        let top = self.grid().top;
        let limit = if self.cursor.row >= top { top } else { 0 };
        self.cursor.row = self.cursor.row.saturating_sub(n).max(limit);
        self.cursor.pending_wrap = false;
    }

    fn cursor_down(&mut self, n: usize) {
        let rows = self.rows();
        let bottom = self.grid().bottom.min(rows - 1);
        let limit = if self.cursor.row <= bottom {
            bottom
        } else {
            rows - 1
        };
        self.cursor.row = (self.cursor.row + n).min(limit);
        self.cursor.pending_wrap = false;
    }

    fn cursor_forward(&mut self, n: usize) {
        let cols = self.cols();
        self.cursor.col = (self.cursor.col + n).min(cols - 1);
        self.cursor.pending_wrap = false;
    }

    fn cursor_back(&mut self, n: usize) {
        self.cursor.col = self.cursor.col.saturating_sub(n);
        self.cursor.pending_wrap = false;
    }

    /// CUP/HVP, arguments are 1-based (0 means 1).
    fn cursor_pos(&mut self, row1: usize, col1: usize) {
        let rows = self.rows();
        let cols = self.cols();
        let mut row = row1.saturating_sub(1);
        if self.modes.origin {
            let top = self.grid().top;
            let bottom = self.grid().bottom.min(rows - 1);
            row = (row + top).min(bottom);
        }
        self.cursor.row = row.min(rows - 1);
        self.cursor.col = col1.saturating_sub(1).min(cols - 1);
        self.cursor.pending_wrap = false;
    }

    // ------------------------------------------------------------ tabs

    fn reset_tabs(&mut self) {
        let cols = self.cols();
        self.tab_stops = (0..cols).map(|c| c % 8 == 0).collect();
    }

    fn tab_forward(&mut self, n: usize) {
        let cols = self.cols();
        for _ in 0..n {
            let mut c = self.cursor.col + 1;
            while c < cols && !self.tab_stops.get(c).copied().unwrap_or(false) {
                c += 1;
            }
            self.cursor.col = c.min(cols - 1);
        }
        self.cursor.pending_wrap = false;
    }

    fn tab_backward(&mut self, n: usize) {
        for _ in 0..n {
            let mut c = self.cursor.col;
            while c > 0 {
                c -= 1;
                if self.tab_stops.get(c).copied().unwrap_or(false) {
                    break;
                }
            }
            self.cursor.col = c;
        }
        self.cursor.pending_wrap = false;
    }

    // ------------------------------------------------------------ erase

    fn erase_display(&mut self, mode: u16) {
        let rows = self.rows();
        let cols = self.cols();
        let blank = self.erase_blank();
        let (r, c) = (self.cursor.row, self.cursor.col);
        match mode {
            0 => {
                self.grid_mut().erase_cells(r, c, cols, blank);
                for rr in r + 1..rows {
                    self.grid_mut().erase_cells(rr, 0, cols, blank);
                }
            }
            1 => {
                for rr in 0..r {
                    self.grid_mut().erase_cells(rr, 0, cols, blank);
                }
                self.grid_mut().erase_cells(r, 0, c + 1, blank);
            }
            2 => {
                for rr in 0..rows {
                    self.grid_mut().erase_cells(rr, 0, cols, blank);
                }
                self.placements.clear();
            }
            3 => {
                let cleared = self.primary.history.len();
                self.primary.history.clear();
                if cleared > 0 {
                    self.shift_marks(cleared);
                }
                self.display_offset = 0;
            }
            _ => {}
        }
    }

    fn erase_line(&mut self, mode: u16) {
        let cols = self.cols();
        let c = self.cursor.col;
        let r = self.cursor.row;
        let blank = self.erase_blank();
        match mode {
            0 => self.grid_mut().erase_cells(r, c, cols, blank),
            1 => self.grid_mut().erase_cells(r, 0, c + 1, blank),
            2 => self.grid_mut().erase_cells(r, 0, cols, blank),
            _ => {}
        }
    }

    // ------------------------------------------------------------ cursor save

    fn save_cursor(&mut self) {
        let snap = SavedCursor {
            row: self.cursor.row,
            col: self.cursor.col,
            pen: self.pen,
            origin: self.modes.origin,
            autowrap: self.modes.autowrap,
            pending_wrap: self.cursor.pending_wrap,
            shape: self.cursor.shape,
            charset: self.charset,
            shift_out: self.shift_out,
        };
        if self.alt {
            self.saved_alt = snap;
        } else {
            self.saved_primary = snap;
        }
    }

    fn restore_cursor(&mut self) {
        let s = if self.alt {
            self.saved_alt.clone()
        } else {
            self.saved_primary.clone()
        };
        self.cursor.row = s.row;
        self.cursor.col = s.col;
        self.cursor.pending_wrap = s.pending_wrap;
        self.cursor.shape = s.shape;
        self.pen = s.pen;
        self.modes.origin = s.origin;
        self.modes.autowrap = s.autowrap;
        self.charset = s.charset;
        self.shift_out = s.shift_out;
        self.clamp_cursor();
    }

    // ------------------------------------------------------------ alt screen

    fn switch_alt(&mut self, enable: bool, clear: bool) {
        if enable {
            if !self.alt {
                self.alt = true;
                self.modes.alt_screen = true;
                self.display_offset = 0;
                // Prompt marks belong to the primary buffer only; entering the
                // alternate screen discards them for good.
                self.marks.clear();
                let (rows, cols) = (self.rows(), self.cols());
                self.alternate.resize(rows, cols);
                self.alternate.history_limit = 0;
            }
            if clear {
                self.alternate.clear();
            }
        } else if self.alt {
            if clear {
                self.alternate.clear();
            }
            self.alt = false;
            self.modes.alt_screen = false;
        }
    }

    // ------------------------------------------------------------ reset

    pub fn hard_reset(&mut self) {
        let (rows, cols) = (self.rows(), self.cols());
        self.alt = false;
        self.modes = Modes::default();
        self.pen = Attrs::default();
        self.saved_primary = SavedCursor::default();
        self.saved_alt = SavedCursor::default();
        self.cursor = Cursor::default();
        self.charset = [b'B'; 4];
        self.shift_out = false;
        self.primary.clear();
        self.alternate.clear();
        self.primary.resize(rows, cols);
        self.alternate.resize(rows, cols);
        self.reset_tabs();
        self.display_offset = 0;
        self.last_print = None;
        self.images.clear();
        self.placements.clear();
        self.kitty_pending = None;
        // Prompt marks are kept: hard reset clears the visible grids but keeps
        // the primary scrollback space and its absolute coordinates intact.
    }

    fn soft_reset(&mut self) {
        let visible = self.modes.cursor_visible;
        self.modes = Modes::default();
        self.modes.cursor_visible = visible;
        self.pen = Attrs::default();
        self.cursor.shape = CursorShape::Block;
        self.cursor.blink = false;
        self.cursor.pending_wrap = false;
        self.clamp_cursor();
        // DECSTR resets the scroll region and moves the cursor home.
        self.grid_mut().reset_margins();
        self.home();
    }

    // ------------------------------------------------------------ resize

    pub fn resize(&mut self, rows: usize, cols: usize) {
        let rows = rows.max(1);
        let cols = cols.max(1);
        let saved_pending = self.cursor.pending_wrap;
        let dropped = if self.alt {
            // Alternate screen keeps the simple truncate/pad behaviour; the
            // primary buffer still reflows underneath so leaving alt shows it
            // laid out for the new width.
            let (_, trimmed) = self.primary.reflow_resize(rows, cols, None);
            self.alternate.resize(rows, cols);
            self.cursor.row = self.cursor.row.min(rows - 1);
            self.cursor.col = self.cursor.col.min(cols - 1);
            self.cursor.pending_wrap = false;
            trimmed
        } else {
            let (mapped, trimmed) =
                self.primary
                    .reflow_resize(rows, cols, Some((self.cursor.row, self.cursor.col)));
            self.alternate.resize(rows, cols);
            if let Some((row, col, pending)) = mapped {
                self.cursor.row = row;
                self.cursor.col = col;
                self.cursor.pending_wrap = pending || (saved_pending && col == cols - 1);
            } else {
                self.cursor.row = self.cursor.row.min(rows - 1);
                self.cursor.col = self.cursor.col.min(cols - 1);
                self.cursor.pending_wrap = false;
            }
            trimmed
        };
        for saved in [&mut self.saved_primary, &mut self.saved_alt] {
            if saved.row >= rows {
                saved.row = rows - 1;
                saved.pending_wrap = false;
            }
            if saved.col >= cols {
                saved.col = cols - 1;
                saved.pending_wrap = false;
            }
        }
        // Reflow rewraps lines so a mark keeps its absolute line (it may point
        // at a different visual fragment of the same logical text). Shift by
        // the lines trimmed from history and clamp to the new buffer extent.
        self.shift_marks(dropped);
        let max_abs = self.history_len() + rows - 1;
        for m in &mut self.marks {
            m.row = m.row.min(max_abs);
        }
        self.tab_stops.truncate(cols);
        while self.tab_stops.len() < cols {
            let c = self.tab_stops.len();
            self.tab_stops.push(c % 8 == 0);
        }
        self.display_offset = self.display_offset.min(self.history_len());
    }

    // ------------------------------------------------------------ dump

    pub fn row_text(&self, row: &Row) -> String {
        let mut s = String::with_capacity(row.cells.len());
        for cell in &row.cells {
            if cell.is_continuation() {
                continue;
            }
            match self.cluster_str(cell.cluster) {
                Some(c) => s.push_str(c),
                None => s.push(cell.ch),
            }
        }
        s
    }

    pub fn screen_lines(&self) -> Vec<String> {
        self.grid()
            .rows
            .iter()
            .map(|r| self.row_text(r).trim_end().to_string())
            .collect()
    }

    pub fn history_lines(&self) -> Vec<String> {
        self.primary
            .history
            .iter()
            .map(|r| self.row_text(r).trim_end().to_string())
            .collect()
    }

    pub fn all_lines(&self) -> Vec<String> {
        let mut v = self.history_lines();
        v.extend(self.screen_lines());
        v
    }

    pub fn screen_text(&self) -> String {
        let mut s = self.screen_lines().join("\n");
        s.push('\n');
        s
    }
}

// ---------------------------------------------------------------- responses

impl Terminal {
    fn respond(&mut self, bytes: &[u8]) {
        self.responses.extend_from_slice(bytes);
    }

    fn respond_cursor(&mut self, private: bool) {
        let (rows, cols) = (self.rows(), self.cols());
        let mut row = self.cursor.row;
        if self.modes.origin {
            row = row.saturating_sub(self.grid().top);
        }
        let row = (row + 1).min(rows);
        let col = (self.cursor.col + 1).min(cols);
        let s = if private {
            format!("\x1b[?{row};{col}R")
        } else {
            format!("\x1b[{row};{col}R")
        };
        self.respond(s.as_bytes());
    }

    fn respond_color(&mut self, which: u32) {
        let c = match which {
            10 => self.default_fg,
            11 => self.default_bg,
            _ => self.cursor_color,
        };
        let (r, g, b) = match c.kind() {
            crate::color::ColorKind::Rgb => c.to_rgb(),
            _ => (0xd0, 0xd0, 0xd0),
        };
        let s = format!("\x1b]{which};rgb:{r:02x}{r:02x}/{g:02x}{g:02x}/{b:02x}{b:02x}\x1b\\");
        self.respond(s.as_bytes());
    }

    fn set_window_op(&mut self, code: u16, mode: u16) {
        match code {
            14 => {
                // Report text area size in pixels; the renderer fills real
                // values, the core reports 0.
                let s = format!("\x1b[4;{};{}t", 0, 0);
                self.respond(s.as_bytes());
            }
            18 => {
                let (rows, cols) = (self.rows(), self.cols());
                let s = format!("\x1b[8;{rows};{cols}t");
                self.respond(s.as_bytes());
            }
            22 if mode == 0 || mode == 2 => {
                // Push the current title onto the bounded title stack.
                if self.title_stack.len() >= TITLE_STACK_LIMIT {
                    self.title_stack.remove(0);
                }
                self.title_stack.push(self.title.clone());
            }
            23 if mode == 0 || mode == 2 => {
                // Restore the most recently pushed title.
                if let Some(title) = self.title_stack.pop() {
                    self.title = title;
                }
            }
            _ => {}
        }
    }
}

// ---------------------------------------------------------------- execute

impl Terminal {
    fn execute_byte(&mut self, byte: u8) {
        match byte {
            0x07 => self.bell = self.bell.wrapping_add(1),
            0x08 => {
                self.cursor.pending_wrap = false;
                self.cursor.col = self.cursor.col.saturating_sub(1);
            }
            0x09 => self.tab_forward(1),
            0x0A | 0x0B | 0x0C => {
                self.index();
                if self.modes.newline {
                    self.cursor.col = 0;
                }
            }
            0x0D => {
                self.cursor.col = 0;
                self.cursor.pending_wrap = false;
            }
            0x0E => self.shift_out = true,
            0x0F => self.shift_out = false,
            _ => {}
        }
    }
}

// ---------------------------------------------------------------- SGR

fn color_from_sub(sub: &[u16]) -> Option<Color> {
    match sub.first().copied()? {
        5 => {
            let idx = *sub.get(1)? as u8;
            Some(Color::indexed(idx))
        }
        2 => {
            if sub.len() >= 5 {
                // 38:2:<colorspace>:r:g:b
                Some(Color::rgb(sub[2] as u8, sub[3] as u8, sub[4] as u8))
            } else if sub.len() == 4 {
                // 38:2:r:g:b
                Some(Color::rgb(sub[1] as u8, sub[2] as u8, sub[3] as u8))
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Semicolon form: `38;5;n` or `38;2;r;g;b`. Returns (color, slices consumed).
fn color_from_slices(slices: &[&[u16]]) -> (Option<Color>, usize) {
    let Some(kind) = slices.first().and_then(|s| s.first()).copied() else {
        return (None, 0);
    };
    match kind {
        5 => {
            if let Some(&v) = slices.get(1).and_then(|s| s.first()) {
                (Some(Color::indexed(v as u8)), 2)
            } else {
                (None, 1)
            }
        }
        2 => {
            if slices.len() >= 4 {
                let r = slices[1][0] as u8;
                let g = slices[2][0] as u8;
                let b = slices[3][0] as u8;
                (Some(Color::rgb(r, g, b)), 4)
            } else {
                (None, slices.len())
            }
        }
        _ => (None, 1),
    }
}

impl Terminal {
    fn sgr(&mut self, params: &Params) {
        let slices: Vec<&[u16]> = params.iter().collect();
        if slices.is_empty() || (slices.len() == 1 && slices[0].is_empty()) {
            self.pen = Attrs::default();
            return;
        }
        let mut i = 0;
        while i < slices.len() {
            let s = slices[i];
            let v = s.first().copied().unwrap_or(0);
            match v {
                0 => self.pen = Attrs::default(),
                1 => self.pen.flags |= BOLD,
                2 => self.pen.flags |= DIM,
                3 => self.pen.flags |= ITALIC,
                4 => {
                    self.pen.underline = match s.get(1).copied() {
                        None | Some(1) => Underline::Single,
                        Some(0) => Underline::None,
                        Some(2) => Underline::Double,
                        Some(3) => Underline::Curly,
                        Some(4) => Underline::Dotted,
                        Some(5) => Underline::Dashed,
                        _ => Underline::Single,
                    };
                }
                5 | 6 => self.pen.flags |= BLINK,
                7 => self.pen.flags |= REVERSE,
                8 => self.pen.flags |= HIDDEN,
                9 => self.pen.flags |= STRIKE,
                21 => self.pen.underline = Underline::Double,
                22 => self.pen.flags &= !(BOLD | DIM),
                23 => self.pen.flags &= !ITALIC,
                24 => self.pen.underline = Underline::None,
                25 => self.pen.flags &= !BLINK,
                27 => self.pen.flags &= !REVERSE,
                28 => self.pen.flags &= !HIDDEN,
                29 => self.pen.flags &= !STRIKE,
                30..=37 => self.pen.fg = Color::indexed((v - 30) as u8),
                39 => self.pen.fg = Color::DEFAULT,
                40..=47 => self.pen.bg = Color::indexed((v - 40) as u8),
                49 => self.pen.bg = Color::DEFAULT,
                90..=97 => self.pen.fg = Color::indexed((v - 90 + 8) as u8),
                100..=107 => self.pen.bg = Color::indexed((v - 100 + 8) as u8),
                38 | 48 | 58 => {
                    // Colon form carries subparams inside this slice; the
                    // semicolon form spreads them over the following slices.
                    let (color, consumed) = if s.len() > 1 {
                        (color_from_sub(&s[1..]), 0)
                    } else {
                        color_from_slices(&slices[i + 1..])
                    };
                    if let Some(c) = color {
                        match v {
                            38 => self.pen.fg = c,
                            48 => self.pen.bg = c,
                            _ => {} // underline color: ignored for now
                        }
                    }
                    i += consumed;
                }
                _ => {}
            }
            i += 1;
        }
    }
}

// ---------------------------------------------------------------- modes

impl Terminal {
    fn set_mode(&mut self, params: &Params, enable: bool, private: bool) {
        let vals: Vec<u16> = params
            .iter()
            .map(|s| s.first().copied().unwrap_or(0))
            .collect();
        if private {
            for v in vals {
                match v {
                    1 => self.modes.app_cursor = enable,
                    6 => {
                        self.modes.origin = enable;
                        self.home();
                    }
                    7 => self.modes.autowrap = enable,
                    12 => self.modes.cursor_blink = enable,
                    25 => {
                        self.cursor.visible = enable;
                        self.modes.cursor_visible = enable;
                    }
                    47 => self.switch_alt(enable, false),
                    1000 => {
                        self.modes.mouse = if enable {
                            MouseMode::Click
                        } else {
                            MouseMode::None
                        }
                    }
                    1002 => {
                        self.modes.mouse = if enable {
                            MouseMode::Drag
                        } else {
                            MouseMode::None
                        }
                    }
                    1003 => {
                        self.modes.mouse = if enable {
                            MouseMode::Move
                        } else {
                            MouseMode::None
                        }
                    }
                    1004 => self.modes.focus = enable,
                    1006 => self.modes.mouse_sgr = enable,
                    1007 => self.modes.alt_scroll = enable,
                    1016 => self.modes.mouse_pixels = enable,
                    1047 => self.switch_alt(enable, true),
                    1048 => {
                        if enable {
                            self.save_cursor()
                        } else {
                            self.restore_cursor()
                        }
                    }
                    1049 => {
                        if enable {
                            self.save_cursor();
                            self.switch_alt(true, true);
                        } else if self.alt {
                            self.switch_alt(false, true);
                            self.restore_cursor();
                        }
                    }
                    2004 => self.modes.bracketed_paste = enable,
                    2026 => self.modes.sync_output = enable,
                    2027 => self.modes.unicode_mode = enable,
                    _ => {}
                }
            }
        } else {
            for v in vals {
                match v {
                    4 => self.modes.insert = enable,
                    20 => self.modes.newline = enable,
                    _ => {}
                }
            }
        }
    }

    fn set_scroll_region(&mut self, top1: u16, bottom1: u16) {
        let rows = self.rows();
        let top = (top1 as usize).saturating_sub(1);
        let bottom = if bottom1 == 0 {
            rows - 1
        } else {
            (bottom1 as usize - 1).min(rows - 1)
        };
        if top < bottom {
            self.grid_mut().top = top;
            self.grid_mut().bottom = bottom;
        } else {
            self.grid_mut().reset_margins();
        }
        self.home();
    }

    /// DECRQM reply: report whether a mode is set, reset or unsupported.
    fn report_mode(&mut self, mode: u16, private: bool) {
        let state: Option<bool> = if private {
            match mode {
                1 => Some(self.modes.app_cursor),
                6 => Some(self.modes.origin),
                7 => Some(self.modes.autowrap),
                12 => Some(self.modes.cursor_blink),
                25 => Some(self.cursor.visible && self.modes.cursor_visible),
                47 | 1047 | 1049 => Some(self.modes.alt_screen),
                1000 => Some(self.modes.mouse == MouseMode::Click),
                1002 => Some(self.modes.mouse == MouseMode::Drag),
                1003 => Some(self.modes.mouse == MouseMode::Move),
                1004 => Some(self.modes.focus),
                1006 => Some(self.modes.mouse_sgr),
                1007 => Some(self.modes.alt_scroll),
                1016 => Some(self.modes.mouse_pixels),
                2004 => Some(self.modes.bracketed_paste),
                2026 => Some(self.modes.sync_output),
                2027 => Some(self.modes.unicode_mode),
                _ => None,
            }
        } else {
            match mode {
                4 => Some(self.modes.insert),
                20 => Some(self.modes.newline),
                _ => None,
            }
        };
        let pm = match state {
            Some(true) => 1,
            Some(false) => 2,
            None => 0,
        };
        let s = if private {
            format!("\x1b[?{mode};{pm}$y")
        } else {
            format!("\x1b[{mode};{pm}$y")
        };
        self.respond(s.as_bytes());
    }

    fn set_cursor_shape(&mut self, ps: u16) {
        let (shape, blink) = match ps {
            0 | 1 => (CursorShape::Block, true),
            2 => (CursorShape::Block, false),
            3 => (CursorShape::Underline, true),
            4 => (CursorShape::Underline, false),
            5 => (CursorShape::Bar, true),
            6 => (CursorShape::Bar, false),
            _ => (CursorShape::Block, false),
        };
        self.cursor.shape = shape;
        self.cursor.blink = blink;
    }

    fn kitty_push(&mut self, flags: u16, mode: u16) {
        // CSI > flags ; mode u. mode 1 = set, 2 = add, 3 = remove.
        let flags = flags as u32;
        self.modes.kitty_keyboard = match mode {
            2 => self.modes.kitty_keyboard | flags,
            3 => self.modes.kitty_keyboard & !flags,
            _ => flags,
        };
    }
}

// ---------------------------------------------------------------- OSC

fn sanitize_title(bytes: &[u8]) -> String {
    let mut s = String::new();
    for &b in bytes {
        match b {
            0x00..=0x1f | 0x7f => {}
            _ => s.push(b as char),
        }
    }
    // OSC payloads are usually UTF-8; rebuild from the raw bytes if possible.
    if let Ok(utf8) = std::str::from_utf8(bytes) {
        s = utf8.chars().filter(|c| !c.is_control()).collect();
    }
    s.chars().take(512).collect()
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let hi = (b[i + 1] as char).to_digit(16);
            let lo = (b[i + 2] as char).to_digit(16);
            if let (Some(hi), Some(lo)) = (hi, lo) {
                out.push((hi * 16 + lo) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn is_local_host(host: &str) -> bool {
    if host.is_empty() || host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1" {
        return true;
    }
    for var in ["HOSTNAME", "COMPUTERNAME"] {
        if let Ok(local) = std::env::var(var) {
            if !local.is_empty() && host.eq_ignore_ascii_case(local.trim()) {
                return true;
            }
        }
    }
    #[cfg(unix)]
    if let Ok(local) = std::fs::read_to_string("/etc/hostname") {
        let local = local.trim();
        if !local.is_empty() && host.eq_ignore_ascii_case(local) {
            return true;
        }
    }
    false
}

fn parse_cwd(bytes: &[u8]) -> Option<String> {
    let s = std::str::from_utf8(bytes).ok()?;
    let rest = s.strip_prefix("file://")?;
    let (host, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => return None,
    };
    if !is_local_host(host) {
        return None;
    }
    let path = percent_decode(path);
    if path.is_empty()
        || path.contains('\0')
        || path.starts_with("//")
        || path.starts_with("\\\\")
        || path.contains("\\\\")
    {
        return None;
    }
    Some(path)
}

fn parse_x_color(s: &[u8]) -> Option<(u8, u8, u8)> {
    let s = std::str::from_utf8(s).ok()?;
    let hex = s.strip_prefix("rgb:").or_else(|| s.strip_prefix("RGB:"))?;
    let mut parts = hex.split('/');
    let mut vals = [0u8; 3];
    for (i, p) in parts.by_ref().enumerate() {
        if i >= 3 || p.is_empty() || p.len() > 4 {
            return None;
        }
        let v = u32::from_str_radix(p, 16).ok()?;
        let max = (1u32 << (4 * p.len() as u32)) - 1;
        vals[i] = ((v * 255 + max / 2) / max) as u8;
    }
    if parts.next().is_some() {
        return None;
    }
    Some((vals[0], vals[1], vals[2]))
}

/// Color spec accepted by OSC 4: X11 `rgb:rr/gg/bb` or `#rrggbb`.
fn parse_color_spec(s: &[u8]) -> Option<Color> {
    if let Some(hex) = s.strip_prefix(b"#") {
        if hex.len() != 6 || !hex.iter().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let s = std::str::from_utf8(hex).ok()?;
        let r = u8::from_str_radix(&s[0..2], 16).ok()?;
        let g = u8::from_str_radix(&s[2..4], 16).ok()?;
        let b = u8::from_str_radix(&s[4..6], 16).ok()?;
        Some(Color::rgb(r, g, b))
    } else {
        let (r, g, b) = parse_x_color(s)?;
        Some(Color::rgb(r, g, b))
    }
}

fn parse_index(s: &[u8]) -> Option<usize> {
    std::str::from_utf8(s)
        .ok()?
        .trim()
        .parse::<usize>()
        .ok()
        .filter(|&i| i < 256)
}

fn decode_base64(input: &[u8]) -> Vec<u8> {
    const TABLE: [u8; 256] = {
        let mut t = [0xFFu8; 256];
        let mut i = 0;
        while i < 64 {
            let c = if i < 26 {
                b'A' + i as u8
            } else if i < 52 {
                b'a' + (i - 26) as u8
            } else if i < 62 {
                b'0' + (i - 52) as u8
            } else if i == 62 {
                b'+'
            } else {
                b'/'
            };
            t[c as usize] = i as u8;
            i += 1;
        }
        t
    };
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut acc: u32 = 0;
    let mut bits = 0u32;
    for &b in input {
        if b == b'=' {
            break;
        }
        let v = TABLE[b as usize];
        if v == 0xFF {
            continue;
        }
        acc = (acc << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    out
}

fn join_osc_params(params: &[&[u8]], from: usize) -> Vec<u8> {
    let Some(slice) = params.get(from..) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (i, part) in slice.iter().enumerate() {
        if i > 0 {
            out.push(b';');
        }
        out.extend_from_slice(part);
    }
    out
}

impl Terminal {
    fn intern_link(&mut self, uri: String) -> u32 {
        const MAX_LINKS: usize = 4096;
        const MAX_LINK_BYTES: usize = 4096;
        if uri.len() > MAX_LINK_BYTES {
            return 0;
        }
        if let Some(&id) = self.link_map.get(&uri) {
            return id;
        }
        if self.hyperlinks.len() >= MAX_LINKS {
            return 0;
        }
        self.hyperlinks.push(uri.clone());
        let id = self.hyperlinks.len() as u32;
        self.link_map.insert(uri, id);
        id
    }

    fn osc8(&mut self, params: &[&[u8]]) {
        let uri = join_osc_params(params, 2);
        if uri.is_empty() {
            self.pen.hyperlink = 0;
        } else {
            let uri = String::from_utf8_lossy(&uri).to_string();
            let id = self.intern_link(uri);
            self.pen.hyperlink = id;
        }
    }

    fn osc52(&mut self, params: &[&[u8]]) {
        let selection = params
            .get(1)
            .and_then(|s| s.first())
            .copied()
            .unwrap_or(b'c') as char;
        let data = params.get(2).copied().unwrap_or(b"");
        if data.is_empty() {
            return;
        }
        let decoded = decode_base64(data);
        if decoded.len() > 8 * 1024 * 1024 {
            return;
        }
        self.clipboard = Some(ClipboardReq {
            selection,
            data: decoded,
        });
    }

    fn osc_color(&mut self, which: u32, params: &[&[u8]]) {
        let p = params.get(1).copied().unwrap_or(b"");
        if p == b"?" {
            self.respond_color(which);
            return;
        }
        if let Some((r, g, b)) = parse_x_color(p) {
            let c = Color::rgb(r, g, b);
            match which {
                10 => self.default_fg = c,
                11 => self.default_bg = c,
                12 => self.cursor_color = c,
                _ => {}
            }
        }
    }

    /// OSC 4: set or query palette entries, given as index;spec pairs.
    fn osc_palette(&mut self, params: &[&[u8]]) {
        let mut i = 1;
        while i + 1 < params.len() {
            let Some(idx) = parse_index(params[i]) else {
                i += 2;
                continue;
            };
            let spec = params[i + 1];
            if spec == b"?" {
                let c = self.palette[idx].unwrap_or_else(|| {
                    let (r, g, b) = crate::color::indexed_rgb(idx as u8);
                    Color::rgb(r, g, b)
                });
                let (r, g, b) = match c.kind() {
                    crate::color::ColorKind::Rgb => c.to_rgb(),
                    crate::color::ColorKind::Indexed => crate::color::indexed_rgb(c.index()),
                    crate::color::ColorKind::Default => (0xd0, 0xd0, 0xd0),
                };
                let s =
                    format!("\x1b]4;{idx};rgb:{r:02x}{r:02x}/{g:02x}{g:02x}/{b:02x}{b:02x}\x1b\\");
                self.respond(s.as_bytes());
            } else if let Some(c) = parse_color_spec(spec) {
                self.palette[idx] = Some(c);
            }
            i += 2;
        }
    }

    /// OSC 104: reset the whole palette, or the listed entries.
    fn osc_reset_palette(&mut self, params: &[&[u8]]) {
        if params.len() <= 1 {
            self.palette = [None; 256];
            return;
        }
        for p in &params[1..] {
            if let Some(idx) = parse_index(p) {
                self.palette[idx] = None;
            }
        }
    }

    fn osc_dispatch_impl(&mut self, params: &[&[u8]]) {
        let Some(first) = params.first() else { return };
        let num = std::str::from_utf8(first)
            .ok()
            .and_then(|s| s.parse::<u32>().ok());
        let Some(num) = num else { return };
        match num {
            0 | 2 => {
                if params.len() > 1 {
                    let raw = join_osc_params(params, 1);
                    self.title = sanitize_title(&raw);
                }
            }
            4 => self.osc_palette(params),
            7 => {
                if params.len() > 1 {
                    let raw = join_osc_params(params, 1);
                    self.cwd = parse_cwd(&raw);
                }
            }
            8 => self.osc8(params),
            9 => {
                // OSC 9;4;... is the Windows Terminal / ConEmu progress bar;
                // ignore it instead of turning it into a notification.
                if params.get(1) == Some(&b"4".as_slice()) {
                    return;
                }
                if params.len() > 1 {
                    let raw = join_osc_params(params, 1);
                    self.notify = Some(String::from_utf8_lossy(&raw).to_string());
                }
            }
            10 | 11 | 12 => self.osc_color(num, params),
            52 => self.osc52(params),
            104 => self.osc_reset_palette(params),
            110 => self.default_fg = FACTORY_FG,
            111 => self.default_bg = FACTORY_BG,
            112 => self.cursor_color = FACTORY_CURSOR,
            133 => {
                if let Some(k) = params.get(1).and_then(|s| s.first()).copied() {
                    self.push_mark(k);
                }
            }
            777 => {
                // 777;notify;title;body
                if params.len() >= 4 {
                    let raw = join_osc_params(params, 3);
                    self.notify = Some(String::from_utf8_lossy(&raw).to_string());
                } else if let Some(p) = params.get(2) {
                    self.notify = Some(String::from_utf8_lossy(p).to_string());
                }
            }
            _ => {}
        }
    }
}

// ---------------------------------------------------------------- handler

impl Perform for Terminal {
    fn print(&mut self, c: char) {
        Terminal::print(self, c);
    }

    fn execute(&mut self, byte: u8) {
        self.execute_byte(byte);
    }

    fn csi_dispatch(&mut self, params: &Params, intermediates: &[u8], ignore: bool, action: char) {
        if ignore {
            return;
        }
        let inter = intermediates.first().copied().unwrap_or(0);
        let p = |i: usize| -> u16 {
            params
                .iter()
                .nth(i)
                .and_then(|s| s.first())
                .copied()
                .unwrap_or(0)
        };
        let p_or = |i: usize, d: u16| -> u16 {
            match p(i) {
                0 => d,
                v => v,
            }
        };
        let n = |i: usize| -> usize { p_or(i, 1) as usize };

        // DECRQM: CSI Ps $ p (ANSI) and CSI ? Ps $ p (private).
        if action == 'p' && intermediates.contains(&b'$') {
            let private = intermediates.contains(&b'?');
            self.report_mode(p(0), private);
            return;
        }

        // Sequences whose meaning depends on an intermediate byte.
        match (action, inter) {
            ('q', b' ') | ('q', 0) => {
                self.set_cursor_shape(p(0));
                return;
            }
            ('q', b'>') => {
                self.respond(b"\x1bP>|littera 0.1\x1b\\");
                return;
            }
            ('p', b'!') => {
                self.soft_reset();
                return;
            }
            ('c', b'>') => {
                self.respond(b"\x1b[>0;10;1c");
                return;
            }
            ('u', b'>') => {
                self.kitty_push(p(0), p(1));
                return;
            }
            ('u', b'=') => {
                self.kitty_push(p(0), 1);
                return;
            }
            ('u', b'<') => {
                self.modes.kitty_keyboard = 0;
                return;
            }
            ('u', b'?') => {
                let s = format!("\x1b[?{}u", self.modes.kitty_keyboard);
                self.respond(s.as_bytes());
                return;
            }
            ('n', b'?') => {
                if p(0) == 6 {
                    self.respond_cursor(true);
                }
                return;
            }
            _ => {}
        }

        // Reject any unhandled intermediate/private-prefix byte so private
        // sequences such as `CSI >4;2m` (modifyOtherKeys) are never executed
        // as public SGR or cursor commands.
        if !intermediates.is_empty() {
            if intermediates == b"?" {
                match action {
                    'h' => self.set_mode(params, true, true),
                    'l' => self.set_mode(params, false, true),
                    _ => {}
                }
            }
            return;
        }

        match action {
            'A' => self.cursor_up(n(0)),
            'B' => self.cursor_down(n(0)),
            'C' => self.cursor_forward(n(0)),
            'D' => self.cursor_back(n(0)),
            'E' => {
                self.cursor_down(n(0));
                self.cursor.col = 0;
                self.cursor.pending_wrap = false;
            }
            'F' => {
                self.cursor_up(n(0));
                self.cursor.col = 0;
                self.cursor.pending_wrap = false;
            }
            'G' | '`' => {
                let cols = self.cols();
                self.cursor.col = (n(0) - 1).min(cols - 1);
                self.cursor.pending_wrap = false;
            }
            'H' | 'f' => self.cursor_pos(n(0) as usize, p_or(1, 1) as usize),
            'I' => self.tab_forward(n(0)),
            'J' => self.erase_display(p(0)),
            'K' => self.erase_line(p(0)),
            'L' => {
                let (r, lines) = (self.cursor.row, n(0));
                let blank = self.erase_blank();
                self.grid_mut().insert_lines_with(r, lines, blank);
                self.cursor.col = 0;
                self.cursor.pending_wrap = false;
            }
            'M' => {
                let (r, lines) = (self.cursor.row, n(0));
                let blank = self.erase_blank();
                self.grid_mut().delete_lines_with(r, lines, blank);
                self.cursor.col = 0;
                self.cursor.pending_wrap = false;
            }
            'P' => {
                let (r, c, count) = (self.cursor.row, self.cursor.col, n(0));
                let blank = self.erase_blank();
                self.grid_mut().delete_cells(r, c, count, blank);
            }
            'S' => {
                let lines = n(0);
                self.scroll_screen_up(lines);
            }
            'T' => {
                let lines = n(0);
                let blank = self.erase_blank();
                self.grid_mut().scroll_down_with(lines, blank);
            }
            'X' => {
                let (r, c, count) = (self.cursor.row, self.cursor.col, n(0));
                let cols = self.cols();
                let blank = self.erase_blank();
                self.grid_mut()
                    .erase_cells(r, c, (c + count).min(cols), blank);
            }
            'Z' => self.tab_backward(n(0)),
            '@' => {
                let (r, c, count) = (self.cursor.row, self.cursor.col, n(0));
                let blank = self.erase_blank();
                self.grid_mut().insert_cells(r, c, count, blank);
            }
            'b' => {
                // REP repeats the last printed character.
                if let Some((ch, _w)) = self.last_print {
                    let count = n(0).min(65535) as usize;
                    for _ in 0..count {
                        self.repeat_print(ch);
                    }
                }
            }
            'c' => {
                if p(0) == 0 {
                    self.respond(b"\x1b[?62;1;2;6;9;15;22c");
                }
            }
            'd' => {
                let rows = self.rows();
                let mut row = n(0) - 1;
                if self.modes.origin {
                    let top = self.grid().top;
                    let bottom = self.grid().bottom.min(rows - 1);
                    row = (row + top).min(bottom);
                }
                self.cursor.row = row.min(rows - 1);
                self.cursor.pending_wrap = false;
            }
            'e' => self.cursor_down(n(0)),
            'g' => match p(0) {
                0 => {
                    let c = self.cursor.col;
                    if let Some(slot) = self.tab_stops.get_mut(c) {
                        *slot = false;
                    }
                }
                3 => self.tab_stops.iter_mut().for_each(|s| *s = false),
                _ => {}
            },
            'h' => self.set_mode(params, true, inter == b'?'),
            'l' => self.set_mode(params, false, inter == b'?'),
            'm' => self.sgr(params),
            'n' => match p(0) {
                5 => self.respond(b"\x1b[0n"),
                6 => self.respond_cursor(false),
                _ => {}
            },
            'r' => self.set_scroll_region(p(0), p(1)),
            's' => {
                if params.is_empty() || p(0) == 0 {
                    self.save_cursor();
                }
            }
            'u' => self.restore_cursor(),
            't' => self.set_window_op(p(0), p(1)),
            _ => {}
        }
    }

    fn esc_dispatch(&mut self, intermediates: &[u8], ignore: bool, byte: u8) {
        if ignore {
            return;
        }
        let inter = intermediates.first().copied().unwrap_or(0);
        // Charset designation: ESC ( final, ESC ) final, ESC * final, ESC + final.
        if matches!(inter, b'(' | b')' | b'*' | b'+') {
            let idx = match inter {
                b'(' => 0,
                b')' => 1,
                b'*' => 2,
                _ => 3,
            };
            self.charset[idx] = byte;
            return;
        }
        match (byte, inter) {
            (b'7', _) => self.save_cursor(),
            (b'8', b'#') => {
                // DECALN: fill screen with 'E'.
                let (rows, cols) = (self.rows(), self.cols());
                let cell = Cell::new('E', Attrs::default());
                for rr in 0..rows {
                    let row = self.grid_mut().row_mut(rr);
                    row.clear();
                    for c in 0..cols {
                        row.set(c, cell);
                    }
                }
            }
            (b'8', _) => self.restore_cursor(),
            (b'D', _) => self.index(),
            (b'E', _) => {
                self.cursor.col = 0;
                self.index();
            }
            (b'M', _) => self.reverse_index(),
            (b'H', _) => {
                let c = self.cursor.col;
                if let Some(slot) = self.tab_stops.get_mut(c) {
                    *slot = true;
                }
            }
            (b'c', _) => self.hard_reset(),
            (b'=', _) => self.modes.app_keypad = true,
            (b'>', _) => self.modes.app_keypad = false,
            _ => {}
        }
    }

    fn osc_dispatch(&mut self, params: &[&[u8]], _bell_terminated: bool) {
        self.osc_dispatch_impl(params);
    }

    fn terminated(&self) -> bool {
        self.modes.sync_output
    }
}

impl Terminal {
    fn repeat_print(&mut self, c: char) {
        // Same as print but without charset remapping (c is already mapped).
        let w = UnicodeWidthChar::width(c).unwrap_or(0);
        if w == 0 {
            self.attach_combining(c);
            return;
        }
        let cols = self.cols();
        if cols == 0 || w > cols {
            return;
        }
        if self.cursor.pending_wrap {
            self.cursor.pending_wrap = false;
            if self.modes.autowrap {
                let r = self.cursor.row;
                self.grid_mut().row_mut(r).wrapped = true;
                self.cursor.col = 0;
                self.index();
            }
        }
        if w == 2 && self.cursor.col + 2 > cols {
            if self.modes.autowrap {
                let r = self.cursor.row;
                let c0 = self.cursor.col;
                let had_cell = self.grid().row(r).len() > c0;
                let blank = self.erase_blank();
                let row = self.grid_mut().row_mut(r);
                if had_cell {
                    row.set(c0, blank);
                }
                row.wrapped = true;
                self.cursor.col = 0;
                self.index();
            } else {
                self.cursor.col = cols - 2;
            }
        }
        let (r, col) = (self.cursor.row, self.cursor.col);
        let attrs = self.pen;
        self.clear_wide_overlap(r, col, w);
        let row = self.grid_mut().row_mut(r);
        row.set(
            col,
            Cell {
                ch: c,
                attrs,
                cluster: 0,
            },
        );
        if w == 2 {
            row.set(col + 1, Cell::continuation(attrs));
        }
        let next = col + w;
        if next >= cols {
            self.cursor.col = cols - 1;
            self.cursor.pending_wrap = self.modes.autowrap;
        } else {
            self.cursor.col = next;
        }
    }
}

/// DEC special graphics (charset '0').
fn dec_special(c: char) -> char {
    match c {
        '`' => '◆',
        'a' => '▒',
        'b' => '␉',
        'c' => '␌',
        'd' => '␍',
        'e' => '␊',
        'f' => '°',
        'g' => '±',
        'h' => '␤',
        'i' => '␋',
        'j' => '┘',
        'k' => '┐',
        'l' => '┌',
        'm' => '└',
        'n' => '┼',
        'o' => '⎺',
        'p' => '⎻',
        'q' => '─',
        'r' => '⎼',
        's' => '⎽',
        't' => '├',
        'u' => '┤',
        'v' => '┴',
        'w' => '┬',
        'x' => '│',
        'y' => '≤',
        'z' => '≥',
        '{' => 'π',
        '|' => '≠',
        '}' => '£',
        '~' => '·',
        _ => c,
    }
}
