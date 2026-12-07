use std::{path::Path, sync::Arc};

use crate::domain::StorageError;

/// An open target file. Every call blocks: call it from the writer thread or `spawn_blocking`,
/// never from an async thread.
///
/// Contract: `write_at` is positional and may run concurrently at different offsets;
/// once `sync` returns, everything written before it is durable.
pub trait FileSink: Send + Sync {
    fn write_at(&self, offset: u64, data: &[u8]) -> Result<(), StorageError>;
    /// Returns the number of bytes read; 0 at end of file.
    fn read_at(&self, offset: u64, buffer: &mut [u8]) -> Result<usize, StorageError>;
    fn sync(&self) -> Result<(), StorageError>;
}

/// File system operations (blocking).
pub trait Storage: Send + Sync {
    /// Creates the file and preallocates `size` when known (sparse file if unsupported).
    fn create(&self, path: &Path, size: Option<u64>) -> Result<Arc<dyn FileSink>, StorageError>;
    /// Atomically creates a new file if it does not exist yet; returns `Ok(None)` when `path`
    /// already exists so concurrent downloads can pick a unique name without TOCTOU races.
    fn create_new(
        &self,
        path: &Path,
        size: Option<u64>,
    ) -> Result<Option<Arc<dyn FileSink>>, StorageError>;
    /// Opens an existing file to resume a partial download.
    fn open(&self, path: &Path) -> Result<Arc<dyn FileSink>, StorageError>;
    /// Atomically renames a partial file to its final path on completion.
    fn rename(&self, from: &Path, to: &Path) -> Result<(), StorageError>;
    fn available_space(&self, directory: &Path) -> Result<u64, StorageError>;
    fn exists(&self, path: &Path) -> bool;
    fn remove(&self, path: &Path) -> Result<(), StorageError>;
}
