//! ADR-0156 slice 3 (t-3205 S8b): the owner's transfer of a task on the hub's shared board, answered by the hub itself (agora-ac's
//! design B). Every board decision is the hub's, in one transaction: the target's claim, carrying a reference only the hub mints for this
//! transfer ([`crate::dispatch_ref::Transfer`]), replaces the holder's claim once [`Hub::transfer_ready`] holds again under the lock, and
//! the move, its `TRANSFERRED` history line and the transfer's receipt are stored together.
//!
//! Receipts are settings rows, one per task (`task-transfer.<project>.<task>`, never under the `board.` prefix), at most
//! [`agora_core::task_transfer::MAX_RECEIPTS`] transfer ids each: a retried transfer replays its first result instead of moving the task
//! again. A failed check moves nothing and records nothing. The row goes when archive retention purges its task. t-3205 S11b: a leader's
//! hand-ons are kept the same way in a row of their own (`task-transfer-leader.<project>.<task>`), each with its grant version.

use super::*;
use agora_core::task_transfer::{Receipt, Receipts, TransferOutcome, TransferRequest};
use agora_core::team::AgentIdentity;
use agora_core::{AgentId, NodeId, RunId};
use agora_protocol::{Error, ErrorCode};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const RECEIPTS_PREFIX: &str = "task-transfer.";
/// t-3205 S11b (agora-ac's P3 and Q1): a leader's transfers are kept in a row of their own, so a leader's id never answers with an
/// owner's receipt (or the other way round) and neither evicts the other's.
const LEADER_RECEIPTS_PREFIX: &str = "task-transfer-leader.";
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

