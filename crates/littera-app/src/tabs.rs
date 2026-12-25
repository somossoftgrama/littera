//! Tabs: one terminal + one pty each.

use std::io::Read;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use littera_config::Config;
use littera_pty::{Pty, PtyConfig};
use littera_vt::Terminal;
use winit::event_loop::EventLoopProxy;

use crate::UserEvent;

/// A synchronized update (mode 2026) that never closes is flushed after this.
pub const SYNC_TIMEOUT: Duration = Duration::from_millis(150);

/// End of a synchronized update (DECSET 2026 reset).
const SYNC_CLOSE: &[u8] = b"\x1b[?2026l";

/// Index of the first occurrence of `needle` in `haystack`.
fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// Shorten raw Windows executable paths emitted in OSC 0/2 (for example
/// `C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe`) into a clean
/// label (`PowerShell`, `Command Prompt`, `ssh`, `python`, ...).
pub fn format_osc_title(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    // Preserve optional elevation prefixes emitted by Windows consoles.
    let (prefix, rest) = if let Some(r) = trimmed.strip_prefix("Administrator: ") {
        ("Administrator: ", r.trim())
    } else if let Some(r) = trimmed.strip_prefix("Administrador: ") {
        ("Administrador: ", r.trim())
    } else {
        ("", trimmed)
    };

    // Detect Windows absolute executable paths like `C:\...\foo.exe` or `C:/.../foo.exe`.
    let bytes = rest.as_bytes();
    let is_win_drive_path = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/');
    if is_win_drive_path {
        let base = rest.rsplit(['\\', '/']).next().unwrap_or(rest);
        let stem = base
            .strip_suffix(".exe")
            .or_else(|| base.strip_suffix(".EXE"))
            .unwrap_or(base);
        if !stem.is_empty() {
            let friendly = match stem.to_ascii_lowercase().as_str() {
                "powershell" | "pwsh" => "PowerShell",
                "cmd" => "Command Prompt",
                "wsl" => "WSL",
                "bash" => "Bash",
                _ => stem,
            };
            return format!("{prefix}{friendly}");
        }
    }

    trimmed.to_string()
}

/// Format an active tab title for the OS window title bar (`Littera: <title>`).
pub fn format_window_title(tab_title: &str) -> String {
    let t = tab_title.trim();
    if t.is_empty() {
        "Littera".to_string()
    } else if t.len() >= 7 && t[..7].eq_ignore_ascii_case("littera") {
        t.to_string()
    } else {
        format!("Littera: {t}")
    }
}

/// Title update from an OSC 0/2 string, unless the tab has a manual title.
pub fn osc_title_update(current: &str, manual: bool, osc: &str) -> Option<String> {
    if manual || osc.is_empty() {
        return None;
    }
    let formatted = format_osc_title(osc);
    if formatted.is_empty() || current == formatted {
        None
    } else {
        Some(formatted)
    }
}

/// Move the active entry of `items` by `delta` positions, updating `active`.
/// Returns false when the move would leave the list.
pub fn move_item<T>(items: &mut [T], active: &mut usize, delta: isize) -> bool {
    let n = items.len();
    if n < 2 {
        return false;
    }
    let target = *active as isize + delta;
    if target < 0 || target >= n as isize {
        return false;
    }
    let target = target as usize;
    items.swap(*active, target);
    *active = target;
    true
}

pub struct Tab {
    pub id: u64,
    pub term: Terminal,
    pub pty: Pty,
    pub rx: Receiver<Vec<u8>>,
    pub title: String,
    pub eof: bool,
    pub command: Vec<String>,
    /// Last `term.bell` counter seen, so the app can ring once per bell.
    pub bell_seen: u32,
    /// Last `term.notify` seen (OSC 9/777), including the initial `None`.
    pub notify_seen: Option<String>,
    /// When true, OSC 0/2 title updates no longer replace `title`.
    pub manual_title: bool,
    /// Bytes received while a synchronized update (mode 2026) is open.
    sync_buf: Vec<u8>,
    /// Deadline that forces the pending synchronized update to flush.
    sync_deadline: Option<Instant>,
}

impl Tab {
    fn reply_responses(&mut self) {
        let resp = self.term.take_responses();
        if !resp.is_empty() {
            let _ = self.pty.write_all(&resp);
        }
    }

