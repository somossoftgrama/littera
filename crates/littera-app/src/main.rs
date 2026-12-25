//! littera: a terminal emulator for power users, written in Rust.

// Release builds on Windows use the GUI subsystem so double-clicking the exe
// does not open a black console window next to the terminal. The CLI paths
// attach to the parent console explicitly when they need to print.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod edit;
mod gpu;
mod icon;
mod keys;
mod screenshot;
mod search;
mod tabs;

use std::path::PathBuf;

use winit::event_loop::EventLoop;

/// Attach to the parent console on Windows so `--help`, `--screenshot`,
/// `--window-smoke` and startup errors can write to the terminal that launched
/// us even under the GUI subsystem. No-op on other platforms and safe to call
/// more than once.
#[cfg(windows)]
pub(crate) fn attach_console() {
    use std::sync::Once;

    // ATTACH_PARENT_PROCESS is (DWORD)-1.
    const ATTACH_PARENT_PROCESS: u32 = 0xFFFF_FFFF;

    // Declared by hand to avoid a new crate for a single Win32 call.
    unsafe extern "system" {
        fn AttachConsole(pid: u32) -> i32;
    }

    static ONCE: Once = Once::new();
    ONCE.call_once(|| unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    });
}

#[cfg(not(windows))]
pub(crate) fn attach_console() {}

/// True when the command line asks for console output before the window loop.
fn cli_output_requested(args: &[String]) -> bool {
    args.iter().any(|a| {
        matches!(
            a.as_str(),
            "-h" | "--help"
                | "-V"
                | "--version"
                | "--window-smoke"
                | "--register-context-menu"
                | "--unregister-context-menu"
        ) || a == "--screenshot"
            || a.starts_with("--screenshot=")
    })
}

const VERSION: &str = env!("CARGO_PKG_VERSION");

const USAGE: &str = "\
littera: terminal emulator

USAGE:
  littera [OPTIONS] [-- <command> [args...]]

OPTIONS:
  --config PATH              config file (default: $LITTERA_CONFIG or the platform path)
  --cwd PATH                 initial working directory
  --shell CMD                run CMD through the platform shell
  --width N                  window width in logical pixels (default 900)
  --height N                 window height in logical pixels (default 560)
  --cols N                   terminal columns (screenshot mode; window mode derives them)
  --rows N                   terminal rows (screenshot mode; window mode derives them)
  --screenshot PATH          render offscreen to a PNG and exit (no window needed)
  --delay MS                 screenshot mode: time to wait for output (default 600)
  --scroll N                 screenshot mode: scroll the view N lines into history
  --search TEXT              screenshot mode: open the search footer with TEXT
  --hold                     keep the window open after the command exits
  --window-smoke             open the window, draw once and exit (CI smoke test)
  --register-context-menu    Windows: add 'Open in Littera' to Explorer right-click menu
  --unregister-context-menu  Windows: remove 'Open in Littera' from Explorer menu
  -V, --version              show version
  -h, --help                 show this help
";

