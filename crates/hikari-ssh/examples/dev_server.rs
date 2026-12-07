//! A small SSH server for trying HikariTerm's SSH features locally, without
//! installing OpenSSH Server or touching a real machine.
//!
//!     cargo run -p hikari-ssh --example dev_server -- [port]
//!
//! - Listens on 127.0.0.1 (default port 2222).
//! - User `test`, password `test`.
//! - User `mfa`: keyboard-interactive, password `test` then code `123456`.
//! - Any user: public keys listed in `<home>/.ssh/authorized_keys`.
//! - Shells are real local shells (PowerShell on Windows) in a PTY.
//! - SFTP serves `<home>/files` as "/" (for the file browser and uploads).
//! - `exec` requests run in a POSIX shell (Git Bash on Windows) with HOME set
//!   to the server's own throwaway home, so "Install on server" works.
//!
//! The home folder (with the server's host key) is printed at startup.
//! DEV USE ONLY: it binds to localhost and accepts fixed passwords.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use hikari_core::{Transport, TransportEvent};
use hikari_pty::{detect_shells, PtyTransport, ShellProfile};
use hikari_ssh::ssh_key::{Algorithm, LineEnding, PrivateKey};
use parking_lot::Mutex;
use russh::server::{self, Auth, Msg, Response, Server as _, Session, VerifiedPublicKey};
use russh::{Channel, ChannelId};
use tokio::net::TcpListener;

#[path = "../tests/support/sftp_fs.rs"]
mod sftp_fs;

#[derive(Clone)]
struct Dev {
    home: PathBuf,
    shell: ShellProfile,
    /// Open shells and the size requested for each channel, per connection.
    ptys: Arc<Mutex<HashMap<ChannelId, Arc<PtyTransport>>>>,
    sizes: Arc<Mutex<HashMap<ChannelId, (u16, u16)>>>,
    /// Session channel objects until they become a shell, exec or SFTP.
    channels: Arc<Mutex<HashMap<ChannelId, Channel<Msg>>>>,
}

impl server::Server for Dev {
    type Handler = Self;
    fn new_client(&mut self, peer: Option<std::net::SocketAddr>) -> Self {
        println!("connection from {peer:?}");
        Self {
            ptys: Arc::default(),
            sizes: Arc::default(),
            channels: Arc::default(),
            ..self.clone()
        }
    }
}

impl Dev {
    fn authorized(&self, key: &hikari_ssh::ssh_key::PublicKey) -> bool {
        let Ok(text) = std::fs::read_to_string(self.home.join(".ssh").join("authorized_keys"))
        else {
            return false;
        };
        text.lines().any(|line| {
            line.split_whitespace()
                .nth(1)
                .and_then(|b64| russh::keys::parse_public_key_base64(b64).ok())
                .is_some_and(|k| k.key_data() == key.key_data())
        })
    }
}

impl server::Handler for Dev {
    type Error = russh::Error;

    async fn auth_password(&mut self, user: &str, password: &str) -> Result<Auth, Self::Error> {
        let ok = user == "test" && password == "test";
        println!(
            "password auth for {user}: {}",
            if ok { "accepted" } else { "rejected" }
        );
        Ok(if ok { Auth::Accept } else { Auth::reject() })
    }

    async fn auth_publickey(
        &mut self,
        user: &str,
        key: VerifiedPublicKey<'_>,
    ) -> Result<Auth, Self::Error> {
        let ok = self.authorized(key.public_key);
        println!(
            "public key auth for {user}: {}",
            if ok { "accepted" } else { "rejected" }
        );
        Ok(if ok { Auth::Accept } else { Auth::reject() })
    }

