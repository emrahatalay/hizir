use std::path::{Path, PathBuf};

use async_trait::async_trait;

use crate::domain::{MediaError, MediaJob, MediaKind, MediaQuery, ResolvedMedia, StoreError};

/// Turns a stream manifest or a video page into downloadable options.
///
/// Contract: options are ordered best first; encrypted (DRM) renditions are never offered;
/// live streams yield `MediaError::Live`.
#[async_trait]
pub trait MediaResolver: Send + Sync {
    fn supports(&self, kind: MediaKind) -> bool;
    async fn resolve(&self, query: &MediaQuery) -> Result<ResolvedMedia, MediaError>;
}

/// Combines tracks or changes the container without re-encoding (ffmpeg `-c copy`).
#[async_trait]
pub trait Muxer: Send + Sync {
    /// Whether the tool is installed right now.
    fn available(&self) -> bool;
    /// Writes `name` (or `name (2)`, … if taken) in `directory` from `inputs`, video first.
    /// Returns the file name used and its size in bytes.
    async fn mux(
        &self,
        inputs: &[PathBuf],
        directory: &Path,
        name: &str,
    ) -> Result<(String, u64), MediaError>;
    /// Deletes files (the parts after a successful mux).
    async fn remove(&self, paths: &[PathBuf]);
}

/// Persistence of pending media jobs, so a combine step survives a restart.
#[async_trait]
pub trait MediaJobStore: Send + Sync {
    /// `job.id` is ignored; the assigned id is returned.
    async fn insert_job(&self, job: &MediaJob) -> Result<i64, StoreError>;
    async fn set_job_error(&self, id: i64, error: Option<&str>) -> Result<(), StoreError>;
    async fn delete_job(&self, id: i64) -> Result<(), StoreError>;
    async fn load_jobs(&self) -> Result<Vec<MediaJob>, StoreError>;
}
