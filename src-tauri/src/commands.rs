use std::sync::Arc;

use hikari_core::{EventSink, SessionId, SessionInfo, TransportEvent, Utf8Decoder};
use hikari_pty::{PtyTransport, ShellProfile};
use parking_lot::Mutex;
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::State;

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
fn channel_sink(channel: Channel<SessionEvent>) -> EventSink {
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
            TransportEvent::Exit(code) => SessionEvent::Exit { code },
            TransportEvent::Error(message) => SessionEvent::Error { message },
        };
        let _ = channel.send(msg);
    })
}

#[tauri::command]
pub fn list_shells(state: State<'_, AppState>) -> Vec<ShellProfile> {
    state.shells.clone()
}

#[tauri::command]
pub fn list_sessions(state: State<'_, AppState>) -> Vec<SessionInfo> {
    state.sessions.list()
}

#[tauri::command]
pub fn open_local_session(
    state: State<'_, AppState>,
    profile_id: String,
    cols: u16,
    rows: u16,
    on_event: Channel<SessionEvent>,
) -> CmdResult<SessionInfo> {
    let profile = state
        .shells
        .iter()
        .find(|p| p.id == profile_id)
        .cloned()
        .ok_or_else(|| format!("unknown shell profile '{profile_id}'"))?;

    let session = state
        .sessions
        .open(&profile.name, DEFAULT_SCROLLBACK, channel_sink(on_event), |sink| {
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
pub fn resize_session(state: State<'_, AppState>, id: SessionId, cols: u16, rows: u16) -> CmdResult<()> {
    let session = state.sessions.get(id).map_err(err)?;
    session.transport.resize(cols, rows).map_err(err)
}

#[tauri::command]
pub fn close_session(state: State<'_, AppState>, id: SessionId) -> CmdResult<()> {
    state.sessions.close(id).map_err(err)
}

/// Last `lines` lines of plain-text scrollback. Used by the AI assistant and
/// for debugging; the MCP server will read the same buffer.
#[tauri::command]
pub fn session_tail(state: State<'_, AppState>, id: SessionId, lines: usize) -> CmdResult<Vec<String>> {
    let session = state.sessions.get(id).map_err(err)?;
    let tail = session.scrollback.lock().tail(lines);
    Ok(tail)
}
