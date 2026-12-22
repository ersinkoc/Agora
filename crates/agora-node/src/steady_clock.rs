//! Whether the wall clock may be trusted to delete by age (F517953). A machine's clock can read weeks ahead for a while (an empty
//! battery, a virtual machine brought back, a wrong setting), and what is removed as "older than 30 days" at that moment is gone for
//! good. So nothing a person made or reads is removed by age on one look: the wall clock must first have run evenly with the
//! monotonic one for [`BETWEEN`], looked at every [`LOOK_EVERY`]. A process's first look, so its start, never counts as the second. A
//! clock that stays wrong for longer than that is taken as right.
//!
//! Where the monotonic clock stands still in sleep (Linux, macOS), a look after a sleep starts over. A laptop used for twenty minutes at a
//! time must still keep the promise of the 30 days, so the looks are their own, apart from the clean-ups, and a clean-up that was due
//! too early is done as soon as the clock is trusted ([`AgedSweep`]).

use std::time::{Duration, Instant};

/// How long the wall clock must have run evenly.
pub const BETWEEN: Duration = Duration::from_secs(15 * 60);
/// How often [`AgedSweep::due`] looks.
pub const LOOK_EVERY: Duration = Duration::from_secs(2 * 60);
/// How far the two clocks may differ between one look and the next (a correction from the network).
const SLACK_MS: u64 = 5 * 60 * 1000;

/// The looks so far of one clean-up.
#[derive(Debug, Default)]
pub struct SteadyClock {
    /// Since when every look agreed with the one before, and the last look: the wall clock's milliseconds and the monotonic time.
    seen: Option<(Instant, u64, Instant)>,
}

impl SteadyClock {
    /// Looks at the clocks: `wall_ms` is the wall clock now. Whether what is old by it may go.
    pub fn look(&mut self, wall_ms: u64) -> bool {
        self.look_at(wall_ms, Instant::now())
    }

    fn look_at(&mut self, wall_ms: u64, at: Instant) -> bool {
        let since = self.seen.and_then(|(since, wall, last)| {
            let passed = at.saturating_duration_since(last).as_millis();
            let due = wall.saturating_add(u64::try_from(passed).unwrap_or(u64::MAX));
            (wall_ms.abs_diff(due) <= SLACK_MS).then_some(since)
        });
        self.seen = Some((since.unwrap_or(at), wall_ms, at));
        since.is_some_and(|s| at.saturating_duration_since(s) >= BETWEEN)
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
        let look = self.clock.seen.is_none_or(|s| past(s.2, LOOK_EVERY));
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

    /// Looks given as (monotonic hours since the first, how far the wall clock is off in ms).
    fn looks(of: &[(f64, i64)]) -> Vec<bool> {
        let (mut c, start) = (SteadyClock::default(), Instant::now());
        of.iter()
            .map(|(h, off)| {
                let passed = Duration::from_secs_f64(h * 3600.0);
                let wall = 1_000 * DAY + u64::try_from(passed.as_millis()).unwrap_or(0);
                c.look_at(wall.saturating_add_signed(*off), start + passed)
            })
            .collect()
    }

    #[test]
    fn an_even_clock_is_trusted_a_quarter_after_the_first_look() {
        assert_eq!(
            looks(&[(0.0, 0), (0.1, 0), (0.24, 0), (0.25, 0), (0.3, 60_000)]),
            [false, false, false, true, true]
        );
    }

    /// 40 days ahead for one look, at the start or later, and right again: nothing goes at either, nor in the quarter after.
    #[test]
    fn a_clock_that_jumps_starts_over() {
        let ahead = 40 * 24 * 3_600_000;
        assert_eq!(
            looks(&[(0.0, ahead), (0.25, 0), (0.4, 0), (0.5, 0)]),
            [false, false, false, true]
        );
        assert_eq!(
            looks(&[(0.0, 0), (0.3, 0), (0.6, ahead), (0.9, 0), (1.2, 0)]),
            [false, true, false, false, true]
        );
        // Set back counts the same; so does a sleep, which only the wall clock sees.
        assert_eq!(looks(&[(0.0, 0), (0.3, -ahead)]), [false, false]);
    }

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
