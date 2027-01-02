//! Replies to the board, take-next, status, list and machines tools, from this node or the hub.

use super::*;

/// This tool requires the hub's verified source and the node's live run. It has no local fallback.
pub(super) fn github_report_reply(
    conn: &McpConnection,
    line: &str,
    mesh: &Mutex<Mesh>,
    remote: &RemoteSlot,
    runs: &TakeNext,
    connection_run: Option<[u8; 16]>,
) -> Option<Message> {
    if !conn.initialized() {
        return None;
    }
    let Ok(Message::Request { id, method, params }) = agora_protocol::jsonrpc::parse_line(line)
    else {
        return None;
    };
    if method != "tools/call"
        || params["name"].as_str() != Some(agora_mesh::mcp::GITHUB_REPORT_TOOL)
    {
        return None;
    }
    let (project, local_review) = {
        let mesh = mesh.lock().unwrap_or_else(|e| e.into_inner());
        let project = &mesh.agent_info(conn.agent())?.project;
        (project.clone(), mesh.durable_board(project))
    };
    let unavailable = || {
        tool_reply(
            &id,
            agora_mesh::mcp::protocol_error_result(
                &agora_protocol::Error::new(agora_protocol::ErrorCode::BoardUnavailable)
                    .with("project_id", project.as_str()),
            ),
        )
    };
    if local_review {
        return Some(unavailable());
    }
    let remote = remote.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let (Some(run), Some(link)) = (connection_run, remote) else {
        return Some(unavailable());
    };
    if runs.github_reporting_run(conn.agent()) != Ok(run) {
        return Some(unavailable());
    }
    let (tx, rx) = std::sync::mpsc::channel();
    link.report_github(
        conn.agent().as_str(),
        &project,
        &params["arguments"].to_string(),
        run,
        Box::new(move |result| {
            let _ = tx.send(result);
        }),
    );
    Some(match rx.recv_timeout(BOARD_WAIT) {
        Ok(Ok(reply)) if reply.shared => serde_json::from_str(&reply.result_json)
            .map(|result| tool_reply(&id, result))
            .unwrap_or_else(|_| unavailable()),
        _ => unavailable(),
    })
}

/// Whether `line` is a `tools/list` request (a cheap look first: most lines are not).
pub(super) fn tools_list(line: &str) -> bool {
    line.contains("tools/list")
        && matches!(
            agora_protocol::jsonrpc::parse_line(line),
            Ok(Message::Request { method, .. }) if method == "tools/list"
        )
}

/// t-6321: whether `line` is a `tools/call` of a team tool (`team_status`, `team_role`), a cheap look first. Such a call asks the
/// hub's board as a `tools/list` does when the node does not know yet whether it answers them, so an agent whose client listed its
/// tools before the node's link was up (or before it came back) still reaches its project's team.
pub(super) fn team_tool_call(line: &str) -> bool {
    (line.contains(agora_mesh::mcp::TEAM_STATUS_TOOL)
        || line.contains(agora_mesh::mcp::TEAM_ROLE_TOOL))
        && matches!(
            agora_protocol::jsonrpc::parse_line(line),
            Ok(Message::Request { method, params, .. }) if method == "tools/call"
                && params.get("name").and_then(Value::as_str).is_some_and(|n| {
                    n == agora_mesh::mcp::TEAM_STATUS_TOOL || n == agora_mesh::mcp::TEAM_ROLE_TOOL
                })
        )
}

/// ADR-0155 (t-3069): the hub's board, asked before a `tools/list` with its own read-only `team_status`: whether `project` is shared
/// (kept as a board call's answer is), and whether this hub answers the team tools at all (`team_hub`: an older hub that agreed
/// `team.v1` refuses the tool with `protocol.invalid_message`, and is not asked again on this link). A project the node knows is not
/// shared, from an answer younger than [`LOCAL_FOR`], is not asked about. `None`: no link, or no answer within [`STATUS_WAIT`].
pub(super) fn shared_for_list(
    conn: &McpConnection,
    project: &str,
    remote: &RemoteSlot,
    shares: &Shares,
    team_hub: &std::sync::atomic::AtomicU8,
) -> Option<bool> {
    let known_shared =
        shares.is_promoted(project) || matches!(shares.get(project), Some((true, _)));
    if !known_shared && matches!(shares.get(project), Some((false, at)) if at.elapsed() < LOCAL_FOR)
    {
        return Some(false);
    }
    let link = remote.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
    let (tx, rx) = std::sync::mpsc::channel();
    let asked = Instant::now();
    link.board(
        conn.agent().as_str(),
        project,
        agora_mesh::mcp::TEAM_STATUS_TOOL,
        "{}",
        Box::new(move |r| {
            let _ = tx.send(r);
        }),
    );
    let answers = |on: bool| {
        let _ = team_hub.compare_exchange(
            HUB_TEAM_UNKNOWN,
            if on { HUB_TEAM_ON } else { HUB_TEAM_LACKS },
            Ordering::AcqRel,
            Ordering::Acquire,
        );
    };
    match rx.recv_timeout(STATUS_WAIT) {
        Ok(Ok(r)) if r.shared => {
            answers(true);
            shares.set(project, true);
            Some(true)
        }
        Ok(Ok(_)) => {
            answers(true);
            shares.set_not_shared_since(project, asked);
            Some(false)
        }
        Ok(Err(e)) if e.code() == "protocol.invalid_message" => {
            answers(false);
            Some(false)
        }
        _ => None,
    }
}

/// t-6599: a call to one of the board tools or the team tools of an agent whose project's durable board did not open at startup
/// ([`local_board::AsideNotKept`]) is refused with `board.unavailable`: that board's store stays as it was until a start that can open
/// it, and an empty board in memory would answer with tasks the next start does not have.
pub(super) fn refused_board_reply(
    conn: &McpConnection,
    line: &str,
    mesh: &Mutex<Mesh>,
    refused: &Mutex<std::collections::BTreeSet<String>>,
) -> Option<Message> {
    if !conn.initialized() || refused.lock().unwrap_or_else(|e| e.into_inner()).is_empty() {
        return None;
    }
    let Ok(Message::Request { id, method, params }) = agora_protocol::jsonrpc::parse_line(line)
    else {
        return None;
    };
    let name = params.get("name").and_then(Value::as_str)?;
    let board_tool = BOARD_TOOLS.contains(&name)
        || matches!(
            name,
            agora_mesh::mcp::TEAM_STATUS_TOOL | agora_mesh::mcp::TEAM_ROLE_TOOL
        );
    if method != "tools/call" || !board_tool {
        return None;
    }
    let project = mesh
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .agent_info(conn.agent())?
        .project
        .clone();
    if !refused
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .contains(&project)
    {
        return None;
    }
    Some(tool_reply(
        &id,
        agora_mesh::mcp::protocol_error_result(&board_unavailable(&project)),
    ))
}

/// A call to one of the board tools: on a shared project the hub's board answers; `None` means "use the local broker". The team
/// tools are never the hub's here: [`board_reply_with_team`] is.
#[cfg(test)]
pub(super) fn board_reply(
    conn: &McpConnection,
    line: &str,
    mesh: &Arc<Mutex<Mesh>>,
    remote: &RemoteSlot,
    shares: &Shares,
    renewals: &LeaseRenewals,
) -> Option<Message> {
    let off = std::sync::atomic::AtomicU8::new(HUB_TEAM_OFF);
    board_reply_with_team(conn, line, mesh, remote, shares, renewals, &off)
}

/// How the hub's board answered a call [`board_reply_seen`] sent it (ADR-0169 Amendment K: a report's note stays only where the board
/// took it or did not answer).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum BoardAnswer {
    /// The call was not sent to the hub's board.
    #[default]
    NotAsked,
    /// The board answered for a shared project: `refused` when its answer is a tool error.
    Answered { refused: bool },
    /// The hub refused the call itself.
    Refused,
    /// The hub said the project is not shared: the node's own broker has it.
    NotShared,
    /// No answer came (the link was down, or the wait ran out).
    NoAnswer,
}

/// [`board_reply`], with ADR-0155's team tools of a shared project going to the hub's board while `team_hub` says it answers them
/// (t-3069). The endpoint asks [`board_reply_seen`], which also says how the board answered.
#[cfg(test)]
pub(super) fn board_reply_with_team(
    conn: &McpConnection,
    line: &str,
    mesh: &Arc<Mutex<Mesh>>,
    remote: &RemoteSlot,
    shares: &Shares,
    renewals: &LeaseRenewals,
    team_hub: &std::sync::atomic::AtomicU8,
) -> Option<Message> {
    board_reply_seen(conn, line, mesh, remote, shares, renewals, team_hub, None)
}

