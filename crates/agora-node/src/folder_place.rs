//! t-13863: whether an agent's folder is still the one it was started in. A folder can be deleted and made again under the same path as
//! another project; the path alone then shows that project's files as the agent's, and starts the agent again in it.
//!
//! The folder is known by its volume, its file number and when it was made. While these stay, it is the same folder and nothing more is
//! asked: a project that changes in place (it gains Git or a remote) stays the agent's. Other numbers say nothing by themselves (some
//! network drives give new ones); only then is Git asked which project is there, on a thread of its own, and a yes is remembered.
//! The numbers are read on another thread too, kept for the next look: the folder may lie on a drive that is gone, whose system call
//! never ends.
//!
//! What this cannot see: a folder made again within the first moments of a run; a file system that keeps no time of making and gives
//! the old number again; and a plain folder made again as another plain folder or repository, whose project is its path (ADR-0052).

use crate::git::GitError;
use crate::ledger::Ledger;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// How long a person's look waits for Git's answer about a folder that changed.
pub(crate) const PATIENCE: Duration = Duration::from_secs(3);
/// How soon a no, or no answer, is asked again: a clone that still runs is no repository yet.
const ASK_AGAIN: Duration = Duration::from_secs(3);
/// The same for the node's own watchers, which look every few seconds as long as the agent runs.
const WATCH_AGAIN: Duration = Duration::from_secs(30);
/// How long the numbers of a folder are waited for by who does not wait for Git: what takes longer does not answer now.
const QUICK: Duration = Duration::from_millis(500);
/// How many threads that read numbers are kept between the looks.
const READERS: usize = 2;
/// How often the ledger is told a folder's numbers again (it writes only what changed): an agent started since then has none there yet.
const TELL_AGAIN: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    /// The agent's own folder, as far as it can be told.
    Its,
    /// There is no folder at the path.
    Gone,
    /// Another project's.
    Another,
    /// Another folder than before, and Git has not said whose; or the system says nothing about it at all.
    NoAnswer,
}

#[derive(Default)]
struct Seen {
    /// The folder's numbers when it was last known to be the agent's.
    its: String,
    /// The last answer that was no yes: about which numbers, and when.
    other: Option<(String, Instant, Place)>,
    asking: bool,
    told: Option<Instant>,
}

type Ask = fn(&str, &Path, &str) -> Place;
type Read = fn(&Path) -> std::io::Result<String>;

/// One reading of a folder's numbers. It brings the reader's own sender, by which the reader is kept for the next one.
struct Reading {
    of: Arc<Inner>,
    folder: PathBuf,
    say: Sender<std::io::Result<String>>,
    again: Sender<Reading>,
}

struct Inner {
    node: String,
    ledger: Option<Arc<Ledger>>,
    ask: Ask,
    read: Read,
    seen: Mutex<HashMap<(PathBuf, String), Seen>>,
    answered: Condvar,
    /// The folders whose numbers are being read now, each by one thread, and since when.
    reading: Mutex<HashMap<PathBuf, Instant>>,
    read_ended: Condvar,
    /// The readers that wait for work; they end with this.
    readers: Mutex<Vec<Sender<Reading>>>,
}

/// The folders of this node's agents. Cheap to clone.
#[derive(Clone)]
pub(crate) struct Places(Arc<Inner>);

impl std::fmt::Debug for Places {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Places")
    }
}

impl Places {
    /// `ledger`: keeps the numbers over a restart of the node.
    pub(crate) fn new(node: &str, ledger: Option<Arc<Ledger>>) -> Self {
        Self::asking(node, ledger, whose, numbers)
    }

    fn asking(node: &str, ledger: Option<Arc<Ledger>>, ask: Ask, read: Read) -> Self {
        Self(Arc::new(Inner {
            node: node.to_string(),
            ledger,
            ask,
            read,
            seen: Mutex::default(),
            answered: Condvar::new(),
            reading: Mutex::default(),
            read_ended: Condvar::new(),
            readers: Mutex::default(),
        }))
    }

    /// Whether `folder` is still that of `project`, waiting up to [`PATIENCE`] for Git when it is another folder than before.
    pub(crate) fn look(&self, folder: &Path, project: &str) -> Place {
        self.look_within(folder, project, PATIENCE, ASK_AGAIN)
    }

    /// [`Self::look`] for the node's own watchers: never waits for Git, and asks it again less often.
    pub(crate) fn watch(&self, folder: &Path, project: &str) -> Place {
        self.look_within(folder, project, Duration::ZERO, WATCH_AGAIN)
    }

    /// Whether the system answers for `folder` at all, asked as [`Self::watch`] asks: a watcher goes into no folder that does not.
    pub(crate) fn answers(&self, folder: &Path) -> bool {
        self.0.numbers(folder, Duration::ZERO).is_some()
    }

