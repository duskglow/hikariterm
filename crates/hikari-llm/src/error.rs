use futures_util::StreamExt;
use thiserror::Error;

const MAX_ERROR_BODY_BYTES: usize = 64 * 1024;

#[derive(Debug, Error)]
pub enum LlmError {
    #[error("{0}")]
    Config(String),
    #[error("could not reach the provider: {0}")]
    Network(String),
    /// The provider answered with an error status.
    #[error("{message} (HTTP {status})")]
    Api { status: u16, message: String },
    #[error("unexpected response from the provider: {0}")]
    Protocol(String),
    #[error("cancelled")]
    Cancelled,
}

impl From<reqwest::Error> for LlmError {
    fn from(e: reqwest::Error) -> Self {
        LlmError::Network(e.without_url().to_string())
    }
}

pub(crate) async fn read_bounded_bytes(
    resp: reqwest::Response,
    max_bytes: usize,
) -> Result<Vec<u8>, LlmError> {
    let mut stream = resp.bytes_stream();
    let mut out = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        if out.len().saturating_add(chunk.len()) > max_bytes {
            return Err(LlmError::Protocol(
                "provider response exceeded maximum allowed size".into(),
            ));
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

pub(crate) async fn read_bounded_json(
    resp: reqwest::Response,
    max_bytes: usize,
) -> Result<serde_json::Value, LlmError> {
    let bytes = read_bounded_bytes(resp, max_bytes).await?;
    serde_json::from_slice(&bytes).map_err(|e| LlmError::Protocol(e.to_string()))
}

/// Turns an error response into a readable message, using the provider's
/// JSON error body when there is one.
pub(crate) async fn api_error(resp: reqwest::Response) -> LlmError {
    let status = resp.status().as_u16();
    let mut stream = resp.bytes_stream();
    let mut raw = Vec::new();
    while let Some(Ok(chunk)) = stream.next().await {
        let take = (MAX_ERROR_BODY_BYTES - raw.len()).min(chunk.len());
        raw.extend_from_slice(&chunk[..take]);
        if raw.len() >= MAX_ERROR_BODY_BYTES {
            break;
        }
    }
    let body = String::from_utf8_lossy(&raw);
    let message = serde_json::from_str::<serde_json::Value>(&body)
        .ok()
        .and_then(|v| {
            // Anthropic and OpenAI: {"error": {"message": ...}}; Ollama: {"error": "..."}
            v.pointer("/error/message")
                .or_else(|| v.get("error"))
                .and_then(|m| m.as_str().map(str::to_string))
        })
        .unwrap_or_else(|| {
            let t = body.trim();
            if t.is_empty() {
                "the provider returned an error".to_string()
            } else {
                t.chars().take(300).collect()
            }
        });
    let hint = match status {
        401 | 403 => " Check the API key in Settings › AI assistant.",
        404 => " Check the address and model name.",
        429 => " The provider is rate limiting requests; try again shortly.",
        _ => "",
    };
    LlmError::Api {
        status,
        message: format!("{message}{hint}"),
    }
}
