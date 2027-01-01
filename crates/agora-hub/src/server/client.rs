//! Serving a client's connection: authentication, the welcome, snapshots, and the client's loop.

use super::life::Life;
use super::*;
use std::collections::{BTreeMap, BTreeSet};

/// The longest a session check may wait. A live browser window has this silence deadline.
const ACCESS_WAIT: Duration = super::life::CLIENT_SILENCE;

/// The command frame has already been read when this waits. If the peer closes
/// during the wait, a permitted command still runs when the lock clears, as before.
/// Dropping this future makes no access decision and routes no command.
pub(super) async fn access_when_ready(
    access: &(dyn Fn() -> Option<crate::users::Access> + Sync),
    ready: Option<&(dyn Fn() -> Option<Option<crate::users::Access>> + Sync)>,
    limit: Duration,
    valid: &(dyn Fn() -> bool + Sync),
    turn: &tokio::sync::Semaphore,
) -> Option<crate::users::Access> {
    if !valid() {
        return None;
    }
    let Some(ready) = ready else {
        return access();
    };
    let deadline = tokio::time::Instant::now() + limit;
    // With no contention, the normal command path does not enter the queue.
    // Once a waiter owns the turn, new checks do not barge into its free gap.
    if turn.available_permits() > 0 {
        if let Some(decision) = ready() {
            return decision;
        }
    }
    // Preserve this acquire future across validity checks so the FIFO place is not lost.
    let acquire = turn.acquire();
    tokio::pin!(acquire);
    let _permit = loop {
        if !valid() {
            return None;
        }
        tokio::select! {
            biased;
            _ = tokio::time::sleep_until(deadline) => return None,
            permit = &mut acquire => break permit.ok()?,
            _ = tokio::time::sleep(Duration::from_millis(50)) => {}
        }
    };
    // One holder at a time retries; the next waiter tries immediately when this
    // check finishes. The store guard never outlives ready(), so lock order stays simple.
    loop {
        if tokio::time::Instant::now() >= deadline || !valid() {
            return None;
        }
        if let Some(decision) = ready() {
            return decision;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
}

struct AccessGate<'a> {
    access: &'a (dyn Fn() -> Option<crate::users::Access> + Sync),
    ready: Option<&'a (dyn Fn() -> Option<Option<crate::users::Access>> + Sync)>,
    valid: &'a (dyn Fn() -> bool + Sync),
}

/// Decides whether a bearer token is a signed-in user.
pub trait ClientAuth {
    fn check(&self, token: &str) -> bool;
    /// A busy store has made no decision. The outer option is absent only while waiting.
    fn access_if_ready(&self, token: &str) -> Option<Option<crate::users::Access>> {
        Some(self.access(token))
    }

    /// What the holder of a live token may do (ADR-0049); `None` when it is not one. The default is the owner's, which is what a
    /// hub with one person has always meant.
    fn access(&self, token: &str) -> Option<crate::users::Access> {
        self.check(token).then(|| crate::users::Access {
            role: crate::users::Role::Owner,
            user: "owner".into(),
            projects: None,
            session: String::new(),
            session_key: None,
        })
    }
}

/// The protocol generation a window speaks: windows send no `Hello`, and the hub's own is `schema/agora/v1`.
pub(super) const CLIENT_GENERATION: u32 = 1;

/// ADR-0106: the `Welcome` a window gets first on its connection, naming the signed-in person's role and available hub features,
/// and (Amendment A, t-6367) who they are: `access.user`, the id the hub writes into their own Team chat posts
/// (`PersonMessagePosted.person_id`). A hub outside team mode answers for its owner ([`ClientAuth::access`]). Every command is still
/// checked against `access`.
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
        person_id: access.user.clone(),
        ..v1::Welcome::default()
    };
    welcome
        .capabilities
        .push(agora_protocol::handshake::BOARD_EDIT_V1.to_owned());
    welcome
        .capabilities
        .push(agora_protocol::handshake::BOARD_HISTORY_V1.to_owned());
    // ADR-0163: To do (`TaskFields.stage`), Blocked (`TaskFields.waits`) and `BoardTaskReopen`; `dispatch::route` keeps `BoardEdit`
    // the unscoped owner's.
    welcome
        .capabilities
        .push(agora_protocol::handshake::BOARD_STAGE_V1.to_owned());
    // ADR-0195: the board counts a dependency in Review as met for starting a task, not for finishing it, and sends
    // `TaskFields.waits_on_review`.
    welcome
        .capabilities
        .push(agora_protocol::handshake::BOARD_REVIEW_DEPS_V1.to_owned());
    // ADR-0163 Amendment A: a person's Mark done and Send to review (`BoardTaskFinish`); `dispatch::route` keeps `BoardEdit` the
    // unscoped owner's.
    welcome
        .capabilities
        .push(agora_protocol::handshake::BOARD_FINISH_V1.to_owned());
    // ADR-0163 Amendment B (step 4): and the hub passes the signature of a finish sent to a machine's own board on, and sends a machine
    // that takes a finish only signed none without it (`Router::send`), so the window no longer says the hub is too old.
    welcome
        .capabilities
        .push(agora_protocol::handshake::BOARD_FINISH_SIGNED_V1.to_owned());
    // ADR-0125 Amendment E: this hub keeps the words of a Return on a shared board, and passes one for a machine's own board on only to a
    // machine that takes them (`Router::send`).
    welcome
        .capabilities
        .push(agora_protocol::handshake::BOARD_REVIEW_NOTE_V1.to_owned());
    // ADR-0155 (t-2125 slice 2b-3b): every window reads the teams of the boards it sees; only the unscoped owner changes one
    // (`dispatch::route`).
    welcome
        .capabilities
        .push(agora_protocol::handshake::TEAM_V1.to_owned());
    // ADR-0156 slice 2 (t-2155): every window may ask for the quota view and the route advice of a project it holds (`dispatch::route`
    // decides who may ask what; the group words are the unscoped owner's).
    welcome
        .capabilities
        .push(agora_protocol::handshake::QUOTA_VIEW_V1.to_owned());
    // ADR-0161: the hub sends the agents' activity lines (`AGENT_ACTIVITY` frames, `AgentSnapshot.activity`), so a window reads a
    // missing line as "nothing in progress", not "not reported".
    welcome
        .capabilities
        .push(agora_protocol::handshake::AGENT_ACTIVITY_V1.to_owned());
    // ADR-0100 Amendment A (t-4606): a window may ask for a fresh screen on a terminal it watches (frame kind 5), where the terminal's
    // node publishes the word too (`NodeSnapshot.capabilities`); the hub passes it on to such a node only.
    welcome
        .capabilities
        .push(agora_protocol::handshake::TERMINAL_REPAINT_V1.to_owned());
    welcome
        .capabilities
        .push(agora_protocol::handshake::CLIPBOARD_V1.to_owned());
    // ADR-0164 Amendment B (t-10571): a window's Remove takes an item off every device.
    welcome
        .capabilities
        .push(agora_protocol::handshake::CLIPBOARD_REMOVE_V1.to_owned());
    // ADR-0039 Amendment F (t-6750): every window may ask whether a board of a project it holds could not be read (`BoardRecover`
    // STATUS, existence only); the recovery itself stays the unscoped owner's (`board.recover.v1`, below).
    welcome
        .capabilities
        .push(agora_protocol::handshake::BOARD_RECOVER_NOTICE_V1.to_owned());
    // t-3741: the owner and members write in Team chat (`dispatch::route` and `hub::team_chat` decide where); a viewer cannot, so their
    // window shows no composer.
    if access.role != Role::Viewer {
        welcome
            .capabilities
            .push(agora_protocol::handshake::TEAM_CHAT_POST_V1.to_owned());
        // ADR-0199: the window must also check the agent's node.
        welcome
            .capabilities
            .push(agora_protocol::handshake::AGENT_ATTACH_V1.to_owned());
    }
    if access.role == Role::Owner && access.projects.is_none() {
        welcome
            .capabilities
            .push(agora_protocol::handshake::TEAM_SPECIALISTS_V1.to_owned());
        // ADR-0185 step 14 (t-9230): a flow pinned to the project's specialists, the owner's.
        welcome
            .capabilities
            .push(agora_protocol::handshake::FLOW_SPECIALISTS_V1.to_owned());
        welcome
            .capabilities
            .push(agora_protocol::handshake::BOUND_PREVIEW_FEEDBACK_V1.to_owned());
        // ADR-0192 (t-10593): only the owner of the whole hub writes a message to every agent (`dispatch::route`).
        welcome
            .capabilities
            .push(agora_protocol::handshake::MESH_BROADCAST_V1.to_owned());
        // ADR-0039 Amendment E: only the owner of the whole hub may recover a board.
        welcome
            .capabilities
            .push(agora_protocol::handshake::BOARD_RECOVER_V1.to_owned());
        // ADR-0156 slice 1 (t-2809): the project quota settings and quota groups are the unscoped owner's.
        welcome
            .capabilities
            .push(agora_protocol::handshake::QUOTA_SHARE_V1.to_owned());
        // ADR-0156 slice 3 (t-3205 S9): handing a task on at its checkpoint is the unscoped owner's (`dispatch::route`). Which board
        // takes it is the board's to say: a node's own board from S5, the shared board from S8b (`task.transfer.shared.v1`, below), so
        // a window offers it by the card's board, never by this word alone (agora-ac N1).
        welcome
            .capabilities
            .push(agora_protocol::handshake::TASK_TRANSFER_V1.to_owned());
        // ADR-0156 slice 3 (t-3205 S8b): the hub hands on a shared-board task itself (`server::task_transfer`); the word a window
        // offers the shared board's hand-on by.
        welcome
            .capabilities
            .push(agora_protocol::handshake::TASK_TRANSFER_SHARED_V1.to_owned());
        // ADR-0155 slice 2 (t-2128): the hub keeps the owner's permission for a shared board's leader itself (`Hub::shared_team_command`,
        // S7a) and carries the leader's gives (S7c); the word a window offers that permission by on the shared board (a machine's own
        // board goes by its machine's word).
        welcome
            .capabilities
            .push(agora_protocol::handshake::TEAM_LEADER_GIVE_V1.to_owned());
        // ADR-0156 slice 3 (t-3205 S11c): the hub carries the leader's hand-on on the shared board (S11b), so the window offers
        // `move_on_quota` in that permission by this word, as a machine's own board by its machine's.
        welcome
            .capabilities
            .push(agora_protocol::handshake::TEAM_MOVE_ON_QUOTA_V1.to_owned());
        // ADR-0169 Amendment A (t-6269 S3d-5): the hub runs a shared project's flow itself (`Route::SharedFlow`, the unscoped owner's
        // only); the word a window offers the shared board's Flow page by (a machine's own board goes by its machine's `flow.v1`).
        welcome
            .capabilities
            .push(agora_protocol::handshake::FLOW_V1.to_owned());
        // ADR-0169 Amendment D (t-11088 c3): and takes a flow added beside the others or put in the place of one (`agora-flow-enable-v2`),
        // so the window offers that choice; the word widens nothing: each enable is still checked against the machines running the
        // project's agents (`many_flows_agreed`) and its signature verified as before.
        welcome
            .capabilities
            .push(agora_protocol::handshake::FLOW_MANY_V1.to_owned());
        // ADR-0125 Amendment C (t-6479): a shared board's Review on or off (`Route::TaskReviewSet`, the unscoped owner's only).
        welcome
            .capabilities
            .push(agora_protocol::handshake::TASK_REVIEW_SET_V1.to_owned());
        // ADR-0019 Amendment C (t-5509 slice 2b): the hub checks the release host itself, names the known releases in `ReleaseList`'s
        // `available` and keeps one on this window's `ReleaseKeep` (`agora hub run` gives it the keeper; a hub without one, as in
        // tests, answers `protocol.capability_missing`).
        welcome
            .capabilities
            .push(agora_protocol::handshake::HUB_RELEASES_CHECK_V1.to_owned());
        // ADR-0073 Amendment A (t-6196): the owner names a machine (`NodeRename`); the hub keeps the name and says it to every window that
        // sees the machine (`NodeSnapshot.display_name`).
        welcome
            .capabilities
            .push(agora_protocol::handshake::NODE_RENAME_V1.to_owned());
    }
    welcome.set_person_role(role);
    welcome
}

