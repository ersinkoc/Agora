//! What a node asks of the hub for its agents: mesh posts and helpers across machines, board joins, forgets and board calls.

use super::*;

/// A node's `MeshPost` for an agent on another node: forwarded to that node like a client command (ADR-0029) with `origin`
/// set from the connection, whatever the node wrote. The answer (or an error) is sent on `answers`.
pub(super) fn post_for_node(
    hub: &Arc<Hub>,
    node_id: &str,
    req: v1::CommandRequest,
    open: &Arc<std::sync::atomic::AtomicUsize>,
    answers: tokio::sync::mpsc::UnboundedSender<v1::CommandResponse>,
    subtasks_agreed: bool,
) {
    use std::sync::atomic::Ordering;
    let rid = req.request_id.clone();
    let refuse = |e: Error| {
        let _ = answers.send(error_response(&rid, &e));
    };
    let post = match req.command {
        Some(command_request::Command::MeshPost(post)) => post,
        Some(command_request::Command::BoardCall(call)) => {
            return board_for_node(hub, node_id, &rid, &call, open, answers, subtasks_agreed);
        }
        // ADR-0119: a helper started on another machine, its result, following it and releasing it.
        Some(
            command_request::Command::HelperStart(_)
            | command_request::Command::HelperStartResult(_)
            | command_request::Command::HelperFollow(_)
            | command_request::Command::HelperRelease(_),
        ) => {
            return helper_for_node(hub, node_id, req, open, answers);
        }
        // ADR-0019 Amendment A (t-601): a node asks for the releases of its own channel (`stable` or `preview`, never every channel). What
        // it gets is checked on the node again, under its own pin, before anything is used.
        Some(command_request::Command::ReleaseList(l)) => {
            let _ = answers.send(match release_list(hub, &l.channel, false) {
                Ok(ok) => v1::CommandResponse {
                    request_id: rid.clone(),
                    result: Some(command_response::Result::Ok(v1::CommandOk {
                        result: Some(ok),
                    })),
                },
                Err(e) => error_response(&rid, &e),
            });
            return;
        }
        // ADR-0019 Amendment A (t-601): a node fetches one binary of a kept release, on a stream of its link with credits; the answer
        // names the stream, and nothing is sent on it before the node's first credit.
        Some(command_request::Command::ReleaseFetch(f)) => {
            let _ = answers.send(match crate::releases::begin_fetch(hub, node_id, &f) {
                Ok(r) => v1::CommandResponse {
                    request_id: rid.clone(),
                    result: Some(command_response::Result::Ok(v1::CommandOk {
                        result: Some(command_ok::Result::ReleaseFetch(r)),
                    })),
                },
                Err(e) => error_response(&rid, &e),
            });
            return;
        }
        // ADR-0122: a node asks for the list (names, versions and scopes, never content) to see what changed, once both agreed on it.
        Some(command_request::Command::ShareItemList(_)) => {
            use agora_protocol::handshake::SHARE_ITEMS;
            if !hub
                .router()
                .nodes_with(SHARE_ITEMS)
                .iter()
                .any(|n| n == node_id)
            {
                return refuse(
                    Error::new(ErrorCode::ProtocolCapabilityMissing)
                        .with("capability", SHARE_ITEMS),
                );
            }
            let _ = answers.send(match crate::shares::Shares::new(hub.store()).list(false) {
                Ok(mut items) => {
                    // What other machines refused is the owner's to see, not another machine's.
                    for i in &mut items {
                        i.refused.clear();
                    }
                    v1::CommandResponse {
                        request_id: rid.clone(),
                        result: Some(command_response::Result::Ok(v1::CommandOk {
                            result: Some(command_ok::Result::ShareItemList(
                                v1::ShareItemListResult { items },
                            )),
                        })),
                    }
                }
                Err(e) => error_response(&rid, &e),
            });
            return;
        }
        // ADR-0122: a node fetches a shared item's newest signed word (it checks the signature itself), once both agreed on it.
        Some(command_request::Command::ShareItemGet(g)) => {
            use agora_protocol::handshake::SHARE_ITEMS;
            if !hub
                .router()
                .nodes_with(SHARE_ITEMS)
                .iter()
                .any(|n| n == node_id)
            {
                return refuse(
                    Error::new(ErrorCode::ProtocolCapabilityMissing)
                        .with("capability", SHARE_ITEMS),
                );
            }
            let _ = answers.send(
                match crate::shares::Shares::new(hub.store()).get(&g.name, &g.item_hash) {
                    Ok(signed) => v1::CommandResponse {
                        request_id: rid.clone(),
                        result: Some(command_response::Result::Ok(v1::CommandOk {
                            result: Some(command_ok::Result::ShareItemGet(
                                v1::ShareItemGetResult {
                                    signed: Some(signed),
                                },
                            )),
                        })),
                    },
                    Err(e) => error_response(&rid, &e),
                },
            );
            return;
        }
        _ => {
            return refuse(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "command"));
        }
    };
    let target = post
        .to
        .split_once('/')
        .filter(|(n, a)| !n.is_empty() && !a.is_empty() && !a.contains('/') && *n != node_id);
    let Some((target, agent)) = target else {
        return refuse(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "to"));
    };
    // ADR-0074: the hub forwards a post's own id and the message it answers as written, never longer than an id may be.
    for (field, value) in [
        ("message_id", &post.message_id),
        ("reply_to", &post.reply_to),
        ("reply_to_node", &post.reply_to_node),
    ] {
        if value.len() > agora_protocol::MAX_MESH_MESSAGE_ID_BYTES {
            return refuse(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field));
        }
    }
    if !hub.node_known(target) {
        return refuse(Error::new(ErrorCode::NodeUnknown).with("node_id", target));
    }
    // ADR-0175 decision 6 (t-6332 B3): a node's notice about its agent goes on only between two nodes that agreed on its capability,
    // in a notice's exact words and nothing else; otherwise it is refused, never passed on without its word, where it would be an
    // ordinary message (unread, a wake). A target not connected now is `node.offline`, so a waiting notice can be retried later.
    if !post.node_notice.is_empty() {
        let notices = if post.node_notice == "outcome" {
            agora_protocol::handshake::MESH_WAKE_NOTICE_V1
        } else {
            agora_protocol::handshake::MESH_NOTICE_V1
        };
        if !hub.router().has_capability(node_id, notices) {
            return refuse(
                Error::new(ErrorCode::ProtocolCapabilityMissing).with("capability", notices),
            );
        }
        let notice = agora_mesh::broker::WaitNotice::parse(&post.node_notice, &post.body);
        if notice.is_none()
            || !post.refs.is_empty()
            || !post.post_id.is_empty()
            || !post.from_person.is_empty()
            || !post.from_person_name.is_empty()
        {
            return refuse(
                Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "node_notice"),
            );
        }
        if !hub.router().is_connected(target) {
            return refuse(Error::new(ErrorCode::NodeOffline).with("node_id", target));
        }
        if !hub.router().has_capability(target, notices) {
            return refuse(
                Error::new(ErrorCode::ProtocolCapabilityMissing).with("capability", notices),
            );
        }
        // ADR-0190 Amendment E: a machine that does not know that a typed or prompted notice can begin a turn would refuse the words.
        let turn = agora_protocol::handshake::MESH_WAKE_TURN_V1;
        if notice.is_some_and(|n| n.of_the_runs_own_word())
            && [node_id, target]
                .iter()
                .any(|n| !hub.router().has_capability(n, turn))
        {
            return refuse(
                Error::new(ErrorCode::ProtocolCapabilityMissing).with("capability", turn),
            );
        }
    }
    if open.load(Ordering::Relaxed) >= MAX_NODE_POSTS {
        return refuse(
            Error::new(ErrorCode::NodeResourceLimit)
                .with("resource", "requests")
                .with("limit", MAX_NODE_POSTS as i64),
        );
    }
    let forwarded = v1::CommandRequest {
        request_id: String::new(),
        idempotency_key: String::new(),
        target_node: String::new(),
        command: Some(command_request::Command::MeshPost(v1::MeshPost {
            to: agent.to_string(),
            body: post.body.clone(),
            // The hub's word, not the node's: a node cannot speak for another node.
            origin: node_id.to_string(),
            from_agent: post.from_agent.clone(),
            refs: post.refs.clone(),
            message_id: post.message_id.clone(),
            reply_to: post.reply_to.clone(),
            reply_to_node: post.reply_to_node.clone(),
            // t-3741: a node cannot speak for a person: only the hub's own Team chat post sets these, never one it passes on.
            from_person: String::new(),
            from_person_name: String::new(),
            // ADR-0147 Amendment B: likewise only the hub's own channel fan-out sets a post id, never one it passes on.
            post_id: String::new(),
            // ADR-0175 decision 6 (t-6332 B3): a node's notice about its agent, checked above: both nodes agreed on its capability.
            node_notice: post.node_notice.clone(),
            // ADR-0192: only the hub's own broadcast fan-out marks a copy, never a post it passes on.
            broadcast: None,
        })),
    };
    let reply = match hub.router().send(target, forwarded) {
        Ok(r) => r,
        Err(e) => return refuse(e),
    };
    open.fetch_add(1, Ordering::Relaxed);
    let open = Arc::clone(open);
    let target = target.to_string();
    tokio::spawn(async move {
        let resp = match tokio::time::timeout(COMMAND_DEADLINE, reply).await {
            Ok(Ok(mut r)) => {
                r.request_id.clone_from(&rid);
                r
            }
            Ok(Err(_)) => error_response(
                &rid,
                &Error::new(ErrorCode::NodeOffline).with("node_id", target.as_str()),
            ),
            Err(_) => error_response(
                &rid,
                &Error::new(ErrorCode::NodeTimeout).with("node_id", target.as_str()),
            ),
        };
        open.fetch_sub(1, Ordering::Relaxed);
        let _ = answers.send(resp);
    });
}

