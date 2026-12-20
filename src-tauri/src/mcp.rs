//! The app side of the MCP server: permissions, approval prompts, the audit
//! log, reading terminal text, and starting/stopping the transports.
//!
//! Rules:
//! - A new connection must be approved before it can even list sessions.
//! - Reading a session needs the user's approval, once or for a while.
//! - Typing into a session needs write access turned on in settings *and*
//!   approval of the exact text (once, or for a short while).
//! - Every request and decision is written to the audit log. Nothing an MCP
//!   client can call changes these settings or the log.

use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use hikari_config::McpSettings;
use hikari_core::SessionId;
use hikari_mcp::{Backend, Client, HttpOptions, SessionSummary, ToolError};
use hikari_ssh::secrets;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

use crate::AppState;

type CmdResult<T> = Result<T, String>;

const APPROVAL_TIMEOUT: Duration = Duration::from_secs(120);
const READ_TIMEOUT: Duration = Duration::from_secs(5);
const TOKEN_ID: &str = "mcp-http-token";
const AUDIT_FILE: &str = "mcp-audit.jsonl";
const MAX_AUDIT_FILE_BYTES: u64 = 5 * 1024 * 1024;
const AUDIT_TAIL_READ_BYTES: u64 = 512 * 1024;
const MAX_AUDIT_DETAIL_CHARS: usize = 256;
const MAX_INPUT_CHARS: usize = 2000;
const MAX_INPUT_BYTES: usize = 8192;
const MAX_CONCURRENT_READS: usize = 4;

pub struct McpState {
    connections: Mutex<HashMap<u64, Client>>,
    /// Connections the user let in.
    approved: Mutex<HashSet<u64>>,
    /// (connection, session) -> reading allowed until.
    read_until: Mutex<HashMap<(u64, SessionId), Instant>>,
    /// (connection, session) -> typing allowed until.
    write_until: Mutex<HashMap<(u64, SessionId), Instant>>,
    /// Per-connection serialization lock so concurrent calls don't cause prompt storms.
    conn_locks: Mutex<HashMap<u64, Arc<tokio::sync::Mutex<()>>>>,
    /// Per-connection cancel token cancelled on disconnect or revocation.
    conn_cancels: Mutex<HashMap<u64, CancellationToken>>,
    /// Global revocation epoch incremented on revoke / disable / allow_write off.
    epoch: AtomicU64,
    /// Per-session revocation epoch incremented when one session is revoked.
    session_epochs: Mutex<HashMap<SessionId, u64>>,
    /// The last text each connection typed into each session (single line,
    /// trimmed), so wait_for_output can ignore the command's own echo.
    last_typed: Mutex<HashMap<(u64, SessionId), String>>,
    /// Caps concurrent search/wait_for_output operations to protect UI responsiveness.
    read_sem: Arc<Semaphore>,
    audit_lock: Mutex<()>,
    token_lock: Mutex<()>,
    apply_gen: AtomicU64,
    servers: Mutex<Servers>,
}

impl Default for McpState {
    fn default() -> Self {
        Self {
            connections: Mutex::default(),
            approved: Mutex::default(),
            read_until: Mutex::default(),
            write_until: Mutex::default(),
            conn_locks: Mutex::default(),
            conn_cancels: Mutex::default(),
            epoch: AtomicU64::new(0),
            session_epochs: Mutex::default(),
            last_typed: Mutex::default(),
            read_sem: Arc::new(Semaphore::new(MAX_CONCURRENT_READS)),
            audit_lock: Mutex::new(()),
            token_lock: Mutex::new(()),
            apply_gen: AtomicU64::new(0),
            servers: Mutex::default(),
        }
    }
}

impl McpState {
    fn conn_lock(&self, connection: u64) -> Arc<tokio::sync::Mutex<()>> {
        self.conn_locks
            .lock()
            .entry(connection)
            .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
            .clone()
    }

    fn conn_cancel(&self, connection: u64) -> CancellationToken {
        self.conn_cancels
            .lock()
            .entry(connection)
            .or_default()
            .clone()
    }

    fn session_epoch(&self, session: SessionId) -> u64 {
        self.session_epochs
            .lock()
            .get(&session)
            .copied()
            .unwrap_or(0)
    }

    fn bump_global_epoch(&self) {
        self.epoch.fetch_add(1, Ordering::SeqCst);
    }

    fn bump_session_epoch(&self, session: SessionId) {
        let mut map = self.session_epochs.lock();
        let e = map.entry(session).or_default();
        *e = e.wrapping_add(1);
    }
}

#[derive(Default)]
struct Servers {
    cancel: Option<CancellationToken>,
    local_error: Option<String>,
    http: Option<(u16, Option<String>)>,
}

// ------------------------------------------------------------- UI payloads