/// ADR-0019 Amendment C, C3 step 3 (t-5509): `hub.restart.v1` in the unscoped owner's `Welcome`, only from a hub that was told how to
/// restart (`restarts`: under `agora supervise hub` of a release that restarts into an update). Every other window, and every window of
/// a hub started another way, is not offered it, and the hub refuses its `HubRestart`. Amendment D, D2 (t-6297): `hub.restart.plain.v1`
/// the same way, from a hub told how to restart into the program it runs (`plain`).
pub(crate) fn offer_hub_restart(
    welcome: &mut v1::Welcome,
    access: &crate::users::Access,
    restarts: bool,
    plain: bool,
) {
    if access.role != crate::users::Role::Owner || access.projects.is_some() {
        return;
    }
    for (offered, word) in [
        (restarts, agora_protocol::handshake::HUB_RESTART_V1),
        (plain, agora_protocol::handshake::HUB_RESTART_PLAIN_V1),
    ] {
        if offered {
            welcome.capabilities.push(word.to_owned());
        }
    }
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

/// The requests that wait, the one asked first in front, so that a new one always goes behind: clients show them in this order, and the
/// terminal client answers the first. Equal times go by id; one whose time is not known stands last.
fn waiting_oldest_first(view: &View) -> Vec<(&String, &crate::projection::ApprovalView)> {
    let mut waiting: Vec<_> = view.approvals.iter().collect();
    // Stable, over a map in the order of its ids.
    waiting.sort_by_key(|(_, a)| (a.requested_at_ms == 0, a.requested_at_ms));
    waiting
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
    // ADR-0176: a held folder's counts, one per folder (its id bounded as the folder's).
    s.workspace_held = keep_fitting(
        std::mem::take(&mut s.workspace_held),
        20,
        &mut remaining,
        "workspace_held",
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
    s.team = keep_fitting(std::mem::take(&mut s.team), 18, &mut remaining, "team");
    s.flows = keep_fitting(std::mem::take(&mut s.flows), 19, &mut remaining, "flows");
}

/// G020: `body` as the hub's event at `pos`, its title or path cut (ending in [`CUT_MARK`]) when the event is over one frame; `None`
/// when even that does not fit (a log line says so).
pub(super) fn fitted_event(pos: u64, body: v1::event::Body) -> Option<v1::Event> {
    fitted_producer_event(pos, crate::ca::RESERVED_HUB_ID, body)
}

fn fitted_producer_event(pos: u64, producer: &str, body: v1::event::Body) -> Option<v1::Event> {
    use v1::event::Body;
    let mut p = v1::PositionedEvent {
        pos,
        event: Some(v1::Event {
            producer_id: producer.to_owned(),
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
    fitted_window_snapshot(view, pos, owner, hub_local, true, false)
}

/// `many_flows` (ADR-0169 Amendment D, t-11088 b3c): the window asked for every flow in force on each board
/// (`Subscribe.many_flows`); without it, the flow enabled last only, as an older window draws one.
fn fitted_window_snapshot(
    view: &View,
    pos: u64,
    owner: bool,
    hub_local: Option<&str>,
    local_review_boards: bool,
    many_flows: bool,
) -> (v1::Snapshot, Vec<v1::Event>) {
    // ADR-0103: keep the original view for the history filter, which needs to see forgotten machines and agents.
    let recent_messages = view.recent_messages();
    // ADR-0073: forgotten machines and what they ran are not shown.
    let shown = view.shown();
    let view: &View = &shown;
    let mut snapshot = v1::Snapshot {
        local_review_boards: Vec::new(),
        // ADR-0155 (t-2125 slice 2b-2b): each node-local board's team the window may see (a scoped window's view holds only its
        // projects' teams: `Scope::filter_view`). t-2128 S7a: the grant in force goes to the owner's full window only, as
        // `AgentSnapshot.first_run_id` and `TeamChanged.grant` do (its signature, nonce and signer device are the owner's alone).
        team: view
            .teams
            .iter()
            .map(|((writer, project), team)| {
                let mut wire = team.wire(writer, project);
                if !owner {
                    wire.grant = None;
                } else if writer.is_empty() {
                    // ADR-0174: the machines refusing the hub's shared team, the owner's alone (a scoped cut holds none).
                    wire.refused_by = view.team_refused_by(project);
                }
                wire
            })
            .collect(),
        // ADR-0169 (t-6005): each board's flow in force (a scoped window's view holds only its boards' flows, cut:
        // `Scope::filter_view`); its statement and actor go to the owner's full window only, as the live `FlowChanged` does.
        // ADR-0169 Amendment D (t-11088 b3c): with `many_flows`, every flow in force on the board, the ones beside the last first, in
        // the order enabled.
        flows: view
            .flows
            .iter()
            .flat_map(|(key, change)| {
                let beside = view
                    .flows_beside
                    .get(key)
                    .filter(|_| many_flows)
                    .into_iter()
                    .flatten()
                    .map(|(change, used)| (change, *used));
                // ADR-0176: the writer's count for each flow, when it has said one.
                beside
                    .chain(std::iter::once((change, view.flow_use.get(key).copied())))
                    .map(|(change, used)| {
                        let mut change = change.clone();
                        if !owner {
                            crate::projection::cut_flow(&mut change);
                        }
                        v1::FlowInForce {
                            local_board_node_id: key.0.clone(),
                            change: Some(change),
                            r#use: used,
                        }
                    })
            })
            .collect(),
        // ADR-0176: each folder that still holds work, as the hub keeps it (a scoped window's view holds only the folders it sees:
        // `Scope::filter_view`).
        workspace_held: view
            .workspace_held
            .values()
            .map(|(held, _)| held.clone())
            .collect(),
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
                // ADR-0086 Amendment B (t-947): the owner's only.
                standby_grant: if owner {
                    view.standby_grants.get(id).map(|k| k.grant.clone())
                } else {
                    None
                },
                // ADR-0086 step 4 (t-947 4d-4): the owner's only (a member's or scoped window's cut never holds it).
                standby_following: view
                    .standby_following
                    .get(id)
                    .filter(|_| owner)
                    .map_or(0, |s| s.0),
                standby_following_since_ms: view
                    .standby_following
                    .get(id)
                    .filter(|_| owner)
                    .map_or(0, |s| s.1),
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
                // ADR-0157 Amendment A: the owner's full window only (a scoped window's cut never holds it: `Scope::filter_view`).
                missing_projects: if owner {
                    n.missing_projects.clone()
                } else {
                    Vec::new()
                },
                // ADR-0151 Amendment A (t-6046): the owner's full window only (a scoped window's cut never holds it: `Scope::filter_view`).
                root_step_build: match &n.root_step {
                    Some((build, _)) if owner => build.clone(),
                    _ => String::new(),
                },
                root_step_command: match &n.root_step {
                    Some((_, command)) if owner => command.clone(),
                    _ => String::new(),
                },
                // ADR-0151 (t-10724): the code to every window that sees the machine, its fix to the owner's full window only (a
                // scoped window's cut never holds it: `Scope::filter_view`).
                agent_namespaces: n.agent_namespaces.0.clone(),
                agent_namespaces_fix: if owner {
                    n.agent_namespaces.1.clone()
                } else {
                    String::new()
                },
                // ADR-0041 Amendment C (t-3922): the newest report, its reason to the owner's full window only (a scoped window's cut
                // never holds it: `Scope::filter_view`).
                typing: n.typing.as_ref().map(|t| v1::NodeTyping {
                    mode: t.mode,
                    reason: if owner {
                        t.reason.clone()
                    } else {
                        String::new()
                    },
                }),
                // ADR-0073 Amendment A (t-6196): the owner's name for the machine, to every window that sees it.
                display_name: n.display_name.clone(),
                // t-6183 (M7.3): from the hub's own certificate rows ([`with_live_facts`]), to every window that sees the machine.
                cert_ends_at_ms: n.cert_ends_at_ms,
                // ADR-0197 (schema step): kept from the hub step on.
                jobs: n.jobs.clone(),
                agents_pause: n.pauses.clone(),
                // t-10728, ADR-0083 Amendment B: to every window that sees the machine.
                confinement_sockets: n.confinement.0.clone(),
                confinement_offline: n.confinement.1.clone(),
                // The schema step of 2026-12-25: each is kept from its own hub step on.
                standby_ready: n.standby_ready.clone().filter(|_| owner),
                ssh_tunnel: n.ssh_tunnel.clone().filter(|_| owner),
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
                // ADR-0155 (field 60): its role in its project's team, matched on its first run (the owner's view) or else the
                // live run bound to the role; unspecified without one, or where the window does not see that team.
                team_role: {
                    let project = agora_core::fold_project_id(&a.project_id).into_owned();
                    // Its machine's board's team, or else the hub's shared board's (no writer, t-2931).
                    view.teams
                        .get(&(a.node_id.clone(), project.clone()))
                        .or_else(|| view.teams.get(&(String::new(), project)))
                }
                .and_then(|team| {
                    team.member_of(
                        &a.node_id,
                        id.split_once('/').map_or(id.as_str(), |(_, agent)| agent),
                        a.first_run,
                        a.run_id.filter(|_| a.running),
                    )
                })
                .unwrap_or(v1::TeamRole::Unspecified as i32),
                // ADR-0155 (field 61): the identity a team names, the owner's only (a scoped window's view never holds it:
                // `Scope::filter_view`).
                first_run_id: if owner {
                    a.first_run.map(Vec::from).unwrap_or_default()
                } else {
                    Vec::new()
                },
                run_id: if a.running {
                    a.run_id.map_or_else(Vec::new, |run| run.to_vec())
                } else {
                    Vec::new()
                },
                exit_code: a.exit_code,
                input_tokens: a.input_tokens,
                output_tokens: a.output_tokens,
                parent_agent_id: a.parent_agent_id.clone(),
                parent_node_id: a.parent_node_id.clone(),
                parent_node_agent_id: a.parent_node_agent_id.clone(),
                interrupted: a.interrupted.is_some(),
                resumable: a.interrupted.as_ref().is_some_and(|i| i.resumable)
                    || a.restart == Some(true),
                restartable: a.restart.is_some(),
                interrupted_at_ms: a.interrupted.as_ref().map_or(0, |i| i.at_ms),
                folder: a
                    .interrupted
                    .as_ref()
                    .map(|i| i.folder.clone())
                    .unwrap_or_default(),
                still_running: a.interrupted.as_ref().is_some_and(|i| i.still_running),
                not_brought_back: a
                    .interrupted
                    .as_ref()
                    .map(|i| i.not_brought_back.clone())
                    .unwrap_or_default(),
                not_brought_back_code: a
                    .interrupted
                    .as_ref()
                    .map(|i| i.not_brought_back_code.clone())
                    .unwrap_or_default(),
                launch_options: a.launch_options.clone(),
                skips_permissions: a.skips_permissions,
                resume_permission_reason: a.resume_permission_reason.clone(),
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
                // ADR-0147 Amendment A: scoped like the agent itself (a window that is sent this agent is sent its count).
                unread_messages: a.unread_messages,
                unread_since_ms: a.unread_since_ms,
                // ADR-0147 Amendment B (64): the count's keys, scoped like it.
                unread_keys: a.unread_keys.clone(),
                unread_wake_reason: a.unread_wake_reason,
                unread_wake_outcome: a.unread_wake_outcome,
                unread_wake_turn: a.unread_wake_turn,
                // t-14604 (78).
                unread_box: a.unread_box,
                // ADR-0175 decision 6 (65, 66): how mail reaches it, scoped like the agent itself.
                mesh_reach: a.mesh_reach.clone(),
                mesh_reach_reason: a.mesh_reach_reason.clone(),
                // ADR-0197 step 3 (t-11275): the last reading its node said of its running process; none for a stopped agent.
                resources: a.resources.clone(),
                // ADR-0210: a pause stopped it and it waits to go on.
                paused_at_ms: a.paused.as_ref().map_or(0, |p| p.at_ms),
                pause_id: a
                    .paused
                    .as_ref()
                    .map_or_else(String::new, |p| p.pause_id.clone()),
                pause_code: a
                    .paused
                    .as_ref()
                    .map_or_else(String::new, |p| p.code.clone()),
                kept: a.kept,
                // t-11594: only what [`with_live_facts`] left for this window.
                browsers: a.browsers.clone(),
                // The Office state-time supplement (62): when the agent entered `state`.
                state_since_ms: a.state_since_ms,
                // ADR-0161 (63): the last activity line the hub holds, scoped like the agent itself.
                activity: a.activity.as_ref().map(|(line, _)| line.clone()),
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
                    .map(|(name, item_hash, not_given_code)| v1::SharedItemRef {
                        name: name.clone(),
                        item_hash: item_hash.clone(),
                        not_given_code: not_given_code.clone(),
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
        approvals: waiting_oldest_first(view)
            .into_iter()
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
                // The Office state-time supplement (10): the `ApprovalRequested` event's time.
                requested_at_ms: a.requested_at_ms,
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
        reviews: t.reviews.clone(),
        pickup_eligible: false,
        picked_up: None,
        anchor: None,
        local_board_node_id: String::new(),
        fields: None,
        // ADR-0049 Amendment B addendum: only a scoped window's cut has it set.
        owner_redacted: t.owner_hidden,
        // ADR-0156 slice 3 (t-3205 S8): the holder's checkpoint on the shared board, at the row's claim revision; a scoped window's
        // cut never has it (`Scope::redact_task`).
        checkpoint: t.checkpoint.clone(),
        // ADR-0156 slice 3 (t-3704): the card's last hand-on, from the hub's `TRANSFERRED` line; a scoped window's cut never has it.
        last_transfer: t.last_transfer.clone(),
        // ADR-0156 slice 3 (t-3205 S6b): a node board's only; the shared board's hand-on comes with S8.
        claim_revision: 0,
        // ADR-0169 Amendment A: the card's place in its project's shared flow.
        flow_run: t.flow_run.clone(),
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
            if let Some(fields) = &t.fields {
                let size = task_field_size(task, 12, fields.encoded_len());
                if size <= remaining {
                    remaining -= size;
                    task.fields = Some(fields.clone());
                }
            }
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
            owner_redacted: task.owner_redacted,
            flow_run: task.flow_run.clone(),
            reviews: task.reviews.clone(),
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
    if local_review_boards {
        fit_local_boards(view, pos, &mut remaining, &mut snapshot, &mut events);
    } else {
        fit_legacy_local_tasks(view, pos, &mut remaining, &mut snapshot, &mut events);
    }
    (snapshot, events)
}

fn legacy_local_task(writer: &str, project: &str, row: &v1::LocalTaskBoardRow) -> v1::TaskChanged {
    v1::TaskChanged {
        // Shared and legacy node task IDs are allocated by the broker. Keep this
        // presentation ID in a separate namespace and distinguish each writer.
        task_id: format!("local:{}:{writer}:{}", writer.len(), row.task_id),
        project_id: agora_core::fold_project_id(project).into_owned(),
        title: row.title.clone(),
        claimed_by_agent_id: row.claimed_by_agent_id.clone(),
        done: row.done,
        owner_redacted: false,
        flow_run: None,
        reviews: row
            .reviews
            .as_ref()
            .map(|id| format!("local:{}:{writer}:{id}", writer.len())),
    }
}

fn fit_legacy_local_tasks(
    view: &View,
    pos: u64,
    remaining: &mut usize,
    snapshot: &mut v1::Snapshot,
    overflow: &mut Vec<v1::Event>,
) {
    for ((writer, project), board) in view.local_boards.iter() {
        for row in board.tasks.values() {
            // Built once and moved: the card goes either into the snapshot or into the event after it (t-2887).
            let v1::TaskChanged {
                task_id,
                project_id,
                title,
                claimed_by_agent_id,
                done,
                reviews,
                ..
            } = legacy_local_task(writer, project, row);
            let task = v1::TaskSnapshot {
                task_id,
                project_id,
                title,
                claimed_by_agent_id,
                done,
                reviews,
                ..Default::default()
            };
            let size = element_size(8, task.encoded_len());
            if size <= MAX_INLINE_ITEM && size <= *remaining {
                *remaining -= size;
                snapshot.tasks.push(task);
            } else {
                let change = v1::TaskChanged {
                    task_id: task.task_id,
                    project_id: task.project_id,
                    title: task.title,
                    claimed_by_agent_id: task.claimed_by_agent_id,
                    done: task.done,
                    owner_redacted: false,
                    flow_run: None,
                    reviews: task.reviews,
                };
                if let Some(event) = fitted_event(pos, v1::event::Body::TaskChanged(change)) {
                    overflow.push(event);
                }
            }
        }
    }
}

#[derive(Default)]
struct LegacyTasks {
    /// The local board cards this window was shown: writer, then project, then task. Nested so that a card the window already holds
    /// is found by reference, with no copy of its keys (t-2887: every legacy window looks up every board event).
    review: BTreeMap<String, BTreeMap<String, BTreeSet<String>>>,
    raw: BTreeMap<String, String>,
}

impl LegacyTasks {
    /// The cards of `view`, kept in place: a refresh copies only the keys of cards this window did not hold yet (t-2887).
    fn reset_review(&mut self, view: &View) {
        let shown = view.shown();
        let boards = &shown.local_boards;
        self.review.retain(|writer, projects| {
            projects.retain(|project, tasks| {
                let Some(board) = boards.get(&(writer.clone(), project.clone())) else {
                    return false;
                };
                tasks.retain(|task| board.tasks.contains_key(task));
                true
            });
            !projects.is_empty()
        });
        for ((writer, project), board) in boards.iter() {
            for task in board.tasks.keys() {
                self.shown_card(writer, project, task);
            }
        }
    }

    /// What `refresh` shows, kept in place as [`Self::reset_review`] keeps it.
    fn follow(&mut self, refresh: &crate::hub::LegacyRefresh) {
        self.review.retain(|writer, projects| {
            let Some(shown) = refresh.cards.get(writer) else {
                return false;
            };
            projects.retain(|project, tasks| {
                let Some(shown) = shown.get(project) else {
                    return false;
                };
                tasks.retain(|task| shown.contains(task));
                true
            });
            !projects.is_empty()
        });
        for (writer, projects) in &refresh.cards {
            for (project, tasks) in projects {
                for task in tasks {
                    self.shown_card(writer, project, task);
                }
            }
        }
        self.raw.clone_from(&refresh.raw);
    }

    /// True when a card that was shown to this window just disappeared.
    fn observe(&mut self, event: &v1::Event) -> bool {
        use v1::local_task_board_changed::Task;
        let Some(v1::event::Body::LocalTaskBoardChanged(change)) = &event.body else {
            return false;
        };
        let writer = event.producer_id.as_str();
        let project = agora_core::fold_project_id(&change.project_id);
        if change.state() == v1::LocalTaskBoardState::Promoted {
            return self
                .review
                .get_mut(writer)
                .and_then(|projects| projects.remove(project.as_ref()))
                .is_some_and(|tasks| !tasks.is_empty());
        }
        match &change.task {
            Some(Task::Upsert(row)) => {
                self.shown_card(writer, &project, &row.task_id);
                false
            }
            Some(Task::RemoveTaskId(task)) => self
                .review
                .get_mut(writer)
                .and_then(|projects| projects.get_mut(project.as_ref()))
                .is_some_and(|tasks| tasks.remove(task.as_str())),
            None => false,
        }
    }

    /// Records a card as shown, copying its keys only when it is new to this window.
    fn shown_card(&mut self, writer: &str, project: &str, task: &str) {
        let Some(projects) = self.review.get_mut(writer) else {
            let tasks = BTreeSet::from([task.to_owned()]);
            self.review.insert(
                writer.to_owned(),
                BTreeMap::from([(project.to_owned(), tasks)]),
            );
            return;
        };
        match projects.get_mut(project) {
            Some(tasks) => {
                if !tasks.contains(task) {
                    tasks.insert(task.to_owned());
                }
            }
            None => {
                projects.insert(project.to_owned(), BTreeSet::from([task.to_owned()]));
            }
        }
    }

    fn reset_raw(&mut self, view: &View, snapshot: &v1::Snapshot, overflow: &[v1::Event]) {
        let in_snapshot = snapshot
            .tasks
            .iter()
            .filter(|row| row.local_board_node_id.is_empty())
            .map(|row| (&row.project_id, &row.task_id));
        let after_snapshot = overflow
            .iter()
            .filter_map(|event| match event.body.as_ref() {
                Some(v1::event::Body::TaskChanged(row)) => Some((&row.project_id, &row.task_id)),
                _ => None,
            });
        // One key buffer for the lookups: most rows of a legacy window are local board cards the hub's task list does not hold
        // (t-2887).
        let mut key = String::new();
        self.raw = in_snapshot
            .chain(after_snapshot)
            .filter_map(|(project, task)| {
                key.clear();
                key.push_str(project);
                key.push('/');
                key.push_str(task);
                let row = view.tasks.get(&key)?;
                if row.done {
                    return None;
                }
                let writer = row.legacy_writer.clone()?;
                Some((key.clone(), writer))
            })
            .collect();
    }

    fn record_raw_change(&mut self, event: &v1::Event) {
        let Some(v1::event::Body::TaskChanged(row)) = &event.body else {
            return;
        };
        let project = agora_core::fold_project_id(&row.project_id);
        let key = format!("{project}/{}", row.task_id);
        if row.done || event.producer_id == crate::ca::RESERVED_HUB_ID {
            self.raw.remove(&key);
        } else {
            self.raw.insert(key, event.producer_id.clone());
        }
    }

    fn saw_raw_card(&self, retirement: &v1::LegacyTaskRetired) -> bool {
        let project = agora_core::fold_project_id(&retirement.project_id);
        self.raw
            .get(&format!("{project}/{}", retirement.source_task_id))
            == Some(&retirement.source_node_id)
    }
}

/// ADR-0086 step 4 (t-947 4d-4): a standby machine recorded as following that the hub serves no conversation now (a restarted hub, a
/// last word the bound held back) is shown not connected, never a stale "up to date".
/// What a window's snapshot says that no event does, read as it is sent: how each standby follows ([`with_live_standbys`]) and, t-6183
/// (M7.3), when each machine's newest certificate ends, from the hub's own device rows (one read per snapshot; a store that cannot be
/// read leaves it not known, 0).
///
/// t-11594: the browsers of an agent go to an owner and to the person who started it, as their events do
/// (`commands::preview_visible`); `user` is nobody for a view several windows share.
fn with_live_facts(view: View, hub: &Hub, owner: bool, user: Option<&str>) -> View {
    let mut view = with_live_standbys(view, hub);
    // t-13685: only of a machine whose standby grant holds now; the hub keeps whatever a machine says of itself.
    let said = view.nodes.iter_mut();
    for (id, n) in said.filter(|(_, n)| n.standby_ready.is_some()) {
        if !hub.standby_in_force(id, now_ms()) {
            n.standby_ready = None;
        }
    }
    if !owner {
        for (id, a) in view
            .agents
            .iter_mut()
            .filter(|(_, a)| !a.browsers.is_empty())
        {
            let own = id.strip_prefix(&format!("{}/", a.node_id)).unwrap_or(id);
            if user.is_none() || hub.started_by(&a.node_id, own).as_deref() != user {
                a.browsers.clear();
            }
        }
    }
    for p in view.nodes.values_mut().flat_map(|n| &mut n.pauses) {
        name_pause_person(hub, p);
    }
    match crate::enroll::Enrollment::new(hub.store())
        .cert_ends_ms_by_node(crate::ca::DEVICE_CERT_MS)
    {
        Ok(ends) => {
            for (id, n) in &mut view.nodes {
                n.cert_ends_at_ms = ends.get(id).copied().unwrap_or(0);
            }
        }
        Err(e) => crate::log_line!("snapshot.cert_ends_unread[reason={e:?}]"),
    }
    view
}

/// ADR-0210: a machine says who paused it as `owner` or as the device that signed, for it knows no more. A window gets the person the hub
/// knows for that device, or nobody; never the device's id. The name is the hub's own, whatever the machine put there.
pub(super) fn name_pause_person(hub: &Hub, p: &mut v1::AgentsPauseChanged) {
    p.person_name.clear();
    if !matches!(p.person_id.as_str(), "" | "owner") {
        let devices = crate::devices::Devices::new(hub.store());
        let person = devices.live_owner_of(&p.person_id).ok().flatten();
        p.person_id = person.map(|(user, _)| user).unwrap_or_default();
    }
    if !p.person_id.is_empty() {
        p.person_name = hub.person_display_name(&p.person_id);
    }
}

fn with_live_standbys(mut view: View, hub: &Hub) -> View {
    let following = [
        v1::StandbyFollowing::UpToDate as i32,
        v1::StandbyFollowing::Behind as i32,
    ];
    for (node, state) in view.standby_following.iter_mut() {
        if following.contains(&state.0) && !hub.replication().holds(node) {
            *state = (v1::StandbyFollowing::NotConnected as i32, 0);
        }
    }
    view
}

async fn send_window_snapshot<S>(
    conn: &mut Conn<S>,
    current: &crate::users::Access,
    view: &View,
    pos: u64,
    hub_local: Option<&str>,
    sub: &v1::Subscribe,
    legacy_tasks: &mut LegacyTasks,
) -> Result<Option<crate::scope::Scope>, ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let (local_review_boards, scoped_shared_boards) =
        (sub.local_review_boards, sub.scoped_shared_boards);
    // ADR-0049 Amendment B addendum (t-945): a scoped window that opted in gets its projects' shared boards, projected; the flag
    // means nothing to an unscoped window.
    let scope = current.projects.as_ref().map(|projects| {
        let scope = crate::scope::Scope::from_view(projects.clone(), view);
        if !scoped_shared_boards {
            return scope;
        }
        let scope = scope.with_shared_boards();
        if current.role == crate::users::Role::Member {
            scope.with_member_notice_hints()
        } else {
            scope
        }
    });
    let cut = scope.as_ref().map(|scope| scope.filter_view(view));
    let owner = current.role == crate::users::Role::Owner;
    let scoped_view = cut.as_ref().unwrap_or(view);
    let (snapshot, after) = window_snapshot(
        scoped_view,
        pos,
        owner || scope.is_some(),
        hub_local,
        local_review_boards,
        sub.many_flows,
        owner && scope.is_none(),
        legacy_tasks,
    );
    send_snapshot(conn, pos, snapshot, &after).await?;
    Ok(scope)
}

/// The encoded snapshot of `view` (the window's own view, cut to its scope) and the events that follow it at `pos`, in order; resets
/// what `legacy_tasks` knows of the window to what they show.
#[allow(clippy::too_many_arguments)] // the window's own asks, each a flag of its Subscribe
fn window_snapshot(
    view: &View,
    pos: u64,
    owner: bool,
    hub_local: Option<&str>,
    local_review_boards: bool,
    many_flows: bool,
    handoffs: bool,
    legacy_tasks: &mut LegacyTasks,
) -> (Vec<u8>, Vec<v1::Event>) {
    if !local_review_boards {
        legacy_tasks.reset_review(view);
    }
    // G020: what did not fit follows at the snapshot's position, from the same view.
    let (body, mut after) =
        fitted_window_snapshot(view, pos, owner, hub_local, local_review_boards, many_flows);
    legacy_tasks.reset_raw(view, &body, &after);
    if handoffs && !view.handoff_deliveries.is_empty() {
        // Active reservations must stay reachable even when the base snapshot fills the frame.
        let included: BTreeSet<_> = body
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
        after.extend(overflow.into_iter().map(|(seq, status)| v1::Event {
            producer_id: crate::ca::RESERVED_HUB_ID.into(),
            seq: *seq,
            at_ms: status.changed_at_ms,
            body: Some(v1::event::Body::TaskHandoffDeliveryChanged(status.clone())),
        }));
    }
    // ADR-0090: snapshots are followed by the last replacement-style session events in scope.
    after.extend(view.session_replay());
    (body.encode_to_vec(), after)
}

async fn send_snapshot<S>(
    conn: &mut Conn<S>,
    pos: u64,
    snapshot: Vec<u8>,
    after: &[v1::Event],
) -> Result<(), ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    conn.send(&frame(STREAM_EVENTS, kinds::SNAPSHOT, snapshot))
        .await?;
    for event in after {
        send_event_at(conn, pos, event).await?;
    }
    Ok(())
}

/// t-5298: a kept refresh's snapshot and the events after it, sent from the one encoding every window it goes to shares.
async fn send_legacy_refresh<S>(
    conn: &mut Conn<S>,
    refresh: &crate::hub::LegacyRefresh,
) -> Result<(), ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    conn.send_encoded(legacy_snapshot_frame(refresh)?).await?;
    for event in &refresh.after {
        send_event_at(conn, refresh.pos, event).await?;
    }
    Ok(())
}

/// t-5298: the snapshot frame of a kept refresh: the refresh's own bytes, the same for every window that sends it.
fn legacy_snapshot_frame(refresh: &crate::hub::LegacyRefresh) -> Result<&[u8], ServeError> {
    refresh
        .frame
        .as_deref()
        .ok_or(ServeError::Transport(TransportError::BadFrame))
}

/// t-2887: the refresh of an unscoped legacy window at `pos`, as every such window like it gets it ([`crate::hub::LegacyRefresh`]).
fn legacy_refresh(
    view: &View,
    pos: u64,
    owner: bool,
    hub_local: Option<String>,
) -> crate::hub::LegacyRefresh {
    let mut tasks = LegacyTasks::default();
    let (snapshot, after) = window_snapshot(
        view,
        pos,
        owner,
        hub_local.as_deref(),
        false,
        false,
        owner,
        &mut tasks,
    );
    crate::hub::LegacyRefresh {
        pos,
        owner,
        hub_local,
        frame: frame(STREAM_EVENTS, kinds::SNAPSHOT, snapshot)
            .encode(DEFAULT_MAX_PAYLOAD)
            .ok(),
        after,
        cards: tasks.review,
        raw: tasks.raw,
    }
}

async fn send_window_event<S>(
    conn: &mut Conn<S>,
    hub: &Hub,
    delivered: &crate::hub::Delivered,
    access: &crate::users::Access,
    local_review_boards: bool,
    team_restatements: bool,
    legacy_tasks: &mut LegacyTasks,
) -> Result<(), ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    if matches!(
        delivered.event.body,
        Some(v1::event::Body::LegacyTaskRetired(_))
    ) {
        return Ok(());
    }
    // ADR-0155 (t-2931 slice 3d-2): a machine's own statement of a team it handed to the hub with its board is not shown: the
    // window holds the hub's.
    if let Some(v1::event::Body::TeamChanged(c)) = &delivered.event.body {
        if delivered.event.producer_id != crate::ca::RESERVED_HUB_ID
            && hub.team_handed_over(&delivered.event.producer_id, &c.project_id)
        {
            return Ok(());
        }
    }
    // ADR-0155 (the slice 2a-2 supplement's second line): the hub's restatement of a team goes only to a window that said it
    // understands it (`Subscribe.team_restatements`); a node's own full statement reaches no window (`send_shown`).
    if !team_restatements
        && matches!(&delivered.event.body, Some(v1::event::Body::TeamChanged(c)) if c.full)
    {
        return Ok(());
    }
    if !local_review_boards {
        if let Some(v1::event::Body::LocalTaskBoardChanged(change)) = &delivered.event.body {
            if let Some(v1::local_task_board_changed::Task::Upsert(row)) = &change.task {
                let change =
                    legacy_local_task(&delivered.event.producer_id, &change.project_id, row);
                if let Some(event) =
                    fitted_event(delivered.pos, v1::event::Body::TaskChanged(change))
                {
                    send_event_at(conn, delivered.pos, &event).await?;
                }
            }
            return Ok(());
        }
    }
    let owner = access.role == crate::users::Role::Owner;
    if hub.shadows_local_task(&delivered.event) {
        return Ok(());
    }
    send_shown(
        conn,
        hub,
        delivered,
        owner,
        owner && access.projects.is_none(),
        &access.user,
    )
    .await?;
    legacy_tasks.record_raw_change(&delivered.event);
    Ok(())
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
            // t-6238: whether the board holds the project's team alone (Review off), as its last state statement said.
            team_only: board.team_only,
            node_id: writer.clone(),
            project_id: project.clone(),
            revision: board.revision,
            state: board.state as i32,
        };
        let emit = |state: i32, task, overflow: &mut Vec<_>| {
            if let Some(event) = fitted_producer_event(
                pos,
                writer,
                Body::LocalTaskBoardChanged(v1::LocalTaskBoardChanged {
                    // t-6238: a state statement carries the flag; a card's change does not.
                    team_only: state != 0 && board.team_only,
                    project_id: project.clone(),
                    revision: board.revision,
                    state,
                    task,
                }),
            ) {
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
                fields: row.fields.clone(),
                // ADR-0156 slice 3 (t-3205 S9): the holder's checkpoint and the last transfer go where the row goes. A scoped window
                // holds this board only with the project on the board's machine, where the claimer is visible (S3's rule for the row's
                // events), so nothing is blanked here.
                checkpoint: row.checkpoint.clone(),
                last_transfer: row.last_transfer.clone(),
                // ADR-0156 slice 3 (t-3205 S6b): the card's claim revision, which a Take back or a hand-on names.
                claim_revision: row.claim_revision,
                // ADR-0169 (t-6003 S3b-3c): the card's place in a flow of the board's own, where the row goes.
                flow_run: row.flow_run.clone(),
                reviews: row.reviews.clone(),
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
            session_key: None,
        })
    })
    .await
}

/// Tests only: a window on `stream` with the owner's access, asked for no token, from the WebSocket upgrade on, with another silence
/// deadline than [`super::life::CLIENT_SILENCE`].
#[doc(hidden)]
pub async fn serve_window_within<S>(
    stream: S,
    hub: &Hub,
    silence: Duration,
) -> Result<(), ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let life = Life::within(silence);
    let (mut conn, _) =
        super::accept::upgrade(super::life::Watched::new(stream, life.clone()), silence).await?;
    let Some(first) = conn.recv().await? else {
        return Ok(());
    };
    let owner = || {
        Some(crate::users::Access {
            role: crate::users::Role::Owner,
            user: "owner".into(),
            projects: None,
            session: String::new(),
            session_key: None,
        })
    };
    serve_client_while(conn, hub, first, &owner, None, &|| true, Some(&life)).await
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
    serve_client_while(conn, hub, first, access, None, &|| true, None).await
}

