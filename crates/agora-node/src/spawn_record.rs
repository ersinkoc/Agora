//! t-6465 (a t-6088 follow-up): the record of terminal agents' processes from their spawn until the session ledger holds them.
//!
//! The ledger takes an agent's process from the supervision tick after the agent is in its place (ADR-0060,
//! `daemon::workers::record_new_processes`), so a node killed (`kill -9`) between a terminal agent's spawn and that tick left the
//! process running with no record. Every terminal spawn ([`crate::supervisor::ProcessHook`]) is noted here before it returns, and
//! written down before any answer: t-10692, the record's own writer makes the write without the supervisor's lock, and the start's
//! answer waits for it ([`flush_noted`]). A row goes once a second copy of the ledger that was written names its pid, start time and boot
//! (t-15661: never on what the ledger holds in memory only, which a full disk may keep off the disk), or once the process is gone. At the
//! next start, [`reconcile`] looks at what is left: a process that still runs is the interrupted agent's (adopted into the ledger, listed
//! as still running), or one whose agent was ended, forgotten or runs as another process, which is ended. A terminal sign-in's process
//! is noted under the sign-in's own id (`signin-agent-N`, t-10842), never its agent's, and is ended (no node shows it any more). A start
//! no one answers (a restart, a resume for mail) is written as soon, only not waited for.
//!
//! t-15661: the rows of agents a start took up stay too, until a written copy names their process. The limit of ADR-0079 Amendment C
//! stands: a kept row is read only for a copy's entry that names no process; an agent the copy does not list at all, or lists with an
//! older process, still ends (an entry that names a process is judged by it alone).
//!
//! t-10976: on Linux a node's own terminal start goes through the start step, and its process is written down (and on disk) before the
//! step gets its plan, so before the agent's program runs ([`agora_platform::SpawnedHook`]): a node killed in between leaves a step that
//! ends with nothing run. Elsewhere (macOS; Linux without the step) the row is written once the spawn returns, and a kill between that
//! return and the write (well under a millisecond) leaves one unrecorded. Closing that would need a gate in the fork's `pre_exec` (the
//! child waits until its row is written), more unsafe code than the moment calls for; finding such a process by a marker in its
//! environment was refused, since that reads every other program's secrets at each start. A start through the holder needs neither: a take-up ends a
//! held terminal it cannot adopt. Windows' own starts end with the node (its job object).
//!
//! One private file in the node's data folder, at most [`MAX_ROWS`] rows, written whole on each change (changes made during a write are
//! written together next). t-10976: written without a sync ([`agora_platform::write_private_quick`]), a fraction of a millisecond: the
//! record has to outlive the node being killed, which the kernel's copy does, never a power loss or a hard reset, which ends every
//! process it could name (an empty or garbled file is read as nothing recorded).

use std::cell::RefCell;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};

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
    /// ADR-0210: machine boot id when noted (`agora_platform::boot_id`), so an unreadable row from a previous boot can be dropped.
    /// Windows' boot number does not count a shutdown with Fast Startup, so such a row waits there for a real Restart.
    pub machine_boot: Option<String>,
}

fn current_boot_id() -> Option<&'static str> {
    static BOOT: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    BOOT.get_or_init(agora_platform::boot_id).as_deref()
}

/// The rows, kept in memory and written to the file by a thread of the record's own (t-10692): a change is made in memory, under the
/// supervisor's lock when a spawn notes its process, and the file's write is made by the writer without that lock.
/// Changes made while it writes are written together next (the latest rows win). Whoever answers a start waits, without the lock, for
/// what its own thread noted ([`flush_noted`]), so the row is still on disk before any answer. Dropping the record writes what is left.
pub struct SpawnRecord {
    shared: Arc<Shared>,
    writer: Option<std::thread::JoinHandle<()>>,
}

struct Shared {
    path: Option<PathBuf>,
    state: Mutex<State>,
    /// The writer waits on it for a change or its stop, and one waiting for a write ([`Shared::wait_written`]) for that write.
    cv: Condvar,
}

#[derive(Default)]
struct State {
    rows: Vec<Spawned>,
    /// How many changes were made to `rows`, and how many of them are in the file.
    changed: u64,
    written: u64,
    /// The writer thread runs. Without it (in memory, its thread not started, or stopped) a change is written by whoever made it.
    writer: bool,
    stop: bool,
    /// Tests only ([`SpawnRecord::hold_writes`]): the writer writes nothing while set, until it is stopped.
    held: bool,
}

thread_local! {
    /// t-10692: per record, the last change this thread made to it that [`flush_noted`] has not waited for yet.
    static NOTED: RefCell<Vec<(Weak<Shared>, u64)>> = const { RefCell::new(Vec::new()) };
}

