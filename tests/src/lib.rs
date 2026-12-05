//! Local HTTP test server with Range support and fault injection.
//!
//! Content is generated from the offset, so files of any size (even 1 GiB for benchmarks)
//! cost no memory and their expected hash is computable.
//!
//! URL: `/files/{size}/{name}` with optional query parameters:
//! - `norange=1`: ignore `Range` and always send the full body.
//! - `nolength=1`: chunked response without `Content-Length` (implies `norange`).
//! - `drop_after=N&drops=K`: the first K responses abort after N bytes.
//! - `throttle=K`: the first K requests get `429`.
//! - `rate=B`: cap every response (connection) at B bytes per second.

use std::{
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use axum::{
    Router,
    body::Body,
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::Response,
    routing::get,
};
use bytes::Bytes;
use futures_util::stream;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use url::Url;

const CHUNK: usize = 64 * 1024;

#[derive(Debug, Default)]
struct ServerState {
    version: AtomicU64,
    requests: AtomicU64,
    drops: AtomicU64,
    throttled: AtomicU64,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Options {
    norange: u8,
    nolength: u8,
    drop_after: Option<u64>,
    drops: u64,
    throttle: u64,
    rate: Option<u64>,
}

/// A running server; stops when dropped with its runtime.
#[derive(Debug, Clone)]
pub struct TestServer {
    address: SocketAddr,
    state: Arc<ServerState>,
}

impl TestServer {
    /// Binds to an ephemeral localhost port and serves in the background.
    pub async fn start() -> std::io::Result<Self> {
        Self::bind("127.0.0.1:0").await
    }

    pub async fn bind(address: &str) -> std::io::Result<Self> {
        let listener = tokio::net::TcpListener::bind(address).await?;
        let address = listener.local_addr()?;
        let state = Arc::new(ServerState::default());
        let app = Router::new()
            .route("/files/{size}/{name}", get(serve))
            .with_state(Arc::clone(&state));
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        Ok(Self { address, state })
    }

    pub const fn address(&self) -> SocketAddr {
        self.address
    }

    /// URL of a generated file, e.g. `server.url(1 << 20, "a.bin", "rate=1000")`.
    pub fn url(&self, size: u64, name: &str, query: &str) -> Url {
        let query = if query.is_empty() {
            String::new()
        } else {
            format!("?{query}")
        };
        Url::parse(&format!(
            "http://{}/files/{size}/{name}{query}",
            self.address
        ))
        .unwrap_or_else(|_| unreachable_url())
    }

    /// Changes the content and `ETag` of every file.
    pub fn change_content(&self) {
        self.state.version.fetch_add(1, Ordering::SeqCst);
    }

    pub fn version(&self) -> u64 {
        self.state.version.load(Ordering::SeqCst)
    }

    pub fn requests(&self) -> u64 {
        self.state.requests.load(Ordering::SeqCst)
    }
}

fn unreachable_url() -> Url {
    Url::parse("http://127.0.0.1:1/").unwrap_or_else(|_| unreachable_url())
}

/// Hex SHA-256 of the generated content.
pub fn expected_sha256(size: u64, version: u64) -> String {
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; CHUNK];
    let mut offset = 0;
    while offset < size {
        let length = usize::try_from(size - offset).map_or(CHUNK, |left| left.min(CHUNK));
        fill(offset, &mut buffer[..length], version);
        hasher.update(&buffer[..length]);
        offset += length as u64;
    }
    hex(&hasher.finalize())
}

/// Lowercase hex encoding.
pub fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut text, byte| {
            let _ = write!(text, "{byte:02x}");
            text
        })
}

/// Deterministic pseudo-random bytes: `SplitMix64` of the 8-byte block index.
fn fill(offset: u64, buffer: &mut [u8], version: u64) {
    for (index, byte) in buffer.iter_mut().enumerate() {
        let position = offset + index as u64;
        let mut x = (position / 8) ^ (version << 56);
        x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
        x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        x ^= x >> 31;
        *byte = x.to_le_bytes()[usize::try_from(position % 8).unwrap_or(0)];
    }
}

