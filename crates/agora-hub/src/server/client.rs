//! Serving a client's connection: authentication, the welcome, snapshots, and the client's loop.

use super::*;

/// Decides whether a bearer token is a signed-in user.
pub trait ClientAuth {
    fn check(&self, token: &str) -> bool;
    /// What the holder of a live token may do (ADR-0049); `None` when it is not one. The default is the owner's, which is what a
    /// hub with one person has always meant.
    fn access(&self, token: &str) -> Option<crate::users::Access> {
        self.check(token).then(|| crate::users::Access {
            role: crate::users::Role::Owner,
            user: "owner".into(),
            projects: None,
            session: String::new(),
        })
    }
}

/// The protocol generation a window speaks: windows send no `Hello`, and the hub's own is `schema/agora/v1`.
pub(super) const CLIENT_GENERATION: u32 = 1;

/// ADR-0106: the `Welcome` a window gets first on its connection, naming the role of the person it signed in as. Nothing was negotiated
/// (a window sends no `Hello`), so it carries no capabilities and no peer id. A hub not in team mode answers for its one person, the
/// owner ([`ClientAuth::access`]). A hint for the window only: every command is still checked against `access`.
pub(crate) fn client_welcome(access: &crate::users::Access, now_ms: u64) -> v1::Welcome {
    use crate::users::Role;
    let role = match access.role {
        Role::Owner => v1::PersonRole::Owner,
        Role::Member => v1::PersonRole::Member,
        Role::Viewer => v1::PersonRole::Viewer,
    };
    let mut welcome = v1::Welcome {
        chosen_generation: CLIENT_GENERATION,
        server_time_ms: now_ms,
        ..v1::Welcome::default()
    };
    welcome.set_person_role(role);
    welcome
}

pub(super) fn task_field_size(task: &v1::TaskSnapshot, tag: u32, payload: usize) -> usize {
    let len = task.encoded_len();
    let extra = prost::encoding::key_len(tag)
        + prost::encoding::encoded_len_varint(payload as u64)
        + payload;
    extra + prost::encoding::encoded_len_varint((len + extra) as u64)
        - prost::encoding::encoded_len_varint(len as u64)
}

/// ADR-0019 Amendment A decision 9: marks the snapshot's entry for the node of the hub's own home ([`crate::Hub::local_node`]), and no
/// other; with none known, none is marked.
pub(super) fn mark_hub_local(snapshot: &mut v1::Snapshot, local: Option<&str>) {
    for n in &mut snapshot.nodes {
        n.hub_local = local == Some(n.node_id.as_str());
    }
}

/// The wire form of the hub's view (ADR-0027). Ids are the hub-wide keys.
pub fn snapshot_of(view: &View, pos: u64) -> v1::Snapshot {
    snapshot_for_client(view, pos, true)
}

pub(super) fn snapshot_for_client(view: &View, pos: u64, owner: bool) -> v1::Snapshot {
    snapshot_for_client_marked(view, pos, owner, None)
}

/// [`snapshot_for_client`] with the node of the hub's own home marked (ADR-0019 Amendment A decision 9), for the owner only, before the
/// snapshot is fitted to its frame, so the mark's bytes count in that budget.
pub(super) fn snapshot_for_client_marked(
    view: &View,
    pos: u64,
    owner: bool,
    hub_local: Option<&str>,
) -> v1::Snapshot {
    fitted_snapshot(view, pos, owner, hub_local).0
}

/// G020: a task or lease whose element is bigger than this never goes into the snapshot but follows it, so one agent's long text
/// does not crowd the rest of a window's state out of the frame.
pub(super) const MAX_INLINE_ITEM: usize = 4 * 1024;

/// G020: the end of a text cut so its event fits one frame.
pub(super) const CUT_MARK: &str = "…";

/// The bytes one element of the repeated (or optional message) field `tag` takes, its key and length included.
fn element_size(tag: u32, len: usize) -> usize {
    prost::encoding::key_len(tag) + prost::encoding::encoded_len_varint(len as u64) + len
}

/// G020: keeps the whole items of one snapshot list that fit in `remaining`, in order, and says in the log how many it left out.
fn keep_fitting<T: Message>(items: Vec<T>, tag: u32, remaining: &mut usize, list: &str) -> Vec<T> {
    let mut kept = Vec::with_capacity(items.len());
    let mut cut = 0usize;
    for item in items {
        let size = element_size(tag, item.encoded_len());
        if size <= *remaining {
            *remaining -= size;
            kept.push(item);
        } else {
            cut += 1;
        }
    }
    if cut > 0 {
        crate::log_line!("snapshot.cut[list={list},count={cut}]");
    }
    kept
}

