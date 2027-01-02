//! Validation and staging of a frozen node-local Review board (ADR-0125 Amendment A).

use super::{Boards, MAX_JOIN_LEASES, MAX_JOIN_LEASE_MS, MAX_JOIN_TASKS};
use crate::projection::View;
use agora_core::{lease, AgentId, TaskId};
use agora_mesh::broker::{
    Limits, Mesh, ReviewReport, TaskEntry, TaskStatus, MAX_TASK_CHILDREN, MAX_TASK_TREE_LEVELS,
};
use agora_protocol::v1::{
    event::Body, BoardJoinLeaseMapping, BoardJoinTaskMapping, BoardJoinTaskState, BoardJoinTaskV2,
    BoardJoinV2Result, TaskAnchor, TaskChanged, TaskParentLinked, TaskReviewChanged,
    TaskReviewState,
};
use prost::Message;
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn task_number(id: &str) -> Option<u64> {
    let number: u64 = id.strip_prefix("t-")?.parse().ok()?;
    (number != 0 && id == format!("t-{number}")).then_some(number)
}

/// The one rule for an id a board stores ([`crate::projection::plain_agent_id`], F2452).
fn valid_id(id: &str) -> bool {
    crate::projection::plain_agent_id(id)
}

fn live_run(view: &View, source: &str, project: &str, agent: &AgentId, run_id: &[u8]) -> bool {
    view.agents.get(agent.as_str()).is_some_and(|agent| {
        agent.running
            && !agent.forgotten
            && !agent.awaiting_restart_start
            && agent.node_id == source
            && agora_core::same_project(&agent.project_id, project)
            && agent
                .run_id
                .as_ref()
                .is_some_and(|current| current == run_id)
    })
}

fn valid_anchor(source: &str, anchor: &TaskAnchor) -> bool {
    let local_agent = anchor.agent_id.split_once('/');
    let lower_hex = |s: &str| {
        s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    };
    local_agent.is_some_and(|(node, agent)| node == source && valid_id(agent))
        && anchor.captured_at_ms != 0
        && anchor.context.as_ref().is_some_and(|context| {
            context.run_id.len() == 16
                && matches!(context.conversation_id.len(), 0 | 16)
                && context.branch.len() <= 256
                && !context.branch.chars().any(char::is_control)
                && (context.workspace_id.is_empty()
                    || (context.workspace_id.len() == 64 && lower_hex(&context.workspace_id)))
                && (context.head.is_empty()
                    || (matches!(context.head.len(), 40 | 64) && lower_hex(&context.head)))
        })
}

