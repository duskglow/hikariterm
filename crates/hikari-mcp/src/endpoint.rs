//! The local endpoint: a named pipe on Windows, a Unix socket elsewhere.
//! Only the user running HikariTerm can open it. MCP clients reach it
//! through the `hikariterm-mcp` stdio bridge.

use std::sync::Arc;

use rmcp::ServiceExt;
use tokio_util::sync::CancellationToken;

use crate::{Backend, McpServer};

#[cfg(windows)]
fn current_user_sid() -> Option<String> {
    use std::ffi::c_void;
    use windows_sys::Win32::Foundation::{CloseHandle, LocalFree, HANDLE};
    use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows_sys::Win32::Security::{GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        let mut needed: u32 = 0;
        let _ = GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut needed);
        let mut buf = vec![0u8; needed as usize];
        let ok = GetTokenInformation(
            token,
            TokenUser,
            buf.as_mut_ptr() as *mut c_void,
            needed,
            &mut needed,
        );
        CloseHandle(token);
        if ok == 0 {
            return None;
        }
        let sid = (*(buf.as_ptr() as *const TOKEN_USER)).User.Sid;
        let mut sid_w: *mut u16 = std::ptr::null_mut();
        if ConvertSidToStringSidW(sid, &mut sid_w) == 0 {
            return None;
        }
        let mut len = 0;
        while *sid_w.add(len) != 0 {
            len += 1;
        }
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(sid_w, len));
        LocalFree(sid_w as *mut c_void);
        Some(s)
    }
}

/// Where the local endpoint listens. Must match the bridge's copy.
pub fn endpoint_name() -> String {
    #[cfg(windows)]
    {
        if let Some(sid) = current_user_sid() {
            return format!(r"\\.\pipe\hikariterm-mcp-{sid}");
        }
        let user: String = std::env::var("USERNAME")
            .unwrap_or_else(|_| "user".into())
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        let suffix = if user.is_empty() { "user" } else { &user };
        format!(r"\\.\pipe\hikariterm-mcp-{suffix}")
    }
    #[cfg(unix)]
    {
        let uid = unsafe { libc::geteuid() };
        let base = std::env::var("XDG_RUNTIME_DIR")
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| std::env::temp_dir().display().to_string());
        format!("{base}/hikariterm-{uid}/mcp.sock")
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
    #[cfg(unix)]
    {
        unix_socket::serve(backend, cancel).await
    }
}

#[cfg(unix)]
mod unix_socket {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    use std::path::Path;
    use std::sync::Arc;

    use tokio_util::sync::CancellationToken;

    use super::{endpoint_name, serve_connection};
    use crate::Backend;

    fn ensure_private_dir(dir: &Path, uid: u32) -> std::io::Result<()> {
        if let Err(e) = std::fs::create_dir(dir) {
            if e.kind() != std::io::ErrorKind::AlreadyExists {
                return Err(e);
            }
        }
        let meta = std::fs::symlink_metadata(dir)?;
        if meta.file_type().is_symlink() || !meta.is_dir() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "MCP socket directory is not a regular directory",
            ));
        }
        if meta.uid() != uid {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "MCP socket directory is owned by another user",
            ));
        }
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
        Ok(())
    }

    pub async fn serve<B: Backend>(
        backend: Arc<B>,
        cancel: CancellationToken,
    ) -> std::io::Result<()> {
        let uid = unsafe { libc::geteuid() };
        let path = endpoint_name();
        let sock_path = Path::new(&path);
        let dir = sock_path.parent().ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid socket path")
        })?;
        ensure_private_dir(dir, uid)?;

        // Refuse to unlink a socket that another live instance is actively serving.
        if sock_path.exists() {
            if std::os::unix::net::UnixStream::connect(sock_path).is_ok() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::AddrInUse,
                    "another HikariTerm instance is already serving the MCP socket",
                ));
            }
            let _ = std::fs::remove_file(sock_path);
        }

        let listener = tokio::net::UnixListener::bind(sock_path)?;
        std::fs::set_permissions(sock_path, std::fs::Permissions::from_mode(0o600))?;
        let bound_id = std::fs::symlink_metadata(sock_path)
            .ok()
            .map(|m| (m.dev(), m.ino()));

        loop {
            tokio::select! {
                accepted = listener.accept() => {
                    let (stream, _) = accepted?;
                    if let Ok(cred) = stream.peer_cred() {
                        if cred.uid() != uid {
                            continue;
                        }
                    }
                    tokio::spawn(serve_connection(backend.clone(), stream, cancel.child_token()));
                }
                _ = cancel.cancelled() => {
                    // Only unlink if the path still points to our own socket inode.
                    if let (Some(ours), Ok(cur)) = (bound_id, std::fs::symlink_metadata(sock_path)) {
                        if (cur.dev(), cur.ino()) == ours {
                            let _ = std::fs::remove_file(sock_path);
                        }
                    }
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

    use super::{current_user_sid, endpoint_name, serve_connection};
    use crate::Backend;

    struct Security {
        descriptor: *mut c_void,
        attributes: SECURITY_ATTRIBUTES,
    }

    impl Security {
        fn new() -> std::io::Result<Self> {
            // Explicit current-user SID + SYSTEM + Medium Mandatory Integrity
            // Label so neither other users nor Low-IL / AppContainer sandboxes
            // can open the pipe, and elevated admins don't widen to BUILTIN\Administrators.
            let sddl = match current_user_sid() {
                Some(sid) => format!("D:P(A;;GA;;;{sid})(A;;GA;;;SY)S:(ML;;NRNWNX;;;ME)"),
                None => "D:P(A;;GA;;;OW)(A;;GA;;;SY)S:(ML;;NRNWNX;;;ME)".to_string(),
            };
            let wide: Vec<u16> = sddl.encode_utf16().chain(std::iter::once(0)).collect();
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
                    match connected {
                        Ok(()) => {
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
                        Err(_) => {
                            // A client disconnected during handshake; recreate a
                            // non-first instance and keep listening instead of killing the server.
                            server = retry(|| security.create(&name, false)).await?;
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
