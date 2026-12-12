//! t-6465 (a t-6088 follow-up): the record of terminal agents' processes from their spawn until the session ledger holds them.
//!
//! The ledger takes an agent's process from the supervision tick after the agent is in its place (ADR-0060,
//! `daemon::workers::record_new_processes`), so a node killed (`kill -9`) between a terminal agent's spawn and that tick left the
//! process running with no record. Every terminal spawn ([`crate::supervisor::ProcessHook`]) is written here before it returns, so before
//! any answer; a row goes once the ledger has its process, or once the process is gone. At the next start, [`reconcile`] looks at what
//! is left: a process that still runs is the interrupted agent's (adopted into the ledger, listed as still running), or one whose
//! agent was ended, forgotten or runs as another process, which is ended. Only a kill between the spawn's return and this write
//! leaves one unrecorded.
//!
//! One private file in the node's data folder, at most [`MAX_ROWS`] rows, written whole on each change.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use agora_core::AgentId;
use agora_platform::ProcessIdentity;
use serde_json::{json, Value};

/// The file, in the node's data folder.
pub const SPAWNED_FILE: &str = "spawned-processes.json";

/// At most this many rows; a new one past it replaces the oldest.
pub const MAX_ROWS: usize = 256;

/// The largest file read back.
const MAX_FILE_BYTES: u64 = 256 * 1024;

/// One spawned process: its agent, its identity as read just after the spawn (its name may still be a launcher's, the scope helper's or a
/// script's, which becomes the agent's program in place) and a time in ms just before the spawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spawned {
    pub agent: String,
    pub process: ProcessIdentity,
    pub before_ms: u64,
}

/// The rows, kept in memory and in the file.
pub struct SpawnRecord {
    path: Option<PathBuf>,
    rows: Mutex<Vec<Spawned>>,
}

impl SpawnRecord {
    /// The record in `data_dir`, with what an earlier node left there (an unreadable file is taken as empty: nothing can be said of it).
    pub fn open(data_dir: &Path) -> Self {
        let path = data_dir.join(SPAWNED_FILE);
        let rows = agora_platform::read_small_regular_file_no_follow(&path, MAX_FILE_BYTES)
            .ok()
            .and_then(|b| decode(&b))
            .unwrap_or_default();
        Self {
            path: Some(path),
            rows: Mutex::new(rows),
        }
    }

    /// A record kept in memory only (tests).
    pub fn in_memory() -> Self {
        Self {
            path: None,
            rows: Mutex::new(Vec::new()),
        }
    }

    fn rows(&self) -> std::sync::MutexGuard<'_, Vec<Spawned>> {
        self.rows.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Writes down `agent`'s process just spawned (replacing an earlier row of the agent), before the spawn returns. A failed write is
    /// let go: the start goes on, as before this record.
    pub fn note(&self, agent: &AgentId, process: ProcessIdentity, before_ms: u64) {
        let mut rows = self.rows();
        rows.retain(|r| r.agent != agent.as_str());
        rows.push(Spawned {
            agent: agent.as_str().to_string(),
            process,
            before_ms,
        });
        while rows.len() > MAX_ROWS {
            rows.remove(0);
        }
        self.write(&rows);
    }

    /// Every row as it stands, the record unchanged (the holder's take-up reads it before [`reconcile`] takes them).
    pub fn rows_now(&self) -> Vec<Spawned> {
        self.rows().clone()
    }

    /// Whether nothing is recorded (the supervision tick looks no further then).
    pub fn is_empty(&self) -> bool {
        self.rows().is_empty()
    }

