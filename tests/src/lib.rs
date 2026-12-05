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
//!
//! Media routes split the same generated content of `{size}` bytes into `{count}` segments,
//! so a downloaded stream must hash to `expected_sha256(size, 0)`:
//! - `/slice/{size}/{start}/{end}/{name}`: bytes `[start, end)` as a file of their own.
//! - `/hls/{size}/{count}/master.m3u8` and `/hls/{size}/{count}/media.m3u8`.
//! - `/dash/{size}/{count}/manifest.mpd`: one representation `v`, first slice as init.
//!
//! `/site/{index,docs,deep}`: three linked HTML pages for the site grabber.

use std::{
    fmt::Write as _,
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
            .route("/slice/{size}/{start}/{end}/{name}", get(serve_slice))
            .route("/hls/{size}/{count}/{name}", get(serve_hls))
            .route("/dash/{size}/{count}/manifest.mpd", get(serve_dash))
            .route("/site/{page}", get(serve_site))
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

    /// URL of a media route, e.g. `server.media_url("/hls/1048576/5/master.m3u8")`.
    pub fn media_url(&self, path: &str) -> Url {
        Url::parse(&format!("http://{}{path}", self.address)).unwrap_or_else(|_| unreachable_url())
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

async fn serve_site(Path(page): Path<String>) -> Response {
    let body = match page.as_str() {
        "index" => r#"<a href="docs">Docs</a> <a href="/files/1000/a.zip">A</a>"#,
        "docs" => r#"<a href="/site/deep">Deep</a> <a href="/files/2000/b.pdf">B</a>"#,
        "deep" => r#"<a href="/files/3000/c.zip">C</a>"#,
        _ => return status(StatusCode::NOT_FOUND),
    };
    let mut response = Response::new(Body::from(format!("<html><body>{body}</body></html>")));
    insert(
        response.headers_mut(),
        header::CONTENT_TYPE,
        "text/html; charset=utf-8",
    );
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

/// `[start, end)` of every segment when `size` bytes are cut into `count` uneven pieces.
fn segments(size: u64, count: u64) -> Vec<(u64, u64)> {
    let count = count.max(1);
    (0..count)
        .map(|index| (size * index / count, size * (index + 1) / count))
        .collect()
}

async fn serve_slice(
    State(state): State<Arc<ServerState>>,
    Path((_size, start, end, _name)): Path<(u64, u64, u64, String)>,
    headers: HeaderMap,
) -> Response {
    state.requests.fetch_add(1, Ordering::SeqCst);
    let length = end.saturating_sub(start);
    let range = headers
        .get(header::RANGE)
        .and_then(|value| parse_range(value, length));
    let (from, to, code) = match range {
        Some(Ok((from, to))) => (from, to, StatusCode::PARTIAL_CONTENT),
        Some(Err(())) => return status(StatusCode::RANGE_NOT_SATISFIABLE),
        None => (0, length, StatusCode::OK),
    };
    let mut response = Response::new(body(start + from, start + to, 0, None, None));
    *response.status_mut() = code;
    let response_headers = response.headers_mut();
    insert(
        response_headers,
        header::CONTENT_LENGTH,
        &(to - from).to_string(),
    );
    insert(response_headers, header::ACCEPT_RANGES, "bytes");
    if code == StatusCode::PARTIAL_CONTENT {
        let value = format!("bytes {from}-{}/{length}", to.saturating_sub(1));
        insert(response_headers, header::CONTENT_RANGE, &value);
    }
    response
}

async fn serve_hls(Path((size, count, name)): Path<(u64, u64, String)>) -> Response {
    let text = match name.as_str() {
        "master.m3u8" => "#EXTM3U\n\
             #EXT-X-STREAM-INF:BANDWIDTH=2000000,RESOLUTION=1280x720,CODECS=\"avc1.64001f,mp4a.40.2\"\n\
             media.m3u8\n"
            .to_string(),
        "media.m3u8" => {
            let mut text = String::from("#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:4\n");
            for (index, (start, end)) in segments(size, count).into_iter().enumerate() {
                let _ = write!(
                    text,
                    "#EXTINF:4.0,\n/slice/{size}/{start}/{end}/segment{index}.ts\n"
                );
            }
            text.push_str("#EXT-X-ENDLIST\n");
            text
        }
        _ => return status(StatusCode::NOT_FOUND),
    };
    playlist(text, "application/vnd.apple.mpegurl")
}

async fn serve_dash(Path((size, count)): Path<(u64, u64)>) -> Response {
    let mut slices = segments(size, count + 1).into_iter();
    let (init_start, init_end) = slices.next().unwrap_or((0, 0));
    let mut list =
        format!("<Initialization sourceURL=\"/slice/{size}/{init_start}/{init_end}/init.mp4\"/>");
    for (index, (start, end)) in slices.enumerate() {
        let _ = write!(
            list,
            "<SegmentURL media=\"/slice/{size}/{start}/{end}/{index}.m4s\"/>"
        );
    }
    let text = format!(
        "<?xml version=\"1.0\"?>\
         <MPD xmlns=\"urn:mpeg:dash:schema:mpd:2011\" type=\"static\" mediaPresentationDuration=\"PT20S\">\
         <Period><AdaptationSet mimeType=\"video/mp4\" codecs=\"avc1.64001f\">\
         <Representation id=\"v\" bandwidth=\"1000000\" width=\"640\" height=\"360\">\
         <SegmentList>{list}</SegmentList></Representation></AdaptationSet></Period></MPD>"
    );
    playlist(text, "application/dash+xml")
}

fn playlist(text: String, content_type: &str) -> Response {
    let mut response = Response::new(Body::from(text));
    insert(response.headers_mut(), header::CONTENT_TYPE, content_type);
    response
}
