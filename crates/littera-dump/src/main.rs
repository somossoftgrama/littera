//! vt-dump: run a command in a pty (or replay raw bytes) and print the
//! resulting screen. The headless oracle for the emulator.

use std::io::Read;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use littera_pty::{Pty, PtyConfig};
use littera_vt::{Attrs, Color, Terminal};

struct Opts {
    cols: usize,
    rows: usize,
    history: usize,
    timeout_ms: u64,
    grace_ms: u64,
    ansi: bool,
    with_history: bool,
    raw: Option<String>,
    cmd: Vec<String>,
}

impl Default for Opts {
    fn default() -> Self {
        Opts {
            cols: 80,
            rows: 24,
            history: 10_000,
            timeout_ms: 10_000,
            grace_ms: 150,
            ansi: false,
            with_history: false,
            raw: None,
            cmd: Vec::new(),
        }
    }
}

const USAGE: &str = "\
vt-dump: headless terminal snapshot tool

USAGE:
  vt-dump [OPTIONS] -- <program> [args...]
  vt-dump [OPTIONS] --raw <file>

OPTIONS:
  --cols N        columns (default 80)
  --rows N        rows (default 24)
  --history N     scrollback limit (default 10000)
  --timeout MS    total wall clock budget (default 10000)
  --grace MS      wait after child exit for trailing output (default 150)
  --history-dump  print scrollback before the screen
  --ansi          emit SGR attributes instead of plain text
  -h, --help      show this help
";

fn main() {
    let opts = match parse_args(std::env::args().skip(1)) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("vt-dump: {e}\n\n{USAGE}");
            std::process::exit(2);
        }
    };

    let mut term = Terminal::with_history(opts.rows, opts.cols, opts.history);

    if let Some(path) = &opts.raw {
        let data = match std::fs::read(path) {
            Ok(d) => d,
            Err(e) => {
                eprintln!("vt-dump: cannot read {path}: {e}");
                std::process::exit(1);
            }
        };
        term.feed(&data);
    } else {
        if opts.cmd.is_empty() {
            eprintln!("vt-dump: no command given\n\n{USAGE}");
            std::process::exit(2);
        }
        if let Err(e) = run_pty(&opts, &mut term) {
            eprintln!("vt-dump: {e}");
            std::process::exit(1);
        }
    }

    let out = if opts.ansi {
        dump_ansi(&term)
    } else {
        dump_text(&term, opts.with_history)
    };
    print!("{out}");
}

fn parse_args<I: IntoIterator<Item = String>>(args: I) -> Result<Opts, String> {
    let mut o = Opts::default();
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        let mut next_val = |name: &str| -> Result<String, String> {
            it.next().ok_or_else(|| format!("missing value for {name}"))
        };
        match a.as_str() {
            "--" => {
                o.cmd.extend(it.by_ref());
                break;
            }
            "-h" | "--help" => {
                print!("{USAGE}");
                std::process::exit(0);
            }
            "--cols" => {
                o.cols = next_val("--cols")?
                    .parse()
                    .map_err(|_| "bad --cols".to_string())?
            }
            "--rows" => {
                o.rows = next_val("--rows")?
                    .parse()
                    .map_err(|_| "bad --rows".to_string())?
            }
            "--history" => {
                o.history = next_val("--history")?
                    .parse()
                    .map_err(|_| "bad --history".to_string())?
            }
            "--timeout" => {
                o.timeout_ms = next_val("--timeout")?
                    .parse()
                    .map_err(|_| "bad --timeout".to_string())?
            }
            "--grace" => {
                o.grace_ms = next_val("--grace")?
                    .parse()
                    .map_err(|_| "bad --grace".to_string())?
            }
            "--ansi" => o.ansi = true,
            "--history-dump" => o.with_history = true,
            "--raw" => o.raw = Some(next_val("--raw")?),
            other => {
                if let Some(v) = other.strip_prefix("--cols=") {
                    o.cols = v.parse().map_err(|_| "bad --cols".to_string())?;
                } else if let Some(v) = other.strip_prefix("--rows=") {
                    o.rows = v.parse().map_err(|_| "bad --rows".to_string())?;
                } else if other.starts_with('-') {
                    return Err(format!("unknown option {other}"));
                } else {
                    o.cmd.push(a);
                    o.cmd.extend(it.by_ref());
                    break;
                }
            }
        }
    }
    o.cols = o.cols.max(1);
    o.rows = o.rows.max(1);
    Ok(o)
}

