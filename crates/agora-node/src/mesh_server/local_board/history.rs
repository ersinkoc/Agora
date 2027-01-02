//! t-6661 (ADR-0169 Amendment A decision 5): the history of a card on this node's own board. It holds the steps a flow took on
//! the card, as the hub's runner records them for a shared project (`FLOW_STEP`, the agent `flow:<name>`, the text
//! `<step> · <why> · went back <n>`, shared through [`agora_mesh::flow_drive::Taken::history_text`] so the two cannot drift), and
//! (t-17734) that the node started again before the agent a card was given to was told (`DISPATCH_FAILED`, as the hub records it).
//!
//! Kept in a file beside the board's store, [`FILE`], never in the store: a node before this release reads the store as it always did and
//! never opens the file, so going back to one needs no backup and refuses nothing (a store with an extra field would be refused whole).
//! The file is written after the store's commit that made the steps, best effort: history is advisory, so a crash between the two (or
//! a failed write, retried at the next commit) loses lines and never doubles or invents one. A line this release would not have written
//! is dropped when the file is read, never a board. The person who enabled the flow is not named: this node knows the signing device,
//! not the person, so the line says the flow only.

use std::collections::BTreeMap;
use std::path::Path;

use agora_mesh::flow_drive::Taken;
use agora_protocol::v1;
use serde::{Deserialize, Serialize};

use super::{LocalBoards, Row};

mod assignees;

/// The newest lines a card keeps; the oldest go first.
pub(super) const MAX_LINES: usize = 32;
/// A line's text is cut at a character boundary to this many bytes (a step id is at most 64 bytes, so it is never cut in practice).
const MAX_TEXT: usize = 160;
/// A flow's name: 1 to 64 bytes (`FlowStatement.name`).
const MAX_FLOW: usize = 64;
/// The lines the file holds in all: past this the oldest of every card go first (the board holds at most 4096 cards).
const MAX_TOTAL_LINES: usize = 4096;
/// The `flow` of a line that is no flow's step: the card is open again because its prompt never reached its agent, whose id stands where a
/// step's would. No flow has this name (a name starts with a letter or a digit), and a release before this one keeps the line and shows
/// it as a step that did not reach the agent.
const NOT_DELIVERED: &str = "-";
/// The file's name, beside the board's store.
pub(super) const FILE: &str = "local-task-board-history.json";
/// The file is read up to this many bytes; a larger one is no file of ours.
const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::mesh_server) struct Line {
    at_ms: u64,
    flow: String,
    text: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    reopened: bool,
    /// Only the separate metadata file keeps this; older strict history readers see the same line shape.
    #[serde(skip)]
    assignee: Option<String>,
}

/// One card's lines, oldest first, in the store.
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct StoredHistory {
    task: String,
    lines: Vec<Line>,
}

/// Each card's lines, by task id.
pub(super) type History = BTreeMap<String, Vec<Line>>;

/// What a write replaces, to put back when it fails: each task it touched, with the lines it had (none if it had none).
pub(in crate::mesh_server) type Undo = Vec<(String, Option<Vec<Line>>)>;

/// The steps a flow's run took in one write, for the cards' histories.
pub(in crate::mesh_server) struct StepsTaken<'a> {
    pub(in crate::mesh_server) flow: &'a str,
    pub(in crate::mesh_server) taken: &'a [Taken],
    pub(in crate::mesh_server) now_ms: u64,
}

/// What the file holds: one entry per card.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct File {
    history: Vec<StoredHistory>,
}

/// The file's form of the lines of the cards in `rows` (a card that is gone has none), cards in id order, at most [`MAX_TOTAL_LINES`]
/// lines: the oldest of all go first.
fn store(history: &History, on_board: impl Fn(&str) -> bool) -> Vec<StoredHistory> {
    let mut kept: BTreeMap<&String, &[Line]> = history
        .iter()
        .filter(|(task, lines)| !lines.is_empty() && on_board(task))
        .map(|(task, lines)| (task, lines.as_slice()))
        .collect();
    let mut total: usize = kept.values().map(|lines| lines.len()).sum();
    while total > MAX_TOTAL_LINES {
        let Some(oldest) = kept
            .iter()
            .min_by_key(|(_, lines)| lines.first().map_or(u64::MAX, |l| l.at_ms))
            .map(|(task, _)| *task)
        else {
            break;
        };
        if let Some(lines) = kept.get_mut(oldest) {
            *lines = &lines[1..];
        }
        kept.retain(|_, lines| !lines.is_empty());
        total -= 1;
    }
    kept.into_iter()
        .map(|(task, lines)| StoredHistory {
            task: task.clone(),
            lines: lines.to_vec(),
        })
        .collect()
}

