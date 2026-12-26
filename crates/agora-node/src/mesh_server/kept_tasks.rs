//! The ordinary one-machine board's task rows. Review and team boards have their own store.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use agora_mesh::broker::{Mesh, TaskEntry, MAX_HANDOVER_LEASES, MAX_HANDOVER_TASKS};
use agora_protocol::v1::{BoardJoinLease, BoardJoinResult, BoardJoinTask};
use serde::{Deserialize, Serialize};

use super::local_board::{LocalBoards, Row};
use super::Shares;

const FILE: &str = "kept-tasks.json";
const ISSUE_FILE: &str = "kept-tasks.issue";
const VERSION: u32 = 1;
const MAX_BYTES: u64 = 16 * 1024 * 1024;
const MAX_TASKS: usize = 4096;
const KEEP_DONE: usize = 500;
const MAX_ASIDE: usize = 4;
const KEEP_HANDOVER_MS: u64 = 30 * 24 * 60 * 60 * 1000;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    version: u32,
    node: String,
    revision: u64,
    next: u64,
    tasks: Vec<Row>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    handovers: Vec<Pending>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Pending {
    project: String,
    tasks: Vec<Row>,
    fallback_creator: String,
    last_answer_ms: u64,
    old_hub_once: bool,
}

impl Pending {
    fn result(&self) -> io::Result<BoardJoinResult> {
        let tasks = self
            .tasks
            .iter()
            .cloned()
            .map(Row::into_entry)
            .map(|entry| {
                let entry = entry?;
                let owner = entry
                    .owner
                    .map(|id| id.as_str().to_owned())
                    .unwrap_or_default();
                Ok(BoardJoinTask {
                    fields: entry.fields,
                    task_id: entry.id.as_str().to_owned(),
                    title: entry.title,
                    detail: entry.detail,
                    creator_agent_id: if owner.is_empty() {
                        self.fallback_creator.clone()
                    } else {
                        owner.clone()
                    },
                    owner_agent_id: owner,
                })
            })
            .collect::<io::Result<Vec<_>>>()?;
        Ok(BoardJoinResult {
            tasks,
            leases: Vec::new(),
        })
    }
}

#[derive(Deserialize)]
struct Header {
    version: u32,
    node: String,
}

pub(super) struct KeptTasks {
    path: PathBuf,
    node: String,
    revision: u64,
    last_mesh_revision: u64,
    last_rows: Vec<u8>,
    done_order: Vec<String>,
    handovers: Vec<Pending>,
    last_aside: Vec<(String, &'static str)>,
    dirty: bool,
    next_retry: Option<Instant>,
    retry_delay: Duration,
    pub(super) last_error: Option<String>,
    pub(super) quarantined: bool,
}

/// Whether the one-machine board still takes changes. A change asks under the broker's lock, which the write takes too: one that was
/// let in is in that write, and one after it is refused.
#[derive(Default)]
pub(super) struct BoardGate {
    closed: AtomicBool,
    coming: OnceLock<fn() -> bool>,
}

impl BoardGate {
    pub(super) fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
    }

    /// Closed too while `coming` is true (an OS shutdown that may still be called off). Set once.
    pub(super) fn closed_while(&self, coming: fn() -> bool) {
        let _ = self.coming.set(coming);
    }

    pub(super) fn closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst) || self.coming.get().is_some_and(|coming| coming())
    }
}

/// The request id of `text` when it is a tool call that changes the board's cards. Reads, leases and messages are none.
pub(super) fn board_change(text: &str) -> Option<serde_json::Value> {
    use agora_mesh::mcp::{SUBTASK_TOOL, TASK_RELEASE_TOOL};
    let agora_protocol::jsonrpc::Message::Request { id, method, params } =
        agora_protocol::jsonrpc::parse_line(text).ok()?
    else {
        return None;
    };
    let changes = match params["name"].as_str()? {
        "task_create" | "task_claim" | "task_complete" => true,
        "handoff" => params["arguments"]["task_id"].is_string(),
        name => name == SUBTASK_TOOL || name == TASK_RELEASE_TOOL,
    };
    (method == "tools/call" && changes).then_some(id)
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid kept task board")
}

