//! Windowed application: event loop, GPU surface, tabs and input.

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use littera_config::Config;
use littera_hints::{Hint, HintKind, HintPress};
use littera_input::{
    Key, KeyKind, Mods, MouseAction, MouseButton as IMouse, encode_key, encode_mouse,
};
use littera_render::{
    Footer, FrameInfo, HintLabel, RenderConfig, Renderer, SearchView, TabBarView, Theme, ViewState,
};
use littera_select::{Point, Selection, SelectionKind};
use littera_vi::{ViAction, ViMode};
use littera_vt::{Color, MouseMode};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, Ime, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy};
use winit::keyboard::ModifiersState;
use winit::window::{CursorIcon, Fullscreen, UserAttentionType, Window, WindowId};

use crate::edit::LineEditor;
use crate::gpu;
use crate::keys::{self, Action, Binding, BindingMode};
use crate::search::{self, SearchState};
use crate::tabs::{Tabs, shell_command};
use crate::{Options, UserEvent};

pub fn render_config(cfg: &Config) -> RenderConfig {
    let mut theme = Theme::default();
    let hex = |s: &str, fallback: Color| match littera_config::parse_hex_color(s) {
        Some((r, g, b)) => Color::rgb(r, g, b),
        None => fallback,
    };
    theme.fg = hex(&cfg.theme.foreground, theme.fg);
    theme.bg = hex(&cfg.theme.background, theme.bg);
    theme.cursor = hex(&cfg.theme.cursor, theme.cursor);
    theme.selection = hex(&cfg.theme.selection, theme.selection);
    if cfg.theme.palette.len() == 16 {
        for (i, s) in cfg.theme.palette.iter().enumerate() {
            if let Some((r, g, b)) = littera_config::parse_hex_color(s) {
                theme.palette[i] = Color::rgb(r, g, b);
            }
        }
    }
    RenderConfig {
        font_family: cfg.font.family.clone(),
        font_size: cfg.font.size,
        line_height: cfg.font.line_height,
        padding_x: cfg.window.padding_x,
        padding_y: cfg.window.padding_y,
        theme,
        ligatures: cfg.font.ligatures,
        font_offset_x: cfg.font.offset_x,
        font_offset_y: cfg.font.offset_y,
        glyph_offset_x: cfg.font.glyph_offset_x,
        glyph_offset_y: cfg.font.glyph_offset_y,
        bold_bright: cfg.font.bold_bright,
    }
}

struct WindowState {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    renderer: Renderer,
    scale: f32,
}

/// Active hints overlay.
struct HintsState {
    hints: Vec<Hint>,
    typed: String,
    /// Indices of the hints that still match `typed`.
    visible: Vec<usize>,
}

pub struct App {
    opts: Options,
    config: Config,
    config_path: Option<PathBuf>,
    config_mtime: Option<SystemTime>,
    last_config_check: Instant,
    initial_font_size: f32,
    render_cfg: RenderConfig,
    keymap: Vec<Binding>,
    proxy: EventLoopProxy<UserEvent>,
    tabs: Tabs,
    window: Option<WindowState>,
    mods: ModifiersState,
    selection: Option<Selection>,
    drag_anchor: Option<Point>,
    click: Option<(Instant, Point, u8)>,
    cursor_pos: (f64, f64),
    mouse_down: bool,
    mouse_button: Option<IMouse>,
    ime_suppress_text: bool,
    frames: u64,
    last_frame: FrameInfo,
    exit_at: Option<Instant>,
    cmd_exit_at: Option<Instant>,
    command_launched: bool,
    focused: bool,
    ever_focused: bool,
    title: String,
    search: SearchState,
    vi: ViMode,
    hints: Option<HintsState>,
    status: Option<String>,
    status_until: Option<Instant>,
    pending_exit: Option<Instant>,
    tab_close_hover: Option<usize>,
    bell_until: Option<Instant>,
    last_bell_cmd: Option<Instant>,
    last_input: Instant,
    last_blink_on: bool,
    cursor_hidden: bool,
    search_saved_offset: Option<usize>,
    /// Shared clipboard handle kept alive on X11 so copied text persists.
    clipboard: Option<arboard::Clipboard>,
    /// Inline editor shown in the footer while renaming the active tab.
    rename_editor: Option<LineEditor>,
    /// Pending confirmation prompt shown in the footer (unsafe link or multiline paste).
    pending_confirm: Option<PendingConfirm>,
    /// True while the pointer rests on a cell with an OSC 8 hyperlink.
    link_hover: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum PendingConfirm {
    OpenTarget(String),
    Paste(String),
}

impl PendingConfirm {
    fn prompt(&self) -> String {
        match self {
            PendingConfirm::OpenTarget(target) => {
                let shown: String = target
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(80)
                    .collect();
                let ellipsis = if target.chars().count() > 80 {
                    "..."
                } else {
                    ""
                };
                format!("Open \"{shown}{ellipsis}\"? (y/N)")
            }
            PendingConfirm::Paste(text) => {
                let lines = text.lines().count().max(2);
                format!("Paste {lines} lines without bracketed paste? (y/N)")
            }
        }
    }
}

impl App {
    pub fn new(opts: Options, config: Config, proxy: EventLoopProxy<UserEvent>) -> App {
        let config_path = opts.config.clone().or_else(Config::default_path);
        let config_mtime = config_path
            .as_ref()
            .and_then(|p| std::fs::metadata(p).ok())
            .and_then(|m| m.modified().ok());
        let (keymap, warnings) = keys::build_keymap(&config.keybindings);
        for w in warnings {
            eprintln!("littera: {w}");
        }
        let render_cfg = render_config(&config);
        let initial_font_size = config.font.size;
        App {
            opts,
            config,
            config_path,
            config_mtime,
            last_config_check: Instant::now(),
            initial_font_size,
            render_cfg,
            keymap,
            proxy,
            tabs: Tabs::new(),
            window: None,
            mods: ModifiersState::empty(),
            selection: None,
            drag_anchor: None,
            click: None,
            cursor_pos: (0.0, 0.0),
            mouse_down: false,
            mouse_button: None,
            ime_suppress_text: false,
            frames: 0,
            last_frame: Default::default(),
            exit_at: None,
            cmd_exit_at: None,
            command_launched: false,
            focused: true,
            ever_focused: false,
            title: String::new(),
            search: SearchState::new(),
            vi: ViMode::new(),
            hints: None,
            status: None,
            status_until: None,
            pending_exit: None,
            tab_close_hover: None,
            bell_until: None,
            last_bell_cmd: None,
            last_input: Instant::now(),
            last_blink_on: true,
            cursor_hidden: false,
            search_saved_offset: None,
            clipboard: None,
            rename_editor: None,
            pending_confirm: None,
            link_hover: false,
        }
    }

    fn request_redraw(&self) {
        if let Some(ws) = &self.window {
            ws.window.request_redraw();
        }
    }

    fn set_status(&mut self, msg: impl Into<String>, ms: u64) {
        self.status = Some(msg.into());
        self.status_until = Some(Instant::now() + Duration::from_millis(ms));
        self.request_redraw();
    }

    // ---------------------------------------------------------- render config

    /// Rebuild the renderer config from `self.config` (plus the bell flash, if
    /// active), recompute metrics and resize every terminal to the new grid.
    fn apply_render_config(&mut self) {
        let base = render_config(&self.config);
        self.render_cfg = base.clone();
        let flashing = self.bell_until.is_some_and(|t| Instant::now() < t);
        let rc = if flashing {
            self.flash_config(&base)
        } else {
            base
        };
        if let Some(ws) = &mut self.window {
            apply_windows_dwm(&ws.window, &self.config.window.backdrop);
            ws.renderer.set_config(&rc);
            ws.renderer
                .resize(ws.config.width, ws.config.height, ws.scale);
            let (cols, rows) = ws.renderer.grid_size(ws.config.width, ws.config.height);
            for tab in self.tabs.tabs.iter_mut() {
                tab.resize(cols, rows);
            }
        }
        self.apply_resize_increments();
        self.request_redraw();
    }

    /// Base render config with the bell color mixed into the background.
    fn flash_config(&self, base: &RenderConfig) -> RenderConfig {
        flash_config_with(base, &self.config.bell.color)
    }

    /// Push the current renderer config (with or without the bell flash).
    fn push_render_config(&mut self) {
        let now = Instant::now();
        let flashing = self.bell_until.is_some_and(|t| now < t);
        let base = self.render_cfg.clone();
        let rc = if flashing {
            self.flash_config(&base)
        } else {
            base
        };
        if let Some(ws) = &mut self.window {
            ws.renderer.set_config(&rc);
        }
    }

    fn apply_resize_increments(&self) {
        let Some(ws) = &self.window else { return };
        if self.config.resize_increments {
            let (cw, ch) = ws.renderer.cell_size();
            let s = if ws.scale > 0.0 { ws.scale } else { 1.0 };
            if cw > 0.0 && ch > 0.0 {
                ws.window.set_resize_increments(Some(LogicalSize::new(
                    (cw / s) as f64,
                    (ch / s) as f64,
                )));
            }
        } else {
            ws.window.set_resize_increments(None::<LogicalSize<f64>>);
        }
    }

    fn zoom_font(&mut self, delta: i32, reset: bool) {
        let current = self.config.font.size;
        let target = if reset {
            self.initial_font_size
        } else {
            (current + delta as f32).clamp(6.0, 48.0)
        };
        if (target - current).abs() < 0.01 {
            return;
        }
        self.config.font.size = target;
        self.apply_render_config();
    }