/// The lines a file holds, for the cards in `rows`; a card whose lines this release would not have written (a card twice, a card not
/// on the board, too many lines, a text or a flow name out of bounds) is left out.
fn restore(stored: Vec<StoredHistory>, on_board: impl Fn(&str) -> bool) -> History {
    let mut history = History::new();
    for card in stored {
        let fits = !card.lines.is_empty()
            && card.lines.len() <= MAX_LINES
            && on_board(&card.task)
            && !history.contains_key(&card.task)
            && card.lines.iter().all(|l| {
                (1..=MAX_FLOW).contains(&l.flow.len())
                    && (1..=MAX_TEXT).contains(&l.text.len())
                    && !l.flow.chars().any(char::is_control)
                    && !l.text.chars().any(char::is_control)
            });
        if fits {
            history.insert(card.task, card.lines);
        }
    }
    history
}

/// The file beside the board's store at `store`.
fn file_of(store: &Path) -> std::path::PathBuf {
    store.with_file_name(FILE)
}

/// The lines in the file beside `store` for the cards in `rows`. No file, or one that is not ours, is no history; `None` while the file
/// cannot be read.
pub(super) fn read(
    board: &Path,
    rows: &BTreeMap<String, Row>,
    agents_saved: &mut Option<[u8; 32]>,
) -> Option<History> {
    let bytes = crate::if_there::none_if_missing(
        agora_platform::read_small_regular_file_no_follow(&file_of(board), MAX_FILE_BYTES),
    );
    match bytes {
        Ok(Some(bytes)) => {
            let Ok(file) = serde_json::from_slice::<File>(&bytes) else {
                return Some(History::new());
            };
            let mut history = restore(file.history, |task| rows.contains_key(task));
            *agents_saved = assignees::restore(board, &bytes, &mut history);
            Some(history)
        }
        Ok(None) => Some(History::new()),
        // Larger than ours can be, or not a plain file: not ours.
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::InvalidData | std::io::ErrorKind::InvalidInput
            ) =>
        {
            Some(History::new())
        }
        Err(e) => {
            crate::log_line!("local board: history not read: {e}");
            None
        }
    }
}

/// [`keep`], unless the file could not be read yet (`unread`): then it is read again first, its lines before those added since, and left
/// as it is while that fails.
pub(super) fn keep_read(
    board: &Path,
    history: &mut History,
    unread: &mut bool,
    rows: &BTreeMap<String, Row>,
    agents_saved: &mut Option<[u8; 32]>,
) {
    if *unread {
        let Some(before) = read(board, rows, agents_saved) else {
            return;
        };
        for (task, mut lines) in before {
            let since = history.entry(task).or_default();
            lines.append(since);
            if lines.len() > MAX_LINES {
                lines.drain(..lines.len() - MAX_LINES);
            }
            *since = lines;
        }
        *unread = false;
    }
    keep(board, history, rows, agents_saved);
}

/// After the store's commit: the lines of a card that is gone go, and the file beside `store` is written to say what is left (removed
/// when nothing is). Best effort: a write that fails is logged, and the next commit writes again.
pub(super) fn keep(
    board: &Path,
    history: &mut History,
    rows: &BTreeMap<String, Row>,
    agents_saved: &mut Option<[u8; 32]>,
) {
    history.retain(|task, _| rows.contains_key(task));
    let file = file_of(board);
    let stored = store(history, |task| rows.contains_key(task));
    if stored.is_empty() {
        if let Err(error) = std::fs::remove_file(&file) {
            if error.kind() != std::io::ErrorKind::NotFound {
                crate::log_line!("local board: history file not removed: {error}");
            }
        }
        assignees::keep(board, &[], &[], agents_saved);
        return;
    }
    let stored = File { history: stored };
    let written = serde_json::to_vec(&stored)
        .map_err(std::io::Error::other)
        .and_then(|bytes| {
            agora_platform::write_private_durable(&file, &bytes)?;
            assignees::keep(board, &bytes, &stored.history, agents_saved);
            Ok(())
        });
    if let Err(error) = written {
        crate::log_line!("local board: history not written: {error}");
    }
}

