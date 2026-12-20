use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use parking_lot::{Mutex, RwLock};
use serde::Serialize;

use crate::{Capabilities, CoreError, EventSink, Result, Scrollback, Transport, TransportEvent};

pub type SessionId = u64;

pub struct Session {
    pub id: SessionId,
    pub kind: &'static str,
    pub title: RwLock<String>,
    pub transport: Box<dyn Transport>,
    pub scrollback: Arc<Mutex<Scrollback>>,
    alive: Arc<AtomicBool>,
}

impl Session {
    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::Relaxed)
    }

    pub fn info(&self) -> SessionInfo {
        SessionInfo {
            id: self.id,
            kind: self.kind,
            title: self.title.read().clone(),
            alive: self.is_alive(),
            capabilities: self.transport.capabilities(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    pub id: SessionId,
    pub kind: &'static str,
    pub title: String,
    pub alive: bool,
    pub capabilities: Capabilities,
}

/// A session whose transport is still being created. Output sent to `sink`
/// before [`SessionManager::finish`] is already recorded in its scrollback.
pub struct PendingSession {
    pub id: SessionId,
    pub sink: EventSink,
    title: String,
    scrollback: Arc<Mutex<Scrollback>>,
    alive: Arc<AtomicBool>,
}

/// Owns every open session. Sessions are never limited in number.
#[derive(Default)]
pub struct SessionManager {
    next_id: AtomicU64,
    sessions: RwLock<HashMap<SessionId, Arc<Session>>>,
    closed: AtomicBool,
}

impl SessionManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Opens a session. `factory` builds the transport and is handed a sink
    /// that records output into the session's scrollback before forwarding
    /// every event to `ui_sink`.
    pub fn open<F>(
        &self,
        title: impl Into<String>,
        scrollback_lines: usize,
        ui_sink: EventSink,
        factory: F,
    ) -> Result<Arc<Session>>
    where
        F: FnOnce(EventSink) -> Result<Box<dyn Transport>>,
    {
        let pending = self.prepare(title, scrollback_lines, ui_sink);
        let transport = factory(pending.sink.clone())?;
        Ok(self.finish(pending, transport))
    }

    /// First half of opening a session whose transport is created
    /// asynchronously (SSH): returns the sink to hand to the transport.
    /// Complete with [`SessionManager::finish`].
    pub fn prepare(
        &self,
        title: impl Into<String>,
        scrollback_lines: usize,
        ui_sink: EventSink,
    ) -> PendingSession {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed) + 1;
        let scrollback = Arc::new(Mutex::new(Scrollback::new(scrollback_lines)));
        let alive = Arc::new(AtomicBool::new(true));

        let sink: EventSink = {
            let scrollback = scrollback.clone();
            let alive = alive.clone();
            Arc::new(move |ev: TransportEvent| {
                match &ev {
                    TransportEvent::Data(bytes) => scrollback.lock().feed(bytes),
                    TransportEvent::Exit(_) => alive.store(false, Ordering::Relaxed),
                    TransportEvent::Error(_) => {}
                }
                ui_sink(ev);
            })
        };
        PendingSession {
            id,
            title: title.into(),
            sink,
            scrollback,
            alive,
        }
    }

    pub fn finish(&self, pending: PendingSession, transport: Box<dyn Transport>) -> Arc<Session> {
        let session = Arc::new(Session {
            id: pending.id,
            kind: transport.kind(),
            title: RwLock::new(pending.title),
            transport,
            scrollback: pending.scrollback,
            alive: pending.alive,
        });
        let mut map = self.sessions.write();
        if self.closed.load(Ordering::Acquire) {
            drop(map);
            let _ = session.transport.close();
            return session;
        }
        map.insert(pending.id, session.clone());
        session
    }

    pub fn get(&self, id: SessionId) -> Result<Arc<Session>> {
        self.sessions
            .read()
            .get(&id)
            .cloned()
            .ok_or(CoreError::SessionNotFound(id))
    }

    pub fn list(&self) -> Vec<SessionInfo> {
        let mut v: Vec<_> = self.sessions.read().values().map(|s| s.info()).collect();
        v.sort_by_key(|s| s.id);
        v
    }

    pub fn close(&self, id: SessionId) -> Result<()> {
        let session = self
            .sessions
            .write()
            .remove(&id)
            .ok_or(CoreError::SessionNotFound(id))?;
        session.transport.close()
    }

    pub fn close_all(&self) {
        let all: Vec<_> = {
            let mut map = self.sessions.write();
            self.closed.store(true, Ordering::Release);
            map.drain().map(|(_, s)| s).collect()
        };
        for s in all {
            let _ = s.transport.close();
        }
    }
}
