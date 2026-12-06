//! ADR-0155 slice 2 (t-2128 S3): the node carries out a leader's `task_give` (the mesh found the calling run is the grant's bound run, with
//! `give` in force) under this machine's policy `team.leader_give` and the ADR's rates, then through the control layer's give
//! ([`crate::control::leader_task_dispatch`]).

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, Weak};

use agora_core::AgentId;
use agora_protocol::{Error, ErrorCode};

use super::policy::LeaderGive as Policy;
use crate::mesh_server::{LeaderGive, LeaderGives};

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
}
