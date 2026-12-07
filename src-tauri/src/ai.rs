//! AI assistant commands: streaming answers about terminal text, model
//! lists for the settings page, and API keys in the OS credential store.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use hikari_config::AiProvider;
use hikari_llm::{redact, ChatMessage, LlmError, ProviderConfig, ProviderKind, StreamEvent};
use hikari_ssh::secrets;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};
use tokio_util::sync::CancellationToken;

use crate::AppState;

type CmdResult<T> = Result<T, String>;

/// Stable instructions, so the prompt prefix stays cacheable; everything
/// that varies (the session, the selection) goes in the user message.
const SYSTEM_PROMPT: &str = "You are the assistant built into HikariTerm, a terminal application. \
The user selects text in a terminal session (command output, errors, logs, prompts) and asks about it.

- Answer the question directly first, in a few sentences. Add detail only when it helps.
- When you suggest commands, put each in its own fenced code block tagged with the shell \
(bash, sh, zsh, powershell, cmd). The user can insert a block into the terminal with one click; \
it only runs when they press Enter, so keep each block to one command or a short sequence they can review.
- Prefer commands that inspect over commands that change things. Say plainly when a command \
deletes data, needs root or administrator rights, or restarts a service.
- Text may contain [REDACTED] where secrets were removed before sending. Don't ask for them.
- If the text isn't enough to be sure, say what extra output would settle it.";

#[derive(Default)]
pub struct AiRequests {
    next: AtomicU64,
    cancels: Mutex<HashMap<u64, CancellationToken>>,
}

fn key_id(provider_id: &str) -> String {
    format!("ai-key:{provider_id}")
}

fn kind(p: &AiProvider) -> CmdResult<ProviderKind> {
    match p.kind.as_str() {
        "anthropic" => Ok(ProviderKind::Anthropic),
        "openai" => Ok(ProviderKind::OpenAi),
        "ollama" => Ok(ProviderKind::Ollama),
        other => Err(format!("unknown provider type “{other}”")),
    }
}

fn provider_config(p: &AiProvider) -> CmdResult<ProviderConfig> {
    Ok(ProviderConfig {
        kind: kind(p)?,
        base_url: p.base_url.clone(),
        model: p.model.clone(),
        api_key: secrets::get(&key_id(&p.id)),
        effort: p.effort.clone().filter(|e| !e.is_empty()),
        max_tokens: p.max_tokens,
    })
}

/// Events streamed to the assistant panel: the provider's own events plus a
/// few from the app.
#[derive(Clone, Serialize)]
#[serde(untagged)]
pub enum AiEvent {
    Stream(StreamEvent),
    App(AppEvent),
}

#[derive(Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum AppEvent {
    /// Where the request is going, shown in the panel.
    Started {
        provider: String,
        model: String,
        local: bool,
    },
    /// Secrets masked before sending.
    Redacted {
        count: usize,
    },
    Error {
        message: String,
    },
    Cancelled,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AskRequest {
    /// Provider to use; `None` means the default provider.
    pub provider_id: Option<String>,
    /// The whole conversation so far, ending with the new user message.
    pub messages: Vec<ChatMessage>,
}

/// Starts an answer and returns its id; events arrive on `on_event`.
#[tauri::command]
pub fn ai_ask(
    app: AppHandle,
    state: State<'_, AppState>,
    request: AskRequest,
    on_event: Channel<AiEvent>,
) -> CmdResult<u64> {
    let (provider, redact_cloud, redact_local) = {
        let config = state.config.lock();
        let ai = &config.ai;
        let id = request
            .provider_id
            .filter(|id| ai.providers.iter().any(|p| &p.id == id))
            .unwrap_or_else(|| ai.default_provider.clone());
        let provider = ai
            .providers
            .iter()
            .find(|p| p.id == id)
            .or_else(|| ai.providers.first())
            .cloned()
            .ok_or("No AI provider is set up yet. Add one in Settings › AI assistant.")?;
        (provider, ai.redact, ai.redact_local)
    };
    let cfg = provider_config(&provider)?;
    let local = hikari_llm::is_local(&cfg);

    // Mask secrets in what the user sends; earlier assistant turns are the
    // model's own words and go back unchanged.
    let mut messages = request.messages;
    let mut masked = 0;
    if (local && redact_local) || (!local && redact_cloud) {
        for m in messages
            .iter_mut()
            .filter(|m| m.role == hikari_llm::Role::User)
        {
            let (text, n) = redact::redact(&m.content);
            m.content = text;
            masked += n;
        }
    }

    let id = state.ai.next.fetch_add(1, Ordering::Relaxed) + 1;
    let cancel = CancellationToken::new();
    state.ai.cancels.lock().insert(id, cancel.clone());

    let send = move |e: AiEvent| {
        let _ = on_event.send(e);
    };
    send(AiEvent::App(AppEvent::Started {
        provider: provider.name.clone(),
        model: cfg.model.clone(),
        local,
    }));
    if masked > 0 {
        send(AiEvent::App(AppEvent::Redacted { count: masked }));
    }

    tauri::async_runtime::spawn(async move {
        let result = hikari_llm::chat(&cfg, SYSTEM_PROMPT, &messages, &cancel, &mut |e| {
            send(AiEvent::Stream(e))
        })
        .await;
        match result {
            Ok(()) => {}
            Err(LlmError::Cancelled) => send(AiEvent::App(AppEvent::Cancelled)),
            Err(e) => send(AiEvent::App(AppEvent::Error {
                message: e.to_string(),
            })),
        }
        app.state::<AppState>().ai.cancels.lock().remove(&id);
    });
    Ok(id)
}

#[tauri::command]
pub fn ai_cancel(state: State<'_, AppState>, id: u64) {
    if let Some(c) = state.ai.cancels.lock().get(&id) {
        c.cancel();
    }
}

/// Models offered by a provider, using its saved key. Takes the provider as
/// edited on the settings page, which may not be saved yet.
#[tauri::command]
pub async fn ai_list_models(provider: AiProvider) -> CmdResult<Vec<String>> {
    hikari_llm::list_models(&provider_config(&provider)?)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn ai_key_saved(provider_id: String) -> bool {
    secrets::exists(&key_id(&provider_id))
}

#[tauri::command]
pub fn ai_save_key(provider_id: String, key: String) -> CmdResult<()> {
    secrets::set(&key_id(&provider_id), key.trim())
}

#[tauri::command]
pub fn ai_forget_key(provider_id: String) {
    secrets::delete(&key_id(&provider_id));
}

/// Masks secrets in `text` the same way a request would; lets the panel
/// preview what will be sent.
#[tauri::command]
pub fn ai_redact_preview(text: String) -> (String, usize) {
    redact::redact(&text)
}