    /// The supervision tick's look, while anything is recorded: a row goes once the ledger holds its process (`recorded`: each agent's
    /// pid written to the ledger), or once its process is gone (`alive`); one the supervisor still runs and has not recorded yet (its
    /// scope's helper not yet the agent's program) stays.
    pub fn settle(
        &self,
        recorded: &std::collections::HashMap<AgentId, u32>,
        running: &[(AgentId, u32)],
        alive: impl Fn(&ProcessIdentity) -> bool,
    ) {
        let mut rows = self.rows();
        if rows.is_empty() {
            return;
        }
        let before = rows.len();
        rows.retain(|r| {
            let mine = |(a, p): (&AgentId, &u32)| a.as_str() == r.agent && *p == r.process.pid;
            if recorded.iter().any(mine) {
                return false;
            }
            running.iter().any(|(a, p)| mine((a, p))) || alive(&r.process)
        });
        if rows.len() != before {
            self.write(&rows);
        }
    }

    /// t-6472 (F2694): `rows` [`reconcile`] could not handle (their process still runs), kept for the next start (at most
    /// [`MAX_ROWS`], the newest kept) beside any noted since.
    pub fn keep(&self, left: Vec<Spawned>) {
        if left.is_empty() {
            return;
        }
        let mut rows = self.rows();
        let mut all = left;
        all.retain(|l| !rows.iter().any(|r| r.agent == l.agent));
        all.append(&mut rows);
        while all.len() > MAX_ROWS {
            all.remove(0);
        }
        *rows = all;
        self.write(&rows);
    }

    /// Every row, the record emptied (the next start's [`reconcile`]; what it could not handle is put back with [`Self::keep`]).
    pub fn take_all(&self) -> Vec<Spawned> {
        let mut rows = self.rows();
        let all = std::mem::take(&mut *rows);
        if !all.is_empty() {
            self.write(&rows);
        }
        all
    }

    fn write(&self, rows: &[Spawned]) {
        let Some(path) = &self.path else {
            return;
        };
        let _ = agora_platform::write_private(path, encode(rows).as_bytes());
    }
}

fn encode(rows: &[Spawned]) -> String {
    let rows: Vec<Value> = rows
        .iter()
        .map(|r| {
            json!({
                "agent": r.agent,
                "pid": r.process.pid,
                "group": r.process.group,
                "started": r.process.started,
                "boot": r.process.boot,
                "name": r.process.name,
                "before_ms": r.before_ms,
            })
        })
        .collect();
    Value::Array(rows).to_string()
}

fn decode(bytes: &[u8]) -> Option<Vec<Spawned>> {
    let Value::Array(rows) = serde_json::from_slice(bytes).ok()? else {
        return None;
    };
    let num = |v: &Value, k: &str| v.get(k).and_then(Value::as_u64);
    let text = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
    rows.iter()
        .take(MAX_ROWS)
        .map(|v| {
            Some(Spawned {
                agent: text(v, "agent")?,
                process: ProcessIdentity {
                    pid: u32::try_from(num(v, "pid")?).ok()?,
                    group: u32::try_from(num(v, "group")?).ok()?,
                    started: num(v, "started")?,
                    boot: text(v, "boot")?,
                    name: text(v, "name")?,
                },
                before_ms: num(v, "before_ms")?,
            })
        })
        .collect()
}

/// Whether `now` is the process `recorded` names: the same pid, start time and boot. t-6472 (F2693): not its name, read just after the
/// spawn, which a launcher changes in place as it hands over to the agent's program (its scope's helper, an `env node` script, a
/// shell's `exec`); the start time already tells a reused pid apart. The kill and the ledger use the identity read now.
pub fn same_process(recorded: &ProcessIdentity, now: &ProcessIdentity) -> bool {
    recorded.pid > 1
        && now.pid == recorded.pid
        && now.started == recorded.started
        && now.boot == recorded.boot
}

