//! Presents the segments of an HLS media playlist or a DASH representation as one virtual
//! file (init segment followed by every media segment). Short or byte-range manifests learn
//! exact sizes upfront for byte-range splitting; long segment lists skip thousands of upfront
//! HTTP probes and instead prefetch segments in parallel in order.

use std::{
    collections::{HashMap, VecDeque},
    future::{Future, poll_fn},
    pin::Pin,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    task::{Context, Poll},
};

use async_trait::async_trait;
use bytes::{Bytes, BytesMut};
use futures_core::Stream;
use hizir_core::{
    domain::{ByteRange, FetchError, Header, RemoteMeta, SourceRequest, Validator},
    ports::{ByteStream, Fetcher},
};
use tokio::{
    sync::OnceCell,
    task::{JoinHandle, JoinSet},
};
use url::Url;

use super::{Part, StreamUrl, dash, fetch_text, hls, parse_stream_url};
use crate::HttpFetcher;

/// Concurrent size probes while building a layout for small playlists.
const PROBE_CONCURRENCY: usize = 16;
const PROBE_ATTEMPTS: usize = 3;
/// Playlists with more unprobed segments skip upfront probing (avoiding thousands of probes and
/// CDN rate limits) and stream with bounded segment-level prefetch concurrency. Such a stream
/// has no size, so it cannot be split or resumed; 600 segments (an hour of 6 s segments, about
/// 4 s of probing at 16 at a time) keeps ordinary videos on the resumable path.
const MAX_UPFRONT_PROBES: usize = 600;
/// Concurrent segment downloads when streaming a long unprobed playlist.
const SEGMENT_PREFETCH: usize = 6;
/// Layouts kept in memory (LRU eviction).
const CACHE_LIMIT: usize = 64;

#[derive(Debug)]
struct Layout {
    parts: Vec<Part>,
    /// Cumulative end offset of every part, when all sizes are known.
    ends: Option<Vec<u64>>,
    /// Every part's server honours `Range`.
    ranges: bool,
}

impl Layout {
    fn size(&self) -> Option<u64> {
        self.ends
            .as_ref()
            .map(|ends| ends.last().copied().unwrap_or(0))
    }

    /// The part requests that make up `range` of the virtual file.
    fn pieces(&self, range: Option<ByteRange>) -> Result<VecDeque<Piece>, FetchError> {
        let Some(range) = range else {
            return Ok(self
                .parts
                .iter()
                .map(|part| Piece {
                    url: part.url.clone(),
                    range: part
                        .range
                        .map(|(offset, length)| ByteRange::new(offset, offset + length)),
                })
                .collect());
        };
        let ends = self
            .ends
            .as_ref()
            .ok_or_else(|| FetchError::Unsupported("stream size is unknown".into()))?;
        let end = range.end.min(ends.last().copied().unwrap_or(0));
        let mut pieces = VecDeque::new();
        let mut part_start = 0;
        for (part, &part_end) in self.parts.iter().zip(ends) {
            let from = range.start.max(part_start);
            let to = end.min(part_end);
            if from < to {
                let (offset, length) = part.range.unwrap_or((0, part_end - part_start));
                let local = ByteRange::new(offset + from - part_start, offset + to - part_start);
                let whole = part.range.is_none() && local.start == 0 && local.len() == length;
                pieces.push_back(Piece {
                    url: part.url.clone(),
                    // A whole part is fetched without `Range`, which every server supports.
                    range: (!whole).then_some(local),
                });
            }
            part_start = part_end;
            if part_start >= end {
                break;
            }
        }
        Ok(pieces)
    }
}

#[derive(Debug, Clone)]
struct Piece {
    url: Url,
    range: Option<ByteRange>,
}

type LayoutCell = Arc<OnceCell<Arc<Layout>>>;

#[derive(Debug)]
struct CachedLayout {
    last_used: u64,
    cell: LayoutCell,
}

