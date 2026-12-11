//! ADR-0156 slice 3 (t-3205 S11b): a leader's `task_transfer` on a shared project, the hand-on of a held task at its holder's checkpoint
//! under the owner's grant (`move_on_quota`), as S7 makes it on a node's own board and S8b lets the owner make it here.
//!
//! The leader's node sends it as a `BoardCall` (`task_transfer`) stamped with the calling run. The hub decides under its lock, in the
//! order of a leader's give (`task_give`): the board not joining, the grant in force naming this leader on the machine the call came in
//! on, unexpired by the hub's clock, carrying `move_on_quota`, its bound run the calling one and live in the view; then the target, an
//! agent of the project running in the view (not the leader itself); the target's machine agreeing on `team.move_on_quota.target.v1`
//! (a machine without it would take the probe as the owner's: nothing is sent to it); the person who set the grant (the owner the move
//! acts for, agora-ac's Q3); then the rates shared with the leader's gives, asked last. [`Hub::transfer_start_as`] then reads the board
//! as for the owner's transfer, in the leader's own receipts. A replay is answered here; otherwise the answer carries the hand-on for
//! `server::node_calls`, which probes the target's checkout and routes the replacing dispatch outside the lock, each carrying
//! `TeamLeaderTransfer`, which the target's machine checks itself (S11a). At the target's claim the hub checks the grant again
//! ([`Hub::leader_grant_holds`]).

use super::task_transfer::{
    leader_book_id, request, Asked, Book, LeaderActor, Pending, Ready, TransferActor,
};
use super::*;
use agora_core::team::GrantAction;
use agora_protocol::{Error, ErrorCode};
use serde_json::{json, Value};

/// The tool's name as the node sends it.
pub(super) const TOOL: &str = agora_mesh::mcp::TASK_TRANSFER_TOOL;