/// Asked in a dialog; see McpHost in the UI.
#[derive(Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum Approval {
    Connect {
        client: String,
        transport: &'static str,
    },
    Read {
        client: String,
        session: String,
        minutes: u32,
    },
    Write {
        client: String,
        session: String,
        text: String,
        enter: bool,
        minutes: u32,
    },
}

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
enum Decision {
    Once,
    ForAWhile,
    Deny,
}

/// Grants and connections, for badges on panes and the settings page.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpSnapshot {
    connections: Vec<Client>,
    /// Session ids with an active read grant, and seconds left.
    reading: Vec<(SessionId, u64)>,
    writing: Vec<(SessionId, u64)>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Activity {
    session_id: SessionId,
    kind: &'static str,
    client: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditEntry {
    /// Unix milliseconds.
    pub time: u64,
    pub client: String,
    pub connection: u64,
    pub action: String,
    pub session: Option<String>,
    /// What happened: allowed, denied, error, ...
    pub outcome: String,
    pub detail: Option<String>,
}

// ------------------------------------------------------------------ validation

fn is_bidi_or_invisible(c: char) -> bool {
    matches!(
        c,
        '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2066}'..='\u{2069}'
            | '\u{FEFF}'
    )
}

/// Validates `send_input` text so the user always approves 100% of the exact
/// characters written, `press_enter: false` can never execute commands via
/// embedded newlines, and invisible control/escape/BiDi sequences are blocked.
fn validate_send_input(text: &str, enter: bool) -> Result<(), ToolError> {
    if text.chars().count() > MAX_INPUT_CHARS || text.len() > MAX_INPUT_BYTES {
        return Err(ToolError::Invalid(format!(
            "text is too long for send_input (max {MAX_INPUT_CHARS} characters / {MAX_INPUT_BYTES} bytes)"
        )));
    }
    if !enter && text.contains(['\r', '\n']) {
        return Err(ToolError::Invalid(
            "text cannot contain newlines when press_enter is false".into(),
        ));
    }
    for c in text.chars() {
        if c == '\r' {
            return Err(ToolError::Invalid(
                "text cannot contain carriage returns (\\r); use press_enter: true to submit"
                    .into(),
            ));
        }
        if c == '\n' {
            if !enter {
                return Err(ToolError::Invalid(
                    "text cannot contain newlines when press_enter is false".into(),
                ));
            }
            continue;
        }
        if c == '\t' {
            continue;
        }
        if c.is_control() || is_bidi_or_invisible(c) {
            return Err(ToolError::Invalid(
                "text contains disallowed control, escape, or bidirectional formatting characters"
                    .into(),
            ));
        }
    }
    Ok(())
}

// ------------------------------------------------------------------ backend

pub struct AppBackend {
    app: AppHandle,
}

impl AppBackend {
    fn state(&self) -> tauri::State<'_, AppState> {
        self.app.state::<AppState>()
    }

    fn settings(&self) -> McpSettings {
        self.state().config.lock().mcp.clone()
    }

    fn emit_snapshot(&self) {
        let _ = self.app.emit("mcp-state", snapshot(&self.state()));
    }

    fn is_connection_live(&self, connection: u64) -> bool {
        self.state()
            .mcp
            .connections
            .lock()
            .contains_key(&connection)
    }

    fn audit(
        &self,
        client: &Client,
        action: &str,
        session: Option<String>,
        outcome: &str,
        detail: Option<String>,
    ) {
        let detail = detail.map(|d| {
            let mut s: String = d.chars().take(MAX_AUDIT_DETAIL_CHARS).collect();
            if d.chars().count() > MAX_AUDIT_DETAIL_CHARS {
                s.push('…');
            }
            s
        });
        let entry = AuditEntry {
            time: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0),
            client: client.name.clone(),
            connection: client.connection,
            action: action.into(),
            session,
            outcome: outcome.into(),
            detail,
        };
        let state = self.state();
        let path = state.data_dir.join(AUDIT_FILE);
        {
            let _guard = state.mcp.audit_lock.lock();
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Ok(meta) = std::fs::metadata(&path) {
                if meta.len() >= MAX_AUDIT_FILE_BYTES {
                    let rotated = state.data_dir.join(format!("{AUDIT_FILE}.1"));
                    let _ = std::fs::rename(&path, &rotated);
                }
            }
            let mut opts = std::fs::OpenOptions::new();
            opts.create(true).append(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(0o600);
            }
            if let Ok(mut f) = opts.open(&path) {
                if let Ok(line) = serde_json::to_string(&entry) {
                    let _ = writeln!(f, "{line}");
                }
            }
        }
        let _ = self.app.emit("mcp-audit", entry);
    }

    async fn ask(&self, connection: u64, approval: Approval) -> Decision {
        let state = self.state();
        let cancel = state.mcp.conn_cancel(connection);
        let answer = tokio::select! {
            ans = state.prompts.ask_ui(&self.app, "mcp-prompt", approval, APPROVAL_TIMEOUT) => ans,
            _ = cancel.cancelled() => None,
        };
        answer
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or(Decision::Deny)
    }

    fn session_title(&self, id: SessionId) -> Result<String, ToolError> {
        self.state()
            .sessions
            .get(id)
            .map(|s| format!("{} (session {id})", s.title.read()))
            .map_err(|_| {
                ToolError::Invalid(format!("there is no session {id}; call list_sessions"))
            })
    }

    /// The user must have let this connection in. Serialized per connection so
    /// concurrent tool calls cannot trigger a storm of duplicate prompts.
    async fn ensure_connected(&self, client: &Client) -> Result<(), ToolError> {
        if !self.settings().enabled {
            return Err(ToolError::NotAllowed("MCP server is turned off".into()));
        }
        let lock = self.state().mcp.conn_lock(client.connection);
        let _guard = lock.lock().await;

        if self
            .state()
            .mcp
            .approved
            .lock()
            .contains(&client.connection)
        {
            return Ok(());
        }
        let epoch_before = self.state().mcp.epoch.load(Ordering::SeqCst);
        let decision = self
            .ask(
                client.connection,
                Approval::Connect {
                    client: client.name.clone(),
                    transport: client.transport,
                },
            )
            .await;
        if decision == Decision::Deny {
            self.audit(client, "connect", None, "denied", None);
            return Err(ToolError::Denied(
                "the user did not allow this connection".into(),
            ));
        }
        if !self.settings().enabled
            || !self.is_connection_live(client.connection)
            || self.state().mcp.epoch.load(Ordering::SeqCst) != epoch_before
        {
            return Err(ToolError::Denied("connection was revoked or closed".into()));
        }
        self.state().mcp.approved.lock().insert(client.connection);
        self.audit(client, "connect", None, "allowed", None);
        self.emit_snapshot();
        Ok(())
    }

    /// Ensures read permission for `session`. Returns `(title, used_timed_grant)`.
    async fn ensure_read(
        &self,
        client: &Client,
        session: SessionId,
        action: &str,
    ) -> Result<(String, bool), ToolError> {
        self.ensure_connected(client).await?;
        let lock = self.state().mcp.conn_lock(client.connection);
        let _guard = lock.lock().await;

        if !self.settings().enabled
            || !self
                .state()
                .mcp
                .approved
                .lock()
                .contains(&client.connection)
        {
            return Err(ToolError::Denied("access was revoked".into()));
        }
        let title = self.session_title(session)?;
        let key = (client.connection, session);
        let mut timed_grant = self
            .state()
            .mcp
            .read_until
            .lock()
            .get(&key)
            .is_some_and(|t| *t > Instant::now());
        if !timed_grant {
            let epoch_before = self.state().mcp.epoch.load(Ordering::SeqCst);
            let sess_epoch_before = self.state().mcp.session_epoch(session);
            let minutes = self.settings().read_minutes.max(1);
            match self
                .ask(
                    client.connection,
                    Approval::Read {
                        client: client.name.clone(),
                        session: title.clone(),
                        minutes,
                    },
                )
                .await
            {
                Decision::Deny => {
                    self.audit(client, action, Some(title.clone()), "denied", None);
                    return Err(ToolError::Denied(format!("reading {title}")));
                }
                Decision::ForAWhile => {
                    if !self.settings().enabled
                        || !self.is_connection_live(client.connection)
                        || !self
                            .state()
                            .mcp
                            .approved
                            .lock()
                            .contains(&client.connection)
                        || self.state().mcp.epoch.load(Ordering::SeqCst) != epoch_before
                        || self.state().mcp.session_epoch(session) != sess_epoch_before
                    {
                        return Err(ToolError::Denied("access was revoked".into()));
                    }
                    let until = Instant::now() + Duration::from_secs(u64::from(minutes) * 60);
                    self.state().mcp.read_until.lock().insert(key, until);
                    timed_grant = true;
                    self.emit_snapshot();
                }
                Decision::Once => {
                    if !self.settings().enabled
                        || !self.is_connection_live(client.connection)
                        || !self
                            .state()
                            .mcp
                            .approved
                            .lock()
                            .contains(&client.connection)
                        || self.state().mcp.epoch.load(Ordering::SeqCst) != epoch_before
                        || self.state().mcp.session_epoch(session) != sess_epoch_before
                    {
                        return Err(ToolError::Denied("access was revoked".into()));
                    }
                }
            }
        }
        let _ = self.app.emit(
            "mcp-activity",
            Activity {
                session_id: session,
                kind: "read",
                client: client.name.clone(),
            },
        );
        Ok((title, timed_grant))
    }

    /// Text of the session as shown on screen. Asks the terminal view, which
    /// has the exact screen; falls back to the backend's plain scrollback.
    async fn session_lines(&self, session: SessionId, lines: usize) -> Vec<String> {
        #[derive(Clone, Serialize)]
        #[serde(rename_all = "camelCase")]
        struct ReadRequest {
            session_id: SessionId,
            lines: usize,
        }
        let state = self.state();
        let from_ui = state
            .prompts
            .ask_ui(
                &self.app,
                "mcp-read",
                ReadRequest {
                    session_id: session,
                    lines,
                },
                READ_TIMEOUT,
            )
            .await
            .and_then(|v| serde_json::from_value::<Vec<String>>(v).ok());
        match from_ui {
            Some(l) => l,
            None => state
                .sessions
                .get(session)
                .map(|s| s.scrollback.lock().tail(lines))
                .unwrap_or_default(),
        }
    }

    /// Fetches lines and runs secret redaction on the full buffer *before*
    /// slicing to `want_lines`, so multi-line secrets (such as PEM private keys)
    /// are masked before slicing or searching, eliminating redaction oracles.
    async fn redacted_session_lines(
        &self,
        session: SessionId,
        want_lines: usize,
        context_extra: usize,
        prefer_backend_scrollback: bool,
    ) -> (Vec<String>, usize) {
        let fetch = want_lines.saturating_add(context_extra);
        let raw = if prefer_backend_scrollback {
            let sb = self
                .state()
                .sessions
                .get(session)
                .map(|s| s.scrollback.lock().tail(fetch))
                .unwrap_or_default();
            if sb.is_empty() {
                self.session_lines(session, fetch.min(2000)).await
            } else {
                sb
            }
        } else {
            self.session_lines(session, fetch).await
        };
        let (lines, masked_count) = if self.settings().redact {
            let joined = raw.join("\n");
            let (masked, n) = hikari_llm::redact::redact(&joined);
            let split: Vec<String> = if raw.is_empty() {
                Vec::new()
            } else {
                masked.split('\n').map(str::to_string).collect()
            };
            (split, n)
        } else {
            (raw, 0)
        };
        let start = lines.len().saturating_sub(want_lines);
        (lines[start..].to_vec(), masked_count)
    }

    fn format_redacted(lines: &[String], masked: usize) -> String {
        let text = lines.join("\n");
        if masked > 0 {
            format!(
                "{text}\n[HikariTerm masked {masked} likely secret{} in this output]",
                if masked == 1 { "" } else { "s" }
            )
        } else {
            text
        }
    }
}