/// G020: a snapshot whose lists without a fitting of their own are over the frame keeps whole items of each, in a fixed order (the
/// pending approvals first), until the frame is full; the rest is left out (a log line says how many). Nothing else can say it at the
/// snapshot's position.
fn fit_core(snapshot: &mut v1::Snapshot) {
    if snapshot.encoded_len() <= DEFAULT_MAX_PAYLOAD {
        return;
    }
    let mut remaining = DEFAULT_MAX_PAYLOAD.saturating_sub(
        v1::Snapshot {
            pos: snapshot.pos,
            ..Default::default()
        }
        .encoded_len(),
    );
    let s = snapshot;
    // Pending approvals first: a card left out could not be answered from this window. Each is bounded on the node (an agent's
    // request at 512 bytes of action and 4 KiB of detail, a start card at its 16 KiB prompt) and an agent has at most 8 waiting.
    s.approvals = keep_fitting(
        std::mem::take(&mut s.approvals),
        7,
        &mut remaining,
        "approvals",
    );
    s.nodes = keep_fitting(std::mem::take(&mut s.nodes), 2, &mut remaining, "nodes");
    s.agents = keep_fitting(std::mem::take(&mut s.agents), 5, &mut remaining, "agents");
    s.terminals = keep_fitting(
        std::mem::take(&mut s.terminals),
        6,
        &mut remaining,
        "terminals",
    );
    s.checkouts = keep_fitting(
        std::mem::take(&mut s.checkouts),
        3,
        &mut remaining,
        "checkouts",
    );
    s.worktrees = keep_fitting(
        std::mem::take(&mut s.worktrees),
        4,
        &mut remaining,
        "worktrees",
    );
    s.workspaces = keep_fitting(
        std::mem::take(&mut s.workspaces),
        10,
        &mut remaining,
        "workspaces",
    );
    s.agent_workspaces = keep_fitting(
        std::mem::take(&mut s.agent_workspaces),
        11,
        &mut remaining,
        "agent_workspaces",
    );
    s.sign_ins = keep_fitting(
        std::mem::take(&mut s.sign_ins),
        15,
        &mut remaining,
        "sign_ins",
    );
    s.hub_record = keep_fitting(
        s.hub_record.take().into_iter().collect(),
        16,
        &mut remaining,
        "hub_record",
    )
    .pop();
}

/// G020: `body` as the hub's event at `pos`, its title or path cut (ending in [`CUT_MARK`]) when the event is over one frame; `None`
/// when even that does not fit (a log line says so).
pub(super) fn fitted_event(pos: u64, body: v1::event::Body) -> Option<v1::Event> {
    use v1::event::Body;
    let mut p = v1::PositionedEvent {
        pos,
        event: Some(v1::Event {
            producer_id: crate::ca::RESERVED_HUB_ID.to_string(),
            body: Some(body),
            ..Default::default()
        }),
    };
    let over = p.encoded_len().saturating_sub(DEFAULT_MAX_PAYLOAD);
    if over > 0 {
        let text = match p.event.as_mut().and_then(|e| e.body.as_mut()) {
            Some(Body::TaskChanged(t)) => Some(&mut t.title),
            Some(Body::LeaseGranted(l)) => Some(&mut l.path),
            _ => None,
        };
        if let Some(text) = text {
            if let Some(mut end) = text.len().checked_sub(over + CUT_MARK.len()) {
                while !text.is_char_boundary(end) {
                    end -= 1;
                }
                text.truncate(end);
                text.push_str(CUT_MARK);
            }
        }
        if p.encoded_len() > DEFAULT_MAX_PAYLOAD {
            crate::log_line!("snapshot.cut[list=event,count=1]");
            return None;
        }
    }
    p.event
}

