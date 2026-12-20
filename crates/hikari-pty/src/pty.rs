use std::io::{Read, Write};
use std::thread;

use hikari_core::{Capabilities, CoreError, EventSink, Result, Transport, TransportEvent};
use parking_lot::Mutex;
use portable_pty::{native_pty_system, ChildKiller, CommandBuilder, MasterPty, PtySize};

use crate::ShellProfile;

pub struct PtyTransport {
    master: Mutex<Option<Box<dyn MasterPty + Send>>>,
    writer: Mutex<Option<Box<dyn Write + Send>>>,
    killer: Mutex<Box<dyn ChildKiller + Send + Sync>>,
}

impl PtyTransport {
    pub fn spawn(profile: &ShellProfile, cols: u16, rows: u16, sink: EventSink) -> Result<Self> {
        let pair = native_pty_system()
            .openpty(size(cols, rows))
            .map_err(CoreError::other)?;

        let mut cmd = CommandBuilder::new(&profile.command);
        // For WSL profiles, replace the default `--cd ~` when an explicit cwd is set.
        if profile.icon.as_deref() == Some("wsl") && profile.cwd.is_some() {
            let mut i = 0;
            while i < profile.args.len() {
                if profile.args[i] == "--cd"
                    && profile.args.get(i + 1).map(String::as_str) == Some("~")
                {
                    i += 2;
                    continue;
                }
                cmd.arg(&profile.args[i]);
                i += 1;
            }
        } else {
            cmd.args(&profile.args);
        }
        match &profile.cwd {
            Some(dir) => cmd.cwd(dir),
            None => {
                if let Some(home) = home_dir() {
                    cmd.cwd(home);
                }
            }
        }
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        cmd.env("TERM_PROGRAM", "HikariTerm");
        for (k, v) in &profile.env {
            if !k.is_empty() && !k.contains('\0') && !k.contains('=') {
                cmd.env(k, v);
            }
        }

        let mut child = pair.slave.spawn_command(cmd).map_err(CoreError::other)?;
        // The slave handle must be dropped, or reads never see EOF on Unix.
        drop(pair.slave);

        let mut killer = child.clone_killer();
        let mut reader = match pair.master.try_clone_reader() {
            Ok(r) => r,
            Err(e) => {
                let _ = child.kill();
                return Err(CoreError::other(e));
            }
        };
        let writer = match pair.master.take_writer() {
            Ok(w) => w,
            Err(e) => {
                let _ = child.kill();
                return Err(CoreError::other(e));
            }
        };

        let out = sink.clone();
        let reader_handle =
            match thread::Builder::new()
                .name("pty-reader".into())
                .spawn(move || {
                    let mut buf = vec![0u8; 64 * 1024];
                    loop {
                        match reader.read(&mut buf) {
                            Ok(0) | Err(_) => break,
                            Ok(n) => out(TransportEvent::Data(buf[..n].to_vec())),
                        }
                    }
                }) {
                Ok(h) => h,
                Err(e) => {
                    let _ = child.kill();
                    return Err(e.into());
                }
            };

        // On Windows, ConPTY does not close the reader when the child exits,
        // so the exit is reported from a separate wait thread. On Unix we join
        // the reader thread first so trailing output is delivered before Exit.
        if let Err(e) = thread::Builder::new()
            .name("pty-wait".into())
            .spawn(move || {
                let code = child.wait().ok().map(|s| s.exit_code() as i32);
                #[cfg(unix)]
                {
                    let _ = reader_handle.join();
                }
                #[cfg(not(unix))]
                {
                    let _ = reader_handle;
                    std::thread::sleep(std::time::Duration::from_millis(25));
                }
                sink(TransportEvent::Exit(code));
            })
        {
            let _ = killer.kill();
            return Err(e.into());
        }

        Ok(Self {
            master: Mutex::new(Some(pair.master)),
            writer: Mutex::new(Some(writer)),
            killer: Mutex::new(killer),
        })
    }
}

impl Transport for PtyTransport {
    fn kind(&self) -> &'static str {
        "local"
    }

    fn write(&self, data: &[u8]) -> Result<()> {
        let mut guard = self.writer.lock();
        let w = guard.as_mut().ok_or(CoreError::Closed)?;
        w.write_all(data)?;
        w.flush()?;
        Ok(())
    }

    fn resize(&self, cols: u16, rows: u16) -> Result<()> {
        let guard = self.master.lock();
        let m = guard.as_ref().ok_or(CoreError::Closed)?;
        m.resize(size(cols, rows)).map_err(CoreError::other)
    }

    fn close(&self) -> Result<()> {
        let _ = self.killer.lock().kill();
        // Drop master BEFORE writer so any thread blocked in write_all unblocks
        // instead of deadlocking close().
        self.master.lock().take();
        self.writer.lock().take();
        Ok(())
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            resize: true,
            ..Default::default()
        }
    }
}

impl Drop for PtyTransport {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

fn size(cols: u16, rows: u16) -> PtySize {
    PtySize {
        cols: cols.max(1),
        rows: rows.max(1),
        pixel_width: 0,
        pixel_height: 0,
    }
}

fn home_dir() -> Option<std::path::PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(Into::into)
}
