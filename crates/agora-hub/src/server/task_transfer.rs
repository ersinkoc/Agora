//! ADR-0156 slice 3 (t-3205 S8b, agora-ac's design B): the owner's transfer of a shared-board task, after the hub's checks
//! ([`Hub::shared_transfer_start`]): the target's node looks for the checkpoint in the target's checkout, then the hub routes a replacing
//! dispatch that carries its transfer reference. The target's claim under that reference is the one board decision, made in the hub's
//! transaction ([`Hub::transfer_ready`] again under the lock); the transfer's receipt says afterwards whether it went through, so a lost
//! answer is replayed by a retry, never moved twice.

use super::*;
use crate::hub::task_transfer::{kept, SharedTransfer, TransferStart};
use agora_core::task_transfer::Receipt;

/// How long the target's node may take to look for the checkpoint: its look's own deadline
/// ([`agora_platform::GIT_LOOK_DEADLINE_LONGEST`]) and the link (checked by `the_nodes_git_deadlines_fit_the_hubs_waits`).
const PROBE_WAIT: Duration = Duration::from_secs(5);
/// How long the transfer's dispatch may take on the target's node, as any command the hub forwards.
const DISPATCH_WAIT: Duration = super::client::COMMAND_DEADLINE;
/// How long the window's request waits for the whole transfer.
pub(super) const ANSWER_WAIT: Duration = Duration::from_secs(40);

/// The unscoped owner's `TaskTransfer` of the shared board: answered now (a refusal or a replay), or later, once the transfer ran.
pub(super) fn start(hub: &Hub, user: &str, t: &v1::TaskTransfer) -> super::replica::Answer {
    use super::replica::Answer;
    // M1.5 audit (T58): a transfer is the person giving a task to an agent, so it counts against the same limit as a dispatch, every try
    // (a retry too). Before, the owner could make the hub send a node a probe and a replacing dispatch for the same task at the same
    // revision as often as the connection's 256 requests allowed, each with a reference waiting two minutes.
    if !hub.dispatches().admit(user, std::time::Instant::now()) {
        return Answer::Now(Box::new(error_response(
            "",
            &Error::new(ErrorCode::TaskDispatchLimited)
                .with("limit", crate::dispatch::MAX_DISPATCHES as i64),
        )));
    }
    match hub.shared_transfer_start(user, t, now_ms()) {
        Err(error) => Answer::Now(Box::new(error_response("", &error))),
        Ok(TransferStart::Replayed(claim_revision)) => {
            Answer::Now(Box::new(transferred(v1::TaskTransferResult {
                claim_revision,
                replayed: true,
                checkpoint: None,
            })))
        }
        Ok(TransferStart::Probe(transfer)) => {
            let (tx, rx) = tokio::sync::oneshot::channel();
            tokio::spawn(async move {
                let _ = tx.send(run(*transfer).await);
            });
            Answer::Later(rx)
        }
    }
}

fn transferred(result: v1::TaskTransferResult) -> v1::CommandResponse {
    v1::CommandResponse {
        request_id: String::new(),
        result: Some(command_response::Result::Ok(v1::CommandOk {
            result: Some(command_ok::Result::TaskTransfer(result)),
        })),
    }
}

/// The node's answer to one command, within `wait`: its response (its own refusal included), or why there was none.
async fn ask(
    s: &SharedTransfer,
    request: v1::CommandRequest,
    wait: Duration,
) -> Result<v1::CommandResponse, Error> {
    let reply = s.router.send(&s.node, request)?;
    match tokio::time::timeout(wait, reply).await {
        Ok(Ok(response)) => Ok(response),
        Ok(Err(_)) => Err(Error::new(ErrorCode::NodeOffline).with("node_id", s.node.as_str())),
        Err(_) => Err(Error::new(ErrorCode::NodeTimeout).with("node_id", s.node.as_str())),
    }
}

