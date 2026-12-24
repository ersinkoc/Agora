//! When a clean-up by age is due, and whether the wall clock may be trusted for it (F517953, [`agora_core::steady_clock`]). A laptop used
//! for twenty minutes at a time must still keep the promise of the 30 days, so the looks at the clock, one every [`LOOK_EVERY`], are
//! their own, apart from the clean-ups, and a clean-up that was due too early is done as soon as the clock is trusted ([`AgedSweep`]).

use std::time::{Duration, Instant};

use agora_core::steady_clock::{LongWait, SteadyClock};

/// How often [`AgedSweep::due`] looks.
pub const LOOK_EVERY: Duration = Duration::from_secs(2 * 60);

/// Sleeps `wait`, the time the machine is asleep counted too ([`LongWait`], t-14148). For the waits of hours between two looks at
/// something, never for a limit.
pub fn pause(wait: Duration) {
    let long = LongWait::new(wait, crate::grants::now_ms(), Instant::now());
    while let Some(rest) = long.rest(crate::grants::now_ms(), Instant::now()) {
        std::thread::sleep(rest);
    }
}

/// When a clean-up is due, and whether it may go by age.
#[derive(Debug, Default)]
pub struct AgedSweep {
    clock: SteadyClock,
    /// The last clean-up.
    swept: Option<Instant>,
    /// It could not go by age: it is due again once the clock is trusted.
    held: bool,
}

impl AgedSweep {
    /// Asked often: `Some` when a clean-up is due now, the first at once and then one `every`, with whether it may go by age.
    pub fn due(&mut self, wall_ms: u64, every: Duration) -> Option<bool> {
        self.due_at(wall_ms, Instant::now(), every)
    }

    /// A clean-up is done now, due or not: whether it may go by age.
    pub fn now(&mut self, wall_ms: u64) -> bool {
        self.now_at(wall_ms, Instant::now())
    }

    fn now_at(&mut self, wall_ms: u64, at: Instant) -> bool {
        let aged = self.clock.look_at(wall_ms, at);
        self.swept = Some(at);
        self.held = !aged;
        aged
    }

    fn due_at(&mut self, wall_ms: u64, at: Instant, every: Duration) -> Option<bool> {
        let past = |t: Instant, d: Duration| at.saturating_duration_since(t) >= d;
        if self.swept.is_none_or(|t| past(t, every)) {
            return Some(self.now_at(wall_ms, at));
        }
        let look = self.clock.last().is_none_or(|t| past(t, LOOK_EVERY));
        if look && self.clock.look_at(wall_ms, at) && self.held {
            return Some(self.now_at(wall_ms, at));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: u64 = 3_600_000;
    const DAY: u64 = 24 * HOUR;

    /// A machine awake for 25 minutes at a time, an hour of sleep between: a clean-up due every hour awake goes by age within the
    /// stretch it is due in, or, due too late in one, within the next.
    #[test]
    fn short_stretches_awake_still_clean_up_by_age() {
        let every = Duration::from_secs(3600);
        let (mut s, start) = (AgedSweep::default(), Instant::now());
        let mut aged = Vec::new();
        for minute in 0..200u64 {
            let stretch = minute / 25;
            let wall = 1_000 * DAY + minute * 60_000 + stretch * HOUR;
            let at = start + Duration::from_secs(minute * 60);
            match s.due_at(wall, at, every) {
                Some(true) => aged.push(minute),
                Some(false) => assert!(s.held),
                None => {}
            }
        }
        // Due at 0, 76 and 152, each too early in its stretch: it waited for the clock.
        assert_eq!(aged, [16, 92, 166], "{aged:?}");
    }
}
