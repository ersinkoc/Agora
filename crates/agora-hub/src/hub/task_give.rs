//! ADR-0155 slice 2 (t-2128 S7c): a leader's `task_give` on a shared project.
//!
//! The leader's node sends it as a `BoardCall` (`task_give`) stamped with the calling run (`from_run_id`, as `task_checkpoint` is). The
//! hub decides under its lock and carries nothing there: it takes the call only from the leader the grant in force names, on the very
//! machine the call came in on (the link's identity, never the call's word), from the grant's bound run while that run is live in the
//! hub's view, under a grant that carries `give` and has not expired by the hub's clock (agora-ac's condition B). The target must be an
//! agent of the project running in the view, on a machine that agreed on `team.leader_give.target.v1`: a machine of 0.3.57 offers
//! `team.leader_give.v1` and would run a carried give as a person's dispatch. The hub's rates (1 give per second per leader, 30 per minute
//! per project) are asked last. The answer then carries a `TaskDispatch` with `leader_give` (the team version, the stamped run and the
//! owner's signed grant), which `server::node_calls` sends to the target's machine outside the lock; that machine checks the give again
//! against the statement it kept (t-2128 S8) and claims the task, and its answer goes back to the leader as the tool's.
//!
//! The give carries no `dispatch_ref`: its claim records no person's provenance, so no acceptance notice is written for it (a leader is
//! not a person; `docs/backlog/follow-ups.md`).

use super::*;
use agora_core::team::GrantAction;
use agora_protocol::{Error, ErrorCode};
use serde_json::Value;
use std::collections::{HashMap, VecDeque};

/// The tool's name as the node sends it.
pub(super) const TOOL: &str = agora_mesh::mcp::TASK_GIVE_TOOL;

/// The least time between two gives of one leader, and the most gives in a project per minute (ADR-0155's rates at the writer).
const LEADER_INTERVAL_MS: u64 = 1_000;
const PROJECT_PER_MINUTE: usize = 30;
const MINUTE_MS: u64 = 60_000;
/// The most leaders and projects remembered at once; the oldest is forgotten first.
const MAX_REMEMBERED: usize = 4096;

/// The gives counted against the rates, in memory only (a restart forgets them, as a node's do).
#[derive(Default)]
pub(crate) struct GiveRates {
    by_leader: HashMap<String, u64>,
    by_project: HashMap<String, VecDeque<u64>>,
}

impl GiveRates {
    /// Whether a give by `leader` (`node/agent`) in `project` at `now` stays within the rates; counted when it does. A clock that went
    /// back allows it rather than refusing until it catches up.
    pub(crate) fn take(&mut self, leader: &str, project: &str, now: u64) -> bool {
        if self
            .by_leader
            .get(leader)
            .is_some_and(|&at| now >= at && now - at < LEADER_INTERVAL_MS)
        {
            return false;
        }
        let window = self.by_project.entry(project.to_owned()).or_default();
        window.retain(|&at| now < at || now - at < MINUTE_MS);
        if window.len() >= PROJECT_PER_MINUTE {
            return false;
        }
        window.push_back(now);
        if self.by_leader.len() >= MAX_REMEMBERED && !self.by_leader.contains_key(leader) {
            self.by_leader
                .retain(|_, &mut at| now >= at && now - at < LEADER_INTERVAL_MS);
        }
        if self.by_project.len() > MAX_REMEMBERED {
            self.by_project
                .retain(|_, w| w.back().is_some_and(|&at| now < at || now - at < MINUTE_MS));
        }
        self.by_leader.insert(leader.to_owned(), now);
        true
    }
}

fn invalid(field: &str) -> Error {
    Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field)
}

/// `task_id` and the target (`agent`: an agent of the caller's machine, or `node/agent` for one of another machine), checked as the
/// node's own board checks a word.
fn asked(arguments_json: &str, node: &str) -> Result<(String, String, String), Error> {
    let args: Value = serde_json::from_str(arguments_json).map_err(|_| invalid("arguments"))?;
    let word = |k: &str| {
        args.get(k)
            .and_then(Value::as_str)
            .filter(|w| !w.is_empty() && w.len() <= 256 && !w.chars().any(char::is_control))
    };
    let task = word("task_id").ok_or_else(|| invalid("task_id"))?;
    let agent = word("agent").ok_or_else(|| invalid("agent"))?;
    let (to_node, to_agent) = match agent.split_once('/') {
        None => (node, agent),
        Some((n, a)) if !n.is_empty() => (n, a),
        Some(_) => return Err(invalid("agent")),
    };
    if !crate::projection::plain_agent_id(to_agent) {
        return Err(invalid("agent"));
    }
    Ok((task.to_owned(), to_node.to_owned(), to_agent.to_owned()))
}

impl Hub {
    /// `task_give` from `node` for its agent `call.from_agent` on the shared board of `project`. A refusal is the tool's error; a give
    /// that holds is carried by the caller of `board_call` ([`crate::board::Answer::give`]).
    pub(super) fn give_call(
        &self,
        g: &Inner,
        node: &str,
        call: &v1::BoardCall,
        project: &str,
        now_ms: u64,
    ) -> crate::board::Answer {
        match self.leader_give(g, node, call, project, now_ms) {
            Ok(give) => {
                // Fail-closed until the give is carried: a caller that does not carry it answers an error, never a success.
                let mut answer = crate::board::answer(crate::board::Verdict::Done {
                    result: agora_mesh::mcp::protocol_error_result(
                        &Error::new(ErrorCode::Internal)
                            .with("incident_id", "board.give_not_carried"),
                    ),
                    is_error: true,
                });
                answer.give = Some(give);
                answer
            }
            Err(e) => crate::board::answer(crate::board::Verdict::Done {
                result: agora_mesh::mcp::protocol_error_result(&e),
                is_error: true,
            }),
        }
    }

