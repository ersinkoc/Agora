//! A live node deadline: a signed wall-clock end and the steady time left when the node accepted it.
//! An expiry observed on either clock is final for this object, even if the wall clock moves back.
//! If the clock was fast when accepted, this can end access before the signed wall end; the person signs again.

use std::cell::Cell;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub(crate) struct Until {
    wall_end_ms: u64,
    steady_end: Option<Instant>,
    ended: Cell<bool>,
}

impl Until {
    pub(crate) fn new(now_ms: u64, wall_end_ms: u64) -> Self {
        let remaining = wall_end_ms.saturating_sub(now_ms);
        Self {
            wall_end_ms,
            // An unrepresentable steady end is treated as ended, never as an unbounded grant.
            steady_end: Instant::now().checked_add(Duration::from_millis(remaining)),
            ended: Cell::new(now_ms >= wall_end_ms),
        }
    }

    pub(crate) fn ended(&self, now_ms: u64) -> bool {
        if self.ended.get()
            || now_ms >= self.wall_end_ms
            || self.steady_end.is_none_or(|end| Instant::now() >= end)
        {
            self.ended.set(true);
            true
        } else {
            false
        }
    }

    /// The steady bound alone. Long-lived grants may refuse a wall-clock jump without saving that refusal as an end.
    pub(crate) fn steady_elapsed(&self) -> bool {
        self.steady_end.is_none_or(|end| Instant::now() >= end)
    }

    pub(crate) fn wall_passed(&self, now_ms: u64) -> bool {
        now_ms >= self.wall_end_ms
    }
}