fn set_damaged_aside(path: &Path) -> io::Result<PathBuf> {
    let names: Vec<_> = (0..MAX_ASIDE)
        .map(|i| path.with_extension(format!("json.corrupt.{i}")))
        .collect();
    let destination = if let Some(free) = names.iter().find(|name| {
        name.symlink_metadata()
            .is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
    }) {
        free.clone()
    } else {
        // Keep only a small bounded history. All of these files were already unreadable;
        // removing the oldest permits the current damaged file to be preserved whole.
        let oldest = names
            .iter()
            .min_by_key(|name| {
                name.metadata()
                    .and_then(|metadata| metadata.modified())
                    .ok()
            })
            .ok_or_else(invalid)?;
        std::fs::remove_file(oldest)?;
        oldest.clone()
    };
    std::fs::rename(path, &destination)?;
    Ok(destination)
}

impl KeptTasks {
    pub(super) fn repeatable_count(&self, project: &str) -> usize {
        self.handovers
            .iter()
            .filter(|pending| pending.project == project && !pending.old_hub_once)
            .map(|pending| pending.tasks.len())
            .sum()
    }

    fn failed(&mut self, error: impl ToString) {
        let error = error.to_string();
        if self.last_error.as_deref() != Some(&error) {
            crate::log_line!("kept task board: not written: {error}");
        }
        self.last_error = Some(error);
        // A separate, tiny owner-only marker lets doctor report a write failure
        // while the last good card file stays untouched. An unwritable folder may
        // reject this too; the error remains in the node's log and memory.
        let _ = agora_platform::write_private_durable(
            &self.path.with_file_name(ISSUE_FILE),
            b"write-failed",
        );
        self.next_retry = Some(Instant::now() + self.retry_delay);
        self.retry_delay = (self.retry_delay * 2).min(Duration::from_secs(60));
    }

    fn settled(&mut self) {
        if self.last_error.take().is_some() {
            crate::log_line!("kept task board: writing again");
        }
        self.next_retry = None;
        self.retry_delay = Duration::from_secs(1);
        let _ = std::fs::remove_file(self.path.with_file_name(ISSUE_FILE));
    }