#[async_trait]
impl Backend for AppBackend {
    fn connected(&self, client: &Client) {
        let state = self.state();
        state
            .mcp
            .connections
            .lock()
            .insert(client.connection, client.clone());
        state
            .mcp
            .conn_cancels
            .lock()
            .insert(client.connection, CancellationToken::new());
        self.audit(
            client,
            "handshake",
            None,
            "connected",
            Some(format!("{} {}", client.name, client.version)),
        );
        self.emit_snapshot();
    }

    fn disconnected(&self, connection: u64) {
        let state = self.state();
        let client = state.mcp.connections.lock().remove(&connection);
        state.mcp.approved.lock().remove(&connection);
        if let Some(c) = state.mcp.conn_cancels.lock().remove(&connection) {
            c.cancel();
        }
        state.mcp.conn_locks.lock().remove(&connection);
        state
            .mcp
            .read_until
            .lock()
            .retain(|(c, _), _| *c != connection);
        state
            .mcp
            .write_until
            .lock()
            .retain(|(c, _), _| *c != connection);
        state
            .mcp
            .last_typed
            .lock()
            .retain(|(c, _), _| *c != connection);
        if let Some(client) = client {
            self.audit(&client, "disconnect", None, "closed", None);
        }
        self.emit_snapshot();
    }

