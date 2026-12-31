//! A frozen board snapshot and the authenticated destination's durable outcome.

use super::{invalid, LocalBoards, Row, State};
use agora_core::{AgentId, TaskId};
use agora_mesh::broker::{LiveLeaseBatch, Mesh, MAX_HANDOVER_LEASES, MAX_HANDOVER_TASKS};
use agora_protocol::v1::{
    BoardJoinCommit, BoardJoinLeaseBatch, BoardJoinOutcome, BoardJoinTaskState, BoardJoinTaskV2,
    BoardJoinV2, BoardJoinV2Result, LocalTaskBoardState, TaskAnchor, TaskReview,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use prost::Message;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, io};

const MAX_SNAPSHOT_BYTES: usize = agora_protocol::frame::DEFAULT_MAX_PAYLOAD - 4096;
/// ADR-0155 (t-2931 slice 3d-3, agora-ac's P2): how long a refused team is not offered again unchanged.
pub(super) const REFUSED_TEAM_BACKOFF_MS: u64 = 60 * 60 * 1000;

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Transfer {
    pub(super) authority: [u8; 32],
    pub(super) project: String,
    pub(super) id: [u8; 16],
    snapshot: String,
    reserve: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    outcome: Option<String>,
}

impl Transfer {
    /// t-6162: a promotion of `project` still waiting for its outcome, for a test.
    #[cfg(test)]
    pub(super) fn pending_for_test(project: &str) -> Self {
        Self {
            authority: [7; 32],
            project: project.to_owned(),
            id: [9; 16],
            snapshot: String::new(),
            reserve: 0,
            outcome: None,
        }
    }
}

pub(in crate::mesh_server) struct PreparedTransfer {
    pub(crate) snapshot: BoardJoinV2Result,
}

impl PreparedTransfer {
    pub(crate) fn lease_ids(
        &self,
        commit: &BoardJoinCommit,
    ) -> std::collections::BTreeMap<String, (AgentId, String)> {
        let owners: std::collections::BTreeMap<_, _> = self
            .snapshot
            .leases
            .iter()
            .map(|batch| (batch.lease_id.as_str(), batch.agent_id.as_str()))
            .collect();
        commit
            .lease_ids
            .iter()
            .filter_map(|pair| {
                let owner = owners.get(pair.source_lease_id.as_str())?;
                Some((
                    pair.source_lease_id.clone(),
                    (AgentId::new(*owner), pair.shared_lease_id.clone()),
                ))
            })
            .collect()
    }
}

impl LocalBoards {
    /// t-15709: marks `project` as being handed over (`on`), or ends that mark.
    pub(in crate::mesh_server) fn set_handing_over(&mut self, project: &str, on: bool) {
        if on {
            self.handing_over.insert(project.to_owned());
        } else {
            self.handing_over.remove(project);
        }
    }

    /// t-15709: whether a hand-over of `project` is being prepared (no give starts then).
    pub(in crate::mesh_server) fn handing_over(&self, project: &str) -> bool {
        self.handing_over.contains(project)
    }

    pub(in crate::mesh_server) fn board_state(&self, project: &str) -> LocalTaskBoardState {
        self.transfer_states
            .get(project)
            .map_or(LocalTaskBoardState::Writable, |&(state, _)| state)
    }

    pub(in crate::mesh_server) fn project_writable(&self, project: &str) -> bool {
        !self.failed
            && self.projects.contains(project)
            && self.board_state(project) == LocalTaskBoardState::Writable
    }

    pub(in crate::mesh_server) fn promoted_projects(&self) -> impl Iterator<Item = &str> {
        self.transfer_states
            .iter()
            .filter(|(_, (state, _))| *state == LocalTaskBoardState::Promoted)
            .map(|(project, _)| project.as_str())
    }

