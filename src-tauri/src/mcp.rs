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
use std::io::Write;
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
use tokio_util::sync::CancellationToken;

use crate::AppState;

type CmdResult<T> = Result<T, String>;

const APPROVAL_TIMEOUT: Duration = Duration::from_secs(120);
const READ_TIMEOUT: Duration = Duration::from_secs(5);
const TOKEN_ID: &str = "mcp-http-token";
const AUDIT_FILE: &str = "mcp-audit.jsonl";

#[derive(Default)]
pub struct McpState {
    connections: Mutex<HashMap<u64, Client>>,
    /// Connections the user let in.
    approved: Mutex<HashSet<u64>>,
    /// (connection, session) -> reading allowed until.
    read_until: Mutex<HashMap<(u64, SessionId), Instant>>,
    /// (connection, session) -> typing allowed until.
    write_until: Mutex<HashMap<(u64, SessionId), Instant>>,
    /// The last text each connection typed into each session (single line,
    /// trimmed), so wait_for_output can ignore the command's own echo.
    last_typed: Mutex<HashMap<(u64, SessionId), String>>,
    servers: Mutex<Servers>,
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

    fn audit(
        &self,
        client: &Client,
        action: &str,
        session: Option<String>,
        outcome: &str,
        detail: Option<String>,
    ) {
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
        let path = self.state().data_dir.join(AUDIT_FILE);
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
        {
            if let Ok(line) = serde_json::to_string(&entry) {
                let _ = writeln!(f, "{line}");
            }
        }
        let _ = self.app.emit("mcp-audit", entry);
    }

