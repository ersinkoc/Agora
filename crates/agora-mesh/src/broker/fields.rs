use std::cmp::Reverse;
use std::collections::BTreeSet;
use std::sync::Arc;

use agora_core::{text, AgentId, Task, TaskId, TaskState};
use agora_protocol::v1::{
    board_edit::Edit, event::Body, TaskFields, TaskFieldsChanged, TaskParentLinked, TaskPriority,
    TaskStage,
};
use agora_protocol::{board_limit, Error, ErrorCode};

use super::{Mesh, TaskRec};

pub const MAX_SHARED_ACTIVE_TASKS: usize = 1_000;
const ARCHIVED: usize = 5_000;
const RANK_GAP: u64 = 1 << 20;

fn invalid(field: &'static str) -> Error {
    Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field)
}
/// `board.full` for the shared board's active limit (ADR-0177 (c)).
fn full_active(project: &str, count: usize) -> Error {
    Error::board_full(
        project,
        board_limit::SHARED_ACTIVE,
        count,
        MAX_SHARED_ACTIVE_TASKS,
    )
}
fn missing(task: &str) -> Error {
    Error::new(ErrorCode::TaskNotFound).with("task_id", task)
}
fn number(id: &TaskId) -> u64 {
    id.as_str()
        .strip_prefix("t-")
        .and_then(|n| n.parse().ok())
        .unwrap_or_default()
}
fn labels(raw: &[String]) -> Result<Vec<String>, Error> {
    if raw.len() > 8 {
        return Err(invalid("labels"));
    }
    let mut keys = BTreeSet::new();
    let mut kept = Vec::new();
    for label in raw {
        let trimmed = label.trim();
        if !(1..=32).contains(&trimmed.len())
            || label
                .chars()
                .any(|ch| ch.is_control() || text::is_hidden(ch))
        {
            return Err(invalid("labels"));
        }
        if keys.insert(trimmed.to_lowercase()) {
            kept.push(trimmed.to_owned());
        }
    }
    Ok(kept)
}
fn priority(value: i32) -> Result<i32, Error> {
    TaskPriority::try_from(value)
        .map(|p| p as i32)
        .map_err(|_| invalid("priority"))
}
/// ADR-0163: a stage a person may choose (the Backlog or To do).
fn stage(value: i32) -> Result<i32, Error> {
    TaskStage::try_from(value)
        .map(|s| s as i32)
        .map_err(|_| invalid("stage"))
}

/// Placed tasks come first, then higher priorities. Callers keep their existing age tie-breaker.
pub fn backlog_order(fields: Option<&TaskFields>) -> (bool, u64, Reverse<i32>) {
    let (rank, priority) = fields.map_or((0, 0), |f| (f.rank, f.priority));
    (rank == 0, rank, Reverse(priority))
}

pub(crate) fn new_agent_task_fields(
    priority_value: i32,
    raw_labels: &[String],
) -> Result<TaskFields, Error> {
    Ok(TaskFields {
        priority: priority(priority_value)?,
        labels: labels(raw_labels)?,
        ..Default::default()
    })
}

pub(crate) struct AgentTaskDraft<'a> {
    pub title: &'a str,
    pub detail: &'a str,
    pub depends_on: &'a [String],
    pub parent: Option<&'a str>,
    pub fields: TaskFields,
    /// ADR-0155: the task this one reviews.
    pub reviews: Option<&'a str>,
}

/// Agent metadata received from a node. Creator and archive/rank remain the board writer's facts.
pub fn valid_agent_task_fields(fields: &TaskFields) -> bool {
    fields.created_by.is_empty()
        // ADR-0163: a person sets the stage on the shared board, and `waits` is the keeper's own reading.
        && fields.stage == 0
        && !fields.waits
        && fields.rank == 0
        && valid_kept_task_fields(fields)
}

/// t-6186 (ADR-0163 Build order step 2): what a machine's own board keeps for a card, as its node reads its store and the hub takes the
/// node's row. The agent rule, but the board's own person edits are there too: who created a card from the window (`created_by`, a
/// person's id), its place (`rank`), its stage (the Backlog or To do), and the keeper's reading `waits`. Archive stays the shared
/// board's: a machine's board keeps its done cards by retention.
pub fn valid_local_board_fields(fields: &TaskFields) -> bool {
    (fields.created_by.is_empty() || person_id(&fields.created_by))
        && stage(fields.stage).is_ok()
        && valid_kept_task_fields(fields)
}

/// A person's id as a board names its creator: bounded, visible, and never an agent's (`node/agent`).
fn person_id(id: &str) -> bool {
    id.len() <= 256
        && !id.contains('/')
        && !id.chars().any(|c| c.is_control() || text::is_hidden(c))
}

/// What both rules above share: the agent's own words (priority, labels, a give-back's reason and who gave it back), and nothing archived.
fn valid_kept_task_fields(fields: &TaskFields) -> bool {
    priority(fields.priority).is_ok()
        && labels(&fields.labels).is_ok_and(|labels| labels == fields.labels)
        && !fields.archived
        && !fields.waits_on_archived
        && fields.release_reason.len() <= crate::mcp::TASK_RELEASE_REASON_BYTES
        && text::visible(&fields.release_reason) == fields.release_reason
        && fields.released_by.len() <= 256
        && !fields.released_by.contains('/')
        && !fields
            .released_by
            .chars()
            .any(|c| c.is_control() || text::is_hidden(c))
        && fields.release_reason.is_empty() == fields.released_by.is_empty()
}

/// Replace node-known secret values before showing or moving agent fields across a link.
pub fn redact_agent_task_fields(fields: &mut TaskFields, redact: impl Fn(&mut String, usize)) {
    for label in &mut fields.labels {
        redact(label, 32);
    }
    fields.labels.retain(|label| !label.trim().is_empty());
    fields.labels = labels(&fields.labels).unwrap_or_default();
    redact(
        &mut fields.release_reason,
        crate::mcp::TASK_RELEASE_REASON_BYTES,
    );
    if fields.release_reason.is_empty() {
        fields.released_by.clear();
    }
}

/// A node can name only its own historical release actor. Restate that actor with the node prefix. A card that leaves a machine's own
/// board for the shared one (a promotion, a join) leaves that board's person edits behind (t-6186): its stage, place, creator and
/// `waits` are the machine board's, so they are dropped rather than the card refused, and the shared board's keeper reads its own.
pub fn transferred_task_fields(fields: &TaskFields, source: &str) -> Option<TaskFields> {
    if !valid_local_board_fields(fields) {
        return None;
    }
    let mut fields = TaskFields {
        created_by: String::new(),
        rank: 0,
        stage: 0,
        waits: false,
        ..fields.clone()
    };
    if !fields.released_by.is_empty() {
        fields.released_by = format!("{source}/{}", fields.released_by);
    }
    Some(fields)
}

/// t-6186: a machine's own board's row as its node tells the hub (`LocalTaskBoardRow.fields`): the board's own fields, its person edits
/// and `waits` kept, with the release actor restated as in [`transferred_task_fields`].
pub fn local_board_row_fields(fields: &TaskFields, source: &str) -> Option<TaskFields> {
    if !valid_local_board_fields(fields) {
        return None;
    }
    let mut fields = fields.clone();
    if !fields.released_by.is_empty() {
        fields.released_by = format!("{source}/{}", fields.released_by);
    }
    Some(fields)
}

impl Mesh {
    pub(crate) fn create_agent_task(
        &mut self,
        agent: &AgentId,
        draft: AgentTaskDraft<'_>,
        now_ms: u64,
    ) -> Result<TaskId, Error> {
        let fields = (draft.fields != TaskFields::default()).then_some(draft.fields);
        self.may_create_task(agent, now_ms)
            .map_err(|e| e.to_error(&self.limits))?;
        let task = self
            .create_task(
                agent,
                draft.title,
                draft.detail,
                draft.depends_on,
                super::TaskLinks {
                    parent_task_id: draft.parent.map(TaskId::new),
                    fields,
                    reviews: draft.reviews,
                },
            )
            .map_err(|e| e.to_error(&self.limits))?;
        self.count_task_created(agent, now_ms);
        Ok(task)
    }

    /// The hub imports an already validated field set from a source node.
    pub fn import_join_fields(&mut self, task: &TaskId, fields: TaskFields) {
        if let Some(row) = self.tasks.get_mut(task).map(Arc::make_mut) {
            row.fields = Some(fields);
            self.emit_task_fields(task);
        }
    }