    async fn list_sessions(&self, client: &Client) -> Result<Vec<SessionSummary>, ToolError> {
        self.ensure_connected(client).await?;
        self.audit(client, "list_sessions", None, "allowed", None);
        Ok(self
            .state()
            .sessions
            .list()
            .into_iter()
            .map(|s| SessionSummary {
                id: s.id,
                title: s.title,
                kind: s.kind.into(),
                alive: s.alive,
            })
            .collect())
    }

    async fn read_session(
        &self,
        client: &Client,
        session: u64,
        lines: usize,
    ) -> Result<String, ToolError> {
        let (title, _) = self.ensure_read(client, session, "read_session").await?;
        let (redacted, masked) = self
            .redacted_session_lines(session, lines, 200, false)
            .await;
        let text = Self::format_redacted(&redacted, masked);
        self.audit(
            client,
            "read_session",
            Some(title),
            "allowed",
            Some(format!("{lines} lines")),
        );
        Ok(text)
    }

    async fn search_session(
        &self,
        client: &Client,
        session: u64,
        pattern: &str,
        max: usize,
    ) -> Result<String, ToolError> {
        if pattern.is_empty() {
            return Err(ToolError::Invalid("pattern must not be empty".into()));
        }
        let (title, _) = self.ensure_read(client, session, "search_session").await?;
        let _permit = self
            .state()
            .mcp
            .read_sem
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| ToolError::Failed("server shutting down".into()))?;
        let needle = pattern.to_lowercase();
        // Redact BEFORE searching so search_session cannot act as a secret oracle.
        let (lines, masked) = self.redacted_session_lines(session, 10_000, 0, true).await;
        let total = lines.len();
        let hits: Vec<String> = lines
            .into_iter()
            .enumerate()
            .filter(|(_, l)| l.to_lowercase().contains(&needle))
            .map(|(i, l)| format!("{:>6}: {l}", i + 1))
            .take(max)
            .collect();
        self.audit(
            client,
            "search_session",
            Some(title),
            "allowed",
            Some(format!("{pattern:?}: {} hits", hits.len())),
        );
        if hits.is_empty() {
            return Ok(format!(
                "No lines contain {pattern:?} (searched the last {total} lines)."
            ));
        }
        Ok(Self::format_redacted(&hits, masked))
    }

    async fn wait_for_output(
        &self,
        client: &Client,
        session: u64,
        pattern: &str,
        lines: usize,
        timeout_secs: u64,
    ) -> Result<String, ToolError> {
        if pattern.is_empty() {
            return Err(ToolError::Invalid("pattern must not be empty".into()));
        }
        let (title, timed_grant) = self.ensure_read(client, session, "wait_for_output").await?;
        let _permit = self
            .state()
            .mcp
            .read_sem
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| ToolError::Failed("server shutting down".into()))?;
        let epoch_start = self.state().mcp.epoch.load(Ordering::SeqCst);
        let sess_epoch_start = self.state().mcp.session_epoch(session);
        let conn_cancel = self.state().mcp.conn_cancel(client.connection);
        let needle = pattern.to_lowercase();
        let deadline = Instant::now() + Duration::from_secs(timeout_secs);

        loop {
            // Re-verify authorization, revocation, and expiry on every poll tick.
            if !self.settings().enabled
                || conn_cancel.is_cancelled()
                || !self.is_connection_live(client.connection)
                || !self
                    .state()
                    .mcp
                    .approved
                    .lock()
                    .contains(&client.connection)
                || self.state().mcp.epoch.load(Ordering::SeqCst) != epoch_start
                || self.state().mcp.session_epoch(session) != sess_epoch_start
            {
                self.audit(client, "wait_for_output", Some(title), "revoked", None);
                return Err(ToolError::Denied("read access was revoked".into()));
            }
            if timed_grant {
                let still_valid = self
                    .state()
                    .mcp
                    .read_until
                    .lock()
                    .get(&(client.connection, session))
                    .is_some_and(|t| *t > Instant::now());
                if !still_valid {
                    self.audit(client, "wait_for_output", Some(title), "expired", None);
                    return Err(ToolError::Denied("timed read grant expired".into()));
                }
            }

            // Redact BEFORE matching so wait_for_output cannot oracle-probe secrets.
            let (recent, masked) = self
                .redacted_session_lines(session, lines, 100, false)
                .await;
            let typed = self
                .state()
                .mcp
                .last_typed
                .lock()
                .get(&(client.connection, session))
                .cloned();
            // Only suppress command echo when the typed string is reasonably
            // specific (at least 4 chars) so short commands like "y" or "ls"
            // don't hide unrelated output lines.
            let echo = |l: &str| {
                typed
                    .as_deref()
                    .is_some_and(|t| t.len() >= 4 && l.trim_end().ends_with(t))
            };
            if recent
                .iter()
                .any(|l| !echo(l) && l.to_lowercase().contains(&needle))
            {
                self.audit(
                    client,
                    "wait_for_output",
                    Some(title),
                    "allowed",
                    Some(format!("{pattern:?} found")),
                );
                return Ok(Self::format_redacted(&recent, masked));
            }
            if Instant::now() >= deadline {
                self.audit(
                    client,
                    "wait_for_output",
                    Some(title),
                    "allowed",
                    Some(format!("{pattern:?} timed out")),
                );
                return Ok(format!(
                    "{pattern:?} did not appear within {timeout_secs}s. Latest output:\n{}",
                    Self::format_redacted(&recent, masked)
                ));
            }
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_millis(500)) => {}
                _ = conn_cancel.cancelled() => {
                    return Err(ToolError::Denied("read access was revoked".into()));
                }
            }
        }
    }

    async fn send_input(
        &self,
        client: &Client,
        session: u64,
        text: &str,
        enter: bool,
    ) -> Result<String, ToolError> {
        // Require connection approval BEFORE checking allow_write so unapproved
        // clients cannot probe write-access settings or spam the audit log.
        self.ensure_connected(client).await?;
        let settings = self.settings();
        if !settings.allow_write {
            self.audit(
                client,
                "send_input",
                None,
                "blocked",
                Some("write access is off".into()),
            );
            return Err(ToolError::NotAllowed(
                "Typing into sessions is turned off. The user can allow it in HikariTerm › Settings › Claude & MCP; \
                 until then, suggest the command for the user to run."
                    .into(),
            ));
        }
        validate_send_input(text, enter)?;

        let lock = self.state().mcp.conn_lock(client.connection);
        let _guard = lock.lock().await;

        let title = self.session_title(session)?;
        let key = (client.connection, session);
        let granted = self
            .state()
            .mcp
            .write_until
            .lock()
            .get(&key)
            .is_some_and(|t| *t > Instant::now());
        let epoch_before = self.state().mcp.epoch.load(Ordering::SeqCst);
        let sess_epoch_before = self.state().mcp.session_epoch(session);
        let audit_text = if settings.redact {
            hikari_llm::redact::redact(text).0
        } else {
            text.to_string()
        };

        if !granted {
            let minutes = settings.write_minutes.max(1);
            match self
                .ask(
                    client.connection,
                    Approval::Write {
                        client: client.name.clone(),
                        session: title.clone(),
                        text: text.to_string(),
                        enter,
                        minutes,
                    },
                )
                .await
            {
                Decision::Deny => {
                    self.audit(
                        client,
                        "send_input",
                        Some(title.clone()),
                        "denied",
                        Some(audit_text),
                    );
                    return Err(ToolError::Denied(format!("typing into {title}")));
                }
                Decision::ForAWhile => {
                    let latest = self.settings();
                    if !latest.enabled
                        || !latest.allow_write
                        || !self.is_connection_live(client.connection)
                        || !self
                            .state()
                            .mcp
                            .approved
                            .lock()
                            .contains(&client.connection)
                        || self.state().mcp.epoch.load(Ordering::SeqCst) != epoch_before
                        || self.state().mcp.session_epoch(session) != sess_epoch_before
                    {
                        return Err(ToolError::Denied(
                            "write access was revoked or disabled".into(),
                        ));
                    }
                    let until = Instant::now() + Duration::from_secs(u64::from(minutes) * 60);
                    self.state().mcp.write_until.lock().insert(key, until);
                    self.emit_snapshot();
                }
                Decision::Once => {}
            }
        }
        // Re-verify after awaiting user approval so toggling allow_write off or
        // revoking access while the dialog was open always blocks execution.
        let latest = self.settings();
        if !latest.enabled
            || !latest.allow_write
            || !self.is_connection_live(client.connection)
            || !self
                .state()
                .mcp
                .approved
                .lock()
                .contains(&client.connection)
            || self.state().mcp.epoch.load(Ordering::SeqCst) != epoch_before
            || self.state().mcp.session_epoch(session) != sess_epoch_before
        {
            return Err(ToolError::Denied(
                "write access was revoked or disabled".into(),
            ));
        }

        let s = self
            .state()
            .sessions
            .get(session)
            .map_err(|e| ToolError::Failed(e.to_string()))?;
        let mut bytes = text.as_bytes().to_vec();
        if enter {
            bytes.push(b'\r');
        }
        s.transport
            .write(&bytes)
            .map_err(|e| ToolError::Failed(e.to_string()))?;
        let tail = text.lines().last().unwrap_or("").trim();
        let tail: String = tail
            .chars()
            .rev()
            .take(60)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        self.state().mcp.last_typed.lock().insert(key, tail);
        let _ = self.app.emit(
            "mcp-activity",
            Activity {
                session_id: session,
                kind: "write",
                client: client.name.clone(),
            },
        );
        self.audit(
            client,
            "send_input",
            Some(title.clone()),
            "allowed",
            Some(format!("{audit_text}{}", if enter { " ⏎" } else { "" })),
        );
        Ok(format!(
            "Typed {} characters into {title}{}. Use read_session or wait_for_output to see the result.",
            text.chars().count(),
            if enter { " and pressed Enter" } else { "" }
        ))
    }
}

