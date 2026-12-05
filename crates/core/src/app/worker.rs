//! One connection: claim a part, read the stream, buffer it, hand it to the writer, repeat.

use std::{
    future::poll_fn,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, AtomicU16, AtomicU64, Ordering},
    },
};

use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::{
    backoff::{backoff_delay, random_unit},
    buffers::BufferPool,
    hosts::HostLimiter,
    table::{SegmentTable, Slot},
    writer::WriteCommand,
};
use crate::{
    domain::{
        ByteRange, ConnectionState, ConnectionView, FetchError, SourceRequest, UNBOUNDED, Validator,
    },
    ports::{ByteStream, Fetcher, RateLimiter},
};

/// Size of buffers sent to the writer: fewer syscalls while keeping memory bounded.
pub(crate) const WRITE_BUFFER: usize = 128 * 1024;

/// Context shared by the workers of one download; fixed for the download's lifetime.
pub(crate) struct WorkerContext {
    pub fetcher: Arc<dyn Fetcher>,
    pub sources: Vec<SourceRequest>,
    pub validator: Option<Validator>,
    pub ranged: bool,
    pub table: Arc<SegmentTable>,
    pub writer: mpsc::Sender<WriteCommand>,
    pub pool: Arc<BufferPool>,
    pub limiters: Vec<Arc<dyn RateLimiter>>,
    pub hosts: Arc<HostLimiter>,
    pub cancel: CancellationToken,
    pub max_retries: u8,
    /// How many workers should retire because there are more than the target.
    pub surplus: Arc<AtomicU16>,
    pub active: Arc<AtomicU16>,
}

/// What one connection is doing, read by the progress window. Written only by its worker.
#[derive(Debug)]
pub(crate) struct ConnectionStatus {
    number: u32,
    state: AtomicU8,
    attempt: AtomicU8,
    received: AtomicU64,
    alive: AtomicBool,
}

impl ConnectionStatus {
    pub(crate) fn new(number: u32) -> Self {
        Self {
            number,
            state: AtomicU8::new(STATE_CONNECTING),
            attempt: AtomicU8::new(0),
            received: AtomicU64::new(0),
            alive: AtomicBool::new(true),
        }
    }

    pub(crate) fn is_alive(&self) -> bool {
        self.alive.load(Ordering::Acquire)
    }

    pub(crate) fn view(&self) -> ConnectionView {
        ConnectionView {
            number: self.number,
            state: match self.state.load(Ordering::Acquire) {
                STATE_RECEIVING => ConnectionState::Receiving,
                STATE_RETRYING => ConnectionState::Retrying,
                _ => ConnectionState::Connecting,
            },
            downloaded: self.received.load(Ordering::Relaxed),
            attempt: self.attempt.load(Ordering::Relaxed),
        }
    }

    fn set(&self, state: u8) {
        self.state.store(state, Ordering::Release);
    }
}

const STATE_CONNECTING: u8 = 0;
const STATE_RECEIVING: u8 = 1;
const STATE_RETRYING: u8 = 2;

/// Marks the connection gone however the worker exits.
struct Alive<'a>(&'a ConnectionStatus);

impl Drop for Alive<'_> {
    fn drop(&mut self) {
        self.0.alive.store(false, Ordering::Release);
    }
}

#[derive(Debug)]
pub(crate) enum WorkerExit {
    /// Nothing left to claim or split.
    NoWork,
    Retired,
    Cancelled,
    Throttled,
    Failed(FetchError),
    WriterClosed,
}

enum SlotError {
    Cancelled,
    WriterClosed,
    Fetch(FetchError),
}

pub(crate) async fn run_worker(
    context: Arc<WorkerContext>,
    index: usize,
    status: Arc<ConnectionStatus>,
) -> WorkerExit {
    let _alive = Alive(&status);
    let mut attempt = 0u32;
    let mut source = index % context.sources.len().max(1);
    loop {
        if context.cancel.is_cancelled() {
            return WorkerExit::Cancelled;
        }
        if try_retire(&context.surplus) {
            return WorkerExit::Retired;
        }
        let Some(slot) = context.table.claim() else {
            return WorkerExit::NoWork;
        };
        status.set(STATE_CONNECTING);
        let result = fetch_slot(&context, &slot, source, &status).await;
        context.table.release(&slot);
        match result {
            Ok(()) => {
                attempt = 0;
                status.attempt.store(0, Ordering::Relaxed);
            }
            Err(SlotError::Cancelled) => return WorkerExit::Cancelled,
            Err(SlotError::WriterClosed) => return WorkerExit::WriterClosed,
            Err(SlotError::Fetch(FetchError::Throttled(_)))
                if context.active.load(Ordering::Acquire) > 1 =>
            {
                return WorkerExit::Throttled;
            }
            Err(SlotError::Fetch(error)) => {
                if !error.is_retryable() || attempt >= u32::from(context.max_retries) {
                    return WorkerExit::Failed(error);
                }
                source = (source + 1) % context.sources.len().max(1);
                let delay = backoff_delay(attempt, random_unit());
                attempt += 1;
                status
                    .attempt
                    .store(u8::try_from(attempt).unwrap_or(u8::MAX), Ordering::Relaxed);
                status.set(STATE_RETRYING);
                tokio::select! {
                    () = context.cancel.cancelled() => return WorkerExit::Cancelled,
                    () = tokio::time::sleep(delay) => {}
                }
            }
        }
    }
}

