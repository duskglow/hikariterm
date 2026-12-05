//! Tool definitions shown to MCP clients.

use std::sync::Arc;

use rmcp::model::{JsonObject, Tool};
use serde_json::{json, Value};

fn schema(v: Value) -> Arc<JsonObject> {
    match v {
        Value::Object(map) => Arc::new(map),
        _ => unreachable!("tool schemas are objects"),
    }
}

pub const MAX_READ_LINES: usize = 2000;

pub fn all() -> Vec<Tool> {
    vec![
        Tool::new(
            "list_sessions",
            "List the terminal sessions open in HikariTerm (id, title, local or SSH, running or not). \
             The user is asked to approve the first request from each connection.",
            schema(json!({ "type": "object", "properties": {}, "additionalProperties": false })),
        ),
        Tool::new(
            "read_session",
            "Read the most recent output of a terminal session as plain text, exactly as shown on \
             screen. The user must approve reading each session. Secrets may be masked as [REDACTED].",
            schema(json!({
                "type": "object",
                "properties": {
                    "session_id": { "type": "integer", "description": "From list_sessions." },
                    "lines": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": MAX_READ_LINES,
                        "description": "How many recent lines to return (default 100)."
                    }
                },
                "required": ["session_id"],
                "additionalProperties": false
            })),
        ),
        Tool::new(
            "search_session",
            "Find lines in a session's history that contain some text (case-insensitive). \
             Needs the same approval as read_session.",
            schema(json!({
                "type": "object",
                "properties": {
                    "session_id": { "type": "integer" },
                    "pattern": { "type": "string", "description": "Text to look for." },
                    "max_results": { "type": "integer", "minimum": 1, "maximum": 500, "description": "Default 50." }
                },
                "required": ["session_id", "pattern"],
                "additionalProperties": false
            })),
        ),
        Tool::new(
            "wait_for_output",
            "Wait until some text appears in the last lines of a session (for example a prompt or \
             'done'), up to a timeout. The echo of your own last send_input is ignored, so the \
             pattern may also appear in the command you typed. Needs read approval.",
            schema(json!({
                "type": "object",
                "properties": {
                    "session_id": { "type": "integer" },
                    "pattern": { "type": "string", "description": "Text to wait for (case-insensitive)." },
                    "lines": { "type": "integer", "minimum": 1, "maximum": 500, "description": "How many recent lines to check (default 20)." },
                    "timeout_seconds": { "type": "integer", "minimum": 1, "maximum": 300, "description": "Default 30." }
                },
                "required": ["session_id", "pattern"],
                "additionalProperties": false
            })),
        ),
        Tool::new(
            "send_input",
            "Type text into a terminal session, optionally pressing Enter. Off unless the user has \
             turned on write access in HikariTerm; even then they see the exact text and must \
             approve it. Prefer suggesting commands to the user over running them.",
            schema(json!({
                "type": "object",
                "properties": {
                    "session_id": { "type": "integer" },
                    "text": { "type": "string", "description": "Exactly what to type." },
                    "press_enter": { "type": "boolean", "description": "Press Enter after the text (default false)." }
                },
                "required": ["session_id", "text"],
                "additionalProperties": false
            })),
        ),
    ]
}
