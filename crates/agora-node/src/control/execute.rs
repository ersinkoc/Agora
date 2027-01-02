//! Executing one command: the big match, and forgetting, stopping and resuming agents, files and terminals it calls.

use super::*;
mod images;

/// Run one command. Terminal subscription is handled by the connection (it needs the stream).
///
/// t-10692: a terminal agent this command started is in the node's spawn record on disk before it is answered: the answer waits,
/// without the supervisor's lock, for what this thread noted there (nothing to wait for on any other command).
pub(super) fn execute(ctx: &ControlContext, cmd: &Cmd) -> Result<v1::CommandOk, Error> {
    execute_received(ctx, cmd, Instant::now())
}

pub(super) fn execute_received(
    ctx: &ControlContext,
    cmd: &Cmd,
    received: Instant,
) -> Result<v1::CommandOk, Error> {
    let answer = run(ctx, cmd, received);
    crate::spawn_record::flush_noted();
    answer
}

/// t-17908: an `AgentPrompt` that says when it has its place on the agent's input line (`queued`), before its answer is known: what comes
/// behind it on the connection need not wait for that. A prompt notes no spawn record, so there is none to wait for, as [`execute`] does.
pub(super) fn agent_prompt(
    ctx: &ControlContext,
    a: &v1::AgentPrompt,
    queued: &dyn Fn(),
) -> Result<v1::CommandOk, Error> {
    let Some(_running) = ctx.admit() else {
        return Err(Error::new(ErrorCode::NodeOffline).with("node_id", ctx.node_id.as_str()));
    };
    pausing::takes_prompt(ctx, &a.agent_id)?;
    images::prompt(ctx, a, queued)
}

/// ADR-0208: a `BoardEdit` with the idempotency key it came with.
pub(super) fn board_edit(
    ctx: &ControlContext,
    edit: &v1::BoardEdit,
    key: &str,
) -> Result<v1::CommandOk, Error> {
    let Some(_running) = ctx.admit() else {
        return Err(Error::new(ErrorCode::NodeOffline).with("node_id", ctx.node_id.as_str()));
    };
    super::transfer::board_edit(ctx, edit, key)
}

fn job_target<'a>(
    ctx: &'a ControlContext,
    node: &str,
    job: &[u8],
) -> Result<(&'a crate::mesh_server::MeshServer, crate::jobs::JobId), Error> {
    if node.is_empty() || node != ctx.node_id {
        return Err(invalid("node_id"));
    }
    let id = job.try_into().map_err(|_| invalid("job_id"))?;
    let mesh = ctx
        .mesh
        .as_deref()
        .filter(|m| m.jobs_enabled())
        .ok_or_else(|| capability_missing(agora_protocol::handshake::JOB_V1))?;
    Ok((mesh, id))
}

/// The answer of `AgentKinds`: the kinds this node can start, and whether each one's program is installed. Its disk looks run with the
/// supervisor's lock let go; callers go through [`ControlContext::kinds_run`] (t-17716).
fn agent_kinds(ctx: &ControlContext) -> Vec<v1::AgentKind> {
    // ADR-0154: the kinds whose earlier conversations this node lists and continues (read under the same lock as the kinds).
    let (kinds, keeps, prompts) = {
        let sup = ctx.sup();
        let kinds = sup.kinds_unlooked();
        let keeps: std::collections::HashSet<_> = kinds
            .known()
            .filter(|k| sup.keeps_sessions(&k.kind))
            .map(|k| k.kind.clone())
            .collect();
        let prompts = kinds
            .known()
            .filter(|k| sup.accepts_prompt(&k.kind))
            .map(|k| k.kind.clone())
            .collect::<std::collections::HashSet<_>>();
        (kinds, keeps, prompts)
    };
    // t-17716: the programs are looked for on the disk with the lock let go: the mesh, the tick and every other command wait for it.
    kinds
        .look()
        .into_iter()
        .map(|k| {
            // ADR-0069: a bare file name, never a path (a manifest may name its program by path).
            let program = std::path::Path::new(&k.program)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            // ADR-0069 Amendment B: only for a kind that cannot start, the first fixed folder off the PATH that holds its
            // program; always one of the fixed strings, never a path the person chose.
            let found_outside = found_outside_for(
                k.installed,
                &k.program,
                crate::doctor::find_program_outside_path,
            );
            v1::AgentKind {
                found_outside,
                // ADR-0134 decision 4 (M3.10): the kind can launch in an account of its own here.
                accounts: k.accounts,
                // ADR-0150: the kind's manifest says how to read its replies.
                last_reply: k.last_reply,
                // ADR-0154: this node lists the kind's earlier conversations (`AgentSessions`) and continues a picked one.
                sessions: keeps.contains(&k.kind),
                system_prompt: prompts.contains(&k.kind)
                    && ctx
                        .events
                        .as_ref()
                        .and_then(|e| e.prompt_store())
                        .is_some_and(|s| s.on()),
                // ADR-0168: a terminal agent of the kind has a Chat view, read from its session file.
                transcript: k.transcript,
                // ADR-0166 Amendment A: the node would plan the kind's own update, and a check of it.
                self_update: k.self_update,
                update_check: k.update_check,
                // ADR-0199: how the kind takes an image, from its manifest's `[paste]`; empty when it says nothing.
                paste_image: k.paste_image,
                paste_image_prefix: k.paste_image_prefix,
                provider: k.provider,
                kind: k.kind,
                display_name: k.display_name,
                level: match k.level {
                    agora_core::IntegrationLevel::L0Generic => v1::IntegrationLevel::L0Generic,
                    agora_core::IntegrationLevel::L1Manifest => v1::IntegrationLevel::L1Manifest,
                    agora_core::IntegrationLevel::L2Acp => v1::IntegrationLevel::L2Acp,
                    agora_core::IntegrationLevel::L3Adapter => v1::IntegrationLevel::L3Adapter,
                } as i32,
                installed: k.installed,
                program,
                settings: k
                    .settings
                    .iter()
                    .map(|st| v1::LaunchSettingSpec {
                        id: st.id.clone(),
                        label: st.label.clone(),
                        values: st.values.clone(),
                        default_value: st.default.clone().unwrap_or_default(),
                    })
                    .collect(),
                launch_options: k
                    .launch_options
                    .iter()
                    .map(|o| v1::LaunchOption {
                        id: o.id.clone(),
                        label: o.label.clone(),
                        skips_permissions: o.skips_permissions,
                    })
                    .collect(),
            }
        })
        .collect()
}

