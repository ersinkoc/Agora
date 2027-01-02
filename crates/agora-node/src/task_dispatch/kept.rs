//! t-15701: the dispatches that have not reached their agents, kept on disk. A prompt that waits for its agent is in this process's memory
//! only, while its card is claimed on a board that outlives the node: without this file a node that starts again would leave the card
//! claimed for an agent that never heard of it.
//!
//! A row is written before the prompt begins to wait. A terminal agent's is taken off once the text and its Enter are written: a crash in
//! the milliseconds after them gives back a card that did go out. A structured agent's is taken off right before its queue sends the prompt: a
//! node killed in the tenth of a second between leaves that card claimed and not told. At the node's start each row left is given back at
//! that very claim. A give-back its board could not take yet keeps a row too, until it is taken.
//!
//! The file holds no prompt. A held shared paste waits if its queue mark cannot be cleared durably:
//! otherwise a restart could give the same work to a second agent after the first had begun.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};

use agora_core::AgentId;
use agora_protocol::v1::DispatchFailureReason;
use serde::{Deserialize, Serialize};

use super::{DispatchAnchor, Given, LeaderTag};
use crate::device_trust::{from_hex, hex};

const FILE: &str = "untyped-gives.json";

/// The most rows kept; the oldest goes first. A terminal agent has one, a structured agent as many as its queue takes.
const MAX_ROWS: usize = 256;

/// How often a flow gives one card again whose prompt a restart lost, before the card counts as given back.
const MAX_AGAIN: u8 = 3;

/// A larger file is not this node's.
const MAX_BYTES: u64 = 4 * 1024 * 1024;

/// Where a run on this node's own board made its give: enough to stand there again ([`agora_core::flow_run::RunState::undelivered`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct FlowStep {
    pub(crate) step: usize,
    /// What the give's note carried: the flow's text, a check's output.
    pub(crate) text: bool,
    pub(crate) tail: bool,
}

/// How often a flow (its hash in hex) gave a card again after a restart.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Again {
    flow: String,
    task: String,
    count: u8,
}

/// One give, by its claim.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Row {
    agent: String,
    /// The agent's run when the card was claimed (hex); empty when it is not known.
    run: String,
    task: String,
    shared: bool,
    project: String,
    /// The claim's revision on its board.
    revision: u64,
    /// What the claim replaced on this node's own board (hex), put back with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    previous: Option<String>,
    /// The project and the hash (hex) of the flow that gave it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    flow: Option<(String, String)>,
    /// Its step, on this node's own board.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    step: Option<FlowStep>,
    /// The board could not take the give-back, whose reason this is (`DispatchFailureReason`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    back: Option<i32>,
    /// t-18337: the digest (SHA-256, in hex) of the reference of a give whose claim got no answer, or is only asked for (t-19468), with no
    /// revision (0): the hub finds the claim by it. An older node gives such a row back at revision 0, which the hub refuses.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    digest: Option<String>,
    /// Only while the prompt cannot have reached its agent. Missing on older rows and on immediate pastes.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    queued: bool,
}

impl Row {
    /// `None` for a claim on a shared board that cannot be named: it has no release. A plain board of this node counts no claims, so its
    /// row has no project and no revision; it is released only while the agent still holds the card.
    fn of(given: &Given, run: Option<[u8; 16]>) -> Option<Self> {
        let anchor = given.anchor.as_ref();
        if given.shared && anchor.is_none() {
            return None;
        }
        let flow = given.leader.as_ref();
        Some(Self {
            agent: given.agent.as_str().to_owned(),
            run: run.map(|r| hex(&r)).unwrap_or_default(),
            task: given.task_id.clone(),
            shared: given.shared,
            project: anchor.map(|a| a.project.clone()).unwrap_or_default(),
            revision: anchor.map_or(0, |a| a.revision),
            previous: anchor.and_then(|a| a.previous.as_deref()).map(hex),
            flow: flow.and_then(|t| Some((t.project.clone(), hex(&t.flow?)))),
            step: None,
            back: None,
            digest: None,
            queued: false,
        })
    }

    /// The same claim.
    fn is(&self, other: &Self) -> bool {
        self.agent == other.agent
            && self.task == other.task
            && self.shared == other.shared
            && self.project == other.project
            && self.revision == other.revision
            && self.digest == other.digest
    }

    /// The digest that names a claim without an answer.
    pub(crate) fn digest(&self) -> Option<&str> {
        self.digest.as_deref()
    }

    /// Whether it still waited for its agent's run `now` when it was written, or the agent does not run (`None`). A row of another run
    /// is not this one's: the run the card was claimed for is over, and its claim with it.
    pub(crate) fn stands_for(&self, now: Option<[u8; 16]>) -> bool {
        self.back.is_some() || now.is_none_or(|run| self.run == hex(&run))
    }

