//! Commands a client sends: routing them to nodes, waiting for answers, and what a client is shown.

use super::*;

/// A routed command whose answer has not come back yet.
pub(super) struct Inflight {
    pub(super) client_request_id: String,
    pub(super) node: String,
    /// A terminal subscription: the stream on the node's connection that was reserved for it.
    pub(super) relay: Option<u32>,
    pub(super) reply: tokio::sync::oneshot::Receiver<v1::CommandResponse>,
    /// The answer [`an_answer`] already took from `reply` (a oneshot gives it once), for [`answer_ready`] to send.
    pub(super) answered:
        Option<Result<v1::CommandResponse, tokio::sync::oneshot::error::RecvError>>,
    pub(super) deadline: tokio::time::Instant,
    /// The audit row that says this command is on its way (ADR-0049); finished when the answer comes.
    pub(super) audit: Option<i64>,
    pub(super) audit_missing: Option<crate::audit::MissingRow>,
    /// A cached reply to a caller-supplied idempotency key cannot vouch for the current request's signer.
    pub(super) fresh_command: bool,
    pub(super) approval_decision: Option<crate::audit::ApprovalDecision>,
    /// ADR-0049 Amendment A: a member's folder listing or folder details, by the command's schema name. The answer reaches them only
    /// when the folder the machine opened is inside their projects (`Scope::confine_answer`), otherwise `auth.forbidden` naming it.
    pub(super) confined: Option<Confined>,
    /// ADR-0130 Amendment B: the reference this dispatch carries, settled by the node's answer (or its absence).
    pub(super) dispatch_ref: Option<Vec<u8>>,
    /// ADR-0088 Amendment A point 7: the person who sent this `AgentLaunch`, remembered as the agent's starter when the node answers.
    pub(super) starter: Option<crate::hub::Starter>,
    /// ADR-0171 (t-5890 step 2b): the window session that sent this `RepoClone`, which follows the clone once the node answers it.
    pub(super) clone_session: Option<u64>,
    /// ADR-0156 slice 2 (t-2870): the quota group word this command states, recorded once the machine answers it ok.
    pub(super) quota_word: Option<crate::quota_words::Word>,
    pub(super) github_prepare: Option<Box<super::github_prepare::Pending>>,
    /// K14: terminal input that may roll up into its minute's audit row: no `sent` row was written for it (`audit` is `None`); its
    /// answer counts it ([`Hub::audit_rollup_answered`]).
    pub(super) rollup: Option<crate::audit::RollupCandidate>,
    /// t-3777: a member's `GrantList` or `GrantRevoke`, judged by the devices that are theirs. A list shows only the grants those
    /// devices signed (`Scope::confine_answer`). An end is held while the machine's own grant list is read and is sent only when
    /// that list shows the grant is theirs (`Scope::may_revoke`), since a machine ends a grant by its id alone.
    pub(super) grant_check: Option<Box<GrantCheck>>,
}

/// t-3777: the member's own devices, as the hub registered them, and their `GrantRevoke` waiting for the machine's grant list with
/// the action a refusal names.
/// A member's command whose answer is checked against their scope as it is when the answer arrives ([`Inflight::confined`]).
pub(super) struct Confined {
    /// The command's schema name, named by the `auth.forbidden` that refuses its answer.
    pub(super) action: String,
    /// t-6622: a card read's project on the machine it was sent to. Its answer names no project, so it reaches the member only while
    /// they still hold this one there (a grant revoked while the read was in flight rebuilds the scope without it).
    pub(super) read_project: Option<String>,
    job: Option<crate::projection::jobs::JobReader>,
}

impl Confined {
    #[cfg(test)]
    pub(super) fn read(action: &str, project: &str) -> Self {
        Self {
            action: action.into(),
            read_project: Some(project.into()),
            job: None,
        }
    }

    /// Whether the answer may reach a member with `scope`, before [`crate::scope::Scope::confine_answer`] reads it.
    fn still_held(&self, scope: &crate::scope::Scope, node: &str) -> bool {
        self.read_project
            .as_ref()
            .is_none_or(|project| scope.holds_project_on(node, project))
    }
}

pub(super) struct GrantCheck {
    pub(super) signers: std::collections::BTreeSet<String>,
    pub(super) revoke: Option<(v1::CommandRequest, String)>,
}

/// t-3777: the devices registered to `user` on this hub, revoked ones too: a grant one of them signed is still the person's to see
/// and end. A store that cannot be read gives none, so the person sees and ends no grant.
fn own_devices(hub: &Hub, user: &str) -> std::collections::BTreeSet<String> {
    crate::devices::Devices::new(hub.store())
        .list_for(user)
        .map(|devices| devices.into_iter().map(|d| d.device_id).collect())
        .unwrap_or_default()
}

/// Resolves when a command on its way has its answer (or lost its node), keeping it in [`Inflight::answered`]: a client gets an
/// answer as soon as the node gives it. Before, answers waited for the loop's next tick ([`PUSH`]): every command's round trip was
/// at least 20 ms (architecture review R5 measurement, `tests/flood_latency.rs`).
pub(super) fn an_answer(inflight: &mut [Inflight]) -> impl std::future::Future<Output = ()> + '_ {
    std::future::poll_fn(move |cx| {
        let mut any = false;
        for i in inflight.iter_mut().filter(|i| i.answered.is_none()) {
            if let std::task::Poll::Ready(r) =
                std::future::Future::poll(std::pin::Pin::new(&mut i.reply), cx)
            {
                i.answered = Some(r);
                any = true;
            }
        }
        if any {
            std::task::Poll::Ready(())
        } else {
            std::task::Poll::Pending
        }
    })
}

/// ADR-0086 section 2 (t-947 4d-3): the security changes whose `Ok` is given once a standby holds them, by the name the audit uses.
fn security_action(req: &v1::CommandRequest) -> Option<&'static str> {
    match &req.command {
        Some(command_request::Command::DeviceEndorse(_)) => Some("DeviceEndorse"),
        Some(command_request::Command::DeviceRevoke(_)) => Some("DeviceRevoke"),
        Some(command_request::Command::NodeForget(_)) => Some("NodeForget"),
        Some(command_request::Command::StandbyGrantSet(_)) => Some("StandbyGrantSet"),
        // ADR-0039 Amendment E: a RESET sets a board's record aside; EXPORT and STATUS only read.
        Some(command_request::Command::BoardRecover(r))
            if r.action == v1::BoardRecoverAction::Reset as i32 =>
        {
            Some("BoardRecover")
        }
        // A plugin's grant taken back is a revocation too: lost in a takeover, the plugin would have it again.
        Some(command_request::Command::PluginGrantRemove(_)) => Some("PluginGrantRemove"),
        _ => None,
    }
}

/// ADR-0156 slice 1: a project's quota settings as an answer.
fn quota_settings(request_id: String, settings: v1::ProjectQuotaSettings) -> v1::CommandResponse {
    v1::CommandResponse {
        request_id,
        result: Some(command_response::Result::Ok(v1::CommandOk {
            result: Some(command_ok::Result::ProjectQuotaSettings(settings)),
        })),
    }
}

fn ok_result(request_id: String, result: command_ok::Result) -> v1::CommandResponse {
    v1::CommandResponse {
        request_id,
        result: Some(command_response::Result::Ok(v1::CommandOk {
            result: Some(result),
        })),
    }
}

/// ADR-0156 slice 2 (t-2155): whether the person asking may give `agent` a task today (`ok`, or `no_grant`): the unscoped owner always
/// (ADR-0148's Give), a member an agent of a project they hold on its machine (as their `TaskDispatch`), a viewer never.
fn quota_give(
    who: &crate::users::Access,
    scope: Option<&crate::scope::Scope>,
    agent: &crate::projection::AgentView,
) -> String {
    use crate::users::Role;
    let may = match who.role {
        Role::Owner => who.projects.is_none() && scope.is_none(),
        Role::Member => {
            scope.is_some_and(|s| s.holds_project_on(&agent.node_id, &agent.project_id))
        }
        Role::Viewer => false,
    };
    if may { "ok" } else { "no_grant" }.to_string()
}

/// ADR-0156 slice 2 (t-2155): whether the person asking may see `agent` (`<node>/<agent>`) of `project` at all, as their snapshot would:
/// a window limited to projects sees only the agents of a project it holds on their machine (decision 11 widens it for plan routes only,
/// agora-ac's F1).
fn quota_visible(scope: Option<&crate::scope::Scope>, agent: &str, project: &str) -> bool {
    scope.is_none_or(|s| s.shared_agent_visible(agent, project))
}

/// An answer the hub gave itself that waits for a standby (`super::replica::after_standby`), kept with the commands on their way so
/// the client's loop goes on serving meanwhile; `answer_ready` sends it.
fn held_answer(
    client_request_id: String,
    reply: tokio::sync::oneshot::Receiver<v1::CommandResponse>,
) -> Inflight {
    Inflight {
        client_request_id,
        node: String::new(),
        relay: None,
        reply,
        answered: None,
        // Past the wait, with room: the task answers within `COMPLETION_WAIT` and a moment.
        deadline: tokio::time::Instant::now()
            + super::replica::COMPLETION_WAIT
            + Duration::from_secs(5),
        audit: None,
        fresh_command: false,
        approval_decision: None,
        confined: None,
        dispatch_ref: None,
        starter: None,
        clone_session: None,
        quota_word: None,
        github_prepare: None,
        rollup: None,
        grant_check: None,
        audit_missing: None,
    }
}

/// Sends `resp`, or, for a security change while a standby is attached, keeps it until a standby holds the change.
async fn answer_hub<S>(
    conn: &mut Conn<S>,
    hub: &Hub,
    inflight: &mut Vec<Inflight>,
    action: Option<&'static str>,
    resp: v1::CommandResponse,
) -> Result<(), ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let resp = match action {
        // A full list of commands on their way: answered now, as a hub without a standby would (agent-113's review).
        Some(action) if inflight.len() < super::client::MAX_INFLIGHT => {
            let id = resp.request_id.clone();
            match super::replica::after_standby(hub, action, resp) {
                super::replica::Answer::Later(reply) => {
                    inflight.push(held_answer(id, reply));
                    return Ok(());
                }
                super::replica::Answer::Now(resp) => *resp,
            }
        }
        _ => resp,
    };
    conn.send(&frame(STREAM_COMMANDS, 1, resp.encode_to_vec()))
        .await?;
    Ok(())
}

