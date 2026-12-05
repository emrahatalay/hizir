//! Adaptive connection count: adds connections while speed improves, stops at a plateau,
//! and backs off when the server asks us to slow down.

use std::time::{Duration, Instant};

const INITIAL: u16 = 4;
const STEP: u16 = 2;
/// New connections must raise total speed by at least this factor.
const MIN_GAIN: f64 = 1.10;
/// How long to wait before judging the effect of new connections.
const WINDOW: Duration = Duration::from_secs(2);

#[derive(Debug, Clone)]
pub struct AdaptiveController {
    target: u16,
    ceiling: u16,
    baseline: Option<u64>,
    last_change: Option<Instant>,
}

impl AdaptiveController {
    pub fn new(max: u16) -> Self {
        let ceiling = max.max(1);
        Self {
            target: INITIAL.min(ceiling),
            ceiling,
            baseline: None,
            last_change: None,
        }
    }

    pub const fn target(&self) -> u16 {
        self.target
    }

    /// Reports total speed on every tick; returns the current target connection count.
    pub fn observe(&mut self, now: Instant, speed: u64) -> u16 {
        let Some(changed_at) = self.last_change else {
            self.last_change = Some(now);
            return self.target;
        };
        if now.saturating_duration_since(changed_at) < WINDOW || speed == 0 {
            return self.target;
        }
        self.last_change = Some(now);
        match self.baseline {
            None => self.grow(speed),
            #[allow(clippy::cast_precision_loss)]
            Some(baseline) if speed as f64 >= baseline as f64 * MIN_GAIN => self.grow(speed),
            Some(_) => {}
        }
        self.target
    }

    fn grow(&mut self, speed: u64) {
        self.baseline = Some(speed);
        self.target = (self.target + STEP).min(self.ceiling);
    }

    /// 429/503 or refused connections: halve the target and keep it as this download's ceiling.
    pub fn on_throttled(&mut self, now: Instant) {
        self.ceiling = (self.target / 2).max(1);
        self.target = self.ceiling;
        self.last_change = Some(now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(controller: &mut AdaptiveController, start: Instant, speeds: &[u64]) -> Vec<u16> {
        speeds
            .iter()
            .enumerate()
            .map(|(step, speed)| {
                controller.observe(start + WINDOW * u32::try_from(step).unwrap(), *speed)
            })
            .collect()
    }

    #[test]
    fn grows_while_speed_improves_and_stops_at_plateau() {
        let mut controller = AdaptiveController::new(16);
        let targets = run(
            &mut controller,
            Instant::now(),
            &[0, 100, 200, 300, 305, 306, 310],
        );
        assert_eq!(targets, vec![4, 6, 8, 10, 10, 10, 10]);
    }

    #[test]
    fn respects_ceiling() {
        let mut controller = AdaptiveController::new(5);
        let targets = run(&mut controller, Instant::now(), &[0, 100, 200, 400]);
        assert_eq!(targets.last(), Some(&5));
    }

    #[test]
    fn ignores_samples_inside_window() {
        let mut controller = AdaptiveController::new(16);
        let start = Instant::now();
        controller.observe(start, 0);
        assert_eq!(
            controller.observe(start + Duration::from_millis(500), 1000),
            4
        );
    }

    #[test]
    fn throttling_halves_and_caps() {
        let mut controller = AdaptiveController::new(16);
        let start = Instant::now();
        run(&mut controller, start, &[0, 100, 200]);
        assert_eq!(controller.target(), 8);
        controller.on_throttled(start);
        assert_eq!(controller.target(), 4);
        let later = start + WINDOW * 10;
        assert_eq!(controller.observe(later, 10_000), 4);
    }
}