fn entry(
    row: &BoardJoinTaskV2,
    source: &str,
    project: &str,
    limits: Limits,
    view: &View,
    mapping: &BTreeMap<String, String>,
) -> Option<TaskEntry> {
    let qualify = |id: &str| AgentId::new(format!("{source}/{id}"));
    let (mut owner, mut status) = match row.state() {
        BoardJoinTaskState::Open if row.owner_agent_id.is_empty() => (None, TaskStatus::Open),
        BoardJoinTaskState::Claimed if valid_id(&row.owner_agent_id) => {
            (Some(qualify(&row.owner_agent_id)), TaskStatus::Claimed)
        }
        BoardJoinTaskState::Review if valid_id(&row.owner_agent_id) => {
            (Some(qualify(&row.owner_agent_id)), TaskStatus::Review)
        }
        BoardJoinTaskState::Done if valid_id(&row.owner_agent_id) => {
            (Some(qualify(&row.owner_agent_id)), TaskStatus::Done)
        }
        // ADR-0163 Amendment A: a card the person marked done or sent to Review names no agent.
        BoardJoinTaskState::Review if row.owner_agent_id.is_empty() => (None, TaskStatus::Review),
        BoardJoinTaskState::Done if row.owner_agent_id.is_empty() => (None, TaskStatus::Done),
        _ => return None,
    };
    if row.title.len() > limits.max_title_bytes
        || row.detail.len() > limits.max_body_bytes
        || row.depends_on.len() > limits.max_depends_on
        || (!row.creator_agent_id.is_empty() && !valid_id(&row.creator_agent_id))
        || row
            .anchor
            .as_ref()
            .is_some_and(|anchor| !valid_anchor(source, anchor))
        || limits
            .check_content(
                row.report_summary.as_deref().unwrap_or_default(),
                &row.report_refs,
            )
            .is_err()
    {
        return None;
    }
    let review = match &row.review {
        Some(metadata) => {
            // A person's Send to review names the person and no agent.
            let by_person = metadata.reporting_agent_id.is_empty()
                && !metadata.reported_by_user_id.is_empty()
                && metadata.reported_by_user_id.len() <= 256
                && !metadata.reported_by_user_id.chars().any(char::is_control);
            // The rules of the machine's own store (`Row::into_entry`), so what it holds can move.
            let valid_state = match metadata.state() {
                TaskReviewState::Pending => {
                    status == TaskStatus::Review
                        && metadata.reporting_agent_id == row.owner_agent_id
                        && metadata.reviewer_id.is_empty()
                        && metadata.decided_at_ms == 0
                }
                // t-6485: an accepted report stays with its card as the person reopens it and an agent claims it again.
                TaskReviewState::Accepted => {
                    !metadata.reviewer_id.is_empty()
                        && match status {
                            TaskStatus::Done => {
                                row.owner_agent_id.is_empty()
                                    || metadata.reporting_agent_id == row.owner_agent_id
                            }
                            TaskStatus::Open | TaskStatus::Claimed => true,
                            TaskStatus::Review => false,
                        }
                }
                // t-6675: a flow's review card is done once the person sent its work back.
                TaskReviewState::Returned => {
                    status != TaskStatus::Review && !metadata.reviewer_id.is_empty()
                }
                TaskReviewState::Unspecified => false,
            };
            if !valid_state
                || metadata.report_revision == 0
                || !agora_protocol::local_review::kept_note_ok(metadata)
                || !(by_person || valid_id(&metadata.reporting_agent_id))
                || metadata.reviewer_id.len() > 256
                || metadata.reviewer_id.chars().any(char::is_control)
                || row.report_summary.is_none()
            {
                return None;
            }
            let mut metadata = metadata.clone();
            if !by_person {
                metadata.reporting_agent_id =
                    qualify(&metadata.reporting_agent_id).as_str().to_owned();
            }
            Some(ReviewReport {
                metadata,
                refs: row.report_refs.clone(),
                parent: None,
            })
        }
        None if status != TaskStatus::Review && row.report_refs.is_empty() => None,
        None => return None,
    };
    if status == TaskStatus::Claimed {
        if !matches!(row.owner_run_id.len(), 0 | 16) {
            return None;
        }
        if !owner
            .as_ref()
            .is_some_and(|agent| live_run(view, source, project, agent, &row.owner_run_id))
        {
            owner = None;
            status = TaskStatus::Open;
        }
    } else if !row.owner_run_id.is_empty() {
        return None;
    }
    let link = |id: &String| TaskId::new(mapping[id].as_str());
    Some(TaskEntry {
        id: TaskId::new(mapping[&row.task_id].as_str()),
        project: project.to_owned(),
        title: row.title.clone(),
        detail: row.detail.clone(),
        depends_on: row.depends_on.iter().map(link).collect(),
        parent_task_id: row.parent_task_id.as_ref().map(link),
        status,
        owner,
        creator: (!row.creator_agent_id.is_empty()).then(|| qualify(&row.creator_agent_id)),
        summary: row.report_summary.clone(),
        review,
        fields: match &row.fields {
            Some(fields) => Some(agora_mesh::broker::transferred_task_fields(fields, source)?),
            None => None,
        },
        // ADR-0155 (t-2931 slice 3d-2): a review link maps as `parent_task_id` does (an unmapped one refuses the join), and S3 (a):
        // who held a joined task is not proven complete, so no agent may review it or, for a review task, the task it reviews.
        reviews: match &row.reviews {
            Some(reviewed) => Some(TaskId::new(mapping.get(reviewed)?.as_str())),
            None => None,
        },
        holders: agora_mesh::broker::Holders::new([], true),
        authors: if row.reviews.is_some() {
            agora_mesh::broker::Holders::new([], true)
        } else {
            Default::default()
        },
    })
}