/// [`board_reply_with_team`], saying in `seen` how the hub's board answered.
#[allow(clippy::too_many_arguments)]
pub(super) fn board_reply_seen(
    conn: &McpConnection,
    line: &str,
    mesh: &Arc<Mutex<Mesh>>,
    remote: &RemoteSlot,
    shares: &Shares,
    renewals: &LeaseRenewals,
    team_hub: &std::sync::atomic::AtomicU8,
    seen: Option<&std::cell::Cell<BoardAnswer>>,
) -> Option<Message> {
    board_reply_with(
        conn, line, mesh, remote, shares, renewals, team_hub, seen, false,
    )
}

/// [`board_reply_seen`] bypassing the `LOCAL_FOR` negative cache and returning the hub's refusal
/// or `board.unavailable` instead of `None` (t-19503 part 2).
#[allow(clippy::too_many_arguments)]
pub(super) fn board_reply_fresh(
    conn: &McpConnection,
    line: &str,
    mesh: &Arc<Mutex<Mesh>>,
    remote: &RemoteSlot,
    shares: &Shares,
    renewals: &LeaseRenewals,
    team_hub: &std::sync::atomic::AtomicU8,
    seen: Option<&std::cell::Cell<BoardAnswer>>,
) -> Option<Message> {
    board_reply_with(
        conn, line, mesh, remote, shares, renewals, team_hub, seen, true,
    )
}

/// Whether `line` is one of the agent's task actions that should re-ask the hub once on a local
/// `task.not_found` (never `task_list`).
pub(super) fn is_task_action(line: &str) -> bool {
    matches!(
        agora_protocol::jsonrpc::parse_line(line),
        Ok(Message::Request { method, params, .. })
            if method == "tools/call"
                && matches!(
                    params.get("name").and_then(Value::as_str),
                    Some("task_claim" | "task_complete" | agora_mesh::mcp::TASK_RELEASE_TOOL)
                )
    )
}

/// Whether `msg` is a tool error whose code is `task.not_found`.
pub(super) fn is_task_not_found(msg: &Message) -> bool {
    let Message::Response { result, .. } = msg else {
        return false;
    };
    result["isError"] == true
        && agora_mesh::mcp::tool_result_value(result)
            .is_some_and(|v| v["error"]["code"] == agora_protocol::ErrorCode::TaskNotFound.as_str())
}

#[allow(clippy::too_many_arguments)]
fn board_reply_with(
    conn: &McpConnection,
    line: &str,
    mesh: &Arc<Mutex<Mesh>>,
    remote: &RemoteSlot,
    shares: &Shares,
    renewals: &LeaseRenewals,
    team_hub: &std::sync::atomic::AtomicU8,
    seen: Option<&std::cell::Cell<BoardAnswer>>,
    fresh: bool,
) -> Option<Message> {
    if let Some(seen) = seen {
        seen.set(BoardAnswer::NotAsked);
    }
    if !conn.initialized() {
        return None;
    }
    let Ok(Message::Request { id, method, params }) = agora_protocol::jsonrpc::parse_line(line)
    else {
        return None;
    };
    let name = params.get("name").and_then(Value::as_str)?;
    let args = params.get("arguments").cloned().unwrap_or(json!({}));
    if !args.is_object() {
        return None;
    }
    // A message to a `#channel` of a shared project goes to every agent of the project, so it is the board's too.
    let channel = name == "send_message"
        && args
            .get("to")
            .and_then(Value::as_str)
            .is_some_and(|t| t.starts_with('#'));
    // ADR-0155 (t-3069): the team tools of a project the node knows to be shared are the hub's board's (it writes the team); any
    // other project's are the broker's (the node's own team, or none).
    let team_tool = matches!(
        name,
        agora_mesh::mcp::TEAM_STATUS_TOOL | agora_mesh::mcp::TEAM_ROLE_TOOL
    );
    if method != "tools/call" || !(channel || team_tool || BOARD_TOOLS.contains(&name)) {
        return None;
    }
    let (project, limits) = {
        let m = mesh.lock().unwrap_or_else(|e| e.into_inner());
        let project = &m.agent_info(conn.agent())?.project;
        if m.durable_board(project) {
            return None;
        }
        (project.clone(), m.limits())
    };
    let known = shares.get(&project);
    if team_tool
        && (team_hub.load(Ordering::Acquire) != HUB_TEAM_ON
            || !shares.is_promoted(&project) && !matches!(known, Some((true, _))))
    {
        return None;
    }
    let subtask = name == SUBTASK_TOOL;
    let give_back = name == agora_mesh::mcp::TASK_RELEASE_TOOL;
    if matches!(name, "task_create" | SUBTASK_TOOL) {
        use agora_protocol::{Error, ErrorCode};
        if let Some((_, cap)) = [
            ("title", limits.max_title_bytes),
            ("detail", limits.max_body_bytes),
        ]
        .into_iter()
        .find(|(key, cap)| args[*key].as_str().is_some_and(|text| text.len() > *cap))
        {
            return Some(tool_reply(
                &id,
                agora_mesh::mcp::protocol_error_result(
                    &Error::new(ErrorCode::MeshBodyTooLarge).with("limit", cap as i64),
                ),
            ));
        }
        if let Err(error) = agora_mesh::mcp::agent_task_metadata(&args) {
            return Some(tool_reply(
                &id,
                agora_mesh::mcp::protocol_error_result(&error),
            ));
        }
    }
    if give_back {
        use agora_protocol::{Error, ErrorCode};
        let field = if args["task_id"].as_str().is_none_or(|task| {
            task.strip_prefix("t-").is_none_or(|number| {
                number.is_empty()
                    || number.len() > 20
                    || !number.bytes().all(|b| b.is_ascii_digit())
            })
        }) {
            Some("task_id")
        } else if args["reason"].as_str().is_none_or(|reason| {
            reason.trim().is_empty() || reason.len() > agora_mesh::mcp::TASK_RELEASE_REASON_BYTES
        }) {
            Some("reason")
        } else {
            None
        };
        if let Some(field) = field {
            return Some(tool_reply(
                &id,
                agora_mesh::mcp::protocol_error_result(
                    &Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field),
                ),
            ));
        }
    }
    let subtasks_unavailable = || {
        tool_reply(
            &id,
            agora_mesh::mcp::protocol_error_result(
                &agora_protocol::Error::new(agora_protocol::ErrorCode::BoardSubtasksUnavailable)
                    .with("project_id", project.as_str()),
            ),
        )
    };
    if subtask && !conn.subtasks_offered() {
        return Some(subtasks_unavailable());
    }
    // The calls that carry a message: malformed arguments go to the broker, which answers -32602, as for a local call; nothing
    // goes to the hub. Then the broker's limits that do not depend on the route, checked here too: an older hub does not check the
    // refs' size, and receivers would refuse every copy it sends (or a handoff's message after the task moved). A channel's
    // `[#channel] ` prefix is the hub's to check: only it knows whether the project is still shared (the local broker delivers
    // the body unprefixed), and `known` may be stale.
    let content = if channel {
        let SendMessageArgs { body, refs, .. } = agora_mesh::mcp::send_message_args(&args)?;
        Some((body, refs))
    } else if name == "handoff" {
        let HandoffArgs { summary, refs, .. } = agora_mesh::mcp::handoff_args(&args)?;
        Some((summary, refs))
    } else {
        None
    };
    if let Some((body, refs)) = content {
        if let Err(e) = limits.check_content(body, &refs) {
            return Some(Message::Response {
                id,
                result: agora_mesh::mcp::protocol_error_result(&e.to_error(&limits)),
            });
        }
    }
    let unavailable = || {
        let text =
            json!({"error": {"code": "board.unavailable", "params": {"project_id": project}}});
        Message::Response {
            id: id.clone(),
            result: json!({"content": [{"type": "text", "text": text.to_string()}], "isError": true}),
        }
    };
    let refused = |error: &BoardError| match hub_refusal(error) {
        Some(e) => tool_reply(&id, agora_mesh::mcp::protocol_error_result(&e)),
        None => unavailable(),
    };
    // No link (the node never had a hub, or `mesh.remote` is off): a project known to be shared must not fall back to local
    // state, or two machines could each believe they hold the same path.
    let Some(link) = remote.lock().unwrap_or_else(|e| e.into_inner()).clone() else {
        return if subtask {
            Some(subtasks_unavailable())
        } else {
            matches!(known, Some((true, _))).then(unavailable)
        };
    };
    if !subtask && !fresh && matches!(known, Some((false, at)) if at.elapsed() < LOCAL_FOR) {
        return None;
    }
    // ADR-0039: the agent's own lease calls and the node's renewals of its leases go to the board one at a time, and a release
    // names the id the board has now for a lease the node renewed (the agent keeps the one it was given).
    let _call = matches!(name, "lease_acquire" | "lease_release")
        .then(|| renewals.begin_call(conn.agent(), BOARD_WAIT));
    let released = (name == "lease_release")
        .then(|| args.get("lease_id").and_then(Value::as_str))
        .flatten();
    let specialist = name == agora_mesh::mcp::TEAM_ROLE_TOOL && args["include_specialist"] == true;
    let mut sent = if specialist {
        let Some(proof) = conn.specialist_read(&args) else {
            return Some(unavailable());
        };
        proof
    } else {
        args.clone()
    };
    if let Some(current) = released.and_then(|id| {
        renewals
            .lock()
            .release_target(conn.agent(), id)
            .or_else(|| shares.promoted_lease_id(&project, conn.agent(), id))
    }) {
        sent["lease_id"] = json!(current);
    }
    // Before the release capability, ask an older hub only which board owns the project.
    // A reply from a shared board must never cause a release on the node's broker.
    let probe = give_back && !link.shared_task_release();
    if probe {
        sent = json!({"task_id": args["task_id"]});
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let asked = Instant::now();
    let sent_at_ms = mono_ms();
    link.board(
        conn.agent().as_str(),
        &project,
        if probe {
            "task_list"
        } else if specialist {
            agora_mesh::mcp::SPECIALIST_READ
        } else {
            name
        },
        &sent.to_string(),
        Box::new(move |r| {
            let _ = tx.send(r);
        }),
    );
    let answer = rx.recv_timeout(BOARD_WAIT);
    if let Some(seen) = seen {
        seen.set(match &answer {
            Ok(Ok(r)) if r.shared && !probe => BoardAnswer::Answered {
                refused: serde_json::from_str::<Value>(&r.result_json)
                    .map_or(true, |result| result["isError"] != false),
            },
            Ok(Ok(r)) if r.shared => BoardAnswer::NoAnswer,
            Ok(Ok(_)) => BoardAnswer::NotShared,
            Ok(Err(BoardError::Hub(_))) => BoardAnswer::Refused,
            Ok(Err(BoardError::Link(_))) | Err(_) => BoardAnswer::NoAnswer,
        });
    }
    // A release the board settled (done, or the lease is gone) forgets the renewal and the id. One it did not decide (no answer, the
    // board busy) is not renewed again (the agent wants it gone; at worst it ends at its TTL), but the id is kept, so the agent's
    // next try still reaches the board's lease. "Not shared" leaves it to the node's own broker.
    if let Some(id) = released {
        match &answer {
            Ok(Ok(r)) if !r.shared => {}
            Ok(Ok(r)) if lease_renewal::release_settled(Some((true, &r.result_json))) => {
                renewals.lock().released(conn.agent(), id);
            }
            _ => renewals.lock().release_failed(conn.agent(), id),
        }
        renewals.changed();
    }
    match answer {
        Ok(Ok(r)) if probe && r.shared => {
            shares.set(&project, true);
            Some(unavailable())
        }
        Ok(Ok(r)) if r.shared => {
            let result: Option<Value> = serde_json::from_str(&r.result_json).ok();
            if !subtask
                || result.as_ref().and_then(|value| value["isError"].as_bool()) == Some(false)
            {
                shares.set(&project, true);
            }
            if let (Some(result), "lease_acquire") = (&result, name) {
                note_granted(
                    renewals,
                    conn.agent(),
                    &project,
                    &args,
                    result,
                    sent_at_ms,
                    true,
                );
            }
            Some(match result {
                Some(result) => Message::Response {
                    id: id.clone(),
                    result,
                },
                None => unavailable(),
            })
        }
        Ok(Ok(_)) => {
            if shares.is_promoted(&project) {
                return Some(unavailable());
            }
            if !subtask {
                shares.set_not_shared_since(&project, asked);
            }
            // A team tool listed for a shared project is never answered from the node's broker, which holds no team of it.
            if team_tool {
                return Some(unavailable());
            }
            subtask.then(subtasks_unavailable)
        }
        // An older hub may support ordinary team reads only.
        Ok(Err(error)) if specialist => Some(refused(&error)),
        Ok(Err(error)) if team_tool => {
            // A hub that does not answer the team tools refuses the call itself: none are listed on this link from now on.
            // Only from ON: a late answer of an older link must not turn the tools off on the link that followed it. Only a refusal
            // of the tool says so (t-3168): one of the call's arguments is the agent's to correct, and the tools stay.
            if refuses_the_tool(&error) {
                let _ = team_hub.compare_exchange(
                    HUB_TEAM_ON,
                    HUB_TEAM_LACKS,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                );
                return Some(unavailable());
            }
            Some(refused(&error))
        }
        // t-3146: the hub's refusal, where the agent can act on it; otherwise, as with no answer, the board is unavailable.
        Ok(Err(error)) => (fresh || subtask || give_back || matches!(known, Some((true, _))))
            .then(|| refused(&error)),
        Err(_) => (fresh || subtask || give_back || team_tool || matches!(known, Some((true, _))))
            .then(unavailable),
    }
}

