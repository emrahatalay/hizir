use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::{DownloadId, InvalidTransition};

/// Errors a `Fetcher` may return.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum FetchError {
    #[error("server returned {0}")]
    Http(u16),
    /// 429/503: the server wants us to slow down; the connection count is reduced.
    #[error("server busy ({0})")]
    Throttled(u16),
    #[error("source changed")]
    SourceChanged,
    #[error("network error: {0}")]
    Network(String),
    #[error("short read: expected {expected} bytes, received {received}")]
    ShortRead { expected: u64, received: u64 },
    #[error("unsupported: {0}")]
    Unsupported(String),
}

impl FetchError {
    /// Transient errors worth retrying.
    pub const fn is_retryable(&self) -> bool {
        match self {
            Self::Network(_) | Self::ShortRead { .. } | Self::Throttled(_) => true,
            Self::Http(status) => *status >= 500 || *status == 408,
            Self::SourceChanged | Self::Unsupported(_) => false,
        }
    }
}

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("disk error: {0}")]
    Io(#[from] std::io::Error),
    #[error("not enough disk space: {needed} bytes needed, {available} available")]
    InsufficientSpace { needed: u64, available: u64 },
}

#[derive(Debug, Clone, Error)]
pub enum StoreError {
    #[error("database error: {0}")]
    Backend(String),
    #[error("record not found: {0:?}")]
    NotFound(DownloadId),
}

/// Why a download failed; persisted and shown to the user (localized by the UI).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "detail", rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum FailureReason {
    Network(String),
    Http(u16),
    SourceChanged,
    InsufficientSpace,
    ChecksumMismatch,
    Storage(String),
    Unsupported(String),
}

impl From<FetchError> for FailureReason {
    fn from(error: FetchError) -> Self {
        match error {
            FetchError::Http(status) | FetchError::Throttled(status) => Self::Http(status),
            FetchError::SourceChanged => Self::SourceChanged,
            FetchError::Unsupported(message) => Self::Unsupported(message),
            other => Self::Network(other.to_string()),
        }
    }
}

impl From<StorageError> for FailureReason {
    fn from(error: StorageError) -> Self {
        match error {
            StorageError::InsufficientSpace { .. } => Self::InsufficientSpace,
            StorageError::Io(error) => Self::Storage(error.to_string()),
        }
    }
}

/// Errors of the engine's public API.
#[derive(Debug, Error)]
pub enum EngineError {
    #[error("download not found: {0:?}")]
    NotFound(DownloadId),
    #[error(transparent)]
    InvalidTransition(#[from] InvalidTransition),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("invalid input: {0}")]
    InvalidInput(String),
}