    // ---------------------------------------------------------- hot reload

    fn config_changed(&self) -> bool {
        let Some(path) = &self.config_path else {
            return false;
        };
        let mtime = std::fs::metadata(path).ok().and_then(|m| m.modified().ok());
        mtime != self.config_mtime
    }

    fn check_config(&mut self) {
        if !self.config_changed() {
            return;
        }
        self.last_config_check = Instant::now();
        let Some(path) = self.config_path.clone() else {
            return;
        };
        self.config_mtime = std::fs::metadata(&path)
            .ok()
            .and_then(|m| m.modified().ok());
        match Config::load(&path) {
            Ok((cfg, warnings)) => {
                for w in warnings {
                    eprintln!("littera: config warning: {w}");
                }
                self.apply_config(cfg);
            }
            Err(e) => {
                // Keep the old config and show the error in the footer.
                self.set_status(format!("config: {e}"), 3000);
            }
        }
    }

    fn apply_config(&mut self, cfg: Config) {
        self.config = cfg;
        // Zoom resets go back to the configured base size.
        self.initial_font_size = self.config.font.size;
        let (keymap, warnings) = keys::build_keymap(&self.config.keybindings);
        for w in warnings {
            eprintln!("littera: {w}");
        }
        self.keymap = keymap;
        if !self.config.vi && self.vi.active() {
            self.vi.exit();
        }
        self.apply_render_config();
    }

    // ---------------------------------------------------------- tab bar / grid

    fn resync_grid_all(&mut self) {
        let Some(ws) = self.window.as_ref() else {
            return;
        };
        let (cols, rows) = ws.renderer.grid_size(ws.config.width, ws.config.height);
        for tab in self.tabs.tabs.iter_mut() {
            tab.resize(cols, rows);
        }
    }

    /// Show the tab bar when more than one tab exists and refit the grid.
    fn sync_tab_bar(&mut self) {
        let show = self.tabs.len() > 1;
        if let Some(ws) = &mut self.window {
            ws.renderer.set_tab_bar(show);
        }
        if !show {
            self.tab_close_hover = None;
        }
        self.resync_grid_all();
        self.request_redraw();
    }

    /// Hit test on the tab bar strip (physical coordinates).
    /// Returns the tab index and whether the pointer is over its close cells.
    fn tab_bar_hit(&self, x: f64, y: f64) -> Option<(usize, bool)> {
        let ws = self.window.as_ref()?;
        ws.renderer
            .tab_bar_hit(ws.config.width, self.tabs.len(), x, y)
    }

    fn activate_tab(&mut self, index: usize) {
        if index >= self.tabs.len() || index == self.tabs.active {
            return;
        }
        self.tabs.active = index;
        self.selection = None;
        self.drag_anchor = None;
        self.click = None;
        if self.vi.active() {
            self.vi.exit();
        }
        self.request_redraw();
    }

    fn close_tab_index(&mut self, event_loop: &ActiveEventLoop, index: usize) {
        let had = self.tabs.close_at(index);
        if had {
            self.selection = None;
            self.drag_anchor = None;
            self.click = None;
            if self.vi.active() {
                self.vi.exit();
            }
            self.sync_tab_bar();
        } else {
            self.request_quit(event_loop);
        }
    }

    // ---------------------------------------------------------- bell / notify

    /// Run the configured bell command in the background (rate-limited to
    /// prevent process storms from rapid BEL/OSC output). `notify` is exposed
    /// as LITTERA_NOTIFY for OSC 9/777 notifications.
    fn run_bell_command(&mut self, notify: Option<&str>) {
        let now = Instant::now();
        if self
            .last_bell_cmd
            .is_some_and(|t| now.duration_since(t) < Duration::from_millis(500))
        {
            return;
        }
        let Some(cmd) = self.config.bell.command.clone() else {
            return;
        };
        if cmd.trim().is_empty() {
            return;
        }
        let argv = shell_command(&cmd);
        if argv.is_empty() {
            return;
        }
        self.last_bell_cmd = Some(now);
        let mut c = Command::new(&argv[0]);
        c.args(&argv[1..]);
        if let Some(text) = notify {
            c.env("LITTERA_NOTIFY", text);
        }
        let _ = c
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    }

    fn ring_bell(&mut self) {
        self.run_bell_command(None);
        if self.config.bell.duration_ms > 0 {
            self.bell_until =
                Some(Instant::now() + Duration::from_millis(self.config.bell.duration_ms));
            self.push_render_config();
            self.request_redraw();
        }
    }

    /// Show an OSC 9/777 notification: footer text for 3 s, taskbar/window
    /// attention and the optional bell command with LITTERA_NOTIFY set.
    fn show_notification(&mut self, text: &str) {
        self.set_status(text.to_string(), 3000);
        if let Some(ws) = &self.window {
            ws.window
                .request_user_attention(Some(UserAttentionType::Informational));
        }
        self.run_bell_command(Some(text));
    }

    // ---------------------------------------------------------- clipboard

    fn clipboard(&mut self) -> Option<&mut arboard::Clipboard> {
        if self.clipboard.is_none() {
            match arboard::Clipboard::new() {
                Ok(cb) => self.clipboard = Some(cb),
                Err(e) => {
                    eprintln!("littera: clipboard unavailable: {e}");
                    return None;
                }
            }
        }
        self.clipboard.as_mut()
    }

    fn copy_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        if let Some(cb) = self.clipboard() {
            if cb.set_text(text).is_err() {
                eprintln!("littera: cannot write the clipboard");
            }
        }
    }

    fn copy_selection(&mut self) {
        let (Some(sel), Some(tab)) = (self.selection, self.tabs.active()) else {
            return;
        };
        let text = sel.text(&tab.term);
        self.copy_text(&text);
    }

    fn copy_if_auto(&mut self) {
        if self.config.selection.save_to_clipboard {
            self.copy_selection();
        }
    }

    fn paste(&mut self) {
        let Some(cb) = self.clipboard() else { return };
        let Ok(text) = cb.get_text() else { return };
        let clean = sanitize_paste(&text);
        if clean.is_empty() {
            return;
        }
        let Some(tab) = self.tabs.active_mut() else {
            return;
        };
        if tab.term.modes.bracketed_paste {
            tab.write(b"\x1b[200~");
            tab.write(clean.as_bytes());
            tab.write(b"\x1b[201~");
        } else if paste_needs_confirm(&clean) {
            self.pending_confirm = Some(PendingConfirm::Paste(clean));
            self.request_redraw();
        } else {
            tab.write(clean.as_bytes());
        }
    }

    fn open_target(&mut self, target: &str) {
        if is_safe_url_scheme(target) {
            open_with_system(target);
        } else {
            self.pending_confirm = Some(PendingConfirm::OpenTarget(target.to_string()));
            self.request_redraw();
        }
    }

    fn on_confirm_key(&mut self, key: Key, mods: Mods) -> bool {
        let Some(pending) = self.pending_confirm.take() else {
            return false;
        };
        let accepted = !mods.ctrl
            && !mods.alt
            && !mods.super_key
            && matches!(key, Key::Char('y') | Key::Char('Y') | Key::Enter);
        if accepted {
            match pending {
                PendingConfirm::OpenTarget(target) => open_with_system(&target),
                PendingConfirm::Paste(text) => {
                    if let Some(tab) = self.tabs.active_mut() {
                        tab.write(text.as_bytes());
                    }
                }
            }
        }
        self.request_redraw();
        true
    }

    // ---------------------------------------------------------- prompts (OSC 133)

    /// Jump to the previous or next prompt mark relative to the first visible
    /// line, placing that line at the top of the viewport.
    fn jump_prompt(&mut self, forward: bool) {
        let (lines, top) = match self.tabs.active() {
            Some(tab) => {
                let history = tab.term.history_len();
                let lines: Vec<usize> = tab
                    .term
                    .marks
                    .iter()
                    // OSC 133 A marks the start of a prompt.
                    .filter(|m| m.kind == b'A' && m.row <= history)
                    .filter(|m| tab.term.row_abs(m.row).is_some())
                    .map(|m| m.row)
                    .collect();
                let top = history.saturating_sub(tab.term.display_offset());
                (lines, top)
            }
            None => return,
        };
        if lines.is_empty() {
            self.set_status("no prompt marks", 1000);
            return;
        }
        let target = if forward {
            next_prompt(&lines, top)
        } else {
            prev_prompt(&lines, top)
        };
        let Some(line) = target else { return };
        let delta = top as isize - line as isize;
        if let Some(tab) = self.tabs.active_mut() {
            if tab.term.scroll_display(delta) {
                self.request_redraw();
            }
        }
    }

    // ---------------------------------------------------------- rename tab

    fn open_rename(&mut self) {
        let Some(title) = self.tabs.titles().get(self.tabs.active).cloned() else {
            return;
        };
        self.close_hints();
        self.search.close();
        if self.vi.active() {
            self.exit_vi();
        }
        self.rename_editor = Some(LineEditor::new(title));
        self.request_redraw();
    }

    fn cancel_rename(&mut self) {
        self.rename_editor = None;
        self.request_redraw();
    }

    fn commit_rename(&mut self) {
        let Some(editor) = self.rename_editor.take() else {
            return;
        };
        self.tabs.rename_at(self.tabs.active, editor.text);
        self.request_redraw();
    }

