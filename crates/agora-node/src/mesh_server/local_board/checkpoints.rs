//! ADR-0156 slice 3 (t-3205 S3): the checkpoint the holder of a node-board task records, kept with its row.
//!
//! A checkpoint is pinned to the claim it was written under: the holder and the row's `assignment_revision`. Any change of claim (a
//! release, a handoff, a transfer, a Take back) drops it, as `row_with_anchor` keeps it only while the claim stays the same.

use std::io;
use std::sync::Mutex;

use agora_core::task_transfer::TaskCheckpoint;
use agora_core::AgentId;
use agora_mesh::broker::Mesh;
use agora_protocol::{Error, ErrorCode};
use serde::{Deserialize, Serialize};

use super::{invalid, LocalBoards, Row, State};

/// The least time between two checkpoints of one task (agora-ac N1): a checkpoint rewrites the whole board durably.
const MIN_CHECKPOINT_INTERVAL_MS: u64 = 1_000;

/// A checkpoint as the store keeps it. Read back only through [`StoredCheckpoint::restore`], which checks it as a new one is checked
/// and against the row's claim.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct StoredCheckpoint {
    summary: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    commits: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    branch: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    paths: Vec<String>,
    claim_revision: u64,
    written_at_ms: u64,
    holder: String,
    leases_released: bool,
}

impl StoredCheckpoint {
    fn from_checkpoint(checkpoint: TaskCheckpoint, leases_released: bool) -> Self {
        Self {
            summary: checkpoint.summary,
            commits: checkpoint.commits,
            branch: checkpoint.branch,
            paths: checkpoint.paths,
            claim_revision: checkpoint.claim_revision,
            written_at_ms: checkpoint.written_at_ms,
            holder: checkpoint.holder.as_str().to_owned(),
            leases_released,
        }
    }

    /// The checkpoint, if it is one the writer would have taken for `row` as it stands: in bounds, already in its kept form, and written
    /// by the row's holder at the row's claim revision while it is claimed.
    pub(super) fn restore(&self, row: &Row) -> io::Result<TaskCheckpoint> {
        let checkpoint = TaskCheckpoint::new(
            &self.summary,
            &self.commits,
            &self.branch,
            &self.paths,
            self.claim_revision,
            self.written_at_ms,
            AgentId::new(self.holder.as_str()),
        )
        .map_err(|_| invalid())?;
        let pinned = row.state == State::Claimed
            && row.owner.as_deref() == Some(self.holder.as_str())
            && row.assignment_revision == Some(self.claim_revision);
        if !pinned || checkpoint.commits != self.commits || checkpoint.paths != self.paths {
            return Err(invalid());
        }
        Ok(checkpoint)
    }

    /// The checkpoint as a node board's row sends it: the holder is named with this node, and no reachability check is attached (only the
    /// target's machine writes one, at a transfer).
    pub(super) fn public(&self, writer: &str) -> agora_protocol::v1::TaskCheckpoint {
        agora_protocol::v1::TaskCheckpoint {
            summary: self.summary.clone(),
            commits: self.commits.clone(),
            branch: self.branch.clone(),
            paths: self.paths.clone(),
            claim_revision: self.claim_revision,
            written_at_ms: self.written_at_ms,
            holder_agent_id: format!("{writer}/{}", self.holder),
            leases_released: self.leases_released,
            check: None,
        }
    }
}

/// What the holder asks to record, as its call carried it.
pub(in crate::mesh_server) struct CheckpointWrite<'a> {
    pub(in crate::mesh_server) project: &'a str,
    pub(in crate::mesh_server) task: &'a str,
    pub(in crate::mesh_server) holder: &'a AgentId,
    pub(in crate::mesh_server) summary: &'a str,
    pub(in crate::mesh_server) commits: &'a [String],
    pub(in crate::mesh_server) branch: &'a str,
    pub(in crate::mesh_server) paths: &'a [String],
    pub(in crate::mesh_server) now_ms: u64,
}

