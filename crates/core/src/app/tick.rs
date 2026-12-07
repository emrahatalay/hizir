//! The single central timer. While downloads run it computes speed and ETA, drives the
//! adaptive connection count, requests checkpoints and sends progress diffs to the UI.
//! With nothing running it sleeps until woken (or until the queue window opens): no polling.

use std::{
    sync::{Arc, atomic::Ordering},
    time::Duration,
};

use tokio::time::MissedTickBehavior;

use super::{
    engine::{Inner, State},
    metrics::eta_seconds,
    quota,
};
use crate::domain::{DownloadState, ProgressPatch, UNBOUNDED};

const TICK: Duration = Duration::from_millis(250);
/// 6 × 250 ms = checkpoint every 1.5 s.
const CHECKPOINT_EVERY: u64 = 6;
/// Queue window and free slots are re-checked every second.
const SCHEDULE_EVERY: u64 = 4;

/// Values last sent to the UI for one download. `None` forces a send.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct Sent {
    downloaded: Option<u64>,
    speed: Option<u64>,
    eta: Option<i64>,
    connections: Option<u16>,
}

pub(crate) async fn run(inner: Arc<Inner>) {
    let mut count: u64 = 0;
    loop {
        if inner.shutdown.is_cancelled() {
            break;
        }
        if !has_running(&inner) {
            idle(&inner).await;
            if inner.shutdown.is_cancelled() {
                break;
            }
            inner.schedule().await;
            continue;
        }
        let mut interval = tokio::time::interval(TICK);
        interval.set_missed_tick_behavior(MissedTickBehavior::Skip);
        while has_running(&inner) {
            tokio::select! {
                () = inner.shutdown.cancelled() => break,
                _ = interval.tick() => {}
            }
            count += 1;
            let checkpoint = count.is_multiple_of(CHECKPOINT_EVERY);
            on_tick(&inner, checkpoint);
            // Tasks answer a checkpoint request within a tick (snapshot + fsync), so their
            // checkpoints are written together, in one transaction, on the following tick.
            if count % CHECKPOINT_EVERY == 1 {
                inner.flush_checkpoints().await;
            }
            if count.is_multiple_of(SCHEDULE_EVERY) {
                inner.schedule().await;
            }
        }
        inner.flush_checkpoints().await;
    }
}

fn has_running(inner: &Inner) -> bool {
    inner
        .lock()
        .entries
        .values()
        .any(|entry| entry.run.is_some())
}

/// Waits for a wake-up; while downloads wait for a queue's time window, also checks again
/// every minute (windows depend on the weekday too, so the next opening is not computed).
async fn idle(inner: &Inner) {
    let wait = {
        let state = inner.lock();
        let has_queued = state
            .entries
            .values()
            .any(|entry| entry.record.state == DownloadState::Queued);
        let scheduled = state.settings.queue_window.is_some()
            || state
                .settings
                .queues
                .iter()
                .any(|queue| queue.window.is_some());
        (has_queued && scheduled).then(|| Duration::from_secs(60))
    };
    match wait {
        Some(wait) => {
            tokio::select! {
                () = inner.shutdown.cancelled() => {}
                () = inner.wake.notified() => {}
                () = tokio::time::sleep(wait) => {}
            }
        }
        None => {
            tokio::select! {
                () = inner.shutdown.cancelled() => {}
                () = inner.wake.notified() => {}
            }
        }
    }
}

fn on_tick(inner: &Inner, checkpoint: bool) {
    let now = inner.deps.clock.now();
    let active = inner.deps.events.is_active();
    let mut patches = Vec::new();
    {
        let mut state = inner.lock();
        let reactivated = active && !state.sink_was_active;
        state.sink_was_active = active;
        update_runs(
            &mut state,
            now,
            checkpoint,
            active,
            reactivated,
            &mut patches,
        );
        let limit = state.settings.hourly_quota;
        let exhausted = state.quota.exhausted(now, limit);
        if exhausted != state.quota.crawling {
            state.quota.crawling = exhausted;
            inner.global_limiter.set_rate(quota::effective_rate(
                state.settings.global_speed_limit,
                exhausted,
            ));
        }
    }
    if !patches.is_empty() {
        inner.deps.events.progress(&patches);
    }
}

fn update_runs(
    state: &mut State,
    now: std::time::Instant,
    checkpoint: bool,
    active: bool,
    reactivated: bool,
    patches: &mut Vec<ProgressPatch>,
) {
    for entry in state.entries.values_mut() {
        let Some(run) = entry.run.as_mut() else {
            continue;
        };
        let shared = &run.shared;
        let downloaded = shared.downloaded.load(Ordering::Relaxed);
        // A restart from zero (server without ranges) lowers `downloaded`: nothing to count.
        state.quota.add(now, downloaded.saturating_sub(run.counted));
        run.counted = downloaded;
        let speed = run.meter.sample(now, downloaded);
        let throttled = shared.throttled.swap(false, Ordering::AcqRel);
        if let Some(controller) = run.adaptive.as_mut() {
            if throttled {
                controller.on_throttled(now);
            }
            let target = controller.observe(now, speed);
            if shared.desired.swap(target, Ordering::AcqRel) != target {
                shared.wake.notify_one();
            }
        }
        if checkpoint {
            shared.checkpoint_requested.store(true, Ordering::Release);
            shared.wake.notify_one();
        }
        if !active {
            continue;
        }
        if reactivated {
            run.sent = Sent::default();
        }
        let size = shared.size.load(Ordering::Relaxed);
        let remaining = (size != UNBOUNDED && size != 0).then(|| size.saturating_sub(downloaded));
        let eta = eta_seconds(remaining, speed)
            .map_or(-1, |seconds| i64::try_from(seconds).unwrap_or(i64::MAX));
        let connections = shared.active.load(Ordering::Relaxed);
        let patch = diff(
            &mut run.sent,
            entry.record.id,
            downloaded,
            speed,
            eta,
            connections,
        );
        if !patch.is_empty() {
            patches.push(patch);
        }
    }
}

fn diff(
    sent: &mut Sent,
    id: crate::domain::DownloadId,
    downloaded: u64,
    speed: u64,
    eta: i64,
    connections: u16,
) -> ProgressPatch {
    fn changed<T: PartialEq + Copy>(last: &mut Option<T>, value: T) -> Option<T> {
        if *last == Some(value) {
            None
        } else {
            *last = Some(value);
            Some(value)
        }
    }
    ProgressPatch {
        id,
        downloaded: changed(&mut sent.downloaded, downloaded),
        speed: changed(&mut sent.speed, speed),
        eta: changed(&mut sent.eta, eta),
        connections: changed(&mut sent.connections, connections),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::DownloadId;

    #[test]
    fn diff_sends_only_changed_fields() {
        let mut sent = Sent::default();
        let first = diff(&mut sent, DownloadId(1), 10, 5, 2, 4);
        assert_eq!(first.downloaded, Some(10));
        let second = diff(&mut sent, DownloadId(1), 20, 5, 2, 4);
        assert_eq!(second.downloaded, Some(20));
        assert_eq!(
            (second.speed, second.eta, second.connections),
            (None, None, None)
        );
        assert!(diff(&mut sent, DownloadId(1), 20, 5, 2, 4).is_empty());
    }
}