    fn on_rename_key(&mut self, key: Key, mods: Mods) -> bool {
        if self.rename_editor.is_none() {
            return false;
        }
        match key {
            Key::Enter => {
                self.commit_rename();
                return true;
            }
            Key::Escape => {
                self.cancel_rename();
                return true;
            }
            Key::Backspace => {
                if let Some(ed) = self.rename_editor.as_mut() {
                    ed.backspace();
                }
            }
            Key::Delete => {
                if let Some(ed) = self.rename_editor.as_mut() {
                    ed.delete();
                }
            }
            Key::Left => {
                if let Some(ed) = self.rename_editor.as_mut() {
                    ed.left();
                }
            }
            Key::Right => {
                if let Some(ed) = self.rename_editor.as_mut() {
                    ed.right();
                }
            }
            Key::Home => {
                if let Some(ed) = self.rename_editor.as_mut() {
                    ed.home();
                }
            }
            Key::End => {
                if let Some(ed) = self.rename_editor.as_mut() {
                    ed.end();
                }
            }
            Key::Char(c) if !mods.ctrl && !mods.alt && !mods.super_key && !c.is_control() => {
                if let Some(ed) = self.rename_editor.as_mut() {
                    ed.insert(c);
                }
            }
            _ => {}
        }
        self.request_redraw();
        true
    }

    // ---------------------------------------------------------- hyperlinks (OSC 8)

    /// URL attached to the cell under a physical window position, if any.
    fn hyperlink_at(&self, pos: (f64, f64)) -> Option<String> {
        let (col, row) = self.cell_at(pos)?;
        let p = self.abs_point(col, row)?;
        let tab = self.tabs.active()?;
        let line = tab.term.row_abs(p.line)?;
        // Wide chars store the link on the leading cell.
        let mut cols = vec![p.col];
        if p.col > 0 {
            cols.push(p.col - 1);
        }
        for c in cols {
            let id = line.get(c).attrs.hyperlink;
            if id != 0 {
                if let Some(uri) = tab.term.hyperlinks.get((id - 1) as usize) {
                    if !uri.is_empty() {
                        return Some(uri.clone());
                    }
                }
            }
        }
        None
    }

    // ---------------------------------------------------------- search

    fn open_search(&mut self, backwards: bool) {
        let Some(tab) = self.tabs.active() else {
            return;
        };
        if self.search.active {
            self.search.backwards = backwards;
            self.search.refresh(&tab.term);
        } else {
            self.search_saved_offset = Some(tab.term.display_offset());
            self.search.open(backwards, &tab.term);
        }
        self.after_search_focus();
    }

    fn after_search_focus(&mut self) {
        if let Some(m) = self.search.focused_match() {
            if let Some(tab) = self.tabs.active_mut() {
                search::reveal_line(&mut tab.term, m.line);
            }
        }
        self.request_redraw();
    }

    fn close_search(&mut self) {
        self.search.close();
        if let Some(saved) = self.search_saved_offset.take() {
            if let Some(tab) = self.tabs.active_mut() {
                let cur = tab.term.display_offset();
                let delta = saved as isize - cur as isize;
                if delta != 0 {
                    tab.term.scroll_display(delta);
                }
            }
        }
        self.request_redraw();
    }

    fn search_step(&mut self, forward: bool) {
        if let Some(m) = self.search.step(forward) {
            if let Some(tab) = self.tabs.active_mut() {
                search::reveal_line(&mut tab.term, m.line);
            }
        }
        self.request_redraw();
    }

    fn on_search_key(&mut self, key: Key, mods: Mods, event_loop: &ActiveEventLoop) -> bool {
        match key {
            Key::Escape => {
                self.close_search();
                return true;
            }
            Key::Enter => {
                self.search_step(!mods.shift);
                return true;
            }
            Key::Backspace => {
                if let Some(tab) = self.tabs.active() {
                    let term = &tab.term;
                    self.search.backspace(term);
                }
                self.after_search_focus();
                return true;
            }
            _ => {}
        }
        if let Key::Char(c) = key {
            if !mods.ctrl && !mods.alt && !mods.super_key {
                if !c.is_control() {
                    if let Some(tab) = self.tabs.active() {
                        let term = &tab.term;
                        self.search.insert(c, term);
                    }
                    self.after_search_focus();
                }
                return true;
            }
        }
        if let Some(action) = keys::lookup(&self.keymap, key, mods, Some(BindingMode::Search)) {
            self.run_action(action, event_loop);
            return true;
        }
        true
    }

    // ---------------------------------------------------------- vi mode

    fn enter_vi(&mut self) {
        if !self.config.vi {
            return;
        }
        self.close_hints();
        self.search.close();
        let Some(tab) = self.tabs.active() else {
            return;
        };
        self.vi.enter(&tab.term);
        self.sync_vi();
    }

    fn exit_vi(&mut self) {
        self.vi.exit();
        if let Some(tab) = self.tabs.active_mut() {
            let off = tab.term.display_offset();
            if off > 0 {
                tab.term.scroll_display(-(off as isize));
            }
        }
        self.request_redraw();
    }

    fn toggle_vi(&mut self) {
        if self.vi.active() {
            self.exit_vi();
        } else {
            self.enter_vi();
        }
    }

    /// Re-clamp the vi cursor after the buffer or view changed and keep it visible.
    fn sync_vi(&mut self) {
        let Some(tab) = self.tabs.active() else {
            return;
        };
        self.vi.sync(&tab.term);
        if let Some(p) = self.vi.cursor() {
            if let Some(tab) = self.tabs.active_mut() {
                search::reveal_line(&mut tab.term, p.line);
            }
        }
        self.request_redraw();
    }

    fn on_vi_key(&mut self, key: Key, mods: Mods, event_loop: &ActiveEventLoop) {
        // Global bindings (e.g. toggle_vi_mode) still work inside vi mode.
        if let Some(action) = keys::lookup(&self.keymap, key, mods, Some(BindingMode::Vi)) {
            self.run_action(action, event_loop);
            return;
        }
        let Some(tab) = self.tabs.active() else {
            return;
        };
        let action = self.vi.key(key, mods, &tab.term);
        match action {
            ViAction::None => {}
            ViAction::Exit => {
                self.exit_vi();
                return;
            }
            ViAction::Copy(sel) => {
                let text = self
                    .tabs
                    .active()
                    .map(|t| sel.text(&t.term))
                    .unwrap_or_default();
                self.copy_text(&text);
                self.exit_vi();
                return;
            }
            ViAction::OpenUrl(url) => {
                self.open_target(&url);
            }
            ViAction::Search { backwards } => {
                self.open_search(backwards);
            }
            ViAction::SearchNext => self.vi_search(false),
            ViAction::SearchPrevious => self.vi_search(true),
        }
        self.sync_vi();
    }

    /// Repeat the last query from the vi cursor without opening the footer.
    fn vi_search(&mut self, backwards: bool) {
        let q = if !self.search.last_query.is_empty() {
            self.search.last_query.clone()
        } else {
            self.search.query.clone()
        };
        if q.is_empty() {
            return;
        }
        let Some(from) = self.vi.cursor() else { return };
        let start = if backwards {
            Point {
                line: from.line,
                col: from.col.saturating_sub(1),
            }
        } else {
            Point {
                line: from.line,
                col: from.col.saturating_add(1),
            }
        };
        let found = {
            let Some(tab) = self.tabs.active() else {
                return;
            };
            littera_select::find_next(&tab.term, &q, start, backwards, self.search.case_sensitive)
        };
        if let Some(m) = found {
            if let Some(tab) = self.tabs.active_mut() {
                self.vi.set_cursor(
                    Point {
                        line: m.line,
                        col: m.start,
                    },
                    &tab.term,
                );
                search::reveal_line(&mut tab.term, m.line);
            }
            self.request_redraw();
        }
    }

    // ---------------------------------------------------------- hints

    fn toggle_hints(&mut self) {
        if self.hints.is_some() {
            self.close_hints();
            return;
        }
        if !self.config.hints.enabled {
            return;
        }
        let Some(tab) = self.tabs.active() else {
            return;
        };
        let rows = tab.term.rows();
        let first = tab
            .term
            .history_len()
            .saturating_sub(tab.term.display_offset());
        let alphabet = if self.config.hints.alphabet.trim().is_empty() {
            littera_hints::DEFAULT_ALPHABET.to_string()
        } else {
            self.config.hints.alphabet.clone()
        };
        let kinds = [HintKind::Url, HintKind::Path, HintKind::Hash, HintKind::Ip];
        let found = littera_hints::scan(&tab.term, first, rows, &alphabet, &kinds);
        if found.is_empty() {
            self.set_status("no hints", 1500);
            return;
        }
        let visible = (0..found.len()).collect();
        self.hints = Some(HintsState {
            hints: found,
            typed: String::new(),
            visible,
        });
        self.request_redraw();
    }

    fn close_hints(&mut self) {
        self.hints = None;
        self.request_redraw();
    }

    fn run_hint(&mut self, hint: Hint, mods: Mods) {
        if mods.shift {
            // Shift+label selects the span.
            let sel = Selection::new(hint.start, hint.end, SelectionKind::Linear);
            self.selection = Some(sel);
            self.copy_if_auto();
        } else if mods.ctrl || matches!(hint.kind, HintKind::Hash | HintKind::Ip) {
            self.copy_text(&hint.text);
        } else {
            self.open_target(&hint.text);
        }
        self.request_redraw();
    }

