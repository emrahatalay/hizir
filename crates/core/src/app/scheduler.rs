//! Queue decisions: which downloads start, and which wait because the time window closed.

use crate::domain::{DownloadId, QueueWindow, Settings};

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

/// Limits and time window of one queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QueueSpec {
    pub id: u32,
    pub max_concurrent: usize,
    pub window: Option<QueueWindow>,
}

impl QueueSpec {
    /// The main queue (id 0) and every extra queue of the settings.
    pub fn all(settings: &Settings) -> Vec<Self> {
        std::iter::once(Self {
            id: 0,
            max_concurrent: usize::from(settings.max_concurrent),
            window: settings.queue_window,
        })
        .chain(settings.queues.iter().map(|queue| Self {
            id: queue.id,
            max_concurrent: usize::from(queue.max_concurrent),
            window: queue.window,
        }))
        .collect()
    }
}

/// Each queue fills its own slots inside its own window. Downloads of a queue that no longer
/// exists belong to the main queue. `queued` and `running` carry each download's queue.
pub fn decide_queues(
    specs: &[QueueSpec],
    queued: &[(DownloadId, u32)],
    running: &[(DownloadId, u32)],
    minute_of_day: u16,
    weekday: u8,
) -> QueueDecision {
    let home = |queue: u32| {
        if specs.iter().any(|spec| spec.id == queue) {
            queue
        } else {
            0
        }
    };
    let mut decision = QueueDecision::default();
    for spec in specs {
        let mine = |list: &[(DownloadId, u32)]| -> Vec<DownloadId> {
            list.iter()
                .filter(|(_, queue)| home(*queue) == spec.id)
                .map(|(id, _)| *id)
                .collect()
        };
        let (waiting, active) = (mine(queued), mine(running));
        if spec
            .window
            .is_some_and(|window| !window.is_open(minute_of_day, weekday))
        {
            decision.requeue.extend(active);
            continue;
        }
        let free = spec.max_concurrent.saturating_sub(active.len());
        decision.start.extend(waiting.into_iter().take(free));
    }
    decision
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
            days: crate::domain::EVERY_DAY,
        };
        let decision = decide(&ids(&[3]), &ids(&[1]), 3, Some(window), 60);
        assert_eq!(decision.start, Vec::<DownloadId>::new());
        assert_eq!(decision.requeue, ids(&[1]));
        assert_eq!(
            decide(&ids(&[3]), &[], 3, Some(window), 130).start,
            ids(&[3])
        );
    }

    #[test]
    fn queues_have_their_own_slots_and_windows() {
        let night = QueueWindow {
            start_minute: 23 * 60,
            stop_minute: 7 * 60,
            days: crate::domain::EVERY_DAY,
        };
        let specs = [
            QueueSpec {
                id: 0,
                max_concurrent: 1,
                window: None,
            },
            QueueSpec {
                id: 1,
                max_concurrent: 2,
                window: Some(night),
            },
        ];
        let queued = [
            (DownloadId(3), 0),
            (DownloadId(4), 1),
            (DownloadId(5), 1),
            (DownloadId(6), 9), // a deleted queue: handled by the main queue
        ];
        let noon = decide_queues(&specs, &queued, &[(DownloadId(1), 1)], 12 * 60, 0);
        assert_eq!(
            noon.start,
            ids(&[3]),
            "night queue waits, main fills its one slot"
        );
        assert_eq!(
            noon.requeue,
            ids(&[1]),
            "night queue's download stops at noon"
        );
        let night_time = decide_queues(&specs, &queued, &[], 23 * 60 + 30, 0);
        assert_eq!(night_time.start, ids(&[3, 4, 5]));
    }
}
