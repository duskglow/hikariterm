//! The local endpoint: a named pipe on Windows, a Unix socket elsewhere.
//! Only the user running HikariTerm can open it. MCP clients reach it
//! through the `hikariterm-mcp` stdio bridge.

use std::sync::Arc;

use rmcp::ServiceExt;
use tokio_util::sync::CancellationToken;

use crate::{Backend, McpServer};

/// Where the local endpoint listens. Must match the bridge's copy.
pub fn endpoint_name() -> String {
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

/// Serves one connection until the client leaves or `cancel` fires (the
/// server was turned off or restarted).
async fn serve_connection<B: Backend, S>(backend: Arc<B>, stream: S, cancel: CancellationToken)
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Send + 'static,
{
    let (read, write) = tokio::io::split(stream);
    let server = McpServer::new(backend, "local");
    match server.serve_with_ct((read, write), cancel).await {
        Ok(running) => {
            let _ = running.waiting().await;
        }
        Err(e) => eprintln!("hikari-mcp: handshake failed: {e}"),
    }
}

/// Accepts connections until `cancel` fires. Each connection gets its own
/// [`McpServer`] and therefore its own permissions.
pub async fn serve_local<B: Backend>(
    backend: Arc<B>,
    cancel: CancellationToken,
) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        windows_pipe::serve(backend, cancel).await
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::fs::PermissionsExt;
        let path = endpoint_name();
        let _ = std::fs::remove_file(&path);
        let listener = tokio::net::UnixListener::bind(&path)?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        loop {
            tokio::select! {
                accepted = listener.accept() => {
                    let (stream, _) = accepted?;
                    tokio::spawn(serve_connection(backend.clone(), stream, cancel.child_token()));
                }
                _ = cancel.cancelled() => {
                    let _ = std::fs::remove_file(&path);
                    return Ok(());
                }
            }
        }
    }
}

#[cfg(windows)]
mod windows_pipe {
    use std::ffi::c_void;
    use std::sync::Arc;

    use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
    use tokio_util::sync::CancellationToken;
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
    };
    use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;

    use super::{endpoint_name, serve_connection};
    use crate::Backend;

    /// Full access for the pipe's owner (the current user) and SYSTEM only;
    /// the default ACL would also give Everyone read access.
    const SDDL: &str = "D:P(A;;GA;;;OW)(A;;GA;;;SY)";

    struct Security {
        descriptor: *mut c_void,
        attributes: SECURITY_ATTRIBUTES,
    }

    impl Security {
        fn new() -> std::io::Result<Self> {
            let wide: Vec<u16> = SDDL.encode_utf16().chain(std::iter::once(0)).collect();
            let mut descriptor: *mut c_void = std::ptr::null_mut();
            // SAFETY: valid NUL-terminated string and out-pointer; freed in Drop.
            let ok = unsafe {
                ConvertStringSecurityDescriptorToSecurityDescriptorW(
                    wide.as_ptr(),
                    SDDL_REVISION_1,
                    &mut descriptor,
                    std::ptr::null_mut(),
                )
            };
            if ok == 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(Self {
                descriptor,
                attributes: SECURITY_ATTRIBUTES {
                    nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
                    lpSecurityDescriptor: descriptor,
                    bInheritHandle: 0,
                },
            })
        }

        fn create(&mut self, name: &str, first: bool) -> std::io::Result<NamedPipeServer> {
            let mut opts = ServerOptions::new();
            opts.first_pipe_instance(first).reject_remote_clients(true);
            // SAFETY: the attributes and descriptor outlive the call.
            unsafe {
                opts.create_with_security_attributes_raw(
                    name,
                    &mut self.attributes as *mut _ as *mut c_void,
                )
            }
        }
    }

    impl Drop for Security {
        fn drop(&mut self) {
            // SAFETY: allocated by ConvertStringSecurityDescriptorToSecurityDescriptorW.
            unsafe { LocalFree(self.descriptor) };
        }
    }

    // The descriptor is only read by the OS during CreateNamedPipe.
    unsafe impl Send for Security {}

    pub async fn serve<B: Backend>(
        backend: Arc<B>,
        cancel: CancellationToken,
    ) -> std::io::Result<()> {
        let name = endpoint_name();
        let mut security = Security::new()?;
        // `first` refuses to start if another process already owns the name,
        // so nothing can sit in front of HikariTerm's pipe. Right after a
        // restart, instances from the previous server may still be closing,
        // so try again briefly before giving up.
        let mut server = retry(|| security.create(&name, true)).await?;
        loop {
            tokio::select! {
                connected = server.connect() => {
                    connected?;
                    match retry(|| security.create(&name, false)).await {
                        Ok(next) => {
                            let stream = std::mem::replace(&mut server, next);
                            tokio::spawn(serve_connection(backend.clone(), stream, cancel.child_token()));
                        }
                        Err(e) => {
                            // Still serve the client that just connected; only
                            // new connections are lost.
                            tokio::spawn(serve_connection(backend.clone(), server, cancel.child_token()));
                            return Err(e);
                        }
                    }
                }
                _ = cancel.cancelled() => return Ok(()),
            }
        }
    }

    /// Creating a pipe instance can fail briefly while other instances of the
    /// same name are being torn down; retry for up to about a second.
    async fn retry(
        mut create: impl FnMut() -> std::io::Result<NamedPipeServer>,
    ) -> std::io::Result<NamedPipeServer> {
        let mut attempt = 0;
        loop {
            match create() {
                Ok(server) => return Ok(server),
                Err(_) if attempt < 20 => {
                    attempt += 1;
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                }
                Err(e) => return Err(e),
            }
        }
    }
}
