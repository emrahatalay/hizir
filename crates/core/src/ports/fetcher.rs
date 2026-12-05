use std::pin::Pin;

use async_trait::async_trait;
use bytes::Bytes;
use futures_core::Stream;
use url::Url;

use crate::domain::{ByteRange, FetchError, RemoteMeta, SourceRequest, Validator};

pub type ByteStream = Pin<Box<dyn Stream<Item = Result<Bytes, FetchError>> + Send>>;

/// Fetches bytes over one protocol (HTTP today; FTP or yt-dlp later).
///
/// Contract:
/// - `fetch(.., Some(range), ..)` yields at most `range.len()` bytes; if the server ignores
///   the range it returns `FetchError::Unsupported` instead of silently sending from zero.
/// - With a `validator`, a changed source yields `FetchError::SourceChanged`.
/// - 429/503 are reported as `FetchError::Throttled`.
#[async_trait]
pub trait Fetcher: Send + Sync {
    /// Can this fetcher handle the URL's scheme?
    fn supports(&self, url: &Url) -> bool;

    /// Learns size, range support and validators.
    async fn probe(&self, request: &SourceRequest) -> Result<RemoteMeta, FetchError>;

    /// With `range == None` the whole body is streamed.
    async fn fetch(
        &self,
        request: &SourceRequest,
        range: Option<ByteRange>,
        validator: Option<&Validator>,
    ) -> Result<ByteStream, FetchError>;
}
