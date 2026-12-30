//! ADR-0155 slice 2 (t-2128 S3): the node carries out a leader's `task_give` (the mesh found the calling run is the grant's bound run, with
//! `give` in force) under this machine's policy `team.leader_give` and the ADR's rates, then through the control layer's give
//! ([`crate::control::leader_task_dispatch`]), and a leader's `task_transfer` (ADR-0156 slice 3, t-3205 S7) under the same policy and
//! rates. A flow's give (ADR-0169, t-6003 S3b-3b) goes under the machine's `flow` policy and the same rates, counted as `flow:<name>`.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use agora_core::AgentId;
use agora_protocol::{Error, ErrorCode};

use super::policy::LeaderGive as Policy;
use crate::mesh_server::{LeaderGive, LeaderGives, LeaderTransfer};

/// ADR-0155 decision 3: at most one give a second per leader, and 30 a minute per project. A leader leads one project; a flow is named by
/// its owner, who may give the flows of several projects one name (a recipe's), so the project belongs to who gives.
const PER_LEADER_MS: u64 = 1_000;
const PER_PROJECT: usize = 30;
const MINUTE_MS: u64 = 60_000;

/// The gives counted against the rates.
#[derive(Default)]
pub(super) struct Rates {
    last_by_leader: HashMap<(AgentId, String), u64>,
    by_project: HashMap<String, VecDeque<u64>>,
}

impl Rates {
    /// Whether a give by `leader` in `project` at `now` stays within the rates; counted when it does.
    pub(super) fn take(&mut self, leader: &AgentId, project: &str, now: u64) -> bool {
        let giver = (leader.clone(), project.to_string());
        if self
            .last_by_leader
            .get(&giver)
            .is_some_and(|last| now.saturating_sub(*last) < PER_LEADER_MS)
        {
            return false;
        }
        let gives = self.by_project.entry(project.to_string()).or_default();
        while gives
            .front()
            .is_some_and(|at| now.saturating_sub(*at) >= MINUTE_MS)
        {
            gives.pop_front();
        }
        if gives.len() >= PER_PROJECT {
            return false;
        }
        gives.push_back(now);
        self.last_by_leader.insert(giver, now);
        true
    }
}

/// What the policy allows for a give whose leader runs on this machine (a project on this node's own board): `None` when it may go on.
pub(super) fn policy_refusal(policy: Policy) -> Option<&'static str> {
    match policy {
        Policy::Off => Some("policy"),
        Policy::SameMachine | Policy::OtherMachines => None,
    }
}

/// t-2128 S8: what the policy allows for a give the hub carried here, whose leader runs on this machine (`leader_here`) or on another:
/// `None` when it may go on. `same_machine` takes a give only from a leader of this machine; `other_machines` from any.
pub(super) fn received_refusal(policy: Policy, leader_here: bool) -> Option<&'static str> {
    match (policy, leader_here) {
        (Policy::Off, _) | (Policy::SameMachine, false) => Some("policy"),
        (Policy::SameMachine, true) | (Policy::OtherMachines, _) => None,
    }
}

/// How long the machine's `flow` policy must read as off before a run is paused for it (t-15677): a file that a scanner or an editor
/// holds for a moment reads as off too, and a pause waits for the owner's signature.
pub(super) const FLOW_OFF_FOR: Duration = Duration::from_secs(5);

/// What the machine's `flow` policy says, once a moment's failed read is told from a policy that is off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FlowsHere {
    /// Flows are let in, under this policy (never `off`).
    On(super::policy::FlowPolicy),
    /// It reads as off, but only since a moment ago: nothing is given, checked or typed, and nothing is paused or taken back yet.
    Unsure,
    Off,
}

/// The machine's `flow` policy, read again at each look, and since when it has read as off.
pub(super) struct SettledFlowPolicy {
    read: Box<dyn Fn() -> super::policy::FlowPolicy + Send + Sync>,
    off_for: Duration,
    off_since: Mutex<Option<Instant>>,
}

impl SettledFlowPolicy {
    pub(super) fn new(
        read: Box<dyn Fn() -> super::policy::FlowPolicy + Send + Sync>,
        off_for: Duration,
    ) -> Self {
        Self {
            read,
            off_for,
            off_since: Mutex::new(None),
        }
    }

    pub(super) fn look(&self) -> FlowsHere {
        self.look_at(Instant::now())
    }