impl LocalBoards {
    /// Records the holder's checkpoint on a task of this board, written durably before it counts. The caller must hold the task now
    /// (claimed, by this agent, at the row's claim revision, which the writer stamps); a checkpoint replaces the holder's last one. The
    /// answer is the claim revision it is pinned to.
    pub(in crate::mesh_server) fn write_checkpoint(
        &mut self,
        mesh: &Mutex<Mesh>,
        write: &CheckpointWrite<'_>,
    ) -> Result<u64, Error> {
        let project = write.project;
        if !self.projects.contains(project) || !self.project_writable(project) || self.failed {
            return Err(super::super::board_unavailable(project));
        }
        let not_yours = || Error::new(ErrorCode::TaskNotOwner).with("task_id", write.task);
        let row = self
            .committed_rows
            .get(write.task)
            .filter(|row| row.project == project)
            .ok_or_else(|| Error::new(ErrorCode::TaskNotFound).with("task_id", write.task))?;
        if row.state != State::Claimed || row.owner.as_deref() != Some(write.holder.as_str()) {
            return Err(not_yours());
        }
        // agora-ac N1: each checkpoint rewrites the board durably; a holder writes at most one per task a second. A clock that went
        // back (the last one written "later" than now) allows the write instead of refusing it until the clock catches up.
        if row.checkpoint.as_ref().is_some_and(|c| {
            write.now_ms >= c.written_at_ms
                && write.now_ms - c.written_at_ms < MIN_CHECKPOINT_INTERVAL_MS
        }) {
            return Err(Error::new(ErrorCode::MeshRateLimited));
        }
        // A claim this board took before claim revisions were kept has none to pin a checkpoint to: claim it again.
        let revision = row.assignment_revision.ok_or_else(|| {
            Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "claim_revision")
        })?;
        let checkpoint = TaskCheckpoint::new(
            write.summary,
            write.commits,
            write.branch,
            write.paths,
            revision,
            write.now_ms,
            write.holder.clone(),
        )
        .map_err(|e| Error::new(ErrorCode::ProtocolInvalidMessage).with("field", e.field()))?;
        let (next, leases_released) = {
            let mesh = mesh.lock().unwrap_or_else(|e| e.into_inner());
            let released = !mesh
                .live_leases(project, write.now_ms)
                .iter()
                .any(|(_, holder, _)| holder == write.holder);
            (mesh.next_id(), released)
        };
        let stored = StoredCheckpoint::from_checkpoint(checkpoint, leases_released);
        let mut rows: Vec<Row> = self.committed_rows.values().cloned().collect();
        for row in &mut rows {
            if row.id == write.task {
                row.checkpoint = Some(stored.clone());
            }
        }
        self.commit_rows(next, rows)
            .map_err(|_| super::super::board_unavailable(project))?;
        self.dirty_rows.insert(write.task.to_owned());
        Ok(revision)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::Path;

    use agora_mesh::broker::{AgentInfo, Limits};
    use agora_protocol::v1::local_task_board_changed::Task;
    use agora_protocol::v1::{event::Body, LocalTaskBoardRow};

    use super::super::{AnchorEdit, FILE};
    use super::*;

    /// A test's folder, removed when the test ends (before, every run left an lbc-* folder in the temp folder). Bind it before what is
    /// started or opened in it, so that has ended by then.
    struct Tmp(std::path::PathBuf);

    impl std::ops::Deref for Tmp {
        type Target = std::path::PathBuf;
        fn deref(&self) -> &std::path::PathBuf {
            &self.0
        }
    }

    impl AsRef<std::path::Path> for Tmp {
        fn as_ref(&self) -> &std::path::Path {
            &self.0
        }
    }