    pub(in crate::mesh_server) fn promoted_lease_ids(
        &self,
        project: &str,
    ) -> std::collections::BTreeMap<String, (AgentId, String)> {
        self.transfers
            .iter()
            .rev()
            .filter(|entry| entry.project == project)
            .find_map(|entry| {
                let outcome = entry.outcome().ok()??;
                (outcome.outcome() == BoardJoinOutcome::Accepted).then(|| {
                    entry
                        .snapshot()
                        .map(|snapshot| PreparedTransfer { snapshot }.lease_ids(&outcome))
                        .unwrap_or_default()
                })
            })
            .unwrap_or_default()
    }

    /// t-6162: whether a promotion of `project` is still waiting for its outcome (retention removes none of its cards meanwhile).
    pub(super) fn transfer_pending(&self, project: &str) -> bool {
        self.transfers
            .iter()
            .any(|entry| entry.project == project && entry.outcome.is_none())
    }

    fn account_for_transfers(&mut self) -> io::Result<()> {
        self.transfer_bytes = if self.transfers.is_empty() {
            0
        } else {
            b",\"transfers\":".len()
                + serde_json::to_vec(&self.transfers)
                    .map_err(io::Error::other)?
                    .len()
        };
        self.transfer_reserve = self
            .transfers
            .iter()
            .filter(|entry| entry.outcome.is_none())
            .map(|entry| entry.reserve)
            .sum();
        Ok(())
    }

    pub(super) fn restore_transfers(
        &mut self,
        transfers: Vec<Transfer>,
        mesh: &mut Mesh,
    ) -> io::Result<()> {
        let mut ids = BTreeSet::new();
        let now = crate::mesh_server::now_ms();
        for transfer in &transfers {
            if !self.projects.contains(&transfer.project)
                || !ids.insert(transfer.id)
                || self.transfer_states.contains_key(&transfer.project)
            {
                return Err(invalid());
            }
            transfer.valid(&self.node, self.revision)?;
            let project = &transfer.project;
            match transfer.outcome()? {
                None => {
                    let snapshot = transfer.snapshot()?;
                    self.transfer_states.insert(
                        project.clone(),
                        (LocalTaskBoardState::Frozen, snapshot.board_revision),
                    );
                    for batch in snapshot.leases {
                        let grant = LiveLeaseBatch {
                            id: batch.lease_id,
                            holder: AgentId::new(batch.agent_id),
                            paths: batch.paths,
                            expires_at_ms: batch.expires_at_ms,
                        };
                        if !mesh.restore_lease_batch(project, &grant, now) {
                            return Err(invalid());
                        }
                    }
                }
                Some(outcome) if outcome.outcome() == BoardJoinOutcome::Accepted => {
                    if self
                        .committed_rows
                        .values()
                        .any(|row| row.project == *project)
                    {
                        return Err(invalid());
                    }
                    self.transfer_states.insert(
                        project.clone(),
                        (LocalTaskBoardState::Promoted, self.revision),
                    );
                }
                _ => {}
            }
        }
        self.transfers = transfers;
        self.account_for_transfers()
    }

