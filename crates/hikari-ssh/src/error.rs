use thiserror::Error;

#[derive(Debug, Error)]
pub enum SshError {
    #[error("could not connect to {target}: {reason}")]
    Connect { target: String, reason: String },
    #[error("connection to {0} timed out")]
    Timeout(String),
    #[error("the host key for {0} was not accepted")]
    HostKeyRejected(String),
    #[error("the host key for {0} is marked as revoked in known_hosts")]
    HostKeyRevoked(String),
    #[error("authentication failed for {0}")]
    AuthFailed(String),
    #[error("cancelled")]
    Cancelled,
    #[error("key error: {0}")]
    Key(String),
    /// An SFTP application-level error (e.g. not found, permission denied)
    /// that does not mean the SFTP channel itself broke.
    #[error("{0}")]
    SftpStatus(String),
    #[error("{0}")]
    Protocol(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

impl From<russh::Error> for SshError {
    fn from(e: russh::Error) -> Self {
        SshError::Protocol(e.to_string())
    }
}

impl From<russh::keys::Error> for SshError {
    fn from(e: russh::keys::Error) -> Self {
        SshError::Key(e.to_string())
    }
}