    impl AsRef<std::ffi::OsStr> for Tmp {
        fn as_ref(&self) -> &std::ffi::OsStr {
            self.0.as_os_str()
        }
    }

    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn fresh_dir(name: &str) -> Tmp {
        let dir = std::env::temp_dir().join(format!("lbc-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir(&dir).unwrap();
        Tmp(dir)
    }

    fn open(dir: &Path) -> io::Result<(LocalBoards, Mutex<Mesh>)> {
        let mut mesh = Mesh::new(Limits::default());
        let projects: BTreeSet<String> = ["p".into()].into();
        let board = LocalBoards::open_with(dir, "n", &projects, &mut mesh, true)?.unwrap();
        for agent in ["a", "b"] {
            mesh.register(AgentInfo {
                id: AgentId::new(agent),
                kind: "codex".into(),
                node: "n".into(),
                project: "p".into(),
                label: agent.into(),
                worktree: String::new(),
                state: "idle".into(),
            });
        }
        Ok((board, Mutex::new(mesh)))
    }

    /// Creates a task and has `owner` claim it, as a node claims for an agent (the claim revision is stamped).
    fn claimed(board: &mut LocalBoards, mesh: &Mutex<Mesh>, owner: &AgentId) -> String {
        let id = board
            .mutate(mesh, "p", |m| {
                m.task_create(owner, "work", "", &[])
                    .map_err(|e| e.to_error(&m.limits()))
            })
            .unwrap();
        claim(board, mesh, owner, id.as_str());
        id.as_str().to_owned()
    }

    fn claim(board: &mut LocalBoards, mesh: &Mutex<Mesh>, owner: &AgentId, task: &str) {
        let edit = AnchorEdit::Assign {
            task: task.to_owned(),
            owner: owner.clone(),
            anchor: None,
        };
        board
            .mutate_with_anchor(mesh, "p", Some(&edit), |m| {
                m.task_claim(owner, task)
                    .map_err(|e| e.to_error(&m.limits()))
            })
            .unwrap();
    }

    fn commit() -> String {
        "ab".repeat(20)
    }

    fn write<'a>(task: &'a str, holder: &'a AgentId, commits: &'a [String]) -> CheckpointWrite<'a> {
        CheckpointWrite {
            project: "p",
            task,
            holder,
            summary: "parser done; tests left",
            commits,
            branch: "feature/parser",
            paths: &[],
            now_ms: 7,
        }
    }

    fn rows(board: &mut LocalBoards) -> Vec<LocalTaskBoardRow> {
        board
            .take_public_events(true)
            .into_iter()
            .filter_map(|body| match body {
                Body::LocalTaskBoardChanged(c) => match c.task {
                    Some(Task::Upsert(row)) => Some(row),
                    _ => None,
                },
                _ => None,
            })
            .collect()
    }