fn run_pty(
    opts: &Opts,
    term: &mut Terminal,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let program = opts.cmd[0].clone();
    let args = opts.cmd[1..].to_vec();
    let cfg = PtyConfig::new(program)
        .args(args)
        .size(opts.cols as u16, opts.rows as u16);
    let mut pty = Pty::spawn(cfg)?;
    let mut reader = pty.take_reader().ok_or("pty reader unavailable")?;

    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    std::thread::spawn(move || {
        let mut buf = [0u8; 65536];
        loop {
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if tx.send(buf[..n].to_vec()).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        // Dropping tx disconnects the channel: that is our EOF signal.
    });

    let start = Instant::now();
    let mut last_data = Instant::now();
    let mut child_exited = false;
    let mut exited_at: Option<Instant> = None;

    loop {
        match rx.recv_timeout(Duration::from_millis(15)) {
            Ok(chunk) => {
                last_data = Instant::now();
                term.feed(&chunk);
                let resp = term.take_responses();
                if !resp.is_empty() {
                    let _ = pty.write_all(&resp);
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }

        if !child_exited {
            if let Ok(Some(_status)) = pty.try_wait() {
                child_exited = true;
                exited_at = Some(Instant::now());
            }
        }
        let grace = Duration::from_millis(opts.grace_ms);
        if let Some(at) = exited_at {
            if at.elapsed() > grace && last_data.elapsed() > grace {
                break;
            }
        }
        if start.elapsed() > Duration::from_millis(opts.timeout_ms) {
            let _ = pty.kill();
            break;
        }
    }

    // Pull anything still queued.
    while let Ok(chunk) = rx.try_recv() {
        term.feed(&chunk);
    }
    Ok(())
}

fn dump_text(term: &Terminal, with_history: bool) -> String {
    let mut lines: Vec<String> = Vec::new();
    if with_history {
        lines.extend(term.history_lines());
    }
    lines.extend(term.screen_lines());
    let mut s = lines.join("\n");
    s.push('\n');
    s
}

fn ansi_color(c: Color) -> Option<String> {
    match c.kind() {
        littera_vt::color::ColorKind::Default => None,
        littera_vt::color::ColorKind::Indexed => Some(format!("5;{}", c.index())),
        littera_vt::color::ColorKind::Rgb => {
            let (r, g, b) = c.to_rgb();
            Some(format!("2;{r};{g};{b}"))
        }
    }
}

fn dump_ansi(term: &Terminal) -> String {
    let mut out = String::new();
    for row in 0..term.rows() {
        let mut cur = Attrs::default();
        let mut last_was_blank = false;
        for col in 0..term.cols() {
            let cell = term.cell(row, col);
            if cell.is_continuation() {
                continue;
            }
            if cell.attrs != cur {
                out.push_str("\x1b[0");
                let a = cell.attrs;
                if a.flags & 1 != 0 {
                    out.push_str(";1");
                }
                if a.flags & 2 != 0 {
                    out.push_str(";2");
                }
                if a.flags & 4 != 0 {
                    out.push_str(";3");
                }
                if a.flags & 8 != 0 {
                    out.push_str(";5");
                }
                if a.flags & 16 != 0 {
                    out.push_str(";7");
                }
                if a.flags & 32 != 0 {
                    out.push_str(";8");
                }
                if a.flags & 64 != 0 {
                    out.push_str(";9");
                }
                match a.underline {
                    littera_vt::Underline::None => {}
                    littera_vt::Underline::Single => out.push_str(";4"),
                    littera_vt::Underline::Double => out.push_str(";21"),
                    littera_vt::Underline::Curly => out.push_str(";4:3"),
                    littera_vt::Underline::Dotted => out.push_str(";4:4"),
                    littera_vt::Underline::Dashed => out.push_str(";4:5"),
                }
                if let Some(c) = ansi_color(a.fg) {
                    out.push_str(&format!(";38;{c}"));
                }
                if let Some(c) = ansi_color(a.bg) {
                    out.push_str(&format!(";48;{c}"));
                }
                out.push('m');
                cur = a;
            }
            match term.cluster_str(cell.cluster) {
                Some(s) => {
                    out.push_str(s);
                    last_was_blank = false;
                }
                None => {
                    out.push(cell.ch);
                    last_was_blank = cell.ch == ' ' && cell.attrs.is_plain();
                }
            }
        }
        if !cur.is_plain() {
            out.push_str("\x1b[0m");
        }
        // Trim plain trailing blanks but keep styled background cells.
        if last_was_blank {
            while out.ends_with(' ') {
                out.pop();
            }
        }
        out.push('\n');
    }
    out
}