/// G020: the snapshot a window gets, fitted to one frame, and the hub's events that follow it at its position with what did not fit:
/// the board metadata of its tasks, then each task left out (with its metadata) and each lease left out. Both come from the view the
/// window may see (the owner's shown view, a member's cut), so the events never say more than the snapshot could.
pub(super) fn fitted_snapshot(
    view: &View,
    pos: u64,
    owner: bool,
    hub_local: Option<&str>,
) -> (v1::Snapshot, Vec<v1::Event>) {
    // ADR-0103: keep the original view for the history filter, which needs to see forgotten machines and agents.
    let recent_messages = view.recent_messages();
    // ADR-0073: forgotten machines and what they ran are not shown.
    let shown = view.shown();
    let view: &View = &shown;
    let mut snapshot = v1::Snapshot {
        local_review_boards: Vec::new(),
        // ADR-0086 step 2: the owner's only (a member's or scoped window's cut never holds it: `Scope::filter_view`).
        hub_record: if owner { view.hub_record.clone() } else { None },
        // t-606: the pending sign-ins, the owner's only (signing an agent in acts for the machine's account).
        sign_ins: if owner {
            view.sign_ins
                .iter()
                .filter_map(|(key, required)| {
                    let node = key.split_once('/')?.0;
                    // t-606 step B: a running terminal sign-in's terminal is `t-signin-<agent>` (the node names it so).
                    let terminal = format!("t-signin-{}", required.agent_id);
                    let running = view.terminals.contains_key(&format!("{node}/{terminal}"));
                    Some(v1::SignInSnapshot {
                        node_id: node.to_string(),
                        required: Some(required.clone()),
                        terminal_id: if running { terminal } else { String::new() },
                    })
                })
                .collect()
        } else {
            Vec::new()
        },
        recent_messages: Vec::new(),
        workspaces: view.workspaces.values().cloned().collect(),
        agent_workspaces: view
            .agent_workspaces
            .iter()
            .map(|(agent, workspace)| v1::AgentWorkspaceBound {
                agent_id: agent.clone(),
                workspace_id: workspace.clone(),
            })
            .collect(),
        pos,
        nodes: view
            .nodes
            .iter()
            .map(|(id, n)| v1::NodeSnapshot {
                node_id: id.clone(),
                hostname: n.hostname.clone(),
                os: n.os.clone(),
                build: n.build.clone(),
                online: n.online,
                agents_running: n.agents_running,
                terminals_open: n.terminals_open,
                memory_used_bytes: n.memory_used_bytes,
                last_event_ms: n.last_event_ms,
                trusted_device_ids: view.trusted_devices.get(id).cloned().unwrap_or_default(),
                binary: if owner {
                    n.binary.clone()
                } else {
                    crate::scope::short_binary(&n.binary)
                },
                release_target: n.release_target.clone(),
                update_channel: n.update_channel.clone(),
                update_auto: n.update_auto.clone(),
                update_auto_off: n.update_auto_off.clone(),
                // ADR-0019 Amendment A decision 9: set only for the owner's window, by `mark_hub_local`.
                hub_local: false,
                cpu_count: n.machine.cpu_count,
                cpu_busy_permille: n.machine.cpu_busy_permille,
                memory_total_bytes: n.machine.memory_total_bytes,
                memory_available_bytes: n.machine.memory_available_bytes,
                disks: n.machine.disks.clone(),
                workspaces_bytes: n.machine.workspaces_bytes,
                resources_at_ms: n.machine.at_ms,
                // ADR-0132: only the current link's word, and only while the node is connected.
                capabilities: n
                    .capabilities
                    .as_ref()
                    .filter(|(generation, _)| n.online && *generation == n.link_generation)
                    .map(|(_, names)| v1::NodeCapabilities {
                        names: names.clone(),
                    }),
            })
            .collect(),
        checkouts: view
            .checkouts
            .iter()
            .map(|(id, (node, project, path))| v1::CheckoutSnapshot {
                checkout_id: id.clone(),
                node_id: node.clone(),
                project_id: project.clone(),
                path: path.clone(),
            })
            .collect(),
        worktrees: view
            .worktrees
            .iter()
            .map(|(id, w)| v1::WorktreeSnapshot {
                worktree_id: id.clone(),
                checkout_id: w.checkout_id.clone(),
                path: w.path.clone(),
                branch: w.branch.clone(),
                files_changed: w.files_changed,
                insertions: w.insertions,
                deletions: w.deletions,
                head_commit: w.head_commit.clone(),
            })
            .collect(),
        agents: view
            .agents
            .iter()
            .filter(|(_, a)| !a.forgotten)
            .map(|(id, a)| v1::AgentSnapshot {
                agent_id: id.clone(),
                node_id: a.node_id.clone(),
                project_id: a.project_id.clone(),
                worktree_id: a.worktree_id.clone(),
                kind: a.kind.clone(),
                state: a.state as i32,
                reported: a.reported,
                session_id: a.session_id.clone(),
                running: a.running,
                exit_code: a.exit_code,
                input_tokens: a.input_tokens,
                output_tokens: a.output_tokens,
                parent_agent_id: a.parent_agent_id.clone(),
                parent_node_id: a.parent_node_id.clone(),
                parent_node_agent_id: a.parent_node_agent_id.clone(),
                interrupted: a.interrupted.is_some(),
                resumable: a.interrupted.as_ref().is_some_and(|i| i.resumable),
                interrupted_at_ms: a.interrupted.as_ref().map_or(0, |i| i.at_ms),
                folder: a
                    .interrupted
                    .as_ref()
                    .map(|i| i.folder.clone())
                    .unwrap_or_default(),
                still_running: a.interrupted.as_ref().is_some_and(|i| i.still_running),
                launch_options: a.launch_options.clone(),
                skips_permissions: a.skips_permissions,
                // ADR-0101: only a running agent holds always answers.
                always_allowed: if a.running {
                    a.always_allowed
                        .iter()
                        .map(|(_, action)| action.clone())
                        .collect()
                } else {
                    Vec::new()
                },
                // ADR-0094: only a running plain terminal runs something inside.
                runs_inside: if a.running {
                    a.runs_inside.clone()
                } else {
                    String::new()
                },
                model: agent_model(a),
                effort: agent_effort(a),
                confinement: a.confinement.clone(),
                confinement_on_restart: a.confinement_on_restart.clone(),
                // ADR-0134 decision 4 (M3.10): the owner's only (a member's or scoped window's view has it emptied by the scope).
                account_id: if owner {
                    a.account_id.clone()
                } else {
                    String::new()
                },
                launch_settings: a
                    .launch_settings
                    .iter()
                    .map(|(id, value)| v1::LaunchSetting {
                        id: id.clone(),
                        value: value.clone(),
                    })
                    .collect(),
                shared_items: a
                    .shared_items
                    .iter()
                    .map(|(name, item_hash)| v1::SharedItemRef {
                        name: name.clone(),
                        item_hash: item_hash.clone(),
                    })
                    .collect(),
                ..session_snapshot(&a.session)
            })
            .collect(),
        terminals: view
            .terminals
            .iter()
            .map(|(id, t)| v1::TerminalSnapshot {
                terminal_id: id.clone(),
                node_id: t.node_id.clone(),
                agent_id: t.agent_id.clone(),
                title: t.title.clone(),
            })
            .collect(),
        approvals: view
            .approvals
            .iter()
            .map(|(id, a)| v1::ApprovalSnapshot {
                approval_id: id.clone(),
                agent_id: a.agent_id.clone(),
                action: a.action.clone(),
                detail: a.detail.clone(),
                expires_at_ms: a.expires_at_ms,
                scopes: a.scopes.clone(),
                always_label: a.always_label.clone(),
                always_option_id: a.always_option_id.clone(),
                signed_detail: a.signed_detail,
            })
            .collect(),
        tasks: Vec::new(),
        leases: Vec::new(),
        task_handoff_deliveries: Vec::new(),
        review_enabled_project_ids: Vec::new(),
    };
    if owner {
        mark_hub_local(&mut snapshot, hub_local);
    }
    fit_core(&mut snapshot);
    let mut remaining = DEFAULT_MAX_PAYLOAD.saturating_sub(snapshot.encoded_len());
    // G020 follow-up: what has no way to arrive after the snapshot is fitted first: the projects with Review on, the handoff deliveries
    // (the open ones first) and the recent messages (at most their own 256 KiB). Tasks and leases come after them: what of those does not
    // fit follows the snapshot as the hub's events, so a big board no longer crowds the messages out.
    for project in &view.review_projects {
        let size = prost::encoding::key_len(14)
            + prost::encoding::encoded_len_varint(project.len() as u64)
            + project.len();
        if size <= remaining {
            remaining -= size;
            snapshot.review_enabled_project_ids.push(project.clone());
        }
    }
    if owner {
        let mut statuses: Vec<_> = view.handoff_deliveries.values().collect();
        statuses.sort_unstable_by_key(|(seq, status)| {
            (crate::handoff::is_settled(status), std::cmp::Reverse(*seq))
        });
        let mut selected = Vec::new();
        for (seq, status) in statuses {
            let len = status.encoded_len();
            let size = prost::encoding::key_len(13)
                + prost::encoding::encoded_len_varint(len as u64)
                + len;
            if size <= remaining {
                remaining -= size;
                selected.push((*seq, status.clone()));
            }
        }
        selected.sort_unstable_by_key(|(seq, _)| *seq);
        snapshot.task_handoff_deliveries = selected.into_iter().map(|(_, status)| status).collect();
    }
    if !recent_messages.is_empty() {
        // Each size includes the repeated field's tag and length. Keep the newest messages that fit, then send them oldest first.
        for message in recent_messages.iter().rev() {
            if message.size > remaining {
                break;
            }
            remaining -= message.size;
            snapshot.recent_messages.push(v1::PositionedEvent {
                pos: message.pos,
                event: Some(message.event.clone()),
            });
        }
        snapshot.recent_messages.reverse();
    }
    // G020: tasks and leases, whole, while they fit; the rest follows the snapshot as the hub's events.
    let mut task_overflow = Vec::new();
    for task in view.tasks.iter().map(|(key, t)| v1::TaskSnapshot {
        task_id: key
            .rsplit_once('/')
            .map_or(key.as_str(), |(_, id)| id)
            .to_string(),
        project_id: t.project_id.clone(),
        title: t.title.clone(),
        claimed_by_agent_id: t.owner.clone(),
        done: t.done,
        review: None,
        parent_task_id: None,
        pickup_eligible: false,
        picked_up: None,
        anchor: None,
        local_board_node_id: String::new(),
    }) {
        let size = element_size(8, task.encoded_len());
        if size <= MAX_INLINE_ITEM && size <= remaining {
            remaining -= size;
            snapshot.tasks.push(task);
        } else {
            task_overflow.push(task);
        }
    }
    let mut lease_overflow = Vec::new();
    for lease in view
        .leases
        .values()
        .map(|(agent, path, exp)| v1::LeaseSnapshot {
            agent_id: agent.clone(),
            path: path.clone(),
            expires_at_ms: *exp,
        })
    {
        let size = element_size(9, lease.encoded_len());
        if size <= MAX_INLINE_ITEM && size <= remaining {
            remaining -= size;
            snapshot.leases.push(lease);
        } else {
            lease_overflow.push(lease);
        }
    }
    for task in &mut snapshot.tasks {
        let key = format!("{}/{}", task.project_id, task.task_id);
        if let Some(review) = view.task_reviews.get(&key) {
            let size = task_field_size(task, 6, review.encoded_len());
            if size <= remaining {
                remaining -= size;
                task.review = Some(review.clone());
            }
        }
        if let Some(parent) = view
            .tasks
            .get(&key)
            .and_then(|task| task.parent_task_id.as_ref())
        {
            let size = task_field_size(task, 7, parent.len());
            if size <= remaining {
                remaining -= size;
                task.parent_task_id = Some(parent.clone());
            }
        }
        if let Some(anchor) = view.tasks.get(&key).and_then(|t| t.anchor.as_ref()) {
            let size = task_field_size(task, 10, anchor.encoded_len());
            if size <= remaining {
                remaining -= size;
                task.anchor = Some(anchor.clone());
            }
        }
        // ADR-0131: the pickup mark and the last pickup, when they fit (else sent after the snapshot).
        if let Some(t) = view.tasks.get(&key) {
            if t.pickup_eligible {
                // A bool is its key and one byte, as a field with an empty payload is.
                let size = task_field_size(task, 8, 0);
                if size <= remaining {
                    remaining -= size;
                    task.pickup_eligible = true;
                }
            }
            if let Some(picked) = &t.picked_up {
                let size = task_field_size(task, 9, picked.encoded_len());
                if size <= remaining {
                    remaining -= size;
                    task.picked_up = Some(picked.clone());
                }
            }
        }
    }
    let mut overflow = task_metadata_overflow(view, &snapshot);
    for task in task_overflow {
        overflow.push(v1::event::Body::TaskChanged(v1::TaskChanged {
            task_id: task.task_id.clone(),
            project_id: task.project_id.clone(),
            title: task.title.clone(),
            claimed_by_agent_id: task.claimed_by_agent_id.clone(),
            done: task.done,
        }));
        task_omitted(view, &task, &mut overflow);
    }
    overflow.extend(lease_overflow.into_iter().map(|l| {
        v1::event::Body::LeaseGranted(v1::LeaseGranted {
            agent_id: l.agent_id,
            path: l.path,
            expires_at_ms: l.expires_at_ms,
        })
    }));
    let mut events: Vec<_> = overflow
        .into_iter()
        .filter_map(|body| fitted_event(pos, body))
        .collect();
    fit_local_boards(view, pos, &mut remaining, &mut snapshot, &mut events);
    (snapshot, events)
}