    /// The cards of `project` a join carries (t-10607), without the reviews a flow closed (t-18374: no agent reported them, which the shared
    /// board does not take, and nothing goes on from them): all of them when they fit `MAX_HANDOVER_TASKS`; else every card not done, the done
    /// cards a card not done depends on, is a child of or reviews, the flow run's and the receipt cards (as retention keeps them), and
    /// the newest of the other done ones up to the cap, the older done ones left out as retention would remove them (a kept done card's
    /// link to one of them is dropped by [`without_gone_links`]). More cards than the cap even without the other done ones: refused,
    /// as before.
    fn handover_rows(&self, project: &str) -> io::Result<Vec<&Row>> {
        let rows: Vec<&Row> = self
            .committed_rows
            .values()
            .filter(|row| row.project == *project && !row.is_closed_review())
            .collect();
        if rows.len() <= MAX_HANDOVER_TASKS {
            return Ok(rows);
        }
        let live = |row: &Row| row.state != State::Done;
        let needed: BTreeSet<&str> = rows
            .iter()
            .copied()
            .filter(|row| live(row))
            .flat_map(|row| {
                row.dependencies
                    .iter()
                    .chain(row.parents.iter())
                    .chain(row.reviews.iter())
            })
            .map(String::as_str)
            .collect();
        let protected =
            self.with_receipts(project, self.flow_run_cards(project).into_iter().collect());
        let mut kept: BTreeSet<&str> = rows
            .iter()
            .filter(|row| {
                live(row)
                    || needed.contains(row.id.as_str())
                    || protected.contains(&TaskId::new(row.id.as_str()))
            })
            .map(|row| row.id.as_str())
            .collect();
        if kept.len() > MAX_HANDOVER_TASKS {
            return Err(invalid());
        }
        let mut rest: Vec<&Row> = rows
            .iter()
            .copied()
            .filter(|row| !kept.contains(row.id.as_str()))
            .collect();
        // Newest first: by when each became done (the node's board revision), then by task number.
        rest.sort_by_key(|row| {
            std::cmp::Reverse((
                self.done_at(&TaskId::new(row.id.as_str())),
                super::task_number(&row.id),
            ))
        });
        kept.extend(
            rest.iter()
                .take(MAX_HANDOVER_TASKS - kept.len())
                .map(|row| row.id.as_str()),
        );
        Ok(rows
            .into_iter()
            .filter(|row| kept.contains(row.id.as_str()))
            .collect())
    }

