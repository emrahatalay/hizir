use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Lifecycle of a download. Transitions happen only through [`DownloadState::apply`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum DownloadState {
    Queued,
    Running,
    Paused,
    Completed,
    Failed,
    Cancelled,
}

/// Events that change the state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadEvent {
    /// Left the queue and started running.
    Start,
    /// Paused by the user.
    Pause,
    /// A paused or failed download goes back to the queue.
    Resume,
    /// The schedule window closed: a running download returns to the queue.
    Requeue,
    Complete,
    Fail,
    Cancel,
    /// Progress is reset and it starts over (e.g. the source changed).
    Restart,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("event {event:?} is invalid in state {from:?}")]
pub struct InvalidTransition {
    pub from: DownloadState,
    pub event: DownloadEvent,
}

impl DownloadState {
    /// Single source of truth for the state machine. Invalid transitions fail and change nothing.
    pub fn apply(self, event: DownloadEvent) -> Result<Self, InvalidTransition> {
        use DownloadEvent as E;
        use DownloadState as S;
        let next = match (self, event) {
            (S::Queued, E::Start) => S::Running,
            (S::Queued | S::Running, E::Pause) => S::Paused,
            (S::Paused | S::Failed, E::Resume)
            | (S::Running, E::Requeue)
            | (S::Paused | S::Failed | S::Cancelled | S::Queued, E::Restart) => S::Queued,
            (S::Running, E::Complete) => S::Completed,
            (S::Running, E::Fail) => S::Failed,
            (S::Queued | S::Running | S::Paused | S::Failed, E::Cancel) => S::Cancelled,
            (from, event) => return Err(InvalidTransition { from, event }),
        };
        Ok(next)
    }

    pub const fn is_finished(self) -> bool {
        matches!(self, Self::Completed | Self::Cancelled)
    }
}

#[cfg(test)]
mod tests {
    use super::{DownloadEvent as E, DownloadState as S};

    #[test]
    fn happy_path() {
        let state = S::Queued.apply(E::Start).and_then(|s| s.apply(E::Complete));
        assert_eq!(state, Ok(S::Completed));
    }

    #[test]
    fn pause_resume_cycle_returns_to_queue() {
        let state = S::Running.apply(E::Pause).and_then(|s| s.apply(E::Resume));
        assert_eq!(state, Ok(S::Queued));
    }

    #[test]
    fn finished_states_reject_everything_except_restart_from_cancel() {
        for event in [
            E::Start,
            E::Pause,
            E::Resume,
            E::Complete,
            E::Fail,
            E::Cancel,
            E::Restart,
        ] {
            assert!(S::Completed.apply(event).is_err(), "{event:?}");
        }
        assert_eq!(S::Cancelled.apply(E::Restart), Ok(S::Queued));
        assert!(S::Cancelled.apply(E::Resume).is_err());
    }

    #[test]
    fn failed_can_be_resumed_or_cancelled() {
        assert_eq!(S::Failed.apply(E::Resume), Ok(S::Queued));
        assert_eq!(S::Failed.apply(E::Cancel), Ok(S::Cancelled));
        assert!(S::Failed.apply(E::Complete).is_err());
    }

    #[test]
    fn requeue_only_from_running() {
        assert_eq!(S::Running.apply(E::Requeue), Ok(S::Queued));
        assert!(S::Paused.apply(E::Requeue).is_err());
    }
}