impl LocalBoards {
    /// Adds the lines of `steps` to the cards' histories, before the commit that writes them with their run. Returns what to put back
    /// ([`Self::undo_history`]) if that commit fails.
    pub(in crate::mesh_server) fn record_steps(&mut self, steps: &StepsTaken<'_>) -> Undo {
        self.record_steps_for(steps, None)
    }

    /// The actual give's recipient, captured before the claim commits. Other steps never inherit a current holder's name.
    pub(in crate::mesh_server) fn record_steps_for(
        &mut self,
        steps: &StepsTaken<'_>,
        assignee: Option<&str>,
    ) -> Undo {
        let mut undo = Undo::new();
        for taken in steps.taken {
            if !undo.iter().any(|(task, _)| *task == taken.task) {
                undo.push((taken.task.clone(), self.history.get(&taken.task).cloned()));
            }
            let mut text = taken.history_text();
            text.truncate(text.floor_char_boundary(MAX_TEXT));
            let lines = self.history.entry(taken.task.clone()).or_default();
            lines.push(Line {
                at_ms: steps.now_ms,
                flow: steps.flow.to_string(),
                text,
                reopened: taken.why == agora_mesh::flow_word::StepWord::Reopened,
                assignee: match taken.why {
                    agora_mesh::flow_word::StepWord::Given => assignee
                        .filter(|agent| assignees::valid_agent(agent))
                        .map(str::to_owned),
                    _ => None,
                },
            });
            if lines.len() > MAX_LINES {
                lines.drain(..lines.len() - MAX_LINES);
            }
        }
        undo
    }

    /// t-18156: a queued give was dropped. Use the committed card view at this claim, without
    /// stepping the run, spending its budget or naming a replacement flow.
    pub(in crate::mesh_server) fn record_dropped_give(
        &mut self,
        task: &str,
        flow: &[u8; 32],
        now_ms: u64,
    ) -> Option<Undo> {
        let run = self.flow_runs.get(task)?;
        // The owner can stop the run just before the agent exits with the give still queued.
        if run.flow_sha256.as_slice() != flow || run.paused_why == "stopped" {
            return None;
        }
        // The run can already be at wait. The latest give at this claim names the actual step.
        let given = self
            .history
            .get(task)?
            .iter()
            .rev()
            .find(|line| assignees::given(line))?;
        if given.flow != run.name {
            return None;
        }
        let name = run.name.clone();
        let taken = Taken {
            task: task.to_owned(),
            step_id: given.text.split_once(" · ")?.0.to_owned(),
            why: agora_mesh::flow_word::StepWord::NotDelivered,
            went_back: run.loop_count,
        };
        Some(self.record_steps(&StepsTaken {
            flow: &name,
            taken: &[taken],
            now_ms,
        }))
    }

    /// t-17734: adds to the history of `task` that it is open again because the node started again before `agent` was told of it, before the
    /// commit that opens it. Returns what to put back ([`Self::undo_history`]) if that commit fails or changes nothing.
    pub(in crate::mesh_server) fn record_not_delivered(
        &mut self,
        task: &str,
        agent: &str,
        now_ms: u64,
    ) -> Undo {
        let taken = Taken {
            task: task.to_owned(),
            // One too long for the line is left out: cut, it would name another agent.
            step_id: if assignees::valid_agent(agent) && agent.len() <= MAX_TEXT / 2 {
                agent.to_owned()
            } else {
                String::new()
            },
            why: agora_mesh::flow_word::StepWord::NotDelivered,
            went_back: 0,
        };
        self.record_steps(&StepsTaken {
            flow: NOT_DELIVERED,
            taken: &[taken],
            now_ms,
        })
    }

    /// Puts back what [`Self::record_steps`] replaced.
    pub(in crate::mesh_server) fn undo_history(&mut self, undo: Undo) {
        for (task, lines) in undo {
            match lines {
                Some(lines) => self.history.insert(task, lines),
                None => self.history.remove(&task),
            };
        }
    }

    /// t-17069: [`agora_mesh::flow_drive::had_it_last`] of the flow `name` and card `task`.
    pub(in crate::mesh_server) fn flow_had_it_last(
        &self,
        task: &str,
        name: &str,
        taken: &[Taken],
    ) -> bool {
        let lines: Vec<(String, &str)> = self
            .history
            .get(task)
            .into_iter()
            .flatten()
            .rev()
            .filter(|l| l.flow != NOT_DELIVERED)
            .map(|l| (format!("flow:{}", l.flow), l.text.as_str()))
            .collect();
        let lines = lines.iter().map(|(agent, text)| (agent.as_str(), *text));
        agora_mesh::flow_drive::had_it_last(lines, name, taken)
    }