pub(crate) struct Promoted {
    pub(crate) task_ids: Vec<BoardJoinTaskMapping>,
    pub(crate) lease_ids: Vec<BoardJoinLeaseMapping>,
    pub(crate) events: Vec<Body>,
}

impl Boards {
    /// Validate the complete graph and stage all imported rows and leases. The hub holds
    /// its own lock; the caller restores its checkpoint unless board/events/receipt commit.
    pub(crate) fn stage_promotion(
        &self,
        view: &View,
        source: &str,
        project: &str,
        snapshot: &BoardJoinV2Result,
        now_ms: u64,
    ) -> Option<Promoted> {
        if snapshot.source_node_id != source
            || snapshot.project_id != project
            || snapshot.board_revision == 0
            || snapshot.tasks.len() > MAX_JOIN_TASKS
            || snapshot
                .leases
                .iter()
                .map(|lease| lease.paths.len())
                .sum::<usize>()
                > MAX_JOIN_LEASES
            || snapshot.encoded_len()
                > agora_protocol::frame::DEFAULT_MAX_PAYLOAD.saturating_sub(4096)
        {
            return None;
        }
        // ADR-0155 (t-2931 slice 3d-2): the source machine's team, frozen for the transfer, installed at its version.
        let mut team = match &snapshot.team {
            Some(team) => Some(super::teams::joined_team(source, team)?),
            None => None,
        };
        let mut rows = BTreeMap::new();
        for row in &snapshot.tasks {
            if rows.insert(task_number(&row.task_id)?, row).is_some() {
                return None;
            }
        }
        let mut levels = BTreeMap::new();
        let mut children = BTreeMap::<u64, usize>::new();
        for (&number, row) in &rows {
            let mut deps = BTreeSet::new();
            for id in &row.depends_on {
                let id = task_number(id)?;
                if id >= number || !rows.contains_key(&id) || !deps.insert(id) {
                    return None;
                }
            }
            let level = if let Some(parent) = &row.parent_task_id {
                let parent = task_number(parent)?;
                let parent_level = *levels.get(&parent)?;
                let count = children.entry(parent).or_default();
                *count += 1;
                if parent_level >= MAX_TASK_TREE_LEVELS || *count > MAX_TASK_CHILDREN {
                    return None;
                }
                parent_level + 1
            } else {
                1
            };
            levels.insert(number, level);
        }
        let mut boards = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        let board = boards
            .entry(project.to_owned())
            .or_insert_with(|| Mesh::new(Limits::default()));
        self.sync(board, view, project, now_ms);
        // A team the board already writes (set on the hub since slice 3b, or another machine's joined one) is never replaced nor
        // moved back: the join with a team waits (fail closed, the machine keeps its board and team) until a merge rule exists. A
        // joined team with every role cleared (a positive version, no members) brings nothing to keep: there it joins as no team.
        if board.team(project).version() > 0 {
            if team.as_ref().is_some_and(|t| t.members().next().is_none()) {
                team = None;
            }
            if team.is_some() {
                return None;
            }
        }
        let limits = board.limits();
        let (before, existing) = board.export_tasks();
        // Only active cards use the destination's space. Archive rows still reserve their IDs.
        if self.check_board_growth(board, project, rows.len()).is_err() {
            return None;
        }
        // Future shared grants must not reuse a source alias that agents still hold.
        let mut first = before.max(self.number_floor);
        for batch in &snapshot.leases {
            if let Some(raw) = batch.lease_id.strip_prefix("l-") {
                let number: u64 = raw.parse().ok()?;
                if number == 0 || number >= u64::MAX / 2 || batch.lease_id != format!("l-{number}")
                {
                    return None;
                }
                first = first.max(number + 1);
            } else if !batch.lease_id.starts_with("legacy-") {
                return None;
            }
        }
        let next = first.checked_add(rows.len().try_into().ok()?)?;
        let mapping: BTreeMap<String, String> = rows
            .values()
            .zip(first..next)
            .map(|(row, id)| (row.task_id.clone(), format!("t-{id}")))
            .collect();
        if existing
            .iter()
            .any(|entry| task_number(entry.id.as_str()).is_some_and(|id| id >= before))
        {
            return None;
        }
        let entries = rows
            .values()
            .map(|row| entry(row, source, project, limits, view, &mapping))
            .collect::<Option<Vec<_>>>()?;
        let mut paths = BTreeSet::new();
        let held = board.live_leases(project, now_ms);
        let old_grants = board.live_lease_batches(project, now_ms);
        let mut batches = BTreeSet::new();
        let mut lease_ids = Vec::new();
        board.import_tasks(next, &entries);
        if let Some(team) = &team {
            board.install_team(project, team.clone());
        }
        for batch in &snapshot.leases {
            if !valid_id(&batch.lease_id)
                || !valid_id(&batch.agent_id)
                || !batches.insert(&batch.lease_id)
                || batch.run_id.len() != 16
                || batch.paths.is_empty()
                || batch.paths.len() > limits.max_lease_paths
            {
                return None;
            }
            if batch.expires_at_ms <= now_ms {
                continue;
            }
            let holder = AgentId::new(format!("{source}/{}", batch.agent_id));
            let ttl = batch.expires_at_ms - now_ms;
            if ttl > MAX_JOIN_LEASE_MS || !live_run(view, source, project, &holder, &batch.run_id) {
                return None;
            }
            for path in &batch.paths {
                let normalized = lease::normalize_acquire_path(path).ok()?;
                if held
                    .iter()
                    .any(|(held, _, _)| lease::paths_overlap(held, &normalized))
                    || !paths.insert(lease::fold_path(&normalized).into_owned())
                {
                    return None;
                }
            }
            if old_grants
                .iter()
                .any(|grant| grant.holder == holder && grant.id == batch.lease_id)
            {
                return None;
            }
            let shared_lease_id = board
                .lease_acquire(&holder, &batch.paths, ttl, now_ms)
                .ok()?;
            lease_ids.push(BoardJoinLeaseMapping {
                source_lease_id: batch.lease_id.clone(),
                shared_lease_id,
            });
        }
        board.pin_shared_board();
        let mut events = board.take_events();
        // The hub states the installed team (no writer): its copy, and the windows that understand a restatement, take it whole.
        if let Some(team) = &team {
            let whole = super::teams::project_team(project, team);
            events.push(Body::TeamChanged(agora_protocol::v1::TeamChanged {
                project_id: project.to_owned(),
                local_board_node_id: String::new(),
                team_version: whole.team_version,
                upserted: whole.members,
                full: true,
                grant: whole.grant,
                ..Default::default()
            }));
        }
        for (row, entry) in rows.values().zip(entries) {
            let id = entry.id.as_str();
            events.push(Body::TaskChanged(TaskChanged {
                task_id: id.to_owned(),
                project_id: project.to_owned(),
                title: entry.title,
                claimed_by_agent_id: entry
                    .owner
                    .as_ref()
                    .map_or_else(String::new, |owner| owner.as_str().to_owned()),
                done: entry.status == TaskStatus::Done,
                owner_redacted: false,
                flow_run: None,
                reviews: entry.reviews.as_ref().map(|id| id.as_str().to_owned()),
            }));
            if let Some(fields) = entry.fields {
                events.push(Body::TaskFieldsChanged(
                    agora_protocol::v1::TaskFieldsChanged {
                        project_id: project.to_owned(),
                        task_id: id.to_owned(),
                        fields: Some(fields),
                        purged: false,
                    },
                ));
            }
            if let Some(parent) = entry.parent_task_id {
                events.push(Body::TaskParentLinked(TaskParentLinked {
                    project_id: project.to_owned(),
                    task_id: id.to_owned(),
                    parent_task_id: parent.as_str().to_owned(),
                }));
            }
            if let Some(review) = entry.review {
                events.push(Body::TaskReviewChanged(TaskReviewChanged {
                    project_id: project.to_owned(),
                    task_id: id.to_owned(),
                    review: Some(review.metadata),
                }));
            }
            if let Some(anchor) = &row.anchor {
                events.push(crate::task_anchor::change(
                    project,
                    id,
                    Some(anchor.clone()),
                ));
            }
        }
        Some(Promoted {
            task_ids: mapping
                .into_iter()
                .map(|(source_task_id, shared_task_id)| BoardJoinTaskMapping {
                    source_task_id,
                    shared_task_id,
                })
                .collect(),
            lease_ids,
            events,
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use agora_mesh::broker::MAX_SHARED_ACTIVE_TASKS;
    use agora_protocol::v1::{board_edit::Edit, BoardTaskArchive};

    /// t-6675: a done review of returned work joins the shared board; one still waiting for a decision cannot say it is decided.
    #[test]
    fn a_done_review_of_returned_work_joins() {
        let mut row = BoardJoinTaskV2 {
            task_id: "t-1".into(),
            title: "review".into(),
            state: BoardJoinTaskState::Done as i32,
            owner_agent_id: "a".into(),
            report_summary: Some("read".into()),
            review: Some(agora_protocol::v1::TaskReview {
                report_revision: 1,
                reporting_agent_id: "a".into(),
                state: TaskReviewState::Returned as i32,
                reviewer_id: "owner".into(),
                decided_at_ms: 5,
                ..Default::default()
            }),
            ..Default::default()
        };
        let joins = |row: &BoardJoinTaskV2| {
            let mapping = [("t-1".to_string(), "t-1".to_string())].into();
            let view = View::default();
            entry(row, "one", "p", Limits::default(), &view, &mapping).is_some()
        };
        assert!(joins(&row));
        // ADR-0125 Amendment E: the person's words come along, within their bounds.
        for (note, taken) in [("again, please", true), ("a\u{7}", false)] {
            row.review.as_mut().unwrap().return_note = note.into();
            assert_eq!(joins(&row), taken, "{note:?}");
        }
        row.review.as_mut().unwrap().return_note.clear();
        row.state = BoardJoinTaskState::Review as i32;
        assert!(!joins(&row));
    }

    /// t-18378: cards the person marked done, sent to Review or reopened after an accept (ADR-0163) join as any other card, and the
    /// shared board that holds them is read back whole. One that says less than such a card refuses the move.
    #[test]
    fn cards_the_person_moved_by_hand_join() {
        let report = |state: TaskReviewState, agent: &str, user: &str| {
            let decided = state != TaskReviewState::Pending;
            Some(agora_protocol::v1::TaskReview {
                report_revision: 1,
                reported_at_ms: 5,
                reporting_agent_id: agent.into(),
                reported_by_user_id: user.into(),
                state: state as i32,
                reviewer_id: if decided {
                    "owner".into()
                } else {
                    String::new()
                },
                decided_at_ms: if decided { 6 } else { 0 },
                ..Default::default()
            })
        };
        let card = |state: BoardJoinTaskState, review: Option<agora_protocol::v1::TaskReview>| {
            BoardJoinTaskV2 {
                title: "work".into(),
                state: state as i32,
                report_summary: review.is_some().then(|| "please look".into()),
                review,
                ..Default::default()
            }
        };
        use BoardJoinTaskState::{Done, Open, Review};
        use TaskReviewState::{Accepted, Pending, Returned};
        let cards = [
            (card(Done, None), TaskStatus::Done),
            (
                card(Review, report(Pending, "", "owner")),
                TaskStatus::Review,
            ),
            (card(Done, report(Accepted, "", "owner")), TaskStatus::Done),
            (card(Done, report(Accepted, "a", "")), TaskStatus::Done),
            (card(Done, report(Returned, "a", "")), TaskStatus::Done),
            (card(Open, report(Returned, "", "owner")), TaskStatus::Open),
            (card(Open, report(Accepted, "a", "")), TaskStatus::Open),
        ];
        let mut snapshot = BoardJoinV2Result {
            source_node_id: "one".into(),
            project_id: "p".into(),
            board_revision: 1,
            tasks: cards.iter().map(|(card, _)| card.clone()).collect(),
            ..Default::default()
        };
        for (i, task) in snapshot.tasks.iter_mut().enumerate() {
            task.task_id = format!("t-{}", i + 1);
        }
        let boards = Boards::new();
        let view = View::default();
        let moved = boards
            .stage_promotion(&view, "one", "p", &snapshot, 1)
            .unwrap();
        let again = Boards::new();
        again.load("p", &boards.snapshot("p", 1).unwrap(), 1);
        for board in [&boards, &again] {
            for (i, (card, status)) in cards.iter().enumerate() {
                let source = format!("t-{}", i + 1);
                let id = moved.task_ids.iter().find(|m| m.source_task_id == source);
                let task = board
                    .board_task("p", &id.unwrap().shared_task_id)
                    .unwrap_or_else(|e| panic!("{source}: {e:?}"));
                assert_eq!((task.status, task.owner), (*status, None), "{source}");
                let reporter = task.review.map(|r| r.metadata.reporting_agent_id);
                let expected = card
                    .review
                    .as_ref()
                    .map(|r| match r.reporting_agent_id.as_str() {
                        "" => String::new(),
                        agent => format!("one/{agent}"),
                    });
                assert_eq!(reporter, expected, "{source}");
            }
        }
        for bad in [
            card(Review, None),
            card(Review, report(Pending, "", "")),
            card(Review, report(Pending, "", "a\u{7}")),
            card(Review, report(Pending, "a", "")),
            card(Review, report(Accepted, "", "owner")),
            card(Done, report(Pending, "", "owner")),
        ] {
            snapshot.tasks = vec![BoardJoinTaskV2 {
                task_id: "t-1".into(),
                ..bad
            }];
            assert!(
                Boards::new()
                    .stage_promotion(&view, "one", "p", &snapshot, 1)
                    .is_none(),
                "{:?}",
                snapshot.tasks
            );
        }
    }

    /// ADR-0155 (t-2931 slice 3d-2): a joined team is installed at its version and stated by the hub; a review link maps as a parent
    /// does; every joined task has unknown holders, so no agent may review it (S3 (a)); a team naming another machine, a link to a
    /// task the join does not bring, or a team at version 0 refuses the join.
    #[test]
    fn a_join_installs_its_team_and_maps_review_links() {
        let member = |node: &str, agent: &str, first: u8, role: agora_protocol::v1::TeamRole| {
            agora_protocol::v1::TeamMember {
                agent: Some(agora_protocol::v1::TeamAgentIdentity {
                    node_id: node.into(),
                    agent_id: agent.into(),
                    first_run_id: vec![first; 16],
                }),
                role: role as i32,
                bound_run_id: Vec::new(),
            }
        };
        let snapshot = BoardJoinV2Result {
            source_node_id: "one".into(),
            project_id: "p".into(),
            board_revision: 1,
            tasks: (1..=2)
                .map(|id| BoardJoinTaskV2 {
                    task_id: format!("t-{id}"),
                    title: "fixture".into(),
                    state: BoardJoinTaskState::Open as i32,
                    reviews: (id == 2).then(|| "t-1".to_string()),
                    ..Default::default()
                })
                .collect(),
            team: Some(agora_protocol::v1::ProjectTeam {
                grant: None,
                refused_by: Vec::new(),
                team_version: 3,
                project_id: "p".into(),
                local_board_node_id: "one".into(),
                members: vec![member("one", "a", 1, agora_protocol::v1::TeamRole::Leader)],
            }),
            ..Default::default()
        };
        let view = View::default();
        for bad in [
            {
                let mut s = snapshot.clone();
                s.team.as_mut().unwrap().members[0] =
                    member("two", "a", 1, agora_protocol::v1::TeamRole::Leader);
                s
            },
            {
                let mut s = snapshot.clone();
                s.tasks[1].reviews = Some("t-9".into());
                s
            },
            // t-6162 follow-up: the same for a parent or a dependency the join does not bring (the node leaves such links out).
            {
                let mut s = snapshot.clone();
                s.tasks[1].parent_task_id = Some("t-9".into());
                s
            },
            {
                let mut s = snapshot.clone();
                s.tasks[1].depends_on = vec!["t-0".into()];
                s
            },
            {
                let mut s = snapshot.clone();
                s.team.as_mut().unwrap().team_version = 0;
                s
            },
        ] {
            assert!(
                Boards::new()
                    .stage_promotion(&view, "one", "p", &bad, 1)
                    .is_none(),
                "{bad:?}"
            );
        }
        let boards = Boards::new();
        let accepted = boards
            .stage_promotion(&view, "one", "p", &snapshot, 1)
            .unwrap();
        assert_eq!(accepted.task_ids.len(), 2);
        let team = boards.team("p");
        assert_eq!((team.version(), team.members().count()), (3, 1));
        assert!(accepted.events.iter().any(|b| matches!(
            b,
            Body::TeamChanged(c) if c.full && c.team_version == 3 && c.local_board_node_id.is_empty()
        )));
        let shared = |source: &str| {
            accepted
                .task_ids
                .iter()
                .find(|m| m.source_task_id == source)
                .unwrap()
                .shared_task_id
                .clone()
        };
        let stored: serde_json::Value =
            serde_json::from_slice(&boards.snapshot("p", 1).unwrap()).unwrap();
        let row = |id: &str| {
            stored["tasks"]
                .as_array()
                .unwrap()
                .iter()
                .find(|t| t["id"] == id)
                .unwrap()
                .clone()
        };
        assert_eq!(
            row(&shared("t-2"))["reviews"],
            serde_json::json!(shared("t-1"))
        );
        assert!(accepted
            .events
            .iter()
            .any(|b| matches!(b, Body::TaskChanged(c)
            if c.task_id == shared("t-2") && c.reviews == Some(shared("t-1")))));
        for id in [shared("t-1"), shared("t-2")] {
            assert_eq!(
                row(&id)["holders"]["overflow"],
                true,
                "S3 (a): who held it is unknown"
            );
        }
        assert_eq!(row(&shared("t-2"))["authors"]["overflow"], true);
        // agora-ac's F1: a board that already writes a team (here the first machine's, at 3) takes no other team, and never moves
        // its own back: another machine's join with a team waits; the same join without one is taken.
        let mut other = snapshot.clone();
        other.source_node_id = "two".into();
        let theirs = other.team.as_mut().unwrap();
        theirs.local_board_node_id = "two".into();
        theirs.team_version = 1;
        theirs.members = vec![member("two", "b", 2, agora_protocol::v1::TeamRole::Leader)];
        assert!(boards
            .stage_promotion(&view, "two", "p", &other, 2)
            .is_none());
        // Its roles all cleared (a positive version, no members), it joins as no team: nothing to keep.
        let mut cleared = other.clone();
        cleared.team.as_mut().unwrap().members.clear();
        let taken = Boards::new();
        taken
            .stage_promotion(&view, "one", "p", &snapshot, 1)
            .unwrap();
        let joined = taken
            .stage_promotion(&view, "two", "p", &cleared, 2)
            .unwrap();
        assert!(!joined
            .events
            .iter()
            .any(|b| matches!(b, Body::TeamChanged(_))));
        assert_eq!(taken.team("p").version(), 3);
        // On a board with no team a cleared one keeps its positive version (ADR-0155).
        let mut alone = cleared.clone();
        alone.source_node_id = "one".into();
        alone.team.as_mut().unwrap().local_board_node_id = "one".into();
        let fresh = Boards::new();
        fresh.stage_promotion(&view, "one", "p", &alone, 1).unwrap();
        // t-19147: on a hub whose numbers jumped ahead, a machine's own cards come in beyond the floor too.
        let ahead = Boards::numbered_from(2000)
            .stage_promotion(&view, "one", "p", &alone, 1)
            .unwrap();
        assert!(ahead
            .task_ids
            .iter()
            .all(|m| m.shared_task_id.as_str() >= "t-2000" && m.shared_task_id.len() == 6));
        assert_eq!(
            (fresh.team("p").version(), fresh.team("p").members().count()),
            (1, 0)
        );
        let team = boards.team("p");
        assert_eq!(team.version(), 3);
        assert!(team.members().all(|(who, _)| who.node.as_str() == "one"));
        other.team = None;
        assert!(boards
            .stage_promotion(&view, "two", "p", &other, 2)
            .is_some());
        assert_eq!(boards.team("p").version(), 3);
    }

    #[test]
    fn archiving_a_done_task_makes_room_for_one_more_promoted_task() {
        let boards = Boards::new();
        let view = View::default();
        let mut snapshot = BoardJoinV2Result {
            source_node_id: "one".into(),
            project_id: "p".into(),
            board_revision: 1,
            tasks: (1..=MAX_JOIN_TASKS + 1)
                .map(|id| BoardJoinTaskV2 {
                    fields: None,
                    task_id: format!("t-{id}"),
                    state: BoardJoinTaskState::Open as i32,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        assert!(boards
            .stage_promotion(&view, "one", "p", &snapshot, 1)
            .is_none());
        snapshot.tasks.pop();
        snapshot.tasks[0].state = BoardJoinTaskState::Done as i32;
        snapshot.tasks[0].owner_agent_id = "worker".into();
        let moved = boards
            .stage_promotion(&view, "one", "p", &snapshot, 1)
            .unwrap();
        assert_eq!(moved.task_ids.len(), MAX_JOIN_TASKS);
        let done_id = &moved.task_ids[0].shared_task_id;
        snapshot.source_node_id = "two".into();
        assert!(boards
            .stage_promotion(&view, "two", "p", &snapshot, 1)
            .is_some());
        let active_count = || boards.by_project.lock().unwrap()["p"].active_task_count("p");
        assert_eq!(active_count(), MAX_SHARED_ACTIVE_TASKS);
        let before = boards.snapshot("p", 1).unwrap();
        snapshot.source_node_id = "three".into();
        snapshot.tasks.truncate(1);
        snapshot.tasks[0].state = BoardJoinTaskState::Open as i32;
        snapshot.tasks[0].owner_agent_id.clear();
        assert!(boards
            .stage_promotion(&view, "three", "p", &snapshot, 1)
            .is_none());
        assert_eq!(boards.snapshot("p", 1).unwrap(), before);

        assert_eq!(
            boards.board_task("p", done_id).unwrap().status,
            TaskStatus::Done
        );
        boards
            .edit_board(
                &view,
                "p",
                "owner",
                Edit::Archive(BoardTaskArchive {
                    task_id: done_id.clone(),
                    archived: true,
                }),
                2,
            )
            .unwrap();
        assert_eq!(active_count(), MAX_SHARED_ACTIVE_TASKS - 1);

        let moved = boards
            .stage_promotion(&view, "three", "p", &snapshot, 3)
            .unwrap();
        assert_eq!(moved.task_ids.len(), 1);
        let new_id = &moved.task_ids[0].shared_task_id;
        assert_ne!(new_id, done_id);
        assert_eq!(active_count(), MAX_SHARED_ACTIVE_TASKS);
        assert_eq!(
            boards.board_task("p", new_id).unwrap().status,
            TaskStatus::Open
        );
        let archived = boards.board_task("p", done_id).unwrap();
        assert_eq!(archived.status, TaskStatus::Done);
        assert!(archived.fields.unwrap().archived);
    }
}
