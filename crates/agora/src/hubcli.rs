//! `agora hub run|code` and `agora node enroll`: the commands that connect machines to a hub. The hub keeps its state in
//! `<hub dir>` (default `$AGORA_HOME/hub`, a folder only the user can enter): the database, its certificate authority (key
//! readable only by the user) and the client token. A node keeps what enrollment gave it in `<AGORA_HOME>/link`.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use agora_hub::ca::{new_device_request, Ca};
use agora_hub::enroll::{Enrollment, Lockout};
use agora_hub::hub::Hub;
use agora_hub::server::{self, ClientAuth, ServerState};
use agora_hub::signin::{HubSessions, SignIn};
use agora_hub::store::SqliteStore;
use agora_hub::tls;
use agora_i18n::key;
use agora_node::uplink_client::{enroll, HubLink, LinkError, SILENCE_DEADLINE};
use agora_protocol::handshake::Support;

use crate::{home, Opts, Say};

pub(crate) const DEFAULT_LISTEN: &str = "127.0.0.1:7443";
/// Exit code when the hub could not bind its listen address after retrying (`t-19412`).
pub(crate) const EXIT_ADDR_IN_USE: u8 = 74;
/// Base waits (ms) between retries on `AddrInUse`; each process adds `pid % 50` ms so two
/// refused hubs do not wake together. Worst-case sum is 447 ms (far under `refusal_ms = 10_000`).
const BIND_RETRY_WAITS_MS: [u64; 3] = [50, 100, 150];

/// Uneven retry waits (ms) for this process id.
fn bind_retry_waits(pid: u32) -> [u64; 3] {
    let jitter = u64::from(pid % 50);
    BIND_RETRY_WAITS_MS.map(|base| base + jitter)
}

/// Binds the hub listener, retrying briefly on `AddrInUse` for a port held only for a moment (`t-19412`).
async fn bind_listener(address: &str) -> std::io::Result<tokio::net::TcpListener> {
    let waits = bind_retry_waits(std::process::id());
    let mut attempt = 0;
    loop {
        match tokio::net::TcpListener::bind(address).await {
            Ok(listener) => return Ok(listener),
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
                let Some(&wait_ms) = waits.get(attempt) else {
                    return Err(e);
                };
                attempt += 1;
                tokio::time::sleep(std::time::Duration::from_millis(wait_ms)).await;
            }
            Err(e) => return Err(e),
        }
    }
}

/// What a node offers that this hub does not agree on yet, so it refuses every command that needs it. Each one names the step that
/// takes it out of here and adds it to `HUB_CAPABILITIES`. ADR-0170's `agent.start_grant.v1` left with t-5861 step 3 (the
/// hub's relay); earlier, ADR-0100 Amendment A's `terminal.repaint.v1` with its hub step (t-4606 step 3), t-3741's
/// `team_chat.post.v1` with its hub step, ADR-0041 Amendment C's `node.typing.v1` with its hub step (t-3922 step 3), ADR-0161's
/// `agent.activity.v1` with its hub step, ADR-0197's `agent.resources.v1` with its hub step (t-11275).
#[cfg(test)]
const NOT_YET_ON_THE_HUB: &[&str] = &[];

/// Named by the protocol ahead of its writer, and offered by neither side yet: ADR-0086 Amendment E's `hub.auto_takeover.v1` (t-3558
/// S3; it leaves with S6, the candidate).
/// Earlier ones left: ADR-0163 Amendment B's `board.finish.signed.v1` with its node step (a node that writes a board of its own offers
/// it; the hub agrees on it from its hub step), ADR-0169 Amendment B's `flow.person_message.v1` with its hub step (t-6526; a node offers it from its node step),
/// ADR-0125 Amendment C's `task.review.set.v1` with its hub step (t-6479), ADR-0169 Amendment A's `flow.shared.v1` with t-6269 S3d-4c (a node offers it under its policy `flow`), ADR-0175's `mesh.reach.v1` with its hub step (t-6332 slice C; a node offers it with its node step), its
/// `mesh.notice.v1` with B3 (t-6332, both sides offer it), ADR-0019 Amendment D's `hub.restart.plain.v1` with its hub step (t-6297 D2, offered under `agora supervise hub`),
/// its `node.restart.v1` with its node step (t-6297, a node offers it under its supervisor and
/// policy, with the hub's relay), ADR-0073 Amendment A's `node.rename.v1` with its hub step (t-6196), ADR-0172's `github.gh_read.v1` with its
/// node step (t-6009, a node offers it under its policy; the hub's relay came with the schema step), ADR-0169's `flow.v1`,
/// `flow.give.v1` and `flow.check.v1` with t-6003 S3b-3c (a node's own board's runner and its policy), ADR-0173's
/// `workspace.held_notice.v1` with its node step (t-5974 step 2a, a node offers it under its policy), ADR-0019 Amendment C's
/// `hub.restart.v1` with C3's hub step (t-5509, offered under a supervisor that restarts into
/// it), its `hub.releases.check.v1` with C1 and `ReleaseKeep` (t-5509 slice 2b), ADR-0170's
/// `agent.start_grant.v1` with its node step (t-5861 step 2), ADR-0171's
/// `files.folder_create.v1` and `git.clone.v1` with their node step (t-5890 step 2a, a node offers them under its policy), ADR-0168's
/// `chat.transcript.v1` with S2b (t-5520, the node's reader), ADR-0166's
/// `agent.self_update.v1` with its node step (t-5518 step 2b, a node offers it under its policy), ADR-0100 Amendment A's
/// `terminal.repaint.v1` with its node step (t-4606), ADR-0147 Amendment B's `mesh.unread_keys.v1` with its hub step (t-3966),
/// ADR-0156 slice 3's `team.move_on_quota.target.v1` with t-3205 S11a (a node offers it under its policy), t-3741's
/// `team_chat.post.v1` with its node step, ADR-0041 Amendment C's `node.typing.v1` with its node step (t-3922), ADR-0161's `agent.activity.v1` with its node step,
/// ADR-0156 slice 3's `task.transfer.v1` with t-3205 S5 (a node with local boards takes the owner's transfer of their cards), ADR-0156
/// slice 2's `usage.quota_view.v1` with t-2155's build step, ADR-0155 slice 2's `team.leader_give.v1` with t-2128 S5a.
#[cfg(test)]
const RESERVED_ON_BOTH_SIDES: &[&str] = &[
    // ADR-0086 Amendment E (t-3558 S3): the hub and a standby state it together from S6 (the candidate; S4 the lease and S5a the
    // voter are built inert before it).
    agora_protocol::handshake::HUB_AUTO_TAKEOVER_V1,
    // ADR-0142 Amendment C: reserved and unused; the window's side is the requests' `tree` (windows send no Hello capabilities).
    agora_protocol::handshake::AGENT_INSTALL_TREE_V1,
    // The schema step of 2026-12-25: each leaves this list with its own build step.
    agora_protocol::handshake::REMOTE_PROXY_V1,
    // The schema step of 2026-12-29: the same.
    agora_protocol::handshake::TASK_NOT_DELIVERED_V1,
];

/// Offered by a node only under its own policy (so not in `agora_node::uplink_client::CAPABILITIES`), and not agreed on by this hub
/// yet. None now. Earlier ones left: ADR-0191's `flow.check_end.v1` with its hub step (t-11005); ADR-0067 Amendment A3's `remote.access.v1` with its hub step (t-6760 step 3); ADR-0163 Amendment B's `board.finish.signed.v1` is agreed on since its hub step (t-6605); ADR-0173's `workspace.held_notice.v1` is agreed on since t-5974 step 2b; ADR-0171's `files.folder_create.v1` and
/// `git.clone.v1` since t-5890 step 2b; ADR-0166's `agent.self_update.v1` since t-5518 step 3a; ADR-0156 slice 1's
/// `usage.quota_routes.v1` since t-2809; ADR-0155 slice 2's `team.leader_give.target.v1` since t-2128 S7c; ADR-0156 slice 3's
/// `team.move_on_quota.target.v1` since t-3205 S11b.
#[cfg(test)]
const OFFERED_UNDER_POLICY_NOT_YET_ON_THE_HUB: &[&str] = &[];

/// What this hub agrees on with a node that offers it. Every capability a node offers
/// (`agora_node::uplink_client::CAPABILITIES`) must be here, or the hub refuses each command that needs it (ADR-0053's
/// `directory.list` was missing once, #378); `the_hub_agrees_on_every_capability_a_node_offers` checks it. A capability added here
/// that no node offers (only the hub or clients use it) is not covered by that check: give it a test of its own.
const HUB_CAPABILITIES: &[&str] = &[
    // ADR-0125 Amendment E: the hub keeps a Return's words on a shared board, and sends them with a decision about a machine's own board only
    // to a machine that takes them (a node offers it from its node step). A claim's answer carries them under a key of their own to such
    // a machine, and to any other where its prompt already shows a card's earlier text.
    agora_protocol::handshake::BOARD_REVIEW_NOTE_V1,
    // ADR-0169 Amendment D (t-11088 b3c): the hub's shared boards keep several flows, and a window that asks sees each
    // (`Subscribe.many_flows`); the hub adds or replaces one of them only where every machine online with the project's agents agreed,
    // and gives another flow than the one enabled last only to a machine that agreed (a node offers it from its node step, b4).
    agora_protocol::handshake::FLOW_MANY_V1,
    // ADR-0185 step 14 (t-9230): the hub's shared boards take a pinned specialist flow, and it gives such a flow's work only to a node
    // that agreed (a node writing its own boards' teams offers it too).
    agora_protocol::handshake::FLOW_SPECIALISTS_V1,
    // t-6238 (the event resend audit's S5): before it ends a node's link over an event it holds another at, the hub says which
    // (`EventRefused`, frame kind 17) to a node that agreed (`agora_hub::server::node`); to any other it says nothing, as before.
    agora_protocol::handshake::EVENTS_REFUSED_V1,
    // ADR-0169 (t-6003 S3b-3c): the owner's `FlowEnable` and `FlowStop` for a machine's own board go to a node that runs that board's
    // flows (`flow.v1`, offered while it writes teams), from the unscoped owner only; the hub runs no flow of a shared project yet (its
    // runner is S3d), and answers those `protocol.capability_missing`. `flow.give.v1` and `flow.check.v1` say the machine's `flow`
    // policy, which the window shows; each give and check reads it again on the machine.
    agora_protocol::handshake::FLOW_V1,
    agora_protocol::handshake::FLOW_GIVE_V1,
    agora_protocol::handshake::FLOW_CHECK_V1,
    // ADR-0169 Amendment A decision 3 (t-6269 S3d-4c): the hub runs a shared project's flow and relays its statement, gives and checks
    // only to a node that agreed on `flow.shared.v1` (offered under its policy `flow = give | give_and_check`).
    agora_protocol::handshake::FLOW_SHARED_V1,
    // ADR-0191 (t-11005): the hub ends a check no run waits on, on a node that offers it (under its policy `give_and_check`).
    agora_protocol::handshake::FLOW_CHECK_END_V1,
    // ADR-0169 Amendment H (t-17356): the hub relays a one-card `FlowStop` only to a node that offers it (`flow = give | give_and_check`).
    agora_protocol::handshake::FLOW_STOP_TASK_V1,
    // ADR-0173 (t-5974 step 2b): the hub keeps the latest `WorkspaceHeldChanged` per folder and tells a shared project's leader; a
    // node offers it only under its policy `workspace.held_notice`, and records the event only on a link that agreed.
    agora_protocol::handshake::WORKSPACE_HELD_NOTICE_V1,
    // ADR-0196 (B, t-11425): the hub relays an agent's `OpenUrlOffered` to its owner and the person who started it, and the owner's
    // `OpenUrlTake` to a node that offers it (under its policy `links.open_in = window`); it never logs, audits or keeps the answer.
    agora_protocol::handshake::OPEN_URL_V1,
    // ADR-0196 (D2, t-11594): the hub relays `BrowserSeen` and `BrowserGone` of an agent to its owner and the person who started it, and
    // the owner's `BrowserClose` to a node that offers it (one that can read a process's arguments).
    agora_protocol::handshake::BROWSER_SEEN_V1,
    // t-11594: the hub keeps them for a window that opens later (`AgentSnapshot.browsers`), so the node need not say each again.
    agora_protocol::handshake::BROWSER_SEEN_KEPT_V1,
    // ADR-0088 Amendment B (t-11655, the hub step): the hub relays a node's `PreviewSuggestionGone` (Event 148) to the owner and the
    // person who started the agent, as it relays `PreviewSuggested`; a node's event reaches it with its body only on a link that agreed.
    agora_protocol::handshake::PREVIEW_SUGGEST_GONE_V1,
    // ADR-0170 (t-5861 step 3): the owner's start grants (`StartGrantSet`, `StartGrantEnd`, `StartedAgentsStop`) go to a node that keeps
    // them, from the unscoped owner only; a member's grant list never shows them; a carried start names its asker's project as the hub
    // knows it.
    agora_protocol::handshake::AGENT_START_GRANT_V1,
    // ADR-0122 Amendment B decision 7: an agent's start may name the items it was not given (`SharedItemRef.not_given_code`); the hub
    // keeps them in the agent's snapshot with the code, and the window says why.
    agora_protocol::handshake::SHARE_ITEMS_NOT_GIVEN,
    // ADR-0086 Amendment B (t-947): the owner's standby grants (`StandbyGrantDraft`, `StandbyGrantSet`).
    agora_protocol::handshake::HUB_STANDBY_V1,
    agora_protocol::handshake::HUB_REPLICA_V1,
    // ADR-0086 Amendment D (t-2320): a standby's copy is continued only when its last event is this hub's own, and each events frame
    // carries the hub's head. Only standbys offer it, so `the_hub_agrees_on_the_replica_head` checks it.
    agora_protocol::handshake::HUB_REPLICA_HEAD_V1,
    // t-3558: a standby is told where the hub sees the group's other machines (`ReplicaMembers`); a standby offers it, no node does.
    agora_protocol::handshake::HUB_REPLICA_MEMBERS_V1,
    "terminal.raw",
    // ADR-0100 Amendment A (t-4606): a window's request for a fresh screen (frame kind 5) is passed on to a node that agreed.
    agora_protocol::handshake::TERMINAL_REPAINT_V1,
    "workspace.directory",
    "directory.list",
    // ADR-0064 decision 3: the window lists and cleans the worktrees the node made (`WorkspacesList`, `WorkspacesClean`).
    "workspaces.v1",
    // ADR-0064 Amendment B (t-10726): a selected folder's build output through `WorkspacesClean` (the node's own check).
    "workspaces.selected.v1",
    // ADR-0145 point 1: a prompt in a terminal agent's startup window waits for its ready screen (`agent.blocked` `reason`).
    "prompt.startup",
    // ADR-0142: installing an agent program from the node's own list (`AgentPackageList`, `AgentInstallPlan`, `AgentInstall`); a node
    // offers it only while it holds a list and its policy allows installs, so it is not in the node's fixed list.
    agora_node::agent_installs::CAPABILITY,
    // ADR-0166 (t-5518 step 3a): running an agent's own updater (`AgentSelfUpdatePlan`, `AgentSelfUpdate`, owner only), its output
    // lines relayed memory-only to the owner's windows; a node offers it only under its policy (`agents.self_update`).
    agora_node::self_updates::CAPABILITY,
    // ADR-0067 Amendment A3 (t-6760 step 3): the owner's signed `RemoteAccess` goes only to the node on the hub's own machine, and only
    // while that node offers this under its policy `remote.from_window`. Not published to the windows (`PUBLISHED_CAPABILITIES`): the
    // window asks `GET /api/reach` whether the button is there.
    agora_protocol::handshake::REMOTE_ACCESS_V1,
    // ADR-0181 (t-7239): the owner's AgentVersions query goes only to a node that agreed to serve it.
    agora_protocol::handshake::AGENT_VERSIONS_V1,
    // t-606: the hub relays the owner's sign-ins to a node that keeps pending sign-ins (owner only, `dispatch`).
    agora_node::sign_ins::CAPABILITY,
    // ADR-0089 decision 4 (M3.3): older pages of a conversation, read from the node's transcripts (`ChatHistory`).
    agora_node::transcript::HISTORY_CAPABILITY,
    agora_protocol::handshake::CHAT_EARLIER_HISTORY_V1,
    "board.join",
    agora_protocol::handshake::BOARD_LOCAL_REVIEW_V1,
    agora_protocol::handshake::BOARD_JOIN_V2,
    agora_protocol::handshake::BOARD_JOIN_REPEAT_V1,
    agora_protocol::handshake::BOARD_EDIT_V1,
    agora_protocol::handshake::BOARD_HISTORY_V1,
    // ADR-0163: To do, Blocked and Reopen, kept by the hub itself and offered to every window (`client_welcome`); no node offers it.
    agora_protocol::handshake::BOARD_STAGE_V1,
    // ADR-0163 (t-6381): a window's read of a card on a machine's own board, forwarded to a node that writes that board and offers it.
    agora_protocol::handshake::TASK_READ_LOCAL_V1,
    // ADR-0163 Amendment A: Mark done and Send to review, kept by the hub itself and offered to every window; no node offers it.
    agora_protocol::handshake::BOARD_FINISH_V1,
    // ADR-0163 Amendment B (step 4): a node that writes a board of its own takes a finish there only signed by the owner's device; the
    // hub sends it one only with the window's signature (`Router::send`) and tells every window it passes the signature on.
    agora_protocol::handshake::BOARD_FINISH_SIGNED_V1,
    // ADR-0125 Amendment C (t-6479): a shared board's Review on or off, answered by the hub itself and offered to the unscoped owner's
    // window (`client_welcome`); no node offers it.
    // ADR-0195 (t-10995): a machine with a board of its own counts a dependency in Review as met for starting there.
    agora_protocol::handshake::BOARD_REVIEW_DEPS_V1,
    agora_protocol::handshake::TASK_REVIEW_SET_V1,
    // ADR-0039 Amendment E: the owner's `BoardRecover`, answered by the hub itself; no node offers it
    // (`the_owner_window_alone_is_offered_board_recovery` in agora-hub).
    agora_protocol::handshake::BOARD_RECOVER_V1,
    // ADR-0156 slice 1 (t-2809): the owner's quota settings of a project and quota groups routed to a machine, offered to the unscoped
    // owner's window (`agora_hub::server::client::client_welcome`); no node offers it.
    agora_protocol::handshake::QUOTA_SHARE_V1,
    // ADR-0156 slice 1 (t-2809): a node's route readings, offered only while its `quota.share_to_projects` is on (so not in
    // `agora_node::uplink_client::CAPABILITIES`), are kept whole on a link that agreed (`agora_hub::session`) and shown only to the
    // owner's unscoped windows (`agora_hub::scope`).
    agora_protocol::handshake::QUOTA_ROUTES_V1,
    // ADR-0155 (t-2125 slice 2b-3b): node-local boards' teams. A node offers it while its mesh writes teams (so not in
    // `agora_node::uplink_client::CAPABILITIES`); the hub routes team commands to it and keeps its statements, and every window is
    // offered it (`agora_hub::server::client::client_welcome`). `the_hub_agrees_on_teams` checks it.
    agora_protocol::handshake::TEAM_V1,
    agora_protocol::handshake::TEAM_SPECIALISTS_V1,
    // ADR-0155 slice 2 (t-2128 S5a): the owner's grant to a project's leader, forwarded to the machine whose board writes its team.
    agora_protocol::handshake::TEAM_LEADER_GIVE_V1,
    // ADR-0155 slice 2 (t-2128 S7c): the hub takes a leader's `task_give` on a shared board and carries it, with `leader_give`, only to a
    // machine that agreed on this (one that checks the give against the statement it kept, S8).
    agora_protocol::handshake::TEAM_LEADER_GIVE_TARGET_V1,
    // ADR-0156 slice 3 (t-3205 S7b): the node's board acts on a leader's grant holding `move_on_quota`. Offered with the team writer
    // (so not in `agora_node::uplink_client::CAPABILITIES`); the hub routes nothing for it and publishes it to the windows.
    agora_protocol::handshake::TEAM_MOVE_ON_QUOTA_V1,
    // ADR-0156 slice 3 (t-3205 S11b): the hub takes a leader's `task_transfer` on a shared board and sends its probe and dispatch, with
    // `leader_transfer`, only to a machine that agreed on this (one that checks the hand-on itself, S11a). A node offers it under its
    // policy (so not in `agora_node::uplink_client::CAPABILITIES`).
    agora_protocol::handshake::TEAM_MOVE_ON_QUOTA_TARGET_V1,
    // ADR-0175 decision 5 (t-6332): a node keeps the hub's statement of a shared project's team, team writer or not; the hub states the
    // team to such a machine of the project as to a writer. A node offers it while it has a mesh (so not in
    // `agora_node::uplink_client::CAPABILITIES`). Not published to windows.
    agora_protocol::handshake::TEAM_STATEMENT_V1,
    // ADR-0156 slice 2 (t-2155): the hub answers a project's quota view, a task's route advice and the owner's group words.
    agora_protocol::handshake::QUOTA_VIEW_V1,
    // ADR-0156 slice 3 (t-3205 S5): the owner's transfer of a node board's card, forwarded to that node (`agora_hub::dispatch::
    // transfer_target`). A node offers it while it has local boards (so not in `agora_node::uplink_client::CAPABILITIES`). The shared
    // board's transfer is the hub's own (`task.transfer.shared.v1`, below); a client's probe is refused `protocol.capability_missing`.
    agora_protocol::handshake::TASK_TRANSFER_V1,
    // ADR-0156 slice 3 (t-3205 S8): the hub's board takes the holder's checkpoint on a shared project.
    agora_protocol::handshake::TASK_CHECKPOINT_SHARED_V1,
    // ADR-0156 slice 3 (t-3205 S8b): the owner's transfer of a shared-board task, answered by the hub itself; offered to the unscoped
    // owner's window (`agora_hub::server::client::client_welcome`); no node offers it.
    agora_protocol::handshake::TASK_TRANSFER_SHARED_V1,
    // ADR-0156 slice 3 (t-3205 S8b step 2e): a node that can be the target of that hand-on (`agora_node::uplink_client`, offered while
    // its mesh reaches the hub); the hub hands on only to such a machine and publishes the word to the windows.
    agora_protocol::handshake::TASK_TRANSFER_TARGET_V1,
    agora_protocol::handshake::TASK_HANDOFF_V1,
    agora_protocol::handshake::GITHUB_TRACKING_V1,
    agora_protocol::handshake::GITHUB_ACTION_PREPARE_V1,
    agora_protocol::handshake::GITHUB_ACTIONS_V1,
    // ADR-0146: accepts a prepared comment's or review's receipt marker from a machine that offers it too.
    agora_protocol::handshake::GITHUB_ACTION_RECEIPTS_V1,
    agora_protocol::handshake::TASK_ACCEPTANCE_NOTICE_V1,
    // ADR-0130 Amendment B: writes a reference into a person's dispatch to a node that carries it into its claim, so the person hears when
    // the task is accepted.
    agora_protocol::handshake::TASK_DISPATCH_REF_V1,
    // ADR-0095 Amendment A (t-2315): a dispatch bound to a node-local board's writer goes only to that writer, to an agent there, with
    // no shared-board reference (`agora_hub::dispatch::check_bound_writer`).
    agora_protocol::handshake::TASK_DISPATCH_LOCAL_WRITER_V1,
    "mesh.spawn",
    // ADR-0147 Amendment A: the hub keeps a node's `AgentUnreadChanged` in `AgentSnapshot.unread_messages` and `unread_since_ms` and
    // scopes it like the agent's state (`agora_hub::projection` and `scope` tests). No node offers it until its node step (t-2314).
    agora_protocol::handshake::MESH_UNREAD_V1,
    // ADR-0147 Amendment B (t-3966, the hub step): an unread count's keys, kept in `AgentSnapshot.unread_keys` only from a link that
    // agreed and cut to 64 and to the count (`agora_hub::session::bound_unread_keys`); every channel post's copies carry one
    // `MeshPost.post_id`. A node offers it from its node step on (`agora_node::uplink_client::CAPABILITIES`).
    agora_protocol::handshake::MESH_UNREAD_KEYS_V1,
    agora_protocol::handshake::MESH_UNREAD_WAKE_V1,
    agora_protocol::handshake::MESH_UNREAD_WAKE_OUTCOME_V1,
    // ADR-0190 Amendment E: that a notice began a turn, kept in `AgentSnapshot.unread_wake_turn` only from a link that agreed; and a
    // node's notice that says so goes on only between two nodes that did.
    agora_protocol::handshake::MESH_WAKE_TURN_V1,
    // t-14604: why an idle agent cannot be told that messages wait, kept in `AgentSnapshot.unread_box` with its count.
    agora_protocol::handshake::MESH_UNREAD_BOX_V1,
    // ADR-0175 decision 6 (t-6332 slice C, the hub step): a running agent's last `AgentReachChanged`, in words only, kept in
    // `AgentSnapshot.mesh_reach` and `mesh_reach_reason` and cleared with its process (`agora_hub::projection`); scoped as the agent.
    // No node offers it before its node step, so `an_agents_reach_is_kept_while_it_runs_in_words_only` is its own test.
    agora_protocol::handshake::MESH_REACH_V1,
    // ADR-0197 step 3 (t-11275, the hub step): a running agent's last `AgentResources`, kept in `AgentSnapshot.resources` as
    // `agora_hub::projection::resources_kept` allows (CPU within all the machine's CPUs, at most 3 children with short visible names) and
    // cleared with its process; scoped as the agent. A node offers it from its measurement step on (09edde646).
    agora_protocol::handshake::AGENT_RESOURCES_V1,
    // ADR-0197: the hub publishes jobs only for a link whose node offers its runner.
    agora_protocol::handshake::JOB_V1,
    // t-12005: the last `JobResources` of a running job, kept in `JobChanged.resources` (`agora_hub::projection::jobs`).
    agora_protocol::handshake::JOB_RESOURCES_V1,
    // ADR-0199: relay chunks and prompts with images only to a node that can receive both.
    agora_protocol::handshake::AGENT_ATTACH_V1,
    // ADR-0199 Amendment B: a prompt of images with no words goes only to a node that takes one (a node offers it from its node step on;
    // `agent_images_only_prompts_go_only_to_a_node_that_takes_them` in the hub's tests).
    agora_protocol::handshake::CHAT_IMAGES_ONLY_V1,
    // ADR-0199 Amendment C: a piece of a conversation's picture is asked of a node that keeps them, for whoever may read the conversation.
    agora_protocol::handshake::CHAT_IMAGE_READ_V1,
    // ADR-0210 (the hub step): a machine's pauses, kept in `NodeSnapshot.agents_pause` until they are over, its paused agents' tasks and
    // locks, and the four commands (`agora_hub::projection::pauses`, `scope`, `router`). A node offers it once an agent that has no words
    // of its own to go on with has them.
    agora_protocol::handshake::AGENTS_PAUSE_V1,
    // ADR-0176 (t-6467, the hub step): a board's writer's count of its flow's use, kept in `FlowInForce.use` only for the flow in force
    // named by its exact hash, never making one (`agora_hub::projection`), and scoped as the flow (`scope`). A node offers it from its
    // node step on (`agora_node::uplink_client::CAPABILITIES`).
    agora_protocol::handshake::FLOW_USE_V1,
    // ADR-0169 Amendment B (t-6526, the hub step): a node's `FlowPersonMessage`, kept as the person's flow message only from the flow
    // the hub holds in force for that node, its text and person from the owner's signed statement (`agora_hub::hub::flow_person`). A
    // node offers it from its node step on (`agora_node::uplink_client::CAPABILITIES`).
    agora_protocol::handshake::FLOW_PERSON_MESSAGE_V1,
    // ADR-0175 decision 6 (t-6332 B3): carries a node's notice about its agent (`MeshPost.node_notice`) to the sender's machine, only
    // between two nodes that agreed on it; refused, never passed on as a message, for any other (`agora_hub::server::node_calls`).
    agora_protocol::handshake::MESH_NOTICE_V1,
    agora_protocol::handshake::MESH_WAKE_NOTICE_V1,
    // ADR-0161 (the hub step): a node's agents' activity lines (`AGENT_ACTIVITY` frames), kept in memory beside each agent's state and
    // sent to the windows that see it (`agora_hub::activity`); every window is offered it (`agora_hub::server::client::client_welcome`).
    agora_protocol::handshake::AGENT_ACTIVITY_V1,
    // ADR-0041 Amendment C (t-3922 step 3): a node's `NodeTyping`, kept per machine in `NodeSnapshot.typing`, its reason for the
    // owner's full window only (`agora_hub::projection`, `scope` and `session` tests); a link that did not agree stores it blank.
    agora_protocol::handshake::NODE_TYPING_V1,
    // t-13685: a standby machine's `StandbyReadyChanged`, kept per machine in `NodeSnapshot.standby_ready`, for the owner's full window
    // only; a link that did not agree stores it blank.
    agora_protocol::handshake::HUB_STANDBY_READY_V1,
    // t-3741 (the hub step): a person's Team chat post, handed to the agents of a node that agreed it as `MeshPost.from_person`
    // (`agora_hub::hub::team_chat`).
    agora_protocol::handshake::TEAM_CHAT_POST_V1,
    // ADR-0192 (t-10593, the hub step): the owner's message to every agent, its copies marked `MeshPost.broadcast` to a node that
    // agreed it (`agora_hub::hub::broadcast`); a node that agreed only `team_chat.post.v1` gets a plain person's post.
    agora_protocol::handshake::MESH_BROADCAST_V1,
    // ADR-0164 (t-5567): the hub keeps the signed-in devices' encrypted clipboard; only windows use it (every window is offered it in
    // `agora_hub::server::client::client_welcome`, which the server test checks), no node offers it.
    agora_protocol::handshake::CLIPBOARD_V1,
    // ADR-0164 Amendment B (t-10571): every window may take one clipboard item off every device (`client_welcome` too).
    agora_protocol::handshake::CLIPBOARD_REMOVE_V1,
    // ADR-0039 Amendment F (t-6750): every window is offered it in `client_welcome` (the existence-only STATUS of a refused board); no node
    // offers it.
    agora_protocol::handshake::BOARD_RECOVER_NOTICE_V1,
    // ADR-0171 (t-5890 step 2b): a node's new folder and clone, relayed from the unscoped owner only (`agora_hub::dispatch`), a clone's
    // progress lines (`REPO_CLONE_PROGRESS` frames) to the window session that started it only (`agora_hub::clone_watch`).
    agora_protocol::handshake::FILES_FOLDER_CREATE_V1,
    agora_protocol::handshake::GIT_CLONE_V1,
    // ADR-0172 (t-6009): reading a project's GitHub through the machine's own `gh` login, offered by a node under `github.gh_read`;
    // the plan, the signed connect and the disconnect are relayed from the unscoped owner only (`agora_hub::dispatch`).
    agora_protocol::handshake::GITHUB_GH_READ_V1,
    // ADR-0058
    "agent.set_mode",
    "agent.set_model",
    // ADR-0090: chat entries that change in place (tool calls and plans, with status, output, thinking, permissions and queued
    // prompts), `AgentPromptResult`, `AgentSetConfig`, `AgentCancelTurn` and `AgentCommands`: the hub relays and gates each (a node offers them).
    "chat.rich",
    "agent.set_config",
    "agent.cancel_turn",
    "agent.commands",
    // ADR-0090 Amendment A: the hub relays the `agent.skip_permissions` approval and its decision like any other (it cannot sign one).
    "approval.skip_permissions",
    // ADR-0101: the hub relays the answers an agent offers (`ApprovalSnapshot.scopes`) and derives `AgentSnapshot.always_allowed`; it
    // cannot sign an "always" answer.
    "approval.always",
    // ADR-0091: `AgentQuotaObserved` (the plan windows of a subscription tool) is relayed to windows; the hub keeps nothing of it yet.
    "usage.quota",
    // ADR-0095: the hub stamps `TaskDispatch.by_user`, counts each person's dispatches and relays `TaskDispatched` (a node offers it).
    "task.dispatch",
    // ADR-0060
    "agent.resume",
    // ADR-0108: the hub passes a person's forget of a closed agent on to its node (a node offers it), and keeps it owed meanwhile.
    "agent.forget.local",
    // ADR-0059
    "agent.launch_options",
    // ADR-0066
    "agent.launch_settings",
    // ADR-0134 decision 4 (M3.10)
    "agent.accounts",
    // ADR-0154: the hub routes `AgentSessions` and a launch that picked an earlier conversation to nodes that verify them.
    "agent.sessions.v1",
    "agent.restart.v1",
    "agent.prompt_launch.v1",
    "agent.prompt_review.v1",
    agora_protocol::handshake::DEFAULT_LOGIN_V1,
    agora_protocol::handshake::BOUND_PREVIEW_FEEDBACK_V1,
    // ADR-0150: the hub routes `AgentLastReply` to nodes that answer it.
    agora_protocol::handshake::LAST_REPLY_V1,
    // ADR-0168: the hub relays `chat.subscribe` as before; agreeing on it tells the window which machines show a terminal agent's
    // conversation.
    agora_protocol::handshake::CHAT_TRANSCRIPT_V1,
    // ADR-0086 step 2 (M3.9): the hub offers its record to nodes that keep one.
    agora_hub::server::HUB_RECORD_CAPABILITY,
    // ADR-0061: the hub carries endorsements and revocations to nodes that verify them (`device.trust`), and answers a node's
    // `DeviceList` on a connection of its own (`device.list`).
    "device.trust",
    "device.list",
    // ADR-0085: answers a machine's `RenewRequest` on the connection it makes with its certificate.
    "enroll.renew",
    // ADR-0069: the hub keeps `NodeOnline.binary` in its snapshot (`NodeSnapshot.binary`) and passes `AgentKind.program` through.
    "kinds.program",
    // ADR-0069 Amendment B (t-2572): passes `AgentKind.found_outside` through to every role unchanged.
    agora_protocol::handshake::KINDS_FOUND_OUTSIDE,
    // ADR-0065: speaks the pairing messages (`pairing.v1`, docs/specs/pairing.md). Nothing sends them yet.
    "pairing.v1",
    // ADR-0112: answers `BoardCall{tool: "fleet_status"}` (every machine and running agent, for agents), on a solo hub or when the
    // owner turned it on (`agora hub fleet on`). A node offers it unless its policy says `mesh.fleet = false`.
    agora_protocol::handshake::FLEET_STATUS_V1,
    agora_protocol::handshake::BOARD_SUBTASKS_V1,
    agora_protocol::handshake::BOARD_TASK_ANCHORS_V1,
    // ADR-0131: answers an idle agent's `task_take_next` with the node's run and sequence (a node offers it only with `mesh.take_next`).
    agora_protocol::handshake::BOARD_TAKE_NEXT_V1,
    // ADR-0130 Amendment C (t-6547): answers an agent's `project_notices`, its own project's channel notices, bounded and read only.
    agora_protocol::handshake::BOARD_PROJECT_NOTICES_V1,
    // ADR-0119: the hub carries helper starts between machines that both agreed on it (a node offers it once its side is built).
    agora_protocol::handshake::MESH_SPAWN_REMOTE,
    // ADR-0122: keeps the owner's shared skills and MCP servers and hands a node the newest signed word (a node offers it once its
    // side is built).
    agora_protocol::handshake::SHARE_ITEMS,
    // ADR-0019 Amendment A (t-601): keeps the releases its owner added (`agora hub releases`) and answers `ReleaseList`.
    agora_protocol::handshake::HUB_RELEASES_V1,
    // ADR-0019 Amendment C, C1 to C3 step 1 (t-5509): checks the release host itself, names the known releases in `ReleaseList`'s
    // `available` and keeps one on its owner's `ReleaseKeep`.
    agora_protocol::handshake::HUB_RELEASES_CHECK_V1,
    // ADR-0019 Amendment C, C3 step 3 (t-5509): restarts into its machine's new release on its owner's `HubRestart`, offered to the
    // unscoped owner's window only under `agora supervise hub` of a release that restarts into it (`hubrestart::supervised_program`); a
    // node never offers it.
    agora_protocol::handshake::HUB_RESTART_V1,
    // ADR-0019 Amendment D, D2 (t-6297): restarts into the program it runs on its owner's `HubRestartPlain`, offered to the unscoped
    // owner's window only under `agora supervise hub` (`hubrestart::plain`, not within 2 minutes of its start); a node never offers it.
    agora_protocol::handshake::HUB_RESTART_PLAIN_V1,
    // ADR-0073 Amendment A (t-6196 hub step): keeps its owner's display name for each machine (`NodeRename`, `NodeRenamed`,
    // `NodeSnapshot.display_name`), offered to the unscoped owner's window; a node never offers it.
    agora_protocol::handshake::NODE_RENAME_V1,
    // ADR-0019 Amendment A: routes a window's `NodeUpdate` to a node that offers it (and none newer than this hub).
    agora_protocol::handshake::NODE_UPDATE_V1,
    // ADR-0019 Amendment D (t-6297): routes the unscoped owner's `NodeRestart` to a node that offers it, which a node does only under a
    // supervisor that restarts it and its policy's `node.restart` (so not in the node's fixed list).
    agora_protocol::handshake::NODE_RESTART_V1,
    // ADR-0160 Amendment A decision 7 (t-6584 step 8): publishes to windows that a node keeps its confined agents through a restart; a
    // node offers it only while its holder does (so not in the node's fixed list).
    agora_protocol::handshake::NODE_HOLDER_CONFINED_V1,
    // ADR-0160 Amendment B (t-10836): and that a macOS node keeps its confined terminal agents, not its adapters; a node offers it only on
    // the evidence of its keeper session.
    agora_protocol::handshake::NODE_HOLDER_CONFINED_TERMINALS_V1,
    // t-15499: publishes to windows that a node has agents in a holder from an earlier version; offered only while it has.
    agora_protocol::handshake::NODE_KEEPER_OLDER_V1,
    // ADR-0088 Amendment A: the hub routes a window's signed `PreviewOpen`, `PreviewClose` and `PreviewList`, and carries the forward's
    // connections itself (its own `PreviewConnect`; a window's stays refused).
    "preview.v1",
];

/// `<hub dir>/listen`: the address the running hub bound, written at every start.
pub(crate) const LISTEN_FILE: &str = "listen";

/// ADR-0086 Amendment C: after a direct write, the running hub carries it to a standby and waits (`StandbyFlush`).
mod standbyflush;

/// The address a client on the hub's own machine dials, from `<hub dir>/listen`. A hub listening on every address
/// (`0.0.0.0` or `::`) is reached on loopback. `None` when the file is missing or unreadable.
pub(crate) fn own_hub_addr(dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(dir.join(LISTEN_FILE)).ok()?;
    local_dial_addr(text.trim())
}

pub(crate) fn local_dial_addr(listen: &str) -> Option<String> {
    let mut addr: std::net::SocketAddr = listen.parse().ok()?;
    match &mut addr {
        std::net::SocketAddr::V4(a) if a.ip().is_unspecified() => {
            a.set_ip(std::net::Ipv4Addr::LOCALHOST)
        }
        // t-966: any other address keeps its zone, so a link-local listener is dialled on its own interface.
        std::net::SocketAddr::V6(a) if a.ip().is_unspecified() => {
            a.set_ip(std::net::Ipv6Addr::LOCALHOST);
            a.set_scope_id(0);
        }
        _ => {}
    }
    Some(addr.to_string())
}

pub(crate) fn hub_dir(o: &Opts) -> PathBuf {
    o.hub_dir.clone().unwrap_or_else(|| home().join("hub"))
}

/// `agora hub <command>` on a machine that does not run the hub: there is no hub folder, so say that the command belongs on the hub's
/// machine instead of showing the database error it would hit.
pub fn not_here(say: &Say, o: &Opts) -> ExitCode {
    say.err(
        key!("cli-hub-not-here"),
        &[("dir", hub_dir(o).display().to_string().into())],
    );
    ExitCode::from(1)
}

pub fn link_dir() -> PathBuf {
    home().join("link")
}

/// Makes the hub's folder, closed to every other user (audit F1001): `hub.db` and its `-wal`/`-shm` are created with the default mode,
/// and they hold the hashes of the live one-time codes (short enough to search for offline within their 10 minutes), of the sessions
/// and of the screen password, and the event history. An existing folder is closed too, so a hub made by an older version is closed at
/// its next start.
pub(crate) fn private_hub_dir(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    agora_platform::restrict_to_owner(dir).map_err(|e| format!("{}: {e}", dir.display()))
}

pub(crate) fn random_token() -> Option<String> {
    let mut b = [0u8; 16];
    getrandom::getrandom(&mut b).ok()?;
    Some(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// Loads the hub's CA from `dir`, creating it the first time.
pub(crate) fn load_or_create_ca(dir: &Path) -> Result<Ca, String> {
    let (cert, key) = (dir.join("ca.pem"), dir.join("ca.key"));
    // The certificate is written before the key, which appears whole: with a key there, both are.
    if cert.exists() && key.exists() {
        return read_or_make_ca(&cert, &key);
    }
    // F518963: made under a lock, or two first starts each write one of the two files. Its file goes when the CA is there; one that
    // still waits for it then finds the CA made.
    let making = dir.join("ca.making");
    let lock = agora_platform::open_lock_private(&making).ok();
    if let Some(lock) = &lock {
        lock.lock()
            .map_err(|e| format!("{}: {e}", making.display()))?;
    }
    let ca = read_or_make_ca(&cert, &key);
    drop(lock);
    if ca.is_ok() {
        let _ = std::fs::remove_file(&making);
    }
    ca
}

fn read_or_make_ca(cert: &Path, key: &Path) -> Result<Ca, String> {
    match (cert.exists(), key.exists()) {
        (true, true) => {
            let c = std::fs::read_to_string(cert).map_err(|e| format!("{}: {e}", cert.display()))?;
            let k = std::fs::read_to_string(key).map_err(|e| format!("{}: {e}", key.display()))?;
            return Ca::from_pem(&c, &k).map_err(|e| e.to_string());
        }
        // One half alone is damage, not a fresh start: making a new CA would cut off every enrolled node.
        (true, false) | (false, true) => {
            return Err(format!(
                "{} and {} must both exist; restore the missing one from a backup (a new CA would disconnect every node)",
                cert.display(),
                key.display()
            ))
        }
        (false, false) => {}
    }
    let ca = Ca::generate(agora_hub::ca::HUB_CA_NAME).map_err(|e| e.to_string())?;
    if let Err(e) = std::fs::write(cert, ca.cert_pem())
        .and_then(|()| agora_platform::write_private(key, ca.key_pem().as_bytes()))
    {
        // A full disk: one half would keep every later start out. Nobody has seen this certificate yet.
        if !key.exists() {
            let _ = std::fs::remove_file(cert);
        }
        return Err(e.to_string());
    }
    Ok(ca)
}

/// Who may connect as a client: a live session (from the web sign-in) or the long-lived token in `<hub dir>/token`
/// that scripts use.
struct ClientTokens {
    file_token: FileToken,
    sessions: Arc<HubSessions>,
}

/// K15 (the maintainer, 2026-12-03): the scripts' token, read from `<hub dir>/token` at each check, so `agora hub token rotate` takes
/// effect at once: the next check of a connection opened with the old token fails, and an open window or script using it is ended by
/// the same periodic check that ends an expired session. The file is read without following a link and never past 4096 bytes. A file
/// that cannot be read, or is empty, matches nothing (fail closed)
/// until it is good again (the post-hoc review of 45e926e2e: a change signal from the file's time and length missed a rotation within
/// one timestamp tick, and cached a failed read).
struct FileToken {
    path: std::path::PathBuf,
}

impl FileToken {
    fn new(path: std::path::PathBuf) -> Self {
        Self { path }
    }

    fn matches(&self, token: &str) -> bool {
        if token.is_empty() {
            return false;
        }
        let now = agora_platform::read_small_regular_file_no_follow(&self.path, 4096)
            .ok()
            .and_then(|b| String::from_utf8(b).ok())
            .map(|t| t.trim().to_string())
            .unwrap_or_default();
        !now.is_empty() && is_file_token(&now, token)
    }
}

/// Whether `token` is the file token, compared in time that does not depend on where the two differ (t-832 session audit): an
/// early-exit compare would tell a guesser how many leading characters it has right.
fn is_file_token(file_token: &str, token: &str) -> bool {
    file_token.len() == token.len()
        && file_token
            .bytes()
            .zip(token.bytes())
            .fold(0u8, |acc, (x, y)| acc | (x ^ y))
            == 0
}

impl ClientTokens {
    fn owner_access() -> agora_hub::users::Access {
        agora_hub::users::Access {
            role: agora_hub::users::Role::Owner,
            user: "owner".into(),
            projects: None,
            session: String::new(),
            session_key: None,
        }
    }
}

impl ClientAuth for ClientTokens {
    fn access_if_ready(&self, token: &str) -> Option<Option<agora_hub::users::Access>> {
        if self.file_token.matches(token) {
            return Some(Some(Self::owner_access()));
        }
        agora_hub::server::ClientAuth::access_if_ready(&*self.sessions, token)
    }

    fn check(&self, token: &str) -> bool {
        self.file_token.matches(token) || self.sessions.check(token)
    }

    fn access(&self, token: &str) -> Option<agora_hub::users::Access> {
        if self.file_token.matches(token) {
            return Some(Self::owner_access());
        }
        agora_hub::server::ClientAuth::access(&*self.sessions, token)
    }
}

mod embedded {
    include!(concat!(env!("OUT_DIR"), "/web_files.rs"));
}

/// The web app the hub serves: `--web DIR` wins, else the copy compiled into this binary (when the build had one).
fn web_assets(o: &Opts) -> Option<Arc<dyn agora_hub::web::Assets>> {
    let inner: Arc<dyn agora_hub::web::Assets> = if let Some(dir) = &o.web {
        Arc::new(agora_hub::web::DirAssets::new(dir))
    } else if embedded::WEB_FILES.is_empty() {
        return None;
    } else {
        Arc::new(agora_hub::web::PackedAssets::new(embedded::WEB_FILES))
    };
    // ADR-0046: the page can be installed to a phone's home screen; its name is the locale's product string.
    let name = agora_i18n::Catalog::for_locale(&agora_i18n::catalog::locale_from_env())
        .render("notify-title", &[])
        .unwrap_or_default();
    Some(Arc::new(agora_hub::web::Installable {
        inner,
        manifest: agora_hub::web::manifest(&name),
    }))
}

pub fn hub_run(say: &Say, o: &Opts) -> ExitCode {
    let _log = crate::service_log("hub");
    if crate::standbyrun::scratch(&hub_dir(o)) {
        say.bad_arguments();
        return ExitCode::from(2);
    }
    crate::raise_open_files("hub");
    let dir = hub_dir(o);
    // ADR-0067: a hub is never opened to the internet without the screen password.
    if let Err(code) =
        crate::remotecmd::check_listen(say, &dir, o.listen.as_deref().unwrap_or(DEFAULT_LISTEN))
    {
        return code;
    }
    let leave = std::cell::RefCell::new(None);
    let addr_in_use = std::sync::atomic::AtomicBool::new(false);
    let run = || -> Result<bool, String> {
        // t-5219 F2560: a hub in its default place makes (or closes) Agora's folder around it as the person's only.
        if o.hub_dir.is_none() {
            crate::private_home(&home());
        }
        private_hub_dir(&dir)?;
        // A stopped import may still have the real database set aside. Settle that move first.
        let db = dir.join("hub.db");
        if !db.is_file() {
            agora_hub::store::settle(&db).map_err(|e| e.to_string())?;
        }
        // The record is installed before the database on an existing volume. SQLite would create
        // a fresh database under the replacement's CA for a missing or zero-length file.
        if !db.metadata().is_ok_and(|m| m.len() > 0) {
            for entry in std::fs::read_dir(&dir).map_err(|e| e.to_string())? {
                let name = entry.map_err(|e| e.to_string())?.file_name();
                let name = name.to_string_lossy();
                if name.starts_with("hub-record-epoch") && name.ends_with(".bin") {
                    return Err(say.text(
                        key!("cli-takeover-missing-database"),
                        &[("dir", dir.display().to_string().into())],
                    ));
                }
            }
        }
        let ca = load_or_create_ca(&dir)?;
        // The scripts' token is created here when missing; the client auth reads the file at each check.
        load_or_create_token(&dir.join("token"))?;
        let has_web = web_assets(o).is_some();
        let store = SqliteStore::open(&dir.join("hub.db")).map_err(|e| e.to_string())?;
        *leave.borrow_mut() = Some(agora_hub::store::raise::Leave::of(&store));
        // t-5140: a thread of its own copies the write-ahead log every 250 ms, off the hub's lock; a commit checkpoints only past
        // 8,192 frames, and then only what the thread has not copied. The last checkpoint runs when this ends, after the runtime's.
        let checkpoint = store
            .checkpoint_in_background(&dir.join("hub.db"))
            .map_err(|e| e.to_string())?;
        // ADR-0086 step 4: the folder a standby's snapshot is made in, private like the hub's own (0700, an owner-only ACL), cleared of
        // what a hub that stopped while sending one left, before any standby is served.
        agora_platform::ensure_private_dir(&dir.join("replica"))
            .map_err(|e| format!("{}: {e}", dir.join("replica").display()))?;
        agora_hub::replica::clear_snapshots(&dir.join("hub.db")).map_err(|e| e.to_string())?;
        let hub = Arc::new(Hub::open(store).map_err(|e| e.to_string())?);
        // ADR-0086 step 3: where a hub that steps down keeps its database (`superseded-<epoch>.db`).
        hub.set_hub_dir(dir.clone());
        // ADR-0019 Amendment A decision 9: the node of this home (`<home>/link`), read without following a link, so the owner's window
        // knows which machine the hub shares its program with.
        let link = link_dir();
        hub.set_local_node_source(Box::new(move || {
            let read = |name: &str| {
                agora_platform::read_small_regular_file_no_follow(&link.join(name), 64 * 1024).ok()
            };
            Some((read("node-id")?, read("cert.pem")?))
        }));
        // R8: `GET /api/metrics` answers (owner only) when asked for at start.
        if o.metrics {
            hub.enable_metrics();
        }
        // Where notifications go, if the owner listed any (docs/design/notifications.md).
        let notify_file = dir.join("notify");
        if let Ok(text) = std::fs::read_to_string(&notify_file) {
            let (targets, skipped) = agora_hub::deliver::parse_targets(&text);
            let file = notify_file.display().to_string();
            if skipped > 0 {
                say.err(
                    key!("cli-hub-notify-skipped"),
                    &[
                        ("count", (skipped as i64).into()),
                        ("file", file.clone().into()),
                    ],
                );
            }
            if !targets.is_empty() {
                say.out(
                    key!("cli-hub-notify"),
                    &[
                        ("count", (targets.len() as i64).into()),
                        ("file", file.into()),
                    ],
                );
            }
            agora_hub::notifier::spawn(
                Arc::clone(&hub),
                targets,
                agora_i18n::Catalog::for_locale(&agora_i18n::catalog::locale_from_env()),
                // ADR-0067 Amendment A, A1: the link follows the way in that is on when `public-url` says nothing.
                crate::remotecmd::notice_link(&dir),
            );
        }
        let prices = crate::pricefeed::load(&dir);
        hub.set_prices(prices.catalog, prices.at_ms);
        if prices.skipped > 0 {
            say.err(
                key!("cli-hub-prices-skipped"),
                &[("count", (prices.skipped as i64).into())],
            );
        }
        // ADR-0021: the hub takes changes of its price files while it runs, and fetches the catalog by itself once the owner
        // turned that on (`agora hub prices auto on`); off, it never talks to the internet for prices (ADR-0033).
        if let Some(url) = crate::pricefeed::auto_url(&dir) {
            say.out(key!("cli-hub-prices-auto-running"), &[("url", url.into())]);
        }
        crate::pricefeed::spawn(dir.clone(), Arc::clone(&hub));
        // ADR-0086 Amendment E (t-3558 S1): the hub watches the lease it would keep were automatic takeover on, and acts on nothing.
        agora_hub::lease_watch::spawn(dir.clone(), Arc::clone(&hub), |path, bytes| {
            agora_platform::write_private(path, bytes)
        });
        // ADR-0135 (t-6820): the replay checkpoint a start reads, made on a thread of its own from the log, in private files beside the
        // database; none while this hub is fenced.
        agora_hub::replay_watch::spawn(Arc::clone(&hub), dir.join("hub.db"), |path, bytes| {
            agora_platform::write_private(path, bytes)
        });
        // ADR-0067 rung 4: a reverse proxy is trusted only while `<hub dir>/remote-proxy` says so (read again every few seconds).
        let sessions = Arc::new(
            HubSessions::new(Arc::clone(&hub)).with_proxy(Arc::new(
                agora_hub::proxy::ProxyHandle::watch(
                    dir.join(agora_hub::proxy::FILE),
                    agora_platform::open_read_no_follow,
                )
                // ADR-0067 Amendment A, A1: the certificate's names (`tailscale serve`) and `public-url` answer too, one list for all three.
                .with_extra_hosts({
                    let dir = dir.clone();
                    move || crate::remotecmd::names_for_the_proxy(&dir)
                }),
            )),
        );
        if let agora_hub::proxy::Stored::On(t) = crate::remotecmd::read_proxy(&dir) {
            say.out(
                key!("cli-hub-proxy-on"),
                &[("hosts", t.hosts().join(", ").into())],
            );
        }
        // A fresh one-time code for the first sign-in; `agora hub login` makes more.
        let web_code = SignIn::new(hub.store(), Arc::new(Lockout::new()))
            .create_code(server::now_ms())
            .map_err(|_| "could not create a sign-in code".to_string())?;
        let state = Arc::new(ServerState {
            hub,
            support: Support {
                generations: vec![1],
                capabilities: HUB_CAPABILITIES.iter().map(|c| (*c).to_string()).collect(),
                required: vec![],
            },
            ca: Some(ca),
            lockout: Arc::new(Lockout::new()),
            auth: Box::new(ClientTokens {
                file_token: FileToken::new(dir.join("token")),
                sessions: Arc::clone(&sessions),
            }),
            assets: web_assets(o),
            sessions: Some(sessions.clone()),
        });
        // K14: from here a stop request is caught, so the hub can write the audit trail's open minutes before it ends.
        let _ = agora_platform::catch_stop_requests_once();
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        let ran = rt.block_on(async {
            state.hub.start_audit_status_writer();
            let address = o.listen.as_deref().unwrap_or(DEFAULT_LISTEN);
            let listener = bind_listener(address).await.map_err(|e| {
                if e.kind() == std::io::ErrorKind::AddrInUse {
                    addr_in_use.store(true, std::sync::atomic::Ordering::Relaxed);
                    say.text(key!("cli-listen-address-busy"), &[("addr", address.into())])
                } else {
                    e.to_string()
                }
            })?;
            let addr = listener.local_addr().map_err(|e| e.to_string())?;
            sessions.listening_on(addr);
            // ADR-0065, spec section 5b: the hub's certificate names the addresses the hub is reachable at (the `--name` values,
            // `localhost`, the host name, the addresses of its interfaces), from the same CA. It is made again at every
            // `agora pair open` when an address is missing; the listener takes the new one for new connections.
            let leaf = start_leaf(say, &state, &dir, addr.ip(), &o.names)?;
            let acceptor_slot = leaf.slot();
            // ADR-0088 Amendment A: previews get ports of their own, listened on with the same certificate.
            state
                .hub
                .previews()
                .configure(addr, acceptor_slot.clone(), o.preview_ports);
            // ADR-0019 Amendment A decision 3: the releases `agora hub releases add` keeps, handed to nodes and the owner's window; their
            // files are opened without following a link at any folder beneath it (ADR-0142 Amendment B).
            state.hub.keep_releases_in(
                agora_hub::releases::dir_in(&dir),
                agora_platform::open_read_beneath_no_follow,
            );
            // ADR-0019 Amendment C, C1 (t-5509): the hub's own check of the release host (manifest and signature only), unless its
            // `hub-policy.toml` turns it off; the known releases it finds are offered to the owner's window.
            let release_hosts = crate::releasehost::Hosts::in_dir(o.release_url.as_deref(), &dir);
            tokio::spawn(crate::releasecheck::watch(
                Arc::clone(&state.hub),
                dir.clone(),
                release_hosts.clone(),
            ));
            // ADR-0019 Amendment C, C3 step 1 (t-5509): the owner's `ReleaseKeep` keeps a known release as `agora hub releases add`
            // would, under the same pin (`<hub dir>/release-key`, else the key this program carries); the answer has codes only.
            let keep_dir = dir.clone();
            state
                .hub
                .keep_known_releases_with(Arc::new(move |version: &str| {
                    crate::releasecheck::keep_allowed(&keep_dir)?;
                    crate::releasescmd::keep_any(
                        &release_hosts,
                        &keep_dir,
                        version,
                        &keep_dir.join("release-key"),
                    )
                    .map(|_| ())
                    .map_err(crate::releasescmd::KeepError::protocol)
                }));
            // ADR-0019 Amendment C: from here this hub is up, so a database it brought up to date stays; a hub that ends with an error
            // before this puts the one of before back (below). Not said is not served: later writes could be lost otherwise.
            agora_hub::store::raise::stands(&dir.join("hub.db"), env!("CARGO_PKG_VERSION"))
                .map_err(|e| e.to_string())?;
            tokio::spawn(sweep_raised(dir.join("hub.db")));
            // ADR-0019 Amendment C, C3 step 3 (t-5509): under `agora supervise hub` of a release that restarts into an update (it
            // names the program it runs), the owner's `HubRestart` restarts the hub into the release its machine's node put in place,
            // once that program is a kept, verified release newer than this hub; the supervisor waits for `run/hub.version`.
            if let Some(program) = crate::hubrestart::supervised_program() {
                let run_dir = home().join("run");
                let (hub_dir, handoff_dir) = (dir.clone(), run_dir.clone());
                state.hub.restart_with(Arc::new(move || {
                    crate::hubrestart::ready(
                        &program,
                        &hub_dir,
                        &handoff_dir,
                        env!("CARGO_PKG_VERSION"),
                    )
                }));
                // ADR-0019 Amendment D, D2 (t-6297): and the owner's `HubRestartPlain` restarts it into the program it runs, not
                // within two minutes of this start; the supervisor starts it again at once (`run/hub.restart`, D3).
                let (plain_dir, started) = (run_dir.clone(), std::time::Instant::now());
                state.hub.restart_plain_with(Arc::new(move || {
                    crate::hubrestart::plain(
                        &plain_dir,
                        env!("CARGO_PKG_VERSION"),
                        std::process::id(),
                        started.elapsed(),
                    )
                }));
                crate::supervise::say_started(move || {
                    crate::hubrestart::write_started(
                        &run_dir,
                        env!("CARGO_PKG_VERSION"),
                        std::process::id(),
                    )
                });
            }
            watch_remote_names(&dir, &leaf);
            keep_certificates_fresh(&state, &leaf);
            // The hub can pair once it knows the hash of the certificate machines will see; the switch is closed until the owner
            // opens it.
            state.hub.pairing().enable(leaf.hash());
            state
                .hub
                .pairing()
                .provision_names(Arc::clone(&leaf) as Arc<dyn agora_hub::leaf::Provision>);
            let _discovery = start_discovery(&state, &leaf, addr.port());
            // ADR-0086 step 2: what the hub's record names: this machine's name, the names in its certificate a machine can dial
            // (not `localhost`, not a loopback or link-local address) with the port it listens on, and its CA; a hub listening on
            // loopback only names none (t-5296). Read again at each draft, so a certificate made again at `pair
            // open` is followed. The group id is made now if this hub has none.
            if let Some(ca_pem) = state.ca.as_ref().map(|c| c.cert_pem().to_string()) {
                let record_leaf = Arc::clone(&leaf);
                state.hub.set_record_facts(Box::new(move || {
                    Some(agora_hub::hub_record::Facts {
                        name: agora_platform::hostname().unwrap_or_else(|| "agora".to_string()),
                        addresses: hub_record_addresses(&record_leaf.names(), addr),
                        ca_pem: ca_pem.clone(),
                    })
                }));
            }
            let _ = state.hub.group_id();
            // ADR-0067 Amendment A, A2: the owner's window reads how this hub can be reached (`GET /api/reach`), from this folder.
            {
                let reach_dir = dir.clone();
                state.hub.set_reach_source(std::sync::Arc::new(move || {
                    crate::remotecmd::reach_json(&reach_dir)
                }));
            }
            // ADR-0086 Amendment E (t-3558 S4b): the owner's record that turns automatic takeover off, written to the hub folder by
            // `agora hub record --takeover-off` on this machine, is taken from there, also while the hub is paused.
            tokio::spawn(agora_hub::record_offer::watch(
                dir.clone(),
                Arc::clone(&state.hub),
                read_record_offer,
                |path| std::fs::remove_file(path),
                agora_platform::write_private,
            ));
            // Where this hub really listens (a port of its own, or `:0`), for a client on this machine that only has the folder
            // (`agora tui --hub-dir`). Best effort: a client without it falls back to the default address, as before.
            let _ =
                agora_platform::write_private(&dir.join(LISTEN_FILE), addr.to_string().as_bytes());
            if let Some(ca) = &state.ca {
                let (dir, ca_pem) = (dir.clone(), ca.cert_pem().to_string());
                // Enrollment may hold the link guard while waiting for this hub to accept connections.
                let _ = std::thread::Builder::new()
                    .name("local-link-address".into())
                    .spawn(move || {
                        if let Err(e) =
                            crate::frontdoor::update_local_link(&home(), &dir, addr, &ca_pem)
                        {
                            let say = Say(agora_i18n::Catalog::for_locale(
                                &agora_i18n::catalog::locale_from_env(),
                            ));
                            say.err(
                                key!("cli-local-link-address-unsaved"),
                                &[("reason", e.to_string().into())],
                            );
                        }
                    });
            }
            say.out(
                key!("cli-hub-listening"),
                &[
                    ("addr", addr.to_string().into()),
                    ("dir", dir.display().to_string().into()),
                ],
            );
            say.out(
                key!("cli-hub-names"),
                &[("names", leaf.names().join(", ").into())],
            );
            if crate::remotecmd::exposure(addr.ip()).public {
                say.out(key!("remote-public-warning"), &[("cause", "listen".into())]);
            }
            let _tunnels = start_tunnels(say, &dir, addr, &state.hub);
            if has_web {
                say.out(
                    key!("cli-hub-web"),
                    &[("addr", addr.to_string().into()), ("code", web_code.into())],
                );
            }
            // K14: a stop request (SIGTERM, SIGINT, SIGHUP; Windows: the stop event, as `agora down` sets it) ends the hub cleanly: the
            // open minutes of terminal input go into the audit trail first, for at most 2 s, and a second request ends it at once
            // (`catch_stop_requests_once`). Then this hub's tunnels end with it, as `agora down` ends them (RM-08: a hub killed by
            // the signal left its `ssh` processes running until the next start).
            // ADR-0019 Amendment C, C3 step 3 (t-5509): the owner's `HubRestart`, once answered, ends the hub the same clean way, with the
            // update code for its supervisor.
            let flush_hub = Arc::clone(&state.hub);
            let checkpoint_hub = Arc::clone(&state.hub);
            let checkpoint_db = dir.join("hub.db");
            let restart_hub = Arc::clone(&state.hub);
            let ended = tokio::select! {
                () = server::run_slot(listener, state, acceptor_slot) => None,
                () = stop_request() => Some(false),
                () = restart_hub.restart_requested() => Some(true),
            };
            if ended.is_some() {
                let _ = server::flush_audit_rollups_at_stop(
                    flush_hub,
                    std::time::Duration::from_secs(2),
                )
                .await;
                // ADR-0135: a last replay checkpoint, so the next start is short; at most 1 s of a stop, and a write cut short by the
                // process ending leaves the older checkpoint (the file is replaced whole or not at all).
                let _ = tokio::time::timeout(
                    std::time::Duration::from_secs(1),
                    tokio::task::spawn_blocking(move || {
                        agora_hub::replay_watch::at_stop(
                            &checkpoint_hub,
                            &checkpoint_db,
                            agora_platform::write_private,
                        )
                    }),
                )
                .await;
                drop(_tunnels);
                end_left_tunnels(&dir.join(SSH_CHILDREN), true);
            }
            Ok(ended == Some(true))
        });
        // K14 (agent-113's review): the connections' tasks and any blocking write still running get at most 2 s more, so a stop
        // never waits on a slow client or a held store.
        rt.shutdown_timeout(std::time::Duration::from_secs(2));
        // t-5140: the last checkpoint (`TRUNCATE`), after the hub's last commit.
        drop(checkpoint);
        ran
    };
    match run() {
        // The update code (75) tells `agora supervise hub` to start the new program at once (`run/hub.update`).
        Ok(true) => ExitCode::from(agora_node::updates::EXIT_UPDATE as u8),
        Ok(false) => ExitCode::SUCCESS,
        Err(e) => {
            // The release before can start on its own database again, whoever starts it. Some of this hub's tasks may still have it open.
            let left = leave
                .take()
                .map_or(Ok(()), agora_hub::store::raise::Leave::now);
            if let Err(e) =
                left.and_then(|()| agora_hub::store::raise::undo(&dir.join("hub.db")).map(drop))
            {
                agora_hub::log_line!("hub: the database of before could not be put back ({e})");
            }
            // A write that failed because this folder is full, read-only or closed says which folder and what to do.
            let code = crate::storagecheck::say_if_unwritable(say, &dir);
            if code.is_none() {
                say.err(key!("cli-hub-failed"), &[("reason", e.into())]);
            }
            ExitCode::from(code.unwrap_or(
                if addr_in_use.load(std::sync::atomic::Ordering::Relaxed) {
                    EXIT_ADDR_IN_USE
                } else {
                    1
                },
            ))
        }
    }
}

/// Removes the database from before the last raise once its time is over: at the start, then once an hour.
async fn sweep_raised(db: PathBuf) {
    let mut every = tokio::time::interval(std::time::Duration::from_secs(3600));
    loop {
        every.tick().await;
        let db = db.clone();
        let _ = tokio::task::spawn_blocking(move || {
            if let Err(e) = agora_hub::store::raise::sweep(&db, server::now_ms()) {
                agora_hub::log_line!(
                    "hub: the database of before the last update was not removed ({e})"
                );
            }
        })
        .await;
    }
}

/// K14: resolves once a stop request was caught (`agora_platform::catch_stop_requests_once`, set when `agora hub run` starts).
async fn stop_request() {
    // A thread of its own sleeps until the signal (t-13895); without one, a look every 100 ms.
    let (tx, asked) = tokio::sync::oneshot::channel::<()>();
    let watch = std::thread::Builder::new()
        .name("agora-stop-watch".into())
        .spawn(move || {
            while !tx.is_closed() {
                if agora_platform::wait_stop_request(crate::STOP_LOOK) {
                    let _ = tx.send(());
                    return;
                }
            }
        });
    if watch.is_ok() && asked.await.is_ok() {
        return;
    }
    while !agora_platform::stop_requested() {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
}

/// ADR-0086 step 2: the `host:port` a hub record names, from its certificate's names in their order: a name or an address a machine on
/// another host can dial, so not `localhost`, a loopback, unspecified or link-local address (a link-local IPv6 one needs a zone a
/// certificate cannot hold); an IPv6 address in brackets. At most 8.
/// ADR-0086 step 2 (t-5296): the addresses the record of a hub listening on `listen` names. On a loopback address no other machine
/// reaches it and a record never carries a loopback address, so it names none (and the window offers no record to confirm); on any
/// other address, [`record_addresses`] (the names in its certificate another machine can dial).
pub(crate) fn hub_record_addresses(names: &[String], listen: std::net::SocketAddr) -> Vec<String> {
    if listen.ip().is_loopback() {
        return Vec::new();
    }
    record_addresses(names, listen.port())
}

pub(crate) fn record_addresses(names: &[String], port: u16) -> Vec<String> {
    use std::net::IpAddr;
    names
        .iter()
        .filter_map(|n| match n.parse::<IpAddr>() {
            Ok(IpAddr::V4(ip)) if ip.is_loopback() || ip.is_unspecified() || ip.is_link_local() => {
                None
            }
            Ok(IpAddr::V6(ip))
                if ip.is_loopback()
                    || ip.is_unspecified()
                    || (ip.segments()[0] & 0xffc0) == 0xfe80 =>
            {
                None
            }
            Ok(IpAddr::V4(ip)) => Some(format!("{ip}:{port}")),
            Ok(IpAddr::V6(ip)) => Some(format!("[{ip}]:{port}")),
            Err(_) if n.is_empty() || n.eq_ignore_ascii_case("localhost") => None,
            Err(_) => Some(format!("{n}:{port}")),
        })
        .take(agora_protocol::hub_record::MAX_ADDRESSES)
        .collect()
}

/// A leaf for `ca` with the names a hub on `listen` would have: `names`, those `agora remote tailscale` added, the host name and the
/// interfaces' addresses. `persist`: keep `server-cert.pem` in `dir` up to date. Used by `agora hub run` and (ADR-0086 step 3) by
/// `agora hub takeover`, which needs the names its record will list before the hub runs.
pub(crate) fn new_leaf(
    ca: Ca,
    dir: &Path,
    listen: std::net::IpAddr,
    names: &[String],
    persist: bool,
) -> Result<(agora_hub::leaf::Leaf, Option<agora_hub::leaf::NamesFailure>), String> {
    use agora_hub::names::Iface;
    // The names `agora remote tailscale` added (ADR-0067 rung 3) are in the first certificate, and are read again at every issue.
    let mut all_names = names.to_vec();
    for n in crate::remotecmd::saved_names(dir) {
        if !all_names.contains(&n) && all_names.len() < agora_hub::names::MAX_NAMES {
            all_names.push(n);
        }
    }
    // ADR-0184: the certificate-only file remains the public diagnostic copy. A missing or
    // different copy (including an interrupted rotation) forces a fresh pair.
    let pair = dir.join("server-pair.json");
    let file = dir.join("server-cert.pem");
    let cached = if persist {
        (|| {
            let bytes = agora_platform::read_private_file(&pair, 128 * 1024).ok()?;
            let (cert, key): (String, String) = serde_json::from_slice(&bytes).ok()?;
            let published =
                agora_platform::read_small_regular_file_no_follow(&file, 64 * 1024).ok()?;
            (published == cert.as_bytes()).then_some((cert, key))
        })()
    } else {
        None
    };
    agora_hub::leaf::Leaf::start_cached(
        ca,
        all_names,
        listen,
        Box::new(agora_platform::hostname),
        Box::new(|| {
            agora_platform::interface_addresses()
                .map(|v| {
                    v.into_iter()
                        .map(|a| Iface {
                            ip: a.ip,
                            up: a.up,
                            loopback: a.loopback,
                            transient: a.transient,
                        })
                        .collect()
                })
                .map_err(|e| e.to_string())
        }),
        persist.then(|| -> agora_hub::leaf::SavePair {
            Box::new(move |pem, key| {
                let bytes = serde_json::to_vec(&(pem, key))?;
                agora_platform::write_private_durable(&pair, &bytes)?;
                agora_platform::write_private(&file, pem.as_bytes())
            })
        }),
        cached,
    )
}

/// The hub's server certificate and the means to make it again with other names (docs/specs/pairing.md section 5b).
fn start_leaf(
    say: &Say,
    state: &ServerState,
    dir: &Path,
    listen: std::net::IpAddr,
    names: &[String],
) -> Result<Arc<agora_hub::leaf::Leaf>, String> {
    let ca = state.ca.as_ref().ok_or("no certificate authority")?;
    // The leaf signs with its own copy of the CA key, loaded from the same PEM.
    let ca = Ca::from_pem(ca.cert_pem(), &ca.key_pem()).map_err(|e| e.to_string())?;
    let (leaf, failure) = new_leaf(ca, dir, listen, names, true)?;
    if failure.is_some() {
        say.err(key!("cli-hub-names-unlisted"), &[]);
    }
    let remote_dir = dir.to_path_buf();
    let leaf = leaf.with_extra(Box::new(move || crate::remotecmd::saved_names(&remote_dir)));
    // ADR-0086 step 3: after a takeover, the machines' certificates of the CA before are taken for a while (each as the known
    // (serial, key) pair the hub checks), until each renewed from this hub; the certificate round takes that CA out of the TLS layer
    // when the window ends (`certificate_round`), and the hub refuses its certificates after it in any case.
    let leaf = leaf.with_previous_ca(state.hub.previous_ca_kept(), server::now_ms())?;
    Ok(Arc::new(leaf))
}

/// ADR-0085: once at start and then every day, replaces the hub's own server certificate before it ends (when fewer than
/// [`agora_hub::ca::EXPIRY_WARN_DAYS`] days remain: new connections use the new one, open ones are untouched, `server-cert.pem` is
/// rewritten) and revokes the older certificates of machines that connected with a newer one a week ago. The thread lives as long as
/// the process and survives a failure or a panic of one round: it says so on the log at warn level and tries again after a wait that
/// doubles from 5 minutes up to an hour, then returns to daily when a round works. ADR-0086 step 3: while the TLS layer still trusts the
/// CA before a takeover, a round also runs when its window ends, which takes that CA out.
fn keep_certificates_fresh(state: &Arc<ServerState>, leaf: &Arc<agora_hub::leaf::Leaf>) {
    const DAY: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);
    const FIRST_RETRY: std::time::Duration = std::time::Duration::from_secs(5 * 60);
    const LAST_RETRY: std::time::Duration = std::time::Duration::from_secs(60 * 60);
    let (state, leaf) = (Arc::clone(state), Arc::clone(leaf));
    let _ = std::thread::Builder::new()
        .name("certificates".into())
        .spawn(move || {
            let mut retry = FIRST_RETRY;
            loop {
                let round = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    certificate_round(&state, &leaf)
                }));
                let wait = match round {
                    Ok(true) => {
                        retry = FIRST_RETRY;
                        DAY
                    }
                    Ok(false) => {
                        let w = retry;
                        retry = (retry * 2).min(LAST_RETRY);
                        w
                    }
                    Err(_) => {
                        eprintln!("warn: the certificate round panicked; trying again later");
                        let w = retry;
                        retry = (retry * 2).min(LAST_RETRY);
                        w
                    }
                };
                let wait = match leaf.previous_ca_until_ms() {
                    Some(until) => wait.min(std::time::Duration::from_millis(
                        until.saturating_sub(server::now_ms()).max(1000),
                    )),
                    None => wait,
                };
                agora_node::steady_clock::pause(wait);
            }
        });
}

/// One round of [`keep_certificates_fresh`]: `false` when something failed (and was logged).
fn certificate_round(state: &ServerState, leaf: &agora_hub::leaf::Leaf) -> bool {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX));
    let mut ok = true;
    match leaf.renew_if_ending(now, agora_hub::ca::EXPIRY_WARN_DAYS * 24 * 60 * 60) {
        // Pairing in flight is not disturbed: a session froze the hash of the certificate its own connection was shown.
        Ok(true) => state.hub.pairing().enable(leaf.hash()),
        Ok(false) => {}
        Err(e) => {
            eprintln!("warn: the hub's certificate could not be renewed: {e}");
            ok = false;
        }
    }
    // ADR-0086 step 3: the CA before a takeover leaves the TLS layer when its window ends.
    match leaf.forget_previous_ca_if_ended(server::now_ms()) {
        Ok(true) => state.hub.pairing().enable(leaf.hash()),
        Ok(false) => {}
        Err(e) => {
            eprintln!("warn: the hub's certificate without the CA before could not be made: {e}");
            ok = false;
        }
    }
    if let Err(e) = server::revoke_superseded(&state.hub, server::now_ms()) {
        eprintln!("warn: older machine certificates could not be revoked: {e:?}");
        ok = false;
    }
    ok
}

/// Gives the certificate the names `agora remote tailscale` writes while the hub runs: the file is looked at every few seconds, and a
/// change makes the hub issue a new certificate from its own CA (names only ever come from that file, which checks every one). The
/// thread lives as long as the process.
fn watch_remote_names(dir: &Path, leaf: &Arc<agora_hub::leaf::Leaf>) {
    use agora_hub::leaf::Provision;
    let (file, leaf) = (dir.join(crate::remotecmd::NAMES_FILE), Arc::clone(leaf));
    let _ = std::thread::Builder::new()
        .name("remote-names".into())
        .spawn(move || {
            let read = || std::fs::read(&file).ok();
            let mut seen = read();
            loop {
                std::thread::sleep(std::time::Duration::from_secs(3));
                let now = read();
                if now != seen {
                    seen = now;
                    let _ = leaf.provision();
                }
            }
        });
}

/// Answers "is there a hub here?" on the local network while, and only while, the hub is open for pairing (spec section 3). The
/// thread lives as long as the process: `hub_run` returns, and the process ends, only when the hub's listener ends.
fn start_discovery(
    state: &Arc<ServerState>,
    leaf: &Arc<agora_hub::leaf::Leaf>,
    hub_port: u16,
) -> Option<std::thread::JoinHandle<()>> {
    use agora_hub::discovery::{Config, Responder, DISCOVERY_PORT};
    let fingerprint = tls::leaf_hash(state.ca.as_ref()?.cert_pem()).ok()?;
    let leaf = Arc::clone(leaf);
    let find_hub = Arc::clone(&state.hub);
    let responder = Responder::new(Config {
        port: DISCOVERY_PORT,
        bind: std::net::Ipv4Addr::UNSPECIFIED,
        name: Box::new(|| agora_platform::hostname().unwrap_or_else(|| "agora".to_string())),
        hub_port,
        ca_fingerprint: fingerprint,
        version: env!("CARGO_PKG_VERSION"),
        addresses: Box::new(move || leaf.addresses()),
        // ADR-0065 decision 4 (M7.5): IPv6 queries too, on each interface that will join the group.
        ipv6: Some(discovery_ipv6()),
        // ADR-0086 step 3: a machine of this Agora that lost its hub finds it again (`AGORA-FIND1`, tagged with the group key): answered
        // while this hub serves with a record, never after it stepped down.
        find: Some(Box::new(move || {
            if find_hub.superseded().is_some() {
                return None;
            }
            find_hub.hub_record().map(|r| (r.group_id, r.epoch))
        })),
    });
    let state = Arc::clone(state);
    Some(std::thread::spawn(move || loop {
        // A port another hub on this machine holds is not an error worth stopping for: this one stays silent and tries again.
        let _ = responder.sync(state.hub.pairing().is_open());
        std::thread::sleep(std::time::Duration::from_millis(500));
    }))
}

/// A fresh one-time sign-in code from the hub's own store (valid 10 minutes).
pub fn new_login_code(dir: &Path) -> Result<String, String> {
    private_hub_dir(dir)?;
    let db = dir.join("hub.db");
    let store = SqliteStore::open_as_it_is(&db).map_err(|e| e.to_string())?;
    SignIn::new(&store, Arc::new(Lockout::new()))
        .create_code(server::now_ms())
        .map_err(|_| "could not create a sign-in code".to_string())
}

/// `agora hub token rotate` (K15): a new scripts' token in `<hub dir>/token`, written whole (a reader never sees half of it). A running
/// hub takes it at its next check. Live connections using the old token are rechecked every 10 seconds by default. Scripts read the
/// new token from the file.
pub fn hub_token(say: &Say, o: &Opts) -> ExitCode {
    if o.positional.as_slice() != ["rotate"] {
        say.bad_arguments();
        return ExitCode::from(2);
    }
    let path = hub_dir(o).join("token");
    let made = random_token()
        .ok_or_else(|| "no system randomness".to_string())
        .and_then(|t| {
            agora_platform::write_private_durable(&path, t.as_bytes()).map_err(|e| e.to_string())
        });
    match made {
        Ok(()) => {
            say.out(
                key!("cli-hub-token-rotated"),
                &[("file", path.display().to_string().into())],
            );
            ExitCode::SUCCESS
        }
        Err(reason) => {
            say.err(key!("cli-hub-failed"), &[("reason", reason.into())]);
            ExitCode::from(1)
        }
    }
}

/// `agora hub fingerprint`: the SHA-256 of the hub's CA certificate, for the desktop app's first-use check (ADR-0048).
pub fn hub_fingerprint(say: &Say, o: &Opts) -> ExitCode {
    let path = hub_dir(o).join("ca.pem");
    let result = std::fs::read_to_string(&path)
        .map_err(|_| path.display().to_string())
        .and_then(|pem| {
            agora_desktop_tunnel::fingerprint(&pem).map_err(|_| path.display().to_string())
        });
    match result {
        Ok(f) => {
            say.out(key!("cli-hub-fingerprint"), &[("fingerprint", f.into())]);
            ExitCode::SUCCESS
        }
        Err(p) => {
            say.err(key!("cli-hub-failed"), &[("reason", p.into())]);
            ExitCode::from(1)
        }
    }
}

/// The most `agora hub ca` reads: a CA certificate is under 2 KiB, so a file past this is not one.
const CA_MAX_BYTES: u64 = 64 * 1024;

/// Why `agora hub ca` prints nothing.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum CaRefusal {
    Missing,
    NotAFile,
    TooBig,
    NotACertificate,
}

/// The hub's CA certificate (PEM) at `path`, for copying to another computer. Read only and never the key: the file is opened without
/// following a link, must be a regular file of at most [`CA_MAX_BYTES`], and must be exactly one certificate (the check `hub fingerprint`
/// makes) with no private key in it.
pub(crate) fn read_ca(path: &Path) -> Result<String, CaRefusal> {
    use std::io::Read;
    let file = agora_platform::open_read_no_follow(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            CaRefusal::Missing
        } else {
            CaRefusal::NotAFile
        }
    })?;
    let meta = file.metadata().map_err(|_| CaRefusal::NotAFile)?;
    if !meta.is_file() {
        return Err(CaRefusal::NotAFile);
    }
    if meta.len() > CA_MAX_BYTES {
        return Err(CaRefusal::TooBig);
    }
    let mut pem = String::new();
    file.take(CA_MAX_BYTES + 1)
        .read_to_string(&mut pem)
        .map_err(|_| CaRefusal::NotACertificate)?;
    if pem.len() as u64 > CA_MAX_BYTES {
        return Err(CaRefusal::TooBig);
    }
    if pem.contains("PRIVATE KEY") || agora_desktop_tunnel::fingerprint(&pem).is_err() {
        return Err(CaRefusal::NotACertificate);
    }
    Ok(pem)
}

/// `agora hub ca [path]`: the hub's CA certificate, to copy to the computer that runs the desktop app (which asks for it the first time it
/// connects), or with `path` where that file is. Compare `agora hub fingerprint` on both computers.
pub fn hub_ca(say: &Say, o: &Opts) -> ExitCode {
    let path = hub_dir(o).join("ca.pem");
    let want_path = match o.positional.as_slice() {
        [] => false,
        [w] if w == "path" => true,
        _ => {
            say.bad_arguments();
            return ExitCode::from(2);
        }
    };
    if want_path {
        say.out(
            key!("cli-hub-ca-path"),
            &[("path", path.display().to_string().into())],
        );
        return ExitCode::SUCCESS;
    }
    match read_ca(&path) {
        Ok(pem) => {
            crate::out_line(pem.trim_end());
            ExitCode::SUCCESS
        }
        Err(why) => {
            let key = match why {
                CaRefusal::Missing => key!("cli-hub-ca-missing"),
                CaRefusal::NotAFile => key!("cli-hub-ca-not-a-file"),
                CaRefusal::TooBig => key!("cli-hub-ca-too-big"),
                CaRefusal::NotACertificate => key!("cli-hub-ca-not-a-certificate"),
            };
            say.err(key, &[("path", path.display().to_string().into())]);
            ExitCode::from(1)
        }
    }
}

/// `agora hub login`: a one-time code to sign in to the web app (valid 10 minutes).
pub fn hub_login(say: &Say, o: &Opts) -> ExitCode {
    let result = new_login_code(&hub_dir(o));
    match result {
        Ok(code) => {
            say.out(key!("cli-hub-login"), &[("code", code.into())]);
            ExitCode::SUCCESS
        }
        Err(e) => {
            say.err(key!("cli-hub-failed"), &[("reason", e.into())]);
            ExitCode::from(1)
        }
    }
}

/// `agora password set|clear|status` (ADR-0067): the screen password a sign-in from another machine must give. Run on the hub's
/// machine, so no old password is asked. Setting reads the password twice from the terminal with echo off and refuses to read one
/// from a pipe; setting or clearing it signs out every session, and both are in the audit trail.
pub fn password(say: &Say, o: &Opts, op: &str) -> ExitCode {
    use agora_hub::password::{check_new, hash_with, PasswordError, ScreenPassword, ITERATIONS};
    let fail = |e: String| {
        say.err(key!("cli-hub-failed"), &[("reason", e.into())]);
        ExitCode::from(1)
    };
    let dir = hub_dir(o);
    if op == "set" && !std::io::IsTerminal::is_terminal(&std::io::stdin()) {
        say.err(key!("cli-password-needs-terminal"), &[]);
        return ExitCode::from(2);
    }
    if private_hub_dir(&dir).is_err() {
        return fail(dir.display().to_string());
    }
    let store = match SqliteStore::open(&dir.join("hub.db")) {
        Ok(s) => s,
        Err(e) => return fail(e.to_string()),
    };
    let screen = ScreenPassword::new(&store);
    match op {
        "status" => {
            say.out(
                if screen.is_set() {
                    key!("cli-password-on")
                } else {
                    key!("cli-password-off")
                },
                &[],
            );
            ExitCode::SUCCESS
        }
        "clear" => {
            // The check and the clear under the proxy record's lock (ADR-0067 Amendment B): a window's `proxy-on` cannot come between them.
            let _guard = match crate::remotecmd::hold_proxy_changes(say, &dir) {
                Ok(g) => g,
                Err(code) => return code,
            };
            // A path from outside is on: the password stays until `agora remote off` (ADR-0067).
            if let Some(code) = crate::remotecmd::clear_refused(say, &dir) {
                return code;
            }
            commit_password(say, &store, None)
        }
        "set" => {
            // The prompt appears only once echo is off: an answer typed or pasted right after it is never shown.
            let read =
                |prompt: &str| agora_platform::read_secret_line_with_prompt(&say.text(prompt, &[]));
            // Ctrl-C: the terminal is already back to normal; stop as an interrupted program does.
            let stopped = |e: std::io::Error| {
                if e.kind() == std::io::ErrorKind::Interrupted {
                    ExitCode::from(130)
                } else {
                    say.err(key!("cli-password-needs-terminal"), &[]);
                    ExitCode::from(2)
                }
            };
            let first = match read(key!("cli-password-prompt")) {
                Ok(p) => p,
                Err(e) => return stopped(e),
            };
            match check_new(&first) {
                Ok(()) => {}
                Err(PasswordError::TooLong) => {
                    say.err(key!("cli-password-too-long"), &[]);
                    return ExitCode::from(2);
                }
                Err(_) => {
                    say.err(
                        key!("cli-password-too-short"),
                        &[("min", (agora_hub::password::MIN_CHARS as i64).into())],
                    );
                    return ExitCode::from(2);
                }
            }
            let again = match read(key!("cli-password-repeat")) {
                Ok(p) => p,
                Err(e) => return stopped(e),
            };
            if again != first {
                say.err(key!("cli-password-mismatch"), &[]);
                return ExitCode::from(1);
            }
            // Derived before the transaction: the store is never held through 600 000 rounds.
            match hash_with(&first, ITERATIONS) {
                Ok(hashed) => commit_password(say, &store, Some(&hashed)),
                Err(e) => fail(password_reason(say, e)),
            }
        }
        _ => {
            say.usage_error();
            ExitCode::from(2)
        }
    }
}

fn password_reason(say: &Say, e: agora_hub::password::PasswordError) -> String {
    use agora_hub::password::PasswordError;
    match e {
        PasswordError::TooShort => say.text(
            key!("cli-password-too-short"),
            &[("min", (agora_hub::password::MIN_CHARS as i64).into())],
        ),
        PasswordError::TooLong => say.text(key!("cli-password-too-long"), &[]),
        PasswordError::Store(words) => words,
    }
}

/// The store half of `agora password set|clear`: the password becomes `hashed` (or none), every session ends and every passkey added
/// from another machine without the password goes (ADR-0067), in one transaction or not at all (#1029), together with its row in the
/// activity log (t-13611: a password is set also without one, with a warning, and never removed without one). A failure says so and exits 1 with everything as it was.
fn commit_password(say: &Say, store: &SqliteStore, hashed: Option<&str>) -> ExitCode {
    let now = server::now_ms();
    let unsaved = || warn_audit_missing(say);
    let result = match hashed {
        Some(hashed) => {
            agora_hub::password::set_and_sign_out_all(store, hashed, now, Some(&unsaved))
                .map(|revoked| Some((revoked, key!("cli-password-set"))))
        }
        None => agora_hub::password::clear_and_sign_out_all(store, now, Some(&unsaved))
            .map(|revoked| revoked.map(|revoked| (revoked, key!("cli-password-cleared")))),
    };
    match result {
        Ok(Some((revoked, message))) => {
            say.out(message, &[("count", (revoked as i64).into())]);
            ExitCode::SUCCESS
        }
        Ok(None) => {
            say.out(key!("cli-password-off"), &[]);
            ExitCode::SUCCESS
        }
        Err(e) => {
            say.err(
                key!("cli-hub-failed"),
                &[("reason", password_reason(say, e).into())],
            );
            ExitCode::from(1)
        }
    }
}

/// `agora hub remote-helpers on|off|status` (ADR-0119): whether agents may start helpers on other machines of a hub that has people
/// besides the owner. A hub with no people but the owner carries them; the switch is read on every start, so a running hub follows it.
pub fn hub_remote_helpers(say: &Say, o: &Opts) -> ExitCode {
    let op = match o.positional.as_slice() {
        [op] if matches!(op.as_str(), "on" | "off" | "status") => op.as_str(),
        _ => {
            say.bad_arguments();
            return ExitCode::from(2);
        }
    };
    let fail = |e: String| {
        say.err(key!("cli-hub-failed"), &[("reason", e.into())]);
        ExitCode::from(1)
    };
    let dir = hub_dir(o);
    if private_hub_dir(&dir).is_err() {
        return fail(dir.display().to_string());
    }
    let store = match SqliteStore::open(&dir.join("hub.db")) {
        Ok(s) => s,
        Err(e) => return fail(e.to_string()),
    };
    if op == "on" || op == "off" {
        if let Err(e) = agora_hub::users::set_remote_helpers_switch_with_notice(
            &store,
            op == "on",
            server::now_ms(),
            Some(&|| warn_audit_missing(say)),
        ) {
            return fail(e.to_string());
        }
    }
    let solo = match agora_hub::users::Users::new(&store).any() {
        Ok(any) => !any,
        Err(e) => return fail(e.to_string()),
    };
    let on = match agora_hub::users::remote_helpers_switch(&store) {
        Ok(on) => on,
        Err(e) => return fail(e.to_string()),
    };
    say.out(
        match (solo, on) {
            (true, _) => key!("cli-hub-remote-helpers-solo"),
            (false, true) => key!("cli-hub-remote-helpers-on"),
            (false, false) => key!("cli-hub-remote-helpers-off"),
        },
        &[],
    );
    ExitCode::SUCCESS
}

/// ADR-0125: configure opt-in on the hub's own machine. The running hub publishes it once the project is shared.
pub fn hub_task_review(say: &Say, o: &Opts) -> ExitCode {
    let [op, project] = o.positional.as_slice() else {
        say.bad_arguments();
        return ExitCode::from(2);
    };
    if !matches!(op.as_str(), "enable" | "notify-parent")
        || project.is_empty()
        || project.len() > 4096
        || project.chars().any(char::is_control)
    {
        say.bad_arguments();
        return ExitCode::from(2);
    }
    let project = agora_core::fold_project_id(project);
    // t-2417: a folder identity names a board kept on one machine, whose Review is that machine's node policy
    // (`board.local_review`); the hub's setting would say "enabled" and change nothing.
    if op == "enable" && project.starts_with("folder:") {
        say.err(
            key!("cli-hub-task-review-local-board"),
            &[("project", project.as_ref().into())],
        );
        return ExitCode::from(1);
    }
    let dir = hub_dir(o);
    let result = private_hub_dir(&dir)
        .map_err(|e| e.to_string())
        .and_then(|()| SqliteStore::open(&dir.join("hub.db")).map_err(|e| e.to_string()))
        .and_then(|store| {
            if op == "enable" {
                store.enable_task_review(&project)
            } else {
                store.enable_task_parent_notices(&project)
            }
            .map_err(|e| e.to_string())
        });
    if let Err(reason) = result {
        say.err(key!("cli-hub-failed"), &[("reason", reason.into())]);
        return ExitCode::from(1);
    }
    say.out(
        if op == "enable" {
            key!("cli-hub-task-review-enabled")
        } else {
            key!("cli-hub-task-parent-notices-enabled")
        },
        &[("project", project.as_ref().into())],
    );
    ExitCode::SUCCESS
}

/// `agora hub fleet on|off|status` (ADR-0112): whether agents see every machine and agent of a hub that has people besides the owner.
/// A hub with no people but the owner always answers; the switch is kept in the hub's settings and read on every call, so a running
/// hub follows it without a restart.
pub fn hub_fleet(say: &Say, o: &Opts) -> ExitCode {
    let op = match o.positional.as_slice() {
        [op] if matches!(op.as_str(), "on" | "off" | "status") => op.as_str(),
        _ => {
            say.bad_arguments();
            return ExitCode::from(2);
        }
    };
    let fail = |e: String| {
        say.err(key!("cli-hub-failed"), &[("reason", e.into())]);
        ExitCode::from(1)
    };
    let dir = hub_dir(o);
    if private_hub_dir(&dir).is_err() {
        return fail(dir.display().to_string());
    }
    let store = match SqliteStore::open(&dir.join("hub.db")) {
        Ok(s) => s,
        Err(e) => return fail(e.to_string()),
    };
    if op == "on" || op == "off" {
        if let Err(e) = agora_hub::users::set_fleet_switch_with_notice(
            &store,
            op == "on",
            server::now_ms(),
            Some(&|| warn_audit_missing(say)),
        ) {
            return fail(e.to_string());
        }
    }
    let solo = match agora_hub::users::Users::new(&store).any() {
        Ok(any) => !any,
        Err(e) => return fail(e.to_string()),
    };
    let on = match agora_hub::users::fleet_switch(&store) {
        Ok(on) => on,
        Err(e) => return fail(e.to_string()),
    };
    say.out(
        match (solo, on) {
            // The stored switch is said too: once a person is added it decides (F2 of the #1205 review).
            (true, true) => key!("cli-hub-fleet-solo-on"),
            (true, false) => key!("cli-hub-fleet-solo"),
            (false, true) => key!("cli-hub-fleet-on"),
            (false, false) => key!("cli-hub-fleet-off"),
        },
        &[],
    );
    ExitCode::SUCCESS
}

/// `agora hub plugin add FILE | list | remove ID` (ADR-0114 decision 6): the plugins of this hub, installed by its owner on the hub's own
/// machine (no protocol message installs one). A package is checked exactly as a window checks it and kept as it came; the hub never
/// runs it. Each person chooses in the window whether to show it and what it can see. The store is read on every request, so a running
/// hub follows a change without a restart: windows that load next see it. Adding and removing are rows in the audit trail.
pub fn hub_plugin(say: &Say, o: &Opts) -> ExitCode {
    use agora_hub::plugin_package::{Refusal, MAX_PACKAGE_BYTES};
    use agora_hub::plugins::{AddError, Plugins, MAX_PLUGINS};
    let fail = |e: String| {
        say.err(key!("cli-hub-failed"), &[("reason", e.into())]);
        ExitCode::from(1)
    };
    let words: Vec<&str> = o.positional.iter().map(String::as_str).collect();
    if !matches!(words.as_slice(), ["add", _] | ["list"] | ["remove", _]) {
        say.bad_arguments();
        return ExitCode::from(2);
    }
    // A package is read before the hub's database is opened, and only up to its limit.
    let package = match words.as_slice() {
        ["add", file] => {
            use std::io::Read;
            let mut bytes = Vec::new();
            let read = std::fs::File::open(file)
                .and_then(|f| f.take(MAX_PACKAGE_BYTES as u64 + 1).read_to_end(&mut bytes));
            if read.is_err() {
                say.err(
                    key!("cli-hub-plugin-unreadable"),
                    &[("file", (*file).into())],
                );
                return ExitCode::from(1);
            }
            Some(bytes)
        }
        _ => None,
    };
    let dir = hub_dir(o);
    if private_hub_dir(&dir).is_err() {
        return fail(dir.display().to_string());
    }
    let store = match SqliteStore::open(&dir.join("hub.db")) {
        Ok(s) => s,
        Err(e) => return fail(e.to_string()),
    };
    let audit_notice = || warn_audit_missing(say);
    let plugins = Plugins::new(&store).on_missing_audit(&audit_notice);
    let caps_of = |caps: &[String]| {
        if caps.is_empty() {
            "-".to_string()
        } else {
            caps.join(", ")
        }
    };
    match (words.as_slice(), package) {
        (["add", _], Some(bytes)) => {
            match plugins.add(&bytes, env!("CARGO_PKG_VERSION"), server::now_ms()) {
                Ok(a) => {
                    let args = [
                        ("id", a.id.clone().into()),
                        ("name", node_text(&a.name).into()),
                        ("version", a.version.clone().into()),
                        ("capabilities", caps_of(&a.capabilities).into()),
                    ];
                    match &a.replaced {
                        Some(old) => {
                            let mut with = args.to_vec();
                            with.push(("old", old.clone().into()));
                            say.out(key!("cli-hub-plugin-replaced"), &with);
                        }
                        None => say.out(key!("cli-hub-plugin-added"), &args),
                    }
                    ExitCode::SUCCESS
                }
                Err(AddError::Refused(r)) => {
                    let detail = node_text(r.detail.as_deref().unwrap_or(""));
                    let k = match r.code {
                        Refusal::TooLarge => key!("cli-hub-plugin-error-too-large"),
                        Refusal::Format => key!("cli-hub-plugin-error-format"),
                        Refusal::NewerFormat => key!("cli-hub-plugin-error-newer-format"),
                        Refusal::TooMany => key!("cli-hub-plugin-error-too-many"),
                        Refusal::Path => key!("cli-hub-plugin-error-path"),
                        Refusal::Link => key!("cli-hub-plugin-error-link"),
                        Refusal::Type => key!("cli-hub-plugin-error-type"),
                        Refusal::Manifest => key!("cli-hub-plugin-error-manifest"),
                        Refusal::Capability => key!("cli-hub-plugin-error-capability"),
                        Refusal::Unlisted => key!("cli-hub-plugin-error-unlisted"),
                        Refusal::Missing => key!("cli-hub-plugin-error-missing"),
                        Refusal::Hash => key!("cli-hub-plugin-error-hash"),
                        Refusal::Newer => key!("cli-hub-plugin-error-newer"),
                    };
                    say.err(k, &[("detail", detail.into())]);
                    ExitCode::from(1)
                }
                Err(AddError::Full) => {
                    say.err(
                        key!("cli-hub-plugin-full"),
                        &[("limit", (MAX_PLUGINS as i64).into())],
                    );
                    ExitCode::from(1)
                }
                Err(AddError::Store(e)) => fail(e),
            }
        }
        (["list"], _) => match plugins.list() {
            Ok(list) if list.is_empty() => {
                say.out(key!("cli-hub-plugin-none"), &[]);
                ExitCode::SUCCESS
            }
            Ok(list) => {
                for p in list {
                    say.out(
                        key!("cli-hub-plugin-line"),
                        &[
                            ("id", p.plugin_id.into()),
                            ("name", node_text(&p.name).into()),
                            ("version", p.version.into()),
                            ("capabilities", caps_of(&p.capabilities).into()),
                            ("installed", utc(p.installed_ms).into()),
                        ],
                    );
                }
                ExitCode::SUCCESS
            }
            Err(e) => fail(e.to_string()),
        },
        (["remove", id], _) => match plugins.remove(id, server::now_ms()) {
            Ok(true) => {
                say.out(key!("cli-hub-plugin-removed"), &[("id", (*id).into())]);
                ExitCode::SUCCESS
            }
            Ok(false) => {
                say.err(
                    key!("cli-hub-plugin-unknown"),
                    &[("id", node_text(id).into())],
                );
                ExitCode::from(1)
            }
            Err(e) => fail(e.to_string()),
        },
        _ => {
            say.bad_arguments();
            ExitCode::from(2)
        }
    }
}

/// `agora hub user add|list|role|remove|login` (ADR-0049): the people of a team hub and what each may do. A write that went through is
/// then carried to a standby by the running hub, which waits for it (ADR-0086 Amendment C); the exit code stays the write's.
pub fn hub_user(say: &Say, o: &Opts) -> ExitCode {
    use agora_protocol::v1::StandbyFlushAction as A;
    let code = hub_user_write(say, o);
    let action = match o.positional.first().map(String::as_str) {
        Some("add") => Some(A::UserAdd),
        Some("role") => Some(A::UserRole),
        Some("remove") => Some(A::UserRemove),
        Some("grant") => Some(A::UserGrant),
        Some("revoke") => Some(A::UserRevoke),
        _ => None,
    };
    if let (Some(action), true) = (action, code == ExitCode::SUCCESS) {
        standbyflush::after_write(say, &hub_dir(o), action);
    }
    code
}

pub(crate) fn warn_audit_missing(say: &Say) {
    say.err(key!("cli-hub-audit-unsaved"), &[]);
}

fn hub_user_write(say: &Say, o: &Opts) -> ExitCode {
    use agora_hub::users::{Role, Users};
    let fail = |e: String| {
        say.err(key!("cli-hub-failed"), &[("reason", e.into())]);
        ExitCode::from(1)
    };
    let bad = || {
        say.bad_arguments();
        ExitCode::from(2)
    };
    let dir = hub_dir(o);
    if private_hub_dir(&dir).is_err() {
        return fail(dir.display().to_string());
    }
    let store = match SqliteStore::open(&dir.join("hub.db")) {
        Ok(s) => s,
        Err(e) => return fail(e.to_string()),
    };
    let audit_notice = || warn_audit_missing(say);
    let users = Users::new(&store).on_missing_audit(&audit_notice);
    let code_for = |id: &str| {
        SignIn::new(&store, Arc::new(Lockout::new()))
            .create_code_for(Some(id), server::now_ms())
            .map_err(|_| "could not create a sign-in code".to_string())
    };
    // What the hub has heard from its machines, as clients are shown it (a forgotten machine is not offered).
    let view = || {
        agora_hub::projection::View::rebuild(&store)
            .map(|(v, _)| v.shown().into_owned())
            .map_err(|e| e.to_string())
    };
    let folders = || view().map(|v| agora_hub::project_names::folders(&v));
    let words: Vec<&str> = o.positional.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["add", name] => {
            let Some(role) = o.role.as_deref().map_or(Some(Role::Member), Role::parse) else {
                return bad();
            };
            let user = match users.add(name, role, server::now_ms()) {
                Ok(u) => u,
                Err(e) => return fail(e.to_string()),
            };
            match code_for(&user.id) {
                Ok(code) => {
                    say.out(
                        key!("cli-hub-user-added"),
                        &[
                            ("id", user.id.into()),
                            ("role", user.role.as_str().into()),
                            ("code", code.into()),
                        ],
                    );
                    // ADR-0112: with the fleet view on, this person's agents see every project of the hub; say so now. A switch that
                    // cannot be read is warned about too.
                    if agora_hub::users::fleet_switch(&store).unwrap_or(true) {
                        say.err(key!("cli-hub-fleet-user-warning"), &[]);
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => fail(e),
            }
        }
        ["list"] => match users.list() {
            Ok(list) if list.is_empty() => {
                say.out(key!("cli-hub-user-none"), &[]);
                ExitCode::SUCCESS
            }
            Ok(list) => {
                let known = match folders() {
                    Ok(f) => f,
                    Err(e) => return fail(e),
                };
                for u in list {
                    say.out(
                        key!("cli-hub-user-line"),
                        &[
                            ("id", u.id.clone().into()),
                            ("name", u.name.into()),
                            ("role", u.role.as_str().into()),
                        ],
                    );
                    for grant in users.grants_of(&u.id).unwrap_or_default() {
                        let (project, path) = match grant.split_once('/') {
                            Some((node, project)) => {
                                agora_hub::project_names::shown_grant(&known, node, project)
                            }
                            None => (grant, None),
                        };
                        match path {
                            Some(path) => say.out(
                                key!("cli-hub-user-project-path"),
                                &[
                                    ("project", node_text(&project).into()),
                                    ("path", node_text(&path).into()),
                                ],
                            ),
                            None => say.out(
                                key!("cli-hub-user-project"),
                                &[("project", node_text(&project).into())],
                            ),
                        }
                    }
                }
                ExitCode::SUCCESS
            }
            Err(e) => fail(e.to_string()),
        },
        ["role", id, role] => {
            let Some(role) = Role::parse(role) else {
                return bad();
            };
            match users.set_role(id, role) {
                Ok(true) => ExitCode::SUCCESS,
                Ok(false) => {
                    say.err(key!("cli-hub-user-unknown"), &[("id", (*id).into())]);
                    ExitCode::from(1)
                }
                Err(e) => fail(e.to_string()),
            }
        }
        ["projects"] => {
            let list = match folders() {
                Ok(f) => f,
                Err(e) => return fail(e),
            };
            if list.is_empty() {
                say.out(key!("cli-hub-user-projects-none"), &[]);
            }
            for f in &list {
                project_line(say, f, &list, false);
            }
            ExitCode::SUCCESS
        }
        // #904: `MACHINE/PROJECT` or `MACHINE PROJECT`, as the window names them (a folder's full path or the project's id work too).
        [verb @ ("grant" | "revoke"), id, rest @ ..] if !rest.is_empty() && rest.len() <= 2 => {
            let (machine, project) = match rest {
                [both] => match both.split_once('/') {
                    Some((m, p)) if !m.is_empty() && !p.is_empty() => (m, p),
                    _ => return bad(),
                },
                [m, p] if !m.is_empty() && !p.is_empty() => (*m, *p),
                _ => return bad(),
            };
            match users.list() {
                Ok(list) if list.iter().any(|u| u.id == *id) => {}
                Ok(_) => {
                    say.err(key!("cli-hub-user-unknown"), &[("id", (*id).into())]);
                    return ExitCode::from(1);
                }
                Err(e) => return fail(e.to_string()),
            }
            let view = match view() {
                Ok(v) => v,
                Err(e) => return fail(e),
            };
            if *verb == "grant" {
                grant_by_name(say, &users, &view, id, machine, project)
            } else {
                revoke_by_name(say, &users, &view, id, machine, project)
            }
        }
        ["remove", id] => match users.remove(id) {
            Ok(true) => ExitCode::SUCCESS,
            Ok(false) => {
                say.err(key!("cli-hub-user-unknown"), &[("id", (*id).into())]);
                ExitCode::from(1)
            }
            Err(e) => fail(e.to_string()),
        },
        ["login", id] => match users.sign_in_code(id, server::now_ms()) {
            Ok(Some(code)) => {
                say.out(key!("cli-hub-login"), &[("code", code.into())]);
                ExitCode::SUCCESS
            }
            Ok(None) => {
                say.err(key!("cli-hub-user-unknown"), &[("id", (*id).into())]);
                ExitCode::from(1)
            }
            Err(e) => fail(e.to_string()),
        },
        _ => bad(),
    }
}

/// A host name, folder or project name a machine reported, for the owner's terminal: every control or hidden character (a line break
/// too, so one entry cannot pass for two) written as a visible escape, never sent to the terminal as it is.
fn node_text(s: &str) -> String {
    agora_core::text::visible(s)
        .replace('\n', "\\u{a}")
        .replace('\t', "\\u{9}")
}

/// What the owner types for `f` among `all`: `machine/name`, or `machine/<project id>` when another project was reported for the same
/// folder of the same machine (t-940: a folder with its checkout id and with the id its `.agent-project.json` gives), where the name
/// and the folder fit both and only the id tells them apart.
fn typed(f: &agora_hub::project_names::Folder, all: &[agora_hub::project_names::Folder]) -> String {
    let twin = all
        .iter()
        .any(|o| o.machine == f.machine && o.path == f.path && o.project != f.project);
    if twin {
        format!("{}/{}", f.machine, f.project)
    } else {
        f.shown()
    }
}

/// One line of `agora hub user projects` (or of the choice a name that fits several projects gives): what to type, the folder, and the
/// machine's host name where what to type is its id.
fn project_line(
    say: &Say,
    f: &agora_hub::project_names::Folder,
    all: &[agora_hub::project_names::Folder],
    err: bool,
) {
    let args = [
        ("name", node_text(&typed(f, all)).into()),
        ("path", node_text(&f.path).into()),
        ("host", node_text(&f.host).into()),
    ];
    let k = if f.host.is_empty() || f.host == f.machine {
        key!("cli-hub-user-projects-line")
    } else {
        key!("cli-hub-user-projects-line-host")
    };
    if err {
        say.err(k, &args);
    } else {
        say.out(k, &args);
    }
}

/// #904: grants the project the owner named as the window does. An unknown machine or project is refused with a reason and nothing
/// is stored; a name that fits several projects is refused with the folders to choose from.
fn grant_by_name(
    say: &Say,
    users: &agora_hub::users::Users,
    view: &agora_hub::projection::View,
    id: &str,
    machine: &str,
    project: &str,
) -> ExitCode {
    use agora_hub::project_names::{resolve, Resolved};
    match resolve(view, machine, project) {
        Resolved::One { node, project } => match users.grant(id, &node, &project) {
            Ok(true) => ExitCode::SUCCESS,
            Ok(false) => {
                say.err(key!("cli-hub-user-unknown"), &[("id", id.into())]);
                ExitCode::from(1)
            }
            Err(e) => {
                say.err(key!("cli-hub-failed"), &[("reason", e.to_string().into())]);
                ExitCode::from(1)
            }
        },
        Resolved::UnknownMachine => {
            say.err(
                key!("cli-hub-user-unknown-machine"),
                &[("machine", machine.into())],
            );
            ExitCode::from(1)
        }
        Resolved::UnknownProject => {
            say.err(
                key!("cli-hub-user-unknown-project"),
                &[("machine", machine.into()), ("project", project.into())],
            );
            ExitCode::from(1)
        }
        Resolved::Ambiguous(candidates) => {
            ambiguous(say, id, project, &candidates);
            ExitCode::from(1)
        }
    }
}

fn ambiguous(say: &Say, id: &str, project: &str, candidates: &[agora_hub::project_names::Folder]) {
    // The example names the first candidate by its folder, or by its project id where another candidate has that folder too.
    let (machine, path) = candidates
        .first()
        .map(|f| {
            let twin = candidates
                .iter()
                .any(|o| o.machine == f.machine && o.path == f.path && o.project != f.project);
            (
                node_text(&f.machine),
                node_text(if twin { &f.project } else { &f.path }),
            )
        })
        .unwrap_or_default();
    say.err(
        key!("cli-hub-user-ambiguous-project"),
        &[
            ("project", project.into()),
            ("id", id.into()),
            ("machine", machine.into()),
            ("path", path.into()),
        ],
    );
    for f in candidates {
        project_line(say, f, candidates, true);
    }
}

/// #904: takes back a grant named as the window does, or exactly as it is stored: a row an older build stored without checking names
/// no project, and must still be removable.
fn revoke_by_name(
    say: &Say,
    users: &agora_hub::users::Users,
    view: &agora_hub::projection::View,
    id: &str,
    machine: &str,
    project: &str,
) -> ExitCode {
    use agora_hub::project_names::{resolve, Resolved};
    let held = match users.grants_of(id) {
        Ok(g) => g,
        Err(e) => {
            say.err(key!("cli-hub-failed"), &[("reason", e.to_string().into())]);
            return ExitCode::from(1);
        }
    };
    // ADR-0115: a project named in either case of a GitHub, GitLab, Bitbucket or Codeberg path is the one granted.
    let has = |node: &str, project: &str| {
        held.iter().any(|g| {
            g.split_once('/')
                .is_some_and(|(n, p)| n == node && agora_core::same_project(p, project))
        })
    };
    let target = if has(machine, project) {
        Some((machine.to_string(), project.to_string()))
    } else {
        match resolve(view, machine, project) {
            Resolved::One { node, project } if has(&node, &project) => Some((node, project)),
            Resolved::Ambiguous(candidates) => {
                let theirs: Vec<_> = candidates
                    .into_iter()
                    .filter(|f| has(&f.node, &f.project))
                    .collect();
                let distinct: std::collections::BTreeSet<_> =
                    theirs.iter().map(|f| (&f.node, &f.project)).collect();
                if distinct.len() > 1 {
                    ambiguous(say, id, project, &theirs);
                    return ExitCode::from(1);
                }
                theirs.first().map(|f| (f.node.clone(), f.project.clone()))
            }
            _ => None,
        }
    };
    let Some((node, stored)) = target else {
        say.err(
            key!("cli-hub-user-not-granted"),
            &[
                ("id", id.into()),
                ("project", format!("{machine}/{project}").into()),
            ],
        );
        return ExitCode::from(1);
    };
    match users.revoke(id, &node, &stored) {
        Ok(_) => ExitCode::SUCCESS,
        Err(e) => {
            say.err(key!("cli-hub-failed"), &[("reason", e.to_string().into())]);
            ExitCode::from(1)
        }
    }
}

/// `agora hub metrics-token create NAME [--expires DAYS] | list | revoke NAME` (ADR-0076): tokens that can only read `GET /api/metrics`.
/// The token is shown once, by `create`; `list` never shows one. The hub looks a token up at every scrape, so `revoke` ends it at its
/// next use without a restart.
pub fn hub_metrics_token(say: &Say, o: &Opts) -> ExitCode {
    use agora_hub::metrics_token::{MetricsTokens, TokenError};
    let fail = |e: String| {
        say.err(key!("cli-hub-failed"), &[("reason", e.into())]);
        ExitCode::from(1)
    };
    let bad = || {
        say.bad_arguments();
        ExitCode::from(2)
    };
    let words: Vec<&str> = o.positional.iter().map(String::as_str).collect();
    // Arguments first, so a wrong command line never creates the hub folder.
    if !matches!(words.as_slice(), ["create", _] | ["list"] | ["revoke", _])
        || (o.expires.is_some() && words.first() != Some(&"create"))
        || o.expires == Some(0)
    {
        return bad();
    }
    let dir = hub_dir(o);
    if private_hub_dir(&dir).is_err() {
        return fail(dir.display().to_string());
    }
    let store = match SqliteStore::open(&dir.join("hub.db")) {
        Ok(s) => s,
        Err(e) => return fail(e.to_string()),
    };
    let audit_notice = || warn_audit_missing(say);
    let tokens = MetricsTokens::new(&store).on_missing_audit(&audit_notice);
    let now = server::now_ms();
    match words.as_slice() {
        ["create", name] => {
            let expires = o
                .expires
                .map(|days| now.saturating_add(days.saturating_mul(86_400_000)));
            match tokens.create(name, now, expires) {
                Ok(token) => {
                    say.out(
                        key!("cli-metrics-token-created"),
                        &[("name", (*name).into()), ("token", token.into())],
                    );
                    ExitCode::SUCCESS
                }
                Err(TokenError::BadName) => {
                    say.err(key!("cli-metrics-token-bad-name"), &[]);
                    ExitCode::from(2)
                }
                Err(TokenError::Exists) => {
                    say.err(
                        key!("cli-metrics-token-exists"),
                        &[("name", (*name).into())],
                    );
                    ExitCode::from(1)
                }
                Err(TokenError::Store(e)) => fail(e),
            }
        }
        ["list"] => match tokens.list() {
            Ok(list) if list.is_empty() => {
                say.out(key!("cli-metrics-token-none"), &[]);
                ExitCode::SUCCESS
            }
            Ok(list) => {
                for t in list {
                    let used = if t.last_used_ms == 0 {
                        say.text(key!("cli-metrics-token-never-used"), &[])
                    } else {
                        utc(t.last_used_ms)
                    };
                    let expires = if t.expires_ms == 0 {
                        say.text(key!("cli-metrics-token-no-expiry"), &[])
                    } else {
                        utc(t.expires_ms)
                    };
                    let state = if t.revoked_ms > 0 {
                        say.text(key!("cli-metrics-token-state-revoked"), &[])
                    } else if t.expires_ms > 0 && t.expires_ms <= now {
                        say.text(key!("cli-metrics-token-state-expired"), &[])
                    } else {
                        String::new()
                    };
                    say.out(
                        key!("cli-metrics-token-line"),
                        &[
                            ("name", t.name.clone().into()),
                            ("created", utc(t.created_ms).into()),
                            ("used", used.into()),
                            ("expires", expires.into()),
                            ("state", state.into()),
                        ],
                    );
                }
                ExitCode::SUCCESS
            }
            Err(TokenError::Store(e)) => fail(e),
            Err(_) => bad(),
        },
        ["revoke", name] => match tokens.revoke(name, now) {
            Ok(true) => {
                say.out(
                    key!("cli-metrics-token-revoked"),
                    &[("name", (*name).into())],
                );
                ExitCode::SUCCESS
            }
            Ok(false) => {
                say.err(
                    key!("cli-metrics-token-unknown"),
                    &[("name", (*name).into())],
                );
                ExitCode::from(1)
            }
            Err(_) => fail("store".into()),
        },
        _ => bad(),
    }
}

/// ADR-0086 Amendment E (t-3558 S3): the record's takeover part under `agora hub record`.
fn takeover_lines(
    say: &Say,
    r: &agora_protocol::v1::HubRecord,
    signer_key: Option<&[u8]>,
    now_ms: u64,
) {
    for line in takeover_text(say, r, signer_key, now_ms) {
        crate::out_line(&line);
    }
}

/// [`takeover_lines`]' text: on until its end, with the owner's list in order, or off and why; nothing for a record without a part.
fn takeover_text(
    say: &Say,
    r: &agora_protocol::v1::HubRecord,
    signer_key: Option<&[u8]>,
    now_ms: u64,
) -> Vec<String> {
    use agora_hub::hub_record::{has_takeover_part, takeover_in_force};
    if !has_takeover_part(r) {
        return Vec::new();
    }
    let until: agora_i18n::Arg = utc(r.auto_takeover_until_ms).into();
    let Some(part) = takeover_in_force(r, signer_key, now_ms) else {
        let reason = if r.auto_takeover_until_ms <= now_ms {
            "ended"
        } else {
            "unconfirmed"
        };
        return vec![say.text(
            key!("cli-hub-record-takeover-off"),
            &[("reason", reason.into()), ("until", until)],
        )];
    };
    let count = |n: usize| i64::try_from(n).unwrap_or(i64::MAX);
    let mut lines = vec![say.text(
        key!("cli-hub-record-takeover"),
        &[
            ("until", until),
            ("machines", count(part.machines()).into()),
            ("majority", count(part.majority()).into()),
        ],
    )];
    for (i, m) in r.takeover_members.iter().enumerate() {
        lines.push(say.text(
            key!("cli-hub-record-takeover-member"),
            &[
                ("position", count(i + 1).into()),
                (
                    "machine",
                    agora_node::device_trust::shown(&m.node_id, 128).into(),
                ),
                (
                    "role",
                    if m.candidate { "candidate" } else { "voter" }.into(),
                ),
            ],
        ));
    }
    lines
}

/// A moment as people read it in a terminal: `2026-11-13 14:02 UTC` (the hub's and the node's clocks are both UTC-agnostic).
pub(crate) fn utc(ms: u64) -> String {
    let secs = ms / 1000;
    let (h, m) = ((secs % 86_400) / 3600, (secs % 3600) / 60);
    let (y, mo, d) = agora_platform::utc_date(secs);
    format!("{y:04}-{mo:02}-{d:02} {h:02}:{m:02} UTC")
}

/// `agora hub devices`: every registered device (ADR-0061) with its fingerprint, the person it belongs to, and when it was registered
/// and last used. These are candidates: a machine trusts one only when its owner says so there, or a trusted device endorses it.
pub fn hub_devices(say: &Say, o: &Opts) -> ExitCode {
    let dir = hub_dir(o);
    // `agora hub devices forget ID`: a revoked device leaves the list (its revocations stay, so machines keep refusing it).
    if let [verb, id] = o.positional.as_slice() {
        if verb != "forget" {
            say.bad_arguments();
            return ExitCode::from(2);
        }
        let done = SqliteStore::open(&dir.join("hub.db"))
            .map_err(|e| e.to_string())
            .and_then(|store| {
                agora_hub::devices::Devices::new(&store)
                    .forget(id)
                    .map_err(|e| e.code.as_str().to_string())
            });
        return match done {
            Ok(true) => {
                say.out(
                    key!("cli-hub-device-forgotten"),
                    &[("id", id.clone().into())],
                );
                // ADR-0086 Amendment C: the running hub carries the forgetting to a standby and waits for it.
                standbyflush::after_write(
                    say,
                    &dir,
                    agora_protocol::v1::StandbyFlushAction::DeviceForget,
                );
                ExitCode::SUCCESS
            }
            Ok(false) => {
                say.err(
                    key!("cli-hub-device-not-forgotten"),
                    &[("id", id.clone().into())],
                );
                ExitCode::from(1)
            }
            Err(e) => {
                say.err(key!("cli-hub-failed"), &[("reason", e.into())]);
                ExitCode::from(1)
            }
        };
    }
    if !o.positional.is_empty() {
        say.bad_arguments();
        return ExitCode::from(2);
    }
    let list = SqliteStore::open(&dir.join("hub.db"))
        .map_err(|e| e.to_string())
        .and_then(|store| {
            agora_hub::devices::Devices::new(&store)
                .list_all()
                .map_err(|e| e.code.as_str().to_string())
        });
    match list {
        Ok(list) if list.is_empty() => {
            say.out(key!("cli-hub-devices-none"), &[]);
            ExitCode::SUCCESS
        }
        Ok(list) => {
            for d in list {
                let state = if d.revoked_ms > 0 {
                    say.text(key!("cli-device-state-revoked"), &[])
                } else if d.approval_asked_ms > 0 {
                    say.text(key!("cli-device-state-waiting"), &[])
                } else {
                    String::new()
                };
                say.out(
                    key!("cli-hub-device-line"),
                    &[
                        ("name", d.name.clone().into()),
                        (
                            "fingerprint",
                            agora_hub::devices::fingerprint(&d.public_key).into(),
                        ),
                        ("id", d.device_id.clone().into()),
                        ("user", d.user_id.clone().into()),
                        ("created", utc(d.created_ms).into()),
                        ("used", utc(d.last_used_ms).into()),
                        ("state", state.into()),
                    ],
                );
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            say.err(key!("cli-hub-failed"), &[("reason", e.into())]);
            ExitCode::from(1)
        }
    }
}

/// `agora hub audit export [--since MS] [--who ID]`: the audit trail (ADR-0049) as JSON lines on standard output, oldest first.
pub fn hub_audit(say: &Say, o: &Opts) -> ExitCode {
    let args: Vec<&str> = o.positional.iter().map(String::as_str).collect();
    if let ["verify", rest @ ..] = args.as_slice() {
        return hub_audit_verify(say, o, rest);
    }
    if args != ["export"] {
        say.bad_arguments();
        return ExitCode::from(2);
    }
    let dir = hub_dir(o);
    let rows = SqliteStore::open(&dir.join("hub.db"))
        .map_err(|e| e.to_string())
        .and_then(|store| {
            agora_hub::audit::Audit::new(&store)
                .list(o.since.unwrap_or(0), o.who.as_deref(), usize::MAX / 2)
                .map_err(|e| e.to_string())
        });
    match rows {
        Ok(rows) => {
            for e in rows {
                if !crate::out_line(&agora_hub::audit::json_line(&e)) {
                    break;
                }
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            say.err(key!("cli-hub-failed"), &[("reason", e.into())]);
            ExitCode::from(1)
        }
    }
}

/// `agora hub audit verify [SEQ:HEX] [--allow-unlinked]`: ADR-0086 Amendment B. Checks the audit hash chain of this hub's database, read
/// only, link by link, and says its last link (`SEQ:HEX`, to keep elsewhere); with a head seen before, whether it is still on the chain.
/// Rows adopted late are listed every time. Rows or outcomes written without a link (an older Agora during an update, or a forgery) fail
/// the check with their ids unless `--allow-unlinked`. Exit codes: 0 the chain holds (and the head is on it); 1 it does not (a break, rows
/// without a link, or the head not on it); 2 a malformed head or wrong arguments; 3 the file cannot be read (missing, locked, damaged).
fn hub_audit_verify(say: &Say, o: &Opts, rest: &[&str]) -> ExitCode {
    use agora_hub::audit_chain::{self as chain, Break};
    use agora_i18n::Arg;
    let head = match rest {
        [] => None,
        [text] => match chain::parse_head(text) {
            Some(h) => Some(h),
            None => {
                say.err(key!("cli-audit-chain-head-invalid"), &[]);
                return ExitCode::from(2);
            }
        },
        _ => {
            say.bad_arguments();
            return ExitCode::from(2);
        }
    };
    let path = hub_dir(o).join("hub.db");
    if !path.exists() {
        say.err(key!("cli-audit-chain-io"), &[]);
        return ExitCode::from(3);
    }
    // At most this many row ids in one line; the count says the rest.
    const SHOWN_IDS: usize = 50;
    let ids = |list: &[i64]| -> Arg {
        let mut text = list
            .iter()
            .take(SHOWN_IDS)
            .map(i64::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        if list.len() > SHOWN_IDS {
            text.push_str(", …");
        }
        text.into()
    };
    let count = |n: usize| Arg::Num(i64::try_from(n).unwrap_or(i64::MAX));
    match chain::verify_file(&path, head) {
        Ok((report, held)) => {
            match report.head {
                Some((seq, hash)) => say.out(
                    key!("cli-audit-chain-whole"),
                    &[
                        ("links", Arg::Num(report.links)),
                        ("head", chain::head_text(seq, &hash).into()),
                    ],
                ),
                None => say.out(key!("cli-audit-chain-empty"), &[]),
            }
            if !report.late_rows.is_empty() {
                say.out(
                    key!("cli-audit-chain-late"),
                    &[
                        ("count", count(report.late_rows.len())),
                        ("ids", ids(&report.late_rows)),
                    ],
                );
            }
            let mut ok = true;
            for (list, id) in [
                (&report.unlinked, key!("cli-audit-chain-unlinked")),
                (
                    &report.settled_unlinked,
                    key!("cli-audit-chain-settled-unlinked"),
                ),
            ] {
                if !list.is_empty() {
                    let args = [("count", count(list.len())), ("ids", ids(list))];
                    if o.allow_unlinked {
                        say.out(id, &args);
                    } else {
                        say.err(id, &args);
                        ok = false;
                    }
                }
            }
            if !ok {
                say.err(key!("cli-audit-chain-unlinked-fails"), &[]);
            }
            match (head, held) {
                (Some((seq, hash)), Some(true)) => {
                    say.out(
                        key!("cli-audit-chain-holds"),
                        &[("head", chain::head_text(seq, &hash).into())],
                    );
                }
                (Some((seq, hash)), _) => {
                    say.err(
                        key!("cli-audit-chain-not-held"),
                        &[("head", chain::head_text(seq, &hash).into())],
                    );
                    ok = false;
                }
                (None, _) => {}
            }
            if ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        Err(Break::Io) => {
            say.err(key!("cli-audit-chain-io"), &[]);
            ExitCode::from(3)
        }
        Err(b) => {
            let (id, args): (&str, Vec<(&str, Arg)>) = match b {
                Break::Io | Break::NoChain => (key!("cli-audit-chain-none"), vec![]),
                Break::ChainMissing => (key!("cli-audit-chain-break-table"), vec![]),
                Break::TrailReshaped => (key!("cli-audit-chain-break-trail"), vec![]),
                Break::Malformed { seq } => (
                    key!("cli-audit-chain-break-malformed"),
                    vec![("seq", Arg::Num(seq))],
                ),
                Break::Order { seq } => (
                    key!("cli-audit-chain-break-order"),
                    vec![("seq", Arg::Num(seq))],
                ),
                Break::Hash { seq, audit_id } => (
                    key!("cli-audit-chain-break-hash"),
                    vec![("seq", Arg::Num(seq)), ("row", Arg::Num(audit_id))],
                ),
                Break::MissingRow { seq, audit_id } => (
                    key!("cli-audit-chain-break-missing"),
                    vec![("seq", Arg::Num(seq)), ("row", Arg::Num(audit_id))],
                ),
                Break::Sequence { seq, audit_id } => (
                    key!("cli-audit-chain-break-sequence"),
                    vec![("seq", Arg::Num(seq)), ("row", Arg::Num(audit_id))],
                ),
                Break::Changed { audit_id } => (
                    key!("cli-audit-chain-break-changed"),
                    vec![("row", Arg::Num(audit_id))],
                ),
                Break::Unlinked { audit_id } => (
                    key!("cli-audit-chain-break-unlinked"),
                    vec![("row", Arg::Num(audit_id))],
                ),
            };
            say.err(id, &args);
            ExitCode::from(1)
        }
    }
}

/// `agora hub prices update [--url URL] | set MODEL INPUT OUTPUT [CACHE_READ [CACHE_WRITE]] | unset MODEL | auto on [--url URL] | auto
/// off | show`: the price table (ADR-0021, ADR-0033; [`crate::pricefeed`]). `update` fetches the catalog once; `set` and `unset` edit the
/// owner's overrides (USD per million tokens), which win over the catalog; `auto` turns the hub's daily fetch on or off; `show` says
/// what the hub prices with. A running hub takes each change within a few seconds.
pub fn hub_prices(say: &Say, o: &Opts) -> ExitCode {
    use crate::pricefeed as pf;
    let dir = hub_dir(o);
    let args: Vec<&str> = o.positional.iter().map(String::as_str).collect();
    let usage = || {
        say.bad_arguments();
        ExitCode::from(2)
    };
    let overrides_failed = |e: pf::OverrideError| {
        let (id, args): (&str, Vec<(&str, crate::Arg)>) = match e {
            pf::OverrideError::Unreadable => (
                key!("cli-hub-prices-overrides-unreadable"),
                vec![(
                    "file",
                    dir.join(pf::OVERRIDES_FILE).display().to_string().into(),
                )],
            ),
            pf::OverrideError::BadModel => (key!("cli-hub-prices-bad-model"), vec![]),
            pf::OverrideError::BadPrice => (key!("cli-hub-prices-bad-price"), vec![]),
            pf::OverrideError::TooMany => (
                key!("cli-hub-prices-too-many"),
                vec![("count", (pf::MAX_OVERRIDES as i64).into())],
            ),
            pf::OverrideError::Store(reason) => (
                key!("cli-hub-prices-store-failed"),
                vec![("reason", reason.into())],
            ),
        };
        say.err(id, &args);
        ExitCode::from(1)
    };
    match args.as_slice() {
        ["update"] => {
            if let Err(e) = private_hub_dir(&dir) {
                say.err(key!("cli-hub-prices-store-failed"), &[("reason", e.into())]);
                return ExitCode::from(1);
            }
            let get = |u: &agora_hub::deliver::Url, max: usize| agora_hub::deliver::get(u, max);
            // Asked for by the owner: a smaller catalog (a mirror of a few models) is theirs to choose, so no floor.
            match pf::update(&dir, o.url.as_deref().unwrap_or(pf::CATALOG_URL), 0, &get) {
                Ok(n) => {
                    say.out(
                        key!("cli-hub-prices-updated"),
                        &[("count", (n as i64).into())],
                    );
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    say_fetch_error(say, &e);
                    ExitCode::from(1)
                }
            }
        }
        ["set", model, input, output, rest @ ..] if rest.len() <= 2 => {
            let parsed: Option<Vec<f64>> = [*input, *output]
                .into_iter()
                .chain(rest.iter().copied())
                .map(pf::parse_price)
                .collect();
            let Some(p) = parsed else {
                return overrides_failed(pf::OverrideError::BadPrice);
            };
            let usd = [
                p[0],
                p[1],
                p.get(2).copied().unwrap_or(0.0),
                p.get(3).copied().unwrap_or(0.0),
            ];
            if let Err(e) = private_hub_dir(&dir) {
                return overrides_failed(pf::OverrideError::Store(e));
            }
            match pf::set_override(&dir, model, usd) {
                Ok(()) => {
                    say.out(key!("cli-hub-prices-set"), &[("model", (*model).into())]);
                    ExitCode::SUCCESS
                }
                Err(e) => overrides_failed(e),
            }
        }
        ["unset", model] => match pf::unset_override(&dir, model) {
            Ok(true) => {
                say.out(key!("cli-hub-prices-unset"), &[("model", (*model).into())]);
                ExitCode::SUCCESS
            }
            Ok(false) => {
                say.err(
                    key!("cli-hub-prices-no-override"),
                    &[("model", (*model).into())],
                );
                ExitCode::from(1)
            }
            Err(e) => overrides_failed(e),
        },
        ["auto", "on"] => {
            let url = o.url.as_deref();
            if url.is_some_and(|u| agora_hub::deliver::Url::parse(u).is_none()) {
                say_fetch_error(say, &pf::FetchError::Address);
                return ExitCode::from(2);
            }
            let set = private_hub_dir(&dir)
                .and_then(|()| pf::set_auto(&dir, Some(url)).map_err(|e| e.to_string()));
            match set {
                Ok(()) => {
                    say.out(
                        key!("cli-hub-prices-auto-on"),
                        &[("url", url.unwrap_or(pf::CATALOG_URL).into())],
                    );
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    say.err(key!("cli-hub-prices-store-failed"), &[("reason", e.into())]);
                    ExitCode::from(1)
                }
            }
        }
        ["auto", "off"] => match pf::set_auto(&dir, None) {
            Ok(()) => {
                say.out(key!("cli-hub-prices-auto-off"), &[]);
                ExitCode::SUCCESS
            }
            Err(e) => {
                say.err(
                    key!("cli-hub-prices-store-failed"),
                    &[("reason", e.to_string().into())],
                );
                ExitCode::from(1)
            }
        },
        ["show"] => prices_show(say, &dir),
        _ => usage(),
    }
}

fn say_fetch_error(say: &Say, e: &crate::pricefeed::FetchError) {
    use crate::pricefeed::FetchError as F;
    match e {
        F::Address => say.err(key!("cli-hub-prices-bad-url"), &[]),
        F::Unreachable(reason) | F::Store(reason) => say.err(
            key!("cli-hub-prices-failed"),
            &[("reason", reason.clone().into())],
        ),
        F::Status(s) => say.err(
            key!("cli-hub-prices-status"),
            &[("status", i64::from(*s).into())],
        ),
        F::NotCatalog => say.err(key!("cli-hub-prices-not-catalog"), &[]),
        F::Shrunk { got, floor } => say.err(
            key!("cli-hub-prices-shrunk"),
            &[
                ("count", (*got as i64).into()),
                ("floor", (*floor as i64).into()),
            ],
        ),
    }
}

/// `agora hub prices show`: where the prices come from, whether the hub fetches them by itself and how its last fetch went, and the
/// owner's overrides.
fn prices_show(say: &Say, dir: &Path) -> ExitCode {
    use crate::pricefeed as pf;
    let loaded = pf::load(dir);
    let count = (if loaded.fetched_len == 0 {
        loaded.catalog.len()
    } else {
        loaded.fetched_len
    } as i64)
        .into();
    if loaded.at_ms == 0 {
        say.out(key!("cli-hub-prices-show-bundled"), &[("count", count)]);
    } else {
        say.out(
            key!("cli-hub-prices-show-refreshed"),
            &[("count", count), ("at", utc(loaded.at_ms).into())],
        );
    }
    match pf::auto_url(dir) {
        None => say.out(key!("cli-hub-prices-show-auto-off"), &[]),
        Some(url) => {
            say.out(key!("cli-hub-prices-show-auto-on"), &[("url", url.into())]);
            if let Some(st) = pf::read_status(dir) {
                let at = utc(st["at_ms"].as_u64().unwrap_or(0));
                if st["ok"].as_bool() == Some(true) {
                    say.out(key!("cli-hub-prices-show-last-ok"), &[("at", at.into())]);
                } else {
                    say.out(
                        key!("cli-hub-prices-show-last-failed"),
                        &[
                            ("at", at.into()),
                            (
                                "code",
                                st["error"].as_str().unwrap_or("").to_string().into(),
                            ),
                        ],
                    );
                }
            }
        }
    }
    match pf::overrides(dir) {
        Ok(list) if list.is_empty() => say.out(key!("cli-hub-prices-show-no-overrides"), &[]),
        Ok(list) => {
            for (model, p) in list {
                match p {
                    Some([i, o, cr, cw]) => say.out(
                        key!("cli-hub-prices-show-override"),
                        &[
                            ("model", model.into()),
                            ("input", i.to_string().into()),
                            ("output", o.to_string().into()),
                            ("cache_read", cr.to_string().into()),
                            ("cache_write", cw.to_string().into()),
                        ],
                    ),
                    None => say.out(
                        key!("cli-hub-prices-show-override-bad"),
                        &[("model", model.into())],
                    ),
                }
            }
        }
        Err(_) => say.err(
            key!("cli-hub-prices-overrides-unreadable"),
            &[(
                "file",
                dir.join(pf::OVERRIDES_FILE).display().to_string().into(),
            )],
        ),
    }
    ExitCode::SUCCESS
}

/// Starts the SSH tunnels listed in `<hub dir>/ssh-machines` (ADR-0032) and keeps `<hub dir>/ssh-status` up to date.
fn start_tunnels(
    say: &Say,
    dir: &Path,
    listen: std::net::SocketAddr,
    serving: &Arc<agora_hub::hub::Hub>,
) -> Option<agora_hub::ssh::Dialer> {
    use agora_hub::ssh::{parse_machines, Backoff, Dialer};
    let file = dir.join("ssh-machines");
    let text = std::fs::read_to_string(&file);
    let (machines, skipped) = parse_machines(text.as_deref().unwrap_or_default());
    let held: Vec<&str> = machines.iter().map(|m| m.name.as_str()).collect();
    if let Err(e) = serving.settle_ssh_tunnels(&held, server::now_ms()) {
        agora_hub::log_line!("ssh.reasons_unsettled[reason={e:?}]");
    }
    text.ok()?;
    let name = file.display().to_string();
    if skipped > 0 {
        say.err(
            key!("cli-hub-ssh-skipped"),
            &[
                ("count", (skipped as i64).into()),
                ("file", name.clone().into()),
            ],
        );
    }
    if machines.is_empty() {
        return None;
    }
    say.out(
        key!("cli-hub-ssh-started"),
        &[
            ("count", (machines.len() as i64).into()),
            ("file", name.into()),
        ],
    );
    // The hub dials itself on loopback when it listens on every address.
    let ip = if listen.ip().is_unspecified() {
        std::net::Ipv4Addr::LOCALHOST.into()
    } else {
        listen.ip()
    };
    let hub = std::net::SocketAddr::new(ip, listen.port()).to_string();
    let status = dir.join("ssh-status");
    let states: std::sync::Mutex<std::collections::BTreeMap<String, String>> = Default::default();
    let program = std::env::var("AGORA_SSH").unwrap_or_else(|_| "ssh".into());
    // mac/agent-40 (RM-08): a hub ended by a signal never drops its tunnels, so their `ssh` processes outlive it and keep the far port.
    // Each one is recorded (`ssh-children`: machine, process id and start time) and what a hub before this one left is ended first,
    // only a process whose start time is still the recorded one (never another that took its id).
    let children = dir.join(SSH_CHILDREN);
    end_left_tunnels(&children, false);
    // The file's first line names the hub that records it, so a second hub started on this folder by mistake does not end this one's
    // tunnels (agent-86's review): `hub <pid> <start>`.
    let owner = format!(
        "hub {} {}\n",
        std::process::id(),
        agora_platform::process_start_time(std::process::id()).unwrap_or(0)
    );
    let live: Arc<std::sync::Mutex<std::collections::BTreeMap<String, (u32, u64)>>> =
        Default::default();
    let on_child = {
        let (live, children) = (Arc::clone(&live), children.clone());
        Arc::new(move |name: &str, pid: Option<u32>| {
            let mut m = live.lock().unwrap_or_else(|e| e.into_inner());
            match pid.and_then(|p| agora_platform::process_start_time(p).map(|t| (p, t))) {
                Some(entry) => {
                    m.insert(name.to_string(), entry);
                }
                None => {
                    m.remove(name);
                }
            }
            let all: String = m
                .values()
                .map(|(pid, start)| format!("{pid} {start}\n"))
                .collect();
            let _ = agora_platform::write_private(&children, format!("{owner}{all}").as_bytes());
        })
    };
    let written = on_child_state(
        status,
        states,
        say.0.clone(),
        machines.iter().map(|m| (m.name.clone(), m.port)).collect(),
    );
    Some(Dialer::start_watched(
        machines.clone(),
        &hub,
        &program,
        Backoff::default(),
        tunnel_reasons(Arc::clone(serving), &machines, written),
        on_child,
    ))
}

/// The tunnels' `ssh` processes this hub runs: a first line `hub <pid> <start>` naming the hub, then one `pid start` line each (see
/// [`start_tunnels`]).
pub(crate) const SSH_CHILDREN: &str = "ssh-children";

/// Ends the tunnel processes a hub before this one recorded in `file` and left running, then forgets them. While the hub that
/// recorded them still runs (another hub on the same folder), nothing is ended, unless `stopping` says the caller has just stopped
/// that hub (`agora down`). Each process is ended only while its start time is the recorded one.
pub(crate) fn end_left_tunnels(file: &Path, stopping: bool) {
    let Ok(text) = std::fs::read_to_string(file) else {
        return;
    };
    let pair = |line: &str| {
        let mut w = line.split_whitespace();
        match (
            w.next().map(str::parse::<u32>),
            w.next().map(str::parse::<u64>),
        ) {
            (Some(Ok(pid)), Some(Ok(start))) => Some((pid, start)),
            _ => None,
        }
    };
    let mut lines = text.lines().take(65).peekable();
    if let Some(hub) = lines
        .peek()
        .and_then(|l| l.strip_prefix("hub "))
        .and_then(pair)
    {
        lines.next();
        let running =
            hub.0 != std::process::id() && agora_platform::process_start_time(hub.0) == Some(hub.1);
        if running && !stopping {
            return;
        }
    }
    for (pid, start) in lines.filter_map(pair) {
        let _ = agora_platform::terminate_if_started(pid, start);
    }
    let _ = std::fs::remove_file(file);
}

/// `next`, and why each tunnel is down kept by the hub for the owner's window (`SshTunnelChanged`).
fn tunnel_reasons(
    hub: Arc<agora_hub::hub::Hub>,
    machines: &[agora_hub::ssh::Machine],
    next: agora_hub::ssh::OnState,
) -> agora_hub::ssh::OnState {
    use agora_hub::ssh::State;
    let ports: std::collections::BTreeMap<String, u16> =
        machines.iter().map(|m| (m.name.clone(), m.port)).collect();
    Arc::new(move |name, st| {
        next(name, st);
        let now = server::now_ms();
        let down = match st {
            State::Up => None,
            State::Down {
                cause, retry_ms, ..
            } => {
                let port = ports.get(name).copied().unwrap_or_default();
                Some((*cause, port, now.saturating_add(*retry_ms)))
            }
            State::Connecting | State::Unguarded(_) => return,
        };
        if let Err(e) = hub.record_ssh_tunnel(name, down, now) {
            agora_hub::log_line!("ssh.reason_unsaved[reason={e:?}]");
        }
    })
}

/// What the tunnels' states are written as (`ssh-status`): `connecting`, `up` or `down <cause's word> <seconds to the next try> <how ssh
/// ended>`. The hub's own output says why a tunnel is down once, and again only when the cause changed or it was up in between.
fn on_child_state(
    status: std::path::PathBuf,
    states: std::sync::Mutex<std::collections::BTreeMap<String, String>>,
    catalog: agora_i18n::Catalog,
    ports: std::collections::BTreeMap<String, u16>,
) -> agora_hub::ssh::OnState {
    let (say, told) = (
        Say(catalog),
        std::sync::Mutex::new(std::collections::BTreeMap::new()),
    );
    use agora_hub::ssh::State;
    {
        Arc::new(move |name, st| {
            let mut told = told.lock().unwrap_or_else(|e| e.into_inner());
            match st {
                State::Down {
                    cause, retry_ms, ..
                } if told.insert(name.to_string(), *cause) != Some(*cause) => {
                    let port = ports.get(name).copied().unwrap_or_default();
                    say.err(
                        key!("cli-hub-ssh-down-log"),
                        &[
                            ("name", name.into()),
                            ("why", ssh_down(&say, *cause, port, retry_ms / 1000).into()),
                        ],
                    );
                }
                State::Up => {
                    told.remove(name);
                }
                State::Unguarded(why) => say.err(
                    key!("cli-hub-ssh-unguarded"),
                    &[("name", name.into()), ("why", why.word().into())],
                ),
                _ => {}
            }
            drop(told);
            let text = match st {
                State::Connecting | State::Unguarded(_) => "connecting".to_string(),
                State::Up => "up".to_string(),
                State::Down {
                    cause,
                    reason,
                    retry_ms,
                } => format!("down {} {} {reason}", cause.word(), retry_ms / 1000),
            };
            if let Ok(mut m) = states.lock() {
                m.insert(name.to_string(), text);
                let all: String = m.iter().map(|(k, v)| format!("{k} {v}\n")).collect();
                let _ = std::fs::write(&status, all);
            }
        })
    }
}

/// Why the tunnel to a machine is down, for a person.
fn ssh_down(say: &Say, cause: agora_hub::ssh::Cause, port: u16, retry_s: u64) -> String {
    say.text(
        key!("cli-hub-ssh-down"),
        &[
            ("cause", cause.word().into()),
            ("port", port.to_string().into()),
            ("seconds", retry_s.to_string().into()),
        ],
    )
}

/// `agora hub ssh` lists the machines the hub keeps a tunnel to, with the last state it wrote; `agora hub ssh add NAME
/// DESTINATION [--port N]` adds one and says what to run on it (ADR-0032).
pub fn hub_ssh(say: &Say, o: &Opts) -> ExitCode {
    use agora_hub::ssh::{parse_machines, Machine, DEFAULT_PORT};
    let dir = hub_dir(o);
    let file = dir.join("ssh-machines");
    let name = file.display().to_string();
    let mut text = match std::fs::read_to_string(&file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => {
            say.err(key!("cli-hub-failed"), &[("reason", e.to_string().into())]);
            return ExitCode::from(1);
        }
    };
    match o.positional.as_slice() {
        [] => {
            let (machines, _) = parse_machines(&text);
            if machines.is_empty() {
                say.out(key!("cli-hub-ssh-none"), &[]);
                return ExitCode::SUCCESS;
            }
            let status = std::fs::read_to_string(dir.join("ssh-status")).unwrap_or_default();
            for m in machines {
                let state = status
                    .lines()
                    .find_map(|l| l.strip_prefix(&format!("{} ", m.name)))
                    .unwrap_or("not running");
                // Another word than one of ours (a hub of an older version wrote the file) is shown as it stands.
                let down = state.strip_prefix("down ").and_then(|rest| {
                    let mut w = rest.split(' ');
                    let cause = agora_hub::ssh::Cause::of_word(w.next()?)?;
                    Some(ssh_down(say, cause, m.port, w.next()?.parse().ok()?))
                });
                let state = down.as_deref().unwrap_or(state);
                if !crate::out_line(&format!("{} {} {} {state}", m.name, m.destination, m.port)) {
                    break;
                }
            }
            ExitCode::SUCCESS
        }
        [verb, machine, destination] if verb == "add" => {
            let port = o.port.unwrap_or(DEFAULT_PORT);
            let Some(m) = Machine::new(machine, destination, port) else {
                say.err(key!("cli-hub-ssh-bad"), &[]);
                return ExitCode::from(2);
            };
            if parse_machines(&text).0.iter().any(|x| x.name == m.name) {
                say.err(key!("cli-hub-ssh-bad"), &[]);
                return ExitCode::from(2);
            }
            let result = (|| -> Result<String, String> {
                private_hub_dir(&dir)?;
                let _ = load_or_create_ca(&dir)?;
                let store = SqliteStore::open(&dir.join("hub.db")).map_err(|e| e.to_string())?;
                let code = Enrollment::new(&store)
                    .create_code(server::now_ms())
                    .map_err(|_| "could not create a code".to_string())?;
                if !text.is_empty() && !text.ends_with('\n') {
                    text.push('\n');
                }
                text.push_str(&m.line());
                text.push('\n');
                std::fs::write(&file, &text).map_err(|e| e.to_string())?;
                Ok(code)
            })();
            match result {
                Ok(code) => {
                    say.out(
                        key!("cli-hub-ssh-added"),
                        &[
                            ("name", m.name.clone().into()),
                            ("file", name.into()),
                            ("ca", dir.join("ca.pem").display().to_string().into()),
                            ("port", i64::from(m.port).into()),
                            ("code", code.into()),
                        ],
                    );
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    say.err(key!("cli-hub-failed"), &[("reason", e.into())]);
                    ExitCode::from(1)
                }
            }
        }
        [verb, machine] if verb == "install" => hub_ssh_install(say, o, &dir, machine, &text),
        _ => {
            say.bad_arguments();
            ExitCode::from(2)
        }
    }
}

fn ssh_release_asset(
    bytes: &[u8],
    version: &str,
    target: &str,
) -> Result<agora_hub::ssh_install::ManifestAsset, agora_protocol::Error> {
    use agora_node::release;

    let manifest = release::read_manifest(bytes)?;
    let entry = release::entry(&manifest, version, release::channel_of(version), target)?;
    if entry.file != format!("agora-{target}") {
        return Err(
            agora_protocol::Error::new(agora_protocol::ErrorCode::UpdateManifest)
                .with("field", "file"),
        );
    }
    Ok(agora_hub::ssh_install::ManifestAsset {
        size: entry.size,
        sha256: entry.sha256.clone(),
    })
}

const SSH_INSTALL_DETAIL_LIMIT: usize = 2048;

/// A remote host controls this text (including which fixed marker it ends with). It selects only diagnostic presentation, never
/// verification policy. Escape controls and hidden characters through the shared character rules, within a UTF-8 byte budget.
fn ssh_install_diagnostic(text: &str, limit: usize) -> String {
    let mut shown = String::with_capacity(text.len().min(limit));
    for c in text.chars() {
        let mut bytes = [0; 4];
        let escaped;
        let piece: &str = if (c.is_control() && c != '\n') || agora_core::text::is_hidden(c) {
            escaped = format!("\\u{{{:x}}}", u32::from(c));
            &escaped
        } else {
            c.encode_utf8(&mut bytes)
        };
        if shown.len() + piece.len() > limit.saturating_sub('…'.len_utf8()) {
            if limit >= '…'.len_utf8() {
                shown.push('…');
            }
            break;
        }
        shown.push_str(piece);
    }
    shown
}

/// Fixed verification markers use the error catalog; other diagnostics remain bounded visible text. The final marker may follow
/// ssh-keygen's own stderr. Its typed parameters are not carried by the remote shell, so the fallback names the release rather than
/// guessing which signature or manifest field was refused.
fn ssh_install_detail(say: &Say, detail: &str) -> String {
    let trimmed = detail.trim_end();
    let (diagnostic, marker) = trimmed.rsplit_once('\n').unwrap_or(("", trimmed));
    let (message, parameter) = match marker.trim() {
        "update.signature" => (key!("update-signature"), "what"),
        "update.manifest" => (key!("update-manifest"), "field"),
        _ => return ssh_install_diagnostic(detail, SSH_INSTALL_DETAIL_LIMIT),
    };
    let release = say.text(key!("cli-hub-ssh-install-release"), &[]);
    let explanation = say.text(message, &[(parameter, release.into())]);
    if diagnostic.is_empty() {
        explanation
    } else {
        let budget = SSH_INSTALL_DETAIL_LIMIT.saturating_sub(explanation.len() + 1);
        let diagnostic = ssh_install_diagnostic(diagnostic, budget);
        format!("{diagnostic}\n{explanation}")
    }
}

#[cfg(test)]
mod ssh_install_message_tests {
    use super::*;

    #[test]
    fn verification_markers_explain_the_failure_in_each_language_and_keep_tool_diagnostics() {
        for (locale, signature, manifest, release) in [
            (
                "en",
                "a signature did not check out",
                "the signed release list does not match it",
                "the downloaded release",
            ),
            (
                "tr",
                "bir imza doğrulanamadı",
                "imzalı sürüm listesi onunla uyuşmuyor",
                "indirilen sürüm",
            ),
        ] {
            let say = Say(agora_i18n::Catalog::for_locale(locale));
            for (marker, words) in [
                ("update.signature", signature),
                ("update.manifest", manifest),
            ] {
                for prefix in ["", "ssh-keygen diagnostic\n"] {
                    let raw = format!("{prefix}{marker}\n");
                    let shown = ssh_install_detail(&say, &raw);
                    assert!(shown.starts_with(prefix), "{locale}: {shown}");
                    assert!(shown.contains(words), "{locale}: {shown}");
                    assert!(shown.contains(release), "{locale}: {shown}");
                    assert!(!shown.contains(marker), "{locale}: {shown}");
                    assert!(!shown.contains("()"), "{locale}: {shown}");
                }
            }
        }
    }

    #[test]
    fn remote_controls_are_visible_and_diagnostics_are_bounded_at_the_final_cli_boundary() {
        let say = Say(agora_i18n::Catalog::english());
        let raw = "\x1b[2J\x1b]0;remote\x07\t\u{202e}remote\r";
        for suffix in ["", "\nupdate.signature", "\nupdate.manifest"] {
            let detail = ssh_install_detail(&say, &format!("{raw}{suffix}"));
            let line = say.text(
                key!("cli-hub-ssh-install-failed"),
                &[
                    ("name", "fixture".into()),
                    ("step", "binary".into()),
                    ("detail", detail.into()),
                    ("done", "check".into()),
                ],
            );
            assert!(line.contains("\\u{1b}[2J"), "{line}");
            assert!(line.contains("\\u{1b}]0;remote\\u{7}"), "{line}");
            assert!(line.contains("\\u{202e}"), "{line}");
            assert!(line.contains("\\u{9}"), "{line}");
            assert!(!line
                .chars()
                .any(|c| (c.is_control() && c != '\n') || agora_core::text::is_hidden(c)));
        }
        for raw in ["é".repeat(4096), "\x1b".repeat(4096)] {
            for suffix in ["", "\nupdate.signature"] {
                let shown = ssh_install_detail(&say, &format!("{raw}{suffix}"));
                assert!(shown.len() <= SSH_INSTALL_DETAIL_LIMIT);
                assert!(shown.contains('…'));
                if !suffix.is_empty() {
                    assert!(
                        shown.ends_with(
                            "a signature did not check out (the downloaded release). Wait for a verified release before trying again."
                        )
                    );
                }
            }
        }
    }

    #[test]
    fn other_remote_output_cannot_select_a_catalog_message() {
        let say = Say(agora_i18n::Catalog::english());
        for raw in [
            "Permission denied",
            "update.signature unexpected detail",
            "update.future",
            "cli-hub-ssh-install-done",
            "update.signature\nssh diagnostic afterwards",
        ] {
            assert_eq!(ssh_install_detail(&say, raw), raw);
        }
    }
}

/// `agora hub ssh install NAME` (ADR-0034): shows the plan, asks once, then runs check / binary / enroll / run on the machine.
fn hub_ssh_install(say: &Say, o: &Opts, dir: &Path, name: &str, machines: &str) -> ExitCode {
    use agora_hub::ssh::parse_machines;
    use agora_hub::ssh_install::{install, Finish, Options, SshRemote};
    let Some(machine) = parse_machines(machines)
        .0
        .into_iter()
        .find(|m| m.name == name)
    else {
        say.err(key!("cli-hub-ssh-unknown"), &[("name", name.into())]);
        return ExitCode::from(2);
    };
    // The remote machine takes one host: the one named by the owner, else the first of the default hosts whose signed manifest for this
    // program's own release checks out under the owner's pin (a host that cannot serve it, or serves what does not check out, is passed by).
    let hosts = crate::releasehost::Hosts::in_dir(o.release_url.as_deref(), dir);
    let base = if hosts.bases.len() == 1 {
        hosts.first().to_string()
    } else {
        crate::releasescmd::verified_base(
            &hosts,
            env!("CARGO_PKG_VERSION"),
            &dir.join("release-key"),
        )
        .unwrap_or_else(|| hosts.first().to_string())
    };
    let key_path = dir.join("release-key");
    let release_key = match std::fs::read_to_string(&key_path) {
        Ok(key) => Some(key.trim().to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            (!o.unsigned).then(|| agora_node::release::BUILT_IN_KEY.to_string())
        }
        Err(_) => {
            say.err(
                key!("cli-hub-ssh-install-key-unreadable"),
                &[("path", key_path.to_string_lossy().to_string().into())],
            );
            return ExitCode::from(1);
        }
    };
    if o.unsigned {
        say.err(key!("cli-hub-ssh-install-unsigned-hint"), &[]);
    }
    let version = env!("CARGO_PKG_VERSION");
    say.out(
        key!("cli-hub-ssh-install-plan"),
        &[
            ("name", name.into()),
            ("destination", machine.destination.clone().into()),
            ("version", version.into()),
            ("base", base.clone().into()),
        ],
    );
    if !o.yes {
        let mut line = String::new();
        let _ = std::io::stdin().read_line(&mut line);
        if !matches!(
            line.trim().to_lowercase().as_str(),
            "y" | "yes" | "e" | "evet"
        ) {
            say.out(key!("cli-hub-ssh-install-cancelled"), &[]);
            return ExitCode::from(1);
        }
    }
    let prepared = (|| -> Result<(String, String), String> {
        let ca = load_or_create_ca(dir)?;
        let store = SqliteStore::open(&dir.join("hub.db")).map_err(|e| e.to_string())?;
        let code = Enrollment::new(&store)
            .create_code(server::now_ms())
            .map_err(|_| "could not create a code".to_string())?;
        Ok((ca.cert_pem().to_string(), code))
    })();
    let (ca_pem, code) = match prepared {
        Ok(v) => v,
        Err(e) => {
            say.err(key!("cli-hub-failed"), &[("reason", e.into())]);
            return ExitCode::from(1);
        }
    };
    let opts = Options {
        version: version.to_string(),
        release_base: base,
        ca_pem,
        code,
        port: machine.port,
        release_key,
        asset_from_manifest: ssh_release_asset,
        unsigned: o.unsigned,
    };
    let mut step = |s: &'static str| match s {
        "check" => say.out(key!("cli-hub-ssh-install-check"), &[]),
        "binary" => say.out(key!("cli-hub-ssh-install-binary"), &[]),
        "enroll" => say.out(key!("cli-hub-ssh-install-enroll"), &[]),
        _ => say.out(key!("cli-hub-ssh-install-run"), &[]),
    };
    match install(&SshRemote, &machine, &opts, &mut step) {
        Ok(Finish::Service(service)) => {
            say.out(
                key!("cli-hub-ssh-install-done"),
                &[("name", name.into()), ("service", service.into())],
            );
            ExitCode::SUCCESS
        }
        Ok(Finish::Manual(command)) => {
            say.out(
                key!("cli-hub-ssh-install-manual"),
                &[("name", name.into()), ("command", command.into())],
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            say.err(
                key!("cli-hub-ssh-install-failed"),
                &[
                    ("name", name.into()),
                    ("step", e.step.into()),
                    ("detail", ssh_install_detail(say, &e.detail).into()),
                    ("done", e.done.join(", ").into()),
                ],
            );
            ExitCode::from(1)
        }
    }
}

/// `agora hub notify [--ntfy URL | --webhook URL | --test]`: lists where notifications go, adds a target, or sends a test
/// message to every target (docs/design/notifications.md).
pub fn hub_notify(say: &Say, o: &Opts) -> ExitCode {
    use agora_hub::deliver::{parse_targets, request, send, Kind};
    let file = hub_dir(o).join("notify");
    let name = file.display().to_string();
    let fail = |e: String| {
        say.err(key!("cli-hub-failed"), &[("reason", e.into())]);
        ExitCode::from(1)
    };
    let mut text = match std::fs::read_to_string(&file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return fail(e.to_string()),
    };
    let add = match (&o.ntfy, &o.webhook) {
        (Some(u), None) => Some(("ntfy", u)),
        (None, Some(u)) => Some(("webhook", u)),
        (None, None) => None,
        _ => {
            say.bad_arguments();
            return ExitCode::from(2);
        }
    };
    if let Some((kind, url)) = add {
        if url.chars().any(char::is_control) {
            say.err(key!("cli-hub-notify-bad-url"), &[]);
            return ExitCode::from(2);
        }
        let line = format!("{kind} {url}");
        if parse_targets(&line).0.len() != 1 {
            say.err(key!("cli-hub-notify-bad-url"), &[]);
            return ExitCode::from(2);
        }
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&line);
        text.push('\n');
        // The URL of a topic is the only secret ntfy has, so the file is private to the owner.
        if let Err(e) = private_hub_dir(&hub_dir(o))
            .map_err(std::io::Error::other)
            .and_then(|()| agora_platform::write_private(&file, text.as_bytes()))
        {
            return fail(e.to_string());
        }
        say.out(
            key!("cli-hub-notify-added"),
            &[("file", name.clone().into())],
        );
    }
    let (targets, _) = parse_targets(&text);
    if targets.is_empty() {
        say.out(key!("cli-hub-notify-none"), &[("file", name.into())]);
        return ExitCode::SUCCESS;
    }
    let message = say.text(key!("notify-test"), &[]);
    let mut all_ok = true;
    for t in &targets {
        let kind = if t.kind == Kind::Ntfy {
            "ntfy"
        } else {
            "webhook"
        };
        let target = format!("{kind} {}:{}", t.url.host, t.url.port);
        if !o.test {
            crate::out_line(&target);
            continue;
        }
        let title = say.text(key!("notify-title"), &[]);
        let sent = send(
            &t.url,
            &request(t, &title, &message, agora_hub::notify::Priority::Normal),
        );
        match sent {
            Ok(status) if (200..300).contains(&status) => {
                say.out(key!("cli-hub-notify-sent"), &[("target", target.into())]);
            }
            Ok(status) => {
                all_ok = false;
                say.err(
                    key!("cli-hub-notify-refused"),
                    &[
                        ("target", target.into()),
                        ("status", i64::from(status).into()),
                    ],
                );
            }
            Err(e) => {
                all_ok = false;
                say.err(
                    key!("cli-hub-notify-unreachable"),
                    &[("target", target.into()), ("reason", e.to_string().into())],
                );
            }
        }
    }
    if all_ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

/// `agora hub code`: a one-time code for enrolling a node, and where the CA to pin is.
pub fn hub_code(say: &Say, o: &Opts) -> ExitCode {
    let dir = hub_dir(o);
    match new_enrollment_code(&dir) {
        Ok(code) => {
            say.out(
                key!("cli-hub-code"),
                &[
                    ("code", code.into()),
                    ("ca", dir.join("ca.pem").display().to_string().into()),
                ],
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            say.err(key!("cli-hub-failed"), &[("reason", e.into())]);
            ExitCode::from(1)
        }
    }
}

/// A one-time enrollment code from the hub's own store (valid 10 minutes), creating the hub's CA the first time.
pub(crate) fn new_enrollment_code(dir: &Path) -> Result<String, String> {
    private_hub_dir(dir)?;
    let _ = load_or_create_ca(dir)?;
    let store = SqliteStore::open_as_it_is(&dir.join("hub.db")).map_err(|e| e.to_string())?;
    Enrollment::new(&store)
        .create_code(server::now_ms())
        .map_err(|_| "could not create a code".to_string())
}

const BACKUP_PREFIX: &str = "hub-";
const DEFAULT_KEEP: usize = 7;

/// The one name Agora gives an automatic backup, since backup retention was added.
fn automatic_backup_name(at_ms: u64) -> String {
    format!("{BACKUP_PREFIX}{at_ms:013}.db")
}

/// An exact name from [`automatic_backup_name`]. A person's `hub-special.db` or
/// `hub-2026.db` must not count against retention or be removed by it.
fn is_automatic_backup_name(name: &str) -> bool {
    name.strip_prefix(BACKUP_PREFIX)
        .and_then(|stamp| stamp.strip_suffix(".db"))
        .and_then(|stamp| stamp.parse::<u64>().ok())
        .is_some_and(|at_ms| automatic_backup_name(at_ms) == name)
}

/// `agora hub backup [FILE] [--keep N]`: an online, consistent copy of the hub database. Without FILE it goes to
/// `<hub dir>/backups/hub-<unix ms>.db` and only the newest `--keep` (default 7) of those are kept.
pub fn hub_backup(say: &Say, o: &Opts) -> ExitCode {
    let dir = hub_dir(o);
    let result = (|| -> Result<PathBuf, String> {
        let store = SqliteStore::open_as_it_is(&dir.join("hub.db")).map_err(|e| e.to_string())?;
        if let Some(file) = o.positional.first() {
            store
                .backup_to(Path::new(file))
                .map_err(|e| e.to_string())?;
            return Ok(PathBuf::from(file));
        }
        let backups = dir.join("backups");
        std::fs::create_dir_all(&backups).map_err(|e| e.to_string())?;
        let dest = backups.join(automatic_backup_name(server::now_ms()));
        store.backup_to(&dest).map_err(|e| e.to_string())?;
        prune_backups(&backups, o.keep.unwrap_or(DEFAULT_KEEP));
        Ok(dest)
    })();
    match result {
        Ok(path) => {
            say.out(
                key!("cli-hub-backup"),
                &[("path", path.display().to_string().into())],
            );
            if lies_inside(&path, &dir) {
                say.out(key!("cli-hub-backup-inside"), &[]);
            }
            // Only the two files' names: what is in them is never read here.
            let file = |name: &str| dir.join(name).display().to_string();
            say.out(
                key!("cli-hub-backup-keys"),
                &[
                    ("cert", file("ca.pem").into()),
                    ("key", file("ca.key").into()),
                ],
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            say.err(key!("cli-hub-failed"), &[("reason", e.into())]);
            ExitCode::from(1)
        }
    }
}

/// Whether `file` lies in the folder `dir` or below it: whoever loses that folder loses the file.
fn lies_inside(file: &Path, dir: &Path) -> bool {
    let real = |p: &Path| std::fs::canonicalize(p).ok();
    matches!((real(file), real(dir)), (Some(file), Some(dir)) if file.starts_with(&dir))
}

/// The line that says how far the backup `file` reaches: its last event's time, or the file's own when it holds no event.
fn say_backup_reach(say: &Say, file: &Path) {
    let saved = || {
        let at = std::fs::metadata(file).ok()?.modified().ok()?;
        let ms = at.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis();
        u64::try_from(ms).ok()
    };
    if let Some(at) = agora_hub::store::last_event_ms(file) {
        say.out(key!("cli-hub-restored-until"), &[("when", utc(at).into())]);
    } else if let Some(at) = saved() {
        say.out(key!("cli-hub-restored-file"), &[("when", utc(at).into())]);
    }
}

/// Deletes all but the newest `keep` automatic backups (the zero-padded timestamp makes names sort by age).
/// A folder or link is never an automatic backup; hand-named files outside
/// [`automatic_backup_name`]'s exact form are never counted or touched.
fn prune_backups(dir: &Path, keep: usize) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut names: Vec<_> = rd
        .filter_map(|entry| {
            let entry = entry.ok()?;
            if !entry.file_type().ok()?.is_file() {
                return None;
            }
            let name = entry.file_name().into_string().ok()?;
            is_automatic_backup_name(&name).then_some(name)
        })
        .collect();
    names.sort();
    let drop = names.len().saturating_sub(keep.max(1));
    for n in names.into_iter().take(drop) {
        let _ = std::fs::remove_file(dir.join(n));
    }
}

/// `agora hub restore FILE`: replaces the hub database with a verified backup. Stop the hub first; the replaced
/// database stays next to it as `hub.db.before-restore`.
pub fn hub_restore(say: &Say, o: &Opts) -> ExitCode {
    let Some(file) = o.positional.first() else {
        say.bad_arguments();
        return ExitCode::from(2);
    };
    let dir = hub_dir(o);
    if let Some(code) = refuse_running(say, &dir) {
        return code;
    }
    if db_in_use(say, &dir.join("hub.db")) {
        return ExitCode::from(1);
    }
    if !dir.join("ca.pem").is_file() || !dir.join("ca.key").is_file() {
        say.err(
            key!("cli-hub-restore-needs-ca"),
            &[("dir", dir.display().to_string().into())],
        );
        return ExitCode::from(1);
    }
    let dest = dir.join("hub.db");
    let local = std::fs::read_to_string(dir.join("ca.pem"))
        .ok()
        .and_then(|pem| agora_hub::hub_record::ca_fingerprint(&pem));
    match agora_hub::store::restore_with_authority(Path::new(file), &dest, local.as_deref()) {
        Ok((kept, different)) => {
            if different {
                say.out(key!("cli-hub-restore-other-ca"), &[]);
            }
            say.out(
                key!("cli-hub-restored"),
                &[("path", dest.display().to_string().into())],
            );
            say_backup_reach(say, Path::new(file));
            say.out(key!("cli-hub-restored-lost"), &[]);
            say.out(key!("cli-hub-restored-numbers"), &[]);
            if let Some(name) = kept {
                say.out(key!("cli-hub-import-kept"), &[("name", name.into())]);
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            say.err(key!("cli-hub-failed"), &[("reason", e.to_string().into())]);
            ExitCode::from(1)
        }
    }
}

/// IPv6 on 7446 (ADR-0065 decision 4): a socket that carries IPv6 only, joined to the group on each interface that will have it. The
/// hub's discovery responder and a standby's vote listener (ADR-0086 Amendment E) use it.
pub(crate) fn discovery_ipv6() -> agora_hub::discovery::Ipv6 {
    agora_hub::discovery::Ipv6 {
        bind: Box::new(|port| {
            agora_platform::bind_udp_v6only(std::net::SocketAddrV6::new(
                std::net::Ipv6Addr::UNSPECIFIED,
                port,
                0,
                0,
            ))
        }),
        interfaces: Box::new(|| {
            crate::joincmd::ipv6_interfaces(
                &agora_platform::interface_addresses().unwrap_or_default(),
            )
            .into_iter()
            .map(|i| i.index)
            .collect()
        }),
    }
}

/// How long `agora hub record --takeover-off` waits for the hub's answer.
const OFFER_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

/// `agora hub record --takeover-off [--hub-dir DIR]` (ADR-0086 Amendment E, t-3558 S4b): turns automatic takeover off from the hub's
/// own machine, also while the hub is paused (it then serves no window, so the owner's window cannot). Signs the next record, the
/// one in force without its takeover part, with this machine's terminal key, which must be one of the owner's devices on this hub;
/// writes it to the hub folder, where the hub takes it within a second (`agora_hub::record_offer`); and waits for its answer.
fn hub_record_takeover_off(say: &Say, o: &Opts) -> ExitCode {
    use agora_hub::record_offer::{Outcome, FILE, RESULT_FILE};
    let dir = hub_dir(o);
    let db = dir.join("hub.db");
    if !db.is_file() {
        return not_here(say, o);
    }
    let read = SqliteStore::open(&db)
        .and_then(|store| Ok((agora_hub::projection::View::rebuild(&store)?.0, store)))
        .map_err(|e| e.to_string())
        .and_then(|(view, store)| {
            let owners = agora_hub::devices::Devices::new(&store)
                .list_for("owner")
                .map_err(|e| e.to_string())?;
            Ok((view.hub_record, owners))
        });
    let (record, owners) = match read {
        Ok(read) => read,
        Err(e) => {
            say.err(
                key!("cli-hub-not-here"),
                &[("dir", format!("{} ({e})", dir.display()).into())],
            );
            return ExitCode::from(1);
        }
    };
    let Some(current) = record.filter(agora_hub::hub_record::has_takeover_part) else {
        say.out(key!("cli-hub-record-takeover-off-none"), &[]);
        return ExitCode::SUCCESS;
    };
    // This machine's terminal key, never made here: it must already be one of the owner's devices on this hub, not removed.
    let device = std::fs::read(crate::home().join("tui-device.p8"))
        .ok()
        .and_then(|b| agora_tui::device::Device::from_pkcs8(&b))
        .filter(|d| {
            owners
                .iter()
                .any(|k| k.device_id == d.id && k.revoked_ms == 0 && k.public_key == d.public_key())
        });
    let Some(device) = device else {
        say.err(key!("cli-hub-record-takeover-off-not-owner"), &[]);
        return ExitCode::from(1);
    };
    let mut offer =
        agora_hub::record_offer::takeover_off(&current, &device.id, agora_node::grants::now_ms());
    let Some(signature) = device.sign(&agora_protocol::hub_record::signed_message(&offer)) else {
        say.err(key!("cli-follow-failed"), &[]);
        return ExitCode::from(1);
    };
    offer.signature = signature;
    let serial = i64::try_from(offer.serial).unwrap_or(i64::MAX);
    let (path, result) = (dir.join(FILE), dir.join(RESULT_FILE));
    let answered = |after: u64| {
        std::fs::read_to_string(&result)
            .ok()
            .and_then(|t| Outcome::parse(&t))
            .filter(|r| r.at_ms > after && r.serial == offer.serial)
    };
    let before = agora_node::grants::now_ms().saturating_sub(1);
    if let Err(e) = agora_platform::write_private(&path, &agora_hub::record_offer::encode(&offer)) {
        say.err(key!("cli-hub-failed"), &[("reason", e.to_string().into())]);
        return ExitCode::from(1);
    }
    say.out(
        key!("cli-hub-record-takeover-off-written"),
        &[
            ("serial", serial.into()),
            ("path", path.display().to_string().into()),
        ],
    );
    let until = std::time::Instant::now() + OFFER_WAIT;
    let outcome = loop {
        if let Some(r) = answered(before) {
            break Some(r);
        }
        if std::time::Instant::now() >= until {
            break None;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    };
    match outcome {
        Some(r) if r.taken => {
            say.out(
                key!("cli-hub-record-takeover-off-taken"),
                &[("serial", serial.into())],
            );
            ExitCode::SUCCESS
        }
        Some(r) => {
            say.err(
                key!("cli-hub-record-takeover-off-refused"),
                &[
                    ("serial", serial.into()),
                    ("reason", record_offer_reason(say, &r).into()),
                ],
            );
            ExitCode::from(1)
        }
        None => {
            say.out(
                key!("cli-hub-record-takeover-off-no-answer"),
                &[("seconds", (OFFER_WAIT.as_secs() as i64).into())],
            );
            ExitCode::from(1)
        }
    }
}

/// Why the hub refused an offer, in words (`agora hub record --takeover-off` and `agora status`).
pub(crate) fn record_offer_reason(say: &Say, r: &agora_hub::record_offer::Outcome) -> String {
    match (r.code.as_str(), r.field.as_str()) {
        (_, agora_hub::record_offer::FILE_FIELD) => {
            say.text(key!("cli-hub-offer-reason-file"), &[])
        }
        (_, agora_hub::record_offer::PART_FIELD) => {
            say.text(key!("cli-hub-offer-reason-part"), &[])
        }
        ("hub.record_untrusted", _) => say.text(key!("cli-hub-offer-reason-signer"), &[]),
        ("hub.record_stale" | "hub.record_conflict", _) => {
            say.text(key!("cli-hub-offer-reason-stale"), &[])
        }
        (code, field) => say.text(
            key!("cli-hub-offer-reason-other"),
            &[("code", code.into()), ("field", field.into())],
        ),
    }
}

/// ADR-0086 Amendment E (t-3558 S4b): the offer in the hub folder, opened without following a link: none (`Ok(None)`), or refused
/// (`Err`) when it is not a regular file, another user can write it, or it is longer than `record_offer::MAX_BYTES`. On Windows no
/// other user can write in the hub folder at all: [`private_hub_dir`] gives it a protected owner-only ACL that everything below it
/// takes (`others_can_write` is then `false`), and a link (a reparse point) is opened as itself and refused as not a regular file.
fn read_record_offer(path: &std::path::Path) -> Result<Option<Vec<u8>>, ()> {
    use std::io::Read;
    let file = match agora_platform::open_read_no_follow(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(()),
    };
    let meta = file.metadata().map_err(|_| ())?;
    let max = agora_hub::record_offer::MAX_BYTES;
    if !meta.is_file() || agora_platform::others_can_write(&meta) || meta.len() > max {
        return Err(());
    }
    let mut out = Vec::new();
    file.take(max.saturating_add(1))
        .read_to_end(&mut out)
        .map_err(|_| ())?;
    if out.len() as u64 > max {
        return Err(());
    }
    Ok(Some(out))
}

/// ADR-0086 step 1: the largest file `agora hub import` takes (the event log is the only large part of a hub's database).
const MAX_IMPORT_BYTES: u64 = 64 * 1024 * 1024 * 1024;

/// `agora hub record [--hub-dir DIR]` (ADR-0086 step 2): the hub record in force on this hub, as the hub keeps it in its log (only one
/// the hub checked against the owner's devices is ever kept), and a machine's claim of a newer epoch when one was made. Read from the
/// hub's database (the view rebuilt as the hub rebuilds it); safe while the hub runs. The words of the record are shown cleaned of
/// control and hidden characters, the CA fingerprint as `agora hub fingerprint` prints it.
pub fn hub_record(say: &Say, o: &Opts) -> ExitCode {
    use agora_hub::store::EventStore;
    if !o.takeover_machines.is_empty() || !o.voters.is_empty() || o.days.is_some() {
        return crate::takeoverpartcmd::set(say, o);
    }
    if o.takeover_off {
        return hub_record_takeover_off(say, o);
    }
    let db = hub_dir(o).join("hub.db");
    if !db.is_file() {
        return not_here(say, o);
    }
    let read = SqliteStore::open(&db).and_then(|store| {
        let (view, _) = agora_hub::projection::View::rebuild(&store)?;
        let claim = store.setting(agora_hub::hub_record::NEWER_EPOCH_CLAIM_KEY)?;
        let superseded = store.setting(agora_hub::hub_record::SUPERSEDED_KEY)?;
        // ADR-0086 Amendment E: the record's signer as the hub knows it (one of the owner's devices, not removed), for its takeover part.
        let signer_key = view.hub_record.as_ref().and_then(|r| {
            agora_hub::devices::Devices::new(&store)
                .list_for("owner")
                .ok()?
                .into_iter()
                .find(|d| d.device_id == r.signer_device_id && d.revoked_ms == 0)
                .map(|d| d.public_key)
        });
        Ok((view.hub_record, claim, superseded, signer_key))
    });
    let (record, claim, superseded, signer_key) = match read {
        Ok(read) => read,
        Err(e) => {
            say.err(
                key!("cli-hub-not-here"),
                &[("dir", format!("{} ({e})", hub_dir(o).display()).into())],
            );
            return ExitCode::from(1);
        }
    };
    let shown = |s: &str| agora_node::device_trust::shown(s, 255);
    match record {
        None => say.out(key!("cli-hub-record-none"), &[]),
        Some(r) => {
            say.out(
                key!("cli-hub-record"),
                &[
                    ("epoch", (r.epoch as i64).into()),
                    ("serial", (r.serial as i64).into()),
                    ("device", shown(&r.signer_device_id).into()),
                ],
            );
            say.out(
                key!("cli-hub-record-name"),
                &[("name", shown(&r.hub_name).into())],
            );
            for a in &r.addresses {
                say.out(
                    key!("cli-hub-record-address"),
                    &[("address", shown(a).into())],
                );
            }
            say.out(
                key!("cli-hub-record-fingerprint"),
                &[("fingerprint", fingerprint_text(&r.ca_fingerprint).into())],
            );
            takeover_lines(say, &r, signer_key.as_deref(), agora_node::grants::now_ms());
        }
    }
    // ADR-0086 step 3: the record this hub stepped down for, and where its state was kept.
    if let Some(r) = superseded.and_then(|b| agora_hub::hub_record::decode(&b)) {
        say.out(
            key!("cli-hub-record-stepped-down"),
            &[
                ("epoch", (r.epoch as i64).into()),
                ("name", shown(&r.hub_name).into()),
                (
                    "path",
                    hub_dir(o)
                        .join(format!("superseded-{}.db", r.epoch))
                        .display()
                        .to_string()
                        .into(),
                ),
            ],
        );
    }
    // `<epoch> <node>`, as the hub writes it (`Hub::note_superseded`).
    if let Some((epoch, node)) = claim
        .as_deref()
        .and_then(|c| std::str::from_utf8(c).ok())
        .and_then(|c| c.split_once(' '))
        .and_then(|(e, n)| Some((e.parse::<u64>().ok()?, n)))
    {
        say.out(
            key!("cli-hub-record-newer-claim"),
            &[
                ("node", shown(node).into()),
                ("epoch", (epoch as i64).into()),
            ],
        );
    }
    ExitCode::SUCCESS
}

/// A SHA-256 in lowercase hex as `agora hub fingerprint` prints it (uppercase pairs joined by `:`); anything else cleaned and as it is.
pub(crate) fn fingerprint_text(hex: &str) -> String {
    if hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        hex.as_bytes()
            .chunks(2)
            .map(|p| String::from_utf8_lossy(p).to_uppercase())
            .collect::<Vec<_>>()
            .join(":")
    } else {
        agora_node::device_trust::shown(hex, 255)
    }
}

/// `agora hub export FILE [--hub-dir DIR]` (ADR-0086 section 2, step 1): this hub's state, to move it to another disk or machine. Made
/// from the hub's database only ([`agora_hub::store::SqliteStore::export_to`]: the named tables, the one-time codes emptied and gone
/// from the file), never from the hub folder, so `ca.key`, `token` and the other files there cannot enter it. Safe while the hub runs.
/// Written owner-only, in a private folder beside `FILE` first, then renamed to it; never over an existing file.
pub fn hub_export(say: &Say, o: &Opts) -> ExitCode {
    let Some(file) = o.positional.first() else {
        say.bad_arguments();
        return ExitCode::from(2);
    };
    let dest = PathBuf::from(file);
    let taken = |p: &Path| p.symlink_metadata().is_ok();
    if taken(&dest) {
        say.err(
            key!("cli-hub-export-exists"),
            &[("path", dest.display().to_string().into())],
        );
        return ExitCode::from(1);
    }
    let dir = hub_dir(o);
    let db = dir.join("hub.db");
    if !db.is_file() {
        return not_here(say, o);
    }
    let parent = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let staging = parent.join(format!(
        ".agora-export-{}-{}",
        std::process::id(),
        server::now_ms()
    ));
    let result = (|| -> Result<(), String> {
        agora_platform::ensure_private_dir(&staging)
            .map_err(|e| format!("{}: {e}", staging.display()))?;
        let out = staging.join("export.db");
        let store = SqliteStore::open(&db).map_err(|e| e.to_string())?;
        store.export_to(&out).map_err(|e| e.to_string())?;
        drop(store);
        agora_platform::close_to_others(&out).map_err(|e| e.to_string())?;
        if taken(&dest) {
            return Err(format!("{} already exists", dest.display()));
        }
        std::fs::rename(&out, &dest).map_err(|e| e.to_string())
    })();
    // On success and on every error: the staging folder (and anything SQLite left in it) goes.
    let _ = std::fs::remove_dir_all(&staging);
    match result {
        Ok(()) => {
            say.out(
                key!("cli-hub-exported"),
                &[("path", dest.display().to_string().into())],
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            say.err(key!("cli-hub-failed"), &[("reason", e.into())]);
            ExitCode::from(1)
        }
    }
}

/// `yyyymmdd-hhmmss` in UTC, for a file name.
fn stamp(ms: u64) -> String {
    let day = utc(ms)
        .replace(" UTC", "")
        .replace(['-', ':'], "")
        .replace(' ', "-");
    format!("{day}{:02}", (ms / 1000) % 60)
}

/// Said and refused when a hub answers from `dir`: its database must not be moved.
fn refuse_running(say: &Say, dir: &Path) -> Option<ExitCode> {
    let addr = own_hub_addr(dir)?;
    let answers = addr.parse::<std::net::SocketAddr>().is_ok_and(|a| {
        std::net::TcpStream::connect_timeout(&a, std::time::Duration::from_millis(500)).is_ok()
    });
    answers.then(|| {
        say.err(key!("cli-hub-import-running"), &[("addr", addr.into())]);
        ExitCode::from(1)
    })
}

/// `agora hub import FILE [--replace] [--hub-dir DIR]` (ADR-0086 step 1): an export (or a backup) into this hub folder. Everything is
/// checked before anything changes: the file is an Agora hub database this program knows (an older one is brought up to date when the
/// hub starts; a newer one is refused), at most [`MAX_IMPORT_BYTES`], no hub answers from this folder, and the folder holds no hub
/// state unless `--replace` (the current database then moves aside, dated, never deleted). Only `hub.db` is written: `ca.key`, `ca.pem`,
/// `token` and the other files are never touched, and what that means for the machines is said.
pub fn hub_import(say: &Say, o: &Opts) -> ExitCode {
    if crate::standbyrun::scratch(&hub_dir(o))
        || o.positional
            .first()
            .is_some_and(|p| crate::standbyrun::scratch(Path::new(p)))
    {
        say.bad_arguments();
        return ExitCode::from(2);
    }
    use agora_hub::store::{check_import, ImportRefusal};
    let Some(file) = o.positional.first() else {
        say.bad_arguments();
        return ExitCode::from(2);
    };
    let src = Path::new(file);
    let shown: agora_i18n::Arg = src.display().to_string().into();
    match std::fs::metadata(src) {
        Ok(m) if m.is_file() && m.len() > MAX_IMPORT_BYTES => {
            say.err(
                key!("cli-hub-import-too-large"),
                &[
                    ("path", shown),
                    ("max", ((MAX_IMPORT_BYTES >> 30) as i64).into()),
                ],
            );
            return ExitCode::from(1);
        }
        Ok(m) if m.is_file() => {}
        _ => {
            say.err(key!("cli-hub-import-invalid"), &[("path", shown)]);
            return ExitCode::from(1);
        }
    }
    match check_import(src) {
        Ok(()) => {}
        Err(ImportRefusal::Newer(v)) => {
            say.err(
                key!("cli-hub-import-newer"),
                &[("path", shown), ("version", v.into())],
            );
            return ExitCode::from(1);
        }
        Err(ImportRefusal::Invalid | ImportRefusal::NotAHub) => {
            say.err(key!("cli-hub-import-invalid"), &[("path", shown)]);
            return ExitCode::from(1);
        }
    }
    let dir = hub_dir(o);
    if let Some(code) = refuse_running(say, &dir) {
        return code;
    }
    let db = dir.join("hub.db");
    if db_in_use(say, &db) {
        return ExitCode::from(1);
    }
    // An import or a restore that was stopped midway: what was there goes back first, or this folder would look empty.
    if let Err(e) = agora_hub::store::settle(&db) {
        say.err(key!("cli-hub-failed"), &[("reason", e.to_string().into())]);
        return ExitCode::from(1);
    }
    if db.exists() && agora_hub::store::has_state(&db) && !o.replace {
        say.err(
            key!("cli-hub-import-has-state"),
            &[("path", db.display().to_string().into())],
        );
        return ExitCode::from(1);
    }
    let result = import_db(&dir, src, Numbers::JumpAhead);
    match result {
        Ok(kept) => {
            say.out(
                key!("cli-hub-imported"),
                &[("path", db.display().to_string().into())],
            );
            say.out(key!("cli-hub-restored-numbers"), &[]);
            if let Some(name) = kept {
                say.out(key!("cli-hub-import-kept"), &[("name", name.into())]);
            }
            // Only whether the CA's files are there (never read): what the machines will do.
            if dir.join("ca.pem").is_file() && dir.join("ca.key").is_file() {
                say.out(key!("cli-hub-import-ca-kept"), &[]);
            } else {
                say.out(key!("cli-hub-import-ca-none"), &[]);
            }
            crate::frontdoor::after_import(say, &home(), &dir);
            ExitCode::SUCCESS
        }
        Err(e) => {
            say.err(key!("cli-hub-failed"), &[("reason", e.into())]);
            ExitCode::from(1)
        }
    }
}

/// How new cards on the shared boards are numbered on a database put in place ([`import_db`]).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Numbers {
    /// The file may lack cards made after it: beyond every number known ([`agora_hub::store::number_floor`]).
    JumpAhead,
    /// The file is as good as the hub it comes from: where that one stopped.
    GoOn,
}

/// Puts the hub database `src` (checked by the caller) in place as `<dir>/hub.db`: what was there moves aside, dated (its write-ahead
/// log with it), never deleted; the database is copied in owner-only (as SQLite reads it, [`agora_hub::store::copy_for_import`]) before
/// anything moves, then renamed. Returns the name the old database was kept under.
pub(crate) fn import_db(
    dir: &Path,
    src: &Path,
    numbers: Numbers,
) -> Result<Option<String>, String> {
    private_hub_dir(dir)?;
    let io = |e: std::io::Error| e.to_string();
    let db = dir.join("hub.db");
    // Nobody else has it open, from here until the new one is in place.
    let alone = agora_hub::store::Alone::take(&db).map_err(|e| e.to_string())?;
    // Copied first, as SQLite reads it (its write-ahead log included), and checked again (t-832 F2270); only then does anything move.
    let tmp = dir.join("hub.db.importing");
    let _ = std::fs::remove_file(&tmp);
    agora_hub::store::copy_for_import(src, &tmp).map_err(|e| e.to_string())?;
    let ready = agora_platform::close_to_others(&tmp)
        .map_err(io)
        .and_then(|()| match numbers {
            Numbers::JumpAhead => {
                agora_hub::store::number_floor::raise(&tmp, &db).map_err(|e| e.to_string())
            }
            Numbers::GoOn => Ok(()),
        });
    if let Err(e) = ready {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    // What was there moves aside, dated (its write-ahead log with it), never deleted; a stop in between is undone at the next open.
    let label = format!("before-import-{}", stamp(server::now_ms()));
    let placed = alone.put_in_place(&tmp, &label).map_err(|e| e.to_string());
    // F518611: not put in place, it is no one's.
    if placed.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    placed
}

/// F518611: the hub's database (or its log) is open in another program, which keeps it from being moved (Windows): said, and true.
fn db_in_use(say: &Say, db: &Path) -> bool {
    let wal = db.with_file_name("hub.db-wal");
    let held = |p: &Path| agora_platform::held_open_elsewhere(p).unwrap_or(false);
    if held(db) || held(&wal) {
        say.err(
            key!("cli-hub-db-in-use"),
            &[("path", db.display().to_string().into())],
        );
        return true;
    }
    false
}

/// `agora node enroll --hub URL --ca FILE|- --code CODE|- --id NAME`
pub fn node_enroll(say: &Say, o: &Opts) -> ExitCode {
    let (Some(url), Some(ca_file), Some(code), Some(id)) = (&o.hub, &o.ca, &o.code, &o.id) else {
        say.bad_arguments();
        return ExitCode::from(2);
    };
    // A one-time code never goes over an open line, so `ws://` is refused here as the enrollment itself refuses it.
    if !url.starts_with("wss://") {
        say.err(
            key!("cli-hub-failed"),
            &[(
                "reason",
                say.text(key!("cli-reason-enroll-url"), &[]).into(),
            )],
        );
        return ExitCode::from(1);
    }
    // ADR-0061: `--yes` covers exactly the devices whose fingerprints are given; checked before anything is enrolled.
    if o.yes != !o.fingerprints.is_empty() || (o.include_others && !o.yes) {
        say.bad_arguments();
        return ExitCode::from(2);
    }
    // t-673: the devices trusted at enrolment go to `--data`'s trust file; a folder that is no data folder is refused before anything.
    if let Some(code) = crate::trustcli::refuse_wrong_data_folder(say, o) {
        return code;
    }
    // `--code -` reads the code from the first line of standard input and `--ca -` the certificate from the rest of it (how `hub ssh
    // install` hands both over, ADR-0034), so the code is on no command line, which every user of the machine can read (t-581 F3).
    let from_stdin = code == "-" || ca_file.as_os_str() == "-";
    let mut input = String::new();
    if from_stdin && std::io::Read::read_to_string(&mut std::io::stdin(), &mut input).is_err() {
        say.err(
            key!("cli-hub-failed"),
            &[(
                "reason",
                say.text(key!("cli-reason-standard-input"), &[]).into(),
            )],
        );
        return ExitCode::from(1);
    }
    let (code, rest) = if code == "-" {
        let (first, rest) = input.split_once('\n').unwrap_or((input.as_str(), ""));
        (first.trim().to_string(), rest)
    } else {
        (code.clone(), input.as_str())
    };
    let code = &code;
    let ca_text = if ca_file.as_os_str() == "-" {
        Ok(rest.to_string())
    } else {
        std::fs::read_to_string(ca_file)
    };
    let Ok(ca_pem) = ca_text else {
        say.err(
            key!("cli-hub-failed"),
            &[("reason", format!("{}", ca_file.display()).into())],
        );
        return ExitCode::from(1);
    };
    // A file that holds no certificate fits no hub: said before the one-time code goes anywhere.
    if !agora_node::cert_renew::holds_certificate(&ca_pem) {
        say.err(
            key!("cli-enroll-ca-wrong"),
            &[("address", url.as_str().into())],
        );
        return ExitCode::from(1);
    }
    let before = EnrollmentStart::capture(o);
    // ADR-0212: asked before the save, since a running node sets the record aside at its next dial.
    let data = o.data.clone().unwrap_or_else(|| home().join("data"));
    let stays = agora_node::daemon::record_of_another_hub(&data, &ca_pem);
    match enroll_and_save_with_devices(&data, url, &ca_pem, code, id) {
        Ok((dir, devices)) => {
            let notice = if before.needs_restart() {
                key!("cli-enrolled-restart")
            } else {
                key!("cli-enrolled")
            };
            say.out(
                notice,
                &[
                    ("id", id.as_str().into()),
                    ("dir", dir.display().to_string().into()),
                ],
            );
            say_record_stays(say, stays);
            // ADR-0061: the owner is at this machine now; the devices they registered can be trusted here in one step. An old hub
            // sends none, and nothing is asked.
            if devices.is_empty() {
                ExitCode::SUCCESS
            } else {
                crate::trustcli::offer(say, o, &devices)
            }
        }
        Err(EnrollFailure::Refused(code)) => {
            say.err(key!("cli-enroll-refused"), &[("code", code.into())]);
            ExitCode::from(1)
        }
        Err(EnrollFailure::AnswerInvalid(what)) => {
            say.err(key!("cli-enroll-answer-invalid"), &[("what", what.into())]);
            ExitCode::from(1)
        }
        Err(EnrollFailure::Link(reason)) => {
            let key = enroll_link_key(&reason, agora_platform::NETWORK_SEND_NEEDS_PERMISSION);
            say.err(
                key,
                &[("address", url.as_str().into()), ("reason", reason.into())],
            );
            ExitCode::from(1)
        }
        Err(EnrollFailure::NotSaved(reason)) => {
            say.err(key!("cli-enroll-not-saved"), &[("reason", reason.into())]);
            ExitCode::from(1)
        }
        Err(EnrollFailure::Other(reason)) => {
            say.err(key!("cli-hub-failed"), &[("reason", reason.into())]);
            ExitCode::from(1)
        }
        Err(EnrollFailure::Ended(e)) => {
            let reason = crate::trustcli::link_reason(say, e);
            say.err(key!("cli-hub-failed"), &[("reason", reason.into())]);
            ExitCode::from(1)
        }
    }
}

/// ADR-0212: what a person who joined another Agora is told of the activity record from before, when there is one.
pub(crate) fn say_record_stays(say: &Say, folder: Option<PathBuf>) {
    if let Some(folder) = folder {
        let path = folder.display().to_string();
        say.out(key!("cli-record-stays"), &[("path", path.into())]);
    }
}

/// A guarded snapshot taken before joining or enrolling, so the CLI can say whether the running local node needs to restart.
pub(crate) struct EnrollmentStart {
    socket: PathBuf,
    link: std::io::Result<Option<(String, HubLink)>>,
    running: bool,
}

impl EnrollmentStart {
    pub(crate) fn capture(o: &Opts) -> Self {
        let socket = crate::socket_path(o);
        let link = load_link(socket.clone());
        let running = crate::frontdoor::node_is_there(&socket);
        Self {
            socket,
            link,
            running,
        }
    }

    pub(crate) fn needs_restart(&self) -> bool {
        let Ok(before) = &self.link else {
            // A busy or unreadable link folder gives us no reliable before value.
            return false;
        };
        let after = load_link(self.socket.clone()).ok().flatten();
        enrollment_needs_node_restart(
            self.running && crate::frontdoor::node_is_there(&self.socket),
            before
                .as_ref()
                .map(|(id, link)| (id.as_str(), link.ca_pem.as_str(), link.url.as_str())),
            after
                .as_ref()
                .map(|(id, link)| (id.as_str(), link.ca_pem.as_str(), link.url.as_str())),
        )
    }
}

/// The running node can follow one new link value at a time. A new identity, or a new CA and dial address together, needs a restart.
fn enrollment_needs_node_restart(
    running: bool,
    before: Option<(&str, &str, &str)>,
    after: Option<(&str, &str, &str)>,
) -> bool {
    if !running {
        return false;
    }
    match (before, after) {
        (None, Some(_)) => true,
        (Some((old_id, old_ca, old_url)), Some((new_id, new_ca, new_url))) => {
            old_id != new_id
                || (old_ca != new_ca && hub_dial_address(old_url) != hub_dial_address(new_url))
        }
        _ => false,
    }
}

/// Compare the address the uplink dials, including its default port, rather than URL spelling or path.
fn hub_dial_address(url: &str) -> Option<(bool, String, u16)> {
    let (tls, _, address) = agora_node::uplink_client::split_url(url).ok()?;
    let (host, port) = address.rsplit_once(':')?;
    Some((tls, host.to_ascii_lowercase(), port.parse().ok()?))
}

/// The words for an enrollment whose connection failed: on macOS (`needs_permission`) a refused dial names the Local Network permission.
fn enroll_link_key(reason: &str, needs_permission: bool) -> &'static str {
    use agora_node::link_state::{
        code_for_transport, no_route, NOT_PERMITTED, REFUSED, UNREACHABLE,
    };
    // The certificate file is not that of the hub that answered. Another fault of its certificate (it expired) keeps its own words.
    if ["UnknownIssuer", "BadSignature", "BadEncoding"]
        .iter()
        .any(|fault| reason.contains(&format!("invalid peer certificate: {fault}")))
    {
        return key!("cli-enroll-ca-wrong");
    }
    match code_for_transport(reason) {
        UNREACHABLE if needs_permission && no_route(reason) => key!("cli-enroll-kept-off"),
        NOT_PERMITTED if needs_permission => key!("cli-enroll-kept-off"),
        UNREACHABLE | NOT_PERMITTED | REFUSED => key!("cli-enroll-unreachable"),
        _ => key!("cli-hub-failed"),
    }
}

/// Why an enrollment ([`enroll_unless_linked`], [`enroll_and_save_with_devices`]) did not enroll this machine.
pub(crate) enum EnrollFailure {
    /// The hub refused, with this error code.
    Refused(String),
    /// The hub's answer is not one this machine may keep (t-832 F2300): the named check of
    /// [`agora_node::uplink_client::check_enroll_answer`] failed. Nothing was written.
    AnswerInvalid(&'static str),
    /// The hub was not reached, or the connection failed: the system's own text (F517957).
    Link(String),
    /// The hub took this machine, but the result could not be saved here (the system's text): the one-time code is used up.
    NotSaved(String),
    Other(String),
    /// The link ended in another way.
    Ended(LinkError),
}

/// Enrolls this machine with the hub at `url` (pinning `ca_pem`) under `id` with a one-time `code`, and keeps what the hub gave it in
/// the link folder, unless the folder already holds a link: then the hub is not asked and this is `Ok(false)`. The look, the enrollment
/// and the save hold the folder's guard together (audit F1030): two `agora` runs that start together enroll once, the second finding the
/// link of the first. Without it both enrolled under the same node id, the hub revoked the first certificate when it issued the second,
/// and the save that came last could keep the revoked one, which `node-id` then kept from ever being enrolled again.
pub(crate) fn enroll_unless_linked(
    url: &str,
    ca_pem: &str,
    code: &str,
    id: &str,
) -> Result<bool, EnrollFailure> {
    enroll_into(
        &link_dir(),
        &home().join("data"),
        LINK_GUARD_WAIT,
        url,
        ca_pem,
        id,
        false,
        &|csr| enroll(url, ca_pem, code, id, csr),
    )
    .map(|devices| devices.is_some())
}

/// Enrolls this machine into the link folder `dir`, asking the hub with `enroll` (given the certificate request) and waiting at most
/// `wait` for the folder's guard, which is held from the look at `node-id` to the end of the save. Without `replace` a folder that holds
/// a link is left as it is and the hub is not asked (`Ok(None)`); with it the link is replaced. Returns the devices the hub registered.
/// The answer is kept only once it passes [`agora_node::uplink_client::check_enroll_answer`] against `ca_pem`, the CA pinned for the
/// connection (t-832 F2300); otherwise nothing is written.
///
/// Every enrollment holds the guard across its whole look, enrollment and save (`agora node enroll` too, Codex review of F1030): the hub
/// keeps one live certificate per node id and revokes the earlier ones when it issues a new one, so of two enrollments of one machine
/// the one that asked the hub last has the certificate that works, and it must also be the one that saves last. With the guard held
/// from before the hub is asked to after the save, the enrollments of this machine ask and save in the same order.
#[allow(clippy::too_many_arguments)]
fn enroll_into(
    dir: &Path,
    data: &Path,
    wait: std::time::Duration,
    url: &str,
    ca_pem: &str,
    id: &str,
    replace: bool,
    enroll: &dyn Fn(&str) -> Result<agora_protocol::v1::EnrollResponse, LinkError>,
) -> Result<Option<Vec<agora_protocol::v1::DeviceInfo>>, EnrollFailure> {
    let held = hold_to_join(dir, data, wait).map_err(|e| EnrollFailure::Other(e.to_string()))?;
    if !replace && held.dir.join("node-id").exists() {
        return Ok(None);
    }
    let (key_pem, csr) =
        new_device_request().map_err(|_| EnrollFailure::Other("key generation".into()))?;
    match enroll(&csr) {
        Ok(r) => {
            let now = i64::try_from(server::now_ms() / 1000).unwrap_or(i64::MAX);
            agora_node::uplink_client::check_enroll_answer(
                ca_pem,
                &r.ca_pem,
                &r.cert_pem,
                id,
                &csr,
                now,
            )
            .map_err(EnrollFailure::AnswerInvalid)?;
            held.leave_other(data, &r.ca_pem)
                .and_then(|()| held.store(url, id, &r.ca_pem, &r.cert_pem, &key_pem))
                .map_err(|e| EnrollFailure::NotSaved(e.to_string()))?;
            Ok(Some(r.devices))
        }
        Err(LinkError::Refused(code)) => Err(EnrollFailure::Refused(code)),
        Err(LinkError::Transport(text)) => Err(EnrollFailure::Link(text)),
        Err(LinkError::Silent) => Err(EnrollFailure::Link("timed out".into())),
        Err(LinkError::Bad(text)) => Err(EnrollFailure::Other(text)),
        Err(e) => Err(EnrollFailure::Ended(e)),
    }
}

/// Enrolls this machine with the hub at `url` (pinning `ca_pem`) under `id` with a one-time `code`, keeps what the hub gave it in the
/// link folder (replacing any link there: `agora node enroll` is asked for by name), and returns the folder and the devices the hub
/// registered (ADR-0061: candidates the owner may trust here). The folder's guard is held from before the hub is asked to the end of the
/// save ([`enroll_into`]).
pub(crate) fn enroll_and_save_with_devices(
    data: &Path,
    url: &str,
    ca_pem: &str,
    code: &str,
    id: &str,
) -> Result<(PathBuf, Vec<agora_protocol::v1::DeviceInfo>), EnrollFailure> {
    let dir = link_dir();
    let devices = enroll_into(&dir, data, LINK_GUARD_WAIT, url, ca_pem, id, true, &|csr| {
        enroll(url, ca_pem, code, id, csr)
    })?;
    Ok((dir, devices.unwrap_or_default()))
}

/// The writes of [`HeldLink::store`] into `dir`, writing every file with `write` (the private-file helper: a temporary file made new and
/// renamed over the target, so a link planted at the target is replaced, never followed, and a stop never leaves half a file), waiting
/// at most `wait` for the folder's guard. For the tests of the order of the writes.
/// mac/agent-40 (RM-08): a tunnel process a hub before left running is ended at the next start, only while its start time is the
/// recorded one, and the record is forgotten.
#[cfg(all(test, unix))]
#[test]
fn a_tunnel_process_a_hub_before_left_running_is_ended() {
    #![allow(clippy::unwrap_used)]
    let dir = std::env::temp_dir().join(format!("agora-ssh-children-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut left = std::process::Command::new("sleep")
        .arg("60")
        .spawn()
        .unwrap();
    let mut other = std::process::Command::new("sleep")
        .arg("60")
        .spawn()
        .unwrap();
    let start = agora_platform::process_start_time(left.id()).unwrap();
    let file = dir.join(SSH_CHILDREN);
    // The left one as recorded, and the other under a start time that is not its own (an id another process took).
    std::fs::write(&file, format!("{} {start}\n{} 1\n", left.id(), other.id())).unwrap();
    // Recorded by a hub that still runs (this test's parent stands in for it): nothing is ended.
    let parent = std::os::unix::process::parent_id();
    let parent_start = agora_platform::process_start_time(parent).unwrap();
    let (left_id, left_start, other_id) = (
        left.id(),
        agora_platform::process_start_time(left.id()).unwrap(),
        other.id(),
    );
    let owned = |start: u64| {
        format!(
            "hub {parent} {start}\n{} {}\n{} 1\n",
            left_id, left_start, other_id
        )
    };
    std::fs::write(&file, owned(parent_start)).unwrap();
    end_left_tunnels(&file, false);
    assert!(
        left.try_wait().unwrap().is_none(),
        "a running hub's tunnel was ended"
    );
    assert!(file.exists());
    // Recorded by a hub that is gone (another start time): ended.
    std::fs::write(&file, owned(parent_start + 1)).unwrap();
    end_left_tunnels(&file, false);
    let t0 = std::time::Instant::now();
    while left.try_wait().unwrap().is_none() {
        assert!(
            t0.elapsed() < std::time::Duration::from_secs(10),
            "left running"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(
        other.try_wait().unwrap().is_none(),
        "another process was ended"
    );
    assert!(!file.exists());
    let _ = other.kill();
    let _ = other.wait();
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(test)]
fn store_into(
    dir: &Path,
    wait: std::time::Duration,
    files: [&str; 5],
    write: &dyn Fn(&Path, &[u8]) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let held = hold_link_within(dir, wait)?;
    write_link(&held.dir, files, write)
}

/// The writes of a save into `dir`, whose guard the caller holds. The order keeps the folder consistent at every point: `node-id` is
/// what says this machine is joined, so it is removed **first** (a machine being joined again looks un-joined while the new material
/// goes in) and written **last** (only a complete set looks joined). A failure at any step leaves a folder without `node-id`. The guard
/// held across the whole save means two saves that overlap (two `agora` runs enrolling at once, `agora join --replace` beside them)
/// never mix their files: one save ends whole before the other starts (audit F1000).
fn write_link(
    dir: &Path,
    [url, id, ca_pem, cert_pem, key_pem]: [&str; 5],
    write: &dyn Fn(&Path, &[u8]) -> std::io::Result<()>,
) -> std::io::Result<()> {
    // What a certificate renewal (ADR-0085) kept for the identity being replaced goes first, before anything is written: a save that
    // stops half way must never find the previous identity's pair, a request made for its certificate or its refusals and bring
    // them back.
    // `node-id` goes LAST of these: a removal that fails part way must never leave the old pair without the id that says whose it is.
    for name in [
        agora_node::link_renewal::PREVIOUS,
        agora_node::link_renewal::PENDING,
        agora_node::link_renewal::STATE,
        "node-id",
    ] {
        match std::fs::remove_file(dir.join(name)) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    write(&dir.join("key.pem"), key_pem.as_bytes())?;
    write(&dir.join("ca.pem"), ca_pem.as_bytes())?;
    write(&dir.join("cert.pem"), cert_pem.as_bytes())?;
    write(&dir.join("url"), url.as_bytes())?;
    write(&dir.join("node-id"), id.as_bytes())
}

/// The link folder, made if missing and resolved once, with its guard ([`link_guard`]) held until this is dropped: what is looked at in
/// it and saved into it meanwhile is never changed by another save, and a look and the save it decides are one step (audit F1030,
/// F1032). Every save of the link folder goes through one of these.
pub(crate) struct HeldLink {
    dir: PathBuf,
    _guard: std::fs::File,
    /// t-15663: the kept hub record's lock, taken before the guard ([`hold_to_join`]) and let go after it.
    record: Option<agora_node::hub_record::Held>,
}

impl HeldLink {
    /// The resolved folder.
    pub(crate) fn dir(&self) -> &Path {
        &self.dir
    }

    /// Keeps what enrollment (or pairing) gave this machine in the held folder: the hub's address, the node id, the CA, the certificate
    /// and the private key, every file readable by this user only ([`write_link`] for the order).
    pub(crate) fn store(
        &self,
        url: &str,
        id: &str,
        ca_pem: &str,
        cert_pem: &str,
        key_pem: &str,
    ) -> std::io::Result<()> {
        write_link(
            &self.dir,
            [url, id, ca_pem, cert_pem, key_pem],
            &agora_platform::write_private,
        )
    }

    /// The person joins the hub whose CA is `ca_pem`: what this machine keeps of another Agora's hub is set aside, never deleted, before
    /// the new link is saved ([`Self::store`]). In the data folder `data` that is its hub record, which would pin that Agora's CA again
    /// and tell its epoch to the new hub; in this folder the CAs and addresses from before its takeovers, whose names a takeover of the
    /// new hub needs. The folder is held with [`hold_to_join`]. A stop before the save leaves the old link, whose hub offers its record
    /// again.
    pub(crate) fn leave_other(&self, data: &Path, ca_pem: &str) -> std::io::Result<()> {
        let secs = server::now_ms() / 1000;
        if agora_node::hub_record::leave_for(data, ca_pem, secs, self.record.as_ref())?.is_none() {
            return Ok(());
        }
        for e in std::fs::read_dir(&self.dir)?.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with("ca.pem.before-") || name.starts_with("url.before-") {
                std::fs::rename(e.path(), self.dir.join(format!("left-{secs}.{name}")))?;
            }
        }
        Ok(())
    }
}

/// Holds the guard of the link folder `dir`, waiting as long as any holder may hold it ([`LINK_GUARD_WAIT`]); see [`HeldLink`].
pub(crate) fn hold_link(dir: &Path) -> std::io::Result<HeldLink> {
    hold_link_within(dir, LINK_GUARD_WAIT)
}

fn hold_link_within(dir: &Path, wait: std::time::Duration) -> std::io::Result<HeldLink> {
    std::fs::create_dir_all(dir)?;
    // Resolved once: the guard and every write name the same folder, also when `link` is a link that is pointed elsewhere meanwhile.
    let dir = std::fs::canonicalize(dir)?;
    let guard = link_guard(&dir, wait)?;
    close_link_folder(&dir);
    Ok(HeldLink {
        dir,
        _guard: guard,
        record: None,
    })
}

/// [`hold_link`] for a join, which may set the hub record kept in `data` aside ([`HeldLink::leave_other`]): that record's lock first, then
/// the guard, the order this machine's node takes them in (t-15663). So a join with a code gives up before the hub is asked. Without a
/// data folder there is no record and nothing to hold.
pub(crate) fn hold_to_join(
    dir: &Path,
    data: &Path,
    wait: std::time::Duration,
) -> std::io::Result<HeldLink> {
    let record = match agora_node::hub_record::hold(data, wait) {
        Ok(held) => Some(held),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    let held = hold_link_within(dir, wait)?;
    Ok(HeldLink { record, ..held })
}

/// Closes the resolved link folder to every other user (issue #877) without giving its owner anything (a folder kept read-only stays
/// so): today's files are written owner-only, but an older version wrote `url`, `node-id`, `ca.pem` and `cert.pem` under the umask,
/// where a Mac's `staff` group or a `D:\` ACL could read them. Every read (the node's start, `agora status`), save and enrollment
/// does it, also a read without the guard, so the next one closes what an older version left. A folder that cannot be changed
/// (another user's, a link, one shared on purpose) is used as it is, as before (no English on the person's terminal; a doctor line
/// for it is a possible follow-up).
fn close_link_folder(dir: &Path) {
    let _ = agora_platform::close_to_others(dir);
}

/// How long the link folder's guard is waited for: the longest a holder that is alive and working holds it (Codex review of F1030). An
/// enrollment holds it from its look at `node-id` to the end of its save, and `uplink_client::enroll` gives up on the hub after
/// [`SILENCE_DEADLINE`] for the connection and 15 s for the answer; the key, the request and the save take far less than the 10 s
/// margin. A save, a join's look and save and a read hold it for milliseconds. So a second `agora` that waits while the first enrolls is
/// never given up before the first ends; the wait runs out only when the holder is stopped or hangs (a holder that dies lets go at
/// once: the lock is the operating system's), and then the waiter fails with `TimedOut`, changing nothing.
pub(crate) const LINK_GUARD_WAIT: std::time::Duration =
    std::time::Duration::from_secs(SILENCE_DEADLINE.as_secs() + 15 + 10);

/// Holds `<dir>/lock` exclusively (an OS file lock, released when the returned file is dropped or the process ends), waiting at most
/// `wait` for another holder; `dir` is the resolved folder. The lock file is opened with `agora_platform::open_lock_private`: private
/// from its creation, never through a link, so another local user can neither hold it nor make it land on another file.
///
/// The error says which of two things happened. `TimedOut`: someone else held it (or kept the file from being opened) for the whole
/// wait. Any other: the guard cannot be had here at all, returned at once without waiting ([`lasting`]: no folder, a folder this user
/// cannot write in, a lock file that is a link or another user's); no save of this user can take it there either.
fn link_guard(dir: &Path, wait: std::time::Duration) -> std::io::Result<std::fs::File> {
    let lock = dir.join("lock");
    let end = std::time::Instant::now() + wait;
    let busy = || std::io::Error::from(std::io::ErrorKind::TimedOut);
    let pause = || std::thread::sleep(std::time::Duration::from_millis(20));
    loop {
        // On Windows an open can fail for a moment for a reason that clears (another program, such as a virus scanner, holding the file
        // just after it was written), so such an open is tried again within the wait (Codex review of F1031: only those).
        let file = match agora_platform::open_lock_private(&lock) {
            Ok(f) => f,
            Err(e) if lasting(&e) => return Err(e),
            Err(_) if std::time::Instant::now() < end => {
                pause();
                continue;
            }
            Err(_) => return Err(busy()),
        };
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(std::fs::TryLockError::WouldBlock) if std::time::Instant::now() < end => pause(),
            Err(std::fs::TryLockError::WouldBlock) => return Err(busy()),
            Err(std::fs::TryLockError::Error(e)) => return Err(e),
        }
    }
}

/// Whether an error opening the lock file is one that waiting does not clear: the folder or the file is missing, this user may not
/// write there (a read-only folder or file system, another user's file), the file is a link (refused as `InvalidInput`), or the system
/// does not do it. Anything else (a Windows sharing violation, which has no kind of its own, a busy or interrupted call) can clear.
fn lasting(e: &std::io::Error) -> bool {
    use std::io::ErrorKind as K;
    matches!(
        e.kind(),
        K::NotFound
            | K::PermissionDenied
            | K::ReadOnlyFilesystem
            | K::InvalidInput
            | K::NotADirectory
            | K::IsADirectory
            | K::Unsupported
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod store_tests {
    use super::*;
    use std::cell::Cell;

    /// A test's folder, removed when the test ends: also when it fails, or returns early where the platform cannot make a link.
    struct Tmp(PathBuf);

    impl std::ops::Deref for Tmp {
        type Target = PathBuf;
        fn deref(&self) -> &PathBuf {
            &self.0
        }
    }

    impl AsRef<Path> for Tmp {
        fn as_ref(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn tmp(name: &str) -> Tmp {
        let d = std::env::temp_dir().join(format!("agora-store-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        Tmp(d)
    }

    const NEW: [&str; 5] = ["wss://h:1", "new", "NEWCA", "NEWCERT", "NEWKEY"];

    /// How long a test waits to find a guard free that this process let go of. Not zero: a program another test thread starts holds a
    /// copy of each of this process's descriptors from its fork until it runs its program, the lock file's among them, and the lock is
    /// the open file's, so for that moment it stays held. Far shorter than [`LINK_GUARD_WAIT`], so a guard still held by mistake still
    /// fails the test.
    const FREE_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

    #[test]
    fn a_complete_store_has_every_file_and_node_id_last() {
        let dir = tmp("ok");
        let order = std::cell::RefCell::new(Vec::new());
        store_into(&dir, LINK_GUARD_WAIT, NEW, &|p, c| {
            order
                .borrow_mut()
                .push(p.file_name().unwrap().to_string_lossy().into_owned());
            agora_platform::write_private(p, c)
        })
        .unwrap();
        assert_eq!(order.borrow().last().unwrap(), "node-id");
        assert_eq!(std::fs::read_to_string(dir.join("node-id")).unwrap(), "new");
        assert_eq!(
            std::fs::read_to_string(dir.join("key.pem")).unwrap(),
            "NEWKEY"
        );
    }

    #[test]
    fn a_failure_between_any_two_writes_leaves_a_folder_that_does_not_look_joined() {
        for fail_at in 0..5 {
            let dir = tmp(&format!("fail{fail_at}"));
            // An older join is already there (the `--replace` case).
            std::fs::create_dir_all(&dir).unwrap();
            for (f, c) in [
                ("node-id", "old"),
                ("key.pem", "OLDKEY"),
                ("ca.pem", "OLDCA"),
                ("cert.pem", "OLDCERT"),
                ("url", "wss://old:1"),
            ] {
                std::fs::write(dir.join(f), c).unwrap();
            }
            let n = Cell::new(0);
            let r = store_into(&dir, LINK_GUARD_WAIT, NEW, &|p, c| {
                if n.replace(n.get() + 1) == fail_at {
                    return Err(std::io::Error::other("injected"));
                }
                agora_platform::write_private(p, c)
            });
            assert!(r.is_err());
            assert!(
                !dir.join("node-id").exists(),
                "a stop after {fail_at} writes left a machine that looks joined"
            );
        }
    }

    /// ADR-0085: a save of the link forgets what a renewal kept for the identity before it, first, so a save that stops half way never
    /// leaves the earlier identity's pair, its pending request or its refusals to be brought back.
    #[test]
    fn a_save_removes_what_a_renewal_kept_for_the_earlier_identity_before_writing_anything() {
        for fail_at in 0..6 {
            let dir = tmp(&format!("renewal{fail_at}"));
            std::fs::create_dir_all(&dir).unwrap();
            for f in [
                "previous.pem",
                "renew-pending.pem",
                "renew-state",
                "node-id",
            ] {
                std::fs::write(dir.join(f), "old").unwrap();
            }
            let n = Cell::new(0);
            // fail_at 5 is no failure at all.
            let _ = store_into(&dir, LINK_GUARD_WAIT, NEW, &|p, c| {
                if n.replace(n.get() + 1) == fail_at {
                    return Err(std::io::Error::other("injected"));
                }
                agora_platform::write_private(p, c)
            });
            for f in ["previous.pem", "renew-pending.pem", "renew-state"] {
                assert!(
                    !dir.join(f).exists(),
                    "{f} survived a save that stopped after {fail_at} writes"
                );
            }
        }
    }

    /// A removal that fails must not have taken `node-id` already: the old pair is never left without the id that says whose it is.
    #[test]
    fn a_removal_that_fails_leaves_the_old_node_id() {
        let dir = tmp("keepid");
        std::fs::create_dir_all(dir.join("renew-state").join("inside")).unwrap();
        std::fs::write(dir.join("node-id"), "old").unwrap();
        std::fs::write(dir.join("previous.pem"), "old").unwrap();
        let r = store_into(&dir, LINK_GUARD_WAIT, NEW, &agora_platform::write_private);
        assert!(r.is_err());
        assert_eq!(std::fs::read_to_string(dir.join("node-id")).unwrap(), "old");
        assert!(!dir.join("previous.pem").exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_planted_at_a_target_is_replaced_not_followed() {
        let dir = tmp("link");
        std::fs::create_dir_all(&dir).unwrap();
        let victim = dir.join("victim");
        std::fs::write(&victim, "keep").unwrap();
        for f in ["ca.pem", "cert.pem", "url", "node-id", "key.pem"] {
            std::os::unix::fs::symlink(&victim, dir.join(f)).unwrap();
        }
        store_into(&dir, LINK_GUARD_WAIT, NEW, &agora_platform::write_private).unwrap();
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "keep");
        assert_eq!(
            std::fs::read_to_string(dir.join("ca.pem")).unwrap(),
            "NEWCA"
        );
        assert!(!std::fs::symlink_metadata(dir.join("url"))
            .unwrap()
            .file_type()
            .is_symlink());
    }

    /// A link folder that is itself a link (to another disk, say) is saved into as before; only the lock file is never reached
    /// through a link (review of the F1000 guard).
    #[test]
    fn a_link_folder_that_is_itself_a_link_is_still_saved_into() {
        let base = tmp("linked-folder");
        let real = base.join("real");
        std::fs::create_dir_all(&real).unwrap();
        let dir = base.join("link");
        // Only where the platform makes links without privileges.
        if agora_platform::symlink(&real, &dir).is_err() {
            return;
        }
        store_into(&dir, LINK_GUARD_WAIT, NEW, &agora_platform::write_private).unwrap();
        assert_eq!(
            std::fs::read_to_string(real.join("node-id")).unwrap(),
            "new"
        );
        let _ = std::fs::remove_dir_all(base);
    }

    /// Audit F1000: a second save that starts while the first is between its key and its certificate (two `agora` runs enrolling at
    /// once) used to run to the end and leave `node-id` over the key of one enrollment and the certificate of the other. The order is
    /// forced: the first save's writer starts the second one. It is kept out (told not to wait, `TimedOut`, nothing written) and
    /// the first ends whole; the guard is free again after a save that failed.
    #[test]
    fn overlapping_saves_never_mix_two_enrollments() {
        let dir = tmp("overlap");
        let other = ["wss://o:1", "other", "OTHERCA", "OTHERCERT", "OTHERKEY"];
        let second = std::cell::RefCell::new(None);
        store_into(&dir, LINK_GUARD_WAIT, NEW, &|p, c| {
            agora_platform::write_private(p, c)?;
            if p.file_name().is_some_and(|n| n == "key.pem") && second.borrow().is_none() {
                let r = store_into(
                    &dir,
                    std::time::Duration::ZERO,
                    other,
                    &agora_platform::write_private,
                );
                *second.borrow_mut() = Some(r.map_err(|e| e.kind()));
            }
            Ok(())
        })
        .unwrap();
        assert_eq!(*second.borrow(), Some(Err(std::io::ErrorKind::TimedOut)));
        for (f, want) in [
            ("node-id", "new"),
            ("key.pem", "NEWKEY"),
            ("cert.pem", "NEWCERT"),
            ("ca.pem", "NEWCA"),
            ("url", "wss://h:1"),
        ] {
            assert_eq!(std::fs::read_to_string(dir.join(f)).unwrap(), want, "{f}");
        }

        let failed = store_into(&dir, LINK_GUARD_WAIT, other, &|p, c| {
            if p.file_name().is_some_and(|n| n == "cert.pem") {
                return Err(std::io::Error::other("injected"));
            }
            agora_platform::write_private(p, c)
        });
        assert!(failed.is_err());
        assert!(link_guard(&dir, FREE_WAIT).is_ok());
        store_into(&dir, LINK_GUARD_WAIT, other, &agora_platform::write_private).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("key.pem")).unwrap(),
            "OTHERKEY"
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("cert.pem")).unwrap(),
            "OTHERCERT"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The hub CA of the enrollment tests: what they pin, and what [`answer`] issues from.
    fn test_ca() -> &'static agora_hub::ca::Ca {
        static CA: std::sync::OnceLock<agora_hub::ca::Ca> = std::sync::OnceLock::new();
        CA.get_or_init(|| agora_hub::ca::Ca::generate("hub CA").unwrap())
    }

    /// A right answer to an enrollment as `me` with the request `csr`: a certificate the test CA issues for it, and that CA.
    fn answer(csr: &str) -> agora_protocol::v1::EnrollResponse {
        agora_protocol::v1::EnrollResponse {
            cert_pem: test_ca().issue_node("me", csr).unwrap().cert_pem,
            ca_pem: test_ca().cert_pem().into(),
            ..Default::default()
        }
    }

    /// Audit F1030: two `agora` runs that start together on a machine with no link used to both pass `up`'s look at `node-id` and both
    /// enroll under the same node id; the hub revokes the first certificate when it issues the second, and the save that came last
    /// could keep the revoked one. The order is forced: a second run starts while the first is asking the hub. It is kept out by the
    /// guard (told not to wait, it fails and asks nothing); a run after the first finds the link and asks nothing either.
    #[test]
    fn two_runs_enrolling_at_once_ask_the_hub_once() {
        let dir = tmp("enroll-once");
        let second = std::cell::RefCell::new(None);
        let kept = std::cell::RefCell::new(String::new());
        let pin = test_ca().cert_pem();
        let first = enroll_into(
            &dir,
            &dir,
            LINK_GUARD_WAIT,
            "wss://h:1",
            pin,
            "me",
            false,
            &|csr| {
                let asked = Cell::new(false);
                let r = enroll_into(
                    &dir,
                    &dir,
                    std::time::Duration::ZERO,
                    "wss://h:1",
                    pin,
                    "me",
                    false,
                    &|csr| {
                        asked.set(true);
                        Ok(answer(csr))
                    },
                );
                *second.borrow_mut() =
                    Some((matches!(r, Err(EnrollFailure::Other(_))), asked.get()));
                let a = answer(csr);
                *kept.borrow_mut() = a.cert_pem.clone();
                Ok(a)
            },
        );
        assert!(matches!(first, Ok(Some(_))));
        assert_eq!(*second.borrow(), Some((true, false)));
        let later = enroll_into(
            &dir,
            &dir,
            LINK_GUARD_WAIT,
            "wss://h:1",
            pin,
            "me",
            false,
            &|_| panic!("a machine with a link asked the hub again"),
        );
        assert!(matches!(later, Ok(None)));
        assert_eq!(std::fs::read_to_string(dir.join("node-id")).unwrap(), "me");
        assert_eq!(
            std::fs::read_to_string(dir.join("cert.pem")).unwrap(),
            *kept.borrow()
        );
        // A refusal saves nothing and leaves the guard free for the next run.
        let refused = tmp("enroll-refused");
        let r = enroll_into(
            &refused,
            &refused,
            LINK_GUARD_WAIT,
            "wss://h:1",
            pin,
            "me",
            false,
            &|_| Err(LinkError::Refused("enroll.bad_code".into())),
        );
        assert!(matches!(r, Err(EnrollFailure::Refused(c)) if c == "enroll.bad_code"));
        assert!(!refused.join("node-id").exists());
        assert!(hold_link_within(&refused, FREE_WAIT).is_ok());
        let _ = std::fs::remove_dir_all(dir);
        let _ = std::fs::remove_dir_all(refused);
    }

    /// t-15485: joining another Agora sets the hub record of the one before aside, with the CAs from before its takeovers, and saves the
    /// new link after it. A refusal or a lost connection moves nothing; joining the same hub again keeps the record; a stop between the
    /// two leaves the old link as it was.
    #[test]
    fn joining_another_agora_leaves_the_hub_record_of_the_one_before() {
        use agora_node::hub_record;
        let ca = test_ca();
        let other = agora_hub::ca::Ca::generate("another CA").unwrap();
        let of = |pem: &str| agora_protocol::v1::HubRecord {
            epoch: 2,
            ca_fingerprint: hub_record::fingerprints(pem)[0].clone(),
            ca_cert_pem: pem.into(),
            ..Default::default()
        };
        let machine = |name: &str, r: &agora_protocol::v1::HubRecord| {
            let d = tmp(name);
            let (link, data) = (d.join("link"), d.join("data"));
            std::fs::create_dir_all(&link).unwrap();
            std::fs::create_dir_all(&data).unwrap();
            for (f, text) in [
                ("node-id", "me"),
                ("ca.pem", "old"),
                ("ca.pem.before-2", "older"),
            ] {
                std::fs::write(link.join(f), text).unwrap();
            }
            hub_record::keep(&data, r, "").unwrap();
            (d, link, data)
        };
        type Ask<'a> = &'a dyn Fn(&str) -> Result<agora_protocol::v1::EnrollResponse, LinkError>;
        let join = |link: &Path, data: &Path, ask: Ask| {
            enroll_into(
                link,
                data,
                FREE_WAIT,
                "wss://h:1",
                ca.cert_pem(),
                "me",
                true,
                ask,
            )
        };
        let (d, link, data) = machine("leave-other", &of(other.cert_pem()));
        assert!(join(&link, &data, &|_| Err(LinkError::Refused(
            "enroll.bad_code".into()
        )))
        .is_err());
        assert!(join(&link, &data, &|_| Err(LinkError::Silent)).is_err());
        assert_eq!(hub_record::epoch(&data), 2);
        assert_eq!(std::fs::read_to_string(link.join("ca.pem")).unwrap(), "old");
        // t-15663: another process holds the kept record: the join ends before the hub is asked, with the folder free again.
        let other_process = hub_record::hold(&data, FREE_WAIT).unwrap();
        let asked = Cell::new(false);
        let ask = |csr: &str| {
            asked.set(true);
            Ok(answer(csr))
        };
        assert!(join(&link, &data, &ask).is_err());
        assert!(!asked.get());
        assert!(hold_link_within(&link, FREE_WAIT).is_ok());
        drop(other_process);
        assert_eq!(hub_record::epoch(&data), 2);
        // The stop between the two.
        let held = hold_to_join(&link, &data, FREE_WAIT).unwrap();
        held.leave_other(&data, ca.cert_pem()).unwrap();
        drop(held);
        assert_eq!(hub_record::epoch(&data), 0);
        assert_eq!(std::fs::read_to_string(link.join("ca.pem")).unwrap(), "old");
        assert!(link.join("node-id").exists());
        assert!(!link.join("ca.pem.before-2").exists());
        hub_record::keep(&data, &of(other.cert_pem()), "").unwrap();
        assert!(matches!(
            join(&link, &data, &|csr| Ok(answer(csr))),
            Ok(Some(_))
        ));
        assert_eq!(hub_record::epoch(&data), 0);
        assert_eq!(hub_record::left(&data).len(), 2);
        assert_eq!(
            std::fs::read_to_string(link.join("ca.pem")).unwrap(),
            ca.cert_pem()
        );
        let _ = std::fs::remove_dir_all(d);
        let (d, link, data) = machine("leave-same", &of(ca.cert_pem()));
        assert!(matches!(
            join(&link, &data, &|csr| Ok(answer(csr))),
            Ok(Some(_))
        ));
        assert_eq!(hub_record::epoch(&data), 2);
        assert!(link.join("ca.pem.before-2").exists());
        let _ = std::fs::remove_dir_all(d);
    }

    /// t-832 F2300: what the hub answers an enrollment is kept only when it is right for this machine: a certificate for another key
    /// or another node id, or a CA that is not the one pinned, is refused (each by its check's name) and nothing is written; the right
    /// answer is kept, also when the certificate starts an hour after this machine's clock (a clock behind, ADR-0085 Amendment A).
    #[test]
    fn an_enrollment_answer_is_kept_only_when_it_is_right_for_this_machine() {
        let ca = test_ca();
        let other_ca = agora_hub::ca::Ca::generate("another CA").unwrap();
        let (_, other_csr) = agora_hub::ca::new_device_request().unwrap();
        let d = tmp("f2300-good");
        let r = enroll_into(
            &d,
            &d,
            LINK_GUARD_WAIT,
            "wss://h:1",
            ca.cert_pem(),
            "me",
            true,
            &|csr| Ok(answer(csr)),
        );
        assert!(matches!(r, Ok(Some(_))));
        assert!(d.join("node-id").exists());
        let _ = std::fs::remove_dir_all(&d);
        type Answer<'a> = &'a dyn Fn(&str) -> agora_protocol::v1::EnrollResponse;
        let cases: [(&str, Answer); 4] = [
            ("key", &|_csr: &str| agora_protocol::v1::EnrollResponse {
                cert_pem: ca.issue_node("me", &other_csr).unwrap().cert_pem,
                ca_pem: ca.cert_pem().into(),
                ..Default::default()
            }),
            ("subject", &|csr: &str| agora_protocol::v1::EnrollResponse {
                cert_pem: ca.issue_node("someone-else", csr).unwrap().cert_pem,
                ca_pem: ca.cert_pem().into(),
                ..Default::default()
            }),
            ("ca", &|csr: &str| agora_protocol::v1::EnrollResponse {
                cert_pem: other_ca.issue_node("me", csr).unwrap().cert_pem,
                ca_pem: other_ca.cert_pem().into(),
                ..Default::default()
            }),
            // The pinned CA named, but the certificate from another one.
            ("chain", &|csr: &str| agora_protocol::v1::EnrollResponse {
                cert_pem: other_ca.issue_node("me", csr).unwrap().cert_pem,
                ca_pem: ca.cert_pem().into(),
                ..Default::default()
            }),
        ];
        for (i, (what, bad)) in cases.iter().enumerate() {
            let d = tmp(&format!("f2300-bad-{i}"));
            let r = enroll_into(
                &d,
                &d,
                LINK_GUARD_WAIT,
                "wss://h:1",
                ca.cert_pem(),
                "me",
                true,
                &|csr| Ok(bad(csr)),
            );
            assert!(
                matches!(r, Err(EnrollFailure::AnswerInvalid(w)) if w == *what),
                "{what}"
            );
            assert!(
                !d.join("node-id").exists() && !d.join("cert.pem").exists(),
                "{what}"
            );
            assert!(hold_link_within(&d, FREE_WAIT).is_ok(), "{what}");
            let _ = std::fs::remove_dir_all(&d);
        }
        // A clock an hour behind: the certificate starts an hour after this machine's now, and is still kept.
        let (_, csr) = agora_hub::ca::new_device_request().unwrap();
        let a = answer(&csr);
        let now = i64::try_from(server::now_ms() / 1000).unwrap();
        assert_eq!(
            agora_node::uplink_client::check_enroll_answer(
                ca.cert_pem(),
                &a.ca_pem,
                &a.cert_pem,
                "me",
                &csr,
                now - 3600
            ),
            Ok(())
        );
        // A day and more behind is past ADR-0085 Amendment A's allowance.
        assert_eq!(
            agora_node::uplink_client::check_enroll_answer(
                ca.cert_pem(),
                &a.ca_pem,
                &a.cert_pem,
                "me",
                &csr,
                now - 25 * 3600
            ),
            Err("validity")
        );
    }

    /// Audit F1031: the node's start read the five files one by one with no guard, so a save between two reads (`agora join
    /// --replace` while the node starts) gave it one link's `node-id` and another's key and certificate. The order is forced: right
    /// after `node-id` is read, a save tries to start. It is kept out until the read is over (told not to wait, it fails), and what
    /// was read is one link.
    #[test]
    fn a_read_of_the_link_never_sees_half_a_save() {
        let dir = tmp("read-whole");
        store_into(&dir, LINK_GUARD_WAIT, NEW, &agora_platform::write_private).unwrap();
        let other = ["wss://o:1", "other", "OTHERCA", "OTHERCERT", "OTHERKEY"];
        let save = std::cell::RefCell::new(None);
        let got = load_from(&dir, LINK_GUARD_WAIT, PathBuf::from("socket"), &|p| {
            let text = std::fs::read_to_string(p);
            if p.file_name().is_some_and(|n| n == "node-id") && save.borrow().is_none() {
                let r = hold_link_within(&dir, std::time::Duration::ZERO)
                    .and_then(|h| write_link(&h.dir, other, &agora_platform::write_private));
                *save.borrow_mut() = Some(r.map_err(|e| e.kind()));
            }
            text
        })
        .unwrap()
        .unwrap();
        assert_eq!(*save.borrow(), Some(Err(std::io::ErrorKind::TimedOut)));
        assert_eq!(
            (got.0.as_str(), got.1.url.as_str(), got.1.ca_pem.as_str()),
            ("new", "wss://h:1", "NEWCA")
        );
        assert_eq!(
            (got.1.cert_pem.as_str(), got.1.key_pem.as_str()),
            ("NEWCERT", "NEWKEY")
        );
        // The guard is free once the read is over.
        assert!(hold_link_within(&dir, FREE_WAIT).is_ok());
        // No folder: nothing, and reading makes none.
        let missing = tmp("read-missing");
        assert!(matches!(
            load_from(&missing, LINK_GUARD_WAIT, PathBuf::from("socket"), &|p| {
                std::fs::read_to_string(p)
            }),
            Ok(None)
        ));
        assert!(!missing.exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Codex review of F1030: `agora node enroll` asked the hub outside the guard, so it could get its certificate while `agora`'s own
    /// enrollment held the guard and had not asked yet; that one then got a newer certificate for the same node id (the hub revoked the
    /// first), saved it, and the command by name, once it had the guard, saved the revoked one over it. The order is forced: the command
    /// by name starts while the other enrollment holds the guard and before it asks, and the "hub" numbers what it issues. The command
    /// by name asks only after the other saved, so the folder ends with the certificate issued last, the one the hub keeps.
    #[test]
    fn an_enrollment_by_name_asks_the_hub_only_after_one_under_way_has_saved() {
        let dir = tmp("enroll-by-name");
        let issued = std::sync::Mutex::new(Vec::<(&str, String)>::new());
        let hub = |who: &'static str,
                   csr: &str|
         -> Result<agora_protocol::v1::EnrollResponse, LinkError> {
            let a = answer(csr);
            issued.lock().unwrap().push((who, a.cert_pem.clone()));
            Ok(a)
        };
        let by_name = std::sync::Mutex::new(None);
        let pin = test_ca().cert_pem();
        let (d, h, b) = (&dir, &hub, &by_name);
        std::thread::scope(|s| {
            let first = enroll_into(
                d,
                d,
                LINK_GUARD_WAIT,
                "wss://h:1",
                pin,
                "me",
                false,
                &|csr| {
                    s.spawn(move || {
                        let r = enroll_into(
                            d,
                            d,
                            LINK_GUARD_WAIT,
                            "wss://h:1",
                            pin,
                            "me",
                            true,
                            &|csr| h("by name", csr),
                        );
                        *b.lock().unwrap() = Some(r.is_ok());
                    });
                    // Time for the command by name to ask the hub, were it not kept out.
                    std::thread::sleep(std::time::Duration::from_millis(300));
                    h("agora", csr)
                },
            );
            assert!(matches!(first, Ok(Some(_))));
        });
        assert_eq!(*by_name.lock().unwrap(), Some(true));
        let issued = issued.into_inner().unwrap();
        assert_eq!(
            issued.iter().map(|(w, _)| *w).collect::<Vec<_>>(),
            ["agora", "by name"]
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("cert.pem")).unwrap(),
            issued[1].1
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Codex re-review of F1031: a link folder that is there but cannot be resolved or entered is an error, not "no link" (the node would
    /// start unlinked). Here: a path through a file, a link to a missing folder, and a folder this user may not enter.
    /// Issue #877: an older version wrote `url`, `node-id`, `ca.pem` and `cert.pem` under the umask in an open folder. A read of
    /// the link (the node's start) and a save both close it to other users, which on Unix closes every file below it.
    #[cfg(unix)]
    #[test]
    fn a_link_folder_an_older_version_left_open_is_closed_by_the_next_read_or_save() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |d: &Path| std::fs::metadata(d).unwrap().permissions().mode() & 0o777;
        let open = |name: &str| {
            let dir = tmp(name);
            store_into(&dir, LINK_GUARD_WAIT, NEW, &agora_platform::write_private).unwrap();
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
            dir
        };
        let read = open("old-open-read");
        let got = load_from(&read, LINK_GUARD_WAIT, PathBuf::from("socket"), &|p| {
            std::fs::read_to_string(p)
        });
        assert!(matches!(got, Ok(Some(_))));
        assert_eq!(mode(&read), 0o700);
        let saved = open("old-open-save");
        drop(hold_link_within(&saved, FREE_WAIT).unwrap());
        assert_eq!(mode(&saved), 0o700);
        let _ = std::fs::remove_dir_all(read);
        let _ = std::fs::remove_dir_all(saved);
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_that_cannot_be_resolved_is_an_error_not_no_link() {
        let base = tmp("read-unresolvable");
        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(base.join("file"), "x").unwrap();
        let got = load_from(
            &base.join("file").join("link"),
            LINK_GUARD_WAIT,
            PathBuf::from("socket"),
            &|p| std::fs::read_to_string(p),
        );
        assert!(got.is_err_and(|e| e.kind() != std::io::ErrorKind::TimedOut));
        // A link folder that is a link to something missing (a volume not mounted): an error too.
        let dangling = base.join("dangling");
        std::os::unix::fs::symlink(base.join("unmounted"), &dangling).unwrap();
        let got = load_from(&dangling, LINK_GUARD_WAIT, PathBuf::from("socket"), &|p| {
            std::fs::read_to_string(p)
        });
        assert!(got.is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound));
        // A link folder this user may not enter: an error, not "no link" (unless the system lets this user in anyway, as for root).
        let shut = base.join("shut");
        store_into(&shut, LINK_GUARD_WAIT, NEW, &agora_platform::write_private).unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o000)).unwrap();
        let entered = std::fs::read_to_string(shut.join("node-id")).is_ok();
        let got = load_from(&shut, LINK_GUARD_WAIT, PathBuf::from("socket"), &|p| {
            std::fs::read_to_string(p)
        });
        std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o700)).unwrap();
        if !entered {
            assert!(got.is_err_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied));
        }
        let _ = std::fs::remove_dir_all(base);
    }

    /// Codex review of F1031: a read that waited out the guard used to read anyway, so a save held up past the wait could again be
    /// read half. Now nothing is read and the read says `TimedOut`.
    #[test]
    fn a_read_never_goes_past_a_guard_another_holds() {
        let dir = tmp("read-busy");
        store_into(&dir, LINK_GUARD_WAIT, NEW, &agora_platform::write_private).unwrap();
        let held = hold_link_within(&dir, LINK_GUARD_WAIT).unwrap();
        let read_any = Cell::new(false);
        let got = load_from(
            &dir,
            std::time::Duration::ZERO,
            PathBuf::from("socket"),
            &|p| {
                read_any.set(true);
                std::fs::read_to_string(p)
            },
        );
        assert_eq!(
            got.map(|l| l.is_some()).map_err(|e| e.kind()),
            Err(std::io::ErrorKind::TimedOut)
        );
        assert!(!read_any.get());
        drop(held);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Codex review of F1031: an error opening the lock file that waiting cannot clear used to be tried again for the whole wait, so a
    /// link folder where the guard cannot be had added that wait to every start of the node. Such a folder (here: `lock` is a folder,
    /// which no save can lock either) is read at once, without the guard. Errors that can clear are still waited out.
    #[test]
    fn a_folder_where_the_guard_cannot_be_had_is_read_at_once() {
        let dir = tmp("read-no-guard");
        store_into(&dir, LINK_GUARD_WAIT, NEW, &agora_platform::write_private).unwrap();
        std::fs::remove_file(dir.join("lock")).unwrap();
        std::fs::create_dir(dir.join("lock")).unwrap();
        let start = std::time::Instant::now();
        let got = load_from(&dir, LINK_GUARD_WAIT, PathBuf::from("socket"), &|p| {
            std::fs::read_to_string(p)
        })
        .unwrap()
        .unwrap();
        assert!(start.elapsed() < std::time::Duration::from_secs(5));
        assert_eq!((got.0.as_str(), got.1.key_pem.as_str()), ("new", "NEWKEY"));
        for k in [
            std::io::ErrorKind::NotFound,
            std::io::ErrorKind::PermissionDenied,
            std::io::ErrorKind::ReadOnlyFilesystem,
            std::io::ErrorKind::InvalidInput,
        ] {
            assert!(lasting(&std::io::Error::from(k)), "{k:?}");
        }
        for k in [
            std::io::ErrorKind::WouldBlock,
            std::io::ErrorKind::Interrupted,
            std::io::ErrorKind::Other,
        ] {
            assert!(!lasting(&std::io::Error::from(k)), "{k:?}");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Codex review of F1031: the guard was taken in the resolved folder but the files were read by the path given, so a link folder
    /// that is itself a link, pointed elsewhere between the two, was read in another folder than the one held. Every read now goes
    /// through the resolved folder.
    #[test]
    fn a_read_goes_through_the_folder_whose_guard_it_holds() {
        let base = tmp("read-resolved");
        let real = base.join("real");
        store_into(&real, LINK_GUARD_WAIT, NEW, &agora_platform::write_private).unwrap();
        let dir = base.join("link");
        // Only where the platform makes links without privileges.
        if agora_platform::symlink(&real, &dir).is_err() {
            return;
        }
        let resolved = std::fs::canonicalize(&real).unwrap();
        let outside = Cell::new(false);
        let got = load_from(&dir, LINK_GUARD_WAIT, PathBuf::from("socket"), &|p| {
            outside.set(outside.get() || !p.starts_with(&resolved));
            std::fs::read_to_string(p)
        })
        .unwrap();
        assert!(got.is_some());
        assert!(!outside.get());
        let _ = std::fs::remove_dir_all(base);
    }
}

/// What enrollment left on this machine, if anything: the node id and how to dial the hub. `TimedOut` when another command held the link
/// folder for longer than any of them holds it working ([`LINK_GUARD_WAIT`]): the folder is then not read at all (it may be half
/// saved), and the caller fails rather than start with no link or half of one. Any other error: the folder is there but could not be
/// resolved, and the caller fails as well.
pub fn load_link(socket: PathBuf) -> std::io::Result<Option<(String, HubLink)>> {
    load_from(&link_dir(), LINK_GUARD_WAIT, socket, &|p| {
        std::fs::read_to_string(p)
    })
}

/// [`load_link`] from `dir`, waiting at most `wait` for its guard and reading each file with `read`. The five files are read under the
/// folder's guard (audit F1031): a save that runs meanwhile (`agora join --replace`, an `agora` enrolling while the node starts) is seen
/// whole or not at all, never one link's `node-id` with another's key and certificate. The folder is resolved once and the files are
/// read through that same folder the guard is held in (Codex review of F1031).
///
/// No folder is no link. Where the guard cannot be had at all (a folder this user cannot write in, a read-only one say) the files are read without it,
/// at once: no save of this user can take the guard there either, so none runs to be seen half. Where another holder kept it for the
/// whole wait, nothing is read: that is `TimedOut` (Codex review of F1031: a read past a busy guard could again be half a save).
fn load_from(
    dir: &Path,
    wait: std::time::Duration,
    socket: PathBuf,
    read: &dyn Fn(&Path) -> std::io::Result<String>,
) -> std::io::Result<Option<(String, HubLink)>> {
    let resolved = resolve_link_folder(dir)?;
    let Some(dir) = resolved else {
        return Ok(None);
    };
    let _guard = match link_guard(&dir, wait) {
        Ok(g) => Some(g),
        Err(e) if e.kind() == std::io::ErrorKind::TimedOut => return Err(e),
        Err(_) => None,
    };
    // A stop in the middle of a certificate renewal (ADR-0085) left the certificate and key as two halves: finish it, or go back to the
    // pair that was in use, before anything reads them. Only under the guard: without it a renewal may be running.
    if _guard.is_some() {
        agora_node::link_renewal::recover(&dir, &agora_node::link_renewal::Real);
    }
    close_link_folder(&dir);
    link_files(&dir, socket, read)
}

/// The link folder `dir`, resolved, or `None` when there is none. Never the path given instead: a folder made after the look could be
/// mid-save (Codex re-review of F1031). A folder that is there but cannot be resolved is an error, not "no link", so the node does not
/// start as an unlinked one: a link to something missing (a volume that is not mounted) too. Whatever appeared between the two looks
/// (a folder an enrollment just made, a link whose target just came back) is resolved again, a few times, so the read waits for that
/// enrollment's guard; what still cannot be resolved then is the error.
fn resolve_link_folder(dir: &Path) -> std::io::Result<Option<PathBuf>> {
    let mut tries = 0;
    loop {
        match std::fs::canonicalize(dir) {
            Ok(resolved) => return Ok(Some(resolved)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                match std::fs::symlink_metadata(dir) {
                    Err(_) => return Ok(None),
                    Ok(_) if tries >= 3 => return Err(e),
                    Ok(_) => tries += 1,
                }
            }
            Err(e) => return Err(e),
        }
    }
}

/// The five files of the link folder `dir`, if `node-id` and the others are all there. A file that is not there is no link (a save
/// that stopped part way leaves no `node-id`, audit F1000); any other failure to read one (a folder this user may not enter) is an
/// error, not "no link" (Codex re-review of F1031).
fn link_files(
    dir: &Path,
    socket: PathBuf,
    read: &dyn Fn(&Path) -> std::io::Result<String>,
) -> std::io::Result<Option<(String, HubLink)>> {
    let read = |n: &str| match read(&dir.join(n)) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    };
    let Some(id) = read("node-id")? else {
        return Ok(None);
    };
    let (Some(url), Some(ca_pem), Some(cert_pem), Some(key_pem)) = (
        read("url")?,
        read("ca.pem")?,
        read("cert.pem")?,
        read("key.pem")?,
    ) else {
        return Ok(None);
    };
    Ok(Some((
        id.trim().to_string(),
        HubLink {
            shared: None,
            url: url.trim().to_string(),
            ca_pem,
            cert_pem,
            key_pem,
            commands: Some(socket),
            mesh_out: None,
            grants: None,
            mesh: None,
            devices: None,
            state_dir: None,
            certs: None,
            spawner: None,
            holder_confined: None,
        },
    )))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn reenrollment_restart_notice_matches_live_link_changes() {
        let old = Some(("node", "old CA", "wss://Hub.example:443/old"));
        for (running, after, warn) in [
            (
                true,
                Some(("node", "old CA", "wss://hub.example/new")),
                false,
            ),
            (true, Some(("node", "old CA", "wss://other.example")), false),
            (true, Some(("node", "new CA", "wss://hub.example")), false),
            (true, Some(("node", "new CA", "wss://other.example")), true),
            (
                true,
                Some(("other node", "old CA", "wss://hub.example")),
                true,
            ),
            (
                false,
                Some(("node", "new CA", "wss://other.example")),
                false,
            ),
            (true, None, false),
        ] {
            assert_eq!(enrollment_needs_node_restart(running, old, after), warn);
        }
        assert!(enrollment_needs_node_restart(
            true,
            None,
            Some(("node", "new CA", "wss://other.example"))
        ));
        assert_eq!(
            hub_dial_address("wss://HUB.example:0443/path"),
            hub_dial_address("wss://hub.example")
        );
    }

    /// F517957: an enrollment whose dial failed says so in words; only a refusal by macOS names its permission.
    #[test]
    fn an_enrollment_that_reached_nothing_says_why() {
        for (reason, mac, other) in [
            (
                "No route to host (os error 65)",
                "cli-enroll-kept-off",
                "cli-enroll-unreachable",
            ),
            (
                "Operation not permitted (os error 1)",
                "cli-enroll-kept-off",
                "cli-enroll-unreachable",
            ),
            (
                "Host is down (os error 64)",
                "cli-enroll-unreachable",
                "cli-enroll-unreachable",
            ),
            (
                "timed out",
                "cli-enroll-unreachable",
                "cli-enroll-unreachable",
            ),
            (
                "Connection refused (os error 61)",
                "cli-enroll-unreachable",
                "cli-enroll-unreachable",
            ),
            (
                "invalid peer certificate: UnknownIssuer",
                "cli-enroll-ca-wrong",
                "cli-enroll-ca-wrong",
            ),
            (
                "invalid peer certificate: Expired",
                "cli-hub-failed",
                "cli-hub-failed",
            ),
        ] {
            assert_eq!(enroll_link_key(reason, true), mac, "{reason}");
            assert_eq!(enroll_link_key(reason, false), other, "{reason}");
        }
    }

    #[test]
    fn hub_restarts_reuse_only_an_intact_published_pair() {
        let dir = std::env::temp_dir().join(format!("leaf-reuse-{}", std::process::id()));
        agora_platform::ensure_private_dir(&dir).unwrap();
        let ca = Ca::generate("restart").unwrap();
        let start = || {
            let copy = Ca::from_pem(ca.cert_pem(), &ca.key_pem()).unwrap();
            new_leaf(copy, &dir, "127.0.0.1".parse().unwrap(), &[], true)
                .unwrap()
                .0
                .hash()
        };
        let original = start();
        assert_eq!(start(), original);
        std::fs::remove_file(dir.join("server-cert.pem")).unwrap();
        let next = start();
        assert_ne!(next, original);
        agora_platform::write_private(&dir.join("server-cert.pem"), b"stale").unwrap();
        assert_ne!(start(), next);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// ADR-0086 Amendment E (t-3558 S4b): the hub reads an offer only from a regular file of its own user that no other can write, at
    /// most `MAX_BYTES`, never through a link; no file is no offer.
    #[cfg(unix)]
    #[test]
    fn the_hub_reads_an_offer_only_from_its_own_regular_file() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("agora-offer-read-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(agora_hub::record_offer::FILE);
        assert_eq!(read_record_offer(&path), Ok(None));
        agora_platform::write_private(&path, b"offer").unwrap();
        assert_eq!(read_record_offer(&path), Ok(Some(b"offer".to_vec())));
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o620)).unwrap();
        assert_eq!(read_record_offer(&path), Err(()), "group-writable");
        std::fs::remove_file(&path).unwrap();
        let elsewhere = dir.join("elsewhere");
        agora_platform::write_private(&elsewhere, b"offer").unwrap();
        std::os::unix::fs::symlink(&elsewhere, &path).unwrap();
        assert_eq!(read_record_offer(&path), Err(()), "a link");
        std::fs::remove_file(&path).unwrap();
        let max = usize::try_from(agora_hub::record_offer::MAX_BYTES).unwrap();
        agora_platform::write_private(&path, &vec![0u8; max + 1]).unwrap();
        assert_eq!(read_record_offer(&path), Err(()), "too long");
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        assert_eq!(read_record_offer(&path), Err(()), "a folder");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_hub_agrees_on_the_install_capability_a_node_offers_only_sometimes() {
        assert!(HUB_CAPABILITIES.contains(&agora_node::agent_installs::CAPABILITY));
    }

    #[test]
    fn the_hub_agrees_on_every_capability_a_node_offers() {
        // Including the ones no client can send (`board.join` goes only from the hub to nodes), which the real hub-and-node test
        // in `tests/hub_cli.rs` cannot reach.
        for c in agora_node::uplink_client::CAPABILITIES {
            if NOT_YET_ON_THE_HUB.contains(c) {
                continue;
            }
            assert!(HUB_CAPABILITIES.contains(c), "the hub does not support {c}");
        }
    }

    /// Every capability the protocol names (`agora_protocol::handshake::NAMED`) is one this hub agrees on, or one held back on purpose:
    /// a node offers some only under its policy (`board.take_next.v1`), which the check above cannot see (it was missing once, as
    /// `preview.v1` was; agora-ac's read of 97f5b01b).
    /// ADR-0086 Amendment E (t-3558 S3): `agora hub record` shows the takeover part in force with the owner's list in order, or off
    /// and why (ended, or not confirmed by a device of the owner's still allowed); nothing for a record without one.
    #[test]
    fn the_record_shows_its_takeover_part_on_or_off() {
        use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};
        const NOW: u64 = 1_800_000_000_000;
        let rng = ring::rand::SystemRandom::new();
        let pk8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        let k =
            EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pk8.as_ref(), &rng).unwrap();
        let member = |node: &str, candidate: bool| agora_protocol::v1::TakeoverMember {
            node_id: node.into(),
            candidate,
        };
        let mut r = agora_protocol::v1::HubRecord {
            signer_device_id: "browser-1".into(),
            takeover_hub_node_id: "blackview".into(),
            takeover_members: vec![member("gmktec", true), member("white", false)],
            auto_takeover_until_ms: NOW + 86_400_000,
            ..Default::default()
        };
        r.takeover_signature = k
            .sign(
                &rng,
                &agora_protocol::hub_record::takeover_signed_message(&r),
            )
            .unwrap()
            .as_ref()
            .to_vec();
        let say = Say(agora_i18n::Catalog::for_locale("en"));
        let key = k.public_key().as_ref();
        let lines = takeover_text(&say, &r, Some(key), NOW);
        assert_eq!(lines.len(), 3, "{lines:?}");
        assert!(
            lines[0].contains("on until")
                && lines[0].contains("3 machines with this one; 2 make a majority"),
            "{lines:?}"
        );
        assert!(lines[1].contains("1. gmktec: may take over"), "{lines:?}");
        assert!(lines[2].contains("2. white: only votes"), "{lines:?}");
        let off = takeover_text(&say, &r, Some(key), NOW + 86_400_000);
        assert!(
            off[0].contains("off (the owner's permission ended"),
            "{off:?}"
        );
        let off = takeover_text(&say, &r, None, NOW);
        assert!(off[0].contains("not confirmed"), "{off:?}");
        let tr = takeover_text(
            &Say(agora_i18n::Catalog::for_locale("tr")),
            &r,
            Some(key),
            NOW,
        );
        assert!(
            tr[1].contains("devralabilir") && tr[2].contains("yalnızca oy verir"),
            "{tr:?}"
        );
        assert!(takeover_text(
            &say,
            &agora_protocol::v1::HubRecord::default(),
            Some(key),
            NOW
        )
        .is_empty());
    }

    #[test]
    fn the_hub_agrees_on_every_named_capability() {
        for c in agora_protocol::handshake::NAMED {
            assert!(
                HUB_CAPABILITIES.contains(c)
                    || NOT_YET_ON_THE_HUB.contains(c)
                    || RESERVED_ON_BOTH_SIDES.contains(c)
                    || OFFERED_UNDER_POLICY_NOT_YET_ON_THE_HUB.contains(c),
                "the hub does not agree on {c}"
            );
        }
    }

    /// ADR-0088 Amendment B (t-11655): the hub agrees on a node's withdrawn suggestion from its hub step on; a node offers it from its
    /// node step, so it is no longer held on both sides.
    #[test]
    fn the_hub_agrees_on_a_withdrawn_suggestion() {
        let c = agora_protocol::handshake::PREVIEW_SUGGEST_GONE_V1;
        assert!(HUB_CAPABILITIES.contains(&c));
        assert!(!RESERVED_ON_BOTH_SIDES.contains(&c));
        assert!(!NOT_YET_ON_THE_HUB.contains(&c));
    }

    /// t-11594: the hub agrees that it keeps an agent's browsers; a node that says them offers it.
    #[test]
    fn the_hub_agrees_that_it_keeps_the_browsers() {
        let c = agora_protocol::handshake::BROWSER_SEEN_KEPT_V1;
        assert!(HUB_CAPABILITIES.contains(&c));
        assert!(!RESERVED_ON_BOTH_SIDES.contains(&c));
        assert!(!NOT_YET_ON_THE_HUB.contains(&c));
    }

    /// ADR-0169 Amendment D (t-11088 b3c): the hub agrees on several flows a project from its window step on; a node offers it from
    /// its node step (b4), so it is no longer held on both sides.
    #[test]
    fn the_hub_agrees_on_several_flows_a_project() {
        let c = agora_protocol::handshake::FLOW_MANY_V1;
        assert!(HUB_CAPABILITIES.contains(&c));
        assert!(!RESERVED_ON_BOTH_SIDES.contains(&c));
        assert!(!NOT_YET_ON_THE_HUB.contains(&c));
    }

    /// ADR-0192 (t-10593): the hub agrees on the owner's message to every agent from its hub step on; a node offers it from its node
    /// step (t-10595), so it is no longer held on both sides.
    #[test]
    fn the_hub_agrees_on_the_owners_message_to_every_agent() {
        let c = agora_protocol::handshake::MESH_BROADCAST_V1;
        assert!(HUB_CAPABILITIES.contains(&c));
        assert!(!RESERVED_ON_BOTH_SIDES.contains(&c));
        assert!(!NOT_YET_ON_THE_HUB.contains(&c));
    }

    /// ADR-0169 Amendment B (t-6526): the hub agrees on a flow's message to the person (its hub step), and a node offers it (its node
    /// step).
    #[test]
    fn the_hub_and_a_node_agree_on_a_flows_message_to_the_person() {
        let c = agora_protocol::handshake::FLOW_PERSON_MESSAGE_V1;
        assert!(HUB_CAPABILITIES.contains(&c));
        assert!(!RESERVED_ON_BOTH_SIDES.contains(&c));
        assert!(agora_node::uplink_client::CAPABILITIES.contains(&c));
    }

    /// ADR-0176 (t-6467): the hub agrees on a flow's use, and a node offers it from its node step on.
    #[test]
    fn the_hub_and_a_node_agree_on_a_flows_use() {
        let c = agora_protocol::handshake::FLOW_USE_V1;
        assert!(HUB_CAPABILITIES.contains(&c));
        assert!(!RESERVED_ON_BOTH_SIDES.contains(&c));
        assert!(agora_node::uplink_client::CAPABILITIES.contains(&c));
    }

    /// ADR-0173 (t-5974 step 2b): the hub agrees on a folder's held work, which a node offers only under its policy (never in its
    /// fixed list); and the hub's notice says it in the very bytes the node's own notice for a one-machine project does.
    #[test]
    fn the_hub_agrees_on_held_work_and_says_it_as_the_node_does() {
        let c = agora_protocol::handshake::WORKSPACE_HELD_NOTICE_V1;
        assert!(HUB_CAPABILITIES.contains(&c));
        assert!(!RESERVED_ON_BOTH_SIDES.contains(&c));
        assert!(!agora_node::uplink_client::CAPABILITIES.contains(&c));
        let held = agora_core::held::Held {
            held_paths: 3,
            first_paths: vec!["src/a.rs".into(), "\\u{1b}x".into()],
            oldest_held_ms: 5,
            ahead_commits: 2,
            ahead_since_ms: 7,
        };
        let agents = ["agent-1".to_string(), "agent-2".to_string()];
        assert_eq!(
            agora_hub::hub::held_notices::notice_body("/w", &held, 9, &agents),
            agora_node::held_watch::notice_body("/w", &held, 9, &agents)
        );
    }

    /// ADR-0155 (t-2125 slice 2b-3b): the hub agrees on teams, which a node offers while its mesh writes them.
    #[test]
    fn the_hub_agrees_on_teams() {
        let c = agora_protocol::handshake::TEAM_V1;
        assert!(HUB_CAPABILITIES.contains(&c));
        assert!(!RESERVED_ON_BOTH_SIDES.contains(&c));
    }

    /// ADR-0169 (t-6003 S3b-3c): the hub agrees on flows, which a node offers while its mesh writes teams (`flow.v1`) and as its policy
    /// allows (`flow.give.v1`, `flow.check.v1`); never in the fixed list.
    #[test]
    fn the_hub_agrees_on_flows() {
        use agora_protocol::handshake::{FLOW_CHECK_V1, FLOW_GIVE_V1, FLOW_V1};
        for c in [FLOW_V1, FLOW_GIVE_V1, FLOW_CHECK_V1] {
            assert!(HUB_CAPABILITIES.contains(&c), "{c}");
            assert!(!RESERVED_ON_BOTH_SIDES.contains(&c), "{c}");
            assert!(!agora_node::uplink_client::CAPABILITIES.contains(&c), "{c}");
        }
    }

    /// ADR-0169 Amendment A decision 3 (t-6269 S3d-4c): the hub agrees on a shared project's flow, which a node with a mesh offers under
    /// its policy `flow = give | give_and_check`; never in the fixed list.
    #[test]
    fn the_hub_agrees_on_shared_flows() {
        let c = agora_protocol::handshake::FLOW_SHARED_V1;
        assert!(HUB_CAPABILITIES.contains(&c));
        assert!(!RESERVED_ON_BOTH_SIDES.contains(&c));
        assert!(!agora_node::uplink_client::CAPABILITIES.contains(&c));
    }

    /// ADR-0155 slice 2 (t-2128 S5a): the hub agrees on the leader's grant, which a node offers while its mesh writes teams.
    #[test]
    fn the_hub_agrees_on_the_leaders_grant() {
        let c = agora_protocol::handshake::TEAM_LEADER_GIVE_V1;
        assert!(HUB_CAPABILITIES.contains(&c));
        assert!(!RESERVED_ON_BOTH_SIDES.contains(&c));
    }

    /// ADR-0175 decision 5 (t-6332): the hub agrees on keeping its team statement, which every node with a mesh offers.
    #[test]
    fn the_hub_agrees_on_a_kept_team_statement() {
        let c = agora_protocol::handshake::TEAM_STATEMENT_V1;
        assert!(HUB_CAPABILITIES.contains(&c));
        assert!(!RESERVED_ON_BOTH_SIDES.contains(&c));
        assert!(!agora_node::uplink_client::CAPABILITIES.contains(&c));
    }

    /// ADR-0156 slice 3 (t-3205 S7b): the hub agrees on the leader's move on a plan limit, which a node offers while its mesh writes
    /// teams.
    #[test]
    fn the_hub_agrees_on_the_leaders_move_on_quota() {
        let c = agora_protocol::handshake::TEAM_MOVE_ON_QUOTA_V1;
        assert!(HUB_CAPABILITIES.contains(&c));
        assert!(!RESERVED_ON_BOTH_SIDES.contains(&c));
        assert!(!agora_node::uplink_client::CAPABILITIES.contains(&c));
    }

    /// ADR-0155 slice 2 (t-2128 S8, S7c): a node offers to check a leader's give on a shared project while its mesh writes teams (never
    /// in the fixed list: a node without teams reads no `leader_give`); the hub agrees on it since it carries gives (S7c), and gives a
    /// leader's task only to a machine that agreed on it.
    #[test]
    fn the_hub_agrees_on_a_leaders_give_target() {
        let c = agora_protocol::handshake::TEAM_LEADER_GIVE_TARGET_V1;
        assert!(HUB_CAPABILITIES.contains(&c));
        assert!(!RESERVED_ON_BOTH_SIDES.contains(&c));
        assert!(!agora_node::uplink_client::CAPABILITIES.contains(&c));
    }

    /// ADR-0156 slice 3 (t-3205 S11a, S11b): a node offers to check a leader's hand-on of a shared-board task under its policy (never
    /// in the fixed list); the hub agrees on it since it carries those hand-ons, and sends one only to a machine that agreed on it.
    #[test]
    fn the_hub_agrees_on_a_leaders_hand_on_target() {
        let c = agora_protocol::handshake::TEAM_MOVE_ON_QUOTA_TARGET_V1;
        assert!(HUB_CAPABILITIES.contains(&c));
        assert!(!RESERVED_ON_BOTH_SIDES.contains(&c));
        assert!(!OFFERED_UNDER_POLICY_NOT_YET_ON_THE_HUB.contains(&c));
        assert!(!agora_node::uplink_client::CAPABILITIES.contains(&c));
    }

    /// ADR-0196 (B, t-11425): a node offers `open_url.v1` under its policy `links.open_in = window` (never in the fixed list); the hub
    /// agrees on it since it relays the offers and the owner's takes. A window needs no word of it: it draws the offers it is sent.
    #[test]
    fn the_hub_agrees_on_an_agents_open() {
        let c = agora_protocol::handshake::OPEN_URL_V1;
        assert!(HUB_CAPABILITIES.contains(&c));
        assert!(!RESERVED_ON_BOTH_SIDES.contains(&c));
        assert!(!OFFERED_UNDER_POLICY_NOT_YET_ON_THE_HUB.contains(&c));
        assert!(!agora_node::uplink_client::CAPABILITIES.contains(&c));
        assert!(!agora_hub::projection::PUBLISHED_CAPABILITIES.contains(&c));
    }

    /// ADR-0067 Amendment A3 (t-6760 step 3): the node on the hub's own machine offers `remote.access.v1` under its policy
    /// `remote.from_window` (never in the fixed list); the hub agrees on it, and does not publish it to the windows (they ask
    /// `GET /api/reach`, whose `fromWindow` says whether the button is there).
    #[test]
    fn the_hub_agrees_on_remote_access_but_does_not_publish_it() {
        let c = agora_protocol::handshake::REMOTE_ACCESS_V1;
        assert!(HUB_CAPABILITIES.contains(&c));
        assert!(!RESERVED_ON_BOTH_SIDES.contains(&c));
        assert!(!OFFERED_UNDER_POLICY_NOT_YET_ON_THE_HUB.contains(&c));
        assert!(!agora_node::uplink_client::CAPABILITIES.contains(&c));
        assert!(!agora_hub::projection::PUBLISHED_CAPABILITIES.contains(&c));
    }

    /// ADR-0156 slice 3 (t-3205 S5): the hub agrees on transfers, which a node offers while it has local boards.
    #[test]
    fn the_hub_agrees_on_transfers() {
        let c = agora_protocol::handshake::TASK_TRANSFER_V1;
        assert!(HUB_CAPABILITIES.contains(&c));
        assert!(!RESERVED_ON_BOTH_SIDES.contains(&c));
        assert!(!agora_node::uplink_client::CAPABILITIES.contains(&c));
    }

    /// ADR-0147 Amendment B (t-3966): the hub agrees on an unread count's keys, and a node offers them.
    #[test]
    fn the_hub_agrees_on_unread_keys() {
        for c in [
            agora_protocol::handshake::MESH_UNREAD_KEYS_V1,
            agora_protocol::handshake::MESH_UNREAD_WAKE_V1,
            agora_protocol::handshake::MESH_UNREAD_WAKE_OUTCOME_V1,
            agora_protocol::handshake::MESH_WAKE_TURN_V1,
            agora_protocol::handshake::MESH_UNREAD_BOX_V1,
        ] {
            assert!(HUB_CAPABILITIES.contains(&c));
            assert!(!RESERVED_ON_BOTH_SIDES.contains(&c));
            assert!(!NOT_YET_ON_THE_HUB.contains(&c));
            assert!(agora_node::uplink_client::CAPABILITIES.contains(&c));
        }
    }

    /// ADR-0210 (the hub step): the hub agrees on pauses and tells the windows which machines can do them, and a node offers them.
    #[test]
    fn the_hub_agrees_on_pauses_a_node_offers() {
        let c = agora_protocol::handshake::AGENTS_PAUSE_V1;
        assert!(HUB_CAPABILITIES.contains(&c));
        assert!(agora_hub::projection::PUBLISHED_CAPABILITIES.contains(&c));
        assert!(agora_node::uplink_client::CAPABILITIES.contains(&c));
    }

    /// ADR-0032: a tunnel's fall is kept by the hub with its cause and the time of the next try, and taken back when it is up; what it does
    /// in between says nothing, and the state file is written as before.
    #[test]
    fn the_hub_keeps_why_a_tunnel_is_down() {
        use agora_hub::ssh::{Cause, Machine, State};
        use agora_hub::store::EventStore;
        let store = SqliteStore::open_in_memory().unwrap();
        let online = agora_protocol::v1::Event {
            producer_id: "vps".into(),
            seq: 1,
            at_ms: 1,
            body: Some(agora_protocol::v1::event::Body::NodeOnline(
                agora_protocol::v1::NodeOnline {
                    node_id: "vps".into(),
                    ..Default::default()
                },
            )),
        };
        store
            .append("vps", 1, 1, &prost::Message::encode_to_vec(&online))
            .unwrap();
        let hub = Arc::new(agora_hub::hub::Hub::open(store).unwrap());
        let written = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = Arc::clone(&written);
        let on = tunnel_reasons(
            Arc::clone(&hub),
            &[Machine::new("vps", "me@vps", 17443).unwrap()],
            Arc::new(move |_, _| {
                count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }),
        );
        let kept = || hub.view().0.nodes["vps"].ssh_tunnel.clone();
        let from = server::now_ms();
        on("vps", &State::Connecting);
        assert!(kept().is_none());
        let down = State::Down {
            cause: Cause::PortHeld,
            reason: "exit 255".into(),
            retry_ms: 4_000,
        };
        on("vps", &down);
        let said = kept().unwrap();
        assert_eq!((said.reason.as_str(), said.port), ("port_held", 17443));
        assert!(said.retry_at_ms >= from + 4_000);
        on("vps", &State::Connecting);
        assert!(kept().is_some(), "still down until it is up");
        on("vps", &State::Up);
        assert!(kept().is_none());
        assert_eq!(written.load(std::sync::atomic::Ordering::SeqCst), 4);
    }

    /// ADR-0199 Amendment C: a node offers a conversation's pictures, the hub agrees on them, and a window is told.
    #[test]
    fn the_pictures_of_a_conversation_are_offered_and_agreed_on() {
        let c = agora_protocol::handshake::CHAT_IMAGE_READ_V1;
        assert!(agora_node::uplink_client::CAPABILITIES.contains(&c));
        assert!(HUB_CAPABILITIES.contains(&c));
        assert!(agora_hub::projection::PUBLISHED_CAPABILITIES.contains(&c));
    }

    /// ADR-0086 Amendment D and t-3558: the hub agrees on the replica head and the group's members with a standby that offers them; no node
    /// offers them.
    #[test]
    fn the_hub_agrees_on_what_only_a_standby_offers() {
        for c in [
            agora_protocol::handshake::HUB_REPLICA_HEAD_V1,
            agora_protocol::handshake::HUB_REPLICA_MEMBERS_V1,
        ] {
            assert!(HUB_CAPABILITIES.contains(&c));
            assert!(!agora_node::uplink_client::CAPABILITIES.contains(&c));
        }
    }

    /// A reserved capability is one nobody offers yet: once the hub agrees on it or a node offers it, it leaves the list.
    #[test]
    fn a_reserved_capability_is_offered_by_neither_side() {
        for c in RESERVED_ON_BOTH_SIDES {
            assert!(
                agora_protocol::handshake::NAMED.contains(c),
                "{c} is not named"
            );
            assert!(
                !HUB_CAPABILITIES.contains(c),
                "the hub agrees on {c}: take it out of RESERVED_ON_BOTH_SIDES"
            );
            assert!(
                !agora_node::uplink_client::CAPABILITIES.contains(c),
                "a node offers {c}: take it out of RESERVED_ON_BOTH_SIDES"
            );
        }
    }

    /// ADR-0019 Amendment D (t-6297): the hub agrees on a node's restart from the window, which a node offers only under its supervisor
    /// and policy.
    #[test]
    fn the_hub_agrees_on_a_restart_a_node_offers_under_its_policy() {
        let c = agora_protocol::handshake::NODE_RESTART_V1;
        assert!(HUB_CAPABILITIES.contains(&c));
        assert!(!agora_node::uplink_client::CAPABILITIES.contains(&c));
    }

    /// ADR-0160 Amendment A decision 7 (t-6584 step 8): the hub agrees on a node's word that it keeps its confined agents, which a node
    /// offers only while its holder does.
    #[test]
    fn the_hub_agrees_on_a_node_keeping_its_confined_agents() {
        let c = agora_protocol::handshake::NODE_HOLDER_CONFINED_V1;
        assert!(HUB_CAPABILITIES.contains(&c));
        assert!(!agora_node::uplink_client::CAPABILITIES.contains(&c));
    }

    /// ADR-0160 Amendment B (t-10836): the hub agrees on a macOS node's word that it keeps its confined terminal agents, which a node
    /// offers only on the evidence of its keeper session.
    #[test]
    fn the_hub_agrees_on_a_node_keeping_its_confined_terminals() {
        let c = agora_protocol::handshake::NODE_HOLDER_CONFINED_TERMINALS_V1;
        assert!(HUB_CAPABILITIES.contains(&c));
        assert!(!agora_node::uplink_client::CAPABILITIES.contains(&c));
    }

    /// t-15499: the hub agrees on a node's word that agents run in a holder from an earlier version, offered only while they do.
    #[test]
    fn the_hub_agrees_on_a_node_with_an_older_keeper() {
        let c = agora_protocol::handshake::NODE_KEEPER_OLDER_V1;
        assert!(HUB_CAPABILITIES.contains(&c));
        assert!(!agora_node::uplink_client::CAPABILITIES.contains(&c));
    }

    /// ADR-0156 slice 1 (t-2809): the hub agrees on a node's route readings, which a node offers only under its policy.
    #[test]
    fn the_hub_agrees_on_quota_routes_a_node_offers_under_its_policy() {
        let c = agora_protocol::handshake::QUOTA_ROUTES_V1;
        assert!(HUB_CAPABILITIES.contains(&c));
        assert!(!agora_node::uplink_client::CAPABILITIES.contains(&c));
    }

    /// A capability a node offers only under its policy is named, kept out of the node's fixed list (so a node whose policy is off
    /// never offers it), and not agreed on by this hub until its step does: then it leaves the list.
    #[test]
    fn a_capability_offered_under_policy_waits_outside_the_fixed_lists() {
        for c in OFFERED_UNDER_POLICY_NOT_YET_ON_THE_HUB {
            assert!(
                agora_protocol::handshake::NAMED.contains(c),
                "{c} is not named"
            );
            assert!(
                !HUB_CAPABILITIES.contains(c),
                "the hub agrees on {c}: take it out of OFFERED_UNDER_POLICY_NOT_YET_ON_THE_HUB"
            );
            assert!(
                !agora_node::uplink_client::CAPABILITIES.contains(c),
                "every node offers {c}: it is not offered under policy"
            );
        }
    }

    /// ADR-0122 step 2: the hub keeps the owner's shared items and hands a node their signed words, so it agrees on `share.items`
    /// before any node offers it (`crates/agora-hub/tests/devices.rs` drives the commands over a real socket).
    #[test]
    fn the_hub_agrees_on_shared_items() {
        assert!(HUB_CAPABILITIES.contains(&agora_protocol::handshake::SHARE_ITEMS));
    }

    #[test]
    fn a_capability_waits_on_the_hub_only_while_a_node_offers_it_and_the_hub_does_not() {
        for c in NOT_YET_ON_THE_HUB {
            assert!(
                agora_node::uplink_client::CAPABILITIES.contains(c),
                "no node offers {c}"
            );
            assert!(
                !HUB_CAPABILITIES.contains(c),
                "the hub already agrees on {c}: take it out of NOT_YET_ON_THE_HUB"
            );
        }
    }

    #[test]
    fn the_hub_offers_the_fleet_view_to_agents() {
        // ADR-0112: a node offers it only when its policy allows, so the check above does not cover it.
        assert!(HUB_CAPABILITIES.contains(&agora_protocol::handshake::FLEET_STATUS_V1));
    }

    #[test]
    fn moments_are_written_as_utc_dates() {
        assert_eq!(utc(0), "1970-01-01 00:00 UTC");
        assert_eq!(utc(1_700_000_000_000), "2023-11-14 22:13 UTC");
        assert_eq!(utc(951_782_400_000), "2000-02-29 00:00 UTC");
    }

    #[test]
    fn only_the_newest_automatic_backups_are_kept() {
        let dir = std::env::temp_dir().join(format!("agora-prune-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for i in 1..=8u64 {
            std::fs::write(dir.join(automatic_backup_name(i)), "auto").unwrap();
        }
        for name in ["hub-000.db", "hub-2026.db", "hub-special.db"] {
            std::fs::write(dir.join(name), "mine").unwrap();
        }
        std::fs::write(dir.join("notes.txt"), "mine").unwrap();
        let folder = automatic_backup_name(9);
        std::fs::create_dir(dir.join(&folder)).unwrap();
        let link = automatic_backup_name(0);
        let linked = agora_platform::symlink_file(&dir.join("notes.txt"), &dir.join(&link)).is_ok();

        prune_backups(&dir, 7);
        let mut left: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        left.sort();
        let mut expected: Vec<_> = (2..=8).map(automatic_backup_name).collect();
        expected.extend([
            "hub-000.db".into(),
            "hub-2026.db".into(),
            "hub-special.db".into(),
            "notes.txt".into(),
            folder,
        ]);
        if linked {
            expected.push(link);
        }
        expected.sort();
        assert_eq!(left, expected);
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
mod listen_file_tests {
    use super::local_dial_addr;

    #[test]
    fn a_client_on_the_hubs_machine_dials_the_port_the_hub_bound() {
        assert_eq!(
            local_dial_addr("127.0.0.1:7445").as_deref(),
            Some("127.0.0.1:7445")
        );
        assert_eq!(
            local_dial_addr("0.0.0.0:7446").as_deref(),
            Some("127.0.0.1:7446")
        );
        assert_eq!(local_dial_addr("[::]:7447").as_deref(), Some("[::1]:7447"));
        assert_eq!(
            local_dial_addr("192.168.1.5:7448").as_deref(),
            Some("192.168.1.5:7448")
        );
        assert_eq!(local_dial_addr("not an address"), None);
        assert_eq!(local_dial_addr(""), None);
    }

    /// t-966: a link-local listener is reached only through its interface, so the zone is kept.
    #[test]
    fn a_scoped_listener_is_dialled_on_its_own_interface() {
        assert_eq!(
            local_dial_addr("[fe80::1%2]:7449").as_deref(),
            Some("[fe80::1%2]:7449")
        );
    }
}

/// ADR-0073: a machine not seen for this long is shown as old (the window and the TUI use the same threshold).
pub(crate) const OLD_AFTER_MS: u64 = 24 * 60 * 60 * 1000;

/// A machine's state as people see it: `online`, `offline`, or `old` (offline and not seen for [`OLD_AFTER_MS`]).
pub(crate) fn machine_state(online: bool, last_seen_ms: u64, now_ms: u64) -> &'static str {
    if online {
        "online"
    } else if now_ms.saturating_sub(last_seen_ms) >= OLD_AFTER_MS {
        "old"
    } else {
        "offline"
    }
}

/// Says so under a machine's line when its certificate ends within 30 days or has ended: its newest unrevoked certificate's end, as the
/// window is told it (t-6183): a renewal's own end, otherwise its issue plus the lifetime every certificate the hub issues has.
fn certificate_note(say: &Say, dir: &Path, id: &str, now_ms: u64) {
    use agora_hub::ca::{expiry, Expiry, DEVICE_CERT_MS};
    let Ok(store) = SqliteStore::open(&dir.join("hub.db")) else {
        return;
    };
    let Ok(ends) = agora_hub::enroll::Enrollment::new(&store).cert_ends_ms_by_node(DEVICE_CERT_MS)
    else {
        return;
    };
    let Some(&end_ms) = ends.get(id) else {
        return;
    };
    let end = i64::try_from(end_ms / 1000).unwrap_or(i64::MAX);
    let date = utc(u64::try_from(end).unwrap_or(0) * 1000);
    let date = date.split(' ').next().unwrap_or("").to_string();
    match expiry(end, i64::try_from(now_ms / 1000).unwrap_or(0)) {
        Expiry::Fine(_) => {}
        Expiry::Soon(days) => say.out(
            key!("cli-machine-cert-soon"),
            &[
                ("id", id.to_string().into()),
                ("date", date.into()),
                ("days", days.into()),
            ],
        ),
        Expiry::Expired(_) => say.out(
            key!("cli-machine-cert-expired"),
            &[("id", id.to_string().into()), ("date", date.into())],
        ),
    }
}

/// `agora hub machines`: every machine the hub shows, with its state and when it was last seen. `forget NAME` and `forget --old`
/// (every old machine) ask the running hub to forget them (ADR-0073), after the owner's yes on this terminal (`--yes` for a
/// script); `--refuse-return` also revokes their certificates. The list is read from the hub's file; forgetting goes through the
/// running hub, signed in from its folder, so its view and every window hear of it.
pub fn hub_machines(say: &Say, o: &Opts) -> ExitCode {
    let dir = hub_dir(o);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
    let view = match SqliteStore::open(&dir.join("hub.db"))
        .and_then(|s| agora_hub::projection::View::rebuild(&s))
    {
        Ok((view, _)) => view,
        Err(e) => {
            say.err(key!("cli-hub-failed"), &[("reason", e.to_string().into())]);
            return ExitCode::from(1);
        }
    };
    let shown = view.shown();
    let machines: Vec<(&String, &agora_hub::projection::NodeView, &str)> = shown
        .nodes
        .iter()
        .map(|(id, n)| (id, n, machine_state(n.online, n.last_event_ms, now)))
        .collect();
    let picked: Vec<&String> = match o.positional.as_slice() {
        [] if !o.old => {
            if machines.is_empty() {
                say.out(key!("cli-machines-none"), &[]);
            }
            for (id, n, state) in &machines {
                say.out(
                    key!("cli-machine-line"),
                    &[
                        ("id", (*id).clone().into()),
                        ("state", (*state).into()),
                        ("seen", utc(n.last_event_ms).into()),
                    ],
                );
                // ADR-0073 Amendment A (t-6196): the owner's name for it, on a line of its own.
                if !n.display_name.is_empty() {
                    say.out(
                        key!("cli-machine-named"),
                        &[
                            ("id", (*id).clone().into()),
                            ("name", n.display_name.clone().into()),
                        ],
                    );
                }
                certificate_note(say, &dir, id, now);
            }
            return ExitCode::SUCCESS;
        }
        // ADR-0073 Amendment A (t-6196): `agora hub machines rename ID "Name"` ("" clears it); the running hub checks the name and the
        // machine, as the window's Rename does.
        [verb, id, name] if verb == "rename" && !o.old => {
            return rename_machine(say, &dir, id, name);
        }
        [verb] if verb == "forget" && o.old => machines
            .iter()
            .filter(|(_, _, s)| *s == "old")
            .map(|(id, _, _)| *id)
            .collect(),
        [verb, name] if verb == "forget" && !o.old => {
            match machines.iter().find(|(id, _, _)| *id == name) {
                Some((id, _, _)) => vec![*id],
                None => {
                    say.err(key!("cli-machine-unknown"), &[("id", name.clone().into())]);
                    return ExitCode::from(1);
                }
            }
        }
        _ => {
            say.bad_arguments();
            return ExitCode::from(2);
        }
    };
    if picked.is_empty() {
        say.out(key!("cli-machines-none-old"), &[]);
        return ExitCode::SUCCESS;
    }
    for (id, n, state) in machines.iter().filter(|(id, _, _)| picked.contains(id)) {
        say.out(
            key!("cli-machine-line"),
            &[
                ("id", (*id).clone().into()),
                ("state", (*state).into()),
                ("seen", utc(n.last_event_ms).into()),
            ],
        );
    }
    if !o.yes {
        use std::io::{BufRead, IsTerminal, Write};
        if !std::io::stdin().is_terminal() {
            say.out(key!("cli-machines-not-asked"), &[]);
            return ExitCode::SUCCESS;
        }
        let question = if o.refuse_return {
            key!("cli-machines-question-refuse")
        } else {
            key!("cli-machines-question")
        };
        let mut out = std::io::stdout();
        let _ = write!(out, "{} ", say.text(question, &[]));
        let _ = out.flush();
        let mut answer = String::new();
        let _ = std::io::stdin().lock().read_line(&mut answer);
        if !crate::trustcli::is_yes(&answer, &say.text(key!("cli-devices-yes"), &[])) {
            say.out(key!("cli-machines-declined"), &[]);
            return ExitCode::SUCCESS;
        }
    }
    let session = (|| {
        let hub = agora_tui::client::Hub {
            addr: own_hub_addr(&dir).unwrap_or_else(|| DEFAULT_LISTEN.to_string()),
            ca_pem: std::fs::read_to_string(dir.join("ca.pem")).map_err(|e| e.to_string())?,
        };
        let code = new_login_code(&dir)?;
        let reason = |e| crate::standbycmd::client_reason(say, e);
        let token = agora_tui::client::sign_in(&hub, &code).map_err(reason)?;
        agora_tui::client::Session::connect(&hub, &token).map_err(reason)
    })();
    let mut session = match session {
        Ok(s) => s,
        Err(reason) => {
            say.err(
                key!("cli-machines-hub-unreachable"),
                &[("reason", reason.into())],
            );
            return ExitCode::from(1);
        }
    };
    let mut code = ExitCode::SUCCESS;
    for id in picked {
        let forget = agora_protocol::v1::command_request::Command::NodeForget(
            agora_protocol::v1::NodeForget {
                node_id: id.clone(),
                refuse_return: o.refuse_return,
            },
        );
        match session.command("", forget, std::time::Duration::from_secs(15)) {
            Ok(()) => say.out(key!("cli-machine-forgotten"), &[("id", id.clone().into())]),
            Err(e) => {
                say.err(
                    key!("cli-machine-not-forgotten"),
                    &[("id", id.clone().into()), ("code", e.into())],
                );
                code = ExitCode::from(1);
            }
        }
    }
    code
}

/// ADR-0157 Amendment B: each machine's known folders in the hub's view (its checkouts and workspaces), as (machine id, path), sorted
/// and once each; with `machine`, only that machine's (by its id, as `machines forget` names one).
fn known_folders(
    view: &agora_hub::projection::View,
    machine: Option<&str>,
) -> Vec<(String, String)> {
    let shown = view.shown();
    let picked = |node: &str| machine.is_none_or(|m| node == m);
    let mut out: Vec<(String, String)> = shown
        .checkouts
        .values()
        .map(|(node, _, path)| (node.clone(), path.clone()))
        .chain(
            shown
                .workspaces
                .values()
                .map(|w| (w.node_id.clone(), w.path.clone())),
        )
        .filter(|(node, path)| !path.is_empty() && picked(node))
        .collect();
    out.sort();
    out.dedup();
    out
}

/// `agora hub folders [--machine NAME]`: each machine's known folders, read from the hub's file. `forget --machine NAME PATH` asks the
/// running hub to forget one (ADR-0157 Amendment B), after the owner's yes on this terminal (`--yes` for a script), signed in from its
/// folder as `machines forget` is, so every window hears of it. The machine's own folders and files are untouched.
pub fn hub_folders(say: &Say, o: &Opts) -> ExitCode {
    let dir = hub_dir(o);
    let view = match SqliteStore::open(&dir.join("hub.db"))
        .and_then(|s| agora_hub::projection::View::rebuild(&s))
    {
        Ok((view, _)) => view,
        Err(e) => {
            say.err(key!("cli-hub-failed"), &[("reason", e.to_string().into())]);
            return ExitCode::from(1);
        }
    };
    let folders = known_folders(&view, o.machine.as_deref());
    let line = |(node, path): &(String, String)| {
        say.out(
            key!("cli-folder-line"),
            &[("id", node.clone().into()), ("path", path.clone().into())],
        );
    };
    let (node, path) = match (o.positional.as_slice(), o.machine.as_deref()) {
        ([], _) => {
            if folders.is_empty() {
                say.out(key!("cli-folders-none"), &[]);
            }
            folders.iter().for_each(line);
            return ExitCode::SUCCESS;
        }
        ([verb, path], Some(_)) if verb == "forget" => {
            match folders.iter().find(|(_, p)| p == path) {
                Some(found) => found.clone(),
                None => {
                    say.err(key!("cli-folder-unknown"), &[("path", path.clone().into())]);
                    return ExitCode::from(1);
                }
            }
        }
        _ => {
            say.bad_arguments();
            return ExitCode::from(2);
        }
    };
    line(&(node.clone(), path.clone()));
    if !o.yes {
        use std::io::{BufRead, IsTerminal, Write};
        if !std::io::stdin().is_terminal() {
            say.out(key!("cli-folders-not-asked"), &[]);
            return ExitCode::SUCCESS;
        }
        let mut out = std::io::stdout();
        let _ = write!(out, "{} ", say.text(key!("cli-folders-question"), &[]));
        let _ = out.flush();
        let mut answer = String::new();
        let _ = std::io::stdin().lock().read_line(&mut answer);
        if !crate::trustcli::is_yes(&answer, &say.text(key!("cli-devices-yes"), &[])) {
            say.out(key!("cli-folders-declined"), &[]);
            return ExitCode::SUCCESS;
        }
    }
    let session = (|| {
        let hub = agora_tui::client::Hub {
            addr: own_hub_addr(&dir).unwrap_or_else(|| DEFAULT_LISTEN.to_string()),
            ca_pem: std::fs::read_to_string(dir.join("ca.pem")).map_err(|e| e.to_string())?,
        };
        let code = new_login_code(&dir)?;
        let reason = |e| crate::standbycmd::client_reason(say, e);
        let token = agora_tui::client::sign_in(&hub, &code).map_err(reason)?;
        agora_tui::client::Session::connect(&hub, &token).map_err(reason)
    })();
    let mut session = match session {
        Ok(s) => s,
        Err(reason) => {
            say.err(
                key!("cli-folders-hub-unreachable"),
                &[("reason", reason.into())],
            );
            return ExitCode::from(1);
        }
    };
    let forget = agora_protocol::v1::command_request::Command::KnownFolderForget(
        agora_protocol::v1::KnownFolderForget {
            node_id: node.clone(),
            path: path.clone(),
        },
    );
    match session.command("", forget, std::time::Duration::from_secs(15)) {
        Ok(()) => {
            say.out(
                key!("cli-folder-forgotten"),
                &[("id", node.into()), ("path", path.into())],
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            say.err(
                key!("cli-folder-not-forgotten"),
                &[
                    ("id", node.into()),
                    ("path", path.into()),
                    ("code", e.into()),
                ],
            );
            ExitCode::from(1)
        }
    }
}

/// ADR-0073 Amendment A (t-6196): sends the owner's `NodeRename` to the running hub, signed in from its folder as `machines forget` is.
fn rename_machine(say: &Say, dir: &Path, id: &str, name: &str) -> ExitCode {
    let session = (|| {
        let hub = agora_tui::client::Hub {
            addr: own_hub_addr(dir).unwrap_or_else(|| DEFAULT_LISTEN.to_string()),
            ca_pem: std::fs::read_to_string(dir.join("ca.pem")).map_err(|e| e.to_string())?,
        };
        let code = new_login_code(dir)?;
        let reason = |e| crate::standbycmd::client_reason(say, e);
        let token = agora_tui::client::sign_in(&hub, &code).map_err(reason)?;
        agora_tui::client::Session::connect(&hub, &token).map_err(reason)
    })();
    let mut session = match session {
        Ok(s) => s,
        Err(reason) => {
            say.err(
                key!("cli-machines-hub-unreachable"),
                &[("reason", reason.into())],
            );
            return ExitCode::from(1);
        }
    };
    let rename =
        agora_protocol::v1::command_request::Command::NodeRename(agora_protocol::v1::NodeRename {
            node_id: id.to_string(),
            display_name: name.to_string(),
        });
    match session.command("", rename, std::time::Duration::from_secs(15)) {
        Ok(()) if name.trim().is_empty() => {
            say.out(key!("cli-machine-name-cleared"), &[("id", id.into())]);
            ExitCode::SUCCESS
        }
        Ok(()) => {
            say.out(
                key!("cli-machine-renamed"),
                &[("id", id.into()), ("name", name.trim().into())],
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            say.err(
                key!("cli-machine-not-renamed"),
                &[("id", id.into()), ("code", e.into())],
            );
            ExitCode::from(1)
        }
    }
}

fn load_or_create_token(token_path: &Path) -> Result<String, String> {
    match std::fs::read_to_string(token_path) {
        Ok(t) if !t.trim().is_empty() => Ok(t.trim().to_string()),
        Ok(_) => create_token(token_path),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => create_token(token_path),
        Err(e) => Err(e.to_string()),
    }
}

fn create_token(token_path: &Path) -> Result<String, String> {
    let t = random_token().ok_or("no system randomness")?;
    agora_platform::write_private(token_path, t.as_bytes()).map_err(|e| e.to_string())?;
    Ok(t)
}

#[cfg(test)]
mod folder_tests {
    use super::*;

    /// ADR-0157 Amendment B: `agora hub folders` lists each machine's checkouts and workspaces once, sorted, without empty paths;
    /// `--machine` keeps that machine's only.
    #[test]
    fn known_folders_are_each_machines_checkouts_and_workspaces_once() {
        let mut view = agora_hub::projection::View::default();
        for (id, node, path) in [
            ("n2/c", "n2", "/code/a"),
            ("n1/c1", "n1", "/code/b"),
            ("n1/c2", "n1", "/code/a"),
            ("n1/c3", "n1", ""),
        ] {
            view.checkouts
                .insert(id.into(), (node.into(), "p".into(), path.into()));
        }
        view.workspaces.insert(
            "n1/ws".into(),
            agora_protocol::v1::WorkspaceRegistered {
                workspace_id: "n1/ws".into(),
                node_id: "n1".into(),
                path: "/code/a".into(),
                ..Default::default()
            },
        );
        let pairs = |m: Option<&str>| {
            known_folders(&view, m)
                .into_iter()
                .map(|(n, p)| format!("{n}:{p}"))
                .collect::<Vec<_>>()
        };
        assert_eq!(pairs(None), ["n1:/code/a", "n1:/code/b", "n2:/code/a"]);
        assert_eq!(pairs(Some("n2")), ["n2:/code/a"]);
        assert!(pairs(Some("n9")).is_empty());
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod notify_tests {
    use super::*;

    /// K15: the file token is read at each check, so a rotation ends the old one at once, even to a token of the same length written
    /// within the same timestamp tick; an emptied or missing file matches nothing.
    #[test]
    fn a_rotated_file_token_ends_the_old_one() {
        let dir = std::env::temp_dir().join(format!("agora-file-token-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("token");
        let (old, new) = (
            "0123456789abcdef0123456789abcdef",
            "fedcba9876543210fedcba9876543210",
        );
        std::fs::write(&path, old).unwrap();
        let before = std::fs::metadata(&path).unwrap().modified().unwrap();
        let t = FileToken::new(path.clone());
        assert!(t.matches(old));
        agora_platform::write_private_durable(&path, new.as_bytes()).unwrap();
        // The same length and the same time as before, as a coarse clock would give: only the contents can tell them apart.
        let f = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
        f.set_modified(before).unwrap();
        drop(f);
        assert!(!t.matches(old), "the old token after a rotation");
        assert!(t.matches(new));
        assert!(!t.matches(&format!("{new}0")), "a longer token");
        std::fs::write(&path, "").unwrap();
        assert!(
            !t.matches(new) && !t.matches(""),
            "an empty file matches nothing"
        );
        std::fs::remove_file(&path).unwrap();
        assert!(!t.matches(new), "a missing file matches nothing");
        std::fs::write(&path, new).unwrap();
        assert!(t.matches(new), "a good file matches again");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_file_token_matches_only_itself_whatever_the_length_or_where_it_differs() {
        let t = "0123456789abcdef0123456789abcdef";
        assert!(is_file_token(t, t));
        assert!(
            !is_file_token(t, "1123456789abcdef0123456789abcdef"),
            "first byte"
        );
        assert!(
            !is_file_token(t, "0123456789abcdef0123456789abcdee"),
            "last byte"
        );
        assert!(!is_file_token(t, &t[..31]), "a prefix");
        assert!(!is_file_token(t, &format!("{t}0")), "longer");
        assert!(!is_file_token(t, ""));
    }

    #[test]
    fn hub_notify_rejects_newline_injection_and_preserves_unreadable_file() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = std::env::temp_dir().join(format!(
            "agora-notify-test-{}-{}",
            std::process::id(),
            nanos
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let say = Say(agora_i18n::Catalog::english());
        let mut opts = Opts {
            hub_dir: Some(dir.clone()),
            ntfy: Some("https://ntfy.sh/topic\nwebhook https://evil.example".into()),
            ..Opts::default()
        };
        assert_ne!(hub_notify(&say, &opts), ExitCode::SUCCESS);
        assert!(!dir.join("notify").exists());

        std::fs::write(dir.join("notify"), [0xff, 0xfe]).unwrap();
        opts.ntfy = Some("https://ntfy.sh/legit".into());
        assert_ne!(hub_notify(&say, &opts), ExitCode::SUCCESS);
        assert_eq!(std::fs::read(dir.join("notify")).unwrap(), [0xff, 0xfe]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hub_ssh_preserves_unreadable_ssh_machines_file() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir =
            std::env::temp_dir().join(format!("agora-ssh-test-{}-{}", std::process::id(), nanos));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("ssh-machines"), [0xff, 0xfe]).unwrap();
        let say = Say(agora_i18n::Catalog::english());
        let opts = Opts {
            hub_dir: Some(dir.clone()),
            positional: vec!["add".into(), "box2".into(), "user@host2".into()],
            ..Opts::default()
        };
        assert_ne!(hub_ssh(&say, &opts), ExitCode::SUCCESS);
        assert_eq!(
            std::fs::read(dir.join("ssh-machines")).unwrap(),
            [0xff, 0xfe]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// F518963: a hub's first start and a command beside it make one CA: both files of one pair, the same for everybody.
    #[test]
    fn a_ca_made_by_several_at_once_is_one_pair() {
        let dir = std::env::temp_dir().join(format!("agora-ca-first-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for round in 0..20 {
            let folder = dir.join(round.to_string());
            std::fs::create_dir(&folder).unwrap();
            let start = std::sync::Barrier::new(6);
            let made: Vec<Result<String, String>> = std::thread::scope(|s| {
                let all: Vec<_> = (0..6)
                    .map(|_| {
                        s.spawn(|| {
                            start.wait();
                            load_or_create_ca(&folder).map(|ca| ca.cert_pem().to_string())
                        })
                    })
                    .collect();
                all.into_iter().map(|t| t.join().unwrap()).collect()
            });
            let kept = std::fs::read_to_string(folder.join("ca.pem")).unwrap();
            for one in made {
                assert_eq!(one.as_ref(), Ok(&kept), "round {round}");
            }
            load_or_create_ca(&folder).unwrap();
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn load_or_create_token_preserves_unreadable_file() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir =
            std::env::temp_dir().join(format!("agora-token-test-{}-{}", std::process::id(), nanos));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("token");
        std::fs::write(&path, [0xff, 0xfe]).unwrap();
        assert!(load_or_create_token(&path).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), [0xff, 0xfe]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod password_message_tests {
    use super::*;
    use agora_i18n::Catalog;

    /// #946 (RM-55): `agora password set|clear` count the sessions they signed out with a plural form, so one reads as one.
    #[test]
    fn the_signed_out_count_is_singular_for_one_session_and_plural_for_more() {
        let en = Say(Catalog::english());
        let tr = Say(Catalog::turkish());
        for id in [key!("cli-password-set"), key!("cli-password-cleared")] {
            let one = en.text(id, &[("count", 1i64.into())]);
            assert!(one.ends_with(" 1 open session was signed out."), "{one}");
            let two = en.text(id, &[("count", 2i64.into())]);
            assert!(two.ends_with(" 2 open sessions were signed out."), "{two}");
            let zero = en.text(id, &[("count", 0i64.into())]);
            assert!(
                zero.ends_with(" 0 open sessions were signed out."),
                "{zero}"
            );
            let one = tr.text(id, &[("count", 1i64.into())]);
            assert!(one.ends_with(" Açık bir oturum kapatıldı."), "{one}");
            let two = tr.text(id, &[("count", 2i64.into())]);
            assert!(two.ends_with(" Açık 2 oturum kapatıldı."), "{two}");
        }
    }
}

#[cfg(test)]
mod node_text_tests {
    #[test]
    fn what_a_machine_reported_reaches_the_owners_terminal_as_visible_text() {
        let shown = super::node_text("ops\u{1b}]0;owned\u{7}\nlaptop/web\t\u{202e}x");
        assert!(!shown.chars().any(char::is_control), "{shown:?}");
        assert!(!shown.contains('\u{202e}'), "{shown:?}");
        assert_eq!(super::node_text("/home/a/web"), "/home/a/web");
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod password_commit_tests {
    use super::*;
    use agora_hub::password::{hash_with, vouch_passkey, ScreenPassword};

    /// A test's folder, removed when the test ends (before, every run left `agora-store-*` folders in the temp folder). Bind it before what is
    /// started or opened in it, so that has ended by then.
    struct Tmp(std::path::PathBuf);

    impl std::ops::Deref for Tmp {
        type Target = std::path::PathBuf;
        fn deref(&self) -> &std::path::PathBuf {
            &self.0
        }
    }

    impl AsRef<std::path::Path> for Tmp {
        fn as_ref(&self) -> &std::path::Path {
            &self.0
        }
    }

    impl AsRef<std::ffi::OsStr> for Tmp {
        fn as_ref(&self) -> &std::ffi::OsStr {
            self.0.as_os_str()
        }
    }

    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn tmp(name: &str) -> Tmp {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let d =
            std::env::temp_dir().join(format!("agora-pw-{}-{nanos}-{name}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        Tmp(d)
    }

    /// A hub folder whose store has a password, two sessions, a vouched passkey and an unvouched one. Returns the session tokens.
    fn seed(dir: &Path, fail_vouched_write: bool) -> [String; 2] {
        let tokens = {
            let store = SqliteStore::open(&dir.join("hub.db")).unwrap();
            ScreenPassword::with_iterations(&store, 1_000)
                .set("old screen password")
                .unwrap();
            vouch_passkey(&store, "pk-v").unwrap();
            let signin = SignIn::new(&store, Arc::new(Lockout::new()));
            let now = server::now_ms();
            [
                signin.start_session(now).unwrap(),
                signin.start_session(now).unwrap(),
            ]
        };
        let conn = rusqlite::Connection::open(dir.join("hub.db")).unwrap();
        conn.execute_batch(
            "INSERT INTO passkeys (id, public_key, sign_count, created_ms) VALUES ('pk-v', x'01', 0, 1), ('pk-u', x'02', 0, 1);",
        )
        .unwrap();
        if fail_vouched_write {
            // The last step of a change writes the list of vouched passkeys: after the hash, the sessions and the passkeys.
            conn.execute_batch(
                "CREATE TRIGGER fail_vouched_update BEFORE UPDATE ON settings WHEN NEW.key = 'passkeys_vouched'
                 BEGIN SELECT RAISE(ABORT, 'injected'); END;
                 CREATE TRIGGER fail_vouched_insert BEFORE INSERT ON settings WHEN NEW.key = 'passkeys_vouched'
                 BEGIN SELECT RAISE(ABORT, 'injected'); END;",
            )
            .unwrap();
        }
        tokens
    }

    /// What a change could touch: which of the two passwords verifies, which sessions are live, which passkeys are left.
    fn state(dir: &Path, tokens: &[String; 2]) -> (bool, bool, [bool; 2], Vec<String>) {
        let store = SqliteStore::open(&dir.join("hub.db")).unwrap();
        let screen = ScreenPassword::new(&store);
        let signin = SignIn::new(&store, Arc::new(Lockout::new()));
        let now = server::now_ms();
        let mut passkeys = agora_hub::passkey::ids(&store).unwrap();
        passkeys.sort();
        (
            screen.verify("old screen password"),
            screen.verify("new screen password"),
            [signin.check(&tokens[0], now), signin.check(&tokens[1], now)],
            passkeys,
        )
    }

    fn both() -> Vec<String> {
        vec!["pk-u".to_string(), "pk-v".to_string()]
    }

    fn say() -> Say {
        Say(agora_i18n::Catalog::english())
    }

    /// #1029: `agora password clear` that fails part way exits non-zero and leaves the password, the sessions and the passkeys.
    #[test]
    fn a_clear_that_fails_part_way_exits_non_zero_and_changes_nothing() {
        let dir = tmp("clear-fail");
        let tokens = seed(&dir, true);
        let opts = Opts {
            hub_dir: Some(dir.clone()),
            ..Opts::default()
        };
        assert_ne!(password(&say(), &opts, "clear"), ExitCode::SUCCESS);
        assert_eq!(state(&dir, &tokens), (true, false, [true, true], both()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0067 Amendment B (t-15510): the check "is a way in on" and the clear run under the proxy record's lock, so a window's
    /// `proxy-on` cannot come between them; while another change holds it, the clear is refused and the password stays.
    #[test]
    fn a_clear_waits_for_a_proxy_change_and_changes_nothing_while_one_holds_the_lock() {
        let dir = tmp("clear-locked");
        let tokens = seed(&dir, false);
        let opts = Opts {
            hub_dir: Some(dir.clone()),
            ..Opts::default()
        };
        let held = crate::remotecmd::proxy_lock(&dir).unwrap();
        assert_ne!(password(&say(), &opts, "clear"), ExitCode::SUCCESS);
        assert!(
            state(&dir, &tokens).0,
            "the password was cleared under a held lock"
        );
        drop(held);
        assert_eq!(password(&say(), &opts, "clear"), ExitCode::SUCCESS);
        assert!(!state(&dir, &tokens).0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// #1029: `agora password set` that fails part way (after its prompts) exits non-zero and leaves the old password, the sessions
    /// and the passkeys.
    #[test]
    fn a_set_that_fails_part_way_exits_non_zero_and_changes_nothing() {
        let dir = tmp("set-fail");
        let tokens = seed(&dir, true);
        let hashed = hash_with("new screen password", 1_000).unwrap();
        let code = {
            let store = SqliteStore::open(&dir.join("hub.db")).unwrap();
            commit_password(&say(), &store, Some(&hashed))
        };
        assert_ne!(code, ExitCode::SUCCESS);
        assert_eq!(state(&dir, &tokens), (true, false, [true, true], both()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `agora password clear` and `set` that succeed end every session and drop the unvouched passkey; a clear with no password
    /// set changes nothing.
    #[test]
    fn set_and_clear_end_every_session_and_drop_the_unvouched_passkey() {
        let dir = tmp("set-ok");
        let tokens = seed(&dir, false);
        let hashed = hash_with("new screen password", 1_000).unwrap();
        let code = {
            let store = SqliteStore::open(&dir.join("hub.db")).unwrap();
            commit_password(&say(), &store, Some(&hashed))
        };
        assert_eq!(code, ExitCode::SUCCESS);
        assert_eq!(
            state(&dir, &tokens),
            (false, true, [false, false], vec!["pk-v".to_string()])
        );
        let _ = std::fs::remove_dir_all(&dir);

        let dir = tmp("clear-ok");
        let tokens = seed(&dir, false);
        let opts = Opts {
            hub_dir: Some(dir.clone()),
            ..Opts::default()
        };
        assert_eq!(password(&say(), &opts, "clear"), ExitCode::SUCCESS);
        assert_eq!(
            state(&dir, &tokens),
            (false, false, [false, false], vec!["pk-v".to_string()])
        );
        let store = SqliteStore::open(&dir.join("hub.db")).unwrap();
        let fresh = SignIn::new(&store, Arc::new(Lockout::new()))
            .start_session(server::now_ms())
            .unwrap();
        drop(store);
        assert_eq!(password(&say(), &opts, "clear"), ExitCode::SUCCESS);
        let store = SqliteStore::open(&dir.join("hub.db")).unwrap();
        assert!(SignIn::new(&store, Arc::new(Lockout::new())).check(&fresh, server::now_ms()));
        drop(store);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod record_address_tests {
    /// ADR-0086 step 2: the record names what another machine can dial, in the certificate's order, with the port; never `localhost`,
    /// a loopback, unspecified or link-local address; an IPv6 address in brackets; at most 8.
    #[test]
    fn a_record_names_the_dialable_names_of_the_certificate() {
        let names: Vec<String> = [
            "blackview.local",
            "localhost",
            "LOCALHOST",
            "127.0.0.1",
            "::1",
            "0.0.0.0",
            "169.254.3.4",
            "fe80::1",
            "192.168.1.20",
            "2001:db8::7",
            "",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(
            super::record_addresses(&names, 7443),
            [
                "blackview.local:7443",
                "192.168.1.20:7443",
                "[2001:db8::7]:7443"
            ]
        );
        let many: Vec<String> = (0..12).map(|i| format!("h{i}.lan")).collect();
        assert_eq!(super::record_addresses(&many, 1).len(), 8);
    }

    /// t-5296: a hub that listens on loopback only is reached by this computer only, so its record names no address (the window
    /// offered `<name>.local:7443`, which nothing could reach). Once it listens on the network, it names what its certificate holds.
    #[test]
    #[allow(clippy::unwrap_used)] // Test: the addresses are literals.
    fn a_hub_on_loopback_names_no_address_and_one_on_the_network_its_dialable_names() {
        let names: Vec<String> = [
            "blackview.local",
            "localhost",
            "127.0.0.1",
            "::1",
            "192.168.1.20",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let at = |a: &str| a.parse::<std::net::SocketAddr>().unwrap();
        for listen in ["127.0.0.1:7443", "[::1]:7443", "127.0.0.2:7443"] {
            assert!(
                super::hub_record_addresses(&names, at(listen)).is_empty(),
                "{listen}"
            );
        }
        // The same hub moved to the network: its dialable names.
        for listen in ["192.168.1.20:7443", "0.0.0.0:7443"] {
            assert_eq!(
                super::hub_record_addresses(&names, at(listen)),
                ["blackview.local:7443", "192.168.1.20:7443"],
                "{listen}"
            );
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod hub_ca_tests {
    use super::*;

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("agora-hub-ca-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// `agora hub ca` prints the certificate the file holds and nothing else, never a key, and says why when it prints nothing.
    #[test]
    fn the_ca_command_prints_only_a_certificate_it_can_trust_the_file_to_be() {
        let d = dir("read");
        let ca = Ca::generate(agora_hub::ca::HUB_CA_NAME).unwrap();
        let path = d.join("ca.pem");
        assert_eq!(read_ca(&path), Err(CaRefusal::Missing));
        std::fs::write(&path, ca.cert_pem()).unwrap();
        let pem = read_ca(&path).unwrap();
        assert_eq!(pem, ca.cert_pem());
        assert!(!pem.contains("PRIVATE"), "{pem}");
        // The fingerprint of what it prints is the one `hub fingerprint` shows.
        assert!(agora_desktop_tunnel::fingerprint(&pem).is_ok());
        // A key beside or inside the file is never printed.
        std::fs::write(&path, format!("{}{}", ca.cert_pem(), ca.key_pem())).unwrap();
        assert_eq!(read_ca(&path), Err(CaRefusal::NotACertificate));
        std::fs::write(&path, ca.key_pem()).unwrap();
        assert_eq!(read_ca(&path), Err(CaRefusal::NotACertificate));
        std::fs::write(&path, "not a certificate").unwrap();
        assert_eq!(read_ca(&path), Err(CaRefusal::NotACertificate));
        std::fs::write(&path, vec![b'a'; (CA_MAX_BYTES + 1) as usize]).unwrap();
        assert_eq!(read_ca(&path), Err(CaRefusal::TooBig));
        // A folder, and (where links exist) a link, is not a file to print.
        let folder = d.join("dir");
        std::fs::create_dir(&folder).unwrap();
        assert_eq!(read_ca(&folder), Err(CaRefusal::NotAFile));
        #[cfg(unix)]
        {
            std::fs::write(d.join("real.pem"), ca.cert_pem()).unwrap();
            std::os::unix::fs::symlink(d.join("real.pem"), d.join("link.pem")).unwrap();
            assert_eq!(read_ca(&d.join("link.pem")), Err(CaRefusal::NotAFile));
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// F518042: an import stopped between the old database's move and its log's, then run again: the imported database is not opened
    /// with the old one's log, and the old one keeps its last commit.
    #[test]
    fn an_import_run_again_after_a_stop_leaves_the_old_log_to_the_old_database() {
        use agora_hub::store::EventStore;
        let dir = std::env::temp_dir().join(format!("agora-f518042-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let hub = dir.join("hub");
        std::fs::create_dir_all(&hub).unwrap();
        std::fs::create_dir_all(dir.join("live")).unwrap();
        let live = SqliteStore::open(&dir.join("live/hub.db")).unwrap();
        live.set_setting("k", b"last").unwrap();
        for (from, to) in [
            ("live/hub.db", "hub.db.before-import-20261222"),
            ("live/hub.db-wal", "hub.db-wal"),
        ] {
            std::fs::copy(dir.join(from), hub.join(to)).unwrap();
        }
        let export = dir.join("export.db");
        let e = SqliteStore::open(&export).unwrap();
        e.set_setting("k", b"imported").unwrap();
        drop(e);
        import_db(&hub, &export, Numbers::JumpAhead).unwrap();
        let read = |p: &Path| {
            let v = SqliteStore::open(p).map_err(|e| e.to_string())?;
            v.setting("k").map_err(|e| e.to_string())
        };
        let now = read(&hub.join("hub.db"));
        assert_eq!(now, Ok(Some(b"imported".to_vec())));
        // t-19147: new cards jump ahead, as far again when the same file is imported again, and not for a copy that lacks none.
        let floor = || {
            let v = SqliteStore::open(&hub.join("hub.db")).unwrap();
            v.setting("board_number_floor").unwrap()
        };
        assert_eq!(floor().as_deref(), Some(&b"1000"[..]));
        import_db(&hub, &export, Numbers::JumpAhead).unwrap();
        assert_eq!(floor().as_deref(), Some(&b"1000"[..]));
        import_db(&hub, &export, Numbers::GoOn).unwrap();
        assert_eq!(floor(), None);
        // Such a copy brings the floor its hub had: a hub that comes back from it does not count from below.
        let e = SqliteStore::open(&export).unwrap();
        e.set_setting("board_number_floor", b"5000").unwrap();
        drop(e);
        import_db(&hub, &export, Numbers::GoOn).unwrap();
        assert_eq!(floor().as_deref(), Some(&b"5000"[..]));
        // Whose the log is cannot be told, so it is beside no database; put beside its own by hand, nothing is missing.
        let kept = hub.join("hub.db.before-import-20261222");
        std::fs::rename(
            hub.join("hub.db.log-without-database"),
            hub.join("hub.db.before-import-20261222-wal"),
        )
        .unwrap();
        assert_eq!(read(&kept), Ok(Some(b"last".to_vec())));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bind_retry_waits_differ_between_processes() {
        assert_ne!(bind_retry_waits(101), bind_retry_waits(102));
        assert_eq!(bind_retry_waits(100), [50, 100, 150]);
        assert_eq!(bind_retry_waits(149), [99, 149, 199]);
    }

    #[test]
    fn bind_listener_succeeds_when_holder_releases_after_60ms() {
        let holder = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = holder.local_addr().unwrap().to_string();
        let dropper = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(60));
            drop(holder);
        });
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let listener = rt.block_on(bind_listener(&addr));
        dropper.join().unwrap();
        assert!(
            listener.is_ok(),
            "expected bind to succeed after release: {listener:?}"
        );
    }

    #[test]
    fn bind_listener_fails_with_addr_in_use_after_retries() {
        let _holder = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = _holder.local_addr().unwrap().to_string();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let began = std::time::Instant::now();
        let err = rt.block_on(bind_listener(&addr)).unwrap_err();
        let elapsed = began.elapsed();
        assert_eq!(err.kind(), std::io::ErrorKind::AddrInUse);
        let min_ms: u64 = bind_retry_waits(std::process::id()).iter().sum::<u64>() - 20;
        assert!(
            elapsed >= std::time::Duration::from_millis(min_ms),
            "expected >= {min_ms} ms of retries, got {elapsed:?}"
        );
    }
}
