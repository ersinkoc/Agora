//! t-15701: the dispatches that have not reached their agents, kept on disk. A prompt that waits for its agent is in this process's memory
//! only, while its card is claimed on a board that outlives the node: without this file a node that starts again would leave the card
//! claimed for an agent that never heard of it.
//!
//! A row is written before the prompt begins to wait. A terminal agent's is taken off once the text and its Enter are written: a crash in
//! the milliseconds after them gives back a card that did go out. A structured agent's is taken off right before its queue sends the prompt: a
//! node killed in the tenth of a second between leaves that card claimed and not told. At the node's start each row left is given back at
//! that very claim. A give-back its board could not take yet keeps a row too, until it is taken.
//!
//! The file holds no prompt. One that cannot be read or written stops neither the node nor a give: the log says so. An older node does not
//! know the file and leaves it alone.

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
        })
    }

    /// The same claim.
    fn is(&self, other: &Self) -> bool {
        self.agent == other.agent
            && self.task == other.task
            && self.shared == other.shared
            && self.project == other.project
            && self.revision == other.revision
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
        let reason = self.back.and_then(|r| r.try_into().ok());
        (given, reason.unwrap_or_default())
    }
}

#[derive(Serialize, Deserialize, Default)]
struct File {
    gives: Vec<Row>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    again: Vec<Again>,
}

/// See the module's head. Without [`Self::open`] nothing is written.
#[derive(Default)]
pub(crate) struct Kept {
    file: OnceLock<PathBuf>,
    rows: Mutex<File>,
    /// The step of the last give a flow's run made here, by its card and claim, until its row is written.
    gave: Mutex<Option<(String, u64, FlowStep)>>,
    /// A disk that takes no write.
    #[cfg(test)]
    full: std::sync::atomic::AtomicBool,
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
        left.gives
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
        let row = Row::of(given, run).map(|mut row| {
            let mut gave = self.gave.lock().unwrap_or_else(|e| e.into_inner());
            let this = |g: &mut (String, u64, FlowStep)| g.0 == row.task && g.1 == row.revision;
            if !row.shared {
                row.step = gave.take_if(this).map(|g| g.2);
            }
            row
        });
        self.put(row);
    }

    /// The board could not take the give-back of `given` yet.
    pub(crate) fn not_taken(&self, given: &Given, reason: DispatchFailureReason) {
        let row = Row::of(given, None).map(|mut row| {
            row.back = Some(reason as i32);
            row
        });
        self.put(row);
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
        if rows.gives.len() >= MAX_ROWS {
            rows.gives.remove(0);
        }
        rows.gives.push(row);
        self.write(file, &rows);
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
        let (Some(file), Some(row)) = (self.file.get(), Row::of(given, None)) else {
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
        if let Err(e) = std::fs::remove_file(file) {
            crate::log_line!("{}: not removed ({e})", file.display());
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
            (given("t-1", 5), DispatchFailureReason::Unspecified)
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
