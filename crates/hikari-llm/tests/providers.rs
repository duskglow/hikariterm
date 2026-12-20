//! Provider tests against a local mock HTTP server: what each provider sends,
//! and how each streaming format is parsed.

use std::time::Duration;

use hikari_llm::*;
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

/// A captured request.
struct Captured {
    head: String,
    body: Value,
}

impl Captured {
    fn header(&self, name: &str) -> Option<String> {
        self.head.lines().find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.trim()
                .eq_ignore_ascii_case(name)
                .then(|| v.trim().to_string())
        })
    }
}

/// Serves one request with `status` and `body`, optionally holding the
/// connection open afterwards. Returns the base URL and the captured request.
async fn serve(
    status: u16,
    content_type: &str,
    body: String,
    hold: bool,
) -> (String, oneshot::Receiver<Captured>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let (tx, rx) = oneshot::channel();
    let content_type = content_type.to_string();
    tokio::spawn(async move {
        let (mut sock, _) = listener.accept().await.unwrap();
        let mut buf = Vec::new();
        let mut tmp = [0u8; 4096];
        let (head, body_start) = loop {
            let n = sock.read(&mut tmp).await.unwrap();
            buf.extend_from_slice(&tmp[..n]);
            if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                break (String::from_utf8_lossy(&buf[..i]).into_owned(), i + 4);
            }
        };
        let len: usize = head
            .lines()
            .find_map(|l| {
                l.to_ascii_lowercase()
                    .strip_prefix("content-length:")
                    .map(|v| v.trim().parse().unwrap())
            })
            .unwrap_or(0);
        while buf.len() < body_start + len {
            let n = sock.read(&mut tmp).await.unwrap();
            buf.extend_from_slice(&tmp[..n]);
        }
        let req_body =
            serde_json::from_slice(&buf[body_start..body_start + len]).unwrap_or(Value::Null);
        let _ = tx.send(Captured {
            head,
            body: req_body,
        });
        let reply = format!("HTTP/1.1 {status} X\r\nContent-Type: {content_type}\r\nConnection: close\r\n\r\n{body}");
        sock.write_all(reply.as_bytes()).await.unwrap();
        if hold {
            tokio::time::sleep(Duration::from_secs(30)).await;
        }
    });
    (base, rx)
}

fn sse(events: &[(&str, Value)]) -> String {
    events
        .iter()
        .map(|(e, d)| format!("event: {e}\ndata: {d}\n\n"))
        .collect()
}

fn cfg(kind: ProviderKind, base: &str, model: &str) -> ProviderConfig {
    ProviderConfig {
        kind,
        base_url: base.into(),
        model: model.into(),
        api_key: Some("test-key".into()),
        effort: None,
        max_tokens: None,
        context_window: None,
        allow_insecure_http: false,
    }
}

async fn run(cfg: &ProviderConfig) -> (Result<(), LlmError>, Vec<StreamEvent>) {
    let mut events = Vec::new();
    let msgs = [ChatMessage {
        role: Role::User,
        content: "What does this error mean?".into(),
    }];
    let r = chat(
        cfg,
        "You are a terminal assistant.",
        &msgs,
        &CancellationToken::new(),
        &mut |e| events.push(e),
    )
    .await;
    (r, events)
}