    /// Feed buffered bytes honoring mode 2026. Returns true when the visible
    /// state changed and a repaint is needed.
    fn process_pending(&mut self, now: Instant) -> bool {
        let mut redraw = false;
        loop {
            if self.term.modes.sync_output {
                // Still inside a synchronized update: wait for its closing CSI
                // (or the deadline) before waking the renderer.
                if let Some(pos) = find_subslice(&self.sync_buf, SYNC_CLOSE) {
                    let end = pos + SYNC_CLOSE.len();
                    let chunk: Vec<u8> = self.sync_buf.drain(..end).collect();
                    self.term.feed(&chunk);
                    self.reply_responses();
                    self.sync_deadline = None;
                    redraw = true;
                    continue;
                }
                if self.sync_deadline.is_none() {
                    self.sync_deadline = Some(now + SYNC_TIMEOUT);
                }
                break;
            }
            if self.sync_buf.is_empty() {
                break;
            }
            let n = self.term.feed_until_terminated(&self.sync_buf);
            if n > 0 {
                self.sync_buf.drain(..n);
                self.reply_responses();
            }
            if self.term.modes.sync_output {
                // Entered synchronized mode mid-buffer: keep the rest pending.
                redraw = false;
                if self.sync_deadline.is_none() {
                    self.sync_deadline = Some(now + SYNC_TIMEOUT);
                }
                continue;
            }
            if n == 0 {
                // Defensive: no progress and no sync mode; do not spin.
                break;
            }
            redraw = true;
        }
        redraw
    }

    /// Flush any bytes held back by an open synchronized update right now.
    pub fn flush_sync(&mut self) -> bool {
        if self.sync_buf.is_empty() {
            self.sync_deadline = None;
            return false;
        }
        let chunk = std::mem::take(&mut self.sync_buf);
        self.term.feed(&chunk);
        self.reply_responses();
        self.sync_deadline = if self.term.modes.sync_output {
            Some(Instant::now() + SYNC_TIMEOUT)
        } else {
            None
        };
        true
    }

    /// Deadline of the open synchronized update, if any.
    pub fn sync_deadline(&self) -> Option<Instant> {
        self.sync_deadline
    }

    /// True while bytes are held back by a synchronized update.
    pub fn has_pending_sync(&self) -> bool {
        !self.sync_buf.is_empty()
    }

    /// Flush a synchronized update whose deadline expired. Returns true when
    /// the terminal should be repainted.
    pub fn sync_tick(&mut self, now: Instant) -> bool {
        let Some(t) = self.sync_deadline else {
            return false;
        };
        if now < t {
            return false;
        }
        let changed = self.flush_sync();
        if changed && self.term.modes.sync_output {
            self.sync_deadline = Some(now + SYNC_TIMEOUT);
        }
        true
    }

    /// Drain the pty output channel into the terminal and answer terminal
    /// queries on the way back. Returns true when a repaint is needed; while a
    /// synchronized update is open the bytes are buffered instead.
    pub fn pump(&mut self) -> bool {
        let now = Instant::now();
        let mut received = false;
        loop {
            match self.rx.try_recv() {
                Ok(chunk) => {
                    received = true;
                    self.sync_buf.extend_from_slice(&chunk);
                    // `term.clipboard` is consumed by the app layer (OSC 52).
                }
                Err(_) => break,
            }
        }
        let mut redraw = false;
        if received {
            redraw = self.process_pending(now);
        }
        redraw |= self.sync_tick(now);
        if let Some(title) = osc_title_update(&self.title, self.manual_title, &self.term.title) {
            self.title = title;
        }
        redraw
    }

    pub fn write(&mut self, bytes: &[u8]) {
        let _ = self.pty.write_all(bytes);
    }

    pub fn resize(&mut self, cols: usize, rows: usize) {
        if self.term.size() == (rows, cols) {
            return;
        }
        self.term.resize(rows, cols);
        let _ = self.pty.resize(cols as u16, rows as u16);
    }
}

pub struct Tabs {
    pub tabs: Vec<Tab>,
    pub active: usize,
    next_id: u64,
}

impl Tabs {
    pub fn new() -> Tabs {
        Tabs {
            tabs: Vec::new(),
            active: 0,
            next_id: 1,
        }
    }

