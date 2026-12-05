//! Hourly download quota: once the bytes of the current hour reach the limit, every download
//! crawls (shared limiter) until the hour is over. The hour starts with the first byte after
//! the previous one ended.

use std::time::{Duration, Instant};

use crate::domain::QuotaStatus;

pub const WINDOW: Duration = Duration::from_secs(3600);
/// Speed while the quota is used up. Not zero: a sleeping worker would not wake when the hour
/// ends, and connections stay alive.
pub const CRAWL: u64 = 1024;

#[derive(Debug, Default)]
pub(crate) struct QuotaMeter {
    started: Option<Instant>,
    used: u64,
    /// The shared limiter currently runs at the crawl speed.
    pub crawling: bool,
}

impl QuotaMeter {
    fn roll(&mut self, now: Instant) {
        if self
            .started
            .is_some_and(|started| now.duration_since(started) >= WINDOW)
        {
            self.started = None;
            self.used = 0;
        }
    }

    pub fn add(&mut self, now: Instant, bytes: u64) {
        self.roll(now);
        if bytes == 0 {
            return;
        }
        self.started.get_or_insert(now);
        self.used = self.used.saturating_add(bytes);
    }

    pub fn exhausted(&mut self, now: Instant, limit: Option<u64>) -> bool {
        self.roll(now);
        limit.is_some_and(|limit| self.used >= limit)
    }

    pub fn status(&mut self, now: Instant, limit: Option<u64>) -> QuotaStatus {
        self.roll(now);
        let resets_in = self
            .started
            .map(|started| WINDOW.saturating_sub(now.duration_since(started)).as_secs());
        QuotaStatus {
            limit,
            used: self.used,
            resets_in,
            exhausted: limit.is_some_and(|limit| self.used >= limit),
        }
    }
}

/// The shared limiter's rate: the user's limit, or the crawl while the quota is used up.
pub fn effective_rate(limit: Option<u64>, exhausted: bool) -> Option<u64> {
    if exhausted {
        Some(limit.map_or(CRAWL, |limit| limit.min(CRAWL)))
    } else {
        limit
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quota_fills_and_resets_after_an_hour() {
        let start = Instant::now();
        let mut meter = QuotaMeter::default();
        meter.add(start, 600);
        assert!(!meter.exhausted(start, Some(1000)));
        meter.add(start + Duration::from_secs(60), 500);
        assert!(meter.exhausted(start + Duration::from_secs(61), Some(1000)));
        assert!(!meter.exhausted(start, None));
        let status = meter.status(start + Duration::from_secs(600), Some(1000));
        assert_eq!(status.resets_in, Some(3000));
        assert_eq!(status.used, 1100);
        let later = start + WINDOW;
        assert!(!meter.exhausted(later, Some(1000)));
        assert_eq!(meter.status(later, Some(1000)).resets_in, None);
    }

    #[test]
    fn crawl_never_raises_a_lower_limit() {
        assert_eq!(effective_rate(Some(500), true), Some(500));
        assert_eq!(effective_rate(None, true), Some(CRAWL));
        assert_eq!(effective_rate(Some(5000), false), Some(5000));
    }
}