fn run(ctx: &ControlContext, cmd: &Cmd, received: Instant) -> Result<v1::CommandOk, Error> {
    use v1::command_ok::Result as Ok_;
    // ADR-0104 O2: a node that is stopping runs nothing more; it is going offline.
    let Some(_running) = ctx.admit() else {
        return Err(Error::new(ErrorCode::NodeOffline).with("node_id", ctx.node_id.as_str()));
    };
    if matches!(
        cmd,
        Cmd::AgentKinds(_)
            | Cmd::AgentStart(_)
            | Cmd::AgentLaunch(_)
            | Cmd::AgentResume(_)
            | Cmd::AgentRestart(_)
            | Cmd::AgentPromptLaunch(_)
            | Cmd::AgentPromptReview(_)
    ) {
        ctx.reload_manifests();
    }
    match cmd {
        Cmd::ProjectList(_) => Ok(v1::CommandOk {
            result: Some(Ok_::ProjectList(v1::ProjectListResult {
                projects: ctx
                    .projects
                    .iter()
                    .map(|p| v1::ProjectSummary {
                        project_id: p.id.clone(),
                        name: p.name.clone(),
                    })
                    .collect(),
            })),
        }),
        // ADR-0169 Amendment A decision 2 (t-6269 S3d-3a): a flow's give on a shared project, as the hub carries it: this machine's
        // policy `flow`, then its own checks against the statement it kept (`hub_flow_give`). Never carried out as a person's dispatch,
        // and taken before a leader's give or hand-on, so one carried beside it is refused.
        Cmd::TaskDispatch(d) if d.flow_give.is_some() => ctx
            .mesh
            .as_ref()
            .ok_or_else(|| capability_missing(agora_protocol::handshake::FLOW_SHARED_V1))?
            .receive_flow_give(d),
        // t-3205 S11a: a leader's hand-on on a shared project, as the hub carries it: this machine's policy, then its own checks of the
        // grant (`hub_transfer`). Never carried out as the owner's.
        Cmd::TaskDispatch(d) if d.leader_transfer.is_some() => ctx
            .mesh
            .as_ref()
            .ok_or_else(|| {
                capability_missing(agora_protocol::handshake::TEAM_MOVE_ON_QUOTA_TARGET_V1)
            })?
            .receive_leader_transfer(cmd),
        // ADR-0155 slice 2 (t-2128 S8): a leader's give on a shared project, as the hub carries it: this machine's policy and rates, then
        // its own checks of the grant (`hub_give`). Never carried out as a person's dispatch.
        Cmd::TaskDispatch(d) if d.leader_give.is_some() => ctx
            .mesh
            .as_ref()
            .ok_or_else(|| {
                capability_missing(agora_protocol::handshake::TEAM_LEADER_GIVE_TARGET_V1)
            })?
            .receive_leader_give(d),
        Cmd::TaskDispatch(d) => task_dispatch(ctx, d),
        // ADR-0089 decision 4 (M3.3): an older page of an agent's conversation, from its transcript, as `chat.subscribe` shows it.
        Cmd::ChatHistory(h) => {
            let agent = AgentId::new(h.agent_id.clone());
            let known = ctx.sup().list().iter().any(|v| v.id == agent);
            // t-13780: one that ended before this node started has its file still.
            let ended = if known {
                None
            } else {
                ctx.ended_chat(&h.agent_id)
            };
            if !known && ended.is_none() {
                return Err(
                    Error::new(ErrorCode::AgentNotFound).with("agent_id", h.agent_id.as_str())
                );
            }
            // ADR-0168 (t-5520 S2c): a terminal agent's older pages are read from its session file (the node keeps no copy).
            let transcript = {
                let sup = ctx.sup();
                sup.list()
                    .into_iter()
                    .find(|v| v.id == agent && v.terminal)
                    .and_then(|v| sup.transcript_spec(&v.kind, &v.id))
            };
            let (entries, more) = match (transcript, ctx.terminal_chats.as_ref()) {
                (Some(_), Some(chats)) => chats
                    .page(&agent, h.before_entry_id, h.limit, crate::grants::now_ms())
                    .map_err(|reason| {
                        Error::new(ErrorCode::AgentTranscriptUnavailable).with("reason", reason)
                    })?,
                _ => match ended {
                    Some(started_ms) => {
                        ctx.chat
                            .history_ended(&agent, started_ms, h.before_entry_id, h.limit)
                    }
                    None => ctx.chat.history(&agent, h.before_entry_id, h.limit),
                },
            };
            Ok(v1::CommandOk {
                result: Some(Ok_::ChatHistory(v1::ChatHistoryResult {
                    entries,
                    more,
                    archive_version: Vec::new(),
                })),
            })
        }
        Cmd::ChatEarlierHistory(h) => {
            let agent = AgentId::new(h.agent_id.clone());
            let agents = ctx.sup().list();
            let Some(found) = agents.iter().find(|v| v.id == agent) else {
                return Err(
                    Error::new(ErrorCode::AgentNotFound).with("agent_id", h.agent_id.as_str())
                );
            };
            if found.terminal {
                return Err(Error::new(ErrorCode::ChatHistoryUnavailable));
            }
            if (h.before_entry_id == 0 && !h.archive_version.is_empty())
                || (h.before_entry_id != 0 && h.archive_version.len() != 32)
            {
                return Err(
                    Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "archive_version")
                );
            }
            let page = ctx.chat.earlier_history(&agent, h).map_err(Error::new)?;
            Ok(v1::CommandOk {
                result: Some(Ok_::ChatHistory(page)),
            })
        }
        Cmd::TaskAnchorConversationRead(h) => {
            if h.conversation_id.len() != 16 {
                return Err(
                    Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "conversation_id")
                );
            }
            let agent = AgentId::new(h.agent_id.clone());
            let agents = ctx.sup().list();
            let found = agents.iter().find(|view| view.id == agent).ok_or_else(|| {
                Error::new(ErrorCode::AgentNotFound).with("agent_id", h.agent_id.as_str())
            })?;
            if found.terminal {
                return Err(Error::new(ErrorCode::ChatHistoryUnavailable));
            }
            let page = ctx.chat.task_history(&agent, h).map_err(Error::new)?;
            Ok(v1::CommandOk {
                result: Some(Ok_::ChatHistory(page)),
            })
        }
        // ADR-0142: the list and a plan are read-only; an install arrives here only after its signature was verified where the hub's
        // command entered (`grants::agent_install_action`), or from the local socket, which is the owner.
        Cmd::AgentPackageList(_) | Cmd::AgentInstallPlan(_) | Cmd::AgentInstall(_) => {
            let installs = ctx
                .installs
                .as_ref()
                .ok_or_else(|| capability_missing(crate::agent_installs::CAPABILITY))?;
            Ok(v1::CommandOk {
                result: Some(match cmd {
                    Cmd::AgentPackageList(l) => Ok_::AgentPackageList(installs.packages(l.tree)?),
                    Cmd::AgentInstallPlan(p) => Ok_::AgentInstallPlan(installs.plan_result(p)?),
                    Cmd::AgentInstall(i) => Ok_::AgentInstallStarted(installs.start(i)?),
                    _ => return Err(capability_missing(crate::agent_installs::CAPABILITY)),
                }),
            })
        }
        // ADR-0166: a plan is the node's own (it reads the program's version); a run arrives here only after its signature was verified
        // where the hub's command entered (`grants::agent_self_update_action`), or from the local socket, which is the owner.
        // ADR-0171: a routed new folder or clone arrives here only after its signature was verified where the hub's command entered
        // (`grants::folder_action`), or from the local socket, which is the owner.
        Cmd::FolderCreate(_) | Cmd::RepoClone(_) | Cmd::RepoCloneCancel(_) => {
            let missing = || {
                capability_missing(if matches!(cmd, Cmd::FolderCreate(_)) {
                    crate::clones::FOLDER_CAPABILITY
                } else {
                    crate::clones::CLONE_CAPABILITY
                })
            };
            let clones = ctx.clones.as_ref().ok_or_else(missing)?;
            Ok(v1::CommandOk {
                result: Some(match cmd {
                    Cmd::FolderCreate(f) => Ok_::FolderCreate(clones.folder_create(f)?),
                    Cmd::RepoClone(r) => Ok_::RepoCloneStarted(clones.start(r)?),
                    Cmd::RepoCloneCancel(c) => {
                        clones.cancel(c)?;
                        Ok_::Empty(v1::Empty {})
                    }
                    _ => return Err(missing()),
                }),
            })
        }
        // ADR-0172: a routed connect arrives here only after its signature was verified where the hub's command entered
        // (`grants::github_connect_action`), or from the local socket, which is the owner. The plan and the disconnect are not signed.
        Cmd::ProjectGithubConnectPlan(_)
        | Cmd::ProjectGithubConnect(_)
        | Cmd::ProjectGithubDisconnect(_) => {
            let gh = ctx
                .gh_connect
                .as_ref()
                .ok_or_else(|| capability_missing(agora_protocol::handshake::GITHUB_GH_READ_V1))?;
            let origin = |folder: &std::path::Path| crate::git::origin_url(folder);
            let project = match cmd {
                Cmd::ProjectGithubConnectPlan(p) => p.project_id.as_str(),
                Cmd::ProjectGithubConnect(c) => c.project_id.as_str(),
                Cmd::ProjectGithubDisconnect(d) => d.project_id.as_str(),
                _ => "",
            };
            let here = crate::github::connect::Here {
                folders: ctx.project_folders(project),
                origin: &origin,
            };
            let api = crate::github::Http::new(std::sync::Arc::new(
                std::sync::atomic::AtomicBool::new(false),
            ));
            let gh_token = || crate::github::gh::Gh::find().token();
            let result = match cmd {
                Cmd::ProjectGithubConnectPlan(p) => Ok_::ProjectGithubConnectPlan(gh.plan(
                    p,
                    &here,
                    &api,
                    &gh_token,
                    crate::grants::now_ms(),
                )?),
                Cmd::ProjectGithubConnect(c) => {
                    let connected = gh.connect(c, &here, &api, &gh_token)?;
                    if let Some(events) = &ctx.events {
                        events.github_bindings_changed();
                    }
                    Ok_::ProjectGithubConnected(connected)
                }
                Cmd::ProjectGithubDisconnect(d) => {
                    if gh.disconnect(d)?.is_some() {
                        if let Some(events) = &ctx.events {
                            events.github_bindings_changed();
                        }
                    }
                    Ok_::Empty(v1::Empty {})
                }
                _ => {
                    return Err(capability_missing(
                        agora_protocol::handshake::GITHUB_GH_READ_V1,
                    ))
                }
            };
            Ok(v1::CommandOk {
                result: Some(result),
            })
        }
        Cmd::AgentVersions(_) => {
            let versions = ctx
                .agent_versions
                .as_ref()
                .ok_or_else(|| capability_missing(agora_protocol::handshake::AGENT_VERSIONS_V1))?;
            Ok(v1::CommandOk {
                result: Some(Ok_::AgentVersions(versions.list())),
            })
        }
        Cmd::RemoteAccess(r) => {
            let service = ctx
                .remote_access
                .as_ref()
                .ok_or_else(|| capability_missing(agora_protocol::handshake::REMOTE_ACCESS_V1))?;
            Ok(v1::CommandOk {
                result: Some(Ok_::RemoteAccess(
                    service.answer(r, crate::grants::now_ms())?,
                )),
            })
        }
        Cmd::RemoteProxy(r) => {
            let service = ctx
                .remote_proxy
                .as_ref()
                .ok_or_else(|| capability_missing(agora_protocol::handshake::REMOTE_PROXY_V1))?;
            Ok(v1::CommandOk {
                result: Some(Ok_::RemoteProxy(
                    service.answer(r, crate::grants::now_ms())?,
                )),
            })
        }
        Cmd::AgentSelfUpdatePlan(_) | Cmd::AgentSelfUpdate(_) => {
            let updates = ctx
                .self_updates
                .as_ref()
                .ok_or_else(|| capability_missing(crate::self_updates::CAPABILITY))?;
            Ok(v1::CommandOk {
                result: Some(match cmd {
                    Cmd::AgentSelfUpdatePlan(p) => {
                        Ok_::AgentSelfUpdatePlan(updates.plan_result(p)?)
                    }
                    Cmd::AgentSelfUpdate(u) => Ok_::AgentSelfUpdateStarted(updates.start(u)?),
                    _ => return Err(capability_missing(crate::self_updates::CAPABILITY)),
                }),
            })
        }
        // ADR-0019 Amendment A (t-601): checked here, whoever sent it (the hub or the local socket): a person's signature over this node
        // and this release, never the socket's own word.
        Cmd::NodeUpdate(u) => {
            ctx.updates
                .as_ref()
                .ok_or_else(|| capability_missing(crate::updates::CAPABILITY))?
                .start(u, crate::grants::now_ms())?;
            Ok(v1::CommandOk {
                result: Some(Ok_::Empty(v1::Empty {})),
            })
        }
        // ADR-0019 Amendment D (t-6297): checked here as an update is, whoever sent it (the hub or the local socket): a person's
        // signature over this node, never the socket's own word. Answered before the node stops.
        Cmd::NodeRestart(r) => {
            ctx.updates
                .as_ref()
                .ok_or_else(|| capability_missing(agora_protocol::handshake::NODE_RESTART_V1))?
                .restart(r, crate::grants::now_ms())?;
            Ok(v1::CommandOk {
                result: Some(Ok_::Empty(v1::Empty {})),
            })
        }
        Cmd::GithubActionStatuses(request) => {
            let statuses = ctx
                .github_actions
                .as_ref()
                .ok_or_else(|| capability_missing(agora_protocol::handshake::GITHUB_ACTIONS_V1))?
                .statuses(request)?;
            Ok(v1::CommandOk {
                result: Some(Ok_::GithubActionStatuses(statuses)),
            })
        }
        Cmd::GithubActionExecute(request) => {
            let missing = || capability_missing(agora_protocol::handshake::GITHUB_ACTIONS_V1);
            let receipt = ctx.github_actions.as_ref().ok_or_else(missing)?.execute(
                &ctx.node_id,
                request,
                ctx.approvals.as_deref().ok_or_else(missing)?,
            )?;
            Ok(v1::CommandOk {
                result: Some(Ok_::GithubActionDelivery(receipt)),
            })
        }
        Cmd::GithubActionPrepare(request) => {
            let prepared = ctx
                .github_actions
                .as_ref()
                .ok_or_else(|| {
                    capability_missing(agora_protocol::handshake::GITHUB_ACTION_PREPARE_V1)
                })?
                .prepare(&ctx.node_id, request)?;
            Ok(v1::CommandOk {
                result: Some(Ok_::GithubPreparedAction(prepared)),
            })
        }
        Cmd::GithubPollNow(poll) => {
            ctx.events
                .as_ref()
                .ok_or_else(|| capability_missing(agora_protocol::handshake::GITHUB_TRACKING_V1))?
                .github_refresh(poll)?;
            Ok(v1::CommandOk {
                result: Some(Ok_::Empty(v1::Empty {})),
            })
        }
        // A mesh message another node's agent sent (ADR-0031): only the hub hands one over, with `origin` from the sending link's
        // certificate, and the uplink delivers it where the hub's commands enter (t-3086, threat model T13). From the local socket a
        // process of this node's user could name any origin (`hub/board`, `hub/quota`, another node's agent), so it is refused here.
        Cmd::MeshPost(_) => Err(capability_missing("mesh.post.local")),
        // ADR-0039 amendment B: only the hub asks for this, and the uplink answers it where the hub's commands enter; from the
        // local socket it would hand this node's board work to nobody.
        Cmd::BoardJoin(_) => Err(capability_missing("board.join.local")),
        Cmd::BoardJoinV2(_) | Cmd::BoardJoinCommit(_) => Err(capability_missing("board.join.v2")),
        Cmd::LocalTaskReviewRead(q) => {
            let mesh = ctx.mesh.as_ref().ok_or_else(|| {
                capability_missing(agora_protocol::handshake::BOARD_LOCAL_REVIEW_V1)
            })?;
            let mut report = mesh.local_review_report(q)?;
            report.summary = ctx.chat.redact_text(&report.summary);
            for reference in &mut report.refs {
                *reference = ctx.chat.redact_text(reference);
            }
            Ok(v1::CommandOk {
                result: Some(Ok_::TaskReviewReport(report)),
            })
        }
        Cmd::LocalTaskReviewDecide(q) => {
            let mesh = ctx.mesh.as_ref().ok_or_else(|| {
                capability_missing(agora_protocol::handshake::BOARD_LOCAL_REVIEW_V1)
            })?;
            let grants = ctx.local_review_grants.as_ref().ok_or_else(|| {
                capability_missing(agora_protocol::handshake::BOARD_LOCAL_REVIEW_V1)
            })?;
            let now = crate::grants::now_ms();
            let reviewer = grants.local_review_decision(q, now)?;
            grants.gate(cmd, now)?;
            mesh.local_review_decide(q, reviewer, now)?;
            Ok(v1::CommandOk {
                result: Some(Ok_::Empty(v1::Empty {})),
            })
        }
        // ADR-0109: only the hub delivers a durable handoff; the uplink takes it where the hub's commands enter, once negotiated
        // and under the node's grant policy. A local client cannot add an entry to an agent's durable inbox.
        Cmd::DeliverTaskAcceptanceNotice(_) => Err(capability_missing(
            agora_protocol::handshake::TASK_ACCEPTANCE_NOTICE_V1,
        )),
        Cmd::DeliverTaskHandoff(_) => Err(capability_missing(
            agora_protocol::handshake::TASK_HANDOFF_V1,
        )),
        // Grants are made and judged where the hub's commands enter the node; the local socket has no use for them
        // (the person at this machine is not routed through the hub, ADR-0041).
        Cmd::GrantCreate(_) | Cmd::GrantList(_) | Cmd::GrantRevoke(_) => {
            Err(Error::new(ErrorCode::ProtocolCapabilityMissing).with("capability", "grants.local"))
        }
        Cmd::AgentKinds(_) => {
            let kinds = ctx.kinds_run.ask(|| agent_kinds(ctx));
            Ok(v1::CommandOk {
                result: Some(Ok_::AgentKinds(v1::AgentKindsResult {
                    kinds: kinds.to_vec(),
                })),
            })
        }
        Cmd::AgentList(l) => {
            // Only this node's agents: a node answers for itself (the hub merges across nodes).
            if !l.node_id.is_empty() && l.node_id != ctx.node_id {
                return Err(Error::new(ErrorCode::NodeOffline).with("node_id", l.node_id.as_str()));
            }
            // #1120: the agents an earlier process of this node ran that ended and are still kept (ADR-0060), read before the
            // supervisor's lock is taken (never both at once). Listed as that process listed them: stopped, in their folder.
            let kept = ctx
                .ledger
                .as_ref()
                .map(|l| l.ended(crate::daemon::now_ms()))
                .unwrap_or_default();
            // ADR-0107: the agents it found interrupted and still offers (oldest id first), read before the lock as well.
            let found = ctx
                .ledger
                .as_ref()
                .map(|l| l.interrupted())
                .unwrap_or_default();
            // One lock for the whole answer (the mutex is not reentrant).
            let sup = ctx.sup();
            let views = sup.list();
            // An id the supervisor holds (one being resumed or started again) is listed from the supervisor only. Whether Resume is
            // offered is decided here, under the lock, as the node's announcement decides it.
            let interrupted: Vec<(crate::ledger::Entry, bool)> = found
                .into_iter()
                .filter(|e| !views.iter().any(|v| v.id.as_str() == e.agent_id))
                .map(|e| {
                    let resumable = sup.offers_resume(&e);
                    (e, resumable)
                })
                .collect();
            let earlier: Vec<v1::AgentSummary> = kept
                .into_iter()
                .filter(|e| !views.iter().any(|v| v.id.as_str() == e.agent_id))
                .map(|e| v1::AgentSummary {
                    state: crate::ledger::proto_state(&e.last_state) as i32,
                    agent_id: e.agent_id,
                    kind: e.kind,
                    worktree_id: e.folder,
                    terminal_id: String::new(),
                    running: false,
                    restarts: 0,
                })
                .collect();
            let mut agents: Vec<v1::AgentSummary> = earlier
                .into_iter()
                .chain(views.into_iter().map(|v| {
                    let has_terminal = sup.terminal(&v.id).is_some();
                    v1::AgentSummary {
                        agent_id: v.id.as_str().to_string(),
                        kind: v.kind,
                        state: match v.state {
                            agora_core::AgentState::Working => v1::AgentState::Working,
                            agora_core::AgentState::Blocked => v1::AgentState::Blocked,
                            agora_core::AgentState::Idle => v1::AgentState::Idle,
                            agora_core::AgentState::Done => v1::AgentState::Done,
                            agora_core::AgentState::Unknown => v1::AgentState::Unspecified,
                        } as i32,
                        worktree_id: v.worktree.to_string_lossy().into_owned(),
                        terminal_id: if has_terminal {
                            terminal_id_of(&v.id)
                        } else {
                            String::new()
                        },
                        running: v.running,
                        restarts: v.restarts,
                    }
                }))
                .collect();
            // One list in id order (`agent-2` before `agent-10`), whether a row comes from the ledger or the supervisor (#1122 review).
            agents.sort_by_key(|a| {
                (
                    crate::ledger::id_number(&a.agent_id).unwrap_or(u64::MAX),
                    a.agent_id.clone(),
                )
            });
            drop(sup);
            // Each row is the `AgentInterrupted` the node announces for it (the same builder), built after the lock is released: whether
            // its process still runs is a look at the system.
            let interrupted = interrupted
                .iter()
                .map(|(e, resumable)| e.interrupted_event(*resumable))
                .collect();
            Ok(v1::CommandOk {
                result: Some(Ok_::AgentList(v1::AgentListResult {
                    agents,
                    interrupted,
                })),
            })
        }
        Cmd::WorkspaceQuery(q) => {
            if q.operation == "history_at" {
                if !matches!(q.path.len(), 40 | 64)
                    || !q
                        .path
                        .bytes()
                        .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
                {
                    return Err(invalid("workspace.path"));
                }
                let id = q
                    .workspace_id
                    .strip_prefix("directory:")
                    .unwrap_or(&q.workspace_id);
                let wt = agent_worktree(ctx, id)?;
                return read_git_log(
                    ctx.node_id.as_str(),
                    received + git::WINDOW_LOG_TIME,
                    &wt,
                    q.limit,
                    Some(&q.path),
                );
            }
            let path = q
                .workspace_id
                .strip_prefix("directory:")
                .ok_or_else(|| invalid("workspace_id"))?
                .to_string();
            let cmd = match q.operation.as_str() {
                "list" => Cmd::FilesList(v1::FilesList {
                    worktree_id: path,
                    path: q.path.clone(),
                }),
                "read" => Cmd::FilesRead(v1::FilesRead {
                    worktree_id: path,
                    path: q.path.clone(),
                }),
                "diff" => Cmd::GitDiff(v1::GitDiff {
                    worktree_id: path,
                    path: if q.path.is_empty() {
                        ".".into()
                    } else {
                        q.path.clone()
                    },
                }),
                "status" => Cmd::GitStatus(v1::GitStatus { worktree_id: path }),
                "history" => Cmd::GitLog(v1::GitLog {
                    worktree_id: path,
                    limit: q.limit,
                }),
                _ => return Err(invalid("workspace.operation")),
            };
            execute_received(ctx, &cmd, received)
        }
        Cmd::DirectoryInspect(d) => {
            let registered = ctx
                .projects
                .iter()
                .any(|p| p.id == d.path || p.name == d.path);
            let path =
                if registered || (!Path::new(&d.path).is_dir() && !d.path.contains(['/', '\\'])) {
                    resolve_project(ctx, &d.path)?
                        .root
                        .to_string_lossy()
                        .into_owned()
                } else {
                    d.path.clone()
                };
            let (mut info, _) =
                crate::directory::inspect(&path, &ctx.node_id, d.create_project_id)?;
            info.previous_project_id = ctx
                .directories
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .previous(&info);
            Ok(v1::CommandOk {
                result: Some(Ok_::DirectoryInfo(info)),
            })
        }
        Cmd::DirectoryList(d) => {
            // The same folders a launch refuses stay out of the listing (ADR-0053); `node_home` is the folder the worktrees are in.
            // The scope is compared with the listed folder by prefix in `std::fs::canonicalize`'s spelling: when it cannot be
            // canonicalized the listing is refused rather than compared with a raw path that would never match (fail closed).
            let canon = |p: &Path| std::fs::canonicalize(p).map_err(|_| invalid("directory.path"));
            let worktrees = canon(&ctx.worktree_root)?;
            let node_home = worktrees
                .parent()
                .map_or_else(|| worktrees.clone(), Path::to_path_buf);
            let home = match crate::usage_files::home_dir() {
                Some(h) => Some(canon(&h)?),
                None => None,
            };
            let scope = crate::directory::ListScope {
                home: home.as_deref(),
                node_home: &node_home,
                worktree_root: &worktrees,
                budget: LIST_BUDGET,
            };
            Ok(v1::CommandOk {
                result: Some(Ok_::DirectoryEntries(crate::directory::list(
                    &d.path, &scope,
                )?)),
            })
        }
        Cmd::WorkspacesList(_) | Cmd::WorkspacesClean(_) => workspaces_command(ctx, cmd),
        // ADR-0134 decision 4 (M3.10): the owner's accounts for a kind (its signature checked where the hub's command entered).
        Cmd::AgentAccounts(q) => Ok(v1::CommandOk {
            result: Some(Ok_::AgentAccounts(agent_accounts(ctx, &q.kind)?)),
        }),
        // ADR-0154: a kind's earlier conversations in a folder, only at the owner's signature, verified here and nowhere else (so the
        // local socket is held to it too, and a routed one spends its nonce once).
        Cmd::AgentPromptLaunch(q) => {
            let a = q.launch.as_ref().ok_or_else(|| invalid("agent.launch"))?;
            let word = q.prompt.as_ref().ok_or_else(|| invalid("agent.prompt"))?;
            let store = ctx
                .events
                .as_ref()
                .and_then(|e| e.prompt_store())
                .ok_or_else(|| invalid("agent.prompt"))?;
            let grants = super::sessions::grants(ctx)?;
            let (revision, text) = store
                .checked_prompt(grants, word, &a.project_id, &a.kind, false)
                .ok_or_else(|| invalid("agent.prompt"))?;
            grants.prompt_launch_action(a, &revision, crate::grants::now_ms())?;
            if !ctx.sup().accepts_prompt(&a.kind)
                || ctx.ledger.is_none()
                || a.separate_worktree
                || !a.resume_session_id.is_empty()
            {
                return Err(invalid("agent.prompt"));
            }
            store
                .pin_prompt(&revision, word)
                .map_err(|_| invalid("agent.prompt"))?;
            let started = launch_checked(ctx, a, None, &mut None, None, Some((revision, text)))?;
            Ok(v1::CommandOk {
                result: Some(Ok_::AgentLaunch(started)),
            })
        }
        Cmd::AgentRestart(q) => {
            super::sessions::grants(ctx)?.restart_action(q, crate::grants::now_ms())?;
            let id = AgentId::new(q.agent_id.clone());
            let plan = super::sessions::restart_plan(ctx, &ctx.sup(), &id)?;
            let Some(signed) = &q.plan else {
                return Ok(v1::CommandOk {
                    result: Some(Ok_::AgentRestartPlan(plan)),
                });
            };
            if &plan != signed || (!q.new_session && plan.session_id.is_empty()) {
                return Err(invalid("agent.restart"));
            }
            start_reviewed(ctx, id, plan, signed, q.new_session, None)
        }
        Cmd::AgentPromptReview(q) => {
            let grants = super::sessions::grants(ctx)?;
            grants.prompt_review_action(q, crate::grants::now_ms())?;
            let bad = || invalid("agent.prompt");
            let id = AgentId::new(q.agent_id.clone());
            let e = ctx
                .ledger
                .as_ref()
                .and_then(|l| l.get(id.as_str()))
                .ok_or_else(bad)?;
            let store = ctx
                .events
                .as_ref()
                .and_then(|e| e.prompt_store())
                .ok_or_else(bad)?;
            let Some(signed) = &q.plan else {
                let details = store.review_prompt(grants, &e, None).ok_or_else(bad)?;
                return Ok(v1::CommandOk {
                    result: Some(Ok_::AgentPromptDetails(details)),
                });
            };
            let plan = super::sessions::restart_plan(ctx, &ctx.sup(), &id)?;
            if &plan != signed
                || e.prompt_revision != plan.prompt_revision
                || e.kind != plan.kind
                || e.project_id != plan.project_id
            {
                return Err(bad());
            }
            let details = store
                .review_prompt(grants, &e, Some(&q.replacement_revision))
                .ok_or_else(bad)?;
            start_reviewed(
                ctx,
                id,
                plan,
                signed,
                true,
                Some((details.replacement_revision, details.replacement_text)),
            )
        }
        Cmd::AgentSessions(q) => {
            super::sessions::grants(ctx)?.sessions_action(q, crate::grants::now_ms())?;
            Ok(v1::CommandOk {
                result: Some(Ok_::AgentSessions(super::sessions::agent_sessions(ctx, q)?)),
            })
        }
        // ADR-0155: the owner's team commands, for a project this node alone writes (`capability_missing` until the writer is on).
        Cmd::TeamRoleSet(_) | Cmd::TeamUnbind(_) | Cmd::SpecialistRequest(_) => {
            super::team::team_command(ctx, cmd)
        }
        // ADR-0155 slice 2 (t-2128 S2b): the owner's grant to a project's leader, on the board this node writes (it offers no
        // `team.leader_give.v1` to its hub yet: until then only its own control socket brings one).
        Cmd::TeamGrantSet(_) => super::team::team_command(ctx, cmd),
        // ADR-0169 (t-6003 S3b-2): the owner's flow on the board this node writes, from its own control socket or, through the hub,
        // from the owner's window (it offers `flow.v1` while its mesh writes teams, S3b-3c).
        // ADR-0185: refused outright until the capability is advertised (`flow::SPECIALISTS_ENABLED`, step 14).
        Cmd::SpecialistFlowEnable(_) if !super::flow::SPECIALISTS_ENABLED => Err(
            capability_missing(agora_protocol::handshake::FLOW_SPECIALISTS_V1),
        ),
        Cmd::FlowEnable(_) | Cmd::FlowStop(_) | Cmd::SpecialistFlowEnable(_) => {
            super::flow::flow_command(ctx, cmd)
        }
        // ADR-0156 slice 3 (t-3205 S5): the owner's transfer of a card on this node's own board. A transfer on the hub's shared board
        // is the hub's (it probes the target's node first, below).
        Cmd::TaskTransfer(t) => super::transfer::task_transfer(ctx, t),
        // ADR-0163 (t-6186): the owner's edit of a card on this node's own board (the shared board's is the hub's).
        Cmd::BoardEdit(e) => super::transfer::board_edit(ctx, e, ""),
        // ADR-0163 (t-6381, #1279): a window's read of a card on this node's own board (the shared board's is the hub's).
        Cmd::TaskRead(r) => super::transfer::task_read(ctx, r),
        // ADR-0156 slice 3 (t-3205 S6): the owner's Take back of a card on this node's own board (the shared board's is the hub's).
        Cmd::TaskTakeBack(t) => super::transfer::task_take_back(ctx, t),
        // t-3205 S11a: a probe for a leader's hand-on is checked as its dispatch is, before it looks or fetches.
        Cmd::TaskCheckpointProbe(p) if p.leader_transfer.is_some() => ctx
            .mesh
            .as_ref()
            .ok_or_else(|| {
                capability_missing(agora_protocol::handshake::TEAM_MOVE_ON_QUOTA_TARGET_V1)
            })?
            .receive_leader_transfer(cmd),
        // ADR-0156 slice 3 (t-3205 S8b): the hub's look at a checkpoint in the checkout of an agent of this node, before it hands a
        // shared-board task on to it. Read only.
        Cmd::TaskCheckpointProbe(p) => super::transfer::task_checkpoint_probe(ctx, p),
        // ADR-0155 slice 2 (t-2128 S7b, agora-ac's F1, threat model T118): the hub's statement of a shared project's team is taken
        // only where the hub's commands enter (the uplink, `MeshServer::take_team_statement`). From the local socket any process of
        // this node's user could move the versions this node keeps, so it is refused here, as `MeshPost` is.
        Cmd::TeamStatement(_) => Err(capability_missing("team.statement.local")),
        // ADR-0156 slice 1 (t-2154): the owner's signed quota groups, checked and kept only while this machine's
        // `quota.share_to_projects` is on (a missing capability otherwise). The same word with a fresh nonce answers `empty` again; a byte-identical retry gets `empty` only through its idempotency key (its nonce is spent).
        Cmd::QuotaGroupSet(q) => {
            let groups = ctx
                .quota_groups
                .as_ref()
                .ok_or_else(|| capability_missing(agora_protocol::handshake::QUOTA_ROUTES_V1))?;
            groups.set(q, crate::grants::now_ms())?;
            Ok(v1::CommandOk {
                result: Some(Ok_::Empty(v1::Empty {})),
            })
        }
        Cmd::QuotaGroupClear(q) => {
            let groups = ctx
                .quota_groups
                .as_ref()
                .ok_or_else(|| capability_missing(agora_protocol::handshake::QUOTA_ROUTES_V1))?;
            groups.clear(q, crate::grants::now_ms())?;
            Ok(v1::CommandOk {
                result: Some(Ok_::Empty(v1::Empty {})),
            })
        }
        // ADR-0150: the agent's last reply, read from the session file its usage reader bound to the run (never the screen).
        Cmd::AgentLastReply(q) => {
            let files = ctx
                .reply_files
                .as_ref()
                .ok_or_else(|| capability_missing(agora_protocol::handshake::LAST_REPLY_V1))?;
            let agent = AgentId::new(q.agent_id.as_str());
            let (kind, spec) = {
                let sup = ctx.sup();
                let kind = sup
                    .list()
                    .into_iter()
                    .find(|v| v.id == agent)
                    .map(|v| v.kind)
                    .ok_or_else(|| {
                        Error::new(ErrorCode::AgentNotFound).with("agent_id", q.agent_id.as_str())
                    })?;
                let spec = sup.reply_spec(&kind);
                (kind, spec)
            };
            let spec = spec.ok_or_else(|| {
                Error::new(ErrorCode::AgentReplyUnsupported).with("kind", kind.as_str())
            })?;
            let reply = crate::last_reply::read(&files.of(&agent), &spec).ok_or_else(|| {
                Error::new(ErrorCode::AgentNoReply).with("agent_id", q.agent_id.as_str())
            })?;
            Ok(v1::CommandOk {
                result: Some(Ok_::AgentLastReply(v1::AgentLastReplyResult {
                    text: reply.text,
                    cut: reply.cut,
                    at_ms: reply.at_ms.unwrap_or(0),
                })),
            })
        }
        Cmd::AgentDefaultLogin(q) => {
            let probe = ctx
                .default_login
                .as_ref()
                .ok_or_else(|| capability_missing(agora_protocol::handshake::DEFAULT_LOGIN_V1))?;
            probe.authorize(q)?;
            ctx.reload_manifests();
            if q.kind.is_empty() {
                return Ok(v1::CommandOk {
                    result: Some(Ok_::AgentDefaultLogin(v1::AgentDefaultLoginResult {
                        tools: ctx.sup().default_login_tools(),
                        ..Default::default()
                    })),
                });
            }
            let (spec, generation) = {
                let sup = ctx.sup();
                (
                    sup.default_login_spec(&q.kind),
                    sup.account_store()
                        .map(|s| s.generation())
                        .unwrap_or_default(),
                )
            };
            let login = probe.read(&q.kind, spec, generation);
            Ok(v1::CommandOk {
                result: Some(Ok_::AgentDefaultLogin(v1::AgentDefaultLoginResult {
                    status: wire_account_status(login.status) as i32,
                    email: login.email.unwrap_or_default(),
                    tools: Vec::new(),
                })),
            })
        }
        Cmd::AgentLaunch(a) => {
            // ADR-0154 decision 3: a start that picked an earlier conversation, only at the owner's `directory-action-v6` signature,
            // verified here and nowhere else (the local socket's unsigned path never takes one; a routed one spends its nonce once).
            if !a.resume_session_id.is_empty() {
                super::sessions::grants(ctx)?.directory_action(cmd, crate::grants::now_ms())?;
            }
            let mut needs = None;
            match launch_in_folder(ctx, a, None, &mut needs) {
                Ok(r) => Ok(v1::CommandOk {
                    result: Some(Ok_::AgentLaunch(r)),
                }),
                Err(e) => {
                    if let Some(n) = needs {
                        super::sign_in::keep(ctx, a, n);
                    }
                    Err(e)
                }
            }
        }
        // t-606: the owner signs a pending sign-in's agent in (its signature checked where the hub's command entered).
        Cmd::AgentSignIn(s) => Ok(v1::CommandOk {
            result: Some(Ok_::AgentSignInAccepted(super::sign_in::sign_in(ctx, s)?)),
        }),
        Cmd::AgentResume(a) => {
            // A person pressed Resume: they are there and can say what they want, so no "carry on" message (ADR-0060 Amendment A).
            resume_agent_by_person(ctx, &a.agent_id, a.new_session).map(|r| v1::CommandOk {
                result: Some(Ok_::AgentLaunch(r)),
            })
        }
        Cmd::AgentStart(a) => {
            if !a.worktree_id.is_empty() {
                return Err(capability_missing("agent.start.existing_worktree"));
            }
            let project = resolve_project(ctx, &a.project_id)?;
            let n = ctx.names.fetch_add(1, Ordering::SeqCst);
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            let req = StartRequest {
                kind: a.kind.clone(),
                checkout: project.root.clone(),
                worktree_root: ctx.worktree_root.clone(),
                name: format!("{}-{stamp:x}{n}", a.kind),
                base: None,
            };
            let requested = crate::launch_options::Requested {
                ids: a.launch_options.clone(),
                confirmed: a.confirmed_launch_options.clone(),
                // ADR-0066: from this machine's own socket only (the hub's path refuses a start with settings).
                settings: a
                    .settings
                    .iter()
                    .map(|st| (st.id.clone(), st.value.clone()))
                    .collect(),
            };
            // t-5903: the start in steps, so the supervisor's lock is not held while git runs (the checkout found, then the agent's
            // worktree made: about half of a start's 75 ms, measured by `agora-bench pipeline`), nor (t-6088 B) while the agent's
            // process is spawned. The lock is held again from the put-back until the start is answered, as before.
            let checkout = crate::supervisor::start_checkout(&req.checkout);
            wait_for_host(ctx, &a.kind);
            let prepared = ctx.sup().prepare_start(&req, checkout, &requested);
            let p = prepared.map_err(sup_err)?;
            let made = p.make_worktree();
            let prepared = ctx.sup().prepare_launch(p, made);
            // A refusal's worktree is given back after the lock is let go (git again), and its process ended.
            let mut launch = prepared.map_err(|failed| sup_err(failed.undo()))?;
            // t-6088 B: a terminal agent's process, or an adapter agent's adapter with its handshake (B2), started without the lock.
            let spawned = launch.spawn();
            let mut sup = ctx.sup();
            let id = match sup.put_back(launch, spawned, Instant::now()) {
                Ok(id) => id,
                Err(failed) => {
                    drop(sup);
                    return Err(sup_err(failed.undo()));
                }
            };
            let view = sup.list().into_iter().find(|v| v.id == id);
            let launch = view.as_ref().map(launch_of).unwrap_or_default();
            let worktree = view
                .as_ref()
                .map(|v| v.worktree.to_string_lossy().into_owned())
                .unwrap_or_default();
            let branch = view.as_ref().map(|v| v.branch.clone()).unwrap_or_default();
            let has_terminal = sup.terminal(&id).is_some();
            let prompt_term = if !a.prompt.is_empty() {
                sup.terminal(&id).and_then(|h| h.input_handle().ok())
            } else {
                None
            };
            let session = sup.session_of(&id);
            drop(sup);
            // P2-16: under a policy that refuses skipping, the agent's first reports are judged by the tick before it is announced;
            // waited for here, off the supervisor's lock (never in the tick), at most `FIRST_REPORT_WAIT`.
            crate::supervisor::await_first_reports(&ctx.supervisor, &id).map_err(sup_err)?;
            if let Some(ev) = &ctx.events {
                ev.held_at_start(&ctx.supervisor, &id);
                ev.agent_launched_with(
                    &id,
                    &project.id,
                    &ctx.node_id,
                    &project.root,
                    std::path::Path::new(&worktree),
                    &branch,
                    &a.kind,
                    has_terminal,
                    &launch,
                    view.as_ref().and_then(|v| v.run_id),
                );
                ev.say_session_after_start(&ctx.supervisor, &id, session.as_ref());
            }
            if !a.prompt.is_empty() {
                if let Some(control) = prompt_term {
                    // On the terminal's input line, so a program that does not read yet never holds the start call (as a dispatch
                    // paste); an agent that ended before reading it shows as ended, as before. A new terminal's line is empty, so it
                    // is never full here.
                    let prompt = a.prompt.clone();
                    ctx.sup().prompt_typing_begin(&id);
                    let typing = PromptTyping(Arc::clone(&ctx.supervisor), id.clone());
                    let _ = control.then(prompt.len(), move |c| {
                        // Letters typed meanwhile keep the Enter back: the text stands in the box, for the person at that terminal.
                        typing.type_in(c, &prompt, None, None);
                    });
                } else if !has_terminal {
                    let _ = submit_to_adapter(ctx, ctx.sup(), &id, &a.prompt, |_| {});
                }
            }
            ctx.wake_git();
            Ok(v1::CommandOk {
                result: Some(Ok_::AgentStart(v1::AgentStartResult {
                    terminal_id: if has_terminal {
                        terminal_id_of(&id)
                    } else {
                        String::new()
                    },
                    agent_id: id.as_str().to_string(),
                    worktree_id: worktree,
                })),
            })
        }
        Cmd::JobCancel(q) => {
            let (mesh, id) = job_target(ctx, &q.node_id, &q.job_id)?;
            mesh.cancel_job(id)?;
            Ok(v1::CommandOk {
                result: Some(Ok_::Empty(v1::Empty {})),
            })
        }
        Cmd::JobTailRead(q) => {
            let (mesh, id) = job_target(ctx, &q.node_id, &q.job_id)?;
            Ok(v1::CommandOk {
                result: Some(Ok_::JobTail(mesh.job_tail(id)?)),
            })
        }
        Cmd::AgentStop(a) => {
            let id = AgentId::new(a.agent_id.clone());
            // ADR-0057: its helpers (and theirs) first, when asked; found before the parent stops.
            let helpers = match (&ctx.spawn, a.stop_helpers) {
                (Some(s), true) => {
                    // ADR-0119: its helpers on other machines stop too.
                    s.release_remote(&id, true);
                    s.running_helpers(&id)
                }
                _ => Vec::new(),
            };
            // t-6088 B3: an agent whose process is starting just now without the lock (a resume) is stopped once that process is its
            // own, so the session ledger records it ended only after its process is collected; waited for without the lock, bounded.
            wait_while_starting(ctx, &id);
            // t-6088: the supervisor is let go before the agent's process ends (an adapter's stop takes up to 6 s), so no other command
            // waits behind it; the guard is this statement's alone.
            let stopped_now = ctx.sup().stop_unless_late(&id);
            // ADR-0060: an interrupted agent whose process outlived the node is stopped by ending exactly that process.
            if let (Err(SupervisorError::NotFound(_)), Some(ledger)) = (&stopped_now, &ctx.ledger) {
                // Also when its old process has ended since it was announced still running: the stop then signals nothing and
                // only says it is interrupted without a process, so Resume and Start again are offered again.
                if ledger.get(&a.agent_id).is_some_and(|e| e.interrupted()) {
                    let mut answer = stop_survivor(ctx, ledger, &a.agent_id);
                    // Its helpers that outlived the node too, and theirs, when asked (ADR-0057). One that cannot be ended keeps none
                    // of the others running: the first refusal is the answer once each was tried.
                    if a.stop_helpers {
                        let mut todo = vec![a.agent_id.clone()];
                        let mut seen = std::collections::HashSet::new();
                        while let Some(parent) = todo.pop() {
                            for h in ledger.interrupted() {
                                if h.parent_agent_id == parent && seen.insert(h.agent_id.clone()) {
                                    if h.process().is_some() {
                                        answer =
                                            answer.and(stop_survivor(ctx, ledger, &h.agent_id));
                                    }
                                    todo.push(h.agent_id);
                                }
                            }
                        }
                    }
                    return answer.map(|()| ok_empty());
                }
            }
            // ADR-0210: one a pause stopped before the node restarted waits in the ledger alone; this stop is a no to its going on.
            if let (Err(SupervisorError::NotFound(_)), Some(ledger)) = (&stopped_now, &ctx.ledger) {
                if ledger
                    .get(&a.agent_id)
                    .is_some_and(|e| e.paused().is_some())
                {
                    ledger.end_by_request(id.as_str(), crate::daemon::now_ms());
                    if let Some(mesh) = &ctx.mesh {
                        mesh.forget_paused(&id);
                    }
                    return Ok(ok_empty());
                }
            }
            // t-6413 (ADR-0167 Amendment B decisions 2 and 3): an agent the supervisor no longer holds (after a node's restart) but
            // the mesh keeps dormant for mail: a person's stop drops it, and the ledger keeps the no, so it is never resumed.
            if let (Err(SupervisorError::NotFound(_)), Some(mesh)) = (&stopped_now, &ctx.mesh) {
                if mesh.is_dormant(&id) {
                    if let Some(ledger) = &ctx.ledger {
                        ledger.end_by_request(id.as_str(), crate::daemon::now_ms());
                    }
                    mesh.forget_dormant(&id);
                    return Ok(ok_empty());
                }
            }
            let (events, ending) = stopped_now.map_err(sup_err)?;
            // t-14149: on disk before the wait below, so a node that ends meanwhile leaves the stop to the next one. The helpers too: one
            // that cannot be stopped below keeps the mark, and the next start ends it, as the person asked.
            if let Some(ledger) = &ctx.ledger {
                let asked: Vec<&str> = std::iter::once(&id)
                    .chain(&helpers)
                    .map(AgentId::as_str)
                    .collect();
                ledger.ask_stop(&asked, crate::daemon::now_ms());
            }
            ending.finish();
            let mut stopped = vec![(id, events)];
            for h in helpers {
                // t-6088 B1c: a helper whose adapter is starting is put back (or, its parent now stopped, ended) first.
                wait_while_starting(ctx, &h);
                // One that ended meanwhile is simply not stopped again. Its ending runs with the lock let go, as the parent's.
                // One whose keeper is late stays as it is, listed and marked above (ADR-0202 decision 1).
                let helper = ctx.sup().stop_unless_late(&h);
                if let Ok((events, ending)) = helper {
                    ending.finish();
                    stopped.push((h, events));
                }
            }
            for (id, events) in stopped {
                // t-6413: a person's stop of an agent whose run had already ended by itself is a no to its resume for mail: the
                // ledger keeps it (a node's restart restores no dormant agent from it), and its dormant inbox goes now.
                if let Some(ledger) = &ctx.ledger {
                    ledger.end_by_request(id.as_str(), crate::daemon::now_ms());
                }
                stopped_on_request(ctx, &id, &events);
            }
            Ok(ok_empty())
        }
        Cmd::AgentPromptBound(_) | Cmd::AgentPromptBoundStatus(_) => {
            super::bound_prompt::execute(ctx, cmd)
        }
        Cmd::AgentAttach(a) => images::upload(ctx, a),
        Cmd::AgentPrompt(a) => {
            pausing::takes_prompt(ctx, &a.agent_id)?;
            images::prompt(ctx, a, &|| ())
        }
        // ADR-0058: the user's own switch; the supervisor refuses a terminal agent, an adapter without the switch and an id the
        // agent did not offer.
        // The adapter's answer is waited for after the supervisor's lock is let go (`AdapterCall::run`).
        Cmd::AgentSetMode(a) => {
            let id = AgentId::new(a.agent_id.clone());
            let (prepared, twins) = {
                let sup = ctx.sup();
                let prepared =
                    sup.prepare_set_option(&id, agora_adapters::host::OptionKind::Mode, &a.mode);
                (prepared, sup.mode_config_ids(&id))
            };
            let mut settles = vec![(SkipKind::Mode, "mode".to_string())];
            settles.extend(twins.into_iter().map(|c| (SkipKind::Config, c)));
            switch(ctx, &id, &settles, prepared)
        }
        Cmd::AgentSetModel(a) => {
            let id = AgentId::new(a.agent_id.clone());
            let prepared = ctx.sup().prepare_set_option(
                &id,
                agora_adapters::host::OptionKind::Model,
                &a.model,
            );
            switch(ctx, &id, &[], prepared)
        }
        // ADR-0090: the user's own change of an option the agent reported (the reasoning effort is one). The supervisor checks the id and
        // the value against the report, and the node's `skip_permissions` policy against what the choice does.
        Cmd::AgentSetConfig(a) => {
            let id = AgentId::new(a.agent_id.clone());
            let (prepared, twins) = {
                let sup = ctx.sup();
                let prepared = sup.prepare_set_config(&id, &a.config_id, &a.value);
                (prepared, sup.mode_config_ids(&id))
            };
            let mut settles = vec![(SkipKind::Config, a.config_id.clone())];
            if twins.contains(&a.config_id) {
                settles.push((SkipKind::Mode, "mode".to_string()));
            }
            switch(ctx, &id, &settles, prepared)
        }
        // ADR-0090: ends the agent's current turn; the agent and its process live on (`AgentStop` ends them). Permission requests of
        // the turn are withdrawn and shown as cancelled; queued prompts are kept unless `drop_queue` says to throw them away.
        Cmd::AgentCancelTurn(a) => {
            let id = AgentId::new(a.agent_id.clone());
            // t-17692: what waits now is what the person throws away; none of it goes out while the adapter is asked.
            let (call, waiting) =
                super::flow::prepare_cancel(ctx, &id, a.drop_queue).map_err(sup_err)?;
            let generation = call.generation();
            // t-17018: the file of what waits goes before anything is dropped. While it cannot, nothing is: the next node would send what
            // the person took back.
            let kept = ctx.chat.kept().filter(|_| a.drop_queue);
            if let Some(kept) = &kept {
                if let Err(e) = kept.set_aside(&id, &waiting) {
                    ctx.sup().adapter_cancel_failed(&id, &waiting);
                    return Err(sup_err(SupervisorError::AdapterCall(
                        "cancel",
                        e.to_string(),
                    )));
                }
            }
            let cancelled = match call.run() {
                Ok(()) => Ok(ctx.sup().adapter_turn_cancelled(&id, generation, &waiting)),
                Err(e) => {
                    // Kept again before one of them may go: its send marks it in the file.
                    if let Some(kept) = &kept {
                        kept.aside_over(&id, &waiting);
                    }
                    ctx.sup().adapter_cancel_failed(&id, &waiting);
                    Err(sup_err(e))
                }
            };
            // What waits still (the turn was not cancelled, or another began meanwhile) is kept again.
            if let Some(kept) = &kept {
                if let Ok(dropped) = &cancelled {
                    if !kept.take_out(&id, dropped, false) {
                        crate::log_line!("prompts: {}: the file could not be removed", id.as_str());
                    }
                    kept.aside_over(&id, &waiting);
                }
                let _ = kept.save(&id);
            }
            let dropped = cancelled?;
            let now = crate::daemon::now_ms();
            // The person's own "drop the queue": no words kept (F519067).
            ctx.chat.drop_queued_on_purpose(&id, &dropped, now);
            // ADR-0095: a dropped dispatch prompt gives its task back. Unlike an agent that merely ended (Refused), a person
            // cancelled this agent and threw its queue away, so it stays Unspecified and stops for the person.
            if let Some(mesh) = &ctx.mesh {
                for g in mesh.dispatches().dropped(&id, &dropped) {
                    mesh.give_back(&g);
                }
            }
            // ADR-0200 layer 1: a cancelled turn leaves no permission question of the agent's open.
            end_hook_ask(ctx, &id, crate::hook_ask::AskEnd::Closed);
            if let Some(approvals) = &ctx.approvals {
                for approval in approvals.cancel_adapter_requests(&id) {
                    ctx.chat
                        .set_permission(&id, &approval, v1::PermissionOutcome::Cancelled, now);
                    if let Some(ev) = &ctx.events {
                        ev.approval_resolved(&approval, false, "");
                    }
                }
            }
            Ok(ok_empty())
        }
        Cmd::TerminalInput(t) => {
            // ADR-0200 layer 1: any key the person sends the agent's terminal (a `1`, `Esc`, not only Enter: the tool's dialog takes
            // single keys) answers its open permission question there, so it is ended before the key is written: a decision from the
            // window after it is refused. The terminal's own reports (focus, mouse, replies to queries) are no one's answer (M1). Only
            // an atomic load while no question is open anywhere (M2: nothing is allocated on the keystroke path then).
            if hook_asks_open(ctx) && crate::hook_ask::typed_by_person(&t.data) {
                if let Some(id) = agent_of_terminal(&t.terminal_id) {
                    end_hook_ask(ctx, &id, crate::hook_ask::AskEnd::Elsewhere);
                }
            }
            // The terminal is found without the supervisor's lock (t-5867), and the write happens with no lock held: a program that
            // does not read its input blocks this call, and nothing else (ticks, stop and shutdown keep going).
            let control = with_terminal(ctx, &t.terminal_id, |h| Ok(h.input_handle()))?;
            // Enter wakes a wait; Ctrl-D/C only date a possible close. One scan, and no agent id is
            // allocated for ordinary keys. An interrupted turn that crashes within the existing 10 s
            // window also counts as the person's close; typed_lately sees the interrupt as input too.
            let mut entered = false;
            let mut closing_key = false;
            for byte in &t.data {
                match byte {
                    b'\r' | b'\n' => {
                        entered = true;
                        closing_key = true;
                        break;
                    }
                    0x03 | 0x04 => closing_key = true,
                    _ => {}
                }
            }
            let person = closing_key
                .then(|| agent_of_terminal(&t.terminal_id))
                .flatten();
            if let Some(id) = &person {
                person_writes(ctx, id);
            }
            control.write_input(&t.data).map_err(|_| {
                Error::new(ErrorCode::AgentNotFound).with("agent_id", t.terminal_id.as_str())
            })?;
            // Wake only after Enter was written; Ctrl-D/C do not advance or wake inbox_wait.
            if let Some(id) = person.filter(|_| entered) {
                person_input(ctx, &id);
            }
            Ok(ok_empty())
        }
        Cmd::TerminalResize(t) => {
            let cols = u16::try_from(t.cols).map_err(|_| invalid("cols"))?;
            let rows = u16::try_from(t.rows).map_err(|_| invalid("rows"))?;
            // A terminal is at most a few thousand cells wide; the emulator allocates the whole grid.
            if cols == 0 || cols > MAX_TERMINAL_COLS {
                return Err(invalid("cols"));
            }
            // F1361: a bad row count is named as such, as one that does not fit u16 is above.
            if rows == 0 || rows > MAX_TERMINAL_ROWS {
                return Err(invalid("rows"));
            }
            with_terminal(ctx, &t.terminal_id, |h| h.resize(Size { cols, rows }))?;
            Ok(ok_empty())
        }
        Cmd::ApprovalResolve(r) => {
            let Some(approvals) = &ctx.approvals else {
                return Err(capability_missing("approval.resolve"));
            };
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
            // ADR-0200 layer 1: a card raised for a terminal agent's permission hook is answered to that hook, never to an adapter.
            if let Some(asks) = ctx.hook_asks.as_ref().filter(|a| a.owns(&r.approval_id)) {
                return resolve_hook_ask(ctx, asks, r, now);
            }
            // ADR-0190 Amendment C: a card raised for a version 3 host's prompt is answered to that host, never to an adapter.
            if let Some(asks) = ctx.host_asks.as_ref().filter(|a| a.owns(&r.approval_id)) {
                return resolve_host_ask(ctx, asks, r, now);
            }
            // ADR-0101: the decision is checked against the node's policy (read from its file at node start) and the launch of the
            // agent the request is routed to, as they are now, before the queue is locked (the supervisor's lock is never taken under
            // it). The run checked is kept: the answer goes only to that run (Codex review of PR #1007).
            let (decide, checked_run) = approvals
                .agent_of(&r.approval_id)
                .map(|agent| {
                    let sup = ctx.sup();
                    (sup.approval_decide(&agent), sup.adapter_epoch(&agent))
                })
                .unwrap_or_default();
            let resolution = approvals
                .resolve_decided(r, now, decide)
                .map_err(|e| approval_error(e, &r.approval_id))?;
            // ADR-0057: a start request is the node's own, not an adapter's; its decision (verified above) goes to the spawner,
            // which announces it with the grant that was signed.
            if resolution.request.action == crate::approvals::START_ACTION {
                if let Some(s) = &ctx.spawn {
                    s.decided(&resolution.request, r)?;
                }
                return Ok(ok_empty());
            }
            // ADR-0119: a start another machine asked for, verified over v4 above.
            if resolution.request.action == crate::approvals::REMOTE_START_ACTION {
                if let Some(s) = &ctx.spawn {
                    s.remote_decided(&resolution.request, r, now)?;
                }
                return Ok(ok_empty());
            }
            // ADR-0090 Amendment A: a switch to a mode or option that skips permissions is the node's own request, decided over its own
            // domain; its answer never goes to an adapter.
            if resolution.request.action == crate::approvals::SKIP_ACTION {
                return decide_skip(ctx, r, &resolution);
            }
            // ADR-0200 layer 1: a hook card is only ever answered above; one that reached this path (it cannot) goes to no adapter.
            if resolution.adapter_approval_id == crate::approvals::HOOK_ROUTE
                || resolution.adapter_approval_id == crate::approvals::HOST_ROUTE
            {
                return Err(Error::new(ErrorCode::ApprovalAnsweredElsewhere)
                    .with("approval_id", r.approval_id.as_str()));
            }
            let (agent, adapter_id, verdict) = (
                resolution.agent.clone(),
                resolution.adapter_approval_id.clone(),
                resolution.verdict,
            );
            let approved = verdict == crate::approvals::Verdict::Approved;
            let always = resolution.always && approved;
            let call = ctx
                .sup()
                .prepare_resolve_approval_scoped(&agent, &adapter_id, approved, always)
                .and_then(|c| {
                    // The process was replaced since the policy was checked: the request was the former process's.
                    if checked_run.is_some_and(|run| run != c.epoch()) {
                        Err(crate::supervisor::SupervisorError::NotFound(agent.clone()))
                    } else {
                        Ok(c)
                    }
                });
            let run = call
                .as_ref()
                .ok()
                .map(crate::supervisor::AdapterCall::epoch);
            let settle = Settle {
                chat: Arc::clone(&ctx.chat),
                events: ctx.events.clone(),
                supervisor: Arc::clone(&ctx.supervisor),
                agent: agent.clone(),
                approval_id: r.approval_id.clone(),
                action: resolution.request.action.clone(),
                signer: r.signer_device_id.clone(),
                approved,
                always,
                run,
            };
            // ADR-0110 decision 6: a decision whose answer the adapter did not take within the node's wait keeps its card pending
            // (`kept`), and the adapter's late answer, if it comes, settles it. Security review of PR #1190, S2: every answer call of
            // the request is counted (`flight_*`), so the request is recorded once, with the first answer that reached the agent,
            // and as cancelled only when no call that may still deliver one runs.
            let id = r.approval_id.clone();
            let call = match call {
                Ok(c) => c,
                Err(e) => {
                    if approvals.flight_not_made(&id) {
                        settle.cancelled();
                    }
                    return Err(sup_err(e));
                }
            };
            use crate::approvals::PutBack;
            let may_watch = approvals.flight_begin(&id, &agent);
            // A followed call settles its own late reply, even after its turn has stopped.
            let (mut gave_up, mut kept) = (false, PutBack::Closed);
            let delivered = if may_watch {
                let late_wait =
                    Duration::from_millis(resolution.request.expires_ms.saturating_sub(now))
                        .min(LATE_ANSWER_MAX);
                let (late_approvals, late_settle) = (Arc::clone(approvals), settle.clone());
                call.run_keeping_late(
                    late_wait,
                    || {
                        gave_up = true;
                        approvals.flight_watched(&id);
                        kept = approvals.restore_unless_recorded(
                            &resolution,
                            crate::daemon::now_ms(),
                            false,
                        );
                    },
                    move |answered| {
                        let id = late_settle.approval_id.clone();
                        if answered.is_ok() {
                            if late_approvals.flight_delivered(&id, true) {
                                late_approvals.take_pending(&id);
                                late_settle.settled();
                            }
                        } else if late_approvals.flight_undelivered(&id, false, true) {
                            late_settle.cancelled();
                        }
                    },
                )
            } else {
                // N1: another call of this request is already followed: this one is made as before decision 6.
                call.run()
            };
            // The adapter answers only once the answer was written to the agent (the ACP bridge waits for its writer), so a success
            // here means the agent was given it.
            let e = match delivered {
                Ok(()) => {
                    if approvals.flight_delivered(&id, false) {
                        settle.settled();
                    }
                    return Ok(ok_empty());
                }
                Err(e) => e,
            };
            let keep = match (&e, gave_up) {
                // Followed by its thread: the card was put back (or handed to the expiry sweep) under that thread's lock.
                (crate::supervisor::SupervisorError::NoAnswer { .. }, true) => false,
                // B1: never given (the adapter's input is full), or not followed while another call of the request is: nothing
                // can reach the agent from this call, so the card is put back for another answer.
                (crate::supervisor::SupervisorError::NoAnswer { given, .. }, false)
                    if !*given || approvals.flight_is_watched(&id) =>
                {
                    true
                }
                _ => {
                    // The decision was verified but the adapter could not be told (it is gone, or no longer holds the request, as
                    // when an ACP bridge already answered it `cancelled`; or no thread could follow it): the request is over, and
                    // the entry in the conversation must not stay pending for good. Recorded now unless a followed call may still
                    // deliver an answer.
                    if approvals.flight_undelivered(&id, true, false) {
                        settle.cancelled();
                    }
                    let error = sup_err(e);
                    return Err(if error.code == ErrorCode::ApprovalAnsweredElsewhere {
                        error.with("approval_id", id.as_str())
                    } else {
                        error
                    });
                }
            };
            if keep {
                // R3: ends this call and puts the card back in one step, unless the followed call recorded an answer meanwhile.
                kept =
                    approvals.restore_unless_recorded(&resolution, crate::daemon::now_ms(), true);
            }
            // A kept card whose agent's run ended during the wait would never be cancelled by that end (it was not in the queue
            // then): it is ended here, unless an answer took it first.
            let ended = kept == PutBack::Waiting
                && !run.is_some_and(|run| ctx.sup().runs(&agent, run))
                && approvals.take_pending(&id)
                && approvals.flight_ended(&id);
            if kept == PutBack::Cancel || ended {
                settle.cancelled();
            }
            Err(sup_err(e))
        }
        Cmd::GitStatus(g) => {
            let wt = agent_worktree(ctx, &g.worktree_id)?;
            // A window whose view of the changes stays open asks this now and then.
            ctx.git_asked.note(&wt, std::time::Instant::now());
            // t-5165: bounded as `git.diff` is, so the answer comes before the hub gives up. Counts git had not finished are no
            // counts: the time running out is answered as the node not answering in time, never as zeros.
            let st = git::status_until(&wt, received + ctx.git_time)
                .map_err(|e| e.to_protocol())?
                .ok_or_else(|| {
                    Error::new(ErrorCode::NodeTimeout).with("node_id", ctx.node_id.as_str())
                })?;
            if ctx.git_paused.load(std::sync::atomic::Ordering::Acquire) {
                ctx.wake_git();
            }
            Ok(v1::CommandOk {
                result: Some(Ok_::GitStatus(v1::GitStatusResult {
                    files_changed: st.files_changed,
                    insertions: st.insertions,
                    deletions: st.deletions,
                    head_commit: st.head_commit,
                })),
            })
        }
        Cmd::GitLog(g) => {
            let wt = agent_worktree(ctx, &g.worktree_id)?;
            read_git_log(
                ctx.node_id.as_str(),
                received + git::WINDOW_LOG_TIME,
                &wt,
                g.limit,
                None,
            )
        }
        Cmd::GitDiff(g) => {
            let wt = agent_worktree(ctx, &g.worktree_id)?;
            ctx.git_asked.note(&wt, std::time::Instant::now());
            let path = (!g.path.is_empty()).then_some(g.path.as_str());
            // A path is a path inside the workspace: no absolute paths, no `..`, no git pathspec magic (`:(...)`).
            if path.is_some_and(|p| {
                p.starts_with(['/', ':', '-', '\\'])
                    || p.as_bytes().get(1) == Some(&b':') // a Windows drive (`C:\...`)
                    || p.split(['/', '\\'])
                        .any(|c| c == ".." || is_git_component(c))
            }) {
                return Err(invalid("path"));
            }
            // t-5149 F2482: one time bound for the diff and its names together, so the answer reaches the window; what the time cut
            // is answered as cut (`diff_truncated`, `paths_truncated`), as the size bounds are.
            let until = received + ctx.git_time;
            let git::WindowDiff {
                text: mut diff,
                secret,
                text_cut: timed_out,
                paths: changed,
                paths_cut: paths_truncated,
            } = git::window_diff(&wt, path, ctx.show_secret, until).map_err(|e| e.to_protocol())?;
            let diff_truncated = timed_out || diff.len() > MAX_DIFF_BYTES;
            if diff.len() > MAX_DIFF_BYTES {
                let mut end = MAX_DIFF_BYTES;
                while !diff.is_char_boundary(end) {
                    end -= 1;
                }
                diff.truncate(end);
            }
            Ok(v1::CommandOk {
                result: Some(Ok_::GitDiff(v1::GitDiffResult {
                    diff,
                    paths: changed
                        .into_iter()
                        .map(|c| v1::ChangedPath {
                            path: c.path,
                            status: match c.kind {
                                git::ChangeKind::Added => v1::ChangedPathStatus::Added,
                                git::ChangeKind::Modified => v1::ChangedPathStatus::Modified,
                                git::ChangeKind::Deleted => v1::ChangedPathStatus::Deleted,
                                git::ChangeKind::Renamed => v1::ChangedPathStatus::Renamed,
                                git::ChangeKind::Copied => v1::ChangedPathStatus::Copied,
                                git::ChangeKind::TypeChanged => v1::ChangedPathStatus::TypeChanged,
                            }
                            .into(),
                            old_path: c.old_path,
                            binary: c.binary,
                            added: c.line_counts.map(|(added, _)| added),
                            removed: c.line_counts.map(|(_, removed)| removed),
                        })
                        .collect(),
                    paths_truncated,
                    diff_truncated,
                    secret_files: secret
                        .into_iter()
                        .map(|c| v1::SecretFileChange {
                            path: c.path,
                            added: c.added,
                            removed: c.removed,
                        })
                        .collect(),
                })),
            })
        }
        Cmd::FilesList(f) => {
            if is_git_dir(&f.path) {
                return Err(invalid("path"));
            }
            let files = open_files(ctx, &f.worktree_id)?;
            let entries = files
                .list(&f.path)
                .map_err(|e| e.to_protocol())?
                .into_iter()
                .filter(|e| !is_git_component(&e.name)) // git's own directory (a file in a linked worktree) is not project content
                .map(|e| v1::FileEntry {
                    name: e.name,
                    is_dir: e.is_dir,
                    size_bytes: e.size,
                    secret: e.secret && !ctx.show_secret,
                })
                .collect();
            Ok(v1::CommandOk {
                result: Some(Ok_::FilesList(v1::FilesListResult { entries })),
            })
        }
        Cmd::FilesRead(f) => {
            if is_git_dir(&f.path) {
                return Err(invalid("path"));
            }
            let files = open_files(ctx, &f.worktree_id)?;
            let data = files.read(&f.path).map_err(|e| e.to_protocol())?;
            Ok(v1::CommandOk {
                result: Some(Ok_::FilesRead(v1::FilesReadResult { data })),
            })
        }
        Cmd::AgentForget(f) => forget_agent(ctx, &f.agent_id),
        Cmd::PreviewOpen(o) => preview_open(ctx, o),
        Cmd::PreviewClose(c) => {
            let changed = ctx
                .previews
                .close(&c.forward_id, c.all, crate::daemon::now_ms())?;
            preview_changed(ctx, changed);
            Ok(ok_empty())
        }
        // ADR-0196 (B): the full address of an agent's offer, for the person the hub let take it (the agent's owner or who started it).
        Cmd::OpenUrlTake(t) => {
            let (offers, _) = ctx
                .open_urls
                .as_ref()
                .filter(|(_, data)| crate::open_url::offered_for(Some(data)))
                .ok_or_else(|| capability_missing(agora_protocol::handshake::OPEN_URL_V1))?;
            let url = offers
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take(&t.agent_id, &t.offer_id, std::time::Instant::now())
                .map_err(|reason| Error::new(ErrorCode::OpenUrlRefused).with("reason", reason))?;
            Ok(v1::CommandOk {
                result: Some(Ok_::OpenUrlTaken(v1::OpenUrlTaken { url })),
            })
        }
        // ADR-0196 (D2): the person's Close of a browser the node said is in their agent's tree. The hub sends it for the agent's owner
        // or the person who started it. The node checks the browser is still that process, in that agent's tree, then ends the browser
        // and what it started; the agent keeps running.
        Cmd::BrowserClose(c) => {
            let browsers = ctx
                .browsers
                .as_ref()
                .ok_or_else(|| capability_missing(agora_protocol::handshake::BROWSER_SEEN_V1))?;
            let agent = agora_core::AgentId::new(c.agent_id.clone());
            let gone = || Error::new(ErrorCode::BrowserGone);
            let (pid, started) = browsers
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .lookup(&agent, &c.browser_id)
                .ok_or_else(gone)?;
            let root = ctx
                .supervisor
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .running_roots()
                .into_iter()
                .find(|(a, _)| *a == agent)
                .map(|(_, root)| root)
                .ok_or_else(gone)?;
            crate::browser_notice::end(root, pid, started).map_err(|e| match e {
                crate::browser_notice::CloseError::Gone => gone(),
                crate::browser_notice::CloseError::Failed => Error::new(ErrorCode::Internal),
            })?;
            Ok(ok_empty())
        }
        Cmd::PreviewList(_) => {
            let (forwards, changed) = ctx.previews.list(crate::daemon::now_ms());
            preview_changed(ctx, changed);
            Ok(v1::CommandOk {
                result: Some(Ok_::PreviewList(v1::PreviewListResult { forwards })),
            })
        }
        Cmd::AgentImageRead(r) => images::read(ctx, r),
        // ADR-0119: not offered until build step 2.
        Cmd::HelperStart(_)
        | Cmd::HelperStartResult(_)
        | Cmd::HelperFollow(_)
        | Cmd::HelperRelease(_) => Err(capability_missing(
            agora_protocol::handshake::MESH_SPAWN_REMOTE,
        )),
        // ADR-0122: the hub's (a node asks for an item on its hub link); not offered until the build steps.
        Cmd::ShareItemPublish(_)
        | Cmd::ShareItemList(_)
        | Cmd::ShareItemRemove(_)
        | Cmd::ShareItemGet(_) => Err(capability_missing(agora_protocol::handshake::SHARE_ITEMS)),
        // ADR-0210. The two that are signed come verified from the hub's path (`grants::pause_action`), or from the local socket, which is
        // the owner.
        Cmd::AgentsPausePreview(p) => super::pausing::preview(ctx, p)
            .map(Ok_::AgentsPausePreview)
            .map(|r| v1::CommandOk { result: Some(r) }),
        Cmd::AgentsPause(p) => super::pausing::pause(ctx, p)
            .map(Ok_::AgentsPause)
            .map(|r| v1::CommandOk { result: Some(r) }),
        Cmd::AgentsPauseChange(c) => super::pausing::change(ctx, c)
            .map(Ok_::AgentsPause)
            .map(|r| v1::CommandOk { result: Some(r) }),
        Cmd::AgentsResume(r) => super::pausing::resume(ctx, r)
            .map(Ok_::AgentsPause)
            .map(|r| v1::CommandOk { result: Some(r) }),
        other => Err(capability_missing(command_name(other))),
    }
}

