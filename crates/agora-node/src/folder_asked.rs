//! A question to the system about a folder, asked on another thread, for a limited time: the folder may lie on a drive that is gone, whose
//! system call never ends, and nothing can end it from outside. At most one thread waits for one folder, however often it is asked about.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// How many threads that ask are kept between the questions.
const KEPT: usize = 2;
/// An answer that took longer is a slow one, whose time is noted.
pub(crate) const SLOW: Duration = Duration::from_millis(500);

type Answer<T> = std::io::Result<T>;

/// One question. It brings the asking thread's own sender, by which that thread is kept for the next one.
struct Question<T> {
    of: Arc<Asked<T>>,
    folder: PathBuf,
    say: Sender<Answer<T>>,
    again: Sender<Question<T>>,
}

pub(crate) struct Asked<T> {
    ask: fn(&Path) -> Answer<T>,
    /// The folders being asked about now, each by one thread, and since when.
    open: Mutex<HashMap<PathBuf, Instant>>,
    ended: Condvar,
    /// How long the last answer took, for the folders where it was a slow one (t-16080). The answer itself is not kept: it is an old one.
    slow: Mutex<HashMap<PathBuf, Duration>>,
    /// The threads that wait for a question; they end with this.
    kept: Mutex<Vec<Sender<Question<T>>>>,
}

impl<T: Send + 'static> Asked<T> {
    pub(crate) fn new(ask: fn(&Path) -> Answer<T>) -> Arc<Self> {
        Arc::new(Self {
            ask,
            open: Mutex::default(),
            ended: Condvar::new(),
            slow: Mutex::default(),
            kept: Mutex::default(),
        })
    }

    /// What the system says about `folder` now. `None`: it has not answered within `limit`. That thread is left behind, and the folder is
    /// not asked about again until it ends. When it hangs already, `patient` waits for it `limit` from now on; who is not has waited
    /// for it before, or another has: `limit` counts from its beginning.
    pub(crate) fn of(
        self: &Arc<Self>,
        folder: &Path,
        limit: Duration,
        patient: bool,
    ) -> Option<Answer<T>> {
        let until = Instant::now() + limit;
        let mut open = self.open();
        while let Some(since) = open.get(folder) {
            let until = if patient { until } else { *since + limit };
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return None;
            }
            open = self
                .ended
                .wait_timeout(open, left)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
        match self.begin(open, folder) {
            Ok(said) => said
                .recv_timeout(until.saturating_duration_since(Instant::now()))
                .ok(),
            Err(answer) => Some(answer),
        }
    }

    /// [`Self::of`] for several folders at once (each named once), for `limit` altogether: one that hangs keeps no other waiting.
    pub(crate) fn each(
        self: &Arc<Self>,
        folders: &[PathBuf],
        limit: Duration,
    ) -> Vec<Option<Answer<T>>> {
        let until = Instant::now() + limit;
        let begun: Vec<_> = folders
            .iter()
            .map(|f| {
                let open = self.open();
                (!open.contains_key(f)).then(|| self.begin(open, f))
            })
            .collect();
        begun
            .into_iter()
            .zip(folders)
            .map(|(begun, folder)| match begun {
                Some(Ok(said)) => said
                    .recv_timeout(until.saturating_duration_since(Instant::now()))
                    .ok(),
                Some(Err(answer)) => Some(answer),
                None => self.of(folder, limit, false),
            })
            .collect()
    }

    /// Has another thread ask about `folder`, which nobody asks about now. `Err`: no thread was to be had, and it was asked here.
    fn begin(
        self: &Arc<Self>,
        mut open: MutexGuard<'_, HashMap<PathBuf, Instant>>,
        folder: &Path,
    ) -> Result<Receiver<Answer<T>>, Answer<T>> {
        open.insert(folder.to_path_buf(), Instant::now());
        drop(open);
        let kept = self.kept().pop();
        let Some(thread) = kept.or_else(new_thread) else {
            // No thread to be had: asked here.
            self.open().remove(folder);
            self.ended.notify_all();
            return Err((self.ask)(folder));
        };
        let (say, said) = channel();
        let _ = thread.send(Question {
            of: Arc::clone(self),
            folder: folder.to_path_buf(),
            say,
            again: thread.clone(),
        });
        drop(thread);
        Ok(said)
    }

    /// How long the system took to answer for `folder` the last time, where that was longer than [`SLOW`].
    pub(crate) fn slow(&self, folder: &Path) -> Option<Duration> {
        self.slow_ones().get(folder).copied()
    }

    /// Forgets the times of the folders `keep` does not name.
    pub(crate) fn retain(&self, keep: impl Fn(&Path) -> bool) {
        self.slow_ones().retain(|p, _| keep(p));
    }

    fn note(&self, folder: &Path, took: Duration) {
        if took > SLOW {
            self.slow_ones().insert(folder.to_path_buf(), took);
        } else {
            self.slow_ones().remove(folder);
        }
    }

    /// Asked on this very thread, with no limit: for one that may be left behind itself.
    pub(crate) fn here(&self, folder: &Path) -> Answer<T> {
        (self.ask)(folder)
    }

    fn open(&self) -> MutexGuard<'_, HashMap<PathBuf, Instant>> {
        self.open.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn slow_ones(&self) -> MutexGuard<'_, HashMap<PathBuf, Duration>> {
        self.slow.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn kept(&self) -> MutexGuard<'_, Vec<Sender<Question<T>>>> {
        self.kept.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// A thread that asks what it is told to, until nobody can tell it any more. `None`: the system gives no thread.
