//! t-13898 (F519171): the helpers a start's own resume refused because their parent did not run (`agent.parent_not_running`) wait
//! here for that parent. Once the same parent is put back (a person's Start again or Resume, or the node's own resume), each of its
//! helpers is ready to be tried once more, by the start's resume: in its order, gap and limits, under the owner's resume policy as it
//! reads at that turn. Only for [`WAIT`] after the start; nothing looks at the parents meanwhile: a parent's put-back wakes the start's
//! resume, and a list with nothing parked lets it end.

use std::collections::HashSet;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// How long after the node's start a helper still waits for its parent.
pub(crate) const WAIT: Duration = Duration::from_secs(60 * 60);

#[derive(Default)]
struct State {
    /// `(helper, parent)`, in the order the start refused them.
    parked: Vec<(String, String)>,
    /// Helpers whose parent was put back, to be tried once more.
    ready: Vec<String>,
    /// Helpers parked once: never parked again (each is tried once more, no more).
    seen: HashSet<String>,
    stopped: bool,
}

pub(crate) struct ParkedHelpers {
    st: Mutex<State>,
    woken: Condvar,
    until: Instant,
}

impl ParkedHelpers {
    /// For a node that started at `started`: helpers wait for their parent until `wait` after it ([`WAIT`]).
    pub(crate) fn new(started: Instant, wait: Duration) -> Self {
        Self {
            st: Mutex::new(State::default()),
            woken: Condvar::new(),
            until: started + wait,
        }
    }

    fn st(&self) -> MutexGuard<'_, State> {
        self.st.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The start refused `helper` because `parent` did not run: it waits for `parent`, unless it waited once already, the wait is over
    /// or the node stops. `parent_runs` is asked after it was parked, with this list's lock let go (it takes the supervisor's, which a
    /// launch may hold for long): a parent put back between the refusal and the park readies it then, and a put-back after the park
    /// readies it itself (each takes what it readies, so it is readied once).
    pub(crate) fn park(&self, helper: &str, parent: &str, parent_runs: impl FnOnce() -> bool) {
        {
            let mut st = self.st();
            if st.stopped || Instant::now() >= self.until || !st.seen.insert(helper.to_string()) {
                return;
            }
            st.parked.push((helper.to_string(), parent.to_string()));
        }
        if parent_runs() {
            self.parent_back(parent);
        }
    }

    /// `parent` was put back: the helpers that wait for it are ready.
    pub(crate) fn parent_back(&self, parent: &str) {
        let mut st = self.st();
        if st.parked.is_empty() {
            return;
        }
        let before = st.ready.len();
        let mut i = 0;
        while i < st.parked.len() {
            if st.parked[i].1 == parent {
                let (helper, _) = st.parked.remove(i);
                st.ready.push(helper);
            } else {
                i += 1;
            }
        }
        let woke = st.ready.len() > before;
        drop(st);
        if woke {
            self.woken.notify_all();
        }
    }

    /// Whether any helper waits or is ready.
    pub(crate) fn any(&self) -> bool {
        let st = self.st();
        !st.parked.is_empty() || !st.ready.is_empty()
    }

    /// The helpers ready now, waiting for one if none is: `None` once the node stops, the wait is over, or nothing waits any more.
    pub(crate) fn wait_ready(&self) -> Option<Vec<String>> {
        let mut st = self.st();
        loop {
            if st.stopped {
                return None;
            }
            if !st.ready.is_empty() {
                return Some(std::mem::take(&mut st.ready));
            }
            let now = Instant::now();
            if st.parked.is_empty() || now >= self.until {
                st.parked.clear();
                return None;
            }
            st = self
                .woken
                .wait_timeout(st, self.until - now)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }

    /// The node stops: nothing waits any more.
    pub(crate) fn stop(&self) {
        let mut st = self.st();
        st.stopped = true;
        st.parked.clear();
        st.ready.clear();
        drop(st);
        self.woken.notify_all();
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn a_helper_waits_for_its_own_parent_and_is_tried_once_more_only() {
        let p = ParkedHelpers::new(Instant::now(), WAIT);
        assert!(!p.any());
        p.park("agent-2", "agent-1", || false);
        p.park("agent-4", "agent-3", || false);
        assert!(p.any());
        // Another parent's put-back readies nobody.
        p.parent_back("agent-9");
        p.parent_back("agent-1");
        assert_eq!(p.wait_ready(), Some(vec!["agent-2".to_string()]));
        // Parked once: refused again, it does not wait again.
        p.park("agent-2", "agent-1", || false);
        p.parent_back("agent-1");
        p.parent_back("agent-3");
        assert_eq!(p.wait_ready(), Some(vec!["agent-4".to_string()]));
        assert_eq!(p.wait_ready(), None, "nothing waits any more");
    }

    #[test]
    fn a_parent_back_before_the_park_readies_its_helper_at_once() {
        let p = ParkedHelpers::new(Instant::now(), WAIT);
        p.parent_back("agent-1");
        p.park("agent-2", "agent-1", || true);
        assert_eq!(p.wait_ready(), Some(vec!["agent-2".to_string()]));
    }

    #[test]
    fn the_wait_ends_with_the_stop_and_after_its_hour() {
        let p = Arc::new(ParkedHelpers::new(Instant::now(), WAIT));
        p.park("agent-2", "agent-1", || false);
        let waiter = {
            let p = Arc::clone(&p);
            std::thread::spawn(move || p.wait_ready())
        };
        p.stop();
        assert_eq!(waiter.join().unwrap(), None);
        p.park("agent-3", "agent-1", || false);
        assert!(!p.any(), "a stopped node parks nothing");
        // A start whose wait is over: nothing waits.
        let old = ParkedHelpers::new(Instant::now(), Duration::ZERO);
        old.park("agent-2", "agent-1", || false);
        assert!(!old.any());
        assert_eq!(old.wait_ready(), None);
    }
}
