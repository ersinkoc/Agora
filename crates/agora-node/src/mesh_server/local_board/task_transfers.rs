//! ADR-0156 slice 3 (t-3205 S5): a node-board card handed on at its holder's checkpoint. The card keeps who handed it on last
//! (`last_transfer`) and the transfer ids it answered (`transfer_receipts`, at most 16), through later claims: a retried transfer then
//! replays its first result instead of moving the card again.

use agora_core::task_transfer::{Receipts, TaskCheckpoint, TransferOutcome, TransferRequest};
use agora_core::team::AgentIdentity;
use agora_core::{AgentId, NodeId};
use agora_protocol::{Error, ErrorCode};
use serde::{Deserialize, Serialize};

use super::teams::{hex, id_ok, run};
use super::{LocalBoards, Row, State};

/// Who handed a card on, as the store keeps it. Agent ids are this node's own (the public row names them with the node).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct StoredTransferRecord {
    by: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    for_owner: String,
    from: String,
    to: String,
    at_ms: u64,
    claim_revision: u64,
}

impl StoredTransferRecord {
    fn valid(&self) -> bool {
        let agent = |a: &str| id_ok(a) && !a.contains('/');
        let by = self.by == "owner" || self.by.strip_prefix("leader:").is_some_and(agent);
        by && (self.for_owner.is_empty() || id_ok(&self.for_owner))
            && agent(&self.from)
            && agent(&self.to)
            && self.from != self.to
            && self.claim_revision > 0
    }

    pub(super) fn public(&self, writer: &str) -> agora_protocol::v1::TaskTransferRecord {
        agora_protocol::v1::TaskTransferRecord {
            by: match self.by.strip_prefix("leader:") {
                Some(leader) => format!("leader:{writer}/{leader}"),
                None => self.by.clone(),
            },
            for_owner: self.for_owner.clone(),
            from_agent_id: format!("{writer}/{}", self.from),
            to_agent_id: format!("{writer}/{}", self.to),
            at_ms: self.at_ms,
            claim_revision: self.claim_revision,
        }
    }
}

/// One transfer id a card answered, with the request it stood for and the claim revision the target got.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct StoredReceipt {
    id: String,
    claim_revision: u64,
    target_node: String,
    target_agent: String,
    target_first_run: String,
    target_run: String,
    outcome: u64,
}

impl StoredReceipt {
    fn from_entry(id: &[u8; 16], request: &TransferRequest, outcome: TransferOutcome) -> Self {
        Self {
            id: hex(id),
            claim_revision: request.claim_revision,
            target_node: request.target.node.as_str().to_owned(),
            target_agent: request.target.agent.as_str().to_owned(),
            target_first_run: hex(request.target.first_run.as_bytes()),
            target_run: hex(request.target_run.as_bytes()),
            outcome: outcome.claim_revision,
        }
    }

    fn entry(&self, task: &str) -> Option<([u8; 16], TransferRequest, TransferOutcome)> {
        if !id_ok(&self.target_node) || !id_ok(&self.target_agent) || self.outcome == 0 {
            return None;
        }
        let id = *run(&self.id)?.as_bytes();
        Some((
            id,
            TransferRequest {
                task_id: task.to_owned(),
                claim_revision: self.claim_revision,
                target: AgentIdentity {
                    node: NodeId::new(self.target_node.as_str()),
                    agent: AgentId::new(self.target_agent.as_str()),
                    first_run: run(&self.target_first_run)?,
                },
                target_run: run(&self.target_run)?,
            },
            TransferOutcome {
                claim_revision: self.outcome,
            },
        ))
    }
}

/// What a transfer writes on the card besides the claim: its record (the claim revision is the one the target gets) and its receipt.
pub(in crate::mesh_server) struct TransferStamp {
    pub(in crate::mesh_server) by: String,
    pub(in crate::mesh_server) for_owner: String,
    pub(in crate::mesh_server) from: AgentId,
    pub(in crate::mesh_server) at_ms: u64,
    pub(in crate::mesh_server) id: [u8; 16],
    pub(in crate::mesh_server) request: TransferRequest,
}

/// The card's receipts as the core keeps them (an invalid list was dropped when the store was opened).
fn receipts(row: &Row) -> Receipts {
    Receipts::from_entries(
        row.transfer_receipts
            .iter()
            .flatten()
            .filter_map(|r| r.entry(&row.id))
            .collect(),
    )
}

