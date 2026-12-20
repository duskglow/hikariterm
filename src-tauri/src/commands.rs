use std::sync::Arc;

use hikari_core::{EventSink, SessionId, SessionInfo, TransportEvent, Utf8Decoder};
use hikari_pty::PtyTransport;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;
use tauri::State;

use crate::settings::find_profile;
use crate::AppState;

const DEFAULT_SCROLLBACK: usize = 10_000;

type CmdResult<T> = Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// Events streamed to the terminal view for one session.
#[derive(Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum SessionEvent {
    Data { data: String },
    Exit { code: Option<i32> },
    Error { message: String },
}

/// Turns transport events into UI events on a Tauri channel, decoding UTF-8
/// across chunk boundaries.
pub(crate) fn channel_sink(channel: Channel<SessionEvent>) -> EventSink {
    let decoder = Mutex::new(Utf8Decoder::new());
    Arc::new(move |ev| {
        let msg = match ev {
            TransportEvent::Data(bytes) => {
                let data = decoder.lock().decode(&bytes);
                if data.is_empty() {
                    return;
                }
                SessionEvent::Data { data }
            }
            TransportEvent::Exit(code) => {
                let tail = decoder.lock().flush();
                if !tail.is_empty() {
                    let _ = channel.send(SessionEvent::Data { data: tail });
                }
                SessionEvent::Exit { code }
            }
            TransportEvent::Error(message) => SessionEvent::Error { message },
        };
        let _ = channel.send(msg);
    })
}

#[tauri::command]
pub fn list_sessions(state: State<'_, AppState>) -> Vec<SessionInfo> {
    state.sessions.list()
}

/// Options for a local shell session; everything but the profile is optional.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalSessionRequest {
    pub profile_id: String,
    /// Starting directory; overrides the profile's own.
    pub cwd: Option<String>,
    pub title: Option<String>,
    /// Lines of plain-text history kept on the backend.
    pub scrollback: Option<usize>,
    pub cols: u16,
    pub rows: u16,
}

#[tauri::command]
pub fn open_local_session(
    state: State<'_, AppState>,
    request: LocalSessionRequest,
    on_event: Channel<SessionEvent>,
) -> CmdResult<SessionInfo> {
    let mut profile = find_profile(&state, &request.profile_id)
        .ok_or_else(|| format!("unknown shell profile '{}'", request.profile_id))?;
    if let Some(cwd) = request.cwd.filter(|c| !c.trim().is_empty()) {
        profile.cwd = Some(cwd);
    }
    let title = request.title.unwrap_or_else(|| profile.name.clone());
    let scrollback = request.scrollback.unwrap_or(DEFAULT_SCROLLBACK);
    let (cols, rows) = (request.cols, request.rows);

    let session = state
        .sessions
        .open(title, scrollback, channel_sink(on_event), |sink| {
            Ok(Box::new(PtyTransport::spawn(&profile, cols, rows, sink)?))
        })
        .map_err(err)?;
    Ok(session.info())
}

#[tauri::command]
pub fn write_session(state: State<'_, AppState>, id: SessionId, data: String) -> CmdResult<()> {
    let session = state.sessions.get(id).map_err(err)?;
    session.transport.write(data.as_bytes()).map_err(err)
}

#[tauri::command]
pub fn resize_session(
    state: State<'_, AppState>,
    id: SessionId,
    cols: u16,
    rows: u16,
) -> CmdResult<()> {
    let session = state.sessions.get(id).map_err(err)?;
    session.transport.resize(cols, rows).map_err(err)
}

#[tauri::command]
pub fn close_session(state: State<'_, AppState>, id: SessionId) -> CmdResult<()> {
    state.transfers.remove_session(id);
    state.sftp.lock().remove(&id);
    if let Some(conn) = state.ssh_connections.lock().remove(&id) {
        tauri::async_runtime::spawn(async move {
            let _ = conn
                .handle
                .disconnect(hikari_ssh::Disconnect::ByApplication, "", "en")
                .await;
        });
    }
    state.sessions.close(id).map_err(err)
}

/// Last `lines` lines of plain-text scrollback. Used by the AI assistant and
/// for debugging; the MCP server will read the same buffer.
#[tauri::command]
pub fn session_tail(
    state: State<'_, AppState>,
    id: SessionId,
    lines: usize,
) -> CmdResult<Vec<String>> {
    let session = state.sessions.get(id).map_err(err)?;
    let tail = session.scrollback.lock().tail(lines);
    Ok(tail)
}