/// Who is asking and what they may reach (ADR-0049).
pub(super) struct Caller<'a> {
    pub(super) who: &'a crate::users::Access,
    pub(super) scope: Option<&'a crate::scope::Scope>,
    /// ADR-0171 (t-5890 step 2b): this window session's key in the hub's clone watch, so a clone it starts sends its lines here.
    pub(super) clone_session: u64,
}

pub(super) async fn forward_command<S>(
    conn: &mut Conn<S>,
    hub: &Hub,
    relays: &crate::router::ClientRelays,
    inflight: &mut Vec<Inflight>,
    stream_id: u32,
    payload: &[u8],
    caller: Caller<'_>,
) -> Result<(), ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let mut req = v1::CommandRequest::decode(payload).map_err(|_| invalid("request"))?;
    let client_request_id = req.request_id.clone();
    let refuse = |e: Error| error_response(&client_request_id, &e);
    let Caller {
        who,
        scope,
        clone_session,
    } = caller;
    // ADR-0065: the owner's pairing commands are the hub's own; a machine's pairing messages are not a window's to send.
    if let Some(resp) = crate::pairing_net::owner_command(hub, who, &req) {
        conn.send(&frame(STREAM_COMMANDS, 1, resp.encode_to_vec()))
            .await?;
        return Ok(());
    }
    // ADR-0061: a person's own devices, answered (or carried) by the hub; a node decides for itself what it trusts.
    if let Some(resp) = device_command(hub, who, &req) {
        return answer_hub(conn, hub, inflight, security_action(&req), resp).await;
    }
    // ADR-0114: the hub's plugins and each person's own grants, answered by the hub for owner, member and viewer alike.
    if let Some(resp) = plugin_command(hub, who, &req) {
        return answer_hub(conn, hub, inflight, security_action(&req), resp).await;
    }
    // ADR-0019 Amendment C, C3 step 1 (t-5509): the owner keeps a known release; the hub downloads it off this loop and answers when it
    // is kept. Audited as sent now, finished with its answer.
    if let Some(answer) = release_keep(hub, who, &req, inflight.len() < super::client::MAX_INFLIGHT)
    {
        let resp = match answer {
            super::replica::Answer::Now(resp) => *resp,
            super::replica::Answer::Later(reply) => {
                let mut held = held_answer(client_request_id, reply);
                // Past the keep's own bound: its task answers first (a timeout too).
                held.deadline = tokio::time::Instant::now()
                    + crate::releases::KEEP_WAIT
                    + Duration::from_secs(30);
                let at_ms = now_ms();
                match crate::audit::Audit::new(hub.store()).record_target(
                    &who.session,
                    at_ms,
                    &who.user,
                    "ReleaseKeep",
                    "sent",
                    &crate::audit::Target::default(),
                ) {
                    Ok(id) => held.audit = Some(id),
                    Err(_) => {
                        hub.note_delayed_audit("ReleaseKeep");
                        held.audit_missing = Some(crate::audit::MissingRow::basic(
                            at_ms,
                            &who.user,
                            &who.session,
                            "ReleaseKeep",
                            "",
                        ));
                    }
                }
                inflight.push(held);
                return Ok(());
            }
        };
        let outcome = match &resp.result {
            Some(command_response::Result::Err(e)) => e.code.clone(),
            _ => "ok".to_string(),
        };
        audit_target_immediate(
            hub,
            who,
            "ReleaseKeep",
            &outcome,
            &crate::audit::Target::default(),
        );
        conn.send(&frame(STREAM_COMMANDS, 1, resp.encode_to_vec()))
            .await?;
        return Ok(());
    }
    // ADR-0019 Amendment C, C3 step 3 (t-5509): the owner restarts the hub into its machine's new release. Answered (and audited)
    // before the hub is asked to restart, so the window has the answer before the connection ends. Amendment D, D2 (t-6297): into the
    // program it runs, audited under its own name.
    if let Some(super::settings::HubRestartAnswer { resp, go }) = hub_restart(hub, who, &req).await
    {
        let action = match &req.command {
            Some(command_request::Command::HubRestartPlain(_)) => "HubRestartPlain",
            _ => "HubRestart",
        };
        let outcome = match &resp.result {
            Some(command_response::Result::Err(e)) => e.code.clone(),
            _ => "ok".to_string(),
        };
        audit_target_immediate(hub, who, action, &outcome, &crate::audit::Target::default());
        // t-6439 F2660: a ready restart goes ahead whether or not its answer could be sent (`go` is let go either way).
        let sent = conn
            .send(&frame(STREAM_COMMANDS, 1, resp.encode_to_vec()))
            .await;
        drop(go);
        sent?;
        return Ok(());
    }
    // ADR-0019 Amendment A (t-601): the releases the hub keeps, for the owner's window.
    if let Some(resp) = release_command(hub, who, &req) {
        conn.send(&frame(STREAM_COMMANDS, 1, resp.encode_to_vec()))
            .await?;
        return Ok(());
    }
    // ADR-0086 Amendment C: the hub CLI's direct writers wait for a standby; the hub answers it itself, once a standby holds the write.
    if let Some(answer) = standby_flush(hub, who, &req) {
        let resp = match answer {
            super::replica::Answer::Now(resp) => *resp,
            super::replica::Answer::Later(reply)
                if inflight.len() < super::client::MAX_INFLIGHT =>
            {
                inflight.push(held_answer(client_request_id, reply));
                return Ok(());
            }
            // A full list of commands on their way: this one waits here (at most `COMPLETION_WAIT`).
            super::replica::Answer::Later(reply) => reply.await.unwrap_or_else(|_| {
                refuse(Error::new(ErrorCode::Internal).with("incident_id", "standby-flush"))
            }),
        };
        conn.send(&frame(STREAM_COMMANDS, 1, resp.encode_to_vec()))
            .await?;
        return Ok(());
    }
    // ADR-0039 Amendment E: the owner recovers one damaged board; the hub answers it itself, a RESET once a standby holds it.
    if let Some(resp) = hub.board_recover_command(who, scope, &req, now_ms()) {
        return answer_hub(conn, hub, inflight, security_action(&req), resp).await;
    }
    // ADR-0086 Amendment B (t-947): the standby grant, the owner's to draft and set; the hub answers it itself.
    if let Some(resp) = standby_command(hub, who, &req) {
        return answer_hub(conn, hub, inflight, security_action(&req), resp).await;
    }
    // ADR-0086 step 2 (M3.9): the hub record, the owner's to draft and publish; a window never offers one to a machine.
    if let Some(resp) = hub_record_command(hub, who, &req) {
        conn.send(&frame(STREAM_COMMANDS, 1, resp.encode_to_vec()))
            .await?;
        return Ok(());
    }
    // ADR-0113 decision 6 (step 4): each person's own settings value, answered by the hub for owner, member and viewer alike.
    if let Some(resp) = settings_command(hub, who, &req) {
        conn.send(&frame(STREAM_COMMANDS, 1, resp.encode_to_vec()))
            .await?;
        return Ok(());
    }
    if let Some(command_request::Command::Clipboard(request)) = &req.command {
        let result = if req.target_node.is_empty() {
            hub.clipboard
                .command(hub.store(), &who.user, request, now_ms())
        } else {
            Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "target_node"))
        };
        let resp = match result {
            Ok(Some(reply)) => ok_result(
                req.request_id,
                command_ok::Result::Clipboard(v1::ClipboardResult {
                    result: Some(reply),
                }),
            ),
            Ok(None) => ok_result(req.request_id, command_ok::Result::Empty(v1::Empty {})),
            Err(error) => error_response(&req.request_id, &error),
        };
        conn.send(&frame(STREAM_COMMANDS, 1, resp.encode_to_vec()))
            .await?;
        return Ok(());
    }
    // ADR-0130 Amendment B: each person's own notices, answered by the hub for everyone, each page with their access now.
    if let Some(resp) = personal_notices_command(hub, who, &req) {
        conn.send(&frame(STREAM_COMMANDS, 1, resp.encode_to_vec()))
            .await?;
        return Ok(());
    }
    if let Some(command_request::Command::ProjectGithubActionPrepare(request)) = &req.command {
        match super::github_prepare::command(hub, who, &req, request, inflight.len()) {
            Ok(pending) => inflight.push(pending),
            Err(error) => {
                conn.send(&frame(STREAM_COMMANDS, 1, refuse(error).encode_to_vec()))
                    .await?
            }
        }
        return Ok(());
    }
    if let Some(command_request::Command::GithubActionExecute(request)) = &req.command {
        match super::github_prepare::execute(hub, who, &req, request, inflight.len()) {
            Ok(pending) => inflight.push(pending),
            Err(error) => {
                conn.send(&frame(STREAM_COMMANDS, 1, refuse(error).encode_to_vec()))
                    .await?
            }
        }
        return Ok(());
    }
    if let Some(command_request::Command::GithubActionStatuses(request)) = &req.command {
        match super::github_prepare::statuses(hub, who, &req, request, inflight.len()) {
            Ok(pending) => inflight.push(pending),
            Err(error) => {
                conn.send(&frame(STREAM_COMMANDS, 1, refuse(error).encode_to_vec()))
                    .await?
            }
        }
        return Ok(());
    }
    if let Some(resp) = github_project_command(hub, who, &req).await {
        conn.send(&frame(STREAM_COMMANDS, 1, resp.encode_to_vec()))
            .await?;
        return Ok(());
    }
    // Who may do what is decided apart from the transport (R9, `dispatch.rs`); here only what the answer says is done.
    let ok_empty = |request_id: String| v1::CommandResponse {
        request_id,
        result: Some(command_response::Result::Ok(v1::CommandOk {
            result: Some(command_ok::Result::Empty(v1::Empty {})),
        })),
    };
    let resp = match crate::dispatch::route(who, scope, &req) {
        crate::dispatch::Route::Forward => None,
        crate::dispatch::Route::CapabilityMissing(capability) => Some(refuse(
            Error::new(ErrorCode::ProtocolCapabilityMissing).with("capability", capability),
        )),
        crate::dispatch::Route::Forbidden { action } => {
            audit_command(hub, who, &req, &action, "auth.forbidden");
            Some(refuse(
                Error::new(ErrorCode::AuthForbidden).with("action", action.as_str()),
            ))
        }
        crate::dispatch::Route::TargetNotAllowed => {
            if matches!(
                req.command,
                Some(v1::command_request::Command::BoardEdit(_))
            ) {
                audit_command(hub, who, &req, "BoardEdit", "protocol.invalid_message");
            }
            // ADR-0192 (t-10593): and every refused message to every agent.
            if matches!(
                req.command,
                Some(v1::command_request::Command::BroadcastPost(_))
            ) {
                audit_target_immediate(
                    hub,
                    who,
                    "BroadcastPost",
                    "protocol.invalid_message",
                    &crate::audit::Target::of_broadcast(),
                );
            }
            // t-3741: every refused Team chat post is a row (agora-ac's n1).
            if let Some(v1::command_request::Command::TeamChatPost(post)) = &req.command {
                audit_target_immediate(
                    hub,
                    who,
                    "TeamChatPost",
                    "protocol.invalid_message",
                    &crate::audit::Target::of_team_chat(
                        &agora_core::fold_project_id(&post.project_id),
                        &post.to_agent_id,
                    ),
                );
            }
            Some(refuse(
                Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "target_node"),
            ))
        }
        // ADR-0053: the hub forgets a closed agent. It names the agent by its hub-wide key, so it names no node.
        crate::dispatch::Route::ForgetAgent { agent_id, .. } => {
            let (target, _) = hub.audit_target(&req);
            let result = hub.forget_agent(&agent_id, now_ms());
            let outcome = result.as_ref().map_or_else(|e| e.code.as_str(), |_| "ok");
            audit_target_immediate(hub, who, "agent.forget", outcome, &target);
            Some(match result {
                Ok((node, local)) => {
                    // ADR-0108: passed on to its node now when it is connected and able; otherwise when it next connects. A key with
                    // no node's own id (no `/`) names nothing a node keeps.
                    if !local.is_empty() {
                        give_forgets(hub, &node, vec![local]);
                    }
                    ok_empty(client_request_id.clone())
                }
                Err(e) => refuse(e),
            })
        }
        // ADR-0073: the hub forgets an offline machine (owner only, decided in `dispatch`).
        crate::dispatch::Route::ForgetNodeForbidden { node_id } => {
            audit(hub, who, "node.forget", &node_id, "auth.forbidden");
            Some(refuse(
                Error::new(ErrorCode::AuthForbidden).with("action", "node.forget"),
            ))
        }
        crate::dispatch::Route::ForgetNode {
            node_id,
            refuse_return,
        } => Some(match hub.forget_node(&node_id, refuse_return, now_ms()) {
            Ok(()) => {
                let outcome = if refuse_return {
                    "ok refused_return"
                } else {
                    "ok"
                };
                audit(hub, who, "node.forget", &node_id, outcome);
                ok_empty(client_request_id.clone())
            }
            Err(e) => {
                audit(hub, who, "node.forget", &node_id, e.code.as_str());
                refuse(e)
            }
        }),
        // ADR-0073 Amendment A (t-6196): the owner's name for a machine (the unscoped owner's, decided in `dispatch`).
        crate::dispatch::Route::RenameNode {
            node_id,
            display_name,
        } => Some(match hub.rename_node(&node_id, &display_name, now_ms()) {
            Ok(()) => {
                audit(hub, who, "node.rename", &node_id, "ok");
                ok_empty(client_request_id.clone())
            }
            Err(e) => {
                audit(hub, who, "node.rename", &node_id, e.code.as_str());
                refuse(e)
            }
        }),
        crate::dispatch::Route::ForgetKnownFolder { node_id, path } => {
            Some(match hub.forget_known_folder(&node_id, &path, now_ms()) {
                Ok(()) => {
                    audit(hub, who, "known_folder.forget", &node_id, "ok");
                    ok_empty(client_request_id.clone())
                }
                Err(e) => {
                    audit(hub, who, "known_folder.forget", &node_id, e.code.as_str());
                    refuse(e)
                }
            })
        }
        crate::dispatch::Route::AcknowledgeTaskHandoff { delivery_id } => {
            let result = hub.acknowledge_task_handoff(&delivery_id, now_ms());
            let outcome = result.as_ref().map_or_else(|e| e.code.as_str(), |()| "ok");
            audit(hub, who, "task_handoff.acknowledge", "", outcome);
            Some(match result {
                Ok(()) => ok_empty(client_request_id.clone()),
                Err(e) => refuse(e),
            })
        }
        crate::dispatch::Route::BoardEdit(edit) => {
            let result = hub.board_edit_once(&who.user, edit, &req.idempotency_key, now_ms());
            let outcome = match &result {
                // ADR-0208: a repeat made nothing; the row of the request that made the task stands.
                Ok((_, true)) => None,
                Ok(_) => Some("ok"),
                Err(e) => Some(e.code.as_str()),
            };
            if let Some(outcome) = outcome {
                audit_command(hub, who, &req, &audit_action(&req), outcome);
            }
            Some(match result {
                Ok((task_id, _)) => v1::CommandResponse {
                    request_id: client_request_id.clone(),
                    result: Some(command_response::Result::Ok(v1::CommandOk {
                        result: Some(command_ok::Result::BoardEdit(v1::BoardEditResult {
                            task_id,
                        })),
                    })),
                },
                Err(e) => refuse(e),
            })
        }
        crate::dispatch::Route::TaskRead(read) => {
            Some(match hub.task_read(&read, scope, now_ms()) {
                Ok(detail) => v1::CommandResponse {
                    request_id: client_request_id.clone(),
                    result: Some(command_response::Result::Ok(v1::CommandOk {
                        result: Some(command_ok::Result::TaskRead(detail)),
                    })),
                },
                Err(e) => refuse(e),
            })
        }
        // ADR-0169 Amendment A (t-6269 S3d-1a): the owner's flow on a shared project is the hub's, as its writer; another project's
        // flow that names no machine has no writer here (`flow.v1` missing, as before). Each answer is one audit row.
        crate::dispatch::Route::SharedFlow => {
            Some(match hub.shared_flow_command(&req, &who.user, now_ms()) {
                None => refuse(
                    Error::new(ErrorCode::ProtocolCapabilityMissing)
                        .with("capability", agora_protocol::handshake::FLOW_V1),
                ),
                Some(result) => {
                    let outcome = result.as_ref().map_or_else(|e| e.code.as_str(), |_| "ok");
                    audit_command(hub, who, &req, &audit_action(&req), outcome);
                    match result {
                        Ok(info) => v1::CommandResponse {
                            request_id: client_request_id.clone(),
                            result: Some(command_response::Result::Ok(v1::CommandOk {
                                result: Some(command_ok::Result::Flow(info)),
                            })),
                        },
                        Err(e) => refuse(e),
                    }
                }
            })
        }
        // t-3741: a person's Team chat post, answered by the hub; each post and each refusal is one audit row (a refusal over the rate
        // after the first of its span is not, nor is a retry), naming the project and the recipient, never the text.
        crate::dispatch::Route::TeamChatPost(post) => {
            let result = hub.team_chat_post(
                who,
                scope,
                &post,
                &req.idempotency_key,
                std::time::Instant::now(),
                now_ms(),
            );
            let outcome = match &result {
                // A retry answers the first post and writes no row: that post's row stands, and a loop of retries cannot fill the
                // trail (agora-ac's n3).
                Ok(posted) if posted.replayed => None,
                Ok(_) => Some("ok"),
                Err(refused) if refused.audit => Some(refused.error.code.as_str()),
                Err(_) => None,
            };
            if let Some(outcome) = outcome {
                audit_target_immediate(
                    hub,
                    who,
                    "TeamChatPost",
                    outcome,
                    &crate::audit::Target::of_team_chat(
                        &agora_core::fold_project_id(&post.project_id),
                        &post.to_agent_id,
                    ),
                );
            }
            Some(match result {
                Ok(posted) => v1::CommandResponse {
                    request_id: client_request_id.clone(),
                    result: Some(command_response::Result::Ok(v1::CommandOk {
                        result: Some(command_ok::Result::TeamChatPosted(posted.answer)),
                    })),
                },
                Err(refused) => refuse(refused.error),
            })
        }
        // ADR-0192 (t-10593): the owner's message to every agent, answered by the hub; each one and each refusal is one audit row (a
        // refusal over the rate after the first of its span is not, nor is a retry), never the text.
        crate::dispatch::Route::BroadcastPost(post) => {
            let result = hub.broadcast_post(
                who,
                &post,
                &req.idempotency_key,
                std::time::Instant::now(),
                now_ms(),
            );
            let outcome = match &result {
                Ok(sent) if sent.replayed => None,
                Ok(_) => Some("ok"),
                Err(refused) if refused.audit => Some(refused.error.code.as_str()),
                Err(_) => None,
            };
            if let Some(outcome) = outcome {
                audit_target_immediate(
                    hub,
                    who,
                    "BroadcastPost",
                    outcome,
                    &crate::audit::Target::of_broadcast(),
                );
            }
            Some(match result {
                Ok(sent) => v1::CommandResponse {
                    request_id: client_request_id.clone(),
                    result: Some(command_response::Result::Ok(v1::CommandOk {
                        result: Some(command_ok::Result::BroadcastPosted(sent.answer)),
                    })),
                },
                Err(refused) => refuse(refused.error),
            })
        }
        crate::dispatch::Route::TaskTakeBack(take) => {
            let result = hub.task_take_back(&who.user, &take, now_ms());
            let outcome = result.as_ref().map_or_else(|e| e.code.as_str(), |_| "ok");
            audit_command(hub, who, &req, "TaskTakeBack", outcome);
            Some(match result {
                Ok(()) => ok_empty(client_request_id.clone()),
                Err(e) => refuse(e),
            })
        }
        // ADR-0156 slice 3 (t-3205 S8b): the shared board's transfer runs off this loop once its checks hold, and answers when done.
        crate::dispatch::Route::TaskTransfer(_) if inflight.len() >= MAX_INFLIGHT => Some(refuse(
            Error::new(ErrorCode::NodeResourceLimit)
                .with("resource", "requests")
                .with("limit", 256_i64),
        )),
        crate::dispatch::Route::TaskTransfer(transfer) => {
            match super::task_transfer::start(hub, &who.user, &transfer) {
                super::replica::Answer::Now(resp) => {
                    let mut resp = *resp;
                    let outcome = match &resp.result {
                        Some(command_response::Result::Err(e)) => e.code.clone(),
                        _ => "ok".to_string(),
                    };
                    audit_command(hub, who, &req, "TaskTransfer", &outcome);
                    resp.request_id.clone_from(&client_request_id);
                    Some(resp)
                }
                super::replica::Answer::Later(reply) => {
                    let (audit_target, _) = hub.audit_target(&req);
                    let mut held = held_answer(client_request_id.clone(), reply);
                    held.deadline = tokio::time::Instant::now() + super::task_transfer::ANSWER_WAIT;
                    held.fresh_command = true;
                    let at_ms = now_ms();
                    match crate::audit::Audit::new(hub.store()).record_target(
                        &who.session,
                        at_ms,
                        &who.user,
                        "TaskTransfer",
                        "sent",
                        &audit_target,
                    ) {
                        Ok(id) => held.audit = Some(id),
                        Err(_) => {
                            hub.note_delayed_audit("TaskTransfer");
                            held.audit_missing = Some(crate::audit::MissingRow::new(
                                at_ms,
                                &who.user,
                                &who.session,
                                "TaskTransfer",
                                "TaskTransfer",
                                &audit_target,
                            ));
                        }
                    }
                    inflight.push(held);
                    return Ok(());
                }
            }
        }
        crate::dispatch::Route::TaskReviewRead(req) => {
            Some(match hub.task_review_read(&req, scope, now_ms()) {
                Ok(report) => v1::CommandResponse {
                    request_id: client_request_id.clone(),
                    result: Some(command_response::Result::Ok(v1::CommandOk {
                        result: Some(command_ok::Result::TaskReviewReport(report)),
                    })),
                },
                Err(e) => refuse(e),
            })
        }
        crate::dispatch::Route::TaskReviewDecide(req) => {
            Some(match hub.task_review_decide(&who.user, &req, now_ms()) {
                Ok(()) => ok_empty(client_request_id.clone()),
                Err(e) => refuse(e),
            })
        }
        // Answered by the hub itself from its own view and prices (ADR-0033); it names no node.
        crate::dispatch::Route::UsageReport => Some(v1::CommandResponse {
            request_id: client_request_id.clone(),
            result: Some(command_response::Result::Ok(v1::CommandOk {
                result: Some(command_ok::Result::UsageReport(hub.usage_report())),
            })),
        }),
        // ADR-0113 decision 6: answered by the hub itself from the theme catalog it keeps; it names no node.
        crate::dispatch::Route::ThemeCatalogList => {
            Some(match crate::theme_catalog::list(hub.store()) {
                Ok(list) => v1::CommandResponse {
                    request_id: client_request_id.clone(),
                    result: Some(command_response::Result::Ok(v1::CommandOk {
                        result: Some(command_ok::Result::ThemeCatalogList(list)),
                    })),
                },
                Err(_) => refuse(Error::new(ErrorCode::Internal)),
            })
        }
        // ADR-0122: the owner's signed word on a shared item, checked and kept by the hub, then announced (no content).
        crate::dispatch::Route::ShareApply { signed, remove } => {
            let signed = <v1::ShareItemSigned as prost::Message>::decode(signed.as_slice())
                .unwrap_or_default();
            let result = if remove == signed.item.is_some() {
                Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "item"))
            } else {
                crate::shares::Shares::new(hub.store())
                    .apply(&who.user, &signed, now_ms())
                    .and_then(|changed| hub.share_item_changed(changed, now_ms()))
            };
            let outcome = result.as_ref().map_or_else(|e| e.code.as_str(), |()| "ok");
            let action = if remove {
                "share_item.remove"
            } else {
                "share_item.publish"
            };
            audit(hub, who, action, "", outcome);
            Some(match result {
                Ok(()) => ok_empty(client_request_id.clone()),
                Err(e) => refuse(e),
            })
        }
        // ADR-0156 slice 1 (t-2809): the owner's signed quota settings of a project, kept by the hub, and read back.
        crate::dispatch::Route::ProjectQuotaSettingsSet(req) => {
            Some(match hub.project_quota_set(&req, now_ms()) {
                Ok(settings) => quota_settings(client_request_id.clone(), settings),
                Err(e) => refuse(e),
            })
        }
        crate::dispatch::Route::ProjectQuotaSettingsGet(req) => {
            Some(match hub.project_quota_get(&req.project_id) {
                Ok(settings) => quota_settings(client_request_id.clone(), settings),
                Err(e) => refuse(e),
            })
        }
        // ADR-0156 slice 2 (t-2155): what the project may see of its plan limits, where a task could go, and the owner's group words.
        // Whether the asking person may give an agent a task: the unscoped owner always (ADR-0148's Give), a member an agent of a
        // project they hold there (as `TaskDispatch`), a viewer never.
        crate::dispatch::Route::ProjectQuotaView(req) => {
            let give = |a: &crate::projection::AgentView| quota_give(who, scope, a);
            let visible = |agent: &str, project: &str| quota_visible(scope, agent, project);
            Some(
                match hub.project_quota_view(&req.project_id, &give, &visible, now_ms()) {
                    Ok(view) => ok_result(
                        client_request_id.clone(),
                        command_ok::Result::ProjectQuotaView(Box::new(view)),
                    ),
                    Err(e) => refuse(e),
                },
            )
        }
        crate::dispatch::Route::TaskRouteAdvice(req) => {
            let give = |a: &crate::projection::AgentView| quota_give(who, scope, a);
            let visible = |agent: &str, project: &str| quota_visible(scope, agent, project);
            Some(
                match hub.task_route_advice(&req, &give, &visible, now_ms()) {
                    Ok(advice) => ok_result(
                        client_request_id.clone(),
                        command_ok::Result::TaskRouteAdvice(Box::new(advice)),
                    ),
                    Err(e) => refuse(e),
                },
            )
        }
        crate::dispatch::Route::QuotaGroups => Some(match hub.quota_groups() {
            Ok(groups) => ok_result(
                client_request_id.clone(),
                command_ok::Result::QuotaGroups(groups),
            ),
            Err(e) => refuse(e),
        }),
        // ADR-0125 Amendment C (t-6479): the unscoped owner's switch of a shared board's Review; one audit row per answer, a no-op too.
        crate::dispatch::Route::TaskReviewSet(set) => {
            let result = hub.task_review_set(&set, now_ms());
            let outcome = result.as_ref().map_or_else(|e| e.code.as_str(), |()| "ok");
            audit_command(hub, who, &req, &audit_action(&req), outcome);
            Some(match result {
                Ok(()) => ok_empty(client_request_id.clone()),
                Err(e) => refuse(e),
            })
        }
        crate::dispatch::Route::ProjectNoticesSettingsSet(req) => {
            Some(match hub.project_notices_set(&req) {
                Ok(()) => ok_empty(client_request_id.clone()),
                Err(e) => refuse(e),
            })
        }
        crate::dispatch::Route::ProjectNoticesSettingsGet(req) => {
            Some(match hub.project_notices_get(&req.project_id) {
                Ok(settings) => v1::CommandResponse {
                    request_id: client_request_id.clone(),
                    result: Some(command_response::Result::Ok(v1::CommandOk {
                        result: Some(command_ok::Result::ProjectNoticesSettings(settings)),
                    })),
                },
                Err(e) => refuse(e),
            })
        }
        crate::dispatch::Route::ProjectNoticesPage(req) => {
            Some(match hub.project_notices_page(&req, now_ms()) {
                Ok(page) => v1::CommandResponse {
                    request_id: client_request_id.clone(),
                    result: Some(command_response::Result::Ok(v1::CommandOk {
                        result: Some(command_ok::Result::ProjectNoticesPage(page)),
                    })),
                },
                Err(e) => refuse(e),
            })
        }
        crate::dispatch::Route::TaskPickupSettingsSet(req) => {
            Some(match hub.task_pickup_set(&req) {
                Ok(()) => ok_empty(client_request_id.clone()),
                Err(e) => refuse(e),
            })
        }
        crate::dispatch::Route::TaskPickupSettingsGet(req) => {
            Some(match hub.task_pickup_get(&req.project_id) {
                Ok(settings) => v1::CommandResponse {
                    request_id: client_request_id.clone(),
                    result: Some(command_response::Result::Ok(v1::CommandOk {
                        result: Some(command_ok::Result::TaskPickupSettings(settings)),
                    })),
                },
                Err(e) => refuse(e),
            })
        }
        crate::dispatch::Route::TaskPickupEligibleSet(req) => {
            Some(match hub.task_pickup_eligible_set(&req, now_ms()) {
                Ok(()) => ok_empty(client_request_id.clone()),
                Err(e) => refuse(e),
            })
        }
        crate::dispatch::Route::ShareList { with_content } => Some(
            match crate::shares::Shares::new(hub.store()).list(with_content) {
                Ok(items) => v1::CommandResponse {
                    request_id: client_request_id.clone(),
                    result: Some(command_response::Result::Ok(v1::CommandOk {
                        result: Some(command_ok::Result::ShareItemList(v1::ShareItemListResult {
                            items,
                        })),
                    })),
                },
                Err(e) => refuse(e),
            },
        ),
        crate::dispatch::Route::ThemeCatalogGet { id } => {
            Some(match crate::theme_catalog::get(hub.store(), &id) {
                Ok(theme) => v1::CommandResponse {
                    request_id: client_request_id.clone(),
                    result: Some(command_response::Result::Ok(v1::CommandOk {
                        result: Some(command_ok::Result::ThemeCatalogTheme(theme)),
                    })),
                },
                Err(e) => refuse(e),
            })
        }
    };
    let resp = resp.or_else(|| {
        let Some(v1::command_request::Command::SpecialistRequest(c)) = &req.command else {
            return None;
        };
        if !req.target_node.is_empty() {
            return None;
        }
        let result = hub.shared_specialists(c, now_ms());
        audit_command(
            hub,
            who,
            &req,
            "SpecialistRequest",
            result.as_ref().map_or_else(|e| e.code.as_str(), |_| "ok"),
        );
        Some(match result {
            Ok(data) => v1::CommandResponse {
                request_id: client_request_id.clone(),
                result: Some(command_response::Result::Ok(v1::CommandOk {
                    result: Some(command_ok::Result::SpecialistCatalogue(data)),
                })),
            },
            Err(e) => refuse(e),
        })
    });
    // ADR-0155 (t-2931 slice 3b): a team command for a project the hub's shared board writes is the hub's to answer; the leader's grant
    // too (t-2128 S7a), checked with the session's person's registered devices.
    let resp = resp.or_else(|| {
        let result = hub.shared_team_command(&req, &who.user, now_ms())?;
        let outcome = result.as_ref().map_or_else(|e| e.code.as_str(), |_| "ok");
        audit_command(hub, who, &req, &audit_action(&req), outcome);
        Some(match result {
            Ok(team) => v1::CommandResponse {
                request_id: client_request_id.clone(),
                result: Some(command_response::Result::Ok(v1::CommandOk {
                    result: Some(command_ok::Result::Team(team)),
                })),
            },
            Err(e) => refuse(e),
        })
    });
    // ADR-0169 Amendment A decision 1 (t-6269 S3d-1b): a shared project's flow reaches its machines only as the hub's own relay; a
    // client's that names a machine is refused, so no node keeps a flow the hub did not take.
    let resp = resp.or_else(|| {
        (!req.target_node.is_empty() && hub.names_a_shared_flow(&req)).then(|| {
            refuse(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "target_node"))
        })
    });
    if let Some(resp) = resp {
        return answer_hub(conn, hub, inflight, security_action(&req), resp).await;
    }
    // ADR-0171 decision 5 (t-5890 step 3, t-6143): a machine stops a clone by its id alone, so a window limited to projects stops only
    // a clone its own person asked for (from any of their windows) and the hub still follows; the unscoped owner stops any, and a
    // stop of another person's clone names that person in its audit row.
    let mut stopped_for: Option<String> = None;
    if let Some(v1::command_request::Command::RepoCloneCancel(c)) = &req.command {
        let asker =
            hub.clone_watch()
                .asker(&req.target_node, &c.clone_id, std::time::Instant::now());
        if scope.is_none() {
            stopped_for = asker.filter(|a| *a != who.user);
        } else if asker.is_none_or(|a| a.is_empty() || a != who.user) {
            audit_command(hub, who, &req, "RepoCloneCancel", "auth.forbidden");
            let error = Error::new(ErrorCode::AuthForbidden).with("action", "RepoCloneCancel");
            conn.send(&frame(STREAM_COMMANDS, 1, refuse(error).encode_to_vec()))
                .await?;
            return Ok(());
        }
    }
    // ADR-0155 (t-2125 slice 2b-1): a team command goes to the machine of the agent it names, only one that agreed on `team.v1`.
    if let Some(error) = crate::dispatch::team_target(
        &mut req,
        |node, capability| hub.router().has_capability(node, capability),
        |project| hub.view().0.local_board_writers(project),
    ) {
        audit_command(hub, who, &req, &audit_action(&req), error.code.as_str());
        conn.send(&frame(STREAM_COMMANDS, 1, refuse(error).encode_to_vec()))
            .await?;
        return Ok(());
    }
    let bound = match super::bound_feedback::check(hub, who, &req, now_ms()) {
        Ok(bound) => bound,
        Err(error) => {
            audit_command(hub, who, &req, &audit_action(&req), error.code.as_str());
            conn.send(&frame(STREAM_COMMANDS, 1, refuse(error).encode_to_vec()))
                .await?;
            return Ok(());
        }
    };
    if bound.is_some()
        || matches!(
            &req.command,
            Some(v1::command_request::Command::SpecialistRequest(_))
        )
    {
        // Only the destination's authenticated input receipt can deduplicate these requests.
        req.idempotency_key.clear();
    }
    // ADR-0095 Amendment A: a dispatch bound to a node-local board's writer goes only to a node that offered
    // `task.dispatch.local_writer.v1`; an older node would ignore the field and give from the project's current board, which may hold
    // another card with the same ID. It goes to that writer and to an agent there: the board is the writer's own, so a dispatch that
    // names one writer and another target, or an agent of another machine, is refused. Refused before the rate counts it.
    if let Some(error) = crate::dispatch::check_bound_writer(&req, |node, capability| {
        hub.router().has_capability(node, capability)
    }) {
        audit_command(hub, who, &req, &audit_action(&req), error.code.as_str());
        conn.send(&frame(STREAM_COMMANDS, 1, refuse(error).encode_to_vec()))
            .await?;
        return Ok(());
    }
    // ADR-0156 slice 3 (t-3205 S5, S6): the owner's transfer or Take back of a node board's card goes to that node, only one that
    // agreed on `task.transfer.v1`.
    if let Some(error) = crate::dispatch::transfer_target(
        &mut req,
        |node, capability| hub.router().has_capability(node, capability),
        |project| hub.view().0.local_board_writers(project),
    ) {
        audit_command(hub, who, &req, &audit_action(&req), error.code.as_str());
        conn.send(&frame(STREAM_COMMANDS, 1, refuse(error).encode_to_vec()))
            .await?;
        return Ok(());
    }
    // ADR-0067 Amendment A3 (t-6760 step 3): a signed turn on or off of a way in goes only to the node on the hub's own machine.
    if let Some(error) = crate::dispatch::remote_access_target(&req, hub.local_node().as_deref()) {
        audit_command(hub, who, &req, &audit_action(&req), error.code.as_str());
        conn.send(&frame(STREAM_COMMANDS, 1, refuse(error).encode_to_vec()))
            .await?;
        return Ok(());
    }
    // ADR-0163 (t-6381, #1279): a read of a card on a machine's own board goes only to that board's writer, one that agreed on
    // `task.read.local.v1`.
    if let Some(error) = crate::dispatch::local_read_target(
        &req,
        |node, capability| hub.router().has_capability(node, capability),
        |project| hub.view().0.local_board_writers(project),
    ) {
        audit_command(hub, who, &req, &audit_action(&req), error.code.as_str());
        conn.send(&frame(STREAM_COMMANDS, 1, refuse(error).encode_to_vec()))
            .await?;
        return Ok(());
    }
    // ADR-0156 slice 1 (t-2809): a quota group goes only to a machine that agreed on `usage.quota_routes.v1` (it offers it while its
    // own `quota.share_to_projects` is on); one that did not would refuse it all the same, but nothing is sent to it.
    if matches!(
        &req.command,
        Some(
            command_request::Command::QuotaGroupSet(_)
                | command_request::Command::QuotaGroupClear(_)
        )
    ) && !req.target_node.is_empty()
        && !hub
            .router()
            .has_capability(&req.target_node, agora_protocol::handshake::QUOTA_ROUTES_V1)
    {
        let error = Error::new(ErrorCode::ProtocolCapabilityMissing)
            .with("capability", agora_protocol::handshake::QUOTA_ROUTES_V1);
        audit_command(hub, who, &req, &audit_action(&req), error.code.as_str());
        conn.send(&frame(STREAM_COMMANDS, 1, refuse(error).encode_to_vec()))
            .await?;
        return Ok(());
    }
    // ADR-0095: a dispatch names the person who asks, and a person gives at most a few a minute.
    if let Err(e) = crate::dispatch::prepare_dispatch(
        who,
        &mut req,
        hub.dispatches(),
        std::time::Instant::now(),
    ) {
        audit_command(hub, who, &req, &audit_action(&req), e.code.as_str());
        conn.send(&frame(STREAM_COMMANDS, 1, refuse(e).encode_to_vec()))
            .await?;
        return Ok(());
    }
    // ADR-0130 Amendment B: a dispatch to a node that carries references gets one, settled when the node answers.
    let replacing = matches!(&req.command, Some(command_request::Command::TaskDispatch(d)) if d.replace_claim_revision != 0);
    if replacing
        && !hub.router().has_capability(
            &req.target_node,
            agora_protocol::handshake::BOARD_HISTORY_V1,
        )
    {
        let error = Error::new(ErrorCode::ProtocolCapabilityMissing)
            .with("capability", agora_protocol::handshake::BOARD_HISTORY_V1);
        audit_command(hub, who, &req, &audit_action(&req), error.code.as_str());
        conn.send(&frame(STREAM_COMMANDS, 1, refuse(error).encode_to_vec()))
            .await?;
        return Ok(());
    }
    let dispatch_ref = hub.issue_dispatch_ref(&who.user, &mut req);
    if replacing && dispatch_ref.is_none() {
        let error = Error::new(ErrorCode::BoardUnavailable).with(
            "project_id",
            match &req.command {
                Some(command_request::Command::TaskDispatch(d)) => d.project_id.as_str(),
                _ => "",
            },
        );
        conn.send(&frame(STREAM_COMMANDS, 1, refuse(error).encode_to_vec()))
            .await?;
        return Ok(());
    }
    // Shared terminal size: the node gets the smallest size of the windows watching the terminal, and only when it changes.
    if let Some(command_request::Command::TerminalResize(t)) = req.command.as_mut() {
        if !req.target_node.is_empty() {
            use crate::router::Resize;
            match hub
                .router()
                .resize(relays, &req.target_node, &t.terminal_id, t.cols, t.rows)
            {
                Resize::Forward((cols, rows)) => {
                    t.cols = cols.into();
                    t.rows = rows.into();
                }
                Resize::Unchanged => {
                    audit_command(hub, who, &req, &audit_action(&req), "ok");
                    let resp = v1::CommandResponse {
                        request_id: client_request_id,
                        result: Some(command_response::Result::Ok(v1::CommandOk {
                            result: Some(command_ok::Result::Empty(v1::Empty {})),
                        })),
                    };
                    conn.send(&frame(STREAM_COMMANDS, 1, resp.encode_to_vec()))
                        .await?;
                    return Ok(());
                }
                Resize::PassThrough => {}
            }
        }
    }
    // An answer may remove its approval from the hub projection. Capture the target before forwarding.
    let (mut audit_target, known) = hub.audit_target(&req);
    let action = match (&bound, &stopped_for) {
        (Some(verified), _) => verified.action.clone(),
        // t-6143: the owner stopped another person's clone; its asker is named (a person id: letters, digits and '-').
        (None, Some(asker)) => format!("RepoCloneCancel[asker={asker}]"),
        (None, None) => audit_action(&req),
    };
    if let Some(source) = bound.as_ref().and_then(|verified| verified.source.as_ref()) {
        audit_target.set_verified_preview(&source.forward_id);
    }
    let outcome = (|| {
        let mut grant_check: Option<Box<GrantCheck>> = None;
        let node = crate::router::forwardable(&req)?.to_string();
        // The job id is local to this machine. Only the authoritative view knows the project.
        let job = if let (Some(s), Some(command_request::Command::JobTailRead(read))) =
            (scope, &req.command)
        {
            Some(
                hub.job_reader(&node, &read.job_id)
                    .filter(|j| s.holds_project_on(&node, &j.project))
                    .ok_or_else(|| {
                        Error::new(ErrorCode::AuthForbidden).with("action", "JobTailRead")
                    })?,
            )
        } else {
            None
        };
        if !known {
            return Err(Error::new(ErrorCode::NodeUnknown).with("node_id", node.as_str()));
        }
        if inflight.len() >= MAX_INFLIGHT {
            return Err(Error::new(ErrorCode::NodeResourceLimit)
                .with("resource", "requests")
                .with("limit", 256_i64));
        }
        // ADR-0088 (schema only): the hub has no preview relay yet, so a stream-opening preview command is refused as a missing
        // capability, not as a misplaced command.
        if matches!(
            req.command,
            Some(command_request::Command::PreviewConnect(_))
        ) {
            return Err(
                Error::new(ErrorCode::ProtocolCapabilityMissing).with("capability", "preview.v1")
            );
        }
        let subscribing = matches!(
            req.command,
            Some(
                command_request::Command::TerminalSubscribe(_)
                    | command_request::Command::ChatSubscribe(_)
            )
        );
        if subscribing != (stream_id >= FIRST_DYNAMIC_STREAM) {
            // A terminal stream needs a stream of its own, and nothing else may use one.
            return Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "stream_id"));
        }
        let (reply, relay) = if subscribing {
            let terminal = match &req.command {
                Some(command_request::Command::TerminalSubscribe(t)) => {
                    Some(t.terminal_id.as_str())
                }
                _ => None,
            };
            let node_stream = hub.router().open_relay(&node, relays, stream_id, terminal);
            match hub
                .router()
                .send_on(&node, hub.spelled_for(&node, req.clone()), node_stream)
            {
                Ok(r) => (r, Some(node_stream)),
                Err(e) => {
                    hub.router().drop_relay(&node, node_stream);
                    return Err(e);
                }
            }
        } else if let (Some(_), Some(command_request::Command::GrantRevoke(_))) =
            (scope, &req.command)
        {
            // t-3777: a member's end of a grant: the machine's list first, then the end itself if the grant is theirs (`answer_ready`).
            let list = v1::CommandRequest {
                command: Some(command_request::Command::GrantList(v1::GrantList {})),
                idempotency_key: String::new(),
                ..req.clone()
            };
            grant_check = Some(Box::new(GrantCheck {
                signers: own_devices(hub, &who.user),
                revoke: Some((req.clone(), command_name(&req))),
            }));
            (hub.router().send(&node, list)?, None)
        } else {
            if let (Some(_), Some(command_request::Command::GrantList(_))) = (scope, &req.command) {
                grant_check = Some(Box::new(GrantCheck {
                    signers: own_devices(hub, &who.user),
                    revoke: None,
                }));
            }
            // ADR-0115: a project in the spelling that node knows it by. ADR-0019 Amendment C, C3 step 2: the update of the hub's own
            // home that goes ahead of it.
            let spelled = hub.spelled_for(&node, req.clone());
            let sent = if hub.home_update_ahead(&node, &req) {
                hub.router().send_ahead(&node, spelled)?
            } else {
                hub.router().send(&node, spelled)?
            };
            (sent, None)
        };
        Ok(Inflight {
            client_request_id: client_request_id.clone(),
            node,
            relay,
            reply,
            answered: None,
            deadline: tokio::time::Instant::now() + COMMAND_DEADLINE,
            audit: None,
            audit_missing: None,
            fresh_command: req.idempotency_key.is_empty(),
            approval_decision: audit_target.approval_decision,
            confined: scope
                .is_some()
                .then_some(req.command.as_ref())
                .flatten()
                .filter(|c| crate::scope::Scope::answers_confined(c))
                .map(|c| Confined {
                    job,
                    action: command_name(&req),
                    read_project: match c {
                        command_request::Command::TaskRead(read) => Some(read.project_id.clone()),
                        _ => None,
                    },
                }),
            dispatch_ref: dispatch_ref.clone(),
            starter: matches!(req.command, Some(command_request::Command::AgentLaunch(_)))
                .then(|| hub.starter(&who.user))
                .flatten(),
            clone_session: matches!(req.command, Some(command_request::Command::RepoClone(_)))
                .then_some(clone_session),
            quota_word: req.command.as_ref().and_then(crate::quota_words::Word::of),
            github_prepare: None,
            rollup: None,
            grant_check,
        })
    })();
    match outcome {
        Ok(mut i) => {
            // K14: terminal input that may roll up is counted when it is answered, not written now.
            i.rollup = hub.audit_rollup_key(&req, &audit_target, &who.user, &who.session, now_ms());
            if i.rollup.is_none() {
                let at_ms = now_ms();
                match crate::audit::Audit::new(hub.store()).record_target(
                    &who.session,
                    at_ms,
                    &who.user,
                    &action,
                    "sent",
                    &audit_target,
                ) {
                    Ok(id) => i.audit = Some(id),
                    Err(_) => {
                        let mut missing = crate::audit::MissingRow::new(
                            at_ms,
                            &who.user,
                            &who.session,
                            &action,
                            &command_name(&req),
                            &audit_target,
                        );
                        hub.note_delayed_audit(missing.log_action());
                        missing.hold_report(hub.store(), hub.next_missing_audit_id());
                        i.audit_missing = Some(missing);
                    }
                }
            }
            inflight.push(i);
        }
        Err(e) => {
            if let Some(reference) = &dispatch_ref {
                hub.dispatch_answered(reference, false);
            }
            audit_target_immediate(hub, who, &action, e.code.as_str(), &audit_target);
            // Refused before anything was handed to the node.
            let e = relayed(e, false);
            conn.send(&frame(STREAM_COMMANDS, 1, refuse(e).encode_to_vec()))
                .await?;
        }
    }
    Ok(())
}

