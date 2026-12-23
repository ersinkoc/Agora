//! Whether the wall clock may be trusted to delete by age (F517953). A machine's clock can read weeks ahead for a while (an empty
//! battery, a virtual machine brought back, a wrong setting), and what is removed as "older than 30 days" at that moment is gone for
//! good. So nothing a person made or reads is removed by age on one look: the wall clock must first have run evenly with the
//! monotonic one for [`BETWEEN`]. A process's first look, so its start, never counts as the second. A clock that stays wrong for longer
//! than that is taken as right.
//!
//! Where the monotonic clock stands still in sleep (Linux, macOS), a look after a sleep starts over. Looks may be far apart (one at each
//! post): two that agree are enough. The caller passes both clocks in.

use std::time::{Duration, Instant};

/// How long the wall clock must have run evenly.
pub const BETWEEN: Duration = Duration::from_secs(15 * 60);
/// How far the two clocks may differ between one look and the next (a correction from the network).
const SLACK_MS: u64 = 5 * 60 * 1000;

/// The looks so far of one clean-up.
#[derive(Debug, Default)]
pub struct SteadyClock {
    /// Since when every look agreed with the one before, and the last look: the wall clock's milliseconds and the monotonic time.
    seen: Option<(Instant, u64, Instant)>,
}

impl SteadyClock {
    /// Looks at the clocks: `wall_ms` is the wall clock now, `at` the monotonic one. Whether what is old by the wall clock may go.
    pub fn look_at(&mut self, wall_ms: u64, at: Instant) -> bool {
        let since = self.seen.and_then(|(since, wall, last)| {
            let passed = at.saturating_duration_since(last).as_millis();
            let due = wall.saturating_add(u64::try_from(passed).unwrap_or(u64::MAX));
            (wall_ms.abs_diff(due) <= SLACK_MS).then_some(since)
        });
        self.seen = Some((since.unwrap_or(at), wall_ms, at));
        since.is_some_and(|s| at.saturating_duration_since(s) >= BETWEEN)
    }

    /// When it was last looked at.
    pub fn last(&self) -> Option<Instant> {
        self.seen.map(|(_, _, last)| last)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = 24 * 3_600_000;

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
}
