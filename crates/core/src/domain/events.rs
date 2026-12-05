use serde::{Deserialize, Serialize};

use super::{DownloadId, DownloadView};

/// Progress fields that changed in one tick. `None` means unchanged.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct ProgressPatch {
    pub id: DownloadId,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(as = "Option<f64>"))]
    pub downloaded: Option<u64>,
    /// Bytes per second.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(as = "Option<f64>"))]
    pub speed: Option<u64>,
    /// Seconds; `-1` means unknown.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(as = "Option<f64>"))]
    pub eta: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connections: Option<u16>,
}

impl ProgressPatch {
    pub const fn is_empty(&self) -> bool {
        self.downloaded.is_none()
            && self.speed.is_none()
            && self.eta.is_none()
            && self.connections.is_none()
    }
}

/// Rare events: added, state changed, removed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[allow(clippy::large_enum_variant)] // short-lived, sent a few times per state change
pub enum LifecycleEvent {
    /// Added, or its state or summary changed.
    Upserted(DownloadView),
    Removed(DownloadId),
    /// Everything in the queue finished (used by "shut down when done").
    QueueFinished,
}