/// `refusal`, with `task.checkpoint_unchecked`'s `task_id` set to `task`: the node's probe names no task.
fn with_task(mut refusal: v1::CommandResponse, task: &str) -> v1::CommandResponse {
    if let Some(command_response::Result::Err(info)) = refusal.result.as_mut() {
        if info.code == ErrorCode::TaskCheckpointUnchecked.as_str() {
            info.params.insert(
                "task_id".into(),
                v1::ParamValue {
                    value: Some(v1::param_value::Value::Str(task.into())),
                },
            );
        }
    }
    refusal
}

pub(super) async fn run(s: SharedTransfer) -> v1::CommandResponse {
    let refuse = |e: Error| error_response("", &e);
    // The look in the target's checkout, read only, outside any lock; the claim below proves the claim, not the checkout (T119).
    let check = match ask(&s, s.probe.clone(), PROBE_WAIT).await {
        Ok(v1::CommandResponse {
            result:
                Some(command_response::Result::Ok(v1::CommandOk {
                    result: Some(command_ok::Result::TaskCheckpointCheck(check)),
                })),
            ..
        }) => check,
        // The node's refusal (an older node's `protocol.capability_missing`, another probe running there), as it gave it; a look it
        // could not make (`task.checkpoint_unchecked`) is named by its task, which only the hub knows.
        Ok(
            refusal @ v1::CommandResponse {
                result: Some(command_response::Result::Err(_)),
                ..
            },
        ) => return with_task(refusal, &s.task),
        // Any other answer is not a probe's (agora-ac N1).
        Ok(_) => {
            return refuse(Error::new(ErrorCode::Internal).with("incident_id", "transfer.probe"))
        }
        Err(error) => return refuse(error),
    };
    // A node before `task.checkpoint_unchecked` answered a look it could not make (its Git failed or ran out of time) as not reachable
    // with nothing named missing: said as a look that could not be made, never a sentence with a hole.
    if check.reach() != v1::TaskCheckpointReach::Reachable && check.missing.is_empty() {
        return refuse(
            Error::new(ErrorCode::TaskCheckpointUnchecked)
                .with("task_id", s.task.as_str())
                .with("reason", "failed"),
        );
    }
    if check.reach() != v1::TaskCheckpointReach::Reachable {
        return refuse(
            Error::new(ErrorCode::TaskCheckpointUnreachable)
                .with("task_id", s.task.as_str())
                .with("missing", check.missing.as_str()),
        );
    }
    let Some(reference) = s.refs.issue_transfer(
        &s.user,
        &s.project,
        &s.task,
        &s.node,
        &s.agent,
        s.revision,
        s.bound.clone(),
        std::time::Instant::now(),
    ) else {
        return refuse(Error::new(ErrorCode::Internal).with("incident_id", "transfer.reference"));
    };
    let mut dispatch = s.dispatch.clone();
    if let Some(command_request::Command::TaskDispatch(d)) = dispatch.command.as_mut() {
        d.dispatch_ref.clone_from(&reference);
    }
    let answer = ask(&s, dispatch, DISPATCH_WAIT).await;
    let dispatched = matches!(
        &answer,
        Ok(v1::CommandResponse {
            result: Some(command_response::Result::Ok(v1::CommandOk {
                result: Some(command_ok::Result::TaskDispatch(_))
            })),
            ..
        })
    );
    crate::dispatch_ref::settle_answer(&s.refs, &s.store, &reference, dispatched);
    // Whether the task moved is the receipt's to say: written with the move, dropped when the target's prompt could not be sent.
    let moved = match kept(&s.store, &s.project, &s.task, s.book) {
        Ok(kept) => match kept.lookup(&s.bound.id, &s.request, s.book) {
            Receipt::Replay(outcome) => Some(outcome.claim_revision),
            Receipt::New | Receipt::Reused => None,
        },
        Err(_) => None,
    };
    match (moved, answer) {
        (Some(claim_revision), _) if dispatched => {
            let mut checkpoint = s.checkpoint.clone();
            checkpoint.check = Some(check);
            transferred(v1::TaskTransferResult {
                claim_revision,
                replayed: false,
                checkpoint: Some(checkpoint),
            })
        }
        // The node said the dispatch was done, yet no transfer was recorded: not answered as one.
        (None, _) if dispatched => {
            refuse(Error::new(ErrorCode::Internal).with("incident_id", "transfer.receipt"))
        }
        // The node's refusal (the claim's own included), or no answer: a retry with this id replays a move that went through.
        (_, Ok(response)) => response,
        (_, Err(error)) => refuse(error),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::hub::task_transfer::tests::{checkpoint, held, row};
    use crate::router::ToNode;
    use crate::store::EventStore;
    use serde_json::json;

    fn transfer(task: &str, revision: u64) -> v1::TaskTransfer {
        v1::TaskTransfer {
            project_id: "p".into(),
            task_id: task.into(),
            transfer_id: vec![9; 16],
            claim_revision: revision,
            target: Some(v1::TeamAgentIdentity {
                node_id: "beta".into(),
                agent_id: "a".into(),
                first_run_id: vec![2; 16],
            }),
            target_run_id: vec![2; 16],
            local_board_node_id: String::new(),
        }
    }

    fn ok(result: command_ok::Result) -> v1::CommandResponse {
        v1::CommandResponse {
            request_id: String::new(),
            result: Some(command_response::Result::Ok(v1::CommandOk {
                result: Some(result),
            })),
        }
    }

    /// M1.5 audit, T58/T119: the owner makes 300 transfers of ONE task at one claim revision, each with its own transfer id, to a target
    /// that never claims. Before the person's dispatch limit counted transfers, the hub sent the node 300 probes and 300 replacing
    /// dispatches; now it sends at most the limit (8 a minute), and refuses the rest with `task.dispatch_limited`.
    #[tokio::test]
    async fn a_flood_of_transfers_of_one_task_is_limited_like_dispatches() {
        let (hub, task) = held();
        checkpoint(&hub, &task, 30);
        let revision = row(&hub, &task).board_revision.unwrap();
        let (_beta, mut beta) = hub.router().register_with_capabilities(
            "beta",
            [
                "task.dispatch",
                agora_protocol::handshake::TASK_TRANSFER_TARGET_V1,
                agora_protocol::handshake::TASK_DISPATCH_REF_V1,
                agora_protocol::handshake::BOARD_HISTORY_V1,
            ]
            .map(String::from)
            .to_vec(),
        );
        let (_alpha, _alpha_rx) = hub.router().register("alpha");
        const TRIES: u128 = 300;
        let (mut later, mut refused) = (Vec::new(), 0);
        for i in 0..TRIES {
            let mut t = transfer(&task, revision);
            t.transfer_id = (i + 1).to_be_bytes().to_vec();
            match start(&hub, "owner", &t) {
                super::super::replica::Answer::Later(rx) => later.push(rx),
                super::super::replica::Answer::Now(_) => refused += 1,
            }
        }
        let (mut probes, mut dispatches) = (0, 0);
        let mut replies = Vec::new();
        while let Ok(Some(ToNode::Command { request, reply, .. })) =
            tokio::time::timeout(Duration::from_millis(300), beta.recv()).await
        {
            match request.command {
                Some(command_request::Command::TaskCheckpointProbe(_)) => {
                    probes += 1;
                    let check = v1::TaskCheckpointCheck {
                        node_id: "beta".into(),
                        checked_at_ms: 35,
                        reach: v1::TaskCheckpointReach::Reachable as i32,
                        missing: String::new(),
                    };
                    let _ = reply.send(ok(command_ok::Result::TaskCheckpointCheck(check)));
                }
                Some(command_request::Command::TaskDispatch(_)) => {
                    dispatches += 1;
                    replies.push(reply);
                }
                other => panic!("{other:?}"),
            }
        }
        let limit = crate::dispatch::MAX_DISPATCHES;
        assert_eq!(
            later.len(),
            limit,
            "the first {limit} are accepted ({refused} refused of {TRIES})"
        );
        assert_eq!(refused, TRIES as usize - limit);
        assert_eq!(
            (probes, dispatches),
            (limit, limit),
            "the node is sent no more than the limit"
        );
    }

    /// t-3205 S8b, end to end with a fake target node: the owner's transfer probes the target's checkout, routes a replacing dispatch
    /// carrying the hub's reference, whose claim (made as the target's node makes it) moves the task; the answer carries the claim
    /// revision and the checkpoint with the probe's check, the old holder's node gets the fixed notice, and a retry replays.
    #[tokio::test]
    async fn the_owners_transfer_probes_then_moves_the_task_and_a_retry_replays() {
        let (hub, task) = held();
        checkpoint(&hub, &task, 30);
        let revision = row(&hub, &task).board_revision.unwrap();
        let (_beta, mut beta) = hub.router().register_with_capabilities(
            "beta",
            [
                "task.dispatch",
                agora_protocol::handshake::TASK_TRANSFER_TARGET_V1,
                agora_protocol::handshake::TASK_DISPATCH_REF_V1,
                agora_protocol::handshake::BOARD_HISTORY_V1,
            ]
            .map(String::from)
            .to_vec(),
        );
        let (_alpha, mut alpha) = hub.router().register("alpha");
        let super::super::replica::Answer::Later(answer) =
            start(&hub, "owner", &transfer(&task, revision))
        else {
            panic!("answered at once");
        };
        // The probe: the target's checkout holds the checkpoint.
        let Some(ToNode::Command { request, reply, .. }) = beta.recv().await else {
            panic!("no probe");
        };
        assert!(matches!(
            request.command,
            Some(command_request::Command::TaskCheckpointProbe(_))
        ));
        let check = v1::TaskCheckpointCheck {
            node_id: "beta".into(),
            checked_at_ms: 35,
            reach: v1::TaskCheckpointReach::Reachable as i32,
            missing: String::new(),
        };
        reply
            .send(ok(command_ok::Result::TaskCheckpointCheck(check.clone())))
            .unwrap();
        // The dispatch: the target's node claims under the hub's reference, as it claims any replacing dispatch.
        let Some(ToNode::Command { request, reply, .. }) = beta.recv().await else {
            panic!("no dispatch");
        };
        let Some(command_request::Command::TaskDispatch(d)) = request.command else {
            panic!("{request:?}")
        };
        assert_eq!(d.replace_claim_revision, revision);
        assert!(!d.dispatch_ref.is_empty());
        let claimed = hub.board_call(
            "beta",
            &v1::BoardCall {
                project_id: "p".into(),
                from_agent: "a".into(),
                tool: "task_claim".into(),
                arguments_json:
                    json!({"task_id": task, "replace_claim_revision": revision.to_string()})
                        .to_string(),
                from_run_id: vec![2; 16],
                dispatch_ref: d.dispatch_ref.clone(),
                ..Default::default()
            },
            40,
        );
        assert!(
            matches!(
                claimed.verdict,
                crate::board::Verdict::Done {
                    is_error: false,
                    ..
                }
            ),
            "{:?}",
            claimed.verdict
        );
        reply
            .send(ok(command_ok::Result::TaskDispatch(
                v1::TaskDispatchResult::default(),
            )))
            .unwrap();
        let answered = answer.await.unwrap();
        let Some(command_response::Result::Ok(v1::CommandOk {
            result: Some(command_ok::Result::TaskTransfer(result)),
        })) = answered.result
        else {
            panic!("{answered:?}")
        };
        assert!(!result.replayed);
        assert_eq!(Some(result.claim_revision), row(&hub, &task).board_revision);
        assert_eq!(row(&hub, &task).owner, "beta/a");
        let reported = result.checkpoint.unwrap();
        assert_eq!(reported.check, Some(check));
        assert_eq!(reported.holder_agent_id, "alpha/a");
        // The old holder's notice, on its own node, sent from the move's commit.
        let Some(ToNode::Command { request, .. }) = alpha.recv().await else {
            panic!("no notice");
        };
        let Some(command_request::Command::MeshPost(post)) = request.command else {
            panic!("{request:?}")
        };
        assert_eq!(post.to, "a");
        assert_eq!(post.body, agora_mesh::broker::task_moved_body(&task));
        assert_eq!(post.origin, crate::ca::RESERVED_HUB_ID);
        // t-3205 S11b (agora-ac's Q2 b): the owner's own line carries no text, whatever the transfer asked, so it never reads as a
        // leader's; the card's last hand-on is the owner's.
        let line = hub
            .task_read(
                &v1::TaskRead {
                    project_id: "p".into(),
                    task_id: task.clone(),
                },
                None,
                50,
            )
            .unwrap()
            .history
            .into_iter()
            .rev()
            .find(|e| e.kind() == v1::TaskHistoryKind::Transferred)
            .unwrap();
        assert_eq!(
            (line.text.as_str(), line.actor_user_id.as_str()),
            ("", "owner")
        );
        let last = row(&hub, &task).last_transfer.unwrap();
        assert_eq!((last.by.as_str(), last.for_owner.as_str()), ("owner", ""));
        // The same transfer again: its first result, replayed, with nothing sent to any node.
        let super::super::replica::Answer::Now(again) =
            start(&hub, "owner", &transfer(&task, revision))
        else {
            panic!("not replayed at once");
        };
        let Some(command_response::Result::Ok(v1::CommandOk {
            result: Some(command_ok::Result::TaskTransfer(replayed)),
        })) = again.result
        else {
            panic!("{again:?}")
        };
        assert!(replayed.replayed && replayed.checkpoint.is_none());
        assert_eq!(replayed.claim_revision, result.claim_revision);
        assert!(beta.try_recv().is_err());
    }

    /// The target's checkout does not hold the checkpoint: `task.checkpoint_unreachable` naming what is missing, no dispatch is sent,
    /// nothing moves and nothing is recorded.
    #[tokio::test]
    async fn an_unreachable_checkpoint_moves_nothing() {
        let check = |missing: &str| {
            ok(command_ok::Result::TaskCheckpointCheck(
                v1::TaskCheckpointCheck {
                    node_id: "beta".into(),
                    checked_at_ms: 35,
                    reach: v1::TaskCheckpointReach::NotReachable as i32,
                    missing: missing.into(),
                },
            ))
        };
        let (e, task) = probed(check("work")).await;
        assert_eq!(e.code, "task.checkpoint_unreachable");
        assert_eq!(text(&e, "task_id"), task);
        assert_eq!(text(&e, "missing"), "work");
        // A node before `task.checkpoint_unchecked` said a look it could not make with nothing missing: never "does not have  yet".
        let (e, task) = probed(check("")).await;
        assert_eq!(e.code, "task.checkpoint_unchecked");
        assert_eq!(text(&e, "task_id"), task);
        assert_eq!(text(&e, "reason"), "failed");
    }

    /// The node's look ran out of time: its refusal names no task, which the hub adds; the reason stays the node's.
    #[tokio::test]
    async fn a_look_that_ran_out_of_time_is_said_with_its_task() {
        let refusal = error_response(
            "",
            &Error::new(ErrorCode::TaskCheckpointUnchecked)
                .with("task_id", "")
                .with("reason", "timeout"),
        );
        let (e, task) = probed(refusal).await;
        assert_eq!(e.code, "task.checkpoint_unchecked");
        assert_eq!(text(&e, "task_id"), task);
        assert_eq!(text(&e, "reason"), "timeout");
    }

    /// The node's Git deadlines for a checkpoint (longest on Windows) fit the hub's waits for its answers: the probe's one look within
    /// [`PROBE_WAIT`] with a second to spare for the link, and an own-board hand-on's look, fetch and second look within the routed
    /// command's deadline. Past either the person hears "machine silent" instead of why.
    #[test]
    fn the_nodes_git_deadlines_fit_the_hubs_waits() {
        use agora_platform::{
            GIT_FETCH_DEADLINE, GIT_FETCH_DEADLINE_LONGEST, GIT_LOOK_DEADLINE,
            GIT_LOOK_DEADLINE_LONGEST,
        };
        assert!(GIT_LOOK_DEADLINE <= GIT_LOOK_DEADLINE_LONGEST);
        assert!(GIT_FETCH_DEADLINE <= GIT_FETCH_DEADLINE_LONGEST);
        assert!(GIT_LOOK_DEADLINE_LONGEST + Duration::from_secs(1) <= PROBE_WAIT);
        assert!(
            GIT_LOOK_DEADLINE_LONGEST + GIT_FETCH_DEADLINE_LONGEST + GIT_LOOK_DEADLINE_LONGEST
                < super::super::client::COMMAND_DEADLINE
        );
    }

    fn text(e: &v1::ErrorInfo, name: &str) -> String {
        match e.params.get(name).and_then(|v| v.value.as_ref()) {
            Some(v1::param_value::Value::Str(s)) => s.clone(),
            other => panic!("{name}: {other:?}"),
        }
    }

    /// The owner's transfer of a held task whose probe the target answers with `answer`: the refusal and the task, after checking that
    /// no dispatch was sent, nothing moved and nothing was recorded.
    async fn probed(answer: v1::CommandResponse) -> (v1::ErrorInfo, String) {
        let (hub, task) = held();
        checkpoint(&hub, &task, 30);
        let revision = row(&hub, &task).board_revision.unwrap();
        let (_beta, mut beta) = hub.router().register_with_capabilities(
            "beta",
            [
                "task.dispatch",
                agora_protocol::handshake::TASK_TRANSFER_TARGET_V1,
                agora_protocol::handshake::TASK_DISPATCH_REF_V1,
                agora_protocol::handshake::BOARD_HISTORY_V1,
            ]
            .map(String::from)
            .to_vec(),
        );
        let super::super::replica::Answer::Later(later) =
            start(&hub, "owner", &transfer(&task, revision))
        else {
            panic!("answered at once");
        };
        let Some(ToNode::Command { reply, .. }) = beta.recv().await else {
            panic!("no probe");
        };
        reply.send(answer).unwrap();
        let answered = later.await.unwrap();
        let Some(command_response::Result::Err(e)) = answered.result else {
            panic!("{answered:?}")
        };
        assert!(beta.try_recv().is_err(), "no dispatch after a failed probe");
        assert_eq!(row(&hub, &task).owner, "alpha/a");
        assert!(hub
            .store()
            .setting(&crate::hub::task_transfer::receipts_key("p", &task))
            .unwrap()
            .is_none());
        (e, task)
    }
    /// t-3205 S11b, end to end with a fake target machine: the leader's hand-on, carried outside the lock, probes the target's checkout
    /// with `leader_transfer` (the grant, the stamped run, the task, the claim it replaces and the leader's transfer id), then routes the
    /// dispatch with it and the hub's reference (its own replaced claim 0, as S11a's node requires); the target's claim moves the task,
    /// the answer is the leader's tool answer, and a repeat with the same id and claim is replayed by the board call itself.
    #[tokio::test]
    async fn a_leaders_hand_on_probes_then_moves_the_task_and_a_repeat_replays() {
        use crate::hub::leader_transfer::tests::{ask, lead, led, target_caps, FAR, LEAD};
        use crate::hub::task_transfer::TransferActor;
        let (hub, task) = led();
        checkpoint(&hub, &task, 30);
        let revision = row(&hub, &task).board_revision.unwrap();
        lead(&hub, 5, &["move_on_quota"], FAR, Some("owner"));
        let (_beta, mut beta) = hub
            .router()
            .register_with_capabilities("beta", target_caps(true));
        let (_alpha, _alpha_rx) = hub.router().register("alpha");
        let carried = ask(&hub, json!({"task_id": task, "to": "beta/a"}), &LEAD, 31);
        let pending = carried.transfer.unwrap();
        let TransferActor::Leader(leader) = &pending.actor else {
            panic!("not the leader's")
        };
        let id = leader.transfer_id;
        let shared = hub
            .transfer_prepare(pending.actor, pending.asked, pending.checkpoint)
            .unwrap();
        assert_eq!(
            shared.user, "owner",
            "the reference is the owner's it acted for"
        );
        let answer = tokio::spawn(run(shared));
        let Some(ToNode::Command { request, reply, .. }) = beta.recv().await else {
            panic!("no probe");
        };
        let Some(command_request::Command::TaskCheckpointProbe(probe)) = request.command else {
            panic!("{request:?}")
        };
        let t = probe.leader_transfer.unwrap();
        assert_eq!(
            (
                t.task_id.as_str(),
                t.replace_claim_revision,
                t.transfer_id.as_slice(),
                t.from_run_id.as_slice(),
                t.team_version,
            ),
            (task.as_str(), revision, &id[..], &LEAD[..], 5)
        );
        assert_eq!(t.grant.as_ref().unwrap().bound_run_id, LEAD.to_vec());
        reply
            .send(ok(command_ok::Result::TaskCheckpointCheck(
                v1::TaskCheckpointCheck {
                    node_id: "beta".into(),
                    checked_at_ms: 35,
                    reach: v1::TaskCheckpointReach::Reachable as i32,
                    missing: String::new(),
                },
            )))
            .unwrap();
        let Some(ToNode::Command { request, reply, .. }) = beta.recv().await else {
            panic!("no dispatch");
        };
        let Some(command_request::Command::TaskDispatch(d)) = request.command else {
            panic!("{request:?}")
        };
        assert_eq!(d.replace_claim_revision, 0);
        assert!(!d.dispatch_ref.is_empty() && d.leader_give.is_none());
        assert_eq!(d.leader_transfer.as_deref(), Some(&*t));
        // The target's claim, as S11a's node makes it after its own checks.
        let claimed = hub.board_call(
            "beta",
            &v1::BoardCall {
                project_id: "p".into(),
                from_agent: "a".into(),
                tool: "task_claim".into(),
                arguments_json:
                    json!({"task_id": task, "replace_claim_revision": revision.to_string()})
                        .to_string(),
                from_run_id: vec![2; 16],
                dispatch_ref: d.dispatch_ref.clone(),
                ..Default::default()
            },
            40,
        );
        assert!(
            matches!(
                claimed.verdict,
                crate::board::Verdict::Done {
                    is_error: false,
                    ..
                }
            ),
            "{:?}",
            claimed.verdict
        );
        reply
            .send(ok(command_ok::Result::TaskDispatch(
                v1::TaskDispatchResult::default(),
            )))
            .unwrap();
        let answered = answer.await.unwrap();
        let Some(command_response::Result::Ok(v1::CommandOk {
            result: Some(command_ok::Result::TaskTransfer(result)),
        })) = answered.result
        else {
            panic!("{answered:?}")
        };
        assert!(!result.replayed);
        assert_eq!(row(&hub, &task).owner, "beta/a");
        assert_eq!(
            row(&hub, &task).last_transfer.unwrap().by,
            "leader:gamma/lead"
        );
        // The same hand-on again, by its id and claim: replayed at once, nothing sent.
        let hex: String = id.iter().map(|b| format!("{b:02x}")).collect();
        let again = ask(
            &hub,
            json!({"task_id": task, "to": "beta/a", "transfer_id": hex, "claim_revision": revision.to_string()}),
            &LEAD,
            2_000,
        );
        assert!(again.transfer.is_none());
        let crate::board::Verdict::Done { result, is_error } = again.verdict else {
            panic!("{:?}", again.verdict)
        };
        assert!(!is_error, "{result}");
        let said: serde_json::Value =
            serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(said["replayed"], true);
        assert_eq!(said["transfer_id"], hex);
        assert_eq!(said["claim_revision"], result_claim(&hub, &task));
        assert!(beta.try_recv().is_err());
    }

    fn result_claim(hub: &Hub, task: &str) -> serde_json::Value {
        json!(row(hub, task).board_revision.unwrap().to_string())
    }
}
