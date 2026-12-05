//! Exponential backoff with full jitter, so simultaneous retries spread out.

use std::{
    hash::{BuildHasher, RandomState},
    time::Duration,
};

const BASE: Duration = Duration::from_millis(500);
const MAX: Duration = Duration::from_secs(30);

/// Delay for `attempt` (zero based), in `[0, min(MAX, BASE * 2^attempt)]`.
/// `random` is a value in `0..=1`.
pub fn backoff_delay(attempt: u32, random: f64) -> Duration {
    let cap = BASE.saturating_mul(1u32 << attempt.min(16)).min(MAX);
    cap.mul_f64(random.clamp(0.0, 1.0))
}

/// Cheap randomness without a dependency: std's hasher is randomly seeded on every call.
#[allow(clippy::cast_precision_loss)] // 53-bit values are exact in f64
pub fn random_unit() -> f64 {
    let value = (RandomState::new().hash_one(0u8) >> 11) as f64;
    value / (1u64 << 53) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grows_exponentially_and_caps() {
        assert_eq!(backoff_delay(0, 1.0), BASE);
        assert_eq!(backoff_delay(3, 1.0), BASE * 8);
        assert_eq!(backoff_delay(30, 1.0), MAX);
        assert_eq!(backoff_delay(5, 0.0), Duration::ZERO);
    }

    #[test]
    fn random_is_in_unit_interval() {
        for _ in 0..100 {
            let value = random_unit();
            assert!((0.0..1.0).contains(&value));
        }
    }
}