fn read_git_log(
    node_id: &str,
    until: Instant,
    wt: &std::path::Path,
    limit: u32,
    at: Option<&str>,
) -> Result<v1::CommandOk, Error> {
    let limit = if limit == 0 {
        30
    } else {
        (limit as usize).min(200)
    };
    let commits = git::log_until(wt, limit, at.unwrap_or("HEAD"), until)
        .map_err(|e| match e {
            git::GitError::TimedOut => Error::new(ErrorCode::NodeTimeout).with("node_id", node_id),
            other => other.to_protocol(),
        })?
        .into_iter()
        .map(|c| v1::GitCommit {
            id: c.id,
            subject: c.subject,
            author: c.author,
            at_ms: c.at_ms,
        })
        .collect();
    Ok(v1::CommandOk {
        result: Some(v1::command_ok::Result::GitLog(v1::GitLogResult { commits })),
    })
}

/// ADR-0147 (verification 3): a person's prompt counted on its agent ([`Supervisor::prompt_typing_begin`]) until this goes: when the
/// queued write has run (its Enter written), when it panicked, or when it was never queued (the job is dropped with the refusal).
struct PromptTyping(Arc<Mutex<Supervisor>>, AgentId);

impl PromptTyping {
    /// Types `text` and its Enter, and has the node look after it until the box let it go (t-17908).
    fn type_in(
        self,
        control: &crate::terminal::InputHandle,
        text: &str,
        seen_draft: Option<crate::terminal::DraftSnap>,
        start: Option<&crate::terminal::PromptStart>,
    ) -> crate::supervisor::left_prompt::TypedIn {
        use crate::supervisor::left_prompt::TypedIn;
        let Ok(outcome) =
            crate::task_dispatch::type_prompt_counted(control, text, seen_draft, start)
        else {
            return TypedIn::Failed;
        };
        let Some((before, after)) = outcome else {
            return TypedIn::Draft;
        };
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .prompt_typed(&self.1, text, before, after);
        if after.is_some() {
            TypedIn::Entered
        } else {
            TypedIn::Kept
        }
    }
}