    /// The step a flow's run gave it at, on this node's own board; `None` for a give-back that was already made for another reason.
    pub(crate) fn step(&self) -> Option<&FlowStep> {
        self.step.as_ref().filter(|_| self.back.is_none())
    }

    /// Whether its prompt still waited, as against a give-back its board could not take.
    pub(crate) fn waited(&self) -> bool {
        self.back.is_none()
    }

    fn agent(&self) -> AgentId {
        AgentId::new(self.agent.clone())
    }

    /// What is given back, and why.
    pub(crate) fn given(&self) -> (Given, DispatchFailureReason) {
        let leader = self.flow.as_ref().and_then(|(project, sha256)| {
            Some(LeaderTag {
                with_skips: false,
                flow_ends: 0,
                project: project.clone(),
                grant_version: 0,
                expires_at_ms: 0,
                flow: Some(from_hex(sha256)?.try_into().ok()?),
                run: None,
            })
        });
        let given = Given {
            agent: self.agent(),
            task_id: self.task.clone(),
            shared: self.shared,
            anchor: (!self.project.is_empty()).then(|| DispatchAnchor {
                project: self.project.clone(),
                revision: self.revision,
                previous: self.previous.as_deref().and_then(from_hex),
            }),
            leader,
        };
        let reason = if self.shared && self.waited() && self.queued {
            Some(DispatchFailureReason::NotDelivered)
        } else {
            self.back.and_then(|r| r.try_into().ok())
        };
        (given, reason.unwrap_or_default())
    }
}

/// t-18749: an agent in whose box a task's text stands with what someone typed behind it, and no Enter ([`super::PasteOutcome::HeldBack`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Left {
    agent: String,
    /// The agent's run (hex); empty when it is not known.
    run: String,
}

#[derive(Serialize, Deserialize, Default)]
struct File {
    gives: Vec<Row>,
    /// A node before t-18749 reads past it, and drops it at its next write.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    left: Vec<Left>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    again: Vec<Again>,
}

/// See the module's head. Without [`Self::open`] nothing is written.
#[derive(Default)]
pub(crate) struct Kept {
    file: OnceLock<PathBuf>,
    rows: Mutex<File>,
    /// A tag cleared for this tick can still be caught by a cancel before it leaves
    /// the queue. Serialize that decision with the send check, never with the send.
    pub(crate) sending: Mutex<std::collections::BTreeMap<(AgentId, u64), Row>>,
    /// The step of the last give a flow's run made here, by its card and claim, until its row is written.
    gave: Mutex<Option<(String, u64, FlowStep)>>,
    /// A disk that takes no write.
    #[cfg(test)]
    pub(crate) full: std::sync::atomic::AtomicBool,
}