/// t-15731: whether a board call's answer is that the hub's board does not know `agent` itself, which it names `<node>/<agent>`.
pub(super) fn caller_unknown(msg: &Message, agent: &AgentId) -> bool {
    let Message::Response { result, .. } = msg else {
        return false;
    };
    let error = agora_mesh::mcp::tool_result_value(result).map(|v| v["error"].clone());
    result["isError"] == true
        && error.is_some_and(|e| {
            e["code"] == agora_protocol::ErrorCode::AgentNotFound.as_str()
                && e["params"]["agent_id"]
                    .as_str()
                    .and_then(|id| id.rsplit_once('/'))
                    .is_some_and(|(_, id)| id == agent.as_str())
        })
}

/// Whether a board call was carried out.
pub(super) fn answered_well(msg: &Message) -> bool {
    matches!(msg, Message::Response { result, .. } if result["isError"] == false)
}

/// Whether `error` says the hub does not know the tool called: its board's `protocol.invalid_message` naming `tool` (every hub since
/// the shared board, ADR-0039) or no field, or an answer of another kind on the link.
fn refuses_the_tool(error: &BoardError) -> bool {
    use agora_protocol::{ErrorCode, ParamValue};
    match error {
        BoardError::Link(code) => *code == "protocol.invalid_message",
        BoardError::Hub(e) => {
            e.code == ErrorCode::ProtocolInvalidMessage
                && match e.params.get("field") {
                    None => true,
                    Some(ParamValue::Str(field)) => field == "tool",
                    Some(_) => false,
                }
        }
    }
}

/// The `field`s of `protocol.invalid_message` that name what the agent sent (its arguments), not what the node adds (`from_agent`,
/// `project_id`) or a tool an older hub does not know (`tool`).
const ARGUMENT_FIELDS: [&str; 5] = ["arguments", "arguments_json", "to", "task_id", "reason"];

/// t-3146: the hub's refusal of a board call as the agent is told it, when the agent can act on it: a handoff's receiver that has no
/// running run (`mesh.recipient_unknown`), whose inbox is full (`mesh.inbox_full`), whose machine takes no more messages from the giver's
/// now (`mesh.rate_limited`, t-14036) or whose machine is away (`node.offline`), too many requests waiting at the hub
/// (`node.resource_limit`), or arguments the board refused (`protocol.invalid_message`). Each keeps only its documented parameters.
/// Anything else is `None`, and the agent is told `board.unavailable` as when no answer came: an internal incident (never shown as
/// it is), a code this node does not know, `board.unavailable` itself (told with the agent's own project), and every error of the link.
pub(super) fn hub_refusal(error: &BoardError) -> Option<agora_protocol::Error> {
    use agora_protocol::{ErrorCode, ParamValue};
    let BoardError::Hub(e) = error else {
        return None;
    };
    let kept: &[&str] = match &e.code {
        ErrorCode::MeshRecipientUnknown | ErrorCode::MeshInboxFull => &["to"],
        ErrorCode::MeshRateLimited => &[],
        ErrorCode::NodeOffline => &["node_id"],
        ErrorCode::NodeResourceLimit => &["resource", "limit"],
        ErrorCode::ProtocolInvalidMessage => match e.params.get("field") {
            Some(ParamValue::Str(field)) if ARGUMENT_FIELDS.contains(&field.as_str()) => &["field"],
            _ => return None,
        },
        _ => return None,
    };
    let mut out = agora_protocol::Error::new(e.code.clone());
    out.params = e
        .params
        .iter()
        .filter(|(name, _)| kept.contains(&name.as_str()))
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    Some(out)
}

