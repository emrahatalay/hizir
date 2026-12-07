//! Pure domain models: no I/O, only data and rules.

mod category;
mod details;
mod download;
mod error;
mod events;
mod grabber;
mod media;
mod range;
mod settings;
mod source;
mod state;

pub use category::Category;
pub use details::{
    ConnectionState, ConnectionView, DownloadDetails, Phase, QuotaStatus, SegmentView,
};
pub use download::{
    Checkpoint, Checksum, Connections, DownloadGroup, DownloadId, DownloadPreview, DownloadRecord,
    DownloadView, HashAlgorithm, NewDownload, PARTIAL_EXTENSION, partial_file_name,
};
pub use error::{EngineError, FailureReason, FetchError, StorageError, StoreError};
pub use events::{LifecycleEvent, ProgressPatch};
pub use grabber::{FoundLink, GrabOptions, GrabProgress, extract_links, looks_like_page};
pub use media::{
    ChoiceKind, ChoiceNote, MediaChoice, MediaError, MediaInfo, MediaJob, MediaKind, MediaOption,
    MediaPlan, MediaQuery, MediaStream, ResolvedMedia,
};
pub use range::{ByteRange, UNBOUNDED};
pub use settings::{
    CustomCategory, EVERY_DAY, Language, MINUTES_PER_DAY, Queue, QueueWindow, Settings, SiteLogin,
    Theme, VirusScan,
};
pub use source::{Header, RemoteMeta, SourceRequest, Validator};
pub use state::{DownloadEvent, DownloadState, InvalidTransition};
