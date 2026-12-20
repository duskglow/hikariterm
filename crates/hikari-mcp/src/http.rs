//! Optional streamable HTTP transport on 127.0.0.1, for MCP clients that
//! cannot launch the stdio bridge. Requires a bearer token; only accepts
//! exact localhost Host values and rejects browser Origin headers, blocking
//! DNS-rebinding and cross-origin attacks from web pages.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use http_body_util::{BodyExt, Full};
use hyper::body::{Bytes, Incoming};
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use hyper_util::server::conn::auto;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use subtle::ConstantTimeEq;
use tokio::net::TcpListener;
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;
use tower_service::Service;

use crate::{Backend, McpServer};

const MAX_HTTP_CONNECTIONS: usize = 32;
const HEADER_READ_TIMEOUT: Duration = Duration::from_secs(15);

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

/// Constant-time comparison backed by `subtle::ConstantTimeEq`.
fn same(a: &[u8], b: &[u8]) -> bool {
    bool::from(a.ct_eq(b))
}

/// Serves MCP at `http://127.0.0.1:<port>/mcp` until `cancel` fires.
/// Returns once the listener is bound, so callers learn about port clashes.
pub async fn serve_http<B: Backend>(
    backend: Arc<B>,
    options: HttpOptions,
    cancel: CancellationToken,
) -> std::io::Result<SocketAddr> {
    if options.token.len() < 32 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "HTTP bearer token is missing or too short",
        ));
    }
    let listener = TcpListener::bind(("127.0.0.1", options.port)).await?;
    let addr = listener.local_addr()?;
    let local_names = vec![
        format!("127.0.0.1:{}", addr.port()),
        format!("localhost:{}", addr.port()),
    ];
    let mut config = StreamableHttpServerConfig::default();
    config.allowed_hosts = local_names;
    // HikariTerm serves no browser pages on this port, so reject browser Origins.
    config.allowed_origins = Vec::new();
    config.cancellation_token = cancel.clone();

    let factory_backend = backend.clone();
    let mcp = StreamableHttpService::new(
        move || Ok(McpServer::new(factory_backend.clone(), "http")),
        Arc::new(LocalSessionManager::default()),
        config,
    );
    let expected = Arc::new(format!("Bearer {}", options.token));
    let conn_limit = Arc::new(Semaphore::new(MAX_HTTP_CONNECTIONS));

    tokio::spawn(async move {
        loop {
            let (tcp, _) = tokio::select! {
                accepted = listener.accept() => match accepted {
                    Ok(c) => c,
                    Err(_) => continue,
                },
                _ = cancel.cancelled() => return,
            };
            let Ok(permit) = conn_limit.clone().try_acquire_owned() else {
                drop(tcp);
                continue;
            };
            let mcp = mcp.clone();
            let expected = expected.clone();
            let conn_cancel = cancel.clone();
            tokio::spawn(async move {
                let _permit = permit;
                let req_cancel = conn_cancel.clone();
                let svc = hyper::service::service_fn(move |req: Request<Incoming>| {
                    let mut mcp = mcp.clone();
                    let expected = expected.clone();
                    let req_cancel = req_cancel.clone();
                    async move {
                        if req_cancel.is_cancelled() {
                            return Ok::<_, std::convert::Infallible>(plain(
                                StatusCode::SERVICE_UNAVAILABLE,
                                "MCP HTTP server stopped",
                            ));
                        }
                        if req.headers().contains_key("origin") {
                            return Ok(plain(
                                StatusCode::FORBIDDEN,
                                "browser origins are not allowed",
                            ));
                        }
                        if req.uri().path() != "/mcp" {
                            return Ok(plain(StatusCode::NOT_FOUND, "use /mcp"));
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
                let mut builder = auto::Builder::new(TokioExecutor::new());
                builder
                    .http1()
                    .timer(TokioTimer::new())
                    .header_read_timeout(HEADER_READ_TIMEOUT);
                let conn = builder.serve_connection(TokioIo::new(tcp), svc);
                // Cancel active HTTP/1.1 keep-alive connections immediately when
                // the token is regenerated or the server is turned off.
                tokio::select! {
                    _ = conn => {}
                    _ = conn_cancel.cancelled() => {}
                }
            });
        }
    });
    Ok(addr)
}