/// t-10692: waits, holding no lock of the caller's, until every change this thread made to a spawn record is in its file. Called where a
/// start is answered (a command's answer, a helper's start, a sign-in's outcome), after the supervisor's lock is let go: the start's
/// row is on disk before anyone hears of the start. Returns at once when this thread noted nothing.
pub fn flush_noted() {
    let noted = NOTED.with(|n| std::mem::take(&mut *n.borrow_mut()));
    for (shared, change) in noted {
        if let Some(shared) = shared.upgrade() {
            shared.wait_written(change);
        }
    }
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// One change made to `s.rows`: handed to the writer, or written now when there is none. Returns the change's number.
    fn changed(&self, mut s: MutexGuard<'_, State>) -> u64 {
        s.changed += 1;
        let change = s.changed;
        if s.writer {
            drop(s);
            self.cv.notify_all();
        } else {
            self.write(&s.rows);
            s.written = change;
        }
        change
    }

    /// Waits until change `change` is in the file (at once when no writer runs: every change was written as it was made).
    fn wait_written(&self, change: u64) {
        let mut s = self.state();
        while s.writer && s.written < change {
            s = self.cv.wait(s).unwrap_or_else(|e| e.into_inner());
        }
    }

    /// The writer: writes the rows as they stand whenever some change is not in the file yet, until it is stopped (and what is left is
    /// written). From then on changes are written by whoever makes them.
    fn write_until_stopped(&self) {
        // However the writer ends (stopped, or a panic: agent-42's review), it is said that no writer runs, so no one waits for it
        // for ever and later changes are written as they are made. What is left is written on a stop only: after a panic, which a
        // write may have raised, writing again would panic while unwinding and abort the node (the rows wait for the next change).
        struct Ended<'a>(&'a Shared);
        impl Drop for Ended<'_> {
            fn drop(&mut self) {
                let mut s = self.0.state();
                s.writer = false;
                if !std::thread::panicking() && s.written < s.changed {
                    self.0.write(&s.rows);
                    s.written = s.changed;
                }
                drop(s);
                self.0.cv.notify_all();
            }
        }
        let _ended = Ended(self);
        let mut s = self.state();
        loop {
            if s.written < s.changed && (!s.held || s.stop) {
                let (rows, change) = (s.rows.clone(), s.changed);
                drop(s);
                self.write(&rows);
                s = self.state();
                s.written = change;
                self.cv.notify_all();
                continue;
            }
            if s.stop {
                break;
            }
            s = self.cv.wait(s).unwrap_or_else(|e| e.into_inner());
        }
    }

    fn write(&self, rows: &[Spawned]) {
        let Some(path) = &self.path else {
            return;
        };
        let _ = agora_platform::write_private_quick(path, encode(rows).as_bytes());
    }
}

impl SpawnRecord {
    /// The record in `data_dir`, with what an earlier node left there (an unreadable file is taken as empty: nothing can be said of it).
    pub fn open(data_dir: &Path) -> Self {
        let path = data_dir.join(SPAWNED_FILE);
        let rows = agora_platform::read_small_regular_file_no_follow(&path, MAX_FILE_BYTES)
            .ok()
            .and_then(|b| decode(&b))
            .unwrap_or_default();
        let shared = Arc::new(Shared {
            path: Some(path),
            state: Mutex::new(State {
                rows,
                writer: true,
                ..State::default()
            }),
            cv: Condvar::new(),
        });
        let for_writer = Arc::clone(&shared);
        let writer = std::thread::Builder::new()
            .name("agora-spawn-record".into())
            .spawn(move || for_writer.write_until_stopped())
            .ok();
        if writer.is_none() {
            // No thread: every change is written by whoever makes it, as before t-10692.
            shared.state().writer = false;
        }
        Self { shared, writer }
    }

