//! ADR-0197 section 2 "Restarts" (t-12903): a node that is killed cannot end its running jobs, and the watcher `end_with_parent` forks
//! only sends the job's process group one `SIGTERM`. So the next node, before it says those jobs ended, ends what is left of them here,
//! where no scope or job object did; also when it runs no jobs itself ([`super::Runner::stay_off`]).
//!
//! Hours may lie between the two nodes and process ids are given out again, so the question is whose a process is. A job leads a session
//! of its own, numbered as its first process, and a process gets into a session only by being born in it or by making it. The node keeps
//! the job's first process (pid, start time, boot) and, every [`SEEN_EVERY`], the moment the job's thread last saw it alive, in the
//! unit process start times are in. Then:
//!
//! - when the pid belongs to a process with another start time now, the job's session is long empty: nothing is touched;
//! - a process of that session that is the job's first one, or was born after it and before that last moment, is the job's: a stranger's
//!   session with the same number can only be made once the job's is empty, after that moment, and all in it are born later still;
//! - one such process proves the session, as two sessions never have one number at a time: all in it are the job's;
//! - with none, nothing is touched and the log says how many were left alone.
//!
//! A child that made a session of its own is below the job only while its parent lives. So where no scope or job object holds the job
//! (macOS, Linux without a scope) the job's thread also keeps each process it finds in the job's tree that leads such a session
//! ([`Apart`], t-15627), with the last moment that one was seen alive, and the next node asks the same of its session as of the job's.
//! Agora's own (`agora` or an update started by a job, a holder and the agents in it) is never kept and never ended by this.
//!
//! Not reached: a child in a session of its own whose parent was gone before a look found it (a double fork at once). On macOS a start
//! time is wall-clock time, so a clock set back in between could make a stranger look older than it is: when the clock is behind the
//! moment kept, nothing is touched.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::Path;
use std::time::Duration;

use agora_platform::{ProcessIdentity, ProcessInfo};
use serde::{Deserialize, Serialize};

use crate::spawn_record::Ending;

/// How often the moment a job was last seen running is written, while any runs.
pub const SEEN_EVERY: Duration = Duration::from_secs(2);
/// Its file below `<data>/jobs`. Written with no sync: it has to survive the node, not the machine, and a lost write only makes the next
/// node touch less.
const SEEN: &str = "seen";
/// How often a session is looked at again for what its members started while they were ended.
const ROUNDS: usize = 5;
/// The most processes in sessions of their own kept of one job.
const MAX_APART: usize = 32;

/// A job's first process, as the kept file has it: it leads the job's session and gives it its number.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct First {
    pub pid: u32,
    /// In the system's own unit ([`ProcessIdentity::started`]).
    pub started: u64,
    pub boot: String,
}

impl First {
    pub fn of(id: &ProcessIdentity) -> Self {
        Self {
            pid: id.pid,
            started: id.started,
            boot: id.boot.clone(),
        }
    }

    fn is(&self, p: &ProcessIdentity) -> bool {
        (p.pid, p.started, p.boot.as_str()) == (self.pid, self.started, self.boot.as_str())
    }
}

/// A process and the last moment it was seen alive.
pub type LastSeen = (First, u64);

/// What is kept of a running job each time it was seen alive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seen {
    pub first: First,
    pub moment: u64,
    /// Its processes that lead a session of their own, each with the last moment it was seen alive.
    pub apart: Vec<LastSeen>,
}

/// The processes at or below a job's first one, by one reading of the process table.
pub struct Tree {
    /// The clock just before the reading: a pid in it whose process started before this is still that process.
    before: Option<u64>,
    pub processes: Vec<ProcessInfo>,
}

impl Tree {
    pub fn read(root: u32) -> Option<Self> {
        let before = agora_platform::process_clock();
        let processes = agora_platform::process_tree(root).ok()?;
        Some(Self { before, processes })
    }
}

/// Whether a program of this name is Agora's own: the released name, its second one, or the one this process was started by.
fn is_agora(name: &str) -> bool {
    static OWN: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    let own = OWN.get_or_init(|| {
        let exe = std::env::current_exe().ok()?;
        Some(exe.file_stem()?.to_str()?.to_owned())
    });
    name == "agora" || name == agora_platform::SECOND_NAME || own.as_deref() == Some(name)
}