/// ADR-0119 decision 2 and Amendment A: carries a node's helper request to another machine and its answer back. The hub writes
/// `origin`, the chain's root and `from_node` from its own records, and takes the greater of its recorded depth and the asking
/// node's floor. The target decides from its own policy.
pub(super) fn helper_for_node(
    hub: &Arc<Hub>,
    node_id: &str,
    req: v1::CommandRequest,
    open: &Arc<std::sync::atomic::AtomicUsize>,
    answers: tokio::sync::mpsc::UnboundedSender<v1::CommandResponse>,
) {
    use agora_protocol::handshake::MESH_SPAWN_REMOTE;
    use std::sync::atomic::Ordering;
    let rid = req.request_id.clone();
    let refuse = |e: Error| {
        let _ = answers.send(error_response(&rid, &e));
    };
    let missing =
        || Error::new(ErrorCode::ProtocolCapabilityMissing).with("capability", MESH_SPAWN_REMOTE);
    let agreed = hub.router().nodes_with(MESH_SPAWN_REMOTE);
    if !agreed.iter().any(|n| n == node_id) {
        return refuse(missing());
    }
    if !crate::users::remote_helpers_allowed(hub.store()) {
        return refuse(Error::new(ErrorCode::MeshRemoteHelpersOff));
    }
    let audit = |action: &str, target: &str, outcome: &str| {
        if crate::audit::Audit::new(hub.store())
            .record(now_ms(), node_id, action, target, outcome)
            .is_err()
        {
            hub.note_lost_audit(action, "row_missing");
        }
    };
    let mut start_of: Option<Vec<u8>> = None;
    let (target, command) = match req.command {
        Some(command_request::Command::HelperStart(mut h)) => {
            let target = h.target_node.clone();
            if target.is_empty() || target == node_id {
                return refuse(
                    Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "target_node"),
                );
            }
            h.origin = node_id.to_string();
            let parent = hub.helper_notice_parent(node_id, &h.from_agent, &h.from_run_id);
            // ADR-0170 (t-5861 step 3): the asker's project is the hub's word, from its own record of the asking agent's running run
            // (a start grant on the target is for that project); an asker it does not know as running names none.
            h.from_project_id = parent
                .as_ref()
                .map(|p| p.project_id.clone())
                .unwrap_or_default();
            let mut chain = hub
                .helpers()
                .chain_of(node_id, &h.from_agent, &h.from_run_id);
            chain.depth = chain.depth.max(h.depth);
            h.depth = chain.depth;
            h.root_node.clone_from(&chain.root_node);
            h.root_agent.clone_from(&chain.root_agent);
            h.root_run_id.clone_from(&chain.root_run);
            if let Err(_refused) = hub.helpers().carry(
                node_id,
                &h.from_agent,
                &target,
                &h.start_id,
                (chain, parent),
                now_ms(),
            ) {
                audit("agent.start.remote.asked", &target, "rate_limited");
                return refuse(Error::new(ErrorCode::MeshRateLimited));
            }
            audit("agent.start.remote.asked", &target, "carried");
            start_of = Some(h.start_id.clone());
            (target, command_request::Command::HelperStart(h))
        }
        Some(command_request::Command::HelperStartResult(mut r)) => {
            r.from_node = node_id.to_string();
            // Only the result of a start this hub carried to this machine goes on; anything else is dropped (and audited).
            // The destination is the machine that asked, as the hub recorded it: a result for any other is dropped.
            if !hub.helpers().awaits(node_id, &r.to_node, &r.start_id) {
                audit("agent.start.remote.result", &r.to_node, "dropped");
                let _ = answers.send(v1::CommandResponse {
                    request_id: rid.clone(),
                    result: Some(command_response::Result::Ok(v1::CommandOk {
                        result: Some(command_ok::Result::Empty(v1::Empty {})),
                    })),
                });
                return;
            }
            let agent = if r.error.is_none() {
                r.agent_id.as_str()
            } else {
                ""
            };
            let verified = hub
                .helpers()
                .result(node_id, &r.to_node, &r.start_id, agent, now_ms());
            hub.remember_task_notice_parent(verified);
            audit(
                "agent.start.remote.result",
                &r.to_node,
                if r.error.is_some() {
                    "refused"
                } else {
                    "started"
                },
            );
            (
                r.to_node.clone(),
                command_request::Command::HelperStartResult(r),
            )
        }
        Some(command_request::Command::HelperFollow(mut f)) => {
            f.origin = node_id.to_string();
            (
                req.target_node.clone(),
                command_request::Command::HelperFollow(f),
            )
        }
        Some(command_request::Command::HelperRelease(mut r)) => {
            r.origin = node_id.to_string();
            audit("agent.start.remote.released", &req.target_node, "carried");
            (
                req.target_node.clone(),
                command_request::Command::HelperRelease(r),
            )
        }
        _ => return refuse(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "command")),
    };
    // A carried start that never reaches its target: its first answer is in and nothing waits for its result.
    let first_answer = |hub: &Hub| {
        if let Some(start_id) = &start_of {
            hub.helpers().abandon(node_id, &target, start_id);
        }
    };
    if target.is_empty() || target == node_id {
        first_answer(hub);
        return refuse(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "target_node"));
    }
    if !hub.node_known(&target) {
        first_answer(hub);
        return refuse(Error::new(ErrorCode::NodeUnknown).with("node_id", target.as_str()));
    }
    if !agreed.contains(&target) {
        first_answer(hub);
        return refuse(missing());
    }
    if open.load(Ordering::Relaxed) >= MAX_NODE_POSTS {
        first_answer(hub);
        return refuse(
            Error::new(ErrorCode::NodeResourceLimit)
                .with("resource", "requests")
                .with("limit", MAX_NODE_POSTS as i64),
        );
    }
    let forwarded = v1::CommandRequest {
        request_id: String::new(),
        idempotency_key: String::new(),
        target_node: String::new(),
        command: Some(command),
    };
    // ADR-0115: the target reads a project in its own spelling (a carried start's asker's project, ADR-0170).
    let forwarded = hub.spelled_for(&target, forwarded);
    let reply = match hub.router().send(&target, forwarded) {
        Ok(r) => r,
        Err(e) => {
            first_answer(hub);
            return refuse(e);
        }
    };
    open.fetch_add(1, Ordering::Relaxed);
    let open = Arc::clone(open);
    let hub = Arc::clone(hub);
    let asker = node_id.to_string();
    let carried_start = start_of.is_some();
    tokio::spawn(async move {
        let resp = match tokio::time::timeout(COMMAND_DEADLINE, reply).await {
            Ok(Ok(mut r)) => {
                r.request_id.clone_from(&rid);
                r
            }
            Ok(Err(_)) => error_response(
                &rid,
                &Error::new(ErrorCode::NodeOffline).with("node_id", target.as_str()),
            ),
            Err(_) => error_response(
                &rid,
                &Error::new(ErrorCode::NodeTimeout).with("node_id", target.as_str()),
            ),
        };
        if carried_start {
            hub.helpers().first_answer(&asker);
        }
        open.fetch_sub(1, Ordering::Relaxed);
        let _ = answers.send(resp);
    });
}

