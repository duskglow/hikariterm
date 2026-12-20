//! Running one command on a server without a terminal, and installing public keys.

use russh::keys::ssh_key::PublicKey;
use russh::ChannelMsg;
use russh_sftp::protocol::{FileAttributes, FileType, OpenFlags};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::{sftp, SshConnection, SshError};

const MAX_EXEC_OUTPUT_BYTES: usize = 64 * 1024;
const MAX_AUTHORIZED_KEYS_BYTES: usize = 1024 * 1024;

pub struct ExecOutput {
    pub exit_code: Option<u32>,
    pub stdout: String,
    pub stderr: String,
}

fn push_capped(dst: &mut String, data: &[u8]) {
    if dst.len() >= MAX_EXEC_OUTPUT_BYTES {
        return;
    }
    let text = String::from_utf8_lossy(data);
    let remaining = MAX_EXEC_OUTPUT_BYTES - dst.len();
    if text.len() <= remaining {
        dst.push_str(&text);
    } else {
        let mut end = remaining;
        while end > 0 && !text.is_char_boundary(end) {
            end -= 1;
        }
        dst.push_str(&text[..end]);
    }
}

pub async fn run(conn: &SshConnection, command: &str) -> Result<ExecOutput, SshError> {
    let mut channel = conn.handle.channel_open_session().await?;
    channel.exec(true, command).await?;
    let mut out = ExecOutput {
        exit_code: None,
        stdout: String::new(),
        stderr: String::new(),
    };
    while let Some(msg) = channel.wait().await {
        match msg {
            ChannelMsg::Data { data } => push_capped(&mut out.stdout, &data),
            ChannelMsg::ExtendedData { data, .. } => push_capped(&mut out.stderr, &data),
            ChannelMsg::ExitStatus { exit_status } => out.exit_code = Some(exit_status),
            ChannelMsg::Close => break,
            _ => {}
        }
    }
    Ok(out)
}

/// Validates and normalizes an OpenSSH public key line, stripping unsafe
/// characters from the comment so it can never inject newlines, authorized_keys
/// options, or shell metacharacters.
pub fn sanitize_public_key(public_key: &str) -> Result<String, SshError> {
    let trimmed = public_key.trim();
    if trimmed.contains(['\r', '\n', '\0']) {
        return Err(SshError::Key(
            "public key must be a single line with no control characters".into(),
        ));
    }
    let mut parsed = PublicKey::from_openssh(trimmed)
        .map_err(|e| SshError::Key(format!("invalid OpenSSH public key: {e}")))?;
    let clean_comment: String = parsed
        .comment()
        .as_str()
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_ascii_graphic() || *c == ' ')
        .filter(|c| {
            !matches!(
                c,
                '\'' | '"' | '`' | '$' | '&' | '|' | ';' | '<' | '>' | '%' | '^'
            )
        })
        .take(128)
        .collect();
    parsed.set_comment(clean_comment.trim());
    parsed
        .to_openssh()
        .map_err(|e| SshError::Key(format!("could not format public key: {e}")))
}

/// Shell-quotes `s` for a POSIX shell.
pub fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// Command that appends `public_key` to `~/.ssh/authorized_keys` unless it is
/// already there, creating the directory and file with safe permissions.
pub fn install_key_command(public_key: &str) -> String {
    let sanitized = sanitize_public_key(public_key).unwrap_or_else(|_| {
        public_key
            .trim()
            .chars()
            .filter(|c| !matches!(c, '\r' | '\n' | '\0'))
            .collect()
    });
    let key = sh_quote(&sanitized);
    format!(
        "umask 077; [ ! -L ~/.ssh ] && mkdir -p ~/.ssh && chmod 700 ~/.ssh && \
         [ ! -L ~/.ssh/authorized_keys ] && touch ~/.ssh/authorized_keys && chmod 600 ~/.ssh/authorized_keys && \
         (grep -qxF -- {key} ~/.ssh/authorized_keys || {{ [ -s ~/.ssh/authorized_keys ] && [ \"$(tail -c 1 ~/.ssh/authorized_keys | wc -l)\" -eq 0 ] && printf '\\n' >> ~/.ssh/authorized_keys; printf '%s\\n' {key} >> ~/.ssh/authorized_keys; }}) && echo HIKARI_KEY_OK"
    )
}

