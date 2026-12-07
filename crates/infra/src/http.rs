//! HTTP(S) fetcher on top of a single shared `reqwest::Client`.

use std::{
    pin::Pin,
    sync::{Arc, Mutex, PoisonError, RwLock},
    task::{Context, Poll},
    time::Duration,
};

use async_trait::async_trait;
use bytes::Bytes;
use futures_core::Stream;
use hizir_core::{
    domain::{ByteRange, FetchError, Header, RemoteMeta, SourceRequest, Validator},
    ports::{ByteStream, Fetcher, PageSource},
};
use reqwest::{
    Client, RequestBuilder, Response, StatusCode,
    header::{self, HeaderMap},
};
use url::Url;

#[derive(Debug, Clone, Default)]
pub struct HttpConfig {
    /// e.g. `http://user:pass@host:8080` or `socks5://host:1080`.
    pub proxy: Option<String>,
    pub user_agent: Option<String>,
}

/// One client for every download: connection pool, keep-alive and the DNS cache are shared.
/// Reconfigurable at runtime when the user changes proxy settings.
#[derive(Debug, Clone)]
pub struct HttpFetcher {
    inner: Arc<HttpInner>,
}

#[derive(Debug)]
struct HttpInner {
    client: RwLock<Client>,
    proxy: Mutex<Option<String>>,
    user_agent: Option<String>,
}

fn normalized_proxy(proxy: Option<&str>) -> Option<String> {
    proxy
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn build_client(proxy: Option<&str>, user_agent: Option<&str>) -> Result<Client, reqwest::Error> {
    let mut builder = Client::builder()
        .user_agent(user_agent.unwrap_or(concat!("Hizir/", env!("CARGO_PKG_VERSION"))))
        // HTTP/2 would multiplex every segment over one TCP connection and cancel the
        // gain of parallel connections, so downloads use HTTP/1.1.
        .http1_only()
        // Hickory caches DNS answers and honours their TTL across all requests.
        .hickory_dns(true)
        .pool_max_idle_per_host(32)
        .tcp_nodelay(true)
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(30));
    if let Some(proxy) = proxy {
        builder = builder.proxy(reqwest::Proxy::all(proxy)?);
    }
    builder.build()
}

impl HttpFetcher {
    pub fn new(config: &HttpConfig) -> Result<Self, reqwest::Error> {
        let proxy = normalized_proxy(config.proxy.as_deref());
        let client = build_client(proxy.as_deref(), config.user_agent.as_deref())?;
        Ok(Self {
            inner: Arc::new(HttpInner {
                client: RwLock::new(client),
                proxy: Mutex::new(proxy),
                user_agent: config.user_agent.clone(),
            }),
        })
    }

    /// Swaps the shared HTTP client if the proxy changed, keeping the existing pool untouched
    /// when other settings are saved.
    pub fn set_proxy(&self, proxy: Option<&str>) -> Result<(), reqwest::Error> {
        let next = normalized_proxy(proxy);
        {
            let current = self
                .inner
                .proxy
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if *current == next {
                return Ok(());
            }
        }
        let client = build_client(next.as_deref(), self.inner.user_agent.as_deref())?;
        *self
            .inner
            .client
            .write()
            .unwrap_or_else(PoisonError::into_inner) = client;
        *self
            .inner
            .proxy
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = next;
        Ok(())
    }

    fn client(&self) -> Client {
        self.inner
            .client
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn request(&self, source: &SourceRequest) -> RequestBuilder {
        let mut request = self.client().get(source.url.clone());
        if !source.url.username().is_empty() {
            request = request.basic_auth(
                percent_decode(source.url.username()),
                source.url.password().map(percent_decode),
            );
        }
        for header in &source.headers {
            request = request.header(header.name.as_str(), header.value.as_str());
        }
        request
    }
}

#[async_trait]
impl Fetcher for HttpFetcher {
    fn supports(&self, url: &Url) -> bool {
        matches!(url.scheme(), "http" | "https")
    }

