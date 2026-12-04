//! Durable node-local task boards (ADR-0125 Amendment A).

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use agora_core::{AgentId, TaskId};
use agora_mesh::broker::{Limits, Mesh, ReviewReport, TaskEntry, TaskStatus};
use agora_protocol::v1::{
    event::Body, local_task_board_changed::Task, LocalTaskBoardChanged, LocalTaskBoardRow,
    LocalTaskBoardState, TaskAnchor, TaskFields, TaskReview, TaskReviewState,
};
use prost::Message;
use serde::{Deserialize, Serialize};

mod promotion;
use promotion::Transfer;

const FILE: &str = "local-task-boards.json";
const VERSION: u32 = 1;
const MAX_BYTES: u64 = 16 * 1024 * 1024;
const MAX_TASKS: usize = 4096;

/// Kept under the broker lock for a transaction. The writer freezes after an
/// uncertain disk write so a later command cannot overwrite that outcome.
pub(super) struct LocalBoards {
    path: PathBuf,
    node: String,
    projects: BTreeSet<String>,
    revision: u64,
    failed: bool,
    committed: Option<ring::digest::Digest>,
    committed_rows: BTreeMap<String, Row>,
    row_sizes: BTreeMap<String, usize>,
    row_bytes: usize,
    dirty_rows: BTreeSet<String>,
    transfers: Vec<Transfer>,
    transfer_bytes: usize,
    transfer_reserve: usize,
    transfer_states: BTreeMap<String, (LocalTaskBoardState, u64)>,
    dirty_projects: BTreeSet<String>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    version: u32,
    node: String,
    revision: u64,
    next: u64,
    projects: BTreeSet<String>,
    tasks: Vec<Row>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    transfers: Vec<Transfer>,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum State {
    Open,
    Claimed,
    Review,
    Done,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Row {
    id: String,
    project: String,
    title: String,
    detail: String,
    parents: Option<String>,
    dependencies: Vec<String>,
    state: State,
    owner: Option<String>,
    creator: Option<String>,
    summary: Option<String>,
    review: Option<Report>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    anchor: Option<Vec<u8>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    assignment_revision: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fields: Option<Vec<u8>>,
}

pub(super) enum AnchorEdit {
    Assign {
        task: String,
        owner: AgentId,
        anchor: Option<TaskAnchor>,
    },
    Restore {
        task: String,
        previous: Option<Vec<u8>>,
    },
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Report {
    metadata: Vec<u8>,
    refs: Vec<String>,
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid local board")
}

fn valid_anchor(writer: &str, bytes: &[u8]) -> bool {
    if bytes.len() > 1024 {
        return false;
    }
    let Ok(anchor) = TaskAnchor::decode(bytes) else {
        return false;
    };
    let owns_agent = anchor
        .agent_id
        .split_once('/')
        .is_some_and(|(node, agent)| {
            node == writer
                && !agent.is_empty()
                && agent.len() <= 256
                && !agent.contains('/')
                && !agent.chars().any(char::is_control)
        });
    owns_agent
        && anchor.context.is_some_and(|ctx| {
            let hex = |s: &str| {
                s.bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            };
            ctx.run_id.len() == 16
                && matches!(ctx.conversation_id.len(), 0 | 16)
                && (ctx.workspace_id.is_empty()
                    || (ctx.workspace_id.len() == 64 && hex(&ctx.workspace_id)))
                && ctx.branch.len() <= 256
                && !ctx.branch.chars().any(char::is_control)
                && (ctx.head.is_empty() || (matches!(ctx.head.len(), 40 | 64) && hex(&ctx.head)))
        })
}

fn task_number(id: &str) -> Option<u64> {
    let n: u64 = id.strip_prefix("t-")?.parse().ok()?;
    (n > 0 && id == format!("t-{n}")).then_some(n)
}

impl Row {
    fn task_fields(&self) -> io::Result<Option<TaskFields>> {
        let Some(bytes) = &self.fields else {
            return Ok(None);
        };
        if bytes.len() > 2048 {
            return Err(invalid());
        }
        let fields = TaskFields::decode(bytes.as_slice()).map_err(|_| invalid())?;
        if !agora_mesh::broker::valid_agent_task_fields(&fields) {
            return Err(invalid());
        }
        Ok(Some(fields))
    }

    fn public(&self, writer: &str) -> LocalTaskBoardRow {
        let qualify = |agent: &str| format!("{writer}/{agent}");
        let title: String = self
            .title
            .chars()
            .map(|ch| if ch.is_control() { ' ' } else { ch })
            .collect();
        let title =
            title[..title.floor_char_boundary(Limits::default().max_title_bytes)].to_owned();
        let review = self.review.as_ref().and_then(|report| {
            let mut metadata = TaskReview::decode(report.metadata.as_slice()).ok()?;
            metadata.reporting_agent_id = qualify(&metadata.reporting_agent_id);
            Some(metadata)
        });
        LocalTaskBoardRow {
            fields: self
                .task_fields()
                .ok()
                .flatten()
                .and_then(|fields| agora_mesh::broker::transferred_task_fields(&fields, writer)),
            task_id: self.id.clone(),
            title,
            claimed_by_agent_id: self.owner.as_deref().map_or_else(String::new, qualify),
            done: matches!(self.state, State::Done),
            review,
            parent_task_id: self.parents.clone(),
            anchor: self
                .anchor
                .as_ref()
                .and_then(|bytes| TaskAnchor::decode(bytes.as_slice()).ok()),
        }
    }

    fn from_entry(task: TaskEntry) -> Self {
        Self {
            id: task.id.as_str().into(),
            project: task.project,
            title: task.title,
            detail: task.detail,
            parents: task.parent_task_id.map(|id| id.as_str().into()),
            dependencies: task
                .depends_on
                .into_iter()
                .map(|id| id.as_str().into())
                .collect(),
            state: match task.status {
                TaskStatus::Open => State::Open,
                TaskStatus::Claimed => State::Claimed,
                TaskStatus::Review => State::Review,
                TaskStatus::Done => State::Done,
            },
            owner: task.owner.map(|id| id.as_str().into()),
            creator: task.creator.map(|id| id.as_str().into()),
            summary: task.summary,
            review: task.review.map(|r| Report {
                metadata: r.metadata.encode_to_vec(),
                refs: r.refs,
            }),
            fields: task.fields.map(|fields| fields.encode_to_vec()),
            anchor: None,
            assignment_revision: None,
        }
    }

    fn into_entry(self) -> io::Result<TaskEntry> {
        let status = match self.state {
            State::Open => TaskStatus::Open,
            State::Claimed => TaskStatus::Claimed,
            State::Review => TaskStatus::Review,
            State::Done => TaskStatus::Done,
        };
        let fields = self.task_fields()?;
        let report = self
            .review
            .map(|report| {
                let metadata =
                    TaskReview::decode(report.metadata.as_slice()).map_err(|_| invalid())?;
                if metadata.report_revision == 0 || metadata.reporting_agent_id.is_empty() {
                    return Err(invalid());
                }
                let valid = match metadata.state() {
                    TaskReviewState::Pending => {
                        status == TaskStatus::Review
                            && self.owner.as_deref() == Some(&metadata.reporting_agent_id)
                    }
                    TaskReviewState::Accepted => {
                        status == TaskStatus::Done
                            && self.owner.as_deref() == Some(&metadata.reporting_agent_id)
                            && !metadata.reviewer_id.is_empty()
                    }
                    TaskReviewState::Returned => {
                        matches!(status, TaskStatus::Open | TaskStatus::Claimed)
                            && !metadata.reviewer_id.is_empty()
                    }
                    TaskReviewState::Unspecified => false,
                };
                if !valid || self.summary.is_none() {
                    return Err(invalid());
                }
                Ok(ReviewReport {
                    metadata,
                    refs: report.refs,
                    parent: None,
                })
            })
            .transpose()?;
        if self.owner.is_some() == (status == TaskStatus::Open)
            || (status == TaskStatus::Review && report.is_none())
        {
            return Err(invalid());
        }
        Ok(TaskEntry {
            id: TaskId::new(self.id),
            project: self.project,
            title: self.title,
            detail: self.detail,
            depends_on: self.dependencies.into_iter().map(TaskId::new).collect(),
            parent_task_id: self.parents.map(TaskId::new),
            status,
            owner: self.owner.map(AgentId::new),
            creator: self.creator.map(AgentId::new),
            summary: self.summary,
            review: report,
            fields,
        })
    }
}

impl LocalBoards {
    pub(super) fn open(
        dir: &Path,
        node: &str,
        configured: &BTreeSet<String>,
        mesh: &mut Mesh,
    ) -> io::Result<Option<Self>> {
        let path = dir.join(FILE);
        let mut boards = Self {
            path,
            node: node.into(),
            projects: configured.clone(),
            revision: 0,
            failed: false,
            committed: None,
            committed_rows: BTreeMap::new(),
            row_sizes: BTreeMap::new(),
            row_bytes: 0,
            dirty_rows: BTreeSet::new(),
            transfers: Vec::new(),
            transfer_bytes: 0,
            transfer_reserve: 0,
            transfer_states: BTreeMap::new(),
            dirty_projects: BTreeSet::new(),
        };
        match agora_platform::read_small_regular_file_no_follow(&boards.path, MAX_BYTES) {
            Ok(bytes) => {
                let stored: Stored = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
                if stored.version != VERSION || stored.node != node || stored.revision == 0 {
                    return Err(invalid());
                }
                let tasks = Self::validated_tasks(
                    stored.next,
                    &stored.projects,
                    stored.tasks.clone(),
                    node,
                    stored.revision,
                    mesh.limits(),
                )?;
                boards.committed_rows = stored
                    .tasks
                    .into_iter()
                    .map(|row| (row.id.clone(), row))
                    .collect();
                boards.committed = Some(ring::digest::digest(&ring::digest::SHA256, &bytes));
                boards.revision = stored.revision;
                boards.projects.extend(stored.projects);
                boards.restore_transfers(stored.transfers, mesh)?;
                mesh.import_tasks(stored.next, &tasks);
            }
            Err(e)
                if e.kind() == io::ErrorKind::NotFound
                    && (configured.is_empty()
                        || boards.path.with_extension("json.corrupt").exists()) =>
            {
                return Ok(None);
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        for project in &boards.projects {
            if boards.board_state(project) != LocalTaskBoardState::Promoted {
                mesh.enable_review(project);
            }
        }
        boards.commit(mesh)?;
        Ok(Some(boards))
    }

    fn validated_tasks(
        next: u64,
        projects: &BTreeSet<String>,
        rows: Vec<Row>,
        writer: &str,
        revision: u64,
        limits: Limits,
    ) -> io::Result<Vec<TaskEntry>> {
        if next == 0 || next >= super::MAX_FIRST_ID || rows.len() > MAX_TASKS {
            return Err(invalid());
        }
        let mut ids = BTreeMap::new();
        for row in &rows {
            if !projects.contains(&row.project)
                || row.title.len() > limits.max_title_bytes
                || row.detail.len() > limits.max_body_bytes
                || row
                    .summary
                    .as_ref()
                    .is_some_and(|summary| summary.len() > limits.max_body_bytes)
                || row.review.as_ref().is_some_and(|review| {
                    limits
                        .check_content(row.summary.as_deref().unwrap_or_default(), &review.refs)
                        .is_err()
                })
                || row.dependencies.len() > limits.max_depends_on
                || row
                    .assignment_revision
                    .is_some_and(|assigned| assigned == 0 || assigned > revision)
                || row
                    .anchor
                    .as_ref()
                    .is_some_and(|anchor| !valid_anchor(writer, anchor))
                || task_number(&row.id).is_none_or(|id| id >= next)
                || ids.insert(row.id.as_str(), row.project.as_str()).is_some()
            {
                return Err(invalid());
            }
        }
        for row in &rows {
            let own = task_number(&row.id).ok_or_else(invalid)?;
            for linked in row.parents.iter().chain(&row.dependencies) {
                if ids.get(linked.as_str()) != Some(&row.project.as_str())
                    || task_number(linked).is_none_or(|id| id >= own)
                {
                    return Err(invalid());
                }
            }
        }
        rows.into_iter().map(Row::into_entry).collect()
    }

    pub(super) fn mutate<T>(
        &mut self,
        mesh: &Mutex<Mesh>,
        project: &str,
        change: impl FnOnce(&mut Mesh) -> Result<T, agora_protocol::Error>,
    ) -> Result<T, agora_protocol::Error> {
        self.mutate_with_anchor(mesh, project, None, change)
    }

    pub(super) fn mutate_with_anchor<T>(
        &mut self,
        mesh: &Mutex<Mesh>,
        project: &str,
        anchor: Option<&AnchorEdit>,
        change: impl FnOnce(&mut Mesh) -> Result<T, agora_protocol::Error>,
    ) -> Result<T, agora_protocol::Error> {
        self.mutate_and_commit(mesh, project, anchor, change, |board, candidate| {
            board.commit_project(project, candidate, anchor)
        })
    }

    fn mutate_and_commit<T>(
        &mut self,
        mesh: &Mutex<Mesh>,
        project: &str,
        anchor: Option<&AnchorEdit>,
        change: impl FnOnce(&mut Mesh) -> Result<T, agora_protocol::Error>,
        commit: impl FnOnce(&mut Self, &Mesh) -> io::Result<()>,
    ) -> Result<T, agora_protocol::Error> {
        if !self.project_writable(project) {
            return Err(super::board_unavailable(project));
        }
        let (candidate, answer) = {
            let mut active = mesh.lock().unwrap_or_else(|e| e.into_inner());
            let mut candidate = active.stage_project_tasks(project);
            let before = candidate.task_revision();
            let answer = change(&mut candidate)?;
            if candidate.task_revision() == before {
                return Ok(answer);
            }
            self.check_capacity(project, &candidate, anchor)?;
            active.reserve_staged_task_ids(&candidate);
            (candidate, answer)
        };
        commit(self, &candidate).map_err(|_| super::board_unavailable(project))?;
        mesh.lock()
            .unwrap_or_else(|e| e.into_inner())
            .publish_project_tasks(project, candidate);
        Ok(answer)
    }

    pub(super) fn mutate_handoff<T>(
        &mut self,
        mesh: &Mutex<Mesh>,
        project: &str,
        sender: &AgentId,
        anchor: Option<&AnchorEdit>,
        change: impl FnOnce(&mut Mesh) -> Result<T, agora_protocol::Error>,
    ) -> Result<T, agora_protocol::Error> {
        if !self.project_writable(project) {
            return Err(super::board_unavailable(project));
        }
        let (candidate, answer) = {
            let mut active = mesh.lock().unwrap_or_else(|e| e.into_inner());
            let mut candidate = active.stage_project_handoff(project, sender);
            let before = candidate.task_revision();
            let answer = change(&mut candidate)?;
            if candidate.task_revision() == before {
                return Ok(answer);
            }
            self.check_capacity(project, &candidate, anchor)?;
            active
                .reserve_staged_handoff(&candidate, sender)
                .map_err(|error| error.to_error(&active.limits()))?;
            (candidate, answer)
        };
        let persisted = self.commit_project(project, &candidate, anchor);
        let mut active = mesh.lock().unwrap_or_else(|e| e.into_inner());
        if persisted.is_err() {
            active.release_staged_handoff();
            return Err(super::board_unavailable(project));
        }
        active.publish_project_handoff(project, candidate);
        Ok(answer)
    }

    /// Compute the encoded size from the existing rows and the few rows
    /// edited by this command, before claiming any ID or rate-window slot.
    fn check_capacity(
        &self,
        project: &str,
        candidate: &Mesh,
        anchor: Option<&AnchorEdit>,
    ) -> Result<(), agora_protocol::Error> {
        let (next, changed) = candidate.staged_task_rows();
        let full = || {
            agora_protocol::Error::new(agora_protocol::ErrorCode::BoardFull)
                .with("project_id", project)
        };
        let unavailable = |_| super::board_unavailable(project);
        let mut count = self.row_sizes.len();
        let mut bytes = self.row_bytes;
        for task in changed {
            if let Some(size) = self.row_sizes.get(task.id.as_str()) {
                bytes = bytes.saturating_sub(*size);
            } else {
                count += 1;
            }
            bytes += serde_json::to_vec(&self.row_with_anchor(task, anchor))
                .map_err(unavailable)?
                .len();
        }
        let header = Stored {
            version: VERSION,
            node: self.node.clone(),
            revision: self.revision.saturating_add(1),
            next,
            projects: self.projects.clone(),
            tasks: Vec::new(),
            transfers: Vec::new(),
        };
        let empty = serde_json::to_vec(&header).map_err(unavailable)?.len();
        // The header includes the two brackets delimiting the empty rows.
        let total =
            empty + bytes + count.saturating_sub(1) + self.transfer_bytes + self.transfer_reserve;
        if count > MAX_TASKS || total as u64 > MAX_BYTES {
            Err(full())
        } else {
            Ok(())
        }
    }

    fn row_with_anchor(&self, task: TaskEntry, edit: Option<&AnchorEdit>) -> Row {
        let mut row = Row::from_entry(task);
        let before = self.committed_rows.get(&row.id);
        if let Some(before) = before {
            let same_assignment = row.owner == before.owner && row.state == before.state;
            let review_transition = matches!(
                (before.state, row.state),
                (State::Claimed, State::Review)
                    | (State::Review, State::Done)
                    | (State::Review, State::Open)
            );
            if same_assignment || review_transition {
                row.anchor.clone_from(&before.anchor);
            }
            if same_assignment && row.state == State::Claimed {
                row.assignment_revision = before.assignment_revision;
            }
        }
        match edit {
            Some(AnchorEdit::Assign {
                task,
                owner,
                anchor,
            }) if *task == row.id
                && matches!(row.state, State::Claimed)
                && row.owner.as_deref() == Some(owner.as_str())
                && !before.is_some_and(|before| {
                    before.state == row.state && before.owner == row.owner
                }) =>
            {
                row.anchor = anchor
                    .as_ref()
                    .filter(|anchor| anchor.agent_id == format!("{}/{}", self.node, owner.as_str()))
                    .map(Message::encode_to_vec)
                    .filter(|bytes| valid_anchor(&self.node, bytes));
                row.assignment_revision = Some(self.revision.saturating_add(1));
            }
            Some(AnchorEdit::Restore { task, previous })
                if *task == row.id && matches!(row.state, State::Open) =>
            {
                row.anchor.clone_from(previous);
                row.assignment_revision = None;
            }
            _ => {}
        }
        row
    }

    pub(super) fn previous_assignment(&self, task: &str) -> (u64, Option<Vec<u8>>) {
        (
            self.revision.saturating_add(1),
            self.committed_rows
                .get(task)
                .and_then(|row| row.anchor.clone()),
        )
    }

    pub(super) fn assignment_is_current(&self, task: &str, revision: u64) -> bool {
        self.committed_rows
            .get(task)
            .is_some_and(|row| row.assignment_revision == Some(revision))
    }

    fn commit_project(
        &mut self,
        project: &str,
        mesh: &Mesh,
        anchor: Option<&AnchorEdit>,
    ) -> io::Result<()> {
        let (next, entries) = mesh.export_tasks();
        let rows = self
            .committed_rows
            .values()
            .filter(|row| row.project != project)
            .cloned()
            .chain(
                entries
                    .into_iter()
                    .map(|task| self.row_with_anchor(task, anchor)),
            )
            .collect();
        self.commit_rows(next, rows)?;
        let (_, changed) = mesh.staged_task_rows();
        self.dirty_rows
            .extend(changed.into_iter().map(|row| row.id.as_str().to_owned()));
        Ok(())
    }

    pub(super) fn take_public_events(&mut self, full: bool) -> Vec<Body> {
        if !full && self.dirty_rows.is_empty() && self.dirty_projects.is_empty() {
            return Vec::new();
        }
        let mut events = Vec::new();
        let event = |project: &str, revision: u64, state: LocalTaskBoardState, task| {
            Body::LocalTaskBoardChanged(LocalTaskBoardChanged {
                project_id: project.to_owned(),
                revision,
                state: state as i32,
                task,
            })
        };
        for project in &self.projects {
            if !full && !self.dirty_projects.contains(project) {
                continue;
            }
            let (state, revision) = self
                .transfer_states
                .get(project)
                .copied()
                .unwrap_or((LocalTaskBoardState::Writable, self.revision));
            if state == LocalTaskBoardState::Frozen {
                // A frozen board can only restate cards that were committed
                // before the freeze. Send those at the preceding revision.
                events.extend(
                    self.committed_rows
                        .values()
                        .filter(|row| row.project == *project)
                        .map(|row| {
                            event(
                                project,
                                revision - 1,
                                LocalTaskBoardState::Unspecified,
                                Some(Task::Upsert(row.public(&self.node))),
                            )
                        }),
                );
            }
            events.push(event(project, revision, state, None));
        }
        events.extend(
            self.committed_rows
                .values()
                .filter(|row| {
                    self.board_state(&row.project) == LocalTaskBoardState::Writable
                        && (full
                            || self.dirty_projects.contains(&row.project)
                            || self.dirty_rows.contains(&row.id))
                })
                .map(|row| {
                    event(
                        &row.project,
                        self.revision,
                        LocalTaskBoardState::Unspecified,
                        Some(Task::Upsert(row.public(&self.node))),
                    )
                }),
        );
        self.dirty_rows.clear();
        self.dirty_projects.clear();
        events
    }

    pub(super) fn projects(&self) -> impl Iterator<Item = &str> {
        self.projects.iter().map(String::as_str)
    }

    pub(super) fn quarantine(dir: &Path) -> io::Result<()> {
        let path = dir.join(FILE);
        let aside = path.with_extension("json.corrupt");
        if aside.exists() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "local board quarantine exists",
            ));
        }
        std::fs::rename(path, aside)
    }

    fn keep_previous_on_error(&mut self) {
        let unchanged =
            match agora_platform::read_small_regular_file_no_follow(&self.path, MAX_BYTES) {
                Ok(bytes) => self.committed.as_ref().is_some_and(|before| {
                    before.as_ref() == ring::digest::digest(&ring::digest::SHA256, &bytes).as_ref()
                }),
                Err(error) => {
                    if error.kind() == io::ErrorKind::NotFound {
                        self.committed.is_none()
                    } else {
                        // An existing directory cannot have replaced the file as part of this write.
                        self.path
                            .symlink_metadata()
                            .is_ok_and(|metadata| metadata.is_dir())
                    }
                }
            };
        self.failed = !unchanged;
    }

    fn commit(&mut self, mesh: &Mesh) -> io::Result<()> {
        let (next, tasks) = mesh.export_tasks();
        let rows = tasks
            .into_iter()
            .filter(|task| self.projects.contains(&task.project))
            .map(|task| self.row_with_anchor(task, None))
            .collect();
        self.commit_rows(next, rows)
    }

    fn commit_rows(&mut self, next: u64, rows: Vec<Row>) -> io::Result<()> {
        if self.failed {
            return Err(io::Error::other("local board is frozen"));
        }
        let revision = self.revision.checked_add(1).ok_or_else(invalid)?;
        let stored = Stored {
            version: VERSION,
            node: self.node.clone(),
            revision,
            next,
            projects: self.projects.clone(),
            tasks: rows,
            transfers: self.transfers.clone(),
        };
        if stored.tasks.len() > MAX_TASKS {
            return Err(io::Error::other("local board is full"));
        }
        let bytes = serde_json::to_vec(&stored).map_err(io::Error::other)?;
        if (bytes.len() + self.transfer_reserve) as u64 > MAX_BYTES {
            return Err(io::Error::other("local board is full"));
        }
        let row_sizes: BTreeMap<_, _> = stored
            .tasks
            .iter()
            .map(|row| serde_json::to_vec(row).map(|bytes| (row.id.clone(), bytes.len())))
            .collect::<Result<_, _>>()
            .map_err(io::Error::other)?;
        if let Err(e) = agora_platform::write_private_durable(&self.path, &bytes) {
            self.keep_previous_on_error();
            return Err(e);
        }
        self.committed = Some(ring::digest::digest(&ring::digest::SHA256, &bytes));
        self.revision = revision;
        self.row_bytes = row_sizes.values().sum();
        self.row_sizes = row_sizes;
        self.committed_rows = stored
            .tasks
            .into_iter()
            .map(|row| (row.id.clone(), row))
            .collect();
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use agora_mesh::broker::AgentInfo;

    #[test]
    fn local_review_capacity_refuses_without_allocating_a_task_id() {
        let dir = std::env::temp_dir().join(format!("lb-cap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir(&dir).unwrap();
        let id = AgentId::new("agent");
        let mut active = Mesh::new(Limits::default());
        active.register(AgentInfo {
            id: id.clone(),
            kind: "fixture".into(),
            node: "n".into(),
            project: "p".into(),
            label: "a".into(),
            worktree: String::new(),
            state: "idle".into(),
        });
        let mut board = LocalBoards::open(&dir, "n", &["p".into()].into(), &mut active)
            .unwrap()
            .unwrap();
        let next = active.next_id();
        let mesh = Mutex::new(active);
        let create = |m: &mut Mesh| {
            m.task_create(&id, "task", "", &[])
                .map_err(|e| e.to_error(&m.limits()))
        };
        board.row_sizes = (1..=MAX_TASKS)
            .map(|id| (format!("existing-{id}"), 1))
            .collect();
        assert_eq!(
            board.mutate(&mesh, "p", create).unwrap_err().code,
            agora_protocol::ErrorCode::BoardFull
        );
        assert_eq!(mesh.lock().unwrap().next_id(), next);
        board.row_sizes.clear();
        board.row_bytes = MAX_BYTES as usize;
        assert_eq!(
            board.mutate(&mesh, "p", create).unwrap_err().code,
            agora_protocol::ErrorCode::BoardFull
        );
        assert_eq!(mesh.lock().unwrap().next_id(), next);
        assert!(mesh
            .lock()
            .unwrap()
            .task_list(&id, None)
            .unwrap()
            .is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn local_review_handoff_rejects_one_byte_over_capacity_without_charging() {
        let dir = std::env::temp_dir().join(format!("lb-hand-cap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir(&dir).unwrap();
        let mut active = Mesh::new(Limits {
            messages_per_window: 1,
            ..Limits::default()
        });
        let sender = AgentId::new("a");
        for id in [&sender, &AgentId::new("longer-recipient")] {
            active.register(AgentInfo {
                id: id.clone(),
                kind: "fixture".into(),
                node: "n".into(),
                project: "p".into(),
                label: id.as_str().into(),
                worktree: String::new(),
                state: "idle".into(),
            });
        }
        let mut board = LocalBoards::open(&dir, "n", &["p".into()].into(), &mut active)
            .unwrap()
            .unwrap();
        let mesh = Mutex::new(active);
        let id = board
            .mutate(&mesh, "p", |m| {
                let id = m.task_create(&sender, "task", "", &[]).unwrap();
                m.task_claim(&sender, id.as_str()).unwrap();
                Ok(id)
            })
            .unwrap();
        let handoff = |m: &mut Mesh| {
            m.handoff(
                &sender,
                "longer-recipient",
                Some(id.as_str()),
                "summary",
                &[],
                10,
            )
            .map_err(|error| error.to_error(&m.limits()))
        };
        let (next_before, mut staged) = {
            let active = mesh.lock().unwrap();
            (active.next_id(), active.stage_project_handoff("p", &sender))
        };
        handoff(&mut staged).unwrap();
        let (next, tasks) = staged.export_tasks();
        let candidate = Stored {
            version: VERSION,
            node: "n".into(),
            revision: board.revision + 1,
            next,
            projects: ["p".into()].into(),
            tasks: tasks.into_iter().map(Row::from_entry).collect(),
            transfers: Vec::new(),
        };
        let canonical_bytes = board.row_bytes;
        // Model already-encoded rows of the rest of the board taking nearly
        // all the budget. The same handoff is admitted at the exact limit.
        board.row_bytes += MAX_BYTES as usize - serde_json::to_vec(&candidate).unwrap().len();
        assert!(board.check_capacity("p", &staged, None).is_ok());
        board.row_bytes += 1;
        assert_eq!(
            board
                .mutate_handoff(&mesh, "p", &sender, None, handoff)
                .unwrap_err()
                .code,
            agora_protocol::ErrorCode::BoardFull
        );
        assert_eq!(mesh.lock().unwrap().next_id(), next_before);
        board.row_bytes = canonical_bytes;
        board
            .mutate_handoff(&mesh, "p", &sender, None, handoff)
            .unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn local_review_commit_does_not_hold_the_mesh_lock_or_overwrite_other_projects() {
        let dir = std::env::temp_dir().join(format!("lb-lock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir(&dir).unwrap();
        let mut active = Mesh::new(Limits::default());
        let a = AgentId::new("a");
        let b = AgentId::new("b");
        for (agent, project) in [(&a, "p"), (&b, "q")] {
            active.register(AgentInfo {
                id: agent.clone(),
                kind: "fixture".into(),
                node: "n".into(),
                project: project.into(),
                label: agent.as_str().into(),
                worktree: String::new(),
                state: "idle".into(),
            });
        }
        let mut board = LocalBoards::open(&dir, "n", &["p".into(), "q".into()].into(), &mut active)
            .unwrap()
            .unwrap();
        let mesh = Mutex::new(active);
        board
            .mutate(&mesh, "q", |mesh| {
                mesh.task_create(&b, "already durable", "", &[]).unwrap();
                Ok(())
            })
            .unwrap();
        board
            .mutate_and_commit(
                &mesh,
                "p",
                None,
                |mesh| {
                    mesh.task_create(&a, "first", "", &[]).unwrap();
                    Ok(())
                },
                |board, candidate| {
                    let mut active = mesh.try_lock().unwrap();
                    assert!(active.task_list(&a, None).unwrap().is_empty());
                    assert_eq!(active.task_list(&b, None).unwrap().len(), 1);
                    active.set_state(&b, "working");
                    drop(active);
                    board.commit_project("p", candidate, None)
                },
            )
            .unwrap();
        let active = mesh.lock().unwrap();
        assert_eq!(active.task_list(&a, None).unwrap()[0].title, "first");
        assert_eq!(
            active.task_list(&b, None).unwrap()[0].title,
            "already durable"
        );
        assert_eq!(active.agent_info(&b).unwrap().state, "working");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
