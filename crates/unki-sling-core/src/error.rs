//! Typed core errors.

use std::path::PathBuf;

/// Convenient result alias for the core crate.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// All errors surfaced by the core engine.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("configuration error: {0}")]
    Config(String),

    #[error("database error: {0}")]
    Database(#[from] rusqlite::Error),

    #[error("i/o error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("i/o error: {0}")]
    IoPlain(#[from] std::io::Error),

    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    #[error("invalid path {path:?}: {reason}")]
    InvalidPath { path: String, reason: String },

    #[error("source planning failed: {0}")]
    Source(String),

    #[error("ssh error: {0}")]
    Ssh(String),

    #[error("authentication failed for {user}@{host}")]
    AuthFailed { user: String, host: String },

    #[error("host key verification failed: {0}")]
    HostKey(String),

    #[error("remote command failed (exit {status}): {command}")]
    RemoteCommand {
        command: String,
        status: u32,
        stdout: String,
        stderr: String,
    },

    #[error("deploy aborted: {0}")]
    Deploy(String),

    #[error("drift detected: {0}")]
    Drift(String),

    #[error("check failed: {0}")]
    CheckFailed(String),

    #[error("operation cancelled")]
    Cancelled,

    #[error("not found: {0}")]
    NotFound(String),

    #[error("invalid input: {0}")]
    InvalidInput(String),

    #[error("secret error: {0}")]
    Secret(String),

    #[error("watch error: {0}")]
    Watch(String),

    #[error("health check failed: {0}")]
    Health(String),

    #[error("{0}")]
    Other(String),
}

impl Error {
    /// Attach a path to an I/O error.
    pub fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Error::Io {
            path: path.into(),
            source,
        }
    }

    /// True when the error is the result of user cancellation.
    pub fn is_cancelled(&self) -> bool {
        matches!(self, Error::Cancelled)
    }
}

impl From<russh::Error> for Error {
    fn from(value: russh::Error) -> Self {
        Error::Ssh(value.to_string())
    }
}