/// Keep the writer distinct from the project and task ID, both in the
/// snapshot and in overflow updates at the snapshot position.
fn fit_local_boards(
    view: &View,
    pos: u64,
    remaining: &mut usize,
    snapshot: &mut v1::Snapshot,
    overflow: &mut Vec<v1::Event>,
) {
    use v1::event::Body;
    use v1::local_task_board_changed::Task;

    for ((writer, project), board) in view.local_boards.iter() {
        if board.state == v1::LocalTaskBoardState::Promoted {
            continue;
        }
        let metadata = v1::LocalReviewBoardSnapshot {
            node_id: writer.clone(),
            project_id: project.clone(),
            revision: board.revision,
            state: board.state as i32,
        };
        let emit = |state: i32, task, overflow: &mut Vec<_>| {
            if let Some(mut event) = fitted_event(
                pos,
                Body::LocalTaskBoardChanged(v1::LocalTaskBoardChanged {
                    project_id: project.clone(),
                    revision: board.revision,
                    state,
                    task,
                }),
            ) {
                event.producer_id.clone_from(writer);
                overflow.push(event);
            }
        };
        let size = element_size(17, metadata.encoded_len());
        if size <= *remaining {
            *remaining -= size;
            snapshot.local_review_boards.push(metadata);
        } else {
            // Inline cards would arrive before the overflow board's identity.
            emit(board.state as i32, None, overflow);
            for row in board.tasks.values() {
                emit(0, Some(Task::Upsert(row.clone())), overflow);
            }
            continue;
        }
        for row in board.tasks.values() {
            let task = v1::TaskSnapshot {
                task_id: row.task_id.clone(),
                project_id: project.clone(),
                title: row.title.clone(),
                claimed_by_agent_id: row.claimed_by_agent_id.clone(),
                done: row.done,
                review: row.review.clone(),
                parent_task_id: row.parent_task_id.clone(),
                anchor: row.anchor.clone(),
                local_board_node_id: writer.clone(),
                ..Default::default()
            };
            let size = element_size(8, task.encoded_len());
            if size <= MAX_INLINE_ITEM && size <= *remaining {
                *remaining -= size;
                snapshot.tasks.push(task);
            } else {
                emit(0, Some(Task::Upsert(row.clone())), overflow);
            }
        }
    }
}

