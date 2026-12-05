use crate::domain::{LifecycleEvent, ProgressPatch};

/// Delivers events to the UI. Contract: never blocks. With no listener `is_active()` is false
/// and the engine builds no progress patches (no wasted work while the window is closed).
pub trait EventSink: Send + Sync {
    fn is_active(&self) -> bool;
    fn progress(&self, patches: &[ProgressPatch]);
    fn lifecycle(&self, event: &LifecycleEvent);
}