    fn on_hint_key(&mut self, key: Key, mods: Mods, event_loop: &ActiveEventLoop) -> bool {
        if key == Key::Escape {
            self.close_hints();
            return true;
        }
        if let Some(action) = keys::lookup(&self.keymap, key, mods, Some(BindingMode::Hints)) {
            self.run_action(action, event_loop);
            return true;
        }
        if let Key::Char(c) = key {
            if !mods.ctrl && !mods.alt && !mods.super_key && !c.is_control() {
                let Some(hs) = self.hints.as_ref() else {
                    return true;
                };
                let mut typed = hs.typed.clone();
                typed.push(c.to_ascii_lowercase());
                let press = littera_hints::press(&hs.hints, &typed);
                match press {
                    HintPress::Pending(indices) => {
                        let valid: Vec<usize> = indices
                            .into_iter()
                            .filter(|&i| i < hs.hints.len())
                            .collect();
                        if valid.is_empty() {
                            self.close_hints();
                        } else if let Some(h) = self.hints.as_mut() {
                            h.typed = typed;
                            h.visible = valid;
                            self.request_redraw();
                        }
                    }
                    HintPress::Done(i) => {
                        let hint = hs.hints.get(i).cloned();
                        self.hints = None;
                        if let Some(hint) = hint {
                            self.run_hint(hint, mods);
                        }
                        self.request_redraw();
                    }
                    HintPress::None => self.close_hints(),
                }
            }
        }
        true
    }

    // ---------------------------------------------------------- actions

    fn page_lines(&self) -> isize {
        self.tabs
            .active()
            .map(|t| t.term.rows().saturating_sub(1).max(1) as isize)
            .unwrap_or(1)
    }

    fn scroll_view(&mut self, delta: isize) {
        if delta == 0 {
            return;
        }
        if let Some(tab) = self.tabs.active_mut() {
            if tab.term.scroll_display(delta) {
                self.request_redraw();
            }
        }
    }

    fn clear_history(&mut self) {
        if let Some(tab) = self.tabs.active_mut() {
            // CSI 3 J drops the primary scrollback.
            tab.term.feed(b"\x1b[3J");
            let off = tab.term.display_offset();
            if off > 0 {
                tab.term.scroll_display(-(off as isize));
            }
        }
        if self.vi.active() {
            if let Some(tab) = self.tabs.active() {
                self.vi.sync(&tab.term);
            }
        }
        self.request_redraw();
    }

    fn toggle_fullscreen(&mut self) {
        if let Some(ws) = &self.window {
            let next = if ws.window.fullscreen().is_some() {
                None
            } else {
                Some(Fullscreen::Borderless(None))
            };
            ws.window.set_fullscreen(next);
        }
    }

    fn request_quit(&mut self, event_loop: &ActiveEventLoop) {
        if self.config.confirm_exit {
            let now = Instant::now();
            if let Some(at) = self.pending_exit {
                if now.duration_since(at) <= Duration::from_secs(3) {
                    event_loop.exit();
                    return;
                }
            }
            if self.tabs.any_running() {
                self.pending_exit = Some(now);
                self.set_status("Press Ctrl+Shift+Q again to quit", 3000);
                return;
            }
        }
        event_loop.exit();
    }

    fn run_action(&mut self, action: Action, event_loop: &ActiveEventLoop) {
        match action {
            Action::NewTab => self.new_tab(),
            Action::CloseTab => self.close_tab(event_loop),
            Action::NextTab => {
                self.tabs.next();
                self.after_tab_switch();
            }
            Action::PrevTab => {
                self.tabs.prev();
                self.after_tab_switch();
            }
            Action::Copy => self.copy_selection(),
            Action::Paste => self.paste(),
            Action::SearchForward => self.open_search(false),
            Action::SearchBackward => self.open_search(true),
            Action::ScrollPageUp => {
                let n = self.page_lines();
                self.scroll_view(n);
            }
            Action::ScrollPageDown => {
                let n = self.page_lines();
                self.scroll_view(-n);
            }
            Action::ScrollHalfPageUp => {
                let n = (self.page_lines() / 2).max(1);
                self.scroll_view(n);
            }
            Action::ScrollHalfPageDown => {
                let n = (self.page_lines() / 2).max(1);
                self.scroll_view(-n);
            }
            Action::ScrollTop => {
                let n = self
                    .tabs
                    .active()
                    .map(|t| t.term.history_len())
                    .unwrap_or(0) as isize;
                self.scroll_view(n.max(1));
            }
            Action::ScrollBottom => {
                let off = self
                    .tabs
                    .active()
                    .map(|t| t.term.display_offset())
                    .unwrap_or(0) as isize;
                self.scroll_view(-off);
            }
            Action::IncreaseFontSize => self.zoom_font(1, false),
            Action::DecreaseFontSize => self.zoom_font(-1, false),
            Action::ResetFontSize => self.zoom_font(0, true),
            Action::ToggleViMode => self.toggle_vi(),
            Action::Hints => self.toggle_hints(),
            Action::Quit => self.request_quit(event_loop),
            Action::ClearHistory => self.clear_history(),
            Action::ToggleFullscreen => self.toggle_fullscreen(),
            Action::PrevPrompt => self.jump_prompt(false),
            Action::NextPrompt => self.jump_prompt(true),
            Action::RenameTab => self.open_rename(),
            Action::MoveTabLeft => {
                if self.tabs.move_active(-1) {
                    self.request_redraw();
                }
            }
            Action::MoveTabRight => {
                if self.tabs.move_active(1) {
                    self.request_redraw();
                }
            }
        }
    }

    fn after_tab_switch(&mut self) {
        self.selection = None;
        self.drag_anchor = None;
        self.click = None;
        if self.vi.active() {
            self.vi.exit();
        }
        if let Some(tab) = self.tabs.active_mut() {
            let off = tab.term.display_offset();
            if off > 0 {
                tab.term.scroll_display(-(off as isize));
            }
        }
        self.request_redraw();
    }

    // ---------------------------------------------------------- redraw

    fn cursor_on(&self) -> bool {
        let blink = self
            .tabs
            .active()
            .map(|t| t.term.cursor.blink || self.config.cursor.blink)
            .unwrap_or(false);
        if !blink || !self.focused {
            return true;
        }
        let e = self.last_input.elapsed();
        if e >= Duration::from_secs(5) {
            true
        } else {
            (e.as_millis() / 750) % 2 == 0
        }
    }

    fn blink_deadline(&self) -> Option<Instant> {
        let blink = self
            .tabs
            .active()
            .map(|t| t.term.cursor.blink || self.config.cursor.blink)
            .unwrap_or(false);
        if !blink || !self.focused {
            return None;
        }
        let elapsed = self.last_input.elapsed();
        if elapsed >= Duration::from_secs(5) {
            return None;
        }
        let tick = (elapsed.as_millis() as u64 / 750 + 1) * 750;
        let mut next = self.last_input + Duration::from_millis(tick);
        let stop = self.last_input + Duration::from_secs(5);
        if next > stop {
            next = stop;
        }
        Some(next)
    }

    fn footer(&self) -> Option<Footer> {
        if let Some(pending) = &self.pending_confirm {
            let msg = pending.prompt();
            return Some(Footer {
                text: msg.clone(),
                cursor: msg.chars().count(),
                right: String::new(),
            });
        }
        if let Some(ed) = &self.rename_editor {
            return Some(Footer {
                text: ed.text.clone(),
                cursor: ed.cursor,
                right: String::new(),
            });
        }
        if self.search.active {
            return Some(self.search.footer());
        }
        if let Some(msg) = &self.status {
            return Some(Footer {
                text: msg.clone(),
                cursor: msg.chars().count(),
                right: String::new(),
            });
        }
        None
    }

    fn hint_labels(&self) -> Vec<HintLabel> {
        let Some(hs) = &self.hints else {
            return Vec::new();
        };
        hs.visible
            .iter()
            .filter_map(|&i| hs.hints.get(i))
            .map(|hint| {
                let label = label_suffix(&hint.label, &hs.typed);
                HintLabel {
                    start: hint.start,
                    end: hint.end,
                    label,
                }
            })
            .collect()
    }

    fn on_resize(&mut self, physical: (u32, u32)) {
        // Ignore zero-sized resizes (e.g. minimizing on Windows) so we do not
        // reflow the grid to 1x1 and trim scrollback history.
        if physical.0 == 0 || physical.1 == 0 {
            return;
        }
        let Some(ws) = &mut self.window else { return };
        let (w, h) = physical;
        ws.config.width = w;
        ws.config.height = h;
        ws.surface.configure(&ws.device, &ws.config);
        ws.renderer.resize(w, h, ws.scale);
        let (cols, rows) = ws.renderer.grid_size(w, h);
        for tab in self.tabs.tabs.iter_mut() {
            tab.resize(cols, rows);
        }
        self.request_redraw();
    }