async fn serve(
    State(state): State<Arc<ServerState>>,
    Path((size, name)): Path<(u64, String)>,
    Query(options): Query<Options>,
    headers: HeaderMap,
) -> Response {
    state.requests.fetch_add(1, Ordering::SeqCst);
    if state.throttled.fetch_add(1, Ordering::SeqCst) < options.throttle {
        return status(StatusCode::TOO_MANY_REQUESTS);
    }
    let version = state.version.load(Ordering::SeqCst);
    let etag = format!("\"v{version}-{size}\"");
    let if_range_ok = headers
        .get(header::IF_RANGE)
        .and_then(|value| value.to_str().ok())
        .is_none_or(|value| value == etag);
    let ranged = options.norange == 0 && options.nolength == 0;
    let range = (ranged && if_range_ok)
        .then(|| {
            headers
                .get(header::RANGE)
                .and_then(|value| parse_range(value, size))
        })
        .flatten();
    let (start, end, code) = match range {
        Some(Ok((start, end))) => (start, end, StatusCode::PARTIAL_CONTENT),
        Some(Err(())) => return status(StatusCode::RANGE_NOT_SATISFIABLE),
        None => (0, size, StatusCode::OK),
    };
    let abort_after = options
        .drop_after
        .filter(|_| state.drops.fetch_add(1, Ordering::SeqCst) < options.drops);
    let body = body(start, end, version, abort_after, options.rate);
    let mut response = Response::new(body);
    *response.status_mut() = code;
    let response_headers = response.headers_mut();
    insert(response_headers, header::ETAG, &etag);
    insert(
        response_headers,
        header::LAST_MODIFIED,
        "Wed, 01 Jan 2025 00:00:00 GMT",
    );
    insert(
        response_headers,
        header::CONTENT_DISPOSITION,
        &format!("attachment; filename=\"{name}\""),
    );
    if options.nolength == 0 {
        insert(
            response_headers,
            header::CONTENT_LENGTH,
            &(end - start).to_string(),
        );
    }
    if ranged {
        insert(response_headers, header::ACCEPT_RANGES, "bytes");
    }
    if code == StatusCode::PARTIAL_CONTENT {
        let value = format!("bytes {start}-{}/{size}", end.saturating_sub(1));
        insert(response_headers, header::CONTENT_RANGE, &value);
    }
    response
}

fn insert(headers: &mut HeaderMap, name: header::HeaderName, value: &str) {
    if let Ok(value) = HeaderValue::from_str(value) {
        headers.insert(name, value);
    }
}

fn status(code: StatusCode) -> Response {
    let mut response = Response::new(Body::empty());
    *response.status_mut() = code;
    response
}

/// `bytes=a-b` / `bytes=a-` → half-open `[a, b+1)`; `Err` when unsatisfiable.
fn parse_range(value: &HeaderValue, size: u64) -> Option<Result<(u64, u64), ()>> {
    let spec = value.to_str().ok()?.strip_prefix("bytes=")?;
    let (start, end) = spec.split_once('-')?;
    let start: u64 = start.parse().ok()?;
    let end = if end.is_empty() {
        size
    } else {
        end.parse::<u64>().ok()?.saturating_add(1).min(size)
    };
    Some(if start >= size || start >= end {
        Err(())
    } else {
        Ok((start, end))
    })
}

fn body(start: u64, end: u64, version: u64, abort_after: Option<u64>, rate: Option<u64>) -> Body {
    let chunks = stream::unfold(start, move |offset| async move {
        if offset >= end {
            return None;
        }
        if abort_after.is_some_and(|limit| offset - start >= limit) {
            return Some((Err(std::io::Error::other("injected disconnect")), end));
        }
        let length = usize::try_from(end - offset).map_or(CHUNK, |left| left.min(CHUNK));
        let mut buffer = vec![0u8; length];
        fill(offset, &mut buffer, version);
        if let Some(rate) = rate.filter(|rate| *rate > 0) {
            let nanos = (length as u64).saturating_mul(1_000_000_000) / rate;
            tokio::time::sleep(Duration::from_nanos(nanos)).await;
        }
        Some((Ok(Bytes::from(buffer)), offset + length as u64))
    });
    Body::from_stream(chunks)
}