#[derive(Clone, Debug)]
pub struct Options {
    pub config: Option<PathBuf>,
    pub cwd: Option<PathBuf>,
    pub command: Vec<String>,
    pub shell_cmd: Option<String>,
    pub width: u32,
    pub height: u32,
    pub cols: Option<usize>,
    pub rows: Option<usize>,
    pub screenshot: Option<PathBuf>,
    pub delay_ms: u64,
    pub scroll: isize,
    pub search: Option<String>,
    pub hold: bool,
    pub window_smoke: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            config: None,
            cwd: None,
            command: Vec::new(),
            shell_cmd: None,
            width: 900,
            height: 560,
            cols: None,
            rows: None,
            screenshot: None,
            delay_ms: 600,
            scroll: 0,
            search: None,
            hold: false,
            window_smoke: false,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum UserEvent {
    PtyData(u64),
    PtyEof(u64),
}

fn parse_args<I: IntoIterator<Item = String>>(args: I) -> Result<Options, String> {
    let mut o = Options::default();
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        let mut value = |name: &str| -> Result<String, String> {
            it.next().ok_or_else(|| format!("missing value for {name}"))
        };
        match a.as_str() {
            "--" => {
                o.command.extend(it.by_ref());
                break;
            }
            "-h" | "--help" => {
                print!("{USAGE}");
                std::process::exit(0);
            }
            "-V" | "--version" => {
                println!("littera {VERSION}");
                std::process::exit(0);
            }
            "--register-context-menu" => {
                if let Err(e) = register_context_menu(true) {
                    eprintln!("littera: {e}");
                    std::process::exit(1);
                }
                std::process::exit(0);
            }
            "--unregister-context-menu" => {
                if let Err(e) = register_context_menu(false) {
                    eprintln!("littera: {e}");
                    std::process::exit(1);
                }
                std::process::exit(0);
            }
            "--config" => o.config = Some(PathBuf::from(value("--config")?)),
            "--cwd" => o.cwd = Some(PathBuf::from(value("--cwd")?)),
            "--shell" => o.shell_cmd = Some(value("--shell")?),
            "--width" => {
                o.width = value("--width")?
                    .parse()
                    .map_err(|_| "bad --width".to_string())?
            }
            "--height" => {
                o.height = value("--height")?
                    .parse()
                    .map_err(|_| "bad --height".to_string())?
            }
            "--cols" => {
                o.cols = Some(
                    value("--cols")?
                        .parse()
                        .map_err(|_| "bad --cols".to_string())?,
                )
            }
            "--rows" => {
                o.rows = Some(
                    value("--rows")?
                        .parse()
                        .map_err(|_| "bad --rows".to_string())?,
                )
            }
            "--screenshot" => o.screenshot = Some(PathBuf::from(value("--screenshot")?)),
            "--delay" => {
                o.delay_ms = value("--delay")?
                    .parse()
                    .map_err(|_| "bad --delay".to_string())?
            }
            "--scroll" => {
                o.scroll = value("--scroll")?
                    .parse()
                    .map_err(|_| "bad --scroll".to_string())?
            }
            "--search" => o.search = Some(value("--search")?),
            "--hold" => o.hold = true,
            "--window-smoke" => o.window_smoke = true,
            other => {
                if let Some(v) = other.strip_prefix("--config=") {
                    o.config = Some(PathBuf::from(v));
                } else if let Some(v) = other.strip_prefix("--cwd=") {
                    o.cwd = Some(PathBuf::from(v));
                } else if let Some(v) = other.strip_prefix("--shell=") {
                    o.shell_cmd = Some(v.to_string());
                } else if let Some(v) = other.strip_prefix("--screenshot=") {
                    o.screenshot = Some(PathBuf::from(v));
                } else if let Some(v) = other.strip_prefix("--delay=") {
                    o.delay_ms = v.parse().map_err(|_| "bad --delay".to_string())?;
                } else if let Some(v) = other.strip_prefix("--width=") {
                    o.width = v.parse().map_err(|_| "bad --width".to_string())?;
                } else if let Some(v) = other.strip_prefix("--height=") {
                    o.height = v.parse().map_err(|_| "bad --height".to_string())?;
                } else if let Some(v) = other.strip_prefix("--cols=") {
                    o.cols = Some(v.parse().map_err(|_| "bad --cols".to_string())?);
                } else if let Some(v) = other.strip_prefix("--rows=") {
                    o.rows = Some(v.parse().map_err(|_| "bad --rows".to_string())?);
                } else if let Some(v) = other.strip_prefix("--scroll=") {
                    o.scroll = v.parse().map_err(|_| "bad --scroll".to_string())?;
                } else if let Some(v) = other.strip_prefix("--search=") {
                    o.search = Some(v.to_string());
                } else if other.starts_with('-') {
                    return Err(format!("unknown option {other}"));
                } else {
                    o.command.push(a);
                    o.command.extend(it.by_ref());
                    break;
                }
            }
        }
    }
    o.width = o.width.max(16);
    o.height = o.height.max(16);
    Ok(o)
}