impl Kept {
    fn rows(&self) -> MutexGuard<'_, File> {
        self.rows.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The node's start: keeps the file in `data` from here on and returns the rows the last run left. They stay until each is settled.
    pub(crate) fn open(&self, data: &Path) -> Vec<Row> {
        let path = data.join(FILE);
        let left = match read(&path) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => File::default(),
            Err(e) => {
                crate::log_line!(
                    "{}: not read ({e}); a card given to a busy agent before this start may stay claimed",
                    path.display()
                );
                File::default()
            }
        };
        let _ = self.file.set(path);
        let mut rows = self.rows();
        rows.gives.extend(left.gives.iter().cloned());
        rows.again = left.again;
        rows.left = left.left;
        left.gives
    }

    /// t-18749: the text of `given` stands in its agent's box with someone's letters behind it. Said before its row is settled, which
    /// names the run. Kept in memory also without a file.
    pub(crate) fn left_in_box(&self, given: &Given) {
        let row = Row::of(given, None);
        let mut rows = self.rows();
        let run = row.and_then(|row| Some(rows.gives.iter().find(|r| r.is(&row))?.run.clone()));
        let agent = given.agent.as_str().to_owned();
        rows.left.retain(|l| l.agent != agent);
        if rows.left.len() >= MAX_ROWS {
            rows.left.remove(0);
        }
        rows.left.push(Left {
            agent,
            run: run.unwrap_or_default(),
        });
        if let Some(file) = self.file.get() {
            self.write(file, &rows);
        }
    }

    /// The agents [`Self::left_in_box`] was said of, each with whether it may still be its run `now` gives.
    pub(crate) fn boxes_left(
        &self,
        now: impl Fn(&AgentId) -> Option<[u8; 16]>,
    ) -> Vec<(AgentId, bool)> {
        let left = self.rows().left.clone();
        left.into_iter()
            .map(|l| {
                let agent = AgentId::new(l.agent);
                let same = now(&agent).is_some_and(|run| l.run.is_empty() || l.run == hex(&run));
                (agent, same)
            })
            .collect()
    }

    /// The box of `agent` let that text go, or the agent's run is over.
    pub(crate) fn box_let_go(&self, agent: &AgentId) {
        let mut rows = self.rows();
        let before = rows.left.len();
        rows.left.retain(|l| l.agent != agent.as_str());
        if rows.left.len() != before {
            if let Some(file) = self.file.get() {
                self.write(file, &rows);
            }
        }
    }

    /// A flow's run on this node's own board claimed `task` at `revision`, at `step`.
    pub(crate) fn gave(&self, task: &str, revision: u64, step: FlowStep) {
        *self.gave.lock().unwrap_or_else(|e| e.into_inner()) =
            Some((task.to_owned(), revision, step));
    }

    /// Counts one more give-again of `task` by `flow`; `false` when it had its [`MAX_AGAIN`], or the count cannot be kept.
    pub(crate) fn once_more(&self, flow: &[u8; 32], task: &str) -> bool {
        let Some(path) = self.file.get() else {
            return false;
        };
        let flow = hex(flow);
        let mut file = self.rows();
        let before = file.again.clone();
        match file
            .again
            .iter_mut()
            .find(|a| a.flow == flow && a.task == task)
        {
            Some(a) if a.count >= MAX_AGAIN => return false,
            Some(a) => a.count += 1,
            None => {
                if file.again.len() >= MAX_ROWS {
                    file.again.remove(0);
                }
                file.again.push(Again {
                    flow,
                    task: task.to_owned(),
                    count: 1,
                });
            }
        }
        let written = self.write(path, &file);
        if !written {
            file.again = before;
        }
        written
    }

    /// Forgets the counts of the cards `in_hand` says no run of that flow (its hash in hex) has in hand.
    pub(crate) fn forget_counts(&self, in_hand: impl Fn(&str, &str) -> bool) {
        let Some(path) = self.file.get() else {
            return;
        };
        let mut file = self.rows();
        let before = file.again.len();
        file.again.retain(|a| in_hand(&a.flow, &a.task));
        if file.again.len() != before {
            self.write(path, &file);
        }
    }

    /// The prompt of `given`, claimed for the agent's run `run`, is about to wait for it.
    pub(crate) fn waits(&self, given: &Given, run: Option<[u8; 16]>) {
        self.remember(given, run, true);
    }

    /// The prompt may leave immediately. A restart cannot prove that it never went out.
    pub(crate) fn unmarked(&self, given: &Given, run: Option<[u8; 16]>) {
        self.remember(given, run, false);
    }

    fn remember(&self, given: &Given, run: Option<[u8; 16]>, queued: bool) {
        self.put(self.row(given, run, queued));
    }

    fn row(&self, given: &Given, run: Option<[u8; 16]>, queued: bool) -> Option<Row> {
        Row::of(given, run).map(|mut row| {
            row.queued = queued && row.shared;
            let mut gave = self.gave.lock().unwrap_or_else(|e| e.into_inner());
            let this = |g: &mut (String, u64, FlowStep)| g.0 == row.task && g.1 == row.revision;
            if !row.shared {
                row.step = gave.take_if(this).map(|g| g.2);
            }
            row
        })
    }

    /// A structured prompt starts unmarked. Only the round that has put a live tag on hold
    /// may mark its existing row. Never recreate a cancelled row or replace a refusal.
    pub(crate) fn held_by_adapter(&self, given: &Given) {
        let (Some(path), Some(row)) = (self.file.get(), Row::of(given, None)) else {
            return;
        };
        let mut file = self.rows();
        let Some(r) = file
            .gives
            .iter_mut()
            .find(|r| r.is(&row) && r.shared && r.waited() && !r.queued)
        else {
            return;
        };
        r.queued = true;
        self.write(path, &file);
    }

    /// Clear the evidence before handing a held prompt to the agent. On a failed write the
    /// caller keeps holding it, and the next tick tries again. No supervisor or dispatch lock here.
    pub(crate) fn before_send(&self, given: &Given) -> bool {
        let (Some(path), Some(row)) = (self.file.get(), Row::of(given, None)) else {
            return true;
        };
        let mut file = self.rows();
        let Some(i) = file.gives.iter().position(|r| r.is(&row) && r.queued) else {
            return true;
        };
        file.gives[i].queued = false;
        if self.write(path, &file) {
            return true;
        }
        file.gives[i].queued = true;
        false
    }

    /// Keep the exact run and local flow step until the adapter takes the tag.
    pub(crate) fn for_cancel(&self, given: &Given) -> Option<Row> {
        let row = Row::of(given, None)?;
        self.rows()
            .gives
            .iter()
            .find(|r| r.is(&row) && r.waited())
            .cloned()
    }

    /// The adapter still has this tag and may not send it until the next check.
    pub(crate) fn held_again(&self, mut row: Row) {
        row.queued = row.shared;
        self.put(Some(row));
    }

    /// The board could not take the give-back of `given` yet.
    pub(crate) fn not_taken(&self, given: &Given, reason: DispatchFailureReason) {
        self.not_taken_with_flow(given, reason, None);
    }

    /// A failed local release must keep the dropped give's flow for the history retry, too.
    pub(crate) fn not_taken_with_flow(
        &self,
        given: &Given,
        reason: DispatchFailureReason,
        dropped_flow: Option<[u8; 32]>,
    ) {
        let row = Row::of(given, None).map(|mut row| {
            if let Some(flow) = dropped_flow {
                row.flow = Some((row.project.clone(), hex(&flow)));
            }
            row.back = Some(reason as i32);
            row
        });
        self.put(row);
    }

    /// t-18337: the claim of `given`, whose reference has `digest`, got no answer, and nothing was typed.
    pub(crate) fn unanswered(&self, given: &Given, digest: &str) {
        self.put(Self::asked(given, digest));
    }

    /// The hub answered for good about that claim.
    pub(crate) fn unanswered_settled(&self, given: &Given, digest: &str) {
        self.take_off(Self::asked(given, digest));
    }

    /// t-19468: the claim of `given`, whose reference has `digest`, is about to be asked for: should this node end before it hears the
    /// answer and hands the row over ([`Self::handed_over`]), its next start gives the claim back. `false` when no such row is on the
    /// disk: then nothing holds the prompt back either, as a full disk must not stop every give.
    pub(crate) fn asking(&self, given: &Given, digest: &str) -> bool {
        let (Some(path), Some(row)) = (self.file.get(), Self::asked(given, digest)) else {
            return false;
        };
        let mut file = self.rows();
        // It takes no other row's place: what those keep is known, this only may be.
        if file.gives.len() >= MAX_ROWS {
            return false;
        }
        file.gives.push(row.clone());
        // A write that failed may have put the new file in place first. What cannot be read was in its place before and took no row.
        if self.write(path, &file) || names(path, &row) == Some(true) {
            return true;
        }
        file.gives.retain(|r| !r.is(&row));
        false
    }

    /// The answer to that claim is here. In one write its row goes and `now`'s comes, whose prompt waits (`queued`) or may leave: no prompt
    /// leaves while the claim's row is on the disk, or the next start would give away again what its agent works on. `false`: it still is.
    pub(crate) fn handed_over(
        &self,
        (given, digest): (&Given, &str),
        now: Option<(&Given, Option<[u8; 16]>, bool)>,
    ) -> bool {
        let (Some(path), Some(row)) = (self.file.get(), Self::asked(given, digest)) else {
            return true;
        };
        let mut file = self.rows();
        let Some(at) = file.gives.iter().position(|r| r.is(&row)) else {
            return true;
        };
        let asked = file.gives.remove(at);
        let now = now.and_then(|(given, run, queued)| self.row(given, run, queued));
        let added = now.is_some();
        file.gives.extend(now);
        // Without the file the next start gives back too few, never one that is worked on (as in `take_off`).
        if self.write(path, &file) || names(path, &row) == Some(false) || gone(path) {
            return true;
        }
        if added {
            file.gives.pop();
        }
        file.gives.push(asked);
        false
    }

    fn asked(given: &Given, digest: &str) -> Option<Row> {
        Row::of(given, None).map(|mut row| {
            row.back = Some(DispatchFailureReason::Refused as i32);
            row.digest = Some(digest.to_owned());
            row
        })
    }

    fn write(&self, path: &Path, file: &File) -> bool {
        #[cfg(test)]
        if self.full.load(std::sync::atomic::Ordering::Relaxed) {
            return false;
        }
        write(path, file)
    }

    fn put(&self, row: Option<Row>) {
        let (Some(file), Some(row)) = (self.file.get(), row) else {
            return;
        };
        let mut rows = self.rows();
        // A give-back tried again keeps its first reason.
        let known = |r: &Row| *r == row || (r.is(&row) && r.back.is_some() && row.back.is_some());
        if rows.gives.iter().any(known) {
            return;
        }
        rows.gives.retain(|r| !r.is(&row));
        // An evicted mark may still be on disk if this write fails. Keep it in memory too,
        // so before_send cannot let that prompt through while the mark is still there, nor handed_over one whose claim's row is.
        let evicted = (rows.gives.len() >= MAX_ROWS).then(|| rows.gives.remove(0));
        rows.gives.push(row);
        if !self.write(file, &rows) {
            if let Some(old) = evicted.filter(|r| r.queued || r.digest.is_some()) {
                rows.gives.pop();
                rows.gives.insert(0, old);
            }
        }
    }

    /// Whether the prompt of `given` is known here as waiting.
    pub(crate) fn has(&self, given: &Given) -> bool {
        Row::of(given, None).is_some_and(|row| self.rows().gives.iter().any(|r| r.is(&row)))
    }

    /// Where a flow's run on this node's own board gave `given`, while its prompt waits, or right after its claim.
    pub(crate) fn step_of(&self, given: &Given) -> Option<FlowStep> {
        let row = Row::of(given, None)?;
        if let Some(kept) = self.rows().gives.iter().find(|r| r.is(&row)) {
            return kept.step().cloned();
        }
        let gave = self.gave.lock().unwrap_or_else(|e| e.into_inner());
        gave.as_ref()
            .filter(|(task, revision, _)| *task == row.task && *revision == row.revision)
            .map(|(.., step)| step.clone())
    }

    /// The prompt of `given` went out or goes out now, or its card is given back or no longer the agent's: nothing is left to do at a
    /// start.
    pub(crate) fn settled(&self, given: &Given) {
        self.take_off(Row::of(given, None));
    }

    fn take_off(&self, row: Option<Row>) {
        let (Some(file), Some(row)) = (self.file.get(), row) else {
            return;
        };
        let mut rows = self.rows();
        let before = rows.gives.len();
        rows.gives.retain(|r| !r.is(&row));
        if rows.gives.len() == before || self.write(file, &rows) {
            return;
        }
        // The file still names a card whose prompt goes out: without the file the next start gives back too few, never one that is
        // worked on. The give-backs that wait for their board and the counts of give-agains are not on disk either then. The next change
        // writes it whole again.
        gone(file);
    }
}

