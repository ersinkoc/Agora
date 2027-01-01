//! ADR-0130 Amendment B: the dispatcher half of the accepted-task notices. When a person's dispatch is routed to a node that announced
//! `task.dispatch_ref.v1`, the hub writes a reference into it (`TaskDispatch.dispatch_ref`), bound to that person, the project, the task,
//! the target node and agent and this one attempt, kept in memory only (a hub restart loses one not yet used, and that dispatch is a
//! legacy one). The node carries it into the claim it makes (`BoardCall.dispatch_ref`, with the claiming run): consumed once, it records
//! the claim's *provenance* (the person, the agent, the run), durably and in the claim's own transaction. The provenance is *verified*
//! only once the node's answer to that routed dispatch comes back as done; a failed or lost answer drops it. A notice to the person is
//! written at acceptance only from verified provenance that still names the task's owner and the owner's current run.
//!
//! The real guard is the check at acceptance (verified, the task's owner now, that agent's current run): forgetting a row when a board call
//! shows the task changing hands is only tidying, and a claim the hub makes itself (`task_take_next`) or a run's release does not go
//! through it; such a row fails that check and is removed with the acceptance or the return.
//!
//! "Start a new agent for this task" in the window is an `AgentStart` and then a `TaskDispatch` naming the agent it started, so it gets a
//! reference as any dispatch does.
//!
//! A reference is 24 random bytes (unguessable, so it is looked up by value, with no constant-time compare). It never goes into an
//! event, a log or an audit row: the routed command carries it to the node, and the node's claim carries it back.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::store::{EventStore, SqliteStore, StoreError};

/// The length of a reference.
pub const REF_LEN: usize = 24;
/// The most references waiting at once, and how long one waits for its claim and answer.
const MAX_ISSUED: usize = 1024;
const ISSUED_FOR: Duration = Duration::from_secs(10 * 60);
/// ADR-0156 slice 3 (t-3205 S8b): how long a transfer's reference waits for the target's claim; the hub routes it right after its probe.
const TRANSFER_FOR: Duration = Duration::from_secs(2 * 60);
const PROVENANCE_PREFIX: &str = "dispatch_provenance.";

struct Issued {
    user: String,
    project: String,
    task: String,
    node: String,
    agent: String,
    at: Instant,
    consumed: bool,
    replace_claim_revision: u64,
    ttl: Duration,
    transfer: Option<Transfer>,
    /// t-6239 (decision 13 a): the leader whose give this is, and the grant version it gave under (`None`: a person's own dispatch).
    give: Option<TransferLeader>,
    /// ADR-0169 Amendment A decision 2 (t-6269 S3d-3b): the flow whose give this is, and the run its claim stores.
    flow: Option<FlowBound>,
}

/// ADR-0169 Amendment A decision 2 (t-6269 S3d-3b): what a flow's give reference is bound to besides its task, node and agent: the flow
/// in force, the run as the board committed it when the hub gave (the claim goes on only while it still is), the run with the give in
/// it, which the claim stores in its own transaction, and the steps it records in the task's history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FlowBound {
    pub(crate) sha256: [u8; 32],
    /// The owner's statement the hub gave under, as it was kept (its pins with it): enabled again since, with whatever agents, the claim
    /// does not go on (t-15713).
    pub(crate) statement: Vec<u8>,
    pub(crate) before: agora_mesh::flow_drive::FlowRuntime,
    pub(crate) after: agora_mesh::flow_drive::FlowRuntime,
    pub(crate) taken: Vec<agora_mesh::flow_drive::Taken>,
    pub(crate) reopen: bool,
    /// t-15725: where the work stood when the hub gave: the claim goes on only while it still stands so.
    pub(crate) stood: agora_mesh::flow_drive::Stood,
    /// The note the edge that led to this give carries (with the check's tail, where that edge keeps it): the claim's answer names it,
    /// and the machine shows it only if it is one of the owner's signed edge notes (t-10570).
    pub(crate) note: Option<agora_core::flow_run::Note>,
}