/// Fetcher for `hls+http(s)://` and `dash+http(s)://` stream URLs.
#[derive(Debug, Clone)]
pub struct SegmentedFetcher {
    http: HttpFetcher,
    layouts: Arc<Mutex<HashMap<String, CachedLayout>>>,
    clock: Arc<AtomicU64>,
}

impl SegmentedFetcher {
    pub fn new(http: HttpFetcher) -> Self {
        Self {
            http,
            layouts: Arc::default(),
            clock: Arc::default(),
        }
    }

    async fn layout(&self, source: &SourceRequest) -> Result<Arc<Layout>, FetchError> {
        let cell = self.touch_cache(source.url.as_str());
        match cell.get_or_try_init(|| self.build(source)).await {
            Ok(layout) => Ok(Arc::clone(layout)),
            Err(error) => {
                let mut layouts = self.layouts.lock().unwrap_or_else(PoisonError::into_inner);
                if layouts
                    .get(source.url.as_str())
                    .is_some_and(|entry| Arc::ptr_eq(&entry.cell, &cell))
                {
                    layouts.remove(source.url.as_str());
                }
                Err(error)
            }
        }
    }

    fn touch_cache(&self, key: &str) -> LayoutCell {
        let tick = self.clock.fetch_add(1, Ordering::Relaxed) + 1;
        let mut layouts = self.layouts.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(entry) = layouts.get_mut(key) {
            entry.last_used = tick;
            return Arc::clone(&entry.cell);
        }
        if layouts.len() >= CACHE_LIMIT
            && let Some(oldest) = layouts
                .iter()
                .min_by_key(|(_, entry)| entry.last_used)
                .map(|(candidate, _)| candidate.clone())
        {
            layouts.remove(&oldest);
        }
        let cell = LayoutCell::default();
        layouts.insert(
            key.to_owned(),
            CachedLayout {
                last_used: tick,
                cell: Arc::clone(&cell),
            },
        );
        cell
    }

    async fn build(&self, source: &SourceRequest) -> Result<Arc<Layout>, FetchError> {
        let stream = parse_stream_url(&source.url)
            .ok_or_else(|| FetchError::Unsupported(format!("not a stream URL: {}", source.url)))?;
        let parts = match stream {
            StreamUrl::Hls(url) => self.hls_parts(&url, &source.headers).await?,
            StreamUrl::Dash {
                manifest,
                representation,
            } => {
                self.dash_parts(&manifest, &representation, &source.headers)
                    .await?
            }
        };
        let unprobed = parts.iter().filter(|part| part.range.is_none()).count();
        let (ends, ranges) = if unprobed > MAX_UPFRONT_PROBES {
            (None, false)
        } else {
            let sizes = self.sizes(&parts, &source.headers).await?;
            let ranges = sizes
                .iter()
                .all(|size| size.is_some_and(|(_, ranges)| ranges));
            let ends = sizes
                .iter()
                .map(|size| size.map(|(length, _)| length))
                .collect::<Option<Vec<u64>>>()
                .map(|lengths| {
                    lengths
                        .iter()
                        .scan(0u64, |total, length| {
                            *total += length;
                            Some(*total)
                        })
                        .collect()
                });
            (ends, ranges)
        };
        Ok(Arc::new(Layout {
            parts,
            ends,
            ranges,
        }))
    }

    async fn hls_parts(&self, url: &Url, headers: &[Header]) -> Result<Vec<Part>, FetchError> {
        let text = fetch_text(&self.http, url, headers).await?;
        let media = match hls::parse(&text, url).map_err(FetchError::Unsupported)? {
            hls::Playlist::Media(media) => media,
            // A master playlist given directly: take its best variant.
            hls::Playlist::Master(master) => {
                let best = master
                    .variants
                    .iter()
                    .max_by_key(|variant| variant.bandwidth)
                    .ok_or_else(|| FetchError::Unsupported("no variants".into()))?;
                let text = fetch_text(&self.http, &best.uri, headers).await?;
                match hls::parse(&text, &best.uri).map_err(FetchError::Unsupported)? {
                    hls::Playlist::Media(media) => media,
                    hls::Playlist::Master(_) => {
                        return Err(FetchError::Unsupported("nested master playlist".into()));
                    }
                }
            }
        };
        if media.encrypted {
            return Err(FetchError::Unsupported("encrypted stream".into()));
        }
        if !media.ended {
            return Err(FetchError::Unsupported("live stream".into()));
        }
        Ok(media.init.into_iter().chain(media.segments).collect())
    }