/// t-19468: a claim whose answer is here and whose row ([`Kept::asking`]) is still on the disk. Every way to a prompt goes through
/// [`Self::handed_over`]; on any other way out its end takes the row off.
pub(crate) struct Asked {
    dispatches: std::sync::Arc<super::Dispatches>,
    given: Given,
    digest: String,
    over: bool,
}

impl Asked {
    pub(crate) fn new(
        dispatches: std::sync::Arc<super::Dispatches>,
        given: Given,
        digest: String,
    ) -> Self {
        Self {
            dispatches,
            given,
            digest,
            over: false,
        }
    }

    /// See [`Kept::handed_over`]. A write to the disk: not for a caller that holds the supervisor's lock.
    pub(crate) fn handed_over(mut self, now: Option<(&Given, Option<[u8; 16]>, bool)>) -> bool {
        let kept = &self.dispatches.kept;
        // One that failed is tried once more at this value's end.
        self.over = kept.handed_over((&self.given, &self.digest), now);
        self.over
    }
}

impl Drop for Asked {
    fn drop(&mut self) {
        if !self.over {
            let kept = &self.dispatches.kept;
            kept.unanswered_settled(&self.given, &self.digest);
        }
    }
}

impl std::fmt::Debug for Asked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Asked({})", self.given.task_id)
    }
}

