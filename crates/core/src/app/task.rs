//! Runs one download from probe to completion: prepares the file, supervises workers,
//! checkpoints on request and hashes the contiguous prefix as it grows.

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, AtomicU8, AtomicU16, AtomicU64, Ordering},
    },
};

use tokio::{
    sync::{Notify, oneshot},
    task::JoinSet,
};
use tokio_util::sync::CancellationToken;
use url::Url;

use super::{
    backoff::{backoff_delay, random_unit},
    buffers::BufferPool,
    engine::Inner,
    planner::{MIN_SPLIT, initial_plan},
    table::SegmentTable,
    worker::{ConnectionStatus, WRITE_BUFFER, WorkerContext, WorkerExit, run_worker},
    writer::{WriteCommand, Writer, spawn_writer},
};
use crate::{
    domain::{
        ByteRange, Checkpoint, ConnectionView, DownloadRecord, FailureReason, FetchError, Phase,
        RemoteMeta, SegmentView, SourceRequest, StorageError, UNBOUNDED,
    },
    ports::{Digest, Fetcher, FileSink, RateLimiter},
};

/// Write commands queued per download. With 256 KiB buffers this caps queued data at 1 MiB.
const WRITER_QUEUE: usize = 4;
const HASH_READ_SIZE: usize = 1024 * 1024;

/// State shared between a running task, its workers and the central tick.
#[derive(Debug, Default)]
pub(crate) struct TaskShared {
    pub downloaded: Arc<AtomicU64>,
    pub size: AtomicU64,
    /// Target connection count, set by the tick (adaptive) or fixed at start.
    pub desired: AtomicU16,
    pub active: Arc<AtomicU16>,
    pub surplus: Arc<AtomicU16>,
    /// A worker was told to slow down since the last tick.
    pub throttled: AtomicBool,
    pub checkpoint_requested: AtomicBool,
    /// Wakes the supervisor: target changed or checkpoint requested.
    pub wake: Notify,
    /// For the progress window: see [`TaskShared::phase`].
    pub(crate) phase: AtomicU8,
    pub(crate) attempt: AtomicU8,
    pub(crate) table: Mutex<Option<Arc<SegmentTable>>>,
    pub(crate) connections: Mutex<Vec<Arc<ConnectionStatus>>>,
}

const PHASE_CONNECTING: u8 = 0;
const PHASE_RECEIVING: u8 = 1;
const PHASE_RETRYING: u8 = 2;
const PHASE_VERIFYING: u8 = 3;

impl TaskShared {
    pub fn phase(&self) -> (Phase, u8) {
        let phase = match self.phase.load(Ordering::Acquire) {
            PHASE_RECEIVING => Phase::Receiving,
            PHASE_RETRYING => Phase::Retrying,
            PHASE_VERIFYING => Phase::Verifying,
            _ => Phase::Connecting,
        };
        (phase, self.attempt.load(Ordering::Relaxed))
    }

    /// Unfinished parts, or `None` before the file is prepared.
    pub fn segments(&self) -> Option<Vec<SegmentView>> {
        self.table
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map(|table| table.segments())
    }

    /// Open connections in the order they were opened.
    pub fn connections(&self) -> Vec<ConnectionView> {
        self.connections
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter(|status| status.is_alive())
            .map(|status| status.view())
            .collect()
    }

    fn set_phase(&self, phase: u8) {
        self.phase.store(phase, Ordering::Release);
    }

    fn add_connection(&self, status: Arc<ConnectionStatus>) {
        let mut connections = self
            .connections
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        connections.retain(|status| status.is_alive());
        connections.push(status);
    }
}

#[derive(Debug)]
pub(crate) enum Outcome {
    Completed,
    /// The cancellation token fired; the engine knows why (pause, cancel, shutdown...).
    Stopped,
    Failed(FailureReason),
}

#[derive(Debug)]
pub(crate) struct TaskResult {
    pub record: DownloadRecord,
    pub outcome: Outcome,
}

struct Prepared {
    fetcher: Arc<dyn Fetcher>,
    sources: Vec<SourceRequest>,
    sink: Arc<dyn FileSink>,
    ranges: Vec<ByteRange>,
}

enum PrepareError {
    Stopped,
    Failed(FailureReason),
}

impl From<FetchError> for PrepareError {
    fn from(error: FetchError) -> Self {
        Self::Failed(error.into())
    }
}

