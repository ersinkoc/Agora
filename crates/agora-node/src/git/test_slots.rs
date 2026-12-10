use std::sync::{Condvar, Mutex, PoisonError};

const MAX_ACTIVE: usize = 2;
static ACTIVE: Mutex<usize> = Mutex::new(0);
static ROOM: Condvar = Condvar::new();

struct Slot;

impl Drop for Slot {
    fn drop(&mut self) {
        *ACTIVE.lock().unwrap_or_else(PoisonError::into_inner) -= 1;
        ROOM.notify_one();
    }
}

thread_local! {
    static SLOT: Slot = {
        let active = ACTIVE.lock().unwrap_or_else(PoisonError::into_inner);
        let mut active = ROOM
            .wait_while(active, |active| *active >= MAX_ACTIVE)
            .unwrap_or_else(PoisonError::into_inner);
        *active += 1;
        Slot
    };
}

/// Limit concurrent Git fixtures so their process startup does not exhaust checkpoint deadlines.
/// Take one slot per libtest thread, even when its test creates several repositories. The thread
/// releases it after the test and its fixture cleanup, including on panic.
pub(super) fn enter() {
    SLOT.with(|_| ());
}