/// ADR-0125 Amendment A: bounded reconciliation of node-local Review boards.
pub(super) async fn promote_local_boards(hub: &Arc<Hub>) {
    let mut tick = tokio::time::interval(Duration::from_secs(5));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut in_flight = std::collections::BTreeSet::new();
    let mut workers = tokio::task::JoinSet::new();
    loop {
        tokio::select! {
            _ = tick.tick() => {
                for pair in hub.local_promotion_candidates() {
                    if in_flight.len() == 8 { break; }
                    if !in_flight.insert(pair.clone()) { continue; }
                    let hub = hub.clone();
                    workers.spawn(async move {
                        let (source, project) = &pair;
                        if let Err(error) = promote_one(&hub, source, project).await {
                            crate::log_line!("board promotion: {error}");
                        }
                        pair
                    });
                }
            }
            finished = workers.join_next(), if !workers.is_empty() => {
                if let Some(Ok(pair)) = finished {
                    in_flight.remove(&pair);
                }
            }
        }
    }
}

async fn promote_one(hub: &Hub, source: &str, project: &str) -> Result<(), StoreError> {
    use command_request::Command::{BoardJoinCommit, BoardJoinV2};
    let ask = |command| async move {
        let answer = hub
            .router()
            .send(
                source,
                v1::CommandRequest {
                    command: Some(command),
                    ..Default::default()
                },
            )
            .ok()?;
        tokio::time::timeout(Duration::from_secs(10), answer)
            .await
            .ok()?
            .ok()
    };
    let Some(plan) = hub.begin_local_promotion(source, project, now_ms())? else {
        return Ok(());
    };
    let commit = match plan {
        Ok(prepare) => {
            let Some(v1::CommandResponse {
                result:
                    Some(command_response::Result::Ok(v1::CommandOk {
                        result: Some(v1::command_ok::Result::BoardJoinV2(snapshot)),
                    })),
                ..
            }) = ask(BoardJoinV2(prepare)).await
            else {
                return Ok(());
            };
            hub.record_local_promotion(source, project, &snapshot, now_ms())?
        }
        Err(outcome) => outcome,
    };
    if hub.superseded().is_none() {
        let _ = ask(BoardJoinCommit(commit)).await;
    }
    Ok(())
}

/// ADR-0039 amendment B: asks `node` to hand over its local work for `project`, which just became shared, and puts the answer on
/// the board whenever it comes: the node let the work go when it answered, so a late answer is still applied (only the hold on
/// grants ends after `JOIN_WAIT_MS`). A node that is gone or too old to know `BoardJoin` is simply not waited for.
pub(super) fn ask_board_join(hub: &Arc<Hub>, node: String, project: String) {
    if !hub.reserve_legacy_join(&node, &project, now_ms()) {
        return;
    }
    let req = v1::CommandRequest {
        request_id: String::new(),
        idempotency_key: String::new(),
        target_node: String::new(),
        command: Some(command_request::Command::BoardJoin(v1::BoardJoin {
            project_id: project.clone(),
        })),
    };
    // ADR-0115: an older node hands over the work it holds under its own spelling of the project.
    let req = hub.spelled_for(&node, req);
    // Capture the offer on the exact link that takes the ask. It may close or
    // reconnect before the answer is handled.
    let (reply, repeat) = match hub.router().send_with_capability(
        &node,
        req,
        agora_protocol::handshake::BOARD_JOIN_REPEAT_V1,
    ) {
        Ok(r) => r,
        Err(_) => {
            hub.cancel_legacy_join(&node, &project);
            return;
        }
    };
    let hub = Arc::clone(hub);
    tokio::spawn(async move {
        // No deadline: the reply ends when the node answers or its connection goes (the router drops the sender).
        match reply.await {
            Ok(v1::CommandResponse {
                result:
                    Some(command_response::Result::Ok(v1::CommandOk {
                        result: Some(v1::command_ok::Result::BoardJoin(work)),
                    })),
                ..
            }) => {
                for n in hub.board_joined(&node, &project, &work, Some(repeat), now_ms()) {
                    board_notice(&hub, &n);
                }
            }
            _ => hub.cancel_legacy_join(&node, &project),
        }
    });
}