impl From<StorageError> for PrepareError {
    fn from(error: StorageError) -> Self {
        Self::Failed(error.into())
    }
}

pub(crate) async fn run(
    inner: Arc<Inner>,
    mut record: DownloadRecord,
    cancel: CancellationToken,
    shared: Arc<TaskShared>,
    limiter: Arc<dyn RateLimiter>,
) -> TaskResult {
    let prepared = match prepare(&inner, &mut record, &cancel, &shared).await {
        Ok(prepared) => prepared,
        Err(PrepareError::Stopped) => {
            return TaskResult {
                record,
                outcome: Outcome::Stopped,
            };
        }
        Err(PrepareError::Failed(reason)) => {
            return TaskResult {
                record,
                outcome: Outcome::Failed(reason),
            };
        }
    };
    inner.on_prepared(&record).await;
    let outcome = download(&inner, &mut record, prepared, cancel, &shared, limiter).await;
    TaskResult { record, outcome }
}

async fn prepare(
    inner: &Inner,
    record: &mut DownloadRecord,
    cancel: &CancellationToken,
    shared: &TaskShared,
) -> Result<Prepared, PrepareError> {
    let primary = record
        .sources
        .first()
        .cloned()
        .ok_or_else(|| PrepareError::Failed(FailureReason::Unsupported("no source".into())))?;
    let fetcher = inner.deps.fetchers.find(&primary).ok_or_else(|| {
        PrepareError::Failed(FailureReason::Unsupported(primary.scheme().to_owned()))
    })?;
    let settings = inner.settings();
    let mut sources: Vec<SourceRequest> = record
        .sources
        .iter()
        .map(|url| SourceRequest {
            url: url.clone(),
            headers: settings.headers_for(url, &record.headers),
        })
        .collect();
    let retries = inner.settings().max_retries;
    let meta = probe_with_retry(&*fetcher, &sources[0], retries, cancel, shared).await?;
    sources[0].url = meta.effective_url.clone();
    sources = keep_matching_mirrors(&*fetcher, sources, &meta, cancel).await?;

    let resumable = record.has_progress()
        && meta.accepts_ranges
        && meta.size == record.size
        && record.validator.matches(&meta.validator)
        && record
            .target_path()
            .is_some_and(|path| inner.deps.storage.exists(&path));
    if record.has_progress() && !resumable {
        if meta.accepts_ranges && meta.size.is_some() && meta.size == record.size {
            return Err(PrepareError::Failed(FailureReason::SourceChanged));
        }
        // No range support or a different size: the only way forward is from scratch.
        if let Some(path) = record.target_path() {
            let _ = inner.deps.storage.remove(&path);
        }
        record.reset_progress();
        record.file_name = None;
    }

    let desired = shared.desired.load(Ordering::Acquire);
    let (sink, ranges) = if resumable {
        let path = record.target_path().unwrap_or_default();
        let storage = Arc::clone(&inner.deps.storage);
        let sink = blocking(move || storage.open(&path)).await?;
        let ranges = if meta.accepts_ranges {
            record.remaining.clone()
        } else {
            Vec::new()
        };
        (sink, ranges)
    } else {
        create_file(inner, record, &meta, desired).await?
    };
    Ok(Prepared {
        fetcher,
        sources,
        sink,
        ranges,
    })
}

/// The first request is retried like any segment: a busy server or a dropped connection
/// must not fail the whole download.
async fn probe_with_retry(
    fetcher: &dyn Fetcher,
    source: &SourceRequest,
    retries: u8,
    cancel: &CancellationToken,
    shared: &TaskShared,
) -> Result<RemoteMeta, PrepareError> {
    let mut attempt = 0u32;
    loop {
        match stoppable(cancel, fetcher.probe(source)).await? {
            Ok(meta) => return Ok(meta),
            Err(error) if error.is_retryable() && attempt < u32::from(retries) => {
                shared.attempt.store(
                    u8::try_from(attempt + 1).unwrap_or(u8::MAX),
                    Ordering::Relaxed,
                );
                shared.set_phase(PHASE_RETRYING);
                stoppable(
                    cancel,
                    tokio::time::sleep(backoff_delay(attempt, random_unit())),
                )
                .await?;
                attempt += 1;
                shared.set_phase(PHASE_CONNECTING);
            }
            Err(error) => return Err(error.into()),
        }
    }
}