    fn version(dir: &Path) -> serde_json::Value {
        let stored: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join(FILE)).unwrap()).unwrap();
        stored["version"].clone()
    }

    /// t-3205 S3: only the holder writes a checkpoint, pinned to its claim revision; it is written at version 4 and read back after a
    /// restart, and sent with the row (holder named with this node, no check attached).
    #[test]
    fn a_checkpoint_is_the_holders_at_its_claim_and_survives_a_restart() {
        let dir = fresh_dir("holder");
        let (mut board, mesh) = open(&dir).unwrap();
        let (a, b) = (AgentId::new("a"), AgentId::new("b"));
        let task = claimed(&mut board, &mesh, &a);
        let commits = [commit()];
        let before = std::fs::read(dir.join(FILE)).unwrap();
        let refused = board
            .write_checkpoint(&mesh, &write(&task, &b, &commits))
            .unwrap_err();
        assert_eq!(refused.code, ErrorCode::TaskNotOwner);
        // Out of bounds: refused as a whole, naming the field, and nothing is written.
        let short = ["abc".to_owned()];
        let refused = board
            .write_checkpoint(&mesh, &write(&task, &a, &short))
            .unwrap_err();
        assert_eq!(
            (refused.code, refused.params.get("field")),
            (
                ErrorCode::ProtocolInvalidMessage,
                Some(&agora_protocol::ParamValue::Str("commits".into()))
            )
        );
        assert_eq!(std::fs::read(dir.join(FILE)).unwrap(), before);
        let revision = board
            .write_checkpoint(&mesh, &write(&task, &a, &commits))
            .unwrap();
        assert!(revision > 0);
        assert_eq!(version(&dir), 4);
        // At most one a second per task (agora-ac N1); a later one replaces it.
        let refused = board
            .write_checkpoint(&mesh, &write(&task, &a, &commits))
            .unwrap_err();
        assert_eq!(refused.code, ErrorCode::MeshRateLimited);
        let later = CheckpointWrite {
            summary: "parser and tests done",
            paths: &["src/z.rs".into(), "src/a.rs".into()],
            now_ms: 1_007,
            ..write(&task, &a, &commits)
        };
        board.write_checkpoint(&mesh, &later).unwrap();
        let row = rows(&mut board)
            .into_iter()
            .find(|r| r.task_id == task)
            .unwrap();
        let sent = row.checkpoint.unwrap();
        assert_eq!(
            (
                sent.holder_agent_id.as_str(),
                sent.claim_revision,
                sent.commits.clone(),
                sent.branch.as_str()
            ),
            ("n/a", revision, commits.to_vec(), "feature/parser")
        );
        assert_eq!(sent.summary, later.summary);
        assert_eq!(sent.paths, ["src/z.rs", "src/a.rs"]);
        assert_eq!(sent.written_at_ms, later.now_ms);
        assert!(sent.leases_released && sent.check.is_none());
        drop((board, mesh));
        let (mut board, _mesh) = open(&dir).unwrap();
        let row = rows(&mut board)
            .into_iter()
            .find(|r| r.task_id == task)
            .unwrap();
        assert_eq!(row.checkpoint, Some(sent));
    }

    #[test]
    fn checkpoint_throttling_is_per_task_and_survives_reopening_the_board() {
        let dir = fresh_dir("interval");
        let (mut board, mesh) = open(&dir).unwrap();
        let a = AgentId::new("a");
        let first = claimed(&mut board, &mesh, &a);
        let other = claimed(&mut board, &mesh, &a);
        let commits = [commit()];
        let initial = write(&first, &a, &commits);
        let revision = board.write_checkpoint(&mesh, &initial).unwrap();
        board
            .write_checkpoint(&mesh, &write(&other, &a, &commits))
            .unwrap();
        drop((board, mesh));

        let (mut board, mesh) = open(&dir).unwrap();
        let before = std::fs::read(dir.join(FILE)).unwrap();
        let mut next = CheckpointWrite {
            summary: "updated parser",
            now_ms: initial.now_ms + 999,
            ..write(&first, &a, &commits)
        };
        let refused = board.write_checkpoint(&mesh, &next).unwrap_err();
        assert_eq!(refused.code, ErrorCode::MeshRateLimited);
        assert_eq!(std::fs::read(dir.join(FILE)).unwrap(), before);
        let snapshot = rows(&mut board);
        for id in [&first, &other] {
            let row = snapshot.iter().find(|r| &r.task_id == id).unwrap();
            let saved = row.checkpoint.as_ref().unwrap();
            assert_eq!(saved.summary, initial.summary);
            assert_eq!(saved.written_at_ms, initial.now_ms);
        }
        // The rejected attempt must not start another interval.
        next.now_ms += 1;
        assert_eq!(board.write_checkpoint(&mesh, &next).unwrap(), revision);
    }

    #[test]
    fn a_clock_rollback_starts_a_new_checkpoint_interval() {
        let dir = fresh_dir("rollback");
        let (mut board, mesh) = open(&dir).unwrap();
        let a = AgentId::new("a");
        let task = claimed(&mut board, &mesh, &a);
        let commits = [commit()];
        let mut request = write(&task, &a, &commits);
        request.now_ms = 10_000;
        let revision = board.write_checkpoint(&mesh, &request).unwrap();
        request.now_ms = 9_999;
        request.summary = "after rollback";
        assert_eq!(board.write_checkpoint(&mesh, &request).unwrap(), revision);
        let saved = rows(&mut board).pop().unwrap().checkpoint.unwrap();
        assert_eq!(saved.written_at_ms, request.now_ms);
        assert_eq!(saved.summary, request.summary);
        request.now_ms = 10_998;
        let refused = board.write_checkpoint(&mesh, &request).unwrap_err();
        assert_eq!(refused.code, ErrorCode::MeshRateLimited);
        request.now_ms = 10_999;
        assert_eq!(board.write_checkpoint(&mesh, &request).unwrap(), revision);
    }

    /// t-3205 S3: a checkpoint is pinned to its claim. Released and claimed by another agent, the task has none, the store goes back to
    /// its version, and the old holder may not write one.
    #[test]
    fn a_change_of_claim_drops_the_checkpoint() {
        let dir = fresh_dir("drop");
        let (mut board, mesh) = open(&dir).unwrap();
        let (a, b) = (AgentId::new("a"), AgentId::new("b"));
        let task = claimed(&mut board, &mesh, &a);
        let commits = [commit()];
        board
            .write_checkpoint(&mesh, &write(&task, &a, &commits))
            .unwrap();
        board
            .mutate(&mesh, "p", |m| {
                m.task_release(&a, &task);
                Ok(())
            })
            .unwrap();
        claim(&mut board, &mesh, &b, &task);
        let row = rows(&mut board)
            .into_iter()
            .find(|r| r.task_id == task)
            .unwrap();
        assert!(row.checkpoint.is_none());
        assert_eq!(version(&dir), 2);
        let refused = board
            .write_checkpoint(&mesh, &write(&task, &a, &commits))
            .unwrap_err();
        assert_eq!(refused.code, ErrorCode::TaskNotOwner);
    }

    #[test]
    fn a_former_holders_rejected_write_leaves_the_new_checkpoint_untouched() {
        let dir = fresh_dir("former-holder");
        let (mut board, mesh) = open(&dir).unwrap();
        let (a, b) = (AgentId::new("a"), AgentId::new("b"));
        let task = claimed(&mut board, &mesh, &a);
        let commits = [commit()];
        let mut stale = write(&task, &a, &commits);
        let old_revision = board.write_checkpoint(&mesh, &stale).unwrap();
        board
            .mutate(&mesh, "p", |m| {
                assert!(m.task_release(&a, &task));
                Ok(())
            })
            .unwrap();
        claim(&mut board, &mesh, &b, &task);
        let current = CheckpointWrite {
            summary: "new holder's work",
            ..write(&task, &b, &commits)
        };
        let revision = board.write_checkpoint(&mesh, &current).unwrap();
        assert_ne!(revision, old_revision);
        let saved = rows(&mut board);
        let row = saved.iter().find(|r| r.task_id == task).unwrap();
        let checkpoint = row.checkpoint.as_ref().unwrap();
        assert_eq!(checkpoint.holder_agent_id, "n/b");
        assert_eq!(checkpoint.claim_revision, revision);
        assert_eq!(checkpoint.summary, current.summary);
        let disk = std::fs::read(dir.join(FILE)).unwrap();

        // Ownership is checked both inside the new holder's rate limit and after it ends.
        for delay in [0, 1_000] {
            stale.now_ms = current.now_ms + delay;
            let refused = board.write_checkpoint(&mesh, &stale).unwrap_err();
            assert_eq!(refused.code, ErrorCode::TaskNotOwner);
            assert_eq!(
                refused.params.get("task_id"),
                Some(&agora_protocol::ParamValue::Str(task.clone()))
            );
            assert!(board.take_public_events(false).is_empty());
            assert_eq!(rows(&mut board), saved);
            assert_eq!(std::fs::read(dir.join(FILE)).unwrap(), disk);
        }
        drop((board, mesh));
        let (mut board, _mesh) = open(&dir).unwrap();
        assert_eq!(rows(&mut board), saved);
    }

    /// t-3205 S3: a holder that still holds a lease in the project writes a checkpoint that says so.
    #[test]
    fn a_checkpoint_says_whether_the_holder_still_holds_leases() {
        let dir = fresh_dir("leases");
        let (mut board, mesh) = open(&dir).unwrap();
        let a = AgentId::new("a");
        let task = claimed(&mut board, &mesh, &a);
        mesh.lock()
            .unwrap()
            .lease_acquire(&a, &["src/parser.rs".to_owned()], 60_000, 7)
            .unwrap();
        let commits = [commit()];
        board
            .write_checkpoint(&mesh, &write(&task, &a, &commits))
            .unwrap();
        let row = rows(&mut board)
            .into_iter()
            .find(|r| r.task_id == task)
            .unwrap();
        assert!(!row.checkpoint.unwrap().leases_released);
    }

    #[test]
    fn checkpoints_keep_the_holders_lease_state_at_the_instant_of_each_write() {
        let dir = fresh_dir("lease-expiry");
        let (mut board, mesh) = open(&dir).unwrap();
        let (a, b) = (AgentId::new("a"), AgentId::new("b"));
        // Separate tasks let us write one millisecond apart without hitting the per-task limit.
        let before = claimed(&mut board, &mesh, &a);
        let at_expiry = claimed(&mut board, &mesh, &a);
        let paths = ["src/parser.rs".to_owned()];
        {
            let mut m = mesh.lock().unwrap();
            m.lease_acquire(&a, &["src/other.rs".into()], 1_000, 7)
                .unwrap();
            m.lease_acquire(&b, &paths, 2_000, 7).unwrap();
        }
        let commits = [commit()];
        for (task, now_ms) in [(&before, 1_006), (&at_expiry, 1_007)] {
            let request = CheckpointWrite {
                paths: &paths,
                now_ms,
                ..write(task, &a, &commits)
            };
            board.write_checkpoint(&mesh, &request).unwrap();
        }
        // Any lease held by a counts, even outside the listed paths. A lease held by b does not.
        let check = |board: &mut LocalBoards| {
            let snapshot = rows(board);
            for (task, released) in [(&before, false), (&at_expiry, true)] {
                let row = snapshot.iter().find(|r| &r.task_id == task).unwrap();
                assert_eq!(
                    row.checkpoint.as_ref().unwrap().leases_released,
                    released,
                    "{task}"
                );
            }
        };
        check(&mut board);
        drop((board, mesh));
        let (mut board, _mesh) = open(&dir).unwrap();
        check(&mut board);
    }

    /// t-3205 S3 (agora-ac F1): a stored checkpoint this release would not have written (here another claim revision, as a bound
    /// narrowed later would be) is dropped, and the board opens with every task and claim as they were; the store is written again
    /// without it. A checkpoint is advisory: it never takes the board down.
    #[test]
    fn a_stored_checkpoint_off_its_claim_is_dropped_and_the_board_opens() {
        let dir = fresh_dir("pinned");
        let (mut board, mesh) = open(&dir).unwrap();
        let a = AgentId::new("a");
        let task = claimed(&mut board, &mesh, &a);
        let commits = [commit()];
        let revision = board
            .write_checkpoint(&mesh, &write(&task, &a, &commits))
            .unwrap();
        drop((board, mesh));
        let file = dir.join(FILE);
        let mut stored: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        let tasks = stored["tasks"].as_array_mut().unwrap();
        let row = tasks.iter_mut().find(|r| r["id"] == task.as_str()).unwrap();
        row["checkpoint"]["claim_revision"] = serde_json::json!(revision + 1);
        std::fs::write(&file, serde_json::to_vec(&stored).unwrap()).unwrap();
        let (mut board, mesh) = open(&dir).unwrap();
        let row = rows(&mut board)
            .into_iter()
            .find(|r| r.task_id == task)
            .unwrap();
        assert_eq!(
            (row.claimed_by_agent_id.as_str(), row.checkpoint),
            ("n/a", None)
        );
        assert_eq!(version(&dir), 2, "written again without it");
        // The holder writes a new one at its claim.
        assert_eq!(
            board
                .write_checkpoint(&mesh, &write(&task, &a, &commits))
                .unwrap(),
            revision
        );
    }

    #[test]
    fn reopening_drops_only_the_invalid_checkpoint_and_persists_the_repair() {
        let dir = fresh_dir("mixed");
        let (mut board, mesh) = open(&dir).unwrap();
        let (a, b) = (AgentId::new("a"), AgentId::new("b"));
        let first = claimed(&mut board, &mesh, &a);
        let other = claimed(&mut board, &mesh, &b);
        let commits = [commit()];
        let revision = board
            .write_checkpoint(&mesh, &write(&first, &a, &commits))
            .unwrap();
        let valid = CheckpointWrite {
            summary: "keep this checkpoint",
            paths: &["src/lib.rs".into()],
            ..write(&other, &b, &commits)
        };
        board.write_checkpoint(&mesh, &valid).unwrap();
        let snapshot = rows(&mut board);
        let expected = snapshot.iter().find(|r| r.task_id == other).unwrap();
        assert!(expected.checkpoint.is_some());
        drop((board, mesh));

        let file = dir.join(FILE);
        let original: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        // The writer deduplicates commits and paths. Stored lists must already be in that form.
        for (field, value) in [
            ("holder", serde_json::json!("b")),
            ("commits", serde_json::json!([commit(), commit()])),
            ("paths", serde_json::json!(["src/a.rs", "src/a.rs"])),
        ] {
            let mut stored = original.clone();
            let tasks = stored["tasks"].as_array_mut().unwrap();
            let row = tasks
                .iter_mut()
                .find(|r| r["id"] == first.as_str())
                .unwrap();
            row["checkpoint"][field] = value;
            std::fs::write(&file, serde_json::to_vec(&stored).unwrap()).unwrap();

            for _ in 0..2 {
                let (mut board, _mesh) = open(&dir).unwrap();
                let current = rows(&mut board);
                assert_eq!(current.len(), 2, "{field}");
                let repaired = current.iter().find(|r| r.task_id == first).unwrap();
                assert_eq!(repaired.claimed_by_agent_id, "n/a", "{field}");
                assert_eq!(repaired.claim_revision, revision, "{field}");
                assert!(repaired.checkpoint.is_none(), "{field}");
                let kept = current.iter().find(|r| r.task_id == other).unwrap();
                assert_eq!(kept, expected, "{field}");
                let disk: serde_json::Value =
                    serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
                let saved = disk["tasks"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|r| r["id"] == first.as_str())
                    .unwrap();
                assert!(saved.get("checkpoint").is_none(), "{field}");
            }
        }
    }
}