    // `hub_teams` is the link's agreement (ADR-0155 3d-3), read by the caller under its own flag, not board state.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::mesh_server) fn prepare_transfer(
        &mut self,
        request: &BoardJoinV2,
        authority: [u8; 32],
        hub_teams: bool,
        mesh: &std::sync::Mutex<agora_mesh::broker::Mesh>,
        active_run: impl Fn(&AgentId) -> io::Result<Option<[u8; 16]>>,
        redact: impl Fn(&mut String, usize),
        now_ms: u64,
    ) -> io::Result<BoardJoinV2Result> {
        let project = &request.project_id;
        let id: [u8; 16] = request
            .transfer_id
            .as_slice()
            .try_into()
            .map_err(|_| invalid())?;
        if self.failed || !self.projects.contains(project) {
            return Err(invalid());
        }
        if let Some(transfer) = self.transfers.iter().find(|entry| entry.id == id) {
            return if transfer.authority == authority && transfer.project == *project {
                transfer.snapshot()
            } else {
                Err(invalid())
            };
        }
        if !self.project_writable(project) {
            return Err(invalid());
        }
        // ADR-0155: a project on this board for its team only (Review off) is never handed over (the join keeps the Review setting,
        // and the hub joins only Review projects). One with a team (a positive version, also with every role cleared) or a review
        // link hands over its frozen team and links with its cards (field 7, field 15), but only to a hub that agreed on `team.v1`
        // (t-2931 slice 3d-3): to another one the join waits here, so its cards never leave without the team and no link is dropped.
        // ProjectTeam cannot carry specialist assignments. Keep the whole board
        // here until both sides support a lossless handover.
        if self
            .teams
            .get(project.as_str())
            .is_some_and(|t| t.definitions().next().is_some())
        {
            return Err(invalid());
        }
        let team = self
            .teams
            .get(project.as_str())
            .filter(|team| team.version() > 0)
            .map(|team| crate::mesh_server::team_writer::project_team(project, &self.node, team));
        let links = self
            .committed_rows
            .values()
            .any(|row| row.project == *project && row.reviews.is_some());
        if self.review_off.contains(project) || (!hub_teams && (team.is_some() || links)) {
            return Err(invalid());
        }
        // A hub that refused this very team likely refuses it again (no reason comes with a refusal, and the hub's board may already
        // write a team of the project): the same team is offered again only after a backoff, or at once once it changes, rather than
        // freezing the board at each revision for nothing. A passing refusal (a lease conflict, the other machine gone) ends with it.
        // The backoff counts from the hub's time of the refusal or from when this node first found it, whichever is earlier, so a hub
        // clock running ahead never stretches it (t-3669).
        if let Some((refused, decided_at_ms, refused_id)) = self.refused_team(project)? {
            let transfers = &self.transfers;
            self.refusals_seen
                .retain(|id, _| transfers.iter().any(|transfer| transfer.id == *id));
            let seen = *self.refusals_seen.entry(refused_id).or_insert(now_ms);
            if team.is_some()
                && refused == team
                && now_ms
                    < decided_at_ms
                        .min(seen)
                        .saturating_add(REFUSED_TEAM_BACKOFF_MS)
            {
                return Err(invalid());
            }
        }
        let (next, limits, grants) = {
            let mesh = mesh.lock().unwrap_or_else(|e| e.into_inner());
            (
                mesh.next_id(),
                mesh.limits(),
                mesh.live_lease_batches(project, now_ms),
            )
        };
        let rows = self.handover_rows(project)?;
        let tasks = without_gone_links(
            rows.into_iter()
                .map(|row| task(row, &active_run, &redact, limits))
                .collect::<io::Result<_>>()?,
        );
        let leases = grants
            .into_iter()
            .map(|grant| {
                let run = active_run(&grant.holder)?.ok_or_else(invalid)?;
                Ok(lease(
                    grant.id,
                    &grant.holder,
                    run,
                    grant.paths,
                    grant.expires_at_ms,
                ))
            })
            .collect::<io::Result<_>>()?;
        let snapshot = BoardJoinV2Result {
            transfer_id: id.to_vec(),
            source_node_id: self.node.clone(),
            project_id: project.clone(),
            board_revision: self.revision.checked_add(1).ok_or_else(invalid)?,
            tasks,
            leases,
            team,
        };
        let transfer = Transfer::prepare(authority, id, &snapshot)?;
        self.transfers.push(transfer);
        let old_accounting = (self.transfer_bytes, self.transfer_reserve);
        let saved = self
            .account_for_transfers()
            .and_then(|()| self.commit_rows(next, self.committed_rows.values().cloned().collect()));
        if let Err(error) = saved {
            self.transfers.pop();
            (self.transfer_bytes, self.transfer_reserve) = old_accounting;
            return Err(error);
        }
        self.transfer_states.insert(
            project.clone(),
            (LocalTaskBoardState::Frozen, self.revision),
        );
        self.dirty_projects.insert(project.clone());
        Ok(snapshot)
    }

    /// The team handed over in `project`'s last refused transfer (`None` inside when it carried none), with the hub's time of the
    /// refusal and the transfer's id.
    #[allow(clippy::type_complexity)]
    fn refused_team(
        &self,
        project: &str,
    ) -> io::Result<Option<(Option<agora_protocol::v1::ProjectTeam>, u64, [u8; 16])>> {
        for transfer in self.transfers.iter().rev() {
            if transfer.project != project {
                continue;
            }
            if let Some(outcome) = transfer.outcome()? {
                if outcome.outcome() == BoardJoinOutcome::Refused {
                    return Ok(Some((
                        transfer.snapshot()?.team,
                        outcome.decided_at_ms,
                        transfer.id,
                    )));
                }
            }
        }
        Ok(None)
    }

    // The returned rows are used for notifications and legacy-lease bookkeeping
    // solely on the first successful commit of this exact outcome.
    pub(in crate::mesh_server) fn commit_transfer(
        &mut self,
        commit: &BoardJoinCommit,
        authority: [u8; 32],
        mesh: &std::sync::Mutex<agora_mesh::broker::Mesh>,
    ) -> io::Result<Option<PreparedTransfer>> {
        let project = &commit.project_id;
        if self.failed {
            return Err(invalid());
        }
        let index = self
            .transfers
            .iter()
            .position(|entry| {
                entry.authority == authority
                    && entry.project == *project
                    && entry.id == commit.transfer_id.as_slice()
            })
            .ok_or_else(invalid)?;
        let transfer = &self.transfers[index];
        let ready = transfer.record(commit)?;
        if transfer.outcome()?.is_some() {
            return Ok(None);
        }
        let snapshot = transfer.snapshot()?;
        let accepted = commit.outcome() == BoardJoinOutcome::Accepted;
        // ADR-0155 (t-2931 slice 3d-3): the hub installed the frozen team; a team store that no longer holds exactly it (a restored
        // file) cannot be dropped as handed over. The commit is refused and the board stays frozen: the hub holds the team now.
        let frozen_team = self
            .teams
            .get(project.as_str())
            .filter(|team| team.version() > 0)
            .map(|team| crate::mesh_server::team_writer::project_team(project, &self.node, team));
        if accepted
            && (frozen_team != snapshot.team
                || self
                    .teams
                    .get(project.as_str())
                    .is_some_and(|t| t.definitions().next().is_some()))
        {
            return Err(invalid());
        }
        let (next, mut candidate) = {
            let active = mesh.lock().unwrap_or_else(|e| e.into_inner());
            (
                active.next_id(),
                (!accepted).then(|| active.stage_project_tasks(project)),
            )
        };
        let mut rows: Vec<_> = self
            .committed_rows
            .values()
            .filter(|row| row.project != *project)
            .cloned()
            .collect();
        if let Some(candidate) = candidate.as_mut() {
            candidate.release_orphans();
            rows.extend(
                candidate
                    .export_tasks()
                    .1
                    .into_iter()
                    .map(|task| self.row_with_anchor(task, None)),
            );
        }
        let before = self.transfers.clone();
        self.transfers[index] = ready;
        if !accepted {
            self.transfers.retain(|entry| {
                entry.project != *project
                    || entry.id.as_slice() == commit.transfer_id.as_slice()
                    || entry
                        .outcome()
                        .ok()
                        .flatten()
                        .is_none_or(|outcome| outcome.outcome() != BoardJoinOutcome::Refused)
            });
        }
        let old_accounting = (self.transfer_bytes, self.transfer_reserve);
        // The handed-over team leaves this board in the same write as its cards, and its flow with it (ADR-0169: a shared project's
        // flow is the hub's; the owner enables one there).
        let (old_team, old_flow) = if accepted {
            (
                self.teams.remove(project.as_str()),
                self.flows.remove(project.as_str()),
            )
        } else {
            (None, None)
        };
        if let Err(error) = self
            .account_for_transfers()
            .and_then(|()| self.commit_rows(next, rows))
        {
            self.transfers = before;
            (self.transfer_bytes, self.transfer_reserve) = old_accounting;
            if let Some(team) = old_team {
                self.teams.insert(project.clone(), team);
            }
            if let Some(flow) = old_flow {
                self.flows.insert(project.clone(), flow);
            }
            return Err(error);
        }
        if accepted {
            // The hub writes it now: the broker forgets it and no change of it queued here is sent.
            mesh.lock()
                .unwrap_or_else(|e| e.into_inner())
                .install_team(project, Default::default());
            self.team_events.retain(|event| match event {
                agora_protocol::v1::event::Body::TeamChanged(change) => {
                    change.project_id != *project
                }
                agora_protocol::v1::event::Body::FlowChanged(change) => {
                    change.project_id != *project
                }
                _ => true,
            });
        }
        if let Some(candidate) = candidate {
            mesh.lock()
                .unwrap_or_else(|e| e.into_inner())
                .publish_project_tasks(project, candidate);
            self.transfer_states.remove(project);
        } else {
            self.transfer_states.insert(
                project.clone(),
                (LocalTaskBoardState::Promoted, self.revision),
            );
        }
        self.dirty_projects.insert(project.clone());
        Ok(Some(PreparedTransfer { snapshot }))
    }
}