/// ADR-0108: passes the person's forgets of `agents` (the node's own ids) on to `node`, one after another in one task, each after the
/// node answered the one before: the node's queue is never filled with them. An answer that says the node decided settles that
/// forget (`ok`: removed or unknown; `agent.running`; refused by its grants or policy; an invalid id). Amendment A: one that says it
/// could not decide now ([`forget_failed_for_now`]) keeps it, counted, for the node's next connection (dropped at the bound,
/// `forgets::MAX_TRANSIENT`); after a stopping node's `node.offline` the rest wait for that connection too. A node that is not
/// connected, does not offer `agent.forget.local`, or whose connection ends first is sent the rest when it next connects. Each answer
/// is audited under the hub's own id with its code as the outcome, and the agent and its project in their own columns.
pub(super) fn give_forgets(hub: &Hub, node: &str, mut agents: Vec<String>) {
    agents.retain(|a| !a.is_empty());
    if agents.is_empty() || !hub.router().is_connected(node) {
        return;
    }
    let (router, forgets, store, audit_loss) = (
        Arc::clone(hub.router()),
        Arc::clone(hub.forgets()),
        hub.shared_store(),
        hub.audit_loss(),
    );
    let node = node.to_string();
    // Each agent with its project, for its audit row (read now: the task does not hold the hub).
    let agents: Vec<(String, String)> = agents
        .into_iter()
        .map(|a| {
            let project = hub.agent_project(&node, &a);
            (a, project)
        })
        .collect();
    tokio::spawn(async move {
        for (agent, project) in agents {
            let req = v1::CommandRequest {
                request_id: String::new(),
                idempotency_key: String::new(),
                target_node: String::new(),
                command: Some(command_request::Command::AgentForget(v1::AgentForget {
                    agent_id: agent.clone(),
                })),
            };
            let Ok(reply) = router.send(&node, req) else {
                return;
            };
            // No deadline: the reply ends when the node answers or its connection goes (the router drops the sender).
            let Ok(resp) = reply.await else {
                return;
            };
            let outcome = match &resp.result {
                Some(command_response::Result::Err(e)) => e.code.clone(),
                _ => "ok".to_string(),
            };
            let passing = forget_failed_for_now(&outcome);
            if passing {
                let _ = forgets.failed_for_now(&node, &agent);
            } else {
                let _ = forgets.answered(&node, &agent);
            }
            // The outcome column holds the code alone; the agent and its project have columns of their own.
            if crate::audit::Audit::new(&store)
                .record_target(
                    "",
                    now_ms(),
                    crate::ca::RESERVED_HUB_ID,
                    "agent.forget.local",
                    &outcome,
                    &crate::audit::Target::of_agent(&node, &agent, &project),
                )
                .is_err()
            {
                audit_loss.note("agent.forget.local", "row_missing");
            }
            // The node is stopping: it would answer the rest the same way.
            if outcome == ErrorCode::NodeOffline.as_str() {
                return;
            }
        }
    });
}

/// ADR-0108 amendment A: the codes a node answers a forget with when it could not decide now: it is stopping (`node.offline`), the
/// removal or the uplink's own wait ran out (`node.timeout`), or something failed (`internal`). Every other answer is a decision.
pub(super) fn forget_failed_for_now(code: &str) -> bool {
    [
        ErrorCode::NodeOffline,
        ErrorCode::NodeTimeout,
        ErrorCode::Internal,
    ]
    .iter()
    .any(|c| c.as_str() == code)
}

/// Sends one board notice to its agent as a mesh message from the hub (best effort, like any mesh post).
pub(crate) fn board_notice(hub: &Hub, n: &crate::board::Notice) {
    let post = v1::CommandRequest {
        request_id: String::new(),
        idempotency_key: String::new(),
        target_node: String::new(),
        command: Some(command_request::Command::MeshPost(v1::MeshPost {
            to: n.to_agent.clone(),
            body: n.body.clone(),
            origin: crate::ca::RESERVED_HUB_ID.to_string(),
            from_agent: "board".to_string(),
            refs: Vec::new(),
            ..Default::default()
        })),
    };
    let _ = hub.router().send(&n.to_node, post);
}

/// ADR-0155 decision 6 (t-3156): tells agent `agent` on `node` that its role or binding on the hub's shared board changed. The node
/// files a `hub`/`team` post as the one fixed team notice, whatever its body says; an older node shows it as a plain message.
pub(crate) fn team_notice(hub: &Hub, node: &str, agent: &str) {
    let post = v1::CommandRequest {
        request_id: String::new(),
        idempotency_key: String::new(),
        target_node: String::new(),
        command: Some(command_request::Command::MeshPost(v1::MeshPost {
            to: agent.to_string(),
            body: agora_mesh::broker::team::TEAM_NOTICE.to_string(),
            origin: crate::ca::RESERVED_HUB_ID.to_string(),
            from_agent: "team".to_string(),
            refs: Vec::new(),
            ..Default::default()
        })),
    };
    let _ = hub.router().send(node, post);
}

/// A node's `BoardCall` (ADR-0039): the board decides, the answer goes back to the node. A handoff is also passed to the
/// receiving agent's node, as a mesh message from the giver, and the node's answer waits for that.
pub(super) fn board_for_node(
    hub: &Arc<Hub>,
    node_id: &str,
    rid: &str,
    call: &v1::BoardCall,
    open: &Arc<std::sync::atomic::AtomicUsize>,
    answers: tokio::sync::mpsc::UnboundedSender<v1::CommandResponse>,
    subtasks_agreed: bool,
) {
    use crate::board::Verdict;
    use std::sync::atomic::Ordering;
    // A handoff (and a leader's give, t-2128 S7c, or hand-on, t-3205 S11b) waits for the receiving node, so it counts against the same
    // cap as a mesh post.
    if (call.tool == "handoff"
        || call.tool == agora_mesh::mcp::TASK_GIVE_TOOL
        || call.tool == agora_mesh::mcp::TASK_TRANSFER_TOOL)
        && open.load(Ordering::Relaxed) >= MAX_NODE_POSTS
    {
        let e = Error::new(ErrorCode::NodeResourceLimit)
            .with("resource", "requests")
            .with("limit", MAX_NODE_POSTS as i64);
        let _ = answers.send(error_response(rid, &e));
        return;
    }
    let a = if call.tool == agora_mesh::mcp::SUBTASK_TOOL && !subtasks_agreed {
        crate::board::subtasks_unavailable(agora_core::fold_project_id(&call.project_id).as_ref())
    } else {
        hub.board_call(node_id, call, now_ms())
    };
    // ADR-0115 (#1150): what restoring the board owes agents (a task of an older board given a new id), whatever the call's answer.
    for n in &a.notices {
        board_notice(hub, n);
    }
    let ok = |shared: bool, result: String, is_error: bool| v1::CommandResponse {
        request_id: rid.to_string(),
        result: Some(command_response::Result::Ok(v1::CommandOk {
            result: Some(v1::command_ok::Result::BoardResult(v1::BoardResult {
                shared,
                result_json: result,
                is_error,
            })),
        })),
    };
    let (result, is_error) = match a.verdict {
        Verdict::NotShared => {
            let _ = answers.send(ok(false, String::new(), false));
            return;
        }
        Verdict::Invalid(e) => {
            let _ = answers.send(error_response(rid, &e));
            return;
        }
        Verdict::Done { result, is_error } => bounded_board_result(result.to_string(), is_error),
    };
    if let Some(f) = a.fanout {
        carry_channel_post(hub, f, ok(true, result, is_error), open, answers);
        return;
    }
    if let Some(give) = a.give {
        carry_leader_give(hub, rid, give, open, answers);
        return;
    }
    if let Some(pending) = a.transfer {
        carry_leader_transfer(hub, rid, *pending, open, answers);
        return;
    }
    let Some(handoff) = a.handoff else {
        let _ = answers.send(ok(true, result, is_error));
        return;
    };
    let h = &handoff;
    // The message for the receiver: sent like a node's own `MeshPost`, with `origin` from the hub.
    let forwarded = v1::CommandRequest {
        request_id: String::new(),
        idempotency_key: String::new(),
        target_node: String::new(),
        command: Some(command_request::Command::MeshPost(v1::MeshPost {
            to: h.to_agent.clone(),
            body: h.body.clone(),
            origin: h.from_node.clone(),
            from_agent: h.from_agent.clone(),
            refs: h.refs.clone(),
            ..Default::default()
        })),
    };
    let reply = match hub.router().send(&h.to_node, forwarded) {
        Ok(r) => r,
        Err(e) => {
            hub.board_revert(&handoff, now_ms());
            let _ = answers.send(error_response(rid, &e));
            return;
        }
    };
    open.fetch_add(1, Ordering::Relaxed);
    let (hub, open, rid) = (Arc::clone(hub), Arc::clone(open), rid.to_string());
    tokio::spawn(async move {
        // The board has accepted the handoff; whether the message arrived only changes what the giver is told.
        let refused = match tokio::time::timeout(COMMAND_DEADLINE, reply).await {
            Ok(Ok(v1::CommandResponse {
                result: Some(command_response::Result::Ok(_)),
                ..
            })) => None,
            Ok(Ok(v1::CommandResponse {
                result: Some(command_response::Result::Err(e)),
                ..
            })) => Some(refused_handoff(&handoff, e)),
            // Its link ended, or it did not answer in time.
            _ => Some(
                Error::new(ErrorCode::NodeOffline)
                    .with("node_id", handoff.to_node.as_str())
                    .to_info(),
            ),
        };
        open.fetch_sub(1, Ordering::Relaxed);
        if refused.is_some() {
            hub.board_revert(&handoff, now_ms());
        }
        let resp = match refused {
            None => v1::CommandResponse {
                request_id: rid,
                result: Some(command_response::Result::Ok(v1::CommandOk {
                    result: Some(v1::command_ok::Result::BoardResult(v1::BoardResult {
                        shared: true,
                        result_json: result,
                        is_error,
                    })),
                })),
            },
            Some(e) => v1::CommandResponse {
                request_id: rid,
                result: Some(command_response::Result::Err(e)),
            },
        };
        let _ = answers.send(resp);
    });
}

