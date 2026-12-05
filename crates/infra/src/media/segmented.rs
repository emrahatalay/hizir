//! Presents the segments of an HLS media playlist or a DASH representation as one virtual
//! file (init segment followed by every media segment). When every part's size is known the
//! file has a size and accepts ranges, so the engine downloads it over parallel connections
//! like any other file; a range is served by fetching the parts it covers in order.

use std::{
    collections::{HashMap, VecDeque},
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex, PoisonError},
    task::{Context, Poll},
};

use async_trait::async_trait;
use bytes::Bytes;
use futures_core::Stream;
use hizir_core::{
    domain::{ByteRange, FetchError, Header, RemoteMeta, SourceRequest, Validator},
    ports::{ByteStream, Fetcher},
};
use tokio::{sync::OnceCell, task::JoinSet};
use url::Url;

use super::{Part, StreamUrl, dash, fetch_text, hls, parse_stream_url};
use crate::HttpFetcher;

/// Concurrent size probes while building a layout.
const PROBE_CONCURRENCY: usize = 16;
const PROBE_ATTEMPTS: usize = 3;
/// Layouts kept in memory; one per stream being downloaded is enough.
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

/// Fetcher for `hls+http(s)://` and `dash+http(s)://` stream URLs.
#[derive(Debug, Clone)]
pub struct SegmentedFetcher {
    http: HttpFetcher,
    layouts: Arc<Mutex<HashMap<String, LayoutCell>>>,
}

impl SegmentedFetcher {
    pub fn new(http: HttpFetcher) -> Self {
        Self {
            http,
            layouts: Arc::default(),
        }
    }

    async fn layout(&self, source: &SourceRequest) -> Result<Arc<Layout>, FetchError> {
        let cell = {
            let mut layouts = self.layouts.lock().unwrap_or_else(PoisonError::into_inner);
            if layouts.len() >= CACHE_LIMIT && !layouts.contains_key(source.url.as_str()) {
                layouts.clear();
            }
            layouts.entry(source.url.to_string()).or_default().clone()
        };
        cell.get_or_try_init(|| self.build(source))
            .await
            .map(Arc::clone)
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
        Ok(Box::pin(Chain {
            http: self.http.clone(),
            headers: source.headers.clone(),
            pieces,
            state: State::Idle,
        }))
    }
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
}
