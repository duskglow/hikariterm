//! `hikariterm-mcp`: the stdio bridge MCP clients launch to reach HikariTerm.
//!
//! It relays bytes between stdin/stdout and HikariTerm's local MCP endpoint
//! (a named pipe on Windows, a Unix socket elsewhere), which only the
//! current user can open. All protocol handling and every permission check
//! happen inside HikariTerm; this program holds no state.
//!
//! Register it with Claude Code:
//!     claude mcp add hikariterm -- "C:\path\to\hikariterm-mcp.exe"

use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};

/// Must match `hikari_mcp::endpoint_name`.
fn endpoint_name() -> String {
    #[cfg(windows)]
    {
        let user: String = std::env::var("USERNAME")
            .unwrap_or_else(|_| "user".into())
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        format!(r"\\.\pipe\hikariterm-mcp-{user}")
    }
    #[cfg(not(windows))]
    {
        let dir = std::env::var("XDG_RUNTIME_DIR")
            .unwrap_or_else(|_| std::env::temp_dir().display().to_string());
        let user = std::env::var("USER").unwrap_or_else(|_| "user".into());
        format!("{dir}/hikariterm-mcp-{user}.sock")
    }
}

async fn relay<S: AsyncRead + AsyncWrite>(stream: S) -> std::io::Result<()> {
    let (mut from_app, mut to_app) = tokio::io::split(stream);
    let mut stdin = tokio::io::stdin();
    let mut stdout = tokio::io::stdout();
    let upstream = async {
        tokio::io::copy(&mut stdin, &mut to_app).await?;
        to_app.shutdown().await
    };
    let downstream = async {
        tokio::io::copy(&mut from_app, &mut stdout).await?;
        stdout.flush().await
    };
    // Either side closing ends the session.
    tokio::select! {
        r = upstream => r,
        r = downstream => r,
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    if std::env::args().any(|a| a == "--version" || a == "-V") {
        println!("hikariterm-mcp {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let name = endpoint_name();
    // HikariTerm may be starting up; give it a moment.
    let mut last_error = None;
    for _ in 0..20 {
        #[cfg(windows)]
        let attempt = tokio::net::windows::named_pipe::ClientOptions::new().open(&name);
        #[cfg(not(windows))]
        let attempt = tokio::net::UnixStream::connect(&name).await;
        match attempt {
            Ok(stream) => {
                if let Err(e) = relay(stream).await {
                    eprintln!("hikariterm-mcp: connection ended: {e}");
                    std::process::exit(1);
                }
                return;
            }
            Err(e) => last_error = Some(e),
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    eprintln!(
        "hikariterm-mcp: could not reach HikariTerm at {name} ({}). Start HikariTerm and make sure \
         the MCP server is turned on in Settings › Claude & MCP.",
        last_error.map(|e| e.to_string()).unwrap_or_default()
    );
    std::process::exit(1);
}