/// A signed-in client: waits for `Subscribe`, answers with a snapshot or the backlog, then pushes live events until
/// either side ends. A client that falls too far behind is dropped by the hub and must resubscribe.
pub async fn serve_client<S>(conn: Conn<S>, hub: &Hub, first: Frame) -> Result<(), ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    serve_client_as(conn, hub, first, &|| {
        Some(crate::users::Access {
            role: crate::users::Role::Owner,
            user: "owner".into(),
            projects: None,
            session: String::new(),
        })
    })
    .await
}

/// [`serve_client`] for a person with a role (ADR-0049). `role` is asked for every command, so a demotion or a removed person takes
/// effect at once; `None` ends the connection.
pub async fn serve_client_as<S>(
    conn: Conn<S>,
    hub: &Hub,
    first: Frame,
    access: &(dyn Fn() -> Option<crate::users::Access> + Sync),
) -> Result<(), ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    serve_client_while(conn, hub, first, access, &|| true).await
}

/// [`serve_client_as`] that also ends the connection as soon as `valid` turns false (a session that expired, was signed out or
/// revoked). Only the client's part is raced against it, so commands already on its way still get their outcome recorded.
pub(super) async fn serve_client_while<S>(
    conn: Conn<S>,
    hub: &Hub,
    first: Frame,
    access: &(dyn Fn() -> Option<crate::users::Access> + Sync),
    valid: &(dyn Fn() -> bool + Sync),
) -> Result<(), ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let mut inflight: Vec<Inflight> = Vec::new();
    // The connection is moved in, so it is closed when the client's part ends, whichever way it ends.
    let result = tokio::select! {
        r = serve_client_loop(conn, hub, first, access, &mut inflight) => r,
        () = still(valid) => Err(ServeError::Refused),
    };
    finish_unanswered(hub, inflight).await;
    result
}

