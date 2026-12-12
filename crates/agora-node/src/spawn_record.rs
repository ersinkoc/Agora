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

/// One spawned process: its agent, its identity as read just after the spawn (its name may still be the scope helper's, which becomes
/// the agent's program in place) and a time in ms just before the spawn.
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

    /// Every row, the record emptied (the next start's [`reconcile`]).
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

/// Whether `now` is the process `recorded` names: the same pid, start time and boot, and the same name, unless the record was made while
/// it was still its scope's helper (which becomes the agent's program in place, keeping its pid and start time).
pub fn same_process(recorded: &ProcessIdentity, now: &ProcessIdentity) -> bool {
    recorded.pid > 1
        && now.pid == recorded.pid
        && now.started == recorded.started
        && now.boot == recorded.boot
        && (now.name == recorded.name || agora_platform::is_scope_helper(&recorded.name))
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
/// another process. A process that is gone is let go. Returns what was done with each that ran.
pub fn reconcile(
    rows: Vec<Spawned>,
    ledger: &crate::ledger::Ledger,
    taken_up: &[&str],
    identity: impl Fn(u32) -> io::Result<ProcessIdentity>,
    end: impl Fn(&ProcessIdentity) -> io::Result<bool>,
    alive: impl Fn(&ProcessIdentity) -> bool,
    now_ms: u64,
) -> Vec<(String, Reconciled)> {
    let mut done = Vec::new();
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
        if outcome == Reconciled::Adopted {
            if !ledger.set_process(&row.agent, Some(now), row.before_ms, now_ms) {
                continue;
            }
        } else if !end(&now).unwrap_or(false) {
            continue;
        }
        done.push((row.agent, outcome));
    }
    done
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
        let done = reconcile(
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
        let adopted = ledger.get("agent-1").unwrap();
        assert_eq!(
            adopted.process().unwrap(),
            proc(11, "fake"),
            "under the program's name"
        );
        assert_eq!(adopted.process_since_ms, 5);
        let _ = std::fs::remove_dir_all(&d);
    }
}