fn try_retire(surplus: &AtomicU16) -> bool {
    let mut current = surplus.load(Ordering::Acquire);
    while current > 0 {
        match surplus.compare_exchange_weak(
            current,
            current - 1,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            Ok(_) => return true,
            Err(actual) => current = actual,
        }
    }
    false
}

async fn fetch_slot(
    context: &WorkerContext,
    slot: &Arc<Slot>,
    source: usize,
    status: &ConnectionStatus,
) -> Result<(), SlotError> {
    let mut start = slot.fetched.load(Ordering::Acquire);
    let end = slot.end();
    if start >= end {
        return Ok(());
    }
    if !context.ranged && start > 0 {
        // Without range support a retry can only start over; rewriting identical bytes is
        // harmless and the writer does not count them twice.
        start = 0;
        slot.fetched.store(0, Ordering::Release);
    }
    let request = &context.sources[source];
    let host = request.url.host_str().unwrap_or_default().to_owned();
    let _permit = tokio::select! {
        () = context.cancel.cancelled() => return Err(SlotError::Cancelled),
        permit = context.hosts.acquire(&host) => permit,
    };
    let range = context.ranged.then(|| ByteRange::new(start, end));
    let stream = tokio::select! {
        () = context.cancel.cancelled() => return Err(SlotError::Cancelled),
        result = context.fetcher.fetch(request, range, context.validator.as_ref()) => {
            result.map_err(SlotError::Fetch)?
        }
    };
    status.set(STATE_RECEIVING);
    pump(context, slot, stream, start, status).await
}

/// Reads the stream into buffers for the writer. Stops at the boundary if the part shrinks.
async fn pump(
    context: &WorkerContext,
    slot: &Arc<Slot>,
    mut stream: ByteStream,
    start: u64,
    status: &ConnectionStatus,
) -> Result<(), SlotError> {
    // Taken from the pool on the first byte, so idle or connecting workers hold no buffer.
    let mut buffer = Vec::new();
    let mut buffer_offset = start;
    let mut fetched = start;
    loop {
        let item = tokio::select! {
            biased;
            () = context.cancel.cancelled() => return Err(SlotError::Cancelled),
            item = poll_fn(|cx| stream.as_mut().poll_next(cx)) => item,
        };
        let chunk = match item {
            None => break,
            Some(Ok(chunk)) => chunk,
            Some(Err(error)) => {
                flush(context, slot, &mut buffer, buffer_offset).await?;
                return Err(SlotError::Fetch(error));
            }
        };
        let end = slot.end();
        let take = usize::try_from(end.saturating_sub(fetched))
            .map_or(chunk.len(), |left| left.min(chunk.len()));
        throttle(context, take).await?;
        fetched += take as u64;
        slot.fetched.store(fetched, Ordering::Release);
        status.received.fetch_add(take as u64, Ordering::Relaxed);
        // Fill fixed-size buffers; a chunk may straddle two of them.
        let mut data = &chunk[..take];
        while !data.is_empty() {
            if buffer.capacity() == 0 {
                buffer = context.pool.take();
            }
            let room = context.pool.buffer_size() - buffer.len();
            let (now, rest) = data.split_at(room.min(data.len()));
            buffer.extend_from_slice(now);
            data = rest;
            if buffer.len() == context.pool.buffer_size() {
                buffer_offset = flush(context, slot, &mut buffer, buffer_offset).await?;
            }
        }
        if fetched >= end {
            flush(context, slot, &mut buffer, buffer_offset).await?;
            return Ok(());
        }
    }
    flush(context, slot, &mut buffer, buffer_offset).await?;
    let end = slot.end();
    if end == UNBOUNDED {
        // A stream of unknown size ended normally: now the part's end is known.
        slot.end.store(fetched, Ordering::Release);
        return Ok(());
    }
    if fetched < end {
        return Err(SlotError::Fetch(FetchError::ShortRead {
            expected: end - start,
            received: fetched - start,
        }));
    }
    Ok(())
}

async fn throttle(context: &WorkerContext, bytes: usize) -> Result<(), SlotError> {
    let bytes = u32::try_from(bytes).unwrap_or(u32::MAX);
    for limiter in &context.limiters {
        // Check first, so an unlimited limiter costs no boxed future per chunk.
        if limiter.is_limited() {
            tokio::select! {
                () = context.cancel.cancelled() => return Err(SlotError::Cancelled),
                () = limiter.acquire(bytes) => {}
            }
        }
    }
    Ok(())
}

/// Hands the filled buffer to the writer and returns the offset right after it.
async fn flush(
    context: &WorkerContext,
    slot: &Arc<Slot>,
    buffer: &mut Vec<u8>,
    offset: u64,
) -> Result<u64, SlotError> {
    if buffer.is_empty() {
        return Ok(offset);
    }
    // The next buffer is taken lazily, when data arrives.
    let bytes = std::mem::take(buffer);
    let next = offset + bytes.len() as u64;
    let command = WriteCommand::Data {
        slot: Arc::clone(slot),
        offset,
        bytes,
    };
    context
        .writer
        .send(command)
        .await
        .map_err(|_| SlotError::WriterClosed)?;
    Ok(next)
}
