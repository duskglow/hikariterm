//! End-to-end tests against an in-process SSH server (russh's server side),
//! covering host key trust, every auth method, the terminal transport, and
//! jump hosts. No external server or Docker needed.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{mpsc, Arc};
use std::time::Duration;

use async_trait::async_trait;
use hikari_core::{Transport, TransportEvent};
use hikari_ssh::keys::{self, KeyType};
use hikari_ssh::ssh_key::{Algorithm, PrivateKey, PublicKey};
use hikari_ssh::*;
use parking_lot::Mutex;
use russh::server::{self, Auth, Msg, Response, Server as _, Session, VerifiedPublicKey};
use russh::{Channel, ChannelId};
use tokio::net::{TcpListener, TcpStream};

// ------------------------------------------------------------------ server

#[derive(Clone)]
struct TestServer {
    allowed_key: Option<PublicKey>,
    /// Session channels; data on tunnel channels must not be echoed.
    sessions: Arc<Mutex<Vec<ChannelId>>>,
}

impl server::Server for TestServer {
    type Handler = Self;
    fn new_client(&mut self, _: Option<SocketAddr>) -> Self {
        self.clone()
    }
}

impl server::Handler for TestServer {
    type Error = russh::Error;

    // alice: password "secret"
    async fn auth_password(&mut self, user: &str, password: &str) -> Result<Auth, Self::Error> {
        Ok(if user == "alice" && password == "secret" { Auth::Accept } else { Auth::reject() })
    }

    // carol: public key
    async fn auth_publickey(&mut self, user: &str, key: VerifiedPublicKey<'_>) -> Result<Auth, Self::Error> {
        let ok = user == "carol" && self.allowed_key.as_ref().is_some_and(|k| k.key_data() == key.public_key.key_data());
        Ok(if ok { Auth::Accept } else { Auth::reject() })
    }

    // bob: keyboard-interactive, password then a one-time code
    async fn auth_keyboard_interactive<'a>(
        &'a mut self,
        user: &str,
        _submethods: &str,
        response: Option<Response<'a>>,
    ) -> Result<Auth, Self::Error> {
        if user != "bob" {
            return Ok(Auth::reject());
        }
        match response {
            None => Ok(Auth::Partial {
                name: "Two-step".into(),
                instructions: "".into(),
                prompts: vec![("Password: ".into(), false), ("Verification code: ".into(), true)].into(),
            }),
            Some(answers) => {
                let a: Vec<String> = answers.map(|b| String::from_utf8_lossy(&b).into_owned()).collect();
                Ok(if a == ["secret", "123456"] { Auth::Accept } else { Auth::reject() })
            }
        }
    }

    async fn channel_open_session(
        &mut self,
        channel: Channel<Msg>,
        reply: server::ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.sessions.lock().push(channel.id());
        reply.accept().await;
        Ok(())
    }

    async fn pty_request(
        &mut self,
        channel: ChannelId,
        _term: &str,
        _cols: u32,
        _rows: u32,
        _pw: u32,
        _ph: u32,
        _modes: &[(russh::Pty, u32)],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        session.channel_success(channel)
    }

    async fn shell_request(&mut self, channel: ChannelId, session: &mut Session) -> Result<(), Self::Error> {
        session.channel_success(channel)?;
        session.data(channel, b"welcome\r\n".to_vec())
    }

    async fn window_change_request(
        &mut self,
        channel: ChannelId,
        cols: u32,
        rows: u32,
        _pw: u32,
        _ph: u32,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        session.data(channel, format!("size {cols}x{rows}\r\n").into_bytes())
    }

    async fn data(&mut self, channel: ChannelId, data: &[u8], session: &mut Session) -> Result<(), Self::Error> {
        if !self.sessions.lock().contains(&channel) {
            return Ok(());
        }
        if data == b"exit\r" {
            session.exit_status_request(channel, 7)?;
            session.eof(channel)?;
            return session.close(channel);
        }
        session.data(channel, [b"echo:".as_slice(), data].concat())
    }

    // Lets this server act as a jump host to any address.
    async fn channel_open_direct_tcpip(
        &mut self,
        channel: Channel<Msg>,
        host: &str,
        port: u32,
        _oa: &str,
        _op: u32,
        reply: server::ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        let Ok(mut tcp) = TcpStream::connect((host, port as u16)).await else {
            return Ok(());
        };
        reply.accept().await;
        tokio::spawn(async move {
            let mut stream = channel.into_stream();
            let _ = tokio::io::copy_bidirectional(&mut stream, &mut tcp).await;
        });
        Ok(())
    }
}