/// Sends the answers that have arrived (or timed out) to the client, under the request ids the client chose.
///
/// Answers ready together leave in the order their commands came (a burst of keystrokes is answered a, b, c, not a, c, b), in one
/// pass that moves each waiting entry at most once (`extract_if`; 256 answers ready at once, release: p50 76 us, where `swap_remove`
/// took 110 us and `remove` 522 us).
/// If a send fails, the entries not reached yet stay in `inflight` for [`super::client::finish_unanswered`].
pub(super) async fn answer_ready<S>(
    conn: &mut Conn<S>,
    inflight: &mut Vec<Inflight>,
    hub: &Hub,
    scope: Option<&crate::scope::Scope>,
    access: &(dyn Fn() -> Option<crate::users::Access> + Sync),
) -> Result<(), ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    // Approval decisions whose answer waits for a standby (t-947 4d-3), kept again once this pass is done.
    let mut later = Vec::new();
    let total = inflight.len();
    let mut taken = 0;
    // An entry whose answer is settled leaves with it in `answered`; the others stay, in their order.
    let ready = inflight.extract_if(.., |item| match settle(item, hub, scope, access) {
        Some(r) => {
            item.answered = Some(Ok(r));
            true
        }
        None => false,
    });
    for mut done in ready {
        taken += 1;
        // Put there by `settle` just above.
        let Some(Ok(mut r)) = done.answered.take() else {
            continue;
        };
        let decided = done.approval_decision.is_some();
        if let Some(id) = done.audit {
            if crate::audit::Audit::new(hub.store())
                .finish_response(id, &r, done.fresh_command, done.approval_decision, now_ms())
                .is_err()
            {
                hub.note_lost_audit("routed", "finish_or_report_missing");
            }
        } else if let Some(missing) = &done.audit_missing {
            hub.record_missing_audit(
                missing,
                crate::audit::MissingAnswer::Response {
                    response: &r,
                    fresh: done.fresh_command,
                    decision: done.approval_decision,
                    at_ms: now_ms(),
                },
            );
        } else if let Some(key) = done.rollup.clone() {
            hub.audit_rollup_answered(key, Ok(&r), now_ms());
        }
        // ADR-0130 Amendment B: the dispatch happened only when the node says so with its result (a refusal, a lost node or a
        // timeout is not one).
        if let Some(reference) = &done.dispatch_ref {
            let dispatched = matches!(
                &r.result,
                Some(command_response::Result::Ok(v1::CommandOk {
                    result: Some(command_ok::Result::TaskDispatch(_))
                }))
            );
            hub.dispatch_answered(reference, dispatched);
        }
        // A subscription the node refused (or never answered) leaves no relay behind.
        if let (Some(stream), true) = (
            done.relay,
            !matches!(r.result, Some(command_response::Result::Ok(_))),
        ) {
            hub.router().drop_relay(&done.node, stream);
        }
        // ADR-0086 section 2 (t-947 4d-3): a person's approval decision, its audit row written just above, is confirmed once a
        // standby holds it (a refusal, or no standby, goes now).
        if decided && total - taken + later.len() < super::client::MAX_INFLIGHT {
            match super::replica::after_standby(hub, "ApprovalResolve", r) {
                super::replica::Answer::Later(reply) => {
                    later.push(held_answer(done.client_request_id, reply));
                    continue;
                }
                super::replica::Answer::Now(back) => r = *back,
            }
        }
        conn.send(&frame(STREAM_COMMANDS, 1, r.encode_to_vec()))
            .await?;
    }
    inflight.extend(later);
    Ok(())
}