impl Drop for PromptTyping {
    fn drop(&mut self) {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .prompt_typing_end(&self.1);
    }
}

/// ADR-0147 (review F3): the longest a person's prompt waits for a notice being typed into the agent (the startup rule's looks and its
/// settle time take a second or two at most). Well under the hub's deadline for a routed command.
pub(super) const NOTICE_WAIT: Duration = Duration::from_secs(3);

/// ADR-0108: the longest a forget waits for the transcript writer to remove the files (it is woken at once; it may be writing a
/// batch). Well under the uplink's own deadline for a routed command (`ROUTED_DEADLINE`, 25 s).
pub(super) const FORGET_WAIT: Duration = Duration::from_secs(10);

/// ADR-0108: the person forgot a closed agent in the window and the hub passed it on (capability `agent.forget.local`). Decided from
/// this node's own state, not the hub's view: an agent that runs here (in this node or in the holder, waiting for a restart, its
/// process outliving an earlier node, a resume under way, or running as far as the ledger knows) is refused with `agent.running` and
/// nothing is touched. Otherwise its ring and unsaved marks go, it is no longer listed or offered for Resume, and the transcript writer
/// removes `<id>.jsonl` and `<id>.earlier.jsonl` after any batch it took. An agent this node does not know is fine (a forget is idempotent).
/// The agent tool's own session files and the worktree stay (ADR-0053); the ended terminal's last screen, kept in memory, goes (ADR-0100
/// Amendment C).
pub(super) fn forget_agent(ctx: &ControlContext, agent_id: &str) -> Result<v1::CommandOk, Error> {
    if !crate::transcript::plain_id(agent_id) {
        return Err(invalid("agent_id"));
    }
    let id = AgentId::new(agent_id);
    let running = || Error::new(ErrorCode::AgentRunning).with("agent_id", agent_id);
    let entry = ctx.ledger.as_ref().and_then(|l| l.get(agent_id));
    // Read before the supervisor's lock (it asks the system about a process).
    if entry
        .as_ref()
        .is_some_and(crate::ledger::Entry::still_running)
    {
        return Err(running());
    }
    {
        let mut sup = ctx.sup();
        if ctx.ledger.as_ref().is_some_and(|l| l.restarting(agent_id)) {
            return Err(running());
        }
        let entry = ctx.ledger.as_ref().and_then(|l| l.get(agent_id));
        let known = sup.list().iter().any(|v| v.id == id);
        let live = sup.live(&id)
            // Started and not ended, and not found interrupted: it runs as far as the ledger knows.
            || entry.as_ref().is_some_and(|e| !e.ended && !e.interrupted())
            // Interrupted, and the supervisor holds it again: a resume is under way.
            || (known && entry.as_ref().is_some_and(crate::ledger::Entry::interrupted));
        if live {
            return Err(running());
        }
        // Under the supervisor's lock, in memory only: a resume checks the ledger again under this lock before it brings the agent
        // back, so one that read the entry before now is refused (`agent.not_interrupted`), and none comes between the check above
        // and this.
        if let Some(ledger) = &ctx.ledger {
            ledger.forget(agent_id);
        }
        // t-13839: the ended run the supervisor still holds goes with it, as after a restart; else this machine's own list went on
        // naming the agent until then. Its end was said by now: the ledger learns it as it is recorded for the hub, and until then the
        // check above refuses.
        sup.unrestore(&id);
        // ADR-0100 Amendment C: nobody can reach the ended run's last screen any more.
        ctx.terminals.forget_ended(agent_id);
    };
    // t-6322 (ADR-0167 Amendment B): a forgotten agent is never resumed for mail: what was kept for it goes.
    if let Some(mesh) = &ctx.mesh {
        mesh.forget_dormant(&id);
        mesh.forget_paused(&id);
        mesh.forget_job_inbox(&id);
    }
    left_files_go(ctx, &id);
    // Written, and the files removed, after the lock is let go (no disk work under the supervisor's lock). No take-up comes meanwhile
    // (that happens only as the node starts) and no resume (the ledger no longer offers the agent).
    if let Some(ledger) = &ctx.ledger {
        let _ = ledger.flush_all();
    }
    let answer = ctx.chat.forget(&id);
    match answer.recv_timeout(FORGET_WAIT) {
        Ok(true) => {
            // Operational log (codes only, never the conversation).
            crate::log_line!("agent.forget: {agent_id}: conversation removed");
            Ok(ok_empty())
        }
        Ok(false) => Err(Error::new(ErrorCode::Internal).with("incident_id", "agent.forget")),
        Err(_) => Err(Error::new(ErrorCode::NodeTimeout).with("node_id", ctx.node_id.as_str())),
    }
}

