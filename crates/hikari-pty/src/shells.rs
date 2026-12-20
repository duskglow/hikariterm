use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// A local shell the user can open. Detected profiles come from
/// [`detect_shells`]; users will be able to add their own in settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShellProfile {
    pub id: String,
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub env: Vec<(String, String)>,
    /// Hint for the UI icon: "powershell", "cmd", "wsl", "bash", ...
    #[serde(default)]
    pub icon: Option<String>,
}

impl ShellProfile {
    fn new(id: impl Into<String>, name: impl Into<String>, command: impl AsRef<Path>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            command: command.as_ref().to_string_lossy().into_owned(),
            args: Vec::new(),
            cwd: None,
            env: Vec::new(),
            icon: None,
        }
    }

    fn args(mut self, args: &[&str]) -> Self {
        self.args = args.iter().map(|s| s.to_string()).collect();
        self
    }

    fn icon(mut self, icon: &str) -> Self {
        self.icon = Some(icon.into());
        self
    }
}

/// Finds the shells installed on this machine, most preferred first.
pub fn detect_shells() -> Vec<ShellProfile> {
    #[cfg(windows)]
    {
        detect_windows()
    }
    #[cfg(not(windows))]
    {
        detect_unix()
    }
}

#[cfg(windows)]
fn detect_windows() -> Vec<ShellProfile> {
    let mut out = Vec::new();
    let sysroot =
        PathBuf::from(std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()));

    let pwsh = which("pwsh.exe").or_else(|| {
        let p = PathBuf::from(r"C:\Program Files\PowerShell\7\pwsh.exe");
        p.exists().then_some(p)
    });
    if let Some(p) = pwsh {
        out.push(
            ShellProfile::new("pwsh", "PowerShell 7", p)
                .args(&["-NoLogo"])
                .icon("powershell"),
        );
    }

    let winps = sysroot.join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    if winps.exists() {
        out.push(
            ShellProfile::new("powershell", "Windows PowerShell", winps)
                .args(&["-NoLogo"])
                .icon("powershell"),
        );
    }

    let cmd = sysroot.join(r"System32\cmd.exe");
    if cmd.exists() {
        out.push(ShellProfile::new("cmd", "Command Prompt", cmd).icon("cmd"));
    }

    for git in [
        r"C:\Program Files\Git\bin\bash.exe",
        r"C:\Program Files (x86)\Git\bin\bash.exe",
    ] {
        if Path::new(git).exists() {
            out.push(
                ShellProfile::new("git-bash", "Git Bash", git)
                    .args(&["--login", "-i"])
                    .icon("bash"),
            );
            break;
        }
    }

    let wsl = sysroot.join(r"System32\wsl.exe");
    if wsl.exists() {
        for distro in wsl_distros(&wsl) {
            out.push(
                ShellProfile::new(format!("wsl-{distro}"), format!("WSL: {distro}"), &wsl)
                    .args(&["-d", &distro, "--cd", "~"])
                    .icon("wsl"),
            );
        }
    }

    out
}

#[cfg(windows)]
fn wsl_distros(wsl: &Path) -> Vec<String> {
    use std::io::Read;
    use std::os::windows::process::CommandExt;
    use std::process::Stdio;
    use std::time::{Duration, Instant};
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const WSL_TIMEOUT: Duration = Duration::from_secs(5);

    let Ok(mut child) = std::process::Command::new(wsl)
        .args(["-l", "-q"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
    else {
        return Vec::new();
    };
    let mut stdout_pipe = child.stdout.take();
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut p) = stdout_pipe.take() {
            let _ = p.read_to_end(&mut buf);
        }
        buf
    });
    let deadline = Instant::now() + WSL_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(25));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let Some(status) = status else {
        return Vec::new();
    };
    if !status.success() {
        return Vec::new();
    }
    let stdout = reader.join().unwrap_or_default();
    // `wsl -l` writes UTF-16LE (often with a leading U+FEFF BOM).
    let units: Vec<u16> = stdout
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    String::from_utf16_lossy(&units)
        .lines()
        .map(|l| {
            l.trim_matches(|c: char| c.is_whitespace() || c == '\0' || c == '\u{feff}')
                .to_string()
        })
        .filter(|l| !l.is_empty() && !l.starts_with("docker-desktop"))
        .collect()
}

#[cfg(not(windows))]
fn detect_unix() -> Vec<ShellProfile> {
    let mut paths: Vec<PathBuf> = Vec::new();
    if let Ok(sh) = std::env::var("SHELL") {
        paths.push(sh.into());
    }
    if let Ok(list) = std::fs::read_to_string("/etc/shells") {
        paths.extend(
            list.lines()
                .map(str::trim)
                .filter(|l| !l.is_empty() && !l.starts_with('#'))
                .map(PathBuf::from),
        );
    }
    let mut seen = std::collections::HashSet::new();
    paths
        .into_iter()
        .filter(|p| p.exists())
        .filter_map(|p| {
            let name = p.file_name()?.to_string_lossy().into_owned();
            if matches!(name.as_str(), "nologin" | "false") || !seen.insert(name.clone()) {
                return None;
            }
            Some(
                ShellProfile::new(&name, &name, &p)
                    .args(&["-l"])
                    .icon(&name),
            )
        })
        .collect()
}

#[allow(dead_code)]
fn which(exe: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(exe))
        .find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    #[test]
    fn finds_at_least_one_shell() {
        let shells = super::detect_shells();
        assert!(!shells.is_empty(), "no shells detected");
    }
}