/// `node.offline` with whether the command had been handed to the node's connection (`relayed`, t-14077): `true`, it may have been
/// done; `false`, it never left the hub. Any other error, and a node's own `node.offline`, stays as it is.
fn relayed(e: Error, sent: bool) -> Error {
    if e.code == ErrorCode::NodeOffline {
        e.with("relayed", if sent { "true" } else { "false" })
    } else {
        e
    }
}

/// The answer `item` has now (its node's, or the error that it lost its node or ran out of time), as the client gets it; `None`
/// while it is still on its way.
fn settle(
    item: &mut Inflight,
    hub: &Hub,
    scope: Option<&crate::scope::Scope>,
    access: &(dyn Fn() -> Option<crate::users::Access> + Sync),
) -> Option<v1::CommandResponse> {
    use tokio::sync::oneshot::error::TryRecvError;
    let got = match item.answered.take() {
        Some(Ok(r)) => Ok(r),
        Some(Err(_)) => Err(TryRecvError::Closed),
        None => item.reply.try_recv(),
    };
    match got {
        Ok(mut r) => {
            r.request_id.clone_from(&item.client_request_id);
            // t-3777: the machine's list for a member's end of a grant: the end goes out only for a grant of theirs, on this same
            // entry (its new reply and deadline, still on its way: `None`); any other id is refused alike (an unknown one too), and
            // the machine's own refusal to list passes as it is.
            if let Some((revoke, action)) = item.grant_check.as_mut().and_then(|c| c.revoke.take())
            {
                let signers = item.grant_check.as_ref().map(|c| &c.signers);
                let theirs = {
                    let id = match &revoke.command {
                        Some(command_request::Command::GrantRevoke(g)) => g.grant_id.as_str(),
                        _ => "",
                    };
                    match &r.result {
                        Some(v1::command_response::Result::Ok(v1::CommandOk {
                            result: Some(v1::command_ok::Result::GrantList(l)),
                        })) => scope
                            .zip(signers)
                            .is_some_and(|(s, signers)| s.may_revoke(&item.node, l, id, signers)),
                        _ => false,
                    }
                };
                if theirs {
                    match hub
                        .router()
                        .send(&item.node, hub.spelled_for(&item.node, revoke))
                    {
                        Ok(reply) => {
                            item.reply = reply;
                            item.deadline = tokio::time::Instant::now() + COMMAND_DEADLINE;
                            return None;
                        }
                        Err(e) => r = error_response(&item.client_request_id, &relayed(e, false)),
                    }
                } else if !matches!(r.result, Some(v1::command_response::Result::Err(_))) {
                    r = error_response(
                        &item.client_request_id,
                        &Error::new(ErrorCode::AuthForbidden).with("action", action.as_str()),
                    );
                }
            }
            if let Some(pending) = &item.github_prepare {
                if let Err(error) = pending.verify(hub, access().as_ref(), &r) {
                    r = error_response(&item.client_request_id, &error);
                }
            }
            if let (Some(user), Some(v1::command_response::Result::Ok(ok))) =
                (&item.starter, &r.result)
            {
                if let Some(v1::command_ok::Result::AgentLaunch(l)) = &ok.result {
                    hub.note_starter(&item.node, &l.agent_id, user);
                }
            }
            // ADR-0171 (t-5890 step 2b): the clone the node started sends its lines to this session.
            if let (Some(session), Some(v1::command_response::Result::Ok(ok))) =
                (item.clone_session, &r.result)
            {
                if let Some(v1::command_ok::Result::RepoCloneStarted(s)) = &ok.result {
                    hub.clone_watch().watch(
                        &item.node,
                        &s.clone_id,
                        session,
                        std::time::Instant::now(),
                    );
                }
            }
            // ADR-0156 slice 2 (t-2870): the machine took the owner's group word (or had it already: a retry answers ok too).
            if let (Some(word), Some(v1::command_response::Result::Ok(_))) =
                (&item.quota_word, &r.result)
            {
                hub.quota_word_taken(&item.node, word.clone(), now_ms());
            }
            // The tail is untrusted program output. Keep the last 4 KiB, starting at a UTF-8 boundary.
            if let Some(command_response::Result::Ok(v1::CommandOk {
                result: Some(command_ok::Result::JobTail(t)),
            })) = &mut r.result
            {
                if t.tail.len() > 4096 {
                    let mut start = t.tail.len() - 4096;
                    while !t.tail.is_char_boundary(start) {
                        start += 1;
                    }
                    t.tail.drain(..start);
                    t.cut = true;
                }
            }
            // ADR-0210: a pause's answer says who asked for it as its events do.
            if let Some(command_response::Result::Ok(v1::CommandOk {
                result: Some(command_ok::Result::AgentsPause(p)),
            })) = &mut r.result
            {
                super::client::name_pause_person(hub, p);
            }
            // A member's folder answer: only a folder inside their projects (a scope is always there when this is set).
            if let Some(confined) = &item.confined {
                let signers = item.grant_check.as_ref().map(|c| &c.signers);
                if !scope.is_some_and(|s| {
                    if let Some(job) = &confined.job {
                        return s.holds_project_on(&item.node, &job.project)
                            && hub.job_reader(&item.node, &job.id).as_ref() == Some(job)
                            && matches!(
                                &r.result,
                                Some(command_response::Result::Err(_))
                                    | Some(command_response::Result::Ok(v1::CommandOk {
                                        result: Some(command_ok::Result::JobTail(_))
                                    }))
                            );
                    }
                    confined.still_held(s, &item.node)
                        && s.confine_answer(&item.node, &mut r, signers)
                }) {
                    r = error_response(
                        &item.client_request_id,
                        &Error::new(ErrorCode::AuthForbidden)
                            .with("action", confined.action.as_str()),
                    );
                }
            }
            Some(r)
        }
        // The node's connection ended before it answered: the command had been handed to it, so it may have been done. Not when only
        // the list before a member's end of a grant was out: that end was never sent.
        Err(TryRecvError::Closed) => {
            let e = Error::new(ErrorCode::NodeOffline).with("node_id", item.node.as_str());
            let sent = item.grant_check.as_ref().is_none_or(|c| c.revoke.is_none());
            Some(error_response(&item.client_request_id, &relayed(e, sent)))
        }
        Err(TryRecvError::Empty) if tokio::time::Instant::now() >= item.deadline => {
            Some(error_response(
                &item.client_request_id,
                &Error::new(ErrorCode::NodeTimeout).with("node_id", item.node.as_str()),
            ))
        }
        Err(TryRecvError::Empty) => None,
    }
}

