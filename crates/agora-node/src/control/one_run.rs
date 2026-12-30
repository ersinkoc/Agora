//! t-17716: a costly answer many windows ask for at once (which agent programs are installed): made by one run at a time, and shared by
//! those who waited for it.

use std::sync::{Arc, Condvar, Mutex, MutexGuard};

/// The runs of one answer. An asker gets the answer of a run that began after it asked, never an older one: what it did just before (an
/// install) is in it. So however many wait, two more runs answer them all.
pub(super) struct OneRun<T> {
    state: Mutex<Runs<T>>,
    ended: Condvar,
}

struct Runs<T> {
    /// How many runs began; the last one has this number.
    begun: u64,
    running: bool,
    /// The answer of the last run that came to its end, with its number.
    last: Option<(u64, Arc<T>)>,
    /// How many wait for a run; with none left the answer is let go.
    waiting: usize,
}

impl<T> Default for OneRun<T> {
    fn default() -> Self {
        Self {
            state: Mutex::new(Runs {
                begun: 0,
                running: false,
                last: None,
                waiting: 0,
            }),
            ended: Condvar::new(),
        }
    }
}

/// Ends the run it stands for, also when the run panicked: another asker then makes its own.
struct Running<'a, T>(&'a OneRun<T>);

impl<T> Drop for Running<'_, T> {
    fn drop(&mut self) {
        self.0.lock().running = false;
        self.0.ended.notify_all();
    }
}

impl<T> OneRun<T> {
    fn lock(&self) -> MutexGuard<'_, Runs<T>> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The answer of `make`, run here, or of another asker's run that begins after this call. `make` runs without any lock of this.
    pub(super) fn ask(&self, make: impl FnOnce() -> T) -> Arc<T> {
        let mut g = self.lock();
        let wanted = g.begun + 1;
        while g.running {
            g.waiting += 1;
            g = self.ended.wait(g).unwrap_or_else(|e| e.into_inner());
            g.waiting -= 1;
            let shared = g
                .last
                .as_ref()
                .filter(|(n, _)| *n >= wanted)
                .map(|(_, answer)| Arc::clone(answer));
            if let Some(answer) = shared {
                if g.waiting == 0 {
                    g.last = None;
                }
                return answer;
            }
        }
        g.begun += 1;
        let number = g.begun;
        g.running = true;
        drop(g);
        let running = Running(self);
        let answer = Arc::new(make());
        {
            let mut g = self.lock();
            g.last = (g.waiting > 0).then(|| (number, Arc::clone(&answer)));
        }
        drop(running);
        answer
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc::channel;
    use std::time::{Duration, Instant};

    /// Twenty askers behind a run that is going on: they share one more run, which began after they asked, and never the one before.
    #[test]
    fn those_who_wait_share_one_run_that_began_after_they_asked() {
        let one = Arc::new(OneRun::default());
        let runs = Arc::new(AtomicUsize::new(0));
        let (inside, is_inside) = channel();
        let (go, may_go) = channel::<()>();
        let first = {
            let (one, runs) = (Arc::clone(&one), Arc::clone(&runs));
            std::thread::spawn(move || {
                *one.ask(|| {
                    inside.send(()).unwrap();
                    may_go.recv().unwrap();
                    runs.fetch_add(1, Ordering::SeqCst) + 1
                })
            })
        };
        is_inside.recv_timeout(Duration::from_secs(20)).unwrap();
        let waiters: Vec<_> = (0..20)
            .map(|_| {
                let (one, runs) = (Arc::clone(&one), Arc::clone(&runs));
                std::thread::spawn(move || *one.ask(|| runs.fetch_add(1, Ordering::SeqCst) + 1))
            })
            .collect();
        let until = Instant::now() + Duration::from_secs(20);
        while one.lock().waiting < 20 {
            assert!(Instant::now() < until, "all twenty wait");
            std::thread::sleep(Duration::from_millis(1));
        }
        go.send(()).unwrap();
        assert_eq!(first.join().unwrap(), 1);
        for w in waiters {
            assert_eq!(w.join().unwrap(), 2, "the second run's answer");
        }
        assert_eq!(runs.load(Ordering::SeqCst), 2);
        assert!(one.lock().last.is_none(), "nothing is kept");
        // Nobody waits: a new question is a new run.
        assert_eq!(*one.ask(|| 7), 7);
    }

    #[test]
    fn a_run_that_panics_holds_nobody_up() {
        let one = Arc::new(OneRun::<u8>::default());
        let other = Arc::clone(&one);
        assert!(std::thread::spawn(move || other.ask(|| panic!("as asked")))
            .join()
            .is_err());
        assert_eq!(*one.ask(|| 3), 3);
    }
}
