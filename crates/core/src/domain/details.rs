//! Live inside view of one download for the progress window: what each connection is doing
//! and which byte ranges are still missing.

use serde::{Deserialize, Serialize};

use super::DownloadId;

/// What the download as a whole is doing right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Phase {
    /// Not running (queued, paused, finished...).
    Idle,
    /// First request to learn size and range support.
    Connecting,
    Receiving,
    /// Waiting before retrying the first request.
    Retrying,
    /// Data is complete; the checksum is being verified.
    Verifying,
}

/// State of one connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum ConnectionState {
    Connecting,
    Receiving,
    /// Waiting after an error before trying again.
    Retrying,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ConnectionView {
    /// 1-based, in the order connections were opened.
    pub number: u32,
    pub state: ConnectionState,
    /// Bytes this connection received in this run.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub downloaded: u64,
    /// Retry count of the current error, 0 when healthy.
    pub attempt: u8,
}

/// A part of the file still being downloaded: `[start, end)` belongs to it, `[start, head)`
/// is done. Everything outside the parts is complete.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SegmentView {
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub start: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub head: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub end: u64,
    /// A connection is working on it.
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct DownloadDetails {
    pub id: DownloadId,
    pub phase: Phase,
    /// Retry count while `phase` is `retrying`.
    pub attempt: u8,
    pub max_retries: u8,
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub size: Option<u64>,
    /// This download's own limit in bytes per second.
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub speed_limit: Option<u64>,
    /// Sorted by `start`. Empty when the size is unknown or the download is complete.
    pub segments: Vec<SegmentView>,
    pub connections: Vec<ConnectionView>,
}

/// Bytes used from the hourly quota.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct QuotaStatus {
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub limit: Option<u64>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub used: u64,
    /// Seconds until the hour is over; `None` before the first byte.
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub resets_in: Option<u64>,
    pub exhausted: bool,
}
