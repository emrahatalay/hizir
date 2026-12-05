//! Media adapters: HLS/DASH parsing, the segmented stream fetcher, the manifest resolver,
//! `yt-dlp` and `ffmpeg`.

mod dash;
mod ffmpeg;
mod hls;
mod manifest;
mod segmented;
mod tools;
mod ytdlp;

use std::future::poll_fn;

use hizir_core::{
    domain::{FetchError, Header, MediaError, SourceRequest},
    ports::Fetcher,
};
use url::Url;

pub use ffmpeg::FfmpegMuxer;
pub use manifest::ManifestResolver;
pub use segmented::SegmentedFetcher;
pub use tools::ToolFinder;
pub use ytdlp::YtDlpResolver;

use crate::HttpFetcher;

/// One piece of a stream: a whole resource or `(offset, length)` bytes of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub url: Url,
    pub range: Option<(u64, u64)>,
}

const HLS_PREFIX: &str = "hls+";
const DASH_PREFIX: &str = "dash+";
/// Manifests are small; anything bigger is not one.
const MAX_MANIFEST: usize = 16 * 1024 * 1024;

/// `hls+https://…/media.m3u8`: the segments of an HLS media playlist as one file.
pub fn hls_stream_url(playlist: &Url) -> Option<Url> {
    Url::parse(&format!("{HLS_PREFIX}{playlist}")).ok()
}

/// `dash+https://…/manifest.mpd#rep=<id>`: one DASH representation as one file.
pub fn dash_stream_url(manifest: &Url, representation: &str) -> Option<Url> {
    let mut plain = manifest.clone();
    plain.set_fragment(None);
    let mut url = Url::parse(&format!("{DASH_PREFIX}{plain}")).ok()?;
    let id: String = url::form_urlencoded::byte_serialize(representation.as_bytes()).collect();
    url.set_fragment(Some(&format!("rep={id}")));
    Some(url)
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum StreamUrl {
    Hls(Url),
    Dash {
        manifest: Url,
        representation: String,
    },
}

fn parse_stream_url(url: &Url) -> Option<StreamUrl> {
    let text = url.as_str();
    if let Some(rest) = text.strip_prefix(HLS_PREFIX) {
        let inner = Url::parse(rest).ok()?;
        return matches!(inner.scheme(), "http" | "https").then_some(StreamUrl::Hls(inner));
    }
    let rest = text.strip_prefix(DASH_PREFIX)?;
    let mut manifest = Url::parse(rest).ok()?;
    if !matches!(manifest.scheme(), "http" | "https") {
        return None;
    }
    let representation = manifest
        .fragment()
        .and_then(|fragment| fragment.strip_prefix("rep="))
        .map(|id| {
            url::form_urlencoded::parse(format!("x={id}").as_bytes())
                .next()
                .map(|(_, value)| value.into_owned())
                .unwrap_or_default()
        })?;
    manifest.set_fragment(None);
    Some(StreamUrl::Dash {
        manifest,
        representation,
    })
}

/// Downloads a manifest into memory.
async fn fetch_text(
    http: &HttpFetcher,
    url: &Url,
    headers: &[Header],
) -> Result<String, FetchError> {
    let request = SourceRequest {
        url: url.clone(),
        headers: headers.to_vec(),
    };
    let mut stream = http.fetch(&request, None, None).await?;
    let mut body = Vec::new();
    while let Some(chunk) = poll_fn(|context| stream.as_mut().poll_next(context)).await {
        body.extend_from_slice(&chunk?);
        if body.len() > MAX_MANIFEST {
            return Err(FetchError::Unsupported("manifest too large".into()));
        }
    }
    String::from_utf8(body).map_err(|_| FetchError::Unsupported("manifest is not UTF-8".into()))
}

/// Lower-case extension of the URL's last path segment.
fn url_extension(url: &Url) -> String {
    url.path()
        .rsplit('/')
        .next()
        .and_then(|name| name.rsplit_once('.'))
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default()
}

/// `1080p`, `1080p60`, or the bitrate when the height is unknown.
fn quality_label(height: Option<u32>, fps: Option<f64>, bitrate: u64) -> String {
    match height {
        Some(height) => match fps {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            Some(fps) if fps > 30.5 => format!("{height}p{}", fps.round() as u32),
            _ => format!("{height}p"),
        },
        None => format!("{} kbps", bitrate / 1000),
    }
}

/// `avc1.640028,mp4a.40.2` → `H.264 + AAC`.
fn codec_names<'a>(codecs: impl IntoIterator<Item = &'a str>) -> Option<String> {
    let mut names: Vec<&str> = Vec::new();
    for codec in codecs {
        let codec = codec.trim();
        let family = codec
            .split('.')
            .next()
            .unwrap_or(codec)
            .to_ascii_lowercase();
        let name = match family.as_str() {
            "" | "none" => continue,
            "avc1" | "avc3" | "h264" => "H.264",
            "hvc1" | "hev1" | "h265" | "hevc" => "H.265",
            "av01" | "av1" => "AV1",
            "vp09" | "vp9" => "VP9",
            "vp8" => "VP8",
            "mp4a" | "aac" => "AAC",
            "ac-3" => "AC-3",
            "ec-3" => "E-AC-3",
            "opus" => "Opus",
            "vorbis" => "Vorbis",
            "flac" | "fLaC" => "FLAC",
            _ => codec,
        };
        if !names.contains(&name) {
            names.push(name);
        }
    }
    (!names.is_empty()).then(|| names.join(" + "))
}