impl Transfer {
    pub(super) fn prepare(
        authority: [u8; 32],
        id: [u8; 16],
        snapshot: &BoardJoinV2Result,
    ) -> io::Result<Self> {
        if snapshot.transfer_id != id
            || snapshot.tasks.len() > MAX_HANDOVER_TASKS
            || snapshot
                .leases
                .iter()
                .map(|lease| lease.paths.len())
                .sum::<usize>()
                > MAX_HANDOVER_LEASES
            || snapshot.encoded_len() > MAX_SNAPSHOT_BYTES
        {
            return Err(invalid());
        }
        Ok(Self {
            authority,
            project: snapshot.project_id.clone(),
            id,
            snapshot: STANDARD.encode(snapshot.encode_to_vec()),
            // Room for the mapping and its envelope even if another local
            // project fills the remaining file before Commit arrives.
            reserve: 1024 + (snapshot.tasks.len() + snapshot.leases.len()) * 128,
            outcome: None,
        })
    }

    pub(super) fn snapshot(&self) -> io::Result<BoardJoinV2Result> {
        let bytes = STANDARD.decode(&self.snapshot).map_err(|_| invalid())?;
        if bytes.len() > MAX_SNAPSHOT_BYTES {
            return Err(invalid());
        }
        BoardJoinV2Result::decode(bytes.as_slice()).map_err(|_| invalid())
    }