async fn start_server(allowed_key: Option<PublicKey>) -> u16 {
    let config = Arc::new(server::Config {
        keys: vec![PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap()],
        auth_rejection_time: Duration::from_millis(10),
        auth_rejection_time_initial: Some(Duration::from_millis(0)),
        ..Default::default()
    });
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        let mut s = TestServer {
            allowed_key,
            sessions: Arc::default(),
        };
        let _ = s.run_on_socket(config, &listener).await;
    });
    port
}

// ---------------------------------------------------------------- prompter

#[derive(Default)]
struct Log {
    host_keys: Vec<HostKeyPrompt>,
    secrets: Vec<String>,
    keyboard: Vec<KeyboardPrompt>,
}

struct TestPrompter {
    decision: HostKeyDecision,
    secret: Option<String>,
    keyboard: Option<Vec<String>>,
    log: Mutex<Log>,
}

impl TestPrompter {
    fn new(secret: Option<&str>) -> Arc<Self> {
        Arc::new(Self {
            decision: HostKeyDecision::TrustAndSave,
            secret: secret.map(Into::into),
            keyboard: None,
            log: Mutex::default(),
        })
    }
}

#[async_trait]
impl Prompter for TestPrompter {
    async fn host_key(&self, p: HostKeyPrompt) -> HostKeyDecision {
        self.log.lock().host_keys.push(p);
        self.decision
    }
    async fn secret(&self, p: SecretPrompt) -> Option<SecretAnswer> {
        self.log.lock().secrets.push(p.message);
        self.secret.clone().map(|value| SecretAnswer { value, remember: false })
    }
    async fn keyboard_interactive(&self, p: KeyboardPrompt) -> Option<Vec<String>> {
        self.log.lock().keyboard.push(p);
        self.keyboard.clone()
    }
    fn status(&self, _: &str) {}
}

fn target(port: u16, user: &str) -> SshTarget {
    SshTarget {
        label: format!("{user}@test"),
        host: "127.0.0.1".into(),
        port,
        user: user.into(),
        key_path: None,
        key_id: None,
        use_agent: false,
        secret_id: None,
        keepalive_secs: 0,
        jump: None,
    }
}

fn ctx(known_hosts: PathBuf, prompter: Arc<TestPrompter>) -> ConnectContext {
    ConnectContext {
        known_hosts,
        extra_known_hosts: None,
        prompter,
    }
}

/// Collects terminal output until `needle` appears.
fn wait_for(rx: &mpsc::Receiver<TransportEvent>, out: &mut String, needle: &str) -> Option<Option<i32>> {
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while std::time::Instant::now() < deadline {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(TransportEvent::Data(d)) => out.push_str(&String::from_utf8_lossy(&d)),
            Ok(TransportEvent::Exit(code)) => return Some(code),
            _ => {}
        }
        if out.contains(needle) {
            return None;
        }
    }
    panic!("timed out waiting for {needle:?}; got {out:?}");
}

// ------------------------------------------------------------------- tests