fn snapshot(state: &AppState) -> McpSnapshot {
    let now = Instant::now();
    let left = |m: &HashMap<(u64, SessionId), Instant>| -> Vec<(SessionId, u64)> {
        let mut by_session: HashMap<SessionId, u64> = HashMap::new();
        for ((_, s), until) in m.iter().filter(|(_, t)| **t > now) {
            let secs = until.duration_since(now).as_secs();
            let e = by_session.entry(*s).or_default();
            *e = (*e).max(secs);
        }
        by_session.into_iter().collect()
    };
    let approved = state.mcp.approved.lock();
    let connections = state
        .mcp
        .connections
        .lock()
        .values()
        .filter(|c| approved.contains(&c.connection))
        .cloned()
        .collect();
    drop(approved);
    McpSnapshot {
        connections,
        reading: left(&state.mcp.read_until.lock()),
        writing: left(&state.mcp.write_until.lock()),
    }
}

// ------------------------------------------------------------- lifecycle

fn http_token(state: &AppState) -> CmdResult<String> {
    let _guard = state.mcp.token_lock.lock();
    if let Some(t) = secrets::get(TOKEN_ID) {
        if t.len() >= 32 {
            return Ok(t);
        }
    }
    let token = new_token();
    secrets::set(TOKEN_ID, &token)?;
    Ok(token)
}