    pub(super) fn outcome(&self) -> io::Result<Option<BoardJoinCommit>> {
        self.outcome
            .as_ref()
            .map(|outcome| {
                let bytes = STANDARD.decode(outcome).map_err(|_| invalid())?;
                BoardJoinCommit::decode(bytes.as_slice()).map_err(|_| invalid())
            })
            .transpose()
    }

    pub(super) fn record(&self, commit: &BoardJoinCommit) -> io::Result<Self> {
        if commit.project_id != self.project
            || commit.transfer_id != self.id
            || commit.decided_at_ms == 0
        {
            return Err(invalid());
        }
        if let Some(recorded) = self.outcome()? {
            return (recorded == *commit)
                .then_some(self.clone())
                .ok_or_else(invalid);
        }
        match commit.outcome() {
            BoardJoinOutcome::Accepted => {
                let snapshot = self.snapshot()?;
                let from: BTreeSet<_> = snapshot
                    .tasks
                    .iter()
                    .map(|row| row.task_id.as_str())
                    .collect();
                let mut to = BTreeSet::new();
                let mut mapped = BTreeSet::new();
                for pair in &commit.task_ids {
                    if super::task_number(&pair.shared_task_id).is_none()
                        || !to.insert(pair.shared_task_id.as_str())
                        || !mapped.insert(pair.source_task_id.as_str())
                    {
                        return Err(invalid());
                    }
                }
                if mapped != from {
                    return Err(invalid());
                }
                let source_leases: BTreeSet<_> = snapshot
                    .leases
                    .iter()
                    .map(|batch| batch.lease_id.as_str())
                    .collect();
                let mut from_leases = BTreeSet::new();
                let mut to_leases = BTreeSet::new();
                for pair in &commit.lease_ids {
                    if !source_leases.contains(pair.source_lease_id.as_str())
                        || !from_leases.insert(pair.source_lease_id.as_str())
                        || !to_leases.insert(pair.shared_lease_id.as_str())
                        || !lease_id(&pair.shared_lease_id)
                    {
                        return Err(invalid());
                    }
                }
                if snapshot.leases.iter().any(|batch| {
                    batch.expires_at_ms > commit.decided_at_ms
                        && !from_leases.contains(batch.lease_id.as_str())
                }) {
                    return Err(invalid());
                }
            }
            BoardJoinOutcome::Refused
                if commit.task_ids.is_empty() && commit.lease_ids.is_empty() => {}
            _ => return Err(invalid()),
        }
        let mut transfer = self.clone();
        transfer.outcome = Some(STANDARD.encode(commit.encode_to_vec()));
        Ok(transfer)
    }