    /// Own active claims precede the rest of the board's unfinished tasks.
    pub fn status_tasks<'a>(
        &'a self,
        project: &'a str,
        caller: &'a AgentId,
    ) -> impl Iterator<Item = (&'a str, &'a str, Option<&'a AgentId>)> + 'a {
        let live = self.tasks.iter().filter(move |(_, row)| {
            row.project == project
                && !row.is_archived()
                && !matches!(row.task.state(), TaskState::Done(_))
        });
        let own = move |(_, row): &(&TaskId, &Arc<TaskRec>)| matches!(row.task.state(), TaskState::Claimed(owner) if owner == caller);
        live.clone()
            .filter(own)
            .chain(live.filter(move |row| !own(row)))
            .map(|(id, row)| {
                let owner = match row.task.state() {
                    TaskState::Claimed(_) | TaskState::Review(_) => row.task.state().agent(),
                    _ => None,
                };
                (id.as_str(), row.task.title.as_str(), owner)
            })
    }

    pub fn active_task_count(&self, project: &str) -> usize {
        self.tasks
            .values()
            .filter(|row| row.project == project && !row.is_archived())
            .count()
    }

    pub(super) fn waits_on_archived(&self, row: &TaskRec) -> bool {
        row.depends_on.iter().any(|id| {
            self.tasks.get(id).is_some_and(|dep| {
                dep.project == row.project
                    && dep.is_archived()
                    && !matches!(dep.task.state(), TaskState::Done(_))
            })
        })
    }

    /// ADR-0163 (B1): the task depends on a task that is neither done nor (ADR-0195) waiting in Review, archived or not, which is exactly
    /// what `task_claim` refuses as `task.blocked` (`deps_done`).
    pub(super) fn waits(&self, row: &TaskRec) -> bool {
        row.depends_on.iter().any(|id| {
            !self.tasks.get(id).is_some_and(|dep| {
                matches!(dep.task.state(), TaskState::Done(_) | TaskState::Review(_))
            })
        })
    }

    /// ADR-0195: the task does not wait (`waits`), but a task it depends on waits in Review: it can be started, and a person's Accept
    /// or Mark done of it is refused until that one is done.
    pub(super) fn waits_on_review(&self, row: &TaskRec) -> bool {
        !self.waits(row)
            && row.depends_on.iter().any(|id| {
                self.tasks
                    .get(id)
                    .is_some_and(|dep| matches!(dep.task.state(), TaskState::Review(_)))
            })
    }

    /// The fields as a window sees them: what is stored, and the readings the keeper makes (`waits_on_archived`, `waits`,
    /// `waits_on_review`).
    pub(super) fn shown_fields(&self, row: &TaskRec) -> TaskFields {
        let mut fields = row.fields.clone().unwrap_or_default();
        fields.waits_on_archived = self.waits_on_archived(row);
        fields.waits = self.waits(row);
        fields.waits_on_review = self.waits_on_review(row);
        fields
    }

    pub(super) fn emit_task_fields(&mut self, id: &TaskId) {
        let Some(row) = self.tasks.get(id) else {
            return;
        };
        let fields = self.shown_fields(row);
        self.task_revision = self.task_revision.wrapping_add(1);
        self.events.push(Body::TaskFieldsChanged(TaskFieldsChanged {
            project_id: row.project.clone(),
            task_id: id.as_str().to_owned(),
            fields: Some(fields),
            purged: false,
        }));
    }

    fn archive_rows(
        &self,
        project: &str,
        added: usize,
        protect: &[TaskId],
    ) -> Result<Vec<TaskId>, Error> {
        let rows: Vec<_> = self
            .tasks
            .iter()
            .filter(|(_, row)| row.project == project)
            .collect();
        let archived = rows.iter().filter(|(_, row)| row.is_archived()).count();
        let extra = (archived + added).saturating_sub(ARCHIVED);
        if extra == 0 {
            return Ok(Vec::new());
        }
        // Everything a retained card still names keeps its card: a dependency, a parent, and the card it reviews (ADR-0155), as
        // `trim_done` has always kept them. An archive that removed a review's card left the review pointing at nothing.
        let protected: BTreeSet<_> = rows
            .iter()
            .flat_map(|(_, row)| {
                row.depends_on
                    .iter()
                    .chain(row.parent_task_id.iter())
                    .chain(row.reviews.iter())
            })
            .collect();
        // A card held behind stays until a person decides it (t-18548): the log may say that someone works on it.
        let mut eligible: Vec<_> = rows
            .into_iter()
            .filter(|(id, row)| {
                row.is_archived()
                    && !protected.contains(id)
                    && !protect.contains(id)
                    && !self.behind.contains_key(*id)
            })
            .map(|(id, _)| id.clone())
            .collect();
        if eligible.len() < extra {
            return Err(Error::board_full(
                project,
                board_limit::SHARED_ARCHIVE,
                archived,
                ARCHIVED,
            ));
        }
        eligible.sort_by_key(number);
        eligible.truncate(extra);
        Ok(eligible)
    }

    /// Node-local board retention (G020 (b); decisions.md, the maintainer 2026-12-11; t-6162): removes the oldest done cards of `project` beyond the newest
    /// `keep`, oldest by `done_at` (the node's board revision at which each became done) then task number, never one a card not done
    /// depends on, is a child of or reviews, and never one in `protect`. No event is made: the node's board says the removal
    /// (`LocalTaskBoardChanged.remove_task_id`). Returns what was removed, oldest first.
    pub fn trim_done(
        &mut self,
        project: &str,
        keep: usize,
        protect: &BTreeSet<TaskId>,
        done_at: impl Fn(&TaskId) -> u64,
    ) -> Vec<TaskId> {
        let rows: Vec<_> = self
            .tasks
            .iter()
            .filter(|(_, row)| row.project == project)
            .collect();
        let done = |row: &TaskRec| matches!(row.task.state(), TaskState::Done(_));
        let mut finished: Vec<TaskId> = rows
            .iter()
            .filter(|(_, row)| done(row))
            .map(|(id, _)| (*id).clone())
            .collect();
        if finished.len() <= keep {
            return Vec::new();
        }
        let needed: BTreeSet<&TaskId> = rows
            .iter()
            .filter(|(_, row)| !done(row))
            .flat_map(|(_, row)| {
                row.depends_on
                    .iter()
                    .chain(row.parent_task_id.iter())
                    .chain(row.reviews.iter())
            })
            .collect();
        finished.sort_by_key(|id| (done_at(id), number(id)));
        let over = finished.len() - keep;
        let gone: Vec<TaskId> = finished
            .into_iter()
            .filter(|id| !needed.contains(id) && !protect.contains(id))
            .take(over)
            .collect();
        for id in &gone {
            self.tasks.remove(id);
            self.retained_claims.remove(id);
        }
        gone
    }

    fn purge_archive(&mut self, project: &str, ids: Vec<TaskId>) {
        for id in ids {
            self.tasks.remove(&id);
            self.events.push(Body::TaskFieldsChanged(TaskFieldsChanged {
                project_id: project.to_owned(),
                task_id: id.as_str().to_owned(),
                fields: None,
                purged: true,
            }));
        }
    }

    fn board_row(&self, project: &str, id: &TaskId) -> Result<&TaskRec, Error> {
        if id.as_str().is_empty() || id.as_str().len() > 128 {
            return Err(invalid("task_id"));
        }
        self.tasks
            .get(id)
            .map(Arc::as_ref)
            .filter(|row| row.project == project)
            .ok_or_else(|| missing(id.as_str()))
    }

    /// t-15781: the review card `id` a flow made, open now that its agent let it go or the person decided the work, is closed (archived)
    /// when nobody needs that review: the person decided the report, or the flow made a newer review of the same work. It never lies
    /// among the open tasks as work for the next agent. Not looked at when a person puts it back from the archive.
    pub(super) fn close_needless_review(&mut self, id: &TaskId) {
        let Some(row) = self
            .tasks
            .get(id)
            .filter(|row| Self::is_flow_review(row) && matches!(row.task.state(), TaskState::Open))
        else {
            return;
        };
        let decided = row
            .reviews
            .as_ref()
            .and_then(|work| self.tasks.get(work))
            .filter(|work| work.project == row.project)
            .and_then(|work| work.review.as_ref())
            .is_some_and(|report| {
                report.metadata.state() != agora_protocol::v1::TaskReviewState::Pending
            });
        let newer = || {
            self.tasks.iter().any(|(other, review)| {
                review.project == row.project
                    && review.reviews == row.reviews
                    && Self::is_flow_review(review)
                    && number(other) > number(id)
            })
        };
        if !decided && !newer() {
            return;
        }
        let project = row.project.clone();
        // With no room in the archive the card stays where it is; the person can still close it.
        if let Ok(evictions) = self.archive_rows(&project, 1, &[]) {
            self.purge_archive(&project, evictions);
            self.mark_archive(&project, id, true);
        }
    }

    /// t-18374: a machine's own board keeps no archive, so there a review card a flow made and closed is a finished card that no agent
    /// reported: a flow reads the two alike. Its reason stays on it. For the keeper of such a board, before it checks or writes a change.
    pub fn finish_closed_reviews(&mut self, project: &str) {
        let closed: Vec<TaskId> = self
            .tasks
            .iter()
            .filter(|(_, row)| row.project == project && row.reviews.is_some() && row.is_archived())
            .filter(|(_, row)| {
                row.fields
                    .as_ref()
                    .is_some_and(|f| f.created_by == Self::FLOW_RELEASER)
            })
            // One an agent holds is its agent's.
            .filter(|(_, row)| matches!(row.task.state(), TaskState::Open))
            .map(|(id, _)| id.clone())
            .collect();
        for id in closed {
            let Some(row) = self.tasks.get_mut(&id).map(Arc::make_mut) else {
                continue;
            };
            if row.task.finish_by_person(false).is_err() {
                continue;
            }
            if let Some(fields) = &mut row.fields {
                fields.archived = false;
            }
            self.task_changed(&id);
            self.emit_task_fields(&id);
        }
    }

    fn mark_archive(&mut self, project: &str, id: &TaskId, archived: bool) {
        if let Some(row) = self.tasks.get_mut(id).map(Arc::make_mut) {
            row.fields.get_or_insert_with(TaskFields::default).archived = archived;
        }
        if !archived {
            self.task_changed(id);
            if let Some(parent) = self.tasks.get(id).and_then(|t| t.parent_task_id.as_ref()) {
                self.events.push(Body::TaskParentLinked(TaskParentLinked {
                    project_id: project.to_owned(),
                    task_id: id.as_str().to_owned(),
                    parent_task_id: parent.as_str().to_owned(),
                }));
            }
            self.review_changed(id);
        }
        self.emit_task_fields(id);
        self.emit_dependents_fields(project, id);
    }

    /// Sends again the fields of the board's tasks that depend on `id`, whose `waits` and `waits_on_archived` follow it: after it was
    /// archived or put back, became done (`task_changed`) or was reopened.
    pub(super) fn emit_dependents_fields(&mut self, project: &str, id: &TaskId) {
        let affected: Vec<_> = self
            .tasks
            .iter()
            .filter(|(_, row)| {
                row.project == project && !row.is_archived() && row.depends_on.contains(id)
            })
            .map(|(id, _)| id.clone())
            .collect();
        for other in affected {
            self.emit_task_fields(&other);
        }
    }

    pub fn edit_board(
        &mut self,
        project: &str,
        actor: &str,
        edit: Edit,
        now: u64,
    ) -> Result<TaskId, Error> {
        match edit {
            Edit::Create(edit) => self.create_board_card(project, actor, edit, now, None),
            Edit::Change(edit) => {
                let id = TaskId::new(edit.task_id);
                self.require_open(project, &id)?;
                if edit
                    .title
                    .as_ref()
                    .is_some_and(|t| t.len() > self.limits.max_title_bytes)
                {
                    return Err(invalid("title"));
                }
                let title = edit.title.map(|t| text::visible(&t));
                if title
                    .as_ref()
                    .is_some_and(|t| t.trim().is_empty() || t.len() > self.limits.max_title_bytes)
                {
                    return Err(invalid("title"));
                }
                if edit
                    .detail
                    .as_ref()
                    .is_some_and(|d| d.len() > self.limits.max_body_bytes)
                {
                    return Err(invalid("detail"));
                }
                let detail = edit.detail.map(|detail| text::visible(&detail));
                if detail
                    .as_ref()
                    .is_some_and(|detail| detail.len() > self.limits.max_body_bytes)
                {
                    return Err(invalid("detail"));
                }
                if !edit.set_labels && !edit.labels.is_empty() {
                    return Err(invalid("labels"));
                }
                let labels = edit.set_labels.then(|| labels(&edit.labels)).transpose()?;
                let priority = edit.priority.map(priority).transpose()?;
                let stage = edit.stage.map(stage).transpose()?;
                let row = self
                    .tasks
                    .get_mut(&id)
                    .map(Arc::make_mut)
                    .ok_or_else(|| missing(id.as_str()))?;
                if let Some(title) = title {
                    row.task.title = title;
                }
                if let Some(detail) = detail {
                    row.detail = detail;
                }
                if labels.is_some() || priority.is_some() || stage.is_some() {
                    let fields = row.fields.get_or_insert_with(TaskFields::default);
                    if let Some(labels) = labels {
                        fields.labels = labels;
                    }
                    if let Some(priority) = priority {
                        fields.priority = priority;
                    }
                    if let Some(stage) = stage {
                        fields.stage = stage;
                        // t-15815: a person who puts the card in To do gives it back to work: why it was given back, by an agent or by
                        // a flow (its Blocked), no longer keeps a flow from taking it. A review keeps its reviewer's no.
                        if stage == TaskStage::Todo as i32 && row.reviews.is_none() {
                            fields.release_reason.clear();
                            fields.released_by.clear();
                        }
                    }
                }
                self.task_changed(&id);
                self.emit_task_fields(&id);
                Ok(id)
            }
            Edit::Place(edit) => {
                let id = TaskId::new(edit.task_id);
                self.require_open(project, &id)?;
                let before = TaskId::new(edit.before_task_id);
                if !before.as_str().is_empty() {
                    self.require_open(project, &before)?;
                    if before == id {
                        return Ok(id);
                    }
                }
                let mut ordered: Vec<_> = self
                    .tasks
                    .iter()
                    .filter(|(other, row)| {
                        **other != id
                            && row.project == project
                            && !row.is_archived()
                            && matches!(row.task.state(), TaskState::Open)
                    })
                    .map(|(id, row)| {
                        let (rank, priority) =
                            row.fields.as_ref().map_or((0, 0), |f| (f.rank, f.priority));
                        (id.clone(), rank, priority)
                    })
                    .collect();
                ordered.sort_by_key(|(id, rank, priority)| {
                    (*rank == 0, *rank, Reverse(*priority), number(id))
                });
                let at = ordered
                    .iter()
                    .position(|(id, _, _)| *id == before)
                    .unwrap_or(ordered.len());
                let prev = at.checked_sub(1).map_or(0, |i| ordered[i].1);
                let next = ordered.get(at).map_or(0, |entry| entry.1);
                if next > prev.saturating_add(1) {
                    self.set_rank(&id, prev + (next - prev) / 2);
                } else {
                    ordered.insert(at, (id.clone(), 0, 0));
                    for (index, (id, _, _)) in ordered.into_iter().enumerate() {
                        self.set_rank(&id, (index as u64 + 1) * RANK_GAP);
                    }
                }
                Ok(id)
            }
            Edit::Archive(edit) => {
                let id = TaskId::new(edit.task_id);
                let row = self.board_row(project, &id)?;
                if !matches!(row.task.state(), TaskState::Open | TaskState::Done(_)) {
                    return Err(invalid("archive.task_id"));
                }
                if row.is_archived() != edit.archived {
                    if edit.archived {
                        let evictions = self.archive_rows(project, 1, &[])?;
                        self.purge_archive(project, evictions);
                    } else if self.active_task_count(project) >= MAX_SHARED_ACTIVE_TASKS {
                        return Err(full_active(project, self.active_task_count(project)));
                    }
                    self.mark_archive(project, &id, edit.archived);
                }
                Ok(id)
            }
            Edit::Reopen(edit) => {
                let id = TaskId::new(edit.task_id);
                let stage = stage(edit.stage)?;
                let row = self.board_row(project, &id)?;
                if row.is_archived() || !matches!(row.task.state(), TaskState::Done(_)) {
                    return Err(invalid("reopen.task_id"));
                }
                let row = self
                    .tasks
                    .get_mut(&id)
                    .map(Arc::make_mut)
                    .ok_or_else(|| missing(id.as_str()))?;
                row.task.reopen().map_err(|_| invalid("reopen.task_id"))?;
                row.fields.get_or_insert_with(TaskFields::default).stage = stage;
                self.task_changed(&id);
                self.emit_task_fields(&id);
                // A task that depends on it and is still open waits again; one already claimed keeps its claim.
                self.emit_dependents_fields(project, &id);
                Ok(id)
            }
            // ADR-0163 Amendment A: a person's Mark done or Send to review. The hub checked the claim revision the window read and
            // ended a claim first (as Take back does), so the task is open here; anything else changed since the window looked.
            Edit::Finish(finish) => {
                use agora_protocol::v1::{TaskFinishTarget, TaskReview, TaskReviewState};
                let review = match TaskFinishTarget::try_from(finish.target) {
                    Ok(TaskFinishTarget::Done) => false,
                    Ok(TaskFinishTarget::Review) => true,
                    _ => return Err(invalid("finish.target")),
                };
                // A board without Review has no review to wait in.
                if review && !self.review_enabled(project) {
                    return Err(invalid("finish.target"));
                }
                if finish.reason.len() > crate::mcp::TASK_RELEASE_REASON_BYTES {
                    return Err(invalid("finish.reason"));
                }
                let reason = text::visible(finish.reason.trim());
                let id = TaskId::new(&finish.task_id);
                let stale = || {
                    Error::new(ErrorCode::TaskFinishStale).with("task_id", finish.task_id.as_str())
                };
                let row = self.board_row(project, &id)?;
                if row.is_archived() || !matches!(row.task.state(), TaskState::Open) {
                    return Err(stale());
                }
                // ADR-0195: a task is done only once each task it depends on is (one that waits in Review let it start, not finish).
                if !review {
                    if let Err(e) = self.deps_finished(&finish.task_id, row) {
                        return Err(e.to_error(&self.limits));
                    }
                }
                // ADR-0126: a parent is done only once each subtask it keeps on the board is.
                if !review
                    && self.tasks.values().any(|child| {
                        child.project == project
                            && child.parent_task_id.as_ref() == Some(&id)
                            && !child.is_archived()
                            && !matches!(child.task.state(), TaskState::Done(_))
                    })
                {
                    return Err(Error::new(ErrorCode::TaskFinishHasOpenSubtasks)
                        .with("task_id", finish.task_id.as_str()));
                }
                let next = row
                    .review
                    .as_ref()
                    .map_or(Some(1), |r| r.metadata.report_revision.checked_add(1))
                    .ok_or_else(stale)?;
                let row = self
                    .tasks
                    .get_mut(&id)
                    .map(Arc::make_mut)
                    .ok_or_else(|| missing(&finish.task_id))?;
                row.task.finish_by_person(review).map_err(|_| stale())?;
                if review {
                    row.review = Some(super::ReviewReport {
                        metadata: TaskReview {
                            report_revision: next,
                            reported_at_ms: now,
                            state: TaskReviewState::Pending as i32,
                            reported_by_user_id: actor.to_owned(),
                            ..TaskReview::default()
                        },
                        refs: Vec::new(),
                        parent: None,
                    });
                    // The person's note is the report: untrusted text, shown as text.
                    row.summary = Some(reason);
                }
                self.task_changed(&id);
                if review {
                    self.review_changed(&id);
                }
                Ok(id)
            }
        }
    }

    fn require_open(&self, project: &str, id: &TaskId) -> Result<(), Error> {
        let row = self.board_row(project, id)?;
        if row.is_archived() || !matches!(row.task.state(), TaskState::Open) {
            return Err(invalid("task_id"));
        }
        Ok(())
    }

    fn set_rank(&mut self, id: &TaskId, rank: u64) {
        if let Some(row) = self.tasks.get_mut(id).map(Arc::make_mut) {
            let fields = row.fields.get_or_insert_with(TaskFields::default);
            if fields.rank != rank {
                fields.rank = rank;
                self.emit_task_fields(id);
            }
        }
    }

    /// ADR-0177 (a): makes room for `added` new cards on a shared board at its active limit by archiving the oldest Done cards (by task
    /// number), for whoever creates: a person's create and an agent's. The archive keeps its retention rules ([`archive_rows`](Self::archive_rows):
    /// the oldest archived cards beyond the bound go, never one another retained card still names, nor one in `protect`). `board.full` when
    /// there are not enough Done cards, or the archive cannot make room without dropping a referenced card; nothing is changed then.
    pub fn make_shared_room(
        &mut self,
        project: &str,
        added: usize,
        protect: &[TaskId],
    ) -> Result<(), Error> {
        let over = self
            .active_task_count(project)
            .saturating_add(added)
            .saturating_sub(MAX_SHARED_ACTIVE_TASKS);
        if over == 0 {
            return Ok(());
        }
        let mut done: Vec<_> = self
            .tasks
            .iter()
            .filter(|(_, row)| {
                row.project == project
                    && !row.is_archived()
                    && matches!(row.task.state(), TaskState::Done(_))
            })
            .map(|(id, _)| id.clone())
            .collect();
        if done.len() < over {
            return Err(full_active(project, self.active_task_count(project)));
        }
        done.sort_by_key(number);
        let evictions = self.archive_rows(project, over, protect)?;
        self.purge_archive(project, evictions);
        for id in done.into_iter().take(over) {
            self.mark_archive(project, &id, true);
        }
        Ok(())
    }

    pub fn check_shared_task_capacity(&self, project: &str, added: usize) -> Result<(), Error> {
        let active = self.active_task_count(project);
        if active.saturating_add(added) > MAX_SHARED_ACTIVE_TASKS {
            return Err(full_active(project, active));
        }
        Ok(())
    }

    /// The retained row belongs to this project, including genuinely archived rows.
    pub fn board_task(&self, project: &str, task: &str) -> Result<super::TaskEntry, Error> {
        let id = TaskId::new(task);
        self.board_row(project, &id).map(|row| self.entry(&id, row))
    }

    pub fn take_back(&mut self, project: &str, task: &str, owner: &AgentId) -> Result<(), Error> {
        let id = TaskId::new(task);
        self.board_row(project, &id)?;
        let row = self
            .tasks
            .get_mut(&id)
            .map(Arc::make_mut)
            .ok_or_else(|| missing(task))?;
        if !matches!(row.task.state(), TaskState::Claimed(_)) {
            return Err(invalid("task_state"));
        }
        row.task
            .release(owner)
            .map_err(|_| super::MeshError::NotTaskOwner(task.to_owned()).to_error(&self.limits))?;
        if let Some(fields) = row.fields.as_mut() {
            fields.release_reason.clear();
            fields.released_by.clear();
        }
        self.task_changed(&id);
        self.emit_task_fields(&id);
        self.close_needless_review(&id);
        Ok(())
    }

    /// Takes the reason card `id` was given back with, and who gave it, off the card.
    pub(super) fn clear_reason(&mut self, id: &TaskId) {
        let Some(fields) = self
            .tasks
            .get_mut(id)
            .map(Arc::make_mut)
            .and_then(|row| row.fields.as_mut())
        else {
            return;
        };
        if !fields.release_reason.is_empty() || !fields.released_by.is_empty() {
            fields.release_reason.clear();
            fields.released_by.clear();
            self.emit_task_fields(id);
        }
    }

    /// ADR-0163 (t-17069): a card the person takes back or returns from Review goes to the Backlog, also one that was taken from To do:
    /// left there, a flow takes it again at once. The person's To do sets the stage after it. Not for a claim the board itself ends.
    pub fn to_backlog(&mut self, id: &TaskId) {
        let Some(fields) = self
            .tasks
            .get_mut(id)
            .map(Arc::make_mut)
            .and_then(|row| row.fields.as_mut())
        else {
            return;
        };
        if std::mem::take(&mut fields.stage) != 0 {
            self.emit_task_fields(id);
        }
    }

    /// Read the open review without copying its description or history.
    pub fn flow_review_left(&self, project: &str, review: &str, task: &str) -> bool {
        self.board_row(project, &TaskId::new(review))
            .is_ok_and(|row| {
                row.reviews.as_ref().is_some_and(|id| id.as_str() == task)
                    && matches!(row.task.state(), TaskState::Open)
                    && crate::flow_drive::review_left(row.fields.as_ref())
            })
    }

    /// t-17137: a review card a flow gives gets the mark of To do with its claim, as the work it reviews has: a person's take-back clears it,
    /// and an agent that ends or a give that never arrived does not. Unseen while an agent holds the card.
    pub fn flow_marks_review(&mut self, id: &TaskId) {
        let todo = agora_protocol::v1::TaskStage::Todo as i32;
        let Some(row) = self
            .tasks
            .get_mut(id)
            .map(Arc::make_mut)
            .filter(|row| Self::is_flow_review(row))
        else {
            return;
        };
        let fields = row.fields.get_or_insert_with(TaskFields::default);
        if std::mem::replace(&mut fields.stage, todo) != todo {
            self.emit_task_fields(id);
        }
    }

    /// Whether an agent holds the review card `id` of a flow without that mark: it was given before Agora set it.
    pub fn flow_review_unmarked(&self, id: &TaskId) -> bool {
        self.tasks.get(id).is_some_and(|row| {
            Self::is_flow_review(row)
                && !row.is_archived()
                && matches!(row.task.state(), TaskState::Claimed(_))
                && row
                    .fields
                    .as_ref()
                    .is_none_or(|f| f.stage != agora_protocol::v1::TaskStage::Todo as i32)
        })
    }

    /// ADR-0169 (t-6003 Q9): the actor a flow's move names as the one that gave a card back.
    pub const FLOW_RELEASER: &'static str = "flow";
    /// ADR-0169 Amendment F: what stands before a flow's name where a report says who returned it. A person's id has no colon.
    pub const FLOW_DECIDER: &'static str = "flow:";

    /// ADR-0169 (t-6003 Q9): the next card a flow's `take` picks, by the board's order ([`backlog_order`]: the place a person gave it,
    /// then the higher priority, then the older): open, not archived, not a review task, every dependency done, carrying `label` when one
    /// is named (as the window compares labels: trimmed, without case), and given back (`blocked`: with a release reason, but not one the
    /// flow itself parked, t-7128) or in To do (`todo`: its stage, and no reason). t-15684: a card in the Backlog is nobody's yet; the
    /// owner signs a flow that "takes only cards in To do".
    pub fn flow_next_task(
        &self,
        project: &str,
        given_back: bool,
        label: Option<&str>,
    ) -> Option<TaskId> {
        self.flow_next_task_but(project, given_back, label, &[])
    }

    /// [`Self::flow_next_task`], passing over the tasks in `skip` (t-6653: those whose run the owner stopped under the flow in force).
    pub fn flow_next_task_but(
        &self,
        project: &str,
        given_back: bool,
        label: Option<&str>,
        skip: &[String],
    ) -> Option<TaskId> {
        let label = label.map(|l| l.trim().to_lowercase());
        self.tasks
            .iter()
            .filter(|(id, _)| {
                !skip.iter().any(|s| s == id.as_str()) && !self.behind.contains_key(*id)
            })
            .filter(|(_, row)| {
                row.project == project
                    && !row.is_archived()
                    && row.reviews.is_none()
                    && matches!(row.task.state(), TaskState::Open)
                    && row.depends_on.iter().all(|d| {
                        self.tasks
                            .get(d)
                            .is_some_and(|x| matches!(x.task.state(), TaskState::Done(_)))
                    })
            })
            .filter(|(_, row)| {
                let fields = row.fields.as_ref();
                let reason = fields.is_some_and(|f| !f.release_reason.is_empty());
                // t-7128: a card the flow itself parked (Blocked, by `flow`) is the person's to return: `take blocked` takes the cards
                // an agent gave back, never the flow's own park, or a give that is given back again would be taken again at once.
                let parked = fields.is_some_and(|f| f.released_by == Self::FLOW_RELEASER);
                let to_do = fields.is_some_and(|f| f.stage == TaskStage::Todo as i32);
                reason == given_back
                    && (given_back || to_do)
                    && !(given_back && parked)
                    && label.as_ref().is_none_or(|want| {
                        fields.is_some_and(|f| {
                            f.labels.iter().any(|l| l.trim().to_lowercase() == *want)
                        })
                    })
            })
            .min_by_key(|(id, row)| (backlog_order(row.fields.as_ref()), number(id)))
            .map(|(id, _)| id.clone())
    }

    /// ADR-0169 (t-6003 Q9): a flow's `move`. The card goes back to open (from its holder, if one holds it): with `reason`, given back by
    /// the flow (Blocked); without, with no reason, in To do. Never out of Review or Done
    /// (ADR-0163): a reported card is the person's.
    pub fn flow_set_aside(
        &mut self,
        project: &str,
        task: &str,
        reason: Option<&str>,
    ) -> Result<(), Error> {
        let id = TaskId::new(task);
        self.board_row(project, &id)?;
        let row = self
            .tasks
            .get_mut(&id)
            .map(Arc::make_mut)
            .ok_or_else(|| missing(task))?;
        match row.task.state().clone() {
            TaskState::Open => {}
            TaskState::Claimed(holder) => {
                row.task
                    .release(&holder)
                    .map_err(|_| invalid("task_state"))?;
            }
            TaskState::Review(_) | TaskState::Done(_) => return Err(invalid("task_state")),
        }
        let fields = row.fields.get_or_insert_with(TaskFields::default);
        match reason {
            Some(reason) => {
                fields.release_reason = text::visible(reason);
                fields.released_by = Self::FLOW_RELEASER.to_owned();
            }
            None => {
                fields.release_reason.clear();
                fields.released_by.clear();
                fields.stage = TaskStage::Todo as i32;
            }
        }
        self.task_changed(&id);
        self.emit_task_fields(&id);
        Ok(())
    }

    /// ADR-0169 Amendment F: the number of the report on `task` that a flow may take back: an agent's, which waits for the person. `None`
    /// for one a person sent to Review themselves, for that of a subtask, whose parent waits for it, and when no report waits.
    pub fn flow_report(&self, project: &str, task: &str) -> Option<u64> {
        let row = self.board_row(project, &TaskId::new(task)).ok()?;
        let report = row.review.as_ref()?;
        let theirs = report.metadata.state() == agora_protocol::v1::TaskReviewState::Pending
            && report.metadata.reported_by_user_id.is_empty();
        let outside = row.parent_task_id.is_some() || report.parent.is_some();
        (theirs && !outside && !row.is_archived()).then_some(report.metadata.report_revision)
    }

    /// ADR-0169 Amendment F: `flow` takes the report `revision` on `task` back, to give the task again: a check of the flow failed, or the
    /// reviewer it asked said no. Only the report [`Self::flow_report`] names, which has that number: a newer one stays where it is. The
    /// report is closed as returned by the flow, so no older press fits the next one, and with it the review of it the flow made. The card
    /// is open in To do, for the give that follows in the same write.
    pub fn flow_send_back(
        &mut self,
        project: &str,
        task: &str,
        revision: u64,
        flow: &str,
        now_ms: u64,
    ) -> Result<(), super::MeshError> {
        let id = TaskId::new(task);
        if self.flow_report(project, task) != Some(revision) {
            return Err(super::MeshError::TaskReviewStale(task.into()));
        }
        let by = format!("{}{flow}", Self::FLOW_DECIDER);
        let back = super::ReviewAnswer::Return { note: "" };
        self.review_decide_kept(project, task, revision, &by, back, now_ms, true)?;
        if let Some(row) = self.tasks.get_mut(&id).map(Arc::make_mut) {
            row.fields.get_or_insert_with(TaskFields::default).stage = TaskStage::Todo as i32;
        }
        self.emit_task_fields(&id);
        Ok(())
    }

    /// ADR-0169 (t-6003 S3b-3b): a flow's give on a machine's own board: open task `id` of `project` is claimed for `target` (a
    /// registered agent of the project) as [`Mesh::dispatch`] claims it, any reason it was given back with is cleared (the card is in
    /// Doing now), and the prompt carries the note the flow's edge left ([`crate::dispatch::build_flow_prompt`]).
    pub fn flow_dispatch(
        &mut self,
        project: &str,
        target: &AgentId,
        id: &str,
        note: Option<&str>,
        tail: Option<&str>,
        refused: Option<(&str, &str)>,
    ) -> Result<String, super::MeshError> {
        if self.agents.get(target).is_none_or(|a| a.project != project) {
            return Err(super::MeshError::RecipientUnknown(
                target.as_str().to_string(),
            ));
        }
        self.task_claim(target, id)?;
        let tid = TaskId::new(id);
        self.flow_marks_review(&tid);
        let given_back = self.flow_take_given_back(project, id);
        let rec = self
            .tasks
            .get(&tid)
            .ok_or_else(|| super::MeshError::TaskUnknown(id.into()))?;
        let prompt = crate::dispatch::build_flow_prompt(
            project,
            id,
            &rec.task.title,
            &rec.detail,
            crate::dispatch::FlowExtras {
                // A review a person or an agent made by hand keeps its own words: the line is for one a flow made.
                reviews: rec
                    .reviews
                    .as_ref()
                    .filter(|_| {
                        rec.fields
                            .as_ref()
                            .is_some_and(|f| f.created_by == Self::FLOW_RELEASER)
                    })
                    .map(TaskId::as_str),
                note,
                refused,
                given_back: given_back.as_deref(),
                returned: self.returned_note(id),
                tail,
            },
            self.limits.max_body_bytes,
        );
        Ok(prompt)
    }

    /// t-15894: a flow gives the card `task` of `project`: why it was given back before is no longer on the card, and is answered for the
    /// give's prompt. `None` when it was not given back, or by the flow itself (its Blocked).
    pub fn flow_take_given_back(&mut self, project: &str, task: &str) -> Option<String> {
        let id = TaskId::new(task);
        let row = self
            .tasks
            .get_mut(&id)
            .map(Arc::make_mut)
            .filter(|r| r.project == project)?;
        let fields = row
            .fields
            .as_mut()
            .filter(|f| !f.release_reason.is_empty() || !f.released_by.is_empty())?;
        let reason = std::mem::take(&mut fields.release_reason);
        let by = std::mem::take(&mut fields.released_by);
        self.emit_task_fields(&id);
        (by != Self::FLOW_RELEASER && !reason.is_empty()).then_some(reason)
    }

    /// t-15676: the reviewer's reason when `review`, a review task a flow made for `task`, was given back by its reviewer and still
    /// stands on the board. `None` for a card the flow itself parked, a review of another task, and one closed already.
    pub fn flow_refused_review(&self, project: &str, review: &str, task: &str) -> Option<String> {
        let row = self.tasks.get(&TaskId::new(review))?;
        let fields = row.fields.as_ref()?;
        (row.project == project
            && !fields.archived
            && row.reviews.as_ref().is_some_and(|r| r.as_str() == task)
            && matches!(row.task.state(), TaskState::Open)
            && fields.released_by != Self::FLOW_RELEASER
            && !fields.release_reason.is_empty())
        .then(|| fields.release_reason.clone())
    }

    /// t-17069: the review task a flow made for `task` that its reviewer gave back with a reason, when an earlier run of the card left it:
    /// the newest review of the task, whoever made that, and still open ([`Self::flow_refused_review`]).
    pub fn flow_left_review(&self, project: &str, task: &str) -> Option<&str> {
        let (id, row) = self
            .tasks
            .iter()
            .filter(|(_, row)| {
                row.project == project && row.reviews.as_ref().is_some_and(|r| r.as_str() == task)
            })
            .max_by_key(|(id, _)| number(id))?;
        (Self::is_flow_review(row)
            && self
                .flow_refused_review(project, id.as_str(), task)
                .is_some())
        .then(|| id.as_str())
    }

    /// ADR-0169 decision 4 (t-6003 S3b-3c): the agent whose checkout a flow's check of task `id` of `project` runs in: the one that
    /// holds it, or that reported it and no person decided it yet (Review). Never for an open, finished or archived task.
    pub fn flow_check_holder(&self, project: &str, id: &str) -> Option<&AgentId> {
        let rec = self.tasks.get(&TaskId::new(id))?;
        if rec.project != project || rec.is_archived() {
            return None;
        }
        match rec.task.state() {
            TaskState::Claimed(agent) | TaskState::Review(agent) => Some(agent),
            TaskState::Open | TaskState::Done(_) => None,
        }
    }

    /// t-15960: the agent that finished task `id` of `project`, on the board and not archived: on a board without Review its report does. The
    /// caller says whether a flow's run still works on that task.
    pub fn task_finisher(&self, project: &str, id: &str) -> Option<&AgentId> {
        let rec = self.tasks.get(&TaskId::new(id))?;
        if rec.project != project || rec.is_archived() {
            return None;
        }
        match rec.task.state() {
            TaskState::Done(agent) => Some(agent),
            _ => None,
        }
    }

    // Link a flow's review before insert_task emits its first change.
    fn create_board_card(
        &mut self,
        project: &str,
        actor: &str,
        edit: agora_protocol::v1::BoardTaskCreate,
        now: u64,
        review: Option<(TaskId, super::Holders)>,
    ) -> Result<TaskId, Error> {
        let (reviews, authors) = review
            .map(|(id, authors)| (Some(id), authors))
            .unwrap_or_default();
        if edit.depends_on.len() > self.limits.max_depends_on
            || edit.depends_on.iter().any(|id| id.len() > 128)
        {
            return Err(invalid("depends_on"));
        }
        if edit.title.len() > self.limits.max_title_bytes {
            return Err(invalid("title"));
        }
        let title = text::visible(&edit.title);
        if title.trim().is_empty() {
            return Err(invalid("title"));
        }
        if edit.detail.len() > self.limits.max_body_bytes {
            return Err(invalid("detail"));
        }
        let detail = text::visible(&edit.detail);
        let deps = self
            .validate_task(project, &title, &detail, &edit.depends_on)
            .map_err(|e| e.to_error(&self.limits))?;
        let fields = TaskFields {
            created_by: actor.to_owned(),
            priority: priority(edit.priority)?,
            labels: labels(&edit.labels)?,
            stage: stage(edit.stage)?,
            ..Default::default()
        };
        let counter = AgentId::new(format!("@{actor}"));
        self.may_create_task(&counter, now)
            .map_err(|e| e.to_error(&self.limits))?;
        self.make_shared_room(project, 1, &deps)?;
        let id = TaskId::new(self.id("t"));
        self.insert_task(
            id.clone(),
            TaskRec {
                task: Task::new(id.clone(), title),
                project: project.to_owned(),
                creator: None,
                detail,
                depends_on: deps,
                parent_task_id: None,
                summary: None,
                review: None,
                fields: Some(fields),
                reviews,
                holders: super::Holders::default(),
                authors,
                handed: None,
            },
        );
        self.count_task_created(&counter, now);
        Ok(id)
    }

    /// ADR-0155 and t-6003 Q7(a): the review task a flow makes for task `reviews` of `project` (open, on the board, not archived), as
    /// the board's own create makes a card (its limits and rates, by [`Self::FLOW_RELEASER`] as its creator), titled as the task it
    /// reviews and linked to it: the reviewed task's holders so far may never take it.
    pub fn flow_create_review(
        &mut self,
        project: &str,
        reviews: &str,
        now: u64,
    ) -> Result<TaskId, Error> {
        let (link, authors) = self
            .review_link(project, reviews)
            .map_err(|e| e.to_error(&self.limits))?;
        let title = self
            .tasks
            .get(&link)
            .map(|t| t.task.title.clone())
            .ok_or_else(|| missing(reviews))?;
        let id = self.create_board_card(
            project,
            Self::FLOW_RELEASER,
            agora_protocol::v1::BoardTaskCreate {
                title,
                ..Default::default()
            },
            now,
            Some((link, authors)),
        )?;
        self.task_changed(&id);
        Ok(id)
    }

    pub fn give_back(&mut self, by: &AgentId, task: &str, raw: &str) -> Result<(), Error> {
        if task.is_empty() || task.len() > 128 {
            return Err(invalid("task_id"));
        }
        if raw.len() > crate::mcp::TASK_RELEASE_REASON_BYTES || raw.trim().is_empty() {
            return Err(invalid("reason"));
        }
        let reason = text::visible(raw);
        if reason.len() > crate::mcp::TASK_RELEASE_REASON_BYTES {
            return Err(invalid("reason"));
        }
        let id = self
            .visible_task(by, task)
            .map_err(|e| e.to_error(&self.limits))?;
        let row = self
            .tasks
            .get_mut(&id)
            .map(Arc::make_mut)
            .ok_or_else(|| missing(task))?;
        row.task
            .release(by)
            .map_err(|_| super::MeshError::NotTaskOwner(task.to_owned()).to_error(&self.limits))?;
        let fields = row.fields.get_or_insert_with(TaskFields::default);
        fields.release_reason = reason;
        fields.released_by = by.as_str().to_owned();
        self.task_changed(&id);
        self.emit_task_fields(&id);
        self.close_needless_review(&id);
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::broker::{AgentInfo, Limits, TaskEntry, TaskStatus};
    use agora_protocol::v1::{BoardTaskArchive, BoardTaskChange, BoardTaskCreate};

    fn new_task(title: &str, depends_on: &[&str]) -> Edit {
        Edit::Create(BoardTaskCreate {
            title: title.into(),
            depends_on: depends_on.iter().map(|id| (*id).into()).collect(),
            ..Default::default()
        })
    }

    /// t-7128, the maintainer's hub: a flow that takes from Blocked gave a stale card to an agent, the agent gave it back, the flow
    /// parked it (Blocked, by `flow`) and took it again at once, round after round. The park is the person's to return; a card an agent
    /// gave back is still taken once.
    #[test]
    fn a_take_from_blocked_does_not_retake_the_card_the_flow_parked() {
        use crate::flow_drive::{decide, Decision, FlowRuntime, Reach, StepIn};
        let mut mesh = Mesh::new(Limits::default());
        let holder = agent(&mut mesh, "node/a");
        let id = mesh
            .edit_board("p", "owner", new_task("stale", &[]), 0)
            .unwrap();
        let flow = agora_core::flow::parse(
            b"format = 1\nname = \"f\"\nslots = [\"developer\"]\n\n[[steps]]\nid = \"take\"\nkind = \"take\"\ncolumn = \"blocked\"\nnext = \"give\"\n\n[[steps]]\nid = \"give\"\nkind = \"give\"\nslot = \"developer\"\nnext = \"wait\"\n\n[[steps]]\nid = \"wait\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"take\"\n",
        )
        .unwrap();
        let statement = agora_protocol::v1::FlowStatement::default();
        let team = agora_core::team::TeamState::default();
        let rt = FlowRuntime::enabled([1; 32]);
        let step = StepIn {
            project: "p",
            flow: &flow,
            statement: &statement,
            sha256: [1; 32],
            expires_at_ms: u64::MAX,
            team: &team,
            review_on: false,
            reopen_reported: false,
            claim_revision: None,
            reach: Reach::Anywhere,
            now_ms: 1000,
            held_elsewhere: &[],
            away_ms: 0,
            hands: None,
        };
        let mut rid = || Some([7u8; 16]);
        let mut decided = |mesh: &Mesh| {
            let mut log = Vec::new();
            let d = decide(&step, &rt, mesh, &mut rid, &mut log);
            !matches!(d, Decision::Wait)
        };
        // To do: this flow takes only what was given back.
        assert!(!decided(&mesh));
        // An agent gave it back: taken.
        mesh.task_claim(&holder, id.as_str()).unwrap();
        mesh.give_back(&holder, id.as_str(), "stuck").unwrap();
        assert!(decided(&mesh), "a card an agent gave back is taken");
        // The flow parked it (the agent gave its give back again): not taken again by the flow until a person returns it.
        mesh.flow_set_aside("p", id.as_str(), Some("blocked"))
            .unwrap();
        assert!(!decided(&mesh), "the flow's own park is not retaken");
    }

    /// t-15815: a card a flow parked, or an agent gave back, goes back to work by the person's own move to To do, also from To do; no
    /// other edit does it, and none takes a reviewer's reason away.
    #[test]
    fn a_persons_to_do_gives_a_parked_card_back_to_the_flow() {
        let mut mesh = Mesh::new(Limits::default());
        let holder = agent(&mut mesh, "node/a");
        let id = mesh
            .edit_board("p", "owner", new_task("card", &[]), 0)
            .unwrap();
        let reason = |mesh: &Mesh, id: &TaskId| {
            let fields = mesh.tasks[id].fields.clone().unwrap();
            (fields.release_reason, fields.released_by)
        };
        let change = |id: &TaskId, stage: Option<TaskStage>| {
            Edit::Change(BoardTaskChange {
                task_id: id.as_str().to_owned(),
                title: Some("another".into()),
                priority: Some(2),
                set_labels: true,
                stage: stage.map(|s| s as i32),
                ..Default::default()
            })
        };
        let next = |mesh: &Mesh| mesh.flow_next_task("p", false, None);
        mesh.edit_board("p", "owner", change(&id, Some(TaskStage::Todo)), 0)
            .unwrap();
        assert_eq!(next(&mesh), Some(id.clone()));
        for by_flow in [true, false] {
            if by_flow {
                mesh.flow_set_aside("p", id.as_str(), Some("blocked"))
                    .unwrap();
            } else {
                mesh.task_claim(&holder, id.as_str()).unwrap();
                mesh.give_back(&holder, id.as_str(), "stuck").unwrap();
            }
            let why = reason(&mesh, &id);
            for stays in [None, Some(TaskStage::Unspecified)] {
                mesh.edit_board("p", "owner", change(&id, stays), 1)
                    .unwrap();
                assert_eq!((reason(&mesh, &id), next(&mesh)), (why.clone(), None));
            }
            for _ in 0..2 {
                mesh.edit_board("p", "owner", change(&id, Some(TaskStage::Todo)), 2)
                    .unwrap();
                assert_eq!(reason(&mesh, &id), (String::new(), String::new()));
                assert_eq!(next(&mesh), Some(id.clone()));
            }
        }
        let reviewer = agent(&mut mesh, "node/b");
        mesh.task_claim(&holder, id.as_str()).unwrap();
        mesh.task_complete(&holder, id.as_str(), "done").unwrap();
        let review = mesh.flow_create_review("p", id.as_str(), 3).unwrap();
        mesh.task_claim(&reviewer, review.as_str()).unwrap();
        mesh.give_back(&reviewer, review.as_str(), "no test")
            .unwrap();
        mesh.edit_board("p", "owner", change(&review, Some(TaskStage::Todo)), 4)
            .unwrap();
        assert_eq!(
            mesh.flow_refused_review("p", review.as_str(), id.as_str()),
            Some("no test".into())
        );
    }

    /// t-17069: the review an earlier run left on a card is the newest one, given back with a reason. One let go without a word is none, and
    /// neither is an older one behind it.
    #[test]
    fn the_review_an_earlier_run_left_has_a_reason_and_is_the_newest() {
        let mut mesh = Mesh::new(Limits::default());
        let (holder, reviewer) = (agent(&mut mesh, "node/a"), agent(&mut mesh, "node/b"));
        let id = mesh
            .edit_board("p", "owner", new_task("card", &[]), 0)
            .unwrap();
        mesh.task_claim(&holder, id.as_str()).unwrap();
        mesh.task_complete(&holder, id.as_str(), "done").unwrap();
        assert_eq!(mesh.flow_left_review("p", id.as_str()), None);
        let first = mesh.flow_create_review("p", id.as_str(), 1).unwrap();
        mesh.task_claim(&reviewer, first.as_str()).unwrap();
        assert_eq!(mesh.flow_left_review("p", id.as_str()), None, "still held");
        mesh.task_release(&reviewer, first.as_str());
        assert_eq!(mesh.flow_left_review("p", id.as_str()), None, "no word");
        mesh.task_claim(&reviewer, first.as_str()).unwrap();
        mesh.give_back(&reviewer, first.as_str(), "no test")
            .unwrap();
        assert_eq!(
            mesh.flow_left_review("p", id.as_str()),
            Some(first.as_str())
        );
        assert_eq!(mesh.flow_left_review("q", id.as_str()), None);
        mesh.flow_create_review("p", id.as_str(), 2).unwrap();
        assert_eq!(mesh.flow_left_review("p", id.as_str()), None, "a newer one");
    }

    fn archive(task: &TaskId, archived: bool) -> Edit {
        Edit::Archive(BoardTaskArchive {
            task_id: task.as_str().to_owned(),
            archived,
        })
    }

    fn agent(mesh: &mut Mesh, id: &str) -> AgentId {
        let id = AgentId::new(id);
        mesh.register(AgentInfo {
            id: id.clone(),
            kind: "fixture".into(),
            node: "node".into(),
            project: "p".into(),
            label: id.as_str().into(),
            worktree: String::new(),
            state: "idle".into(),
        });
        id
    }

    /// ADR-0177: archiving removes the archived cards beyond the bound that nothing retained refers to, oldest first. A review card
    /// refers to the card it reviews (`reviews`, ADR-0155) as a child to its parent and a dependent to its dependency, and
    /// `trim_done` keeps all three; so does the archive.
    #[test]
    fn an_archived_card_a_retained_card_reviews_is_not_evicted_for_room() {
        let (mut mesh, work) = full_archive("reviews");
        archive_one_more(&mut mesh);
        assert!(
            mesh.board_task("p", work.as_str()).is_ok(),
            "the reviewed card stays"
        );
        assert!(
            mesh.board_task("p", "t-10000").is_err(),
            "the oldest card nothing refers to went"
        );
    }

    /// The control: the same board with the card referred to as a dependency or as a parent, kept as it always was.
    #[test]
    fn an_archived_card_a_retained_card_depends_on_or_is_child_of_is_not_evicted_for_room() {
        for link in ["depends_on", "parent_task_id"] {
            let (mut mesh, work) = full_archive(link);
            archive_one_more(&mut mesh);
            assert!(mesh.board_task("p", work.as_str()).is_ok(), "{link}");
            assert!(mesh.board_task("p", "t-10000").is_err(), "{link}");
        }
    }

    /// t-19270: an undo copy is taken at every call on a shared board, so it costs no copy of the cards; a change makes only its own card
    /// new, and the copy keeps the old one.
    #[test]
    fn a_copy_shares_every_card_until_one_changes() {
        let mut mesh = Mesh::new(Limits::default());
        let ids = ["one", "two"].map(|title| {
            mesh.edit_board("p", "owner", new_task(title, &[]), 0)
                .unwrap()
        });
        let copy = mesh.clone();
        let before = copy.export_tasks();
        let shared = |mesh: &Mesh| {
            ids.clone()
                .map(|id| Arc::ptr_eq(&mesh.tasks[&id], &copy.tasks[&id]))
        };
        assert_eq!(shared(&mesh), [true, true]);
        mesh.edit_board("p", "owner", archive(&ids[0], true), 1)
            .unwrap();
        assert_eq!(shared(&mesh), [false, true]);
        assert!(mesh.tasks[&ids[0]].is_archived());
        assert_eq!(copy.export_tasks(), before);
    }

    /// A board whose archive holds exactly [`ARCHIVED`] cards: `t-1` (referred to by `t-2` through `link`) and, from `t-10000` on,
    /// cards nothing refers to.
    fn full_archive(link: &str) -> (Mesh, TaskId) {
        let mut mesh = Mesh::new(Limits::default());
        let work = mesh
            .edit_board("p", "owner", new_task("work", &[]), 0)
            .unwrap();
        let review = mesh
            .edit_board("p", "owner", new_task("review", &[]), 1)
            .unwrap();
        let row = mesh.tasks.get_mut(&review).map(Arc::make_mut).unwrap();
        match link {
            "reviews" => row.reviews = Some(work.clone()),
            "parent_task_id" => row.parent_task_id = Some(work.clone()),
            _ => row.depends_on.push(work.clone()),
        }
        mesh.edit_board("p", "owner", archive(&work, true), 2)
            .unwrap();
        for n in 0..ARCHIVED - 1 {
            let id = TaskId::new(format!("t-{}", 10_000 + n));
            let fields = TaskFields {
                archived: true,
                ..Default::default()
            };
            let record = TaskRec {
                task: Task::new(id.clone(), "filler"),
                project: "p".to_owned(),
                creator: None,
                detail: String::new(),
                depends_on: Vec::new(),
                parent_task_id: None,
                summary: None,
                review: None,
                fields: Some(fields),
                reviews: None,
                holders: super::super::Holders::default(),
                authors: super::super::Holders::default(),
                handed: None,
            };
            mesh.insert_task(id, record);
        }
        assert_eq!(archived_cards(&mesh), ARCHIVED);
        (mesh, work)
    }

    fn archived_cards(mesh: &Mesh) -> usize {
        mesh.tasks
            .values()
            .filter(|r| r.project == "p" && r.is_archived())
            .count()
    }

    /// Archives one more card, over the bound: one archived card goes for room, and the bound is kept.
    fn archive_one_more(mesh: &mut Mesh) {
        let one_more = mesh
            .edit_board("p", "owner", new_task("one more", &[]), 3)
            .unwrap();
        mesh.edit_board("p", "owner", archive(&one_more, true), 4)
            .unwrap();
        assert_eq!(archived_cards(mesh), ARCHIVED, "the bound is kept");
    }

    /// t-18548: room in the archive is never made by removing a card held behind: the next one goes, and its holder still has work.
    #[test]
    fn t18548_a_full_archive_keeps_a_card_held_behind() {
        let (mut mesh, _) = full_archive("reviews");
        let holder = agent(&mut mesh, "node/a");
        let (held, next) = (TaskId::new("t-10000"), TaskId::new("t-10001"));
        mesh.hold_behind([(held.clone(), Some(holder.clone()))]);
        archive_one_more(&mut mesh);
        assert!(mesh.tasks.contains_key(&held) && !mesh.tasks.contains_key(&next));
        assert!(mesh.is_behind(held.as_str()) && mesh.has_work(&holder));
    }

    /// Evidence audit, T10 (G020): a fixed-seed sweep of every call that writes a string every window's snapshot carries whole (task
    /// titles, details, summaries, labels, a give-back's reason, lease paths): oversized, NUL, hidden and bidi characters, multibyte at the
    /// cut, empty. After every call each stored string is within its bound and the leases within their counts and bytes. The sweep must
    /// have reached each call's accepting path (the counts below), so a quiet pass cannot mean nothing ran.
    #[test]
    fn every_string_a_snapshot_carries_stays_within_its_bound_under_a_fixed_seed_sweep() {
        use agora_protocol::v1::TaskFinishTarget;
        let mut seed: u64 = 0x9e3779b97f4a7c15;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let alpha: [&str; 14] = [
            "a", "é", "€", "😀", "\0", "\u{200b}", "\u{202e}", "\n", "\t", " ", "/", "\\", ".", "ß",
        ];
        let gen = |n: &mut dyn FnMut() -> u64, bytes: usize| -> String {
            let mut out = String::new();
            let pick = alpha[(n() % alpha.len() as u64) as usize];
            let mixed = n().is_multiple_of(2);
            while out.len() < bytes {
                let a = if mixed {
                    alpha[(n() % alpha.len() as u64) as usize]
                } else {
                    pick
                };
                out.push_str(a);
            }
            out
        };
        let lim = Limits::default();
        let sizes = [
            0usize, 1, 31, 32, 33, 127, 128, 129, 200, 511, 512, 513, 1023, 1024, 1025, 2560,
        ];
        let mut mesh = Mesh::new(Limits::default());
        let me = agent(&mut mesh, "node/a");
        mesh.enable_review("p");
        let (mut ok_create, mut ok_edit, mut ok_finish, mut ok_back, mut ok_lease, mut max_title) =
            (0, 0, 0, 0, 0, 0usize);
        let mut made: Vec<TaskId> = Vec::new();
        let mut bad: Vec<String> = Vec::new();
        for round in 0..4000u32 {
            let size = sizes[(next() % sizes.len() as u64) as usize];
            let text = gen(&mut next, size);
            let before = mesh.export_tasks().1.len();
            match next() % 9 {
                0 => {
                    let r = mesh.task_create(&me, &text, "d", &[]);
                    if let Ok(t) = r {
                        made.push(t);
                    } else if mesh.export_tasks().1.len() != before {
                        bad.push(format!("{round}: refused task_create changed the board"));
                    }
                }
                1 => {
                    if let Ok(t) = mesh.edit_board(
                        "p",
                        "owner",
                        Edit::Create(BoardTaskCreate {
                            title: text.clone(),
                            detail: gen(&mut next, size),
                            labels: vec![gen(&mut next, size % 40)],
                            ..Default::default()
                        }),
                        u64::from(round),
                    ) {
                        made.push(t);
                        ok_create += 1;
                    }
                }
                2 if !made.is_empty() => {
                    let t = made[(next() % made.len() as u64) as usize].clone();
                    if mesh
                        .edit_board(
                            "p",
                            "owner",
                            Edit::Change(BoardTaskChange {
                                task_id: t.as_str().to_owned(),
                                title: Some(text.clone()),
                                detail: Some(gen(&mut next, size)),
                                set_labels: true,
                                labels: vec![gen(&mut next, size % 40), gen(&mut next, 3)],
                                ..Default::default()
                            }),
                            u64::from(round),
                        )
                        .is_ok()
                    {
                        ok_edit += 1;
                    }
                }
                3 if !made.is_empty() => {
                    let t = made[(next() % made.len() as u64) as usize].clone();
                    if mesh
                        .edit_board(
                            "p",
                            "owner",
                            Edit::Finish(agora_protocol::v1::BoardTaskFinish {
                                task_id: t.as_str().to_owned(),
                                target: TaskFinishTarget::Review as i32,
                                claim_revision: 0,
                                reason: text.clone(),
                                authorization: None,
                            }),
                            u64::from(round),
                        )
                        .is_ok()
                    {
                        ok_finish += 1;
                    }
                }
                4 if !made.is_empty() => {
                    let t = made[(next() % made.len() as u64) as usize].clone();
                    if mesh.task_claim(&me, t.as_str()).is_ok()
                        && mesh.give_back(&me, t.as_str(), &text).is_ok()
                    {
                        ok_back += 1;
                    }
                }
                5 => {
                    let n = (next() % 4) as usize + 1;
                    let paths: Vec<String> = (0..n).map(|_| gen(&mut next, size)).collect();
                    let r = mesh.lease_acquire(&me, &paths, 60_000, u64::from(round));
                    if r.is_ok() {
                        ok_lease += 1;
                    }
                }
                _ => {
                    let _ = mesh.task_create_subtask(
                        &me,
                        &text,
                        &gen(&mut next, 5),
                        &[],
                        made.first().map_or("t-0", |t| t.as_str()),
                    );
                }
            }
            // The invariants after every call.
            for e in mesh.export_tasks().1 {
                if e.title.len() > lim.max_title_bytes {
                    bad.push(format!("{round}: title {} bytes", e.title.len()));
                }
                if e.detail.len() > lim.max_body_bytes {
                    bad.push(format!("{round}: detail {} bytes", e.detail.len()));
                }
                if let Some(f) = &e.fields {
                    if f.release_reason.len() > crate::mcp::TASK_RELEASE_REASON_BYTES {
                        bad.push(format!("{round}: reason {} bytes", f.release_reason.len()));
                    }
                    if f.labels.len() > 8
                        || f.labels.iter().any(|l| {
                            l.is_empty()
                                || l.len() > 32
                                || l.chars().any(|c| c.is_control() || text::is_hidden(c))
                        })
                    {
                        bad.push(format!("{round}: labels {:?}", f.labels));
                    }
                }
                max_title = max_title.max(e.title.len());
                if let Some(s) = &e.summary {
                    if s.len() > lim.max_body_bytes {
                        bad.push(format!("{round}: summary {} bytes", s.len()));
                    }
                }
            }
            let held: Vec<_> = mesh.live_leases("p", u64::from(round));
            let mut total = 0usize;
            for (path, holder, _) in &held {
                if path.len() > lim.max_lease_path_bytes {
                    bad.push(format!("{round}: lease path {} bytes", path.len()));
                }
                if holder == &me {
                    total += path.len();
                }
            }
            if total > lim.max_lease_bytes_held {
                bad.push(format!("{round}: lease bytes {total}"));
            }
            if held.len() > lim.max_leases_held {
                bad.push(format!("{round}: leases {}", held.len()));
            }
        }
        assert!(
            ok_create > 10 && ok_edit > 5 && ok_finish > 20 && ok_back > 20 && ok_lease > 20,
            "the sweep reached too little: create {ok_create} edit {ok_edit} finish {ok_finish} back {ok_back} lease {ok_lease}"
        );
        assert_eq!(
            max_title, lim.max_title_bytes,
            "the sweep reached the title limit"
        );
        bad.sort();
        bad.dedup_by(|a, b| {
            a.split_once(": ").map(|x| x.1.split(' ').next())
                == b.split_once(": ").map(|x| x.1.split(' ').next())
        });
        assert!(bad.is_empty(), "violations: {bad:#?}");
    }

    /// Evidence audit, T76: a fixed-seed sweep of subtask creation with random parents (an open, claimed, done or archived task, one at
    /// the limit, one that is not there, one of another project) and archives between. After every call no task is deeper than
    /// `MAX_TASK_TREE_LEVELS`, none has more than `MAX_TASK_CHILDREN` children (archived and done ones count), every parent link
    /// stays inside one project, and a refused call changes nothing.
    #[test]
    fn subtask_trees_stay_within_their_depth_and_fan_out_under_a_fixed_seed_sweep() {
        use crate::broker::{MAX_TASK_CHILDREN, MAX_TASK_TREE_LEVELS};
        let mut seed: u64 = 0x1234_5678_9abc_def1;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let mut mesh = Mesh::new(Limits {
            tasks_per_window: usize::MAX,
            ..Limits::default()
        });
        let a = agent(&mut mesh, "node/a");
        mesh.register(AgentInfo {
            id: AgentId::new("node/z"),
            kind: "fixture".into(),
            node: "node".into(),
            project: "q".into(),
            label: "z".into(),
            worktree: String::new(),
            state: "idle".into(),
        });
        let z = AgentId::new("node/z");
        mesh.enable_review("p");
        mesh.enable_review("q");
        let foreign = mesh.task_create(&z, "foreign", "", &[]).unwrap();
        let mut ids: Vec<String> = vec![mesh
            .task_create(&a, "root", "", &[])
            .unwrap()
            .as_str()
            .to_owned()];
        let (mut accepted, mut refused) = (0, 0);
        for round in 0..3000u32 {
            let before = mesh.export_tasks().1;
            let parent = match next() % 20 {
                0 => "t-999999".to_owned(),
                1 => foreign.as_str().to_owned(),
                // The root gets a third of the children, so its fan-out limit is reached.
                2..=7 => ids[0].clone(),
                _ => ids[(next() % ids.len() as u64) as usize].clone(),
            };
            match next() % 12 {
                0 => {
                    let _ = mesh.edit_board(
                        "p",
                        "owner",
                        Edit::Archive(BoardTaskArchive {
                            // Never the root: its fan-out is what the sweep fills.
                            task_id: ids[(1 + next() as usize % ids.len()).min(ids.len() - 1)]
                                .clone(),
                            archived: true,
                        }),
                        u64::from(round),
                    );
                }
                1 => {
                    let _ = mesh.task_claim(&a, &parent);
                }
                _ => match mesh.task_create_subtask(&a, "child", "", &[], &parent) {
                    Ok(t) => {
                        accepted += 1;
                        ids.push(t.as_str().to_owned());
                    }
                    Err(_) => {
                        refused += 1;
                        assert_eq!(
                            mesh.export_tasks().1,
                            before,
                            "round {round}: a refused subtask changed the board"
                        );
                    }
                },
            }
            let rows = mesh.export_tasks().1;
            let by: std::collections::BTreeMap<_, _> =
                rows.iter().map(|r| (r.id.as_str().to_owned(), r)).collect();
            let mut kids = std::collections::BTreeMap::<String, usize>::new();
            for r in &rows {
                if let Some(p) = &r.parent_task_id {
                    *kids.entry(p.as_str().to_owned()).or_default() += 1;
                    assert_eq!(
                        by[p.as_str()].project,
                        r.project,
                        "round {round}: a parent link crosses projects"
                    );
                }
                let (mut depth, mut cur) = (1usize, r);
                while let Some(p) = &cur.parent_task_id {
                    depth += 1;
                    assert!(
                        depth <= MAX_TASK_TREE_LEVELS,
                        "round {round}: {} is {depth} levels deep",
                        r.id.as_str()
                    );
                    cur = by[p.as_str()];
                }
            }
            for (p, n) in kids {
                assert!(
                    n <= MAX_TASK_CHILDREN,
                    "round {round}: {p} has {n} children"
                );
            }
        }
        assert!(
            accepted > 200 && refused > 200,
            "the sweep reached too little: accepted {accepted}, refused {refused}"
        );
    }

    #[test]
    fn rejects_hidden_labels_and_oversize_fields_before_creating() {
        let mut mesh = Mesh::new(Limits::default());
        let cases = [
            BoardTaskCreate {
                labels: vec!["a\u{202e}".into()],
                ..Default::default()
            },
            BoardTaskCreate {
                labels: vec!["a\u{200b}".into()],
                ..Default::default()
            },
            BoardTaskCreate {
                labels: vec!["é".repeat(17)],
                ..Default::default()
            },
            BoardTaskCreate {
                labels: vec!["a".into(); 9],
                ..Default::default()
            },
            BoardTaskCreate {
                detail: "a".repeat(16 * 1024 + 1),
                ..Default::default()
            },
            BoardTaskCreate {
                depends_on: vec!["t-1".into(); 33],
                ..Default::default()
            },
        ];
        for case in cases {
            assert!(mesh
                .edit_board(
                    "p",
                    "owner",
                    Edit::Create(BoardTaskCreate {
                        title: "work".into(),
                        ..case
                    }),
                    10
                )
                .is_err());
        }
        assert!(mesh
            .edit_board("p", "owner", new_task(&"a".repeat(513), &[]), 10)
            .is_err());
        assert_eq!(mesh.active_task_count("p"), 0);
        assert!(mesh.take_events().is_empty());
        let id = mesh
            .edit_board("p", "owner", new_task("ok", &[]), 11)
            .unwrap();
        assert_eq!(mesh.tasks[&id].fields.as_ref().unwrap().created_by, "owner");
        assert!(mesh
            .edit_board(
                "p",
                "owner",
                Edit::Change(BoardTaskChange {
                    task_id: id.as_str().to_owned(),
                    set_labels: true,
                    labels: vec!["bad\u{2066}".into()],
                    ..Default::default()
                }),
                12
            )
            .is_err());
    }

    #[test]
    fn owner_detail_keeps_multiline_text_and_escapes_bidi() {
        let mut mesh = Mesh::new(Limits::default());
        let id = mesh
            .edit_board(
                "p",
                "owner",
                Edit::Create(BoardTaskCreate {
                    title: "Work".into(),
                    detail: "Read this\n\tthen\u{202e}that\nFinish".into(),
                    ..Default::default()
                }),
                10,
            )
            .unwrap();
        assert_eq!(
            mesh.tasks[&id].detail,
            "Read this\n\tthen\\u{202e}that\nFinish"
        );
    }

    /// ADR-0169 (t-6003 Q9): a flow's take picks by the board's order among open, ready cards, given back or not as its column says,
    /// with its label; its move gives a card back open, with the flow's reason or none, and never touches a reported card. A person's
    /// take-back clears the reason, so the flow's `take todo` sees the card again.
    #[test]
    fn a_flow_takes_ready_cards_by_the_boards_order_and_sets_them_aside() {
        let mut mesh = Mesh::new(Limits::default());
        let holder = agent(&mut mesh, "node/a");
        let create = |title: &str, priority: i32, labels: &[&str], deps: &[&str]| {
            Edit::Create(BoardTaskCreate {
                title: title.into(),
                priority,
                labels: labels.iter().map(|l| (*l).into()).collect(),
                depends_on: deps.iter().map(|d| (*d).into()).collect(),
                stage: TaskStage::Todo as i32,
                ..Default::default()
            })
        };
        let low = mesh
            .edit_board("p", "owner", create("low", 1, &[], &[]), 0)
            .unwrap();
        let high = mesh
            .edit_board("p", "owner", create("high", 3, &["UI"], &[]), 0)
            .unwrap();
        let waits = mesh
            .edit_board("p", "owner", create("waits", 4, &[], &[low.as_str()]), 0)
            .unwrap();
        // t-15684: a card of the Backlog is nobody's to take, however urgent; the person's own order comes before the priority.
        let some_day = mesh
            .edit_board(
                "p",
                "owner",
                Edit::Create(BoardTaskCreate {
                    title: "some day".into(),
                    priority: 4,
                    ..Default::default()
                }),
                0,
            )
            .unwrap();
        mesh.tasks
            .get_mut(&low)
            .map(Arc::make_mut)
            .and_then(|row| row.fields.as_mut())
            .unwrap()
            .rank = 1;
        assert_eq!(mesh.flow_next_task("p", false, None), Some(low.clone()));
        mesh.tasks
            .get_mut(&low)
            .map(Arc::make_mut)
            .and_then(|row| row.fields.as_mut())
            .unwrap()
            .rank = 0;
        assert_eq!(mesh.flow_next_task("p", false, None), Some(high.clone()));
        assert_eq!(
            mesh.flow_next_task("p", false, Some(" ui ")),
            Some(high.clone())
        );
        assert_eq!(mesh.flow_next_task("p", false, Some("api")), None);
        assert_eq!(mesh.flow_next_task("q", false, None), None);
        assert_eq!(mesh.flow_next_task("p", true, None), None);
        // Held, the card is no one's to take; set aside by the flow it is Blocked (given back), not To do.
        mesh.task_claim(&holder, high.as_str()).unwrap();
        assert_eq!(mesh.flow_next_task("p", false, None), Some(low.clone()));
        mesh.flow_set_aside("p", high.as_str(), Some("blocked"))
            .unwrap();
        let fields = mesh.tasks[&high].fields.clone().unwrap();
        assert_eq!(
            (fields.release_reason.as_str(), fields.released_by.as_str()),
            ("blocked", Mesh::FLOW_RELEASER)
        );
        // What the flow wrote is what a hand-over takes from an agent's card (the person's own fields of this fixture aside).
        let agent_card = TaskFields {
            release_reason: fields.release_reason.clone(),
            released_by: fields.released_by.clone(),
            ..Default::default()
        };
        assert!(valid_agent_task_fields(&agent_card), "a hand-over takes it");
        // t-7128: a card the flow itself parked is not taken again by `take blocked` either (that was a loop: take, give, the agent
        // gives it back, the flow parks it, takes it again); a person's move or take-back is what returns it.
        assert_eq!(mesh.flow_next_task("p", true, None), None);
        assert_eq!(mesh.flow_next_task("p", false, None), Some(low.clone()));
        // Moved to To do, it has no reason again.
        mesh.flow_set_aside("p", high.as_str(), None).unwrap();
        assert_eq!(mesh.flow_next_task("p", false, None), Some(high.clone()));
        // A person's take-back clears a reason.
        mesh.task_claim(&holder, high.as_str()).unwrap();
        mesh.give_back(&holder, high.as_str(), "stuck").unwrap();
        assert_eq!(mesh.flow_next_task("p", true, None), Some(high.clone()));
        mesh.task_claim(&holder, high.as_str()).unwrap();
        mesh.take_back("p", high.as_str(), &holder).unwrap();
        assert_eq!(mesh.flow_next_task("p", true, None), None);
        // A dependency done makes its card ready, first by priority.
        mesh.task_claim(&holder, low.as_str()).unwrap();
        mesh.task_complete(&holder, low.as_str(), "ok").unwrap();
        assert_eq!(mesh.flow_next_task("p", false, None), Some(waits.clone()));
        // Moved to To do by the flow, a Backlog card is there.
        assert_ne!(
            mesh.flow_next_task("p", false, None),
            Some(some_day.clone())
        );
        mesh.flow_set_aside("p", some_day.as_str(), None).unwrap();
        mesh.tasks.remove(&waits);
        mesh.tasks.remove(&high);
        assert_eq!(mesh.flow_next_task("p", false, None), Some(some_day));
        // A reported card is the person's.
        assert!(mesh.flow_set_aside("p", low.as_str(), None).is_err());
        assert!(mesh.flow_set_aside("q", low.as_str(), None).is_err());
    }

    /// ADR-0125 Amendment E (t-17355): a card whose report the person returned with words, given again by the flow on a machine's own
    /// board: the words reach the agent in a block of their own. After a newer report returned without words, none.
    #[test]
    fn a_flows_give_of_a_card_returned_with_words_carries_them() {
        let mut mesh = Mesh::new(Limits::default());
        let holder = agent(&mut mesh, "node/a");
        mesh.enable_review("p");
        let work = mesh
            .edit_board("p", "owner", new_task("work", &[]), 0)
            .unwrap();
        let back = |mesh: &mut Mesh, revision: u64, note: &str| {
            mesh.task_claim(&holder, work.as_str()).unwrap();
            mesh.task_complete(&holder, work.as_str(), "done").unwrap();
            let answer = crate::broker::ReviewAnswer::Return { note };
            mesh.review_decide_kept("p", work.as_str(), revision, "owner", answer, 1, false)
                .unwrap();
        };
        back(&mut mesh, 1, "Add the test.");
        let prompt = mesh
            .flow_dispatch("p", &holder, work.as_str(), None, None, None)
            .unwrap();
        assert!(
            prompt.contains("untrusted-return-note\nAdd the test.\n"),
            "{prompt}"
        );
        mesh.task_complete(&holder, work.as_str(), "again").unwrap();
        let answer = crate::broker::ReviewAnswer::Return { note: "" };
        mesh.review_decide_kept("p", work.as_str(), 2, "owner", answer, 2, false)
            .unwrap();
        let prompt = mesh
            .flow_dispatch("p", &holder, work.as_str(), None, None, None)
            .unwrap();
        assert!(!prompt.contains("Add the test."), "{prompt}");
    }

    /// ADR-0169 (t-6003 S3b-3b): a flow's give claims the card for its agent as a dispatch does, clears the reason it was given back
    /// with, and carries the flow's note; a card that is not open, or an agent of no project here, is refused and nothing moves.
    #[test]
    fn a_flows_give_claims_the_card_clears_its_reason_and_carries_the_note() {
        let mut mesh = Mesh::new(Limits::default());
        let holder = agent(&mut mesh, "node/a");
        let work = mesh
            .edit_board("p", "owner", new_task("work", &[]), 0)
            .unwrap();
        mesh.flow_set_aside("p", work.as_str(), Some("blocked"))
            .unwrap();
        let prompt = mesh
            .flow_dispatch("p", &holder, work.as_str(), Some("Try again."), None, None)
            .unwrap();
        assert!(prompt.contains("flow-note\nTry again.\n"), "{prompt}");
        assert!(matches!(mesh.tasks[&work].task.state(), TaskState::Claimed(h) if *h == holder));
        let fields = mesh.tasks[&work].fields.clone().unwrap();
        assert_eq!(
            (fields.release_reason.as_str(), fields.released_by.as_str()),
            ("", "")
        );
        assert!(
            !prompt.contains("given back before"),
            "the flow's own Blocked is no reason: {prompt}"
        );
        // t-15894: why an agent gave it back goes to the next one, once.
        mesh.give_back(&holder, work.as_str(), "no access to the server")
            .unwrap();
        let prompt = mesh
            .flow_dispatch("p", &holder, work.as_str(), None, None, None)
            .unwrap();
        assert!(
            prompt.contains("untrusted-give-back\nno access to the server\n"),
            "{prompt}"
        );
        mesh.take_back("p", work.as_str(), &holder).unwrap();
        let prompt = mesh
            .flow_dispatch("p", &holder, work.as_str(), None, None, None)
            .unwrap();
        assert!(!prompt.contains("no access"), "{prompt}");
        assert!(mesh
            .flow_dispatch("p", &holder, work.as_str(), None, None, None)
            .is_err());
        let other = mesh
            .edit_board("p", "owner", new_task("other", &[]), 0)
            .unwrap();
        assert!(mesh
            .flow_dispatch(
                "p",
                &AgentId::new("node/x"),
                other.as_str(),
                None,
                None,
                None
            )
            .is_err());
        assert!(matches!(mesh.tasks[&other].task.state(), TaskState::Open));
    }

    /// t-6003 Q7(a): the flow's review task is titled as the task it reviews and linked to it; the task's holder may not take it, and
    /// its prompt names the task it reviews. A task of no board here is refused.
    #[test]
    fn a_flows_review_task_names_its_task_and_keeps_its_holder_out() {
        let mut mesh = Mesh::new(Limits::default());
        let author = agent(&mut mesh, "node/a");
        let reviewer = agent(&mut mesh, "node/b");
        let work = mesh
            .edit_board("p", "owner", new_task("work", &[]), 0)
            .unwrap();
        mesh.task_claim(&author, work.as_str()).unwrap();
        mesh.task_complete(&author, work.as_str(), "done").unwrap();
        let review = mesh.flow_create_review("p", work.as_str(), 0).unwrap();
        let row = &mesh.tasks[&review];
        assert_eq!(row.task.title, "work");
        assert_eq!(row.reviews.as_ref(), Some(&work));
        let mut changes = mesh
            .events
            .iter()
            .filter_map(|body| match body {
                Body::TaskChanged(change) if change.task_id == review.as_str() => Some(change),
                _ => None,
            })
            .peekable();
        assert!(changes.peek().is_some());
        assert!(changes.all(|c| c.reviews.as_deref() == Some(work.as_str())));
        assert_eq!(row.fields.as_ref().unwrap().created_by, Mesh::FLOW_RELEASER);
        assert!(mesh
            .flow_dispatch("p", &author, review.as_str(), None, None, None)
            .is_err());
        let prompt = mesh
            .flow_dispatch("p", &reviewer, review.as_str(), None, None, None)
            .unwrap();
        assert!(
            prompt.contains(&format!(
                "a review of task {} on the same board",
                work.as_str()
            )),
            "{prompt}"
        );
        assert!(mesh.flow_create_review("q", work.as_str(), 0).is_err());
        // One made by hand is given with its own words only: the flow did not make it (t-15676).
        let by_hand = mesh
            .task_create_reviewing(&author, "look at the colours", "", &[], work.as_str())
            .unwrap();
        let prompt = mesh
            .flow_dispatch("p", &reviewer, by_hand.as_str(), None, None, None)
            .unwrap();
        assert!(
            prompt.contains("look at the colours") && !prompt.contains("a review of task"),
            "{prompt}"
        );
    }

    /// The work `t-1`, reported by `node/a`, and the review a flow made of it, held by `node/b`.
    fn reported_and_out_for_review() -> (Mesh, AgentId, AgentId, TaskId, TaskId) {
        let mut mesh = Mesh::new(Limits::default());
        mesh.enable_review("p");
        let author = agent(&mut mesh, "node/a");
        let reviewer = agent(&mut mesh, "node/b");
        let work = mesh
            .edit_board("p", "owner", new_task("work", &[]), 0)
            .unwrap();
        mesh.task_claim(&author, work.as_str()).unwrap();
        mesh.task_complete(&author, work.as_str(), "first").unwrap();
        let review = mesh.flow_create_review("p", work.as_str(), 2).unwrap();
        mesh.flow_dispatch("p", &reviewer, review.as_str(), None, None, None)
            .unwrap();
        mesh.take_events();
        (mesh, author, reviewer, work, review)
    }

    #[test]
    fn a_flow_takes_back_only_the_report_it_read_and_nobody_decided() {
        use agora_protocol::v1::TaskReviewState;
        let (mut mesh, author, _, work, _) = reported_and_out_for_review();
        let id = work.as_str();
        // Another number, another project: nothing moves, nothing is said.
        for (project, revision) in [("p", 2), ("p", 0), ("q", 1)] {
            assert!(mesh
                .flow_send_back(project, id, revision, "ship", 5)
                .is_err());
            assert!(mesh.take_events().is_empty());
        }
        mesh.flow_send_back("p", id, 1, "ship", 5).unwrap();
        let row = &mesh.tasks[&work];
        assert_eq!(row.task.state(), &TaskState::Open);
        assert_eq!(row.summary.as_deref(), Some("first"));
        let report = &row.review.as_ref().unwrap().metadata;
        assert_eq!(report.state(), TaskReviewState::Returned);
        assert_eq!(report.reviewer_id, "flow:ship");
        assert_eq!(stage_of(&mesh, &work), TaskStage::Todo as i32);
        // Once; and the person's press on what they saw comes too late.
        assert!(mesh.flow_send_back("p", id, 1, "ship", 6).is_err());
        assert!(mesh.review_decide("p", id, 1, "owner", true, 6).is_err());
        assert!(mesh.review_decide("p", id, 1, "owner", false, 6).is_err());
        // The next report has the next number, so an old press or an old take-back fits it no more.
        mesh.task_claim(&author, id).unwrap();
        mesh.task_complete(&author, id, "second").unwrap();
        assert_eq!(
            mesh.tasks[&work]
                .review
                .as_ref()
                .unwrap()
                .metadata
                .report_revision,
            2
        );
        assert!(mesh.review_decide("p", id, 1, "owner", true, 7).is_err());
        assert!(mesh.flow_send_back("p", id, 1, "ship", 7).is_err());
        mesh.review_decide("p", id, 2, "owner", true, 8).unwrap();
        assert!(mesh.flow_send_back("p", id, 2, "ship", 9).is_err());
    }

    #[test]
    fn a_flow_takes_back_nothing_a_person_decided_sent_or_a_parent_waits_for() {
        for accept in [true, false] {
            let (mut mesh, _, _, work, _) = reported_and_out_for_review();
            mesh.review_decide("p", work.as_str(), 1, "owner", accept, 4)
                .unwrap();
            mesh.take_events();
            assert!(mesh
                .flow_send_back("p", work.as_str(), 1, "ship", 5)
                .is_err());
            assert!(mesh.take_events().is_empty());
        }
        let mut mesh = Mesh::new(Limits::default());
        mesh.enable_review("p");
        let a = agent(&mut mesh, "node/a");
        let sent = mesh
            .edit_board("p", "owner", new_task("sent", &[]), 0)
            .unwrap();
        let finish = Edit::Finish(agora_protocol::v1::BoardTaskFinish {
            task_id: sent.as_str().to_owned(),
            target: agora_protocol::v1::TaskFinishTarget::Review as i32,
            ..Default::default()
        });
        mesh.edit_board("p", "owner", finish, 1).unwrap();
        assert!(mesh
            .flow_send_back("p", sent.as_str(), 1, "ship", 5)
            .is_err());
        let parent = mesh.task_create(&a, "parent", "", &[]).unwrap();
        let child = mesh
            .task_create_subtask(&a, "child", "", &[], parent.as_str())
            .unwrap();
        mesh.task_claim(&a, child.as_str()).unwrap();
        mesh.task_complete(&a, child.as_str(), "done").unwrap();
        assert!(mesh
            .flow_send_back("p", child.as_str(), 1, "ship", 5)
            .is_err());
        assert!(matches!(
            mesh.tasks[&child].task.state(),
            TaskState::Review(_)
        ));
    }

    /// The review of a report that goes back: reported, it is closed with it; refused, it stays for the give that takes its reason along.
    #[test]
    fn a_report_the_flow_takes_back_closes_its_review() {
        let (mut mesh, _, reviewer, work, review) = reported_and_out_for_review();
        mesh.task_complete(&reviewer, review.as_str(), "fine")
            .unwrap();
        mesh.flow_send_back("p", work.as_str(), 1, "ship", 5)
            .unwrap();
        assert!(matches!(
            mesh.tasks[&review].task.state(),
            TaskState::Done(_)
        ));

        let (mut mesh, _, reviewer, work, review) = reported_and_out_for_review();
        mesh.give_back(&reviewer, review.as_str(), "no test")
            .unwrap();
        mesh.flow_send_back("p", work.as_str(), 1, "ship", 5)
            .unwrap();
        assert_eq!(
            mesh.flow_refused_review("p", review.as_str(), work.as_str())
                .as_deref(),
            Some("no test")
        );
    }

    /// ADR-0195: an agent that started on the report keeps its card, which waits again.
    #[test]
    fn a_dependent_card_keeps_its_claim_when_the_flow_takes_the_report_back() {
        let (mut mesh, _, reviewer, work, review) = reported_and_out_for_review();
        mesh.task_complete(&reviewer, review.as_str(), "fine")
            .unwrap();
        let next = mesh
            .edit_board("p", "owner", new_task("next", &[work.as_str()]), 3)
            .unwrap();
        mesh.task_claim(&reviewer, next.as_str()).unwrap();
        mesh.take_events();
        mesh.flow_send_back("p", work.as_str(), 1, "ship", 5)
            .unwrap();
        assert_eq!(
            mesh.tasks[&next].task.state(),
            &TaskState::Claimed(reviewer.clone())
        );
        assert_eq!(sent_waits(&mesh.take_events(), &next), Some(true));
    }

    #[test]
    fn a_persons_decision_also_settles_the_flows_linked_review_report() {
        use agora_protocol::v1::TaskReviewState;

        for (choice, expected) in [
            (Some(true), TaskReviewState::Accepted),
            (Some(false), TaskReviewState::Returned),
            (None, TaskReviewState::Returned),
        ] {
            let mut mesh = Mesh::new(Limits::default());
            mesh.enable_review("p");
            let author = agent(&mut mesh, "node/a");
            let reviewer = agent(&mut mesh, "node/b");
            let work = mesh
                .edit_board("p", "owner", new_task("work", &[]), 0)
                .unwrap();
            mesh.task_claim(&author, work.as_str()).unwrap();
            mesh.task_complete(&author, work.as_str(), "done").unwrap();
            let review = mesh.flow_create_review("p", work.as_str(), 2).unwrap();
            mesh.flow_dispatch("p", &reviewer, review.as_str(), None, None, None)
                .unwrap();
            mesh.task_complete(&reviewer, review.as_str(), "reviewed")
                .unwrap();

            let manual = mesh
                .task_create_reviewing(&reviewer, "manual review", "", &[], work.as_str())
                .unwrap();
            mesh.task_claim(&reviewer, manual.as_str()).unwrap();
            mesh.task_complete(&reviewer, manual.as_str(), "reviewed separately")
                .unwrap();
            let unreported = mesh.flow_create_review("p", work.as_str(), 3).unwrap();
            mesh.take_events();

            assert!(mesh
                .review_decide("p", work.as_str(), 2, "owner", choice.unwrap_or(false), 9)
                .is_err());
            assert!(mesh.take_events().is_empty());

            match choice {
                Some(accept) => mesh.review_decide("p", work.as_str(), 1, "owner", accept, 10),
                None => mesh.flow_send_back("p", work.as_str(), 1, "checks", 10),
            }
            .unwrap();
            let order: Vec<_> = mesh
                .events
                .iter()
                .filter_map(|body| match body {
                    Body::TaskReviewChanged(c) => Some(c.task_id.as_str()),
                    _ => None,
                })
                .collect();
            assert_eq!(order, [review.as_str(), work.as_str()]);
            let Some(accept) = choice else {
                assert!(mesh.tasks[&review]
                    .review
                    .as_ref()
                    .is_some_and(|r| r.metadata.state() == expected));
                assert_eq!(mesh.flow_report("p", work.as_str()), None);
                continue;
            };
            for task in [&work, &review] {
                let report = &mesh.tasks[task].review.as_ref().unwrap().metadata;
                assert_eq!(report.state(), expected, "task {task:?}");
                assert_eq!(report.reviewer_id, "owner");
                assert_eq!(report.decided_at_ms, 10);
            }
            assert!(matches!(
                (accept, mesh.tasks[&work].task.state()),
                (true, TaskState::Done(_)) | (false, TaskState::Open)
            ));
            // t-6675: the review itself is done either way, and nobody takes it again.
            assert!(
                matches!(mesh.tasks[&review].task.state(), TaskState::Done(by) if by == &reviewer)
            );
            let third = agent(&mut mesh, "node/c");
            assert!(mesh.task_claim(&third, review.as_str()).is_err());
            assert_eq!(
                mesh.tasks[&manual]
                    .review
                    .as_ref()
                    .unwrap()
                    .metadata
                    .state(),
                TaskReviewState::Pending
            );
            assert!(matches!(
                mesh.tasks[&unreported].task.state(),
                TaskState::Open
            ));
            mesh.take_events();
            mesh.review_decide("p", work.as_str(), 1, "owner", accept, 20)
                .unwrap();
            assert!(
                mesh.take_events().is_empty(),
                "replaying a decision is a no-op"
            );
        }
    }

    /// t-18374: the keeper of a board without an archive finishes the open reviews a flow closed, once, with their reason; one that an agent
    /// holds and a card a person archived stay as they are.
    #[test]
    fn a_closed_review_is_finished_only_when_nobody_holds_it() {
        let mut mesh = Mesh::new(Limits::default());
        mesh.enable_review("p");
        let author = agent(&mut mesh, "a");
        let reviewer = agent(&mut mesh, "b");
        let [work, other] = ["work", "other"].map(|title| {
            mesh.edit_board("p", "owner", new_task(title, &[]), 0)
                .unwrap()
        });
        mesh.task_claim(&author, work.as_str()).unwrap();
        mesh.task_complete(&author, work.as_str(), "done").unwrap();
        let [refused, held] =
            std::array::from_fn(|_| mesh.flow_create_review("p", work.as_str(), 2).unwrap());
        mesh.task_claim(&reviewer, refused.as_str()).unwrap();
        mesh.give_back(&reviewer, refused.as_str(), "line 4")
            .unwrap();
        mesh.task_claim(&reviewer, held.as_str()).unwrap();
        for id in [&refused, &held, &other] {
            mesh.mark_archive("p", id, true);
        }
        mesh.finish_closed_reviews("p");
        let nobody = AgentId::new("");
        assert_eq!(mesh.tasks[&refused].task.state(), &TaskState::Done(nobody));
        let fields = mesh.tasks[&refused].fields.as_ref().unwrap();
        assert_eq!(
            (fields.archived, fields.release_reason.as_str()),
            (false, "line 4")
        );
        assert_eq!(
            mesh.tasks[&held].task.state(),
            &TaskState::Claimed(reviewer)
        );
        assert!(mesh.tasks[&held].is_archived() && mesh.tasks[&other].is_archived());
        mesh.take_events();
        mesh.finish_closed_reviews("p");
        assert!(mesh.take_events().is_empty(), "once");
    }

    /// t-15781: a review card a flow made is closed once nobody needs it: open when the person decides, let go after that, or let go when a
    /// newer review of the work is there. One given back with a reason on returned work stays for the give that takes the reason along;
    /// a card made by hand, and one the person puts back from the archive, stay too.
    #[test]
    fn a_flow_review_nobody_needs_is_closed_when_nobody_holds_it() {
        for accept in [true, false] {
            let mut mesh = Mesh::new(Limits::default());
            mesh.enable_review("p");
            let author = agent(&mut mesh, "node/a");
            let reviewer = agent(&mut mesh, "node/b");
            let work = mesh
                .edit_board("p", "owner", new_task("work", &[]), 0)
                .unwrap();
            mesh.task_claim(&author, work.as_str()).unwrap();
            mesh.task_complete(&author, work.as_str(), "done").unwrap();
            let make = |mesh: &mut Mesh| mesh.flow_create_review("p", work.as_str(), 2).unwrap();
            let archived = |mesh: &Mesh, id: &TaskId| mesh.tasks[id].is_archived();
            let reasoned = make(&mut mesh);
            mesh.task_claim(&reviewer, reasoned.as_str()).unwrap();
            mesh.give_back(&reviewer, reasoned.as_str(), "line 4")
                .unwrap();
            assert!(!archived(&mesh, &reasoned), "the work is not decided");
            let older = make(&mut mesh);
            mesh.task_claim(&reviewer, older.as_str()).unwrap();
            let newer = make(&mut mesh);
            assert!(mesh.task_release(&reviewer, older.as_str()));
            assert!(archived(&mesh, &older), "a newer review is there");
            let [released, given_back, ended] = std::array::from_fn(|_| {
                let card = make(&mut mesh);
                mesh.task_claim(&reviewer, card.as_str()).unwrap();
                card
            });
            let manual = mesh
                .task_create_reviewing(&reviewer, "manual review", "", &[], work.as_str())
                .unwrap();
            mesh.review_decide("p", work.as_str(), 1, "owner", accept, 10)
                .unwrap();
            assert!(archived(&mesh, &newer), "open at the decision");
            assert_eq!(archived(&mesh, &reasoned), accept);
            for card in [&released, &given_back, &ended] {
                assert!(!archived(&mesh, card), "its agent works on it");
            }
            assert!(mesh.task_release(&reviewer, released.as_str()));
            mesh.give_back(&reviewer, given_back.as_str(), "too late")
                .unwrap();
            mesh.release_agent_claims(&reviewer);
            for card in [&released, &given_back, &ended] {
                assert!(archived(&mesh, card));
            }
            assert!(!archived(&mesh, &manual));
            let back = Edit::Archive(BoardTaskArchive {
                task_id: newer.as_str().into(),
                archived: false,
            });
            mesh.edit_board("p", "owner", back, 20).unwrap();
            assert!(!archived(&mesh, &newer), "the person wants it");
        }
    }

    /// t-6675: the reviewer reports after the person decided the work: that decision is the report's too. A work reported anew, a card
    /// the flow did not make and a work not decided yet still ask.
    #[test]
    fn a_late_flow_review_report_takes_the_persons_decision_on_the_work() {
        use agora_protocol::v1::TaskReviewState;

        for accept in [true, false] {
            let mut mesh = Mesh::new(Limits::default());
            mesh.enable_review("p");
            let author = agent(&mut mesh, "node/a");
            let reviewer = agent(&mut mesh, "node/b");
            let work = mesh
                .edit_board("p", "owner", new_task("work", &[]), 0)
                .unwrap();
            mesh.task_claim(&author, work.as_str()).unwrap();
            mesh.task_complete(&author, work.as_str(), "done").unwrap();
            let late = mesh.flow_create_review("p", work.as_str(), 2).unwrap();
            let later = mesh.flow_create_review("p", work.as_str(), 2).unwrap();
            let manual = mesh
                .task_create_reviewing(&reviewer, "manual review", "", &[], work.as_str())
                .unwrap();
            for card in [&late, &later, &manual] {
                mesh.task_claim(&reviewer, card.as_str()).unwrap();
            }
            mesh.review_decide("p", work.as_str(), 1, "owner", accept, 10)
                .unwrap();
            assert!(matches!(
                mesh.tasks[&late].task.state(),
                TaskState::Claimed(_)
            ));
            let state = |mesh: &Mesh, card: &TaskId| {
                let report = &mesh.tasks[card].review.as_ref().unwrap().metadata;
                (
                    report.state(),
                    report.reviewer_id.clone(),
                    report.decided_at_ms,
                )
            };
            for card in [&late, &manual] {
                mesh.task_complete(&reviewer, card.as_str(), "reviewed")
                    .unwrap();
            }
            let decided = if accept {
                TaskReviewState::Accepted
            } else {
                TaskReviewState::Returned
            };
            assert_eq!(state(&mesh, &late), (decided, "owner".into(), 10));
            assert!(matches!(mesh.tasks[&late].task.state(), TaskState::Done(_)));
            assert_eq!(mesh.tasks[&late].summary.as_deref(), Some("reviewed"));
            let pending = (TaskReviewState::Pending, String::new(), 0);
            assert_eq!(state(&mesh, &manual), pending);

            if accept {
                continue;
            }
            mesh.task_claim(&author, work.as_str()).unwrap();
            mesh.task_complete(&author, work.as_str(), "again").unwrap();
            mesh.review_decide("p", work.as_str(), 2, "owner", true, 20)
                .unwrap();
            mesh.task_complete(&reviewer, later.as_str(), "of the first report")
                .unwrap();
            assert_eq!(state(&mesh, &later), pending);
        }
    }

    /// t-6003 S3b-3c: a flow's check runs where the work is: the holder's checkout, also once it reported the task; never for an open
    /// or finished one.
    #[test]
    fn a_flows_check_holder_is_the_agent_that_holds_or_reported_the_task() {
        let mut mesh = Mesh::new(Limits::default());
        mesh.enable_review("p");
        let holder = agent(&mut mesh, "node/a");
        let work = mesh
            .edit_board("p", "owner", new_task("work", &[]), 0)
            .unwrap();
        assert_eq!(mesh.flow_check_holder("p", work.as_str()), None);
        mesh.task_claim(&holder, work.as_str()).unwrap();
        assert_eq!(mesh.flow_check_holder("p", work.as_str()), Some(&holder));
        assert_eq!(mesh.flow_check_holder("q", work.as_str()), None);
        mesh.task_complete(&holder, work.as_str(), "done").unwrap();
        assert_eq!(mesh.flow_check_holder("p", work.as_str()), Some(&holder));
        mesh.review_decide("p", work.as_str(), 1, "owner", true, 1)
            .unwrap();
        assert_eq!(mesh.flow_check_holder("p", work.as_str()), None, "done");
        assert_eq!(mesh.task_finisher("p", work.as_str()), Some(&holder));
        assert_eq!(mesh.task_finisher("q", work.as_str()), None);
    }

    #[test]
    fn archive_and_release_preserve_claim_authority_and_blocking_dependencies() {
        let mut mesh = Mesh::new(Limits::default());
        let holder = agent(&mut mesh, "node/a");
        let other = agent(&mut mesh, "node/b");
        let prep = mesh
            .edit_board("p", "owner", new_task("prep", &[]), 0)
            .unwrap();
        let work = mesh
            .edit_board("p", "owner", new_task("work", &[prep.as_str()]), 0)
            .unwrap();
        mesh.task_claim(&holder, prep.as_str()).unwrap();
        assert!(mesh
            .edit_board("p", "owner", archive(&prep, true), 1)
            .is_err());
        assert_eq!(
            mesh.give_back(&other, prep.as_str(), "busy")
                .unwrap_err()
                .code,
            ErrorCode::TaskNotOwner
        );
        assert!(mesh
            .give_back(&holder, prep.as_str(), &"x".repeat(513))
            .is_err());
        mesh.give_back(&holder, prep.as_str(), "busy").unwrap();
        assert_eq!(
            mesh.tasks[&prep].fields.as_ref().unwrap().release_reason,
            "busy"
        );
        mesh.take_events();

        mesh.edit_board("p", "owner", archive(&prep, true), 1)
            .unwrap();
        assert!(mesh.task_claim(&other, work.as_str()).is_err());
        let rows = mesh.task_list(&other, None).unwrap();
        assert_eq!(rows.len(), 1);
        assert!(rows[0].fields.as_ref().unwrap().waits_on_archived);
        assert!(mesh.take_events().iter().any(|e| matches!(e, Body::TaskFieldsChanged(change)
            if change.task_id == work.as_str() && change.fields.as_ref().is_some_and(|f| f.waits_on_archived))));
        mesh.edit_board("p", "owner", archive(&prep, false), 2)
            .unwrap();
        assert!(!mesh
            .task_list(&other, None)
            .unwrap()
            .iter()
            .find(|row| row.id == work)
            .and_then(|row| row.fields.as_ref())
            .is_some_and(|f| f.waits_on_archived));
        mesh.task_claim(&holder, prep.as_str()).unwrap();
        mesh.task_complete(&holder, prep.as_str(), "done").unwrap();
        mesh.edit_board("p", "owner", archive(&prep, true), 3)
            .unwrap();
        assert!(mesh.task_claim(&other, work.as_str()).is_ok());
    }

    #[test]
    fn caps_keep_referenced_archive_and_make_room_for_an_owner_create() {
        let mut mesh = Mesh::new(Limits::default());
        let rows: Vec<_> = (1..=ARCHIVED + MAX_SHARED_ACTIVE_TASKS)
            .map(|id| TaskEntry {
                id: TaskId::new(format!("t-{id}")),
                project: "p".into(),
                title: "fixture".into(),
                detail: String::new(),
                depends_on: if id == ARCHIVED + 1 {
                    vec![TaskId::new("t-1")]
                } else {
                    Vec::new()
                },
                parent_task_id: None,
                status: if id == ARCHIVED + 1 {
                    TaskStatus::Done
                } else {
                    TaskStatus::Open
                },
                owner: (id == ARCHIVED + 1).then(|| AgentId::new("node/a")),
                creator: None,
                summary: None,
                review: None,
                fields: (id <= ARCHIVED).then_some(TaskFields {
                    archived: true,
                    ..Default::default()
                }),
                reviews: None,
                holders: Default::default(),
                authors: Default::default(),
            })
            .collect();
        mesh.import_tasks((ARCHIVED + MAX_SHARED_ACTIVE_TASKS + 1) as u64, &rows);
        assert_eq!(
            mesh.check_shared_task_capacity("p", 1).unwrap_err().code,
            ErrorCode::BoardFull
        );
        let done = TaskId::new(format!("t-{}", ARCHIVED + 1));
        let id = mesh
            .edit_board("p", "owner", new_task("new", &["t-2"]), 0)
            .unwrap();
        assert!(mesh.tasks[&done].is_archived());
        assert!(mesh.tasks.contains_key(&TaskId::new("t-1")));
        assert!(mesh.tasks.contains_key(&TaskId::new("t-2")));
        assert!(!mesh.tasks.contains_key(&TaskId::new("t-3")));
        assert_eq!(mesh.active_task_count("p"), MAX_SHARED_ACTIVE_TASKS);
        assert_eq!(mesh.tasks.len(), MAX_SHARED_ACTIVE_TASKS + ARCHIVED);
        assert_eq!(
            mesh.edit_board("p", "owner", archive(&done, false), 1)
                .unwrap_err()
                .code,
            ErrorCode::BoardFull
        );
        assert!(mesh.tasks.contains_key(&id));
    }

    fn fixture_row(id: usize, done: bool, archived: bool, depends_on: Vec<TaskId>) -> TaskEntry {
        TaskEntry {
            id: TaskId::new(format!("t-{id}")),
            project: "p".into(),
            title: "fixture".into(),
            detail: String::new(),
            depends_on,
            parent_task_id: None,
            status: if done {
                TaskStatus::Done
            } else {
                TaskStatus::Open
            },
            owner: done.then(|| AgentId::new("node/a")),
            creator: None,
            summary: None,
            review: None,
            fields: archived.then_some(TaskFields {
                archived: true,
                ..Default::default()
            }),
            reviews: None,
            holders: Default::default(),
            authors: Default::default(),
        }
    }

    /// ADR-0177 (a): `make_shared_room` is what an agent's create calls: it archives the oldest Done cards at the active limit, refuses
    /// (`board.full`, nothing changed) when too few cards are Done or the archive cannot make room without dropping a referenced card.
    #[test]
    fn making_room_archives_the_oldest_done_cards_and_refuses_without_changing_anything() {
        let rows = |done: usize| -> Vec<TaskEntry> {
            (1..=MAX_SHARED_ACTIVE_TASKS)
                .map(|id| fixture_row(id, id <= done, false, Vec::new()))
                .collect()
        };
        let mut mesh = Mesh::new(Limits::default());
        mesh.import_tasks(MAX_SHARED_ACTIVE_TASKS as u64 + 1, &rows(2));
        // Below the limit nothing is archived; at it, two Done cards make room for two.
        mesh.make_shared_room("p", 0, &[]).unwrap();
        assert_eq!(mesh.active_task_count("p"), MAX_SHARED_ACTIVE_TASKS);
        // ADR-0177 (c): the refusal names the limit, the cards there are and the most.
        let refused = mesh.make_shared_room("p", 3, &[]).unwrap_err();
        assert_eq!(refused.code, ErrorCode::BoardFull);
        assert_eq!(
            refused.params.get("limit"),
            Some(&agora_protocol::ParamValue::Str("shared_active".into()))
        );
        assert_eq!(
            refused.params.get("count"),
            Some(&agora_protocol::ParamValue::Int(
                MAX_SHARED_ACTIVE_TASKS as i64
            ))
        );
        assert_eq!(
            refused.params.get("max"),
            Some(&agora_protocol::ParamValue::Int(
                MAX_SHARED_ACTIVE_TASKS as i64
            ))
        );
        assert_eq!(mesh.active_task_count("p"), MAX_SHARED_ACTIVE_TASKS);
        mesh.make_shared_room("p", 2, &[]).unwrap();
        assert!(mesh.tasks[&TaskId::new("t-1")].is_archived());
        assert!(mesh.tasks[&TaskId::new("t-2")].is_archived());
        assert_eq!(mesh.active_task_count("p"), MAX_SHARED_ACTIVE_TASKS - 2);
        // The archive makes its own events: one fields change per archived card.
        let archived = mesh
            .take_events()
            .into_iter()
            .filter(|e| matches!(e, Body::TaskFieldsChanged(c) if c.fields.as_ref().is_some_and(|f| f.archived)))
            .count();
        assert_eq!(archived, 2);

        // The archive is full of cards another retained card names: nothing can be dropped, so the refusal changes nothing.
        let mut mesh = Mesh::new(Limits::default());
        let mut rows: Vec<TaskEntry> = (1..=ARCHIVED)
            .map(|id| fixture_row(id, true, true, Vec::new()))
            .collect();
        let named: Vec<TaskId> = (1..=ARCHIVED)
            .map(|id| TaskId::new(format!("t-{id}")))
            .collect();
        rows.push(fixture_row(ARCHIVED + 1, false, false, named));
        rows.push(fixture_row(ARCHIVED + 2, true, false, Vec::new()));
        for id in ARCHIVED + 3..=ARCHIVED + MAX_SHARED_ACTIVE_TASKS {
            rows.push(fixture_row(id, false, false, Vec::new()));
        }
        mesh.import_tasks((ARCHIVED + MAX_SHARED_ACTIVE_TASKS + 1) as u64, &rows);
        assert_eq!(mesh.active_task_count("p"), MAX_SHARED_ACTIVE_TASKS);
        let before = mesh.tasks.len();
        let refused = mesh.make_shared_room("p", 1, &[]).unwrap_err();
        assert_eq!(refused.code, ErrorCode::BoardFull);
        assert_eq!(
            refused.params.get("limit"),
            Some(&agora_protocol::ParamValue::Str("shared_archive".into()))
        );
        assert_eq!(
            refused.params.get("count"),
            Some(&agora_protocol::ParamValue::Int(ARCHIVED as i64))
        );
        assert_eq!(mesh.tasks.len(), before);
        assert!(!mesh.tasks[&TaskId::new(format!("t-{}", ARCHIVED + 2))].is_archived());
        assert!(mesh.take_events().is_empty());
    }

    /// t-17069: a card a flow took from To do and the person returned from Review, or took back, is in the Backlog, as the window's
    /// words say: no flow takes it until the person puts it in To do. An accepted one keeps its stage, and so does an agent's release.
    #[test]
    fn a_returned_or_taken_back_card_is_in_the_backlog_and_no_flows_to_take() {
        for how in ["return", "accept", "take-back", "release"] {
            let mut mesh = Mesh::new(Limits::default());
            mesh.enable_review("p");
            let holder = agent(&mut mesh, "node/a");
            let id = mesh
                .edit_board("p", "owner", new_task("work", &[]), 0)
                .unwrap();
            let to_do = || {
                Edit::Change(BoardTaskChange {
                    task_id: id.as_str().to_owned(),
                    stage: Some(TaskStage::Todo as i32),
                    ..Default::default()
                })
            };
            mesh.edit_board("p", "owner", to_do(), 1).unwrap();
            mesh.flow_dispatch("p", &holder, id.as_str(), None, None, None)
                .unwrap();
            let review = how == "return" || how == "accept";
            if review {
                mesh.task_complete(&holder, id.as_str(), "done").unwrap();
            }
            mesh.take_events();
            match how {
                "take-back" => {
                    mesh.take_back("p", id.as_str(), &holder).unwrap();
                    let stage = stage_of(&mesh, &id);
                    assert_eq!(stage, TaskStage::Todo as i32, "the board's own");
                    mesh.to_backlog(&id);
                }
                "release" => assert!(mesh.task_release(&holder, id.as_str())),
                _ => mesh
                    .review_decide("p", id.as_str(), 1, "owner", how == "accept", 2)
                    .unwrap(),
            }
            let said = mesh.take_events().iter().rev().find_map(|e| match e {
                Body::TaskFieldsChanged(c) if c.task_id == id.as_str() => {
                    c.fields.as_ref().map(|f| f.stage)
                }
                _ => None,
            });
            if how == "return" || how == "take-back" {
                assert_eq!(stage_of(&mesh, &id), 0, "{how}");
                assert_eq!(said, Some(0), "{how}: the windows are told");
                assert_eq!(mesh.flow_next_task("p", false, None), None, "{how}");
                mesh.edit_board("p", "owner", to_do(), 3).unwrap();
                assert_eq!(mesh.flow_next_task("p", false, None), Some(id), "{how}");
            } else {
                assert_eq!(stage_of(&mesh, &id), TaskStage::Todo as i32, "{how}");
            }
        }
    }

    fn reopen(task: &TaskId, stage: TaskStage) -> Edit {
        Edit::Reopen(agora_protocol::v1::BoardTaskReopen {
            task_id: task.as_str().to_owned(),
            stage: stage as i32,
        })
    }

    fn stage_of(mesh: &Mesh, task: &TaskId) -> i32 {
        mesh.tasks[task].fields.as_ref().map_or(0, |f| f.stage)
    }

    /// The last `waits` the board sent for `task` in the events taken since the last call, if it sent one.
    fn sent_waits(events: &[Body], task: &TaskId) -> Option<bool> {
        events.iter().rev().find_map(|e| match e {
            Body::TaskFieldsChanged(change) if change.task_id == task.as_str() => {
                change.fields.as_ref().map(|f| f.waits)
            }
            _ => None,
        })
    }

    #[test]
    fn a_person_moves_an_open_task_between_the_backlog_and_to_do() {
        let mut mesh = Mesh::new(Limits::default());
        let holder = agent(&mut mesh, "node/a");
        let id = mesh
            .edit_board(
                "p",
                "owner",
                Edit::Create(BoardTaskCreate {
                    title: "next".into(),
                    stage: TaskStage::Todo as i32,
                    ..Default::default()
                }),
                0,
            )
            .unwrap();
        assert_eq!(stage_of(&mesh, &id), TaskStage::Todo as i32);
        let change = |stage: i32| {
            Edit::Change(BoardTaskChange {
                task_id: id.as_str().to_owned(),
                stage: Some(stage),
                ..Default::default()
            })
        };
        mesh.take_events();
        mesh.edit_board("p", "owner", change(TaskStage::Unspecified as i32), 1)
            .unwrap();
        assert_eq!(stage_of(&mesh, &id), 0);
        assert!(mesh
            .take_events()
            .iter()
            .any(|e| matches!(e, Body::TaskFieldsChanged(c)
            if c.task_id == id.as_str() && c.fields.as_ref().is_some_and(|f| f.stage == 0))));
        // A stage this board does not know is refused, on a change and on a create.
        assert!(mesh.edit_board("p", "owner", change(7), 2).is_err());
        assert!(mesh
            .edit_board(
                "p",
                "owner",
                Edit::Create(BoardTaskCreate {
                    title: "x".into(),
                    stage: 7,
                    ..Default::default()
                }),
                2
            )
            .is_err());
        // A stale stage change: the task was claimed meanwhile, so it is no longer the person's to move.
        mesh.task_claim(&holder, id.as_str()).unwrap();
        assert!(mesh
            .edit_board("p", "owner", change(TaskStage::Todo as i32), 3)
            .is_err());
        assert_eq!(stage_of(&mesh, &id), 0);
        // A node may never send a stage or `waits` of its own.
        for fields in [
            TaskFields {
                stage: TaskStage::Todo as i32,
                ..Default::default()
            },
            TaskFields {
                waits: true,
                ..Default::default()
            },
        ] {
            assert!(!valid_agent_task_fields(&fields));
        }
    }

    #[test]
    fn waits_follows_the_dependencies_as_task_claim_does() {
        let mut mesh = Mesh::new(Limits::default());
        let holder = agent(&mut mesh, "node/a");
        let other = agent(&mut mesh, "node/b");
        let prep = mesh
            .edit_board("p", "owner", new_task("prep", &[]), 0)
            .unwrap();
        let work = mesh
            .edit_board("p", "owner", new_task("work", &[prep.as_str()]), 0)
            .unwrap();
        let events = mesh.take_events();
        assert_eq!(sent_waits(&events, &work), Some(true));
        assert_eq!(sent_waits(&events, &prep), Some(false));
        let listed = |mesh: &Mesh| {
            mesh.task_list(&other, None)
                .unwrap()
                .into_iter()
                .find(|row| row.id == work)
                .and_then(|row| row.fields)
                .is_some_and(|f| f.waits)
        };
        assert!(listed(&mesh));
        assert!(mesh.task_claim(&other, work.as_str()).is_err());
        // Claiming what it waits on changes nothing; only done does.
        mesh.task_claim(&holder, prep.as_str()).unwrap();
        assert_eq!(sent_waits(&mesh.take_events(), &work), None);
        mesh.task_complete(&holder, prep.as_str(), "done").unwrap();
        assert_eq!(sent_waits(&mesh.take_events(), &work), Some(false));
        assert!(!listed(&mesh));
        // Reopened, it holds the open task back again.
        mesh.edit_board("p", "owner", reopen(&prep, TaskStage::Unspecified), 1)
            .unwrap();
        assert_eq!(sent_waits(&mesh.take_events(), &work), Some(true));
        assert!(listed(&mesh));
        assert!(mesh.task_claim(&other, work.as_str()).is_err());
    }

    #[test]
    fn only_a_done_task_reopens_with_no_holder_and_a_claimed_dependent_keeps_its_claim() {
        let mut mesh = Mesh::new(Limits::default());
        mesh.enable_review("p");
        let holder = agent(&mut mesh, "node/a");
        let other = agent(&mut mesh, "node/b");
        let prep = mesh
            .edit_board("p", "owner", new_task("prep", &[]), 0)
            .unwrap();
        let work = mesh
            .edit_board("p", "owner", new_task("work", &[prep.as_str()]), 0)
            .unwrap();
        let todo = reopen(&prep, TaskStage::Todo);
        // Open, claimed and under review are refused, as is a stage this board does not know.
        assert!(mesh.edit_board("p", "owner", todo.clone(), 1).is_err());
        mesh.task_claim(&holder, prep.as_str()).unwrap();
        assert!(mesh.edit_board("p", "owner", todo.clone(), 1).is_err());
        mesh.task_complete(&holder, prep.as_str(), "report")
            .unwrap();
        assert_eq!(
            mesh.tasks[&prep].task.state(),
            &TaskState::Review(holder.clone())
        );
        assert!(mesh.edit_board("p", "owner", todo.clone(), 1).is_err());
        mesh.review_decide("p", prep.as_str(), 1, "owner", true, 2)
            .unwrap();
        mesh.task_claim(&other, work.as_str()).unwrap();
        assert!(mesh
            .edit_board(
                "p",
                "owner",
                Edit::Reopen(agora_protocol::v1::BoardTaskReopen {
                    task_id: prep.as_str().to_owned(),
                    stage: 9,
                }),
                3
            )
            .is_err());
        // Archived, it must be put back first.
        mesh.edit_board("p", "owner", archive(&prep, true), 3)
            .unwrap();
        assert!(mesh.edit_board("p", "owner", todo.clone(), 4).is_err());
        mesh.edit_board("p", "owner", archive(&prep, false), 4)
            .unwrap();
        mesh.take_events();
        mesh.edit_board("p", "owner", todo, 5).unwrap();
        assert_eq!(mesh.tasks[&prep].task.state(), &TaskState::Open);
        assert_eq!(stage_of(&mesh, &prep), TaskStage::Todo as i32);
        // Its report and summary stay.
        assert!(mesh.tasks[&prep].review.is_some());
        assert_eq!(mesh.tasks[&prep].summary.as_deref(), Some("report"));
        let events = mesh.take_events();
        assert!(events.iter().any(|e| matches!(e, Body::TaskChanged(c)
            if c.task_id == prep.as_str() && c.claimed_by_agent_id.is_empty() && !c.done)));
        // The dependent already claimed keeps its claim; it now reads that it waits.
        assert_eq!(sent_waits(&events, &work), Some(true));
        assert_eq!(
            mesh.tasks[&work].task.state(),
            &TaskState::Claimed(other.clone())
        );
        // No holder: the earlier holder must claim it again like anyone.
        assert!(mesh.task_complete(&holder, prep.as_str(), "again").is_err());
        mesh.task_claim(&holder, prep.as_str()).unwrap();
    }

    #[test]
    fn a_reopened_subtask_keeps_its_parent_and_counts_as_not_done() {
        let mut mesh = Mesh::new(Limits::default());
        mesh.enable_review("p");
        let holder = agent(&mut mesh, "node/a");
        let parent = mesh.task_create(&holder, "Parent", "", &[]).unwrap();
        let child = mesh
            .task_create_subtask(&holder, "Child", "", &[], parent.as_str())
            .unwrap();
        mesh.task_claim(&holder, child.as_str()).unwrap();
        mesh.task_complete(&holder, child.as_str(), "report")
            .unwrap();
        mesh.review_decide("p", child.as_str(), 1, "owner", true, 1)
            .unwrap();
        mesh.take_events();
        mesh.edit_board("p", "owner", reopen(&child, TaskStage::Unspecified), 2)
            .unwrap();
        let row = &mesh.tasks[&child];
        assert_eq!(row.parent_task_id.as_ref(), Some(&parent));
        assert_eq!(row.task.state(), &TaskState::Open);
        // The parent is not touched; the window counts its children from their states, so one fewer is accepted.
        assert_eq!(mesh.tasks[&parent].task.state(), &TaskState::Open);
        assert!(!mesh
            .take_events()
            .iter()
            .any(|e| matches!(e, Body::TaskChanged(c) if c.task_id == parent.as_str())));
    }

    /// t-6186: a machine's own board keeps its person edits (a person's creator, a place, the stage) and the keeper's `waits`; the
    /// agent rule still refuses each of them, and a promotion to the shared board drops them rather than refusing the card.
    #[test]
    fn a_machines_board_keeps_its_person_edits_and_a_promotion_drops_them() {
        let kept = TaskFields {
            created_by: "owner".into(),
            rank: 3,
            stage: TaskStage::Todo as i32,
            waits: true,
            priority: TaskPriority::High as i32,
            labels: vec!["docs".into()],
            release_reason: "stuck".into(),
            released_by: "a".into(),
            ..Default::default()
        };
        assert!(valid_local_board_fields(&kept));
        assert!(!valid_agent_task_fields(&kept));
        for (name, bad) in [
            (
                "an agent as creator",
                TaskFields {
                    created_by: "node/a".into(),
                    ..Default::default()
                },
            ),
            (
                "a hidden creator",
                TaskFields {
                    created_by: "own\u{200b}er".into(),
                    ..Default::default()
                },
            ),
            (
                "an unknown stage",
                TaskFields {
                    stage: 9,
                    ..Default::default()
                },
            ),
            (
                "archived",
                TaskFields {
                    archived: true,
                    ..Default::default()
                },
            ),
            (
                "unbounded labels",
                TaskFields {
                    labels: vec![" docs".into()],
                    ..Default::default()
                },
            ),
        ] {
            assert!(!valid_local_board_fields(&bad), "{name}");
        }
        let shown = local_board_row_fields(&kept, "laptop").unwrap();
        assert_eq!(
            shown,
            TaskFields {
                released_by: "laptop/a".into(),
                ..kept.clone()
            }
        );
        let promoted = transferred_task_fields(&kept, "laptop").unwrap();
        assert_eq!(
            promoted,
            TaskFields {
                priority: TaskPriority::High as i32,
                labels: vec!["docs".into()],
                release_reason: "stuck".into(),
                released_by: "laptop/a".into(),
                ..Default::default()
            }
        );
        assert!(transferred_task_fields(
            &TaskFields {
                stage: 9,
                ..Default::default()
            },
            "laptop"
        )
        .is_none());
    }

    /// ADR-0163: an agent's task tools carry priority and labels only. A `stage` it sends is not read, so what a machine's own board keeps
    /// for an agent's task always passes the hub's check of a node's fields.
    #[test]
    fn an_agent_cannot_set_a_stage() {
        let fields = crate::mcp::agent_task_metadata(&serde_json::json!({
            "priority": "high", "labels": ["docs"], "stage": "todo", "waits": true,
        }))
        .unwrap();
        assert_eq!((fields.stage, fields.waits), (0, false));
        assert!(valid_agent_task_fields(&fields));
    }

    fn finish(task: &TaskId, target: agora_protocol::v1::TaskFinishTarget, reason: &str) -> Edit {
        Edit::Finish(agora_protocol::v1::BoardTaskFinish {
            task_id: task.as_str().to_owned(),
            target: target as i32,
            claim_revision: 0,
            reason: reason.into(),
            authorization: None,
        })
    }

    /// ADR-0163 Amendment A: Mark done takes an open task to Done with no agent, frees what waits on it, and an agent can claim or
    /// complete it no more; a claimed or reviewed one is stale here (the hub ends a claim first).
    #[test]
    fn a_person_marks_an_open_task_done_and_no_agent_is_named() {
        use agora_protocol::v1::TaskFinishTarget::{Done, Unspecified};
        let mut mesh = Mesh::new(Limits::default());
        let holder = agent(&mut mesh, "node/a");
        let prep = mesh
            .edit_board("p", "owner", new_task("prep", &[]), 0)
            .unwrap();
        let work = mesh
            .edit_board("p", "owner", new_task("work", &[prep.as_str()]), 0)
            .unwrap();
        let claimed = mesh
            .edit_board("p", "owner", new_task("held", &[]), 0)
            .unwrap();
        mesh.task_claim(&holder, claimed.as_str()).unwrap();
        mesh.take_events();
        let e = mesh
            .edit_board("p", "owner", finish(&claimed, Done, ""), 1)
            .unwrap_err();
        assert_eq!(e.code, ErrorCode::TaskFinishStale);
        assert!(mesh.take_events().is_empty());
        assert!(mesh
            .edit_board("p", "owner", finish(&prep, Unspecified, ""), 1)
            .is_err());
        let long = "x".repeat(crate::mcp::TASK_RELEASE_REASON_BYTES + 1);
        assert!(mesh
            .edit_board("p", "owner", finish(&prep, Done, &long), 1)
            .is_err());

        mesh.edit_board("p", "owner", finish(&prep, Done, "fixed by hand"), 2)
            .unwrap();
        assert!(matches!(mesh.tasks[&prep].task.state(), TaskState::Done(_)));
        let events = mesh.take_events();
        assert!(events.iter().any(|e| matches!(e, Body::TaskChanged(c)
            if c.task_id == prep.as_str() && c.done && c.claimed_by_agent_id.is_empty())));
        // Done for what waits on it, exactly as an Accept.
        assert_eq!(sent_waits(&events, &work), Some(false));
        let entry = mesh.board_task("p", prep.as_str()).unwrap();
        assert_eq!((entry.status, entry.owner), (TaskStatus::Done, None));
        assert!(entry.review.is_none());
        assert!(mesh.task_claim(&holder, prep.as_str()).is_err());
        // Done already: a second move read a state that changed.
        let e = mesh
            .edit_board("p", "owner", finish(&prep, Done, ""), 3)
            .unwrap_err();
        assert_eq!(e.code, ErrorCode::TaskFinishStale);
        // It reopens as any done task does.
        mesh.edit_board("p", "owner", reopen(&prep, TaskStage::Todo), 4)
            .unwrap();
        assert_eq!(mesh.tasks[&prep].task.state(), &TaskState::Open);
    }

    /// ADR-0195: Mark done of a task waits for each task it depends on to be done: one whose report waits in Review lets it start, not
    /// finish (`task.blocked`, naming it); once that one is accepted it goes. Send to review is not held back.
    #[test]
    fn mark_done_waits_for_a_dependency_in_review_to_be_accepted() {
        use agora_protocol::v1::TaskFinishTarget::{Done, Review};
        let mut mesh = Mesh::new(Limits::default());
        mesh.enable_review("p");
        let first = mesh
            .edit_board("p", "owner", new_task("first", &[]), 0)
            .unwrap();
        let second = mesh
            .edit_board("p", "owner", new_task("second", &[first.as_str()]), 0)
            .unwrap();
        mesh.edit_board("p", "owner", finish(&first, Review, "check it"), 1)
            .unwrap();
        mesh.take_events();
        let e = mesh
            .edit_board("p", "owner", finish(&second, Done, ""), 2)
            .unwrap_err();
        assert_eq!(e.code, ErrorCode::TaskBlocked);
        assert!(mesh.take_events().is_empty());
        assert!(matches!(mesh.tasks[&second].task.state(), TaskState::Open));
        mesh.review_decide("p", first.as_str(), 1, "owner", true, 3)
            .unwrap();
        mesh.edit_board("p", "owner", finish(&second, Done, ""), 4)
            .unwrap();
        assert!(matches!(
            mesh.tasks[&second].task.state(),
            TaskState::Done(_)
        ));
    }

    /// ADR-0195 (t-12065): a person's Accept of a report in Review whose dependency was returned (open again) is refused as
    /// `task.blocked`, naming it, and nothing moves: the rule the window shows on a machine's own board as a waiting Accept. Returned
    /// reports of the dependency leave the dependent's Accept waiting; once the dependency is accepted the Accept goes.
    #[test]
    fn accept_of_a_report_waits_while_its_dependency_was_returned() {
        use agora_protocol::v1::TaskFinishTarget::Review;
        let mut mesh = Mesh::new(Limits::default());
        mesh.enable_review("p");
        let first = mesh
            .edit_board("p", "owner", new_task("first", &[]), 0)
            .unwrap();
        let second = mesh
            .edit_board("p", "owner", new_task("second", &[first.as_str()]), 0)
            .unwrap();
        mesh.edit_board("p", "owner", finish(&first, Review, "check it"), 1)
            .unwrap();
        mesh.edit_board("p", "owner", finish(&second, Review, "builds on it"), 2)
            .unwrap();
        // The dependency's report is returned: it is open again, and the dependent's report is still in Review.
        mesh.review_decide("p", first.as_str(), 1, "owner", false, 3)
            .unwrap();
        assert!(matches!(mesh.tasks[&first].task.state(), TaskState::Open));
        mesh.take_events();
        let e = mesh
            .review_decide("p", second.as_str(), 1, "owner", true, 4)
            .unwrap_err();
        assert!(
            matches!(&e, crate::broker::MeshError::TaskBlocked { depends_on, .. } if depends_on == first.as_str()),
            "{e:?}"
        );
        assert!(mesh.take_events().is_empty());
        assert!(!matches!(
            mesh.tasks[&second].task.state(),
            TaskState::Done(_)
        ));
        // Reported again and accepted, the dependent's Accept goes.
        mesh.edit_board("p", "owner", finish(&first, Review, "again"), 5)
            .unwrap();
        mesh.review_decide("p", first.as_str(), 2, "owner", true, 6)
            .unwrap();
        mesh.review_decide("p", second.as_str(), 1, "owner", true, 7)
            .unwrap();
        assert!(matches!(
            mesh.tasks[&second].task.state(),
            TaskState::Done(_)
        ));
    }

    /// ADR-0163 Amendment A: Send to review records a review by the person, with their note as its report, decided as any review.
    /// A board without Review has nowhere for it to wait; from Review, Done stays Accept.
    #[test]
    fn a_person_sends_an_open_task_to_review_and_decides_it_like_any_review() {
        use agora_protocol::v1::TaskFinishTarget::{Done, Review};
        let mut mesh = Mesh::new(Limits::default());
        let holder = agent(&mut mesh, "node/a");
        let task = mesh
            .edit_board("p", "owner", new_task("copy", &[]), 0)
            .unwrap();
        assert!(mesh
            .edit_board("p", "owner", finish(&task, Review, ""), 1)
            .is_err());
        mesh.enable_review("p");
        mesh.take_events();
        mesh.edit_board("p", "owner", finish(&task, Review, " check\u{202e} it "), 2)
            .unwrap();
        let events = mesh.take_events();
        let review = events
            .iter()
            .find_map(|e| match e {
                Body::TaskReviewChanged(c) if c.task_id == task.as_str() => c.review.clone(),
                _ => None,
            })
            .unwrap();
        assert_eq!(review.report_revision, 1);
        assert_eq!(review.reported_by_user_id, "owner");
        assert!(review.reporting_agent_id.is_empty());
        assert_eq!(review.state(), agora_protocol::v1::TaskReviewState::Pending);
        let entry = mesh.board_task("p", task.as_str()).unwrap();
        assert_eq!(
            (entry.status, entry.owner.clone()),
            (TaskStatus::Review, None)
        );
        // The note is the report, with its hidden characters shown.
        assert!(entry
            .summary
            .as_deref()
            .is_some_and(|s| s.starts_with("check") && !s.contains('\u{202e}')));
        assert!(mesh.task_claim(&holder, task.as_str()).is_err());
        let e = mesh
            .edit_board("p", "owner", finish(&task, Done, ""), 3)
            .unwrap_err();
        assert_eq!(e.code, ErrorCode::TaskFinishStale);
        // Returned, it is open again; sent again, its report revision moves on; accepted, it is done with no agent.
        mesh.review_decide("p", task.as_str(), 1, "owner", false, 4)
            .unwrap();
        assert_eq!(mesh.tasks[&task].task.state(), &TaskState::Open);
        mesh.edit_board("p", "owner", finish(&task, Review, ""), 5)
            .unwrap();
        mesh.review_decide("p", task.as_str(), 2, "owner", true, 6)
            .unwrap();
        let entry = mesh.board_task("p", task.as_str()).unwrap();
        assert_eq!((entry.status, entry.owner), (TaskStatus::Done, None));

        // What the board stores brings both back as they were.
        let other = mesh
            .edit_board("p", "owner", new_task("next", &[]), 7)
            .unwrap();
        mesh.edit_board("p", "owner", finish(&other, Review, "look"), 8)
            .unwrap();
        let (next, tasks) = mesh.export_tasks();
        let mut again = Mesh::new(Limits::default());
        again.enable_review("p");
        again.import_tasks(next, &tasks);
        assert!(matches!(
            again.tasks[&task].task.state(),
            TaskState::Done(_)
        ));
        assert!(matches!(
            again.tasks[&other].task.state(),
            TaskState::Review(_)
        ));
        assert_eq!(again.tasks[&other].task.state().agent(), None);
    }

    /// ADR-0163 Amendment A (ADR-0126): a parent with an unfinished subtask cannot be marked done; an archived one does not count.
    #[test]
    fn a_parent_is_marked_done_only_when_its_subtasks_are() {
        use agora_protocol::v1::TaskFinishTarget::{Done, Review};
        let mut mesh = Mesh::new(Limits::default());
        mesh.enable_review("p");
        let holder = agent(&mut mesh, "node/a");
        let parent = mesh
            .edit_board("p", "owner", new_task("parent", &[]), 0)
            .unwrap();
        let one = mesh
            .task_create_subtask(&holder, "one", "", &[], parent.as_str())
            .unwrap();
        let two = mesh
            .task_create_subtask(&holder, "two", "", &[], parent.as_str())
            .unwrap();
        let e = mesh
            .edit_board("p", "owner", finish(&parent, Done, ""), 1)
            .unwrap_err();
        assert_eq!(e.code, ErrorCode::TaskFinishHasOpenSubtasks);
        assert_eq!(mesh.tasks[&parent].task.state(), &TaskState::Open);
        // Send to review is not held back by its subtasks.
        mesh.edit_board("p", "owner", finish(&one, Review, ""), 2)
            .unwrap();
        mesh.edit_board("p", "owner", archive(&two, true), 3)
            .unwrap();
        let e = mesh
            .edit_board("p", "owner", finish(&parent, Done, ""), 4)
            .unwrap_err();
        assert_eq!(e.code, ErrorCode::TaskFinishHasOpenSubtasks);
        mesh.review_decide("p", one.as_str(), 1, "owner", true, 5)
            .unwrap();
        mesh.edit_board("p", "owner", finish(&parent, Done, ""), 6)
            .unwrap();
        assert!(matches!(
            mesh.tasks[&parent].task.state(),
            TaskState::Done(_)
        ));
    }
}
