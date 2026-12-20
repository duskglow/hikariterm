//! SSH commands: opening sessions, answering connection prompts, the key
//! manager, known hosts and saved passwords.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use hikari_config::{new_id, SshKey};
use hikari_core::{SessionInfo, TransportEvent};
use hikari_ssh::keys::{self, KeyInfo, KeyType, LoadError};
use hikari_ssh::known_hosts::{self, KnownHost};
use hikari_ssh::{
    secrets, ConnectContext, HostKeyDecision, HostKeyPrompt, KeyboardPrompt, Prompter,
    SecretAnswer, SecretPrompt, SshTarget, SshTransport, TerminalRequest,
};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::oneshot;

use crate::commands::{channel_sink, SessionEvent};
use crate::AppState;

type CmdResult<T> = Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// How long a prompt waits for the user before the connection gives up.
const PROMPT_TIMEOUT: Duration = Duration::from_secs(600);
const INSTALL_TIMEOUT: Duration = Duration::from_secs(30);

// ------------------------------------------------------------------ prompts

/// A question for the user, sent to the UI as the `ssh-prompt` event.
#[derive(Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum PromptRequest {
    HostKey(HostKeyPrompt),
    Secret(SecretPrompt),
    Keyboard(KeyboardPrompt),
}

/// Matches answers from the UI to waiting connections.
#[derive(Default)]
pub struct PromptBroker {
    next: AtomicU64,
    waiting: Mutex<HashMap<u64, oneshot::Sender<serde_json::Value>>>,
}

impl PromptBroker {
    async fn ask(&self, app: &AppHandle, request: PromptRequest) -> Option<serde_json::Value> {
        self.ask_ui(app, "ssh-prompt", request, PROMPT_TIMEOUT)
            .await
    }

    /// Sends `{ id, request }` to the UI as `event` and waits for the UI to
    /// call `answer_prompt` with that id. `None` on timeout, a closed
    /// window, or a null answer (cancel).
    pub async fn ask_ui<T: Serialize + Clone>(
        &self,
        app: &AppHandle,
        event: &str,
        request: T,
        timeout: Duration,
    ) -> Option<serde_json::Value> {
        #[derive(Clone, Serialize)]
        struct Envelope<T> {
            id: u64,
            request: T,
        }
        struct Cleanup<'a> {
            broker: &'a PromptBroker,
            app: &'a AppHandle,
            dismiss_event: String,
            id: u64,
            answered: bool,
        }
        impl Drop for Cleanup<'_> {
            fn drop(&mut self) {
                self.broker.waiting.lock().remove(&self.id);
                if !self.answered {
                    let _ = self.app.emit(&self.dismiss_event, self.id);
                }
            }
        }
        let id = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        let (tx, rx) = oneshot::channel();
        self.waiting.lock().insert(id, tx);
        let mut guard = Cleanup {
            broker: self,
            app,
            dismiss_event: format!("{event}-dismiss"),
            id,
            answered: false,
        };
        if app.emit(event, Envelope { id, request }).is_err() {
            guard.answered = true;
            return None;
        }
        let answer = tokio::time::timeout(timeout, rx).await;
        match answer {
            Ok(Ok(v)) => {
                guard.answered = true;
                if !v.is_null() {
                    Some(v)
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    fn answer(&self, id: u64, value: serde_json::Value) {
        if let Some(tx) = self.waiting.lock().remove(&id) {
            let _ = tx.send(value);
        }
    }
}

struct AppPrompter {
    app: AppHandle,
    status: Box<dyn Fn(&str) + Send + Sync>,
}

impl AppPrompter {
    async fn ask(&self, request: PromptRequest) -> Option<serde_json::Value> {
        let state = self.app.state::<AppState>();
        state.prompts.ask(&self.app, request).await
    }
}

#[async_trait]
impl Prompter for AppPrompter {
    async fn host_key(&self, prompt: HostKeyPrompt) -> HostKeyDecision {
        self.ask(PromptRequest::HostKey(prompt))
            .await
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or(HostKeyDecision::Reject)
    }

    async fn secret(&self, prompt: SecretPrompt) -> Option<SecretAnswer> {
        self.ask(PromptRequest::Secret(prompt))
            .await
            .and_then(|v| serde_json::from_value(v).ok())
    }

    async fn keyboard_interactive(&self, prompt: KeyboardPrompt) -> Option<Vec<String>> {
        self.ask(PromptRequest::Keyboard(prompt))
            .await
            .and_then(|v| serde_json::from_value(v).ok())
    }

    fn status(&self, message: &str) {
        (self.status)(message);
    }
}

#[tauri::command]
pub fn answer_prompt(state: State<'_, AppState>, id: u64, answer: serde_json::Value) {
    state.prompts.answer(id, answer);
}

// ------------------------------------------------------------------ targets

/// A connection target as the UI describes it: keys by id, not by path.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetSpec {
    pub label: String,
    pub host: String,
    pub port: u16,
    pub user: String,
    #[serde(default)]
    pub key_id: Option<String>,
    #[serde(default)]
    pub use_agent: bool,
    #[serde(default)]
    pub secret_id: Option<String>,
    #[serde(default)]
    pub keepalive_secs: u32,
    #[serde(default)]
    pub jump: Option<Box<TargetSpec>>,
}

fn resolve(state: &AppState, spec: &TargetSpec, depth: usize) -> CmdResult<SshTarget> {
    if depth > 8 {
        return Err("too many nested jump hosts (is there a loop?)".into());
    }
    let key_path = match &spec.key_id {
        Some(id) => {
            let config = state.config.lock();
            let key = config.keys.iter().find(|k| &k.id == id).ok_or_else(|| {
                format!(
                    "the SSH key for {} is no longer in the key manager",
                    spec.label
                )
            })?;
            Some(PathBuf::from(&key.path))
        }
        None => None,
    };
    let host = known_hosts::normalize_host(&spec.host);
    if host.is_empty() || host.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("invalid SSH host name".into());
    }
    Ok(SshTarget {
        label: spec.label.clone(),
        host,
        port: spec.port,
        user: spec.user.trim().to_string(),
        key_path,
        key_id: spec.key_id.clone(),
        use_agent: spec.use_agent,
        secret_id: spec.secret_id.clone(),
        keepalive_secs: spec.keepalive_secs,
        jump: match &spec.jump {
            Some(j) => Some(Box::new(resolve(state, j, depth + 1)?)),
            None => None,
        },
    })
}