/// ADR-0060: ends the process of an interrupted agent that outlived the node (only when it is still the recorded process: one that has
/// ended, or a pid now used by another process, is not signalled), forgets it, and says the agent is interrupted again, now without
/// `still_running`. Its program may have another name than the recorded one (ADR-0060 Amendment E): it is ended as what it is now. One that
/// could not be ended stays recorded, so it is still listed and can be stopped again.
pub(super) fn stop_survivor(
    ctx: &ControlContext,
    ledger: &crate::ledger::Ledger,
    agent_id: &str,
) -> Result<(), Error> {
    if let Some(p) = ledger.get(agent_id).and_then(|e| e.process()) {
        use crate::spawn_record::{end_as_it_is, runs_as, Ending};
        let identity = &agora_platform::process_identity;
        let left = match runs_as(&p, identity) {
            Ok(Some(now)) => matches!(
                end_as_it_is(now, identity, &agora_platform::kill_process_if_same),
                Ending::Runs(_)
            ),
            Ok(None) => false,
            Err(_) => true,
        };
        if left {
            return Err(Error::new(ErrorCode::Internal).with("incident_id", "unassigned"));
        }
    }
    ledger.set_process(agent_id, None, 0, crate::daemon::now_ms());
    // t-14149: the node does not bring back by itself what a person stopped, neither now nor at its next start; Resume stays offered.
    ledger.ask_stop(&[agent_id], crate::daemon::now_ms());
    // Before its end is said: the window offers Resume from then on.
    left_files_go(ctx, &AgentId::new(agent_id));
    if let (Some(ev), Some(e)) = (&ctx.events, ledger.get(agent_id)) {
        let resumable = ctx.sup().offers_resume(&e);
        ev.agent_interrupted(&e, resumable);
    }
    Ok(())
}

/// t-18809: the files the start spared for an agent in a silent keeper, when it is over before any start took it up.
fn left_files_go(ctx: &ControlContext, id: &AgentId) {
    let Some(rest) = ctx.sup().left_is_over(id) else {
        return;
    };
    rest();
    if let Some(events) = &ctx.events {
        events.agent_files_go(id.as_str());
    }
}

/// t-12549: before a start or resume of `kind`, with no lock held: a `[host]` kind whose program has no answer that holds is asked,
/// and waited for a short time ([`crate::host_probe::LAUNCH_WAIT`]).
fn wait_for_host(ctx: &ControlContext, kind: &str) {
    let ask = ctx.sup().host_ask(kind);
    if let Some(ask) = ask {
        ask.ready();
    }
}

/// ADR-0060: brings back an agent the session ledger holds as interrupted, under the same id, in the same folder and project, with its
/// own session (`new_session` false: the kind's `[resume]` argv or the adapter's session load) or a new one ("Start again"). Refused
/// when the ledger does not hold it as interrupted, when Resume is asked without a session the kind can continue, when the folder is
/// gone or changed identity (ADR-0052), for a helper whose parent does not run (ADR-0057; its grants and approvals are not restored),
/// and by the same confinement and limits as a start. The routed path checks the device signature before this (`Grants`).
/// `carry_on` (Amendment A, only for the node's own automatic resume of an agent that was working): the resume carries the kind's one
/// "carry on" message when its manifest has one; the ledger then records that it was sent. `for_mail` (ADR-0167 Amendment B, only
/// for the node's own resume of a dormant agent its mail came for): an agent whose run ended by itself (`end` `self`) is resumed as
/// an interrupted one is; every other check holds.
pub(crate) fn resume_agent(
    ctx: &ControlContext,
    agent_id: &str,
    new_session: bool,
    carry_on: bool,
    for_mail: bool,
) -> Result<v1::AgentLaunchResult, Error> {
    resume_agent_as(ctx, agent_id, new_session, carry_on, for_mail).map(|(r, _)| r)
}

/// ADR-0060 Amendment C (t-11374): a person's Resume, the signed command of the window and the terminal client or the CLI on the local
/// socket. Beyond an interrupted agent it also takes an ended one the ledger still holds, stopped on request or ended by itself, under
/// the same id, folder and project; every other check of [`resume_agent`] holds. Never used by the node's own resumes.
pub(crate) fn resume_agent_by_person(
    ctx: &ControlContext,
    agent_id: &str,
    new_session: bool,
) -> Result<v1::AgentLaunchResult, Error> {
    resume_agent_who(ctx, agent_id, new_session, false, ResumeBy::Person).map(|(r, _)| r)
}

/// Who asks for a resume: the node itself after a restart (`Auto`), the node for mail that came for a dormant agent (`Mail`), or a person
/// (`Person`, Amendment C).
#[derive(Clone, Copy, PartialEq, Eq)]
enum ResumeBy<'a> {
    Auto,
    Mail,
    Person,
    /// ADR-0210: "Resume all" of this pause. It takes only an agent that still waits in it.
    Pause(&'a str),
}

/// ADR-0210: brings back `agent_id`, which waits in `pause`, in its own conversation.
pub(super) fn resume_paused(
    ctx: &ControlContext,
    agent_id: &str,
    pause: &str,
    carry_on: bool,
) -> Result<(), Error> {
    resume_agent_who(ctx, agent_id, false, carry_on, ResumeBy::Pause(pause)).map(|_| ())
}

/// [`resume_agent`], also saying whether the agent began a new session (t-6322: the resume for mail's audit says it).
pub(crate) fn resume_agent_as(
    ctx: &ControlContext,
    agent_id: &str,
    new_session: bool,
    carry_on: bool,
    for_mail: bool,
) -> Result<(v1::AgentLaunchResult, bool), Error> {
    let by = if for_mail {
        ResumeBy::Mail
    } else {
        ResumeBy::Auto
    };
    resume_agent_who(ctx, agent_id, new_session, carry_on, by)
}

/// ADR-0209: a remote added to the recorded root. Reconstruct the old id, never
/// the new remote's project, for both registered checkouts and selected folders.
fn before_remote(recorded: &str, current: &agora_core::ProjectId) -> Option<agora_core::ProjectId> {
    current.remote()?;
    let old = agora_core::ProjectId::new(None, current.root_commit()).ok()?;
    (old.to_string() == recorded).then_some(old)
}

/// A folder key proves only this path on this node. HeldFolder guards it during the resume,
/// not against a replacement at the same path before the node opened it.
pub(crate) fn continuing_project(
    node: &str,
    recorded: &str,
    info: &v1::DirectoryInfo,
    current: &agora_core::ProjectId,
) -> Option<agora_core::ProjectId> {
    use agora_core::ProjectId;
    if info.portable || info.git_root.is_empty() || current.root_commit().is_empty() {
        return None;
    }
    if !ProjectId::is_directory(recorded) {
        return before_remote(recorded, current);
    }
    let git_dir = std::fs::symlink_metadata(Path::new(&info.path).join(".git")).ok()?;
    if info.git_root != info.path || !git_dir.is_dir() || agora_platform::is_reparse_point(&git_dir)
    {
        return None;
    }
    let old = ProjectId::directory(node, &info.path);
    (old.to_string() == recorded).then_some(old)
}

fn resume_identity_error(e: Error) -> Error {
    if e.code == ErrorCode::NodeResourceLimit {
        e
    } else {
        invalid("resume_identity")
    }
}

/// ADR-0211: the token of one resume's launch for its agent's kept inbox ([`crate::mesh_server::MeshServer::begin_kept_resume`]),
/// spent when the launch gives it to its run or ends any other way (a refusal, a failed start: dropped with this).
struct KeptResume {
    mesh: Option<Arc<crate::mesh_server::MeshServer>>,
    id: AgentId,
    token: Option<u64>,
}

impl KeptResume {
    fn begin(ctx: &ControlContext, id: &AgentId, new_session: bool) -> Self {
        let mesh = ctx.mesh.clone();
        let token = mesh
            .as_ref()
            .filter(|_| !new_session)
            .and_then(|m| m.begin_kept_resume(id));
        Self {
            mesh,
            id: id.clone(),
            token,
        }
    }

    /// The launch started its agent as `run`.
    fn adopt(&self, run: Option<[u8; 16]>) {
        if let (Some(m), Some(token), Some(run)) = (&self.mesh, self.token, run) {
            m.adopt_kept(&self.id, token, run);
        }
    }
}

impl Drop for KeptResume {
    fn drop(&mut self) {
        if let (Some(m), Some(token)) = (&self.mesh, self.token) {
            m.end_kept_resume(&self.id, token);
        }
    }
}

/// t-16082: the `reason` of the node's own resume that found, once the folder answered, that the owner's `resume` lines do not cover it.
pub(crate) const NOT_COVERED: &str = "not_covered";

