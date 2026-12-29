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
//! t-6239 (decision 13 a, 2026-12-11): when the target's machine carries references (`task.dispatch_ref.v1`) and the hub knows the owner
//! who set the grant, the give carries a `dispatch_ref` whose person is that owner, bound to the leader and the grant's version. The
//! target's claim records it as the claim's provenance only while that grant is still in force with `give` for that leader (checked
//! again under the lock at the claim), and the node's done answer verifies it, so the owner gets the acceptance notice. Otherwise the claim
//! is a legacy dispatch's and nobody is told.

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

/// ADR-0155 Amendment B (t-10723): a refused carried give is said to the owner's window at most once per project, machine, agent and
/// task in this long.
const REFUSAL_GAP_MS: u64 = 10 * MINUTE_MS;

/// A refused carried give's project, target machine, target agent (as its machine names it) and task.
type RefusedGive = (String, String, String, String);

/// The refused carried gives said in the last [`REFUSAL_GAP_MS`], in memory only (a restart may say one once more).
#[derive(Default)]
pub(crate) struct GiveRefusals {
    said: HashMap<RefusedGive, u64>,
}

impl GiveRefusals {
    /// Whether the refusal `key` at `now` is said: not when it was said in the last ten minutes, nor while [`MAX_REMEMBERED`] others
    /// were (a flood says no more). Counted when it is. A clock that went back says it rather than waiting until it catches up.
    pub(crate) fn take(&mut self, key: RefusedGive, now: u64) -> bool {
        let recent = |at: u64| now >= at && now - at < REFUSAL_GAP_MS;
        if self.said.get(&key).is_some_and(|&at| recent(at)) {
            return false;
        }
        if self.said.len() >= MAX_REMEMBERED && !self.said.contains_key(&key) {
            self.said.retain(|_, &mut at| recent(at));
            if self.said.len() >= MAX_REMEMBERED {
                return false;
            }
        }
        self.said.insert(key, now);
        true
    }