/// t-14036: a handoff the receiver's machine refused, as its giver is told it: the machine's own code, so a machine that is there is
/// never said to be offline. A receiver that is gone, or whose inbox is full, is named as the giver named it. The giver's node keeps the
/// codes its agent can act on.
fn refused_handoff(h: &crate::board::Handoff, e: v1::ErrorInfo) -> v1::ErrorInfo {
    let told = match ErrorCode::parse(&e.code) {
        ErrorCode::MeshRecipientUnknown | ErrorCode::AgentNotFound => {
            ErrorCode::MeshRecipientUnknown
        }
        ErrorCode::MeshInboxFull => ErrorCode::MeshInboxFull,
        _ => return e,
    };
    Error::new(told)
        .with("to", format!("{}/{}", h.to_node, h.to_agent).as_str())
        .to_info()
}

/// t-14036: how long a channel post waits for the machines' answers before its poster is told. A machine files a copy at once.
const CHANNEL_ANSWERS: std::time::Duration = std::time::Duration::from_secs(3);

/// t-14036: the most agents a channel post's answer names as not reached.
const CHANNEL_NAMES: usize = 100;

/// A `#channel` post's copies, one for each receiver, and the poster's tool result: `told` when no machine refused its copy, else also
/// which agents did not get it and why (`not_delivered`), so a post is never lost without a word (t-14036). A machine that has not
/// answered within [`CHANNEL_ANSWERS`] is not named: its copy may have arrived. With [`MAX_NODE_POSTS`] answers waited for, `told` is
/// answered at once.
fn carry_channel_post(
    hub: &Arc<Hub>,
    f: crate::board::Fanout,
    told: v1::CommandResponse,
    open: &Arc<std::sync::atomic::AtomicUsize>,
    answers: tokio::sync::mpsc::UnboundedSender<v1::CommandResponse>,
) {
    use std::sync::atomic::Ordering;
    let all = f.targets.len();
    let mut lost: Vec<(String, String)> = Vec::new();
    let mut waiting = Vec::new();
    for (to_node, to_agent) in f.targets {
        let name = format!("{to_node}/{to_agent}");
        let post = v1::CommandRequest {
            request_id: String::new(),
            idempotency_key: String::new(),
            target_node: String::new(),
            command: Some(command_request::Command::MeshPost(v1::MeshPost {
                to: to_agent,
                body: f.body.clone(),
                origin: f.from_node.clone(),
                from_agent: f.from_agent.clone(),
                refs: f.refs.clone(),
                // ADR-0147 Amendment B (t-3966): every copy carries the post's one id, so a window counts the post once.
                post_id: f.post_id.clone(),
                ..Default::default()
            })),
        };
        match hub.router().send(&to_node, post) {
            Ok(reply) => waiting.push((name, reply)),
            Err(e) => lost.push((name, e.code.as_str().to_string())),
        }
    }
    let answer = move |lost: Vec<(String, String)>| {
        if lost.is_empty() {
            return told;
        }
        let names: Vec<serde_json::Value> = lost
            .iter()
            .take(CHANNEL_NAMES)
            .map(|(agent, code)| serde_json::json!({"agent": agent, "code": code}))
            .collect();
        let (result_json, is_error) = bounded_board_result(
            agora_mesh::mcp::ok_tool_result(&serde_json::json!({
                "delivered_to": all.saturating_sub(lost.len()),
                "not_delivered": names,
            }))
            .to_string(),
            false,
        );
        v1::CommandResponse {
            request_id: told.request_id,
            result: Some(command_response::Result::Ok(v1::CommandOk {
                result: Some(v1::command_ok::Result::BoardResult(v1::BoardResult {
                    shared: true,
                    result_json,
                    is_error,
                })),
            })),
        }
    };
    if waiting.is_empty() || open.load(Ordering::Relaxed) >= MAX_NODE_POSTS {
        let _ = answers.send(answer(lost));
        return;
    }
    open.fetch_add(1, Ordering::Relaxed);
    let open = Arc::clone(open);
    tokio::spawn(async move {
        let until = tokio::time::Instant::now() + CHANNEL_ANSWERS;
        for (name, reply) in waiting {
            // Else filed, no answer yet, or the machine went away meanwhile: nothing certain to say.
            if let Ok(Ok(v1::CommandResponse {
                result: Some(command_response::Result::Err(e)),
                ..
            })) = tokio::time::timeout_at(until, reply).await
            {
                lost.push((name, e.code));
            }
        }
        open.fetch_sub(1, Ordering::Relaxed);
        lost.sort();
        let _ = answers.send(answer(lost));
    });
}