    /// A record kept in memory only (tests).
    pub fn in_memory() -> Self {
        Self {
            shared: Arc::new(Shared {
                path: None,
                state: Mutex::new(State::default()),
                cv: Condvar::new(),
            }),
            writer: None,
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.shared.state()
    }

    /// Notes `agent`'s process just spawned, before the spawn returns: it replaces an earlier row of the same agent and the same pid
    /// only (t-6714). A row of the agent's earlier process stays until the tick lets it go (the ledger holds a later one, or it is gone):
    /// one kept after a refused end ([`Self::keep`]) is still the next start's to end, not dropped because its agent started again.
    /// t-10692: made in memory; the writer writes it, and this thread's [`flush_noted`] waits for that before the start is answered. A
    /// failed write is let go: the start goes on, as before this record.
    pub fn note(&self, agent: &AgentId, process: ProcessIdentity, before_ms: u64) {
        let mut s = self.state();
        s.rows
            .retain(|r| r.agent != agent.as_str() || r.process.pid != process.pid);
        s.rows.push(Spawned {
            agent: agent.as_str().to_string(),
            process,
            before_ms,
            machine_boot: current_boot_id().map(str::to_string),
        });
        while s.rows.len() > MAX_ROWS {
            s.rows.remove(0);
        }
        let change = self.shared.changed(s);
        NOTED.with(|n| {
            let mut n = n.borrow_mut();
            let me = Arc::as_ptr(&self.shared);
            match n.iter_mut().find(|(w, _)| w.as_ptr() == me) {
                Some(e) => e.1 = e.1.max(change),
                None => n.push((Arc::downgrade(&self.shared), change)),
            }
        });
    }

    /// Waits until every change made so far is in the file.
    pub fn flush(&self) {
        let change = self.state().changed;
        self.shared.wait_written(change);
    }

    /// t-10692, tests only: while `on`, the writer writes nothing (a change waits in memory, and so does whoever waits for it); its stop
    /// still writes what is left.
    #[doc(hidden)]
    pub fn hold_writes(&self, on: bool) {
        self.state().held = on;
        self.shared.cv.notify_all();
    }

    /// Every row as it stands, the record unchanged (the holder's take-up reads it before [`reconcile`] takes them).
    pub fn rows_now(&self) -> Vec<Spawned> {
        self.state().rows.clone()
    }

    /// Whether nothing is recorded (the supervision tick looks no further then).
    pub fn is_empty(&self) -> bool {
        self.state().rows.is_empty()
    }

    /// The supervision tick's look, while anything is recorded: a row goes once a second copy of the ledger that was WRITTEN names
    /// the same pid, start time and boot for the agent (`copy_names`, t-15661: never what the ledger holds in memory only), or once
    /// its process is gone (`alive`); one the supervisor still runs and no written copy names yet (its scope's helper not yet the
    /// agent's program, or a copy that a full disk refused) stays.
    pub fn settle(
        &self,
        copy_names: impl Fn(&str, &ProcessIdentity) -> bool,
        running: &[(AgentId, u32)],
        alive: impl Fn(&ProcessIdentity) -> bool,
    ) {
        let mut s = self.state();
        if s.rows.is_empty() {
            return;
        }
        let before = s.rows.len();
        s.rows.retain(|r| {
            if copy_names(&r.agent, &r.process) {
                return false;
            }
            running
                .iter()
                .any(|(agent, pid)| agent.as_str() == r.agent && *pid == r.process.pid)
                || alive(&r.process)
        });
        if s.rows.len() != before {
            self.shared.changed(s);
        }
    }

    /// t-6472 (F2694): `rows` [`reconcile`] could not handle (their process still runs), kept for the next start (at most
    /// [`MAX_ROWS`], the newest kept) beside any noted since. As in [`Self::note`], only a row of the same process replaces one.
    pub fn keep(&self, left: Vec<Spawned>) {
        if left.is_empty() {
            return;
        }
        let mut s = self.state();
        let mut all = left;
        all.retain(|l| {
            !s.rows
                .iter()
                .any(|r| r.agent == l.agent && same_process(&r.process, &l.process))
        });
        all.append(&mut s.rows);
        while all.len() > MAX_ROWS {
            all.remove(0);
        }
        s.rows = all;
        self.shared.changed(s);
    }

    /// Every row, the record emptied (the next start's [`reconcile`]; what it could not handle is put back with [`Self::keep`]).
    pub fn take_all(&self) -> Vec<Spawned> {
        let mut s = self.state();
        let all = std::mem::take(&mut s.rows);
        if !all.is_empty() {
            self.shared.changed(s);
        }
        all
    }
}

impl Drop for SpawnRecord {
    /// Stops the writer once it has written what is left.
    fn drop(&mut self) {
        self.state().stop = true;
        self.shared.cv.notify_all();
        if let Some(writer) = self.writer.take() {
            let _ = writer.join();
        }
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
                "machine_boot": r.machine_boot,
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
                machine_boot: text(v, "machine_boot"),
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

/// Whether the process `recorded` names runs now ([`same_process`]): as it is now, `None` once it is surely gone (its number has no
/// process, or another one), an error when the system does not say, as [`crate::ledger::Entry::process_gone`] judges it.
pub(crate) fn runs_as(
    recorded: &ProcessIdentity,
    identity: &impl Fn(u32) -> io::Result<ProcessIdentity>,
) -> io::Result<Option<ProcessIdentity>> {
    match identity(recorded.pid) {
        Ok(now) => Ok(Some(now).filter(|now| same_process(recorded, now))),
        Err(e)
            if e.kind() == io::ErrorKind::NotFound
                || !agora_platform::process_exists(recorded.pid) =>
        {
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

/// Whether the process `recorded` names runs now, also under another name ([`runs_as`]); not when the system does not say.
pub(crate) fn still_runs(recorded: &ProcessIdentity) -> bool {
    matches!(
        runs_as(recorded, &agora_platform::process_identity),
        Ok(Some(_))
    )
}

/// How often [`end_as_it_is`] tries to end one process whose name changes under it.
const END_TRIES: usize = 3;

/// What came of [`end_as_it_is`].
pub(crate) enum Ending {
    /// It was ended.
    Ended,
    /// It is surely gone.
    Gone,
    /// It still runs, or may: as it was last seen.
    Runs(ProcessIdentity),
}

/// Ends the process `now`, whose identity was read just before. `end` ends only the very process it is given, its name too. A launcher
/// that hands over to the agent's program between the look and the end has another name by then: the end is refused, so the process is
/// looked at again and ended as what it is now.
pub(crate) fn end_as_it_is(
    mut now: ProcessIdentity,
    identity: &impl Fn(u32) -> io::Result<ProcessIdentity>,
    end: &impl Fn(&ProcessIdentity) -> io::Result<bool>,
) -> Ending {
    for _ in 0..END_TRIES {
        if end(&now).unwrap_or(false) {
            return Ending::Ended;
        }
        match runs_as(&now, identity) {
            Ok(None) => return Ending::Gone,
            Ok(Some(again)) if again.name != now.name => now = again,
            Ok(Some(_)) | Err(_) => break,
        }
    }
    Ending::Runs(now)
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
    /// t-10842: ended, a terminal sign-in's (`signin-agent-N`): no node shows it any more, and it is never an agent's process.
    EndedSignIn,
}

/// t-6465: at a node's start, after the holder's agents were taken up: each recorded process that still runs (matched by
/// [`same_process`]) and whose agent the node does not run again (`taken_up`) is the interrupted agent's (written to the ledger as its
/// process, with the time before its spawn) or is ended (`end`, only that very process): its agent was ended or forgotten, or runs as
/// another process. A process that is surely gone is let go. Returns what was done with each that ran, and (t-6472, F2694) the rows
/// whose process still runs, or may, but could not be handled now (the ledger not written, the end refused, its identity not to be
/// read), for the next start.
pub fn reconcile(
    rows: Vec<Spawned>,
    ledger: &crate::ledger::Ledger,
    taken_up: &[&str],
    identity: impl Fn(u32) -> io::Result<ProcessIdentity>,
    end: impl Fn(&ProcessIdentity) -> io::Result<bool>,
    now_ms: u64,
) -> (Vec<(String, Reconciled)>, Vec<Spawned>) {
    reconcile_with_boot(
        rows,
        ledger,
        taken_up,
        identity,
        end,
        now_ms,
        current_boot_id(),
    )
}

fn reconcile_with_boot(
    rows: Vec<Spawned>,
    ledger: &crate::ledger::Ledger,
    taken_up: &[&str],
    identity: impl Fn(u32) -> io::Result<ProcessIdentity>,
    end: impl Fn(&ProcessIdentity) -> io::Result<bool>,
    now_ms: u64,
    current_boot: Option<&str>,
) -> (Vec<(String, Reconciled)>, Vec<Spawned>) {
    let mut done = Vec::new();
    let mut left = Vec::new();
    for row in rows {
        if taken_up.contains(&row.agent.as_str()) {
            continue;
        }
        let now = match runs_as(&row.process, &identity) {
            Ok(Some(now)) => now,
            Ok(None) => continue,
            Err(_) => {
                if let (Some(then), Some(now)) = (row.machine_boot.as_deref(), current_boot) {
                    if agora_platform::restarted_since(then, now) {
                        continue;
                    }
                }
                left.push(row);
                continue;
            }
        };
        let outcome = match ledger.get(&row.agent) {
            _ if crate::supervisor::is_sign_in_terminal_id(&row.agent) => Reconciled::EndedSignIn,
            None => Reconciled::EndedForgotten,
            Some(e) if !e.interrupted() => Reconciled::EndedStopped,
            Some(e) => match e.process() {
                Some(p) if p.pid == now.pid && p.started == now.started => continue,
                // Never by its name: the process the ledger holds may have handed over since, too.
                Some(p) => match runs_as(&p, &identity) {
                    Ok(Some(_)) => Reconciled::EndedDuplicate,
                    Ok(None) => Reconciled::Adopted,
                    Err(_) => {
                        left.push(row);
                        continue;
                    }
                },
                None => Reconciled::Adopted,
            },
        };
        // Kept as it was last seen, so the tick's look ([`SpawnRecord::settle`]) still finds it.
        let kept = if outcome == Reconciled::Adopted {
            if ledger.set_process(&row.agent, Some(now.clone()), row.before_ms, now_ms) {
                None
            } else {
                match runs_as(&now, &identity) {
                    Ok(None) => continue,
                    Ok(Some(now)) => Some(now),
                    Err(_) => Some(now),
                }
            }
        } else {
            match end_as_it_is(now, &identity, &end) {
                Ending::Ended => None,
                Ending::Gone => continue,
                Ending::Runs(now) => Some(now),
            }
        };
        match kept {
            None => done.push((row.agent, outcome)),
            Some(process) => left.push(Spawned { process, ..row }),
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

    /// What a written second copy names, as [`SpawnRecord::settle`] asks it (t-15661), from a map of agent to process.
    fn named(
        copy: &std::collections::HashMap<String, ProcessIdentity>,
    ) -> impl Fn(&str, &ProcessIdentity) -> bool + '_ {
        |agent, p| copy.get(agent).is_some_and(|q| same_process(p, q))
    }

    fn proc(pid: u32, name: &str) -> ProcessIdentity {
        ProcessIdentity {
            pid,
            group: pid,
            started: 1000 + u64::from(pid),
            boot: "b".into(),
            name: name.into(),
        }
    }

    /// F518980: a process that ended and that nobody has collected yet runs no more, so Stop of an agent that outlived the node clears
    /// it instead of answering with an internal error.
    #[cfg(unix)]
    #[test]
    fn an_ended_process_nobody_collected_yet_runs_no_more() {
        let mut child = std::process::Command::new("sleep")
            .arg("60")
            .spawn()
            .unwrap();
        let was = agora_platform::process_identity(child.id()).unwrap();
        child.kill().unwrap();
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while agora_platform::process_still_running(&was) && std::time::Instant::now() < end {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let said = runs_as(&was, &agora_platform::process_identity).map_err(|e| e.to_string());
        child.wait().unwrap();
        assert_eq!(said, Ok(None));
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
            2,
        );
        let status = child.wait().unwrap();
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(done, [("agent-1".to_string(), Reconciled::EndedForgotten)]);
        assert!(left.is_empty());
        assert!(!status.success(), "ended by the node");
    }

    /// t-6714: a row is judged by its process identity (pid, start time, boot), never its pid alone: a pid that now belongs to another
    /// process (it started later) is never ended, and its row is let go.
    #[test]
    fn a_row_whose_pid_now_belongs_to_another_process_is_never_ended() {
        let d = std::env::temp_dir().join(format!("agora-spawned-reuse-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let ledger = crate::ledger::Ledger::open(&d, 1).unwrap();
        let row = Spawned {
            agent: "agent-1".into(),
            process: proc(77, "fake"),
            before_ms: 1,
            machine_boot: None,
        };
        let mut later = proc(77, "someone-elses");
        later.started += 1;
        let (done, left) = reconcile(
            vec![row],
            &ledger,
            &[],
            |_| Ok(later.clone()),
            |_| panic!("a process that is not the recorded one is never ended"),
            2,
        );
        let _ = std::fs::remove_dir_all(&d);
        assert!(done.is_empty() && left.is_empty());
    }

    /// A scratch ledger that holds `agents` interrupted.
    fn interrupted(tag: &str, agents: &[&str]) -> (PathBuf, crate::ledger::Ledger) {
        let d = std::env::temp_dir().join(format!("agora-spawned-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let ledger = crate::ledger::Ledger::open(&d, 1).unwrap();
        for a in agents {
            started(&ledger, a);
        }
        drop(ledger);
        let ledger = crate::ledger::Ledger::open(&d, 3).unwrap();
        (d, ledger)
    }

    fn row(agent: &str, process: ProcessIdentity) -> Spawned {
        Spawned {
            agent: agent.into(),
            process,
            before_ms: 5,
            machine_boot: None,
        }
    }

    /// The process with pid 11 has the next of `names` at each look (the last one from then on), and is ended, as
    /// [`agora_platform::kill_process_if_same`] does it, only under the name it has at that moment.
    fn end_of_a_process_named(names: &[&str]) -> (Vec<(String, Reconciled)>, Vec<Spawned>, usize) {
        let (d, ledger) = interrupted(&format!("handover-{}", names.join("-")), &[]);
        let at = std::cell::Cell::new(0);
        let name = || names[at.get().min(names.len() - 1)];
        let asked = std::cell::Cell::new(0);
        let (done, left) = reconcile(
            vec![row("agent-1", proc(11, names[0]))],
            &ledger,
            &[],
            |pid| {
                let now = proc(pid, name());
                at.set(at.get() + 1);
                Ok(now)
            },
            |p| {
                asked.set(asked.get() + 1);
                Ok(p.name == name())
            },
            9,
        );
        let _ = std::fs::remove_dir_all(&d);
        (done, left, asked.get())
    }

    /// Seen once under load: a launcher handed over between the look and the end, the end was refused under the old name, and the row
    /// went although the process ran on.
    #[test]
    fn a_process_that_hands_over_between_the_look_and_the_end_is_ended_as_what_it_is_now() {
        let ended = [("agent-1".to_string(), Reconciled::EndedForgotten)];
        for (names, asked) in [
            (&["sh"][..], 1),
            (&["systemd-run", "agent"], 2),
            (&["systemd-run", "env", "agent"], 3),
        ] {
            let (done, left, times) = end_of_a_process_named(names);
            assert_eq!(done, ended, "{names:?}");
            assert!(left.is_empty());
            assert_eq!(times, asked, "{names:?}");
        }
        // One that never keeps a name is not chased for ever: it waits for the next start, never let go.
        let (done, left, times) = end_of_a_process_named(&["a", "b", "c", "d", "e"]);
        assert!(done.is_empty());
        assert_eq!(left, [row("agent-1", proc(11, "d"))]);
        assert_eq!(times, END_TRIES);
    }

    /// The process the ledger holds may have handed over since it was written: it still runs, so another one of the agent is a duplicate
    /// and never takes its place in the ledger.
    #[test]
    fn a_ledger_process_under_another_name_now_still_makes_the_other_one_a_duplicate() {
        let (d, ledger) = interrupted("ledger-handover", &["agent-1"]);
        ledger.set_process("agent-1", Some(proc(33, "systemd-run")), 1, 2);
        let ended = RefCell::new(Vec::new());
        let (done, left) = reconcile(
            vec![row("agent-1", proc(34, "agent"))],
            &ledger,
            &[],
            |pid| Ok(proc(pid, "agent")),
            |p| {
                ended.borrow_mut().push(p.pid);
                Ok(true)
            },
            9,
        );
        let held = ledger.get("agent-1").unwrap().process().unwrap().pid;
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(done, [("agent-1".to_string(), Reconciled::EndedDuplicate)]);
        assert!(left.is_empty());
        assert_eq!(*ended.borrow(), [34]);
        assert_eq!(held, 33);
    }

    /// t-14062 / t-15640: an unreadable row from a surely earlier boot is dropped; same boot, unknown boot, or a readable row whose
    /// ledger process is unreadable all stay.
    #[test]
    fn an_unreadable_row_from_an_earlier_boot_is_dropped() {
        let (d, ledger) = interrupted("unreadable-reboot", &["ledger-unreadable"]);
        let own = std::process::id();
        ledger.set_process("ledger-unreadable", Some(proc(own, "agent")), 1, 2);
        let make = |agent: &str, pid: u32, boot: Option<&str>| Spawned {
            agent: agent.into(),
            process: proc(pid, "agent"),
            before_ms: 5,
            machine_boot: boot.map(str::to_string),
        };
        let rows = vec![
            make("from-old-boot", own, Some("windows:41")),
            make("same-boot", own, Some("windows:42")),
            make("no-boot", own, None),
            make("ledger-unreadable", own + 1, Some("windows:41")),
        ];
        let (done, left) = reconcile_with_boot(
            rows,
            &ledger,
            &[],
            |pid| {
                if pid == own {
                    Err(io::Error::other("access denied"))
                } else {
                    Ok(proc(pid, "agent"))
                }
            },
            |_| panic!("nothing is ended"),
            9,
            Some("windows:42"),
        );
        let _ = std::fs::remove_dir_all(&d);
        assert!(done.is_empty());
        let kept: Vec<&str> = left.iter().map(|r| r.agent.as_str()).collect();
        assert_eq!(kept, ["same-boot", "no-boot", "ledger-unreadable"]);
        // Old-format JSON without machine_boot decodes cleanly as None.
        let legacy_json = r#"[{"agent":"a","pid":12,"group":12,"started":99,"boot":"b","name":"n","before_ms":1}]"#;
        let decoded = decode(legacy_json.as_bytes()).unwrap();
        assert_eq!(decoded.len(), 1);
        assert_eq!(decoded[0].machine_boot, None);
        // New-format JSON with machine_boot still has every field an older reader reads.
        let encoded = encode(&[make(
            "a",
            12,
            Some("linux:0b1f3c52-9f0e-4c55-8d2a-3e6f0a7c1d11"),
        )]);
        let val: Value = serde_json::from_str(&encoded).unwrap();
        let obj = &val.as_array().unwrap()[0];
        for key in [
            "agent",
            "pid",
            "group",
            "started",
            "boot",
            "name",
            "before_ms",
        ] {
            assert!(obj.get(key).is_some(), "missing legacy key {key}");
        }
    }

    /// Only a process that is surely gone lets its row go: one the system will not name now is neither ended nor forgotten, and no
    /// process is adopted while it is unknown whether the ledger's still runs.
    #[test]
    fn a_row_whose_process_cannot_be_looked_at_waits_for_the_next_start() {
        let (d, ledger) = interrupted("unreadable", &["agent-2"]);
        // A number that is taken: this process's own.
        let own = std::process::id();
        ledger.set_process("agent-2", Some(proc(own, "agent")), 1, 2);
        let rows = vec![
            row("agent-1", proc(own, "agent")),
            row("agent-2", proc(own + 1, "agent")),
            row("agent-3", proc(own + 2, "agent")),
        ];
        let (done, left) = reconcile(
            rows.clone(),
            &ledger,
            &[],
            |pid| match pid {
                p if p == own => Err(io::Error::other("too many open files")),
                p if p == own + 2 => Err(io::Error::from(io::ErrorKind::NotFound)),
                _ => Ok(proc(pid, "agent")),
            },
            |_| panic!("nothing is ended"),
            9,
        );
        let _ = std::fs::remove_dir_all(&d);
        assert!(done.is_empty());
        assert_eq!(left, rows[..2]);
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
            2,
        );
        assert!(done.is_empty());
        assert_eq!(left.len(), 1);
        record.keep(left);
        // The tick keeps it (it still runs), and the next start finds it and ends it.
        record.settle(
            |_: &str, _: &ProcessIdentity| false,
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
        r.flush();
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
        // The agent's earlier process stays beside its later one until the tick lets it go (t-6714).
        assert_eq!(rows.len(), 3);
        assert_eq!(
            (
                rows[2].agent.as_str(),
                rows[2].process.pid,
                rows[2].before_ms
            ),
            ("agent-1", 4444, 9)
        );
        again.flush();
        assert!(SpawnRecord::open(&d).is_empty(), "emptied on disk too");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// t-10692: a note is made in memory and written by the record's writer; the thread that noted it waits for that write
    /// ([`flush_noted`], where a start is answered), any other thread does not, and the record's drop writes what is still waiting.
    #[test]
    fn a_note_is_written_by_the_writer_and_only_its_own_thread_waits_for_it() {
        let d = std::env::temp_dir().join(format!("agora-spawned-wait-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let on_disk = |d: &Path| -> Vec<u32> {
            agora_platform::read_small_regular_file_no_follow(&d.join(SPAWNED_FILE), MAX_FILE_BYTES)
                .ok()
                .and_then(|b| decode(&b))
                .unwrap_or_default()
                .iter()
                .map(|r| r.process.pid)
                .collect()
        };
        let r = Arc::new(SpawnRecord::open(&d));
        r.hold_writes(true);
        let (tx, rx) = std::sync::mpsc::channel();
        let noting = {
            let r = Arc::clone(&r);
            std::thread::spawn(move || {
                r.note(&AgentId::new("agent-1"), proc(4242, "fake"), 7);
                tx.send("noted").unwrap();
                flush_noted();
                tx.send("written").unwrap();
            })
        };
        assert_eq!(
            rx.recv_timeout(std::time::Duration::from_secs(10)),
            Ok("noted"),
            "the note itself waits for no write"
        );
        assert_eq!(r.rows_now().len(), 1, "in memory at once");
        // Another thread, which noted nothing (a command that started nothing), is not held by the waiting write.
        std::thread::spawn(flush_noted).join().unwrap();
        assert!(
            rx.recv_timeout(std::time::Duration::from_millis(300))
                .is_err(),
            "the noting thread waits until its row is on disk"
        );
        assert!(on_disk(&d).is_empty());
        r.hold_writes(false);
        assert_eq!(
            rx.recv_timeout(std::time::Duration::from_secs(10)),
            Ok("written")
        );
        assert_eq!(on_disk(&d), [4242], "on disk once the wait is over");
        noting.join().unwrap();
        // Held again: what was noted since is written by the record's drop.
        r.hold_writes(true);
        r.note(&AgentId::new("agent-2"), proc(4343, "fake"), 8);
        assert_eq!(on_disk(&d), [4242]);
        drop(Arc::into_inner(r).expect("the only holder"));
        assert_eq!(on_disk(&d), [4242, 4343]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// t-10692: changes made while the writer writes are written together next, the latest rows winning; a flush waits for all.
    #[test]
    fn changes_made_during_a_write_are_written_together_the_latest_winning() {
        let d = std::env::temp_dir().join(format!("agora-spawned-many-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let r = SpawnRecord::open(&d);
        for i in 0..50u32 {
            r.note(
                &AgentId::new(format!("agent-{i}")),
                proc(100 + i, "fake"),
                1,
            );
        }
        let taken = r.take_all();
        assert_eq!(taken.len(), 50);
        r.note(&AgentId::new("agent-x"), proc(999, "fake"), 2);
        r.flush();
        let again = SpawnRecord::open(&d);
        let rows = again.rows_now();
        assert_eq!(rows.len(), 1, "{rows:?}");
        assert_eq!(rows[0].process.pid, 999);
        drop(again);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// t-6714 (1): what the spawn record's write costs, the part of a start made under the supervisor's lock by a terminal agent
    /// started in a folder and by a sign-in's terminal, by hand (`--ignored measure_a_note --nocapture`): one `note` against a record
    /// in a real folder, a few rows already in it; and (t-10976) a note with the wait for its write, what a start's answer waits for.
    #[test]
    #[ignore = "a measurement, run by hand"]
    fn measure_a_note_in_a_file_backed_record() {
        let d = std::env::temp_dir().join(format!("agora-spawned-measure-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let r = SpawnRecord::open(&d);
        for i in 0..5u32 {
            r.note(
                &AgentId::new(format!("agent-{i}")),
                proc(100 + i, "fake"),
                1,
            );
        }
        let n = 200u32;
        let mut each = Vec::new();
        for i in 0..n {
            let at = std::time::Instant::now();
            r.note(
                &AgentId::new("agent-9"),
                proc(1000, "fake"),
                2 + u64::from(i),
            );
            each.push(at.elapsed());
        }
        r.flush();
        each.sort();
        // t-10692: a note is made in memory; the write is the writer's, which the answer waits for unlocked.
        eprintln!(
            "note: median {:?}, p90 {:?}, max {:?} over {n}",
            each[each.len() / 2],
            each[each.len() * 9 / 10],
            each[each.len() - 1]
        );
        let mut written = Vec::new();
        for i in 0..n {
            let at = std::time::Instant::now();
            r.note(
                &AgentId::new("agent-9"),
                proc(1000, "fake"),
                1000 + u64::from(i),
            );
            flush_noted();
            written.push(at.elapsed());
        }
        written.sort();
        eprintln!(
            "note and its write: median {:?}, p90 {:?}, max {:?} over {n}",
            written[written.len() / 2],
            written[written.len() * 9 / 10],
            written[written.len() - 1]
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A left row stays beside its agent's newer process, and is one row with its own.
    #[test]
    fn a_left_row_stays_beside_its_agents_newer_process() {
        let r = SpawnRecord::in_memory();
        let a = AgentId::new("agent-1");
        r.note(&a, proc(10, "fake"), 1);
        let left = r.take_all();
        r.note(&a, proc(11, "fake"), 2);
        r.keep(left.clone());
        r.keep(left);
        let pids: Vec<_> = r.rows_now().iter().map(|s| s.process.pid).collect();
        assert_eq!(pids, [10, 11]);
    }

    /// t-6714: a process kept after a refused end stays when its agent starts again; the same pid noted again is one row; the tick lets
    /// the earlier one go once its process is gone.
    #[test]
    fn a_row_kept_after_a_refused_end_stays_when_its_agent_starts_again() {
        let r = SpawnRecord::in_memory();
        let a = AgentId::new("agent-1");
        r.note(&a, proc(10, "fake"), 1);
        let left = r.take_all();
        r.keep(left);
        r.note(&a, proc(11, "fake"), 2);
        let pids = |r: &SpawnRecord| {
            r.rows_now()
                .iter()
                .map(|s| s.process.pid)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            pids(&r),
            [10, 11],
            "the kept row is not dropped by the new start"
        );
        r.note(&a, proc(11, "fake"), 3);
        assert_eq!(pids(&r), [10, 11], "the same pid is one row");
        // The ledger holds the new process and the old one still runs: it stays (the next start's to end); once gone, the tick drops it.
        let recorded = [(a.as_str().to_string(), proc(11, "fake"))]
            .into_iter()
            .collect();
        r.settle(named(&recorded), &[], |p| p.pid == 10);
        assert_eq!(pids(&r), [10]);
        r.settle(named(&recorded), &[], |_| false);
        assert!(r.is_empty());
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
        let recorded = [(a.as_str().to_string(), proc(10, "agent-after-exec"))]
            .into_iter()
            .collect();
        // b runs under the supervisor, not recorded yet; c is no one's any more and still runs (a put-back's), then ends.
        r.settle(named(&recorded), &[(b.clone(), 20)], |_| true);
        let left: Vec<String> = r.take_all().into_iter().map(|s| s.agent).collect();
        assert_eq!(left, ["agent-2", "agent-3"]);
        r.note(&c, proc(30, "fake"), 1);
        r.settle(|_: &str, _: &ProcessIdentity| false, &[], |_| false);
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
                ..Default::default()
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
                machine_boot: None,
            },
            Spawned {
                agent: "agent-2".into(),
                process: proc(22, "fake"),
                before_ms: 5,
                machine_boot: None,
            },
            Spawned {
                agent: "agent-3".into(),
                process: proc(34, "fake"),
                before_ms: 5,
                machine_boot: None,
            },
            // Its pid was given to another process meanwhile (another start time): left alone.
            Spawned {
                agent: "agent-4".into(),
                process: proc(44, "fake"),
                before_ms: 5,
                machine_boot: None,
            },
            Spawned {
                agent: "agent-5".into(),
                process: proc(55, "fake"),
                before_ms: 5,
                machine_boot: None,
            },
            // Taken up from the holder: the node runs it again.
            Spawned {
                agent: "agent-6".into(),
                process: proc(66, "fake"),
                before_ms: 5,
                machine_boot: None,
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

    /// t-10842: a terminal sign-in's row (`signin-agent-N`) is ended as a sign-in's, never adopted for the agent it signs in, also when
    /// the ledger holds that agent interrupted with no process of its own running (where a row under the agent's own id is adopted).
    #[test]
    fn a_sign_ins_row_is_ended_never_adopted_for_its_agent() {
        let d = std::env::temp_dir().join(format!("agora-spawned-signin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let ledger = crate::ledger::Ledger::open(&d, 1).unwrap();
        started(&ledger, "agent-1");
        drop(ledger);
        let ledger = crate::ledger::Ledger::open(&d, 3).unwrap();
        let rows = vec![Spawned {
            agent: "signin-agent-1".into(),
            process: proc(12, "fake"),
            before_ms: 5,
            machine_boot: None,
        }];
        let ended = RefCell::new(Vec::new());
        let (done, left) = reconcile(
            rows,
            &ledger,
            &[],
            |pid| Ok(proc(pid, "fake")),
            |p| {
                ended.borrow_mut().push(p.pid);
                Ok(true)
            },
            9,
        );
        assert_eq!(
            done,
            [("signin-agent-1".to_string(), Reconciled::EndedSignIn)]
        );
        assert_eq!(*ended.borrow(), [12]);
        assert!(left.is_empty());
        assert_eq!(
            ledger.get("agent-1").unwrap().process(),
            None,
            "not adopted"
        );
        assert!(ledger.get("signin-agent-1").is_none());
        let _ = std::fs::remove_dir_all(&d);
        assert!(crate::supervisor::is_sign_in_terminal_id("signin-agent-1"));
        assert!(!crate::supervisor::is_sign_in_terminal_id("agent-1"));
        assert!(!crate::supervisor::is_sign_in_terminal_id("signin-"));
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
                machine_boot: None,
            },
            Spawned {
                agent: "b".into(),
                process: proc(41, "sh"),
                before_ms: 8,
                machine_boot: None,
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