/// Commands still on their way when the client left (a reload, a closed tab) or was refused: nobody will read their answers, but
/// the audit trail (ADR-0049) says how each one really ended, the node's answer, `node.offline` or `node.timeout`, instead of
/// staying `sent` for good (L17).
pub(super) async fn finish_unanswered(hub: &Hub, mut inflight: Vec<Inflight>) {
    // answer_ready's swap_remove can put a newer request before an older one. Waiting on the later deadline first would let
    // an older request's late reply queue up and beat its expired timeout when we finally poll it. Visit the earliest deadline first.
    inflight.sort_unstable_by_key(|item| item.deadline);
    for item in inflight {
        let Some(id) = item.audit else { continue };
        let audit = crate::audit::Audit::new(hub.store());
        let _ = match item.answered {
            Some(Ok(r)) => {
                audit.finish_response(id, &r, item.fresh_command, item.approval_decision, now_ms())
            }
            Some(Err(_)) => audit.finish(id, ErrorCode::NodeOffline.as_str()),
            None => match tokio::time::timeout_at(item.deadline, item.reply).await {
                Ok(Ok(r)) => audit.finish_response(
                    id,
                    &r,
                    item.fresh_command,
                    item.approval_decision,
                    now_ms(),
                ),
                Ok(Err(_)) => audit.finish(id, ErrorCode::NodeOffline.as_str()),
                Err(_) => audit.finish(id, ErrorCode::NodeTimeout.as_str()),
            },
        };
    }
}