fn context(state: &AppState, prompter: Arc<dyn Prompter>) -> ConnectContext {
    ConnectContext {
        known_hosts: state.data_dir.join("known_hosts"),
        extra_known_hosts: known_hosts::openssh_known_hosts(),
        prompter,
    }
}

// ----------------------------------------------------------------- sessions

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SshSessionRequest {
    pub target: TargetSpec,
    pub title: String,
    pub scrollback: Option<usize>,
    pub term: Option<String>,
    pub cols: u16,
    pub rows: u16,
}

#[tauri::command]
pub async fn open_ssh_session(
    app: AppHandle,
    state: State<'_, AppState>,
    request: SshSessionRequest,
    on_event: Channel<SessionEvent>,
) -> CmdResult<SessionInfo> {
    let target = resolve(&state, &request.target, 0)?;
    let pending = state.sessions.prepare(
        request.title,
        request.scrollback.unwrap_or(10_000),
        channel_sink(on_event),
    );

    let status_sink = pending.sink.clone();
    let prompter = Arc::new(AppPrompter {
        app: app.clone(),
        status: Box::new(move |m| {
            status_sink(TransportEvent::Data(
                format!("\x1b[2m{m}\x1b[0m\r\n").into_bytes(),
            ))
        }),
    });
    let conn = Arc::new(
        hikari_ssh::connect(&target, &context(&state, prompter))
            .await
            .map_err(err)?,
    );

    let term_request = TerminalRequest {
        term: request
            .term
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| "xterm-256color".into()),
        cols: request.cols,
        rows: request.rows,
        env: vec![
            ("COLORTERM".into(), "truecolor".into()),
            ("TERM_PROGRAM".into(), "HikariTerm".into()),
        ],
    };
    let transport = SshTransport::open(conn.clone(), term_request, pending.sink.clone())
        .await
        .map_err(err)?;
    let session = state.sessions.finish(pending, Box::new(transport));
    // Kept so SFTP can open more channels on the same connection.
    state.ssh_connections.lock().insert(session.id, conn);
    Ok(session.info())
}

