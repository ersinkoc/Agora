//! t-15975: a watcher's whole look into a folder, made on another thread for a limited time. The drive the folder lies on may go away in
//! the middle of it, and nothing can end a system call that waits for that drive. The thread is then left behind, and the watcher goes on
//! to the next folder. The look itself stays on one thread from its first check of the folder to its last.
//!
//! [`crate::folder_asked`] is the same for one short question that many ask; here one watcher owns the looks, and says what was silent.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

/// How often a watcher that waits for a look sees whether the node stops.
const STOP_LOOK: Duration = Duration::from_millis(100);
/// How long a look still going on is waited for once the node stops.
const STOP_WAIT: Duration = Duration::from_secs(1);

enum Said<T> {
    /// The thread runs: the look's time counts from here, so a machine that is slow to run it takes nothing from it.
    Begun,
    Answer(T),
}

struct Question<Q, T> {
    folder: PathBuf,
    about: Q,
    say: Sender<Said<T>>,
}

/// The looks of one watcher.
pub(crate) struct Looks<Q, T> {
    /// Whose looks they are, for the node's log.
    watcher: &'static str,
    ask: fn(&Path, &Q) -> T,
    /// The thread the last look ended on, kept for the next one.
    idle: Option<Sender<Question<Q, T>>>,
    /// The looks left behind, at most one for each folder. What one still says is never used.
    left: HashMap<PathBuf, Receiver<Said<T>>>,
    /// The folders whose last look did not end in time.
    silent: HashSet<PathBuf>,
}

impl<Q: Send + 'static, T: Send + 'static> Looks<Q, T> {
    pub(crate) fn new(watcher: &'static str, ask: fn(&Path, &Q) -> T) -> Self {
        Self {
            watcher,
            ask,
            idle: None,
            left: HashMap::new(),
            silent: HashSet::new(),
        }
    }

    /// What a look into `folder` finds now. `None`: it did not end within `limit` of its beginning, or an earlier one still hangs there,
    /// and then none is begun; or the node stops.
    pub(crate) fn look(
        &mut self,
        folder: &Path,
        about: Q,
        limit: Duration,
        stop: &AtomicBool,
    ) -> Option<T> {
        if self.left.get(folder).is_some_and(hangs) {
            return None;
        }
        self.left.remove(folder);
        let ask = self.ask;
        let Some(thread) = self.idle.take().or_else(|| new_thread(ask)) else {
            // No thread to be had: looked at here.
            return Some(ask(folder, &about));
        };
        let (say, said) = channel();
        let _ = thread.send(Question {
            folder: folder.to_path_buf(),
            about,
            say,
        });
        let mut until: Option<Instant> = None;
        loop {
            let left = until.map_or(STOP_LOOK, |u| u.saturating_duration_since(Instant::now()));
            match said.recv_timeout(left.min(STOP_LOOK)) {
                Ok(Said::Begun) => until = Some(Instant::now() + limit),
                Ok(Said::Answer(answer)) => {
                    self.idle = Some(thread);
                    if self.silent.remove(folder) {
                        // Operational log, not UI text.
                        crate::log_line!("{}: {} answers again", self.watcher, folder.display());
                    }
                    return Some(answer);
                }
                // The look failed inside and took its thread with it: nothing is known, and nothing hangs.
                Err(RecvTimeoutError::Disconnected) => return None,
                Err(RecvTimeoutError::Timeout) => {}
            }
            if stop.load(Ordering::Acquire) {
                let last = Instant::now() + STOP_WAIT;
                while let Ok(s) = said.recv_timeout(last.saturating_duration_since(Instant::now()))
                {
                    if let Said::Answer(answer) = s {
                        return Some(answer);
                    }
                }
                return None;
            }
            if until.is_some_and(|u| Instant::now() >= u) {
                self.left.insert(folder.to_path_buf(), said);
                if self.silent.insert(folder.to_path_buf()) {
                    // Operational log, not UI text.
                    crate::log_line!(
                        "{}: {} does not answer, left alone until it does",
                        self.watcher,
                        folder.display()
                    );
                }
                return None;
            }
        }
    }

    /// Forgets the folders `keep` does not name, but never one where a look still hangs: it would get a second thread.
    pub(crate) fn retain(&mut self, keep: impl Fn(&Path) -> bool) {
        self.left.retain(|p, said| keep(p) || hangs(said));
        self.silent.retain(|p| keep(p));
    }
}

/// Whether the look that speaks through `said` still goes on.
fn hangs<T>(said: &Receiver<Said<T>>) -> bool {
    loop {
        match said.try_recv() {
            Ok(Said::Begun) => {}
            Ok(Said::Answer(_)) | Err(std::sync::mpsc::TryRecvError::Disconnected) => return false,
            Err(std::sync::mpsc::TryRecvError::Empty) => return true,
        }
    }
}