fn main() {
    // Use args_os() so non-UTF-8 arguments never panic on startup.
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    if cli_output_requested(&args) {
        attach_console();
    }
    let opts = match parse_args(args) {
        Ok(o) => o,
        Err(e) => {
            attach_console();
            eprintln!("littera: {e}\n\n{USAGE}");
            std::process::exit(2);
        }
    };
    if let Some(dir) = &opts.cwd {
        if let Err(e) = std::env::set_current_dir(dir) {
            attach_console();
            eprintln!("littera: cannot change directory to {}: {e}", dir.display());
        }
    }

    let config_path = opts
        .config
        .clone()
        .or_else(littera_config::Config::default_path);
    let config = match &config_path {
        Some(p) => match littera_config::Config::load(p) {
            Ok((cfg, warnings)) => {
                for w in warnings {
                    attach_console();
                    eprintln!("littera: config warning: {w}");
                }
                cfg
            }
            Err(e) => {
                attach_console();
                eprintln!(
                    "littera: config error in {}: {e} (falling back to defaults)",
                    p.display()
                );
                littera_config::Config::default()
            }
        },
        None => littera_config::Config::default(),
    };

    if opts.screenshot.is_some() {
        attach_console();
        if let Err(e) = screenshot::run(&opts, &config) {
            attach_console();
            eprintln!("littera: {e}");
            std::process::exit(1);
        }
        return;
    }

    let event_loop = match EventLoop::<UserEvent>::with_user_event().build() {
        Ok(el) => el,
        Err(e) => {
            attach_console();
            eprintln!("littera: cannot start the event loop: {e}");
            std::process::exit(1);
        }
    };
    let proxy = event_loop.create_proxy();
    let mut app = app::App::new(opts, config, proxy);
    if let Err(e) = event_loop.run_app(&mut app) {
        attach_console();
        eprintln!("littera: event loop error: {e}");
        std::process::exit(1);
    }
}

#[cfg(windows)]
fn register_context_menu(enable: bool) -> Result<(), String> {
    use std::process::Command;

    let keys = [
        r"HKCU\Software\Classes\Directory\Background\shell\Littera",
        r"HKCU\Software\Classes\Directory\shell\Littera",
    ];
    if !enable {
        for key in keys {
            let _ = Command::new("reg").args(["delete", key, "/f"]).status();
        }
        println!("littera: removed 'Open in Littera' from Windows Explorer context menu");
        return Ok(());
    }

    let exe =
        std::env::current_exe().map_err(|e| format!("cannot locate littera executable: {e}"))?;
    let exe_str = exe.to_string_lossy();
    let icon = format!("{exe_str},0");
    let cmd_bg = format!("\"{exe_str}\" --cwd \"%V\"");
    let cmd_dir = format!("\"{exe_str}\" --cwd \"%V\"");

    for (i, key) in keys.iter().enumerate() {
        let cmd_key = format!("{key}\\command");
        let cmd_val = if i == 0 { &cmd_bg } else { &cmd_dir };
        for args in [
            vec!["add", key, "/ve", "/d", "Open in Littera", "/f"],
            vec!["add", key, "/v", "Icon", "/d", &icon, "/f"],
            vec!["add", &cmd_key, "/ve", "/d", cmd_val, "/f"],
        ] {
            let status = Command::new("reg")
                .args(&args)
                .status()
                .map_err(|e| format!("failed to run reg.exe: {e}"))?;
            if !status.success() {
                return Err(format!("reg.exe failed for {key}"));
            }
        }
    }
    println!("littera: added 'Open in Littera' to Windows Explorer context menu");
    Ok(())
}

#[cfg(not(windows))]
fn register_context_menu(_enable: bool) -> Result<(), String> {
    Err("Windows Explorer context menu integration is only available on Windows".into())
}

#[cfg(test)]
mod cli_tests {
    use super::*;

    #[test]
    fn parse_args_accepts_equals_forms() {
        let opts = parse_args([
            "--screenshot=/tmp/out.png".to_string(),
            "--config=/tmp/cfg.toml".to_string(),
            "--delay=250".to_string(),
            "--width=1024".to_string(),
            "--height=600".to_string(),
        ])
        .unwrap();
        assert_eq!(opts.screenshot, Some(PathBuf::from("/tmp/out.png")));
        assert_eq!(opts.config, Some(PathBuf::from("/tmp/cfg.toml")));
        assert_eq!(opts.delay_ms, 250);
        assert_eq!(opts.width, 1024);
        assert_eq!(opts.height, 600);
    }

    #[test]
    fn cli_output_requested_detects_version_and_screenshot() {
        assert!(cli_output_requested(&["--version".to_string()]));
        assert!(cli_output_requested(&["-V".to_string()]));
        assert!(cli_output_requested(&["--screenshot=a.png".to_string()]));
    }
}