/// [`serve_client_as`] that also ends the connection as soon as `valid` turns false (a session that expired, was signed out or
/// revoked), or as the peer gave no sign of `life` for [`super::life::CLIENT_SILENCE`] (F518220). Only the client's part is raced against it, so commands already on its way still get their outcome recorded.
pub(super) async fn serve_client_while<S>(
    conn: Conn<S>,
    hub: &Hub,
    first: Frame,
    access: &(dyn Fn() -> Option<crate::users::Access> + Sync),
    ready: Option<&(dyn Fn() -> Option<Option<crate::users::Access>> + Sync)>,
    valid: &(dyn Fn() -> bool + Sync),
    life: Option<&Life>,
) -> Result<(), ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let limit = life.map_or(ACCESS_WAIT, Life::limit);
    let mut inflight: Vec<Inflight> = Vec::new();
    // F2783: the session's clone inbox outlives the loop until the unanswered commands are settled, so a clone the node answers after this
    // window left is still kept for its asker's other windows.
    let mut clone_inbox: Option<crate::clone_watch::Inbox<'_>> = None;
    // The connection is moved in, so it is closed when the client's part ends, whichever way it ends.
    let silent = async {
        match life {
            Some(life) => life.ended().await,
            None => std::future::pending().await,
        }
    };
    let result = tokio::select! {
        // The conversation first: what waits in the socket is read, and counts as life, before anyone asks how long it was quiet.
        biased;
        r = serve_client_loop_with_clone_inbox(conn, hub, first, AccessGate { access, ready, valid }, &mut inflight, &mut clone_inbox, life) => r,
        () = still(valid) => Err(ServeError::Refused),
        () = still_access(limit, access, ready, valid, hub.store().access_turn()), if ready.is_some() => Err(ServeError::Refused),
        () = silent => {
            // Without a name or an address: enough to answer why a window reconnected.
            crate::log_line!("a window gave no sign of life; its connection is ended");
            Err(ServeError::Silent)
        }
    };
    finish_unanswered(hub, inflight).await;
    drop(clone_inbox);
    result
}

/// Refuse an idle window when its live session ends. Busy checks yield the worker.
async fn still_access(
    limit: Duration,
    access: &(dyn Fn() -> Option<crate::users::Access> + Sync),
    ready: Option<&(dyn Fn() -> Option<Option<crate::users::Access>> + Sync)>,
    valid: &(dyn Fn() -> bool + Sync),
    turn: &tokio::sync::Semaphore,
) {
    loop {
        tokio::time::sleep(super::accept::recheck()).await;
        if access_when_ready(access, ready, limit, valid, turn)
            .await
            .is_none()
        {
            return;
        }
    }
}

/// Commands still on their way when the client left (a reload, a closed tab) or was refused: nobody will read their answers, but
/// the audit trail (ADR-0049) says how each one really ended, the node's answer, `node.offline` or `node.timeout`, instead of
/// staying `sent` for good (L17).
/// The rows are written off the runtime's workers, in the order the commands ended ([`crate::ended_rows`]).
pub(super) async fn finish_unanswered(hub: &Hub, mut inflight: Vec<Inflight>) {
    use crate::ended_rows::{End, Row};
    // Deadlines are not in list order (a held answer is appended with its own deadline). Waiting on the later deadline first would let
    // an older request's late reply queue up and beat its expired timeout when we finally poll it. Visit the earliest deadline first.
    inflight.sort_unstable_by_key(|item| item.deadline);
    for item in inflight {
        // F2783: the live path applies what an answer means beyond the window's reply (the dispatch settled, the agent's starter, the clone
        // followed, the owner's group word taken); a window that left must not lose them, so they are applied here from the answer.
        let recorded = !matches!(item.audit, Record::None);
        let needs_wait = recorded
            || item.rollup.is_some()
            || item.dispatch_ref.is_some()
            || item.starter.is_some()
            || item.clone_session.is_some()
            || item.quota_word.is_some();
        if !needs_wait {
            continue;
        }
        let outcome = match item.answered {
            Some(Ok(r)) => Ok(r),
            Some(Err(_)) => Err(ErrorCode::NodeOffline),
            None => match tokio::time::timeout_at(item.deadline, item.reply).await {
                Ok(Ok(r)) => Ok(r),
                Ok(Err(_)) => Err(ErrorCode::NodeOffline),
                Err(_) => Err(ErrorCode::NodeTimeout),
            },
        };
        if let Some(reference) = item.dispatch_ref {
            let dispatched = matches!(
                &outcome,
                Ok(v1::CommandResponse {
                    result: Some(v1::command_response::Result::Ok(v1::CommandOk {
                        result: Some(v1::command_ok::Result::TaskDispatch(_))
                    })),
                    ..
                })
            );
            hub.dispatch_answered_later(reference, dispatched);
        }
        if let Ok(r) = &outcome {
            if let (Some(user), Some(v1::command_response::Result::Ok(ok))) =
                (&item.starter, &r.result)
            {
                if let Some(v1::command_ok::Result::AgentLaunch(l)) = &ok.result {
                    hub.note_starter(&item.node, &l.agent_id, user);
                }
            }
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
            if let (Some(word), Some(v1::command_response::Result::Ok(_))) =
                (&item.quota_word, &r.result)
            {
                hub.quota_word_taken(&item.node, word.clone(), now_ms());
            }
        }
        // The rows go to a queue: this worker serves other windows too, and the store may be held. Nothing below awaits, so an ending known
        // here is written also when this task is dropped.
        if !recorded {
            // K14: terminal input that may roll up has no row yet; how it ended counts it or writes it.
            if let Some(key) = item.rollup {
                let answer = outcome.as_ref().map_err(|code| code.as_str());
                if let Some((key, outcome)) = hub.audit_rollup_counted(key, answer) {
                    hub.ended_rows().push(Row::Unrolled {
                        key,
                        at_ms: now_ms(),
                        outcome,
                    });
                }
            }
            continue;
        }
        let end = match outcome {
            Ok(r) => End::answer(&r, item.fresh_command, item.approval_decision, now_ms()),
            Err(code) => End::Without(code),
        };
        hub.ended_rows().ended(item.audit, end);
    }
    hub.ended_rows().settled().await;
}

#[cfg_attr(not(test), allow(dead_code))]
pub(super) async fn serve_client_loop<S>(
    conn: Conn<S>,
    hub: &Hub,
    first: Frame,
    access: &(dyn Fn() -> Option<crate::users::Access> + Sync),
    inflight: &mut Vec<Inflight>,
) -> Result<(), ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let mut clone_inbox = None;
    serve_client_loop_with_clone_inbox(
        conn,
        hub,
        first,
        AccessGate {
            access,
            ready: None,
            valid: &|| true,
        },
        inflight,
        &mut clone_inbox,
        None,
    )
    .await
}