    pub(super) fn valid(&self, node: &str, through_revision: u64) -> io::Result<()> {
        let snapshot = self.snapshot()?;
        if snapshot.transfer_id != self.id
            || snapshot.project_id != self.project
            || snapshot.source_node_id != node
            || snapshot.board_revision == 0
            || snapshot.board_revision > through_revision
        {
            return Err(invalid());
        }
        let verified = Self::prepare(self.authority, self.id, &snapshot)?;
        if verified.reserve != self.reserve {
            return Err(invalid());
        }
        if let Some(outcome) = self.outcome()? {
            verified.record(&outcome)?;
        }
        Ok(())
    }
}

fn lease_id(id: &str) -> bool {
    id.strip_prefix("l-")
        .and_then(|n| n.parse::<u64>().ok())
        .is_some_and(|n| n != 0 && id == format!("l-{n}"))
}

/// t-6162 follow-up: a done card's links to cards the join does not bring are left out. Retention removes a done card only when no
/// card that is not done links to it, so only a done card can hold such a link: the done child of a trimmed parent, or a done card
/// whose dependency or reviewed card was trimmed. Nothing waits on a done card, and the hub refuses a join whole for one link it cannot
/// map. A card that is not done keeps its links as they are: one that pointed at a missing card is not a state retention makes, and the
/// hub's refusal then says so.
pub(super) fn without_gone_links(mut tasks: Vec<BoardJoinTaskV2>) -> Vec<BoardJoinTaskV2> {
    let ids: BTreeSet<String> = tasks.iter().map(|t| t.task_id.clone()).collect();
    for task in tasks
        .iter_mut()
        .filter(|t| t.state == BoardJoinTaskState::Done as i32)
    {
        if task
            .parent_task_id
            .as_ref()
            .is_some_and(|p| !ids.contains(p))
        {
            task.parent_task_id = None;
        }
        task.depends_on.retain(|d| ids.contains(d));
        if task.reviews.as_ref().is_some_and(|r| !ids.contains(r)) {
            task.reviews = None;
        }
    }
    tasks
}

pub(super) fn task(
    row: &Row,
    active_run: impl Fn(&AgentId) -> io::Result<Option<[u8; 16]>>,
    redact: impl Fn(&mut String, usize),
    limits: agora_mesh::broker::Limits,
) -> io::Result<BoardJoinTaskV2> {
    let anchor = row
        .anchor
        .as_ref()
        .map(|anchor| TaskAnchor::decode(anchor.as_slice()))
        .transpose()
        .map_err(|_| invalid())?;
    let (state, owner_run_id) = match &row.state {
        State::Open => (BoardJoinTaskState::Open, Vec::new()),
        State::Claimed => (
            BoardJoinTaskState::Claimed,
            row.owner
                .as_deref()
                .map(|owner| active_run(&AgentId::new(owner)))
                .transpose()?
                .flatten()
                .filter(|run| {
                    anchor
                        .as_ref()
                        .and_then(|anchor| anchor.context.as_ref())
                        .is_some_and(|context| context.run_id == *run)
                })
                .map_or_else(Vec::new, |run| run.to_vec()),
        ),
        State::Review => (BoardJoinTaskState::Review, Vec::new()),
        State::Done => (BoardJoinTaskState::Done, Vec::new()),
    };
    let review = row
        .review
        .as_ref()
        .map(|report| TaskReview::decode(report.metadata.as_slice()))
        .transpose()
        .map_err(|_| invalid())?;
    let mut task = BoardJoinTaskV2 {
        // ADR-0155 (t-2931 slice 3d-3): the task this one reviews, by its id on this board; the hub maps it as `parent_task_id`.
        reviews: row.reviews.clone(),
        fields: row.task_fields()?,
        task_id: row.id.clone(),
        title: row.title.clone(),
        detail: row.detail.clone(),
        creator_agent_id: row.creator.clone().unwrap_or_default(),
        state: state as i32,
        owner_agent_id: row.owner.clone().unwrap_or_default(),
        owner_run_id,
        parent_task_id: row.parents.clone(),
        depends_on: row.dependencies.clone(),
        review,
        report_summary: row.summary.clone(),
        report_refs: row
            .review
            .as_ref()
            .map_or_else(Vec::new, |report| report.refs.clone()),
        anchor,
    };
    if let Some(fields) = &mut task.fields {
        agora_mesh::broker::redact_agent_task_fields(fields, &redact);
    }
    redact(&mut task.title, limits.max_title_bytes);
    redact(&mut task.detail, limits.max_body_bytes);
    if let Some(summary) = &mut task.report_summary {
        redact(summary, limits.max_body_bytes);
    }
    let mut remaining = limits.max_body_bytes;
    for reference in &mut task.report_refs {
        redact(reference, remaining);
        remaining -= reference.len();
    }
    if let Some(context) = task
        .anchor
        .as_mut()
        .and_then(|anchor| anchor.context.as_mut())
    {
        redact(&mut context.branch, 256);
    }
    Ok(task)
}