    async fn dash_parts(
        &self,
        url: &Url,
        representation: &str,
        headers: &[Header],
    ) -> Result<Vec<Part>, FetchError> {
        let text = fetch_text(&self.http, url, headers).await?;
        let manifest = dash::parse(&text, url).map_err(FetchError::Unsupported)?;
        if manifest.live {
            return Err(FetchError::Unsupported("live stream".into()));
        }
        let found = manifest
            .representations
            .into_iter()
            .find(|candidate| candidate.id == representation)
            .ok_or_else(|| {
                FetchError::Unsupported(format!("no representation {representation}"))
            })?;
        if found.protected {
            return Err(FetchError::Unsupported("DRM-protected stream".into()));
        }
        Ok(found.init.into_iter().chain(found.segments).collect())
    }

    /// `(length, accepts ranges)` of every part, `None` where the server does not say.
    async fn sizes(
        &self,
        parts: &[Part],
        headers: &[Header],
    ) -> Result<Vec<Option<(u64, bool)>>, FetchError> {
        let mut sizes = vec![None; parts.len()];
        let mut pending = parts
            .iter()
            .enumerate()
            .filter_map(|(index, part)| match part.range {
                // A byte-range part already knows its size and needs range support anyway.
                Some((_, length)) => {
                    sizes[index] = Some((length, true));
                    None
                }
                None => Some((index, part.url.clone())),
            })
            .collect::<VecDeque<_>>();
        let mut probes = JoinSet::new();
        loop {
            while probes.len() < PROBE_CONCURRENCY
                && let Some((index, url)) = pending.pop_front()
            {
                let http = self.http.clone();
                let request = SourceRequest {
                    url,
                    headers: headers.to_vec(),
                };
                probes.spawn(async move { (index, probe(&http, &request).await) });
            }
            let Some(joined) = probes.join_next().await else {
                break;
            };
            let (index, result) =
                joined.map_err(|error| FetchError::Network(format!("probe task: {error}")))?;
            let meta = result?;
            sizes[index] = meta.size.map(|size| (size, meta.accepts_ranges));
        }
        Ok(sizes)
    }
}

#[async_trait]
impl Fetcher for SegmentedFetcher {
    fn supports(&self, url: &Url) -> bool {
        matches!(
            url.scheme(),
            "hls+http" | "hls+https" | "dash+http" | "dash+https"
        )
    }

    async fn probe(&self, source: &SourceRequest) -> Result<RemoteMeta, FetchError> {
        let layout = self.layout(source).await?;
        let size = layout.size();
        Ok(RemoteMeta {
            size,
            accepts_ranges: size.is_some() && layout.ranges,
            validator: Validator::default(),
            file_name: None,
            effective_url: source.url.clone(),
        })
    }

    async fn fetch(
        &self,
        source: &SourceRequest,
        range: Option<ByteRange>,
        _validator: Option<&Validator>,
    ) -> Result<ByteStream, FetchError> {
        let layout = self.layout(source).await?;
        let pieces = layout.pieces(range)?;
        if range.is_none() && pieces.len() > 1 {
            return Ok(Box::pin(PrefetchChain::new(
                self.http.clone(),
                source.headers.clone(),
                pieces,
                SEGMENT_PREFETCH,
            )));
        }
        Ok(Box::pin(Chain {
            http: self.http.clone(),
            headers: source.headers.clone(),
            pieces,
            state: State::Idle,
        }))
    }
}

/// Downloads segments in parallel within a bounded sliding window while yielding them strictly
/// in order, used when a long playlist skips upfront byte-range probing.
struct PrefetchChain {
    http: HttpFetcher,
    headers: Vec<Header>,
    pending: VecDeque<Piece>,
    inflight: VecDeque<JoinHandle<Result<Bytes, FetchError>>>,
    concurrency: usize,
    done: bool,
}