fn resume_agent_who(
    ctx: &ControlContext,
    agent_id: &str,
    mut new_session: bool,
    carry_on: bool,
    by: ResumeBy<'_>,
) -> Result<(v1::AgentLaunchResult, bool), Error> {
    let for_mail = by == ResumeBy::Mail;
    // An ended agent is brought back in place by mail and by a person; the node's automatic resume takes only an interrupted one.
    let takes_ended = by != ResumeBy::Auto;
    let ledger = ctx
        .ledger
        .as_ref()
        .ok_or_else(|| capability_missing("agent.resume"))?;
    let not_interrupted = || Error::new(ErrorCode::AgentNotInterrupted).with("agent_id", agent_id);
    // t-6322: for mail, a run that ended by itself is resumed as an interrupted one is.
    // t-14149: nor one the node's own resume waited for (its folder gave no answer) while a person stopped it.
    let resumable = |e: &crate::ledger::Entry| {
        (e.interrupted() && !(by == ResumeBy::Auto && e.stop_asked))
            || (for_mail && e.ended && e.end == crate::ledger::END_SELF)
            || (by == ResumeBy::Person
                && e.ended
                && (e.end == crate::ledger::END_SELF || e.end == crate::ledger::END_REQUEST))
            || matches!(by, ResumeBy::Pause(id) if e.paused().is_some_and(|p| p.id == id))
    };
    let entry = ledger
        .get(agent_id)
        .filter(resumable)
        // ADR-0060 Amendment D: its last state may not have been written; t-15523: its end came just before the session's end. Only a
        // person brings it back.
        .filter(|e| !(e.never_by_itself() && matches!(by, ResumeBy::Auto | ResumeBy::Mail)))
        .ok_or_else(not_interrupted)?;
    let id = AgentId::new(agent_id);
    let folder = PathBuf::from(&entry.folder);
    let folder_changed = || {
        Error::new(ErrorCode::AgentFolderChanged)
            .with("agent_id", agent_id)
            .with("path", entry.folder.as_str())
    };
    // Its process from before the restart still runs: a second one would continue the same conversation.
    if entry.still_running() {
        return Err(Error::new(ErrorCode::AgentStillRunning).with("agent_id", agent_id));
    }
    let parent = (!entry.parent_agent_id.is_empty()).then(|| AgentId::new(&entry.parent_agent_id));
    {
        let sup = ctx.sup();
        let views = sup.list();
        // t-6322: a run that ended by itself while this node ran is still held by the supervisor, ended; only a resume for mail goes
        // on with it (its ended entry is replaced below, under the lock). One it runs, or will restart, is never resumed.
        if views
            .iter()
            .any(|v| v.id == id && (!takes_ended || v.running || sup.live(&id)))
        {
            return Err(not_interrupted());
        }
        if let Some(p) = &parent {
            if !views.iter().any(|v| v.id == *p && v.running) {
                return Err(Error::new(ErrorCode::AgentParentNotRunning)
                    .with("agent_id", agent_id)
                    .with("parent_agent_id", p.as_str()));
            }
        }
        // The id goes on a command line for a terminal agent: checked here again, whatever the ledger holds.
        let missing = !crate::session_files::argv_safe(&entry.session_id)
            || !sup.resumable(&entry.kind)
            || (for_mail && entry.session_id.is_empty());
        if !new_session && missing {
            // t-6322: for mail, a kind with no session to continue starts afresh in the same folder (ADR-0060), unless the person
            // picked that conversation (ADR-0154: never replaced by a new one).
            if !for_mail || entry.picked {
                return Err(Error::new(ErrorCode::AgentSessionMissing).with("agent_id", agent_id));
            }
            new_session = true;
        }
    }
    // ADR-0052 and ADR-0209: the same canonical folder and the recorded project, even when the folder gained Git.
    // F1021: a selected folder is held from before it is checked, and the agent is resumed in the held folder: one that the path no
    // longer leads to after the check (it, or a folder above it, moved or swapped for a link) is refused.
    let held = entry
        .directory
        .then(|| agora_platform::HeldFolder::open(&folder));
    let project = if entry.directory {
        let (info, project) = crate::directory::inspect(&entry.folder, &ctx.node_id, false)
            .map_err(|e| {
                if e.code == ErrorCode::NodeResourceLimit
                    || e.params.get("field") == Some(&"directory.metadata".into())
                {
                    resume_identity_error(e)
                } else {
                    folder_changed()
                }
            })?;
        if info.path != entry.folder {
            return Err(folder_changed());
        }
        // A refused Git link or pointer must not look like the plain folder
        // the session started in. An unreadable .git directory is unchanged.
        if !new_session
            && info.git_root.is_empty()
            && !info.portable
            && std::fs::symlink_metadata(folder.join(".git")).is_ok_and(|m| {
                m.is_symlink()
                    || agora_platform::is_reparse_point(&m)
                    || (m.is_file() && git::checkout_root(&folder).is_none())
            })
        {
            return Err(folder_changed());
        }
        let previous = ctx
            .directories
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .previous(&info);
        // ADR-0115 keeps folded spellings. Only a continuation may retain its old
        // project across a Git transition, including a fork made by the node on resume.
        if previous.is_empty() && agora_core::same_project(&info.project_id, &entry.project_id) {
            project
        } else if !new_session {
            // The owner may have confirmed another agent's project here since.
            // This continuation never overwrites that binding.
            continuing_project(&ctx.node_id, &entry.project_id, &info, &project)
                .ok_or_else(folder_changed)?
        } else {
            return Err(folder_changed());
        }
    } else {
        let checkout = git::discover_checkout(&folder).map_err(|e| match e {
            git::GitError::NoRoom { .. } => e.to_protocol(),
            _ => folder_changed(),
        })?;
        // ADR-0052 Amendment A (option A): a run recorded under the checkout's id (before) or its `.agent-project.json` id (since)
        // resumes in that recorded project. The file in an agent's worktree can only name the project the run already has.
        if agora_core::same_project(&checkout.project.to_string(), &entry.project_id) {
            checkout.project
        } else {
            match crate::directory::read_portable(&checkout.root).map_err(resume_identity_error)? {
                Some(file) if agora_core::same_project(&file.to_string(), &entry.project_id) => {
                    file
                }
                None if !new_session => before_remote(&entry.project_id, &checkout.project)
                    .ok_or_else(folder_changed)?,
                _ => return Err(folder_changed()),
            }
        }
    };
    let checked = held
        .map(|h| {
            h.ok()
                .filter(agora_platform::HeldFolder::in_place)
                .ok_or_else(folder_changed)
        })
        .transpose()?;
    // ADR-0118 Amendment D: the session the resume continues: the held one, or the one it was forked from when the program never wrote
    // a conversation under the held one (it was never spoken to).
    let mut resume_from = None;
    // ADR-0179: before accepting a resume that used to fall back to a blank session, rule out absence
    // in the original account. Keep the bounded directory scan outside the supervisor lock.
    if !new_session && ctx.sup().check_before_resume(&entry.kind) {
        let choice = entry.account.as_deref().map_or(
            crate::accounts::AccountChoice::Kind,
            crate::accounts::AccountChoice::recorded,
        );
        let source = ctx
            .sup()
            .sessions_source(&entry.kind, &choice)
            .map_err(sup_err)?;
        // t-12337: the held conversation moved in place (Claude Code's own fork into a new file): the resume continues the moved one
        // while its file is there; a moved file the program pruned since is never resumed, the held one is (agent-249's M5).
        if let (Some(moved), Some(src)) = (entry.moved_of_held(), source.as_ref()) {
            if !crate::session_list::definitely_missing(&src.glob, moved) {
                resume_from = Some(moved.to_string());
            }
        }
        if resume_from.is_none() {
            if let Some(src) = source
                .as_ref()
                .filter(|src| crate::session_list::definitely_missing(&src.glob, &entry.session_id))
            {
                match entry
                    .fork_of()
                    .filter(|from| !crate::session_list::definitely_missing(&src.glob, from))
                {
                    Some(from) => resume_from = Some(from.to_string()),
                    None => {
                        return Err(
                            Error::new(ErrorCode::AgentSessionMissing).with("agent_id", agent_id)
                        )
                    }
                }
            }
        }
    }
    // ADR-0089 decision 5, ADR-0104 C1: a resume continues the conversation its file holds, and a fresh start begins a new file,
    // numbering on after the earlier session's ids. Read here, outside the supervisor's lock; applied only once the resume went through
    // (below), so a refused one leaves both as they were.
    let prompt = pinned_prompt(ctx, &entry.prompt_revision, &entry.project_id, &entry.kind)?;
    let seed = ctx.chat.read_seed(&id, new_session);
    // ADR-0060 Amendment B: the owner's Start again can also recover the choice when there is no native session to continue.
    // Automatic resume asks to continue an existing session, and mail cannot restore recorded permission choices.
    let restore_launch =
        !new_session || (!for_mail && !entry.picked && entry.session_id.is_empty());
    let resume_policy = if restore_launch && !for_mail {
        ledger
            .data_dir()
            .map(|dir| crate::daemon::read_policy(&dir.join(crate::daemon::POLICY_FILE)))
    } else {
        None
    };
    // The questions above may have waited long for a folder that gave no answer: the owner may have turned this off since the start, and
    // whether the folder is one of those they listed could not be told then.
    if by == ResumeBy::Auto {
        if let Some(p) = resume_policy.as_ref().filter(|p| p.resume.set) {
            let kind = std::slice::from_ref(&entry.kind);
            let structured = ctx.sup().structured_acp(&entry.kind);
            let by_default = if structured { kind } else { &[] };
            if !p.resume.covers_or_default(&entry.kind, &folder, by_default) {
                return Err(not_interrupted().with("reason", NOT_COVERED));
            }
        }
    }
    let restore = crate::supervisor::Restore {
        account: entry.account.clone(),
        // ADR-0154: a picked conversation stays one; a resume on a new conversation is not.
        picked: entry.picked && !new_session,
        id: id.clone(),
        kind: entry.kind.clone(),
        project,
        folder: folder.clone(),
        directory: entry.directory,
        branch: entry.branch.clone(),
        session: (!new_session).then(|| {
            resume_from
                .clone()
                .unwrap_or_else(|| entry.session_id.clone())
        }),
        carry_on: carry_on && !new_session,
        private_config: (entry.directory && !entry.managed_worktree).then(|| {
            ctx.worktree_root
                .join(".sessions")
                .join(format!("resume-{agent_id}"))
        }),
        // ADR-0118 Amendment D: the pair holds only while the held session is resumed (`session`, above); a resume of the id it was
        // forked from (`resume_from`) forks that one anew, with no pair to keep.
        fork_of: (!new_session && resume_from.is_none())
            .then(|| entry.fork_of().map(str::to_string))
            .flatten(),
        // t-12337: a move is resumed through `resume_from` above, never carried further.
        moved: None,
    };
    wait_for_host(ctx, &entry.kind);
    // ADR-0211: a resume that continues the conversation (decided above, after every check) may take the inbox a start kept for the
    // agent: this launch gets the one token for it, given back when the launch ends without taking it.
    let kept = KeptResume::begin(ctx, &id, new_session);
    let (events, views, has_terminal, mut carried, sentence) = {
        let mut sup = ctx.sup();
        // t-6088 B3: judged and prepared under the lock, its process started without it, then put back under it again.
        // ADR-0108: checked again under the supervisor's lock, under which a forget drops the agent from the ledger: a forget that came
        // after the check above is not undone by bringing the agent back (with the conversation it removed in its ring).
        if !ledger.get(agent_id).is_some_and(|e| resumable(&e)) {
            return Err(not_interrupted());
        }
        // ADR-0047 decision 1: this agent's own confinement, by its project and kind.
        let sb = sup
            .sandboxes()
            .for_agent(&restore.project.to_string(), &entry.kind);
        if !sb.enforceable() {
            return Err(
                SupervisorError::SandboxUnavailable(entry.kind.clone(), sb.level.name())
                    .to_protocol(),
            );
        }
        // t-6322: a run that ended by itself while this node ran is still held by the supervisor, ended: it is resumed in place, as
        // its own entry (the session, account, options and endpoint config of that run), and a failed try leaves it there as it was,
        // ended. Any other resume restores the agent from the ledger first.
        let listed = !sup.live(&id) && sup.list().iter().any(|v| v.id == id);
        // Amendment C: a person's Start again of an ended agent still listed begins a new session: its listed run is let go first, and
        // the agent is restored from the ledger, so nothing of the old session carries over.
        if by == ResumeBy::Person && new_session && listed {
            sup.unrestore(&id);
        }
        let held = takes_ended && listed && !(by == ResumeBy::Person && new_session);
        if entry.directory && !entry.managed_worktree {
            sup.refuse_protected(
                &restore.project.to_string(),
                &entry.kind,
                &folder,
                &ctx.worktree_root,
            )
            .map_err(sup_err)?;
        }
        if prompt.is_some() && !sup.accepts_prompt(&entry.kind) {
            return Err(invalid("agent.prompt"));
        }
        if !held {
            sup.restore(restore).map_err(sup_err)?;
            if restore_launch {
                sup.restore_launch(&id, &entry, resume_policy.as_ref(), !new_session);
            }

            if let Some(p) = &parent {
                sup.set_parent(&id, p);
            }
        } else {
            if let Some(from) = &resume_from {
                // ADR-0118 Amendment D: resumed in place, from the session its held one was forked from.
                sup.resume_from_fork(&id, from);
            }
            // Also said when it does not: an earlier try that was refused may have left the wish.
            sup.resume_carrying_on(&id, carry_on);
        }
        if let Some((_, text)) = prompt {
            sup.restore_prompt(&id, text);
        }
        // t-18809: every new process under an earlier agent's name begins here (by a person, by itself, for mail, after a pause), and has
        // none of what the one before reported or was always allowed: dropped before it can report. A crash's restart drops it at its
        // `AgentStarted`, a start gets a name of its own.
        ledger.drop_kept_session(agent_id);
        let mut step = match sup.prepare_resume(&id, checked) {
            Ok(step) => step,
            Err(e) => {
                if !held {
                    sup.unrestore(&id);
                }
                return Err(sup_err(e));
            }
        };
        drop(sup);
        let spawned = step.spawn();
        let mut sup = ctx.sup();
        // ADR-0108 again: a forget while its process started drops it from the ledger; it is not brought back then.
        if !ledger.get(agent_id).is_some_and(|e| resumable(&e)) {
            sup.cancel_starting(&id);
        }
        match sup.put_back_resume(*step, spawned, Instant::now()) {
            // Still under the supervisor's lock: the new adapter's first words are recorded by the supervision tick, which needs it,
            // so the transcript is seeded before any of them.
            Ok(events) => {
                // ADR-0211: under the supervisor's lock, the run this launch started takes the kept inbox.
                kept.adopt(sup.run_of(&id));
                let now = crate::daemon::now_ms();
                ctx.chat.resumed(&id, seed, new_session, now);
                // ADR-0089 decision 5: a chat agent's conversation says where the resume or the fresh start begins.
                if sup.terminal(&id).is_none() {
                    ctx.chat.resume_marker(&id, new_session, now);
                }
                (
                    events,
                    sup.list(),
                    sup.terminal(&id).is_some(),
                    sup.carried_on(&id),
                    // Read before the tick takes the new run's own session report.
                    (carry_on && !new_session)
                        .then(|| sup.carry_on_prompt(&id))
                        .flatten(),
                )
            }
            Err(failed) => {
                if !held {
                    sup.unrestore(&id);
                }
                drop(sup);
                // Its new process is ended with the lock let go.
                return Err(sup_err(failed.undo()));
            }
        }
    };
    // P2-16: under a policy that refuses skipping, the resumed agent's first reports are judged by the tick before it is announced;
    // waited for here, off the supervisor's lock (never in the tick), at most `FIRST_REPORT_WAIT`.
    crate::supervisor::await_first_reports(&ctx.supervisor, &id).map_err(sup_err)?;
    // Said once for this interruption: the ledger remembers it (so it is not sent again), and the node's log says it was sent.
    if let Some(view) = views.iter().find(|view| view.id == id) {
        if entry.skips_permissions && !view.skips_permissions {
            crate::log_line!("resume: {agent_id} skip-permissions omitted");
        }
        if !new_session && view.launch_settings.len() < entry.launch_settings.len() {
            crate::log_line!("resume: {agent_id} unsupported launch settings omitted");
        }
    }
    if new_session {
        ledger.forget_session(agent_id, crate::daemon::now_ms());
    }
    // A resumed helper may not start helpers of its own: the decision that once allowed it is not restored (ADR-0060, 5). F2406
    // (ADR-0119 Amendment A): a helper another machine started has no local parent, so its parent is the start's own record, the asking
    // machine and agent, as the start named it (`<node>/<agent>`); an older ledger that kept the machine but not the agent fails closed
    // the same way, never as a person's own agent.
    let remote_parent = (parent.is_none() && !entry.parent_node_id.is_empty()).then(|| {
        AgentId::new(format!(
            "{}/{}",
            entry.parent_node_id, entry.parent_node_agent_id
        ))
    });
    if let (Some(p), Some(s)) = (parent.as_ref().or(remote_parent.as_ref()), &ctx.spawn) {
        s.resumed_helper(&id, p);
    }
    let path = views
        .iter()
        .find(|v| v.id == id)
        .map(|v| v.worktree.to_string_lossy().into_owned())
        .unwrap_or_else(|| entry.folder.clone());
    let workspace_id = if entry.directory {
        format!("directory:{path}")
    } else {
        String::new()
    };
    if let Some(ev) = &ctx.events {
        ev.held_at_start(&ctx.supervisor, &id);
        if entry.directory {
            ev.helper_launched(
                &id,
                &v1::WorkspaceRegistered {
                    workspace_id: workspace_id.clone(),
                    node_id: ctx.node_id.clone(),
                    project_id: entry.project_id.clone(),
                    path: path.clone(),
                    git_root: entry.git_root.clone(),
                    branch: entry.branch.clone(),
                    managed_worktree: entry.managed_worktree,
                    files_changed: 0,
                },
                &entry.kind,
                has_terminal,
                &entry.parent_agent_id,
                // The options it was started with (ADR-0059: for its whole life, resumes included), so the badge stays on it.
                &views
                    .iter()
                    .find(|v| v.id == id)
                    .map(super::actions::launch_of)
                    .unwrap_or_default(),
                views.iter().find(|v| v.id == id).and_then(|v| v.run_id),
            );
            // Its start is said above with its folder; the rest (its state, its session) as usual.
            let rest: Vec<SupervisorEvent> = events
                .into_iter()
                .filter(|e| !matches!(e, SupervisorEvent::Resumed { .. }))
                .collect();
            ev.supervisor_events(&rest, &views);
        } else {
            ev.supervisor_events(&events, &views);
        }
        // Its first reports may have been recorded before the start just said, as for a new start.
        ev.say_session_after_start(&ctx.supervisor, &id, None);
    }
    // ADR-0060 Amendment A, item 4: a chat agent gets the sentence as a prompt, once its start is said. Not into a turn that runs: then
    // somebody is there already.
    if let Some(text) = sentence {
        let call = ctx.sup().adapter_submit_between_turns(&id, &text, true);
        let code = crate::chat::CARRY_ON_NOTICE;
        carried = call.ok().flatten().is_some_and(|call| {
            crate::mesh_notice::tell(&ctx.supervisor, &ctx.chat, &id, call, code)
        });
        if !carried {
            crate::log_line!("resume: {agent_id}: its \"carry on\" message was not sent");
        }
    }
    if carried {
        ledger.mark_continue_sent(agent_id, crate::daemon::now_ms());
        crate::log_line!(
            "resume: {agent_id} was working when it stopped; its resume carried the kind's \"carry on\" message"
        );
    }
    ctx.wake_git();
    // t-13898: a helper the start refused because this agent did not run is tried once more now that it does.
    if let Some(parked) = &ctx.parked_helpers {
        parked.parent_back(agent_id);
    }
    Ok((
        v1::AgentLaunchResult {
            agent_id: agent_id.to_string(),
            terminal_id: if has_terminal {
                terminal_id_of(&id)
            } else {
                String::new()
            },
            workspace_id,
            path,
        },
        new_session,
    ))
}

/// Git's own directory (or a file standing in for it in a linked worktree) is bookkeeping, not project content: its config
/// can hold remote URLs with credentials, and a linked worktree's `.git` file names an absolute path elsewhere. Refused here by
/// name; a spelling no name check knows (the Windows 8.3 short name `GIT~1`, a link to the folder) is refused by `Files` on the
/// path it really opens.
pub(super) fn is_git_dir(path: &str) -> bool {
    path.split(['/', '\\']).any(is_git_component)
}

/// The largest terminal a client may ask for.
pub(super) const MAX_TERMINAL_COLS: u16 = 1000;
pub(super) const MAX_TERMINAL_ROWS: u16 = 1000;

/// Longest one `directory.list` spends reading a folder before it answers with what it has (`truncated`); well inside the
/// routed command deadline.
pub(super) const LIST_BUDGET: Duration = Duration::from_secs(5);

/// Largest file `files.read` returns.
pub(super) const MAX_READ_BYTES: u64 = 512 * 1024;

pub(super) fn open_files(
    ctx: &ControlContext,
    worktree_id: &str,
) -> Result<crate::files::Files, Error> {
    let wt = agent_worktree(ctx, worktree_id)?;
    let files = crate::files::Files::open(&wt, MAX_READ_BYTES)
        .map(|f| f.with_secret_shown(ctx.show_secret))
        .map_err(|e| e.to_protocol())?;
    // Judged again on the root `Files` settled on (its own resolution, which every later read and listing is checked against): a
    // link swapped in after the check above is refused too (audit F1011).
    if !still_in_place(ctx, &wt, files.root()) {
        return Err(invalid("worktree_id"));
    }
    Ok(files)
}

/// Whether an agent's folder, recorded as `recorded` when the agent started, is still that folder, `resolved` being where it leads
/// now (audit F1011). A selected folder is recorded canonical (`directory::inspect`), so it must still resolve to itself; a folder
/// below the node's worktree root must resolve to that root (the node's own, resolved) joined with the rest. Otherwise a folder
/// swapped for a link since the start, by anything that can write beside it (another agent of the project), would lead files, diffs
/// and history wherever the link points, and the secret-file names (ADR-0080) would be judged below the link's target.
pub(super) fn still_in_place(ctx: &ControlContext, recorded: &Path, resolved: &Path) -> bool {
    match recorded.strip_prefix(&ctx.worktree_root) {
        // Both sides in the system's own resolved spelling: the plain one (`canonicalize_plain`) depends on a path's length on
        // Windows, which the root and the folder below it need not share.
        Ok(rest) => match (
            std::fs::canonicalize(&ctx.worktree_root),
            std::fs::canonicalize(resolved),
        ) {
            (Ok(root), Ok(now)) => now == root.join(rest),
            _ => false,
        },
        // Spelled as `directory::inspect` spelled it.
        Err(_) => agora_platform::canonicalize_plain(resolved).is_ok_and(|now| now == recorded),
    }
}

/// Largest diff one answer carries; a bigger one is cut (the file view is for reading, not for patching).
pub(super) const MAX_DIFF_BYTES: usize = 512 * 1024;

/// The workspace of one of this node's agents, by the id the node reported it under. Only those: a client cannot
/// point a git command at any other directory, nor at one a link put in the place of an agent's folder ([`still_in_place`]).
pub(super) fn agent_worktree(ctx: &ControlContext, worktree_id: &str) -> Result<PathBuf, Error> {
    let (views, places) = {
        let sup = ctx.sup();
        (sup.list(), sup.places())
    };
    let mut its = views
        .into_iter()
        .filter(|v| v.worktree.to_string_lossy() == worktree_id);
    let first = its.next().ok_or_else(|| invalid("worktree_id"))?;
    let wt = first.worktree;
    let changed = || {
        Error::new(ErrorCode::AgentFolderChanged)
            .with("agent_id", first.id.as_str())
            .with("path", worktree_id)
    };
    // t-13863: a folder made again as another project is not shown as the agent's. Agents of several projects may have used the path one
    // after another; the folder is shown for the one whose it is now.
    let mut place = places.look(&wt, &first.project);
    let mut asked = vec![first.project.clone()];
    for v in its {
        if matches!(place, Place::Its | Place::Gone) {
            break;
        }
        if !asked.contains(&v.project) {
            if places.look(&wt, &v.project) == Place::Its {
                place = Place::Its;
            }
            asked.push(v.project);
        }
    }
    match place {
        Place::Its => {}
        Place::Gone | Place::Another => return Err(changed()),
        Place::NoAnswer => {
            return Err(Error::new(ErrorCode::NodeTimeout).with("node_id", ctx.node_id.as_str()))
        }
    }
    if !still_in_place(ctx, &wt, &wt) {
        return Err(invalid("worktree_id"));
    }
    Ok(wt)
}

/// `agent.queue_full` for a terminal whose input line holds as much as it takes ([`crate::terminal::InputLine`]): nothing was queued.
pub(super) fn line_full() -> Error {
    Error::new(ErrorCode::AgentQueueFull).with(
        "limit",
        i64::try_from(crate::terminal::LINE_JOBS).unwrap_or(i64::MAX),
    )
}

/// Date the write before a closing key can end the process, without advancing or waking its inbox wait.
fn person_writes(ctx: &ControlContext, agent: &AgentId) {
    if let Some(mesh) = &ctx.mesh {
        mesh.person_writes(agent);
    }
}

/// A person wrote to the agent (typed into its terminal or prompted it): its mesh connections' `inbox_wait` calls end at once
/// ([`crate::mesh_server::MeshServer::person_input`]).
pub(super) fn person_input(ctx: &ControlContext, agent: &AgentId) {
    // ADR-0200 layer 1: a prompt typed into the agent's terminal answers whatever it waits on there.
    end_hook_ask(ctx, agent, crate::hook_ask::AskEnd::Elsewhere);
    if let Some(mesh) = &ctx.mesh {
        mesh.person_input(agent);
    }
}

/// ADR-0200 layer 1: whether any permission question is open on this node (one atomic load).
fn hook_asks_open(ctx: &ControlContext) -> bool {
    ctx.hook_asks.as_ref().is_some_and(|a| a.open_count() > 0)
}

/// ADR-0200 layer 1: ends `agent`'s open permission question, if it has one (`end` is what its waiting hook is told). Takes no lock
/// while no question is open anywhere.
pub(super) fn end_hook_ask(ctx: &ControlContext, agent: &AgentId, end: crate::hook_ask::AskEnd) {
    if let Some(asks) = ctx.hook_asks.as_ref().filter(|a| a.open_count() > 0) {
        asks.close_agent(agent, end);
    }
}

/// The stable error of an approval decision the queue refused.
fn approval_error(e: crate::approvals::ApprovalError, approval_id: &str) -> Error {
    use crate::approvals::ApprovalError;
    match e {
        ApprovalError::Unknown => invalid("approval_id"),
        ApprovalError::Expired => {
            Error::new(ErrorCode::ApprovalExpired).with("approval_id", approval_id)
        }
        ApprovalError::BadSignature => {
            Error::new(ErrorCode::ApprovalSignatureInvalid).with("approval_id", approval_id)
        }
        ApprovalError::Forbidden => {
            Error::new(ErrorCode::AuthForbidden).with("action", "approval.resolve")
        }
        ApprovalError::InvalidScope => invalid("scope"),
        ApprovalError::ScopeUnavailable => Error::new(ErrorCode::ApprovalScopeUnavailable),
        ApprovalError::ScopeForbidden => Error::new(ErrorCode::ApprovalScopeForbidden),
        ApprovalError::AdapterOutdated => Error::new(ErrorCode::ApprovalAdapterOutdated),
        ApprovalError::SignatureRequired => {
            Error::new(ErrorCode::ApprovalSignatureRequired).with("domain", "agora-approval-v2")
        }
    }
}

