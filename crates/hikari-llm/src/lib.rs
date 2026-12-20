//! LLM providers for HikariTerm's assistant: Anthropic's Claude API,
//! OpenAI-compatible servers (OpenAI, LM Studio, llama.cpp, OpenRouter,
//! Ollama's /v1, ...) and Ollama's native API. All three stream text through
//! the same [`chat`] call. Also [`redact`]: masking secrets before text
//! leaves the machine.
//!
//! The Claude API has no official Rust SDK, so it is called over raw HTTP.

mod anthropic;
mod error;
mod lines;
mod ollama;
mod openai;
pub mod redact;

use std::sync::OnceLock;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

pub use error::LlmError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProviderKind {
    Anthropic,
    /// Any server speaking OpenAI's chat completions API.
    OpenAi,
    Ollama,
}

impl ProviderKind {
    pub fn default_base_url(self) -> &'static str {
        match self {
            ProviderKind::Anthropic => "https://api.anthropic.com",
            ProviderKind::OpenAi => "https://api.openai.com/v1",
            ProviderKind::Ollama => "http://127.0.0.1:11434",
        }
    }
}

/// Everything needed to call one provider.
#[derive(Debug, Clone)]
pub struct ProviderConfig {
    pub kind: ProviderKind,
    /// Empty means [`ProviderKind::default_base_url`].
    pub base_url: String,
    pub model: String,
    pub api_key: Option<String>,
    /// Claude only: "low" | "medium" | "high" | "xhigh" | "max".
    pub effort: Option<String>,
    pub max_tokens: Option<u32>,
    /// Ollama only: context window in tokens (`num_ctx`). Ollama's default
    /// is small and it silently drops what doesn't fit, so callers sending a
    /// long prompt set this. `None` keeps the model's default.
    pub context_window: Option<u32>,
    /// Affirmative opt-in to allow unencrypted `http://` for a non-loopback
    /// address (e.g. a LAN llama.cpp server without TLS).
    pub allow_insecure_http: bool,
}

impl ProviderConfig {
    pub fn base(&self) -> String {
        let b = if self.base_url.trim().is_empty() {
            self.kind.default_base_url()
        } else {
            self.base_url.trim()
        };
        b.trim_end_matches('/').to_string()
    }

    /// Validates the provider base URL: rejects embedded credentials/query/fragment
    /// and requires HTTPS for non-local endpoints.
    pub fn validated_base(&self) -> Result<String, LlmError> {
        let base = self.base();
        let parsed = url::Url::parse(&base)
            .map_err(|_| LlmError::Config(format!("invalid provider address: {base}")))?;
        if !parsed.username().is_empty()
            || parsed.password().is_some()
            || parsed.query().is_some()
            || parsed.fragment().is_some()
        {
            return Err(LlmError::Config(
                "provider address must not contain embedded credentials, query parameters, or fragments"
                    .into(),
            ));
        }
        let local = url_is_local(&parsed);
        match parsed.scheme() {
            "https" => Ok(base),
            "http" if local || self.allow_insecure_http => Ok(base),
            "http" => Err(LlmError::Config(
                "remote AI providers require https:// by default (enable “Allow unencrypted HTTP” on this provider for a LAN server without TLS)"
                    .into(),
            )),
            other => Err(LlmError::Config(format!(
                "unsupported provider URL scheme “{other}”"
            ))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Assistant,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: Role,
    pub content: String,
}

/// What a streaming reply produces, in order.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum StreamEvent {
    /// The model that is answering (may change once if a fallback happens).
    Model {
        model: String,
    },
    /// The model is reasoning before answering; sent once per reply.
    Thinking,
    Text {
        text: String,
    },
    /// Claude declined and the request continued on another model.
    Fallback {
        from: String,
        to: String,
    },
    /// The model declined to answer.
    Refusal {
        category: Option<String>,
        explanation: Option<String>,
    },
    Done {
        stop_reason: Option<String>,
        input_tokens: Option<u64>,
        output_tokens: Option<u64>,
    },
}

/// Shared HTTP client. TLS uses rustls with the ring provider and the
/// operating system's certificate store.
pub fn http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        // ring keeps the build free of NASM/CMake (aws-lc needs them on
        // Windows). rustls deprecates it only because it has no post-quantum
        // key exchange; connections still use X25519 TLS 1.3. Switch to
        // aws-lc-rs once the build machines have NASM.
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(60))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!("HikariTerm/", env!("CARGO_PKG_VERSION")))
            .build()
            .expect("HTTP client")
    })
}