/// Installs `public_key` into `~/.ssh/authorized_keys` over SFTP without
/// invoking a remote shell. Works identically on POSIX and Windows SSH servers.
pub async fn install_key_sftp(conn: &SshConnection, public_key: &str) -> Result<(), SshError> {
    let line = sanitize_public_key(public_key)?;
    let mut parts = line.split_whitespace();
    let (Some(alg), Some(blob)) = (parts.next(), parts.next()) else {
        return Err(SshError::Key("invalid OpenSSH public key".into()));
    };

    let session = sftp::open(conn).await?;
    let home = sftp::home(&session).await?;
    let ssh_dir = sftp::join(&home, ".ssh");
    let auth_path = sftp::join(&ssh_dir, "authorized_keys");

    match session.symlink_metadata(&ssh_dir).await {
        Ok(meta) => {
            if meta.file_type() == FileType::Symlink {
                return Err(SshError::Protocol(
                    "refusing to install key: ~/.ssh is a symlink".into(),
                ));
            }
            if meta.file_type() != FileType::Dir {
                return Err(SshError::Protocol(
                    "~/.ssh exists and is not a directory".into(),
                ));
            }
        }
        Err(_) => {
            session
                .create_dir(&ssh_dir)
                .await
                .map_err(|e| SshError::Protocol(e.to_string()))?;
        }
    }
    let mut dir_attrs = FileAttributes::empty();
    dir_attrs.permissions = Some(0o700);
    let _ = session.set_metadata(&ssh_dir, dir_attrs).await;

    let mut existing = String::new();
    match session.symlink_metadata(&auth_path).await {
        Ok(meta) => {
            if meta.file_type() == FileType::Symlink {
                return Err(SshError::Protocol(
                    "refusing to install key: ~/.ssh/authorized_keys is a symlink".into(),
                ));
            }
            if meta.size.unwrap_or(0) > MAX_AUTHORIZED_KEYS_BYTES as u64 {
                return Err(SshError::Protocol(
                    "~/.ssh/authorized_keys is too large to edit safely".into(),
                ));
            }
            let file = session
                .open(&auth_path)
                .await
                .map_err(|e| SshError::Protocol(e.to_string()))?;
            let mut bytes = Vec::new();
            file.take(MAX_AUTHORIZED_KEYS_BYTES as u64 + 1)
                .read_to_end(&mut bytes)
                .await?;
            if bytes.len() > MAX_AUTHORIZED_KEYS_BYTES {
                return Err(SshError::Protocol(
                    "~/.ssh/authorized_keys is too large to edit safely".into(),
                ));
            }
            existing = String::from_utf8_lossy(&bytes).into_owned();
        }
        Err(_) => {}
    }

    // Deduplicate by algorithm + key blob (ignoring comments/options only if no options precede alg).
    let already_present = existing.lines().any(|l| {
        let mut p = l.split_whitespace();
        matches!((p.next(), p.next()), (Some(a), Some(b)) if a == alg && b == blob)
    });
    if !already_present {
        let mut out = existing;
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(&line);
        out.push('\n');
        let mut file = session
            .open_with_flags(
                &auth_path,
                OpenFlags::CREATE | OpenFlags::TRUNCATE | OpenFlags::WRITE,
            )
            .await
            .map_err(|e| SshError::Protocol(e.to_string()))?;
        file.write_all(out.as_bytes()).await?;
        file.shutdown().await?;
    }
    let mut file_attrs = FileAttributes::empty();
    file_attrs.permissions = Some(0o600);
    let _ = session.set_metadata(&auth_path, file_attrs).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting() {
        assert_eq!(sh_quote("a b"), "'a b'");
        assert_eq!(sh_quote("it's"), r"'it'\''s'");
        assert!(install_key_command("ssh-ed25519 AAAA me@x").contains("'ssh-ed25519 AAAA me@x'"));
    }
}