    fn look_at(&self, now: Instant) -> FlowsHere {
        let mut off = self.off_since.lock().unwrap_or_else(|e| e.into_inner());
        let read = (self.read)();
        if read.gives() {
            *off = None;
            return FlowsHere::On(read);
        }
        let since = *off.get_or_insert(now);
        if now.saturating_duration_since(since) < self.off_for {
            FlowsHere::Unsure
        } else {
            FlowsHere::Off
        }
    }
}

pub(super) struct ControlGives {
    pub(super) ctx: Weak<crate::control::ControlContext>,
    pub(super) policy: Policy,
    pub(super) rates: Mutex<Rates>,
    /// The machine's `flow` policy, read again for each give (ADR-0169 decision 6: a change applies with no restart).
    pub(super) flow_policy: Arc<SettledFlowPolicy>,
    /// The looks at the flows' gives that wait (t-15678). A round takes the supervisor's lock with this one held: never lock this with the
    /// supervisor's lock held.
    pub(super) rounds: Mutex<crate::control::FlowRounds>,
}

impl crate::mesh_server::flow_driver::FlowGives for ControlGives {
    fn flow_give(
        &self,
        g: &mut crate::mesh_server::flow_driver::FlowGive<'_>,
    ) -> Result<AgentId, crate::mesh_server::flow_driver::FlowGiveRefusal> {
        use crate::mesh_server::flow_driver::FlowGiveRefusal::{Refused, Wait};
        match self.flow_policy.look() {
            FlowsHere::On(_) => {}
            FlowsHere::Unsure => return Err(Wait("policy")),
            FlowsHere::Off => return Err(Refused("policy")),
        }
        let ctx = self.ctx.upgrade().ok_or(Wait("starting"))?;
        // ADR-0210: a flow stands still while its project is being paused; a refused give would pause the flow for its owner.
        if ctx.sup().pauses().holds_project(g.project) {
            return Err(Wait("pausing"));
        }
        let (giver, project, now) = (
            AgentId::new(format!("flow:{}", g.flow)),
            g.project.to_string(),
            g.now_ms,
        );
        crate::control::flow_task_dispatch(&ctx, g, &mut || {
            self.rates
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take(&giver, &project, now)
        })
    }

    fn free_agents(&self, project: &str) -> std::collections::BTreeSet<String> {
        self.ctx.upgrade().map_or_else(Default::default, |ctx| {
            crate::control::free_agents(&ctx, project)
        })
    }

    fn pausing(&self, project: &str, agent: &str) -> bool {
        self.ctx.upgrade().is_some_and(|ctx| {
            let sup = ctx.sup();
            sup.pauses().holds_project(project) || sup.pauses().holds_agent(agent)
        })
    }

    fn pins_state(
        &self,
        project: &str,
        enable: &agora_protocol::v1::SpecialistFlowEnable,
    ) -> crate::mesh_server::flow_driver::PinState {
        use crate::mesh_server::flow_driver::PinState;
        self.ctx.upgrade().map_or(PinState::Moved, |ctx| {
            crate::control::pinned_state(&ctx, project, enable, &|agent| {
                crate::control::supervisor_run(&ctx, agent)
            })
        })
    }

    fn pins_hold(&self, project: &str, enable: &agora_protocol::v1::SpecialistFlowEnable) -> bool {
        self.ctx.upgrade().is_some_and(|ctx| {
            crate::control::pinned_hold(&ctx, project, enable, &|agent| {
                crate::control::supervisor_run(&ctx, agent)
            })
        })
    }
}

/// t-3205 S11a: this machine's policy for a leader's hand-on the hub carried here (to node `node_id`), by where the hand-on's grant says
/// the leader runs (the control layer then holds it to the grant this node kept), as for a carried give: `Ok` when it may go on.
fn transfer_refusal(
    policy: Policy,
    node_id: &str,
    project_id: &str,
    transfer: Option<&agora_protocol::v1::TeamLeaderTransfer>,
) -> Result<(), Error> {
    let project = agora_core::fold_project_id(project_id).into_owned();
    let leader = transfer
        .and_then(|t| t.grant.as_ref())
        .and_then(|g| g.leader.as_ref())
        .ok_or_else(|| {
            Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "leader_transfer")
        })?;
    match received_refusal(policy, leader.node_id == node_id) {
        Some(reason) => Err(Error::new(ErrorCode::TeamGrantRefused)
            .with("project_id", project.as_str())
            .with("reason", reason)),
        None => Ok(()),
    }
}

