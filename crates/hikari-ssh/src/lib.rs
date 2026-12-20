//! SSH for HikariTerm: connecting and authenticating (agent, key files,
//! keyboard-interactive, password), host key checking against known_hosts,
//! jump hosts, the key manager, OS keyring secrets, and the terminal
//! [`SshTransport`].
//!
//! Anything that needs the user (trusting a host key, a password, a key
//! passphrase, keyboard-interactive prompts) goes through the [`Prompter`]
//! trait, so this crate has no UI of its own.

mod client;
mod error;
pub mod exec;
pub mod keys;
pub mod known_hosts;
mod prompt;
pub mod secrets;
pub mod sftp;
mod transport;

pub use client::{connect, ConnectContext, SshConnection, SshTarget};
pub use error::SshError;
pub use prompt::{
    HostKeyDecision, HostKeyPrompt, HostKeyStatus, KeyboardPrompt, Prompter, SecretAnswer,
    SecretKind, SecretPrompt,
};
pub use transport::{SshTransport, TerminalRequest};

/// Re-exported so callers do not need their own russh dependency.
pub use russh::keys::ssh_key;
pub use russh::Disconnect;