fn new_token() -> String {
    use std::fmt::Write;
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("system random number generator");
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// Starts (or restarts) the transports to match the current settings.
pub fn apply(app: &AppHandle) {
    let state = app.state::<AppState>();
    let settings = state.config.lock().mcp.clone();
    let gen = state.mcp.apply_gen.fetch_add(1, Ordering::SeqCst) + 1;
    let cancel = CancellationToken::new();
    {
        let mut servers = state.mcp.servers.lock();
        if let Some(old) = servers.cancel.replace(cancel.clone()) {
            old.cancel();
        }
        servers.local_error = None;
        servers.http = None;
    }
    let backend = Arc::new(AppBackend { app: app.clone() });

    if settings.enabled {
        let (app2, backend2, cancel2) = (app.clone(), backend.clone(), cancel.clone());
        tauri::async_runtime::spawn(async move {
            // A previous listener and its connections may take a moment to
            // release the pipe name; retry briefly before reporting an error.
            let mut last = None;
            for _ in 0..15 {
                tokio::time::sleep(Duration::from_millis(200)).await;
                if cancel2.is_cancelled() {
                    return;
                }
                match hikari_mcp::serve_local(backend2.clone(), cancel2.clone()).await {
                    Ok(()) => return,
                    Err(e) => last = Some(e.to_string()),
                }
            }
            let st = app2.state::<AppState>();
            if st.mcp.apply_gen.load(Ordering::SeqCst) == gen {
                st.mcp.servers.lock().local_error = last;
            }
        });
    }
    if settings.enabled && settings.http_enabled {
        let app2 = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(150)).await;
            if cancel.is_cancelled() {
                return;
            }
            let state = app2.state::<AppState>();
            let result = match http_token(&state) {
                Ok(token) => hikari_mcp::serve_http(
                    backend,
                    HttpOptions {
                        port: settings.http_port,
                        token,
                    },
                    cancel.clone(),
                )
                .await
                .map_err(|e| e.to_string()),
                Err(e) => Err(e),
            };
            if state.mcp.apply_gen.load(Ordering::SeqCst) == gen && !cancel.is_cancelled() {
                state.mcp.servers.lock().http = Some(match result {
                    Ok(addr) => (addr.port(), None),
                    Err(e) => (settings.http_port, Some(e)),
                });
            }
        });
    }
}