/// ADR-0200 layer 1: a person's decision on a card raised for a terminal agent's permission hook. Taken only while the question is
/// open, under its lock (`HookAsks::answer`): verified by the queue as any single decision is (never "always": the card offers the
/// single answer only, and a hook is never given a rule to remember), then handed to the hook as a word. A question already closed
/// (answered at the terminal, ended) is refused `approval.answered_elsewhere`, and nothing is spent.
fn resolve_hook_ask(
    ctx: &ControlContext,
    asks: &crate::hook_ask::HookAsks,
    r: &v1::ApprovalResolve,
    now: u64,
) -> Result<v1::CommandOk, Error> {
    use crate::approvals::{ApprovalError, Decide, Verdict};
    use crate::hook_ask::NotAnswered;
    let always = r.scope == v1::ApprovalScope::Always as i32;
    let resolution = asks
        .answer(&r.approval_id, |q| {
            if always {
                return Err(ApprovalError::ScopeUnavailable);
            }
            q.resolve_decided(r, now, Decide::default())
        })
        .map_err(|e| match e {
            NotAnswered::Refused(e) => approval_error(e, &r.approval_id),
            NotAnswered::Closed => Error::new(ErrorCode::ApprovalAnsweredElsewhere)
                .with("approval_id", r.approval_id.as_str()),
            NotAnswered::NotOurs => invalid("approval_id"),
        })?;
    Settle {
        chat: Arc::clone(&ctx.chat),
        events: ctx.events.clone(),
        supervisor: Arc::clone(&ctx.supervisor),
        agent: resolution.agent.clone(),
        approval_id: r.approval_id.clone(),
        action: resolution.request.action.clone(),
        signer: r.signer_device_id.clone(),
        approved: resolution.verdict == Verdict::Approved,
        always: false,
        run: None,
    }
    .settled();
    Ok(ok_empty())
}

/// ADR-0190 Amendment C decision 5: how long the resolve waits for the held connection's thread to say the host's reply: its own
/// [`crate::host_ask::REPLY_WAIT`] for the reply, and a margin for the thread's look at its connection (one read timeout).
const HOST_OUTCOME_WAIT: Duration = Duration::from_millis(2_500);

/// ADR-0190 Amendment C decision 5: a person's decision on a card raised for a version 3 host's approval prompt. The signature and the
/// node's policy are verified first, by the queue as any decision is ("always" only as the card's "Allow for this session", and only
/// while the `skip_permissions` policy permits it); then, under the card's one-answer lock, the card is marked answering and its one
/// `agora/answer` frame handed to the thread holding the prompt's connection, which writes it and reads the host's one reply. This
/// waits for that outcome off every lock, at most [`HOST_OUTCOME_WAIT`]: the device hears how it ended. It runs on a worker thread of
/// its own (`agora-host-answer`, `control::server`), never on the connection's command thread, so other devices' commands and a
/// person's keys never wait for a host.
///
/// - `accepted`: recorded as the person's decision (`ApprovalResolved`; "Allow for this session" also `AgentAlwaysAllowed`).
/// - `stale`: the prompt was answered elsewhere first: `approval.answered_elsewhere`, the card withdrawn.
/// - `refused`: `agent.ask_refused` `host`, the card withdrawn; the host's reason is matched to a closed code for the node's log only.
/// - no usable reply (no reply in time, the connection gone, a reply of another shape): `agent.ask_refused` `host_unconfirmed`, the
///   card withdrawn as unknown, nothing retried; never taken as accepted.
///
/// A card already closed, or answering, is `approval.answered_elsewhere` and nothing is sent.
fn resolve_host_ask(
    ctx: &ControlContext,
    asks: &crate::host_ask::HostAsks,
    r: &v1::ApprovalResolve,
    now: u64,
) -> Result<v1::CommandOk, Error> {
    use crate::approvals::{Decide, Verdict};
    use crate::hook_ask::NotAnswered;
    use crate::host_ask::{Choice, Outcome, Unconfirmed};
    let session_permitted = ctx.sup().host_session_permitted();
    let answering = asks
        .begin_answer(&r.approval_id, |q| {
            q.resolve_decided(
                r,
                now,
                Decide {
                    always: session_permitted,
                    once: true,
                },
            )
        })
        .map_err(|e| match e {
            NotAnswered::Refused(e) => approval_error(e, &r.approval_id),
            NotAnswered::Closed => Error::new(ErrorCode::ApprovalAnsweredElsewhere)
                .with("approval_id", r.approval_id.as_str()),
            NotAnswered::NotOurs => invalid("approval_id"),
        })?;
    let outcome = match answering.outcome.recv_timeout(HOST_OUTCOME_WAIT) {
        Ok(outcome) => outcome,
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
            Outcome::Unconfirmed(Unconfirmed::Timeout)
        }
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
            Outcome::Unconfirmed(Unconfirmed::Closed)
        }
    };
    asks.finish(&r.approval_id, outcome);
    asks.note_outcome(&answering.agent, outcome);
    if let Some((code, reason)) = outcome.device_error() {
        let elsewhere = code == ErrorCode::ApprovalAnsweredElsewhere;
        let e = Error::new(code);
        return Err(if elsewhere {
            e.with("approval_id", r.approval_id.as_str())
        } else {
            e.with("reason", reason)
        });
    }
    let resolution = &answering.resolution;
    if answering.choice != Choice::Session {
        Settle {
            chat: Arc::clone(&ctx.chat),
            events: ctx.events.clone(),
            supervisor: Arc::clone(&ctx.supervisor),
            agent: resolution.agent.clone(),
            approval_id: r.approval_id.clone(),
            action: resolution.request.action.clone(),
            signer: r.signer_device_id.clone(),
            approved: resolution.verdict == Verdict::Approved,
            always: false,
            run: None,
        }
        .settled();
        return Ok(ok_empty());
    }
    // The host took the session grant: it keeps it in its own memory for that session, Agora keeps none (ADR-0200 "Allow always"
    // (d)). Recorded only now, after its `accepted`, as the agent's (`AgentAlwaysAllowed`) with what the card showed.
    ctx.chat.set_permission_as(
        &resolution.agent,
        &r.approval_id,
        v1::PermissionOutcome::Approved,
        true,
        crate::daemon::now_ms(),
    );
    if let Some(ev) = &ctx.events {
        ev.approval_resolved_always(
            Some(&resolution.agent),
            &r.approval_id,
            &resolution.request.action,
            &r.signer_device_id,
        );
    }
    Ok(ok_empty())
}

pub(super) fn with_terminal<R>(
    ctx: &ControlContext,
    terminal_id: &str,
    f: impl FnOnce(&crate::terminal::TerminalLink) -> io::Result<R>,
) -> Result<R, Error> {
    use crate::terminal::TerminalKey;
    let not_found = || Error::new(ErrorCode::AgentNotFound).with("agent_id", terminal_id);
    let id = agent_of_terminal(terminal_id).ok_or_else(not_found)?;
    // t-5867: from the node's list of terminals, never under the supervisor's lock: an agent's start or stop holds that for tens of
    // milliseconds, and a key waited for it (`agora-bench pipeline`). t-606 step B: a person's typing and size reach a terminal
    // sign-in's terminal too (an agent's prompt never does: it asks for the agent's own terminal only).
    let link = ctx
        .terminals
        .get(&TerminalKey::Agent(id.as_str().to_string()))
        .or_else(|| {
            ctx.terminals
                .get(&TerminalKey::SignIn(id.as_str().to_string()))
        })
        .ok_or_else(not_found)?;
    f(&link).map_err(|_| not_found())
}

/// ADR-0064 decision 3: the listing and a person's clean-up of the worktrees the node made (docs/specs/protocol.md, "Workspace
/// clean-up"). The signature was checked where the hub's command entered (`grants::workspaces_action`); the local socket is the owner.
/// Who is where comes from the supervisor and the session ledger, as for the node's own pass; without the ledger every workspace counts
/// as in use, so nothing is removed.
fn workspaces_command(ctx: &ControlContext, cmd: &Cmd) -> Result<v1::CommandOk, Error> {
    use crate::workspaces::{Action, Clean, State, Users};
    use v1::command_ok::Result as Ok_;
    let ws = ctx.sup().workspaces().ok_or_else(|| {
        Error::new(ErrorCode::ProtocolCapabilityMissing).with("capability", "workspaces.v1")
    })?;
    let users = || {
        let Some(ledger) = &ctx.ledger else {
            return Users::unknown();
        };
        let busy = ctx.sup().busy_folders();
        let mut u = Users::from_ledger(&ledger.entries());
        for f in busy {
            u.busy(&f);
        }
        u
    };
    let now = crate::grants::now_ms();
    let reason = |s: State| match s {
        State::LeftBehind(r) => r.code().to_string(),
        _ => String::new(),
    };
    const MAX_LISTED: usize = 500;
    const MAX_NEEDED: usize = 20;
    match cmd {
        Cmd::WorkspacesList(_) => {
            let listed = ws.list(&users(), now, true);
            let truncated = listed.len() > MAX_LISTED;
            let workspaces = listed
                .into_iter()
                .take(MAX_LISTED)
                .map(|l| v1::WorkspaceEntry {
                    build_output_bytes: ws.build_output_bytes(&l.path),
                    path: l.path.to_string_lossy().into_owned(),
                    branch: l.branch,
                    state: l.state.code().to_string(),
                    reason: reason(l.state),
                    free_since_ms: l.free_since_ms.unwrap_or(0),
                    until_ms: match l.state {
                        State::Waiting { until_ms } => until_ms,
                        _ => 0,
                    },
                    size_bytes: l.size_bytes,
                    size_truncated: l.size_truncated,
                    needed: l.needed.into_iter().take(MAX_NEEDED).collect(),
                })
                .collect();
            Ok(v1::CommandOk {
                result: Some(Ok_::WorkspacesList(v1::WorkspacesListResult {
                    workspaces,
                    truncated,
                })),
            })
        }
        Cmd::WorkspacesClean(w) => {
            let mut paths: Vec<PathBuf> = w.paths.iter().map(PathBuf::from).collect();
            // ADR-0064 Amendment B (t-10726): with `build_output_only`, a named path the node did not record may be a selected folder
            // an agent of this node works or worked in (from the session ledger, never only because it is named). It is resolved to
            // its Git top here, every path before anything is touched; any other is `workspace.unknown`, as before.
            let mut selected: Vec<PathBuf> = Vec::new();
            if w.build_output_only && !paths.is_empty() {
                let recorded: Vec<PathBuf> =
                    ws.records().into_iter().map(|r| r.links.work).collect();
                let known: Vec<PathBuf> = ctx.ledger.as_ref().map_or_else(Vec::new, |l| {
                    l.entries()
                        .into_iter()
                        .filter(|e| e.directory && !e.managed_worktree && !e.folder.is_empty())
                        .map(|e| PathBuf::from(e.folder))
                        .collect()
                });
                let mut chosen: Vec<PathBuf> = Vec::new();
                for p in paths {
                    if recorded.contains(&p) {
                        chosen.push(p);
                    } else if let Some(top) = ws.selected_top(&p, &known) {
                        if !selected.contains(&top) {
                            selected.push(top);
                        }
                    } else {
                        return Err(Error::new(ErrorCode::WorkspaceUnknown)
                            .with("path", p.to_string_lossy().as_ref()));
                    }
                }
                paths = chosen;
            }
            // Only selected folders: no recorded workspace is touched (an empty list would mean every one).
            let records_too = selected.is_empty() || !paths.is_empty();
            // Measured before, so each outcome can say what it freed (or would free).
            let targets: Vec<PathBuf> = if !records_too {
                Vec::new()
            } else if paths.is_empty() {
                ws.records().into_iter().map(|r| r.links.work).collect()
            } else {
                paths.clone()
            };
            let size = |p: &Path| crate::files::disk_usage(p).map_or(0, |u| u.bytes);
            let before: std::collections::HashMap<PathBuf, (u64, u64)> = targets
                .iter()
                .map(|p| {
                    let build = if w.build_output_only {
                        ws.build_output_bytes(p)
                    } else {
                        0
                    };
                    (p.clone(), (size(p), build))
                })
                .collect();
            let how = Clean {
                by_node: false,
                older_than_ms: None,
                dry_run: w.dry_run,
                from_window: true,
            };
            let never = AtomicBool::new(false);
            let outcomes = if records_too {
                ws.clean_chosen(&users, now, &paths, how, w.build_output_only, &never)
                    .map_err(|p| {
                        Error::new(ErrorCode::WorkspaceUnknown)
                            .with("path", p.to_string_lossy().as_ref())
                    })?
            } else {
                Vec::new()
            };
            let mut out = Vec::new();
            for o in outcomes {
                let (whole, build) = before.get(&o.path).copied().unwrap_or((0, 0));
                let (action, state, why, removed, freed) = match o.action {
                    Action::Removed => ("removed", String::new(), String::new(), Vec::new(), whole),
                    Action::WouldRemove => (
                        "would-remove",
                        String::new(),
                        String::new(),
                        Vec::new(),
                        whole,
                    ),
                    Action::BuildOutputRemoved(names) => {
                        let freed = whole.saturating_sub(size(&o.path));
                        (
                            "build-output-removed",
                            String::new(),
                            String::new(),
                            names,
                            freed,
                        )
                    }
                    Action::WouldRemoveBuildOutput(names) => {
                        ("would-remove", String::new(), String::new(), names, build)
                    }
                    Action::Forgotten => ("forgotten", String::new(), String::new(), Vec::new(), 0),
                    Action::Kept(s) => ("kept", s.code().to_string(), reason(s), Vec::new(), 0),
                };
                if action == "removed" {
                    if let Some(ev) = &ctx.events {
                        ev.worktree_removed(&o.path, &ctx.worktree_root);
                    }
                }
                out.push(v1::WorkspaceCleanOutcome {
                    path: o.path.to_string_lossy().into_owned(),
                    action: action.to_string(),
                    state,
                    reason: why,
                    removed,
                    freed_bytes: freed,
                    needed: o.needed.into_iter().take(MAX_NEEDED).collect(),
                });
            }
            for top in &selected {
                let build = ws.build_output_bytes(top);
                let o = ws.clean_selected(top, &users, w.dry_run, now, "window");
                let (action, state, why, removed, freed) = match o.action {
                    Action::WouldRemoveBuildOutput(names) => {
                        ("would-remove", String::new(), String::new(), names, build)
                    }
                    Action::BuildOutputRemoved(names) => {
                        let freed = build.saturating_sub(ws.build_output_bytes(top));
                        (
                            "build-output-removed",
                            String::new(),
                            String::new(),
                            names,
                            freed,
                        )
                    }
                    Action::Kept(s) => ("kept", s.code().to_string(), reason(s), Vec::new(), 0),
                    // Not answered for a selected folder: it is never removed or forgotten.
                    Action::Removed | Action::WouldRemove | Action::Forgotten => continue,
                };
                out.push(v1::WorkspaceCleanOutcome {
                    path: o.path.to_string_lossy().into_owned(),
                    action: action.to_string(),
                    state,
                    reason: why,
                    removed,
                    freed_bytes: freed,
                    needed: Vec::new(),
                });
            }
            Ok(v1::CommandOk {
                result: Some(Ok_::WorkspacesClean(v1::WorkspacesCleanResult {
                    outcomes: out,
                })),
            })
        }
        _ => Err(invalid("command")),
    }
}

/// t-606: a launch stopped by the agent's sign-in: the id the start had, its project, and how the agent signs in.
pub(super) struct NeedsSignIn {
    pub(super) agent: AgentId,
    pub(super) project_id: String,
    pub(super) methods: Vec<agora_adapters::host::AuthMethod>,
}

/// ADR-0069 Amendment B (t-2572): `AgentKind.found_outside` for a kind: empty when it can start (`installed`) or names no program,
/// else what `probe` (the fixed folders off the PATH, [`crate::doctor::find_program_outside_path`]) finds, which is always one of the
/// fixed strings.
fn found_outside_for(
    installed: bool,
    program: &str,
    probe: impl Fn(&str) -> Option<&'static str>,
) -> String {
    // A program named by path is never searched for on the PATH, so a copy of its name in a fixed folder would not help (agora-ac).
    if installed || program.is_empty() || std::path::Path::new(program).components().count() != 1 {
        return String::new();
    }
    probe(program).unwrap_or_default().to_owned()
}

/// `AgentLaunch`: an agent started in a folder the person chose. `reuse` (t-606): the id to start it under, a pending sign-in's. A
/// start refused because nobody signed the agent in says how it signs in in `needs`.
/// ADR-0134 decisions 3 and 4 (M3.10): the accounts `kind` can launch with, with their statuses (cached; checked at most
/// [`crate::accounts::STATUS_PARALLEL`] at once and waited for at most [`crate::accounts::STATUS_ANSWER_WITHIN`]). Nothing but the id,
/// kind, label, status and whether the kind launches with it: no folder, no login, no output of the check.
fn agent_accounts(ctx: &ControlContext, kind: &str) -> Result<v1::AgentAccountsResult, Error> {
    use crate::accounts::Status;
    let (store, spec, cache) = {
        let sup = ctx.sup();
        (
            sup.account_store(),
            sup.account_spec(kind),
            sup.account_statuses(),
        )
    };
    let Some(store) = store else {
        return Ok(v1::AgentAccountsResult::default());
    };
    let unreadable = |_| {
        sup_err(SupervisorError::AccountUnavailable(
            kind.to_string(),
            "unreadable",
        ))
    };
    let accounts: Vec<_> = store
        .list()
        .map_err(unreadable)?
        .into_iter()
        .filter(|a| a.kind == kind)
        .collect();
    let chosen = store.chosen(kind).map_err(unreadable)?.map(|a| a.id);
    let ids: Vec<String> = accounts.iter().map(|a| a.id.clone()).collect();
    let statuses = match spec.and_then(|s| Some((s.config_dir_env.clone()?, s))) {
        Some((env, spec)) if !spec.status.is_empty() => {
            let check_store = store.clone();
            let check: crate::accounts::StatusCheck =
                std::sync::Arc::new(move |id: &str| match check_store.ready_root(id) {
                    Some(root) => crate::accounts::status(
                        &spec.status,
                        &env,
                        &root,
                        &spec.credential_env,
                        crate::accounts::STATUS_LIMIT,
                    ),
                    None => Status::Unavailable,
                });
            cache.statuses(
                store.generation(),
                &ids,
                check,
                crate::accounts::STATUS_PARALLEL,
                crate::accounts::STATUS_ANSWER_WITHIN,
            )
        }
        _ => vec![Status::Unavailable; ids.len()],
    };
    Ok(v1::AgentAccountsResult {
        accounts: accounts
            .into_iter()
            .zip(statuses)
            .map(|(a, s)| v1::AgentAccount {
                chosen: chosen.as_deref() == Some(a.id.as_str()),
                status: wire_account_status(s) as i32,
                id: a.id,
                kind: a.kind,
                label: a.label,
            })
            .collect(),
    })
}

fn wire_account_status(status: crate::accounts::Status) -> v1::AccountStatus {
    use crate::accounts::Status;
    match status {
        Status::Ready => v1::AccountStatus::Ready,
        Status::NeedsLogin => v1::AccountStatus::NeedsLogin,
        Status::Unknown => v1::AccountStatus::Unknown,
        Status::Unavailable => v1::AccountStatus::Unavailable,
    }
}

/// What follows the stop of `id` for the rest of the node: it leaves the mesh, what it still asked is withdrawn, its waiting prompts are
/// dropped, and the end is recorded.
pub(super) fn stopped_on_request(ctx: &ControlContext, id: &AgentId, events: &[SupervisorEvent]) {
    if let Some(mesh) = &ctx.mesh {
        // ADR-0210: one a pause stops keeps what it holds and its mail; one a person stops while it waits gives both back.
        let paused = ctx.ledger.as_ref();
        if !paused.is_some_and(|l| mesh.leave_paused(id, "stopped", l)) {
            mesh.forget_paused(id);
            if mesh.is_dormant(id) {
                mesh.forget_dormant(id);
            }
            mesh.unregister_stopped(id, events);
        }
    }
    if let Some(s) = &ctx.spawn {
        s.agent_ended(id);
    }
    // ADR-0090: what its adapter still asked permission for is withdrawn, and its entries in the conversation say
    // cancelled (the agent left before anyone decided).
    // ADR-0200 layer 1: a stopped agent's permission question ends with it.
    end_hook_ask(ctx, id, crate::hook_ask::AskEnd::Closed);
    if let Some(approvals) = &ctx.approvals {
        // ADR-0090 Amendment A: a card to switch this agent to a mode that skips permission questions named its session,
        // which ends here; no decision may apply it later.
        for approval in approvals.withdraw_skips(id, None) {
            if let Some(ev) = &ctx.events {
                ev.approval_resolved(&approval, false, "");
            }
        }
        for approval in approvals.cancel_adapter_requests(id) {
            ctx.chat.set_permission(
                id,
                &approval,
                v1::PermissionOutcome::Cancelled,
                crate::daemon::now_ms(),
            );
            if let Some(ev) = &ctx.events {
                ev.approval_resolved(&approval, false, "");
            }
        }
    }
    for e in events {
        if let SupervisorEvent::PromptsDropped { agent, tags } = e {
            // F519067: a dispatch prompt's task goes back to the board, so its notice keeps no words.
            ctx.chat
                .drop_queued_split(agent, tags, crate::daemon::now_ms(), |t| {
                    ctx.mesh
                        .as_ref()
                        .is_some_and(|m| m.dispatches().is_queued(agent, t))
                });
            // ADR-0095, t-17752: a dispatch prompt that waited in the stopped agent's queue never reached it; give the task back as Refused
            // so a shared flow asks another agent of the slot instead of parking the card as Blocked.
            if let Some(mesh) = &ctx.mesh {
                mesh.give_back_dropped(agent, tags);
            }
        }
    }
    if let Some(ev) = &ctx.events {
        ev.supervisor_events(events, &ctx.sup().list());
    }
}