async fn keep_matching_mirrors(
    fetcher: &dyn Fetcher,
    sources: Vec<SourceRequest>,
    primary: &RemoteMeta,
    cancel: &CancellationToken,
) -> Result<Vec<SourceRequest>, PrepareError> {
    let mut kept = Vec::with_capacity(sources.len());
    for (index, mut source) in sources.into_iter().enumerate() {
        if index == 0 {
            kept.push(source);
            continue;
        }
        // A mirror that fails or serves different content is dropped, not fatal.
        if let Ok(meta) = stoppable(cancel, fetcher.probe(&source)).await?
            && meta.same_content(primary)
            && meta.accepts_ranges == primary.accepts_ranges
        {
            source.url = meta.effective_url;
            kept.push(source);
        }
    }
    Ok(kept)
}

async fn create_file(
    inner: &Inner,
    record: &mut DownloadRecord,
    meta: &RemoteMeta,
    desired: u16,
) -> Result<(Arc<dyn FileSink>, Vec<ByteRange>), PrepareError> {
    record.size = meta.size;
    record.accepts_ranges = meta.accepts_ranges && meta.size.is_some();
    record.validator = meta.validator.clone();
    let wanted = record
        .file_name
        .clone()
        .or_else(|| meta.file_name.clone())
        .unwrap_or_else(|| file_name_from_url(&meta.effective_url));
    let storage = Arc::clone(&inner.deps.storage);
    let directory = record.directory.clone();
    let size = meta.size;
    let (name, sink) = blocking(move || -> Result<_, StorageError> {
        if let Some(size) = size {
            let available = storage.available_space(&directory)?;
            if available < size {
                return Err(StorageError::InsufficientSpace {
                    needed: size,
                    available,
                });
            }
        }
        let name = unique_name(&*storage, &directory, &sanitize(&wanted));
        let sink = storage.create(&directory.join(&name), size)?;
        Ok((name, sink))
    })
    .await?;
    record.file_name = Some(name);
    record.downloaded = 0;
    let end = meta.size.unwrap_or(UNBOUNDED);
    record.remaining = if end == 0 {
        Vec::new()
    } else {
        vec![ByteRange::new(0, end)]
    };
    let ranges = match meta.size {
        Some(size) if record.accepts_ranges => initial_plan(size, desired, MIN_SPLIT),
        _ => record.remaining.clone(),
    };
    Ok((sink, ranges))
}

async fn download(
    inner: &Arc<Inner>,
    record: &mut DownloadRecord,
    prepared: Prepared,
    cancel: CancellationToken,
    shared: &Arc<TaskShared>,
    limiter: Arc<dyn RateLimiter>,
) -> Outcome {
    let Prepared {
        fetcher,
        sources,
        sink,
        ranges,
    } = prepared;
    let size = record.size;
    shared
        .size
        .store(size.unwrap_or(UNBOUNDED), Ordering::Release);
    shared
        .downloaded
        .store(record.downloaded, Ordering::Release);
    if !record.accepts_ranges {
        shared.desired.store(1, Ordering::Release);
    }
    let table = Arc::new(SegmentTable::new(ranges, MIN_SPLIT));
    *shared.table.lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::clone(&table));
    shared.attempt.store(0, Ordering::Relaxed);
    shared.set_phase(PHASE_RECEIVING);
    let pool = Arc::new(BufferPool::new(WRITE_BUFFER));
    let Writer { sender, handle } = spawn_writer(
        Arc::clone(&sink),
        Arc::clone(&shared.downloaded),
        Arc::clone(&pool),
        WRITER_QUEUE,
    );
    let max_retries = inner.settings().max_retries;
    let context = Arc::new(WorkerContext {
        fetcher,
        sources,
        validator: (!record.validator.is_empty()).then(|| record.validator.clone()),
        ranged: record.accepts_ranges,
        table: Arc::clone(&table),
        writer: sender,
        pool,
        limiters: vec![Arc::clone(&inner.global_limiter), limiter],
        hosts: Arc::clone(&inner.hosts),
        cancel: cancel.clone(),
        max_retries,
        surplus: Arc::clone(&shared.surplus),
        active: Arc::clone(&shared.active),
    });
    let mut hasher = record.checksum.as_ref().map(|checksum| HashProgress {
        digest: inner.deps.digests.create(checksum.algorithm),
        hashed: 0,
    });

    let failure = supervise(inner, record, &context, &table, shared, &sink, &mut hasher).await;
    let writer = context.writer.clone();
    drop(context);
    drop(writer);
    let written = handle.await;

    record.remaining = table.unwritten();
    record.downloaded = shared.downloaded.load(Ordering::Acquire);
    match written {
        Ok(Ok(())) => {}
        Ok(Err(error)) => return Outcome::Failed(error.into()),
        Err(join) => return Outcome::Failed(FailureReason::Storage(join.to_string())),
    }
    if cancel.is_cancelled() {
        return Outcome::Stopped;
    }
    if !table.is_complete() {
        return Outcome::Failed(
            failure.unwrap_or_else(|| FailureReason::Network("incomplete".into())),
        );
    }
    if size.is_none() {
        record.size = Some(record.downloaded);
    }
    shared.set_phase(PHASE_VERIFYING);
    verify_checksum(record, &sink, hasher).await
}

