//! Adaptive detection interval: how long to wait before the next screen check.
//!
//! Every terminal uses the same adaptive pace, whether anyone is looking at it or not. A terminal whose
//! state has been stable backs off up to a ceiling, and any change snaps it back.

use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pacer {
    pub min: Duration,
    pub max: Duration,
    stable_ticks: u32,
}

impl Default for Pacer {
    fn default() -> Self {
        Self {
            min: Duration::from_millis(100),
            max: Duration::from_secs(2),
            stable_ticks: 0,
        }
    }
}

impl Pacer {
    /// Record the outcome of a check: `changed` is whether the detected state differed from the last one.
    pub fn record(&mut self, changed: bool) {
        self.stable_ticks = if changed {
            0
        } else {
            self.stable_ticks.saturating_add(1)
        };
    }

    /// Time to wait before the next check.
    pub fn interval(&self) -> Duration {
        // Double every 4 stable ticks, so a quiet terminal reaches the ceiling within a few seconds.
        let shift = (self.stable_ticks / 4).min(8);
        self.min.saturating_mul(1 << shift).min(self.max)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_terminals_back_off_to_the_ceiling_and_a_change_resets() {
        let mut p = Pacer::default();
        let start = p.interval();
        for _ in 0..40 {
            p.record(false);
        }
        assert_eq!(p.interval(), p.max);
        p.record(true);
        assert_eq!(p.interval(), start);
    }

    #[test]
    fn interval_never_exceeds_the_ceiling() {
        let mut p = Pacer::default();
        for _ in 0..100_000 {
            p.record(false);
        }
        assert_eq!(p.interval(), p.max);
    }
}
