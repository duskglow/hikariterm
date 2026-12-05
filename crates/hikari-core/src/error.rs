use thiserror::Error;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("session {0} not found")]
    SessionNotFound(u64),
    #[error("session is closed")]
    Closed,
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Other(String),
}

impl CoreError {
    pub fn other(e: impl std::fmt::Display) -> Self {
        CoreError::Other(e.to_string())
    }
}

pub type Result<T, E = CoreError> = std::result::Result<T, E>;
