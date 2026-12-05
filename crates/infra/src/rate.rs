//! Token bucket speed limiter.
//!
//! One short critical section per call: tokens are reserved up front (the balance may go
//! negative) and the caller sleeps off the debt outside the lock, so waiters never contend.

use std::{
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use async_trait::async_trait;
use hizir_core::ports::{RateLimiter, RateLimiterFactory};

/// Burst allowance as a fraction of one second of the rate.
const BURST_SECONDS: f64 = 0.25;
const MIN_BURST: f64 = 16.0 * 1024.0;

#[derive(Debug)]
pub struct TokenBucket {
    /// Bytes per second; 0 means unlimited. Read on the hot path without the lock.
    rate: AtomicU64,
    state: Mutex<BucketState>,
}

#[derive(Debug)]
struct BucketState {
    tokens: f64,
    last: Instant,
}

impl TokenBucket {
    pub fn new(bytes_per_second: Option<u64>) -> Self {
        Self {
            rate: AtomicU64::new(bytes_per_second.unwrap_or(0)),
            state: Mutex::new(BucketState {
                tokens: 0.0,
                last: Instant::now(),
            }),
        }
    }

    /// Reserves `bytes` and returns how long the caller must wait to stay within the rate.
    #[allow(clippy::cast_precision_loss)] // rates and chunk sizes are far below 2^52
    fn reserve(&self, bytes: u32, now: Instant) -> Duration {
        let rate = self.rate.load(Ordering::Relaxed);
        if rate == 0 {
            return Duration::ZERO;
        }
        let rate = rate as f64;
        let burst = (rate * BURST_SECONDS).max(MIN_BURST);
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let elapsed = now.saturating_duration_since(state.last).as_secs_f64();
        state.last = now;
        state.tokens = elapsed.mul_add(rate, state.tokens).min(burst) - f64::from(bytes);
        if state.tokens >= 0.0 {
            Duration::ZERO
        } else {
            Duration::from_secs_f64(-state.tokens / rate)
        }
    }
}

#[async_trait]
impl RateLimiter for TokenBucket {
    async fn acquire(&self, bytes: u32) {
        let wait = self.reserve(bytes, Instant::now());
        if !wait.is_zero() {
            tokio::time::sleep(wait).await;
        }
    }

    fn is_limited(&self) -> bool {
        self.rate.load(Ordering::Relaxed) != 0
    }

    fn set_rate(&self, bytes_per_second: Option<u64>) {
        self.rate
            .store(bytes_per_second.unwrap_or(0), Ordering::Relaxed);
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct TokenBucketFactory;

impl RateLimiterFactory for TokenBucketFactory {
    fn create(&self, bytes_per_second: Option<u64>) -> Arc<dyn RateLimiter> {
        Arc::new(TokenBucket::new(bytes_per_second))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unlimited_never_waits() {
        let bucket = TokenBucket::new(None);
        assert!(!bucket.is_limited());
        assert_eq!(bucket.reserve(u32::MAX, Instant::now()), Duration::ZERO);
    }

    #[test]
    fn debt_turns_into_wait_time() {
        let bucket = TokenBucket::new(Some(1000));
        let now = Instant::now();
        let wait = bucket.reserve(500, now);
        assert!((wait.as_secs_f64() - 0.5).abs() < 0.01, "{wait:?}");
        let wait = bucket.reserve(500, now);
        assert!((wait.as_secs_f64() - 1.0).abs() < 0.01, "{wait:?}");
    }

    #[test]
    fn long_run_average_matches_rate() {
        let bucket = TokenBucket::new(Some(100_000));
        let start = Instant::now();
        let mut clock = start;
        for _ in 0..1000 {
            clock += bucket.reserve(16 * 1024, clock);
        }
        let seconds = clock.duration_since(start).as_secs_f64();
        let rate = 1000.0 * 16.0 * 1024.0 / seconds;
        assert!((rate - 100_000.0).abs() / 100_000.0 < 0.02, "{rate}");
    }
}
