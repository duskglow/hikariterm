//! HikariTerm configuration: the global `config.toml` and the saved-session
//! tree in `sessions.toml`, both stored in the user's config directory
//! (`%APPDATA%\hikariterm` on Windows, `~/.config/hikariterm` on Linux).
//!
//! Terminal settings are layered: built-in defaults, then `config.toml`'s
//! `[terminal]` table, then each folder from the root down, then the saved
//! session itself. Every layer stores only the fields it overrides, so all
//! fields of [`TerminalSettings`] are optional. The UI does the resolution
//! because it also needs to show where each value came from.
//!
//! Secrets (passwords, key passphrases, API keys) never go in these files;
//! they belong in the OS keyring.

mod model;
mod store;

pub use model::*;
pub use store::{ConfigStore, LoadReport, StoreError};