/// `tree` (parents before children) without the Agora processes that lead a session of their own (a supervisor, a holder: started to
/// outlive who started them) and without all below them.
pub(super) fn without_agora(tree: Vec<ProcessInfo>) -> Vec<ProcessInfo> {
    without(tree, |p| {
        is_agora(&p.name) && agora_platform::leads_session(p.pid)
    })
}

fn without(mut tree: Vec<ProcessInfo>, out: impl Fn(&ProcessInfo) -> bool) -> Vec<ProcessInfo> {
    let mut gone = HashSet::new();
    tree.retain(|p| {
        let stays = !gone.contains(&p.ppid) && !out(p);
        if !stays {
            gone.insert(p.pid);
        }
        stays
    });
    tree
}

/// The processes of one running job that lead a session of their own, found while they were below it; at most [`MAX_APART`].
pub struct Apart {
    job: u32,
    /// The job's name for the log ([`super::run::Place::scope_name`]).
    name: String,
    kept: Vec<LastSeen>,
    /// Whether the log was told that no more fit.
    said: bool,
}

impl Apart {
    pub fn new(job: u32, name: String) -> Self {
        Self {
            job,
            name,
            kept: Vec::new(),
            said: false,
        }
    }

    pub fn kept(&self) -> &[LastSeen] {
        &self.kept
    }

    /// Notes when those kept were alive, and adds those of `tree`.
    pub fn look(&mut self, tree: Option<Tree>) {
        // The clock before the look: what runs when looked at ran then.
        let Some(now) = agora_platform::process_clock() else {
            return;
        };
        for (first, at) in &mut self.kept {
            if agora_platform::process_identity(first.pid).is_ok_and(|p| first.is(&p)) {
                *at = now;
            }
        }
        let Some(tree) = tree else { return };
        let Some(before) = tree.before else { return };
        let mut looked = false;
        for p in without_agora(tree.processes) {
            if p.pid == self.job || !agora_platform::leads_session(p.pid) {
                continue;
            }
            let Ok(id) = agora_platform::process_identity(p.pid) else {
                continue;
            };
            // Started since the reading: the pid may be a stranger's by now. The next look finds it if it is the job's.
            if id.started >= before || self.kept.iter().any(|(f, _)| f.is(&id)) {
                continue;
            }
            // One with this pid and another start is gone, and its session with it.
            self.kept.retain(|(f, _)| f.pid != id.pid);
            if self.kept.len() >= MAX_APART && !looked {
                looked = true;
                self.drop_empty();
            }
            if self.kept.len() < MAX_APART {
                self.kept.push((First::of(&id), now));
            } else if !self.said {
                self.said = true;
                crate::log_line!(
                    "jobs: {} has more than {MAX_APART} processes in sessions of their own; the others may run on if this node is killed",
                    self.name
                );
            }
        }
    }

    /// Forgets those whose session is empty: nothing is left to end.
    fn drop_empty(&mut self) {
        if let Ok(now) = agora_platform::sessions() {
            self.kept.retain(|(f, _)| now.contains(&f.pid));
        }
    }
}

/// Writes, for each running job, the last moment its first process was seen alive: one line `pid start moment` each; and for each of its
/// processes in a session of its own the same with the job's `pid start` behind it, which a node from before these reads as a job it
/// does not know.
pub fn write_seen<'a>(
    data: &Path,
    seen: impl IntoIterator<Item = &'a Seen>,
) -> std::io::Result<()> {
    let mut text = String::new();
    for s in seen {
        let job = &s.first;
        text += &format!("{} {} {}\n", job.pid, job.started, s.moment);
        for (f, at) in &s.apart {
            text += &format!("{} {} {at} {} {}\n", f.pid, f.started, job.pid, job.started);
        }
    }
    let dir = agora_platform::ConfinedDir::open_root(data)?.subdir(OsStr::new("jobs"), true)?;
    let tmp = format!("{SEEN}.{}.tmp", std::process::id());
    let _ = dir.remove_file(OsStr::new(&tmp));
    let mut f = dir.create_new(OsStr::new(&tmp), 0o600)?;
    std::io::Write::write_all(&mut f, text.as_bytes())?;
    dir.rename_over(&f, OsStr::new(&tmp), OsStr::new(SEEN))
}

