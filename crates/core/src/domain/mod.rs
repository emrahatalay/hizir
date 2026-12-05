//! Pure domain models: no I/O, only data and rules.

mod category;
mod download;
mod error;
mod events;
mod range;
mod settings;
mod source;
mod state;

pub use category::Category;
pub use download::{
    Checkpoint, Checksum, Connections, DownloadId, DownloadRecord, DownloadView, HashAlgorithm,
    NewDownload,
};
pub use error::{EngineError, FailureReason, FetchError, StorageError, StoreError};
pub use events::{LifecycleEvent, ProgressPatch};
pub use range::{ByteRange, UNBOUNDED};
pub use settings::{Language, MINUTES_PER_DAY, QueueWindow, Settings, Theme};
pub use source::{Header, RemoteMeta, SourceRequest, Validator};
pub use state::{DownloadEvent, DownloadState, InvalidTransition};