    fn redraw(&mut self) {
        let search_view: Option<SearchView> = self.search.view();
        let footer = self.footer();
        let vi_cursor = if self.vi.active() {
            self.vi.cursor()
        } else {
            None
        };
        let vi_selection = if self.vi.active() {
            self.vi.selection()
        } else {
            None
        };
        let hint_labels = self.hint_labels();
        let tab_bar = if self.tabs.len() > 1 {
            Some(TabBarView {
                titles: self.tabs.titles(),
                active: self.tabs.active,
                close_hover: self.tab_close_hover,
            })
        } else {
            None
        };
        let blink_on = self.cursor_on();
        self.last_blink_on = blink_on;

        let App {
            window,
            tabs,
            focused,
            frames,
            last_frame,
            selection,
            config,
            title,
            ..
        } = self;
        let Some(ws) = window.as_mut() else { return };
        let tab_count = tabs.len();
        let active_index = tabs.active;
        let Some(tab) = tabs.active() else { return };

        let frame = match ws.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t)
            | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                ws.surface.configure(&ws.device, &ws.config);
                ws.window.request_redraw();
                return;
            }
            wgpu::CurrentSurfaceTexture::Timeout
            | wgpu::CurrentSurfaceTexture::Occluded
            | wgpu::CurrentSurfaceTexture::Validation => return,
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let state = ViewState {
            cursor_visible: *focused && tab.term.cursor.visible && blink_on,
            selection: vi_selection.or(*selection),
            search: search_view,
            footer,
            vi_cursor,
            tab_bar,
            unfocused: !*focused,
            hints: hint_labels,
        };
        let info = ws
            .renderer
            .draw(&ws.device, &ws.queue, &view, &tab.term, &state);
        ws.queue.present(frame);
        *frames += 1;
        *last_frame = info;

        let want = if tab.title.is_empty() {
            if config.window.title.is_empty() {
                "littera".to_string()
            } else {
                config.window.title.clone()
            }
        } else {
            let base = crate::tabs::format_window_title(&tab.title);
            if tab_count > 1 {
                format!("{} ({}/{})", base, active_index + 1, tab_count)
            } else {
                base
            }
        };
        if want != *title {
            *title = want.clone();
            ws.window.set_title(&want);
        }
    }

    // ---------------------------------------------------------- mouse helpers

    fn cell_at(&self, pos: (f64, f64)) -> Option<(usize, usize)> {
        let ws = self.window.as_ref()?;
        let tab = self.tabs.active()?;
        let (cw, ch) = ws.renderer.cell_size();
        let (px, py) = ws.renderer.padding();
        if cw <= 0.0 || ch <= 0.0 {
            return None;
        }
        let bar = ws.renderer.tab_bar_height();
        let x = pos.0 as f32 - px;
        let y = pos.1 as f32 - bar - py;
        if x < 0.0 || y < 0.0 {
            return None;
        }
        let col = ((x / cw).floor() as usize).min(tab.term.cols().saturating_sub(1));
        let row = ((y / ch).floor() as usize).min(tab.term.rows().saturating_sub(1));
        Some((col, row))
    }

    fn abs_point(&self, col: usize, row: usize) -> Option<Point> {
        let tab = self.tabs.active()?;
        let top = tab
            .term
            .history_len()
            .saturating_sub(tab.term.display_offset());
        Some(Point {
            line: top + row,
            col,
        })
    }

    fn mouse_mods(&self) -> Mods {
        Mods {
            shift: self.mods.shift_key(),
            ctrl: self.mods.control_key(),
            alt: self.mods.alt_key(),
            super_key: self.mods.super_key(),
            altgr: false,
        }
    }

    fn send_mouse(&mut self, action: MouseAction, button: IMouse) -> bool {
        let pos = self.cursor_pos;
        let Some((col, row)) = self.cell_at(pos) else {
            return false;
        };
        let mods = self.mouse_mods();
        let Some(tab) = self.tabs.active_mut() else {
            return false;
        };
        let modes = tab.term.modes;
        if let Some(bytes) = encode_mouse(action, button, col + 1, row + 1, mods, &modes) {
            tab.write(&bytes);
            return true;
        }
        false
    }

    fn new_tab(&mut self) {
        let Some(ws) = &self.window else { return };
        let (cols, rows) = ws.renderer.grid_size(ws.config.width, ws.config.height);
        // OSC 7: a new tab starts in the active tab's working directory.
        let cwd = self
            .tabs
            .active()
            .and_then(|t| t.term.cwd.clone())
            .filter(|s| !s.is_empty());
        let mut res = self.tabs.spawn(
            &self.config,
            &self.opts.command,
            cols,
            rows,
            Some(self.proxy.clone()),
            cwd.as_deref(),
        );
        if res.is_err() && cwd.is_some() {
            // A bad or removed directory must not break the new tab.
            res = self.tabs.spawn(
                &self.config,
                &self.opts.command,
                cols,
                rows,
                Some(self.proxy.clone()),
                None,
            );
        }
        match res {
            Ok(_) => {
                self.selection = None;
                self.drag_anchor = None;
                self.sync_tab_bar();
            }
            Err(e) => {
                crate::attach_console();
                eprintln!("littera: new tab failed: {e}");
            }
        }
    }

    fn close_tab(&mut self, event_loop: &ActiveEventLoop) {
        self.close_tab_index(event_loop, self.tabs.active);
    }

    // ---------------------------------------------------------- input

    fn on_key(&mut self, event: &winit::event::KeyEvent, event_loop: &ActiveEventLoop) {
        let (key_opt, mods, kind, text) = keys::translate(event, self.mods);
        let pressed = matches!(kind, KeyKind::Press | KeyKind::Repeat);

        let text_opt = if self.ime_suppress_text {
            None
        } else {
            text.as_deref()
        };
        if kind == KeyKind::Press {
            self.ime_suppress_text = false;
        }

        // Bare modifiers, dead keys, media keys and unidentified keys have no
        // logical Key. Never turn them into Escape or disturb active overlays;
        // only forward any composed text they carry on press.
        let Some(key) = key_opt else {
            if pressed {
                if let Some(t) = text_opt {
                    if !t.is_empty() && !mods.ctrl && !mods.alt {
                        self.last_input = Instant::now();
                        if let Some(tab) = self.tabs.active_mut() {
                            tab.write(t.as_bytes());
                        }
                    }
                }
            }
            return;
        };

        if pressed {
            self.last_input = Instant::now();
            if self.config.mouse.hide_when_typing {
                if let Some(ws) = &self.window {
                    ws.window.set_cursor_visible(false);
                }
                self.cursor_hidden = true;
            }
        }

        if pressed {
            // 0a. Confirmation prompt (unsafe link or multiline paste).
            if self.pending_confirm.is_some() && self.on_confirm_key(key, mods) {
                return;
            }
            // 0b. Inline rename editor owns the keyboard.
            if self.rename_editor.is_some() && self.on_rename_key(key, mods) {
                return;
            }
            // 1. Hints overlay owns the keyboard.
            if self.hints.is_some() && self.on_hint_key(key, mods, event_loop) {
                return;
            }
            // 2. Search footer owns the keyboard.
            if self.search.active && self.on_search_key(key, mods, event_loop) {
                return;
            }
            // 3. Vi mode.
            if self.vi.active() {
                self.on_vi_key(key, mods, event_loop);
                return;
            }
            // 4. Normal key bindings.
            if let Some(action) = keys::lookup(&self.keymap, key, mods, None) {
                self.run_action(action, event_loop);
                return;
            }
            // 5. Any other key returns the view to the bottom.
            let mut moved = false;
            if let Some(tab) = self.tabs.active_mut() {
                let off = tab.term.display_offset();
                if off > 0 && tab.term.scroll_display(-(off as isize)) {
                    moved = true;
                }
            }
            if moved {
                self.request_redraw();
            }
        }

        // Releases of keys consumed by an overlay must not reach the child.
        if !pressed
            && (self.pending_confirm.is_some()
                || self.hints.is_some()
                || self.search.active
                || self.vi.active()
                || self.rename_editor.is_some())
        {
            return;
        }

        let Some(tab) = self.tabs.active_mut() else {
            return;
        };
        let bytes = encode_key(key, mods, kind, text_opt, &tab.term.modes);
        if !bytes.is_empty() {
            tab.write(&bytes);
        } else if let (Some(t), false, false, true) = (text_opt, mods.ctrl, mods.alt, pressed) {
            // Fallback path: printable text with no ctrl/alt goes to the child.
            tab.write(t.as_bytes());
        }
    }

    fn on_mouse_button(
        &mut self,
        button: MouseButton,
        state: ElementState,
        event_loop: &ActiveEventLoop,
    ) {
        let imouse = match button {
            MouseButton::Left => IMouse::Left,
            MouseButton::Middle => IMouse::Middle,
            MouseButton::Right => IMouse::Right,
            _ => return,
        };
        let shift = self.mods.shift_key();

        match state {
            ElementState::Pressed => {
                // Tab bar clicks come before mouse reporting or selection.
                if let Some((i, close)) = self.tab_bar_hit(self.cursor_pos.0, self.cursor_pos.1) {
                    match button {
                        MouseButton::Left => {
                            if close {
                                self.close_tab_index(event_loop, i);
                            } else {
                                self.activate_tab(i);
                            }
                        }
                        MouseButton::Middle => self.close_tab_index(event_loop, i),
                        _ => {}
                    }
                    return;
                }
                // Ctrl+left-click on an OSC 8 hyperlink opens it in the system launcher.
                if button == MouseButton::Left && self.mods.control_key() {
                    if let Some(url) = self.hyperlink_at(self.cursor_pos) {
                        self.open_target(&url);
                        return;
                    }
                }
                // Forward clicks to the child unless Shift bypasses mouse reporting.
                if !shift && self.send_mouse(MouseAction::Press, imouse) {
                    self.mouse_down = true;
                    self.mouse_button = Some(imouse);
                    return;
                }
                match button {
                    MouseButton::Middle => {
                        self.paste();
                        return;
                    }
                    MouseButton::Right => return,
                    _ => {}
                }
                self.mouse_down = true;
                self.mouse_button = Some(IMouse::Left);
                let pos = self.cursor_pos;
                let Some((col, row)) = self.cell_at(pos) else {
                    return;
                };
                let Some(p) = self.abs_point(col, row) else {
                    return;
                };
                let now = Instant::now();
                let count = match self.click {
                    Some((t, p0, c))
                        if now.duration_since(t) < Duration::from_millis(350) && p0 == p =>
                    {
                        (c % 3) + 1
                    }
                    _ => 1,
                };
                self.click = Some((now, p, count));
                match count {
                    1 => {
                        self.drag_anchor = Some(p);
                        self.selection = None;
                    }
                    2 => {
                        self.drag_anchor = None;
                        let esc = &self.config.selection.semantic_escape_chars;
                        self.selection = self
                            .tabs
                            .active()
                            .and_then(|t| Selection::word_at_with(&t.term, p, esc));
                        self.copy_if_auto();
                    }
                    _ => {
                        self.drag_anchor = None;
                        self.selection = self
                            .tabs
                            .active()
                            .and_then(|t| Selection::line_at(&t.term, p));
                        self.copy_if_auto();
                    }
                }
                self.request_redraw();
            }
            ElementState::Released => {
                self.mouse_down = false;
                self.mouse_button = None;
                if !shift && self.send_mouse(MouseAction::Release, imouse) {
                    return;
                }
                if button == MouseButton::Left {
                    if let Some(anchor) = self.drag_anchor.take() {
                        let pos = self.cursor_pos;
                        if let Some((col, row)) = self.cell_at(pos) {
                            if let Some(focus) = self.abs_point(col, row) {
                                let kind = if self.mods.alt_key() {
                                    SelectionKind::Block
                                } else {
                                    SelectionKind::Linear
                                };
                                self.selection = Some(Selection::new(anchor, focus, kind));
                            }
                        }
                        self.copy_if_auto();
                        self.request_redraw();
                    }
                }
            }
        }
    }

    fn on_cursor_moved(&mut self, x: f64, y: f64) {
        self.cursor_pos = (x, y);
        if self.config.mouse.hide_when_typing && self.cursor_hidden {
            if let Some(ws) = &self.window {
                ws.window.set_cursor_visible(true);
            }
            self.cursor_hidden = false;
        }
        let over_link = self.hyperlink_at((x, y)).is_some();
        if over_link != self.link_hover {
            self.link_hover = over_link;
            if let Some(ws) = &self.window {
                ws.window.set_cursor(if over_link {
                    CursorIcon::Pointer
                } else {
                    CursorIcon::Default
                });
            }
        }
        let hover = self
            .tab_bar_hit(x, y)
            .and_then(|(i, close)| if close { Some(i) } else { None });
        if hover != self.tab_close_hover {
            self.tab_close_hover = hover;
            self.request_redraw();
        }
        if self.mouse_down && self.drag_anchor.is_some() {
            if let Some((col, row)) = self.cell_at((x, y)) {
                if let (Some(anchor), Some(focus)) = (self.drag_anchor, self.abs_point(col, row)) {
                    let kind = if self.mods.alt_key() {
                        SelectionKind::Block
                    } else {
                        SelectionKind::Linear
                    };
                    self.selection = Some(Selection::new(anchor, focus, kind));
                    self.request_redraw();
                }
            }
            return;
        }
        if self.mods.shift_key() {
            return;
        }
        // Motion reporting for programs that asked for it.
        let mode = self
            .tabs
            .active()
            .map(|t| t.term.modes.mouse)
            .unwrap_or(MouseMode::None);
        let report = match mode {
            MouseMode::None => false,
            MouseMode::Click => false,
            MouseMode::Drag => self.mouse_down,
            MouseMode::Move => true,
        };
        if report {
            let btn = self.mouse_button.unwrap_or(IMouse::None);
            self.send_mouse(MouseAction::Motion, btn);
        }
    }

    fn on_wheel(&mut self, delta: MouseScrollDelta) {
        let lines = match delta {
            MouseScrollDelta::LineDelta(_, y) => y,
            MouseScrollDelta::PixelDelta(p) => (p.y / 20.0) as f32,
        };
        if lines == 0.0 {
            return;
        }
        let up = lines > 0.0;
        let shift = self.mods.shift_key();
        let Some(tab) = self.tabs.active() else {
            return;
        };
        let mode = tab.term.modes.mouse;
        let alt_scroll = tab.term.is_alt() && tab.term.modes.alt_scroll;

        // Shift bypasses mouse reporting and alternate scroll, always scrolling
        // the view.
        if !shift && mode != MouseMode::None {
            let button = if up {
                IMouse::WheelUp
            } else {
                IMouse::WheelDown
            };
            let count = lines.abs().ceil().max(1.0) as usize;
            for _ in 0..count.min(10) {
                self.send_mouse(MouseAction::Press, button);
            }
            return;
        }
        if !shift && alt_scroll {
            // Mode 1007: wheel on the alternate screen sends arrow keys.
            let key = if up { Key::Up } else { Key::Down };
            let count = lines.abs().ceil().max(1.0) as usize;
            for _ in 0..count.min(10) {
                if let Some(tab) = self.tabs.active_mut() {
                    let modes = tab.term.modes;
                    let bytes = encode_key(key, Mods::NONE, KeyKind::Press, None, &modes);
                    tab.write(&bytes);
                }
            }
            return;
        }
        let mult = self.config.mouse.scroll_multiplier.max(1) as f32;
        let count = (lines.abs() * mult).round().max(1.0) as isize;
        let step = if up { count } else { -count };
        if let Some(tab) = self.tabs.active_mut() {
            if tab.term.scroll_display(step) {
                self.request_redraw();
            }
        }
    }
}