/// One line of the file.
#[derive(Debug, PartialEq, Eq)]
struct Line {
    pid: u32,
    started: u64,
    at: u64,
    /// The pid and start time of the job it belongs to; `None`: it is the job's first process.
    of: Option<(u32, u64)>,
}

/// The moments last written; a line that does not read is passed over.
fn read_seen(data: &Path) -> Vec<Line> {
    let read = || {
        let dir = agora_platform::ConfinedDir::open_root(data)
            .ok()?
            .subdir(OsStr::new("jobs"), false)
            .ok()?;
        let mut f = dir.open_read(OsStr::new(SEEN)).ok()?;
        let mut text = String::new();
        std::io::Read::read_to_string(&mut std::io::Read::take(&mut f, 1 << 16), &mut text).ok()?;
        Some(text)
    };
    let mut seen = Vec::new();
    for line in read().unwrap_or_default().lines() {
        let words: Result<Vec<u64>, _> = line.split(' ').map(str::parse).collect();
        let (pid, started, at, of) = match words.as_deref() {
            Ok(&[pid, started, at]) => (pid, started, at, None),
            Ok(&[pid, started, at, job, since]) => (pid, started, at, Some((job, since))),
            _ => continue,
        };
        let Ok(pid) = u32::try_from(pid) else {
            continue;
        };
        let of = match of.map(|(job, since)| (u32::try_from(job), since)) {
            None => None,
            Some((Ok(job), since)) => Some((job, since)),
            Some((Err(_), _)) => continue,
        };
        seen.push(Line {
            pid,
            started,
            at,
            of,
        });
    }
    seen
}

/// Whether all that is left are processes that were just refused an end (one that runs as another user, as `sudo` starts them): another
/// round would be refused too.
fn only_refused(left: &[ProcessIdentity], refused: &[ProcessIdentity]) -> bool {
    left.iter().all(|m| refused.contains(m))
}

/// Whether `members`, the processes now in the session numbered `job.pid`, are the job's, as said above. `holder`: the process that has
/// that pid now; `seen`: the moment kept for this job; `now`: the clock.
fn are_the_jobs(
    job: &First,
    holder: Option<&ProcessIdentity>,
    members: &[ProcessIdentity],
    seen: Option<u64>,
    now: Option<u64>,
) -> bool {
    if holder.is_some_and(|h| !job.is(h)) || now.is_none_or(|n| seen.is_some_and(|s| n < s)) {
        return false;
    }
    members.iter().any(|m| {
        job.is(m)
            || (m.pid != job.pid
                && m.boot == job.boot
                && m.started >= job.started
                && seen.is_some_and(|s| m.started < s))
    })
}

/// Ends what is left of the jobs `firsts` that ran when the node on `data` ended. How many times one was told to end: one
/// that takes longer than a round to go is told, and counted, again.
pub fn end_left<'a>(data: &Path, firsts: impl IntoIterator<Item = &'a First>) -> usize {
    let seen = read_seen(data);
    let mut asked = 0;
    for f in firsts {
        let own = seen
            .iter()
            .filter(|l| l.of.is_none() && (l.pid, l.started) == (f.pid, f.started))
            .map(|l| l.at)
            .max();
        asked += end_one(f, own, false);
        for l in seen.iter().filter(|l| l.of == Some((f.pid, f.started))) {
            let leader = First {
                pid: l.pid,
                started: l.started,
                boot: f.boot.clone(),
            };
            asked += end_one(&leader, Some(l.at), true);
        }
    }
    asked
}

/// Ends what is left of the sessions `kept` of a job that this node has just ended, by the same rule. How many were told to end.
pub(super) fn end_kept(kept: &[LastSeen]) -> usize {
    kept.iter().map(|(f, at)| end_one(f, Some(*at), true)).sum()
}