/// Called after settings are saved: restarts transports when their settings
/// changed, and drops typing grants when write access was turned off.
pub fn settings_changed(app: &AppHandle, old: &McpSettings, new: &McpSettings) {
    let state = app.state::<AppState>();
    if old.allow_write && !new.allow_write {
        state.mcp.bump_global_epoch();
        state.mcp.write_until.lock().clear();
        let _ = app.emit("mcp-state", snapshot(&state));
    }
    if (old.enabled, old.http_enabled, old.http_port)
        != (new.enabled, new.http_enabled, new.http_port)
    {
        if !new.enabled {
            // Turning the server off also ends what was allowed.
            state.mcp.bump_global_epoch();
            state.mcp.approved.lock().clear();
            state.mcp.read_until.lock().clear();
            state.mcp.write_until.lock().clear();
            for c in state.mcp.conn_cancels.lock().values() {
                c.cancel();
            }
            let _ = app.emit("mcp-state", snapshot(&state));
        }
        apply(app);
    }
}

pub fn shutdown(state: &AppState) {
    state.mcp.bump_global_epoch();
    for c in state.mcp.conn_cancels.lock().values() {
        c.cancel();
    }
    if let Some(c) = state.mcp.servers.lock().cancel.take() {
        c.cancel();
    }
}

// --------------------------------------------------------------- commands

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpStatus {
    enabled: bool,
    endpoint: String,
    local_error: Option<String>,
    http_enabled: bool,
    http_url: Option<String>,
    http_error: Option<String>,
    /// The stdio bridge MCP clients launch, if found next to the app.
    bridge_path: String,
    bridge_found: bool,
    snapshot: McpSnapshot,
    audit_file: String,
}

#[tauri::command]
pub fn mcp_status(state: State<'_, AppState>) -> McpStatus {
    let settings = state.config.lock().mcp.clone();
    let servers = state.mcp.servers.lock();
    let exe = if cfg!(windows) {
        "hikariterm-mcp.exe"
    } else {
        "hikariterm-mcp"
    };
    let bridge = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join(exe)))
        .unwrap_or_default();
    let (http_url, http_error) = match &servers.http {
        Some((port, None)) => (Some(format!("http://127.0.0.1:{port}/mcp")), None),
        Some((_, Some(e))) => (None, Some(e.clone())),
        None => (None, None),
    };
    McpStatus {
        enabled: settings.enabled,
        endpoint: hikari_mcp::endpoint_name(),
        local_error: servers.local_error.clone(),
        http_enabled: settings.http_enabled,
        http_url,
        http_error,
        bridge_found: bridge.is_file(),
        bridge_path: bridge.display().to_string(),
        snapshot: snapshot(&state),
        audit_file: state.data_dir.join(AUDIT_FILE).display().to_string(),
    }
}