/// ADR-0131: the node's answer to `task_take_next`, which never reaches a broker: the node's policy and the run (`task.pickup_off`
/// `node_policy`, `unknown_run`, `skips_permissions`), the hub's link (`board.unavailable` without one, `protocol.capability_missing`
/// when it did not agree), then the hub's answer with the run's id and sequence filled here. The sequence goes on only past an answer
/// the hub committed; a run whose sequence is not known asks with 0 first, and a stale answer moves it to the hub's committed one (one
/// more try). A hub that says the project is not shared is `not_shared`; nothing runs on the node's own board.
pub(super) fn take_next_reply(
    conn: &McpConnection,
    line: &str,
    mesh: &Arc<Mutex<Mesh>>,
    links: &Links<'_>,
) -> Option<Message> {
    use agora_protocol::{Error, ErrorCode};
    if !conn.initialized() {
        return None;
    }
    let Ok(Message::Request { id, method, params }) = agora_protocol::jsonrpc::parse_line(line)
    else {
        return None;
    };
    if method != "tools/call"
        || params.get("name").and_then(Value::as_str) != Some(agora_mesh::mcp::TAKE_NEXT_TOOL)
    {
        return None;
    }
    let reply = |result: Value| Message::Response {
        id: id.clone(),
        result,
    };
    let refuse = |e: Error| reply(agora_mesh::mcp::protocol_error_result(&e));
    let off = |reason: &str| refuse(Error::new(ErrorCode::TaskPickupOff).with("reason", reason));
    let tn = links.take_next;
    if !tn.allowed.load(Ordering::Acquire) || !links.allowed.load(Ordering::Acquire) {
        return Some(off("node_policy"));
    }
    let agent = conn.agent().clone();
    let project = {
        let mesh = mesh.lock().unwrap_or_else(|e| e.into_inner());
        let Some(info) = mesh.agent_info(&agent) else {
            return Some(off("unknown_run"));
        };
        if mesh.durable_board(&info.project) {
            return Some(off("not_shared"));
        }
        info.project.clone()
    };
    let gate = tn.live_gate();
    let run = match gate.map(|g| g.run(&agent)) {
        Some(Ok(run)) => run,
        Some(Err(reason)) => return Some(off(reason)),
        None => return Some(off("unknown_run")),
    };
    let unavailable =
        || refuse(Error::new(ErrorCode::BoardUnavailable).with("project_id", project.as_str()));
    let Some(link) = links
        .remote
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
    else {
        return Some(unavailable());
    };
    let capability = agora_protocol::handshake::BOARD_TAKE_NEXT_V1;
    let missing =
        || refuse(Error::new(ErrorCode::ProtocolCapabilityMissing).with("capability", capability));
    if !tn.agreed.load(Ordering::Acquire) {
        return Some(missing());
    }
    if !tn
        .under_way
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(agent.clone())
    {
        return Some(refuse(
            Error::new(ErrorCode::RateLimited).with("limit", "1"),
        ));
    }
    let _one = UnderWay(tn, agent.clone());
    let ask = |seq: u64| -> Result<BoardReply, BoardError> {
        let (tx, rx) = std::sync::mpsc::channel();
        link.take_next(
            agent.as_str(),
            &project,
            run,
            seq,
            Box::new(move |r| {
                let _ = tx.send(r);
            }),
        );
        rx.recv_timeout(BOARD_WAIT)
            .unwrap_or(Err(BoardError::Link("node.timeout")))
    };
    // The hub's answer: the tool result as the agent gets it, and its text parsed.
    enum Got {
        Answer(Value, Value),
        Off(Message),
    }
    let got = |r: Result<BoardReply, BoardError>| match r {
        Ok(b) if b.shared => match serde_json::from_str::<Value>(&b.result_json) {
            Ok(result) => {
                let text = agora_mesh::mcp::tool_result_value(&result).unwrap_or(Value::Null);
                Got::Answer(result, text)
            }
            Err(_) => Got::Off(unavailable()),
        },
        Ok(_) => Got::Off(off("not_shared")),
        // An older hub does not know the command's new fields or the tool.
        Err(e) if e.code() == "protocol.invalid_message" => Got::Off(missing()),
        Err(_) => Got::Off(unavailable()),
    };
    let known = tn
        .seqs
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&agent)
        .filter(|(r, _)| *r == run)
        .map(|(_, next)| *next);
    let mut next = match known {
        Some(next) => next,
        None => match got(ask(0)) {
            Got::Answer(result, text) => {
                let Some(committed) = text["request_seq"].as_u64() else {
                    // A refusal (the owner turned it off, say) is the answer; the sequence stays unknown.
                    return Some(reply(result));
                };
                committed.saturating_add(1)
            }
            Got::Off(m) => return Some(m),
        },
    };
    for _ in 0..2 {
        let (result, text) = match got(ask(next)) {
            Got::Answer(result, text) => (result, text),
            Got::Off(m) => {
                // Not answered, or not by this hub: the same sequence is asked again next time (a committed one is answered again).
                tn.seqs
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(agent.clone(), (run, next));
                return Some(m);
            }
        };
        if text["error"]["code"].as_str() == Some(ErrorCode::TaskPickupStale.as_str()) {
            let committed = text["error"]["params"]["committed_seq"]
                .as_str()
                .and_then(|c| c.parse::<u64>().ok())
                .or_else(|| text["error"]["params"]["committed_seq"].as_u64());
            if let Some(c) = committed {
                next = c.saturating_add(1);
                continue;
            }
        }
        // A committed answer moves the sequence on; a refusal before the hub committed anything keeps it.
        let after = if text["request_seq"].as_u64() == Some(next) {
            next.saturating_add(1)
        } else {
            next
        };
        tn.seqs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(agent.clone(), (run, after));
        return Some(reply(result));
    }
    tn.seqs
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(agent, (run, next));
    Some(unavailable())
}

/// How long `workspace_status` waits for the hub before it answers from this node alone (`partial: true`).
pub(super) const STATUS_WAIT: Duration = Duration::from_secs(3);

/// `workspace_status`: this node's broker answers for its own agents; on a shared project (ADR-0039) the hub adds the agents on other
/// machines and the board's tasks and leases. When the hub cannot be asked the answer is this node's alone, marked `partial`.
/// `None` when the line is not that call (or the caller is not registered: the broker answers the error).
pub(super) fn status_reply(
    conn: &McpConnection,
    line: &str,
    mesh: &Arc<Mutex<Mesh>>,
    remote: &RemoteSlot,
    shares: &Shares,
) -> Option<Message> {
    if !conn.initialized() {
        return None;
    }
    let Ok(Message::Request { id, method, params }) = agora_protocol::jsonrpc::parse_line(line)
    else {
        return None;
    };
    if method != "tools/call"
        || params.get("name").and_then(Value::as_str) != Some("workspace_status")
        || !params
            .get("arguments")
            .is_none_or(|a| a.is_null() || a.is_object())
    {
        return None;
    }
    let (mut status, project, node) = {
        let m = mesh.lock().unwrap_or_else(|e| e.into_inner());
        let status = agora_mesh::awareness::local_status(&m, conn.agent(), now_ms()).ok()?;
        let info = m.agent_info(conn.agent())?;
        (status, info.project.clone(), info.node.clone())
    };
    let hub = hub_status(
        conn.agent(),
        std::slice::from_ref(&project),
        mesh,
        remote,
        shares,
    )
    .pop()
    .flatten();
    match hub {
        Some(Some(h)) => agora_mesh::awareness::merge_shared(&mut status, &h, &node),
        Some(None) => {
            status["partial"] = json!(false);
            agora_mesh::awareness::finish(&mut status);
        }
        None => {}
    }
    Some(Message::Response {
        id,
        result: agora_mesh::mcp::ok_tool_result(&status),
    })
}

/// The hub's `workspace_status` view of each of `projects` (ADR-0039), asked for all at once and waited on for at most
/// [`STATUS_WAIT`] in total, in the order of `projects`. `Some(Some(v))`: the project is shared and `v` is the hub's answer;
/// `Some(None)`: the hub says the project lives on this machine only (complete); `None`: the hub could not be asked (no hub,
/// `mesh.remote = false`, an error, or no answer in time). The hub answers only for projects this node takes part in.
pub(super) fn hub_status(
    agent: &AgentId,
    projects: &[String],
    mesh: &Mutex<Mesh>,
    remote: &RemoteSlot,
    shares: &Shares,
) -> Vec<Option<Option<Value>>> {
    let mut out: Vec<Option<Option<Value>>> = {
        let mesh = mesh.lock().unwrap_or_else(|e| e.into_inner());
        projects
            .iter()
            .map(|project| mesh.durable_board(project).then_some(None))
            .collect()
    };
    let Some(link) = remote.lock().unwrap_or_else(|e| e.into_inner()).clone() else {
        return out;
    };
    let (tx, rx) = std::sync::mpsc::channel();
    let asked = Instant::now();
    let mut waiting = 0usize;
    for (i, project) in projects.iter().enumerate() {
        if out[i].is_some()
            || matches!(shares.get(project), Some((false, at)) if at.elapsed() < LOCAL_FOR)
        {
            out[i] = Some(None);
            continue;
        }
        let tx = tx.clone();
        waiting += 1;
        link.board(
            agent.as_str(),
            project,
            "workspace_status",
            "{}",
            Box::new(move |r| {
                let _ = tx.send((i, r));
            }),
        );
    }
    // A link that drops a callback without calling it ends the wait at once, as when nothing is left to answer.
    drop(tx);
    let deadline = asked + STATUS_WAIT;
    while waiting > 0 {
        let Ok((i, r)) = rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) else {
            break;
        };
        waiting -= 1;
        out[i] = match r {
            Ok(r) if r.shared => serde_json::from_str::<Value>(&r.result_json)
                .ok()
                .filter(|v| v.get("isError").and_then(Value::as_bool) != Some(true))
                .and_then(|v| agora_mesh::mcp::tool_result_value(&v))
                .map(Some),
            Ok(_) => {
                shares.set_not_shared_since(&projects[i], asked);
                Some(None)
            }
            Err(_) => None,
        };
    }
    out
}

