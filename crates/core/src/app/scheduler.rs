//! Queue decisions: which downloads start, and which wait because the time window closed.

use crate::domain::{DownloadId, QueueWindow};

#[derive(Debug, Default, PartialEq, Eq)]
pub struct QueueDecision {
    pub start: Vec<DownloadId>,
    /// The window closed: running downloads go back to the queue.
    pub requeue: Vec<DownloadId>,
}

/// `queued` is in insertion order; first in, first started.
pub fn decide(
    queued: &[DownloadId],
    running: &[DownloadId],
    max_concurrent: usize,
    window: Option<QueueWindow>,
    minute_of_day: u16,
) -> QueueDecision {
    if window.is_some_and(|window| !window.contains(minute_of_day)) {
        return QueueDecision {
            start: Vec::new(),
            requeue: running.to_vec(),
        };
    }
    let free = max_concurrent.saturating_sub(running.len());
    QueueDecision {
        start: queued.iter().copied().take(free).collect(),
        requeue: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(values: &[i64]) -> Vec<DownloadId> {
        values.iter().copied().map(DownloadId).collect()
    }

    #[test]
    fn fills_free_slots_in_order() {
        let decision = decide(&ids(&[3, 4, 5]), &ids(&[1]), 3, None, 0);
        assert_eq!(decision.start, ids(&[3, 4]));
        assert_eq!(decision.requeue, Vec::<DownloadId>::new());
    }

    #[test]
    fn full_queue_starts_nothing() {
        assert_eq!(
            decide(&ids(&[3]), &ids(&[1, 2]), 2, None, 0).start,
            Vec::<DownloadId>::new()
        );
    }

    #[test]
    fn closed_window_requeues_running() {
        let window = QueueWindow {
            start_minute: 120,
            stop_minute: 240,
        };
        let decision = decide(&ids(&[3]), &ids(&[1]), 3, Some(window), 60);
        assert_eq!(decision.start, Vec::<DownloadId>::new());
        assert_eq!(decision.requeue, ids(&[1]));
        assert_eq!(
            decide(&ids(&[3]), &[], 3, Some(window), 130).start,
            ids(&[3])
        );
    }
}
