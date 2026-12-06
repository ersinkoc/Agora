//! ADR-0156 slice 3 (t-3205 S8b): the owner's transfer of a task on the hub's shared board, answered by the hub itself (agora-ac's
//! design B). Every board decision is the hub's, in one transaction: the target's claim, carrying a reference only the hub mints for this
//! transfer ([`crate::dispatch_ref::Transfer`]), replaces the holder's claim once [`Hub::transfer_ready`] holds again under the lock, and
//! the move, its `TRANSFERRED` history line and the transfer's receipt are stored together.
//!
//! Receipts are settings rows, one per task (`task-transfer.<project>.<task>`, never under the `board.` prefix), at most
//! [`agora_core::task_transfer::MAX_RECEIPTS`] transfer ids each: a retried transfer replays its first result instead of moving the task
//! again. A failed check moves nothing and records nothing. The row goes when archive retention purges its task.

use super::*;
use agora_core::task_transfer::{Receipt, Receipts, TransferOutcome, TransferRequest};
use agora_core::team::AgentIdentity;
use agora_core::{AgentId, NodeId, RunId};
use agora_protocol::{Error, ErrorCode};
use serde_json::{json, Value};

const RECEIPTS_PREFIX: &str = "task-transfer.";
/// The longest `paths` parameter of `task.leases_held`, as on a node's board.
const MAX_HELD_PATHS_BYTES: usize = 512;

/// The settings key of `task`'s transfer receipts in `project`.
pub(crate) fn receipts_key(project: &str, task: &str) -> String {
    format!("{RECEIPTS_PREFIX}{project}.{task}")
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex16(text: &str) -> Option<[u8; 16]> {
    if text.len() != 32 || !text.is_ascii() {
        return None;
    }
    let mut out = [0u8; 16];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(text.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(out)
}

/// The row that keeps `receipts` for `task` of `project` (its key and bytes).
pub(crate) fn receipts_row(project: &str, task: &str, receipts: &Receipts) -> (String, Vec<u8>) {
    let entries: Vec<Value> = receipts
        .entries()
        .iter()
        .map(|(id, request, outcome)| {
            json!({
                "id": hex(id),
                "claim_revision": request.claim_revision,
                "target_node": request.target.node.as_str(),
                "target_agent": request.target.agent.as_str(),
                "target_first_run": hex(request.target.first_run.as_bytes()),
                "target_run": hex(request.target_run.as_bytes()),
                "outcome": outcome.claim_revision,
            })
        })
        .collect();
    let value = json!({"project": project, "task": task, "receipts": entries});
    (receipts_key(project, task), value.to_string().into_bytes())
}

fn parse_receipts(bytes: &[u8], project: &str, task: &str) -> Option<Receipts> {
    let value = serde_json::from_slice::<Value>(bytes).ok()?;
    if value["project"] != project || value["task"] != task {
        return None;
    }
    let entries = value["receipts"]
        .as_array()?
        .iter()
        .map(|entry| {
            let text = |k: &str| entry[k].as_str();
            let number = |k: &str| entry[k].as_u64().filter(|n| *n > 0);
            Some((
                unhex16(text("id")?)?,
                TransferRequest {
                    task_id: task.to_owned(),
                    claim_revision: number("claim_revision")?,
                    target: AgentIdentity {
                        node: NodeId::new(text("target_node")?),
                        agent: AgentId::new(text("target_agent")?),
                        first_run: RunId::new(unhex16(text("target_first_run")?)?),
                    },
                    target_run: RunId::new(unhex16(text("target_run")?)?),
                },
                TransferOutcome {
                    claim_revision: number("outcome")?,
                },
            ))
        })
        .collect::<Option<Vec<_>>>()?;
    Some(Receipts::from_entries(entries))
}

/// `task`'s transfer receipts in `project`. A row that does not read (damaged, or another task's) keeps none: a transfer id it held is
/// then new again, so a retry can move the task once more, never a different one.
pub(crate) fn receipts(
    store: &SqliteStore,
    project: &str,
    task: &str,
) -> Result<Receipts, StoreError> {
    Ok(store
        .setting(&receipts_key(project, task))?
        .and_then(|bytes| parse_receipts(&bytes, project, task))
        .unwrap_or_default())
}

/// The request a transfer's id stands for: the task, the claim revision it replaces, the target and its run now.
pub(crate) fn request(
    task: &str,
    claim_revision: u64,
    node: &str,
    agent: &str,
    transfer: &crate::dispatch_ref::Transfer,
) -> TransferRequest {
    TransferRequest {
        task_id: task.to_owned(),
        claim_revision,
        target: AgentIdentity {
            node: NodeId::new(node),
            agent: AgentId::new(agent),
            first_run: RunId::new(transfer.first_run),
        },
        target_run: RunId::new(transfer.run),
    }
}

/// The checkpoint a task is handed on at, as the target's claim answer carries it (its node writes it into the prompt, as untrusted data).
pub(crate) fn checkpoint_json(checkpoint: &v1::TaskCheckpoint) -> Value {
    json!({
        "summary": checkpoint.summary,
        "commits": checkpoint.commits,
        "branch": checkpoint.branch,
        "paths": checkpoint.paths,
        "claim_revision": checkpoint.claim_revision.to_string(),
        "written_at_ms": checkpoint.written_at_ms,
        "holder_agent_id": checkpoint.holder_agent_id,
    })
}

/// What a transfer finds on the board.
#[derive(Debug)]
// The owner's route (S8b step 2b) answers a replay before it probes; until it lands only the claim and the tests read this.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) enum Ready {
    /// The transfer id was answered before for this same request: its first result.
    Replay(TransferOutcome),
    /// The transfer can go on: the holder (hub-wide key), its checkpoint at the claim revision, and the task's receipts as they are.
    Go {
        holder: String,
        checkpoint: Box<v1::TaskCheckpoint>,
        receipts: Receipts,
    },
}

fn invalid(field: &str) -> Error {
    Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field)
}

