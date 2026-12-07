//! Running one command on a server without a terminal.

use russh::ChannelMsg;

use crate::{SshConnection, SshError};

pub struct ExecOutput {
    pub exit_code: Option<u32>,
    pub stdout: String,
    pub stderr: String,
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
            ChannelMsg::Data { data } => out.stdout.push_str(&String::from_utf8_lossy(&data)),
            ChannelMsg::ExtendedData { data, .. } => {
                out.stderr.push_str(&String::from_utf8_lossy(&data))
            }
            ChannelMsg::ExitStatus { exit_status } => out.exit_code = Some(exit_status),
            ChannelMsg::Close => break,
            _ => {}
        }
    }
    Ok(out)
}

/// Shell-quotes `s` for a POSIX shell.
pub fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// Command that appends `public_key` to `~/.ssh/authorized_keys` unless it is
/// already there, creating the directory and file with safe permissions.
pub fn install_key_command(public_key: &str) -> String {
    let key = sh_quote(public_key.trim());
    format!(
        "umask 077; mkdir -p ~/.ssh && touch ~/.ssh/authorized_keys && \
         (grep -qxF {key} ~/.ssh/authorized_keys || printf '%s\\n' {key} >> ~/.ssh/authorized_keys) && echo HIKARI_KEY_OK"
    )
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