impl PrefetchChain {
    fn new(
        http: HttpFetcher,
        headers: Vec<Header>,
        pending: VecDeque<Piece>,
        concurrency: usize,
    ) -> Self {
        let mut chain = Self {
            http,
            headers,
            pending,
            inflight: VecDeque::new(),
            concurrency: concurrency.max(1),
            done: false,
        };
        chain.fill();
        chain
    }

    fn fill(&mut self) {
        while !self.done && self.inflight.len() < self.concurrency {
            let Some(piece) = self.pending.pop_front() else {
                break;
            };
            let http = self.http.clone();
            let headers = self.headers.clone();
            self.inflight
                .push_back(tokio::spawn(fetch_piece(http, headers, piece)));
        }
    }
}

impl Drop for PrefetchChain {
    fn drop(&mut self) {
        for handle in &self.inflight {
            handle.abort();
        }
    }
}

impl Stream for PrefetchChain {
    type Item = Result<Bytes, FetchError>;

    fn poll_next(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = &mut *self;
        if this.done {
            return Poll::Ready(None);
        }
        this.fill();
        let Some(front) = this.inflight.front_mut() else {
            this.done = true;
            return Poll::Ready(None);
        };
        match Pin::new(front).poll(context) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(joined) => {
                this.inflight.pop_front();
                match joined {
                    Ok(Ok(bytes)) => {
                        this.fill();
                        Poll::Ready(Some(Ok(bytes)))
                    }
                    Ok(Err(error)) => {
                        this.done = true;
                        for handle in this.inflight.drain(..) {
                            handle.abort();
                        }
                        Poll::Ready(Some(Err(error)))
                    }
                    Err(error) => {
                        this.done = true;
                        for handle in this.inflight.drain(..) {
                            handle.abort();
                        }
                        Poll::Ready(Some(Err(FetchError::Network(format!(
                            "segment task: {error}"
                        )))))
                    }
                }
            }
        }
    }
}

async fn fetch_piece(
    http: HttpFetcher,
    headers: Vec<Header>,
    piece: Piece,
) -> Result<Bytes, FetchError> {
    let request = SourceRequest {
        url: piece.url,
        headers,
    };
    let mut attempt = 1;
    loop {
        match read_piece(&http, &request, piece.range).await {
            Ok(bytes) => return Ok(bytes),
            Err(error) if error.is_retryable() && attempt < PROBE_ATTEMPTS => attempt += 1,
            Err(error) => return Err(error),
        }
    }
}

async fn read_piece(
    http: &HttpFetcher,
    request: &SourceRequest,
    range: Option<ByteRange>,
) -> Result<Bytes, FetchError> {
    let mut stream = http.fetch(request, range, None).await?;
    let mut buffer = BytesMut::new();
    while let Some(chunk) = poll_fn(|cx| stream.as_mut().poll_next(cx)).await {
        buffer.extend_from_slice(&chunk?);
    }
    Ok(buffer.freeze())
}

/// Probes one part, retrying transient failures.
async fn probe(http: &HttpFetcher, request: &SourceRequest) -> Result<RemoteMeta, FetchError> {
    let mut attempt = 1;
    loop {
        match http.probe(request).await {
            Err(error) if error.is_retryable() && attempt < PROBE_ATTEMPTS => attempt += 1,
            result => return result,
        }
    }
}

type Opening = Pin<Box<dyn Future<Output = Result<ByteStream, FetchError>> + Send>>;

enum State {
    Idle,
    Opening(Opening),
    Reading(ByteStream),
    Done,
}

/// Streams the pieces one after another.
struct Chain {
    http: HttpFetcher,
    headers: Vec<Header>,
    pieces: VecDeque<Piece>,
    state: State,
}

impl Stream for Chain {
    type Item = Result<Bytes, FetchError>;