pub(super) async fn serve_client_loop<S>(
    mut conn: Conn<S>,
    hub: &Hub,
    first: Frame,
    access: &(dyn Fn() -> Option<crate::users::Access> + Sync),
    inflight: &mut Vec<Inflight>,
) -> Result<(), ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    if (first.stream_id, first.kind) != (STREAM_EVENTS, kinds::SUBSCRIBE) {
        return Err(invalid("frame"));
    }
    let sub = v1::Subscribe::decode(first.payload.as_slice()).map_err(|_| invalid("subscribe"))?;
    let current = access().ok_or(ServeError::Refused)?;
    // ADR-0086 step 3: a hub that stepped down serves no window.
    if let Some(r) = hub.superseded() {
        return Err(ServeError::Protocol(
            Error::new(ErrorCode::HubSuperseded).with("epoch", r.epoch.to_string().as_str()),
        ));
    }
    // ADR-0106: the first frame a window gets says the role of the person it signed in as, for this connection (a change of role or
    // grants ends it, below). A window sends no `Hello`, so this `Welcome` comes unasked, before the snapshot; an older window ignores
    // a control frame it does not use.
    conn.send(&frame(
        STREAM_CONTROL,
        kinds::WELCOME,
        v1::Welcome {
            // ADR-0086 step 2: the hub's epoch, for every window (a number, nothing of the record itself).
            hub_epoch: hub.hub_epoch(),
            ..client_welcome(&current, now_ms())
        }
        .encode_to_vec(),
    ))
    .await?;
    // A member or viewer gets a snapshot cut to their projects, whatever position they ask from (a replay from the log would be
    // everyone's), and from then on only the events that are theirs (ADR-0049).
    let restricted = current.projects.is_some();
    // ADR-0069: only the owner sees the full path of a machine's own executable; everyone else its file name.
    let owner = current.role == crate::users::Role::Owner;
    // ADR-0019 Amendment A decision 9: the mark rides only snapshots, so an owner who last synced before it changed (or before this hub
    // process first looked) takes a snapshot rather than a replay.
    let (hub_local, after_pos) = if owner && !restricted {
        hub.local_mark_for(sub.after_pos)
    } else {
        (None, sub.after_pos)
    };
    let mut subscription = hub.subscribe(if restricted { None } else { after_pos })?;
    // Taken out of the subscription, which lives as long as the connection, and dropped once it is sent: the view it holds shares the
    // hub's message rings (ADR-0103), and a window that kept it would keep messages the hub has since let go, and make the hub copy the
    // rings at its next message.
    let snapshot = subscription.snapshot.take();
    let mut scope = None;
    if let Some((view, pos)) = &snapshot {
        let (body, overflow) = match &current.projects {
            Some(projects) => {
                let s = crate::scope::Scope::from_view(projects.clone(), view);
                let cut = s.filter_view(view);
                scope = Some(s);
                fitted_snapshot(&cut, *pos, true, None)
            }
            // ADR-0019 Amendment A decision 9: the owner's window learns which machine runs from the hub's own home.
            None => fitted_snapshot(view, *pos, owner, hub_local.as_deref()),
        };
        conn.send(&frame(STREAM_EVENTS, kinds::SNAPSHOT, body.encode_to_vec()))
            .await?;
        // G020: what did not fit follows at the snapshot's position, from the same view.
        for event in overflow {
            send_positioned(&mut conn, &crate::hub::Delivered { pos: *pos, event }).await?;
        }
        if owner && scope.is_none() && !view.handoff_deliveries.is_empty() {
            // Active reservations must stay reachable even when the base snapshot fills the frame.
            let included: std::collections::BTreeSet<_> = body
                .task_handoff_deliveries
                .iter()
                .map(|status| status.delivery_id.as_str())
                .collect();
            let mut overflow: Vec<_> = view
                .handoff_deliveries
                .values()
                .filter(|(_, status)| {
                    !crate::handoff::is_settled(status)
                        && !included.contains(status.delivery_id.as_str())
                })
                .collect();
            overflow.sort_unstable_by_key(|(seq, _)| *seq);
            for (seq, status) in overflow {
                send_positioned(
                    &mut conn,
                    &crate::hub::Delivered {
                        pos: *pos,
                        event: v1::Event {
                            producer_id: crate::ca::RESERVED_HUB_ID.into(),
                            seq: *seq,
                            at_ms: status.changed_at_ms,
                            body: Some(v1::event::Body::TaskHandoffDeliveryChanged(status.clone())),
                        },
                    },
                )
                .await?;
            }
        }
    }
    // ADR-0090: the snapshot has no field for an agent's config options and slash commands; the last report of each follows it as
    // the event the node sent, at the snapshot's position (a window applies these two, which replace, at its own position). Only
    // what the window may see: the cut view of a member, the shown view of the owner.
    if let Some((view, pos)) = &snapshot {
        let replay = match &scope {
            Some(s) => s.filter_view(view).session_replay(),
            None => view.session_replay(),
        };
        for event in replay {
            send_positioned(&mut conn, &crate::hub::Delivered { pos: *pos, event }).await?;
        }
    }
    // ADR-0130 Amendment B: the last log position this window was sent, at which a person's own notice hint goes (a window takes it at
    // the position it is at), and the person's hint counter as this connection last saw it (the window reads its page as it connects).
    let mut last_pos = snapshot
        .as_ref()
        .map_or(sub.after_pos.unwrap_or(0), |(_, pos)| *pos);
    let mut seen_hint = hub.personal_hint(&current.user);
    drop(snapshot);
    for d in &subscription.backlog {
        send_shown(
            &mut conn,
            hub,
            d,
            owner,
            owner && !restricted,
            &current.user,
        )
        .await?;
        last_pos = last_pos.max(d.pos);
    }
    let mut checked = tokio::time::Instant::now();
    let (relays, relay_frames) = hub.router().client();
    // ADR-0139: a window that pays with credits has at most RELAY_BUDGET relayed payload bytes in flight that it has not read; the rest
    // waits in its fair queue. An older window (no `relay_credits`) is not paced.
    let paced = sub.relay_credits;
    let mut room: i64 = RELAY_BUDGET;
    // ADR-0065: only the owner is told who is asking to join (the card carries the number); memory only, never the event log.
    let mut pair_feed = None;
    if owner && hub.pairing().enabled() {
        let (feed, cards) = crate::pairing_net::WindowFeed::start(hub);
        for f in cards {
            conn.send(&f).await?;
        }
        pair_feed = Some(feed);
    }
    loop {
        answer_ready(&mut conn, inflight, hub, scope.as_ref(), access).await?;
        if let Some(feed) = pair_feed.as_mut() {
            for f in feed.poll(hub) {
                conn.send(&f).await?;
            }
        }
        // Terminal frames from nodes, as far as the window's credit goes, and streams the hub ended.
        while !paced || room > 0 {
            let Some(rf) = relay_frames.try_recv() else {
                break;
            };
            if paced {
                room = room.saturating_sub(i64::try_from(rf.payload.len()).unwrap_or(i64::MAX));
            }
            conn.send(&frame(rf.stream, rf.kind, rf.payload)).await?;
        }
        for s in relays.take_closed() {
            conn.send(&frame(s, STREAM_CLOSE, Vec::new())).await?;
        }
        // A role or a grant that changed ends this connection; the client reconnects into what it may now see.
        if checked.elapsed() >= Duration::from_secs(1) {
            checked = tokio::time::Instant::now();
            if access().as_ref() != Some(&current) {
                return Err(ServeError::Refused);
            }
        }
        // Push whatever is waiting; a closed channel means the hub dropped this client for being too slow.
        loop {
            match subscription.live.try_recv() {
                Ok(d) => {
                    if scope.as_mut().is_none_or(|s| s.admit(&d.event)) {
                        send_shown(
                            &mut conn,
                            hub,
                            &d,
                            owner,
                            owner && !restricted,
                            &current.user,
                        )
                        .await?;
                        last_pos = last_pos.max(d.pos);
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => return Ok(()),
            }
        }
        // ADR-0130 Amendment B: this person's own notices changed: a content-free hint for this window only, never through the log.
        let hint = hub.personal_hint(&current.user);
        if hint != seen_hint {
            seen_hint = hint;
            let event = v1::Event {
                producer_id: crate::ca::RESERVED_HUB_ID.into(),
                seq: 0,
                at_ms: now_ms(),
                body: Some(v1::event::Body::PersonalNoticesChanged(
                    v1::PersonalNoticesChanged {},
                )),
            };
            send_positioned(
                &mut conn,
                &crate::hub::Delivered {
                    pos: last_pos,
                    event,
                },
            )
            .await?;
        }
        // Watching the connection too: a client that went away ends this task.
        // A terminal frame from a node wakes this loop at once (input and output latency must not wait for the next tick).
        let received = tokio::select! {
            r = tokio::time::timeout(PUSH, conn.recv()) => r,
            Some(rf) = relay_frames.recv(), if !paced || room > 0 => {
                if paced {
                    room = room.saturating_sub(i64::try_from(rf.payload.len()).unwrap_or(i64::MAX));
                }
                conn.send(&frame(rf.stream, rf.kind, rf.payload)).await?;
                continue;
            }
            // A node answered: sent at the top of the loop, now (`answer_ready`).
            () = an_answer(inflight) => continue,
        };
        match received {
            Ok(Ok(Some(f))) => match (f.stream_id, f.kind) {
                // A command; a terminal subscription arrives on the dynamic stream the client chose for it.
                (stream, 0) if stream == STREAM_COMMANDS || stream >= FIRST_DYNAMIC_STREAM => {
                    let Some(who) = access() else {
                        return Err(ServeError::Refused);
                    };
                    if who != current {
                        return Err(ServeError::Refused);
                    }
                    forward_command(
                        &mut conn,
                        hub,
                        &relays,
                        inflight,
                        stream,
                        &f.payload,
                        Caller {
                            who: &who,
                            scope: scope.as_ref(),
                        },
                    )
                    .await?;
                }
                (stream, STREAM_CLOSE) if stream >= FIRST_DYNAMIC_STREAM => relays.close(stream),
                // ADR-0139: the window read that many more relayed bytes; never more room than the budget.
                (STREAM_CONTROL, kinds::RELAY_CREDIT) if paced => {
                    if let Ok(c) = v1::RelayCredit::decode(f.payload.as_slice()) {
                        let bytes = i64::try_from(c.bytes).unwrap_or(i64::MAX);
                        room = room.saturating_add(bytes).min(RELAY_BUDGET);
                    }
                }
                // A window checks that the hub is still there (protocol section 1): answered at once, whatever else is queued.
                (STREAM_CONTROL, kinds::PING) => {
                    conn.send(&frame(STREAM_CONTROL, kinds::PONG, f.payload))
                        .await?;
                }
                _ => {}
            },
            Err(_) => {}
            Ok(Ok(None)) => return Ok(()),
            Ok(Err(e)) => return Err(e.into()),
        }
    }
}

/// ADR-0139: relayed payload bytes a window that pays with credits may have in flight, not yet read.
pub(super) const RELAY_BUDGET: i64 = 256 * 1024;

/// Longest a client waits for a node's answer to a routed command.
pub(super) const COMMAND_DEADLINE: Duration = Duration::from_secs(30);
/// Routed commands one client may have waiting at once.
pub(super) const MAX_INFLIGHT: usize = 256;
/// Mesh posts one node may have waiting at once (ADR-0031).
pub(super) const MAX_NODE_POSTS: usize = 64;

#[cfg(test)]
mod local_board_snapshot_tests {
    use super::*;
    use v1::event::Body;
    use v1::local_task_board_changed::Task;

    #[test]
    fn local_review_snapshot_and_overflow_keep_the_writer_and_scope() {
        let mut view = View::default();
        for writer in ["a", "b"] {
            view.checkouts.insert(
                writer.into(),
                (writer.into(), "p".into(), "/project".into()),
            );
            view.apply(&v1::Event {
                producer_id: writer.into(),
                seq: 1,
                body: Some(Body::LocalTaskBoardChanged(v1::LocalTaskBoardChanged {
                    project_id: "p".into(),
                    revision: 1,
                    task: Some(Task::Upsert(v1::LocalTaskBoardRow {
                        task_id: "t-1".into(),
                        title: writer.into(),
                        ..Default::default()
                    })),
                    ..Default::default()
                })),
                ..Default::default()
            });
        }
        let snapshot = snapshot_of(&view, 9);
        let keys: Vec<_> = snapshot
            .tasks
            .iter()
            .map(|task| (task.local_board_node_id.as_str(), task.task_id.as_str()))
            .collect();
        assert_eq!(keys, [("a", "t-1"), ("b", "t-1")]);

        let mut scope = crate::scope::Scope::from_view(["b/p".into()].into(), &view);
        let scoped = scope.filter_view(&view);
        let mut snapshot = v1::Snapshot::default();
        let mut overflow = Vec::new();
        fit_local_boards(&scoped, 9, &mut 0, &mut snapshot, &mut overflow);
        assert!(snapshot.local_review_boards.is_empty() && snapshot.tasks.is_empty());
        assert_eq!(overflow.len(), 2);
        assert!(overflow
            .iter()
            .all(|event| event.producer_id == "b" && scope.admit(event)));
        assert!(matches!(
            overflow[1].body.as_ref(),
            Some(Body::LocalTaskBoardChanged(v1::LocalTaskBoardChanged { task: Some(Task::Upsert(row)), .. }))
            if row.task_id == "t-1" && row.title == "b"
        ));
    }
}
