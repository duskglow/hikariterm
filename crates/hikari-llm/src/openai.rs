//! OpenAI-compatible chat completions (streaming), used for OpenAI and for
//! local servers such as LM Studio, llama.cpp, vLLM and Ollama's /v1.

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
    if let Some(n) = cfg.max_tokens {
        body["max_tokens"] = json!(n);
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
        .post(format!("{base}/chat/completions"))
        .json(&request_body(cfg, system, messages));
    let resp = authorize(req, cfg).send().await?;
    if !resp.status().is_success() {
        return Err(api_error(resp).await);
    }

    let mut model_sent = false;
    let mut thinking_sent = false;
    let mut saw_event = false;
    let mut saw_done = false;
    let mut stop_reason = None;
    let mut usage = (None, None);
    for_each_line(resp, |line| {
        let Some(data) = line.strip_prefix("data:").map(str::trim) else {
            return Ok(true);
        };
        if data == "[DONE]" {
            saw_done = true;
            return Ok(false);
        }
        let Ok(v) = serde_json::from_str::<Value>(data) else {
            return Ok(true);
        };
        saw_event = true;
        if let Some(msg) = v.pointer("/error/message").and_then(Value::as_str) {
            return Err(LlmError::Api {
                status: 500,
                message: msg.to_string(),
            });
        }
        if !model_sent {
            if let Some(m) = v["model"].as_str() {
                model_sent = true;
                on_event(StreamEvent::Model {
                    model: m.to_string(),
                });
            }
        }
        let choice = &v["choices"][0];
        // Reasoning models on some servers stream their reasoning separately.
        if !thinking_sent
            && (choice
                .pointer("/delta/reasoning_content")
                .is_some_and(|r| r.as_str().is_some_and(|s| !s.is_empty()))
                || choice
                    .pointer("/delta/reasoning")
                    .is_some_and(|r| r.as_str().is_some_and(|s| !s.is_empty())))
        {
            thinking_sent = true;
            on_event(StreamEvent::Thinking);
        }
        if let Some(t) = choice.pointer("/delta/content").and_then(Value::as_str) {
            if !t.is_empty() {
                on_event(StreamEvent::Text {
                    text: t.to_string(),
                });
            }
        }
        if let Some(r) = choice["finish_reason"].as_str() {
            stop_reason = Some(r.to_string());
        }
        if let Some(u) = v.get("usage").filter(|u| !u.is_null()) {
            usage = (u["prompt_tokens"].as_u64(), u["completion_tokens"].as_u64());
        }
        Ok(true)
    })
    .await?;

    if !saw_event || (!saw_done && stop_reason.is_none()) {
        return Err(LlmError::Protocol(
            "the response stream ended unexpectedly".into(),
        ));
    }

    on_event(StreamEvent::Done {
        stop_reason,
        input_tokens: usage.0,
        output_tokens: usage.1,
    });
    Ok(())
}

pub(crate) async fn list_models(cfg: &ProviderConfig) -> Result<Vec<String>, LlmError> {
    let base = cfg.validated_base()?;
    let resp = authorize(
        http_client()
            .get(format!("{base}/models"))
            .timeout(std::time::Duration::from_secs(30)),
        cfg,
    )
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