/// ADR-0155 slice 2 (t-2128 S7c): the leader's give the board decided on goes to the target's machine as a `TaskDispatch` with
/// `leader_give`, outside the hub's lock; that machine's answer becomes the leader's tool result: what a give on the leader's own
/// machine answers when it is done, its refusal as the tool's error (`approval.grant_required` from a machine that gates typing, or the
/// machine's own checks), and `node.offline` when it does not answer in time (the give may still have been made there). ADR-0155
/// Amendment B (t-10723): the target machine's own `approval.grant_required` is also said to the owner's windows
/// ([`Hub::note_refused_give`]), so the owner can allow typing there; nothing else is.
fn carry_leader_give(
    hub: &Arc<Hub>,
    rid: &str,
    give: crate::board::LeaderGive,
    open: &Arc<std::sync::atomic::AtomicUsize>,
    answers: tokio::sync::mpsc::UnboundedSender<v1::CommandResponse>,
) {
    use std::sync::atomic::Ordering;
    let rid = rid.to_string();
    let tool = move |result: serde_json::Value, is_error: bool| {
        let (result_json, is_error) = bounded_board_result(result.to_string(), is_error);
        v1::CommandResponse {
            request_id: rid.clone(),
            result: Some(command_response::Result::Ok(v1::CommandOk {
                result: Some(v1::command_ok::Result::BoardResult(v1::BoardResult {
                    shared: true,
                    result_json,
                    is_error,
                })),
            })),
        }
    };
    let (task, agent) = (
        give.dispatch.task_id.clone(),
        crate::projection::qualified(&give.to_node, &give.dispatch.agent_id),
    );
    // ADR-0155 Amendment B (t-10723): what a refusal that waits for the owner's grant names, written off the runtime before the leader
    // is answered (so the owner's windows have it by the time the leader says so).
    let refused = {
        let hub = Arc::clone(hub);
        let (project, task, agent) = (
            give.dispatch.project_id.clone(),
            give.dispatch.task_id.clone(),
            give.dispatch.agent_id.clone(),
        );
        move |node: String, code: String| {
            tokio::task::spawn_blocking(move || {
                hub.note_refused_give(&project, &task, &node, &agent, &code, now_ms())
            })
        }
    };
    // t-6239: the give's reference, settled as a person's dispatch's is: verified only by the target's done answer, dropped otherwise.
    let reference = give.dispatch.dispatch_ref.clone();
    let settle = {
        let hub = Arc::clone(hub);
        move |done: bool| {
            if !reference.is_empty() {
                hub.dispatch_answered(&reference, done);
            }
        }
    };
    let request = v1::CommandRequest {
        request_id: String::new(),
        idempotency_key: String::new(),
        target_node: give.to_node.clone(),
        command: Some(command_request::Command::TaskDispatch(give.dispatch)),
    };
    let reply = match hub.router().send(&give.to_node, request) {
        Ok(r) => r,
        Err(e) => {
            settle(false);
            let _ = answers.send(tool(agora_mesh::mcp::protocol_error_result(&e), true));
            return;
        }
    };
    open.fetch_add(1, Ordering::Relaxed);
    let (open, node) = (Arc::clone(open), give.to_node);
    tokio::spawn(async move {
        let answered = tokio::time::timeout(COMMAND_DEADLINE, reply).await;
        open.fetch_sub(1, Ordering::Relaxed);
        let resp = match answered {
            Ok(Ok(v1::CommandResponse {
                result: Some(command_response::Result::Ok(done)),
                ..
            })) => match done.result {
                Some(v1::command_ok::Result::TaskDispatch(r)) => {
                    settle(true);
                    tool(
                        agora_mesh::mcp::ok_tool_result(&serde_json::json!({
                            "task_id": task,
                            "agent": agent,
                            "queued": r.queued,
                            "queue_len": r.queue_len,
                        })),
                        false,
                    )
                }
                _ => {
                    // This error does not prove that nothing was given on the target machine.
                    settle(false);
                    tool(
                        agora_mesh::mcp::protocol_error_result(
                            &Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "result"),
                        ),
                        true,
                    )
                }
            },
            Ok(Ok(v1::CommandResponse {
                result: Some(command_response::Result::Err(info)),
                ..
            })) => {
                settle(false);
                if info.code == ErrorCode::ApprovalGrantRequired.as_str() {
                    let _ = refused(node.clone(), info.code.clone()).await;
                }
                tool(
                    agora_mesh::mcp::protocol_error_result(&error_of(&info)),
                    true,
                )
            }
            _ => {
                settle(false);
                tool(
                    agora_mesh::mcp::protocol_error_result(
                        &Error::new(ErrorCode::NodeOffline).with("node_id", node.as_str()),
                    ),
                    true,
                )
            }
        };
        let _ = answers.send(resp);
    });
}

/// ADR-0156 slice 3 (t-3205 S11b): the leader's hand-on the board decided on, run outside the hub's lock as the owner's transfer runs
/// ([`super::task_transfer::run`]: the probe, the reference, the replacing dispatch, the receipt), each command carrying
/// `TeamLeaderTransfer`; its result becomes the leader's tool result, as `task_transfer` answers on a node's own board, and a refusal
/// (the hub's, or the target machine's as it gave it) the tool's error.
fn carry_leader_transfer(
    hub: &Arc<Hub>,
    rid: &str,
    pending: crate::hub::task_transfer::Pending,
    open: &Arc<std::sync::atomic::AtomicUsize>,
    answers: tokio::sync::mpsc::UnboundedSender<v1::CommandResponse>,
) {
    use crate::hub::task_transfer::TransferActor;
    use std::sync::atomic::Ordering;
    let rid = rid.to_string();
    let tool = move |result: serde_json::Value, is_error: bool| {
        let (result_json, is_error) = bounded_board_result(result.to_string(), is_error);
        v1::CommandResponse {
            request_id: rid.clone(),
            result: Some(command_response::Result::Ok(v1::CommandOk {
                result: Some(v1::command_ok::Result::BoardResult(v1::BoardResult {
                    shared: true,
                    result_json,
                    is_error,
                })),
            })),
        }
    };
    let TransferActor::Leader(leader) = &pending.actor else {
        let _ = answers.send(tool(
            agora_mesh::mcp::protocol_error_result(
                &Error::new(ErrorCode::Internal).with("incident_id", "board.transfer_not_carried"),
            ),
            true,
        ));
        return;
    };
    let (task, to, id, from) = (
        pending.asked.task.clone(),
        leader.to.clone(),
        leader.transfer_id,
        pending.asked.revision,
    );
    open.fetch_add(1, Ordering::Relaxed);
    let (hub, open) = (Arc::clone(hub), Arc::clone(open));
    tokio::spawn(async move {
        let response = match hub.transfer_prepare(pending.actor, pending.asked, pending.checkpoint)
        {
            Ok(shared) => super::task_transfer::run(shared).await,
            Err(e) => error_response("", &e),
        };
        open.fetch_sub(1, Ordering::Relaxed);
        let resp = match response.result {
            Some(command_response::Result::Ok(v1::CommandOk {
                result: Some(v1::command_ok::Result::TaskTransfer(r)),
            })) => {
                let mut answer = crate::hub::leader_transfer_answer(
                    &task,
                    &to,
                    &id,
                    from,
                    r.claim_revision,
                    r.replayed,
                );
                if let Some(checkpoint) = &r.checkpoint {
                    answer["checkpoint"] = crate::hub::task_transfer::checkpoint_json(checkpoint);
                }
                tool(agora_mesh::mcp::ok_tool_result(&answer), false)
            }
            Some(command_response::Result::Err(info)) => tool(
                agora_mesh::mcp::protocol_error_result(&error_of(&info)),
                true,
            ),
            _ => tool(
                agora_mesh::mcp::protocol_error_result(
                    &Error::new(ErrorCode::Internal).with("incident_id", "transfer.answer"),
                ),
                true,
            ),
        };
        let _ = answers.send(resp);
    });
}