/// Closest prompt line strictly above `current`; does not wrap around.
fn prev_prompt(lines: &[usize], current: usize) -> Option<usize> {
    lines.iter().copied().filter(|&l| l < current).max()
}

/// Closest prompt line strictly below `current`; does not wrap around.
fn next_prompt(lines: &[usize], current: usize) -> Option<usize> {
    lines.iter().copied().filter(|&l| l > current).min()
}

/// Render config with `bell_color` mixed into the background (visual bell).
fn flash_config_with(base: &RenderConfig, bell_color: &str) -> RenderConfig {
    let mut rc = base.clone();
    let (br, bg, bb) = rc.theme.bg.to_rgb();
    let (nr, ng, nb) = littera_config::parse_hex_color(bell_color).unwrap_or((255, 255, 255));
    let t = 0.35f32;
    let mix = |a: u8, b: u8| -> u8 {
        (a as f32 * (1.0 - t) + b as f32 * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    rc.theme.bg = Color::rgb(mix(br, nr), mix(bg, ng), mix(bb, nb));
    rc
}

/// Strip the already typed prefix from a hint label; keep the full label when
/// nothing is left (so the final hint stays readable).
fn label_suffix(label: &str, typed: &str) -> String {
    if typed.is_empty() {
        return label.to_string();
    }
    match label.strip_prefix(typed) {
        Some(rest) if !rest.is_empty() => rest.to_string(),
        _ => label.to_string(),
    }
}

/// Allow only `http://`, `https://` and `mailto:` without control characters
/// to open immediately; everything else (file://, UNC, local paths, custom
/// schemes) requires user confirmation first.
fn is_safe_url_scheme(target: &str) -> bool {
    if target.is_empty() || target.chars().any(|c| c.is_control()) {
        return false;
    }
    let Some((scheme, rest)) = target.split_once(':') else {
        return false;
    };
    if scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https") {
        rest.starts_with("//") && rest.len() > 2
    } else if scheme.eq_ignore_ascii_case("mailto") {
        !rest.is_empty() && !rest.starts_with("//") && !rest.chars().any(char::is_whitespace)
    } else {
        false
    }
}

/// Strip ESC, C1 controls and unsafe C0 controls from pasted text while
/// preserving tab, CR and LF so clipboard content cannot break out of
/// bracketed paste (`ESC[201~`) or inject terminal escapes.
fn sanitize_paste(text: &str) -> String {
    text.chars()
        .filter(|&c| {
            if matches!(c, '\t' | '\n' | '\r') {
                return true;
            }
            let cp = c as u32;
            // Reject C0 (0x00..=0x1F, including ESC 0x1B), DEL (0x7F) and C1 (0x80..=0x9F).
            !(cp <= 0x1F || cp == 0x7F || (0x80..=0x9F).contains(&cp))
        })
        .collect()
}

/// True when pasting without bracketed paste could execute commands immediately.
fn paste_needs_confirm(text: &str) -> bool {
    text.contains('\n') || text.contains('\r')
}

/// Apply Windows 11 DWM immersive dark titlebar and optional Mica/Acrylic
/// system backdrop via `DwmSetWindowAttribute`. Silently ignored on older
/// Windows versions and a no-op on non-Windows platforms.
#[cfg(windows)]
fn apply_windows_dwm(window: &Window, backdrop: &str) {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
    const DWMWA_SYSTEMBACKDROP_TYPE: u32 = 38;
    const DWMSBT_NONE: u32 = 1;
    const DWMSBT_MAINWINDOW: u32 = 2; // Mica
    const DWMSBT_TRANSIENTWINDOW: u32 = 3; // Acrylic
    const DWMSBT_TABBEDWINDOW: u32 = 4; // Tabbed Mica

    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: isize,
            dw_attribute: u32,
            pv_attribute: *const std::ffi::c_void,
            cb_attribute: u32,
        ) -> i32;
    }

    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(win32) = handle.as_raw() else {
        return;
    };
    let hwnd = win32.hwnd.get();

    let dark: u32 = 1;
    let backdrop_val: u32 = match backdrop {
        "mica" => DWMSBT_MAINWINDOW,
        "acrylic" => DWMSBT_TRANSIENTWINDOW,
        "tabbed" => DWMSBT_TABBEDWINDOW,
        _ => DWMSBT_NONE,
    };
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&dark as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&backdrop_val as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );
    }
}

