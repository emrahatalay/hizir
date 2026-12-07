use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use url::Url;

use super::{ByteRange, DownloadState, FailureReason, Header, Validator};

/// Same type as the SQLite rowid; carried as `number` in the UI.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(transparent)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, type = "number"))]
pub struct DownloadId(pub i64);

/// Connection count policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", content = "count", rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Connections {
    /// Starts at 4 and grows with speed up to the configured maximum.
    Adaptive,
    /// Fixed, 1–32.
    Fixed(u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum HashAlgorithm {
    Sha256,
    Md5,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Checksum {
    pub algorithm: HashAlgorithm,
    /// Lowercase hex.
    pub expected: String,
}

/// Downloads that make up one file (the tracks of a media download). The UI shows them as a
/// single row named `name`; the group is cleared once they are combined.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct DownloadGroup {
    /// Unique per group.
    pub key: String,
    /// File name of the combined result.
    pub name: String,
    /// Set when combining the finished parts failed; cleared when retrying or combined.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge_error: Option<String>,
}

/// What is known about a download before it is added (the information dialog).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct DownloadPreview {
    pub file_name: String,
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub size: Option<u64>,
    /// The server accepts ranges: parallel connections and pause/resume work.
    pub resumable: bool,
    /// Folder the file goes to unless changed (category subfolder included).
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub directory: PathBuf,
}

/// A download added by the user.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct NewDownload {
    /// The first is the primary source, the rest are mirrors. At least one is required.
    #[cfg_attr(feature = "ts", ts(type = "string[]"))]
    pub sources: Vec<Url>,
    /// When empty, the configured download folder (and category subfolder) is used.
    #[cfg_attr(feature = "ts", ts(as = "Option<String>"))]
    pub directory: Option<PathBuf>,
    pub file_name: Option<String>,
    pub headers: Vec<Header>,
    pub connections: Option<Connections>,
    #[cfg_attr(feature = "ts", ts(as = "Option<f64>"))]
    pub speed_limit: Option<u64>,
    pub checksum: Option<Checksum>,
    pub start_paused: bool,
    pub group: Option<DownloadGroup>,
    /// 0 is the main queue.
    pub queue: u32,
}

/// Persistent state of a download: the SQLite row and the engine's in-memory copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadRecord {
    pub id: DownloadId,
    pub sources: Vec<Url>,
    pub headers: Vec<Header>,
    pub directory: PathBuf,
    /// May be unknown before `probe`.
    pub file_name: Option<String>,
    pub state: DownloadState,
    pub error: Option<FailureReason>,
    pub size: Option<u64>,
    pub accepts_ranges: bool,
    pub validator: Validator,
    pub downloaded: u64,
    /// Ranges not yet written. Empty with `downloaded == 0` means it never started.
    pub remaining: Vec<ByteRange>,
    pub connections: Option<Connections>,
    pub speed_limit: Option<u64>,
    pub checksum: Option<Checksum>,
    pub created_at: i64,
    pub finished_at: Option<i64>,
    pub group: Option<DownloadGroup>,
    pub queue: u32,
}

/// Suffix appended to in-progress files until download and verification succeed.
pub const PARTIAL_EXTENSION: &str = "hizir";

/// Temporary on-disk name used while a download is still unfinished.
pub fn partial_file_name(file_name: &str) -> String {
    format!("{file_name}.{PARTIAL_EXTENSION}")
}

impl DownloadRecord {
    pub fn target_path(&self) -> Option<PathBuf> {
        self.file_name
            .as_ref()
            .map(|name| self.directory.join(name))
    }

    pub fn partial_path(&self) -> Option<PathBuf> {
        self.file_name
            .as_ref()
            .map(|name| self.directory.join(partial_file_name(name)))
    }

    /// Has a file been created and partly downloaded already?
    pub fn has_progress(&self) -> bool {
        self.downloaded > 0 || !self.remaining.is_empty()
    }

    /// Resets progress so the source is downloaded from scratch.
    pub fn reset_progress(&mut self) {
        self.downloaded = 0;
        self.remaining.clear();
        self.size = None;
        self.validator = Validator::default();
        self.error = None;
    }

    pub fn view(&self) -> DownloadView {
        DownloadView {
            id: self.id,
            url: self
                .sources
                .first()
                .map(ToString::to_string)
                .unwrap_or_default(),
            file_name: self.file_name.clone(),
            directory: self.directory.to_string_lossy().into_owned(),
            state: self.state,
            error: self.error.clone(),
            size: self.size,
            downloaded: self.downloaded,
            created_at: self.created_at,
            finished_at: self.finished_at,
            group: self.group.clone(),
            queue: self.queue,
        }
    }
}

/// Summary sent to the UI (live speed/ETA arrive via [`super::ProgressPatch`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct DownloadView {
    pub id: DownloadId,
    pub url: String,
    pub file_name: Option<String>,
    pub directory: String,
    pub state: DownloadState,
    pub error: Option<FailureReason>,
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub size: Option<u64>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub downloaded: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub created_at: i64,
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub finished_at: Option<i64>,
    pub group: Option<DownloadGroup>,
    pub queue: u32,
}

/// Periodic save: only the progress fields that change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checkpoint {
    pub id: DownloadId,
    pub downloaded: u64,
    pub remaining: Vec<ByteRange>,
}