fn new_thread<T: Send + 'static>() -> Option<Sender<Question<T>>> {
    let (tell, told) = channel::<Question<T>>();
    std::thread::Builder::new()
        .name("folder-asked".into())
        .spawn(move || {
            while let Ok(q) = told.recv() {
                let began = Instant::now();
                let answer = std::panic::catch_unwind(|| (q.of.ask)(&q.folder))
                    .unwrap_or_else(|_| Err(std::io::ErrorKind::Other.into()));
                q.of.note(&q.folder, began.elapsed());
                q.of.open().remove(&q.folder);
                q.of.ended.notify_all();
                let mut kept = q.of.kept();
                if kept.len() < KEPT {
                    kept.push(q.again);
                }
                drop(kept);
                let _ = q.say.send(answer);
            }
        })
        .ok()?;
    Some(tell)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_threads_are_kept_and_one_that_fails_answers_too() {
        let asked = Asked::new(|p| {
            assert!(!p.ends_with("bad"), "a fault of the question");
            Ok(1)
        });
        let limit = Duration::from_secs(5);
        assert_eq!(asked.of(Path::new("/a"), limit, true).unwrap().unwrap(), 1);
        assert!(asked.of(Path::new("/bad"), limit, true).unwrap().is_err());
        assert_eq!(asked.of(Path::new("/a"), limit, true).unwrap().unwrap(), 1);
        assert_eq!(asked.kept().len(), 1, "the same thread each time");
        assert!(asked.open().is_empty());
    }

    #[test]
    fn one_that_hangs_keeps_no_other_waiting_and_is_asked_once() {
        use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
        static HUNG: AtomicUsize = AtomicUsize::new(0);
        let asked = Asked::new(|p| {
            if p.ends_with("gone") {
                HUNG.fetch_add(1, SeqCst);
                std::thread::sleep(Duration::from_secs(60));
            }
            Ok(())
        });
        let folders: Vec<PathBuf> = ["/gone", "/a", "/b", "/c"].map(PathBuf::from).into();
        let limit = Duration::from_millis(400);
        for look in 0..5 {
            let began = Instant::now();
            let said: Vec<bool> = asked
                .each(&folders, limit)
                .iter()
                .map(Option::is_some)
                .collect();
            assert_eq!(said, [false, true, true, true], "look {look}");
            assert!(began.elapsed() < limit * 4, "{:?}", began.elapsed());
        }
        assert_eq!(HUNG.load(SeqCst), 1);
    }
}
