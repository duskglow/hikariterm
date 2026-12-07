//! HikariTerm's MCP server: lets an AI client such as Claude Code look at
//! (and, only when the user opts in, type into) terminal sessions.
//!
//! This crate knows the MCP protocol, the tools and the transports. Every
//! decision about access, prompting the user, and audit logging is made by
//! the app's [`Backend`] implementation, so the server itself can never
//! bypass a permission check.
//!
//! Transports:
//! - a local endpoint (a named pipe on Windows, a Unix socket elsewhere)
//!   that only the current user can open, used through the small
//!   `hikariterm-mcp` stdio bridge that MCP clients launch;
//! - optional streamable HTTP on 127.0.0.1 with a bearer token.

mod endpoint;
mod http;
mod server;
mod tools;

pub use endpoint::{endpoint_name, serve_local};
pub use http::{serve_http, HttpOptions};
pub use server::McpServer;

use async_trait::async_trait;
use serde::Serialize;

/// Who is asking: one MCP connection.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Client {
    /// Unique per connection while the app runs.
    pub connection: u64,
    /// The client's own name from the MCP handshake, e.g. "claude-code".
    pub name: String,
    pub version: String,
    /// "local" or "http".
    pub transport: &'static str,
}

/// A terminal session as the MCP client sees it.
#[derive(Debug, Clone, Serialize)]
pub struct SessionSummary {
    pub id: u64,
    pub title: String,
    /// "local" or "ssh".
    pub kind: String,
    pub alive: bool,
}

/// Why a tool call did not run. The message is shown to the AI client (and
/// usually relayed to the user), so it should say what to do.
#[derive(Debug, Clone, thiserror::Error)]
pub enum ToolError {
    #[error("The user declined access: {0}")]
    Denied(String),
    #[error("{0}")]
    NotAllowed(String),
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    Failed(String),
}

/// What the app provides. Each method is responsible for its own
/// permission check, user prompt, and audit log entry.
#[async_trait]
pub trait Backend: Send + Sync + 'static {
    /// A client finished the MCP handshake.
    fn connected(&self, client: &Client);
    /// The connection closed; drop anything granted to it.
    fn disconnected(&self, connection: u64);

    async fn list_sessions(&self, client: &Client) -> Result<Vec<SessionSummary>, ToolError>;
    /// The last `lines` lines of a session, as text.
    async fn read_session(
        &self,
        client: &Client,
        session: u64,
        lines: usize,
    ) -> Result<String, ToolError>;
    /// Lines of a session's history containing `pattern` (case-insensitive).
    async fn search_session(
        &self,
        client: &Client,
        session: u64,
        pattern: &str,
        max: usize,
    ) -> Result<String, ToolError>;
    /// Types `text` into a session, pressing Enter afterwards if `enter`.
    async fn send_input(
        &self,
        client: &Client,
        session: u64,
        text: &str,
        enter: bool,
    ) -> Result<String, ToolError>;
    /// Waits until `pattern` appears in the last `lines` lines, or `timeout_secs` pass.
    async fn wait_for_output(
        &self,
        client: &Client,
        session: u64,
        pattern: &str,
        lines: usize,
        timeout_secs: u64,
    ) -> Result<String, ToolError>;
}
