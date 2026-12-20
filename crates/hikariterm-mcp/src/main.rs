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

#[cfg(windows)]
fn verify_pipe_owner(
    pipe: &tokio::net::windows::named_pipe::NamedPipeClient,
) -> std::io::Result<()> {
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::{LocalFree, ERROR_SUCCESS, HANDLE};
    use windows_sys::Win32::Security::Authorization::{
        ConvertSidToStringSidW, GetSecurityInfo, SE_KERNEL_OBJECT,
    };
    use windows_sys::Win32::Security::OWNER_SECURITY_INFORMATION;

    let Some(expected_sid) = current_user_sid() else {
        return Ok(());
    };
    unsafe {
        let mut owner_sid: *mut c_void = std::ptr::null_mut();
        let mut sd: *mut c_void = std::ptr::null_mut();
        let status = GetSecurityInfo(
            pipe.as_raw_handle() as HANDLE,
            SE_KERNEL_OBJECT,
            OWNER_SECURITY_INFORMATION,
            &mut owner_sid,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut sd,
        );
        if status != ERROR_SUCCESS {
            return Err(std::io::Error::from_raw_os_error(status as i32));
        }
        let mut sid_w: *mut u16 = std::ptr::null_mut();
        let ok = ConvertSidToStringSidW(owner_sid, &mut sid_w);
        let owner_str = if ok != 0 {
            let mut len = 0;
            while *sid_w.add(len) != 0 {
                len += 1;
            }
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(sid_w, len));
            LocalFree(sid_w as *mut c_void);
            Some(s)
        } else {
            None
        };
        LocalFree(sd);
        if owner_str.as_deref() != Some(expected_sid.as_str()) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "MCP pipe is not owned by the current user",
            ));
        }
    }
    Ok(())
}

/// Must match `hikari_mcp::endpoint_name`.
fn endpoint_name() -> String {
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
    tokio::pin!(upstream);
    tokio::pin!(downstream);
    // If downstream closes, end immediately. If stdin hits EOF first, let any
    // in-flight responses on downstream finish draining before exiting.
    tokio::select! {
        r = &mut downstream => r,
        r = &mut upstream => {
            r?;
            let _ = tokio::time::timeout(Duration::from_secs(2), &mut downstream).await;
            Ok(())
        }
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
        let attempt = {
            use windows_sys::Win32::Storage::FileSystem::{
                SECURITY_ANONYMOUS, SECURITY_SQOS_PRESENT,
            };
            let mut opts = tokio::net::windows::named_pipe::ClientOptions::new();
            opts.security_qos_flags(SECURITY_SQOS_PRESENT | SECURITY_ANONYMOUS);
            opts.open(&name).and_then(|pipe| {
                verify_pipe_owner(&pipe)?;
                Ok(pipe)
            })
        };
        #[cfg(unix)]
        let attempt = match tokio::net::UnixStream::connect(&name).await {
            Ok(stream) => {
                let uid = unsafe { libc::geteuid() };
                match stream.peer_cred() {
                    Ok(cred) if cred.uid() != uid => Err(std::io::Error::new(
                        std::io::ErrorKind::PermissionDenied,
                        "MCP socket is not owned by the current user",
                    )),
                    _ => Ok(stream),
                }
            }
            Err(e) => Err(e),
        };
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