/// A thread that makes the looks it is told to, until its watcher keeps it no more. `None`: the system gives no thread.
fn new_thread<Q: Send + 'static, T: Send + 'static>(
    ask: fn(&Path, &Q) -> T,
) -> Option<Sender<Question<Q, T>>> {
    let (tell, told) = channel::<Question<Q, T>>();
    std::thread::Builder::new()
        .name("folder-look".into())
        .spawn(move || {
            while let Ok(q) = told.recv() {
                let _ = q.say.send(Said::Begun);
                let _ = q.say.send(Said::Answer(ask(&q.folder, &q.about)));
            }
        })
        .ok()?;
    Some(tell)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::sync::Arc;

    const LIMIT: Duration = Duration::from_millis(400);

    /// What a stand-in for a look does in the folder `gone`: it counts itself, then hangs until `free`.
    #[derive(Clone, Default)]
    struct Drive {
        looks: Arc<AtomicUsize>,
        ended: Arc<AtomicUsize>,
        free: Arc<AtomicBool>,
    }

    fn stand_in(folder: &Path, drive: &Drive) -> usize {
        let look = drive.looks.fetch_add(1, Ordering::SeqCst) + 1;
        while folder.ends_with("gone") && !drive.free.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(5));
        }
        drive.ended.fetch_add(1, Ordering::SeqCst);
        look
    }

    /// A folder whose look hangs costs one wait and one thread, however often it is asked for; the others are looked at. Its late answer is
    /// never given out: once it answers, the folder is looked at anew.
    #[test]
    fn a_look_that_hangs_is_left_behind_and_its_late_answer_is_not_used() {
        let (gone, other) = (Path::new("/gone"), Path::new("/other"));
        let (hung, fine) = (Drive::default(), Drive::default());
        let run = AtomicBool::new(false);
        let mut looks = Looks::new("test", stand_in);
        let began = Instant::now();
        assert_eq!(looks.look(gone, hung.clone(), LIMIT, &run), None);
        assert!(began.elapsed() >= LIMIT);
        for n in 1..=20 {
            let began = Instant::now();
            assert_eq!(looks.look(gone, hung.clone(), LIMIT, &run), None);
            assert!(began.elapsed() < LIMIT, "waited for it again");
            assert_eq!(looks.look(other, fine.clone(), LIMIT * 20, &run), Some(n));
            looks.retain(|p| p != gone);
        }
        assert_eq!(hung.looks.load(Ordering::SeqCst), 1);
        hung.free.store(true, Ordering::SeqCst);
        let end = Instant::now() + Duration::from_secs(10);
        while hung.ended.load(Ordering::SeqCst) == 0 {
            assert!(Instant::now() < end, "it never ended");
            std::thread::sleep(Duration::from_millis(5));
        }
        // Its answer is on its way: a moment for it to be there, unread.
        std::thread::sleep(Duration::from_millis(200));
        // The first look's answer was 1.
        assert_eq!(
            looks.look(gone, hung.clone(), LIMIT * 20, &run),
            Some(2),
            "an old answer was given out"
        );
        assert!(looks.left.is_empty() && looks.silent.is_empty());
    }

    /// A node that stops waits a moment for a look that hangs, and not at all for one left behind before.
    #[test]
    fn a_stop_does_not_wait_for_a_look_that_hangs() {
        let hung = Drive::default();
        let stop = Arc::new(AtomicBool::new(false));
        let mut looks = Looks::new("test", stand_in);
        let long = Duration::from_secs(60);
        let its = Arc::clone(&stop);
        let stopper = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            its.store(true, Ordering::Release);
        });
        let began = Instant::now();
        assert_eq!(
            looks.look(Path::new("/gone"), hung.clone(), long, &stop),
            None
        );
        assert!(
            began.elapsed() < Duration::from_secs(20),
            "{:?}",
            began.elapsed()
        );
        stopper.join().unwrap();

        stop.store(false, Ordering::Release);
        assert_eq!(
            looks.look(Path::new("/two/gone"), hung.clone(), LIMIT, &stop),
            None
        );
        let began = Instant::now();
        drop(looks);
        assert!(began.elapsed() < LIMIT);
        hung.free.store(true, Ordering::SeqCst);
    }

    #[test]
    fn a_look_that_fails_inside_hangs_nothing() {
        let run = AtomicBool::new(false);
        let mut looks = Looks::new("test", |p: &Path, n: &usize| {
            assert!(!p.ends_with("bad"), "a fault of the look");
            *n
        });
        let limit = Duration::from_secs(20);
        assert_eq!(looks.look(Path::new("/bad"), 1, limit, &run), None);
        assert_eq!(looks.look(Path::new("/a"), 2, limit, &run), Some(2));
        assert!(looks.left.is_empty() && looks.silent.is_empty());
    }
}
