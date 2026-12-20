//! End-to-end: a real MCP client (rmcp's client side) talks to the server
//! over the actual local endpoint and over HTTP, against a fake backend.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use hikari_mcp::*;
use parking_lot::Mutex;
use rmcp::model::{CallToolRequestParams, CallToolResult, ContentBlock};
use rmcp::ServiceExt;
use serde_json::{json, Map, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_util::sync::CancellationToken;

#[derive(Default)]
struct Fake {
    log: Mutex<Vec<String>>,
    deny_reads: bool,
}

#[async_trait]
impl Backend for Fake {
    fn connected(&self, client: &Client) {
        self.log.lock().push(format!(
            "connected {} via {}",
            client.name, client.transport
        ));
    }
    fn disconnected(&self, connection: u64) {
        self.log.lock().push(format!("disconnected {connection}"));
    }
    async fn list_sessions(&self, _c: &Client) -> Result<Vec<SessionSummary>, ToolError> {
        Ok(vec![SessionSummary {
            id: 7,
            title: "web-01".into(),
            kind: "ssh".into(),
            alive: true,
        }])
    }
    async fn read_session(
        &self,
        _c: &Client,
        session: u64,
        lines: usize,
    ) -> Result<String, ToolError> {
        if self.deny_reads {
            return Err(ToolError::Denied("reading web-01".into()));
        }
        Ok(format!("session {session}, {lines} lines"))
    }
    async fn search_session(
        &self,
        _c: &Client,
        _s: u64,
        pattern: &str,
        max: usize,
    ) -> Result<String, ToolError> {
        Ok(format!("search {pattern} max {max}"))
    }
    async fn send_input(
        &self,
        _c: &Client,
        _s: u64,
        text: &str,
        enter: bool,
    ) -> Result<String, ToolError> {
        self.log
            .lock()
            .push(format!("typed {text:?} enter={enter}"));
        Err(ToolError::NotAllowed("Write access is off.".into()))
    }
    async fn wait_for_output(
        &self,
        _c: &Client,
        _s: u64,
        pattern: &str,
        lines: usize,
        t: u64,
    ) -> Result<String, ToolError> {
        Ok(format!("wait {pattern} {lines} {t}"))
    }
}

fn args(v: Value) -> Map<String, Value> {
    match v {
        Value::Object(m) => m,
        _ => unreachable!(),
    }
}

fn text_of(r: &CallToolResult) -> String {
    r.content
        .iter()
        .filter_map(|c| match c {
            ContentBlock::Text(t) => Some(t.text.clone()),
            _ => None,
        })
        .collect()
}

#[cfg(windows)]
async fn connect_local() -> tokio::net::windows::named_pipe::NamedPipeClient {
    for _ in 0..50 {
        if let Ok(c) = tokio::net::windows::named_pipe::ClientOptions::new().open(endpoint_name()) {
            return c;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("could not open {}", endpoint_name());
}

#[cfg(unix)]
async fn connect_local() -> tokio::net::UnixStream {
    for _ in 0..50 {
        if let Ok(c) = tokio::net::UnixStream::connect(endpoint_name()).await {
            return c;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("could not open {}", endpoint_name());
}

/// One test for the local endpoint: the pipe name is per user, so tests
/// sharing it must not run in parallel.
#[tokio::test(flavor = "multi_thread")]
async fn local_endpoint_tools_and_permissions() {
    let backend = Arc::new(Fake::default());
    let cancel = CancellationToken::new();
    let server = tokio::spawn(serve_local(backend.clone(), cancel.clone()));
    tokio::time::sleep(Duration::from_millis(200)).await;
    if server.is_finished() {
        let result = server.await.unwrap();
        panic!(
            "could not listen at {} ({result:?}); is HikariTerm running? Close it to run this test",
            endpoint_name()
        );
    }

    let stream = connect_local().await;
    let (r, w) = tokio::io::split(stream);
    let client = ().serve((r, w)).await.expect("handshake");

    let info = client.peer_info().expect("server info");
    assert_eq!(
        info.server_info.as_ref().map(|s| s.name.as_str()),
        Some("hikariterm")
    );
    assert!(info
        .instructions
        .as_deref()
        .unwrap_or_default()
        .contains("approves"));

    let tools: Vec<String> = client
        .list_tools(None)
        .await
        .unwrap()
        .tools
        .into_iter()
        .map(|t| t.name.into_owned())
        .collect();
    assert_eq!(
        tools,
        [
            "list_sessions",
            "read_session",
            "search_session",
            "wait_for_output",
            "send_input"
        ]
    );

    let r = client
        .call_tool(CallToolRequestParams::new("list_sessions"))
        .await
        .unwrap();
    assert!(text_of(&r).contains("\"title\": \"web-01\""));

    let r = client
        .call_tool(
            CallToolRequestParams::new("read_session")
                .with_arguments(args(json!({"session_id": 7, "lines": 5000}))),
        )
        .await
        .unwrap();
    assert_eq!(text_of(&r), "session 7, 2000 lines", "lines are capped");

    let r = client
        .call_tool(
            CallToolRequestParams::new("send_input").with_arguments(args(
                json!({"session_id": 7, "text": "ls", "press_enter": true}),
            )),
        )
        .await
        .unwrap();
    assert_eq!(r.is_error, Some(true));
    assert_eq!(text_of(&r), "Write access is off.");

    let r = client
        .call_tool(CallToolRequestParams::new("read_session").with_arguments(args(json!({}))))
        .await
        .unwrap();
    assert_eq!(
        r.is_error,
        Some(true),
        "missing session_id is a tool error the client can read"
    );

    client.cancel().await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    let log = backend.log.lock().clone();
    assert!(
        log.iter()
            .any(|l| l.starts_with("connected") && l.ends_with("via local")),
        "{log:?}"
    );
    assert!(log.iter().any(|l| l == "typed \"ls\" enter=true"));
    assert!(log.iter().any(|l| l.starts_with("disconnected")), "{log:?}");

    // A denial reaches the client as a readable tool error.
    cancel.cancel();
    let _ = server.await;
    let denying = Arc::new(Fake {
        deny_reads: true,
        ..Default::default()
    });
    let cancel = CancellationToken::new();
    let server = tokio::spawn(serve_local(denying, cancel.clone()));
    let (r, w) = tokio::io::split(connect_local().await);
    let client = match ().serve((r, w)).await {
        Ok(client) => client,
        Err(e) => {
            // Show why the server side went away, not just the broken pipe.
            tokio::time::sleep(Duration::from_millis(200)).await;
            let state = if server.is_finished() {
                format!("server stopped: {:?}", server.await)
            } else {
                "server still running".to_string()
            };
            panic!("restarted endpoint: {e:?} ({state})");
        }
    };
    let r = client
        .call_tool(
            CallToolRequestParams::new("read_session")
                .with_arguments(args(json!({"session_id": 7}))),
        )
        .await
        .unwrap();
    assert_eq!(r.is_error, Some(true));
    assert!(text_of(&r).starts_with("The user declined access"));
    client.cancel().await.unwrap();
    cancel.cancel();
    let _ = server.await;
}

async fn raw_http(
    port: u16,
    host: &str,
    auth: Option<&str>,
    origin: Option<&str>,
    body: &str,
) -> String {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .unwrap();
    let auth = auth
        .map(|a| format!("Authorization: {a}\r\n"))
        .unwrap_or_default();
    let origin = origin
        .map(|o| format!("Origin: {o}\r\n"))
        .unwrap_or_default();
    let req = format!(
        "POST /mcp HTTP/1.1\r\nHost: {host}\r\n{auth}{origin}Content-Type: application/json\r\nAccept: application/json, text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    s.write_all(req.as_bytes()).await.unwrap();
    let mut out = String::new();
    let _ = tokio::time::timeout(Duration::from_secs(5), s.read_to_string(&mut out)).await;
    out
}

#[tokio::test(flavor = "multi_thread")]
async fn http_requires_token_and_local_host() {
    let cancel = CancellationToken::new();
    assert!(
        serve_http(
            Arc::new(Fake::default()),
            HttpOptions {
                port: 0,
                token: "too-short".into(),
            },
            cancel.clone(),
        )
        .await
        .is_err(),
        "short HTTP bearer tokens must be rejected"
    );

    let token = "0123456789abcdef0123456789abcdef";
    let bearer = format!("Bearer {token}");
    let addr = serve_http(
        Arc::new(Fake::default()),
        HttpOptions {
            port: 0,
            token: token.into(),
        },
        cancel.clone(),
    )
    .await
    .unwrap();
    let port = addr.port();
    let init = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}"#;
    let host = format!("127.0.0.1:{port}");

    assert!(raw_http(port, &host, None, None, init)
        .await
        .starts_with("HTTP/1.1 401"));
    assert!(raw_http(port, &host, Some("Bearer wrong"), None, init)
        .await
        .starts_with("HTTP/1.1 401"));
    let rebinding = raw_http(port, "evil.example", Some(&bearer), None, init).await;
    assert!(
        !rebinding.starts_with("HTTP/1.1 200"),
        "foreign Host must be refused: {rebinding}"
    );
    let with_origin = raw_http(
        port,
        &host,
        Some(&bearer),
        Some("https://evil.example"),
        init,
    )
    .await;
    assert!(
        with_origin.starts_with("HTTP/1.1 403"),
        "Origin header must be refused: {with_origin}"
    );
    let ok = raw_http(port, &host, Some(&bearer), None, init).await;
    assert!(ok.starts_with("HTTP/1.1 200"), "{ok}");
    assert!(ok.contains("hikariterm"), "{ok}");
    cancel.cancel();
}