#[cfg(not(windows))]
fn apply_windows_dwm(_window: &Window, _backdrop: &str) {}

/// Open a URL or path with the platform launcher without waiting for it.
#[cfg(windows)]
fn open_with_system(target: &str) {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteW(
            hwnd: *mut std::ffi::c_void,
            lp_operation: *const u16,
            lp_file: *const u16,
            lp_parameters: *const u16,
            lp_directory: *const u16,
            n_show_cmd: i32,
        ) -> isize;
    }

    const SW_SHOWNORMAL: i32 = 1;
    let op: Vec<u16> = OsStr::new("open")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let file: Vec<u16> = OsStr::new(target)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            op.as_ptr(),
            file.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        );
    }
}

/// Open a URL or path with the platform launcher without waiting for it.
#[cfg(not(windows))]
fn open_with_system(target: &str) {
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = Command::new("open");
        c.arg(target);
        c
    };
    #[cfg(not(target_os = "macos"))]
    let mut cmd = {
        let mut c = Command::new("xdg-open");
        c.arg(target);
        c
    };
    let _ = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

/// Base64 (standard alphabet, padded) for OSC 52 responses.
fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let title = if self.config.window.title.is_empty() {
            "littera".to_string()
        } else {
            self.config.window.title.clone()
        };
        let attrs = Window::default_attributes()
            .with_title(&title)
            .with_inner_size(LogicalSize::new(
                self.opts.width as f64,
                self.opts.height as f64,
            ))
            .with_min_inner_size(LogicalSize::new(200.0, 100.0));
        let window = match event_loop.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                crate::attach_console();
                eprintln!("littera: cannot create window: {e}");
                event_loop.exit();
                return;
            }
        };
        apply_windows_dwm(&window, &self.config.window.backdrop);
        // Window icon: same geometry as assets/icon.svg, drawn in code.
        window.set_window_icon(crate::icon::window_icon());
        window.set_ime_allowed(true);
        let scale = window.scale_factor() as f32;
        let size = window.inner_size();

        let instance = gpu::windowed_instance();
        let surface = match instance.create_surface(window.clone()) {
            Ok(s) => s,
            Err(e) => {
                crate::attach_console();
                eprintln!("littera: cannot create surface: {e}");
                event_loop.exit();
                return;
            }
        };
        let adapter = match gpu::request_adapter(&instance, Some(&surface)) {
            Ok(a) => a,
            Err(e) => {
                crate::attach_console();
                eprintln!("littera: {e}");
                event_loop.exit();
                return;
            }
        };
        let info = gpu::describe(&adapter);
        let (device, queue) = match gpu::request_device(&adapter) {
            Ok(d) => d,
            Err(e) => {
                crate::attach_console();
                eprintln!("littera: {e}");
                event_loop.exit();
                return;
            }
        };
        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| {
                matches!(
                    f,
                    wgpu::TextureFormat::Bgra8UnormSrgb | wgpu::TextureFormat::Rgba8UnormSrgb
                )
            })
            .unwrap_or(caps.formats[0]);
        let present_mode = if caps.present_modes.contains(&wgpu::PresentMode::Fifo) {
            wgpu::PresentMode::Fifo
        } else {
            caps.present_modes[0]
        };
        let mut sc =
            match surface.get_default_config(&adapter, size.width.max(1), size.height.max(1)) {
                Some(c) => c,
                None => {
                    crate::attach_console();
                    eprintln!("littera: the surface has no usable configuration");
                    event_loop.exit();
                    return;
                }
            };
        sc.format = format;
        sc.present_mode = present_mode;
        surface.configure(&device, &sc);

        let mut renderer = Renderer::new(&device, &queue, format, &render_config(&self.config));
        renderer.resize(sc.width, sc.height, scale);
        let (cols, rows) = renderer.grid_size(sc.width, sc.height);

        let command: Vec<String> = if !self.opts.command.is_empty() {
            self.opts.command.clone()
        } else if let Some(cmd) = &self.opts.shell_cmd {
            shell_command(cmd)
        } else {
            Vec::new()
        };
        self.command_launched = !command.is_empty() && !self.opts.hold;
        let spawn = self.tabs.spawn(
            &self.config,
            &command,
            cols,
            rows,
            Some(self.proxy.clone()),
            None,
        );
        if let Err(e) = spawn {
            crate::attach_console();
            eprintln!("littera: {e}");
            event_loop.exit();
            return;
        }
        eprintln!(
            "littera: adapter={} backend={:?} format={:?} scale={} grid={}x{}",
            info.adapter_name, info.backend, format, scale, cols, rows
        );

        self.title = title;
        self.window = Some(WindowState {
            window,
            surface,
            device,
            queue,
            config: sc,
            renderer,
            scale,
        });
        self.apply_resize_increments();
        self.sync_tab_bar();
        if self.opts.window_smoke {
            // Start the smoke clock once the window and the first tab exist.
            self.exit_at = Some(Instant::now() + Duration::from_millis(1500));
        }
        self.request_redraw();
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => self.request_quit(event_loop),
            WindowEvent::Resized(size) => self.on_resize((size.width, size.height)),
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                if let Some(ws) = &mut self.window {
                    ws.scale = scale_factor as f32;
                }
                let size = self
                    .window
                    .as_ref()
                    .map(|w| w.window.inner_size())
                    .unwrap_or_default();
                self.on_resize((size.width, size.height));
            }
            WindowEvent::RedrawRequested => self.redraw(),
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::KeyboardInput {
                event,
                is_synthetic,
                ..
            } => {
                if !is_synthetic {
                    self.on_key(&event, event_loop);
                }
            }
            WindowEvent::Ime(Ime::Commit(text)) => {
                if !text.is_empty() {
                    if let Some(ed) = self.rename_editor.as_mut() {
                        ed.insert_str(&text);
                        self.request_redraw();
                    } else if self.search.active {
                        if let Some(tab) = self.tabs.active() {
                            let term = &tab.term;
                            for c in text.chars() {
                                if !c.is_control() {
                                    self.search.insert(c, term);
                                }
                            }
                        }
                        self.after_search_focus();
                    } else if self.hints.is_none() {
                        if let Some(tab) = self.tabs.active_mut() {
                            tab.write(text.as_bytes());
                        }
                        // The keyboard event that follows must not send the same text twice.
                        self.ime_suppress_text = true;
                    }
                }
            }
            WindowEvent::Focused(f) => {
                if f {
                    self.ever_focused = true;
                    self.focused = true;
                    // Re-check the config as soon as the window gets focus back.
                    self.check_config();
                } else if self.ever_focused {
                    // Only trust a focus loss after the window was focused once:
                    // without a window manager (Xvfb) the window is never focused.
                    self.focused = false;
                }
                self.request_redraw();
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.on_cursor_moved(position.x, position.y)
            }
            WindowEvent::CursorLeft { .. } => {
                if self.link_hover {
                    self.link_hover = false;
                    if let Some(ws) = &self.window {
                        ws.window.set_cursor(CursorIcon::Default);
                    }
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                self.on_mouse_button(button, state, event_loop)
            }
            WindowEvent::MouseWheel { delta, .. } => self.on_wheel(delta),
            _ => {}
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::PtyData(id) | UserEvent::PtyEof(id) => {
                let is_eof = matches!(event, UserEvent::PtyEof(_));
                let mut title_changed = false;
                let mut dirty = false;
                let mut bell = false;
                let mut notify: Option<String> = None;
                let mut osc52_req: Option<(usize, littera_vt::ClipboardReq)> = None;
                let mut eof_pos: Option<usize> = None;
                if let Some(pos) = self.tabs.position(id) {
                    let tab = &mut self.tabs.tabs[pos];
                    if tab.pump() {
                        dirty = true;
                    }
                    if tab.term.bell != tab.bell_seen {
                        tab.bell_seen = tab.term.bell;
                        bell = true;
                    }
                    // OSC 9/777: react whenever the notification changes,
                    // including the first None -> Some transition.
                    if tab.term.notify != tab.notify_seen {
                        let next = tab.term.notify.clone();
                        tab.notify_seen = next.clone();
                        if let Some(text) = next {
                            notify = Some(text);
                        }
                    }
                    if let Some(clip) = tab.term.clipboard.take() {
                        osc52_req = Some((pos, clip));
                    }
                    if is_eof {
                        tab.eof = true;
                        eof_pos = Some(pos);
                    }
                    if pos == self.tabs.active {
                        let t = crate::tabs::format_window_title(&tab.title);
                        if t != self.title && !tab.title.is_empty() {
                            title_changed = true;
                            self.title = t;
                            if let Some(ws) = &self.window {
                                ws.window.set_title(&self.title);
                            }
                        }
                    }
                }
                let _ = title_changed;
                // OSC 52: write or query the shared clipboard depending on policy.
                if let Some((pos, clip)) = osc52_req {
                    let policy = self.config.osc52.to_ascii_lowercase();
                    if clip.data.is_empty() {
                        // Query (`OSC 52 ; c ; ?`): only `copy_paste` may read.
                        if policy == "copy_paste" {
                            if let Some(text) = self.clipboard().and_then(|cb| cb.get_text().ok()) {
                                let resp =
                                    format!("\x1b]52;c;{}\x07", base64_encode(text.as_bytes()));
                                if let Some(tab) = self.tabs.tabs.get_mut(pos) {
                                    let _ = tab.pty.write_all(resp.as_bytes());
                                }
                            }
                        }
                    } else if policy != "disabled" && clip.selection == 'c' {
                        let text = String::from_utf8_lossy(&clip.data).to_string();
                        self.copy_text(&text);
                    }
                }
                if bell {
                    self.ring_bell();
                }
                if let Some(text) = notify {
                    self.show_notification(&text);
                }
                // Close finished tabs on EOF unless --hold (or keep the sole
                // `-- cmd` tab visible for its 2 s grace timer).
                if let Some(pos) = eof_pos {
                    if !self.opts.hold && !(self.command_launched && self.tabs.len() == 1) {
                        self.close_tab_index(event_loop, pos);
                        return;
                    }
                }
                if dirty {
                    self.request_redraw();
                }
            }
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let now = Instant::now();

        if let Some(at) = self.exit_at {
            if now >= at {
                let ok = self.frames > 0;
                println!(
                    "window-smoke: {} frames={} cells_drawn={}",
                    if ok { "ok" } else { "failed" },
                    self.frames,
                    self.last_frame.cells_drawn
                );
                std::process::exit(if ok { 0 } else { 1 });
            }
        }

        // Watch child process exit directly (on Windows ConPTY, reader EOF may
        // not arrive promptly when the child exits).
        let mut exited_tabs = Vec::new();
        for (i, tab) in self.tabs.tabs.iter_mut().enumerate() {
            if !tab.eof && matches!(tab.pty.try_wait(), Ok(Some(_))) {
                tab.eof = true;
                exited_tabs.push(i);
            }
        }
        if !self.opts.hold {
            for idx in exited_tabs.into_iter().rev() {
                if self.command_launched && self.tabs.len() == 1 {
                    break;
                }
                self.close_tab_index(event_loop, idx);
                if self.tabs.is_empty() {
                    return;
                }
            }
        }

        // Close 2 s after the initial `-- cmd` finished, ONLY if it is still
        // the sole tab and --hold was not passed.
        if self.tabs.len() > 1 {
            self.cmd_exit_at = None;
        } else if self.command_launched
            && !self.opts.hold
            && self.cmd_exit_at.is_none()
            && !self.tabs.any_running()
        {
            self.cmd_exit_at = Some(now + Duration::from_secs(2));
        }
        if let Some(at) = self.cmd_exit_at {
            if now >= at {
                event_loop.exit();
                return;
            }
        }

        let mut redraw = false;

        if let Some(t) = self.bell_until {
            if now >= t {
                self.bell_until = None;
                self.push_render_config();
                redraw = true;
            }
        }
        if let Some(t) = self.status_until {
            if now >= t {
                self.status = None;
                self.status_until = None;
                redraw = true;
            }
        }
        if let Some(t) = self.pending_exit {
            if now.duration_since(t) > Duration::from_secs(3) {
                self.pending_exit = None;
            }
        }
        // Synchronized output (mode 2026): force a repaint and keep feeding
        // when a tab's 150 ms deadline expires.
        let mut sync_deadline: Option<Instant> = None;
        for tab in self.tabs.tabs.iter_mut() {
            if tab.sync_tick(now) {
                redraw = true;
            }
            if let Some(t) = tab.sync_deadline() {
                sync_deadline = Some(sync_deadline.map_or(t, |n| n.min(t)));
            }
        }
        // Hot reload: check the config file at most every 500 ms.
        if self.last_config_check.elapsed() >= Duration::from_millis(500) {
            self.last_config_check = now;
            if self.config_changed() {
                self.check_config();
                redraw = true;
            }
        }
        if self.cursor_on() != self.last_blink_on {
            redraw = true;
        }
        if redraw {
            self.request_redraw();
        }

        let mut next: Option<Instant> = None;
        let mut add = |t: Option<Instant>| {
            if let Some(t) = t {
                next = Some(next.map_or(t, |n| n.min(t)));
            }
        };
        add(self.exit_at);
        add(self.cmd_exit_at);
        add(self.bell_until);
        add(self.status_until);
        add(sync_deadline);
        if let Some(t) = self.pending_exit {
            add(Some(t + Duration::from_secs(3)));
        }
        if self.config_path.is_some() {
            add(Some(self.last_config_check + Duration::from_millis(500)));
        }
        add(self.blink_deadline());
        event_loop.set_control_flow(match next {
            Some(t) => ControlFlow::WaitUntil(t),
            None => ControlFlow::Wait,
        });
        if self.exit_at.is_some() {
            self.request_redraw();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_pads_and_encodes() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"hello world"), "aGVsbG8gd29ybGQ=");
        assert_eq!(base64_encode(&[0xff, 0xfe]), "//4=");
    }

    #[test]
    fn hint_label_shrinks_with_the_typed_prefix() {
        assert_eq!(label_suffix("jf", ""), "jf");
        assert_eq!(label_suffix("jf", "j"), "f");
        assert_eq!(label_suffix("jf", "jf"), "jf");
        assert_eq!(label_suffix("jf", "x"), "jf");
    }

    #[test]
    fn prompt_navigation_finds_neighbors_without_wrapping() {
        let lines = [2, 10, 10, 25];
        assert_eq!(prev_prompt(&lines, 15), Some(10));
        assert_eq!(next_prompt(&lines, 15), Some(25));
        // Starting on a mark skips it and looks strictly in either direction.
        assert_eq!(prev_prompt(&lines, 10), Some(2));
        assert_eq!(next_prompt(&lines, 10), Some(25));
        // No wrap at either end.
        assert_eq!(prev_prompt(&lines, 2), None);
        assert_eq!(prev_prompt(&lines, 0), None);
        assert_eq!(next_prompt(&lines, 25), None);
        assert_eq!(next_prompt(&lines, 99), None);
        // Unsorted input still works.
        assert_eq!(prev_prompt(&[30, 5, 18], 20), Some(18));
        assert_eq!(next_prompt(&[30, 5, 18], 20), Some(30));
        // Empty mark list.
        assert_eq!(prev_prompt(&[], 7), None);
        assert_eq!(next_prompt(&[], 7), None);
    }

    #[test]
    fn flash_mixes_bell_color_into_the_background() {
        let mut cfg = Config::default();
        cfg.theme.background = "#000000".into();
        let base = render_config(&cfg);
        assert_eq!(base.theme.bg.to_rgb(), (0, 0, 0));
        let flash = flash_config_with(&base, "#ffffff");
        let (r, g, b) = flash.theme.bg.to_rgb();
        let expected = (0.35f32 * 255.0).round() as u8;
        assert_eq!((r, g, b), (expected, expected, expected));
        // Bad color falls back to white instead of panicking.
        let bad = flash_config_with(&base, "not-a-color");
        assert_eq!(bad.theme.bg.to_rgb(), (expected, expected, expected));
        // The base config is untouched.
        assert_eq!(base.theme.bg.to_rgb(), (0, 0, 0));
    }

    #[test]
    fn url_scheme_allowlist_only_permits_http_https_mailto() {
        assert!(is_safe_url_scheme("https://example.com/?a=1&b=2"));
        assert!(is_safe_url_scheme("HTTP://example.com"));
        assert!(is_safe_url_scheme("mailto:user@example.com"));

        assert!(!is_safe_url_scheme("file:///etc/passwd"));
        assert!(!is_safe_url_scheme("\\\\server\\share\\file.exe"));
        assert!(!is_safe_url_scheme("/home/user/script.sh"));
        assert!(!is_safe_url_scheme("javascript:alert(1)"));
        assert!(!is_safe_url_scheme("ms-msdt:id"));
        assert!(!is_safe_url_scheme("https:no-slashes"));
        assert!(!is_safe_url_scheme("https://example.com\nrm -rf /"));
        assert!(!is_safe_url_scheme(""));
    }

    #[test]
    fn paste_sanitization_strips_escape_and_c1_but_keeps_whitespace() {
        let malicious = "hello\x1b[201~\nrm -rf /\u{009b}201~\t\r\nworld\x03\x7f";
        let clean = sanitize_paste(malicious);
        assert_eq!(clean, "hello[201~\nrm -rf /201~\t\r\nworld");
        assert!(!clean.contains('\x1b'));
        assert!(!clean.contains('\u{009b}'));
        assert!(paste_needs_confirm(&clean));
        assert!(!paste_needs_confirm("single line\twith tab"));
    }
}