    /// The entry of a [`NOT_DELIVERED`] line, as the hub records a give whose prompt never reached its agent.
    fn not_delivered(&self, line: &Line) -> v1::TaskHistoryEntry {
        let agent = line.text.split(" · ").next().unwrap_or_default();
        v1::TaskHistoryEntry {
            kind: v1::TaskHistoryKind::DispatchFailed as i32,
            reason: v1::DispatchFailureReason::NotDelivered as i32,
            at_ms: line.at_ms,
            assignee_agent_id: if assignees::valid_agent(agent) {
                format!("{}/{agent}", self.node)
            } else {
                String::new()
            },
            ..Default::default()
        }
    }

    /// A card's history as a window's `TaskRead` reads it: the flow's steps and the gives a restart undid, oldest first.
    pub(in crate::mesh_server) fn history_of(&self, task: &str) -> Vec<v1::TaskHistoryEntry> {
        self.history
            .get(task)
            .map(|lines| {
                lines
                    .iter()
                    .map(|l| {
                        if l.flow == NOT_DELIVERED {
                            return self.not_delivered(l);
                        }
                        v1::TaskHistoryEntry {
                            reason: 0,
                            kind: if l.reopened {
                                v1::TaskHistoryKind::Reopened as i32
                            } else {
                                v1::TaskHistoryKind::FlowStep as i32
                            },
                            at_ms: l.at_ms,
                            actor_user_id: String::new(),
                            actor_agent_id: format!("flow:{}", l.flow),
                            assignee_agent_id: l
                                .assignee
                                .as_ref()
                                .map(|agent| format!("{}/{agent}", self.node))
                                .unwrap_or_default(),
                            text: l.text.clone(),
                        }
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::path::PathBuf;

    fn taken(task: &str, step: &str, back: u32) -> Taken {
        Taken {
            task: task.to_string(),
            step_id: step.to_string(),
            why: agora_mesh::flow_word::StepWord::Taken,
            went_back: back,
        }
    }

    fn boards() -> LocalBoards {
        LocalBoards::empty(PathBuf::from("unused.json"), "n", BTreeSet::new())
    }

    // A previous reader need not know a new word to keep the line on its next write.
    #[test]
    fn a_new_flow_word_survives_a_history_read_and_rewrite() {
        let saved = History::from([("t-1".into(), vec![line("park · set_aside · went back 0")])]);
        let mut history = saved.clone();
        for _ in 0..2 {
            let bytes = serde_json::to_vec(&File {
                history: store(&history, |_| true),
            })
            .unwrap();
            let file: File = serde_json::from_slice(&bytes).unwrap();
            history = restore(file.history, |_| true);
            assert_eq!(history, saved);
        }
    }

    fn line(text: &str) -> Line {
        Line {
            at_ms: 1,
            flow: "triage".into(),
            text: text.into(),
            reopened: false,
            assignee: None,
        }
    }

    /// A card keeps its newest [`MAX_LINES`] lines, oldest first, each with the hub's text; a write that fails puts the lines back.
    #[test]
    fn a_card_keeps_its_newest_lines_and_a_failed_write_puts_them_back() {
        let mut b = boards();
        let one = [taken("t-1", "take", 0)];
        let before = b.record_steps(&StepsTaken {
            flow: "triage",
            taken: &one,
            now_ms: 5,
        });
        assert_eq!(before, vec![("t-1".to_string(), None)]);
        assert_eq!(b.history_of("t-1")[0].text, "take · taken · went back 0");
        assert_eq!(b.history_of("t-1")[0].actor_agent_id, "flow:triage");
        assert_eq!(b.history_of("t-1")[0].at_ms, 5);
        let many: Vec<Taken> = (0..MAX_LINES as u32 + 3)
            .map(|i| taken("t-1", "back", i))
            .collect();
        let undo = b.record_steps(&StepsTaken {
            flow: "triage",
            taken: &many,
            now_ms: 6,
        });
        let kept = b.history_of("t-1");
        assert_eq!(kept.len(), MAX_LINES);
        assert_eq!(kept.last().unwrap().text, "back · taken · went back 34");
        assert_eq!(
            kept[0].text, "back · taken · went back 3",
            "the oldest four went"
        );
        b.undo_history(undo);
        assert_eq!(b.history_of("t-1").len(), 1);
        b.undo_history(before);
        assert!(b.history_of("t-1").is_empty());
    }

    /// t-17734: the line of a give a restart undid is the hub's own entry, naming the agent; it is no flow's, so it does not hide which flow
    /// had the card last, and it stays through the file, also through an older release's reader (the same shape).
    #[test]
    fn a_give_that_a_restart_undid_is_in_the_history_and_is_no_flows() {
        assert!(!agora_core::flow::name_ok(NOT_DELIVERED));
        let mut b = boards();
        let took = [taken("t-1", "take", 0)];
        b.record_steps(&StepsTaken {
            flow: "triage",
            taken: &took,
            now_ms: 5,
        });
        let undo = b.record_not_delivered("t-1", "agent-7", 6);
        let kept = b.history_of("t-1");
        assert_eq!(kept.len(), 2);
        assert_eq!(
            kept[1],
            v1::TaskHistoryEntry {
                kind: v1::TaskHistoryKind::DispatchFailed as i32,
                reason: v1::DispatchFailureReason::NotDelivered as i32,
                at_ms: 6,
                assignee_agent_id: "n/agent-7".into(),
                ..Default::default()
            }
        );
        assert!(b.flow_had_it_last("t-1", "triage", &took));
        let bytes = serde_json::to_vec(&File {
            history: store(&b.history, |_| true),
        })
        .unwrap();
        let file: File = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(restore(file.history, |_| true), b.history);
        b.undo_history(undo);
        assert_eq!(b.history_of("t-1").len(), 1);
        // An id too long for the line leaves the agent out, never a wrong one.
        b.record_not_delivered("t-2", &"a".repeat(300), 7);
        let long = &b.history_of("t-2")[0];
        assert_eq!(long.kind(), v1::TaskHistoryKind::DispatchFailed);
        assert_eq!(long.assignee_agent_id, "");
    }

    /// Takes every right off `path`, or gives the owner's back.
    #[cfg(unix)]
    fn seal(path: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    }

    /// F517898: a history that cannot be read now is not removed or written over.
    #[cfg(unix)]
    #[test]
    fn a_history_that_cannot_be_read_is_kept() {
        let d = std::env::temp_dir().join(format!("agora-history-sealed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let (store, file) = (d.join("local-task-boards.json"), d.join(FILE));
        let kept = br#"{"history":[{"task":"t-1","lines":[]}]}"#;
        std::fs::write(&file, kept).unwrap();
        seal(&file, 0o000);
        let rows = BTreeMap::new();
        let mut agents_saved = None;
        let read_now = read(&store, &rows, &mut agents_saved);
        let mut unread = read_now.is_none();
        let mut history = read_now.unwrap_or_default();
        keep_read(&store, &mut history, &mut unread, &rows, &mut agents_saved);
        assert!(file.exists() && unread, "removed");
        seal(&file, 0o600);
        assert_eq!(std::fs::read(&file).unwrap(), kept);
        // Read again at the next write: with no such card left, its lines go as always.
        keep_read(&store, &mut history, &mut unread, &rows, &mut agents_saved);
        assert!(!file.exists() && !unread);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A store's lines are read back only for a card that opened, once, within the bounds; the rest of a card's lines go with a bad one.
    #[test]
    fn a_line_this_release_would_not_have_written_is_left_out_when_the_store_is_read() {
        let rows = BTreeSet::from(["t-1", "t-2", "t-3", "t-4"]);
        let on_board = |task: &str| rows.contains(task);
        let card = |task: &str, lines: Vec<Line>| StoredHistory {
            task: task.to_string(),
            lines,
        };
        let history = restore(
            vec![
                card("t-1", vec![line("take · taken · went back 0")]),
                card("t-9", vec![line("a card that is not on the board")]),
                card("t-1", vec![line("the same card twice")]),
                card("t-2", vec![line("")]),
                card("t-3", (0..=MAX_LINES).map(|_| line("x")).collect()),
                card("t-4", vec![line("fine"), line("bad\u{7}text")]),
            ],
            on_board,
        );
        assert_eq!(history.keys().collect::<Vec<_>>(), vec!["t-1"]);
        assert_eq!(history["t-1"], vec![line("take · taken · went back 0")]);
    }
}