/// Writes `stamp` on `row`, which the transfer has just claimed for its target at `revision`.
pub(super) fn stamp(row: &mut Row, stamp: &TransferStamp, revision: u64) {
    let Some(to) = row.owner.clone() else {
        return;
    };
    row.last_transfer = Some(StoredTransferRecord {
        by: stamp.by.clone(),
        for_owner: stamp.for_owner.clone(),
        from: stamp.from.as_str().to_owned(),
        to,
        at_ms: stamp.at_ms,
        claim_revision: revision,
    });
    let mut kept = receipts(row);
    kept.record(
        stamp.id,
        stamp.request.clone(),
        TransferOutcome {
            claim_revision: revision,
        },
    );
    row.transfer_receipts = Some(
        kept.entries()
            .iter()
            .map(|(id, request, outcome)| StoredReceipt::from_entry(id, request, *outcome))
            .collect(),
    );
}

/// Drops the receipt of the transfer that gave `row`'s claim at `revision`, now given back (agora-ac F1).
pub(super) fn drop_receipt(row: &mut Row, revision: u64) {
    if let Some(list) = row.transfer_receipts.as_mut() {
        list.retain(|r| r.outcome != revision);
        if list.is_empty() {
            row.transfer_receipts = None;
        }
    }
}

/// Drops a stored transfer record or receipt list this release would not have written. Advisory for the board (agora-ac F1): a receipt
/// only makes a retry replay, and without it a retry is refused at the claim revision that moved on.
pub(super) fn keep_valid(row: &mut Row) {
    if row.last_transfer.as_ref().is_some_and(|t| !t.valid()) {
        row.last_transfer = None;
    }
    let id = row.id.clone();
    if row.transfer_receipts.as_ref().is_some_and(|list| {
        list.is_empty()
            || list.len() > agora_core::task_transfer::MAX_RECEIPTS
            || list.iter().any(|r| r.entry(&id).is_none())
    }) {
        row.transfer_receipts = None;
    }
}

/// A card as a transfer reads it before it moves anything.
pub(in crate::mesh_server) struct TransferView {
    /// The holder, while the card is claimed.
    pub(in crate::mesh_server) holder: Option<AgentId>,
    pub(in crate::mesh_server) claim_revision: Option<u64>,
    /// The holder's checkpoint, as the store keeps it (pinned to the claim).
    pub(in crate::mesh_server) checkpoint: Option<TaskCheckpoint>,
    pub(in crate::mesh_server) receipts: Receipts,
}

impl LocalBoards {
    /// ADR-0163 (t-6381, #1279): card `task` of `project` as a window's `TaskRead` reads it, as the hub answers one on its shared board:
    /// its detail (as plain text, at most 16 KiB), its dependencies, and while it is claimed the claim's revision (its
    /// `assignment_revision`, which the owner's Take back names). This board keeps no history per card, so none is sent. Refused
    /// (`board.unavailable`) unless this board holds the project; `task.not_found` for a card it does not hold. A board that cannot be
    /// written now is still read.
    pub(in crate::mesh_server) fn own_task_read(
        &self,
        project: &str,
        task: &str,
    ) -> Result<agora_protocol::v1::TaskReadResult, Error> {
        if !self.projects.contains(project) || self.failed {
            return Err(super::super::board_unavailable(project));
        }
        let row = self
            .committed_rows
            .get(task)
            .filter(|row| row.project == project)
            .ok_or_else(|| Error::new(ErrorCode::TaskNotFound).with("task_id", task))?;
        let mut detail = agora_core::text::visible(&row.detail);
        detail.truncate(detail.floor_char_boundary(16 * 1024));
        Ok(agora_protocol::v1::TaskReadResult {
            detail,
            depends_on: row.dependencies.clone(),
            history: Vec::new(),
            claim_revision: if row.state == State::Claimed {
                row.assignment_revision.unwrap_or(0)
            } else {
                0
            },
        })
    }

    /// Card `task` of `project` as a transfer reads it: refused (`board.unavailable`) unless this board writes the project and can write
    /// it now; `task.not_found` for a card it does not hold.
    pub(in crate::mesh_server) fn transfer_view(
        &self,
        project: &str,
        task: &str,
    ) -> Result<TransferView, Error> {
        if !self.projects.contains(project) || !self.project_writable(project) || self.failed {
            return Err(super::super::board_unavailable(project));
        }
        let row = self
            .committed_rows
            .get(task)
            .filter(|row| row.project == project)
            .ok_or_else(|| Error::new(ErrorCode::TaskNotFound).with("task_id", task))?;
        let claimed = row.state == State::Claimed;
        Ok(TransferView {
            holder: claimed
                .then(|| row.owner.as_deref().map(AgentId::new))
                .flatten(),
            claim_revision: claimed.then_some(row.assignment_revision).flatten(),
            checkpoint: row.checkpoint.as_ref().and_then(|c| c.restore(row).ok()),
            receipts: receipts(row),
        })
    }
}
