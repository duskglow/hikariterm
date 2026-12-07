//! SFTP commands: browsing a session's server, and uploads/downloads that
//! report progress through the `transfer` event.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use hikari_core::SessionId;
use hikari_ssh::sftp::{self, Conflict, Progress, RemoteEntry, Sftp};
use hikari_ssh::SshError;
use parking_lot::Mutex;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

use crate::AppState;

type CmdResult<T> = Result<T, String>;

/// At most this many transfers run at once per session; the rest queue.
const PARALLEL_PER_SESSION: usize = 2;
const PROGRESS_INTERVAL: Duration = Duration::from_millis(120);

/// Transfer bookkeeping shared by all sessions.
#[derive(Default)]
pub struct Transfers {
    next: AtomicU64,
    cancels: Mutex<HashMap<u64, CancellationToken>>,
    limits: Mutex<HashMap<SessionId, Arc<Semaphore>>>,
}

impl Transfers {
    fn limit(&self, session: SessionId) -> Arc<Semaphore> {
        self.limits
            .lock()
            .entry(session)
            .or_insert_with(|| Arc::new(Semaphore::new(PARALLEL_PER_SESSION)))
            .clone()
    }
}

/// Returns the session's SFTP connection, opening it on first use.
async fn sftp_for(state: &AppState, id: SessionId) -> CmdResult<Arc<Sftp>> {
    if let Some(s) = state.sftp.lock().get(&id) {
        return Ok(s.clone());
    }
    let conn = state
        .ssh_connections
        .lock()
        .get(&id)
        .cloned()
        .ok_or("this session is not connected over SSH")?;
    let s = Arc::new(sftp::open(&conn).await.map_err(|e| e.to_string())?);
    state.sftp.lock().insert(id, s.clone());
    Ok(s)
}

/// Runs an SFTP call; on failure the cached session is dropped so the next
/// call opens a fresh one (for example after a network hiccup).
async fn with_sftp<T, F, Fut>(state: &AppState, id: SessionId, f: F) -> CmdResult<T>
where
    F: FnOnce(Arc<Sftp>) -> Fut,
    Fut: std::future::Future<Output = Result<T, SshError>>,
{
    let s = sftp_for(state, id).await?;
    match f(s).await {
        Ok(v) => Ok(v),
        Err(e) => {
            if matches!(e, SshError::Protocol(_)) {
                state.sftp.lock().remove(&id);
            }
            Err(e.to_string())
        }
    }
}

#[tauri::command]
pub async fn sftp_home(state: State<'_, AppState>, session_id: SessionId) -> CmdResult<String> {
    with_sftp(&state, session_id, |s| async move { sftp::home(&s).await }).await
}

#[tauri::command]
pub async fn sftp_list(
    state: State<'_, AppState>,
    session_id: SessionId,
    path: String,
) -> CmdResult<Vec<RemoteEntry>> {
    with_sftp(&state, session_id, |s| async move {
        sftp::list(&s, &path).await
    })
    .await
}

/// Which of `names` already exist in the remote folder `dir`.
#[tauri::command]
pub async fn sftp_existing(
    state: State<'_, AppState>,
    session_id: SessionId,
    dir: String,
    names: Vec<String>,
) -> CmdResult<Vec<String>> {
    with_sftp(&state, session_id, |s| async move {
        let mut out = Vec::new();
        for n in names {
            if s.try_exists(sftp::join(&dir, &n)).await.unwrap_or(false) {
                out.push(n);
            }
        }
        Ok(out)
    })
    .await
}

/// Which of `names` already exist in the local folder `dir`.
#[tauri::command]
pub fn local_existing(dir: String, names: Vec<String>) -> Vec<String> {
    let dir = PathBuf::from(dir);
    names.into_iter().filter(|n| dir.join(n).exists()).collect()
}

#[tauri::command]
pub async fn sftp_mkdir(
    state: State<'_, AppState>,
    session_id: SessionId,
    path: String,
) -> CmdResult<()> {
    with_sftp(&state, session_id, |s| async move {
        s.create_dir(&path)
            .await
            .map_err(|e| SshError::Protocol(e.to_string()))
    })
    .await
}

#[tauri::command]
pub async fn sftp_rename(
    state: State<'_, AppState>,
    session_id: SessionId,
    from: String,
    to: String,
) -> CmdResult<()> {
    with_sftp(&state, session_id, |s| async move {
        s.rename(&from, &to)
            .await
            .map_err(|e| SshError::Protocol(e.to_string()))
    })
    .await
}

/// Deletes a file, or a folder with everything in it.
#[tauri::command]
pub async fn sftp_delete(
    state: State<'_, AppState>,
    session_id: SessionId,
    path: String,
) -> CmdResult<()> {
    with_sftp(&state, session_id, |s| async move {
        sftp::remove_recursive(&s, &path).await
    })
    .await
}

#[tauri::command]
pub fn downloads_dir() -> Option<String> {
    dirs::download_dir().map(|d| d.display().to_string())
}

