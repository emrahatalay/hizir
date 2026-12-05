//! Speed (EMA) and time remaining.

use std::time::Instant;

/// Measures speed with an exponential moving average, smoothing spikes so the ETA stays calm.
#[derive(Debug, Clone)]
pub struct SpeedMeter {
    /// Weight of a new sample, in (0, 1].
    alpha: f64,
    average: f64,
    last: Option<(Instant, u64)>,
}

impl SpeedMeter {
    pub const fn new(alpha: f64) -> Self {
        Self {
            alpha,
            average: 0.0,
            last: None,
        }
    }

    /// Records the total bytes downloaded and returns the current speed in bytes per second.
    pub fn sample(&mut self, now: Instant, total_bytes: u64) -> u64 {
        if let Some((at, bytes)) = self.last {
            let elapsed = now.saturating_duration_since(at).as_secs_f64();
            if elapsed < 0.001 {
                return self.speed();
            }
            #[allow(clippy::cast_precision_loss)] // byte deltas fit f64 precision well enough
            let instant = total_bytes.saturating_sub(bytes) as f64 / elapsed;
            self.average = if self.average == 0.0 {
                instant
            } else {
                self.alpha
                    .mul_add(instant, (1.0 - self.alpha) * self.average)
            };
        }
        self.last = Some((now, total_bytes));
        self.speed()
    }

    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // speed is never negative
    pub fn speed(&self) -> u64 {
        self.average.round() as u64
    }
}

impl Default for SpeedMeter {
    fn default() -> Self {
        Self::new(0.3)
    }
}

/// Seconds remaining; `None` when the size is unknown or the speed is zero.
pub fn eta_seconds(remaining: Option<u64>, speed: u64) -> Option<u64> {
    let remaining = remaining?;
    if speed == 0 {
        return (remaining == 0).then_some(0);
    }
    Some(remaining.div_ceil(speed))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn first_sample_has_no_speed() {
        let mut meter = SpeedMeter::default();
        assert_eq!(meter.sample(Instant::now(), 1000), 0);
    }

    #[test]
    fn steady_rate_converges() {
        let mut meter = SpeedMeter::new(0.5);
        let start = Instant::now();
        for second in 0..20u64 {
            meter.sample(start + Duration::from_secs(second), second * 1000);
        }
        assert_eq!(meter.speed(), 1000);
    }

    #[test]
    fn smooths_spikes() {
        let mut meter = SpeedMeter::new(0.3);
        let start = Instant::now();
        meter.sample(start, 0);
        meter.sample(start + Duration::from_secs(1), 1000);
        let after_spike = meter.sample(start + Duration::from_secs(2), 11_000);
        assert!(after_spike < 10_000 && after_spike > 1000, "{after_spike}");
    }

    #[test]
    fn eta() {
        assert_eq!(eta_seconds(Some(1000), 300), Some(4));
        assert_eq!(eta_seconds(Some(1000), 0), None);
        assert_eq!(eta_seconds(Some(0), 0), Some(0));
        assert_eq!(eta_seconds(None, 100), None);
    }
}