/// At most this many projects are asked about in one `agents_list`; rows of any others stay `partial`.
pub(super) const LIST_PROJECTS: usize = 16;

/// `agents_list`: this node's broker lists its own agents; for each project in the list (the one asked for, or every project of
/// the listed agents) that is shared (ADR-0039) the hub adds the project's agents on other online machines, as `workspace_status`
/// does. A project the hub could not be asked about keeps its rows `partial: true` (nodes are autonomous: the list still answers,
/// from this node alone). `None` when the line is not that call (or the caller is not registered: the broker answers).
pub(super) fn list_reply(
    conn: &McpConnection,
    line: &str,
    mesh: &Arc<Mutex<Mesh>>,
    remote: &RemoteSlot,
    shares: &Shares,
    fleet: bool,
) -> Option<Message> {
    if !conn.initialized() {
        return None;
    }
    let Ok(Message::Request { id, method, params }) = agora_protocol::jsonrpc::parse_line(line)
    else {
        return None;
    };
    let args = params.get("arguments").cloned().unwrap_or(json!({}));
    if method != "tools/call"
        || params.get("name").and_then(Value::as_str) != Some("agents_list")
        || !args.is_object()
    {
        return None;
    }
    // A `project` that is not a string goes to the broker, which refuses it (-32602) rather than listing every agent.
    let filter = agora_mesh::mcp::optional_str_param(&args, "project")?;
    // ADR-0112: a `scope` other than these goes to the broker too, which refuses it.
    let hub_scope = match agora_mesh::mcp::optional_str_param(&args, "scope")? {
        None | Some(agora_mesh::mcp::SCOPE_PROJECT) => false,
        Some(agora_mesh::mcp::SCOPE_HUB) => true,
        Some(_) => return None,
    };
    let (mut rows, node) = {
        let m = mesh.lock().unwrap_or_else(|e| e.into_inner());
        let node = m.agent_info(conn.agent())?.node.clone();
        let now = now_ms();
        let rows: Vec<Value> = m
            .listed_agents(filter, now)
            .iter()
            .map(|a| agora_mesh::awareness::list_row_for(&m, conn.agent(), a, now))
            .collect();
        (rows, node)
    };
    let mut projects: Vec<String> = match filter {
        Some(p) => vec![p.to_string()],
        None => rows
            .iter()
            .filter_map(|r| r["project"].as_str().map(str::to_string))
            .collect(),
    };
    projects.sort();
    projects.dedup();
    projects.truncate(LIST_PROJECTS);
    for (project, hub) in
        projects
            .iter()
            .zip(hub_status(conn.agent(), &projects, mesh, remote, shares))
    {
        match hub {
            Some(Some(h)) => {
                agora_mesh::awareness::merge_shared_list(&mut rows, &h, project, &node)
            }
            Some(None) => agora_mesh::awareness::list_complete(&mut rows, project),
            None => {}
        }
    }
    if hub_scope {
        // ADR-0112: the rows above, then the hub's whole view, asked only when this node offers it. Without it the list is this
        // node's view alone: every row `partial: true`.
        match fleet.then(|| hub_fleet(conn.agent(), remote)).flatten() {
            Some(h) => agora_mesh::awareness::merge_fleet_list(&mut rows, &h, &node, filter),
            None => rows.iter_mut().for_each(|r| r["partial"] = json!(true)),
        }
    }
    Some(Message::Response {
        id,
        result: agora_mesh::mcp::ok_tool_result(&json!(rows)),
    })
}

/// ADR-0112: the hub's `fleet_status` answer (every machine, and every running agent on an online one), waited on for at most
/// [`STATUS_WAIT`]. `None` when it cannot be had: no hub link (or `mesh.remote = false`), the hub refused (`board.not_allowed` on a
/// team hub) or does not know the tool, an error, or no answer in time. Asked only when the node offers the view ([`Fleet::offered`]).
pub(super) fn hub_fleet(agent: &AgentId, remote: &RemoteSlot) -> Option<Value> {
    let link = remote.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
    let (tx, rx) = std::sync::mpsc::channel();
    link.board(
        agent.as_str(),
        "",
        "fleet_status",
        "{}",
        Box::new(move |r| {
            let _ = tx.send(r);
        }),
    );
    match rx.recv_timeout(STATUS_WAIT) {
        Ok(Ok(r)) if r.shared => serde_json::from_str::<Value>(&r.result_json)
            .ok()
            .filter(|v| v.get("isError").and_then(Value::as_bool) != Some(true))
            .and_then(|v| agora_mesh::mcp::tool_result_value(&v))
            .filter(Value::is_object),
        _ => None,
    }
}

/// ADR-0156 slice 2 (t-2155): `quota_status {}` and `task_route_advice { task_id, kind?, role? }`, asked of the hub for the caller's
/// project (a `BoardCall` the hub answers itself, the view or the advice as it wrote them), waited on for at most [`STATUS_WAIT`].
/// Without the hub's answer (no hub link, no answer in time, a refusal) the tool error `mesh.unavailable`; the hub's own tool errors
/// (an argument it refused, a task not found) reach the agent as it wrote them. `None` when the line is not one of these calls, they are
/// not offered, or the caller is not registered (the broker answers).
pub(super) fn quota_reply(
    conn: &McpConnection,
    line: &str,
    mesh: &Arc<Mutex<Mesh>>,
    remote: &RemoteSlot,
    offered: bool,
) -> Option<Message> {
    if !offered || !conn.initialized() {
        return None;
    }
    let Ok(Message::Request { id, method, params }) = agora_protocol::jsonrpc::parse_line(line)
    else {
        return None;
    };
    let name = params.get("name").and_then(Value::as_str)?;
    if method != "tools/call"
        || (name != agora_mesh::mcp::QUOTA_STATUS_TOOL
            && name != agora_mesh::mcp::TASK_ROUTE_ADVICE_TOOL)
    {
        return None;
    }
    let args = match params.get("arguments") {
        None | Some(Value::Null) => json!({}),
        Some(a) if a.is_object() => a.clone(),
        Some(_) => {
            return Some(Message::ErrorResponse {
                id,
                code: agora_mesh::mcp::invalid_params_error(),
                data: None,
            })
        }
    };
    let project = mesh
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .agent_info(conn.agent())?
        .project
        .clone();
    let unavailable = |id: Value| Message::Response {
        id,
        result: agora_mesh::mcp::protocol_error_result(&agora_protocol::Error::new(
            agora_protocol::ErrorCode::MeshUnavailable,
        )),
    };
    let Some(link) = remote.lock().unwrap_or_else(|e| e.into_inner()).clone() else {
        return Some(unavailable(id));
    };
    let (tx, rx) = std::sync::mpsc::channel();
    link.board(
        conn.agent().as_str(),
        &project,
        name,
        &args.to_string(),
        Box::new(move |r| {
            let _ = tx.send(r);
        }),
    );
    let result = match rx.recv_timeout(STATUS_WAIT) {
        Ok(Ok(r)) if r.shared => serde_json::from_str::<Value>(&r.result_json)
            .ok()
            .filter(|v| v.get("content").is_some()),
        _ => None,
    };
    Some(match result {
        Some(result) => Message::Response { id, result },
        None => unavailable(id),
    })
}