    pub fn len(&self) -> usize {
        self.tabs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tabs.is_empty()
    }

    pub fn active(&self) -> Option<&Tab> {
        self.tabs.get(self.active)
    }

    pub fn active_mut(&mut self) -> Option<&mut Tab> {
        self.tabs.get_mut(self.active)
    }

    pub fn position(&self, id: u64) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }

    /// Spawn a new tab running `command` (program + args). When `command` is
    /// empty the configured shell is used.
    pub fn spawn(
        &mut self,
        cfg: &Config,
        command: &[String],
        cols: usize,
        rows: usize,
        proxy: Option<EventLoopProxy<UserEvent>>,
        cwd: Option<&str>,
    ) -> Result<usize, String> {
        let argv = if command.is_empty() {
            default_shell(cfg)
        } else {
            command.to_vec()
        };
        if argv.is_empty() {
            return Err("no command to run".into());
        }
        let id = self.next_id;
        self.next_id += 1;

        let mut p = PtyConfig::new(argv[0].clone())
            .args(argv[1..].to_vec())
            .size(cols.max(1) as u16, rows.max(1) as u16)
            .env("TERM", cfg.term.clone())
            .env("COLORTERM", "truecolor")
            .env("TERM_PROGRAM", "littera");
        if let Some(dir) = cwd {
            p = p.cwd(dir);
        }
        // A new tab starts in the home directory unless told otherwise.
        let mut pty = Pty::spawn(p).map_err(|e| format!("cannot spawn {}: {e}", argv[0]))?;
        let mut reader = pty.take_reader().ok_or("pty reader unavailable")?;
        let (tx, rx) = std::sync::mpsc::sync_channel::<Vec<u8>>(64);

        std::thread::Builder::new()
            .name(format!("littera-pty-{id}"))
            .spawn(move || {
                let mut buf = [0u8; 65536];
                loop {
                    match reader.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            if tx.send(buf[..n].to_vec()).is_err() {
                                break;
                            }
                            if let Some(p) = &proxy {
                                let _ = p.send_event(UserEvent::PtyData(id));
                            }
                        }
                        Err(_) => break,
                    }
                }
                if let Some(p) = &proxy {
                    let _ = p.send_event(UserEvent::PtyEof(id));
                }
            })
            .map_err(|e| format!("reader thread: {e}"))?;

        let mut term = Terminal::with_history(rows.max(1), cols.max(1), cfg.scrollback);
        term.title = String::new();

        let tab = Tab {
            id,
            term,
            pty,
            rx,
            title: String::new(),
            eof: false,
            command: argv,
            bell_seen: 0,
            notify_seen: None,
            manual_title: false,
            sync_buf: Vec::new(),
            sync_deadline: None,
        };
        self.tabs.push(tab);
        self.active = self.tabs.len() - 1;
        Ok(self.active)
    }

    /// Close the tab at `index`; returns false when no tab is left.
    pub fn close_at(&mut self, index: usize) -> bool {
        if index < self.tabs.len() {
            self.tabs.remove(index);
        }
        if self.tabs.is_empty() {
            self.active = 0;
            false
        } else {
            if self.active > index {
                self.active -= 1;
            }
            if self.active >= self.tabs.len() {
                self.active = self.tabs.len() - 1;
            }
            true
        }
    }

    /// Bar titles: OSC title when set, "shell" otherwise.
    pub fn titles(&self) -> Vec<String> {
        self.tabs
            .iter()
            .map(|t| {
                if t.title.is_empty() {
                    "shell".to_string()
                } else {
                    t.title.clone()
                }
            })
            .collect()
    }

    /// True while any tab still has a live child process.
    pub fn any_running(&self) -> bool {
        self.tabs.iter().any(|t| !t.eof)
    }

    pub fn next(&mut self) {
        if !self.tabs.is_empty() {
            self.active = (self.active + 1) % self.tabs.len();
        }
    }

    pub fn prev(&mut self) {
        if !self.tabs.is_empty() {
            self.active = (self.active + self.tabs.len() - 1) % self.tabs.len();
        }
    }

    /// Reorder the active tab by `delta` positions and keep it active.
    pub fn move_active(&mut self, delta: isize) -> bool {
        move_item(&mut self.tabs, &mut self.active, delta)
    }

    /// Set a manual title on a tab; it stops following OSC 0/2 title updates.
    pub fn rename_at(&mut self, index: usize, title: String) -> bool {
        let Some(tab) = self.tabs.get_mut(index) else {
            return false;
        };
        tab.title = title;
        tab.manual_title = true;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_subslice_locates_the_sync_close_sequence() {
        assert_eq!(find_subslice(b"abc\x1b[?2026ldef", SYNC_CLOSE), Some(3));
        assert_eq!(find_subslice(b"\x1b[?2026l", SYNC_CLOSE), Some(0));
        assert_eq!(find_subslice(b"abc", SYNC_CLOSE), None);
        assert_eq!(find_subslice(b"", SYNC_CLOSE), None);
        assert_eq!(find_subslice(b"abc", b""), None);
    }

    #[test]
    fn osc_title_updates_are_ignored_once_manual() {
        assert_eq!(osc_title_update("", false, "vim"), Some("vim".to_string()));
        assert_eq!(osc_title_update("vim", false, "vim"), None);
        assert_eq!(osc_title_update("vim", false, ""), None);
        assert_eq!(osc_title_update("mine", true, "vim"), None);
    }

    #[test]
    fn windows_exe_osc_titles_are_shortened() {
        assert_eq!(
            format_osc_title(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe"),
            "PowerShell"
        );
        assert_eq!(
            format_osc_title(r"C:\Program Files\PowerShell\7\pwsh.exe"),
            "PowerShell"
        );
        assert_eq!(
            format_osc_title(r"Administrator: C:\Windows\system32\cmd.exe"),
            "Administrator: Command Prompt"
        );
        assert_eq!(
            format_osc_title(r"C:\Program Files\Git\usr\bin\ssh.exe"),
            "ssh"
        );
        assert_eq!(format_osc_title("~/projects/littera"), "~/projects/littera");
        assert_eq!(format_window_title("PowerShell"), "Littera: PowerShell");
        assert_eq!(format_window_title("littera"), "littera");
    }

    #[test]
    fn move_item_reorders_titles_and_follows_the_active_one() {
        let mut titles: Vec<String> = ["a", "b", "c"].iter().map(|s| s.to_string()).collect();
        let mut active = 1;
        assert!(move_item(&mut titles, &mut active, -1));
        assert_eq!(titles, vec!["b", "a", "c"]);
        assert_eq!(active, 0);
        // At the left edge the move is a no-op.
        assert!(!move_item(&mut titles, &mut active, -1));
        assert_eq!(titles, vec!["b", "a", "c"]);
        assert_eq!(active, 0);
        assert!(move_item(&mut titles, &mut active, 1));
        assert_eq!(titles, vec!["a", "b", "c"]);
        assert_eq!(active, 1);
        assert!(move_item(&mut titles, &mut active, 1));
        assert_eq!(titles, vec!["a", "c", "b"]);
        assert_eq!(active, 2);
        assert!(!move_item(&mut titles, &mut active, 1));
        // A one entry list never moves.
        let mut one = vec!["only".to_string()];
        let mut idx = 0;
        assert!(!move_item(&mut one, &mut idx, -1));
        assert!(!move_item(&mut one, &mut idx, 1));
    }
}

/// Default shell for a new tab.
pub fn default_shell(cfg: &Config) -> Vec<String> {
    if let Some(shell) = &cfg.shell {
        return shell_command(shell);
    }
    #[cfg(unix)]
    {
        let sh = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string());
        vec![sh]
    }
    #[cfg(windows)]
    {
        let ps = std::env::var("COMSPEC").unwrap_or_else(|_| "powershell.exe".to_string());
        if ps.to_lowercase().contains("cmd.exe") {
            vec!["powershell.exe".to_string(), "-NoLogo".to_string()]
        } else {
            vec![ps]
        }
    }
}

/// Run a shell command string through the platform shell.
pub fn shell_command(cmd: &str) -> Vec<String> {
    #[cfg(unix)]
    {
        let sh = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string());
        vec![sh, "-c".to_string(), cmd.to_string()]
    }
    #[cfg(windows)]
    {
        vec!["cmd.exe".to_string(), "/C".to_string(), cmd.to_string()]
    }
}