/// Whether `p` is this process, or above or below it: a node a job started looks at that job here.
fn is_kin(p: &ProcessIdentity) -> bool {
    let me = std::process::id();
    let depth = agora_platform::ANCESTRY_DEPTH;
    agora_platform::descends_from(me, p.pid, depth)
        || agora_platform::descends_from(p.pid, me, depth)
}

/// `apart`: `job` is not a job's first process but one of its processes that made a session of its own.
fn end_one(job: &First, seen: Option<u64>, apart: bool) -> usize {
    // Never this process's own session, nor a number that names none.
    if job.pid <= 1 {
        return 0;
    }
    let Ok(mut members) = agora_platform::session_members(job.pid) else {
        return 0;
    };
    if members.is_empty() {
        return 0;
    }
    // The process that has the job's pid now, read again before each round.
    let holder = || agora_platform::process_identity(job.pid).ok();
    let now = agora_platform::process_clock();
    if !are_the_jobs(job, holder().as_ref(), &members, seen, now) {
        // Operational log, not UI text.
        crate::log_line!(
            "jobs: {} processes may be left of an ended job; not known to be its own, left alone",
            members.len()
        );
        return 0;
    }
    if apart && members.iter().any(|m| is_agora(&m.name)) {
        crate::log_line!(
            "jobs: {} processes an ended job started are Agora's own, left alone",
            members.len()
        );
        return 0;
    }
    members.retain(|m| !is_kin(m));
    if members.is_empty() {
        return 0;
    }
    let mut asked = 0;
    // Looked at again at once, never later: the number stays the job's as long as a member lives.
    for _ in 0..ROUNDS {
        let pids: Vec<u32> = members.iter().map(|m| m.pid).collect();
        let still = |pid: u32| {
            members
                .iter()
                .any(|m| m.pid == pid && crate::spawn_record::still_runs(m))
        };
        let mut in_session = 0;
        let mut refused = Vec::new();
        asked += super::run::end_with_apart(&pids, job.pid, true, still, || {
            for m in &members {
                match super::run::end_now(m) {
                    Ending::Ended => in_session += 1,
                    Ending::Gone => {}
                    Ending::Runs(now) => refused.push(now),
                }
            }
        });
        asked += in_session;
        std::thread::sleep(Duration::from_millis(20));
        members = agora_platform::session_members(job.pid).unwrap_or_default();
        members.retain(|m| !is_kin(m));
        // Emptied, the number is free: whoever makes a session of it then holds the pid.
        if members.is_empty() || holder().is_some_and(|h| !job.is(&h)) {
            members.clear();
            break;
        }
        if only_refused(&members, &refused) {
            break;
        }
    }
    crate::log_line!(
        "jobs: {asked} processes left of an ended job were told to end; {} still there",
        members.len()
    );
    asked
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn p(pid: u32, started: u64) -> ProcessIdentity {
        ProcessIdentity {
            pid,
            group: pid,
            started,
            boot: "b".into(),
            name: "x".into(),
        }
    }

    fn job() -> First {
        First {
            pid: 70,
            started: 100,
            boot: "b".into(),
        }
    }

    #[test]
    fn a_round_is_the_last_when_only_refused_processes_are_left() {
        let (root, other) = (p(71, 150), p(72, 160));
        let refused = std::slice::from_ref(&root);
        assert!(only_refused(refused, refused));
        assert!(!only_refused(&[root.clone(), other.clone()], refused));
        assert!(!only_refused(std::slice::from_ref(&other), &[]));
        // The same number, another process.
        assert!(!only_refused(&[p(71, 900)], refused));
    }

    /// The rules above, one by one: the job started at 100 and its node last saw it running at 200.
    #[test]
    fn a_session_is_the_jobs_only_when_one_of_its_members_proves_it() {
        let seen = Some(200);
        let are_the_jobs = |j: &First, h: Option<&ProcessIdentity>, m: &[ProcessIdentity], s| {
            super::are_the_jobs(j, h, m, s, Some(1000))
        };
        let one = std::slice::from_ref::<ProcessIdentity>;
        let first = p(70, 100);
        // Its first process still runs: proven, whatever the kept moment says.
        assert!(are_the_jobs(&job(), Some(&first), one(&first), None));
        // The first process is gone: a member born while the job was seen proves all, the later one too.
        assert!(are_the_jobs(&job(), None, &[p(71, 150)], seen));
        assert!(are_the_jobs(&job(), None, &[p(99, 900), p(71, 150)], seen));
        // None born before the last moment, or no such moment: it may be a stranger's session with the same number.
        assert!(!are_the_jobs(&job(), None, &[p(99, 900)], seen));
        assert!(!are_the_jobs(&job(), None, &[p(71, 200)], seen));
        assert!(!are_the_jobs(&job(), None, &[p(71, 150)], None));
        // Older than the job: never born in its session.
        assert!(!are_the_jobs(&job(), None, &[p(60, 99)], seen));
        // The pid was given to another process: the job's session is empty since.
        let other = p(70, 900);
        assert!(!are_the_jobs(
            &job(),
            Some(&other),
            &[other.clone(), p(71, 150)],
            seen
        ));
        // The clock was set back behind the moment kept, or cannot be read: a start time says nothing.
        for now in [Some(199), None] {
            let m = [p(71, 150)];
            assert!(!super::are_the_jobs(&job(), None, &m, seen, now));
        }
        // Another boot: every number means another process.
        let mut old = job();
        old.boot = "a".into();
        assert!(!are_the_jobs(&old, None, &[p(71, 150)], seen));
        assert!(!are_the_jobs(&old, Some(&first), one(&first), seen));
    }

    /// Each kept session is told apart from the job's own, a file from before them reads the same, and a line that is not whole is
    /// passed over.
    #[test]
    fn the_file_names_the_sessions_of_a_job_behind_the_job() {
        let dir = std::env::temp_dir().join(format!("agora-jobseen-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("jobs")).unwrap();
        let line = |pid, started, at, of| Line {
            pid,
            started,
            at,
            of,
        };
        let seen = Seen {
            first: job(),
            moment: 200,
            apart: vec![(First::of(&p(80, 150)), 190)],
        };
        write_seen(&dir, [&seen]).unwrap();
        let text = std::fs::read_to_string(dir.join("jobs/seen")).unwrap();
        // The first three words of a session's line name no job a node from before them knows.
        assert_eq!(text, "70 100 200\n80 150 190 70 100\n");
        assert_eq!(
            read_seen(&dir),
            [
                line(70, 100, 200, None),
                line(80, 150, 190, Some((70, 100)))
            ]
        );
        std::fs::write(
            dir.join("jobs/seen"),
            "70 100 200\n80 150 190 70\n81 x 190\n82 150\n",
        )
        .unwrap();
        assert_eq!(read_seen(&dir), [line(70, 100, 200, None)]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What Agora starts to outlive the job is left out, with all below it; the rest of the tree stays.
    #[test]
    fn agoras_own_are_left_out_with_all_below_them() {
        assert!(is_agora("agora"));
        assert!(is_agora(agora_platform::SECOND_NAME));
        assert!(!is_agora("agora-fake-agent"));
        assert!(!is_agora("sh"));
        let at = |pid, ppid, name: &str| ProcessInfo {
            pid,
            ppid,
            name: name.into(),
        };
        let tree = vec![
            at(70, 0, "sh"),
            at(71, 70, "agora"),
            at(72, 70, "sleep"),
            at(73, 71, "claude"),
            at(74, 73, "sh"),
            at(75, 72, "cc"),
        ];
        let left: Vec<u32> = without(tree, |p| is_agora(&p.name))
            .iter()
            .map(|p| p.pid)
            .collect();
        assert_eq!(left, [70, 72, 75]);
    }

    /// Real processes: `count` sessions of their own below a shell, which ends with `kill_process_tree`.
    #[cfg(unix)]
    fn sessions_below(count: usize) -> (std::process::Child, Vec<ProcessIdentity>) {
        let script = format!(
            "apart() {{ if command -v setsid >/dev/null; then exec setsid sleep 60; \
             else exec perl -MPOSIX -e 'POSIX::setsid(); exec \"sleep\", 60'; fi; }}; \
             i=0; while [ $i -lt {count} ]; do apart & i=$((i+1)); done; wait"
        );
        let mut cmd = std::process::Command::new("/bin/sh");
        cmd.args(["-c", &script]);
        agora_platform::own_process_group(&mut cmd);
        let mut child = cmd.spawn().unwrap();
        let until = std::time::Instant::now() + Duration::from_secs(20);
        let found = loop {
            let found: Vec<ProcessIdentity> = agora_platform::process_tree(child.id())
                .unwrap()
                .iter()
                .filter(|p| p.pid != child.id() && agora_platform::leads_session(p.pid))
                .filter_map(|p| agora_platform::process_identity(p.pid).ok())
                .filter(|p| p.name == "sleep")
                .collect();
            if found.len() == count || std::time::Instant::now() >= until {
                break found;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        if found.len() != count {
            agora_platform::kill_process_tree(&mut child);
        }
        assert_eq!(found.len(), count, "{found:?}");
        (child, found)
    }

    /// Real processes: at most [`MAX_APART`] sessions are kept; once some of them are empty, others take their places.
    #[cfg(unix)]
    #[test]
    fn a_job_keeps_at_most_so_many_sessions() {
        let (mut child, found) = sessions_below(MAX_APART + 3);
        let pid = child.id();
        let mut apart = Apart::new(pid, "agora-job-test".into());
        apart.look(Tree::read(pid));
        assert_eq!((apart.kept().len(), apart.said), (MAX_APART, true));
        for (gone, _) in &apart.kept()[..3] {
            let id = agora_platform::process_identity(gone.pid).unwrap();
            assert!(agora_platform::kill_process_if_same(&id).is_ok());
        }
        // The shell collects them.
        let until = std::time::Instant::now() + Duration::from_secs(20);
        let all = |a: &Apart| {
            found
                .iter()
                .filter(|p| agora_platform::process_still_running(p))
                .all(|p| a.kept().iter().any(|(f, _)| f.is(p)))
        };
        while !all(&apart) && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
            apart.look(Tree::read(pid));
        }
        let (every, kept) = (all(&apart), apart.kept().len());
        agora_platform::kill_process_tree(&mut child);
        for p in &found {
            let _ = agora_platform::kill_process_if_same(p);
        }
        assert!(every, "{kept} kept");
        assert_eq!(kept, MAX_APART);
    }

    /// Real processes: a session the job's thread kept is ended by the next node after its parent is gone, and only then: not one seen
    /// before its birth, not one whose number another process has, and not one this process is in.
    #[cfg(unix)]
    #[test]
    fn a_kept_session_is_ended_once_its_parent_is_gone() {
        let dir = std::env::temp_dir().join(format!("agora-jobapart-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("jobs")).unwrap();
        let (mut child, found) = sessions_below(1);
        let member = &found[0];
        let first = First::of(&agora_platform::process_identity(child.id()).unwrap());
        let mut apart = Apart::new(first.pid, "agora-job-test".into());
        // A look passes over one that started in the clock's tick of its reading; a later one takes it.
        let until = std::time::Instant::now() + Duration::from_secs(20);
        apart.look(Tree::read(first.pid));
        while apart.kept().is_empty() && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
            apart.look(Tree::read(first.pid));
        }
        assert_eq!(apart.kept().len(), 1);
        assert!(apart.kept()[0].0.is(member));
        assert!(apart.kept()[0].1 > member.started);
        agora_platform::kill_process_tree(&mut child);
        assert!(agora_platform::process_still_running(member));
        // Its parent is gone, it is still seen.
        let at = apart.kept()[0].1;
        std::thread::sleep(Duration::from_millis(30));
        apart.look(Tree::read(first.pid));
        assert!(apart.kept()[0].1 > at);
        let keep = |apart: Vec<LastSeen>| {
            let seen = Seen {
                first: first.clone(),
                moment: at,
                apart,
            };
            write_seen(&dir, [&seen]).unwrap();
        };
        let runs = || agora_platform::process_still_running(member);
        let (leader, now) = apart.kept()[0].clone();
        let mut other = leader.clone();
        other.started -= 1;
        keep(vec![(other, now)]);
        assert_eq!(end_left(&dir, [&first]), 0, "another start time");
        assert!(runs());
        // Another job's file line, and a job that is not kept.
        keep(vec![(leader, now)]);
        let stranger = First {
            started: first.started + 1,
            ..first.clone()
        };
        assert_eq!(end_left(&dir, [&stranger]), 0);
        assert!(runs());
        assert!(is_kin(
            &agora_platform::process_identity(std::process::id()).unwrap()
        ));
        assert!(!is_kin(member));
        assert_eq!(end_left(&dir, [&first]), 1);
        assert!(!runs());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Real processes: a session whose first process is gone, with one member left in a group of its own. With the job seen running after
    /// that member was born it is ended; seen only before, or never, it is left alone.
    #[cfg(unix)]
    #[test]
    fn a_member_of_a_gone_jobs_session_is_ended_only_when_proven() {
        let dir = std::env::temp_dir().join(format!("agora-jobleft-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let named = dir.join("member");
        // Named only once the shell that started it is gone: while that runs, the member is still of the job's tree and ends with it.
        let script = format!(
            "bash -c 'set -m; sleep 60 & echo $! > \"{0}.w\"'; mv \"{0}.w\" \"{0}\"; sleep 60",
            named.display()
        );
        let mut child = agora_platform::start_piped(&agora_platform::PipedStart {
            program: "/bin/sh".into(),
            args: vec!["-c".into(), script.into()],
            env: vec![("PATH".into(), "/usr/bin:/bin".into())],
            cwd: Some(dir.clone()),
            sandbox: None,
            pass: None,
            pipe_stderr: true,
            end_with_parent: false,
            background: false,
            scope: None,
            memory_max: None,
        })
        .unwrap();
        let first = First::of(&agora_platform::process_identity(child.id()).unwrap());
        let start = std::time::Instant::now();
        let until = start + Duration::from_secs(20);
        while !named.exists() && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        let pid = std::fs::read_to_string(&named)
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        // bash can publish $! before exec. The name is part of the identity we check below.
        let member = loop {
            match agora_platform::process_identity(pid) {
                Ok(id) if id.name == "sleep" => break id,
                seen if std::time::Instant::now() >= until => {
                    agora_platform::kill_process_tree(&mut child);
                    panic!(
                        "waiting for sleep pid {pid} after {:?}: {seen:?}",
                        start.elapsed()
                    );
                }
                _ => std::thread::sleep(Duration::from_millis(20)),
            }
        };
        let runs = || agora_platform::process_still_running(&member);
        let details = || {
            format!(
                "after {:?}, member {member:?}, now {:?}",
                start.elapsed(),
                agora_platform::process_identity(pid),
            )
        };
        assert_ne!(
            member.group, first.pid,
            "the member leads a group of its own"
        );
        // Its node is killed: the group goes, the member does not.
        agora_platform::kill_process_tree(&mut child);
        assert!(runs(), "{}", details());

        assert_eq!(end_left(&dir, [&first]), 0, "never seen running");
        std::fs::create_dir_all(dir.join("jobs")).unwrap();
        let keep = |at: u64| {
            let first = first.clone();
            let (moment, apart) = (at, Vec::new());
            let seen = Seen {
                first,
                moment,
                apart,
            };
            write_seen(&dir, [&seen]).unwrap();
        };
        keep(member.started);
        assert_eq!(
            read_seen(&dir),
            [Line {
                pid: first.pid,
                started: first.started,
                at: member.started,
                of: None
            }]
        );
        assert_eq!(end_left(&dir, [&first]), 0, "seen only before it was born");
        assert!(runs(), "{}", details());

        let other = First {
            started: first.started + 1_000_000_000,
            ..first.clone()
        };
        assert_eq!(end_left(&dir, [&other]), 0, "another job's number");
        assert!(runs(), "{}", details());
        keep(member.started + 1);
        assert!(end_left(&dir, [&first]) >= 1);
        assert!(!runs(), "{}", details());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
