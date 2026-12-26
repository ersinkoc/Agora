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
//! Not reached: a child in a session of its own whose parent is gone. On macOS a start time is wall-clock time, so a clock set back in
//! between could make a stranger look older than it is: when the clock is behind the moment kept, nothing is touched.

use std::ffi::OsStr;
use std::path::Path;
use std::time::Duration;

use agora_platform::ProcessIdentity;
use serde::{Deserialize, Serialize};

use crate::spawn_record::Ending;

/// How often the moment a job was last seen running is written, while any runs.
pub const SEEN_EVERY: Duration = Duration::from_secs(2);
/// Its file below `<data>/jobs`. Written with no sync: it has to survive the node, not the machine, and a lost write only makes the next
/// node touch less.
const SEEN: &str = "seen";
/// How often a session is looked at again for what its members started while they were ended.
const ROUNDS: usize = 5;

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

/// Writes, for each running job, the last moment its first process was seen alive: one line `pid start moment` each.
pub fn write_seen<'a>(
    data: &Path,
    seen: impl IntoIterator<Item = &'a (First, u64)>,
) -> std::io::Result<()> {
    let text: String = seen
        .into_iter()
        .map(|(f, at)| format!("{} {} {at}\n", f.pid, f.started))
        .collect();
    let dir = agora_platform::ConfinedDir::open_root(data)?.subdir(OsStr::new("jobs"), true)?;
    let tmp = format!("{SEEN}.{}.tmp", std::process::id());
    let _ = dir.remove_file(OsStr::new(&tmp));
    let mut f = dir.create_new(OsStr::new(&tmp), 0o600)?;
    std::io::Write::write_all(&mut f, text.as_bytes())?;
    dir.rename_over(&f, OsStr::new(&tmp), OsStr::new(SEEN))
}

/// The moments last written, by pid and start time; a line that does not read is passed over.
fn read_seen(data: &Path) -> Vec<(u32, u64, u64)> {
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
        let mut words = line.split(' ');
        let mut word = || words.next()?.parse::<u64>().ok();
        if let (Some(pid), Some(started), Some(at)) = (word(), word(), word()) {
            if let Ok(pid) = u32::try_from(pid) {
                seen.push((pid, started, at));
            }
        }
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
    let of = |f: &First| {
        seen.iter()
            .filter(|(pid, started, _)| (*pid, *started) == (f.pid, f.started))
            .map(|(_, _, at)| *at)
            .max()
    };
    firsts.into_iter().map(|f| end_one(f, of(f))).sum()
}

fn end_one(job: &First, seen: Option<u64>) -> usize {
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
            "jobs: {} processes may be left of a job of the node before; not known to be its own, left alone",
            members.len()
        );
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
        asked += super::run::end_with_apart(&pids, job.pid, still, || {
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
        "jobs: {asked} processes left of a job of the node before were told to end; {} still there",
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
        let until = std::time::Instant::now() + Duration::from_secs(20);
        while !named.exists() && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        let pid = std::fs::read_to_string(&named)
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        let member = agora_platform::process_identity(pid).unwrap();
        assert_ne!(
            member.group, first.pid,
            "the member leads a group of its own"
        );
        // Its node is killed: the group goes, the member does not.
        agora_platform::kill_process_tree(&mut child);
        assert!(agora_platform::process_still_running(&member));

        assert_eq!(end_left(&dir, [&first]), 0, "never seen running");
        std::fs::create_dir_all(dir.join("jobs")).unwrap();
        let keep = |at: u64| write_seen(&dir, [&(first.clone(), at)]).unwrap();
        keep(member.started);
        assert_eq!(
            read_seen(&dir),
            [(first.pid, first.started, member.started)]
        );
        assert_eq!(end_left(&dir, [&first]), 0, "seen only before it was born");
        assert!(agora_platform::process_still_running(&member));

        let other = First {
            started: first.started + 1_000_000_000,
            ..first.clone()
        };
        assert_eq!(end_left(&dir, [&other]), 0, "another job's number");
        assert!(agora_platform::process_still_running(&member));
        keep(member.started + 1);
        assert!(end_left(&dir, [&first]) >= 1);
        assert!(!agora_platform::process_still_running(&member));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
