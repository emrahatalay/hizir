//! Hızır adapters: concrete implementations of the `hizir-core` ports.

mod clock;
mod credentials;
mod digest;
mod http;
mod media;
mod rate;
mod sqlite;
mod storage;

pub use clock::SystemClock;
pub use credentials::{MemoryCredentialStore, SystemCredentialStore};
pub use digest::StandardDigests;
pub use http::{HttpConfig, HttpFetcher};
pub use media::{
    FfmpegMuxer, ManifestResolver, SegmentedFetcher, ToolFinder, YtDlpResolver, dash_stream_url,
    hls_stream_url,
};
pub use rate::{TokenBucket, TokenBucketFactory};
pub use sqlite::SqliteStore;
pub use storage::LocalStorage;
