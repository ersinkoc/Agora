//! ADR-0125 Amendment A: a node-local projection has the authenticated node as its writer.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use agora_protocol::v1::local_task_board_changed::Task;
use agora_protocol::v1::{
    LocalTaskBoardChanged, LocalTaskBoardRow, LocalTaskBoardState, TaskAnchor, TaskReviewState,
};
use prost::Message;

use super::View;

/// Bound the per-writer projection even when a node sends a succession of valid rows.
const MAX_LOCAL_BOARD_TASKS: usize = 4096;
const MAX_ANCHOR_BYTES: usize = 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LocalBoardView {
    pub revision: u64,
    pub(crate) adopted_at: u64,
    pub state: LocalTaskBoardState,
    /// t-6238: the last state statement's `team_only`: the board holds the project's team alone, with Review off (ADR-0155). A
    /// task-only change leaves it; an older node's board never sets it (a Review board, as before).
    pub team_only: bool,
    pub tasks: BTreeMap<String, LocalTaskBoardRow>,
    pub(super) touched: BTreeSet<String>,
}

fn bounded_id(id: &str, max: usize) -> bool {
    !id.is_empty() && id.len() <= max && !id.chars().any(char::is_control)
}

fn owned_agent(id: &str, writer: &str) -> bool {
    id.split_once('/').is_some_and(|(node, local)| {
        node == writer && bounded_id(local, 256) && !local.contains('/')
    })
}

fn valid_anchor(anchor: &TaskAnchor, writer: &str) -> bool {
    if !owned_agent(&anchor.agent_id, writer) || anchor.encoded_len() > MAX_ANCHOR_BYTES {
        return false;
    }
    anchor.context.as_ref().is_some_and(|context| {
        context.run_id.len() == 16
            && matches!(context.conversation_id.len(), 0 | 16)
            && (context.workspace_id.is_empty() || hex(&context.workspace_id, 64))
            && context.branch.len() <= 256
            && !context.branch.chars().any(char::is_control)
            && (context.head.is_empty() || hex(&context.head, 40) || hex(&context.head, 64))
    })
}

