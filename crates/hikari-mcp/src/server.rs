//! The MCP request handler for one connection.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
    InitializeRequestParams, InitializeResult, ListToolsResult, PaginatedRequestParams,
    ServerCapabilities,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData as McpError, RoleServer, ServerHandler};
use serde_json::{Map, Value};

use crate::tools::{self, MAX_READ_LINES};
use crate::{Backend, Client, ToolError};

static NEXT_CONNECTION: AtomicU64 = AtomicU64::new(1);

const INSTRUCTIONS: &str = "HikariTerm is the user's terminal. These tools read its sessions so you can \
help debug what happened there. The user approves access to each session in a dialog; if a call is \
denied, tell the user rather than retrying. Reading is the normal mode: suggest commands for the user \
to run. send_input only works if the user turned on write access, and every input is shown to them first.";

fn sanitize_label(raw: &str, max_chars: usize, fallback: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| !c.is_control() && !is_bidi_or_invisible(*c))
        .take(max_chars)
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}

fn is_bidi_or_invisible(c: char) -> bool {
    matches!(
        c,
        '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2066}'..='\u{2069}'
            | '\u{FEFF}'
    )
}

pub struct McpServer<B: Backend> {
    backend: Arc<B>,
    connection: u64,
    transport: &'static str,
    /// Frozen on the first `initialize` (or first tool call) so a client
    /// cannot rename itself mid-connection to spoof approval dialogs or logs.
    client: OnceLock<Client>,
}

impl<B: Backend> McpServer<B> {
    pub fn new(backend: Arc<B>, transport: &'static str) -> Self {
        Self {
            backend,
            connection: NEXT_CONNECTION.fetch_add(1, Ordering::Relaxed),
            transport,
            client: OnceLock::new(),
        }
    }

    pub fn connection(&self) -> u64 {
        self.connection
    }

    fn freeze_client(&self, context: &RequestContext<RoleServer>) -> Client {
        self.client
            .get_or_init(|| {
                let info = context.peer.peer_info();
                let client = Client {
                    connection: self.connection,
                    name: info
                        .as_ref()
                        .map(|i| sanitize_label(&i.client_info.name, 64, "unknown client"))
                        .unwrap_or_else(|| "unknown client".into()),
                    version: info
                        .as_ref()
                        .map(|i| sanitize_label(&i.client_info.version, 32, ""))
                        .unwrap_or_default(),
                    transport: self.transport,
                };
                self.backend.connected(&client);
                client
            })
            .clone()
    }
}

impl<B: Backend> Drop for McpServer<B> {
    fn drop(&mut self) {
        self.backend.disconnected(self.connection);
    }
}

fn text(s: impl Into<String>) -> CallToolResponse {
    CallToolResult::success(vec![ContentBlock::text(s)]).into()
}

fn tool_error(e: ToolError) -> CallToolResponse {
    CallToolResult::error(vec![ContentBlock::text(e.to_string())]).into()
}

fn arg_u64(args: &Map<String, Value>, key: &str) -> Result<Option<u64>, ToolError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .map(Some)
            .ok_or_else(|| ToolError::Invalid(format!("{key} must be a non-negative integer"))),
    }
}

fn arg_str<'a>(args: &'a Map<String, Value>, key: &str) -> Result<&'a str, ToolError> {
    args.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| ToolError::Invalid(format!("{key} is required and must be a string")))
}

fn session_arg(args: &Map<String, Value>) -> Result<u64, ToolError> {
    arg_u64(args, "session_id")?.ok_or_else(|| ToolError::Invalid("session_id is required".into()))
}

impl<B: Backend> ServerHandler for McpServer<B> {
    fn get_info(&self) -> InitializeResult {
        InitializeResult::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("hikariterm", env!("CARGO_PKG_VERSION")))
            .with_instructions(INSTRUCTIONS)
    }

    async fn initialize(
        &self,
        request: InitializeRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<InitializeResult, McpError> {
        if self.client.get().is_some() {
            return Err(McpError::invalid_request(
                "connection is already initialized",
                None,
            ));
        }
        context.peer.set_peer_info(request.clone());
        let result = self.negotiate_initialize(&request);
        self.freeze_client(&context);
        result
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, McpError> {
        Ok(ListToolsResult::with_all_items(tools::all()))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, McpError> {
        let client = self.freeze_client(&context);
        let args = request.arguments.clone().unwrap_or_default();
        let b = &self.backend;
        let result: Result<String, ToolError> = async {
            match request.name.as_ref() {
                "list_sessions" => {
                    let sessions = b.list_sessions(&client).await?;
                    serde_json::to_string_pretty(&sessions)
                        .map_err(|e| ToolError::Failed(e.to_string()))
                }
                "read_session" => {
                    let lines = arg_u64(&args, "lines")?
                        .unwrap_or(100)
                        .clamp(1, MAX_READ_LINES as u64) as usize;
                    b.read_session(&client, session_arg(&args)?, lines).await
                }
                "search_session" => {
                    let max = arg_u64(&args, "max_results")?.unwrap_or(50).clamp(1, 500) as usize;
                    b.search_session(
                        &client,
                        session_arg(&args)?,
                        arg_str(&args, "pattern")?,
                        max,
                    )
                    .await
                }
                "wait_for_output" => {
                    let lines = arg_u64(&args, "lines")?.unwrap_or(20).clamp(1, 500) as usize;
                    let timeout = arg_u64(&args, "timeout_seconds")?
                        .unwrap_or(30)
                        .clamp(1, 300);
                    b.wait_for_output(
                        &client,
                        session_arg(&args)?,
                        arg_str(&args, "pattern")?,
                        lines,
                        timeout,
                    )
                    .await
                }
                "send_input" => {
                    let enter = args
                        .get("press_enter")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    b.send_input(&client, session_arg(&args)?, arg_str(&args, "text")?, enter)
                        .await
                }
                other => Err(ToolError::Invalid(format!("unknown tool {other}"))),
            }
        }
        .await;
        Ok(match result {
            Ok(s) => text(s),
            Err(e) => tool_error(e),
        })
    }
}