pub(super) fn task_metadata_overflow(view: &View, snapshot: &v1::Snapshot) -> Vec<v1::event::Body> {
    use v1::event::Body;
    let mut omitted = Vec::new();
    for project in &view.review_projects {
        if snapshot
            .review_enabled_project_ids
            .binary_search(project)
            .is_err()
        {
            omitted.push(Body::TaskReviewEnabled(v1::TaskReviewEnabled {
                project_id: project.clone(),
            }));
        }
    }
    for task in &snapshot.tasks {
        task_omitted(view, task, &mut omitted);
    }
    omitted
}

/// The board metadata of `task` the view holds and the task does not carry, as the hub's events (ADR-0125, ADR-0131, ADR-0132).
pub(super) fn task_omitted(
    view: &View,
    task: &v1::TaskSnapshot,
    omitted: &mut Vec<v1::event::Body>,
) {
    use v1::event::Body;
    let key = format!("{}/{}", task.project_id, task.task_id);
    if task.review.is_none() {
        if let Some(review) = view.task_reviews.get(&key) {
            omitted.push(Body::TaskReviewChanged(v1::TaskReviewChanged {
                project_id: task.project_id.clone(),
                task_id: task.task_id.clone(),
                review: Some(review.clone()),
            }));
        }
    }
    if let Some(t) = view.tasks.get(&key) {
        if let (None, Some(fields)) = (&task.fields, &t.fields) {
            omitted.push(Body::TaskFieldsChanged(v1::TaskFieldsChanged {
                project_id: task.project_id.clone(),
                task_id: task.task_id.clone(),
                fields: Some(fields.clone()),
                purged: false,
            }));
        }
        if let (None, Some(anchor)) = (&task.anchor, &t.anchor) {
            omitted.push(crate::task_anchor::change(
                &task.project_id,
                &task.task_id,
                Some(anchor.clone()),
            ));
        }
        if t.pickup_eligible && !task.pickup_eligible {
            omitted.push(Body::TaskPickupEligible(v1::TaskPickupEligible {
                project_id: task.project_id.clone(),
                task_id: task.task_id.clone(),
                eligible: true,
            }));
        }
        if task.picked_up.is_none() {
            if let Some(picked) = &t.picked_up {
                omitted.push(Body::TaskPickedUp(picked.clone()));
            }
        }
    }
    if task.parent_task_id.is_none() {
        if let Some(parent) = view
            .tasks
            .get(&key)
            .and_then(|task| task.parent_task_id.as_ref())
        {
            omitted.push(Body::TaskParentLinked(v1::TaskParentLinked {
                project_id: task.project_id.clone(),
                task_id: task.task_id.clone(),
                parent_task_id: parent.clone(),
            }));
        }
    }
}