/// ADR-0130 Amendment C (t-6547): `project_notices { after?, limit? }`, asked of the hub for the caller's own project (the registration's,
/// never the arguments'), stamped with the connection's run. `offered` is `(listed, agreed)`: listed while messages may cross nodes;
/// without the hub's agreement (`board.project_notices.v1`) the tool error `protocol.capability_missing` and nothing is sent. Arguments
/// the hub would refuse are refused here first (`protocol.invalid_message`, the field). Without the hub's answer (no link, no run, no
/// answer in time) `mesh.unavailable`; the hub's own tool errors reach the agent as it wrote them. `None` when the line is not this
/// call, it is not listed, or the caller is not registered (the broker answers).
pub(super) fn notices_reply(
    conn: &McpConnection,
    line: &str,
    mesh: &Arc<Mutex<Mesh>>,
    remote: &RemoteSlot,
    (listed, agreed): (bool, bool),
    connection_run: Option<[u8; 16]>,
) -> Option<Message> {
    if !listed || !conn.initialized() {
        return None;
    }
    let Ok(Message::Request { id, method, params }) = agora_protocol::jsonrpc::parse_line(line)
    else {
        return None;
    };
    if method != "tools/call"
        || params.get("name").and_then(Value::as_str) != Some(agora_mesh::mcp::PROJECT_NOTICES_TOOL)
    {
        return None;
    }
    let project = mesh
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .agent_info(conn.agent())?
        .project
        .clone();
    let refuse = |id: &Value, e: agora_protocol::Error| {
        tool_reply(id, agora_mesh::mcp::protocol_error_result(&e))
    };
    let invalid = |field: &str| {
        agora_protocol::Error::new(agora_protocol::ErrorCode::ProtocolInvalidMessage)
            .with("field", field)
    };
    if !agreed {
        return Some(refuse(
            &id,
            agora_protocol::Error::new(agora_protocol::ErrorCode::ProtocolCapabilityMissing).with(
                "capability",
                agora_protocol::handshake::BOARD_PROJECT_NOTICES_V1,
            ),
        ));
    }
    let args = match params.get("arguments") {
        None | Some(Value::Null) => serde_json::Map::new(),
        Some(Value::Object(a)) => a.clone(),
        Some(_) => return Some(refuse(&id, invalid("arguments"))),
    };
    if let Some(field) = notices_arguments_refused(&args) {
        return Some(refuse(&id, invalid(field)));
    }
    let unavailable = |id: &Value| {
        refuse(
            id,
            agora_protocol::Error::new(agora_protocol::ErrorCode::MeshUnavailable),
        )
    };
    let link = remote.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let (Some(run), Some(link)) = (connection_run, link) else {
        return Some(unavailable(&id));
    };
    let (tx, rx) = std::sync::mpsc::channel();
    link.project_notices(
        conn.agent().as_str(),
        &project,
        &Value::Object(args).to_string(),
        run,
        Box::new(move |r| {
            let _ = tx.send(r);
        }),
    );
    let result = match rx.recv_timeout(STATUS_WAIT) {
        Ok(Ok(r)) if r.shared => serde_json::from_str::<Value>(&r.result_json)
            .ok()
            .filter(|v| v.get("content").is_some()),
        _ => None,
    };
    Some(match result {
        Some(result) => tool_reply(&id, result),
        None => unavailable(&id),
    })
}

/// ADR-0130 Amendment C: the field of `project_notices`'s arguments that is refused, if any: only `after` (a notice id: 1 to 64 printable
/// characters) and `limit` (an integer 1 to 20) are taken.
pub(super) fn notices_arguments_refused(
    args: &serde_json::Map<String, Value>,
) -> Option<&'static str> {
    for (key, value) in args {
        match (key.as_str(), value) {
            ("after", Value::String(s))
                if (1..=64).contains(&s.len()) && !s.chars().any(char::is_control) => {}
            ("after", _) => return Some("after"),
            ("limit", v) if v.as_u64().is_some_and(|n| (1..=20).contains(&n)) => {}
            ("limit", _) => return Some("limit"),
            _ => return Some("arguments"),
        }
    }
    None
}

/// ADR-0112: `machines_list {}`: every machine of the hub (`{ machines, partial }`). When the node does not offer the view (its hub is
/// older, or its policy says `mesh.fleet = false`) the hub is never asked; then, or without the hub's answer, the list is this
/// machine alone with `partial: true`. `None` when the line is not that call (or the caller is not registered: the broker answers).
pub(super) fn machines_reply(
    conn: &McpConnection,
    line: &str,
    mesh: &Arc<Mutex<Mesh>>,
    remote: &RemoteSlot,
    fleet: bool,
) -> Option<Message> {
    if !conn.initialized() {
        return None;
    }
    let Ok(Message::Request { id, method, params }) = agora_protocol::jsonrpc::parse_line(line)
    else {
        return None;
    };
    if method != "tools/call" || params.get("name").and_then(Value::as_str) != Some("machines_list")
    {
        return None;
    }
    if !params
        .get("arguments")
        .is_none_or(|a| a.is_null() || a.is_object())
    {
        return Some(Message::ErrorResponse {
            id,
            code: agora_mesh::mcp::invalid_params_error(),
            data: None,
        });
    }
    let (node, running) = {
        let m = mesh.lock().unwrap_or_else(|e| e.into_inner());
        let node = m.agent_info(conn.agent())?.node.clone();
        let running = m
            .agents_list(None)
            .iter()
            .filter(|a| a.node == node)
            .count();
        (node, running)
    };
    let answer = match fleet.then(|| hub_fleet(conn.agent(), remote)).flatten() {
        Some(h) => json!({
            "machines": agora_mesh::awareness::fleet_machines(&h),
            "partial": h["partial"].as_bool().unwrap_or(true),
        }),
        None => json!({
            "machines": [agora_mesh::awareness::local_machine(
                &node, std::env::consts::OS, env!("CARGO_PKG_VERSION"), running, now_ms(),
            )],
            "partial": true,
        }),
    };
    Some(Message::Response {
        id,
        result: agora_mesh::mcp::ok_tool_result(&answer),
    })
}

/// ADR-0197 section 5 step 2 (t-11275): `machine_load {}`, answered from what the node's supervision tick last read
/// ([`crate::agent_resources::load_answer`]): the caller's project's agents by id, every other project's as totals. `mesh.unavailable`
/// before the machine's first reading. `None` when the line is not that call (or the caller is not registered: the broker answers).
pub(super) fn machine_load_reply(
    conn: &McpConnection,
    line: &str,
    mesh: &Arc<Mutex<Mesh>>,
    load: &Mutex<crate::agent_resources::LoadView>,
) -> Option<Message> {
    if !conn.initialized() {
        return None;
    }
    let Ok(Message::Request { id, method, params }) = agora_protocol::jsonrpc::parse_line(line)
    else {
        return None;
    };
    if method != "tools/call"
        || params.get("name").and_then(Value::as_str) != Some(agora_mesh::mcp::MACHINE_LOAD_TOOL)
    {
        return None;
    }
    if !params
        .get("arguments")
        .is_none_or(|a| a.is_null() || a.as_object().is_some_and(serde_json::Map::is_empty))
    {
        return Some(Message::ErrorResponse {
            id,
            code: agora_mesh::mcp::invalid_params_error(),
            data: None,
        });
    }
    let view = load.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let answer = {
        let m = mesh.lock().unwrap_or_else(|e| e.into_inner());
        m.agent_info(conn.agent())?;
        crate::agent_resources::load_answer(&view, conn.agent().as_str(), now_ms(), |agent| {
            m.agent_info(&agora_core::AgentId::new(agent))
                .map(|a| a.project.clone())
        })
    };
    let result = match answer {
        Some(a) => agora_mesh::mcp::ok_tool_result(&a),
        None => agora_mesh::mcp::protocol_error_result(&agora_protocol::Error::new(
            agora_protocol::ErrorCode::MeshUnavailable,
        )),
    };
    Some(Message::Response { id, result })
}

