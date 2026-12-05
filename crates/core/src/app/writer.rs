//! One writer per download keeps blocking disk I/O off the async threads.
//! The bounded channel gives backpressure: a slow disk slows network reads too.

use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use tokio::{
    sync::{mpsc, oneshot},
    task::JoinHandle,
};

use super::{buffers::BufferPool, table::Slot};
use crate::{domain::StorageError, ports::FileSink};

pub(crate) enum WriteCommand {
    Data {
        slot: Arc<Slot>,
        offset: u64,
        /// A pool buffer; it goes back to the pool once written.
        bytes: Vec<u8>,
    },
    /// Make every write so far durable with `fsync`.
    Sync(oneshot::Sender<Result<(), String>>),
}

pub(crate) struct Writer {
    pub sender: mpsc::Sender<WriteCommand>,
    pub handle: JoinHandle<Result<(), StorageError>>,
}

/// `downloaded` grows only by bytes actually written and inside the part's bounds.
pub(crate) fn spawn_writer(
    sink: Arc<dyn FileSink>,
    downloaded: Arc<AtomicU64>,
    pool: Arc<BufferPool>,
    capacity: usize,
) -> Writer {
    let (sender, mut receiver) = mpsc::channel(capacity);
    let handle = tokio::task::spawn_blocking(move || {
        while let Some(command) = receiver.blocking_recv() {
            match command {
                WriteCommand::Data {
                    slot,
                    offset,
                    bytes,
                } => {
                    write_clamped(&*sink, &slot, offset, &bytes, &downloaded)?;
                    pool.give(bytes);
                }
                WriteCommand::Sync(reply) => {
                    let _ = reply.send(sink.sync().map_err(|error| error.to_string()));
                }
            }
        }
        sink.sync()
    });
    Writer { sender, handle }
}

fn write_clamped(
    sink: &dyn FileSink,
    slot: &Slot,
    offset: u64,
    bytes: &[u8],
    downloaded: &AtomicU64,
) -> Result<(), StorageError> {
    let limit = slot.end().saturating_sub(offset);
    let length = usize::try_from(limit).map_or(bytes.len(), |limit| limit.min(bytes.len()));
    if length == 0 {
        return Ok(());
    }
    sink.write_at(offset, &bytes[..length])?;
    let new_end = offset + length as u64;
    let previous = slot.written.fetch_max(new_end, Ordering::AcqRel);
    if new_end > previous {
        downloaded.fetch_add(new_end - previous.max(offset), Ordering::Relaxed);
    }
    Ok(())
}