impl LeaderGives for ControlGives {
    fn give(&self, give: &LeaderGive<'_>) -> Result<serde_json::Value, Error> {
        if let Some(reason) = policy_refusal(self.policy) {
            return Err(Error::new(ErrorCode::TeamGrantRefused)
                .with("project_id", give.project)
                .with("reason", reason));
        }
        let ctx = self
            .ctx
            .upgrade()
            .ok_or_else(|| Error::new(ErrorCode::Internal))?;
        if !self.rates.lock().unwrap_or_else(|e| e.into_inner()).take(
            give.leader,
            give.project,
            give.now_ms,
        ) {
            return Err(Error::new(ErrorCode::MeshRateLimited));
        }
        crate::control::leader_task_dispatch(&ctx, give)
    }

    /// ADR-0156 slice 3 (t-3205 S7): a leader's transfer goes under the same policy and the same rates as its gives (it moves work as a
    /// give does), then through the control layer ([`crate::control::leader_task_transfer`]).
    fn transfer(&self, t: &LeaderTransfer<'_>) -> Result<serde_json::Value, Error> {
        if let Some(reason) = policy_refusal(self.policy) {
            return Err(Error::new(ErrorCode::TeamGrantRefused)
                .with("project_id", t.project)
                .with("reason", reason));
        }
        let ctx = self
            .ctx
            .upgrade()
            .ok_or_else(|| Error::new(ErrorCode::Internal))?;
        if !self
            .rates
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take(t.leader, t.project, t.now_ms)
        {
            return Err(Error::new(ErrorCode::MeshRateLimited));
        }
        crate::control::leader_task_transfer(&ctx, t)
    }

    fn gives_from_here(&self) -> bool {
        policy_refusal(self.policy).is_none()
    }