    fn leader_give(
        &self,
        g: &Inner,
        node: &str,
        call: &v1::BoardCall,
        project: &str,
        now_ms: u64,
    ) -> Result<crate::board::LeaderGive, Error> {
        let (task, to_node, to_agent) = asked(&call.arguments_json, node)?;
        let not_leader = || Error::new(ErrorCode::TeamNotLeader).with("project_id", project);
        if self.boards.joining(project, now_ms) {
            return Err(Error::new(ErrorCode::TeamJoining).with("project_id", project));
        }
        let team = self.boards.team(project);
        let grant = team.grant().cloned().ok_or_else(not_leader)?;
        // The leader the grant names, on the machine this call came in on: never another machine's agent by the call's word.
        if grant.leader.node.as_str() != node || grant.leader.agent.as_str() != call.from_agent {
            return Err(not_leader());
        }
        if now_ms >= grant.expires_at_ms {
            return Err(Error::new(ErrorCode::TeamGrantExpired).with("project_id", project));
        }
        if !grant.actions.contains(&GrantAction::Give) {
            return Err(not_leader());
        }
        // The stamped run: the grant's bound run, and the one the hub's view shows that leader running now on this machine.
        let run = <[u8; 16]>::try_from(call.from_run_id.as_slice()).map_err(|_| not_leader())?;
        if &run != grant.bound_run.as_bytes() {
            return Err(not_leader());
        }
        let caller = crate::projection::qualified(node, &call.from_agent);
        let live = g.view.agents.get(&caller).is_some_and(|a| {
            a.running
                && !a.forgotten
                && a.node_id == node
                && a.run_id == Some(run)
                && a.first_run == Some(*grant.leader.first_run.as_bytes())
                && agora_core::same_project(&a.project_id, project)
        });
        if !live {
            return Err(not_leader());
        }
        let target = crate::projection::qualified(&to_node, &to_agent);
        let running = g.view.agents.get(&target).is_some_and(|a| {
            a.running
                && !a.forgotten
                && a.node_id == to_node
                && agora_core::same_project(&a.project_id, project)
        });
        if !running {
            return Err(Error::new(ErrorCode::MeshRecipientUnknown).with("to", target.as_str()));
        }
        // An open task: on this board, not done, held by nobody. The target already holding it is not open either: its
        // machine claims only an open task, so a retry after a give that did land answers task.not_open here as it would there.
        let row = g
            .view
            .tasks
            .get(&format!("{project}/{task}"))
            .filter(|row| row.board_revision.is_some() && row.legacy_writer.is_none())
            .ok_or_else(|| Error::new(ErrorCode::TaskNotFound).with("task_id", task.as_str()))?;
        if row.done || !row.owner.is_empty() {
            return Err(Error::new(ErrorCode::TaskNotOpen).with("task_id", task.as_str()));
        }
        if !self.router.has_capability(
            &to_node,
            agora_protocol::handshake::TEAM_LEADER_GIVE_TARGET_V1,
        ) {
            return Err(Error::new(ErrorCode::ProtocolCapabilityMissing).with(
                "capability",
                agora_protocol::handshake::TEAM_LEADER_GIVE_TARGET_V1,
            ));
        }
        let wire: v1::TeamGrant =
            prost::Message::decode(grant.statement.as_slice()).map_err(|_| not_leader())?;
        if !self
            .leader_gives
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take(&caller, project, now_ms)
        {
            return Err(Error::new(ErrorCode::MeshRateLimited));
        }
        Ok(crate::board::LeaderGive {
            to_node,
            dispatch: v1::TaskDispatch {
                project_id: project.to_owned(),
                task_id: task,
                agent_id: to_agent,
                leader_give: Some(Box::new(v1::TeamLeaderGive {
                    team_version: team.version(),
                    from_run_id: run.to_vec(),
                    grant: Some(wire),
                })),
                ..Default::default()
            },
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_rates_hold_a_leader_to_one_give_a_second_and_a_project_to_thirty_a_minute() {
        let mut r = GiveRates::default();
        assert!(r.take("n/a", "p", 10_000));
        assert!(!r.take("n/a", "p", 10_500), "within a second");
        assert!(r.take("n/a", "p", 11_000));
        assert!(
            r.take("n/a", "q", 12_000),
            "another project, a second later"
        );
        for i in 0..28 {
            assert!(r.take(&format!("n/l{i}"), "p", 12_000));
        }
        assert!(!r.take("n/late", "p", 12_000), "thirty in a minute");
        assert!(r.take("n/late", "other", 12_000));
        assert!(r.take("n/late", "p", 71_000), "a minute later");
        assert!(r.take("n/back", "p", 5_000), "a clock that went back");
    }

    #[test]
    fn the_target_is_an_agent_of_the_callers_machine_or_one_named_with_its_machine() {
        assert_eq!(
            asked(r#"{"task_id":"t-1","agent":"b"}"#, "alpha").unwrap(),
            ("t-1".into(), "alpha".into(), "b".into())
        );
        assert_eq!(
            asked(r#"{"task_id":"t-1","agent":"beta/b"}"#, "alpha").unwrap(),
            ("t-1".into(), "beta".into(), "b".into())
        );
        for bad in [
            r#"{"task_id":"t-1","agent":"/b"}"#,
            r#"{"task_id":"t-1","agent":"beta/b/c"}"#,
            r#"{"task_id":"t-1"}"#,
            r#"{"agent":"b"}"#,
            "[]",
        ] {
            assert!(asked(bad, "alpha").is_err(), "{bad}");
        }
    }
}
