use std::sync::Arc;

use serde::Serialize;

use crate::Result;

/// What a transport can do beyond plain byte I/O. The UI uses this to enable
/// or hide features (for example, file upload only appears for SSH sessions).
#[derive(Debug, Clone, Copy, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Capabilities {
    pub resize: bool,
    pub file_transfer: bool,
    pub x11_forwarding: bool,
}

/// Events a transport sends back to the session layer.
#[derive(Debug, Clone)]
pub enum TransportEvent {
    /// Raw bytes from the remote side or the child process.
    Data(Vec<u8>),
    /// The process or connection ended. `None` means no exit code is known.
    Exit(Option<i32>),
    /// A non-fatal or fatal error worth showing to the user.
    Error(String),
}

/// Callback that receives transport events. It is called from the transport's
/// own I/O threads, so it must be cheap and thread-safe.
pub type EventSink = Arc<dyn Fn(TransportEvent) + Send + Sync>;

/// A bidirectional terminal byte stream. Local PTYs, SSH channels, and serial
/// ports all implement this so the rest of the app does not care which is which.
pub trait Transport: Send + Sync {
    /// Short identifier such as `"local"`, `"ssh"`, or `"serial"`.
    fn kind(&self) -> &'static str;
    fn write(&self, data: &[u8]) -> Result<()>;
    fn resize(&self, cols: u16, rows: u16) -> Result<()>;
    /// Ends the session. Must be idempotent.
    fn close(&self) -> Result<()>;
    fn capabilities(&self) -> Capabilities;
}
