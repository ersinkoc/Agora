//! t-12337: the node loop's step for conversations an agent's own tool moved in place ([`crate::supervisor::MovedFact`]). Run after each
//! usage poll, outside the supervisor's lock but for the two short calls into it: the usage reader's facts (what its reads already
//! saw), less an interrupted agent's id from the session ledger, are checked and recorded by the supervisor; a recorded move whose file
//! is gone is dropped (looked at here, off the lock); each new move gets one audit line and the session ledger is written.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use agora_core::AgentId;

use crate::ledger::Ledger;
use crate::supervisor::Supervisor;
use crate::usage_files::UsageWatcher;

/// How often a move's file is looked for (agent-249's S1): a directory look per move, kept off the loop's own cadence.
pub const LOOK_EVERY_MS: u64 = 5_000;

/// Where the audit lines go (the node's data folder and the lock it shares with the hooks' verified switches), and when the files
/// of the moves were last looked for.
pub struct MoveAudit {
    pub data_dir: PathBuf,
    pub lock: Arc<Mutex<()>>,
    next_look_ms: Mutex<u64>,
}

impl MoveAudit {
    pub fn new(data_dir: PathBuf, lock: Arc<Mutex<()>>) -> Self {
        Self {
            data_dir,
            lock,
            next_look_ms: Mutex::new(0),
        }
    }
}

/// One step: returns the moves recorded now, `(agent, moved id, held id)`.
pub fn moved_tick(
    usage: &UsageWatcher,
    sup: &Mutex<Supervisor>,
    ledger: &Ledger,
    audit: &MoveAudit,
    now_ms: u64,
) -> Vec<(AgentId, String, String)> {
    let (looked, mut facts) = usage.moved_files();
    facts.retain(|f| !ledger.other_interrupted_session(f.agent.as_str(), &f.moved));
    // The files of the recorded moves and of the facts, looked for every [`LOOK_EVERY_MS`] (the reader lets a removed file go
    // itself). Gone only when proven gone: a look that cannot tell keeps the move.
    let look = {
        let mut next = audit.next_look_ms.lock().unwrap_or_else(|e| e.into_inner());
        let due = now_ms >= *next;
        if due {
            *next = now_ms.saturating_add(LOOK_EVERY_MS);
        }
        due
    };
    let gone: Vec<(AgentId, String)> = if look {
        let globs = sup
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .moved_globs(&facts);
        globs
            .into_iter()
            .filter(|(_, moved, glob)| crate::session_list::definitely_missing(glob, moved))
            .map(|(agent, moved, _)| (agent, moved))
            .collect()
    } else {
        Vec::new()
    };
    let noted = sup
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .note_moved_sessions(&looked, &facts, &gone);
    for (agent, moved) in &gone {
        if ledger
            .get(agent.as_str())
            .is_some_and(|e| e.moved_of_held() == Some(moved.as_str()))
        {
            ledger.set_moved(agent.as_str(), None, now_ms);
        }
    }
    for (agent, moved, held) in &noted {
        ledger.set_moved(agent.as_str(), Some((moved, held)), now_ms);
        let _ = audit_session_switch(&audit.data_dir, &audit.lock, agent, "moved", held);
    }
    noted
}

/// One line of `session-switches.log` (ids and the source word only, never a path or content): the held id before a switch the node
/// verified (`source`: the SessionStart source, or `moved` for a conversation the agent's own tool moved in place, t-12337). Kept under
/// 1 MiB, the older lines in `session-switches.log.1`.
pub fn audit_session_switch(
    data_dir: &Path,
    lock: &Mutex<()>,
    agent: &AgentId,
    source: &str,
    previous: &str,
) -> io::Result<()> {
    use std::io::Write;
    const MAX_BYTES: u64 = 1024 * 1024;
    let _audit = lock.lock().unwrap_or_else(|e| e.into_inner());
    let path = data_dir.join("session-switches.log");
    let line = serde_json::json!({
        "at_ms": crate::daemon::now_ms(),
        "agent_id": agent.as_str(),
        "source": source,
        "previous_session_id": previous,
    });
    let bytes = format!("{line}\n");
    let mut file = agora_platform::open_append_private(&path)?;
    if file.metadata()?.len().saturating_add(bytes.len() as u64) > MAX_BYTES {
        drop(file);
        let previous = data_dir.join("session-switches.log.1");
        agora_platform::rename_replace_durable(&path, &previous)?;
        file = agora_platform::open_append_private(&path)?;
    }
    file.write_all(bytes.as_bytes())?;
    file.sync_data()
}