/// ADR-0156 slice 3 (t-3205 S8b, agora-ac): what a transfer's reference is bound to besides its task, node, agent and the claim revision
/// it replaces. Only the hub mints one, for the owner's transfer on the shared board; a client's dispatch never carries it (a client's
/// `dispatch_ref` is replaced, and its own dispatches get plain references).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Transfer {
    pub(crate) id: [u8; 16],
    pub(crate) first_run: [u8; 16],
    pub(crate) run: [u8; 16],
    /// t-3205 S11b: the leader whose hand-on this is (`None`: the owner's own), its grant checked again at the claim by this version.
    pub(crate) leader: Option<TransferLeader>,
}

/// t-3205 S11b: the leader a transfer reference is bound to, and the version of the grant it acted under.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TransferLeader {
    /// The leader's hub-wide key (`node/agent`).
    pub(crate) key: String,
    pub(crate) grant_version: u64,
}

/// What the node's answer to a routed dispatch means for its claim's provenance.
#[derive(Debug, PartialEq, Eq)]
pub enum Answered {
    /// The reference was never used by a claim (or is unknown): nothing to do.
    Nothing,
    /// The claim was made and the dispatch done: its provenance is verified.
    Verify { project: String, task: String },
    /// The claim was made but the dispatch failed or was lost: its provenance goes.
    Drop { project: String, task: String },
}

/// The references waiting for their claim and answer.
#[derive(Default)]
pub struct DispatchRefs(Mutex<HashMap<Vec<u8>, Issued>>);

impl DispatchRefs {
    /// A new reference for `user`'s dispatch of `task` in `project` to `agent` on `node`; `None` when no random bytes could be had.
    pub fn issue(
        &self,
        user: &str,
        project: &str,
        task: &str,
        node: &str,
        agent: &str,
        now: Instant,
    ) -> Option<Vec<u8>> {
        let mut reference = vec![0u8; REF_LEN];
        getrandom::getrandom(&mut reference).ok()?;
        let mut g = self.0.lock().unwrap_or_else(|e| e.into_inner());
        g.retain(|_, i| now.saturating_duration_since(i.at) < i.ttl);
        if g.len() >= MAX_ISSUED {
            // The oldest waiting one gives way: its dispatch goes on as a legacy one.
            if let Some(oldest) = g.iter().min_by_key(|(_, i)| i.at).map(|(k, _)| k.clone()) {
                g.remove(&oldest);
            }
        }
        g.insert(
            reference.clone(),
            Issued {
                user: user.to_string(),
                project: project.to_string(),
                task: task.to_string(),
                node: node.to_string(),
                agent: agent.to_string(),
                at: now,
                consumed: false,
                replace_claim_revision: 0,
                ttl: ISSUED_FOR,
                transfer: None,
                give: None,
                flow: None,
            },
        );
        Some(reference)
    }

