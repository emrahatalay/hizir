use async_trait::async_trait;

use crate::domain::{Checkpoint, DownloadId, DownloadRecord, DownloadView, Settings, StoreError};

/// Persistence. Contract: every call is atomic; `checkpoint` writes the whole batch in one transaction.
#[async_trait]
pub trait StateStore: Send + Sync {
    /// `record.id` is ignored; the assigned id is returned.
    async fn insert(&self, record: &DownloadRecord) -> Result<DownloadId, StoreError>;
    /// Replaces the whole row, ranges included. Rare: on state changes.
    async fn update(&self, record: &DownloadRecord) -> Result<(), StoreError>;
    async fn checkpoint(&self, batch: &[Checkpoint]) -> Result<(), StoreError>;
    async fn delete(&self, id: DownloadId) -> Result<(), StoreError>;
    async fn load(&self, id: DownloadId) -> Result<Option<DownloadRecord>, StoreError>;
    /// Every download that is neither completed nor cancelled.
    async fn load_unfinished(&self) -> Result<Vec<DownloadRecord>, StoreError>;
    /// Finished downloads, newest first, with ids below `before`.
    async fn page_finished(
        &self,
        before: Option<DownloadId>,
        limit: u32,
    ) -> Result<Vec<DownloadView>, StoreError>;
    async fn load_settings(&self) -> Result<Option<Settings>, StoreError>;
    async fn save_settings(&self, settings: &Settings) -> Result<(), StoreError>;
    /// One-time markers (data migrations already done). Stores without them report `false`.
    async fn load_flag(&self, _key: &str) -> Result<bool, StoreError> {
        Ok(false)
    }
    async fn save_flag(&self, _key: &str) -> Result<(), StoreError> {
        Ok(())
    }
    /// Flushes and closes the underlying persistence resources on shutdown.
    async fn close(&self) {}
}
