use openlark_core::client::ClientError;
use thiserror::Error;

/// Unified error type for `openlark-cli` commands and servers.
#[derive(Debug, Error)]
pub enum CliError {
    #[error("{0}")]
    Message(String),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("remote client error: {0}")]
    Client(#[from] ClientError),
}

impl From<String> for CliError {
    fn from(value: String) -> Self {
        Self::Message(value)
    }
}

impl From<&str> for CliError {
    fn from(value: &str) -> Self {
        Self::Message(value.to_string())
    }
}

pub type CliResult<T> = Result<T, CliError>;