/// t-6472 follow-up: whether the process a holder reports as `pid` for `agent` is one this node spawned for it, running now as it was
/// spawned ([`same_process`] with `identity` read now), for a held agent whose ledger entry names no holder: its node went right after
/// its start, before a supervision tick wrote the holder. Known from the spawn record (`rows`: no tick wrote the process yet) or from
/// the process the ledger holds (`ledger`: a tick wrote it in the instant the ledger began to hold the agent, after the same tick's
/// holder write was skipped for an agent it did not hold yet). Returns the time in ms the process is known from (`0`: not known);
/// `None` when neither names that process.
pub fn spawned_as(
    rows: &[Spawned],
    ledger: Option<(&ProcessIdentity, u64)>,
    agent: &str,
    pid: u32,
    identity: impl Fn(u32) -> io::Result<ProcessIdentity>,
) -> Option<u64> {
    let now = identity(pid).ok()?;
    let row = rows
        .iter()
        .rev()
        .find(|r| r.agent == agent && r.process.pid == pid && same_process(&r.process, &now));
    match (row, ledger) {
        (Some(r), _) => Some(r.before_ms),
        (None, Some((p, since))) if p.pid == pid && same_process(p, &now) => Some(since),
        _ => None,
    }
}

/// What [`reconcile`] did with one row whose process still ran.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reconciled {
    /// The interrupted agent's process, now in the ledger (listed as still running, ADR-0060).
    Adopted,
    /// Ended: its agent's stop or end was recorded meanwhile.
    EndedStopped,
    /// Ended: the ledger holds no such agent.
    EndedForgotten,
    /// Ended: the ledger holds another process of the agent that still runs.
    EndedDuplicate,
}