async fn verify_checksum(
    record: &DownloadRecord,
    sink: &Arc<dyn FileSink>,
    hasher: Option<HashProgress>,
) -> Outcome {
    let (Some(mut progress), Some(checksum)) = (hasher, record.checksum.as_ref()) else {
        return Outcome::Completed;
    };
    let size = record.size.unwrap_or(record.downloaded);
    let sink = Arc::clone(sink);
    let digest = blocking(move || {
        progress.advance(&*sink, size)?;
        Ok::<_, StorageError>(progress.digest.finish_hex())
    })
    .await;
    match digest {
        Ok(hex) if hex.eq_ignore_ascii_case(checksum.expected.trim()) => Outcome::Completed,
        Ok(_) => Outcome::Failed(FailureReason::ChecksumMismatch),
        Err(error) => Outcome::Failed(error.into()),
    }
}

/// Keeps `desired` workers running until the work is done, everyone stopped or cancelled.
/// Returns the last worker failure, if any.
async fn supervise(
    inner: &Arc<Inner>,
    record: &DownloadRecord,
    context: &Arc<WorkerContext>,
    table: &Arc<SegmentTable>,
    shared: &Arc<TaskShared>,
    sink: &Arc<dyn FileSink>,
    hasher: &mut Option<HashProgress>,
) -> Option<FailureReason> {
    let mut workers = JoinSet::new();
    let mut spawned = 0usize;
    let mut exhausted = false;
    let mut failure = None;
    loop {
        let desired = usize::from(shared.desired.load(Ordering::Acquire).max(1));
        while !exhausted && workers.len() < desired && !context.cancel.is_cancelled() {
            let status = Arc::new(ConnectionStatus::new(
                u32::try_from(spawned + 1).unwrap_or(u32::MAX),
            ));
            shared.add_connection(Arc::clone(&status));
            workers.spawn(run_worker(Arc::clone(context), spawned, status));
            spawned += 1;
        }
        let surplus = workers.len().saturating_sub(desired);
        shared.surplus.store(
            u16::try_from(surplus).unwrap_or(u16::MAX),
            Ordering::Release,
        );
        shared.active.store(
            u16::try_from(workers.len()).unwrap_or(u16::MAX),
            Ordering::Release,
        );
        if workers.is_empty() {
            return failure;
        }
        tokio::select! {
            joined = workers.join_next() => {
                match joined {
                    Some(Ok(WorkerExit::NoWork | WorkerExit::Retired | WorkerExit::Cancelled) | Err(_)) | None => {
                        exhausted |= matches!(joined, Some(Ok(WorkerExit::NoWork)));
                    }
                    Some(Ok(WorkerExit::Throttled)) => {
                        shared.throttled.store(true, Ordering::Release);
                        let remaining = u16::try_from(workers.len()).unwrap_or(u16::MAX).max(1);
                        shared.desired.fetch_min(remaining, Ordering::AcqRel);
                    }
                    Some(Ok(WorkerExit::Failed(error))) => failure = Some(error.into()),
                    Some(Ok(WorkerExit::WriterClosed)) => context.cancel.cancel(),
                }
            }
            () = shared.wake.notified() => {
                if shared.checkpoint_requested.swap(false, Ordering::AcqRel) {
                    checkpoint(inner, record, context, table, shared).await;
                    advance_hash(table, shared, sink, hasher).await;
                }
            }
        }
    }
}

