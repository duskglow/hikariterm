use std::sync::Arc;

use hikari_core::{Capabilities, CoreError, EventSink, Result, Transport, TransportEvent};
use russh::ChannelMsg;
use tokio::sync::mpsc;

use crate::{SshConnection, SshError};

/// What to ask the server for when opening a terminal.
#[derive(Debug, Clone)]
pub struct TerminalRequest {
    pub term: String,
    pub cols: u16,
    pub rows: u16,
    /// Sent with `setenv`; servers only accept names allowed by `AcceptEnv`.
    pub env: Vec<(String, String)>,
}

enum Command {
    Data(Vec<u8>),
    Resize(u16, u16),
    Close,
}

/// An interactive shell on an SSH server. One tokio task owns the channel;
/// the synchronous [`Transport`] methods just queue commands for it.
pub struct SshTransport {
    tx: mpsc::UnboundedSender<Command>,
}

impl SshTransport {
    /// Opens a PTY and shell on `conn`. Must be called inside a tokio runtime.
    pub async fn open(
        conn: impl Into<Arc<SshConnection>>,
        req: TerminalRequest,
        sink: EventSink,
    ) -> std::result::Result<Self, SshError> {
        let conn: Arc<SshConnection> = conn.into();
        let mut channel = conn.handle.channel_open_session().await?;
        for (k, v) in &req.env {
            let _ = channel.set_env(false, k.clone(), v.clone()).await;
        }
        channel
            .request_pty(true, &req.term, req.cols.into(), req.rows.into(), 0, 0, &[])
            .await?;
        channel.request_shell(true).await?;

        let (tx, mut rx) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            // Holding `conn` keeps the connection (and any jump host) alive while
            // the shell runs; the app may hold another reference for SFTP.
            let conn = conn;
            let mut code = None;
            loop {
                tokio::select! {
                    msg = channel.wait() => match msg {
                        Some(ChannelMsg::Data { data }) => sink(TransportEvent::Data(data.to_vec())),
                        Some(ChannelMsg::ExtendedData { data, .. }) => sink(TransportEvent::Data(data.to_vec())),
                        Some(ChannelMsg::ExitStatus { exit_status }) => code = Some(exit_status as i32),
                        Some(ChannelMsg::ExitSignal { signal_name, error_message, .. }) => {
                            let detail = if error_message.is_empty() { String::new() } else { format!(": {error_message}") };
                            sink(TransportEvent::Error(format!("remote process killed by signal {signal_name:?}{detail}")));
                        }
                        Some(ChannelMsg::Close) | None => break,
                        _ => {}
                    },
                    cmd = rx.recv() => match cmd {
                        Some(Command::Data(d)) => {
                            if channel.data_bytes(d).await.is_err() {
                                break;
                            }
                        }
                        Some(Command::Resize(c, r)) => {
                            let _ = channel.window_change(c.into(), r.into(), 0, 0).await;
                        }
                        Some(Command::Close) | None => {
                            let _ = channel.close().await;
                            break;
                        }
                    },
                }
            }
            // Only disconnect the underlying SSH connection if no other holder
            // (such as an active SFTP subsystem) still owns a reference to it.
            if Arc::strong_count(&conn) == 1 {
                let _ = conn
                    .handle
                    .disconnect(russh::Disconnect::ByApplication, "", "en")
                    .await;
            }
            sink(TransportEvent::Exit(code));
        });
        Ok(Self { tx })
    }
}

impl Transport for SshTransport {
    fn kind(&self) -> &'static str {
        "ssh"
    }

    fn write(&self, data: &[u8]) -> Result<()> {
        self.tx
            .send(Command::Data(data.to_vec()))
            .map_err(|_| CoreError::Closed)
    }

    fn resize(&self, cols: u16, rows: u16) -> Result<()> {
        self.tx
            .send(Command::Resize(cols, rows))
            .map_err(|_| CoreError::Closed)
    }

    fn close(&self) -> Result<()> {
        let _ = self.tx.send(Command::Close);
        Ok(())
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            resize: true,
            file_transfer: true,
            x11_forwarding: false,
        }
    }
}