// --------------------------------------------------------------------- keys

fn key_entry(id: String, name: String, path: PathBuf, managed: bool, info: KeyInfo) -> SshKey {
    SshKey {
        id,
        name,
        path: path.display().to_string(),
        managed,
        algorithm: info.algorithm,
        fingerprint: info.fingerprint,
        public_key: info.public_key,
        encrypted: info.encrypted,
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerateKeyRequest {
    pub name: String,
    pub key_type: KeyType,
    pub comment: String,
    pub passphrase: Option<String>,
    pub remember_passphrase: bool,
}

/// Creates a key in HikariTerm's key folder. The caller adds the returned
/// entry to `config.keys`.
#[tauri::command]
pub async fn generate_key(
    state: State<'_, AppState>,
    request: GenerateKeyRequest,
) -> CmdResult<SshKey> {
    let id = new_id();
    let keys_dir = state.data_dir.join("keys");
    let path = keys::managed_path(&keys_dir, &id).map_err(err)?;
    let passphrase = request.passphrase.clone().filter(|p| !p.is_empty());
    let (kind, comment, p, write_path) = (
        request.key_type,
        request.comment.clone(),
        passphrase.clone(),
        path.clone(),
    );
    // RSA generation can take a few seconds.
    let info = tauri::async_runtime::spawn_blocking(move || {
        let key = keys::generate(kind, &comment, p.as_deref())?;
        keys::write_key(&write_path, &key)?;
        Ok::<_, hikari_ssh::SshError>(keys::info(&key))
    })
    .await
    .map_err(err)?
    .map_err(err)?;
    if let (Some(p), true) = (&passphrase, request.remember_passphrase) {
        if let Err(e) = secrets::set(&secrets::passphrase_id(&id), p) {
            let _ = keys::delete_managed(&keys_dir, &id);
            return Err(e);
        }
    }
    Ok(key_entry(id, request.name, path, true, info))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportKeyRequest {
    pub path: String,
    pub name: String,
    /// Copy into HikariTerm's key folder (true) or use the file in place.
    pub copy: bool,
    pub passphrase: Option<String>,
    pub remember_passphrase: bool,
}

/// Error text the UI recognizes to ask for a passphrase and retry.
const NEEDS_PASSPHRASE: &str = "needs-passphrase";

#[tauri::command]
pub fn import_key(state: State<'_, AppState>, request: ImportKeyRequest) -> CmdResult<SshKey> {
    let src = PathBuf::from(request.path.trim());
    let passphrase = request.passphrase.as_deref().filter(|p| !p.is_empty());
    let id = new_id();
    let keys_dir = state.data_dir.join("keys");
    let map = |e: LoadError| match e {
        LoadError::NeedsPassphrase => NEEDS_PASSPHRASE.to_string(),
        LoadError::Other(m) => m,
    };
    let (path, info) = if request.copy {
        let dest = keys::managed_path(&keys_dir, &id).map_err(err)?;
        let info = keys::import_copy(&src, &dest, passphrase).map_err(map)?;
        (dest, info)
    } else {
        // Linking in place: the key must at least be readable as a key.
        let info = keys::inspect_file(&src, passphrase).map_err(map)?;
        (src, info)
    };
    if let (Some(p), true) = (passphrase, request.remember_passphrase) {
        if let Err(e) = secrets::set(&secrets::passphrase_id(&id), p) {
            if request.copy {
                let _ = keys::delete_managed(&keys_dir, &id);
            }
            return Err(e);
        }
    }
    Ok(key_entry(id, request.name, path, request.copy, info))
}

/// Deletes a key's file if HikariTerm owns it (verified against `state.config`
/// and restricted strictly to `data_dir/keys/<id>`), and removes its saved
/// passphrase.
#[tauri::command]
pub fn delete_key(state: State<'_, AppState>, id: String) -> CmdResult<()> {
    keys::validate_key_id(&id).map_err(err)?;
    let managed = state
        .config
        .lock()
        .keys
        .iter()
        .find(|k| k.id == id)
        .map(|k| k.managed)
        .unwrap_or(false);
    if managed {
        keys::delete_managed(&state.data_dir.join("keys"), &id).map_err(err)?;
    }
    secrets::delete(&secrets::passphrase_id(&id));
    Ok(())
}

#[tauri::command]
pub fn key_passphrase_saved(id: String) -> bool {
    secrets::exists(&secrets::passphrase_id(&id))
}

#[tauri::command]
pub fn forget_key_passphrase(id: String) {
    secrets::delete(&secrets::passphrase_id(&id));
}

/// Adds a key's public half to `~/.ssh/authorized_keys` on a server.
#[tauri::command]
pub async fn install_public_key(
    app: AppHandle,
    state: State<'_, AppState>,
    target: TargetSpec,
    key_id: String,
) -> CmdResult<String> {
    let public_key = state
        .config
        .lock()
        .keys
        .iter()
        .find(|k| k.id == key_id)
        .map(|k| k.public_key.clone())
        .ok_or("that key is no longer in the key manager")?;
    let target = resolve(&state, &target, 0)?;
    let prompter = Arc::new(AppPrompter {
        app,
        status: Box::new(|_| {}),
    });
    let conn = hikari_ssh::connect(&target, &context(&state, prompter))
        .await
        .map_err(err)?;
    let sanitized = hikari_ssh::exec::sanitize_public_key(&public_key).map_err(err)?;
    // Prefer installing over SFTP (no remote shell involved, works across POSIX
    // and Windows SSH servers). Fall back to POSIX exec only if SFTP fails to start.
    let sftp_result = tokio::time::timeout(
        INSTALL_TIMEOUT,
        hikari_ssh::exec::install_key_sftp(&conn, &sanitized),
    )
    .await;
    match sftp_result {
        Ok(Ok(())) => return Ok(format!("The key is installed for {}.", target.label)),
        Err(_) => return Err("the server did not finish in time".into()),
        Ok(Err(_)) => {}
    }
    let out = tokio::time::timeout(
        INSTALL_TIMEOUT,
        hikari_ssh::exec::run(&conn, &hikari_ssh::exec::install_key_command(&sanitized)),
    )
    .await
    .map_err(|_| "the server did not finish in time".to_string())?
    .map_err(err)?;
    if out.exit_code == Some(0) && out.stdout.contains("HIKARI_KEY_OK") {
        Ok(format!("The key is installed for {}.", target.label))
    } else {
        Err(format!(
            "The server did not confirm the change (exit code {}). {}",
            out.exit_code
                .map(|c| c.to_string())
                .unwrap_or_else(|| "unknown".into()),
            out.stderr.trim()
        ))
    }
}

// -------------------------------------------------------------- known hosts

#[tauri::command]
pub fn list_known_hosts(state: State<'_, AppState>) -> Vec<KnownHost> {
    known_hosts::list(&state.data_dir.join("known_hosts"))
}

#[tauri::command]
pub fn remove_known_host(
    state: State<'_, AppState>,
    host: String,
    port: u16,
    algorithm: Option<String>,
) -> CmdResult<usize> {
    known_hosts::remove(
        &state.data_dir.join("known_hosts"),
        &host,
        port,
        algorithm.as_deref(),
    )
    .map_err(err)
}

// -------------------------------------------------------- saved passwords

#[tauri::command]
pub fn password_saved(session_id: String) -> bool {
    secrets::exists(&secrets::password_id(&session_id))
}

#[tauri::command]
pub fn save_password(session_id: String, password: String) -> CmdResult<()> {
    secrets::set(&secrets::password_id(&session_id), &password)
}

#[tauri::command]
pub fn forget_password(session_id: String) {
    secrets::delete(&secrets::password_id(&session_id));
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SshPaths {
    pub keys_dir: String,
    pub known_hosts: String,
    pub openssh_dir: Option<String>,
}

#[tauri::command]
pub fn ssh_paths(state: State<'_, AppState>) -> SshPaths {
    SshPaths {
        keys_dir: state.data_dir.join("keys").display().to_string(),
        known_hosts: state.data_dir.join("known_hosts").display().to_string(),
        openssh_dir: dirs_home().map(|h| h.join(".ssh").display().to_string()),
    }
}

fn dirs_home() -> Option<PathBuf> {
    known_hosts::openssh_known_hosts()
        .and_then(|p| p.parent().and_then(|d| d.parent()).map(PathBuf::from))
}
