//! Media downloads: a stream or a video page resolved into one or more plain downloads,
//! optionally combined afterwards (separate video and audio tracks).

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use url::Url;

use super::{DownloadId, Header};

/// What the browser found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MediaKind {
    /// A plain audio/video file.
    File,
    /// HLS manifest (`.m3u8`).
    Hls,
    /// MPEG-DASH manifest (`.mpd`).
    Dash,
    /// A page a site-specific resolver understands (`YouTube` via `yt-dlp`).
    Page,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaQuery {
    pub kind: MediaKind,
    pub url: Url,
    pub title: Option<String>,
    /// Cookie, Referer, User-Agent from the browser.
    pub headers: Vec<Header>,
}

/// What a choice contains; lets the browser label it in its own language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ChoiceKind {
    /// Video with sound.
    Video,
    /// Sound only.
    Audio,
}

/// Why a choice cannot be used right now (localized by the browser extension).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ChoiceNote {
    /// Separate tracks must be combined and ffmpeg was not found.
    NeedsFfmpeg,
}

/// One entry of the quality list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaChoice {
    pub id: String,
    pub kind: ChoiceKind,
    /// e.g. `1080p60 MP4`, `M4A 129 kbps`.
    pub label: String,
    /// Codecs, e.g. `H.264 + AAC`.
    pub detail: Option<String>,
    /// Exact or estimated total size in bytes.
    pub size: Option<u64>,
    pub available: bool,
    pub note: Option<ChoiceNote>,
}

/// One download a choice turns into.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaStream {
    /// May use a stream scheme (`hls+https`, `dash+https`) handled by a segmented fetcher.
    pub url: Url,
    pub headers: Vec<Header>,
    /// Extension of the downloaded file before combining (`mp4`, `m4a`, `ts`, `webm`).
    pub extension: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaPlan {
    pub streams: Vec<MediaStream>,
    /// Extension of the final file.
    pub output_extension: String,
    /// The streams must go through the muxer (combine tracks or change the container).
    pub mux: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaOption {
    pub choice: MediaChoice,
    pub plan: MediaPlan,
}

/// A resolver's answer: the title and every downloadable option, best first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedMedia {
    pub title: String,
    pub options: Vec<MediaOption>,
}

/// The quality list sent to the browser.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaInfo {
    pub title: String,
    pub choices: Vec<MediaChoice>,
}

/// Downloads whose files are combined into one when all of them complete.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaJob {
    pub id: i64,
    pub parts: Vec<DownloadId>,
    pub directory: PathBuf,
    pub output_name: String,
    /// Last muxer failure, if combining failed and awaits a manual retry.
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum MediaError {
    #[error("{0} is not installed")]
    ToolMissing(&'static str),
    #[error("{tool} failed: {message}")]
    Tool { tool: &'static str, message: String },
    #[error("network error: {0}")]
    Network(String),
    #[error("live streams are not supported")]
    Live,
    #[error("the media is DRM-protected or encrypted")]
    Encrypted,
    #[error("unsupported media: {0}")]
    Unsupported(String),
    #[error("unknown choice")]
    UnknownChoice,
    #[error("{0}")]
    Engine(String),
}