fn text(events: &[StreamEvent]) -> String {
    events
        .iter()
        .filter_map(|e| match e {
            StreamEvent::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn anthropic_request_shape_and_stream() {
    let body = sse(&[
        (
            "message_start",
            serde_json::json!({"type":"message_start","message":{"model":"claude-opus-5-5","usage":{"input_tokens":42}}}),
        ),
        (
            "content_block_start",
            serde_json::json!({"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}),
        ),
        (
            "content_block_start",
            serde_json::json!({"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}),
        ),
        (
            "content_block_delta",
            serde_json::json!({"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"It means "}}),
        ),
        (
            "content_block_delta",
            serde_json::json!({"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"the port is in use."}}),
        ),
        (
            "message_delta",
            serde_json::json!({"type":"message_delta","delta":{"stop_reason":"end_turn","stop_details":null},"usage":{"output_tokens":9}}),
        ),
        ("message_stop", serde_json::json!({"type":"message_stop"})),
    ]);
    let (base, req) = serve(200, "text/event-stream", body, false).await;
    let mut c = cfg(ProviderKind::Anthropic, &base, "claude-opus-5-5");
    c.effort = Some("low".into());
    let (r, events) = run(&c).await;
    r.unwrap();

    assert_eq!(text(&events), "It means the port is in use.");
    assert_eq!(
        events[0],
        StreamEvent::Model {
            model: "claude-opus-5-5".into()
        }
    );
    assert!(events.contains(&StreamEvent::Thinking));
    assert_eq!(
        events.last(),
        Some(&StreamEvent::Done {
            stop_reason: Some("end_turn".into()),
            input_tokens: Some(42),
            output_tokens: Some(9)
        })
    );

    let req = req.await.unwrap();
    assert!(req.head.starts_with("POST /v1/messages "));
    assert_eq!(req.header("x-api-key").as_deref(), Some("test-key"));
    assert_eq!(
        req.header("anthropic-version").as_deref(),
        Some("2026-10-21")
    );
    assert_eq!(
        req.header("anthropic-beta").as_deref(),
        Some("server-side-fallback-2026-07-01")
    );
    let b = &req.body;
    assert_eq!(b["model"], "claude-opus-5-5");
    assert_eq!(b["stream"], true);
    assert_eq!(b["max_tokens"], 64000);
    assert_eq!(b["fallbacks"], "default");
    assert_eq!(b["output_config"]["effort"], "low");
    assert_eq!(b["cache_control"]["type"], "ephemeral");
    assert_eq!(b["system"], "You are a terminal assistant.");
    assert!(
        b.get("thinking").is_none(),
        "Opus 5.5 thinks adaptively by default"
    );
    assert_eq!(b["messages"][0]["role"], "user");
}

#[tokio::test]
async fn anthropic_without_fallback_support_sends_neither_beta_nor_fallbacks() {
    let body = sse(&[("message_stop", serde_json::json!({"type":"message_stop"}))]);
    let (base, req) = serve(200, "text/event-stream", body, false).await;
    run(&cfg(ProviderKind::Anthropic, &base, "claude-haiku-5-5"))
        .await
        .0
        .unwrap();
    let req = req.await.unwrap();
    assert_eq!(req.header("anthropic-beta"), None);
    assert!(req.body.get("fallbacks").is_none());
    assert!(req.body.get("output_config").is_none());
}

#[tokio::test]
async fn anthropic_fallback_and_refusal() {
    let body = sse(&[
        (
            "message_start",
            serde_json::json!({"type":"message_start","message":{"model":"claude-opus-5-5"}}),
        ),
        (
            "content_block_start",
            serde_json::json!({"type":"content_block_start","index":0,"content_block":{"type":"fallback","from":{"model":"claude-opus-5-5"},"to":{"model":"claude-opus-5"}}}),
        ),
        (
            "message_delta",
            serde_json::json!({"type":"message_delta","delta":{"stop_reason":"refusal","stop_details":{"type":"refusal","category":"cyber","explanation":"Declined."}}}),
        ),
        ("message_stop", serde_json::json!({"type":"message_stop"})),
    ]);
    let (base, _req) = serve(200, "text/event-stream", body, false).await;
    let (r, events) = run(&cfg(ProviderKind::Anthropic, &base, "claude-opus-5-5")).await;
    r.unwrap();
    assert!(events.contains(&StreamEvent::Fallback {
        from: "claude-opus-5-5".into(),
        to: "claude-opus-5".into()
    }));
    assert!(events.contains(&StreamEvent::Model {
        model: "claude-opus-5".into()
    }));
    assert!(events.contains(&StreamEvent::Refusal {
        category: Some("cyber".into()),
        explanation: Some("Declined.".into())
    }));
}

#[tokio::test]
async fn anthropic_http_error_is_readable() {
    let body =
        r#"{"type":"error","error":{"type":"authentication_error","message":"invalid x-api-key"}}"#
            .to_string();
    let (base, _req) = serve(401, "application/json", body, false).await;
    let (r, _) = run(&cfg(ProviderKind::Anthropic, &base, "claude-opus-5-5")).await;
    match r {
        Err(LlmError::Api {
            status: 401,
            message,
        }) => assert!(message.starts_with("invalid x-api-key"), "{message}"),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn anthropic_requires_a_key() {
    let mut c = cfg(
        ProviderKind::Anthropic,
        "http://127.0.0.1:9",
        "claude-opus-5-5",
    );
    c.api_key = None;
    assert!(matches!(run(&c).await.0, Err(LlmError::Config(_))));
}

#[tokio::test]
async fn openai_compatible_stream() {
    let chunks = [
        serde_json::json!({"model":"gpt-test","choices":[{"delta":{"role":"assistant"}}]}),
        serde_json::json!({"model":"gpt-test","choices":[{"delta":{"content":"Use "}}]}),
        serde_json::json!({"model":"gpt-test","choices":[{"delta":{"content":"lsof -i :8080"},"finish_reason":"stop"}]}),
    ];
    let mut body: String = chunks.iter().map(|c| format!("data: {c}\n\n")).collect();
    body.push_str("data: [DONE]\n\n");
    let (base, req) = serve(200, "text/event-stream", body, false).await;
    let (r, events) = run(&cfg(
        ProviderKind::OpenAi,
        &format!("{base}/v1"),
        "gpt-test",
    ))
    .await;
    r.unwrap();
    assert_eq!(text(&events), "Use lsof -i :8080");
    assert!(
        matches!(events.last(), Some(StreamEvent::Done { stop_reason: Some(s), .. }) if s == "stop")
    );
    let req = req.await.unwrap();
    assert!(req.head.starts_with("POST /v1/chat/completions "));
    assert_eq!(
        req.header("authorization").as_deref(),
        Some("Bearer test-key")
    );
    assert_eq!(req.body["messages"][0]["role"], "system");
    assert_eq!(req.body["messages"][1]["role"], "user");
}

#[tokio::test]
async fn ollama_ndjson_stream() {
    let lines = [
        serde_json::json!({"message":{"role":"assistant","content":"It "},"done":false}),
        serde_json::json!({"message":{"role":"assistant","content":"failed."},"done":false}),
        serde_json::json!({"message":{"role":"assistant","content":""},"done":true,"done_reason":"stop","prompt_eval_count":30,"eval_count":4}),
    ];
    let body: String = lines.iter().map(|l| format!("{l}\n")).collect();
    let (base, req) = serve(200, "application/x-ndjson", body, false).await;
    let (r, events) = run(&cfg(ProviderKind::Ollama, &base, "llama3.1:8b")).await;
    r.unwrap();
    assert_eq!(text(&events), "It failed.");
    assert_eq!(
        events.last(),
        Some(&StreamEvent::Done {
            stop_reason: Some("stop".into()),
            input_tokens: Some(30),
            output_tokens: Some(4)
        })
    );
    let req = req.await.unwrap();
    assert!(req.head.starts_with("POST /api/chat "));
    assert_eq!(req.body["stream"], true);
    assert!(req.body.get("options").is_none());
}

#[tokio::test]
async fn ollama_sends_context_window_and_max_tokens() {
    let done = serde_json::json!({"message":{"content":"ok"},"done":true});
    let (base, req) = serve(200, "application/x-ndjson", format!("{done}\n"), false).await;
    let mut c = cfg(ProviderKind::Ollama, &base, "m");
    c.context_window = Some(8192);
    c.max_tokens = Some(500);
    run(&c).await.0.unwrap();
    let req = req.await.unwrap();
    assert_eq!(req.body["options"]["num_ctx"], 8192);
    assert_eq!(req.body["options"]["num_predict"], 500);
}

#[tokio::test]
async fn cancel_stops_a_stream() {
    let first = serde_json::json!({"message":{"content":"partial"},"done":false});
    let (base, _req) = serve(200, "application/x-ndjson", format!("{first}\n"), true).await;
    let c = cfg(ProviderKind::Ollama, &base, "m");
    let cancel = CancellationToken::new();
    let canceller = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(300)).await;
        canceller.cancel();
    });
    let mut got = Vec::new();
    let msgs = [ChatMessage {
        role: Role::User,
        content: "hi".into(),
    }];
    let r = tokio::time::timeout(
        Duration::from_secs(5),
        chat(&c, "s", &msgs, &cancel, &mut |e| got.push(e)),
    )
    .await;
    assert!(matches!(r, Ok(Err(LlmError::Cancelled))));
    assert_eq!(text(&got), "partial");
}