async fn serve_client_loop_with_clone_inbox<'h, S>(
    mut conn: Conn<S>,
    hub: &'h Hub,
    first: Frame,
    gate: AccessGate<'_>,
    inflight: &mut Vec<Inflight>,
    clone_inbox: &mut Option<crate::clone_watch::Inbox<'h>>,
    life: Option<&Life>,
) -> Result<(), ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let limit = life.map_or(ACCESS_WAIT, Life::limit);
    if (first.stream_id, first.kind) != (STREAM_EVENTS, kinds::SUBSCRIBE) {
        return Err(invalid("frame"));
    }
    let sub = v1::Subscribe::decode(first.payload.as_slice()).map_err(|_| invalid("subscribe"))?;
    let current = access_when_ready(
        gate.access,
        gate.ready,
        limit,
        gate.valid,
        hub.store().access_turn(),
    )
    .await
    .ok_or(ServeError::Refused)?;
    // ADR-0086 step 3: a hub that stepped down serves no window.
    if let Some(r) = hub.superseded() {
        return Err(ServeError::Protocol(
            Error::new(ErrorCode::HubSuperseded).with("epoch", r.epoch.to_string().as_str()),
        ));
    }
    // ADR-0086 Amendment E (t-3558 S4): nor does a hub whose enforced lease lapsed, until a majority of its machines is back.
    if hub.lease_lapsed() {
        return Err(ServeError::Protocol(Error::new(ErrorCode::HubLeaseLapsed)));
    }
    // ADR-0106: the first frame a window gets says the role of the person it signed in as, for this connection (a change of role or
    // grants ends it, below). A window sends no `Hello`, so this `Welcome` comes unasked, before the snapshot; an older window ignores
    // a control frame it does not use.
    let mut welcome = v1::Welcome {
        // ADR-0086 step 2: the hub's epoch, for every window (a number, nothing of the record itself).
        hub_epoch: hub.hub_epoch(),
        ..client_welcome(&current, now_ms())
    };
    offer_hub_restart(
        &mut welcome,
        &current,
        hub.restarter().is_some(),
        hub.plain_restarter().is_some(),
    );
    conn.send(&frame(
        STREAM_CONTROL,
        kinds::WELCOME,
        welcome.encode_to_vec(),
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
    // A legacy cursor cannot say which local presentation IDs the window knows.
    // Once this hub has projected a local board, a legacy reconnect starts afresh.
    // A resumed window needs a snapshot to establish which still-open legacy cards it can retire.
    let fresh = restricted
        || (after_pos.is_some()
            && (hub.has_open_legacy_tasks()
                || (!sub.local_review_boards && hub.has_local_review_projection())));
    // Taken apart, so that only the live end lives as long as the connection. The snapshot is dropped once it is sent: the view it holds
    // shares the hub's message rings (ADR-0103), and a window that kept it would keep messages the hub has since let go, and make the
    // hub copy the rings at its next message. The backlog is read a page at a time and each event dropped once it is sent: a returning
    // window may have missed thousands (t-13514).
    let crate::hub::Subscription {
        snapshot,
        backlog,
        live,
    } = hub.subscribe(if fresh { None } else { after_pos })?;
    let mut legacy_tasks = LegacyTasks::default();
    let mut scope = None;
    let mut last_pos = sub.after_pos.unwrap_or(0);
    // ADR-0161: what this window was sent of the agents' activity lines: those of its snapshot's view, or none it can rely on.
    let mut activity_feed = crate::activity::Feed::default();
    // ADR-0171 (t-5890 step 2b, t-6143): this session's inbox for the progress lines of the clones its person starts here or in
    // another of their windows; kept open through `finish_unanswered` so a clone answered right after disconnect is still recorded.
    let clone_inbox = clone_inbox.insert(hub.clone_watch().open(&current.user));
    if let Some((view, pos)) = snapshot {
        activity_feed = crate::activity::Feed::after_snapshot(view.activity_version);
        let view = with_live_facts(view, hub, owner, Some(&current.user));
        scope = send_window_snapshot(
            &mut conn,
            &current,
            &view,
            pos,
            hub_local.as_deref(),
            &sub,
            &mut legacy_tasks,
        )
        .await?;
        last_pos = pos;
    }
    let mut snapshot_pos = last_pos;
    // ADR-0130 Amendment B: hints ride the last position this window saw.
    let mut seen_hint = hub.personal_hint(&current.user);
    let mut asked = tokio::time::Instant::now();
    let mut refresh_at = None;
    let mut pending_adoption = false;
    let archived = |event: &v1::Event| {
        event.producer_id == crate::ca::RESERVED_HUB_ID
            && matches!(&event.body, Some(v1::event::Body::TaskFieldsChanged(change))
                if change.fields.as_ref().is_some_and(|fields| fields.archived))
    };
    for d in backlog {
        let d = d?;
        if archived(&d.event) || (!sub.local_review_boards && legacy_tasks.observe(&d.event)) {
            refresh_at.get_or_insert_with(|| tokio::time::Instant::now() + Duration::from_secs(1));
        }
        send_window_event(
            &mut conn,
            hub,
            &d,
            &current,
            sub.local_review_boards,
            sub.team_restatements,
            &mut legacy_tasks,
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
    // ADR-0100 Amendment A: how often this window may have a repaint passed on, per stream ([`RepaintGate`]).
    let mut repaints = RepaintGate::default();
    // ADR-0065: only the owner is told who is asking to join (the card carries the number); memory only, never the event log.
    let mut pair_feed = None;
    if owner && hub.pairing().enabled() {
        let (feed, cards) = crate::pairing_net::WindowFeed::start(hub);
        for f in cards {
            conn.send(&f).await?;
        }
        pair_feed = Some(feed);
    }
    // ADR-0166 step 3: a running updater's output lines go to the owner's own windows only (unscoped, the owner's role), memory only.
    let mut self_update_feed =
        (owner && current.projects.is_none()).then(|| hub.self_update_lines().feed());
    loop {
        answer_ready(&mut conn, inflight, hub, scope.as_ref(), gate.access).await?;
        if let Some(feed) = pair_feed.as_mut() {
            for f in feed.poll(hub) {
                conn.send(&f).await?;
            }
        }
        if let Some(feed) = self_update_feed.as_mut() {
            for f in feed.poll() {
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
            if access_when_ready(
                gate.access,
                gate.ready,
                limit,
                gate.valid,
                hub.store().access_turn(),
            )
            .await
            .as_ref()
                != Some(&current)
            {
                return Err(ServeError::Refused);
            }
        }
        // Push whatever is waiting. A closed channel means the hub dropped this client for being too slow.
        // A scheduled snapshot takes its turn even if the live queue keeps filling.
        // t-4538: what one pass sends goes out in a few writes (at `CORK_LIMIT` and at `uncork` below), not one write per event. Nothing
        // in the pass waits on the window: it only sends (`send_window_event`), never reads a reply, a relay credit or a pong (those are
        // read by `answer_ready` and the relay loop above, before the pass). The one wait left is the socket's, when the window reads
        // slower than the hub writes, the same as before the pass was corked.
        conn.cork();
        while !pending_adoption && refresh_at.is_none_or(|at| tokio::time::Instant::now() < at) {
            match live.try_recv() {
                Ok(d) => {
                    if d.pos <= last_pos {
                        continue;
                    }
                    if scope.as_mut().is_none_or(|s| s.admit(&d.event)) {
                        // ADR-0049 Amendment B addendum: a shared-board event reaches a scoped window (one that opted in, the only
                        // kind `admit` lets one through to) projected, or not at all; never as the hub stored it.
                        let event = match scope.as_ref() {
                            Some(s) if crate::scope::Scope::is_board_event(&d.event) => {
                                let Some(event) = s.project_board_event(&d.event) else {
                                    continue;
                                };
                                Some(event)
                            }
                            Some(s)
                                if matches!(
                                    d.event.body,
                                    Some(v1::event::Body::TeamChanged(_))
                                ) =>
                            {
                                s.redact_team_roster(&d.event)
                            }
                            // ADR-0210: a pause names agents of every project it covers.
                            Some(s)
                                if matches!(
                                    d.event.body,
                                    Some(v1::event::Body::AgentsPauseChanged(_))
                                ) =>
                            {
                                let Some(event) = s.cut_pause_event(&d.event) else {
                                    continue;
                                };
                                Some(event)
                            }
                            Some(s) => s.redact_helper_parent(&d.event),
                            None => None,
                        };
                        let projected = event.map(|event| crate::hub::Delivered {
                            pos: d.pos,
                            event: std::sync::Arc::new(event),
                        });
                        let d = projected.as_ref().unwrap_or(&d);
                        let adoption = match &d.event.body {
                            Some(v1::event::Body::LocalTaskBoardChanged(change)) => hub
                                .local_board_adopted_after(
                                    &d.event.producer_id,
                                    &change.project_id,
                                    snapshot_pos,
                                ),
                            Some(v1::event::Body::LegacyTaskRetired(retirement)) => {
                                d.event.producer_id == crate::ca::RESERVED_HUB_ID
                                    && legacy_tasks.saw_raw_card(retirement)
                            }
                            _ => false,
                        };
                        if adoption {
                            // Keep the window's cursor before the replacement. It cannot
                            // see the new card beside the old row, even across a reconnect.
                            pending_adoption = true;
                            refresh_at.get_or_insert_with(|| {
                                tokio::time::Instant::now() + Duration::from_secs(1)
                            });
                            break;
                        }
                        if archived(&d.event)
                            || (!sub.local_review_boards && legacy_tasks.observe(&d.event))
                        {
                            refresh_at.get_or_insert_with(|| {
                                tokio::time::Instant::now() + Duration::from_secs(1)
                            });
                        }
                        send_window_event(
                            &mut conn,
                            hub,
                            d,
                            &current,
                            sub.local_review_boards,
                            sub.team_restatements,
                            &mut legacy_tasks,
                        )
                        .await?;
                        last_pos = last_pos.max(d.pos);
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    // What this pass already queued still goes out, as it did before the pass was corked.
                    conn.uncork().await?;
                    return Ok(());
                }
            }
        }
        conn.uncork().await?;
        // A legacy stream has no removal event. Refresh the board without
        // dropping terminal relays, at most once per second across a batch.
        if refresh_at.is_some_and(|at| tokio::time::Instant::now() >= at) {
            if access_when_ready(
                gate.access,
                gate.ready,
                limit,
                gate.valid,
                hub.store().access_turn(),
            )
            .await
            .as_ref()
                != Some(&current)
            {
                return Err(ServeError::Refused);
            }
            let hub_local = (owner && !restricted)
                .then(|| hub.local_mark_for(None).0)
                .flatten();
            let pos = if !sub.local_review_boards && !restricted {
                // t-2887: a removal refreshes every legacy window within the same second: one builds the refresh, the others that
                // have not read past it send the same. An adoption is refreshed from the hub's view, which holds the adopting event
                // this window has not read yet.
                let kept = (!pending_adoption)
                    .then(|| hub.legacy_refresh(last_pos, owner, hub_local.as_deref()))
                    .flatten();
                let refresh = match kept {
                    Some(refresh) => refresh,
                    None => {
                        let (view, pos) = hub.view();
                        let view = with_live_facts(view, hub, owner, None);
                        let refresh = Arc::new(legacy_refresh(&view, pos, owner, hub_local));
                        hub.keep_legacy_refresh(Arc::clone(&refresh));
                        refresh
                    }
                };
                legacy_tasks.follow(&refresh);
                // ADR-0161: a kept refresh may be older than the lines: every line and clear is sent again.
                activity_feed = crate::activity::Feed::default();
                send_legacy_refresh(&mut conn, &refresh).await?;
                scope = None;
                refresh.pos
            } else {
                let (view, pos) = hub.view();
                activity_feed = crate::activity::Feed::after_snapshot(view.activity_version);
                let view = with_live_facts(view, hub, owner, Some(&current.user));
                scope = send_window_snapshot(
                    &mut conn,
                    &current,
                    &view,
                    pos,
                    hub_local.as_deref(),
                    &sub,
                    &mut legacy_tasks,
                )
                .await?;
                pos
            };
            last_pos = pos;
            snapshot_pos = pos;
            pending_adoption = false;
            refresh_at = None;
        }
        // ADR-0171 (t-5890 step 2b): the progress lines of the clones this session started, memory only, to this session only.
        while let Some(line) = clone_inbox.try_next() {
            conn.send(&frame(
                STREAM_EVENTS,
                kinds::REPO_CLONE_PROGRESS,
                line.encode_to_vec(),
            ))
            .await?;
        }
        // ADR-0161: the agents' activity lines that changed, memory only, to exactly the windows that are sent each agent's state.
        for f in activity_feed.poll(hub, |key| {
            scope
                .as_ref()
                .map_or(crate::activity::Sees::Yes, |s| s.sees_agent(key))
        }) {
            conn.send(&f).await?;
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
            send_event_at(&mut conn, last_pos, &event).await?;
        }
        // F518220: a window quiet for a while is asked whether it is still there; its browser or library answers by itself.
        if life.is_some_and(|l| l.ask(asked)) {
            conn.ping().await?;
            asked = tokio::time::Instant::now();
        }
        // Watching the connection too: a client that went away ends this task.
        // A terminal frame from a node wakes this loop at once (input and output latency must not wait for the next tick).
        let received = tokio::select! {
            biased;
            r = tokio::time::timeout(PUSH, conn.recv()) => r,
            // A node answered: sent at the top of the loop, now (`answer_ready`).
            () = an_answer(inflight) => continue,
            Some(rf) = relay_frames.recv(), if !paced || room > 0 => {
                if paced {
                    room = room.saturating_sub(i64::try_from(rf.payload.len()).unwrap_or(i64::MAX));
                }
                conn.send(&frame(rf.stream, rf.kind, rf.payload)).await?;
                continue;
            }
        };
        match received {
            Ok(Ok(Some(f))) => match (f.stream_id, f.kind) {
                // A command; a terminal subscription arrives on the dynamic stream the client chose for it.
                (stream, 0) if stream == STREAM_COMMANDS || stream >= FIRST_DYNAMIC_STREAM => {
                    let Some(who) = access_when_ready(
                        gate.access,
                        gate.ready,
                        limit,
                        gate.valid,
                        hub.store().access_turn(),
                    )
                    .await
                    else {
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
                            clone_session: clone_inbox.key(),
                        },
                    )
                    .await?;
                }
                (stream, STREAM_CLOSE) if stream >= FIRST_DYNAMIC_STREAM => {
                    repaints.forget(stream);
                    relays.close(stream);
                }
                // ADR-0100 Amendment A: a fresh screen on the terminal this window watches on that stream, behind what it holds. A
                // window asking more often than `REPAINT_GAP` on a stream is not passed on: no scan of the router's relays for it.
                (stream, kinds::TERMINAL_REPAINT) if stream >= FIRST_DYNAMIC_STREAM => {
                    if v1::TerminalRepaint::decode(f.payload.as_slice()).is_ok()
                        && repaints.allow(stream, std::time::Instant::now())
                    {
                        relays.repaint(stream);
                    }
                }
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
                // ADR-0086 step 4: a replication frame belongs to a standby's own connection only, never to a window's.
                (STREAM_EVENTS, kind) if kinds::is_replica(kind) => return Err(invalid("kind")),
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

/// ADR-0100 Amendment A: a window asks for a fresh screen after a resize; asked again on the same stream sooner than this, the request
/// is dropped where it arrives, before the router looks through its relays for it (t-4606 step 3 review: kind 5 is the window's to
/// send as often as it likes, and the router's relays lock is the terminal fanout's too).
pub(super) const REPAINT_GAP: Duration = Duration::from_millis(100);

/// Streams one window's [`RepaintGate`] remembers within [`REPAINT_GAP`]; a request on a further stream in that time is dropped.
const REPAINT_STREAMS: usize = 64;

/// When each of one window's streams last had a repaint passed on.
#[derive(Default)]
pub(super) struct RepaintGate(std::collections::HashMap<u32, std::time::Instant>);

impl RepaintGate {
    /// Whether a repaint on `stream` at `now` goes on to the router; if so, it is remembered.
    pub(super) fn allow(&mut self, stream: u32, now: std::time::Instant) -> bool {
        let recent = |at: &std::time::Instant| now.saturating_duration_since(*at) < REPAINT_GAP;
        if self.0.get(&stream).is_some_and(recent) {
            return false;
        }
        if self.0.len() >= REPAINT_STREAMS {
            self.0.retain(|_, at| recent(at));
            if self.0.len() >= REPAINT_STREAMS {
                return false;
            }
        }
        self.0.insert(stream, now);
        true
    }

    /// The window ended `stream`.
    pub(super) fn forget(&mut self, stream: u32) {
        self.0.remove(&stream);
    }
}

/// Longest a client waits for a node's answer to a routed command.
pub(super) const COMMAND_DEADLINE: Duration = Duration::from_secs(30);
/// Routed commands one client may have waiting at once.
pub(super) const MAX_INFLIGHT: usize = 256;
/// Mesh posts one node may have waiting at once (ADR-0031).
pub(super) const MAX_NODE_POSTS: usize = 64;

#[cfg(test)]
#[path = "client/legacy_refresh_measure.rs"]
mod legacy_refresh_measure;

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod local_board_snapshot_tests {
    use super::*;
    use v1::event::Body;
    use v1::local_task_board_changed::Task;

    pub(super) async fn connect_window(
        hub: std::sync::Arc<Hub>,
        sub: v1::Subscribe,
    ) -> Conn<tokio::io::DuplexStream> {
        connect_window_reporting(hub, sub, |result| result.unwrap()).await
    }

    pub(super) async fn connect_window_reporting(
        hub: std::sync::Arc<Hub>,
        sub: v1::Subscribe,
        finished: impl FnOnce(Result<(), ServeError>) + Send + 'static,
    ) -> Conn<tokio::io::DuplexStream> {
        let (client, server) = tokio::io::duplex(8192);
        tokio::spawn(async move {
            let (mut conn, _) = agora_protocol::ws::accept_with_token(server).await.unwrap();
            let first = conn.recv().await.unwrap().unwrap();
            finished(serve_client(conn, &hub, first).await);
        });
        let mut conn = agora_protocol::ws::connect(client, "ws://localhost/")
            .await
            .unwrap();
        conn.send(&frame(STREAM_EVENTS, kinds::SUBSCRIBE, sub.encode_to_vec()))
            .await
            .unwrap();
        assert_eq!(
            next_window_frame(&mut conn).await.unwrap().kind,
            kinds::WELCOME
        );
        conn
    }

    async fn next_window_frame(conn: &mut Conn<tokio::io::DuplexStream>) -> Option<Frame> {
        tokio::time::timeout(Duration::from_secs(2), conn.recv())
            .await
            .expect("window frame timed out")
            .unwrap()
    }

    /// ADR-0210: a machine names the device that asked for a pause; a window hears the person the hub knows for it, and of a device the
    /// hub does not know, or that was removed, nobody.
    #[tokio::test]
    async fn a_window_hears_who_paused_a_machine_and_never_the_devices_id() {
        use crate::session::NodeSession;
        use crate::store::SqliteStore;
        use std::sync::Arc;

        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        let devices = "INSERT INTO user_devices (device_id, user_id, name, public_key, created_ms, last_used_ms, revoked_ms)
                     VALUES ('phone', 'eda', 'Phone', x'01', 1, 1, 0), ('old', 'eda', 'Old', x'02', 1, 1, 5)";
        hub.store().lock().unwrap().execute(devices, []).unwrap();
        let people = "INSERT INTO users (id, name, role, created_ms) VALUES ('eda', 'Eda\u{202E} K.', 'owner', 1)";
        hub.store().lock().unwrap().execute(people, []).unwrap();
        let pause = agora_protocol::handshake::AGENTS_PAUSE_V1.to_string();
        let support = Support {
            generations: vec![1],
            capabilities: vec![pause.clone()],
            required: Vec::new(),
        };
        let mut node = NodeSession::new(hub.store(), "n1", &support);
        let hello = v1::Hello {
            role: v1::Role::Node as i32,
            protocol_generations: vec![1],
            capabilities: vec![pause],
            ..Default::default()
        };
        node.hello(&hello, 0).unwrap();
        node.resume(&v1::Resume::default()).unwrap();
        let mut seq = 0;
        let mut say = |body| {
            seq += 1;
            let event = v1::Event {
                producer_id: "n1".into(),
                seq,
                body: Some(body),
                ..Default::default()
            };
            hub.ingest(&mut node, &event.encode_to_vec()).unwrap();
        };
        let asked_by = |device: &str| v1::AgentsPauseChanged {
            pause_id: "p-1".into(),
            phase: v1::AgentsPausePhase::Waiting as i32,
            person_id: device.into(),
            // No machine names a person: this one tries.
            person_name: "The boss".into(),
            ..Default::default()
        };
        let named = |person: &str, name: &str| v1::AgentsPauseChanged {
            person_name: name.into(),
            ..asked_by(person)
        };
        say(Body::NodeOnline(v1::NodeOnline {
            node_id: "n1".into(),
            ..Default::default()
        }));
        say(Body::AgentsPauseChanged(asked_by("phone")));
        let mut window = connect_window(Arc::clone(&hub), v1::Subscribe::default()).await;
        let frame = next_window_frame(&mut window).await.unwrap();
        let snapshot = v1::Snapshot::decode(frame.payload.as_slice()).unwrap();
        assert_eq!(snapshot.nodes[0].agents_pause, [named("eda", "Eda K.")]);
        for (device, person, name) in [
            ("phone", "eda", "Eda K."),
            ("owner", "owner", ""),
            ("old", "", ""),
            ("x", "", ""),
            ("", "", ""),
        ] {
            say(Body::AgentsPauseChanged(asked_by(device)));
            let frame = next_window_frame(&mut window).await.unwrap();
            let event = v1::PositionedEvent::decode(frame.payload.as_slice()).unwrap();
            let body = event.event.and_then(|e| e.body);
            assert_eq!(body, Some(Body::AgentsPauseChanged(named(person, name))));
        }
    }

    #[tokio::test]
    async fn an_imported_legacy_card_is_replaced_in_both_window_streams() {
        use crate::session::NodeSession;
        use crate::store::SqliteStore;
        use std::sync::Arc;
        use v1::event::Body;

        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        let support = Support {
            generations: vec![1],
            capabilities: Vec::new(),
            required: Vec::new(),
        };
        let mut node = NodeSession::new(hub.store(), "writer", &support);
        node.hello(
            &v1::Hello {
                role: v1::Role::Node as i32,
                protocol_generations: vec![1],
                ..Default::default()
            },
            0,
        )
        .unwrap();
        node.resume(&v1::Resume::default()).unwrap();
        hub.ingest(
            &mut node,
            &v1::Event {
                producer_id: "writer".into(),
                seq: 1,
                body: Some(Body::TaskChanged(v1::TaskChanged {
                    project_id: "p".into(),
                    task_id: "t-40".into(),
                    title: "Local card".into(),
                    ..Default::default()
                })),
                ..Default::default()
            }
            .encode_to_vec(),
        )
        .unwrap();

        let mut windows = Vec::new();
        for modern in [false, true] {
            let mut window = connect_window(
                Arc::clone(&hub),
                v1::Subscribe {
                    local_review_boards: modern,
                    ..Default::default()
                },
            )
            .await;
            let frame = next_window_frame(&mut window).await.unwrap();
            assert_eq!(frame.kind, kinds::SNAPSHOT);
            let snapshot = v1::Snapshot::decode(frame.payload.as_slice()).unwrap();
            assert_eq!(snapshot.tasks.len(), 1);
            assert_eq!(snapshot.tasks[0].task_id, "t-40");
            windows.push(window);
        }

        hub.board_joined(
            "writer",
            "p",
            &v1::BoardJoinResult {
                tasks: vec![v1::BoardJoinTask {
                    fields: None,
                    task_id: "t-40".into(),
                    title: "Local card".into(),
                    ..Default::default()
                }],
                ..Default::default()
            },
            Some(false),
            1000,
        );
        for window in &mut windows {
            let frame = next_window_frame(window).await.unwrap();
            assert_eq!(frame.kind, kinds::SNAPSHOT);
            let snapshot = v1::Snapshot::decode(frame.payload.as_slice()).unwrap();
            assert_eq!(snapshot.tasks.len(), 1);
            assert_eq!(snapshot.tasks[0].task_id, "t-1");
            assert_eq!(snapshot.tasks[0].title, "Local card");
        }

        // The BoardJoin result can arrive before the published local row. A window that never saw it gets an ordinary update.
        hub.board_joined(
            "writer",
            "p",
            &v1::BoardJoinResult {
                tasks: vec![v1::BoardJoinTask {
                    fields: None,
                    task_id: "t-90".into(),
                    title: "Unseen local card".into(),
                    ..Default::default()
                }],
                ..Default::default()
            },
            Some(false),
            1001,
        );
        for window in &mut windows {
            let frame = next_window_frame(window).await.unwrap();
            assert_eq!(frame.kind, kinds::POSITIONED_EVENT);
            let event = v1::PositionedEvent::decode(frame.payload.as_slice()).unwrap();
            assert!(
                matches!(event.event.and_then(|event| event.body), Some(Body::TaskChanged(row))
                if row.task_id == "t-2" && row.title == "Unseen local card")
            );
        }
    }

    #[tokio::test]
    async fn legacy_window_refreshes_only_for_a_previously_shown_retirement() {
        use crate::session::NodeSession;
        use crate::store::SqliteStore;
        use std::sync::Arc;

        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        let support = Support {
            generations: vec![1],
            capabilities: Vec::new(),
            required: Vec::new(),
        };
        let mut node = NodeSession::new(hub.store(), "writer", &support);
        node.hello(
            &v1::Hello {
                role: v1::Role::Node as i32,
                protocol_generations: vec![1],
                ..Default::default()
            },
            0,
        )
        .unwrap();
        node.resume(&v1::Resume::default()).unwrap();
        let mut publish = |seq, body| {
            let event = v1::Event {
                producer_id: "writer".into(),
                seq,
                body: Some(body),
                ..Default::default()
            };
            hub.ingest(&mut node, &event.encode_to_vec()).unwrap();
        };
        publish(
            1,
            Body::CheckoutDiscovered(v1::CheckoutDiscovered {
                node_id: "writer".into(),
                checkout_id: "repo".into(),
                project_id: "p".into(),
                path: "/project".into(),
            }),
        );
        let change = |revision, state: v1::LocalTaskBoardState, task| {
            Body::LocalTaskBoardChanged(v1::LocalTaskBoardChanged {
                team_only: false,
                project_id: "p".into(),
                revision,
                state: state as i32,
                task,
            })
        };
        let mut row = v1::LocalTaskBoardRow {
            fields: None,
            task_id: "t-1".into(),
            title: "Assigned task".into(),
            claimed_by_agent_id: "writer/a".into(),
            review: Some(v1::TaskReview {
                state: v1::TaskReviewState::Pending as i32,
                report_revision: 1,
                reporting_agent_id: "writer/a".into(),
                ..Default::default()
            }),
            ..Default::default()
        };
        publish(
            2,
            Body::CheckoutDiscovered(v1::CheckoutDiscovered {
                node_id: "writer".into(),
                checkout_id: "empty".into(),
                project_id: "empty".into(),
                path: "/empty".into(),
            }),
        );
        publish(
            3,
            Body::TaskChanged(v1::TaskChanged {
                task_id: "t-2".into(),
                project_id: "p".into(),
                title: "Old card".into(),
                ..Default::default()
            }),
        );
        publish(
            4,
            change(
                1,
                v1::LocalTaskBoardState::Writable,
                Some(Task::Upsert(row.clone())),
            ),
        );

        let mut old = connect_window(Arc::clone(&hub), v1::Subscribe::default()).await;
        let frame = next_window_frame(&mut old).await.unwrap();
        assert_eq!(frame.kind, kinds::SNAPSHOT);
        let snapshot = v1::Snapshot::decode(frame.payload.as_slice()).unwrap();
        assert!(snapshot.local_review_boards.is_empty());
        assert_eq!(snapshot.tasks.len(), 2);
        let task = snapshot
            .tasks
            .iter()
            .find(|task| task.title == "Assigned task")
            .unwrap();
        assert!(task.local_board_node_id.is_empty() && task.review.is_none());
        assert_eq!(task.claimed_by_agent_id, "writer/a");
        assert!(!task.done);

        let mut modern = connect_window(
            Arc::clone(&hub),
            v1::Subscribe {
                local_review_boards: true,
                ..Default::default()
            },
        )
        .await;
        let frame = next_window_frame(&mut modern).await.unwrap();
        let modern_snapshot = v1::Snapshot::decode(frame.payload.as_slice()).unwrap();
        let modern_card = modern_snapshot
            .tasks
            .iter()
            .find(|task| task.task_id == "t-1")
            .unwrap();
        assert_eq!(modern_card.local_board_node_id, "writer");
        assert!(modern_card.review.is_some());
        assert_eq!(modern_snapshot.local_review_boards.len(), 1);
        row.title = "Updated task".into();
        publish(
            5,
            change(
                2,
                v1::LocalTaskBoardState::Unspecified,
                Some(Task::Upsert(row)),
            ),
        );
        let frame = next_window_frame(&mut old).await.unwrap();
        let old_update = v1::PositionedEvent::decode(frame.payload.as_slice()).unwrap();
        assert!(matches!(
            old_update.event.unwrap().body,
            Some(Body::TaskChanged(change)) if change.task_id == task.task_id
                && change.title == "Updated task"
        ));
        let frame = next_window_frame(&mut modern).await.unwrap();
        let modern_update = v1::PositionedEvent::decode(frame.payload.as_slice()).unwrap();
        assert!(matches!(
            modern_update.event.unwrap().body,
            Some(Body::LocalTaskBoardChanged(change)) if change.revision == 2
        ));

        let before_adoption = modern_update.pos;
        publish(
            6,
            change(
                3,
                v1::LocalTaskBoardState::Unspecified,
                Some(Task::Upsert(v1::LocalTaskBoardRow {
                    fields: None,
                    task_id: "t-2".into(),
                    title: "Adopted card".into(),
                    ..Default::default()
                })),
            ),
        );
        // The first update at the adoption boundary is a replacement snapshot in
        // both views. The raw row never appears beside the writer-scoped one.
        for window in [&mut old, &mut modern] {
            let frame = next_window_frame(window).await.unwrap();
            assert_eq!(frame.kind, kinds::SNAPSHOT);
            let snapshot = v1::Snapshot::decode(frame.payload.as_slice()).unwrap();
            assert_eq!(snapshot.tasks.len(), 2);
            assert!(snapshot.tasks.iter().all(|task| task.title != "Old card"));
        }
        let mut modern_resume = connect_window(
            Arc::clone(&hub),
            v1::Subscribe {
                after_pos: Some(before_adoption),
                local_review_boards: true,
                ..Default::default()
            },
        )
        .await;
        assert_eq!(
            next_window_frame(&mut modern_resume).await.unwrap().kind,
            kinds::SNAPSHOT
        );

        publish(
            7,
            Body::LocalTaskBoardChanged(v1::LocalTaskBoardChanged {
                team_only: false,
                project_id: "empty".into(),
                revision: 3,
                state: v1::LocalTaskBoardState::Promoted as i32,
                task: None,
            }),
        );
        assert!(
            tokio::time::timeout(Duration::from_millis(1100), old.recv())
                .await
                .is_err()
        );
        let frame = next_window_frame(&mut modern).await.unwrap();
        assert_eq!(frame.kind, kinds::POSITIONED_EVENT);
        publish(8, change(4, v1::LocalTaskBoardState::Promoted, None));
        let frame = next_window_frame(&mut modern).await.unwrap();
        let retirement = v1::PositionedEvent::decode(frame.payload.as_slice()).unwrap();
        assert!(matches!(
            retirement.event.unwrap().body,
            Some(Body::LocalTaskBoardChanged(change)) if change.state() == v1::LocalTaskBoardState::Promoted
        ));
        let frame = next_window_frame(&mut old).await.unwrap();
        assert_eq!(frame.kind, kinds::SNAPSHOT);
        let refreshed = v1::Snapshot::decode(frame.payload.as_slice()).unwrap();
        assert!(refreshed.tasks.is_empty() && refreshed.local_review_boards.is_empty());
        assert_eq!(refreshed.pos, retirement.pos);
        let mut reconnected = connect_window(
            Arc::clone(&hub),
            v1::Subscribe {
                after_pos: Some(old_update.pos),
                ..Default::default()
            },
        )
        .await;
        let frame = next_window_frame(&mut reconnected).await.unwrap();
        assert_eq!(frame.kind, kinds::SNAPSHOT);
        let snapshot = v1::Snapshot::decode(frame.payload.as_slice()).unwrap();
        assert!(snapshot.tasks.is_empty() && snapshot.local_review_boards.is_empty());
        assert_eq!(snapshot.pos, retirement.pos);
    }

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
                        fields: None,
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
        let (legacy, _) = fitted_window_snapshot(&view, 9, true, None, false, false);
        assert_eq!(legacy.tasks.len(), 2);
        assert_ne!(legacy.tasks[0].task_id, legacy.tasks[1].task_id);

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
        overflow.clear();
        fit_legacy_local_tasks(&scoped, 9, &mut 0, &mut snapshot, &mut overflow);
        assert!(snapshot.local_review_boards.is_empty() && snapshot.tasks.is_empty());
        assert!(matches!(
            overflow.as_slice(),
            [v1::Event { producer_id, body: Some(Body::TaskChanged(row)), .. }]
            if producer_id == crate::ca::RESERVED_HUB_ID && row.task_id == legacy.tasks[1].task_id
        ));
    }

    /// t-6238: a team-only machine board says so in the window's snapshot, in its metadata or, when that does not fit, in the overflow's
    /// state statement (not in its cards' changes).
    #[test]
    fn a_team_only_board_says_so_in_the_snapshot_and_its_overflow() {
        let mut view = View::default();
        view.checkouts
            .insert("a".into(), ("a".into(), "p".into(), "/project".into()));
        for (seq, change) in [
            v1::LocalTaskBoardChanged {
                project_id: "p".into(),
                revision: 1,
                state: v1::LocalTaskBoardState::Writable as i32,
                team_only: true,
                ..Default::default()
            },
            v1::LocalTaskBoardChanged {
                project_id: "p".into(),
                revision: 2,
                task: Some(Task::Upsert(v1::LocalTaskBoardRow {
                    task_id: "t-1".into(),
                    title: "first".into(),
                    ..Default::default()
                })),
                ..Default::default()
            },
        ]
        .into_iter()
        .enumerate()
        {
            view.apply(&v1::Event {
                producer_id: "a".into(),
                seq: seq as u64 + 1,
                body: Some(Body::LocalTaskBoardChanged(change)),
                ..Default::default()
            });
        }
        let snapshot = snapshot_of(&view, 9);
        assert!(snapshot.local_review_boards[0].team_only);
        let (mut snapshot, mut overflow) = (v1::Snapshot::default(), Vec::new());
        fit_local_boards(&view, 9, &mut 0, &mut snapshot, &mut overflow);
        let flags: Vec<_> = overflow
            .iter()
            .map(|event| match event.body.as_ref() {
                Some(Body::LocalTaskBoardChanged(change)) => (change.state, change.team_only),
                other => panic!("not a board change: {other:?}"),
            })
            .collect();
        assert_eq!(
            flags,
            [(v1::LocalTaskBoardState::Writable as i32, true), (0, false)]
        );
    }

    /// ADR-0156 slice 3 (t-3205 S9): a node board's card in a window's snapshot keeps its holder's checkpoint and its last transfer,
    /// inline and in the overflow, for the owner and for a window granted the project on that machine; a window granted the project
    /// elsewhere gets neither the card nor its checkpoint.
    #[test]
    fn a_node_boards_card_keeps_its_checkpoint_and_transfer_in_the_snapshot() {
        let mut view = View::default();
        view.checkouts
            .insert("a".into(), ("a".into(), "p".into(), "/project".into()));
        view.checkouts
            .insert("b".into(), ("b".into(), "p".into(), "/other".into()));
        let checkpoint = v1::TaskCheckpoint {
            summary: "parser done".into(),
            commits: vec!["a".repeat(40)],
            branch: "work".into(),
            claim_revision: 3,
            holder_agent_id: "a/x".into(),
            ..Default::default()
        };
        let transfer = v1::TaskTransferRecord {
            by: "owner".into(),
            from_agent_id: "a/w".into(),
            to_agent_id: "a/x".into(),
            at_ms: 7,
            claim_revision: 2,
            ..Default::default()
        };
        view.apply(&v1::Event {
            producer_id: "a".into(),
            seq: 1,
            body: Some(Body::LocalTaskBoardChanged(v1::LocalTaskBoardChanged {
                project_id: "p".into(),
                revision: 1,
                task: Some(Task::Upsert(v1::LocalTaskBoardRow {
                    task_id: "t-1".into(),
                    title: "Parser".into(),
                    claimed_by_agent_id: "a/x".into(),
                    checkpoint: Some(checkpoint.clone()),
                    last_transfer: Some(transfer.clone()),
                    ..Default::default()
                })),
                ..Default::default()
            })),
            ..Default::default()
        });
        let card = |snapshot: &v1::Snapshot| {
            snapshot
                .tasks
                .iter()
                .find(|t| t.local_board_node_id == "a" && t.task_id == "t-1")
                .cloned()
        };
        let room = || usize::MAX;
        let owner = card(&snapshot_of(&view, 9)).unwrap();
        assert_eq!(owner.checkpoint.as_ref(), Some(&checkpoint));
        assert_eq!(owner.last_transfer.as_ref(), Some(&transfer));

        let granted =
            crate::scope::Scope::from_view(["a/p".into()].into(), &view).filter_view(&view);
        let mut snapshot = v1::Snapshot::default();
        let mut overflow = Vec::new();
        fit_local_boards(&granted, 9, &mut room(), &mut snapshot, &mut overflow);
        let inline = card(&snapshot).unwrap();
        assert_eq!(
            (inline.checkpoint, inline.last_transfer),
            (Some(checkpoint.clone()), Some(transfer.clone()))
        );
        // A card too big for the frame follows as the board's own row, whole.
        let mut snapshot = v1::Snapshot::default();
        overflow.clear();
        fit_local_boards(&granted, 9, &mut 0, &mut snapshot, &mut overflow);
        assert!(overflow.iter().any(|e| matches!(
            e.body.as_ref(),
            Some(Body::LocalTaskBoardChanged(v1::LocalTaskBoardChanged { task: Some(Task::Upsert(row)), .. }))
            if row.checkpoint.as_ref() == Some(&checkpoint) && row.last_transfer.as_ref() == Some(&transfer)
        )));

        let elsewhere =
            crate::scope::Scope::from_view(["b/p".into()].into(), &view).filter_view(&view);
        let mut snapshot = v1::Snapshot::default();
        overflow.clear();
        fit_local_boards(&elsewhere, 9, &mut room(), &mut snapshot, &mut overflow);
        assert!(card(&snapshot).is_none() && overflow.is_empty());
    }

    /// ADR-0156 slice 3 (t-3205 S8, t-3704): a shared board's card carries its holder's checkpoint and its last hand-on in the
    /// owner's snapshot; a window granted the project sees the card but neither of them.
    #[test]
    fn a_shared_boards_card_carries_its_checkpoint_to_the_owner_only() {
        let mut view = View::default();
        view.checkouts
            .insert("a".into(), ("a".into(), "p".into(), "/project".into()));
        let hub = |seq: u64, body: Body| v1::Event {
            producer_id: crate::ca::RESERVED_HUB_ID.into(),
            seq,
            body: Some(body),
            ..Default::default()
        };
        view.apply(&hub(
            4,
            Body::TaskChanged(v1::TaskChanged {
                project_id: "p".into(),
                task_id: "t-1".into(),
                title: "Parser".into(),
                claimed_by_agent_id: "a/x".into(),
                ..Default::default()
            }),
        ));
        let checkpoint = v1::TaskCheckpoint {
            summary: "parser done".into(),
            branch: "work".into(),
            claim_revision: 4,
            holder_agent_id: "a/x".into(),
            ..Default::default()
        };
        view.apply(&hub(
            5,
            Body::TaskCheckpointChanged(v1::TaskCheckpointChanged {
                project_id: "p".into(),
                task_id: "t-1".into(),
                checkpoint: Some(checkpoint.clone()),
            }),
        ));
        // t-3704: the card's last hand-on, from the hub's TRANSFERRED line.
        view.apply(&hub(
            6,
            Body::TaskHistoryRecorded(v1::TaskHistoryRecorded {
                project_id: "p".into(),
                task_id: "t-1".into(),
                entry: Some(v1::TaskHistoryEntry {
                    reason: 0,
                    kind: v1::TaskHistoryKind::Transferred as i32,
                    at_ms: 6,
                    actor_user_id: "owner".into(),
                    actor_agent_id: "a/w".into(),
                    assignee_agent_id: "a/x".into(),
                    text: String::new(),
                }),
            }),
        ));
        let moved = v1::TaskTransferRecord {
            by: "owner".into(),
            from_agent_id: "a/w".into(),
            to_agent_id: "a/x".into(),
            at_ms: 6,
            claim_revision: 4,
            ..Default::default()
        };
        let card = |snapshot: &v1::Snapshot| {
            snapshot
                .tasks
                .iter()
                .find(|t| t.local_board_node_id.is_empty() && t.task_id == "t-1")
                .cloned()
                .unwrap()
        };
        let owners = card(&snapshot_of(&view, 9));
        assert_eq!(
            (owners.checkpoint, owners.last_transfer),
            (Some(checkpoint), Some(moved))
        );
        let granted = crate::scope::Scope::from_view(["a/p".into()].into(), &view)
            .with_shared_boards()
            .filter_view(&view);
        let seen = card(&snapshot_of(&granted, 9));
        assert_eq!(
            (
                seen.claimed_by_agent_id.as_str(),
                seen.checkpoint,
                seen.last_transfer
            ),
            ("a/x", None, None)
        );
    }

    /// ADR-0156 slice 3 (t-3205 S6b): a node board's card carries its claim revision in a window's snapshot, inline and as the board's
    /// own row in the overflow, so a window can name it in a Take back or a hand-on; an open card's is 0.
    #[test]
    fn a_node_boards_card_carries_its_claim_revision() {
        let mut view = View::default();
        view.checkouts
            .insert("a".into(), ("a".into(), "p".into(), "/project".into()));
        for (seq, task, claimer, revision) in [(1, "t-1", "a/x", 12), (2, "t-2", "", 0)] {
            view.apply(&v1::Event {
                producer_id: "a".into(),
                seq,
                body: Some(Body::LocalTaskBoardChanged(v1::LocalTaskBoardChanged {
                    project_id: "p".into(),
                    revision: seq,
                    task: Some(Task::Upsert(v1::LocalTaskBoardRow {
                        task_id: task.into(),
                        title: "Parser".into(),
                        claimed_by_agent_id: claimer.into(),
                        claim_revision: revision,
                        ..Default::default()
                    })),
                    ..Default::default()
                })),
                ..Default::default()
            });
        }
        let revision = |snapshot: &v1::Snapshot, task: &str| {
            snapshot
                .tasks
                .iter()
                .find(|t| t.local_board_node_id == "a" && t.task_id == task)
                .map(|t| t.claim_revision)
        };
        let owner = snapshot_of(&view, 9);
        assert_eq!(
            (revision(&owner, "t-1"), revision(&owner, "t-2")),
            (Some(12), Some(0))
        );
        let granted =
            crate::scope::Scope::from_view(["a/p".into()].into(), &view).filter_view(&view);
        let mut snapshot = v1::Snapshot::default();
        let mut overflow = Vec::new();
        let mut room = usize::MAX;
        fit_local_boards(&granted, 9, &mut room, &mut snapshot, &mut overflow);
        assert_eq!(revision(&snapshot, "t-1"), Some(12));
        let mut snapshot = v1::Snapshot::default();
        overflow.clear();
        fit_local_boards(&granted, 9, &mut 0, &mut snapshot, &mut overflow);
        assert!(overflow.iter().any(|e| matches!(
            e.body.as_ref(),
            Some(Body::LocalTaskBoardChanged(v1::LocalTaskBoardChanged { task: Some(Task::Upsert(row)), .. }))
            if row.task_id == "t-1" && row.claim_revision == 12
        )));
    }

    /// ADR-0169 (t-6003 S3b-3c): a node board's card in one of its flows carries its run into the window's card, as the row goes.
    #[test]
    fn a_node_boards_card_carries_its_flow_run() {
        let mut view = View::default();
        view.checkouts
            .insert("a".into(), ("a".into(), "p".into(), "/project".into()));
        let run = v1::TaskFlowRun {
            name: "checked".into(),
            flow_sha256: vec![0xab; 32],
            step_id: "tests".into(),
            loop_count: 1,
            last_note: "The tests failed.".into(),
            state: v1::TaskFlowRunState::Running as i32,
            paused_why: String::new(),
            note: String::new(),
            check_output: String::new(),
        };
        view.apply(&v1::Event {
            producer_id: "a".into(),
            seq: 1,
            body: Some(Body::LocalTaskBoardChanged(v1::LocalTaskBoardChanged {
                project_id: "p".into(),
                revision: 1,
                task: Some(Task::Upsert(v1::LocalTaskBoardRow {
                    task_id: "t-1".into(),
                    title: "Parser".into(),
                    claimed_by_agent_id: "a/x".into(),
                    flow_run: Some(run.clone()),
                    reviews: Some("t-2".into()),
                    ..Default::default()
                })),
                ..Default::default()
            })),
            ..Default::default()
        });
        let card = snapshot_of(&view, 9)
            .tasks
            .into_iter()
            .find(|t| t.local_board_node_id == "a" && t.task_id == "t-1")
            .unwrap();
        assert_eq!(card.flow_run, Some(run));
        assert_eq!(card.reviews.as_deref(), Some("t-2"));
    }

    /// ADR-0169 Amendment D (t-11088 b3c): a window that asked for every flow (`Subscribe.many_flows`) gets each flow in force on a
    /// board, the ones beside the last first, each with its own use and cut as the board's flow is; an older window gets the flow
    /// enabled last only, as before.
    #[test]
    fn a_window_that_asked_gets_every_flow_of_a_board_and_an_older_one_the_last() {
        let mut view = View::default();
        let changed = |sha: u8| v1::FlowChanged {
            project_id: "p".into(),
            name: format!("f{sha}"),
            flow_sha256: vec![sha; 32],
            state: v1::FlowState::Enabled as i32,
            team_version: u64::from(sha),
            actor_person_id: "owner".into(),
            ..Default::default()
        };
        for (seq, body) in [
            Body::FlowChanged(changed(1)),
            Body::FlowChanged(changed(2)),
            Body::FlowUseChanged(v1::FlowUseChanged {
                project_id: "p".into(),
                flow_sha256: vec![1; 32],
                r#use: Some(v1::FlowUse {
                    tasks_taken: 4,
                    checks_this_hour: 1,
                }),
            }),
        ]
        .into_iter()
        .enumerate()
        {
            view.apply(&v1::Event {
                producer_id: "a".into(),
                seq: seq as u64 + 1,
                body: Some(body),
                ..Default::default()
            });
        }
        let flows = |many: bool, owner: bool| {
            fitted_window_snapshot(&view, 9, owner, None, false, many)
                .0
                .flows
                .into_iter()
                .map(|f| {
                    let change = f.change.unwrap_or_default();
                    (
                        change.flow_sha256[0],
                        change.actor_person_id,
                        f.r#use.map(|u| u.tasks_taken),
                    )
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(flows(false, true), [(2, "owner".to_string(), None)]);
        assert_eq!(
            flows(true, true),
            [
                (1, "owner".to_string(), Some(4)),
                (2, "owner".to_string(), None)
            ]
        );
        assert_eq!(
            flows(true, false),
            [(1, String::new(), Some(4)), (2, String::new(), None)]
        );
    }

    /// ADR-0169 (t-6005): the snapshot carries each board's flow in force, named by its writer; the owner's full window gets the
    /// statement and who enabled it, every other window the flow without them.
    #[test]
    fn the_snapshot_carries_each_boards_flow_and_its_statement_only_to_the_owner() {
        let mut view = View::default();
        let enabled = v1::FlowChanged {
            specialist_pins: vec![v1::SpecialistFlowBinding {
                slot: "dev".into(),
                run_id: vec![1; 16],
                role: Some(v1::SpecialistRevision { id: 1, revision: 2 }),
            }],
            project_id: "p".into(),
            name: "lead-dev-review".into(),
            flow_sha256: vec![1; 32],
            state: v1::FlowState::Enabled as i32,
            team_version: 3,
            actor_person_id: "owner".into(),
            actor_device_id: "web-1".into(),
            statement: Some(v1::FlowStatement {
                project_id: "p".into(),
                name: "lead-dev-review".into(),
                flow_sha256: vec![1; 32],
                signature: vec![9; 64],
                ..Default::default()
            }),
        };
        view.apply(&v1::Event {
            producer_id: "a".into(),
            seq: 1,
            body: Some(Body::FlowChanged(enabled.clone())),
            ..Default::default()
        });
        let owner = snapshot_for_client(&view, 9, true);
        assert_eq!(
            owner.flows,
            vec![v1::FlowInForce {
                local_board_node_id: "a".into(),
                change: Some(enabled.clone()),
                r#use: None,
            }]
        );
        // ADR-0176: with the writer's count for that flow, to every window that gets the flow.
        let used = v1::FlowUse {
            tasks_taken: 2,
            checks_this_hour: 6,
        };
        view.apply(&v1::Event {
            producer_id: "a".into(),
            seq: 2,
            body: Some(Body::FlowUseChanged(v1::FlowUseChanged {
                project_id: "p".into(),
                flow_sha256: vec![1; 32],
                r#use: Some(used),
            })),
            ..Default::default()
        });
        for owner in [true, false] {
            assert_eq!(
                snapshot_for_client(&view, 9, owner).flows[0].r#use,
                Some(used),
                "{owner}"
            );
        }
        let member = snapshot_for_client(&view, 9, false);
        let cut = member.flows[0].change.clone().unwrap();
        assert!(cut.specialist_pins.is_empty());
        assert_eq!(member.flows[0].local_board_node_id, "a");
        assert!(
            cut.statement.is_none()
                && cut.actor_person_id.is_empty()
                && cut.actor_device_id.is_empty()
        );
        assert_eq!(cut.flow_sha256, enabled.flow_sha256);
        // Ended, it is gone from the next snapshot.
        view.apply(&v1::Event {
            producer_id: "a".into(),
            seq: 3,
            body: Some(Body::FlowChanged(v1::FlowChanged {
                state: v1::FlowState::Stopped as i32,
                statement: None,
                ..enabled
            })),
            ..Default::default()
        });
        assert!(snapshot_for_client(&view, 10, true).flows.is_empty());
    }

    /// ADR-0176: the snapshot carries each folder that still holds work, under its hub-wide id, as the live event left it; a folder
    /// that no longer holds anything is gone from the next one.
    #[test]
    fn the_snapshot_carries_each_folder_that_holds_work() {
        let mut view = View::default();
        let held = |seq, held_paths| v1::Event {
            producer_id: "laptop".into(),
            seq,
            at_ms: 5,
            body: Some(Body::WorkspaceHeldChanged(v1::WorkspaceHeldChanged {
                workspace_id: "directory:/home/a/src/shop".into(),
                held_paths,
                ahead_commits: 0,
                threshold_ms: 7_200_000,
                ..Default::default()
            })),
        };
        view.apply(&held(1, 12));
        let snap = snapshot_for_client(&view, 9, true);
        assert_eq!(snap.workspace_held.len(), 1);
        assert_eq!(
            (
                snap.workspace_held[0].workspace_id.as_str(),
                snap.workspace_held[0].held_paths
            ),
            ("laptop/directory:/home/a/src/shop", 12)
        );
        view.apply(&held(2, 0));
        assert!(snapshot_for_client(&view, 10, true)
            .workspace_held
            .is_empty());
    }

    /// t-2887: a kept legacy refresh goes only to a window that has not read past it and is like the window it was built for.
    #[test]
    fn a_kept_legacy_refresh_serves_only_windows_it_fits() {
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        assert!(hub.legacy_refresh(0, true, None).is_none());
        let refresh = |pos, owner, hub_local: Option<&str>| {
            Arc::new(crate::hub::LegacyRefresh {
                pos,
                owner,
                hub_local: hub_local.map(str::to_owned),
                ..Default::default()
            })
        };
        hub.keep_legacy_refresh(refresh(10, true, Some("n1")));
        let kept =
            |after, owner, hub_local| hub.legacy_refresh(after, owner, hub_local).map(|r| r.pos);
        assert_eq!(kept(10, true, Some("n1")), Some(10));
        assert_eq!(kept(3, true, Some("n1")), Some(10));
        assert_eq!(kept(11, true, Some("n1")), None, "the window read past it");
        assert_eq!(kept(3, false, Some("n1")), None, "a member's window");
        assert_eq!(kept(3, true, None), None, "another hub machine mark");
        // An older build never replaces a newer one; a newer one does.
        hub.keep_legacy_refresh(refresh(8, false, None));
        assert_eq!(kept(3, true, Some("n1")), Some(10));
        hub.keep_legacy_refresh(refresh(12, false, None));
        assert_eq!(kept(3, false, None), Some(12));
        assert_eq!(kept(3, true, Some("n1")), None);
    }

    /// t-2887: a legacy window that follows a kept refresh holds the same cards as one that built it from the view.
    #[test]
    fn following_a_kept_refresh_is_resetting_from_its_view() {
        let mut view = View::default();
        for (revision, (writer, task)) in (1..).zip([("a", "t-1"), ("a", "t-2"), ("b", "t-1")]) {
            view.checkouts.insert(
                writer.into(),
                (writer.into(), "p".into(), "/project".into()),
            );
            view.apply(&v1::Event {
                producer_id: writer.into(),
                seq: revision,
                body: Some(Body::LocalTaskBoardChanged(v1::LocalTaskBoardChanged {
                    project_id: "p".into(),
                    revision,
                    task: Some(Task::Upsert(v1::LocalTaskBoardRow {
                        task_id: task.into(),
                        title: task.into(),
                        ..Default::default()
                    })),
                    ..Default::default()
                })),
                ..Default::default()
            });
        }
        let refresh = legacy_refresh(&view, 9, true, None);
        let (snapshot, after) = fitted_window_snapshot(&view, 9, true, None, false, false);
        let sent = frame(STREAM_EVENTS, kinds::SNAPSHOT, snapshot.encode_to_vec())
            .encode(DEFAULT_MAX_PAYLOAD)
            .unwrap();
        assert_eq!(refresh.frame.as_deref(), Some(sent.as_slice()));
        assert_eq!(refresh.after, after);
        let mut built = LegacyTasks::default();
        built.reset_review(&view);
        let mut followed = LegacyTasks::default();
        followed.shown_card("c", "p", "gone");
        followed.shown_card("a", "p", "t-9");
        followed.follow(&refresh);
        assert_eq!(followed.review, built.review);
        assert_eq!(followed.review["a"]["p"].len(), 2);
    }

    /// t-5298: every window a kept refresh goes to sends the refresh's one encoding of its snapshot, not a copy of its own, and that
    /// encoding is the snapshot's frame.
    #[test]
    fn windows_sent_one_refresh_send_one_encoding_of_it() {
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let view = View::default();
        hub.keep_legacy_refresh(Arc::new(legacy_refresh(&view, 4, true, None)));
        let first = hub.legacy_refresh(0, true, None).unwrap();
        let second = hub.legacy_refresh(3, true, None).unwrap();
        assert!(Arc::ptr_eq(&first, &second));
        let a = legacy_snapshot_frame(&first).unwrap();
        let b = legacy_snapshot_frame(&second).unwrap();
        assert!(
            std::ptr::eq(a.as_ptr(), b.as_ptr()),
            "both windows send the refresh's own bytes"
        );
        assert_eq!(a, b);
        let mut decoder = agora_protocol::frame::Decoder::new(DEFAULT_MAX_PAYLOAD);
        decoder.push(a);
        let sent = decoder.next_frame().unwrap().unwrap();
        assert_eq!(decoder.buffered(), 0);
        assert_eq!(
            (sent.stream_id, sent.kind),
            (STREAM_EVENTS, kinds::SNAPSHOT)
        );
        let (snapshot, _) = fitted_window_snapshot(&view, 4, true, None, false, false);
        assert_eq!(sent.payload, snapshot.encode_to_vec());
    }

    /// t-2887: a window encodes the hub's shared event by reference, to the very bytes the derived encoder makes of a copy.
    #[test]
    fn a_positioned_event_encoded_by_reference_is_the_derived_encoding() {
        let events = [
            v1::Event::default(),
            v1::Event {
                producer_id: "writer".into(),
                seq: 7,
                at_ms: 1_700_000_000_000,
                body: Some(Body::LocalTaskBoardChanged(v1::LocalTaskBoardChanged {
                    project_id: "p".into(),
                    revision: 3,
                    task: Some(Task::Upsert(v1::LocalTaskBoardRow {
                        task_id: "t-1".into(),
                        title: "é".repeat(300),
                        ..Default::default()
                    })),
                    ..Default::default()
                })),
            },
        ];
        for event in &events {
            for pos in [0, 1, 127, 128, u64::MAX] {
                let derived = v1::PositionedEvent {
                    pos,
                    event: Some(event.clone()),
                }
                .encode_to_vec();
                assert_eq!(positioned_payload(pos, event), derived);
            }
        }
    }

    /// t-2887: a legacy window's shown cards, kept in place across a refresh, still say which removal it must refresh for.
    #[test]
    fn legacy_cards_are_followed_across_events_and_a_refresh() {
        let board_event =
            |writer: &str, revision, state: v1::LocalTaskBoardState, task| v1::Event {
                producer_id: writer.into(),
                seq: revision,
                body: Some(Body::LocalTaskBoardChanged(v1::LocalTaskBoardChanged {
                    team_only: false,
                    project_id: "p".into(),
                    revision,
                    state: state as i32,
                    task,
                })),
                ..Default::default()
            };
        let upsert = |task: &str| {
            Some(Task::Upsert(v1::LocalTaskBoardRow {
                task_id: task.into(),
                title: task.into(),
                ..Default::default()
            }))
        };
        let remove = |task: &str| Some(Task::RemoveTaskId(task.into()));
        let open = v1::LocalTaskBoardState::Unspecified;
        let view_of = |cards: &[(&str, &str)]| {
            let mut view = View::default();
            for (revision, (writer, task)) in (1..).zip(cards) {
                view.checkouts.insert(
                    (*writer).into(),
                    ((*writer).into(), "p".into(), "/project".into()),
                );
                view.apply(&board_event(writer, revision, open, upsert(task)));
            }
            view
        };

        let mut legacy = LegacyTasks::default();
        legacy.reset_review(&view_of(&[("a", "t-1"), ("a", "t-2"), ("b", "t-1")]));
        assert!(legacy.observe(&board_event("a", 9, open, remove("t-1"))));
        assert!(!legacy.observe(&board_event("a", 10, open, remove("t-1"))));
        assert!(!legacy.observe(&board_event("c", 1, open, remove("t-1"))));
        assert!(!legacy.observe(&board_event("a", 11, open, upsert("t-3"))));
        assert!(!legacy.observe(&board_event("a", 12, open, upsert("t-3"))));
        assert!(legacy.observe(&board_event("a", 13, open, remove("t-3"))));
        let promoted = v1::LocalTaskBoardState::Promoted;
        assert!(legacy.observe(&board_event("b", 9, promoted, None)));
        assert!(!legacy.observe(&board_event("b", 10, promoted, None)));

        // A refresh drops the cards the view no longer holds and adds the ones it holds again.
        legacy.reset_review(&view_of(&[("a", "t-1"), ("b", "t-2")]));
        assert!(!legacy.observe(&board_event("a", 14, open, remove("t-2"))));
        assert!(legacy.observe(&board_event("a", 15, open, remove("t-1"))));
        assert!(legacy.observe(&board_event("b", 11, open, remove("t-2"))));
        assert!(legacy
            .review
            .values()
            .flat_map(BTreeMap::values)
            .all(BTreeSet::is_empty));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod standby_snapshot_tests {
    use super::*;
    use v1::event::Body;

    fn grant(node: &str, allowed: bool, serial: u64) -> v1::StandbyGrant {
        v1::StandbyGrant {
            group_id: "0123456789abcdef0123456789abcdef".into(),
            node_id: node.into(),
            allowed,
            serial,
            issued_at_ms: 1,
            signer_device_id: "browser-1".into(),
            signature: vec![1; 64],
        }
    }

    fn event(producer: &str, g: v1::StandbyGrant) -> v1::Event {
        v1::Event {
            producer_id: producer.into(),
            seq: 1,
            at_ms: 1,
            body: Some(Body::StandbyGrantChanged(v1::StandbyGrantChanged {
                grant: Some(g),
            })),
        }
    }

    /// ADR-0086 Amendment B (t-947): the view keeps each machine's newest grant from the hub's events only (a node cannot claim one), and
    /// only the owner's snapshot carries it.
    #[test]
    fn the_standby_grant_is_the_hubs_and_the_owners_to_see() {
        let mut view = View::default();
        view.apply(&v1::Event {
            producer_id: "laptop".into(),
            seq: 1,
            at_ms: 1,
            body: Some(Body::NodeOnline(v1::NodeOnline {
                node_id: "laptop".into(),
                ..Default::default()
            })),
        });
        assert!(view.nodes.contains_key("laptop"));
        view.apply(&event("laptop", grant("laptop", true, 1)));
        assert!(
            view.standby_grants.is_empty(),
            "a node's own claim is ignored"
        );
        view.apply(&event(crate::ca::RESERVED_HUB_ID, grant("laptop", true, 1)));
        view.apply(&event(
            crate::ca::RESERVED_HUB_ID,
            grant("laptop", false, 2),
        ));
        assert_eq!(
            view.standby_grants.get("laptop").map(|k| &k.grant),
            Some(&grant("laptop", false, 2))
        );
        let shown = |owner: bool| {
            snapshot_for_client(&view, 0, owner)
                .nodes
                .into_iter()
                .find(|n| n.node_id == "laptop")
                .unwrap()
                .standby_grant
        };
        assert_eq!(shown(true), Some(grant("laptop", false, 2)));
        assert_eq!(shown(false), None);
    }

    /// ADR-0032: why a machine's SSH tunnel is down: once for one reason however often it fails, only for a machine of that id, gone when
    /// it is up, when the machine connects or when the tunnel is no longer held; in the owner's full snapshot and events only.
    #[test]
    fn why_a_tunnel_is_down_is_said_once_and_to_the_owner_only() {
        use crate::ssh::Cause;
        let hub = Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap();
        let link = |up: bool, generation: u64| {
            Body::NodeLink(v1::NodeLink {
                node_id: "vps".into(),
                up,
                generation,
                ..Default::default()
            })
        };
        let online = Body::NodeOnline(v1::NodeOnline {
            node_id: "vps".into(),
            ..Default::default()
        });
        hub.emit_for_test(online, 1).unwrap();
        hub.emit_for_test(link(true, 1), 1).unwrap();
        hub.emit_for_test(link(false, 1), 2).unwrap();
        let shown = |owner: bool| {
            let nodes = snapshot_for_client(&hub.view().0, 0, owner).nodes;
            let n = nodes.into_iter().find(|n| n.node_id == "vps").unwrap();
            n.ssh_tunnel.map(|t| (t.reason, t.port, t.retry_at_ms))
        };
        let say = |down| hub.record_ssh_tunnel("vps", down, 5).unwrap();
        assert!(!say(None), "nothing to take back");
        assert!(say(Some((Cause::PortHeld, 17443, 100))));
        assert!(!say(Some((Cause::PortHeld, 17443, 200))), "the same again");
        assert_eq!(shown(true), Some(("port_held".into(), 17443, 100)));
        assert_eq!(shown(false), None, "a member");
        let view = hub.view().0.clone();
        let cut = crate::scope::Scope::from_view(["vps/p".into()].into(), &view).filter_view(&view);
        let scoped = snapshot_for_client(&cut, 0, true).nodes;
        assert!(
            scoped.iter().all(|n| n.ssh_tunnel.is_none()),
            "a scoped window"
        );
        assert!(say(Some((Cause::Unreachable, 17443, 300))));
        assert_eq!(shown(true), Some(("unreachable".into(), 0, 300)));
        assert!(say(None), "up");
        assert_eq!(shown(true), None);
        // The machine came another way: the reason is over, and said again when it is gone and the tunnel fails once more.
        assert!(say(Some((Cause::HostKey, 17443, 400))));
        hub.emit_for_test(link(true, 2), 6).unwrap();
        assert_eq!(shown(true), None);
        assert!(say(Some((Cause::HostKey, 17443, 500))));
        hub.settle_ssh_tunnels(&["vps"], 7).unwrap();
        assert!(shown(true).is_some(), "still held");
        hub.settle_ssh_tunnels(&["other"], 7).unwrap();
        assert_eq!(shown(true), None);
        let other = Some((Cause::Other, 17443, 0));
        assert!(
            !hub.record_ssh_tunnel("a-name", other, 8).unwrap(),
            "no such machine"
        );
        let said = v1::Event {
            body: Some(Body::SshTunnelChanged(Default::default())),
            ..Default::default()
        };
        assert!(crate::server::commands::owner_window_only(&said));
    }

    /// t-13685: a machine's word that it could take over is shown while its standby grant holds: never one without a grant, and gone at
    /// once with a withdrawal, on the same link.
    #[test]
    fn a_standbys_readiness_is_shown_only_while_its_grant_holds() {
        use crate::replica::tests::{enrol, grant as sign, hub_with_standby, Scratch};
        let dir = Scratch::new("ready-grant");
        let (hub, owner) = hub_with_standby(&dir.0);
        enrol(hub.store(), "stranger", "s-2", 1);
        let shown = |node: &str| {
            let mut view = hub.view().0.clone();
            for id in ["laptop", "stranger"] {
                for (seq, body) in [
                    Body::NodeOnline(v1::NodeOnline {
                        node_id: id.into(),
                        ..Default::default()
                    }),
                    Body::StandbyReadyChanged(v1::StandbyReadyChanged {
                        state: v1::StandbyReady::Yes.into(),
                        reason: String::new(),
                        checked_at_ms: 9,
                    }),
                ]
                .into_iter()
                .enumerate()
                {
                    view.apply(&v1::Event {
                        producer_id: id.into(),
                        seq: seq as u64 + 1,
                        at_ms: 1,
                        body: Some(body),
                    });
                }
            }
            assert!(view.nodes[node].standby_ready.is_some(), "kept as said");
            let nodes =
                snapshot_for_client(&with_live_facts(view, &hub, true, None), 0, true).nodes;
            let n = nodes.into_iter().find(|n| n.node_id == node).unwrap();
            n.standby_ready.map(|s| s.state())
        };
        assert_eq!(shown("laptop"), Some(v1::StandbyReady::Yes));
        assert_eq!(shown("stranger"), None);
        sign(&hub, &owner, "laptop", false, 20);
        assert_eq!(shown("laptop"), None);
    }

    /// ADR-0157 Amendment A: the folders a machine could not open are in the owner's full snapshot only, within their caps, and each
    /// start replaces them: a start that names none clears them.
    #[test]
    fn missing_project_folders_are_in_the_owners_full_snapshot_only() {
        let start = |seq: u64, folders: Vec<String>| v1::Event {
            producer_id: "laptop".into(),
            seq,
            at_ms: seq,
            body: Some(Body::NodeOnline(v1::NodeOnline {
                node_id: "laptop".into(),
                missing_projects: folders,
                ..Default::default()
            })),
        };
        let mut view = View::default();
        let mut given: Vec<String> = vec!["/home/eda/gone".into(), "x".repeat(5000)];
        given.extend((0..70).map(|i| format!("/p/{i}")));
        view.apply(&start(1, given.clone()));
        view.apply(&v1::Event {
            producer_id: "laptop".into(),
            seq: 2,
            at_ms: 2,
            body: Some(Body::CheckoutDiscovered(v1::CheckoutDiscovered {
                checkout_id: "c1".into(),
                node_id: "laptop".into(),
                project_id: "p".into(),
                path: "/home/eda/p".into(),
            })),
        });
        let folders = |snapshot: v1::Snapshot| {
            snapshot
                .nodes
                .into_iter()
                .find(|n| n.node_id == "laptop")
                .unwrap()
                .missing_projects
        };
        let kept = folders(snapshot_for_client(&view, 0, true));
        assert_eq!(kept, agora_protocol::missing_projects_kept(&given));
        assert_eq!(kept.first().map(String::as_str), Some("/home/eda/gone"));
        assert_eq!(kept.len(), agora_protocol::MAX_MISSING_PROJECTS - 1);
        assert!(
            folders(snapshot_for_client(&view, 0, false)).is_empty(),
            "a member or viewer"
        );
        // A scoped window (an owner's device limited to some projects too) gets its cut with `owner` set, and no folders.
        let scoped =
            crate::scope::Scope::from_view(["laptop/p".into()].into(), &view).filter_view(&view);
        assert!(
            folders(snapshot_for_client(&scoped, 0, true)).is_empty(),
            "a scoped window"
        );

        view.apply(&start(3, Vec::new()));
        assert!(
            folders(snapshot_for_client(&view, 0, true)).is_empty(),
            "the next start replaces them"
        );
    }

    /// ADR-0151 Amendment A (t-6046): the root step left on a machine is in the owner's full snapshot only, only as the pattern keeps
    /// it (agent-224's review: never free text), and each start replaces it: the start that runs the new build says none.
    #[test]
    fn a_root_step_is_in_the_owners_full_snapshot_only_and_only_as_kept() {
        const COMMAND: &str =
            "sudo install -o root -g root -m 0755 /home/eda/.local/bin/agora /usr/libexec/agora-step/agora";
        let start = |seq: u64, build: &str, command: &str| v1::Event {
            producer_id: "laptop".into(),
            seq,
            at_ms: seq,
            body: Some(Body::NodeOnline(v1::NodeOnline {
                node_id: "laptop".into(),
                build: "0.3.65".into(),
                root_step_build: build.into(),
                root_step_command: command.into(),
                ..Default::default()
            })),
        };
        let mut view = View::default();
        view.apply(&start(1, "0.3.66", COMMAND));
        view.apply(&v1::Event {
            producer_id: "laptop".into(),
            seq: 2,
            at_ms: 2,
            body: Some(Body::CheckoutDiscovered(v1::CheckoutDiscovered {
                checkout_id: "c1".into(),
                node_id: "laptop".into(),
                project_id: "p".into(),
                path: "/home/eda/p".into(),
            })),
        });
        let step = |view: &View, owner: bool| {
            let n = snapshot_for_client(view, 0, owner)
                .nodes
                .into_iter()
                .find(|n| n.node_id == "laptop")
                .unwrap();
            (n.root_step_build, n.root_step_command)
        };
        let none = (String::new(), String::new());
        assert_eq!(step(&view, true), ("0.3.66".into(), COMMAND.into()));
        assert_eq!(step(&view, false), none, "a member or viewer");
        let scoped =
            crate::scope::Scope::from_view(["laptop/p".into()].into(), &view).filter_view(&view);
        assert_eq!(step(&scoped, true), none, "a scoped window");

        view.apply(&start(3, "0.3.66", &format!("{COMMAND}; rm -rf ~")));
        assert_eq!(step(&view, true), none, "not kept, never shown");
        view.apply(&start(4, "0.3.66", COMMAND));
        view.apply(&start(5, "", ""));
        assert_eq!(step(&view, true), none, "the next start replaces it");
    }

    /// ADR-0151 (t-10724): a machine's word on its agents' namespaces is in every snapshot that shows the machine, and its fix in the
    /// owner's full snapshot only; both only as kept, replaced at each start.
    #[test]
    fn the_namespaces_word_is_in_every_snapshot_and_its_fix_in_the_owners_full_one_only() {
        const FIX: &str =
            "sudo /usr/libexec/agora-step/agora confinement enable-namespaces /usr/libexec/agora-step/agora";
        let start = |seq: u64, code: &str, fix: &str| v1::Event {
            producer_id: "laptop".into(),
            seq,
            at_ms: seq,
            body: Some(Body::NodeOnline(v1::NodeOnline {
                node_id: "laptop".into(),
                agent_namespaces: code.into(),
                agent_namespaces_fix: fix.into(),
                ..Default::default()
            })),
        };
        let mut view = View::default();
        view.apply(&start(1, "userns_restricted", FIX));
        view.apply(&v1::Event {
            producer_id: "laptop".into(),
            seq: 2,
            at_ms: 2,
            body: Some(Body::CheckoutDiscovered(v1::CheckoutDiscovered {
                checkout_id: "c1".into(),
                node_id: "laptop".into(),
                project_id: "p".into(),
                path: "/home/eda/p".into(),
            })),
        });
        let word = |view: &View, owner: bool| {
            let n = snapshot_for_client(view, 0, owner)
                .nodes
                .into_iter()
                .find(|n| n.node_id == "laptop")
                .unwrap();
            (n.agent_namespaces, n.agent_namespaces_fix)
        };
        let s = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(word(&view, true), s("userns_restricted", FIX));
        assert_eq!(
            word(&view, false),
            s("userns_restricted", ""),
            "a member or viewer"
        );
        let scoped =
            crate::scope::Scope::from_view(["laptop/p".into()].into(), &view).filter_view(&view);
        assert_eq!(
            word(&scoped, true),
            s("userns_restricted", ""),
            "a scoped window"
        );
        view.apply(&start(3, "userns_restricted", &format!("{FIX}; rm -rf ~")));
        assert_eq!(
            word(&view, true),
            s("userns_restricted", ""),
            "not kept, never shown"
        );
        view.apply(&start(4, "on", ""));
        assert_eq!(word(&view, true), s("on", ""), "the next start replaces it");
        view.apply(&start(5, "", ""));
        assert_eq!(word(&view, true), s("", ""), "an older node says nothing");
    }

    /// t-10728, ADR-0083 Amendment B: what confinement really closes on a machine is in every snapshot that shows the machine; only the
    /// words this hub knows, replaced at each start.
    #[test]
    fn what_confinement_closes_on_a_machine_is_in_every_snapshot_and_only_in_known_words() {
        let start = |seq: u64, sockets: &str, offline: &str| v1::Event {
            producer_id: "laptop".into(),
            seq,
            at_ms: seq,
            body: Some(Body::NodeOnline(v1::NodeOnline {
                node_id: "laptop".into(),
                confinement_sockets: sockets.into(),
                confinement_offline: offline.into(),
                ..Default::default()
            })),
        };
        let mut view = View::default();
        view.apply(&start(1, "abstract_only", "no_ip"));
        view.apply(&v1::Event {
            producer_id: "laptop".into(),
            seq: 2,
            at_ms: 2,
            body: Some(Body::CheckoutDiscovered(v1::CheckoutDiscovered {
                checkout_id: "c1".into(),
                node_id: "laptop".into(),
                project_id: "p".into(),
                path: "/home/eda/p".into(),
            })),
        });
        let words = |view: &View, owner: bool| {
            let n = snapshot_for_client(view, 0, owner)
                .nodes
                .into_iter()
                .find(|n| n.node_id == "laptop")
                .unwrap();
            (n.confinement_sockets, n.confinement_offline)
        };
        let s = |a: &str, b: &str| (a.to_string(), b.to_string());
        let both = s("abstract_only", "no_ip");
        assert_eq!(words(&view, true), both);
        assert_eq!(words(&view, false), both, "a member or viewer");
        let scoped =
            crate::scope::Scope::from_view(["laptop/p".into()].into(), &view).filter_view(&view);
        assert_eq!(words(&scoped, true), both, "a scoped window");
        view.apply(&start(3, "mostly", "no_ip"));
        assert_eq!(words(&view, true), s("", "no_ip"), "a word from later");
        view.apply(&start(4, "full", "abstract_only"));
        assert_eq!(words(&view, true), s("full", ""), "the other field's word");
        view.apply(&start(5, "", ""));
        assert_eq!(words(&view, true), s("", ""), "an older node says nothing");
    }

    /// ADR-0086 step 4 (t-947 4d-4): how a standby machine follows, and since when, is in the owner's snapshot only; one recorded as
    /// following that the hub serves no conversation now (a restarted hub) is shown not connected, never a stale "up to date".
    #[test]
    fn how_the_standby_follows_is_the_owners_to_see_and_never_stale() {
        let hub =
            crate::hub::Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap();
        let mut view = View::default();
        view.apply(&v1::Event {
            producer_id: "laptop".into(),
            seq: 1,
            at_ms: 1,
            body: Some(Body::NodeOnline(v1::NodeOnline {
                node_id: "laptop".into(),
                ..Default::default()
            })),
        });
        view.apply(&v1::Event {
            producer_id: crate::ca::RESERVED_HUB_ID.into(),
            seq: 1,
            at_ms: 700,
            body: Some(Body::StandbyFollowingChanged(v1::StandbyFollowingChanged {
                node_id: "laptop".into(),
                state: v1::StandbyFollowing::UpToDate as i32,
            })),
        });
        let shown = |view: &View, owner: bool| {
            let n = snapshot_for_client(view, 0, owner)
                .nodes
                .into_iter()
                .find(|n| n.node_id == "laptop")
                .unwrap();
            (n.standby_following(), n.standby_following_since_ms)
        };
        assert_eq!(shown(&view, true), (v1::StandbyFollowing::UpToDate, 700));
        assert_eq!(shown(&view, false), (v1::StandbyFollowing::Unspecified, 0));
        // Attached now: as recorded.
        hub.replication().hold_for_test(
            "laptop",
            Some(crate::server::replica::Held { pos: 0, flushed: 0 }),
        );
        let live = with_live_standbys(view.clone(), &hub);
        assert_eq!(shown(&live, true), (v1::StandbyFollowing::UpToDate, 700));
        // No conversation now: not connected, since not known.
        hub.replication().hold_for_test("laptop", None);
        let live = with_live_standbys(view, &hub);
        assert_eq!(shown(&live, true), (v1::StandbyFollowing::NotConnected, 0));
    }

    /// t-6183 (M7.3): when a machine's newest certificate ends is read from the hub's own device rows as each snapshot is sent, and
    /// every window that sees the machine gets it, a member's scoped one included; a machine with no unrevoked certificate says 0.
    #[test]
    fn a_snapshot_says_when_each_machines_certificate_ends_from_the_hubs_own_rows() {
        let hub =
            crate::hub::Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap();
        let ca = crate::ca::Ca::generate("ca").unwrap();
        let mut view = View::default();
        for (seq, node) in [(1, "laptop"), (2, "vps")] {
            view.apply(&v1::Event {
                producer_id: node.into(),
                seq,
                at_ms: seq,
                body: Some(Body::NodeOnline(v1::NodeOnline {
                    node_id: node.into(),
                    ..Default::default()
                })),
            });
        }
        view.apply(&v1::Event {
            producer_id: "laptop".into(),
            seq: 3,
            at_ms: 3,
            body: Some(Body::CheckoutDiscovered(v1::CheckoutDiscovered {
                checkout_id: "c1".into(),
                node_id: "laptop".into(),
                project_id: "p".into(),
                path: "/p".into(),
            })),
        });
        let mut e = crate::enroll::Enrollment::new(hub.store());
        let code = e.create_code(1000).unwrap();
        let (_, csr) = crate::ca::new_device_request().unwrap();
        e.redeem(&ca, &code, "laptop", &csr, 5000).unwrap();
        let end = |view: &View, owner: bool| {
            snapshot_for_client(view, 0, owner)
                .nodes
                .into_iter()
                .map(|n| (n.node_id, n.cert_ends_at_ms))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            end(&view, true),
            [("laptop".into(), 0), ("vps".into(), 0)],
            "no event says it"
        );
        let live = with_live_facts(view.clone(), &hub, true, None);
        let laptop = 5000 + crate::ca::DEVICE_CERT_MS;
        assert_eq!(
            end(&live, true),
            [("laptop".into(), laptop), ("vps".into(), 0)]
        );
        assert_eq!(
            end(&live, false),
            [("laptop".into(), laptop), ("vps".into(), 0)],
            "a member's"
        );
        let scoped =
            crate::scope::Scope::from_view(["laptop/p".into()].into(), &live).filter_view(&live);
        assert_eq!(
            end(&scoped, true),
            [("laptop".into(), laptop)],
            "a scoped window's"
        );
        e.revoke("laptop", 6000).unwrap();
        assert_eq!(
            end(&with_live_facts(view, &hub, true, None), true)[0],
            ("laptop".into(), 0),
            "revoked"
        );
    }

    /// t-11594: the browsers of an agent in a snapshot go where their events go: to an owner, and to the person who started the agent;
    /// a view that several of a hub's other windows share has none.
    #[test]
    fn a_snapshots_browsers_are_an_owners_and_the_starters() {
        use crate::store::SqliteStore;
        use v1::event::Body;
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let users = "INSERT INTO users (id, name, role, created_ms) VALUES ('eda', 'Eda', 'member', 1), ('ali', 'Ali', 'member', 1)";
        hub.store().lock().unwrap().execute(users, []).unwrap();
        hub.note_starter("n1", "a", &hub.starter("eda").unwrap());
        let mut view = View::default();
        let says = [
            Body::AgentStarted(v1::AgentStarted {
                agent_id: "a".into(),
                node_id: "n1".into(),
                ..Default::default()
            }),
            Body::BrowserSeen(v1::BrowserSeen {
                agent_id: "a".into(),
                browser_id: "b-1".into(),
                ..Default::default()
            }),
        ];
        for (seq, body) in (1..).zip(says) {
            let event = v1::Event {
                producer_id: "n1".into(),
                seq,
                at_ms: seq,
                body: Some(body),
            };
            view.apply_at(seq, &event);
        }
        let ids = |owner: bool, user: Option<&str>| {
            let live = with_live_facts(view.clone(), &hub, owner, user);
            let agent = snapshot_for_client(&live, 9, owner).agents.remove(0);
            let ids = agent.browsers.iter().map(|b| b.browser_id.clone());
            ids.collect::<Vec<_>>()
        };
        assert_eq!(ids(true, Some("owner")), ["b-1"]);
        assert_eq!(ids(false, Some("eda")), ["b-1"]);
        assert!(ids(false, Some("ali")).is_empty());
        assert!(ids(false, None).is_empty(), "a shared view");
    }
}

/// ADR-0049 Amendment B addendum (t-945): a task left out of a scoped window's snapshot (too big to go inline) follows it as a
/// synthesized `TaskChanged` that carries the cut's hidden owner as `owner_redacted`, never the owner.
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod scoped_board_overflow_tests {
    use super::*;

    #[test]
    fn a_task_that_overflows_a_scoped_snapshot_keeps_its_hidden_owner_hidden() {
        let mut view = View::default();
        for (id, owner) in [("t-1", "beta/b"), ("t-2", "alpha/a")] {
            view.apply(&v1::Event {
                producer_id: crate::ca::RESERVED_HUB_ID.into(),
                seq: 1,
                at_ms: 1,
                body: Some(v1::event::Body::TaskChanged(v1::TaskChanged {
                    task_id: id.into(),
                    project_id: "p".into(),
                    title: "x".repeat(MAX_INLINE_ITEM),
                    claimed_by_agent_id: owner.into(),
                    done: false,
                    owner_redacted: false,
                    flow_run: None,
                    reviews: (id == "t-2").then(|| "t-1".to_string()),
                })),
            });
        }
        let cut = crate::scope::Scope::from_view(["alpha/p".into()].into(), &view)
            .with_shared_boards()
            .filter_view(&view);
        let (snapshot, overflow) = fitted_window_snapshot(&cut, 9, true, None, true, false);
        assert!(snapshot.tasks.is_empty(), "both are over the inline bound");
        assert!(overflow
            .iter()
            .any(|e| matches!(&e.body, Some(v1::event::Body::TaskChanged(c))
            if c.task_id == "t-2" && c.reviews.as_deref() == Some("t-1"))));
        let changed: Vec<(String, String, bool)> = overflow
            .iter()
            .filter_map(|e| match &e.body {
                Some(v1::event::Body::TaskChanged(c)) => Some((
                    c.task_id.clone(),
                    c.claimed_by_agent_id.clone(),
                    c.owner_redacted,
                )),
                _ => None,
            })
            .collect();
        assert_eq!(
            changed,
            [
                ("t-1".to_string(), String::new(), true),
                ("t-2".to_string(), "alpha/a".to_string(), false)
            ]
        );
    }
}

/// ADR-0039 Amendment E: a window offers the recovery buttons only with `board.recover.v1`, which the owner of the whole hub alone is
/// offered.
#[cfg(test)]
mod board_recover_capability_tests {
    use super::*;
    use crate::users::{Access, Role};

    /// ADR-0039 Amendment F (t-6750): the notice's word goes to every window, and no node or window needs more than that for it.
    #[test]
    fn every_window_is_offered_the_board_notice() {
        let access = |role, projects: Option<std::collections::BTreeSet<String>>| Access {
            role,
            user: "u".into(),
            projects,
            session: String::new(),
            session_key: None,
        };
        for who in [
            access(Role::Owner, None),
            access(Role::Owner, Some(["a/p".to_string()].into())),
            access(Role::Member, Some(["a/p".to_string()].into())),
            access(Role::Viewer, Some(["a/p".to_string()].into())),
        ] {
            assert!(client_welcome(&who, 0)
                .capabilities
                .iter()
                .any(|c| c == agora_protocol::handshake::BOARD_RECOVER_NOTICE_V1));
        }
    }

    #[test]
    fn the_owner_window_alone_is_offered_board_recovery() {
        let owner = Access {
            role: Role::Owner,
            user: "owner".into(),
            projects: None,
            session: String::new(),
            session_key: None,
        };
        // ADR-0156 slice 1 (t-2809): the quota settings and groups too; slice 3 (t-3205 S9, S8b): handing a task on, and on the
        // shared board. ADR-0155 slice 2 (t-2128): the leader's permission on the shared board, and (t-3205 S11c) `move_on_quota` in it.
        for cap in [
            agora_protocol::handshake::BOARD_RECOVER_V1,
            agora_protocol::handshake::QUOTA_SHARE_V1,
            agora_protocol::handshake::TASK_TRANSFER_V1,
            agora_protocol::handshake::TASK_TRANSFER_SHARED_V1,
            agora_protocol::handshake::TEAM_LEADER_GIVE_V1,
            agora_protocol::handshake::TEAM_MOVE_ON_QUOTA_V1,
            // ADR-0192 (t-10593): the owner's message to every agent.
            agora_protocol::handshake::MESH_BROADCAST_V1,
        ] {
            let offered = |access: &Access| {
                client_welcome(access, 0)
                    .capabilities
                    .iter()
                    .any(|c| c == cap)
            };
            assert!(offered(&owner), "{cap}");
            for role in [Role::Member, Role::Viewer] {
                assert!(
                    !offered(&Access {
                        role,
                        ..owner.clone()
                    }),
                    "{cap}"
                );
            }
            assert!(
                !offered(&Access {
                    projects: Some(Default::default()),
                    ..owner.clone()
                }),
                "{cap}"
            );
        }
    }

    /// t-3741: the owner and members are offered Team chat's composer, an owner's device limited to projects too; a viewer is not.
    #[test]
    fn a_viewer_alone_is_not_offered_team_chat_posts() {
        let offered = |role: Role, projects: Option<std::collections::BTreeSet<String>>| {
            client_welcome(
                &Access {
                    role,
                    user: "u".into(),
                    projects,
                    session: String::new(),
                    session_key: None,
                },
                0,
            )
            .capabilities
            .iter()
            .any(|c| c == agora_protocol::handshake::TEAM_CHAT_POST_V1)
        };
        assert!(offered(Role::Owner, None));
        assert!(offered(Role::Owner, Some(Default::default())));
        assert!(offered(Role::Member, Some(Default::default())));
        assert!(!offered(Role::Viewer, Some(Default::default())));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod repaint_gate_tests {
    use super::{RepaintGate, REPAINT_GAP, REPAINT_STREAMS};
    use crate::router::{Router, ToNode};
    use std::time::{Duration, Instant};

    /// t-4606 step 3 review: a window sending kind 5 in a loop costs the router one scan and the node one request per stream per
    /// `REPAINT_GAP`, however many frames it sends.
    #[test]
    fn a_thousand_repaints_on_one_stream_are_one_scan_and_one_request() {
        let r = Router::new();
        let word = agora_protocol::handshake::TERMINAL_REPAINT_V1;
        let (_reg, mut node_rx) = r.register_with_capabilities("n", vec![word.into()]);
        let (client, _frames) = r.client();
        r.open_relay("n", &client, 3, Some("t1"));
        let mut gate = RepaintGate::default();
        let now = Instant::now();
        let mut passed = 0;
        for _ in 0..1000 {
            if gate.allow(3, now) {
                passed += 1;
                client.repaint(3);
            }
        }
        assert_eq!(passed, 1, "one scan of the relays");
        let mut sent = 0;
        while let Ok(m) = node_rx.try_recv() {
            assert!(matches!(m, ToNode::Repaint { .. }));
            sent += 1;
        }
        assert_eq!(sent, 1, "one request to the node");
        // After the gap the window may ask again.
        assert!(gate.allow(3, now + REPAINT_GAP));
    }

    /// The gate's memory stays small: a window asking on many streams at once has the ones past `REPAINT_STREAMS` dropped until the
    /// gap has passed, and a closed stream is forgotten.
    #[test]
    fn the_gate_remembers_a_bounded_number_of_streams() {
        let mut gate = RepaintGate::default();
        let now = Instant::now();
        let streams = u32::try_from(REPAINT_STREAMS).unwrap();
        for s in 0..streams {
            assert!(gate.allow(100 + s, now));
        }
        assert!(!gate.allow(5000, now), "too many at once");
        gate.forget(100);
        assert!(gate.allow(5000, now), "a closed stream made room");
        let later = now + REPAINT_GAP + Duration::from_millis(1);
        assert!(gate.allow(6000, later), "the old ones expired");
        assert!(gate.0.len() <= 2, "{}", gate.0.len());
    }

    #[test]
    fn fit_core_caps_team_and_flows_within_default_max_payload_f2781() {
        use super::{fit_core, DEFAULT_MAX_PAYLOAD};
        use agora_protocol::v1;
        use prost::Message;
        let mut s = v1::Snapshot {
            pos: 1,
            agents: (0..320)
                .map(|i| v1::AgentSnapshot {
                    agent_id: format!("a-{i}"),
                    kind: "x".repeat(4000),
                    ..Default::default()
                })
                .collect(),
            flows: vec![v1::FlowInForce {
                local_board_node_id: String::new(),
                change: Some(v1::FlowChanged {
                    project_id: "p1".into(),
                    flow_sha256: vec![1u8; 32],
                    name: "y".repeat(20_000),
                    state: v1::FlowState::Enabled as i32,
                    ..Default::default()
                }),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(s.encoded_len() > DEFAULT_MAX_PAYLOAD);
        fit_core(&mut s);
        assert!(
            s.encoded_len() <= DEFAULT_MAX_PAYLOAD,
            "encoded_len {} exceeded DEFAULT_MAX_PAYLOAD",
            s.encoded_len()
        );
    }
}