    fn poll_next(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = &mut *self;
        loop {
            match &mut this.state {
                State::Idle => {
                    let Some(piece) = this.pieces.pop_front() else {
                        this.state = State::Done;
                        return Poll::Ready(None);
                    };
                    let http = this.http.clone();
                    let request = SourceRequest {
                        url: piece.url,
                        headers: this.headers.clone(),
                    };
                    this.state = State::Opening(Box::pin(async move {
                        http.fetch(&request, piece.range, None).await
                    }));
                }
                State::Opening(opening) => match opening.as_mut().poll(context) {
                    Poll::Pending => return Poll::Pending,
                    Poll::Ready(Ok(stream)) => this.state = State::Reading(stream),
                    Poll::Ready(Err(error)) => {
                        this.state = State::Done;
                        return Poll::Ready(Some(Err(error)));
                    }
                },
                State::Reading(stream) => match stream.as_mut().poll_next(context) {
                    Poll::Ready(None) => this.state = State::Idle,
                    Poll::Ready(Some(Err(error))) => {
                        this.state = State::Done;
                        return Poll::Ready(Some(Err(error)));
                    }
                    other => return other,
                },
                State::Done => return Poll::Ready(None),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(name: &str, range: Option<(u64, u64)>) -> Part {
        Part {
            url: Url::parse(&format!("https://cdn.test/{name}")).unwrap(),
            range,
        }
    }

    fn layout() -> Layout {
        Layout {
            // init 0..10, a 10..30, b (bytes 100..140 of b.mp4) 30..70
            parts: vec![
                part("init", None),
                part("a", None),
                part("b.mp4", Some((100, 40))),
            ],
            ends: Some(vec![10, 30, 70]),
            ranges: true,
        }
    }

    fn describe(pieces: &VecDeque<Piece>) -> Vec<(String, Option<(u64, u64)>)> {
        pieces
            .iter()
            .map(|piece| {
                (
                    piece.url.path().trim_start_matches('/').to_string(),
                    piece.range.map(|range| (range.start, range.end)),
                )
            })
            .collect()
    }

    #[test]
    fn ranges_map_onto_parts() {
        let layout = layout();
        assert_eq!(layout.size(), Some(70));
        assert_eq!(
            describe(&layout.pieces(Some(ByteRange::new(5, 35))).unwrap()),
            [
                ("init".into(), Some((5, 10))),
                ("a".into(), None),
                ("b.mp4".into(), Some((100, 105))),
            ]
        );
        assert_eq!(
            describe(&layout.pieces(Some(ByteRange::new(60, u64::MAX))).unwrap()),
            [("b.mp4".into(), Some((130, 140)))]
        );
        assert_eq!(
            describe(&layout.pieces(None).unwrap()),
            [
                ("init".into(), None),
                ("a".into(), None),
                ("b.mp4".into(), Some((100, 140))),
            ]
        );
    }

    #[test]
    fn unknown_sizes_refuse_ranges() {
        let layout = Layout {
            ends: None,
            ..layout()
        };
        assert_eq!(layout.size(), None);
        assert!(layout.pieces(Some(ByteRange::new(0, 10))).is_err());
        assert_eq!(layout.pieces(None).unwrap().len(), 3);
    }

    #[test]
    fn lru_evicts_only_the_least_recently_used_entry() {
        let fetcher =
            SegmentedFetcher::new(HttpFetcher::new(&crate::HttpConfig::default()).unwrap());
        for index in 0..CACHE_LIMIT {
            let _ = fetcher.touch_cache(&format!("https://cdn.test/{index}.m3u8"));
        }
        // Touch entry 0 so entry 1 becomes the oldest.
        let _ = fetcher.touch_cache("https://cdn.test/0.m3u8");
        let _ = fetcher.touch_cache("https://cdn.test/new.m3u8");
        let layouts = fetcher.layouts.lock().unwrap();
        assert_eq!(layouts.len(), CACHE_LIMIT);
        assert!(layouts.contains_key("https://cdn.test/0.m3u8"));
        assert!(!layouts.contains_key("https://cdn.test/1.m3u8"));
        assert!(layouts.contains_key("https://cdn.test/new.m3u8"));
    }
}
