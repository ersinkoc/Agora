//! A flag that wakes the one thread that waits for it, so that thread need not look at it at intervals.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::thread::Thread;

#[derive(Default)]
pub struct Nudge {
    set: AtomicBool,
    sleeper: Mutex<Option<Thread>>,
}

impl Nudge {
    /// Sets the flag and wakes the thread that waits for it. One given while that thread is at work stays set, and its next park
    /// ends at once.
    pub fn give(&self) {
        self.set.store(true, Ordering::Release);
        let sleeper = self.sleeper.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(thread) = sleeper.as_ref() {
            thread.unpark();
        }
    }

    /// The calling thread parks between its looks at [`Self::take`]: [`Self::give`] unparks it from now on. Called before the first
    /// look, so a flag set before is seen by that look.
    pub fn sleeps_here(&self) {
        *self.sleeper.lock().unwrap_or_else(|e| e.into_inner()) = Some(std::thread::current());
    }

    /// Whether it was given since the last call.
    pub fn take(&self) -> bool {
        self.set.swap(false, Ordering::AcqRel)
    }

    #[cfg(test)]
    pub(crate) fn is_set(&self) -> bool {
        self.set.load(Ordering::Acquire)
    }
}