    /// Forgets `key`, so a refusal whose event could not be written is said at the next one.
    fn forget(&mut self, key: &RefusedGive) {
        self.said.remove(key);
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
    /// ADR-0155 Amendment B (t-10723): the target machine `node` refused the give of `project`'s `task` to its `agent` that the hub
    /// carried for the leader, with `code`. Only `approval.grant_required` (typing there needs the owner's grant, which the window offers)
    /// is written, as the hub's `TeamGiveRefused`, the owner's full windows only, at most once per project, machine, agent and task in
    /// ten minutes. Whether it was written. Called off the runtime (it writes the store); a failed write is said in the log.
    pub(crate) fn note_refused_give(
        &self,
        project: &str,
        task: &str,
        node: &str,
        agent: &str,
        code: &str,
        now_ms: u64,
    ) -> bool {
        if code != ErrorCode::ApprovalGrantRequired.as_str() {
            return false;
        }
        let key = (
            project.to_owned(),
            node.to_owned(),
            agent.to_owned(),
            task.to_owned(),
        );
        let said = || self.give_refusals.lock().unwrap_or_else(|e| e.into_inner());
        if !said().take(key.clone(), now_ms) {
            return false;
        }
        let body = Body::TeamGiveRefused(v1::TeamGiveRefused {
            project_id: project.to_owned(),
            task_id: task.to_owned(),
            node_id: node.to_owned(),
            agent_id: agent.to_owned(),
            code: code.to_owned(),
        });
        let mut g = self.lock();
        match self.emit(&mut g, body, now_ms) {
            Ok(()) => true,
            Err(e) => {
                drop(g);
                said().forget(&key);
                // Operational log, not UI text.
                crate::log_line!(
                    "hub: refused give of {task} to {node}/{agent} not recorded: {}",
                    e.0
                );
                false
            }
        }
    }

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
        // t-6239 (decision 13 a): a reference for the owner who set this grant, bound to the leader and the grant's version, when the
        // target's machine carries references and the hub knows that owner; else none, and the claim is a legacy dispatch's.
        let dispatch_ref = self
            .router
            .has_capability(&to_node, agora_protocol::handshake::TASK_DISPATCH_REF_V1)
            .then(|| self.boards.granted_by_locked(project, &team))
            .flatten()
            .and_then(|owner| {
                self.dispatch_refs.issue_give(
                    &owner,
                    project,
                    &task,
                    &to_node,
                    &to_agent,
                    crate::dispatch_ref::TransferLeader {
                        key: caller.clone(),
                        grant_version: grant.version,
                    },
                    std::time::Instant::now(),
                )
            })
            .unwrap_or_default();
        Ok(crate::board::LeaderGive {
            to_node,
            dispatch: v1::TaskDispatch {
                project_id: project.to_owned(),
                task_id: task,
                agent_id: to_agent,
                dispatch_ref,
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

    /// ADR-0155 Amendment B (t-10723): a refused carried give is said once per project, machine, agent and task in ten minutes; a
    /// clock that went back says it, and past `MAX_REMEMBERED` recent ones nothing more is said until they age.
    #[test]
    fn a_refused_give_is_said_once_per_target_and_task_in_ten_minutes() {
        let key = |task: &str| {
            (
                "p".to_string(),
                "desk".to_string(),
                "a-1".to_string(),
                task.to_string(),
            )
        };
        let mut r = GiveRefusals::default();
        assert!(r.take(key("t-1"), 1_000_000));
        assert!(
            !r.take(key("t-1"), 1_000_000 + REFUSAL_GAP_MS - 1),
            "within ten minutes"
        );
        assert!(r.take(key("t-2"), 1_000_000), "another task");
        assert!(
            r.take(key("t-1"), 1_000_000 + REFUSAL_GAP_MS),
            "ten minutes later"
        );
        assert!(r.take(key("t-1"), 1_000), "a clock that went back");
        let mut full = GiveRefusals::default();
        for i in 0..MAX_REMEMBERED {
            assert!(full.take(key(&format!("f-{i}")), 5_000_000));
        }
        assert!(
            !full.take(key("one more"), 5_000_001),
            "a flood says no more"
        );
        assert!(
            full.take(key("one more"), 5_000_000 + REFUSAL_GAP_MS),
            "until the others age"
        );
    }

    /// ADR-0155 Amendment B (t-10723): only a target machine's `approval.grant_required` is written, as the hub's `TeamGiveRefused`
    /// naming the project, the task, the target and the code, once in ten minutes.
    #[test]
    fn only_a_carried_give_waiting_for_a_grant_is_written_for_the_owner() {
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let written = |hub: &Hub| {
            hub.store()
                .events_after(0, 1000)
                .unwrap()
                .into_iter()
                .filter_map(
                    |e| match v1::Event::decode(e.payload.as_slice()).ok()?.body {
                        Some(Body::TeamGiveRefused(r)) => Some((e.producer, r)),
                        _ => None,
                    },
                )
                .collect::<Vec<_>>()
        };
        let grant = ErrorCode::ApprovalGrantRequired.as_str();
        for other in ["team.grant_refused", "node.offline", "task.not_found", ""] {
            assert!(
                !hub.note_refused_give("p", "t-1", "desk", "a-1", other, 1_000),
                "{other}"
            );
        }
        assert!(written(&hub).is_empty(), "nothing for any other code");
        assert!(hub.note_refused_give("p", "t-1", "desk", "a-1", grant, 1_000));
        assert!(
            !hub.note_refused_give("p", "t-1", "desk", "a-1", grant, 2_000),
            "the leader gave again within ten minutes"
        );
        assert_eq!(
            written(&hub),
            [(
                crate::ca::RESERVED_HUB_ID.to_string(),
                v1::TeamGiveRefused {
                    project_id: "p".into(),
                    task_id: "t-1".into(),
                    node_id: "desk".into(),
                    agent_id: "a-1".into(),
                    code: grant.into(),
                }
            )]
        );
    }

    /// t-6239 (decision 13 a): a leader's give to a machine that carries references names the owner who set the grant. The target's
    /// claim records that owner as its provenance (`by_leader`) and the hub's Dispatched line names the leader for that owner; the done
    /// answer verifies it, and the accepted report leaves the owner's notice, which says the leader gave it. The reference counts for nothing when, by the claim, the grant was
    /// renewed, has expired, or the leader left the team, nor when the target's answer is an error (the claim still stands in each).
    /// No reference is made when the hub does not know who set the grant or the target does not carry references.
    #[test]
    fn a_leaders_accepted_give_tells_the_owner_who_set_the_grant_it_was_given_under() {
        use crate::hub::leader_transfer::tests::{lead, led, FAR, LEAD};
        use crate::hub::task_transfer::tests::{call, result, row};
        use agora_core::team::TeamState;
        use agora_protocol::handshake::{TASK_DISPATCH_REF_V1, TEAM_LEADER_GIVE_TARGET_V1};
        use agora_protocol::v1::{board_edit::Edit, BoardEdit, BoardTaskCreate};
        use serde_json::json;
        let (hub, _) = led();
        let caps = |with_refs: bool| {
            let mut caps = vec![
                "task.dispatch".to_string(),
                TEAM_LEADER_GIVE_TARGET_V1.into(),
            ];
            if with_refs {
                caps.push(TASK_DISPATCH_REF_V1.into());
            }
            caps
        };
        let (_beta, _to_beta) = hub.router().register_with_capabilities("beta", caps(true));
        hub.project_notices_set(&v1::ProjectNoticesSettingsSet {
            project_id: "p".into(),
            dispatcher: true,
            channel: String::new(),
        })
        .unwrap();
        hub.store().enable_task_review("p").unwrap();
        hub.refresh_task_review_projects(20).unwrap();
        let open = |title: &str| {
            hub.board_edit(
                "owner",
                BoardEdit {
                    project_id: "p".into(),
                    edit: Some(Edit::Create(BoardTaskCreate {
                        title: title.into(),
                        ..Default::default()
                    })),
                },
                21,
            )
            .unwrap()
        };
        let give = |task: &str, at: u64| {
            let answer = hub.board_call(
                "gamma",
                &v1::BoardCall {
                    project_id: "p".into(),
                    from_agent: "lead".into(),
                    tool: TOOL.into(),
                    arguments_json: json!({"task_id": task, "agent": "beta/a"}).to_string(),
                    from_run_id: LEAD.to_vec(),
                    ..Default::default()
                },
                at,
            );
            answer.give.unwrap().dispatch.dispatch_ref
        };
        let claim = |task: &str, reference: &[u8], at: u64| {
            result(call(
                &hub,
                "beta",
                2,
                "task_claim",
                json!({"task_id": task}),
                reference,
                at,
            ))
            .unwrap();
            assert_eq!(row(&hub, task).owner, "beta/a", "the claim stands");
        };
        let provenance = |task: &str| crate::dispatch_ref::get(hub.store(), "p", task).unwrap();
        let notices = || {
            hub.personal_notices_page(
                "owner",
                None,
                &v1::PersonalNoticesPage {
                    limit: 50,
                    ..Default::default()
                },
                40,
            )
            .unwrap()
            .notices
        };

        // Under the grant in force: the owner's provenance and line, verified by the done answer, and the notice at acceptance.
        lead(&hub, 5, &["give"], FAR, Some("owner"));
        let first = open("first");
        let reference = give(&first, 1_000);
        assert_eq!(reference.len(), crate::dispatch_ref::REF_LEN);
        claim(&first, &reference, 1_001);
        let p = provenance(&first).unwrap();
        assert_eq!(
            (p.user.as_str(), p.agent.as_str(), p.run, p.verified),
            ("owner", "beta/a", [2; 16], false)
        );
        assert!(p.by_leader, "the leader gave it, for the owner");
        let line = hub
            .lock()
            .task_history
            .for_task("p", &first)
            .rev()
            .find(|e| e.kind() == v1::TaskHistoryKind::Dispatched)
            .cloned()
            .unwrap();
        assert_eq!(
            (
                line.text.as_str(),
                line.actor_user_id.as_str(),
                line.assignee_agent_id.as_str()
            ),
            ("leader:gamma/lead", "owner", "beta/a")
        );
        hub.dispatch_answered(&reference, true);
        assert!(provenance(&first).unwrap().verified);
        result(call(
            &hub,
            "beta",
            2,
            "task_complete",
            json!({"task_id": first, "summary": "done"}),
            &[],
            1_002,
        ))
        .unwrap();
        hub.task_review_decide(
            "owner",
            &v1::TaskReviewDecide {
                project_id: "p".into(),
                task_id: first.clone(),
                report_revision: 1,
                decision: v1::TaskReviewDecision::Accept as i32,
                return_note: String::new(),
            },
            30,
        )
        .unwrap();
        let told = notices();
        assert_eq!(told.len(), 1);
        assert_eq!(told[0].task_id, first);
        assert!(told[0].by_leader, "the notice says the leader gave it");

        // The target's error answer drops what the claim recorded.
        let failed = open("failed");
        let reference = give(&failed, 2_000);
        claim(&failed, &reference, 2_001);
        assert!(provenance(&failed).is_some());
        hub.dispatch_answered(&reference, false);
        assert!(provenance(&failed).is_none());

        // The grant renewed between the give and the claim: nothing recorded, and the line names nobody.
        let renewed = open("renewed");
        let reference = give(&renewed, 3_000);
        lead(&hub, 6, &["give"], FAR, Some("owner"));
        claim(&renewed, &reference, 3_001);
        assert!(provenance(&renewed).is_none());
        assert!(!hub
            .lock()
            .task_history
            .for_task("p", &renewed)
            .any(|e| e.kind() == v1::TaskHistoryKind::Dispatched));

        // The grant expired by the claim.
        lead(&hub, 7, &["give"], 4_500, Some("owner"));
        let expired = open("expired");
        let reference = give(&expired, 4_000);
        claim(&expired, &reference, 4_500);
        assert!(provenance(&expired).is_none());

        // The leader left the team before the claim.
        lead(&hub, 8, &["give"], FAR, Some("owner"));
        let left = open("left");
        let reference = give(&left, 5_000);
        hub.boards.install_team_for_test(
            "p",
            TeamState::restore_with_grant(9, Vec::new(), None).unwrap(),
        );
        claim(&left, &reference, 5_001);
        assert!(provenance(&left).is_none());

        // No reference when the hub does not know who set the grant, or the target does not carry references.
        lead(&hub, 10, &["give"], FAR, None);
        assert!(give(&open("unknown setter"), 6_000).is_empty());
        lead(&hub, 11, &["give"], FAR, Some("owner"));
        let (_beta, _to_beta) = hub.router().register_with_capabilities("beta", caps(false));
        assert!(give(&open("no references"), 7_000).is_empty());
        assert_eq!(notices().len(), 1, "only the first give was told");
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
