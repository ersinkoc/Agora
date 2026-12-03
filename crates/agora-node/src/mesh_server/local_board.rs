//! Durable node-local task boards (ADR-0125 Amendment A).

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};

use agora_core::{AgentId, TaskId};
use agora_mesh::broker::{Mesh, ReviewReport, TaskEntry, TaskStatus};
use agora_protocol::v1::{TaskReview, TaskReviewState};
use prost::Message;
use serde::{Deserialize, Serialize};

const FILE: &str = "local-task-boards.json";
const VERSION: u32 = 1;
const MAX_BYTES: u64 = 16 * 1024 * 1024;

/// Kept under the broker lock for a transaction. The writer freezes after an
/// uncertain disk write so a later command cannot overwrite that outcome.
pub(super) struct LocalBoards {
    path: PathBuf,
    node: String,
    projects: BTreeSet<String>,
    revision: u64,
    failed: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    version: u32,
    node: String,
    revision: u64,
    next: u64,
    projects: BTreeSet<String>,
    tasks: Vec<Row>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum State {
    Open,
    Claimed,
    Review,
    Done,
}

#[derive(Deserialize, Serialize)]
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
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Report {
    metadata: Vec<u8>,
    refs: Vec<String>,
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid local board")
}

fn task_number(id: &str) -> Option<u64> {
    let n: u64 = id.strip_prefix("t-")?.parse().ok()?;
    (n > 0 && id == format!("t-{n}")).then_some(n)
}

impl Row {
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
        }
    }

    fn into_entry(self) -> io::Result<TaskEntry> {
        let status = match self.state {
            State::Open => TaskStatus::Open,
            State::Claimed => TaskStatus::Claimed,
            State::Review => TaskStatus::Review,
            State::Done => TaskStatus::Done,
        };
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
        };
        match agora_platform::read_small_regular_file_no_follow(&boards.path, MAX_BYTES) {
            Ok(bytes) => {
                let stored: Stored = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
                if stored.version != VERSION || stored.node != node || stored.revision == 0 {
                    return Err(invalid());
                }
                let tasks = Self::validated_tasks(stored.next, &stored.projects, stored.tasks)?;
                boards.revision = stored.revision;
                boards.projects.extend(stored.projects);
                mesh.import_tasks(stored.next, &tasks);
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound && configured.is_empty() => {
                return Ok(None);
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        for project in &boards.projects {
            mesh.enable_review(project);
        }
        boards.commit(mesh)?;
        Ok(Some(boards))
    }

    fn validated_tasks(
        next: u64,
        projects: &BTreeSet<String>,
        rows: Vec<Row>,
    ) -> io::Result<Vec<TaskEntry>> {
        if next == 0 || next >= super::MAX_FIRST_ID {
            return Err(invalid());
        }
        let mut ids = BTreeMap::new();
        for row in &rows {
            if !projects.contains(&row.project)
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
        mesh: &mut Mesh,
        project: &str,
        change: impl FnOnce(&mut Mesh) -> Result<T, agora_protocol::Error>,
    ) -> Result<T, agora_protocol::Error> {
        if self.failed {
            return Err(super::board_unavailable(project));
        }
        let mut candidate = mesh.clone();
        let before = mesh.export_tasks().1;
        let answer = change(&mut candidate)?;
        if candidate.export_tasks().1 != before {
            self.commit(&candidate)
                .map_err(|_| super::board_unavailable(project))?;
        }
        *mesh = candidate;
        Ok(answer)
    }

    pub(super) fn commit(&mut self, mesh: &Mesh) -> io::Result<()> {
        if self.failed {
            return Err(io::Error::other("local board is frozen"));
        }
        let (next, tasks) = mesh.export_tasks();
        let revision = self.revision.checked_add(1).ok_or_else(invalid)?;
        let stored = Stored {
            version: VERSION,
            node: self.node.clone(),
            revision,
            next,
            projects: self.projects.clone(),
            tasks: tasks
                .into_iter()
                .filter(|task| self.projects.contains(&task.project))
                .map(Row::from_entry)
                .collect(),
        };
        let bytes = serde_json::to_vec(&stored).map_err(io::Error::other)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(io::Error::other("local board is full"));
        }
        if let Err(e) = agora_platform::write_private_durable(&self.path, &bytes) {
            self.failed = true;
            return Err(e);
        }
        self.revision = revision;
        Ok(())
    }
}