    /// ADR-0156 slice 3 (t-3205 S8b): a new single-use reference for the owner's transfer of `task` of `project`, claimed at `revision`,
    /// to `agent` of `node` under `transfer`'s runs. It waits [`TRANSFER_FOR`] only.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn issue_transfer(
        &self,
        user: &str,
        project: &str,
        task: &str,
        node: &str,
        agent: &str,
        revision: u64,
        transfer: Transfer,
        now: Instant,
    ) -> Option<Vec<u8>> {
        let reference = self.issue(user, project, task, node, agent, now)?;
        let mut g = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let record = g.get_mut(&reference)?;
        record.replace_claim_revision = revision;
        record.ttl = TRANSFER_FOR;
        record.transfer = Some(transfer);
        Some(reference)
    }

    /// t-6239 (decision 13 a): a new reference for `leader`'s give of `task` of `project` to `agent` on `node`, under the grant of
    /// `leader.grant_version`; its person is `owner`, who set that grant, so the acceptance notice goes to them. The claim records it only
    /// while that grant is still in force with `give` for that leader ([`Self::give`]).
    #[allow(clippy::too_many_arguments)] // each is one part the reference is bound to
    pub(crate) fn issue_give(
        &self,
        owner: &str,
        project: &str,
        task: &str,
        node: &str,
        agent: &str,
        leader: TransferLeader,
        now: Instant,
    ) -> Option<Vec<u8>> {
        let reference = self.issue(owner, project, task, node, agent, now)?;
        let mut g = self.0.lock().unwrap_or_else(|e| e.into_inner());
        g.get_mut(&reference)?.give = Some(leader);
        Some(reference)
    }

    /// ADR-0169 Amendment A decision 2 (t-6269 S3d-3b): a new reference for the flow's give of `task` of `project` to `agent` on `node`;
    /// its person is `by`, who enabled the flow. It waits [`TRANSFER_FOR`] only: the runner gives again once it has passed.
    #[allow(clippy::too_many_arguments)] // each is one part the reference is bound to
    pub(crate) fn issue_flow(
        &self,
        by: &str,
        project: &str,
        task: &str,
        node: &str,
        agent: &str,
        bound: FlowBound,
        now: Instant,
    ) -> Option<Vec<u8>> {
        let reference = self.issue(by, project, task, node, agent, now)?;
        let mut g = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let record = g.get_mut(&reference)?;
        record.ttl = TRANSFER_FOR;
        record.flow = Some(bound);
        Some(reference)
    }

    /// ADR-0169 Amendment A decision 2: what a flow's give `reference` is bound to, when it is a flow's, unused, in time and issued for this
    /// claim.
    pub(crate) fn flow(
        &self,
        reference: &[u8],
        node: &str,
        project: &str,
        task: &str,
        agent: &str,
    ) -> Option<FlowBound> {
        let issued = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let record = issued.get(reference)?;
        let bound = record.flow.clone()?;
        (!record.consumed
            && record.node == node
            && record.project == project
            && record.task == task
            && record.agent == agent
            && record.at.elapsed() < record.ttl)
            .then_some(bound)
    }

    /// The time a flow's give reference waits for its claim.
    pub(crate) const FLOW_FOR: Duration = TRANSFER_FOR;

    /// t-6239: the leader and grant version a give's `reference` is bound to, when it is a give's, unused, in time and issued for this
    /// claim.
    pub(crate) fn give(
        &self,
        reference: &[u8],
        node: &str,
        project: &str,
        task: &str,
        agent: &str,
    ) -> Option<TransferLeader> {
        let issued = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let record = issued.get(reference)?;
        let leader = record.give.clone()?;
        (!record.consumed
            && record.node == node
            && record.project == project
            && record.task == task
            && record.agent == agent
            && record.at.elapsed() < record.ttl)
            .then_some(leader)
    }

    /// The transfer `reference` stands for, when it is one, unused, in time and issued for this claim.
    pub(crate) fn transfer(
        &self,
        reference: &[u8],
        node: &str,
        project: &str,
        task: &str,
        agent: &str,
    ) -> Option<(u64, Transfer)> {
        let issued = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let record = issued.get(reference)?;
        let transfer = record.transfer.clone()?;
        (!record.consumed
            && record.node == node
            && record.project == project
            && record.task == task
            && record.agent == agent
            && record.at.elapsed() < record.ttl)
            .then_some((record.replace_claim_revision, transfer))
    }

    pub(crate) fn set_replacement(&self, reference: &[u8], revision: u64) {
        if let Some(record) = self
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_mut(reference)
        {
            record.replace_claim_revision = revision;
        }
    }

    pub(crate) fn replacement(
        &self,
        reference: &[u8],
        node: &str,
        project: &str,
        task: &str,
        agent: &str,
    ) -> Option<(u64, String)> {
        let issued = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let record = issued.get(reference)?;
        (!record.consumed
            && record.node == node
            && record.project == project
            && record.task == task
            && record.agent == agent
            && record.at.elapsed() < record.ttl)
            .then(|| (record.replace_claim_revision, record.user.clone()))
    }

    /// The claim of `agent` of `node` on `task` of `project` carries `reference`: the person it names, once, when every part matches;
    /// `None` for an unknown, used, expired or foreign reference (the claim itself goes on, as a legacy dispatch's).
    pub fn consume(
        &self,
        reference: &[u8],
        node: &str,
        project: &str,
        task: &str,
        agent: &str,
        now: Instant,
    ) -> Option<String> {
        let mut g = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let i = g.get_mut(reference)?;
        let fits = !i.consumed
            && now.saturating_duration_since(i.at) < i.ttl
            && i.node == node
            && i.project == project
            && i.task == task
            && i.agent == agent;
        if !fits {
            return None;
        }
        i.consumed = true;
        Some(i.user.clone())
    }

    /// The node answered the routed dispatch that carried `reference` (`done`: its result said so). The reference is spent either way.
    pub fn answered(&self, reference: &[u8], done: bool) -> Answered {
        let Some(i) = self
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(reference)
        else {
            return Answered::Nothing;
        };
        match (i.consumed, done) {
            (false, _) => Answered::Nothing,
            (true, true) => Answered::Verify {
                project: i.project,
                task: i.task,
            },
            (true, false) => Answered::Drop {
                project: i.project,
                task: i.task,
            },
        }
    }
}