/// Size estimate from an average bitrate in bits per second.
fn estimate_size(bitrate: u64, seconds: f64) -> Option<u64> {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss
    )]
    let bytes = (bitrate as f64 * seconds / 8.0) as u64;
    (bytes > 0).then_some(bytes)
}

/// Container of combined tracks: MP4 and `WebM` pair with their own kind, anything else is MKV.
fn combined_extension(video: &str, audio: &str) -> &'static str {
    match (video, audio) {
        ("mp4", "m4a" | "mp4") => "mp4",
        ("webm", "webm") => "webm",
        _ => "mkv",
    }
}

#[allow(clippy::needless_pass_by_value)] // used as a `map_err` callback
fn media_error(error: FetchError) -> MediaError {
    match error {
        FetchError::Unsupported(message) => MediaError::Unsupported(message),
        error => MediaError::Network(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels() {
        assert_eq!(quality_label(Some(1080), Some(59.94), 0), "1080p60");
        assert_eq!(quality_label(Some(720), Some(30.0), 0), "720p");
        assert_eq!(quality_label(None, None, 2_500_000), "2500 kbps");
        assert_eq!(
            codec_names("avc1.640028,mp4a.40.2".split(',')).as_deref(),
            Some("H.264 + AAC")
        );
        assert_eq!(codec_names(["none", "opus"]).as_deref(), Some("Opus"));
        assert_eq!(codec_names(["none"]), None);
        assert_eq!(combined_extension("mp4", "m4a"), "mp4");
        assert_eq!(combined_extension("webm", "m4a"), "mkv");
    }

    #[test]
    fn stream_urls_round_trip() {
        let playlist = Url::parse("https://cdn.test/a/media.m3u8?sig=x").unwrap();
        let url = hls_stream_url(&playlist).unwrap();
        assert_eq!(url.scheme(), "hls+https");
        assert_eq!(parse_stream_url(&url), Some(StreamUrl::Hls(playlist)));

        let manifest = Url::parse("https://cdn.test/m.mpd?x=1#old").unwrap();
        let url = dash_stream_url(&manifest, "video 1/hd").unwrap();
        assert_eq!(
            parse_stream_url(&url),
            Some(StreamUrl::Dash {
                manifest: Url::parse("https://cdn.test/m.mpd?x=1").unwrap(),
                representation: "video 1/hd".into(),
            })
        );
        assert_eq!(
            parse_stream_url(&Url::parse("https://cdn.test/a").unwrap()),
            None
        );
        assert_eq!(
            parse_stream_url(&Url::parse("hls+file:///etc/passwd").unwrap()),
            None
        );
    }
}