/// t-6088 B3: how long a stop waits for an agent whose process is starting without the supervisor's lock (a resume: a terminal agent's
/// spawn takes milliseconds, an adapter's handshake up to its own timeouts). Past it the stop goes ahead and the start's put-back ends
/// the new process ([`crate::supervisor::Supervisor::cancel_starting`]).
const STOP_WAITS_FOR_START: std::time::Duration = std::time::Duration::from_secs(10);

/// t-6088 B3: waits, without the supervisor's lock, while `id`'s process is starting (at most [`STOP_WAITS_FOR_START`]).
pub(super) fn wait_while_starting(ctx: &ControlContext, id: &AgentId) {
    let until = Instant::now() + STOP_WAITS_FOR_START;
    while ctx.sup().still_starting(id) && Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

pub(super) fn launch_in_folder(
    ctx: &ControlContext,
    a: &v1::AgentLaunch,
    reuse: Option<&AgentId>,
    needs: &mut Option<NeedsSignIn>,
) -> Result<v1::AgentLaunchResult, Error> {
    launch_checked(ctx, a, reuse, needs, None, None)
}

fn pinned_prompt(
    ctx: &ControlContext,
    revision: &str,
    project: &str,
    kind: &str,
) -> Result<Option<(String, String)>, Error> {
    if revision.is_empty() {
        return Ok(None);
    }
    let grants = super::sessions::grants(ctx)?;
    let store = ctx
        .events
        .as_ref()
        .and_then(|e| e.prompt_store())
        .ok_or_else(|| invalid("agent.prompt"))?;
    let text = store
        .pinned_prompt(grants, revision, project, kind)
        .ok_or_else(|| invalid("agent.prompt"))?;
    Ok(Some((revision.into(), text)))
}

fn launch_checked(
    ctx: &ControlContext,
    a: &v1::AgentLaunch,
    reuse: Option<&AgentId>,
    needs: &mut Option<NeedsSignIn>,
    restart: Option<&v1::AgentRestartPlan>,
    explicit_prompt: Option<(String, String)>,
) -> Result<v1::AgentLaunchResult, Error> {
    // ADR-0134 decision 4 (M3.10): the account the window chose (none named: the kind's, as before), refused before anything else.
    let account = crate::accounts::AccountChoice::from_request(&a.account_id).ok_or_else(|| {
        sup_err(SupervisorError::AccountUnavailable(
            a.kind.clone(),
            "invalid",
        ))
    })?;
    // F1012: the folder is held from before it is checked, the start goes into the held folder, and a path that leads to
    // another folder after the check (the folder, or one above it, moved or swapped for a link) is refused.
    let held = agora_platform::HeldFolder::open(Path::new(&a.path));
    let (info, project) = crate::directory::inspect(&a.path, &ctx.node_id, false)?;
    // ADR-0115: a launch signed for the folder's id in an older spelling is the same project.
    if info.path != a.path
        || (explicit_prompt.is_some() && info.project_id != a.project_id)
        || !agora_core::same_project(&info.project_id, &a.project_id)
    {
        return Err(invalid("directory.project_id"));
    }
    let folder = held
        .ok()
        .filter(agora_platform::HeldFolder::in_place)
        .ok_or_else(|| invalid("directory.path"))?;
    if a.separate_worktree && info.git_root.is_empty() {
        return Err(invalid("directory.git_root").with(
            "reason",
            crate::git::worktree_failure(Path::new(&info.path)),
        ));
    }
    // ADR-0154: a picked earlier conversation must be in the kind's own list for this folder and account now (read off the
    // supervisor's lock); never a new conversation instead.
    // The start then uses the very account the conversation was found in, even if the kind's chosen account changes meanwhile.
    let (picked, account) = if a.resume_session_id.is_empty() {
        (None, account)
    } else if a.separate_worktree {
        return Err(sup_err(SupervisorError::SessionNotFound(a.kind.clone())));
    } else {
        let (found, frozen) = super::sessions::find_pick(
            ctx,
            &a.kind,
            &account,
            &a.resume_session_id,
            Path::new(&info.path),
        )?;
        (Some(found), frozen)
    };
    let previous = if let Some(plan) = restart {
        plan.prompt_revision.clone()
    } else if picked.is_some() {
        // Continue one keeps the most recent recorded revision for this exact conversation.
        ctx.ledger
            .as_ref()
            .and_then(|l| {
                l.entries()
                    .into_iter()
                    .filter(|e| {
                        e.kind == a.kind
                            && e.folder == a.path
                            && agora_core::same_project(&e.project_id, &info.project_id)
                            && match &account {
                                crate::accounts::AccountChoice::Requested(id) => {
                                    e.account.as_ref() == Some(id)
                                }
                                crate::accounts::AccountChoice::Ordinary => {
                                    e.account.as_deref() == Some("")
                                }
                                _ => false,
                            }
                    })
                    .filter_map(|e| {
                        if e.session_id == a.resume_session_id {
                            return Some((true, e.updated_at_ms, e.prompt_revision));
                        }
                        e.prior_prompts
                            .into_iter()
                            .find(|(session, _)| session == &a.resume_session_id)
                            .map(|(_, revision)| (false, e.updated_at_ms, revision))
                    })
                    .max_by_key(|(current, updated, _)| (*current, *updated))
                    .map(|(_, _, revision)| revision)
            })
            .unwrap_or_default()
    } else {
        String::new()
    };
    let prompt = match explicit_prompt {
        Some(p) => Some(p),
        None => pinned_prompt(ctx, &previous, &info.project_id, &a.kind)?,
    };
    let seed = restart
        .and(reuse)
        .and_then(|id| ctx.chat.read_seed(id, picked.is_none()));
    let mut bindings = ctx.directories.lock().unwrap_or_else(|e| e.into_inner());
    if !bindings.previous(&info).is_empty() && !a.accept_identity_change {
        // A checkout looks like a plain folder where Git is gone: that is what to mend, not an identity to accept (t-13471).
        if info.git_root.is_empty()
            && crate::git::worktree_failure(Path::new(&info.path)) == "git_missing"
        {
            return Err(invalid("directory.git_root").with("reason", "git_missing"));
        }
        let changed = invalid("directory.identity_changed");
        // Git installed since, or `git init`: said as what happened (t-13694).
        let now_checkout = !info.git_root.is_empty()
            && agora_core::ProjectId::is_directory(&bindings.previous(&info));
        return Err(if now_checkout {
            changed.with("reason", "now_checkout")
        } else {
            changed
        });
    }
    let n = ctx.names.fetch_add(1, Ordering::SeqCst);
    let stamp = crate::grants::now_ms();
    let req = StartRequest {
        kind: a.kind.clone(),
        checkout: PathBuf::from(&info.path),
        worktree_root: ctx.worktree_root.clone(),
        name: format!("{}-{stamp:x}{n}", a.kind),
        base: None,
    };
    // Record only an explicitly confirmed identity. A failed process never owns or removes the existing directory.
    bindings.confirm(&info)?;
    drop(bindings);
    // t-19118: from now on this machine takes the hub's team and flow of the project, by the id read from the folder above. Before the
    // agent is made, as the hub states them again at its `AgentStarted`.
    if let Some(teams) = ctx.mesh.as_ref().and_then(|m| m.hub_statements()) {
        teams.met(&info.project_id);
    }
    wait_for_host(ctx, &a.kind);
    let mut sup = ctx.sup();
    if let Some(plan) = restart {
        let id = reuse.ok_or_else(|| invalid("agent.restart"))?;
        if &super::sessions::restart_plan(ctx, &sup, id)? != plan {
            return Err(invalid("agent.restart"));
        }
    }
    // Prompt launches are terminal starts, serialized through prompt_at_start by this supervisor lock.
    if prompt.is_some()
        && (!sup.accepts_prompt(&a.kind)
            || ctx.events.is_none()
            || !ctx.ledger.as_ref().is_some_and(|l| l.prompt_has_room()))
    {
        return Err(invalid("agent.prompt"));
    }
    // ADR-0154: and no agent of the node may hold it, checked under the lock the start is made under.
    if let Some(found) = &picked {
        super::sessions::refuse_held(ctx, &sup, found)?;
        sup.session_for_next_start(found.id.clone());
    }
    // t-606: a pending sign-in's start, signed in now, takes the id it had.
    if let Some(id) = reuse {
        sup.reuse_id_for_next_start(id.clone());
    }
    sup.prompt_for_next_start(prompt.as_ref().map(|(_, text)| text.clone()));
    sup.account_for_next_start(account);
    let prepared = sup.prepare_selected(
        &req,
        project,
        Path::new(&info.git_root),
        a.separate_worktree,
        &crate::launch_options::Requested {
            ids: a.launch_options.clone(),
            confirmed: a.confirmed_launch_options.clone(),
            // ADR-0066: a launch through the hub with settings was refused where the hub's commands enter (its
            // signature does not cover them yet); here they come from this machine's own socket.
            settings: a
                .settings
                .iter()
                .map(|st| (st.id.clone(), st.value.clone()))
                .collect(),
        },
        Instant::now(),
        Some(folder),
    );
    // Taken by the start's first step, under this lock: none of them reaches another start.
    sup.forget_reused_id();
    sup.forget_next_account();
    sup.prompt_for_next_start(None);
    sup.forget_next_session();
    // t-606: an ACP agent nobody signed in: the caller may keep this start for its sign-in.
    let mut note_sign_in = |e: &SupervisorError| {
        if let SupervisorError::SignInRequired { agent, methods, .. } = e {
            *needs = Some(NeedsSignIn {
                agent: agent.clone(),
                project_id: info.project_id.clone(),
                methods: methods.clone(),
            });
        }
    };
    // t-10623: a separate worktree (`git worktree add`) is made without the lock, then the start goes on under it again. Neither a
    // prompt launch nor a restart comes here: both are refused or built without a separate worktree.
    let prepared = match prepared {
        Ok(crate::supervisor::DirectoryStep::Worktree(step)) => {
            drop(sup);
            let made = step.make_worktree();
            sup = ctx.sup();
            sup.continue_selected(step, made, Instant::now())
        }
        other => other,
    };
    let id = match prepared {
        Ok(crate::supervisor::DirectoryStep::Started(id)) => id,
        // t-10623: `continue_selected` goes on in the worktree's folder, never to another worktree.
        Ok(crate::supervisor::DirectoryStep::Worktree(_)) => return Err(invalid("agent.id")),
        // t-6088 B1b: an adapter agent's adapter and its handshake (seconds for a real agent) are started without the lock, then
        // put back under it; what a refusal leaves (the adapter, a separate worktree) is ended once the lock is let go.
        Ok(crate::supervisor::DirectoryStep::Launch(mut launch)) => {
            drop(sup);
            let spawned = launch.spawn();
            sup = ctx.sup();
            match sup.put_back(launch, spawned, Instant::now()) {
                Ok(id) => id,
                Err(failed) => {
                    drop(sup);
                    let e = failed.undo();
                    note_sign_in(&e);
                    return Err(sup_err(e));
                }
            }
        }
        Err(e) => {
            note_sign_in(&e);
            return Err(sup_err(e));
        }
    };
    let view = sup
        .list()
        .into_iter()
        .find(|v| v.id == id)
        .ok_or_else(|| invalid("agent.id"))?;
    let has_terminal = sup.terminal(&id).is_some();
    let session = sup.session_of(&id);
    let launch = launch_of(&view);
    let path = view.worktree.to_string_lossy().into_owned();
    let workspace_id = format!("directory:{path}");
    let publishing = prompt.is_some() || restart.is_some();
    if let (Some((revision, _)), Some(ledger)) = (prompt, &ctx.ledger) {
        ledger.prompt_at_start(id.as_str(), revision);
    }
    if let (Some(_), Some(ledger)) = (restart, &ctx.ledger) {
        ledger.restart_spawned(id.as_str(), picked.is_none());
        ctx.chat
            .resumed(&id, seed, picked.is_none(), crate::grants::now_ms());
    }
    drop(sup);
    let publication = if publishing {
        Some(StartPublication(ctx, &id))
    } else {
        None
    };
    // P2-16: under a policy that refuses skipping, the agent's first reports are judged by the tick before it is announced;
    // waited for here, off the supervisor's lock (never in the tick), at most `FIRST_REPORT_WAIT`.
    crate::supervisor::await_first_reports(&ctx.supervisor, &id).map_err(sup_err)?;
    if let Some(ev) = &ctx.events {
        // ADR-0154: the entry the start's record makes in the session ledger is marked as picked in that same write.
        if let (Some(_), Some(ledger)) = (&picked, &ctx.ledger) {
            ledger.picked_at_start(id.as_str());
        }
        let git_root = if a.separate_worktree {
            let root = req.worktree_root.join(&req.name);
            agora_platform::canonicalize_plain(&root)
                .unwrap_or(root)
                .to_string_lossy()
                .into_owned()
        } else {
            info.git_root.clone()
        };
        ev.held_at_start(&ctx.supervisor, &id);
        ev.directory_agent_launched_with(
            &id,
            &v1::WorkspaceRegistered {
                workspace_id: workspace_id.clone(),
                node_id: ctx.node_id.clone(),
                project_id: info.project_id.clone(),
                path: path.clone(),
                git_root,
                branch: if a.separate_worktree {
                    format!("agent/{}", req.name)
                } else {
                    info.branch.clone()
                },
                managed_worktree: a.separate_worktree,
                // Counted by the Git watcher, woken below, which sends it as this workspace's status right after; a
                // `status` here (three git processes, seconds on Windows) only made the start answer later.
                files_changed: 0,
            },
            &a.kind,
            has_terminal,
            &launch,
            view.run_id,
        );
        ev.say_session_after_start(&ctx.supervisor, &id, session.as_ref());
    }
    // A close can arrive before the first tick. Preserve even the ordinary login explicitly.
    if let (Some(ledger), Some(account)) = (&ctx.ledger, &view.account) {
        ledger.set_account_in(id.as_str(), view.run_id, account, crate::grants::now_ms());
    }
    // ADR-0154: and again here, for a start recorded without it (the node's tick writes it too): the pick is in the session ledger
    // before the start is answered, so a restart right after never replaces the conversation with a new one. As every ledger write,
    // a failed one never stops the agent.
    if picked.is_some() {
        if let Some(ledger) = &ctx.ledger {
            ledger.set_picked_in(id.as_str(), view.run_id, true, crate::grants::now_ms());
        }
    }
    drop(publication);
    ctx.wake_git();
    Ok(v1::AgentLaunchResult {
        agent_id: id.as_str().into(),
        terminal_id: if has_terminal {
            terminal_id_of(&id)
        } else {
            String::new()
        },
        workspace_id,
        path,
    })
}

/// Release pending ledger state even when the first reports refuse the start.
struct StartPublication<'a>(&'a ControlContext, &'a AgentId);

impl Drop for StartPublication<'_> {
    fn drop(&mut self) {
        let Self(ctx, id) = *self;
        if let Some(ledger) = &ctx.ledger {
            if let (Some(code), Some(ev)) = (ledger.restart_published(id.as_str()), &ctx.events) {
                ev.record_exit(id, code, true, false, false);
            }
        }
    }
}

fn start_reviewed(
    ctx: &ControlContext,
    id: AgentId,
    plan: v1::AgentRestartPlan,
    signed: &v1::AgentRestartPlan,
    fresh: bool,
    prompt: Option<(String, String)>,
) -> Result<v1::CommandOk, Error> {
    let launch = v1::AgentLaunch {
        path: plan.path,
        project_id: plan.project_id,
        kind: plan.kind,
        account_id: plan.account_id,
        launch_options: plan.launch_options.clone(),
        confirmed_launch_options: plan.launch_options,
        settings: plan.settings,
        resume_session_id: if fresh {
            String::new()
        } else {
            plan.session_id
        },
        ..Default::default()
    };
    let started = launch_checked(ctx, &launch, Some(&id), &mut None, Some(signed), prompt)?;
    Ok(v1::CommandOk {
        result: Some(v1::command_ok::Result::AgentLaunch(started)),
    })
}

#[cfg(test)]
mod found_outside_tests {
    use super::found_outside_for;

    /// ADR-0069 Amendment B: only a kind that cannot start, and names a program, is looked for off the PATH.
    #[test]
    fn only_a_missing_program_is_looked_for_outside_the_path() {
        let probe = |p: &str| (p == "codex").then_some("~/.bun/bin");
        assert_eq!(found_outside_for(false, "codex", probe), "~/.bun/bin");
        assert_eq!(found_outside_for(true, "codex", probe), "");
        assert_eq!(found_outside_for(false, "", probe), "");
        assert_eq!(found_outside_for(false, "wstack", probe), "");
        // A program named by path is never searched for on the PATH: no hint either.
        assert_eq!(found_outside_for(false, "/opt/x/codex", probe), "");
        assert_eq!(found_outside_for(false, "tools/codex", probe), "");
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod stopped_give_back_tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct Capture(Mutex<Vec<v1::DispatchFailureReason>>);

    impl crate::mesh_server::RemoteLink for Capture {
        fn post(
            &self,
            _: &str,
            _: &str,
            _: &str,
            _: &[String],
            done: Box<dyn FnOnce(Result<(), String>) + Send>,
        ) {
            done(Err("unused".into()));
        }
        fn release_dispatch(
            &self,
            _: &str,
            _: &str,
            _: &str,
            reason: v1::DispatchFailureReason,
            done: Box<
                dyn FnOnce(Result<crate::mesh_server::BoardReply, crate::mesh_server::BoardError>)
                    + Send,
            >,
        ) {
            self.0.lock().unwrap().push(reason);
            done(Ok(crate::mesh_server::BoardReply {
                shared: true,
                result_json: "{}".into(),
            }));
        }
    }

    /// t-17752: an agent stopped with a shared-board flow prompt still queued gives it back as `Refused`.
    #[test]
    fn stopped_on_request_gives_queued_prompts_back_as_refused() {
        let dir = std::env::temp_dir().join(format!(
            "agora-stop-refused-{}-{}",
            std::process::id(),
            crate::daemon::now_ms()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let mesh = Arc::new(
            crate::mesh_server::MeshServer::new(&dir, agora_mesh::broker::Limits::default())
                .unwrap(),
        );
        let capture = Arc::new(Capture::default());
        mesh.set_remote(capture.clone());
        let agent = AgentId::new("a1");
        mesh.dispatches().queued(
            7,
            crate::task_dispatch::Given {
                agent: agent.clone(),
                task_id: "t-1".into(),
                shared: true,
                anchor: Some(crate::task_dispatch::DispatchAnchor {
                    project: "p".into(),
                    revision: 3,
                    previous: None,
                }),
                leader: None,
            },
        );
        let sup = crate::supervisor::Supervisor::new(crate::supervisor::SupervisorConfig {
            node: agora_core::NodeId::new("n"),
            restart: crate::supervisor::RestartPolicy::default(),
            terminal: crate::terminal::TerminalOptions::default(),
            limits: crate::supervisor::NodeLimits::default(),
        });
        let ctx = ControlContext::new(
            Arc::new(Mutex::new(sup)),
            Vec::new(),
            dir.join("worktrees"),
            "n".into(),
            None,
            Some(mesh),
            None,
            Arc::new(crate::chat::ChatBoard::new()),
        );
        let events = [SupervisorEvent::PromptsDropped {
            agent: agent.clone(),
            tags: vec![7],
        }];
        stopped_on_request(&ctx, &agent, &events);
        assert_eq!(
            *capture.0.lock().unwrap(),
            vec![v1::DispatchFailureReason::Refused]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