    fn note_aside(&mut self, aside: Vec<(String, &'static str)>) {
        if aside != self.last_aside {
            for (id, reason) in &aside {
                crate::log_line!("kept task board: card {id} left out: {reason}");
            }
            self.last_aside = aside;
        }
    }

    pub(super) fn open(dir: &Path, node: &str, mesh: &mut Mesh) -> io::Result<Self> {
        let path = dir.join(FILE);
        let mut store = Self {
            path,
            node: node.to_owned(),
            revision: 0,
            last_mesh_revision: mesh.task_revision(),
            last_rows: Vec::new(),
            done_order: Vec::new(),
            handovers: Vec::new(),
            last_aside: Vec::new(),
            dirty: false,
            next_retry: None,
            retry_delay: Duration::from_secs(1),
            last_error: None,
            quarantined: false,
        };
        let bytes = match agora_platform::read_small_regular_file_no_follow(&store.path, MAX_BYTES)
        {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(store),
            Err(error) => return Err(error),
        };
        let read = (|| {
            // A newer writer may add fields unknown to this release. Read just the header
            // before the strict shape, so its file is left in place for that release.
            let header: Header = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
            if header.version > VERSION || header.node != node {
                return Err(io::Error::new(
                    io::ErrorKind::Unsupported,
                    "kept task file belongs to a newer release or another node",
                ));
            }
            let stored: Stored = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
            if stored.version != VERSION || stored.revision == 0 {
                return Err(invalid());
            }
            let pending_count: usize = stored
                .handovers
                .iter()
                .map(|pending| pending.tasks.len())
                .sum();
            if stored.tasks.len().saturating_add(pending_count) > MAX_TASKS
                || stored.handovers.iter().any(|pending| {
                    pending.project.is_empty()
                        || pending.tasks.len() > MAX_HANDOVER_TASKS
                        || pending.last_answer_ms == 0
                        || pending
                            .tasks
                            .iter()
                            .any(|row| row.kept_project() != pending.project || row.kept_done())
                })
            {
                return Err(invalid());
            }
            let rows = serde_json::to_vec(&(&stored.tasks, &stored.handovers))
                .map_err(io::Error::other)?;
            let done_order = stored
                .tasks
                .iter()
                .filter(|row| row.kept_done())
                .map(|row| row.kept_id().to_owned())
                .collect();
            let active_ids: BTreeSet<_> = stored.tasks.iter().map(Row::kept_id).collect();
            let mut all = stored.tasks.clone();
            all.extend(
                stored
                    .handovers
                    .iter()
                    .flat_map(|pending| pending.tasks.clone()),
            );
            let entries: Vec<TaskEntry> = LocalBoards::read_plain_rows(
                stored.next,
                all,
                node,
                stored.revision,
                mesh.limits(),
            )?
            .into_iter()
            .filter(|entry| active_ids.contains(entry.id.as_str()))
            .collect();
            Ok((
                stored.revision,
                stored.next,
                rows,
                done_order,
                entries,
                stored.handovers,
            ))
        })();
        match read {
            Ok((revision, next, rows, done_order, entries, handovers)) => {
                store.revision = revision;
                store.last_rows = rows;
                store.done_order = done_order;
                store.handovers = handovers;
                // A project which acquired Review or a team has a different writer. The kept
                // file cannot put a second copy of its rows into the broker.
                let count = entries.len();
                let entries: Vec<TaskEntry> = entries
                    .into_iter()
                    .filter(|entry| !mesh.durable_board(&entry.project))
                    .collect();
                store.dirty = entries.len() != count;
                mesh.import_tasks(next, &entries);
                Ok(store)
            }
            Err(error) if error.kind() == io::ErrorKind::InvalidData => {
                let aside = set_damaged_aside(&store.path)?;
                store.quarantined = true;
                crate::log_line!(
                    "kept task board: damaged file set aside at {}",
                    aside.display()
                );
                Ok(store)
            }
            Err(error) => Err(error),
        }
    }

    fn trim_done(&self, rows: &mut Vec<Row>) -> io::Result<()> {
        let order: BTreeMap<_, _> = self
            .done_order
            .iter()
            .enumerate()
            .map(|(i, id)| (id.as_str(), i))
            .collect();
        rows.sort_by_key(|row| {
            if row.kept_done() {
                (0, order.get(row.kept_id()).copied().unwrap_or(usize::MAX))
            } else {
                (1, usize::MAX)
            }
        });
        let linked: BTreeSet<_> = rows
            .iter()
            .filter(|row| !row.kept_done())
            .flat_map(|row| row.kept_links().map(str::to_owned))
            .chain(
                self.handovers
                    .iter()
                    .flat_map(|pending| pending.tasks.iter())
                    .flat_map(|row| row.kept_links().map(str::to_owned)),
            )
            .collect();
        let mut done = BTreeMap::<String, usize>::new();
        for row in rows.iter().filter(|row| row.kept_done()) {
            *done.entry(row.kept_project().to_owned()).or_default() += 1;
        }
        rows.retain(|row| {
            if !row.kept_done() || linked.contains(row.kept_id()) {
                return true;
            }
            let count = done.entry(row.kept_project().to_owned()).or_default();
            if *count > KEEP_DONE {
                *count -= 1;
                false
            } else {
                true
            }
        });
        while rows.len() > MAX_TASKS {
            let Some(index) = rows
                .iter()
                .position(|row| row.kept_done() && !linked.contains(row.kept_id()))
            else {
                return Err(io::Error::new(
                    io::ErrorKind::StorageFull,
                    "kept task board is full",
                ));
            };
            rows.remove(index);
        }
        Ok(())
    }

    /// Marks the answer on disk before the node releases a card to the hub. The broker
    /// changes only after the durable write succeeds; a failed write leaves every card
    /// usable locally and makes this join fail in whole.
    pub(super) fn mark_and_take(
        &mut self,
        mesh: &mut Mesh,
        shares: &Shares,
        project: &str,
        repeat: bool,
        now_ms: u64,
    ) -> io::Result<(BoardJoinResult, Vec<(String, agora_core::AgentId)>)> {
        let mut candidate = mesh.clone();
        let (tasks, leases) = candidate.take_unfinished(project, now_ms);
        // A lease goes only in this answer. Its normal renewal covers a lost
        // answer; persisting it would recreate a lease released on the hub.
        let first_leases: Vec<_> = leases
            .iter()
            .map(|(path, agent, expires_at_ms)| BoardJoinLease {
                path: path.clone(),
                agent_id: agent.as_str().to_owned(),
                expires_at_ms: *expires_at_ms,
            })
            .collect();
        let moved = leases
            .iter()
            .map(|(path, agent, _)| (path.clone(), agent.clone()))
            .collect();
        let fallback_creator = mesh
            .agents_list(Some(project))
            .first()
            .map(|agent| agent.id.as_str().to_owned())
            .unwrap_or_default();
        let new = Pending {
            project: project.to_owned(),
            tasks: tasks.into_iter().map(Row::from_entry).collect(),
            fallback_creator,
            last_answer_ms: now_ms.max(1),
            old_hub_once: !repeat,
        };
        let once_answer = if repeat { None } else { Some(new.result()?) };
        let before = self.handovers.clone();
        if repeat {
            if let Some(pending) = self
                .handovers
                .iter_mut()
                .find(|pending| pending.project == project && !pending.old_hub_once)
            {
                pending.tasks.extend(new.tasks);
                pending.last_answer_ms = now_ms.max(1);
            } else if !new.tasks.is_empty() {
                self.handovers.push(new);
            }
        } else if !new.tasks.is_empty() {
            self.handovers.push(new);
        }
        let answering: Vec<_> = self
            .handovers
            .iter()
            .filter(|pending| pending.project == project && !pending.old_hub_once)
            .collect();
        let task_count: usize = answering.iter().map(|pending| pending.tasks.len()).sum();
        if task_count > MAX_HANDOVER_TASKS || first_leases.len() > MAX_HANDOVER_LEASES {
            self.handovers = before;
            return Err(io::Error::new(
                io::ErrorKind::StorageFull,
                "ordinary board join is full",
            ));
        }
        let result = if repeat {
            let mut answer = BoardJoinResult::default();
            for pending in answering {
                let part = pending.result()?;
                answer.tasks.extend(part.tasks);
            }
            answer
        } else {
            once_answer.unwrap_or_default()
        };
        let mut result = result;
        result.leases = first_leases;
        // This one synchronous disk write is intentionally under the broker lock:
        // the card may leave the broker only after its handover mark is durable.
        self.dirty = true;
        self.flush(&Mutex::new(candidate.clone()), shares, true);
        if let Some(error) = &self.last_error {
            let error = error.clone();
            self.handovers = before;
            self.dirty = true;
            return Err(io::Error::other(error));
        }
        *mesh = candidate;
        Ok((result, moved))
    }

    /// Called by the one background writer and at normal shutdown, never from a board call.
    pub(super) fn flush(&mut self, mesh: &Mutex<Mesh>, shares: &Shares, force: bool) {
        if !force && self.next_retry.is_some_and(|until| Instant::now() < until) {
            return;
        }
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |time| time.as_millis() as u64);
        let before = self.handovers.len();
        self.handovers.retain(|pending| {
            pending.old_hub_once
                || !shares
                    .get(&pending.project)
                    .is_some_and(|(shared, _)| shared)
                || now_ms.saturating_sub(pending.last_answer_ms) < KEEP_HANDOVER_MS
        });
        self.dirty |= self.handovers.len() != before;
        let (revision, next, tasks, limits) = {
            let mesh = mesh.lock().unwrap_or_else(|e| e.into_inner());
            if !self.dirty && mesh.task_revision() == self.last_mesh_revision {
                return;
            }
            let (next, tasks) = mesh.export_tasks();
            let tasks: Vec<TaskEntry> = tasks
                .into_iter()
                .filter(|entry| !mesh.durable_board(&entry.project))
                .collect();
            (mesh.task_revision(), next, tasks, mesh.limits())
        };
        // A marked card can still name a completed prerequisite. Keep that
        // prerequisite until the marked answer ages out, even after routing
        // this project's new board calls to the hub.
        let marked_projects: BTreeSet<_> = self
            .handovers
            .iter()
            .map(|pending| pending.project.as_str())
            .collect();
        let rows: Vec<Row> = tasks
            .into_iter()
            .filter(|entry: &TaskEntry| {
                entry.status != agora_mesh::broker::TaskStatus::Review
                    && !shares.is_promoted(&entry.project)
                    && (!shares.get(&entry.project).is_some_and(|(shared, _)| shared)
                        || (entry.status == agora_mesh::broker::TaskStatus::Done
                            && marked_projects.contains(entry.project.as_str())))
            })
            .map(Row::from_entry)
            .collect();
        let (mut rows, aside) = match LocalBoards::writable_plain_rows(
            next,
            rows,
            &self.node,
            self.revision.saturating_add(1),
            limits,
        ) {
            Ok(result) => result,
            Err(error) => {
                self.failed(error);
                return;
            }
        };
        if let Err(error) = self.trim_done(&mut rows) {
            self.failed(error);
            return;
        }
        let Some(next_revision) = self.revision.checked_add(1) else {
            self.failed("kept task revision exhausted");
            return;
        };
        // The writer must never replace a good file with rows that the next node would set
        // aside whole. Include marked cards: an active row may still name one of them.
        let mut readable = rows.clone();
        readable.extend(
            self.handovers
                .iter()
                .flat_map(|pending| pending.tasks.clone()),
        );
        if readable.len() > MAX_TASKS {
            self.failed("kept task board is full");
            return;
        }
        if let Err(error) =
            LocalBoards::read_plain_rows(next, readable, &self.node, next_revision, limits)
        {
            self.failed(error);
            return;
        }
        self.note_aside(aside);
        let rows_bytes = match serde_json::to_vec(&(&rows, &self.handovers)) {
            Ok(bytes) => bytes,
            Err(error) => {
                self.failed(error);
                return;
            }
        };
        if rows_bytes == self.last_rows {
            self.last_mesh_revision = revision;
            self.dirty = false;
            self.settled();
            return;
        }
        if self.revision == 0 && rows.is_empty() && self.handovers.is_empty() {
            self.last_rows = rows_bytes;
            self.last_mesh_revision = revision;
            self.dirty = false;
            self.settled();
            return;
        }
        let stored = Stored {
            version: VERSION,
            node: self.node.clone(),
            revision: next_revision,
            next,
            tasks: rows,
            handovers: self.handovers.clone(),
        };
        let bytes = match serde_json::to_vec(&stored) {
            Ok(bytes) => bytes,
            Err(error) => {
                self.failed(error);
                return;
            }
        };
        if bytes.len() as u64 > MAX_BYTES {
            self.failed("kept task board is full");
            return;
        }
        if let Err(error) = agora_platform::write_private_durable(&self.path, &bytes) {
            self.failed(error);
            return;
        }
        self.done_order = stored
            .tasks
            .iter()
            .filter(|row| row.kept_done())
            .map(|row| row.kept_id().to_owned())
            .collect();
        self.revision = next_revision;
        self.last_rows = rows_bytes;
        self.last_mesh_revision = revision;
        self.dirty = false;
        self.settled();
    }
}

