use std::time::Instant;

/// Time source; tests use a fake.
pub trait Clock: Send + Sync {
    fn now(&self) -> Instant;
    fn unix_seconds(&self) -> i64;
    /// Minutes since local midnight (0..1440).
    fn local_minute_of_day(&self) -> u16;
    /// Local day of the week, 0 = Monday.
    fn local_weekday(&self) -> u8;
}