pub(super) async fn send_shown<S>(
    conn: &mut Conn<S>,
    hub: &Hub,
    d: &crate::hub::Delivered,
    owner: bool,
    owner_window: bool,
    user: &str,
) -> Result<(), ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    if matches!(
        d.event.body,
        Some(v1::event::Body::GithubStateReported(_) | v1::event::Body::GithubDeliveryObserved(_))
    ) {
        return Ok(());
    }
    if !preview_visible(hub, &d.event, owner, user) {
        return Ok(());
    }
    if !owner
        && matches!(
            d.event.body,
            Some(v1::event::Body::TaskHandoffDeliveryChanged(_))
        )
    {
        return Ok(());
    }
    if !owner_window && owner_window_only(&d.event) {
        return Ok(());
    }
    // ADR-0155 (t-2125 slice 2b-2b): a node's full statement of its team is the hub's to take, never a window's (protocol.md
    // "Project teams", rule 6): a window holds the team from its snapshot, the writer's deltas and the hub's own restatements.
    if d.event.producer_id != crate::ca::RESERVED_HUB_ID
        && matches!(&d.event.body, Some(v1::event::Body::TeamChanged(c)) if c.full)
    {
        return Ok(());
    }
    // ADR-0115: a window gets an older node's project id folded, as the snapshot has it.
    let shown = crate::scope::redact_startup(&d.event, owner)
        .or_else(|| crate::projection::fold_event(&d.event));
    // ADR-0134 decision 4 (M3.10): an agent's account, after the fold, for the owner's full window only.
    let shown =
        crate::scope::redact_account(shown.as_ref().unwrap_or(&d.event), owner_window).or(shown);
    // ADR-0210: who asked for a pause, as the hub knows them now.
    let shown = match &d.event.body {
        Some(v1::event::Body::AgentsPauseChanged(p)) => {
            let mut p = p.clone();
            super::client::name_pause_person(hub, &mut p);
            Some(v1::Event {
                body: Some(v1::event::Body::AgentsPauseChanged(p)),
                ..v1::Event::clone(&d.event)
            })
        }
        _ => shown,
    };
    match shown {
        Some(event) => send_event_at(conn, d.pos, &event).await,
        None => send_positioned(conn, d).await,
    }
}