/// A machine's error as the hub relays it: its code and parameters, unchanged.
fn error_of(info: &v1::ErrorInfo) -> Error {
    use v1::param_value::Value;
    info.params.iter().fold(
        Error::new(ErrorCode::parse(&info.code)),
        |e, (k, v)| match &v.value {
            Some(Value::Str(s)) => e.with(k, s.as_str()),
            Some(Value::Int(i)) => e.with(k, *i),
            None => e,
        },
    )
}

/// The largest board tool result the hub sends a node (well inside one frame, `DEFAULT_MAX_PAYLOAD`, with room for the envelope).
pub(crate) const MAX_BOARD_RESULT: usize = agora_protocol::frame::DEFAULT_MAX_PAYLOAD - 64 * 1024;

/// A board tool result as it may be sent: one too big for a frame (a large board's whole `task_list`) becomes the tool error
/// `mesh.body_too_large` (`limit`), so the answer never ends the node's connection.
pub(super) fn bounded_board_result(result: String, is_error: bool) -> (String, bool) {
    if result.len() <= MAX_BOARD_RESULT {
        return (result, is_error);
    }
    let e = Error::new(ErrorCode::MeshBodyTooLarge).with("limit", MAX_BOARD_RESULT as i64);
    (agora_mesh::mcp::protocol_error_result(&e).to_string(), true)
}

/// ADR-0058: the snapshot fields that come from an agent's reported session (options, context, its own cost).
pub(super) fn session_snapshot(s: &crate::projection::SessionView) -> v1::AgentSnapshot {
    let o = s.options.clone().unwrap_or_default();
    v1::AgentSnapshot {
        modes: o.modes,
        models: o.models,
        current_mode: o.current_mode,
        current_model: o.current_model,
        context_tokens: s.context_tokens,
        context_window: s.context_window,
        cost_micros: s.cost_micros,
        currency: s.currency.clone(),
        // ADR-0123: the options with their current values, so a window that connects later has them.
        config: s
            .config
            .as_ref()
            .map(|c| {
                c.options
                    .iter()
                    .take(MAX_SNAPSHOT_CONFIG)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default(),
        ..v1::AgentSnapshot::default()
    }
}

/// ADR-0123: the most config options an agent's snapshot carries.
pub(super) const MAX_SNAPSHOT_CONFIG: usize = 16;

/// ADR-0123: a launch setting's value, empty when the agent was not started with it.
pub(super) fn launch_setting<'a>(a: &'a crate::projection::AgentView, id: &str) -> &'a str {
    a.launch_settings
        .iter()
        .find(|(i, _)| i == id)
        .map_or("", |(_, v)| v.as_str())
}

/// ADR-0123: the model the agent runs on, from the first that is known: its adapter's current model, the model it last reported with
/// its usage since its start, the launch setting `model` (Amendment A, t-12073: a switch made inside the session, Claude Code's
/// `/model`, shows once the agent reports it; the launch setting is the model until then).
pub(super) fn agent_model(a: &crate::projection::AgentView) -> String {
    let current = a
        .session
        .options
        .as_ref()
        .map_or("", |o| o.current_model.as_str());
    [current, a.model.as_str(), launch_setting(a, "model")]
        .into_iter()
        .find(|m| !m.is_empty())
        .unwrap_or_default()
        .to_string()
}