    async fn ask(&self, approval: Approval) -> Decision {
        let state = self.state();
        let answer = state
            .prompts
            .ask_ui(&self.app, "mcp-prompt", approval, APPROVAL_TIMEOUT)
            .await;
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

    /// The user must have let this connection in.
    async fn ensure_connected(&self, client: &Client) -> Result<(), ToolError> {
        if self
            .state()
            .mcp
            .approved
            .lock()
            .contains(&client.connection)
        {
            return Ok(());
        }
        let decision = self
            .ask(Approval::Connect {
                client: client.name.clone(),
                transport: client.transport,
            })
            .await;
        if decision == Decision::Deny {
            self.audit(client, "connect", None, "denied", None);
            return Err(ToolError::Denied(
                "the user did not allow this connection".into(),
            ));
        }
        self.state().mcp.approved.lock().insert(client.connection);
        self.audit(client, "connect", None, "allowed", None);
        self.emit_snapshot();
        Ok(())
    }

    async fn ensure_read(
        &self,
        client: &Client,
        session: SessionId,
        action: &str,
    ) -> Result<String, ToolError> {
        self.ensure_connected(client).await?;
        let title = self.session_title(session)?;
        let key = (client.connection, session);
        let granted = self
            .state()
            .mcp
            .read_until
            .lock()
            .get(&key)
            .is_some_and(|t| *t > Instant::now());
        if !granted {
            let minutes = self.settings().read_minutes.max(1);
            match self
                .ask(Approval::Read {
                    client: client.name.clone(),
                    session: title.clone(),
                    minutes,
                })
                .await
            {
                Decision::Deny => {
                    self.audit(client, action, Some(title.clone()), "denied", None);
                    return Err(ToolError::Denied(format!("reading {title}")));
                }
                Decision::ForAWhile => {
                    let until = Instant::now() + Duration::from_secs(u64::from(minutes) * 60);
                    self.state().mcp.read_until.lock().insert(key, until);
                    self.emit_snapshot();
                }
                Decision::Once => {}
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
        Ok(title)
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

    /// Joins lines and masks secrets when the setting is on.
    fn prepare(&self, lines: &[String]) -> String {
        let text = lines.join("\n");
        if !self.settings().redact {
            return text;
        }
        let (masked, n) = hikari_llm::redact::redact(&text);
        if n > 0 {
            format!(
                "{masked}\n[HikariTerm masked {n} likely secret{} in this output]",
                if n == 1 { "" } else { "s" }
            )
        } else {
            masked
        }
    }
}

#[async_trait]
impl Backend for AppBackend {
    fn connected(&self, client: &Client) {
        self.state()
            .mcp
            .connections
            .lock()
            .insert(client.connection, client.clone());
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
        let title = self.ensure_read(client, session, "read_session").await?;
        let text = self.prepare(&self.session_lines(session, lines).await);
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
        let title = self.ensure_read(client, session, "search_session").await?;
        let needle = pattern.to_lowercase();
        let lines = self.session_lines(session, 10_000).await;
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
        Ok(self.prepare(&hits))
    }

    async fn wait_for_output(
        &self,
        client: &Client,
        session: u64,
        pattern: &str,
        lines: usize,
        timeout_secs: u64,
    ) -> Result<String, ToolError> {
        let title = self.ensure_read(client, session, "wait_for_output").await?;
        let needle = pattern.to_lowercase();
        let deadline = Instant::now() + Duration::from_secs(timeout_secs);
        loop {
            let recent = self.session_lines(session, lines).await;
            // Skip the echo of what this client just typed: the command line
            // itself would contain the pattern before any output appears.
            let typed = self
                .state()
                .mcp
                .last_typed
                .lock()
                .get(&(client.connection, session))
                .cloned();
            let echo = |l: &str| {
                typed
                    .as_deref()
                    .is_some_and(|t| !t.is_empty() && l.contains(t))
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
                return Ok(self.prepare(&recent));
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
                    self.prepare(&recent)
                ));
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }

    async fn send_input(
        &self,
        client: &Client,
        session: u64,
        text: &str,
        enter: bool,
    ) -> Result<String, ToolError> {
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
        self.ensure_connected(client).await?;
        let title = self.session_title(session)?;
        let key = (client.connection, session);
        let granted = self
            .state()
            .mcp
            .write_until
            .lock()
            .get(&key)
            .is_some_and(|t| *t > Instant::now());
        let shown: String = text.chars().take(2000).collect();
        if !granted {
            let minutes = settings.write_minutes.max(1);
            match self
                .ask(Approval::Write {
                    client: client.name.clone(),
                    session: title.clone(),
                    text: shown.clone(),
                    enter,
                    minutes,
                })
                .await
            {
                Decision::Deny => {
                    self.audit(
                        client,
                        "send_input",
                        Some(title.clone()),
                        "denied",
                        Some(shown),
                    );
                    return Err(ToolError::Denied(format!("typing into {title}")));
                }
                Decision::ForAWhile => {
                    let until = Instant::now() + Duration::from_secs(u64::from(minutes) * 60);
                    self.state().mcp.write_until.lock().insert(key, until);
                    self.emit_snapshot();
                }
                Decision::Once => {}
            }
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
        // Long or multi-line input wraps or splits on screen; the last line
        // (up to 60 chars) is enough to recognise the echo.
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
            Some(format!("{shown}{}", if enter { " ⏎" } else { "" })),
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
    McpSnapshot {
        connections: state.mcp.connections.lock().values().cloned().collect(),
        reading: left(&state.mcp.read_until.lock()),
        writing: left(&state.mcp.write_until.lock()),
    }
}

// ------------------------------------------------------------- lifecycle

fn http_token() -> CmdResult<String> {
    if let Some(t) = secrets::get(TOKEN_ID) {
        return Ok(t);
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
            app2.state::<AppState>().mcp.servers.lock().local_error = last;
        });
    }
    if settings.enabled && settings.http_enabled {
        let app2 = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(150)).await;
            let result = match http_token() {
                Ok(token) => hikari_mcp::serve_http(
                    backend,
                    HttpOptions {
                        port: settings.http_port,
                        token,
                    },
                    cancel,
                )
                .await
                .map_err(|e| e.to_string()),
                Err(e) => Err(e),
            };
            let state = app2.state::<AppState>();
            state.mcp.servers.lock().http = Some(match result {
                Ok(addr) => (addr.port(), None),
                Err(e) => (settings.http_port, Some(e)),
            });
        });
    }
}

/// Called after settings are saved: restarts transports when their settings
/// changed, and drops typing grants when write access was turned off.
pub fn settings_changed(app: &AppHandle, old: &McpSettings, new: &McpSettings) {
    let state = app.state::<AppState>();
    if old.allow_write && !new.allow_write {
        state.mcp.write_until.lock().clear();
        let _ = app.emit("mcp-state", snapshot(&state));
    }
    if (old.enabled, old.http_enabled, old.http_port)
        != (new.enabled, new.http_enabled, new.http_port)
    {
        if !new.enabled {
            // Turning the server off also ends what was allowed.
            state.mcp.approved.lock().clear();
            state.mcp.read_until.lock().clear();
            state.mcp.write_until.lock().clear();
            let _ = app.emit("mcp-state", snapshot(&state));
        }
        apply(app);
    }
}

pub fn shutdown(state: &AppState) {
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
pub fn mcp_http_token() -> CmdResult<String> {
    http_token()
}

/// Replaces the HTTP token; clients using the old one stop working.
#[tauri::command]
pub fn mcp_regenerate_token(app: AppHandle) -> CmdResult<String> {
    let token = new_token();
    secrets::set(TOKEN_ID, &token)?;
    apply(&app);
    Ok(token)
}

/// Withdraws grants: for one session, or everything (including letting
/// connections in) when `session_id` is absent.
#[tauri::command]
pub fn mcp_revoke(app: AppHandle, state: State<'_, AppState>, session_id: Option<SessionId>) {
    match session_id {
        Some(s) => {
            state.mcp.read_until.lock().retain(|(_, sid), _| *sid != s);
            state.mcp.write_until.lock().retain(|(_, sid), _| *sid != s);
        }
        None => {
            state.mcp.read_until.lock().clear();
            state.mcp.write_until.lock().clear();
            state.mcp.approved.lock().clear();
        }
    }
    let _ = app.emit("mcp-state", snapshot(&state));
}

/// The newest audit entries, newest first.
#[tauri::command]
pub fn mcp_audit(state: State<'_, AppState>, limit: usize) -> Vec<AuditEntry> {
    let Ok(text) = std::fs::read_to_string(state.data_dir.join(AUDIT_FILE)) else {
        return Vec::new();
    };
    text.lines()
        .rev()
        .filter_map(|l| serde_json::from_str(l).ok())
        .take(limit.min(2000))
        .collect()
}
