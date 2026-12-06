//! ADR-0156 slice 3 (t-3205 S5): a card on this node's own board handed on at its holder's checkpoint, as one store commit.
#![allow(clippy::unwrap_used, clippy::expect_used)]
use super::server::TransferDone;
use super::*;
use agora_core::task_transfer::TaskCheckpoint;
use agora_protocol::{Error, ErrorCode};

const COMMIT: &str = "abababababababababababababababababababab";

struct Board {
    server: MeshServer,
    dir: PathBuf,
    task: String,
}

impl Drop for Board {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn agent(id: &str) -> AgentInfo {
    AgentInfo {
        id: AgentId::new(id),
        node: "n".into(),
        project: "p".into(),
        kind: "fixture".into(),
        label: id.into(),
        worktree: String::new(),
        state: "idle".into(),
    }
}

fn identity(agent: &str, first: u8) -> agora_core::team::AgentIdentity {
    agora_core::team::AgentIdentity {
        node: agora_core::NodeId::new("n"),
        agent: AgentId::new(agent),
        first_run: agora_core::RunId::new([first; 16]),
    }
}

/// Project `p` on this node's own board (Review on), agents a, b and c, and a card `a` holds (claimed as a node claims for an agent).
fn board(tag: &str) -> Board {
    let dir = std::env::temp_dir().join(format!("xfer-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let server = MeshServer::new(&dir.join("m"), Limits::default()).unwrap();
    server.open_local_boards(&dir, "n", &["p".to_owned()].into());
    for id in ["a", "b", "c"] {
        server.mesh.lock().unwrap().register(agent(id));
    }
    let a = AgentId::new("a");
    let task = {
        let mut boards = server.local_boards.lock().unwrap();
        boards
            .as_mut()
            .unwrap()
            .mutate(&server.mesh, "p", |m| {
                m.task_create(&a, "parser", "write the parser", &[])
                    .map_err(|e| e.to_error(&m.limits()))
            })
            .unwrap()
    };
    server
        .dispatch_claim_bound("p", &a, task.as_str(), "n")
        .unwrap();
    Board {
        server,
        dir,
        task: task.as_str().to_owned(),
    }
}

impl Board {
    fn revision(&self) -> u64 {
        let boards = self.server.local_boards.lock().unwrap();
        boards
            .as_ref()
            .unwrap()
            .transfer_view("p", &self.task)
            .unwrap()
            .claim_revision
            .unwrap()
    }

    fn checkpoint(&self, now_ms: u64) {
        let mut boards = self.server.local_boards.lock().unwrap();
        boards
            .as_mut()
            .unwrap()
            .write_checkpoint(
                &self.server.mesh,
                &local_board::CheckpointWrite {
                    project: "p",
                    task: &self.task,
                    holder: &AgentId::new("a"),
                    summary: "parser written; tests left",
                    commits: &[COMMIT.to_owned()],
                    branch: "feature/parser",
                    paths: &["src/parser.rs".to_owned()],
                    now_ms,
                },
            )
            .unwrap();
    }

    fn owner(&self) -> Option<AgentId> {
        let m = self.server.mesh.lock().unwrap();
        m.export_tasks()
            .1
            .into_iter()
            .find(|t| t.id.as_str() == self.task)
            .and_then(|t| t.owner)
    }

    fn transfer(
        &self,
        id: u8,
        revision: u64,
        target: &AgentId,
        run: u8,
        reach: Result<(), Error>,
    ) -> Result<TransferDone, Error> {
        let bound = BoundTransfer {
            project: "p",
            task: &self.task,
            id: [id; 16],
            claim_revision: revision,
            target,
            target_identity: identity(target.as_str(), 2),
            target_run: agora_core::RunId::new([run; 16]),
            by: "owner".into(),
            for_owner: String::new(),
            now_ms: 10,
            same_checkout: false,
        };
        self.server.transfer_bound(&bound, |c: &TaskCheckpoint| {
            assert_eq!(c.commits, vec![COMMIT.to_owned()]);
            reach
        })
    }
}

/// t-3205 S5: without a checkpoint, at a stale revision, while the holder holds a lease, or with refs the target lacks, nothing moves;
/// then the transfer moves the claim to the target in one commit, with the checkpoint in the prompt's own block and the record kept.
#[test]
fn a_transfer_moves_the_claim_only_with_a_current_checkpoint_no_lease_and_the_refs_present() {
    let b = board("moves");
    let (holder, target) = (AgentId::new("a"), AgentId::new("b"));
    let revision = b.revision();
    let code = |r: Result<TransferDone, Error>| r.err().map(|e| e.code);
    assert_eq!(
        code(b.transfer(1, revision, &target, 0xb1, Ok(()))),
        Some(ErrorCode::TaskCheckpointMissing)
    );
    b.checkpoint(5);
    assert_eq!(
        code(b.transfer(1, revision + 1, &target, 0xb1, Ok(()))),
        Some(ErrorCode::ProtocolInvalidMessage)
    );
    let lease = b
        .server
        .mesh
        .lock()
        .unwrap()
        .lease_acquire(&holder, &["src/parser.rs".to_owned()], 60_000, 1)
        .unwrap();
    assert_eq!(
        code(b.transfer(1, revision, &target, 0xb1, Ok(()))),
        Some(ErrorCode::TaskLeasesHeld)
    );
    b.server
        .mesh
        .lock()
        .unwrap()
        .lease_release(&holder, &lease, 2)
        .unwrap();
    let unreachable = Error::new(ErrorCode::TaskCheckpointUnreachable).with("missing", COMMIT);
    assert_eq!(
        code(b.transfer(1, revision, &target, 0xb1, Err(unreachable))),
        Some(ErrorCode::TaskCheckpointUnreachable)
    );
    assert_eq!(b.owner(), Some(holder.clone()), "nothing moved");
    assert_eq!(
        code(b.transfer(1, revision, &holder, 0xa1, Ok(()))),
        Some(ErrorCode::MeshRecipientUnknown),
        "not to its own holder"
    );

    let done = b.transfer(1, revision, &target, 0xb1, Ok(())).unwrap();
    assert!(!done.replayed && done.claim_revision > revision);
    assert_eq!(done.holder, Some(holder.clone()));
    assert_eq!(b.owner(), Some(target.clone()));
    assert_eq!(b.revision(), done.claim_revision);
    let (task_block, rest) = done.prompt.split_once("untrusted-checkpoint").unwrap();
    assert!(task_block.contains("write the parser") && task_block.contains("handed on to you"));
    assert!(rest.contains("parser written; tests left") && rest.contains(COMMIT));
    // The checkpoint was the holder's: it goes with its claim. The record says who moved it, from whom and to whom.
    let mut boards = b.server.local_boards.lock().unwrap();
    let boards = boards.as_mut().unwrap();
    assert!(boards
        .transfer_view("p", &b.task)
        .unwrap()
        .checkpoint
        .is_none());
    let row = boards
        .take_public_events(true)
        .into_iter()
        .find_map(|body| match body {
            Body::LocalTaskBoardChanged(c) => match c.task {
                Some(agora_protocol::v1::local_task_board_changed::Task::Upsert(row))
                    if row.task_id == b.task =>
                {
                    Some(row)
                }
                _ => None,
            },
            _ => None,
        })
        .unwrap();
    let record = row.last_transfer.unwrap();
    assert_eq!(
        (
            record.by.as_str(),
            record.from_agent_id.as_str(),
            record.to_agent_id.as_str(),
            record.claim_revision
        ),
        ("owner", "n/a", "n/b", done.claim_revision)
    );
    assert!(row.checkpoint.is_none());
}

/// t-3205 S5: the same transfer id with the same request replays the first result, even after the card moved on; with another request
/// it is refused; the old holder no longer holds the task.
#[test]
fn a_transfer_id_replays_its_first_result_and_refuses_other_content() {
    let b = board("replay");
    let (holder, target) = (AgentId::new("a"), AgentId::new("b"));
    let revision = b.revision();
    b.checkpoint(5);
    let first = b.transfer(7, revision, &target, 0xb1, Ok(())).unwrap();
    let again = b.transfer(7, revision, &target, 0xb1, Ok(())).unwrap();
    assert!(again.replayed);
    assert_eq!(again.claim_revision, first.claim_revision);
    assert_eq!(
        b.transfer(7, revision, &target, 0xb2, Ok(()))
            .err()
            .map(|e| e.code),
        Some(ErrorCode::TaskTransferReused)
    );
    assert_eq!(b.owner(), Some(target.clone()));
    // The old holder's claim ended with the transfer: it may not complete or give back the task.
    let mut m = b.server.mesh.lock().unwrap();
    assert!(m.task_complete(&holder, &b.task, "done").is_err());
    assert!(!m.task_release(&holder, &b.task));
    drop(m);
    // A receipt outlives a restart.
    let dir = b.dir.clone();
    let task = b.task.clone();
    drop(b.server.local_boards.lock().unwrap().take());
    let mut fresh = Mesh::new(Limits::default());
    let reopened = local_board::LocalBoards::open(&dir, "n", &["p".to_owned()].into(), &mut fresh)
        .unwrap()
        .unwrap();
    let view = reopened.transfer_view("p", &task).unwrap();
    let request = agora_core::task_transfer::TransferRequest {
        task_id: task.clone(),
        claim_revision: revision,
        target: identity("b", 2),
        target_run: agora_core::RunId::new([0xb1; 16]),
    };
    assert_eq!(
        view.receipts.lookup(&[7; 16], &request),
        agora_core::task_transfer::Receipt::Replay(agora_core::task_transfer::TransferOutcome {
            claim_revision: first.claim_revision
        })
    );
}

/// t-3205 S5: a prompt that cannot be delivered after the claim moved gives the task back to the board, as any dispatch's does: the card
/// is open with no anchor (the holder's take-next anchor is not restored, agora-ac F2), the checkpoint went with the holder's claim and
/// the record of the transfer stays; its receipt is dropped, so a retry is refused at the claim revision instead of replaying a move the
/// board no longer holds (agora-ac F1).
#[test]
fn a_transfer_whose_prompt_is_not_delivered_leaves_the_task_open_with_its_record() {
    let b = board("given-back");
    let target = AgentId::new("b");
    let revision = b.revision();
    b.checkpoint(5);
    let done = b.transfer(3, revision, &target, 0xb1, Ok(())).unwrap();
    assert_eq!(done.anchor.as_ref().map(|a| a.previous.clone()), Some(None));
    b.server.give_back(&crate::task_dispatch::Given {
        agent: target.clone(),
        task_id: b.task.clone(),
        shared: false,
        anchor: done.anchor.clone(),
        leader: None,
    });
    assert_eq!(b.owner(), None, "open again");
    let again = b.transfer(3, revision, &target, 0xb1, Ok(()));
    assert_eq!(
        again
            .err()
            .map(|e| (e.code, e.params.get("field").cloned())),
        Some((
            ErrorCode::ProtocolInvalidMessage,
            Some(agora_protocol::ParamValue::Str("claim_revision".into()))
        ))
    );
    let mut boards = b.server.local_boards.lock().unwrap();
    let boards = boards.as_mut().unwrap();
    let view = boards.transfer_view("p", &b.task).unwrap();
    assert!(view.holder.is_none() && view.checkpoint.is_none());
    let request = agora_core::task_transfer::TransferRequest {
        task_id: b.task.clone(),
        claim_revision: revision,
        target: identity("b", 2),
        target_run: agora_core::RunId::new([0xb1; 16]),
    };
    assert_eq!(
        view.receipts.lookup(&[3; 16], &request),
        agora_core::task_transfer::Receipt::New
    );
    let record = boards
        .take_public_events(true)
        .into_iter()
        .filter_map(|body| match body {
            Body::LocalTaskBoardChanged(c) => match c.task {
                Some(agora_protocol::v1::local_task_board_changed::Task::Upsert(row))
                    if row.task_id == b.task =>
                {
                    Some(row)
                }
                _ => None,
            },
            _ => None,
        })
        .next_back()
        .and_then(|row| row.last_transfer)
        .unwrap();
    assert_eq!(record.claim_revision, done.claim_revision);
}

impl MeshServer {
    /// For the control tests: a card on project `p` of this node's own board that `holder` holds (claimed as a node claims) with a
    /// checkpoint written; returns its id and claim revision.
    pub(crate) fn checkpointed_card_for_test(&self, holder: &str) -> (String, u64) {
        let holder = AgentId::new(holder);
        let mut boards = self.local_boards.lock().unwrap();
        let boards_ = boards.as_mut().unwrap();
        let task = boards_
            .mutate(&self.mesh, "p", |m| {
                m.task_create(&holder, "parser", "write the parser", &[])
                    .map_err(|e| e.to_error(&m.limits()))
            })
            .unwrap();
        drop(boards);
        self.dispatch_claim_bound("p", &holder, task.as_str(), "n")
            .unwrap();
        let mut boards = self.local_boards.lock().unwrap();
        let boards = boards.as_mut().unwrap();
        boards
            .write_checkpoint(
                &self.mesh,
                &local_board::CheckpointWrite {
                    project: "p",
                    task: task.as_str(),
                    holder: &holder,
                    summary: "parser written; tests left",
                    commits: &[COMMIT.to_owned()],
                    branch: "",
                    paths: &[],
                    now_ms: 5,
                },
            )
            .unwrap();
        let revision = boards
            .transfer_view("p", task.as_str())
            .unwrap()
            .claim_revision
            .unwrap();
        (task.as_str().to_owned(), revision)
    }
}

impl MeshServer {
    /// For the control tests: card `task`'s holder and claim revision.
    pub(crate) fn transfer_preview_for_test(
        &self,
        project: &str,
        task: &str,
    ) -> (Option<AgentId>, u64) {
        let boards = self.local_boards.lock().unwrap();
        let view = boards
            .as_ref()
            .unwrap()
            .transfer_view(project, task)
            .unwrap();
        (view.holder, view.claim_revision.unwrap())
    }

    /// For the control tests: the owner's transfer of `task` on `p` to `agent` (first run `first`, run `run`), moved here; returns the
    /// claim revision the target got.
    pub(crate) fn transfer_for_test(
        &self,
        task: &str,
        revision: u64,
        id: [u8; 16],
        agent: &str,
        first: u8,
        run: [u8; 16],
    ) -> u64 {
        let target = AgentId::new(agent);
        let bound = BoundTransfer {
            project: "p",
            task,
            id,
            claim_revision: revision,
            target: &target,
            target_identity: identity(agent, first),
            target_run: agora_core::RunId::new(run),
            by: "owner".into(),
            for_owner: String::new(),
            now_ms: 10,
            same_checkout: false,
        };
        self.transfer_bound(&bound, |_| Ok(()))
            .unwrap()
            .claim_revision
    }
}
