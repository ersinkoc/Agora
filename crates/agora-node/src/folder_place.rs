//! t-13863: whether an agent's folder is still the one it was started in. A folder can be deleted and made again under the same path as
//! another project; the path alone then shows that project's files as the agent's, and starts the agent again in it.
//!
//! The folder is known by its volume, its file number and when it was made. While these stay, it is the same folder and nothing more is
//! asked: a project that changes in place (it gains Git or a remote) stays the agent's. Other numbers say nothing by themselves (some
//! network drives give new ones); only then is Git asked which project is there, on a thread of its own, and a yes is remembered.
//! The numbers are read on another thread too, kept for the next look: the folder may lie on a drive that is gone, whose system call
//! never ends.
//!
//! A link in the folder's place (a junction on Windows) is judged by the folder it leads to (t-15664): the project moved, with a link left
//! behind, stays the agent's.
//!
//! What this cannot see: a folder made again within the first moments of a run; a file system that keeps no time of making and gives
//! the old number again; and a plain folder made again as another plain folder or repository, whose project is its path (ADR-0052);
//! and a link from such a folder to another one with neither Git nor a project file.

use crate::folder_asked::Asked;
use crate::git::GitError;
use crate::ledger::Ledger;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// How long a person's look waits for Git's answer about a folder that changed.
pub(crate) const PATIENCE: Duration = Duration::from_secs(3);
/// How soon a no, or no answer, is asked again: a clone that still runs is no repository yet.
const ASK_AGAIN: Duration = Duration::from_secs(3);
/// The same for the node's own watchers, which look every few seconds as long as the agent runs.
const WATCH_AGAIN: Duration = Duration::from_secs(30);
/// How long the numbers of a folder are waited for by who does not wait for Git: what takes longer does not answer now.
const QUICK: Duration = crate::folder_asked::SLOW;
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

/// t-16080: whose turn it is among the folders on slow drives, for a watcher that goes through all folders in rounds. Such a folder is
/// waited for twice as long as its last answer took, so it answers at the next look; its late answer is never used, for the folder may be
/// another by then. They come last in a round and get [`PATIENCE`] altogether: one that does not fit is the first of them next time.
#[derive(Default)]
pub(crate) struct SlowTurns {
    left: Duration,
    /// The turn each slow folder had last.
    had: HashMap<PathBuf, u64>,
    turns: u64,
}

impl SlowTurns {
    /// A round begins: puts its folders in order. `slow`: how long a folder's last answer took, where that was slow ([`Places::slow`]).
    pub(crate) fn round<T>(
        &mut self,
        folders: &mut [(&Path, T)],
        slow: impl Fn(&Path) -> Option<Duration>,
    ) {
        self.left = PATIENCE;
        self.had.retain(|p, _| folders.iter().any(|(f, _)| f == p));
        folders.sort_by_cached_key(|(f, _)| {
            slow(f).map(|_| self.had.get(*f).copied().unwrap_or_default())
        });
    }

    /// How long a folder is waited for now, whose last answer took `slow`. `None`: not in this round any more.
    pub(crate) fn wait(&self, slow: Option<Duration>) -> Option<Duration> {
        let Some(slow) = slow else {
            return Some(QUICK);
        };
        let wait = slow.saturating_mul(2).clamp(QUICK, PATIENCE);
        (wait <= self.left).then_some(wait)
    }

    /// A slow folder had its turn, which took this long.
    pub(crate) fn had(&mut self, folder: &Path, took: Duration) {
        self.left = self.left.saturating_sub(took);
        self.turns += 1;
        self.had.insert(folder.to_path_buf(), self.turns);
    }
}

pub(crate) type Ask = fn(&str, &Path, &str) -> Place;
pub(crate) type Read = fn(&Path) -> std::io::Result<String>;

struct Inner {
    node: String,
    ledger: Option<Arc<Ledger>>,
    ask: Ask,
    numbers: Arc<Asked<String>>,
    seen: Mutex<HashMap<(PathBuf, String), Seen>>,
    answered: Condvar,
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

    pub(crate) fn asking(node: &str, ledger: Option<Arc<Ledger>>, ask: Ask, read: Read) -> Self {
        Self(Arc::new(Inner {
            node: node.to_string(),
            ledger,
            ask,
            numbers: Asked::new(read),
            seen: Mutex::default(),
            answered: Condvar::new(),
        }))
    }

    /// Whether `folder` is still that of `project`, waiting up to [`PATIENCE`] for Git when it is another folder than before.
    pub(crate) fn look(&self, folder: &Path, project: &str) -> Place {
        self.look_within(folder, project, PATIENCE, ASK_AGAIN)
    }