/// Restarts the MCP transports after settings change.
#[tauri::command]
pub fn mcp_apply(app: AppHandle) {
    apply(&app);
}

#[tauri::command]
pub fn mcp_http_token(state: State<'_, AppState>) -> CmdResult<String> {
    http_token(&state)
}

/// Replaces the HTTP token; clients using the old one stop working immediately
/// and existing HTTP grants are revoked.
#[tauri::command]
pub fn mcp_regenerate_token(app: AppHandle, state: State<'_, AppState>) -> CmdResult<String> {
    let token = {
        let _guard = state.mcp.token_lock.lock();
        let token = new_token();
        secrets::set(TOKEN_ID, &token)?;
        token
    };
    state.mcp.bump_global_epoch();
    let http_conns: HashSet<u64> = state
        .mcp
        .connections
        .lock()
        .iter()
        .filter(|(_, c)| c.transport == "http")
        .map(|(&id, _)| id)
        .collect();
    state
        .mcp
        .approved
        .lock()
        .retain(|id| !http_conns.contains(id));
    state
        .mcp
        .read_until
        .lock()
        .retain(|(id, _), _| !http_conns.contains(id));
    state
        .mcp
        .write_until
        .lock()
        .retain(|(id, _), _| !http_conns.contains(id));
    for id in &http_conns {
        if let Some(c) = state.mcp.conn_cancels.lock().get(id) {
            c.cancel();
        }
    }
    let _ = app.emit("mcp-state", snapshot(&state));
    apply(&app);
    Ok(token)
}

/// Withdraws grants: for one session, or everything (including active
/// connections, pending prompts, and wait_for_output loops) when `session_id`
/// is absent.
#[tauri::command]
pub fn mcp_revoke(app: AppHandle, state: State<'_, AppState>, session_id: Option<SessionId>) {
    match session_id {
        Some(s) => {
            state.mcp.bump_session_epoch(s);
            state.mcp.read_until.lock().retain(|(_, sid), _| *sid != s);
            state.mcp.write_until.lock().retain(|(_, sid), _| *sid != s);
        }
        None => {
            state.mcp.bump_global_epoch();
            state.mcp.read_until.lock().clear();
            state.mcp.write_until.lock().clear();
            state.mcp.approved.lock().clear();
            for c in state.mcp.conn_cancels.lock().values() {
                c.cancel();
            }
        }
    }
    let _ = app.emit("mcp-state", snapshot(&state));
}

/// The newest audit entries, newest first. Reads at most the last 512 KiB so
/// large logs cannot exhaust memory or block the UI.
#[tauri::command]
pub fn mcp_audit(state: State<'_, AppState>, limit: usize) -> Vec<AuditEntry> {
    let path = state.data_dir.join(AUDIT_FILE);
    let Ok(mut file) = std::fs::File::open(&path) else {
        return Vec::new();
    };
    let Ok(len) = file.metadata().map(|m| m.len()) else {
        return Vec::new();
    };
    let start = len.saturating_sub(AUDIT_TAIL_READ_BYTES);
    if start > 0 && file.seek(SeekFrom::Start(start)).is_err() {
        return Vec::new();
    }
    let mut buf = Vec::new();
    if file.read_to_end(&mut buf).is_err() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&buf);
    let slice = if start > 0 {
        // Drop the first potentially partial line when reading from a mid-file offset.
        text.split_once('\n').map(|(_, rest)| rest).unwrap_or("")
    } else {
        text.as_ref()
    };
    slice
        .lines()
        .rev()
        .filter_map(|l| serde_json::from_str(l).ok())
        .take(limit.min(2000))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn send_input_validation_enforces_length_newlines_and_controls() {
        assert!(validate_send_input("ls -la", false).is_ok());
        assert!(validate_send_input("ls -la", true).is_ok());
        assert!(validate_send_input("echo a\necho b", true).is_ok());
        // Embedded newline when press_enter is false must fail.
        assert!(validate_send_input("ls\n", false).is_err());
        assert!(validate_send_input("ls\r", false).is_err());
        // Carriage return always rejected.
        assert!(validate_send_input("ls\r", true).is_err());
        // Control chars / ESC / BiDi rejected.
        assert!(validate_send_input("ls\x1b[31m", true).is_err());
        assert!(validate_send_input("ls\x03", true).is_err());
        assert!(validate_send_input("ls\u{202E}rm", true).is_err());
        // Oversized payload (> 2000 chars) rejected instead of truncated.
        assert!(validate_send_input(&"a".repeat(2001), true).is_err());
        assert!(validate_send_input(&"a".repeat(2000), true).is_ok());
    }
}
