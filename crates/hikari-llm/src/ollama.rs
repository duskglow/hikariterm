//! Ollama's native chat API (newline-delimited JSON stream).

use serde_json::{json, Value};

use crate::error::api_error;
use crate::lines::for_each_line;
use crate::{http_client, ChatMessage, LlmError, ProviderConfig, StreamEvent};

pub(crate) fn request_body(cfg: &ProviderConfig, system: &str, messages: &[ChatMessage]) -> Value {
    let mut msgs = vec![json!({ "role": "system", "content": system })];
    msgs.extend(
        messages
            .iter()
            .map(|m| json!({ "role": m.role, "content": m.content })),
    );
    let mut body = json!({ "model": cfg.model, "stream": true, "messages": msgs });
    let mut options = serde_json::Map::new();
    if let Some(n) = cfg.max_tokens {
        options.insert("num_predict".into(), json!(n));
    }
    if let Some(n) = cfg.context_window {
        options.insert("num_ctx".into(), json!(n));
    }
    if !options.is_empty() {
        body["options"] = Value::Object(options);
    }
    body
}

fn authorize(req: reqwest::RequestBuilder, cfg: &ProviderConfig) -> reqwest::RequestBuilder {
    match cfg
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty())
    {
        Some(k) => req.bearer_auth(k),
        None => req,
    }
}

pub(crate) async fn chat(
    cfg: &ProviderConfig,
    system: &str,
    messages: &[ChatMessage],
    on_event: &mut (dyn FnMut(StreamEvent) + Send),
) -> Result<(), LlmError> {
    let base = cfg.validated_base()?;
    let req = http_client()
        .post(format!("{base}/api/chat"))
        .json(&request_body(cfg, system, messages));
    let resp = authorize(req, cfg)
        .send()
        .await
        .map_err(|e| LlmError::Network(format!("{}. Is Ollama running?", e.without_url())))?;
    if !resp.status().is_success() {
        return Err(api_error(resp).await);
    }
    on_event(StreamEvent::Model {
        model: cfg.model.clone(),
    });

    let mut thinking_sent = false;
    let mut done = None;
    for_each_line(resp, |line| {
        if line.trim().is_empty() {
            return Ok(true);
        }
        let v: Value = serde_json::from_str(line).map_err(|e| LlmError::Protocol(e.to_string()))?;
        if let Some(err) = v["error"].as_str() {
            return Err(LlmError::Api {
                status: 500,
                message: err.to_string(),
            });
        }
        if !thinking_sent
            && v.pointer("/message/thinking")
                .and_then(Value::as_str)
                .is_some_and(|t| !t.is_empty())
        {
            thinking_sent = true;
            on_event(StreamEvent::Thinking);
        }
        if let Some(t) = v.pointer("/message/content").and_then(Value::as_str) {
            if !t.is_empty() {
                on_event(StreamEvent::Text {
                    text: t.to_string(),
                });
            }
        }
        if v["done"].as_bool() == Some(true) {
            done = Some(StreamEvent::Done {
                stop_reason: v["done_reason"].as_str().map(str::to_string),
                input_tokens: v["prompt_eval_count"].as_u64(),
                output_tokens: v["eval_count"].as_u64(),
            });
            return Ok(false);
        }
        Ok(true)
    })
    .await?;
    let Some(done) = done else {
        return Err(LlmError::Protocol(
            "the Ollama response stream ended unexpectedly".into(),
        ));
    };
    on_event(done);
    Ok(())
}

pub(crate) async fn list_models(cfg: &ProviderConfig) -> Result<Vec<String>, LlmError> {
    let base = cfg.validated_base()?;
    let req = http_client()
        .get(format!("{base}/api/tags"))
        .timeout(std::time::Duration::from_secs(30));
    let resp = authorize(req, cfg)
        .send()
        .await
        .map_err(|e| LlmError::Network(format!("{}. Is Ollama running?", e.without_url())))?;
    if !resp.status().is_success() {
        return Err(api_error(resp).await);
    }
    let v = crate::error::read_bounded_json(resp, 4 * 1024 * 1024).await?;
    Ok(v["models"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|m| m["name"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default())
}