/// ADR-0123: the reasoning effort, from the adapter's THOUGHT_LEVEL option's current value, else the launch setting `effort`.
pub(super) fn agent_effort(a: &crate::projection::AgentView) -> String {
    let reported = a.session.config.as_ref().and_then(|c| {
        c.options
            .iter()
            .find(|o| o.category == v1::SessionConfigCategory::ThoughtLevel as i32)
            .map(|o| o.current.as_str())
    });
    reported
        .filter(|e| !e.is_empty())
        .unwrap_or_else(|| launch_setting(a, "effort"))
        .to_string()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod give_tests {
    use super::*;
    use crate::router::ToNode;
    use crate::store::SqliteStore;

    fn give() -> crate::board::LeaderGive {
        crate::board::LeaderGive {
            to_node: "n1".into(),
            dispatch: v1::TaskDispatch {
                project_id: "p".into(),
                task_id: "t-1".into(),
                agent_id: "b".into(),
                leader_give: Some(Box::new(v1::TeamLeaderGive {
                    team_version: 2,
                    from_run_id: vec![2; 16],
                    grant: Some(v1::TeamGrant::default()),
                })),
                ..Default::default()
            },
        }
    }

    /// The leader's tool result the hub answered: (is_error, the value inside).
    fn result(resp: v1::CommandResponse) -> (bool, serde_json::Value) {
        assert_eq!(resp.request_id, "r-1");
        match resp.result {
            Some(command_response::Result::Ok(v1::CommandOk {
                result: Some(v1::command_ok::Result::BoardResult(b)),
            })) => {
                assert!(b.shared);
                let tool: serde_json::Value = serde_json::from_str(&b.result_json).unwrap();
                let text = tool["content"][0]["text"].as_str().unwrap();
                (b.is_error, serde_json::from_str(text).unwrap())
            }
            other => panic!("{other:?}"),
        }
    }

    /// t-14036: a channel post says which agents did not get their copy, by name and with the machine's own code; with none refused it
    /// answers what it always did. A machine that says nothing is not waited for long and not named.
    #[tokio::test(start_paused = true)]
    async fn a_channel_post_names_the_agents_that_refused_their_copy() {
        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        let (_n1, mut to_n1) = hub.router().register_with_capabilities("n1", Vec::new());
        let (_n2, mut to_n2) = hub.router().register_with_capabilities("n2", Vec::new());
        let open = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let post = |targets: &[(&str, &str)]| crate::board::Fanout {
            from_node: "n3".into(),
            from_agent: "x".into(),
            targets: targets
                .iter()
                .map(|(n, a)| (n.to_string(), a.to_string()))
                .collect(),
            body: "[#project] hi".into(),
            refs: Vec::new(),
            post_id: "0".repeat(32),
        };
        let told = |n: usize| v1::CommandResponse {
            request_id: "r-1".into(),
            result: Some(command_response::Result::Ok(v1::CommandOk {
                result: Some(v1::command_ok::Result::BoardResult(v1::BoardResult {
                    shared: true,
                    result_json: agora_mesh::mcp::ok_tool_result(
                        &serde_json::json!({ "delivered_to": n }),
                    )
                    .to_string(),
                    is_error: false,
                })),
            })),
        };
        let full = Error::new(ErrorCode::MeshRateLimited).to_info();
        let done = v1::CommandOk { result: None };
        // (what n1's agent answers, what n2's does (`None`: nothing), what the poster is told)
        let cases = [
            (
                command_response::Result::Ok(done.clone()),
                Some(command_response::Result::Ok(done.clone())),
                serde_json::json!({"delivered_to": 2}),
            ),
            (
                command_response::Result::Err(full.clone()),
                Some(command_response::Result::Ok(done.clone())),
                serde_json::json!({"delivered_to": 1, "not_delivered": [{"agent": "n1/a", "code": "mesh.rate_limited"}]}),
            ),
            (
                command_response::Result::Err(full),
                None,
                serde_json::json!({"delivered_to": 1, "not_delivered": [{"agent": "n1/a", "code": "mesh.rate_limited"}]}),
            ),
        ];
        for (one, two, want) in cases {
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
            let from = tokio::time::Instant::now();
            carry_channel_post(&hub, post(&[("n1", "a"), ("n2", "b")]), told(2), &open, tx);
            assert_eq!(open.load(std::sync::atomic::Ordering::Relaxed), 1);
            let silent = two.is_none();
            let mut kept = Vec::new();
            for (link, what) in [(&mut to_n1, Some(one)), (&mut to_n2, two)] {
                let Some(ToNode::Command { request, reply, .. }) = link.recv().await else {
                    panic!("no copy")
                };
                match what {
                    Some(r) => {
                        let _ = reply.send(v1::CommandResponse {
                            request_id: request.request_id.clone(),
                            result: Some(r),
                        });
                    }
                    None => kept.push(reply),
                }
            }
            assert_eq!(result(rx.recv().await.unwrap()), (false, want));
            assert_eq!(from.elapsed() >= CHANNEL_ANSWERS, silent);
            assert_eq!(open.load(std::sync::atomic::Ordering::Relaxed), 0);
        }
        // A machine without a link is said at once, with nothing waited for.
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        carry_channel_post(&hub, post(&[("n9", "z")]), told(1), &open, tx);
        let (is_error, value) = result(rx.recv().await.unwrap());
        assert!(!is_error);
        assert_eq!(value["delivered_to"], 0);
        assert_eq!(value["not_delivered"][0]["agent"], "n9/z");
    }

    /// t-2128 S7c: the give goes to the target's machine as the `TaskDispatch` the board decided on, and that machine's answer becomes
    /// the leader's tool result: its done answer, its refusal with code and parameters unchanged (a code this hub does not know too), and
    /// `node.offline` when no answer comes; a machine the hub cannot reach is the tool's error at once. The open count goes back to 0.
    #[tokio::test]
    async fn a_carried_give_answers_with_what_the_target_machine_said() {
        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        // A machine that takes dispatches (the router sends `TaskDispatch` to no other).
        let (_link, mut to_n1) = hub
            .router()
            .register_with_capabilities("n1", vec!["task.dispatch".into()]);
        let within = std::time::Duration::from_secs(5);
        let open = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let cases: Vec<(Option<command_response::Result>, bool, serde_json::Value)> = vec![
            (
                Some(command_response::Result::Ok(v1::CommandOk {
                    result: Some(v1::command_ok::Result::TaskDispatch(
                        v1::TaskDispatchResult {
                            queued: true,
                            queue_len: 1,
                            prompt_sha256: String::new(),
                        },
                    )),
                })),
                false,
                serde_json::json!({"task_id": "t-1", "agent": "n1/b", "queued": true, "queue_len": 1}),
            ),
            (
                Some(command_response::Result::Err(
                    Error::new(ErrorCode::ApprovalGrantRequired)
                        .with("command", "task.dispatch")
                        .to_info(),
                )),
                true,
                serde_json::json!({"error": {"code": "approval.grant_required", "params": {"command": "task.dispatch"}}}),
            ),
            (
                Some(command_response::Result::Err(v1::ErrorInfo {
                    code: "team.some_later_code".into(),
                    params: Default::default(),
                })),
                true,
                serde_json::json!({"error": {"code": "team.some_later_code", "params": {}}}),
            ),
            (
                None,
                true,
                serde_json::json!({"error": {"code": "node.offline", "params": {"node_id": "n1"}}}),
            ),
        ];
        for (reply, is_error, expected) in cases {
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
            carry_leader_give(&hub, "r-1", give(), &open, tx);
            let Some(ToNode::Command {
                request,
                reply: back,
                ..
            }) = tokio::time::timeout(within, to_n1.recv())
                .await
                .expect("sent")
            else {
                panic!("nothing sent")
            };
            match &request.command {
                Some(command_request::Command::TaskDispatch(d)) => assert_eq!(*d, give().dispatch),
                other => panic!("{other:?}"),
            }
            assert_eq!(open.load(std::sync::atomic::Ordering::Relaxed), 1);
            match reply {
                Some(r) => {
                    let _ = back.send(v1::CommandResponse {
                        request_id: request.request_id.clone(),
                        result: Some(r),
                    });
                }
                None => drop(back), // the machine went away without an answer
            }
            let answer = tokio::time::timeout(within, rx.recv())
                .await
                .expect("answered");
            assert_eq!(result(answer.unwrap()), (is_error, expected));
            assert_eq!(open.load(std::sync::atomic::Ordering::Relaxed), 0);
        }
        // A machine the hub has no link to: the tool's error at once, nothing counted.
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut to_n9 = give();
        to_n9.to_node = "n9".into();
        carry_leader_give(&hub, "r-1", to_n9, &open, tx);
        let answer = tokio::time::timeout(within, rx.recv())
            .await
            .expect("answered");
        let (is_error, value) = result(answer.unwrap());
        assert!(is_error, "{value}");
        assert!(value["error"]["code"].is_string());
        assert_eq!(open.load(std::sync::atomic::Ordering::Relaxed), 0);
    }

    #[tokio::test]
    async fn a_carried_give_with_an_unexpected_ok_result_is_an_error() {
        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        let (_link, mut to_n1) = hub
            .router()
            .register_with_capabilities("n1", vec!["task.dispatch".into()]);
        let within = std::time::Duration::from_secs(5);
        let open = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        for unexpected in [None, Some(v1::command_ok::Result::Empty(v1::Empty {}))] {
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
            carry_leader_give(&hub, "r-1", give(), &open, tx);
            let Some(ToNode::Command {
                request,
                reply: back,
                ..
            }) = tokio::time::timeout(within, to_n1.recv())
                .await
                .expect("sent")
            else {
                panic!("nothing sent")
            };
            let _ = back.send(v1::CommandResponse {
                request_id: request.request_id.clone(),
                result: Some(command_response::Result::Ok(v1::CommandOk {
                    result: unexpected,
                })),
            });
            let answer = tokio::time::timeout(within, rx.recv())
                .await
                .expect("answered");
            let (is_error, value) = result(answer.unwrap());
            assert!(is_error, "unexpected ok must not report success: {value}");
            assert_eq!(value["error"]["code"], "protocol.invalid_message");
            assert_eq!(value["error"]["params"]["field"], "result");
            assert_eq!(open.load(std::sync::atomic::Ordering::Relaxed), 0);
        }
    }
}