// --------------------------------------------------------------- transfers

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
enum Direction {
    Upload,
    Download,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
enum TransferState {
    Queued,
    Running,
    Done,
    Skipped,
    Failed,
    Cancelled,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct TransferEvent {
    id: u64,
    session_id: SessionId,
    direction: Direction,
    /// File or folder name.
    name: String,
    /// Full source path.
    source: String,
    /// Destination folder.
    destination: String,
    state: TransferState,
    #[serde(flatten)]
    progress: Progress,
    error: Option<String>,
    /// Where the item ended up (may differ from `name` when kept both).
    result: Option<String>,
}

fn file_name(path: &str) -> String {
    path.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(path)
        .to_string()
}

/// Starts one transfer per item and returns their ids immediately. Progress
/// and completion arrive as `transfer` events.
fn start(
    app: AppHandle,
    state: &AppState,
    session_id: SessionId,
    direction: Direction,
    items: Vec<String>,
    destination: String,
    policy: Conflict,
) -> Vec<u64> {
    let limit = state.transfers.limit(session_id);
    items
        .into_iter()
        .map(|source| {
            let id = state.transfers.next.fetch_add(1, Ordering::Relaxed) + 1;
            let cancel = CancellationToken::new();
            state.transfers.cancels.lock().insert(id, cancel.clone());
            let base = TransferEvent {
                id,
                session_id,
                direction,
                name: file_name(&source),
                source: source.clone(),
                destination: destination.clone(),
                state: TransferState::Queued,
                progress: Progress::default(),
                error: None,
                result: None,
            };
            let _ = app.emit("transfer", base.clone());

            let app = app.clone();
            let limit = limit.clone();
            let destination = destination.clone();
            tauri::async_runtime::spawn(async move {
                let finish = |state: TransferState,
                              error: Option<String>,
                              result: Option<String>,
                              progress: Progress| {
                    let _ = app.emit(
                        "transfer",
                        TransferEvent {
                            state,
                            error,
                            result,
                            progress,
                            ..base.clone()
                        },
                    );
                    app.state::<AppState>().transfers.cancels.lock().remove(&id);
                };

                let _permit = tokio::select! {
                    p = limit.acquire_owned() => p.ok(),
                    _ = cancel.cancelled() => None,
                };
                if cancel.is_cancelled() {
                    finish(TransferState::Cancelled, None, None, Progress::default());
                    return;
                }

                let state = app.state::<AppState>();
                let sftp = match sftp_for(&state, session_id).await {
                    Ok(s) => s,
                    Err(e) => {
                        finish(TransferState::Failed, Some(e), None, Progress::default());
                        return;
                    }
                };

                // Progress events are throttled; the final state is always sent.
                let last = Arc::new(Mutex::new((
                    Instant::now() - PROGRESS_INTERVAL,
                    Progress::default(),
                )));
                let on_progress = {
                    let app = app.clone();
                    let base = base.clone();
                    let last = last.clone();
                    move |p: Progress| {
                        let mut l = last.lock();
                        l.1 = p;
                        if l.0.elapsed() >= PROGRESS_INTERVAL {
                            l.0 = Instant::now();
                            let _ = app.emit(
                                "transfer",
                                TransferEvent {
                                    state: TransferState::Running,
                                    progress: p,
                                    ..base.clone()
                                },
                            );
                        }
                    }
                };

                let result = match direction {
                    Direction::Upload => {
                        sftp::upload(
                            &sftp,
                            &PathBuf::from(&source),
                            &destination,
                            policy,
                            &cancel,
                            &on_progress,
                        )
                        .await
                    }
                    Direction::Download => sftp::download(
                        &sftp,
                        &source,
                        &PathBuf::from(&destination),
                        policy,
                        &cancel,
                        &on_progress,
                    )
                    .await
                    .map(|r| r.map(|p| p.display().to_string())),
                };
                let progress = last.lock().1;
                match result {
                    Ok(Some(path)) => finish(TransferState::Done, None, Some(path), progress),
                    Ok(None) => finish(TransferState::Skipped, None, None, progress),
                    Err(SshError::Cancelled) => {
                        finish(TransferState::Cancelled, None, None, progress)
                    }
                    Err(e) => {
                        if matches!(e, SshError::Protocol(_)) {
                            state.sftp.lock().remove(&session_id);
                        }
                        finish(TransferState::Failed, Some(e.to_string()), None, progress)
                    }
                }
            });
            id
        })
        .collect()
}

#[tauri::command]
pub fn start_upload(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: SessionId,
    local_paths: Vec<String>,
    remote_dir: String,
    conflict: Conflict,
) -> Vec<u64> {
    start(
        app,
        &state,
        session_id,
        Direction::Upload,
        local_paths,
        remote_dir,
        conflict,
    )
}

#[tauri::command]
pub fn start_download(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: SessionId,
    remote_paths: Vec<String>,
    local_dir: String,
    conflict: Conflict,
) -> Vec<u64> {
    start(
        app,
        &state,
        session_id,
        Direction::Download,
        remote_paths,
        local_dir,
        conflict,
    )
}

#[tauri::command]
pub fn cancel_transfer(state: State<'_, AppState>, id: u64) {
    if let Some(c) = state.transfers.cancels.lock().get(&id) {
        c.cancel();
    }
}