    /// t-2128 S8: a leader's give on a shared project as the hub carried it. The policy by where the leader runs (from the give's own
    /// grant; the control layer then holds it to the grant this node kept), then the control layer's checks
    /// ([`crate::control::hub_leader_dispatch`]), which ask the rates last, with the leader named by its machine.
    fn receive(
        &self,
        d: &agora_protocol::v1::TaskDispatch,
    ) -> Result<agora_protocol::v1::CommandOk, Error> {
        let project = agora_core::fold_project_id(&d.project_id).into_owned();
        let leader = d
            .leader_give
            .as_ref()
            .and_then(|g| g.grant.as_ref())
            .and_then(|g| g.leader.as_ref())
            .ok_or_else(|| {
                Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "leader_give")
            })?;
        let ctx = self
            .ctx
            .upgrade()
            .ok_or_else(|| Error::new(ErrorCode::Internal))?;
        if let Some(reason) = received_refusal(self.policy, leader.node_id == ctx.node_id) {
            return Err(Error::new(ErrorCode::TeamGrantRefused)
                .with("project_id", project.as_str())
                .with("reason", reason));
        }
        let now = crate::grants::now_ms();
        // Counted only for a give that holds: a forged or stale one never spends the real leader's rate.
        crate::control::hub_leader_dispatch(&ctx, d, now, &mut |leader, project| {
            self.rates.lock().unwrap_or_else(|e| e.into_inner()).take(
                &AgentId::new(leader),
                project,
                now,
            )
        })
    }

    /// ADR-0169 Amendment A decision 2 (t-6269 S3d-3a): a flow's give on a shared project as the hub carried it: this machine's policy
    /// `flow`, read again for each give, then the control layer's checks ([`crate::control::hub_flow_dispatch`]), which ask the rates of
    /// this machine's flows last.
    fn receive_flow(
        &self,
        d: &agora_protocol::v1::TaskDispatch,
    ) -> Result<agora_protocol::v1::CommandOk, Error> {
        let ctx = self
            .ctx
            .upgrade()
            .ok_or_else(|| Error::new(ErrorCode::Internal))?;
        let now = crate::grants::now_ms();
        crate::control::hub_flow_dispatch(
            &ctx,
            d,
            now,
            matches!(self.flow_policy.look(), FlowsHere::On(_)),
            &mut |giver, project| {
                self.rates.lock().unwrap_or_else(|e| e.into_inner()).take(
                    &AgentId::new(giver),
                    project,
                    now,
                )
            },
        )
    }

    /// t-3205 S11a: a leader's hand-on as the hub carried it, its probe: the policy by where the leader runs (checked again at each
    /// probe, the policy this node started with: having offered `team.move_on_quota.target.v1` is never trusted), then the control
    /// layer's checks before the look. A probe spends no rate; its dispatch does.
    fn probe_transfer(
        &self,
        p: &agora_protocol::v1::TaskCheckpointProbe,
    ) -> Result<agora_protocol::v1::CommandOk, Error> {
        let ctx = self
            .ctx
            .upgrade()
            .ok_or_else(|| Error::new(ErrorCode::Internal))?;
        transfer_refusal(
            self.policy,
            &ctx.node_id,
            &p.project_id,
            p.leader_transfer.as_deref(),
        )?;
        crate::control::hub_leader_transfer_probe(&ctx, p, crate::grants::now_ms())
    }

    /// t-3205 S11a: its replacing dispatch: the policy again, then the control layer's checks, which ask the rates last.
    fn receive_transfer(
        &self,
        d: &agora_protocol::v1::TaskDispatch,
    ) -> Result<agora_protocol::v1::CommandOk, Error> {
        let ctx = self
            .ctx
            .upgrade()
            .ok_or_else(|| Error::new(ErrorCode::Internal))?;
        transfer_refusal(
            self.policy,
            &ctx.node_id,
            &d.project_id,
            d.leader_transfer.as_deref(),
        )?;
        let now = crate::grants::now_ms();
        crate::control::hub_leader_transfer_dispatch(&ctx, d, now, &mut |leader, project| {
            self.rates.lock().unwrap_or_else(|e| e.into_inner()).take(
                &AgentId::new(leader),
                project,
                now,
            )
        })
    }

    fn grant_ended(&self, project: &str, grant_version: u64) {
        if let Some(ctx) = self.ctx.upgrade() {
            crate::control::withdraw_leader_gives(&ctx, |t| {
                t.flow.is_none() && t.project == project && t.grant_version == grant_version
            });
        }
    }

    fn expire(&self, now_ms: u64) {
        if let Some(ctx) = self.ctx.upgrade() {
            crate::control::withdraw_ended_gives(&ctx, now_ms);
        }
    }

    fn flow_ended(&self, project: &str, sha256: &[u8]) {
        if let Some(ctx) = self.ctx.upgrade() {
            crate::control::withdraw_flow_gives(&ctx, project, sha256);
        }
    }

    fn flow_task_ended(&self, project: &str, sha256: &[u8], task_id: &str) {
        if let Some(ctx) = self.ctx.upgrade() {
            crate::control::withdraw_flow_task_gives(&ctx, project, sha256, task_id);
        }
    }

    fn take_back_project(&self, project: &str) -> usize {
        self.ctx.upgrade().map_or(0, |ctx| {
            crate::control::take_back_project_gives(&ctx, project)
        })
    }

    /// t-15678: under this machine's policy as it is now, read only while a flow's give waits.
    fn lapsed_flows(&self) -> Vec<AgentId> {
        let Some(ctx) = self.ctx.upgrade() else {
            return Vec::new();
        };
        let mesh = ctx.mesh.as_ref();
        let waits = mesh.is_some_and(|m| m.dispatches().waits_for_a_flow());
        let on = waits
            .then(|| self.flow_policy.look())
            .and_then(|here| match here {
                FlowsHere::On(_) => Some(true),
                FlowsHere::Unsure => None,
                FlowsHere::Off => Some(false),
            });
        let mut rounds = self.rounds.lock().unwrap_or_else(|e| e.into_inner());
        rounds.round(&ctx, on, Instant::now())
    }

    fn flow_give_ready(&self, agent: &AgentId) {
        let mut rounds = self.rounds.lock().unwrap_or_else(|e| e.into_inner());
        rounds.ready(agent);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// One give a second per leader, 30 a minute per project; a refused give is not counted.
    #[test]
    fn gives_stay_within_one_a_second_per_leader_and_thirty_a_minute_per_project() {
        let mut r = Rates::default();
        let (a, b) = (AgentId::new("a"), AgentId::new("b"));
        assert!(r.take(&a, "p", 1_000));
        assert!(!r.take(&a, "p", 1_999), "a second give within a second");
        assert!(
            r.take(&b, "p", 1_999),
            "another leader is not held back by it"
        );
        assert!(r.take(&a, "p", 2_000));
        let flow = AgentId::new("flow:dev-review");
        assert!(r.take(&flow, "p", 3_000) && r.take(&flow, "q", 3_000));
        assert!(!r.take(&flow, "q", 3_500), "a second one there");
        // The project's minute: 30 in all.
        let mut r = Rates::default();
        for i in 0..30u64 {
            let leader = AgentId::new(format!("l{i}"));
            assert!(r.take(&leader, "p", 10_000 + i), "{i}");
        }
        assert!(!r.take(&AgentId::new("late"), "p", 10_100));
        assert!(
            r.take(&AgentId::new("other"), "q", 10_100),
            "another project"
        );
        assert!(r.take(&AgentId::new("late"), "p", 70_000), "a minute later");
    }

    #[test]
    fn only_off_refuses_a_give_from_this_machines_own_leader() {
        assert_eq!(policy_refusal(Policy::Off), Some("policy"));
        assert_eq!(policy_refusal(Policy::SameMachine), None);
        assert_eq!(policy_refusal(Policy::OtherMachines), None);
    }

    /// t-3205 S11a: a hand-on the hub carried here goes by the policy as a carried give does: `off` refuses every one, `same_machine`
    /// one whose leader runs on another machine, `other_machines` none; a hand-on with no leader in its grant is malformed.
    #[test]
    fn a_carried_hand_on_goes_by_the_policy_as_a_carried_give() {
        let from = |node: &str| agora_protocol::v1::TeamLeaderTransfer {
            grant: Some(agora_protocol::v1::TeamGrant {
                leader: Some(agora_protocol::v1::TeamAgentIdentity {
                    node_id: node.into(),
                    agent_id: "lead".into(),
                    first_run_id: vec![1; 16],
                }),
                ..Default::default()
            }),
            ..Default::default()
        };
        let reason = |policy, t: Option<&agora_protocol::v1::TeamLeaderTransfer>| {
            transfer_refusal(policy, "n", "p", t).err().map(|e| {
                let what = e.params.get("reason").or_else(|| e.params.get("field"));
                (e.code, what.cloned())
            })
        };
        let policy = Some(agora_protocol::ParamValue::Str("policy".into()));
        let (here, there) = (from("n"), from("n2"));
        assert_eq!(
            reason(Policy::Off, Some(&here)),
            Some((ErrorCode::TeamGrantRefused, policy.clone()))
        );
        assert_eq!(
            reason(Policy::SameMachine, Some(&there)),
            Some((ErrorCode::TeamGrantRefused, policy))
        );
        assert_eq!(reason(Policy::SameMachine, Some(&here)), None);
        assert_eq!(reason(Policy::OtherMachines, Some(&there)), None);
        assert_eq!(
            reason(Policy::OtherMachines, None),
            Some((
                ErrorCode::ProtocolInvalidMessage,
                Some(agora_protocol::ParamValue::Str("leader_transfer".into()))
            ))
        );
    }

    /// t-3205 S7: a leader's transfer is refused under policy off as a give is, before anything else is looked at.
    #[test]
    fn policy_off_refuses_a_leaders_transfer_too() {
        let gives = ControlGives {
            ctx: Weak::new(),
            policy: Policy::Off,
            rates: Mutex::new(Rates::default()),
            rounds: Mutex::default(),
            flow_policy: Arc::new(SettledFlowPolicy::new(
                Box::new(|| super::super::policy::FlowPolicy::Give),
                FLOW_OFF_FOR,
            )),
        };
        let leader = AgentId::new("a");
        let grant = agora_core::team::LeaderGrant {
            leader: agora_core::team::AgentIdentity {
                node: agora_core::NodeId::new("n"),
                agent: leader.clone(),
                first_run: agora_core::RunId::new([1; 16]),
            },
            bound_run: agora_core::RunId::new([0xa1; 16]),
            version: 2,
            actions: [agora_core::team::GrantAction::MoveOnQuota]
                .into_iter()
                .collect(),
            include_skip_permissions: false,
            expires_at_ms: u64::MAX,
            statement: Vec::new(),
        };
        let e = gives
            .transfer(&LeaderTransfer {
                project: "p",
                task_id: "t-1",
                to: &AgentId::new("b"),
                leader: &leader,
                grant: &grant,
                claim_revision: None,
                transfer_id: None,
                now_ms: 1,
            })
            .unwrap_err();
        assert_eq!(e.code, ErrorCode::TeamGrantRefused);
        assert_eq!(
            e.params.get("reason"),
            Some(&agora_protocol::ParamValue::Str("policy".into()))
        );
        assert!(
            gives.rates.lock().unwrap().last_by_leader.is_empty(),
            "not counted"
        );
    }

    /// t-15677: a policy that reads as off for a moment is not yet off, and one good read starts the count again.
    #[test]
    fn a_flow_policy_is_off_only_once_it_has_read_so_for_a_while() {
        use super::super::policy::FlowPolicy;
        let said = Arc::new(Mutex::new(FlowPolicy::Give));
        let read = {
            let said = Arc::clone(&said);
            Box::new(move || *said.lock().unwrap())
        };
        let policy = SettledFlowPolicy::new(read, FLOW_OFF_FOR);
        let t = Instant::now();
        assert_eq!(policy.look_at(t), FlowsHere::On(FlowPolicy::Give));
        *said.lock().unwrap() = FlowPolicy::Off;
        assert_eq!(policy.look_at(t), FlowsHere::Unsure);
        let almost = t + FLOW_OFF_FOR - Duration::from_millis(1);
        assert_eq!(policy.look_at(almost), FlowsHere::Unsure);
        *said.lock().unwrap() = FlowPolicy::GiveAndCheck;
        assert_eq!(
            policy.look_at(almost),
            FlowsHere::On(FlowPolicy::GiveAndCheck)
        );
        *said.lock().unwrap() = FlowPolicy::Off;
        assert_eq!(policy.look_at(t + FLOW_OFF_FOR), FlowsHere::Unsure);
        assert_eq!(policy.look_at(t + FLOW_OFF_FOR * 2), FlowsHere::Off);
    }

    /// ADR-0169 decision 6 (t-6003 S3b-3b): a flow's give reaches this machine's agents only under `flow = give` or `give_and_check`,
    /// read for each give; under `off` it is refused before anything else, and the rates are not spent.
    #[test]
    fn a_flows_give_needs_the_machines_flow_policy() {
        use crate::mesh_server::flow_driver::{FlowGive, FlowGiveRefusal, FlowGives};
        let policy = std::sync::Arc::new(Mutex::new(super::super::policy::FlowPolicy::Off));
        let gives = ControlGives {
            ctx: Weak::new(),
            policy: Policy::Off,
            rates: Mutex::new(Rates::default()),
            rounds: Mutex::default(),
            flow_policy: {
                let policy = std::sync::Arc::clone(&policy);
                Arc::new(SettledFlowPolicy::new(
                    Box::new(move || *policy.lock().unwrap()),
                    Duration::ZERO,
                ))
            },
        };
        let statement = agora_protocol::v1::FlowStatement::default();
        let claimed = std::cell::Cell::new(false);
        let mut claim =
            |_: &str, _: &AgentId| -> Result<crate::mesh_server::DispatchClaim, Error> {
                panic!("not claimed")
            };
        let mut give = |gives: &ControlGives| {
            gives.flow_give(&mut FlowGive {
                project: "p",
                task: "t-1",
                flow: "f",
                sha256: [0; 32],
                team_version: 1,
                expires_at_ms: u64::MAX,
                statement: &statement,
                pins: None,
                candidates: &[],
                now_ms: 1,
                claim: &mut claim,
                claimed: &claimed,
            })
        };
        assert_eq!(give(&gives), Err(FlowGiveRefusal::Refused("policy")));
        // Allowed: this node is going away (no control layer), so not now; still nothing counted.
        *policy.lock().unwrap() = super::super::policy::FlowPolicy::Give;
        assert_eq!(give(&gives), Err(FlowGiveRefusal::Wait("starting")));
        assert!(gives.rates.lock().unwrap().by_project.is_empty());
    }

    /// t-2128 S8: a give the hub carries here: `off` takes none, `same_machine` only one from a leader of this machine, `other_machines`
    /// any.
    #[test]
    fn a_carried_give_follows_where_its_leader_runs() {
        assert_eq!(received_refusal(Policy::Off, true), Some("policy"));
        assert_eq!(received_refusal(Policy::Off, false), Some("policy"));
        assert_eq!(received_refusal(Policy::SameMachine, true), None);
        assert_eq!(received_refusal(Policy::SameMachine, false), Some("policy"));
        assert_eq!(received_refusal(Policy::OtherMachines, true), None);
        assert_eq!(received_refusal(Policy::OtherMachines, false), None);
    }
}