/// t-6465: at a node's start, after the holder's agents were taken up: each recorded process that still runs (matched by
/// [`same_process`]) and whose agent the node does not run again (`taken_up`) is the interrupted agent's (written to the ledger as its
/// process, with the time before its spawn) or is ended (`end`, only that very process): its agent was ended or forgotten, or runs as
/// another process. A process that is gone is let go. Returns what was done with each that ran, and (t-6472, F2694) the rows whose
/// process still runs but could not be handled now (the ledger not written, the end refused), for the next start.
pub fn reconcile(
    rows: Vec<Spawned>,
    ledger: &crate::ledger::Ledger,
    taken_up: &[&str],
    identity: impl Fn(u32) -> io::Result<ProcessIdentity>,
    end: impl Fn(&ProcessIdentity) -> io::Result<bool>,
    alive: impl Fn(&ProcessIdentity) -> bool,
    now_ms: u64,
) -> (Vec<(String, Reconciled)>, Vec<Spawned>) {
    let mut done = Vec::new();
    let mut left = Vec::new();
    for row in rows {
        if taken_up.contains(&row.agent.as_str()) {
            continue;
        }
        let Some(now) = identity(row.process.pid)
            .ok()
            .filter(|now| same_process(&row.process, now))
        else {
            continue;
        };
        let outcome = match ledger.get(&row.agent) {
            None => Reconciled::EndedForgotten,
            Some(e) if !e.interrupted() => Reconciled::EndedStopped,
            Some(e) => match e.process() {
                Some(p) if p.pid == now.pid && p.started == now.started => continue,
                Some(p) if alive(&p) => Reconciled::EndedDuplicate,
                _ => Reconciled::Adopted,
            },
        };
        let handled = if outcome == Reconciled::Adopted {
            ledger.set_process(&row.agent, Some(now.clone()), row.before_ms, now_ms)
        } else {
            end(&now).unwrap_or(false)
        };
        if handled {
            done.push((row.agent, outcome));
        } else if alive(&now) {
            // Kept as it runs now, so the tick's look ([`SpawnRecord::settle`]) still finds it.
            left.push(Spawned {
                process: now,
                ..row
            });
        }
    }
    (done, left)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use agora_protocol::v1;
    use std::cell::RefCell;

    fn proc(pid: u32, name: &str) -> ProcessIdentity {
        ProcessIdentity {
            pid,
            group: pid,
            started: 1000 + u64::from(pid),
            boot: "b".into(),
            name: name.into(),
        }
    }

    fn started(ledger: &crate::ledger::Ledger, agent: &str) {
        ledger.observe(
            &v1::event::Body::AgentStarted(v1::AgentStarted {
                agent_id: agent.into(),
                project_id: "p".into(),
                worktree_id: format!("/wt/{agent}"),
                kind: "plain".into(),
                run_id: vec![1; 16],
                ..Default::default()
            }),
            1,
        );
    }

    /// t-6465: what the supervision tick adds while nothing is recorded (nearly always): one look, measured by hand
    /// (`--ignored measure_the_ticks_look --nocapture`).
    #[test]
    #[ignore = "a measurement, run by hand"]
    fn measure_the_ticks_look_while_nothing_is_recorded() {
        let r = SpawnRecord::in_memory();
        let n = 1_000_000u32;
        let at = std::time::Instant::now();
        let mut empty = 0u32;
        for _ in 0..n {
            empty += u32::from(std::hint::black_box(&r).is_empty());
        }
        let each = at.elapsed() / n;
        eprintln!("is_empty: {each:?} a tick ({empty} of {n})");
    }

    /// Spawns `sleep 30` and returns it with its identity read at once (as the spawn hook does).
    #[cfg(unix)]
    fn spawn_real() -> (std::process::Child, ProcessIdentity) {
        let child = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let id = agora_platform::process_identity(child.id()).unwrap();
        (child, id)
    }

    /// t-6472 (F2693): a process whose name changed after the spawn (a launcher that hands over to the agent's program in place) is
    /// still the one the node spawned: its forgotten agent's process is ended at the next start.
    #[cfg(unix)]
    #[test]
    fn a_process_that_renamed_itself_after_the_spawn_is_still_found() {
        let d = std::env::temp_dir().join(format!("agora-spawned-renamed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let ledger = crate::ledger::Ledger::open(&d, 1).unwrap();
        // A launcher that hands over to the program once told to: read before, as the hook does, then after.
        let mut child = std::process::Command::new("sh")
            .arg("-c")
            .arg("read x; exec sleep 30")
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let id = agora_platform::process_identity(child.id()).unwrap();
        let record = SpawnRecord::in_memory();
        record.note(&AgentId::new("agent-1"), id.clone(), 1);
        {
            use std::io::Write as _;
            child.stdin.take().unwrap().write_all(b"go\n").unwrap();
        }
        let renamed = (0..500).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(10));
            agora_platform::process_identity(child.id()).is_ok_and(|now| now.name != id.name)
        });
        assert!(renamed, "the launcher handed over");
        let (done, left) = reconcile(
            record.take_all(),
            &ledger,
            &[],
            agora_platform::process_identity,
            agora_platform::kill_process_if_same,
            agora_platform::process_still_running,
            2,
        );
        let status = child.wait().unwrap();
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(done, [("agent-1".to_string(), Reconciled::EndedForgotten)]);
        assert!(left.is_empty());
        assert!(!status.success(), "ended by the node");
    }

    /// t-6472 (F2694): a row whose process still runs but could not be handled (the end refused) is kept for the next start, as the
    /// process runs now; one whose process is gone is let go.
    #[cfg(unix)]
    #[test]
    fn a_row_that_could_not_be_handled_is_kept_for_the_next_start() {
        let d = std::env::temp_dir().join(format!("agora-spawned-left-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let ledger = crate::ledger::Ledger::open(&d, 1).unwrap();
        let (mut child, id) = spawn_real();
        let record = SpawnRecord::open(&d);
        record.note(&AgentId::new("agent-1"), id, 1);
        record.note(&AgentId::new("agent-2"), proc(999_999, "gone"), 1);
        drop(record);
        let record = SpawnRecord::open(&d);
        let (done, left) = reconcile(
            record.take_all(),
            &ledger,
            &[],
            agora_platform::process_identity,
            |_| Err(io::Error::other("refused")),
            agora_platform::process_still_running,
            2,
        );
        assert!(done.is_empty());
        assert_eq!(left.len(), 1);
        record.keep(left);
        // The tick keeps it (it still runs), and the next start finds it and ends it.
        record.settle(
            &std::collections::HashMap::new(),
            &[],
            agora_platform::process_still_running,
        );
        drop(record);
        let record = SpawnRecord::open(&d);
        let (done, left) = reconcile(
            record.take_all(),
            &ledger,
            &[],
            agora_platform::process_identity,
            agora_platform::kill_process_if_same,
            agora_platform::process_still_running,
            3,
        );
        let _ = child.kill();
        let _ = child.wait();
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(done, [("agent-1".to_string(), Reconciled::EndedForgotten)]);
        assert!(left.is_empty());
    }

    #[test]
    fn rows_are_kept_privately_and_read_back() {
        let d = std::env::temp_dir().join(format!("agora-spawned-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let r = SpawnRecord::open(&d);
        r.note(&AgentId::new("agent-1"), proc(4242, "systemd-run"), 7);
        r.note(&AgentId::new("agent-2"), proc(4343, "fake"), 8);
        r.note(&AgentId::new("agent-1"), proc(4444, "fake"), 9);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(d.join(SPAWNED_FILE))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let again = SpawnRecord::open(&d);
        let rows = again.take_all();
        assert_eq!(rows.len(), 2);
        assert_eq!(
            (
                rows[1].agent.as_str(),
                rows[1].process.pid,
                rows[1].before_ms
            ),
            ("agent-1", 4444, 9)
        );
        assert!(SpawnRecord::open(&d).is_empty(), "emptied on disk too");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_tick_lets_a_row_go_once_recorded_or_gone_and_keeps_one_not_yet_recorded() {
        let r = SpawnRecord::in_memory();
        let (a, b, c) = (
            AgentId::new("agent-1"),
            AgentId::new("agent-2"),
            AgentId::new("agent-3"),
        );
        r.note(&a, proc(10, "fake"), 1);
        r.note(&b, proc(20, "systemd-run"), 1);
        r.note(&c, proc(30, "fake"), 1);
        let recorded = [(a.clone(), 10)].into_iter().collect();
        // b runs under the supervisor, not recorded yet; c is no one's any more and still runs (a put-back's), then ends.
        r.settle(&recorded, &[(b.clone(), 20)], |_| true);
        let left: Vec<String> = r.take_all().into_iter().map(|s| s.agent).collect();
        assert_eq!(left, ["agent-2", "agent-3"]);
        r.note(&c, proc(30, "fake"), 1);
        r.settle(&Default::default(), &[], |_| false);
        assert!(r.is_empty());
    }

    #[test]
    fn a_recorded_process_is_adopted_or_ended_as_its_ledger_entry_says() {
        let d = std::env::temp_dir().join(format!("agora-spawned-ledger-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let ledger = crate::ledger::Ledger::open(&d, 1).unwrap();
        for a in ["agent-1", "agent-2", "agent-3", "agent-4"] {
            started(&ledger, a);
        }
        // agent-2's stop was recorded; agent-3 holds another process that still runs; agent-5 is in no entry.
        ledger.observe(
            &v1::event::Body::AgentExited(v1::AgentExited {
                agent_id: "agent-2".into(),
                exit_code: crate::ledger::STOPPED_ON_REQUEST,
            }),
            2,
        );
        ledger.set_process("agent-3", Some(proc(33, "fake")), 1, 2);
        // The node was killed: the next one finds the entries not ended interrupted.
        drop(ledger);
        let ledger = crate::ledger::Ledger::open(&d, 3).unwrap();
        let rows = vec![
            // Recorded as the scope's helper, the agent's program now: the same process.
            Spawned {
                agent: "agent-1".into(),
                process: proc(11, "systemd-run"),
                before_ms: 5,
            },
            Spawned {
                agent: "agent-2".into(),
                process: proc(22, "fake"),
                before_ms: 5,
            },
            Spawned {
                agent: "agent-3".into(),
                process: proc(34, "fake"),
                before_ms: 5,
            },
            // Its pid was given to another process meanwhile (another start time): left alone.
            Spawned {
                agent: "agent-4".into(),
                process: proc(44, "fake"),
                before_ms: 5,
            },
            Spawned {
                agent: "agent-5".into(),
                process: proc(55, "fake"),
                before_ms: 5,
            },
            // Taken up from the holder: the node runs it again.
            Spawned {
                agent: "agent-6".into(),
                process: proc(66, "fake"),
                before_ms: 5,
            },
        ];
        let identity = |pid: u32| -> io::Result<ProcessIdentity> {
            match pid {
                44 => Ok(ProcessIdentity {
                    started: 1,
                    ..proc(44, "fake")
                }),
                _ => Ok(proc(pid, "fake")),
            }
        };
        let ended = RefCell::new(Vec::new());
        let (done, left) = reconcile(
            rows,
            &ledger,
            &["agent-6"],
            identity,
            |p| {
                ended.borrow_mut().push(p.pid);
                Ok(true)
            },
            |p| p.pid == 33,
            9,
        );
        assert_eq!(
            done,
            [
                ("agent-1".to_string(), Reconciled::Adopted),
                ("agent-2".to_string(), Reconciled::EndedStopped),
                ("agent-3".to_string(), Reconciled::EndedDuplicate),
                ("agent-5".to_string(), Reconciled::EndedForgotten),
            ]
        );
        assert_eq!(*ended.borrow(), [22, 34, 55]);
        assert!(left.is_empty());
        let adopted = ledger.get("agent-1").unwrap();
        assert_eq!(
            adopted.process().unwrap(),
            proc(11, "fake"),
            "under the program's name"
        );
        assert_eq!(adopted.process_since_ms, 5);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// t-6472 follow-up: a held agent's process is found in the record only by its agent, the pid the holder reports and the process
    /// running now as it was spawned (start time and boot), or in the ledger's process the same way; a wrong pid, another agent's row,
    /// a reused pid or a gone process finds nothing.
    #[test]
    fn a_held_agents_process_is_found_only_by_its_agent_pid_and_identity() {
        let rows = vec![
            Spawned {
                agent: "a".into(),
                process: proc(40, "sh"),
                before_ms: 7,
            },
            Spawned {
                agent: "b".into(),
                process: proc(41, "sh"),
                before_ms: 8,
            },
        ];
        let now = |pid: u32| Ok(proc(pid, "renamed"));
        assert_eq!(spawned_as(&rows, None, "a", 40, now), Some(7));
        assert_eq!(
            spawned_as(&rows, None, "a", 41, now),
            None,
            "another agent's pid"
        );
        assert_eq!(
            spawned_as(&rows, None, "c", 40, now),
            None,
            "an agent not recorded"
        );
        // Not in the record (a tick settled it), in the ledger: its own process only.
        let ledger = proc(42, "sh");
        assert_eq!(spawned_as(&[], Some((&ledger, 9)), "c", 42, now), Some(9));
        assert_eq!(
            spawned_as(&[], Some((&ledger, 9)), "c", 40, now),
            None,
            "another pid"
        );
        let reused = |pid: u32| {
            Ok(ProcessIdentity {
                started: 5,
                ..proc(pid, "sh")
            })
        };
        assert_eq!(
            spawned_as(&rows, None, "a", 40, reused),
            None,
            "the pid runs another process"
        );
        assert_eq!(spawned_as(&[], Some((&ledger, 9)), "c", 42, reused), None);
        let gone = |_: u32| Err(io::Error::from(io::ErrorKind::NotFound));
        assert_eq!(
            spawned_as(&rows, Some((&ledger, 9)), "a", 40, gone),
            None,
            "the process is gone"
        );
    }
}