    async fn probe(&self, source: &SourceRequest) -> Result<RemoteMeta, FetchError> {
        // A one-byte range request reveals range support and size in a single round trip,
        // and works on servers that reject HEAD.
        let response = self
            .request(source)
            .header(header::RANGE, "bytes=0-0")
            .header(header::ACCEPT_ENCODING, "identity")
            .send()
            .await
            .map_err(network)?;
        let status = response.status();
        let headers = response.headers();
        let (size, accepts_ranges) = match status {
            StatusCode::PARTIAL_CONTENT => (content_range_total(headers), true),
            StatusCode::RANGE_NOT_SATISFIABLE => (Some(0), false),
            status if status.is_success() => (response.content_length(), false),
            status => return Err(status_error(status)),
        };
        Ok(RemoteMeta {
            size,
            accepts_ranges: accepts_ranges && size.is_some(),
            validator: validator(headers),
            file_name: headers
                .get(header::CONTENT_DISPOSITION)
                .and_then(|value| value.to_str().ok())
                .and_then(file_name_from_disposition),
            effective_url: response.url().clone(),
        })
    }

    async fn fetch(
        &self,
        source: &SourceRequest,
        range: Option<ByteRange>,
        validator: Option<&Validator>,
    ) -> Result<ByteStream, FetchError> {
        let mut request = self
            .request(source)
            .header(header::ACCEPT_ENCODING, "identity");
        if let Some(range) = range {
            request = request.header(header::RANGE, range.to_http_header());
            if let Some(value) = validator.and_then(if_range_value) {
                request = request.header(header::IF_RANGE, value);
            }
        }
        let response = request.send().await.map_err(network)?;
        check_response(&response, range, validator)?;
        Ok(Box::pin(BodyStream(Box::pin(response.bytes_stream()))))
    }
}

fn check_response(
    response: &Response,
    range: Option<ByteRange>,
    validator: Option<&Validator>,
) -> Result<(), FetchError> {
    let status = response.status();
    match (status, range) {
        (StatusCode::PARTIAL_CONTENT, Some(range)) => {
            let start = content_range_start(response.headers());
            if start == Some(range.start) {
                Ok(())
            } else {
                Err(FetchError::Unsupported(format!(
                    "unexpected Content-Range for {range:?}"
                )))
            }
        }
        // A full body after `If-Range` means the validator no longer matches.
        (StatusCode::OK, Some(_)) if validator.is_some_and(|v| !v.is_empty()) => {
            Err(FetchError::SourceChanged)
        }
        (StatusCode::OK, Some(_)) => Err(FetchError::Unsupported("server ignored Range".into())),
        (status, None) if status.is_success() => Ok(()),
        (status, _) => Err(status_error(status)),
    }
}

/// Pages larger than this are cut; links further down are not seen.
const MAX_PAGE: usize = 4 * 1024 * 1024;

#[async_trait]
impl PageSource for HttpFetcher {
    async fn page(
        &self,
        url: &Url,
        headers: &[Header],
    ) -> Result<Option<(Url, String)>, FetchError> {
        let source = SourceRequest {
            url: url.clone(),
            headers: headers.to_vec(),
        };
        let mut response = self
            .request(&source)
            .timeout(Duration::from_secs(20))
            .send()
            .await
            .map_err(network)?;
        if !response.status().is_success() {
            return Err(status_error(response.status()));
        }
        let html = response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.contains("html"));
        if !html {
            return Ok(None);
        }
        let final_url = response.url().clone();
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(network)? {
            body.extend_from_slice(&chunk);
            if body.len() >= MAX_PAGE {
                break;
            }
        }
        Ok(Some((
            final_url,
            String::from_utf8_lossy(&body).into_owned(),
        )))
    }
}

fn status_error(status: StatusCode) -> FetchError {
    match status {
        StatusCode::TOO_MANY_REQUESTS | StatusCode::SERVICE_UNAVAILABLE => {
            FetchError::Throttled(status.as_u16())
        }
        status => FetchError::Http(status.as_u16()),
    }
}

