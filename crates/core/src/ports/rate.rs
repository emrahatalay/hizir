use std::sync::Arc;

use async_trait::async_trait;

/// Speed limiter. Contract: `acquire(n)` waits until n bytes may be spent and returns at once
/// when unlimited. `set_rate` may be called while downloads run.
#[async_trait]
pub trait RateLimiter: Send + Sync {
    async fn acquire(&self, bytes: u32);
    /// Cheap check so callers can skip `acquire` on the hot path when there is no limit.
    fn is_limited(&self) -> bool;
    fn set_rate(&self, bytes_per_second: Option<u64>);
}

/// Creates a limiter for one download.
pub trait RateLimiterFactory: Send + Sync {
    fn create(&self, bytes_per_second: Option<u64>) -> Arc<dyn RateLimiter>;
}