/// ADR-0130 Amendment B: the node answered the dispatch that carried `reference` (`done`: a `TaskDispatchResult`). The claim it made has
/// its provenance verified, or forgotten when the dispatch did not happen.
pub(crate) fn settle_answer(
    refs: &DispatchRefs,
    store: &SqliteStore,
    reference: &[u8],
    done: bool,
) {
    // t-18985: a forgotten or unconsumed reference has no provenance to settle. Its independent claim record can remain until the card
    // changes hands. It releases nothing by itself: after hearing its claim's answer and sending the prompt, a node never asks by digest
    // to release that claim (control::hub_flow_give's received-claim retry test).
    let outcome = match refs.answered(reference, done) {
        Answered::Nothing => Ok(()),
        Answered::Verify { project, task } => settle_bound(store, &project, &task, reference, true),
        Answered::Drop { project, task } => settle_bound(store, &project, &task, reference, false),
    };
    if let Err(e) = outcome {
        crate::log_line!("dispatch provenance not settled: {e:?}");
    }
}

/// Who gave a claimed task, as the hub recorded it at the claim.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provenance {
    pub user: String,
    /// The owning agent's hub-wide key (`node/agent`).
    pub agent: String,
    pub run: [u8; 16],
    pub verified: bool,
    /// t-6239: the claim came from a leader's give under the grant `user` set, not from `user`'s own dispatch.
    pub by_leader: bool,
}