    fn look_within(
        &self,
        folder: &Path,
        project: &str,
        patience: Duration,
        again: Duration,
    ) -> Place {
        let until = Instant::now() + patience;
        let now = match self.0.numbers(folder, patience) {
            Some(Ok(n)) => n,
            Some(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => return Place::Gone,
            // Nothing is known about it: what reads the folder next says what is wrong with it.
            Some(Err(_)) => return Place::Its,
            None => return Place::NoAnswer,
        };
        let key = (folder.to_path_buf(), project.to_string());
        let mut seen = self.0.lock();
        if !seen.contains_key(&key) {
            drop(seen);
            let kept = self
                .0
                .ledger
                .as_ref()
                .and_then(|l| l.folder_numbers(folder, project))
                .unwrap_or_else(|| now.clone());
            seen = self.0.lock();
            seen.entry(key.clone()).or_insert_with(|| Seen {
                its: kept,
                ..Seen::default()
            });
        }
        loop {
            let entry = seen.entry(key.clone()).or_default();
            if entry.its == now {
                let tell = entry.told.is_none_or(|at| at.elapsed() >= TELL_AGAIN);
                if tell {
                    entry.told = Some(Instant::now());
                }
                drop(seen);
                if let (true, Some(ledger)) = (tell, &self.0.ledger) {
                    ledger.set_folder_numbers(folder, project, &now);
                }
                return Place::Its;
            }
            if let Some((of, at, place)) = &entry.other {
                if *of == now && at.elapsed() < again {
                    return *place;
                }
            }
            if !entry.asking {
                entry.asking = true;
                if !self.0.begin(&key, &now) {
                    entry.asking = false;
                    return Place::NoAnswer;
                }
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Place::NoAnswer;
            }
            seen = self
                .0
                .answered
                .wait_timeout(seen, left)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }

    /// Forgets the folders `keep` does not name.
    pub(crate) fn retain(&self, keep: impl Fn(&Path) -> bool) {
        self.0.lock().retain(|(p, _), s| s.asking || keep(p));
    }
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, HashMap<(PathBuf, String), Seen>> {
        self.seen.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The numbers of `folder` now, read by another thread. `None`: the system has not answered within `patience`, and at least
    /// [`QUICK`]. That thread is left behind, and the folder is not read again until it ends.
    fn numbers(
        self: &Arc<Self>,
        folder: &Path,
        patience: Duration,
    ) -> Option<std::io::Result<String>> {
        let until = Instant::now() + patience.max(QUICK);
        let mut reading = self.reading();
        while let Some(since) = reading.get(folder) {
            // Who does not wait has waited for that thread before, or another has.
            let until = if patience.is_zero() {
                *since + QUICK
            } else {
                until
            };
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return None;
            }
            reading = self
                .read_ended
                .wait_timeout(reading, left)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
        reading.insert(folder.to_path_buf(), Instant::now());
        drop(reading);
        let kept = self.readers().pop();
        let Some(reader) = kept.or_else(new_reader) else {
            // No thread to be had: read here.
            self.reading().remove(folder);
            self.read_ended.notify_all();
            return Some((self.read)(folder));
        };
        let (say, said) = channel();
        let _ = reader.send(Reading {
            of: Arc::clone(self),
            folder: folder.to_path_buf(),
            say,
            again: reader.clone(),
        });
        drop(reader);
        said.recv_timeout(until.saturating_duration_since(Instant::now()))
            .ok()
    }

    fn readers(&self) -> MutexGuard<'_, Vec<Sender<Reading>>> {
        self.readers.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn reading(&self) -> MutexGuard<'_, HashMap<PathBuf, Instant>> {
        self.reading.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Asks Git on a thread of its own: a drive that does not answer keeps that one thread, and the folder is not asked about again
    /// until it does.
    fn begin(self: &Arc<Self>, key: &(PathBuf, String), now: &str) -> bool {
        let (me, key, before) = (Arc::clone(self), key.clone(), now.to_string());
        std::thread::Builder::new()
            .name("agent-place".into())
            .spawn(move || {
                let said = std::panic::catch_unwind(|| (me.ask)(&me.node, &key.0, &key.1))
                    .unwrap_or(Place::NoAnswer);
                // An answer counts for the folder it was asked about: one changed meanwhile is asked about anew.
                let same = (me.read)(&key.0).is_ok_and(|n| n == before);
                let mut seen = me.lock();
                let entry = seen.entry(key).or_default();
                entry.asking = false;
                if said == Place::Its && same {
                    entry.its = before;
                    entry.other = None;
                    entry.told = None;
                } else {
                    let place = if same { said } else { Place::NoAnswer };
                    entry.other = Some((before, Instant::now(), place));
                }
                drop(seen);
                me.answered.notify_all();
            })
            .is_ok()
    }
}

/// A thread that reads the numbers it is asked for, until nobody can ask it any more. `None`: the system gives no thread.
fn new_reader() -> Option<Sender<Reading>> {
    let (ask, asked) = channel::<Reading>();
    std::thread::Builder::new()
        .name("agent-place-now".into())
        .spawn(move || {
            while let Ok(r) = asked.recv() {
                let now = std::panic::catch_unwind(|| (r.of.read)(&r.folder))
                    .unwrap_or_else(|_| Err(std::io::ErrorKind::Other.into()));
                r.of.reading().remove(&r.folder);
                r.of.read_ended.notify_all();
                let mut readers = r.of.readers();
                if readers.len() < READERS {
                    readers.push(r.again);
                }
                drop(readers);
                let _ = r.say.send(now);
            }
        })
        .ok()?;
    Some(ask)
}

/// The folder's volume, file number and time of making (0 where the file system keeps none).
fn numbers(folder: &Path) -> std::io::Result<String> {
    let id = agora_platform::directory_identity(folder)?.record_key();
    let made = std::fs::symlink_metadata(folder)?
        .created()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    Ok(format!("{id}-{made:x}"))
}

/// Whose `folder` is now, asked of Git and the folder's project file by the rules a resume goes by (ADR-0052, ADR-0209).
fn whose(node: &str, folder: &Path, project: &str) -> Place {
    let own = match crate::git::discover_checkout(folder) {
        Ok(c) => agora_core::same_project(&c.project.to_string(), project),
        Err(GitError::NotARepository(_) | GitError::LinksMoved(_)) => false,
        // Git could not say: that is not "no repository".
        Err(_) => return Place::NoAnswer,
    };
    let Ok((info, now)) = crate::directory::inspect(&folder.to_string_lossy(), node, false) else {
        return Place::NoAnswer;
    };
    let its = own
        || agora_core::same_project(&info.project_id, project)
        || crate::control::continuing_project(node, project, &info, &now).is_some();
    if its {
        Place::Its
    } else {
        Place::Another
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("agora-place-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn made_again(dir: &Path) {
        // Beside it first, so the old file number is taken and cannot be given again.
        let new = dir.with_extension("new");
        std::fs::create_dir_all(&new).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        std::fs::rename(&new, dir).unwrap();
    }

    #[test]
    fn only_another_folder_is_asked_about_and_only_a_yes_is_kept() {
        static ASKED: AtomicUsize = AtomicUsize::new(0);
        static ITS: AtomicUsize = AtomicUsize::new(0);
        let dir = scratch("yes");
        let places = Places::asking(
            "n",
            None,
            |_, _, _| {
                ASKED.fetch_add(1, SeqCst);
                if ITS.load(SeqCst) == 1 {
                    Place::Its
                } else {
                    Place::Another
                }
            },
            numbers,
        );
        let look = |again| places.look_within(&dir, "p", PATIENCE, again);
        assert_eq!(look(ASK_AGAIN), Place::Its);
        std::fs::write(dir.join("a"), "x").unwrap();
        assert_eq!(look(ASK_AGAIN), Place::Its);
        assert_eq!(ASKED.load(SeqCst), 0, "the same folder asks nothing");
        made_again(&dir);
        assert_eq!(look(ASK_AGAIN), Place::Another);
        assert_eq!(look(ASK_AGAIN), Place::Another);
        assert_eq!(ASKED.load(SeqCst), 1, "a no stands for a moment");
        ITS.store(1, SeqCst);
        assert_eq!(look(Duration::ZERO), Place::Its, "then it is asked again");
        ITS.store(0, SeqCst);
        assert_eq!(look(Duration::ZERO), Place::Its, "a yes is kept");
        assert_eq!(ASKED.load(SeqCst), 2);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(look(ASK_AGAIN), Place::Gone);
    }

    #[test]
    fn a_git_that_gives_no_answer_is_waited_for_a_moment_by_one_thread() {
        static ASKED: AtomicUsize = AtomicUsize::new(0);
        static HANGS: AtomicUsize = AtomicUsize::new(1);
        let dir = scratch("hangs");
        let places = Places::asking(
            "n",
            None,
            |_, _, _| {
                ASKED.fetch_add(1, SeqCst);
                while HANGS.load(SeqCst) == 1 {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Place::Its
            },
            numbers,
        );
        assert_eq!(places.look(&dir, "p"), Place::Its);
        made_again(&dir);
        let began = Instant::now();
        assert_eq!(places.watch(&dir, "p"), Place::NoAnswer);
        assert!(began.elapsed() < Duration::from_secs(2), "it never waits");
        let short = Duration::from_millis(200);
        for _ in 0..3 {
            assert_eq!(
                places.look_within(&dir, "p", short, Duration::ZERO),
                Place::NoAnswer
            );
        }
        assert_eq!(ASKED.load(SeqCst), 1);
        HANGS.store(0, SeqCst);
        assert_eq!(
            places.look_within(&dir, "p", Duration::from_secs(20), Duration::ZERO),
            Place::Its
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A folder on a drive that is gone, where even the system call never ends: who looks goes on, one thread waits, the other folders
    /// are looked at as before, and the folder is the agent's again once the drive answers.
    #[test]
    fn a_folder_the_system_says_nothing_about_holds_nobody_up() {
        static READ: AtomicUsize = AtomicUsize::new(0);
        static HANGS: AtomicUsize = AtomicUsize::new(0);
        let (dir, other) = (scratch("gone"), scratch("there"));
        let read: Read = |folder| {
            if folder.to_string_lossy().contains("agora-place-gone-") {
                READ.fetch_add(1, SeqCst);
                while HANGS.load(SeqCst) == 1 {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
            numbers(folder)
        };
        let places = Places::asking("n", None, |_, _, _| Place::Another, read);
        assert_eq!(places.watch(&dir, "p"), Place::Its);
        HANGS.store(1, SeqCst);
        let began = Instant::now();
        for _ in 0..50 {
            assert_eq!(places.watch(&dir, "p"), Place::NoAnswer);
            assert_eq!(places.watch(&other, "p"), Place::Its);
        }
        assert!(!places.answers(&dir) && places.answers(&other));
        let took = began.elapsed();
        assert!(took < Duration::from_secs(5), "waited for once: {took:?}");
        assert_eq!(READ.load(SeqCst), 2, "one thread waits");
        let began = Instant::now();
        assert_eq!(places.look(&dir, "p"), Place::NoAnswer);
        assert!(
            began.elapsed() >= PATIENCE,
            "a person's look waits a moment"
        );
        HANGS.store(0, SeqCst);
        assert_eq!(places.look(&dir, "p"), Place::Its);
        // And the threads are kept, not made anew at each look.
        assert!(!places.0.readers().is_empty() && places.0.readers().len() <= READERS);
        for d in [dir, other] {
            std::fs::remove_dir_all(d).unwrap();
        }
    }

    /// The node was restarted, and the folder made again meanwhile: the ledger knows the one it was.
    #[test]
    fn the_folder_is_known_over_a_restart_of_the_node() {
        let (dir, data) = (scratch("over"), scratch("over-data"));
        let open = || {
            let ledger = Arc::new(Ledger::open(&data, 1).unwrap());
            Places::asking("n", Some(ledger), |_, _, _| Place::Another, numbers)
        };
        let places = open();
        let started =
            agora_protocol::v1::event::Body::AgentStarted(agora_protocol::v1::AgentStarted {
                agent_id: "agent-1".into(),
                project_id: "p".into(),
                node_id: "n".into(),
                worktree_id: dir.to_string_lossy().into_owned(),
                kind: "fake".into(),
                level: 2,
                ..Default::default()
            });
        if let Some(l) = &places.0.ledger {
            l.observe(&started, 1);
        }
        assert_eq!(places.look(&dir, "p"), Place::Its);
        drop(places);
        assert_eq!(open().look(&dir, "p"), Place::Its);
        made_again(&dir);
        assert_eq!(open().look(&dir, "p"), Place::Another);
        for d in [dir, data] {
            std::fs::remove_dir_all(d).unwrap();
        }
    }

    /// What one look costs while nothing changed (run by hand: `--ignored --nocapture`).
    #[test]
    #[ignore = "a measurement"]
    fn cost_of_a_look() {
        let dir = scratch("cost");
        let places = Places::new("n", None);
        assert_eq!(places.watch(&dir, "p"), Place::Its);
        let began = Instant::now();
        for _ in 0..10_000 {
            assert_eq!(places.watch(&dir, "p"), Place::Its);
        }
        println!("{:?} a look", began.elapsed() / 10_000);
        // One round of a watcher over 50 agents' folders, after a rest.
        let folders: Vec<PathBuf> = (0..50).map(|n| dir.join(n.to_string())).collect();
        for f in &folders {
            std::fs::create_dir(f).unwrap();
            places.watch(f, "p");
        }
        for _ in 0..3 {
            std::thread::sleep(Duration::from_secs(2));
            let began = Instant::now();
            for f in &folders {
                assert_eq!(places.watch(f, "p"), Place::Its);
            }
            println!("{:?} a round of 50", began.elapsed());
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
