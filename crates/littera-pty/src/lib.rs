//! Cross-platform pty session (ConPTY on Windows, openpty on Unix) on top of
//! `portable-pty`.

use std::io::{Read, Write};

use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};

pub use portable_pty::ExitStatus;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

#[derive(Clone, Debug)]
pub struct PtyConfig {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: Option<String>,
    pub env: Vec<(String, String)>,
    pub cols: u16,
    pub rows: u16,
}

impl PtyConfig {
    pub fn new(program: impl Into<String>) -> Self {
        PtyConfig {
            program: program.into(),
            args: Vec::new(),
            cwd: None,
            env: Vec::new(),
            cols: 80,
            rows: 24,
        }
    }

    pub fn args<I, S>(mut self, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.args.extend(args.into_iter().map(Into::into));
        self
    }

    pub fn arg(mut self, arg: impl Into<String>) -> Self {
        self.args.push(arg.into());
        self
    }

    pub fn cwd(mut self, dir: impl Into<String>) -> Self {
        self.cwd = Some(dir.into());
        self
    }

    pub fn env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.env.push((key.into(), value.into()));
        self
    }

    pub fn size(mut self, cols: u16, rows: u16) -> Self {
        self.cols = cols.max(1);
        self.rows = rows.max(1);
        self
    }
}

pub struct Pty {
    master: Box<dyn MasterPty + Send>,
    child: Box<dyn Child + Send + Sync>,
    reader: Option<Box<dyn Read + Send>>,
    writer_tx: Option<std::sync::mpsc::SyncSender<Vec<u8>>>,
    writer_thread: Option<std::thread::JoinHandle<()>>,
}

impl Pty {
    pub fn spawn(cfg: PtyConfig) -> Result<Pty> {
        let pty_system = native_pty_system();
        let pair = pty_system.openpty(PtySize {
            rows: cfg.rows,
            cols: cfg.cols,
            pixel_width: 0,
            pixel_height: 0,
        })?;

        let mut cmd = CommandBuilder::new(&cfg.program);
        for a in &cfg.args {
            cmd.arg(a);
        }
        if let Some(cwd) = &cfg.cwd {
            cmd.cwd(cwd);
        }
        if !cfg.env.iter().any(|(k, _)| k == "TERM") {
            cmd.env("TERM", "xterm-256color");
        }
        for (k, v) in &cfg.env {
            cmd.env(k, v);
        }

        let child = pair.slave.spawn_command(cmd)?;
        // Close the slave side so the reader sees EOF when the child exits.
        drop(pair.slave);

        let reader = pair.master.try_clone_reader()?;
        let mut writer = pair.master.take_writer()?;

        // Offload PTY writes onto a dedicated thread with a bounded queue so
        // large pastes cannot freeze the UI thread.
        let (writer_tx, writer_rx) = std::sync::mpsc::sync_channel::<Vec<u8>>(512);
        let writer_thread = std::thread::Builder::new()
            .name("littera-pty-writer".into())
            .spawn(move || {
                while let Ok(chunk) = writer_rx.recv() {
                    if writer.write_all(&chunk).is_err() || writer.flush().is_err() {
                        break;
                    }
                }
            })?;

        Ok(Pty {
            master: pair.master,
            child,
            reader: Some(reader),
            writer_tx: Some(writer_tx),
            writer_thread: Some(writer_thread),
        })
    }

    /// Take the output reader once (blocking reads).
    pub fn take_reader(&mut self) -> Option<Box<dyn Read + Send>> {
        self.reader.take()
    }

    pub fn write_all(&mut self, data: &[u8]) -> std::io::Result<()> {
        if data.is_empty() {
            return Ok(());
        }
        let Some(tx) = &self.writer_tx else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::BrokenPipe,
                "pty writer closed",
            ));
        };
        match tx.try_send(data.to_vec()) {
            Ok(()) => Ok(()),
            Err(std::sync::mpsc::TrySendError::Full(_)) => Err(std::io::Error::new(
                std::io::ErrorKind::WouldBlock,
                "pty write queue full",
            )),
            Err(std::sync::mpsc::TrySendError::Disconnected(_)) => Err(std::io::Error::new(
                std::io::ErrorKind::BrokenPipe,
                "pty writer closed",
            )),
        }
    }

    pub fn resize(&mut self, cols: u16, rows: u16) -> Result<()> {
        self.master.resize(PtySize {
            rows: rows.max(1),
            cols: cols.max(1),
            pixel_width: 0,
            pixel_height: 0,
        })?;
        Ok(())
    }

    pub fn try_wait(&mut self) -> std::io::Result<Option<ExitStatus>> {
        self.child.try_wait()
    }

    pub fn wait(&mut self) -> std::io::Result<ExitStatus> {
        self.child.wait()
    }

    pub fn kill(&mut self) -> std::io::Result<()> {
        self.child.kill()
    }

    pub fn pid(&self) -> Option<u32> {
        self.child.process_id()
    }

    pub fn size(&self) -> Option<(u16, u16)> {
        self.master.get_size().ok().map(|s| (s.cols, s.rows))
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        // Terminate and reap the child BEFORE `writer` and `master` drop:
        // portable-pty's Unix writer sends `\n` and EOT on drop, which would
        // execute any half-typed command if the shell were still alive.
        if matches!(self.child.try_wait(), Ok(Some(_))) {
            return;
        }

        #[cfg(unix)]
        {
            const SIGHUP: i32 = 1;
            const SIGKILL: i32 = 9;
            unsafe extern "C" {
                fn kill(pid: i32, sig: i32) -> i32;
            }

            let pgid = self
                .master
                .process_group_leader()
                .or_else(|| self.child.process_id().map(|p| p as i32));
            if let Some(pg) = pgid.filter(|&p| p > 0) {
                unsafe {
                    kill(-pg, SIGHUP);
                }
            }
            if let Some(pid) = self.child.process_id().filter(|&p| p > 0) {
                unsafe {
                    kill(pid as i32, SIGHUP);
                }
            }

            let deadline = std::time::Instant::now() + std::time::Duration::from_millis(250);
            loop {
                if matches!(self.child.try_wait(), Ok(Some(_))) {
                    return;
                }
                if std::time::Instant::now() >= deadline {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }

            if let Some(pg) = pgid.filter(|&p| p > 0) {
                unsafe {
                    kill(-pg, SIGKILL);
                }
            }
            let _ = self.child.kill();
            let reap_deadline = std::time::Instant::now() + std::time::Duration::from_millis(500);
            while std::time::Instant::now() < reap_deadline {
                if matches!(self.child.try_wait(), Ok(Some(_))) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }

        #[cfg(not(unix))]
        {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }

        // Now that the child is dead and reaped, close the writer channel.
        // We do not block-join the writer thread: on macOS, writing EOT
        // during UnixMasterWriter drop can block if another handle holds the master.
        drop(self.writer_tx.take());
        drop(self.writer_thread.take());
    }
}