fn part(s: &str) -> String {
    Sha256::digest(s.as_bytes())[..16]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The settings key of `task`'s provenance in `project`.
pub fn key(project: &str, task: &str) -> String {
    format!("{PROVENANCE_PREFIX}{}.{}", part(project), part(task))
}

/// ADR-0189: the key and project id under which `task`'s provenance in `project` is kept: `project`'s own, or, when nothing is there,
/// the first of its former ids (a repository that moved) whose row exists (`held`); `project`'s own when none is. A row keeps the id
/// it was written under, so it is read, settled and dropped under that id; nothing is rewritten.
fn held_key<E>(
    project: &str,
    task: &str,
    mut held: impl FnMut(&str) -> Result<bool, E>,
) -> Result<(String, String), E> {
    let own = key(project, task);
    if held(&own)? {
        return Ok((own, project.to_string()));
    }
    for former in agora_core::former_ids(project) {
        let k = key(&former, task);
        if held(&k)? {
            return Ok((k, former));
        }
    }
    Ok((own, project.to_string()))
}

/// [`held_key`] read from `store`: the key a task's provenance is removed under.
pub(crate) fn kept_key(
    store: &SqliteStore,
    project: &str,
    task: &str,
) -> Result<String, StoreError> {
    Ok(held_key(project, task, |k| {
        Ok::<_, StoreError>(store.setting(k)?.is_some())
    })?
    .0)
}

/// [`held_key`] read inside a write transaction.
fn held_in(
    tx: &rusqlite::Transaction<'_>,
    project: &str,
    task: &str,
) -> Result<(String, String), StoreError> {
    use rusqlite::OptionalExtension;
    held_key(project, task, |k| {
        Ok::<_, StoreError>(
            tx.query_row("SELECT 1 FROM settings WHERE key = ?1", [k], |_| Ok(()))
                .optional()?
                .is_some(),
        )
    })
}

/// [`held_claim_key`] read inside a write transaction.
fn held_claim_in(
    tx: &rusqlite::Transaction<'_>,
    project: &str,
    task: &str,
) -> Result<(String, String), StoreError> {
    use rusqlite::OptionalExtension;
    held_claim_key(project, task, |k| {
        Ok::<_, StoreError>(
            tx.query_row("SELECT 1 FROM settings WHERE key = ?1", [k], |_| Ok(()))
                .optional()?
                .is_some(),
        )
    })
}

/// The row to keep for a claim's provenance (its key and bytes).
pub fn row(project: &str, task: &str, p: &Provenance) -> (String, Vec<u8>) {
    let run: String = p.run.iter().map(|b| format!("{b:02x}")).collect();
    let mut v = json!({"project": project, "task": task, "user": p.user, "agent": p.agent, "run": run, "verified": p.verified});
    // t-6239: only a leader's give says so; a row without the key (every row written before) is a person's own dispatch.
    if p.by_leader {
        v["by_leader"] = json!(true);
    }
    (key(project, task), v.to_string().into_bytes())
}

fn reference_digest(reference: &[u8]) -> String {
    Sha256::digest(reference)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Only a digest of the reference is kept. A reply for an earlier assignment cannot settle
/// provenance written by a later dispatch, even if both name the same task and agent.
pub(crate) fn bound_row(
    project: &str,
    task: &str,
    p: &Provenance,
    reference: &[u8],
) -> (String, Vec<u8>) {
    let (key, bytes) = row(project, task, p);
    let mut value: Value = serde_json::from_slice(&bytes).unwrap_or_default();
    value["dispatch_digest"] = json!(reference_digest(reference));
    (key, value.to_string().into_bytes())
}

pub(crate) fn settle_bound(
    store: &SqliteStore,
    project: &str,
    task: &str,
    reference: &[u8],
    done: bool,
) -> Result<(), StoreError> {
    use rusqlite::OptionalExtension;
    let mut conn = store.lock()?;
    let tx = crate::store::write_tx(&mut conn)?;
    let (key, _) = held_in(&tx, project, task)?;
    let bytes: Option<Vec<u8>> = tx
        .query_row("SELECT value FROM settings WHERE key=?1", [&key], |r| {
            r.get(0)
        })
        .optional()?;
    // t-18528: a dispatch done needs no record of its claim for a give-back: only this dispatch's own goes, never a later give's.
    if done {
        let (claim, _) = held_claim_in(&tx, project, task)?;
        let held: Option<Vec<u8>> = tx
            .query_row("SELECT value FROM settings WHERE key=?1", [&claim], |r| {
                r.get(0)
            })
            .optional()?;
        let ours = held
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .is_some_and(|v| {
                v["dispatch_digest"].as_str() == Some(reference_digest(reference).as_str())
            });
        if ours {
            tx.execute("DELETE FROM settings WHERE key=?1", [claim])?;
        }
    }
    if let Some(mut value) = bytes.and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok()) {
        if value["dispatch_digest"].as_str() == Some(reference_digest(reference).as_str()) {
            if done {
                value["verified"] = json!(true);
                tx.execute(
                    "UPDATE settings SET value=?2 WHERE key=?1",
                    rusqlite::params![key, value.to_string().into_bytes()],
                )?;
            } else {
                tx.execute("DELETE FROM settings WHERE key=?1", [key])?;
            }
        }
    }
    tx.commit()?;
    Ok(())
}

const CLAIM_PREFIX: &str = "dispatch_claim.";

/// t-18528: the settings key of the record that names `task`'s claim in `project` by the digest of its give's reference.
fn claim_key(project: &str, task: &str) -> String {
    format!("{CLAIM_PREFIX}{}.{}", part(project), part(task))
}

/// t-18528: the record of a give's claim made with a reference: its agent, the digest of the reference and the claim's revision. It is
/// no provenance and makes no notice. It stays after a failed answer to the dispatch, so a node that never got the claim's answer can give
/// back that very claim by the digest; a done answer for a still-known, consumed reference, a give-back and the card changing hands
/// remove it. A reference already forgotten by the hub has no answer to settle; that record remains until the claim changes.
pub(crate) fn claim_row(
    project: &str,
    task: &str,
    agent: &str,
    reference: &[u8],
    claim: u64,
) -> (String, Vec<u8>) {
    let v = json!({
        "project": project,
        "task": task,
        "agent": agent,
        "dispatch_digest": reference_digest(reference),
        "claim": claim.to_string(),
    });
    (claim_key(project, task), v.to_string().into_bytes())
}

/// [`held_key`] for the claim's record: `project`'s own key, or a former id's where the row was written under it (ADR-0189).
fn held_claim_key<E>(
    project: &str,
    task: &str,
    mut held: impl FnMut(&str) -> Result<bool, E>,
) -> Result<(String, String), E> {
    let own = claim_key(project, task);
    if held(&own)? {
        return Ok((own, project.to_string()));
    }
    for former in agora_core::former_ids(project) {
        let k = claim_key(&former, task);
        if held(&k)? {
            return Ok((k, former));
        }
    }
    Ok((own, project.to_string()))
}

fn claim_record(
    store: &SqliteStore,
    project: &str,
    task: &str,
) -> Result<Option<Value>, StoreError> {
    let (k, id) = held_claim_key(project, task, |k| {
        Ok::<_, StoreError>(store.setting(k)?.is_some())
    })?;
    let Some(bytes) = store.setting(&k)? else {
        return Ok(None);
    };
    Ok(serde_json::from_slice::<Value>(&bytes)
        .ok()
        .filter(|v| v["project"] == id.as_str() && v["task"] == task))
}

/// t-18528: the revision of the claim of `task` in `project` that `agent` made with the reference of `digest` (SHA-256, in hex), as
/// [`claim_row`] recorded it. Whether that claim still holds the card is the release's to check.
pub(crate) fn unanswered_claim(
    store: &SqliteStore,
    project: &str,
    task: &str,
    digest: &str,
    agent: &str,
) -> Result<Option<u64>, StoreError> {
    Ok(claim_record(store, project, task)?
        .filter(|v| v["agent"] == agent && v["dispatch_digest"].as_str() == Some(digest))
        .and_then(|v| v["claim"].as_str()?.parse().ok()))
}

/// t-18528: the agent [`claim_row`] names for `task` in `project`: what the hub tidies when the task changes hands.
pub(crate) fn claim_agent(
    store: &SqliteStore,
    project: &str,
    task: &str,
) -> Result<Option<String>, StoreError> {
    Ok(claim_record(store, project, task)?.and_then(|v| v["agent"].as_str().map(str::to_string)))
}

/// t-18528: the record of `task`'s claim goes (the claim was given back, or the card changed hands), also one kept under a former id of
/// the project (ADR-0189).
pub(crate) fn forget_claim(
    store: &SqliteStore,
    project: &str,
    task: &str,
) -> Result<(), StoreError> {
    store.remove_setting(&claim_key(project, task))?;
    for former in agora_core::former_ids(project) {
        store.remove_setting(&claim_key(&former, task))?;
    }
    Ok(())
}

/// `task`'s provenance in `project`, if one is kept.
pub fn get(
    store: &SqliteStore,
    project: &str,
    task: &str,
) -> Result<Option<Provenance>, StoreError> {
    let (k, id) = held_key(project, task, |k| {
        Ok::<_, StoreError>(store.setting(k)?.is_some())
    })?;
    let Some(bytes) = store.setting(&k)? else {
        return Ok(None);
    };
    Ok(parse_provenance(&bytes, &id, task))
}

fn parse_provenance(bytes: &[u8], project: &str, task: &str) -> Option<Provenance> {
    let v = serde_json::from_slice::<Value>(bytes).ok()?;
    if v["project"] != project || v["task"] != task {
        return None;
    }
    let text = |k: &str| v[k].as_str().map(str::to_string);
    let run = text("run").and_then(|h| {
        let bytes: Vec<u8> = (0..h.len())
            .step_by(2)
            .filter_map(|i| h.get(i..i + 2).and_then(|b| u8::from_str_radix(b, 16).ok()))
            .collect();
        <[u8; 16]>::try_from(bytes.as_slice()).ok()
    });
    match (text("user"), text("agent"), run) {
        (Some(user), Some(agent), Some(run)) => Some(Provenance {
            user,
            agent,
            run,
            verified: v["verified"] == true,
            by_leader: v["by_leader"] == true,
        }),
        _ => None,
    }
}

/// Marks `task`'s provenance verified (the dispatch's answer came back done).
pub fn verify(store: &SqliteStore, project: &str, task: &str) -> Result<(), StoreError> {
    use rusqlite::OptionalExtension;
    let mut conn = store.lock()?;
    let tx = crate::store::write_tx(&mut conn)?;
    let (k, id) = held_in(&tx, project, task)?;
    let bytes: Option<Vec<u8>> = tx
        .query_row("SELECT value FROM settings WHERE key = ?1", [&k], |r| {
            r.get(0)
        })
        .optional()?;
    if let Some(mut p) = bytes
        .as_deref()
        .and_then(|b| parse_provenance(b, &id, task))
    {
        p.verified = true;
        let (k, v) = row(&id, task, &p);
        tx.execute(
            "INSERT INTO settings(key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            rusqlite::params![k, v],
        )?;
    }
    tx.commit()?;
    Ok(())
}

/// Forgets `task`'s provenance (the dispatch failed, or the claim it named is no longer the task's), with any kept under the project's
/// former ids (ADR-0189), so none is read again later.
pub fn forget(store: &SqliteStore, project: &str, task: &str) -> Result<(), StoreError> {
    forget_provenance(store, project, task)?;
    // t-18528: and the record that names its claim for a give-back.
    forget_claim(store, project, task)
}

/// t-18985: removes only provenance; a legacy claim may have just stored its own independent release record in the same commit.
pub(crate) fn forget_provenance(
    store: &SqliteStore,
    project: &str,
    task: &str,
) -> Result<(), StoreError> {
    store.remove_setting(&key(project, task))?;
    for former in agora_core::former_ids(project) {
        store.remove_setting(&key(&former, task))?;
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_reference_is_used_once_by_the_claim_it_was_issued_for_and_its_answer_decides() {
        let r = DispatchRefs::default();
        let t0 = Instant::now();
        let a = r.issue("eda", "p", "t1", "n1", "a1", t0).unwrap();
        assert_eq!(a.len(), REF_LEN);
        // Another node, project, task or agent: nothing.
        assert_eq!(r.consume(&a, "n2", "p", "t1", "a1", t0), None);
        assert_eq!(r.consume(&a, "n1", "q", "t1", "a1", t0), None);
        assert_eq!(r.consume(&a, "n1", "p", "t2", "a1", t0), None);
        assert_eq!(r.consume(&a, "n1", "p", "t1", "a2", t0), None);
        assert_eq!(r.consume(&[0; REF_LEN], "n1", "p", "t1", "a1", t0), None);
        assert_eq!(
            r.consume(&a, "n1", "p", "t1", "a1", t0).as_deref(),
            Some("eda")
        );
        assert_eq!(r.consume(&a, "n1", "p", "t1", "a1", t0), None, "once");
        assert_eq!(
            r.answered(&a, true),
            Answered::Verify {
                project: "p".into(),
                task: "t1".into()
            }
        );
        assert_eq!(r.answered(&a, true), Answered::Nothing, "spent");
        // A failed answer drops the claim's provenance; one with no claim does nothing.
        let b = r.issue("eda", "p", "t2", "n1", "a1", t0).unwrap();
        r.consume(&b, "n1", "p", "t2", "a1", t0).unwrap();
        assert_eq!(
            r.answered(&b, false),
            Answered::Drop {
                project: "p".into(),
                task: "t2".into()
            }
        );
        let c = r.issue("eda", "p", "t3", "n1", "a1", t0).unwrap();
        assert_eq!(r.answered(&c, true), Answered::Nothing);
        // Expired: nothing.
        let d = r.issue("eda", "p", "t4", "n1", "a1", t0).unwrap();
        assert_eq!(r.consume(&d, "n1", "p", "t4", "a1", t0 + ISSUED_FOR), None);
    }

    /// A test database's path; the file and its `-wal`/`-shm` go when the test ends. Each test binds it before the store, so the
    /// store has closed by then. Before, every run left `agora-{prov,f384}-*.db-wal`/`-shm` in the temp folder.
    struct Db(std::path::PathBuf);

    impl Db {
        fn at(name: String) -> Self {
            let db = Self(std::env::temp_dir().join(name));
            db.remove();
            db
        }

        fn remove(&self) {
            for ext in ["", "-wal", "-shm"] {
                let mut p = self.0.as_os_str().to_owned();
                p.push(ext);
                let _ = std::fs::remove_file(p);
            }
        }
    }

    impl std::ops::Deref for Db {
        type Target = std::path::PathBuf;
        fn deref(&self) -> &std::path::PathBuf {
            &self.0
        }
    }

    impl Drop for Db {
        fn drop(&mut self) {
            self.remove();
        }
    }

    #[test]
    fn provenance_rows_round_trip_and_name_their_own_task() {
        let path = Db::at(format!("agora-prov-{}.db", std::process::id()));
        let s = SqliteStore::open(&path).unwrap();
        let p = Provenance {
            user: "eda".into(),
            agent: "n1/a1".into(),
            run: [7; 16],
            verified: false,
            by_leader: false,
        };
        let (k, v) = row("p", "t1", &p);
        s.set_setting(&k, &v).unwrap();
        assert_eq!(get(&s, "p", "t1").unwrap(), Some(p.clone()));
        assert_eq!(get(&s, "p", "t2").unwrap(), None);
        verify(&s, "p", "t1").unwrap();
        assert!(get(&s, "p", "t1").unwrap().unwrap().verified);
        forget(&s, "p", "t1").unwrap();
        assert_eq!(get(&s, "p", "t1").unwrap(), None);
    }

    /// ADR-0189: a task's provenance kept before the project's repository moved is the task's under the new id: read, verified,
    /// settled and dropped there, under the key it was kept under; the new id's own row wins, and dropping it drops both.
    #[test]
    fn provenance_kept_under_a_moved_projects_old_id_is_the_tasks_under_its_new_one() {
        let s = SqliteStore::open_in_memory().unwrap();
        let root = "0123456789abcdef0123456789abcdef01234567";
        let (old, new) = (
            format!("github.com/ersinkoc/agora#{root}"),
            format!("github.com/agorawing/agora#{root}"),
        );
        let p = Provenance {
            user: "eda".into(),
            agent: "n1/a1".into(),
            run: [7; 16],
            verified: false,
            by_leader: false,
        };
        let (k, v) = row(&old, "t1", &p);
        s.set_setting(&k, &v).unwrap();
        assert_eq!(get(&s, &new, "t1").unwrap(), Some(p.clone()));
        assert_eq!(kept_key(&s, &new, "t1").unwrap(), k);
        verify(&s, &new, "t1").unwrap();
        assert!(get(&s, &new, "t1").unwrap().unwrap().verified);
        assert!(
            s.setting(&key(&new, "t1")).unwrap().is_none(),
            "kept where it was"
        );

        let reference = [3; REF_LEN];
        let (k, v) = bound_row(&old, "t2", &p, &reference);
        s.set_setting(&k, &v).unwrap();
        settle_bound(&s, &new, "t2", &reference, true).unwrap();
        assert!(get(&s, &new, "t2").unwrap().unwrap().verified);
        settle_bound(&s, &new, "t2", &reference, false).unwrap();
        assert_eq!(get(&s, &new, "t2").unwrap(), None);

        let mine = Provenance {
            user: "ada".into(),
            ..p.clone()
        };
        let (k, v) = row(&new, "t1", &mine);
        s.set_setting(&k, &v).unwrap();
        assert_eq!(
            get(&s, &new, "t1").unwrap(),
            Some(mine),
            "the new id's own row wins"
        );
        forget(&s, &new, "t1").unwrap();
        assert_eq!(get(&s, &new, "t1").unwrap(), None, "both dropped");
        assert!(s.setting(&key(&old, "t1")).unwrap().is_none());
    }

    #[test]
    fn late_answer_cannot_settle_the_replacement_claims_provenance() {
        let store = SqliteStore::open_in_memory().unwrap();
        let new = Provenance {
            user: "second".into(),
            agent: "n/a".into(),
            run: [7; 16],
            verified: false,
            by_leader: false,
        };
        let earlier = [1; REF_LEN];
        let current = [2; REF_LEN];
        let (key, bytes) = bound_row("p", "t1", &new, &current);
        store.set_setting(&key, &bytes).unwrap();
        settle_bound(&store, "p", "t1", &earlier, true).unwrap();
        settle_bound(&store, "p", "t1", &earlier, false).unwrap();
        assert_eq!(get(&store, "p", "t1").unwrap(), Some(new));
        settle_bound(&store, "p", "t1", &current, true).unwrap();
        assert!(get(&store, "p", "t1").unwrap().unwrap().verified);
    }

    #[test]
    fn f384_verify_inside_write_tx_respects_forget() {
        let path = Db::at(format!("agora-f384-{}.db", std::process::id()));
        let s = SqliteStore::open(&path).unwrap();
        verify(&s, "p", "t1").unwrap();
        assert_eq!(get(&s, "p", "t1").unwrap(), None);
        let p = Provenance {
            user: "u".into(),
            agent: "a".into(),
            run: [7; 16],
            verified: false,
            by_leader: false,
        };
        let (k, v) = row("p", "t1", &p);
        s.set_setting(&k, &v).unwrap();
        verify(&s, "p", "t1").unwrap();
        assert!(get(&s, "p", "t1").unwrap().unwrap().verified);
    }
}
