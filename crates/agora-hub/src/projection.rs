//! The hub's current view of the world, derived from the event log (docs/architecture.md: state is separate
//! from runtime). Pure data, no I/O: `apply` folds one event in, so the view can be rebuilt from the log at any
//! time and is identical however it was built. Clients get this as the snapshot, then live events.
//!
//! Ids are local to the machine that made them (`agent-1` exists on every node), so every entity is keyed by
//! `<producer>/<local id>` in this view (`laptop/agent-1`). Node ids are limited to `[A-Za-z0-9._-]` by the
//! certificate authority, so `/` never appears inside one and the hub can split a key to route a command back to
//! the right node. Project ids are machine-independent already (normalized remote + root commit) and stay as is, except that an
//! older node's id for a repository on a case-insensitive host is folded as a newer node now spells it (ADR-0115, [`fold_event`]).
//!
//! Unknown or out-of-order facts are tolerated (a worktree event for an unseen checkout still records the
//! worktree); the log is the truth, this is a cache.

use std::collections::{BTreeMap, BTreeSet, BinaryHeap, VecDeque};
use std::sync::Arc;

use agora_core::lease::fold_path;
use agora_protocol::v1::event::Body;
use agora_protocol::v1::{AgentState, Event};
use prost::Message;

use crate::ca::RESERVED_HUB_ID;
use crate::store::{EventStore, ReplayPage, StoreError};

pub(crate) mod jobs;
mod local_boards;
pub(crate) mod pauses;
mod process_runs;
pub(crate) mod quota_routes;
pub(crate) mod snap;
pub(crate) mod teams;
pub(crate) use local_boards::valid_local_board_change;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeView {
    pub hostname: String,
    /// ADR-0073 Amendment A (t-6196): the owner's name for the machine (`NodeRenamed`, the latest), empty when none; its id never
    /// changes. `NodeForgotten` clears it.
    pub display_name: String,
    pub os: String,
    pub build: String,
    /// ADR-0069: the node's executable when its folder is not on the node's PATH (`NodeOnline.binary`); empty otherwise.
    pub binary: String,
    /// ADR-0019 Amendment A (t-645): the release target it runs and the update channel it follows (`NodeOnline`), each empty when it
    /// did not say or said something that is no such word.
    pub release_target: String,
    pub update_channel: String,
    /// ADR-0019 Amendment A decision 4 (t-645 step 4): its `update.auto` (`off`, `stable`, `preview`) and why it does nothing
    /// (`channel`, `supervisor`, `unreadable`), each empty when it did not say or said another word.
    pub update_auto: String,
    pub update_auto_off: String,
    pub online: bool,
    pub agents_running: u32,
    pub terminals_open: u32,
    pub memory_used_bytes: u64,
    /// When the node was last heard from: its latest event (node clock), or the hub's record of its link (ADR-0070, hub clock).
    /// What the window shows as "last seen" for a machine that is offline.
    pub last_event_ms: u64,
    /// The generation of the node's latest `NodeLink { up }` (ADR-0070); 0 when none was seen. A `NodeLink` with a lower one is
    /// about a connection that was already replaced and changes nothing.
    pub link_generation: u64,
    /// ADR-0073: the owner had the hub forget this machine while it was offline. Clients are not shown it, or anything it ran, until
    /// it connects again. Its records are kept (a machine that comes back has its folders again; usage still counts).
    pub forgotten: bool,
    /// ADR-0136: the machine's latest CPU, memory and disks, and when they were recorded; kept until a report carries new ones.
    pub machine: MachineView,
    /// ADR-0132: the published capabilities of the link `generation` (`(generation, names)`); `None`: not known. Shown only while that
    /// link is the node's current one.
    pub capabilities: Option<(u64, Vec<String>)>,
    /// ADR-0157 Amendment A: the project folders the node could not open at its latest start (`NodeOnline.missing_projects`, within
    /// [`agora_protocol::missing_projects_kept`]'s caps); replaced at each start. Shown to the owner's full window only.
    pub missing_projects: Vec<String>,
    /// ADR-0151 Amendment A (t-6046): the step left as administrator after an update (`NodeOnline.root_step_build` and
    /// `root_step_command`, only as [`agora_protocol::root_step_kept`] keeps them); replaced at each start. `None`: no step left, or not
    /// known. Shown to the owner's full window only.
    pub root_step: Option<(String, String)>,
    /// ADR-0151 (t-10724): whether the machine's confined agents get namespaces of their own (`NodeOnline.agent_namespaces`) and the
    /// fix it knows (`agent_namespaces_fix`), only as [`agora_protocol::agent_namespaces_kept`] keeps them; replaced at each start.
    /// Empty: not known. The code is shown to every window that sees the machine, the fix to the owner's full window only.
    pub agent_namespaces: (String, String),
    /// What confinement really closes on the machine: `NodeOnline.confinement_sockets` (ADR-0083 Amendment B) and `confinement_offline`
    /// (t-10728), only as [`agora_protocol::machine_confinement_kept`] keeps them; replaced at each start. Empty: not known. Shown to
    /// every window that sees the machine.
    pub confinement: (String, String),
    /// ADR-0041 Amendment C (t-3922): how the machine last said it gates typing (its newest `NodeTyping`, through [`typing_kept`]),
    /// kept while it is offline as the last known; `None`: not known. `reason` is shown to the owner's full window only.
    pub typing: Option<agora_protocol::v1::NodeTyping>,
    /// t-13685: whether the machine, a standby, could take this hub over, as it said last (through [`standby_ready_kept`]); kept while
    /// it is offline. `None`: not known, or no standby. The owner's full window only.
    pub standby_ready: Option<agora_protocol::v1::StandbyReadyChanged>,
    /// ADR-0032: why the SSH tunnel this hub holds to the machine is down, as the hub said last; `None`: it is up, there is none, or the
    /// machine has connected since. The owner's full window only.
    pub ssh_tunnel: Option<agora_protocol::v1::SshTunnelChanged>,
    /// t-6183 (M7.3): when the machine's newest unrevoked certificate ends (milliseconds), from the hub's own device rows; 0: not known.
    /// No event says it: the projection leaves it 0, and a window's snapshot is given it as it is sent (`server::client`).
    pub cert_ends_at_ms: u64,
    pub jobs: Vec<agora_protocol::v1::JobChanged>,
    /// ADR-0210: the pauses of its agents that are open or whose agents still wait, as the machine said each last ([`pauses`]).
    pub pauses: Vec<agora_protocol::v1::AgentsPauseChanged>,
}

/// ADR-0041 Amendment C (t-3922): whether a typing report's `reason` may be kept as it is: empty, or a code-shaped one (at most 64 bytes
/// of `[a-z._]`) with `UNREAD`. A window words only the codes it knows; the hub keeps no other text a node sends there.
pub(crate) fn typing_reason_kept(typing: &agora_protocol::v1::NodeTyping) -> bool {
    typing.reason.is_empty()
        || (typing.mode == agora_protocol::v1::NodeTypingMode::Unread as i32
            && typing.reason.len() <= 64
            && typing
                .reason
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b == b'.' || b == b'_'))
}

/// ADR-0041 Amendment C (t-3922): a typing report as the hub keeps and shows it: its `reason` cleared unless [`typing_reason_kept`].
pub(crate) fn typing_kept(
    typing: &agora_protocol::v1::NodeTyping,
) -> agora_protocol::v1::NodeTyping {
    let mut kept = typing.clone();
    if !typing_reason_kept(typing) {
        kept.reason.clear();
    }
    kept
}

/// t-13685: whether a standby's report may be kept as it is: a reason only with `NO`, a word of at most 64 bytes of `[a-z_]`.
pub(crate) fn standby_reason_kept(said: &agora_protocol::v1::StandbyReadyChanged) -> bool {
    said.reason.is_empty()
        || (said.state() == agora_protocol::v1::StandbyReady::No
            && said.reason.len() <= 64
            && said
                .reason
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b == b'_'))
}

/// t-13685: a standby's report as the hub keeps it: no reason that [`standby_reason_kept`] refuses; `None` for one that says nothing.
pub(crate) fn standby_ready_kept(
    said: &agora_protocol::v1::StandbyReadyChanged,
) -> Option<agora_protocol::v1::StandbyReadyChanged> {
    let mut kept = said.clone();
    if !standby_reason_kept(said) {
        kept.reason.clear();
    }
    (said.state() != agora_protocol::v1::StandbyReady::Unspecified).then_some(kept)
}

/// ADR-0197 (t-11275): the most children an `AgentResources` names, and a child's name at most (bytes), as the node sends them.
pub const RESOURCE_CHILDREN: usize = 3;
pub const RESOURCE_CHILD_NAME: usize = 64;

/// ADR-0197 step 3: an `AgentResources` as the hub keeps it, or `None` for one it refuses whole: a CPU share over all the machine's CPUs
/// (1000 permille). Its children are kept only when there are at most [`RESOURCE_CHILDREN`], each with a visible name of at most
/// [`RESOURCE_CHILD_NAME`] bytes and a share within 1000; else the figures stay and the children go (the node's own words are not
/// trusted to be short or plain).
pub(crate) fn resources_kept(
    e: &agora_protocol::v1::AgentResources,
) -> Option<agora_protocol::v1::AgentResources> {
    if e.cpu_permille > 1000 {
        return None;
    }
    let mut kept = e.clone();
    let child_ok = |c: &agora_protocol::v1::ChildProcess| {
        !c.name.is_empty()
            && c.name.len() <= RESOURCE_CHILD_NAME
            && agora_core::text::visible(&c.name) == c.name
            && c.cpu_permille <= 1000
    };
    if kept.children.len() > RESOURCE_CHILDREN || !kept.children.iter().all(child_ok) {
        kept.children.clear();
    }
    Some(kept)
}

/// t-11594: the most browsers kept for an agent, as many as its node shows (ADR-0196 D2).
pub const AGENT_BROWSERS: usize = 4;

/// t-11594: a node's word about a browser as the hub keeps it: its id short and plain, its port a port, its list of origins at most 256
/// visible ASCII characters or empty. `None` for one that names no browser in that shape.
pub(crate) fn browser_kept(
    e: &agora_protocol::v1::BrowserSeen,
) -> Option<agora_protocol::v1::BrowserSeen> {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b == b'-' || b == b'_';
    if e.browser_id.is_empty()
        || e.browser_id.len() > 64
        || !e.browser_id.bytes().all(plain)
        || e.devtools_port > u32::from(u16::MAX)
    {
        return None;
    }
    let mut kept = e.clone();
    if kept.allow_origins.len() > 256 || !kept.allow_origins.bytes().all(|b| b.is_ascii_graphic()) {
        kept.allow_origins.clear();
    }
    Some(kept)
}

/// ADR-0132: the capabilities the hub publishes to windows, of those a node's link negotiated. A capability is added here when a client
/// uses it.
pub const PUBLISHED_CAPABILITIES: &[&str] = &[
    // ADR-0185 step 14 (t-9230): a machine whose own boards take a pinned specialist flow (Set up a flow offers it there).
    agora_protocol::handshake::FLOW_SPECIALISTS_V1,
    "agent.restart.v1",
    "agent.prompt_review.v1",
    "task.dispatch",
    // ADR-0064 decision 3: the window offers a machine's workspace clean-up only where the machine answers it.
    "workspaces.v1",
    // ADR-0064 Amendment B (t-10726): the window offers "Clean build output" for a selected folder only where the machine does it.
    "workspaces.selected.v1",
    // ADR-0145 point 2: the window sends Helper's first message to a terminal agent only where its machine waits for the ready screen.
    "prompt.startup",
    // ADR-0142: the window offers "Install on this machine" only where the machine installs from its own signed list.
    "agents.install",
    // t-606: the window offers Sign in only where the machine runs it.
    "agent.sign_in.v1",
    agora_protocol::handshake::DEFAULT_LOGIN_V1,
    // ADR-0150: the window offers "Copy last reply" only where the machine answers it.
    agora_protocol::handshake::LAST_REPLY_V1,
    // ADR-0168: the window shows a terminal agent's Chat view only where the machine reads its conversation.
    agora_protocol::handshake::CHAT_TRANSCRIPT_V1,
    agora_protocol::handshake::BOUND_PREVIEW_FEEDBACK_V1,
    // ADR-0019 Amendment A (t-645): the window offers "Update to X" only where the machine takes updates from its hub.
    agora_protocol::handshake::NODE_UPDATE_V1,
    // ADR-0019 Amendment D (t-6297): and "Restart Agora on this machine" only where the machine takes a restart from the window.
    agora_protocol::handshake::NODE_RESTART_V1,
    // ADR-0160 Amendment A decision 7 (t-6584 step 8): the restart and update dialogs count a machine's confined agents as kept only
    // where the machine keeps them.
    agora_protocol::handshake::NODE_HOLDER_CONFINED_V1,
    // ADR-0160 Amendment B (t-10836): and that a macOS node keeps its confined terminal agents, not its adapters.
    agora_protocol::handshake::NODE_HOLDER_CONFINED_TERMINALS_V1,
    // t-15499: the window says where agents run in a holder from an earlier version.
    agora_protocol::handshake::NODE_KEEPER_OLDER_V1,
    agora_protocol::handshake::CHAT_EARLIER_HISTORY_V1,
    agora_protocol::handshake::BOARD_TASK_ANCHORS_V1,
    // ADR-0155 slice 2 (t-2128): the window offers the leader's permission on a machine's own board only where that machine keeps it.
    agora_protocol::handshake::TEAM_LEADER_GIVE_V1,
    // ADR-0156 slice 3 (t-3205 S7b): and `move_on_quota` in it only where that machine acts on it.
    agora_protocol::handshake::TEAM_MOVE_ON_QUOTA_V1,
    // ADR-0156 slice 3 (t-3205 S8b, 2e): the window offers a shared-board hand-on target only on a machine the hub's route takes (it
    // also needs `task.dispatch`, above). A node board's `task.transfer.v1` cannot tell: a node offers it only while it writes a board.
    agora_protocol::handshake::TASK_TRANSFER_TARGET_V1,
    agora_protocol::handshake::TASK_DISPATCH_REF_V1,
    // ADR-0095 Amendment A (t-16003): the window offers Give for a card on a machine's own board only where that machine takes a give
    // bound to its board; without the word here no window ever offered it.
    agora_protocol::handshake::TASK_DISPATCH_LOCAL_WRITER_V1,
    agora_protocol::handshake::BOARD_HISTORY_V1,
    // ADR-0100 Amendment A (t-4606): a window asks for a fresh screen (frame kind 5) only on a terminal whose machine takes it.
    agora_protocol::handshake::TERMINAL_REPAINT_V1,
    // ADR-0171 (t-5890): Start an agent offers "New folder…" and "Clone a repository" only where the machine makes them.
    agora_protocol::handshake::FILES_FOLDER_CREATE_V1,
    agora_protocol::handshake::GIT_CLONE_V1,
    // ADR-0169 (t-6003 S3b-3c): the window offers a flow on a machine's own board only where that machine runs its flows, and shows
    // each machine's `flow` policy (give, give and check) where a flow's slot is bound.
    agora_protocol::handshake::FLOW_V1,
    agora_protocol::handshake::FLOW_GIVE_V1,
    agora_protocol::handshake::FLOW_CHECK_V1,
    // ADR-0169 Amendment D (t-11088 c3): the window offers adding a flow beside the others, or putting one in the place of another, only
    // where the board's writer runs several (and on the shared board every machine running the project's agents; each enable is still
    // checked by the writer itself). A node with a mesh offers it from b4c.
    agora_protocol::handshake::FLOW_MANY_V1,
    // ADR-0170 (t-6280): the owner's window offers "Let agents start agents…" on a machine card only where that machine keeps start
    // grants (t-5861 step 2); without it here the window never saw the word and never offered the permission.
    agora_protocol::handshake::AGENT_START_GRANT_V1,
    // ADR-0166 (t-5518): the owner's window offers "Update agents on this machine" only where that machine runs agents' own updaters
    // (offered under its policy `agents.self_update`); without it here no window ever showed the list (found by the Linux real run).
    agora_protocol::handshake::AGENT_SELF_UPDATE_V1,
    // ADR-0172 (t-6009): the GitHub tab offers "Connect with <machine>'s GitHub login" only where that machine reads GitHub through its
    // own gh login (offered under its policy); its window step quotes the word.
    agora_protocol::handshake::GITHUB_GH_READ_V1,
    // ADR-0163 (t-6186): the owner's window moves and adds cards on a machine's own board (To do, Reopen, Add inside To do, place) only
    // where that machine takes the owner's edits there.
    agora_protocol::handshake::BOARD_STAGE_V1,
    // ADR-0163 Amendment A (t-6360): and Mark done / Send to review there.
    agora_protocol::handshake::BOARD_FINISH_V1,
    // ADR-0195 (t-10995): the window shows "Waits for review of t-N" and keeps Accept off on a machine's own board only where that
    // machine counts a dependency in Review as met for starting, not finishing.
    agora_protocol::handshake::BOARD_REVIEW_DEPS_V1,
    // ADR-0163 (t-6381, #1279): the window opens a card on a machine's own board (its details, read-only) only where that machine reads
    // its board for a window.
    agora_protocol::handshake::TASK_READ_LOCAL_V1,
    // ADR-0192 (t-10593): the Everyone room counts, before it sends, the agents its message reaches: those on a machine that takes a
    // person's channel post (`team_chat.post.v1`), marked where the machine also takes the owner's message to every agent.
    agora_protocol::handshake::TEAM_CHAT_POST_V1,
    agora_protocol::handshake::MESH_BROADCAST_V1,
    // ADR-0088 Amendment B (t-11655): a window knows which machines withdraw a suggestion when its port stops listening, and keeps the
    // card of one that does not until its agent ends or the person dismisses it.
    agora_protocol::handshake::PREVIEW_SUGGEST_GONE_V1,
    // ADR-0199: show the image picker only for agents on a machine that takes uploads.
    agora_protocol::handshake::JOB_V1,
    agora_protocol::handshake::AGENT_ATTACH_V1,
    // ADR-0199 Amendment B: a window lets Send go with images and no words only for an agent on a machine that takes such a prompt.
    agora_protocol::handshake::CHAT_IMAGES_ONLY_V1,
    // ADR-0199 Amendment C: a window asks for a conversation's pictures only a machine that keeps them.
    agora_protocol::handshake::CHAT_IMAGE_READ_V1,
    // ADR-0210: a window offers "Pause all" only for a machine that pauses its agents.
    agora_protocol::handshake::AGENTS_PAUSE_V1,
];
// ADR-0132: a node's published list is kept to 48 words (protocol.md). Raised from 16 with its 17th word (t-4606), and from 32 with its
// 33rd (t-6584 step 8, the maintainer's word): nothing reads the number, the list is a `repeated string`, and dropping a word would
// hide a feature an older window still offers by it.
const _: () = assert!(PUBLISHED_CAPABILITIES.len() <= 48);

/// t-606: the most pending sign-ins kept per node (as the node keeps them).
pub const SIGN_INS_PER_NODE: usize = 16;

/// t-577: a confinement word from a node, kept only when it is one Agora knows (the window maps each to its own words).
/// ADR-0134 decision 4 (M3.10): an account id as a node may announce it (`acct-` and 16 lowercase hex), else empty.
fn account_word(w: &str) -> String {
    let ok = w.len() == 21
        && w.starts_with("acct-")
        && w[5..]
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    if ok {
        w.to_string()
    } else {
        String::new()
    }
}

fn confinement_word(w: &str) -> String {
    match w {
        "off" | "worktree" | "worktree-offline" => w.to_string(),
        _ => String::new(),
    }
}

/// ADR-0202 decision 3: a word this hub does not know is "not known".
fn kept_word(kept: i32) -> i32 {
    agora_protocol::v1::KeptThroughRestart::try_from(kept).unwrap_or_default() as i32
}

/// The published subset of `names`: allow-listed, sorted, once each.
pub fn published_capabilities(names: &[String]) -> Vec<String> {
    let mut out: Vec<String> = names
        .iter()
        .filter(|n| PUBLISHED_CAPABILITIES.contains(&n.as_str()))
        .cloned()
        .collect();
    out.sort();
    out.dedup();
    out
}

/// ADR-0136: a machine's figures as its latest `NodeResources` that carried them said (zero: not reported).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MachineView {
    pub cpu_count: u32,
    pub cpu_busy_permille: u32,
    pub memory_total_bytes: u64,
    pub memory_available_bytes: u64,
    pub disks: Vec<agora_protocol::v1::DiskUsage>,
    pub workspaces_bytes: u64,
    pub at_ms: u64,
}

/// The most disks kept per machine (the node sends at most 8).
const MAX_DISKS: usize = 8;

/// t-6402 (ADR-0175 decision 6): the one reach word kept for a stopped agent, a dormant agent mail may resume (the mesh's own word,
/// `agora_mesh::broker::REACH_RESUME`).
const RESUME_WORD: &str = agora_mesh::broker::REACH_RESUME;

impl NodeView {
    fn unknown(online: bool) -> Self {
        Self {
            hostname: String::new(),
            display_name: String::new(),
            os: String::new(),
            build: String::new(),
            binary: String::new(),
            release_target: String::new(),
            update_channel: String::new(),
            update_auto: String::new(),
            update_auto_off: String::new(),
            online,
            agents_running: 0,
            terminals_open: 0,
            memory_used_bytes: 0,
            last_event_ms: 0,
            link_generation: 0,
            forgotten: false,
            machine: MachineView::default(),
            capabilities: None,
            missing_projects: Vec::new(),
            root_step: None,
            agent_namespaces: Default::default(),
            confinement: Default::default(),
            typing: None,
            standby_ready: None,
            ssh_tunnel: None,
            cert_ends_at_ms: 0,
            jobs: Vec::new(),
            pauses: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeView {
    pub checkout_id: String,
    pub path: String,
    pub branch: String,
    pub files_changed: u32,
    pub insertions: u32,
    pub deletions: u32,
    pub head_commit: String,
}

/// ADR-0058: what an agent's adapter reported about its session beyond tokens.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SessionView {
    /// The last `AgentSessionOptions` (its `agent_id` is the node's local id).
    pub options: Option<agora_protocol::v1::AgentSessionOptions>,
    /// ADR-0090: the last `AgentSessionConfig` and `AgentCommands` (local agent id), kept so a window that connects later sees the
    /// model, mode and effort options and the slash commands. Bounded ([`MAX_CONFIG_BYTES`]); gone when the agent ends.
    pub config: Option<agora_protocol::v1::AgentSessionConfig>,
    pub commands: Option<agora_protocol::v1::AgentCommands>,
    /// The context's level and size as last reported; 0 when never reported.
    pub context_tokens: u64,
    pub context_window: u64,
    /// The sum of the cost the agent reported itself, in micro-units of `currency`; `None` when it reported none. A report in
    /// another currency starts the sum again.
    pub cost_micros: Option<u64>,
    pub currency: String,
}

/// ADR-0090: the largest `AgentSessionConfig` or `AgentCommands` the hub keeps, encoded. A node already holds to 64 options of 64
/// choices and 100 commands; this is the hub's own bound, so a node that does not cannot make the view grow. A larger report is not
/// kept (and the one before it is dropped, as it was replaced).
pub const MAX_CONFIG_BYTES: usize = 64 * 1024;
/// ADR-0090: counts the hub accepts (the node's caps).
const MAX_CONFIG_OPTIONS: usize = 64;
const MAX_CONFIG_CHOICES: usize = 64;
const MAX_COMMANDS: usize = 100;

/// Follow-ups ("A report about an agent before its start", t-4229): a node's tick may record an agent's first modes, config, commands,
/// session and state before its start records `AgentStarted`. The view holds such a report for that start: for at most this long by
/// the node's own clock (the events' `at_ms`, never this machine's, so a view rebuilt from the log holds the same), for at most this
/// many agents and this many encoded bytes per node, the oldest agent out first.
pub(crate) const EARLY_HELD_MS: u64 = 60_000;
pub(crate) const EARLY_AGENTS_PER_NODE: usize = 64;
pub(crate) const EARLY_BYTES_PER_NODE: usize = 256 * 1024;

/// The reports held for one agent its node has not started yet ([`View::early`]): the last of each kind, in arrival order.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Early {
    /// The first held report's sequence number: the node's oldest held agent goes first.
    first_seq: u64,
    /// The newest held report's own time (the node's clock).
    last_at_ms: u64,
    /// The held reports' encoded size, counted once per hold.
    bytes: usize,
    events: Vec<Event>,
}

/// ADR-0122 (open question 4): at most this many shared items are given to one agent, so at most this many are kept for it.
pub const MAX_SHARED_ITEMS: usize = 32;

/// ADR-0122 Amendment B decision 7: a `SharedItemRef.not_given_code` the hub keeps: empty (given), or a reason word of at most 64
/// lowercase letters, digits, `_` and `.`, as `share.refused` reasons are.
fn not_given_code_ok(code: &str) -> bool {
    code.len() <= 64
        && code
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'.')
}

#[derive(Debug, Clone, PartialEq)]
pub struct AgentView {
    pub(crate) run_id: Option<[u8; 16]>,
    pub(crate) started_seq: u64,
    /// Latest log position where continuity of the run was lost or a new run started.
    pub(crate) run_since: u64,
    /// A startup announcement named this exact run. Wait for its AgentStarted before accepting calls.
    pub(crate) awaiting_restart_start: bool,
    pub node_id: String,
    pub project_id: String,
    pub worktree_id: String,
    pub kind: String,
    pub state: AgentState,
    /// True when the state was reported by the agent or an adapter rather than read from the screen.
    pub reported: bool,
    pub session_id: Option<String>,
    pub running: bool,
    pub exit_code: Option<i32>,
    pub input_tokens: u64,
    pub output_tokens: u64,
    /// The model the agent last reported with usage that counted tokens; empty until it reports one. A new start begins again from
    /// empty; the same process said again keeps it.
    pub model: String,
    /// ADR-0053: the owner had the hub forget this closed agent. It is no longer listed to clients; its tokens and cost still count.
    pub forgotten: bool,
    /// ADR-0058.
    pub session: SessionView,
    /// ADR-0057: the hub-wide key (`<node>/<agent>`) of the agent that started this one; empty when the user did.
    pub parent_agent_id: String,
    /// ADR-0119 decision 10: a helper another machine asked for: its parent's machine and that machine's agent (empty otherwise).
    pub parent_node_id: String,
    pub parent_node_agent_id: String,
    /// ADR-0059: the launch options it was started with, and whether it acts without asking (the badge).
    pub launch_options: Vec<String>,
    pub skips_permissions: bool,
    pub resume_permission_reason: Option<String>,
    /// ADR-0123: `AgentStarted.launch_settings`, `(id, value)` (at most 8).
    pub launch_settings: Vec<(String, String)>,
    /// t-577 (ADR-0047): `AgentStarted.confinement` and `confinement_on_restart`, each one of the known words or empty.
    pub confinement: String,
    pub confinement_on_restart: String,
    /// ADR-0202 decision 3: `KeptThroughRestart` of the latest `AgentStarted` or `AgentInterrupted`; a value this hub does not know is 0.
    pub kept: i32,
    /// ADR-0060 Amendment C: `AgentExited.restartable`: `Some(resumable)` while a person may bring this ended agent back; cleared by the
    /// next `AgentStarted` (a new view) and by `AgentInterrupted`.
    pub restart: Option<bool>,
    /// ADR-0134 decision 4 (M3.10): `AgentStarted.account_id` when it is an account id (`acct-` and 16 lowercase hex), else empty.
    /// Shown to the owner's full window only.
    pub account_id: String,
    /// ADR-0060: the node found this agent interrupted (running when the node stopped). Cleared by its next `AgentStarted`.
    pub interrupted: Option<InterruptedView>,
    /// ADR-0210: a pause stopped it and it waits to go on (`AgentExited.paused`). Cleared by its next `AgentStarted` and by an end that is
    /// no pause's.
    pub paused: Option<pauses::PausedView>,
    /// ADR-0101: the "always" answers the agent's process holds, as `(approval id, action)`, newest last, at most
    /// [`MAX_ALWAYS_ALLOWED`]. Cleared when it ends, is interrupted or starts again.
    pub always_allowed: Vec<(String, String)>,
    /// ADR-0094: the kind of the program a person runs by hand in this plain terminal (`AgentRunsInside`); empty when none. Only a
    /// running agent has one (a node sends it for its `shell` agents); cleared by its next `AgentStarted`, its end, its interruption and its node's start.
    pub runs_inside: String,
    /// ADR-0122: the shared items it was started with (`AgentStarted.shared_items`), `(name, item hash, not given code)`, at most
    /// [`MAX_SHARED_ITEMS`]. The code is empty for an item it was given; set, the item was in its scope but not given, and says why
    /// (Amendment B decision 7). Replaced by its next `AgentStarted`; kept after it ends, since it says what that run had.
    pub shared_items: Vec<(String, String, String)>,
    /// ADR-0147 Amendment A: the last `AgentUnreadChanged` of its running process, the count of Team chat items waiting unread and
    /// when the oldest arrived (0 with a count of 0). Cleared by its `AgentStarted`, `AgentExited` and `AgentInterrupted`; kept while
    /// its machine is offline, as its other last-known state.
    pub unread_messages: u32,
    pub unread_since_ms: u64,
    /// ADR-0147 Amendment B (t-3966): that event's keys, one per newest unread item (at most 64, never more than the count; none from
    /// a node that sends none), kept and cleared with the count.
    pub unread_keys: Vec<u64>,
    pub unread_wake_reason: i32,
    pub unread_wake_outcome: i32,
    /// ADR-0190 Amendment E: the run said that the notice of its newest direct item began a turn; cleared as the count is.
    pub unread_wake_turn: i32,
    /// t-14604: that event's `box`, why the node cannot tell this idle agent that messages wait; cleared as the reason above is.
    pub unread_box: i32,
    /// ADR-0175 decision 6 (t-6332 slice C): the last `AgentReachChanged` of its running process, how mail reaches it (`waiting`,
    /// `wake`, `unread`, `none`, ...) and why for `none`; words only, each at most 32 bytes of `[a-z_]` (any other clears both).
    /// Cleared with the unread count; empty from an older node or a link that did not agree on `mesh.reach.v1`.
    pub mesh_reach: String,
    pub mesh_reach_reason: String,
    /// ADR-0197 step 3 (t-11275): the last `AgentResources` its node said of its running process (CPU share, memory, processes, those
    /// that outlived its tree), as [`resources_kept`] keeps it; cleared with the unread count, so a stopped agent shows none. Kept
    /// while its machine is offline, as its other last-known state; never from another machine.
    pub resources: Option<agora_protocol::v1::AgentResources>,
    /// t-11594: the real browsers in its process tree now (`BrowserSeen` with no later `BrowserGone`), at most [`AGENT_BROWSERS`], as
    /// [`browser_kept`] keeps each; cleared with its process.
    pub browsers: Vec<agora_protocol::v1::BrowserSeen>,
    /// t-6322 (ADR-0167 Amendment B, step 2b-2b): a run started from dormancy (its node said `resume` for the agent, and it was
    /// resumed for mail) carries the claims of its dormant runs: the run position where it first went dormant. Cleared by a run that did
    /// not come from dormancy, a person's stop or a forget, so a carry never rides on past them.
    pub carried_since: Option<u64>,
    /// ADR-0155 (slice 1 supplement, field 40): the first run of the agent as its node's ledger keeps it, as the agent's last
    /// `AgentStarted.first_run_id` states it (a start from an older node, which states none, sets it back to `None`: never kept from
    /// before), the identity a team names. Shown only to the unscoped owner's window: in its snapshot (`AgentSnapshot.first_run_id`,
    /// 61) and in the `AgentStarted` events it gets (t-2980).
    pub(crate) first_run: Option<[u8; 16]>,
    /// The Office state-time supplement (`AgentSnapshot.state_since_ms`, 62): `Event.at_ms` (the producer's clock) of the event that
    /// put the agent in its current `state`. Set by its `AgentStarted`; moved only by a change of state ([`AgentView::set_state`]), so
    /// an `AgentStateChanged` that repeats the state or only flips `reported` keeps it.
    pub state_since_ms: u64,
    /// The state and its time before a node re-stated this same run (a resync's or a restart's `AgentStarted`, which starts every
    /// agent at idle): the state the node then reports back keeps the time it had. Cleared by the next state event.
    pub(crate) resumed: Option<(AgentState, u64)>,
    /// ADR-0161: what the running agent is doing now, in one line, as its node last sent it ([`crate::activity`]), and the link
    /// that set it (the hub's generation of that node's connection). Memory only: never from the store, never replicated. Cleared
    /// by a new run's `AgentStarted`, its `AgentExited` and `AgentInterrupted`, its node's start that does not take it up, and the end
    /// of that link.
    pub activity: Option<(agora_protocol::v1::AgentActivity, u64)>,
    /// ADR-0161: [`View::activity_version`] when `activity` last changed (0: never), for the windows' [`crate::activity::Feed`].
    pub(crate) activity_version: u64,
}

impl AgentView {
    /// t-6322 (ADR-0167 Amendment B, step 2b-2b): stopped by its own end and kept dormant by its node, which said `resume` for it (the
    /// projection keeps that word only from the agent's own node, and only after its exit): mail, a handoff or a task acceptance for
    /// its last run is still taken there.
    pub(crate) fn dormant(&self) -> bool {
        !self.running
            && !self.forgotten
            && self.exit_code.is_some()
            && !self.awaiting_restart_start
            && self.mesh_reach == RESUME_WORD
            && self.run_id.is_some()
    }

    /// Its node keeps the mail of its last run for its next one: dormant, or stopped by a pause (ADR-0210).
    pub(crate) fn mail_kept(&self) -> bool {
        self.dormant()
            || (self.paused.is_some() && !self.running && !self.forgotten && self.run_id.is_some())
    }

    /// The claims this agent keeps on a shared board at a task changed at board position `pos` (ADR-0124 Amendment A): while it runs,
    /// awaits its start, or (t-6322, step 2b-2b) is dormant on its node, and not forgotten, for a claim no older than its run, or no
    /// older than where it first went dormant when its run was resumed for mail ([`Self::carried_since`]). A paused agent keeps its run's
    /// (ADR-0210): the pause does not end that run here, and its next run goes on with it.
    pub(crate) fn keeps_claims_from(&self, pos: u64) -> bool {
        (self.running || self.awaiting_restart_start || self.dormant() || self.paused.is_some())
            && !self.forgotten
            && (self.run_since <= pos || self.carried_since.is_some_and(|c| c <= pos))
    }

    /// ADR-0161: drops the agent's activity line, if it has one, at the next of `version`.
    pub(crate) fn drop_activity(&mut self, version: &mut u64) {
        if self.activity.take().is_some() {
            *version += 1;
            self.activity_version = *version;
        }
    }

    /// The state-time rule: a new state takes the event's time, the same state keeps the time it has.
    pub(crate) fn set_state(&mut self, state: AgentState, at_ms: u64) {
        self.resumed = None;
        if self.state != state {
            self.state = state;
            self.state_since_ms = at_ms;
        }
    }
}

/// ADR-0094: a kind id the hub keeps from `AgentRunsInside`: a manifest's id, at most 64 lowercase letters, digits, `-`, `_` or `.`.
fn runs_inside_kind(kind: &str) -> bool {
    !kind.is_empty()
        && kind.len() <= 64
        && kind.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_' | b'.')
        })
}

/// ADR-0101: how many "always" answers the hub lists per agent (the newest are kept).
pub const MAX_ALWAYS_ALLOWED: usize = 16;

/// #1150: how many decided approvals of one machine the view remembers (see [`View::resolved_approvals`]); as many as a node's
/// announcement restates (`agora_node::daemon::RESOLVED_KEPT`).
pub const RESOLVED_APPROVALS_KEPT: usize = 256;

/// ADR-0060: what `AgentInterrupted` said about an agent.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InterruptedView {
    /// Resume continues its own session; false: only Start again (a new session in the same folder).
    pub resumable: bool,
    pub at_ms: u64,
    pub folder: String,
    /// Its process from before the node's restart still runs: Stop it before Resume.
    pub still_running: bool,
    /// ADR-0205: why the node did not bring it back by itself, and the refusal's code; empty when it did not say.
    pub not_brought_back: String,
    pub not_brought_back_code: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalView {
    pub node_id: String,
    pub agent_id: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalView {
    pub agent_id: String,
    pub action: String,
    pub detail: String,
    pub expires_at_ms: u64,
    /// When the machine asked (its clock): with the answer's time, also the machine's, how long the agent waited.
    pub requested_at_ms: u64,
    /// ADR-0101: `ApprovalRequested.scopes`, `always_label` and `always_option_id`, relayed as the node said them.
    pub scopes: Vec<i32>,
    pub always_label: String,
    pub always_option_id: String,
    /// ADR-0028 Amendment A: `ApprovalRequested.signed_detail`, relayed as the node said it.
    pub signed_detail: bool,
}

/// ADR-0169: a board's flow paused at its budget, from its writer's `change` and the flow `kept` before (its same version keeps the
/// statement it was enabled with, which that change carries none of; a replacement may reuse the same TOML, so pins are carried only
/// with their exact statement).
fn paused_flow(
    kept: &agora_protocol::v1::FlowChanged,
    change: &agora_protocol::v1::FlowChanged,
) -> agora_protocol::v1::FlowChanged {
    let mut paused = change.clone();
    if paused.statement.is_none() {
        paused.specialist_pins.clear();
        if kept.flow_sha256 == change.flow_sha256
            && (kept.specialist_pins.is_empty() || kept.team_version == change.team_version)
        {
            paused.statement = kept.statement.clone();
            if paused.statement.is_some() {
                paused.specialist_pins.clone_from(&kept.specialist_pins);
            }
        }
    }
    paused
}

/// ADR-0169 Amendment A: whether the hub's change `t` restates `row` with only its flow run moved: every field the card's own change
/// would carry is equal, and the run is not. A field `TaskChanged` gains later is compared too, so a change carrying it is never read
/// as a restatement.
fn restates(t: &agora_protocol::v1::TaskChanged, row: &TaskView) -> bool {
    let own = agora_protocol::v1::TaskChanged {
        task_id: t.task_id.clone(),
        project_id: row.project_id.clone(),
        title: row.title.clone(),
        claimed_by_agent_id: row.owner.clone(),
        done: row.done,
        // Never set in the hub's own view (a scoped window's cut only).
        owner_redacted: false,
        flow_run: None,
        reviews: row.reviews.clone(),
    };
    let said = agora_protocol::v1::TaskChanged {
        flow_run: None,
        ..t.clone()
    };
    said == own && t.flow_run != row.flow_run
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskView {
    /// Origin of the last legacy row. A local projection may retire only its own row.
    pub(crate) legacy_writer: Option<String>,
    pub(crate) board_revision: Option<u64>,
    /// The latest assignment's event, retained with its report so a flow can prove it assigned that work.
    pub(crate) assignment_revision: Option<u64>,
    pub(crate) board_position: u64,
    pub project_id: String,
    pub title: String,
    /// `<node>/<agent>`; empty while the task is open.
    pub owner: String,
    pub done: bool,
    pub(crate) parent_task_id: Option<String>,
    pub(crate) fields: Option<agora_protocol::v1::TaskFields>,
    pub(crate) anchor: Option<agora_protocol::v1::TaskAnchor>,
    /// ADR-0131: the owner marked the task for automatic pickup (kept until cleared), and the last pickup a rule made of it.
    pub(crate) pickup_eligible: bool,
    pub(crate) picked_up: Option<agora_protocol::v1::TaskPickedUp>,
    /// ADR-0049 Amendment B addendum (t-945): set only in a scoped window's cut (`Scope::cut_shared_boards`), when the task's owner
    /// runs where the person does not hold the project; `owner` is then empty. Never set in the hub's own view.
    pub(crate) owner_hidden: bool,
    /// ADR-0156 slice 3 (t-3205 S8): the holder's checkpoint, kept only while it is pinned to the task's claim as it stands (its claim
    /// revision is `board_revision`): any later write of the task drops it.
    pub(crate) checkpoint: Option<agora_protocol::v1::TaskCheckpoint>,
    /// ADR-0156 slice 3 (t-3704): the card's last hand-on at its holder's checkpoint, read from the hub's own `TRANSFERRED` history line,
    /// which the hub stores in the move's transaction. It is kept through later writes, as a node board keeps it.
    pub(crate) last_transfer: Option<agora_protocol::v1::TaskTransferRecord>,
    /// ADR-0169 Amendment A: the card's place in its project's shared flow, as the hub's last `TaskChanged` of it said; a node's change
    /// never sets or clears it.
    pub(crate) flow_run: Option<agora_protocol::v1::TaskFlowRun>,
    /// The work this card reviews on the shared board. Only its writer can state it.
    pub(crate) reviews: Option<String>,
}

/// ADR-0169 Amendment D (t-11088 b3c): one of a board's flows in force beside the one enabled last, as [`View::flows`] and
/// [`View::flow_use`] keep that one: its writer's last `FlowChanged` and its use.
pub(crate) type FlowBeside = (
    agora_protocol::v1::FlowChanged,
    Option<agora_protocol::v1::FlowUse>,
);

#[derive(Debug, Clone, Default, PartialEq)]
pub struct View {
    /// Shared-board tasks (ADR-0040), keyed `<project>/<task id>`.
    /// Each card is shared with the copies of this view (every window's snapshot is one, t-19270); a change makes its own card new first
    /// ([`Arc::make_mut`]), so a copy never sees it.
    pub tasks: BTreeMap<String, Arc<TaskView>>,
    pub(crate) archived_tasks: Arc<BTreeMap<String, Arc<TaskView>>>,
    /// Retired legacy keys by writer for the current source run.
    pub(crate) legacy_retirements: Arc<LegacyRetirements>,
    /// ADR-0039 Amendment D: the last process run each writer's `NodeOnline` named, for writers whose run is known.
    pub(crate) process_runs: Arc<process_runs::ProcessRuns>,
    /// Cards sharing a legacy presentation key, oldest replacement first. Most keys need no alternate row.
    pub(crate) legacy_shadowed: Arc<BTreeMap<String, Vec<TaskView>>>,
    /// Node-local rows keyed by (authenticated writer, project), then by task ID.
    pub(crate) local_boards: Arc<BTreeMap<(String, String), Arc<local_boards::LocalBoardView>>>,
    /// ADR-0155 (t-2125 slice 2b-2b): each node-local board's team keyed by (authenticated writer, folded project), as its writer
    /// stated it (`teams::apply`).
    pub(crate) teams: Arc<BTreeMap<(String, String), Arc<teams::TeamView>>>,
    pub(crate) github: Arc<BTreeMap<(String, String), agora_protocol::v1::GitHubStateReported>>,
    pub(crate) github_deliveries:
        Arc<BTreeMap<(String, String), Arc<crate::github::DeliveryHistory>>>,
    /// ADR-0125: metadata only. Completion reports stay with the board.
    pub(crate) task_reviews: BTreeMap<String, agora_protocol::v1::TaskReview>,
    pub(crate) review_projects: BTreeSet<String>,
    // Shared with subscription snapshots. Delivery events are the only writers.
    pub(crate) handoff_deliveries:
        Arc<BTreeMap<String, (u64, agora_protocol::v1::TaskHandoffDeliveryChanged)>>,
    /// Held paths, keyed `<agent>\0<path>` → expiry (ms).
    pub leases: BTreeMap<String, (String, String, u64)>,
    pub workspaces: BTreeMap<String, agora_protocol::v1::WorkspaceRegistered>,
    /// ADR-0173 (t-5974 step 2b): the latest `WorkspaceHeldChanged` of each shared folder that still holds, keyed as `workspaces`
    /// (`<node>/<workspace id>`), with when its node recorded it. An all-zero event, or a new process of that node (its clocks start
    /// again), drops it.
    pub(crate) workspace_held: BTreeMap<String, (agora_protocol::v1::WorkspaceHeldChanged, u64)>,
    pub agent_workspaces: BTreeMap<String, String>,
    pub nodes: BTreeMap<String, NodeView>,
    /// ADR-0124: positions of startup events, used to replay cleanup a stored board has yet to apply.
    pub(crate) node_starts: BTreeMap<String, u64>,
    /// checkout id → (node id, project id, path)
    pub checkouts: BTreeMap<String, (String, String, String)>,
    pub worktrees: BTreeMap<String, WorktreeView>,
    pub agents: BTreeMap<String, AgentView>,
    /// Reports about an agent its node made before that agent's `AgentStarted`, by the agent's hub-wide key, applied right after that
    /// start ([`EARLY_HELD_MS`], [`EARLY_AGENTS_PER_NODE`], [`EARLY_BYTES_PER_NODE`]). Shared, so a clone of the view under the hub lock
    /// copies one pointer; empty nearly always. Never sent to a window as it is: a window is shown them on the agent once it started.
    pub(crate) early: Arc<BTreeMap<String, Early>>,
    /// ADR-0161: raised at each change of an agent's activity line (its line set, replaced or dropped); never stored. The hub copies it
    /// to the bell the windows' loops read ([`crate::activity::Feed`]).
    pub(crate) activity_version: u64,
    /// ADR-0086 step 2: the hub record in force (the hub's last `HubRecordPublished`). The owner's full snapshot only; a member's cut
    /// never copies it.
    pub hub_record: Option<agora_protocol::v1::HubRecord>,
    /// ADR-0086 Amendment B (t-947): each machine's standby grant or withdrawal as the hub took it (its last `StandbyGrantChanged`, and
    /// that event's time), by node id: the only place a grant is kept. The owner's full snapshot only.
    pub standby_grants: BTreeMap<String, crate::standby::Kept>,
    /// ADR-0086 step 4 (t-947 4d-4): each standby machine's `StandbyFollowing` (as its number) as the hub last recorded it, and since when.
    pub standby_following: BTreeMap<String, (i32, u64)>,
    /// ADR-0174: the machines that refuse a shared project's team, by folded project id and then node id, as the hub's last
    /// `TeamStatementRefused` for each left it (a cleared one is gone). The owner's full snapshot only (`ProjectTeam.refused_by`); a
    /// member's or scoped cut never copies it.
    pub(crate) team_refusals: BTreeMap<String, BTreeMap<String, agora_protocol::v1::TeamRefusal>>,
    /// ADR-0169 (t-6005): the flow in force on each board, keyed as [`Self::teams`] (authenticated writer, folded project; the hub's
    /// shared board has no writer), as its writer's last `FlowChanged` left it: enabled, or paused with its budget spent. A stop, an
    /// expiry or a replacement of that version removes it ([`Self::flow`]). The statement and the actor go to the owner's full window
    /// only (the snapshot and [`crate::scope::redact_account`] clear them for every other window).
    pub(crate) flows: BTreeMap<(String, String), agora_protocol::v1::FlowChanged>,
    /// ADR-0176: how much of its budget each board's flow in force has used, keyed as [`Self::flows`], from its writer's latest
    /// `FlowUseChanged` for exactly that flow ([`Self::flow_use`]). An enable starts it again, and it goes with its flow. Counts only;
    /// it never makes a flow in force.
    pub(crate) flow_use: BTreeMap<(String, String), agora_protocol::v1::FlowUse>,
    /// ADR-0169 Amendment D (t-11088 b3c): each board's other flows in force, beside the one enabled last ([`Self::flows`]), oldest
    /// first, each with its use as [`Self::flow_use`] keeps the last one's. A flow added beside makes the last one go here; when the last
    /// one ends, the newest here takes its place, so [`Self::flows`] stays the flow an older window shows. Sent only to a window that
    /// asked for every flow (`Subscribe.many_flows`).
    pub(crate) flows_beside: BTreeMap<(String, String), Vec<FlowBeside>>,
    /// t-15684: by project (folded), the hub's last own event that says something of its shared board's cards or flows: a change of a card,
    /// of its fields (archived and purged too) or of a flow. A stored board names the event it was stored with, so whether a copy of
    /// it is older than the log is one comparison. For the hub alone: no window is sent it.
    pub(crate) board_changed: BTreeMap<String, u64>,
    /// t-606: the pending sign-ins, keyed `<node>/<agent>`: the node's announcement, as it said it (at most
    /// [`SIGN_INS_PER_NODE`] per node). The owner's only ([`Self::sign_ins`] is read for an owner's snapshot alone).
    pub(crate) sign_ins: BTreeMap<String, agora_protocol::v1::AgentSignInRequired>,
    pub terminals: BTreeMap<String, TerminalView>,
    /// Approvals still waiting for an answer.
    pub approvals: BTreeMap<String, ApprovalView>,
    /// #1150: producer → the local ids of its last [`RESOLVED_APPROVALS_KEPT`] decided approvals, oldest first. A request a node
    /// records after its decision (a re-announcement that copied it before the decision was taken, or a request recorded after it
    /// was queued and decided) brings no card back. Folded from the log like everything else, so a rebuilt view holds the same ids;
    /// shared, so a clone of the view under the hub lock copies one pointer.
    pub resolved_approvals: Arc<BTreeMap<String, VecDeque<String>>>,
    /// ADR-0061: node id → the devices it said it trusts (its last `NodeTrustedDevices`).
    pub trusted_devices: BTreeMap<String, Vec<String>>,
    /// ADR-0073: the position of the latest event that brought a forgotten machine back. A client that last saw an earlier position
    /// may not hold that machine's records (it joined while they were hidden), so it is given a snapshot, not a replay.
    pub remembered_at: u64,
    /// The last position at which a legacy row was adopted by its writer or retired by the hub.
    pub(crate) local_board_adopted_at: u64,
    /// History stored before the session refused cross-node records holds some (T19). The view reads them safely, but a client that
    /// was connected then may have applied one, and replaying the stored bodies would hand them to a client that did not. So a
    /// client whose position is at or before this one (the end of the log when the hub opened over such a record; 0 when there is none, which a position never is) is
    /// given a snapshot, not a replay. Stored events are never rewritten.
    pub distrusted_until: u64,
    /// ADR-0091: the newest `AgentQuotaObserved` per (machine, tool, window), a small bounded table ([`MAX_QUOTA_PER_NODE`] per
    /// machine). It carries no secret: percentage, reset time and labels only. Replayed to a window that connects later.
    pub quota: BTreeMap<(String, String, String), agora_protocol::v1::AgentQuotaObserved>,
    /// ADR-0156 slice 2 (t-2870): the newest route reading per (machine, route, attribution, kind, window), bounded per machine
    /// ([`quota_routes::MAX_ROWS_PER_NODE`]). Read by the project view only, never sent to a window as it is.
    pub(crate) quota_routes: BTreeMap<quota_routes::RowKey, agora_protocol::v1::QuotaRouteObserved>,
    /// ADR-0103: the newest mesh messages per project, for a window's snapshot. Shared, so a clone of the view under the hub lock copies
    /// one pointer; folded in by [`View::apply_at`] only (a message needs its log position).
    pub messages: Arc<MessageRings>,
    /// ADR-0115: `<producer>/<folded project id>` → the spelling that producer gave it, when that is not the folded one: an older
    /// node's current spelling (from its latest `CheckoutDiscovered` or `WorkspaceRegistered`, which also clears it once the node
    /// spells it folded), so a command about the project reaches that node in the spelling it knows ([`View::spelled_for`]); and an
    /// older hub's spellings of a shared board's project (each one its `TaskChanged` named, kept, keyed `<hub>/<folded>\0<spelling>`),
    /// so every board it stored is found ([`View::spellings_of`]). The view itself holds folded ids only.
    pub spellings: BTreeMap<String, String>,
}

type LegacyRetirements = BTreeMap<String, BTreeSet<String>>;

/// ADR-0115: the project id an event carries, if it carries one.
fn project_id_of(body: &Body) -> Option<&String> {
    match body {
        Body::CheckoutDiscovered(e) => Some(&e.project_id),
        Body::AgentStarted(e) => Some(&e.project_id),
        Body::AgentInterrupted(e) => Some(&e.project_id),
        Body::TaskChanged(e) => Some(&e.project_id),
        Body::LocalTaskBoardChanged(e) => Some(&e.project_id),
        Body::TaskDispatched(e) => Some(&e.project_id),
        Body::WorkspaceRegistered(e) => Some(&e.project_id),
        _ => None,
    }
}

/// ADR-0115: `ev` with its project id folded ([`agora_core::fold_project_id`]) when folding changes it: what an older node sends for a
/// repository on a case-insensitive host then names the project a newer node names. `None`: nothing to fold (most events, and every
/// event of a newer node), so the caller keeps the event it has. The stored event is never rewritten; this is applied as it is read.
pub fn fold_event(ev: &Event) -> Option<Event> {
    let id = project_id_of(ev.body.as_ref()?)?;
    let std::borrow::Cow::Owned(folded) = agora_core::fold_project_id(id) else {
        return None;
    };
    let mut ev = ev.clone();
    match &mut ev.body {
        Some(Body::CheckoutDiscovered(e)) => e.project_id = folded,
        Some(Body::AgentStarted(e)) => e.project_id = folded,
        Some(Body::AgentInterrupted(e)) => e.project_id = folded,
        Some(Body::TaskChanged(e)) => e.project_id = folded,
        Some(Body::LocalTaskBoardChanged(e)) => e.project_id = folded,
        Some(Body::TaskDispatched(e)) => e.project_id = folded,
        Some(Body::WorkspaceRegistered(e)) => e.project_id = folded,
        _ => return None,
    }
    Some(ev)
}

/// ADR-0103: the newest messages the hub keeps per project ring, and their most encoded bytes (whichever is smaller); past either the
/// oldest goes. A message larger than the byte cap alone is not kept. Hub constants, not policy (`docs/specs/protocol.md`).
pub const RING_MESSAGES: usize = 50;
pub const RING_BYTES: usize = 256 * 1024;
/// ADR-0103: the most encoded bytes over all rings; past it the oldest message of any ring goes.
pub const RINGS_TOTAL_BYTES: usize = 8 * 1024 * 1024;
/// ADR-0103: what one window's snapshot carries at most: the newest 50 it may see (the web's `MAX_MESSAGES`), then fewer until they
/// encode to at most 256 KiB together.
pub const WINDOW_MESSAGES: usize = 50;
pub const WINDOW_BYTES: usize = 256 * 1024;

/// t-3741: the first part of the ring key `hub/<project>` that keeps a project's `PersonMessagePosted`: the reserved hub id, which no
/// machine can take, so it never meets a `<node>/<project>` ring.
pub const PERSON_RING: &str = RESERVED_HUB_ID;

/// ADR-0192 (t-10593): the ring `hub/#all` that keeps the owner's messages to every agent (`Event.broadcast_posted`): under
/// [`PERSON_RING`], so a member's or viewer's cut never keeps it (`MessageRings::cut` keeps only person messages there), and named
/// `#all`, which no folded project id starts with.
pub const BROADCAST_RING: &str = "#all";

/// ADR-0103: one stored `MessagePosted` as the hub keeps it for snapshots.
#[derive(Debug, Clone, PartialEq)]
pub struct KeptMessage {
    /// Its log position.
    pub pos: u64,
    /// The stored event, sent as it is.
    pub event: Event,
    /// What it adds to a `Snapshot` as one `recent_messages` element (tag, length and the `PositionedEvent`).
    pub size: usize,
    /// Placed by its sender's own agent (`<producer>/<from>` is an agent the hub knows): the copy the live rule (`Scope::admit`) gives
    /// a member of the sender's project. False for a copy placed by its recipient, which only the owner gets.
    pub by_sender: bool,
    /// The sender's hub-wide key: `from` when the node already qualified it, `<producer>/<from>` otherwise. For leaving out forgotten
    /// machines and agents only, never for placing.
    pub sender: String,
}

impl KeptMessage {
    fn new(pos: u64, ev: &Event, from: &str, by_sender: bool) -> Self {
        use prost::encoding::{encoded_len_varint, key_len};
        let event = ev.encoded_len();
        let positioned = if pos == 0 {
            0
        } else {
            key_len(1) + encoded_len_varint(pos)
        } + key_len(2)
            + encoded_len_varint(event as u64)
            + event;
        Self {
            pos,
            event: ev.clone(),
            size: key_len(12) + encoded_len_varint(positioned as u64) + positioned,
            by_sender,
            sender: if from.contains('/') {
                from.to_string()
            } else {
                qualified(&ev.producer_id, from)
            },
        }
    }
}

/// ADR-0103: the newest messages of one project (or of none), oldest first.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Ring {
    pub entries: VecDeque<Arc<KeptMessage>>,
    pub bytes: usize,
}

/// ADR-0103: the hub's tail of mesh messages. A message goes to the ring of its sender's project when the sender is an agent of its
/// producer the hub knows, else to the ring of its recipient's project when that is one, else to `unplaced`, which only the owner reads.
/// The hub never resolves an already-qualified `from` to another machine's agent (T13). Copies are kept as stored; windows pair them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MessageRings {
    /// `<node>/<project>` (the key [`crate::scope::Scope`] grants) → its ring. A ring is removed when it empties.
    pub projects: BTreeMap<Arc<str>, Ring>,
    pub unplaced: Ring,
    /// Every kept message's position → its ring (`None`: `unplaced`), so the oldest over all rings is found without a scan. Keys are
    /// shared, so copying the rings (a message after a snapshot was taken) allocates no string.
    index: BTreeMap<u64, Option<Arc<str>>>,
    /// The encoded bytes over all rings.
    pub bytes: usize,
}

impl MessageRings {
    fn ring_mut(&mut self, key: Option<&Arc<str>>) -> Option<&mut Ring> {
        match key {
            Some(k) => self.projects.get_mut(k),
            None => Some(&mut self.unplaced),
        }
    }

    /// Drops the oldest message of the ring `key`; removes a project ring that empties.
    fn drop_oldest(&mut self, key: Option<&Arc<str>>) {
        let Some(ring) = self.ring_mut(key) else {
            return;
        };
        let Some(old) = ring.entries.pop_front() else {
            return;
        };
        ring.bytes -= old.size;
        let empty = ring.entries.is_empty();
        self.bytes -= old.size;
        self.index.remove(&old.pos);
        if let (Some(k), true) = (key, empty) {
            self.projects.remove(k);
        }
    }

    /// The positions of kept messages sent from a node in `hidden`.
    fn sent_from(&self, hidden: &BTreeSet<&str>) -> Vec<u64> {
        self.projects
            .values()
            .chain(std::iter::once(&self.unplaced))
            .flat_map(|ring| ring.entries.iter())
            .filter(|m| {
                hidden.contains(m.event.producer_id.as_str())
                    || split_key(&m.sender).is_some_and(|(n, _)| hidden.contains(n))
            })
            .map(|m| m.pos)
            .collect()
    }

    fn drop_positions(&mut self, drop_pos: Vec<u64>) {
        for pos in drop_pos {
            if let Some(key) = self.index.remove(&pos) {
                if let Some(ring) = self.ring_mut(key.as_ref()) {
                    if let Some(i) = ring.entries.iter().position(|m| m.pos == pos) {
                        if let Some(old) = ring.entries.remove(i) {
                            ring.bytes -= old.size;
                            self.bytes -= old.size;
                        }
                    }
                }
                if let Some(k) = key {
                    if self.projects.get(&k).is_some_and(|r| r.entries.is_empty()) {
                        self.projects.remove(&k);
                    }
                }
            }
        }
    }

    fn keep(&mut self, key: Option<String>, m: KeptMessage) {
        if m.size > RING_BYTES || self.index.contains_key(&m.pos) {
            return;
        }
        let (pos, size) = (m.pos, m.size);
        // The ring's own key when it has one, so every entry of a ring shares one string.
        let key: Option<Arc<str>> = key.map(|k| match self.projects.get_key_value(k.as_str()) {
            Some((k, _)) => Arc::clone(k),
            None => Arc::from(k),
        });
        let ring = match &key {
            Some(k) => self.projects.entry(Arc::clone(k)).or_default(),
            None => &mut self.unplaced,
        };
        ring.entries.push_back(Arc::new(m));
        ring.bytes += size;
        self.bytes += size;
        self.index.insert(pos, key.clone());
        while self
            .ring_mut(key.as_ref())
            .is_some_and(|r| r.entries.len() > RING_MESSAGES || r.bytes > RING_BYTES)
        {
            self.drop_oldest(key.as_ref());
        }
        while self.bytes > RINGS_TOTAL_BYTES {
            let Some((_, oldest)) = self.index.first_key_value() else {
                break;
            };
            let oldest = oldest.clone();
            self.drop_oldest(oldest.as_ref());
        }
    }

    /// A member's or viewer's rings: the granted projects' messages placed by their sender, the copies the live rule gives them; and
    /// of each project's person messages (t-3741), the ones `person` admits, as the live rule does.
    pub fn cut(
        &self,
        granted: impl Fn(&str) -> bool,
        person: impl Fn(&agora_protocol::v1::PersonMessagePosted) -> bool,
    ) -> Self {
        let mut out = Self::default();
        let persons = |k: &str| split_key(k).is_some_and(|(n, _)| n == PERSON_RING);
        for (k, ring) in self
            .projects
            .iter()
            .filter(|(k, _)| persons(k) || granted(k))
        {
            let entries: VecDeque<_> = ring
                .entries
                .iter()
                .filter(|m| match &m.event.body {
                    Some(Body::PersonMessagePosted(e)) if persons(k) => person(e),
                    _ => !persons(k) && m.by_sender,
                })
                .cloned()
                .collect();
            if entries.is_empty() {
                continue;
            }
            let bytes = entries.iter().map(|m| m.size).sum();
            for m in &entries {
                out.index.insert(m.pos, Some(Arc::clone(k)));
            }
            out.bytes += bytes;
            out.projects.insert(Arc::clone(k), Ring { entries, bytes });
        }
        out
    }
}

/// ADR-0091: the most windows the hub keeps per machine (a node holds to 32; this is the hub's own bound). Past it the oldest
/// observation of that machine goes.
pub const MAX_QUOTA_PER_NODE: usize = 64;
/// The longest tool or window label the hub keeps (a longer one is not a label a node would send).
const MAX_QUOTA_LABEL: usize = 64;

/// What a node may say about machines (threat model T19): `Ok(Some(id))` is the node a fact names, which must be the sender;
/// `Ok(None)` is a fact that names none; `Err(field)` is a fact only the hub writes (producer `hub`). Every body is listed, so a new
/// one has to be decided here.
pub(crate) fn named_node(body: &Body) -> Result<Option<&str>, &'static str> {
    Ok(Some(match body {
        // ADR-0070, ADR-0073, ADR-0053: presence, forgetting a machine and forgetting an agent (named by its hub-wide key, which
        // holds its node) are the hub's own facts.
        Body::NodeLink(_) => return Err("node_link"),
        // ADR-0086 step 2: the hub record is the hub's own fact (signed by the owner, kept by the hub).
        Body::HubRecordPublished(_) => return Err("hub_record_published"),
        // ADR-0086 Amendment B: a standby grant is the hub's own fact (signed by the owner, checked and kept by the hub).
        Body::StandbyGrantChanged(_) => return Err("standby_grant_changed"),
        // ADR-0086 step 4 (t-947 4d-4): how a standby machine follows is what the hub sees, never what a machine says.
        Body::StandbyFollowingChanged(_) => return Err("standby_following_changed"),
        Body::NodeCapabilitiesChanged(_) => return Err("node_capabilities_changed"),
        Body::TaskHandoffDeliveryChanged(_) => return Err("task_handoff_delivery_changed"),
        Body::TaskReviewChanged(_) => return Err("task_review_changed"),
        Body::TaskReviewEnabled(_) => return Err("task_review_enabled"),
        Body::TaskReviewDisabled(_) => return Err("task_review_disabled"),
        Body::ProjectNoticesChanged(_) => return Err("project_notices_changed"),
        Body::PersonalNoticesChanged(_) => return Err("personal_notices_changed"),
        Body::TaskPickupEligible(_) => return Err("task_pickup_eligible"),
        Body::TaskPickedUp(_) => return Err("task_picked_up"),
        Body::TaskParentLinked(_) => return Err("task_parent_linked"),
        Body::TaskAnchorChanged(_) => return Err("task_anchor_changed"),
        Body::TaskFieldsChanged(_) => return Err("task_fields_changed"),
        Body::TaskHistoryRecorded(_) => return Err("task_history_recorded"),
        // ADR-0156 slice 3: the hub's own record of a shared-board checkpoint; a node never says it.
        Body::TaskCheckpointChanged(_) => return Err("task_checkpoint_changed"),
        // t-3741: what a person wrote in a project's Team chat is the hub's own record; a node never writes it.
        Body::PersonMessagePosted(_) => return Err("person_message_posted"),
        // ADR-0192: the owner's message to every agent is the hub's own record; a node never writes it.
        Body::BroadcastPosted(_) => return Err("broadcast_posted"),
        // ADR-0174: the hub's word on a machine that refuses its team; a node never writes it.
        Body::TeamStatementRefused(_) => return Err("team_statement_refused"),
        // ADR-0155 Amendment B (t-10723): the hub's word that a give it carried for a leader waits for the owner's grant; a node never
        // writes it.
        Body::TeamGiveRefused(_) => return Err("team_give_refused"),
        // ADR-0157 Amendment B: the owner's forgetting of a machine's folder is the hub's word; a node never writes it.
        Body::KnownFolderForgotten(_) => return Err("known_folder_forgotten"),
        // ADR-0155: a team change names its board, not a machine. The session takes it only from that board's writer and, until
        // this hub keeps teams, blanks every one (seq consumed), never a refusal: a refusal would end the node's session, and the
        // unacked event would come back at every reconnect.
        Body::TeamChanged(_) => return Ok(None),
        // ADR-0156 slice 1: a reading of the producer's own machine (it has no node field). The session stores it blank on a link that
        // did not agree `usage.quota_routes.v1` (t-2154, agent-113's Q-A): refusing it here would end the node's session and stall its
        // link.
        Body::QuotaRouteObserved(_) => return Ok(None),
        // ADR-0041 Amendment C (t-3922): how the producer's own machine gates typing (it has no node field, so no machine can report
        // another). The session stores it blank on a link that did not agree `node.typing.v1`, as a route reading.
        Body::NodeTyping(_) => return Ok(None),
        Body::LegacyTaskRetired(_) => return Err("legacy_task_retired"),
        // ADR-0122: the hub's word on a shared item; a node speaks only for itself when it refuses one.
        Body::ShareItemChanged(_) => return Err("share_item_changed"),
        Body::ShareItemRefused(e) => &e.node_id,
        Body::NodeForgotten(_) => return Err("node_forgotten"),
        // ADR-0073 Amendment A (t-6196): a machine's display name is the owner's, written by the hub only.
        Body::NodeRenamed(_) => return Err("node_renamed"),
        // ADR-0032: the hub's word on a tunnel it holds; a node never writes it.
        Body::SshTunnelChanged(_) => return Err("ssh_tunnel_changed"),
        Body::AgentForgotten(_) => return Err("agent_forgotten"),
        Body::NodeOnline(e) => &e.node_id,
        // ADR-0019 Amendment A: a node's own update.
        Body::NodeUpdateProgress(e) => &e.node_id,
        Body::NodeOffline(e) => &e.node_id,
        Body::NodeResources(e) => &e.node_id,
        // ADR-0091: names its machine, so a node cannot report another machine's limits.
        Body::AgentQuotaObserved(e) => &e.node_id,
        Body::CheckoutDiscovered(e) => &e.node_id,
        Body::AgentStarted(e) => &e.node_id,
        Body::TerminalOpened(e) => &e.node_id,
        Body::WorkspaceRegistered(e) => &e.node_id,
        Body::NodeTrustedDevices(_)
        | Body::WorktreeCreated(_)
        | Body::WorktreeRemoved(_)
        | Body::GitStatusChanged(_)
        | Body::WorkspaceStatusChanged(_)
        | Body::AgentWorkspaceBound(_)
        | Body::AgentStateChanged(_)
        | Body::AgentUnreadChanged(_)
        | Body::AgentSessionReported(_)
        | Body::AgentUsageReported(_)
        | Body::AgentExited(_)
        | Body::AgentSessionOptions(_)
        // ADR-0090: stored and relayed like the options above.
        | Body::AgentSessionConfig(_)
        | Body::AgentCommands(_)
        | Body::AgentInterrupted(_)
        // ADR-0101: names an agent of the producer.
        | Body::AgentAlwaysAllowed(_)
        // ADR-0094: names an agent of the producer.
        | Body::AgentRunsInside(_)
        | Body::TerminalTitleChanged(_)
        | Body::TerminalClosed(_)
        | Body::ApprovalRequested(_)
        | Body::ApprovalResolved(_)
        | Body::MessagePosted(_)
        | Body::TaskChanged(_)
        | Body::LocalTaskBoardChanged(_)
        | Body::LeaseGranted(_)
        | Body::LeaseReleased(_)
        | Body::HandoffCreated(_)
        // ADR-0095: names an agent of the producer; `by_user` is the node's copy of what the hub wrote into the command (the hub's
        // own audit row of that command is the record of who asked).
        | Body::TaskDispatched(_)
        | Body::AgentStartRefused(_)
        | Body::PreviewSuggested(_)
        | Body::PreviewSuggestionGone(_)
        | Body::PreviewChanged(_)
        // ADR-0196: an agent of the producer's own.
        | Body::OpenUrlOffered(_)
        | Body::BrowserSeen(_)
        | Body::BrowserGone(_)
        | Body::GithubStateReported(_)
        | Body::GithubDeliveryObserved(_)
        // ADR-0142: an install on the producer's own machine; it names no other node.
        | Body::AgentInstallFinished(_)
        // ADR-0166: a self-update on the producer's own machine; it names no other node.
        | Body::AgentSelfUpdateFinished(_)
        // ADR-0171: a clone on the producer's own machine; it names no other node.
        | Body::RepoCloneFinished(_)
        // ADR-0169: a flow of the producer's own board; it names no other node.
        | Body::FlowChanged(_)
        // ADR-0176: the use of a flow of the producer's own board; it names no other node.
        | Body::FlowUseChanged(_)
        // ADR-0169 Amendment B: a flow message of the producer's own board; it names no other node.
        | Body::FlowPersonMessage(_)
        // ADR-0173: a folder on the producer's own machine; it names no other node.
        | Body::WorkspaceHeldChanged(_)
        // ADR-0175 decision 6: how mail reaches an agent of the producer's own machine; it names no other node.
        | Body::AgentReachChanged(_)
        // ADR-0197: what an agent of the producer's own machine uses, and a job it runs for one; they name no other node.
        | Body::AgentResources(_)
        | Body::JobChanged(_)
        // ADR-0210: a pause of the producer's own agents; it names no other node.
        | Body::AgentsPauseChanged(_)
        // t-13685: the producer's own readiness. t-12005: a job of its own. They name no other node.
        | Body::StandbyReadyChanged(_)
        | Body::JobResources(_)
        // t-606: a pending sign-in of the producer's own machine; it names no other node.
        | Body::AgentSignInRequired(_)
        | Body::AgentSignInEnded(_)
        | Body::FilesChanged(_) => return Ok(None),
    }))
}

/// ADR-0169 (t-6005): a flow change as a window other than the owner's full one sees it: without the statement (the owner's
/// signature, nonce and signing device) and without who changed it.
pub(crate) fn cut_flow(change: &mut agora_protocol::v1::FlowChanged) {
    change.statement = None;
    change.specialist_pins.clear();
    change.actor_person_id.clear();
    change.actor_device_id.clear();
}

/// Whether a stored event is one the session now refuses (T19): a node's record naming another node, or one only the hub writes. The
/// one rule for live ingestion and for history; `View::rebuild` and the replay barrier ask it, so they cannot drift. The hub's own
/// events (producer `hub`) are never forged: they may name any node.
pub(crate) fn is_forged(ev: &Event) -> bool {
    ev.producer_id != RESERVED_HUB_ID
        && match ev.body.as_ref().map(named_node) {
            Some(Err(_)) => true,
            Some(Ok(Some(node))) => node != ev.producer_id,
            _ => false,
        }
}

impl View {
    /// ADR-0157 Amendment B: drops `node`'s checkouts and workspaces at exactly `path`, with the checkouts' worktrees and the workspaces'
    /// held notices. Agents, boards, projects and leases stay.
    fn forget_folder(&mut self, node: &str, path: &str) {
        let checkouts: BTreeSet<String> = self
            .checkouts
            .iter()
            .filter(|(_, (n, _, p))| n == node && p == path)
            .map(|(id, _)| id.clone())
            .collect();
        self.checkouts.retain(|id, _| !checkouts.contains(id));
        self.worktrees
            .retain(|_, w| !checkouts.contains(&w.checkout_id));
        let workspaces: BTreeSet<String> = self
            .workspaces
            .iter()
            .filter(|(_, w)| w.node_id == node && w.path == path)
            .map(|(id, _)| id.clone())
            .collect();
        self.workspaces.retain(|id, _| !workspaces.contains(id));
        self.workspace_held.retain(|id, _| !workspaces.contains(id));
        // No agent keeps pointing at a workspace that is gone (the hub refuses the forget while one runs there).
        self.agent_workspaces.retain(|_, w| !workspaces.contains(w));
    }

    /// ADR-0157 Amendment B: whether a running agent works in the known folder `path` of `node` (a workspace there, or a worktree of a
    /// checkout there): such a folder evidently exists, and is not forgotten.
    pub(crate) fn folder_in_use(&self, node: &str, path: &str) -> bool {
        self.agents.iter().any(|(key, a)| {
            a.running
                && !a.forgotten
                && a.node_id == node
                && (self
                    .agent_workspaces
                    .get(key)
                    .and_then(|w| self.workspaces.get(w))
                    .is_some_and(|w| w.node_id == node && w.path == path)
                    || self
                        .worktrees
                        .get(&a.worktree_id)
                        .and_then(|w| self.checkouts.get(&w.checkout_id))
                        .is_some_and(|(n, _, p)| n == node && p == path))
        })
    }

    /// ADR-0157 Amendment B: whether the view lists `path` as a known folder of `node` (a checkout or a workspace there).
    pub(crate) fn knows_folder(&self, node: &str, path: &str) -> bool {
        self.checkouts
            .values()
            .any(|(n, _, p)| n == node && p == path)
            || self
                .workspaces
                .values()
                .any(|w| w.node_id == node && w.path == path)
    }

    /// ADR-0174: takes the hub's `TeamStatementRefused` at `at_ms`: a refusal replaces the machine's last one for the project (its
    /// `since_ms` is kept when the versions are the same, a restated refusal), a cleared one removes it.
    fn refusal(&mut self, e: &agora_protocol::v1::TeamStatementRefused, at_ms: u64) {
        let project = agora_core::fold_project_id(&e.project_id).into_owned();
        if e.cleared {
            if let Some(nodes) = self.team_refusals.get_mut(&project) {
                nodes.remove(&e.node_id);
                if nodes.is_empty() {
                    self.team_refusals.remove(&project);
                }
            }
            return;
        }
        let nodes = self.team_refusals.entry(project).or_default();
        let since_ms = nodes
            .get(&e.node_id)
            .filter(|r| (r.kept_version, r.hub_version) == (e.kept_version, e.hub_version))
            .map_or(at_ms, |r| r.since_ms);
        nodes.insert(
            e.node_id.clone(),
            agora_protocol::v1::TeamRefusal {
                node_id: e.node_id.clone(),
                kept_version: e.kept_version,
                hub_version: e.hub_version,
                since_ms,
            },
        );
    }

    /// ADR-0169 (t-6005): takes a board's `FlowChanged` from its writer `producer` (the hub for its shared board). An enabled flow is
    /// kept whole; one whose budget is spent stays, paused, keeping the statement it was enabled with (that change carries none); a
    /// stop, an expiry or a replacement removes the flow only when it names the version kept, so an older version's end never clears a
    /// newer one. A machine that handed its board to the hub writes no flow of it any more.
    fn flow(&mut self, producer: &str, change: &agora_protocol::v1::FlowChanged) {
        use agora_protocol::v1::FlowState;
        if change.project_id.is_empty() {
            return;
        }
        let writer = if producer == RESERVED_HUB_ID {
            ""
        } else {
            producer
        };
        let project = agora_core::fold_project_id(&change.project_id).into_owned();
        if !writer.is_empty() && teams::handed_over(self, writer, &project) {
            return;
        }
        let key = (writer.to_owned(), project);
        let same = |kept: &agora_protocol::v1::FlowChanged| kept.flow_sha256 == change.flow_sha256;
        match FlowState::try_from(change.state) {
            Ok(FlowState::Enabled) => {
                // ADR-0169 Amendment D (t-11088 b3c): another flow in force stays, beside the new one; the same flow enabled again
                // leaves its place there.
                let beside = self.flows_beside.entry(key.clone()).or_default();
                beside.retain(|(kept, _)| !same(kept));
                if let Some(last) = self.flows.remove(&key).filter(|kept| !same(kept)) {
                    beside.push((last, self.flow_use.get(&key).copied()));
                    // A writer keeps at most eight flows in force: an older one past that was never told ended here.
                    let over = beside.len().saturating_sub(agora_core::team::MAX_FLOWS - 1);
                    beside.drain(..over);
                }
                if beside.is_empty() {
                    self.flows_beside.remove(&key);
                }
                // ADR-0176: enabling gives a fresh budget, the same version enabled again included.
                self.flow_use.remove(&key);
                self.flows.insert(key, change.clone());
            }
            Ok(FlowState::BudgetSpent)
                if !self.flows.get(&key).is_some_and(same)
                    && self
                        .flows_beside
                        .get(&key)
                        .is_some_and(|beside| beside.iter().any(|(kept, _)| same(kept))) =>
            {
                // A flow beside the last one paused at its budget: its place and its use stay, its statement and pins as below.
                if let Some((kept, _)) = self
                    .flows_beside
                    .get_mut(&key)
                    .and_then(|beside| beside.iter_mut().find(|(kept, _)| same(kept)))
                {
                    *kept = paused_flow(kept, change);
                }
            }
            Ok(FlowState::BudgetSpent) => {
                if !self.flows.get(&key).is_some_and(same) {
                    self.flow_use.remove(&key);
                }
                let paused = match self.flows.get(&key) {
                    Some(kept) => paused_flow(kept, change),
                    None => paused_flow(&agora_protocol::v1::FlowChanged::default(), change),
                };
                self.flows.insert(key, paused);
            }
            Ok(FlowState::Stopped | FlowState::Expired | FlowState::Replaced) => {
                if self.flows.get(&key).is_some_and(same) {
                    self.flows.remove(&key);
                    self.flow_use.remove(&key);
                    // ADR-0169 Amendment D (t-11088 b3c): the newest flow beside it takes its place.
                    if let Some((next, used)) = self.flows_beside.get_mut(&key).and_then(Vec::pop) {
                        self.flows.insert(key.clone(), next);
                        if let Some(used) = used {
                            self.flow_use.insert(key.clone(), used);
                        }
                    }
                } else if let Some(beside) = self.flows_beside.get_mut(&key) {
                    beside.retain(|(kept, _)| !same(kept));
                }
                if self.flows_beside.get(&key).is_some_and(Vec::is_empty) {
                    self.flows_beside.remove(&key);
                }
            }
            Ok(FlowState::Unspecified) | Err(_) => {}
        }
    }

    /// ADR-0176: a board's writer's count of its flow's use, kept only for the flow in force on that board, named by its exact
    /// 32-byte hash; any other (no flow in force, another version, a malformed hash, no count) is dropped. A node's counts are for
    /// display only, so one never makes a flow in force.
    fn flow_use(&mut self, producer: &str, e: &agora_protocol::v1::FlowUseChanged) {
        let Some(used) = e.r#use.as_ref() else {
            return;
        };
        if e.project_id.is_empty() || e.flow_sha256.len() != 32 {
            return;
        }
        let writer = if producer == RESERVED_HUB_ID {
            ""
        } else {
            producer
        };
        let project = agora_core::fold_project_id(&e.project_id).into_owned();
        if !writer.is_empty() && teams::handed_over(self, writer, &project) {
            return;
        }
        let key = (writer.to_owned(), project);
        if self
            .flows
            .get(&key)
            .is_some_and(|kept| kept.flow_sha256 == e.flow_sha256)
        {
            self.flow_use.insert(key, *used);
        } else if let Some((_, kept_use)) = self.flows_beside.get_mut(&key).and_then(|beside| {
            beside
                .iter_mut()
                .find(|(kept, _)| kept.flow_sha256 == e.flow_sha256)
        }) {
            // ADR-0169 Amendment D (t-11088 b3c): a flow beside the last one keeps its own count.
            *kept_use = Some(*used);
        }
    }

    /// ADR-0174: the machines refusing shared project `project`'s team, by node id (the owner's alone).
    pub(crate) fn team_refused_by(&self, project: &str) -> Vec<agora_protocol::v1::TeamRefusal> {
        self.team_refusals
            .get(agora_core::fold_project_id(project).as_ref())
            .map(|nodes| nodes.values().cloned().collect())
            .unwrap_or_default()
    }

    pub(crate) fn local_board_member(&self, writer: &str, project: &str) -> bool {
        // The session binds checkout and workspace facts to their authenticated
        // producer, and project_memberships reads the producer key for agents.
        let project = agora_core::fold_project_id(project);
        self.local_boards
            .contains_key(&(writer.to_owned(), project.to_string()))
            || crate::board::project_memberships(self).any(|(node, registered)| {
                node == writer && agora_core::same_project(registered, &project)
            })
    }

    /// ADR-0155 (t-2125 slice 2b-1): the machines whose node-local board of `project` this hub has seen.
    pub(crate) fn local_board_writers(&self, project: &str) -> Vec<String> {
        let project = agora_core::fold_project_id(project);
        self.local_boards
            .keys()
            .filter(|(_, p)| p.as_str() == project.as_ref())
            .map(|(writer, _)| writer.clone())
            .collect()
    }

    /// ADR-0115: keeps the spelling `ev`'s producer gave its project, when it is not the folded one (see [`View::spellings`]).
    fn note_spelling(&mut self, ev: &Event) {
        let Some(body) = &ev.body else { return };
        let current = matches!(
            body,
            Body::CheckoutDiscovered(_) | Body::WorkspaceRegistered(_)
        ) && ev.producer_id != RESERVED_HUB_ID;
        let board = matches!(body, Body::TaskChanged(_)) && ev.producer_id == RESERVED_HUB_ID;
        if !current && !board {
            return;
        }
        let Some(id) = project_id_of(body) else {
            return;
        };
        let folded = agora_core::fold_project_id(id);
        let key = qualified(&ev.producer_id, &folded);
        if folded != id.as_str() {
            // F1821: an older hub stored a board per spelling it saw, so each of its spellings is kept (`<hub>/<folded>\0<spelling>`);
            // a node's is its latest only.
            let key = if board { format!("{key}\0{id}") } else { key };
            self.spellings.insert(key, id.clone());
        } else if current {
            self.spellings.remove(&key);
        }
    }

    /// ADR-0115: `project` as `node` spells it: the spelling it last reported for that project when an older node spelled it in
    /// another case; otherwise `project` itself.
    pub fn spelled_for<'a>(&'a self, node: &str, project: &'a str) -> &'a str {
        let folded = agora_core::fold_project_id(project);
        self.spellings
            .get(&qualified(node, &folded))
            .map_or(project, String::as_str)
    }

    /// ADR-0115: every other spelling a producer gave the (folded) `project`, in key order (by producer), for finding what was stored
    /// under an older spelling.
    pub fn spellings_of<'a>(&'a self, project: &'a str) -> impl Iterator<Item = &'a str> + 'a {
        self.spellings
            .iter()
            .filter(move |(k, _)| {
                split_key(k)
                    .is_some_and(|(_, p)| p.split_once('\0').map_or(p, |(p, _)| p) == project)
            })
            .map(|(_, raw)| raw.as_str())
    }
}

/// F2452: whether a machine's local agent id has the shape the hub keys and its stored boards assume: not empty, at most
/// [`agora_protocol::MAX_RETAINED_AGENT_ID_BYTES`], no `/` (which would split `node/agent` elsewhere) and no control character. The view still lists an agent
/// of any id a machine announces; the board takes no call from, and writes no task for, one of another shape.
pub fn plain_agent_id(id: &str) -> bool {
    !id.is_empty()
        && !id.contains('/')
        && id.len() <= agora_protocol::MAX_RETAINED_AGENT_ID_BYTES
        && !id.chars().any(char::is_control)
}

/// The hub-wide key of an entity a producer named with a local id.
pub fn qualified(producer: &str, local_id: &str) -> String {
    format!("{producer}/{local_id}")
}

/// Splits a hub-wide key into `(producer, local id)`.
pub fn split_key(key: &str) -> Option<(&str, &str)> {
    key.split_once('/')
}

impl View {
    /// ADR-0073: whether `ev` brings a forgotten machine back: its link opening (from the hub, not about a replaced connection) or its
    /// process starting.
    pub fn brings_back(&self, ev: &Event) -> bool {
        let node = match &ev.body {
            Some(Body::NodeLink(e)) if ev.producer_id == RESERVED_HUB_ID && e.up => {
                let replaced = e.reason == agora_protocol::v1::NodeLinkReason::Replaced as i32;
                match self.nodes.get(&e.node_id) {
                    Some(n) if !replaced && e.generation >= n.link_generation => e.node_id.as_str(),
                    _ => return false,
                }
            }
            // A node's start is about the node that sent it, whatever the body names.
            Some(Body::NodeOnline(_)) => ev.producer_id.as_str(),
            _ => return false,
        };
        self.nodes.get(node).is_some_and(|n| n.forgotten)
    }

    /// ADR-0073: a forgotten machine that connects again is listed again, with the agents it still runs. Agents that had closed
    /// before it was forgotten stay forgotten.
    fn remember_node(&mut self, node: &str) {
        let Some(n) = self.nodes.get_mut(node) else {
            return;
        };
        if !std::mem::take(&mut n.forgotten) {
            return;
        }
        for a in self
            .agents
            .values_mut()
            .filter(|a| a.node_id == node && a.running)
        {
            a.forgotten = false;
        }
    }

    /// ADR-0090: the last `AgentSessionConfig` and `AgentCommands` of every running agent, as the events a node sent them in (producer
    /// the node, the agent's local id), for a window that takes a snapshot: the snapshot has no field for them. Each replaces what the
    /// window has, so a window that applies one twice is no worse off. Not for forgotten machines, forgotten or ended agents.
    pub fn session_replay(&self) -> Vec<Event> {
        let shown = self.shown();
        let mut out = Vec::new();
        // ADR-0091: the plan-limit observations of the shown machines, as the nodes sent them (each replaces its window's).
        for q in shown.quota.values() {
            out.push(Event {
                producer_id: q.node_id.clone(),
                seq: 0,
                at_ms: 0,
                body: Some(Body::AgentQuotaObserved(q.clone())),
            });
        }
        for a in shown.agents.values().filter(|a| a.running && !a.forgotten) {
            let one = |body| Event {
                producer_id: a.node_id.clone(),
                seq: 0,
                at_ms: 0,
                body: Some(body),
            };
            if let Some(c) = &a.session.config {
                out.push(one(Body::AgentSessionConfig(c.clone())));
            }
            if let Some(c) = &a.session.commands {
                out.push(one(Body::AgentCommands(c.clone())));
            }
        }
        out
    }

    /// ADR-0073: the view clients are shown. A forgotten machine, and everything keyed under it (`<node>/...`: its folders, worktrees,
    /// terminals, approvals and agents), is left out. Borrowed as it is when no machine is forgotten.
    pub fn shown(&self) -> std::borrow::Cow<'_, View> {
        let hidden: BTreeSet<&str> = self
            .nodes
            .iter()
            .filter(|(_, n)| n.forgotten)
            .map(|(id, _)| id.as_str())
            .collect();
        if hidden.is_empty() {
            return std::borrow::Cow::Borrowed(self);
        }
        let mut v = self.clone();
        let keep = |key: &String| !split_key(key).is_some_and(|(node, _)| hidden.contains(node));
        v.nodes.retain(|id, _| !hidden.contains(id.as_str()));
        v.checkouts
            .retain(|k, c| keep(k) && !hidden.contains(c.0.as_str()));
        v.worktrees.retain(|k, _| keep(k));
        v.workspaces
            .retain(|k, w| keep(k) && !hidden.contains(w.node_id.as_str()));
        v.agent_workspaces.retain(|k, _| keep(k));
        v.workspace_held.retain(|k, _| keep(k));
        v.terminals.retain(|k, _| keep(k));
        v.approvals.retain(|k, _| keep(k));
        v.agents.retain(|k, _| keep(k));
        v.sign_ins.retain(|k, _| keep(k));
        Arc::make_mut(&mut v.local_boards)
            .retain(|(writer, _), _| !hidden.contains(writer.as_str()));
        v.flows
            .retain(|(writer, _), _| !hidden.contains(writer.as_str()));
        v.flow_use
            .retain(|(writer, _), _| !hidden.contains(writer.as_str()));
        v.flows_beside
            .retain(|(writer, _), _| !hidden.contains(writer.as_str()));
        v.trusted_devices
            .retain(|id, _| !hidden.contains(id.as_str()));
        v.quota
            .retain(|(node, _, _), _| !hidden.contains(node.as_str()));
        v.quota_routes
            .retain(|k, _| !hidden.contains(k.node.as_str()));
        // The rings are shared with the view; they are copied only when a forgotten node's message must go.
        let gone = v.messages.sent_from(&hidden);
        if !gone.is_empty() {
            Arc::make_mut(&mut v.messages).drop_positions(gone);
        }
        std::borrow::Cow::Owned(v)
    }

    /// #1150: whether `producer`'s approval `approval_id` was decided (one of its last [`RESOLVED_APPROVALS_KEPT`] decisions): a
    /// request for it stated now is late, and brings no card, notice or audit row.
    pub fn approval_decided(&self, producer: &str, approval_id: &str) -> bool {
        self.resolved_approvals
            .get(producer)
            .is_some_and(|ids| ids.iter().any(|id| id == approval_id))
    }

    /// [`View::apply`] for an event at log position `pos`, which also keeps a `MessagePosted` for snapshots (ADR-0103). The hub's
    /// publish and its rebuild from the log both come here, so a rebuilt view has the same tail as the live one.
    pub fn apply_at(&mut self, pos: u64, ev: &Event) {
        self.apply_positioned(pos, ev);
        match &ev.body {
            Some(Body::MessagePosted(m)) => self.keep_message(pos, ev, &m.from_agent_id, &m.to),
            // t-3741: a person's Team chat message, which only the hub records, in its project's own ring ([`PERSON_RING`]), so a
            // window opened later is shown it too; `Scope::filter_view` cuts it message by message.
            Some(Body::PersonMessagePosted(m)) if ev.producer_id == RESERVED_HUB_ID => {
                let key = qualified(PERSON_RING, &agora_core::fold_project_id(&m.project_id));
                let kept = KeptMessage::new(pos, ev, "", true);
                Arc::make_mut(&mut self.messages).keep(Some(key), kept);
            }
            // ADR-0192 (t-10593): the owner's message to every agent, which only the hub records, so the owner's window opened later
            // shows it in the Everyone room too.
            Some(Body::BroadcastPosted(_)) if ev.producer_id == RESERVED_HUB_ID => {
                let key = qualified(PERSON_RING, BROADCAST_RING);
                let kept = KeptMessage::new(pos, ev, "", true);
                Arc::make_mut(&mut self.messages).keep(Some(key), kept);
            }
            _ => {}
        }
    }

    /// ADR-0103: places one message by what its producer can vouch for, its own agents only: the sender's (`<producer>/<from>`), else
    /// the recipient's (`<producer>/<to>`), else none.
    fn keep_message(&mut self, pos: u64, ev: &Event, from: &str, to: &str) {
        let project = |agent: &str| {
            let key = qualified(&ev.producer_id, agent);
            self.agents
                .get(&key)
                .map(|a| qualified(&ev.producer_id, &a.project_id))
        };
        let (key, by_sender) = match project(from) {
            Some(p) => (Some(p), true),
            None => (project(to), false),
        };
        let m = KeptMessage::new(pos, ev, from, by_sender);
        Arc::make_mut(&mut self.messages).keep(key, m);
    }

    /// ADR-0103: the messages a window is sent with this view's snapshot: from every ring it holds (a member's cut view holds only
    /// theirs), without a sender under a forgotten machine, a producer that is a forgotten machine or a sender that is a forgotten
    /// agent; the newest [`WINDOW_MESSAGES`], then fewer until they come to at most [`WINDOW_BYTES`]; oldest first.
    pub fn recent_messages(&self) -> Vec<Arc<KeptMessage>> {
        let forgotten_node = |n: &str| self.nodes.get(n).is_some_and(|n| n.forgotten);
        let hidden = |m: &KeptMessage| {
            forgotten_node(&m.event.producer_id)
                || split_key(&m.sender).is_some_and(|(n, _)| forgotten_node(n))
                || self.agents.get(&m.sender).is_some_and(|a| a.forgotten)
        };
        let rings: Vec<&Ring> = self
            .messages
            .projects
            .values()
            .chain(std::iter::once(&self.messages.unplaced))
            .filter(|r| !r.entries.is_empty())
            .collect();
        // Newest first over all rings: each ring is in log order, so a merge from their ends.
        let mut next: Vec<usize> = rings.iter().map(|r| r.entries.len()).collect();
        let mut heads: BinaryHeap<(u64, usize)> = rings
            .iter()
            .enumerate()
            .filter_map(|(i, r)| r.entries.back().map(|m| (m.pos, i)))
            .collect();
        let (mut out, mut bytes) = (Vec::new(), 0usize);
        while let Some((_, i)) = heads.pop() {
            next[i] -= 1;
            let m = &rings[i].entries[next[i]];
            if next[i] > 0 {
                heads.push((rings[i].entries[next[i] - 1].pos, i));
            }
            if hidden(m) {
                continue;
            }
            if out.len() == WINDOW_MESSAGES || bytes + m.size > WINDOW_BYTES {
                break;
            }
            bytes += m.size;
            out.push(Arc::clone(m));
        }
        out.reverse();
        out
    }

    /// A node-local event cannot replace an authoritative shared row or an adopted Review row.
    pub(crate) fn shadows_local_task(&self, event: &Event) -> bool {
        let Some(Body::TaskChanged(task)) = &event.body else {
            return false;
        };
        if event.producer_id == RESERVED_HUB_ID {
            return false;
        }
        let project = agora_core::fold_project_id(&task.project_id);
        if !self.local_boards.is_empty()
            && self
                .local_boards
                .contains_key(&(event.producer_id.clone(), project.to_string()))
        {
            return true;
        }
        let key = format!("{project}/{}", task.task_id);
        self.archived_tasks.contains_key(&key)
            || self
                .tasks
                .get(&key)
                .is_some_and(|row| row.board_revision.is_some() && row.legacy_writer.is_none())
    }

    pub(crate) fn is_retired_legacy_event(&self, event: &Event) -> bool {
        let Some(Body::TaskChanged(task)) = &event.body else {
            return false;
        };
        self.legacy_retirements
            .get(&event.producer_id)
            .is_some_and(|rows| {
                let project = agora_core::fold_project_id(&task.project_id);
                rows.contains(&format!("{project}/{}", task.task_id))
            })
    }

    fn retire_legacy_task(&mut self, retirement: &agora_protocol::v1::LegacyTaskRetired, pos: u64) {
        let project = agora_core::fold_project_id(&retirement.project_id);
        let key = format!("{project}/{}", retirement.source_task_id);
        let source = &retirement.source_node_id;
        let is_source = |row: &TaskView| row.legacy_writer.as_ref() == Some(source);
        let shown = self.tasks.get(&key).filter(|row| is_source(row));
        let hidden = self
            .legacy_shadowed
            .get(&key)
            .and_then(|rows| rows.iter().find(|row| is_source(row)));
        // The reply can overtake the original node event. Fence the source even if its card is absent or Done.
        Arc::make_mut(&mut self.legacy_retirements)
            .entry(source.clone())
            .or_default()
            .insert(key.clone());
        self.local_board_adopted_at = self.local_board_adopted_at.max(pos);
        if shown
            .map(Arc::as_ref)
            .or(hidden)
            .is_some_and(|row| row.done)
        {
            return;
        }
        let removes_shown = shown.is_some();
        let mut replacement = None;
        if self.legacy_shadowed.contains_key(&key) {
            let shadowed = Arc::make_mut(&mut self.legacy_shadowed);
            if let Some(rows) = shadowed.get_mut(&key) {
                rows.retain(|row| !is_source(row));
                if removes_shown {
                    // A legacy row adopted by its node's Review board is already represented there.
                    while let Some(row) = rows.pop() {
                        if row.legacy_writer.as_ref().is_none_or(|writer| {
                            !self
                                .local_boards
                                .contains_key(&(writer.clone(), row.project_id.clone()))
                        }) {
                            replacement = Some(row);
                            break;
                        }
                    }
                }
                if rows.is_empty() {
                    shadowed.remove(&key);
                }
            }
        }
        if removes_shown {
            match replacement {
                Some(row) => {
                    self.tasks.insert(key.clone(), Arc::new(row));
                }
                None => {
                    self.tasks.remove(&key);
                }
            }
        }
    }

    fn record_task_row(&mut self, key: String, row: TaskView) {
        let writer = row.legacy_writer.clone();
        if let Some(previous) = self
            .tasks
            .insert(key.clone(), Arc::new(row))
            .filter(|previous| previous.legacy_writer != writer)
        {
            let history = Arc::make_mut(&mut self.legacy_shadowed)
                .entry(key)
                .or_default();
            history.retain(|previous| previous.legacy_writer != writer);
            history.push(Arc::unwrap_or_clone(previous));
        }
    }

    pub fn apply(&mut self, ev: &Event) {
        self.apply_positioned(0, ev);
    }

    /// A report about `agent`, which its node has not started yet: held for that start ([`View::early`]), unless the hub made it or
    /// the id is one no start can have.
    fn hold_early_if(&mut self, agent: &str, ev: &Event) {
        if ev.producer_id != RESERVED_HUB_ID && plain_agent_id(agent) {
            self.hold_early(qualified(&ev.producer_id, agent), ev);
        }
    }

    /// Holds `ev`, a report about the agent `key` its node has not started yet ([`View::early`]), in place of the one of its kind
    /// held before. Its node's agents held past [`EARLY_HELD_MS`] by this report's time go first; then the node's oldest, until it
    /// holds at most [`EARLY_AGENTS_PER_NODE`] agents and [`EARLY_BYTES_PER_NODE`] bytes (this one too, should it alone be over).
    fn hold_early(&mut self, key: String, ev: &Event) {
        let Some(kind) = ev.body.as_ref().map(std::mem::discriminant) else {
            return;
        };
        let early = Arc::make_mut(&mut self.early);
        let held = early.entry(key).or_insert_with(|| Early {
            first_seq: ev.seq,
            ..Early::default()
        });
        held.events
            .retain(|e| e.body.as_ref().map(std::mem::discriminant) != Some(kind));
        held.events.push(ev.clone());
        held.bytes = held.events.iter().map(Message::encoded_len).sum();
        held.last_at_ms = ev.at_ms;
        // A node's keys are one run of the map: `<node>/` sorts before any longer node id that starts the same way.
        let prefix = qualified(&ev.producer_id, "");
        let stale = |e: &Early| e.last_at_ms.saturating_add(EARLY_HELD_MS) < ev.at_ms;
        let mine = || {
            early
                .range(prefix.clone()..)
                .take_while(|(k, _)| k.starts_with(&prefix))
        };
        let (agents, bytes, any_stale) = mine().fold((0, 0, false), |(n, b, s), (_, e)| {
            (n + 1, b + e.bytes, s || stale(e))
        });
        if !any_stale && agents <= EARLY_AGENTS_PER_NODE && bytes <= EARLY_BYTES_PER_NODE {
            return;
        }
        // Past the bounds: the stale ones go, then the oldest, until the node is within them again.
        let mut kept: Vec<(u64, String, usize)> = Vec::new();
        let mut gone: Vec<String> = Vec::new();
        for (k, e) in mine() {
            if stale(e) {
                gone.push(k.clone());
            } else {
                kept.push((e.first_seq, k.clone(), e.bytes));
            }
        }
        kept.sort_unstable();
        let (mut agents, mut bytes) = (kept.len(), kept.iter().map(|k| k.2).sum::<usize>());
        for (_, k, b) in kept {
            if agents <= EARLY_AGENTS_PER_NODE && bytes <= EARLY_BYTES_PER_NODE {
                break;
            }
            agents -= 1;
            bytes -= b;
            gone.push(k);
        }
        for k in gone {
            early.remove(&k);
        }
    }

    /// Right after the start of the agent `key` (at its node's time `started_at_ms`): the reports its node made before it, in their
    /// order, as if they came now, unless they are older than [`EARLY_HELD_MS`].
    fn apply_early(&mut self, pos: u64, key: &str, started_at_ms: u64) {
        if !self.early.contains_key(key) {
            return;
        }
        let Some(held) = Arc::make_mut(&mut self.early).remove(key) else {
            return;
        };
        if held.last_at_ms.saturating_add(EARLY_HELD_MS) < started_at_ms {
            return;
        }
        for ev in &held.events {
            self.apply_positioned(pos, ev);
        }
    }

    /// Keeps `seq` as the hub's last event about the board it changes ([`View::board_changed`]).
    fn note_board_changed(&mut self, seq: u64, body: &Body) {
        let project = match body {
            Body::TaskChanged(e) => &e.project_id,
            Body::TaskFieldsChanged(e) => &e.project_id,
            Body::FlowChanged(e) => &e.project_id,
            _ => return,
        };
        let project = agora_core::fold_project_id(project);
        match self.board_changed.get_mut(project.as_ref()) {
            Some(last) => *last = seq,
            None => {
                self.board_changed.insert(project.into_owned(), seq);
            }
        }
    }

    fn apply_positioned(&mut self, pos: u64, ev: &Event) {
        if self.is_retired_legacy_event(ev) {
            // A reconnect from before this suppressed event needs a snapshot even after the source run ends.
            self.local_board_adopted_at = self.local_board_adopted_at.max(pos);
            return;
        }
        if self.shadows_local_task(ev) {
            return;
        }
        // ADR-0115: an older node's project id for a repository on a case-insensitive host is read folded, and its spelling kept.
        self.note_spelling(ev);
        let folded = fold_event(ev);
        let ev = folded.as_ref().unwrap_or(ev);
        let producer = ev.producer_id.as_str();
        let q = |id: &str| qualified(&ev.producer_id, id);
        let Some(body) = &ev.body else { return };
        if producer == RESERVED_HUB_ID {
            self.note_board_changed(ev.seq, body);
        }
        // Any event from a producer proves its node is there.
        if let Some(n) = self.nodes.get_mut(&ev.producer_id) {
            n.last_event_ms = n.last_event_ms.max(ev.at_ms);
        }
        match body {
            Body::NodeTrustedDevices(e) => {
                self.trusted_devices
                    .insert(producer.to_string(), e.device_ids.clone());
            }
            Body::WorkspaceStatusChanged(e) => {
                if let Some(w) = self.workspaces.get_mut(&q(&e.workspace_id)) {
                    w.files_changed = e.files_changed;
                }
            }
            Body::WorkspaceRegistered(e) => {
                let mut w = e.clone();
                w.workspace_id = q(&e.workspace_id);
                w.node_id = producer.to_string();
                self.workspaces.insert(w.workspace_id.clone(), w);
            }
            Body::AgentWorkspaceBound(e) => {
                self.agent_workspaces
                    .insert(q(&e.agent_id), q(&e.workspace_id));
            }

            // The node id is the connection's, never the body's: a node speaks for itself only (T19), and a history stored before
            // the session refused such events is read the same way.
            Body::NodeOnline(e) => {
                self.node_starts.insert(producer.to_string(), pos);
                // ADR-0039 Amendment D: a resync repeats `NodeOnline` for the process already running (ADR-0055), so only a proven new
                // process (a valid run ID after a different known one) ends the writer's retirements; an unknown run keeps them.
                let new_process = process_runs::note_start(
                    Arc::make_mut(&mut self.process_runs),
                    producer,
                    &e.process_run_id,
                );
                if new_process && self.legacy_retirements.contains_key(producer) {
                    // This authenticated startup comes after the old run's events in the producer's stream.
                    Arc::make_mut(&mut self.legacy_retirements).remove(producer);
                }
                // t-606: a node's pending sign-ins live in its process only; a start forgets them.
                let prefix = format!("{producer}/");
                self.sign_ins.retain(|k, _| !k.starts_with(&prefix));
                // ADR-0173 (t-5974): a new process of the node starts every folder's clocks again, so what it said before is gone.
                if new_process {
                    self.workspace_held.retain(|k, _| !k.starts_with(&prefix));
                }
                if self.github.keys().any(|(node, _)| node == producer) {
                    Arc::make_mut(&mut self.github).retain(|(node, _), _| node != producer);
                }
                // A node announces itself when its process starts, never when only the link to the hub comes back. A resync
                // announcement (ADR-0054) leads with it only when the hub missed that start (ADR-0055).
                let mut retained = BTreeMap::new();
                for entry in e.retained_agent_runs.iter().take(agora_protocol::MAX_RETAINED_AGENT_RUNS) {
                    let id = entry.agent_id.as_str();
                    // Its own rule, as ingest takes it; the board's is the wider [`plain_agent_id`] (F2452).
                    if id.is_empty() || id.contains('/') || id.len() > agora_protocol::MAX_RETAINED_AGENT_ID_BYTES {
                        continue;
                    }
                    let run: Option<[u8; 16]> = entry.run_id.as_slice().try_into().ok();
                    // Ambiguous evidence cannot establish continuity, even if one duplicate happens to match.
                    retained.entry(id).and_modify(|r| *r = None).or_insert(run);
                }
                let mut activity_version = self.activity_version;
                for (id, a) in self.agents.iter_mut().filter(|(_, a)| {
                    a.node_id == producer && (a.running || a.awaiting_restart_start)
                }) {
                    a.awaiting_restart_start = split_key(id).is_some_and(|(_, local)| {
                        retained.get(local).and_then(|r| *r).is_some_and(|run| a.run_id == Some(run))
                    });
                    if !a.awaiting_restart_start {
                        a.run_since = pos;
                    }
                    a.running = false;
                    a.set_state(AgentState::Done, ev.at_ms);
                    // ADR-0101: an always answer lives in the agent's process.
                    a.always_allowed.clear();
                    // ADR-0094: the node looks again at what runs inside a terminal it took up.
                    a.runs_inside.clear();
                    // ADR-0147 Amendment A: as at the agent's end; the node tells the count again for an agent it takes up.
                    a.unread_messages = 0;
                    a.unread_since_ms = 0;
                    a.unread_keys.clear();
                    a.unread_wake_reason = 0;
                    a.unread_wake_outcome = 0;
                    a.unread_wake_turn = 0;
                    a.unread_box = 0;
                    a.mesh_reach.clear();
                    a.mesh_reach_reason.clear();
                    a.resources = None;
                    a.browsers.clear();
                    // ADR-0161: an agent the node does not take up has no line any more. One it takes up keeps its line: the end of
                    // the old link already dropped what that link set, and this start can come after the new link sent the line
                    // again (read after a gap), which the node sends once per link.
                    if !a.awaiting_restart_start {
                        a.drop_activity(&mut activity_version);
                    }
                }
                self.activity_version = activity_version;
                // t-6402: a stopped agent's `resume` too: the node says it again for each agent still dormant after this start.
                for a in self.agents.values_mut().filter(|a| a.node_id == producer && !a.running) {
                    a.mesh_reach.clear();
                    a.mesh_reach_reason.clear();
                }
                let prefix = format!("{producer}/");
                self.approvals.retain(|k, _| !k.starts_with(&prefix));
                self.terminals.retain(|k, _| !k.starts_with(&prefix));
                self.remember_node(producer);
                let n = self
                    .nodes
                    .entry(producer.to_string())
                    .or_insert_with(|| NodeView::unknown(true));
                n.hostname = e.hostname.clone();
                // ADR-0197: the runner reannounces its own recovered queue after NodeOnline.
                n.jobs.clear();
                // ADR-0210: and its pauses; one that a restarted node has forgotten is not said again.
                n.pauses.clear();
                n.os = e.os.clone();
                n.build = e.build.clone();
                n.binary = e.binary.clone();
                // What a node says of itself is a word or nothing: a target is a plain word, a channel `stable` or `preview`.
                let plain = |s: &str| {
                    s.len() <= 64
                        && s.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
                };
                n.release_target = if plain(&e.release_target) {
                    e.release_target.clone()
                } else {
                    String::new()
                };
                n.update_channel = if matches!(e.update_channel.as_str(), "stable" | "preview") {
                    e.update_channel.clone()
                } else {
                    String::new()
                };
                n.update_auto = if matches!(e.update_auto.as_str(), "off" | "stable" | "preview") {
                    e.update_auto.clone()
                } else {
                    String::new()
                };
                n.update_auto_off =
                    if matches!(e.update_auto_off.as_str(), "channel" | "supervisor" | "unreadable") {
                        e.update_auto_off.clone()
                    } else {
                        String::new()
                    };
                // ADR-0157 Amendment A: replaced at each start (a resync's too), never otherwise.
                n.missing_projects = agora_protocol::missing_projects_kept(&e.missing_projects);
                // ADR-0151 Amendment A (t-6046): the same, and only a step the pattern keeps.
                n.root_step = agora_protocol::root_step_kept(&e.root_step_build, &e.root_step_command);
                // ADR-0151 (t-10724): the same, as kept.
                n.agent_namespaces =
                    agora_protocol::agent_namespaces_kept(&e.agent_namespaces, &e.agent_namespaces_fix);
                // t-10728, ADR-0083 Amendment B: the same, so a machine back on an older version is not known again.
                n.confinement = agora_protocol::machine_confinement_kept(
                    &e.confinement_sockets,
                    &e.confinement_offline,
                );
                n.online = true;
                n.last_event_ms = n.last_event_ms.max(ev.at_ms);
            }
            Body::NodeOffline(e) => {
                // The hub writes this for a node whose connection ended (for older clients, ADR-0070): then the body names that
                // node. From a node it is about the node itself, whatever the body says.
                let node = if producer == RESERVED_HUB_ID {
                    e.node_id.as_str()
                } else {
                    producer
                };
                if let Some(n) = self.nodes.get_mut(node) {
                    n.online = false;
                }
            }
            // ADR-0070: the hub's record of a node's connection. Only the hub writes it; one that claims to come from a node is
            // ignored (the session refuses it too). It never touches the node's agents: a link that goes down and up is not a
            // process start.
            Body::NodeLink(e) if producer == RESERVED_HUB_ID => {
                let n = match self.nodes.get_mut(&e.node_id) {
                    Some(n) => n,
                    // A link that opens before the node's first `NodeOnline` arrives: the node is known from here on.
                    None if e.up => self
                        .nodes
                        .entry(e.node_id.clone())
                        .or_insert_with(|| NodeView::unknown(true)),
                    None => return,
                };
                n.last_event_ms = n.last_event_ms.max(e.last_heard_ms);
                // About a connection older than the latest one that opened: stale. A replaced connection's end never makes the
                // node offline either, since the newer connection is up.
                let stale = e.generation < n.link_generation
                    || e.reason == agora_protocol::v1::NodeLinkReason::Replaced as i32;
                if !stale {
                    // The count survives a disconnect. The old link cannot explain it now.
                    for a in self.agents.values_mut().filter(|a| a.node_id == e.node_id) {
                        a.unread_wake_reason = 0;
                    a.unread_wake_outcome = 0;
                    a.unread_wake_turn = 0;
                    a.unread_box = 0;
                    }
                    n.online = e.up;
                    if e.up {
                        n.link_generation = e.generation;
                    }
                    // ADR-0132: a new link knows nothing yet, and the current link's end leaves nothing known.
                    n.capabilities = None;
                    // ADR-0041 Amendment C (t-3922, agora-ac): nor how it gates typing, until the node says it again on this link (a
                    // node that says it restates it on each new link). Its end keeps the last report, shown as last known.
                    if e.up {
                        n.typing = None;
                        n.standby_ready = None;
                        n.ssh_tunnel = None;
                    }
                }
                if e.up && !stale {
                    self.remember_node(&e.node_id);
                }
            }
            Body::NodeLink(_) => {}
            // ADR-0132: the published capabilities of the node's current link only (an older link's word changes nothing).
            Body::NodeCapabilitiesChanged(e) if producer == RESERVED_HUB_ID => {
                if let Some(n) = self.nodes.get_mut(&e.node_id) {
                    if n.online && e.generation == n.link_generation {
                        n.capabilities = e
                            .capabilities
                            .as_ref()
                            .map(|c| (e.generation, published_capabilities(&c.names)));
                    }
                }
            }
            Body::NodeCapabilitiesChanged(_) => {}
            // ADR-0073: written by the hub only, for a machine that is offline.
            Body::NodeForgotten(e) if producer == RESERVED_HUB_ID => {
                if self.github_deliveries.keys().any(|(node, _)| *node == e.node_id) {
                    Arc::make_mut(&mut self.github_deliveries).retain(|(node, _), _| *node != e.node_id);
                }
                if let Some(n) = self.nodes.get_mut(&e.node_id) {
                    n.forgotten = true;
                    n.jobs.clear();
                    n.pauses.clear();
                    // ADR-0073 Amendment A: a machine forgotten and back again has no name until it is given one again.
                    n.display_name.clear();
                }
                for a in self.agents.values_mut().filter(|a| a.node_id == e.node_id) {
                    a.forgotten = true;
                    a.carried_since = None;
                }
                // #1150: its decisions are not remembered for it (a bounded aid against late requests, not history).
                if self.resolved_approvals.contains_key(&e.node_id) {
                    Arc::make_mut(&mut self.resolved_approvals).remove(&e.node_id);
                }
                // Nor are the reports it made before its agents' starts.
                let prefix = qualified(&e.node_id, "");
                if self.early.keys().any(|k| k.starts_with(&prefix)) {
                    Arc::make_mut(&mut self.early).retain(|k, _| !k.starts_with(&prefix));
                }
            }
            Body::NodeForgotten(_) => {}
            // ADR-0073 Amendment A (t-6196): the owner's name for a machine, written by the hub only (`named_node`).
            Body::NodeRenamed(e) if producer == RESERVED_HUB_ID => {
                if let Some(n) = self.nodes.get_mut(&e.node_id) {
                    n.display_name = e.display_name.clone();
                }
            }
            Body::NodeRenamed(_) => {}
            Body::NodeResources(e) => {
                // A node's numbers are its own: the connection's identity decides, never the id in the body (T19).
                if let Some(n) = self.nodes.get_mut(producer) {
                    n.agents_running = e.agents_running;
                    n.terminals_open = e.terminals_open;
                    n.memory_used_bytes = e.memory_used_bytes;
                    // ADR-0136: an older node (or a report without them) leaves the machine's last figures as they were.
                    if e.cpu_count > 0 || e.memory_total_bytes > 0 || !e.disks.is_empty() {
                        n.machine = MachineView {
                            cpu_count: e.cpu_count,
                            cpu_busy_permille: e.cpu_busy_permille.min(1000),
                            memory_total_bytes: e.memory_total_bytes,
                            memory_available_bytes: e.memory_available_bytes.min(e.memory_total_bytes),
                            disks: e.disks.iter().take(MAX_DISKS).cloned().collect(),
                            workspaces_bytes: e.workspaces_bytes,
                            at_ms: ev.at_ms,
                        };
                    }
                }
            }
            Body::CheckoutDiscovered(e) => {
                // The checkout is on the node that said so, whatever the body names (T19).
                self.checkouts.insert(
                    q(&e.checkout_id),
                    (producer.to_string(), e.project_id.clone(), e.path.clone()),
                );
            }
            Body::WorktreeCreated(e) => {
                self.worktrees.insert(
                    q(&e.worktree_id),
                    WorktreeView {
                        checkout_id: q(&e.checkout_id),
                        path: e.path.clone(),
                        branch: e.branch.clone(),
                        files_changed: 0,
                        insertions: 0,
                        deletions: 0,
                        head_commit: String::new(),
                    },
                );
            }
            Body::WorktreeRemoved(e) => {
                self.worktrees.remove(&q(&e.worktree_id));
            }
            Body::GitStatusChanged(e) => {
                if let Some(w) = self.worktrees.get_mut(&q(&e.worktree_id)) {
                    w.files_changed = e.files_changed;
                    w.insertions = e.insertions;
                    w.deletions = e.deletions;
                    w.head_commit = e.head_commit.clone();
                }
            }
            // F2452 (t-2866): ingest keeps such a start blank; one stored before that is not shown either.
            Body::AgentStarted(e) if !plain_agent_id(&e.agent_id) => {}
            Body::AgentStarted(e) => {
                if self.agents.get(&q(&e.agent_id)).is_some_and(|a| a.project_id != e.project_id) {
                    if let Some(n) = self.nodes.get_mut(producer) {n.jobs.retain(|j| j.agent_id != e.agent_id);}
                }
                if !e.worktree_id.is_empty() {
                    self.agent_workspaces.remove(&q(&e.agent_id));
                }
                // ADR-0104 (#930): the node re-states a process it announced before under this id (taken up from the holder after
                // its restart, or in a resync). What the hub summed for it stays: tokens, model, context level and its own cost. Only
                // for that node's own agent (the key is qualified by the producer); a new start, a resume, a restart after a crash and
                // every `AgentStarted` of an older node start again from 0. The rest starts again as for any start (the node
                // re-states options, config, commands and always answers).
                let (input_tokens, output_tokens, model, session) = match self
                    .agents
                    .get_mut(&q(&e.agent_id))
                    .filter(|a| e.same_process && a.node_id == producer)
                {
                    Some(a) => (
                        a.input_tokens,
                        a.output_tokens,
                        std::mem::take(&mut a.model),
                        SessionView {
                            context_tokens: a.session.context_tokens,
                            context_window: a.session.context_window,
                            cost_micros: a.session.cost_micros,
                            currency: std::mem::take(&mut a.session.currency),
                            ..SessionView::default()
                        },
                    ),
                    None => (0, 0, String::new(), SessionView::default()),
                };
                let run_id = e.run_id.as_slice().try_into().ok().or_else(|| {
                    if !e.same_process || !e.run_id.is_empty() {
                        return None;
                    }
                    self.agents.get(&q(&e.agent_id))
                        .filter(|a| a.node_id == producer && a.project_id == e.project_id && a.running)
                        .and_then(|a| a.run_id)
                });
                let continuing = self.agents.get(&q(&e.agent_id)).filter(|a| {
                    run_id.is_some() && a.run_id == run_id && a.project_id == e.project_id
                });
                // ADR-0210: a paused agent's next run on its own node goes on with what the paused one held.
                let after_pause = self
                    .agents
                    .get(&q(&e.agent_id))
                    .filter(|a| a.node_id == producer && a.project_id == e.project_id)
                    .filter(|a| a.paused.is_some() && !a.forgotten);
                let run_since = continuing.or(after_pause).map_or(pos, |a| a.run_since);
                // t-6322 (step 2b-2b): the same run said again keeps what it carries; a new run of an agent the view held dormant on
                // this same node (it was resumed for mail) carries the claims of its runs since it first went dormant; any other run
                // carries nothing.
                let carried_since = match (continuing, self.agents.get(&q(&e.agent_id))) {
                    (Some(a), _) => a.carried_since,
                    _ if after_pause.is_some() => after_pause.and_then(|a| a.carried_since),
                    (None, Some(a)) if a.node_id == producer && a.dormant() => {
                        Some(a.carried_since.unwrap_or(a.run_since))
                    }
                    _ => None,
                };
                // The same run said again starts at idle like any start; an idle one keeps its time, and any other state keeps it for
                // the node's next report of that state.
                let (state_since_ms, resumed) = match continuing.map(|a| (a.state, a.state_since_ms)) {
                    Some((AgentState::Idle, since)) => (since, None),
                    Some(before) => (ev.at_ms, Some(before)),
                    None => (ev.at_ms, None),
                };
                // ADR-0161: a start drops the line its agent had, and the windows are told (a new version) only when there was one;
                // the same run said again (a node's restart that kept it, a resume) keeps its line as it was.
                let kept_activity = continuing.map(|a| (a.activity.clone(), a.activity_version));
                let (activity, activity_version) = match (kept_activity, self.agents.get(&q(&e.agent_id))) {
                    (Some(kept), _) => kept,
                    (None, Some(a)) if a.activity.is_some() => {
                        self.activity_version += 1;
                        (None, self.activity_version)
                    }
                    (None, Some(a)) => (None, a.activity_version),
                    (None, None) => (None, 0),
                };
                self.agents.insert(
                    q(&e.agent_id),
                    AgentView {
                        run_id,
                        started_seq: ev.seq,
                        run_since,
                        awaiting_restart_start: false,
                        // The agent runs on the node that started it: the connection decides, not the body (T19).
                        node_id: producer.to_string(),
                        project_id: e.project_id.clone(),
                        worktree_id: q(&e.worktree_id),
                        kind: e.kind.clone(),
                        state: AgentState::Idle,
                        reported: false,
                        session_id: None,
                        running: true,
                        exit_code: None,
                        input_tokens,
                        output_tokens,
                        model,
                        forgotten: false,
                        session,
                        parent_agent_id: if e.parent_agent_id.is_empty() {
                            String::new()
                        } else {
                            q(&e.parent_agent_id)
                        },
                        parent_node_id: e.parent_node_id.clone(),
                        parent_node_agent_id: e.parent_node_agent_id.clone(),
                        paused: None,
                        interrupted: None,
                        launch_options: e.launch_options.clone(),
                        launch_settings: e
                            .launch_settings
                            .iter()
                            .take(8)
                            .map(|s| (s.id.clone(), s.value.clone()))
                            .collect(),
                        skips_permissions: e.skips_permissions,
                        resume_permission_reason: e.resume_permission_reason.clone().filter(|reason| {
                            !e.skips_permissions && matches!(
                                reason.as_str(),
                                "policy_forbids" | "restore_disabled" | "option_unavailable"
                            )
                        }),
                        confinement: confinement_word(&e.confinement),
                        confinement_on_restart: confinement_word(&e.confinement_on_restart),
                        kept: kept_word(e.kept),
                        restart: None,
                        account_id: account_word(&e.account_id),
                        always_allowed: Vec::new(),
                        runs_inside: String::new(),
                        // An item whose code is not a plain reason word is left out rather than shown as given.
                        shared_items: e
                            .shared_items
                            .iter()
                            .filter(|i| not_given_code_ok(&i.not_given_code))
                            .take(MAX_SHARED_ITEMS)
                            .map(|i| {
                                (
                                    i.name.clone(),
                                    i.item_hash.clone(),
                                    i.not_given_code.clone(),
                                )
                            })
                            .collect(),
                        unread_messages: 0,
                        unread_since_ms: 0,
                        unread_keys: Vec::new(),
                        unread_wake_reason: 0,
                        unread_wake_outcome: 0,
                        unread_wake_turn: 0,
                        unread_box: 0,
                        mesh_reach: String::new(),
                        mesh_reach_reason: String::new(),
                        resources: None,
                        browsers: Vec::new(),
                        carried_since,
                        first_run: e.first_run_id.as_slice().try_into().ok(),
                        state_since_ms,
                        resumed,
                        activity,
                        activity_version,
                    },
                );
                // Its reports its node made before this start, as if they came now.
                self.apply_early(pos, &q(&e.agent_id), ev.at_ms);
            }
            // ADR-0060: kept with the closed agents ("finished"), with what Resume or Start again needs. An agent the hub never saw
            // (its store was reset) is listed from the event alone.
            Body::AgentInterrupted(e) => {
                let said = InterruptedView {
                    resumable: e.resumable,
                    at_ms: e.interrupted_at_ms,
                    folder: e.folder.clone(),
                    still_running: e.still_running,
                    not_brought_back: e.not_brought_back.clone(),
                    not_brought_back_code: e.not_brought_back_code.clone(),
                };
                // ADR-0205: the same stop said again, with why it was not brought back, changes what it says of the stop alone. A refusal that comes
                // after a run has started since stops nothing.
                if let Some(a) = self.agents.get_mut(&q(&e.agent_id)) {
                    let stopped = !a.running && !a.awaiting_restart_start;
                    match &mut a.interrupted {
                        Some(i) if stopped && i.at_ms == said.at_ms => {
                            *i = said;
                            a.kept = kept_word(e.kept);
                            return;
                        }
                        None if a.running && e.not_brought_back == "refused" => return,
                        _ => {}
                    }
                }
                let a = self
                    .agents
                    .entry(q(&e.agent_id))
                    .or_insert_with(|| AgentView {
                        run_id: None,
                        started_seq: 0,
                        run_since: pos,
                        awaiting_restart_start: false,
                        node_id: producer.to_string(),
                        project_id: e.project_id.clone(),
                        worktree_id: q(""),
                        kind: e.kind.clone(),
                        state: AgentState::Done,
                        reported: false,
                        session_id: None,
                        running: false,
                        exit_code: None,
                        input_tokens: 0,
                        output_tokens: 0,
                        model: String::new(),
                        forgotten: false,
                        session: SessionView::default(),
                        parent_agent_id: if e.parent_agent_id.is_empty() {
                            String::new()
                        } else {
                            q(&e.parent_agent_id)
                        },
                        parent_node_id: e.parent_node_id.clone(),
                        parent_node_agent_id: e.parent_node_agent_id.clone(),
                        paused: None,
                        interrupted: None,
                        launch_options: Vec::new(),
                        skips_permissions: false,
                        resume_permission_reason: None,
                        launch_settings: Vec::new(),
                        confinement: String::new(),
                        confinement_on_restart: String::new(),
                        kept: 0,
                        restart: None,
                        account_id: String::new(),
                        always_allowed: Vec::new(),
                        runs_inside: String::new(),
                        shared_items: Vec::new(),
                        unread_messages: 0,
                        unread_since_ms: 0,
                        unread_keys: Vec::new(),
                        unread_wake_reason: 0,
                        unread_wake_outcome: 0,
                        unread_wake_turn: 0,
                        unread_box: 0,
                        mesh_reach: String::new(),
                        mesh_reach_reason: String::new(),
                        resources: None,
                        browsers: Vec::new(),
                        carried_since: None,
                        first_run: None,
                        state_since_ms: ev.at_ms,
                        resumed: None,
                        activity: None,
                        activity_version: 0,
                    });
                a.running = false;
                a.awaiting_restart_start = false;
                a.run_since = pos;
                a.always_allowed.clear();
                a.runs_inside.clear();
                a.unread_messages = 0;
                a.unread_since_ms = 0;
                a.unread_keys.clear();
                    a.unread_wake_reason = 0;
                    a.unread_wake_outcome = 0;
                    a.unread_wake_turn = 0;
                    a.unread_box = 0;
                a.mesh_reach.clear();
                a.mesh_reach_reason.clear();
                a.resources = None;
                a.browsers.clear();
                a.drop_activity(&mut self.activity_version);
                a.session.config = None;
                a.session.commands = None;
                a.set_state(AgentState::Done, ev.at_ms);
                a.restart = None;
                a.interrupted = Some(said);
                a.kept = kept_word(e.kept);
                a.paused = None;
            }
            Body::AgentSessionOptions(e) => {
                if let Some(a) = self.agents.get_mut(&q(&e.agent_id)) {
                    a.session.options = Some(e.clone());
                } else {
                    // An agent its node has not started yet: held for that start.
                    self.hold_early_if(&e.agent_id, ev);
                }
            }
            Body::AgentStateChanged(e) => {
                if let Some(a) = self.agents.get_mut(&q(&e.agent_id)) {
                    let state = AgentState::try_from(e.state).unwrap_or(AgentState::Unspecified);
                    match a.resumed.take() {
                        // The node reports back the state its run had before it was said again: the time it had stays.
                        Some((before, since)) if before == state => {
                            a.state = state;
                            a.state_since_ms = since;
                        }
                        _ => a.set_state(state, ev.at_ms),
                    }
                    a.reported = e.reported;
                } else {
                    // An agent its node has not started yet: held for that start.
                    self.hold_early_if(&e.agent_id, ev);
                }
            }
            // ADR-0147 Amendment A: a running agent's unread count from its own node (the key is qualified by the producer). An
            // agent that does not run keeps none: its end cleared it, and a late event changes nothing.
            Body::AgentUnreadChanged(e) => {
                if let Some(a) = self
                    .agents
                    .get_mut(&q(&e.agent_id))
                    .filter(|a| a.running)
                {
                    a.unread_messages = e.count;
                    a.unread_since_ms = if e.count == 0 { 0 } else { e.oldest_at_ms };
                    // ADR-0147 Amendment B: bounded again, whatever the store holds (a row from before the hub kept keys).
                    a.unread_keys = agora_protocol::unread_keys_kept(e.count, &e.keys);
                    a.unread_wake_outcome = if e.count > 0 { e.wake_outcome() as i32 } else { 0 };
                    a.unread_wake_turn = if e.count > 0 { e.wake_turn() as i32 } else { 0 };
                    a.unread_wake_reason = if e.count > 0 { e.wake_reason() as i32 } else { 0 };
                    a.unread_box = if e.count > 0 { e.r#box() as i32 } else { 0 };
                }
            }
            Body::AgentSessionReported(e) => {
                if let Some(a) = self.agents.get_mut(&q(&e.agent_id)) {
                    a.session_id = Some(e.session_id.clone());
                } else {
                    // An agent its node has not started yet: held for that start.
                    self.hold_early_if(&e.agent_id, ev);
                }
            }
            Body::AgentUsageReported(e) => {
                if let Some(a) = self.agents.get_mut(&q(&e.agent_id)) {
                    a.input_tokens = a.input_tokens.saturating_add(e.input_tokens);
                    a.output_tokens = a.output_tokens.saturating_add(e.output_tokens);
                    // ADR-0123 Amendment A: only a report that counted tokens names the model, so a placeholder line of no use
                    // (Claude Code writes "<synthetic>" with no tokens for an API error) never stands for the model it runs on. A
                    // fully cached turn still counts: the file reader adds cached prompt tokens to the input (`cache_read`,
                    // `cache_write`).
                    if !e.model.is_empty() && (e.input_tokens > 0 || e.output_tokens > 0) {
                        a.model.clone_from(&e.model);
                    }
                    let s = &mut a.session;
                    if e.context_tokens > 0 || e.context_window > 0 {
                        s.context_tokens = e.context_tokens;
                        s.context_window = e.context_window;
                    }
                    if let Some(c) = e.cost_micros.filter(|_| !e.currency.is_empty()) {
                        if s.currency != e.currency {
                            s.currency.clone_from(&e.currency);
                            s.cost_micros = None;
                        }
                        s.cost_micros = Some(s.cost_micros.unwrap_or(0).saturating_add(c));
                    }
                }
            }
            // ADR-0053: the id is the hub-wide key (the hub made this event); history and usage stay. Written by the hub only: one that
            // claims to come from a node is ignored (the session refuses it too), as `NodeForgotten` is.
            Body::AgentForgotten(e) if producer == RESERVED_HUB_ID => {
                if let Some((node, local))=split_key(&e.agent_id) {
                    if let Some(n)=self.nodes.get_mut(node) {n.jobs.retain(|j| j.agent_id != local);}
                }
                if let Some(a) = self.agents.get_mut(&e.agent_id) {
                    a.forgotten = true;
                    a.carried_since = None;
                    a.session.config = None;
                    a.session.commands = None;
                }
                if self.early.contains_key(&e.agent_id) {
                    Arc::make_mut(&mut self.early).remove(&e.agent_id);
                }
            }
            Body::AgentForgotten(_) => {}
            // ADR-0090: the last report of each is kept per agent (replaced, bounded) and replayed to a window that connects later.
            // ADR-0091: the newest observation per (machine, tool, window); bounded per machine, the oldest goes first.
            Body::AgentQuotaObserved(e) => {
                let fits = e.node_id == producer
                    && !e.tool.is_empty()
                    && !e.window.is_empty()
                    && e.tool.len() <= MAX_QUOTA_LABEL
                    && e.window.len() <= MAX_QUOTA_LABEL;
                // The receiving session already cut a time ahead of the hub's clock; this is the second, deterministic bound for
                // history: never more than the event's own time plus a little skew (when it has one).
                let mut e = e.clone();
                if ev.at_ms > 0 {
                    e.observed_at_ms = e
                        .observed_at_ms
                        .min(ev.at_ms.saturating_add(crate::session::QUOTA_SKEW_MS));
                }
                let key = (e.node_id.clone(), e.tool.clone(), e.window.clone());
                if fits
                    && self
                        .quota
                        .get(&key)
                        .is_none_or(|old| e.observed_at_ms >= old.observed_at_ms)
                {
                    let node = e.node_id.clone();
                    self.quota.insert(key, e);
                    // Keys sort by machine first, so one machine's windows are a slice, not a scan of every machine's.
                    let lo = (node.clone(), String::new(), String::new());
                    let mine = self
                        .quota
                        .range(lo..)
                        .take_while(|(k, _)| k.0 == node)
                        .map(|(k, v)| (v.observed_at_ms, k.clone()))
                        .collect::<Vec<_>>();
                    if mine.len() > MAX_QUOTA_PER_NODE {
                        if let Some((_, oldest)) = mine.into_iter().min() {
                            self.quota.remove(&oldest);
                        }
                    }
                }
            }
            // ADR-0156 slice 2 (t-2870): a route reading of the producer's own machine, newest per route and window.
            Body::QuotaRouteObserved(e) => {
                quota_routes::apply(&mut self.quota_routes, producer, ev.at_ms, e);
            }
            Body::AgentSessionConfig(e) => {
                if let Some(a) = self.agents.get_mut(&q(&e.agent_id)) {
                    let fits = e.options.len() <= MAX_CONFIG_OPTIONS
                        && e.options.iter().all(|o| o.choices.len() <= MAX_CONFIG_CHOICES)
                        && e.encoded_len() <= MAX_CONFIG_BYTES;
                    a.session.config = fits.then(|| e.clone());
                } else {
                    // An agent its node has not started yet: held for that start.
                    self.hold_early_if(&e.agent_id, ev);
                }
            }
            Body::AgentCommands(e) => {
                if let Some(a) = self.agents.get_mut(&q(&e.agent_id)) {
                    let fits = e.commands.len() <= MAX_COMMANDS && e.encoded_len() <= MAX_CONFIG_BYTES;
                    // A name that repeats (ignoring a leading "/" and case) is one command: the first wins, so a window never gets two
                    // rows that would act as one.
                    a.session.commands = fits.then(|| {
                        let mut seen = BTreeSet::new();
                        let mut kept = e.clone();
                        kept.commands.retain(|c| {
                            let n = c.name.trim_start_matches('/').to_lowercase();
                            !n.is_empty() && seen.insert(n)
                        });
                        kept
                    });
                } else {
                    // An agent its node has not started yet: held for that start.
                    self.hold_early_if(&e.agent_id, ev);
                }
            }
            Body::AgentExited(e) => {
                if let Some(a) = self.agents.get_mut(&q(&e.agent_id)) {
                    a.session.config = None;
                    a.session.commands = None;
                    a.running = false;
                    a.exit_code = Some(e.exit_code);
                    a.restart = e.restartable.then_some(e.resumable);
                    a.paused = pauses::PausedView::of(e, a.paused.take(), ev.at_ms);
                    a.awaiting_restart_start = false;
                    // ADR-0210: a pause ends nothing the agent holds.
                    if a.paused.is_none() {
                        a.run_since = pos;
                        // t-6322: a stop someone asked for (the node's `STOPPED_ON_REQUEST`, `i32::MIN`) ends any carry.
                        if e.exit_code == i32::MIN {
                            a.carried_since = None;
                        }
                    }
                    a.set_state(AgentState::Done, ev.at_ms);
                    a.always_allowed.clear();
                    a.runs_inside.clear();
                    a.unread_messages = 0;
                    a.unread_since_ms = 0;
                    a.unread_keys.clear();
                    a.unread_wake_reason = 0;
                    a.unread_wake_outcome = 0;
                    a.unread_wake_turn = 0;
                    a.unread_box = 0;
                    a.mesh_reach.clear();
                    a.mesh_reach_reason.clear();
                    a.resources = None;
                    a.browsers.clear();
                    a.drop_activity(&mut self.activity_version);
                }
            }
            // ADR-0094: what a running plain terminal runs inside now (the node sends it for its `shell` agents only). A kind that is
            // not a plain kind id is not kept.
            Body::AgentRunsInside(e) => {
                if let Some(a) = self
                    .agents
                    .get_mut(&q(&e.agent_id))
                    .filter(|a| a.running)
                {
                    if e.kind.is_empty() {
                        a.runs_inside.clear();
                    } else if runs_inside_kind(&e.kind) {
                        a.runs_inside = e.kind.clone();
                    }
                }
            }
            // ADR-0101: an agent that runs holds one more "always" answer (a repeat of one it holds, as a resync says it again, changes
            // nothing).
            Body::AgentAlwaysAllowed(e) => {
                if let Some(a) = self
                    .agents
                    .get_mut(&q(&e.agent_id))
                    .filter(|a| a.running)
                {
                    if !a.always_allowed.iter().any(|(id, _)| *id == e.approval_id) {
                        if a.always_allowed.len() == MAX_ALWAYS_ALLOWED {
                            a.always_allowed.remove(0);
                        }
                        a.always_allowed
                            .push((e.approval_id.clone(), e.action.clone()));
                    }
                }
            }
            Body::TerminalOpened(e) => {
                self.terminals.insert(
                    q(&e.terminal_id),
                    TerminalView {
                        node_id: producer.to_string(),
                        agent_id: q(&e.agent_id),
                        title: String::new(),
                    },
                );
            }
            Body::TerminalTitleChanged(e) => {
                if let Some(t) = self.terminals.get_mut(&q(&e.terminal_id)) {
                    t.title = e.title.clone();
                }
            }
            Body::TerminalClosed(e) => {
                self.terminals.remove(&q(&e.terminal_id));
            }
            Body::ApprovalRequested(e) if self.approval_decided(producer, &e.approval_id) => {}
            Body::ApprovalRequested(e) => {
                self.approvals.insert(
                    q(&e.approval_id),
                    ApprovalView {
                        agent_id: q(&e.agent_id),
                        action: e.action.clone(),
                        detail: e.detail.clone(),
                        expires_at_ms: e.expires_at_ms,
                        requested_at_ms: ev.at_ms,
                        scopes: e.scopes.clone(),
                        always_label: e.always_label.clone(),
                        always_option_id: e.always_option_id.clone(),
                        signed_detail: e.signed_detail,
                    },
                );
            }
            Body::ApprovalResolved(e) => {
                self.approvals.remove(&q(&e.approval_id));
                let known = self.approval_decided(producer, &e.approval_id);
                // A decision the node says again (an announcement restates recent ones) is kept once, where it first came.
                if !known {
                    let ids = Arc::make_mut(&mut self.resolved_approvals)
                        .entry(producer.to_string())
                        .or_default();
                    if ids.len() == RESOLVED_APPROVALS_KEPT {
                        ids.pop_front();
                    }
                    ids.push_back(e.approval_id.clone());
                }
            }
            // Mesh and file events are not part of this view (the mesh broker and clients consume them).
            Body::TaskHandoffDeliveryChanged(status) if producer == RESERVED_HUB_ID => {
                let rows = Arc::make_mut(&mut self.handoff_deliveries);
                rows.insert(status.delivery_id.clone(), (ev.seq, status.clone()));
                if crate::handoff::is_settled(status) {
                    let settled = || rows.values().filter(|(_, status)| crate::handoff::is_settled(status));
                    if settled().nth(crate::handoff::MAX_SETTLED).is_some() {
                        let oldest = settled()
                            .min_by_key(|(seq, _)| *seq)
                            .map(|(_, status)| status.delivery_id.clone());
                        if let Some(id) = oldest {
                            rows.remove(&id);
                        }
                    }
                }
            }
            Body::TaskHandoffDeliveryChanged(_) => {}
            // ADR-0122: nothing kept in the view yet (the hub's store keeps the items; build step 2).
            Body::ShareItemChanged(_) | Body::ShareItemRefused(_) => {}
            Body::TaskReviewEnabled(e) if producer == RESERVED_HUB_ID => {
                self.review_projects.insert(e.project_id.clone());
            }
            // ADR-0125 Amendment C: the owner turned the shared board's Review off.
            Body::TaskReviewDisabled(e) if producer == RESERVED_HUB_ID => {
                self.review_projects.remove(&e.project_id);
            }
            Body::TaskReviewChanged(e) if producer == RESERVED_HUB_ID => {
                let key = format!("{}/{}", e.project_id, e.task_id);
                if let Some(review) = &e.review {
                    self.task_reviews.insert(key, review.clone());
                }
            }
            Body::TaskReviewEnabled(_) | Body::TaskReviewDisabled(_) | Body::TaskReviewChanged(_) => {}
            // ADR-0130: a hint for windows to read the notices again; the view keeps nothing of it.
            Body::ProjectNoticesChanged(_) | Body::PersonalNoticesChanged(_) => {}
            Body::GithubStateReported(report) if producer != RESERVED_HUB_ID => {
                self.remember_github(producer, report);
            }
            Body::GithubStateReported(_) => {}
            Body::GithubDeliveryObserved(receipt) if producer != RESERVED_HUB_ID => {
                self.remember_github_delivery(producer, receipt, pos);
            }
            Body::GithubDeliveryObserved(_) => {}
            // ADR-0041 Amendment C (t-3922): the newest report of the producer's own machine, kept while it is offline; one that says
            // nothing (`UNSPECIFIED`) leaves a known mode as it is.
            Body::NodeTyping(e)
                if producer != RESERVED_HUB_ID
                    && e.mode != agora_protocol::v1::NodeTypingMode::Unspecified as i32 =>
            {
                if let Some(n) = self.nodes.get_mut(producer) {
                    n.typing = Some(typing_kept(e));
                }
            }
            Body::NodeTyping(_) => {}
            Body::TaskParentLinked(e) if producer == RESERVED_HUB_ID => {
                if let Some(child) = self.tasks.get_mut(&format!("{}/{}", e.project_id, e.task_id)).map(Arc::make_mut) {
                    child.parent_task_id = Some(e.parent_task_id.clone());
                }
            }
            Body::TaskParentLinked(_) => {}
            Body::TaskAnchorChanged(e) if producer == RESERVED_HUB_ID => {
                if let Some(task) = self.tasks.get_mut(&format!("{}/{}", e.project_id, e.task_id)).map(Arc::make_mut) {
                    task.anchor.clone_from(&e.anchor);
                }
            }
            Body::TaskAnchorChanged(_) => {}
            // ADR-0156 slice 3 (t-3704): the hub's `TRANSFERRED` line is the card's last hand-on: the owner's (`server::task_transfer::start`)
            // or, from t-3205 S11b, a leader's under the owner's grant (`leader:<node>/<agent>` in its text, the owner it acted for as its
            // person). The line comes after the move's `TaskChanged` in one transaction: the row is then held by the line's assignee, and
            // its claim revision is the move's. A leader's give (S7c) writes no such line.
            Body::TaskHistoryRecorded(e) if producer == RESERVED_HUB_ID => {
                if let Some(entry) = e.entry.as_ref().filter(|entry| {
                    entry.kind == agora_protocol::v1::TaskHistoryKind::Transferred as i32
                }) {
                    if let Some(task) = self.tasks.get_mut(&format!("{}/{}", e.project_id, e.task_id)).map(Arc::make_mut) {
                        if !task.done
                            && !task.owner.is_empty()
                            && task.owner == entry.assignee_agent_id
                            && !entry.actor_agent_id.is_empty()
                            && entry.actor_agent_id != entry.assignee_agent_id
                        {
                            // t-3205 S11b (agora-ac's Q2): a leader's move names the leader in the line's text (read strictly) and the
                            // owner it acted for as its person; any other line is the owner's own.
                            let (by, for_owner) = match crate::hub::task_transfer::leader_of_line(
                                &entry.text,
                            ) {
                                Some(_) if !entry.actor_user_id.is_empty() => {
                                    (entry.text.clone(), entry.actor_user_id.clone())
                                }
                                _ => ("owner".to_owned(), String::new()),
                            };
                            task.last_transfer = Some(agora_protocol::v1::TaskTransferRecord {
                                by,
                                for_owner,
                                from_agent_id: entry.actor_agent_id.clone(),
                                to_agent_id: entry.assignee_agent_id.clone(),
                                at_ms: entry.at_ms,
                                claim_revision: task.board_revision.unwrap_or_default(),
                            });
                        }
                    }
                }
            }
            Body::TaskHistoryRecorded(_) => {}
            // ADR-0156 slice 3 (t-3205 S8): the hub's record of the holder's checkpoint, kept with the task only while it is pinned to
            // the claim as it stands; one written under an earlier claim is not kept.
            Body::TaskCheckpointChanged(e) if producer == RESERVED_HUB_ID => {
                if let Some(task) = self.tasks.get_mut(&format!("{}/{}", e.project_id, e.task_id)).map(Arc::make_mut) {
                    task.checkpoint = e
                        .checkpoint
                        .clone()
                        .filter(|c| task.board_revision == Some(c.claim_revision) && !task.owner.is_empty() && !task.done);
                }
            }
            Body::TaskCheckpointChanged(_) => {}
            // t-3741 (schema step): nothing is kept from a person's Team chat message in the view until the hub step.
            Body::PersonMessagePosted(_) => {}
            // ADR-0192 (schema step): nothing is kept from the owner's message to every agent in the view until the hub step.
            Body::BroadcastPosted(_) => {}
            // ADR-0155 Amendment B (t-10723): a notice for the owner's open windows; the view keeps nothing of it.
            Body::TeamGiveRefused(_) => {}
            // ADR-0197 step 3 (t-11275): what a running agent of the producer's own machine uses, kept as [`resources_kept`] allows;
            // a stopped agent or another machine's takes none.
            Body::AgentResources(e) => {
                if let Some(a) = self
                    .agents
                    .get_mut(&q(&e.agent_id))
                    .filter(|a| a.node_id == producer && a.running)
                {
                    if let Some(kept) = resources_kept(e) {
                        a.resources = Some(kept);
                    }
                }
            }
            // t-11594: the browsers in a running agent's tree. A fifth is not kept: the node shows at most four.
            Body::BrowserSeen(e) => {
                let agent = self.agents.get_mut(&q(&e.agent_id));
                let agent = agent.filter(|a| a.node_id == producer && a.running);
                if let (Some(a), Some(mut kept)) = (agent, browser_kept(e)) {
                    kept.agent_id = q(&e.agent_id);
                    let known = a.browsers.iter().position(|b| b.browser_id == kept.browser_id);
                    if let Some(i) = known {
                        a.browsers[i] = kept;
                    } else if a.browsers.len() < AGENT_BROWSERS {
                        a.browsers.push(kept);
                    }
                }
            }
            Body::BrowserGone(e) => {
                let agent = self.agents.get_mut(&q(&e.agent_id));
                if let Some(a) = agent.filter(|a| a.node_id == producer) {
                    a.browsers.retain(|b| b.browser_id != e.browser_id);
                }
            }
            Body::JobChanged(j) => self.job_changed(producer,j),
            Body::JobResources(r) => self.job_used(producer, r),
            Body::AgentsPauseChanged(p) => self.pause_changed(producer, p),
            // The schema step of 2026-12-25: nothing is kept of these until each one's hub step.
            // t-13685: the newest report of the producer's own machine; one that says nothing clears it (no standby any more).
            Body::StandbyReadyChanged(e) if producer != RESERVED_HUB_ID => {
                if let Some(n) = self.nodes.get_mut(producer) {
                    n.standby_ready = standby_ready_kept(e);
                }
            }
            // ADR-0032: the hub's own word only.
            Body::SshTunnelChanged(e) if producer == RESERVED_HUB_ID => {
                if let Some(n) = self.nodes.get_mut(&e.node_id) {
                    n.ssh_tunnel = Some(e).filter(|e| !e.reason.is_empty()).cloned();
                }
            }
            Body::StandbyReadyChanged(_) | Body::SshTunnelChanged(_) => {}
            // ADR-0157 Amendment B: the owner forgot a machine's folder: its checkouts at exactly that path (their worktrees with them)
            // and its workspaces there go, until the machine announces the folder again. Only the hub's word counts.
            Body::KnownFolderForgotten(e) if producer == RESERVED_HUB_ID => self.forget_folder(&e.node_id, &e.path),
            Body::KnownFolderForgotten(_) => {}
            Body::TaskFieldsChanged(e) if producer == RESERVED_HUB_ID => {
                let key = format!("{}/{}", e.project_id, e.task_id);
                if e.purged {
                    Arc::make_mut(&mut self.archived_tasks).remove(&key);
                    self.task_reviews.remove(&key);
                } else if let Some(fields) = &e.fields {
                    if fields.archived {
                        if let Some(mut row) = self.tasks.remove(&key) {
                            Arc::make_mut(&mut row).fields = Some(fields.clone());
                            Arc::make_mut(&mut self.archived_tasks).insert(key, row);
                        }
                    } else if let Some(row) = self.tasks.get_mut(&key).map(Arc::make_mut) {
                        row.fields = Some(fields.clone());
                        if self.archived_tasks.contains_key(&key) {
                            Arc::make_mut(&mut self.archived_tasks).remove(&key);
                        }
                    }
                }
            }
            Body::TaskFieldsChanged(_) => {}
            Body::LocalTaskBoardChanged(change) => local_boards::apply(self, producer, change, pos),
            // ADR-0155 (t-2125 slice 2b-2b): the session keeps a node's statement whole only from a link that agreed `team.v1`.
            Body::TeamChanged(change) => teams::apply(self, producer, change),
            // ADR-0142: the outcome of an install; the view keeps nothing of it yet (t-397 step 2).
            Body::AgentInstallFinished(_) => {}
            // ADR-0166: the outcome of a self-update; the view keeps nothing of it yet (t-5518 hub step).
            Body::AgentSelfUpdateFinished(_) => {}
            // ADR-0171: the outcome of a clone; the view keeps nothing of it (the window that asked follows it).
            Body::RepoCloneFinished(_) => {}
            // ADR-0169 (t-6005): the flow in force on the producer's own board (the hub's for its shared board).
            Body::FlowChanged(change) => self.flow(producer, change),
            // ADR-0176: the flow in force's use, for `FlowInForce.use`.
            Body::FlowUseChanged(e) => self.flow_use(producer, e),
            // ADR-0169 Amendment B (t-6526): read by the hub's notices (its hub step), not kept in the view.
            Body::FlowPersonMessage(_) => {}
            // ADR-0173 (t-5974 step 2b): the latest per folder, while it holds.
            Body::WorkspaceHeldChanged(e) => {
                let key = q(&e.workspace_id);
                if e.held_paths == 0 && e.ahead_commits == 0 {
                    self.workspace_held.remove(&key);
                } else {
                    let mut kept = e.clone();
                    kept.workspace_id = key.clone();
                    self.workspace_held.insert(key, (kept, ev.at_ms));
                }
            }
            // ADR-0175 decision 6 (t-6332 slice C): the last of a running agent of the producer, for `AgentSnapshot.mesh_reach`;
            // (t-6402) and `resume` for a stopped one after its `AgentExited` (a dormant agent mail may resume), which any other word
            // clears, as its next `AgentStarted`, a `NodeOnline` of its node and its forgetting do.
            Body::AgentReachChanged(e) => {
                let word =
                    |w: &str| w.len() <= 32 && w.bytes().all(|b| b.is_ascii_lowercase() || b == b'_');
                let valid = !e.reach.is_empty() && word(&e.reach) && word(&e.reason);
                if let Some(a) = self
                    .agents
                    .get_mut(&q(&e.agent_id))
                    .filter(|a| a.node_id == producer)
                {
                    let keep = if a.running {
                        valid
                    } else {
                        // Stopped by its own end (not one its node has yet to take up again), and only the one word.
                        a.exit_code.is_some()
                            && !a.awaiting_restart_start
                            && valid
                            && e.reach == RESUME_WORD
                            && e.reason.is_empty()
                    };
                    if keep {
                        a.mesh_reach.clone_from(&e.reach);
                        a.mesh_reach_reason.clone_from(&e.reason);
                    } else {
                        a.mesh_reach.clear();
                        a.mesh_reach_reason.clear();
                    }
                }
            }
            // ADR-0174: a machine refusing the hub's shared team, or no longer; only the hub writes it (`named_node`).
            Body::TeamStatementRefused(e) => {
                if producer == RESERVED_HUB_ID && !e.node_id.is_empty() && !e.project_id.is_empty() {
                    self.refusal(e, ev.at_ms);
                }
            }
            // t-606: the view keeps the pending sign-ins from the hub step on; nothing yet.
            // t-606: a pending sign-in of the producer's machine, as it announced it; ended by its outcome or the node's next start.
            // ADR-0019 Amendment A (t-601): the view keeps nothing of an update's progress yet (hub delivery step).
            Body::NodeUpdateProgress(_) => {}
            // ADR-0086 step 2: the record in force; only the hub writes it (`named_node`).
            Body::HubRecordPublished(e) => {
                if producer == crate::ca::RESERVED_HUB_ID {
                    self.hub_record = e.record.clone();
                }
            }
            // ADR-0086 step 4 (t-947 4d-4): how a standby machine follows, and since when; only the hub writes it (`named_node`).
            Body::StandbyFollowingChanged(e) => {
                if producer == crate::ca::RESERVED_HUB_ID && !e.node_id.is_empty() {
                    self.standby_following
                        .insert(e.node_id.clone(), (e.state, ev.at_ms));
                }
            }
            // ADR-0086 Amendment B: the machine's grant as the hub took it; only the hub writes it (`named_node`).
            Body::StandbyGrantChanged(e) => {
                if let Some(g) = e.grant.as_ref().filter(|_| producer == crate::ca::RESERVED_HUB_ID) {
                    self.standby_grants.insert(
                        g.node_id.clone(),
                        crate::standby::Kept { grant: g.clone(), taken_at_ms: ev.at_ms },
                    );
                }
            }
            Body::AgentSignInRequired(e) => {
                let id = e.agent_id.as_str();
                if !id.is_empty() && !id.contains('/') && id.len() <= 64 && e.methods.len() <= 8 {
                    let key = q(id);
                    let prefix = format!("{producer}/");
                    let others = self
                        .sign_ins
                        .keys()
                        .filter(|k| k.starts_with(&prefix) && **k != key)
                        .count();
                    if others < SIGN_INS_PER_NODE {
                        self.sign_ins.insert(key, e.clone());
                    }
                }
            }
            Body::AgentSignInEnded(e) => {
                self.sign_ins.remove(&q(&e.agent_id));
            }
            // ADR-0131: the hub's word only.
            Body::TaskPickupEligible(e) if producer == RESERVED_HUB_ID => {
                if let Some(task) = self.tasks.get_mut(&format!("{}/{}", e.project_id, e.task_id)).map(Arc::make_mut) {
                    task.pickup_eligible = e.eligible;
                }
            }
            Body::TaskPickedUp(e) if producer == RESERVED_HUB_ID => {
                if let Some(task) = self.tasks.get_mut(&format!("{}/{}", e.project_id, e.task_id)).map(Arc::make_mut) {
                    task.picked_up = Some(e.clone());
                }
            }
            Body::TaskPickupEligible(_) | Body::TaskPickedUp(_) => {}
            Body::LegacyTaskRetired(retirement) => {
                if producer == RESERVED_HUB_ID {
                    self.retire_legacy_task(retirement, pos);
                }
            }
            Body::TaskChanged(t) => {
                // The hub's own events (the shared board) already carry `<node>/<agent>`; a node's carry its local ids.
                let owner = match (
                    t.claimed_by_agent_id.is_empty(),
                    producer == RESERVED_HUB_ID,
                ) {
                    (true, _) => String::new(),
                    (false, true) => t.claimed_by_agent_id.clone(),
                    (false, false) => qualified(producer, &t.claimed_by_agent_id),
                };
                let key = format!("{}/{}", t.project_id, t.task_id);
                // ADR-0169 Amendment A: the hub's restatement of a card in its shared flow (every field the card's own change would
                // carry, its run otherwise) moves the run only: not the claim revision a checkpoint, a transfer or a handoff is held to.
                if producer == RESERVED_HUB_ID {
                    if let Some(row) = self
                        .tasks
                        .get_mut(&key)
                        .map(Arc::make_mut)
                        .filter(|row| row.legacy_writer.is_none() && restates(t, row))
                    {
                        row.flow_run = t.flow_run.clone();
                        return;
                    }
                }
                let before = self.tasks.get(&key).or_else(|| self.archived_tasks.get(&key));
                let board_revision = if producer == RESERVED_HUB_ID {
                    Some(ev.seq)
                } else {
                    self.tasks.get(&key).and_then(|task| task.board_revision)
                };
                let assignment_revision = if producer != RESERVED_HUB_ID || owner.is_empty() {
                    None
                } else if before.is_some_and(|task| task.owner == owner && (!task.done || t.done)) {
                    before.and_then(|task| task.assignment_revision)
                } else if !t.done {
                    Some(ev.seq)
                } else {
                    None
                };
                let anchor = before.and_then(|task| {
                    let assigned = producer == RESERVED_HUB_ID && !owner.is_empty() && !t.done && task.owner != owner;
                    if assigned { None } else { task.anchor.clone() }
                });
                self.record_task_row(
                    key.clone(),
                    TaskView {
                        legacy_writer: (producer != RESERVED_HUB_ID).then(|| producer.to_owned()),
                        board_revision,
                        assignment_revision,
                        board_position: if producer == RESERVED_HUB_ID { pos } else {
                            self.tasks.get(&key).map_or(0, |task| task.board_position)
                        },
                        project_id: t.project_id.clone(),
                        title: t.title.clone(),
                        owner,
                        done: t.done,
                        parent_task_id: self.tasks.get(&key).and_then(|task| task.parent_task_id.clone()),
                        fields: before.and_then(|task| task.fields.clone()),
                        anchor,
                        pickup_eligible: before.is_some_and(|task| task.pickup_eligible),
                        picked_up: before.and_then(|task| task.picked_up.clone()),
                        owner_hidden: false,
                        // A checkpoint is pinned to the claim revision it was written at; this write moves the revision.
                        checkpoint: None,
                        // The last hand-on stays through later writes (t-3704).
                        last_transfer: before.and_then(|task| task.last_transfer.clone()),
                        reviews: if producer == RESERVED_HUB_ID {
                            t.reviews.clone()
                        } else {
                            before.and_then(|task| task.reviews.clone())
                        },
                        // ADR-0169 Amendment A: the hub states the card's run with each change of it, its absence meaning none.
                        flow_run: if producer == RESERVED_HUB_ID {
                            t.flow_run.clone()
                        } else {
                            before.and_then(|task| task.flow_run.clone())
                        },
                    },
                );
            }
            Body::LeaseGranted(l) => {
                let agent = if producer == RESERVED_HUB_ID {
                    l.agent_id.clone()
                } else {
                    qualified(producer, &l.agent_id)
                };
                self.leases.insert(
                    format!("{agent}\0{}", fold_path(&l.path)),
                    (agent, l.path.clone(), l.expires_at_ms),
                );
            }
            Body::LeaseReleased(l) => {
                let agent = if producer == RESERVED_HUB_ID {
                    l.agent_id.clone()
                } else {
                    qualified(producer, &l.agent_id)
                };
                self.leases.remove(&format!("{agent}\0{}", fold_path(&l.path)));
            }
            // ADR-0057: a refused start changes no view; it is in the store and the audit trail. ADR-0103: a message is kept by
            // `apply_at`, which knows its log position.
            Body::MessagePosted(_)
            | Body::HandoffCreated(_)
            // ADR-0095: the audit record changes no view; the task's move is its `TaskChanged`.
            | Body::TaskDispatched(_)
            | Body::FilesChanged(_)
            // ADR-0088: the preview events change no view yet (schema only).
            | Body::PreviewSuggested(_)
            | Body::PreviewSuggestionGone(_)
            | Body::PreviewChanged(_)
            // ADR-0196: an offer changes no view of the hub's (schema step).
            | Body::OpenUrlOffered(_)
            | Body::AgentStartRefused(_) => {}
        }
    }

    /// Rebuild from the whole log. Returns the view and the last position folded in, so a caller can continue
    /// from there with [`EventStore::events_after`].
    pub fn rebuild(store: &impl EventStore) -> Result<(Self, u64), StoreError> {
        Self::rebuild_observing(store, |_| {})
    }

    pub(crate) fn rebuild_observing(
        store: &impl EventStore,
        observe: impl FnMut(&Event),
    ) -> Result<(Self, u64), StoreError> {
        Self::rebuild_from(store, None, observe).map(|(view, pos, _)| (view, pos))
    }

    /// [`rebuild_observing`](Self::rebuild_observing) that goes on from `start`, a view and the position it holds (a checkpoint,
    /// ADR-0135), instead of from nothing. Returns the view, the last position folded in, and how many stored events were read. A view
    /// that was distrusted (a forged event before its position) stays so, and is distrusted up to the new end, as a replay of the whole
    /// log gives.
    pub(crate) fn rebuild_from(
        store: &impl EventStore,
        start: Option<(Self, u64)>,
        mut observe: impl FnMut(&Event),
    ) -> Result<(Self, u64, u64), StoreError> {
        let (mut view, mut pos) = start.unwrap_or_default();
        let mut forged = view.distrusted_until > 0;
        let mut read = 0u64;
        let mut page = ReplayPage::default();
        loop {
            store.replay_page(pos, 1000, &mut page)?;
            if page.is_empty() {
                if forged {
                    view.distrusted_until = pos;
                }
                return Ok((view, pos, read));
            }
            for (at, payload) in page.iter() {
                pos = at;
                read += 1;
                // A payload that does not decode was stored by a newer build; skip it rather than fail.
                if let Ok(ev) = Event::decode(payload) {
                    forged |= is_forged(&ev);
                    if view.brings_back(&ev) {
                        view.remembered_at = pos;
                    }
                    observe(&ev);
                    view.apply_at(pos, &ev);
                }
            }
        }
    }

    /// Agents that need a person: blocked, or with an unanswered approval. Input for the attention strip.
    pub fn needs_attention(&self) -> Vec<&str> {
        let mut ids: Vec<&str> = self
            .agents
            .iter()
            .filter(|(id, a)| {
                a.running
                    && (a.state == AgentState::Blocked
                        || self.approvals.values().any(|p| p.agent_id == **id))
            })
            .map(|(id, _)| id.as_str())
            .collect();
        ids.sort_unstable();
        ids
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
pub(crate) mod tests {
    use super::*;
    use crate::store::SqliteStore;
    use agora_protocol::v1::*;

    /// ADR-0156 slice 3 (t-3704): a shared-board card keeps its last hand-on from the hub's `TRANSFERRED` line, given right after the
    /// move. It is kept only when the row is held by the line's assignee and not done, never from a machine's line, a take-back or a
    /// dispatch, and it stays through later writes.
    #[test]
    fn a_shared_card_keeps_its_last_hand_on_from_the_hubs_transferred_line() {
        let hub = crate::ca::RESERVED_HUB_ID;
        let event = |producer: &str, seq: u64, body: Body| Event {
            producer_id: producer.into(),
            seq,
            at_ms: seq,
            body: Some(body),
        };
        let changed = |owner: &str, done: bool| {
            Body::TaskChanged(TaskChanged {
                task_id: "t-1".into(),
                project_id: "p".into(),
                title: "Work".into(),
                claimed_by_agent_id: owner.into(),
                done,
                owner_redacted: false,
                flow_run: None,
                reviews: None,
            })
        };
        let line = |kind: TaskHistoryKind, from: &str, to: &str, at_ms: u64| {
            Body::TaskHistoryRecorded(TaskHistoryRecorded {
                project_id: "p".into(),
                task_id: "t-1".into(),
                entry: Some(TaskHistoryEntry {
                    reason: 0,
                    kind: kind as i32,
                    at_ms,
                    actor_user_id: "owner".into(),
                    actor_agent_id: from.into(),
                    assignee_agent_id: to.into(),
                    text: String::new(),
                }),
            })
        };
        let last = |view: &View| view.tasks["p/t-1"].last_transfer.clone();
        let mut view = View::default();
        view.apply(&event(hub, 1, changed("alpha/a", false)));
        // A take-back, a dispatch, a machine's line, and a line whose assignee does not hold the row keep nothing.
        view.apply(&event(
            hub,
            2,
            line(TaskHistoryKind::TakenBack, "", "alpha/a", 2),
        ));
        view.apply(&event(
            hub,
            3,
            line(TaskHistoryKind::Dispatched, "", "alpha/a", 3),
        ));
        view.apply(&event(
            "alpha",
            4,
            line(TaskHistoryKind::Transferred, "beta/a", "alpha/a", 4),
        ));
        view.apply(&event(
            hub,
            5,
            line(TaskHistoryKind::Transferred, "alpha/a", "beta/a", 5),
        ));
        assert_eq!(last(&view), None);
        // The move: beta/a's claim, then its line, in one transaction.
        view.apply(&event(hub, 6, changed("beta/a", false)));
        view.apply(&event(
            hub,
            7,
            line(TaskHistoryKind::Transferred, "alpha/a", "beta/a", 70),
        ));
        let record = TaskTransferRecord {
            by: "owner".into(),
            for_owner: String::new(),
            from_agent_id: "alpha/a".into(),
            to_agent_id: "beta/a".into(),
            at_ms: 70,
            claim_revision: 6,
        };
        assert_eq!(last(&view), Some(record.clone()));
        // Later writes keep it, as a node board does; a done row takes no new one.
        view.apply(&event(hub, 8, changed("", false)));
        view.apply(&event(hub, 9, changed("beta/a", true)));
        assert_eq!(last(&view), Some(record.clone()));
        view.apply(&event(
            hub,
            10,
            line(TaskHistoryKind::Transferred, "alpha/a", "beta/a", 100),
        ));
        assert_eq!(last(&view), Some(record));
    }

    /// ADR-0086 step 4 (t-947 4d-4): how a standby machine follows is the hub's fact alone: kept from the hub's event, with its time,
    /// and never from a machine's (which `named_node` refuses at ingest too).
    #[test]
    fn how_a_standby_follows_is_kept_from_the_hubs_event_only() {
        let following = |producer: &str, state: StandbyFollowing, at_ms: u64| Event {
            producer_id: producer.into(),
            seq: 1,
            at_ms,
            body: Some(Body::StandbyFollowingChanged(StandbyFollowingChanged {
                node_id: "laptop".into(),
                state: state as i32,
            })),
        };
        let mut view = View::default();
        view.apply(&following("laptop", StandbyFollowing::UpToDate, 5));
        assert!(
            view.standby_following.is_empty(),
            "a machine's word is not kept"
        );
        view.apply(&following(
            crate::ca::RESERVED_HUB_ID,
            StandbyFollowing::Behind,
            7,
        ));
        assert_eq!(
            view.standby_following.get("laptop"),
            Some(&(StandbyFollowing::Behind as i32, 7))
        );
        assert_eq!(
            named_node(&Body::StandbyFollowingChanged(
                StandbyFollowingChanged::default()
            )),
            Err("standby_following_changed")
        );
        // ADR-0032: so is why a machine's tunnel is down; a standby's own readiness is the machine's to say.
        assert_eq!(
            named_node(&Body::SshTunnelChanged(Default::default())),
            Err("ssh_tunnel_changed")
        );
        assert_eq!(
            named_node(&Body::StandbyReadyChanged(Default::default())),
            Ok(None)
        );
    }

    /// ADR-0156 slice 1: a node's route reading names no other machine (it is never forged), and changes no view until the hub keeps
    /// route rows (the session stores it blank).
    #[test]
    fn a_route_reading_from_a_node_names_no_other_machine_and_is_kept_but_never_replayed() {
        let body = Body::QuotaRouteObserved(QuotaRouteObserved {
            route: "team-max".into(),
            kind: "claude-code".into(),
            window: "five_hour".into(),
            level: "ok".into(),
            attribution: "run".into(),
            source: "statusline".into(),
            ..Default::default()
        });
        assert_eq!(named_node(&body), Ok(None));
        let mut view = View::default();
        view.apply(&Event {
            producer_id: "laptop".into(),
            seq: 1,
            body: Some(body),
            ..Default::default()
        });
        assert!(view.session_replay().is_empty());
        // t-2870: kept as the producer's row, for the project view only.
        assert_eq!(view.quota_routes.len(), 1);
        assert!(view.quota_routes.keys().all(|k| k.node == "laptop"));
    }

    #[test]
    fn legacy_retirements_keep_other_writers_and_done_cards_and_bound_late_events() {
        let mut view = View::default();
        let row = |writer: &str, seq, key: &str, title: &str, done| Event {
            producer_id: writer.into(),
            seq,
            body: Some(Body::TaskChanged(TaskChanged {
                project_id: "p".into(),
                task_id: key.into(),
                title: title.into(),
                done,
                ..Default::default()
            })),
            ..Default::default()
        };
        let retire = |id: &str| Event {
            producer_id: RESERVED_HUB_ID.into(),
            body: Some(Body::LegacyTaskRetired(LegacyTaskRetired {
                project_id: "p".into(),
                source_node_id: "alpha".into(),
                source_task_id: id.into(),
                shared_task_id: "t-80".into(),
            })),
            ..Default::default()
        };
        view.apply(&row("beta", 1, "t-40", "other writer", false));
        view.apply(&row("alpha", 1, "t-40", "legacy source", false));
        view.apply(&row(
            RESERVED_HUB_ID,
            1,
            "t-41",
            "existing board card",
            true,
        ));
        view.apply(&row("alpha", 2, "t-41", "legacy source", false));
        assert_eq!(view.tasks["p/t-41"].title, "existing board card");
        view.apply(&row("alpha", 3, "t-42", "local history", true));
        let mut forged = retire("t-40");
        forged.producer_id = "alpha".into();
        assert!(is_forged(&forged));
        view.apply(&forged);
        assert_eq!(view.tasks["p/t-40"].title, "legacy source");

        for id in ["t-40", "t-41", "t-42", "t-43"] {
            view.apply(&retire(id));
        }
        assert_eq!(view.tasks["p/t-40"].title, "other writer");
        assert_eq!(view.tasks["p/t-41"].title, "existing board card");
        assert!(view.tasks["p/t-42"].done);
        let late = row("alpha", 4, "t-43", "late source", false);
        view.apply_at(23, &late);
        view.apply_at(24, &row("alpha", 5, "t-42", "late update", false));
        assert!(!view.tasks.contains_key("p/t-43"));
        assert!(view.tasks["p/t-42"].done);

        // ADR-0039 Amendment D: a startup that does not prove a new process (no run ID, as from an older node, then a first-seen
        // one) keeps the fences; only a different run after a known one ends them.
        let online = |seq, run: &str| Event {
            producer_id: "alpha".into(),
            seq,
            body: Some(Body::NodeOnline(NodeOnline {
                process_run_id: run.into(),
                ..Default::default()
            })),
            ..Default::default()
        };
        view.apply(&online(6, ""));
        view.apply(&online(7, RUN_A));
        view.apply(&online(8, RUN_A));
        assert!(view.legacy_retirements.contains_key("alpha"));
        view.apply(&row("alpha", 9, "t-43", "same run again", false));
        assert!(
            !view.tasks.contains_key("p/t-43"),
            "a resync of the same process"
        );
        view.apply(&online(10, RUN_B));
        assert!(view.legacy_retirements.is_empty());
        assert_eq!(
            view.local_board_adopted_at, 24,
            "replay takes a snapshot past a suppressed event"
        );
        view.apply(&row("alpha", 11, "t-43", "new run", false));
        assert_eq!(view.tasks["p/t-43"].title, "new run");
    }

    const RUN_A: &str = "0123456789abcdef0123456789abcdef";
    const RUN_B: &str = "fedcba9876543210fedcba9876543210";

    /// ADR-0039 Amendment D (t-962): a resync that repeats `NodeOnline` for the running process keeps the imported card retired
    /// beside its shared copy, live and on replay; a proven new process may use the local ID again; an absent, malformed or first-seen
    /// run keeps the retirement, and so does a join whose retirement came before the startup the hub applied after it.
    #[test]
    fn legacy_retirements_survive_a_same_process_resync_live_and_on_replay() {
        let store = crate::store::SqliteStore::open_in_memory().unwrap();
        let mut live = View::default();
        let mut pos = 0;
        let mut seqs: BTreeMap<String, u64> = BTreeMap::new();
        let mut put = |live: &mut View, producer: &str, body: Body| {
            let seq = seqs.entry(producer.to_string()).or_default();
            *seq += 1;
            let e = Event {
                producer_id: producer.into(),
                seq: *seq,
                at_ms: 1,
                body: Some(body),
            };
            store
                .append(producer, e.seq, e.at_ms, &e.encode_to_vec())
                .unwrap();
            pos += 1;
            live.apply_at(pos, &e);
        };
        let online = |run: &str| {
            Body::NodeOnline(NodeOnline {
                node_id: "alpha".into(),
                process_run_id: run.into(),
                ..Default::default()
            })
        };
        let card = |id: &str, title: &str| {
            Body::TaskChanged(TaskChanged {
                project_id: "p".into(),
                task_id: id.into(),
                title: title.into(),
                ..Default::default()
            })
        };
        let retire = |id: &str| {
            Body::LegacyTaskRetired(LegacyTaskRetired {
                project_id: "p".into(),
                source_node_id: "alpha".into(),
                source_task_id: id.into(),
                shared_task_id: format!("t-9{id}"),
            })
        };
        put(&mut live, "alpha", online(RUN_A));
        put(&mut live, "alpha", card("1", "imported"));
        put(&mut live, RESERVED_HUB_ID, retire("1"));
        assert!(!live.tasks.contains_key("p/1"));
        // The same process announces itself again (a full resync), then updates the card it still holds locally.
        put(&mut live, "alpha", online(RUN_A));
        put(&mut live, "alpha", card("1", "after resync"));
        assert!(!live.tasks.contains_key("p/1"), "kept retired live");

        // A malformed run makes the run unknown; the next valid one is only a baseline.
        put(&mut live, "alpha", online("NOT-A-RUN"));
        put(&mut live, "alpha", online(RUN_B));
        put(&mut live, "alpha", card("1", "unknown then baseline"));
        assert!(!live.tasks.contains_key("p/1"));

        // A join that raced the startup: its retirement is stored first, then a first-seen startup is applied.
        put(&mut live, "beta", card("2", "beta's card"));
        put(
            &mut live,
            RESERVED_HUB_ID,
            Body::LegacyTaskRetired(LegacyTaskRetired {
                project_id: "p".into(),
                source_node_id: "beta".into(),
                source_task_id: "2".into(),
                shared_task_id: "t-92".into(),
            }),
        );
        put(
            &mut live,
            "beta",
            Body::NodeOnline(NodeOnline {
                node_id: "beta".into(),
                process_run_id: RUN_A.into(),
                ..Default::default()
            }),
        );
        put(&mut live, "beta", card("2", "beta again"));
        assert!(
            !live.tasks.contains_key("p/2"),
            "a first-seen startup is no proof"
        );

        let (rebuilt, _) = View::rebuild(&store).unwrap();
        assert_eq!(rebuilt, live, "replay applies the same rule");

        // A proven new process of alpha may use the local ID again.
        put(&mut live, "alpha", online(RUN_A));
        put(&mut live, "alpha", card("1", "new process"));
        assert_eq!(live.tasks["p/1"].title, "new process");
        assert!(
            !live.tasks.contains_key("p/2"),
            "another writer keeps its fence"
        );
        let (rebuilt, _) = View::rebuild(&store).unwrap();
        assert_eq!(rebuilt, live);
    }

    /// ADR-0091: a node's plan-limit observation names its own machine, or it is forged; the view keeps nothing of it yet.
    #[test]
    fn a_quota_observation_naming_another_machine_is_forged() {
        let quota = |producer: &str, node: &str| Event {
            producer_id: producer.into(),
            seq: 1,
            body: Some(Body::AgentQuotaObserved(AgentQuotaObserved {
                node_id: node.into(),
                tool: "codex".into(),
                window: "five_hour".into(),
                used_percent: 10,
                ..AgentQuotaObserved::default()
            })),
            ..Event::default()
        };
        assert!(!is_forged(&quota("n1", "n1")));
        assert!(is_forged(&quota("n2", "n1")));
        let mut v = View::default();
        v.apply(&quota("n1", "n1"));
        assert!(v.agents.is_empty());
    }

    fn quota_ev(node: &str, tool: &str, window: &str, pct: u32, at: u64) -> Event {
        Event {
            producer_id: node.into(),
            seq: 1,
            body: Some(Body::AgentQuotaObserved(AgentQuotaObserved {
                node_id: node.into(),
                tool: tool.into(),
                window: window.into(),
                used_percent: pct,
                observed_at_ms: at,
                ..AgentQuotaObserved::default()
            })),
            ..Event::default()
        }
    }

    fn replayed_percent(v: &View) -> Vec<(String, String, u32)> {
        v.session_replay()
            .iter()
            .filter_map(|e| match &e.body {
                Some(Body::AgentQuotaObserved(q)) => {
                    Some((q.node_id.clone(), q.window.clone(), q.used_percent))
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_newest_quota_observation_per_machine_tool_and_window_is_kept_and_replayed() {
        let mut v = View::default();
        v.apply(&quota_ev("n1", "codex", "five_hour", 10, 100));
        v.apply(&quota_ev("n1", "codex", "five_hour", 30, 200));
        // An older one (a late relay) does not replace the newer.
        v.apply(&quota_ev("n1", "codex", "five_hour", 5, 150));
        v.apply(&quota_ev("n1", "codex", "seven_day", 50, 100));
        v.apply(&quota_ev("n2", "codex", "five_hour", 90, 100));
        assert_eq!(
            replayed_percent(&v),
            [
                ("n1".to_string(), "five_hour".to_string(), 30),
                ("n1".to_string(), "seven_day".to_string(), 50),
                ("n2".to_string(), "five_hour".to_string(), 90),
            ]
        );
        // A forgotten machine is not replayed; its records stay for when it comes back.
        v.nodes.insert(
            "n2".into(),
            NodeView {
                forgotten: true,
                machine: Default::default(),
                capabilities: None,
                ..NodeView::unknown(false)
            },
        );
        assert_eq!(replayed_percent(&v).len(), 2);
        assert_eq!(v.quota.len(), 3);
    }

    #[test]
    fn a_future_dated_reading_is_cut_back_and_cannot_win_forever() {
        let at = |t: u64| {
            let mut e = quota_ev("n1", "codex", "five_hour", 10, t);
            e.at_ms = 1_000_000;
            e
        };
        // The session cuts a time ahead of the hub's clock; the stored event carries the cut.
        let future = at(1_000_000 + 86_400_000);
        let cut = crate::session::bound_quota_time(&future, 1_000_000).expect("cut");
        let back = <Event as prost::Message>::decode(cut.as_slice()).unwrap();
        match back.body {
            Some(Body::AgentQuotaObserved(q)) => assert_eq!(q.observed_at_ms, 1_000_000 + 120_000),
            other => panic!("{other:?}"),
        }
        assert!(crate::session::bound_quota_time(&at(1_000_000 + 60_000), 1_000_000).is_none());
        // History is bounded by the event's own time too: a day ahead counts as two minutes ahead.
        let mut v = View::default();
        v.apply(&future);
        assert_eq!(
            v.quota.values().next().unwrap().observed_at_ms,
            1_000_000 + 120_000
        );
        // A node whose clock was corrected backwards is read again: a later honest reading is newer than the cut one.
        let mut honest = quota_ev("n1", "codex", "five_hour", 70, 1_000_000 + 200_000);
        honest.at_ms = 1_000_000 + 200_000;
        v.apply(&honest);
        assert_eq!(v.quota.values().next().unwrap().used_percent, 70);
    }

    #[test]
    fn the_quota_table_is_bounded_per_machine_and_refuses_labels_that_are_not_labels() {
        let mut v = View::default();
        for i in 0..(MAX_QUOTA_PER_NODE as u64 + 10) {
            v.apply(&quota_ev(
                "n1",
                "codex",
                &format!("minutes:{i}"),
                1,
                1000 + i,
            ));
        }
        v.apply(&quota_ev("n2", "codex", "five_hour", 1, 1));
        let n1 = v.quota.keys().filter(|k| k.0 == "n1").count();
        assert_eq!(n1, MAX_QUOTA_PER_NODE);
        assert!(
            !v.quota
                .contains_key(&("n1".into(), "codex".into(), "minutes:0".into())),
            "the oldest went first"
        );
        assert!(
            v.quota
                .contains_key(&("n2".into(), "codex".into(), "five_hour".into())),
            "another machine is not squeezed"
        );
        v.apply(&quota_ev("n3", "codex", &"w".repeat(65), 1, 1));
        v.apply(&quota_ev("n3", "", "five_hour", 1, 1));
        assert!(v.quota.keys().all(|k| k.0 != "n3"));
        // A node speaking for another machine is not kept even if it got this far.
        v.apply(&quota_ev("n3", "codex", "five_hour", 1, 1));
        let mut forged = quota_ev("n3", "codex", "seven_day", 1, 1);
        forged.producer_id = "n4".into();
        v.apply(&forged);
        assert!(!v
            .quota
            .contains_key(&("n3".into(), "codex".into(), "seven_day".into())));
    }

    /// ADR-0136: a machine's CPU, memory and disks are kept from its latest report that carried them, with when; a report without them
    /// (an older node, or one made only because the running agents changed) leaves them as they were.
    #[test]
    fn a_machines_figures_are_kept_until_a_report_carries_new_ones() {
        use agora_protocol::v1;
        let mut v = View::default();
        v.apply(&ev(
            "n1",
            1,
            Body::NodeOnline(v1::NodeOnline {
                node_id: "n1".into(),
                ..Default::default()
            }),
        ));
        let disk = v1::DiskUsage {
            mount: "/".into(),
            total_bytes: 100,
            free_bytes: 7,
            holds_data: true,
            holds_workspaces: true,
        };
        v.apply(&ev(
            "n1",
            2,
            Body::NodeResources(NodeResources {
                node_id: "n1".into(),
                cpu_count: 8,
                cpu_busy_permille: 5000,
                memory_total_bytes: 10,
                memory_available_bytes: 99,
                disks: vec![disk.clone(); 12],
                ..Default::default()
            }),
        ));
        let m = v.nodes["n1"].machine.clone();
        assert_eq!(
            (
                m.cpu_count,
                m.cpu_busy_permille,
                m.memory_available_bytes,
                m.disks.len()
            ),
            (8, 1000, 10, 8)
        );
        assert!(m.at_ms > 0);
        v.apply(&ev(
            "n1",
            3,
            Body::NodeResources(NodeResources {
                node_id: "n1".into(),
                agents_running: 2,
                ..Default::default()
            }),
        ));
        assert_eq!(v.nodes["n1"].machine, m, "kept");
        assert_eq!(v.nodes["n1"].agents_running, 2);
        let snap = crate::server::snapshot_of(&v, 0);
        let n = snap.nodes.iter().find(|n| n.node_id == "n1").unwrap();
        assert_eq!(
            (n.cpu_count, n.disks.len(), n.resources_at_ms),
            (8, 8, m.at_ms)
        );
    }

    /// ADR-0122 decision 7: the snapshot says which shared items each agent was started with (at most [`MAX_SHARED_ITEMS`]); its next
    /// start replaces them.
    #[test]
    fn the_snapshot_says_which_shared_items_each_agent_started_with() {
        use agora_protocol::v1;
        let item = |n: usize| v1::SharedItemRef {
            name: format!("db{n}"),
            item_hash: format!("h{n}"),
            not_given_code: String::new(),
        };
        let mut v = View::default();
        let mut start = started("a");
        if let Body::AgentStarted(s) = &mut start {
            s.shared_items = (0..40).map(item).collect();
        }
        v.apply(&ev("n1", 1, start));
        let items = |v: &View| {
            crate::server::snapshot_of(v, 0)
                .agents
                .iter()
                .find(|a| a.agent_id == "n1/a")
                .unwrap()
                .shared_items
                .clone()
        };
        let first = items(&v);
        assert_eq!(first.len(), MAX_SHARED_ITEMS);
        assert_eq!(first[0], item(0));
        let mut again = started("a");
        if let Body::AgentStarted(s) = &mut again {
            s.shared_items = vec![item(7)];
        }
        v.apply(&ev("n1", 2, again));
        assert_eq!(items(&v), vec![item(7)]);
        // Amendment B decision 7: an item not given keeps its reason; one whose reason is not a plain word is left out, never shown
        // as given.
        let not_given = |n: usize, code: &str| v1::SharedItemRef {
            not_given_code: code.into(),
            ..item(n)
        };
        let mut third = started("a");
        if let Body::AgentStarted(s) = &mut third {
            s.shared_items = vec![
                item(1),
                not_given(2, "skills_not_loaded"),
                not_given(3, "Not Loaded\n"),
                not_given(4, &"x".repeat(65)),
            ];
        }
        v.apply(&ev("n1", 3, third));
        assert_eq!(items(&v), vec![item(1), not_given(2, "skills_not_loaded")]);
    }

    /// ADR-0123: the snapshot says the model and effort of every agent, one way for every kind: a terminal agent's from its launch
    /// settings, then what its usage or its adapter reported, which wins.
    #[test]
    fn the_snapshot_says_each_agents_model_and_effort() {
        use agora_protocol::v1;
        let mut v = View::default();
        let setting = |id: &str, value: &str| v1::LaunchSetting {
            id: id.into(),
            value: value.into(),
        };
        let mut start = started("a");
        if let Body::AgentStarted(s) = &mut start {
            s.launch_settings = vec![setting("model", "opus"), setting("effort", "high")];
        }
        v.apply(&ev("n1", 1, start));
        v.apply(&ev("n1", 2, started("b")));
        let shown = |v: &View, id: &str| {
            let snap = crate::server::snapshot_of(v, 0);
            let a = snap
                .agents
                .iter()
                .find(|a| a.agent_id == id)
                .unwrap()
                .clone();
            (a.model, a.effort, a.launch_settings.len(), a.config.len())
        };
        assert_eq!(shown(&v, "n1/a"), ("opus".into(), "high".into(), 2, 0));
        assert_eq!(shown(&v, "n1/b"), (String::new(), String::new(), 0, 0));
        // An adapter's own report wins over the launch setting.
        v.apply(&ev(
            "n1",
            3,
            Body::AgentSessionOptions(v1::AgentSessionOptions {
                agent_id: "a".into(),
                current_model: "claude-opus-5".into(),
                ..Default::default()
            }),
        ));
        v.apply(&ev(
            "n1",
            4,
            Body::AgentSessionConfig(v1::AgentSessionConfig {
                agent_id: "a".into(),
                options: vec![v1::SessionConfigOption {
                    id: "thought".into(),
                    category: v1::SessionConfigCategory::ThoughtLevel as i32,
                    current: "max".into(),
                    ..Default::default()
                }],
            }),
        ));
        assert_eq!(
            shown(&v, "n1/a"),
            ("claude-opus-5".into(), "max".into(), 2, 1)
        );
        // Without settings or an adapter, the model its usage reported.
        v.apply(&ev(
            "n1",
            5,
            Body::AgentUsageReported(AgentUsageReported {
                agent_id: "b".into(),
                model: "gpt-6".into(),
                output_tokens: 1,
                ..Default::default()
            }),
        ));
        assert_eq!(shown(&v, "n1/b").0, "gpt-6");
    }

    /// ADR-0123 Amendment A (t-12073): the model an agent reported with its usage since its start wins over the model it was launched
    /// with, so a switch made inside the session (Claude Code's `/model`) shows. The launch setting is the model until the first report,
    /// and the adapter's own current model still comes first. A new start begins again from the launch setting; the same process said
    /// again keeps what it reported.
    #[test]
    fn a_model_reported_after_the_start_wins_over_the_launch_setting() {
        use agora_protocol::v1;
        let mut v = View::default();
        let launched_with = |model: &str, same_process: bool| {
            let mut start = started_again("n1", "a", same_process);
            if let Body::AgentStarted(s) = &mut start {
                s.launch_settings = vec![v1::LaunchSetting {
                    id: "model".into(),
                    value: model.into(),
                }];
            }
            start
        };
        let model = |v: &View| {
            crate::server::snapshot_of(v, 0)
                .agents
                .iter()
                .find(|a| a.agent_id == "n1/a")
                .map(|a| a.model.clone())
                .unwrap_or_default()
        };
        let usage = |m: &str, output_tokens: u64| {
            Body::AgentUsageReported(AgentUsageReported {
                agent_id: "a".into(),
                model: m.into(),
                input_tokens: 3,
                output_tokens,
                ..Default::default()
            })
        };
        v.apply(&ev("n1", 1, launched_with("opus", false)));
        assert_eq!(
            model(&v),
            "opus",
            "the launch setting until the first report"
        );
        v.apply(&ev("n1", 2, usage("claude-fable-5-2", 9)));
        assert_eq!(
            model(&v),
            "claude-fable-5-2",
            "a switch inside the session shows"
        );
        v.apply(&ev("n1", 3, usage("", 9)));
        assert_eq!(
            model(&v),
            "claude-fable-5-2",
            "a report without a model keeps the last one"
        );
        let mut placeholder = usage("<synthetic>", 0);
        if let Body::AgentUsageReported(u) = &mut placeholder {
            u.input_tokens = 0;
        }
        v.apply(&ev("n1", 3, placeholder));
        assert_eq!(
            model(&v),
            "claude-fable-5-2",
            "a report that counted no tokens names no model"
        );
        v.apply(&ev("n1", 4, launched_with("opus", true)));
        assert_eq!(
            model(&v),
            "claude-fable-5-2",
            "the same process said again keeps it"
        );
        v.apply(&ev(
            "n1",
            5,
            Body::AgentSessionOptions(v1::AgentSessionOptions {
                agent_id: "a".into(),
                current_model: "claude-opus-5".into(),
                ..Default::default()
            }),
        ));
        assert_eq!(
            model(&v),
            "claude-opus-5",
            "the adapter's own current model first"
        );
        v.apply(&ev("n1", 6, launched_with("opus", false)));
        assert_eq!(
            model(&v),
            "opus",
            "a new start begins again from its launch setting"
        );
    }

    fn options_of(id: &str, mode: &str) -> Body {
        Body::AgentSessionOptions(AgentSessionOptions {
            agent_id: id.into(),
            modes: vec![SessionOption {
                id: mode.into(),
                ..SessionOption::default()
            }],
            current_mode: mode.into(),
            ..AgentSessionOptions::default()
        })
    }

    fn mode_of(v: &View, key: &str) -> Option<String> {
        v.agents[key]
            .session
            .options
            .as_ref()
            .map(|o| o.current_mode.clone())
    }

    /// Follow-ups ("A report about an agent before its start", t-4229): a node's tick may record an agent's first modes, config,
    /// commands, session and state before its start. The view holds them for that start and applies them right after it, in their
    /// order; another machine's report under the same local id is that machine's own, and a report after the start replaces them.
    #[test]
    fn reports_before_an_agents_start_are_held_for_it_and_applied_at_it() {
        let mut v = View::default();
        let commands = Body::AgentCommands(AgentCommands {
            agent_id: "a".into(),
            commands: vec![AgentCommand {
                name: "/plan".into(),
                ..AgentCommand::default()
            }],
        });
        let config = Body::AgentSessionConfig(AgentSessionConfig {
            agent_id: "a".into(),
            options: vec![SessionConfigOption {
                id: "effort".into(),
                ..SessionConfigOption::default()
            }],
        });
        v.apply(&ev("n1", 1, options_of("a", "ask")));
        v.apply(&ev("n1", 2, options_of("a", "plan")));
        v.apply(&ev("n1", 3, commands));
        v.apply(&ev("n1", 4, config));
        v.apply(&ev("n1", 5, state("a", AgentState::Working, true)));
        v.apply(&ev(
            "n1",
            6,
            Body::AgentSessionReported(AgentSessionReported {
                agent_id: "a".into(),
                session_id: "s-1".into(),
            }),
        ));
        v.apply(&ev("n2", 1, options_of("a", "other")));
        assert!(v.agents.is_empty(), "nothing is listed before a start");
        assert_eq!(v.early.len(), 2);
        v.apply(&ev("n1", 7, started("a")));
        let a = &v.agents["n1/a"];
        assert_eq!(
            mode_of(&v, "n1/a").as_deref(),
            Some("plan"),
            "the last of a kind"
        );
        assert_eq!(a.state, AgentState::Working);
        assert!(a.reported);
        assert_eq!(a.state_since_ms, 50, "the state's own time");
        assert_eq!(a.session_id.as_deref(), Some("s-1"));
        assert_eq!(
            a.session.commands.as_ref().map(|c| c.commands.len()),
            Some(1)
        );
        assert_eq!(a.session.config.as_ref().map(|c| c.options.len()), Some(1));
        assert_eq!(
            v.early.keys().collect::<Vec<_>>(),
            ["n2/a"],
            "applied once, then gone"
        );
        v.apply(&ev("n1", 8, options_of("a", "code")));
        assert_eq!(mode_of(&v, "n1/a").as_deref(), Some("code"));
        // A report about a known agent is applied as before, never held; nor is the hub's own, or one about a blank id.
        v.apply(&ev(RESERVED_HUB_ID, 1, options_of("b", "x")));
        v.apply(&ev("n1", 9, options_of("", "x")));
        assert_eq!(v.early.len(), 1);
        // Forgetting the machine drops what it held.
        v.apply(&ev(
            RESERVED_HUB_ID,
            2,
            Body::NodeForgotten(NodeForgotten {
                node_id: "n2".into(),
                ..NodeForgotten::default()
            }),
        ));
        assert!(v.early.is_empty());
    }

    /// The hold's bounds, per node: at most [`EARLY_AGENTS_PER_NODE`] agents and [`EARLY_BYTES_PER_NODE`] bytes, the oldest agent out
    /// first, and nothing held past [`EARLY_HELD_MS`] by the node's own clock; one node's reports never push out another's.
    #[test]
    fn held_reports_are_bounded_per_node_and_aged_by_its_own_clock() {
        let at = |producer: &str, seq: u64, at_ms: u64, body: Body| Event {
            producer_id: producer.into(),
            seq,
            at_ms,
            body: Some(body),
        };
        let mut v = View::default();
        v.apply(&ev("n2", 1, options_of("kept", "plan")));
        for i in 0..=EARLY_AGENTS_PER_NODE as u64 {
            v.apply(&ev("n1", i + 1, options_of(&format!("a{i}"), "plan")));
        }
        assert_eq!(
            v.early.len(),
            EARLY_AGENTS_PER_NODE + 1,
            "n1's 64 and n2's one"
        );
        assert!(!v.early.contains_key("n1/a0"), "the oldest went");
        assert!(v.early.contains_key("n1/a64") && v.early.contains_key("n2/kept"));
        // Bytes: commands near the hub's own bound, five agents' worth is over a node's budget.
        let big = |id: &str| {
            Body::AgentCommands(AgentCommands {
                agent_id: id.into(),
                commands: vec![AgentCommand {
                    name: "/x".into(),
                    description: "d".repeat(60 * 1024),
                    ..AgentCommand::default()
                }],
            })
        };
        let mut w = View::default();
        for (i, id) in ["b0", "b1", "b2", "b3", "b4"].iter().enumerate() {
            w.apply(&ev("n1", i as u64 + 1, big(id)));
        }
        assert_eq!(
            w.early.keys().collect::<Vec<_>>(),
            ["n1/b1", "n1/b2", "n1/b3", "n1/b4"]
        );
        // Time: a report held past 60 s by the node's clock is dropped at the start, and a later report drops it too.
        let mut t = View::default();
        t.apply(&at("n1", 1, 1_000, options_of("late", "plan")));
        t.apply(&at("n1", 2, 1_000 + EARLY_HELD_MS + 1, started("late")));
        assert_eq!(mode_of(&t, "n1/late"), None);
        t.apply(&at("n1", 3, 100_000, options_of("old", "plan")));
        t.apply(&at(
            "n2",
            1,
            100_000 + EARLY_HELD_MS + 1,
            options_of("x", "plan"),
        ));
        assert!(
            t.early.contains_key("n1/old"),
            "another machine's clock ages nothing of n1's"
        );
        t.apply(&at(
            "n1",
            4,
            100_000 + EARLY_HELD_MS + 1,
            options_of("new", "plan"),
        ));
        assert!(!t.early.contains_key("n1/old") && t.early.contains_key("n1/new"));
        t.apply(&at("n1", 5, 100_000 + EARLY_HELD_MS, started("new")));
        assert_eq!(
            mode_of(&t, "n1/new").as_deref(),
            Some("plan"),
            "within 60 s"
        );
    }

    /// A view rebuilt from the log holds and applies the same early reports as one fed live.
    #[test]
    fn a_rebuilt_view_holds_the_same_early_reports() {
        let store = SqliteStore::open_in_memory().unwrap();
        let mut live = View::default();
        let events = [
            ev("n1", 1, options_of("a", "plan")),
            ev("n1", 2, state("a", AgentState::Blocked, true)),
            ev("n1", 3, started("a")),
            ev("n1", 4, options_of("b", "ask")),
        ];
        for (index, e) in events.iter().enumerate() {
            store
                .append(&e.producer_id, e.seq, e.at_ms, &e.encode_to_vec())
                .unwrap();
            live.apply_at(index as u64 + 1, e);
        }
        let (rebuilt, _) = View::rebuild(&store).unwrap();
        assert_eq!(rebuilt, live);
        assert_eq!(rebuilt.agents["n1/a"].state, AgentState::Blocked);
        assert!(rebuilt.early.contains_key("n1/b"));
    }

    pub(crate) fn ev(producer: &str, seq: u64, body: Body) -> Event {
        Event {
            producer_id: producer.into(),
            seq,
            at_ms: seq * 10,
            body: Some(body),
        }
    }

    /// ADR-0169 Amendment A (agent-224): a hub change that restates a card (every field its own change would carry equal, its run
    /// otherwise) moves the run only, a run that ended included; the card said again run and all, any other field differing, or a
    /// machine's change is not a restatement.
    #[test]
    fn a_hub_restatement_of_a_cards_run_moves_no_claim_revision() {
        let run = |step: &str| {
            Some(TaskFlowRun {
                name: "triage".into(),
                step_id: step.into(),
                ..Default::default()
            })
        };
        let change = |title: &str, flow_run: Option<TaskFlowRun>| {
            Body::TaskChanged(TaskChanged {
                task_id: "t-1".into(),
                project_id: "p".into(),
                title: title.into(),
                claimed_by_agent_id: "n2/dev".into(),
                done: false,
                owner_redacted: false,
                flow_run,
                reviews: None,
            })
        };
        let mut v = View::default();
        let row = |v: &View| {
            let r = &v.tasks["p/t-1"];
            (
                r.board_revision,
                r.flow_run.as_ref().map(|f| f.step_id.clone()),
            )
        };
        v.apply(&ev(RESERVED_HUB_ID, 1, change("Port", run("give"))));
        assert_eq!(row(&v), (Some(1), Some("give".into())));
        v.apply(&ev(RESERVED_HUB_ID, 2, change("Port", run("hold"))));
        assert_eq!(
            row(&v),
            (Some(1), Some("hold".into())),
            "the run moved alone"
        );
        v.apply(&ev(RESERVED_HUB_ID, 3, change("Port", None)));
        assert_eq!(
            row(&v),
            (Some(1), None),
            "out of the run, restated with none"
        );
        v.apply(&ev(RESERVED_HUB_ID, 4, change("Port", None)));
        assert_eq!(
            row(&v),
            (Some(4), None),
            "the card said again, run and all: a write"
        );
        v.apply(&ev(RESERVED_HUB_ID, 5, change("Port it", run("give"))));
        assert_eq!(
            row(&v),
            (Some(5), Some("give".into())),
            "another field: a write"
        );
        let mut redacted = change("Port it", run("hold"));
        if let Body::TaskChanged(c) = &mut redacted {
            c.owner_redacted = true;
        }
        v.apply(&ev(RESERVED_HUB_ID, 6, redacted));
        assert_eq!(row(&v).0, Some(6), "a field the row never has: a write");
        let mut other = change("Port it", run("tests"));
        if let Body::TaskChanged(c) = &mut other {
            c.reviews = Some("t-2".into());
        }
        v.apply(&ev("n2", 7, other));
        assert!(v.tasks["p/t-1"].reviews.is_none());
        assert_eq!(
            row(&v).1,
            Some("hold".into()),
            "a machine's change moves no shared run"
        );
    }

    /// ADR-0041 Amendment C (t-3922): the view keeps a machine's newest typing report under the machine that sent it, through its
    /// going offline; a report that says nothing leaves a known mode, a reason the hub does not keep is cleared, and the hub's own
    /// producer or an unknown machine changes nothing.
    #[test]
    fn a_machines_newest_typing_report_is_kept_through_offline_with_only_a_kept_reason() {
        let typing = |mode: NodeTypingMode, reason: &str| {
            Body::NodeTyping(NodeTyping {
                mode: mode as i32,
                reason: reason.into(),
            })
        };
        let of = |v: &View| v.nodes.get("n1").and_then(|n| n.typing.clone());
        let mut v = View::default();
        v.apply(&ev(
            "n1",
            1,
            Body::NodeOnline(NodeOnline {
                node_id: "n1".into(),
                ..Default::default()
            }),
        ));
        assert_eq!(of(&v), None, "not known");
        v.apply(&ev("n1", 2, typing(NodeTypingMode::Asks, "")));
        assert_eq!(of(&v).map(|t| t.mode()), Some(NodeTypingMode::Asks));
        v.apply(&ev("n1", 3, typing(NodeTypingMode::Unspecified, "")));
        assert_eq!(
            of(&v).map(|t| t.mode()),
            Some(NodeTypingMode::Asks),
            "UNSPECIFIED leaves a known mode"
        );
        v.apply(&ev(
            "n1",
            4,
            typing(NodeTypingMode::Unread, "policy.signed_commands_unparseable"),
        ));
        assert_eq!(
            of(&v).map(|t| (t.mode(), t.reason)),
            Some((
                NodeTypingMode::Unread,
                "policy.signed_commands_unparseable".to_string()
            ))
        );
        // Words, an oversized code, or a reason with another mode: the mode is kept, the reason is not.
        for (seq, t) in [
            (5, typing(NodeTypingMode::Unread, "Run THIS now")),
            (6, typing(NodeTypingMode::Unread, &"a".repeat(65))),
            (7, typing(NodeTypingMode::Free, "policy.unreadable")),
        ] {
            let mode = match &t {
                Body::NodeTyping(t) => t.mode(),
                _ => unreachable!(),
            };
            v.apply(&ev("n1", seq, t));
            assert_eq!(
                of(&v).map(|t| (t.mode(), t.reason)),
                Some((mode, String::new()))
            );
        }
        v.apply(&ev(
            "n1",
            8,
            Body::NodeOffline(NodeOffline {
                node_id: "n1".into(),
            }),
        ));
        assert_eq!(
            of(&v).map(|t| t.mode()),
            Some(NodeTypingMode::Free),
            "the last known, while offline"
        );
        // The hub's own producer, and a machine the view does not know, change nothing.
        v.apply(&ev(RESERVED_HUB_ID, 9, typing(NodeTypingMode::Team, "")));
        v.apply(&ev("ghost", 1, typing(NodeTypingMode::Team, "")));
        assert_eq!(of(&v).map(|t| t.mode()), Some(NodeTypingMode::Free));
        assert!(!v.nodes.contains_key("ghost"));
    }

    pub(crate) fn started(id: &str) -> Body {
        Body::AgentStarted(AgentStarted {
            first_run_id: Vec::new(),
            start_grant_id: String::new(),
            parent_run_id: Vec::new(),
            resume_permission_reason: None,
            account_id: String::new(),
            confinement: String::new(),
            confinement_on_restart: String::new(),
            shared_items: Vec::new(),
            launch_settings: Vec::new(),
            run_id: Vec::new(),
            agent_id: id.into(),
            project_id: "p".into(),
            node_id: "n1".into(),
            worktree_id: "w".into(),
            kind: "claude-code".into(),
            level: 2,
            parent_agent_id: String::new(),
            same_process: false,
            launch_options: Vec::new(),
            skips_permissions: false,
            grant_id: String::new(),
            parent_node_id: String::new(),
            parent_node_agent_id: String::new(),
            kept: 0,
        })
    }

    /// ADR-0202 decision 3: the word of the latest start or interruption reaches a window's snapshot; one this hub does not know is none.
    #[test]
    fn a_window_learns_whether_an_agent_is_kept_through_a_restart() {
        let mut view = View::default();
        let word = |v: &View| crate::server::snapshot_of(v, 1).agents[0].kept;
        for (seq, kept, shown) in [(1, 1, 1), (2, 2, 2), (3, 9, 0), (4, 1, 1), (5, 0, 0)] {
            let Body::AgentStarted(mut start) = started("agent-1") else {
                unreachable!();
            };
            start.kept = kept;
            view.apply(&ev("n1", seq, Body::AgentStarted(start)));
            assert_eq!(word(&view), shown, "started {kept}");
        }
        let stopped = |kept| {
            Body::AgentInterrupted(AgentInterrupted {
                agent_id: "agent-1".into(),
                interrupted_at_ms: 9,
                still_running: true,
                kept,
                ..Default::default()
            })
        };
        // The same stop said again changes it too.
        for (seq, kept) in [(6, 1), (7, 0)] {
            view.apply(&ev("n1", seq, stopped(kept)));
            assert_eq!(word(&view), kept, "interrupted {kept}");
        }
    }

    #[test]
    fn a_permission_resume_reason_belongs_to_the_run_that_omitted_the_option() {
        let mut view = View::default();
        let Body::AgentStarted(mut start) = started("agent-1") else {
            unreachable!();
        };
        start.resume_permission_reason = Some("policy_forbids".into());
        view.apply(&ev("n1", 1, Body::AgentStarted(start.clone())));
        assert_eq!(
            view.agents["n1/agent-1"]
                .resume_permission_reason
                .as_deref(),
            Some("policy_forbids")
        );

        start.resume_permission_reason = Some("unrecognized".into());
        view.apply(&ev("n1", 2, Body::AgentStarted(start.clone())));
        assert!(view.agents["n1/agent-1"].resume_permission_reason.is_none());

        start.resume_permission_reason = Some("policy_forbids".into());
        start.skips_permissions = true;
        view.apply(&ev("n1", 3, Body::AgentStarted(start)));
        assert!(view.agents["n1/agent-1"].resume_permission_reason.is_none());
    }

    pub(crate) fn state(id: &str, s: AgentState, reported: bool) -> Body {
        Body::AgentStateChanged(AgentStateChanged {
            agent_id: id.into(),
            state: s as i32,
            reported,
        })
    }

    /// Threat model T19: a node speaks for itself only. What a node's events say about another node's id changes nothing about that
    /// node: an agent, a terminal and a checkout are on the node that sent them, and resource numbers are the sender's own.
    #[test]
    fn a_node_cannot_place_things_on_or_change_the_numbers_of_another_node() {
        let online = |id: &str| {
            Body::NodeOnline(NodeOnline {
                missing_projects: Vec::new(),
                root_step_build: String::new(),
                root_step_command: String::new(),
                agent_namespaces: String::new(),
                agent_namespaces_fix: String::new(),
                release_target: String::new(),
                update_channel: String::new(),
                update_auto: String::new(),
                update_auto_off: String::new(),
                process_run_id: String::new(),
                node_id: id.into(),
                hostname: id.into(),
                os: "linux".into(),
                build: "b".into(),
                binary: String::new(),
                retained_agent_runs: Vec::new(),
                confinement_sockets: String::new(),
                confinement_offline: String::new(),
            })
        };
        let mut v = View::default();
        v.apply(&ev("n1", 1, online("n1")));
        v.apply(&ev("n2", 1, online("n2")));
        // n2 says things about n1.
        v.apply(&ev(
            "n2",
            2,
            Body::NodeResources(NodeResources {
                node_id: "n1".into(),
                agents_running: 9,
                terminals_open: 9,
                memory_used_bytes: 9,
                ..Default::default()
            }),
        ));
        assert_eq!(v.nodes["n1"].agents_running, 0, "n1's numbers are n1's own");
        v.apply(&ev("n2", 3, started("a"))); // body names n1
        assert_eq!(
            v.agents["n2/a"].node_id, "n2",
            "the agent runs on the node that started it"
        );
        v.apply(&ev(
            "n2",
            4,
            Body::TerminalOpened(TerminalOpened {
                terminal_id: "t".into(),
                agent_id: "a".into(),
                node_id: "n1".into(),
                ..TerminalOpened::default()
            }),
        ));
        assert_eq!(v.terminals["n2/t"].node_id, "n2");
        v.apply(&ev(
            "n2",
            5,
            Body::CheckoutDiscovered(CheckoutDiscovered {
                checkout_id: "c".into(),
                node_id: "n1".into(),
                project_id: "p".into(),
                path: "/x".into(),
            }),
        ));
        assert_eq!(v.checkouts["n2/c"].0, "n2");
        // The same events from n1 about itself still count.
        v.apply(&ev(
            "n1",
            2,
            Body::NodeResources(NodeResources {
                node_id: "n1".into(),
                agents_running: 2,
                ..NodeResources::default()
            }),
        ));
        assert_eq!(v.nodes["n1"].agents_running, 2);
    }

    /// The same, for the events that end or hide things: a history stored before the session refused them must not act on another node
    /// when it is read again (a hub restart replays the store).
    #[test]
    fn a_stored_forged_start_goodbye_or_forget_changes_nothing_on_another_node() {
        let online = |id: &str| {
            Body::NodeOnline(NodeOnline {
                missing_projects: Vec::new(),
                root_step_build: String::new(),
                root_step_command: String::new(),
                agent_namespaces: String::new(),
                agent_namespaces_fix: String::new(),
                release_target: String::new(),
                update_channel: String::new(),
                update_auto: String::new(),
                update_auto_off: String::new(),
                process_run_id: String::new(),
                node_id: id.into(),
                hostname: id.into(),
                os: "linux".into(),
                build: "b".into(),
                binary: String::new(),
                retained_agent_runs: Vec::new(),
                confinement_sockets: String::new(),
                confinement_offline: String::new(),
            })
        };
        let mut v = View::default();
        v.apply(&ev("n1", 1, online("n1")));
        v.apply(&ev("n2", 1, online("n2")));
        v.apply(&ev("n1", 2, started("a")));
        assert!(v.agents["n1/a"].running);
        // n2 claims n1 started again: n1's agent is still running, and n2's own start counted for n2.
        v.apply(&ev("n2", 2, online("n1")));
        assert!(v.agents["n1/a"].running, "a forged start ended n1's agent");
        assert!(v.nodes["n1"].online);
        // n2 says goodbye for n1: n1 is still online; and for itself it counts.
        v.apply(&ev(
            "n2",
            3,
            Body::NodeOffline(NodeOffline {
                node_id: "n1".into(),
            }),
        ));
        assert!(v.nodes["n1"].online, "a forged goodbye took n1 offline");
        // n2 forgets n1's agent: only the hub may.
        let forget = |producer: &str, seq| {
            ev(
                producer,
                seq,
                Body::AgentForgotten(AgentForgotten {
                    agent_id: "n1/a".into(),
                }),
            )
        };
        v.apply(&forget("n2", 4));
        assert!(
            !v.agents["n1/a"].forgotten,
            "a node hid another node's agent"
        );
        v.apply(&forget(RESERVED_HUB_ID, 1));
        assert!(
            v.agents["n1/a"].forgotten,
            "the hub's own forget still works"
        );
        // A node's own goodbye still counts.
        v.apply(&ev(
            "n2",
            5,
            Body::NodeOffline(NodeOffline {
                node_id: "n2".into(),
            }),
        ));
        assert!(!v.nodes["n2"].online);
    }

    /// ADR-0115: what a window is sent and the view reads: an older node's id for a GitHub repository folded, every other event and
    /// id as it is (no copy).
    #[test]
    fn an_older_nodes_project_id_is_read_folded_and_nothing_else_is_touched() {
        let root = "0123456789abcdef0123456789abcdef01234567";
        let cased = ev(
            "old",
            1,
            Body::TaskDispatched(agora_protocol::v1::TaskDispatched {
                project_id: format!("github.com/O/R#{root}"),
                task_id: "t".into(),
                agent_id: "a".into(),
                ..Default::default()
            }),
        );
        let folded = fold_event(&cased).unwrap();
        assert!(matches!(
            &folded.body,
            Some(Body::TaskDispatched(d)) if d.project_id == format!("github.com/o/r#{root}") && d.task_id == "t"
        ));
        assert_eq!((folded.producer_id.as_str(), folded.seq), ("old", 1));
        assert!(fold_event(&folded).is_none());
        assert!(fold_event(&ev("old", 2, started("a"))).is_none());
        assert!(fold_event(&ev("old", 2, state("a", AgentState::Working, true))).is_none());
        let other = ev(
            "old",
            3,
            Body::CheckoutDiscovered(agora_protocol::v1::CheckoutDiscovered {
                project_id: format!("git.example.org/O/R#{root}"),
                ..Default::default()
            }),
        );
        assert!(fold_event(&other).is_none());
    }

    #[test]
    fn a_nodes_binary_off_path_is_kept_from_its_latest_start() {
        // ADR-0069: `NodeOnline.binary` is what the snapshot gives windows that connect later; a later start replaces it.
        let online = |binary: &str| {
            Body::NodeOnline(NodeOnline {
                missing_projects: Vec::new(),
                root_step_build: String::new(),
                root_step_command: String::new(),
                agent_namespaces: String::new(),
                agent_namespaces_fix: String::new(),
                release_target: String::new(),
                update_channel: String::new(),
                update_auto: String::new(),
                update_auto_off: String::new(),
                process_run_id: String::new(),
                node_id: "n1".into(),
                hostname: "laptop".into(),
                os: "windows".into(),
                build: "b".into(),
                binary: binary.into(),
                retained_agent_runs: Vec::new(),
                confinement_sockets: String::new(),
                confinement_offline: String::new(),
            })
        };
        let mut v = View::default();
        v.apply(&ev("n1", 1, online(r"C:\Users\a\Downloads\agora.exe")));
        assert_eq!(v.nodes["n1"].binary, r"C:\Users\a\Downloads\agora.exe");
        let snap = crate::server::snapshot_of(&v, 1);
        assert_eq!(snap.nodes[0].binary, r"C:\Users\a\Downloads\agora.exe");
        v.apply(&ev("n1", 2, online("")));
        assert_eq!(v.nodes["n1"].binary, "");
    }

    /// ADR-0019 Amendment A (t-645): a node's release target and update channel, from its latest start, reach the snapshot a window
    /// signs an update from; a word that is no target or channel is kept as nothing.
    #[test]
    fn a_nodes_release_target_and_update_channel_reach_the_snapshot() {
        let online = |target: &str, channel: &str| {
            Body::NodeOnline(NodeOnline {
                node_id: "n1".into(),
                build: "0.3.50".into(),
                release_target: target.into(),
                update_channel: channel.into(),
                ..Default::default()
            })
        };
        let mut v = View::default();
        v.apply(&ev("n1", 1, online("x86_64-unknown-linux-gnu", "preview")));
        let snap = crate::server::snapshot_of(&v, 1);
        assert_eq!(
            (
                snap.nodes[0].release_target.as_str(),
                snap.nodes[0].update_channel.as_str()
            ),
            ("x86_64-unknown-linux-gnu", "preview")
        );
        v.apply(&ev("n1", 2, online("x86_64/../etc", "nightly")));
        assert_eq!(
            (
                v.nodes["n1"].release_target.as_str(),
                v.nodes["n1"].update_channel.as_str()
            ),
            ("", "")
        );
        v.apply(&ev("n1", 3, online("aarch64-apple-darwin", "")));
        assert_eq!(
            (
                v.nodes["n1"].release_target.as_str(),
                v.nodes["n1"].update_channel.as_str()
            ),
            ("aarch64-apple-darwin", "")
        );
    }

    /// ADR-0019 Amendment A decision 4 (t-645 step 4): a node's `update.auto` and why it does nothing reach the snapshot from its latest
    /// start; a word that is not one of theirs is kept as nothing.
    #[test]
    fn a_nodes_update_auto_and_why_it_does_nothing_reach_the_snapshot() {
        let online = |auto: &str, off: &str| {
            Body::NodeOnline(NodeOnline {
                node_id: "n1".into(),
                build: "0.3.50".into(),
                update_auto: auto.into(),
                update_auto_off: off.into(),
                ..Default::default()
            })
        };
        let words = |v: &View| {
            let snap = crate::server::snapshot_of(v, 1);
            (
                snap.nodes[0].update_auto.clone(),
                snap.nodes[0].update_auto_off.clone(),
            )
        };
        let mut v = View::default();
        v.apply(&ev("n1", 1, online("preview", "channel")));
        assert_eq!(words(&v), ("preview".into(), "channel".into()));
        v.apply(&ev("n1", 2, online("stable", "")));
        assert_eq!(words(&v), ("stable".into(), String::new()));
        v.apply(&ev("n1", 3, online("always", "because")));
        assert_eq!(words(&v), (String::new(), String::new()));
        v.apply(&ev("n1", 4, online("off", "unreadable")));
        assert_eq!(words(&v), ("off".into(), "unreadable".into()));
    }

    #[test]
    fn an_interrupted_agent_stays_closed_until_it_starts_again_and_one_never_seen_is_listed() {
        let online = Body::NodeOnline(NodeOnline {
            missing_projects: Vec::new(),
            root_step_build: String::new(),
            root_step_command: String::new(),
            agent_namespaces: String::new(),
            agent_namespaces_fix: String::new(),
            release_target: String::new(),
            update_channel: String::new(),
            update_auto: String::new(),
            update_auto_off: String::new(),
            process_run_id: String::new(),
            node_id: "n1".into(),
            hostname: "laptop".into(),
            os: "linux".into(),
            build: "b".into(),
            binary: String::new(),
            retained_agent_runs: Vec::new(),
            confinement_sockets: String::new(),
            confinement_offline: String::new(),
        });
        let interrupted = |id: &str, resumable: bool| {
            Body::AgentInterrupted(AgentInterrupted {
                agent_id: id.into(),
                kind: "claude-code".into(),
                project_id: "p".into(),
                folder: "/work/a".into(),
                parent_agent_id: String::new(),
                resumable,
                started_at_ms: 1,
                interrupted_at_ms: 99,
                last_state: AgentState::Working as i32,
                still_running: false,
                parent_node_id: String::new(),
                parent_node_agent_id: String::new(),
                not_brought_back: String::new(),
                not_brought_back_code: String::new(),
                kept: 0,
            })
        };
        let mut v = View::default();
        v.apply(&ev("n1", 1, online.clone()));
        v.apply(&ev("n1", 2, started("a")));
        v.apply(&ev(
            "n1",
            3,
            Body::AgentUsageReported(AgentUsageReported {
                agent_id: "a".into(),
                input_tokens: 5,
                ..Default::default()
            }),
        ));
        // The node stops with the agent running and starts again.
        v.apply(&ev("n1", 4, online));
        v.apply(&ev("n1", 5, interrupted("a", true)));
        let a = &v.agents["n1/a"];
        assert!(!a.running);
        assert_eq!(a.state, AgentState::Done);
        assert_eq!(a.input_tokens, 5);
        assert_eq!(
            a.interrupted,
            Some(InterruptedView {
                resumable: true,
                at_ms: 99,
                folder: "/work/a".into(),
                ..Default::default()
            })
        );
        // Said again by a resync: still one agent, still interrupted.
        v.apply(&ev("n1", 6, interrupted("a", true)));
        assert_eq!(v.agents.len(), 1);
        // Resumed: its start clears it.
        v.apply(&ev("n1", 7, started("a")));
        assert!(v.agents["n1/a"].running && v.agents["n1/a"].interrupted.is_none());
        // One the hub never saw start (its store was reset) is listed from the event alone.
        v.apply(&ev("n1", 8, interrupted("b", false)));
        let b = &v.agents["n1/b"];
        assert!(!b.running && b.interrupted.as_ref().is_some_and(|i| !i.resumable));
        assert_eq!(
            (b.kind.as_str(), b.project_id.as_str()),
            ("claude-code", "p")
        );
        // ADR-0060 Amendment C: an ended agent its node offers to restart says so; its next start clears it, and a node that does not
        // say it offers nothing.
        let exited = |restartable: bool, resumable: bool| {
            Body::AgentExited(AgentExited {
                agent_id: "a".into(),
                exit_code: i32::MIN,
                restartable,
                resumable,
                paused: false,
                pause_id: String::new(),
            })
        };
        v.apply(&ev("n1", 9, exited(true, true)));
        assert_eq!(v.agents["n1/a"].restart, Some(true));
        v.apply(&ev("n1", 10, exited(true, false)));
        assert_eq!(v.agents["n1/a"].restart, Some(false));
        v.apply(&ev("n1", 11, exited(false, false)));
        assert_eq!(v.agents["n1/a"].restart, None);
        v.apply(&ev("n1", 12, exited(true, true)));
        v.apply(&ev("n1", 13, started("a")));
        assert_eq!(v.agents["n1/a"].restart, None);
    }

    /// t-577: an agent's confinement and the level a restart would apply reach the view from `AgentStarted`, a later
    /// `AgentStarted` (a take-up) replaces them, and a word Agora does not know is kept as nothing.
    #[test]
    fn an_agents_confinement_words_come_from_its_start_and_only_known_ones() {
        let start = |confinement: &str, next: &str| {
            Body::AgentStarted(agora_protocol::v1::AgentStarted {
                agent_id: "a1".into(),
                project_id: "p".into(),
                node_id: "n1".into(),
                kind: "k".into(),
                confinement: confinement.into(),
                confinement_on_restart: next.into(),
                ..Default::default()
            })
        };
        let mut v = View::default();
        v.apply(&ev("n1", 1, start("off", "worktree")));
        let a = &v.agents[&qualified("n1", "a1")];
        assert_eq!(
            (a.confinement.as_str(), a.confinement_on_restart.as_str()),
            ("off", "worktree")
        );
        v.apply(&ev("n1", 2, start("worktree-offline", "")));
        let a = &v.agents[&qualified("n1", "a1")];
        assert_eq!(
            (a.confinement.as_str(), a.confinement_on_restart.as_str()),
            ("worktree-offline", "")
        );
        v.apply(&ev("n1", 3, start("sandboxed!", "<b>")));
        let a = &v.agents[&qualified("n1", "a1")];
        assert_eq!(
            (a.confinement.as_str(), a.confinement_on_restart.as_str()),
            ("", "")
        );
    }

    /// t-606: a pending sign-in is kept as its node announced it, ends with its outcome, goes with the node's next start, at most
    /// sixteen per node, and a forgotten node's are not shown.
    #[test]
    fn pending_sign_ins_follow_their_node() {
        use agora_protocol::v1::{AgentSignInEnded, AgentSignInRequired, NodeOnline};
        let required = |id: &str| {
            Body::AgentSignInRequired(AgentSignInRequired {
                agent_id: id.into(),
                kind: "k".into(),
                project_id: "p".into(),
                ..Default::default()
            })
        };
        let mut v = View::default();
        v.apply(&ev("n2", 0, Body::NodeOnline(NodeOnline::default())));
        v.apply(&ev("n1", 1, required("agent-1")));
        v.apply(&ev("n1", 2, required("agent-2")));
        v.apply(&ev("n2", 1, required("agent-1")));
        v.apply(&ev("n1", 3, required("n2/agent-9")));
        assert_eq!(
            v.sign_ins.keys().cloned().collect::<Vec<_>>(),
            [
                qualified("n1", "agent-1"),
                qualified("n1", "agent-2"),
                qualified("n2", "agent-1")
            ]
        );
        v.apply(&ev(
            "n1",
            4,
            Body::AgentSignInEnded(AgentSignInEnded {
                agent_id: "agent-1".into(),
                ..Default::default()
            }),
        ));
        assert!(!v.sign_ins.contains_key(&qualified("n1", "agent-1")));
        v.apply(&ev("n1", 5, Body::NodeOnline(NodeOnline::default())));
        assert_eq!(
            v.sign_ins.keys().cloned().collect::<Vec<_>>(),
            [qualified("n2", "agent-1")]
        );
        for i in 0..20 {
            v.apply(&ev("n1", 10 + i, required(&format!("agent-{i}"))));
        }
        let n1 = v.sign_ins.keys().filter(|k| k.starts_with("n1/")).count();
        assert_eq!(n1, SIGN_INS_PER_NODE);
        v.nodes.get_mut("n2").unwrap().forgotten = true;
        assert!(!v.shown().sign_ins.keys().any(|k| k.starts_with("n2/")));
    }

    #[test]
    fn the_window_learns_which_machines_answer_a_workspace_clean_up() {
        let names: Vec<String> = [
            "directory.list",
            "workspaces.v1",
            "workspaces.selected.v1",
            "task.dispatch",
            "prompt.startup",
            "agents.install",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(
            published_capabilities(&names),
            [
                "agents.install",
                "prompt.startup",
                "task.dispatch",
                "workspaces.selected.v1",
                "workspaces.v1"
            ]
        );
    }

    /// ADR-0155 slice 2 and ADR-0156 slice 3 (t-3205 S7b): the window learns which machines keep the leader's permission and act on
    /// `move_on_quota`; the team word itself stays the hub's to offer in the Welcome. S8b: and which machines the shared board's
    /// hand-on can reach; the hub's own word for it is never a machine's.
    #[test]
    fn the_window_learns_which_machines_keep_the_leaders_permission() {
        let names: Vec<String> = [
            agora_protocol::handshake::TEAM_V1,
            agora_protocol::handshake::TEAM_LEADER_GIVE_V1,
            agora_protocol::handshake::TEAM_MOVE_ON_QUOTA_V1,
            agora_protocol::handshake::TASK_TRANSFER_V1,
            agora_protocol::handshake::TASK_TRANSFER_TARGET_V1,
            agora_protocol::handshake::TASK_TRANSFER_SHARED_V1,
            agora_protocol::handshake::TASK_DISPATCH_REF_V1,
            agora_protocol::handshake::BOARD_HISTORY_V1,
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(
            published_capabilities(&names),
            [
                "board.history.v1",
                "task.dispatch_ref.v1",
                "task.transfer.target.v1",
                "team.leader_give.v1",
                "team.move_on_quota.v1"
            ]
        );
    }

    /// ADR-0170 (t-6280): the window learns which machines keep agents' start grants, so it offers "Let agents start agents…" on their
    /// cards; it was left out of the published list, and no card ever offered it.
    #[test]
    fn the_window_learns_which_machines_keep_start_grants() {
        let names: Vec<String> = [
            "directory.list",
            agora_protocol::handshake::AGENT_START_GRANT_V1,
            agora_protocol::handshake::MESH_SPAWN_REMOTE,
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(published_capabilities(&names), ["agent.start_grant.v1"]);
    }

    /// ADR-0019 Amendment D (t-6297): the window learns which machines take a restart from it, so it offers "Restart Agora on this
    /// machine" on their cards only (the t-6280 lesson: a word left out of the published list is never offered).
    #[test]
    fn the_window_learns_which_machines_take_a_restart() {
        let names: Vec<String> = [
            "directory.list",
            agora_protocol::handshake::NODE_RESTART_V1,
            agora_protocol::handshake::HUB_RESTART_PLAIN_V1,
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(published_capabilities(&names), ["node.restart.v1"]);
    }

    /// ADR-0160 Amendment A decision 7 (t-6584 step 8): the window learns which machines keep their confined agents through a restart,
    /// so its restart and update dialogs count them as kept there only.
    #[test]
    fn the_window_learns_which_machines_keep_their_confined_agents() {
        let names: Vec<String> = [
            agora_protocol::handshake::NODE_HOLDER_CONFINED_V1,
            agora_protocol::handshake::NODE_RESTART_V1,
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(
            published_capabilities(&names),
            ["node.holder.confined.v1", "node.restart.v1"]
        );
    }

    /// ADR-0160 Amendment B (t-10836): the window also learns which machines keep their confined terminal agents only.
    #[test]
    fn the_window_learns_which_machines_keep_their_confined_terminals() {
        let names: Vec<String> = [
            agora_protocol::handshake::NODE_HOLDER_CONFINED_TERMINALS_V1,
            agora_protocol::handshake::NODE_RESTART_V1,
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(
            published_capabilities(&names),
            ["node.holder.confined_terminals.v1", "node.restart.v1"]
        );
    }

    /// t-15499: the window learns which machines have agents in a holder from an earlier version.
    #[test]
    fn the_window_learns_which_machines_have_an_older_keeper() {
        let names = [agora_protocol::handshake::NODE_KEEPER_OLDER_V1.to_string()];
        assert_eq!(published_capabilities(&names), ["node.keeper.older.v1"]);
    }

    /// ADR-0166 (t-5518, found by the Linux real-updater run): the window learns which machines run agents' own updaters, so Settings →
    /// Agents offers "Update agents on this machine"; it was left out of the published list, and no window ever showed it.
    #[test]
    fn the_window_learns_which_machines_run_agents_own_updaters() {
        let names: Vec<String> = [
            "directory.list",
            agora_protocol::handshake::AGENT_SELF_UPDATE_V1,
            agora_protocol::handshake::MESH_SPAWN_REMOTE,
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(published_capabilities(&names), ["agent.self_update.v1"]);
    }

    /// ADR-0172 (t-6009): the window learns which machines read GitHub through their own gh login.
    #[test]
    fn the_window_learns_which_machines_read_github_with_their_own_login() {
        let names: Vec<String> = [
            "directory.list",
            agora_protocol::handshake::GITHUB_GH_READ_V1,
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(
            published_capabilities(&names),
            [agora_protocol::handshake::GITHUB_GH_READ_V1]
        );
    }

    /// ADR-0163 (t-6186): the window learns which machines take the owner's edits of a card on their own board.
    #[test]
    fn the_window_learns_which_machines_take_edits_on_their_own_board() {
        let names: Vec<String> = [
            agora_protocol::handshake::BOARD_LOCAL_REVIEW_V1,
            agora_protocol::handshake::BOARD_STAGE_V1,
            agora_protocol::handshake::TASK_TRANSFER_V1,
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(
            published_capabilities(&names),
            [agora_protocol::handshake::BOARD_STAGE_V1]
        );
    }

    /// ADR-0163 (t-6381): the window learns which machines read a card on their own board for it, so it opens such a card's details.
    #[test]
    fn the_window_learns_which_machines_read_a_card_on_their_own_board() {
        let names: Vec<String> = [
            agora_protocol::handshake::BOARD_STAGE_V1,
            agora_protocol::handshake::TASK_READ_LOCAL_V1,
            agora_protocol::handshake::TASK_TRANSFER_V1,
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(
            published_capabilities(&names),
            [
                agora_protocol::handshake::BOARD_STAGE_V1,
                agora_protocol::handshake::TASK_READ_LOCAL_V1
            ]
        );
    }

    /// ADR-0171 (t-5890): the window learns which machines make a new folder and clone a repository, whatever else they offer.
    #[test]
    fn the_window_learns_which_machines_make_folders_and_clone() {
        let names: Vec<String> = [
            "directory.list",
            agora_protocol::handshake::GIT_CLONE_V1,
            agora_protocol::handshake::FILES_FOLDER_CREATE_V1,
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(
            published_capabilities(&names),
            ["files.folder_create.v1", "git.clone.v1"]
        );
    }

    /// ADR-0132: the published capabilities of a node's current link only: written after its `NodeLink { up }`, filtered to the
    /// published list, unknown again when that link ends or a newer one opens, and never from an older link's word.
    #[test]
    fn a_nodes_published_capabilities_are_its_current_links_only() {
        use agora_protocol::v1::{NodeCapabilities, NodeCapabilitiesChanged};
        let caps = |generation: u64, names: &[&str]| {
            Body::NodeCapabilitiesChanged(NodeCapabilitiesChanged {
                node_id: "n1".into(),
                generation,
                capabilities: Some(NodeCapabilities {
                    names: names.iter().map(|n| n.to_string()).collect(),
                }),
            })
        };
        let shown = |v: &View| {
            crate::server::snapshot_of(v, 0)
                .nodes
                .iter()
                .find(|n| n.node_id == "n1")
                .and_then(|n| n.capabilities.clone())
                .map(|c| c.names)
        };
        let mut v = View::default();
        v.apply(&ev(
            RESERVED_HUB_ID,
            1,
            link("n1", true, NodeLinkReason::Opened, 1, 1),
        ));
        assert_eq!(shown(&v), None, "not known before the word");
        v.apply(&ev(
            RESERVED_HUB_ID,
            2,
            caps(
                1,
                &[
                    "x.unpublished",
                    "task.dispatch",
                    "task.dispatch",
                    agora_protocol::handshake::AGENT_ATTACH_V1,
                ],
            ),
        ));
        assert_eq!(
            shown(&v),
            Some(vec![
                agora_protocol::handshake::AGENT_ATTACH_V1.to_string(),
                "task.dispatch".to_string()
            ])
        );
        // A node cannot say it for itself.
        let mut forged = View::default();
        forged.apply(&ev(
            RESERVED_HUB_ID,
            1,
            link("n1", true, NodeLinkReason::Opened, 1, 1),
        ));
        forged.apply(&ev("n1", 2, caps(1, &["task.dispatch"])));
        assert_eq!(shown(&forged), None);
        // A newer link knows nothing until its own word; the older link's word is not taken.
        v.apply(&ev(
            RESERVED_HUB_ID,
            3,
            link("n1", true, NodeLinkReason::Opened, 2, 3),
        ));
        assert_eq!(shown(&v), None);
        v.apply(&ev(RESERVED_HUB_ID, 4, caps(1, &["task.dispatch"])));
        assert_eq!(shown(&v), None, "an older link's word");
        v.apply(&ev(RESERVED_HUB_ID, 5, caps(2, &[])));
        assert_eq!(shown(&v), Some(Vec::new()), "known and empty");
        // The link ends: unknown.
        v.apply(&ev(
            RESERVED_HUB_ID,
            6,
            link("n1", false, NodeLinkReason::Closed, 2, 6),
        ));
        assert_eq!(shown(&v), None);
    }

    /// ADR-0019 Amendment A (t-645): a window learns that a machine takes updates (`node.update.v1` is published) and what an update
    /// is signed for, also when the node's own `NodeOnline` (buffered across its restart) arrives after the hub's word on its link.
    #[test]
    fn a_machine_that_takes_updates_is_published_with_its_target_and_channel() {
        use agora_protocol::v1::{NodeCapabilities, NodeCapabilitiesChanged};
        let mut v = View::default();
        v.apply(&ev(
            RESERVED_HUB_ID,
            1,
            link("n1", true, NodeLinkReason::Opened, 1, 1),
        ));
        v.apply(&ev(
            RESERVED_HUB_ID,
            2,
            Body::NodeCapabilitiesChanged(NodeCapabilitiesChanged {
                node_id: "n1".into(),
                generation: 1,
                capabilities: Some(NodeCapabilities {
                    names: vec![
                        "task.dispatch".into(),
                        agora_protocol::handshake::NODE_UPDATE_V1.into(),
                    ],
                }),
            }),
        ));
        v.apply(&ev(
            "n1",
            3,
            Body::NodeOnline(NodeOnline {
                node_id: "n1".into(),
                build: "0.3.50".into(),
                release_target: "x86_64-unknown-linux-gnu".into(),
                update_channel: "stable".into(),
                ..Default::default()
            }),
        ));
        let snap = crate::server::snapshot_of(&v, 3);
        let n = snap.nodes.iter().find(|n| n.node_id == "n1").unwrap();
        assert!(n.capabilities.as_ref().is_some_and(|c| c
            .names
            .iter()
            .any(|x| x == agora_protocol::handshake::NODE_UPDATE_V1)));
        assert_eq!(
            (n.release_target.as_str(), n.update_channel.as_str()),
            ("x86_64-unknown-linux-gnu", "stable")
        );
    }

    /// ADR-0041 Amendment C (t-3922, agora-ac): a new link knows nothing of how the machine gates typing until the node says it again
    /// there; the link's end keeps the last report as last known, and a stale link fact changes nothing.
    #[test]
    fn a_new_link_clears_the_typing_report_until_the_node_says_it_again() {
        let hub = RESERVED_HUB_ID;
        let typing = |mode: NodeTypingMode| {
            Body::NodeTyping(NodeTyping {
                mode: mode as i32,
                reason: String::new(),
            })
        };
        let of = |v: &View| {
            v.nodes
                .get("n1")
                .and_then(|n| n.typing.as_ref().map(NodeTyping::mode))
        };
        let mut v = View::default();
        v.apply(&ev(hub, 1, link("n1", true, NodeLinkReason::Opened, 1, 1)));
        v.apply(&ev("n1", 1, node_online("n1")));
        v.apply(&ev("n1", 2, typing(NodeTypingMode::Free)));
        assert_eq!(of(&v), Some(NodeTypingMode::Free));
        // The link ends: the last report stays, as last known.
        v.apply(&ev(hub, 2, link("n1", false, NodeLinkReason::Closed, 1, 2)));
        assert_eq!(of(&v), Some(NodeTypingMode::Free));
        // A new link: not known until the node says it again.
        v.apply(&ev(hub, 3, link("n1", true, NodeLinkReason::Opened, 2, 3)));
        assert_eq!(of(&v), None);
        v.apply(&ev("n1", 3, typing(NodeTypingMode::Free)));
        assert_eq!(of(&v), Some(NodeTypingMode::Free));
        // A fact about an older link, or a replaced one, changes nothing.
        v.apply(&ev(hub, 4, link("n1", true, NodeLinkReason::Opened, 1, 4)));
        v.apply(&ev(
            hub,
            5,
            link("n1", true, NodeLinkReason::Replaced, 2, 5),
        ));
        assert_eq!(of(&v), Some(NodeTypingMode::Free));
    }

    /// t-13685: a standby's report is kept while it is offline, cleared by a new link and by "no standby", never taken from another
    /// producer than the machine, and only a word of the hub's shape is kept as its reason.
    #[test]
    fn a_standbys_readiness_is_the_machines_own_and_ends_with_a_new_link() {
        use agora_protocol::v1::{StandbyReady, StandbyReadyChanged};
        let hub = RESERVED_HUB_ID;
        let says = |state: StandbyReady, reason: &str| {
            Body::StandbyReadyChanged(StandbyReadyChanged {
                state: state.into(),
                reason: reason.into(),
                checked_at_ms: 9,
            })
        };
        let of = |v: &View| {
            let said = v.nodes.get("n1").and_then(|n| n.standby_ready.clone());
            said.map(|s| (s.state(), s.reason, s.checked_at_ms))
        };
        let no = |reason: &str| Some((StandbyReady::No, reason.to_string(), 9));
        let yes = Some((StandbyReady::Yes, String::new(), 9));
        let mut v = View::default();
        v.apply(&ev(hub, 1, link("n1", true, NodeLinkReason::Opened, 1, 1)));
        v.apply(&ev("n1", 1, node_online("n1")));
        assert_eq!(of(&v), None);
        v.apply(&ev("n1", 2, says(StandbyReady::No, "no_commit")));
        assert_eq!(of(&v), no("no_commit"));
        v.apply(&ev("n1", 3, says(StandbyReady::No, "Run THIS now")));
        assert_eq!(of(&v), no(""));
        v.apply(&ev("n1", 4, says(StandbyReady::Yes, "folder")));
        assert_eq!(of(&v), yes);
        v.apply(&ev(hub, 2, says(StandbyReady::No, "link")));
        v.apply(&ev("ghost", 1, says(StandbyReady::No, "link")));
        assert_eq!(of(&v), yes, "another producer's word is not the machine's");
        v.apply(&ev(hub, 3, link("n1", false, NodeLinkReason::Closed, 1, 2)));
        assert_eq!(of(&v), yes, "last known");
        v.apply(&ev(hub, 4, link("n1", true, NodeLinkReason::Opened, 2, 3)));
        assert_eq!(of(&v), None, "a new link");
        v.apply(&ev("n1", 5, says(StandbyReady::Yes, "")));
        v.apply(&ev("n1", 6, says(StandbyReady::Unspecified, "")));
        assert_eq!(of(&v), None, "no standby any more");
    }

    fn link(node: &str, up: bool, reason: NodeLinkReason, generation: u64, heard: u64) -> Body {
        Body::NodeLink(NodeLink {
            node_id: node.into(),
            up,
            reason: reason as i32,
            generation,
            last_heard_ms: heard,
        })
    }

    fn node_online(node: &str) -> Body {
        Body::NodeOnline(NodeOnline {
            missing_projects: Vec::new(),
            root_step_build: String::new(),
            root_step_command: String::new(),
            agent_namespaces: String::new(),
            agent_namespaces_fix: String::new(),
            release_target: String::new(),
            update_channel: String::new(),
            update_auto: String::new(),
            update_auto_off: String::new(),
            process_run_id: String::new(),
            node_id: node.into(),
            hostname: "h".into(),
            os: "linux".into(),
            build: "b".into(),
            binary: String::new(),
            retained_agent_runs: Vec::new(),
            confinement_sockets: String::new(),
            confinement_offline: String::new(),
        })
    }

    /// ADR-0070: the hub's `NodeLink` decides `online`, a reconnect touches nothing the node runs, and "last seen" is when the hub
    /// last heard from it.
    #[test]
    fn a_link_that_goes_down_and_up_changes_presence_only() {
        let mut v = View::default();
        v.apply(&ev(
            "hub",
            1,
            link("n1", true, NodeLinkReason::Opened, 1, 5),
        ));
        v.apply(&ev("n1", 1, node_online("n1")));
        v.apply(&ev("n1", 2, started("a1")));
        assert!(v.nodes["n1"].online);
        v.apply(&ev(
            "hub",
            2,
            link("n1", false, NodeLinkReason::Silent, 1, 900),
        ));
        assert!(!v.nodes["n1"].online);
        assert_eq!(v.nodes["n1"].last_event_ms, 900);
        assert!(v.agents["n1/a1"].running, "offline is not finished");
        v.apply(&ev(
            "hub",
            3,
            link("n1", true, NodeLinkReason::Opened, 2, 2000),
        ));
        assert!(v.nodes["n1"].online);
        assert!(v.agents["n1/a1"].running, "a reconnect resets nothing");
        assert_eq!(v.nodes["n1"].link_generation, 2);
    }

    /// A late `up: false` about a connection that a newer one replaced never overrides the newer `up`.
    #[test]
    fn a_late_down_from_a_replaced_connection_is_ignored() {
        let mut v = View::default();
        v.apply(&ev(
            "hub",
            1,
            link("n1", true, NodeLinkReason::Opened, 1, 1),
        ));
        v.apply(&ev(
            "hub",
            2,
            link("n1", true, NodeLinkReason::Opened, 2, 2),
        ));
        v.apply(&ev(
            "hub",
            3,
            link("n1", false, NodeLinkReason::Closed, 1, 3),
        ));
        assert!(v.nodes["n1"].online, "stale generation");
        v.apply(&ev(
            "hub",
            4,
            link("n1", false, NodeLinkReason::Replaced, 2, 4),
        ));
        assert!(v.nodes["n1"].online, "replaced never means offline");
        v.apply(&ev(
            "hub",
            5,
            link("n1", false, NodeLinkReason::Closed, 2, 5),
        ));
        assert!(!v.nodes["n1"].online);
        // The time it was last heard still counts from any of them.
        assert_eq!(v.nodes["n1"].last_event_ms, 5);
    }

    /// Old data (an older hub wrote only `NodeOnline` / `NodeOffline`) and new facts mix: the latest presence fact by position wins.
    #[test]
    fn old_and_new_presence_facts_mix_and_the_latest_wins() {
        let mut v = View::default();
        // Old hub: online from the node's start, offline from the hub.
        v.apply(&ev("n1", 1, node_online("n1")));
        v.apply(&ev(
            "hub",
            1,
            Body::NodeOffline(NodeOffline {
                node_id: "n1".into(),
            }),
        ));
        assert!(!v.nodes["n1"].online);
        // The hub was upgraded: the next connection says up.
        v.apply(&ev(
            "hub",
            2,
            link("n1", true, NodeLinkReason::Opened, 1, 50),
        ));
        assert!(v.nodes["n1"].online);
        // A new hub also writes `NodeOffline` for older clients; it agrees with the `NodeLink` after it.
        v.apply(&ev(
            "hub",
            3,
            Body::NodeOffline(NodeOffline {
                node_id: "n1".into(),
            }),
        ));
        v.apply(&ev(
            "hub",
            4,
            link("n1", false, NodeLinkReason::Closed, 1, 60),
        ));
        assert!(!v.nodes["n1"].online);
        // A process start (the node's own `NodeOnline`) still says online, and resets what it ran (ADR-0055).
        v.apply(&ev("n1", 2, started("a1")));
        v.apply(&ev("n1", 3, node_online("n1")));
        assert!(v.nodes["n1"].online);
        assert!(!v.agents["n1/a1"].running);
    }

    /// Only the hub writes presence: a `NodeLink` that a node produced (the session refuses it too) changes nothing.
    #[test]
    fn a_node_cannot_claim_presence() {
        let mut v = View::default();
        v.apply(&ev(
            "evil",
            1,
            link("victim", true, NodeLinkReason::Opened, 9, 1),
        ));
        assert!(!v.nodes.contains_key("victim"));
        v.apply(&ev(
            "hub",
            1,
            link("victim", true, NodeLinkReason::Opened, 1, 1),
        ));
        v.apply(&ev(
            "evil",
            2,
            link("victim", false, NodeLinkReason::Closed, 1, 2),
        ));
        assert!(v.nodes["victim"].online);
    }

    #[test]
    fn node_lifecycle_and_resources() {
        let mut v = View::default();
        v.apply(&ev(
            "n1",
            1,
            Body::NodeOnline(NodeOnline {
                missing_projects: Vec::new(),
                root_step_build: String::new(),
                root_step_command: String::new(),
                agent_namespaces: String::new(),
                agent_namespaces_fix: String::new(),
                release_target: String::new(),
                update_channel: String::new(),
                update_auto: String::new(),
                update_auto_off: String::new(),
                process_run_id: String::new(),
                node_id: "n1".into(),
                hostname: "laptop".into(),
                os: "linux".into(),
                build: "b".into(),
                binary: String::new(),
                retained_agent_runs: Vec::new(),
                confinement_sockets: String::new(),
                confinement_offline: String::new(),
            }),
        ));
        v.apply(&ev(
            "n1",
            2,
            Body::NodeResources(NodeResources {
                node_id: "n1".into(),
                agents_running: 2,
                terminals_open: 3,
                memory_used_bytes: 9,
                ..Default::default()
            }),
        ));
        assert!(v.nodes["n1"].online);
        assert_eq!(v.nodes["n1"].agents_running, 2);
        assert_eq!(v.nodes["n1"].last_event_ms, 20);
        v.apply(&ev(
            "n1",
            3,
            Body::NodeOffline(NodeOffline {
                node_id: "n1".into(),
            }),
        ));
        assert!(!v.nodes["n1"].online);
    }

    #[test]
    fn a_node_that_starts_again_has_lost_its_agents_and_waiting_approvals() {
        let online = || {
            Body::NodeOnline(NodeOnline {
                missing_projects: Vec::new(),
                root_step_build: String::new(),
                root_step_command: String::new(),
                agent_namespaces: String::new(),
                agent_namespaces_fix: String::new(),
                release_target: String::new(),
                update_channel: String::new(),
                update_auto: String::new(),
                update_auto_off: String::new(),
                process_run_id: String::new(),
                node_id: "n1".into(),
                hostname: "laptop".into(),
                os: "linux".into(),
                build: "b".into(),
                binary: String::new(),
                retained_agent_runs: Vec::new(),
                confinement_sockets: String::new(),
                confinement_offline: String::new(),
            })
        };
        let mut v = View::default();
        v.apply(&ev("n1", 1, online()));
        v.apply(&ev("n1", 2, started("a")));
        v.apply(&ev(
            "n1",
            3,
            Body::ApprovalRequested(ApprovalRequested {
                approval_id: "x".into(),
                agent_id: "a".into(),
                action: "run_command".into(),
                detail: String::new(),
                expires_at_ms: 0,
                ..Default::default()
            }),
        ));
        assert_eq!(v.approvals.len(), 1);
        v.apply(&ev("n1", 4, online()));
        assert!(v.approvals.is_empty(), "the node forgot them");
        assert!(!v.agents["n1/a"].running);
        assert_eq!(v.agents["n1/a"].state, AgentState::Done);
    }

    /// ADR-0054: a node's resync announcement led by `NodeOnline` (a start the hub missed, ADR-0055) ends agents and terminals that
    /// went away inside the lost events, and keeps the ones still running with their current state, session, terminal and approval.
    #[test]
    fn a_resync_announcement_ends_what_went_away_and_keeps_what_still_runs() {
        let online = || {
            Body::NodeOnline(NodeOnline {
                missing_projects: Vec::new(),
                root_step_build: String::new(),
                root_step_command: String::new(),
                agent_namespaces: String::new(),
                agent_namespaces_fix: String::new(),
                release_target: String::new(),
                update_channel: String::new(),
                update_auto: String::new(),
                update_auto_off: String::new(),
                process_run_id: String::new(),
                node_id: "n1".into(),
                hostname: "laptop".into(),
                os: "linux".into(),
                build: "b".into(),
                binary: String::new(),
                retained_agent_runs: Vec::new(),
                confinement_sockets: String::new(),
                confinement_offline: String::new(),
            })
        };
        let terminal = |agent: &str| {
            Body::TerminalOpened(TerminalOpened {
                terminal_id: format!("t-{agent}"),
                node_id: "n1".into(),
                purpose: TerminalPurpose::Agent as i32,
                agent_id: agent.into(),
            })
        };
        let approval = |id: &str, agent: &str| {
            Body::ApprovalRequested(ApprovalRequested {
                approval_id: id.into(),
                agent_id: agent.into(),
                action: "run_command".into(),
                detail: String::new(),
                expires_at_ms: 0,
                ..Default::default()
            })
        };
        let mut v = View::default();
        // What the hub last heard: two agents with terminals, one waiting on an approval; another machine with its own.
        let before = [
            online(),
            started("gone"),
            terminal("gone"),
            approval("x", "gone"),
            started("kept"),
            terminal("kept"),
            state("kept", AgentState::Working, false),
        ];
        for (i, b) in before.into_iter().enumerate() {
            v.apply(&ev("n1", i as u64 + 1, b));
        }
        v.apply(&ev(
            "n2",
            1,
            Body::AgentStarted(AgentStarted {
                agent_id: "other".into(),
                node_id: "n2".into(),
                ..Default::default()
            }),
        ));
        v.apply(&ev("n2", 2, terminal("other")));
        // Lost: `gone` exited, `kept` went blocked and asked for an approval. The announcement says what is true now.
        let announcement = [
            online(),
            started("kept"),
            state("kept", AgentState::Blocked, false),
            Body::AgentSessionReported(AgentSessionReported {
                agent_id: "kept".into(),
                session_id: "s-1".into(),
            }),
            terminal("kept"),
            approval("y", "kept"),
        ];
        for (i, b) in announcement.into_iter().enumerate() {
            v.apply(&ev("n1", 50 + i as u64, b));
        }
        let gone = &v.agents["n1/gone"];
        assert!(!gone.running);
        assert_eq!(gone.state, AgentState::Done);
        let kept = &v.agents["n1/kept"];
        assert!(kept.running);
        assert_eq!(kept.state, AgentState::Blocked);
        assert_eq!(kept.session_id.as_deref(), Some("s-1"));
        assert_eq!(
            v.terminals.keys().collect::<Vec<_>>(),
            ["n1/t-kept", "n2/t-other"],
            "the ended agent's terminal is gone, the other machine's stays"
        );
        assert_eq!(v.approvals.keys().collect::<Vec<_>>(), ["n1/y"]);
        assert!(v.agents["n2/other"].running);
        assert_eq!(v.needs_attention(), ["n1/kept"]);
    }

    #[test]
    fn an_agents_options_context_and_own_cost_are_kept() {
        let mut v = View::default();
        v.apply(&ev("n1", 1, started("a")));
        let options = AgentSessionOptions {
            agent_id: "a".into(),
            modes: vec![SessionOption {
                id: "plan".into(),
                ..SessionOption::default()
            }],
            current_mode: "plan".into(),
            ..AgentSessionOptions::default()
        };
        v.apply(&ev("n1", 2, Body::AgentSessionOptions(options.clone())));
        let usage = |cost: Option<u64>, currency: &str, ctx: u64| {
            Body::AgentUsageReported(AgentUsageReported {
                agent_id: "a".into(),
                cost_micros: cost,
                currency: currency.into(),
                context_tokens: ctx,
                context_window: if ctx > 0 { 1000 } else { 0 },
                ..AgentUsageReported::default()
            })
        };
        v.apply(&ev("n1", 3, usage(Some(10), "USD", 100)));
        v.apply(&ev("n1", 4, usage(Some(5), "USD", 0)));
        let s = &v.agents["n1/a"].session;
        assert_eq!(s.options.as_ref(), Some(&options));
        assert_eq!(
            (s.context_tokens, s.context_window),
            (100, 1000),
            "a report without a level keeps the last one"
        );
        assert_eq!((s.cost_micros, s.currency.as_str()), (Some(15), "USD"));
        v.apply(&ev("n1", 5, usage(Some(7), "EUR", 0)));
        let s = &v.agents["n1/a"].session;
        assert_eq!(
            (s.cost_micros, s.currency.as_str()),
            (Some(7), "EUR"),
            "another currency starts again"
        );
    }

    #[test]
    fn the_last_config_and_commands_are_kept_bounded_and_dropped_with_the_agent() {
        let cfg = |n: usize| {
            Body::AgentSessionConfig(AgentSessionConfig {
                agent_id: "a".into(),
                options: (0..n)
                    .map(|i| SessionConfigOption {
                        id: format!("o{i}"),
                        ..SessionConfigOption::default()
                    })
                    .collect(),
            })
        };
        let cmds = |n: usize| {
            Body::AgentCommands(AgentCommands {
                agent_id: "a".into(),
                commands: (0..n)
                    .map(|i| AgentCommand {
                        name: format!("c{i}"),
                        ..AgentCommand::default()
                    })
                    .collect(),
            })
        };
        let mut v = View::default();
        v.apply(&ev("n1", 1, cfg(2))); // an agent the hub does not know: ignored
        assert!(v.session_replay().is_empty());
        v.apply(&ev("n1", 2, started("a")));
        v.apply(&ev("n1", 3, cfg(2)));
        v.apply(&ev("n1", 4, cfg(3)));
        v.apply(&ev("n1", 5, cmds(2)));
        let r = v.session_replay();
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].producer_id, "n1");
        match r[0].body.as_ref() {
            Some(Body::AgentSessionConfig(c)) => {
                assert_eq!(c.options.len(), 3, "the last report replaces")
            }
            other => panic!("{other:?}"),
        }
        // Over the caps: not kept, and what it replaced is gone too.
        v.apply(&ev("n1", 6, cfg(65)));
        v.apply(&ev("n1", 7, cmds(101)));
        assert!(v.session_replay().is_empty());
        v.apply(&ev("n1", 8, cfg(1)));
        // A repeated name (or one with a leading slash and another case) is kept once, the first.
        v.apply(&ev(
            "n1",
            9,
            Body::AgentCommands(AgentCommands {
                agent_id: "a".into(),
                commands: ["Dup", "/dup", "dup", "other"]
                    .iter()
                    .map(|n| AgentCommand {
                        name: (*n).into(),
                        ..AgentCommand::default()
                    })
                    .collect(),
            }),
        ));
        match v.session_replay().last().and_then(|e| e.body.as_ref()) {
            Some(Body::AgentCommands(c)) => assert_eq!(
                c.commands
                    .iter()
                    .map(|x| x.name.as_str())
                    .collect::<Vec<_>>(),
                ["Dup", "other"]
            ),
            other => panic!("{other:?}"),
        }
        v.apply(&ev("n1", 9, cmds(1)));
        assert_eq!(v.session_replay().len(), 2);
        v.apply(&ev(
            "n1",
            10,
            Body::AgentExited(AgentExited {
                agent_id: "a".into(),
                exit_code: 0,
                ..Default::default()
            }),
        ));
        assert!(v.session_replay().is_empty(), "dropped when the agent ends");
        assert!(v.agents["n1/a"].session.config.is_none());
        // A new run of the id starts empty.
        v.apply(&ev("n1", 11, started("a")));
        v.apply(&ev("n1", 12, cfg(1)));
        assert_eq!(v.session_replay().len(), 1);
        v.apply(&ev("n1", 13, started("a")));
        assert!(v.session_replay().is_empty());
    }

    #[test]
    fn a_helper_names_its_parent_by_hub_wide_key() {
        let mut v = View::default();
        v.apply(&ev("n1", 1, started("a")));
        let mut helper = started("b");
        if let Body::AgentStarted(s) = &mut helper {
            s.parent_agent_id = "a".into();
        }
        v.apply(&ev("n1", 2, helper));
        assert_eq!(v.agents["n1/b"].parent_agent_id, "n1/a");
        assert_eq!(v.agents["n1/a"].parent_agent_id, "");
    }

    /// ADR-0119 decision 10: a helper another machine asked for names its parent there, and no local parent.
    #[test]
    fn a_helper_from_another_machine_keeps_its_parents_machine() {
        let mut v = View::default();
        let mut s = match started("h") {
            Body::AgentStarted(s) => s,
            _ => unreachable!(),
        };
        s.parent_node_id = "mac".into();
        s.parent_node_agent_id = "agent-3".into();
        v.apply(&ev("n1", 1, Body::AgentStarted(s)));
        let a = &v.agents["n1/h"];
        assert_eq!(
            (
                a.parent_agent_id.as_str(),
                a.parent_node_id.as_str(),
                a.parent_node_agent_id.as_str()
            ),
            ("", "mac", "agent-3")
        );
    }

    #[test]
    fn agent_lifecycle_tracks_state_usage_and_exit() {
        let mut v = View::default();
        v.apply(&ev("n1", 1, started("a")));
        v.apply(&ev("n1", 2, state("a", AgentState::Working, true)));
        assert_eq!(v.agents["n1/a"].state, AgentState::Working);
        assert!(v.agents["n1/a"].reported);
        for _ in 0..2 {
            v.apply(&ev(
                "n1",
                3,
                Body::AgentUsageReported(AgentUsageReported {
                    agent_id: "a".into(),
                    model: "m".into(),
                    input_tokens: 5,
                    output_tokens: 7,
                    ..Default::default()
                }),
            ));
        }
        assert_eq!(
            (
                v.agents["n1/a"].input_tokens,
                v.agents["n1/a"].output_tokens
            ),
            (10, 14)
        );
        v.apply(&ev(
            "n1",
            4,
            Body::AgentExited(AgentExited {
                agent_id: "a".into(),
                exit_code: 3,
                ..Default::default()
            }),
        ));
        let a = &v.agents["n1/a"];
        assert!(!a.running);
        assert_eq!((a.exit_code, a.state), (Some(3), AgentState::Done));
    }

    /// ADR-0104 (#930): what a kept agent had used, as the hub summed it before its node restarted.
    fn used_before(v: &mut View, producer: &str, id: &str) {
        v.apply(&ev(producer, 1, started_again(producer, id, false)));
        v.apply(&ev(
            producer,
            2,
            Body::AgentSessionOptions(AgentSessionOptions {
                agent_id: id.into(),
                current_mode: "plan".into(),
                ..AgentSessionOptions::default()
            }),
        ));
        v.apply(&ev(
            producer,
            3,
            Body::AgentUsageReported(AgentUsageReported {
                agent_id: id.into(),
                model: "m".into(),
                input_tokens: 5,
                output_tokens: 7,
                cost_micros: Some(10),
                currency: "USD".into(),
                context_tokens: 100,
                context_window: 1000,
            }),
        ));
    }

    fn started_again(producer: &str, id: &str, same_process: bool) -> Body {
        let Body::AgentStarted(mut s) = started(id) else {
            unreachable!()
        };
        s.node_id = producer.into();
        s.same_process = same_process;
        Body::AgentStarted(s)
    }

    type Counters<'a> = (u64, u64, &'a str, u64, u64, Option<u64>, &'a str);

    fn counters(a: &AgentView) -> Counters<'_> {
        let s = &a.session;
        (
            a.input_tokens,
            a.output_tokens,
            a.model.as_str(),
            s.context_tokens,
            s.context_window,
            s.cost_micros,
            s.currency.as_str(),
        )
    }

    const KEPT: Counters<'static> = (5, 7, "m", 100, 1000, Some(10), "USD");
    const ZERO: Counters<'static> = (0, 0, "", 0, 0, None, "");

    /// ADR-0104 decision 2 (#930): a node that takes a kept agent up after its restart says `NodeOnline`, then the agent's
    /// `AgentStarted` with `same_process`. The hub keeps its tokens, model, context level and own cost (the cost report reads the same
    /// numbers), and what the node re-states (options, config, commands, always answers) starts again as for any start. Usage reported
    /// after the take-up adds to the kept totals. A view rebuilt from the log (a hub restart) has the same totals.
    #[test]
    fn a_kept_agent_taken_up_after_its_node_restarts_keeps_its_counters() {
        let online = Body::NodeOnline(NodeOnline {
            missing_projects: Vec::new(),
            root_step_build: String::new(),
            root_step_command: String::new(),
            agent_namespaces: String::new(),
            agent_namespaces_fix: String::new(),
            release_target: String::new(),
            update_channel: String::new(),
            update_auto: String::new(),
            update_auto_off: String::new(),
            process_run_id: String::new(),
            node_id: "n1".into(),
            hostname: "n1".into(),
            os: "linux".into(),
            build: "b".into(),
            binary: String::new(),
            retained_agent_runs: Vec::new(),
            confinement_sockets: String::new(),
            confinement_offline: String::new(),
        });
        let log = [
            ev("n1", 4, online),
            ev("n1", 5, started_again("n1", "a", true)),
            ev(
                "n1",
                6,
                Body::AgentUsageReported(AgentUsageReported {
                    agent_id: "a".into(),
                    input_tokens: 1,
                    output_tokens: 2,
                    cost_micros: Some(3),
                    currency: "USD".into(),
                    ..Default::default()
                }),
            ),
        ];
        let mut v = View::default();
        used_before(&mut v, "n1", "a");
        v.apply(&log[0]);
        assert!(!v.agents["n1/a"].running);
        v.apply(&log[1]);
        let a = &v.agents["n1/a"];
        assert!(a.running);
        assert_eq!(counters(a), KEPT);
        assert_eq!(a.session.options, None, "the node re-states its options");
        v.apply(&log[2]);
        assert_eq!(
            counters(&v.agents["n1/a"]),
            (6, 9, "m", 100, 1000, Some(13), "USD")
        );
        let mut rebuilt = View::default();
        used_before(&mut rebuilt, "n1", "a");
        for e in &log {
            rebuilt.apply(e);
        }
        assert_eq!(rebuilt.agents["n1/a"], v.agents["n1/a"]);
    }

    /// ADR-0104 decision 2: a resync re-states every running agent with `same_process`, and a hub that only missed events keeps their
    /// counters (no `NodeOnline` before it).
    #[test]
    fn a_resync_restatement_keeps_the_counters_of_an_agent_that_never_stopped() {
        let mut v = View::default();
        used_before(&mut v, "n1", "a");
        v.apply(&ev("n1", 9, started_again("n1", "a", true)));
        assert!(v.agents["n1/a"].running);
        assert_eq!(counters(&v.agents["n1/a"]), KEPT);
    }

    /// ADR-0104 decision 2: a new start, a resume or a restart after a crash of a reused id is a new process and starts again from 0,
    /// and so does every `AgentStarted` of a node that predates the field (absent reads as false). One that says `same_process`
    /// keeps only what the hub holds for that node's own agent: nothing for an id it never listed.
    #[test]
    fn a_new_process_under_a_reused_id_starts_its_counters_again() {
        let mut v = View::default();
        used_before(&mut v, "n1", "a");
        v.apply(&ev("n1", 4, started_again("n1", "a", false)));
        assert_eq!(counters(&v.agents["n1/a"]), ZERO);

        let mut v = View::default();
        v.apply(&ev("n1", 1, started_again("n1", "b", true)));
        assert_eq!(counters(&v.agents["n1/b"]), ZERO);
        assert!(v.agents["n1/b"].running);

        // Another node's agent of the same local id is another agent (T19): its counters are not taken.
        let mut v = View::default();
        used_before(&mut v, "n1", "a");
        v.apply(&ev("n2", 1, started_again("n2", "a", true)));
        assert_eq!(counters(&v.agents["n2/a"]), ZERO);
        assert_eq!(counters(&v.agents["n1/a"]), KEPT);
    }

    fn always(agent: &str, approval: &str, action: &str) -> Body {
        Body::AgentAlwaysAllowed(AgentAlwaysAllowed {
            agent_id: agent.into(),
            approval_id: approval.into(),
            action: action.into(),
            signer_device_id: "phone".into(),
            at_ms: 1,
        })
    }

    fn held(v: &View) -> Vec<String> {
        crate::server::snapshot_of(v, 0)
            .agents
            .into_iter()
            .find(|a| a.agent_id == "n1/a")
            .map(|a| a.always_allowed)
            .unwrap_or_default()
    }

    /// ADR-0101: the request's offer reaches the window's snapshot as the node said it.
    #[test]
    fn an_approvals_offer_is_relayed_into_the_snapshot() {
        let mut v = View::default();
        v.apply(&ev("n1", 1, started("a")));
        v.apply(&ev(
            "n1",
            2,
            Body::ApprovalRequested(ApprovalRequested {
                approval_id: "ap-1".into(),
                agent_id: "a".into(),
                action: "run_command".into(),
                detail: "git status".into(),
                expires_at_ms: 99,
                scopes: vec![ApprovalScope::Once as i32, ApprovalScope::Always as i32],
                always_label: "Always allow git".into(),
                always_option_id: "aa".into(),
                signed_detail: true,
            }),
        ));
        let snap = crate::server::snapshot_of(&v, 2);
        assert_eq!(snap.approvals.len(), 1);
        let a = &snap.approvals[0];
        assert_eq!(a.approval_id, "n1/ap-1");
        assert_eq!(a.action, "run_command");
        assert_eq!(a.detail, "git status");
        assert_eq!(a.expires_at_ms, 99);
        assert_eq!(a.requested_at_ms, 20);
        assert_eq!(a.agent_id, "n1/a");
        assert_eq!(
            a.scopes,
            vec![ApprovalScope::Once as i32, ApprovalScope::Always as i32]
        );
        assert_eq!(
            (a.always_label.as_str(), a.always_option_id.as_str()),
            ("Always allow git", "aa")
        );
        // ADR-0028 Amendment A: what the node verifies a single decision over reaches the window as it said it.
        assert!(a.signed_detail);
    }

    /// The waiting requests stand in the order they were asked, whatever their ids: a new one never comes before the one being read.
    #[test]
    fn waiting_requests_stand_oldest_first_in_the_snapshot() {
        let mut v = View::default();
        v.apply(&ev("n1", 1, started("a")));
        let order = |v: &View| -> Vec<String> {
            let s = crate::server::snapshot_of(v, 1);
            s.approvals.into_iter().map(|a| a.approval_id).collect()
        };
        for (seq, id, at_ms) in [
            (2, "z-first", 100),
            (3, "m-second", 200),
            (4, "a-third", 300),
            (5, "b-same-time", 300),
            (6, "0-no-time", 0),
        ] {
            let mut e = ev("n1", seq, asked(id));
            e.at_ms = at_ms;
            v.apply(&e);
            assert_eq!(order(&v)[0], "n1/z-first", "after {id}");
        }
        let all = [
            "n1/z-first",
            "n1/m-second",
            "n1/a-third",
            "n1/b-same-time",
            "n1/0-no-time",
        ];
        assert_eq!(order(&v), all);
        // The machine comes back and says them again, each with the time it was asked: the same order.
        v.apply(&ev(
            "n1",
            7,
            Body::NodeOnline(agora_protocol::v1::NodeOnline {
                node_id: "n1".into(),
                ..Default::default()
            }),
        ));
        assert!(order(&v).is_empty());
        for (seq, id, at_ms) in [
            (8, "a-third", 300),
            (9, "m-second", 200),
            (10, "z-first", 100),
        ] {
            let mut e = ev("n1", seq, asked(id));
            e.at_ms = at_ms;
            v.apply(&e);
        }
        assert_eq!(order(&v), all[..3]);
    }

    #[test]
    fn approval_cards_keep_each_machines_time_and_identity_after_replay() {
        let store = SqliteStore::open_in_memory().unwrap();
        let mut live = View::default();
        // Both machines chose the same local ids. One does not know the request time.
        for (index, mut event) in [
            ev("n1", 1, started("a")),
            ev("n2", 1, started("a")),
            ev("n2", 2, asked("same")),
            ev("n1", 2, asked("same")),
        ]
        .into_iter()
        .enumerate()
        {
            if event.producer_id == "n2" && event.seq == 2 {
                event.at_ms = 0;
            }
            store
                .append(
                    &event.producer_id,
                    event.seq,
                    event.at_ms,
                    &event.encode_to_vec(),
                )
                .unwrap();
            live.apply_at(index as u64 + 1, &event);
        }
        let (rebuilt, _) = View::rebuild(&store).unwrap();
        for view in [&live, &rebuilt] {
            let mut cards = crate::server::snapshot_of(view, 4).approvals;
            cards.sort_by(|a, b| a.approval_id.cmp(&b.approval_id));
            let expected = |node: &str, requested_at_ms| agora_protocol::v1::ApprovalSnapshot {
                approval_id: format!("{node}/same"),
                agent_id: format!("{node}/a"),
                action: "run_command".into(),
                requested_at_ms,
                ..Default::default()
            };
            assert_eq!(cards, [expected("n1", 20), expected("n2", 0)]);
        }
        live.apply(&ev("n1", 3, decided("same")));
        let remaining = crate::server::snapshot_of(&live, 5).approvals;
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].approval_id, "n2/same");
        assert_eq!(remaining[0].requested_at_ms, 0);
    }

    /// ADR-0094: what runs inside a plain terminal, from `AgentRunsInside`: kept for a running agent of the producer, only as a plain
    /// kind id; cleared by an empty kind, a start (the restated mark that follows brings it back), the end, an interruption and the
    /// node's start.
    #[test]
    fn what_runs_inside_a_terminal_is_kept_while_it_runs_and_cleared_with_its_process() {
        let inside = |agent: &str, kind: &str| {
            Body::AgentRunsInside(AgentRunsInside {
                agent_id: agent.into(),
                kind: kind.into(),
            })
        };
        let shown = |v: &View| {
            v.agents
                .get("n1/a")
                .map(|a| a.runs_inside.clone())
                .unwrap_or_default()
        };
        let mut v = View::default();
        v.apply(&ev("n1", 1, started("a")));
        v.apply(&ev("n1", 2, inside("a", "claude-code")));
        assert_eq!(shown(&v), "claude-code");
        // Not a plain kind id: not kept, the mark stays as it was.
        for bad in ["Claude", "claude code", "x\u{1b}[31m", &"k".repeat(65)] {
            v.apply(&ev("n1", 3, inside("a", bad)));
            assert_eq!(shown(&v), "claude-code", "{bad:?}");
        }
        // Another node cannot mark this agent.
        v.apply(&ev("n2", 4, inside("a", "codex")));
        assert_eq!(shown(&v), "claude-code");
        // An empty kind: the program ended.
        v.apply(&ev("n1", 5, inside("a", "")));
        assert_eq!(shown(&v), "");
        // A start clears; a restated mark brings it back.
        v.apply(&ev("n1", 6, inside("a", "codex")));
        v.apply(&ev("n1", 7, started("a")));
        assert_eq!(shown(&v), "");
        v.apply(&ev("n1", 8, inside("a", "codex")));
        assert_eq!(shown(&v), "codex");
        // The end clears, and an ended agent takes none.
        v.apply(&ev(
            "n1",
            9,
            Body::AgentExited(AgentExited {
                agent_id: "a".into(),
                exit_code: 0,
                ..Default::default()
            }),
        ));
        assert_eq!(shown(&v), "");
        v.apply(&ev("n1", 10, inside("a", "codex")));
        assert_eq!(shown(&v), "");
        // The node's start clears.
        v.apply(&ev("n1", 11, started("a")));
        v.apply(&ev("n1", 12, inside("a", "codex")));
        v.apply(&ev("n1", 13, node_online("n1")));
        assert_eq!(shown(&v), "");
        // An interruption clears.
        v.apply(&ev("n1", 14, started("a")));
        v.apply(&ev("n1", 15, inside("a", "codex")));
        v.apply(&ev(
            "n1",
            16,
            Body::AgentInterrupted(AgentInterrupted {
                agent_id: "a".into(),
                ..Default::default()
            }),
        ));
        assert_eq!(shown(&v), "");
    }

    /// t-11594: the browsers in an agent's tree, from its own machine only: at most four, one row for each id, gone with the browser, with
    /// the agent's process and at its next start; nothing the hub cannot show plainly.
    #[test]
    fn an_agents_browsers_are_kept_while_they_and_it_run() {
        use agora_protocol::v1::{BrowserGone, BrowserSeen};
        let seen = |id: &str, port: u32, origins: &str| {
            Body::BrowserSeen(BrowserSeen {
                agent_id: "a".into(),
                browser_id: id.into(),
                devtools_port: port,
                allow_origins: origins.into(),
                ..Default::default()
            })
        };
        let gone = |id: &str| {
            Body::BrowserGone(BrowserGone {
                agent_id: "a".into(),
                browser_id: id.into(),
            })
        };
        let shown = |v: &View| -> Vec<(String, u32, String)> {
            let of = |b: &BrowserSeen| {
                assert_eq!(b.agent_id, "n1/a", "as a snapshot names the agent");
                (
                    b.browser_id.clone(),
                    b.devtools_port,
                    b.allow_origins.clone(),
                )
            };
            v.agents["n1/a"].browsers.iter().map(of).collect()
        };
        let row = |id: &str, port: u32, origins: &str| (id.to_string(), port, origins.to_string());
        let mut v = View::default();
        v.apply(&ev("n1", 1, started("a")));
        v.apply(&ev("n1", 2, seen("b-1", 0, "")));
        v.apply(&ev("n1", 3, seen("b-1", 9222, "*")));
        assert_eq!(shown(&v), [row("b-1", 9222, "*")]);
        // Another machine's word, and what is no browser's shape.
        v.apply(&ev("n2", 4, gone("b-1")));
        v.apply(&ev("n1", 4, seen("", 1, "")));
        v.apply(&ev("n1", 5, seen("b 2", 1, "")));
        v.apply(&ev("n1", 6, seen(&"b".repeat(65), 1, "")));
        v.apply(&ev("n1", 7, seen("b-1", 70_000, "")));
        assert_eq!(shown(&v), [row("b-1", 9222, "*")]);
        // A list of origins it cannot show goes alone.
        v.apply(&ev("n1", 8, seen("b-1", 9222, "a b")));
        assert_eq!(shown(&v), [row("b-1", 9222, "")]);
        for (seq, id) in [(9, "b-2"), (10, "b-3"), (11, "b-4"), (12, "b-5")] {
            v.apply(&ev("n1", seq, seen(id, 0, "")));
        }
        assert_eq!(shown(&v).len(), AGENT_BROWSERS);
        v.apply(&ev("n1", 13, gone("b-1")));
        assert_eq!(shown(&v)[0].0, "b-2");
        // The end clears them, and an ended agent takes none.
        v.apply(&ev(
            "n1",
            14,
            Body::AgentExited(AgentExited {
                agent_id: "a".into(),
                ..Default::default()
            }),
        ));
        v.apply(&ev("n1", 15, seen("b-9", 0, "")));
        assert_eq!(shown(&v), []);
        // The machine's node starts again: nothing of the last run is left.
        v.apply(&ev("n1", 16, started("a")));
        v.apply(&ev("n1", 17, seen("b-1", 0, "")));
        v.apply(&ev("n1", 18, node_online("n1")));
        assert_eq!(shown(&v), []);
    }

    /// ADR-0197 step 3 (t-11275): what an agent uses, from `AgentResources`: kept for a running agent of the producer as
    /// `resources_kept` allows (a CPU share over all CPUs is refused whole; children that are too many, too long or not plain go),
    /// cleared with its process; another node cannot set it.
    #[test]
    fn an_agents_resources_are_kept_while_it_runs_and_bounded() {
        use agora_protocol::v1::{AgentResources, ChildProcess};
        let used = |agent: &str, cpu: u32, children: Vec<ChildProcess>| {
            Body::AgentResources(AgentResources {
                agent_id: agent.into(),
                cpu_permille: cpu,
                memory_bytes: 3 << 30,
                processes: 7,
                children,
                at_ms: 1_000,
                ..Default::default()
            })
        };
        let child = |name: &str| ChildProcess {
            name: name.into(),
            age_s: 30,
            cpu_permille: 100,
        };
        let shown = |v: &View| {
            v.agents
                .get("n1/a")
                .and_then(|a| a.resources.clone())
                .map(|r| (r.cpu_permille, r.children.len()))
        };
        let mut v = View::default();
        v.apply(&ev("n1", 1, started("a")));
        assert_eq!(shown(&v), None);
        v.apply(&ev(
            "n1",
            2,
            used("a", 250, vec![child("cargo"), child("rustc")]),
        ));
        assert_eq!(shown(&v), Some((250, 2)));
        // Another machine's word for the same id is not taken.
        v.apply(&ev("n2", 3, used("a", 900, Vec::new())));
        assert_eq!(shown(&v), Some((250, 2)), "another node's");
        // More than all the CPUs: refused whole, the last reading stays.
        v.apply(&ev("n1", 4, used("a", 1001, Vec::new())));
        assert_eq!(shown(&v), Some((250, 2)));
        // Children the hub cannot show plainly go; the figures stay.
        let long = "x".repeat(RESOURCE_CHILD_NAME + 1);
        for bad in [
            vec![child("a"), child("b"), child("c"), child("d")],
            vec![child(&long)],
            vec![child("")],
            vec![child("cargo\u{202e}gro")],
            vec![ChildProcess {
                cpu_permille: 1001,
                ..child("cargo")
            }],
        ] {
            v.apply(&ev("n1", 5, used("a", 300, bad.clone())));
            assert_eq!(shown(&v), Some((300, 0)), "{bad:?}");
        }
        let fitting = "x".repeat(RESOURCE_CHILD_NAME);
        v.apply(&ev("n1", 6, used("a", 300, vec![child(&fitting)])));
        assert_eq!(shown(&v), Some((300, 1)));
        // The end clears, and an ended agent takes none.
        v.apply(&ev(
            "n1",
            7,
            Body::AgentExited(AgentExited {
                agent_id: "a".into(),
                exit_code: 0,
                ..Default::default()
            }),
        ));
        assert_eq!(shown(&v), None);
        v.apply(&ev("n1", 8, used("a", 300, Vec::new())));
        assert_eq!(shown(&v), None, "a stopped agent");
        // A new run starts with none.
        v.apply(&ev("n1", 9, started("a")));
        assert_eq!(shown(&v), None);
    }

    /// ADR-0175 decision 6 (t-6332 slice C): how mail reaches an agent, from `AgentReachChanged`: kept for a running agent of the
    /// producer, in words only (anything else clears it), cleared with its process; another node cannot set it.
    #[test]
    fn an_agents_reach_is_kept_while_it_runs_in_words_only() {
        use agora_protocol::v1::AgentReachChanged;
        let reach = |agent: &str, reach: &str, reason: &str| {
            Body::AgentReachChanged(AgentReachChanged {
                agent_id: agent.into(),
                reach: reach.into(),
                reason: reason.into(),
            })
        };
        let shown = |v: &View| {
            v.agents
                .get("n1/a")
                .map(|a| (a.mesh_reach.clone(), a.mesh_reach_reason.clone()))
                .unwrap_or_default()
        };
        let none = (String::new(), String::new());
        let said = |r: &str, why: &str| (r.to_string(), why.to_string());
        let mut v = View::default();
        v.apply(&ev("n1", 1, started("a")));
        assert_eq!(shown(&v), none);
        v.apply(&ev("n1", 2, reach("a", "none", "no_mesh_tool")));
        assert_eq!(shown(&v), said("none", "no_mesh_tool"));
        v.apply(&ev("n2", 3, reach("a", "wake", "")));
        assert_eq!(shown(&v), said("none", "no_mesh_tool"), "another node's");
        v.apply(&ev("n1", 4, reach("a", "wake", "")));
        assert_eq!(shown(&v), said("wake", ""));
        for (r, why) in [
            ("Can't receive", ""),
            ("none", "no mesh tool"),
            ("", "no_mesh_tool"),
            (&"a".repeat(33)[..], ""),
        ] {
            v.apply(&ev("n1", 5, reach("a", "wake", "")));
            v.apply(&ev("n1", 6, reach("a", r, why)));
            assert_eq!(shown(&v), none, "{r:?} {why:?}");
        }
        // The end clears, and an ended agent takes none.
        v.apply(&ev("n1", 7, reach("a", "unread", "")));
        v.apply(&ev(
            "n1",
            8,
            Body::AgentExited(AgentExited {
                agent_id: "a".into(),
                exit_code: 0,
                ..Default::default()
            }),
        ));
        assert_eq!(shown(&v), none);
        v.apply(&ev("n1", 9, reach("a", "unread", "")));
        assert_eq!(shown(&v), none);
        // A start clears.
        v.apply(&ev("n1", 10, started("a")));
        v.apply(&ev("n1", 11, reach("a", "waiting", "")));
        v.apply(&ev("n1", 12, started("a")));
        assert_eq!(shown(&v), none);
    }

    /// t-6402 (ADR-0175 decision 6): `resume` is kept for a stopped agent of the producer only after its own end (`AgentExited`),
    /// only that word with no reason; any other word clears it, as do its next start and its node's start. Before any end (an agent
    /// its node's start stopped) it takes none.
    #[test]
    fn a_stopped_agent_keeps_resume_only_after_its_exit() {
        use agora_protocol::v1::AgentReachChanged;
        let reach = |reach: &str, reason: &str| {
            Body::AgentReachChanged(AgentReachChanged {
                agent_id: "a".into(),
                reach: reach.into(),
                reason: reason.into(),
            })
        };
        let exited = || {
            Body::AgentExited(AgentExited {
                agent_id: "a".into(),
                exit_code: 0,
                ..Default::default()
            })
        };
        let shown = |v: &View| {
            v.agents
                .get("n1/a")
                .map(|a| a.mesh_reach.clone())
                .unwrap_or_default()
        };
        let mut v = View::default();
        v.apply(&ev("n1", 1, started("a")));
        v.apply(&ev("n1", 2, reach("unread", "")));
        // Its node's start stops it without an end of its own: no `resume` then.
        v.apply(&ev("n1", 3, node_online("n1")));
        v.apply(&ev("n1", 4, reach("resume", "")));
        assert_eq!(shown(&v), "", "stopped by its node's start");
        // Its own end: the end clears what it had, then `resume` is kept.
        v.apply(&ev("n1", 5, started("a")));
        v.apply(&ev("n1", 6, reach("unread", "")));
        v.apply(&ev("n1", 7, exited()));
        assert_eq!(shown(&v), "");
        v.apply(&ev("n1", 8, reach("resume", "")));
        assert_eq!(shown(&v), "resume");
        // Another node's says nothing of it.
        v.apply(&ev("n2", 9, reach("", "")));
        assert_eq!(shown(&v), "resume", "another node's");
        // Any other word, a reason, or none clears it.
        for (r, why) in [
            ("unread", ""),
            ("resume", "no_mesh_tool"),
            ("", ""),
            ("Resume", ""),
        ] {
            v.apply(&ev("n1", 10, reach("resume", "")));
            assert_eq!(shown(&v), "resume");
            v.apply(&ev("n1", 11, reach(r, why)));
            assert_eq!(shown(&v), "", "{r:?} {why:?}");
        }
        // Its node's start clears it (the node says it again for each agent still dormant), and so does its next start.
        v.apply(&ev("n1", 12, reach("resume", "")));
        v.apply(&ev("n1", 13, node_online("n1")));
        assert_eq!(shown(&v), "");
        v.apply(&ev("n1", 14, reach("resume", "")));
        assert_eq!(shown(&v), "resume", "said again after its node's start");
        v.apply(&ev("n1", 15, started("a")));
        assert_eq!(shown(&v), "");
    }

    /// ADR-0147 Amendment A: an agent's unread Team chat count, from `AgentUnreadChanged`: kept for a running agent of the producer
    /// (with no time at a count of 0), cleared by its start, its end, its interruption and its node's start; an ended agent takes none.
    #[test]
    fn an_agents_unread_count_is_kept_while_it_runs_and_cleared_with_its_process() {
        let unread = |agent: &str, count: u32, oldest: u64| {
            Body::AgentUnreadChanged(AgentUnreadChanged {
                agent_id: agent.into(),
                count,
                oldest_at_ms: oldest,
                ..Default::default()
            })
        };
        let shown = |v: &View| {
            v.agents
                .get("n1/a")
                .map(|a| (a.unread_messages, a.unread_since_ms))
                .unwrap_or_default()
        };
        let mut v = View::default();
        v.apply(&ev("n1", 1, started("a")));
        assert_eq!(shown(&v), (0, 0));
        v.apply(&ev("n1", 2, unread("a", 2, 900)));
        assert_eq!(shown(&v), (2, 900));
        // Another node cannot set this agent's count.
        v.apply(&ev("n2", 3, unread("a", 7, 100)));
        assert_eq!(shown(&v), (2, 900));
        // A count of 0 carries no time, whatever was sent.
        v.apply(&ev("n1", 4, unread("a", 0, 900)));
        assert_eq!(shown(&v), (0, 0));
        // A start clears.
        v.apply(&ev("n1", 5, unread("a", 3, 950)));
        v.apply(&ev("n1", 6, started("a")));
        assert_eq!(shown(&v), (0, 0));
        // The end clears, and an ended agent takes none.
        v.apply(&ev("n1", 7, unread("a", 1, 990)));
        v.apply(&ev(
            "n1",
            8,
            Body::AgentExited(AgentExited {
                agent_id: "a".into(),
                exit_code: 0,
                ..Default::default()
            }),
        ));
        assert_eq!(shown(&v), (0, 0));
        v.apply(&ev("n1", 9, unread("a", 1, 990)));
        assert_eq!(shown(&v), (0, 0));
        // The node's start clears.
        v.apply(&ev("n1", 10, started("a")));
        v.apply(&ev("n1", 11, unread("a", 4, 1_000)));
        v.apply(&ev("n1", 12, node_online("n1")));
        assert_eq!(shown(&v), (0, 0));
        // An interruption clears.
        v.apply(&ev("n1", 13, started("a")));
        v.apply(&ev("n1", 14, unread("a", 5, 1_100)));
        assert_eq!(shown(&v), (5, 1_100));
        v.apply(&ev(
            "n1",
            15,
            Body::AgentInterrupted(AgentInterrupted {
                agent_id: "a".into(),
                ..Default::default()
            }),
        ));
        assert_eq!(shown(&v), (0, 0));
    }

    /// ADR-0205: the same stop said again with its reason changes the reason alone, whatever the agent's record holds; a forgotten agent
    /// stays forgotten, its next start clears the reason, and a refusal that comes after that start stops nothing.
    #[test]
    fn a_reason_said_after_the_interruption_changes_nothing_else() {
        let said = |at: u64, why: &str, code: &str| {
            Body::AgentInterrupted(AgentInterrupted {
                agent_id: "a".into(),
                kind: "claude-code".into(),
                folder: "/work/a".into(),
                resumable: true,
                interrupted_at_ms: at,
                not_brought_back: why.into(),
                not_brought_back_code: code.into(),
                ..Default::default()
            })
        };
        let why = |v: &View| {
            v.agents["n1/a"]
                .interrupted
                .as_ref()
                .map(|i| (i.not_brought_back.clone(), i.not_brought_back_code.clone()))
        };
        let reason = |w: &str, c: &str| Some((w.to_string(), c.to_string()));
        let mut v = View::default();
        // At its position in the log, as the hub applies it: `run_since` is one.
        let at = |v: &mut View, e: Event| v.apply_positioned(e.seq, &e);
        at(&mut v, ev("n1", 1, started("a")));
        at(&mut v, ev("n1", 2, node_online("n1")));
        at(&mut v, ev("n1", 3, said(99, "", "")));
        assert_eq!(why(&v), reason("", ""));
        let mut before = v.agents["n1/a"].clone();
        at(
            &mut v,
            ev("n1", 4, said(99, "refused", "agent.folder_changed")),
        );
        assert_eq!(why(&v), reason("refused", "agent.folder_changed"));
        before.interrupted = v.agents["n1/a"].interrupted.clone();
        assert_eq!(v.agents["n1/a"], before, "only the reason");
        // Another stop is a new interruption, with its own reason or none.
        at(&mut v, ev("n1", 5, said(200, "cooldown", "")));
        assert_eq!(why(&v), reason("cooldown", ""));
        assert_ne!(v.agents["n1/a"].run_since, before.run_since);
        at(
            &mut v,
            ev(
                RESERVED_HUB_ID,
                6,
                Body::AgentForgotten(agora_protocol::v1::AgentForgotten {
                    agent_id: "n1/a".into(),
                }),
            ),
        );
        at(
            &mut v,
            ev("n1", 7, said(200, "refused", "agent.folder_changed")),
        );
        assert!(v.agents["n1/a"].forgotten);
        at(&mut v, ev("n1", 8, started("a")));
        assert!(v.agents["n1/a"].interrupted.is_none());
        at(
            &mut v,
            ev("n1", 9, said(200, "refused", "agent.folder_changed")),
        );
        assert!(v.agents["n1/a"].running && v.agents["n1/a"].interrupted.is_none());
    }

    /// ADR-0147 Amendment B (t-3966): an unread count's keys are kept with it, bounded again (64, the count), and cleared with it.
    #[test]
    fn an_agents_unread_keys_are_kept_and_cleared_with_its_count() {
        let unread = |agent: &str, count: u32, keys: Vec<u64>| {
            Body::AgentUnreadChanged(AgentUnreadChanged {
                agent_id: agent.into(),
                count,
                oldest_at_ms: 900,
                keys,
                wake_reason: agora_protocol::v1::UnreadWakeReason::Busy as i32,
                wake_outcome: agora_protocol::v1::UnreadWakeOutcome::AcceptedWaiting as i32,
                wake_turn: agora_protocol::v1::UnreadWakeTurn::Started as i32,
                r#box: agora_protocol::v1::UnreadBox::HoldsText as i32,
            })
        };
        let keys = |v: &View| {
            v.agents
                .get("n1/a")
                .map(|a| (a.unread_messages, a.unread_keys.clone()))
                .unwrap_or_default()
        };
        let mut v = View::default();
        v.apply(&ev("n1", 1, started("a")));
        v.apply(&ev("n1", 2, unread("a", 3, vec![7, 8])));
        assert_eq!(keys(&v), (3, vec![7, 8]));
        assert_eq!(
            v.agents["n1/a"].unread_wake_reason,
            agora_protocol::v1::UnreadWakeReason::Busy as i32
        );
        // Another node cannot set them.
        v.apply(&ev("n2", 3, unread("a", 1, vec![9])));
        assert_eq!(keys(&v), (3, vec![7, 8]));
        // A count from a node that sends none replaces them with none.
        v.apply(&ev("n1", 4, unread("a", 2, Vec::new())));
        assert_eq!(keys(&v), (2, Vec::new()));
        // Never more than the count or 64, whatever a stored row holds.
        v.apply(&ev("n1", 5, unread("a", 1, vec![7, 8])));
        assert_eq!(keys(&v), (1, vec![7]));
        v.apply(&ev("n1", 6, unread("a", 70, (1..=70).collect())));
        assert_eq!(keys(&v).1.len(), 64);
        // The agent's next start, its node's start, its end and its interruption clear them.
        let ends = [
            started("a"),
            node_online("n1"),
            Body::AgentExited(AgentExited {
                agent_id: "a".into(),
                exit_code: 0,
                ..Default::default()
            }),
            Body::AgentInterrupted(AgentInterrupted {
                agent_id: "a".into(),
                ..Default::default()
            }),
        ];
        let mut seq = 7;
        for (n, end) in ends.into_iter().enumerate() {
            v.apply(&ev("n1", seq, started("a")));
            v.apply(&ev("n1", seq + 1, unread("a", 2, vec![7, 8])));
            assert_eq!(keys(&v), (2, vec![7, 8]), "{n}");
            assert_eq!(
                v.agents["n1/a"].unread_wake_outcome,
                agora_protocol::v1::UnreadWakeOutcome::AcceptedWaiting as i32
            );
            assert_eq!(
                v.agents["n1/a"].unread_wake_turn,
                agora_protocol::v1::UnreadWakeTurn::Started as i32
            );
            assert_eq!(
                v.agents["n1/a"].unread_box,
                agora_protocol::v1::UnreadBox::HoldsText as i32
            );
            v.apply(&ev("n1", seq + 2, end));
            assert_eq!(keys(&v), (0, Vec::new()), "{n}");
            assert_eq!(v.agents.get("n1/a").map_or(0, |a| a.unread_wake_outcome), 0);
            assert_eq!(v.agents.get("n1/a").map_or(0, |a| a.unread_wake_turn), 0);
            assert_eq!(v.agents.get("n1/a").map_or(0, |a| a.unread_box), 0);
            seq += 3;
        }
    }

    /// The Office state-time supplement (`AgentSnapshot.state_since_ms`): the time of the event that put the agent in its state. Its
    /// start sets it; a repeated state or a flip of `reported` keeps it; a change of state, its end, its node's start and its
    /// interruption move it, each only when the state changes.
    #[test]
    fn an_agents_state_time_moves_only_when_its_state_does() {
        let since = |v: &View| v.agents.get("n1/a").map(|a| (a.state, a.state_since_ms));
        let mut v = View::default();
        v.apply(&ev("n1", 1, started("a")));
        assert_eq!(since(&v), Some((AgentState::Idle, 10)));
        // The same state again, or only who reported it: the time stays.
        v.apply(&ev("n1", 2, state("a", AgentState::Idle, false)));
        v.apply(&ev("n1", 3, state("a", AgentState::Idle, true)));
        assert_eq!(since(&v), Some((AgentState::Idle, 10)));
        v.apply(&ev("n1", 4, state("a", AgentState::Blocked, true)));
        v.apply(&ev("n1", 5, state("a", AgentState::Blocked, false)));
        assert_eq!(since(&v), Some((AgentState::Blocked, 40)));
        // Another node cannot move it.
        v.apply(&ev("n2", 6, state("a", AgentState::Working, false)));
        assert_eq!(since(&v), Some((AgentState::Blocked, 40)));
        v.apply(&ev(
            "n1",
            7,
            Body::AgentExited(AgentExited {
                agent_id: "a".into(),
                exit_code: 0,
                ..Default::default()
            }),
        ));
        assert_eq!(since(&v), Some((AgentState::Done, 70)));
        // A new run starts the time again; its node's start ends it.
        v.apply(&ev("n1", 8, started("a")));
        v.apply(&ev("n1", 9, state("a", AgentState::Working, false)));
        assert_eq!(since(&v), Some((AgentState::Working, 90)));
        v.apply(&ev("n1", 10, node_online("n1")));
        assert_eq!(since(&v), Some((AgentState::Done, 100)));
        // An interruption of an agent already done keeps the time; one the hub never saw is dated by its event.
        v.apply(&ev(
            "n1",
            11,
            Body::AgentInterrupted(AgentInterrupted {
                agent_id: "a".into(),
                ..Default::default()
            }),
        ));
        assert_eq!(since(&v), Some((AgentState::Done, 100)));
        v.apply(&ev(
            "n1",
            12,
            Body::AgentInterrupted(AgentInterrupted {
                agent_id: "b".into(),
                ..Default::default()
            }),
        ));
        assert_eq!(v.agents.get("n1/b").map(|a| a.state_since_ms), Some(120));
        // A running agent's interruption moves it to done at the event's time.
        v.apply(&ev("n1", 13, started("a")));
        v.apply(&ev(
            "n1",
            14,
            Body::AgentInterrupted(AgentInterrupted {
                agent_id: "a".into(),
                ..Default::default()
            }),
        ));
        assert_eq!(since(&v), Some((AgentState::Done, 140)));
    }

    /// The state time across a node's resync: the node says the same run again (`AgentStarted` with its run id), which starts it at
    /// idle, then reports its state. The state it had keeps its time; an idle one keeps it at once; a new run starts again.
    #[test]
    fn a_resync_of_the_same_run_keeps_the_state_time() {
        let run = |id: &str, byte: u8| {
            let Body::AgentStarted(mut s) = started(id) else {
                unreachable!("started() builds an AgentStarted")
            };
            s.run_id = vec![byte; 16];
            Body::AgentStarted(s)
        };
        let since = |v: &View, id: &str| v.agents.get(id).map(|a| (a.state, a.state_since_ms));
        let mut v = View::default();
        v.apply(&ev("n1", 1, run("a", 7)));
        v.apply(&ev("n1", 2, state("a", AgentState::Blocked, true)));
        v.apply(&ev("n1", 3, run("b", 8)));
        assert_eq!(since(&v, "n1/a"), Some((AgentState::Blocked, 20)));
        // The resync: both runs said again, then a's state reported back.
        v.apply(&ev("n1", 5, run("a", 7)));
        v.apply(&ev("n1", 6, run("b", 8)));
        assert_eq!(since(&v, "n1/b"), Some((AgentState::Idle, 30)));
        v.apply(&ev("n1", 7, state("a", AgentState::Blocked, true)));
        assert_eq!(since(&v, "n1/a"), Some((AgentState::Blocked, 20)));
        // Only the next report restores it: a later change is a change.
        v.apply(&ev("n1", 8, state("a", AgentState::Working, true)));
        assert_eq!(since(&v, "n1/a"), Some((AgentState::Working, 80)));
        // Said again in another state than it reports back: the report is a change at its own time.
        v.apply(&ev("n1", 9, run("a", 7)));
        v.apply(&ev("n1", 10, state("a", AgentState::Blocked, true)));
        assert_eq!(since(&v, "n1/a"), Some((AgentState::Blocked, 100)));
        // A new run starts again.
        v.apply(&ev("n1", 11, run("b", 9)));
        assert_eq!(since(&v, "n1/b"), Some((AgentState::Idle, 110)));
    }

    /// ADR-0101: an agent's always answers, from `AgentAlwaysAllowed` (a repeat of one changes nothing, at most 16, newest kept),
    /// cleared when it ends or starts again; a resync that says its start again and then its answers keeps them.
    #[test]
    fn an_agents_always_answers_are_derived_and_cleared_with_its_process() {
        let mut v = View::default();
        v.apply(&ev("n1", 1, started("a")));
        v.apply(&ev("n1", 2, always("a", "ap-1", "run_command")));
        v.apply(&ev("n1", 3, always("a", "ap-1", "run_command")));
        v.apply(&ev("n1", 4, always("a", "ap-2", "write_file")));
        assert_eq!(held(&v), ["run_command", "write_file"]);
        // Another node cannot add to this agent (its events name its own agents).
        v.apply(&ev("n2", 5, always("a", "ap-3", "rm -rf")));
        assert_eq!(held(&v), ["run_command", "write_file"]);
        // Bounded: the newest 16.
        for i in 0..20 {
            v.apply(&ev(
                "n1",
                10 + i,
                always("a", &format!("x-{i}"), &format!("act-{i}")),
            ));
        }
        let h = held(&v);
        assert_eq!(h.len(), MAX_ALWAYS_ALLOWED);
        assert_eq!(h.first().map(String::as_str), Some("act-4"));
        assert_eq!(h.last().map(String::as_str), Some("act-19"));
        // A start (a new process, or a resync's restatement) clears; the restated answers that follow bring them back.
        v.apply(&ev("n1", 40, started("a")));
        assert!(held(&v).is_empty());
        v.apply(&ev("n1", 41, always("a", "ap-1", "run_command")));
        assert_eq!(held(&v), ["run_command"]);
        // The end clears, and an ended agent takes none.
        v.apply(&ev(
            "n1",
            42,
            Body::AgentExited(AgentExited {
                agent_id: "a".into(),
                exit_code: 0,
                ..Default::default()
            }),
        ));
        assert!(held(&v).is_empty());
        v.apply(&ev("n1", 43, always("a", "ap-9", "late")));
        assert!(held(&v).is_empty());
        // A node's start (its agents died with it) clears too.
        v.apply(&ev("n1", 47, started("a")));
        v.apply(&ev("n1", 48, always("a", "ap-1", "run_command")));
        v.apply(&ev("n1", 49, node_online("n1")));
        assert!(held(&v).is_empty());
        // An interruption clears too (a resumed agent's answers are not replayed).
        v.apply(&ev("n1", 44, started("a")));
        v.apply(&ev("n1", 45, always("a", "ap-1", "run_command")));
        v.apply(&ev(
            "n1",
            46,
            Body::AgentInterrupted(AgentInterrupted {
                agent_id: "a".into(),
                ..Default::default()
            }),
        ));
        assert!(held(&v).is_empty());
    }

    #[test]
    fn events_for_unknown_entities_are_ignored_not_fatal() {
        let mut v = View::default();
        v.apply(&ev("n1", 1, state("ghost", AgentState::Blocked, false)));
        v.apply(&ev(
            "n1",
            2,
            Body::GitStatusChanged(GitStatusChanged {
                worktree_id: "nope".into(),
                ..Default::default()
            }),
        ));
        v.apply(&Event::default());
        // The ghost's state is held for a start that may follow (`View::early`), shown nowhere until then.
        assert_eq!(v.early.keys().collect::<Vec<_>>(), ["n1/ghost"]);
        v.early = Arc::default();
        assert_eq!(v, View::default());
    }

    /// F2452 (t-2866): a start whose id the hub could not key or read back, stored before ingest blanked such starts, lists no agent.
    #[test]
    fn a_start_with_an_unreadable_agent_id_lists_no_agent() {
        let mut v = View::default();
        let long = "a".repeat(agora_protocol::MAX_RETAINED_AGENT_ID_BYTES + 1);
        for (seq, id) in [
            (1, ""),
            (2, "other/agent-1"),
            (3, long.as_str()),
            (4, "agent\u{1b}1"),
        ] {
            v.apply(&ev("n1", seq, started(id)));
        }
        assert!(
            v.agents.is_empty(),
            "{:?}",
            v.agents.keys().collect::<Vec<_>>()
        );
        v.apply(&ev("n1", 5, started("agent-1")));
        assert!(v.agents.contains_key("n1/agent-1"));
    }

    #[test]
    fn attention_lists_blocked_agents_and_agents_with_pending_approvals() {
        let mut v = View::default();
        for id in ["a", "b", "c"] {
            v.apply(&ev("n1", 1, started(id)));
        }
        v.apply(&ev("n1", 2, state("a", AgentState::Blocked, false)));
        v.apply(&ev(
            "n1",
            3,
            Body::ApprovalRequested(ApprovalRequested {
                approval_id: "x".into(),
                agent_id: "b".into(),
                action: "run_command".into(),
                detail: "rm".into(),
                expires_at_ms: 0,
                ..Default::default()
            }),
        ));
        assert_eq!(v.needs_attention(), ["n1/a", "n1/b"]);
        v.apply(&ev(
            "n1",
            4,
            Body::ApprovalResolved(ApprovalResolved {
                approval_id: "x".into(),
                approved: true,
                signer_device_id: "d".into(),
                helper_grant: 0,
                helpers_may_start: false,
                ..Default::default()
            }),
        ));
        assert_eq!(v.needs_attention(), ["n1/a"]);
    }

    fn asked(id: &str) -> Body {
        Body::ApprovalRequested(ApprovalRequested {
            approval_id: id.into(),
            agent_id: "a".into(),
            action: "run_command".into(),
            ..Default::default()
        })
    }

    fn decided(id: &str) -> Body {
        Body::ApprovalResolved(ApprovalResolved {
            approval_id: id.into(),
            approved: true,
            signer_device_id: "d".into(),
            ..Default::default()
        })
    }

    /// #1150 (reviews of #1216 and #1223): a node can record a request after its decision (a re-announcement that copied it before
    /// the decision, or a request recorded after it was queued and decided). Its card never comes back, live or rebuilt from the log;
    /// the same id from another machine is another request, and the ids remembered are bounded per machine.
    #[test]
    fn a_request_stated_after_its_decision_brings_no_card_back() {
        let store = SqliteStore::open_in_memory().unwrap();
        let mut live = View::default();
        let mut events = vec![
            ev("n1", 1, started("a")),
            ev("n1", 2, asked("x")),
            ev("n1", 3, decided("x")),
            ev("n1", 4, asked("x")),
            ev("n2", 1, decided("y")),
            ev("n1", 5, asked("y")),
        ];
        // A decision the node says again (an announcement restates recent ones) is remembered once.
        let first = RESOLVED_APPROVALS_KEPT as u64;
        for i in 0..first {
            events.push(ev("n1", 6 + i, decided(&format!("r-{i}"))));
        }
        events.push(ev("n1", 6 + first, decided("r-0")));
        events.push(ev("n1", 7 + first, asked("r-0")));
        for (index, e) in events.iter().enumerate() {
            store
                .append(&e.producer_id, e.seq, e.at_ms, &e.encode_to_vec())
                .unwrap();
            live.apply_at(index as u64 + 1, e);
        }
        assert_eq!(
            live.approvals.keys().collect::<Vec<_>>(),
            ["n1/y"],
            "only the request no decision of its machine answered"
        );
        assert_eq!(live.resolved_approvals["n1"].len(), RESOLVED_APPROVALS_KEPT);
        assert_eq!(live.resolved_approvals["n2"].len(), 1);
        let (rebuilt, _) = View::rebuild(&store).unwrap();
        assert_eq!(rebuilt, live);
        // Past the bound, the oldest decision is forgotten first (`x` went when `r-0`..`r-{N-1}` came).
        let mut v = live.clone();
        v.apply(&ev("n1", 8 + first, decided("one-more")));
        assert_eq!(v.resolved_approvals["n1"].len(), RESOLVED_APPROVALS_KEPT);
        v.apply(&ev("n1", 9 + first, asked("r-0")));
        assert!(v.approvals.contains_key("n1/r-0"), "r-0 was the oldest");
        v.apply(&ev("n1", 10 + first, asked("r-1")));
        assert!(!v.approvals.contains_key("n1/r-1"));
        // Review of #1234: a forgotten machine's decisions are not kept for it; only the hub can forget one.
        let forgot = |node: &str| {
            Body::NodeForgotten(NodeForgotten {
                node_id: node.into(),
                refused_return: false,
            })
        };
        v.apply(&ev("n1", 11 + first, forgot("n2")));
        assert!(v.resolved_approvals.contains_key("n2"));
        v.apply(&ev(RESERVED_HUB_ID, 1, forgot("n2")));
        assert!(!v.resolved_approvals.contains_key("n2"));
        assert!(v.resolved_approvals.contains_key("n1"));
    }

    #[test]
    fn terminals_and_worktrees_come_and_go() {
        let mut v = View::default();
        v.apply(&ev(
            "n1",
            1,
            Body::TerminalOpened(TerminalOpened {
                terminal_id: "t".into(),
                node_id: "n1".into(),
                purpose: 0,
                agent_id: "a".into(),
            }),
        ));
        v.apply(&ev(
            "n1",
            2,
            Body::TerminalTitleChanged(TerminalTitleChanged {
                terminal_id: "t".into(),
                title: "vim".into(),
            }),
        ));
        assert_eq!(v.terminals["n1/t"].title, "vim");
        v.apply(&ev(
            "n1",
            3,
            Body::TerminalClosed(TerminalClosed {
                terminal_id: "t".into(),
            }),
        ));
        assert!(v.terminals.is_empty());
        v.apply(&ev(
            "n1",
            4,
            Body::WorktreeCreated(WorktreeCreated {
                worktree_id: "w".into(),
                checkout_id: "c".into(),
                path: "/x".into(),
                branch: "agent/a".into(),
            }),
        ));
        v.apply(&ev(
            "n1",
            5,
            Body::GitStatusChanged(GitStatusChanged {
                worktree_id: "w".into(),
                files_changed: 2,
                insertions: 3,
                deletions: 1,
                head_commit: "abc".into(),
            }),
        ));
        assert_eq!(v.worktrees["n1/w"].files_changed, 2);
        v.apply(&ev(
            "n1",
            6,
            Body::WorktreeRemoved(WorktreeRemoved {
                worktree_id: "w".into(),
            }),
        ));
        assert!(v.worktrees.is_empty());
    }

    #[test]
    fn the_same_local_ids_on_two_machines_do_not_collide() {
        let mut v = View::default();
        for node in ["laptop", "server"] {
            v.apply(&ev(node, 1, started("agent-1")));
            v.apply(&ev(
                node,
                2,
                Body::WorktreeCreated(WorktreeCreated {
                    worktree_id: "w".into(),
                    checkout_id: "c".into(),
                    path: "/work".into(),
                    branch: "agent/x".into(),
                }),
            ));
        }
        v.apply(&ev(
            "laptop",
            3,
            state("agent-1", AgentState::Blocked, false),
        ));
        assert_eq!(v.agents.len(), 2);
        assert_eq!(v.worktrees.len(), 2);
        assert_eq!(v.agents["laptop/agent-1"].state, AgentState::Blocked);
        assert_eq!(v.agents["server/agent-1"].state, AgentState::Idle);
        assert_eq!(v.needs_attention(), ["laptop/agent-1"]);
        assert_eq!(split_key("laptop/agent-1"), Some(("laptop", "agent-1")));
    }

    #[test]
    fn rebuild_from_the_store_equals_applying_live() {
        let store = SqliteStore::open_in_memory().unwrap();
        let mut live = View::default();
        let events = [
            ev("n1", 1, started("a")),
            ev("n1", 2, state("a", AgentState::Working, true)),
            // The machine's own start (the shared fixture names n1): no refused record, so the barrier stays down.
            ev("n2", 1, {
                let Body::AgentStarted(mut s) = started("b") else {
                    unreachable!()
                };
                s.node_id = "n2".into();
                Body::AgentStarted(s)
            }),
        ];
        for (index, e) in events.iter().enumerate() {
            store
                .append(&e.producer_id, e.seq, e.at_ms, &e.encode_to_vec())
                .unwrap();
            live.apply_at(index as u64 + 1, e);
        }
        // A payload from the future that does not decode must not break the rebuild.
        store.append("n3", 1, 0, &[0xff, 0xff]).unwrap();
        let (rebuilt, pos) = View::rebuild(&store).unwrap();
        assert_eq!(rebuilt, live);
        assert_eq!(pos, 4);
    }

    #[test]
    fn board_events_fill_the_view_and_the_snapshot_and_a_rebuilt_view_has_them_too() {
        let mut v = View::default();
        let task = |id: &str, owner: &str, done: bool| {
            Body::TaskChanged(TaskChanged {
                task_id: id.into(),
                project_id: "p".into(),
                title: "t".into(),
                claimed_by_agent_id: owner.into(),
                done,
                owner_redacted: false,
                flow_run: None,
                reviews: None,
            })
        };
        // The hub's events carry `<node>/<agent>`; a node's own carry its local ids.
        v.apply(&ev("hub", 1, task("t-1", "alpha/a1", false)));
        v.apply(&ev("beta", 1, task("t-9", "b1", false)));
        v.apply(&ev("hub", 2, task("t-1", "alpha/a1", true)));
        v.apply(&ev(
            "hub",
            3,
            Body::LeaseGranted(LeaseGranted {
                agent_id: "alpha/a1".into(),
                path: "src/x".into(),
                expires_at_ms: 99,
            }),
        ));
        v.apply(&ev(
            "hub",
            4,
            Body::LeaseGranted(LeaseGranted {
                agent_id: "alpha/a1".into(),
                path: "src/y".into(),
                expires_at_ms: 99,
            }),
        ));
        v.apply(&ev(
            "hub",
            5,
            Body::LeaseReleased(LeaseReleased {
                agent_id: "alpha/a1".into(),
                path: "src/y".into(),
            }),
        ));
        assert_eq!(v.tasks["p/t-1"].owner, "alpha/a1");
        assert!(v.tasks["p/t-1"].done);
        assert_eq!(v.tasks["p/t-9"].owner, "beta/b1");
        let snap = crate::server::snapshot_of(&v, 7);
        assert_eq!(snap.tasks.len(), 2);
        assert_eq!(snap.leases.len(), 1);
        assert_eq!(snap.leases[0].path, "src/x");
        assert!(snap.tasks.iter().any(|t| t.task_id == "t-1" && t.done));
    }

    #[test]
    fn case_lease_events_share_one_projection_row() {
        let mut v = View::default();
        for (sequence, path) in [(1, "Src/Σ.rs"), (2, "src/ς.rs")] {
            v.apply(&ev(
                "hub",
                sequence,
                Body::LeaseGranted(LeaseGranted {
                    agent_id: "alpha/a1".into(),
                    path: path.into(),
                    expires_at_ms: 99 + sequence,
                }),
            ));
        }
        let snap = crate::server::snapshot_of(&v, 3);
        assert_eq!(snap.leases.len(), 1);
        assert_eq!(snap.leases[0].path, "src/ς.rs");
        v.apply(&ev(
            "hub",
            3,
            Body::LeaseReleased(LeaseReleased {
                agent_id: "alpha/a1".into(),
                path: "SRC/σ.rs".into(),
            }),
        ));
        assert!(crate::server::snapshot_of(&v, 4).leases.is_empty());
    }

    /// ADR-0103 test helpers: a view fed with positions, as the hub's publish and rebuild feed it.
    struct Fed {
        view: View,
        pos: u64,
    }

    impl Fed {
        fn new() -> Self {
            Self {
                view: View::default(),
                pos: 0,
            }
        }

        fn push(&mut self, e: Event) -> u64 {
            self.pos += 1;
            self.view.apply_at(self.pos, &e);
            self.pos
        }

        fn agent(&mut self, node: &str, id: &str, project: &str) {
            self.push(ev(
                node,
                1,
                Body::AgentStarted(AgentStarted {
                    agent_id: id.into(),
                    project_id: project.into(),
                    node_id: node.into(),
                    kind: "k".into(),
                    ..AgentStarted::default()
                }),
            ));
        }

        fn say(&mut self, node: &str, from: &str, to: &str, body: &str) -> u64 {
            self.push(message(node, from, to, body))
        }
    }

    fn message(node: &str, from: &str, to: &str, body: &str) -> Event {
        ev(
            node,
            7,
            Body::MessagePosted(MessagePosted {
                message_id: "m-1".into(),
                from_agent_id: from.into(),
                to: to.into(),
                body: body.into(),
            }),
        )
    }

    /// The window's messages as (position, body).
    fn sent(v: &View) -> Vec<(u64, String)> {
        crate::server::snapshot_of(v, u64::MAX)
            .recent_messages
            .into_iter()
            .map(|p| match p.event.and_then(|e| e.body) {
                Some(Body::MessagePosted(m)) => (p.pos, m.body),
                other => panic!("{other:?}"),
            })
            .collect()
    }

    fn ring_bodies(r: &Ring) -> Vec<(String, bool)> {
        r.entries
            .iter()
            .map(|m| match &m.event.body {
                Some(Body::MessagePosted(p)) => (p.body.clone(), m.by_sender),
                other => panic!("{other:?}"),
            })
            .collect()
    }

    /// ADR-0103 decision 2: a message is placed by what its producer can vouch for, its own agents: the sender's project, else the
    /// recipient's, else no project. An already-qualified `from` is never resolved to another machine's agent.
    #[test]
    fn a_message_goes_to_the_ring_its_producer_can_vouch_for() {
        let mut f = Fed::new();
        f.agent("n1", "a", "p");
        f.agent("n2", "b", "q");
        // The sender's own copy of a message between machines, and the receiver's.
        f.say("n1", "a", "n2/b", "to b");
        f.say("n2", "n1/a", "b", "to b");
        // A `#channel` copy the hub delivered: recorded by the receiver, `from` already qualified.
        f.say("n2", "n1/a", "b", "[#dev] all");
        // A node that names another machine's agent as the sender, to nobody it hosts: no project.
        f.say("n2", "n1/a", "nobody", "forged");
        // Neither end known: no project.
        f.say("n3", "x", "y", "strangers");
        let rings = &f.view.messages;
        assert_eq!(rings.projects.len(), 2, "{:?}", rings.projects.keys());
        assert_eq!(
            ring_bodies(&rings.projects["n1/p"]),
            [("to b".to_string(), true)]
        );
        assert_eq!(
            ring_bodies(&rings.projects["n2/q"]),
            [
                ("to b".to_string(), false),
                ("[#dev] all".to_string(), false)
            ]
        );
        assert_eq!(
            ring_bodies(&rings.unplaced),
            [
                ("forged".to_string(), false),
                ("strangers".to_string(), false)
            ]
        );
        // The owner is sent every copy, in log order; the window pairs them.
        assert_eq!(
            sent(&f.view)
                .iter()
                .map(|(_, b)| b.as_str())
                .collect::<Vec<_>>(),
            ["to b", "to b", "[#dev] all", "forged", "strangers"]
        );
        // `apply` alone (no position) keeps nothing.
        let mut plain = View::default();
        plain.apply(&message("n3", "x", "y", "no position"));
        assert!(plain.messages.unplaced.entries.is_empty());
    }

    /// t-3741: a person's Team chat message the hub recorded is kept in its project's own ring and sent with a snapshot, also after a
    /// rebuild from the log; one a node wrote is never kept.
    #[test]
    fn a_persons_team_chat_message_is_kept_for_windows_opened_later() {
        let person = |id: &str| {
            Body::PersonMessagePosted(agora_protocol::v1::PersonMessagePosted {
                message_id: id.into(),
                project_id: "GitHub.com/Acme/App#a1b2".into(),
                person_id: "eda".into(),
                body: "hello".into(),
                ..Default::default()
            })
        };
        let mut f = Fed::new();
        f.agent("n1", "a", "p");
        let pos = f.push(ev(RESERVED_HUB_ID, 1, person("p-1")));
        f.push(ev("n1", 2, person("p-forged")));
        let key = qualified(
            PERSON_RING,
            &agora_core::fold_project_id("GitHub.com/Acme/App#a1b2"),
        );
        assert_eq!(
            f.view.messages.projects.len(),
            1,
            "{:?}",
            f.view.messages.projects.keys()
        );
        assert_eq!(f.view.messages.projects[key.as_str()].entries.len(), 1);
        let shown: Vec<(u64, String)> = crate::server::snapshot_of(&f.view, u64::MAX)
            .recent_messages
            .into_iter()
            .map(|p| match p.event.and_then(|e| e.body) {
                Some(Body::PersonMessagePosted(m)) => (p.pos, m.message_id),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(shown, [(pos, "p-1".to_string())]);
        // A cut keeps it only where the rule says, and never as a ring a project grant opens.
        assert!(f.view.messages.cut(|_| true, |_| false).projects.is_empty());
        assert_eq!(f.view.messages.cut(|_| false, |_| true).projects.len(), 1);
    }

    /// ADR-0192 (t-10593): the owner's message to every agent the hub recorded is kept in its own ring and sent with the owner's
    /// snapshot; one a node wrote is never kept, and a member's or viewer's cut never keeps it, whatever their grants.
    #[test]
    fn a_message_to_every_agent_is_kept_for_the_owners_windows_only() {
        let record = |id: &str| {
            Body::BroadcastPosted(agora_protocol::v1::BroadcastRecord {
                broadcast_id: id.into(),
                person_id: "eda".into(),
                body: "hello all".into(),
                delivered_to: 3,
                ..Default::default()
            })
        };
        let mut f = Fed::new();
        f.agent("n1", "a", "p");
        let pos = f.push(ev(RESERVED_HUB_ID, 1, record("b-1")));
        f.push(ev("n1", 2, record("b-forged")));
        let key = qualified(PERSON_RING, BROADCAST_RING);
        assert_eq!(
            f.view
                .messages
                .projects
                .keys()
                .map(|k| &**k)
                .collect::<Vec<_>>(),
            [key.as_str()]
        );
        assert_eq!(f.view.messages.projects[key.as_str()].entries.len(), 1);
        let shown: Vec<(u64, String)> = crate::server::snapshot_of(&f.view, u64::MAX)
            .recent_messages
            .into_iter()
            .map(|p| match p.event.and_then(|e| e.body) {
                Some(Body::BroadcastPosted(m)) => (p.pos, m.broadcast_id),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(shown, [(pos, "b-1".to_string())]);
        // Every project granted, every person message seen: still not the broadcast.
        assert!(f.view.messages.cut(|_| true, |_| true).projects.is_empty());
    }

    /// ADR-0103: 51 messages in one project keep the newest 50, and a window is sent those, oldest first.
    #[test]
    fn a_ring_and_a_window_keep_the_newest_fifty_messages() {
        let mut f = Fed::new();
        f.agent("n1", "a", "p");
        let first = f.say("n1", "a", "b", "0");
        for i in 1..=50 {
            f.say("n1", "a", "b", &i.to_string());
        }
        let ring = &f.view.messages.projects["n1/p"];
        assert_eq!(ring.entries.len(), RING_MESSAGES);
        assert_ne!(ring.entries[0].pos, first);
        let got = sent(&f.view);
        assert_eq!(got.len(), WINDOW_MESSAGES);
        assert_eq!(got[0].1, "1");
        assert_eq!(got[49].1, "50");
        assert!(got.windows(2).all(|w| w[0].0 < w[1].0), "oldest first");
    }

    /// ADR-0103: a ring holds at most 256 KiB, a window is sent at most 256 KiB (as many of the newest as fit), and one message larger
    /// than a ring alone is not kept and pushes nothing out. 17 bodies of 16 KiB (a node's largest) are more than fit: with their
    /// envelopes 15 do, not 16.
    #[test]
    fn a_ring_and_a_window_keep_at_most_256_kib() {
        let mut f = Fed::new();
        f.agent("n1", "a", "p");
        for i in 0..17 {
            f.say(
                "n1",
                "a",
                "b",
                &format!("{i:02}{}", "x".repeat(16 * 1024 - 2)),
            );
        }
        let ring = &f.view.messages.projects["n1/p"];
        assert!(ring.bytes <= RING_BYTES);
        assert_eq!(
            ring.bytes,
            ring.entries.iter().map(|m| m.size).sum::<usize>()
        );
        assert_eq!(ring.entries.len(), 15);
        let snap = crate::server::snapshot_of(&f.view, f.pos);
        let without = agora_protocol::v1::Snapshot {
            recent_messages: Vec::new(),
            ..snap.clone()
        };
        let added = snap.encoded_len() - without.encoded_len();
        assert!(added <= WINDOW_BYTES, "{added}");
        assert_eq!(
            added, ring.bytes,
            "the sizes kept are what the snapshot carries"
        );
        assert_eq!(snap.recent_messages.len(), 15);
        assert!(matches!(
            snap.recent_messages[0].event.as_ref().and_then(|e| e.body.as_ref()),
            Some(Body::MessagePosted(m)) if m.body.starts_with("02")
        ));
        // Too large for a ring alone: dropped, and the ring is as it was.
        let before = ring.clone();
        f.say("n1", "a", "b", &"y".repeat(RING_BYTES));
        assert_eq!(f.view.messages.projects["n1/p"], before);
    }

    #[test]
    fn recent_team_chat_uses_only_the_remaining_snapshot_frame_budget() {
        use agora_protocol::frame::DEFAULT_MAX_PAYLOAD;
        use agora_protocol::v1::{ApprovalRequested, PositionedEvent};

        let mut f = Fed::new();
        for i in 0..500 {
            let node = format!("machine-{}", i / 50);
            let agent = format!("agent-{i}");
            f.agent(&node, &agent, &format!("project-{}", i / 10));
            if i < 450 {
                f.push(ev(
                    &node,
                    1,
                    Body::ApprovalRequested(ApprovalRequested {
                        agent_id: agent,
                        approval_id: format!("approval-{i}"),
                        action: "review".into(),
                        detail: "Example pending review detail. ".repeat(64),
                        expires_at_ms: 60_000,
                        ..Default::default()
                    }),
                ));
            }
        }
        let no_history = crate::server::snapshot_of(&f.view, f.pos);
        assert!(no_history.encoded_len() < DEFAULT_MAX_PAYLOAD);
        println!("CONTROL OK: fleet state fits without history");

        let body = "Example team update. ".repeat(560);
        for _ in 0..20 {
            f.say("machine-0", "agent-0", "agent-1", &body);
        }
        let eligible = f.view.recent_messages();
        assert_eq!(eligible.len(), 20);
        let snapshot = crate::server::snapshot_of(&f.view, f.pos);
        let actual = snapshot.encoded_len();
        if actual > DEFAULT_MAX_PAYLOAD {
            println!("PROBLEM CONFIRMED: expected <= {DEFAULT_MAX_PAYLOAD}, actual {actual}");
        }
        assert!(
            actual <= DEFAULT_MAX_PAYLOAD,
            "snapshot uses {actual} bytes"
        );
        let history = &snapshot.recent_messages;
        assert!(!history.is_empty());
        assert!(history.len() < eligible.len());
        let first = eligible.len() - history.len();
        assert!(history
            .iter()
            .zip(&eligible[first..])
            .all(|(a, b)| a.pos == b.pos));

        let mut one_more = snapshot.clone();
        let previous = &eligible[first - 1];
        one_more.recent_messages.insert(
            0,
            PositionedEvent {
                pos: previous.pos,
                event: Some(previous.event.clone()),
            },
        );
        assert!(one_more.encoded_len() > DEFAULT_MAX_PAYLOAD);
        assert_eq!(snapshot.agents, no_history.agents);
        assert_eq!(snapshot.approvals, no_history.approvals);

        let padding = DEFAULT_MAX_PAYLOAD - no_history.encoded_len() - 8;
        f.view
            .approvals
            .values_mut()
            .next()
            .expect("approval")
            .detail
            .push_str(&" ".repeat(padding));
        let almost_full = crate::server::snapshot_of(&f.view, f.pos);
        assert!(almost_full.encoded_len() <= DEFAULT_MAX_PAYLOAD);
        assert!(almost_full.recent_messages.is_empty());
    }

    /// ADR-0103: a busy project does not push a quiet one's messages out of its ring.
    #[test]
    fn a_busy_project_does_not_push_a_quiet_ones_messages_out() {
        let mut f = Fed::new();
        f.agent("n1", "a", "busy");
        f.agent("n1", "q", "quiet");
        f.say("n1", "q", "a", "still here");
        for i in 0..200 {
            f.say("n1", "a", "q", &i.to_string());
        }
        assert_eq!(
            ring_bodies(&f.view.messages.projects["n1/quiet"]),
            [("still here".to_string(), true)]
        );
        assert_eq!(f.view.messages.projects["n1/busy"].entries.len(), 50);
    }

    /// ADR-0103: all rings together hold at most 8 MiB; the oldest message of any ring goes first and a ring that empties is removed.
    #[test]
    fn all_rings_together_keep_at_most_8_mib() {
        let mut f = Fed::new();
        let body = "z".repeat(16 * 1024);
        for p in 0..40 {
            f.agent("n1", &format!("a{p}"), &format!("p{p:02}"));
        }
        for p in 0..40 {
            for _ in 0..15 {
                f.say("n1", &format!("a{p}"), "x", &body);
            }
        }
        let rings = &f.view.messages;
        assert!(rings.bytes <= RINGS_TOTAL_BYTES, "{}", rings.bytes);
        let sum: usize = rings.projects.values().map(|r| r.bytes).sum();
        assert_eq!(rings.bytes, sum + rings.unplaced.bytes);
        assert!(rings.bytes > RINGS_TOTAL_BYTES - RING_BYTES);
        // The first projects lost their messages, the last kept all of theirs.
        assert!(!rings.projects.contains_key("n1/p00"));
        assert_eq!(rings.projects["n1/p39"].entries.len(), 15);
        assert!(rings.projects.values().all(|r| !r.entries.is_empty()));
    }

    /// ADR-0103 decision 3 and ADR-0073, ADR-0053: the owner is sent no message whose sender is under a forgotten machine, recorded by
    /// a forgotten machine, or a forgotten agent. They are kept, so a machine that comes back has them again.
    #[test]
    fn forgotten_machines_and_agents_leave_their_messages_out_of_the_snapshot_not_the_ring() {
        let mut f = Fed::new();
        let online = |n: &str| {
            Body::NodeOnline(NodeOnline {
                node_id: n.into(),
                hostname: n.into(),
                ..NodeOnline::default()
            })
        };
        f.push(ev("n1", 1, online("n1")));
        f.push(ev("n2", 1, online("n2")));
        f.agent("n1", "a", "p");
        f.agent("n2", "b", "q");
        f.agent("n2", "gone", "q");
        f.say("n1", "a", "n2/b", "from n1");
        f.say("n2", "n1/a", "b", "copy on n2");
        f.say("n2", "b", "n1/a", "from n2");
        f.say("n2", "gone", "b", "from gone");
        assert_eq!(sent(&f.view).len(), 4);
        f.push(ev(
            "n2",
            2,
            Body::AgentExited(AgentExited {
                agent_id: "gone".into(),
                exit_code: 0,
                ..Default::default()
            }),
        ));
        f.push(ev(
            RESERVED_HUB_ID,
            1,
            Body::AgentForgotten(AgentForgotten {
                agent_id: "n2/gone".into(),
            }),
        ));
        assert_eq!(
            sent(&f.view)
                .iter()
                .map(|(_, b)| b.as_str())
                .collect::<Vec<_>>(),
            ["from n1", "copy on n2", "from n2"]
        );
        // n1 goes offline and is forgotten: its sender's messages go, wherever they were recorded.
        f.push(ev(
            RESERVED_HUB_ID,
            2,
            Body::NodeOffline(NodeOffline {
                node_id: "n1".into(),
            }),
        ));
        f.push(ev(
            RESERVED_HUB_ID,
            3,
            Body::NodeForgotten(NodeForgotten {
                node_id: "n1".into(),
                ..NodeForgotten::default()
            }),
        ));
        assert_eq!(
            sent(&f.view)
                .iter()
                .map(|(_, b)| b.as_str())
                .collect::<Vec<_>>(),
            ["from n2"]
        );
        assert_eq!(f.view.messages.projects["n1/p"].entries.len(), 1);
        // Its link comes back with its agent still running: so do their messages.
        f.push(ev(
            RESERVED_HUB_ID,
            4,
            Body::NodeLink(NodeLink {
                node_id: "n1".into(),
                up: true,
                generation: 1,
                ..NodeLink::default()
            }),
        ));
        assert_eq!(sent(&f.view).len(), 3);
    }

    /// ADR-0103: a hub that rebuilds its view from the log at start has the same tail as the live one, and sends the same snapshot.
    #[test]
    fn a_rebuilt_view_has_the_same_messages_as_the_live_one() {
        let store = SqliteStore::open_in_memory().unwrap();
        let mut f = Fed::new();
        let mut events = vec![
            ev("n1", 1, started("a")),
            ev("n2", 1, {
                let Body::AgentStarted(mut s) = started("b") else {
                    unreachable!()
                };
                s.node_id = "n2".into();
                s.project_id = "q".into();
                Body::AgentStarted(s)
            }),
        ];
        for i in 0..60 {
            events.push(message("n1", "a", "n2/b", &format!("ping {i}")));
            events.push(message("n2", "n1/a", "b", &format!("ping {i}")));
        }
        events.push(message("n3", "x", "y", "nobody's"));
        let mut seqs = BTreeMap::<String, u64>::new();
        for e in &mut events {
            let seq = seqs.entry(e.producer_id.clone()).or_default();
            *seq += 1;
            e.seq = *seq;
            let stored = store
                .append(&e.producer_id, e.seq, e.at_ms, &e.encode_to_vec())
                .unwrap();
            assert_eq!(stored, crate::store::Append::Applied { pos: f.pos + 1 });
            f.push(e.clone());
        }
        let (rebuilt, pos) = View::rebuild(&store).unwrap();
        assert_eq!(pos, f.pos);
        assert_eq!(rebuilt.messages, f.view.messages);
        assert_eq!(rebuilt, f.view);
        assert_eq!(
            crate::server::snapshot_of(&rebuilt, pos),
            crate::server::snapshot_of(&f.view, pos)
        );
        // The last event is a message: its position is the snapshot's own, and it is sent.
        let last = crate::server::snapshot_of(&rebuilt, pos);
        assert_eq!(last.recent_messages.last().map(|p| p.pos), Some(pos));
    }

    /// t-19270: each window's snapshot is a copy of the view, so it costs no copy of the cards; a change makes only its own card new, and
    /// the copy keeps the old one. The same when a card is archived, and for the cards archived before.
    #[test]
    fn a_copy_of_the_view_shares_every_card_until_one_changes() {
        let mut v = View::default();
        let card = |seq: u64, task: &str, title: &str| {
            let body = Body::TaskChanged(agora_protocol::v1::TaskChanged {
                task_id: task.into(),
                project_id: "p".into(),
                title: title.into(),
                ..Default::default()
            });
            ev(RESERVED_HUB_ID, seq, body)
        };
        let archive = |seq: u64, task: &str| {
            let body = Body::TaskFieldsChanged(agora_protocol::v1::TaskFieldsChanged {
                project_id: "p".into(),
                task_id: task.into(),
                fields: Some(agora_protocol::v1::TaskFields {
                    archived: true,
                    ..Default::default()
                }),
                ..Default::default()
            });
            ev(RESERVED_HUB_ID, seq, body)
        };
        for n in 1..=4 {
            v.apply_at(n, &card(n, &format!("t-{n}"), "first"));
        }
        v.apply_at(5, &archive(5, "t-4"));
        let (copy, before) = (v.clone(), format!("{v:?}"));
        v.apply_at(6, &card(6, "t-1", "second"));
        v.apply_at(7, &archive(7, "t-2"));
        assert_eq!(v.tasks["p/t-1"].title, "second");
        assert!(v.archived_tasks["p/t-2"].fields.as_ref().unwrap().archived);
        assert!(Arc::ptr_eq(&v.tasks["p/t-3"], &copy.tasks["p/t-3"]));
        assert!(Arc::ptr_eq(
            &v.archived_tasks["p/t-4"],
            &copy.archived_tasks["p/t-4"]
        ));
        assert_eq!(format!("{copy:?}"), before);
    }

    #[test]
    fn shown_view_recent_messages_excludes_forgotten_nodes() {
        let mut v = View::default();
        v.apply_at(
            1,
            &ev(
                RESERVED_HUB_ID,
                1,
                Body::NodeLink(NodeLink {
                    node_id: "n2".into(),
                    up: true,
                    generation: 1,
                    ..NodeLink::default()
                }),
            ),
        );
        v.apply_at(2, &message("n2", "a2", "all", "ok"));
        v.apply_at(
            3,
            &ev(
                RESERVED_HUB_ID,
                1,
                Body::NodeLink(NodeLink {
                    node_id: "n1".into(),
                    up: true,
                    generation: 1,
                    ..NodeLink::default()
                }),
            ),
        );
        v.apply_at(4, &message("n1", "a1", "all", "hidden"));
        v.apply_at(
            5,
            &ev(
                RESERVED_HUB_ID,
                2,
                Body::NodeOffline(NodeOffline {
                    node_id: "n1".into(),
                }),
            ),
        );
        v.apply_at(
            6,
            &ev(
                RESERVED_HUB_ID,
                3,
                Body::NodeForgotten(NodeForgotten {
                    node_id: "n1".into(),
                    ..NodeForgotten::default()
                }),
            ),
        );

        let shown = v.shown();
        let msgs = shown.recent_messages();
        assert!(msgs.iter().any(|m| m.event.producer_id == "n2"));
        assert!(!msgs.iter().any(|m| m.event.producer_id == "n1"));
    }
}