impl Hub {
    /// ADR-0156 slice 3 (t-3205 S8b): whether transfer `id` (`request`) of a task on the shared board of `project` can go on, read under
    /// the hub's lock, as a node's board reads it (S5): its receipts first (a replay answers whatever the task did since), then the claim
    /// at the revision asked, held by another agent than the target, the holder's checkpoint at that revision, no live lease of the
    /// holder in the project, and the target running in this project under the first run and the run named, as the hub's view shows it.
    pub(super) fn transfer_ready(
        &self,
        g: &Inner,
        project: &str,
        id: &[u8; 16],
        request: &TransferRequest,
        now_ms: u64,
    ) -> Result<Ready, Error> {
        let task = request.task_id.as_str();
        if *id == [0; 16] {
            return Err(invalid("transfer_id"));
        }
        let row = g
            .view
            .tasks
            .get(&format!("{project}/{task}"))
            .filter(|row| row.board_revision.is_some() && row.legacy_writer.is_none())
            .ok_or_else(|| Error::new(ErrorCode::TaskNotFound).with("task_id", task))?;
        let receipts = receipts(self.store(), project, task)
            .map_err(|_| Error::new(ErrorCode::Internal).with("incident_id", "board.store"))?;
        match receipts.lookup(id, request) {
            Receipt::Replay(outcome) => return Ok(Ready::Replay(outcome)),
            Receipt::Reused => {
                return Err(Error::new(ErrorCode::TaskTransferReused).with("task_id", task))
            }
            Receipt::New => {}
        }
        if row.done || row.owner.is_empty() || row.board_revision != Some(request.claim_revision) {
            return Err(invalid("claim_revision"));
        }
        let target = crate::projection::qualified(
            request.target.node.as_str(),
            request.target.agent.as_str(),
        );
        if row.owner == target {
            return Err(invalid("target"));
        }
        let checkpoint = row
            .checkpoint
            .clone()
            .filter(|c| {
                c.claim_revision == request.claim_revision && c.holder_agent_id == row.owner
            })
            .ok_or_else(|| Error::new(ErrorCode::TaskCheckpointMissing).with("task_id", task))?;
        let held = self.boards.live_lease_paths(project, &row.owner, now_ms);
        if !held.is_empty() {
            let mut paths = held.join(", ");
            paths.truncate(paths.floor_char_boundary(MAX_HELD_PATHS_BYTES));
            return Err(Error::new(ErrorCode::TaskLeasesHeld)
                .with("task_id", task)
                .with("paths", paths.as_str()));
        }
        let agent = g
            .view
            .agents
            .get(&target)
            .filter(|a| {
                !a.forgotten
                    && a.node_id == request.target.node.as_str()
                    && agora_core::fold_project_id(&a.project_id) == project
                    && a.first_run == Some(*request.target.first_run.as_bytes())
            })
            .ok_or_else(|| invalid("target"))?;
        if !agent.running || agent.run_id != Some(*request.target_run.as_bytes()) {
            return Err(invalid("target_run_id"));
        }
        Ok(Ready::Go {
            holder: row.owner.clone(),
            checkpoint: Box::new(checkpoint),
            receipts,
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::board::Verdict;
    use crate::dispatch_ref::Transfer;
    use agora_protocol::v1::{
        board_edit::Edit, AgentStarted, BoardEdit, BoardTaskCreate, CheckoutDiscovered,
        TaskHistoryKind as Kind,
    };
    use std::time::{Duration, Instant};

    const C1: &str = "1111111111111111111111111111111111111111";
    const ID: [u8; 16] = [7; 16];

    /// A project on two machines (its board the hub's), each running agent `a` (first run and run `[1; 16]` on alpha, `[2; 16]` on
    /// beta), and one task claimed by `alpha/a`.
    fn held() -> (Hub, String) {
        let store = SqliteStore::open_in_memory().unwrap();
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
                    first_run_id: vec![run; 16],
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
        let task = hub
            .board_edit(
                "owner",
                BoardEdit {
                    project_id: "p".into(),
                    edit: Some(Edit::Create(BoardTaskCreate {
                        title: "Work".into(),
                        ..Default::default()
                    })),
                },
                21,
            )
            .unwrap();
        result(call(
            &hub,
            "alpha",
            1,
            "task_claim",
            json!({"task_id": task}),
            &[],
            22,
        ))
        .unwrap();
        (hub, task)
    }

    fn call(
        hub: &Hub,
        node: &str,
        run: u8,
        tool: &str,
        args: Value,
        reference: &[u8],
        at: u64,
    ) -> crate::board::Answer {
        hub.board_call(
            node,
            &v1::BoardCall {
                project_id: "p".into(),
                from_agent: "a".into(),
                tool: tool.into(),
                arguments_json: args.to_string(),
                from_run_id: vec![run; 16],
                dispatch_ref: reference.to_vec(),
                ..Default::default()
            },
            at,
        )
    }

    /// The tool's answer: its value, or its error code and parameters.
    fn result(answer: crate::board::Answer) -> Result<Value, (String, Value)> {
        let Verdict::Done { result, is_error } = answer.verdict else {
            panic!("{:?}", answer.verdict)
        };
        let text = result["content"][0]["text"].as_str().unwrap();
        let value: Value = serde_json::from_str(text).unwrap();
        if is_error {
            Err((
                value["error"]["code"].as_str().unwrap().to_owned(),
                value["error"]["params"].clone(),
            ))
        } else {
            Ok(value)
        }
    }

    fn row(hub: &Hub, task: &str) -> crate::projection::TaskView {
        hub.view().0.tasks[&format!("p/{task}")].clone()
    }

    fn checkpoint(hub: &Hub, task: &str, at: u64) {
        let args =
            json!({"task_id": task, "summary": "Parser done.", "commits": [C1], "branch": "work"});
        result(call(hub, "alpha", 1, "task_checkpoint", args, &[], at)).unwrap();
    }

    /// The hub's transfer reference for `beta/a` (bound to run `run`, first run 2) at the task's claim revision now.
    fn mint(hub: &Hub, task: &str, run: u8, now: Instant) -> (Vec<u8>, u64) {
        let revision = row(hub, task).board_revision.unwrap();
        let bound = Transfer {
            id: ID,
            first_run: [2; 16],
            run: [run; 16],
        };
        let reference = hub
            .dispatch_refs
            .issue_transfer("owner", "p", task, "beta", "a", revision, bound, now)
            .unwrap();
        (reference, revision)
    }

    fn claim(
        hub: &Hub,
        task: &str,
        reference: &[u8],
        revision: u64,
        at: u64,
    ) -> crate::board::Answer {
        let args = json!({"task_id": task, "replace_claim_revision": revision.to_string()});
        call(hub, "beta", 2, "task_claim", args, reference, at)
    }

    fn kinds(hub: &Hub, task: &str) -> Vec<Kind> {
        let g = hub.inner.lock().unwrap();
        g.task_history
            .for_task("p", task)
            .map(|e| e.kind())
            .collect()
    }

    /// t-3205 S8b (agora-ac's design B): the target's claim under the hub's transfer reference moves the task in one transaction: the
    /// claim, a `TRANSFERRED` line naming the holder and the target, and the receipt; the answer carries the checkpoint for the prompt.
    #[test]
    fn a_transfer_claim_moves_the_task_with_its_history_and_receipt() {
        let (hub, task) = held();
        checkpoint(&hub, &task, 30);
        let (reference, revision) = mint(&hub, &task, 2, Instant::now());
        let answer = result(claim(&hub, &task, &reference, revision, 40)).unwrap();
        assert_eq!(answer["checkpoint"]["summary"], "Parser done.");
        assert_eq!(answer["checkpoint"]["commits"], json!([C1]));
        assert_eq!(answer["checkpoint"]["holder_agent_id"], "alpha/a");
        let moved = row(&hub, &task);
        assert_eq!(moved.owner, "beta/a");
        let claimed: u64 = answer["claim_revision"].as_str().unwrap().parse().unwrap();
        assert_eq!(moved.board_revision, Some(claimed));
        assert!(
            moved.checkpoint.is_none(),
            "the checkpoint was the old claim's"
        );
        let history = kinds(&hub, &task);
        assert_eq!(history.last(), Some(&Kind::Transferred), "{history:?}");
        assert!(!history.contains(&Kind::TakenBack) && !history.contains(&Kind::Dispatched));
        {
            let g = hub.inner.lock().unwrap();
            let line = g.task_history.for_task("p", &task).last().unwrap();
            assert_eq!(line.actor_user_id, "owner");
            assert_eq!(line.actor_agent_id, "alpha/a");
            assert_eq!(line.assignee_agent_id, "beta/a");
        }
        let kept = receipts(hub.store(), "p", &task).unwrap();
        let bound = Transfer {
            id: ID,
            first_run: [2; 16],
            run: [2; 16],
        };
        assert_eq!(
            kept.lookup(&ID, &request(&task, revision, "beta", "a", &bound)),
            Receipt::Replay(TransferOutcome {
                claim_revision: claimed
            })
        );
        // The reference is single-use: the same claim again moves nothing more.
        assert!(result(claim(&hub, &task, &reference, revision, 41)).is_err());
        assert_eq!(row(&hub, &task).board_revision, Some(claimed));
        // A retry of the transfer reads its first result.
        let g = hub.inner.lock().unwrap();
        let again = hub
            .transfer_ready(
                &g,
                "p",
                &ID,
                &request(&task, revision, "beta", "a", &bound),
                42,
            )
            .unwrap();
        assert!(matches!(again, Ready::Replay(o) if o.claim_revision == claimed));
    }

    /// Each check holds again at the claim, under the lock: a failed one moves nothing and records nothing.
    #[test]
    fn a_transfer_claim_moves_nothing_when_a_check_fails() {
        // No checkpoint at the claim revision.
        let (hub, task) = held();
        let (reference, revision) = mint(&hub, &task, 2, Instant::now());
        let (code, params) = result(claim(&hub, &task, &reference, revision, 40)).unwrap_err();
        assert_eq!(
            (code.as_str(), params["task_id"].as_str()),
            ("task.checkpoint_missing", Some(task.as_str()))
        );
        assert_eq!(row(&hub, &task).owner, "alpha/a");
        assert!(hub
            .store()
            .setting(&receipts_key("p", &task))
            .unwrap()
            .is_none());

        // The holder still holds a lease in the project.
        let (hub, task) = held();
        checkpoint(&hub, &task, 30);
        result(call(
            &hub,
            "alpha",
            1,
            "lease_acquire",
            json!({"paths": ["src/parser.rs"], "ttl_s": 600}),
            &[],
            31,
        ))
        .unwrap();
        let (reference, revision) = mint(&hub, &task, 2, Instant::now());
        let (code, params) = result(claim(&hub, &task, &reference, revision, 40)).unwrap_err();
        assert_eq!(code, "task.leases_held");
        assert_eq!(params["paths"], "src/parser.rs");
        assert_eq!(row(&hub, &task).owner, "alpha/a");
        assert!(hub
            .store()
            .setting(&receipts_key("p", &task))
            .unwrap()
            .is_none());

        // The reference names another run of the target than the one that claims.
        let (hub, task) = held();
        checkpoint(&hub, &task, 30);
        let (reference, revision) = mint(&hub, &task, 9, Instant::now());
        let (code, params) = result(claim(&hub, &task, &reference, revision, 40)).unwrap_err();
        assert_eq!(
            (code.as_str(), params["field"].as_str()),
            ("protocol.invalid_message", Some("target_run_id"))
        );
        assert_eq!(row(&hub, &task).owner, "alpha/a");

        // The reference waited too long.
        let (hub, task) = held();
        checkpoint(&hub, &task, 30);
        let old = Instant::now()
            .checked_sub(Duration::from_secs(3 * 60))
            .unwrap();
        let (reference, revision) = mint(&hub, &task, 2, old);
        assert!(result(claim(&hub, &task, &reference, revision, 40)).is_err());
        assert_eq!(row(&hub, &task).owner, "alpha/a");
        assert!(hub
            .store()
            .setting(&receipts_key("p", &task))
            .unwrap()
            .is_none());

        // The task's claim moved on after the reference was minted (the holder gave it back and took it again).
        let (hub, task) = held();
        checkpoint(&hub, &task, 30);
        let (reference, revision) = mint(&hub, &task, 2, Instant::now());
        result(call(
            &hub,
            "alpha",
            1,
            "task_release",
            json!({"task_id": task, "reason": "Later."}),
            &[],
            31,
        ))
        .unwrap();
        result(call(
            &hub,
            "alpha",
            1,
            "task_claim",
            json!({"task_id": task}),
            &[],
            32,
        ))
        .unwrap();
        assert!(result(claim(&hub, &task, &reference, revision, 40)).is_err());
        assert_eq!(row(&hub, &task).owner, "alpha/a");
        assert!(hub
            .store()
            .setting(&receipts_key("p", &task))
            .unwrap()
            .is_none());
    }

    /// A transfer id seen with another request is refused (`task.transfer_reused`); the owner's route asks this before it probes.
    #[test]
    fn a_reused_transfer_id_is_refused() {
        let (hub, task) = held();
        checkpoint(&hub, &task, 30);
        let revision = row(&hub, &task).board_revision.unwrap();
        let bound = Transfer {
            id: ID,
            first_run: [2; 16],
            run: [2; 16],
        };
        let mut kept = Receipts::default();
        kept.record(
            ID,
            request(&task, revision + 5, "beta", "a", &bound),
            TransferOutcome { claim_revision: 99 },
        );
        let (key, bytes) = receipts_row("p", &task, &kept);
        hub.store().set_setting(&key, &bytes).unwrap();
        let g = hub.inner.lock().unwrap();
        let error = hub
            .transfer_ready(
                &g,
                "p",
                &ID,
                &request(&task, revision, "beta", "a", &bound),
                40,
            )
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::TaskTransferReused);
    }

    /// The receipts row reads back as written, for its own task only, and keeps the newest 16.
    #[test]
    fn receipts_rows_read_back_for_their_own_task_only() {
        let bound = Transfer {
            id: ID,
            first_run: [2; 16],
            run: [3; 16],
        };
        let mut kept = Receipts::default();
        for i in 1..=20u8 {
            kept.record(
                [i; 16],
                request("t-1", u64::from(i), "beta", "a", &bound),
                TransferOutcome {
                    claim_revision: 100 + u64::from(i),
                },
            );
        }
        let (key, bytes) = receipts_row("p", "t-1", &kept);
        assert_eq!(key, "task-transfer.p.t-1");
        assert!(!key.starts_with("board."));
        let read = parse_receipts(&bytes, "p", "t-1").unwrap();
        assert_eq!(read, kept);
        assert_eq!(
            read.entries().len(),
            agora_core::task_transfer::MAX_RECEIPTS
        );
        assert!(parse_receipts(&bytes, "p", "t-2").is_none());
        assert!(parse_receipts(&bytes, "q", "t-1").is_none());
        assert!(parse_receipts(b"{", "p", "t-1").is_none());
    }

    /// Archive retention's purge of a task takes its receipts along.
    #[test]
    fn a_purged_task_loses_its_receipts() {
        let (hub, task) = held();
        let (key, bytes) = receipts_row("p", &task, &Receipts::default());
        hub.store().set_setting(&key, &bytes).unwrap();
        let mut g = hub.inner.lock().unwrap();
        let purge = Body::TaskFieldsChanged(v1::TaskFieldsChanged {
            project_id: "p".into(),
            task_id: task.clone(),
            fields: None,
            purged: true,
        });
        hub.store_board(&mut g, "p", "board.p", vec![purge], (&[], None), 50)
            .unwrap();
        drop(g);
        assert!(hub.store().setting(&key).unwrap().is_none());
    }
}