fn hex(s: &str, len: usize) -> bool {
    s.len() == len
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn valid_row(row: &LocalTaskBoardRow, writer: &str) -> bool {
    bounded_id(&row.task_id, 128)
        && row.title.len() <= agora_mesh::broker::Limits::default().max_title_bytes
        && !row.title.chars().any(char::is_control)
        && (row.claimed_by_agent_id.is_empty() || owned_agent(&row.claimed_by_agent_id, writer))
        && row
            .parent_task_id
            .as_ref()
            .is_none_or(|id| bounded_id(id, 128) && id != &row.task_id)
        && row.reviews.as_ref().is_none_or(|id| bounded_id(id, 128) && id != &row.task_id)
        && row.review.as_ref().is_none_or(|review| {
            // A person's report names no agent; an agent may claim the card once the report is decided (t-6485, F2700).
            let reporter_ok = if review.reporting_agent_id.is_empty() {
                !review.reported_by_user_id.is_empty()
                    && (row.claimed_by_agent_id.is_empty()
                        || review.state != TaskReviewState::Pending as i32)
            } else {
                owned_agent(&review.reporting_agent_id, writer)
            };
            review.report_revision != 0
                && matches!(TaskReviewState::try_from(review.state), Ok(state) if state != TaskReviewState::Unspecified)
                && reporter_ok
                && agora_protocol::local_review::kept_note_ok(review)
                && review.reported_by_user_id.len() <= 256
                && !review.reported_by_user_id.chars().any(char::is_control)
                && review.reviewer_id.len() <= 256
                && !review.reviewer_id.chars().any(char::is_control)
        })
        && row.fields.as_ref().is_none_or(|fields| {
            let mut fields = fields.clone();
            if !fields.released_by.is_empty() {
                let Some(agent) = fields.released_by.strip_prefix(writer).and_then(|value| value.strip_prefix('/')) else {
                    return false;
                };
                fields.released_by = agent.to_owned();
            }
            // t-6186: a machine's own board keeps its person edits (stage, place, creator) and its `waits`.
            agora_mesh::broker::valid_local_board_fields(&fields)
        })
        && row
            .anchor
            .as_ref()
            .is_none_or(|anchor| valid_anchor(anchor, writer))
}

pub(crate) fn valid_local_board_change(writer: &str, change: &LocalTaskBoardChanged) -> bool {
    use LocalTaskBoardState::{Promoted, Unspecified};
    if writer == crate::ca::RESERVED_HUB_ID
        || !bounded_id(&change.project_id, 512)
        || change.revision == 0
        || LocalTaskBoardState::try_from(change.state).is_err()
        || (change.state() == Promoted && change.task.is_some())
    {
        return false;
    }
    match change.task.as_ref() {
        Some(Task::Upsert(row)) => valid_row(row, writer),
        Some(Task::RemoveTaskId(task)) => bounded_id(task, 128),
        None => change.state() != Unspecified,
    }
}

impl View {
    pub(crate) fn accepts_local_board_change(
        &self,
        writer: &str,
        change: &LocalTaskBoardChanged,
    ) -> bool {
        use LocalTaskBoardState::{Frozen, Promoted, Unspecified};

        if !self.local_board_member(writer, &change.project_id) {
            return false;
        }
        let project = agora_core::fold_project_id(&change.project_id);
        let board = self
            .local_boards
            .get(&(writer.to_owned(), project.to_string()));
        let state = change.state();
        if let Some(board) = board {
            if board.state == Promoted
                || change.revision < board.revision
                || (change.revision == board.revision
                    && state != Unspecified
                    && state != board.state)
            {
                return false;
            }
        }
        match change.task.as_ref() {
            Some(Task::RemoveTaskId(task)) => board.is_some_and(|board| {
                (board.tasks.contains_key(task) || legacy_row(self, writer, project.as_ref(), task))
                    && (change.revision > board.revision
                        || (board.state != Frozen && !board.touched.contains(task)))
            }),
            Some(Task::Upsert(row)) => board.is_none_or(|board| {
                let before = board.tasks.get(&row.task_id);
                if change.revision == board.revision
                    && (board.touched.contains(&row.task_id) || board.state == Frozen)
                {
                    return before == Some(row);
                }
                board.tasks.len() < MAX_LOCAL_BOARD_TASKS || before.is_some()
            }),
            None => true,
        }
    }
}

fn legacy_row(view: &View, writer: &str, project: &str, task: &str) -> bool {
    view.tasks
        .get(&format!("{project}/{task}"))
        .is_some_and(|row| row.legacy_writer.as_deref() == Some(writer))
}

pub(super) fn apply(view: &mut View, writer: &str, change: &LocalTaskBoardChanged, pos: u64) {
    use LocalTaskBoardState::{Frozen, Promoted, Unspecified, Writable};

    if !valid_local_board_change(writer, change) || !view.accepts_local_board_change(writer, change)
    {
        return;
    }
    let project = agora_core::fold_project_id(&change.project_id);
    let key = (writer.to_owned(), project.to_string());
    let board = Arc::make_mut(&mut view.local_boards)
        .entry(key)
        .or_insert_with(|| {
            Arc::new(LocalBoardView {
                revision: 0,
                adopted_at: 0,
                state: Writable,
                team_only: false,
                tasks: BTreeMap::new(),
                touched: BTreeSet::new(),
            })
        });
    let board = Arc::make_mut(board);
    if change.revision > board.revision {
        board.touched.clear();
    }
    let task_id = change.task.as_ref().map(|task| match task {
        Task::Upsert(row) => &row.task_id,
        Task::RemoveTaskId(task) => task,
    });
    if let Some(task) = task_id {
        let key = format!("{project}/{task}");
        if view
            .tasks
            .get(&key)
            .is_some_and(|task| task.legacy_writer.as_deref() == Some(writer))
        {
            view.tasks.remove(&key);
            board.adopted_at = pos;
            view.local_board_adopted_at = pos;
        }
    }
    match change.task.as_ref() {
        Some(Task::Upsert(row)) => {
            board.touched.insert(row.task_id.clone());
            board.tasks.insert(row.task_id.clone(), row.clone());
        }
        Some(Task::RemoveTaskId(id)) => {
            board.touched.insert(id.clone());
            board.tasks.remove(id);
        }
        None => {}
    }
    let state = change.state();
    match state {
        Unspecified => {}
        Writable | Frozen => {
            board.state = state;
            board.team_only = change.team_only;
        }
        Promoted => {
            let before = view.tasks.len();
            view.tasks.retain(|_, task| {
                task.project_id != project.as_ref() || task.legacy_writer.as_deref() != Some(writer)
            });
            if view.tasks.len() != before {
                board.adopted_at = pos;
                view.local_board_adopted_at = pos;
            }
            board.tasks.clear();
            board.touched.clear();
            board.state = Promoted;
            board.team_only = false;
            // ADR-0155 (t-2931 slice 3d-2): the machine's team of the project went with its board; the hub's board writes it now.
            let team = (writer.to_owned(), project.to_string());
            if view.teams.contains_key(&team) {
                Arc::make_mut(&mut view.teams).remove(&team);
            }
        }
    }
    board.revision = change.revision;
}

#[cfg(test)]
mod tests {
    use super::*;
    use agora_protocol::v1::{event::Body, Event};

    fn send(view: &mut View, writer: &str, change: LocalTaskBoardChanged) {
        view.apply(&Event {
            producer_id: writer.into(),
            seq: change.revision,
            body: Some(Body::LocalTaskBoardChanged(change)),
            ..Default::default()
        });
    }

    fn task(revision: u64, title: &str) -> LocalTaskBoardChanged {
        LocalTaskBoardChanged {
            project_id: "p".into(),
            revision,
            task: Some(Task::Upsert(LocalTaskBoardRow {
                fields: None,
                task_id: "t-1".into(),
                title: title.into(),
                ..Default::default()
            })),
            ..Default::default()
        }
    }

    /// t-6238: a board keeps the last state statement's `team_only`; a card's change leaves it, a later statement without it clears
    /// it (Review turned on), and a rebuild from the same events holds the same.
    #[test]
    fn a_board_keeps_whether_it_holds_its_team_alone_from_its_state_statements() {
        let state = |revision, team_only| LocalTaskBoardChanged {
            project_id: "p".into(),
            revision,
            state: LocalTaskBoardState::Writable as i32,
            team_only,
            ..Default::default()
        };
        let changes = [state(1, true), task(2, "first"), state(3, false)];
        let mut view = View::default();
        view.checkouts
            .insert("a".into(), ("a".into(), "p".into(), "/proj".into()));
        let key = ("a".to_string(), "p".to_string());
        send(&mut view, "a", changes[0].clone());
        assert!(view.local_boards[&key].team_only);
        // A card's change carries no flag and leaves the board's.
        send(&mut view, "a", changes[1].clone());
        assert!(view.local_boards[&key].team_only);
        send(&mut view, "a", changes[2].clone());
        assert!(!view.local_boards[&key].team_only);
        let mut rebuilt = View::default();
        rebuilt
            .checkouts
            .insert("a".into(), ("a".into(), "p".into(), "/proj".into()));
        for change in changes {
            send(&mut rebuilt, "a", change);
        }
        assert_eq!(rebuilt.local_boards[&key], view.local_boards[&key]);
    }

    #[test]
    fn local_task_keys_are_writer_scoped_and_promotion_retires_only_that_writer() {
        let mut view = View::default();
        for writer in ["a", "b"] {
            view.checkouts
                .insert(writer.into(), (writer.into(), "p".into(), "/proj".into()));
        }
        send(&mut view, "a", task(2, "first"));
        send(&mut view, "b", task(1, "second"));
        send(&mut view, "a", task(1, "stale"));
        send(&mut view, "c", task(1, "no membership"));
        assert_eq!(view.local_boards.len(), 2);
        let a = ("a".into(), "p".into());
        let b = ("b".into(), "p".into());
        assert_eq!(view.local_boards[&a].tasks["t-1"].title, "first");
        assert_eq!(view.local_boards[&b].tasks["t-1"].title, "second");
        send(
            &mut view,
            "a",
            LocalTaskBoardChanged {
                team_only: false,
                project_id: "p".into(),
                revision: 3,
                state: LocalTaskBoardState::Promoted as i32,
                task: None,
            },
        );
        send(&mut view, "a", task(4, "late"));
        assert!(view.local_boards[&a].tasks.is_empty());
        assert_eq!(view.local_boards[&b].tasks["t-1"].title, "second");
    }

    #[test]
    fn an_unbounded_title_and_a_foreign_anchor_cannot_replace_the_row() {
        let mut view = View::default();
        view.checkouts
            .insert("a".into(), ("a".into(), "p".into(), "/proj".into()));
        send(&mut view, "a", task(1, "first"));
        let long = "x".repeat(agora_mesh::broker::Limits::default().max_title_bytes + 1);
        send(&mut view, "a", task(2, &long));
        send(&mut view, "a", task(2, "unexpected\nline"));
        let mut changed = task(3, "foreign");
        if let Some(Task::Upsert(row)) = &mut changed.task {
            row.anchor = Some(TaskAnchor {
                agent_id: "b/o".into(),
                ..Default::default()
            });
        }
        send(&mut view, "a", changed);
        let board = &view.local_boards[&("a".into(), "p".into())];
        assert_eq!(board.revision, 1);
        assert_eq!(board.tasks["t-1"].title, "first");
    }

    /// t-6186: a machine's own board's row keeps its person edits (To do, a place, the person who made it) and `waits`; an agent named as
    /// its creator or a stage no window knows still cannot replace it.
    #[test]
    fn a_machines_row_keeps_its_stage_and_creator_but_not_an_agent_as_creator() {
        use agora_protocol::v1::{TaskFields, TaskStage};
        let mut view = View::default();
        view.checkouts
            .insert("a".into(), ("a".into(), "p".into(), "/proj".into()));
        let with = |revision, fields: TaskFields| {
            let mut change = task(revision, "work");
            if let Some(Task::Upsert(row)) = &mut change.task {
                row.fields = Some(fields);
            }
            change
        };
        let staged = TaskFields {
            created_by: "owner".into(),
            rank: 2,
            stage: TaskStage::Todo as i32,
            waits: true,
            ..Default::default()
        };
        send(&mut view, "a", with(1, staged.clone()));
        send(
            &mut view,
            "a",
            with(
                2,
                TaskFields {
                    created_by: "a/agent".into(),
                    ..Default::default()
                },
            ),
        );
        send(
            &mut view,
            "a",
            with(
                2,
                TaskFields {
                    stage: 7,
                    ..Default::default()
                },
            ),
        );
        let board = &view.local_boards[&("a".into(), "p".into())];
        assert_eq!(board.revision, 1);
        assert_eq!(board.tasks["t-1"].fields.as_ref(), Some(&staged));
    }

    #[test]
    fn a_frozen_board_needs_a_new_revision_to_reopen() {
        let mut view = View::default();
        view.checkouts
            .insert("a".into(), ("a".into(), "p".into(), "/proj".into()));
        send(&mut view, "a", task(1, "first"));
        let state = |revision, state: LocalTaskBoardState| LocalTaskBoardChanged {
            team_only: false,
            project_id: "p".into(),
            revision,
            state: state as i32,
            task: None,
        };
        send(&mut view, "a", state(2, LocalTaskBoardState::Frozen));
        send(&mut view, "a", task(2, "frozen change"));
        let mut new = task(2, "new task");
        if let Some(Task::Upsert(row)) = &mut new.task {
            row.task_id = "t-2".into();
        }
        send(&mut view, "a", new);
        send(&mut view, "a", state(2, LocalTaskBoardState::Writable));
        send(&mut view, "a", state(2, LocalTaskBoardState::Promoted));
        let key = ("a".into(), "p".into());
        assert_eq!(view.local_boards[&key].state, LocalTaskBoardState::Frozen);
        assert_eq!(view.local_boards[&key].tasks["t-1"].title, "first");
        assert!(!view.local_boards[&key].tasks.contains_key("t-2"));

        send(&mut view, "a", state(3, LocalTaskBoardState::Writable));
        assert_eq!(view.local_boards[&key].state, LocalTaskBoardState::Writable);
        send(&mut view, "a", task(3, "new"));
        send(&mut view, "a", task(3, "conflict"));
        assert_eq!(view.local_boards[&key].tasks["t-1"].title, "new");
    }

    /// t-6360: `valid_row` accepts ownerless Done/Review rows whose `reporting_agent_id` is empty and `reported_by_user_id` is set, and
    /// rejects an empty `reporting_agent_id` when claimed or when `reported_by_user_id` is empty or holds control chars.
    #[test]
    fn valid_row_accepts_person_finished_ownerless_review_and_done_rows() {
        use agora_protocol::v1::TaskReview;
        let base_review = TaskReview {
            report_revision: 1,
            state: TaskReviewState::Pending as i32,
            reporting_agent_id: String::new(),
            reported_by_user_id: "owner".into(),
            ..Default::default()
        };
        let ownerless = LocalTaskBoardRow {
            task_id: "t-1".into(),
            title: "Finished by person".into(),
            done: false,
            claimed_by_agent_id: String::new(),
            review: Some(base_review.clone()),
            ..Default::default()
        };
        assert!(valid_row(&ownerless, "a"));

        let ownerless_done = LocalTaskBoardRow {
            done: true,
            review: Some(TaskReview {
                state: TaskReviewState::Accepted as i32,
                reviewer_id: "owner".into(),
                ..base_review.clone()
            }),
            ..ownerless.clone()
        };
        assert!(valid_row(&ownerless_done, "a"));

        let claimed_with_empty_reporter = LocalTaskBoardRow {
            claimed_by_agent_id: "a/worker".into(),
            ..ownerless.clone()
        };
        assert!(!valid_row(&claimed_with_empty_reporter, "a"));
        // t-6485 (F2700): once the person's report is returned, an agent may claim the card again.
        let returned_and_claimed = LocalTaskBoardRow {
            review: Some(TaskReview {
                state: TaskReviewState::Returned as i32,
                reviewer_id: "owner".into(),
                ..base_review.clone()
            }),
            ..claimed_with_empty_reporter.clone()
        };
        assert!(valid_row(&returned_and_claimed, "a"));

        let missing_user = LocalTaskBoardRow {
            review: Some(TaskReview {
                reported_by_user_id: String::new(),
                ..base_review
            }),
            ..ownerless
        };
        assert!(!valid_row(&missing_user, "a"));
    }
}