/// ADR-0088 Amendment A point 7: a forward's opening and end go to the person whose device opened it (one opened on the node's
/// control socket, to the owner); a suggestion ("my app is on port N") to the owner and to the person who started the agent from a
/// window (as long as the hub remembers it: `Hub::started_by`).
pub(super) fn preview_visible(hub: &Hub, event: &v1::Event, owner: bool, user: &str) -> bool {
    match &event.body {
        Some(v1::event::Body::PreviewChanged(c)) => {
            let creator = c.forward.as_ref().map_or("", |f| f.creator.as_str());
            if creator.is_empty() || creator == "owner" {
                return owner;
            }
            let Ok(conn) = hub.store().lock() else {
                return false;
            };
            conn.query_row(
                "SELECT 1 FROM user_devices WHERE device_id = ?1 AND user_id = ?2 AND revoked_ms = 0",
                [creator, user],
                |_| Ok(()),
            )
            .is_ok()
        }
        Some(
            v1::event::Body::PreviewSuggested(v1::PreviewSuggested { agent_id, .. })
            | v1::event::Body::PreviewSuggestionGone(v1::PreviewSuggestionGone { agent_id, .. }),
        ) => {
            owner
                || (!agent_id.is_empty()
                    && hub.started_by(&event.producer_id, agent_id).as_deref() == Some(user))
        }
        // ADR-0196: an agent's offered address and the browsers in its tree go, as its suggestions do, to the owner and to the person
        // who started that agent.
        Some(
            v1::event::Body::OpenUrlOffered(v1::OpenUrlOffered { agent_id, .. })
            | v1::event::Body::BrowserSeen(v1::BrowserSeen { agent_id, .. })
            | v1::event::Body::BrowserGone(v1::BrowserGone { agent_id, .. }),
        ) => {
            owner
                || (!agent_id.is_empty()
                    && hub.started_by(&event.producer_id, agent_id).as_deref() == Some(user))
        }
        _ => true,
    }
}

