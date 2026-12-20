//! Ask a provider one question from the command line, streaming the answer.
//!
//!     cargo run -p hikari-llm --example ask -- <anthropic|openai|ollama> <model> "question" [base-url]
//!
//! The API key comes from HIKARI_API_KEY (Anthropic/OpenAI). Useful to check a
//! provider outside the app.

use std::io::Write;

use hikari_llm::*;
use tokio_util::sync::CancellationToken;

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 3 {
        eprintln!("usage: ask <anthropic|openai|ollama> <model> \"question\" [base-url]");
        std::process::exit(2);
    }
    let kind = match args[0].as_str() {
        "anthropic" => ProviderKind::Anthropic,
        "openai" => ProviderKind::OpenAi,
        "ollama" => ProviderKind::Ollama,
        other => {
            eprintln!("unknown provider {other}");
            std::process::exit(2);
        }
    };
    let cfg = ProviderConfig {
        kind,
        base_url: args.get(3).cloned().unwrap_or_default(),
        model: args[1].clone(),
        api_key: std::env::var("HIKARI_API_KEY").ok(),
        effort: None,
        max_tokens: None,
        context_window: None,
        allow_insecure_http: false,
    };
    let messages = [ChatMessage {
        role: Role::User,
        content: args[2].clone(),
    }];
    let started = std::time::Instant::now();
    let result = chat(
        &cfg,
        "You are a concise terminal assistant.",
        &messages,
        &CancellationToken::new(),
        &mut |e| match e {
            StreamEvent::Text { text } => {
                print!("{text}");
                let _ = std::io::stdout().flush();
            }
            other => eprintln!("\n[{other:?}]"),
        },
    )
    .await;
    eprintln!("\n[{:.1}s] {:?}", started.elapsed().as_secs_f32(), result);
}
