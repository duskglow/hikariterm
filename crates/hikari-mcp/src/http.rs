//! Optional streamable HTTP transport on 127.0.0.1, for MCP clients that
//! cannot launch the stdio bridge. Requires a bearer token; only accepts
//! localhost Host and Origin values, which blocks DNS-rebinding attacks from
//! web pages.

use std::net::SocketAddr;
use std::sync::Arc;

use http_body_util::{BodyExt, Full};
use hyper::body::{Bytes, Incoming};
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::{TokioExecutor, TokioIo};
use hyper_util::server::conn::auto;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;
use tower_service::Service;

use crate::{Backend, McpServer};

#[derive(Debug, Clone)]
pub struct HttpOptions {
    pub port: u16,
    /// Clients must send `Authorization: Bearer <token>`.
    pub token: String,
}

fn plain(
    status: StatusCode,
    msg: &str,
) -> Response<http_body_util::combinators::UnsyncBoxBody<Bytes, std::io::Error>> {
    Response::builder()
        .status(status)
        .header("content-type", "text/plain")
        .body(
            Full::new(Bytes::from(msg.to_string()))
                .map_err(|e| match e {})
                .boxed_unsync(),
        )
        .expect("response")
}

/// Constant-time comparison, so the token can't be guessed byte by byte.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Serves MCP at `http://127.0.0.1:<port>/mcp` until `cancel` fires.
/// Returns once the listener is bound, so callers learn about port clashes.
pub async fn serve_http<B: Backend>(
    backend: Arc<B>,
    options: HttpOptions,
    cancel: CancellationToken,
) -> std::io::Result<SocketAddr> {
    let listener = TcpListener::bind(("127.0.0.1", options.port)).await?;
    let addr = listener.local_addr()?;
    let local_names = vec![
        format!("127.0.0.1:{}", addr.port()),
        format!("localhost:{}", addr.port()),
        "127.0.0.1".to_string(),
        "localhost".to_string(),
    ];
    let mut config = StreamableHttpServerConfig::default();
    config.allowed_hosts = local_names.clone();
    config.allowed_origins = vec![
        format!("http://127.0.0.1:{}", addr.port()),
        format!("http://localhost:{}", addr.port()),
    ];
    config.cancellation_token = cancel.clone();

    let factory_backend = backend.clone();
    let mcp = StreamableHttpService::new(
        move || Ok(McpServer::new(factory_backend.clone(), "http")),
        Arc::new(LocalSessionManager::default()),
        config,
    );
    let expected = format!("Bearer {}", options.token);

    tokio::spawn(async move {
        loop {
            let (tcp, _) = tokio::select! {
                accepted = listener.accept() => match accepted {
                    Ok(c) => c,
                    Err(_) => continue,
                },
                _ = cancel.cancelled() => return,
            };
            let mcp = mcp.clone();
            let expected = expected.clone();
            tokio::spawn(async move {
                let svc = hyper::service::service_fn(move |req: Request<Incoming>| {
                    let mut mcp = mcp.clone();
                    let expected = expected.clone();
                    async move {
                        if req.uri().path() != "/mcp" {
                            return Ok::<_, std::convert::Infallible>(plain(
                                StatusCode::NOT_FOUND,
                                "use /mcp",
                            ));
                        }
                        let auth = req
                            .headers()
                            .get("authorization")
                            .map(|v| v.as_bytes())
                            .unwrap_or_default();
                        if !same(auth, expected.as_bytes()) {
                            return Ok(plain(
                                StatusCode::UNAUTHORIZED,
                                "missing or wrong bearer token",
                            ));
                        }
                        match mcp.call(req).await {
                            Ok(resp) => Ok(resp.map(|b| b.map_err(|e| match e {}).boxed_unsync())),
                            Err(_) => Ok(plain(StatusCode::INTERNAL_SERVER_ERROR, "MCP error")),
                        }
                    }
                });
                let _ = auto::Builder::new(TokioExecutor::new())
                    .serve_connection(TokioIo::new(tcp), svc)
                    .await;
            });
        }
    });
    Ok(addr)
}