    async fn auth_keyboard_interactive<'a>(
        &'a mut self,
        user: &str,
        _submethods: &str,
        response: Option<Response<'a>>,
    ) -> Result<Auth, Self::Error> {
        if user != "mfa" {
            return Ok(Auth::reject());
        }
        Ok(match response {
            None => Auth::Partial {
                name: "Dev server sign-in".into(),
                instructions: "Use password test and code 123456.".into(),
                prompts: vec![
                    ("Password: ".into(), false),
                    ("Verification code: ".into(), true),
                ]
                .into(),
            },
            Some(r) => {
                let a: Vec<String> = r
                    .map(|b| String::from_utf8_lossy(&b).into_owned())
                    .collect();
                if a == ["test", "123456"] {
                    Auth::Accept
                } else {
                    Auth::reject()
                }
            }
        })
    }

    async fn channel_open_session(
        &mut self,
        channel: Channel<Msg>,
        reply: server::ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.channels.lock().insert(channel.id(), channel);
        reply.accept().await;
        Ok(())
    }

    async fn subsystem_request(
        &mut self,
        channel: ChannelId,
        name: &str,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        let ch = self.channels.lock().remove(&channel);
        match (name, ch) {
            ("sftp", Some(ch)) => {
                println!("sftp session started");
                session.channel_success(channel)?;
                russh_sftp::server::run(
                    ch.into_stream(),
                    sftp_fs::FsSftp::new(self.home.join("files")),
                )
                .await;
                Ok(())
            }
            _ => session.channel_failure(channel),
        }
    }

    async fn pty_request(
        &mut self,
        channel: ChannelId,
        term: &str,
        cols: u32,
        rows: u32,
        _pw: u32,
        _ph: u32,
        _modes: &[(russh::Pty, u32)],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        println!("pty {term} {cols}x{rows}");
        self.sizes
            .lock()
            .insert(channel, (cols as u16, rows as u16));
        session.channel_success(channel)
    }

    async fn shell_request(
        &mut self,
        channel: ChannelId,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.channels.lock().remove(&channel);
        let (cols, rows) = self.sizes.lock().get(&channel).copied().unwrap_or((80, 24));
        let handle = session.handle();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<TransportEvent>();
        let sink = Arc::new(move |ev| {
            let _ = tx.send(ev);
        });
        match PtyTransport::spawn(&self.shell, cols, rows, sink) {
            Ok(pty) => {
                self.ptys.lock().insert(channel, Arc::new(pty));
                session.channel_success(channel)?;
            }
            Err(e) => {
                session.data(
                    channel,
                    format!("could not start shell: {e}\r\n").into_bytes(),
                )?;
                return session.close(channel);
            }
        }
        // Forward shell output to the client until the shell exits.
        tokio::spawn(async move {
            while let Some(ev) = rx.recv().await {
                match ev {
                    TransportEvent::Data(d) => {
                        if handle.data(channel, d).await.is_err() {
                            break;
                        }
                    }
                    TransportEvent::Exit(code) => {
                        let _ = handle
                            .exit_status_request(channel, code.unwrap_or(0) as u32)
                            .await;
                        let _ = handle.eof(channel).await;
                        let _ = handle.close(channel).await;
                        break;
                    }
                    TransportEvent::Error(_) => {}
                }
            }
        });
        Ok(())
    }

    async fn data(
        &mut self,
        channel: ChannelId,
        data: &[u8],
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        if let Some(pty) = self.ptys.lock().get(&channel) {
            let _ = pty.write(data);
        }
        Ok(())
    }

    async fn window_change_request(
        &mut self,
        channel: ChannelId,
        cols: u32,
        rows: u32,
        _pw: u32,
        _ph: u32,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        if let Some(pty) = self.ptys.lock().get(&channel) {
            let _ = pty.resize(cols as u16, rows as u16);
        }
        Ok(())
    }

    async fn exec_request(
        &mut self,
        channel: ChannelId,
        data: &[u8],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.channels.lock().remove(&channel);
        let command = String::from_utf8_lossy(data).into_owned();
        println!("exec: {command}");
        session.channel_success(channel)?;
        let handle = session.handle();
        let home = self.home.clone();
        tokio::spawn(async move {
            let output = tokio::task::spawn_blocking(move || posix_shell(&home, &command)).await;
            let (code, out, err) = match output {
                Ok(Ok(o)) => (o.status.code().unwrap_or(1) as u32, o.stdout, o.stderr),
                Ok(Err(e)) => (127, Vec::new(), format!("{e}\n").into_bytes()),
                Err(e) => (127, Vec::new(), format!("{e}\n").into_bytes()),
            };
            let _ = handle.data(channel, out).await;
            let _ = handle.extended_data(channel, 1, err).await;
            let _ = handle.exit_status_request(channel, code).await;
            let _ = handle.eof(channel).await;
            let _ = handle.close(channel).await;
        });
        Ok(())
    }

    async fn channel_close(
        &mut self,
        channel: ChannelId,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        if let Some(pty) = self.ptys.lock().remove(&channel) {
            let _ = pty.close();
        }
        Ok(())
    }
}

