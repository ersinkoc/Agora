//! Shared task detail, claim control and the board's bounded history view (ADR-0148).

use super::*;
use crate::projection::snap::Snap;
use agora_mesh::broker::TaskStatus;
use agora_protocol::v1::{
    TaskHistoryEntry, TaskHistoryKind as Kind, TaskHistoryRecorded, TaskRead, TaskReadResult,
    TaskReviewState, TaskTakeBack,
};
use agora_protocol::{Error, ErrorCode};

use std::collections::{BTreeMap, VecDeque};

const PER_TASK: usize = 100;
const PER_BOARD: usize = 1024;

#[derive(Default, Debug, PartialEq)]
pub(super) struct History(BTreeMap<String, VecDeque<(String, TaskHistoryEntry)>>);

impl crate::projection::snap::Snap for History {
    fn put(&self, out: &mut Vec<u8>) {
        self.0.put(out);
    }
    fn get(r: &mut crate::projection::snap::Reader) -> Option<Self> {
        Snap::get(r).map(Self)
    }
}

impl History {
    pub(super) fn apply(&mut self, event: &Event) {
        let Some(Body::TaskHistoryRecorded(record)) = &event.body else {
            return;
        };
        if event.producer_id != RESERVED_HUB_ID {
            return;
        }
        let Some(entry) = &record.entry else { return };
        let rows = self.0.entry(record.project_id.clone()).or_default();
        if rows.iter().filter(|(id, _)| id == &record.task_id).count() >= PER_TASK {
            if let Some(index) = rows.iter().position(|(id, _)| id == &record.task_id) {
                rows.remove(index);
            }
        }
        if rows.len() >= PER_BOARD {
            rows.pop_front();
        }
        rows.push_back((record.task_id.clone(), entry.clone()));
    }

    /// t-18379: every agent card `task`'s history names (a hub-wide `node/agent` only: never the flow's own name or a person), and whether
    /// that history may be cut short (it keeps the last rows only).
    pub(super) fn agents_of(&self, project: &str, task: &str) -> (Vec<String>, bool) {
        let rows: Vec<&TaskHistoryEntry> = self.for_task(project, task).collect();
        let cut = rows.len() >= PER_TASK;
        let agents = rows
            .iter()
            .flat_map(|e| [&e.actor_agent_id, &e.assignee_agent_id])
            .filter(|a| crate::board::qualified_holder(a))
            .cloned()
            .collect();
        (agents, cut)
    }

    pub(super) fn for_task<'a>(
        &'a self,
        project: &str,
        task: &'a str,
    ) -> impl DoubleEndedIterator<Item = &'a TaskHistoryEntry> {
        self.0
            .get(project)
            .into_iter()
            .flat_map(|rows| rows.iter())
            .filter(move |(id, _)| id == task)
            .map(|(_, entry)| entry)
    }
}

fn invalid(field: &str) -> Error {
    Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field)
}

fn missing(task: &str) -> Error {
    Error::new(ErrorCode::TaskNotFound).with("task_id", task)
}

fn board_error() -> Error {
    Error::new(ErrorCode::Internal).with("incident_id", "board.store")
}

