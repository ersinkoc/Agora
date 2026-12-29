//! Wait-free, coalescing wakeup signal for the node's supervision loop (t-16620).
//!
//! `notify` never blocks, never locks, and never panics: it sets one atomic flag and unparks the registered supervision thread.
//! A burst of wakes (for example many processes exiting at once) coalesces into at most one extra pass, spaced by at least
//! [`MIN_WAKE_GAP`] after a pass started by a previous wake, so a burst cannot turn into a spin loop.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::thread::{self, Thread};
use std::time::{Duration, Instant};

/// Earliest gap between two consecutive passes begun by a wake (t-16620 burst guard).
pub const MIN_WAKE_GAP: Duration = Duration::from_millis(10);

#[derive(Default)]
pub(crate) struct SuperviseWake {
    pending: AtomicBool,
    thread: OnceLock<Thread>,
}

impl SuperviseWake {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Register the single thread that calls [`Self::wait_timeout`]. Later calls are ignored.
    pub(crate) fn register(&self, thread: Thread) {
        let _ = self.thread.set(thread);
    }

    /// Request another supervision pass. Wait-free: never blocks, never locks, never panics.
    pub(crate) fn notify(&self) {
        self.pending.store(true, Ordering::Release);
        if let Some(t) = self.thread.get() {
            t.unpark();
        }
    }

    /// Wait up to `timeout` for a [`Self::notify`].
    ///
    /// Returns `true` when woken by a signal (and updates `last_wake_pass`), or `false` when `timeout` elapsed.
    /// After a pass started by a wake, the next wake-begun pass starts at least `min_gap` later so bursts coalesce.
    pub(crate) fn wait_timeout_gap(
        &self,
        timeout: Duration,
        min_gap: Duration,
        last_wake_pass: &mut Option<Instant>,
    ) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            if self.pending.load(Ordering::Acquire) {
                if let Some(last) = *last_wake_pass {
                    let wait = min_gap.saturating_sub(last.elapsed());
                    if !wait.is_zero() {
                        let stop = Instant::now()
                            + wait.min(deadline.saturating_duration_since(Instant::now()));
                        while Instant::now() < stop {
                            thread::park_timeout(stop.saturating_duration_since(Instant::now()));
                        }
                    }
                }
                if self.pending.swap(false, Ordering::AcqRel) {
                    *last_wake_pass = Some(Instant::now());
                    return true;
                }
            }
            let now = Instant::now();
            if now >= deadline {
                return false;
            }
            thread::park_timeout(deadline.saturating_duration_since(now));
        }
    }

    pub(crate) fn wait_timeout(
        &self,
        timeout: Duration,
        last_wake_pass: &mut Option<Instant>,
    ) -> bool {
        self.wait_timeout_gap(timeout, MIN_WAKE_GAP, last_wake_pass)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn wakes_immediately_when_idle_and_times_out_when_quiet() {
        let wake = Arc::new(SuperviseWake::new());
        wake.register(thread::current());
        let mut last = None;

        // Quiet timeout returns false.
        let t0 = Instant::now();
        assert!(!wake.wait_timeout_gap(Duration::from_millis(20), MIN_WAKE_GAP, &mut last));
        assert!(t0.elapsed() >= Duration::from_millis(15));
        assert!(last.is_none());

        // Real wake arrives while parked and returns true promptly.
        let w = Arc::clone(&wake);
        let h = thread::spawn(move || {
            thread::sleep(Duration::from_millis(10));
            w.notify();
        });
        let t1 = Instant::now();
        assert!(wake.wait_timeout_gap(Duration::from_secs(2), MIN_WAKE_GAP, &mut last));
        assert!(t1.elapsed() < Duration::from_secs(2));
        assert!(last.is_some());
        h.join().unwrap();
    }

    #[test]
    fn burst_of_one_hundred_wakes_coalesces_with_min_gap() {
        let wake = Arc::new(SuperviseWake::new());
        wake.register(thread::current());
        let mut last = None;

        for _ in 0..100 {
            wake.notify();
        }
        assert!(wake.wait_timeout_gap(Duration::from_millis(100), MIN_WAKE_GAP, &mut last));
        // All 100 notifications coalesced into this one pass.
        assert!(!wake.wait_timeout_gap(Duration::from_millis(20), MIN_WAKE_GAP, &mut last));

        // Rapid second wake immediately after a wake-begun pass waits at least MIN_WAKE_GAP.
        let start = Instant::now();
        wake.notify();
        assert!(wake.wait_timeout_gap(Duration::from_millis(100), MIN_WAKE_GAP, &mut last));
        let first_gap = start.elapsed();
        wake.notify();
        assert!(wake.wait_timeout_gap(Duration::from_millis(100), MIN_WAKE_GAP, &mut last));
        let second_gap = start.elapsed() - first_gap;
        assert!(
            second_gap >= Duration::from_millis(8),
            "gap was {second_gap:?}"
        );
    }
}