#[tokio::test(flavor = "multi_thread")]
async fn password_auth_host_key_and_terminal() {
    let port = start_server(None).await;
    let dir = tempfile::tempdir().unwrap();
    let kh = dir.path().join("known_hosts");

    // First connection asks about the unknown host key and saves it.
    let p = TestPrompter::new(Some("secret"));
    let conn = connect(&target(port, "alice"), &ctx(kh.clone(), p.clone())).await.unwrap();
    {
        let log = p.log.lock();
        assert_eq!(log.host_keys.len(), 1);
        assert!(matches!(log.host_keys[0].status, HostKeyStatus::Unknown));
        assert!(log.host_keys[0].fingerprint.starts_with("SHA256:"));
        assert_eq!(log.secrets.len(), 1, "asked for the password once");
    }

    // The terminal: greeting, echo, resize, exit code.
    let (tx, rx) = mpsc::channel();
    let sink = Arc::new(move |e| {
        let _ = tx.send(e);
    });
    let req = TerminalRequest { term: "xterm-256color".into(), cols: 80, rows: 24, env: vec![] };
    let term = SshTransport::open(conn, req, sink).await.unwrap();
    let rx2 = tokio::task::spawn_blocking(move || {
        let mut out = String::new();
        wait_for(&rx, &mut out, "welcome");
        (rx, out)
    });
    let (rx, mut out) = rx2.await.unwrap();
    term.write(b"hi").unwrap();
    term.resize(100, 30).unwrap();
    term.write(b"exit\r").unwrap();
    let (out, code) = tokio::task::spawn_blocking(move || {
        let code = wait_for(&rx, &mut out, "\u{0}never");
        (out, code)
    })
    .await
    .unwrap();
    assert!(out.contains("echo:hi"), "{out}");
    assert!(out.contains("size 100x30"), "{out}");
    assert_eq!(code, Some(Some(7)));

    // Second connection: key is known now, so no host key prompt.
    let p2 = TestPrompter::new(Some("secret"));
    connect(&target(port, "alice"), &ctx(kh, p2.clone())).await.unwrap();
    assert!(p2.log.lock().host_keys.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn wrong_password_fails_after_three_tries() {
    let port = start_server(None).await;
    let dir = tempfile::tempdir().unwrap();
    let p = TestPrompter::new(Some("wrong"));
    let err = connect(&target(port, "alice"), &ctx(dir.path().join("kh"), p.clone()))
        .await
        .err()
        .expect("should fail");
    assert!(matches!(err, SshError::AuthFailed(_)), "{err}");
    assert_eq!(p.log.lock().secrets.len(), 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn rejected_host_key_stops_the_connection() {
    let port = start_server(None).await;
    let dir = tempfile::tempdir().unwrap();
    let p = Arc::new(TestPrompter {
        decision: HostKeyDecision::Reject,
        secret: Some("secret".into()),
        keyboard: None,
        log: Mutex::default(),
    });
    let err = connect(&target(port, "alice"), &ctx(dir.path().join("kh"), p.clone()))
        .await
        .err()
        .expect("should fail");
    assert!(matches!(err, SshError::HostKeyRejected(_)), "{err}");
    assert!(p.log.lock().secrets.is_empty(), "never got as far as asking for a password");
}

#[tokio::test(flavor = "multi_thread")]
async fn keyboard_interactive_with_two_prompts() {
    let port = start_server(None).await;
    let dir = tempfile::tempdir().unwrap();
    let p = Arc::new(TestPrompter {
        decision: HostKeyDecision::TrustOnce,
        secret: None,
        keyboard: Some(vec!["secret".into(), "123456".into()]),
        log: Mutex::default(),
    });
    connect(&target(port, "bob"), &ctx(dir.path().join("kh"), p.clone())).await.unwrap();
    let log = p.log.lock();
    assert_eq!(log.keyboard.len(), 1);
    assert_eq!(log.keyboard[0].prompts.len(), 2);
    assert!(!log.keyboard[0].prompts[0].echo);
    assert!(log.keyboard[0].prompts[1].echo);
    // TrustOnce: nothing written.
    assert!(!dir.path().join("kh").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn encrypted_key_file_asks_for_passphrase() {
    let key = keys::generate(KeyType::Ed25519, "carol@test", Some("pass phrase")).unwrap();
    let port = start_server(Some(key.public_key().clone())).await;
    let dir = tempfile::tempdir().unwrap();
    let key_path = dir.path().join("id");
    keys::write_key(&key_path, &key).unwrap();

    let mut t = target(port, "carol");
    t.key_path = Some(key_path);
    let p = TestPrompter::new(Some("pass phrase"));
    connect(&t, &ctx(dir.path().join("kh"), p.clone())).await.unwrap();
    let log = p.log.lock();
    assert_eq!(log.secrets.len(), 1);
    assert!(log.secrets[0].starts_with("Passphrase"), "{:?}", log.secrets);
}

#[tokio::test(flavor = "multi_thread")]
async fn jump_host_tunnels_to_target() {
    let jump_port = start_server(None).await;
    let target_port = start_server(None).await;
    let dir = tempfile::tempdir().unwrap();

    let mut t = target(target_port, "alice");
    t.jump = Some(Box::new(target(jump_port, "alice")));
    let p = TestPrompter::new(Some("secret"));
    let conn = connect(&t, &ctx(dir.path().join("kh"), p.clone())).await.unwrap();
    // Two servers, two host keys and two passwords.
    assert_eq!(p.log.lock().host_keys.len(), 2);
    assert_eq!(p.log.lock().secrets.len(), 2);

    // A terminal through the tunnel reaches the target's shell.
    let (tx, rx) = mpsc::channel();
    let sink = Arc::new(move |e| {
        let _ = tx.send(e);
    });
    let req = TerminalRequest { term: "xterm".into(), cols: 80, rows: 24, env: vec![] };
    let term = SshTransport::open(conn, req, sink).await.unwrap();
    tokio::task::spawn_blocking(move || {
        let mut out = String::new();
        wait_for(&rx, &mut out, "welcome");
    })
    .await
    .unwrap();
    term.close().unwrap();
}