fn ids(project: &str, task: &str) -> Result<(), Error> {
    if project.is_empty() {
        return Err(invalid("project_id"));
    }
    if task.is_empty() || task.len() > 128 {
        return Err(invalid("task_id"));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn history(
    project: &str,
    task: &str,
    kind: Kind,
    at_ms: u64,
    user: &str,
    agent: &str,
    assignee: &str,
    text: &str,
) -> Body {
    // The full report remains in Review. Keep the read comfortably below the frame limit.
    let mut text = agora_core::text::visible(text);
    text.truncate(text.floor_char_boundary(2048));
    Body::TaskHistoryRecorded(TaskHistoryRecorded {
        project_id: project.to_owned(),
        task_id: task.to_owned(),
        entry: Some(TaskHistoryEntry {
            reason: 0,
            kind: kind as i32,
            at_ms,
            actor_user_id: user.to_owned(),
            actor_agent_id: agent.to_owned(),
            assignee_agent_id: assignee.to_owned(),
            text,
        }),
    })
}

impl Hub {
    pub(crate) fn task_read(
        &self,
        request: &TaskRead,
        scope: Option<&crate::scope::Scope>,
        now_ms: u64,
    ) -> Result<TaskReadResult, Error> {
        ids(&request.project_id, &request.task_id)?;
        let project = agora_core::fold_project_id(&request.project_id);
        if scope.is_some_and(|scope| !scope.has_shared_project(&project)) {
            return Err(Error::new(ErrorCode::AuthForbidden).with("action", "TaskRead"));
        }
        let mut g = self.lock();
        let (_, notices) = self.restore_board(&mut g, &project, now_ms)?;
        for notice in &notices {
            crate::server::board_notice(self, notice);
        }
        let task = self.boards.board_task(&project, &request.task_id)?;
        let mut rows: Vec<_> = g
            .task_history
            .for_task(&project, &request.task_id)
            .cloned()
            .collect();
        if let Some(scope) = scope {
            for entry in &mut rows {
                // ADR-0156 slice 3 (t-3205 S8): the holder's checkpoint stays the owner's, as the card's does (scope.rs): a scoped
                // window sees that one was recorded, and when, never its words.
                if entry.kind() == Kind::Checkpoint {
                    entry.text.clear();
                }
                // t-3205 S11b (agora-ac's Q2): a hand-on's line names the leader and the owner it acted for, which stay the owner's as
                // the card's last hand-on does (scope.rs): a scoped window sees that the task was handed on, and when.
                if entry.kind() == Kind::Transferred {
                    entry.text.clear();
                    entry.actor_user_id.clear();
                }
                for agent in [&mut entry.actor_agent_id, &mut entry.assignee_agent_id] {
                    if !agent.is_empty() && !scope.shared_agent_visible(agent, &project) {
                        agent.clear();
                        entry.text.clear();
                    }
                }
            }
        }
        // t-18379: for a card held behind, the claim the log shows, never the board's older one.
        let claimed = if self.boards.is_behind(&project, &request.task_id) {
            crate::board::logged_holder(&g.view, &project, &request.task_id).is_some()
        } else {
            task.status == TaskStatus::Claimed
        };
        let claim_revision = if scope.is_none() && claimed {
            g.view
                .tasks
                .get(&format!("{project}/{}", request.task_id))
                .and_then(|row| row.board_revision)
                .unwrap_or_default()
        } else {
            0
        };
        let mut detail = agora_core::text::visible(&task.detail);
        detail.truncate(detail.floor_char_boundary(16 * 1024));
        Ok(TaskReadResult {
            detail,
            depends_on: task
                .depends_on
                .into_iter()
                .map(|id| id.as_str().to_owned())
                .collect(),
            history: rows,
            claim_revision,
        })
    }

    pub(crate) fn task_take_back(
        &self,
        actor: &str,
        request: &TaskTakeBack,
        now_ms: u64,
    ) -> Result<(), Error> {
        ids(&request.project_id, &request.task_id)?;
        let project = agora_core::fold_project_id(&request.project_id);
        let mut g = self.lock();
        if self.superseded().is_some() {
            return Err(
                Error::new(ErrorCode::BoardUnavailable).with("project_id", project.as_ref())
            );
        }
        let (key, notices) = self.restore_board(&mut g, &project, now_ms)?;
        for notice in &notices {
            crate::server::board_notice(self, notice);
        }
        if !self.boards.github_board_ready(&g.view, &project, now_ms) {
            return Err(
                Error::new(ErrorCode::BoardUnavailable).with("project_id", project.as_ref())
            );
        }
        let claim_revision = request.claim_revision;
        // t-18379: a card held behind is taken back only from the claim the log shows: never a report waiting for its review.
        if self.boards.is_behind(&project, &request.task_id)
            && crate::board::logged_holder(&g.view, &project, &request.task_id).is_none()
        {
            return Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "task_state"));
        }
        let row = g
            .view
            .tasks
            .get(&format!("{project}/{}", request.task_id))
            .filter(|row| row.board_revision.is_some())
            .ok_or_else(|| missing(&request.task_id))?;
        let owner = row.owner.clone();
        let entry = history(
            &project,
            &request.task_id,
            Kind::TakenBack,
            now_ms,
            actor,
            "",
            &owner,
            "",
        );
        let owed = self
            .take_back_setting(&owner, &project, &request.task_id, claim_revision, false)
            .map_err(|_| board_error())?;
        // t-18379: a card held behind takes the log's word first, in memory, right before the Take back that is checked against it and
        // stored with it; a refused Take back puts the board back.
        let before = self
            .boards
            .is_behind(&project, &request.task_id)
            .then(|| self.boards.checkpoint(&project));
        let history = g.task_history.agents_of(&project, &request.task_id);
        if before.is_some()
            && !self
                .boards
                .adopt(&g.view, &project, &request.task_id, history)
        {
            if let Some(before) = before {
                self.boards.restore(&project, before);
            }
            return Err(Error::new(ErrorCode::TaskNotOpen)
                .with("task_id", request.task_id.as_str())
                .with("reason", "behind"));
        }
        let result = self.release_shared_claim(
            &mut g,
            &project,
            &key,
            &request.task_id,
            &owner,
            claim_revision,
            entry,
            owed.as_slice(),
            now_ms,
        );
        if result.is_ok() {
            self.send_take_back(&mut g, &owner, (&project, &request.task_id), now_ms);
        } else if let Some(before) = before {
            self.boards.restore(&project, before);
        }
        drop(g);
        result
    }

    #[allow(clippy::too_many_arguments)]
    fn release_shared_claim(
        &self,
        g: &mut Inner,
        project: &str,
        key: &str,
        task: &str,
        owner: &str,
        claim_revision: u64,
        entry: Body,
        settings: &[(String, Vec<u8>)],
        now_ms: u64,
    ) -> Result<(), Error> {
        let row = g
            .view
            .tasks
            .get(&format!("{project}/{task}"))
            .filter(|row| row.board_revision.is_some())
            .ok_or_else(|| missing(task))?;
        if row.owner.is_empty() || row.done {
            return Err(invalid("task_state"));
        }
        // The claim's number above says the same already, as each claim has its own: a second guard, so no test turns red without it.
        if row.owner != owner {
            return Err(Error::new(ErrorCode::TaskNotOwner).with("task_id", task));
        }
        if claim_revision == 0 || row.board_revision != Some(claim_revision) {
            return Err(invalid("claim_revision"));
        }
        let before = self.boards.checkpoint(project);
        let mut events = self.boards.take_back(project, task, owner)?;
        let taken_back = matches!(&entry, Body::TaskHistoryRecorded(record) if record.entry.as_ref().is_some_and(|entry| entry.kind() == Kind::TakenBack));
        // Only the person's own, unless a flow draws a way for it: a give that never reached its agent leaves its card in To do.
        if taken_back && !self.flow_keeps_taken_back(project, task) {
            events.append(&mut self.boards.to_backlog(project, task));
        }
        if matches!(&entry, Body::TaskHistoryRecorded(record) if record.entry.as_ref().is_some_and(|entry| matches!(entry.kind(), Kind::TakenBack | Kind::DispatchFailed)))
        {
            events.push(crate::task_anchor::change(project, task, None));
        }
        events.push(entry);
        // ADR-0109: a kept hand-over of the card would reach its receiver as new work after the take-back.
        let mut never_sent = Vec::new();
        if taken_back {
            let (lines, ended) = self.kept_handoffs_ended(g, project, task, now_ms);
            events.extend(lines);
            never_sent = ended;
        }
        let provenance = crate::dispatch_ref::key(project, task);
        let (removed, mut closed) = Self::never_sent_closed(&never_sent);
        closed.extend_from_slice(settings);
        if self
            .store_board(
                g,
                project,
                key,
                events,
                (&closed, Some(removed.as_deref().unwrap_or(&provenance))),
                now_ms,
            )
            .is_err()
        {
            self.boards.restore(project, before);
            return Err(board_error());
        }
        self.drop_never_sent(g, &never_sent, Some(&provenance));
        // t-18528: the record of a give's claim goes with the claim; one left behind could release nothing (its revision is gone).
        if let Err(e) = crate::dispatch_ref::forget_claim(self.store(), project, task) {
            crate::log_line!("dispatch claim record not forgotten: {e:?}");
        }
        Ok(())
    }

    pub(super) fn release_failed_dispatch(
        &self,
        g: &mut Inner,
        node: &str,
        call: &agora_protocol::v1::BoardCall,
        project: &str,
        key: &str,
        now_ms: u64,
    ) -> crate::board::Answer {
        let result = (|| {
            let args = serde_json::from_str::<serde_json::Value>(&call.arguments_json)
                .map_err(|_| invalid("arguments_json"))?;
            let task = args["task_id"].as_str().ok_or_else(|| invalid("task_id"))?;
            ids(project, task)?;
            let agent = crate::projection::qualified(node, &call.from_agent);
            // t-18337: a machine whose claim got no answer knows no revision. It names the give by the digest of its reference, and typed
            // nothing. A claim that is not found may still be on its way, so the machine asks again.
            // t-18528: a person's or a leader's give with a reference is found by the record its claim wrote.
            let mut by_record = false;
            let revision = match args["dispatch_digest"].as_str() {
                Some(digest) => match self.claim_of_give(project, task, digest) {
                    Some(revision) => revision,
                    None => {
                        by_record = true;
                        crate::dispatch_ref::unanswered_claim(
                            self.store(),
                            project,
                            task,
                            digest,
                            &agent,
                        )
                        .ok()
                        .flatten()
                        .ok_or_else(|| missing(task))?
                    }
                },
                None => args["claim_revision"]
                    .as_str()
                    .and_then(|s| s.parse().ok())
                    .ok_or_else(|| invalid("claim_revision"))?,
            };
            if !g
                .view
                .agents
                .get(&agent)
                .is_some_and(|agent| agent.project_id == project)
            {
                return Err(missing(task));
            }
            let mut entry = history(
                project,
                task,
                Kind::DispatchFailed,
                now_ms,
                "",
                &agent,
                "",
                "",
            );
            // Only the node's typed field is evidence. The guarded release below commits the line with the claim.
            if let Body::TaskHistoryRecorded(record) = &mut entry {
                if let Some(line) = &mut record.entry {
                    line.reason = call.dispatch_failure_reason() as i32;
                }
            }
            // ADR-0156 slice 3 (t-3205 S8b): a transfer whose prompt could not be sent gives the task back, and its receipt goes in the
            // same commit, so a retry is refused at the claim revision and never replays a move the board no longer holds.
            // t-3205 S11b: in either book, the owner's or the leader's (whose row keeps each receipt's grant version).
            let mut settings: Vec<(String, Vec<u8>)> = Vec::new();
            for book in [
                super::task_transfer::Book::Owner,
                super::task_transfer::Book::Leader { grant_version: 0 },
            ] {
                let kept = super::task_transfer::kept(self.store(), project, task, book).map_err(
                    |_| Error::new(ErrorCode::Internal).with("incident_id", "board.store"),
                )?;
                let (left, gone) = kept.without_outcome(revision);
                if gone {
                    settings.push(super::task_transfer::kept_row(project, task, &left, book));
                }
            }
            // t-16033, t-16103, t-16122: in one commit with the release, or the flow would read the open card as given back.
            use agora_protocol::v1::DispatchFailureReason::{
                Expired, FlowStopped, NotDelivered, Refused,
            };
            let reason = call.dispatch_failure_reason();
            let put_back = if matches!(reason, Expired | FlowStopped | Refused | NotDelivered) {
                let before = self.boards.checkpoint(project);
                self.put_at_untyped_give(project, task, &agent, reason, revision, now_ms)
                    .map(|(sha256, paused)| (sha256, paused, before))
            } else {
                None
            };
            let released = self.release_shared_claim(
                g, project, key, task, &agent, revision, entry, &settings, now_ms,
            );
            match (&released, put_back) {
                (Ok(()), Some((_, true, _))) => {
                    self.paused_at_untyped_give(project, task)
                }
                (Ok(()), Some((sha256, false, _))) if reason == Refused => {
                    crate::log_line!(
                        "flow: {project}: task {task}: {agent} could not take its prompt; back at the flow's give"
                    );
                    self.untyped_give_waits(project, sha256, task, now_ms);
                }
                (Ok(()), Some((_, false, _))) if reason == NotDelivered => {}
                // Not paused: the word is about an earlier start of the flow, or the flow's end has passed here too.
                (Ok(()), Some((_, false, _))) if reason == FlowStopped => crate::log_line!(
                    "flow: {project}: task {task}: {agent}'s machine had stopped the flow before the prompt went out; back at the flow's give"
                ),
                (Ok(()), Some((_, false, _))) => crate::log_line!(
                    "flow: {project}: task {task}: the flow's time was over on {agent}'s machine before the prompt went out; back at the flow's give"
                ),
                (Err(_), Some((_, _, before))) => self.boards.restore(project, before),
                (_, None) => {}
            }
            // t-18528: the claim is given back; what named it goes too.
            if by_record && released.is_ok() {
                if let Err(e) = crate::dispatch_ref::forget(self.store(), project, task) {
                    crate::log_line!("dispatch provenance not forgotten: {e:?}");
                }
            }
            released
        })();
        let is_error = result.is_err();
        let result = match result {
            Ok(()) => agora_mesh::mcp::ok_tool_result(&serde_json::json!({"ok":true})),
            Err(e) => agora_mesh::mcp::protocol_error_result(&e),
        };
        crate::board::answer(crate::board::Verdict::Done { result, is_error })
    }

    /// Build audit history from transitions the board actually took. Owner edits and guarded releases
    /// include a more specific history entry in the same transaction.
    pub(super) fn board_history(
        &self,
        view: &View,
        project: &str,
        events: &[Body],
        now_ms: u64,
    ) -> Vec<Body> {
        let noted: std::collections::BTreeSet<_> = events
            .iter()
            .filter_map(|body| match body {
                Body::TaskHistoryRecorded(event) => Some(event.task_id.as_str()),
                _ => None,
            })
            .collect();
        let mut rows = Vec::new();
        let mut observed = std::collections::BTreeMap::new();
        for body in events {
            match body {
                Body::TaskHistoryRecorded(_) => {}
                Body::TaskChanged(change) if !noted.contains(change.task_id.as_str()) => {
                    let before = view
                        .tasks
                        .get(&format!("{project}/{}", change.task_id))
                        .filter(|row| row.board_revision.is_some());
                    let prior = observed
                        .insert(
                            change.task_id.as_str(),
                            (change.claimed_by_agent_id.as_str(), change.done),
                        )
                        .or_else(|| before.map(|row| (row.owner.as_str(), row.done)));
                    let actor = change.claimed_by_agent_id.as_str();
                    let kind = match prior {
                        None if actor.is_empty() => Kind::Created,
                        None => Kind::Claimed,
                        Some((_, false)) if change.done => Kind::Completed,
                        Some((old, _)) if !old.is_empty() && actor.is_empty() => Kind::Released,
                        Some((old, _)) if old != actor => Kind::Claimed,
                        _ => continue,
                    };
                    let row = matches!(kind, Kind::Created | Kind::Completed | Kind::Released)
                        .then(|| self.boards.board_task(project, &change.task_id).ok())
                        .flatten();
                    let actor = match kind {
                        Kind::Released => prior.map_or("", |(owner, _)| owner),
                        Kind::Created => row
                            .as_ref()
                            .and_then(|r| r.creator.as_ref())
                            .map_or("", |a| a.as_str()),
                        _ => actor,
                    };
                    let text = row
                        .as_ref()
                        .and_then(|r| {
                            if kind == Kind::Released {
                                r.fields.as_ref().map(|f| f.release_reason.as_str())
                            } else {
                                r.summary.as_deref()
                            }
                        })
                        .unwrap_or_default();
                    // Review emits its own acceptance/return event with the person's identity.
                    if events.iter().any(|e| matches!(e, Body::TaskReviewChanged(e)
                        if e.task_id == change.task_id && e.review.as_ref().is_some_and(|review|
                        matches!(review.state(), TaskReviewState::Accepted | TaskReviewState::Returned))))
                    {
                        continue;
                    }
                    rows.push(history(
                        project,
                        &change.task_id,
                        kind,
                        now_ms,
                        "",
                        actor,
                        "",
                        text,
                    ));
                }
                Body::TaskReviewChanged(change) => {
                    let Some(review) = &change.review else {
                        continue;
                    };
                    if view
                        .task_reviews
                        .get(&format!("{project}/{}", change.task_id))
                        == Some(review)
                    {
                        continue;
                    }
                    let (kind, text) = match review.state() {
                        // ADR-0163 Amendment A: a person's Send to review writes its own row; no agent completed anything.
                        TaskReviewState::Pending if !review.reported_by_user_id.is_empty() => {
                            continue
                        }
                        TaskReviewState::Pending => (
                            Kind::Completed,
                            self.boards
                                .board_task(project, &change.task_id)
                                .ok()
                                .and_then(|task| task.summary)
                                .unwrap_or_default(),
                        ),
                        TaskReviewState::Accepted => (Kind::Accepted, String::new()),
                        // ADR-0169 Amendment F: a flow took it back, which its own REOPENED line says; no person returned anything.
                        TaskReviewState::Returned
                            if review
                                .reviewer_id
                                .starts_with(agora_mesh::broker::Mesh::FLOW_DECIDER) =>
                        {
                            continue
                        }
                        TaskReviewState::Returned => (Kind::Returned, review.return_note.clone()),
                        TaskReviewState::Unspecified => continue,
                    };
                    rows.push(history(
                        project,
                        &change.task_id,
                        kind,
                        now_ms,
                        &review.reviewer_id,
                        &review.reporting_agent_id,
                        "",
                        &text,
                    ));
                }
                Body::HandoffCreated(change) if !change.task_id.is_empty() => {
                    rows.push(history(
                        project,
                        &change.task_id,
                        Kind::HandedOff,
                        now_ms,
                        "",
                        &change.from_agent_id,
                        &change.to_agent_id,
                        &change.summary,
                    ));
                }
                Body::TaskFieldsChanged(change)
                    if !noted.contains(change.task_id.as_str())
                        && change.fields.as_ref().is_some_and(|fields| fields.archived)
                        && !view
                            .archived_tasks
                            .contains_key(&format!("{project}/{}", change.task_id)) =>
                {
                    rows.push(history(
                        project,
                        &change.task_id,
                        Kind::Archived,
                        now_ms,
                        "",
                        "",
                        "",
                        "",
                    ));
                }
                _ => {}
            }
        }
        rows
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::board::Verdict;
    use agora_protocol::v1::{
        board_edit::Edit, AgentStarted, BoardCall, BoardEdit, BoardTaskCreate, CheckoutDiscovered,
    };
    use serde_json::json;

    fn board() -> Hub {
        board_using(SqliteStore::open_in_memory().unwrap())
    }

    fn board_using(store: SqliteStore) -> Hub {
        for (node, run) in [("alpha", 1), ("beta", 2)] {
            let bodies = [
                Body::CheckoutDiscovered(CheckoutDiscovered {
                    project_id: "p".into(),
                    checkout_id: "c".into(),
                    node_id: node.into(),
                    path: "/p".into(),
                }),
                Body::AgentStarted(AgentStarted {
                    project_id: "p".into(),
                    node_id: node.into(),
                    agent_id: "a".into(),
                    kind: "fixture".into(),
                    run_id: vec![run; 16],
                    ..Default::default()
                }),
            ];
            for (seq, body) in (1..).zip(bodies) {
                let event = Event {
                    producer_id: node.into(),
                    seq,
                    at_ms: 10,
                    body: Some(body),
                };
                store.append(node, seq, 10, &event.encode_to_vec()).unwrap();
            }
        }
        let hub = Hub::open(store).unwrap();
        for node in ["alpha", "beta"] {
            hub.node_link_opened(node, Vec::new(), 20).unwrap();
        }
        hub
    }

    fn call(
        hub: &Hub,
        node: &str,
        tool: &str,
        arguments: serde_json::Value,
        reference: Vec<u8>,
    ) -> crate::board::Answer {
        hub.board_call(
            node,
            &BoardCall {
                project_id: "p".into(),
                from_agent: "a".into(),
                tool: tool.into(),
                arguments_json: arguments.to_string(),
                dispatch_ref: reference,
                from_run_id: vec![if node == "alpha" { 1 } else { 2 }; 16],
                ..Default::default()
            },
            25,
        )
    }

    fn ok(answer: crate::board::Answer) {
        assert!(
            matches!(
                answer.verdict,
                Verdict::Done {
                    is_error: false,
                    ..
                }
            ),
            "{:?}",
            answer.verdict
        );
    }

    #[test]
    fn history_read_and_stale_failed_dispatch_are_guarded() {
        let hub = board();
        let task = hub
            .board_edit(
                "owner",
                BoardEdit {
                    project_id: "p".into(),
                    edit: Some(Edit::Create(BoardTaskCreate {
                        title: "Work".into(),
                        detail: "Read this".into(),
                        ..Default::default()
                    })),
                },
                21,
            )
            .unwrap();
        let request = TaskRead {
            project_id: "p".into(),
            task_id: task.clone(),
        };
        let read = || hub.task_read(&request, None, 25).unwrap();
        let before = read();
        assert_eq!(before.detail, "Read this");
        assert_eq!(before.history[0].actor_user_id, "owner");
        ok(call(
            &hub,
            "alpha",
            "task_claim",
            json!({"task_id":task}),
            vec![],
        ));
        ok(call(
            &hub,
            "alpha",
            agora_mesh::mcp::TASK_RELEASE_TOOL,
            json!({"task_id":task, "reason":"Earlier note"}),
            vec![],
        ));
        ok(call(
            &hub,
            "alpha",
            "task_claim",
            json!({"task_id":task}),
            vec![],
        ));
        let before_replace = read().history.len();
        assert_eq!(
            hub.view().0.tasks[&format!("p/{task}")]
                .fields
                .as_ref()
                .unwrap()
                .release_reason,
            "Earlier note"
        );
        let old = read().claim_revision;
        assert_ne!(old, 0);
        let scope =
            crate::scope::Scope::from_view(["beta/p".into()].into_iter().collect(), &hub.view().0);
        let scoped = hub.task_read(&request, Some(&scope), 25).unwrap();
        assert_eq!(scoped.claim_revision, 0);
        assert!(scoped.history.last().unwrap().actor_agent_id.is_empty());
        assert!(read()
            .history
            .iter()
            .any(|entry| entry.text == "Earlier note"));
        assert!(scoped
            .history
            .iter()
            .all(|entry| entry.text != "Earlier note"));
        let unrelated = crate::scope::Scope::from_view(["beta/other".into()].into(), &hub.view().0);
        for task_id in [task.clone(), "t-missing".into()] {
            let request = TaskRead {
                task_id,
                ..request.clone()
            };
            assert_eq!(
                hub.task_read(&request, Some(&unrelated), 25)
                    .unwrap_err()
                    .code,
                ErrorCode::AuthForbidden
            );
        }

        let replace = || {
            let reference = hub
                .dispatch_refs
                .issue("owner", "p", &task, "beta", "a", std::time::Instant::now())
                .unwrap();
            hub.dispatch_refs.set_replacement(&reference, old);
            call(
                &hub,
                "beta",
                "task_claim",
                json!({
                    "task_id": task, "replace_claim_revision": old.to_string(),
                }),
                reference,
            )
        };
        let saved = hub.store().setting("board.p").unwrap();
        let initial_pos = hub.view().1;
        let unchanged = || {
            assert_eq!(read().claim_revision, old);
            assert_eq!(hub.view().1, initial_pos);
            assert_eq!(
                hub.boards
                    .board_task("p", &task)
                    .unwrap()
                    .owner
                    .unwrap()
                    .as_str(),
                "alpha/a"
            );
            assert_eq!(hub.store().setting("board.p").unwrap(), saved);
        };
        // The target's normal claim is held during a join, after the tentative take-back.
        assert_eq!(hub.board_membership(25).len(), 2);
        let take_during_join = TaskTakeBack {
            project_id: "p".into(),
            task_id: task.clone(),
            claim_revision: old,
            local_board_node_id: String::new(),
        };
        assert_eq!(
            hub.task_take_back("owner", &take_during_join, 26)
                .unwrap_err()
                .code,
            ErrorCode::BoardUnavailable
        );
        assert!(matches!(
            replace().verdict,
            Verdict::Done { is_error: true, .. }
        ));
        unchanged();
        hub.board_join_settled("alpha", "p");
        hub.board_join_settled("beta", "p");

        // A refused write also rolls back both staged transitions and publishes no history.
        hub.store().lock().unwrap().execute_batch(
            "CREATE TRIGGER refuse_reassignment BEFORE INSERT ON settings WHEN NEW.key = 'board.p' BEGIN SELECT RAISE(ABORT, 'disk'); END;"
        ).unwrap();
        assert!(
            matches!(replace().verdict, Verdict::Invalid(error) if error.code == ErrorCode::Internal)
        );
        unchanged();
        hub.store()
            .lock()
            .unwrap()
            .execute_batch("DROP TRIGGER refuse_reassignment")
            .unwrap();
        ok(replace());
        let current = read().claim_revision;
        assert_ne!(old, current);
        let view = hub.view().0;
        let projected = view.tasks[&format!("p/{task}")].fields.as_ref().unwrap();
        let persisted = hub.boards.board_task("p", &task).unwrap().fields.unwrap();
        assert!(projected.release_reason.is_empty() && projected.released_by.is_empty());
        assert_eq!(projected, &persisted);

        let release = |node: &str, revision: u64| {
            hub.board_call(
                node,
                &BoardCall {
                    project_id: "p".into(),
                    from_agent: "a".into(),
                    tool: "task_dispatch_release".into(),
                    arguments_json: json!({"task_id":task,"claim_revision":revision.to_string()})
                        .to_string(),
                    dispatch_failure_reason:
                        agora_protocol::v1::DispatchFailureReason::LeaderChanged as i32,
                    ..Default::default()
                },
                25,
            )
        };
        let before_stale = read().history;
        let stale = release("alpha", old);
        assert!(matches!(
            stale.verdict,
            Verdict::Done { is_error: true, .. }
        ));
        assert_eq!(read().claim_revision, current);
        assert_eq!(read().history, before_stale);
        ok(release("beta", current));
        let open = read();
        assert_eq!(open.claim_revision, 0);
        assert_eq!(open.history[before_replace].kind(), Kind::TakenBack);
        assert_eq!(open.history[before_replace].assignee_agent_id, "alpha/a");
        assert_eq!(open.history[before_replace + 1].kind(), Kind::Dispatched);
        assert_eq!(
            open.history[before_replace + 2].kind(),
            Kind::DispatchFailed
        );
        assert_eq!(
            open.history[before_replace + 2].reason(),
            agora_protocol::v1::DispatchFailureReason::LeaderChanged
        );
        ok(call(
            &hub,
            "beta",
            "task_claim",
            json!({"task_id":task}),
            vec![],
        ));
        let next = read().claim_revision;
        let reclaimed = hub.task_read(&request, Some(&scope), 25).unwrap();
        assert_eq!(reclaimed.claim_revision, 0);
        assert_eq!(reclaimed.history.last().unwrap().actor_agent_id, "beta/a");
        assert!(reclaimed.history.iter().all(|entry| {
            entry.actor_agent_id != "alpha/a"
                && entry.assignee_agent_id != "alpha/a"
                && entry.text != "Earlier note"
        }));
        let stale = call(
            &hub,
            "beta",
            "task_dispatch_release",
            json!({
                "task_id": task, "claim_revision": current.to_string(),
            }),
            vec![],
        );
        assert!(matches!(
            stale.verdict,
            Verdict::Done { is_error: true, .. }
        ));
        assert_eq!(read().claim_revision, next);
        let take = TaskTakeBack {
            project_id: "p".into(),
            task_id: request.task_id.clone(),
            claim_revision: next,
            local_board_node_id: String::new(),
        };
        {
            let mut g = hub.lock();
            let anchor = crate::task_anchor::change("p", &task, Some(v1::TaskAnchor::default()));
            hub.store_hub_events(&mut g, vec![anchor], &[], None, 25)
                .unwrap();
            assert!(g.view.tasks[&format!("p/{task}")].anchor.is_some());
        }
        hub.task_take_back("owner", &take, 26).unwrap();
        assert!(hub.view().0.tasks[&format!("p/{task}")].anchor.is_none());
        assert_eq!(read().claim_revision, 0);
        assert_eq!(read().history.last().unwrap().kind(), Kind::TakenBack);

        let mut rebuilt = History::default();
        View::rebuild_observing(hub.store(), |event| rebuilt.apply(event)).unwrap();
        assert_eq!(hub.lock().task_history, rebuilt);
    }

    #[test]
    fn a_new_flow_word_survives_replay_and_checkpoint_rewrite() {
        let hub = board();
        let text = "park · set_aside · went back 0";
        let record = history("p", "t-1", Kind::FlowStep, 21, "", "flow:triage", "", text);
        hub.store_hub_events(&mut hub.lock(), vec![record], &[], None, 21)
            .unwrap();
        let mut rows = History::default();
        View::rebuild_observing(hub.store(), |event| rows.apply(event)).unwrap();
        for _ in 0..2 {
            let mut bytes = Vec::new();
            rows.put(&mut bytes);
            rows = History::get(&mut crate::projection::snap::Reader { bytes: &bytes }).unwrap();
            assert_eq!(rows.for_task("p", "t-1").next().unwrap().text, text);
        }
    }

    /// t-4725: a claim that asks for its revision (the node's own claim for a leader's give) is answered with that revision and the
    /// earlier note, nothing more; the revision lets only its holder give the task back, as a dispatched claim's does.
    #[test]
    fn a_claim_asking_for_its_revision_gets_only_its_own_and_only_its_holder_releases() {
        let hub = board();
        let create = |title: &str| {
            hub.board_edit(
                "owner",
                BoardEdit {
                    project_id: "p".into(),
                    edit: Some(Edit::Create(BoardTaskCreate {
                        title: title.into(),
                        ..Default::default()
                    })),
                },
                21,
            )
            .unwrap()
        };
        let answer = |a: crate::board::Answer| match a.verdict {
            Verdict::Done { result, is_error } => {
                (agora_mesh::mcp::tool_result_value(&result), is_error)
            }
            other => panic!("{other:?}"),
        };
        let (plain, asked) = (create("Plain"), create("Asked"));
        let read = |task: &str| {
            hub.task_read(
                &TaskRead {
                    project_id: "p".into(),
                    task_id: task.into(),
                },
                None,
                25,
            )
            .unwrap()
        };

        // Without the word, a claim with no reference is answered as before: no revision.
        let (said, failed) = answer(call(
            &hub,
            "alpha",
            "task_claim",
            json!({"task_id": plain}),
            vec![],
        ));
        assert!(!failed);
        assert!(said.is_none_or(|v| v.get("claim_revision").is_none()));

        // With it: the claim's own revision, as the owner reads it, and the earlier note (none here, so null); no other field.
        let (said, failed) = answer(call(
            &hub,
            "alpha",
            "task_claim",
            json!({"task_id": asked, "claim_revision_wanted": true}),
            vec![],
        ));
        assert!(!failed);
        let said = said.unwrap();
        let revision = read(&asked).claim_revision;
        assert_ne!(revision, 0);
        assert_eq!(
            said,
            json!({"ok": true, "claim_revision": revision.to_string(), "earlier_note": null})
        );

        // Another machine's agent at that revision is refused, and the claim stays.
        let (refused, failed) = answer(call(
            &hub,
            "beta",
            "task_dispatch_release",
            json!({"task_id": asked, "claim_revision": revision.to_string()}),
            vec![],
        ));
        assert!(failed);
        assert_eq!(refused.unwrap()["error"]["code"], "task.not_owner");
        assert_eq!(read(&asked).claim_revision, revision);

        // Its holder gives it back at that revision: open again, with the failed give in its history.
        ok(call(
            &hub,
            "alpha",
            "task_dispatch_release",
            json!({"task_id": asked, "claim_revision": revision.to_string()}),
            vec![],
        ));
        let open = read(&asked);
        assert_eq!(open.claim_revision, 0);
        assert_eq!(open.history.last().unwrap().kind(), Kind::DispatchFailed);
        assert_eq!(open.history.last().unwrap().reason, 0);
        assert_ne!(read(&plain).claim_revision, 0, "the other claim stays");
    }

    #[test]
    fn history_keeps_only_the_recent_rows_per_task_and_board() {
        let mut history_rows = History::default();
        for seq in 1..=2000 {
            let task = if seq <= 120 {
                "x".to_owned()
            } else {
                format!("t-{seq}")
            };
            history_rows.apply(&Event {
                seq,
                producer_id: RESERVED_HUB_ID.into(),
                at_ms: seq,
                body: Some(history("p", &task, Kind::Edited, seq, "owner", "", "", "")),
            });
            if seq == 120 {
                let rows = &history_rows.0["p"];
                assert_eq!(rows.len(), 100);
                assert_eq!(rows[0].1.at_ms, 21);
            }
        }
        let rows = &history_rows.0["p"];
        assert_eq!(rows.len(), 1024);
        assert_eq!(rows[0].1.at_ms, 977);
    }

    /// ADR-0163 (the schema step): To do and Reopen are kept by the hub with their history, Blocked follows what a task waits on, and
    /// all of it reads the same from a view rebuilt from the store.
    #[test]
    fn stage_waits_and_reopen_are_kept_and_recorded() {
        use agora_protocol::v1::{BoardTaskChange, BoardTaskReopen, TaskStage};
        let hub = board();
        let apply = |edit| {
            hub.board_edit(
                "owner",
                BoardEdit {
                    project_id: "p".into(),
                    edit: Some(edit),
                },
                21,
            )
        };
        let prep = apply(Edit::Create(BoardTaskCreate {
            title: "Prep".into(),
            stage: TaskStage::Todo as i32,
            ..Default::default()
        }))
        .unwrap();
        let work = apply(Edit::Create(BoardTaskCreate {
            title: "Work".into(),
            depends_on: vec![prep.clone()],
            ..Default::default()
        }))
        .unwrap();
        let fields = |task: &str| {
            let (view, pos) = hub.view();
            crate::server::snapshot_of(&view, pos)
                .tasks
                .into_iter()
                .find(|t| t.task_id == task)
                .and_then(|t| t.fields)
                .unwrap_or_default()
        };
        let kinds = |task: &str| -> Vec<Kind> {
            hub.task_read(
                &TaskRead {
                    project_id: "p".into(),
                    task_id: task.into(),
                },
                None,
                25,
            )
            .unwrap()
            .history
            .iter()
            .map(|entry| entry.kind())
            .collect()
        };
        assert_eq!(fields(&prep).stage, TaskStage::Todo as i32);
        assert!(fields(&work).waits);
        assert!(!fields(&prep).waits);
        // Only the stage moved: recorded as such, not as an edit.
        apply(Edit::Change(BoardTaskChange {
            task_id: work.clone(),
            stage: Some(TaskStage::Todo as i32),
            ..Default::default()
        }))
        .unwrap();
        assert_eq!(kinds(&work), [Kind::Created, Kind::Staged]);
        apply(Edit::Change(BoardTaskChange {
            task_id: work.clone(),
            title: Some("Work on".into()),
            stage: Some(TaskStage::Unspecified as i32),
            ..Default::default()
        }))
        .unwrap();
        assert_eq!(kinds(&work).last(), Some(&Kind::Edited));
        // Done: what waited on it is free; reopened: it waits again, and the history says who reopened it.
        ok(call(
            &hub,
            "alpha",
            "task_claim",
            json!({"task_id":prep}),
            vec![],
        ));
        ok(call(
            &hub,
            "alpha",
            "task_complete",
            json!({"task_id":prep, "summary":"ready"}),
            vec![],
        ));
        assert!(!fields(&work).waits);
        let reopen = |stage: TaskStage| {
            apply(Edit::Reopen(BoardTaskReopen {
                task_id: prep.clone(),
                stage: stage as i32,
            }))
        };
        let view = hub.view().0;
        let done = &view.tasks[&format!("p/{prep}")];
        assert!(done.done, "fixture: the shared board has no review here");
        reopen(TaskStage::Unspecified).unwrap();
        let view = hub.view().0;
        let open = &view.tasks[&format!("p/{prep}")];
        assert!(!open.done && open.owner.is_empty());
        assert_eq!(fields(&prep).stage, 0);
        assert!(fields(&work).waits);
        let history = hub
            .task_read(
                &TaskRead {
                    project_id: "p".into(),
                    task_id: prep.clone(),
                },
                None,
                25,
            )
            .unwrap()
            .history;
        let last = history.last().unwrap();
        assert_eq!(
            (last.kind(), last.actor_user_id.as_str()),
            (Kind::Reopened, "owner")
        );
        // An open task does not reopen; the refusal leaves the board as it was.
        let before = hub.view().1;
        assert!(reopen(TaskStage::Todo).is_err());
        assert_eq!(hub.view().1, before);
        let (rebuilt, pos) = View::rebuild(hub.store()).unwrap();
        let (view, now) = hub.view();
        assert_eq!(
            crate::server::snapshot_of(&rebuilt, pos).tasks,
            crate::server::snapshot_of(&view, now).tasks
        );
    }

    fn offline_take(hub: &Hub) -> TaskTakeBack {
        let task = hub
            .board_edit(
                "owner",
                BoardEdit {
                    project_id: "p".into(),
                    edit: Some(Edit::Create(BoardTaskCreate {
                        title: "offline".into(),
                        ..Default::default()
                    })),
                },
                23,
            )
            .unwrap();
        ok(call(
            hub,
            "alpha",
            "task_claim",
            json!({"task_id":task}),
            vec![],
        ));
        TaskTakeBack {
            project_id: "p".into(),
            task_id: task.clone(),
            claim_revision: hub.view().0.tasks[&format!("p/{task}")]
                .board_revision
                .unwrap(),
            local_board_node_id: String::new(),
        }
    }

    #[test]
    fn offline_holder_corrupt_setting_does_not_block_the_person() {
        let hub = board();
        hub.store()
            .set_setting("board-take-back.alpha", b"broken")
            .unwrap();
        let take = offline_take(&hub);
        hub.task_take_back("owner", &take, 30).unwrap();
        let (_link, mut rx, _) = hub.node_link_opened("alpha", vec![], 40).unwrap();
        let Ok(crate::router::ToNode::Command { request, .. }) = rx.try_recv() else {
            panic!("replacement notice missing")
        };
        let Some(v1::command_request::Command::MeshPost(post)) = request.command else {
            panic!("expected notice")
        };
        assert_eq!(post.refs, [take.task_id]);
    }

    #[test]
    fn offline_holder_refusals_stop_for_this_link_but_not_the_next() {
        let hub = board();
        let take = offline_take(&hub);
        hub.task_take_back("owner", &take, 30).unwrap();
        let (link, mut rx, generation) = hub.node_link_opened("alpha", vec![], 40).unwrap();
        for n in 0..25 {
            let at = 40 + n * 30_000;
            hub.tick_take_backs(at);
            if n >= 20 {
                assert!(rx.try_recv().is_err(), "still retrying at {at}");
                continue;
            }
            let Ok(crate::router::ToNode::Command { reply, .. }) = rx.try_recv() else {
                panic!("no attempt at {at}")
            };
            let code = if n == 0 {
                ErrorCode::MeshRecipientUnknown
            } else {
                ErrorCode::MeshInboxFull
            };
            reply
                .send(v1::CommandResponse {
                    result: Some(v1::command_response::Result::Err(
                        Error::new(code).to_info(),
                    )),
                    ..Default::default()
                })
                .unwrap();
            hub.tick_take_backs(at + 1);
            assert!(rx.try_recv().is_err());
        }
        assert!(hub
            .store()
            .setting("board-take-back.alpha")
            .unwrap()
            .is_some());
        hub.node_link_closed(link, generation, false, 800_000, 800_001);
        let (_link, mut again, _) = hub.node_link_opened("alpha", vec![], 800_002).unwrap();
        assert!(matches!(
            again.try_recv(),
            Ok(crate::router::ToNode::Command { .. })
        ));
    }

    #[test]
    fn offline_holder_still_hears_about_a_finished_card_after_archive() {
        let hub = board();
        let take = offline_take(&hub);
        let edit = |edit, now| {
            hub.board_edit(
                "owner",
                BoardEdit {
                    project_id: "p".into(),
                    edit: Some(edit),
                },
                now,
            )
            .unwrap()
        };
        edit(
            Edit::Finish(v1::BoardTaskFinish {
                task_id: take.task_id.clone(),
                claim_revision: take.claim_revision,
                target: v1::TaskFinishTarget::Done as i32,
                ..Default::default()
            }),
            30,
        );
        edit(
            Edit::Archive(v1::BoardTaskArchive {
                task_id: take.task_id.clone(),
                archived: true,
            }),
            31,
        );
        assert!(hub
            .view()
            .0
            .archived_tasks
            .contains_key(&format!("p/{}", take.task_id)));
        let (_link, mut rx, _) = hub.node_link_opened("alpha", vec![], 40).unwrap();
        let Ok(crate::router::ToNode::Command { request, .. }) = rx.try_recv() else {
            panic!("archived notice missing")
        };
        let Some(v1::command_request::Command::MeshPost(post)) = request.command else {
            panic!("expected notice")
        };
        assert_eq!(post.refs, [take.task_id]);
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn offline_holder_failed_retirement_backs_off_without_resending() {
        let hub = board();
        let take = offline_take(&hub);
        hub.task_take_back("owner", &take, 30).unwrap();
        let (_link, mut rx, _) = hub.node_link_opened("alpha", vec![], 40).unwrap();
        let Ok(crate::router::ToNode::Command { reply, .. }) = rx.try_recv() else {
            panic!("no notice")
        };
        hub.store().lock().unwrap().execute_batch(
            "CREATE TRIGGER refuse_retire BEFORE DELETE ON settings WHEN OLD.key = 'board-take-back.alpha' BEGIN SELECT RAISE(ABORT, 'disk'); END;"
        ).unwrap();
        reply
            .send(v1::CommandResponse {
                result: Some(v1::command_response::Result::Ok(v1::CommandOk::default())),
                ..Default::default()
            })
            .unwrap();
        hub.tick_take_backs(100);
        hub.store()
            .lock()
            .unwrap()
            .execute_batch("DROP TRIGGER refuse_retire")
            .unwrap();
        hub.tick_take_backs(30_099);
        assert!(
            hub.store()
                .setting("board-take-back.alpha")
                .unwrap()
                .is_some(),
            "retried before 30s"
        );
        hub.tick_take_backs(30_100);
        assert!(hub
            .store()
            .setting("board-take-back.alpha")
            .unwrap()
            .is_none());
        assert!(rx.try_recv().is_err());
    }

    // t-17328: the original registration ends before the person's action. A
    // fresh link must get the same fixed notice that an online holder gets.
    #[test]
    fn offline_holder_hears_the_persons_action_on_reconnect() {
        use agora_protocol::v1::{
            command_request::Command as Cmd, BoardTaskFinish, TaskFinishTarget,
        };
        let hub = board();
        hub.task_review_set(
            &v1::TaskReviewSet {
                project_id: "p".into(),
                enabled: true,
            },
            21,
        )
        .unwrap();
        let (old, _commands, generation) = hub.node_link_opened("alpha", vec![], 22).unwrap();
        let mut tasks = Vec::new();
        for title in ["Take back", "Mark done", "Send to review"] {
            let task = hub
                .board_edit(
                    "owner",
                    BoardEdit {
                        project_id: "p".into(),
                        edit: Some(Edit::Create(BoardTaskCreate {
                            title: title.into(),
                            ..Default::default()
                        })),
                    },
                    23,
                )
                .unwrap();
            ok(call(
                &hub,
                "alpha",
                "task_claim",
                json!({"task_id": task}),
                vec![],
            ));
            let revision = hub
                .task_read(
                    &v1::TaskRead {
                        project_id: "p".into(),
                        task_id: task.clone(),
                    },
                    None,
                    26,
                )
                .unwrap()
                .claim_revision;
            tasks.push((task, revision));
        }
        hub.node_link_closed(old, generation, false, 27, 28);
        assert!(!hub.router().is_connected("alpha"));
        for (i, (task, revision)) in tasks.iter().enumerate() {
            if i == 0 {
                let take = TaskTakeBack {
                    project_id: "p".into(),
                    task_id: task.clone(),
                    claim_revision: *revision,
                    local_board_node_id: String::new(),
                };
                hub.task_take_back("owner", &take, 29).unwrap();
                assert!(hub.task_take_back("owner", &take, 30).is_err());
            } else {
                let target = if i == 1 {
                    TaskFinishTarget::Done
                } else {
                    TaskFinishTarget::Review
                };
                hub.board_edit(
                    "owner",
                    BoardEdit {
                        project_id: "p".into(),
                        edit: Some(Edit::Finish(BoardTaskFinish {
                            task_id: task.clone(),
                            claim_revision: *revision,
                            target: target as i32,
                            ..Default::default()
                        })),
                    },
                    31 + i as u64,
                )
                .unwrap();
            }
        }
        let (_link, mut rx, _) = hub.node_link_opened("alpha", vec![], 40).unwrap();
        let mut seen = Vec::new();
        while let Ok(crate::router::ToNode::Command { request, .. }) = rx.try_recv() {
            if let Some(Cmd::MeshPost(post)) = request.command {
                assert_eq!(post.origin, crate::ca::RESERVED_HUB_ID);
                assert_eq!(post.from_agent, "board");
                assert_eq!(post.to, "a");
                assert_eq!(post.refs.len(), 1);
                assert_eq!(
                    post.body,
                    agora_mesh::broker::task_taken_back_body(&post.refs[0])
                );
                seen.push(post.refs[0].clone());
            }
        }
        assert_eq!(
            seen,
            tasks.into_iter().map(|(id, _)| id).collect::<Vec<_>>()
        );
    }

    #[test]
    fn offline_holder_ack_survives_reconnect_and_a_hub_restart() {
        let path = std::env::temp_dir().join(format!(
            "agora-take-back-{}-{}.db",
            std::process::id(),
            crate::server::now_ms()
        ));
        let hub = board_using(SqliteStore::open(&path).unwrap());
        let task = hub
            .board_edit(
                "owner",
                BoardEdit {
                    project_id: "p".into(),
                    edit: Some(Edit::Create(BoardTaskCreate {
                        title: "offline".into(),
                        ..Default::default()
                    })),
                },
                23,
            )
            .unwrap();
        ok(call(
            &hub,
            "alpha",
            "task_claim",
            json!({"task_id":task}),
            vec![],
        ));
        let take = TaskTakeBack {
            project_id: "p".into(),
            task_id: task.clone(),
            claim_revision: hub.view().0.tasks[&format!("p/{task}")]
                .board_revision
                .unwrap(),
            local_board_node_id: String::new(),
        };
        assert!(!hub.router().is_connected("alpha"));
        // Failure to store the notice must roll back the board edit too.
        hub.store().lock().unwrap().execute_batch(
            "CREATE TRIGGER refuse_take BEFORE INSERT ON settings WHEN NEW.key = 'board-take-back.alpha' BEGIN SELECT RAISE(ABORT, 'disk'); END;"
        ).unwrap();
        assert!(hub.task_take_back("owner", &take, 30).is_err());
        assert_eq!(hub.view().0.tasks[&format!("p/{task}")].owner, "alpha/a");
        hub.store()
            .lock()
            .unwrap()
            .execute_batch("DROP TRIGGER refuse_take")
            .unwrap();
        hub.task_take_back("owner", &take, 31).unwrap();
        drop(hub);

        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        let (_other, mut other, _) = hub.node_link_opened("beta", vec![], 40).unwrap();
        assert!(other.try_recv().is_err());
        let (link, mut rx, generation) = hub.node_link_opened("alpha", vec![], 41).unwrap();
        let Some(crate::router::ToNode::Command { reply, .. }) = rx.try_recv().ok() else {
            panic!("no notice after restart")
        };
        assert!(hub
            .store()
            .setting("board-take-back.alpha")
            .unwrap()
            .is_some());
        hub.tick_take_backs(42);
        assert!(rx.try_recv().is_err());
        reply
            .send(v1::CommandResponse {
                result: Some(v1::command_response::Result::Ok(v1::CommandOk::default())),
                ..Default::default()
            })
            .unwrap();
        hub.node_link_closed(link, generation, false, 43, 44);
        let (_again, mut second, _) = hub.node_link_opened("alpha", vec![], 45).unwrap();
        assert!(second.try_recv().is_err());
        assert!(hub
            .store()
            .setting("board-take-back.alpha")
            .unwrap()
            .is_none());
        drop(hub);
        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        let (_link, mut after, _) = hub.node_link_opened("alpha", vec![], 50).unwrap();
        assert!(after.try_recv().is_err());
        drop(hub);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn offline_holder_refusal_retries_unless_the_agent_holds_the_card_again() {
        let hub = board();
        let task = hub
            .board_edit(
                "owner",
                BoardEdit {
                    project_id: "p".into(),
                    edit: Some(Edit::Create(BoardTaskCreate {
                        title: "reclaim".into(),
                        ..Default::default()
                    })),
                },
                23,
            )
            .unwrap();
        let claim = || {
            ok(call(
                &hub,
                "alpha",
                "task_claim",
                json!({"task_id":task}),
                vec![],
            ))
        };
        claim();
        hub.task_take_back(
            "owner",
            &TaskTakeBack {
                project_id: "p".into(),
                task_id: task.clone(),
                claim_revision: hub.view().0.tasks[&format!("p/{task}")]
                    .board_revision
                    .unwrap(),
                local_board_node_id: String::new(),
            },
            31,
        )
        .unwrap();
        let (_link, mut rx, _) = hub.node_link_opened("alpha", vec![], 40).unwrap();
        for now in [40, 30_040] {
            hub.tick_take_backs(now);
            let Ok(crate::router::ToNode::Command { reply, .. }) = rx.try_recv() else {
                panic!("notice missing at {now}")
            };
            reply
                .send(v1::CommandResponse {
                    result: Some(v1::command_response::Result::Err(v1::ErrorInfo::default())),
                    ..Default::default()
                })
                .unwrap();
            hub.tick_take_backs(now + 1);
            assert!(rx.try_recv().is_err());
        }
        claim();
        hub.tick_take_backs(60_040);
        assert!(rx.try_recv().is_err());
        assert!(hub
            .store()
            .setting("board-take-back.alpha")
            .unwrap()
            .is_none());
    }

    /// t-17688: the hub still calls the machine connected, but nothing reads that link any more. The notice is kept until a link
    /// answers, whichever of the three acts ended the claim, and an answer ends it for good.
    #[test]
    fn a_holder_on_a_dead_link_hears_of_the_take_back_on_the_next_one() {
        for act in 0..3 {
            let hub = board();
            hub.task_review_set(
                &v1::TaskReviewSet {
                    project_id: "p".into(),
                    enabled: true,
                },
                21,
            )
            .unwrap();
            let take = offline_take(&hub);
            let (dead, unread, generation) = hub.node_link_opened("alpha", vec![], 29).unwrap();
            assert!(hub.router().is_connected("alpha"));
            if act == 0 {
                hub.task_take_back("owner", &take, 30).unwrap();
            } else {
                hub.board_edit(
                    "owner",
                    BoardEdit {
                        project_id: "p".into(),
                        edit: Some(Edit::Finish(v1::BoardTaskFinish {
                            task_id: take.task_id.clone(),
                            claim_revision: take.claim_revision,
                            target: if act == 1 {
                                v1::TaskFinishTarget::Done
                            } else {
                                v1::TaskFinishTarget::Review
                            } as i32,
                            ..Default::default()
                        })),
                    },
                    30,
                )
                .unwrap();
            }
            // The first copy went into the dead link; the hub learns only now that it is gone.
            drop(unread);
            assert!(hub.node_link_closed(dead, generation, true, 29, 90_000));
            let (_link, mut rx, _) = hub.node_link_opened("alpha", vec![], 90_001).unwrap();
            let Ok(crate::router::ToNode::Command { request, reply, .. }) = rx.try_recv() else {
                panic!("act {act}: the notice was lost with the link")
            };
            let Some(v1::command_request::Command::MeshPost(post)) = request.command else {
                panic!("act {act}: expected the notice")
            };
            assert_eq!(post.refs, [take.task_id]);
            reply
                .send(v1::CommandResponse {
                    result: Some(v1::command_response::Result::Ok(v1::CommandOk::default())),
                    ..Default::default()
                })
                .unwrap();
            hub.tick_take_backs(90_002);
            assert!(rx.try_recv().is_err());
            assert!(hub
                .store()
                .setting("board-take-back.alpha")
                .unwrap()
                .is_none());
        }
    }

    /// t-17688: an agent that ended is refused by its machine. Over an open link that ends after the window, so the store does not
    /// fill with notices nobody will read; a notice an earlier link gave up on stays, and is not sent again for a new one.
    #[test]
    fn a_refused_take_back_over_an_open_link_is_let_go_and_leaves_older_ones_alone() {
        let hub = board();
        let old = offline_take(&hub);
        hub.task_take_back("owner", &old, 30).unwrap();
        let (_link, mut rx, _) = hub.node_link_opened("alpha", vec![], 40).unwrap();
        let refuse_all = |rx: &mut tokio::sync::mpsc::UnboundedReceiver<crate::router::ToNode>| {
            let mut refs = Vec::new();
            while let Ok(crate::router::ToNode::Command { request, reply, .. }) = rx.try_recv() {
                if let Some(v1::command_request::Command::MeshPost(post)) = request.command {
                    refs.extend(post.refs);
                }
                let _ = reply.send(v1::CommandResponse {
                    result: Some(v1::command_response::Result::Err(
                        Error::new(ErrorCode::MeshRecipientUnknown).to_info(),
                    )),
                    ..Default::default()
                });
            }
            refs
        };
        for n in 0..=20 {
            hub.tick_take_backs(40 + n * 30_000);
            refuse_all(&mut rx);
        }
        let new = offline_take(&hub);
        hub.task_take_back("owner", &new, 700_000).unwrap();
        let mut sent = refuse_all(&mut rx);
        for n in 1..=21 {
            hub.tick_take_backs(700_000 + n * 30_000);
            sent.extend(refuse_all(&mut rx));
        }
        assert_eq!(sent.len(), 20, "{sent:?}");
        assert!(sent.iter().all(|id| *id == new.task_id), "{sent:?}");
        let kept = hub
            .store()
            .setting("board-take-back.alpha")
            .unwrap()
            .unwrap();
        let kept = String::from_utf8(kept).unwrap();
        assert!(kept.contains(&format!("\"{}\"", old.task_id)), "{kept}");
        assert!(!kept.contains(&format!("\"{}\"", new.task_id)), "{kept}");
    }

    /// t-17159: on a shared board, a person's Take back, Mark done, or Send to review on a claimed card sends one fixed `board`
    /// notice (`task_taken_back_text`) to the holder's node — never twice on a retry, never on an open card, never on `DispatchFailed`.
    #[test]
    fn person_take_back_mark_done_and_send_to_review_tell_the_holder_once() {
        use agora_protocol::v1::{
            command_request::Command as Cmd, BoardTaskFinish, TaskFinishTarget,
        };
        let hub = board();
        hub.task_review_set(
            &v1::TaskReviewSet {
                project_id: "p".into(),
                enabled: true,
            },
            20,
        )
        .unwrap();
        let (_link, mut rx) = hub.router().register_with_capabilities("alpha", Vec::new());
        let drain_posts = |rx: &mut tokio::sync::mpsc::UnboundedReceiver<crate::router::ToNode>| {
            let mut posts = Vec::new();
            while let Ok(crate::router::ToNode::Command { request, .. }) = rx.try_recv() {
                if let Some(Cmd::MeshPost(post)) = request.command {
                    posts.push(post);
                }
            }
            posts
        };
        let create = |title: &str| {
            hub.board_edit(
                "owner",
                BoardEdit {
                    project_id: "p".into(),
                    edit: Some(Edit::Create(BoardTaskCreate {
                        title: title.into(),
                        ..Default::default()
                    })),
                },
                21,
            )
            .unwrap()
        };
        let claim = |task_id: &str| {
            assert!(matches!(
                call(
                    &hub,
                    "alpha",
                    "task_claim",
                    json!({"task_id": task_id}),
                    vec![]
                )
                .verdict,
                Verdict::Done {
                    is_error: false,
                    ..
                }
            ));
            hub.task_read(
                &v1::TaskRead {
                    project_id: "p".into(),
                    task_id: task_id.into(),
                },
                None,
                22,
            )
            .unwrap()
            .claim_revision
        };
        let assert_one_notice = |posts: &[v1::MeshPost], task_id: &str| {
            assert_eq!(
                posts.len(),
                1,
                "expected 1 notice for {task_id}, got {posts:?}"
            );
            let post = &posts[0];
            assert_eq!(post.origin, crate::ca::RESERVED_HUB_ID);
            assert_eq!(post.from_agent, "board");
            assert_eq!(post.to, "a");
            assert_eq!(post.refs, vec![task_id.to_owned()]);
            assert_eq!(post.body, agora_mesh::broker::task_taken_back_body(task_id));
        };

        // 1. Take back (and retry sends nothing more).
        let t1 = create("Take back");
        let rev1 = claim(&t1);
        drain_posts(&mut rx);
        let take = TaskTakeBack {
            project_id: "p".into(),
            task_id: t1.clone(),
            claim_revision: rev1,
            local_board_node_id: String::new(),
        };
        hub.task_take_back("owner", &take, 23).unwrap();
        assert_one_notice(&drain_posts(&mut rx), &t1);
        assert!(hub.task_take_back("owner", &take, 24).is_err());
        assert!(drain_posts(&mut rx).is_empty());

        // 2. Mark done on claimed card (and retry sends nothing more).
        let t2 = create("Mark done");
        let rev2 = claim(&t2);
        drain_posts(&mut rx);
        let finish_done = BoardEdit {
            project_id: "p".into(),
            edit: Some(Edit::Finish(BoardTaskFinish {
                task_id: t2.clone(),
                claim_revision: rev2,
                target: TaskFinishTarget::Done as i32,
                ..Default::default()
            })),
        };
        hub.board_edit("owner", finish_done.clone(), 25).unwrap();
        assert_one_notice(&drain_posts(&mut rx), &t2);
        assert!(hub.board_edit("owner", finish_done, 26).is_err());
        assert!(drain_posts(&mut rx).is_empty());

        // 3. Send to review on claimed card (and retry sends nothing more).
        let t3 = create("Send to review");
        let rev3 = claim(&t3);
        drain_posts(&mut rx);
        let finish_review = BoardEdit {
            project_id: "p".into(),
            edit: Some(Edit::Finish(BoardTaskFinish {
                task_id: t3.clone(),
                claim_revision: rev3,
                target: TaskFinishTarget::Review as i32,
                ..Default::default()
            })),
        };
        hub.board_edit("owner", finish_review.clone(), 27).unwrap();
        assert_one_notice(&drain_posts(&mut rx), &t3);
        assert!(hub.board_edit("owner", finish_review, 28).is_err());
        assert!(drain_posts(&mut rx).is_empty());

        // 4. Mark done on an open card sends nothing.
        let t4 = create("Open finish");
        drain_posts(&mut rx);
        hub.board_edit(
            "owner",
            BoardEdit {
                project_id: "p".into(),
                edit: Some(Edit::Finish(BoardTaskFinish {
                    task_id: t4,
                    claim_revision: 0,
                    target: TaskFinishTarget::Done as i32,
                    ..Default::default()
                })),
            },
            29,
        )
        .unwrap();
        assert!(drain_posts(&mut rx).is_empty());

        // 5. DispatchFailed release sends nothing.
        let t5 = create("Dispatch failed");
        let rev5 = claim(&t5);
        drain_posts(&mut rx);
        assert!(matches!(
            hub.board_call(
                "alpha",
                &BoardCall {
                    project_id: "p".into(),
                    from_agent: "a".into(),
                    tool: "task_dispatch_release".into(),
                    arguments_json: json!({"task_id": t5, "claim_revision": rev5.to_string()})
                        .to_string(),
                    dispatch_failure_reason:
                        agora_protocol::v1::DispatchFailureReason::LeaderChanged as i32,
                    ..Default::default()
                },
                30,
            )
            .verdict,
            Verdict::Done {
                is_error: false,
                ..
            }
        ));
        assert!(drain_posts(&mut rx).is_empty());
    }
}