/// ADR-0155 slice 2 (t-2128): a leader's `task_give` on a project whose team this node writes (`project`: the caller's, `None` when this
/// node does not write its team). The calling run, from the supervisor, must be the grant's bound run, and the grant must carry `give`
/// and not have expired; the node's control layer then does the rest ([`LeaderGives`]). `None` when the line is not a `task_give`.
pub(super) fn leader_give_reply(
    conn: &McpConnection,
    line: &str,
    links: &Links<'_>,
    project: Option<&str>,
) -> Option<Message> {
    use agora_protocol::{Error, ErrorCode};
    if !conn.initialized() {
        return None;
    }
    let Ok(Message::Request { id, method, params }) = agora_protocol::jsonrpc::parse_line(line)
    else {
        return None;
    };
    if method != "tools/call"
        || params.get("name").and_then(Value::as_str) != Some(agora_mesh::mcp::TASK_GIVE_TOOL)
    {
        return None;
    }
    let reply = |result: Value| Message::Response {
        id: id.clone(),
        result,
    };
    let refuse = |e: Error| reply(agora_mesh::mcp::protocol_error_result(&e));
    let not_leader = |p: &str| refuse(Error::new(ErrorCode::TeamNotLeader).with("project_id", p));
    let (Some(project), Some(gives)) = (project, links.leader_gives.as_ref()) else {
        return Some(not_leader(project.unwrap_or_default()));
    };
    let args = params.get("arguments").cloned().unwrap_or(Value::Null);
    let word = |k: &str| {
        args.get(k)
            .and_then(Value::as_str)
            .filter(|w| !w.is_empty() && w.len() <= 256 && !w.chars().any(char::is_control))
    };
    let Some(task_id) = word("task_id") else {
        return Some(refuse(
            Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "task_id"),
        ));
    };
    let Some(agent) = word("agent").filter(|a| !a.contains('/')) else {
        return Some(refuse(
            Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "agent"),
        ));
    };
    // The calling run as the supervisor runs it now: the stamp a leader call carries (ADR-0155 point 4). The run alone (a leader that acts
    // without asking is still the leader; whom it may give to is checked by the control layer), never blocking on the supervisor; t-6058:
    // asked again for a moment while it is busy, with no lock held here (`leader_reporting_run`).
    let run = match links.take_next.leader_reporting_run(conn.agent()) {
        Ok(run) => run,
        // The supervisor is busy for a moment: try again, not a refusal that reads as final (agora-ac's nit).
        Err("supervisor_busy") => {
            return Some(refuse(
                Error::new(ErrorCode::BoardUnavailable).with("project_id", project),
            ))
        }
        _ => return Some(not_leader(project)),
    };
    let team = links
        .local_boards
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|b| b.team(project))
        .unwrap_or_default();
    let now = now_ms();
    let grant = match team.grant_for(
        &agora_core::RunId::new(run),
        agora_core::team::GrantAction::Give,
        now,
    ) {
        Ok(g) => g.clone(),
        Err(agora_core::team::GrantRefusal::Expired) => {
            return Some(refuse(
                Error::new(ErrorCode::TeamGrantExpired).with("project_id", project),
            ))
        }
        Err(_) => return Some(not_leader(project)),
    };
    let agent = AgentId::new(agent);
    Some(
        match gives.give(&LeaderGive {
            project,
            task_id,
            agent: &agent,
            leader: conn.agent(),
            grant: &grant,
            now_ms: now,
        }) {
            Ok(v) => reply(agora_mesh::mcp::ok_tool_result(&v)),
            Err(e) => refuse(e),
        },
    )
}

/// ADR-0156 slice 3 (t-3205 S7): a leader's `task_transfer` on a project whose board this node writes (`project`: the caller's, `None`
/// when this node does not write it). The calling run, from the supervisor, must be the grant's bound run, and the grant must carry
/// `move_on_quota` and not have expired; the node's control layer then does the rest ([`LeaderGives::transfer`]). `None` when the line
/// is not a `task_transfer`.
pub(super) fn leader_transfer_reply(
    conn: &McpConnection,
    line: &str,
    links: &Links<'_>,
    project: Option<&str>,
) -> Option<Message> {
    use agora_protocol::{Error, ErrorCode};
    if !conn.initialized() {
        return None;
    }
    let Ok(Message::Request { id, method, params }) = agora_protocol::jsonrpc::parse_line(line)
    else {
        return None;
    };
    if method != "tools/call"
        || params.get("name").and_then(Value::as_str) != Some(agora_mesh::mcp::TASK_TRANSFER_TOOL)
    {
        return None;
    }
    let reply = |result: Value| Message::Response {
        id: id.clone(),
        result,
    };
    let refuse = |e: Error| reply(agora_mesh::mcp::protocol_error_result(&e));
    let field = |f: &str| refuse(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", f));
    let not_leader = |p: &str| refuse(Error::new(ErrorCode::TeamNotLeader).with("project_id", p));
    let (Some(project), Some(gives)) = (project, links.leader_gives.as_ref()) else {
        return Some(not_leader(project.unwrap_or_default()));
    };
    let args = params.get("arguments").cloned().unwrap_or(Value::Null);
    let word = |k: &str| {
        args.get(k)
            .and_then(Value::as_str)
            .filter(|w| !w.is_empty() && w.len() <= 256 && !w.chars().any(char::is_control))
    };
    let Some(task_id) = word("task_id") else {
        return Some(field("task_id"));
    };
    let Some(to) = word("to").filter(|a| !a.contains('/')) else {
        return Some(field("to"));
    };
    // A repeat names the claim revision and the id an earlier answer gave; a first call names neither.
    let claim_revision = match args.get("claim_revision") {
        None | Some(Value::Null) => None,
        Some(v) => match v
            .as_u64()
            .or_else(|| v.as_str().and_then(|s| s.parse::<u64>().ok()))
            .filter(|r| *r > 0)
        {
            Some(r) => Some(r),
            None => return Some(field("claim_revision")),
        },
    };
    let transfer_id = match args.get("transfer_id") {
        None | Some(Value::Null) => None,
        Some(v) => match v.as_str().and_then(transfer_id_of) {
            Some(id) => Some(id),
            None => return Some(field("transfer_id")),
        },
    };
    // The calling run as the supervisor runs it now (ADR-0155 point 4), as for a give.
    // t-6058: asked again for a moment while the supervisor is busy, with no lock held here (`leader_reporting_run`).
    let run = match links.take_next.leader_reporting_run(conn.agent()) {
        Ok(run) => run,
        Err("supervisor_busy") => {
            return Some(refuse(
                Error::new(ErrorCode::BoardUnavailable).with("project_id", project),
            ))
        }
        _ => return Some(not_leader(project)),
    };
    let team = links
        .local_boards
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|b| b.team(project))
        .unwrap_or_default();
    let now = now_ms();
    let grant = match team.grant_for(
        &agora_core::RunId::new(run),
        agora_core::team::GrantAction::MoveOnQuota,
        now,
    ) {
        Ok(g) => g.clone(),
        Err(agora_core::team::GrantRefusal::Expired) => {
            return Some(refuse(
                Error::new(ErrorCode::TeamGrantExpired).with("project_id", project),
            ))
        }
        Err(_) => return Some(not_leader(project)),
    };
    let to = AgentId::new(to);
    Some(
        match gives.transfer(&LeaderTransfer {
            project,
            task_id,
            to: &to,
            leader: conn.agent(),
            grant: &grant,
            claim_revision,
            transfer_id,
            now_ms: now,
        }) {
            Ok(v) => reply(agora_mesh::mcp::ok_tool_result(&v)),
            Err(e) => refuse(e),
        },
    )
}

/// A transfer id as the tool spells it: 32 lowercase hex characters, not all zero.
fn transfer_id_of(hex: &str) -> Option<[u8; 16]> {
    if hex.len() != 32 || !hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    let mut id = [0u8; 16];
    for (i, byte) in id.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()?;
    }
    (id != [0; 16]).then_some(id)
}

/// ADR-0156 slice 3 (t-3205 S8): the holder's `task_checkpoint` on a task of a shared project, whose board is the hub's. The call goes to
/// the hub as it was made, stamped with this connection's run, and only while that run is the agent's run now (the hub checks it against
/// the run its view holds for the task's holder). Without the hub's answer (no link, no answer in time) `board.unavailable`; the hub's
/// own refusals reach the agent as it wrote them. `None` when the line is not a `task_checkpoint`.
pub(super) fn shared_checkpoint_reply(
    conn: &McpConnection,
    line: &str,
    remote: &RemoteSlot,
    runs: &TakeNext,
    connection_run: Option<[u8; 16]>,
    project: &str,
) -> Option<Message> {
    if !conn.initialized() {
        return None;
    }
    let Ok(Message::Request { id, method, params }) = agora_protocol::jsonrpc::parse_line(line)
    else {
        return None;
    };
    if method != "tools/call"
        || params.get("name").and_then(Value::as_str) != Some(agora_mesh::mcp::TASK_CHECKPOINT_TOOL)
    {
        return None;
    }
    let unavailable = || {
        tool_reply(
            &id,
            agora_mesh::mcp::protocol_error_result(
                &agora_protocol::Error::new(agora_protocol::ErrorCode::BoardUnavailable)
                    .with("project_id", project),
            ),
        )
    };
    let args = match params.get("arguments") {
        Some(a) if a.is_object() => a.to_string(),
        _ => {
            return Some(tool_reply(
                &id,
                agora_mesh::mcp::protocol_error_result(
                    &agora_protocol::Error::new(agora_protocol::ErrorCode::ProtocolInvalidMessage)
                        .with("field", "arguments"),
                ),
            ))
        }
    };
    let remote = remote.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let (Some(run), Some(link)) = (connection_run, remote) else {
        return Some(unavailable());
    };
    // A run that ended (or another that started since this connection opened) speaks for no claim.
    if runs.github_reporting_run(conn.agent()) != Ok(run) {
        return Some(tool_reply(
            &id,
            agora_mesh::mcp::protocol_error_result(
                &agora_protocol::Error::new(agora_protocol::ErrorCode::TaskNotOwner).with(
                    "task_id",
                    params["arguments"]["task_id"].as_str().unwrap_or_default(),
                ),
            ),
        ));
    }
    let (tx, rx) = std::sync::mpsc::channel();
    link.checkpoint(
        conn.agent().as_str(),
        project,
        &args,
        run,
        Box::new(move |result| {
            let _ = tx.send(result);
        }),
    );
    Some(match rx.recv_timeout(BOARD_WAIT) {
        Ok(Ok(reply)) if reply.shared => serde_json::from_str(&reply.result_json)
            .map(|result| tool_reply(&id, result))
            .unwrap_or_else(|_| unavailable()),
        _ => unavailable(),
    })
}