/// Streams a reply to `messages`. `on_event` is called for each event; the
/// call returns when the reply is complete, fails, or `cancel` fires.
pub async fn chat(
    cfg: &ProviderConfig,
    system: &str,
    messages: &[ChatMessage],
    cancel: &CancellationToken,
    on_event: &mut (dyn FnMut(StreamEvent) + Send),
) -> Result<(), LlmError> {
    if cfg.model.trim().is_empty() {
        return Err(LlmError::Config("no model is set for this provider".into()));
    }
    let run = async {
        match cfg.kind {
            ProviderKind::Anthropic => anthropic::chat(cfg, system, messages, on_event).await,
            ProviderKind::OpenAi => openai::chat(cfg, system, messages, on_event).await,
            ProviderKind::Ollama => ollama::chat(cfg, system, messages, on_event).await,
        }
    };
    tokio::select! {
        r = run => r,
        _ = cancel.cancelled() => Err(LlmError::Cancelled),
    }
}

/// Models the provider offers, for the settings picker.
pub async fn list_models(cfg: &ProviderConfig) -> Result<Vec<String>, LlmError> {
    let mut models = match cfg.kind {
        ProviderKind::Anthropic => anthropic::list_models(cfg).await?,
        ProviderKind::OpenAi => openai::list_models(cfg).await?,
        ProviderKind::Ollama => ollama::list_models(cfg).await?,
    };
    models.sort();
    models.dedup();
    Ok(models)
}

fn url_is_local(u: &url::Url) -> bool {
    match u.host() {
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        Some(url::Host::Domain(d)) => {
            let d = d.to_ascii_lowercase();
            d == "localhost" || d.ends_with(".localhost")
        }
        None => false,
    }
}

/// True when the provider's address is this machine, so text sent to it
/// never leaves the computer.
pub fn is_local(cfg: &ProviderConfig) -> bool {
    url::Url::parse(&cfg.base())
        .ok()
        .is_some_and(|u| url_is_local(&u))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(kind: ProviderKind, base: &str) -> ProviderConfig {
        ProviderConfig {
            kind,
            base_url: base.into(),
            model: "m".into(),
            api_key: None,
            effort: None,
            max_tokens: None,
            context_window: None,
            allow_insecure_http: false,
        }
    }

    #[test]
    fn locality() {
        assert!(is_local(&cfg(ProviderKind::Ollama, "")));
        assert!(is_local(&cfg(
            ProviderKind::OpenAi,
            "http://localhost:1234/v1"
        )));
        assert!(is_local(&cfg(ProviderKind::OpenAi, "http://[::1]:8080/v1")));
        assert!(!is_local(&cfg(ProviderKind::Anthropic, "")));
        assert!(!is_local(&cfg(
            ProviderKind::Ollama,
            "http://gpu-box:11434"
        )));
        assert!(!is_local(&cfg(
            ProviderKind::OpenAi,
            "https://127.evil.com/v1"
        )));
        assert!(cfg(ProviderKind::OpenAi, "http://api.example.com/v1")
            .validated_base()
            .is_err());
        assert!(
            cfg(ProviderKind::OpenAi, "https://user:pass@api.example.com/v1")
                .validated_base()
                .is_err()
        );
        assert!(cfg(ProviderKind::OpenAi, "http://127.0.0.1:1234/v1")
            .validated_base()
            .is_ok());
        let mut lan = cfg(ProviderKind::OpenAi, "http://192.168.1.50:8080/v1");
        assert!(lan.validated_base().is_err());
        assert!(!is_local(&lan));
        lan.allow_insecure_http = true;
        assert!(lan.validated_base().is_ok());
        assert!(!is_local(&lan));
        let mut bad_creds = cfg(
            ProviderKind::OpenAi,
            "http://user:pass@192.168.1.50:8080/v1",
        );
        bad_creds.allow_insecure_http = true;
        assert!(bad_creds.validated_base().is_err());
    }

    #[test]
    fn base_url_defaults_and_trims() {
        assert_eq!(
            cfg(ProviderKind::Anthropic, "").base(),
            "https://api.anthropic.com"
        );
        assert_eq!(
            cfg(ProviderKind::OpenAi, "http://x/v1/ ").base(),
            "http://x/v1"
        );
    }
}