#[allow(clippy::needless_pass_by_value)] // used as a `map_err` callback
fn network(error: reqwest::Error) -> FetchError {
    match error.status() {
        Some(status) => status_error(status),
        None => FetchError::Network(error.to_string()),
    }
}

fn validator(headers: &HeaderMap) -> Validator {
    let text = |name| {
        headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned)
    };
    Validator {
        etag: text(header::ETAG),
        last_modified: text(header::LAST_MODIFIED),
    }
}

/// `If-Range` needs a strong `ETag` or a date; weak tags (`W/`) are not allowed.
fn if_range_value(validator: &Validator) -> Option<&str> {
    validator
        .etag
        .as_deref()
        .filter(|etag| !etag.starts_with("W/"))
        .or(validator.last_modified.as_deref())
}

/// `Content-Range: bytes 0-0/1234` → `(start, total)`.
fn parse_content_range(headers: &HeaderMap) -> Option<(u64, Option<u64>)> {
    let value = headers.get(header::CONTENT_RANGE)?.to_str().ok()?;
    let (range, total) = value.strip_prefix("bytes ")?.split_once('/')?;
    let start = range.split_once('-')?.0.trim().parse().ok()?;
    Some((start, total.trim().parse().ok()))
}

fn content_range_total(headers: &HeaderMap) -> Option<u64> {
    parse_content_range(headers).and_then(|(_, total)| total)
}

fn content_range_start(headers: &HeaderMap) -> Option<u64> {
    parse_content_range(headers).map(|(start, _)| start)
}

/// Supports `filename*=UTF-8''name` (RFC 6266) and plain `filename="name"`.
fn file_name_from_disposition(value: &str) -> Option<String> {
    let mut plain = None;
    for part in value.split(';').map(str::trim) {
        if let Some(encoded) = part.strip_prefix("filename*=") {
            let encoded = encoded.split_once("''").map_or(encoded, |(_, rest)| rest);
            return Some(percent_decode(encoded.trim_matches('"')));
        }
        if let Some(name) = part.strip_prefix("filename=") {
            plain = Some(name.trim_matches('"').to_owned());
        }
    }
    plain.filter(|name| !name.is_empty())
}

fn percent_decode(text: &str) -> String {
    url::form_urlencoded::parse(format!("x={}", text.replace('+', "%2B")).as_bytes())
        .next()
        .map_or_else(|| text.to_owned(), |(_, value)| value.into_owned())
}

/// Maps reqwest errors into the core's error type without pulling in `futures-util`.
struct BodyStream(Pin<Box<dyn Stream<Item = reqwest::Result<Bytes>> + Send>>);

impl Stream for BodyStream {
    type Item = Result<Bytes, FetchError>;

    fn poll_next(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.0
            .as_mut()
            .poll_next(context)
            .map(|item| item.map(|result| result.map_err(network)))
    }
}

#[cfg(test)]
mod tests {
    use reqwest::header::HeaderValue;

    use super::*;

    #[test]
    fn content_disposition_variants() {
        assert_eq!(
            file_name_from_disposition("attachment; filename=\"a b.zip\"").as_deref(),
            Some("a b.zip")
        );
        assert_eq!(
            file_name_from_disposition("attachment; filename=x; filename*=UTF-8''%C4%B1z.txt")
                .as_deref(),
            Some("ız.txt")
        );
        assert_eq!(file_name_from_disposition("inline"), None);
    }

    #[test]
    fn content_range_parsing() {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::CONTENT_RANGE,
            HeaderValue::from_static("bytes 100-199/1000"),
        );
        assert_eq!(parse_content_range(&headers), Some((100, Some(1000))));
        headers.insert(
            header::CONTENT_RANGE,
            HeaderValue::from_static("bytes 0-0/*"),
        );
        assert_eq!(parse_content_range(&headers), Some((0, None)));
    }

    #[test]
    fn weak_etags_fall_back_to_date() {
        let validator = Validator {
            etag: Some("W/\"x\"".into()),
            last_modified: Some("date".into()),
        };
        assert_eq!(if_range_value(&validator), Some("date"));
    }
}
