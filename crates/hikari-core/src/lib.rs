//! Core types shared by every HikariTerm backend: the [`Transport`] trait that
//! local shells, SSH, and (later) serial connections implement, the plain-text
//! [`Scrollback`] model used by the AI assistant and MCP server, and the
//! [`SessionManager`] that owns live sessions.

pub mod error;
pub mod scrollback;
pub mod session;
pub mod transport;
pub mod utf8;

pub use error::{CoreError, Result};
pub use scrollback::Scrollback;
pub use session::{PendingSession, Session, SessionId, SessionInfo, SessionManager};
pub use transport::{Capabilities, EventSink, Transport, TransportEvent};
pub use utf8::Utf8Decoder;