/// t-3205 S11b: the settings key of `task`'s leader transfer receipts in `project`.
pub(crate) fn leader_receipts_key(project: &str, task: &str) -> String {
    format!("{LEADER_RECEIPTS_PREFIX}{project}.{task}")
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

type Entry = ([u8; 16], TransferRequest, TransferOutcome);

/// A row's receipts, each with the grant version a leader's row binds it to (`None` in the owner's row).
fn parse_entries(bytes: &[u8], project: &str, task: &str) -> Option<Vec<(Entry, Option<u64>)>> {
    let value = serde_json::from_slice::<Value>(bytes).ok()?;
    if value["project"] != project || value["task"] != task {
        return None;
    }
    value["receipts"]
        .as_array()?
        .iter()
        .map(|entry| {
            let text = |k: &str| entry[k].as_str();
            let number = |k: &str| entry[k].as_u64().filter(|n| *n > 0);
            Some((
                (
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
                ),
                number("grant_version"),
            ))
        })
        .collect()
}

fn parse_receipts(bytes: &[u8], project: &str, task: &str) -> Option<Receipts> {
    let entries = parse_entries(bytes, project, task)?;
    Some(Receipts::from_entries(
        entries.into_iter().map(|(entry, _)| entry).collect(),
    ))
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

/// t-3205 S11b: whose receipts a transfer is kept in: the owner's, or the leader's under the grant version it is bound to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Book {
    Owner,
    Leader { grant_version: u64 },
}

/// The id a leader's transfer is kept under: its own id, under the grant's bound run (agora-ac's P3), so two leaders (or two runs)
/// never share one.
pub(crate) fn leader_book_id(bound_run: &[u8; 16], transfer_id: &[u8; 16]) -> [u8; 16] {
    use sha2::{Digest, Sha256};
    let digest = Sha256::new()
        .chain_update(b"leader")
        .chain_update(bound_run)
        .chain_update(transfer_id)
        .finalize();
    let mut id = [0u8; 16];
    id.copy_from_slice(&digest[..16]);
    id
}

/// A task's receipts in one book, with the grant version of each leader's receipt.
#[derive(Debug, Default)]
pub(crate) struct Kept {
    receipts: Receipts,
    versions: BTreeMap<[u8; 16], u64>,
}

impl Kept {
    /// What transfer `id` for `request` finds: a leader's receipt replays only under the grant version it was made at; under any other
    /// one the id is reused, never a fresh move (agora-ac's Q1).
    pub(crate) fn lookup(&self, id: &[u8; 16], request: &TransferRequest, book: Book) -> Receipt {
        match (self.receipts.lookup(id, request), book) {
            (Receipt::Replay(_), Book::Leader { grant_version })
                if self.versions.get(id) != Some(&grant_version) =>
            {
                Receipt::Reused
            }
            (found, _) => found,
        }
    }

    /// These receipts without the moves that ended at `revision` (a hand-on whose prompt could not be sent gave the task back), and
    /// whether any went.
    pub(crate) fn without_outcome(&self, revision: u64) -> (Kept, bool) {
        let left = Receipts::from_entries(
            self.receipts
                .entries()
                .iter()
                .filter(|(_, _, outcome)| outcome.claim_revision != revision)
                .cloned()
                .collect(),
        );
        let gone = left.entries().len() != self.receipts.entries().len();
        let versions = self
            .versions
            .iter()
            .filter(|(id, _)| left.entries().iter().any(|(kept, _, _)| kept == *id))
            .map(|(id, v)| (*id, *v))
            .collect();
        (
            Kept {
                receipts: left,
                versions,
            },
            gone,
        )
    }

    pub(crate) fn record(
        &mut self,
        id: [u8; 16],
        request: TransferRequest,
        outcome: TransferOutcome,
        book: Book,
    ) {
        self.receipts.record(id, request, outcome);
        if let Book::Leader { grant_version } = book {
            self.versions.insert(id, grant_version);
        }
        let kept: std::collections::BTreeSet<[u8; 16]> = self
            .receipts
            .entries()
            .iter()
            .map(|(id, _, _)| *id)
            .collect();
        self.versions.retain(|id, _| kept.contains(id));
    }
}

/// `task`'s receipts in `book`, read as [`receipts`] reads the owner's.
pub(crate) fn kept(
    store: &SqliteStore,
    project: &str,
    task: &str,
    book: Book,
) -> Result<Kept, StoreError> {
    match book {
        Book::Owner => Ok(Kept {
            receipts: receipts(store, project, task)?,
            versions: BTreeMap::new(),
        }),
        Book::Leader { .. } => {
            let entries = store
                .setting(&leader_receipts_key(project, task))?
                .and_then(|bytes| parse_entries(&bytes, project, task))
                .unwrap_or_default();
            let versions = entries
                .iter()
                .filter_map(|((id, _, _), version)| Some((*id, (*version)?)))
                .collect();
            Ok(Kept {
                receipts: Receipts::from_entries(entries.into_iter().map(|(e, _)| e).collect()),
                versions,
            })
        }
    }
}

/// The row that keeps `kept` in `book` for `task` of `project`.
pub(crate) fn kept_row(project: &str, task: &str, kept: &Kept, book: Book) -> (String, Vec<u8>) {
    let (key, bytes) = receipts_row(project, task, &kept.receipts);
    match book {
        Book::Owner => (key, bytes),
        Book::Leader { .. } => {
            let mut value: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
            if let Some(entries) = value["receipts"].as_array_mut() {
                for entry in entries {
                    let version = entry["id"]
                        .as_str()
                        .and_then(unhex16)
                        .and_then(|id| kept.versions.get(&id).copied())
                        .unwrap_or(0);
                    entry["grant_version"] = json!(version);
                }
            }
            (
                leader_receipts_key(project, task),
                value.to_string().into_bytes(),
            )
        }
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
pub(crate) enum Ready {
    /// The transfer id was answered before for this same request: its first result.
    Replay(TransferOutcome),
    /// The transfer can go on: the holder (hub-wide key), its checkpoint at the claim revision, and the task's receipts as they are.
    Go {
        holder: String,
        checkpoint: Box<v1::TaskCheckpoint>,
        receipts: Kept,
    },
}

fn invalid(field: &str) -> Error {
    Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field)
}

impl Hub {
    /// ADR-0156 slice 3 (t-3205 S8b): whether transfer `id` (`request`) of a task on the shared board of `project` can go on, read under
    /// the hub's lock, as a node's board reads it (S5): its receipts in `book` first (a replay answers whatever the task did since; t-3205
    /// S11b: a leader's in its own row, under its grant version), then the claim
    /// at the revision asked, held by another agent than the target, the holder's checkpoint at that revision, no live lease of the
    /// holder in the project, and the target running in this project under the first run and the run named, as the hub's view shows it.
    pub(super) fn transfer_ready(
        &self,
        g: &Inner,
        project: &str,
        id: &[u8; 16],
        request: &TransferRequest,
        book: Book,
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
        let receipts = kept(self.store(), project, task, book)
            .map_err(|_| Error::new(ErrorCode::Internal).with("incident_id", "board.store"))?;
        match receipts.lookup(id, request, book) {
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

/// ADR-0156 slice 3 (t-3205 S8b): what the hub does next with the owner's transfer of a shared-board task, once its checks held.
pub(crate) enum TransferStart {
    /// The transfer id was answered before for this request: the claim revision of its first result (answered `replayed`, with no
    /// checkpoint).
    Replayed(u64),
    /// Probe the target's checkout, then route the transfer's dispatch ([`crate::server::task_transfer`]).
    Probe(Box<SharedTransfer>),
}

/// Who hands a shared-board task on (agent-22's seam for t-3205 S11b): the checks, the probe, the reference and the dispatch are the
/// same for each; only who may start it and what the dispatch carries differ.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TransferActor {
    /// The unscoped owner, by their own `TaskTransfer` (S8b).
    Owner { user: String },
    /// t-3205 S11b: the project's leader, by its `task_transfer` under the owner's grant (checked by
    /// [`Hub::leader_transfer_call`]), acting for `for_owner`, the person who set that grant.
    Leader(Box<LeaderActor>),
}

/// What a leader's hand-on carries to the target's machine (`TeamLeaderTransfer`) and binds its reference to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LeaderActor {
    /// The leader's hub-wide key (`node/agent`).
    pub(crate) key: String,
    /// The grant's bound run, which made the call.
    pub(crate) run: [u8; 16],
    pub(crate) team_version: u64,
    pub(crate) grant: v1::TeamGrant,
    pub(crate) grant_version: u64,
    pub(crate) for_owner: String,
    /// The call's transfer id (or the one the hub picked), as the leader names it; kept under [`leader_book_id`].
    pub(crate) transfer_id: [u8; 16],
    /// The target as the leader named it, for the answer.
    pub(crate) to: String,
}

/// t-3205 S11b (agora-ac's Q2): the text of the hub's `TRANSFERRED` line for a leader's move: `leader:` and the leader's hub-wide key.
pub(crate) fn leader_line(key: &str) -> String {
    format!("leader:{key}")
}

/// The leader a hub's `TRANSFERRED` line names, read strictly: `leader:` and a valid hub-wide agent key, nothing else.
pub(crate) fn leader_of_line(text: &str) -> Option<&str> {
    let key = text.strip_prefix("leader:")?;
    let (node, agent) = crate::projection::split_key(key)?;
    (!node.is_empty()
        && !node.contains('/')
        && !node.chars().any(char::is_control)
        && crate::projection::plain_agent_id(agent))
    .then_some(key)
}

impl TransferActor {
    fn book(&self) -> Book {
        match self {
            Self::Owner { .. } => Book::Owner,
            Self::Leader(l) => Book::Leader {
                grant_version: l.grant_version,
            },
        }
    }
}

/// t-3205 S11b: a leader's hand-on whose checks held under the lock, for `server::node_calls` to probe and dispatch outside it.
#[derive(Debug)]
pub(crate) struct Pending {
    pub(crate) actor: TransferActor,
    pub(crate) asked: Asked,
    pub(crate) checkpoint: v1::TaskCheckpoint,
}

/// A transfer as asked, its fields checked: the project (folded), the task, the claim revision it replaces, the target and the
/// reference's binding, and the request its id stands for.
#[derive(Debug, Clone)]
pub(crate) struct Asked {
    pub(crate) project: String,
    pub(crate) task: String,
    pub(crate) revision: u64,
    pub(crate) node: String,
    pub(crate) agent: String,
    pub(crate) bound: crate::dispatch_ref::Transfer,
    pub(crate) request: TransferRequest,
}

/// Everything a transfer carries from its checks to its dispatch: the probe and the dispatch already spelled for the target's node, the
/// reference's binding, the book its receipt is kept in, and the checkpoint the answer reports.
pub(crate) struct SharedTransfer {
    pub(crate) user: String,
    pub(crate) book: Book,
    pub(crate) node: String,
    pub(crate) agent: String,
    pub(crate) project: String,
    pub(crate) task: String,
    pub(crate) revision: u64,
    pub(crate) bound: crate::dispatch_ref::Transfer,
    pub(crate) request: TransferRequest,
    pub(crate) checkpoint: v1::TaskCheckpoint,
    pub(crate) probe: v1::CommandRequest,
    pub(crate) dispatch: v1::CommandRequest,
    pub(crate) router: Arc<crate::router::Router>,
    pub(crate) refs: Arc<crate::dispatch_ref::DispatchRefs>,
    pub(crate) store: Arc<SqliteStore>,
}

fn plain_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 128 && !id.contains('/') && !id.chars().any(char::is_control)
}

/// The owner's `TaskTransfer`, its fields read and checked.
fn owner_asked(t: &v1::TaskTransfer) -> Result<Asked, Error> {
    let project = agora_core::fold_project_id(&t.project_id).into_owned();
    if project.is_empty() {
        return Err(invalid("project_id"));
    }
    if !plain_id(&t.task_id) {
        return Err(invalid("task_id"));
    }
    let id: [u8; 16] = t
        .transfer_id
        .as_slice()
        .try_into()
        .map_err(|_| invalid("transfer_id"))?;
    let wire = t.target.as_ref().ok_or_else(|| invalid("target"))?;
    let first_run: [u8; 16] = wire
        .first_run_id
        .as_slice()
        .try_into()
        .map_err(|_| invalid("target"))?;
    if !plain_id(&wire.node_id) || !plain_id(&wire.agent_id) {
        return Err(invalid("target"));
    }
    let run: [u8; 16] = t
        .target_run_id
        .as_slice()
        .try_into()
        .map_err(|_| invalid("target_run_id"))?;
    let bound = crate::dispatch_ref::Transfer {
        id,
        first_run,
        run,
        leader: None,
    };
    let request = request(
        &t.task_id,
        t.claim_revision,
        &wire.node_id,
        &wire.agent_id,
        &bound,
    );
    Ok(Asked {
        project,
        task: t.task_id.clone(),
        revision: t.claim_revision,
        node: wire.node_id.clone(),
        agent: wire.agent_id.clone(),
        bound,
        request,
    })
}

impl Hub {
    /// ADR-0156 slice 3 (t-3205 S8b, agora-ac's design B): the unscoped owner's `TaskTransfer` of a task on the shared board. Its
    /// fields are read, then [`Hub::transfer_start_as`] under the lock: a replay is answered here; otherwise the target's node must carry
    /// the probe and a replacing dispatch with the hub's reference, and the rest runs off this call.
    pub(crate) fn shared_transfer_start(
        &self,
        user: &str,
        t: &v1::TaskTransfer,
        now_ms: u64,
    ) -> Result<TransferStart, Error> {
        let asked = owner_asked(t)?;
        let ready = {
            let mut g = self.lock();
            if self.superseded().is_some() {
                return Err(Error::new(ErrorCode::BoardUnavailable)
                    .with("project_id", asked.project.as_str()));
            }
            let (_, notices) = self.restore_board(&mut g, &asked.project, now_ms)?;
            for notice in &notices {
                crate::server::board_notice(self, notice);
            }
            // t-18379: a card held behind is handed on only after a person decided it.
            if self.boards.is_behind(&asked.project, asked.task.as_str()) {
                return Err(Error::new(ErrorCode::TaskNotOwner)
                    .with("task_id", asked.task.as_str())
                    .with("reason", "behind"));
            }
            self.transfer_start_as(&g, &asked, Book::Owner, now_ms)?
        };
        match ready {
            Ready::Replay(outcome) => Ok(TransferStart::Replayed(outcome.claim_revision)),
            Ready::Go { checkpoint, .. } => {
                Ok(TransferStart::Probe(Box::new(self.transfer_prepare(
                    TransferActor::Owner {
                        user: user.to_owned(),
                    },
                    asked,
                    *checkpoint,
                )?)))
            }
        }
    }

    /// A transfer as `asked`, under the hub's lock `g` and with the board restored, whoever asks it ([`TransferActor`]):
    /// [`Hub::transfer_ready`] on its request.
    pub(super) fn transfer_start_as(
        &self,
        g: &Inner,
        asked: &Asked,
        book: Book,
        now_ms: u64,
    ) -> Result<Ready, Error> {
        self.transfer_ready(
            g,
            &asked.project,
            &asked.bound.id,
            &asked.request,
            book,
            now_ms,
        )
    }

    /// The probe and the replacing dispatch of a transfer whose checks held, spelled for the target's node, outside the hub's lock
    /// ([`Hub::spelled_for`] takes it): refused when the target's node does not carry them.
    pub(crate) fn transfer_prepare(
        &self,
        actor: TransferActor,
        asked: Asked,
        checkpoint: v1::TaskCheckpoint,
    ) -> Result<SharedTransfer, Error> {
        // t-3205 S11b: a leader's hand-on goes only to a machine that checks it (agora-ac's n1: an older one would take the probe as the
        // owner's), named first so the refusal says which word is missing.
        if matches!(actor, TransferActor::Leader(_))
            && !self.router.has_capability(
                &asked.node,
                agora_protocol::handshake::TEAM_MOVE_ON_QUOTA_TARGET_V1,
            )
        {
            return Err(Error::new(ErrorCode::ProtocolCapabilityMissing).with(
                "capability",
                agora_protocol::handshake::TEAM_MOVE_ON_QUOTA_TARGET_V1,
            ));
        }
        // The target's node answers the probe and claims under the transfer reference (`task.transfer.target.v1`, offered while its
        // mesh reaches the hub, whatever boards it writes); the dispatch, the hub's reference and the board's history.
        for capability in [
            agora_protocol::handshake::TASK_TRANSFER_TARGET_V1,
            "task.dispatch",
            agora_protocol::handshake::TASK_DISPATCH_REF_V1,
            agora_protocol::handshake::BOARD_HISTORY_V1,
        ] {
            if !self.router.has_capability(&asked.node, capability) {
                return Err(
                    Error::new(ErrorCode::ProtocolCapabilityMissing).with("capability", capability)
                );
            }
        }
        // The checkpoint is the one at the claim the hand-on replaces (`transfer_ready` holds it to that; agora-ac's S11b note).
        if checkpoint.claim_revision != asked.revision {
            return Err(Error::new(ErrorCode::Internal).with("incident_id", "transfer.revision"));
        }
        let book = actor.book();
        // The leader's hand-on, as the target's machine checks it (S11a): the dispatch's own replaced claim stays 0, the one replaced
        // goes inside it.
        let (user, leader_transfer, replace) = match actor {
            TransferActor::Owner { user } => (user, None, asked.revision),
            TransferActor::Leader(l) => (
                l.for_owner.clone(),
                Some(Box::new(v1::TeamLeaderTransfer {
                    team_version: l.team_version,
                    from_run_id: l.run.to_vec(),
                    grant: Some(l.grant.clone()),
                    task_id: asked.task.clone(),
                    replace_claim_revision: asked.revision,
                    transfer_id: l.transfer_id.to_vec(),
                })),
                0,
            ),
        };
        use agora_protocol::v1::command_request::Command;
        let command = |command: Command| {
            self.spelled_for(
                &asked.node,
                v1::CommandRequest {
                    target_node: asked.node.clone(),
                    command: Some(command),
                    ..Default::default()
                },
            )
        };
        let probe = command(Command::TaskCheckpointProbe(v1::TaskCheckpointProbe {
            leader_transfer: leader_transfer.clone(),
            project_id: asked.project.clone(),
            checkpoint: Some(checkpoint.clone()),
            agent_id: asked.agent.clone(),
        }));
        let dispatch = command(Command::TaskDispatch(v1::TaskDispatch {
            project_id: asked.project.clone(),
            task_id: asked.task.clone(),
            agent_id: asked.agent.clone(),
            by_user: user.clone(),
            replace_claim_revision: replace,
            leader_transfer,
            ..Default::default()
        }));
        Ok(SharedTransfer {
            user,
            book,
            node: asked.node,
            agent: asked.agent,
            project: asked.project,
            task: asked.task,
            revision: asked.revision,
            bound: asked.bound,
            request: asked.request,
            checkpoint,
            probe,
            dispatch,
            router: self.router.clone(),
            refs: self.dispatch_refs.clone(),
            store: self.store.clone(),
        })
    }
}

/// The old holder's fixed notice that `task` was handed on: its claim ended there. One send; `take_backs` keeps the notice from the
/// move's commit until the holder's machine answers.
pub(super) fn tell_holder(
    router: &crate::router::Router,
    holder: &str,
    task: &str,
) -> Option<tokio::sync::oneshot::Receiver<v1::CommandResponse>> {
    tell_holder_with(
        router,
        holder,
        task,
        agora_mesh::broker::task_moved_body(task),
    )
}

/// t-17159: the old holder's fixed notice that the project's owner took `task` back (Take back, Mark done, or Send to review).
pub(super) fn tell_holder_taken_back(
    router: &crate::router::Router,
    holder: &str,
    task: &str,
) -> Option<tokio::sync::oneshot::Receiver<v1::CommandResponse>> {
    tell_holder_with(
        router,
        holder,
        task,
        agora_mesh::broker::task_taken_back_body(task),
    )
}

fn tell_holder_with(
    router: &crate::router::Router,
    holder: &str,
    task: &str,
    body: String,
) -> Option<tokio::sync::oneshot::Receiver<v1::CommandResponse>> {
    let (node, agent) = crate::projection::split_key(holder)?;
    let post = v1::CommandRequest {
        command: Some(v1::command_request::Command::MeshPost(v1::MeshPost {
            to: agent.to_owned(),
            body,
            origin: crate::ca::RESERVED_HUB_ID.to_string(),
            from_agent: "board".to_string(),
            refs: vec![task.to_owned()],
            ..Default::default()
        })),
        ..Default::default()
    };
    router.send(node, post).ok()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub(crate) mod tests {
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
    pub(crate) fn held() -> (Hub, String) {
        held_by(&[("alpha", "a", 1), ("beta", "a", 2)])
    }

    /// [`held`] with `agents` (machine, agent, first run and run) running in the project, each machine with its checkout; the task is
    /// claimed by the first one.
    pub(crate) fn held_by(agents: &[(&str, &str, u8)]) -> (Hub, String) {
        let store = SqliteStore::open_in_memory().unwrap();
        for &(node, agent, run) in agents {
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
                    agent_id: agent.into(),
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
        for &(node, _, _) in agents {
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

    pub(crate) fn call(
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
    pub(crate) fn result(answer: crate::board::Answer) -> Result<Value, (String, Value)> {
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

    pub(crate) fn row(hub: &Hub, task: &str) -> crate::projection::TaskView {
        (*hub.view().0.tasks[&format!("p/{task}")]).clone()
    }

    pub(crate) fn checkpoint(hub: &Hub, task: &str, at: u64) {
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
            leader: None,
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

    /// t-17688: a task handed on from an agent whose machine is away, or whose link is dead while the hub still calls it connected:
    /// the agent hears of it on the next link, in the hand-on's own words, and once its machine answered never again.
    #[test]
    fn an_agent_away_at_the_hand_on_hears_of_it_when_its_machine_is_back() {
        for dead_link in [false, true] {
            let (hub, task) = held();
            checkpoint(&hub, &task, 30);
            let link = dead_link.then(|| hub.node_link_opened("alpha", vec![], 31).unwrap());
            assert_eq!(hub.router().is_connected("alpha"), dead_link);
            let (reference, revision) = mint(&hub, &task, 2, Instant::now());
            result(claim(&hub, &task, &reference, revision, 40)).unwrap();
            if let Some((link, unread, generation)) = link {
                drop(unread);
                hub.node_link_closed(link, generation, true, 31, 90_000);
            }
            let (_link, mut rx, _) = hub.node_link_opened("alpha", vec![], 90_001).unwrap();
            let Ok(crate::router::ToNode::Command { request, reply, .. }) = rx.try_recv() else {
                panic!("dead link {dead_link}: the old holder never heard of the hand-on")
            };
            let Some(v1::command_request::Command::MeshPost(post)) = request.command else {
                panic!("{request:?}")
            };
            assert_eq!(post.to, "a");
            assert_eq!(post.body, agora_mesh::broker::task_moved_body(&task));
            reply
                .send(v1::CommandResponse {
                    result: Some(v1::command_response::Result::Ok(v1::CommandOk::default())),
                    ..Default::default()
                })
                .unwrap();
            hub.tick_take_backs(200_000);
            assert!(rx.try_recv().is_err());
            assert!(hub
                .store()
                .setting("board-take-back.alpha")
                .unwrap()
                .is_none());
        }
    }

    /// t-3205 S8b (agora-ac's design B): the target's claim under the hub's transfer reference moves the task in one transaction: the
    /// claim, a `TRANSFERRED` line naming the holder and the target, and the receipt; the answer carries the checkpoint for the prompt.
    /// The old holder is told from that commit, with no owner's answer reading the receipt (agora-ac F1).
    #[test]
    fn a_transfer_claim_moves_the_task_with_its_history_and_receipt() {
        let (hub, task) = held();
        checkpoint(&hub, &task, 30);
        let (_alpha, mut alpha) = hub.router().register_with_capabilities("alpha", Vec::new());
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
        // t-3704: the card keeps the hand-on at the move's claim revision, and the view rebuilt from the log says the same.
        let record = v1::TaskTransferRecord {
            by: "owner".into(),
            for_owner: String::new(),
            from_agent_id: "alpha/a".into(),
            to_agent_id: "beta/a".into(),
            at_ms: 40,
            claim_revision: claimed,
        };
        assert_eq!(moved.last_transfer.as_ref(), Some(&record));
        let (rebuilt, _) = crate::projection::View::rebuild(hub.store()).unwrap();
        assert_eq!(
            rebuilt.tasks[&format!("p/{task}")].last_transfer.as_ref(),
            Some(&record)
        );
        let kept = receipts(hub.store(), "p", &task).unwrap();
        let bound = Transfer {
            id: ID,
            first_run: [2; 16],
            run: [2; 16],
            leader: None,
        };
        assert_eq!(
            kept.lookup(&ID, &request(&task, revision, "beta", "a", &bound)),
            Receipt::Replay(TransferOutcome {
                claim_revision: claimed
            })
        );
        let Ok(crate::router::ToNode::Command {
            request: notice, ..
        }) = alpha.try_recv()
        else {
            panic!("the old holder was not told");
        };
        let Some(agora_protocol::v1::command_request::Command::MeshPost(post)) = notice.command
        else {
            panic!("{notice:?}")
        };
        assert_eq!(
            (
                post.to.as_str(),
                post.from_agent.as_str(),
                post.refs.as_slice()
            ),
            ("a", "board", std::slice::from_ref(&task))
        );
        assert_eq!(post.body, agora_mesh::broker::task_moved_body(&task));
        // The reference is single-use: the same claim again moves nothing more.
        assert!(result(claim(&hub, &task, &reference, revision, 41)).is_err());
        assert_eq!(
            row(&hub, &task).last_transfer.as_ref(),
            Some(&record),
            "a refused reuse keeps the hand-on as it was"
        );
        assert!(alpha.try_recv().is_err(), "told once for one move");
        assert_eq!(row(&hub, &task).board_revision, Some(claimed));
        // A retry of the transfer reads its first result.
        let g = hub.inner.lock().unwrap();
        let again = hub
            .transfer_ready(
                &g,
                "p",
                &ID,
                &request(&task, revision, "beta", "a", &bound),
                Book::Owner,
                42,
            )
            .unwrap();
        assert!(matches!(again, Ready::Replay(o) if o.claim_revision == claimed));
    }

    /// t-3704 (agora-ac's parity checks): as on a node's board, the card's last hand-on outlives a take-back, a release and a claim by
    /// another agent; while the target holds the card, its claim revision is the one a Take back names (the CLI's fallback).
    #[test]
    fn a_shared_cards_last_hand_on_outlives_its_claims_as_on_a_node_board() {
        let (hub, task) = held();
        checkpoint(&hub, &task, 30);
        let (reference, revision) = mint(&hub, &task, 2, Instant::now());
        let answer = result(claim(&hub, &task, &reference, revision, 40)).unwrap();
        let claimed: u64 = answer["claim_revision"].as_str().unwrap().parse().unwrap();
        let record = row(&hub, &task).last_transfer.unwrap();
        assert_eq!(record.claim_revision, claimed);
        // beta's checkpoint does not move the claim: a Take back still names the hand-on's revision.
        let args =
            json!({"task_id": task, "summary": "Lexer done.", "commits": [C1], "branch": "work"});
        result(call(&hub, "beta", 2, "task_checkpoint", args, &[], 41)).unwrap();
        assert_eq!(row(&hub, &task).board_revision, Some(record.claim_revision));
        // The owner's Take back at that revision opens the card and keeps its last hand-on.
        hub.task_take_back(
            "owner",
            &v1::TaskTakeBack {
                project_id: "p".into(),
                task_id: task.clone(),
                claim_revision: record.claim_revision,
                local_board_node_id: String::new(),
            },
            42,
        )
        .unwrap();
        let open = row(&hub, &task);
        assert!(open.owner.is_empty());
        assert_eq!(
            open.last_transfer.as_ref(),
            Some(&record),
            "a take-back keeps it"
        );
        // Another claim and its release keep it too; the view rebuilt from the log says the same. A plain claim with no reference is
        // also where a leader's carried give ends (t-2128 S7c: no `dispatch_ref`), so a leader's give writes no hand-on.
        result(call(
            &hub,
            "alpha",
            1,
            "task_claim",
            json!({"task_id": task}),
            &[],
            43,
        ))
        .unwrap();
        assert_eq!(
            row(&hub, &task).last_transfer.as_ref(),
            Some(&record),
            "a claim keeps it"
        );
        result(call(
            &hub,
            "alpha",
            1,
            "task_release",
            json!({"task_id": task, "reason": "Later."}),
            &[],
            44,
        ))
        .unwrap();
        assert_eq!(
            row(&hub, &task).last_transfer.as_ref(),
            Some(&record),
            "a release keeps it"
        );
        let (rebuilt, _) = crate::projection::View::rebuild(hub.store()).unwrap();
        assert_eq!(
            rebuilt.tasks[&format!("p/{task}")].last_transfer.as_ref(),
            Some(&record)
        );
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
        assert!(
            row(&hub, &task).last_transfer.is_none(),
            "a failed check records no hand-on"
        );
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
            leader: None,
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
                Book::Owner,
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
            leader: None,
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

    fn transfer_request(task: &str, revision: u64, id: [u8; 16]) -> v1::TaskTransfer {
        v1::TaskTransfer {
            project_id: "p".into(),
            task_id: task.into(),
            transfer_id: id.to_vec(),
            claim_revision: revision,
            target: Some(v1::TeamAgentIdentity {
                node_id: "beta".into(),
                agent_id: "a".into(),
                first_run_id: vec![2; 16],
            }),
            target_run_id: vec![2; 16],
            local_board_node_id: String::new(),
        }
    }

    /// t-3205 S8b: the owner's transfer is read before anything else is looked at; a target node that cannot take the probe or a
    /// replacing claim with the hub's reference is `protocol.capability_missing`; a ready transfer carries the probe and the dispatch.
    #[test]
    fn the_owners_transfer_is_checked_before_it_starts() {
        let (hub, task) = held();
        checkpoint(&hub, &task, 30);
        let revision = row(&hub, &task).board_revision.unwrap();
        let refused = |t: v1::TaskTransfer| match hub.shared_transfer_start("owner", &t, 40) {
            Err(e) => (
                e.code,
                e.params
                    .get("field")
                    .or(e.params.get("capability"))
                    .map(|v| format!("{v:?}")),
            ),
            Ok(_) => panic!("started"),
        };
        let mut t = transfer_request(&task, revision, ID);
        t.transfer_id = vec![7; 8];
        assert_eq!(refused(t).0, ErrorCode::ProtocolInvalidMessage);
        let mut t = transfer_request(&task, revision, ID);
        t.target = None;
        assert_eq!(refused(t).0, ErrorCode::ProtocolInvalidMessage);
        let mut t = transfer_request(&task, revision, ID);
        t.target_run_id = vec![2; 3];
        assert_eq!(refused(t).0, ErrorCode::ProtocolInvalidMessage);
        // No node link for the target that agreed on the transfer.
        let (code, capability) = refused(transfer_request(&task, revision, ID));
        assert_eq!(code, ErrorCode::ProtocolCapabilityMissing);
        assert!(capability.unwrap().contains("task.transfer.target.v1"));
        let (_link, _commands) = hub.router().register_with_capabilities(
            "beta",
            [
                "task.dispatch",
                agora_protocol::handshake::TASK_TRANSFER_TARGET_V1,
                agora_protocol::handshake::TASK_DISPATCH_REF_V1,
                agora_protocol::handshake::BOARD_HISTORY_V1,
            ]
            .map(String::from)
            .to_vec(),
        );
        let Ok(TransferStart::Probe(started)) =
            hub.shared_transfer_start("owner", &transfer_request(&task, revision, ID), 40)
        else {
            panic!("not started");
        };
        assert_eq!(started.node, "beta");
        use agora_protocol::v1::command_request::Command;
        let Some(Command::TaskCheckpointProbe(probe)) = &started.probe.command else {
            panic!("{:?}", started.probe)
        };
        assert_eq!(probe.agent_id, "a");
        assert_eq!(
            probe.checkpoint.as_ref().unwrap().commits,
            vec![C1.to_string()]
        );
        let Some(Command::TaskDispatch(dispatch)) = &started.dispatch.command else {
            panic!("{:?}", started.dispatch)
        };
        assert_eq!(dispatch.replace_claim_revision, revision);
        assert_eq!(dispatch.by_user, "owner");
        assert!(
            dispatch.dispatch_ref.is_empty(),
            "minted only after the probe"
        );
        assert!(dispatch.leader_give.is_none());
    }

    /// A transfer whose prompt could not be sent gives the task back, and its receipt goes in the same commit: a retry is refused at
    /// the claim revision, never answered as a move the board no longer holds.
    #[test]
    fn a_transfer_given_back_for_its_prompt_loses_its_receipt() {
        let (hub, task) = held();
        checkpoint(&hub, &task, 30);
        let (reference, revision) = mint(&hub, &task, 2, Instant::now());
        let answer = result(claim(&hub, &task, &reference, revision, 40)).unwrap();
        let claimed = answer["claim_revision"].as_str().unwrap().to_owned();
        assert!(hub
            .store()
            .setting(&receipts_key("p", &task))
            .unwrap()
            .is_some());
        let released = call(
            &hub,
            "beta",
            2,
            "task_dispatch_release",
            json!({"task_id": task, "claim_revision": claimed}),
            &[],
            41,
        );
        result(released).unwrap();
        assert!(row(&hub, &task).owner.is_empty());
        let kept = receipts(hub.store(), "p", &task).unwrap();
        assert!(kept.entries().is_empty(), "{kept:?}");
        let g = hub.inner.lock().unwrap();
        let retry = hub.transfer_ready(
            &g,
            "p",
            &ID,
            &request(
                &task,
                revision,
                "beta",
                "a",
                &Transfer {
                    id: ID,
                    first_run: [2; 16],
                    run: [2; 16],
                    leader: None,
                },
            ),
            Book::Owner,
            42,
        );
        assert!(matches!(retry, Err(e) if e.code == ErrorCode::ProtocolInvalidMessage));
    }
}
