//! ADR-0156 slice 3 (t-3205 S5, S6): a card on this node's own board handed on at its holder's checkpoint, as one store commit, and
//! taken back by the owner.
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

// Keep the bytes distinct so the disk round trip also checks their order.
fn transfer_id(id: u8) -> [u8; 16] {
    let mut bytes = *b"0123456789abcdef";
    bytes[0] = id;
    bytes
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
        self.checkpoint_for(&AgentId::new("a"), now_ms);
    }

    fn checkpoint_for(&self, holder: &AgentId, now_ms: u64) {
        let mut boards = self.server.local_boards.lock().unwrap();
        boards
            .as_mut()
            .unwrap()
            .write_checkpoint(
                &self.server.mesh,
                &local_board::CheckpointWrite {
                    project: "p",
                    task: &self.task,
                    holder,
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
        reach: Result<Option<String>, Error>,
    ) -> Result<TransferDone, Error> {
        let bound = BoundTransfer {
            project: "p",
            task: &self.task,
            id: transfer_id(id),
            claim_revision: revision,
            target,
            target_identity: identity(target.as_str(), 2),
            target_run: agora_core::RunId::new(transfer_id(run)),
            by: "owner".into(),
            for_owner: String::new(),
            now_ms: now_ms(),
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
        code(b.transfer(1, revision, &target, 0xb1, Ok(None))),
        Some(ErrorCode::TaskCheckpointMissing)
    );
    b.checkpoint(now_ms());
    assert_eq!(
        code(b.transfer(1, revision + 1, &target, 0xb1, Ok(None))),
        Some(ErrorCode::ProtocolInvalidMessage)
    );
    // The server also expires leases on a background thread using the wall clock.
    let lease = b
        .server
        .mesh
        .lock()
        .unwrap()
        .lease_acquire(&holder, &["src/parser.rs".to_owned()], 60_000, now_ms())
        .unwrap();
    assert_eq!(
        code(b.transfer(1, revision, &target, 0xb1, Ok(None))),
        Some(ErrorCode::TaskLeasesHeld)
    );
    b.server
        .mesh
        .lock()
        .unwrap()
        .lease_release(&holder, &lease, now_ms())
        .unwrap();
    let unreachable = Error::new(ErrorCode::TaskCheckpointUnreachable).with("missing", COMMIT);
    assert_eq!(
        code(b.transfer(1, revision, &target, 0xb1, Err(unreachable))),
        Some(ErrorCode::TaskCheckpointUnreachable)
    );
    assert_eq!(b.owner(), Some(holder.clone()), "nothing moved");
    assert_eq!(
        code(b.transfer(1, revision, &holder, 0xa1, Ok(None))),
        Some(ErrorCode::MeshRecipientUnknown),
        "not to its own holder"
    );

    let done = b.transfer(1, revision, &target, 0xb1, Ok(None)).unwrap();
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

/// t-3933: when the target's node fetched the checkpoint's branch into its private ref (the checkout has no branch of that name), the
/// prompt names that ref in Agora's own lines, outside the checkpoint's untrusted block; otherwise it names none.
#[test]
fn a_transfer_whose_branch_was_fetched_names_its_private_ref_outside_the_checkpoint() {
    let private = "refs/agora/checkpoint/742d31/branch";
    let b = board("fetched");
    let target = AgentId::new("b");
    b.checkpoint(5);
    let done = b
        .transfer(1, b.revision(), &target, 0xb1, Ok(Some(private.to_owned())))
        .unwrap();
    let (lines, block) = done.prompt.split_once("untrusted-checkpoint").unwrap();
    assert!(lines.contains(private), "{}", done.prompt);
    assert!(!block.contains(private), "{}", done.prompt);

    let other = board("not-fetched");
    other.checkpoint(5);
    let done = other
        .transfer(1, other.revision(), &target, 0xb1, Ok(None))
        .unwrap();
    assert!(
        !done.prompt.contains("refs/agora/checkpoint"),
        "{}",
        done.prompt
    );
}

/// t-3205 S5: the same transfer id with the same request replays the first result, even after the card moved on; with another request
/// it is refused; the old holder no longer holds the task.
#[test]
fn a_transfer_id_replays_its_first_result_and_refuses_other_content() {
    let b = board("replay");
    let (holder, target) = (AgentId::new("a"), AgentId::new("b"));
    let revision = b.revision();
    b.checkpoint(5);
    let first = b.transfer(7, revision, &target, 0xb1, Ok(None)).unwrap();
    let again = b.transfer(7, revision, &target, 0xb1, Ok(None)).unwrap();
    assert!(again.replayed);
    assert_eq!(again.claim_revision, first.claim_revision);
    assert_eq!(
        b.transfer(7, revision, &target, 0xb2, Ok(None))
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
    assert_eq!(view.holder, Some(target));
    assert_eq!(view.claim_revision, Some(first.claim_revision));
    assert!(view.checkpoint.is_none());
    let request = agora_core::task_transfer::TransferRequest {
        task_id: task.clone(),
        claim_revision: revision,
        target: identity("b", 2),
        target_run: agora_core::RunId::new(transfer_id(0xb1)),
    };
    assert_eq!(
        view.receipts.lookup(&transfer_id(7), &request),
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
    let done = b.transfer(3, revision, &target, 0xb1, Ok(None)).unwrap();
    assert_eq!(done.anchor.as_ref().map(|a| a.previous.clone()), Some(None));
    b.server.give_back(&crate::task_dispatch::Given {
        agent: target.clone(),
        task_id: b.task.clone(),
        shared: false,
        anchor: done.anchor.clone(),
        leader: None,
    });
    assert_eq!(b.owner(), None, "open again");
    let again = b.transfer(3, revision, &target, 0xb1, Ok(None));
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
        target_run: agora_core::RunId::new(transfer_id(0xb1)),
    };
    assert_eq!(
        view.receipts.lookup(&transfer_id(3), &request),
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

#[test]
fn giving_back_the_second_transfer_keeps_the_first_receipt_and_the_latest_history() {
    let b = board("second-back");
    let first_target = AgentId::new("b");
    let second_target = AgentId::new("c");
    let initial = b.revision();
    b.checkpoint(5);
    let first = b
        .transfer(3, initial, &first_target, 0xb1, Ok(None))
        .unwrap();
    b.checkpoint_for(&first_target, 1_005);
    let second = b
        .transfer(4, first.claim_revision, &second_target, 0xc1, Ok(None))
        .unwrap();
    let record = last_row(&b.server, &b.task).last_transfer.unwrap();
    assert_eq!(record.claim_revision, second.claim_revision);
    assert_eq!(record.from_agent_id, "n/b");
    assert_eq!(record.to_agent_id, "n/c");

    // Delivery to c failed. Only the receipt for that move must disappear.
    b.server.give_back(&crate::task_dispatch::Given {
        agent: second_target,
        task_id: b.task.clone(),
        shared: false,
        anchor: second.anchor,
        leader: None,
    });
    let expected = (
        transfer_id(3),
        agora_core::task_transfer::TransferRequest {
            task_id: b.task.clone(),
            claim_revision: initial,
            target: identity("b", 2),
            target_run: agora_core::RunId::new(transfer_id(0xb1)),
        },
        agora_core::task_transfer::TransferOutcome {
            claim_revision: first.claim_revision,
        },
    );
    let check = |server: &MeshServer| {
        let row = last_row(server, &b.task);
        assert!(row.claimed_by_agent_id.is_empty() && row.checkpoint.is_none());
        assert_eq!(row.claim_revision, 0);
        assert_eq!(row.last_transfer.as_ref(), Some(&record));
        let boards = server.local_boards.lock().unwrap();
        let view = boards
            .as_ref()
            .unwrap()
            .transfer_view("p", &b.task)
            .unwrap();
        assert_eq!(view.receipts.entries(), std::slice::from_ref(&expected));
    };
    check(&b.server);
    drop(b.server.local_boards.lock().unwrap().take());
    let fresh = MeshServer::new(&b.dir.join("m2"), Limits::default()).unwrap();
    fresh.open_local_boards(&b.dir, "n", &["p".to_owned()].into());
    check(&fresh);
}

#[test]
fn reopening_validates_transfer_history_and_the_receipt_list_independently() {
    let b = board("transfer-repair");
    let middle = AgentId::new("b");
    let target = AgentId::new("c");
    b.checkpoint(5);
    let first = b
        .transfer(3, b.revision(), &middle, 0xb1, Ok(None))
        .unwrap();
    b.checkpoint_for(&middle, 1_005);
    let second = b
        .transfer(4, first.claim_revision, &target, 0xc1, Ok(None))
        .unwrap();
    let receipts = {
        let boards = b.server.local_boards.lock().unwrap();
        let view = boards
            .as_ref()
            .unwrap()
            .transfer_view("p", &b.task)
            .unwrap();
        view.receipts.entries().to_vec()
    };
    assert_eq!(receipts.len(), 2);
    drop(b.server.local_boards.lock().unwrap().take());
    let file = b.dir.join("local-task-boards.json");
    let read =
        || -> serde_json::Value { serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap() };
    let original = read();
    let saved = &original["tasks"][0];
    assert_eq!(saved["id"], b.task);
    assert_eq!(saved["last_transfer"]["to"], "c");

    // A bad entry invalidates the entire receipt list, but not the history or the current claim.
    for bad in ["outcome", "target_run", "empty", "by", "from"] {
        let mut stored = original.clone();
        let row = &mut stored["tasks"][0];
        let bad_history = matches!(bad, "by" | "from");
        match bad {
            "outcome" => row["transfer_receipts"][0]["outcome"] = serde_json::json!(0),
            "target_run" => row["transfer_receipts"][1]["target_run"] = serde_json::json!("short"),
            "empty" => row["transfer_receipts"] = serde_json::json!([]),
            "by" => row["last_transfer"]["by"] = serde_json::json!("unknown"),
            "from" => row["last_transfer"]["from"] = serde_json::json!("c"),
            _ => unreachable!(),
        }
        std::fs::write(&file, serde_json::to_vec(&stored).unwrap()).unwrap();
        let mut mesh = Mesh::new(Limits::default());
        let reopened =
            local_board::LocalBoards::open(&b.dir, "n", &["p".to_owned()].into(), &mut mesh)
                .unwrap()
                .unwrap();
        let view = reopened.transfer_view("p", &b.task).unwrap();
        assert_eq!(view.holder.as_ref(), Some(&target), "{bad}");
        assert_eq!(view.claim_revision, Some(second.claim_revision), "{bad}");
        let repaired = &read()["tasks"][0];
        if bad_history {
            assert!(repaired.get("last_transfer").is_none(), "{bad}");
            assert_eq!(view.receipts.entries(), receipts.as_slice(), "{bad}");
            assert_eq!(
                repaired["transfer_receipts"], saved["transfer_receipts"],
                "{bad}"
            );
        } else {
            assert!(view.receipts.entries().is_empty(), "{bad}");
            assert!(repaired.get("transfer_receipts").is_none(), "{bad}");
            assert_eq!(repaired["last_transfer"], saved["last_transfer"], "{bad}");
        }
    }
}

#[test]
fn the_board_keeps_the_last_sixteen_receipts_but_rejects_an_oversized_stored_list() {
    use agora_core::task_transfer::{TransferOutcome, TransferRequest};

    let b = board("receipt-limit");
    let mut holder = AgentId::new("a");
    let mut target = AgentId::new("b");
    let file = b.dir.join("local-task-boards.json");
    let read =
        || -> serde_json::Value { serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap() };
    let mut expected = Vec::new();
    let mut oldest = None;
    // IDs are opaque. The oldest is neither the smallest nor the largest.
    for step in 1..=17u8 {
        let id = (step * 7) % 17 + 1;
        let revision = b.revision();
        b.checkpoint_for(&holder, 1_000 * u64::from(step));
        let run = id + 32;
        let done = b.transfer(id, revision, &target, run, Ok(None)).unwrap();
        expected.push((
            transfer_id(id),
            TransferRequest {
                task_id: b.task.clone(),
                claim_revision: revision,
                target: identity(target.as_str(), 2),
                target_run: agora_core::RunId::new(transfer_id(run)),
            },
            TransferOutcome {
                claim_revision: done.claim_revision,
            },
        ));
        std::mem::swap(&mut holder, &mut target);
        let boards = b.server.local_boards.lock().unwrap();
        let view = boards
            .as_ref()
            .unwrap()
            .transfer_view("p", &b.task)
            .unwrap();
        assert_eq!(
            view.receipts.entries(),
            &expected[expected.len().saturating_sub(16)..]
        );
        if expected.len() == 16 {
            let stored = read();
            let list = stored["tasks"][0]["transfer_receipts"].as_array().unwrap();
            assert_eq!(list.len(), 16);
            oldest = Some(list[0].clone());
        }
    }
    drop(b.server.local_boards.lock().unwrap().take());
    let mut stored = read();
    let list = stored["tasks"][0]["transfer_receipts"]
        .as_array_mut()
        .unwrap();
    assert_eq!(list.len(), 16);
    let open = || {
        let mut mesh = Mesh::new(Limits::default());
        let board =
            local_board::LocalBoards::open(&b.dir, "n", &["p".to_owned()].into(), &mut mesh)
                .unwrap()
                .unwrap();
        board.transfer_view("p", &b.task).unwrap()
    };
    let restored = open();
    assert_eq!(restored.receipts.entries(), &expected[1..]);
    assert_eq!(restored.claim_revision, Some(expected[16].2.claim_revision));

    // Add back the evicted receipt. A writer never stores 17, so this invalidates the list alone.
    list.insert(0, oldest.unwrap());
    std::fs::write(&file, serde_json::to_vec(&stored).unwrap()).unwrap();
    let repaired = open();
    assert!(repaired.receipts.entries().is_empty());
    assert_eq!(repaired.holder, Some(holder));
    assert_eq!(repaired.claim_revision, restored.claim_revision);
    let row = &read()["tasks"][0];
    assert!(row.get("transfer_receipts").is_none());
    assert_eq!(row["last_transfer"], stored["tasks"][0]["last_transfer"]);
}

/// The last public row of card `task` (the board's newest event for it).
fn last_row(server: &MeshServer, task: &str) -> agora_protocol::v1::LocalTaskBoardRow {
    let mut boards = server.local_boards.lock().unwrap();
    boards
        .as_mut()
        .unwrap()
        .take_public_events(true)
        .into_iter()
        .filter_map(|body| match body {
            Body::LocalTaskBoardChanged(c) => match c.task {
                Some(agora_protocol::v1::local_task_board_changed::Task::Upsert(row))
                    if row.task_id == task =>
                {
                    Some(row)
                }
                _ => None,
            },
            _ => None,
        })
        .next_back()
        .unwrap()
}

fn field(r: Result<AgentId, Error>) -> Option<(ErrorCode, String)> {
    r.err().map(|e| {
        let field = match e.params.get("field") {
            Some(agora_protocol::ParamValue::Str(f)) => f.clone(),
            _ => String::new(),
        };
        (e.code, field)
    })
}

/// t-3205 S6: the owner's Take back ends the holder's claim only at the card's claim revision, with or without a checkpoint; the card
/// is open with no anchor and no checkpoint, its last transfer and receipts stay, the old holder holds it no longer, and a retry or a
/// late give-back of the dispatch that gave it changes nothing.
#[test]
fn a_take_back_ends_the_claim_at_its_revision_only() {
    let b = board("take-back");
    let holder = AgentId::new("b");
    b.checkpoint(5);
    let given_at = b.revision();
    // t-3205 S6b: the public row says the claim's revision while the card is claimed, which a window's Take back and hand-on name.
    assert_eq!(last_row(&b.server, &b.task).claim_revision, given_at);
    let moved = b.transfer(6, given_at, &holder, 0xb1, Ok(None)).unwrap();
    let revision = b.revision();
    assert_eq!(revision, moved.claim_revision);
    assert_eq!(last_row(&b.server, &b.task).claim_revision, revision);
    let invalid = |f: &str| Some((ErrorCode::ProtocolInvalidMessage, f.to_owned()));
    assert_eq!(
        field(b.server.take_back_bound("p", &b.task, revision + 1)),
        invalid("claim_revision")
    );
    assert_eq!(
        field(b.server.take_back_bound("p", &b.task, 0)),
        invalid("claim_revision")
    );
    assert_eq!(
        b.server
            .take_back_bound("p", "t-999", revision)
            .err()
            .map(|e| e.code),
        Some(ErrorCode::TaskNotFound)
    );
    assert_eq!(b.owner(), Some(holder.clone()), "nothing moved");

    assert_eq!(
        b.server.take_back_bound("p", &b.task, revision).unwrap(),
        holder
    );
    assert_eq!(b.owner(), None, "open again");
    let row = last_row(&b.server, &b.task);
    assert!(row.claimed_by_agent_id.is_empty() && row.anchor.is_none() && row.checkpoint.is_none());
    assert_eq!(row.claim_revision, 0, "an open card has no claim revision");
    assert_eq!(
        row.last_transfer.map(|t| t.claim_revision),
        Some(moved.claim_revision),
        "the last transfer stays"
    );
    let mut m = b.server.mesh.lock().unwrap();
    assert!(m.task_complete(&holder, &b.task, "done").is_err());
    assert!(!m.task_release(&holder, &b.task));
    drop(m);
    assert_eq!(
        field(b.server.take_back_bound("p", &b.task, revision)),
        invalid("task_state"),
        "a retry finds the card open"
    );
    // The dispatch that gave the task to b gives it back late (its paste failed after all): b holds nothing, so nothing changes.
    b.server.give_back(&crate::task_dispatch::Given {
        agent: holder.clone(),
        task_id: b.task.clone(),
        shared: false,
        anchor: moved.anchor.clone(),
        leader: None,
    });
    assert_eq!(b.owner(), None);
    let boards = b.server.local_boards.lock().unwrap();
    let view = boards
        .as_ref()
        .unwrap()
        .transfer_view("p", &b.task)
        .unwrap();
    assert!(view.holder.is_none() && view.claim_revision.is_none());
    // The transfer stood until the owner took the task back: its receipt still answers a retry of it.
    let request = agora_core::task_transfer::TransferRequest {
        task_id: b.task.clone(),
        claim_revision: given_at,
        target: identity("b", 2),
        target_run: agora_core::RunId::new(transfer_id(0xb1)),
    };
    assert_eq!(
        view.receipts.lookup(&transfer_id(6), &request),
        agora_core::task_transfer::Receipt::Replay(agora_core::task_transfer::TransferOutcome {
            claim_revision: moved.claim_revision
        })
    );
}

/// t-17069: a card the person had put in To do is in the Backlog once they take it back, also in what the board stored.
#[test]
fn a_card_taken_back_is_in_the_backlog() {
    use agora_protocol::v1::{board_edit::Edit, BoardTaskChange, TaskStage};
    let b = board("take-back-stage");
    b.server
        .take_back_bound("p", &b.task, b.revision())
        .unwrap();
    let to_do = Edit::Change(BoardTaskChange {
        task_id: b.task.clone(),
        stage: Some(TaskStage::Todo as i32),
        ..Default::default()
    });
    b.server.edit_own_board("p", to_do, 1).unwrap();
    let stage = || last_row(&b.server, &b.task).fields.unwrap().stage;
    assert_eq!(stage(), TaskStage::Todo as i32);
    b.server
        .dispatch_claim_bound("p", &AgentId::new("a"), &b.task, "n")
        .unwrap();
    b.server
        .take_back_bound("p", &b.task, b.revision())
        .unwrap();
    assert_eq!(b.owner(), None);
    assert_eq!(stage(), 0);
}

#[test]
fn a_rejected_take_back_preserves_the_reclaimed_card_and_its_later_review() {
    let b = board("take-back-reclaim");
    let holder = AgentId::new("a");
    let first = b.revision();
    assert_eq!(
        b.server.take_back_bound("p", &b.task, first).unwrap(),
        holder
    );

    // Reclaiming by the same agent must not make an old window's request current again.
    b.server
        .dispatch_claim_bound("p", &holder, &b.task, "n")
        .unwrap();
    let current = b.revision();
    assert!(current > first);
    b.checkpoint(5);

    let check_rejection = |revision, expected: &str| {
        let saved = last_row(&b.server, &b.task);
        let file = b.dir.join("local-task-boards.json");
        let bytes = std::fs::read(&file).unwrap();
        assert_eq!(
            field(b.server.take_back_bound("p", &b.task, revision)),
            Some((ErrorCode::ProtocolInvalidMessage, expected.to_owned()))
        );
        assert_eq!(b.owner(), Some(holder.clone()));
        let mut boards = b.server.local_boards.lock().unwrap();
        assert!(boards
            .as_mut()
            .unwrap()
            .take_public_events(false)
            .is_empty());
        drop(boards);
        assert_eq!(last_row(&b.server, &b.task), saved);
        assert_eq!(std::fs::read(&file).unwrap(), bytes);
    };
    let claimed = last_row(&b.server, &b.task);
    assert_eq!(claimed.checkpoint.unwrap().claim_revision, current);
    check_rejection(first, "claim_revision");

    b.server.complete_for_test("a", &b.task).unwrap();
    assert!(last_row(&b.server, &b.task).review.is_some());
    check_rejection(current, "task_state");
}

/// t-3205 S6: only a claimed card is taken back: one in Review, done or open is refused `task_state`.
#[test]
fn a_take_back_refuses_a_card_that_is_not_claimed() {
    let b = board("take-back-review");
    let holder = AgentId::new("a");
    let revision = b.revision();
    {
        // Completed through the board's writer, as the mesh tool does: the card waits in Review.
        let mut boards = b.server.local_boards.lock().unwrap();
        boards
            .as_mut()
            .unwrap()
            .mutate(&b.server.mesh, "p", |m| {
                m.task_complete(&holder, &b.task, "parser written")
                    .map_err(|e| e.to_error(&m.limits()))
            })
            .unwrap();
    }
    assert_eq!(b.owner(), Some(holder.clone()), "in Review, still its");
    assert_eq!(
        field(b.server.take_back_bound("p", &b.task, revision)),
        Some((ErrorCode::ProtocolInvalidMessage, "task_state".to_owned()))
    );
}

impl MeshServer {
    /// For the control tests: a card on project `p` of this node's own board that `holder` holds (claimed as a node claims) with a
    /// checkpoint written; returns its id and claim revision.
    pub(crate) fn checkpointed_card_for_test(&self, holder: &str) -> (String, u64) {
        self.checkpointed_card_in_for_test("p", holder)
    }

    /// [`Self::checkpointed_card_for_test`] on `project`.
    pub(crate) fn checkpointed_card_in_for_test(
        &self,
        project: &str,
        holder: &str,
    ) -> (String, u64) {
        let holder = AgentId::new(holder);
        let mut boards = self.local_boards.lock().unwrap();
        let boards_ = boards.as_mut().unwrap();
        let task = boards_
            .mutate(&self.mesh, project, |m| {
                m.task_create(&holder, "parser", "write the parser", &[])
                    .map_err(|e| e.to_error(&m.limits()))
            })
            .unwrap();
        drop(boards);
        self.dispatch_claim_bound(project, &holder, task.as_str(), "n")
            .unwrap();
        let mut boards = self.local_boards.lock().unwrap();
        let boards = boards.as_mut().unwrap();
        boards
            .write_checkpoint(
                &self.mesh,
                &local_board::CheckpointWrite {
                    project,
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
            .transfer_view(project, task.as_str())
            .unwrap()
            .claim_revision
            .unwrap();
        (task.as_str().to_owned(), revision)
    }
}

impl MeshServer {
    /// For the control tests: a card on project `p` of this node's own board that `holder` holds (claimed as a node claims), with no
    /// checkpoint; returns its id and claim revision.
    pub(crate) fn claimed_card_for_test(&self, holder: &str) -> (String, u64) {
        let holder = AgentId::new(holder);
        let task = {
            let mut boards = self.local_boards.lock().unwrap();
            boards
                .as_mut()
                .unwrap()
                .mutate(&self.mesh, "p", |m| {
                    m.task_create(&holder, "parser", "write the parser", &[])
                        .map_err(|e| e.to_error(&m.limits()))
                })
                .unwrap()
        };
        self.dispatch_claim_bound("p", &holder, task.as_str(), "n")
            .unwrap();
        let (_, revision) = self.transfer_preview_for_test("p", task.as_str());
        (task.as_str().to_owned(), revision)
    }

    /// For the control tests: `holder` reports card `task` of project `p` as done, through the board's writer as the mesh tool
    /// `task_complete` does (ADR-0163 Amendment B: an agent's own report needs no person's signature).
    pub(crate) fn complete_for_test(&self, holder: &str, task: &str) -> Result<(), Error> {
        let holder = AgentId::new(holder);
        let mut boards = self.local_boards.lock().unwrap();
        boards.as_mut().unwrap().mutate(&self.mesh, "p", |m| {
            m.task_complete(&holder, task, "parser written")
                .map(|_| ())
                .map_err(|e| e.to_error(&m.limits()))
        })
    }

    /// For the control tests: card `task`'s holder, if it is claimed (a card done or in Review has no claim revision).
    pub(crate) fn holder_for_test(&self, project: &str, task: &str) -> Option<AgentId> {
        let boards = self.local_boards.lock().unwrap();
        boards
            .as_ref()
            .unwrap()
            .transfer_view(project, task)
            .unwrap()
            .holder
    }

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
        self.transfer_bound(&bound, |_| Ok(None))
            .unwrap()
            .claim_revision
    }
}
