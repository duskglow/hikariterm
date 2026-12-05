//! Local shell sessions. Uses ConPTY on Windows and a Unix PTY elsewhere,
//! through `portable-pty`.

mod pty;
mod shells;

pub use pty::PtyTransport;
pub use shells::{detect_shells, ShellProfile};
