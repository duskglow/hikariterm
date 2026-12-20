//! Claude API (Messages API, streaming) over raw HTTP.

use serde_json::{json, Value};

use crate::error::api_error;
use crate::lines::for_each_line;
use crate::{http_client, ChatMessage, LlmError, ProviderConfig, StreamEvent};

const API_VERSION: &str = "2026-10-21";
const FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";
/// Streaming leaves room for long answers without request timeouts.
const DEFAULT_MAX_TOKENS: u32 = 64_000;

/// Models that accept server-side refusal fallbacks. On these a declined
/// request is retried on a model Anthropic picks for the decline category
/// instead of simply stopping.
fn supports_fallbacks(model: &str) -> bool {
    matches!(
        model,
        "claude-fable-5-2"
            | "claude-fable-5-1"
            | "claude-opus-5-5"
            | "claude-opus-5"
            | "claude-sonnet-5-5"
    )
}

fn api_key(cfg: &ProviderConfig) -> Result<&str, LlmError> {
    cfg.api_key
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .ok_or_else(|| {
            LlmError::Config(
                "no Anthropic API key is set; add one in Settings › AI assistant".into(),
            )
        })
}

pub(crate) fn request_body(cfg: &ProviderConfig, system: &str, messages: &[ChatMessage]) -> Value {
    let mut body = json!({
        "model": cfg.model,
        "max_tokens": cfg.max_tokens.unwrap_or(DEFAULT_MAX_TOKENS),
        "stream": true,
        // Caches the system prompt and conversation so follow-ups are cheaper.
        "cache_control": { "type": "ephemeral" },
        "system": system,
        "messages": messages,
    });
    if let Some(effort) = cfg.effort.as_deref().filter(|e| !e.is_empty()) {
        body["output_config"] = json!({ "effort": effort });
    }
    if supports_fallbacks(&cfg.model) {
        body["fallbacks"] = json!("default");
    }
    body
}

pub(crate) async fn chat(
    cfg: &ProviderConfig,
    system: &str,
    messages: &[ChatMessage],
    on_event: &mut (dyn FnMut(StreamEvent) + Send),
) -> Result<(), LlmError> {
    let key = api_key(cfg)?;
    let base = cfg.validated_base()?;
    let mut req = http_client()
        .post(format!("{base}/v1/messages"))
        .header("x-api-key", key)
        .header("anthropic-version", API_VERSION)
        .json(&request_body(cfg, system, messages));
    if supports_fallbacks(&cfg.model) {
        req = req.header("anthropic-beta", FALLBACK_BETA);
    }
    let resp = req.send().await?;
    if !resp.status().is_success() {
        return Err(api_error(resp).await);
    }

    let mut thinking_sent = false;
    let mut saw_event = false;
    let mut saw_stop = false;
    let mut stop_reason: Option<String> = None;
    let mut stop_details: Option<Value> = None;
    let mut input_tokens = None;
    let mut output_tokens = None;
    let mut failure: Option<LlmError> = None;

    for_each_line(resp, |line| {
        let Some(data) = line.strip_prefix("data:") else {
            return Ok(true);
        };
        let Ok(v) = serde_json::from_str::<Value>(data.trim()) else {
            return Ok(true);
        };
        saw_event = true;
        match v["type"].as_str().unwrap_or_default() {
            "message_start" => {
                if let Some(m) = v.pointer("/message/model").and_then(Value::as_str) {
                    on_event(StreamEvent::Model {
                        model: m.to_string(),
                    });
                }
                input_tokens = v
                    .pointer("/message/usage/input_tokens")
                    .and_then(Value::as_u64);
            }
            "content_block_start" => {
                let block = &v["content_block"];
                match block["type"].as_str() {
                    // A server-side fallback: the declined model and the one continuing.
                    Some("fallback") => {
                        let from = block
                            .pointer("/from/model")
                            .and_then(Value::as_str)
                            .unwrap_or_default();
                        let to = block
                            .pointer("/to/model")
                            .and_then(Value::as_str)
                            .unwrap_or_default();
                        on_event(StreamEvent::Fallback {
                            from: from.into(),
                            to: to.into(),
                        });
                        if !to.is_empty() {
                            on_event(StreamEvent::Model { model: to.into() });
                        }
                    }
                    Some("thinking") | Some("redacted_thinking") if !thinking_sent => {
                        thinking_sent = true;
                        on_event(StreamEvent::Thinking);
                    }
                    _ => {}
                }
            }
            "content_block_delta" => {
                if v.pointer("/delta/type").and_then(Value::as_str) == Some("text_delta") {
                    if let Some(t) = v.pointer("/delta/text").and_then(Value::as_str) {
                        on_event(StreamEvent::Text {
                            text: t.to_string(),
                        });
                    }
                }
            }
            "message_delta" => {
                if let Some(r) = v.pointer("/delta/stop_reason").and_then(Value::as_str) {
                    stop_reason = Some(r.to_string());
                }
                if let Some(d) = v.pointer("/delta/stop_details").filter(|d| !d.is_null()) {
                    stop_details = Some(d.clone());
                }
                if let Some(n) = v.pointer("/usage/output_tokens").and_then(Value::as_u64) {
                    output_tokens = Some(n);
                }
            }
            "error" => {
                let message = v
                    .pointer("/error/message")
                    .and_then(Value::as_str)
                    .unwrap_or("stream error");
                let kind = v
                    .pointer("/error/type")
                    .and_then(Value::as_str)
                    .unwrap_or("error");
                failure = Some(LlmError::Api {
                    status: if kind == "overloaded_error" { 529 } else { 500 },
                    message: message.to_string(),
                });
                return Ok(false);
            }
            "message_stop" => {
                saw_stop = true;
                return Ok(false);
            }
            _ => {}
        }
        Ok(true)
    })
    .await?;

    if let Some(e) = failure {
        return Err(e);
    }
    if !saw_event || (!saw_stop && stop_reason.is_none()) {
        return Err(LlmError::Protocol(
            "the response stream ended unexpectedly".into(),
        ));
    }
    // Branch on stop_reason before treating the reply as an answer.
    if stop_reason.as_deref() == Some("refusal") {
        let d = stop_details.unwrap_or(Value::Null);
        on_event(StreamEvent::Refusal {
            category: d["category"].as_str().map(str::to_string),
            explanation: d["explanation"].as_str().map(str::to_string),
        });
    }
    on_event(StreamEvent::Done {
        stop_reason,
        input_tokens,
        output_tokens,
    });
    Ok(())
}

pub(crate) async fn list_models(cfg: &ProviderConfig) -> Result<Vec<String>, LlmError> {
    let base = cfg.validated_base()?;
    let resp = http_client()
        .get(format!("{base}/v1/models?limit=100"))
        .header("x-api-key", api_key(cfg)?)
        .header("anthropic-version", API_VERSION)
        .timeout(std::time::Duration::from_secs(30))
        .send()
        .await?;
    if !resp.status().is_success() {
        return Err(api_error(resp).await);
    }
    let v = crate::error::read_bounded_json(resp, 4 * 1024 * 1024).await?;
    Ok(v["data"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|m| m["id"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default())
}