/// Whether the file names `row`, after a write that failed: it may have failed once the new file was in place. `None`: it cannot be read.
fn names(path: &Path, row: &Row) -> Option<bool> {
    match read(path) {
        Ok(file) => Some(file.gives.iter().any(|r| r.is(row))),
        Err(e) => (e.kind() == std::io::ErrorKind::NotFound).then_some(false),
    }
}

fn gone(path: &Path) -> bool {
    match std::fs::remove_file(path) {
        Ok(()) => true,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
        Err(e) => {
            crate::log_line!("{}: not removed ({e})", path.display());
            false
        }
    }
}

fn read(path: &Path) -> std::io::Result<File> {
    let len = std::fs::metadata(path)?.len();
    if len > MAX_BYTES {
        return Err(std::io::Error::other(format!("{len} bytes")));
    }
    let mut file: File = serde_json::from_slice(&std::fs::read(path)?)?;
    file.gives.truncate(MAX_ROWS);
    file.again.truncate(MAX_ROWS);
    file.left.truncate(MAX_ROWS);
    Ok(file)
}

fn write(path: &Path, file: &File) -> bool {
    let bytes = match serde_json::to_vec(file) {
        Ok(bytes) => bytes,
        Err(_) => return false,
    };
    match agora_platform::write_private_durable(path, &bytes) {
        Ok(()) => true,
        Err(e) => {
            crate::log_line!("{}: not written ({e})", path.display());
            false
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn given(task: &str, revision: u64) -> Given {
        Given {
            agent: AgentId::new("a"),
            task_id: task.into(),
            shared: true,
            anchor: Some(DispatchAnchor {
                project: "p".into(),
                revision,
                previous: Some(vec![0, 0xAB]),
            }),
            leader: None,
        }
    }

    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("agora-kept-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// What the next start would read.
    fn on_disk(dir: &Path) -> Vec<Row> {
        read(&dir.join(FILE)).map_or(Vec::new(), |f| f.gives)
    }

    /// t-19468: the row from before the hub was asked names the claim by its digest, and one write puts the prompt's own in its place.
    #[test]
    fn a_claims_row_is_replaced_in_one_write_before_its_prompt_goes() {
        let dir = dir("asking");
        let (asked, claimed) = (given("t-1", 0), given("t-1", 5));
        for queued in [None, Some(false), Some(true)] {
            let kept = Kept::default();
            kept.open(&dir);
            assert!(kept.asking(&asked, "d1"));
            let rows = on_disk(&dir);
            assert_eq!(rows.len(), 1, "{queued:?}");
            assert_eq!(rows[0].digest(), Some("d1"));
            assert!(kept.handed_over((&asked, "d1"), queued.map(|q| (&claimed, None, q))));
            let rows = on_disk(&dir);
            assert!(rows.iter().all(|r| r.digest().is_none()), "{queued:?}");
            assert_eq!(rows.len(), usize::from(queued.is_some()));
            assert_eq!(kept.has(&claimed), queued.is_some());
            assert!(rows.iter().all(|r| Some(r.queued) == queued));
            kept.settled(&claimed);
            assert!(on_disk(&dir).is_empty());
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// What a give waits for on this disk (each write is synced): before the question, and before the prompt.
    /// `AGORA_MEASURE_DIR=<folder on the disk> cargo test --release -p agora-node --lib -- --ignored --nocapture what_a_claims_row_costs`
    #[test]
    #[ignore = "a measurement"]
    fn what_a_claims_row_costs() {
        let on =
            std::env::var_os("AGORA_MEASURE_DIR").map_or_else(std::env::temp_dir, PathBuf::from);
        let dir = on.join(format!("agora-claims-row-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for others in [0, 20] {
            let kept = Kept::default();
            kept.open(&dir);
            for i in 0..others {
                kept.waits(&given(&format!("t-other-{i}"), 3), Some([1; 16]));
            }
            let (mut before, mut after) = (Vec::new(), Vec::new());
            for i in 0..200 {
                let digest = format!("{i:064}");
                let at = std::time::Instant::now();
                assert!(kept.asking(&given("t-1", 0), &digest));
                before.push(at.elapsed());
                let at = std::time::Instant::now();
                assert!(kept.handed_over((&given("t-1", 0), &digest), None));
                after.push(at.elapsed());
            }
            for (what, mut took) in [
                ("before the question", before),
                ("before the prompt", after),
            ] {
                took.sort();
                let (p50, p99, most) = (took[100], took[198], took[199]);
                println!("{others} other rows, {what}: p50 {p50:?}, p99 {p99:?}, longest {most:?}");
            }
            for i in 0..others {
                kept.settled(&given(&format!("t-other-{i}"), 3));
            }
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Any way out without a prompt takes the row off: nobody has to remember it.
    #[test]
    fn a_claims_row_goes_when_its_answer_leads_to_no_prompt() {
        let dir = dir("asked-dropped");
        let d = std::sync::Arc::new(super::super::Dispatches::default());
        d.kept.open(&dir);
        assert!(d.kept.asking(&given("t-1", 0), "d1"));
        drop(Asked::new(d.clone(), given("t-1", 0), "d1".into()));
        assert!(on_disk(&dir).is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A disk that takes nothing from the start: no row, also not in memory, and nothing holds the prompt back.
    #[test]
    fn a_disk_that_takes_no_row_holds_no_prompt_back() {
        let dir = dir("asking-full");
        let kept = Kept::default();
        kept.open(&dir);
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(!kept.asking(&given("t-1", 0), "d1"));
        assert!(kept.handed_over(
            (&given("t-1", 0), "d1"),
            Some((&given("t-1", 5), None, false))
        ));
        std::fs::create_dir_all(&dir).unwrap();
        kept.waits(&given("t-2", 3), None);
        assert_eq!(
            on_disk(&dir).len(),
            1,
            "the next good write brings no claim's row"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The row got to the disk and can be taken off in no way: the prompt must not go. Once it can, it goes.
    #[test]
    fn a_claims_row_that_stays_on_the_disk_holds_its_prompt_back() {
        let dir = dir("asked-stays");
        let kept = Kept::default();
        kept.open(&dir);
        assert!(kept.asking(&given("t-1", 0), "d1"));
        // A folder that is not empty in the file's place: it can be neither replaced nor removed, nor read.
        std::fs::remove_file(dir.join(FILE)).unwrap();
        std::fs::create_dir_all(dir.join(FILE).join("x")).unwrap();
        let over = || {
            kept.handed_over(
                (&given("t-1", 0), "d1"),
                Some((&given("t-1", 5), None, true)),
            )
        };
        assert!(!over());
        assert!(!kept.has(&given("t-1", 5)));
        std::fs::remove_dir_all(dir.join(FILE)).unwrap();
        assert!(over());
        assert!(kept.has(&given("t-1", 5)));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_new_queue_mark_does_not_hide_the_claim_from_the_previous_reader() {
        let dir = dir("older-reader");
        let task = given("t-1", 5);
        let mut row = serde_json::to_value(Row::of(&task, None).unwrap()).unwrap();
        row["queued"] = serde_json::json!(true);
        std::fs::write(
            dir.join(FILE),
            serde_json::json!({"gives": [row]}).to_string(),
        )
        .unwrap();
        let rows = Kept::default().open(&dir);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].given().0, task);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_unanswered_claim_is_known_after_a_restart_until_it_is_settled() {
        let dir = dir("unanswered");
        let (first, second) = ("03", "04");
        let task = given("t-1", 0);
        let kept = Kept::default();
        kept.open(&dir);
        kept.unanswered(&task, first);
        kept.unanswered(&task, second);
        kept.settled(&task);
        kept.unanswered_settled(&task, first);
        let rows = Kept::default().open(&dir);
        assert_eq!(rows.len(), 1, "the other claim's row");
        assert_eq!(rows[0].digest(), Some(second));
        assert!(rows[0].stands_for(Some([9; 16])), "whatever runs now");
        assert_eq!(rows[0].given().1, DispatchFailureReason::Refused);
        kept.unanswered_settled(&task, second);
        assert!(Kept::default().open(&dir).is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn not_delivered_is_only_for_a_shared_prompt_still_in_the_queue() {
        use DispatchFailureReason::{NotDelivered, Refused, Unspecified};
        let task = given("t-1", 5);
        let mut entry = serde_json::to_value(Row::of(&task, None).unwrap()).unwrap();
        entry.as_object_mut().unwrap().remove("queued");
        let cause =
            |e: &serde_json::Value| serde_json::from_value::<Row>(e.clone()).unwrap().given().1;
        assert_eq!(cause(&entry), Unspecified, "an older row");
        entry["queued"] = serde_json::json!(false);
        assert_eq!(
            cause(&entry),
            Unspecified,
            "a paste may already have started"
        );
        entry["queued"] = serde_json::json!(true);
        assert_eq!(cause(&entry), NotDelivered);
        entry["back"] = serde_json::json!(Refused as i32);
        assert_eq!(cause(&entry), Refused, "an earlier refusal stands");
    }

    #[test]
    fn not_delivered_must_be_cleared_on_disk_before_any_terminal_byte() {
        use crate::task_dispatch::{Dispatches, Held, Seen, Slot};
        use std::{
            sync::atomic::Ordering,
            time::{Duration, Instant},
        };
        let dir = dir("queued-to-paste");
        let d = Dispatches::default();
        d.kept.open(&dir);
        let task = given("t-1", 5);
        let agent = &task.agent;
        let now = Instant::now();
        let token = d.reserve(agent, now).unwrap();
        assert_eq!(
            d.decide(agent, token, agora_core::AgentState::Working, true, now),
            Some(Slot::Hold)
        );
        d.kept.waits(&task, Some([1; 16]));
        assert!(d.fill(
            token,
            Held {
                given: task.clone(),
                prompt: "work".into()
            }
        ));
        let seen = [Seen {
            id: agent.clone(),
            running: true,
            terminal: true,
            run_id: Some([1; 16]),
        }];
        let reason = || Kept::default().open(&dir)[0].given().1;
        d.kept.full.store(true, Ordering::Relaxed);
        let ready = |_: &AgentId| (true, Duration::ZERO);
        assert!(d
            .tick(&seen, now, now, ready, |_| panic!("still marked on disk"))
            .is_empty());
        assert_eq!(reason(), DispatchFailureReason::NotDelivered);
        d.kept.full.store(false, Ordering::Relaxed);
        let mut typed = false;
        let later = now + Duration::from_secs(2);
        d.tick(&seen, later, later, ready, |_| {
            // A restart in this gap cannot prove that the agent was never told.
            assert_eq!(reason(), DispatchFailureReason::Unspecified);
            typed = true;
            true
        });
        assert!(typed);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// What waits is known to the next start, what went out or was given back is not; a give-back the board could not take is, with its
    /// reason, whatever run the agent runs by then.
    #[test]
    fn the_next_start_finds_what_still_waited() {
        let dir = dir("next");
        let kept = Kept::default();
        kept.waits(&given("t-0", 1), Some([1; 16]));
        assert!(!dir.join(FILE).exists(), "not opened: nothing is written");
        assert!(kept.open(&dir).is_empty());
        for (task, revision) in [("t-1", 5), ("t-2", 6), ("t-3", 7)] {
            kept.waits(&given(task, revision), Some([1; 16]));
        }
        assert!(kept.has(&given("t-1", 5)));
        assert!(!kept.has(&given("t-1", 9)), "another claim of the card");
        kept.settled(&given("t-1", 9));
        kept.settled(&given("t-2", 6));
        kept.not_taken(&given("t-3", 7), DispatchFailureReason::FlowStopped);
        let next = Kept::default();
        let rows = next.open(&dir);
        assert_eq!(rows.len(), 2);
        assert_eq!(
            rows[0].given(),
            (given("t-1", 5), DispatchFailureReason::NotDelivered)
        );
        assert!(rows[0].stands_for(Some([1; 16])) && rows[0].stands_for(None));
        assert!(!rows[0].stands_for(Some([2; 16])), "another run");
        assert_eq!(
            rows[1].given(),
            (given("t-3", 7), DispatchFailureReason::FlowStopped)
        );
        assert!(rows[1].stands_for(Some([2; 16])));
        // They stay known until they are settled.
        next.settled(&given("t-1", 5));
        assert_eq!(Kept::default().open(&dir), rows[1..]);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A file that does not read, or cannot be written, stops nothing; and when the row of a prompt that goes out cannot be taken off,
    /// the file goes, so the next start does not give back a card that is worked on.
    #[test]
    fn a_broken_file_stops_nothing_and_never_gives_back_what_went_out() {
        let dir = dir("broken");
        std::fs::write(dir.join(FILE), "{").unwrap();
        let kept = Kept::default();
        assert!(kept.open(&dir).is_empty());
        kept.waits(&given("t-1", 5), None);
        assert_eq!(Kept::default().open(&dir).len(), 1, "written anew");
        kept.waits(&given("t-2", 6), None);
        // t-1 goes out while the disk takes no write: no start may find it, so for now none finds t-2 either.
        kept.full.store(true, std::sync::atomic::Ordering::Relaxed);
        kept.settled(&given("t-1", 5));
        assert!(!dir.join(FILE).exists());
        // The disk is back: the next change writes t-2 anew.
        kept.full.store(false, std::sync::atomic::Ordering::Relaxed);
        kept.waits(&given("t-3", 7), None);
        let rows = Kept::default().open(&dir);
        let tasks: Vec<&str> = rows.iter().map(|r| r.task.as_str()).collect();
        assert_eq!(tasks, ["t-2", "t-3"]);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A flow gives a card again three times at most, counted over restarts, until its run lets the card go.
    #[test]
    fn a_card_is_given_again_three_times_at_most() {
        let dir = dir("again");
        for left in [true, true, true, false] {
            let kept = Kept::default();
            kept.open(&dir);
            assert_eq!(kept.once_more(&[1; 32], "t-1"), left);
        }
        let kept = Kept::default();
        kept.open(&dir);
        assert!(kept.once_more(&[2; 32], "t-1"), "another flow");
        kept.forget_counts(|flow, _| flow == hex(&[2; 32]));
        assert!(kept.once_more(&[1; 32], "t-1"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn not_delivered_cannot_be_forgotten_by_a_failed_eviction() {
        let dir = dir("full-eviction");
        let kept = Kept::default();
        kept.open(&dir);
        let first = given("first", 1);
        kept.waits(&first, None);
        for n in 1..MAX_ROWS as u64 {
            kept.rows()
                .gives
                .push(Row::of(&given("t", n), None).unwrap());
        }
        kept.full.store(true, std::sync::atomic::Ordering::Relaxed);
        kept.waits(&given("last", 1), None);
        assert!(!kept.before_send(&first));
        assert_eq!(
            Kept::default().open(&dir)[0].given().1,
            DispatchFailureReason::NotDelivered
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// t-19468: the same for a claim's row: thrown out of memory only, it would let its prompt go and give the card away at the next start.
    #[test]
    fn a_claims_row_cannot_be_forgotten_by_a_failed_eviction() {
        let dir = dir("asked-eviction");
        let kept = Kept::default();
        kept.open(&dir);
        let asked = given("first", 0);
        assert!(kept.asking(&asked, "d1"));
        for n in 1..MAX_ROWS as u64 {
            let row = Row::of(&given("t", n), None).unwrap();
            kept.rows().gives.push(row);
        }
        kept.full.store(true, std::sync::atomic::Ordering::Relaxed);
        kept.waits(&given("last", 1), None);
        assert_eq!(on_disk(&dir).len(), 1, "the claim's row is still there");
        assert!(kept.handed_over((&asked, "d1"), None));
        assert!(on_disk(&dir).is_empty(), "its prompt may go");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The file is bounded.
    #[test]
    fn the_oldest_row_goes_first() {
        let dir = dir("bound");
        let kept = Kept::default();
        kept.open(&dir);
        for n in 0..=MAX_ROWS as u64 {
            kept.rows()
                .gives
                .push(Row::of(&given("t", n), None).unwrap());
        }
        kept.rows().gives.truncate(MAX_ROWS);
        kept.waits(&given("last", 1), None);
        let rows = Kept::default().open(&dir);
        assert_eq!(rows.len(), MAX_ROWS);
        assert_eq!(rows[0].revision, 1);
        assert_eq!(rows[MAX_ROWS - 1].task, "last");
        let _ = std::fs::remove_dir_all(dir);
    }
}