/// File-only diagnostics, so `agora doctor` can explain an unserved handover even
/// when the node is stopped. A damaged active file is never changed by this read.
pub(crate) fn doctor_checks(dir: &Path) -> Vec<crate::doctor::Check> {
    use crate::doctor::{Check, Status};
    let path = dir.join(FILE);
    let mut out = Vec::new();
    if dir.join(ISSUE_FILE).symlink_metadata().is_ok() {
        out.push(Check {
            id: "kept-tasks-write-failed",
            status: Status::Warn,
            detail: path.display().to_string(),
            args: Vec::new(),
        });
    }
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            if name
                .to_string_lossy()
                .starts_with("kept-tasks.json.corrupt.")
            {
                out.push(Check {
                    id: "kept-tasks-corrupt",
                    status: Status::Warn,
                    detail: entry.path().display().to_string(),
                    args: Vec::new(),
                });
            }
        }
    }
    let bytes = match agora_platform::read_small_regular_file_no_follow(&path, MAX_BYTES) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return out,
        Err(_) => {
            out.push(Check {
                id: "kept-tasks-unreadable",
                status: Status::Warn,
                detail: path.display().to_string(),
                args: Vec::new(),
            });
            return out;
        }
    };
    let Ok(stored) = serde_json::from_slice::<Stored>(&bytes) else {
        out.push(Check {
            id: "kept-tasks-unreadable",
            status: Status::Warn,
            detail: path.display().to_string(),
            args: Vec::new(),
        });
        return out;
    };
    if let Ok(age) = path
        .metadata()
        .and_then(|meta| meta.modified())
        .and_then(|modified| {
            SystemTime::now()
                .duration_since(modified)
                .map_err(io::Error::other)
        })
    {
        out.push(Check {
            id: "kept-tasks-age",
            status: Status::Ok,
            detail: age.as_secs().to_string(),
            args: Vec::new(),
        });
    }
    let mut unfinished = BTreeMap::<&str, usize>::new();
    for row in &stored.tasks {
        if !row.kept_done() {
            *unfinished.entry(row.kept_project()).or_default() += 1;
        }
    }
    for pending in &stored.handovers {
        if !pending.old_hub_once {
            *unfinished.entry(&pending.project).or_default() += pending.tasks.len();
        }
    }
    for (project, count) in unfinished {
        if count > MAX_HANDOVER_TASKS {
            out.push(Check {
                id: "kept-tasks-overflow",
                status: Status::Warn,
                detail: project.to_owned(),
                args: vec![("count", count.to_string())],
            });
        }
    }
    for pending in stored.handovers {
        if !pending.tasks.is_empty() {
            out.push(Check {
                id: if pending.old_hub_once {
                    "kept-tasks-old-hub"
                } else {
                    "kept-tasks-marked"
                },
                status: if pending.old_hub_once {
                    Status::Warn
                } else {
                    Status::Ok
                },
                detail: pending.project,
                args: vec![("count", pending.tasks.len().to_string())],
            });
        }
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use agora_core::TaskId;
    use agora_mesh::broker::{Holders, Limits, TaskStatus};

    #[test]
    fn done_retention_keeps_a_parent_that_a_remaining_card_needs() {
        let dir = std::env::temp_dir().join(format!("kept-parent-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut mesh = Mesh::new(Limits::default());
        let store = KeptTasks::open(&dir, "n", &mut mesh).unwrap();
        let entry = |number: usize, done: bool| TaskEntry {
            id: TaskId::new(format!("t-{number}")),
            project: "p".into(),
            title: format!("card {number}"),
            detail: String::new(),
            depends_on: if done {
                Vec::new()
            } else {
                vec![TaskId::new("t-1")]
            },
            parent_task_id: None,
            status: if done {
                TaskStatus::Done
            } else {
                TaskStatus::Open
            },
            owner: None,
            creator: None,
            summary: done.then(String::new),
            review: None,
            fields: None,
            reviews: None,
            holders: Holders::default(),
            authors: Holders::default(),
        };
        let mut rows: Vec<_> = (1..=KEEP_DONE + 1)
            .map(|i| Row::from_entry(entry(i, true)))
            .collect();
        rows.push(Row::from_entry(entry(KEEP_DONE + 2, false)));
        store.trim_done(&mut rows).unwrap();
        assert_eq!(rows.len(), KEEP_DONE + 1);
        assert!(rows.iter().any(|row| row.kept_id() == "t-1"));
        assert!(!rows.iter().any(|row| row.kept_id() == "t-2"));
        LocalBoards::read_plain_rows((KEEP_DONE + 3) as u64, rows, "n", 1, Limits::default())
            .unwrap();
        let mut named = entry(1, false);
        named.depends_on.clear();
        let mut reviewer = entry(2, false);
        reviewer.depends_on.clear();
        reviewer.reviews = Some(TaskId::new("t-1"));
        LocalBoards::read_plain_rows(
            3,
            vec![Row::from_entry(named), Row::from_entry(reviewer)],
            "n",
            1,
            Limits::default(),
        )
        .unwrap();
        let mut chain: Vec<Row> = (1..=600)
            .map(|number| {
                let mut card = entry(number, true);
                if number > 1 {
                    card.depends_on = vec![TaskId::new(format!("t-{}", number - 1))];
                }
                Row::from_entry(card)
            })
            .collect();
        let mut open = entry(601, false);
        open.depends_on.clear();
        chain.push(Row::from_entry(open));
        store.trim_done(&mut chain).unwrap();
        assert_eq!(chain.len(), KEEP_DONE + 1);
        assert_eq!(chain[0].kept_id(), "t-101");
        LocalBoards::read_plain_rows(602, chain, "n", 1, Limits::default()).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_filtered_card_cannot_replace_the_last_readable_file_with_a_dangling_link() {
        let dir = std::env::temp_dir().join(format!("kept-links-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut mesh = Mesh::new(Limits::default());
        let mut store = KeptTasks::open(&dir, "n", &mut mesh).unwrap();
        let row = |id: &str, status, depends_on: Vec<TaskId>| TaskEntry {
            id: TaskId::new(id),
            project: "p".into(),
            title: id.into(),
            detail: String::new(),
            depends_on,
            parent_task_id: None,
            status,
            owner: None,
            creator: None,
            summary: None,
            review: None,
            fields: None,
            reviews: None,
            holders: Holders::default(),
            authors: Holders::default(),
        };
        mesh.import_tasks(2, &[row("t-1", TaskStatus::Open, Vec::new())]);
        let mesh = Mutex::new(mesh);
        store.dirty = true;
        store.flush(&mesh, &Shares::default(), false);
        assert!(store.last_error.is_none());
        let before = std::fs::read(dir.join(FILE)).unwrap();

        mesh.lock().unwrap().import_tasks(
            5,
            &[
                row("t-2", TaskStatus::Review, Vec::new()),
                row("t-3", TaskStatus::Open, vec![TaskId::new("t-2")]),
                row("t-4", TaskStatus::Open, Vec::new()),
            ],
        );
        store.dirty = true;
        store.flush(&mesh, &Shares::default(), false);
        assert!(store.last_error.is_none());
        assert_eq!(store.last_aside, [("t-3".into(), "link")]);
        let written = std::fs::read(dir.join(FILE)).unwrap();
        assert_ne!(written, before);
        let saved: Stored = serde_json::from_slice(&written).unwrap();
        assert_eq!(
            saved.tasks.iter().map(Row::kept_id).collect::<Vec<_>>(),
            ["t-1", "t-4"]
        );
        let (_, aside) = LocalBoards::writable_plain_rows(
            5,
            vec![
                Row::from_entry(row("t-1", TaskStatus::Open, Vec::new())),
                Row::from_entry(row("t-2", TaskStatus::Review, Vec::new())),
                Row::from_entry(row("t-3", TaskStatus::Open, vec![TaskId::new("t-2")])),
                Row::from_entry(row("t-4", TaskStatus::Open, Vec::new())),
            ],
            "n",
            2,
            Limits::default(),
        )
        .unwrap();
        assert_eq!(aside, [("t-2".into(), "review"), ("t-3".into(), "link")]);
        let retry = store.next_retry;
        store.flush(&mesh, &Shares::default(), false);
        assert_eq!(store.next_retry, retry);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// An announced shutdown that is called off opens the board again; the node's own end does not.
    #[test]
    fn the_board_takes_changes_again_when_a_shutdown_is_called_off() {
        static COMING: AtomicBool = AtomicBool::new(false);
        let gate = BoardGate::default();
        assert!(!gate.closed());
        gate.closed_while(|| COMING.load(Ordering::SeqCst));
        assert!(!gate.closed());
        COMING.store(true, Ordering::SeqCst);
        assert!(gate.closed());
        COMING.store(false, Ordering::SeqCst);
        assert!(!gate.closed());
        gate.close();
        assert!(gate.closed());
    }

    /// Only a call that changes a card is a change of the board: a handoff without a task is a message.
    #[test]
    fn reads_messages_and_leases_are_no_change_of_the_board() {
        let call = |tool: &str, args: serde_json::Value| {
            board_change(
                &serde_json::json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call",
                    "params": {"name": tool, "arguments": args}})
                .to_string(),
            )
        };
        for tool in [
            "task_create",
            "task_create_subtask",
            "task_claim",
            "task_complete",
            "task_release",
        ] {
            assert_eq!(call(tool, serde_json::json!({})), Some(7.into()), "{tool}");
        }
        assert!(call("handoff", serde_json::json!({"task_id": "t-1"})).is_some());
        assert!(call("handoff", serde_json::json!({})).is_none());
        for tool in [
            "task_list",
            "inbox",
            "send_message",
            "ask",
            "lease_acquire",
            "lease_release",
        ] {
            assert!(call(tool, serde_json::json!({})).is_none(), "{tool}");
        }
        assert!(board_change("{").is_none());
    }

    #[test]
    fn a_newer_or_other_nodes_file_is_left_in_place_and_damaged_copies_are_bounded() {
        let dir = std::env::temp_dir().join(format!("kept-file-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(FILE);
        let mut mesh = Mesh::new(Limits::default());
        let bytes = serde_json::to_vec(&serde_json::json!({
            "version": VERSION + 1,
            "node": "n",
            "revision": 1,
            "next": 2,
            "tasks": [{"new_row_field": true}],
            "new_top_field": true,
        }))
        .unwrap();
        std::fs::write(&path, &bytes).unwrap();
        assert_eq!(
            KeptTasks::open(&dir, "n", &mut mesh).err().unwrap().kind(),
            io::ErrorKind::Unsupported
        );
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        for (version, node) in [(VERSION + 1, "n"), (VERSION, "elsewhere")] {
            let bytes = serde_json::to_vec(&Stored {
                version,
                node: node.into(),
                revision: 1,
                next: 1,
                tasks: Vec::new(),
                handovers: Vec::new(),
            })
            .unwrap();
            std::fs::write(&path, &bytes).unwrap();
            assert_eq!(
                KeptTasks::open(&dir, "n", &mut mesh).err().unwrap().kind(),
                io::ErrorKind::Unsupported
            );
            assert_eq!(std::fs::read(&path).unwrap(), bytes);
        }
        for i in 0..MAX_ASIDE + 2 {
            let bytes = format!("damaged {i}");
            std::fs::write(&path, &bytes).unwrap();
            assert!(KeptTasks::open(&dir, "n", &mut mesh).unwrap().quarantined);
            assert!(!path.exists());
        }
        let aside_count = std::fs::read_dir(&dir)
            .unwrap()
            .filter(|entry| {
                entry
                    .as_ref()
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .contains("corrupt")
            })
            .count();
        assert_eq!(aside_count, MAX_ASIDE);
        let _ = std::fs::remove_dir_all(dir);
    }
}
