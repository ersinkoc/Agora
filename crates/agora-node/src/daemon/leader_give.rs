//! ADR-0155 slice 2 (t-2128 S3): the node carries out a leader's `task_give` (the mesh found the calling run is the grant's bound run, with
//! `give` in force) under this machine's policy `team.leader_give` and the ADR's rates, then through the control layer's give
//! ([`crate::control::leader_task_dispatch`]), and a leader's `task_transfer` (ADR-0156 slice 3, t-3205 S7) under the same policy and
//! rates.

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, Weak};

use agora_core::AgentId;
use agora_protocol::{Error, ErrorCode};

use super::policy::LeaderGive as Policy;
use crate::mesh_server::{LeaderGive, LeaderGives, LeaderTransfer};

/// ADR-0155 decision 3: at most one give a second per leader, and 30 a minute per project.
const PER_LEADER_MS: u64 = 1_000;
const PER_PROJECT: usize = 30;
const MINUTE_MS: u64 = 60_000;

/// The gives counted against the rates.
#[derive(Default)]
pub(super) struct Rates {
    last_by_leader: HashMap<AgentId, u64>,
    by_project: HashMap<String, VecDeque<u64>>,
}

impl Rates {
    /// Whether a give by `leader` in `project` at `now` stays within the rates; counted when it does.
    pub(super) fn take(&mut self, leader: &AgentId, project: &str, now: u64) -> bool {
        if self
            .last_by_leader
            .get(leader)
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
        self.last_by_leader.insert(leader.clone(), now);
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

pub(super) struct ControlGives {
    pub(super) ctx: Weak<crate::control::ControlContext>,
    pub(super) policy: Policy,
    pub(super) rates: Mutex<Rates>,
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

    fn grant_ended(&self, project: &str, grant_version: u64) {
        if let Some(ctx) = self.ctx.upgrade() {
            crate::control::withdraw_leader_gives(&ctx, |t| {
                t.project == project && t.grant_version == grant_version
            });
        }
    }

    fn expire(&self, now_ms: u64) {
        if let Some(ctx) = self.ctx.upgrade() {
            crate::control::withdraw_leader_gives(&ctx, |t| t.expires_at_ms <= now_ms);
        }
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

    /// t-3205 S7: a leader's transfer is refused under policy off as a give is, before anything else is looked at.
    #[test]
    fn policy_off_refuses_a_leaders_transfer_too() {
        let gives = ControlGives {
            ctx: Weak::new(),
            policy: Policy::Off,
            rates: Mutex::new(Rates::default()),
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