/// Snapshot first, then `fsync`, then persist: the database never claims bytes that a crash
/// could still lose.
async fn checkpoint(
    inner: &Inner,
    record: &DownloadRecord,
    context: &WorkerContext,
    table: &SegmentTable,
    shared: &TaskShared,
) {
    let snapshot = Checkpoint {
        id: record.id,
        downloaded: shared.downloaded.load(Ordering::Acquire),
        remaining: table.unwritten(),
    };
    let (reply, synced) = oneshot::channel();
    if context
        .writer
        .send(WriteCommand::Sync(reply))
        .await
        .is_err()
    {
        return;
    }
    if matches!(synced.await, Ok(Ok(()))) {
        inner.queue_checkpoint(snapshot);
    }
}

struct HashProgress {
    digest: Box<dyn Digest>,
    hashed: u64,
}

impl HashProgress {
    /// Hashes `[hashed, upto)` by reading back from the file, which is still in the page cache.
    fn advance(&mut self, sink: &dyn FileSink, upto: u64) -> Result<(), StorageError> {
        let mut buffer = vec![0u8; HASH_READ_SIZE];
        while self.hashed < upto {
            let wanted = usize::try_from(upto - self.hashed)
                .map_or(HASH_READ_SIZE, |left| left.min(HASH_READ_SIZE));
            let read = sink.read_at(self.hashed, &mut buffer[..wanted])?;
            if read == 0 {
                break;
            }
            self.digest.update(&buffer[..read]);
            self.hashed += read as u64;
        }
        Ok(())
    }
}

async fn advance_hash(
    table: &SegmentTable,
    shared: &TaskShared,
    sink: &Arc<dyn FileSink>,
    hasher: &mut Option<HashProgress>,
) {
    let Some(mut progress) = hasher.take() else {
        return;
    };
    let upto = table.contiguous_prefix(shared.size.load(Ordering::Acquire));
    let sink = Arc::clone(sink);
    let result = tokio::task::spawn_blocking(move || {
        let outcome = progress.advance(&*sink, upto);
        (progress, outcome)
    })
    .await;
    // On a read error the final pass simply re-reads from where hashing stopped.
    if let Ok((progress, _)) = result {
        *hasher = Some(progress);
    }
}

async fn stoppable<T>(
    cancel: &CancellationToken,
    future: impl Future<Output = T>,
) -> Result<T, PrepareError> {
    tokio::select! {
        () = cancel.cancelled() => Err(PrepareError::Stopped),
        value = future => Ok(value),
    }
}

async fn blocking<T, E>(work: impl FnOnce() -> Result<T, E> + Send + 'static) -> Result<T, E>
where
    T: Send + 'static,
    E: From<StorageError> + Send + 'static,
{
    tokio::task::spawn_blocking(work)
        .await
        .unwrap_or_else(
            |join| Err(StorageError::Io(std::io::Error::other(join.to_string())).into()),
        )
}

pub(crate) fn file_name_from_url(url: &Url) -> String {
    url.path_segments()
        .and_then(|mut segments| segments.next_back().map(str::to_owned))
        .filter(|name| !name.is_empty())
        .map_or_else(
            || {
                url.host_str()
                    .map_or_else(|| "download".into(), |host| format!("{host}.html"))
            },
            |name| percent_decode(&name),
        )
}

fn percent_decode(text: &str) -> String {
    percent_encoding::percent_decode_str(text)
        .decode_utf8_lossy()
        .into_owned()
}

/// Removes characters that are invalid in file names on any of the three platforms.
pub(crate) fn sanitize(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_end_matches('.').trim();
    if trimmed.is_empty() {
        "download".into()
    } else {
        trimmed.to_owned()
    }
}

fn unique_name(storage: &dyn crate::ports::Storage, directory: &Path, name: &str) -> String {
    if !storage.exists(&directory.join(name)) {
        return name.to_owned();
    }
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem, format!(".{extension}")),
        _ => (name, String::new()),
    };
    (1..10_000)
        .map(|index| format!("{stem} ({index}){extension}"))
        .find(|candidate| !storage.exists(&PathBuf::from(directory).join(candidate)))
        .unwrap_or_else(|| name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_from_urls() {
        let url = Url::parse("https://example.com/files/My%20File.zip?x=1").unwrap();
        assert_eq!(file_name_from_url(&url), "My File.zip");
        let root = Url::parse("https://example.com/").unwrap();
        assert_eq!(file_name_from_url(&root), "example.com.html");
    }

    #[test]
    fn sanitizes_reserved_characters() {
        assert_eq!(sanitize("a/b:c?.txt"), "a_b_c_.txt");
        assert_eq!(sanitize("  ..  "), "download");
        assert_eq!(sanitize("name."), "name");
    }
}