    #[cfg(test)]
    fn watch(&self, folder: &Path, project: &str) -> Place {
        self.watch_for(folder, [project], QUICK)
    }

    /// A watcher gives the system up to [`SlowTurns::wait`] and never waits for Git.
    /// The folder belongs to the group as soon as it belongs to one project in it.
    pub(crate) fn watch_for<'a>(
        &self,
        folder: &Path,
        projects: impl IntoIterator<Item = &'a str>,
        wait: Duration,
    ) -> Place {
        let until = Instant::now() + wait;
        let mut place = Place::Another;
        for project in projects {
            let left = until.saturating_duration_since(Instant::now());
            match self.look_waiting(folder, project, left, Duration::ZERO, WATCH_AGAIN) {
                Place::Another => {}
                Place::NoAnswer => place = Place::NoAnswer,
                its => return its,
            }
        }
        place
    }

    /// How long the system took to answer for `folder` the last time, where that was longer than a watcher waits.
    pub(crate) fn slow(&self, folder: &Path) -> Option<Duration> {
        self.0.numbers.slow(folder)
    }

    /// One fresh read for everyone sharing the folder. None means the drive did not answer.
    /// A drive that answered but whose new project is still unknown warrants no report to the old agents.
    pub(crate) fn held_projects<'a>(
        &self,
        folder: &Path,
        projects: impl Iterator<Item = &'a str>,
        wait: Duration,
    ) -> Option<Vec<bool>> {
        let numbers = self.0.numbers.of(folder, wait, false)?;
        Some(
            projects
                .map(|project| match &numbers {
                    Ok(now) => {
                        self.identify(folder, project, now, Instant::now(), WATCH_AGAIN)
                            == Place::Its
                    }
                    // As in look_waiting, let the Git read report missing or unreadable folders.
                    Err(_) => true,
                })
                .collect(),
        )
    }

    fn look_within(
        &self,
        folder: &Path,
        project: &str,
        patience: Duration,
        again: Duration,
    ) -> Place {
        self.look_waiting(folder, project, patience.max(QUICK), patience, again)
    }

    /// `wait`: how long the system is waited for; `patience`: how long Git is, from the same moment on.
    fn look_waiting(
        &self,
        folder: &Path,
        project: &str,
        wait: Duration,
        patience: Duration,
        again: Duration,
    ) -> Place {
        let until = Instant::now() + patience;
        let now = match self.0.numbers.of(folder, wait, !patience.is_zero()) {
            Some(Ok(n)) => n,
            Some(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => return Place::Gone,
            // Nothing is known about it: what reads the folder next says what is wrong with it.
            Some(Err(_)) => return Place::Its,
            None => return Place::NoAnswer,
        };
        self.identify(folder, project, &now, until, again)
    }

    fn identify(
        &self,
        folder: &Path,
        project: &str,
        now: &str,
        until: Instant,
        again: Duration,
    ) -> Place {
        let key = (folder.to_path_buf(), project.to_string());
        let mut seen = self.0.lock();
        if !seen.contains_key(&key) {
            drop(seen);
            let kept = self
                .0
                .ledger
                .as_ref()
                .and_then(|l| l.folder_numbers(folder, project))
                .unwrap_or_else(|| now.to_owned());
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
                    ledger.set_folder_numbers(folder, project, now);
                }
                return Place::Its;
            }
            if let Some((of, at, place)) = &entry.other {
                if of == now && at.elapsed() < again {
                    return *place;
                }
            }
            if !entry.asking {
                entry.asking = true;
                if !self.0.begin(&key, now) {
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
        self.0.numbers.retain(keep);
    }
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, HashMap<(PathBuf, String), Seen>> {
        self.seen.lock().unwrap_or_else(|e| e.into_inner())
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
                let same = me.numbers.here(&key.0).is_ok_and(|n| n == before);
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

/// The folder's volume, file number and time of making (0 where the file system keeps none). Of a link (a junction on Windows) in the
/// folder's place: those of the folder it leads to, so that one is judged (t-15664); one that leads nowhere is a folder gone.
fn numbers(folder: &Path) -> std::io::Result<String> {
    match own_numbers(folder) {
        Err(e) if e.kind() == std::io::ErrorKind::NotADirectory => {
            own_numbers(&std::fs::canonicalize(folder)?)
        }
        n => n,
    }
}

/// [`numbers`] of what lies at the path itself: a link is no folder.
fn own_numbers(folder: &Path) -> std::io::Result<String> {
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
    whose_between(node, folder, project, || {})
}

/// [`whose`], with `between` run after Git was asked and before the folder's project file is read (a test swaps the folder there).
/// Git is asked once for both (t-15598): its answer goes on to the folder's inspection within this look and is not kept. A folder
/// swapped meanwhile is caught by the caller, which reads the folder's numbers again after the last look into it.
fn whose_between(node: &str, folder: &Path, project: &str, between: impl FnOnce()) -> Place {
    // The inspection asks about the folder's plain path: Git is asked about the same one.
    let Ok(plain) = agora_platform::canonicalize_plain(folder) else {
        return Place::NoAnswer;
    };
    let found = crate::git::discover_checkout(&plain);
    let own = match &found {
        Ok(c) => agora_core::same_project(&c.project.to_string(), project),
        Err(GitError::NotARepository(_) | GitError::LinksMoved(_)) => false,
        // Git could not say: that is not "no repository".
        Err(_) => return Place::NoAnswer,
    };
    between();
    let Ok((info, now)) =
        crate::directory::inspect_found(&plain.to_string_lossy(), node, false, Some(found))
    else {
        return Place::NoAnswer;
    };
    let its = own
        || agora_core::same_project(&info.project_id, project)
        || crate::control::continuing_project(node, project, &info, &now).is_some()
        || moved_plain(node, folder, project, &info);
    if its {
        Place::Its
    } else {
        Place::Another
    }
}

/// t-15664: a project known by its folder's path only, where a link now leads to a folder that has neither Git nor a project file. Nothing
/// tells it from the project moved there with a link left behind, and that person keeps their agent.
fn moved_plain(
    node: &str,
    folder: &Path,
    project: &str,
    info: &agora_protocol::v1::DirectoryInfo,
) -> bool {
    !info.portable
        && info.git_root.is_empty()
        && agora_core::ProjectId::directory(node, &folder.to_string_lossy()).to_string() == project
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

    /// Takes the link away, never what it leads to: Unix removes a link as a file, Windows a junction as an empty folder.
    fn unlink_dir(link: &Path) -> std::io::Result<()> {
        std::fs::remove_dir(link).or_else(|_| std::fs::remove_file(link))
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
        // A fresh system answer, but Git has not yet identified the replacement for p.
        // Another project just started in it can use the same read.
        assert_eq!(
            places.held_projects(&dir, ["p", "new"].into_iter(), QUICK),
            Some(vec![false, true])
        );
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
        assert!(places
            .held_projects(&dir, ["p"].into_iter(), QUICK)
            .is_none());
        assert_eq!(
            places.held_projects(&other, ["p"].into_iter(), QUICK),
            Some(vec![true])
        );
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
        for d in [dir, other] {
            std::fs::remove_dir_all(d).unwrap();
        }
    }

    /// t-16080: a drive that takes longer than [`QUICK`] for every question answers the watcher that waits for it, with what is there now
    /// and not with its late answer; once it is gone it is waited for once.
    #[test]
    fn a_slow_drive_answers_a_watcher_and_one_that_is_gone_is_waited_for_once() {
        static READ: AtomicUsize = AtomicUsize::new(0);
        static HANGS: AtomicUsize = AtomicUsize::new(0);
        let dir = scratch("slow");
        let read: Read = |folder| {
            READ.fetch_add(1, SeqCst);
            let now = numbers(folder);
            std::thread::sleep(QUICK + Duration::from_millis(300));
            while HANGS.load(SeqCst) == 1 {
                std::thread::sleep(Duration::from_millis(5));
            }
            now
        };
        let places = Places::asking("n", None, |_, _, _| Place::Another, read);
        let known = places.look_within(&dir, "p", PATIENCE * 5, ASK_AGAIN);
        assert_eq!(known, Place::Its);
        places.retain(|_| true);
        assert!(places.slow(&dir).is_some());
        places.0.numbers.retain(|_| false);
        assert_eq!(places.slow(&dir), None);
        let watch = || {
            let wait = SlowTurns {
                left: PATIENCE,
                ..SlowTurns::default()
            }
            .wait(places.slow(&dir));
            places.watch_for(&dir, ["p"], wait.unwrap())
        };
        assert_eq!(watch(), Place::NoAnswer, "not known as slow yet");
        // The answer on its way is about the folder that was there.
        made_again(&dir);
        let end = Instant::now() + Duration::from_secs(20);
        let said = loop {
            match watch() {
                Place::NoAnswer if Instant::now() < end => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                place => break place,
            }
        };
        assert_eq!(said, Place::Another);

        HANGS.store(1, SeqCst);
        let (read, began) = (READ.load(SeqCst), Instant::now());
        for _ in 0..50 {
            assert_eq!(watch(), Place::NoAnswer);
        }
        let took = began.elapsed();
        assert!(took < PATIENCE * 2, "waited for once: {took:?}");
        assert_eq!(READ.load(SeqCst), read + 1, "one thread waits");
        HANGS.store(0, SeqCst);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// t-16080: a quick folder comes before the slow ones, those wait [`PATIENCE`] in one round altogether, and each has its turn.
    #[test]
    fn slow_folders_come_last_and_share_one_wait_in_turns() {
        let slow = |p: &Path| match p.to_str() {
            Some("/a" | "/b" | "/c") => Some(Duration::from_millis(1200)),
            // Answered after it was away for long.
            Some("/d") => Some(Duration::from_secs(600)),
            _ => None,
        };
        let mut turns = SlowTurns::default();
        let mut rounds = Vec::new();
        for _ in 0..5 {
            let mut folders = ["/a", "/b", "/c", "/d", "/quick", "/z"].map(|p| (Path::new(p), ()));
            turns.round(&mut folders, slow);
            let (mut looked, mut waited) = (String::new(), Duration::ZERO);
            for (folder, ()) in folders {
                let Some(wait) = turns.wait(slow(folder)) else {
                    continue;
                };
                looked += folder.to_str().unwrap();
                if slow(folder).is_some() {
                    // The longest it may take.
                    turns.had(folder, wait);
                    waited += wait;
                } else {
                    assert_eq!(wait, QUICK);
                }
            }
            assert!(waited <= PATIENCE, "{waited:?}");
            rounds.push(looked);
        }
        let one = |p: &str| format!("/quick/z{p}");
        assert_eq!(rounds, ["/a", "/b", "/c", "/d", "/a"].map(one));
        // Those that need less share a round.
        turns.round::<()>(&mut [], slow);
        assert!(turns.had.is_empty());
        for _ in 0..2 {
            assert!(turns.wait(Some(Duration::from_millis(800))).is_some());
            turns.had(Path::new("/a"), Duration::from_millis(750));
        }
        assert!(turns.wait(Some(Duration::from_millis(800))).is_none());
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

    /// t-15598: Git is asked once a look, and its answer goes on to the reading of the folder's project file. A folder swapped between
    /// the two is still caught by its numbers, read again after the look: another project's folder is never taken as the agent's.
    #[test]
    fn a_folder_swapped_between_git_and_its_project_file_is_not_taken_as_the_agents() {
        const MINE: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
        const OTHER: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
        static SWAPS: AtomicUsize = AtomicUsize::new(0);
        fn mark(dir: &Path, id: &str) {
            let file = dir.join(crate::directory::METADATA);
            std::fs::write(file, format!(r#"{{"project_id":"{id}"}}"#)).unwrap();
        }
        let dir = scratch("swapped");
        mark(&dir, MINE);
        let places = Places::asking(
            "n",
            None,
            |node, folder, project| {
                whose_between(node, folder, project, || {
                    if SWAPS.fetch_add(1, SeqCst) == 0 {
                        made_again(folder);
                        mark(folder, MINE);
                    }
                })
            },
            numbers,
        );
        let mine = format!("id:{MINE}");
        assert_eq!(places.look(&dir, &mine), Place::Its);
        made_again(&dir);
        mark(&dir, OTHER);
        assert_ne!(
            places.look(&dir, &mine),
            Place::Its,
            "asked about the other project's folder, answered about the agent's"
        );
        assert_eq!(SWAPS.load(SeqCst), 1);
        assert_eq!(
            places.look(&dir, &mine),
            Place::Its,
            "the folder as it is now is asked about anew"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// t-15664: the agent's folder gave way to a link. Whose it is now goes by where the link leads: the very folder it was, moved, asks
    /// nothing; another folder is asked about as one made again; nothing there is a folder gone.
    #[test]
    fn a_link_in_the_folders_place_is_judged_by_where_it_leads() {
        static ASKED: AtomicUsize = AtomicUsize::new(0);
        let dir = scratch("linked");
        let (moved, other) = (dir.with_extension("moved"), dir.with_extension("other"));
        for d in [&moved, &other] {
            let _ = std::fs::remove_dir_all(d);
        }
        std::fs::create_dir_all(&other).unwrap();
        let places = Places::asking(
            "n",
            None,
            |_, _, _| {
                ASKED.fetch_add(1, SeqCst);
                Place::Another
            },
            numbers,
        );
        let look = || places.look(&dir, "p");
        assert_eq!(look(), Place::Its);
        std::fs::rename(&dir, &moved).unwrap();
        agora_platform::link_dir(&moved, &dir).unwrap();
        assert_eq!(look(), Place::Its, "moved, with a link left behind");
        assert_eq!(ASKED.load(SeqCst), 0);
        unlink_dir(&dir).unwrap();
        agora_platform::link_dir(&other, &dir).unwrap();
        assert_eq!(look(), Place::Another, "a link to another folder");
        assert_eq!(ASKED.load(SeqCst), 1);
        std::fs::remove_dir_all(&other).unwrap();
        assert_eq!(look(), Place::Gone, "a link to nothing");
        unlink_dir(&dir).unwrap();
        std::fs::rename(&moved, &dir).unwrap();
        assert_eq!(look(), Place::Its, "moved back");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Once a link's target was said to be the agent's project, a Git that fails later about the very same folder takes nothing back; one
    /// that fails about a target it never spoke of is no answer, asked again.
    #[test]
    fn a_yes_about_a_links_target_outlives_a_git_that_fails_later() {
        static SAYS: AtomicUsize = AtomicUsize::new(0);
        let dir = scratch("outlives");
        let (was, away, third) = (dir.join("was"), dir.join("away"), dir.join("third"));
        for d in [&was, &away, &third] {
            std::fs::create_dir(d).unwrap();
        }
        let places = Places::asking(
            "n",
            None,
            |_, _, _| match SAYS.load(SeqCst) {
                0 => Place::Its,
                _ => Place::NoAnswer,
            },
            numbers,
        );
        let look = || places.look_within(&was, "p", PATIENCE, Duration::from_secs(60));
        assert_eq!(look(), Place::Its);
        std::fs::remove_dir(&was).unwrap();
        agora_platform::link_dir(&away, &was).unwrap();
        assert_eq!(look(), Place::Its, "Git said so");
        SAYS.store(1, SeqCst);
        std::fs::write(away.join("a"), "x").unwrap();
        for _ in 0..3 {
            assert_eq!(look(), Place::Its, "the same folder: the yes stays");
        }
        unlink_dir(&was).unwrap();
        agora_platform::link_dir(&third, &was).unwrap();
        assert_eq!(look(), Place::NoAnswer, "never spoken of");
        unlink_dir(&was).unwrap();
        agora_platform::link_dir(&away, &was).unwrap();
        assert_eq!(look(), Place::Its, "back, and nobody is asked");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The same, asked of Git and the project file themselves.
    #[test]
    fn a_links_target_is_its_own_project_another_or_cannot_be_told() {
        const MINE: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
        const OTHER: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
        let dir = scratch("target");
        let of = |id: &str| {
            let d = dir.join(id);
            std::fs::create_dir_all(&d).unwrap();
            if id.len() > 30 {
                let file = d.join(crate::directory::METADATA);
                std::fs::write(file, format!(r#"{{"project_id":"{id}"}}"#)).unwrap();
            }
            d
        };
        // Copied to another drive: the same project file, another folder. (`was` is where the agent started, now a link.)
        let was = agora_platform::canonicalize_plain(&dir)
            .unwrap()
            .join("was");
        let said = |target: &Path, project: &str| {
            agora_platform::link_dir(target, &was).unwrap();
            let said = whose("n", &was, project);
            unlink_dir(&was).unwrap();
            said
        };
        let mine = format!("id:{MINE}");
        let by_path = agora_core::ProjectId::directory("n", &was.to_string_lossy()).to_string();
        assert_eq!(said(&of(MINE), &mine), Place::Its);
        assert_eq!(said(&of(OTHER), &mine), Place::Another);
        assert_eq!(
            said(&of("plain"), &mine),
            Place::Another,
            "it had a project file"
        );
        assert_eq!(said(&of(OTHER), &by_path), Place::Another);
        assert_eq!(
            said(&of("plain"), &by_path),
            Place::Its,
            "its path is all that is known of it"
        );
        let repo = of("repo");
        let git = |args: &[&str]| {
            let out = std::process::Command::new("git")
                .arg("-C")
                .arg(&repo)
                .args(args)
                .output();
            assert!(out.unwrap().status.success(), "{args:?}");
        };
        git(&["init", "-q"]);
        git(&[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.invalid",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "a",
        ]);
        assert_eq!(
            said(&repo, &by_path),
            Place::Another,
            "a repository of its own"
        );
        let its = crate::git::discover_checkout(&repo)
            .unwrap()
            .project
            .to_string();
        assert_eq!(said(&repo, &its), Place::Its);
        std::fs::remove_dir_all(&dir).unwrap();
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
