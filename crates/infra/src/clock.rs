//! Wall clock and monotonic time.

use std::time::{Instant, SystemTime, UNIX_EPOCH};

use chrono::{Datelike, Timelike};
use hizir_core::ports::Clock;

#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Instant {
        Instant::now()
    }

    fn unix_seconds(&self) -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| {
                i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX)
            })
    }

    fn local_minute_of_day(&self) -> u16 {
        let now = chrono::Local::now();
        u16::try_from(now.hour() * 60 + now.minute()).unwrap_or(0)
    }

    fn local_weekday(&self) -> u8 {
        u8::try_from(chrono::Local::now().weekday().num_days_from_monday()).unwrap_or(0)
    }
}
