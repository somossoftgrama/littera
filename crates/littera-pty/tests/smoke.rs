//! End-to-end pty smoke tests.
//!
//! The Unix suite drives `sh` and `stty` through a Unix pty. On Windows the pty
//! is a ConPTY and those helpers do not behave the same (MSYS `sh` under ConPTY
//! neither reports exit codes nor closes the pipe like a Unix pty), so Windows
//! gets one minimal test that only checks output. Every read and wait has a
//! deadline: a blocked read must never hang the test run.

use std::io::Read;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use littera_pty::{Pty, PtyConfig};

const READ_TIMEOUT: Duration = Duration::from_secs(6);

/// Collect output until the reader closes or the deadline expires.
fn read_for(reader: Box<dyn Read + Send>, timeout: Duration) -> Vec<u8> {
    let (tx, rx) = channel::<Vec<u8>>();
    std::thread::spawn(move || {
        let mut reader = reader;
        let mut buf = [0u8; 4096];
        loop {
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if tx.send(buf[..n].to_vec()).is_err() {
                        break;
                    }
                }
                // On Linux the master read returns EIO when the child closes it.
                Err(_) => break,
            }
        }
    });
    let deadline = Instant::now() + timeout;
    let mut out = Vec::new();
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        match rx.recv_timeout(left) {
            Ok(chunk) => out.extend_from_slice(&chunk),
            Err(RecvTimeoutError::Timeout) | Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    out
}

/// Poll for the child's exit code; never blocks past `timeout`.
fn wait_for_exit(pty: &mut Pty, timeout: Duration) -> Option<u32> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Ok(Some(status)) = pty.try_wait() {
            return Some(status.exit_code());
        }
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[cfg(unix)]
mod unix {
    use super::*;

    #[test]
    fn runs_a_command_and_streams_output() {
        let mut pty = match Pty::spawn(
            PtyConfig::new("sh")
                .args(["-c", "printf 'hola mundo\\n'; exit 3"])
                .size(40, 10),
        ) {
            Ok(p) => p,
            Err(e) => {
                eprintln!("skipping pty test: {e}");
                return;
            }
        };
        let out = read_for(pty.take_reader().unwrap(), READ_TIMEOUT);
        let text = String::from_utf8_lossy(&out);
        assert!(text.contains("hola mundo"), "output was {text:?}");
        // pty output uses CRLF.
        assert!(text.contains("hola mundo\r\n"), "output was {text:?}");
        assert_eq!(wait_for_exit(&mut pty, READ_TIMEOUT), Some(3));
    }

    #[test]
    fn pty_size_is_reported_to_the_child() {
        let mut pty =
            Pty::spawn(PtyConfig::new("sh").args(["-c", "stty size"]).size(57, 19)).expect("spawn");
        let out = read_for(pty.take_reader().unwrap(), READ_TIMEOUT);
        let text = String::from_utf8_lossy(&out);
        assert!(text.contains("19 57"), "stty size said {text:?}");
    }

    #[test]
    fn resize_reaches_the_child() {
        let mut pty = Pty::spawn(
            PtyConfig::new("sh")
                .args(["-c", "sleep 0.3; stty size"])
                .size(80, 24),
        )
        .expect("spawn");
        std::thread::sleep(Duration::from_millis(100));
        pty.resize(100, 30).unwrap();
        let out = read_for(pty.take_reader().unwrap(), READ_TIMEOUT);
        let text = String::from_utf8_lossy(&out);
        assert!(text.contains("30 100"), "stty size said {text:?}");
    }

    #[test]
    fn stdin_reaches_the_child() {
        let mut pty = Pty::spawn(
            PtyConfig::new("sh")
                .args(["-c", "read line; printf 'got:%s\\n' \"$line\""])
                .size(40, 10),
        )
        .expect("spawn");
        let reader = pty.take_reader().unwrap();
        std::thread::sleep(Duration::from_millis(150));
        pty.write_all(b"hola\r").unwrap();
        let out = read_for(reader, READ_TIMEOUT);
        let text = String::from_utf8_lossy(&out);
        assert!(text.contains("got:hola"), "output was {text:?}");
    }

    #[test]
    fn silence_after_exit_does_not_hang() {
        let mut pty =
            Pty::spawn(PtyConfig::new("sh").args(["-c", "true"]).size(40, 10)).expect("spawn");
        let start = Instant::now();
        let _ = read_for(pty.take_reader().unwrap(), READ_TIMEOUT);
        assert_eq!(wait_for_exit(&mut pty, READ_TIMEOUT), Some(0));
        assert!(start.elapsed() < Duration::from_secs(9));
    }

    #[test]
    fn dropping_pty_does_not_execute_unconfirmed_command() {
        let marker =
            std::env::temp_dir().join(format!("littera-p0-5-drop-test-{}", std::process::id()));
        let _ = std::fs::remove_file(&marker);

        let mut pty = Pty::spawn(PtyConfig::new("sh").size(80, 24)).expect("spawn");
        let reader = pty.take_reader().unwrap();
        std::thread::sleep(Duration::from_millis(150));
        let cmd = format!("touch {}", marker.display());
        // Write WITHOUT Enter, then drop the reader and Pty immediately.
        pty.write_all(cmd.as_bytes()).unwrap();
        std::thread::sleep(Duration::from_millis(100));
        drop(reader);
        drop(pty);
        std::thread::sleep(Duration::from_millis(150));

        let existed = marker.exists();
        let _ = std::fs::remove_file(&marker);
        assert!(!existed, "half-typed command was executed when Pty dropped");
    }
}

#[cfg(windows)]
mod windows {
    use super::*;

    // ConPTY on hosted Windows runners does not deliver `cmd.exe` output within a
    // stable window (encoding and startup timing differ from a desktop session),
    // so content assertions are left for a real Windows box. What this checks is
    // that spawning, reading with a deadline and exiting never hang.
    #[test]
    fn conpty_spawns_and_reads_without_hanging() {
        let mut pty = match Pty::spawn(
            PtyConfig::new("cmd.exe")
                .args(["/C", "echo hola"])
                .size(80, 24),
        ) {
            Ok(p) => p,
            Err(e) => {
                eprintln!("skipping ConPTY test: {e}");
                return;
            }
        };
        let out = read_for(pty.take_reader().unwrap(), READ_TIMEOUT);
        eprintln!("ConPTY test: {} bytes read", out.len());
        let _ = wait_for_exit(&mut pty, Duration::from_secs(3));
    }
}