fn invalid(field: &str) -> Error {
    Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// A transfer id as the tool spells it: 32 lowercase hex characters, not all zero (as the leader's node reads it on its own board).
fn transfer_id_of(text: &str) -> Option<[u8; 16]> {
    if text.len() != 32 || !text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    let mut id = [0u8; 16];
    for (i, byte) in id.iter_mut().enumerate() {
        *byte = u8::from_str_radix(text.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    (id != [0; 16]).then_some(id)
}

/// What the leader asked: the task, the target (`agent` of the caller's machine, or `node/agent`), and on a repeat the claim revision
/// and the transfer id its first answer gave.
struct Call {
    task: String,
    to: String,
    to_node: String,
    to_agent: String,
    claim_revision: Option<u64>,
    transfer_id: Option<[u8; 16]>,
}

fn asked(arguments_json: &str, node: &str) -> Result<Call, Error> {
    let args: Value = serde_json::from_str(arguments_json).map_err(|_| invalid("arguments"))?;
    let word = |k: &str| {
        args.get(k)
            .and_then(Value::as_str)
            .filter(|w| !w.is_empty() && w.len() <= 256 && !w.chars().any(char::is_control))
    };
    let task = word("task_id").ok_or_else(|| invalid("task_id"))?;
    let to = word("to").ok_or_else(|| invalid("to"))?;
    let (to_node, to_agent) = match to.split_once('/') {
        None => (node, to),
        Some((n, a)) if !n.is_empty() && !n.contains('/') => (n, a),
        Some(_) => return Err(invalid("to")),
    };
    if !crate::projection::plain_agent_id(to_agent) {
        return Err(invalid("to"));
    }
    let claim_revision = match args.get("claim_revision") {
        None | Some(Value::Null) => None,
        Some(v) => Some(
            v.as_u64()
                .or_else(|| v.as_str().and_then(|s| s.parse::<u64>().ok()))
                .filter(|r| *r > 0)
                .ok_or_else(|| invalid("claim_revision"))?,
        ),
    };
    let transfer_id = match args.get("transfer_id") {
        None | Some(Value::Null) => None,
        Some(v) => Some(
            v.as_str()
                .and_then(transfer_id_of)
                .ok_or_else(|| invalid("transfer_id"))?,
        ),
    };
    Ok(Call {
        task: task.to_owned(),
        to: to.to_owned(),
        to_node: to_node.to_owned(),
        to_agent: to_agent.to_owned(),
        claim_revision,
        transfer_id,
    })
}

/// What a leader's call comes to under the lock.
enum Started {
    /// The id was answered before for this hand-on: its first result.
    Replayed { answer: Value },
    /// Probe and dispatch outside the lock.
    Carry(Box<Pending>),
}

/// The tool's answer for a hand-on that moved (or was replayed), as a leader's `task_transfer` answers on its own board (S7).
pub(crate) fn moved_answer(
    task: &str,
    to: &str,
    id: &[u8; 16],
    from: u64,
    claim_revision: u64,
    replayed: bool,
) -> Value {
    json!({
        "task_id": task,
        "to": to,
        "transfer_id": hex(id),
        "from_claim_revision": from.to_string(),
        "claim_revision": claim_revision.to_string(),
        "replayed": replayed,
    })
}

impl Hub {
    /// `task_transfer` from `node` for its agent `call.from_agent` on the shared board of `project`. A refusal or a replay is the tool's
    /// answer now; a hand-on that can go on is carried by the caller of `board_call` ([`crate::board::Answer::transfer`]).
    pub(super) fn leader_transfer_call(
        &self,
        g: &Inner,
        node: &str,
        call: &v1::BoardCall,
        project: &str,
        now_ms: u64,
    ) -> crate::board::Answer {
        let done = |result: Value, is_error: bool| {
            crate::board::answer(crate::board::Verdict::Done { result, is_error })
        };
        match self.leader_transfer(g, node, call, project, now_ms) {
            Ok(Started::Replayed { answer }) => {
                done(agora_mesh::mcp::ok_tool_result(&answer), false)
            }
            Ok(Started::Carry(pending)) => {
                // Fail-closed until the hand-on is carried: a caller that does not carry it answers an error, never a success.
                let mut answer = done(
                    agora_mesh::mcp::protocol_error_result(
                        &Error::new(ErrorCode::Internal)
                            .with("incident_id", "board.transfer_not_carried"),
                    ),
                    true,
                );
                answer.transfer = Some(pending);
                answer
            }
            Err(e) => done(agora_mesh::mcp::protocol_error_result(&e), true),
        }
    }

    fn leader_transfer(
        &self,
        g: &Inner,
        node: &str,
        call: &v1::BoardCall,
        project: &str,
        now_ms: u64,
    ) -> Result<Started, Error> {
        let asked_call = asked(&call.arguments_json, node)?;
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
        if !grant.actions.contains(&GrantAction::MoveOnQuota) {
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
        let Call {
            task,
            to,
            to_node,
            to_agent,
            claim_revision,
            transfer_id,
        } = asked_call;
        let target = crate::projection::qualified(&to_node, &to_agent);
        if target == caller {
            return Err(invalid("to"));
        }
        let (first_run, target_run) = g
            .view
            .agents
            .get(&target)
            .filter(|a| {
                a.running
                    && !a.forgotten
                    && a.node_id == to_node
                    && agora_core::same_project(&a.project_id, project)
            })
            .and_then(|a| Some((a.first_run?, a.run_id?)))
            .ok_or_else(|| {
                Error::new(ErrorCode::MeshRecipientUnknown).with("to", target.as_str())
            })?;
        // A machine without the word would take the probe as the owner's: nothing goes to it (agora-ac's n1).
        if !self.router.has_capability(
            &to_node,
            agora_protocol::handshake::TEAM_MOVE_ON_QUOTA_TARGET_V1,
        ) {
            return Err(Error::new(ErrorCode::ProtocolCapabilityMissing).with(
                "capability",
                agora_protocol::handshake::TEAM_MOVE_ON_QUOTA_TARGET_V1,
            ));
        }
        // The owner the move acts for: the person who set this very grant (agora-ac's Q3). A grant set before the hub kept it names
        // nobody, and the hand-on is refused rather than recorded for no one.
        let for_owner = self
            .boards
            .granted_by(project)
            .filter(|(version, _)| *version == grant.version)
            .map(|(_, user)| user)
            .ok_or_else(|| {
                Error::new(ErrorCode::TeamGrantRefused)
                    .with("project_id", project)
                    .with("reason", "version")
            })?;
        let wire: v1::TeamGrant =
            prost::Message::decode(grant.statement.as_slice()).map_err(|_| not_leader())?;
        let revision = match claim_revision {
            Some(r) => r,
            None => g
                .view
                .tasks
                .get(&format!("{project}/{task}"))
                .and_then(|row| row.board_revision)
                .unwrap_or(0),
        };
        let id = match transfer_id {
            Some(id) => id,
            None => {
                let mut id = [0u8; 16];
                getrandom::getrandom(&mut id).map_err(|_| {
                    Error::new(ErrorCode::Internal).with("incident_id", "transfer.id")
                })?;
                if id == [0; 16] {
                    id[0] = 1;
                }
                id
            }
        };
        if !self
            .leader_gives
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take(&caller, project, now_ms)
        {
            return Err(Error::new(ErrorCode::MeshRateLimited));
        }
        let bound = crate::dispatch_ref::Transfer {
            id: leader_book_id(&run, &id),
            first_run,
            run: target_run,
            leader: Some(crate::dispatch_ref::TransferLeader {
                key: caller.clone(),
                grant_version: grant.version,
            }),
        };
        let asked = Asked {
            project: project.to_owned(),
            task: task.clone(),
            revision,
            node: to_node.clone(),
            agent: to_agent.clone(),
            request: request(&task, revision, &to_node, &to_agent, &bound),
            bound,
        };
        let book = Book::Leader {
            grant_version: grant.version,
        };
        match self.transfer_start_as(g, &asked, book, now_ms)? {
            Ready::Replay(outcome) => Ok(Started::Replayed {
                answer: moved_answer(&task, &to, &id, revision, outcome.claim_revision, true),
            }),
            Ready::Go { checkpoint, .. } => Ok(Started::Carry(Box::new(Pending {
                actor: TransferActor::Leader(Box::new(LeaderActor {
                    key: caller,
                    run,
                    team_version: team.version(),
                    grant: wire,
                    grant_version: grant.version,
                    for_owner,
                    transfer_id: id,
                    to,
                })),
                asked,
                checkpoint: *checkpoint,
            }))),
        }
    }

    /// t-3205 S11b: the leader's grant at the target's claim, under the lock: still the one in force at the version the hand-on was
    /// made under, naming that leader, unexpired by the hub's clock and carrying `move_on_quota`, so a grant ended or expired between the
    /// call and the claim moves nothing.
    pub(super) fn leader_grant_holds(
        &self,
        project: &str,
        leader: &crate::dispatch_ref::TransferLeader,
        now_ms: u64,
    ) -> Result<(), Error> {
        self.leader_grant_allows(project, leader, GrantAction::MoveOnQuota, now_ms)
    }

    /// [`Self::leader_grant_holds`] for `action`: t-6239 asks it with `give` at the claim of a leader's give.
    pub(super) fn leader_grant_allows(
        &self,
        project: &str,
        leader: &crate::dispatch_ref::TransferLeader,
        action: GrantAction,
        now_ms: u64,
    ) -> Result<(), Error> {
        let not_leader = || Error::new(ErrorCode::TeamNotLeader).with("project_id", project);
        let team = self.boards.team(project);
        let grant = team.grant().ok_or_else(not_leader)?;
        let key =
            crate::projection::qualified(grant.leader.node.as_str(), grant.leader.agent.as_str());
        if grant.version != leader.grant_version || key != leader.key {
            return Err(not_leader());
        }
        if now_ms >= grant.expires_at_ms {
            return Err(Error::new(ErrorCode::TeamGrantExpired).with("project_id", project));
        }
        if !grant.actions.contains(&action) {
            return Err(not_leader());
        }
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub(crate) mod tests {
    use super::*;
    use crate::hub::task_transfer::tests::{call, checkpoint, held_by, result, row};
    use crate::hub::task_transfer::{kept, receipts_key, Kept};
    use agora_core::task_transfer::{Receipt, TransferOutcome};
    use agora_core::team::{AgentIdentity, Role, TeamMember, TeamState};
    use agora_core::{AgentId, NodeId, RunId};

    /// The leader's first run and run.
    pub(crate) const LEAD: [u8; 16] = [3; 16];
    /// An expiry far past every clock these tests use.
    pub(crate) const FAR: u64 = 1_000_000_000;

    /// A project on three machines (the hub's board): `alpha/a` holds a task, `beta/a` can take it, `gamma/lead` may lead.
    pub(crate) fn led() -> (Hub, String) {
        held_by(&[("alpha", "a", 1), ("beta", "a", 2), ("gamma", "lead", 3)])
    }

    /// The owner's grant to `gamma/lead` (bound to [`LEAD`]) made at `version` with `actions`.
    pub(crate) fn wire_grant(version: u64, actions: &[&str], expires: u64) -> v1::TeamGrant {
        v1::TeamGrant {
            project_id: "p".into(),
            leader: Some(v1::TeamAgentIdentity {
                node_id: "gamma".into(),
                agent_id: "lead".into(),
                first_run_id: LEAD.to_vec(),
            }),
            bound_run_id: LEAD.to_vec(),
            team_version: version,
            actions: actions.iter().map(|a| a.to_string()).collect(),
            include_skip_permissions: false,
            issued_at_ms: 1,
            expires_at_ms: expires,
            nonce: "0123456789abcdef0123456789abcdef".into(),
            signer_device_id: "d1".into(),
            signature: vec![7; 64],
        }
    }

    /// The team at `version`: `gamma/lead` the leader bound to its run, under that grant (none for no `actions`), set by `by`.
    pub(crate) fn lead(hub: &Hub, version: u64, actions: &[&str], expires: u64, by: Option<&str>) {
        let grant = (!actions.is_empty()).then(|| {
            crate::board::teams::grant_from_statement(&prost::Message::encode_to_vec(&wire_grant(
                version, actions, expires,
            )))
            .unwrap()
        });
        let members = vec![(
            AgentIdentity {
                node: NodeId::new("gamma"),
                agent: AgentId::new("lead"),
                first_run: RunId::new(LEAD),
            },
            TeamMember {
                role: Role::Leader,
                binding: Some(RunId::new(LEAD)),
            },
        )];
        let team = TeamState::restore_with_grant(version, members, grant).unwrap();
        hub.boards.install_team_for_test("p", team);
        hub.boards
            .set_granted_by("p", by.map(|user| (version, user.to_owned())));
    }

    /// The leader's `task_transfer` as its machine sends it, stamped with `run`.
    pub(crate) fn ask(hub: &Hub, args: Value, run: &[u8], at: u64) -> crate::board::Answer {
        hub.board_call(
            "gamma",
            &v1::BoardCall {
                project_id: "p".into(),
                from_agent: "lead".into(),
                tool: TOOL.into(),
                arguments_json: args.to_string(),
                from_run_id: run.to_vec(),
                ..Default::default()
            },
            at,
        )
    }

    /// The capabilities of a target's machine, with or without the leader's hand-on.
    pub(crate) fn target_caps(with_word: bool) -> Vec<String> {
        let mut caps = vec![
            "task.dispatch",
            agora_protocol::handshake::TASK_TRANSFER_TARGET_V1,
            agora_protocol::handshake::TASK_DISPATCH_REF_V1,
            agora_protocol::handshake::BOARD_HISTORY_V1,
        ];
        if with_word {
            caps.push(agora_protocol::handshake::TEAM_MOVE_ON_QUOTA_TARGET_V1);
        }
        caps.into_iter().map(String::from).collect()
    }

    fn refusal(answer: crate::board::Answer) -> (String, Value) {
        assert!(answer.transfer.is_none(), "a refusal carries nothing");
        result(answer).unwrap_err()
    }

    /// t-3205 S11b: the leader's checks, in the order of a leader's give, each refusing before anything is sent: no grant, a grant
    /// without `move_on_quota`, an expired one, a call without the stamped run or from another run, the leader itself or an agent not
    /// running as the target, a target machine without `team.move_on_quota.target.v1` (agora-ac's n1: nothing is sent to it, the probe
    /// included), a grant whose setter the hub does not know (agora-ac's Q3: fail closed), and the rates, asked last.
    #[test]
    fn a_leaders_hand_on_is_refused_before_anything_is_sent() {
        let (hub, task) = led();
        checkpoint(&hub, &task, 30);
        let (_beta, mut beta) = hub
            .router()
            .register_with_capabilities("beta", target_caps(false));
        let to_beta = json!({"task_id": task, "to": "beta/a"});
        let code = |answer| refusal(answer).0;
        assert_eq!(
            code(ask(&hub, to_beta.clone(), &LEAD, 31)),
            "team.not_leader"
        );
        lead(&hub, 5, &["give"], FAR, Some("owner"));
        assert_eq!(
            code(ask(&hub, to_beta.clone(), &LEAD, 31)),
            "team.not_leader"
        );
        lead(&hub, 5, &["move_on_quota"], 31, Some("owner"));
        assert_eq!(
            code(ask(&hub, to_beta.clone(), &LEAD, 31)),
            "team.grant_expired"
        );
        lead(&hub, 5, &["move_on_quota"], FAR, Some("owner"));
        assert_eq!(code(ask(&hub, to_beta.clone(), &[], 31)), "team.not_leader");
        assert_eq!(
            code(ask(&hub, to_beta.clone(), &[9; 16], 31)),
            "team.not_leader"
        );
        let (_, params) = refusal(ask(
            &hub,
            json!({"task_id": task, "to": "gamma/lead"}),
            &LEAD,
            31,
        ));
        assert_eq!(params["field"], "to");
        assert_eq!(
            code(ask(
                &hub,
                json!({"task_id": task, "to": "beta/zz"}),
                &LEAD,
                31
            )),
            "mesh.recipient_unknown"
        );
        let (code_missing, params) = refusal(ask(&hub, to_beta.clone(), &LEAD, 31));
        assert_eq!(
            (code_missing.as_str(), params["capability"].as_str()),
            (
                "protocol.capability_missing",
                Some(agora_protocol::handshake::TEAM_MOVE_ON_QUOTA_TARGET_V1)
            )
        );
        assert!(beta.try_recv().is_err(), "nothing sent, the probe included");

        let (hub, task) = led();
        checkpoint(&hub, &task, 30);
        let (_beta, mut beta) = hub
            .router()
            .register_with_capabilities("beta", target_caps(true));
        let to_beta = json!({"task_id": task, "to": "beta/a"});
        lead(&hub, 5, &["move_on_quota"], FAR, None);
        let (code_by, params) = refusal(ask(&hub, to_beta.clone(), &LEAD, 31));
        assert_eq!(
            (code_by.as_str(), params["reason"].as_str()),
            ("team.grant_refused", Some("version"))
        );
        // Who set a grant counts only for that grant.
        hub.boards.set_granted_by("p", Some((4, "owner".into())));
        assert_eq!(
            code(ask(&hub, to_beta.clone(), &LEAD, 31)),
            "team.grant_refused"
        );
        lead(&hub, 5, &["move_on_quota"], FAR, Some("owner"));
        let carried = ask(&hub, to_beta.clone(), &LEAD, 32);
        let pending = carried.transfer.unwrap();
        assert_eq!(
            pending.asked.revision,
            row(&hub, &task).board_revision.unwrap()
        );
        assert_eq!(code(ask(&hub, to_beta, &LEAD, 33)), "mesh.rate_limited");
        assert!(beta.try_recv().is_err(), "the hub sends nothing itself");
    }

    /// t-3205 S11b: at the target's claim the hub checks the leader's grant again under its lock: ended (or renewed) since the call,
    /// the claim moves nothing; still in force, the task moves, the hub's line names the leader and the owner it acted for, the card's
    /// last hand-on says so, and the receipt goes to the leader's own row (the owner's stays empty).
    #[test]
    fn the_targets_claim_checks_the_leaders_grant_again_and_records_whom_it_acted_for() {
        let (hub, task) = led();
        checkpoint(&hub, &task, 30);
        let revision = row(&hub, &task).board_revision.unwrap();
        let bound = crate::dispatch_ref::Transfer {
            id: leader_book_id(&LEAD, &[4; 16]),
            first_run: [2; 16],
            run: [2; 16],
            leader: Some(crate::dispatch_ref::TransferLeader {
                key: "gamma/lead".into(),
                grant_version: 5,
            }),
        };
        let reference = hub
            .dispatch_refs
            .issue_transfer(
                "owner",
                "p",
                &task,
                "beta",
                "a",
                revision,
                bound.clone(),
                std::time::Instant::now(),
            )
            .unwrap();
        let claim = |at| {
            call(
                &hub,
                "beta",
                2,
                "task_claim",
                json!({"task_id": task, "replace_claim_revision": revision.to_string()}),
                &reference,
                at,
            )
        };
        // The grant ended (a later version, no grant): nothing moves.
        lead(&hub, 6, &[], FAR, None);
        assert_eq!(result(claim(40)).unwrap_err().0, "team.not_leader");
        // Renewed at another version: not the grant the hand-on was made under.
        lead(&hub, 6, &["move_on_quota"], FAR, Some("owner"));
        assert_eq!(result(claim(40)).unwrap_err().0, "team.not_leader");
        // In force, but expired by the hub's clock.
        lead(&hub, 5, &["move_on_quota"], 40, Some("owner"));
        assert_eq!(result(claim(40)).unwrap_err().0, "team.grant_expired");
        assert_eq!(row(&hub, &task).owner, "alpha/a");
        lead(&hub, 5, &["move_on_quota"], FAR, Some("owner"));
        result(claim(41)).unwrap();
        let moved = row(&hub, &task);
        assert_eq!(moved.owner, "beta/a");
        let last = moved.last_transfer.unwrap();
        assert_eq!(
            (last.by.as_str(), last.for_owner.as_str()),
            ("leader:gamma/lead", "owner")
        );
        let line = hub
            .lock()
            .task_history
            .for_task("p", &task)
            .rev()
            .find(|e| e.kind() == v1::TaskHistoryKind::Transferred)
            .cloned()
            .unwrap();
        assert_eq!(
            (line.text.as_str(), line.actor_user_id.as_str()),
            ("leader:gamma/lead", "owner")
        );
        assert!(hub
            .store()
            .setting(&receipts_key("p", &task))
            .unwrap()
            .is_none());
        let book = Book::Leader { grant_version: 5 };
        let kept = kept(hub.store(), "p", &task, book).unwrap();
        assert!(matches!(
            kept.lookup(
                &bound.id,
                &request(&task, revision, "beta", "a", &bound),
                book
            ),
            Receipt::Replay(_)
        ));
        // A scoped window sees that the task was handed on, and when; never by whom or for whom (agora-ac's Q2).
        let scope = crate::scope::Scope::from_view(
            ["alpha/p", "beta/p", "gamma/p"]
                .into_iter()
                .map(String::from)
                .collect(),
            &hub.view().0,
        );
        let read = v1::TaskRead {
            project_id: "p".into(),
            task_id: task.clone(),
        };
        let scoped = hub.task_read(&read, Some(&scope), 42).unwrap();
        let line = scoped
            .history
            .iter()
            .find(|e| e.kind() == v1::TaskHistoryKind::Transferred)
            .unwrap();
        assert!(line.text.is_empty() && line.actor_user_id.is_empty());
        let full = hub.task_read(&read, None, 42).unwrap();
        assert!(full
            .history
            .iter()
            .any(|e| e.text == "leader:gamma/lead" && e.actor_user_id == "owner"));
    }

    /// agora-ac's Q1: a leader's receipt replays only under the grant version it was made at; under another one the id is reused, never a
    /// fresh move. The owner's book knows no versions.
    #[test]
    fn a_leaders_receipt_replays_only_under_its_grant_version() {
        let bound = crate::dispatch_ref::Transfer {
            id: [4; 16],
            first_run: [2; 16],
            run: [2; 16],
            leader: None,
        };
        let req = request("t-1", 7, "beta", "a", &bound);
        let mut kept = Kept::default();
        let at = Book::Leader { grant_version: 5 };
        kept.record(
            [4; 16],
            req.clone(),
            TransferOutcome { claim_revision: 9 },
            at,
        );
        assert!(matches!(
            kept.lookup(&[4; 16], &req, at),
            Receipt::Replay(_)
        ));
        assert!(matches!(
            kept.lookup(&[4; 16], &req, Book::Leader { grant_version: 6 }),
            Receipt::Reused
        ));
        assert!(matches!(kept.lookup(&[5; 16], &req, at), Receipt::New));
        // A hand-on whose prompt could not be sent takes its receipt with it, version and all.
        let (same, gone) = kept.without_outcome(8);
        assert!(!gone && matches!(same.lookup(&[4; 16], &req, at), Receipt::Replay(_)));
        let (left, gone) = kept.without_outcome(9);
        assert!(gone && matches!(left.lookup(&[4; 16], &req, at), Receipt::New));
        // Kept apart: two runs (or two leaders) never share an id.
        assert_ne!(
            leader_book_id(&LEAD, &[4; 16]),
            leader_book_id(&[9; 16], &[4; 16])
        );
    }

    /// agora-ac's Q2 (a): only `leader:` and a valid hub-wide agent key reads as a leader's line; anything else is not one.
    #[test]
    fn a_leaders_line_is_read_strictly() {
        use crate::hub::task_transfer::{leader_line, leader_of_line};
        assert_eq!(
            leader_of_line(&leader_line("gamma/lead")),
            Some("gamma/lead")
        );
        for text in [
            "",
            "leader:",
            "leader:gamma",
            "leader:/lead",
            "leader:gamma/",
            "leader:gamma/lead/x",
            "leader:gamma/lead\n",
            "Leader:gamma/lead",
            " leader:gamma/lead",
            "owner",
        ] {
            assert_eq!(leader_of_line(text), None, "{text:?}");
        }
    }
}