/// ADR-0155 slice 2 (t-2128 S7c): the leader's `task_give` on a shared project (`project`), listed only for the leader `grant` names, the
/// grant in force in the hub's statement this node kept. The calling run, as the supervisor runs it now, must be the grant's bound run;
/// the call goes to the hub's board stamped with it, and the hub checks it again (the run live on this machine in its view, the grant in
/// force by its clock) before it carries the give to the target's machine, which checks it once more (S8). The answer is that machine's,
/// as the hub relays it. `None` when the line is not a `task_give`.
pub(super) fn shared_give_reply(
    conn: &McpConnection,
    line: &str,
    remote: &RemoteSlot,
    runs: &TakeNext,
    project: &str,
    grant: &agora_core::team::LeaderGrant,
    gives_from_here: bool,
) -> Option<Message> {
    shared_leader_reply(
        agora_mesh::mcp::TASK_GIVE_TOOL,
        conn,
        line,
        remote,
        runs,
        project,
        grant,
        gives_from_here,
    )
}

/// t-3205 S11b: the leader's `task_transfer` on a shared project, as its `task_give` there: listed only for the leader the grant in force
/// in the hub's statement names (with `move_on_quota`), sent to the hub's board stamped with the calling run, which must be the grant's
/// bound run; the hub checks it again and carries the hand-on to the target's machine, which checks it once more (S11a). The answer is
/// the hub's (the hand-on's result, or its or that machine's refusal). `None` when the line is not a `task_transfer`.
pub(super) fn shared_transfer_reply(
    conn: &McpConnection,
    line: &str,
    remote: &RemoteSlot,
    runs: &TakeNext,
    project: &str,
    grant: &agora_core::team::LeaderGrant,
    gives_from_here: bool,
) -> Option<Message> {
    shared_leader_reply(
        agora_mesh::mcp::TASK_TRANSFER_TOOL,
        conn,
        line,
        remote,
        runs,
        project,
        grant,
        gives_from_here,
    )
}

/// The leader's call `tool` (`task_give` or `task_transfer`) on a shared project, as [`shared_give_reply`] says.
#[allow(clippy::too_many_arguments)]
fn shared_leader_reply(
    tool: &str,
    conn: &McpConnection,
    line: &str,
    remote: &RemoteSlot,
    runs: &TakeNext,
    project: &str,
    grant: &agora_core::team::LeaderGrant,
    gives_from_here: bool,
) -> Option<Message> {
    use agora_protocol::{Error, ErrorCode};
    if !conn.initialized() {
        return None;
    }
    let Ok(Message::Request { id, method, params }) = agora_protocol::jsonrpc::parse_line(line)
    else {
        return None;
    };
    if method != "tools/call" || params.get("name").and_then(Value::as_str) != Some(tool) {
        return None;
    }
    let refuse = |e: Error| tool_reply(&id, agora_mesh::mcp::protocol_error_result(&e));
    let unavailable =
        || refuse(Error::new(ErrorCode::BoardUnavailable).with("project_id", project));
    let args = match params.get("arguments") {
        Some(a) if a.is_object() => a.to_string(),
        _ => {
            return Some(refuse(
                Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "arguments"),
            ))
        }
    };
    // This machine's own policy: a leader of a machine whose `team.leader_give` is `off` gives nowhere.
    if !gives_from_here {
        return Some(refuse(
            Error::new(ErrorCode::TeamGrantRefused)
                .with("project_id", project)
                .with("reason", "policy"),
        ));
    }
    if now_ms() >= grant.expires_at_ms {
        return Some(refuse(
            Error::new(ErrorCode::TeamGrantExpired).with("project_id", project),
        ));
    }
    // t-6058: asked again for a moment while the supervisor is busy, with no lock held here (`leader_reporting_run`).
    let run = match runs.leader_reporting_run(conn.agent()) {
        Ok(run) => run,
        Err("supervisor_busy") => return Some(unavailable()),
        _ => {
            return Some(refuse(
                Error::new(ErrorCode::TeamNotLeader).with("project_id", project),
            ))
        }
    };
    // Refused here first: a run other than the bound one speaks for no grant (the hub refuses it too).
    if &run != grant.bound_run.as_bytes() {
        return Some(refuse(
            Error::new(ErrorCode::TeamNotLeader).with("project_id", project),
        ));
    }
    let Some(link) = remote.lock().unwrap_or_else(|e| e.into_inner()).clone() else {
        return Some(unavailable());
    };
    let (tx, rx) = std::sync::mpsc::channel();
    let done: Box<dyn FnOnce(Result<BoardReply, BoardError>) + Send> = Box::new(move |result| {
        let _ = tx.send(result);
    });
    let wait = if tool == agora_mesh::mcp::TASK_TRANSFER_TOOL {
        link.transfer(conn.agent().as_str(), project, &args, run, done);
        TRANSFER_WAIT
    } else {
        link.give(conn.agent().as_str(), project, &args, run, done);
        GIVE_WAIT
    };
    Some(match rx.recv_timeout(wait) {
        Ok(Ok(reply)) if reply.shared => serde_json::from_str(&reply.result_json)
            .map(|result| tool_reply(&id, result))
            .unwrap_or_else(|_| unavailable()),
        _ => unavailable(),
    })
}

/// ADR-0156 slice 3 (t-3205 S3): the holder's `task_checkpoint` on a task of a board this node writes (`project`: the caller's, `None`
/// when this node does not write its board). The node stamps the holder (the connection's agent) and the claim revision; the board
/// writes it durably before it answers. `None` when the line is not a `task_checkpoint`.
pub(super) fn checkpoint_reply(
    conn: &McpConnection,
    line: &str,
    mesh: &Mutex<Mesh>,
    links: &Links<'_>,
    project: Option<&str>,
) -> Option<Message> {
    use agora_protocol::{Error, ErrorCode};
    if !conn.initialized() {
        return None;
    }
    let Ok(Message::Request { id, method, params }) = agora_protocol::jsonrpc::parse_line(line)
    else {
        return None;
    };
    if method != "tools/call"
        || params.get("name").and_then(Value::as_str) != Some(agora_mesh::mcp::TASK_CHECKPOINT_TOOL)
    {
        return None;
    }
    let reply = |result: Value| Message::Response {
        id: id.clone(),
        result,
    };
    let refuse = |e: Error| reply(agora_mesh::mcp::protocol_error_result(&e));
    let field = |f: &str| refuse(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", f));
    // A task on the hub's board (or a project this node does not write): its writer does not take checkpoints yet (S8).
    let Some(project) = project else {
        return Some(refuse(
            Error::new(ErrorCode::ProtocolCapabilityMissing)
                .with("capability", agora_protocol::handshake::TASK_TRANSFER_V1),
        ));
    };
    let args = params.get("arguments").cloned().unwrap_or(Value::Null);
    let Some(task) = args
        .get("task_id")
        .and_then(Value::as_str)
        .filter(|w| !w.is_empty() && w.len() <= 256 && !w.chars().any(char::is_control))
    else {
        return Some(field("task_id"));
    };
    let Some(summary) = args.get("summary").and_then(Value::as_str) else {
        return Some(field("summary"));
    };
    // An absent list or branch is an empty one; any other type is refused, never read as empty.
    let list = |k: &str| -> Option<Vec<String>> {
        match args.get(k) {
            None | Some(Value::Null) => Some(Vec::new()),
            Some(Value::Array(items)) => items
                .iter()
                .map(|v| v.as_str().map(str::to_owned))
                .collect(),
            Some(_) => None,
        }
    };
    let Some(commits) = list("commits") else {
        return Some(field("commits"));
    };
    let Some(paths) = list("paths") else {
        return Some(field("paths"));
    };
    let branch = match args.get("branch") {
        None | Some(Value::Null) => "",
        Some(Value::String(b)) => b.as_str(),
        Some(_) => return Some(field("branch")),
    };
    let mut boards = links.local_boards.lock().unwrap_or_else(|e| e.into_inner());
    let Some(board) = boards.as_mut() else {
        return Some(refuse(
            Error::new(ErrorCode::BoardUnavailable).with("project_id", project),
        ));
    };
    Some(
        match board.write_checkpoint(
            mesh,
            &super::local_board::CheckpointWrite {
                project,
                task,
                holder: conn.agent(),
                summary,
                commits: &commits,
                branch,
                paths: &paths,
                now_ms: now_ms(),
            },
        ) {
            Ok(revision) => reply(agora_mesh::mcp::ok_tool_result(
                &serde_json::json!({"task_id": task, "claim_revision": revision}),
            )),
            Err(e) => refuse(e),
        },
    )
}