/// Runs `command` in a POSIX shell with HOME set to the dev server's home.
fn posix_shell(home: &Path, command: &str) -> std::io::Result<std::process::Output> {
    let sh = if cfg!(windows) {
        [
            r"C:\Program Files\Git\bin\bash.exe",
            r"C:\Program Files (x86)\Git\bin\bash.exe",
        ]
        .into_iter()
        .find(|p| Path::new(p).exists())
        .ok_or_else(|| std::io::Error::other("exec needs Git Bash on Windows"))?
    } else {
        "/bin/sh"
    };
    std::process::Command::new(sh)
        .args(["-c", command])
        .env("HOME", home)
        .current_dir(home)
        .output()
}

/// Loads or creates the server's host key, so clients see the same key
/// across restarts.
fn host_key(home: &Path) -> PrivateKey {
    let path = home.join("host_key");
    if let Ok(k) = PrivateKey::read_openssh_file(&path) {
        return k;
    }
    let key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).expect("generate host key");
    std::fs::create_dir_all(home).expect("create home");
    std::fs::write(
        &path,
        key.to_openssh(LineEnding::LF).expect("encode").as_bytes(),
    )
    .expect("write host key");
    key
}

#[tokio::main]
async fn main() {
    let port: u16 = std::env::args()
        .nth(1)
        .and_then(|p| p.parse().ok())
        .unwrap_or(2222);
    let home = std::env::temp_dir().join("hikariterm-dev-sshd");
    let key = host_key(&home);
    let shell = detect_shells()
        .into_iter()
        .next()
        .expect("no local shell found");
    let files = home.join("files");
    std::fs::create_dir_all(files.join("logs")).expect("create SFTP folder");
    let sample = files.join("README.txt");
    if !sample.exists() {
        let _ = std::fs::write(
            &sample,
            "Files served over SFTP by the HikariTerm dev server.
",
        );
        let _ = std::fs::write(
            files.join("logs").join("app.log"),
            "2026-12-04 12:00:00 started
",
        );
    }

    let config = Arc::new(server::Config {
        keys: vec![key.clone()],
        auth_rejection_time: std::time::Duration::from_millis(300),
        auth_rejection_time_initial: Some(std::time::Duration::from_millis(0)),
        ..Default::default()
    });
    let listener = TcpListener::bind(("127.0.0.1", port)).await.expect("bind");
    println!("HikariTerm dev SSH server on 127.0.0.1:{port}");
    println!("  home:        {}", home.display());
    println!(
        "  host key:    {}",
        key.public_key().fingerprint(Default::default())
    );
    println!("  shell:       {}", shell.name);
    println!("  sftp root:   {}", files.display());
    println!("  users:       test/test (password), mfa (keyboard-interactive: test + 123456)");
    let mut server = Dev {
        home,
        shell,
        ptys: Arc::default(),
        sizes: Arc::default(),
        channels: Arc::default(),
    };
    server
        .run_on_socket(config, &listener)
        .await
        .expect("server failed");
}
