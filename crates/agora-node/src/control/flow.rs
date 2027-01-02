//! ADR-0169 (t-6003 S3b-2): the owner's `FlowEnable` and `FlowStop` for a project this node's board writes.
//!
//! A flow is taken only when its statement is for this project (its folded id, a project of this node whose board this node writes), makes
//! the next team version, carries a flow this node reads and can run on that board (a `take` first, no `go_on`, no Review asked of a
//! board without it), binds every slot of the flow and no other, binds an agent only when it is one of the team's on this node, and
//! carries the signature of one of the owner's own trusted devices ([`crate::grants::Grants::flow_statement_action`]). The board then
//! takes it at the next team version ([`crate::mesh_server::MeshServer::enable_flow`]). A Stop only narrows, so it is not signed.
//!
//! A flow's give (t-6003 S3b-3b) is made here too, as a leader's give is ([`flow_task_dispatch`]); a Stop, or another flow in its place,
//! takes back its gives not yet typed.

use super::actions::{capability_missing, invalid};
use super::*;
use crate::mesh_server::flow_writer::flow_info;
use crate::mesh_server::team_writer::{flow_of, identity_of};
use agora_protocol::v1::{flow_role_binding::To, FlowState};
use v1::command_ok::Result as Ok_;

pub(super) fn flow_command(ctx: &ControlContext, cmd: &Cmd) -> Result<v1::CommandOk, Error> {
    let mesh = ctx
        .mesh
        .as_ref()
        .filter(|mesh| mesh.team_writer())
        .ok_or_else(|| capability_missing(agora_protocol::handshake::FLOW_V1))?;
    let info = match cmd {
        Cmd::FlowEnable(enable) => flow_enable(ctx, mesh, enable, crate::grants::now_ms())?,
        Cmd::FlowStop(stop) => flow_stop(ctx, mesh, stop)?,
        Cmd::SpecialistFlowEnable(enable) if SPECIALISTS_ENABLED => {
            flow_specialist_enable(ctx, mesh, enable, crate::grants::now_ms(), &|agent| {
                ctx.sup().live_run_id(agent)
            })?
        }
        _ => return Err(invalid("command")),
    };
    Ok(v1::CommandOk {
        result: Some(Ok_::Flow(info)),
    })
}

/// ADR-0185 step 14 (t-9230) turned this on, with the capability both writers advertise; `false` refuses a pinned enable outright again,
/// the switch kept for that.
pub(super) const SPECIALISTS_ENABLED: bool = true;

fn flow_enable(
    ctx: &ControlContext,
    mesh: &crate::mesh_server::MeshServer,
    enable: &v1::FlowEnable,
    now: u64,
) -> Result<v1::FlowInfo, Error> {
    install_flow(
        ctx,
        mesh,
        enable.statement.as_ref(),
        enable.expected_team_version,
        None,
        now,
    )
}

/// ADR-0185 step 04 (t-8420): the owner's pinned flow for a project this node's board writes. Not reachable until
/// [`SPECIALISTS_ENABLED`]. The checks of an ordinary enable, the signature over the specialist message only, and the pins held by the
/// team as it is before the install with each pinned run live here now (`live`: the run the supervisor runs for an agent).
pub(super) fn flow_specialist_enable(
    ctx: &ControlContext,
    mesh: &crate::mesh_server::MeshServer,
    enable: &v1::SpecialistFlowEnable,
    now: u64,
    live: &dyn Fn(&AgentId) -> Option<[u8; 16]>,
) -> Result<v1::FlowInfo, Error> {
    install_flow(
        ctx,
        mesh,
        enable.statement.as_ref(),
        enable.expected_team_version,
        Some((enable, live)),
        now,
    )
}

type Pinned<'a> = (
    &'a v1::SpecialistFlowEnable,
    &'a dyn Fn(&AgentId) -> Option<[u8; 16]>,
);

fn install_flow(
    ctx: &ControlContext,
    mesh: &crate::mesh_server::MeshServer,
    statement: Option<&v1::FlowStatement>,
    expected_team_version: u64,
    pinned: Option<Pinned<'_>>,
    now: u64,
) -> Result<v1::FlowInfo, Error> {
    let s = statement.ok_or_else(|| invalid("statement"))?;
    let project = s.project_id.as_str();
    if !ctx.has_project(project) || agora_core::fold_project_id(project) != project {
        return Err(invalid("project_id"));
    }
    if expected_team_version.checked_add(1) != Some(s.team_version) {
        return Err(invalid("statement"));
    }
    // A shared project's flow is the hub's; a project this board does not write has no team to bind slots to.
    let review_on = mesh
        .flow_board_review(project)
        .ok_or_else(|| invalid("project_id"))?;
    let flow = agora_core::flow::parse(&s.flow).map_err(|_| invalid("flow"))?;
    if flow.name != s.name
        || agora_core::flow_run::runnable_on_node_board(&flow, review_on).is_err()
    {
        return Err(invalid("flow"));
    }
    // Every slot bound, and only the flow's: the shape already checked the bindings are sorted and without repeats.
    let mut slots = flow.slots.clone();
    slots.sort();
    if s.bindings.iter().map(|b| &b.slot).ne(slots.iter()) {
        return Err(invalid("flow"));
    }
    let team = mesh.flow_team(project);
    for binding in &s.bindings {
        if let Some(To::Agent(agent)) = &binding.to {
            let identity = identity_of(agent).ok_or_else(|| invalid("flow"))?;
            if identity.node.as_str() != ctx.node_id || team.member(&identity).is_none() {
                return Err(invalid("flow"));
            }
        }
    }
    let grants = ctx
        .local_review_grants
        .as_ref()
        .ok_or_else(|| capability_missing(agora_protocol::handshake::FLOW_V1))?;
    // ADR-0169 Amendment D (t-11088 b4b): what the statement does to the flows in force is the domain its signature holds in; a pinned
    // enable replaces them all.
    let meaning = match pinned {
        None => grants.flow_statement_action(s, now)?,
        Some((enable, _)) => {
            grants.flow_specialist_action(enable, now)?;
            agora_protocol::flow::Enables::ReplacesAll
        }
    };
    let mut kept = flow_of(s).ok_or_else(|| invalid("flow"))?;
    if let Some((enable, live)) = pinned {
        // The team as it is before the install holds each pin's exact specialist revision for that run, and this node runs that run now.
        agora_mesh::specialists::pin_assignments(&team, s, &enable.pins, |id, run| {
            super::team::attested(ctx, id) && live(&id.agent) == Some(*run.as_bytes())
        })
        .map_err(|_| invalid("pins"))?;
        // The complete verified enable is what the team keeps: a stripped statement can never run as an ordinary flow.
        kept.statement = agora_protocol::flow::specialist_record(enable);
        if kept.statement.len() > agora_protocol::flow::MAX_FLOW_BYTES + 16 * 1024 {
            return Err(invalid("flow"));
        }
    }
    let enabled = mesh.enable_flow(project, expected_team_version, kept.clone(), meaning)?;
    for ended in &enabled.ended {
        take_back_task_work(ctx, mesh, project, &kept.sha256, ended);
    }
    let left = enabled.left?;
    // ADR-0169 decision 7: a flow in its place gives no more; what it gave and is not typed yet is taken back (ADR-0169 Amendment D:
    // each flow that left the team).
    for old in &left {
        take_back_flow_work(ctx, project, old);
    }
    Ok(flow_info(project, &kept, FlowState::Enabled))
}

/// ADR-0169 decision 7 (t-6003 S3b-3b): the gives of flow `sha256` of `project` not typed yet are dropped and their cards given back,
/// as a leader's are when its grant ends; one already typed into its agent stays with it.
pub(crate) fn withdraw_flow_gives(ctx: &ControlContext, project: &str, sha256: &[u8]) -> usize {
    // Said first: a give still claiming its card is not found below, and asks this once it has it (t-15866).
    if let (Some(mesh), Ok(flow)) = (ctx.mesh.as_ref(), <&[u8; 32]>::try_from(sha256)) {
        mesh.dispatches().flow_ended(project, flow);
    }
    super::withdraw_leader_gives(ctx, |t| {
        t.project == project && t.flow.is_some_and(|f| f.as_slice() == sha256)
    })
}

/// ADR-0169 Amendment H decision 3 (t-17356): a one-card Stop relayed from the hub withdraws only
/// untyped prompts for `task_id` given under flow `sha256` of `project`, keeps the flow enabled,
/// and gives each back with `DispatchFailureReason::FlowStopped`.
pub(crate) fn withdraw_flow_task_gives(
    ctx: &ControlContext,
    project: &str,
    sha256: &[u8],
    task_id: &str,
) -> usize {
    let Some(mesh) = ctx.mesh.as_ref() else {
        return 0;
    };
    if let Ok(flow) = <&[u8; 32]>::try_from(sha256) {
        mesh.dispatches().flow_task_ended(project, flow, task_id);
    }
    let taken = mesh
        .dispatches()
        .take_shared_flow_task_gives(project, sha256, task_id);
    super::team::give_back_untyped(ctx, mesh, taken, v1::DispatchFailureReason::FlowStopped)
}

/// t-15678: the flows' gives that have not reached their agents and no longer stand are dropped and their cards given back, so nothing
/// is typed for a flow this machine's policy (`allowed`, read only when such a give waits) no longer lets in, whose statement the
/// owner's device no longer vouches for, or whose run left the card. Returns how many.
pub(crate) fn withdraw_lapsed_flow_gives(
    ctx: &ControlContext,
    allowed: &dyn Fn() -> bool,
) -> usize {
    withdraw_lapsed_flow_gives_at(ctx, allowed, crate::grants::now_ms())
}

/// [`withdraw_lapsed_flow_gives`] at `now` by this machine's clock.
pub(super) fn withdraw_lapsed_flow_gives_at(
    ctx: &ControlContext,
    allowed: &dyn Fn() -> bool,
    now: u64,
) -> usize {
    let Some(mesh) = ctx.mesh.as_ref() else {
        return 0;
    };
    withdraw_lapsed_of(
        ctx,
        mesh,
        mesh.dispatches().untyped_flow_gives(),
        allowed,
        now,
    )
}

/// [`withdraw_lapsed_flow_gives`] of these gives alone.
fn withdraw_lapsed_of(
    ctx: &ControlContext,
    mesh: &crate::mesh_server::MeshServer,
    mut lapsed: Vec<crate::task_dispatch::Given>,
    allowed: &dyn Fn() -> bool,
    now: u64,
) -> usize {
    if lapsed.is_empty() {
        return 0;
    }
    if allowed() {
        // Asked with no lock of the dispatches held.
        lapsed.retain(|g| !flow_give_stands(ctx, mesh, g, now));
    }
    let taken = mesh.dispatches().take_gives(&lapsed);
    super::team::give_back_untyped(ctx, mesh, taken, v1::DispatchFailureReason::FlowStopped)
}

/// How often every flow's give that waits is asked whether it still stands. Asking checks a signature (about 0.7 ms in a debug build), and
/// a give may wait for 15 minutes: one that is about to go out is asked right before it instead ([`FlowRounds`]).
const FLOW_GIVES_ASKED_EVERY: std::time::Duration = std::time::Duration::from_secs(1);

/// t-15678: the supervision rounds' looks at the flows' gives that have not reached their agents.
#[derive(Debug, Default)]
pub(crate) struct FlowRounds {
    /// When all of them were last asked.
    asked: Option<std::time::Instant>,
    /// The terminal agents that could have taken their prompt in the last round.
    ready: std::collections::BTreeSet<AgentId>,
}

impl FlowRounds {
    /// Terminal agent `agent` could take its prompt now, and its give was not asked in this round: asked in the next one.
    pub(crate) fn ready(&mut self, agent: &AgentId) {
        self.ready.insert(agent.clone());
    }

    /// One round, before any prompt may go out in it, under this machine's policy `on` (`None`: it cannot be read for sure). The gives
    /// that no longer stand are taken back: all are asked once in [`FLOW_GIVES_ASKED_EVERY`], and those that may go out in this round
    /// every time. The rest is not sent in this round: held in the structured agents' queues, and for terminal agents returned.
    pub(crate) fn round(
        &mut self,
        ctx: &ControlContext,
        on: Option<bool>,
        now: std::time::Instant,
    ) -> Vec<AgentId> {
        let ready = std::mem::take(&mut self.ready);
        let Some(mesh) = ctx.mesh.as_ref() else {
            return Vec::new();
        };
        // Every round, as a prompt may go out in it (t-15769).
        super::team::withdraw_from_unasking(ctx);
        let waiting = mesh.dispatches().untyped_flow_gives();
        if waiting.is_empty() {
            self.asked = None;
            hold_queue(ctx, mesh, |_| false);
            return Vec::new();
        }
        let mut asked = Vec::new();
        if let Some(on) = on {
            let all = !on
                || self
                    .asked
                    .is_none_or(|t| now.saturating_duration_since(t) >= FLOW_GIVES_ASKED_EVERY);
            if all {
                self.asked = Some(now);
                asked = waiting;
            } else {
                let queued = mesh.dispatches().queued_flow_gives();
                let sup = ctx.sup();
                let next: Vec<_> = queued
                    .into_iter()
                    .filter(|(tag, g)| sup.adapter_sends_next(&g.agent, *tag))
                    .map(|(_, g)| g)
                    .collect();
                drop(sup);
                asked = waiting;
                asked.retain(|g| ready.contains(&g.agent) || next.contains(g));
            }
            withdraw_lapsed_of(ctx, mesh, asked.clone(), &|| on, crate::grants::now_ms());
        }
        // One made since then was not asked either.
        hold_queue(ctx, mesh, |g| {
            g.leader.as_ref().is_some_and(|t| t.flow.is_some()) && !asked.contains(g)
        });
        let left = mesh.dispatches().untyped_flow_gives().into_iter();
        left.filter(|g| !asked.contains(g))
            .map(|g| g.agent)
            .collect()
    }
}

/// A cancel can catch a tag between the send check and the tick. Keep it
/// held through the next check even if the adapter refuses the cancel at once.
pub(super) fn prepare_cancel(
    ctx: &ControlContext,
    id: &AgentId,
    drop_queue: bool,
) -> Result<(crate::supervisor::AdapterCall, Vec<u64>), crate::supervisor::SupervisorError> {
    let Some(mesh) = ctx.mesh.as_ref().filter(|_| drop_queue) else {
        return ctx.sup().prepare_cancel_turn(id, drop_queue);
    };
    let kept = &mesh.dispatches().kept;
    let mut sending = kept.sending.lock().unwrap_or_else(|e| e.into_inner());
    let mut sup = ctx.sup();
    let (call, waiting) = sup.prepare_cancel_turn(id, true)?;
    let mut restore = Vec::new();
    for &tag in &waiting {
        if let Some(row) = sending.remove(&(id.clone(), tag)) {
            sup.hold_for_cancel(id, tag);
            restore.push(row);
        }
    }
    drop(sup);
    for row in restore {
        kept.held_again(row);
    }
    Ok((call, waiting))
}

/// Which dispatches in the structured agents' queues are not sent in this round: those `held_back` names, and (t-15701) those the node's
/// next start still knows as waiting. One whose turn has come is taken off that list here, before the tick sends it.
fn hold_queue(
    ctx: &ControlContext,
    mesh: &crate::mesh_server::MeshServer,
    held_back: impl Fn(&crate::task_dispatch::Given) -> bool,
) {
    let kept = &mesh.dispatches().kept;
    let mut sending = kept.sending.lock().unwrap_or_else(|e| e.into_inner());
    let mut previous = std::mem::take(&mut *sending);
    let queued = mesh.dispatches().queued_gives();
    let next: Vec<bool> = {
        let sup = ctx.sup();
        let next = queued.iter();
        next.map(|(tag, g)| sup.adapter_sends_next(&g.agent, *tag))
            .collect()
    };
    let mut held = std::collections::BTreeSet::new();
    let mut waiting = Vec::new();
    for ((tag, given), next) in queued.into_iter().zip(next) {
        let key = (given.agent.clone(), tag);
        // Working can put a settling prompt back behind the adapter's own
        // turn. It has no row on disk then, just the one cleared last round.
        let cleared = previous.remove(&key);
        if held_back(&given)
            || (!next && (cleared.is_some() || kept.has(&given)))
            || (next && given.shared && !kept.before_send(&given))
        {
            held.insert(key);
            if given.shared || cleared.is_some() {
                waiting.push((tag, given, cleared));
            }
        } else if next {
            if let Some(row) = cleared.or_else(|| kept.for_cancel(&given)) {
                sending.insert(key, row);
            }
            kept.settled(&given);
        }
    }
    // A give that slipped in after the snapshot remains unmarked. A prompt already sent
    // can still be in the dispatch table. Verify the actual queue while installing its hold,
    // then do the disk writes outside the supervisor lock, before the next tick.
    {
        let mut sup = ctx.sup();
        sup.hold_prompts(held);
        waiting.retain(|(tag, g, _)| sup.adapter_still_waits(&g.agent, *tag));
    }
    for (_, given, cleared) in waiting {
        if let Some(row) = cleared {
            // A previous round cleared this tag, but it never left the queue.
            kept.held_again(row);
        } else {
            kept.held_by_adapter(&given);
        }
    }
}

/// Whether the flow's give `g` still stands: the flow never ended here since the give began (t-15866), in force and unexpired by the
/// statement signed last, its statement still vouched for here and, on this node's
/// own board, its run still giving this card to this agent. A shared project's run is the hub's, which takes its own gives back.
pub(super) fn flow_give_stands(
    ctx: &ControlContext,
    mesh: &crate::mesh_server::MeshServer,
    g: &crate::task_dispatch::Given,
    now: u64,
) -> bool {
    let (Some(tag), Some(grants)) = (&g.leader, &ctx.local_review_grants) else {
        return false;
    };
    let Some(sha256) = tag.flow else {
        return false;
    };
    if mesh.dispatches().flow_ends(&tag.project, &sha256) != tag.flow_ends {
        return false;
    }
    if g.shared {
        let Some(teams) = mesh.hub_statements() else {
            return false;
        };
        if let Some(k) = teams.shared_flow_by(&tag.project, &sha256) {
            return grants.flow_statement_vouched(&k.statement, now).is_ok();
        }
        return teams
            .shared_specialist_flow_by(&tag.project, &sha256)
            .is_some_and(|k| grants.flow_specialist_vouched(&k.enable, now).is_ok());
    }
    mesh.flow_gives_now(&tag.project, &sha256, &g.task_id, g.agent.as_str())
        .and_then(|record| agora_protocol::flow::record_parts(&record))
        .is_some_and(|(statement, pinned)| {
            match pinned {
                Some(enable) => grants.flow_specialist_vouched(&enable, now),
                None => grants.flow_statement_vouched(&statement, now),
            }
            .is_ok()
        })
}

/// ADR-0169 decision 7 (t-6003 S3b-3c): Stop, or another flow in its place: no new step starts, its checks running here are ended (their
/// answers dropped), and its gives not yet typed are taken back.
fn take_back_flow_work(ctx: &ControlContext, project: &str, sha256: &[u8]) {
    if let Some(checks) = ctx.mesh.as_ref().and_then(|m| m.flow_checks()) {
        checks.end(project, sha256, None);
    }
    withdraw_flow_gives(ctx, project, sha256);
}

/// The same for one task's run that `ended`: its gives not typed yet are taken back and a check out for it is ended.
fn take_back_task_work(
    ctx: &ControlContext,
    mesh: &crate::mesh_server::MeshServer,
    project: &str,
    sha256: &[u8],
    ended: &agora_mesh::flow_drive::StoppedRun,
) {
    for task in std::iter::once(&ended.task).chain(ended.review_task.as_ref()) {
        if let Ok(hash) = sha256.try_into() {
            mesh.dispatches().flow_task_ended(project, hash, task);
        }
        let taken = mesh
            .dispatches()
            .take_flow_task_gives(project, sha256, task);
        super::team::give_back_untyped(ctx, mesh, taken, v1::DispatchFailureReason::FlowStopped);
        if let Some(checks) = mesh.flow_checks() {
            checks.end(project, sha256, Some(task.as_str()));
        }
    }
}

/// ADR-0169 decision 3 (t-6003 S3b-3b): a flow's give on this node's own board, as a leader's give is made
/// ([`super::leader_task_dispatch`]): the owner's statement checked again; of the agents bound to the step's slot, those running now
/// under that very identity, without one that acts without asking unless the statement includes them; the rates (`within_rates`,
/// asked once there is an agent to give to); then the dispatch (`by_user` `flow:<name>`, bound to this node's board), with the
/// driver's claim, to the first agent that takes it. The machine's `flow` policy is the caller's. A give held or queued for its agent
/// when the flow is no longer in force is taken back at once.
pub(crate) fn flow_task_dispatch(
    ctx: &ControlContext,
    g: &mut crate::mesh_server::flow_driver::FlowGive<'_>,
    within_rates: &mut dyn FnMut() -> bool,
) -> Result<AgentId, crate::mesh_server::flow_driver::FlowGiveRefusal> {
    use crate::mesh_server::flow_driver::FlowGiveRefusal::{Refused, Wait};
    let Some(mesh) = ctx.mesh.as_ref() else {
        return Err(Wait("starting"));
    };
    let grants = ctx
        .local_review_grants
        .as_ref()
        .ok_or(Refused("signature"))?;
    match g.pins {
        // ADR-0185 step 09c: a pinned flow is signed in the specialist domain (the one the node keeps it under), and its pins must hold
        // here and now: the whole pin, as the team's writer sees it (`check_pins` also holds the record in force to be exactly this enable, so the domain
        // is the kept record's, not the caller's), and the pinned run running.
        Some(enable) => {
            grants
                .flow_specialist_vouched(enable, g.now_ms)
                .map_err(|_| Refused("signature"))?;
            if !pinned_hold(ctx, g.project, enable, &|agent| supervisor_run(ctx, agent)) {
                return Err(Refused("pins"));
            }
        }
        None => grants
            .flow_statement_vouched(g.statement, g.now_ms)
            .map_err(|_| Refused("signature"))?,
    }
    // The board's own, or not at all: while a hand-over freezes it, or once the project is shared, the flow waits.
    if !mesh.team_board_writable(g.project) {
        return Err(Wait("board"));
    }
    let running: Vec<(PlanOf, bool)> = {
        let sup = ctx.sup();
        let list = sup.list();
        g.candidates
            .iter()
            .filter_map(|i| {
                let first_run = ctx
                    .ledger
                    .as_ref()
                    .and_then(|ledger| ledger.get(i.agent.as_str()))
                    .and_then(|entry| (!entry.ended).then_some(entry.first_run).flatten());
                if first_run != Some(*i.first_run.as_bytes()) {
                    return None;
                }
                let v = list.iter().find(|v| {
                    v.id == i.agent && v.running && agora_core::same_project(&v.project, g.project)
                })?;
                Some((PlanOf::of(v), sup.skips_permissions_now(&i.agent)))
            })
            .collect()
    };
    if running.is_empty() {
        return Err(Wait("agent"));
    }
    let allowed: Vec<PlanOf> = running
        .into_iter()
        .filter(|(_, skips)| g.statement.include_skip_permissions || !skips)
        .map(|(agent, _)| agent)
        .collect();
    if allowed.is_empty() {
        return Err(Refused("skip_permissions"));
    }
    let (free, still) = to_ask(ctx, mesh, allowed, g.now_ms);
    if free.is_empty() {
        return Err(Wait(still));
    }
    if !within_rates() {
        return Err(Wait("rate"));
    }
    for agent in free {
        let tag = flow_tag(mesh, g, &ctx.node_id, &agent);
        let (made, task, claim) = (tag.clone(), g.task, &mut *g.claim);
        let mut standing =
            |project: &str, a: &AgentId| claim_standing(ctx, mesh, &made, task, claim, project, a);
        let given = super::actions::task_dispatch_claiming(
            ctx,
            &v1::TaskDispatch {
                project_id: g.project.to_string(),
                task_id: g.task.to_string(),
                agent_id: agent.as_str().to_string(),
                by_user: format!("flow:{}", g.flow),
                local_board_node_id: ctx.node_id.clone(),
                ..Default::default()
            },
            Some(tag),
            Some(&mut standing),
        );
        if g.claimed.get() {
            // The flow, or this card's run alone (t-15678), may have stopped while the card was claimed: a give held or queued under it
            // is taken back now. The policy was read right before.
            withdraw_lapsed_flow_gives(ctx, &|| true);
            return given.map(|_| agent).map_err(|_| Wait("delivery"));
        }
    }
    Err(Wait(still))
}

/// t-15855: an agent a flow could give to, with what tells its plan: its kind and the account this node launched it with.
struct PlanOf {
    agent: AgentId,
    kind: String,
    account: Option<String>,
}

impl PlanOf {
    fn of(v: &crate::supervisor::AgentView) -> Self {
        Self {
            agent: v.id.clone(),
            kind: v.kind.clone(),
            account: v.account.clone(),
        }
    }
}

/// Which of `allowed` a flow's give asks now, in their order, and why it waits when none of them takes the card.
///
/// t-15855: one whose plan limit is spent is passed over, by this machine's own readings, as the hub does for a shared project; with
/// none other the give waits as `plan_limit`. t-15677: of the rest only an agent that can start now is asked; with one in a turn, at a
/// question or already holding a prompt the give waits for it (`busy`).
fn to_ask(
    ctx: &ControlContext,
    mesh: &crate::mesh_server::MeshServer,
    allowed: Vec<PlanOf>,
    now_ms: u64,
) -> (Vec<AgentId>, &'static str) {
    let several = |kind: &str| {
        let accounts = ctx.sup().account_store();
        // An unreadable list counts as having named accounts, as for the readings sent to the hub.
        accounts.is_some_and(|a| a.list().map_or(true, |l| l.iter().any(|a| a.kind == kind)))
    };
    let all = allowed.len();
    let with_room: Vec<PlanOf> = allowed
        .into_iter()
        .filter(|a| {
            !mesh
                .notices()
                .plan_spent_for(&a.kind, a.account.as_deref(), now_ms, || several(&a.kind))
        })
        .collect();
    let (spent, room) = (with_room.len() < all, with_room.len());
    let free: Vec<AgentId> = with_room
        .into_iter()
        .map(|a| a.agent)
        .filter(|agent| free_for_a_give(ctx, mesh, agent))
        .collect();
    let waits_for_plans = spent && free.len() == room;
    (
        free,
        if waits_for_plans {
            "plan_limit"
        } else {
            "busy"
        },
    )
}

/// t-15678: `claim`, and right after it the look whether the give still stands: the owner may have stopped the flow, or this card alone,
/// while the card was claimed, and a free agent gets its prompt at once, never held first. One that no longer stands is given back here
/// and refused, so nothing is typed.
fn claim_standing(
    ctx: &ControlContext,
    mesh: &crate::mesh_server::MeshServer,
    tag: &crate::task_dispatch::LeaderTag,
    task: &str,
    claim: super::actions::ClaimWith<'_>,
    project: &str,
    agent: &AgentId,
) -> Result<crate::mesh_server::DispatchClaim, Error> {
    let claimed = claim(project, agent)?;
    let given = crate::task_dispatch::Given {
        agent: agent.clone(),
        task_id: task.to_string(),
        shared: claimed.shared,
        anchor: claimed.anchor.clone(),
        leader: Some(tag.clone()),
    };
    if flow_give_stands(ctx, mesh, &given, crate::grants::now_ms()) {
        return Ok(claimed);
    }
    mesh.give_back_with_reason(&given, v1::DispatchFailureReason::FlowStopped);
    Err(Error::new(ErrorCode::FlowNotEnabled))
}

/// Amendment G decision 3: the agents of `project` that run here and to which a prompt given now would go now.
pub(crate) fn free_agents(
    ctx: &ControlContext,
    project: &str,
) -> std::collections::BTreeSet<String> {
    let Some(mesh) = ctx.mesh.as_ref() else {
        return Default::default();
    };
    let list = ctx.sup().list();
    list.iter()
        .filter(|v| v.running && agora_core::same_project(&v.project, project))
        .filter(|v| free_for_a_give(ctx, mesh, &v.id))
        .map(|v| v.id.as_str().to_string())
        .collect()
}

/// Whether a prompt given to `agent` now reaches it now: a terminal agent between turns with no prompt held or just pasted, a structured
/// agent with no turn and an empty queue; none that is to wrap up for a pause.
pub(super) fn free_for_a_give(
    ctx: &ControlContext,
    mesh: &crate::mesh_server::MeshServer,
    agent: &AgentId,
) -> bool {
    if mesh
        .dispatches()
        .busy_with(agent, std::time::Instant::now())
    {
        return false;
    }
    let sup = ctx.sup();
    // t-18749: a task's text stands in its box with what someone typed behind it, and the next one would wait for that.
    if sup.pauses().holds_agent(agent.as_str()) || sup.box_left_behind(agent) {
        return false;
    }
    match sup.terminal_readiness(agent) {
        Some((state, detects)) => crate::task_dispatch::between_turns(state, detects),
        None => sup.adapter_free(agent),
    }
}

/// The tag of a flow's give of `g` to `agent` of node `node`: the flow it was made under and, for a pinned slot, the run the owner pinned
/// for that agent (ADR-0185 step 09c-2), which the give is typed into and no other.
fn flow_tag(
    mesh: &crate::mesh_server::MeshServer,
    g: &crate::mesh_server::flow_driver::FlowGive<'_>,
    node: &str,
    agent: &AgentId,
) -> crate::task_dispatch::LeaderTag {
    crate::task_dispatch::LeaderTag {
        with_skips: g.statement.include_skip_permissions,
        flow_ends: mesh.dispatches().flow_ends(g.project, &g.sha256),
        project: g.project.to_string(),
        grant_version: g.team_version,
        expires_at_ms: g.expires_at_ms,
        flow: Some(g.sha256),
        run: g
            .pins
            .and_then(|e| crate::mesh_server::hub_team::pinned_run_of(e, node, agent.as_str()))
            .and_then(|r| <[u8; 16]>::try_from(r).ok()),
    }
}

/// ADR-0185 step 09c: whether the owner's pins of the pinned flow of `project`, on this node's own board, hold now. This node writes the
/// team, so it checks the whole pin: the record in force is exactly this enable, each pinned member holds exactly that specialist revision
/// for that run, runs here under that identity, and its process runs that run (`live`: the agent's run id, if it runs).
pub(crate) fn pinned_hold(
    ctx: &ControlContext,
    project: &str,
    enable: &v1::SpecialistFlowEnable,
    live: &dyn Fn(&AgentId) -> Option<[u8; 16]>,
) -> bool {
    let Some(mesh) = ctx.mesh.as_ref() else {
        return false;
    };
    let team = mesh.flow_team(project);
    agora_mesh::specialists::check_pins(&team, enable, |id, run| {
        super::team::attested(ctx, id) && live(&id.agent) == Some(*run.as_bytes())
    })
    .is_ok()
}

/// ADR-0185 step 10: how the pins of `project`'s pinned flow stand: they hold, a pinned run was left (the member runs another run, or
/// the team no longer holds the assignment: a definite mismatch), or a pinned run is merely not seen running now (the process may be
/// starting again: not definite until it is seen so twice).
pub(crate) fn pinned_state(
    ctx: &ControlContext,
    project: &str,
    enable: &v1::SpecialistFlowEnable,
    live: &dyn Fn(&AgentId) -> Option<[u8; 16]>,
) -> crate::mesh_server::flow_driver::PinState {
    use crate::mesh_server::flow_driver::PinState;
    let Some(mesh) = ctx.mesh.as_ref() else {
        return PinState::Moved;
    };
    let team = mesh.flow_team(project);
    // Everything but liveness first: the record in force, the slots and every member's exact assignment. The closure says "live" for
    // every pin (so no pin hides another) and notes what each pin's member runs.
    let seen = std::cell::RefCell::new(Vec::new());
    let r = agora_mesh::specialists::check_pins(&team, enable, |id, run| {
        seen.borrow_mut().push((
            super::team::attested(ctx, id),
            live(&id.agent),
            *run.as_bytes(),
        ));
        true
    });
    if r.is_err() {
        return PinState::Moved;
    }
    classify_liveness(seen.into_inner())
}

/// ADR-0185 step 10: of every pin's (identity attested, run now, pinned run): a definite mismatch in ANY pin (an identity that is not
/// the ledger's, another run) is `Moved` whatever the others do; else a pinned run not seen running is `Missing`; else `Holds`.
fn classify_liveness(
    pins: impl IntoIterator<Item = (bool, Option<[u8; 16]>, [u8; 16])>,
) -> crate::mesh_server::flow_driver::PinState {
    use crate::mesh_server::flow_driver::PinState;
    let mut state = PinState::Holds;
    for (attested, now, pinned) in pins {
        if !attested || now.is_some_and(|run| run != pinned) {
            return PinState::Moved;
        }
        if now.is_none() {
            state = PinState::Missing;
        }
    }
    state
}

/// The run `agent` of this node runs now, by the supervisor.
pub(crate) fn supervisor_run(ctx: &ControlContext, agent: &AgentId) -> Option<[u8; 16]> {
    ctx.sup()
        .list()
        .into_iter()
        .find(|v| v.id == *agent && v.running)
        .and_then(|v| v.run_id)
}

/// The owner's Stop of a flow of this node's own board. It checks no caller: only this node's own control socket (the person at this
/// machine) brings it. A shared project's Stop is the hub's to check and comes another way (`MeshServer::take_shared_flow`).
fn flow_stop(
    ctx: &ControlContext,
    mesh: &crate::mesh_server::MeshServer,
    stop: &v1::FlowStop,
) -> Result<v1::FlowInfo, Error> {
    if !ctx.has_project(&stop.project_id) {
        return Err(invalid("project_id"));
    }
    // ADR-0169 Amendment D (t-11088 b4a, one rule with the hub's): a Stop names its flow by hash; one with no hash (an older window's)
    // stops every flow in force. One task's run is always one flow's.
    let every = stop.flow_sha256.is_empty();
    if (!every && stop.flow_sha256.len() != 32) || (every && !stop.task_id.is_empty()) {
        return Err(invalid("flow_sha256"));
    }
    // t-6653 (ADR-0169 decision 7): one task's run. The run is ended first, so the flow no longer holds the task and its next take
    // passes over it; then its gives not typed yet are taken back and a check out for it is ended. One typed stays with its agent.
    if !stop.task_id.is_empty() {
        let ended = mesh.stop_flow_run(&stop.project_id, &stop.flow_sha256, &stop.task_id)?;
        take_back_task_work(ctx, mesh, &stop.project_id, &stop.flow_sha256, &ended);
        // The flow whose run it was (Amendment D: not the one enabled last, when another).
        return mesh
            .flow_info_by(&stop.project_id, &stop.flow_sha256)
            .ok_or_else(|| Error::new(ErrorCode::FlowNotEnabled));
    }
    let stopped = mesh.stop_flow(&stop.project_id, &stop.flow_sha256)?;
    // ADR-0169 decision 7: no new step starts, and its gives not yet typed are taken back; one typed stays with its agent.
    for flow in &stopped {
        take_back_flow_work(ctx, &flow.project_id, &flow.flow_sha256);
    }
    // The answer names one flow: the one stopped, or with no hash the one enabled last of those stopped (an older window knows that
    // one only).
    stopped
        .into_iter()
        .last()
        .ok_or_else(|| Error::new(ErrorCode::FlowNotEnabled))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::super::team::tests::{grant_with, node_with, set, who, Node, P, RUN_A};
    use super::*;
    use std::collections::BTreeSet;

    const NONCE: &str = "00112233445566778899aabbccddeeff";

    /// The flow enabled last on `n`'s board as its checks find it in force (ADR-0169 Amendment D: they look a flow up by its hash).
    fn in_force_now(n: &Node) -> Option<(u64, v1::FlowStatement)> {
        let sha = n.mesh.flow_info(P)?.flow_sha256;
        n.mesh.flows_in_force()(P, &sha)
    }

    /// The template of `docs/specs/flows.md`, with `ask` for `go_on` instead of the Review when `go_on`.
    fn template(go_on: bool) -> Vec<u8> {
        let ask = if go_on {
            "for = \"go_on\"\ntext = \"Go on?\""
        } else {
            "for = \"review\""
        };
        format!(
            r#"format = 1
name = "lead-dev-review"
slots = ["developer", "reviewer"]

[[steps]]
id = "take"
kind = "take"
next = "give-developer"

[[steps]]
id = "give-developer"
kind = "give"
slot = "developer"
next = "wait-developer"

[[steps]]
id = "wait-developer"
kind = "wait"
for = "reported"
next = "tests"

[[steps]]
id = "tests"
kind = "check"
argv = ["cargo", "test"]
next = "tests-passed"

[[steps]]
id = "tests-passed"
kind = "branch"
if_true = "give-reviewer"
if_false = {{ to = "give-developer", note = "The tests failed.", tail = true }}

[[steps]]
id = "give-reviewer"
kind = "give"
slot = "reviewer"
next = "wait-reviewer"

[[steps]]
id = "wait-reviewer"
kind = "wait"
for = "reported"
next = "review"

[[steps]]
id = "review"
kind = "ask"
{ask}
next = "tell-leader"

[[steps]]
id = "tell-leader"
kind = "message"
to = "leader"
text = "A task passed its review."
next = "take"
"#
        )
        .into_bytes()
    }

    fn role(slot: &str, role: v1::TeamRole) -> v1::FlowRoleBinding {
        v1::FlowRoleBinding {
            slot: slot.into(),
            to: Some(To::Role(role as i32)),
        }
    }

    /// The owner's statement for `flow`, made at `expected` + 1, signed by `key` as `device`.
    fn statement(
        key: &ring::signature::EcdsaKeyPair,
        device: &str,
        flow: Vec<u8>,
        bindings: Vec<v1::FlowRoleBinding>,
        expected: u64,
    ) -> Cmd {
        signed(key, device, flow, bindings, expected, |_| {})
    }

    /// [`statement`], changed by `edit` before it is signed.
    fn signed(
        key: &ring::signature::EcdsaKeyPair,
        device: &str,
        flow: Vec<u8>,
        bindings: Vec<v1::FlowRoleBinding>,
        expected: u64,
        edit: impl FnOnce(&mut v1::FlowStatement),
    ) -> Cmd {
        signed_in(key, device, flow, bindings, expected, None, edit)
    }

    /// [`signed`] under `agora-flow-enable-v2` (ADR-0169 Amendment D): added beside the flows in force with `replaces` empty, or
    /// replacing the flow of that hash.
    fn signed_v2(
        key: &ring::signature::EcdsaKeyPair,
        flow: Vec<u8>,
        expected: u64,
        replaces: &[u8],
        edit: impl FnOnce(&mut v1::FlowStatement),
    ) -> Cmd {
        signed_in(
            key,
            "dev-1",
            flow,
            Vec::new(),
            expected,
            Some(replaces),
            edit,
        )
    }

    fn signed_in(
        key: &ring::signature::EcdsaKeyPair,
        device: &str,
        flow: Vec<u8>,
        bindings: Vec<v1::FlowRoleBinding>,
        expected: u64,
        v2: Option<&[u8]>,
        edit: impl FnOnce(&mut v1::FlowStatement),
    ) -> Cmd {
        let now = crate::grants::now_ms();
        let mut s = v1::FlowStatement {
            project_id: P.into(),
            name: "lead-dev-review".into(),
            flow_sha256: ring::digest::digest(&ring::digest::SHA256, &flow)
                .as_ref()
                .to_vec(),
            flow,
            bindings,
            team_version: expected + 1,
            issued_at_ms: now,
            expires_at_ms: now + 60 * 60 * 1000,
            nonce: NONCE.into(),
            signer_device_id: device.into(),
            ..Default::default()
        };
        edit(&mut s);
        let message = match v2 {
            Some(replaces) => {
                s.replaces_flow_sha256 = replaces.to_vec();
                agora_protocol::flow::message_v2_of(&s)
            }
            None => agora_protocol::flow::message_of(&s),
        };
        let rng = ring::rand::SystemRandom::new();
        s.signature = key.sign(&rng, &message).unwrap().as_ref().to_vec();
        Cmd::FlowEnable(v1::FlowEnable {
            statement: Some(s),
            expected_team_version: expected,
        })
    }

    fn bound() -> Vec<v1::FlowRoleBinding> {
        vec![
            role("developer", v1::TeamRole::Developer),
            role("reviewer", v1::TeamRole::Reviewer),
        ]
    }

    fn info(n: &Node, cmd: Cmd) -> Result<v1::FlowInfo, Error> {
        match flow_command(&n.ctx, &cmd)?.result {
            Some(Ok_::Flow(info)) => Ok(info),
            other => panic!("not a flow: {other:?}"),
        }
    }

    fn stop(sha: &[u8]) -> Cmd {
        Cmd::FlowStop(v1::FlowStop {
            project_id: P.into(),
            flow_sha256: sha.to_vec(),
            task_id: String::new(),
        })
    }

    /// A node whose board writes `p` with Review, with a as its leader (team version 1).
    fn led(tag: &str) -> Node {
        let n = node_with(tag, &BTreeSet::from([P.to_string()]));
        n.run(set(0, who("a", 1), &RUN_A, v1::TeamRole::Leader))
            .unwrap();
        n
    }

    /// [`led`], on a board without Review.
    fn without_review(tag: &str) -> Node {
        let n = node_with(tag, &BTreeSet::new());
        n.run(set(0, who("a", 1), &RUN_A, v1::TeamRole::Leader))
            .unwrap();
        assert_eq!(n.mesh.flow_board_review(P), Some(false));
        n
    }

    const PINNED: &str = "format = 1\nname = \"lead-dev\"\nslots = [\"developer\"]\n\n\
        [[steps]]\nid = \"take\"\nkind = \"take\"\nnext = \"give-developer\"\n\n\
        [[steps]]\nid = \"give-developer\"\nkind = \"give\"\nslot = \"developer\"\nnext = \"wait-developer\"\n\n\
        [[steps]]\nid = \"wait-developer\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"tell-leader\"\n\n\
        [[steps]]\nid = \"tell-leader\"\nkind = \"message\"\nto = \"leader\"\ntext = \"Done.\"\nnext = \"take\"\n";

    /// A pinned enable of the one-slot flow for agent `agent`, made against team version `expected`, signed by `key` as `device` in the
    /// specialist domain (`domain`) or the ordinary one.
    fn pinned_enable(
        n: &Node,
        agent: v1::TeamAgentIdentity,
        pins: Vec<v1::SpecialistFlowBinding>,
        expected: u64,
        device: &str,
        domain: bool,
    ) -> v1::SpecialistFlowEnable {
        pinned_enable_of(
            n,
            PINNED.as_bytes().to_vec(),
            agent,
            pins,
            expected,
            device,
            domain,
        )
    }

    /// [`pinned_enable`] for the flow text `flow`.
    fn pinned_enable_of(
        n: &Node,
        flow: Vec<u8>,
        agent: v1::TeamAgentIdentity,
        pins: Vec<v1::SpecialistFlowBinding>,
        expected: u64,
        device: &str,
        domain: bool,
    ) -> v1::SpecialistFlowEnable {
        let now = crate::grants::now_ms();
        let mut s = v1::FlowStatement {
            project_id: P.into(),
            name: agora_core::flow::parse(&flow).unwrap().name,
            flow_sha256: ring::digest::digest(&ring::digest::SHA256, &flow)
                .as_ref()
                .to_vec(),
            flow,
            bindings: vec![v1::FlowRoleBinding {
                slot: "developer".into(),
                to: Some(To::Agent(agent)),
            }],
            team_version: expected + 1,
            issued_at_ms: now,
            expires_at_ms: now + 60 * 60 * 1000,
            nonce: NONCE.into(),
            signer_device_id: device.into(),
            signature: vec![0; 64],
            ..Default::default()
        };
        let mut e = v1::SpecialistFlowEnable {
            statement: Some(s.clone()),
            pins,
            expected_team_version: expected,
        };
        let rng = ring::rand::SystemRandom::new();
        let message = if domain {
            agora_protocol::flow::specialist_message(&e, now).unwrap()
        } else {
            agora_protocol::flow::message_of(&s)
        };
        s.signature = n.owner.sign(&rng, &message).unwrap().as_ref().to_vec();
        e.statement = Some(s);
        e
    }

    fn pin(run: [u8; 16], id: u64, revision: u64) -> v1::SpecialistFlowBinding {
        v1::SpecialistFlowBinding {
            slot: "developer".into(),
            role: Some(v1::SpecialistRevision { id, revision }),
            run_id: run.to_vec(),
        }
    }

    /// ADR-0185 step 04 (t-8420): the node takes a pinned flow for its own board as an ordinary one, with the signature in the specialist
    /// domain, the pins held by the team before the install and each pinned run live here. A refusal changes neither the team, the flow nor
    /// the store; the accepted record is the complete enable, passes the common rule, and a restart reads it back. The wire still says the
    /// capability is missing.
    #[test]
    fn the_node_takes_a_pinned_flow_only_whole_signed_in_its_domain_with_held_pins_and_live_runs() {
        use agora_mesh::specialists::check_pins;
        let n = node_with("flow-pinned", &BTreeSet::from([P.to_string()]));
        n.run(set(0, who("a", 1), &RUN_A, v1::TeamRole::Developer))
            .unwrap();
        let ask = |action| {
            n.mesh
                .specialist_request(
                    &v1::SpecialistRequest {
                        project_id: P.into(),
                        expected_team_version: match &action {
                            v1::specialist_request::Action::Create(_) => 1,
                            _ => 2,
                        },
                        action: Some(action),
                    },
                    |_| true,
                )
                .unwrap()
        };
        ask(v1::specialist_request::Action::Create(
            v1::SpecialistDefinition {
                name: "Design".into(),
                icon: "palette".into(),
                base: v1::TeamRole::Developer as i32,
                instructions: "Check focus".into(),
                role: None,
            },
        ));
        ask(v1::specialist_request::Action::Assign(
            v1::SpecialistAssignment {
                agent: Some(who("a", 1)),
                run_id: RUN_A.to_vec(),
                role: Some(v1::SpecialistRevision { id: 2, revision: 2 }),
            },
        ));
        assert_eq!(n.mesh.local_team(P).version(), 3);
        let live = |agent: &AgentId| (agent.as_str() == "a").then_some(RUN_A);
        let take = |e: &v1::SpecialistFlowEnable, live: &dyn Fn(&AgentId) -> Option<[u8; 16]>| {
            flow_specialist_enable(
                &n.ctx,
                n.ctx.mesh.as_ref().unwrap(),
                e,
                crate::grants::now_ms(),
                live,
            )
        };
        let good = pinned_enable(&n, who("a", 1), vec![pin(RUN_A, 2, 2)], 3, "dev-1", true);
        let before = n.store();
        let refused = |what: &str, r: Result<v1::FlowInfo, Error>, want: ErrorCode, field: &str| {
            let e = r.expect_err(what);
            assert_eq!(e.code, want, "{what}");
            let got = match e.params.get("field") {
                Some(agora_protocol::ParamValue::Str(f)) => f.as_str(),
                _ => "",
            };
            assert_eq!(got, field, "{what}");
            assert_eq!(n.mesh.local_team(P).version(), 3, "{what}: the team");
            assert!(n.mesh.flow_info(P).is_none(), "{what}: no flow");
            assert_eq!(n.store(), before, "{what}: the store");
        };
        let bad_sig = || ErrorCode::ApprovalSignatureInvalid;
        let invalid = || ErrorCode::ProtocolInvalidMessage;
        refused(
            "ordinary-domain signature",
            take(
                &pinned_enable(&n, who("a", 1), vec![pin(RUN_A, 2, 2)], 3, "dev-1", false),
                &live,
            ),
            bad_sig(),
            "",
        );
        refused(
            "unknown device",
            take(
                &pinned_enable(&n, who("a", 1), vec![pin(RUN_A, 2, 2)], 3, "dev-9", true),
                &live,
            ),
            bad_sig(),
            "",
        );
        refused(
            "wrong run",
            take(
                &pinned_enable(
                    &n,
                    who("a", 1),
                    vec![pin([0xcc; 16], 2, 2)],
                    3,
                    "dev-1",
                    true,
                ),
                &live,
            ),
            invalid(),
            "pins",
        );
        refused(
            "wrong revision",
            take(
                &pinned_enable(&n, who("a", 1), vec![pin(RUN_A, 3, 3)], 3, "dev-1", true),
                &live,
            ),
            invalid(),
            "pins",
        );
        refused(
            "pinned run not live here",
            take(&good, &|_| Some([0xdd; 16])),
            invalid(),
            "pins",
        );
        refused(
            "no process at all",
            take(&good, &|_| None),
            invalid(),
            "pins",
        );
        refused(
            "an agent the team does not have",
            take(
                &pinned_enable(
                    &n,
                    who("b", 2),
                    vec![pin([0xb1; 16], 2, 2)],
                    3,
                    "dev-1",
                    true,
                ),
                &live,
            ),
            invalid(),
            "flow",
        );
        refused(
            "stale team",
            take(
                &pinned_enable(&n, who("a", 1), vec![pin(RUN_A, 2, 2)], 2, "dev-1", true),
                &live,
            ),
            ErrorCode::FlowStaleVersion,
            "",
        );
        let mut no_pins = good.clone();
        no_pins.pins.clear();
        assert!(take(&no_pins, &live).is_err());
        assert_eq!(n.store(), before);
        // The wire (ADR-0185 step 14, t-9230: the capability is advertised): the enable reaches the same checks, never a missing
        // capability; no run of the pinned agent is live in this context, so its pins do not hold and nothing is stored.
        let wire = super::super::execute::execute(&n.ctx, &Cmd::SpecialistFlowEnable(good.clone()));
        assert_eq!(wire.unwrap_err().code, ErrorCode::ProtocolInvalidMessage);
        assert_eq!(n.store(), before);
        // Accepted: the team keeps the complete enable, and it passes the rule both writers share.
        let info = take(&good, &live).unwrap();
        assert_eq!(
            (info.team_version, info.state, info.name.as_str()),
            (4, FlowState::Enabled as i32, "lead-dev")
        );
        let team = n.mesh.local_team(P);
        assert_eq!(
            team.flow().map(|f| f.statement.clone()),
            Some(agora_protocol::flow::specialist_record(&good))
        );
        assert_eq!(check_pins(&team, &good, |_, _| true), Ok(()));
        // A restart reads the pinned record back exactly, and an ordinary flow still restores (the other test).
        let again = Arc::new(
            crate::mesh_server::MeshServer::new(
                &n.dir.join("m2"),
                agora_mesh::broker::Limits::default(),
            )
            .unwrap(),
        );
        again.open_local_boards(&n.dir.join("data"), "n", &BTreeSet::from([P.to_string()]));
        again.set_team_writer(true);
        assert_eq!(again.flow_info(P), Some(info));
        assert_eq!(
            again.local_team(P).flow().map(|f| f.statement.clone()),
            Some(agora_protocol::flow::specialist_record(&good))
        );
    }

    /// ADR-0185 steps 07 and 09c: a node's own board runs a pinned flow through take, message, move and wait steps and waits, refused, for
    /// the owner at a give while the pins do not hold, so nothing reaches an agent under stale pins. The owner's signature is
    /// vouched for in the specialist domain (a run whose record was signed in the ordinary one halts); no check is in force for it; the
    /// owner's stop of a task works; the same flow enabled again with the same pins goes on with its run, and as an ordinary flow
    /// of the same text starts afresh.
    #[test]
    fn a_pinned_flow_steps_on_a_node_and_waits_for_the_owner_before_any_give() {
        let n = node_with("flow-pinned-run", &BTreeSet::from([P.to_string()]));
        n.run(set(0, who("a", 1), &RUN_A, v1::TeamRole::Developer))
            .unwrap();
        let ask = |expected, action| {
            n.mesh
                .specialist_request(
                    &v1::SpecialistRequest {
                        project_id: P.into(),
                        expected_team_version: expected,
                        action: Some(action),
                    },
                    |_| true,
                )
                .unwrap()
        };
        ask(
            1,
            v1::specialist_request::Action::Create(v1::SpecialistDefinition {
                name: "Design".into(),
                icon: "palette".into(),
                base: v1::TeamRole::Developer as i32,
                instructions: "Check focus".into(),
                role: None,
            }),
        );
        ask(
            2,
            v1::specialist_request::Action::Assign(v1::SpecialistAssignment {
                agent: Some(who("a", 1)),
                run_id: RUN_A.to_vec(),
                role: Some(v1::SpecialistRevision { id: 2, revision: 2 }),
            }),
        );
        guarded(&n);
        let live = |agent: &AgentId| (agent.as_str() == "a").then_some(RUN_A);
        let take = |e: &v1::SpecialistFlowEnable| {
            flow_specialist_enable(
                &n.ctx,
                n.ctx.mesh.as_ref().unwrap(),
                e,
                crate::grants::now_ms(),
                &live,
            )
        };
        let task = agent_task(&n, "work");
        let good = pinned_enable(&n, who("a", 1), vec![pin(RUN_A, 2, 2)], 3, "dev-1", true);
        take(&good).unwrap();
        // The pins do not hold at the give (the default of the fake daemon): ADR-0185 step 09c waits for the owner, as step 07 did.
        n.mesh
            .set_flow_gives(Arc::new(ClaimFirst::default()) as Arc<_>);
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        let now = crate::grants::now_ms();
        let stored = |n: &Node| -> serde_json::Value {
            serde_json::from_slice(&n.store().unwrap()).unwrap()
        };
        n.mesh.drive_flows(now, &mut cache);
        let s = stored(&n);
        assert_eq!(
            s["flows"][0]["task"],
            task.as_str(),
            "taken by the pinned flow"
        );
        assert_eq!(s["flows"][0]["run"]["step"], 1, "at the give");
        assert_eq!(
            s["flows"][0]["run"]["paused"], "refused",
            "waiting for the owner"
        );
        let at_the_give = n.store();
        assert_eq!(
            n.mesh.drive_flows(now + 1000, &mut cache),
            0,
            "nothing more"
        );
        assert_eq!(n.store(), at_the_give);
        let stored_of = |bytes: &Option<Vec<u8>>| -> serde_json::Value {
            serde_json::from_slice(bytes.as_ref().unwrap()).unwrap()
        };
        // A restarted node finds the run still paused at the give: not lost, not resumed, and it writes nothing of it again.
        {
            let restarted = Arc::new(
                crate::mesh_server::MeshServer::new(
                    &n.dir.join("m4"),
                    agora_mesh::broker::Limits::default(),
                )
                .unwrap(),
            );
            restarted.open_local_boards(&n.dir.join("data"), "n", &BTreeSet::from([P.to_string()]));
            restarted.set_team_writer(true);
            restarted.set_flow_guard(Box::new(|_, _, _| Ok(())));
            assert_eq!(
                restarted.drive_flows(now + 1500, &mut Default::default()),
                0
            );
            // (Opening the store counts a revision; the run and the team are as they were.)
            let (was, now_stored) = (stored_of(&at_the_give), stored_of(&n.store()));
            assert_eq!(now_stored["flows"], was["flows"], "the run is as it was");
            assert_eq!(
                now_stored["flows"][0]["run"]["paused"], "refused",
                "still paused"
            );
            assert_eq!(now_stored["teams"], was["teams"]);
            assert_eq!(now_stored["tasks"], was["tasks"]);
            let (kept, runtime) = (
                restarted.local_team(P).flow().cloned().unwrap(),
                restarted.flow_info(P).unwrap(),
            );
            assert_eq!(runtime.state, FlowState::Enabled as i32);
            assert_eq!(
                kept.statement,
                agora_protocol::flow::specialist_record(&good)
            );
        }
        // Its checks are in force (the driver sends one only while the pins hold).
        assert!(in_force_now(&n).is_some());
        // The owner's stop of the task ends its run, named from the flow (and the flow goes on).
        info(
            &n,
            Cmd::FlowStop(v1::FlowStop {
                project_id: P.into(),
                flow_sha256: good.statement.as_ref().unwrap().flow_sha256.clone(),
                task_id: task.as_str().into(),
            }),
        )
        .unwrap();
        let s = stored(&n);
        assert!(
            s["flows"][0].get("task").is_none() || s["flows"][0]["run"]["phase"]["kind"] == "ended",
            "the task's run is over: {s}"
        );
        // Another card: taken, paused again. Enabled again with the same pins: the run is the same one, and the pause cleared.
        let second = agent_task(&n, "more");
        n.mesh.drive_flows(now + 2000, &mut cache);
        assert_eq!(stored(&n)["flows"][0]["task"], second.as_str());
        assert_eq!(stored(&n)["flows"][0]["run"]["paused"], "refused");
        let again = pinned_enable(&n, who("a", 1), vec![pin(RUN_A, 2, 2)], 4, "dev-1", true);
        take(&again).unwrap();
        let s = stored(&n);
        assert_eq!(
            s["flows"][0]["task"],
            second.as_str(),
            "the same run goes on"
        );
        assert!(
            s["flows"][0]["run"].get("paused").is_none(),
            "its pause cleared"
        );
        // The same text enabled as an ordinary flow starts afresh: no task in hand.
        let ordinary = pinned_enable(&n, who("a", 1), vec![pin(RUN_A, 2, 2)], 5, "dev-1", false)
            .statement
            .unwrap();
        info(
            &n,
            Cmd::FlowEnable(v1::FlowEnable {
                expected_team_version: 5,
                statement: Some(ordinary),
            }),
        )
        .unwrap();
        assert!(
            stored(&n)["flows"][0].get("task").is_none(),
            "an ordinary enable of the same text starts afresh"
        );
    }

    /// ADR-0185 step 07: a pinned run whose record was not signed in the specialist domain halts at its first step (the guard vouches
    /// for it in that domain only), as an ordinary run does when its signature no longer holds.
    #[test]
    fn a_pinned_run_is_vouched_for_in_the_specialist_domain_only() {
        let n = node_with("flow-pinned-guard", &BTreeSet::from([P.to_string()]));
        guarded(&n);
        let good = pinned_enable(&n, who("a", 1), vec![pin(RUN_A, 2, 2)], 3, "dev-1", true);
        let forged = pinned_enable(&n, who("a", 1), vec![pin(RUN_A, 2, 2)], 3, "dev-1", false);
        let guard = n.mesh.flow_guard_for_test().unwrap();
        let now = crate::grants::now_ms();
        let statement = |e: &v1::SpecialistFlowEnable| e.statement.clone().unwrap();
        assert!(guard(&statement(&good), Some(&good), now).is_ok());
        assert_eq!(
            guard(&statement(&forged), Some(&forged), now),
            Err(crate::mesh_server::flow_driver::FlowHalt::Signature)
        );
        // Without its enable, the same statement is judged as an ordinary one and fails: the pins can never be stripped.
        assert_eq!(
            guard(&statement(&good), None, now),
            Err(crate::mesh_server::flow_driver::FlowHalt::Signature)
        );
    }

    /// ADR-0169 decision 5 (t-6003 S3b-2): the owner's flow is taken at the next team version, kept on disk with the team (the store then
    /// at version 5) and read back after a restart; the lookup a node's checks use finds it while it is enabled.
    #[test]
    fn the_owners_flow_is_kept_with_the_team_and_found_while_it_is_enabled() {
        let n = led("flow-ok");
        let flow = info(
            &n,
            statement(&n.owner, "dev-1", template(false), bound(), 1),
        )
        .unwrap();
        assert_eq!(
            (flow.team_version, flow.state, flow.name.as_str()),
            (2, FlowState::Enabled as i32, "lead-dev-review")
        );
        assert_eq!(n.mesh.local_team(P).version(), 2);
        let stored: serde_json::Value = serde_json::from_slice(&n.store().unwrap()).unwrap();
        assert_eq!(
            stored["version"], 5,
            "a store holding a flow is at version 5"
        );
        assert_eq!(stored["flows"][0]["state"], "enabled");
        let in_force = n.mesh.flows_in_force();
        let (version, kept) = in_force(P, &flow.flow_sha256).expect("the flow in force");
        assert_eq!((version, kept.flow_sha256), (2, flow.flow_sha256.clone()));
        // A restart reads the flow back exactly.
        let again = Arc::new(
            crate::mesh_server::MeshServer::new(
                &n.dir.join("m2"),
                agora_mesh::broker::Limits::default(),
            )
            .unwrap(),
        );
        again.open_local_boards(&n.dir.join("data"), "n", &BTreeSet::from([P.to_string()]));
        again.set_team_writer(true);
        assert_eq!(again.flow_info(P), Some(flow));
    }

    /// ADR-0169: a statement the board cannot take is refused and changes nothing: another version than the team's, a statement that
    /// does not make the next version, another device's signature, an unbound slot, a step the schema has no card for.
    #[test]
    fn a_flow_the_writer_cannot_take_is_refused_and_nothing_changes() {
        let n = led("flow-refused");
        let code = |r: Result<v1::FlowInfo, Error>| r.unwrap_err().code;
        assert_eq!(
            code(info(
                &n,
                statement(&n.owner, "dev-1", template(false), bound(), 0)
            )),
            ErrorCode::FlowStaleVersion
        );
        let Cmd::FlowEnable(mut skewed) = statement(&n.owner, "dev-1", template(false), bound(), 1)
        else {
            unreachable!()
        };
        skewed.expected_team_version = 2;
        assert_eq!(
            code(info(&n, Cmd::FlowEnable(skewed))),
            ErrorCode::ProtocolInvalidMessage
        );
        assert_eq!(
            code(info(
                &n,
                statement(&n.owner, "dev-2", template(false), bound(), 1)
            )),
            ErrorCode::ApprovalSignatureInvalid
        );
        let one_slot = vec![role("developer", v1::TeamRole::Developer)];
        assert_eq!(
            code(info(
                &n,
                statement(&n.owner, "dev-1", template(false), one_slot, 1)
            )),
            ErrorCode::ProtocolInvalidMessage
        );
        assert_eq!(
            code(info(
                &n,
                statement(&n.owner, "dev-1", template(true), bound(), 1)
            )),
            ErrorCode::ProtocolInvalidMessage
        );
        assert_eq!(n.mesh.local_team(P).version(), 1);
        assert_eq!(n.mesh.flow_info(P), None);
    }

    /// t-6003 Q8: a board adopted for its team has no Review, so a flow that asks for one is refused there.
    #[test]
    fn a_flow_that_asks_for_a_review_is_refused_on_a_board_without_review() {
        let n = node_with("flow-review-off", &BTreeSet::new());
        n.run(set(0, who("a", 1), &RUN_A, v1::TeamRole::Leader))
            .unwrap();
        let refused = info(
            &n,
            statement(&n.owner, "dev-1", template(false), bound(), 1),
        );
        assert_eq!(refused.unwrap_err().code, ErrorCode::ProtocolInvalidMessage);
    }

    /// ADR-0169 decision 7: Stop names the flow in force; it is written durably, the flow is no longer in force, and enabling the same
    /// flow again (at the next version) goes on with it.
    #[test]
    fn a_stopped_flow_is_not_in_force_until_the_owner_enables_it_again() {
        let n = led("flow-stop");
        let flow = info(
            &n,
            statement(&n.owner, "dev-1", template(false), bound(), 1),
        )
        .unwrap();
        assert_eq!(
            info(&n, stop(&[0; 32])).unwrap_err().code,
            ErrorCode::FlowNotEnabled
        );
        let stopped = info(&n, stop(&flow.flow_sha256)).unwrap();
        assert_eq!(stopped.state, FlowState::Stopped as i32);
        assert!(in_force_now(&n).is_none());
        let stored: serde_json::Value = serde_json::from_slice(&n.store().unwrap()).unwrap();
        assert_eq!(stored["flows"][0]["state"], "stopped");
        assert_eq!(
            info(&n, stop(&flow.flow_sha256)).unwrap_err().code,
            ErrorCode::FlowNotEnabled,
            "nothing to stop"
        );
        let again = info(
            &n,
            statement(&n.owner, "dev-1", template(false), bound(), 2),
        )
        .unwrap();
        assert_eq!(
            (again.team_version, again.state),
            (3, FlowState::Enabled as i32)
        );
        assert!(in_force_now(&n).is_some());
    }

    /// t-6003 S3b-3a: a flow with no give or check, `take` → `message` to the leader → `move` to Blocked → `take`.
    const TRIAGE: &str = r#"format = 1
name = "triage"
slots = []

[[steps]]
id = "take"
kind = "take"
next = "tell"

[[steps]]
id = "tell"
kind = "message"
to = "leader"
text = "Look at this task."
next = "park"

[[steps]]
id = "park"
kind = "move"
column = "blocked"
next = "take"
"#;

    fn agent_task(n: &Node, title: &str) -> String {
        n.mesh
            .board_change_for_test(P, |m| {
                let task = m
                    .task_create(&AgentId::new("b"), title, "", &[])
                    .map_err(|_| invalid("task"))?;
                // As the person marks a card as next: a flow takes from To do.
                let next = v1::BoardTaskChange {
                    task_id: task.as_str().into(),
                    stage: Some(v1::TaskStage::Todo as i32),
                    ..Default::default()
                };
                let next = v1::board_edit::Edit::Change(next);
                m.edit_board(P, "owner", next, crate::grants::now_ms())
            })
            .unwrap()
            .as_str()
            .to_string()
    }

    /// The person puts the open card `task` in To do.
    fn put_in_to_do(n: &Node, task: &str) {
        let to_do = v1::board_edit::Edit::Change(v1::BoardTaskChange {
            task_id: task.into(),
            stage: Some(v1::TaskStage::Todo as i32),
            ..Default::default()
        });
        n.mesh
            .edit_own_board(P, to_do, crate::grants::now_ms())
            .unwrap();
    }

    /// The daemon's guard over `n`'s flows, with the machine's `flow` policy on while the switch holds.
    fn guarded(n: &Node) -> Arc<std::sync::atomic::AtomicBool> {
        use crate::mesh_server::flow_driver::FlowHalt;
        let on = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let (grants, policy) = (n.ctx.local_review_grants.clone().unwrap(), Arc::clone(&on));
        n.mesh
            .set_flow_guard(Box::new(move |statement, pinned, now| {
                if !policy.load(std::sync::atomic::Ordering::SeqCst) {
                    return Err(FlowHalt::PolicyOff);
                }
                match pinned {
                    None => grants.flow_statement_vouched(statement, now),
                    Some(enable) => grants.flow_specialist_vouched(enable, now),
                }
                .map_err(|_| FlowHalt::Signature)
            }));
        on
    }

    /// What the flow's own steps told `agent`: [`flow_notices`] without the lines that say the flow stands still (t-15681).
    fn flow_steps_told(n: &Node, agent: &str) -> Vec<String> {
        let mut told = flow_notices(n, agent);
        told.retain(|line| !stands_still(line));
        told
    }

    /// How often `agent` was told that a flow stands still until its owner starts it again (t-15681).
    fn flow_stops_told(n: &Node, agent: &str) -> usize {
        let told = flow_notices(n, agent);
        told.iter().filter(|line| stands_still(line)).count()
    }

    fn stands_still(line: &str) -> bool {
        line.contains("It goes on when the person who started it starts it again")
    }

    fn flow_notices(n: &Node, agent: &str) -> Vec<String> {
        let mesh = n.mesh.mesh();
        let mesh = mesh.lock().unwrap();
        mesh.inbox(&AgentId::new(agent), None, 100)
            .unwrap()
            .iter()
            .filter(|m| m.kind == "flow")
            .map(|m| m.body.clone())
            .collect()
    }

    fn reason(n: &Node, task: &str) -> String {
        let mesh = n.mesh.mesh();
        let entry = mesh.lock().unwrap().board_task(P, task).unwrap();
        entry.fields.map(|f| f.release_reason).unwrap_or_default()
    }

    /// t-6003 S3b-3a (ADR-0169 decisions 3 and 7, Q9): the driver takes the cards in the board's order, tells the leader the flow's
    /// fixed text, sets each card aside as Blocked (given back by the flow, so `take todo` never takes it again) and, with its tasks
    /// spent, pauses the whole flow (BUDGET_SPENT, written and told). Every step is in the store, read back after a restart.
    #[test]
    fn the_driver_takes_tells_and_sets_aside_until_the_tasks_are_spent() {
        let n = led("flow-drive");
        guarded(&n);
        let first = agent_task(&n, "first");
        let second = agent_task(&n, "second");
        let third = agent_task(&n, "third");
        let enable = signed(&n.owner, "dev-1", TRIAGE.into(), Vec::new(), 1, |s| {
            s.name = "triage".into();
            s.budget = Some(v1::FlowBudget {
                tasks: 2,
                ..Default::default()
            });
        });
        info(&n, enable).unwrap();
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        let now = crate::grants::now_ms();
        let steps = n.mesh.drive_flows(now, &mut cache);
        assert!(
            steps >= 6,
            "two cards taken, told and set aside, then the pause: {steps}"
        );
        assert_eq!(reason(&n, &first), "blocked");
        assert_eq!(reason(&n, &second), "blocked");
        assert_eq!(reason(&n, &third), "", "the budget took two tasks");
        assert_eq!(
            flow_steps_told(&n, "a"),
            [&first, &second].map(|t| format!("[flow triage] Look at this task. (task {t})"))
        );
        assert_eq!(flow_stops_told(&n, "a"), 1, "its spent budget, once");
        assert!(flow_notices(&n, "b").is_empty(), "the leader only");
        let paused = n.mesh.flow_info(P).unwrap();
        assert_eq!(paused.state, FlowState::BudgetSpent as i32);
        assert!(in_force_now(&n).is_none());
        let stored: serde_json::Value = serde_json::from_slice(&n.store().unwrap()).unwrap();
        assert_eq!(stored["flows"][0]["state"], "budget_spent");
        assert_eq!(stored["flows"][0]["tasks_taken"], 2);
        // Nothing more happens while it is paused.
        assert_eq!(n.mesh.drive_flows(now + 1000, &mut cache), 0);
        // A restart reads it back as it was.
        let again = Arc::new(
            crate::mesh_server::MeshServer::new(
                &n.dir.join("m2"),
                agora_mesh::broker::Limits::default(),
            )
            .unwrap(),
        );
        again.open_local_boards(&n.dir.join("data"), "n", &BTreeSet::from([P.to_string()]));
        again.set_team_writer(true);
        assert_eq!(again.flow_info(P), Some(paused));
    }

    /// t-6661 (ADR-0169 Amendment A decision 5): a machine's own board records each step the flow took on a card in the card's history,
    /// as the hub's runner does for a shared project: `FLOW_STEP`, the agent `flow:<name>`, the text `<step> · <why> · went back <n>`. A
    /// pass that takes no step writes none; a restart reads the lines back; a window's `TaskRead` of the card carries them.
    #[test]
    fn a_machines_own_board_records_each_flow_step_in_the_cards_history() {
        let n = led("flow-history");
        guarded(&n);
        let first = agent_task(&n, "first");
        let enable = signed(&n.owner, "dev-1", TRIAGE.into(), Vec::new(), 1, |s| {
            s.name = "triage".into();
            s.budget = Some(v1::FlowBudget {
                tasks: 1,
                ..Default::default()
            });
        });
        info(&n, enable).unwrap();
        let lines = |m: &crate::mesh_server::MeshServer| -> Vec<(i32, String, String)> {
            m.read_own_board(P, &first)
                .unwrap()
                .history
                .iter()
                .map(|e| (e.kind, e.actor_agent_id.clone(), e.text.clone()))
                .collect()
        };
        assert!(lines(&n.mesh).is_empty(), "nothing taken yet");
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        let now = crate::grants::now_ms();
        n.mesh.drive_flows(now, &mut cache);
        let step = |text: &str| {
            (
                v1::TaskHistoryKind::FlowStep as i32,
                "flow:triage".to_string(),
                text.to_string(),
            )
        };
        let want = vec![
            step("take · taken · went back 0"),
            step("tell · messaged · went back 0"),
            step("park · set_aside · went back 0"),
            // The run's last step, how it ended (a flow of one task: the budget is spent at the next take).
            step("park · next · went back 0"),
        ];
        assert_eq!(lines(&n.mesh), want);
        // A pass that takes no step writes none.
        n.mesh.drive_flows(now + 1000, &mut cache);
        assert_eq!(lines(&n.mesh), want);
        // They are in a file beside the store, never in the store: a node before this release reads the store as it always did.
        let stored: serde_json::Value = serde_json::from_slice(&n.store().unwrap()).unwrap();
        assert_eq!(stored["version"], 5, "the store's version is untouched");
        assert!(
            stored.get("history").is_none(),
            "no field an older node refuses"
        );
        let file: serde_json::Value = serde_json::from_slice(
            &std::fs::read(n.dir.join("data").join("local-task-board-history.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(file["history"][0]["task"], first.as_str());
        assert_eq!(file["history"][0]["lines"].as_array().unwrap().len(), 4);
        // A restart reads the lines back.
        let again = Arc::new(
            crate::mesh_server::MeshServer::new(
                &n.dir.join("m3"),
                agora_mesh::broker::Limits::default(),
            )
            .unwrap(),
        );
        again.open_local_boards(&n.dir.join("data"), "n", &BTreeSet::from([P.to_string()]));
        again.set_team_writer(true);
        assert_eq!(lines(&again), want);
    }

    /// ADR-0176 (t-6467 step 3): a restate says a flow's use right after the flow, zero before anything is counted; the driver tells it
    /// after its steps, at most every 5 s, then nothing while it stays the same; out of force, nothing is told or said again.
    #[test]
    fn the_driver_tells_a_flows_use_when_it_changes_and_again_after_a_restate() {
        use v1::event::Body;
        let n = led("flow-use");
        guarded(&n);
        agent_task(&n, "first");
        agent_task(&n, "second");
        // A third task left in its budget: it stays enabled, waiting for one.
        let enable = signed(&n.owner, "dev-1", TRIAGE.into(), Vec::new(), 1, |s| {
            s.name = "triage".into();
            s.budget = Some(v1::FlowBudget {
                tasks: 3,
                ..Default::default()
            });
        });
        let flow = info(&n, enable).unwrap();
        let uses = |events: &[Body]| -> Vec<v1::FlowUseChanged> {
            events
                .iter()
                .filter_map(|e| match e {
                    Body::FlowUseChanged(c) => Some(c.clone()),
                    _ => None,
                })
                .collect()
        };
        let zero = v1::FlowUse::default();
        let restated = n.mesh.board_flow_events_for_test(true);
        assert_eq!(uses(&restated).len(), 1, "{restated:?}");
        assert_eq!(
            uses(&restated)[0].r#use,
            Some(zero),
            "nothing counted yet: the zero"
        );
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        let now = crate::grants::now_ms();
        // Within 5 s of the restate's count, the change waits.
        n.mesh.drive_flows(now, &mut cache);
        assert!(uses(&n.mesh.board_flow_events_for_test(false)).is_empty());
        n.mesh.drive_flows(now + 5_000, &mut cache);
        let told = uses(&n.mesh.board_flow_events_for_test(false));
        assert_eq!(told.len(), 1, "one count a pass: {told:?}");
        assert_eq!(told[0].project_id, P);
        assert_eq!(told[0].flow_sha256, flow.flow_sha256);
        let taken = v1::FlowUse {
            tasks_taken: 2,
            checks_this_hour: 0,
        };
        assert_eq!(told[0].r#use, Some(taken));
        // The same count: nothing more.
        n.mesh.drive_flows(now + 11_000, &mut cache);
        assert!(uses(&n.mesh.board_flow_events_for_test(false)).is_empty());
        // Told everything again: the flow, then its use as last told.
        let restated = n.mesh.board_flow_events_for_test(true);
        let at = |want: fn(&Body) -> bool| restated.iter().position(want).expect("in the restate");
        let changed = at(|e| matches!(e, Body::FlowChanged(c) if c.project_id == P));
        let used = at(|e| matches!(e, Body::FlowUseChanged(c) if c.project_id == P));
        assert!(changed < used, "{restated:?}");
        assert_eq!(uses(&restated)[0].r#use, Some(taken));
        // Stopped, it is out of force: no count is told or said again.
        info(&n, stop(&flow.flow_sha256)).unwrap();
        n.mesh.drive_flows(now + 17_000, &mut cache);
        assert!(uses(&n.mesh.board_flow_events_for_test(false)).is_empty());
        assert!(uses(&n.mesh.board_flow_events_for_test(true)).is_empty());
    }

    /// ADR-0169 Amendment B (t-6526 step 3): a `message` step to the person is told to the hub after the step's commit, naming the
    /// flow's version, the task and the step only (never its text or a recipient); a message to the leader is not.
    #[test]
    fn the_driver_tells_the_hub_a_message_step_to_the_person_by_its_step() {
        use v1::event::Body;
        let n = led("flow-person");
        guarded(&n);
        let first = agent_task(&n, "first");
        let flow_toml = TRIAGE.replace(
            "[[steps]]\nid = \"park\"",
            "[[steps]]\nid = \"say\"\nkind = \"message\"\nto = \"person\"\ntext = \"Look at it, please.\"\nnext = \"park\"\n\n[[steps]]\nid = \"park\"",
        )
        .replace("text = \"Look at this task.\"\nnext = \"park\"", "text = \"Look at this task.\"\nnext = \"say\"");
        assert!(
            flow_toml.contains("id = \"say\""),
            "the person's step is in"
        );
        assert!(agora_core::flow::parse(flow_toml.as_bytes()).is_ok());
        let enable = signed(&n.owner, "dev-1", flow_toml.into(), Vec::new(), 1, |s| {
            s.name = "triage".into();
            s.budget = Some(v1::FlowBudget {
                tasks: 1,
                ..Default::default()
            });
        });
        let flow = info(&n, enable).unwrap();
        let _ = n.mesh.board_flow_events_for_test(false);
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
        // Told everything again (a new link, a failed write's retry): the message is kept, after the flows stated.
        let events = n.mesh.board_flow_events_for_test(true);
        let at = |want: fn(&Body) -> bool| events.iter().position(want).expect("told");
        assert!(
            at(|e| matches!(e, Body::FlowChanged(_)))
                < at(|e| matches!(e, Body::FlowPersonMessage(_))),
            "{events:?}"
        );
        let told: Vec<v1::FlowPersonMessage> = events
            .into_iter()
            .filter_map(|e| match e {
                Body::FlowPersonMessage(m) => Some(m),
                _ => None,
            })
            .collect();
        assert_eq!(told.len(), 1, "{told:?}");
        assert_eq!(
            (
                told[0].project_id.as_str(),
                told[0].flow_sha256.clone(),
                told[0].task_id.as_str(),
                told[0].step_id.as_str()
            ),
            (P, flow.flow_sha256.clone(), first.as_str(), "say")
        );
        assert!(told[0].at_ms > 0);
        assert_eq!(reason(&n, &first), "blocked", "the run went on past it");
        // Told once.
        assert!(!n
            .mesh
            .board_flow_events_for_test(false)
            .iter()
            .any(|e| matches!(e, Body::FlowPersonMessage(_))));
    }

    /// t-6003 S3b-3a (Q4): a run that stands at a give (S3b-3b gives) waits there through a restart; Stop pauses it and enabling the
    /// same flow again goes on with the same task; past its end the flow is EXPIRED.
    #[test]
    fn a_run_waits_through_a_restart_pauses_on_stop_and_goes_on_when_enabled_again() {
        let n = led("flow-wait");
        guarded(&n);
        let task = agent_task(&n, "work");
        let flow = info(
            &n,
            statement(&n.owner, "dev-1", template(false), bound(), 1),
        )
        .unwrap();
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        let now = crate::grants::now_ms();
        n.mesh.drive_flows(now, &mut cache);
        let run = |stored: &serde_json::Value| stored["flows"][0]["run"].clone();
        let stored: serde_json::Value = serde_json::from_slice(&n.store().unwrap()).unwrap();
        assert_eq!(stored["flows"][0]["task"], task.as_str());
        assert_eq!(run(&stored)["step"], 1, "at give-developer");
        assert_eq!(run(&stored)["phase"]["kind"], "at");
        assert_eq!(
            n.mesh.drive_flows(now + 1000, &mut cache),
            0,
            "it waits at the give"
        );
        // A restarted node finds it waiting at the same step, and does nothing of it again.
        let restarted = Arc::new(
            crate::mesh_server::MeshServer::new(
                &n.dir.join("m3"),
                agora_mesh::broker::Limits::default(),
            )
            .unwrap(),
        );
        restarted.open_local_boards(&n.dir.join("data"), "n", &BTreeSet::from([P.to_string()]));
        restarted.set_team_writer(true);
        let before = n.store().unwrap();
        assert_eq!(
            restarted.drive_flows(now + 2000, &mut Default::default()),
            0
        );
        assert_eq!(n.store().unwrap(), before, "nothing written");
        drop(restarted);
        info(&n, stop(&flow.flow_sha256)).unwrap();
        let stored: serde_json::Value = serde_json::from_slice(&n.store().unwrap()).unwrap();
        assert_eq!(run(&stored)["paused"], "stopped");
        let again = info(
            &n,
            statement(&n.owner, "dev-1", template(false), bound(), 2),
        )
        .unwrap();
        assert_eq!(again.state, FlowState::Enabled as i32);
        let stored: serde_json::Value = serde_json::from_slice(&n.store().unwrap()).unwrap();
        assert_eq!(
            stored["flows"][0]["task"],
            task.as_str(),
            "the same task in hand"
        );
        assert!(run(&stored).get("paused").is_none(), "going on");
        // Past the statement's end the flow is EXPIRED and its run waits.
        n.mesh.drive_flows(now + 2 * 60 * 60 * 1000, &mut cache);
        assert_eq!(
            n.mesh.flow_info(P).unwrap().state,
            FlowState::Expired as i32
        );
    }

    /// t-6653 (ADR-0169 decision 7): the owner's Stop of one task's run ends that run only. The flow stays in force, the run is ended
    /// as stopped, and the card is not taken again by the flow's next take; another task is.
    #[test]
    fn a_stop_of_one_tasks_run_ends_that_run_and_the_flow_goes_on() {
        let n = led("flow-stop-task");
        guarded(&n);
        let first = agent_task(&n, "work");
        let flow = info(
            &n,
            statement(&n.owner, "dev-1", template(false), bound(), 1),
        )
        .unwrap();
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        let now = crate::grants::now_ms();
        n.mesh.drive_flows(now, &mut cache);
        let stored = |n: &Node| -> serde_json::Value {
            serde_json::from_slice(&n.store().unwrap()).unwrap()
        };
        assert_eq!(stored(&n)["flows"][0]["task"], first.as_str());
        let stopped = info(
            &n,
            Cmd::FlowStop(v1::FlowStop {
                project_id: P.into(),
                flow_sha256: flow.flow_sha256.clone(),
                task_id: first.as_str().into(),
            }),
        )
        .unwrap();
        assert_eq!(stopped.state, FlowState::Enabled as i32, "the flow goes on");
        assert_eq!(
            n.mesh.flow_info(P).unwrap().state,
            FlowState::Enabled as i32
        );
        let s = stored(&n);
        assert!(
            s["flows"][0].get("task").is_none() || s["flows"][0]["run"]["phase"]["kind"] == "ended",
            "the task's run is over: {s}"
        );
        // Another task is taken next, never the stopped one again.
        let second = agent_task(&n, "more");
        n.mesh.drive_flows(now + 1000, &mut cache);
        n.mesh.drive_flows(now + 2000, &mut cache);
        assert_eq!(stored(&n)["flows"][0]["task"], second.as_str());
        // A stop naming a task the flow does not hold is refused.
        assert_eq!(
            info(
                &n,
                Cmd::FlowStop(v1::FlowStop {
                    project_id: P.into(),
                    flow_sha256: flow.flow_sha256.clone(),
                    task_id: "t-nope".into(),
                }),
            )
            .unwrap_err()
            .code,
            ErrorCode::FlowNotEnabled
        );
        // t-15828: only the person's To do gives the stopped card back to the flow, as a new run: not another edit, a refused one, nor
        // the same flow started again. It is written with the edit.
        let passed_over = |n: &Node| stored(n)["flows"][0]["stopped"].clone();
        assert_eq!(passed_over(&n), serde_json::json!([first]));
        let edit = |title: Option<String>, stage: Option<v1::TaskStage>| {
            v1::board_edit::Edit::Change(v1::BoardTaskChange {
                task_id: first.clone(),
                title,
                stage: stage.map(|s| s as i32),
                ..Default::default()
            })
        };
        let person = |edit| n.mesh.edit_own_board(P, edit, now + 3000);
        person(edit(Some("other words".into()), None)).unwrap();
        person(edit(None, Some(v1::TaskStage::Unspecified))).unwrap();
        person(edit(Some(" ".into()), Some(v1::TaskStage::Todo))).unwrap_err();
        info(
            &n,
            statement(&n.owner, "dev-1", template(false), bound(), 2),
        )
        .unwrap();
        assert_eq!(passed_over(&n), serde_json::json!([first]));
        person(edit(None, Some(v1::TaskStage::Todo))).unwrap();
        assert!(passed_over(&n).is_null(), "{}", stored(&n));
        info(
            &n,
            Cmd::FlowStop(v1::FlowStop {
                project_id: P.into(),
                flow_sha256: flow.flow_sha256.clone(),
                task_id: second,
            }),
        )
        .unwrap();
        n.mesh.drive_flows(now + 4000, &mut cache);
        n.mesh.drive_flows(now + 5000, &mut cache);
        assert_eq!(stored(&n)["flows"][0]["task"], first.as_str());
    }

    /// ADR-0169 Amendment D (t-11088 b4a, the node's twin of the hub's b3a): a machine's own board keeps a run for each flow in force,
    /// each stepped on its own. A card one flow's run holds is never taken by another's; a Stop by hash stops that flow and the other
    /// goes on; a Stop with no hash (an older window's) stops every flow in force, one paused at its budget included, answers with the
    /// one enabled last and names no task. Both runs are read back after a restart.
    #[test]
    fn a_machines_board_runs_each_flow_on_its_own_and_never_one_card_in_two_runs() {
        let n = led("flow-many");
        guarded(&n);
        let work = agent_task(&n, "work");
        let first = info(
            &n,
            statement(&n.owner, "dev-1", template(false), bound(), 1),
        )
        .unwrap();
        let Cmd::FlowEnable(v1::FlowEnable {
            statement: Some(triage),
            ..
        }) = signed(&n.owner, "dev-1", TRIAGE.into(), Vec::new(), 2, |s| {
            s.name = "triage".into();
            s.budget = Some(v1::FlowBudget {
                tasks: 1,
                ..Default::default()
            });
        })
        else {
            panic!("an enable");
        };
        let triage_sha = triage.flow_sha256.clone();
        assert!(n.mesh.add_flow_for_test(
            P,
            2,
            crate::mesh_server::team_writer::flow_of(&triage).unwrap()
        ));
        let stored = |n: &Node| -> serde_json::Value {
            serde_json::from_slice(&n.store().unwrap()).unwrap()
        };
        let task_of_flow = |n: &Node, sha: &[u8]| {
            let hex: String = sha.iter().map(|b| format!("{b:02x}")).collect();
            stored(n)["flows"]
                .as_array()
                .unwrap()
                .iter()
                .find(|f| f["sha256"] == hex.as_str())
                .map(|f| f["task"].clone())
                .unwrap()
        };
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        let now = crate::grants::now_ms();
        n.mesh.drive_flows(now, &mut cache);
        // The flow enabled first took the card and waits at its give; the other passed over it.
        assert_eq!(task_of_flow(&n, &first.flow_sha256), work.as_str());
        assert!(task_of_flow(&n, &triage_sha).is_null(), "one task, one run");
        assert_eq!(reason(&n, &work), "", "never set aside by the other");
        assert!(flow_notices(&n, "a").is_empty());
        // A card no run holds is the other's to take: told, set aside, and its budget of one is spent.
        let more = agent_task(&n, "more");
        n.mesh.drive_flows(now + 1000, &mut cache);
        n.mesh.drive_flows(now + 2000, &mut cache);
        assert_eq!(reason(&n, &more), "blocked");
        assert_eq!(
            flow_steps_told(&n, "a"),
            [format!("[flow triage] Look at this task. (task {more})")]
        );
        assert_eq!(flow_stops_told(&n, "a"), 1, "its spent budget, once");
        let state_of = |n: &Node, sha: &[u8]| n.mesh.flow_info_by(P, sha).unwrap().state;
        assert_eq!(state_of(&n, &triage_sha), FlowState::BudgetSpent as i32);
        assert_eq!(
            state_of(&n, &first.flow_sha256),
            FlowState::Enabled as i32,
            "the first goes on"
        );
        // A restart reads both runs back.
        let restarted = Arc::new(
            crate::mesh_server::MeshServer::new(
                &n.dir.join("m-many"),
                agora_mesh::broker::Limits::default(),
            )
            .unwrap(),
        );
        restarted.open_local_boards(&n.dir.join("data"), "n", &BTreeSet::from([P.to_string()]));
        restarted.set_team_writer(true);
        assert_eq!(stored(&n)["flows"].as_array().unwrap().len(), 2);
        assert_eq!(
            restarted.flow_info_by(P, &first.flow_sha256),
            n.mesh.flow_info_by(P, &first.flow_sha256)
        );
        assert_eq!(
            restarted.flow_info_by(P, &triage_sha),
            n.mesh.flow_info_by(P, &triage_sha)
        );
        drop(restarted);
        // No hash with a task: refused, one task's run is always one flow's.
        let every_of = |task: &str| {
            Cmd::FlowStop(v1::FlowStop {
                project_id: P.into(),
                flow_sha256: Vec::new(),
                task_id: task.into(),
            })
        };
        assert_eq!(
            info(&n, every_of(&work)).unwrap_err(),
            invalid("flow_sha256")
        );
        // No hash: every flow in force stops, the one paused at its budget included; the answer is the one enabled last.
        let stopped = info(&n, every_of("")).unwrap();
        assert_eq!(stopped.flow_sha256, triage_sha);
        assert_eq!(stopped.state, FlowState::Stopped as i32);
        assert_eq!(state_of(&n, &triage_sha), FlowState::Stopped as i32);
        assert_eq!(state_of(&n, &first.flow_sha256), FlowState::Stopped as i32);
        assert_eq!(n.mesh.drive_flows(now + 3000, &mut cache), 0);
        assert_eq!(
            info(&n, every_of("")).unwrap_err().code,
            ErrorCode::FlowNotEnabled,
            "nothing left to stop"
        );
        // The owner enables one again (a v1 statement replaces every flow in force): only that one is kept, its run going on.
        let again = info(
            &n,
            statement(&n.owner, "dev-1", template(false), bound(), 3),
        )
        .unwrap();
        assert_eq!(again.flow_sha256, first.flow_sha256);
        assert_eq!(stored(&n)["flows"].as_array().unwrap().len(), 1);
        assert_eq!(task_of_flow(&n, &first.flow_sha256), work.as_str());
        assert!(n.mesh.flow_info_by(P, &triage_sha).is_none());
    }

    /// [`TRIAGE`] named `name`, taking only the cards labelled `label` when one is given.
    fn triage(name: &str, label: Option<&str>) -> Vec<u8> {
        let take = match label {
            Some(label) => format!("kind = \"take\"\nlabel = \"{label}\""),
            None => "kind = \"take\"".to_string(),
        };
        TRIAGE
            .replace("name = \"triage\"", &format!("name = \"{name}\""))
            .replace("kind = \"take\"", &take)
            .into_bytes()
    }

    /// ADR-0169 Amendment D (t-11088 b4b, the node's twin of the hub's b3b): on a machine's own board the owner's statement does what
    /// the domain of its signature says. Under v1 it replaces every flow in force; under v2 it adds one beside them, or replaces the one
    /// it names (one no longer in force: `flow.stale_version`). A flow whose take could take another's card is refused with `flow.overlap`;
    /// one stopped never blocks its successor (it leaves the team in the same version); eight are the most (`flow.too_many`). Each flow
    /// that leaves is told `REPLACED` before the new one is told `ENABLED`, and its run leaves the store.
    #[test]
    fn a_machines_board_adds_a_flow_beside_the_others_or_replaces_one_as_its_signature_says() {
        let n = led("flow-add");
        let enable = |name: &str, label: Option<&str>, expected: u64, v2: Option<&[u8]>| {
            let flow = triage(name, label);
            let named = |s: &mut v1::FlowStatement| s.name = name.into();
            info(
                &n,
                match v2 {
                    None => signed(&n.owner, "dev-1", flow, Vec::new(), expected, named),
                    Some(replaces) => signed_v2(&n.owner, flow, expected, replaces, named),
                },
            )
        };
        let states = |changes: Vec<v1::FlowChanged>| {
            changes
                .into_iter()
                .map(|c| (c.name, FlowState::try_from(c.state).unwrap()))
                .collect::<Vec<_>>()
        };
        let told = || states(n.mesh.board_flows_for_test(false));
        let in_force = || states(n.mesh.board_flows_for_test(true));
        let runs = || {
            let stored: serde_json::Value = serde_json::from_slice(&n.store().unwrap()).unwrap();
            stored["flows"].as_array().unwrap().len()
        };
        let e = |name: &str| (name.to_string(), FlowState::Enabled);
        let r = |name: &str| (name.to_string(), FlowState::Replaced);
        let bugs = enable("bugs", Some("bug"), 1, None).unwrap();
        assert_eq!(told(), [e("bugs")]);
        let features = enable("features", Some("feature"), 2, Some(&[])).unwrap();
        assert_eq!(told(), [e("features")], "added: nothing left");
        assert_eq!(in_force(), [e("bugs"), e("features")]);
        assert_eq!(runs(), 2);
        // A replacement takes the place of the flow it names only.
        enable("bugs-two", Some("bug"), 3, Some(&bugs.flow_sha256)).unwrap();
        assert_eq!(told(), [r("bugs"), e("bugs-two")]);
        assert_eq!(in_force(), [e("features"), e("bugs-two")]);
        assert_eq!(
            enable("other", Some("other"), 4, Some(&bugs.flow_sha256)).unwrap_err(),
            Error::new(ErrorCode::FlowStaleVersion),
            "it replaced one no longer in force"
        );
        // A take that could take another flow's card: the same label, or none at all.
        let overlap = Error::new(ErrorCode::FlowOverlap)
            .with("flow", "features")
            .with("step", "take");
        assert_eq!(
            enable("more-features", Some("feature"), 4, Some(&[])).unwrap_err(),
            overlap
        );
        assert_eq!(
            enable("anything", None, 4, Some(&[])).unwrap_err().code,
            ErrorCode::FlowOverlap
        );
        // A stopped flow never blocks its successor: it leaves the team with the add.
        info(&n, stop(&features.flow_sha256)).unwrap();
        assert_eq!(told(), [("features".to_string(), FlowState::Stopped)]);
        // ADR-0212: another Agora this machine joins now would not hear of it; the one in force it would.
        assert_eq!(
            n.mesh.finished_local_cards(),
            [crate::mesh_server::flow_id(&features.flow_sha256)]
        );
        enable("features-two", Some("feature"), 4, Some(&[])).unwrap();
        assert_eq!(told(), [r("features"), e("features-two")]);
        assert_eq!(in_force(), [e("bugs-two"), e("features-two")]);
        assert_eq!(runs(), 2, "the stopped one's run left with it");
        // Eight at most.
        for i in 0..6u64 {
            let (name, label) = (format!("f{i}"), format!("l{i}"));
            enable(&name, Some(&label), 5 + i, Some(&[])).unwrap();
        }
        assert_eq!(runs(), 8);
        assert_eq!(
            enable("f9", Some("l9"), 11, Some(&[])).unwrap_err(),
            Error::new(ErrorCode::FlowTooMany).with("limit", "8")
        );
        told();
        // A v1 statement replaces them all, each told.
        let all = enable("all", Some("x"), 11, None).unwrap().flow_sha256;
        let replaced = told();
        assert_eq!(replaced.len(), 9);
        assert!(replaced[..8].iter().all(|(_, s)| *s == FlowState::Replaced));
        assert_eq!(replaced[8], e("all"));
        assert_eq!(in_force(), [e("all")]);
        assert_eq!(runs(), 1);
        // A flow paused at its budget stays in force: one beside it whose take could take its cards is refused,
        // and it stays.
        assert!(n
            .mesh
            .set_flow_state_for_test(P, &all, FlowState::BudgetSpent));
        told();
        assert_eq!(
            enable("more-x", Some("x"), 12, Some(&[])).unwrap_err(),
            Error::new(ErrorCode::FlowOverlap)
                .with("flow", "all")
                .with("step", "take")
        );
        assert_eq!(in_force(), [("all".to_string(), FlowState::BudgetSpent)]);
        assert_eq!(runs(), 1);
        // t-15715: the owner's Stop ends it by its hash, once, and its place and its cards are free.
        info(&n, stop(&all)).unwrap();
        assert_eq!(told(), [("all".to_string(), FlowState::Stopped)]);
        assert_eq!(
            info(&n, stop(&all)).unwrap_err().code,
            ErrorCode::FlowNotEnabled
        );
        assert!(told().is_empty());
        enable("more-x", Some("x"), 12, Some(&[])).unwrap();
        assert_eq!(in_force(), [e("more-x")]);
        assert_eq!(runs(), 1);
    }

    /// t-6003 Q9: a flow that moves a card to Doing is refused on a machine's own board; there a card is Doing only by a give.
    #[test]
    fn a_flow_that_moves_a_card_to_doing_is_refused_on_a_machines_board() {
        let n = led("flow-doing");
        let doing = TRIAGE.replace("column = \"blocked\"", "column = \"doing\"");
        let enable = signed(&n.owner, "dev-1", doing.into_bytes(), Vec::new(), 1, |s| {
            s.name = "triage".into();
        });
        assert_eq!(
            info(&n, enable).unwrap_err().code,
            ErrorCode::ProtocolInvalidMessage
        );
    }

    /// agent-224 on S3b-3a: each step checks the owner's statement and the machine's policy again. With the policy off the run in hand
    /// pauses (written once) and nothing more is done; with no guard nothing runs at all.
    #[test]
    fn a_flow_pauses_when_the_machine_turns_its_policy_off() {
        let n = led("flow-policy");
        let task = agent_task(&n, "work");
        info(
            &n,
            statement(&n.owner, "dev-1", template(false), bound(), 1),
        )
        .unwrap();
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        let now = crate::grants::now_ms();
        let stored = |n: &Node| -> serde_json::Value {
            serde_json::from_slice(&n.store().unwrap()).unwrap()
        };
        assert_eq!(
            n.mesh.drive_flows(now, &mut cache),
            0,
            "no guard: nothing runs"
        );
        let on = guarded(&n);
        on.store(false, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(
            n.mesh.drive_flows(now, &mut cache),
            0,
            "policy off: no take"
        );
        assert!(stored(&n)["flows"][0].get("task").is_none());
        on.store(true, std::sync::atomic::Ordering::SeqCst);
        n.mesh.drive_flows(now, &mut cache);
        assert_eq!(stored(&n)["flows"][0]["task"], task.as_str());
        assert!(stored(&n)["flows"][0]["run"].get("paused").is_none());
        // The policy goes off with the run in hand: it pauses before its next step, written once.
        on.store(false, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(n.mesh.drive_flows(now + 1000, &mut cache), 1);
        assert_eq!(stored(&n)["flows"][0]["run"]["paused"], "refused");
        assert_eq!(n.mesh.drive_flows(now + 2000, &mut cache), 0);
    }

    /// agent-224 on S3b-3a: an owner's device removed while its flow is enabled stops the flow's next step here: the run in hand
    /// pauses (refused) and stays paused when the flow is driven again.
    #[test]
    fn a_flow_pauses_when_its_signing_device_is_no_longer_trusted() {
        let n = led("flow-untrusted");
        guarded(&n);
        let task = agent_task(&n, "work");
        info(
            &n,
            statement(&n.owner, "dev-1", template(false), bound(), 1),
        )
        .unwrap();
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        let now = crate::grants::now_ms();
        n.mesh.drive_flows(now, &mut cache);
        let stored = |n: &Node| -> serde_json::Value {
            serde_json::from_slice(&n.store().unwrap()).unwrap()
        };
        assert_eq!(stored(&n)["flows"][0]["task"], task.as_str());
        assert!(stored(&n)["flows"][0]["run"].get("paused").is_none());
        std::fs::remove_file(
            n.dir
                .join("data")
                .join(crate::approvals::TRUSTED_DEVICES_FILE),
        )
        .unwrap();
        assert_eq!(
            n.mesh.drive_flows(now + 1000, &mut cache),
            1,
            "the pause, written"
        );
        assert_eq!(stored(&n)["flows"][0]["run"]["paused"], "refused");
        assert_eq!(
            n.mesh.drive_flows(now + 2000, &mut cache),
            0,
            "written once"
        );
    }

    /// t-6003 S3b-3b: take → give the developer → wait for the report (given back: give it again, with the flow's note) → tell the
    /// leader.
    const GIVE: &str = r#"format = 1
name = "give"
slots = ["developer"]

[[steps]]
id = "take"
kind = "take"
next = "give"

[[steps]]
id = "give"
kind = "give"
slot = "developer"
next = "wait"

[[steps]]
id = "wait"
kind = "wait"
for = "reported"
next = "tell"
given_back = { to = "give", note = "Please try again." }

[[steps]]
id = "tell"
kind = "message"
to = "leader"
text = "Reported."
next = "take"
"#;

    /// The daemon's part of a give, as the tests make it: the first agent bound to the slot gets the card through the driver's claim,
    /// or the refusal set here is the answer.
    #[derive(Default)]
    struct ClaimFirst {
        /// The machine's project is being paused (ADR-0210).
        pausing: std::sync::atomic::AtomicBool,
        /// Every agent but the last candidate is busy.
        only_last: std::sync::atomic::AtomicBool,
        /// ADR-0185 step 09c: whether the owner's pins hold, as the daemon would say (a pinned flow gives and checks only while they do).
        pins: std::sync::atomic::AtomicBool,
        /// ADR-0185 step 10: the pre-step guard sees no stale pin (so a test can reach the give's and the check's own pin checks), and, with
        /// `pins` false, whether a pinned run is only not seen running (`missing`) or definitely left.
        blind: std::sync::atomic::AtomicBool,
        missing: std::sync::atomic::AtomicBool,
        /// Run once, the next time the driver asks whether the pins hold (after it, a change of the team between the check and the commit).
        pins_hook: std::sync::Mutex<Option<Box<dyn FnOnce() + Send>>>,
        /// Run once, between the decision of the next give or check and its write.
        between: std::sync::Mutex<Option<Box<dyn FnOnce() + Send>>>,
        refusal: std::sync::Mutex<Option<crate::mesh_server::flow_driver::FlowGiveRefusal>>,
        /// Why the give waits when the board refuses the claim, as the daemon says it (`claim` with none).
        refused_as: std::sync::Mutex<Option<&'static str>>,
        prompts: std::sync::Mutex<Vec<String>>,
        /// The board's store file, and what it held right after each claim.
        store: std::sync::Mutex<Option<PathBuf>>,
        after_claim: std::sync::Mutex<Vec<Vec<u8>>>,
    }

    impl crate::mesh_server::flow_driver::FlowGives for ClaimFirst {
        fn flow_give(
            &self,
            g: &mut crate::mesh_server::flow_driver::FlowGive<'_>,
        ) -> Result<AgentId, crate::mesh_server::flow_driver::FlowGiveRefusal> {
            use crate::mesh_server::flow_driver::FlowGiveRefusal::Wait;
            if let Some(refusal) = *self.refusal.lock().unwrap() {
                return Err(refusal);
            }
            if let Some(between) = self.between.lock().unwrap().take() {
                between();
            }
            let last = self.only_last.load(std::sync::atomic::Ordering::SeqCst);
            let free = if last {
                g.candidates.last()
            } else {
                g.candidates.first()
            };
            let agent = free.ok_or(Wait("agent"))?.agent.clone();
            let refused = self.refused_as.lock().unwrap().unwrap_or("claim");
            let claim = (g.claim)(g.project, &agent).map_err(|_| Wait(refused))?;
            if let Some(file) = self.store.lock().unwrap().as_ref() {
                self.after_claim
                    .lock()
                    .unwrap()
                    .push(std::fs::read(file).unwrap());
            }
            self.prompts.lock().unwrap().push(claim.prompt);
            Ok(agent)
        }

        fn pausing(&self, _: &str, _: &str) -> bool {
            if let Some(between) = self.between.lock().unwrap().take() {
                between();
            }
            self.pausing.load(std::sync::atomic::Ordering::SeqCst)
        }

        fn pins_state(
            &self,
            _: &str,
            _: &v1::SpecialistFlowEnable,
        ) -> crate::mesh_server::flow_driver::PinState {
            use crate::mesh_server::flow_driver::PinState;
            use std::sync::atomic::Ordering::SeqCst;
            if !self.blind.load(SeqCst) {
                if let Some(hook) = self.pins_hook.lock().unwrap().take() {
                    hook();
                }
            }
            if self.blind.load(SeqCst) || self.pins.load(SeqCst) {
                PinState::Holds
            } else if self.missing.load(SeqCst) {
                PinState::Missing
            } else {
                PinState::Moved
            }
        }

        fn pins_hold(&self, _: &str, _: &v1::SpecialistFlowEnable) -> bool {
            let holds = self.pins.load(std::sync::atomic::Ordering::SeqCst);
            if let Some(hook) = self.pins_hook.lock().unwrap().take() {
                hook();
            }
            holds
        }
    }

    /// `led`, with b (first run 2) a developer of the team (version 2), and the flow `GIVE` enabled with its gives made by `ClaimFirst`.
    fn giving(tag: &str) -> (Node, Arc<ClaimFirst>) {
        let (n, gives, _) = giving_while(tag);
        (n, gives)
    }

    /// [`giving`], with the switch of the machine's `flow` policy ([`guarded`]).
    fn giving_while(tag: &str) -> (Node, Arc<ClaimFirst>, Arc<std::sync::atomic::AtomicBool>) {
        let n = led(tag);
        let on = guarded(&n);
        n.run(set(1, who("b", 2), &[0xb1; 16], v1::TeamRole::Developer))
            .unwrap();
        let enable = signed(
            &n.owner,
            "dev-1",
            GIVE.into(),
            vec![role("developer", v1::TeamRole::Developer)],
            2,
            |s| s.name = "give".into(),
        );
        info(&n, enable).unwrap();
        let gives = Arc::new(ClaimFirst::default());
        *gives.store.lock().unwrap() = Some(n.dir.join("data").join("local-task-boards.json"));
        n.mesh.set_flow_gives(Arc::clone(&gives) as Arc<_>);
        (n, gives, on)
    }

    fn holder(n: &Node, task: &str) -> Option<String> {
        let mesh = n.mesh.mesh();
        let m = mesh.lock().unwrap();
        m.task_holder(P, task).map(|a| a.as_str().to_string())
    }

    /// ADR-0169 decision 3 (t-6003 S3b-3b): the flow gives its task to the agent bound to the slot, its claim and the run that records
    /// it in one commit (the run's claim revision is the commit's). A give that did not reach its agent, the card open again with no
    /// reason, is read as given back: the flow gives it again with the edge's note, the reason it was given back with cleared. Once
    /// it is reported, the run goes on.
    #[test]
    fn a_flow_gives_its_task_with_the_run_in_one_commit_and_goes_on_once_it_is_reported() {
        let (n, gives) = giving("flow-give");
        let task = agent_task(&n, "work");
        let stored = |n: &Node| -> serde_json::Value {
            serde_json::from_slice(&n.store().unwrap()).unwrap()
        };
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        let now = crate::grants::now_ms();
        assert_eq!(
            n.mesh.drive_flows(now, &mut cache),
            3,
            "the take, the give, then the wait"
        );
        assert_eq!(holder(&n, &task).as_deref(), Some("b"));
        // The claim's commit holds the run's give, with that commit's revision.
        let claimed: serde_json::Value =
            serde_json::from_slice(&gives.after_claim.lock().unwrap()[0]).unwrap();
        let flow = &claimed["flows"][0];
        assert_eq!(flow["given_agent"], "b");
        assert_eq!(flow["run"]["phase"]["kind"], "given");
        assert_eq!(flow["run"]["phase"]["claim_revision"], claimed["revision"]);
        let row = claimed["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["id"] == task.as_str())
            .cloned()
            .unwrap();
        assert_eq!(row["owner"], "b", "{row}");
        assert_eq!(row["assignment_revision"], claimed["revision"], "{row}");
        assert_eq!(stored(&n)["flows"][0]["run"]["phase"]["kind"], "waiting");
        let first = gives.prompts.lock().unwrap()[0].clone();
        assert!(
            first.contains("title: work") && !first.contains("flow-note"),
            "{first}"
        );
        assert_eq!(
            n.mesh.drive_flows(now + 1000, &mut cache),
            0,
            "waits for the report"
        );
        // The dispatch could not deliver it and gave it back with no reason.
        n.mesh
            .board_change_for_test(P, |m| Ok(m.task_release(&AgentId::new("b"), &task)))
            .unwrap();
        assert!(n.mesh.drive_flows(now + 3000, &mut cache) >= 1);
        assert_eq!(holder(&n, &task).as_deref(), Some("b"), "given again");
        let again = gives.prompts.lock().unwrap()[1].clone();
        assert!(again.contains("flow-note\nPlease try again.\n"), "{again}");
        assert_eq!(stored(&n)["flows"][0]["run"]["loop_count"], 1);
        // Reported: the leader is told, and with no task left the flow waits for one.
        n.mesh
            .board_change_for_test(P, |m| {
                m.task_complete(&AgentId::new("b"), &task, "done")
                    .map_err(|_| invalid("task"))
            })
            .unwrap();
        assert!(n.mesh.drive_flows(now + 4000, &mut cache) >= 1);
        assert_eq!(
            flow_notices(&n, "a"),
            vec![format!("[flow give] Reported. (task {task})")]
        );
        assert!(stored(&n)["flows"][0].get("task").is_none());
    }

    /// t-6003 S3b-3b: a give the machine answers "not now" (the rates, no bound agent running) changes nothing and is tried again; one
    /// it refuses (its policy, an agent that skips permissions) pauses the run in hand (refused), the card still open.
    #[test]
    fn a_flows_give_waits_or_pauses_as_the_machine_answers() {
        use crate::mesh_server::flow_driver::FlowGiveRefusal::{Refused, Wait};
        let (n, gives) = giving("flow-give-no");
        let task = agent_task(&n, "work");
        *gives.refusal.lock().unwrap() = Some(Wait("rate"));
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        let now = crate::grants::now_ms();
        assert_eq!(n.mesh.drive_flows(now, &mut cache), 1, "the take only");
        let before = n.store().unwrap();
        assert_eq!(n.mesh.drive_flows(now + 1000, &mut cache), 0);
        assert_eq!(n.store().unwrap(), before, "nothing written");
        assert_eq!(holder(&n, &task), None);
        *gives.refusal.lock().unwrap() = Some(Refused("policy"));
        assert_eq!(n.mesh.drive_flows(now + 2000, &mut cache), 1);
        let stored: serde_json::Value = serde_json::from_slice(&n.store().unwrap()).unwrap();
        assert_eq!(stored["flows"][0]["run"]["paused"], "refused");
        assert_eq!(
            n.mesh.card_run_for_test(&task).unwrap().paused_why,
            "not_allowed"
        );
        assert_eq!(holder(&n, &task), None);
        *gives.refusal.lock().unwrap() = None;
        assert_eq!(
            n.mesh.drive_flows(now + 3000, &mut cache),
            0,
            "paused for the owner"
        );
        assert!(gives.prompts.lock().unwrap().is_empty());
    }

    /// ADR-0169 decision 7 (t-6003 S3b-3b): a Stop takes back the flow's gives not yet typed (a held prompt), never a leader's.
    #[test]
    fn a_stop_takes_back_the_flows_gives_not_yet_typed() {
        let (n, _) = giving("flow-give-stop");
        let sha = n.mesh.flow_info(P).unwrap().flow_sha256;
        let dispatches = n.mesh.dispatches();
        let now = std::time::Instant::now();
        let hold = |agent: &str, flow: Option<[u8; 32]>| {
            let t = dispatches.reserve(&AgentId::new(agent), now).unwrap();
            assert!(dispatches.fill(
                t,
                crate::task_dispatch::Held {
                    prompt: "t".into(),
                    given: crate::task_dispatch::Given {
                        agent: AgentId::new(agent),
                        task_id: format!("t-{agent}"),
                        shared: false,
                        anchor: None,
                        leader: Some(crate::task_dispatch::LeaderTag {
                            with_skips: true,
                            flow_ends: 0,
                            project: P.into(),
                            grant_version: 3,
                            expires_at_ms: u64::MAX,
                            flow,
                            run: None,
                        }),
                    },
                }
            ));
        };
        hold("b", Some(sha.as_slice().try_into().unwrap()));
        hold("a", None);
        info(&n, stop(&sha)).unwrap();
        assert!(
            dispatches.reserve(&AgentId::new("b"), now).is_ok(),
            "the flow's give is taken back"
        );
        assert!(
            dispatches.reserve(&AgentId::new("a"), now).is_err(),
            "a leader's stays"
        );
    }

    /// t-15677: while the flow is about to give its card, nobody else claims it, by hand or by a give of their own; the flow does.
    #[test]
    fn a_card_a_flow_is_about_to_give_is_claimed_only_by_that_give() {
        use crate::mesh_server::flow_driver::FlowGiveRefusal::Wait;
        let (n, gives) = giving("flow-gives-next");
        let task = agent_task(&n, "work");
        *gives.refusal.lock().unwrap() = Some(Wait("busy"));
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        let now = crate::grants::now_ms();
        assert_eq!(n.mesh.drive_flows(now, &mut cache), 1, "the take only");
        let claim = |task: &str| {
            n.mesh
                .dispatch_claim_bound(P, &AgentId::new("a"), task, "n")
        };
        assert_eq!(claim(&task).unwrap_err().code, ErrorCode::FlowNotEnabled);
        assert_eq!(holder(&n, &task), None);
        let other = agent_task(&n, "another");
        assert!(claim(&other).is_ok(), "a card no flow has in hand");
        *gives.refusal.lock().unwrap() = None;
        n.mesh.drive_flows(now + 1000, &mut cache);
        assert_eq!(holder(&n, &task).as_deref(), Some("b"));
    }

    /// t-15709 (H2): a hand-over of the board to the hub takes back what the flow gave here and has not typed, before the board freezes:
    /// the card goes to the hub open, never claimed by an agent whose prompt names a card that is no longer here.
    #[test]
    fn a_hand_over_takes_back_a_flows_untyped_give_before_the_board_freezes() {
        let (n, _) = giving("flow-hand-over");
        takes_back(&n);
        let task = agent_task(&n, "work");
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
        assert_eq!(holder(&n, &task).as_deref(), Some("b"));
        assert!(hold_flow_give(&n, &task));
        n.mesh.set_remote_allowed(true);
        n.mesh
            .hub_welcomed(&[agora_protocol::handshake::TEAM_V1.to_string()]);
        let snapshot = n
            .mesh
            .prepare_local_promotion(
                &v1::BoardJoinV2 {
                    project_id: P.into(),
                    transfer_id: vec![1; 16],
                },
                [9; 32],
                |_: &mut String, _: usize| {},
            )
            .unwrap();
        assert!(n.mesh.dispatches().is_empty(), "nothing left to type");
        let card = snapshot.tasks.iter().find(|t| t.task_id == task).unwrap();
        assert!(card.owner_agent_id.is_empty(), "handed over open: {card:?}");
    }

    /// t-15709: a hand-over whose prepare is refused after the take-back (here: the hub does not take teams) leaves the flow this board's:
    /// the mark is gone, the flow gives the card once more, and the card was never set aside as Blocked.
    #[test]
    fn a_refused_hand_over_leaves_the_flow_giving_again_and_never_blocks_the_card() {
        let (n, _) = giving("flow-hand-over-refused");
        takes_back(&n);
        let task = agent_task(&n, "work");
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        let now = crate::grants::now_ms();
        n.mesh.drive_flows(now, &mut cache);
        assert!(hold_flow_give(&n, &task));
        n.mesh.set_remote_allowed(true);
        let refused = n.mesh.prepare_local_promotion(
            &v1::BoardJoinV2 {
                project_id: P.into(),
                transfer_id: vec![1; 16],
            },
            [9; 32],
            |_: &mut String, _: usize| {},
        );
        assert!(refused.is_err(), "a hub without teams takes no team");
        assert!(n.mesh.dispatches().is_empty(), "taken back all the same");
        assert!(
            n.mesh.team_board_writable(P),
            "the mark ended with the prepare"
        );
        assert_eq!(holder(&n, &task), None);
        n.mesh.drive_flows(now + 1_000, &mut cache);
        assert_eq!(holder(&n, &task).as_deref(), Some("b"), "given once more");
        let stored: serde_json::Value = serde_json::from_slice(&n.store().unwrap()).unwrap();
        assert!(
            stored["flows"][0]["run"].get("paused").is_none(),
            "{stored}"
        );
        assert_eq!(reason(&n, &task), "", "never set aside");
    }

    /// t-15709: a person's give that waits for its agent is taken back by a hand-over too: its prompt would name a card that is no
    /// longer here.
    #[test]
    fn a_hand_over_takes_back_a_persons_untyped_give() {
        let (n, _) = giving("flow-hand-over-person");
        takes_back(&n);
        let task = n
            .mesh
            .board_change_for_test(P, |m| {
                m.task_create(&AgentId::new("b"), "by hand", "", &[])
                    .map(|t| t.as_str().to_string())
                    .map_err(|_| invalid("task"))
            })
            .unwrap();
        let b = AgentId::new("b");
        let claim = n.mesh.dispatch_claim_bound(P, &b, &task, "n").unwrap();
        assert_eq!(holder(&n, &task).as_deref(), Some("b"));
        let d = n.mesh.dispatches();
        let token = d.reserve(&b, std::time::Instant::now()).unwrap();
        assert!(d.fill(
            token,
            crate::task_dispatch::Held {
                prompt: claim.prompt.clone(),
                given: crate::task_dispatch::Given {
                    agent: b.clone(),
                    task_id: task.clone(),
                    shared: false,
                    anchor: claim.anchor.clone(),
                    leader: None,
                },
            }
        ));
        n.mesh.set_remote_allowed(true);
        n.mesh
            .hub_welcomed(&[agora_protocol::handshake::TEAM_V1.to_string()]);
        let snapshot = n
            .mesh
            .prepare_local_promotion(
                &v1::BoardJoinV2 {
                    project_id: P.into(),
                    transfer_id: vec![1; 16],
                },
                [9; 32],
                |_: &mut String, _: usize| {},
            )
            .unwrap();
        assert!(n.mesh.dispatches().is_empty(), "nothing left to type");
        let card = snapshot.tasks.iter().find(|t| t.task_id == task).unwrap();
        assert!(card.owner_agent_id.is_empty(), "handed over open: {card:?}");
        // Nobody else gives it again, so the leader hears of it, as at a start (t-15701).
        let mesh = n.mesh.mesh();
        let mesh = mesh.lock().unwrap();
        let inbox = mesh.inbox(&AgentId::new("a"), None, 100).unwrap();
        let words = format!("Task {task} is open again");
        assert_eq!(
            inbox.iter().filter(|m| m.body.starts_with(&words)).count(),
            1
        );
    }

    /// t-15709 with t-15701: a flow's give that waits in a structured agent's queue, with its claim and its row on disk, is put back at that
    /// very give by a hand-over, uncounted: whether the hub takes the board or refuses it, the flow's run stands at the give again, nothing is
    /// left in the queue or on disk, and the card is open, never set aside.
    #[test]
    fn a_hand_over_puts_a_flows_waiting_give_back_at_its_give() {
        for accepted in [true, false] {
            let w = with_agent(&format!("flow-hand-over-at-give-{accepted}"));
            let (n, ctx) = (&w.n, &w.n.ctx);
            takes_back(n);
            // The node's start opens the file the waiting gives are kept in.
            n.mesh
                .give_back_untyped_of_last_run(&n.dir.join("data"), |_| None);
            let (_, sent) = super::super::actions::submit_to_adapter_inner(
                ctx,
                ctx.sup(),
                &w.agent,
                "hold:busy",
                Vec::new(),
                Vec::new(),
                |_| (),
            );
            assert_eq!(sent.map_err(|e| e.code), Ok((false, 0)));
            let task = agent_task(n, "work");
            let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
            n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
            let (_, given) = n.mesh.dispatches().queued_flow_gives().remove(0);
            assert!(n.mesh.dispatches().kept.step_of(&given).is_some());
            assert!(!n.mesh.flow_gives_next_for_test(P, &task), "given");
            n.mesh.set_remote_allowed(true);
            if accepted {
                n.mesh
                    .hub_welcomed(&[agora_protocol::handshake::TEAM_V1.to_string()]);
            }
            let prepared = n.mesh.prepare_local_promotion(
                &v1::BoardJoinV2 {
                    project_id: P.into(),
                    transfer_id: vec![1; 16],
                },
                [9; 32],
                |_: &mut String, _: usize| {},
            );
            assert_eq!(prepared.is_ok(), accepted, "{accepted}");
            assert_eq!(
                ctx.sup().adapter_queue(&w.agent),
                0,
                "{accepted}: out of its queue"
            );
            assert!(n.mesh.dispatches().is_empty(), "{accepted}");
            assert!(
                !n.mesh.dispatches().kept.has(&given),
                "{accepted}: off the disk"
            );
            assert_eq!(holder(n, &task), None, "{accepted}");
            assert!(
                n.mesh.flow_gives_next_for_test(P, &task),
                "{accepted}: at its give again"
            );
            assert_eq!(reason(n, &task), "", "{accepted}: never set aside");
        }
    }

    /// t-15709 (round 35): a hand-over that comes while a give's claim is written but its prompt is neither held nor queued yet waits: it
    /// is refused, the board stays this machine's, and the give goes on to its agent.
    #[test]
    fn a_hand_over_waits_for_a_give_between_its_claim_and_its_prompt() {
        let w = with_agent("hand-over-mid-claim");
        let (n, ctx) = (&w.n, &w.n.ctx);
        takes_back(n);
        n.mesh.set_remote_allowed(true);
        n.mesh
            .hub_welcomed(&[agora_protocol::handshake::TEAM_V1.to_string()]);
        let task = n
            .mesh
            .board_change_for_test(P, |m| {
                m.task_create(&w.agent, "by hand", "", &[])
                    .map(|t| t.as_str().to_string())
                    .map_err(|_| invalid("task"))
            })
            .unwrap();
        let project = ctx.sup().list()[0].project.to_string();
        let mut refused = None;
        let r = {
            let mut claim =
                |_: &str, a: &AgentId| -> Result<crate::mesh_server::DispatchClaim, Error> {
                    let claimed = n.mesh.dispatch_claim_bound(P, a, &task, "n")?;
                    let hand_over = n.mesh.prepare_local_promotion(
                        &v1::BoardJoinV2 {
                            project_id: P.into(),
                            transfer_id: vec![1; 16],
                        },
                        [9; 32],
                        |_: &mut String, _: usize| {},
                    );
                    refused = Some(hand_over.is_err());
                    Ok(claimed)
                };
            super::super::actions::task_dispatch_claiming(
                ctx,
                &v1::TaskDispatch {
                    project_id: project,
                    task_id: task.clone(),
                    agent_id: w.agent.as_str().into(),
                    by_user: "person".into(),
                    ..Default::default()
                },
                None,
                Some(&mut claim),
            )
        };
        assert!(r.is_ok(), "{:?}", r.err());
        assert_eq!(refused, Some(true), "the hand-over waits");
        assert!(n.mesh.team_board_writable(P), "still this machine's");
        assert_eq!(holder(n, &task).as_deref(), Some(w.agent.as_str()));
    }

    /// t-15709: what the node's own leader gives do at a hand-over (`daemon::leader_give::ControlGives`), for a test node.
    struct TakesBack {
        mesh: std::sync::Weak<crate::mesh_server::MeshServer>,
        supervisor: Arc<std::sync::Mutex<crate::supervisor::Supervisor>>,
        chat: Arc<crate::chat::ChatBoard>,
    }

    impl crate::mesh_server::LeaderGives for TakesBack {
        fn give(
            &self,
            _give: &crate::mesh_server::LeaderGive<'_>,
        ) -> Result<serde_json::Value, agora_protocol::Error> {
            Err(Error::new(ErrorCode::Internal))
        }

        fn take_back_project(&self, project: &str) -> usize {
            self.mesh.upgrade().map_or(0, |mesh| {
                super::super::team::take_back_project_gives_with(
                    &mesh,
                    &self.supervisor,
                    &self.chat,
                    project,
                )
            })
        }
    }

    fn takes_back(n: &Node) {
        n.mesh.set_leader_gives(Arc::new(TakesBack {
            mesh: Arc::downgrade(&n.mesh),
            supervisor: Arc::clone(&n.ctx.supervisor),
            chat: Arc::clone(&n.ctx.chat),
        }));
    }

    /// The give of `task` to b as the dispatch holds it while b is in a turn; whether its slot was free.
    fn hold_flow_give(n: &Node, task: &str) -> bool {
        let sha = n.mesh.flow_info(P).unwrap().flow_sha256;
        let (b, d) = (AgentId::new("b"), n.mesh.dispatches());
        let Ok(token) = d.reserve(&b, std::time::Instant::now()) else {
            return false;
        };
        let given = crate::task_dispatch::Given {
            agent: b,
            task_id: task.into(),
            shared: false,
            anchor: None,
            leader: Some(crate::task_dispatch::LeaderTag {
                with_skips: true,
                flow_ends: 0,
                project: P.into(),
                grant_version: 3,
                expires_at_ms: u64::MAX,
                flow: Some(sha.as_slice().try_into().unwrap()),
                run: None,
            }),
        };
        d.fill(
            token,
            crate::task_dispatch::Held {
                prompt: "t".into(),
                given,
            },
        )
    }

    /// t-15678: a held give is asked again before it is typed. The machine's policy off: taken back, the card open, and on again it is
    /// not typed. While the policy, the statement and the run stand it stays.
    #[test]
    fn a_held_flow_give_is_taken_back_once_the_machine_no_longer_lets_flows_in() {
        let (n, _, on) = giving_while("flow-held-policy");
        let task = agent_task(&n, "work");
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
        assert_eq!(holder(&n, &task).as_deref(), Some("b"));
        assert!(hold_flow_give(&n, &task));
        assert_eq!(withdraw_lapsed_flow_gives(&n.ctx, &|| true), 0, "it stands");
        assert_eq!(holder(&n, &task).as_deref(), Some("b"));
        assert_eq!(withdraw_lapsed_flow_gives(&n.ctx, &|| false), 1);
        assert_eq!(holder(&n, &task), None, "the card is open again");
        assert!(n.mesh.dispatches().is_empty(), "nothing left to type");
        // The run pauses with the machine's reason before it reads the card again: never an agent's refusal, never set aside.
        on.store(false, std::sync::atomic::Ordering::SeqCst);
        n.mesh
            .drive_flows(crate::grants::now_ms() + 1_000, &mut cache);
        let stored: serde_json::Value = serde_json::from_slice(&n.store().unwrap()).unwrap();
        assert_eq!(stored["flows"][0]["run"]["paused"], "refused", "{stored}");
        assert_eq!(
            reason(&n, &task),
            "",
            "no refusal of an agent's on the card"
        );
        assert_eq!(withdraw_lapsed_flow_gives(&n.ctx, &|| true), 0);
        assert!(n.mesh.dispatches().is_empty());
    }

    /// t-15678: the same once the owner's device is no longer trusted here.
    #[test]
    fn a_held_flow_give_is_taken_back_once_its_signer_is_no_longer_trusted() {
        let (n, _) = giving("flow-held-trust");
        let task = agent_task(&n, "work");
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
        assert!(hold_flow_give(&n, &task));
        std::fs::remove_file(
            n.dir
                .join("data")
                .join(crate::approvals::TRUSTED_DEVICES_FILE),
        )
        .unwrap();
        assert_eq!(withdraw_lapsed_flow_gives(&n.ctx, &|| true), 1);
        assert_eq!(holder(&n, &task), None);
        assert!(n.mesh.dispatches().is_empty());
    }

    /// t-15678: the owner stops the card's run between the give's claim and its prompt being held: the Stop finds nothing to take back
    /// yet, and the look after the claim does. The flow itself goes on.
    #[test]
    fn a_give_whose_run_is_stopped_while_it_is_made_is_never_typed() {
        let (n, _) = giving("flow-held-stop");
        let task = agent_task(&n, "work");
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
        let sha = n.mesh.flow_info(P).unwrap().flow_sha256;
        let one = Cmd::FlowStop(v1::FlowStop {
            project_id: P.into(),
            flow_sha256: sha,
            task_id: task.clone(),
        });
        assert_eq!(info(&n, one).unwrap().state, FlowState::Enabled as i32);
        assert!(hold_flow_give(&n, &task));
        assert_eq!(withdraw_lapsed_flow_gives(&n.ctx, &|| true), 1);
        assert!(n.mesh.dispatches().is_empty());
        assert_eq!(holder(&n, &task), None);
    }

    /// t-15678: a node with a structured agent (`agora-fake-agent`) as the flow's one developer. This harness names its project `p`, which
    /// a real agent's project cannot be called, so the give takes the daemon's way from the claim on, past the choice of the agent.
    struct WithAgent {
        n: Arc<Node>,
        agent: AgentId,
        gives: Arc<RealGive>,
    }

    /// What a test does between a give's claim and what follows it.
    type Between = Box<dyn FnOnce(&Node) + Send>;

    struct RealGive {
        node: std::sync::Weak<Node>,
        project: String,
        between: std::sync::Mutex<Option<Between>>,
        /// The same, after the round read the flow and before the claim.
        before: std::sync::Mutex<Option<Between>>,
        /// The team version of the statement each give that was made stood under.
        made: std::sync::Mutex<Vec<u64>>,
        /// The agent is chosen as the daemon does ([`to_ask`]), not the first one bound.
        chooses: std::sync::atomic::AtomicBool,
    }

    impl crate::mesh_server::flow_driver::FlowGives for RealGive {
        fn flow_give(
            &self,
            g: &mut crate::mesh_server::flow_driver::FlowGive<'_>,
        ) -> Result<AgentId, crate::mesh_server::flow_driver::FlowGiveRefusal> {
            use crate::mesh_server::flow_driver::FlowGiveRefusal::{self, Wait};
            let n = self.node.upgrade().ok_or(Wait("starting"))?;
            if let Some(before) = self.before.lock().unwrap().take() {
                before(&n);
            }
            // As the daemon's give does for agents that act without asking.
            let unasking = g.statement.include_skip_permissions;
            let mut allowed = g.candidates.to_vec();
            allowed.retain(|c| unasking || !n.ctx.sup().skips_permissions_now(&c.agent));
            if allowed.is_empty() && !g.candidates.is_empty() {
                return Err(FlowGiveRefusal::Refused("skip_permissions"));
            }
            let agent = if self.chooses.load(std::sync::atomic::Ordering::SeqCst) {
                let bound = allowed.iter().map(|c| &c.agent);
                let (free, still) = to_ask(&n.ctx, &n.mesh, plans_of(&n, bound), g.now_ms);
                free.into_iter().next().ok_or(Wait(still))?
            } else {
                allowed.first().ok_or(Wait("agent"))?.agent.clone()
            };
            let tag = flow_tag(&n.mesh, g, "n", &agent);
            let (made, task, claim) = (tag.clone(), g.task, &mut *g.claim);
            let mut claim = |_: &str, a: &AgentId| {
                let claimed = claim(P, a);
                if let Some(between) = self.between.lock().unwrap().take() {
                    between(&n);
                }
                claimed
            };
            let mut standing = |project: &str, a: &AgentId| {
                claim_standing(&n.ctx, &n.mesh, &made, task, &mut claim, project, a)
            };
            super::super::actions::task_dispatch_claiming(
                &n.ctx,
                &v1::TaskDispatch {
                    project_id: self.project.clone(),
                    task_id: task.into(),
                    agent_id: agent.as_str().into(),
                    by_user: "flow:give".into(),
                    ..Default::default()
                },
                Some(tag),
                Some(&mut standing),
            )
            .map(|_| {
                self.made.lock().unwrap().push(g.team_version);
                agent
            })
            .map_err(|_| Wait("delivery"))
        }

        fn pins_hold(&self, _: &str, _: &v1::SpecialistFlowEnable) -> bool {
            true
        }

        fn free_agents(&self, _: &str) -> BTreeSet<String> {
            let n = self.node.upgrade();
            n.map_or_else(BTreeSet::new, |n| free_agents(&n.ctx, &self.project))
        }
    }

    /// ADR-0169 Amendment G on a machine's own board: a flow for three cards at once with two developers has two in hand, one with each. The
    /// third stays in To do, taken by nobody, until one of them is free again.
    #[test]
    fn a_flow_for_several_cards_takes_one_for_each_free_agent() {
        let text = GIVE.replace("format = 1", "format = 1\nat_once = 3");
        let (w, agents) = with_agents_on("flow-one-each", &["one", "two"], text.into());
        let n = &w.n;
        w.gives
            .chooses
            .store(true, std::sync::atomic::Ordering::SeqCst);
        let cards: Vec<String> = ["1", "2", "3"].iter().map(|t| agent_task(n, t)).collect();
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        let held = || -> Vec<Option<String>> { cards.iter().map(|c| holder(n, c)).collect() };
        // The agents are real programs: a prompt's turn takes as long as it takes.
        let mut until = |what: &str, there: &dyn Fn(&[Option<String>]) -> bool| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(30);
            loop {
                n.ctx.sup().tick(std::time::Instant::now());
                n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
                let held = held();
                let mut by: Vec<&String> = held.iter().flatten().collect();
                by.sort();
                by.dedup();
                assert_eq!(
                    by.len(),
                    held.iter().flatten().count(),
                    "one each: {held:?}"
                );
                if there(&held) {
                    return held;
                }
                assert!(std::time::Instant::now() < end, "{what}: {held:?}");
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        };
        let first = until("both have one", &|h| h[0].is_some() && h[1].is_some());
        assert_eq!(first[2], None);
        let runs = || -> Vec<String> {
            let stored: serde_json::Value = serde_json::from_slice(&n.store().unwrap()).unwrap();
            let flow = &stored["flows"][0];
            let others = flow["others"].as_array().into_iter().flatten();
            let rows = std::iter::once(flow).chain(others);
            rows.filter_map(|f| Some(f["task"].as_str()?.to_string()))
                .collect()
        };
        assert_eq!(runs(), cards[..2], "the third is nobody's");

        let one = AgentId::new(first[0].as_deref().unwrap());
        assert!(agents.contains(&one));
        n.mesh
            .board_change_for_test(P, |m| {
                m.task_complete(&one, &cards[0], "done")
                    .map_err(|_| invalid("task"))
            })
            .unwrap();
        let then = until("the free one has the third", &|h| h[2].is_some());
        assert_eq!(then[2].as_deref(), Some(one.as_str()));
        assert_eq!(runs(), cards[1..]);
    }

    /// The same with two agents who review for each other: the review of the first one's work waits for the other, which has a card yet, and
    /// is not refused because only its author is left.
    #[test]
    fn a_review_waits_for_the_other_agent_and_not_for_its_author() {
        let steps = "at_once = 2\nname = \"give\"\nslots = [\"developer\"]\n\n\
            [[steps]]\nid = \"take\"\nkind = \"take\"\nnext = \"work\"\n\n\
            [[steps]]\nid = \"work\"\nkind = \"give\"\nslot = \"developer\"\nnext = \"worked\"\n\n\
            [[steps]]\nid = \"worked\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"look\"\n\n\
            [[steps]]\nid = \"look\"\nkind = \"give\"\nslot = \"developer\"\nnext = \"looked\"\n\n\
            [[steps]]\nid = \"looked\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"take\"\n";
        let text = format!("format = 1\n{steps}");
        let (w, agents) = with_agents_on("flow-each-other", &["one", "two"], text.into());
        let n = &w.n;
        w.gives
            .chooses
            .store(true, std::sync::atomic::Ordering::SeqCst);
        let cards: Vec<String> = ["1", "2"].iter().map(|t| agent_task(n, t)).collect();
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        let mut pass = || {
            n.ctx.sup().tick(std::time::Instant::now());
            n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
            let stored = String::from_utf8(n.store().unwrap()).unwrap();
            assert!(!stored.contains("\"paused\":\""), "{stored}");
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        let end = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while !cards.iter().all(|c| holder(n, c).is_some()) {
            assert!(std::time::Instant::now() < end, "both have one");
            pass();
        }
        let report = |card: &String| {
            let by = AgentId::new(holder(n, card).unwrap());
            let made = n.mesh.board_change_for_test(P, |m| {
                m.task_complete(&by, card, "done")
                    .map_err(|_| invalid("task"))
            });
            made.unwrap();
            by
        };
        let author = report(&cards[0]);
        let free = || free_agents(&n.ctx, &w.gives.project).contains(author.as_str());
        while !free() {
            assert!(std::time::Instant::now() < end, "its turn ends");
            pass();
        }
        // The author alone is free: many looks, and the review is still nobody's.
        (0..20).for_each(|_| pass());
        let has = |who: &AgentId| n.mesh.mesh().lock().unwrap().claimed_task(who).is_some();
        assert!(!has(&author));
        report(&cards[1]);
        while !agents.iter().all(has) {
            assert!(std::time::Instant::now() < end, "each reviews the other's");
            pass();
        }
    }

    /// What the give reads of the running agents `ids`, in that order.
    fn plans_of<'a>(n: &Node, ids: impl Iterator<Item = &'a AgentId>) -> Vec<PlanOf> {
        let list = n.ctx.sup().list();
        ids.filter_map(|id| list.iter().find(|v| v.id == *id))
            .map(PlanOf::of)
            .collect()
    }

    fn with_agent(tag: &str) -> WithAgent {
        with_agents(tag, &["chat"]).0
    }

    /// [`with_agent`] with one structured agent of each of `kinds`, every one a developer, in that order.
    fn with_agents(tag: &str, kinds: &[&str]) -> (WithAgent, Vec<AgentId>) {
        with_agents_on(tag, kinds, GIVE.into())
    }

    /// [`with_agents`], on the flow `text`, which is named `give`.
    fn with_agents_on(tag: &str, kinds: &[&str], text: Vec<u8>) -> (WithAgent, Vec<AgentId>) {
        let n = led(tag);
        guarded(&n);
        let project = agora_core::ProjectId::new(None, &"a".repeat(40)).unwrap();
        let agents: Vec<AgentId> = (1..)
            .zip(kinds)
            .map(|(version, kind)| develops(&n, &project, kind, version))
            .collect();
        let enable = signed(
            &n.owner,
            "dev-1",
            text,
            vec![role("developer", v1::TeamRole::Developer)],
            1 + kinds.len() as u64,
            |s| s.name = "give".into(),
        );
        info(&n, enable).unwrap();
        let n = Arc::new(n);
        let gives = Arc::new(RealGive {
            node: Arc::downgrade(&n),
            project: project.to_string(),
            between: std::sync::Mutex::new(None),
            before: std::sync::Mutex::new(None),
            made: std::sync::Mutex::default(),
            chooses: std::sync::atomic::AtomicBool::new(false),
        });
        n.mesh.set_flow_gives(Arc::clone(&gives) as Arc<_>);
        let agent = agents[0].clone();
        (WithAgent { n, agent, gives }, agents)
    }

    /// Starts a structured agent of `kind` and makes it a developer of the team, which stands at `version`.
    fn develops(n: &Node, project: &agora_core::ProjectId, kind: &str, version: u64) -> AgentId {
        let folder = n.dir.join(format!("agent-{kind}"));
        std::fs::create_dir_all(&folder).unwrap();
        let fake = serde_json::to_string(&crate::supervisor::fake_agent_bin::path()).unwrap();
        let agent = {
            let mut sup = n.ctx.sup();
            sup.register(
                agora_adapters::Manifest::parse(&format!(
                    "kind = \"{kind}\"\ndisplay_name = \"S\"\nversion = \"1\"\nmin_engine = 1\n\
                     [adapter]\ncommand = [{fake}, \"--adapter\", \"--turns\"]\n"
                ))
                .unwrap(),
            );
            sup.start_in_directory(
                &crate::supervisor::StartRequest {
                    kind: kind.into(),
                    checkout: folder.clone(),
                    worktree_root: folder,
                    name: kind.into(),
                    base: None,
                },
                project.clone(),
                std::time::Instant::now(),
            )
            .unwrap()
        };
        let run = supervisor_run(&n.ctx, &agent).unwrap();
        n.ctx.ledger.as_ref().unwrap().observe(
            &v1::event::Body::AgentStarted(v1::AgentStarted {
                agent_id: agent.as_str().into(),
                run_id: run.to_vec(),
                project_id: P.into(),
                kind: kind.into(),
                ..Default::default()
            }),
            crate::grants::now_ms(),
        );
        n.mesh
            .mesh()
            .lock()
            .unwrap()
            .register(agora_mesh::broker::AgentInfo {
                id: agent.clone(),
                kind: kind.into(),
                node: "n".into(),
                project: P.into(),
                label: kind.into(),
                worktree: String::new(),
                state: "idle".into(),
            });
        let me = v1::TeamAgentIdentity {
            node_id: "n".into(),
            agent_id: agent.as_str().into(),
            first_run_id: run.to_vec(),
        };
        let develops = set(version, me, &run, v1::TeamRole::Developer);
        super::super::execute::execute(&n.ctx, &develops).unwrap();
        agent
    }

    fn stop_card(n: &Node, task: &str) {
        let one = Cmd::FlowStop(v1::FlowStop {
            project_id: P.into(),
            flow_sha256: n.mesh.flow_info(P).unwrap().flow_sha256,
            task_id: task.into(),
        });
        assert_eq!(info(n, one).unwrap().state, FlowState::Enabled as i32);
    }

    /// t-15678: the order that really happens with a free agent: the owner stops the card between its claim and the prompt going out.
    /// Nothing reaches the agent, the card is open again and the flow stays.
    #[test]
    fn a_card_stopped_right_after_its_claim_never_reaches_a_free_agent() {
        let w = with_agent("flow-stop-after-claim");
        let task = agent_task(&w.n, "work");
        assert!(free_for_a_give(&w.n.ctx, &w.n.mesh, &w.agent));
        let stopped = task.clone();
        *w.gives.between.lock().unwrap() = Some(Box::new(move |n| stop_card(n, &stopped)));
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        w.n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
        assert!(w.gives.between.lock().unwrap().is_none(), "it was claimed");
        assert_eq!(holder(&w.n, &task), None, "the card is open again");
        assert!(w.n.mesh.dispatches().is_empty());
        assert!(
            free_for_a_give(&w.n.ctx, &w.n.mesh, &w.agent),
            "no turn began: nothing was sent"
        );
        // The next card goes out as ever.
        let next = agent_task(&w.n, "next");
        w.n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
        assert_eq!(holder(&w.n, &next).as_deref(), Some(w.agent.as_str()));
        assert!(!free_for_a_give(&w.n.ctx, &w.n.mesh, &w.agent));
    }

    /// The owner starts the flow `give` again, the same version of it: it ends `ends_in` ms from now and says `skips` of agents that act
    /// without asking. Its end.
    fn started_again(n: &Node, ends_in: u64, skips: bool) -> u64 {
        started_with(n, GIVE, ends_in, skips)
    }

    /// [`started_again`] with the flow `text`.
    fn started_with(n: &Node, text: &str, ends_in: u64, skips: bool) -> u64 {
        let ends = crate::grants::now_ms() + ends_in;
        let again = signed(
            &n.owner,
            "dev-1",
            text.into(),
            vec![role("developer", v1::TeamRole::Developer)],
            n.mesh.flow_team(P).version(),
            |s| {
                s.name = "give".into();
                s.expires_at_ms = ends;
                s.include_skip_permissions = skips;
            },
        );
        info(n, again).unwrap();
        ends
    }

    /// t-15866: the owner starts the same flow again with a nearer end, or a later one, while its give waits behind a turn: the give waits
    /// until the end signed last, never past it.
    #[test]
    fn a_waiting_give_ends_with_the_statement_in_force() {
        const MIN: u64 = 60 * 1_000;
        for (name, ends_in) in [("nearer", 30 * MIN), ("later", 120 * MIN)] {
            let w = with_agent(&format!("flow-again-{name}"));
            let (n, ctx) = (&w.n, &w.n.ctx);
            let (_, sent) = super::super::actions::submit_to_adapter_inner(
                ctx,
                ctx.sup(),
                &w.agent,
                "hold:busy",
                Vec::new(),
                Vec::new(),
                |_| (),
            );
            assert_eq!(sent.map_err(|e| e.code), Ok((false, 0)));
            let task = agent_task(n, "work");
            let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
            n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
            assert_eq!(ctx.sup().adapter_queue(&w.agent), 1, "{name}: it waits");
            let ends = started_again(n, ends_in, false);
            // What a supervision round asks, at `now`.
            let look = |now: u64| {
                super::super::team::withdraw_ended_gives(ctx, now);
                withdraw_lapsed_flow_gives_at(ctx, &|| true, now);
                ctx.sup().adapter_queue(&w.agent)
            };
            assert_eq!(look(ends - 1), 1, "{name}: within its time");
            assert_eq!(holder(n, &task).as_deref(), Some(w.agent.as_str()));
            assert_eq!(look(ends), 0, "{name}: its time is over");
            assert_eq!(holder(n, &task), None, "{name}: the card is open again");
        }
    }

    /// t-15866: the owner stops the flow and starts it again while its card is being claimed. What the Stop ended does not come back with
    /// the new start: that claim is given back, and the flow that runs now makes a give of its own.
    #[test]
    fn a_give_stopped_while_it_is_made_does_not_outlive_the_stop_by_a_new_start() {
        let w = with_agent("flow-again-in-claim");
        let task = agent_task(&w.n, "work");
        // The claim the flow's run stands on.
        let claimed = |n: &Node| {
            let stored: serde_json::Value = serde_json::from_slice(&n.store().unwrap()).unwrap();
            stored["flows"][0]["run"]["task_claim_revision"].as_u64()
        };
        let (tell, told) = std::sync::mpsc::channel();
        *w.gives.between.lock().unwrap() = Some(Box::new(move |n| {
            tell.send(claimed(n)).unwrap();
            info(n, stop(&n.mesh.flow_info(P).unwrap().flow_sha256)).unwrap();
            started_again(n, 60 * 60 * 1_000, false);
        }));
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        for later in [0, 60_000] {
            w.n.mesh
                .drive_flows(crate::grants::now_ms() + later, &mut cache);
        }
        let first = told.try_recv().unwrap();
        assert!(first.is_some(), "it was claimed");
        assert_eq!(holder(&w.n, &task).as_deref(), Some(w.agent.as_str()));
        assert!(claimed(&w.n) > first, "a claim of its own: {first:?}");
        assert!(w.n.mesh.dispatches().is_empty(), "nothing else waits");
        assert_eq!(
            w.n.ctx.sup().adapter_queue(&w.agent),
            0,
            "one prompt went out"
        );
    }

    /// t-15866: the same between the round's read of the flow and the claim: a claim never goes through under a statement that is no
    /// longer the one in force, also when the run stands exactly as it did (its use was at nothing: the flow was started a moment before).
    #[test]
    fn a_claim_is_made_only_under_the_statement_in_force() {
        const HOUR: u64 = 60 * 60 * 1_000;
        for name in ["stopped", "started", "started-twice"] {
            let w = with_agent(&format!("flow-again-before-claim-{name}"));
            let task = agent_task(&w.n, "work");
            let again: Between = Box::new(move |n| {
                if name == "stopped" {
                    info(n, stop(&n.mesh.flow_info(P).unwrap().flow_sha256)).unwrap();
                }
                started_again(n, HOUR, false);
            });
            if name == "started-twice" {
                // The first give is stopped in its claim; the flow, started again, gives once more, and is started again before that claim.
                let gives = Arc::clone(&w.gives);
                *w.gives.between.lock().unwrap() = Some(Box::new(move |n| {
                    info(n, stop(&n.mesh.flow_info(P).unwrap().flow_sha256)).unwrap();
                    started_again(n, HOUR, false);
                    *gives.before.lock().unwrap() = Some(again);
                }));
            } else {
                *w.gives.before.lock().unwrap() = Some(again);
            }
            let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
            for later in [0, 60_000, 120_000] {
                w.n.mesh
                    .drive_flows(crate::grants::now_ms() + later, &mut cache);
            }
            assert!(w.gives.before.lock().unwrap().is_none(), "{name}");
            assert_eq!(holder(&w.n, &task).as_deref(), Some(w.agent.as_str()));
            let in_force = w.n.mesh.flow_info(P).unwrap().team_version;
            assert_eq!(*w.gives.made.lock().unwrap(), [in_force], "{name}");
        }
    }

    /// t-15678: a give in a structured agent's own queue, behind a turn that runs, is taken out of it and its card given back by the
    /// card's Stop, by the machine's policy and by the end of the flow's time.
    #[test]
    fn a_give_in_a_structured_agents_queue_is_taken_out_by_a_stop_the_policy_and_the_end() {
        for by in ["stop", "policy", "end"] {
            let w = with_agent(&format!("flow-queued-{by}"));
            let (n, ctx) = (&w.n, &w.n.ctx);
            let (_, sent) = super::super::actions::submit_to_adapter_inner(
                ctx,
                ctx.sup(),
                &w.agent,
                "hold:busy",
                Vec::new(),
                Vec::new(),
                |_| (),
            );
            assert_eq!(sent.map_err(|e| e.code), Ok((false, 0)));
            assert!(!ctx.sup().adapter_free(&w.agent), "in a turn");
            let task = agent_task(n, "work");
            let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
            n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
            assert_eq!(ctx.sup().adapter_queue(&w.agent), 1, "{by}: it waits");
            assert_eq!(holder(n, &task).as_deref(), Some(w.agent.as_str()));
            assert_eq!(withdraw_lapsed_flow_gives(ctx, &|| true), 0, "it stands");
            match by {
                "stop" => stop_card(n, &task),
                "policy" => {
                    assert_eq!(withdraw_lapsed_flow_gives(ctx, &|| false), 1);
                }
                _ => {
                    let ends = n.mesh.dispatches().queued_flow_gives()[0]
                        .1
                        .leader
                        .as_ref()
                        .unwrap()
                        .expires_at_ms;
                    let at = |now: u64| {
                        super::super::team::withdraw_leader_gives(ctx, |t| t.expires_at_ms <= now)
                    };
                    at(ends - 1);
                    assert_eq!(ctx.sup().adapter_queue(&w.agent), 1, "not yet");
                    at(ends);
                }
            }
            assert_eq!(ctx.sup().adapter_queue(&w.agent), 0, "{by}: taken out");
            assert!(n.mesh.dispatches().is_empty(), "{by}");
            assert_eq!(holder(n, &task), None, "{by}: the card is open again");
            // The turn ends and nothing follows it.
            std::fs::write(n.dir.join("agent-chat").join("go.txt"), "").unwrap();
            let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
            while !ctx.sup().adapter_free(&w.agent) {
                assert!(
                    std::time::Instant::now() < end,
                    "{by}: the turn never ended"
                );
                ctx.sup().tick(std::time::Instant::now());
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        }
    }

    /// t-15678: the machine's policy cannot be read for a moment while a flow's give waits in a structured agent's queue and the turn before
    /// it ends: the prompt is kept back there, the card stays the agent's and the run goes on, and it is sent once the policy reads
    /// again. Turned off for good meanwhile, the prompt whose turn had come is taken out and never sent.
    #[test]
    fn a_queued_give_outlasts_a_moment_in_which_the_policy_cannot_be_read() {
        use crate::supervisor::SupervisorEvent as E;
        for off in [false, true] {
            let w = with_agent(&format!("flow-queued-moment-{off}"));
            let (n, ctx) = (&w.n, &w.n.ctx);
            let (_, sent) = super::super::actions::submit_to_adapter_inner(
                ctx,
                ctx.sup(),
                &w.agent,
                "hold:busy",
                Vec::new(),
                Vec::new(),
                |_| (),
            );
            assert_eq!(sent.map_err(|e| e.code), Ok((false, 0)));
            let task = agent_task(n, "work");
            let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
            let mut now = crate::grants::now_ms();
            n.mesh.drive_flows(now, &mut cache);
            assert_eq!(ctx.sup().adapter_queue(&w.agent), 1, "it waits");
            let rounds = std::cell::RefCell::new(FlowRounds::default());
            // As the node's loop: the look at the gives, then the tick.
            let tick = |on: Option<bool>| -> Vec<bool> {
                std::thread::sleep(std::time::Duration::from_millis(20));
                rounds
                    .borrow_mut()
                    .round(ctx, on, std::time::Instant::now());
                let events = ctx.sup().tick(std::time::Instant::now());
                let sent = events.iter().filter_map(|e| match e {
                    E::PromptDequeued { sent, .. } => Some(*sent),
                    _ => None,
                });
                sent.collect()
            };
            std::fs::write(n.dir.join("agent-chat").join("go.txt"), "").unwrap();
            let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
            while ctx.sup().adapter_queue(&w.agent) == 1 {
                assert!(std::time::Instant::now() < end, "the turn never ended");
                assert!(tick(None).is_empty(), "kept back");
            }
            for _ in 0..50 {
                assert!(tick(None).is_empty(), "kept back once its turn has come");
            }
            assert!(!ctx.sup().adapter_free(&w.agent), "nothing goes before it");
            now += 3_000;
            n.mesh.drive_flows(now, &mut cache);
            assert_eq!(holder(n, &task).as_deref(), Some(w.agent.as_str()));
            assert!(stored_flow(n)["run"].get("paused").is_none());
            let mut went = tick(Some(!off));
            if off {
                assert!(ctx.sup().adapter_free(&w.agent), "taken out");
                assert_eq!(holder(n, &task), None);
            }
            let end = std::time::Instant::now()
                + std::time::Duration::from_secs(if off { 1 } else { 20 });
            while went.is_empty() && std::time::Instant::now() < end {
                went = tick(Some(!off));
            }
            assert_eq!(went, if off { vec![] } else { vec![true] });
        }
    }

    /// t-15678: a give kept back in a structured agent's queue, its turn already come, when that turn is cancelled, the agent is stopped, restarted or
    /// its program ends by itself: its card is given back, never claimed with nothing sent.
    #[test]
    fn a_kept_back_give_is_given_back_when_its_agent_is_cancelled_stopped_restarted_or_ends() {
        use crate::supervisor::SupervisorEvent as E;
        for by in [
            "cancel",
            "stop",
            "end",
            "restart",
            "retry",
            "stop-retry",
            "end-retry",
        ] {
            let w = with_agent(&format!("flow-kept-back-{by}"));
            let (n, ctx) = (&w.n, &w.n.ctx);
            let (_, sent) = super::super::actions::submit_to_adapter_inner(
                ctx,
                ctx.sup(),
                &w.agent,
                "hold:busy",
                Vec::new(),
                Vec::new(),
                |_| (),
            );
            assert_eq!(sent.map_err(|e| e.code), Ok((false, 0)));
            let task = agent_task(n, "work");
            let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
            n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
            let tag = n.mesh.dispatches().queued_flow_gives()[0].0;
            if matches!(by, "restart" | "retry") {
                let (_, typed) = super::super::actions::submit_to_adapter_inner(
                    ctx,
                    ctx.sup(),
                    &w.agent,
                    "my next message",
                    Vec::new(),
                    Vec::new(),
                    |_| (),
                );
                assert_eq!(typed.map_err(|e| e.code), Ok((true, 2)));
            }
            std::fs::write(n.dir.join("agent-chat").join("go.txt"), "").unwrap();
            let mut rounds = FlowRounds::default();
            let mut tick = || {
                std::thread::sleep(std::time::Duration::from_millis(20));
                rounds.round(ctx, None, std::time::Instant::now());
                ctx.sup().tick(std::time::Instant::now())
            };
            let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
            while !ctx.sup().adapter_sends_next(&w.agent, tag) {
                assert!(std::time::Instant::now() < end, "{by}: its turn never came");
                tick();
            }
            let run = n.mesh.card_run_for_test(&task).unwrap();
            let flows = n.mesh.board_flow_events_for_test(true);
            assert!(!flows.is_empty());
            let agent_id: String = w.agent.as_str().into();
            if by.ends_with("-retry") {
                n.mesh.fail_next_board_write();
            }
            match by {
                "cancel" => {
                    let c = Cmd::AgentCancelTurn(v1::AgentCancelTurn {
                        agent_id,
                        ..Default::default()
                    });
                    super::super::execute::execute(ctx, &c).unwrap();
                }
                "stop" | "stop-retry" => {
                    let c = Cmd::AgentStop(v1::AgentStop {
                        agent_id,
                        ..Default::default()
                    });
                    super::super::execute::execute(ctx, &c).unwrap();
                }
                // t-17689: the give is held for its turn, the person's message waits behind it.
                "restart" | "retry" => {
                    let store = n.dir.join("data/local-task-boards.json");
                    let aside = store.with_extension("aside");
                    if by == "retry" {
                        std::fs::rename(&store, &aside).unwrap();
                        std::fs::create_dir(&store).unwrap();
                    }
                    for first in [true, false] {
                        let events = ctx.sup().restart_without_exit(&w.agent);
                        let mut dropped = false;
                        let mut started = false;
                        for e in &events {
                            match e {
                                E::PromptsDropped { agent, tags } => {
                                    assert_eq!(agent, &w.agent);
                                    assert!(!started && !dropped);
                                    assert!(tags.len() == 2 && tags.contains(&tag));
                                    dropped = true;
                                }
                                E::Started { agent } if agent == &w.agent => started = true,
                                _ => {}
                            }
                            crate::daemon::chat_event(
                                &ctx.chat,
                                &n.mesh,
                                e,
                                crate::grants::now_ms(),
                            );
                        }
                        assert!(started, "{events:?}");
                        assert_eq!(dropped, first, "{events:?}");
                    }
                    if by == "retry" {
                        std::fs::remove_dir(&store).unwrap();
                        std::fs::rename(&aside, &store).unwrap();
                        assert!(holder(n, &task).is_some());
                        let card = n.mesh.read_own_board(P, &task).unwrap();
                        assert!(!card
                            .history
                            .iter()
                            .any(|e| e.text.contains("· not_delivered ·")));
                        n.mesh.retry_releases();
                        n.mesh.retry_releases();
                    }
                    let entries = ctx.chat.snapshot(&w.agent);
                    assert!(entries.iter().all(|e| !e.queued));
                    let kept: Vec<_> = entries
                        .iter()
                        .filter(|e| e.code == crate::chat::QUEUE_DROPPED && !e.text.is_empty())
                        .map(|e| e.text.as_str())
                        .collect();
                    assert_eq!(kept, ["my next message"]);
                }
                _ => {
                    let pids = ctx.sup().running_pids();
                    assert_eq!(pids.len(), 1);
                    agora_platform::terminate_process(pids[0]).unwrap();
                    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
                    let mut dropped = Vec::new();
                    while dropped.is_empty() {
                        assert!(std::time::Instant::now() < end, "its end was never seen");
                        dropped = tick()
                            .into_iter()
                            .filter_map(|e| match e {
                                E::PromptsDropped { tags, .. } => Some(tags),
                                _ => None,
                            })
                            .flatten()
                            .collect();
                    }
                    assert_eq!(dropped, [tag]);
                    // The departure pass comes before the transcript pass. The last reply
                    // must still precede both notices, including the person's retained text.
                    let now = crate::grants::now_ms();
                    dropped.push(
                        ctx.chat
                            .push_queued(&w.agent, "my next message".into(), now),
                    );
                    let events = [
                        E::Adapter {
                            agent: w.agent.clone(),
                            event: agora_adapters::host::AdapterEvent::Chat {
                                session_id: String::new(),
                                item: agora_adapters::host::ChatItem::Text("last reply".into()),
                                cuts: vec![],
                                cuts_ignored: 0,
                            },
                        },
                        E::Exited {
                            agent: w.agent.clone(),
                            status: agora_platform::ExitStatus {
                                code: Some(0),
                                signal: None,
                            },
                        },
                        E::PromptsDropped {
                            agent: w.agent.clone(),
                            tags: dropped,
                        },
                    ];
                    n.mesh.leave_ended_with_events(
                        &w.agent,
                        "finished",
                        ctx.ledger.as_ref().unwrap(),
                        &events,
                    );
                    assert!(n.mesh.dispatches().is_queued(&w.agent, tag));
                    for e in &events {
                        crate::daemon::chat_event(&ctx.chat, &n.mesh, e, now);
                    }
                    let entries = ctx.chat.snapshot(&w.agent);
                    let last = entries.iter().position(|e| e.text == "last reply").unwrap();
                    let notices: Vec<_> = entries
                        .iter()
                        .enumerate()
                        .filter(|(_, e)| e.code == crate::chat::QUEUE_DROPPED)
                        .map(|(i, e)| {
                            assert!(i > last);
                            e.text.as_str()
                        })
                        .collect();
                    assert_eq!(notices, ["", "my next message"]);
                }
            }
            n.mesh.retry_releases();
            n.mesh.retry_releases();
            assert!(n.mesh.dispatches().is_empty(), "{by}");
            assert_eq!(holder(n, &task), None, "{by}: the card is open again");
            // t-18156: a dropped give is neither a deliberate cancellation nor a node restart.
            assert_eq!(n.mesh.card_run_for_test(&task).unwrap(), run, "{by}");
            assert_eq!(n.mesh.board_flow_events_for_test(true), flows, "{by}");
            let card = n.mesh.read_own_board(P, &task).unwrap();
            let missed = card.history.iter().filter(|e| {
                e.kind() == v1::TaskHistoryKind::FlowStep
                    && e.actor_agent_id == "flow:give"
                    && e.text == "give · not_delivered · went back 0"
            });
            assert_eq!(
                missed.count(),
                usize::from(by != "cancel"),
                "{by}: {:?}",
                card.history
            );
            assert!(not_delivered(n, &task).is_empty(), "{by}");
        }
    }

    #[test]
    fn t19065_a_dropped_give_keeps_its_history_after_a_failed_write_and_restart() {
        dropped_give_history(false);
    }

    #[test]
    fn t19065_a_stop_before_queue_withdrawal_does_not_also_report_a_missed_give() {
        dropped_give_history(true);
    }

    fn dropped_give_history(stopped: bool) {
        let w = with_agent(&format!("dropped-history-{stopped}"));
        let (n, ctx) = (&w.n, &w.n.ctx);
        let data = n.dir.join("data");
        n.mesh.give_back_untyped_of_last_run(&data, |_| None);
        let (_, sent) = super::super::actions::submit_to_adapter_inner(
            ctx,
            ctx.sup(),
            &w.agent,
            "hold:busy",
            Vec::new(),
            Vec::new(),
            |_| (),
        );
        assert_eq!(sent.map_err(|e| e.code), Ok((false, 0)));
        let task = agent_task(n, "work");
        n.mesh
            .drive_flows(crate::grants::now_ms(), &mut Default::default());
        let (tag, given) = n.mesh.dispatches().queued_flow_gives().remove(0);
        if stopped {
            // The Stop has committed, but take_back_flow_work has not withdrawn the queued prompt yet.
            let sha = given.leader.as_ref().unwrap().flow.unwrap();
            n.mesh.stop_flow(P, &sha).unwrap();
        } else {
            n.mesh.fail_next_board_write();
        }
        let before = n.mesh.card_run_for_test(&task).unwrap();
        n.mesh.give_back_dropped(&w.agent, &[tag]);
        assert_eq!(holder(n, &task).is_some(), !stopped);
        if !stopped {
            assert!(n.mesh.dispatches().kept.has(&given));
        }
        for folder in ["m2", "m3"] {
            let again = crate::mesh_server::MeshServer::new(
                &n.dir.join(folder),
                agora_mesh::broker::Limits::default(),
            )
            .unwrap();
            again.open_local_boards(&data, "n", &BTreeSet::from([P.to_string()]));
            again.give_back_untyped_of_last_run(&data, |_| None);
            again.retry_releases();
            let card = again.read_own_board(P, &task).unwrap();
            assert!(again
                .mesh()
                .lock()
                .unwrap()
                .board_task(P, &task)
                .unwrap()
                .owner
                .is_none());
            assert_eq!(again.card_run_for_test(&task).unwrap(), before);
            let missed = card
                .history
                .iter()
                .filter(|e| {
                    e.kind() == v1::TaskHistoryKind::FlowStep
                        && e.actor_agent_id == "flow:give"
                        && e.text == "give · not_delivered · went back 0"
                })
                .count();
            assert_eq!(
                missed,
                usize::from(!stopped),
                "{folder}: {:?}",
                card.history
            );
            assert!(crate::task_dispatch::kept::Kept::default()
                .open(&data)
                .is_empty());
        }
    }

    /// t-15701: a give waits in a structured agent's queue when the node ends. A start of the node over the same folder gives its card back,
    /// while the agent runs that very run or none; not one of another run, nor one whose prompt went out.
    #[test]
    fn a_give_that_waited_when_the_node_ended_is_given_back_by_the_next_start() {
        for (name, went_out, other_run) in [
            ("same", false, false),
            ("other", false, true),
            ("sent", true, false),
        ] {
            let w = with_agent(&format!("flow-next-start-{name}"));
            let (n, ctx) = (&w.n, &w.n.ctx);
            let data = n.dir.join("data");
            n.mesh.give_back_untyped_of_last_run(&data, |_| None);
            let (_, sent) = super::super::actions::submit_to_adapter_inner(
                ctx,
                ctx.sup(),
                &w.agent,
                "hold:busy",
                Vec::new(),
                Vec::new(),
                |_| (),
            );
            assert_eq!(sent.map_err(|e| e.code), Ok((false, 0)));
            let task = agent_task(n, "work");
            let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
            n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
            let (tag, given) = n.mesh.dispatches().queued_flow_gives().remove(0);
            assert!(n.mesh.dispatches().kept.has(&given), "{name}: on disk");
            assert!(n.mesh.dispatches().kept.step_of(&given).is_some());
            let run = supervisor_run(ctx, &w.agent).unwrap();
            if went_out {
                std::fs::write(n.dir.join("agent-chat").join("go.txt"), "").unwrap();
                let mut rounds = FlowRounds::default();
                let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
                let mut sent = false;
                while !sent {
                    assert!(std::time::Instant::now() < end, "never sent");
                    rounds.round(ctx, Some(true), std::time::Instant::now());
                    let known = n.mesh.dispatches().kept.has(&given);
                    let events = ctx.sup().tick(std::time::Instant::now());
                    sent = events.iter().any(|e| {
                        matches!(e, crate::supervisor::SupervisorEvent::PromptSending { tag: t, .. } if *t == tag)
                    });
                    assert!(!(sent && known), "taken off the disk before it is sent");
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
            }
            // The next run of the node, over the same folder.
            let again = crate::mesh_server::MeshServer::new(
                &n.dir.join("m2"),
                agora_mesh::broker::Limits::default(),
            )
            .unwrap();
            again.open_local_boards(&data, "n", &BTreeSet::from([P.to_string()]));
            let held_by = || {
                let mesh = again.mesh();
                let mesh = mesh.lock().unwrap();
                mesh.board_task(P, &task)
                    .unwrap()
                    .owner
                    .as_ref()
                    .map(|a| a.as_str().to_owned())
            };
            assert_eq!(held_by().as_deref(), Some(w.agent.as_str()), "{name}");
            again.give_back_untyped_of_last_run(&data, |_| {
                Some(if other_run { [9; 16] } else { run })
            });
            let open = !went_out && !other_run;
            assert_eq!(held_by().is_none(), open, "{name}");
            // The start's next step opens the cards of agents that did not come back: this one is open already, with its run in place.
            if open {
                again.release_unadopted_local_board_claims();
            }
            // The flow's run stands at its give again, so the flow gives the card once more by itself.
            assert_eq!(
                again.flow_gives_next_for_test(P, &task),
                open,
                "{name}: at its give"
            );
            // Nothing is left for the start after it.
            let rows = crate::task_dispatch::kept::Kept::default().open(&data);
            assert!(rows.is_empty(), "{name}: {rows:?}");
        }
    }

    /// t-15701: a prompt goes out in a tick with no look at the queue before it, as one whose turn came right after the round's look. Its
    /// row goes with the event that says it is being sent.
    #[test]
    fn a_prompt_sent_without_a_look_at_the_queue_leaves_no_row() {
        let w = with_agent("flow-sent-unlooked");
        let (n, ctx) = (&w.n, &w.n.ctx);
        n.mesh
            .give_back_untyped_of_last_run(&n.dir.join("data"), |_| None);
        let (_, sent) = super::super::actions::submit_to_adapter_inner(
            ctx,
            ctx.sup(),
            &w.agent,
            "hold:busy",
            Vec::new(),
            Vec::new(),
            |_| (),
        );
        assert_eq!(sent.map_err(|e| e.code), Ok((false, 0)));
        let _ = agent_task(n, "work");
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
        let (tag, given) = n.mesh.dispatches().queued_flow_gives().remove(0);
        assert!(n.mesh.dispatches().kept.has(&given));
        std::fs::write(n.dir.join("agent-chat").join("go.txt"), "").unwrap();
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        let mut out = false;
        while !out {
            assert!(std::time::Instant::now() < end, "never sent");
            let events = ctx.sup().tick(std::time::Instant::now());
            for e in &events {
                crate::daemon::chat_event(&ctx.chat, &n.mesh, e, crate::grants::now_ms());
                out |= matches!(e, crate::supervisor::SupervisorEvent::PromptSending { tag: t, .. } if *t == tag);
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(!n.mesh.dispatches().kept.has(&given), "its row stays");
    }

    /// The entries of card `task`'s history that say its give never reached its agent, as a window reads them.
    fn not_delivered(n: &Node, task: &str) -> Vec<String> {
        let read = n.mesh.read_own_board(P, task).unwrap();
        let history = read.history.into_iter();
        history
            .filter(|e| {
                e.kind() == v1::TaskHistoryKind::DispatchFailed
                    && e.reason() == v1::DispatchFailureReason::NotDelivered
            })
            .map(|e| e.assignee_agent_id)
            .collect()
    }

    /// t-15701: a give no flow made, on the machine's own board: open again after the start, and the leader is told once. The card's history
    /// says why, naming the agent (t-17734), also when the board could not be written at first.
    #[test]
    fn the_leader_hears_of_a_give_a_restart_lost() {
        for full_at_first in [false, true] {
            a_give_a_restart_lost(full_at_first);
        }
    }

    fn a_give_a_restart_lost(full_at_first: bool) {
        let n = led(&format!("untyped-leader-{full_at_first}"));
        let (a, b) = (AgentId::new("a"), AgentId::new("b"));
        let data = n.dir.join("data");
        n.mesh.give_back_untyped_of_last_run(&data, |_| None);
        let task = agent_task(&n, "work");
        let claim = n.mesh.dispatch_claim_bound(P, &b, &task, "n").unwrap();
        let given = crate::task_dispatch::Given {
            agent: b,
            task_id: task.clone(),
            shared: claim.shared,
            anchor: claim.anchor,
            leader: None,
        };
        n.mesh.dispatches().kept.waits(&given, Some([2; 16]));
        let told = || {
            let mesh = n.mesh.mesh();
            let mesh = mesh.lock().unwrap();
            let inbox = mesh.inbox(&a, None, 100).unwrap();
            let words = format!("Task {task} is open again");
            inbox.iter().filter(|m| m.body.starts_with(&words)).count()
        };
        // The same board and inboxes stand for the next run of the node; the file is read anew.
        let next = crate::task_dispatch::kept::Kept::default().open(&data);
        assert_eq!(next.len(), 1);
        assert!(not_delivered(&n, &task).is_empty());
        if full_at_first {
            let (store, aside) = (data.join("local-task-boards.json"), data.join("aside"));
            std::fs::rename(&store, &aside).unwrap();
            std::fs::create_dir(&store).unwrap();
            n.mesh.give_back_untyped_of_last_run(&data, |_| None);
            std::fs::remove_dir(&store).unwrap();
            std::fs::rename(&aside, &store).unwrap();
            assert_eq!(holder(&n, &task).as_deref(), Some("b"), "not written");
            assert!(not_delivered(&n, &task).is_empty(), "nor said");
            n.mesh.retry_releases();
            assert_eq!(holder(&n, &task), None);
            assert_eq!(not_delivered(&n, &task), ["n/b"]);
            return;
        }
        for _ in 0..2 {
            n.mesh.give_back_untyped_of_last_run(&data, |_| None);
            let mesh = n.mesh.mesh();
            let entry = mesh.lock().unwrap().board_task(P, &task).unwrap();
            assert!(entry.owner.is_none());
            assert_eq!(told(), 1);
            assert_eq!(not_delivered(&n, &task), ["n/b"], "said once");
        }
    }

    /// t-15769: a flow's give, or a leader's, waits in a structured agent's queue and the agent begins to act without asking. It is taken out
    /// and its card is open again, unless the owner included such agents.
    #[test]
    fn a_waiting_give_leaves_an_agent_that_began_to_act_without_asking() {
        // t-15866: what counts is the statement in force when it is asked, not the one the give was made under.
        for (name, leaders, included, now_included) in [
            ("flow", false, false, false),
            ("leader", true, false, false),
            ("included", false, true, true),
            ("allowed-since", false, false, true),
            ("no-longer-allowed", false, true, false),
        ] {
            let w = with_agent(&format!("flow-asks-{name}"));
            let (n, ctx) = (&w.n, &w.n.ctx);
            let send = |text: &str, given: Option<crate::task_dispatch::Given>| {
                let (_, sent) = super::super::actions::submit_to_adapter_inner(
                    ctx,
                    ctx.sup(),
                    &w.agent,
                    text,
                    Vec::new(),
                    Vec::new(),
                    |tag| {
                        if let Some(given) = given {
                            n.mesh.dispatches().queued(tag, given);
                        }
                    },
                );
                sent.map_err(|e| e.code).unwrap().0
            };
            assert!(!send("hold:busy", None));
            if included {
                started_again(n, 60 * 60 * 1_000, true);
            }
            let task = agent_task(n, "work");
            let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
            n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
            let flows = n.mesh.dispatches().queued_flow_gives().remove(0);
            if leaders {
                // The same give under another giver's word.
                let mut given = n.mesh.dispatches().dropped(&w.agent, &[flows.0]).remove(0);
                assert!(ctx.sup().adapter_unqueue(&w.agent, flows.0));
                given.leader.as_mut().unwrap().flow = None;
                assert!(send("work", Some(given)));
            }
            let mut rounds = FlowRounds::default();
            let mut round = || rounds.round(ctx, Some(true), std::time::Instant::now());
            round();
            assert_eq!(ctx.sup().adapter_queue(&w.agent), 1, "{name}: it asks");
            ctx.sup().skip_permissions_for_test(&w.agent);
            if now_included != included {
                started_again(n, 60 * 60 * 1_000, now_included);
            }
            round();
            let left = usize::from(now_included);
            assert_eq!(ctx.sup().adapter_queue(&w.agent), left, "{name}");
            assert_eq!(n.mesh.dispatches().is_empty(), !now_included, "{name}");
            assert_eq!(
                holder(n, &task).is_none(),
                !now_included,
                "{name}: the card"
            );
        }
    }

    /// [`GIVE`] with no edge of its own for a card given back, which is then Blocked.
    fn without_given_back() -> String {
        let edge = "given_back = { to = \"give\", note = \"Please try again.\" }\n";
        let flow = GIVE.replace(edge, "");
        assert_ne!(flow, GIVE);
        flow
    }

    /// t-16050: on the machine's own board the agent begins to act without asking while the flow's give waits in its queue, or in the moment
    /// its card is claimed. Nobody said no to the card: the run stands at that give again, not Blocked, and with no
    /// other agent of the slot it is paused there. The owner including such agents gives it again.
    #[test]
    fn a_give_taken_from_an_agent_that_acts_without_asking_stands_at_its_give() {
        let flow = without_given_back();
        for road in ["queue", "claim"] {
            let w = with_agent(&format!("flow-unasking-{road}"));
            let (n, ctx) = (&w.n, &w.n.ctx);
            n.mesh
                .give_back_untyped_of_last_run(&n.dir.join("data"), |_| None);
            started_with(n, &flow, 60 * 60 * 1_000, false);
            let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
            let task;
            if road == "queue" {
                let (_, sent) = super::super::actions::submit_to_adapter_inner(
                    ctx,
                    ctx.sup(),
                    &w.agent,
                    "hold:busy",
                    Vec::new(),
                    Vec::new(),
                    |_| (),
                );
                assert_eq!(sent.map_err(|e| e.code), Ok((false, 0)));
                task = agent_task(n, "work");
                n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
                assert_eq!(holder(n, &task).as_deref(), Some(w.agent.as_str()));
                ctx.sup().skip_permissions_for_test(&w.agent);
                FlowRounds::default().round(ctx, Some(true), std::time::Instant::now());
            } else {
                let agent = w.agent.clone();
                *w.gives.between.lock().unwrap() = Some(Box::new(move |n| {
                    n.ctx.sup().skip_permissions_for_test(&agent)
                }));
                task = agent_task(n, "work");
                n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
                assert!(w.gives.between.lock().unwrap().is_none(), "it was claimed");
            }
            assert!(n.mesh.dispatches().is_empty(), "{road}");
            assert_eq!(holder(n, &task), None, "{road}: the card is open");
            assert_eq!(reason(n, &task), "", "{road}");
            for _ in 0..3 {
                n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
            }
            let stored: serde_json::Value = serde_json::from_slice(&n.store().unwrap()).unwrap();
            let run = &stored["flows"][0]["run"];
            assert_eq!(
                (&run["step"], &run["phase"]["kind"], &run["paused"]),
                (&1.into(), &"at".into(), &"refused".into()),
                "{road}: at its give, {run}"
            );
            assert!(
                run["loops"].as_array().is_none_or(|l| l.is_empty()),
                "{road}: {run}"
            );
            assert_eq!(reason(n, &task), "", "{road}");
            started_with(n, &flow, 60 * 60 * 1_000, true);
            n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
            assert_eq!(
                holder(n, &task).as_deref(),
                Some(w.agent.as_str()),
                "{road}: given again"
            );
        }
    }

    /// t-16050: with another agent of the slot the flow gives it the card, and nothing is paused.
    #[test]
    fn a_give_taken_from_an_agent_that_acts_without_asking_goes_to_another_one() {
        let (w, agents) = with_agents("flow-unasking-other", &["chat", "talk"]);
        let n = &w.n;
        n.mesh
            .give_back_untyped_of_last_run(&n.dir.join("data"), |_| None);
        started_with(n, &without_given_back(), 60 * 60 * 1_000, false);
        let first = agents[0].clone();
        *w.gives.between.lock().unwrap() = Some(Box::new(move |n| {
            n.ctx.sup().skip_permissions_for_test(&first)
        }));
        let task = agent_task(n, "work");
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        for _ in 0..3 {
            n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
        }
        assert_eq!(holder(n, &task).as_deref(), Some(agents[1].as_str()));
        assert_eq!(w.gives.made.lock().unwrap().len(), 1, "given once");
    }

    /// t-16103: on the machine's own board too, a pass whose time is before the flow's end may read the card after it was taken back at that
    /// end. It parks nothing: the card is the flow's, at its give, and the flow ends with it in hand. Taken out of To do by the person
    /// meanwhile, the card is theirs.
    #[test]
    fn a_waiting_give_taken_back_at_the_end_is_not_read_as_given_back() {
        for theirs in [false, true] {
            let w = with_agent(&format!("flow-end-late-pass-{theirs}"));
            let (n, ctx) = (&w.n, &w.n.ctx);
            n.mesh
                .give_back_untyped_of_last_run(&n.dir.join("data"), |_| None);
            let ends = started_with(n, &without_given_back(), 30 * 60 * 1_000, false);
            let (_, sent) = super::super::actions::submit_to_adapter_inner(
                ctx,
                ctx.sup(),
                &w.agent,
                "hold:busy",
                Vec::new(),
                Vec::new(),
                |_| (),
            );
            assert_eq!(sent.map_err(|e| e.code), Ok((false, 0)));
            let task = agent_task(n, "work");
            let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
            n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
            assert_eq!(ctx.sup().adapter_queue(&w.agent), 1, "it waits");
            super::super::team::withdraw_ended_gives(ctx, ends);
            assert_eq!(holder(n, &task), None, "taken back");
            if theirs {
                let edit = v1::board_edit::Edit::Change(v1::BoardTaskChange {
                    task_id: task.clone(),
                    stage: Some(v1::TaskStage::Unspecified as i32),
                    ..Default::default()
                });
                n.mesh.edit_own_board(P, edit, ends - 1).unwrap();
            }
            // The late pass. This machine's clock still allows a give, so the flow makes it again, unless the card is the person's.
            n.mesh.drive_flows(ends - 1, &mut cache);
            assert_eq!(reason(n, &task), "", "not Blocked");
            assert_eq!(holder(n, &task).is_none(), theirs);
            super::super::team::withdraw_ended_gives(ctx, ends);
            n.mesh.drive_flows(ends, &mut cache);
            assert_eq!(holder(n, &task), None, "the card is open");
            assert_eq!(reason(n, &task), "");
            let stored: serde_json::Value = serde_json::from_slice(&n.store().unwrap()).unwrap();
            let flow = &stored["flows"][0];
            assert_eq!(flow["task"] == task.as_str(), !theirs, "{flow}");
            assert_eq!(flow["run"]["paused"] == "expired", !theirs, "{flow}");
        }
    }

    /// t-15769: a leader's grant ends, or the agent begins to act without asking, while the card is being claimed for a free agent. Nothing
    /// is sent and the card is given back; so is a flow's for such an agent.
    #[test]
    fn a_give_is_asked_again_right_after_its_claim() {
        for (name, flow, granted, skips, code) in [
            ("ended", false, false, false, Some(ErrorCode::TeamNotLeader)),
            ("stands", false, true, false, None),
            (
                "skips",
                false,
                true,
                true,
                Some(ErrorCode::TeamGrantRefused),
            ),
            ("flow", true, false, false, None),
            (
                "flow-skips",
                true,
                false,
                true,
                Some(ErrorCode::FlowPolicyOff),
            ),
        ] {
            let w = with_agent(&format!("claim-asked-{name}"));
            let (n, ctx) = (&w.n, &w.n.ctx);
            let project = ctx.sup().list()[0].project.to_string();
            if granted {
                let (nonce, now) = ("00112233445566778899aabbccddeeff", crate::grants::now_ms());
                n.run(grant_with(
                    &n.owner,
                    "dev-1",
                    P,
                    3,
                    who("a", 1),
                    &RUN_A,
                    nonce,
                    now,
                ))
                .unwrap();
            }
            let version = n.mesh.local_team(P).grant().map_or(9, |g| g.version);
            let mut claim =
                |_: &str, _: &AgentId| -> Result<crate::mesh_server::DispatchClaim, Error> {
                    if skips {
                        ctx.sup().skip_permissions_for_test(&w.agent);
                    }
                    Ok(crate::mesh_server::DispatchClaim {
                        asked: None,
                        prompt: "hold:work".into(),
                        shared: false,
                        anchor: None,
                    })
                };
            let r = super::super::actions::task_dispatch_claiming(
                ctx,
                &v1::TaskDispatch {
                    project_id: project,
                    task_id: "t-1".into(),
                    agent_id: w.agent.as_str().into(),
                    by_user: "leader:a".into(),
                    ..Default::default()
                },
                Some(crate::task_dispatch::LeaderTag {
                    with_skips: false,
                    flow_ends: 0,
                    project: P.into(),
                    grant_version: version,
                    expires_at_ms: u64::MAX,
                    flow: flow.then_some([9; 32]),
                    run: None,
                }),
                Some(&mut claim),
            );
            assert_eq!(r.err().map(|e| e.code), code, "{name}");
            assert_eq!(
                ctx.sup().adapter_free(&w.agent),
                code.is_some(),
                "{name}: sent"
            );
            assert!(n.mesh.dispatches().is_empty(), "{name}");
        }
    }

    #[test]
    fn not_delivered_only_after_the_queue_has_taken_the_live_prompt_in_hand() {
        use crate::task_dispatch::{kept::Kept, DispatchAnchor, Given};
        use agora_protocol::v1::DispatchFailureReason::{NotDelivered, Unspecified};
        use std::sync::atomic::Ordering;
        let w = with_agent("restart-held-adapter");
        let (n, ctx) = (&w.n, &w.n.ctx);
        let data = n.dir.join("data");
        let d = n.mesh.dispatches();
        d.kept.open(&data);
        let send = |text: &str, task: Option<&Given>| {
            let (_, answer) = super::super::actions::submit_to_adapter_inner(
                ctx,
                ctx.sup(),
                &w.agent,
                text,
                Vec::new(),
                Vec::new(),
                |tag| {
                    if let Some(task) = task {
                        d.queued(tag, task.clone());
                    }
                },
            );
            answer.unwrap().0
        };
        let first = Given {
            agent: w.agent.clone(),
            task_id: "t-1".into(),
            shared: true,
            anchor: Some(DispatchAnchor {
                project: P.into(),
                revision: 1,
                previous: None,
            }),
            leader: None,
        };
        let late = Given {
            task_id: "t-2".into(),
            ..first.clone()
        };
        let reason = |g: &Given| {
            Kept::default()
                .open(&data)
                .into_iter()
                .map(|r| r.given())
                .find(|(task, _)| task == g)
                .map(|(_, reason)| reason)
        };
        // Busy when recorded, free when actually submitted: even after a tick no queue owns this prompt.
        d.kept.unmarked(&late, None);
        assert!(!send("hold:busy", Some(&late)));
        hold_queue(ctx, &n.mesh, |_| false);
        assert_eq!(reason(&late), Some(Unspecified));
        d.kept.settled(&late);
        d.kept.unmarked(&first, None);
        assert!(send("first", Some(&first)));
        let tag = d.queued_gives()[0].0;
        // A second give slips in while the first one's hold is being decided.
        hold_queue(ctx, &n.mesh, |_| {
            d.kept.unmarked(&late, None);
            assert!(send("late", Some(&late)));
            false
        });
        assert_eq!(reason(&late), Some(Unspecified));
        assert_eq!(reason(&first), Some(NotDelivered));
        for turn in 0..10 {
            ctx.sup().adapter_send_failed(&w.agent, turn);
            if ctx.sup().adapter_sends_next(&w.agent, tag) {
                break;
            }
        }
        assert!(ctx.sup().adapter_sends_next(&w.agent, tag));
        d.kept.full.store(true, Ordering::Relaxed);
        hold_queue(ctx, &n.mesh, |_| false);
        assert_eq!(reason(&first), Some(NotDelivered));
        let sends = || {
            ctx.sup().tick(std::time::Instant::now()).iter().any(|e| {
                matches!(e,
            crate::supervisor::SupervisorEvent::PromptSending { tag: t, .. } if *t == tag)
            })
        };
        assert!(!sends());
        d.kept.full.store(false, Ordering::Relaxed);
        hold_queue(ctx, &n.mesh, |_| false);
        // Killed here, before the next tick: no claim can be retried on this evidence.
        assert_eq!(reason(&first), None);
        assert_eq!(reason(&late), Some(NotDelivered));
        assert!(sends());
        hold_queue(ctx, &n.mesh, |_| false);
        assert_eq!(reason(&first), None);
    }

    /// t-17692 (agent-36's finding): a queued give whose turn comes while a cancel that throws the queue away is not answered yet is not sent,
    /// so the node's next start still knows it as waiting: a node that ends just then gives its card back. After a cancel that failed it goes.
    #[test]
    fn a_give_a_cancel_holds_is_still_known_as_waiting() {
        cancel_holds_give(false, false);
    }

    #[test]
    fn t18578_a_cancel_after_the_send_check_keeps_the_give() {
        cancel_holds_give(true, false);
    }

    #[test]
    fn t18578_a_cancel_after_a_held_round_keeps_the_give() {
        cancel_holds_give(true, true);
    }

    fn queue_give(w: &WithAgent) -> (crate::task_dispatch::Given, u64) {
        use crate::task_dispatch::{DispatchAnchor, Given};
        let (n, ctx) = (&w.n, &w.n.ctx);
        let d = n.mesh.dispatches();
        d.kept.open(&n.dir.join("data"));
        let give = Given {
            agent: w.agent.clone(),
            task_id: "t-1".into(),
            shared: true,
            anchor: Some(DispatchAnchor {
                project: P.into(),
                revision: 1,
                previous: None,
            }),
            leader: None,
        };
        let send = |text: &str, give: Option<&Given>| {
            let (_, answer) = super::super::actions::submit_to_adapter_inner(
                ctx,
                ctx.sup(),
                &w.agent,
                text,
                Vec::new(),
                Vec::new(),
                |tag| {
                    if let Some(give) = give {
                        d.queued(tag, give.clone());
                    }
                },
            );
            answer.unwrap().0
        };
        assert!(!send("hold:busy", None));
        d.kept.unmarked(&give, None);
        assert!(send("work", Some(&give)));
        let tag = d.queued_gives()[0].0;
        (give, tag)
    }

    #[test]
    fn t18578_another_turn_puts_the_cleared_give_back_in_the_queue() {
        let w = with_agent("give-behind-another-turn");
        let (n, ctx) = (&w.n, &w.n.ctx);
        let d = n.mesh.dispatches();
        let (give, tag) = queue_give(&w);
        ctx.sup().adapter_works_while_settling(&w.agent);
        assert!(ctx.sup().adapter_sends_next(&w.agent, tag));
        hold_queue(ctx, &n.mesh, |_| false);
        assert!(!d.kept.has(&give));
        ctx.sup().tick(std::time::Instant::now());
        assert!(!ctx.sup().adapter_sends_next(&w.agent, tag));
        assert!(ctx.sup().adapter_still_waits(&w.agent, tag));
        hold_queue(ctx, &n.mesh, |_| false);
        let recovered = crate::task_dispatch::kept::Kept::default().open(&n.dir.join("data"));
        assert_eq!(recovered.len(), 1, "the prompt still waits");
        assert_eq!(recovered[0].given().0, give);
    }

    fn cancel_holds_give(late: bool, held: bool) {
        let w = with_agent(if held {
            "cancel-after-hold"
        } else if late {
            "cancel-after-check"
        } else {
            "cancel-holds-give"
        });
        let (n, ctx) = (&w.n, &w.n.ctx);
        let d = n.mesh.dispatches();
        let (give, tag) = queue_give(&w);
        let cancel = || prepare_cancel(ctx, &w.agent, true).unwrap();
        let early = (!late).then(cancel);
        // The turn ends either before the cancel or while its answer is pending.
        for turn in 0..10 {
            ctx.sup().adapter_send_failed(&w.agent, turn);
        }
        let sends = || {
            ctx.sup().tick(std::time::Instant::now()).iter().any(|e| {
                matches!(e, crate::supervisor::SupervisorEvent::PromptSending { tag: t, .. } if *t == tag)
            })
        };
        hold_queue(ctx, &n.mesh, |_| false);
        if held {
            // A prompt can still be settling when the next round holds it.
            hold_queue(ctx, &n.mesh, |_| true);
            assert!(d.kept.has(&give));
            hold_queue(ctx, &n.mesh, |_| false);
        }
        let (_call, waiting) = early.unwrap_or_else(cancel);
        assert_eq!(waiting, [tag]);
        assert!(!sends());
        assert!(d.kept.has(&give), "the next start gives its card back");
        let recovered = crate::task_dispatch::kept::Kept::default().open(&n.dir.join("data"));
        assert_eq!(recovered.len(), 1);
        assert_eq!(recovered[0].given().0, give);
        assert!(ctx.sup().adapter_still_waits(&w.agent, tag));
        ctx.sup().adapter_cancel_failed(&w.agent, &waiting);
        hold_queue(ctx, &n.mesh, |_| false);
        assert!(!d.kept.has(&give), "its turn");
        assert!(sends());
    }

    /// t-15678: the prompt sent before a flow's give fails, so the give becomes the agent's turn before the next tick sends it; the card is
    /// stopped in that moment. It is taken out, nothing is sent and the card is open again.
    #[test]
    fn a_give_whose_turn_came_by_a_failed_prompt_is_still_taken_out() {
        let w = with_agent("flow-due-stop");
        let (n, ctx) = (&w.n, &w.n.ctx);
        let (_, sent) = super::super::actions::submit_to_adapter_inner(
            ctx,
            ctx.sup(),
            &w.agent,
            "hold:busy",
            Vec::new(),
            Vec::new(),
            |_| (),
        );
        assert_eq!(sent.map_err(|e| e.code), Ok((false, 0)));
        let task = agent_task(n, "work");
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
        let tag = n.mesh.dispatches().queued_flow_gives()[0].0;
        assert!(!ctx.sup().adapter_sends_next(&w.agent, tag));
        // The running turn's number is the supervisor's own; a failure of any other changes nothing.
        for turn in 0..10 {
            ctx.sup().adapter_send_failed(&w.agent, turn);
            if ctx.sup().adapter_sends_next(&w.agent, tag) {
                break;
            }
        }
        assert!(ctx.sup().adapter_sends_next(&w.agent, tag), "its turn");
        stop_card(n, &task);
        assert_eq!(holder(n, &task), None, "the card is open again");
        assert!(n.mesh.dispatches().is_empty());
        for _ in 0..20 {
            let events = ctx.sup().tick(std::time::Instant::now());
            assert!(!events
                .iter()
                .any(|e| matches!(e, crate::supervisor::SupervisorEvent::PromptDequeued { .. })));
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    /// t-15678: a flow's give that waits is asked once a second, and always right before it goes out: one whose signer is no longer trusted
    /// since the last look is not sent, to a structured agent whose turn ends, nor to a terminal agent that is ready.
    #[test]
    fn a_waiting_give_is_always_asked_right_before_it_goes_out() {
        let distrust = |n: &Node| {
            let file = n
                .dir
                .join("data")
                .join(crate::approvals::TRUSTED_DEVICES_FILE);
            std::fs::remove_file(file).unwrap();
        };
        let w = with_agent("flow-asked-queued");
        let (n, ctx) = (&w.n, &w.n.ctx);
        let (_, sent) = super::super::actions::submit_to_adapter_inner(
            ctx,
            ctx.sup(),
            &w.agent,
            "hold:busy",
            Vec::new(),
            Vec::new(),
            |_| (),
        );
        assert_eq!(sent.map_err(|e| e.code), Ok((false, 0)));
        let task = agent_task(n, "work");
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
        assert_eq!(ctx.sup().adapter_queue(&w.agent), 1, "it waits");
        let t0 = std::time::Instant::now();
        let mut rounds = FlowRounds::default();
        assert!(rounds.round(ctx, Some(true), t0).is_empty(), "asked");
        distrust(n);
        // No second passes for the rounds from here on.
        assert_eq!(
            rounds.round(ctx, Some(true), t0),
            std::slice::from_ref(&w.agent)
        );
        assert!(holder(n, &task).is_some(), "not asked, so still there");
        std::fs::write(n.dir.join("agent-chat").join("go.txt"), "").unwrap();
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while holder(n, &task).is_some() {
            assert!(std::time::Instant::now() < end, "never asked again");
            rounds.round(ctx, Some(true), t0);
            let events = ctx.sup().tick(std::time::Instant::now());
            assert!(!events
                .iter()
                .any(|e| matches!(e, crate::supervisor::SupervisorEvent::PromptDequeued { .. })));
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(ctx.sup().adapter_free(&w.agent));

        let (n, _) = giving("flow-asked-held");
        let task = agent_task(&n, "work");
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
        assert!(hold_flow_give(&n, &task));
        let b = AgentId::new("b");
        let mut rounds = FlowRounds::default();
        assert!(rounds.round(&n.ctx, Some(true), t0).is_empty(), "asked");
        assert_eq!(
            rounds.round(&n.ctx, Some(true), t0),
            std::slice::from_ref(&b)
        );
        distrust(&n);
        assert_eq!(
            rounds.round(&n.ctx, Some(true), t0),
            std::slice::from_ref(&b)
        );
        rounds.ready(&b);
        assert!(rounds.round(&n.ctx, Some(true), t0).is_empty());
        assert_eq!(holder(&n, &task), None, "asked, and taken back");
    }

    fn plan_reading(percent: f64, resets_ms: u64) -> agora_adapters::usage::QuotaRaw {
        agora_adapters::usage::QuotaRaw {
            percent,
            minutes: 300,
            resets_ms,
            line_ms: None,
        }
    }

    fn plan_wait(tag: &str) -> (Node, crate::mesh_server::flow_driver::FlowCache) {
        use crate::mesh_server::flow_driver::FlowGiveRefusal;
        let (n, gives) = giving(tag);
        *gives.refusal.lock().unwrap() = Some(FlowGiveRefusal::Wait("plan_limit"));
        agent_task(&n, "waiting");
        (n, Default::default())
    }

    #[test]
    fn t18338_plan_warning_retries_after_clock_rollback() {
        let (n, mut cache) = plan_wait("plan-rollback");
        let now = crate::grants::now_ms();
        let mesh = n.mesh.mesh();
        let leader = AgentId::new("a");
        let info = mesh.lock().unwrap().agent_info(&leader).unwrap().clone();
        mesh.lock().unwrap().unregister(&leader, now);
        n.mesh.drive_flows(now, &mut cache);
        assert_eq!(cache.why_waiting(), ["plan_limit"]);
        mesh.lock().unwrap().register(info);
        let back = now - 3_600_000;
        cache.slept(-3_600_000);
        n.mesh.drive_flows(back + 59_999, &mut cache);
        assert!(flow_msgs(&n.mesh).iter().all(|s| !s.contains("plan limit")));
        n.mesh.drive_flows(back + 60_000, &mut cache);
        assert_eq!(
            flow_msgs(&n.mesh)
                .iter()
                .filter(|s| s.contains("plan limit"))
                .count(),
            1
        );
    }

    #[test]
    fn t18338_plan_warning_is_once_per_enable() {
        let (n, mut cache) = plan_wait("plan-reenable");
        let now = crate::grants::now_ms();
        n.mesh.drive_flows(now, &mut cache);
        let count = || {
            flow_msgs(&n.mesh)
                .iter()
                .filter(|s| s.contains("plan limit"))
                .count()
        };
        assert_eq!(count(), 1);
        started_again(&n, 3_600_000, false);
        n.mesh.drive_flows(now + 1000, &mut cache);
        n.mesh.drive_flows(now + 2000, &mut cache);
        assert_eq!(count(), 2);
    }

    /// t-15855: on a machine's own board the flow passes over an agent whose plan is spent, by what this machine read of it, and gives the
    /// card to the other one. With every one at its limit the card waits, the run is not paused, and the leader hears it once, in the
    /// hub's words; once a window has reset the card is given.
    #[test]
    fn a_flow_on_a_machines_own_board_passes_over_an_agent_whose_plan_is_spent() {
        const HOUR: u64 = 3_600_000;
        let now = crate::grants::now_ms();
        let read = |n: &Node, percents: [f64; 2]| {
            let resets = [now + HOUR / 4, now + 2 * HOUR];
            for ((kind, percent), resets_ms) in
                ["chat", "other"].into_iter().zip(percents).zip(resets)
            {
                let raw = plan_reading(percent, resets_ms);
                n.mesh
                    .notices()
                    .note_plan_readings([(kind, None, &raw)], now);
            }
        };
        let started = |tag: &str, percents| {
            let (w, agents) = with_agents(tag, &["chat", "other"]);
            w.gives
                .chooses
                .store(true, std::sync::atomic::Ordering::SeqCst);
            read(&w.n, percents);
            let task = agent_task(&w.n, "work");
            (w, agents, task, Default::default())
        };
        let about_plans = |n: &Node| {
            let mut told = flow_notices(n, "a");
            told.retain(|t| t.contains("plan limit"));
            told
        };
        // Below the limit the first of the slot, as before.
        let (w, agents, task, mut cache) = started("flow-plan-room", [94.0, 20.0]);
        w.n.mesh.drive_flows(now, &mut cache);
        assert_eq!(holder(&w.n, &task).as_deref(), Some(agents[0].as_str()));
        drop(w);

        let (w, agents, task, mut cache) = started("flow-plan-one", [95.0, 20.0]);
        w.n.mesh.drive_flows(now, &mut cache);
        assert_eq!(holder(&w.n, &task).as_deref(), Some(agents[1].as_str()));
        assert_eq!(about_plans(&w.n), [""; 0]);
        drop(w);

        let (w, agents, task, mut cache) = started("flow-plan-all", [100.0, 97.0]);
        for at in 0..100 {
            w.n.mesh.drive_flows(now + at * 1_000, &mut cache);
        }
        assert_eq!(holder(&w.n, &task), None);
        assert!(stored_flow(&w.n)["run"].get("paused").is_none());
        let said = about_plans(&w.n);
        assert_eq!(
            said,
            [format!(
                "[flow give] {}",
                agora_mesh::flow_drive::spent_notice(&task)
            )]
        );
        // A node that started again waits on, and says what still stands once more, as it does of a flow that stands still.
        let mut cache = Default::default();
        for at in 100..110 {
            w.n.mesh.drive_flows(now + at * 1_000, &mut cache);
        }
        assert_eq!(holder(&w.n, &task), None);
        assert_eq!(about_plans(&w.n), [said.clone(), said].concat());
        w.n.mesh.drive_flows(now + HOUR / 4, &mut cache);
        assert_eq!(holder(&w.n, &task).as_deref(), Some(agents[0].as_str()));
    }

    /// t-15855: whom a give asks, and why it waits: an agent with room that is busy is waited for, however many others are at their limit.
    #[test]
    fn a_give_waits_for_a_busy_agent_with_room_and_for_plans_only_when_none_has_any() {
        let (w, agents) = with_agents("flow-plan-ask", &["chat", "other"]);
        let (n, now) = (&w.n, crate::grants::now_ms());
        let asked = |spent: &[&str]| {
            for kind in ["chat", "other"] {
                let percent = if spent.contains(&kind) { 99.0 } else { 1.0 };
                let raw = plan_reading(percent, now + 60_000);
                n.mesh
                    .notices()
                    .note_plan_readings([(kind, None, &raw)], now);
            }
            to_ask(&n.ctx, &n.mesh, plans_of(n, agents.iter()), now)
        };
        assert_eq!(asked(&[]), (agents.clone(), "busy"));
        assert_eq!(asked(&["chat"]), (vec![agents[1].clone()], "plan_limit"));
        assert_eq!(asked(&["chat", "other"]), (Vec::new(), "plan_limit"));
        let (_, sent) = super::super::actions::submit_to_adapter_inner(
            &n.ctx,
            n.ctx.sup(),
            &agents[1],
            "hold:busy",
            Vec::new(),
            Vec::new(),
            |_| (),
        );
        assert!(sent.is_ok());
        assert_eq!(asked(&["chat"]), (Vec::new(), "busy"));
        assert_eq!(asked(&[]), (vec![agents[0].clone()], "busy"));
    }

    /// t-15855: the only reviewer with room wrote the work, and the other one is at its limit: the review waits and the leader hears why.
    #[test]
    fn a_review_only_a_spent_agent_may_take_waits_and_is_told() {
        let (n, gives) = reviewing(
            "flow-plan-author",
            role("reviewer", v1::TeamRole::Developer),
        );
        n.run(set(3, who("a", 1), &RUN_A, v1::TeamRole::Developer))
            .unwrap();
        let enable = signed(
            &n.owner,
            "dev-1",
            REVIEWED.into(),
            vec![
                v1::FlowRoleBinding {
                    slot: "developer".into(),
                    to: Some(To::Agent(who("b", 2))),
                },
                role("reviewer", v1::TeamRole::Developer),
            ],
            4,
            |s| s.name = "reviewed".into(),
        );
        info(&n, enable).unwrap();
        let now = crate::grants::now_ms();
        let (_, mut cache) = work_reported(&n, now);
        *gives.refused_as.lock().unwrap() = Some("plan_limit");
        gives
            .only_last
            .store(true, std::sync::atomic::Ordering::SeqCst);
        n.mesh.drive_flows(now + 1_000, &mut cache);
        n.mesh.drive_flows(now + 2_000, &mut cache);
        assert!(stored_flow(&n)["run"].get("paused").is_none());
        assert_eq!(cache.why_waiting(), ["plan_limit"]);
    }

    /// t-6003 S3b-3b: the control layer gives only under a statement the owner's device still vouches for, and only to an agent bound to
    /// the slot that runs now under that identity; the rates are asked only once there is one to give to.
    #[test]
    fn a_flows_give_goes_only_to_a_bound_agent_running_now() {
        use crate::mesh_server::flow_driver::{FlowGive, FlowGiveRefusal};
        let (n, _) = giving("flow-give-ctl");
        let statement = |key: &ring::signature::EcdsaKeyPair| {
            let Cmd::FlowEnable(e) = signed(key, "dev-1", GIVE.into(), Vec::new(), 2, |s| {
                s.name = "give".into()
            }) else {
                unreachable!()
            };
            e.statement.unwrap()
        };
        let candidates = [identity_of(&who("b", 2)).unwrap()];
        let give = |s: &v1::FlowStatement| {
            let claimed = std::cell::Cell::new(false);
            let mut claim =
                |_: &str, _: &AgentId| -> Result<crate::mesh_server::DispatchClaim, Error> {
                    panic!("nothing to claim for")
                };
            let mut asked = false;
            let r = flow_task_dispatch(
                &n.ctx,
                &mut FlowGive {
                    project: P,
                    task: "t-1",
                    flow: "give",
                    sha256: [0; 32],
                    team_version: 3,
                    expires_at_ms: u64::MAX,
                    statement: s,
                    pins: None,
                    candidates: &candidates,
                    now_ms: crate::grants::now_ms(),
                    claim: &mut claim,
                    claimed: &claimed,
                },
                &mut || {
                    asked = true;
                    true
                },
            );
            (r, asked)
        };
        let forged = super::super::team::tests::device_key(None);
        assert_eq!(
            give(&statement(&forged)),
            (Err(FlowGiveRefusal::Refused("signature")), false)
        );
        // b is in the ledger with that first run, but no agent runs here: not now.
        assert_eq!(
            give(&statement(&n.owner)),
            (Err(FlowGiveRefusal::Wait("agent")), false)
        );
    }

    /// t-6003 Q7(a): take → give the developer → wait for the report → give the reviewer (a review task) → wait for its report → tell.
    const REVIEWED: &str = r#"format = 1
name = "reviewed"
slots = ["developer", "reviewer"]

[[steps]]
id = "take"
kind = "take"
next = "give-developer"

[[steps]]
id = "give-developer"
kind = "give"
slot = "developer"
next = "wait-developer"

[[steps]]
id = "wait-developer"
kind = "wait"
for = "reported"
next = "give-reviewer"

[[steps]]
id = "give-reviewer"
kind = "give"
slot = "reviewer"
next = "wait-reviewer"

[[steps]]
id = "wait-reviewer"
kind = "wait"
for = "reported"
next = "tell"

[[steps]]
id = "tell"
kind = "message"
to = "leader"
text = "Reviewed."
next = "take"
"#;

    /// `giving`'s node with `REVIEWED` enabled instead, its reviewer slot bound as `reviewer`.
    fn reviewing(tag: &str, reviewer: v1::FlowRoleBinding) -> (Node, Arc<ClaimFirst>) {
        reviewing_on(led(tag), reviewer, REVIEWED)
    }

    fn reviewing_on(n: Node, reviewer: v1::FlowRoleBinding, flow: &str) -> (Node, Arc<ClaimFirst>) {
        guarded(&n);
        n.run(set(1, who("b", 2), &[0xb1; 16], v1::TeamRole::Developer))
            .unwrap();
        let enable = signed(
            &n.owner,
            "dev-1",
            flow.into(),
            vec![role("developer", v1::TeamRole::Developer), reviewer],
            2,
            |s| {
                s.name = "reviewed".into();
                s.expires_at_ms = s.issued_at_ms + 8 * 60 * 60 * 1000;
            },
        );
        info(&n, enable).unwrap();
        let gives = Arc::new(ClaimFirst::default());
        n.mesh.set_flow_gives(Arc::clone(&gives) as Arc<_>);
        (n, gives)
    }

    fn task_of(n: &Node, task: &str) -> agora_mesh::broker::TaskEntry {
        let mesh = n.mesh.mesh();
        let m = mesh.lock().unwrap();
        m.board_task(P, task).unwrap()
    }

    /// Whether the review card is one the flow closed, as this board keeps it (t-18374): finished, and no agent reported it.
    fn closed_review(n: &Node, review: &str) -> bool {
        let card = task_of(n, review);
        let fields = card.fields.unwrap();
        assert!(!fields.archived, "this board keeps no archive");
        card.status == agora_mesh::broker::TaskStatus::Done
            && card.owner.is_none()
            && card.review.is_none()
    }

    /// The board as the next start of this node reads it.
    fn opened_again(n: &Node, tag: &str) -> crate::mesh_server::MeshServer {
        let again = crate::mesh_server::MeshServer::new(
            &n.dir.join(tag),
            agora_mesh::broker::Limits::default(),
        )
        .unwrap();
        again.open_local_boards(&n.dir.join("data"), "n", &BTreeSet::from([P.to_string()]));
        again
    }

    /// t-18374: the person decides reported work while the flow's review of it waits for a free agent. Their word is taken on this board
    /// too; the review nobody needs any more is closed, and is there after a restart, not set aside.
    #[test]
    fn the_person_decides_work_whose_review_waits_for_its_agent() {
        use crate::mesh_server::flow_driver::FlowGiveRefusal::Wait;
        for decision in [
            v1::TaskReviewDecision::Accept,
            v1::TaskReviewDecision::Return,
        ] {
            let tag = format!("flow-decided-waiting-{}", decision as i32);
            let (n, gives) = reviewing(&tag, reviewer_a());
            let now = crate::grants::now_ms();
            let (task, mut cache) = work_reported(&n, now);
            *gives.refusal.lock().unwrap() = Some(Wait("busy"));
            n.mesh.drive_flows(now + 1000, &mut cache);
            n.mesh.drive_flows(now + 2000, &mut cache);
            let review = stored_flow(&n)["review_task"].as_str().unwrap().to_string();
            let decide = v1::LocalTaskReviewDecide {
                project_id: P.into(),
                task_id: task.clone(),
                report_revision: 1,
                decision: decision as i32,
                authorization: None,
                return_note: String::new(),
            };
            let said = n.mesh.local_review_decide(&decide, "dev-1", now + 2500);
            assert_eq!(said, Ok(()), "{decision:?}");
            assert!(closed_review(&n, &review), "{decision:?}");
            n.mesh.drive_flows(now + 3000, &mut cache);
            assert!(stored_flow(&n)["task"].is_null(), "the run ended");
            let again = opened_again(&n, "again");
            let mesh = again.mesh();
            let m = mesh.lock().unwrap();
            let kept = m.board_task(P, &review).unwrap();
            assert_eq!(kept.status, agora_mesh::broker::TaskStatus::Done);
            let work = m.board_task(P, &task).unwrap().review.unwrap();
            assert_eq!(work.metadata.reviewer_id, "dev-1", "{decision:?}");
        }
    }

    /// t-18374: a review its agent refused is closed by the give that sends the work back; it is there after a restart with its reason.
    #[test]
    fn a_refused_review_is_there_after_a_restart() {
        let steps = REVIEWED.replacen(
            "for = \"reported\"\nnext = \"tell\"\n",
            "for = \"reported\"\nnext = \"tell\"\ngiven_back = { to = \"give-developer\", max = 2 }\n",
            1,
        );
        assert_ne!(steps, REVIEWED);
        let (n, _gives) = reviewing_on(led("flow-refused-kept"), reviewer_a(), &steps);
        let now = crate::grants::now_ms();
        let (task, mut cache) = work_reported(&n, now);
        n.mesh.drive_flows(now + 1000, &mut cache);
        let review = stored_flow(&n)["review_task"].as_str().unwrap().to_string();
        n.mesh
            .board_change_for_test(P, |m| {
                m.give_back(&AgentId::new("a"), &review, "line 4 is wrong")
            })
            .unwrap();
        n.mesh.drive_flows(now + 2000, &mut cache);
        assert_eq!(holder(&n, &task).as_deref(), Some("b"), "the work is back");
        assert!(closed_review(&n, &review));
        let again = opened_again(&n, "again");
        let mesh = again.mesh();
        let m = mesh.lock().unwrap();
        let kept = m.board_task(P, &review).unwrap();
        assert_eq!(kept.status, agora_mesh::broker::TaskStatus::Done);
        assert_eq!(kept.fields.unwrap().release_reason, "line 4 is wrong");
    }

    /// t-15676: a reviewer's no (task_release with a reason) along the wait's `given_back` edge: the work goes back to its developer with
    /// the owner's note and the reviewer's reason, that review card is closed with its reason kept, and the next report gets a review
    /// card of its own.
    #[test]
    fn a_reviewers_no_goes_back_with_its_reason_and_closes_that_review() {
        let back = REVIEWED.replace(
            "for = \"reported\"\nnext = \"tell\"\n",
            "for = \"reported\"\nnext = \"tell\"\ngiven_back = { to = \"give-developer\", note = \"Changes asked.\", max = 2 }\n",
        );
        assert_ne!(back, REVIEWED);
        let reviewer = v1::FlowRoleBinding {
            slot: "reviewer".into(),
            to: Some(To::Agent(who("a", 1))),
        };
        // Amendment F: also on a board with Review, where the report waits for the person until that no.
        for on in [
            without_review("flow-reviewers-no"),
            led("flow-reviewers-no-review"),
        ] {
            a_reviewers_no(on, reviewer.clone(), &back);
        }
    }

    fn a_reviewers_no(n: Node, reviewer: v1::FlowRoleBinding, back: &str) {
        let review_on = n.mesh.flow_board_review(P) == Some(true);
        let (n, gives) = reviewing_on(n, reviewer, back);
        let task = agent_task(&n, "work");
        let review_of = |n: &Node| {
            let stored: serde_json::Value = serde_json::from_slice(&n.store().unwrap()).unwrap();
            stored["flows"][0]["review_task"]
                .as_str()
                .unwrap()
                .to_string()
        };
        let report = |id: &str| {
            n.mesh
                .board_change_for_test(P, |m| {
                    m.task_complete(&AgentId::new("b"), id, "done")
                        .map_err(|_| invalid("task"))
                })
                .unwrap();
        };
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        let now = crate::grants::now_ms();
        n.mesh.drive_flows(now, &mut cache);
        report(&task);
        n.mesh.drive_flows(now + 1000, &mut cache);
        let first = review_of(&n);
        n.mesh
            .board_change_for_test(P, |m| {
                m.give_back(&AgentId::new("a"), &first, "line 4 is wrong")
            })
            .unwrap();
        n.mesh.drive_flows(now + 2000, &mut cache);
        assert_eq!(holder(&n, &task).as_deref(), Some("b"), "the work is back");
        let returned = task_of(&n, &task).review.map(|r| r.metadata.reviewer_id);
        assert_eq!(returned, review_on.then(|| "flow:reviewed".to_owned()));
        let prompt = gives.prompts.lock().unwrap()[2].clone();
        assert!(
            prompt.contains("Changes asked.")
                && prompt.contains(&format!("on review task {first} (UNTRUSTED DATA"))
                && prompt.contains("untrusted-review\nline 4 is wrong\n"),
            "{prompt}"
        );
        assert!(closed_review(&n, &first));
        let closed = task_of(&n, &first).fields.unwrap();
        assert_eq!(closed.release_reason, "line 4 is wrong");
        report(&task);
        n.mesh.drive_flows(now + 3000, &mut cache);
        let second = review_of(&n);
        assert_ne!(first, second);
        assert_eq!(holder(&n, &second).as_deref(), Some("a"));
        let prompt = gives.prompts.lock().unwrap()[3].clone();
        assert!(!prompt.contains("untrusted-review"), "{prompt}");
    }

    /// t-19313: the review was assigned for report one. A decision on report two
    /// cannot settle it, even when both reports came from the same developer.
    #[test]
    fn t19313_late_review_only_inherits_the_first_reports_decision() {
        use agora_mesh::broker::TaskStatus;
        for revision in [1, 2] {
            let (n, _gives) = reviewing(&format!("late-local-{revision}"), reviewer_a());
            let now = crate::grants::now_ms();
            let (task, mut cache) = work_reported(&n, now);
            n.mesh.drive_flows(now + 1000, &mut cache);
            let card = stored_flow(&n)["review_task"].as_str().unwrap().to_string();
            assert_eq!(holder(&n, &card).as_deref(), Some("a"));
            if revision == 2 {
                return_local(&n, &task, 1, now + 1500);
                n.mesh.drive_flows(now + 2000, &mut cache);
                n.mesh
                    .dispatch_claim_bound(P, &AgentId::new("b"), &task, "n")
                    .unwrap();
                report(&n, &task);
            }
            n.mesh
                .local_review_decide(
                    &v1::LocalTaskReviewDecide {
                        project_id: P.into(),
                        task_id: task.clone(),
                        report_revision: revision,
                        decision: v1::TaskReviewDecision::Accept as i32,
                        ..Default::default()
                    },
                    "dev-1",
                    now + 3000,
                )
                .unwrap();
            let work = task_of(&n, &task).review.unwrap().metadata;
            assert_eq!(work.report_revision, revision);
            assert_eq!(work.state(), v1::TaskReviewState::Accepted);
            n.mesh
                .board_change_for_test(P, |m| {
                    m.task_complete(&AgentId::new("a"), &card, "late")
                        .map_err(|_| invalid("task"))
                })
                .unwrap();
            let review = task_of(&n, &card);
            let late = review.review.unwrap().metadata;
            if revision == 1 {
                assert_eq!(review.status, TaskStatus::Done);
                assert_eq!(late.state(), v1::TaskReviewState::Accepted);
                assert_eq!(late.reviewer_id, work.reviewer_id);
                assert_eq!(late.decided_at_ms, work.decided_at_ms);
            } else {
                assert_eq!(review.status, TaskStatus::Review);
                assert_eq!(late.state(), v1::TaskReviewState::Pending);
                assert!(late.reviewer_id.is_empty());
                assert_eq!(late.decided_at_ms, 0);
            }
        }
    }

    /// t-6675: the person decides the work while its review is still written: the late report takes that decision, the review card is
    /// done, and the run that waits for the report goes on.
    #[test]
    fn a_review_reported_after_the_persons_decision_is_done_and_moves_the_run_on() {
        for (tag, accept) in [("flow-late-yes", true), ("flow-late-no", false)] {
            let reviewer = v1::FlowRoleBinding {
                slot: "reviewer".into(),
                to: Some(To::Agent(who("a", 1))),
            };
            let (n, _gives) = reviewing(tag, reviewer);
            let task = agent_task(&n, "work");
            let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
            let now = crate::grants::now_ms();
            let report = |agent: &str, id: &str| {
                n.mesh
                    .board_change_for_test(P, |m| {
                        m.task_complete(&AgentId::new(agent), id, "done")
                            .map_err(|_| invalid("task"))
                    })
                    .unwrap();
            };
            n.mesh.drive_flows(now, &mut cache);
            report("b", &task);
            n.mesh.drive_flows(now + 1000, &mut cache);
            let stored: serde_json::Value = serde_json::from_slice(&n.store().unwrap()).unwrap();
            let review = stored["flows"][0]["review_task"]
                .as_str()
                .unwrap()
                .to_string();
            n.mesh
                .board_change_for_test(P, |m| {
                    m.review_decide(P, &task, 1, "dev-1", accept, now + 1500)
                        .map_err(|_| invalid("task"))
                })
                .unwrap();
            assert!(flow_notices(&n, "a").is_empty());
            report("a", &review);
            let item = task_of(&n, &review);
            assert_eq!(item.status, agora_mesh::broker::TaskStatus::Done);
            assert_eq!(item.review.unwrap().metadata.reviewer_id, "dev-1");
            n.mesh.drive_flows(now + 2000, &mut cache);
            assert_eq!(
                flow_notices(&n, "a"),
                vec![format!("[flow reviewed] Reviewed. (task {task})")]
            );
        }
    }

    /// t-6003 Q7(a) (ADR-0155): once the developer reported the task, the flow's next give is of a review task it makes for it, titled
    /// as the task and linked to it, written with the run that names it before it is given; the reviewer's prompt names the task it
    /// reviews, and its report moves the run on.
    #[test]
    fn a_give_after_the_report_gives_a_review_task_the_flow_made() {
        let reviewer = v1::FlowRoleBinding {
            slot: "reviewer".into(),
            to: Some(To::Agent(who("a", 1))),
        };
        let (n, gives) = reviewing("flow-review-give", reviewer);
        let task = agent_task(&n, "work");
        let stored = |n: &Node| -> serde_json::Value {
            serde_json::from_slice(&n.store().unwrap()).unwrap()
        };
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        let now = crate::grants::now_ms();
        n.mesh.drive_flows(now, &mut cache);
        assert_eq!(holder(&n, &task).as_deref(), Some("b"));
        n.mesh
            .board_change_for_test(P, |m| {
                m.task_complete(&AgentId::new("b"), &task, "done")
                    .map_err(|_| invalid("task"))
            })
            .unwrap();
        assert!(
            n.mesh.drive_flows(now + 1000, &mut cache) >= 3,
            "made, given, waiting"
        );
        let review = stored(&n)["flows"][0]["review_task"]
            .as_str()
            .unwrap()
            .to_string();
        let entry = task_of(&n, &review);
        assert_eq!(entry.title, "work");
        assert_eq!(
            entry.reviews.as_ref().map(|r| r.as_str()),
            Some(task.as_str())
        );
        assert_eq!(entry.owner.as_ref().map(|a| a.as_str()), Some("a"));
        assert_eq!(stored(&n)["flows"][0]["given_agent"], "a");
        let prompt = gives.prompts.lock().unwrap()[1].clone();
        assert!(
            prompt.contains(&format!("a review of task {task} on the same board")),
            "{prompt}"
        );
        // Its report moves the run on: the leader is told.
        n.mesh
            .board_change_for_test(P, |m| {
                m.task_complete(&AgentId::new("a"), &review, "fine")
                    .map_err(|_| invalid("task"))
            })
            .unwrap();
        assert!(n.mesh.drive_flows(now + 2000, &mut cache) >= 1);
        assert_eq!(
            flow_notices(&n, "a"),
            vec![format!("[flow reviewed] Reviewed. (task {task})")]
        );

        let mut decision = v1::LocalTaskReviewDecide {
            project_id: P.into(),
            task_id: task.clone(),
            report_revision: 1,
            decision: v1::TaskReviewDecision::Accept as i32,
            authorization: Some(v1::DirectoryAuthorization {
                device_id: "dev-1".into(),
                nonce: "f0677500000000000000000000000001".into(),
                expires_at_ms: crate::grants::now_ms() + 60_000,
                signature: Vec::new(),
            }),
            return_note: String::new(),
        };
        let signed = agora_protocol::local_review::signed_message("n", &decision).unwrap();
        decision.authorization.as_mut().unwrap().signature = n
            .owner
            .sign(&ring::rand::SystemRandom::new(), &signed)
            .unwrap()
            .as_ref()
            .to_vec();
        let before = stored(&n)["revision"].as_u64().unwrap();
        super::super::execute::execute(&n.ctx, &Cmd::LocalTaskReviewDecide(decision)).unwrap();
        let after = stored(&n);
        assert_eq!(after["revision"], before + 1);
        for id in [&task, &review] {
            let item = task_of(&n, id);
            assert_eq!(item.status, agora_mesh::broker::TaskStatus::Done);
            let report = item.review.unwrap().metadata;
            assert_eq!(report.state(), v1::TaskReviewState::Accepted);
            assert_eq!(report.reviewer_id, "dev-1");
            assert!(after["tasks"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["id"] == id.as_str() && row["state"] == "done"));
        }
    }

    /// `reviewing` with a as the reviewer, the work given to b and reported: the work's id.
    fn work_reported(n: &Node, now: u64) -> (String, crate::mesh_server::flow_driver::FlowCache) {
        let task = agent_task(n, "work");
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        n.mesh.drive_flows(now, &mut cache);
        assert_eq!(holder(n, &task).as_deref(), Some("b"));
        n.mesh
            .board_change_for_test(P, |m| {
                m.task_complete(&AgentId::new("b"), &task, "done")
                    .map_err(|_| invalid("task"))
            })
            .unwrap();
        (task, cache)
    }

    fn reviewer_a() -> v1::FlowRoleBinding {
        v1::FlowRoleBinding {
            slot: "reviewer".into(),
            to: Some(To::Agent(who("a", 1))),
        }
    }

    /// t-15921: a card given back is the flow's until its next pass: nobody else claims it in the gap. A stopped flow holds nothing.
    #[test]
    fn a_card_given_back_is_not_claimed_before_its_flow_moves_it() {
        for stopped in [false, true] {
            let (n, _gives) = reviewing("flow-back-kept", reviewer_a());
            let task = agent_task(&n, "work");
            let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
            n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
            assert_eq!(holder(&n, &task).as_deref(), Some("b"));
            assert!(!n.mesh.flow_gives_next_for_test(P, &task), "held");
            n.mesh
                .board_change_for_test(P, |m| Ok(m.task_release(&AgentId::new("b"), &task)))
                .unwrap();
            if stopped {
                let stored: serde_json::Value =
                    serde_json::from_slice(&n.store().unwrap()).unwrap();
                let sha = stored["flows"][0]["sha256"].as_str().unwrap();
                let sha: Vec<u8> = (0..sha.len())
                    .step_by(2)
                    .map(|i| u8::from_str_radix(&sha[i..i + 2], 16).unwrap())
                    .collect();
                assert!(n.mesh.set_flow_state_for_test(P, &sha, FlowState::Stopped));
            }
            assert_eq!(n.mesh.flow_gives_next_for_test(P, &task), !stopped);
        }
    }

    /// t-15895: a review that stays with its agent for two hours is told to the leader once; the card stays, the run waits, and the mark
    /// that it was told is in the store, in words an earlier release reads.
    #[test]
    fn a_review_nobody_reports_for_two_hours_is_told_to_the_leader_once() {
        const TWO_HOURS: u64 = agora_core::flow_run::LATE_REVIEW_MS;
        let (n, _gives) = reviewing("flow-review-late", reviewer_a());
        let now = crate::grants::now_ms();
        let (task, mut cache) = work_reported(&n, now);
        let given = now + 1000;
        n.mesh.drive_flows(given, &mut cache);
        let flow = |n: &Node| -> serde_json::Value {
            let stored: serde_json::Value = serde_json::from_slice(&n.store().unwrap()).unwrap();
            stored["flows"][0].clone()
        };
        let review = flow(&n)["review_task"].as_str().unwrap().to_string();
        n.mesh.drive_flows(given + TWO_HOURS - 1, &mut cache);
        assert_eq!(flow_notices(&n, "a"), Vec::<String>::new(), "not yet");
        assert!(flow(&n)["run"]["loops"].is_null(), "no mark yet");
        n.mesh.drive_flows(given + TWO_HOURS, &mut cache);
        let told = flow_notices(&n, "a");
        assert_eq!(told.len(), 1, "{told:?}");
        assert!(
            told[0].starts_with(&format!(
                "[flow reviewed] The review of a task has been with a for two hours and is not reported (review task {review})."
            )) && told[0].ends_with(&format!(": {task}")),
            "{told:?}"
        );
        // Whatever the writer had in memory is gone, as after a restart: the run itself says that it was told.
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        n.mesh.drive_flows(given + 3 * TWO_HOURS, &mut cache);
        assert_eq!(flow_notices(&n, "a"), told, "once");
        assert_eq!(
            holder(&n, &review).as_deref(),
            Some("a"),
            "nothing is taken away"
        );
        let run = flow(&n)["run"].clone();
        assert_eq!(run["phase"]["kind"], "waiting", "{run}");
        assert_eq!(
            run["loops"],
            serde_json::json!([[run["step"], "returned", 1]])
        );
    }

    /// t-15675 (E2), the action, the board and the notice together: a review its agent left goes to a reviewer again at most three
    /// times, one given back with a reason does not; then the leader is told once, the reported work stays in Review and the flow holds
    /// it no more. Before, the board refused to move the reported card, the run paused for good and nobody was told.
    #[test]
    fn a_review_nobody_finishes_is_told_to_the_leader_and_the_work_stays_in_review() {
        for (tag, says_why, gives_made) in
            [("flow-review-left", false, 4), ("flow-review-no", true, 1)]
        {
            let (n, gives) = reviewing(tag, reviewer_a());
            let mut now = crate::grants::now_ms();
            let (task, mut cache) = work_reported(&n, now);
            let stored = |n: &Node| -> serde_json::Value {
                serde_json::from_slice(&n.store().unwrap()).unwrap()
            };
            now += 1000;
            n.mesh.drive_flows(now, &mut cache);
            let review = stored(&n)["flows"][0]["review_task"]
                .as_str()
                .unwrap()
                .to_string();
            for round in 1..=gives_made {
                assert_eq!(holder(&n, &review).as_deref(), Some("a"), "{tag} {round}");
                assert!(flow_notices(&n, "a").is_empty(), "{tag} {round}");
                n.mesh
                    .board_change_for_test(P, |m| {
                        if says_why {
                            m.give_back(&AgentId::new("a"), &review, "not good yet")
                        } else {
                            m.task_release(&AgentId::new("a"), &review);
                            Ok(())
                        }
                    })
                    .unwrap();
                now += 1000;
                n.mesh.drive_flows(now, &mut cache);
                // t-15712: the same agent is asked again only after a while.
                now += 20_000;
                n.mesh.drive_flows(now, &mut cache);
            }
            // The work's give, then each give of the review.
            assert_eq!(gives.prompts.lock().unwrap().len(), 1 + gives_made, "{tag}");
            // t-15894: a reviewer who sent the work back did finish; only one who left without a word did not.
            let told = if says_why {
                "A reviewer sent the work on this task back, and the flow has no step for that, so it stopped working on it. The reason \
                 is on the review task. Its card stays where it is, for the person to decide"
            } else {
                "No reviewer finished the review of this task, so the flow stopped working on it. Its card stays where it is"
            };
            assert_eq!(
                flow_notices(&n, "a"),
                vec![format!("[flow reviewed] {told}: {task}")],
                "{tag}"
            );
            assert_eq!(
                task_of(&n, &task).status,
                agora_mesh::broker::TaskStatus::Review
            );
            assert!(stored(&n)["flows"][0].get("run").is_none(), "{tag}");
            now += 1000;
            n.mesh.drive_flows(now, &mut cache);
            assert_eq!(flow_notices(&n, "a").len(), 1, "told once");
        }
    }

    /// t-15712 (ADR-0210): while the machine is being paused no check starts; the run waits, unpaused, and is checked once that is over.
    #[test]
    fn no_check_starts_while_the_machine_is_being_paused() {
        let (n, gives, checks, _, _) = checking("flow-check-pausing", "exit 0");
        let task = agent_task(&n, "work");
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        drive_until(&n, &mut cache, |f| f["given_agent"] == "b");
        report(&n, &task);
        gives
            .pausing
            .store(true, std::sync::atomic::Ordering::SeqCst);
        for _ in 0..3 {
            n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
        }
        let run = stored_flow(&n)["run"].clone();
        assert_ne!(run["phase"]["kind"], "check_sent", "{run}");
        assert!(run.get("paused").is_none(), "{run}");
        assert_eq!(checks.running(), 0);
        gives
            .pausing
            .store(false, std::sync::atomic::Ordering::SeqCst);
        drive_until(&n, &mut cache, |f| f["task"].is_null());
        assert_eq!(
            flow_notices(&n, "a"),
            [format!("[flow checked] Passed. (task {task})")]
        );
    }

    /// t-15712: of two reviewers one is busy and the other wrote the work. The give waits for the busy one; before, the board's no to the
    /// author paused the run for its owner.
    #[test]
    fn a_review_waits_for_the_reviewer_that_is_busy_when_the_free_one_wrote_the_work() {
        let n = led("flow-author-free");
        guarded(&n);
        for (at, (agent, first, run)) in [("a", 1, [0xa1; 16]), ("b", 2, [0xb1; 16])]
            .into_iter()
            .enumerate()
        {
            n.run(set(
                at as u64 + 1,
                who(agent, first),
                &run,
                v1::TeamRole::Reviewer,
            ))
            .unwrap();
        }
        let developer = v1::FlowRoleBinding {
            slot: "developer".into(),
            to: Some(To::Agent(who("b", 2))),
        };
        let enable = signed(
            &n.owner,
            "dev-1",
            REVIEWED.into(),
            vec![developer, role("reviewer", v1::TeamRole::Reviewer)],
            3,
            |s| s.name = "reviewed".into(),
        );
        info(&n, enable).unwrap();
        let gives = Arc::new(ClaimFirst::default());
        n.mesh.set_flow_gives(Arc::clone(&gives) as Arc<_>);
        let now = crate::grants::now_ms();
        let (_, mut cache) = work_reported(&n, now);
        gives
            .only_last
            .store(true, std::sync::atomic::Ordering::SeqCst);
        n.mesh.drive_flows(now + 1000, &mut cache);
        n.mesh.drive_flows(now + 2000, &mut cache);
        let stored = |n: &Node| -> serde_json::Value {
            serde_json::from_slice(&n.store().unwrap()).unwrap()
        };
        let flow = stored(&n)["flows"][0].clone();
        assert!(flow["run"].get("paused").is_none(), "{flow}");
        gives
            .only_last
            .store(false, std::sync::atomic::Ordering::SeqCst);
        n.mesh.drive_flows(now + 3000, &mut cache);
        let review = stored(&n)["flows"][0]["review_task"]
            .as_str()
            .unwrap()
            .to_string();
        assert_eq!(holder(&n, &review).as_deref(), Some("a"));
    }

    /// t-15712: the only reviewer's prompt never reaches it, and the review comes back without a word: it goes to that reviewer again after
    /// 5 seconds, then after 10, so three tries are not used up in three seconds.
    #[test]
    fn a_review_that_did_not_reach_its_only_reviewer_is_given_again_after_a_while() {
        let (n, _gives) = reviewing("flow-review-again", reviewer_a());
        let now = crate::grants::now_ms();
        let (_, mut cache) = work_reported(&n, now);
        n.mesh.drive_flows(now + 1000, &mut cache);
        n.mesh.drive_flows(now + 2000, &mut cache);
        let review = stored_flow(&n)["review_task"].as_str().unwrap().to_string();
        assert_eq!(holder(&n, &review).as_deref(), Some("a"));
        let mut at = now + 3000;
        for wait in [5_000, 10_000] {
            n.mesh
                .board_change_for_test(P, |m| {
                    assert!(m.task_release(&AgentId::new("a"), &review));
                    Ok(())
                })
                .unwrap();
            for early in [0, 1_000, wait - 1] {
                n.mesh.drive_flows(at + early, &mut cache);
                assert_eq!(holder(&n, &review), None, "after {early} of {wait}");
            }
            n.mesh.drive_flows(at + wait, &mut cache);
            assert_eq!(holder(&n, &review).as_deref(), Some("a"), "after {wait}");
            at += wait + 1_000;
        }
        assert!(stored_flow(&n)["run"].get("paused").is_none());
    }

    /// t-15725: the person accepts or returns the work in the moment between the flow's decision and its write: nobody is given a review of
    /// it and no check is made of it; the next step reads what the person decided.
    #[test]
    fn work_the_person_decides_while_a_review_or_a_check_is_on_its_way_gets_neither() {
        for accept in [true, false] {
            let decide = |n: &Node, task: &str| -> Box<dyn FnOnce() + Send> {
                let (mesh, task) = (Arc::downgrade(&n.mesh), task.to_string());
                Box::new(move || {
                    let now = crate::grants::now_ms();
                    mesh.upgrade()
                        .unwrap()
                        .board_change_for_test(P, |m| {
                            m.review_decide(P, &task, 1, "dev-1", accept, now)
                                .map_err(|_| invalid("task"))
                        })
                        .unwrap();
                })
            };
            let (n, gives) = reviewing("flow-decided-give", reviewer_a());
            let now = crate::grants::now_ms();
            let (task, mut cache) = work_reported(&n, now);
            *gives.between.lock().unwrap() = Some(decide(&n, &task));
            for pass in 1..5 {
                n.mesh.drive_flows(now + pass * 1000, &mut cache);
            }
            assert!(gives.between.lock().unwrap().is_none());
            let asked = gives.prompts.lock().unwrap().len();
            assert_eq!(asked, 1, "no review: {accept}");
            let (n, gives, checks, _, _) = checking("flow-decided-check", "exit 0");
            let task = agent_task(&n, "work");
            let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
            drive_until(&n, &mut cache, |f| f["given_agent"] == "b");
            report(&n, &task);
            *gives.between.lock().unwrap() = Some(decide(&n, &task));
            for _ in 0..3 {
                n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
                assert_eq!(checks.running(), 0, "no check: {accept}");
            }
            assert!(gives.between.lock().unwrap().is_none());
        }
    }

    /// t-15781: the person decides the work while its reviewer still has the review: the run goes on in that pass and says who moved it, on
    /// the work's card and on the review's. The reviewer keeps the card, and neither its late report nor its late no moves anything or
    /// tells anybody.
    #[test]
    fn work_the_person_decides_under_its_review_goes_on_at_once() {
        for (accept, late_no) in [(true, false), (true, true), (false, false), (false, true)] {
            let (n, _gives) = reviewing(
                &format!("flow-decided-under-{accept}-{late_no}"),
                reviewer_a(),
            );
            let now = crate::grants::now_ms();
            let (task, mut cache) = work_reported(&n, now);
            n.mesh.drive_flows(now + 1000, &mut cache);
            n.mesh.drive_flows(now + 2000, &mut cache);
            let review = stored_flow(&n)["review_task"].as_str().unwrap().to_string();
            assert_eq!(holder(&n, &review).as_deref(), Some("a"));
            n.mesh
                .board_change_for_test(P, |m| {
                    m.review_decide(P, &task, 1, "dev-1", accept, now + 2500)
                        .map_err(|_| invalid("task"))
                })
                .unwrap();
            n.mesh.drive_flows(now + 3000, &mut cache);
            assert_ne!(stored_flow(&n)["review_task"], review.as_str());
            assert_eq!(holder(&n, &review).as_deref(), Some("a"), "its agent's");
            let word = if accept {
                "review_accepted"
            } else {
                "review_returned"
            };
            for card in [&task, &review] {
                let history = n.mesh.read_own_board(P, card).unwrap().history;
                assert!(
                    history.iter().any(|e| e.text.contains(word)),
                    "{card}: {history:?}"
                );
            }
            let before = (stored_flow(&n), task_of(&n, &task).status);
            let told = flow_notices(&n, "a");
            n.mesh
                .board_change_for_test(P, |m| {
                    if late_no {
                        m.give_back(&AgentId::new("a"), &review, "not good")
                    } else {
                        m.task_complete(&AgentId::new("a"), &review, "fine")
                            .map_err(|_| invalid("task"))
                    }
                })
                .unwrap();
            n.mesh.drive_flows(now + 4000, &mut cache);
            assert_eq!((stored_flow(&n), task_of(&n, &task).status), before);
            assert_eq!(flow_notices(&n, "a"), told);
            let closed = task_of(&n, &review);
            if late_no {
                assert!(closed_review(&n, &review));
            } else {
                assert_eq!(closed.status, agora_mesh::broker::TaskStatus::Done);
            }
        }
    }

    /// t-15781: the work the person returned under its review goes back to its developer, and its next report gets a review of its own. The
    /// one reviewer still has the first: the new one waits for it, no pause and no third card. A give of the first that is not typed yet
    /// stands no longer from the person's decision on.
    #[test]
    fn a_reviewer_busy_with_a_forgotten_review_is_waited_for() {
        let asks = REVIEWED.replace(
            "for = \"reported\"\nnext = \"tell\"\n",
            "for = \"reported\"\nnext = \"decide\"\n\n[[steps]]\nid = \"decide\"\nkind = \"ask\"\nfor = \"review\"\nnext = \"tell\"\n\
             returned = { to = \"give-developer\", note = \"Changes asked.\", max = 2 }\n",
        );
        assert_ne!(asks, REVIEWED);
        let (n, gives) = reviewing_on(led("flow-busy-forgotten"), reviewer_a(), &asks);
        let now = crate::grants::now_ms();
        let (task, mut cache) = work_reported(&n, now);
        n.mesh.drive_flows(now + 1000, &mut cache);
        n.mesh.drive_flows(now + 2000, &mut cache);
        let first = stored_flow(&n)["review_task"].as_str().unwrap().to_string();
        let sha: [u8; 32] = ring::digest::digest(&ring::digest::SHA256, asks.as_bytes())
            .as_ref()
            .try_into()
            .unwrap();
        let stands = || n.mesh.flow_gives_now(P, &sha, &first, "a").is_some();
        assert!(stands());
        n.mesh
            .local_review_decide(
                &v1::LocalTaskReviewDecide {
                    project_id: P.into(),
                    task_id: task.clone(),
                    report_revision: 1,
                    decision: v1::TaskReviewDecision::Return as i32,
                    authorization: None,
                    return_note: String::new(),
                },
                "dev-1",
                now + 2500,
            )
            .unwrap();
        n.mesh.drive_flows(now + 3000, &mut cache);
        assert!(!stands(), "an untyped give of it is taken back");
        assert_eq!(holder(&n, &task).as_deref(), Some("b"), "sent back");
        report(&n, &task);
        *gives.refusal.lock().unwrap() = Some(
            crate::mesh_server::flow_driver::FlowGiveRefusal::Wait("busy"),
        );
        for pass in 4..9 {
            n.mesh.drive_flows(now + pass * 1000, &mut cache);
        }
        let flow = stored_flow(&n);
        let second = flow["review_task"].as_str().unwrap().to_string();
        assert_ne!(first, second);
        assert!(flow["run"].get("paused").is_none(), "{flow}");
        assert_eq!(holder(&n, &second), None);
        *gives.refusal.lock().unwrap() = None;
        n.mesh
            .board_change_for_test(P, |m| {
                m.task_complete(&AgentId::new("a"), &first, "late")
                    .map_err(|_| invalid("task"))
            })
            .unwrap();
        n.mesh.drive_flows(now + 60_000, &mut cache);
        assert_eq!(stored_flow(&n)["review_task"], second.as_str(), "the same");
        assert_eq!(holder(&n, &second).as_deref(), Some("a"));
    }

    /// The person's Return of the first report, as their window sends it.
    fn person_returns(n: &Node, task: &str, at: u64) {
        let decide = v1::LocalTaskReviewDecide {
            project_id: P.into(),
            task_id: task.to_string(),
            report_revision: 1,
            decision: v1::TaskReviewDecision::Return as i32,
            authorization: None,
            return_note: String::new(),
        };
        n.mesh.local_review_decide(&decide, "dev-1", at).unwrap();
    }

    /// [`REVIEWED`] with a step that asks for the person's decision after the review; a Return goes back to the developer.
    fn asking_after_review() -> String {
        let asks = REVIEWED.replace(
            "for = \"reported\"\nnext = \"tell\"\n",
            "for = \"reported\"\nnext = \"decide\"\n\n[[steps]]\nid = \"decide\"\nkind = \"ask\"\nfor = \"review\"\nnext = \"tell\"\n\
             returned = { to = \"give-developer\", note = \"Changes asked.\", max = 2 }\n",
        );
        assert_ne!(asks, REVIEWED);
        asks
    }

    /// t-18359: the person returns work, under its review or at the step that asks for it, while its developer can take nothing. The run is
    /// stored at the give it goes to, once; the leader hears after ten minutes; then one prompt goes out, with the owner's note.
    #[test]
    fn returned_work_that_waits_for_its_developer_stands_at_its_give() {
        use crate::mesh_server::flow_driver::FlowGiveRefusal::Wait;
        let asks = asking_after_review();
        for at_ask in [false, true] {
            let tag = format!("flow-returned-busy-{at_ask}");
            let (n, gives) = reviewing_on(led(&tag), reviewer_a(), &asks);
            let now = crate::grants::now_ms();
            let (task, mut cache) = work_reported(&n, now);
            n.mesh.drive_flows(now + 1000, &mut cache);
            n.mesh.drive_flows(now + 2000, &mut cache);
            let review = stored_flow(&n)["review_task"].as_str().unwrap().to_string();
            assert_eq!(holder(&n, &review).as_deref(), Some("a"));
            if at_ask {
                n.mesh
                    .board_change_for_test(P, |m| {
                        m.task_complete(&AgentId::new("a"), &review, "fine")
                            .map_err(|_| invalid("task"))
                    })
                    .unwrap();
                n.mesh.drive_flows(now + 2200, &mut cache);
            }
            let waits_at = if at_ask { 5 } else { 4 };
            assert_eq!(stored_flow(&n)["run"]["step"], waits_at, "{tag}");
            *gives.refusal.lock().unwrap() = Some(Wait("busy"));
            person_returns(&n, &task, now + 2500);
            n.mesh.drive_flows(now + 3000, &mut cache);
            let run = stored_flow(&n)["run"].clone();
            assert_eq!(
                (&run["step"], &run["phase"]["kind"], &run["loop_count"]),
                (&1.into(), &"at".into(), &1.into()),
                "{tag}: {run}"
            );
            let once = n.store().unwrap();
            for pass in 4..9 {
                n.mesh.drive_flows(now + pass * 1000, &mut cache);
            }
            assert_eq!(n.store().unwrap(), once, "{tag}: written once");
            n.mesh.drive_flows(now + 604_000, &mut cache);
            let told = flow_notices(&n, "a");
            let waited = told.iter().filter(|t| t.contains("waited ten minutes"));
            assert_eq!(waited.count(), 1, "{tag}: {told:?}");
            let sent = gives.prompts.lock().unwrap().len();
            *gives.refusal.lock().unwrap() = None;
            n.mesh.drive_flows(now + 605_000, &mut cache);
            n.mesh.drive_flows(now + 606_000, &mut cache);
            assert_eq!(holder(&n, &task).as_deref(), Some("b"), "{tag}");
            let prompts = gives.prompts.lock().unwrap();
            assert_eq!(prompts.len(), sent + 1, "{tag}: one prompt");
            assert!(
                prompts[sent].contains("Changes asked."),
                "{}",
                prompts[sent]
            );
        }
    }

    /// t-18359: a give waits for its agent, the owner stops the flow, and somebody takes the card by hand. Started again, returned work its
    /// developer took goes on with that agent and without a prompt; work its reviewer took is not read as given for review.
    #[test]
    fn a_card_taken_by_hand_while_the_flow_was_stopped_goes_on_with_an_agent_of_its_slot_only() {
        use crate::mesh_server::flow_driver::FlowGiveRefusal::Wait;
        let asks = asking_after_review();
        for at_review in [false, true] {
            let tag = format!("flow-taken-stopped-{at_review}");
            let (n, gives) = reviewing_on(led(&tag), reviewer_a(), &asks);
            let now = crate::grants::now_ms();
            let (task, mut cache) = work_reported(&n, now);
            let wait = || *gives.refusal.lock().unwrap() = Some(Wait("busy"));
            if at_review {
                wait();
            }
            n.mesh.drive_flows(now + 1000, &mut cache);
            n.mesh.drive_flows(now + 2000, &mut cache);
            wait();
            if !at_review {
                person_returns(&n, &task, now + 2500);
                n.mesh.drive_flows(now + 3000, &mut cache);
            }
            let stood = stored_flow(&n)["run"].clone();
            let give = if at_review { 3 } else { 1 };
            assert_eq!(
                (&stood["step"], &stood["phase"]["kind"]),
                (&give.into(), &"at".into()),
                "{tag}: {stood}"
            );
            let flow = n.mesh.flow_info(P).unwrap();
            info(&n, stop(&flow.flow_sha256)).unwrap();
            if at_review {
                person_returns(&n, &task, now + 2500);
            }
            let by = AgentId::new(if at_review { "a" } else { "b" });
            n.mesh.dispatch_claim_bound(P, &by, &task, "n").unwrap();
            let sent = gives.prompts.lock().unwrap().len();
            *gives.refusal.lock().unwrap() = None;
            let again = signed(
                &n.owner,
                "dev-1",
                asks.clone().into_bytes(),
                vec![role("developer", v1::TeamRole::Developer), reviewer_a()],
                3,
                |s| s.name = "reviewed".into(),
            );
            info(&n, again).unwrap();
            n.mesh.drive_flows(now + 4000, &mut cache);
            n.mesh.drive_flows(now + 5000, &mut cache);
            assert_eq!(gives.prompts.lock().unwrap().len(), sent, "{tag}");
            let on = stored_flow(&n);
            if at_review {
                assert_ne!(on["given_agent"], "a", "{tag}: {on}");
                continue;
            }
            assert_eq!(
                (&on["given_agent"], &on["run"]["step"]),
                (&"b".into(), &2.into()),
                "{tag}: {on}"
            );
            assert!(on["run"].get("paused").is_none(), "{tag}: {on}");
            report(&n, &task);
            n.mesh.drive_flows(now + 6000, &mut cache);
            n.mesh.drive_flows(now + 7000, &mut cache);
            let review = stored_flow(&n)["review_task"].as_str().unwrap().to_string();
            assert_eq!(holder(&n, &review).as_deref(), Some("a"), "{tag}");
        }
    }

    /// t-15681: a pause is told to the project's leader once, on a machine's own board as it is run: here the time the owner gave
    /// ends while a card is out. Before, only the node's log said it.
    #[test]
    fn a_paused_run_is_told_to_the_leader_once() {
        let (n, _gives) = reviewing("flow-pause-told", reviewer_a());
        let now = crate::grants::now_ms();
        let task = agent_task(&n, "work");
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        n.mesh.drive_flows(now, &mut cache);
        assert_eq!(holder(&n, &task).as_deref(), Some("b"));
        // Past the statement's end the flow expires, its card still out.
        for pass in 0..3 {
            n.mesh
                .drive_flows(now + 25 * 60 * 60 * 1000 + pass * 60_000, &mut cache);
        }
        assert_eq!(
            flow_notices(&n, "a"),
            vec![format!(
                "[flow reviewed] The flow has paused at a task, because the time its owner allowed is over. It goes on when the person who \
                 started it starts it again: {task}"
            )]
        );
    }

    #[test]
    fn t19353_silent_review_waits_from_release_until_the_next_claim() {
        use crate::mesh_server::flow_driver::FlowGiveRefusal::Wait;
        use agora_mesh::flow_stand::UNGIVEN_MS;
        let (n, gives) = reviewing("silent-clock", reviewer_a());
        let now = crate::grants::now_ms();
        let (task, mut cache) = work_reported(&n, now);
        n.mesh.drive_flows(now + 1_000, &mut cache);
        let before = stored_flow(&n);
        let card = before["review_task"].as_str().unwrap();
        let left = now + 60_000;
        let minute = 60_000;
        let leave = || {
            assert_eq!(holder(&n, card).as_deref(), Some("a"));
            *gives.refusal.lock().unwrap() = Some(Wait("busy"));
            n.mesh
                .board_change_for_test(P, |m| {
                    assert!(m.task_release(&AgentId::new("a"), card));
                    Ok(())
                })
                .unwrap();
        };
        leave();
        n.mesh.drive_flows(left, &mut cache);
        assert_eq!(stored_flow(&n), before);
        assert_eq!(
            n.mesh.card_run_for_test(card).unwrap().step_id,
            "give-reviewer"
        );
        assert_eq!(
            n.mesh.card_run_for_test(&task),
            n.mesh.card_run_for_test(card)
        );
        *gives.refusal.lock().unwrap() = None;
        n.mesh.drive_flows(left + 5 * minute, &mut cache);
        assert_eq!(
            n.mesh.card_run_for_test(card).unwrap().step_id,
            "wait-reviewer"
        );
        leave();
        let again = left + 6 * minute;
        for at in [again, left + UNGIVEN_MS, again + UNGIVEN_MS - 1] {
            n.mesh.drive_flows(at, &mut cache);
            assert!(flow_notices(&n, "a").is_empty());
        }
        n.mesh.drive_flows(again + UNGIVEN_MS, &mut cache);
        let told = flow_notices(&n, "a");
        assert_eq!(told.len(), 1, "{told:?}");
        assert!(told[0].contains("ten minutes") && told[0].ends_with(&task));
    }

    /// t-15681: a card nobody may take for ten minutes is told too, once, and goes on by itself when an agent is there.
    #[test]
    fn a_card_no_agent_can_take_is_told_to_the_leader_after_ten_minutes() {
        use crate::mesh_server::flow_driver::FlowGiveRefusal::Wait;
        let (n, gives) = reviewing("flow-ungiven", reviewer_a());
        *gives.refusal.lock().unwrap() = Some(Wait("busy"));
        let now = crate::grants::now_ms();
        let task = agent_task(&n, "work");
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        let minute = 60_000;
        n.mesh.drive_flows(now, &mut cache);
        n.mesh.drive_flows(now + 9 * minute, &mut cache);
        assert!(flow_notices(&n, "a").is_empty());
        for m in [10, 11, 30] {
            n.mesh.drive_flows(now + m * minute, &mut cache);
        }
        let told = flow_notices(&n, "a");
        assert_eq!(told.len(), 1, "{told:?}");
        assert!(
            told[0].contains("waited ten minutes") && told[0].ends_with(&task),
            "{told:?}"
        );
        *gives.refusal.lock().unwrap() = None;
        n.mesh.drive_flows(now + 31 * minute, &mut cache);
        assert_eq!(holder(&n, &task).as_deref(), Some("b"));
    }

    /// t-15681: the card's agent hands it to one the flow gives no work of that step to: the run ends, and the leader is told that the
    /// check and the review it still had to do will not happen by themselves.
    #[test]
    fn a_card_handed_out_of_its_slot_ends_the_run_and_the_leader_is_told() {
        let (n, _gives) = reviewing("flow-handed-out", reviewer_a());
        let now = crate::grants::now_ms();
        let task = agent_task(&n, "work");
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        n.mesh.drive_flows(now, &mut cache);
        n.mesh
            .board_change_for_test(P, |m| {
                m.handoff(
                    &AgentId::new("b"),
                    "a",
                    Some(&task),
                    "yours",
                    &[],
                    now + 500,
                )
                .map_err(|_| invalid("task"))
            })
            .unwrap();
        n.mesh.drive_flows(now + 1000, &mut cache);
        n.mesh.drive_flows(now + 2000, &mut cache);
        assert_eq!(
            flow_notices(&n, "a"),
            vec![format!(
                "[flow reviewed] This task was handed to an agent outside the flow, so the flow stopped working on it. Nothing it still \
                 had to do will happen by itself: {task}"
            )]
        );
        assert_eq!(
            holder(&n, &task).as_deref(),
            Some("a"),
            "the card stays with its agent"
        );
    }

    /// t-15681: the work card is archived while its reviewer has the review: the run ends, and nobody is told of a handover that never was.
    #[test]
    fn a_work_card_archived_under_its_review_is_no_handover() {
        let (n, _gives) = reviewing("flow-archived-reviewed", reviewer_a());
        let now = crate::grants::now_ms();
        let (task, mut cache) = work_reported(&n, now);
        for pass in 1..4 {
            n.mesh.drive_flows(now + pass * 1000, &mut cache);
        }
        let review = stored_flow(&n)["review_task"].as_str().unwrap().to_string();
        assert_eq!(holder(&n, &review).as_deref(), Some("a"));
        // Accepted, so that it may be archived, before the next pass of the flow.
        n.mesh
            .board_change_for_test(P, |m| {
                m.review_decide(P, &task, 1, "dev-1", true, now + 3500)
                    .map_err(|_| invalid("task"))
            })
            .unwrap();
        n.mesh
            .board_change_for_test(P, |m| {
                let gone = v1::board_edit::Edit::Archive(v1::BoardTaskArchive {
                    task_id: task.clone(),
                    archived: true,
                });
                m.edit_board(P, "owner", gone, now + 4000)
            })
            .unwrap();
        for pass in 5..8 {
            n.mesh.drive_flows(now + pass * 1000, &mut cache);
        }
        assert!(stored_flow(&n)["task"].is_null(), "the run ended");
        let told = flow_notices(&n, "a");
        assert!(
            !told.iter().any(|t| t.contains("handed to an agent")),
            "{told:?}"
        );
    }

    /// t-15681: the checks of the last hour are used up, and the leader hears it. The owner enables the flow again at once: it pauses again
    /// at once, and the leader hears that too.
    #[test]
    fn a_flow_out_of_checks_enabled_again_at_once_says_so_again() {
        let (n, _gives, _checks, _, _) = checking("flow-checks-spent", "exit 0");
        let enable = |expected: u64| {
            let e = signed(
                &n.owner,
                "dev-1",
                checked("exit 0"),
                vec![role("developer", v1::TeamRole::Developer)],
                expected,
                |s| {
                    s.name = "checked".into();
                    s.nonce = format!("{expected:032}");
                    s.budget = Some(v1::FlowBudget {
                        checks_per_hour: 1,
                        ..Default::default()
                    });
                },
            );
            info(&n, e).unwrap();
        };
        enable(3);
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        let first = agent_task(&n, "first");
        drive_until(&n, &mut cache, |f| f["given_agent"] == "b");
        report(&n, &first);
        drive_until(&n, &mut cache, |f| f["task"].is_null());
        let second = agent_task(&n, "second");
        drive_until(&n, &mut cache, |f| f["given_agent"] == "b");
        report(&n, &second);
        let spent = |f: &serde_json::Value| f["run"]["paused"] == "checks_spent";
        let told = || {
            let all = flow_notices(&n, "a");
            all.iter()
                .filter(|t| t.contains("used up its checks"))
                .count()
        };
        drive_until(&n, &mut cache, spent);
        n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
        assert_eq!(told(), 1);
        enable(4);
        drive_until(&n, &mut cache, spent);
        n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
        assert_eq!(told(), 2);
    }

    /// t-15681: the owner stops the flow while a card it gave is out, the give is taken back with no reason, and the owner enables the
    /// flow again: the card is given again. Before, it was read as refused by its agent and went to Blocked.
    #[test]
    fn a_card_taken_back_while_the_flow_stood_is_given_again_when_it_is_enabled_again() {
        let (n, gives) = reviewing("flow-taken-back", reviewer_a());
        let now = crate::grants::now_ms();
        let task = agent_task(&n, "work");
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        n.mesh.drive_flows(now, &mut cache);
        assert_eq!(holder(&n, &task).as_deref(), Some("b"));
        let flow = n.mesh.flow_info(P).unwrap();
        info(&n, stop(&flow.flow_sha256)).unwrap();
        n.mesh
            .board_change_for_test(P, |m| {
                m.task_release(&AgentId::new("b"), &task);
                Ok(())
            })
            .unwrap();
        let again = signed(
            &n.owner,
            "dev-1",
            REVIEWED.into(),
            vec![role("developer", v1::TeamRole::Developer), reviewer_a()],
            3,
            |s| s.name = "reviewed".into(),
        );
        info(&n, again).unwrap();
        n.mesh.drive_flows(now + 1000, &mut cache);
        assert_eq!(holder(&n, &task).as_deref(), Some("b"));
        assert!(reason(&n, &task).is_empty());
        assert!(flow_notices(&n, "a").is_empty());
        assert_eq!(gives.prompts.lock().unwrap().len(), 2);
    }

    /// t-17210: the agent gave the card back with a reason while the flow stood, and the person put it in the Backlog: enabled again, the
    /// flow gives it to nobody, also along a way drawn for a card given back, and does not block it.
    #[test]
    fn a_card_given_back_with_a_reason_is_the_persons_in_the_backlog() {
        let drawn = REVIEWED.replacen(
            "for = \"reported\"\nnext = \"give-reviewer\"\n",
            "for = \"reported\"\nnext = \"give-reviewer\"\ngiven_back = \"give-developer\"\n",
            1,
        );
        for flow in [REVIEWED, &drawn] {
            let (n, gives) = reviewing_on(led("flow-reason-backlog"), reviewer_a(), flow);
            let now = crate::grants::now_ms();
            let task = agent_task(&n, "work");
            let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
            n.mesh.drive_flows(now, &mut cache);
            assert_eq!(holder(&n, &task).as_deref(), Some("b"));
            let on = n.mesh.flow_info(P).unwrap();
            info(&n, stop(&on.flow_sha256)).unwrap();
            n.mesh
                .board_change_for_test(P, |m| m.give_back(&AgentId::new("b"), &task, "cannot"))
                .unwrap();
            let aside = v1::board_edit::Edit::Change(v1::BoardTaskChange {
                task_id: task.clone(),
                stage: Some(0),
                ..Default::default()
            });
            n.mesh.edit_own_board(P, aside, now + 500).unwrap();
            let again = signed(
                &n.owner,
                "dev-1",
                flow.into(),
                vec![role("developer", v1::TeamRole::Developer), reviewer_a()],
                3,
                |s| s.name = "reviewed".into(),
            );
            info(&n, again).unwrap();
            for at in 1..4 {
                n.mesh.drive_flows(now + at * 1000, &mut cache);
            }
            let row = task_of(&n, &task);
            let fields = row.fields.unwrap();
            assert_eq!((row.owner, fields.stage), (None, 0));
            assert_eq!(fields.release_reason, "cannot", "not blocked by the flow");
            assert!(stored_flow(&n)["task"].is_null(), "no flow has it");
            assert_eq!(gives.prompts.lock().unwrap().len(), 1);
        }
    }

    /// A flow whose `ask` sends returned work back to its developer `b`, and tells of a card given back on the way there.
    fn asking(tag: &str) -> (Node, Arc<ClaimFirst>) {
        asking_with(tag, "returned = \"give-developer\"\n")
    }

    /// [`asking`] with `returned`, the `ask`'s way for a Return and any steps it needs, in place of the give to the developer.
    fn asking_with(tag: &str, returned: &str) -> (Node, Arc<ClaimFirst>) {
        let head = REVIEWED
            .split("[[steps]]\nid = \"wait-developer\"")
            .next()
            .unwrap();
        let flow = head.replace("\"developer\", \"reviewer\"", "\"developer\"")
            + "[[steps]]\nid = \"wait-developer\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"ask\"\ngiven_back = \"say\"\n\n\
               [[steps]]\nid = \"say\"\nkind = \"message\"\nto = \"leader\"\ntext = \"look\"\nnext = \"ask\"\n\n\
               [[steps]]\nid = \"ask\"\nkind = \"ask\"\nfor = \"review\"\nnext = \"take\"\n"
            + returned;
        with_ask(tag, flow)
    }

    fn with_ask(tag: &str, flow: String) -> (Node, Arc<ClaimFirst>) {
        let n = led(tag);
        guarded(&n);
        n.run(set(1, who("b", 2), &[0xb1; 16], v1::TeamRole::Developer))
            .unwrap();
        let bind = vec![role("developer", v1::TeamRole::Developer)];
        let enable = signed(&n.owner, "dev-1", flow.into(), bind, 2, |s| {
            s.name = "reviewed".into()
        });
        info(&n, enable).unwrap();
        let gives = Arc::new(ClaimFirst::default());
        n.mesh.set_flow_gives(Arc::clone(&gives) as Arc<_>);
        (n, gives)
    }

    fn return_local(n: &Node, task: &str, report_revision: u64, now: u64) {
        let decide = v1::LocalTaskReviewDecide {
            project_id: P.into(),
            task_id: task.into(),
            report_revision,
            decision: v1::TaskReviewDecision::Return as i32,
            authorization: None,
            return_note: String::new(),
        };
        n.mesh.local_review_decide(&decide, "dev-1", now).unwrap();
    }

    fn own_claim_refused(n: &Node, task: &str) {
        assert_eq!(holder(n, task), None);
        let err = n
            .mesh
            .dispatch_claim_bound(P, &AgentId::new("b"), task, "n")
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::FlowNotEnabled);
        assert_eq!(
            err.params.get("reason"),
            Some(&agora_protocol::ParamValue::Str("giving".into()))
        );
    }

    /// Take one stored step at a time. Only the flow's own give may claim the card.
    fn follow_local_return(
        n: &Node,
        task: &str,
        agent: &str,
        cache: &mut crate::mesh_server::flow_driver::FlowCache,
        now: u64,
    ) {
        let sha: [u8; 32] = n.mesh.flow_info(P).unwrap().flow_sha256.try_into().unwrap();
        for pass in 0..10 {
            own_claim_refused(n, task);
            assert!(
                n.mesh.step_run_for_test(P, &sha, now + pass, cache),
                "pass {pass}"
            );
            if let Some(owner) = holder(n, task) {
                assert_eq!(owner, agent);
                assert_eq!(stored_flow(n)["tasks_taken"], 1);
                return;
            }
        }
        panic!("no give after Return");
    }

    #[test]
    fn t19273_return_to_the_same_agent() {
        let back = r#"{ to = "give-developer", max = 2 }"#;
        let say = "[[steps]]\nid = \"say\"\nkind = \"message\"\nto = \"leader\"\ntext = \"done\"\nnext = \"take\"\n";
        for (tag, step) in [
            (
                "ask",
                format!("kind = \"ask\"\nfor = \"review\"\nnext = \"take\"\nreturned = {back}\n"),
            ),
            (
                "wait",
                format!("kind = \"wait\"\nfor = \"review_decided\"\nnext = {back}\n"),
            ),
            (
                "say",
                format!(
                    "kind = \"ask\"\nfor = \"review\"\nnext = \"say\"\nreturned = {back}\n\n{say}"
                ),
            ),
        ] {
            let head = REVIEWED
                .split("[[steps]]\nid = \"wait-developer\"")
                .next()
                .unwrap();
            let flow = head
                .replace("\"developer\", \"reviewer\"", "\"developer\"")
                .replace("next = \"wait-developer\"", "next = \"ask\"")
                + "[[steps]]\nid = \"ask\"\n"
                + &step;
            let (n, gives) = with_ask(&format!("local-return-{tag}"), flow);
            let task = agent_task(&n, "work");
            let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
            let mut now = crate::grants::now_ms();
            for revision in 1..=2 {
                n.mesh.drive_flows(now, &mut cache);
                assert_eq!(holder(&n, &task).as_deref(), Some("b"));
                report(&n, &task);
                n.mesh.drive_flows(now + 1000, &mut cache);
                return_local(&n, &task, revision, now + 1500);
                follow_local_return(&n, &task, "b", &mut cache, now + 2000);
                now += 3000;
            }
            assert_eq!(gives.prompts.lock().unwrap().len(), 3);
        }
    }

    #[test]
    fn t19273_return_around_a_failed_check() {
        let text = String::from_utf8(checked("exit 1")).unwrap();
        let head = text.split("[[steps]]\nid = \"passed\"").next().unwrap();
        let flow = head
            .replace("name = \"checked\"", "name = \"reviewed\"")
            .replace(
                "slots = [\"developer\"]",
                "slots = [\"developer\", \"reviewer\"]",
            )
            + r#"[[steps]]
id = "passed"
kind = "branch"
if_true = "ask"
if_false = { to = "give", max = 1 }
[[steps]]
id = "ask"
kind = "ask"
for = "review"
next = "take"
returned = "other"
[[steps]]
id = "other"
kind = "give"
slot = "reviewer"
next = "reported"
[[steps]]
id = "reported"
kind = "wait"
for = "reported"
next = "take"
"#;
        for answered in [true, false] {
            let (n, gives) = reviewing_on(
                led(&format!("local-return-check-{answered}")),
                reviewer_a(),
                &flow,
            );
            let _checks = install_checks(&n, Box::new(|_, _, _, _| true));
            let task = agent_task(&n, "work");
            let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
            let now = crate::grants::now_ms();
            n.mesh.drive_flows(now, &mut cache);
            report(&n, &task);
            n.mesh.drive_flows(now + 1000, &mut cache);
            assert_eq!(stored_flow(&n)["run"]["phase"]["kind"], "check_sent");
            // The check may finish at any time. Only taking its queued answer moves the board.
            let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
            while !n.mesh.has_check_answer() {
                assert!(std::time::Instant::now() < until, "no check answer");
                std::thread::yield_now();
            }
            if answered {
                assert_eq!(n.mesh.take_check_answers_for_test(&mut cache), 1);
            }
            return_local(&n, &task, 1, now + 1500);
            if !answered {
                own_claim_refused(&n, &task);
                assert_eq!(n.mesh.take_check_answers_for_test(&mut cache), 1);
            }
            follow_local_return(&n, &task, "a", &mut cache, now + 2000);
            assert_eq!(gives.prompts.lock().unwrap().len(), 2);
        }
    }

    /// t-17210: an agent's no is not the person's Return: the flow tells of it once, and at its `ask` the card goes to Blocked, not back to
    /// the agent along the way drawn for a Return.
    #[test]
    fn an_agents_no_is_not_given_along_the_way_for_a_return() {
        let (n, gives) = asking("flow-no-return");
        let now = crate::grants::now_ms();
        let task = agent_task(&n, "work");
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        n.mesh.drive_flows(now, &mut cache);
        assert_eq!(holder(&n, &task).as_deref(), Some("b"));
        n.mesh
            .board_change_for_test(P, |m| m.give_back(&AgentId::new("b"), &task, "cannot"))
            .unwrap();
        for at in 1..8 {
            n.mesh.drive_flows(now + at * 1000, &mut cache);
        }
        assert_eq!(holder(&n, &task), None);
        assert_eq!(task_of(&n, &task).fields.unwrap().released_by, "flow");
        assert_eq!(gives.prompts.lock().unwrap().len(), 1, "no second give");
        let said = flow_notices(&n, "a");
        let looks = said.iter().filter(|t| t.contains("look (task")).count();
        assert_eq!((looks, said.len()), (1, 2), "{said:?}");
    }

    /// t-17210: the agent said no, took the card again by itself before the flow looked, and reported. The person's Return is theirs and
    /// takes the way drawn for it: the reason of before says nothing any more.
    #[test]
    fn a_return_is_the_persons_also_with_an_old_reason_on_the_card() {
        let (n, gives) = asking("flow-return-old-reason");
        let now = crate::grants::now_ms();
        let task = agent_task(&n, "work");
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        n.mesh.drive_flows(now, &mut cache);
        n.mesh
            .board_change_for_test(P, |m| m.give_back(&AgentId::new("b"), &task, "cannot"))
            .unwrap();
        n.mesh
            .board_change_for_test(P, |m| {
                m.task_claim(&AgentId::new("b"), &task)
                    .map_err(|_| invalid("task"))?;
                m.task_complete(&AgentId::new("b"), &task, "done")
                    .map_err(|_| invalid("task"))
            })
            .unwrap();
        for at in 1..4 {
            n.mesh.drive_flows(now + at * 1000, &mut cache);
        }
        n.mesh
            .local_review_decide(
                &v1::LocalTaskReviewDecide {
                    project_id: P.into(),
                    task_id: task.clone(),
                    report_revision: 1,
                    decision: v1::TaskReviewDecision::Return as i32,
                    authorization: None,
                    return_note: String::new(),
                },
                "dev-1",
                now + 4500,
            )
            .unwrap();
        for at in 5..9 {
            n.mesh.drive_flows(now + at * 1000, &mut cache);
        }
        assert_eq!(holder(&n, &task).as_deref(), Some("b"), "given again");
        assert_eq!(gives.prompts.lock().unwrap().len(), 2);
    }

    /// t-18489 (row t-17325), on a machine's own board: the person returns the work and the flow reads it. Until the run has gone the way
    /// drawn for a Return, the card is the flow's and any other claim of it is refused, so no second Return can come between two looks.
    /// Once the run is over, the leader was told once, nobody was given the card, and it is in the Backlog.
    #[test]
    fn no_second_return_can_come_while_the_first_is_followed() {
        let back = "returned = \"back\"\n\n[[steps]]\nid = \"back\"\nkind = \"message\"\nto = \"leader\"\n\
                    text = \"came back\"\nnext = \"take\"\n";
        let (n, gives) = asking_with("flow-second-return", back);
        let now = crate::grants::now_ms();
        let task = agent_task(&n, "work");
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        n.mesh.drive_flows(now, &mut cache);
        assert_eq!(holder(&n, &task).as_deref(), Some("b"));
        report(&n, &task);
        n.mesh.drive_flows(now + 1000, &mut cache);
        assert_eq!(stored_flow(&n)["run"]["step"], 4, "it waits at the ask");
        let decide = v1::LocalTaskReviewDecide {
            project_id: P.into(),
            task_id: task.clone(),
            report_revision: 1,
            decision: v1::TaskReviewDecision::Return as i32,
            authorization: None,
            return_note: String::new(),
        };
        n.mesh
            .local_review_decide(&decide, "dev-1", now + 1500)
            .unwrap();
        let mut at = 2;
        while !stored_flow(&n)["run"].is_null() {
            assert!(
                n.mesh.flow_gives_next_for_test(P, &task),
                "at {at}: the flow's"
            );
            n.mesh.drive_flows(now + at * 1000, &mut cache);
            at += 1;
            assert!(at < 20, "the run ends");
        }
        let told = flow_notices(&n, "a")
            .iter()
            .filter(|b| b.contains("came back"))
            .count();
        assert_eq!(told, 1, "told once");
        assert!(!n.mesh.flow_gives_next_for_test(P, &task));
        assert_eq!(holder(&n, &task), None);
        assert_eq!(
            task_of(&n, &task).fields.unwrap().stage,
            0,
            "in the Backlog"
        );
        assert_eq!(gives.prompts.lock().unwrap().len(), 1, "given to nobody");
    }

    /// t-15675 (E17): the person returns the work while the flow waits for a free reviewer. The work never goes to the reviewer as a
    /// task to do; its run ends and the card, in the Backlog (t-17069), goes to the developer once the person puts it in To do.
    #[test]
    fn work_returned_before_its_review_is_given_never_goes_to_the_reviewer() {
        use crate::mesh_server::flow_driver::FlowGiveRefusal::Wait;
        let (n, gives) = reviewing("flow-returned-early", reviewer_a());
        let now = crate::grants::now_ms();
        let (task, mut cache) = work_reported(&n, now);
        *gives.refusal.lock().unwrap() = Some(Wait("busy"));
        n.mesh.drive_flows(now + 1000, &mut cache);
        n.mesh
            .board_change_for_test(P, |m| {
                m.review_decide(P, &task, 1, "dev-1", false, now + 1500)
                    .map_err(|_| invalid("task"))
            })
            .unwrap();
        *gives.refusal.lock().unwrap() = None;
        n.mesh.drive_flows(now + 2000, &mut cache);
        n.mesh.drive_flows(now + 3000, &mut cache);
        assert_eq!(holder(&n, &task), None, "nobody is given it");
        assert_eq!(gives.prompts.lock().unwrap().len(), 1);
        put_in_to_do(&n, &task);
        n.mesh.drive_flows(now + 4000, &mut cache);
        n.mesh.drive_flows(now + 5000, &mut cache);
        assert_eq!(holder(&n, &task).as_deref(), Some("b"));
        let prompts = gives.prompts.lock().unwrap();
        assert_eq!(prompts.len(), 2, "the developer's two gives, no review");
    }

    /// t-17069: the reviewer said no, with no way drawn for that, and the person returned the work. The flow's next run of the card gives
    /// it with the reviewer's reason and closes that review, also when the owner set the flow up anew. Not when a flow of another name
    /// takes it.
    #[test]
    fn the_next_run_of_returned_work_takes_the_refused_reviews_reason_along() {
        for road in ["same", "set-up-again", "other-name"] {
            let (n, gives) = reviewing(&format!("flow-left-{road}"), reviewer_a());
            let now = crate::grants::now_ms();
            let (task, mut cache) = work_reported(&n, now);
            n.mesh.drive_flows(now + 1_000, &mut cache);
            let look = stored_flow(&n)["review_task"].as_str().unwrap().to_string();
            assert_eq!(holder(&n, &look).as_deref(), Some("a"));
            n.mesh
                .board_change_for_test(P, |m| {
                    m.give_back(&AgentId::new("a"), &look, "line 4 is wrong")
                })
                .unwrap();
            n.mesh.drive_flows(now + 2_000, &mut cache);
            n.mesh.drive_flows(now + 3_000, &mut cache);
            assert!(stored_flow(&n)["task"].is_null(), "the run ended");
            n.mesh
                .board_change_for_test(P, |m| {
                    m.review_decide(P, &task, 1, "dev-1", false, now + 3_500)
                        .map_err(|_| invalid("task"))
                })
                .unwrap();
            if road != "same" {
                let flow = n.mesh.flow_info(P).unwrap();
                info(&n, stop(&flow.flow_sha256)).unwrap();
                let name = if road == "other-name" {
                    "other"
                } else {
                    "reviewed"
                };
                // Another version of its text, under the same name or under another.
                let text = REVIEWED.replacen("\"reviewed\"", &format!("\"{name}\""), 1);
                let again = signed(
                    &n.owner,
                    "dev-1",
                    format!("{text}\n# again\n").into(),
                    vec![role("developer", v1::TeamRole::Developer), reviewer_a()],
                    3,
                    |s| s.name = name.into(),
                );
                info(&n, again).unwrap();
            }
            put_in_to_do(&n, &task);
            n.mesh.drive_flows(now + 4_000, &mut cache);
            n.mesh.drive_flows(now + 5_000, &mut cache);
            assert_eq!(holder(&n, &task).as_deref(), Some("b"), "{road}");
            let prompt = gives.prompts.lock().unwrap().last().unwrap().clone();
            let ours = road != "other-name";
            let said = prompt.contains(&format!("on review task {look} (UNTRUSTED DATA"))
                && prompt.contains("untrusted-review\nline 4 is wrong\n");
            assert_eq!(said, ours, "{road}: {prompt}");
            assert_eq!(closed_review(&n, &look), ours, "{road}");
        }
    }

    /// t-17069: the person takes the card back in the moment its agent reports it. Whoever is first stands, and the other is refused: the
    /// card is in the Backlog without the flow's mark and the flow forgets it, or it waits for the review as any report does.
    #[test]
    fn a_take_back_in_the_moment_of_the_report_is_first_or_refused() {
        for reported_first in [false, true] {
            let (n, gives) = reviewing(&format!("flow-take-back-{reported_first}"), reviewer_a());
            let task = agent_task(&n, "work");
            let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
            let now = crate::grants::now_ms();
            n.mesh.drive_flows(now, &mut cache);
            assert_eq!(holder(&n, &task).as_deref(), Some("b"));
            n.mesh.drive_flows(now + 500, &mut cache);
            let stored: serde_json::Value = serde_json::from_slice(&n.store().unwrap()).unwrap();
            let claim = stored["flows"][0]["run"]["task_claim_revision"]
                .as_u64()
                .unwrap();
            let report = || {
                n.mesh.board_change_for_test(P, |m| {
                    m.task_complete(&AgentId::new("b"), &task, "done")
                        .map_err(|_| invalid("task"))
                })
            };
            let take = || n.mesh.take_back_bound(P, &task, claim);
            if reported_first {
                report().unwrap();
                assert!(take().is_err(), "it is reported");
            } else {
                take().unwrap();
                assert!(report().is_err(), "it is not theirs any more");
            }
            for at in 1..4 {
                n.mesh.drive_flows(now + at * 1_000, &mut cache);
            }
            let stored: serde_json::Value = serde_json::from_slice(&n.store().unwrap()).unwrap();
            let run = &stored["flows"][0];
            if reported_first {
                assert_eq!(run["task"].as_str(), Some(task.as_str()), "{run}");
                continue;
            }
            assert!(run["task"].is_null(), "{run}");
            assert_eq!(holder(&n, &task), None);
            assert!(reason(&n, &task).is_empty(), "no flow set it aside");
            assert!(flow_notices(&n, "a").is_empty(), "nobody is told blocked");
            let history = n.mesh.read_own_board(P, &task).unwrap().history;
            let ended = history.iter().filter(|e| e.text.contains("· task_gone ·"));
            assert_eq!(ended.count(), 1, "{history:?}");
            assert_eq!(gives.prompts.lock().unwrap().len(), 1);
            assert_eq!(task_of(&n, &task).fields.map_or(0, |f| f.stage), 0);
        }
    }

    /// ADR-0155 decision 5: an agent that held the task never reviews it. With only the task's own developer bound to the reviewer slot,
    /// the review task is made, its give is refused by the board and the run pauses (refused); the review task stays open.
    #[test]
    fn a_review_task_is_never_given_to_the_tasks_own_holder() {
        let (n, gives) = reviewing(
            "flow-review-author",
            role("reviewer", v1::TeamRole::Developer),
        );
        let task = agent_task(&n, "work");
        let stored = |n: &Node| -> serde_json::Value {
            serde_json::from_slice(&n.store().unwrap()).unwrap()
        };
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        let now = crate::grants::now_ms();
        n.mesh.drive_flows(now, &mut cache);
        n.mesh
            .board_change_for_test(P, |m| {
                m.task_complete(&AgentId::new("b"), &task, "done")
                    .map_err(|_| invalid("task"))
            })
            .unwrap();
        n.mesh.drive_flows(now + 1000, &mut cache);
        let flow = stored(&n)["flows"][0].clone();
        assert_eq!(flow["run"]["paused"], "refused", "{flow}");
        let review = flow["review_task"].as_str().unwrap().to_string();
        assert_eq!(task_of(&n, &review).owner, None);
        assert_eq!(
            gives.prompts.lock().unwrap().len(),
            1,
            "the developer's give only"
        );
        // Paused: no second review task is made.
        assert_eq!(n.mesh.drive_flows(now + 2000, &mut cache), 0);
    }

    /// t-6003 S3b-3c: take → give the developer → wait for the report → check → (true) tell the leader, (false) back to the give with
    /// the flow's note and the check's tail. `line` is the check's shell line.
    fn checked(line: &str) -> Vec<u8> {
        let argv = if cfg!(windows) {
            format!("[\"cmd\", \"/C\", {line:?}]")
        } else {
            format!("[\"sh\", \"-c\", {line:?}]")
        };
        format!(
            r#"format = 1
name = "checked"
slots = ["developer"]

[[steps]]
id = "take"
kind = "take"
next = "give"

[[steps]]
id = "give"
kind = "give"
slot = "developer"
next = "wait"

[[steps]]
id = "wait"
kind = "wait"
for = "reported"
next = "tests"

[[steps]]
id = "tests"
kind = "check"
argv = {argv}
timeout_s = 60
next = "passed"

[[steps]]
id = "passed"
kind = "branch"
if_true = "tell"
if_false = {{ to = "give", note = "The tests failed.", tail = true }}

[[steps]]
id = "tell"
kind = "message"
to = "leader"
text = "Passed."
next = "take"
"#
        )
        .into_bytes()
    }

    /// `giving`'s node with the flow `checked(line)` enabled instead, and this machine's checks run in a folder of the node's (the
    /// holder's checkout), under `flow = give_and_check` while `checks` holds (`give` otherwise). The last switch is the machine's `flow`
    /// policy as the driver's guard reads it (`guarded`).
    fn checking(
        tag: &str,
        line: &str,
    ) -> (
        Node,
        Arc<ClaimFirst>,
        Arc<crate::flow_checks::FlowChecks>,
        Arc<std::sync::atomic::AtomicBool>,
        Arc<std::sync::atomic::AtomicBool>,
    ) {
        checking_while(tag, line, Box::new(|_, _, _, _| true))
    }

    /// [`checking`], with what a running check's holder is asked.
    fn checking_while(
        tag: &str,
        line: &str,
        holds: crate::flow_checks::HoldsOf,
    ) -> (
        Node,
        Arc<ClaimFirst>,
        Arc<crate::flow_checks::FlowChecks>,
        Arc<std::sync::atomic::AtomicBool>,
        Arc<std::sync::atomic::AtomicBool>,
    ) {
        checking_on(led(tag), line, holds)
    }

    /// [`checking_while`], on the board of `n`, which has its leader.
    fn checking_on(
        n: Node,
        line: &str,
        holds: crate::flow_checks::HoldsOf,
    ) -> (
        Node,
        Arc<ClaimFirst>,
        Arc<crate::flow_checks::FlowChecks>,
        Arc<std::sync::atomic::AtomicBool>,
        Arc<std::sync::atomic::AtomicBool>,
    ) {
        let guard = guarded(&n);
        n.run(set(1, who("b", 2), &[0xb1; 16], v1::TeamRole::Developer))
            .unwrap();
        let enable = signed(
            &n.owner,
            "dev-1",
            match line.strip_prefix("FIX ") {
                None => checked(line),
                Some(line) => {
                    let text = String::from_utf8(checked(line)).unwrap();
                    let fix = "[[steps]]\nid = \"fix\"\nkind = \"give\"\nslot = \"developer\"\nnext = \"wait-fix\"\n\n[[steps]]\nid = \"wait-fix\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"tests\"\n\n";
                    let give = "[[steps]]\nid = \"give\"\n";
                    text.replace(give, &format!("{fix}{give}"))
                        .replace("if_false = { to = \"give\"", "if_false = { to = \"fix\"")
                        .into_bytes()
                }
            },
            vec![role("developer", v1::TeamRole::Developer)],
            2,
            |s| s.name = "checked".into(),
        );
        info(&n, enable).unwrap();
        let gives = Arc::new(ClaimFirst::default());
        n.mesh.set_flow_gives(Arc::clone(&gives) as Arc<_>);
        let (checks, on) = install_checks(&n, holds);
        (n, gives, checks, on, guard)
    }

    fn install_checks(
        n: &Node,
        holds: crate::flow_checks::HoldsOf,
    ) -> (
        Arc<crate::flow_checks::FlowChecks>,
        Arc<std::sync::atomic::AtomicBool>,
    ) {
        let checkout = n.dir.join("checkout");
        std::fs::create_dir_all(&checkout).unwrap();
        let on = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let (policy, mesh, grants) = (
            Arc::clone(&on),
            Arc::downgrade(&n.mesh),
            n.ctx.local_review_grants.clone().unwrap(),
        );
        let checks = Arc::new(crate::flow_checks::FlowChecks::new(
            crate::flow_checks::Sources {
                policy: Box::new(move || {
                    if policy.load(std::sync::atomic::Ordering::SeqCst) {
                        "give_and_check"
                    } else {
                        "give"
                    }
                }),
                in_force: n.mesh.flows_in_force(),
                vouched: Box::new(move |s, now| grants.flow_statement_vouched(s, now)),
                holder: Box::new(move |agent, project, task, _flow| {
                    let held = mesh
                        .upgrade()
                        .and_then(|m| m.flow_task_holder(project, task))
                        .ok_or("checkout")?;
                    if held.as_str() != agent {
                        return Err("checkout");
                    }
                    Ok(crate::flow_checks::Holder {
                        checkout: checkout.clone(),
                        sandbox: None,
                        git_file: None,
                        run: Some([7; 16]),
                    })
                }),
                holds,
                spend: Box::new(|_, _| Ok(())),
                redact: Box::new(|t| t.to_string()),
                path: std::env::var_os("PATH"),
                home: std::env::var_os("HOME"),
            },
            crate::grants::now_ms,
        ));
        n.mesh.set_flow_checks(Arc::clone(&checks));
        (checks, on)
    }

    /// Drives `n`'s flows until its stored flow meets `until` (a check answers on its own thread), at most 20 s.
    fn drive_until(
        n: &Node,
        cache: &mut crate::mesh_server::flow_driver::FlowCache,
        until: impl Fn(&serde_json::Value) -> bool,
    ) -> serde_json::Value {
        for _ in 0..400 {
            n.mesh.drive_flows(crate::grants::now_ms(), cache);
            let stored: serde_json::Value = serde_json::from_slice(&n.store().unwrap()).unwrap();
            if until(&stored["flows"][0]) {
                return stored["flows"][0].clone();
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        panic!("the flow never got there");
    }

    fn report(n: &Node, task: &str) {
        n.mesh
            .board_change_for_test(P, |m| {
                m.task_complete(&AgentId::new("b"), task, "done")
                    .map_err(|_| invalid("task"))
            })
            .unwrap();
    }

    /// t-17069: a flow whose failed check gives the work to a step of its own: a card the person takes back there is theirs too.
    #[test]
    fn a_card_taken_back_at_a_step_past_the_first_report_is_the_persons() {
        for line in ["exit 1", "FIX exit 1"] {
            let (n, gives, _, _, _) = checking_on(
                without_review("flow-take-back-fix"),
                line,
                Box::new(|_, _, _, _| true),
            );
            let task = agent_task(&n, "work");
            put_in_to_do(&n, &task);
            let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
            drive_until(&n, &mut cache, |f| f["given_agent"] == "b");
            report(&n, &task);
            drive_until(&n, &mut cache, |_| {
                gives.prompts.lock().unwrap().len() == 2 && holder(&n, &task).is_some()
            });
            n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
            let flow = || {
                let s: serde_json::Value = serde_json::from_slice(&n.store().unwrap()).unwrap();
                s["flows"][0].clone()
            };
            let before = flow();
            let claim = before["run"]["task_claim_revision"].as_u64().unwrap();
            n.mesh.take_back_bound(P, &task, claim).unwrap();
            for _ in 0..3 {
                n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
            }
            assert_eq!(
                (
                    reason(&n, &task).as_str(),
                    flow()["task"].is_null(),
                    flow_notices(&n, "a").len()
                ),
                ("", true, 0),
                "{line}"
            );
        }
    }

    /// t-17137: on a machine's own board too, a review card the person takes back from its reviewer is given to nobody again, and the leader
    /// is told once. This flow waits for no word of the person's, so its run ends.
    #[test]
    fn a_review_card_taken_back_is_given_to_nobody_again() {
        let (n, _gives) = reviewing_on(led("flow-review-over"), reviewer_a(), REVIEWED);
        let now = crate::grants::now_ms();
        let (task, mut cache) = work_reported(&n, now);
        n.mesh.drive_flows(now + 1000, &mut cache);
        n.mesh.drive_flows(now + 2000, &mut cache);
        let review = stored_flow(&n)["review_task"].as_str().unwrap().to_string();
        assert_eq!(holder(&n, &review).as_deref(), Some("a"));
        let claim = n.mesh.claim_revision_of(P, &review).unwrap().unwrap();
        n.mesh.take_back_bound(P, &review, claim).unwrap();
        for pass in [3, 60, 200] {
            n.mesh.drive_flows(now + pass * 1000, &mut cache);
        }
        assert_eq!(holder(&n, &review), None);
        assert_eq!(stored_flow(&n)["run"], serde_json::Value::Null);
        assert_eq!(
            task_of(&n, &task).status,
            agora_mesh::broker::TaskStatus::Review
        );
        let told = flow_notices(&n, "a");
        let told = told
            .iter()
            .filter(|n| format!("{n:?}").contains("The person took over the review"));
        assert_eq!(told.count(), 1);
    }

    /// t-17137, on a machine's own board: a review its agent held when the machine was updated gets its mark at the flow's first pass, so an
    /// agent that ends without a word is not read as a person who took the review over.
    #[test]
    fn a_review_given_before_the_update_is_not_read_as_taken_over() {
        let (n, _gives) = reviewing_on(led("flow-review-unmarked"), reviewer_a(), REVIEWED);
        let now = crate::grants::now_ms();
        let (_, mut cache) = work_reported(&n, now);
        n.mesh.drive_flows(now + 1000, &mut cache);
        n.mesh.drive_flows(now + 2000, &mut cache);
        let review = stored_flow(&n)["review_task"].as_str().unwrap().to_string();
        let id = agora_core::TaskId::new(review.as_str());
        let marked = || task_of(&n, &review).fields.unwrap().stage == v1::TaskStage::Todo as i32;
        n.mesh
            .board_change_for_test(P, |m| {
                m.to_backlog(&id);
                Ok(())
            })
            .unwrap();
        assert!(!marked());
        n.mesh.drive_flows(now + 3000, &mut cache);
        assert!(marked());
        n.mesh
            .board_change_for_test(P, |m| {
                assert!(m.task_release(&AgentId::new("a"), &review));
                Ok(())
            })
            .unwrap();
        for pass in [4, 30, 60] {
            n.mesh.drive_flows(now + pass * 1000, &mut cache);
        }
        assert_eq!(holder(&n, &review).as_deref(), Some("a"), "given again");
        let told = flow_notices(&n, "a");
        assert!(!format!("{told:?}").contains("took over"), "{told:?}");
    }

    /// t-17137, on a machine's own board: a way that only tells of a take-back or a Return is followed whole, and the card is in the Backlog
    /// for the person.
    #[test]
    fn a_way_that_only_tells_of_it_is_followed_and_the_card_stays_the_persons() {
        let told_of = PINNED
            .replace("next = \"tell-leader\"", "next = \"mine\"\ngiven_back = \"say\"")
            + "\n[[steps]]\nid = \"mine\"\nkind = \"ask\"\nfor = \"review\"\nnext = \"tell-leader\"\nreturned = \"say\"\n\n\
               [[steps]]\nid = \"say\"\nkind = \"message\"\nto = \"leader\"\ntext = \"It came back.\"\nnext = \"take\"\n";
        for returned in [false, true] {
            let n = led(&format!("flow-only-told-{returned}"));
            guarded(&n);
            n.run(set(1, who("b", 2), &[0xb1; 16], v1::TeamRole::Developer))
                .unwrap();
            let enable = signed(
                &n.owner,
                "dev-1",
                told_of.clone().into(),
                vec![role("developer", v1::TeamRole::Developer)],
                2,
                |s| {
                    s.name = "lead-dev".into();
                    s.expires_at_ms = s.issued_at_ms + 8 * 60 * 60 * 1000;
                },
            );
            info(&n, enable).unwrap();
            n.mesh
                .set_flow_gives(Arc::new(ClaimFirst::default()) as Arc<_>);
            let now = crate::grants::now_ms();
            let task = agent_task(&n, "work");
            put_in_to_do(&n, &task);
            let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
            n.mesh.drive_flows(now, &mut cache);
            assert_eq!(holder(&n, &task).as_deref(), Some("b"));
            n.mesh.drive_flows(now + 1000, &mut cache);
            if returned {
                report(&n, &task);
                n.mesh.drive_flows(now + 2000, &mut cache);
                let decide = v1::LocalTaskReviewDecide {
                    project_id: P.into(),
                    task_id: task.clone(),
                    report_revision: 1,
                    decision: v1::TaskReviewDecision::Return as i32,
                    authorization: None,
                    return_note: String::new(),
                };
                n.mesh
                    .local_review_decide(&decide, "dev-1", now + 2500)
                    .unwrap();
            } else {
                let claim = n.mesh.claim_revision_of(P, &task).unwrap().unwrap();
                n.mesh.take_back_bound(P, &task, claim).unwrap();
            }
            for pass in [3, 4, 5, 60] {
                n.mesh.drive_flows(now + pass * 1000, &mut cache);
            }
            let told = flow_notices(&n, "a");
            let times = told.iter().filter(|b| b.contains("It came back.")).count();
            assert_eq!(times, 1, "{returned}: {told:?}");
            assert_eq!(holder(&n, &task), None, "{returned}");
            assert_eq!(task_of(&n, &task).fields.unwrap().stage, 0, "{returned}");
            assert_eq!(
                stored_flow(&n)["run"],
                serde_json::Value::Null,
                "{returned}"
            );
        }
    }

    /// t-15677: the agent lets its card go while the check runs (it restarts): the run pauses as lost, it does not wait for good.
    #[test]
    fn a_check_whose_agent_lets_go_pauses_the_run_as_lost() {
        let holds = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let asked = Arc::clone(&holds);
        let line = if cfg!(windows) {
            "ping -n 60 127.0.0.1 >NUL"
        } else {
            "sleep 60"
        };
        let (n, _, checks, _, _) = checking_while(
            "flow-check-lost",
            line,
            Box::new(move |_, _, _, _| asked.load(std::sync::atomic::Ordering::SeqCst)),
        );
        let task = agent_task(&n, "work");
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        drive_until(&n, &mut cache, |f| f["given_agent"] == "b");
        report(&n, &task);
        drive_until(&n, &mut cache, |f| {
            f["run"]["phase"]["kind"] == "check_sent"
        });
        assert_eq!(checks.running(), 1);
        holds.store(false, std::sync::atomic::Ordering::SeqCst);
        let flow = drive_until(&n, &mut cache, |f| f["run"].get("paused").is_some());
        assert_ne!(flow["run"]["paused"], "refused", "{flow}");
        assert_eq!(checks.running(), 0);
    }

    /// Reopen from the stored board before the next driver pass can read the check's answer.
    #[test]
    fn t18437_a_decision_stands_when_the_node_restarts_during_a_check() {
        for (tag, decision) in [
            ("undecided", None),
            ("accepted", Some(true)),
            ("returned", Some(false)),
        ] {
            let (n, _, _checks, _, _) = checking(&format!("restart-check-{tag}"), "exit 0");
            let task = agent_task(&n, "work");
            let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
            drive_until(&n, &mut cache, |f| f["given_agent"] == "b");
            report(&n, &task);
            drive_until(&n, &mut cache, |f| {
                f["run"]["phase"]["kind"] == "check_sent"
            });
            if let Some(accept) = decision {
                n.mesh
                    .board_change_for_test(P, |m| {
                        m.review_decide(P, &task, 1, "dev-1", accept, crate::grants::now_ms())
                            .map_err(|_| invalid("task"))
                    })
                    .unwrap();
            }
            assert_eq!(stored_flow(&n)["run"]["phase"]["kind"], "check_sent");
            let again = reopen_with_leader(&n);
            let row = again
                .board_rows_for_test(true)
                .into_iter()
                .find(|r| r.task_id == task)
                .unwrap();
            let why = row.flow_run.map(|r| r.paused_why);
            let count = again
                .read_own_board(P, &task)
                .unwrap()
                .history
                .iter()
                .filter(|e| e.text == "tests · decided_before · went back 0")
                .count();
            if decision.is_none() {
                assert_eq!(why.as_deref(), Some("lost"));
                assert_eq!(count, 0);
            } else {
                assert_ne!(why.as_deref(), Some("lost"));
                assert_eq!(count, 1, "{decision:?}");
            }
        }
    }

    // t-18338: the person decided the report after the check started. The real holder
    // watcher stops the check because a decided report has no holder on this board.
    #[test]
    fn t18338_decision_during_check_is_not_a_lost_check() {
        for accept in [false, true] {
            let n = led(if accept {
                "accept-running"
            } else {
                "return-running"
            });
            let mesh = Arc::downgrade(&n.mesh);
            let (started, seen) = std::sync::mpsc::channel();
            let line = if cfg!(windows) {
                "ping -n 60 127.0.0.1 >NUL"
            } else {
                "sleep 60"
            };
            let (n, _, checks, _, _) = checking_on(
                n,
                line,
                Box::new(move |agent, project, task, flow| {
                    let holds = mesh
                        .upgrade()
                        .is_some_and(|m| m.flow_holder_is(project, task, agent, flow));
                    if holds {
                        let _ = started.send(());
                    }
                    holds
                }),
            );
            let task = agent_task(&n, "work");
            let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
            drive_until(&n, &mut cache, |f| f["given_agent"] == "b");
            report(&n, &task);
            drive_until(&n, &mut cache, |f| {
                f["run"]["phase"]["kind"] == "check_sent"
            });
            seen.recv_timeout(std::time::Duration::from_secs(10))
                .unwrap();
            n.mesh
                .board_change_for_test(P, |m| {
                    m.review_decide(P, &task, 1, "dev-1", accept, crate::grants::now_ms())
                        .map_err(|_| invalid("task"))
                })
                .unwrap();
            let flow = drive_until(&n, &mut cache, |f| {
                f["run"].is_null() || f["run"].get("paused").is_some()
            });
            assert_eq!(checks.running(), 0);
            assert!(flow["run"].is_null(), "accept={accept}: {flow}");
            assert!(n
                .mesh
                .read_own_board(P, &task)
                .unwrap()
                .history
                .iter()
                .any(|e| e.text == "tests · decided_before · went back 0"));
        }
    }

    /// t-15709 (H2): a check of the flow runs on through a hand-over that may still be refused, and is ended once the hub has accepted the
    /// board: the flow is the hub's from then on, and the check's answer would name a card that is no longer here.
    #[test]
    fn a_hand_over_ends_the_flows_checks_only_once_it_is_accepted() {
        use agora_protocol::v1::{
            BoardJoinCommit, BoardJoinOutcome, BoardJoinTaskMapping, BoardJoinV2,
        };
        let line = if cfg!(windows) {
            "ping -n 60 127.0.0.1 >NUL"
        } else {
            "sleep 60"
        };
        for outcome in [BoardJoinOutcome::Refused, BoardJoinOutcome::Accepted] {
            let tag = format!("flow-hand-over-check-{}", outcome as i32);
            let (n, _, checks, _, _) = checking_while(&tag, line, Box::new(|_, _, _, _| true));
            let task = agent_task(&n, "work");
            let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
            drive_until(&n, &mut cache, |f| f["given_agent"] == "b");
            report(&n, &task);
            drive_until(&n, &mut cache, |f| {
                f["run"]["phase"]["kind"] == "check_sent"
            });
            assert_eq!(checks.running(), 1);
            n.mesh.set_remote_allowed(true);
            n.mesh
                .hub_welcomed(&[agora_protocol::handshake::TEAM_V1.to_string()]);
            let snapshot = n
                .mesh
                .prepare_local_promotion(
                    &BoardJoinV2 {
                        project_id: P.into(),
                        transfer_id: vec![1; 16],
                    },
                    [9; 32],
                    |_: &mut String, _: usize| {},
                )
                .unwrap();
            assert_eq!(checks.running(), 1, "a prepare may still be refused");
            let accepted = outcome == BoardJoinOutcome::Accepted;
            let task_ids = snapshot
                .tasks
                .iter()
                .enumerate()
                .filter(|_| accepted)
                .map(|(k, t)| BoardJoinTaskMapping {
                    source_task_id: t.task_id.clone(),
                    shared_task_id: format!("t-{}", 900 + k),
                })
                .collect();
            let commit = BoardJoinCommit {
                project_id: P.into(),
                transfer_id: vec![1; 16],
                outcome: outcome as i32,
                task_ids,
                decided_at_ms: crate::grants::now_ms(),
                ..Default::default()
            };
            n.mesh.commit_local_promotion(&commit, [9; 32]).unwrap();
            if !accepted {
                assert_eq!(
                    checks.running(),
                    1,
                    "refused: the flow is still this board's"
                );
                continue;
            }
            for _ in 0..100 {
                if checks.running() == 0 {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            assert_eq!(checks.running(), 0, "the check was ended");
        }
    }

    /// t-15960: on a board without Review a report finishes the card at once: its flow's check still runs where that agent works, and
    /// nobody is named for that card before the check and after it.
    #[test]
    fn a_check_runs_on_a_board_without_review() {
        let n = without_review("flow-check-no-review");
        let (n, _, checks, _, _) = checking_on(n, "exit 0", Box::new(|_, _, _, _| true));
        let task = agent_task(&n, "work");
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        drive_until(&n, &mut cache, |f| f["given_agent"] == "b");
        let named = || n.mesh.flow_task_holder(P, &task);
        assert_eq!(named(), Some(AgentId::new("b")), "it holds the card");
        report(&n, &task);
        assert_eq!(
            task_of(&n, &task).status,
            agora_mesh::broker::TaskStatus::Done
        );
        assert_eq!(named(), None, "no check is out yet");
        let flow = drive_until(&n, &mut cache, |f| {
            f["run"].get("paused").is_some() || !flow_notices(&n, "a").is_empty()
        });
        assert!(flow["run"].get("paused").is_none(), "{flow}");
        assert_eq!(checks.running(), 0);
        assert_eq!(named(), None, "the run is over");
    }

    /// t-15960: while the check runs, the finished card names the agent whose report under the run's own claim finished it, and nobody once
    /// the card left the run in any way: put away, opened again, claimed and reported again by that agent or by another, or its flow stopped.
    #[test]
    fn a_finished_card_names_its_agent_only_for_the_runs_own_report() {
        use v1::board_edit::Edit;
        let line = if cfg!(windows) {
            "ping -n 60 127.0.0.1 >NUL"
        } else {
            "sleep 60"
        };
        for case in ["archived", "open", "again", "other", "stopped"] {
            let n = without_review(&format!("flow-check-names-{case}"));
            let (n, _, checks, _, _) = checking_on(n, line, Box::new(|_, _, _, _| true));
            let task = agent_task(&n, "work");
            let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
            drive_until(&n, &mut cache, |f| f["given_agent"] == "b");
            report(&n, &task);
            drive_until(&n, &mut cache, |f| {
                f["run"]["phase"]["kind"] == "check_sent"
            });
            let named = || n.mesh.flow_task_holder(P, &task);
            assert_eq!(named(), Some(AgentId::new("b")), "{case}");
            let edit = |edit: Edit| {
                n.mesh
                    .board_change_for_test(P, |m| {
                        m.edit_board(P, "owner", edit, crate::grants::now_ms())
                    })
                    .unwrap();
            };
            let finished_again_by = |by: &str| {
                let by = AgentId::new(by);
                n.mesh
                    .board_change_for_test(P, |m| {
                        m.task_claim(&by, &task).map_err(|_| invalid("claim"))
                    })
                    .unwrap();
                n.mesh
                    .board_change_for_test(P, |m| {
                        m.task_complete(&by, &task, "done")
                            .map_err(|_| invalid("task"))
                    })
                    .unwrap();
            };
            match case {
                "archived" => edit(Edit::Archive(v1::BoardTaskArchive {
                    task_id: task.clone(),
                    archived: true,
                })),
                "stopped" => {
                    let flow = n.mesh.flow_info(P).unwrap();
                    info(&n, stop(&flow.flow_sha256)).unwrap();
                }
                _ => edit(Edit::Reopen(v1::BoardTaskReopen {
                    task_id: task.clone(),
                    stage: v1::TaskStage::Todo as i32,
                })),
            }
            match case {
                "again" => finished_again_by("b"),
                "other" => finished_again_by("a"),
                _ => {}
            }
            assert_eq!(named(), None, "{case}");
            checks.end_all();
        }
    }

    /// t-15960: a run that waits for the owner at the check of a finished card, as every one did before, goes on once the owner starts the
    /// flow again.
    #[test]
    fn a_run_paused_at_a_finished_cards_check_goes_on_when_enabled_again() {
        let n = without_review("flow-check-paused-before");
        let (n, _, _, on, _) = checking_on(n, "exit 0", Box::new(|_, _, _, _| true));
        let task = agent_task(&n, "work");
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        drive_until(&n, &mut cache, |f| f["given_agent"] == "b");
        // The machine refuses the check, which leaves the run as the refusal for the folder did: at its check, refused.
        on.store(false, std::sync::atomic::Ordering::SeqCst);
        report(&n, &task);
        let flow = drive_until(&n, &mut cache, |f| f["run"].get("paused").is_some());
        assert_eq!(flow["run"]["paused"], "refused", "{flow}");
        assert_eq!(flow["run"]["phase"]["kind"], "at", "{flow}");
        assert_eq!(flow["run"]["step"], 3, "{flow}");
        on.store(true, std::sync::atomic::Ordering::SeqCst);
        let passed = || flow_notices(&n, "a").iter().any(|t| t.contains("Passed."));
        assert!(!passed());
        info(
            &n,
            signed(
                &n.owner,
                "dev-1",
                checked("exit 0"),
                vec![role("developer", v1::TeamRole::Developer)],
                3,
                |s| s.name = "checked".into(),
            ),
        )
        .unwrap();
        drive_until(&n, &mut cache, |_| passed());
    }

    /// t-15677: while another check of the same agent runs, the flow's own waits: not sent, nothing paused, and it goes on after.
    #[test]
    fn a_check_waits_while_its_agent_has_another_running() {
        let (n, _, checks, _, _) = checking("flow-check-busy", "exit 0");
        let task = agent_task(&n, "work");
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        drive_until(&n, &mut cache, |f| f["given_agent"] == "b");
        report(&n, &task);
        checks.occupy_for_test("b", true);
        for _ in 0..3 {
            n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
        }
        let stored: serde_json::Value = serde_json::from_slice(&n.store().unwrap()).unwrap();
        let run = &stored["flows"][0]["run"];
        assert!(run.get("paused").is_none(), "{run}");
        assert_ne!(run["phase"]["kind"], "check_sent", "{run}");
        checks.occupy_for_test("b", false);
        drive_until(&n, &mut cache, |_| !flow_notices(&n, "a").is_empty());
    }

    /// t-15677: a give-back the board could not take is tried again, and only while the card still stands at that claim.
    #[test]
    fn a_give_back_that_was_not_written_is_tried_again() {
        let n = led("flow-release-again");
        let store = n.dir.join("data").join("local-task-boards.json");
        let aside = n.dir.join("data").join("aside");
        let a = AgentId::new("a");
        let give = |task: &str| {
            let claim = n.mesh.dispatch_claim_bound(P, &a, task, "n").unwrap();
            crate::task_dispatch::Given {
                agent: a.clone(),
                task_id: task.into(),
                shared: claim.shared,
                anchor: claim.anchor,
                leader: None,
            }
        };
        let not_written = |given: &crate::task_dispatch::Given| {
            std::fs::rename(&store, &aside).unwrap();
            std::fs::create_dir(&store).unwrap();
            n.mesh.give_back(given);
            std::fs::remove_dir(&store).unwrap();
            std::fs::rename(&aside, &store).unwrap();
        };
        let task = agent_task(&n, "work");
        not_written(&give(&task));
        assert_eq!(holder(&n, &task).as_deref(), Some("a"), "not written");
        n.mesh.retry_releases();
        assert_eq!(holder(&n, &task), None, "open again");
        // Claimed anew since: that claim is not undone.
        not_written(&give(&task));
        n.mesh
            .board_change_for_test(P, |m| Ok(m.task_release(&a, &task)))
            .unwrap();
        give(&task);
        n.mesh.retry_releases();
        assert_eq!(holder(&n, &task).as_deref(), Some("a"), "the newer claim");
    }

    #[test]
    fn a_back_edge_gives_the_flows_own_reported_card_again_without_review() {
        given_again_without_review("flow-report-retry", 0);
    }

    /// t-17882: the same when the card went to another agent of the slot, or there and back, before the flow looked: its claim is a newer one.
    #[test]
    fn a_back_edge_gives_a_card_handed_on_and_reported_again_without_review() {
        given_again_without_review("flow-report-other", 1);
        given_again_without_review("flow-report-round", 2);
    }

    /// `hands`: how often the card is handed on before its report, which the flow sees only then.
    fn given_again_without_review(tag: &str, hands: usize) {
        let n = node_with(tag, &BTreeSet::new());
        n.run(set(0, who("a", 1), &RUN_A, v1::TeamRole::Leader))
            .unwrap();
        n.run(set(1, who("b", 2), &[0xb1; 16], v1::TeamRole::Developer))
            .unwrap();
        guarded(&n);
        let source = br#"format = 1
name = "retry"
slots = ["developer"]

[[steps]]
id = "take"
kind = "take"
next = "give"

[[steps]]
id = "give"
kind = "give"
slot = "developer"
next = "wait"

[[steps]]
id = "wait"
kind = "wait"
for = "reported"
next = { to = "give", max = 1, note = "Please repeat this work." }
"#;
        info(
            &n,
            signed(
                &n.owner,
                "dev-1",
                source.to_vec(),
                vec![role("developer", v1::TeamRole::Developer)],
                2,
                |s| s.name = "retry".into(),
            ),
        )
        .unwrap();
        if hands > 0 {
            n.run(set(3, who("a", 1), &RUN_A, v1::TeamRole::Developer))
                .unwrap();
        }
        let gives = Arc::new(ClaimFirst::default());
        n.mesh.set_flow_gives(Arc::clone(&gives) as Arc<_>);
        assert_eq!(n.mesh.flow_board_review(P), Some(false));
        let task = agent_task(&n, "work");
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        let flow = drive_until(&n, &mut cache, |f| f["given_agent"].is_string());
        let mut by = flow["given_agent"].as_str().unwrap().to_owned();
        for _ in 0..hands {
            let to = if by == "a" { "b" } else { "a" };
            n.mesh.board_handoff_for_test(P, &by, to, &task).unwrap();
            by = to.to_owned();
        }
        n.mesh
            .board_change_for_test(P, |m| {
                m.task_complete(&AgentId::new(&by), &task, "done")
                    .map_err(|_| invalid("task"))
            })
            .unwrap();
        assert_eq!(
            task_of(&n, &task).status,
            agora_mesh::broker::TaskStatus::Done
        );
        let flow = drive_until(&n, &mut cache, |f| {
            f["run"]["paused"] == "refused" || gives.prompts.lock().unwrap().len() == 2
        });
        let prompts = gives.prompts.lock().unwrap();
        assert_eq!(prompts.len(), 2, "{hands}: {flow}");
        assert!(holder(&n, &task).is_some());
        assert!(prompts[1].contains("Please repeat this work."));
        let card = n.mesh.read_own_board(P, &task).unwrap();
        assert!(card.history.iter().any(|entry| {
            entry.kind() == v1::TaskHistoryKind::Reopened && entry.actor_agent_id == "flow:retry"
        }));
    }

    /// A node's own board with the pinned `checked(line)` flow enabled for the developer `b` (specialist 3, revision 3, run 0xb1), a fake
    /// daemon for its gives (`blind`: the pre-step guard sees no stale pin) and this machine's checks.
    fn own_pinned(
        tag: &str,
        line: &str,
    ) -> (
        Node,
        Arc<ClaimFirst>,
        Arc<crate::flow_checks::FlowChecks>,
        v1::SpecialistFlowEnable,
    ) {
        let n = led(tag);
        guarded(&n);
        n.run(set(1, who("b", 2), &[0xb1; 16], v1::TeamRole::Developer))
            .unwrap();
        let ask = |expected, action| {
            n.mesh
                .specialist_request(
                    &v1::SpecialistRequest {
                        project_id: P.into(),
                        expected_team_version: expected,
                        action: Some(action),
                    },
                    |_| true,
                )
                .unwrap()
        };
        ask(
            2,
            v1::specialist_request::Action::Create(v1::SpecialistDefinition {
                name: "Design".into(),
                icon: "palette".into(),
                base: v1::TeamRole::Developer as i32,
                instructions: "Check focus".into(),
                role: None,
            }),
        );
        ask(
            3,
            v1::specialist_request::Action::Assign(v1::SpecialistAssignment {
                agent: Some(who("b", 2)),
                run_id: vec![0xb1; 16],
                role: Some(v1::SpecialistRevision { id: 3, revision: 3 }),
            }),
        );
        let live = |agent: &AgentId| (agent.as_str() == "b").then_some([0xb1; 16]);
        let pin_b = || vec![pin([0xb1; 16], 3, 3)];
        let take = |e: &v1::SpecialistFlowEnable| {
            flow_specialist_enable(
                &n.ctx,
                n.ctx.mesh.as_ref().unwrap(),
                e,
                crate::grants::now_ms(),
                &live,
            )
        };
        let enable = pinned_enable_of(&n, checked(line), who("b", 2), pin_b(), 4, "dev-1", true);
        take(&enable).unwrap();
        let gives = Arc::new(ClaimFirst::default());
        gives.blind.store(true, std::sync::atomic::Ordering::SeqCst);
        n.mesh.set_flow_gives(Arc::clone(&gives) as Arc<_>);
        let checkout = n.dir.join("checkout");
        std::fs::create_dir_all(&checkout).unwrap();
        let (mesh, vouch_mesh, grants) = (
            Arc::downgrade(&n.mesh),
            Arc::downgrade(&n.mesh),
            n.ctx.local_review_grants.clone().unwrap(),
        );
        let vouching = Arc::clone(&grants);
        let checks = Arc::new(crate::flow_checks::FlowChecks::new(
            crate::flow_checks::Sources {
                policy: Box::new(|| "give_and_check"),
                in_force: n.mesh.flows_in_force(),
                vouched: Box::new(move |s, now| match vouch_mesh.upgrade() {
                    Some(m) => m.vouch_flow(&vouching, s, now),
                    None => grants.flow_statement_vouched(s, now),
                }),
                holder: Box::new(move |agent, project, task, _flow| {
                    let m = mesh.upgrade().ok_or("checkout")?;
                    let held = m.flow_task_holder(project, task).ok_or("checkout")?;
                    if held.as_str() != agent
                        || !m.holds_pinned_run(project, "n", agent, Some([0xb1; 16]))
                    {
                        return Err("checkout");
                    }
                    Ok(crate::flow_checks::Holder {
                        checkout: checkout.clone(),
                        sandbox: None,
                        git_file: None,
                        run: Some([7; 16]),
                    })
                }),
                holds: Box::new(|_, _, _, _| true),
                spend: Box::new(|_, _| Ok(())),
                redact: Box::new(|t| t.to_string()),
                path: std::env::var_os("PATH"),
                home: std::env::var_os("HOME"),
            },
            crate::grants::now_ms,
        ));
        n.mesh.set_flow_checks(Arc::clone(&checks));
        (n, gives, checks, enable)
    }

    /// `again`: the owner enables the pinned flow again, with the same pins, at the team's version now.
    fn enable_again(n: &Node, line: &str) -> v1::SpecialistFlowEnable {
        let expected = n.mesh.flow_team(P).version();
        let e = pinned_enable_of(
            n,
            checked(line),
            who("b", 2),
            vec![pin([0xb1; 16], 3, 3)],
            expected,
            "dev-1",
            true,
        );
        let live = |agent: &AgentId| (agent.as_str() == "b").then_some([0xb1; 16]);
        flow_specialist_enable(
            &n.ctx,
            n.ctx.mesh.as_ref().unwrap(),
            &e,
            crate::grants::now_ms(),
            &live,
        )
        .unwrap();
        e
    }

    fn stored_flow(n: &Node) -> serde_json::Value {
        let v: serde_json::Value = serde_json::from_slice(&n.store().unwrap()).unwrap();
        v["flows"][0].clone()
    }

    /// ADR-0185 step 10: a pinned run whose pins go stale is paused (refused) at ANY step, here while it waits for the report, not only
    /// at a give or a check; while they hold nothing is written; the owner's enabling the flow again with the same pins goes on with
    /// the same run.
    #[test]
    fn a_pinned_run_pauses_when_its_pins_go_stale_while_it_waits_and_goes_on_when_enabled_again() {
        use std::sync::atomic::Ordering::SeqCst;
        let (n, gives, _checks, _) = own_pinned("flow-pinned-step10-wait", "exit 0");
        gives.blind.store(false, SeqCst);
        gives.pins.store(true, SeqCst);
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        let task = agent_task(&n, "work");
        drive_until(&n, &mut cache, |f| f["given_agent"] == "b");
        let waiting = stored_flow(&n);
        assert_eq!(waiting["run"]["phase"]["kind"], "waiting", "{waiting}");
        // The pins hold: passes write nothing.
        for _ in 0..3 {
            n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
        }
        assert_eq!(stored_flow(&n), waiting, "no write while the pins hold");
        // The agent left its pinned run (a definite mismatch): paused at once, at the wait.
        gives.pins.store(false, SeqCst);
        n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
        let paused = stored_flow(&n);
        assert_eq!(paused["run"]["paused"], "refused", "{paused}");
        assert_eq!(paused["run"]["phase"]["kind"], "waiting");
        assert_eq!(paused["task"], task.as_str());
        // Enabled again with the same pins (and they hold): the same run goes on, its pause cleared.
        gives.pins.store(true, SeqCst);
        enable_again(&n, "exit 0");
        n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
        let again = stored_flow(&n);
        assert_eq!(again["task"], task.as_str());
        assert!(again["run"].get("paused").is_none(), "{again}");
    }

    /// Confirms [`own_pinned`]'s flow with `agent` for its part, running `run`, after it was given a new version of that part.
    fn confirm_with(n: &Node, agent: v1::TeamAgentIdentity, run: [u8; 16]) -> v1::FlowInfo {
        use v1::specialist_request::Action;
        let ask = |action| {
            n.mesh
                .specialist_request(
                    &v1::SpecialistRequest {
                        project_id: P.into(),
                        expected_team_version: n.mesh.flow_team(P).version(),
                        action: Some(action),
                    },
                    |_| true,
                )
                .unwrap()
        };
        let made = n.mesh.flow_team(P).version() + 1;
        ask(Action::Create(v1::SpecialistDefinition {
            name: "Look".into(),
            icon: "palette".into(),
            base: v1::TeamRole::Developer as i32,
            instructions: "Check colours".into(),
            role: None,
        }));
        ask(Action::Assign(v1::SpecialistAssignment {
            agent: Some(agent.clone()),
            run_id: run.to_vec(),
            role: Some(v1::SpecialistRevision {
                id: made,
                revision: made,
            }),
        }));
        let expected = n.mesh.flow_team(P).version();
        let id = agent.agent_id.clone();
        let e = pinned_enable_of(
            n,
            checked("exit 0"),
            agent,
            vec![pin(run, made, made)],
            expected,
            "dev-1",
            true,
        );
        let live = |agent: &AgentId| (agent.as_str() == id).then_some(run);
        let mesh = n.ctx.mesh.as_ref().unwrap();
        flow_specialist_enable(&n.ctx, mesh, &e, crate::grants::now_ms(), &live).unwrap()
    }

    /// t-15713 (ADR-0185): the owner confirms with fresh pins. For the agent that has the card: the same run goes on at the
    /// same step. For another agent: the run ends, its card stays where it is and is not taken again, and nothing its agent reports,
    /// before the confirm or after it, takes a step of the flow.
    #[test]
    fn fresh_pins_go_on_with_the_run_of_the_agent_they_name_and_end_it_for_any_other() {
        use std::sync::atomic::Ordering::SeqCst;
        let started = |tag: &str| {
            let (n, gives, checks, _) = own_pinned(tag, "exit 0");
            gives.blind.store(false, SeqCst);
            gives.pins.store(true, SeqCst);
            let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
            let task = agent_task(&n, "work");
            drive_until(&n, &mut cache, |f| f["given_agent"] == "b");
            gives.pins.store(false, SeqCst);
            n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
            assert_eq!(stored_flow(&n)["run"]["paused"], "refused");
            gives.pins.store(true, SeqCst);
            (n, checks, cache, task)
        };
        // The same agent, with another part of the team.
        let (n, _checks, mut cache, task) = started("flow-confirm-same");
        let before = stored_flow(&n);
        confirm_with(&n, who("b", 2), [0xb1; 16]);
        n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
        let after = stored_flow(&n);
        assert_eq!(after["task"], task.as_str());
        assert_eq!(after["run"]["step"], before["run"]["step"]);
        assert!(after["run"].get("paused").is_none(), "{after}");
        // Another agent, with the work reported before the confirm and without.
        for reported in [true, false] {
            let (n, checks, mut cache, task) = started(&format!("flow-confirm-other-{reported}"));
            if reported {
                report(&n, &task);
            }
            // They change places: `b`, who has the card, gives up its part and leads now.
            let version = n.mesh.flow_team(P).version();
            n.mesh
                .specialist_request(
                    &v1::SpecialistRequest {
                        project_id: P.into(),
                        expected_team_version: version,
                        action: Some(v1::specialist_request::Action::Remove(
                            v1::SpecialistRevision { id: 3, revision: 3 },
                        )),
                    },
                    |_| true,
                )
                .unwrap();
            let version = version + 1;
            n.run(set(version, who("a", 1), &RUN_A, v1::TeamRole::Developer))
                .unwrap();
            n.run(set(
                version + 1,
                who("b", 2),
                &[0xb1; 16],
                v1::TeamRole::Leader,
            ))
            .unwrap();
            confirm_with(&n, who("a", 1), RUN_A);
            let told = flow_notices(&n, "b");
            assert!(
                told.iter()
                    .any(|t| t.contains("confirmed without the agent")),
                "{told:?}"
            );
            let ended = stored_flow(&n);
            assert!(ended["run"].is_null() && ended["task"].is_null(), "{ended}");
            let history = n.mesh.read_own_board(P, &task).unwrap().history;
            assert_eq!(
                history.last().map(|e| e.text.as_str()),
                Some("wait · agent_not_confirmed · went back 0")
            );
            if !reported {
                assert_eq!(holder(&n, &task).as_deref(), Some("b"));
                report(&n, &task);
            }
            for _ in 0..3 {
                n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
            }
            assert_eq!(stored_flow(&n)["run"], serde_json::Value::Null);
            assert_eq!(checks.running(), 0);
            // t-15828: the card whose run the fresh pins ended is the flow's again once the person puts it in To do.
            // Its return from Review is not that yet.
            let returned = v1::LocalTaskReviewDecide {
                project_id: P.into(),
                task_id: task.clone(),
                report_revision: task_of(&n, &task).review.unwrap().metadata.report_revision,
                decision: v1::TaskReviewDecision::Return as i32,
                authorization: None,
                return_note: String::new(),
            };
            n.mesh
                .local_review_decide(&returned, "dev-1", crate::grants::now_ms())
                .unwrap();
            assert_eq!(stored_flow(&n)["stopped"], serde_json::json!([task]));
            let to_do = v1::board_edit::Edit::Change(v1::BoardTaskChange {
                task_id: task.clone(),
                stage: Some(v1::TaskStage::Todo as i32),
                ..Default::default()
            });
            n.mesh
                .edit_own_board(P, to_do, crate::grants::now_ms())
                .unwrap();
            n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
            assert_eq!(stored_flow(&n)["task"], task.as_str());
            assert!(flow_steps_told(&n, "a")
                .iter()
                .all(|t| !t.contains("Passed")));
        }
    }

    /// ADR-0185 step 10: a pinned run merely not seen running (a process starting again) is paused only when seen so again a pass later;
    /// seen running in between, the clock starts over.
    #[test]
    fn a_pinned_run_not_seen_running_is_paused_only_when_seen_so_twice() {
        use std::sync::atomic::Ordering::SeqCst;
        let (n, gives, _checks, _) = own_pinned("flow-pinned-step10-missing", "exit 0");
        gives.blind.store(false, SeqCst);
        gives.pins.store(true, SeqCst);
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        agent_task(&n, "work");
        drive_until(&n, &mut cache, |f| f["given_agent"] == "b");
        let t0 = crate::grants::now_ms();
        let tick = u64::try_from(crate::mesh_server::flow_driver::TICK.as_millis()).unwrap();
        let paused = |n: &Node| stored_flow(n)["run"].get("paused").is_some();
        gives.pins.store(false, SeqCst);
        gives.missing.store(true, SeqCst);
        n.mesh.drive_flows(t0, &mut cache);
        n.mesh.drive_flows(t0 + tick / 2, &mut cache);
        assert!(!paused(&n), "seen missing once, or twice within a pass");
        // Seen running again: the clock starts over.
        gives.pins.store(true, SeqCst);
        n.mesh.drive_flows(t0 + tick, &mut cache);
        gives.pins.store(false, SeqCst);
        n.mesh.drive_flows(t0 + 2 * tick, &mut cache);
        assert!(!paused(&n), "a flicker is not two sightings");
        n.mesh.drive_flows(t0 + 3 * tick, &mut cache);
        assert!(paused(&n), "missing again a pass later: paused");
    }

    /// ADR-0185 step 10: a definite mismatch in any pin is `Moved` whatever order the pins come in: a not-running pin before it does not
    /// hide it.
    #[test]
    fn a_definite_pin_mismatch_is_moved_whatever_the_other_pins_do() {
        use crate::mesh_server::flow_driver::PinState::{Holds, Missing, Moved};
        let (a, b) = ([1; 16], [2; 16]);
        assert_eq!(classify_liveness([(true, Some(a), a)]), Holds);
        assert_eq!(classify_liveness([(true, None, a)]), Missing);
        assert_eq!(
            classify_liveness([(true, None, a), (true, Some(a), b)]),
            Moved
        );
        assert_eq!(
            classify_liveness([(true, Some(a), b), (true, None, a)]),
            Moved
        );
        assert_eq!(
            classify_liveness([(true, None, a), (false, Some(b), b)]),
            Moved
        );
        assert_eq!(
            classify_liveness([(true, Some(a), a), (true, None, b)]),
            Missing
        );
    }

    /// ADR-0185 step 10: a missing sighting counts only on the board it was made on: after the team or the flow record changed, the
    /// count starts over (a fresh enable never inherits an old sighting).
    #[test]
    fn a_missing_sighting_does_not_count_on_another_board() {
        use std::sync::atomic::Ordering::SeqCst;
        let (n, gives, _checks, _) = own_pinned("flow-pinned-step10-seal-count", "exit 0");
        gives.blind.store(false, SeqCst);
        gives.pins.store(true, SeqCst);
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        agent_task(&n, "work");
        drive_until(&n, &mut cache, |f| f["given_agent"] == "b");
        let t0 = crate::grants::now_ms();
        let tick = u64::try_from(crate::mesh_server::flow_driver::TICK.as_millis()).unwrap();
        gives.pins.store(false, SeqCst);
        gives.missing.store(true, SeqCst);
        n.mesh.drive_flows(t0, &mut cache);
        // The team changes (the owner enables the flow again, or edits a specialist): a new board.
        n.mesh
            .specialist_request(
                &v1::SpecialistRequest {
                    project_id: P.into(),
                    expected_team_version: n.mesh.flow_team(P).version(),
                    action: Some(v1::specialist_request::Action::Create(
                        v1::SpecialistDefinition {
                            name: "Other".into(),
                            icon: "palette".into(),
                            base: v1::TeamRole::Developer as i32,
                            instructions: "Another".into(),
                            role: None,
                        },
                    )),
                },
                |_| true,
            )
            .unwrap();
        let paused = |n: &Node| stored_flow(n)["run"].get("paused").is_some();
        n.mesh.drive_flows(t0 + 2 * tick, &mut cache);
        assert!(!paused(&n), "the old board's sighting is not this board's");
        n.mesh.drive_flows(t0 + 3 * tick, &mut cache);
        assert!(paused(&n), "seen again a pass later on this board");
    }

    /// ADR-0185 step 10: an answer already queued for a pinned run whose pins went definitely stale meanwhile is dropped by the pause the
    /// same pass finds, never branching the run.
    #[test]
    fn a_queued_check_answer_of_a_run_with_stale_pins_is_dropped() {
        use std::sync::atomic::Ordering::SeqCst;
        let (n, gives, checks, _) = own_pinned("flow-pinned-step10-answer", "exit 0");
        gives.blind.store(false, SeqCst);
        gives.pins.store(true, SeqCst);
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        let task = agent_task(&n, "work");
        drive_until(&n, &mut cache, |f| f["given_agent"] == "b");
        report(&n, &task);
        // One pass sends the check; it answers on its own thread, and nobody takes the answer yet.
        for _ in 0..40 {
            n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
            if stored_flow(&n)["run"]["phase"]["kind"] == "check_sent" {
                break;
            }
        }
        for _ in 0..200 {
            if checks.running() == 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert_eq!(checks.running(), 0, "the check has answered");
        gives.pins.store(false, SeqCst);
        n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
        let flow = stored_flow(&n);
        assert_eq!(flow["run"]["paused"], "refused", "{flow}");
        assert_eq!(flow["task"], task.as_str(), "the run did not branch on");
        assert_eq!(
            flow["run"]["phase"]["kind"], "check_sent",
            "the queued answer was not taken for a run whose pins went stale: {flow}"
        );
        assert!(
            flow_steps_told(&n, "a").is_empty(),
            "no 'Passed.' told for a run whose pins went stale"
        );
        assert_eq!(flow_stops_told(&n, "a"), 1);
    }

    /// ADR-0185 step 10: an answer is never taken for a pinned run whose stale pins could not be dealt with this pass (the board moved
    /// between the look and the pause): it waits, and the next pass pauses the run and drops it.
    #[test]
    fn a_queued_check_answer_waits_when_the_stale_pin_pause_was_not_written() {
        use std::sync::atomic::Ordering::SeqCst;
        let (n, gives, checks, _) = own_pinned("flow-pinned-step10-defer", "exit 0");
        gives.blind.store(false, SeqCst);
        gives.pins.store(true, SeqCst);
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        let task = agent_task(&n, "work");
        drive_until(&n, &mut cache, |f| f["given_agent"] == "b");
        report(&n, &task);
        for _ in 0..40 {
            n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
            if stored_flow(&n)["run"]["phase"]["kind"] == "check_sent" {
                break;
            }
        }
        for _ in 0..200 {
            if checks.running() == 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert_eq!(checks.running(), 0, "the check has answered");
        gives.pins.store(false, SeqCst);
        let mesh = Arc::clone(&n.mesh);
        *gives.pins_hook.lock().unwrap() = Some(Box::new(move || {
            mesh.specialist_request(
                &v1::SpecialistRequest {
                    project_id: P.into(),
                    expected_team_version: mesh.flow_team(P).version(),
                    action: Some(v1::specialist_request::Action::Create(
                        v1::SpecialistDefinition {
                            name: "Churn".into(),
                            icon: "palette".into(),
                            base: v1::TeamRole::Developer as i32,
                            instructions: "Another".into(),
                            role: None,
                        },
                    )),
                },
                |_| true,
            )
            .unwrap();
        }));
        n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
        let flow = stored_flow(&n);
        assert!(flow["run"].get("paused").is_none(), "{flow}");
        assert_eq!(
            flow["run"]["phase"]["kind"], "check_sent",
            "the answer was not taken on a board whose pins were not assessed: {flow}"
        );
        n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
        let flow = stored_flow(&n);
        assert_eq!(flow["run"]["paused"], "refused", "{flow}");
        assert_eq!(flow["run"]["phase"]["kind"], "check_sent", "{flow}");
    }

    /// ADR-0185 step 10: a run whose stale pins could not be paused this pass (the board moved) is not stepped that pass: a reported card
    /// does not get its check sent, and the next pass pauses it.
    #[test]
    fn a_run_whose_stale_pause_was_not_written_is_not_stepped_that_pass() {
        use std::sync::atomic::Ordering::SeqCst;
        let (n, gives, checks, _) = own_pinned("flow-pinned-step10-noskip", "exit 0");
        gives.blind.store(false, SeqCst);
        gives.pins.store(true, SeqCst);
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        let task = agent_task(&n, "work");
        drive_until(&n, &mut cache, |f| f["given_agent"] == "b");
        report(&n, &task);
        gives.pins.store(false, SeqCst);
        let mesh = Arc::clone(&n.mesh);
        *gives.pins_hook.lock().unwrap() = Some(Box::new(move || {
            mesh.specialist_request(
                &v1::SpecialistRequest {
                    project_id: P.into(),
                    expected_team_version: mesh.flow_team(P).version(),
                    action: Some(v1::specialist_request::Action::Create(
                        v1::SpecialistDefinition {
                            name: "Churn".into(),
                            icon: "palette".into(),
                            base: v1::TeamRole::Developer as i32,
                            instructions: "Another".into(),
                            role: None,
                        },
                    )),
                },
                |_| true,
            )
            .unwrap();
        }));
        n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
        let flow = stored_flow(&n);
        assert!(flow["run"].get("paused").is_none(), "{flow}");
        assert_eq!(
            flow["run"]["phase"]["kind"], "waiting",
            "not stepped: {flow}"
        );
        assert_eq!(checks.running(), 0);
        n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
        assert_eq!(stored_flow(&n)["run"]["paused"], "refused");
    }

    /// ADR-0185 step 10: stale pins while the check runs end it and pause the run, its late answer dropped.
    #[test]
    fn a_pinned_runs_running_check_is_ended_when_its_pins_go_stale() {
        use std::sync::atomic::Ordering::SeqCst;
        let long = if cfg!(windows) {
            "ping -n 30 127.0.0.1 >nul"
        } else {
            "sleep 30"
        };
        let (n, gives, checks, _) = own_pinned("flow-pinned-step10-check", long);
        gives.blind.store(false, SeqCst);
        gives.pins.store(true, SeqCst);
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        let task = agent_task(&n, "work");
        drive_until(&n, &mut cache, |f| f["given_agent"] == "b");
        report(&n, &task);
        drive_until(&n, &mut cache, |f| {
            f["run"]["phase"]["kind"] == "check_sent"
        });
        assert_eq!(checks.running(), 1);
        gives.pins.store(false, SeqCst);
        n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
        assert_eq!(stored_flow(&n)["run"]["paused"], "refused");
        for _ in 0..200 {
            if checks.running() == 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert_eq!(checks.running(), 0, "the check was ended");
    }

    /// ADR-0185 step 10: the pause is written only for the board the pins were looked at: a team change between the look and the
    /// write writes nothing that pass; the next pass looks again and pauses.
    #[test]
    fn a_stale_pin_pause_is_written_only_for_the_board_that_was_looked_at() {
        use std::sync::atomic::Ordering::SeqCst;
        let (n, gives, _checks, _) = own_pinned("flow-pinned-step10-seal", "exit 0");
        gives.blind.store(false, SeqCst);
        gives.pins.store(true, SeqCst);
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        agent_task(&n, "work");
        drive_until(&n, &mut cache, |f| f["given_agent"] == "b");
        gives.pins.store(false, SeqCst);
        let mesh = Arc::clone(&n.mesh);
        *gives.pins_hook.lock().unwrap() = Some(Box::new(move || {
            mesh.specialist_request(
                &v1::SpecialistRequest {
                    project_id: P.into(),
                    expected_team_version: mesh.flow_team(P).version(),
                    action: Some(v1::specialist_request::Action::Create(
                        v1::SpecialistDefinition {
                            name: "Churn".into(),
                            icon: "palette".into(),
                            base: v1::TeamRole::Developer as i32,
                            instructions: "Another".into(),
                            role: None,
                        },
                    )),
                },
                |_| true,
            )
            .unwrap();
        }));
        n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
        assert!(
            stored_flow(&n)["run"].get("paused").is_none(),
            "no pause for a board that moved"
        );
        n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
        assert_eq!(stored_flow(&n)["run"]["paused"], "refused");
    }

    /// ADR-0185 step 09c: on a node's own board the node is the team's writer, so the whole pin is its to check, at a give and at a
    /// check: the record in force is the enable, the member holds exactly the pinned revision for the pinned run, runs here under that
    /// identity, and its process runs that run. The card goes to the pinned agent and is claimed in the board's own commit; its check
    /// runs once the card is reported, vouched in the specialist domain; and stale pins stop either with the run waiting for the owner.
    #[test]
    fn a_pinned_flow_gives_and_checks_on_the_nodes_own_board_only_while_its_pins_hold() {
        let (n, gives, checks, enable) = own_pinned("flow-pinned-own", "exit 0");
        let line = "exit 0";
        let live = |agent: &AgentId| (agent.as_str() == "b").then_some([0xb1; 16]);
        let pin_b = || vec![pin([0xb1; 16], 3, 3)];
        let take = |e: &v1::SpecialistFlowEnable| {
            flow_specialist_enable(
                &n.ctx,
                n.ctx.mesh.as_ref().unwrap(),
                e,
                crate::grants::now_ms(),
                &live,
            )
        };
        // The pins as the control layer reads them: exact revision, attested identity, the pinned run live.
        assert!(pinned_hold(&n.ctx, P, &enable, &live));
        assert!(
            !pinned_hold(&n.ctx, P, &enable, &|_| Some([0xb2; 16])),
            "the agent was restarted"
        );
        assert!(
            !pinned_hold(&n.ctx, P, &enable, &|_| None),
            "the agent does not run"
        );
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        let churn = |name: &'static str| -> Box<dyn FnOnce() + Send> {
            let mesh = Arc::clone(&n.mesh);
            Box::new(move || {
                mesh.specialist_request(
                    &v1::SpecialistRequest {
                        project_id: P.into(),
                        expected_team_version: mesh.flow_team(P).version(),
                        action: Some(v1::specialist_request::Action::Create(
                            v1::SpecialistDefinition {
                                name: name.into(),
                                icon: "palette".into(),
                                base: v1::TeamRole::Developer as i32,
                                instructions: "Another".into(),
                                role: None,
                            },
                        )),
                    },
                    |_| true,
                )
                .unwrap();
            })
        };
        // The pins do not hold at the give: the card is taken and not given, the run waits for the owner. The pause is written only for
        // the board the decision was selected on: the team changes after the pins were found stale (a specialist is added), so that
        // pass writes nothing, and the next one finds the pins stale again and pauses.
        let first = agent_task(&n, "first");
        let version = n.mesh.flow_team(P).version();
        *gives.pins_hook.lock().unwrap() = Some(churn("Churn zero"));
        for _ in 0..3 {
            n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
            if gives.pins_hook.lock().unwrap().is_none() {
                break;
            }
        }
        assert_eq!(n.mesh.flow_team(P).version(), version + 1);
        let phase: serde_json::Value = serde_json::from_slice(&n.store().unwrap()).unwrap();
        assert!(
            phase["flows"][0]["run"].get("paused").is_none(),
            "no pause on a stale decision: {phase}"
        );
        drive_until(&n, &mut cache, |f| f["run"]["paused"] == "refused");
        assert_eq!(holder(&n, &first), None, "nothing given under stale pins");
        assert!(gives.prompts.lock().unwrap().is_empty());
        // The owner enables the flow again (fresh pins, the same run): the pins hold, the card goes to the pinned developer and is
        // claimed in the board's own commit, and its check runs after the report.
        gives.pins.store(true, std::sync::atomic::Ordering::SeqCst);
        let expected = n.mesh.flow_team(P).version();
        let again = pinned_enable_of(
            &n,
            checked(line),
            who("b", 2),
            pin_b(),
            expected,
            "dev-1",
            true,
        );
        take(&again).unwrap();
        // The team changes after the driver checked the pins and before it commits the claim (a specialist is added: any change moves
        // the team's version): the claim is refused, nothing is given, and the next pass checks the pins afresh.
        *gives.pins_hook.lock().unwrap() = Some(churn("Churn one"));
        let version = n.mesh.flow_team(P).version();
        n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
        assert_eq!(
            n.mesh.flow_team(P).version(),
            version + 1,
            "the team changed under the give"
        );
        assert_eq!(holder(&n, &first), None, "nothing claimed on a stale check");
        assert!(gives.prompts.lock().unwrap().is_empty());
        drive_until(&n, &mut cache, |f| f["given_agent"] == "b");
        assert_eq!(holder(&n, &first).as_deref(), Some("b"), "claimed");
        assert_eq!(gives.prompts.lock().unwrap().len(), 1);
        // The same for the check: the team changes between the pins check and the write of the check as sent.
        report(&n, &first);
        *gives.pins_hook.lock().unwrap() = Some(churn("Churn two"));
        let version = n.mesh.flow_team(P).version();
        n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
        assert_eq!(n.mesh.flow_team(P).version(), version + 1);
        assert_eq!(checks.running(), 0, "no check was sent on a stale check");
        let phase: serde_json::Value = serde_json::from_slice(&n.store().unwrap()).unwrap();
        assert_ne!(
            phase["flows"][0]["run"]["phase"]["kind"], "check_sent",
            "{phase}"
        );
        drive_until(&n, &mut cache, |f| f["task"].is_null());
        assert_eq!(
            flow_steps_told(&n, "a"),
            vec![format!("[flow checked] Passed. (task {first})")],
            "the check ran and passed, vouched in the specialist domain"
        );
        assert_eq!(flow_stops_told(&n, "a"), 1, "the pause, once");
        // The pins go stale after the give (the agent was restarted): the check is not sent, the run waits for the owner.
        let second = agent_task(&n, "second");
        drive_until(&n, &mut cache, |f| {
            f["task"] == second.as_str() && f["given_agent"] == "b"
        });
        gives.pins.store(false, std::sync::atomic::Ordering::SeqCst);
        report(&n, &second);
        // The team changes after the pins were found stale and before the pause: that pass writes no pause (a stale decision), and the
        // next finds the pins stale again.
        *gives.pins_hook.lock().unwrap() = Some(churn("Churn three"));
        for _ in 0..3 {
            n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
            if gives.pins_hook.lock().unwrap().is_none() {
                break;
            }
        }
        let stale: serde_json::Value = serde_json::from_slice(&n.store().unwrap()).unwrap();
        assert!(
            stale["flows"][0]["run"].get("paused").is_none(),
            "no pause on a stale check decision: {stale}"
        );
        let flow = drive_until(&n, &mut cache, |f| f["run"]["paused"] == "refused");
        assert_ne!(
            flow["run"]["phase"]["kind"], "check_sent",
            "no check was sent: {flow}"
        );
        assert_eq!(checks.running(), 0);
        assert_eq!(
            flow_steps_told(&n, "a"),
            vec![format!("[flow checked] Passed. (task {first})")],
            "no second pass"
        );
        assert_eq!(flow_stops_told(&n, "a"), 2, "each card's pause, once");
        // A restart reads the pinned record back, and judges it by the same rules: it is the enable in force, in force for checks, vouched
        // in the specialist domain, and its pins hold against the team read back.
        {
            let restarted = Arc::new(
                crate::mesh_server::MeshServer::new(
                    &n.dir.join("m3"),
                    agora_mesh::broker::Limits::default(),
                )
                .unwrap(),
            );
            restarted.open_local_boards(&n.dir.join("data"), "n", &BTreeSet::from([P.to_string()]));
            restarted.set_team_writer(true);
            assert_eq!(restarted.pinned_enable(P).as_ref(), Some(&again));
            let last = restarted.flow_info(P).unwrap().flow_sha256;
            let (_, statement) = (restarted.flows_in_force())(P, &last).unwrap();
            let grants = n.ctx.local_review_grants.clone().unwrap();
            let now = crate::grants::now_ms();
            assert!(restarted.vouch_flow(&grants, &statement, now).is_ok());
            assert!(agora_mesh::specialists::check_pins(
                &restarted.flow_team(P),
                &again,
                |_, _| true
            )
            .is_ok());
            assert!(!restarted.holds_pinned_run(P, "n", "b", Some([0xb2; 16])));
            assert!(restarted.holds_pinned_run(P, "n", "b", Some([0xb1; 16])));
        }
        // The revision the pin names was edited (the team drops the assignment with the old revision): the node, as the team's writer,
        // sees it itself.
        assert!(pinned_hold(&n.ctx, P, &again, &live));
        n.mesh
            .specialist_request(
                &v1::SpecialistRequest {
                    project_id: P.into(),
                    expected_team_version: n.mesh.flow_team(P).version(),
                    action: Some(v1::specialist_request::Action::Edit(
                        v1::SpecialistDefinition {
                            name: "Design".into(),
                            icon: "palette".into(),
                            base: v1::TeamRole::Developer as i32,
                            instructions: "Check focus and contrast".into(),
                            role: Some(v1::SpecialistRevision { id: 3, revision: 3 }),
                        },
                    )),
                },
                |_| true,
            )
            .unwrap();
        assert!(
            !pinned_hold(&n.ctx, P, &again, &live),
            "an edited specialist is no longer the pinned revision"
        );
    }

    /// ADR-0185 step 09c: the node's real give entry vouches for a pinned flow in the specialist domain (the one it was signed and kept
    /// in) and only while the whole pin holds; an ordinary statement and an enable stripped of its pins are not vouched for.
    #[test]
    fn the_real_give_vouches_for_a_pinned_flow_in_the_specialist_domain_and_checks_its_pins() {
        use crate::mesh_server::flow_driver::{FlowGive, FlowGiveRefusal};
        let (n, _) = giving("flow-give-pinned-domain");
        // The pinned enable of a member that is not running here (no agent runs under `b` in this harness).
        let enable = pinned_enable(
            &n,
            who("b", 2),
            vec![pin([0xb1; 16], 2, 2)],
            2,
            "dev-1",
            true,
        );
        let statement = enable.statement.clone().unwrap();
        let candidates = [identity_of(&who("b", 2)).unwrap()];
        let give = |pins: Option<&v1::SpecialistFlowEnable>| {
            let claimed = std::cell::Cell::new(false);
            let mut claim =
                |_: &str, _: &AgentId| -> Result<crate::mesh_server::DispatchClaim, Error> {
                    panic!("nothing to claim for")
                };
            flow_task_dispatch(
                &n.ctx,
                &mut FlowGive {
                    project: P,
                    task: "t-1",
                    flow: "give",
                    sha256: [0; 32],
                    team_version: 3,
                    expires_at_ms: u64::MAX,
                    statement: &statement,
                    pins,
                    candidates: &candidates,
                    now_ms: crate::grants::now_ms(),
                    claim: &mut claim,
                    claimed: &claimed,
                },
                &mut || true,
            )
        };
        // Judged as an ordinary statement, its signature does not hold: a signed specialist give is not given that way.
        assert_eq!(give(None), Err(FlowGiveRefusal::Refused("signature")));
        // In its own domain it is vouched for; its pins (no such revision in this team, no such run) do not hold now.
        assert_eq!(give(Some(&enable)), Err(FlowGiveRefusal::Refused("pins")));
        // The tag of the give names the pinned run for the pinned agent only (the give is typed into that run and no other).
        let tag = |pins: Option<&v1::SpecialistFlowEnable>, agent: &str| {
            let claimed = std::cell::Cell::new(false);
            let mut claim =
                |_: &str, _: &AgentId| -> Result<crate::mesh_server::DispatchClaim, Error> {
                    panic!("nothing to claim for")
                };
            flow_tag(
                &n.mesh,
                &FlowGive {
                    project: P,
                    task: "t-1",
                    flow: "give",
                    sha256: [3; 32],
                    team_version: 3,
                    expires_at_ms: u64::MAX,
                    statement: &statement,
                    pins,
                    candidates: &candidates,
                    now_ms: 1,
                    claim: &mut claim,
                    claimed: &claimed,
                },
                "n",
                &AgentId::new(agent),
            )
        };
        assert_eq!(tag(Some(&enable), "b").run, Some([0xb1; 16]));
        assert_eq!(tag(Some(&enable), "c").run, None);
        assert_eq!(tag(None, "b").run, None);
        assert_eq!(tag(Some(&enable), "b").flow, Some([3; 32]));
        // A forged one (signed in the ordinary domain) is not vouched for even with the pins attached.
        let forged = pinned_enable(
            &n,
            who("b", 2),
            vec![pin([0xb1; 16], 2, 2)],
            2,
            "dev-1",
            false,
        );
        assert_eq!(
            give(Some(&forged)),
            Err(FlowGiveRefusal::Refused("signature"))
        );
    }

    /// ADR-0185 step 09c, through the node's real give entry ([`flow_task_dispatch`]) and a real agent process: a pinned give signed in
    /// the specialist domain is vouched for there and its pins (revision, run, ledger identity, the process running it) hold, so it
    /// reaches the choice of agent; the same give for a run that is not the pinned one is refused at the pins, before any claim.
    /// (This harness names the project `p`, while a real agent's project is its repository's, so the agent is not "in the project"
    /// for the candidate filter and the give waits there: the claim itself is proven on the fake daemon above and, with a real agent
    /// and a real claim, by the hub-carried test of step 09a.)
    #[test]
    fn the_real_give_with_a_real_agent_passes_the_signature_and_the_pins_only_for_the_pinned_run() {
        use crate::mesh_server::flow_driver::FlowGive;
        if !agora_platform::LOCAL_SOCKETS_SUPPORTED
            || !agora_platform::PTY_SUPPORTED
            || !std::process::Command::new("sh")
                .args(["-c", "true"])
                .status()
                .is_ok_and(|s| s.success())
        {
            return;
        }
        let n = led("flow-give-real-pinned");
        guarded(&n);
        let repo = n.dir.join(P);
        std::fs::create_dir_all(&repo).unwrap();
        for args in [
            &["init", "-q", "-b", "main"][..],
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "maintenance.auto=false",
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                "init",
            ][..],
        ] {
            assert!(std::process::Command::new("git")
                .args(args)
                .current_dir(&repo)
                .status()
                .unwrap()
                .success());
        }
        n.ctx.sup().register(
            agora_adapters::Manifest::parse(
                "kind = \"shell\"\ndisplay_name = \"S\"\nversion = \"1\"\nmin_engine = 2\n[process]\nlaunch = [\"sh\", \"-c\", \"printf '\\\\033[?2004h'; exec sh\"]\n",
            )
            .unwrap(),
        );
        let begun = super::super::execute::execute(
            &n.ctx,
            &Cmd::AgentStart(v1::AgentStart {
                project_id: P.into(),
                kind: "shell".into(),
                ..Default::default()
            }),
        )
        .unwrap();
        let Some(v1::command_ok::Result::AgentStart(begun)) = begun.result else {
            panic!("not a start");
        };
        let target = AgentId::new(begun.agent_id);
        let run = supervisor_run(&n.ctx, &target).unwrap();
        n.ctx.ledger.as_ref().unwrap().observe(
            &v1::event::Body::AgentStarted(v1::AgentStarted {
                agent_id: target.as_str().into(),
                run_id: run.to_vec(),
                project_id: P.into(),
                kind: "shell".into(),
                ..Default::default()
            }),
            crate::grants::now_ms(),
        );
        // The program turns bracketed paste on (a dispatch is pasted, never typed).
        for _ in 0..100 {
            if n.ctx
                .sup()
                .terminal(&target)
                .is_some_and(|t| t.bracketed_paste())
            {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let me = v1::TeamAgentIdentity {
            node_id: "n".into(),
            agent_id: target.as_str().into(),
            first_run_id: run.to_vec(),
        };
        let exec = |cmd: Cmd| super::super::execute::execute(&n.ctx, &cmd).unwrap();
        exec(set(1, me.clone(), &run, v1::TeamRole::Developer));
        let specialist = |expected, action| {
            exec(Cmd::SpecialistRequest(v1::SpecialistRequest {
                project_id: P.into(),
                expected_team_version: expected,
                action: Some(action),
            }))
        };
        specialist(
            2,
            v1::specialist_request::Action::Create(v1::SpecialistDefinition {
                name: "Design".into(),
                icon: "palette".into(),
                base: v1::TeamRole::Developer as i32,
                instructions: "Check focus".into(),
                role: None,
            }),
        );
        specialist(
            3,
            v1::specialist_request::Action::Assign(v1::SpecialistAssignment {
                agent: Some(me.clone()),
                run_id: run.to_vec(),
                role: Some(v1::SpecialistRevision { id: 3, revision: 3 }),
            }),
        );
        let live = |a: &AgentId| supervisor_run(&n.ctx, a);
        let enable = pinned_enable(&n, me.clone(), vec![pin(run, 3, 3)], 4, "dev-1", true);
        flow_specialist_enable(
            &n.ctx,
            n.ctx.mesh.as_ref().unwrap(),
            &enable,
            crate::grants::now_ms(),
            &live,
        )
        .unwrap();
        let statement = enable.statement.clone().unwrap();
        let candidates = [identity_of(&me).unwrap()];
        let give = |pins: &v1::SpecialistFlowEnable| {
            let claimed = std::cell::Cell::new(false);
            let recorded = std::cell::RefCell::new(Vec::new());
            let mut claim =
                |_: &str, agent: &AgentId| -> Result<crate::mesh_server::DispatchClaim, Error> {
                    recorded.borrow_mut().push(agent.as_str().to_string());
                    Ok(crate::mesh_server::DispatchClaim {
                        asked: None,
                        prompt: "work".into(),
                        shared: false,
                        anchor: None,
                    })
                };
            let r = flow_task_dispatch(
                &n.ctx,
                &mut FlowGive {
                    project: P,
                    task: "t-1",
                    flow: "lead-dev",
                    sha256: statement.flow_sha256.as_slice().try_into().unwrap(),
                    team_version: statement.team_version,
                    expires_at_ms: u64::MAX,
                    statement: &statement,
                    pins: Some(pins),
                    candidates: &candidates,
                    now_ms: crate::grants::now_ms(),
                    claim: &mut claim,
                    claimed: &claimed,
                },
                &mut || true,
            );
            (r, recorded.into_inner())
        };
        // Another run than the one the process runs: refused before any claim.
        let other = pinned_enable(
            &n,
            me.clone(),
            vec![pin([0xee; 16], 3, 3)],
            4,
            "dev-1",
            true,
        );
        assert_eq!(
            give(&other),
            (
                Err(crate::mesh_server::flow_driver::FlowGiveRefusal::Refused(
                    "pins"
                )),
                Vec::new()
            )
        );
        // The pinned run, signed in its own domain: vouched and the pins hold, so it goes on to the agent choice (and no further here).
        assert_eq!(
            give(&enable),
            (
                Err(crate::mesh_server::flow_driver::FlowGiveRefusal::Wait(
                    "agent"
                )),
                Vec::new()
            )
        );
        assert!(pinned_hold(&n.ctx, P, &enable, &live));
        // ADR-0185 step 09c-2, the start of the give itself, on the real agent: a give tagged with another run than the one the process
        // runs is not started (nothing claimed); tagged with its run, it is claimed and typed into the agent.
        let project = n
            .ctx
            .sup()
            .list()
            .into_iter()
            .find(|v| v.id == target)
            .unwrap()
            .project
            .to_string();
        let start = |pinned: [u8; 16]| {
            let claimed = std::cell::Cell::new(0);
            let mut claim =
                |_: &str, _: &AgentId| -> Result<crate::mesh_server::DispatchClaim, Error> {
                    claimed.set(claimed.get() + 1);
                    Ok(crate::mesh_server::DispatchClaim {
                        asked: None,
                        prompt: "work".into(),
                        shared: false,
                        anchor: None,
                    })
                };
            let r = super::actions::task_dispatch_claiming(
                &n.ctx,
                &v1::TaskDispatch {
                    project_id: project.clone(),
                    task_id: "t-1".into(),
                    agent_id: target.as_str().into(),
                    by_user: "flow:lead-dev".into(),
                    ..Default::default()
                },
                Some(crate::task_dispatch::LeaderTag {
                    with_skips: true,
                    flow_ends: 0,
                    project: project.clone(),
                    grant_version: 4,
                    expires_at_ms: u64::MAX,
                    flow: Some([9; 32]),
                    run: Some(pinned),
                }),
                Some(&mut claim),
            );
            (r.map(|_| ()).map_err(|e| e.code), claimed.get())
        };
        assert!(free_for_a_give(&n.ctx, &n.mesh, &target), "between turns");
        assert_eq!(
            start([0xee; 16]),
            (Err(ErrorCode::MeshRecipientUnknown), 0),
            "another run than the pinned one is never started"
        );
        // t-15701: until its text and Enter are written, the node's next start would find it.
        let kept = &n.mesh.dispatches().kept;
        kept.open(&n.dir.join("data"));
        let given = crate::task_dispatch::Given {
            agent: target.clone(),
            task_id: "t-1".into(),
            shared: false,
            anchor: None,
            leader: None,
        };
        let line = n.ctx.sup().terminal(&target).unwrap().input_handle();
        line.unwrap().hold_writer_for_test(|| {
            assert_eq!(
                start(run),
                (Ok(()), 1),
                "the pinned run is claimed and given"
            );
            assert!(kept.has(&given), "not typed yet");
        });
        // t-15677: with a prompt just given to it, it is passed over by the next give.
        assert!(!free_for_a_give(&n.ctx, &n.mesh, &target));
        // The paste of a held give (`deliver_held`) reads the run in the guard that yields the terminal: another run is not pasted into
        // (the task is given back), the pinned run is.
        let held = |pinned: [u8; 16]| crate::task_dispatch::Held {
            prompt: "held".into(),
            given: crate::task_dispatch::Given {
                agent: target.clone(),
                task_id: "t-2".into(),
                shared: false,
                anchor: None,
                leader: Some(crate::task_dispatch::LeaderTag {
                    with_skips: true,
                    flow_ends: 0,
                    project: project.clone(),
                    grant_version: 4,
                    expires_at_ms: u64::MAX,
                    flow: Some([9; 32]),
                    run: Some(pinned),
                }),
            },
        };
        assert!(
            !crate::daemon::deliver_held(
                &n.ctx.supervisor,
                &n.mesh,
                &held([0xee; 16]),
                Default::default()
            ),
            "a held give pinned to another run is never pasted"
        );
        n.mesh.dispatches().claimed(&target, "t-2", false);
        assert!(crate::daemon::deliver_held(
            &n.ctx.supervisor,
            &n.mesh,
            &held(run),
            Default::default()
        ));
        // t-15678: while the agent is to wrap up for a pause, a held prompt waits, as for a turn; it goes once the pause is off.
        struct NoMail;
        impl crate::pause_run::Mail for NoMail {
            fn tell(&self, _: &crate::pause_run::Person, _: &AgentId, _: &str) -> Option<String> {
                None
            }
            fn unread(&self, _: &AgentId, _: &str) -> bool {
                false
            }
            fn take_back(&self, _: &AgentId, _: &str) -> bool {
                false
            }
        }
        assert!(crate::daemon::takes_held(&n.ctx.sup(), &target));
        let pauses = Arc::clone(n.ctx.sup().pauses());
        let at = std::time::Instant::now();
        let ask = crate::pause_run::Ask {
            id: "p1".into(),
            scope: None,
            by: crate::pause_run::Person {
                id: "person:p".into(),
                name: "P".into(),
            },
            text: "save".into(),
            off_text: "go on".into(),
            go_on: true,
            wait: std::time::Duration::from_secs(60),
        };
        pauses.open(ask, at).unwrap();
        let seen = crate::pause::Seen {
            turn: crate::pause::Turn::Runs,
            asks: false,
            queued: false,
            told: false,
            parent: None,
        };
        let here = crate::pause::Running {
            project: project.clone(),
            seen,
        };
        let agents = std::collections::BTreeMap::from([(target.as_str().to_string(), here)]);
        pauses.look(agents, &NoMail, |_: &str, _: &str| false, at);
        assert!(!crate::daemon::takes_held(&n.ctx.sup(), &target));
        pauses.change("p1", crate::pause::Pause::cancel).unwrap();
        assert!(crate::daemon::takes_held(&n.ctx.sup(), &target));
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while kept.has(&given) {
            assert!(std::time::Instant::now() < end, "typed, and still kept");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        // Let the previous prompt's Enter (150 ms after its text) finish before snapshotting `inputs()`.
        std::thread::sleep(std::time::Duration::from_millis(300));

        // t-18075 part 2 (b): HELD-ROW — a held card released before `deliver_held`'s job runs is settled and types nothing;
        // another agent's claim on the same card stays untouched.
        let other = AgentId::new("other-agent");
        let released = crate::task_dispatch::Held {
            prompt: "HELD_ROW_SECRET".into(),
            given: crate::task_dispatch::Given {
                agent: target.clone(),
                task_id: "t-held-row".into(),
                shared: false,
                anchor: None,
                leader: None,
            },
        };
        n.mesh.dispatches().kept.waits(&released.given, Some(run));
        n.mesh.dispatches().claimed(&target, "t-held-row", false);
        // Simulate release by `target` and re-claim by `other`.
        n.mesh.dispatches().task_over(&target, "t-held-row");
        n.mesh.dispatches().claimed(&other, "t-held-row", false);
        // A shell turns bracketed paste off while it runs the line before and on again at its next prompt; a held card whose program
        // has it off is dropped for that reason instead, so wait for the prompt (slow on a loaded machine).
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while !n
            .ctx
            .sup()
            .terminal(&target)
            .is_some_and(|t| t.bracketed_paste())
        {
            assert!(
                std::time::Instant::now() < end,
                "bracketed paste never came back"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let inputs_before = n
            .ctx
            .sup()
            .terminal(&target)
            .map(|t| t.inputs())
            .unwrap_or(0);
        assert!(crate::daemon::deliver_held(
            &n.ctx.supervisor,
            &n.mesh,
            &released,
            Default::default()
        ));
        std::thread::sleep(std::time::Duration::from_millis(250));
        assert_eq!(
            n.ctx
                .sup()
                .terminal(&target)
                .map(|t| t.inputs())
                .unwrap_or(0),
            inputs_before,
            "released held card must type zero bytes to the old agent"
        );
        assert!(
            n.mesh.dispatches().is_running(&other, "t-held-row", false),
            "other agent's claim must stay untouched"
        );
    }

    /// t-18075 part 2 helper: starts a real terminal agent with a `[[typed]]` box (`BOOT-FOOTER\n> `) where a person's typed
    /// words echo inside the box and Enter draws a fresh empty box.
    fn spawn_draft_box(n: &Node) -> Option<AgentId> {
        spawn_draft_box_without(n, &[])
    }

    /// [`spawn_draft_box`] of a kind that lacks the tables `without` (`ready`, `typed`) or its `input_box`.
    fn spawn_draft_box_without(n: &Node, without: &[&str]) -> Option<AgentId> {
        if !agora_platform::LOCAL_SOCKETS_SUPPORTED
            || !agora_platform::PTY_SUPPORTED
            || !std::process::Command::new("sh")
                .args(["-c", "true"])
                .status()
                .is_ok_and(|s| s.success())
        {
            return None;
        }
        let repo = n.dir.join(P);
        if !repo.join(".git").exists() {
            std::fs::create_dir_all(&repo).unwrap();
            for args in [
                &["init", "-q", "-b", "main"][..],
                &[
                    "-c",
                    "user.name=t",
                    "-c",
                    "user.email=t@t",
                    "-c",
                    "maintenance.auto=false",
                    "commit",
                    "-q",
                    "--allow-empty",
                    "-m",
                    "init",
                ][..],
            ] {
                assert!(std::process::Command::new("git")
                    .args(args)
                    .current_dir(&repo)
                    .status()
                    .unwrap()
                    .success());
            }
        }
        let manifest = concat!(
            "kind = \"draftbox\"\n",
            "display_name = \"DraftBox\"\n",
            "version = \"1\"\n",
            "min_engine = 52\n",
            "input_box = '^>[^\\S\\n]*([^\\n]*?)[^\\S\\n]*$'\n",
            "[[rules]]\nid = \"idle\"\nstate = \"idle\"\npriority = 1\nregion = \"bottom_non_empty_lines(12)\"\nregex = '^>'\nall = [{ contains = \"BOOT-FOOTER\" }]\n",
            "[[ready]]\nid = \"empty\"\nstate = \"idle\"\npriority = 1\nregion = \"bottom_non_empty_lines(12)\"\nregex = '^>[^\\S\\n]*$'\nall = [{ contains = \"BOOT-FOOTER\" }]\n",
            "[[typed]]\nid = \"typed\"\nstate = \"idle\"\npriority = 1\nregion = \"bottom_non_empty_lines(12)\"\nregex = '^>[^\\S\\n]+\\S'\nall = [{ contains = \"BOOT-FOOTER\" }]\n",
            "[process]\nlaunch = [\"sh\", \"-c\", \"printf '\\\\033[?2004h\\\\nBOOT-FOOTER\\\\n> '; while IFS= read -r _; do printf '\\\\nBOOT-FOOTER\\\\n> '; done\"]\n",
        );
        let manifest: String = manifest
            .split_inclusive('\n')
            .scan(false, |skip, line| {
                if line.starts_with('[') {
                    *skip = without.iter().any(|w| line.contains(w));
                }
                let lone = line.starts_with("input_box") && without.contains(&"input_box");
                Some(if *skip || lone { "" } else { line })
            })
            .collect();
        n.ctx
            .sup()
            .register(agora_adapters::Manifest::parse(&manifest).unwrap());
        let begun = super::super::execute::execute(
            &n.ctx,
            &Cmd::AgentStart(v1::AgentStart {
                project_id: P.into(),
                kind: "draftbox".into(),
                ..Default::default()
            }),
        )
        .unwrap();
        let Some(v1::command_ok::Result::AgentStart(begun)) = begun.result else {
            panic!("not a start");
        };
        let target = AgentId::new(begun.agent_id);
        let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while std::time::Instant::now() < end {
            let ready = {
                let sup = n.ctx.sup();
                sup.terminal(&target).is_some_and(|t| t.bracketed_paste())
                    && sup
                        .terminal_readiness(&target)
                        .is_some_and(|(s, d)| crate::task_dispatch::between_turns(s, d))
            };
            if ready {
                n.mesh
                    .mesh()
                    .lock()
                    .unwrap()
                    .register(agora_mesh::broker::AgentInfo {
                        id: target.clone(),
                        kind: "draftbox".into(),
                        node: "n".into(),
                        project: P.into(),
                        label: "draftbox".into(),
                        worktree: String::new(),
                        state: "idle".into(),
                    });
                return Some(target);
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        panic!("draftbox terminal never became ready");
    }

    fn type_and_wait_draft(n: &Node, target: &AgentId, draft: &str) {
        let input = n
            .ctx
            .sup()
            .terminal(target)
            .unwrap()
            .input_handle()
            .unwrap();
        input.write_input(draft.as_bytes()).unwrap();
        let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while std::time::Instant::now() < end {
            let sup = n.ctx.sup();
            if sup.check_box_for_prompt(target, "x").is_err() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        panic!("draft {draft:?} never matched [[typed]]");
    }

    fn send_enter_and_wait_empty(n: &Node, target: &AgentId) {
        let input = n
            .ctx
            .sup()
            .terminal(target)
            .unwrap()
            .input_handle()
            .unwrap();
        input.write_input(b"\r").unwrap();
        let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while std::time::Instant::now() < end {
            let sup = n.ctx.sup();
            if sup.check_box_for_prompt(target, "x").is_ok() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        panic!("box never cleared after Enter");
    }

    /// t-18075 part 2 (a-direct): with a real person's draft on screen (`check_box_for_prompt` says `Err`), a direct give via
    /// `task_dispatch_claiming` is held with zero bytes typed; once the person empties the box with Enter, the task goes once.
    #[test]
    fn a_direct_give_waits_for_a_persons_draft_then_goes_once() {
        let (n, _gives) = asking("flow-direct-draft");
        guarded(&n);
        let Some(target) = spawn_draft_box(&n) else {
            return;
        };
        type_and_wait_draft(&n, &target, "mine");
        let inputs_before = n.ctx.sup().terminal(&target).unwrap().inputs();
        let mut claim =
            |task: &str, _: &AgentId| -> Result<crate::mesh_server::DispatchClaim, Error> {
                Ok(crate::mesh_server::DispatchClaim {
                    asked: None,
                    prompt: format!("DIRECT_TASK_{task}"),
                    shared: false,
                    anchor: None,
                })
            };
        let proj = n
            .ctx
            .sup()
            .list()
            .into_iter()
            .find(|v| v.id == target)
            .unwrap()
            .project;
        let dispatch = v1::TaskDispatch {
            project_id: proj,
            task_id: "t-dir".into(),
            agent_id: target.as_str().into(),
            local_board_node_id: n.ctx.node_id.clone(),
            ..Default::default()
        };
        let ok = super::actions::task_dispatch_claiming(&n.ctx, &dispatch, None, Some(&mut claim))
            .unwrap();
        let Some(v1::command_ok::Result::TaskDispatch(res)) = ok.result else {
            panic!("not a TaskDispatch result");
        };
        assert!(res.queued, "direct give on a draft must be held: {res:?}");
        std::thread::sleep(std::time::Duration::from_millis(250));
        assert_eq!(
            n.ctx.sup().terminal(&target).unwrap().inputs(),
            inputs_before,
            "direct give must type zero bytes while the person's draft stands"
        );

        send_enter_and_wait_empty(&n, &target);
        let inputs_after_enter = n.ctx.sup().terminal(&target).unwrap().inputs();
        let seen = [crate::task_dispatch::Seen {
            id: target.clone(),
            running: true,
            terminal: true,
            run_id: None,
        }];
        let now = std::time::Instant::now();
        let back = n.mesh.dispatches().tick(
            &seen,
            now,
            now,
            |a| {
                (
                    crate::daemon::takes_held(&n.ctx.sup(), a),
                    std::time::Duration::ZERO,
                )
            },
            |h| crate::daemon::deliver_held(&n.ctx.supervisor, &n.mesh, h, Default::default()),
        );
        assert!(back.is_empty());
        // Wait for both the paste text and its Enter (150 ms after text) instead of a fixed sleep.
        let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while n.ctx.sup().terminal(&target).unwrap().inputs() < inputs_after_enter + 2 {
            assert!(
                std::time::Instant::now() < end,
                "task never typed text and Enter after box emptied"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let inputs_once = n.ctx.sup().terminal(&target).unwrap().inputs();
        let back = n.mesh.dispatches().tick(
            &seen,
            now + std::time::Duration::from_secs(1),
            now + std::time::Duration::from_secs(1),
            |a| {
                (
                    crate::daemon::takes_held(&n.ctx.sup(), a),
                    std::time::Duration::ZERO,
                )
            },
            |_| panic!("direct give must not be delivered twice"),
        );
        assert!(back.is_empty());
        assert_eq!(n.ctx.sup().terminal(&target).unwrap().inputs(), inputs_once);
    }

    fn task_notices(n: &Node, agent: &str) -> Vec<String> {
        let mesh = n.mesh.mesh();
        let mesh = mesh.lock().unwrap();
        let all = mesh.inbox(&AgentId::new(agent), None, 100).unwrap();
        let of = all.iter().filter(|m| m.kind == "task");
        of.map(|m| m.body.clone()).collect()
    }

    /// t-18749: a key typed between a task's text and its Enter keeps the Enter back: the card is open again at once, the leader hears of
    /// it once, no Enter follows on any later tick, and nothing else is pasted there, also after a restart of the node, until an Enter
    /// went out or a turn began. So for a kind with `[[typed]]` rules, without them, and with no box that can be read. With no key, or
    /// only a report of the window's terminal, the task goes out; with the person's own Enter it went out too, and none is added.
    #[test]
    fn a_key_typed_behind_a_tasks_text_keeps_its_enter_back_and_opens_the_card() {
        use std::time::{Duration, Instant};
        for (tag, without, key) in [
            ("typed", &[][..], Some(&b"x"[..])),
            ("untyped", &["typed"][..], Some(b"x")),
            ("blind", &["typed", "ready", "input_box"][..], Some(b"x")),
            ("nokey", &[][..], None),
            ("focus", &[][..], Some(b"\x1b[I")),
            ("enter", &[][..], Some(b"x\r")),
        ] {
            let n = led(&format!("flow-held-back-{tag}"));
            let Some(target) = spawn_draft_box_without(&n, without) else {
                return;
            };
            n.mesh.dispatches().kept.open(&n.dir.join("data"));
            let terminal = |f: &dyn Fn(&crate::terminal::TerminalHandle) -> u64| {
                f(n.ctx.sup().terminal(&target).unwrap())
            };
            let inputs = || terminal(&|t| t.inputs());
            let input = n.ctx.sup().terminal(&target).unwrap().input_handle();
            let input = input.unwrap();
            let wait = |what: &str, f: &dyn Fn() -> bool| {
                let end = Instant::now() + Duration::from_secs(10);
                while !f() {
                    assert!(Instant::now() < end, "{tag}: {what}");
                    std::thread::sleep(Duration::from_millis(1));
                }
            };
            let task = agent_task(&n, "work");
            let claim = n.mesh.dispatch_claim(P, &target, &task, None).unwrap();
            let held = crate::task_dispatch::Held {
                prompt: "DO THE WORK".into(),
                given: crate::task_dispatch::Given {
                    agent: target.clone(),
                    task_id: task.clone(),
                    shared: false,
                    anchor: claim.anchor,
                    leader: None,
                },
            };
            n.mesh.dispatches().claimed(&target, &task, false);
            let run = n.ctx.sup().live_run_id(&target);
            n.mesh.dispatches().kept.unmarked(&held.given, run);
            let before = inputs();
            std::thread::scope(|s| {
                s.spawn(|| n.mesh.paste_given(&input, &held));
                if let Some(key) = key {
                    wait("the text written", &|| inputs() > before);
                    input.write_input(key).unwrap();
                }
            });
            assert!(!n.mesh.dispatches().kept.has(&held.given), "{tag}: settled");
            let typed = 1 + u64::from(key.is_some());
            if key != Some(b"x") {
                assert_eq!(holder(&n, &task).as_deref(), Some(target.as_str()), "{tag}");
                // The person's own Enter took the text along: none is added.
                let enters = u64::from(tag != "enter");
                assert_eq!(inputs() - before, typed + enters, "{tag}: one Enter");
                assert!(!n.ctx.sup().box_left_behind(&target), "{tag}");
                assert!(task_notices(&n, "a").is_empty(), "{tag}");
                continue;
            }
            assert_eq!(holder(&n, &task), None, "{tag}: open again");
            assert!(!n.mesh.dispatches().runs_dispatched(&target), "{tag}");
            let said = task_notices(&n, "a");
            assert_eq!(said.len(), 1, "{tag}: {said:?}");
            assert!(
                said[0].contains(&task) && said[0].contains("someone was typing"),
                "{said:?}"
            );
            let left = || n.ctx.sup().box_left_behind(&target);
            wait("the text in the box", &left);
            // The ticker, which presses Enter again for a prompt of the node that still stands, leaves this one alone.
            let looked = Instant::now();
            while looked.elapsed() < Duration::from_millis(2500) {
                crate::supervisor::left_prompt::tick(&n.ctx.supervisor);
                n.mesh
                    .look_at_held_back(&n.ctx.supervisor, |_| Some(agora_core::AgentState::Idle));
                assert!(left(), "{tag}");
                assert!(!crate::daemon::takes_held(&n.ctx.sup(), &target), "{tag}");
                assert!(!free_for_a_give(&n.ctx, &n.mesh, &target), "{tag}");
                std::thread::sleep(Duration::from_millis(50));
            }
            assert_eq!(inputs() - before, typed, "{tag}: no Enter");
            // The next give waits and types nothing.
            let mut claim = |_: &str, _: &AgentId| {
                Ok(crate::mesh_server::DispatchClaim {
                    asked: None,
                    prompt: "THE NEXT WORK".into(),
                    shared: false,
                    anchor: None,
                })
            };
            let views = n.ctx.sup().list();
            let dispatch = v1::TaskDispatch {
                project_id: views.into_iter().find(|v| v.id == target).unwrap().project,
                task_id: "t-next".into(),
                agent_id: target.as_str().into(),
                local_board_node_id: n.ctx.node_id.clone(),
                ..Default::default()
            };
            let ok =
                super::actions::task_dispatch_claiming(&n.ctx, &dispatch, None, Some(&mut claim))
                    .unwrap();
            let Some(v1::command_ok::Result::TaskDispatch(res)) = ok.result else {
                panic!("not a TaskDispatch result");
            };
            assert!(res.queued, "{tag}: {res:?}");
            // The node starts again over the same folder, with the terminal kept: its memory of the writes is gone.
            n.ctx.sup().terminal(&target).unwrap().set_held_back(false);
            let kept = crate::task_dispatch::kept::Kept::default();
            kept.open(&n.dir.join("data"));
            assert_eq!(kept.boxes_left(|_| run), [(target.clone(), true)], "{tag}");
            assert_eq!(
                kept.boxes_left(|_| Some([0xee; 16])),
                [(target.clone(), false)],
                "{tag}: another run has another box"
            );
            n.mesh.restore_held_back(&n.ctx.sup());
            assert!(left(), "{tag}: known after the restart");
            assert_eq!(inputs() - before, typed, "{tag}: nothing typed");
            if tag == "blind" {
                // A turn began: what stood in the box went with it.
                n.mesh.look_at_held_back(&n.ctx.supervisor, |_| {
                    Some(agora_core::AgentState::Working)
                });
            } else {
                input.write_input(b"\r").unwrap();
                n.mesh
                    .look_at_held_back(&n.ctx.supervisor, |_| Some(agora_core::AgentState::Idle));
            }
            assert!(!left(), "{tag}: the box let it go");
            assert!(
                n.mesh.dispatches().kept.boxes_left(|_| run).is_empty(),
                "{tag}: forgotten"
            );
        }
    }

    /// t-18749: a flow's give whose Enter was held back stands at that very give again: nobody gave the card back, and no way drawn for
    /// that is followed.
    /// t-19467: the leader hears of the text in that box, also when the flow has given the card as often as it may.
    #[test]
    fn a_flows_give_held_back_stands_at_its_give_again() {
        for used_up in [false, true] {
            let w = with_agent(&format!("flow-give-held-back-{used_up}"));
            let (n, ctx) = (&w.n, &w.n.ctx);
            n.mesh
                .give_back_untyped_of_last_run(&n.dir.join("data"), |_| None);
            let (_, sent) = super::super::actions::submit_to_adapter_inner(
                ctx,
                ctx.sup(),
                &w.agent,
                "hold:busy",
                Vec::new(),
                Vec::new(),
                |_| (),
            );
            assert_eq!(sent.map_err(|e| e.code), Ok((false, 0)));
            let task = agent_task(n, "work");
            let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
            n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
            assert_eq!(holder(n, &task).as_deref(), Some(w.agent.as_str()));
            let (_, given) = n.mesh.dispatches().queued_flow_gives().remove(0);
            let held = crate::task_dispatch::Held {
                prompt: "work".into(),
                given,
            };
            if used_up {
                // The flow gave this card again as often as it may, so this time it is given back as any other.
                let sha = held.given.leader.as_ref().unwrap().flow.unwrap();
                while n.mesh.dispatches().kept.once_more(&sha, &task) {}
            }
            let back = Ok(crate::task_dispatch::PasteOutcome::HeldBack);
            assert!(!n.mesh.paste_given_outcome(&held, back, None));
            assert_eq!(holder(n, &task), None);
            if !used_up {
                let run = stored_flow(n)["run"].clone();
                assert_eq!(
                    (&run["phase"]["kind"], &run["loop_count"]),
                    (&"at".into(), &0.into()),
                    "{run}"
                );
                let card = n.mesh.read_own_board(P, &task).unwrap();
                let missed = card
                    .history
                    .iter()
                    .filter(|e| e.text == "give · not_delivered · went back 0");
                assert_eq!(missed.count(), 1, "{:?}", card.history);
            }
            assert!(!n.mesh.dispatches().kept.has(&held.given));
            // t-19467: the leader hears whose box holds the text, once, and is not asked to give the card again.
            let said = task_notices(n, "a");
            assert_eq!(said.len(), 1, "{used_up}: {said:?}");
            for word in [&*task, w.agent.as_str(), "someone was typing", "flow gave"] {
                assert!(said[0].contains(word), "{word}: {said:?}");
            }
            assert!(!said[0].contains("Give it again"), "{said:?}");
        }
    }

    /// t-18075 part 2 (a-held): with a real person's draft on screen, a held give waits; once the person empties the box, it goes once.
    #[test]
    fn a_held_give_waits_for_a_persons_draft_then_goes_once() {
        let (n, _gives) = asking("flow-held-draft");
        guarded(&n);
        let Some(target) = spawn_draft_box(&n) else {
            return;
        };
        type_and_wait_draft(&n, &target, "mine");
        let inputs_before = n.ctx.sup().terminal(&target).unwrap().inputs();
        let t0 = std::time::Instant::now();
        let tok = n.mesh.dispatches().reserve(&target, t0).unwrap();
        let held = crate::task_dispatch::Held {
            prompt: "HELD_TASK_SECRET".into(),
            given: crate::task_dispatch::Given {
                agent: target.clone(),
                task_id: "t-held".into(),
                shared: false,
                anchor: None,
                leader: None,
            },
        };
        n.mesh.dispatches().claimed(&target, "t-held", false);
        assert!(n.mesh.dispatches().fill(tok, held));
        let seen = [crate::task_dispatch::Seen {
            id: target.clone(),
            running: true,
            terminal: true,
            run_id: None,
        }];
        let mut delivered = 0;
        let back = n.mesh.dispatches().tick(
            &seen,
            t0,
            t0,
            |a| {
                (
                    crate::daemon::takes_held(&n.ctx.sup(), a),
                    std::time::Duration::ZERO,
                )
            },
            |h| {
                delivered += 1;
                crate::daemon::deliver_held(&n.ctx.supervisor, &n.mesh, h, Default::default())
            },
        );
        assert!(back.is_empty());
        assert_eq!(
            delivered, 0,
            "held give must wait while person's draft stands"
        );
        assert_eq!(
            n.ctx.sup().terminal(&target).unwrap().inputs(),
            inputs_before
        );

        send_enter_and_wait_empty(&n, &target);
        let inputs_after_enter = n.ctx.sup().terminal(&target).unwrap().inputs();
        let t1 = t0 + std::time::Duration::from_secs(1);
        let back = n.mesh.dispatches().tick(
            &seen,
            t1,
            t1,
            |a| {
                (
                    crate::daemon::takes_held(&n.ctx.sup(), a),
                    std::time::Duration::ZERO,
                )
            },
            |h| {
                delivered += 1;
                crate::daemon::deliver_held(&n.ctx.supervisor, &n.mesh, h, Default::default())
            },
        );
        assert!(back.is_empty());
        assert_eq!(delivered, 1, "held give must go once box empties");
        // Wait for both the paste text and its Enter (150 ms after text) instead of a fixed sleep.
        let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while n.ctx.sup().terminal(&target).unwrap().inputs() < inputs_after_enter + 2 {
            assert!(
                std::time::Instant::now() < end,
                "held task never typed text and Enter after box emptied"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let inputs_once = n.ctx.sup().terminal(&target).unwrap().inputs();
        let t2 = t1 + std::time::Duration::from_secs(1);
        let back = n.mesh.dispatches().tick(
            &seen,
            t2,
            t2,
            |a| {
                (
                    crate::daemon::takes_held(&n.ctx.sup(), a),
                    std::time::Duration::ZERO,
                )
            },
            |_| panic!("held give must not be delivered twice"),
        );
        assert!(back.is_empty());
        assert_eq!(n.ctx.sup().terminal(&target).unwrap().inputs(), inputs_once);
    }

    /// t-18075 part 2 (c): on a plain board (no anchor), when the same agent releases a card and claims it anew, a stale
    /// `deliver_held` job running while `is_running` is false settles without calling `give_back_with_reason`, so the real board
    /// still says the card is claimed by that agent.
    #[test]
    fn stale_plain_board_job_leaves_same_agents_new_claim_alone() {
        let (n, _gives) = asking("flow-plain-reclaim");
        guarded(&n);
        let Some(target) = spawn_draft_box(&n) else {
            return;
        };
        let task = agent_task(&n, "plain-reclaim");
        n.mesh
            .board_change_for_test(P, |m| {
                m.task_claim(&target, &task).map_err(|_| invalid("claim"))?;
                if !m.task_release(&target, &task) {
                    return Err(invalid("release"));
                }
                m.task_claim(&target, &task).map_err(|_| invalid("reclaim"))
            })
            .unwrap();
        assert_eq!(holder(&n, &task).as_deref(), Some(target.as_str()));

        let stale = crate::task_dispatch::Held {
            prompt: "STALE_PLAIN_SECRET".into(),
            given: crate::task_dispatch::Given {
                agent: target.clone(),
                task_id: task.clone(),
                shared: false,
                anchor: None,
                leader: None,
            },
        };
        n.mesh.dispatches().kept.open(&n.dir.join("data"));
        n.mesh.dispatches().kept.waits(&stale.given, None);
        assert!(
            n.mesh.dispatches().kept.has(&stale.given),
            "kept row must exist before deliver_held runs"
        );
        // Simulate the window after `task_over` before the new `claimed` was recorded.
        n.mesh.dispatches().task_over(&target, &task);
        let inputs_before = n.ctx.sup().terminal(&target).unwrap().inputs();
        assert!(crate::daemon::deliver_held(
            &n.ctx.supervisor,
            &n.mesh,
            &stale,
            Default::default()
        ));
        let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while n.mesh.dispatches().kept.has(&stale.given) {
            assert!(std::time::Instant::now() < end, "stale row never settled");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(
            n.ctx.sup().terminal(&target).unwrap().inputs(),
            inputs_before,
            "stale plain-board job must type zero bytes"
        );
        assert_eq!(
            holder(&n, &task).as_deref(),
            Some(target.as_str()),
            "plain board must still say claimed by the same agent"
        );
    }

    /// t-18075 part 2 (d): on a durable board with an anchor, when a release was refused by the board after `task_over` cleared
    /// `running`, the real `deliver_held` job gives the card back with `Refused` so the real board reopens it instead of leaving
    /// it stuck claimed with its text gone.
    #[test]
    fn refused_release_with_anchor_reopens_the_card_on_the_board() {
        let (n, _gives) = reviewing_on(led("flow-refused-rel"), reviewer_a(), REVIEWED);
        guarded(&n);
        let Some(target) = spawn_draft_box(&n) else {
            return;
        };
        let task2 = agent_task(&n, "refused-rel-real");
        n.mesh
            .board_change_for_test(P, |m| {
                m.task_claim(&AgentId::new("b"), &task2)
                    .map_err(|_| invalid("claim"))
            })
            .unwrap();
        n.mesh
            .board_handoff_for_test(P, "b", target.as_str(), &task2)
            .unwrap();
        assert_eq!(holder(&n, &task2).as_deref(), Some(target.as_str()));
        let rev2 = n.mesh.claim_revision_of(P, &task2).unwrap().unwrap();
        let held2 = crate::task_dispatch::Held {
            prompt: "REFUSED_REL_SECRET".into(),
            given: crate::task_dispatch::Given {
                agent: target.clone(),
                task_id: task2.clone(),
                shared: false,
                anchor: Some(crate::task_dispatch::DispatchAnchor {
                    project: P.into(),
                    revision: rev2,
                    previous: None,
                }),
                leader: None,
            },
        };
        n.mesh.dispatches().kept.waits(&held2.given, None);
        n.mesh.dispatches().claimed(&target, &task2, false);
        // Simulate `task_over` having run before the board refused the release.
        n.mesh.dispatches().task_over(&target, &task2);
        let inputs_before = n.ctx.sup().terminal(&target).unwrap().inputs();
        assert!(crate::daemon::deliver_held(
            &n.ctx.supervisor,
            &n.mesh,
            &held2,
            Default::default()
        ));
        let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while holder(&n, &task2).is_some() {
            assert!(
                std::time::Instant::now() < end,
                "board must reopen the card after a refused release"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(
            n.ctx.sup().terminal(&target).unwrap().inputs(),
            inputs_before,
            "refused release must type zero bytes"
        );
    }

    /// t-18075 part 2 (e): with a real person's draft standing on screen, `tick` holds the task until `HOLD_FOR` expires, then
    /// returns it once and `give_back_with_reason` reopens it on the real board.
    #[test]
    fn hold_for_with_a_real_draft_gives_the_task_back_once() {
        let (n, _gives) = asking("flow-hold-for-draft");
        guarded(&n);
        let Some(target) = spawn_draft_box(&n) else {
            return;
        };
        type_and_wait_draft(&n, &target, "mine");
        let task = agent_task(&n, "hold-exp");
        n.mesh
            .board_change_for_test(P, |m| {
                m.task_claim(&target, &task).map_err(|_| invalid("claim"))
            })
            .unwrap();
        assert_eq!(holder(&n, &task).as_deref(), Some(target.as_str()));

        let disp = crate::task_dispatch::Dispatches::default();
        let t0 = std::time::Instant::now();
        let tok = disp.reserve(&target, t0).unwrap();
        let held = crate::task_dispatch::Held {
            prompt: "HOLD_FOR_SECRET".into(),
            given: crate::task_dispatch::Given {
                agent: target.clone(),
                task_id: task.clone(),
                shared: false,
                anchor: None,
                leader: None,
            },
        };
        assert!(disp.fill(tok, held));
        let seen = [crate::task_dispatch::Seen {
            id: target.clone(),
            running: true,
            terminal: true,
            run_id: None,
        }];
        let before = t0 + crate::task_dispatch::HOLD_FOR - std::time::Duration::from_secs(1);
        assert!(disp
            .tick(
                &seen,
                before,
                before,
                |a| (
                    crate::daemon::takes_held(&n.ctx.sup(), a),
                    std::time::Duration::ZERO
                ),
                |_| panic!("must not deliver while person's draft stands"),
            )
            .is_empty());
        assert_eq!(holder(&n, &task).as_deref(), Some(target.as_str()));

        let at_expiry = t0 + crate::task_dispatch::HOLD_FOR;
        let back = disp.tick(
            &seen,
            at_expiry,
            at_expiry,
            |a| {
                (
                    crate::daemon::takes_held(&n.ctx.sup(), a),
                    std::time::Duration::ZERO,
                )
            },
            |_| panic!("must not deliver at HOLD_FOR"),
        );
        assert_eq!(back.len(), 1);
        n.mesh
            .give_back_with_reason(&back[0], v1::DispatchFailureReason::Refused);
        assert!(
            holder(&n, &task).is_none(),
            "card must be open on the real board after HOLD_FOR"
        );
        assert!(disp
            .tick(
                &seen,
                at_expiry + std::time::Duration::from_secs(1),
                at_expiry + std::time::Duration::from_secs(1),
                |a| (
                    crate::daemon::takes_held(&n.ctx.sup(), a),
                    std::time::Duration::ZERO
                ),
                |_| panic!("must not deliver after expiry"),
            )
            .is_empty());
    }

    /// t-18238: proves `deliver_by_rule_seen` (used by `mesh_notice.rs`) types zero bytes while a person's draft stands in a real
    /// `[[typed]]` / `[[ready]]` box and delivers once the empty box is redrawn.
    #[test]
    fn a_mail_notice_waits_for_a_persons_draft() {
        let (n, _gives) = asking("flow-notice-draft");
        guarded(&n);
        let Some(target) = spawn_draft_box(&n) else {
            return;
        };
        type_and_wait_draft(&n, &target, "mine");
        let inputs_before = n.ctx.sup().terminal(&target).unwrap().inputs();
        let (res, seen) = crate::spawn::deliver_by_rule_seen(
            &n.ctx.supervisor,
            &target,
            "NOTICE_MAIL_WAITING",
            true,
            || {},
        );
        assert_eq!(res, Err(crate::spawn::StartupRefusal::NotReady), "{seen:?}");
        assert_eq!(
            n.ctx.sup().terminal(&target).unwrap().inputs(),
            inputs_before,
            "notice must type zero bytes while person's draft stands"
        );
        // Once the person sends their draft with Enter and the empty box is redrawn, the same notice call proceeds.
        send_enter_and_wait_empty(&n, &target);
        let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while std::time::Instant::now() < end {
            let ready = n
                .ctx
                .sup()
                .screen_check(&target, "NOTICE_MAIL_WAITING")
                .is_some_and(|c| c.ready);
            if ready {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let inputs_after_enter = n.ctx.sup().terminal(&target).unwrap().inputs();
        let (res2, seen2) = crate::spawn::deliver_by_rule_seen(
            &n.ctx.supervisor,
            &target,
            "NOTICE_MAIL_WAITING",
            true,
            || {},
        );
        assert!(
            res2.is_ok() || res2 == Err(crate::spawn::StartupRefusal::Typed),
            "{res2:?} {seen2:?}"
        );
        assert!(
            n.ctx.sup().terminal(&target).unwrap().inputs() > inputs_after_enter,
            "notice must type into the box once it is free"
        );
    }

    /// ADR-0169 decision 4 (t-6003 S3b-3c): once the developer reported the task, the check runs in its checkout. Passing, the run
    /// goes on (the leader told); failing, its tail is kept with the run and goes back to the developer with the work (Amendment F). Each check
    /// is written as sent before it runs.
    #[test]
    fn a_flows_check_runs_where_the_reported_work_is_and_its_outcome_picks_the_way() {
        let pass = if cfg!(windows) {
            "if exist pass (exit 0) else (echo boom & exit 1)"
        } else {
            "if [ -f pass ]; then exit 0; fi; echo boom; exit 1"
        };
        let (n, gives, _checks, _, _) = checking("flow-check", pass);
        std::fs::write(n.dir.join("checkout").join("pass"), "").unwrap();
        let first = agent_task(&n, "first");
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        drive_until(&n, &mut cache, |f| f["given_agent"] == "b");
        report(&n, &first);
        drive_until(&n, &mut cache, |f| f["task"].is_null());
        assert_eq!(
            flow_notices(&n, "a"),
            vec![format!("[flow checked] Passed. (task {first})")]
        );
        // The next task fails its check: the tail goes along with the work.
        std::fs::remove_file(n.dir.join("checkout").join("pass")).unwrap();
        let second = agent_task(&n, "second");
        drive_until(&n, &mut cache, |f| {
            f["task"] == second.as_str() && f["given_agent"] == "b"
        });
        report(&n, &second);
        let flow = drive_until(&n, &mut cache, |_| gives.prompts.lock().unwrap().len() == 3);
        assert!(
            flow["run"]["tail"].as_str().unwrap().contains("boom"),
            "{flow}"
        );
        assert_eq!(flow["run"]["loop_count"], 1);
        assert!(flow["run"].get("paused").is_none(), "{flow}");
        let prompt = gives.prompts.lock().unwrap()[2].clone();
        assert!(
            prompt.contains("The tests failed.") && prompt.contains("boom"),
            "{prompt}"
        );
        // t-15780: the card still shows that output while the developer works on it again.
        let card = n.mesh.card_run_for_test(&second).unwrap();
        assert!(card.note.starts_with("The tests failed."), "{card:?}");
        assert!(card.check_output.contains("boom"), "{card:?}");
    }

    /// Amendment F decision 4: the person accepts or returns the report between the flow's decision to take it back and its write: their
    /// word stands, and the developer does not get the card for the failed check.
    #[test]
    fn the_persons_word_just_before_a_failed_check_takes_the_report_back_stands() {
        for accept in [true, false] {
            let (n, gives, ..) = checking(&format!("flow-fails-decided-{accept}"), "exit 1");
            let task = agent_task(&n, "work");
            let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
            drive_until(&n, &mut cache, |f| f["given_agent"] == "b");
            report(&n, &task);
            drive_until(&n, &mut cache, |f| {
                f["run"]["phase"]["kind"] == "check_sent"
            });
            let (mesh, id) = (Arc::clone(&n.mesh), task.clone());
            *gives.between.lock().unwrap() = Some(Box::new(move || {
                mesh.board_change_for_test(P, |m| {
                    m.review_decide(P, &id, 1, "dev-1", accept, crate::grants::now_ms())
                        .map_err(|_| invalid("task"))
                })
                .unwrap();
            }));
            drive_until(&n, &mut cache, |f| {
                f["run"].is_null() || f["task"].is_null()
            });
            let review = task_of(&n, &task).review.unwrap().metadata;
            assert_eq!(review.reviewer_id, "dev-1", "accept: {accept}");
            assert_eq!(review.report_revision, 1);
            assert_eq!(gives.prompts.lock().unwrap().len(), 1, "accept: {accept}");
            assert!(
                gives.between.lock().unwrap().is_none(),
                "it came in between"
            );
        }
    }

    /// t-15843: on a machine's own board the developer hands its card to another one of the slot, which reports it before the flow looks:
    /// the check runs for that one and the card goes on. Handed to the leader, who reports it, no check runs and the run ends.
    #[test]
    fn a_card_handed_on_and_reported_at_once_is_checked_for_its_new_agent() {
        for inside in [true, false] {
            let tag = format!("flow-handed-{inside}");
            let (n, _gives, _checks, _, _) = checking(&tag, "echo ran > ran");
            if inside {
                n.run(set(3, who("a", 1), &RUN_A, v1::TeamRole::Developer))
                    .unwrap();
            }
            let task = agent_task(&n, "work");
            let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
            let flow = drive_until(&n, &mut cache, |f| f["given_agent"].is_string());
            let first = flow["given_agent"].as_str().unwrap().to_owned();
            let to = if first == "a" { "b" } else { "a" };
            n.mesh
                .board_change_for_test(P, |m| {
                    let now = crate::grants::now_ms();
                    m.handoff(&AgentId::new(&first), to, Some(&task), "yours", &[], now)
                        .map_err(|_| invalid("task"))?;
                    m.task_complete(&AgentId::new(to), &task, "done")
                        .map_err(|_| invalid("task"))
                })
                .unwrap();
            // A check asked for the first agent would be refused here, and the run paused with the card still in hand.
            drive_until(&n, &mut cache, |f| f["task"].is_null());
            let ran = n.dir.join("checkout").join("ran").exists();
            assert_eq!(ran, inside, "handed to {to}");
            if !inside {
                let told = flow_notices(&n, "a");
                assert_eq!(told.len(), 1, "{told:?}");
                assert!(told[0].contains("handed to an agent outside the flow"));
            }
        }
    }

    /// t-17882: a card handed on and reported before the flow looks is taken back after a failed check too. In Review this board keeps no
    /// number of its claim: the report's own says that it is the one the check judged.
    #[test]
    fn a_card_handed_on_and_reported_at_once_goes_back_after_a_failed_check() {
        let (n, gives, ..) = checking("flow-handed-fails", "exit 1");
        n.run(set(3, who("a", 1), &RUN_A, v1::TeamRole::Developer))
            .unwrap();
        let task = agent_task(&n, "work");
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        let flow = drive_until(&n, &mut cache, |f| f["given_agent"].is_string());
        let first = flow["given_agent"].as_str().unwrap().to_owned();
        let to = if first == "a" { "b" } else { "a" };
        n.mesh
            .board_change_for_test(P, |m| {
                let now = crate::grants::now_ms();
                m.handoff(&AgentId::new(&first), to, Some(&task), "yours", &[], now)
                    .map_err(|_| invalid("task"))?;
                m.task_complete(&AgentId::new(to), &task, "done")
                    .map_err(|_| invalid("task"))
            })
            .unwrap();
        let flow = drive_until(&n, &mut cache, |f| {
            gives.prompts.lock().unwrap().len() == 2 || f["run"]["paused"].is_string()
        });
        assert_eq!(flow["run"]["paused"], serde_json::Value::Null, "{flow}");
        assert!(holder(&n, &task).is_some());
        let review = task_of(&n, &task).review.unwrap().metadata;
        assert_eq!(review.reviewer_id, "flow:checked");
    }

    /// t-18307: in Review this board counts a reported card as current whatever number the run names, also none (t-17882). A card
    /// handed to an agent outside the slot and reported there before the flow looks left the run (`elsewhere`): no check judges that
    /// report, nothing takes it back, and nothing gives it to the run's agent. The card stays in Review for the person.
    #[test]
    fn a_card_reported_outside_the_slot_is_neither_checked_nor_given_again() {
        let (n, gives, ..) = checking("flow-reported-elsewhere", "exit 1");
        let task = agent_task(&n, "work");
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        drive_until(&n, &mut cache, |f| f["given_agent"] == "b");
        // `a` is the leader, not of the slot `developer`.
        n.mesh
            .board_change_for_test(P, |m| {
                let now = crate::grants::now_ms();
                m.handoff(&AgentId::new("b"), "a", Some(&task), "yours", &[], now)
                    .map_err(|_| invalid("task"))?;
                m.task_complete(&AgentId::new("a"), &task, "done")
                    .map_err(|_| invalid("task"))
            })
            .unwrap();
        let flow = drive_until(&n, &mut cache, |f| {
            f["run"].is_null()
                || f["run"]["paused"].is_string()
                || gives.prompts.lock().unwrap().len() > 1
        });
        assert!(flow["run"].is_null(), "the run let the card go: {flow}");
        assert_eq!(gives.prompts.lock().unwrap().len(), 1, "{flow}");
        let card = task_of(&n, &task);
        assert_eq!(
            card.status,
            agora_mesh::broker::TaskStatus::Review,
            "{flow}"
        );
        assert_eq!(holder(&n, &task), None);
        assert!(
            card.review
                .as_ref()
                .is_none_or(|r| r.metadata.reviewer_id != "flow:checked"),
            "no check judged it: {flow}"
        );
    }

    // docs/specs/flows.md: a refused check pauses its run. A failed board write
    // must not lose the answer and leave the run waiting for a second one.
    #[test]
    fn a_check_answer_survives_a_temporary_board_write_failure() {
        let (n, _, checks, on, _) = checking("flow-answer-write", "exit 0");
        on.store(false, std::sync::atomic::Ordering::SeqCst);
        let task = agent_task(&n, "work");
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        drive_until(&n, &mut cache, |f| f["given_agent"] == "b");
        report(&n, &task);
        // The refusal is queued synchronously when the check is sent.
        drive_until(&n, &mut cache, |f| {
            f["run"]["phase"]["kind"] == "check_sent"
        });
        fail_one_answer_write(&n, &mut cache);
        n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
        let flow = stored_flow(&n);
        assert_eq!(flow["run"]["paused"], "refused", "{flow}");
        assert_eq!(flow["run"]["phase"]["kind"], "at");
        assert_eq!(checks.running(), 0);
        assert_eq!(n.mesh.drive_flows(crate::grants::now_ms(), &mut cache), 0);
    }

    /// Amendment F: a check that failed takes its report back on a board with Review, once its developer is free. What the run knows of
    /// the report is kept beside the store through a restart until then; without that file it is not known, and no report is taken.
    #[test]
    fn a_failed_check_takes_the_report_back_on_a_board_with_review() {
        let (n, gives, ..) = checking("flow-fails-review", "exit 1");
        let data = n.dir.join("data");
        let beside = data.join("local-task-board-reports.json");
        let task = agent_task(&n, "work");
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        drive_until(&n, &mut cache, |f| f["given_agent"] == "b");
        report(&n, &task);
        // Its developer is busy, so the way back waits.
        let busy = crate::mesh_server::flow_driver::FlowGiveRefusal::Wait("busy");
        *gives.refusal.lock().unwrap() = Some(busy);
        let flow = drive_until(&n, &mut cache, |f| f["run"]["sent_back"] == true);
        n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
        assert_eq!(gives.prompts.lock().unwrap().len(), 1, "{flow}");
        assert!(
            !flow.to_string().contains("refused"),
            "nothing new in the store: {flow}"
        );
        assert_eq!(n.mesh.said_of_reports_for_test(P), vec!["1 refused"]);
        let after_a_restart = |tag: &str| {
            let again = crate::mesh_server::MeshServer::new(
                &n.dir.join(tag),
                agora_mesh::broker::Limits::default(),
            )
            .unwrap();
            again.open_local_boards(&data, "n", &BTreeSet::from([P.to_string()]));
            again.said_of_reports_for_test(P)
        };
        assert_eq!(after_a_restart("r1"), vec!["1 refused"]);
        let kept = std::fs::read(&beside).unwrap();
        std::fs::write(&beside, b"{").unwrap();
        assert!(after_a_restart("r2").is_empty());
        std::fs::remove_file(&beside).unwrap();
        assert!(after_a_restart("r3").is_empty());
        std::fs::write(&beside, kept).unwrap();
        // Free again: the work goes back to it, and the next report has the next number.
        *gives.refusal.lock().unwrap() = None;
        drive_until(&n, &mut cache, |_| gives.prompts.lock().unwrap().len() == 2);
        assert_eq!(holder(&n, &task).as_deref(), Some("b"));
        // The run knows of no report now, but which one the card had at this give, so that an old Return is not read again (t-17325).
        assert_eq!(n.mesh.said_of_reports_for_test(P), vec!["0 after 1"]);
        assert_eq!(after_a_restart("r4"), vec!["0 after 1"]);
        let review = task_of(&n, &task).review.unwrap().metadata;
        assert_eq!(review.reviewer_id, "flow:checked");
        assert_eq!(review.state(), v1::TaskReviewState::Returned);
        report(&n, &task);
        let review = task_of(&n, &task).review.unwrap().metadata;
        assert_eq!(review.report_revision, 2);
    }

    /// t-18489 (row t-17882): the node stops after the check's no is in the board's store and before the file beside it follows. Started
    /// again, the run still knows that the report it went on from got a no, so the person's Return of it is theirs, not the check's.
    #[test]
    fn a_no_survives_a_stop_between_the_store_and_the_file_beside_it() {
        let (n, gives, ..) = checking("flow-no-stop", "exit 1");
        let data = n.dir.join("data");
        let task = agent_task(&n, "work");
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        drive_until(&n, &mut cache, |f| f["given_agent"] == "b");
        report(&n, &task);
        let busy = crate::mesh_server::flow_driver::FlowGiveRefusal::Wait("busy");
        *gives.refusal.lock().unwrap() = Some(busy);
        n.mesh.stop_after_store_for_test();
        let flow = drive_until(&n, &mut cache, |f| f["run"]["sent_back"] == true);
        assert_eq!(
            n.mesh.said_of_reports_for_test(P),
            vec!["1 refused"],
            "{flow}"
        );
        let again = crate::mesh_server::MeshServer::new(
            &n.dir.join("again"),
            agora_mesh::broker::Limits::default(),
        )
        .unwrap();
        again.open_local_boards(&data, "n", &BTreeSet::from([P.to_string()]));
        assert_eq!(again.said_of_reports_for_test(P), vec!["1 refused"]);
    }

    /// t-18489: the board started again while the file of the runs' reports could not be read, so it does not know what the file holds;
    /// then the file can be read again, and a commit that has nothing to do with the run goes through, or fails after the file was
    /// written ahead of the store. Either way the run's word stays in the file for the store that is left: read late, the run takes it,
    /// and unreadable is not empty.
    fn a_word_the_board_could_not_read_is_not_written_over(goes_through: bool) {
        let (n, gives, ..) = checking(&format!("flow-no-unread-{goes_through}"), "exit 1");
        let data = n.dir.join("data");
        let beside = data.join("local-task-board-reports.json");
        let task = agent_task(&n, "work");
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        drive_until(&n, &mut cache, |f| f["given_agent"] == "b");
        report(&n, &task);
        let busy = crate::mesh_server::flow_driver::FlowGiveRefusal::Wait("busy");
        *gives.refusal.lock().unwrap() = Some(busy);
        drive_until(&n, &mut cache, |f| f["run"]["sent_back"] == true);
        assert_eq!(n.mesh.said_of_reports_for_test(P), vec!["1 refused"]);
        let opened = |tag: &str| {
            let board = crate::mesh_server::MeshServer::new(
                &n.dir.join(tag),
                agora_mesh::broker::Limits::default(),
            )
            .unwrap();
            board.open_local_boards(&data, "n", &BTreeSet::from([P.to_string()]));
            board
        };
        // A folder where the file is: it cannot be read.
        let aside = data.join("reports-aside");
        std::fs::rename(&beside, &aside).unwrap();
        std::fs::create_dir(&beside).unwrap();
        let again = opened(&format!("again-{goes_through}"));
        assert!(again.said_of_reports_for_test(P).is_empty());
        std::fs::remove_dir(&beside).unwrap();
        std::fs::rename(&aside, &beside).unwrap();
        again.fail_store_write_for_test(!goes_through);
        let create = v1::board_edit::Edit::Create(v1::BoardTaskCreate {
            title: format!("more {goes_through}"),
            stage: v1::TaskStage::Todo as i32,
            ..Default::default()
        });
        let made = again.board_change_for_test(P, |m| {
            m.edit_board(P, "owner", create, crate::grants::now_ms())
                .map_err(|_| invalid("task"))
        });
        assert_eq!(made.is_ok(), goes_through);
        if goes_through {
            assert_eq!(again.said_of_reports_for_test(P), vec!["1 refused"]);
        }
        let reopened = opened(&format!("third-{goes_through}"));
        let said = reopened.said_of_reports_for_test(P);
        assert_eq!(said, vec!["1 refused"], "{goes_through}");
    }

    /// [`a_word_the_board_could_not_read_is_not_written_over`]: the commit after the late read goes through.
    #[test]
    fn a_word_read_late_is_kept_by_a_commit_that_goes_through() {
        a_word_the_board_could_not_read_is_not_written_over(true);
    }

    /// [`a_word_the_board_could_not_read_is_not_written_over`]: the store's write fails after the file was written ahead of it.
    #[test]
    fn a_word_read_late_is_kept_when_the_store_write_fails() {
        a_word_the_board_could_not_read_is_not_written_over(false);
    }

    fn fail_one_answer_write(n: &Node, cache: &mut crate::mesh_server::flow_driver::FlowCache) {
        let path = n.dir.join("data").join("local-task-boards.json");
        let saved = path.with_extension("saved");
        std::fs::rename(&path, &saved).unwrap();
        std::fs::create_dir(&path).unwrap();
        assert_eq!(n.mesh.drive_flows(crate::grants::now_ms(), cache), 0);
        std::fs::remove_dir(&path).unwrap();
        std::fs::rename(&saved, &path).unwrap();
        assert_eq!(stored_flow(n)["run"]["phase"]["kind"], "check_sent");
    }

    #[test]
    fn a_passing_check_survives_a_temporary_board_write_failure_without_running_twice() {
        let (n, _, checks, _, _) = checking("flow-pass-write", "echo ran >> runs");
        let task = agent_task(&n, "work");
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        drive_until(&n, &mut cache, |f| f["given_agent"] == "b");
        report(&n, &task);
        drive_until(&n, &mut cache, |f| {
            f["run"]["phase"]["kind"] == "check_sent"
        });
        for _ in 0..200 {
            if n.mesh.has_check_answer() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(n.mesh.has_check_answer());
        assert_eq!(checks.running(), 0);
        fail_one_answer_write(&n, &mut cache);
        drive_until(&n, &mut cache, |f| f["task"].is_null());
        assert_eq!(
            flow_notices(&n, "a"),
            vec![format!("[flow checked] Passed. (task {task})")]
        );
        let runs = std::fs::read_to_string(n.dir.join("checkout").join("runs")).unwrap();
        assert_eq!(runs.lines().count(), 1);
    }

    /// t-6003 Q5: a check this machine will not run (its policy is `give` only) pauses the run (refused); the run never waits forever.
    /// t-6269: the run stands at the check's step again, so the owner's enabling the same flow again sends the check once more.
    #[test]
    fn a_check_the_machine_refuses_pauses_the_run_and_is_sent_again_when_enabled_again() {
        let (n, _, checks, on, _) = checking("flow-check-off", "exit 0");
        on.store(false, std::sync::atomic::Ordering::SeqCst);
        let task = agent_task(&n, "work");
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        drive_until(&n, &mut cache, |f| f["given_agent"] == "b");
        report(&n, &task);
        let flow = drive_until(&n, &mut cache, |f| f["run"]["paused"] == "refused");
        assert_eq!(flow["run"]["phase"]["kind"], "at", "{flow}");
        assert_eq!(checks.running(), 0);
        // The machine runs checks again, and the owner enables the same flow again: the check runs and passes.
        on.store(true, std::sync::atomic::Ordering::SeqCst);
        let again = signed(
            &n.owner,
            "dev-1",
            checked("exit 0"),
            vec![role("developer", v1::TeamRole::Developer)],
            3,
            |s| s.name = "checked".into(),
        );
        info(&n, again).unwrap();
        drive_until(&n, &mut cache, |f| f["task"].is_null());
        assert_eq!(
            flow_steps_told(&n, "a"),
            vec![format!("[flow checked] Passed. (task {task})")]
        );
        assert_eq!(flow_stops_told(&n, "a"), 1, "the pause, once");
    }

    /// ADR-0169 Amendment E decision 6: the card of a paused run says why, also after the node started again. The reason is in a file of its
    /// own, never in the board's store; when that file is gone or damaged, or is left from an earlier pause, the card says `refused`.
    #[test]
    fn a_paused_run_says_why_over_a_restart_and_never_with_an_earlier_pauses_reason() {
        let (n, _, _checks, on, _) = checking("flow-why", "exit 0");
        let data = n.dir.join("data");
        let file = data.join("local-task-board-pauses.json");
        let checkout = n.dir.join("checkout");
        let task = agent_task(&n, "work");
        let why = |mesh: &crate::mesh_server::MeshServer| {
            mesh.board_rows_for_test(true)
                .into_iter()
                .find(|r| r.task_id == task)
                .and_then(|r| r.flow_run)
                .map(|r| r.paused_why)
        };
        let after_a_restart = |tag: &str| {
            let again = crate::mesh_server::MeshServer::new(
                &n.dir.join(tag),
                agora_mesh::broker::Limits::default(),
            )
            .unwrap();
            again.open_local_boards(&data, "n", &BTreeSet::from([P.to_string()]));
            why(&Arc::new(again)).unwrap()
        };
        let enable = |version| {
            let again = signed(
                &n.owner,
                "dev-1",
                checked("exit 0"),
                vec![role("developer", v1::TeamRole::Developer)],
                version,
                |s| s.name = "checked".into(),
            );
            info(&n, again).unwrap();
        };
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        drive_until(&n, &mut cache, |f| f["given_agent"] == "b");
        assert_eq!(why(&n.mesh).as_deref(), Some(""), "not paused");
        // The check's folder is gone: the machine says `checkout`.
        std::fs::remove_dir(&checkout).unwrap();
        report(&n, &task);
        let flow = drive_until(&n, &mut cache, |f| f["run"]["paused"] == "refused");
        assert_eq!(why(&n.mesh).as_deref(), Some("checkout"));
        assert!(
            !flow.to_string().contains("checkout"),
            "nothing new in the store: {flow}"
        );
        assert_eq!(after_a_restart("r1"), "checkout");
        // A crash between the two writes, and a damaged file: only the exact word is lost.
        let kept = std::fs::read(&file).unwrap();
        std::fs::remove_file(&file).unwrap();
        assert_eq!(after_a_restart("r2"), "refused");
        std::fs::write(&file, b"{\"refused\":").unwrap();
        assert_eq!(after_a_restart("r3"), "refused");
        std::fs::write(&file, &kept).unwrap();
        assert_eq!(after_a_restart("r4"), "checkout");
        // Enabled again and paused a second time, now by the machine's policy, which has no word of its own on a card. What the file
        // held of the first pause says nothing of this one.
        on.store(false, std::sync::atomic::Ordering::SeqCst);
        enable(3);
        assert_eq!(why(&n.mesh).as_deref(), Some(""), "going on");
        drive_until(&n, &mut cache, |f| f["run"]["paused"] == "refused");
        assert_eq!(why(&n.mesh).as_deref(), Some("refused"));
        std::fs::write(&file, &kept).unwrap();
        assert_eq!(after_a_restart("r5"), "refused");
        // And it runs on once the machine can run it.
        std::fs::create_dir_all(&checkout).unwrap();
        on.store(true, std::sync::atomic::Ordering::SeqCst);
        enable(4);
        drive_until(&n, &mut cache, |f| f["task"].is_null());
        assert_eq!(why(&n.mesh), None);
    }

    /// ADR-0169 decision 7: Stop ends the flow's check running here; its answer is dropped.
    #[test]
    fn a_stop_ends_the_flows_running_check() {
        let long = if cfg!(windows) {
            "ping -n 30 127.0.0.1 >nul"
        } else {
            "sleep 30"
        };
        let (n, _, checks, _, _) = checking("flow-check-stop", long);
        let task = agent_task(&n, "work");
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        drive_until(&n, &mut cache, |f| f["given_agent"] == "b");
        report(&n, &task);
        drive_until(&n, &mut cache, |f| {
            f["run"]["phase"]["kind"] == "check_sent"
        });
        assert_eq!(checks.running(), 1);
        let sha = n.mesh.flow_info(P).unwrap().flow_sha256;
        info(&n, stop(&sha)).unwrap();
        for _ in 0..200 {
            if checks.running() == 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert_eq!(checks.running(), 0, "ended");
        n.mesh.drive_flows(crate::grants::now_ms(), &mut cache);
        let stored: serde_json::Value = serde_json::from_slice(&n.store().unwrap()).unwrap();
        assert_eq!(stored["flows"][0]["state"], "stopped");
    }

    /// t-6269 (agent-224): the machine's policy turned off while the run waits on its check pauses the run (refused) and ends the check
    /// running here, as a Stop does; the policy back on, the run stays paused until the owner enables the same flow again, which sends the
    /// check again (t-6451 F2670) and goes on with its answer.
    #[test]
    fn a_policy_halt_while_a_check_runs_ends_it_and_enabling_again_sends_it_again() {
        let line = if cfg!(windows) {
            "if exist pass (exit 0) else (ping -n 30 127.0.0.1 >nul)"
        } else {
            "if [ -f pass ]; then exit 0; fi; sleep 30"
        };
        let (n, _, checks, _, policy) = checking("flow-check-halt", line);
        let task = agent_task(&n, "work");
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        drive_until(&n, &mut cache, |f| f["given_agent"] == "b");
        report(&n, &task);
        drive_until(&n, &mut cache, |f| {
            f["run"]["phase"]["kind"] == "check_sent"
        });
        assert_eq!(checks.running(), 1);
        policy.store(false, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(n.mesh.drive_flows(crate::grants::now_ms(), &mut cache), 1);
        for _ in 0..200 {
            if checks.running() == 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert_eq!(checks.running(), 0, "the halt ended the check");
        let stored: serde_json::Value = serde_json::from_slice(&n.store().unwrap()).unwrap();
        assert_eq!(stored["flows"][0]["run"]["paused"], "refused", "{stored}");
        // The policy back on: nothing moves by itself, and no check runs again.
        std::fs::write(n.dir.join("checkout").join("pass"), "").unwrap();
        policy.store(true, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(n.mesh.drive_flows(crate::grants::now_ms(), &mut cache), 0);
        assert_eq!(checks.running(), 0);
        // The owner enables the same flow again: the check is sent again, runs and passes.
        let again = signed(
            &n.owner,
            "dev-1",
            checked(line),
            vec![role("developer", v1::TeamRole::Developer)],
            3,
            |s| s.name = "checked".into(),
        );
        info(&n, again).unwrap();
        drive_until(&n, &mut cache, |f| f["task"].is_null());
        assert_eq!(
            flow_steps_told(&n, "a"),
            vec![format!("[flow checked] Passed. (task {task})")]
        );
        assert_eq!(flow_stops_told(&n, "a"), 1, "the pause, once");
    }

    /// t-6003 S3b-3c (`LocalTaskBoardRow.flow_run`, ADR-0169 decision 7): a card in a flow shows its run to the hub: the flow, the step,
    /// its loops and state. A change of the run sends the card again; once the run ends with the card, it shows none.
    #[test]
    fn a_card_in_a_flow_shows_its_run_and_is_sent_again_when_the_run_moves() {
        let (n, _gives) = giving("flow-card");
        let task = agent_task(&n, "work");
        let row = |rows: Vec<v1::LocalTaskBoardRow>| rows.into_iter().find(|r| r.task_id == task);
        assert_eq!(
            row(n.mesh.board_rows_for_test(true)).unwrap().flow_run,
            None
        );
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        let now = crate::grants::now_ms();
        n.mesh.drive_flows(now, &mut cache);
        let sha = n.mesh.flow_info(P).unwrap().flow_sha256;
        let shown = row(n.mesh.board_rows_for_test(false))
            .expect("the card is sent again")
            .flow_run
            .expect("its run");
        assert_eq!(
            shown,
            v1::TaskFlowRun {
                name: "give".into(),
                flow_sha256: sha.clone(),
                step_id: "wait".into(),
                loop_count: 0,
                last_note: String::new(),
                state: v1::TaskFlowRunState::Waiting as i32,
                paused_why: String::new(),
                note: String::new(),
                check_output: String::new(),
            }
        );
        assert_eq!(n.mesh.drive_flows(now + 1000, &mut cache), 0);
        assert!(
            row(n.mesh.board_rows_for_test(false)).is_none(),
            "nothing moved"
        );
        // Given back with no reason: the flow gives it again along the back edge, with its note.
        n.mesh
            .board_change_for_test(P, |m| Ok(m.task_release(&AgentId::new("b"), &task)))
            .unwrap();
        n.mesh.drive_flows(now + 3000, &mut cache);
        let again = row(n.mesh.board_rows_for_test(false))
            .unwrap()
            .flow_run
            .unwrap();
        assert_eq!(
            (
                again.step_id.as_str(),
                again.loop_count,
                again.last_note.as_str(),
                again.note.as_str(),
                again.check_output.as_str()
            ),
            ("wait", 1, "Please try again.", "Please try again.", "")
        );
        // Stopped: the card shows its run paused.
        info(&n, stop(&sha)).unwrap();
        let paused = row(n.mesh.board_rows_for_test(false))
            .unwrap()
            .flow_run
            .unwrap();
        assert_eq!(
            (paused.state, paused.paused_why.as_str()),
            (v1::TaskFlowRunState::Paused as i32, "stopped")
        );
        // Reported and the flow enabled again: the run ends with the card, which then shows none.
        n.mesh
            .board_change_for_test(P, |m| {
                m.task_complete(&AgentId::new("b"), &task, "done")
                    .map_err(|_| invalid("task"))
            })
            .unwrap();
        let enable = signed(
            &n.owner,
            "dev-1",
            GIVE.into(),
            vec![role("developer", v1::TeamRole::Developer)],
            3,
            |s| s.name = "give".into(),
        );
        info(&n, enable).unwrap();
        n.mesh.drive_flows(now + 5000, &mut cache);
        assert_eq!(
            row(n.mesh.board_rows_for_test(true)).unwrap().flow_run,
            None
        );
    }

    /// t-6003 S3b-3c: a hub told everything again learns each kept flow as it stands: enabled with the owner's statement, then stopped
    /// without it. Between, nothing is said again.
    #[test]
    fn a_kept_flow_is_stated_again_when_the_hub_is_told_everything() {
        let (n, _gives) = giving("flow-restate");
        let told = n.mesh.board_flows_for_test(false);
        assert_eq!(told.len(), 1, "the enable, told once");
        assert!(n.mesh.board_flows_for_test(false).is_empty());
        let full = n.mesh.board_flows_for_test(true);
        assert_eq!(full.len(), 1);
        let enabled = &full[0];
        assert_eq!(
            (
                enabled.project_id.as_str(),
                enabled.name.as_str(),
                enabled.state
            ),
            (P, "give", FlowState::Enabled as i32)
        );
        let statement = enabled.statement.as_ref().expect("the statement in force");
        assert_eq!(statement.flow_sha256, enabled.flow_sha256);
        assert_eq!(enabled.team_version, 3);
        info(&n, stop(&enabled.flow_sha256)).unwrap();
        let full = n.mesh.board_flows_for_test(true);
        let stopped: Vec<_> = full
            .iter()
            .map(|c| (c.state, c.statement.is_some()))
            .collect();
        assert_eq!(stopped, [(FlowState::Stopped as i32, false)]);
    }

    /// t-17166: reopens the node's own board on a fresh `MeshServer` from `n.dir/data` with leader `a` registered again.
    fn reopen_with_leader(n: &Node) -> Arc<crate::mesh_server::MeshServer> {
        let again = Arc::new(
            crate::mesh_server::MeshServer::new(
                &n.dir.join("m2"),
                agora_mesh::broker::Limits::default(),
            )
            .unwrap(),
        );
        again.open_local_boards(&n.dir.join("data"), "n", &BTreeSet::from([P.to_string()]));
        again.set_team_writer(true);
        again
            .register(agora_mesh::broker::AgentInfo {
                id: AgentId::new("a"),
                kind: "fake".into(),
                node: "n".into(),
                project: P.into(),
                label: String::new(),
                worktree: String::new(),
                state: "idle".into(),
            })
            .unwrap();
        again
    }

    fn flow_msgs(s: &crate::mesh_server::MeshServer) -> Vec<String> {
        let mesh = s.mesh();
        let mesh = mesh.lock().unwrap();
        mesh.inbox(&AgentId::new("a"), None, 100)
            .unwrap()
            .iter()
            .filter(|m| m.kind == "flow" && !stands_still(&m.body))
            .map(|m| m.body.clone())
            .collect()
    }

    #[test]
    fn t18872_frozen_driver_does_not_stage_the_same_notice_on_every_tick() {
        let n = led("flow-notice-frozen");
        guarded(&n);
        let _task = agent_task(&n, "one");
        let flow = TRIAGE.replace(
            r#"next = "park""#,
            r#"next = "later"

[[steps]]
id = "later"
kind = "message"
to = "leader"
text = "Second notice."
next = "park""#,
        );
        let enable = signed(&n.owner, "dev-1", flow.into_bytes(), Vec::new(), 1, |s| {
            s.name = "triage".into();
            s.budget = Some(v1::FlowBudget {
                tasks: 2,
                ..Default::default()
            });
        });
        info(&n, enable).unwrap();
        let sha: [u8; 32] = n.mesh.flow_info(P).unwrap().flow_sha256.try_into().unwrap();
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        let now = crate::grants::now_ms();
        assert_eq!(n.mesh.step_flow_once_for_test(P, &sha, now, &mut cache), 0);
        assert_eq!(
            n.mesh.step_flow_once_for_test(P, &sha, now + 1, &mut cache),
            1
        );
        let owed = n.mesh.pending_flow_notices_for_test();
        assert_eq!(owed.len(), 1);

        // A changed file digest makes a failed write uncertain even though the JSON is still valid.
        let dir = n.dir.join("data");
        let store = dir.join("local-task-boards.json");
        let mut bytes = std::fs::read(&store).unwrap();
        bytes.push(b'\n');
        std::fs::write(store, bytes).unwrap();
        n.mesh.fail_store_write_for_test(true);
        assert_eq!(
            n.mesh.step_flow_once_for_test(P, &sha, now + 2, &mut cache),
            0
        );
        let file = dir.join("local-task-board-flow-notices.json");
        let first = std::fs::read(&file).unwrap();
        let saved: serde_json::Value = serde_json::from_slice(&first).unwrap();
        assert_eq!(saved["owed"].as_array().unwrap().len(), 2);
        for tick in 1..=4 {
            assert_eq!(
                n.mesh
                    .step_flow_once_for_test(P, &sha, now + tick * 1000, &mut cache),
                0
            );
            assert_eq!(n.mesh.pending_flow_notices_for_test(), owed);
            assert!(
                std::fs::read(&file).unwrap() == first,
                "re-staged at tick {tick}"
            );
        }
    }

    /// t-17166: a flow's leader notice survives the node ending right after the step's commit, and is delivered exactly once on restart.
    #[test]
    fn leader_notice_survives_node_end_after_step_commit_exactly_once() {
        let n = led("flow-notice-restart");
        guarded(&n);
        let task = agent_task(&n, "one");
        let enable = signed(&n.owner, "dev-1", TRIAGE.into(), Vec::new(), 1, |s| {
            s.name = "triage".into();
            s.budget = Some(v1::FlowBudget {
                tasks: 2,
                ..Default::default()
            });
        });
        info(&n, enable).unwrap();
        let sha: [u8; 32] = n.mesh.flow_info(P).unwrap().flow_sha256.try_into().unwrap();
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        let now = crate::grants::now_ms();
        // Step 1: `take` (no notice).
        assert_eq!(n.mesh.step_flow_once_for_test(P, &sha, now, &mut cache), 0);
        // Step 2: `tell` commits and returns 1 notice, WITHOUT delivering it ("node ended right after commit").
        assert_eq!(
            n.mesh.step_flow_once_for_test(P, &sha, now + 1, &mut cache),
            1
        );
        assert!(flow_steps_told(&n, "a").is_empty());

        // Reopen the board from the same folder with leader `a` registered again.
        let again = reopen_with_leader(&n);
        let mut cache2 = crate::mesh_server::flow_driver::FlowCache::default();
        again.drive_flows(now + 2, &mut cache2);
        assert_eq!(
            flow_msgs(&again),
            vec![format!("[flow triage] Look at this task. (task {task})")]
        );
        // A second pass adds no duplicate.
        again.drive_flows(now + 3, &mut cache2);
        assert_eq!(flow_msgs(&again).len(), 1);
    }

    /// t-17166: if the node ends after the inbox flush succeeded but before the sidecar entry was cleared, reopening board and mesh
    /// still delivers the notice exactly once.
    #[test]
    fn leader_notice_stays_once_when_node_ends_between_inbox_flush_and_sidecar_clear() {
        let n = led("flow-notice-flushed");
        guarded(&n);
        let task = agent_task(&n, "one");
        let enable = signed(&n.owner, "dev-1", TRIAGE.into(), Vec::new(), 1, |s| {
            s.name = "triage".into();
            s.budget = Some(v1::FlowBudget {
                tasks: 2,
                ..Default::default()
            });
        });
        info(&n, enable).unwrap();
        let sha: [u8; 32] = n.mesh.flow_info(P).unwrap().flow_sha256.try_into().unwrap();
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        let now = crate::grants::now_ms();
        assert_eq!(n.mesh.step_flow_once_for_test(P, &sha, now, &mut cache), 0);
        assert_eq!(
            n.mesh.step_flow_once_for_test(P, &sha, now + 1, &mut cache),
            1
        );
        let owed = n.mesh.pending_flow_notices_for_test();
        assert_eq!(owed.len(), 1);
        // Reopen board and mesh from the same folder, with the flushed inbox copy already restored, and the sidecar still holding the
        // entry (crash between inbox flush and sidecar clear).
        let again = reopen_with_leader(&n);
        {
            let mesh = again.mesh();
            let mut m = mesh.lock().unwrap();
            let (to, flow, text, at_ms) = &owed[0];
            assert!(m.flow_notice_once(&AgentId::new(to), flow, text, *at_ms));
        }
        assert!(!again.flush_inboxes_checked());
        let mut cache2 = crate::mesh_server::flow_driver::FlowCache::default();
        again.drive_flows(now + 2, &mut cache2);
        assert_eq!(
            flow_msgs(&again),
            vec![format!("[flow triage] Look at this task. (task {task})")]
        );
        assert!(again.pending_flow_notices_for_test().is_empty());
    }

    /// t-17166: when the board store cannot be written (`BoardNotSaved`), the staged notice is cleared and nothing is sent to the
    /// leader; once the store is writable again, the next pass commits the step and delivers the notice exactly once.
    #[test]
    fn unwritable_store_sends_no_leader_notice_until_the_step_commits() {
        let n = led("flow-notice-unwritten");
        guarded(&n);
        let task = agent_task(&n, "one");
        let enable = signed(&n.owner, "dev-1", TRIAGE.into(), Vec::new(), 1, |s| {
            s.name = "triage".into();
            s.budget = Some(v1::FlowBudget {
                tasks: 2,
                ..Default::default()
            });
        });
        info(&n, enable).unwrap();
        let sha: [u8; 32] = n.mesh.flow_info(P).unwrap().flow_sha256.try_into().unwrap();
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        let now = crate::grants::now_ms();
        // Step 1: `take` (no notice).
        assert_eq!(n.mesh.step_flow_once_for_test(P, &sha, now, &mut cache), 0);

        // Replace the store file with a directory so the `tell` commit fails with `BoardNotSaved`.
        let store = n.dir.join("data").join("local-task-boards.json");
        let saved = std::fs::read(&store).unwrap();
        std::fs::remove_file(&store).unwrap();
        std::fs::create_dir(&store).unwrap();

        n.mesh.drive_flows(now + 1, &mut cache);
        n.mesh.drive_flows(now + 2, &mut cache);
        assert!(flow_steps_told(&n, "a").is_empty());
        assert!(n.mesh.pending_flow_notices_for_test().is_empty());

        // Restore the store file; now the step commits and the leader hears it exactly once.
        std::fs::remove_dir(&store).unwrap();
        std::fs::write(&store, saved).unwrap();
        n.mesh.drive_flows(now + 3, &mut cache);
        assert_eq!(
            flow_steps_told(&n, "a"),
            vec![format!("[flow triage] Look at this task. (task {task})")]
        );
    }

    // Stop comes after tick took a ready paste out of the held slot but before its first byte.
    #[test]
    fn t18338_local_stop_takes_back_the_due_paste() {
        let (n, _) = giving("local-stop-due");
        let task = agent_task(&n, "work");
        n.mesh
            .drive_flows(crate::grants::now_ms(), &mut Default::default());
        let d = n.mesh.dispatches();
        let b = AgentId::new("b");
        d.claimed(&b, &task, false);
        assert!(hold_flow_give(&n, &task));
        let now = std::time::Instant::now();
        let seen = crate::task_dispatch::Seen {
            id: b.clone(),
            running: true,
            terminal: true,
            run_id: None,
        };
        let mut due = false;
        let back = d.tick(
            &[seen],
            now,
            now,
            |_| (true, std::time::Duration::ZERO),
            |_| {
                due = true;
                stop_card(&n, &task);
                assert_eq!(
                    holder(&n, &task),
                    None,
                    "Stop must reopen the card before any write"
                );
                assert!(!d.is_running(&b, &task, false));
                true
            },
        );
        assert!(due && back.is_empty());
    }
}
