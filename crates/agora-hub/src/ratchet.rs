//! The time a rate limiter judges by (M1.5 audit, T18 and T146). A limiter keeps its time from running backward, so a wall clock that
//! steps back cannot shorten a lockout or hand out tokens twice. It used to do that with a high-water mark that only the wall clock moved:
//! after one reading far ahead (a machine that wakes with a wrong clock, set right again) the mark stayed there, the limiter's time stood
//! still, and a lockout set afterwards never ended (the token buckets never refilled). Now the time also runs on a monotonic clock.

use std::time::Instant;

/// A limiter's time: never behind what it has seen, and always running.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct Ratchet {
    observed_ms: u64,
    last: Option<Instant>,
}

impl Ratchet {
    /// The time to judge by at a call that read `wall_ms` on the wall clock and `mono` on the monotonic clock: the later of the wall
    /// clock and the last time plus what the monotonic clock ran since the last call.
    /// - A wall clock that steps back changes nothing: the last time plus the elapsed time is later.
    /// - A wall clock that read far ahead once and came back leaves the limiter's time running at the real rate from there, so a lock set
    ///   at that time ends after its own length of real time.
    /// - A suspended machine (the monotonic clock stands still while the wall clock moves on) gets the wall clock, the later of the two.
    pub(crate) fn now(&mut self, wall_ms: u64, mono: Instant) -> u64 {
        let ran = self.last.map_or(0, |before| {
            u64::try_from(mono.saturating_duration_since(before).as_millis()).unwrap_or(u64::MAX)
        });
        let now = wall_ms.max(self.observed_ms.saturating_add(ran));
        self.observed_ms = now;
        self.last = Some(mono);
        now
    }
}

/// The monotonic clock a limiter reads; a test hands it one it moves by hand.
#[derive(Clone, Default)]
pub(crate) struct Mono {
    #[cfg(test)]
    fake: Option<std::sync::Arc<dyn Fn() -> Instant + Send + Sync>>,
}

impl std::fmt::Debug for Mono {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Mono")
    }
}

impl Mono {
    pub(crate) fn instant(&self) -> Instant {
        #[cfg(test)]
        if let Some(fake) = &self.fake {
            return fake();
        }
        Instant::now()
    }

    #[cfg(test)]
    pub(crate) fn fake(f: impl Fn() -> Instant + Send + Sync + 'static) -> Self {
        Self {
            fake: Some(std::sync::Arc::new(f)),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::time::Duration;

    const BASE: u64 = 1_700_000_000_000;
    const HOUR: u64 = 60 * 60 * 1000;

    #[test]
    fn the_time_runs_with_the_wall_clock_while_the_two_agree() {
        let (mut r, t0) = (Ratchet::default(), Instant::now());
        assert_eq!(r.now(BASE, t0), BASE);
        assert_eq!(
            r.now(BASE + 5_000, t0 + Duration::from_secs(5)),
            BASE + 5_000
        );
        assert_eq!(
            r.now(BASE + 9_000, t0 + Duration::from_secs(9)),
            BASE + 9_000
        );
    }

    /// A wall clock that steps back never moves the time back, and the time goes on at the real rate.
    #[test]
    fn a_wall_clock_that_steps_back_never_moves_the_time_back() {
        let (mut r, t0) = (Ratchet::default(), Instant::now());
        assert_eq!(r.now(BASE, t0), BASE);
        assert_eq!(
            r.now(BASE - HOUR, t0 + Duration::from_secs(1)),
            BASE + 1_000
        );
        assert_eq!(
            r.now(BASE - HOUR + 61_000, t0 + Duration::from_secs(62)),
            BASE + 62_000
        );
    }

    /// The case of T18: one reading a year ahead, then the clock comes back. What is measured between two readings is real time again.
    #[test]
    fn a_wall_clock_read_far_ahead_once_leaves_the_time_running_at_the_real_rate() {
        let (mut r, t0) = (Ratchet::default(), Instant::now());
        let far = BASE + 365 * 24 * HOUR;
        assert_eq!(r.now(far, t0), far);
        let first = r.now(BASE + 10_000, t0 + Duration::from_secs(10));
        let later = r.now(BASE + 2 * HOUR, t0 + Duration::from_secs(2 * 60 * 60));
        assert_eq!(first, far + 10_000);
        assert_eq!(
            later - first,
            2 * HOUR - 10_000,
            "two hours of real time pass between the two"
        );
    }

    /// A suspended machine: the monotonic clock stands still while the wall clock moves on. The wall clock is the later one, so the time
    /// is not left behind it.
    #[test]
    fn a_suspend_is_covered_by_the_wall_clock_being_the_later_of_the_two() {
        let (mut r, t0) = (Ratchet::default(), Instant::now());
        assert_eq!(r.now(BASE, t0), BASE);
        assert_eq!(
            r.now(BASE + 8 * HOUR, t0 + Duration::from_secs(1)),
            BASE + 8 * HOUR
        );
        // And on from there at the real rate.
        assert_eq!(
            r.now(BASE + 8 * HOUR + 3_000, t0 + Duration::from_secs(4)),
            BASE + 8 * HOUR + 3_000
        );
    }

    #[test]
    fn non_monotonic_instant_and_u64_max_wall_clock_saturate_safely() {
        let (mut r, t1) = (Ratchet::default(), Instant::now());
        let t0 = t1.checked_sub(Duration::from_secs(5)).unwrap_or(t1);
        assert_eq!(r.now(BASE, t1), BASE);
        // Even if mono goes backward to t0, observed_ms never regresses.
        assert_eq!(r.now(BASE - 10_000, t0), BASE);
        // u64::MAX wall clock saturates cleanly on subsequent monotonic ticks.
        assert_eq!(r.now(u64::MAX, t1), u64::MAX);
        assert_eq!(r.now(0, t1 + Duration::from_secs(10)), u64::MAX);
    }
}