pub(super) async fn send_positioned<S>(
    conn: &mut Conn<S>,
    d: &crate::hub::Delivered,
) -> Result<(), ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    send_event_at(conn, d.pos, &d.event).await
}

/// [`send_positioned`] for an event this window holds by reference.
pub(super) async fn send_event_at<S>(
    conn: &mut Conn<S>,
    pos: u64,
    event: &v1::Event,
) -> Result<(), ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    conn.send(&frame(
        STREAM_EVENTS,
        kinds::POSITIONED_EVENT,
        positioned_payload(pos, event),
    ))
    .await?;
    Ok(())
}

/// The bytes of `PositionedEvent { pos, event }`, encoded from a reference: every window sends the hub's one copy of an event, and
/// none copies it to build the message (t-2887).
pub(super) fn positioned_payload(pos: u64, event: &v1::Event) -> Vec<u8> {
    use prost::encoding::{encoded_len_varint, key_len, message, uint64};
    let event_len = event.encoded_len();
    let mut buf = Vec::with_capacity(
        uint64::encoded_len(1, &pos)
            + key_len(2)
            + encoded_len_varint(event_len as u64)
            + event_len,
    );
    // As the derived encoder does: a proto3 scalar at its default is left out, a set message field is always written.
    if pos != 0 {
        uint64::encode(1, &pos, &mut buf);
    }
    message::encode(2, event, &mut buf);
    buf
}

/// ADR-0086 step 2: what only the owner's full window gets of the stream: the hub record, which names internal addresses, and (ADR-0086
/// Amendment B) a standby grant, which says which machine may take over, and (t-947 4d-4) how that machine's copy follows, and (t-13685)
/// whether that machine could take over, and
/// (ADR-0174) a machine refusing the hub's shared team, which only the owner can fix, and (ADR-0155 Amendment B) a leader's carried give
/// that waits for the owner's grant.
pub(super) fn owner_window_only(event: &v1::Event) -> bool {
    matches!(
        event.body,
        Some(
            v1::event::Body::HubRecordPublished(_)
                | v1::event::Body::StandbyGrantChanged(_)
                | v1::event::Body::StandbyFollowingChanged(_)
                | v1::event::Body::StandbyReadyChanged(_)
                | v1::event::Body::SshTunnelChanged(_)
                | v1::event::Body::TeamStatementRefused(_)
                | v1::event::Body::TeamGiveRefused(_)
        )
    )
}

/// ADR-0086 Amendment C: the audit action of a hub CLI writer's flush, from the enum only (never text from the client); `None` for
/// `UNSPECIFIED` or a value this hub does not know.
pub(crate) fn flush_action(action: i32) -> Option<&'static str> {
    use v1::StandbyFlushAction as A;
    match A::try_from(action).ok()? {
        A::Unspecified => None,
        A::UserAdd => Some("cli.user_add"),
        A::UserRole => Some("cli.user_role"),
        A::UserRemove => Some("cli.user_remove"),
        A::UserGrant => Some("cli.user_grant"),
        A::UserRevoke => Some("cli.user_revoke"),
        A::DeviceForget => Some("cli.device_forget"),
    }
}

/// ADR-0086 Amendment C: `StandbyFlush`, from the owner of the whole hub only (a member, a viewer and a scoped owner are refused, and
/// so is a request aimed at a machine). After the hub CLI committed a direct write to the store, the hub asks every attached standby for
/// a round and waits at most `COMPLETION_WAIT` for one to hold it, as its own security changes do ([`super::replica::after_standby`]),
/// and says which way it went; a round no standby held in time is audited `standby.not_replicated[action=cli.<action>]`, at most once
/// an hour per action. It changes nothing.
pub(crate) fn standby_flush(
    hub: &Hub,
    who: &crate::users::Access,
    req: &v1::CommandRequest,
) -> Option<super::replica::Answer> {
    use super::replica::{Answer, Waited};
    use v1::StandbyFlushOutcome as O;
    let Some(command_request::Command::StandbyFlush(flush)) = &req.command else {
        return None;
    };
    let refuse = |e: Error| Some(Answer::Now(Box::new(error_response(&req.request_id, &e))));
    // Anyone but the owner of the whole hub is refused first, whatever else the request says.
    if !(who.role == crate::users::Role::Owner && who.projects.is_none()) {
        return refuse(Error::new(ErrorCode::AuthForbidden).with("action", "StandbyFlush"));
    }
    if !req.target_node.is_empty() {
        return refuse(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "target_node"));
    }
    let Some(action) = flush_action(flush.action) else {
        return refuse(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "action"));
    };
    let answer = |request_id: String, outcome: O| v1::CommandResponse {
        request_id,
        result: Some(command_response::Result::Ok(v1::CommandOk {
            result: Some(command_ok::Result::StandbyFlushResult(
                v1::StandbyFlushResult {
                    outcome: outcome as i32,
                },
            )),
        })),
    };
    let Some(wait) = super::replica::flush_and_wait(hub) else {
        return Some(Answer::Now(Box::new(answer(
            req.request_id.clone(),
            O::NoStandby,
        ))));
    };
    let store = hub.shared_store();
    let request_id = req.request_id.clone();
    let (tx, rx) = tokio::sync::oneshot::channel();
    tokio::spawn(async move {
        let outcome = match wait.await {
            Waited::Replicated => O::Replicated,
            Waited::NoStandby => O::NoStandby,
            Waited::TimedOut => O::NotReplicated,
        };
        // The answer first, then the audit row, off the runtime and not waited for (as `after_standby`).
        let _ = tx.send(answer(request_id, outcome));
        if outcome == O::NotReplicated {
            super::replica::not_replicated(store, action);
        }
    });
    Some(Answer::Later(rx))
}

/// ADR-0086 Amendment B (t-947): `StandbyGrantDraft` and `StandbyGrantSet`, answered by the hub for the owner of the whole hub only (a
/// member, a viewer and a scoped owner are refused, and so is a request aimed at a machine). A set that is refused is audited too.
pub(crate) fn standby_command(
    hub: &Hub,
    who: &crate::users::Access,
    req: &v1::CommandRequest,
) -> Option<v1::CommandResponse> {
    use command_request::Command as C;
    if !matches!(
        req.command,
        Some(C::StandbyGrantDraft(_) | C::StandbyGrantSet(_))
    ) {
        return None;
    }
    let owner = who.role == crate::users::Role::Owner && who.projects.is_none();
    let now = now_ms();
    let result = if !req.target_node.is_empty() {
        Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "target_node"))
    } else if !owner {
        Err(Error::new(ErrorCode::AuthForbidden).with("action", command_name(req).as_str()))
    } else {
        match &req.command {
            Some(C::StandbyGrantDraft(d)) => {
                hub.standby_draft(&d.node_id, d.allowed, now).map(|grant| {
                    command_ok::Result::StandbyGrantDraft(v1::StandbyGrantDraftResult {
                        grant: Some(grant),
                    })
                })
            }
            Some(C::StandbyGrantSet(s)) => match s.grant.as_ref() {
                Some(g) => hub
                    .standby_set(g, &who.user, &who.session, now)
                    .map(|()| command_ok::Result::Empty(v1::Empty {})),
                None => Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "grant")),
            },
            _ => return None,
        }
    };
    if matches!(req.command, Some(C::StandbyGrantSet(_))) {
        if let Err(e) = &result {
            audit(hub, who, "standby.set", "", e.code.as_str());
        }
    }
    Some(match result {
        Ok(ok) => v1::CommandResponse {
            request_id: req.request_id.clone(),
            result: Some(command_response::Result::Ok(v1::CommandOk {
                result: Some(ok),
            })),
        },
        Err(e) => error_response(&req.request_id, &e),
    })
}