pub(super) fn lease(
    id: String,
    holder: &AgentId,
    run: [u8; 16],
    paths: Vec<String>,
    expires_at_ms: u64,
) -> BoardJoinLeaseBatch {
    BoardJoinLeaseBatch {
        lease_id: id,
        agent_id: holder.as_str().to_owned(),
        run_id: run.to_vec(),
        paths,
        expires_at_ms,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_transfer_over_any_of_its_aggregate_bounds_is_refused_whole() {
        let id = [1; 16];
        let mut snapshot = BoardJoinV2Result {
            transfer_id: id.to_vec(),
            source_node_id: "n".into(),
            project_id: "p".into(),
            board_revision: 2,
            ..Default::default()
        };
        assert!(Transfer::prepare([2; 32], id, &snapshot).is_ok());
        snapshot.tasks = vec![BoardJoinTaskV2::default(); MAX_HANDOVER_TASKS + 1];
        assert!(Transfer::prepare([2; 32], id, &snapshot).is_err());
        snapshot.tasks.clear();
        snapshot.leases.push(BoardJoinLeaseBatch {
            paths: vec!["x".into(); MAX_HANDOVER_LEASES + 1],
            ..Default::default()
        });
        assert!(Transfer::prepare([2; 32], id, &snapshot).is_err());
        snapshot.leases.clear();
        snapshot.tasks.push(BoardJoinTaskV2 {
            fields: None,
            detail: "x".repeat(MAX_SNAPSHOT_BYTES),
            ..Default::default()
        });
        assert!(Transfer::prepare([2; 32], id, &snapshot).is_err());
    }

    #[test]
    fn lease_completeness_uses_the_hubs_clock_even_when_the_lease_is_live_here() {
        let id = [1; 16];
        let expires_at_ms = crate::mesh_server::now_ms().saturating_add(60_000);
        let snapshot = BoardJoinV2Result {
            transfer_id: id.to_vec(),
            source_node_id: "n".into(),
            project_id: "p".into(),
            board_revision: 2,
            leases: vec![BoardJoinLeaseBatch {
                lease_id: "l-2".into(),
                agent_id: "a".into(),
                run_id: vec![7; 16],
                paths: vec!["a.rs".into()],
                expires_at_ms,
            }],
            ..Default::default()
        };
        let transfer = Transfer::prepare([2; 32], id, &snapshot).unwrap();
        let mut outcome = BoardJoinCommit {
            project_id: "p".into(),
            transfer_id: id.to_vec(),
            outcome: BoardJoinOutcome::Accepted as i32,
            decided_at_ms: expires_at_ms - 1,
            ..Default::default()
        };
        assert!(transfer.record(&outcome).is_err());
        outcome.decided_at_ms = expires_at_ms;
        assert!(crate::mesh_server::now_ms() < expires_at_ms);
        assert_eq!(
            transfer.record(&outcome).unwrap().outcome().unwrap(),
            Some(outcome)
        );
    }
}
