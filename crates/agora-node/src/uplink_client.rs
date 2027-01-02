//! The node's connection to the hub (ADR-0011): dials `wss://` with the node's client certificate, runs the
//! [`Uplink`] conversation, and dials again when the connection drops (see [`redial_wait`]). Nodes are autonomous: nothing here
//! can stop an agent, and when the hub is unreachable events simply wait in the durable buffer.
//!
//! The hub is trusted only through the CA the node was given at enrollment (pinned), never the system roots.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use agora_protocol::frame::{
    kinds, FIRST_DYNAMIC_STREAM, STREAM_CLOSE, STREAM_COMMANDS, STREAM_CONTROL, STREAM_EVENTS,
};
use agora_protocol::v1::{
    command_request, command_response, CommandRequest, CommandResponse, EventAck, EventRefused,
    ResumeOk, Welcome,
};
use agora_protocol::ws::{self, Conn, TransportError};
use agora_protocol::{Error, ErrorCode, Frame};
use prost::Message;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;

use crate::daemon::EventSink;

mod last_dial;
use crate::uplink::{Replay, Uplink, UplinkError};
pub(crate) use last_dial::FILE as LAST_DIAL_FILE;

/// What this node offers the hub when it dials in. The hub agrees only on what it supports too, so each one must also be in the
/// hub's list (`crates/agora/src/hubcli.rs`, checked there by a test), or the hub refuses every command that needs it.
pub const CAPABILITIES: &[&str] = &[
    agora_protocol::handshake::GITHUB_TRACKING_V1,
    agora_protocol::handshake::GITHUB_ACTION_PREPARE_V1,
    agora_protocol::handshake::GITHUB_ACTIONS_V1,
    "terminal.raw",
    // ADR-0088: forwards and their relayed connections (`PreviewConnect`, frames 20..22).
    "preview.v1",
    "workspace.directory",
    "board.join",
    "mesh.spawn",
    "directory.list",
    // ADR-0064 decision 3: the window lists and cleans the worktrees the node made (`WorkspacesList`, `WorkspacesClean`).
    "workspaces.v1",
    // ADR-0064 Amendment B (t-10726): `WorkspacesClean` with `build_output_only` also takes a selected folder an agent of this node
    // works or worked in, and removes only its build output.
    "workspaces.selected.v1",
    // t-606: a start an ACP agent's sign-in stopped is kept, and the owner's signed `AgentSignIn` signs it in.
    crate::sign_ins::CAPABILITY,
    // ADR-0089 decision 4 (M3.3): older pages of a conversation from the node's transcripts (`ChatHistory`).
    crate::transcript::HISTORY_CAPABILITY,
    agora_protocol::handshake::CHAT_EARLIER_HISTORY_V1,
    agora_protocol::handshake::BOARD_TASK_ANCHORS_V1,
    // ADR-0145 point 1: a prompt in a terminal agent's startup window waits for its ready screen (`agent.blocked` `reason`).
    "prompt.startup",
    // ADR-0058
    "agent.set_mode",
    "agent.set_model",
    // ADR-0090: chat entries that change in place (tool calls and plans, with status, output, thinking, permissions and queued
    // prompts), `AgentPromptResult`, `AgentSetConfig`, `AgentCancelTurn` and `AgentCommands`: each is handled by this node.
    agora_protocol::handshake::AGENT_ATTACH_V1,
    // ADR-0199 Amendment B: an `AgentPrompt` of images with no words is taken (the person's entry has empty text and its
    // `attachments`); a chat agent gets the image blocks alone, any other agent the quoted paths.
    agora_protocol::handshake::CHAT_IMAGES_ONLY_V1,
    // ADR-0199 Amendment C: a window asks for a picture of a conversation (`AgentImageRead`); the node keeps a copy for it.
    agora_protocol::handshake::CHAT_IMAGE_READ_V1,
    "chat.rich",
    "agent.set_config",
    "agent.cancel_turn",
    "agent.commands",
    // ADR-0090 Amendment A: a switch of a running agent to a mode or option that skips permission questions becomes an
    // `agent.skip_permissions` approval, decided over `agora-approval-skip-v1`; the command is answered `agent.approval_needed`.
    "approval.skip_permissions",
    // ADR-0101: requests carry the answers an agent offers, and an "always" answer is verified over `agora-approval-always-v1`.
    "approval.always",
    // ADR-0091: reads the plan windows a tool reports in its usage file (`[quota]`) and sends `AgentQuotaObserved`.
    "usage.quota",
    // ADR-0095: claims a task for an agent, sends it the data-wrapped prompt (never over a running turn) and records `TaskDispatched`.
    "task.dispatch",
    // ADR-0147 Amendment A (t-2314): an agent's unread Team chat count (`AgentUnreadChanged`), sent only when the hub offers it too.
    agora_protocol::handshake::MESH_UNREAD_V1,
    // ADR-0147 Amendment B (t-3966): the keys of an agent's newest unread items with its count, so a window counts each post once.
    agora_protocol::handshake::MESH_UNREAD_KEYS_V1,
    agora_protocol::handshake::MESH_UNREAD_WAKE_V1,
    agora_protocol::handshake::MESH_UNREAD_WAKE_OUTCOME_V1,
    // ADR-0190 Amendment E: says with the count that a typed or prompted notice began a turn (`wake_turn`), and takes another machine's
    // notice that says so.
    agora_protocol::handshake::MESH_WAKE_TURN_V1,
    // t-14604: with the count, why the node cannot write "messages wait" to an idle agent (text in its input box, a terminal too narrow).
    agora_protocol::handshake::MESH_UNREAD_BOX_V1,
    // ADR-0175 decision 6 (t-6332 B3): sends its notice about its agent to a sender on another machine (`MeshPost.node_notice`) and
    // takes another machine's, each only over a hub that agreed on it.
    agora_protocol::handshake::MESH_NOTICE_V1,
    agora_protocol::handshake::MESH_WAKE_NOTICE_V1,
    // ADR-0175 decision 6 (t-6332 node step): says how mail reaches each running agent (`AgentReachChanged`), only to a hub that
    // agreed on it.
    agora_protocol::handshake::MESH_REACH_V1,
    // ADR-0176 (t-6467 step 3): tells the use of each flow in force on this machine's own boards (`FlowUseChanged`: tasks taken,
    // checks of the last hour), at most every 5 s a flow, only to a hub that agreed on it.
    agora_protocol::handshake::FLOW_USE_V1,
    // ADR-0169 Amendment B (t-6526 step 3): tells the hub that a flow on this machine's own board took a `message` step to the person
    // (`FlowPersonMessage`: the step, never its text or a recipient), only to a hub that agreed on it.
    agora_protocol::handshake::FLOW_PERSON_MESSAGE_V1,
    // ADR-0197 (t-11275): says what each running agent uses (`AgentResources`: CPU, memory, processes), when it moves, only to a hub
    // that agreed on it.
    agora_protocol::handshake::AGENT_RESOURCES_V1,
    // ADR-0060
    "agent.resume",
    // ADR-0210: pauses its agents, all or those of a project, before a restart of the machine, brings them back, and tells each step
    // (`AgentsPauseChanged`).
    agora_protocol::handshake::AGENTS_PAUSE_V1,
    // ADR-0108: the hub passes a person's forget of a closed agent on (`AgentForget` with the node's own id); the node removes the
    // agent's saved conversation and its Resume offer, and refuses while the agent runs here.
    "agent.forget.local",
    // ADR-0170 (t-5861): keeps the owner's start grants (`StartGrantSet`, `StartGrantEnd`, `GrantList`) and stops what they started
    // (`StartedAgentsStop`); its agents' starts under a grant need no card.
    agora_protocol::handshake::AGENT_START_GRANT_V1,
    // ADR-0059
    "agent.launch_options",
    // ADR-0066: verifies a launch's settings (model, effort) under `directory-action-v4`, and an `agent.start` approval's under
    // `agora-approval-start-v2`.
    "agent.launch_settings",
    // ADR-0134 decision 4 (M3.10): answers `AgentAccounts` and verifies a launch's account under `directory-action-v5`.
    "agent.accounts",
    // ADR-0154: answers `AgentSessions` and continues a picked conversation, verified under `directory-action-v6`.
    "agent.sessions.v1",
    "agent.restart.v1",
    "agent.prompt_launch.v1",
    "agent.prompt_review.v1",
    agora_protocol::handshake::DEFAULT_LOGIN_V1,
    agora_protocol::handshake::BOUND_PREVIEW_FEEDBACK_V1,
    // ADR-0150: answers `AgentLastReply` from the agent's own session file.
    agora_protocol::handshake::LAST_REPLY_V1,
    // ADR-0168: `chat.subscribe` shows a terminal agent's conversation, read from its own session file.
    agora_protocol::handshake::CHAT_TRANSCRIPT_V1,
    // ADR-0061: verifies the endorsements and revocations the hub carries, and reports `NodeTrustedDevices`.
    "device.trust",
    // ADR-0069: `AgentKind.program` and `NodeOnline.binary` are filled.
    "kinds.program",
    // ADR-0069 Amendment B (t-2572): `AgentKind.found_outside` is filled for a kind whose program is in a fixed folder off the PATH.
    agora_protocol::handshake::KINDS_FOUND_OUTSIDE,
    // ADR-0065: speaks the pairing messages (`pairing.v1`, docs/specs/pairing.md). Nothing sends them yet.
    "pairing.v1",
    // ADR-0085: asks the hub for a new certificate before the old one ends. Offered so the hub's answer to the handshake says whether
    // the hub handles it; a node never asks a hub that did not agree.
    "enroll.renew",
    // ADR-0130 Amendment B: carries the hub's `TaskDispatch.dispatch_ref` into the claim it makes, and nowhere else.
    agora_protocol::handshake::TASK_DISPATCH_REF_V1,
    // ADR-0095 Amendment A (t-2315): a `TaskDispatch` bound to this node's local board (`local_board_node_id`) is claimed on that board
    // only, and refused when it is frozen, promoted or missing.
    agora_protocol::handshake::TASK_DISPATCH_LOCAL_WRITER_V1,
    // ADR-0122 Amendment B decision 7: an agent's start names the skills in its scope it was not given, each with why; to a hub that
    // did not agree, the uplink sends the start without them.
    agora_protocol::handshake::SHARE_ITEMS_NOT_GIVEN,
    // ADR-0161: sends its chat agents' activity lines (`AgentActivity`, events-stream frame `AGENT_ACTIVITY`), only to a hub that
    // agreed.
    agora_protocol::handshake::AGENT_ACTIVITY_V1,
    // ADR-0041 Amendment C (t-3922): says how it gates typing (`NodeTyping`); a hub that did not agree gets it without its body.
    agora_protocol::handshake::NODE_TYPING_V1,
    // t-13685: a standby machine says whether it could take the hub over (`StandbyReadyChanged`), the same way.
    agora_protocol::handshake::HUB_STANDBY_READY_V1,
    // t-3741: takes a person's Team chat message (`MeshPost.from_person`) only from a hub that agreed, into the agent's inbox.
    agora_protocol::handshake::TEAM_CHAT_POST_V1,
    // ADR-0192 (t-10595): takes a copy of the owner's message to every agent with its mark (`MeshPost.broadcast`) only from a hub that
    // agreed: filed once per agent, and with `wake` counted as an item addressed to it under the machine's consent.
    agora_protocol::handshake::MESH_BROADCAST_V1,
    // ADR-0100 Amendment A (t-4606): a screen a client asks for on a terminal it watches (frame kind 5), queued behind what that
    // subscription holds. A hub copies the frame only to a node whose link agreed; this node ignores it on any other stream.
    agora_protocol::handshake::TERMINAL_REPAINT_V1,
    // t-6238 (the event resend audit's S5): the hub says which event it refused (`EventRefused`, frame kind 17) before it ends the link
    // over it; the node shows it (`agora status`, `agora doctor`) and holds off before sending it again ([`event_refused_wait`]).
    agora_protocol::handshake::EVENTS_REFUSED_V1,
];

/// #915: the longest a mesh post or board call waits for the hub's answer on one connection before its sender is told `node.timeout`.
/// The hub answers within its own 30 s command deadline (`node.timeout`, or `node.offline` when the target's link ends first), so this
/// only fires when no answer is coming at all; the sender learns that its message was not delivered instead of never hearing.
pub const POST_DEADLINE: Duration = Duration::from_secs(40);
/// ADR-0166 step 3: at most this many updater output lines leave per turn of the link's loop.
const SELF_UPDATE_LINES_PER_TICK: usize = 32;
/// Events sent per step; the hub acknowledges after each batch.
const BATCH: usize = 64;
/// How long events that follow each other closely gather before the next batch of them is read; the link's turn while it paces.
const TICK: Duration = Duration::from_millis(50);
/// t-19067: the longest sleep of a link with nothing to do. What it sends wakes it ([`EventSink::link_wake`]); this is the net below
/// that, and how soon a computer that slept is noticed.
const REST: Duration = Duration::from_secs(1);
/// t-2416: how often a link looks whether this machine trusts another device, to judge a refused hub record again.
const RETAKE_EVERY: Duration = Duration::from_secs(2);
/// How often the node pings the hub. A healthy hub answers every `PING` with a `PONG`, so even a node with nothing to say hears
/// from the hub at least this often, and neither side ever takes a quiet link for a dead one.
pub const PING_EVERY: Duration = Duration::from_secs(10);
/// A link on which nothing at all (a `PONG` or any other frame) arrived for this long is dropped and dialled again, although
/// the operating system may still call it open: a frozen hub, a laptop that slept, a Wi-Fi switch or a NAT that forgot the
/// connection all look like that. Two and a half pings, so one late or lost `PONG` is not enough. The hub uses the same
/// deadline for its side (`agora_hub::server::NODE_SILENCE`).
pub const SILENCE_DEADLINE: Duration = Duration::from_millis(25_000);
// One lost or late `PONG` must never drop a healthy link.
const _: () = assert!(SILENCE_DEADLINE.as_millis() >= 2 * PING_EVERY.as_millis());
/// The first wait before dialling the hub again; each failed attempt doubles it, up to a cap.
const REDIAL_MIN: Duration = Duration::from_millis(500);
/// The cap while the hub has been away for less than [`REDIAL_FAST_FOR`]: a hub that restarts (an upgrade, a crash, a restart by
/// hand) is back within seconds, and a refused dial costs it nothing, so the node is back within about this long of the hub.
/// A cap that kept doubling put up to 30 s between the hub coming back and a node's next dial.
pub const REDIAL_FAST_MAX: Duration = Duration::from_millis(1500);
/// After this long without the hub it is probably not restarting (a machine that is off, a network that is gone): the waits
/// grow to [`REDIAL_SLOW_MAX`], so a node does not dial an absent hub every second and a half for hours.
pub const REDIAL_FAST_FOR: Duration = Duration::from_secs(300);
pub const REDIAL_SLOW_MAX: Duration = Duration::from_secs(30);
/// A connection the hub accepted that lasted this long was healthy, and the next loss starts the schedule over. One that ended
/// sooner (a hub that accepts and drops at once) keeps it going, so such a hub is not dialled every [`REDIAL_MIN`].
const REDIAL_STEADY: Duration = Duration::from_secs(2);
/// t-17817: how a round goes over the addresses of a hub on another machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Pace {
    /// How many addresses may be connecting at once.
    open: usize,
    /// How long an address is alone before the next one starts too (at once when it failed).
    head_start: Duration,
    /// When an address that has not connected (name lookup and TCP) is given up.
    limit: Duration,
}

impl Pace {
    /// One address after the other, each with all the time a dial has: a round over one address, and every round once the hub has been
    /// away for [`REDIAL_FAST_FOR`], so an absent hub is dialled no more often than ever.
    const ONE_BY_ONE: Self = Self {
        open: 1,
        head_start: SILENCE_DEADLINE,
        limit: SILENCE_DEADLINE,
    };
    /// While a hub that went away is probably restarting. Its record may name addresses this machine cannot reach (the hub's LAN, seen
    /// from elsewhere): one after the other, each held the round for up to 25 s, and the address that works was not tried meanwhile.
    const SIDE_BY_SIDE: Self = Self {
        open: 3,
        head_start: Duration::from_secs(1),
        limit: Duration::from_secs(3),
    };
    /// Every third round, for a network on which a connection takes longer than that.
    const SIDE_BY_SIDE_LONG: Self = Self {
        limit: Duration::from_secs(10),
        ..Self::SIDE_BY_SIDE
    };

    /// The pace of a round over so many addresses: one address has nothing to hurry for.
    fn over(self, addresses: usize) -> Self {
        if addresses > 1 {
            self
        } else {
            Self::ONE_BY_ONE
        }
    }

    /// The pace after `failed` dials in a row, with the hub `away` for so long.
    fn of(failed: u32, away: Duration) -> Self {
        if away >= REDIAL_FAST_FOR {
            Self::ONE_BY_ONE
        } else if failed > 0 && failed.is_multiple_of(3) {
            Self::SIDE_BY_SIDE_LONG
        } else {
            Self::SIDE_BY_SIDE
        }
    }
}

/// How soon the note of a link that is up is written again when the disk did not take it.
const NOTE_AGAIN: Duration = Duration::from_secs(5);
/// How often a wait between dials looks whether the node stops or the machine slept.
const REDIAL_STEP: Duration = Duration::from_millis(100);

/// How long to wait before redial `attempt` (0-based) when the hub has been away for `away`: doubling from [`REDIAL_MIN`] up to
/// the cap for that time, then shortened by up to a fifth (`jitter` 0..=255) so many nodes do not all dial a hub that just came
/// back in the same instant.
pub fn redial_wait(attempt: u32, away: Duration, jitter: u8) -> Duration {
    let cap = if away < REDIAL_FAST_FOR {
        REDIAL_FAST_MAX
    } else {
        REDIAL_SLOW_MAX
    };
    let base = REDIAL_MIN.saturating_mul(1u32 << attempt.min(16)).min(cap);
    base.saturating_sub(base * u32::from(jitter) / (5 * 255))
}

/// t-6238: the first wait after the hub refused one of this node's events (`EventRefused`): sending it again at once would only be
/// refused again, so the node holds off, keeping its agents and its buffer as when the hub is away.
pub const EVENT_REFUSED_FIRST: Duration = Duration::from_secs(10 * 60);
/// The longest such wait: each refusal in a row doubles it up to this. A restart of the node starts over (it is in memory only).
pub const EVENT_REFUSED_MAX: Duration = Duration::from_secs(60 * 60);

/// How long to hold off after `refusals` (0-based) refusals in a row of one of this node's events (t-6238).
pub fn event_refused_wait(refusals: u32) -> Duration {
    EVENT_REFUSED_FIRST
        .saturating_mul(1u32 << refusals.min(16))
        .min(EVENT_REFUSED_MAX)
}

/// Where the node is in its redial schedule: failed attempts since the last healthy connection, and when that one was lost.
#[derive(Default)]
struct Redial {
    attempt: u32,
    away_since: Option<std::time::Instant>,
}

impl Redial {
    /// The wait before the next dial, after a connection that ended at `now`. `healthy`: the hub accepted it and kept it for
    /// [`REDIAL_STEADY`], so the hub went away just now and the schedule starts over. (Before, only a connection that lasted 30 s
    /// did, so a hub restarted twice within half a minute left its nodes on waits of 16 s and more.)
    fn next(&mut self, healthy: bool, now: std::time::Instant, jitter: u8) -> Duration {
        if healthy {
            *self = Self::default();
        }
        let away = now.saturating_duration_since(*self.away_since.get_or_insert(now));
        let wait = redial_wait(self.attempt, away, jitter);
        self.attempt = self.attempt.saturating_add(1);
        wait
    }

    /// How the dial that starts `now` goes over the hub's addresses.
    fn pace(&self, now: std::time::Instant) -> Pace {
        let away = self
            .away_since
            .map_or(Duration::ZERO, |t| now.saturating_duration_since(t));
        Pace::of(self.attempt, away)
    }
}

/// Since when the node is without its hub, and how often it dialled since: what its log says once the link is back. An error is logged
/// only when it changes, so without this the log cannot say how long the hub was away, or whether the node tried.
#[derive(Default)]
struct Away {
    since: Option<std::time::Instant>,
    dials: u32,
}

impl Away {
    fn dialling(&mut self) {
        self.dials = self.dials.saturating_add(1);
    }

    /// A dial or a connection ended at `now`. One of the kind before that never became a steady link changes nothing.
    fn lost(&mut self, now: std::time::Instant) {
        if self.since.is_none() {
            *self = Self {
                since: Some(now),
                dials: 0,
            };
        }
    }

    /// The hub took the connection `at` and kept it for [`REDIAL_STEADY`]. The line for the log, once for each time the hub was away.
    fn back(&mut self, at: std::time::Instant) -> Option<String> {
        let gone = at.saturating_duration_since(self.since.take()?);
        Some(format!(
            "hub link: up again after {:.1} s, dials: {}",
            gone.as_secs_f64(),
            self.dials
        ))
    }
}

/// Where a running uplink gets the certificate for its NEXT connection and tells what it learned about the hub (ADR-0085). The files
/// belong to the `agora` crate; the uplink only asks before each dial and reports.
pub trait CertSource: Send + Sync {
    /// The `(cert_pem, key_pem)` to dial with now, when they differ from what the link was started with (a renewal replaced them).
    fn current(&self) -> Option<(String, String)>;
    /// The hub's answer to the handshake: the capabilities both sides have (`enroll.renew` says the hub handles renewals).
    fn welcomed(&self, capabilities: &[String]);
    /// The hub took a connection made with this certificate.
    fn accepted(&self, cert_pem: &str);
    /// ADR-0086 step 3: the CA (or CAs) the link folder pins now, when it can be read: a takeover's record moves the pin while the
    /// node runs, and the next dial trusts what it moved to. `None`: the CA the link was started with.
    fn current_ca(&self) -> Option<String> {
        None
    }
    /// The saved address, when the enrollment still has the running node's id and the CA it started with.
    fn current_url(&self, _started_ca: &str) -> Option<String> {
        None
    }
    /// ADR-0086 step 3: pins `ca_pem` alone in the link folder (written whole), keeping the one before as `ca.pem.before-<epoch>`,
    /// which is never read for trust, and (with `url`) makes the folder's own address the new hub's, so a renewal and a later start
    /// dial it, not the old hub. Only after the takeover's record that names this CA was verified and kept.
    fn pin_ca(&self, _ca_pem: &str, _epoch: u64, _url: Option<&str>) -> std::io::Result<()> {
        Err(std::io::Error::from(std::io::ErrorKind::Unsupported))
    }
    /// ADR-0086 step 3: the CA pinned before epoch `epoch`'s takeover (`ca.pem.before-<epoch>`) and when it was set aside: read **only**
    /// by the proof-only notify ([`crate::hub_notify`]), never by a dial that serves. `None`: there is none.
    fn previous_ca(&self, _epoch: u64) -> Option<(String, std::time::SystemTime)> {
        None
    }
    /// ADR-0086 step 3: deletes `ca.pem.before-<epoch>` (its window ended, or the old hub answered).
    fn drop_previous_ca(&self, _epoch: u64) {}
    /// ADR-0086 step 3: the link folder's own address before epoch `epoch`'s takeover (`url.before-<epoch>`): the address this node
    /// most surely reached the old hub on, which the proof-only notify dials too, also after a restart.
    fn previous_url(&self, _epoch: u64) -> Option<String> {
        None
    }
}

/// Everything needed to dial the hub. PEM texts, as written at enrollment.
#[derive(Clone)]
pub struct HubLink {
    /// `wss://host:port` (or `ws://host:port` for a local test hub; the hub then cannot tell who the node is).
    pub url: String,
    pub ca_pem: String,
    pub cert_pem: String,
    pub key_pem: String,
    /// The node's own control socket. Commands the hub routes here (ADR-0029) run through it, so they get exactly the
    /// handler, policy and approval rules a local command gets. `None`: such commands are refused.
    pub commands: Option<std::path::PathBuf>,
    /// Where this node's agents' messages for agents on other nodes are carried to the hub (ADR-0031).
    pub mesh_out: Option<Arc<MeshOut>>,
    /// Grants for the commands this node's policy lists in `signed_commands` (ADR-0041). `None`: no routed command is gated.
    pub grants: Option<Arc<crate::grants::Grants>>,
    /// The node's mesh, for the hub's `BoardJoin` (ADR-0039 amendment B), which is answered here and never through the control
    /// socket. `None`: `BoardJoin` is refused.
    pub mesh: Option<Arc<crate::mesh_server::MeshServer>>,
    /// The machine's trusted devices (ADR-0061): the hub's `DeviceEndorse` and `DeviceRevoke` are verified and applied here, never
    /// through the control socket. `None`: both are refused.
    pub devices: Option<Arc<crate::device_trust::DeviceTrust>>,
    /// The node's data directory: where the link's state is written for `agora status` (see [`crate::link_state`]). `None`: not written.
    pub state_dir: Option<std::path::PathBuf>,
    /// Where the certificate and key for each new dial come from, so a renewed certificate is used by the next connection. `None`: the
    /// ones above are used for ever.
    pub certs: Option<Arc<dyn CertSource>>,
    /// ADR-0119: the node's spawner, which answers the hub's `HelperStart`, `HelperFollow` and `HelperRelease` (only ever on this link,
    /// never from a local client). `None`: they are refused as a missing capability.
    pub spawner: Option<Arc<crate::spawn::Spawner>>,
    /// ADR-0122: the shared items this node verifies; `share.items` is offered while its policy gives them.
    pub shared: Option<Arc<crate::shared_items::SharedItems>>,
    /// ADR-0160 Amendment A decision 7 (t-6584 step 8): whether the node keeps its confined agents through a restart
    /// (`node.holder.confined.v1`). `None`: never offered.
    pub holder_confined: Option<Arc<crate::holder::HolderConfined>>,
}

/// What the hub answered (its `CommandOk`, if any), or the error: the hub's own as it sent it, or the link's (t-3146).
type Done = Box<
    dyn FnOnce(Result<Option<agora_protocol::v1::CommandOk>, crate::mesh_server::BoardError>)
        + Send,
>;

struct PostJob {
    from_agent: String,
    to: String,
    body: String,
    refs: Vec<String>,
    /// ADR-0119: a request of the node's own for the hub to carry (a helper start, its result, a follow or a release), and the
    /// envelope's `target_node`. Sent as it is, instead of a post or a board call.
    raw: Option<(command_request::Command, String)>,
    done: Option<Done>,
}

impl PostJob {
    /// The parts, with the obligation to call `done` handed over.
    #[allow(clippy::type_complexity)]
    fn take(
        mut self,
    ) -> (
        String,
        String,
        String,
        Vec<String>,
        Option<(command_request::Command, String)>,
        Done,
    ) {
        let done = self.done.take().unwrap_or_else(|| Box::new(|_| {}));
        (
            std::mem::take(&mut self.from_agent),
            std::mem::take(&mut self.to),
            std::mem::take(&mut self.body),
            std::mem::take(&mut self.refs),
            self.raw.take(),
            done,
        )
    }
}

// A job that is dropped unsent (the connection ended with it still queued) still tells its sender.
impl Drop for PostJob {
    fn drop(&mut self) {
        if let Some(done) = self.done.take() {
            done(Err(crate::mesh_server::BoardError::Link("node.offline")));
        }
    }
}

/// The uplink's side of [`RemoteLink`](crate::mesh_server::RemoteLink): jobs are handed to whichever hub connection is up
/// and fail at once with `node.offline` when none is. Delivery is at most once; nothing is kept for later.
#[derive(Default)]
pub struct MeshOut {
    jobs: std::sync::Mutex<Option<tokio::sync::mpsc::UnboundedSender<PostJob>>>,
    anchor_capture: std::sync::Mutex<Option<AnchorCapture>>,
    shared_task_release: std::sync::atomic::AtomicBool,
    releases: Mutex<ReleaseLink>,
}

/// The release streams and the outgoing sender belong to one uplink connection.
#[derive(Default)]
struct ReleaseLink {
    generation: u64,
    streams: std::collections::HashMap<u32, std::sync::mpsc::SyncSender<Frame>>,
    out: Option<tokio::sync::mpsc::UnboundedSender<Frame>>,
}

#[derive(Clone)]
struct AnchorCapture {
    runtime: tokio::runtime::Handle,
    spawner: std::sync::Weak<crate::spawn::Spawner>,
    slots: Arc<tokio::sync::Semaphore>,
}

/// The hub's frames of one release stream the node holds at most: four times its credit window in the largest chunks.
pub const RELEASE_FRAMES: usize = 64;

impl MeshOut {
    /// A job that cannot be queued is dropped, which fails it with `node.offline`.
    fn queue(&self, job: PostJob) {
        let tx = self.jobs.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(tx) = tx {
            let _ = tx.send(job);
        }
    }

    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    fn connect(&self) -> MeshIn {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let (out_tx, out_rx) = tokio::sync::mpsc::unbounded_channel();
        {
            let mut releases = self.releases.lock().unwrap_or_else(|e| e.into_inner());
            releases.generation = releases.generation.wrapping_add(1);
            releases.streams.clear();
            releases.out = Some(out_tx);
        }
        *self.jobs.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
        MeshIn {
            jobs: rx,
            release_out: out_rx,
        }
    }

    /// The connection ended: no job is taken, and every release stream ends (its fetch sees the end).
    fn disconnect(&self) {
        self.shared_task_release
            .store(false, std::sync::atomic::Ordering::Release);
        *self
            .anchor_capture
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
        *self.jobs.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let mut releases = self.releases.lock().unwrap_or_else(|e| e.into_inner());
        releases.out = None;
        releases.streams.clear();
    }

    fn release_generation(&self) -> Result<u64, Error> {
        let releases = self.releases.lock().unwrap_or_else(|e| e.into_inner());
        releases
            .out
            .as_ref()
            .map(|_| releases.generation)
            .ok_or_else(|| Error::new(ErrorCode::NodeOffline))
    }

    /// Holds the release stream for this connection. The same id on another link belongs to a different fetch.
    fn take_release(
        &self,
        stream: u32,
        generation: u64,
    ) -> Result<std::sync::mpsc::Receiver<Frame>, Error> {
        let mut releases = self.releases.lock().unwrap_or_else(|e| e.into_inner());
        if releases.generation != generation || releases.out.is_none() {
            return Err(Error::new(ErrorCode::NodeOffline));
        }
        let std::collections::hash_map::Entry::Vacant(slot) = releases.streams.entry(stream) else {
            return Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "stream"));
        };
        let (tx, rx) = std::sync::mpsc::sync_channel(RELEASE_FRAMES);
        slot.insert(tx);
        Ok(rx)
    }

    /// Whether `stream` is a release stream this node fetches.
    fn holds_release(&self, stream: u32) -> bool {
        self.releases
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .streams
            .contains_key(&stream)
    }

    /// The hub's frame `f` of a release stream, to its fetch. A close ends the stream. An overflow closes the stream on this link.
    fn deliver_release(&self, f: Frame) {
        let stream = f.stream_id;
        let closes = f.kind == STREAM_CLOSE;
        let mut releases = self.releases.lock().unwrap_or_else(|e| e.into_inner());
        let Some(tx) = releases.streams.get(&stream) else {
            return;
        };
        let kept = tx.try_send(f).is_ok();
        if closes || !kept {
            releases.streams.remove(&stream);
        }
        if !kept && !closes {
            if let Some(out) = &releases.out {
                let _ = out.send(frame(stream, STREAM_CLOSE, Vec::new()));
            }
        }
    }

    fn send_release(&self, generation: u64, f: Frame) -> bool {
        let releases = self.releases.lock().unwrap_or_else(|e| e.into_inner());
        releases.generation == generation
            && releases.out.as_ref().is_some_and(|tx| tx.send(f).is_ok())
    }
}

/// What a connection takes from [`MeshOut`]: the jobs to send, and the frames of this node's release streams.
struct MeshIn {
    jobs: tokio::sync::mpsc::UnboundedReceiver<PostJob>,
    release_out: tokio::sync::mpsc::UnboundedReceiver<Frame>,
}

/// ADR-0019 Amendment A (t-601): one release stream this node fetches on the current connection (see `crate::updates`): the hub's
/// frames arrive on it, this node's go out through it. Dropping it closes the stream toward the hub unless it ended.
pub struct MeshReleaseStream {
    out: Arc<MeshOut>,
    generation: u64,
    stream: u32,
    rx: std::sync::mpsc::Receiver<Frame>,
    ended: bool,
}

impl MeshReleaseStream {
    /// The next frame from the hub, waiting at most `wait`.
    pub fn recv(&mut self, wait: Duration) -> crate::updates::Received {
        use crate::updates::Received;
        match self.rx.recv_timeout(wait) {
            Ok(f) if f.kind == STREAM_CLOSE => {
                self.ended = true;
                Received::Ended
            }
            Ok(f) => Received::Frame(f.kind, f.payload),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Received::TimedOut,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                self.ended = true;
                Received::Ended
            }
        }
    }

    /// Sends one of this node's frames on the stream; `false` when the connection is gone.
    pub fn send(&mut self, kind: u8, payload: Vec<u8>) -> bool {
        self.out
            .send_release(self.generation, frame(self.stream, kind, payload))
    }
}

impl Drop for MeshReleaseStream {
    fn drop(&mut self) {
        let mut releases = self.out.releases.lock().unwrap_or_else(|e| e.into_inner());
        if releases.generation != self.generation {
            return;
        }
        if releases.streams.remove(&self.stream).is_some() && !self.ended {
            if let Some(out) = &releases.out {
                let _ = out.send(frame(self.stream, STREAM_CLOSE, Vec::new()));
            }
        }
    }
}

impl MeshOut {
    /// One request of this node's own to the hub, waited for at most `wait` (off the connection's thread: `done` must not block).
    fn ask(
        &self,
        command: command_request::Command,
        wait: Duration,
    ) -> Result<agora_protocol::v1::CommandOk, Error> {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        self.request(
            command,
            "",
            Box::new(move |r| {
                let _ = tx.try_send(r);
            }),
        );
        match rx.recv_timeout(wait) {
            Ok(Ok(ok)) => Ok(ok),
            Ok(Err(code)) => Err(Error::new(ErrorCode::parse(&code))),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                Err(Error::new(ErrorCode::NodeTimeout))
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                Err(Error::new(ErrorCode::NodeOffline))
            }
        }
    }
}

impl crate::updates::ReleaseSource for Arc<MeshOut> {
    fn list(&self, channel: &str) -> Result<agora_protocol::v1::ReleaseListResult, Error> {
        let ok = self.ask(
            command_request::Command::ReleaseList(agora_protocol::v1::ReleaseList {
                channel: channel.into(),
            }),
            crate::updates::ANSWER_WAIT,
        )?;
        match ok.result {
            Some(agora_protocol::v1::command_ok::Result::ReleaseList(l)) => Ok(l),
            _ => Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "result")),
        }
    }

    fn fetch(
        &self,
        version: &str,
        target: &str,
    ) -> Result<
        (
            agora_protocol::v1::ReleaseFetchResult,
            Box<dyn crate::updates::ReleaseStream>,
        ),
        Error,
    > {
        let generation = self.release_generation()?;
        let ok = self.ask(
            command_request::Command::ReleaseFetch(agora_protocol::v1::ReleaseFetch {
                version: version.into(),
                target: target.into(),
            }),
            crate::updates::ANSWER_WAIT,
        )?;
        let Some(agora_protocol::v1::command_ok::Result::ReleaseFetch(r)) = ok.result else {
            return Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "result"));
        };
        if r.stream < FIRST_DYNAMIC_STREAM {
            return Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "stream"));
        }
        // Taken now: the hub sends nothing on it before this node's first credit.
        let rx = self.take_release(r.stream, generation)?;
        let stream = MeshReleaseStream {
            out: Arc::clone(self),
            generation,
            stream: r.stream,
            rx,
            ended: false,
        };
        Ok((r, Box::new(stream)))
    }
}

impl crate::mesh_server::RemoteLink for MeshOut {
    /// ADR-0074: the post as a whole command, so it carries its own id and the message it answers.
    /// ADR-0175 decision 6 (t-6332 B3): the node's own notice about its agent, as `MeshPost.node_notice`; refs, a post id and a person
    /// are never set on it.
    fn post_notice(
        &self,
        from_agent: &str,
        to: &str,
        word: &str,
        body: &str,
        link: &agora_mesh::broker::PostLink<'_>,
        done: Box<dyn FnOnce(Result<(), String>) + Send>,
    ) {
        let command = command_request::Command::MeshPost(agora_protocol::v1::MeshPost {
            to: to.to_string(),
            body: body.to_string(),
            origin: String::new(),
            from_agent: from_agent.to_string(),
            refs: Vec::new(),
            message_id: link.message_id.to_string(),
            reply_to: link.reply_to.to_string(),
            reply_to_node: link.reply_to_node.to_string(),
            from_person: String::new(),
            from_person_name: String::new(),
            post_id: String::new(),
            node_notice: word.to_string(),
            // ADR-0192: set only by the hub, on its own copies of the owner's message to every agent.
            broadcast: None,
        });
        self.queue(PostJob {
            from_agent: from_agent.to_string(),
            to: to.to_string(),
            body: String::new(),
            refs: Vec::new(),
            raw: Some((command, String::new())),
            done: Some(Box::new(move |r| {
                done(r.map(|_| ()).map_err(|e| e.code().to_owned()))
            })),
        });
    }

    fn post_linked(
        &self,
        from_agent: &str,
        to: &str,
        body: &str,
        refs: &[String],
        link: &agora_mesh::broker::PostLink<'_>,
        done: Box<dyn FnOnce(Result<(), String>) + Send>,
    ) {
        let command = command_request::Command::MeshPost(agora_protocol::v1::MeshPost {
            to: to.to_string(),
            body: body.to_string(),
            origin: String::new(),
            from_agent: from_agent.to_string(),
            refs: refs.to_vec(),
            message_id: link.message_id.to_string(),
            reply_to: link.reply_to.to_string(),
            reply_to_node: link.reply_to_node.to_string(),
            // t-3741: set only by the hub, for a person's post.
            from_person: String::new(),
            from_person_name: String::new(),
            // ADR-0147 Amendment B: set only by the hub, on its own channel fan-out.
            post_id: String::new(),
            // ADR-0175 decision 6 (t-6332): this node's notice about its own agent, from the node step; an agent's post never has one.
            node_notice: String::new(),
            // ADR-0192: set only by the hub, on its own copies of the owner's message to every agent.
            broadcast: None,
        });
        self.queue(PostJob {
            from_agent: from_agent.to_string(),
            to: to.to_string(),
            body: String::new(),
            refs: Vec::new(),
            raw: Some((command, String::new())),
            done: Some(Box::new(move |r| {
                done(r.map(|_| ()).map_err(|e| e.code().to_owned()))
            })),
        });
    }

    fn post(
        &self,
        from_agent: &str,
        to: &str,
        body: &str,
        refs: &[String],
        done: Box<dyn FnOnce(Result<(), String>) + Send>,
    ) {
        self.queue(PostJob {
            from_agent: from_agent.to_string(),
            to: to.to_string(),
            body: body.to_string(),
            refs: refs.to_vec(),
            raw: None,
            done: Some(Box::new(move |r| {
                done(r.map(|_| ()).map_err(|e| e.code().to_owned()))
            })),
        });
    }

    fn shared_task_release(&self) -> bool {
        self.shared_task_release
            .load(std::sync::atomic::Ordering::Acquire)
    }

    fn board(
        &self,
        from_agent: &str,
        project: &str,
        tool: &str,
        arguments_json: &str,
        done: Box<
            dyn FnOnce(Result<crate::mesh_server::BoardReply, crate::mesh_server::BoardError>)
                + Send,
        >,
    ) {
        let call = agora_protocol::v1::BoardCall {
            project_id: project.to_owned(),
            tool: tool.to_owned(),
            arguments_json: arguments_json.to_owned(),
            from_agent: from_agent.to_owned(),
            ..Default::default()
        };
        self.board_request(call, done);
    }

    fn release_dispatch(
        &self,
        from_agent: &str,
        project: &str,
        arguments_json: &str,
        reason: agora_protocol::v1::DispatchFailureReason,
        done: Box<
            dyn FnOnce(Result<crate::mesh_server::BoardReply, crate::mesh_server::BoardError>)
                + Send,
        >,
    ) {
        self.board_request(
            agora_protocol::v1::BoardCall {
                project_id: project.to_owned(),
                from_agent: from_agent.to_owned(),
                tool: "task_dispatch_release".into(),
                arguments_json: arguments_json.to_owned(),
                dispatch_failure_reason: reason as i32,
                ..Default::default()
            },
            done,
        );
    }

    fn take_next(
        &self,
        from_agent: &str,
        project: &str,
        run: [u8; 16],
        seq: u64,
        done: Box<
            dyn FnOnce(Result<crate::mesh_server::BoardReply, crate::mesh_server::BoardError>)
                + Send,
        >,
    ) {
        let call = agora_protocol::v1::BoardCall {
            project_id: project.to_string(),
            tool: agora_mesh::mcp::TAKE_NEXT_TOOL.to_string(),
            arguments_json: "{}".to_string(),
            origin: String::new(),
            from_agent: from_agent.to_string(),
            from_run_id: run.to_vec(),
            request_seq: seq,
            dispatch_ref: Vec::new(),
            reporting_run_id: Vec::new(),
            owner_context: None,
            dispatch_failure_reason: 0,
        };
        self.board_request(call, done);
    }

    fn report_github(
        &self,
        from_agent: &str,
        project: &str,
        arguments_json: &str,
        run: [u8; 16],
        done: Box<
            dyn FnOnce(Result<crate::mesh_server::BoardReply, crate::mesh_server::BoardError>)
                + Send,
        >,
    ) {
        self.board_request(
            agora_protocol::v1::BoardCall {
                project_id: project.to_string(),
                from_agent: from_agent.to_string(),
                tool: agora_mesh::mcp::GITHUB_REPORT_TOOL.to_string(),
                arguments_json: arguments_json.to_string(),
                reporting_run_id: run.to_vec(),
                ..Default::default()
            },
            done,
        );
    }

    fn checkpoint(
        &self,
        from_agent: &str,
        project: &str,
        arguments_json: &str,
        run: [u8; 16],
        done: Box<
            dyn FnOnce(Result<crate::mesh_server::BoardReply, crate::mesh_server::BoardError>)
                + Send,
        >,
    ) {
        // ADR-0156 slice 3 (t-3205 S8): the calling run goes with the checkpoint, and the hub takes it only from the holder's run.
        self.board_request(
            agora_protocol::v1::BoardCall {
                project_id: project.to_string(),
                from_agent: from_agent.to_string(),
                tool: agora_mesh::mcp::TASK_CHECKPOINT_TOOL.to_string(),
                arguments_json: arguments_json.to_string(),
                from_run_id: run.to_vec(),
                ..Default::default()
            },
            done,
        );
    }

    fn give(
        &self,
        from_agent: &str,
        project: &str,
        arguments_json: &str,
        run: [u8; 16],
        done: Box<
            dyn FnOnce(Result<crate::mesh_server::BoardReply, crate::mesh_server::BoardError>)
                + Send,
        >,
    ) {
        // ADR-0155 slice 2 (t-2128 S7c): the calling run goes with the leader's give, and the hub takes it only from the grant's bound run
        // live on this machine, as S8a's checkpoint (`BoardCall.from_run_id`).
        self.board_request(
            agora_protocol::v1::BoardCall {
                project_id: project.to_string(),
                from_agent: from_agent.to_string(),
                tool: agora_mesh::mcp::TASK_GIVE_TOOL.to_string(),
                arguments_json: arguments_json.to_string(),
                from_run_id: run.to_vec(),
                ..Default::default()
            },
            done,
        );
    }

    fn transfer(
        &self,
        from_agent: &str,
        project: &str,
        arguments_json: &str,
        run: [u8; 16],
        done: Box<
            dyn FnOnce(Result<crate::mesh_server::BoardReply, crate::mesh_server::BoardError>)
                + Send,
        >,
    ) {
        // t-3205 S11b: the calling run goes with the leader's hand-on, and the hub takes it only from the grant's bound run live on this
        // machine, as for a give.
        self.board_request(
            agora_protocol::v1::BoardCall {
                project_id: project.to_string(),
                from_agent: from_agent.to_string(),
                tool: agora_mesh::mcp::TASK_TRANSFER_TOOL.to_string(),
                arguments_json: arguments_json.to_string(),
                from_run_id: run.to_vec(),
                ..Default::default()
            },
            done,
        );
    }

    fn project_notices(
        &self,
        from_agent: &str,
        project: &str,
        arguments_json: &str,
        run: [u8; 16],
        done: Box<
            dyn FnOnce(Result<crate::mesh_server::BoardReply, crate::mesh_server::BoardError>)
                + Send,
        >,
    ) {
        // ADR-0130 Amendment C (t-6547): the calling run goes with the read, and the hub answers it only for that run of the caller.
        self.board_request(
            agora_protocol::v1::BoardCall {
                project_id: project.to_string(),
                from_agent: from_agent.to_string(),
                tool: agora_mesh::mcp::PROJECT_NOTICES_TOOL.to_string(),
                arguments_json: arguments_json.to_string(),
                from_run_id: run.to_vec(),
                ..Default::default()
            },
            done,
        );
    }

    fn claim_dispatched(
        &self,
        from_agent: &str,
        project: &str,
        arguments_json: &str,
        run: [u8; 16],
        dispatch_ref: &[u8],
        done: Box<
            dyn FnOnce(Result<crate::mesh_server::BoardReply, crate::mesh_server::BoardError>)
                + Send,
        >,
    ) {
        // ADR-0130 Amendment B: the hub's reference of the dispatch and the claiming run go with the claim, and only with it.
        let call = agora_protocol::v1::BoardCall {
            project_id: project.to_string(),
            tool: "task_claim".to_string(),
            arguments_json: arguments_json.to_string(),
            origin: String::new(),
            from_agent: from_agent.to_string(),
            from_run_id: run.to_vec(),
            request_seq: 0,
            dispatch_ref: dispatch_ref.to_vec(),
            reporting_run_id: Vec::new(),
            owner_context: None,
            dispatch_failure_reason: 0,
        };
        self.board_request(call, done);
    }
}

impl MeshOut {
    /// A board call the node builds itself (`task_take_next`, a dispatch's claim), answered as [`RemoteLink::board`] is.
    fn board_request(
        &self,
        call: agora_protocol::v1::BoardCall,
        done: Box<
            dyn FnOnce(Result<crate::mesh_server::BoardReply, crate::mesh_server::BoardError>)
                + Send,
        >,
    ) {
        let candidate = match call.tool.as_str() {
            "task_claim" => Some(call.from_agent.clone()),
            agora_mesh::mcp::TAKE_NEXT_TOOL if call.request_seq != 0 => {
                Some(call.from_agent.clone())
            }
            "handoff" => serde_json::from_str::<serde_json::Value>(&call.arguments_json)
                .ok()
                .and_then(|v| {
                    v["task_id"].as_str()?;
                    v["to"].as_str().map(str::to_owned)
                }),
            _ => None,
        };
        let job = move |call| PostJob {
            from_agent: String::new(),
            to: String::new(),
            body: String::new(),
            refs: Vec::new(),
            raw: Some((command_request::Command::BoardCall(call), String::new())),
            done: Some(Box::new(move |r| {
                done(r.and_then(|ok| match ok.and_then(|o| o.result) {
                    Some(agora_protocol::v1::command_ok::Result::BoardResult(b)) => {
                        Ok(crate::mesh_server::BoardReply {
                            shared: b.shared,
                            result_json: b.result_json,
                        })
                    }
                    _ => Err(crate::mesh_server::BoardError::Link(
                        "protocol.invalid_message",
                    )),
                }))
            })),
        };
        let capture = candidate.as_ref().and_then(|_| {
            self.anchor_capture
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
        });
        if let (Some(candidate), Some(capture)) = (candidate, capture) {
            let tx = self.jobs.lock().unwrap_or_else(|e| e.into_inner()).clone();
            if let (Some(tx), Ok(slot)) = (tx, capture.slots.try_acquire_owned()) {
                capture.runtime.spawn_blocking(move || {
                    let _slot = slot;
                    let mut call = call;
                    call.owner_context = capture
                        .spawner
                        .upgrade()
                        .and_then(|s| s.task_owner_context(&candidate, &call.project_id));
                    let _ = tx.send(job(call));
                });
                return;
            }
        }
        self.queue(job(call));
    }

    /// ADR-0119: hands one request of the node's own to the hub (`target_node` in its envelope, for a follow or a release). `done` is
    /// called once with the hub's answer, or the error code (`node.offline` when no hub connection is up). Must not block.
    pub fn request(
        &self,
        command: command_request::Command,
        target_node: &str,
        done: Box<dyn FnOnce(Result<agora_protocol::v1::CommandOk, String>) + Send>,
    ) {
        self.queue(PostJob {
            from_agent: String::new(),
            to: String::new(),
            body: String::new(),
            refs: Vec::new(),
            raw: Some((command, target_node.to_string())),
            done: Some(Box::new(move |r| {
                done(
                    r.map(Option::unwrap_or_default)
                        .map_err(|e| e.code().to_owned()),
                )
            })),
        });
    }

    /// [`Self::request`], with the refusal as it came: its code and its parameters (ADR-0170: a carried start's `reason` or `limit`
    /// reaches the asking agent as the target machine said it). The link's own failures carry their code alone.
    pub fn request_refusal(
        &self,
        command: command_request::Command,
        target_node: &str,
        done: Box<dyn FnOnce(Result<agora_protocol::v1::CommandOk, agora_protocol::Error>) + Send>,
    ) {
        self.queue(PostJob {
            from_agent: String::new(),
            to: String::new(),
            body: String::new(),
            refs: Vec::new(),
            raw: Some((command, target_node.to_string())),
            done: Some(Box::new(move |r| {
                done(r.map(Option::unwrap_or_default).map_err(|e| match e {
                    crate::mesh_server::BoardError::Hub(e) => e,
                    crate::mesh_server::BoardError::Link(code) => {
                        agora_protocol::Error::new(agora_protocol::ErrorCode::parse(code))
                    }
                }))
            })),
        });
    }
}

/// Posts sent on one connection and not yet answered, by the request id this node chose, with when each was sent. When the
/// connection ends they all fail with `node.offline`; one left unanswered for the post deadline fails with `node.timeout` (#915).
#[derive(Default)]
struct Posts {
    next: u64,
    waiting: std::collections::HashMap<String, (tokio::time::Instant, Done)>,
    /// When the waiting posts are looked at next (see [`Self::expire`]).
    next_check: Option<tokio::time::Instant>,
}

impl Posts {
    /// Fails every post sent more than `deadline` ago with `node.timeout`; a late answer to one then finds nothing. Called on every
    /// pass of the connection's loop (terminal frames included), so it only compares one instant, and looks at the posts at most
    /// every quarter of the deadline (capped at 1 s): a post fails up to that much after its deadline.
    fn expire(&mut self, deadline: Duration) {
        if self.waiting.is_empty() {
            return;
        }
        let now = tokio::time::Instant::now();
        if self.next_check.is_some_and(|at| now < at) {
            return;
        }
        self.next_check = Some(now + (deadline / 4).min(Duration::from_secs(1)));
        let late: Vec<String> = self
            .waiting
            .iter()
            .filter(|(_, (sent, _))| sent.elapsed() >= deadline)
            .map(|(id, _)| id.clone())
            .collect();
        for id in late {
            if let Some((_, done)) = self.waiting.remove(&id) {
                done(Err(crate::mesh_server::BoardError::Link("node.timeout")));
            }
        }
    }
}

impl Drop for Posts {
    fn drop(&mut self) {
        for (_, (_, done)) in self.waiting.drain() {
            done(Err(crate::mesh_server::BoardError::Link("node.offline")));
        }
    }
}

#[derive(Debug)]
pub enum LinkError {
    Bad(String),
    Transport(String),
    Uplink(UplinkError),
    /// The hub closed the connection.
    Closed,
    /// Nothing arrived from the hub for [`SILENCE_DEADLINE`], or a frame could not be sent for as long: the link is dead
    /// even if the connection still looks open.
    Silent,
    /// The node's process was suspended (the machine slept, the process was stopped) for longer than [`PING_EVERY`]: the link is
    /// given up and dialled again at once, without waiting for the silence deadline or the backoff (ADR-0070).
    Suspended,
    /// What this machine's policy offers changed while the link was up: it is given up and dialled again at once, so the hub's
    /// next `Hello` has the new offers.
    OffersChanged,
    /// The hub answered with this error code (for enrollment: a wrong, expired or used code is `auth.unauthenticated`).
    Refused(String),
    /// t-6238: the hub holds another event at this node's `seq` and refused this one (`EventRefused`, `hub.event_divergent`), then
    /// ended the link. The node holds off ([`event_refused_wait`]) instead of sending it again at once.
    EventRefused {
        seq: u64,
    },
    /// The kept hub record cannot be read and none was read before ([`crate::hub_record::follows`]): the hub is not dialled.
    RecordUnreadable(String),
    /// ADR-0212: the event log is another hub's and could not be set aside ([`EventSink::belong_to`]): the hub is not dialled.
    RecordNotSetAside(String),
}

impl LinkError {
    /// What `agora status` shows for this error: a stable code and the detail as a parameter.
    pub fn link_state(&self) -> crate::link_state::LinkState {
        use crate::link_state::{LinkState, CLOSED, OTHER, UNREACHABLE};
        match self {
            Self::Transport(t) | Self::Bad(t) => LinkState::down_transport(t),
            Self::Refused(c) => LinkState::down_hub_refused(c),
            Self::EventRefused { seq } => {
                LinkState::down(crate::link_state::EVENT_REFUSED, &seq.to_string())
            }
            Self::RecordUnreadable(why) => {
                LinkState::down(crate::link_state::RECORD_UNREADABLE, why)
            }
            Self::RecordNotSetAside(why) => {
                LinkState::down(crate::link_state::RECORD_NOT_SET_ASIDE, why)
            }
            // Nothing answered, so nothing was ended by the hub: a dial that hung, or a link that went quiet (F517956).
            Self::Silent => LinkState::down(UNREACHABLE, "timed out"),
            Self::Closed | Self::Suspended | Self::OffersChanged => LinkState::down(CLOSED, ""),
            Self::Uplink(e) => LinkState::down(OTHER, &format!("{e:?}")),
        }
    }
}

impl From<TransportError> for LinkError {
    fn from(e: TransportError) -> Self {
        match e {
            // The hub ended the connection saying why (for example `protocol.producer_mismatch`): logged as that code.
            TransportError::Refused(code) => Self::Refused(code),
            e => Self::Transport(e.to_string()),
        }
    }
}

impl From<UplinkError> for LinkError {
    fn from(e: UplinkError) -> Self {
        Self::Uplink(e)
    }
}

/// The transport, TLS name and socket address the node actually dials for a hub URL.
pub fn split_url(url: &str) -> Result<(bool, String, String), LinkError> {
    let (tls, rest) = if let Some(r) = url.strip_prefix("wss://") {
        (true, r)
    } else if let Some(r) = url.strip_prefix("ws://") {
        (false, r)
    } else {
        return Err(LinkError::Bad("url must start with wss:// or ws://".into()));
    };
    // The authority ends at the path, the query or the fragment.
    let host_port = rest.split(['/', '?', '#']).next().unwrap_or("");
    // An IPv6 address is written `[v6]` or `[v6]:port` (what `agora join` stores): the host is the address without the brackets,
    // which is how the hub's certificate names it; the address to dial keeps them.
    let valid_port = |port: &str| {
        port.bytes().all(|b| b.is_ascii_digit()) && port.parse::<u16>().is_ok_and(|p| p != 0)
    };
    // t-966, RFC 6874: a scoped address is `[v6%25zone]`. The host (the TLS name) is the bare address, the address to dial carries
    // the zone as the system reads it (`[v6%zone]`): the URL's own text would dial zone `25…`. A `%` anywhere else is refused.
    let default_port = if tls { "443" } else { "80" };
    let no_host = || LinkError::Bad("url has no host".into());
    let (host, dial) = match host_port.strip_prefix('[') {
        Some(r) => {
            let (inside, after) = r.split_once(']').ok_or_else(no_host)?;
            let (address, zone) =
                agora_protocol::dial::url_ipv6_host(inside).ok_or_else(no_host)?;
            // Only a numeric zone is dialled: the system resolves no interface name in `[v6%eth0]:port` (it would end as
            // "unreachable"), and every URL of ours comes from a socket address's text, whose zone is the interface's number.
            if zone.is_some_and(|z| z.parse::<u32>().is_err()) {
                return Err(no_host());
            }
            let port = match after {
                "" => default_port,
                a => a
                    .strip_prefix(':')
                    .filter(|p| valid_port(p))
                    .ok_or_else(no_host)?,
            };
            let dial = match zone {
                Some(zone) => format!("[{address}%{zone}]:{port}"),
                None => format!("[{address}]:{port}"),
            };
            (address, dial)
        }
        None if host_port.contains('%') => return Err(no_host()),
        None => match host_port.rsplit_once(':') {
            Some((h, port)) if !h.contains(':') && valid_port(port) => (h, host_port.to_string()),
            Some(_) => return Err(no_host()),
            None => (host_port, format!("{host_port}:{default_port}")),
        },
    };
    if host.is_empty() {
        return Err(no_host());
    }
    Ok((tls, host.to_string(), dial))
}

fn connector(link: &HubLink) -> Result<tokio_rustls::TlsConnector, LinkError> {
    let bad = |e: &dyn std::fmt::Display| LinkError::Bad(e.to_string());
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    // F2415: one root only, the first certificate of the pinned PEM. Every PEM this node pins holds exactly one now; one pinned before
    // that may hold more, and its first is the one the owner signed (a record's check has always required it), so a certificate appended
    // to a takeover record is never trusted, without the folder being pinned again.
    let mut roots = rustls::RootCertStore::empty();
    let first = CertificateDer::pem_slice_iter(link.ca_pem.as_bytes())
        .next()
        .ok_or_else(|| bad(&"no certificate authority"))?;
    roots
        .add(first.map_err(|e| bad(&e))?)
        .map_err(|e| bad(&e))?;
    let chain: Vec<CertificateDer<'static>> =
        CertificateDer::pem_slice_iter(link.cert_pem.as_bytes())
            .collect::<Result<_, _>>()
            .map_err(|e| bad(&e))?;
    let key = PrivateKeyDer::from_pem_slice(link.key_pem.as_bytes()).map_err(|e| bad(&e))?;
    let cfg = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| bad(&e))?
        .with_root_certificates(roots)
        .with_client_auth_cert(chain, key)
        .map_err(|e| bad(&e))?;
    Ok(tokio_rustls::TlsConnector::from(Arc::new(cfg)))
}

fn frame(stream_id: u32, kind: u8, payload: Vec<u8>) -> Frame {
    Frame {
        stream_id,
        kind,
        seq: None,
        payload,
    }
}

async fn recv_expect<S>(conn: &mut Conn<S>, kind: u8) -> Result<Frame, LinkError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    match tokio::time::timeout(Duration::from_secs(15), conn.recv()).await {
        Ok(Ok(Some(f))) if f.stream_id == STREAM_CONTROL && f.kind == kind => Ok(f),
        Ok(Ok(Some(_))) => Err(LinkError::Transport("unexpected frame".into())),
        Ok(Ok(None)) => Err(LinkError::Closed),
        Ok(Err(e)) => Err(e.into()),
        Err(_) => Err(LinkError::Transport("the hub did not answer".into())),
    }
}

/// One connection's whole life: handshake, then stream events until it ends or `stop` is set.
pub async fn run_once(
    link: &HubLink,
    sink: &Arc<EventSink>,
    stop: &AtomicBool,
) -> Result<(), LinkError> {
    let offers = offers_for(link.state_dir.as_deref(), link.holder_confined.as_deref());
    run_once_noting(
        link,
        sink,
        stop,
        &AtomicBool::new(false),
        offers,
        None,
        None,
        Pace::ONE_BY_ONE,
    )
    .await
}

/// The last address the hub accepted, tied to its signed record. Process memory changes at every accepted run; a hint from a settled
/// connection can seed it after a restart. Only fast dials prefer it; it never adds an address or skips a check.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct LastDial {
    record: Option<String>,
    url: String,
}

impl LastDial {
    /// Moves the remembered address to index 0 when `pace` is not `ONE_BY_ONE` (a slow 25 s one-by-one round keeps the original
    /// order), `record` matches, and the address is still in `urls`; all other addresses keep their order behind it. A changed record
    /// or an address no longer in `urls` forgets the memory and leaves `urls` as given.
    fn prefer(&mut self, pace: Pace, record: Option<&str>, urls: &mut [String]) {
        if self.url.is_empty() {
            return;
        }
        if self.record.as_deref() != record {
            self.clear();
            return;
        }
        if pace == Pace::ONE_BY_ONE {
            return;
        }
        if let Some(pos) = urls.iter().position(|u| u == &self.url) {
            urls[..=pos].rotate_right(1);
        } else {
            self.clear();
        }
    }

    /// Updates memory after a dial run: remembers the address if the hub accepted this node; clears it if an address answered
    /// (`connected` is `Some`) but did not accept us (so the next round tries the link's own address first instead of ending on the
    /// remembered one again). If no address answered at all, keeps the memory for fast retries against a restarting hub.
    fn finish(&mut self, accepted: bool, connected: Option<(String, Option<String>)>) {
        match (accepted, connected) {
            (true, Some((url, record))) => {
                self.record = record;
                self.url = url;
            }
            (false, Some(_)) => self.clear(),
            _ => {}
        }
    }

    fn clear(&mut self) {
        self.record = None;
        self.url.clear();
    }
}

/// The `(url, record_hash)` of the address that answered the current dial, kept under one lock so both match.
type ConnectedDial = std::sync::Mutex<Option<(String, Option<String>)>>;

/// [`run_once`], and sets `accepted` once the hub has taken this connection (its `ResumeOk` arrived).
#[allow(clippy::too_many_arguments)]
async fn run_once_noting(
    link: &HubLink,
    sink: &Arc<EventSink>,
    stop: &AtomicBool,
    accepted: &AtomicBool,
    offers: PolicyOffers,
    connected: Option<&ConnectedDial>,
    last_dial: Option<&mut LastDial>,
    pace: Pace,
) -> Result<(), LinkError> {
    run_once_noting_with_together(
        link, sink, stop, accepted, offers, connected, last_dial, pace, None,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn run_once_noting_with_together(
    link: &HubLink,
    sink: &Arc<EventSink>,
    stop: &AtomicBool,
    accepted: &AtomicBool,
    offers: PolicyOffers,
    connected: Option<&ConnectedDial>,
    last_dial: Option<&mut LastDial>,
    pace: Pace,
    together_override: Option<bool>,
) -> Result<(), LinkError> {
    // ADR-0086 step 2: the link's own address first, then the addresses of the hub record this node keeps; the first that answers
    // with the pinned CA's certificate for its name is used. A node without a record dials as before.
    if let Some(dir) = link.state_dir.as_deref().filter(|_| link.devices.is_some()) {
        crate::hub_record::follows(dir).map_err(|e| LinkError::RecordUnreadable(e.to_string()))?;
    }
    let (mut urls, record_hash) =
        crate::hub_record::dial_urls_with_record(&link.url, link.state_dir.as_deref());
    // ADR-0197 (agent-249's M1, agent-258): the job runner turns on only after its machine check, at most its probe's limit after the
    // node's start (a node with jobs off has said so before its first dial: no wait). A `turn_on` later than the wait is offered from
    // the next connection. Before dialling, and never with a hub waiting for this node's first message, wait for that answer, asleep on the
    // runtime (never blocking it), so a connection made early still offers `job.v1` when this node runs jobs. Waited once: no answer
    // in time is taken as off, and every later dial goes at once.
    if let Some(mesh) = link.mesh.as_ref() {
        // A node asked to stop ends the wait too: its exit is never held for the answer.
        let answered = || stop.load(Ordering::Acquire) || mesh.jobs_decided();
        if !jobs_decided_within(answered, JOBS_DECISION_LIMIT).await {
            mesh.jobs_stop_waiting();
        }
    }
    // A node stopping by now makes no connection (its caller checks `stop` before anything it would report).
    if stop.load(Ordering::Acquire) {
        return Err(LinkError::Closed);
    }
    // t-4638: when every address is on this machine (a node beside its hub: the link's `localhost` and the record's host name), they
    // are dialled together and the first to answer is used. One after the other, each refused address cost a `LOOPBACK_ATTEMPT` of
    // every redial on Windows. Another machine's addresses keep the order, each with a head start (`pace`).
    let pace = pace.over(urls.len());
    if let Some(last) = last_dial {
        last.prefer(pace, record_hash.as_deref(), &mut urls);
    }
    // The names are looked up for this, which may hang away from home as a connection does: then they are not this machine's.
    let together = match together_override {
        Some(t) => t,
        None => {
            urls.len() > 1
                && tokio::time::timeout(pace.limit, all_on_this_machine(&urls))
                    .await
                    .unwrap_or(false)
        }
    };
    dial_round(
        &urls,
        (together, pace),
        accepted,
        async |urls: &[String]| dial_first(link, urls).await,
        |url: String| async move { connect_hub(&url).await },
        async |url: &str, tcp: TcpStream| secure_in_time(link, url, tcp).await,
        async |url: &str, stream: Dialled| {
            if let Some(mut pending) = connected.and_then(|c| c.lock().ok()) {
                *pending = Some((url.to_string(), record_hash.clone()));
            }
            talk_at(link, sink, stop, accepted, offers, url, stream).await
        },
    )
    .await
}

/// How long a dial waits for the node to know whether it runs jobs: the machine check's limit, and a little for its thread to start.
const JOBS_DECISION_LIMIT: Duration =
    Duration::from_secs(crate::jobs::probe::PROBE_LIMIT.as_secs() + 2);

/// Whether `decided` came true within `limit`, asked every 50 ms, asleep on the runtime in between (never blocking it); one already
/// true answers at once.
async fn jobs_decided_within(decided: impl Fn() -> bool, limit: Duration) -> bool {
    let until = tokio::time::Instant::now() + limit;
    loop {
        if decided() {
            return true;
        }
        if tokio::time::Instant::now() >= until {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// One round of dials over `urls`, in their order. With `together`, they are first dialled at once (`race`) and the first that
/// answers is talked to; if that ends before the hub accepted this node, the round goes on one address after the other, in order,
/// without the one already tried (t-4638, agent-204's review: a standby on this machine that answers first and refuses must not keep
/// the round from the hub that follows). Only the link's own address, refused as it would have been when dialled first, ends the round.
///
/// The addresses start in their order, each with a head start (`pace`), and only their TCP connections run side by side (t-17817). The
/// first that connects is secured (TLS, the pinned CA and the name) and only then talked to: by then the others are closed, and nothing
/// was said to them. An answer that does not count (another CA, a hub behind the one this node follows, a refusal that overtook an
/// address before it in the order) leaves the round to the addresses not judged yet.
async fn dial_round<T: Send + 'static, D, F>(
    urls: &[String],
    (together, pace): (bool, Pace),
    accepted: &AtomicBool,
    race: impl AsyncFnOnce(&[String]) -> Result<(usize, D), LinkError>,
    connect: impl Fn(String) -> F,
    secure: impl AsyncFn(&str, T) -> Result<D, LinkError>,
    talk: impl AsyncFn(&str, D) -> Result<(), LinkError>,
) -> Result<(), LinkError>
where
    F: std::future::Future<Output = Result<T, LinkError>> + Send + 'static,
{
    let mut last = None;
    // The addresses not judged yet, in their order; those connecting now are in `opening`.
    let mut left: std::collections::BTreeSet<usize> = (0..urls.len()).collect();
    if together {
        let (at, stream) = race(urls).await?;
        match talk(&urls[at], stream).await {
            Err(e) if !accepted.load(Ordering::Acquire) && (at != 0 || goes_on(&e)) => {
                last = Some(e);
                left.remove(&at);
            }
            other => return other,
        }
    }
    let mut opening = std::collections::BTreeMap::new();
    let mut dials = tokio::task::JoinSet::new();
    let mut next_at = tokio::time::Instant::now();
    loop {
        if opening.len() < pace.open && tokio::time::Instant::now() >= next_at {
            if let Some(at) = left.pop_first() {
                let dial = connect(urls[at].clone());
                let task = dials.spawn(async move {
                    let r = tokio::time::timeout(pace.limit, dial).await;
                    (at, r.unwrap_or(Err(LinkError::Silent)))
                });
                opening.insert(at, task.id());
                next_at = tokio::time::Instant::now() + pace.head_start;
            }
        }
        let another = !left.is_empty() && opening.len() < pace.open;
        let done = tokio::select! {
            done = dials.join_next() => done,
            () = tokio::time::sleep_until(next_at), if another => continue,
        };
        // Whatever this one brings, the next address need not wait for it any longer.
        next_at = tokio::time::Instant::now();
        let (at, r) = match done {
            None => break,
            Some(Ok(done)) => done,
            // A dial that panicked: its place is free again.
            Some(Err(e)) => {
                opening.retain(|_, task| *task != e.id());
                last = Some(more_telling(last, LinkError::Transport(e.to_string())));
                continue;
            }
        };
        opening.remove(&at);
        let url = &urls[at];
        let stream = match r {
            Ok(tcp) => secure(url, tcp).await,
            Err(e) => Err(e),
        };
        let stream = match stream {
            Ok(stream) => stream,
            Err(e) => {
                last = Some(more_telling(last, e));
                continue;
            }
        };
        dials.shutdown().await;
        left.extend(std::mem::take(&mut opening).into_keys());
        // ADR-0086 step 3: a hub behind the epoch this node follows (refused at its Welcome, before anything was resumed) is not the
        // end of this round: the next address may be the hub it follows. Neither is a refusal by one that overtook another.
        match talk(url, stream).await {
            Err(e)
                if !accepted.load(Ordering::Acquire)
                    && (goes_on(&e) || left.first().is_some_and(|first| *first < at)) =>
            {
                last = Some(more_telling(last, e));
            }
            other => return other,
        }
    }
    Err(last.unwrap_or(LinkError::Closed))
}

/// t-12911: of two addresses' errors in one round, the one that tells the person more; of two alike, the later. Only what is said:
/// which address is dialled, and when, does not depend on it.
fn more_telling(last: Option<LinkError>, e: LinkError) -> LinkError {
    use crate::link_state::{LinkState, CERTIFICATE, HUB_REFUSED, MACHINE_CERTIFICATE};
    let telling = |e: &LinkError| match e.link_state() {
        // A hub behind the one this node follows: it answered, but it is not the hub that counts.
        _ if goes_on(e) => 1,
        LinkState::Down { code, .. } if code == CERTIFICATE => 2,
        // The hub answered and refused this machine.
        LinkState::Down { code, .. } if code == HUB_REFUSED || code == MACHINE_CERTIFICATE => 3,
        _ => 0,
    };
    match last {
        Some(last) if telling(&last) > telling(&e) => last,
        _ => e,
    }
}

/// Whether a round goes on to the next address after `e`, met before the hub accepted this node: a hub behind the epoch it follows.
fn goes_on(e: &LinkError) -> bool {
    matches!(e, LinkError::Refused(c) if c == ErrorCode::HubSuperseded.as_str())
}

/// The conversation on one dialled stream to `url`.
async fn talk_at(
    link: &HubLink,
    sink: &Arc<EventSink>,
    stop: &AtomicBool,
    accepted: &AtomicBool,
    offers: PolicyOffers,
    url: &str,
    stream: Dialled,
) -> Result<(), LinkError> {
    let promotion_ca = matches!(&stream, Dialled::Tls(_))
        .then(|| ring::digest::digest(&ring::digest::SHA256, link.ca_pem.as_bytes()));
    macro_rules! talk {
        ($conn:expr) => {
            converse(
                $conn,
                sink,
                stop,
                link.commands.as_deref(),
                link.mesh_out.as_deref(),
                link.grants.clone(),
                link.mesh.clone(),
                link.spawner.clone(),
                link.shared.clone(),
                Liveness::DEFAULT,
                link.devices.clone(),
                accepted,
                link.certs.as_ref(),
                offers,
                link.state_dir.as_ref().map(|dir| crate::hub_record::Place {
                    dir: dir.clone(),
                    ca_pem: link.ca_pem.clone(),
                    pin: link.certs.clone(),
                }),
                promotion_ca,
            )
            .await
        };
    }
    match stream {
        Dialled::Tls(s) => talk!(within(SILENCE_DEADLINE, ws::connect(*s, url)).await?),
        Dialled::Plain(s) => talk!(within(SILENCE_DEADLINE, ws::connect(s, url)).await?),
    }
}

/// The TCP connection of every dial of the hub (`dial::connect_bounded_own`): each address of a name whose addresses are all on
/// this machine (loopback, or one of its own interface addresses) is given up after `dial::LOOPBACK_ATTEMPT` and counts as
/// refused. t-3387: a hub record names this machine's host name, which resolves to every interface address; a hub listening on
/// loopback only refuses each, and on Windows each refusal took about 2 s, so a node on the hub's machine spent about 22 s per
/// walk of them after a hub restart. When the system will not list its interfaces, only loopback names are bounded, as before.
pub(crate) async fn connect_hub_tcp(addr: &str) -> std::io::Result<TcpStream> {
    agora_protocol::dial::connect_bounded_own(addr, &own_addresses()).await
}

/// This machine's own interface addresses (none when the system will not list them).
fn own_addresses() -> Vec<std::net::IpAddr> {
    agora_platform::interface_addresses()
        .map(|v| v.into_iter().map(|a| a.ip).collect())
        .unwrap_or_default()
}

/// t-4638: whether every address of every URL resolves to this machine (loopback, or one of its own interface addresses), the same
/// rule as the short attempt limit (`dial::attempt_limit_own`). A URL that does not parse or resolve is not this machine's.
async fn all_on_this_machine(urls: &[String]) -> bool {
    let own = own_addresses();
    for url in urls {
        let Ok((_, _, addr)) = split_url(url) else {
            return false;
        };
        let Ok(addrs) = tokio::net::lookup_host(&addr).await else {
            return false;
        };
        let addrs: Vec<_> = addrs.collect();
        if agora_protocol::dial::attempt_limit_own(&addrs, &own).is_none() {
            return false;
        }
    }
    true
}

/// t-4638: every URL dialled at once ([`dial_hub`] each: TCP, then TLS against the pinned CA and the URL's name); the first to answer
/// is kept with its index in `urls`, and the others are cancelled (a connection one of them already made is dropped). The error is
/// the [`more_telling`] one of the dials.
async fn dial_first(link: &HubLink, urls: &[String]) -> Result<(usize, Dialled), LinkError> {
    let mut dials = tokio::task::JoinSet::new();
    for (at, url) in urls.iter().enumerate() {
        let (link, url) = (link.clone(), url.clone());
        dials.spawn(async move { (at, dial_hub(&link, &url).await) });
    }
    let mut last = None;
    while let Some(done) = dials.join_next().await {
        match done {
            // Returning drops `dials`: the other dials are cancelled.
            Ok((at, Ok(stream))) => return Ok((at, stream)),
            Ok((_, Err(e))) => last = Some(more_telling(last, e)),
            Err(e) => last = Some(more_telling(last, LinkError::Transport(e.to_string()))),
        }
    }
    Err(last.unwrap_or(LinkError::Closed))
}

/// One dial of the hub at `url`: TCP, then TLS against the pinned CA and the name in `url`.
async fn dial_hub(link: &HubLink, url: &str) -> Result<Dialled, LinkError> {
    // A dial that hangs (a hub that froze or went away mid-handshake) is given up after the silence deadline and tried again, so
    // a node never waits forever on a connection that will not finish.
    let dial = async { secure_hub(link, url, connect_hub(url).await?).await };
    match tokio::time::timeout(SILENCE_DEADLINE, dial).await {
        Ok(r) => r,
        Err(_) => Err(LinkError::Silent),
    }
}

/// The TCP connection of a dial of the hub at `url`; nothing is said on it yet. Each address of a name on this machine is given up
/// after half a second (`connect_hub_tcp`): on Windows a refused one would otherwise take two seconds of every redial.
async fn connect_hub(url: &str) -> Result<TcpStream, LinkError> {
    let (_, _, addr) = split_url(url)?;
    let tcp = connect_hub_tcp(&addr)
        .await
        .map_err(|e| LinkError::Transport(e.to_string()))?;
    // Keystrokes and echoes are small frames; do not let Nagle's algorithm hold them back.
    let _ = tcp.set_nodelay(true);
    // ADR-0193: an echo written after preview bytes waits behind at most 16 KiB of them in the kernel (Windows: as before).
    let _ = agora_platform::limit_unsent(&tcp, agora_platform::LINK_UNSENT_BYTES);
    Ok(tcp)
}

/// TLS on a connection to `url`, against the pinned CA and the name in `url`.
async fn secure_hub(link: &HubLink, url: &str, tcp: TcpStream) -> Result<Dialled, LinkError> {
    let (tls, host, _) = split_url(url)?;
    if !tls {
        return Ok(Dialled::Plain(tcp));
    }
    let name = ServerName::try_from(host).map_err(|e| LinkError::Bad(e.to_string()))?;
    let s = connector(link)?
        .connect(name, tcp)
        .await
        .map_err(|e| LinkError::Transport(e.to_string()))?;
    Ok(Dialled::Tls(Box::new(s)))
}

/// [`secure_hub`], given up after the silence deadline: a hub that froze takes a connection and never answers on it.
async fn secure_in_time(link: &HubLink, url: &str, tcp: TcpStream) -> Result<Dialled, LinkError> {
    match tokio::time::timeout(SILENCE_DEADLINE, secure_hub(link, url, tcp)).await {
        Ok(r) => r,
        Err(_) => Err(LinkError::Silent),
    }
}

enum Dialled {
    Tls(Box<tokio_rustls::client::TlsStream<TcpStream>>),
    Plain(TcpStream),
}

/// The WebSocket upgrade, given up after `limit`.
async fn within<T>(
    limit: Duration,
    f: impl std::future::Future<Output = Result<T, TransportError>>,
) -> Result<T, LinkError> {
    match tokio::time::timeout(limit, f).await {
        Ok(r) => Ok(r?),
        Err(_) => Err(LinkError::Silent),
    }
}

/// How a connection tells a live hub from a silent one: [`PING_EVERY`] and [`SILENCE_DEADLINE`] in production, shorter in tests.
#[derive(Clone, Copy, Debug)]
struct Liveness {
    ping_every: Duration,
    deadline: Duration,
    /// A wait for the next frame that took longer than this means the process was not running (see [`Wake`]).
    suspended_after: Duration,
    /// See [`POST_DEADLINE`].
    post_deadline: Duration,
    /// See [`REST`].
    rest: Duration,
}

impl Liveness {
    const DEFAULT: Self = Self {
        ping_every: PING_EVERY,
        deadline: SILENCE_DEADLINE,
        suspended_after: PING_EVERY,
        post_deadline: POST_DEADLINE,
        rest: REST,
    };
}

/// When the conversation last waited for the hub, on two clocks. The wait is at most [`REST`], so one that took longer than a ping
/// interval means the process did not run in between: the machine slept or the process was stopped. The monotonic clock sees a
/// stopped process; the wall clock also sees a machine that slept (on some systems the monotonic clock stands still in sleep). A
/// wall clock set forward by hand redials once, which costs nothing.
#[derive(Clone, Copy)]
struct Wake {
    mono: std::time::Instant,
    wall: std::time::SystemTime,
}

impl Wake {
    fn now() -> Self {
        Self {
            mono: std::time::Instant::now(),
            wall: std::time::SystemTime::now(),
        }
    }

    /// Whether more than `limit` passed since this mark on either clock.
    fn jumped(&self, limit: Duration) -> bool {
        self.mono.elapsed() > limit || self.wall.elapsed().is_ok_and(|d| d > limit)
    }
}

/// Ends once this machine slept, or the process was stopped, for more than `limit` while this ran ([`Wake`]; `now` reads the clocks).
async fn slept(limit: Duration, now: impl Fn() -> Wake) {
    loop {
        let before = now();
        tokio::time::sleep(REDIAL_STEP).await;
        if before.jumped(limit) {
            return;
        }
    }
}

/// [`slept`] until the hub took the connection (`accepted`). From then on the conversation watches for a sleep itself, and this neither
/// ends nor wakes the node again.
async fn slept_while_dialling(accepted: &AtomicBool, now: impl Fn() -> Wake) {
    let taken = async {
        while !accepted.load(Ordering::Acquire) {
            tokio::time::sleep(REDIAL_STEP).await;
        }
    };
    tokio::select! {
        biased;
        () = taken => {}
        () = slept(PING_EVERY, now) => return,
    }
    std::future::pending().await
}

/// Waits out `wait` before the next dial, less when the node stops. `true` when the machine slept meanwhile: the rest of the wait, made
/// for a hub that was out of reach where the machine then was, says nothing about where it woke (F517950).
async fn hold_off(wait: Duration, stop: &AtomicBool, now: impl Fn() -> Wake) -> bool {
    let stopped = async {
        while !stop.load(Ordering::Acquire) {
            tokio::time::sleep(REDIAL_STEP).await;
        }
    };
    tokio::select! {
        () = tokio::time::sleep(wait) => false,
        () = stopped => false,
        () = slept(PING_EVERY, now) => true,
    }
}

/// Sends one frame, but never waits longer than `limit` for it: a hub that stopped reading (frozen, or gone without a word)
/// fills the socket's buffer, and a send that waits forever would keep this connection from noticing that it is dead.
async fn put<S>(conn: &mut Conn<S>, f: &Frame, limit: Duration) -> Result<(), LinkError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    match tokio::time::timeout(limit, conn.send(f)).await {
        Ok(r) => Ok(r?),
        Err(_) => Err(LinkError::Silent),
    }
}

/// What this machine's policy lets a link offer, read at each dial: installs from the owner's list (ADR-0142) and an agent's own
/// updater (ADR-0166). A plain `bool` is installs alone.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PolicyOffers {
    pub installs: bool,
    pub self_updates: bool,
    /// ADR-0171: new folders (`files.folder_create`) and clones (`git.clone`) from the Start an agent dialog.
    pub folders: bool,
    pub clones: bool,
    /// ADR-0169 decision 6 (t-6003 S3b-3c): this machine's `flow` policy as it dials, for the window to show (`flow.give.v1`,
    /// `flow.check.v1`). Each give and check reads the policy again itself.
    pub flow: crate::daemon::FlowPolicy,
    /// ADR-0172: reading a project's GitHub through the machine's own `gh` login (`github.gh_read`).
    pub gh_read: bool,
    /// ADR-0019 Amendment D: a restart from the window (`node.restart`), under a supervisor that restarts this node.
    pub restart: bool,
    /// ADR-0067 Amendment A3: turning Tailscale access on or off from the window (`remote.from_window`), where a runner is installed.
    pub remote_access: bool,
    /// ADR-0067 Amendment B: the public name of a proxy from the window (`remote.from_window`), where its runner is installed.
    pub remote_proxy: bool,
    /// ADR-0160 Amendment A decision 7 (t-6584 step 8): this node keeps its confined agents through a restart (its holder does, under
    /// the `sandbox.hold` it started with). Not policy alone: it changes when the holder in use does.
    pub holder_confined: bool,
    /// ADR-0160 Amendment B: this node keeps its confined terminal agents (not its adapters) through a restart, on the evidence of its
    /// keeper session (`holder::holder_confined_terminals_offered`). Never together with `holder_confined`.
    pub holder_confined_terminals: bool,
    /// t-15499: agents of this machine run in a holder from an earlier version ([`crate::holder::HolderConfined::older_keeper`]).
    pub older_keeper: bool,
    /// ADR-0196 (B): this machine offers its agents' opens in the window (`links.open_in = window`).
    pub open_url: bool,
}

/// What this machine's policy lets a link offer now: read at each dial, and again while a link is up ([`offers_changed`]).
fn offers_for(
    state_dir: Option<&std::path::Path>,
    holder: Option<&crate::holder::HolderConfined>,
) -> PolicyOffers {
    PolicyOffers {
        installs: crate::agent_installs::offered_for(state_dir),
        self_updates: crate::self_updates::offered_for(state_dir),
        folders: crate::clones::folders_offered_for(state_dir),
        clones: crate::clones::clones_offered_for(state_dir),
        flow: crate::daemon::flow_policy_for(state_dir),
        gh_read: crate::github::connect::gh_read_offered_for(state_dir),
        restart: crate::updates::restart_offered_for(state_dir),
        remote_access: crate::remote_access::offered_for(state_dir),
        remote_proxy: crate::remote_proxy::offered_for(state_dir),
        holder_confined: holder.is_some_and(crate::holder::HolderConfined::offered),
        holder_confined_terminals: holder
            .is_some_and(crate::holder::HolderConfined::terminals_offered),
        older_keeper: holder.is_some_and(crate::holder::HolderConfined::older_keeper),
        open_url: crate::open_url::offered_for(state_dir),
    }
}

/// ADR-0160 Amendment A decision 7 (t-6584 step 8): `node.holder.confined.v1` while the dial's offers say this node keeps its confined
/// agents through a restart; never in the fixed list.
fn holder_confined_capability(offers: &PolicyOffers) -> Option<&'static str> {
    offers
        .holder_confined
        .then_some(agora_protocol::handshake::NODE_HOLDER_CONFINED_V1)
}

/// ADR-0160 Amendment B: `node.holder.confined_terminals.v1` while the dial's offers say this node keeps its confined terminal agents
/// (and not its adapters) through a restart; never in the fixed list, and never with the other word.
fn holder_confined_terminals_capability(offers: &PolicyOffers) -> Option<&'static str> {
    (offers.holder_confined_terminals && !offers.holder_confined)
        .then_some(agora_protocol::handshake::NODE_HOLDER_CONFINED_TERMINALS_V1)
}

/// t-15499: `node.keeper.older.v1` while the dial's offers say agents run in an older holder; never in the fixed list.
fn older_keeper_capability(offers: &PolicyOffers) -> Option<&'static str> {
    offers
        .older_keeper
        .then_some(agora_protocol::handshake::NODE_KEEPER_OLDER_V1)
}

/// Resolves once the connection the hub took has been up for [`OFFERS_STEADY`] and the machine's policy now offers something
/// other than `dialled`, the offers that dial read. Never during a handshake (it waits for `accepted`), and one redial per steady
/// period at most (the next link starts its clock at its own acceptance), so a policy file that flips back and forth cannot make the
/// node dial in a loop. The hub treats a node's offers as what its last `Hello` said, so without this a policy line changed after
/// the dial (turning `flow` on, say) is refused by the hub as a missing capability until the next link.
async fn offers_changed(
    state_dir: Option<std::path::PathBuf>,
    holder: Option<Arc<crate::holder::HolderConfined>>,
    dialled: PolicyOffers,
    accepted: &AtomicBool,
) {
    while !accepted.load(Ordering::Acquire) {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let steady = offers_steady();
    let up_at = tokio::time::Instant::now();
    let every = steady.clamp(Duration::from_millis(200), Duration::from_secs(5));
    loop {
        tokio::time::sleep(every).await;
        if up_at.elapsed() < steady {
            continue;
        }
        let dir = state_dir.clone();
        let holder = holder.clone();
        let now =
            tokio::task::spawn_blocking(move || offers_for(dir.as_deref(), holder.as_deref()))
                .await
                .unwrap_or(dialled);
        if now != dialled {
            return;
        }
    }
}

/// How long a connection has been up before a changed offer may end it, so that a policy file that flaps cannot make the node
/// dial in a loop: one redial per this long at most.
const OFFERS_STEADY: Duration = Duration::from_secs(30);

/// The end-to-end check's own wait (0: [`OFFERS_STEADY`]), so it waits a second, not half a minute. Built only for this crate's own
/// integration tests (the `test-clock` feature, turned on by the dev-dependency on itself); no program has it.
#[cfg(feature = "test-clock")]
static OFFERS_STEADY_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// How long a link must have been up before a changed offer may end it.
fn offers_steady() -> Duration {
    #[cfg(feature = "test-clock")]
    {
        let ms = OFFERS_STEADY_MS.load(Ordering::Relaxed);
        if ms != 0 {
            return Duration::from_millis(ms);
        }
    }
    OFFERS_STEADY
}

/// For a test in its own process: shortens the wait above.
#[doc(hidden)]
#[cfg(feature = "test-clock")]
pub fn set_offers_steady_for_test(steady: Duration) {
    OFFERS_STEADY_MS.store(
        u64::try_from(steady.as_millis()).unwrap_or(u64::MAX),
        Ordering::Relaxed,
    );
}

/// ADR-0169 (t-6003 S3b-3c): the flow words a node offers. `flow.v1` while its mesh writes teams (a flow is kept with its board's
/// team, and the owner's `FlowEnable` and `FlowStop` for that board come through the hub); `flow.give.v1` and `flow.check.v1` as its
/// policy lets a flow's gives reach its agents and its checks run here.
fn flow_capabilities(
    team_writer: bool,
    policy: crate::daemon::FlowPolicy,
) -> impl Iterator<Item = &'static str> {
    [
        team_writer.then_some(agora_protocol::handshake::FLOW_V1),
        policy
            .gives()
            .then_some(agora_protocol::handshake::FLOW_GIVE_V1),
        policy
            .checks()
            .then_some(agora_protocol::handshake::FLOW_CHECK_V1),
    ]
    .into_iter()
    .flatten()
}

/// ADR-0169 Amendment A decision 3 (t-6269 S3d-4c): a node with a mesh takes part in a shared project's flow (it keeps the owner's
/// statement the hub relays, checks its gives and runs its checks for the holder it recorded) while its policy lets a flow give here.
fn flow_shared_capability(mesh: bool, policy: crate::daemon::FlowPolicy) -> Option<&'static str> {
    (mesh && policy.gives()).then_some(agora_protocol::handshake::FLOW_SHARED_V1)
}

/// ADR-0169 Amendment D (t-11088 b4c): a node with a mesh keeps several flows a project: its own board runs each, and it keeps every
/// flow the hub relays for a shared project (`hub-teams.json`), checking each give and check against the one it names. Offered whatever
/// its policy: the word says what this build understands, and a machine whose policy gives no flow takes none (the hub relays to one
/// that agreed `flow.shared.v1` only); the hub adds a flow beside others only while every machine of the project's agents agreed it.
fn flow_many_capability(mesh: bool) -> Option<&'static str> {
    mesh.then_some(agora_protocol::handshake::FLOW_MANY_V1)
}

/// Adapt only the outgoing copy. A retry on a new link uses that link's agreement.
fn dispatch_reason_for_link(call: &mut agora_protocol::v1::BoardCall, agreed: &[String]) {
    use agora_protocol::v1::DispatchFailureReason::{NotDelivered, Unspecified};
    if call.tool == "task_dispatch_release"
        && call.dispatch_failure_reason() == NotDelivered
        && !agreed
            .iter()
            .any(|c| c == agora_protocol::handshake::TASK_NOT_DELIVERED_V1)
    {
        call.dispatch_failure_reason = Unspecified as i32;
    }
}

/// Refuse commands before local dispatch on a link that did not agree their capability.
fn command_not_agreed(req: &CommandRequest, agreed: &[String]) -> Option<CommandResponse> {
    use command_request::Command;
    let needed = match req.command.as_ref()? {
        Command::FlowCheckEnd(_) => agora_protocol::handshake::FLOW_CHECK_END_V1,
        Command::FlowStop(s) if !s.task_id.is_empty() => {
            agora_protocol::handshake::FLOW_STOP_TASK_V1
        }
        Command::JobCancel(_) | Command::JobTailRead(_) => agora_protocol::handshake::JOB_V1,
        _ => return None,
    };
    if agreed.iter().any(|c| c == needed) {
        return None;
    }
    let error = agora_protocol::Error::new(agora_protocol::ErrorCode::ProtocolCapabilityMissing)
        .with("capability", needed);
    Some(CommandResponse {
        request_id: req.request_id.clone(),
        result: Some(command_response::Result::Err(error.to_info())),
    })
}

/// ADR-0191 (t-11005): a node that runs a shared project's checks for the hub (a mesh, and its policy `flow = give_and_check`) ends one
/// when the hub's `FlowCheckEnd` names its run id.
fn flow_check_end_capability(
    mesh: bool,
    policy: crate::daemon::FlowPolicy,
) -> Option<&'static str> {
    (mesh && policy.checks()).then_some(agora_protocol::handshake::FLOW_CHECK_END_V1)
}

/// ADR-0169 Amendment H (t-17356): a node that takes a shared project's flow gives reads a relayed
/// `FlowStop` with non-empty `task_id` as a one-card stop without ending the whole flow.
fn flow_stop_task_capability(
    mesh: bool,
    policy: crate::daemon::FlowPolicy,
) -> Option<&'static str> {
    (mesh && policy.gives()).then_some(agora_protocol::handshake::FLOW_STOP_TASK_V1)
}

/// ADR-0175 decision 5 (t-6332): every node with a mesh keeps the hub's statement of a shared project's team (`hub-teams.json`, taken
/// only on this link: [`team_statement_answer`]), whether or not it writes teams, so the project's leader is known on every machine.
fn team_statement_capability(mesh: bool) -> Option<&'static str> {
    mesh.then_some(agora_protocol::handshake::TEAM_STATEMENT_V1)
}

impl From<bool> for PolicyOffers {
    fn from(installs: bool) -> Self {
        Self {
            installs,
            ..Self::default()
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn converse<S>(
    mut conn: Conn<S>,
    sink: &Arc<EventSink>,
    stop: &AtomicBool,
    commands: Option<&std::path::Path>,
    mesh_out: Option<&MeshOut>,
    grants: Option<Arc<crate::grants::Grants>>,
    mesh: Option<Arc<crate::mesh_server::MeshServer>>,
    spawner: Option<Arc<crate::spawn::Spawner>>,
    shared: Option<Arc<crate::shared_items::SharedItems>>,
    live: Liveness,
    devices: Option<Arc<crate::device_trust::DeviceTrust>>,
    accepted: &AtomicBool,
    certs: Option<&Arc<dyn CertSource>>,
    offers: impl Into<PolicyOffers>,
    record: Option<crate::hub_record::Place>,
    promotion_ca: Option<ring::digest::Digest>,
) -> Result<(), LinkError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let (answers_tx, mut answers) = tokio::sync::mpsc::unbounded_channel::<CommandResponse>();
    // Terminal frames from relay threads, bounded so a slow hub slows the thread (and, through the local socket,
    // makes the node's own pump resync) instead of growing a queue.
    let (relay_tx, mut relay_rx) = tokio::sync::mpsc::channel::<Frame>(256);
    // ADR-0088: preview frames, the lowest priority (ADR-0022): sent only while no answer and no terminal frame waits, and bounded, so
    // a slow hub slows the preview bridges (and through their own local connections, the node's preview pumps) and nothing else. Each
    // carries its connection's generation: a frame of a connection the hub already closed is dropped, never sent on a stream the hub
    // gave a new connection.
    let (preview_tx, mut preview_rx) = tokio::sync::mpsc::channel::<(u64, Frame)>(PREVIEW_QUEUE);
    let mut previews: std::collections::HashMap<u32, u64> = std::collections::HashMap::new();
    let mut budget = PreviewBudget::new();
    let mut next_preview: u64 = 0;
    let mut relays = Relays::default();
    // The worker for commands whose order matters; it ends when this connection (and so `ordered`) is dropped.
    let (ordered, ordered_rx) = std::sync::mpsc::channel::<(
        Option<std::path::PathBuf>,
        CommandRequest,
        tokio::sync::mpsc::UnboundedSender<CommandResponse>,
    )>();
    let ordered_grants = grants.clone();
    std::thread::spawn(move || {
        // One connection to the node's control socket for all keystrokes: a new connection per key would cost more than
        // the key. It is opened on first use and again after any error.
        let mut kept: Option<crate::control::Client> = None;
        while let Ok((socket, req, tx)) = ordered_rx.recv() {
            let _ = tx.send(run_local_on(
                &mut kept,
                socket.as_deref(),
                req,
                ordered_grants.as_deref(),
            ));
        }
    });
    // Messages this node's agents send to agents on other nodes go out on this connection while it is up.
    let (mut jobs, mut release_out) = match mesh_out.map(MeshOut::connect) {
        Some(m) => (Some(m.jobs), Some(m.release_out)),
        None => (None, None),
    };
    let _disconnect = Disconnect {
        out: mesh_out,
        mesh: mesh.as_deref(),
    };
    let mut posts = Posts::default();
    let mut capabilities = CAPABILITIES.to_vec();
    // The node knows by now whether it runs jobs (`run_once_noting` waits for it before dialling); this one answer both offers `job.v1`
    // and decides whether the jobs are said again below.
    let jobs_enabled = mesh.as_ref().is_some_and(|m| m.jobs_enabled());
    if jobs_enabled {
        capabilities.push(agora_protocol::handshake::JOB_V1);
        // t-12005: and says what a running one uses.
        capabilities.push(agora_protocol::handshake::JOB_RESOURCES_V1);
    }
    let has_handoffs = mesh.as_ref().is_some_and(|mesh| mesh.has_handoffs());
    if has_handoffs {
        capabilities.push(agora_protocol::handshake::TASK_HANDOFF_V1);
    }
    // ADR-0019 Amendment A: offered only under a supervisor that restarts into an update and names the program it runs, so a window
    // offers no update to a node that would only answer `update.supervisor_too_old`.
    if crate::updates::supervised_for_updates() {
        capabilities.push(crate::updates::CAPABILITY);
    }
    // ADR-0112: offered only when the node's policy allows the hub-wide view (`mesh.fleet`), so a hub never sees it agreed otherwise.
    if mesh.as_ref().is_some_and(|mesh| mesh.fleet_allowed()) {
        capabilities.push(agora_protocol::handshake::FLEET_STATUS_V1);
    }
    // ADR-0156 slice 2 (t-2155): offered only while this node's agents may reach the hub (`mesh.remote`): it lists `quota_status` and
    // `task_route_advice` and asks the hub for them.
    if mesh.as_ref().is_some_and(|mesh| mesh.quota_tools_allowed()) {
        capabilities.push(agora_protocol::handshake::QUOTA_VIEW_V1);
        // ADR-0130 Amendment C (t-6547): an agent's `project_notices`, asked of the hub as the plan-limit tools are.
        capabilities.push(agora_protocol::handshake::BOARD_PROJECT_NOTICES_V1);
    }
    // ADR-0119: offered only while the node's policy lets other machines ask it for helpers (`mesh.remote_helpers` with `mesh.remote`),
    // which is also what lets its own agents ask other machines.
    if spawner.as_ref().is_some_and(|s| s.remote_helpers_on()) {
        capabilities.push(agora_protocol::handshake::MESH_SPAWN_REMOTE);
    }
    // ADR-0122: offered only while this node's policy gives shared items (`share.items`), so the hub answers its list and fetches.
    if shared.as_ref().is_some_and(|s| s.on()) {
        capabilities.push(agora_protocol::handshake::SHARE_ITEMS);
    }
    let offers = offers.into();
    // ADR-0142 item 1: offered only while this machine's policy allows installs and the owner added a signed list.
    if offers.installs {
        capabilities.push(crate::agent_installs::CAPABILITY);
    }
    // ADR-0166: offered only while this machine's policy allows installs and self-updates. The hub agrees on it in its own step.
    if offers.self_updates {
        capabilities.push(crate::self_updates::CAPABILITY);
    }
    if commands.is_some() {
        capabilities.push(agora_protocol::handshake::AGENT_VERSIONS_V1);
    }
    // ADR-0171: each offered only while this machine's policy allows it. The hub agrees on them in its own step.
    if offers.folders {
        capabilities.push(crate::clones::FOLDER_CAPABILITY);
    }
    if offers.clones {
        capabilities.push(crate::clones::CLONE_CAPABILITY);
    }
    // ADR-0172: offered only while this machine's policy reads GitHub through its own login.
    if offers.gh_read {
        capabilities.push(agora_protocol::handshake::GITHUB_GH_READ_V1);
    }
    // ADR-0019 Amendment D (t-6297): offered only under a supervisor that restarts this node and while its policy has `node.restart`
    // on, so a window never offers a restart the node would refuse for those reasons.
    if offers.restart {
        capabilities.push(agora_protocol::handshake::NODE_RESTART_V1);
    }
    // ADR-0196 (B): offered only while the machine's policy sends its agents' opens to the window, and its agents have their socket
    // to ask on; a window without it shows no offer and the node answers no `OpenUrlTake`.
    if offers.open_url && mesh.is_some() {
        capabilities.push(agora_protocol::handshake::OPEN_URL_V1);
    }
    // ADR-0196 (D2): offered where the node can read a process's arguments, so it says the browsers in its agents' trees and ends one
    // on `BrowserClose`.
    if agora_platform::BROWSERS_SUPPORTED {
        capabilities.push(agora_protocol::handshake::BROWSER_SEEN_V1);
        // t-11594: and says each once, not every 5 minutes, to a hub that keeps them.
        capabilities.push(agora_protocol::handshake::BROWSER_SEEN_KEPT_V1);
    }
    // ADR-0088 Amendment B (t-11655): this node withdraws a suggestion it made when the port stops listening (`PreviewSuggestionGone`);
    // it says none while the owner has `preview.notice_ports = off`, as it suggests none.
    capabilities.push(agora_protocol::handshake::PREVIEW_SUGGEST_GONE_V1);
    // ADR-0160 Amendment A decision 7 (t-6584 step 8): offered only while this node keeps its confined agents through a restart, so the
    // window's restart and update dialogs count them as kept on this machine only then.
    capabilities.extend(holder_confined_capability(&offers));
    capabilities.extend(holder_confined_terminals_capability(&offers));
    capabilities.extend(older_keeper_capability(&offers));
    // ADR-0067 Amendment A3 (t-6760): offered only where the program installed the runner and the policy allows it.
    if offers.remote_access {
        capabilities.push(agora_protocol::handshake::REMOTE_ACCESS_V1);
    }
    // ADR-0067 Amendment B (t-15510): likewise, its own capability; a hub never takes A3's for it.
    if offers.remote_proxy {
        capabilities.push(agora_protocol::handshake::REMOTE_PROXY_V1);
    }
    if mesh.as_ref().is_some_and(|mesh| mesh.remote_allowed()) {
        capabilities.push(agora_protocol::handshake::TASK_NOT_DELIVERED_V1);
        capabilities.push(agora_protocol::handshake::BOARD_SUBTASKS_V1);
        capabilities.push(agora_protocol::handshake::BOARD_EDIT_V1);
        capabilities.push(agora_protocol::handshake::BOARD_HISTORY_V1);
        // ADR-0156 slice 3 (t-3205 S8a): its agents write their checkpoints on a shared project's board through the hub, which lists
        // `task_checkpoint` there only once the hub agreed on it too (the agreed words are both sides' offers).
        capabilities.push(agora_protocol::handshake::TASK_CHECKPOINT_SHARED_V1);
        // ADR-0156 slice 3 (t-3205 S8b step 2e): an agent here can be the target of the hub's hand-on of a shared-board task: this
        // node answers `TaskCheckpointProbe` and claims under the hub's transfer reference, with the checkpoint in the prompt.
        capabilities.push(agora_protocol::handshake::TASK_TRANSFER_TARGET_V1);
    }
    if mesh.as_ref().is_some_and(|mesh| mesh.has_local_boards()) {
        capabilities.push(agora_protocol::handshake::BOARD_LOCAL_REVIEW_V1);
        // ADR-0125 Amendment E (t-17355): a person's Return of a report there takes words, kept with the report (`TaskReview.return_note`)
        // on disk and given to the next agent that takes the card.
        capabilities.push(agora_protocol::handshake::BOARD_REVIEW_NOTE_V1);
        // ADR-0156 slice 3 (t-3205 S5): it takes the owner's transfer of a card on those boards.
        capabilities.push(agora_protocol::handshake::TASK_TRANSFER_V1);
        // ADR-0163 (t-6186): and the owner's edits of a card there: a new card in a stage, a change, a place and a reopen.
        capabilities.push(agora_protocol::handshake::BOARD_STAGE_V1);
        // ADR-0163 Amendment A (t-6360): and a person's Mark done / Send to review there.
        capabilities.push(agora_protocol::handshake::BOARD_FINISH_V1);
        // ADR-0163 Amendment B: and takes a finish there only signed by the owner's device (`Grants::board_finish`).
        capabilities.push(agora_protocol::handshake::BOARD_FINISH_SIGNED_V1);
        // ADR-0163 (t-6381): and reads a card there for a window (`TaskRead`), so a machine's card opens its details.
        capabilities.push(agora_protocol::handshake::TASK_READ_LOCAL_V1);
        // ADR-0195: and counts a dependency in Review there as met for starting a card, not for finishing it (`waits_on_review`).
        capabilities.push(agora_protocol::handshake::BOARD_REVIEW_DEPS_V1);
    }
    capabilities.extend(team_statement_capability(mesh.is_some()));
    // ADR-0155 (t-2125 slice 2b-3b): this node writes its node-local boards' teams and tells its hub of them.
    if mesh.as_ref().is_some_and(|mesh| mesh.team_writer()) {
        capabilities.push(agora_protocol::handshake::TEAM_V1);
        capabilities.push(agora_protocol::handshake::TEAM_SPECIALISTS_V1);
        // ADR-0185 step 14 (t-9230): and takes a pinned specialist flow on those boards, as the hub does on shared ones.
        capabilities.push(agora_protocol::handshake::FLOW_SPECIALISTS_V1);
        // ADR-0155 slice 2 (t-2128 S5a): it takes the owner's grant to a project's leader on those boards, and the leader's gives.
        capabilities.push(agora_protocol::handshake::TEAM_LEADER_GIVE_V1);
        // t-2128 S8: and it checks a leader's give on a shared project as the hub carries it (`TaskDispatch.leader_give`).
        capabilities.push(agora_protocol::handshake::TEAM_LEADER_GIVE_TARGET_V1);
        // ADR-0156 slice 3 (t-3205 S7b): and the leader's `task_transfer` under a grant holding `move_on_quota`.
        capabilities.push(agora_protocol::handshake::TEAM_MOVE_ON_QUOTA_V1);
    }
    capabilities.extend(flow_capabilities(
        mesh.as_ref().is_some_and(|mesh| mesh.team_writer()),
        offers.flow,
    ));
    capabilities.extend(flow_shared_capability(mesh.is_some(), offers.flow));
    capabilities.extend(flow_many_capability(mesh.is_some()));
    capabilities.extend(flow_check_end_capability(mesh.is_some(), offers.flow));
    capabilities.extend(flow_stop_task_capability(mesh.is_some(), offers.flow));
    // t-3205 S11a: an agent here can be the target of a leader's hand-on on a shared project, which this node checks itself; offered
    // only while its policy lets leaders give at all (the policy the node started with, checked again at each probe and dispatch).
    if mesh
        .as_ref()
        .is_some_and(|mesh| mesh.leader_transfer_target_offered())
    {
        capabilities.push(agora_protocol::handshake::TEAM_MOVE_ON_QUOTA_TARGET_V1);
    }
    let promotion_offered = promotion_ca.is_some()
        && mesh
            .as_ref()
            .is_some_and(|mesh| mesh.has_local_boards() && mesh.remote_allowed());
    let promotion_capability = agora_protocol::handshake::BOARD_JOIN_V2;
    if promotion_offered {
        capabilities.push(promotion_capability);
    }
    if mesh
        .as_ref()
        .is_some_and(|mesh| mesh.kept_tasks_available())
    {
        capabilities.push(agora_protocol::handshake::BOARD_JOIN_REPEAT_V1);
    }
    // ADR-0131: offered only while the node's policy allows it (`mesh.take_next`) and its mesh reaches the hub.
    if mesh.as_ref().is_some_and(|mesh| mesh.take_next_offered()) {
        capabilities.push(agora_protocol::handshake::BOARD_TAKE_NEXT_V1);
    }
    let has_notices = mesh
        .as_ref()
        .is_some_and(|mesh| mesh.has_acceptance_notices());
    let notice_capability = agora_protocol::handshake::TASK_ACCEPTANCE_NOTICE_V1;
    if has_notices {
        capabilities.push(notice_capability);
    }
    // ADR-0156 slice 1: offered only while the machine's `quota.share_to_projects` is on (the sink then holds the agreement), so a
    // hub never agrees on route rows from a machine that keeps its plan limits to itself.
    let quota_routes = sink.quota_routes().cloned();
    if quota_routes.is_some() {
        capabilities.push(agora_protocol::handshake::QUOTA_ROUTES_V1);
    }
    // ADR-0146 (t-6185): offered by a daemon whose GitHub preparation reads the answer (the sink then holds the agreement).
    let github_receipts = sink.github_receipts().cloned();
    if github_receipts.is_some() {
        capabilities.push(agora_protocol::handshake::GITHUB_ACTION_RECEIPTS_V1);
    }
    // ADR-0173 (t-5974): offered only while the machine's `workspace.held_notice` is on (the sink then holds the agreement), so a hub
    // never agrees on a folder's held paths from a machine that keeps them to itself.
    let held_notice = sink.held_notice().cloned();
    if held_notice.is_some() {
        capabilities.push(agora_protocol::handshake::WORKSPACE_HELD_NOTICE_V1);
    }
    // ADR-0086 step 2: a node that can check a hub record (it has its trusted devices and a place to keep one) takes the hub's.
    let record = record.filter(|_| devices.is_some());
    if record.is_some() {
        capabilities.push(crate::hub_record::CAPABILITY);
    }
    let kept = match &record {
        Some(p) => crate::hub_record::follows(&p.dir)
            .map_err(|e| LinkError::RecordUnreadable(e.to_string()))?,
        None => None,
    };
    let known_hub_epoch = kept.as_ref().map_or(0, |r| r.epoch);
    // ADR-0086 step 3: the record itself goes with the epoch, so a hub behind can check it and step down (proof, not a claim).
    let mut up = Uplink::new(Arc::clone(sink), env!("CARGO_PKG_VERSION"), &capabilities)
        .with_known_hub_epoch(known_hub_epoch)
        .with_hub_record(kept);
    conn.send(&frame(
        STREAM_CONTROL,
        kinds::HELLO,
        up.hello()?.encode_to_vec(),
    ))
    .await?;
    let welcome = Welcome::decode(
        recv_expect(&mut conn, kinds::WELCOME)
            .await?
            .payload
            .as_slice(),
    )
    .map_err(|_| LinkError::Transport("bad welcome".into()))?;
    up.on_welcome(&welcome)?;
    // ADR-0086 step 3: after a takeover (epoch 2 or more) a hub behind the epoch this node follows is never served, whatever
    // certificate it presented (the old hub, back or still running on the other side of a partition). Before any takeover a hub
    // without its record (restored from an older backup) is still served: refusing it would strand every node on epoch 1.
    if known_hub_epoch >= 2 && welcome.hub_epoch < known_hub_epoch {
        crate::log_line!(
            "link: refused a hub behind: it is at epoch {}, this node follows epoch {known_hub_epoch}",
            welcome.hub_epoch
        );
        return Err(LinkError::Refused(ErrorCode::HubSuperseded.as_str().into()));
    }
    if let Some(p) = &record {
        let (dir, epoch) = (p.dir.clone(), welcome.hub_epoch);
        // Written only when the epoch changed.
        let note = move || crate::hub_record::note_connected(&dir, epoch);
        let _ = tokio::task::spawn_blocking(note).await;
    }
    if let (Some(out), Some(spawner), true) = (
        mesh_out,
        spawner.as_ref(),
        welcome
            .capabilities
            .iter()
            .any(|c| c == agora_protocol::handshake::BOARD_TASK_ANCHORS_V1),
    ) {
        *out.anchor_capture.lock().unwrap_or_else(|e| e.into_inner()) = Some(AnchorCapture {
            runtime: tokio::runtime::Handle::current(),
            spawner: Arc::downgrade(spawner),
            slots: Arc::new(tokio::sync::Semaphore::new(4)),
        });
    }
    let promotion_authority = promotion_ca
        .filter(|_| {
            promotion_offered
                && welcome
                    .capabilities
                    .iter()
                    .any(|c| c == promotion_capability)
        })
        .map(|ca| {
            let mut context = ring::digest::Context::new(&ring::digest::SHA256);
            context.update(b"agora-board-join-authority-v1\0");
            context.update(ca.as_ref());
            context.update(&welcome.hub_epoch.max(1).to_be_bytes());
            let mut authority = [0; 32];
            authority.copy_from_slice(context.finish().as_ref());
            authority
        });
    let promotion_slot = Arc::new(tokio::sync::Semaphore::new(1));
    let handoffs_negotiated = has_handoffs
        && welcome
            .capabilities
            .iter()
            .any(|c| c == agora_protocol::handshake::TASK_HANDOFF_V1);
    // File writes are serialized. An in-flight write is enough; a later hub retry
    // can return its receipt without queueing unbounded blocking work on this link.
    let handoff_writer = Arc::new(tokio::sync::Semaphore::new(1));
    let notice_writer = Arc::new(tokio::sync::Semaphore::new(1));
    let notices_negotiated =
        has_notices && welcome.capabilities.iter().any(|c| c == notice_capability);
    if let Some(c) = certs {
        c.welcomed(&welcome.capabilities);
    }
    // ADR-0156 slice 1 (agent-113's review of step 1): route rows are recorded only while this hub agreed; a hub that did not would
    // refuse them. The word ends with this connection.
    let _quota_routes = quota_routes.as_ref().map(|a| {
        a.welcome(
            welcome
                .capabilities
                .iter()
                .any(|c| c == agora_protocol::handshake::QUOTA_ROUTES_V1),
        )
    });
    // ADR-0146 (t-6185): a prepared comment or review carries its receipt marker only while this hub agreed; the word ends with this
    // connection.
    let _github_receipts = github_receipts.as_ref().map(|a| {
        a.welcome(
            welcome
                .capabilities
                .iter()
                .any(|c| c == agora_protocol::handshake::GITHUB_ACTION_RECEIPTS_V1),
        )
    });
    // ADR-0173 (t-5974): a folder's held state is recorded only while this hub agreed; the word ends with this connection.
    let _held_notice = held_notice.as_ref().map(|a| {
        a.welcome(
            welcome
                .capabilities
                .iter()
                .any(|c| c == agora_protocol::handshake::WORKSPACE_HELD_NOTICE_V1),
        )
    });
    if let Some(out) = mesh_out {
        out.shared_task_release.store(
            welcome
                .capabilities
                .iter()
                .any(|c| c == agora_protocol::handshake::BOARD_EDIT_V1),
            std::sync::atomic::Ordering::Release,
        );
    }
    if let Some(m) = &mesh {
        m.hub_welcomed(&welcome.capabilities);
        if jobs_enabled
            && welcome
                .capabilities
                .iter()
                .any(|c| c == agora_protocol::handshake::JOB_V1)
        {
            let (mesh, events) = (Arc::clone(m), Arc::clone(sink));
            tokio::task::spawn_blocking(move || mesh.restate_jobs(&events));
        }
    }
    // ADR-0161: the agents' activity lines go only to a hub that agreed. This link's pacer starts with nothing sent, so its first look
    // sends every line there is (the resend at each welcome). The look (the chat board's lock, the redaction) runs off this loop, every
    // `POLL`, and hands what it found over (agora-ac's F1: input outranks output, so a keystroke never waits for it); the looking task
    // ends with this connection, at its next hand-over.
    let mut activity_lines = sink
        .activity()
        .filter(|_| {
            welcome
                .capabilities
                .iter()
                .any(|c| c == agora_protocol::handshake::AGENT_ACTIVITY_V1)
        })
        .map(|activity| {
            let (tx, rx) = tokio::sync::mpsc::channel::<Vec<agora_protocol::v1::AgentActivity>>(1);
            tokio::spawn(async move {
                loop {
                    let a = Arc::clone(&activity);
                    let look =
                        tokio::task::spawn_blocking(move || a.lines(crate::grants::now_ms()));
                    let lines = match look.await {
                        Ok(lines) => lines,
                        Err(e) => {
                            // Seen once: this link sends no more lines until the next welcome.
                            crate::log_line!("activity: the look ended: {e}");
                            break;
                        }
                    };
                    if tx.send(lines).await.is_err() {
                        break;
                    }
                    tokio::time::sleep(crate::activity::POLL).await;
                }
            });
            rx
        });
    let mut pacer = crate::activity::Pacer::default();
    // ADR-0166 step 3: a running updater's output lines go only to a hub that agreed; for any other they are dropped as they come.
    let self_update_lines = welcome
        .capabilities
        .iter()
        .any(|c| c == agora_protocol::handshake::AGENT_SELF_UPDATE_V1);
    conn.send(&frame(
        STREAM_CONTROL,
        kinds::RESUME,
        up.resume()?.encode_to_vec(),
    ))
    .await?;
    let ok = ResumeOk::decode(
        recv_expect(&mut conn, kinds::RESUME_OK)
            .await?
            .payload
            .as_slice(),
    )
    .map_err(|_| LinkError::Transport("bad resume".into()))?;
    let mut heard = Heard::now();
    let (mut up, replay) = beside(&mut conn, live, stop, &mut heard, move || {
        let replay = up.on_resume_ok(&ok);
        (up, replay)
    })
    .await?;
    let replay = replay?;
    accepted.store(true, Ordering::Release);
    send_replay(&mut conn, replay, live.deadline).await?;

    let limit = live.deadline;
    let mut last_ping = tokio::time::Instant::now();
    // t-2416: the trust files as they are before the hub's first offer, so a device trusted after it refused one gets that record
    // judged again without a restart (`hub_record::Retake`). One look at a time; a look only reads three files' metadata.
    let retake = Arc::new(std::sync::Mutex::new(crate::hub_record::Retake::default()));
    let retaking = Arc::new(AtomicBool::new(false));
    let mut last_retake = tokio::time::Instant::now();
    if let (Some(place), Some(devices)) = (&record, &devices) {
        let _ = retake.lock().unwrap_or_else(|e| e.into_inner()).look(
            place,
            devices,
            crate::grants::now_ms(),
        );
    }
    // Any frame counts, a `PONG` is only what an idle hub sends.
    heard.at = tokio::time::Instant::now();
    // t-13496: no step of this loop waits for the disk. A batch is read, and an acknowledgement kept, beside it.
    let mut reading: Option<tokio::task::JoinHandle<crate::uplink::BatchRead>> = None;
    let mut read = None;
    let acks = crate::uplink_disk::Acks::default();
    let mut waited = Wake::now();
    // When a batch was last looked for, and until when the events after it gather (t-19067): one after a silence leaves at once, those of
    // a stream in batches, as when this loop looked every [`TICK`].
    let mut last_read: Option<tokio::time::Instant> = None;
    let mut gather: Option<tokio::time::Instant> = None;
    // This turn came only to begin the gathering. Any other turn reads what there is, as always.
    let mut hold = false;
    let mut said: Option<Vec<agora_protocol::v1::AgentActivity>> = None;
    while !stop.load(Ordering::Acquire) {
        // First: after a suspension the silence deadline has passed too, but this one redials at once.
        if waited.jumped(live.suspended_after) {
            return Err(LinkError::Suspended);
        }
        if heard.at.elapsed() >= live.deadline {
            return Err(LinkError::Silent);
        }
        posts.expire(live.post_deadline);
        // Taken here and not only where the loop waits: a hub that sends without a pause must not hold the node's events up.
        if reading.as_ref().is_some_and(|r| r.is_finished()) {
            if let Some(done) = reading.take() {
                read = Some(done.await);
            }
        }
        if let Some(batch) = read.take() {
            let batch = batch.map_err(|e| LinkError::Transport(e.to_string()))?;
            for payload in up.take_batch(batch)? {
                put(
                    &mut conn,
                    &frame(STREAM_EVENTS, kinds::EVENT, payload),
                    limit,
                )
                .await?;
            }
        }
        if !std::mem::take(&mut hold) && reading.is_none() {
            reading = up.batch_due(BATCH)?.map(tokio::task::spawn_blocking);
            if reading.is_some() {
                last_read = Some(tokio::time::Instant::now());
            }
            gather = None;
        }
        // ADR-0171 (t-5890 step 2b): the clones' progress lines, memory only (kept by the sink only while this link agreed).
        for line in sink.take_clone_lines() {
            put(
                &mut conn,
                &frame(
                    STREAM_EVENTS,
                    kinds::REPO_CLONE_PROGRESS,
                    line.encode_to_vec(),
                ),
                limit,
            )
            .await?;
        }
        if let Some(lines) = said.take() {
            let now = crate::grants::now_ms();
            for line in pacer.due(lines, now) {
                put(
                    &mut conn,
                    &frame(STREAM_EVENTS, kinds::AGENT_ACTIVITY, line.encode_to_vec()),
                    limit,
                )
                .await?;
            }
        }
        // After the events and the activity lines, a few at a time: a long updater never holds the loop up.
        let mut more_lines = false;
        if self_update_lines {
            let lines = sink.self_update_lines().take(SELF_UPDATE_LINES_PER_TICK);
            more_lines = lines.len() == SELF_UPDATE_LINES_PER_TICK;
            for line in lines {
                put(
                    &mut conn,
                    &frame(
                        STREAM_EVENTS,
                        kinds::AGENT_SELF_UPDATE_OUTPUT,
                        line.encode_to_vec(),
                    ),
                    limit,
                )
                .await?;
            }
        } else {
            sink.self_update_lines().clear();
        }
        if last_retake.elapsed() >= RETAKE_EVERY && !retaking.swap(true, Ordering::AcqRel) {
            last_retake = tokio::time::Instant::now();
            match (record.clone(), devices.clone()) {
                (Some(place), Some(devices)) => {
                    let (retake, retaking) = (Arc::clone(&retake), Arc::clone(&retaking));
                    tokio::task::spawn_blocking(move || {
                        // Cleared however the look ends (a panic too), so this link always looks again.
                        struct Done(Arc<AtomicBool>);
                        impl Drop for Done {
                            fn drop(&mut self) {
                                self.0.store(false, Ordering::Release);
                            }
                        }
                        let _done = Done(retaking);
                        let judged = retake.lock().unwrap_or_else(|e| e.into_inner()).look(
                            &place,
                            &devices,
                            crate::grants::now_ms(),
                        );
                        if let Some(Ok(_)) = judged {
                            crate::log_line!(
                                "hub record: one offered before was judged again and taken"
                            );
                        }
                    });
                }
                _ => retaking.store(false, Ordering::Release),
            }
        }
        if last_ping.elapsed() >= live.ping_every {
            put(
                &mut conn,
                &frame(STREAM_CONTROL, kinds::PING, Vec::new()),
                limit,
            )
            .await?;
            last_ping = tokio::time::Instant::now();
        }
        let pacing = budget.active();
        let probe_due = pacing && budget.probe_due();
        let now = tokio::time::Instant::now();
        let mut wait = live
            .rest
            .min(live.ping_every.saturating_sub(last_ping.elapsed()))
            .min(live.deadline.saturating_sub(heard.at.elapsed()));
        if more_lines || budget.looks_again() {
            wait = wait.min(TICK);
        }
        if !posts.waiting.is_empty() {
            wait = wait.min(live.post_deadline / 4);
        }
        if let Some(at) = gather {
            wait = wait.min(at.saturating_duration_since(now));
        }
        waited = Wake::now();
        let received = tokio::select! {
            biased;
            r = tokio::time::timeout(wait, heard.next(&mut conn)) => r,
            () = sink.link_wake().woken(), if gather.is_none() && reading.is_none() => {
                if waited.jumped(live.suspended_after) {
                    return Err(LinkError::Suspended);
                }
                gather = last_read.map(|at| at + TICK).filter(|at| *at > tokio::time::Instant::now());
                hold = gather.is_some();
                continue;
            }
            Some(lines) = async { match activity_lines.as_mut() { Some(rx) => rx.recv().await, None => std::future::pending().await } } => {
                if waited.jumped(live.suspended_after) {
                    return Err(LinkError::Suspended);
                }
                said = Some(lines);
                continue;
            }
            done = async { match reading.as_mut() { Some(r) => r.await, None => std::future::pending().await } } => {
                reading = None;
                read = Some(done);
                continue;
            }
            Some(answer) = answers.recv() => {
                if waited.jumped(live.suspended_after) {
                    return Err(LinkError::Suspended);
                }
                // G009 (t-580): every answer leaves through here; an error's text parameters lose the node's secret values.
                let answer = sink.answer_for_hub(answer);
                put(&mut conn, &frame(STREAM_COMMANDS, 1, answer.encode_to_vec()), limit).await?;
                // F1700: a slow send (a hub that reads slowly) is not a suspension; only the wait above is measured.
                waited = Wake::now();
                continue;
            }
            Some(f) = relay_rx.recv() => {
                if waited.jumped(live.suspended_after) {
                    return Err(LinkError::Suspended);
                }
                put(&mut conn, &f, limit).await?;
                waited = Wake::now();
                continue;
            }
            // Recheck terminal priority before a probe too. Never wait here for its reply.
            _ = std::future::ready(()), if probe_due && relay_rx.is_empty() && answers.is_empty() => {
                if waited.jumped(live.suspended_after) {
                    return Err(LinkError::Suspended);
                }
                put(&mut conn, budget.ping(), limit).await?;
                waited = Wake::now();
                continue;
            }
            // Keep FIFO order. Each bridge has one blocking producer, so a
            // queued small response gets its turn even during a large download.
            item = budget.next(&mut preview_rx, &previews, pacing), if relay_rx.is_empty() && answers.is_empty() => {
                if waited.jumped(live.suspended_after) {
                    return Err(LinkError::Suspended);
                }
                if let Some(f) = item {
                    let closes = f.kind == STREAM_CLOSE;
                    put(&mut conn, &f, limit).await?;
                    // The node closed the stream toward the hub: nothing later of this connection may follow, so it is forgotten now
                    // and the map holds only live connections (review of 6221f9c9).
                    if closes {
                        previews.remove(&f.stream_id);
                    }
                }
                waited = Wake::now();
                continue;
            }
            // ADR-0019 Amendment A: this node's credit and end on a release stream, behind answers and terminal frames.
            Some(f) = async { match release_out.as_mut() { Some(r) => r.recv().await, None => std::future::pending().await } }, if relay_rx.is_empty() && answers.is_empty() => {
                if waited.jumped(live.suspended_after) {
                    return Err(LinkError::Suspended);
                }
                put(&mut conn, &f, limit).await?;
                waited = Wake::now();
                continue;
            }
            Some(job) = async { match jobs.as_mut() { Some(j) => j.recv().await, None => std::future::pending().await } } => {
                // Checked before the job is taken apart, so a dropped job still tells its sender `node.offline`.
                if waited.jumped(live.suspended_after) {
                    return Err(LinkError::Suspended);
                }
                let (from_agent, to, body, refs, mut raw, done) = job.take();
                if let Some((command_request::Command::BoardCall(call), _)) = &mut raw {
                    dispatch_reason_for_link(call, &welcome.capabilities);
                    if call.tool == agora_mesh::mcp::TASK_RELEASE_TOOL {
                        let args = serde_json::from_str::<serde_json::Value>(&call.arguments_json).unwrap_or_default();
                        let task_id = args["task_id"].as_str().unwrap_or_default();
                        let mut reason = args["reason"].as_str().unwrap_or_default().to_owned();
                        sink.redact_task_text(&mut reason, agora_mesh::mcp::TASK_RELEASE_REASON_BYTES);
                        call.arguments_json = serde_json::json!({"task_id": task_id, "reason": reason}).to_string();
                    }
                    // ADR-0156 slice 3 (t-3205 S8): the holder's checkpoint summary is task text that leaves the node: redacted as a report.
                    if call.tool == agora_mesh::mcp::TASK_CHECKPOINT_TOOL {
                        if let Ok(mut args) = serde_json::from_str::<serde_json::Value>(&call.arguments_json) {
                            // One past the bound is left as it is, for the hub to refuse as the node's own board does: never cut to fit.
                            if let Some(serde_json::Value::String(text)) = args.get_mut("summary") {
                                if text.len() <= agora_core::task_transfer::MAX_SUMMARY_BYTES {
                                    sink.redact_task_text(text, agora_core::task_transfer::MAX_SUMMARY_BYTES);
                                }
                            }
                            call.arguments_json = args.to_string();
                        }
                    }
                    if matches!(call.tool.as_str(), "task_create" | agora_mesh::mcp::SUBTASK_TOOL) {
                        if let Ok(mut args) = serde_json::from_str::<serde_json::Value>(&call.arguments_json) {
                            let limits = agora_mesh::broker::Limits::default();
                            for (key, cap) in [("title", limits.max_title_bytes), ("detail", limits.max_body_bytes)] {
                                if let Some(serde_json::Value::String(text)) = args.get_mut(key) {
                                    sink.redact_task_text(text, cap);
                                }
                            }
                            if let Ok(mut fields) = agora_mesh::mcp::agent_task_metadata(&args) {
                                if args.get("labels").is_some() {
                                    agora_mesh::broker::redact_agent_task_fields(&mut fields, |text, cap| sink.redact_task_text(text, cap));
                                    args["labels"] = serde_json::json!(fields.labels);
                                }
                            }
                            call.arguments_json = args.to_string();
                        }
                    }
                }
                posts.next += 1;
                let id = format!("m{}", posts.next);
                let (raw, target_node) = match raw {
                    Some((command, target)) => (Some(command), target),
                    None => (None, String::new()),
                };
                let req = CommandRequest {
                    request_id: id.clone(),
                    idempotency_key: String::new(),
                    target_node,
                    command: Some(raw.unwrap_or_else(|| command_request::Command::MeshPost(
                        agora_protocol::v1::MeshPost { to, body, from_agent, refs, ..Default::default() },
                    ))),
                };
                posts.waiting.insert(id, (tokio::time::Instant::now(), done));
                put(&mut conn, &frame(STREAM_COMMANDS, 0, req.encode_to_vec()), limit).await?;
                waited = Wake::now();
                continue;
            }
        };
        if let Ok(Ok(Some(_))) = &received {
            heard.at = tokio::time::Instant::now();
        }
        match received {
            Err(_) => {}
            Ok(Ok(None)) => return Err(LinkError::Closed),
            Ok(Err(e)) => return Err(e.into()),
            Ok(Ok(Some(f))) => match (f.stream_id, f.kind) {
                (STREAM_CONTROL, kinds::PONG) => budget.pong(&f.payload),
                (STREAM_EVENTS, kinds::EVENT_ACK) => {
                    if let Ok(a) = EventAck::decode(f.payload.as_slice()) {
                        acks.take(sink, a.up_to_seq);
                    }
                }
                // t-6238: the hub holds another event at this number and ends the link after this frame; the node keeps the event in
                // its buffer and holds off (a garbled frame still counts as a refusal, of an unknown number).
                (STREAM_EVENTS, kinds::EVENT_REFUSED) => {
                    let seq = EventRefused::decode(f.payload.as_slice()).map_or(0, |r| r.seq);
                    return Err(LinkError::EventRefused { seq });
                }
                // A command the hub routes to this node: run it locally, answer when it is done.
                (STREAM_COMMANDS, 0) => {
                    let Ok(req) = CommandRequest::decode(f.payload.as_slice()) else {
                        continue;
                    };
                    // ADR-0039 amendment B: only the hub asks a node to hand over its local board work, so it is answered here,
                    // where the hub's commands enter, and never through the local control socket.
                    // ADR-0061: what the hub carries from a person's device is verified here against this machine's trusted devices.
                    if matches!(
                        req.command,
                        Some(
                            command_request::Command::DeviceEndorse(_)
                                | command_request::Command::DeviceRevoke(_)
                        )
                    ) {
                        let devices = devices.clone();
                        let tx = answers_tx.clone();
                        tokio::task::spawn_blocking(move || {
                            let _ = tx.send(device_answer(devices.as_deref(), req));
                        });
                        continue;
                    }
                    // ADR-0086 step 2: the hub's record, checked here against this machine's own trusted devices and kept.
                    if matches!(
                        req.command,
                        Some(command_request::Command::HubRecordOffer(_))
                    ) {
                        let devices = devices.clone();
                        let place = record.clone();
                        let tx = answers_tx.clone();
                        tokio::task::spawn_blocking(move || {
                            let _ =
                                tx.send(hub_record_answer(devices.as_deref(), place.as_ref(), req));
                        });
                        continue;
                    }
                    if let Some(command_request::Command::DeliverTaskAcceptanceNotice(notice)) =
                        &req.command
                    {
                        use agora_protocol::{Error, ErrorCode};
                        let Some(mesh) = mesh.as_ref().filter(|_| notices_negotiated) else {
                            let error = Error::new(ErrorCode::ProtocolCapabilityMissing)
                                .with("capability", notice_capability);
                            let _ = answers_tx.send(notice_answer(req.request_id, Err(error)));
                            continue;
                        };
                        let Ok(permit) = Arc::clone(&notice_writer).try_acquire_owned() else {
                            let _ = answers_tx.send(notice_answer(
                                req.request_id,
                                Err(Error::new(ErrorCode::MeshUnavailable)),
                            ));
                            continue;
                        };
                        let (mesh, tx, grants, notice) = (
                            Arc::clone(mesh),
                            answers_tx.clone(),
                            grants.clone(),
                            notice.clone(),
                        );
                        tokio::task::spawn_blocking(move || {
                            let answer = match mesh.stored_acceptance_notice(&notice) {
                                Ok(Some(receipt)) => Ok(receipt),
                                Err(error) => Err(error),
                                Ok(None) => {
                                    let gate = match (grants.as_deref(), req.command.as_ref()) {
                                        (Some(g), Some(command)) => {
                                            let now = crate::grants::now_ms();
                                            let legacy = command_request::Command::MeshPost(
                                                agora_protocol::v1::MeshPost {
                                                    to: notice.agent_id.clone(),
                                                    ..Default::default()
                                                },
                                            );
                                            g.gate(&legacy, now).and_then(|()| g.gate(command, now))
                                        }
                                        _ => Ok(()),
                                    };
                                    gate.and_then(|()| {
                                        mesh.deliver_acceptance_notice(
                                            notice,
                                            crate::daemon::now_ms(),
                                        )
                                    })
                                }
                            };
                            drop(permit);
                            let _ = tx.send(notice_answer(req.request_id, answer));
                        });
                        continue;
                    }
                    // ADR-0109: only the hub delivers here. Contents remain mesh data.
                    if let Some(command_request::Command::DeliverTaskHandoff(delivery)) =
                        &req.command
                    {
                        let Some(mesh) = mesh.as_ref().filter(|_| handoffs_negotiated) else {
                            let _ = answers_tx.send(handoff_not_taken(&req.request_id));
                            continue;
                        };
                        let Ok(permit) = Arc::clone(&handoff_writer).try_acquire_owned() else {
                            let _ = answers_tx.send(handoff_answer(
                                req.request_id,
                                Err(agora_protocol::Error::new(
                                    agora_protocol::ErrorCode::MeshUnavailable,
                                )),
                            ));
                            continue;
                        };
                        let (mesh, tx, grants, delivery) = (
                            Arc::clone(mesh),
                            answers_tx.clone(),
                            grants.clone(),
                            delivery.clone(),
                        );
                        tokio::task::spawn_blocking(move || {
                            // ADR-0109 decisions 3 and 4: an identical retry of a delivery already stored gets its receipt, even
                            // once the grant it came under has ended; that changes nothing on this node.
                            // ADR-0041/ADR-0020: anything else passes the grant check first: a `signed_commands` line that lists
                            // `mesh.task_handoff.v1` (or `mesh.*`) gates the hub's delivery as it gates a routed `mesh.post`, so the
                            // hub cannot widen this node's policy. Checked after negotiation (an unnegotiated delivery is answered
                            // above) and before anything is stored. The grant check may read the trusted-devices file, so it runs
                            // off the link's task.
                            let answer = match mesh.stored_handoff_receipt(&delivery) {
                                Ok(Some(receipt)) => Ok(receipt),
                                Err(error) => Err(error),
                                Ok(None) => match (grants.as_deref(), req.command.as_ref()) {
                                    (Some(g), Some(c)) => {
                                        let now = crate::grants::now_ms();
                                        let legacy = command_request::Command::MeshPost(
                                            agora_protocol::v1::MeshPost {
                                                to: delivery.agent_id.clone(),
                                                ..Default::default()
                                            },
                                        );
                                        g.gate(&legacy, now).and_then(|()| g.gate(c, now))
                                    }
                                    _ => Ok(()),
                                }
                                .and_then(|()| {
                                    mesh.deliver_handoff(delivery, crate::daemon::now_ms())
                                }),
                            };
                            drop(permit);
                            let _ = tx.send(handoff_answer(req.request_id, answer));
                        });
                        continue;
                    }
                    // t-3086 (threat model T13): a message another node's agent sent, with the `origin` the hub set from the sending
                    // link's certificate (ADR-0031), is delivered here, where the hub's commands enter. The local control socket
                    // refuses a `MeshPost`: any process of this node's user could name an origin there.
                    if matches!(&req.command, Some(command_request::Command::MeshPost(_))) {
                        let (mesh, grants, tx) = (mesh.clone(), grants.clone(), answers_tx.clone());
                        let (here, routed) = (sink.node_id().to_string(), commands.is_some());
                        // t-3741: a person's post is taken only on a link whose hub agreed `team_chat.post.v1`.
                        let persons = welcome
                            .capabilities
                            .iter()
                            .any(|c| c == agora_protocol::handshake::TEAM_CHAT_POST_V1);
                        // ADR-0192: a marked copy only on a link whose hub agreed `mesh.broadcast.v1`.
                        let broadcasts = welcome
                            .capabilities
                            .iter()
                            .any(|c| c == agora_protocol::handshake::MESH_BROADCAST_V1);
                        // t-17708: read in the link's own order, so a give the hub sends after this word is not one it speaks of.
                        let seen = mesh
                            .as_deref()
                            .and_then(|m| m.hub_statements())
                            .map(|teams| teams.gives_seen());
                        tokio::task::spawn_blocking(move || {
                            if let (
                                Some(mesh),
                                Some(seen),
                                Some(command_request::Command::MeshPost(post)),
                            ) = (mesh.as_deref(), &seen, &req.command)
                            {
                                mesh.card_let_go(post, seen);
                            }
                            let _ = tx.send(mesh_post_answer(
                                mesh.as_deref(),
                                grants.as_deref(),
                                routed,
                                Links {
                                    persons,
                                    broadcasts,
                                },
                                &here,
                                req,
                            ));
                        });
                        continue;
                    }
                    // ADR-0169 Amendment A decision 4 (t-6269 S3d-4a): the hub's check of a shared project's flow is taken here only, on
                    // a link that agreed `flow.shared.v1`, and answered when it ends; any other goes the control path, which refuses it.
                    if matches!(
                        &req.command,
                        Some(command_request::Command::FlowCheckRun(_))
                    ) && welcome
                        .capabilities
                        .iter()
                        .any(|c| c == agora_protocol::handshake::FLOW_SHARED_V1)
                        && mesh
                            .as_deref()
                            .is_some_and(|m| m.shared_flow_project(&req).is_some())
                    {
                        let (mesh, tx) = (mesh.clone(), answers_tx.clone());
                        tokio::task::spawn_blocking(move || {
                            shared_flow_check(mesh.as_deref(), req, tx)
                        });
                        continue;
                    }
                    // A specialist enable must never fall through to ordinary flow handling on an older link.
                    if matches!(
                        &req.command,
                        Some(command_request::Command::SpecialistFlowEnable(_))
                    ) && !welcome
                        .capabilities
                        .iter()
                        .any(|c| c == agora_protocol::handshake::FLOW_SPECIALISTS_V1)
                    {
                        let error = agora_protocol::Error::new(
                            agora_protocol::ErrorCode::ProtocolCapabilityMissing,
                        )
                        .with("capability", agora_protocol::handshake::FLOW_SPECIALISTS_V1);
                        let _ = answers_tx.send(CommandResponse {
                            request_id: req.request_id,
                            result: Some(command_response::Result::Err(error.to_info())),
                        });
                        continue;
                    }
                    // ADR-0191 (t-11005): the writer's end of a check is taken only on a link that agreed `flow.check_end.v1` (the hub
                    // sends it to no other); below, with the shared project's flow, it ends exactly that check.
                    if let Some(refused) = command_not_agreed(&req, &welcome.capabilities) {
                        let _ = answers_tx.send(refused);
                        continue;
                    }
                    // ADR-0169 Amendment A decision 1 (t-6269 S3d-1b): the owner's flow on a shared project, relayed by the hub, is
                    // kept here only, on a link that agreed `flow.shared.v1`; any other link's goes the control path, which refuses a
                    // shared project's (`protocol.invalid_message` `project_id`).
                    let shared_flow = welcome
                        .capabilities
                        .iter()
                        .any(|c| c == agora_protocol::handshake::FLOW_SHARED_V1)
                        .then(|| mesh.as_deref()?.shared_flow_project(&req))
                        .flatten();
                    if let Some(project) = shared_flow {
                        let ends_a_check = matches!(
                            &req.command,
                            Some(command_request::Command::FlowCheckEnd(_))
                        );
                        let (of, tx) = (mesh.clone(), answers_tx.clone());
                        let answer = move || {
                            let _ = tx.send(shared_flow_answer(of.as_deref(), req));
                        };
                        if ends_a_check {
                            // Names its check's run id, so its place among the flow's commands changes nothing: it waits for none.
                            tokio::task::spawn_blocking(answer);
                        } else {
                            in_project_order(mesh.as_deref(), &project, answer);
                        }
                        continue;
                    }
                    // ADR-0155 slice 2 (t-2128 S7b, agora-ac's F1): the hub's statement of a shared project's team is taken here only;
                    // the local control socket refuses it (`team.statement.local`), as it refuses a `MeshPost`.
                    if let Some(command_request::Command::TeamStatement(change)) = &req.command {
                        let project = agora_core::fold_project_id(&change.project_id).into_owned();
                        let (of, tx) = (mesh.clone(), answers_tx.clone());
                        in_project_order(mesh.as_deref(), &project, move || {
                            let _ = tx.send(team_statement_answer(of.as_deref(), req));
                        });
                        continue;
                    }
                    if matches!(
                        &req.command,
                        Some(
                            command_request::Command::BoardJoinV2(_)
                                | command_request::Command::BoardJoinCommit(_)
                        )
                    ) {
                        let (Some(authority), Some(mesh)) = (promotion_authority, mesh.as_ref())
                        else {
                            let error =
                                agora_protocol::Error::new(ErrorCode::ProtocolCapabilityMissing)
                                    .with("capability", promotion_capability);
                            let _ = answers_tx.send(promotion_answer(req.request_id, Err(error)));
                            continue;
                        };
                        let Ok(permit) = promotion_slot.clone().try_acquire_owned() else {
                            let error = agora_protocol::Error::new(ErrorCode::NodeResourceLimit)
                                .with("resource", "requests")
                                .with("limit", 1_i64);
                            let _ = answers_tx.send(promotion_answer(req.request_id, Err(error)));
                            continue;
                        };
                        let (mesh, sink, tx) =
                            (Arc::clone(mesh), Arc::clone(sink), answers_tx.clone());
                        let grants = grants.clone();
                        tokio::task::spawn_blocking(move || {
                            let allowed = match (grants.as_deref(), req.command.as_ref()) {
                                (Some(grants), Some(command)) => {
                                    grants.gate(command, crate::grants::now_ms())
                                }
                                _ => Ok(()),
                            };
                            let result = allowed.and_then(|()| match req.command {
                                Some(command_request::Command::BoardJoinV2(prepare)) => mesh
                                    .prepare_local_promotion(&prepare, authority, |text, cap| {
                                        sink.redact_task_text(text, cap)
                                    })
                                    .map(|work| {
                                        Some(agora_protocol::v1::command_ok::Result::BoardJoinV2(
                                            work,
                                        ))
                                    }),
                                Some(command_request::Command::BoardJoinCommit(commit)) => mesh
                                    .commit_local_promotion(&commit, authority)
                                    .map(|()| None),
                                _ => Err(agora_protocol::Error::new(
                                    ErrorCode::ProtocolInvalidMessage,
                                )
                                .with("field", "command")),
                            });
                            drop(permit);
                            let _ = tx.send(promotion_answer(req.request_id, result));
                        });
                        continue;
                    }
                    if let Some(command_request::Command::BoardJoin(j)) = &req.command {
                        let (mesh, sink) = (mesh.clone(), Arc::clone(sink));
                        // Keep the agreement from the link that carried this ask. The link can
                        // close while the start barrier below is still waiting.
                        let repeat = repeatable_board_join_on_link(&welcome);
                        let tx = answers_tx.clone();
                        let (rid, project) = (req.request_id.clone(), j.project_id.clone());
                        tokio::spawn(async move {
                            // ADR-0039 Amendment D: the import's retirements must come after this run's start on the hub.
                            if !start_held_by_hub(&sink, &tx).await {
                                return;
                            }
                            let answer = tokio::task::spawn_blocking(move || {
                                board_join_answer(mesh.as_deref(), &rid, &project, repeat)
                            })
                            .await;
                            if let Ok(answer) = answer {
                                let _ = tx.send(answer);
                            }
                        });
                        continue;
                    }
                    let socket = commands.map(std::path::Path::to_path_buf);
                    let tx = answers_tx.clone();
                    // Keystrokes and resizes must reach the terminal in the order they were typed, so they share one
                    // worker; everything else may run side by side.
                    if matches!(
                        req.command,
                        Some(
                            command_request::Command::TerminalInput(_)
                                | command_request::Command::TerminalResize(_)
                        )
                    ) {
                        if matches!(
                            req.command,
                            Some(command_request::Command::TerminalInput(_))
                        ) {
                            budget.typed = Some(tokio::time::Instant::now());
                        }
                        let _ = ordered.send((socket, req, tx));
                    } else {
                        let grants = grants.clone();
                        let spawner = spawner.clone();
                        tokio::task::spawn_blocking(move || {
                            let _ = tx.send(run_routed(
                                socket.as_deref(),
                                req,
                                grants.as_deref(),
                                spawner.as_deref(),
                            ));
                        });
                    }
                }
                // The hub's answer to a mesh post this node sent.
                (STREAM_COMMANDS, 1) => {
                    if let Ok(r) = CommandResponse::decode(f.payload.as_slice()) {
                        if let Some((_, done)) = posts.waiting.remove(&r.request_id) {
                            done(match r.result {
                                Some(command_response::Result::Err(e)) => {
                                    Err(crate::mesh_server::BoardError::hub(&e))
                                }
                                Some(command_response::Result::Ok(ok)) => Ok(Some(ok)),
                                None => Ok(None),
                            });
                        }
                    }
                }
                // A terminal or chat subscription: a thread bridges the node's local stream to this connection.
                (stream, 0) if stream >= FIRST_DYNAMIC_STREAM => {
                    let Ok(req) = CommandRequest::decode(f.payload.as_slice()) else {
                        continue;
                    };
                    // Only a command that opens a stream may come on one (protocol.md, terminal relay). Any other is refused here,
                    // whatever the hub does: carried to the control socket it would skip every check `run_local_on` makes on stream 1.
                    // So is a second one on a stream that is still open: it would take the first one's place and leave it running.
                    let open = relays
                        .0
                        .get(&stream)
                        .is_some_and(|r| r.alive.load(Ordering::Acquire));
                    if open
                        || !req
                            .command
                            .as_ref()
                            .is_some_and(crate::control::opens_stream)
                    {
                        let _ = answers_tx.send(misplaced(req.request_id));
                        continue;
                    }
                    // ADR-0088: a preview connection runs both ways, on a dedicated thread with a local connection of its own.
                    if matches!(
                        req.command,
                        Some(command_request::Command::PreviewConnect(_))
                    ) {
                        let alive = Arc::new(AtomicBool::new(true));
                        let inbound = Arc::new(PreviewInbound::default());
                        relays.0.retain(|_, r| r.alive.load(Ordering::Acquire));
                        // A preview stream the node ended and the hub never closed (an older hub, a bug) is forgotten once there are
                        // many; not sooner, so the end of a connection still waiting in the queue reaches the hub (review of 6221f9c9).
                        if previews.len() > PREVIEW_STREAMS_KEPT {
                            previews.retain(|s, _| {
                                relays
                                    .0
                                    .get(s)
                                    .is_some_and(|r| r.alive.load(Ordering::Acquire))
                            });
                        }
                        relays.0.insert(
                            stream,
                            Relay {
                                alive: Arc::clone(&alive),
                                inbound: Some(Arc::clone(&inbound)),
                                repaint: None,
                            },
                        );
                        next_preview += 1;
                        let generation = next_preview;
                        previews.insert(stream, generation);
                        let (socket, answers, out, grants) = (
                            commands.map(std::path::Path::to_path_buf),
                            answers_tx.clone(),
                            preview_tx.clone(),
                            grants.clone(),
                        );
                        let spawned = std::thread::Builder::new()
                            .name("agora-preview-bridge".into())
                            .spawn({
                                let alive = Arc::clone(&alive);
                                move || {
                                    relay_preview(
                                        socket.as_deref(),
                                        &req,
                                        grants.as_deref(),
                                        stream,
                                        generation,
                                        &alive,
                                        &inbound,
                                        &answers,
                                        &out,
                                    );
                                    alive.store(false, Ordering::Release);
                                }
                            });
                        if spawned.is_err() {
                            alive.store(false, Ordering::Release);
                        }
                        continue;
                    }
                    // The stream is held from here so a second request on it is refused; it is let go as soon as its relay ends,
                    // a refused subscription included (the grant is judged on the relay's own thread, off this loop).
                    let alive = Arc::new(AtomicBool::new(true));
                    let repaint = Arc::new(AtomicBool::new(false));
                    // Streams whose relay ended (refused, exited, closed by the node) are not closed by the hub; drop them here so the
                    // map stays as small as the relays that run (#1144 review).
                    relays.0.retain(|_, r| r.alive.load(Ordering::Acquire));
                    // A preview stream the node ended and the hub never closed (an older hub, a bug) is forgotten once there are
                    // many; not sooner, so the end of a connection still waiting in the queue reaches the hub (review of 6221f9c9).
                    if previews.len() > PREVIEW_STREAMS_KEPT {
                        previews.retain(|s, _| {
                            relays
                                .0
                                .get(s)
                                .is_some_and(|r| r.alive.load(Ordering::Acquire))
                        });
                    }
                    relays.0.insert(
                        stream,
                        Relay {
                            alive: Arc::clone(&alive),
                            inbound: None,
                            repaint: Some(Arc::clone(&repaint)),
                        },
                    );
                    let (socket, answers, out, grants) = (
                        commands.map(std::path::Path::to_path_buf),
                        answers_tx.clone(),
                        relay_tx.clone(),
                        grants.clone(),
                    );
                    tokio::task::spawn_blocking(move || {
                        relay_terminal(
                            socket.as_deref(),
                            &req,
                            grants.as_deref(),
                            stream,
                            &alive,
                            &repaint,
                            &answers,
                            &out,
                        );
                        alive.store(false, Ordering::Release);
                    });
                }
                // ADR-0100 Amendment A: a screen the client asks for on the terminal it watches here, passed on by that relay's thread.
                // Coalesced: however many arrive before it does, one request goes to the control socket. On any other stream, ignored.
                (stream, kinds::TERMINAL_REPAINT) if stream >= FIRST_DYNAMIC_STREAM => {
                    if let Some(flag) = relays
                        .0
                        .get(&stream)
                        .filter(|r| r.alive.load(Ordering::Acquire))
                        .and_then(|r| r.repaint.as_ref())
                    {
                        flag.store(true, Ordering::Release);
                    }
                }
                // ADR-0019 Amendment A: a release binary this node fetches: the hub's data and its end, to the fetch (no relay uses
                // these kinds; the stream's close is handled with the relays' below, so a relay on the same id is never robbed of it).
                (stream, kinds::RELEASE_DATA | kinds::RELEASE_END)
                    if stream >= FIRST_DYNAMIC_STREAM
                        && mesh_out.is_some_and(|m| m.holds_release(stream)) =>
                {
                    if let Some(m) = mesh_out {
                        m.deliver_release(f);
                    }
                }
                (stream, STREAM_CLOSE) if stream >= FIRST_DYNAMIC_STREAM => {
                    // ADR-0019 Amendment A: a release stream on this id ends too.
                    if let Some(m) = mesh_out.filter(|m| m.holds_release(stream)) {
                        m.deliver_release(frame(stream, STREAM_CLOSE, Vec::new()));
                    }
                    // ADR-0088: nothing more of a preview connection goes to the hub on this stream; the node hears the close.
                    previews.remove(&stream);
                    if let Some(r) = relays.0.remove(&stream) {
                        if let Some(inbound) = &r.inbound {
                            inbound.push(f);
                        }
                        r.alive.store(false, Ordering::Release);
                    }
                }
                // ADR-0088: data, credit and the end of a preview connection, toward the node.
                (stream, kinds::PREVIEW_DATA | kinds::PREVIEW_CREDIT | kinds::PREVIEW_END)
                    if stream >= FIRST_DYNAMIC_STREAM =>
                {
                    if let Some(inbound) = relays.0.get(&stream).and_then(|r| r.inbound.as_ref()) {
                        inbound.push(f);
                    }
                }
                // The hub saw a gap and says where to start again.
                (STREAM_CONTROL, kinds::RESUME_OK) => {
                    if let Ok(r) = ResumeOk::decode(f.payload.as_slice()) {
                        // As in the arms above: a suspension that ended with this frame is still seen, and the send is not counted.
                        if waited.jumped(live.suspended_after) {
                            return Err(LinkError::Suspended);
                        }
                        let (back, replay) = beside(&mut conn, live, stop, &mut heard, move || {
                            let replay = up.on_gap(r.from_seq);
                            (up, replay)
                        })
                        .await?;
                        up = back;
                        send_replay(&mut conn, replay?, limit).await?;
                        // F1700 (review of #1221): a slow resync announcement is not a suspension either.
                        waited = Wake::now();
                    }
                }
                _ => {}
            },
        }
    }
    conn.close().await;
    Ok(())
}

/// When the hub was last heard from, and the frames it sent while the node was not ready for them.
struct Heard {
    at: tokio::time::Instant,
    kept: std::collections::VecDeque<Frame>,
    /// The payloads in `kept`, in bytes.
    bytes: usize,
    /// How the connection ended after those, when it did.
    end: Option<Result<(), TransportError>>,
}

/// How much [`beside`] takes in, as frames and as bytes (one frame may go over); the rest waits in the connection.
const HEARD_KEPT: usize = 1024;
const HEARD_KEPT_BYTES: usize = 4 * 1024 * 1024;

impl Heard {
    fn now() -> Self {
        Self {
            at: tokio::time::Instant::now(),
            kept: std::collections::VecDeque::new(),
            bytes: 0,
            end: None,
        }
    }

    fn keep(&mut self, f: Frame) {
        self.at = tokio::time::Instant::now();
        self.bytes += f.payload.len();
        self.kept.push_back(f);
    }

    fn full(&self) -> bool {
        self.kept.len() >= HEARD_KEPT || self.bytes >= HEARD_KEPT_BYTES
    }

    /// The next frame: first those kept. One given up while waiting loses nothing.
    async fn next<S>(&mut self, conn: &mut Conn<S>) -> Result<Option<Frame>, TransportError>
    where
        S: AsyncRead + AsyncWrite + Unpin,
    {
        if let Some(f) = self.kept.pop_front() {
            self.bytes -= f.payload.len();
            return Ok(Some(f));
        }
        match self.end.take() {
            Some(end) => end.map(|()| None),
            None => conn.recv().await,
        }
    }
}

/// Runs `work`, which may wait for the disk, beside the connection (t-13496): the hub keeps hearing from this node, a silent hub and a stop
/// are still seen, and what the hub sends is kept for afterwards. Work given up runs to its end by itself, as any other disk work.
async fn beside<S, T: Send + 'static>(
    conn: &mut Conn<S>,
    live: Liveness,
    stop: &AtomicBool,
    heard: &mut Heard,
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, LinkError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let mut work = tokio::task::spawn_blocking(work);
    let mut last_ping = tokio::time::Instant::now();
    let mut waited = Wake::now();
    loop {
        // A turn is at most [`TICK`] long whatever the disk does, so a longer one is a machine that slept.
        if waited.jumped(live.suspended_after) {
            return Err(LinkError::Suspended);
        }
        waited = Wake::now();
        if stop.load(Ordering::Acquire) {
            return Err(LinkError::Closed);
        }
        if heard.end.is_some() && heard.kept.is_empty() {
            return match heard.end.take() {
                Some(Err(e)) => Err(e.into()),
                _ => Err(LinkError::Closed),
            };
        }
        // Nothing is read then, so nothing says that the hub is silent.
        if heard.full() {
            heard.at = tokio::time::Instant::now();
        }
        if heard.end.is_none() && heard.at.elapsed() >= live.deadline {
            return Err(LinkError::Silent);
        }
        if heard.end.is_none() && last_ping.elapsed() >= live.ping_every {
            let ping = frame(STREAM_CONTROL, kinds::PING, Vec::new());
            put(conn, &ping, live.deadline).await?;
            last_ping = tokio::time::Instant::now();
        }
        tokio::select! {
            biased;
            done = &mut work => return done.map_err(|e| LinkError::Transport(e.to_string())),
            got = conn.recv(), if heard.end.is_none() && !heard.full() => match got {
                Ok(Some(f)) => {
                    heard.keep(f);
                }
                // What it said before (why it refused an event) is still to be read; the conversation then ends as it would have.
                Ok(None) => heard.end = Some(Ok(())),
                Err(e) => heard.end = Some(Err(e)),
            },
            () = tokio::time::sleep(TICK) => {}
        }
    }
}

/// After the hub said where to start: when the node no longer has those events it tells the hub before sending any more
/// (ADR-0054). A node that can replay sends nothing here.
async fn send_replay<S>(
    conn: &mut Conn<S>,
    replay: Replay,
    limit: Duration,
) -> Result<(), LinkError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    if let Replay::Resync {
        from_seq,
        oldest_retained,
    } = replay
    {
        // Codes and numbers only: this goes to the node's log, not to the user's screen.
        crate::log_line!("hub link: resync, events {from_seq}..{oldest_retained} are gone");
        // F1701: bounded like every other send, so a hub that stopped reading is noticed instead of waited for forever.
        put(
            conn,
            &frame(STREAM_CONTROL, kinds::SNAPSHOT_REQUIRED, Vec::new()),
            limit,
        )
        .await?;
    }
    Ok(())
}

/// Marks the mesh link down when the connection's conversation ends, however it ends.
struct Disconnect<'a> {
    out: Option<&'a MeshOut>,
    mesh: Option<&'a crate::mesh_server::MeshServer>,
}

impl Drop for Disconnect<'_> {
    fn drop(&mut self) {
        if let Some(mesh) = self.mesh {
            mesh.hub_disconnected();
        }
        if let Some(out) = self.out {
            out.disconnect();
        }
    }
}

/// One relayed stream: whether its thread still runs, for a preview connection what the hub sent toward the node, and for a terminal
/// or chat subscription whether the client asked for a screen (ADR-0100 Amendment A) that its thread has yet to pass on.
struct Relay {
    alive: Arc<AtomicBool>,
    inbound: Option<Arc<PreviewInbound>>,
    repaint: Option<Arc<AtomicBool>>,
}

/// The relayed terminals, chats and preview connections of one connection; when it ends their threads are told to stop.
#[derive(Default)]
struct Relays(std::collections::HashMap<u32, Relay>);

impl Drop for Relays {
    fn drop(&mut self) {
        for r in self.0.values() {
            r.alive.store(false, Ordering::Release);
        }
    }
}

/// How many preview streams' generations are kept before those whose relay ended are forgotten.
const PREVIEW_STREAMS_KEPT: usize = 1024;

/// A single writer owns this state. IDs are cumulative offsets in the current
/// connection, never reused after a pause. A reply is only a delivery hint.
struct PreviewBudget {
    typed: Option<tokio::time::Instant>,
    pending: Option<tokio::time::Instant>,
    sent: u64,
    confirmed: u64,
    probed: u64,
    probe: Frame,
    retry: Option<tokio::time::Instant>,
    paused: Option<tokio::time::Instant>,
    starting: bool,
    held: Option<(u64, Frame)>,
    epoch: tokio::time::Instant,
    last_least: Duration,
    window: u64,
    least: Duration,
    sample: Option<(u64, tokio::time::Instant)>,
    interval: Option<(u64, tokio::time::Instant)>,
    previous: u64,
}

impl PreviewBudget {
    const LIMIT: u64 = 48 * 1024;
    const BATCH: u64 = 16 * 1024;
    fn new() -> Self {
        Self {
            typed: None,
            pending: None,
            sent: 0,
            confirmed: 0,
            probed: 0,
            probe: frame(STREAM_CONTROL, kinds::PING, vec![0; 8]),
            retry: None,
            paused: None,
            starting: true,
            held: None,
            epoch: tokio::time::Instant::now(),
            last_least: Duration::MAX,
            window: Self::LIMIT,
            least: Duration::MAX,
            sample: None,
            interval: None,
            previous: 0,
        }
    }

    fn active(&mut self) -> bool {
        let Some(typed) = self.typed else {
            return false;
        };
        let now = tokio::time::Instant::now();
        if self.retry.is_some_and(|t| t > now) {
            self.typed = None;
            return false;
        }
        // A probe follows whatever was already in flight at the first key.
        // Fail open for an unresponsive peer and retry even on a long-lived link.
        let lost = self
            .pending
            .is_some_and(|t| now.duration_since(t) >= Duration::from_secs(4));
        if lost || now.duration_since(typed) >= Duration::from_secs(2) {
            self.retry = lost.then(|| now + Duration::from_secs(5));
            self.pending = None;
            self.confirmed = self.sent;
            self.probed = self.sent;
            self.typed = None;
            self.sample = None;
            self.interval = None;
            self.paused = (!lost).then_some(typed);
            if lost {
                self.reset_path(now);
            }
            return false;
        }
        if self
            .paused
            .take()
            .is_some_and(|last| now.duration_since(last) >= Duration::from_secs(10))
        {
            self.reset_path(now);
        }
        true
    }

    fn reset_path(&mut self, now: tokio::time::Instant) {
        self.window = Self::LIMIT;
        self.previous = 0;
        self.epoch = now;
        self.last_least = Duration::MAX;
        self.least = Duration::MAX;
        self.starting = true;
    }

    /// Whether time alone changes what it says: the link then keeps its short turn.
    fn looks_again(&self) -> bool {
        self.typed.is_some() || self.held.is_some() || self.pending.is_some()
    }

    fn probe_due(&self) -> bool {
        self.sent > self.probed
            && (self.held.is_some()
                || self.sent - self.probed >= self.batch()
                || (self.least == Duration::MAX && self.pending.is_none()))
    }

    // Only the preview branch is pending. The writer continues polling incoming
    // frames and higher priorities. Even in silence TICK reevaluates active().
    async fn next(
        &mut self,
        rx: &mut tokio::sync::mpsc::Receiver<(u64, Frame)>,
        live: &std::collections::HashMap<u32, u64>,
        pacing: bool,
    ) -> Option<Frame> {
        if let Some((generation, f)) = &self.held {
            if pacing && live.get(&f.stream_id) == Some(generation) && !self.fits(f.payload.len()) {
                return std::future::pending().await;
            }
        }
        let (generation, f) = match self.held.take() {
            Some(item) => item,
            None => rx.recv().await?,
        };
        if live.get(&f.stream_id) != Some(&generation) {
            return None;
        }
        if pacing && f.kind == kinds::PREVIEW_DATA {
            if !self.fits(f.payload.len()) {
                self.held = Some((generation, f));
                return None;
            }
            self.sent += f.payload.len() as u64;
        }
        Some(f)
    }

    // Two ten-second buckets forget a short old path after 10–20 seconds.
    fn observe(&mut self, now: tokio::time::Instant, rtt: Duration) {
        let age = now.duration_since(self.epoch);
        if age >= Duration::from_secs(10) {
            self.last_least = if age < Duration::from_secs(20) {
                self.least
            } else {
                Duration::MAX
            };
            self.epoch = if age < Duration::from_secs(20) {
                self.epoch + Duration::from_secs(10)
            } else {
                now
            };
            self.least = Duration::MAX;
        }
        self.least = self.least.min(rtt);
    }

    fn fits(&self, n: usize) -> bool {
        self.sent - self.confirmed + n as u64 <= self.window
    }

    fn batch(&self) -> u64 {
        // Grow the probe interval too. Keep sampling a single 256 KiB stream.
        (self.window / 5).clamp(Self::BATCH, 128 * 1024)
    }

    fn estimate(bytes: u64, elapsed: Duration, least: Duration) -> u64 {
        let span = least.saturating_add(Duration::from_millis(30));
        let target = u128::from(bytes).saturating_mul(span.as_nanos()) / elapsed.as_nanos().max(1);
        u64::try_from(target).unwrap_or(u64::MAX).max(Self::LIMIT)
    }

    fn ping(&mut self) -> &Frame {
        self.probed = self.sent;
        self.sample
            .get_or_insert_with(|| (self.sent, tokio::time::Instant::now()));
        self.pending.get_or_insert_with(tokio::time::Instant::now);
        self.probe.payload.copy_from_slice(&self.sent.to_be_bytes());
        &self.probe
    }

    fn pong(&mut self, data: &[u8]) {
        let Ok(raw) = data.try_into() else { return };
        let offset = u64::from_be_bytes(raw);
        if self.confirmed < offset && offset <= self.probed {
            let now = tokio::time::Instant::now();
            let mut raise = false;
            if let Some((id, start)) = self.sample {
                if offset >= id {
                    let trip = now.duration_since(start);
                    let least = self.least.min(self.last_least);
                    // The first reply establishes the baseline. Grow at most once
                    // per measured trip, only when this window held a frame.
                    if self.starting && least != Duration::MAX {
                        if trip > least + Duration::from_millis(10) {
                            self.starting = false;
                        } else if self.held.is_some() {
                            raise = true;
                        }
                    }
                    self.observe(now, trip);
                    self.sample = None;
                }
            }
            // Measure actual delivery across replies, never bytes accepted by the local socket.
            // One preceding interval smooths bursts separated by a credit renewal.
            let (base, start) = *self.interval.get_or_insert((offset, now));
            let elapsed = now.duration_since(start);
            if raise {
                self.window = self.window.saturating_mul(2);
                self.previous = self.window;
                self.interval = Some((offset, now));
            } else if elapsed >= Duration::from_millis(20) && self.least != Duration::MAX {
                let target =
                    Self::estimate(offset - base, elapsed, self.least.min(self.last_least));
                self.window = target.max(self.previous);
                self.previous = target;
                self.interval = Some((offset, now));
            }
            self.confirmed = offset;
            self.pending = (offset < self.probed).then(tokio::time::Instant::now);
        }
    }
}

/// How many preview frames wait for the hub at most, all connections together (16 KiB each at most).
const PREVIEW_QUEUE: usize = 16;
/// What the hub may have sent toward the node on one preview connection and the bridge has not written yet: its credit (one window,
/// 256 KiB) and room for the frames' own size. Past it the hub broke the credit rules and the connection ends.
const PREVIEW_INBOUND_BYTES: usize = 2 * 262_144;
const PREVIEW_INBOUND_FRAMES: usize = 4096;

/// ADR-0088: what the hub sent on one preview connection, waiting for the bridge to write it to the node's control socket. Bounded in
/// bytes and frames; going over marks it, and the bridge ends the connection (`PROTOCOL`).
#[derive(Default)]
struct PreviewInbound {
    q: Mutex<(std::collections::VecDeque<Frame>, usize, bool)>,
    cv: std::sync::Condvar,
}

impl PreviewInbound {
    fn push(&self, f: Frame) {
        let mut q = self.q.lock().unwrap_or_else(|e| e.into_inner());
        let n = f.payload.len();
        if q.2 {
            return;
        }
        if q.1 + n > PREVIEW_INBOUND_BYTES || q.0.len() >= PREVIEW_INBOUND_FRAMES {
            q.2 = true;
        } else {
            q.1 += n;
            q.0.push_back(f);
        }
        drop(q);
        self.cv.notify_all();
    }

    /// The next frame, waiting up to `wait`; `Err(())` once it overflowed.
    fn pop(&self, wait: Duration) -> Result<Option<Frame>, ()> {
        let mut q = self.q.lock().unwrap_or_else(|e| e.into_inner());
        if q.0.is_empty() && !q.2 {
            q = self
                .cv
                .wait_timeout(q, wait)
                .map_or_else(|e| e.into_inner().0, |(g, _)| g);
        }
        if q.2 {
            return Err(());
        }
        Ok(q.0.pop_front().inspect(|f| q.1 -= f.payload.len()))
    }

    fn overflowed(&self) -> bool {
        self.q.lock().unwrap_or_else(|e| e.into_inner()).2
    }
}

/// ADR-0088: bridges one preview connection. Opens it on a local connection of its own (so a slow hub or program slows only this
/// connection), answers the hub, then copies what the node sends to the hub (at the lowest priority, tagged with `generation`) while
/// a second thread writes what the hub sends to the node. Ends when either side closes, the hub closes the stream, or the link goes.
/// Blocking: runs on its own thread.
#[allow(clippy::too_many_arguments)]
fn relay_preview(
    socket: Option<&std::path::Path>,
    req: &CommandRequest,
    grants: Option<&crate::grants::Grants>,
    stream: u32,
    generation: u64,
    alive: &Arc<AtomicBool>,
    inbound: &Arc<PreviewInbound>,
    answers: &tokio::sync::mpsc::UnboundedSender<CommandResponse>,
    out: &tokio::sync::mpsc::Sender<(u64, Frame)>,
) {
    use agora_protocol::{Error, ErrorCode};
    let refuse = |e: Error| {
        alive.store(false, Ordering::Release);
        let _ = answers.send(CommandResponse {
            request_id: req.request_id.clone(),
            result: Some(command_response::Result::Err(e.to_info())),
        });
    };
    if let (Some(g), Some(c)) = (grants, &req.command) {
        if let Err(e) = g.gate(c, crate::grants::now_ms()) {
            return refuse(e);
        }
    }
    let Some(socket) = socket else {
        return refuse(
            Error::new(ErrorCode::NodePolicyDenied)
                .with("node_id", "")
                .with("rule", "commands.routed"),
        );
    };
    let Ok(mut local) = crate::control::Client::connect(socket) else {
        return refuse(Error::new(ErrorCode::NodeTimeout).with("node_id", ""));
    };
    let Ok(resp) = local.request_on(stream, req, ROUTED_DEADLINE) else {
        return refuse(Error::new(ErrorCode::NodeTimeout).with("node_id", ""));
    };
    let accepted = matches!(resp.result, Some(command_response::Result::Ok(_)));
    let _ = answers.send(resp);
    if !accepted {
        alive.store(false, Ordering::Release);
        return;
    }
    let to_hub = |f: Frame| out.blocking_send((generation, f)).is_ok();
    let Ok(mut writer) = local.frame_writer() else {
        alive.store(false, Ordering::Release);
        let _ = to_hub(frame(stream, STREAM_CLOSE, Vec::new()));
        return;
    };
    // What the hub sends, to the node, in order.
    let toward_node = {
        let (alive, inbound) = (Arc::clone(alive), Arc::clone(inbound));
        std::thread::Builder::new()
            .name("agora-preview-bridge-in".into())
            .spawn(move || {
                while alive.load(Ordering::Acquire) {
                    match inbound.pop(Duration::from_millis(200)) {
                        Ok(Some(f)) => {
                            let last = f.kind == STREAM_CLOSE;
                            if writer.send(&f).is_err() || last {
                                break;
                            }
                        }
                        Ok(None) => {}
                        Err(()) => {
                            // The hub broke the credit rules: the node ends the program's connection.
                            let _ = writer.send(&frame(stream, STREAM_CLOSE, Vec::new()));
                            break;
                        }
                    }
                }
                alive.store(false, Ordering::Release);
            })
    };
    if toward_node.is_err() {
        alive.store(false, Ordering::Release);
        let _ = to_hub(frame(stream, STREAM_CLOSE, Vec::new()));
        return;
    }
    // What the node sends, to the hub, until its end.
    let mut closed = false;
    while alive.load(Ordering::Acquire) {
        match local.read_frame(Some(Duration::from_millis(200))) {
            Ok(Some(f)) if f.stream_id == stream => {
                let last = f.kind == STREAM_CLOSE;
                if !to_hub(f) {
                    break;
                }
                if last {
                    closed = true;
                    break;
                }
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }
    if inbound.overflowed() && !closed {
        let end = agora_protocol::v1::PreviewEnd {
            reason: agora_protocol::v1::PreviewCloseReason::Protocol as i32,
            bytes_to_target: 0,
            bytes_from_target: 0,
        };
        let _ = to_hub(frame(stream, kinds::PREVIEW_END, end.encode_to_vec()));
        let _ = to_hub(frame(stream, STREAM_CLOSE, Vec::new()));
    } else if !closed && alive.load(Ordering::Acquire) {
        // The node's side went without a close: tell the hub.
        let _ = to_hub(frame(stream, STREAM_CLOSE, Vec::new()));
    }
    alive.store(false, Ordering::Release);
}

/// Bridges one terminal subscription: opens the stream on the node's control socket, answers the hub's request,
/// then copies the terminal's frames (snapshot, output, resize, exit) to the hub on `stream` until the hub closes it,
/// the terminal exits or the connection ends. Blocking: runs on its own thread.
#[allow(clippy::too_many_arguments)] // each is one fact of the relay its loop gives it; a struct for one call would only rename them
fn relay_terminal(
    socket: Option<&std::path::Path>,
    req: &CommandRequest,
    grants: Option<&crate::grants::Grants>,
    stream: u32,
    alive: &AtomicBool,
    repaint: &AtomicBool,
    answers: &tokio::sync::mpsc::UnboundedSender<CommandResponse>,
    out: &tokio::sync::mpsc::Sender<Frame>,
) {
    use agora_protocol::{Error, ErrorCode};
    // The stream is let go before the answer is sent, so a request the hub sends on it after reading the refusal is not
    // taken for a second one on a stream still open (#1144 review).
    let refuse = |e: Error| {
        alive.store(false, Ordering::Release);
        let _ = answers.send(CommandResponse {
            request_id: req.request_id.clone(),
            result: Some(command_response::Result::Err(e.to_info())),
        });
    };
    // ADR-0041: a subscription the policy lists needs a live grant here as much as on stream 1 (`run_local_on`).
    if let (Some(g), Some(c)) = (grants, &req.command) {
        if let Err(e) = g.gate(c, crate::grants::now_ms()) {
            return refuse(e);
        }
    }
    let Some(socket) = socket else {
        return refuse(
            Error::new(ErrorCode::NodePolicyDenied)
                .with("node_id", "")
                .with("rule", "commands.routed"),
        );
    };
    let Ok(mut local) = crate::control::Client::connect(socket) else {
        return refuse(Error::new(ErrorCode::NodeTimeout).with("node_id", ""));
    };
    let Ok(resp) = local.request_on(stream, req, ROUTED_DEADLINE) else {
        return refuse(Error::new(ErrorCode::NodeTimeout).with("node_id", ""));
    };
    let accepted = matches!(resp.result, Some(command_response::Result::Ok(_)));
    if !accepted {
        alive.store(false, Ordering::Release);
    }
    let _ = answers.send(resp);
    while accepted && alive.load(Ordering::Acquire) {
        // ADR-0100 Amendment A: a screen the client asked for, on the local stream, after the frames read so far (taken here within
        // one read's wait, at most 200 ms on a quiet terminal). The node queues it behind what this subscription holds.
        if repaint.swap(false, Ordering::AcqRel)
            && local
                .send_frame(
                    stream,
                    kinds::TERMINAL_REPAINT,
                    agora_protocol::v1::TerminalRepaint::default().encode_to_vec(),
                )
                .is_err()
        {
            break;
        }
        match local.read_frame(Some(Duration::from_millis(200))) {
            Ok(Some(f)) if f.stream_id == stream => {
                // An exit frame (a terminal) or a close frame (a conversation whose follower was dropped, ADR-0090) is the last.
                let exited = f.kind == 3 || f.kind == agora_protocol::frame::STREAM_CLOSE;
                if out.blocking_send(f).is_err() || exited {
                    return;
                }
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }
    // The local stream ended without an exit frame (the node closed it): tell the hub so the client can resubscribe.
    if alive.load(Ordering::Acquire) && accepted {
        let _ = out.blocking_send(frame(stream, STREAM_CLOSE, Vec::new()));
    }
}

/// The answer to a command on a stream it may not use (protocol.md, terminal relay): `protocol.invalid_message {field: stream_id}`.
fn misplaced(request_id: String) -> CommandResponse {
    CommandResponse {
        request_id,
        result: Some(command_response::Result::Err(
            agora_protocol::Error::new(agora_protocol::ErrorCode::ProtocolInvalidMessage)
                .with("field", "stream_id")
                .to_info(),
        )),
    }
}

fn notice_answer(
    request_id: String,
    result: Result<agora_protocol::v1::TaskAcceptanceNoticeReceipt, agora_protocol::Error>,
) -> CommandResponse {
    use agora_protocol::v1::{command_ok, CommandOk};
    CommandResponse {
        request_id,
        result: Some(match result {
            Ok(receipt) => command_response::Result::Ok(CommandOk {
                result: Some(command_ok::Result::TaskAcceptanceNoticeReceipt(receipt)),
            }),
            Err(error) => command_response::Result::Err(error.to_info()),
        }),
    }
}

fn handoff_answer(
    request_id: String,
    result: Result<agora_protocol::v1::TaskHandoffReceipt, agora_protocol::Error>,
) -> CommandResponse {
    use agora_protocol::v1::{command_ok, CommandOk};
    CommandResponse {
        request_id,
        result: Some(match result {
            Ok(receipt) => command_response::Result::Ok(CommandOk {
                result: Some(command_ok::Result::TaskHandoffReceipt(receipt)),
            }),
            Err(error) => command_response::Result::Err(error.to_info()),
        }),
    }
}

/// What the hub link agreed that a `MeshPost` needs: a person's Team chat post (`team_chat.post.v1`, t-3741) and the mark of a message to
/// every agent (`mesh.broadcast.v1`, ADR-0192).
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Links {
    pub(crate) persons: bool,
    pub(crate) broadcasts: bool,
}

/// The hub's `MeshPost` (ADR-0031, t-3086): the same checks, in the same order, as when it ran through the control socket. Without a
/// control socket for routed commands it is refused as any routed command is; a `signed_commands` line that lists `mesh.post` gates
/// it (ADR-0041); it must name its origin; then the mesh takes it as from that node.
///
/// t-3741: a post that names a person (`from_person` or `from_person_name` set) takes the person path only, and every condition must
/// hold or it is refused: the link agreed `team_chat.post.v1` (`persons`), `origin` is `hub`, `from_agent` is empty, it carries no refs
/// and answers nothing, and `from_person` is `person:<id>` with the id and the name in their bounds (`agora_mesh::broker::
/// person_sender`). It is never delivered as an agent's message.
pub(crate) fn mesh_post_answer(
    mesh: Option<&crate::mesh_server::MeshServer>,
    grants: Option<&crate::grants::Grants>,
    routed: bool,
    links: Links,
    here: &str,
    req: CommandRequest,
) -> CommandResponse {
    let Links {
        persons,
        broadcasts,
    } = links;
    use agora_protocol::v1::command_ok::Result as Ok_;
    use agora_protocol::{Error, ErrorCode};
    let result = (|| {
        let Some(command @ command_request::Command::MeshPost(post)) = req.command.as_ref() else {
            return Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "command"));
        };
        if !routed {
            return Err(Error::new(ErrorCode::NodePolicyDenied)
                .with("node_id", "")
                .with("rule", "commands.routed"));
        }
        if let Some(g) = grants {
            g.gate(command, crate::grants::now_ms())?;
        }
        if post.origin.is_empty() {
            return Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "origin"));
        }
        // ADR-0192: a mark comes only on the hub's copy of a person's message, on a link that agreed it; anywhere else (an agent's post,
        // a node's notice) it is refused, never delivered as it is or without it.
        if post.broadcast.is_some() {
            if !broadcasts {
                return Err(Error::new(ErrorCode::ProtocolCapabilityMissing)
                    .with("capability", agora_protocol::handshake::MESH_BROADCAST_V1));
            }
            if post.from_person.is_empty()
                || !post
                    .broadcast
                    .as_ref()
                    .is_some_and(|b| agora_protocol::is_post_id(&b.broadcast_id))
            {
                return Err(
                    Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "broadcast")
                );
            }
        }
        if !post.from_person.is_empty() || !post.from_person_name.is_empty() {
            let invalid =
                |field: &str| Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field);
            if !persons {
                return Err(Error::new(ErrorCode::ProtocolCapabilityMissing)
                    .with("capability", agora_protocol::handshake::TEAM_CHAT_POST_V1));
            }
            if post.origin != "hub" {
                return Err(invalid("origin"));
            }
            if !post.from_agent.is_empty() {
                return Err(invalid("from_agent"));
            }
            if !post.refs.is_empty() {
                return Err(invalid("refs"));
            }
            if !post.reply_to.is_empty() || !post.reply_to_node.is_empty() {
                return Err(invalid("reply_to"));
            }
            if !post.node_notice.is_empty() {
                return Err(invalid("node_notice"));
            }
            if agora_mesh::broker::person_sender(&post.from_person, &post.from_person_name)
                .is_none()
            {
                return Err(invalid("from_person"));
            }
            let Some(mesh) = mesh else {
                return Err(
                    Error::new(ErrorCode::MeshRecipientUnknown).with("to", post.to.as_str())
                );
            };
            let to = agora_core::AgentId::new(&post.to);
            match &post.broadcast {
                Some(mark) => mesh.deliver_broadcast(
                    &post.from_person,
                    &post.from_person_name,
                    &to,
                    &post.body,
                    &post.post_id,
                    agora_mesh::broker::BroadcastMark {
                        id: mark.broadcast_id.clone(),
                        wake: mark.wake,
                    },
                )?,
                None => mesh.deliver_person(
                    &post.from_person,
                    &post.from_person_name,
                    &to,
                    &post.body,
                    &post.post_id,
                )?,
            }
            return Ok(Ok_::Empty(agora_protocol::v1::Empty {}));
        }
        let Some(mesh) = mesh else {
            return Err(Error::new(ErrorCode::MeshRecipientUnknown).with("to", post.to.as_str()));
        };
        // ADR-0175 decision 6 (t-6332 B3): another machine's notice about its agent, never filed as a message.
        if !post.node_notice.is_empty() {
            mesh.deliver_remote_notice(post, here)?;
            return Ok(Ok_::Empty(agora_protocol::v1::Empty {}));
        }
        mesh.deliver_remote_linked(
            &post.origin,
            &post.from_agent,
            &agora_core::AgentId::new(&post.to),
            &post.body,
            &post.refs,
            &agora_mesh::broker::PostLink {
                message_id: &post.message_id,
                reply_to: &post.reply_to,
                reply_to_node: &post.reply_to_node,
                post_id: &post.post_id,
            },
            here,
        )?;
        Ok(Ok_::Empty(agora_protocol::v1::Empty {}))
    })();
    CommandResponse {
        request_id: req.request_id.clone(),
        result: Some(match result {
            Ok(ok) => {
                command_response::Result::Ok(agora_protocol::v1::CommandOk { result: Some(ok) })
            }
            Err(e) => command_response::Result::Err(e.to_info()),
        }),
    }
}

/// t-16256: carries out `answer`, a team statement or a flow's enable or stop of `project`, off the link's own task and after every one
/// that came before it for that project, on this link or an earlier one. A node that keeps no statements only refuses them, in any order.
fn in_project_order(
    mesh: Option<&crate::mesh_server::MeshServer>,
    project: &str,
    answer: impl FnOnce() + Send + 'static,
) {
    match mesh.and_then(|m| m.hub_statements()) {
        Some(teams) => teams.in_order.run(project, answer),
        None => {
            tokio::task::spawn_blocking(answer);
        }
    }
}

/// The hub's `CommandRequest.team_statement` (ADR-0155 slice 2, t-2128 S7b): kept by the mesh with the versions this node saw. A node
/// without a mesh keeps none (the missing capability `team.leader_give.v1`, which it never offered).
fn team_statement_answer(
    mesh: Option<&crate::mesh_server::MeshServer>,
    req: CommandRequest,
) -> CommandResponse {
    use agora_protocol::{Error, ErrorCode};
    let result = match (req.command.as_ref(), mesh) {
        (Some(command_request::Command::TeamStatement(change)), Some(mesh)) => {
            mesh.take_team_statement(change)
        }
        (Some(command_request::Command::TeamStatement(_)), None) => {
            Err(Error::new(ErrorCode::ProtocolCapabilityMissing)
                .with("capability", agora_protocol::handshake::TEAM_LEADER_GIVE_V1))
        }
        _ => Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "command")),
    };
    CommandResponse {
        request_id: req.request_id.clone(),
        result: Some(match result {
            Ok(ok) => command_response::Result::Ok(ok),
            Err(e) => command_response::Result::Err(e.to_info()),
        }),
    }
}

/// ADR-0169 Amendment A decision 1 (t-6269 S3d-1b): the hub's relay of the owner's `FlowEnable` or `FlowStop` of a shared project,
/// kept by the mesh beside the project's team statement.
fn shared_flow_answer(
    mesh: Option<&crate::mesh_server::MeshServer>,
    req: CommandRequest,
) -> CommandResponse {
    use agora_protocol::{Error, ErrorCode};
    let result = match mesh {
        Some(mesh) => mesh.take_shared_flow(&req),
        None => Err(Error::new(ErrorCode::ProtocolCapabilityMissing)
            .with("capability", agora_protocol::handshake::FLOW_SHARED_V1)),
    };
    CommandResponse {
        request_id: req.request_id.clone(),
        result: Some(match result {
            Ok(ok) => command_response::Result::Ok(ok),
            Err(e) => command_response::Result::Err(e.to_info()),
        }),
    }
}

/// ADR-0169 Amendment A decision 4 (t-6269 S3d-4a): starts the hub's check of a shared project's flow; `tx` gets its answer once, at
/// once when it is refused, else when the check ends (a check ended by a stop answers nothing).
fn shared_flow_check(
    mesh: Option<&crate::mesh_server::MeshServer>,
    req: CommandRequest,
    tx: tokio::sync::mpsc::UnboundedSender<CommandResponse>,
) {
    use agora_protocol::{Error, ErrorCode};
    let request_id = req.request_id.clone();
    let answer = |request_id: String, result: Result<agora_protocol::v1::CommandOk, Error>| {
        CommandResponse {
            request_id,
            result: Some(match result {
                Ok(ok) => command_response::Result::Ok(ok),
                Err(e) => command_response::Result::Err(e.to_info()),
            }),
        }
    };
    let later = tx.clone();
    let id = request_id.clone();
    let done: crate::flow_checks::Done = Box::new(move |result| {
        let _ = later.send(answer(
            id,
            result.map(|r| agora_protocol::v1::CommandOk {
                result: Some(agora_protocol::v1::command_ok::Result::FlowCheckResult(r)),
            }),
        ));
    });
    let started = match mesh {
        Some(mesh) => mesh.take_shared_flow_check(&req, done),
        None => Err(Error::new(ErrorCode::ProtocolCapabilityMissing)
            .with("capability", agora_protocol::handshake::FLOW_SHARED_V1)),
    };
    if let Err(e) = started {
        let _ = tx.send(answer(request_id, Err(e)));
    }
}

/// An older hub or a node whose durable store is unavailable has not negotiated delivery.
fn handoff_not_taken(request_id: &str) -> CommandResponse {
    use agora_protocol::{Error, ErrorCode};
    CommandResponse {
        request_id: request_id.to_string(),
        result: Some(command_response::Result::Err(
            Error::new(ErrorCode::ProtocolCapabilityMissing)
                .with("capability", agora_protocol::handshake::TASK_HANDOFF_V1)
                .to_info(),
        )),
    }
}

fn promotion_answer(
    request_id: String,
    result: Result<Option<agora_protocol::v1::command_ok::Result>, agora_protocol::Error>,
) -> CommandResponse {
    CommandResponse {
        request_id,
        result: Some(match result {
            Ok(result) => command_response::Result::Ok(agora_protocol::v1::CommandOk { result }),
            Err(error) => command_response::Result::Err(error.to_info()),
        }),
    }
}

/// How often a legacy `BoardJoin` looks whether the hub holds this run's start (the hub acknowledges an idle link every 50 ms).
const START_HELD_POLL: Duration = Duration::from_millis(20);

/// ADR-0039 Amendment D: the hub may ask a legacy `BoardJoin` as soon as the link opens, before it has stored this process's
/// `NodeOnline`. The hub records the import's `LegacyTaskRetired` when the answer arrives, so the node answers only once the hub has
/// acknowledged its last `NodeOnline`: the retirement then follows that start in the hub's history and survives it, live and on
/// replay. Events keep flowing meanwhile (this waits on its own task). `false` when the link went first: the answer has nowhere to go,
/// and the hub, whose request ends with the connection, asks again on the next one. A sink that never recorded a start waits for
/// nothing.
async fn start_held_by_hub(
    sink: &EventSink,
    link: &tokio::sync::mpsc::UnboundedSender<CommandResponse>,
) -> bool {
    loop {
        let start = sink.last_online();
        if start == 0 || sink.acked() >= start {
            return true;
        }
        if link.is_closed() {
            return false;
        }
        tokio::time::sleep(START_HELD_POLL).await;
    }
}

/// The node's answer to the hub's `BoardJoin`: its unfinished local work for the project, or why it gives none.
fn repeatable_board_join_on_link(welcome: &Welcome) -> bool {
    welcome
        .capabilities
        .iter()
        .any(|capability| capability == agora_protocol::handshake::BOARD_JOIN_REPEAT_V1)
}

fn board_join_answer(
    mesh: Option<&crate::mesh_server::MeshServer>,
    request_id: &str,
    project: &str,
    repeat: bool,
) -> CommandResponse {
    use agora_protocol::{Error, ErrorCode};
    let result = match mesh {
        _ if project.is_empty() => {
            Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "project_id"))
        }
        None => {
            Err(Error::new(ErrorCode::ProtocolCapabilityMissing).with("capability", "board.join"))
        }
        Some(m) => m.board_join(project, repeat),
    };
    CommandResponse {
        request_id: request_id.to_string(),
        result: Some(match result {
            Ok(work) => command_response::Result::Ok(agora_protocol::v1::CommandOk {
                result: Some(agora_protocol::v1::command_ok::Result::BoardJoin(work)),
            }),
            Err(e) => command_response::Result::Err(e.to_info()),
        }),
    }
}

/// ADR-0086 step 2: the node's answer to the hub's `HubRecordOffer`: taken (kept), the same again, or why not.
fn hub_record_answer(
    devices: Option<&crate::device_trust::DeviceTrust>,
    place: Option<&crate::hub_record::Place>,
    req: CommandRequest,
) -> CommandResponse {
    use agora_protocol::{Error, ErrorCode};
    let result = match (devices, place, req.command) {
        (Some(d), Some(p), Some(command_request::Command::HubRecordOffer(o))) => match o.record {
            Some(r) => crate::hub_record::offer(p, d, &r, crate::grants::now_ms()).map(|_| ()),
            None => Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "record")),
        },
        (Some(_), Some(_), _) => {
            Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "command"))
        }
        _ => Err(Error::new(ErrorCode::ProtocolCapabilityMissing)
            .with("capability", crate::hub_record::CAPABILITY)),
    };
    CommandResponse {
        request_id: req.request_id,
        result: Some(match result {
            Ok(()) => command_response::Result::Ok(agora_protocol::v1::CommandOk {
                result: Some(agora_protocol::v1::command_ok::Result::Empty(
                    agora_protocol::v1::Empty {},
                )),
            }),
            Err(e) => command_response::Result::Err(e.to_info()),
        }),
    }
}

/// The node's answer to the hub's `DeviceEndorse` or `DeviceRevoke` (ADR-0061).
fn device_answer(
    devices: Option<&crate::device_trust::DeviceTrust>,
    req: CommandRequest,
) -> CommandResponse {
    use agora_protocol::{Error, ErrorCode};
    let now = crate::grants::now_ms();
    let invalid = |f: &str| Error::new(ErrorCode::ProtocolInvalidMessage).with("field", f);
    let result = match (devices, req.command) {
        (None, _) => {
            Err(Error::new(ErrorCode::ProtocolCapabilityMissing).with("capability", "device.trust"))
        }
        (Some(d), Some(command_request::Command::DeviceEndorse(e))) => match e.endorsement {
            Some(e) => d.endorse(&e, now).map(|_| ()),
            None => Err(invalid("endorsement")),
        },
        (Some(d), Some(command_request::Command::DeviceRevoke(r))) => match r.revocation {
            Some(r) => d.revoke(&r, now).map(|_| ()),
            None => Err(invalid("revocation")),
        },
        (Some(_), _) => Err(invalid("command")),
    };
    CommandResponse {
        request_id: req.request_id,
        result: Some(match result {
            Ok(()) => command_response::Result::Ok(agora_protocol::v1::CommandOk {
                result: Some(agora_protocol::v1::command_ok::Result::Empty(
                    agora_protocol::v1::Empty {},
                )),
            }),
            Err(e) => command_response::Result::Err(e.to_info()),
        }),
    }
}

/// A command the hub routed here: ADR-0119's requests are answered by the spawner (only ever on this path), a grant listing gets the
/// remote grants too, and everything else runs as [`run_local`].
fn run_routed(
    socket: Option<&std::path::Path>,
    req: CommandRequest,
    grants: Option<&crate::grants::Grants>,
    spawner: Option<&crate::spawn::Spawner>,
) -> CommandResponse {
    use agora_protocol::v1::command_ok::Result as Ok_;
    use agora_protocol::{Error, ErrorCode};
    let answer = |r: Result<Ok_, Error>| CommandResponse {
        request_id: req.request_id.clone(),
        result: Some(match r {
            Ok(ok) => {
                command_response::Result::Ok(agora_protocol::v1::CommandOk { result: Some(ok) })
            }
            Err(e) => command_response::Result::Err(e.to_info()),
        }),
    };
    let missing = || {
        Error::new(ErrorCode::ProtocolCapabilityMissing)
            .with("capability", agora_protocol::handshake::MESH_SPAWN_REMOTE)
    };
    // ADR-0170 (t-5861): the owner's start grants, kept by the spawner; never on the local socket.
    let no_grants = || {
        Error::new(ErrorCode::ProtocolCapabilityMissing).with(
            "capability",
            agora_protocol::handshake::AGENT_START_GRANT_V1,
        )
    };
    match &req.command {
        Some(command_request::Command::StartGrantSet(c)) => {
            return answer(match (spawner, c.grant.clone()) {
                (None, _) => Err(no_grants()),
                (Some(_), None) => {
                    Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "grant"))
                }
                (Some(s), Some(g)) => s
                    .start_grant_set(g, crate::grants::now_ms())
                    .map(Ok_::StartGrant),
            });
        }
        Some(command_request::Command::StartGrantEnd(c)) => {
            return answer(spawner.map_or_else(
                || Err(no_grants()),
                |s| {
                    s.start_grant_end(&c.project_id)
                        .map(|()| Ok_::Empty(agora_protocol::v1::Empty {}))
                },
            ));
        }
        // ADR-0170 decision 6: each agent the project's grants started here, with its helpers, stopped as the owner's own stop of it
        // would (the same command on this node's socket, so it is said and recorded the same way). Unsigned: it only narrows. One that
        // ended meanwhile is simply not stopped again.
        Some(command_request::Command::StartedAgentsStop(c)) => {
            let agents = match spawner.map_or_else(
                || Err(no_grants()),
                |s| s.started_for_project(&c.project_id),
            ) {
                Ok(a) => a,
                Err(e) => return answer(Err(e)),
            };
            for agent in agents {
                let stop = CommandRequest {
                    request_id: req.request_id.clone(),
                    command: Some(command_request::Command::AgentStop(
                        agora_protocol::v1::AgentStop {
                            agent_id: agent.as_str().to_string(),
                            stop_helpers: true,
                        },
                    )),
                    ..Default::default()
                };
                let _ = run_local(socket, stop, None);
            }
            return answer(Ok(Ok_::Empty(agora_protocol::v1::Empty {})));
        }
        Some(command_request::Command::HelperStart(h)) => {
            return answer(spawner.map_or_else(
                || Err(missing()),
                |s| {
                    s.remote_start(h, crate::grants::now_ms())
                        .map(Ok_::HelperStartAccepted)
                },
            ));
        }
        Some(command_request::Command::HelperFollow(f)) => {
            return answer(spawner.map_or_else(
                || Err(missing()),
                |s| s.remote_follow(f).map(Ok_::HelperFollowResult),
            ));
        }
        // ADR-0119 decision 6: the result of a start this node's agent asked for, carried back by the hub.
        Some(command_request::Command::HelperStartResult(r)) => {
            let Some(s) = spawner else {
                return answer(Err(missing()));
            };
            s.remote_result(r);
            return answer(Ok(Ok_::Empty(agora_protocol::v1::Empty {})));
        }
        Some(command_request::Command::HelperRelease(r)) => {
            let Some(s) = spawner else {
                return answer(Err(missing()));
            };
            let stop = match s.remote_release(r) {
                Ok(stop) => stop,
                Err(e) => return answer(Err(e)),
            };
            // Each through the node's own stop path, as a person's `AgentStop { stop_helpers: true }`.
            for agent_id in stop {
                let _ = run_local(
                    socket,
                    CommandRequest {
                        request_id: req.request_id.clone(),
                        command: Some(command_request::Command::AgentStop(
                            agora_protocol::v1::AgentStop {
                                agent_id,
                                stop_helpers: true,
                            },
                        )),
                        ..Default::default()
                    },
                    None,
                );
            }
            return answer(Ok(Ok_::Empty(agora_protocol::v1::Empty {})));
        }
        _ => {}
    }
    // A standing grant for another machine's starts is revoked here; any other id goes to the local grants.
    if let (Some(command_request::Command::GrantRevoke(r)), Some(s)) = (&req.command, spawner) {
        if s.revoke_remote_grant(&r.grant_id) {
            return answer(Ok(Ok_::Empty(agora_protocol::v1::Empty {})));
        }
    }
    let listing = matches!(req.command, Some(command_request::Command::GrantList(_)));
    let mut resp = run_local(socket, req, grants);
    if let (true, Some(s)) = (listing, spawner) {
        if let Some(command_response::Result::Ok(agora_protocol::v1::CommandOk {
            result: Some(Ok_::GrantList(l)),
        })) = &mut resp.result
        {
            l.remote_grants = s.remote_grants(crate::grants::now_ms());
            l.start_grants = s.start_grant_infos(crate::grants::now_ms());
        }
    }
    resp
}

/// Runs a routed command on this node's control socket and returns its answer (an error answer when it cannot).
/// Terminal streams are not relayed by this path (they need a stream of their own), so they are refused.
fn run_local(
    socket: Option<&std::path::Path>,
    req: CommandRequest,
    grants: Option<&crate::grants::Grants>,
) -> CommandResponse {
    run_local_on(&mut None, socket, req, grants)
}

/// Like [`run_local`], over `kept` when it holds a live connection, and leaving the connection there for the next call.
fn run_local_on(
    kept: &mut Option<crate::control::Client>,
    socket: Option<&std::path::Path>,
    req: CommandRequest,
    grants: Option<&crate::grants::Grants>,
) -> CommandResponse {
    use agora_protocol::{Error, ErrorCode};
    let fail = |e: Error| CommandResponse {
        request_id: req.request_id.clone(),
        result: Some(command_response::Result::Err(e.to_info())),
    };
    // ADR-0059: launch options come through the hub only on a signed `AgentLaunch` (its signature covers them); a routed
    // `AgentStart` carries no signature, so one with options is refused whatever grant is live (a grant never covers one).
    // ADR-0066: so are settings (model, effort): the hub must not choose what an agent runs with, nor make it costlier, without a
    // signature the node can check. Refused as an option is, naming the setting.
    let unsigned = match &req.command {
        Some(command_request::Command::AgentStart(a)) => a
            .launch_options
            .first()
            .or_else(|| a.settings.first().map(|st| &st.id))
            .map(|o| (&a.kind, o)),
        // A signed launch's signature covers its settings too (`directory-action-v4`, checked below by `directory_action`).
        _ => None,
    };
    if let Some((kind, option)) = unsigned {
        return fail(
            Error::new(ErrorCode::AgentOptionForbidden)
                .with("kind", kind.as_str())
                .with("option", option.as_str())
                .with("policy", "signature"),
        );
    }
    // #1133 ("startable, but always signed"): a registry kind that starts through a package runner fetches and runs code, so the hub
    // alone never starts one: an unsigned routed `AgentStart` of it is refused whatever `signed_commands` says and whatever grant is
    // live (a grant is the hub acting for a while, not a person signing this start). A signed `AgentLaunch` names the kind in what was
    // signed, and is checked below.
    if let Some(command_request::Command::AgentStart(a)) = &req.command {
        let needs = grants.map_or_else(
            || a.kind.starts_with(crate::manifests::REGISTRY_PREFIX),
            |g| g.start_needs_signature(&a.kind),
        );
        if needs {
            return fail(
                Error::new(ErrorCode::NodePolicyDenied)
                    .with("node_id", "")
                    .with("rule", "registry_signed_start")
                    .with("kind", a.kind.as_str()),
            );
        }
    }
    // ADR-0041: grants are made and judged here, where the hub's commands enter the node. A command the policy lists
    // runs only under a live grant; the local socket never passes through this function.
    if grants.is_none()
        && matches!(
            req.command,
            Some(
                command_request::Command::DirectoryInspect(_)
                    | command_request::Command::DirectoryList(_)
                    | command_request::Command::AgentLaunch(_)
                    | command_request::Command::AgentResume(_)
            )
        )
    {
        return fail(
            Error::new(ErrorCode::NodePolicyDenied)
                .with("rule", "directory.authorization")
                .with("node_id", ""),
        );
    }
    // ADR-0064 decision 3: nor lists or cleans its workspaces for the hub.
    if grants.is_none()
        && matches!(
            req.command,
            Some(
                command_request::Command::WorkspacesList(_)
                    | command_request::Command::WorkspacesClean(_)
            )
        )
    {
        return fail(
            Error::new(ErrorCode::NodePolicyDenied)
                .with("rule", "workspaces.authorization")
                .with("node_id", ""),
        );
    }
    // ADR-0134 decision 4 (M3.10): nor lists the owner's accounts for the hub.
    if grants.is_none()
        && matches!(
            req.command,
            Some(command_request::Command::AgentAccounts(_))
        )
    {
        return fail(
            Error::new(ErrorCode::NodePolicyDenied)
                .with("rule", "accounts.authorization")
                .with("node_id", ""),
        );
    }
    // ADR-0154: nor a kind's earlier conversations.
    if grants.is_none()
        && matches!(
            req.command,
            Some(
                command_request::Command::AgentSessions(_)
                    | command_request::Command::AgentRestart(_)
                    | command_request::Command::AgentPromptLaunch(_)
                    | command_request::Command::AgentPromptReview(_)
            )
        )
    {
        return fail(
            Error::new(ErrorCode::NodePolicyDenied)
                .with("rule", "sessions.authorization")
                .with("node_id", ""),
        );
    }
    // ADR-0142: nor installs a program for the hub.
    if grants.is_none() && matches!(req.command, Some(command_request::Command::AgentInstall(_))) {
        return fail(
            Error::new(ErrorCode::NodePolicyDenied)
                .with("rule", "install.authorization")
                .with("node_id", ""),
        );
    }
    // ADR-0166: nor runs an agent's own updater for the hub.
    if grants.is_none()
        && matches!(
            req.command,
            Some(command_request::Command::AgentSelfUpdate(_))
        )
    {
        return fail(
            Error::new(ErrorCode::NodePolicyDenied)
                .with("rule", "self_update.authorization")
                .with("node_id", ""),
        );
    }
    // t-606: nor signs an agent in for the hub.
    if grants.is_none() && matches!(req.command, Some(command_request::Command::AgentSignIn(_))) {
        return fail(
            Error::new(ErrorCode::NodePolicyDenied)
                .with("rule", "sign_in.authorization")
                .with("node_id", ""),
        );
    }
    // ADR-0019 Amendment A: nor replaces its own program for the hub.
    if grants.is_none() && matches!(req.command, Some(command_request::Command::NodeUpdate(_))) {
        return fail(
            Error::new(ErrorCode::NodePolicyDenied)
                .with("rule", "update.authorization")
                .with("node_id", ""),
        );
    }
    // ADR-0171: nor makes a folder or clones for the hub.
    if grants.is_none()
        && matches!(
            req.command,
            Some(
                command_request::Command::FolderCreate(_) | command_request::Command::RepoClone(_)
            )
        )
    {
        return fail(
            Error::new(ErrorCode::NodePolicyDenied)
                .with("rule", "folder.authorization")
                .with("node_id", ""),
        );
    }
    // ADR-0210: nor pauses its agents, nor brings them back, for the hub.
    if grants.is_none()
        && matches!(
            req.command,
            Some(
                command_request::Command::AgentsPause(_)
                    | command_request::Command::AgentsResume(_)
            )
        )
    {
        return fail(
            Error::new(ErrorCode::NodePolicyDenied)
                .with("rule", "pause.authorization")
                .with("node_id", ""),
        );
    }
    // ADR-0172: nor binds a project's GitHub for the hub.
    if grants.is_none()
        && matches!(
            req.command,
            Some(command_request::Command::ProjectGithubConnect(_))
        )
    {
        return fail(
            Error::new(ErrorCode::NodePolicyDenied)
                .with("rule", "github.authorization")
                .with("node_id", ""),
        );
    }
    // ADR-0088: a node that cannot check a device's signature opens no preview for the hub.
    if grants.is_none() && matches!(req.command, Some(command_request::Command::PreviewOpen(_))) {
        return fail(
            Error::new(ErrorCode::NodePolicyDenied)
                .with("rule", "preview.authorization")
                .with("node_id", ""),
        );
    }
    if let Some(g) = grants {
        let now = crate::grants::now_ms();
        let done = |r: Result<agora_protocol::v1::command_ok::Result, Error>| CommandResponse {
            request_id: req.request_id.clone(),
            result: Some(match r {
                Ok(ok) => {
                    command_response::Result::Ok(agora_protocol::v1::CommandOk { result: Some(ok) })
                }
                Err(e) => command_response::Result::Err(e.to_info()),
            }),
        };
        use agora_protocol::v1::command_ok::Result as Ok_;
        match &req.command {
            // ADR-0154: a start that picked an earlier conversation is verified in the control handler itself (`directory-action-v6`),
            // so the local socket is held to the same signature and the nonce is spent once.
            Some(command_request::Command::AgentLaunch(a)) if !a.resume_session_id.is_empty() => {}
            Some(
                c @ (command_request::Command::DirectoryInspect(_)
                | command_request::Command::DirectoryList(_)
                | command_request::Command::AgentLaunch(_)
                | command_request::Command::AgentResume(_)),
            ) => {
                if let Err(e) = g.directory_action(c, now) {
                    return fail(e);
                }
            }
            // ADR-0064 decision 3: a clean-up of the whole machine's workspaces, only at a person's signature, never a grant.
            Some(
                c @ (command_request::Command::WorkspacesList(_)
                | command_request::Command::WorkspacesClean(_)),
            ) => {
                if let Err(e) = g.workspaces_action(c, now) {
                    return fail(e);
                }
            }
            // ADR-0134 decision 4 (M3.10): the owner's accounts only at a person's signature, never a grant.
            Some(command_request::Command::AgentAccounts(q)) => {
                if let Err(e) = g.accounts_action(q, now) {
                    return fail(e);
                }
            }
            // ADR-0154: a kind's earlier conversations only at the owner's signature, never a grant: verified in the control handler
            // itself, as the default login is.
            Some(
                command_request::Command::AgentSessions(_)
                | command_request::Command::AgentRestart(_)
                | command_request::Command::AgentPromptLaunch(_)
                | command_request::Command::AgentPromptReview(_),
            ) => {}
            // ADR-0142 item 4: an install only at a person's signature over the node's own plan, never a grant.
            Some(command_request::Command::AgentInstall(i)) => {
                if let Err(e) = g.agent_install_action(i, now) {
                    return fail(e);
                }
            }
            // ADR-0166 item 3: an agent's own updater only at the owner's signature over the node's own plan, never a grant.
            Some(command_request::Command::AgentSelfUpdate(u)) => {
                if let Err(e) = g.agent_self_update_action(u, now) {
                    return fail(e);
                }
            }
            // ADR-0171: a new folder or a clone only at a person's signature over exactly it, never a grant.
            Some(
                c @ (command_request::Command::FolderCreate(_)
                | command_request::Command::RepoClone(_)),
            ) => {
                if let Err(e) = g.folder_action(c, now) {
                    return fail(e);
                }
            }
            // ADR-0210: a pause and Resume all start processes later, so only at a person's signature over exactly it, never a grant.
            // The preview changes nothing, and a change of a pause starts nothing: neither is signed.
            Some(
                c @ (command_request::Command::AgentsPause(_)
                | command_request::Command::AgentsResume(_)),
            ) => {
                if let Err(e) = g.pause_action(c, now) {
                    return fail(e);
                }
            }
            // ADR-0172: binding a project's GitHub through the machine's own login only at the owner's signature over exactly it, never
            // a grant. The plan and the disconnect are not signed: one changes nothing, the other only narrows.
            Some(c @ command_request::Command::ProjectGithubConnect(_)) => {
                if let Err(e) = g.github_connect_action(c, now) {
                    return fail(e);
                }
            }
            // ADR-0019 Amendment A decision 4: an update only at a person's signature over this node and this release, never a grant:
            // checked where it runs (`updates::Updates::start`, so the local socket is held to the same signature); no grant is asked
            // for or used here. ADR-0149 likewise verifies the default login query in the control handler itself.
            Some(
                command_request::Command::NodeUpdate(_)
                | command_request::Command::AgentDefaultLogin(_)
                | command_request::Command::LocalTaskReviewDecide(_),
            ) => {}
            // ADR-0088: only a person's signature opens a forward, never a grant (the hub acting for a while). The control socket
            // takes the verified device as the forward's creator.
            Some(command_request::Command::PreviewOpen(o)) => {
                if let Err(e) = g.preview_action(o, now) {
                    return fail(e);
                }
            }
            // t-606: a sign-in only at the owner's signature over the method this node announced, never a grant.
            Some(command_request::Command::AgentSignIn(c)) => {
                if let Err(e) = g.agent_sign_in(c, now) {
                    return fail(e);
                }
            }
            Some(command_request::Command::GrantCreate(c)) => {
                return done(
                    g.create(c, now)
                        .map(|()| Ok_::Empty(agora_protocol::v1::Empty {})),
                );
            }
            Some(command_request::Command::GrantList(_)) => {
                return done(Ok(Ok_::GrantList(agora_protocol::v1::GrantListResult {
                    grants: g.list(now),
                    // ADR-0119: no remote grants until its step 2. ADR-0170: the start grants are the spawner's (`run_routed`).
                    remote_grants: Vec::new(),
                    start_grants: Vec::new(),
                })));
            }
            Some(command_request::Command::GrantRevoke(r)) => {
                g.revoke(&r.grant_id);
                return done(Ok(Ok_::Empty(agora_protocol::v1::Empty {})));
            }
            // ADR-0153: the node control handler verifies the action signature before checking the grant.
            Some(
                command_request::Command::AgentPromptBound(_)
                | command_request::Command::AgentPromptBoundStatus(_),
            ) => {}
            Some(c) => {
                if let Err(e) = g.gate(c, now) {
                    return fail(e);
                }
            }
            None => {}
        }
    }
    // A command that opens a stream needs a stream of its own (protocol.md, terminal relay).
    if req
        .command
        .as_ref()
        .is_some_and(crate::control::opens_stream)
    {
        return misplaced(req.request_id.clone());
    }
    // ADR-0082: the control token is for the local socket only; the hub neither knows nor may probe it, so the command is not
    // carried to the socket (where a wrong token would end the node's own kept connection).
    if matches!(req.command, Some(command_request::Command::ControlAuth(_))) {
        return fail(
            Error::new(ErrorCode::ProtocolCapabilityMissing).with("capability", "control.auth"),
        );
    }
    let Some(socket) = socket else {
        return fail(
            Error::new(ErrorCode::NodePolicyDenied)
                .with("node_id", "")
                .with("rule", "commands.routed"),
        );
    };
    // A kept connection may have gone stale since the last key; one fresh attempt follows its failure. Not for a signed delivery: a
    // GitHub action can have reached the provider even when this connection loses its answer, and an install's or a sign-in's nonce is
    // spent already (ADR-0142, t-606), so a second attempt would find the first one running.
    let signed_delivery = matches!(
        req.command,
        Some(
            command_request::Command::GithubActionExecute(_)
                | command_request::Command::AgentInstall(_)
                | command_request::Command::AgentSelfUpdate(_)
                | command_request::Command::FolderCreate(_)
                | command_request::Command::RepoClone(_)
                | command_request::Command::AgentSignIn(_)
                | command_request::Command::AgentDefaultLogin(_)
                | command_request::Command::AgentPromptBound(_)
                | command_request::Command::AgentPromptBoundStatus(_)
                | command_request::Command::AgentSessions(_)
                | command_request::Command::AgentRestart(_)
                | command_request::Command::AgentPromptLaunch(_)
                | command_request::Command::AgentPromptReview(_)
        )
    ) || matches!(&req.command, Some(command_request::Command::AgentLaunch(a)) if !a.resume_session_id.is_empty());
    let (attempts, deadline) = match req.command {
        Some(command_request::Command::GithubActionExecute(_)) => (1, Duration::from_secs(35)),
        _ if signed_delivery => (1, ROUTED_DEADLINE),
        _ => (2, ROUTED_DEADLINE),
    };
    for attempt in 0..attempts {
        // A signed delivery's one attempt always goes on a fresh connection: a kept one may have gone stale, and its failure would
        // cost the person a new signature (agora-86's review).
        let client = match kept.take() {
            Some(c) if attempt == 0 && !signed_delivery => Ok(c),
            _ => crate::control::Client::connect(socket),
        };
        if let Ok(mut c) = client {
            if let Ok(resp) = c.request(&req, deadline) {
                *kept = Some(c);
                return resp;
            }
        }
    }
    fail(Error::new(ErrorCode::NodeTimeout).with("node_id", ""))
}

/// Longest a routed command may take on the node before the hub is told it timed out.
const ROUTED_DEADLINE: Duration = Duration::from_secs(25);

/// A running uplink thread. Dropping it stops the connection (agents are not affected).
pub struct UplinkHandle {
    stop: Arc<AtomicBool>,
    wake: Arc<crate::event_buffer::Marks>,
    thread: Option<JoinHandle<()>>,
}

impl UplinkHandle {
    /// Ends the connection because this node stops: the hub hears a close, not a connection cut off, and shows the machine offline for
    /// that. Waits at most `within`: a hub that takes nothing more does not hold the node's end. The thread is left to the process's end
    /// then.
    pub fn end(mut self, within: Duration) {
        self.stop.store(true, Ordering::Release);
        self.wake.wake();
        let until = std::time::Instant::now() + within;
        if let Some(t) = self.thread.take() {
            while !t.is_finished() && std::time::Instant::now() < until {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }
}

impl Drop for UplinkHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.wake.wake();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Starts connecting to the hub in the background and keeps doing so (see [`redial_wait`]) until dropped.
pub fn spawn(sink: Arc<EventSink>, link: HubLink) -> std::io::Result<UplinkHandle> {
    let stop = Arc::new(AtomicBool::new(false));
    let wake = Arc::clone(sink.link_wake());
    let thread = {
        let stop = Arc::clone(&stop);
        std::thread::Builder::new()
            .name("agora-uplink".into())
            .spawn(move || {
                let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                else {
                    return;
                };
                rt.block_on(async {
                    let mut redial = Redial::default();
                    let mut away = Away::default();
                    let mut last_dial = LastDial::default();
                    let mut last_dial_loaded = false;
                    let mut saved_dial = last_dial::Saver::default();
                    // t-6238: the hub's refusals of one of this node's events in a row (`EventRefused`); a link the hub took and ended
                    // otherwise starts it over, a dial that failed does not.
                    let mut refusals = 0u32;
                    let mut last = String::new();
                    let notes = crate::uplink_disk::Notes::start();
                    let note = |s: crate::link_state::LinkState| {
                        if let Some(d) = link.state_dir.clone() {
                            // One that is not kept is written again with the next dial.
                            notes.write(None, move || s.write(&d));
                        }
                    };
                    note(crate::link_state::LinkState::Connecting);
                    // ADR-0086 step 3: since when the hub has not taken a connection, and when this node next looks for where its
                    // Agora's hub serves now (`hub_find`).
                    // ADR-0086 step 3: the proof-only notify of the old hub (`hub_notify`), on its own task, once a minute at most
                    // (per-address backoff in hub_notify), for as long as the link runs.
                    {
                        let link = link.clone();
                        // One sleep for the whole minute: the stop ends this runtime, and the task with it. Steps of 100 ms woke the
                        // processor 20 times a second for nothing (t-19500).
                        tokio::spawn(async move {
                            let mut last = std::collections::HashMap::new();
                            loop {
                                crate::hub_notify::pass(&link, &mut last).await;
                                tokio::time::sleep(Duration::from_secs(60)).await;
                            }
                        });
                    }
                    let mut down_since: Option<std::time::Instant> = None;
                    let mut look_at: Option<std::time::Instant> = None;
                    let mut look_every = crate::hub_find::LOOK_AFTER;
                    while !stop.load(Ordering::Acquire) {
                        let started = std::time::Instant::now();
                        let accepted = AtomicBool::new(false);
                        // ADR-0200 layer 1 (D1): down until the hub takes this dial; a permission prompt asked meanwhile is not
                        // brought to the window.
                        sink.set_hub_link(crate::daemon::HubLinkState::Down);
                        // A renewed certificate is used from this dial on (ADR-0085). Read off the runtime's thread: the files wait
                        // for the link folder's guard.
                        // ADR-0086 step 3: so is a CA a takeover's record pinned, and a follow a crash left half done is finished
                        // first (`hub_record::reconcile`).
                        let dialled = match link.certs.clone() {
                            Some(source) => {
                                let (state_dir, devices) =
                                    (link.state_dir.clone(), link.devices.clone());
                                let started_ca = link.ca_pem.clone();
                                let now = tokio::task::spawn_blocking(move || {
                                    let mut ca = source.current_ca();
                                    if let (Some(dir), Some(devices)) = (&state_dir, &devices) {
                                        let pinned = ca.as_deref().unwrap_or(&started_ca);
                                        if let Some(moved) = crate::hub_record::reconcile(
                                            dir,
                                            pinned,
                                            devices,
                                            source.as_ref(),
                                            crate::grants::now_ms(),
                                        ) {
                                            ca = Some(moved);
                                        } else if let Some(pinned) = &ca {
                                            // Only by the folder's own CA: while it cannot be read, nothing is judged.
                                            let secs = crate::grants::now_ms() / 1000;
                                            crate::hub_record::leave_strange(dir, pinned, secs);
                                        }
                                    }
                                    // t-966: also after a takeover it followed (the folder's CA is then the kept record's).
                                    let url = crate::hub_record::link_url(
                                        source.as_ref(),
                                        &started_ca,
                                        state_dir.as_deref(),
                                        devices.as_deref(),
                                        crate::grants::now_ms(),
                                    );
                                    (source.current(), ca, url)
                                })
                                .await
                                .ok();
                                let (pair, ca, url) = now.unwrap_or_default();
                                let mut l = link.clone();
                                if let Some(url) = url {
                                    l.url = url;
                                }
                                if let Some((cert_pem, key_pem)) = pair {
                                    l.cert_pem = cert_pem;
                                    l.key_pem = key_pem;
                                }
                                if let Some(ca_pem) = ca {
                                    l.ca_pem = ca_pem;
                                }
                                l
                            }
                            None => link.clone(),
                        };
                        // ADR-0212: the CA this dial trusts is the hub's the event log belongs to, or that log is set aside first. Before
                        // every dial, since a join can change the CA while this node runs.
                        let ours = {
                            let (sink, l) = (Arc::clone(&sink), dialled.clone());
                            tokio::task::spawn_blocking(move || {
                                sink.belong_to(&l.ca_pem, |from| {
                                    let (Some(dir), Some(devices)) = (&l.state_dir, &l.devices)
                                    else {
                                        return false;
                                    };
                                    crate::hub_record::followed_from(
                                        dir,
                                        from,
                                        &l.ca_pem,
                                        devices,
                                        l.certs.as_deref(),
                                        crate::grants::now_ms(),
                                    )
                                })
                            })
                            .await
                            .unwrap_or_else(|e| Err(std::io::Error::other(e)))
                        };
                        if let Err(e) = ours {
                            let e = LinkError::RecordNotSetAside(e.to_string());
                            note(e.link_state());
                            let now = format!("{e:?}");
                            if now != last {
                                crate::log_line!("hub link: {now}");
                                last = now;
                            }
                            let wait = redial.next(false, std::time::Instant::now(), 0);
                            hold_off(wait, &stop, Wake::now).await;
                            continue;
                        }
                        // The offers this dial says, read once: the `Hello` carries this value and the watcher compares against it, so a
                        // change at any moment after it is seen.
                        let (dir, holder) =
                            (dialled.state_dir.clone(), dialled.holder_confined.clone());
                        let load_dial = !last_dial_loaded;
                        let read = tokio::task::spawn_blocking(move || {
                            let offers = offers_for(dir.as_deref(), holder.as_deref());
                            let hint = load_dial.then(|| {
                                dir.as_deref().map(last_dial::read).unwrap_or_default()
                            });
                            (offers, hint)
                        });
                        let dialled_offers = match read.await {
                            Ok((offers, hint)) => {
                                if let Some(hint) = hint {
                                    saved_dial = last_dial::Saver::new(hint.clone());
                                    last_dial = hint;
                                }
                                last_dial_loaded = true;
                                offers
                            }
                            Err(e) => {
                                crate::log_line!("hub link: this machine's offers: {e}");
                                let wait = redial.next(false, std::time::Instant::now(), 0);
                                hold_off(wait, &stop, Wake::now).await;
                                continue;
                            }
                        };
                        away.dialling();
                        // `up` is written as soon as the hub has taken the connection, not when it ends.
                        let connected = std::sync::Mutex::new(None);
                        let r = {
                            let run = run_once_noting(
                                &dialled,
                                &sink,
                                &stop,
                                &accepted,
                                dialled_offers,
                                Some(&connected),
                                Some(&mut last_dial),
                                redial.pace(std::time::Instant::now()),
                            );
                            let up = async {
                                while !accepted.load(Ordering::Acquire) {
                                    tokio::time::sleep(Duration::from_millis(50)).await;
                                }
                                let at = std::time::Instant::now();
                                sink.set_hub_link(crate::daemon::HubLinkState::Up);
                                if let Some(source) = dialled.certs.clone() {
                                    let pem = dialled.cert_pem.clone();
                                    drop(tokio::task::spawn_blocking(move || {
                                        source.accepted(&pem);
                                    }));
                                }
                                if let Some(dir) = dialled.state_dir.clone() {
                                    let url = connected
                                        .lock()
                                        .ok()
                                        .and_then(|c| c.as_ref().map(|(u, _)| u.clone()));
                                    let ca = dialled.ca_pem.clone();
                                    let node = sink.node_id().to_string();
                                    notes.write(Some(NOTE_AGAIN), move || match &url {
                                        Some(url) => {
                                            crate::link_state::LinkState::write_connected(
                                                &dir, &node, url, &ca,
                                            )
                                        }
                                        None => crate::link_state::LinkState::Up.write(&dir),
                                    });
                                }
                                // A hub that takes a connection and drops it is not back.
                                saved_dial.after_settled(dialled.state_dir.as_deref(), &connected).await;
                                if let Some(line) = away.back(at) {
                                    crate::log_line!("{line}");
                                }
                                std::future::pending::<()>().await;
                            };
                            let changed = offers_changed(
                                dialled.state_dir.clone(),
                                dialled.holder_confined.clone(),
                                dialled_offers,
                                &accepted,
                            );
                            // F517950: a dial begun before the machine slept waits for an answer to where it was then; it is given
                            // up. Once the hub took the connection, the conversation watches for a sleep itself.
                            tokio::select! {
                                r = run => r,
                                () = up => Ok(()),
                                () = changed => Err(LinkError::OffersChanged),
                                () = slept_while_dialling(&accepted, Wake::now) => Err(LinkError::Suspended),
                            }
                        };
                        // ADR-0200 layer 1 (D1): the run ended, whichever way.
                        sink.set_hub_link(crate::daemon::HubLinkState::Down);
                        last_dial.finish(
                            accepted.load(Ordering::Acquire),
                            connected.lock().ok().and_then(|mut c| c.take()),
                        );
                        if stop.load(Ordering::Acquire) {
                            break;
                        }
                        // New offers are said on a new connection at once: the hub was not away.
                        if !matches!(r, Err(LinkError::OffersChanged)) {
                            away.lost(std::time::Instant::now());
                        }
                        let healthy =
                            accepted.load(Ordering::Acquire) && started.elapsed() >= REDIAL_STEADY;
                        if healthy {
                            last.clear();
                        }
                        // Why the hub could not be reached, once per change, so a node that never connects is not silent. Codes and
                        // transport detail only: this goes to the node's log, not to the user's screen.
                        note(match &r {
                            Err(e) => e.link_state(),
                            Ok(()) => {
                                crate::link_state::LinkState::down(crate::link_state::CLOSED, "")
                            }
                        });
                        if let Err(e) = &r {
                            let now = format!("{e:?}");
                            if now != last {
                                crate::log_line!("hub link: {now}");
                                last = now;
                            }
                        } else {
                            last.clear();
                        }
                        // ADR-0086 step 3: a hub away for a while may have been taken over elsewhere: look on the LAN, then less and
                        // less often. A record found and taken is dialled at once.
                        if accepted.load(Ordering::Acquire) {
                            down_since = None;
                            look_at = None;
                            look_every = crate::hub_find::LOOK_AFTER;
                        } else {
                            let since = *down_since.get_or_insert_with(std::time::Instant::now);
                            let now = std::time::Instant::now();
                            if since.elapsed() >= crate::hub_find::LOOK_AFTER
                                && look_at.is_none_or(|t| now >= t)
                            {
                                look_at = Some(now + look_every);
                                look_every = (look_every * 2).min(crate::hub_find::LOOK_EVERY_MAX);
                                if let (Some(dir), Some(devices)) =
                                    (link.state_dir.clone(), link.devices.clone())
                                {
                                    let place = crate::hub_record::Place {
                                        dir,
                                        ca_pem: dialled.ca_pem.clone(),
                                        pin: link.certs.clone(),
                                    };
                                    let took = tokio::task::spawn_blocking(move || {
                                        crate::hub_find::look(
                                            &place,
                                            &devices,
                                            crate::grants::now_ms(),
                                        )
                                    })
                                    .await
                                    .unwrap_or(false);
                                    if took {
                                        redial = Redial::default();
                                        continue;
                                    }
                                }
                            }
                        }
                        // A process that was suspended dials again at once (ADR-0070): the hub is likely fine, the node was not running.
                        if matches!(r, Err(LinkError::Suspended)) {
                            redial = Redial::default();
                            continue;
                        }
                        // The hub is fine and so is the node: it only has new offers to say, so it dials at once.
                        if matches!(r, Err(LinkError::OffersChanged)) {
                            redial = Redial::default();
                            continue;
                        }
                        let mut jitter = [0u8];
                        let _ = getrandom::getrandom(&mut jitter);
                        let wait = if matches!(r, Err(LinkError::EventRefused { .. })) {
                            // t-6238: sending the same event again at once would be refused again; the hub is fine, so the schedule
                            // for an absent hub starts over after the hold-off.
                            redial = Redial::default();
                            let wait = event_refused_wait(refusals);
                            refusals = refusals.saturating_add(1);
                            wait
                        } else {
                            if accepted.load(Ordering::Acquire) {
                                refusals = 0;
                            }
                            redial.next(healthy || r.is_ok(), std::time::Instant::now(), jitter[0])
                        };
                        if hold_off(wait, &stop, Wake::now).await {
                            redial = Redial::default();
                        }
                    }
                    notes.end().await;
                });
            })?
    };
    Ok(UplinkHandle {
        stop,
        wake,
        thread: Some(thread),
    })
}

/// One command on a connection of its own, made with this node's certificate (ADR-0061, ADR-0085): the running connection is not
/// replaced. Sends `command` as the first command and returns the hub's answer. Blocks the calling thread.
/// A connection of its own to the hub at the link's address, made with this node's certificate (`wss://` only: without TLS the hub
/// cannot tell who is asking, so it would not answer), given up after the silence deadline as the uplink's own dial is: a hub that took
/// the connection and then says nothing must not hold the caller forever. ADR-0061's one-shot questions and ADR-0086's standby use it.
pub async fn open_conn(
    link: &HubLink,
    what: &str,
) -> Result<Conn<tokio_rustls::client::TlsStream<TcpStream>>, LinkError> {
    let (tls, host, addr) = split_url(&link.url)?;
    if !tls {
        return Err(LinkError::Bad(format!("{what} needs wss://")));
    }
    let open = async {
        let tcp = connect_hub_tcp(&addr)
            .await
            .map_err(|e| LinkError::Transport(e.to_string()))?;
        let name = ServerName::try_from(host).map_err(|e| LinkError::Bad(e.to_string()))?;
        let stream = connector(link)?
            .connect(name, tcp)
            .await
            .map_err(|e| LinkError::Transport(e.to_string()))?;
        Ok::<_, LinkError>(ws::connect(stream, &link.url).await?)
    };
    match tokio::time::timeout(SILENCE_DEADLINE, open).await {
        Ok(r) => r,
        Err(_) => Err(LinkError::Silent),
    }
}

fn ask_once(
    link: &HubLink,
    request_id: &str,
    command: command_request::Command,
    what: &str,
) -> Result<command_response::Result, LinkError> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| LinkError::Transport(e.to_string()))?;
    let out = rt.block_on(async {
        let mut conn = open_conn(link, what).await?;
        let req = CommandRequest {
            request_id: request_id.into(),
            idempotency_key: String::new(),
            target_node: String::new(),
            command: Some(command),
        };
        conn.send(&frame(STREAM_COMMANDS, 0, req.encode_to_vec()))
            .await?;
        let f = match tokio::time::timeout(Duration::from_secs(15), conn.recv()).await {
            Ok(Ok(Some(f))) => f,
            Ok(Ok(None)) => return Err(LinkError::Closed),
            Ok(Err(e)) => return Err(e.into()),
            Err(_) => return Err(LinkError::Transport("the hub did not answer".into())),
        };
        let resp = CommandResponse::decode(f.payload.as_slice())
            .map_err(|_| LinkError::Transport("bad response".into()))?;
        resp.result
            .ok_or_else(|| LinkError::Transport("empty answer".into()))
    });
    // Past the deadline a name lookup may still run on a blocking thread: the runtime does not wait for it.
    rt.shutdown_background();
    out
}

/// ADR-0061: the devices registered on the hub (candidates only), asked on a connection of its own made with this node's certificate,
/// so the node's running connection is not replaced. Blocks the calling thread; for `agora node trust --from-hub`.
pub fn list_devices(link: &HubLink) -> Result<Vec<agora_protocol::v1::DeviceInfo>, LinkError> {
    use agora_protocol::v1::{command_ok, DeviceList};
    match ask_once(
        link,
        "devices",
        command_request::Command::DeviceList(DeviceList {}),
        "asking for devices",
    )? {
        command_response::Result::Ok(ok) => match ok.result {
            Some(command_ok::Result::DeviceList(l)) => Ok(l.devices),
            _ => Err(LinkError::Transport("unexpected answer".into())),
        },
        command_response::Result::Err(e) => Err(LinkError::Refused(e.code)),
    }
}

/// Why a renewal got no certificate.
#[derive(Debug)]
pub enum RenewError {
    /// The hub answered with an error: its code and the `reason` parameter of `enroll.renew_refused` (empty when it had none).
    Refused { code: String, reason: String },
    /// The question or the answer did not get through (hub away, connection refused, bad answer): try again later.
    Link(LinkError),
}

/// ADR-0085: asks the hub for a new certificate. One connection made with this node's CURRENT certificate (`link`), one
/// `RenewRequest` carrying `csr_pem`, one answer: the new certificate's PEM. Blocks the calling thread; the caller keeps the request
/// and its key until it has stored the answer, and sends the same request again after any failure (the hub answers it again with the
/// same certificate).
pub fn renew(link: &HubLink, csr_pem: &str) -> Result<String, RenewError> {
    use agora_protocol::v1::{command_ok, RenewRequest};
    let answer = ask_once(
        link,
        "renew",
        command_request::Command::Renew(RenewRequest {
            csr_pem: csr_pem.into(),
        }),
        "renewing a certificate",
    )
    .map_err(RenewError::Link)?;
    match answer {
        command_response::Result::Ok(ok) => match ok.result {
            Some(command_ok::Result::Renew(r)) => Ok(r.cert_pem),
            _ => Err(RenewError::Link(LinkError::Transport(
                "unexpected answer".into(),
            ))),
        },
        command_response::Result::Err(e) => {
            let reason = match e.params.get("reason").and_then(|p| p.value.as_ref()) {
                Some(agora_protocol::v1::param_value::Value::Str(s)) => s.clone(),
                _ => String::new(),
            };
            Err(RenewError::Refused {
                code: e.code,
                reason,
            })
        }
    }
}

/// What an enrollment answer must be before this machine keeps it (t-832 F2300; the checks pairing makes, `docs/specs/pairing.md` section
/// 5 step 6a): its `answer_ca_pem` is exactly one certificate, and one of `pinned_ca_pem`'s (the CA this machine trusted for the
/// connection), so the hub cannot have it trust another CA for good; and its `cert_pem` chains to that CA, is valid now (a start up to
/// [`crate::cert_renew::RENEW_FUTURE_START`] ahead is taken, as ADR-0085 Amendment A takes it, so a machine whose clock is behind still
/// enrolls), lasts at most a year and a day, is for client authentication and not a CA, names `node_id`, and carries the key of
/// `csr_pem` (this machine's own request: a certificate for another key is of no use). Returns the name of the check that failed: `ca`,
/// `request`, `certificate`, `validity`, `chain`, `usage`, `subject` or `key`.
pub fn check_enroll_answer(
    pinned_ca_pem: &str,
    answer_ca_pem: &str,
    cert_pem: &str,
    node_id: &str,
    csr_pem: &str,
    now_secs: i64,
) -> Result<(), &'static str> {
    let mut answer = CertificateDer::pem_slice_iter(answer_ca_pem.as_bytes());
    let (Some(Ok(ca)), None) = (answer.next(), answer.next()) else {
        return Err("ca");
    };
    let pinned = CertificateDer::pem_slice_iter(pinned_ca_pem.as_bytes())
        .filter_map(Result::ok)
        .any(|p| p.as_ref() == ca.as_ref());
    if !pinned {
        return Err("ca");
    }
    let mut roots = rustls::RootCertStore::empty();
    roots.add(ca).map_err(|_| "ca")?;
    let csr_der = x509_parser::pem::parse_x509_pem(csr_pem.as_bytes())
        .map_err(|_| "request")?
        .1
        .contents;
    crate::pairing_client::check_client_certificate(
        Arc::new(roots),
        cert_pem,
        node_id,
        &csr_der,
        now_secs,
        crate::cert_renew::RENEW_FUTURE_START,
    )
    .map_err(|e| match e {
        crate::pairing_client::PairError::CertificateInvalid(what) => what,
        _ => "certificate",
    })
}

/// Enrolls this node with a hub: presents the one-time `code` and a CSR over TLS that trusts only `ca_pem`, and
/// returns the hub's answer (the certificate for the id the hub approved, and the CA to keep pinning). Blocks the
/// calling thread; enrollment happens once, from the CLI.
pub fn enroll(
    url: &str,
    ca_pem: &str,
    code: &str,
    node_id: &str,
    csr_pem: &str,
) -> Result<agora_protocol::v1::EnrollResponse, LinkError> {
    use agora_protocol::v1::{
        command_ok, command_request, command_response, CommandRequest, CommandResponse,
        EnrollRequest,
    };
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| LinkError::Transport(e.to_string()))?;
    let out = rt.block_on(async {
        let (tls, host, addr) = split_url(url)?;
        if !tls {
            return Err(LinkError::Bad("enrollment needs wss://".into()));
        }
        let bad = |e: &dyn std::fmt::Display| LinkError::Bad(e.to_string());
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let mut roots = rustls::RootCertStore::empty();
        for c in CertificateDer::pem_slice_iter(ca_pem.as_bytes()) {
            roots.add(c.map_err(|e| bad(&e))?).map_err(|e| bad(&e))?;
        }
        let cfg = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|e| bad(&e))?
            .with_root_certificates(roots)
            .with_no_client_auth();
        // Given up after the silence deadline, as the uplink's own dial is: a hub that took the connection and then says nothing
        // must not hold enrollment forever.
        let open = async {
            let tcp = connect_hub_tcp(&addr)
                .await
                .map_err(|e| LinkError::Transport(e.to_string()))?;
            let name = ServerName::try_from(host).map_err(|e| bad(&e))?;
            let stream = tokio_rustls::TlsConnector::from(Arc::new(cfg))
                .connect(name, tcp)
                .await
                .map_err(|e| LinkError::Transport(e.to_string()))?;
            Ok::<_, LinkError>(ws::connect(stream, url).await?)
        };
        let mut conn = match tokio::time::timeout(SILENCE_DEADLINE, open).await {
            Ok(r) => r?,
            Err(_) => return Err(LinkError::Silent),
        };
        let req = CommandRequest {
            request_id: "enroll".into(),
            idempotency_key: String::new(),
            target_node: String::new(),
            command: Some(command_request::Command::Enroll(EnrollRequest {
                code: code.into(),
                node_id: node_id.into(),
                csr_pem: csr_pem.into(),
            })),
        };
        conn.send(&frame(
            agora_protocol::frame::STREAM_COMMANDS,
            0,
            req.encode_to_vec(),
        ))
        .await?;
        let f = match tokio::time::timeout(Duration::from_secs(15), conn.recv()).await {
            Ok(Ok(Some(f))) => f,
            Ok(Ok(None)) => return Err(LinkError::Closed),
            Ok(Err(e)) => return Err(e.into()),
            Err(_) => return Err(LinkError::Transport("the hub did not answer".into())),
        };
        let resp = CommandResponse::decode(f.payload.as_slice())
            .map_err(|_| LinkError::Transport("bad response".into()))?;
        match resp.result {
            Some(command_response::Result::Ok(ok)) => match ok.result {
                Some(command_ok::Result::Enroll(e)) => Ok(e),
                _ => Err(LinkError::Transport("unexpected answer".into())),
            },
            Some(command_response::Result::Err(e)) => Err(LinkError::Refused(e.code)),
            None => Err(LinkError::Transport("empty answer".into())),
        }
    });
    // Past the deadline a name lookup may still run on a blocking thread: the runtime does not wait for it.
    rt.shutdown_background();
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    #[test]
    fn git_reads_leave_time_for_the_routed_reply() {
        assert!(crate::git::WINDOW_GIT_TIME < super::ROUTED_DEADLINE);
        assert!(crate::git::WINDOW_LOG_TIME < std::time::Duration::from_secs(10));
        assert!(crate::git::WINDOW_LOG_TIME < super::ROUTED_DEADLINE);
    }

    #[test]
    fn not_delivered_is_only_sent_on_an_agreed_link() {
        use agora_protocol::v1::DispatchFailureReason::{NotDelivered, Refused, Unspecified};
        let call = agora_protocol::v1::BoardCall {
            tool: "task_dispatch_release".into(),
            dispatch_failure_reason: NotDelivered as i32,
            ..Default::default()
        };
        let mut old = call.clone();
        super::dispatch_reason_for_link(&mut old, &[]);
        assert_eq!(old.dispatch_failure_reason(), Unspecified);
        old.dispatch_failure_reason = Refused as i32;
        super::dispatch_reason_for_link(&mut old, &[]);
        assert_eq!(old.dispatch_failure_reason(), Refused);
        let mut new = call.clone();
        super::dispatch_reason_for_link(
            &mut new,
            &[agora_protocol::handshake::TASK_NOT_DELIVERED_V1.into()],
        );
        assert_eq!(new, call);
    }

    use super::*;

    #[test]
    fn board_join_repeat_follows_the_welcome_of_the_asking_link() {
        let mut link = Welcome {
            capabilities: vec![agora_protocol::handshake::BOARD_JOIN_REPEAT_V1.into()],
            ..Default::default()
        };
        let answer_on_current = repeatable_board_join_on_link(&link);
        assert!(answer_on_current);
        link = Welcome::default();
        assert!(!repeatable_board_join_on_link(&link));
        // A later link cannot change the agreement captured for the first ask.
        assert!(answer_on_current);
    }

    /// ADR-0197 (agent-249's M1, agent-258): a dial waits for the node's answer on jobs before its first message, so its capabilities
    /// say `job.v1` when the runner turns on late; a node already decided (on or off) dials at once; one whose answer never comes waits
    /// the limit once, then is taken as off and no later dial waits.
    #[test]
    fn a_dial_waits_once_for_the_nodes_answer_on_jobs() {
        use std::sync::atomic::{AtomicBool, AtomicUsize};
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        // A late answer: the node decides 300 ms after the dial began, and the dial goes on then (the capabilities are read after
        // it; that a runner turned on late answers `enabled` is `a_handler_added_while_off_is_told_once_on`).
        let runner = Arc::new(crate::jobs::Runner::new());
        let late = Arc::clone(&runner);
        let asks = AtomicUsize::new(0);
        let at = std::time::Instant::now();
        let turned = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            late.decide_off();
        });
        let got = rt.block_on(jobs_decided_within(
            || {
                asks.fetch_add(1, Ordering::SeqCst);
                runner.decided()
            },
            Duration::from_secs(10),
        ));
        turned.join().unwrap();
        assert!(got, "decided before the limit");
        assert!(
            at.elapsed() >= Duration::from_millis(300) && at.elapsed() < Duration::from_secs(5)
        );
        assert!(asks.load(Ordering::SeqCst) > 1, "asked again while waiting");
        // Decided already: no wait at all.
        let at = std::time::Instant::now();
        assert!(rt.block_on(jobs_decided_within(
            || runner.decided(),
            Duration::from_secs(10)
        )));
        assert!(at.elapsed() < Duration::from_millis(100));
        // Never decided: the limit, then `stop_waiting` takes it as off and the next dial goes at once.
        let never = crate::jobs::Runner::new();
        let at = std::time::Instant::now();
        assert!(!rt.block_on(jobs_decided_within(
            || never.decided(),
            Duration::from_millis(300)
        )));
        assert!(at.elapsed() >= Duration::from_millis(300));
        never.stop_waiting();
        let at = std::time::Instant::now();
        assert!(rt.block_on(jobs_decided_within(
            || never.decided(),
            Duration::from_secs(10)
        )));
        assert!(
            at.elapsed() < Duration::from_millis(100),
            "no repeat wait after a decision"
        );
        assert!(!never.enabled(), "taken as off");
        // A node asked to stop while it waits: the wait ends at once (its caller asks `stop` beside the answer).
        let stop = AtomicBool::new(true);
        let undecided = crate::jobs::Runner::new();
        let at = std::time::Instant::now();
        let answered = || stop.load(Ordering::Acquire) || undecided.decided();
        assert!(rt.block_on(jobs_decided_within(answered, Duration::from_secs(10))));
        assert!(
            at.elapsed() < Duration::from_millis(100),
            "no wait on a node's exit"
        );
    }

    /// ADR-0169 (t-6003 S3b-3c): `flow.v1` only while the mesh writes teams; `flow.give.v1` and `flow.check.v1` as the machine's
    /// `flow` policy allows, also on a node that writes no board (its agents take a shared project's gives and checks, S3d).
    #[test]
    fn a_node_offers_flows_as_its_board_and_its_policy_allow() {
        use crate::daemon::FlowPolicy::{Give, GiveAndCheck, Off};
        use agora_protocol::handshake::{FLOW_CHECK_V1, FLOW_GIVE_V1, FLOW_V1};
        let offered = |writer, policy| flow_capabilities(writer, policy).collect::<Vec<_>>();
        assert!(offered(false, Off).is_empty());
        assert_eq!(offered(true, Off), [FLOW_V1]);
        assert_eq!(offered(true, Give), [FLOW_V1, FLOW_GIVE_V1]);
        assert_eq!(offered(false, GiveAndCheck), [FLOW_GIVE_V1, FLOW_CHECK_V1]);
        assert_eq!(
            offered(true, GiveAndCheck),
            [FLOW_V1, FLOW_GIVE_V1, FLOW_CHECK_V1]
        );
        let dir = std::env::temp_dir().join(format!("agora-flow-offers-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(crate::daemon::flow_policy_for(None), Off);
        assert_eq!(crate::daemon::flow_policy_for(Some(&dir)), Off);
        std::fs::write(
            dir.join(crate::daemon::POLICY_FILE),
            "flow = give_and_check\n",
        )
        .unwrap();
        let read = crate::daemon::flow_policy_for(Some(&dir));
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(read, GiveAndCheck);
    }

    /// ADR-0169 Amendment A decision 3 (t-6269 S3d-4c): a node with a mesh offers to take part in a shared project's flow while its
    /// policy lets a flow give here, writer of a board or not; never in the fixed list.
    #[test]
    fn a_node_offers_shared_flows_as_its_policy_gives() {
        use crate::daemon::FlowPolicy::{Give, GiveAndCheck, Off};
        use agora_protocol::handshake::FLOW_SHARED_V1;
        assert_eq!(flow_shared_capability(true, Off), None);
        assert_eq!(flow_shared_capability(true, Give), Some(FLOW_SHARED_V1));
        assert_eq!(
            flow_shared_capability(true, GiveAndCheck),
            Some(FLOW_SHARED_V1)
        );
        assert_eq!(flow_shared_capability(false, GiveAndCheck), None);
        assert!(!CAPABILITIES.contains(&FLOW_SHARED_V1));
        // Transport alone is insufficient until both writers validate pins at every step.
        assert!(!CAPABILITIES.contains(&agora_protocol::handshake::FLOW_SPECIALISTS_V1));
    }

    /// ADR-0169 Amendment D (t-11088 b4c): a node with a mesh offers several flows a project whatever its policy; one without a mesh
    /// keeps no flow; never in the fixed list.
    #[test]
    fn a_node_with_a_mesh_offers_several_flows_a_project() {
        use agora_protocol::handshake::FLOW_MANY_V1;
        assert_eq!(flow_many_capability(true), Some(FLOW_MANY_V1));
        assert_eq!(flow_many_capability(false), None);
        assert!(!CAPABILITIES.contains(&FLOW_MANY_V1));
    }

    /// ADR-0191 (t-11005): a node with a mesh offers to end a shared project's check by its run id only while its policy runs checks
    /// here; never in the fixed list.
    #[test]
    fn a_node_offers_to_end_checks_only_as_its_policy_runs_them() {
        use crate::daemon::FlowPolicy::{Give, GiveAndCheck, Off};
        use agora_protocol::handshake::FLOW_CHECK_END_V1;
        assert_eq!(flow_check_end_capability(true, Off), None);
        assert_eq!(flow_check_end_capability(true, Give), None);
        assert_eq!(
            flow_check_end_capability(true, GiveAndCheck),
            Some(FLOW_CHECK_END_V1)
        );
        assert_eq!(flow_check_end_capability(false, GiveAndCheck), None);
        assert!(!CAPABILITIES.contains(&FLOW_CHECK_END_V1));
    }

    /// ADR-0160 Amendment A decision 7 (t-6584 step 8): a dial offers `node.holder.confined.v1` only while the node's probe says it
    /// keeps its confined agents (its `sandbox.hold` on, a live holder session of link version 7, on a system whose holder starts them;
    /// the rule's own test covers the versions); a link with no probe never offers it, and it is never in the fixed list.
    #[test]
    fn a_node_offers_to_keep_its_confined_agents_only_while_its_holder_does() {
        use crate::holder::{HolderConfined, HolderHub, HolderSetup};
        use agora_protocol::handshake::NODE_HOLDER_CONFINED_V1;
        let hub = || {
            Some(Arc::new(HolderHub::new(HolderSetup {
                home: std::env::temp_dir().join("agora-no-such-home"),
                exe: std::path::PathBuf::from("agora"),
            })))
        };
        let offered =
            |probe: Option<&HolderConfined>| holder_confined_capability(&offers_for(None, probe));
        assert_eq!(offered(None), None);
        assert_eq!(offered(Some(&HolderConfined::new(true, None))), None);
        assert_eq!(offered(Some(&HolderConfined::new(false, hub()))), None);
        // No live session (no holder had yet, or one gone): not offered (agent-246's read).
        assert_eq!(offered(Some(&HolderConfined::new(true, hub()))), None);
        // Offers that say so (a live session of link version 7: `holder::holder_confined_offered`'s own test) carry the word.
        let keeps = PolicyOffers {
            holder_confined: true,
            ..PolicyOffers::default()
        };
        assert_eq!(
            holder_confined_capability(&keeps),
            Some(NODE_HOLDER_CONFINED_V1)
        );
        assert!(!CAPABILITIES.contains(&NODE_HOLDER_CONFINED_V1));
    }

    /// ADR-0160 Amendment B: the terminals word follows its own offer, never the fixed list, and never with the other word.
    #[test]
    fn a_node_offers_its_confined_terminals_only_on_its_own_evidence() {
        use agora_protocol::handshake::NODE_HOLDER_CONFINED_TERMINALS_V1 as WORD;
        assert_eq!(
            holder_confined_terminals_capability(&PolicyOffers::default()),
            None
        );
        let kept = PolicyOffers {
            holder_confined_terminals: true,
            ..PolicyOffers::default()
        };
        assert_eq!(holder_confined_terminals_capability(&kept), Some(WORD));
        let both = PolicyOffers {
            holder_confined: true,
            ..kept
        };
        assert_eq!(holder_confined_terminals_capability(&both), None);
        assert!(!CAPABILITIES.contains(&WORD));
        // A node with no probe never offers it.
        assert!(!offers_for(None, None).holder_confined_terminals);
    }

    /// t-15499: the word is offered while an older holder keeps an agent, and goes with it.
    #[test]
    fn a_node_offers_its_older_keeper_only_while_it_keeps_an_agent() {
        use crate::holder::{HolderConfined, HolderHub, HolderSetup};
        use agora_protocol::handshake::NODE_KEEPER_OLDER_V1 as WORD;
        if !agora_platform::HOLDER_BUILT {
            return;
        }
        let home = std::env::temp_dir().join(format!("agora-older-offer-{}", std::process::id()));
        agora_platform::ensure_private_dir(&home.join("run")).unwrap();
        let hub = Arc::new(HolderHub::new(HolderSetup {
            home: home.clone(),
            exe: std::path::PathBuf::from("agora"),
        }));
        let probe = HolderConfined::new(false, Some(hub));
        let offered = || older_keeper_capability(&offers_for(None, Some(&probe)));
        let me = std::process::id();
        let start = agora_platform::process_start_time(me).unwrap();
        let keeps = |agents: usize| {
            let text = format!("{me} {start} {agents}\n");
            std::fs::write(
                crate::holder_note::info_path(&home, crate::holder_note::Place::First),
                text,
            )
            .unwrap();
        };
        let newest = crate::holder_link::LINK_VERSION_NEWEST;
        assert_eq!(offered(), None);
        keeps(2);
        crate::holder_note::write(&home, crate::holder_note::Place::First, newest, me, start);
        assert_eq!(offered(), None);
        crate::holder_note::write(
            &home,
            crate::holder_note::Place::First,
            newest - 1,
            me,
            start,
        );
        assert_eq!(offered(), Some(WORD));
        keeps(0);
        assert_eq!(offered(), None);
        assert!(!CAPABILITIES.contains(&WORD));
        assert_eq!(older_keeper_capability(&offers_for(None, None)), None);
        std::fs::remove_dir_all(&home).unwrap();
    }

    /// ADR-0175 decision 5 (t-6332): a node with a mesh offers to keep the hub's team statement, team writer or not; one without a mesh
    /// keeps none (it answers a statement with a missing capability). Never in the fixed list.
    #[test]
    fn a_node_with_a_mesh_offers_to_keep_the_hubs_team_statement() {
        use agora_protocol::handshake::TEAM_STATEMENT_V1;
        assert_eq!(team_statement_capability(true), Some(TEAM_STATEMENT_V1));
        assert_eq!(team_statement_capability(false), None);
        assert!(!CAPABILITIES.contains(&TEAM_STATEMENT_V1));
    }

    /// t-3387: with the hub listening on loopback only, one of this machine's own interface addresses on the hub's port is given up
    /// within `LOOPBACK_ATTEMPT`, as a loopback one is (on Windows a refused connection otherwise takes about 2 s). Nothing listens
    /// beyond loopback here, so the test never asks for a firewall rule.
    #[tokio::test]
    async fn an_own_interface_address_is_given_up_as_fast_as_loopback() {
        let Some(ip) = agora_platform::interface_addresses()
            .unwrap_or_default()
            .into_iter()
            .find(|a| a.up && !a.loopback && !a.transient && a.ip.is_ipv4())
            .map(|a| a.ip)
        else {
            return; // A machine with no up IPv4 interface beside loopback: nothing to dial.
        };
        let hub = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = hub.local_addr().unwrap().port();
        assert!(connect_hub_tcp(&format!("127.0.0.1:{port}")).await.is_ok());
        let addr = std::net::SocketAddr::new(ip, port).to_string();
        let started = std::time::Instant::now();
        assert!(connect_hub_tcp(&addr).await.is_err());
        assert!(
            started.elapsed() < agora_protocol::dial::LOOPBACK_ATTEMPT * 3,
            "{:?}",
            started.elapsed()
        );
        // The host name, as a hub record names it: every interface address at once (11 on WHITE), so the whole walk takes about
        // one `LOOPBACK_ATTEMPT`, not one per address. Timed only where the name resolves quickly (no slow resolver in the way).
        let Some(host) = agora_platform::hostname() else {
            return;
        };
        let name = format!("{host}:{port}");
        let resolving = std::time::Instant::now();
        let resolved = tokio::net::lookup_host(name.as_str()).await.is_ok();
        if !resolved || resolving.elapsed() > std::time::Duration::from_millis(200) {
            return;
        }
        let started = std::time::Instant::now();
        let _ = connect_hub_tcp(&name).await;
        assert!(
            started.elapsed() < agora_protocol::dial::LOOPBACK_ATTEMPT * 3,
            "{:?}",
            started.elapsed()
        );
    }

    /// t-4638: a node's URLs that are all on this machine are dialled together, and the one that answers is used at once: a refused
    /// URL before it in the list no longer costs a `LOOPBACK_ATTEMPT` first (on Windows a refused loopback connection takes that long).
    /// Another machine's URL is never counted as this machine's.
    #[tokio::test]
    async fn this_machines_urls_are_dialled_together() {
        let refused = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let closed = refused.local_addr().unwrap().port();
        drop(refused);
        let hub = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let open = hub.local_addr().unwrap().port();
        let urls = vec![
            format!("ws://localhost:{closed}"),
            format!("ws://127.0.0.1:{open}"),
        ];
        assert!(all_on_this_machine(&urls).await);
        assert!(
            !all_on_this_machine(&[urls[1].clone(), "ws://192.0.2.1:7443".into()]).await,
            "an address of another machine (TEST-NET-1) is not this machine's"
        );
        assert!(!all_on_this_machine(&["not a url".into()]).await);
        let link = HubLink {
            shared: None,
            mesh_out: None,
            url: urls[0].clone(),
            ca_pem: String::new(),
            cert_pem: String::new(),
            key_pem: String::new(),
            commands: None,
            grants: None,
            mesh: None,
            devices: None,
            state_dir: None,
            certs: None,
            spawner: None,
            holder_confined: None,
        };
        let started = std::time::Instant::now();
        let (at, _) = dial_first(&link, &urls).await.unwrap();
        assert_eq!(at, 1, "the URL that answers");
        assert!(
            started.elapsed() < agora_protocol::dial::LOOPBACK_ATTEMPT,
            "not after the refused one: {:?}",
            started.elapsed()
        );
        drop(hub);
        assert!(dial_first(&link, &urls).await.is_err());
    }

    /// t-4638, agent-204's review: in a round dialled together, the address that answers first may be a standby on this machine that
    /// refuses. The round then goes on in order (the link's own address first) without that one, so the hub that follows is reached;
    /// once accepted, or when the link's own address refuses, the round ends as it did one address at a time.
    #[tokio::test]
    async fn a_refusal_from_the_first_to_answer_does_not_end_a_round_dialled_together() {
        use std::sync::Mutex;
        let urls: Vec<String> = ["ws://primary", "ws://standby", "ws://other"]
            .map(String::from)
            .into();
        let round = async |won: usize, answers: &[(&str, Result<(), &str>, bool)]| {
            let accepted = AtomicBool::new(false);
            let (dialled, talked) = (Mutex::new(Vec::new()), Mutex::new(Vec::new()));
            let r = dial_round(
                &urls,
                (true, Pace::ONE_BY_ONE),
                &accepted,
                async |u: &[String]| Ok((won, u[won].clone())),
                |url: String| async move { Ok(url) },
                async |url: &str, tcp: String| {
                    dialled.lock().unwrap().push(url.to_string());
                    Ok(tcp)
                },
                async |url: &str, stream: String| {
                    assert_eq!(url, stream);
                    talked.lock().unwrap().push(url.to_string());
                    let (_, r, accept) = answers.iter().find(|a| a.0 == url).unwrap();
                    if *accept {
                        accepted.store(true, Ordering::Release);
                    }
                    r.map_err(|c| LinkError::Refused(c.into()))
                },
            )
            .await;
            let (dialled, talked) = (dialled.into_inner().unwrap(), talked.into_inner().unwrap());
            (r, dialled, talked)
        };
        let primary_ok = ("ws://primary", Ok(()), true);
        let standby_refuses = ("ws://standby", Err("auth.denied"), false);
        // The standby answered first and refused: the primary is still dialled, and the standby is not dialled again.
        let (r, dialled, talked) = round(1, &[primary_ok, standby_refuses]).await;
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(dialled, ["ws://primary"]);
        assert_eq!(talked, ["ws://standby", "ws://primary"]);
        // The link's own address answered first and refused (not as superseded): the round ends, as when it was dialled first.
        let (r, dialled, _) = round(0, &[("ws://primary", Err("auth.denied"), false)]).await;
        assert!(
            matches!(&r, Err(LinkError::Refused(c)) if c == "auth.denied"),
            "{r:?}"
        );
        assert!(dialled.is_empty());
        // A hub behind the epoch this node follows answered first: the others are tried in order, as one at a time.
        let superseded = ErrorCode::HubSuperseded.as_str();
        let (r, dialled, _) = round(
            0,
            &[
                ("ws://primary", Err(superseded), false),
                ("ws://standby", Err(superseded), false),
                ("ws://other", Ok(()), true),
            ],
        )
        .await;
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(dialled, ["ws://standby", "ws://other"]);
        // Accepted, then the link ended: the round ends at once.
        let (r, dialled, _) = round(1, &[("ws://standby", Err("node.gone"), true)]).await;
        assert!(r.is_err());
        assert!(dialled.is_empty());
    }

    /// One round over made-up addresses, in the order given. `connect`: after how many ms the address connects (`true`) or fails; `None`
    /// never does. `answer`: what a hub that connected says when talked to (`Ok` takes the node), or `None` when its certificate is not
    /// the pinned one. Gives the round's result, when each address was dialled, those secured, those talked to, how many connections were
    /// open when one was talked to, and how long the round took.
    #[allow(clippy::type_complexity)]
    async fn paced(
        pace: Pace,
        hubs: &[(Option<(u64, bool)>, Option<Result<(), &str>>)],
    ) -> (
        Result<(), LinkError>,
        Vec<(usize, u128)>,
        Vec<usize>,
        Vec<usize>,
        Duration,
    ) {
        use std::sync::atomic::AtomicUsize;
        use std::sync::Mutex;
        struct Open(Arc<AtomicUsize>);
        impl Drop for Open {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Ordering::SeqCst);
            }
        }
        let urls: Vec<String> = (0..hubs.len()).map(|n| n.to_string()).collect();
        let started = std::time::Instant::now();
        let accepted = AtomicBool::new(false);
        let open = Arc::new(AtomicUsize::new(0));
        let dialled = Arc::new(Mutex::new(Vec::new()));
        let (secured, talked) = (Mutex::new(Vec::new()), Mutex::new(Vec::new()));
        let r = dial_round(
            &urls,
            (false, pace),
            &accepted,
            async |_: &[String]| Err(LinkError::Closed),
            |url: String| {
                let at: usize = url.parse().unwrap();
                let (how, open, dialled) = (hubs[at].0, Arc::clone(&open), Arc::clone(&dialled));
                async move {
                    dialled
                        .lock()
                        .unwrap()
                        .push((at, started.elapsed().as_millis()));
                    let now = open.fetch_add(1, Ordering::SeqCst) + 1;
                    let guard = Open(open);
                    assert!(now <= pace.open, "{now} connections at once");
                    match how {
                        None => std::future::pending().await,
                        Some((ms, connects)) => {
                            tokio::time::sleep(Duration::from_millis(ms)).await;
                            connects
                                .then_some(guard)
                                .ok_or_else(|| LinkError::Transport("refused".into()))
                        }
                    }
                }
            },
            async |url: &str, tcp: Open| {
                let at: usize = url.parse().unwrap();
                secured.lock().unwrap().push(at);
                match hubs[at].1 {
                    Some(answer) => Ok((tcp, answer)),
                    None => Err(LinkError::Transport("UnknownIssuer".into())),
                }
            },
            async |url: &str, (_tcp, answer): (Open, Result<(), &str>)| {
                talked.lock().unwrap().push(url.parse().unwrap());
                assert_eq!(
                    open.load(Ordering::SeqCst),
                    1,
                    "every other connection is closed before a hub is talked to"
                );
                accepted.store(answer.is_ok(), Ordering::Release);
                answer.map_err(|c| LinkError::Refused(c.into()))
            },
        )
        .await;
        let took = started.elapsed();
        let dialled = dialled.lock().unwrap().clone();
        (
            r,
            dialled,
            secured.into_inner().unwrap(),
            talked.into_inner().unwrap(),
            took,
        )
    }

    /// Ten times as fast as the real one.
    const QUICK: Pace = Pace {
        open: 3,
        head_start: Duration::from_millis(100),
        limit: Duration::from_millis(300),
    };
    /// As [`Pace::ONE_BY_ONE`], ten times as fast.
    const QUICK_ONE: Pace = Pace {
        open: 1,
        head_start: Duration::from_millis(2500),
        limit: Duration::from_millis(2500),
    };

    /// t-17817: the hub restarts; its own address refuses, and its record names two addresses this machine cannot reach, one of which
    /// never says so. The round over them ends soon, so the address that works is tried again soon; one by one it took all their time.
    #[tokio::test]
    async fn an_address_that_never_answers_does_not_hold_the_round() {
        let hubs = [
            (Some((0, false)), None),
            (Some((700, false)), None),
            (Some((0, false)), None),
            (None, None),
        ];
        let (r, dialled, _, _, took) = paced(QUICK, &hubs).await;
        assert!(r.is_err());
        assert_eq!(
            dialled.iter().map(|d| d.0).collect::<Vec<_>>(),
            [0, 1, 2, 3]
        );
        assert!(took < Duration::from_millis(1000), "{took:?}");
        let (r, dialled, _, _, took) = paced(QUICK_ONE, &hubs).await;
        assert!(r.is_err());
        assert_eq!(dialled.len(), 4, "each once, as side by side");
        assert!(took >= Duration::from_millis(3200), "{took:?}");
        // The hub is back while an unreachable address before it in the order still waits: it is reached after the head start.
        let back = [(None, None), (Some((0, true)), Some(Ok(())))];
        let (r, _, _, talked, took) = paced(QUICK, &back).await;
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(talked, [1]);
        assert!(took < Duration::from_millis(300), "{took:?}");
    }

    /// t-17817: the order stays. An address that connects within its head start is the only one dialled.
    #[tokio::test]
    async fn the_first_address_is_alone_during_its_head_start() {
        let hubs = [
            (Some((20, true)), Some(Ok(()))),
            (Some((0, true)), Some(Ok(()))),
        ];
        let (r, dialled, _, talked, _) = paced(QUICK, &hubs).await;
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(dialled.len(), 1);
        assert_eq!(talked, [0]);
    }

    /// t-17817: speed never decides which hub it is. One with another CA is not talked to, one behind the hub this node follows is left,
    /// and one that refuses this node does not end the round for a slower address before it in the order.
    #[tokio::test]
    async fn a_wrong_hub_that_answers_fast_does_not_win() {
        let slow = (Some((250, true)), Some(Ok(())));
        let superseded = ErrorCode::HubSuperseded.as_str();
        for (fast, first_talk) in [
            (None, None),
            (Some(Err(superseded)), Some(1)),
            (Some(Err("auth.denied")), Some(1)),
        ] {
            let hubs = [slow, (Some((0, true)), fast)];
            let (r, _, secured, talked, _) = paced(QUICK, &hubs).await;
            assert!(r.is_ok(), "{fast:?}: {r:?}");
            assert_eq!(secured, [1, 0], "{fast:?}");
            assert_eq!(
                talked,
                first_talk.into_iter().chain([0]).collect::<Vec<_>>()
            );
        }
        // Refused by the first address of the order: the round ends, as one by one.
        let refuses = (Some((0, true)), Some(Err("auth.denied")));
        let (r, dialled, _, _, _) = paced(QUICK, &[refuses, slow]).await;
        assert!(matches!(&r, Err(LinkError::Refused(c)) if c == "auth.denied"));
        assert_eq!(dialled.len(), 1);
    }

    /// t-17817, with real TLS: a hub of another CA that connects at once is not talked to, and the right one after it is.
    #[tokio::test]
    async fn over_tls_the_pinned_ca_decides_and_not_who_connects_first() {
        for stored in [false, true] {
            pinned_ca_with_stored_preference(stored).await;
        }
    }

    async fn pinned_ca_with_stored_preference(stored: bool) {
        use crate::hub_notify::tests::{leaf, old_hub, test_ca};
        let (ours, other) = (test_ca("ours"), test_ca("other"));
        let (cert_pem, key_pem) = leaf(&ours, false);
        let (right, right_hub) = old_hub(&ours, None, None);
        let (wrong, wrong_hub) = old_hub(&other, None, None);
        let link = HubLink {
            shared: None,
            mesh_out: None,
            url: right.clone(),
            ca_pem: ours.pem.clone(),
            cert_pem,
            key_pem,
            commands: None,
            grants: None,
            mesh: None,
            devices: None,
            state_dir: None,
            certs: None,
            spawner: None,
            holder_confined: None,
        };
        let secured = std::sync::Mutex::new(Vec::new());
        let talked = std::sync::Mutex::new(Vec::new());
        // Even a persisted preference for the wrong endpoint changes order only.
        let hint_dir = std::env::temp_dir().join(format!("a71-ca-{stored}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&hint_dir);
        agora_platform::ensure_private_dir(&hint_dir).unwrap();
        let hash = "a".repeat(64);
        if stored {
            agora_platform::write_private(
                &hint_dir.join(LAST_DIAL_FILE),
                format!("1\n{hash}\n{wrong}\n").as_bytes(),
            )
            .unwrap();
        }
        let mut preference = last_dial::read(&hint_dir);
        let mut urls = vec![right.clone(), wrong.clone()];
        preference.prefer(QUICK, Some(&hash), &mut urls);
        assert_eq!(&urls[0], if stored { &wrong } else { &right });
        let r = dial_round(
            &urls,
            (false, QUICK),
            &AtomicBool::new(false),
            async |_: &[String]| Err(LinkError::Closed),
            |url: String| {
                let slow = url == right;
                async move {
                    if slow {
                        tokio::time::sleep(Duration::from_millis(200)).await;
                    }
                    connect_hub(&url).await
                }
            },
            async |url: &str, tcp: TcpStream| {
                let r = secure_in_time(&link, url, tcp).await;
                secured.lock().unwrap().push((url.to_string(), r.is_ok()));
                r
            },
            async |url: &str, stream: Dialled| {
                assert!(matches!(stream, Dialled::Tls(_)));
                talked.lock().unwrap().push(url.to_string());
                Ok(())
            },
        )
        .await;
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(
            secured.into_inner().unwrap(),
            [(wrong, false), (right.clone(), true)]
        );
        assert_eq!(talked.into_inner().unwrap(), [right]);
        right_hub.abort();
        wrong_hub.abort();
        let _ = std::fs::remove_dir_all(&hint_dir);
    }

    /// t-17817: addresses that are all on this machine are raced as before, whatever the pace: none is dialled again when the race has a
    /// hub or when nothing answered it.
    #[tokio::test]
    async fn a_round_on_this_machine_is_raced_as_before() {
        let urls: Vec<String> = ["0", "1"].map(String::from).into();
        for answers in [true, false] {
            let dialled = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let talked = std::sync::Mutex::new(Vec::new());
            let r = dial_round(
                &urls,
                (true, QUICK),
                &AtomicBool::new(false),
                async |u: &[String]| {
                    let won = answers.then(|| (1, u[1].clone()));
                    won.ok_or(LinkError::Silent)
                },
                |url: String| {
                    dialled.fetch_add(1, Ordering::SeqCst);
                    async move { Ok(url) }
                },
                async |_: &str, tcp: String| Ok(tcp),
                async |url: &str, _: String| {
                    talked.lock().unwrap().push(url.to_string());
                    Ok(())
                },
            )
            .await;
            assert_eq!(r.is_ok(), answers, "{r:?}");
            assert_eq!(dialled.load(Ordering::SeqCst), 0);
            assert_eq!(talked.lock().unwrap().len(), usize::from(answers));
        }
    }

    /// t-17817: a dial that panics does not keep its place: the round goes on, also one by one.
    #[tokio::test]
    async fn a_dial_that_panics_leaves_the_round_to_the_next() {
        let urls: Vec<String> = ["0", "1"].map(String::from).into();
        let r = dial_round(
            &urls,
            (false, QUICK_ONE),
            &AtomicBool::new(false),
            async |_: &[String]| Err(LinkError::Closed),
            |url: String| async move {
                assert_eq!(url, "1", "made to panic");
                Ok(url)
            },
            async |_: &str, tcp: String| Ok(tcp),
            async |_: &str, _: String| Ok(()),
        )
        .await;
        assert!(r.is_ok(), "{r:?}");
    }

    /// t-17817: a round given up in the middle (the machine woke, the node stops) leaves no connection opening behind it.
    #[tokio::test]
    async fn a_round_given_up_closes_what_it_opened() {
        let held = Arc::new(());
        let urls: Vec<String> = ["0", "1"].map(String::from).into();
        let accepted = AtomicBool::new(false);
        let round = dial_round(
            &urls,
            (false, QUICK),
            &accepted,
            async |_: &[String]| Err(LinkError::Closed),
            |_| {
                let mine = Arc::clone(&held);
                async move {
                    std::future::pending::<()>().await;
                    Ok(mine)
                }
            },
            async |_: &str, tcp: Arc<()>| Ok(tcp),
            async |_: &str, _: Arc<()>| Ok(()),
        );
        let limit = Duration::from_millis(200);
        assert!(tokio::time::timeout(limit, round).await.is_err());
        for _ in 0..100 {
            if Arc::strong_count(&held) == 1 {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("still open: {}", Arc::strong_count(&held) - 1);
    }

    /// t-17817: which pace a round has. After five minutes without the hub it is the one of before, so an absent hub costs no more.
    #[test]
    fn the_pace_of_a_round_follows_the_redial_schedule() {
        let t0 = std::time::Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        let mut r = Redial::default();
        assert_eq!(r.pace(t0), Pace::SIDE_BY_SIDE);
        // One address keeps all its time.
        assert_eq!(r.pace(t0).over(2), Pace::SIDE_BY_SIDE);
        assert_eq!(r.pace(t0).over(1), Pace::ONE_BY_ONE);
        assert_eq!(Pace::ONE_BY_ONE.limit, Duration::from_secs(25));
        let mut seen = Vec::new();
        for n in 0..6 {
            r.next(n == 0, at(n), 0);
            seen.push(r.pace(at(n)).limit.as_secs());
        }
        assert_eq!(seen, [3, 3, 10, 3, 3, 10]);
        assert_eq!(r.pace(at(299)).open, 3);
        assert_eq!(r.pace(at(300)), Pace::ONE_BY_ONE);
        r.next(true, at(400), 0);
        assert_eq!(r.pace(at(400)), Pace::SIDE_BY_SIDE);
    }

    /// t-18252: within the same hub record, the remembered address moves to index 0 and all others keep their order behind it.
    #[test]
    fn last_dial_moves_working_address_first_preserving_order() {
        let mut last = LastDial::default();
        let rec = Some("rec-1".to_string());
        last.finish(true, Some(("wss://c:9".into(), rec.clone())));
        let mut urls: Vec<String> = ["wss://a:9", "wss://b:9", "wss://c:9", "wss://d:9"]
            .map(String::from)
            .into();
        last.prefer(Pace::SIDE_BY_SIDE, rec.as_deref(), &mut urls);
        assert_eq!(
            urls,
            vec!["wss://c:9", "wss://a:9", "wss://b:9", "wss://d:9"]
        );
        // Already first: unchanged.
        last.prefer(Pace::SIDE_BY_SIDE, rec.as_deref(), &mut urls);
        assert_eq!(
            urls,
            vec!["wss://c:9", "wss://a:9", "wss://b:9", "wss://d:9"]
        );
    }

    /// t-18252: a changed hub record or a URL no longer in the record forgets the remembered address and leaves the order as given.
    #[test]
    fn last_dial_forgets_on_changed_record_or_removed_address() {
        let mut last = LastDial::default();
        last.finish(true, Some(("wss://c:9".into(), Some("rec-1".into()))));
        let mut urls: Vec<String> = ["wss://a:9", "wss://b:9", "wss://c:9"]
            .map(String::from)
            .into();
        last.prefer(Pace::SIDE_BY_SIDE, Some("rec-2"), &mut urls);
        assert_eq!(urls, vec!["wss://a:9", "wss://b:9", "wss://c:9"]);
        assert_eq!(last, LastDial::default(), "changed record forgets it");

        last.finish(true, Some(("wss://gone:9".into(), Some("rec-2".into()))));
        let mut urls: Vec<String> = ["wss://a:9", "wss://b:9"].map(String::from).into();
        last.prefer(Pace::SIDE_BY_SIDE, Some("rec-2"), &mut urls);
        assert_eq!(urls, vec!["wss://a:9", "wss://b:9"]);
        assert_eq!(last, LastDial::default(), "removed address forgets it");
    }

    /// t-18252 (agent-69 MUST 1): if a run ends with an address answered (`connected` is `Some`) but not accepted, the memory is
    /// cleared so the next round tries the link's own address first instead of ending on the remembered one again. If no address
    /// answered (`connected` is `None`), the memory stays for fast retries against a restarting hub.
    #[test]
    fn last_dial_clears_when_an_answered_run_is_not_accepted() {
        let mut last = LastDial::default();
        let rec = Some("rec-1".to_string());
        last.finish(true, Some(("wss://second:9".into(), rec.clone())));
        // No address answered (restarting hub): keep memory.
        last.finish(false, None);
        let mut urls: Vec<String> = ["wss://first:9", "wss://second:9"].map(String::from).into();
        last.prefer(Pace::SIDE_BY_SIDE, rec.as_deref(), &mut urls);
        assert_eq!(urls[0], "wss://second:9");

        // An address answered and refused before ResumeOk: clear memory.
        last.finish(false, Some(("wss://second:9".into(), rec.clone())));
        assert_eq!(last, LastDial::default());
        let mut urls: Vec<String> = ["wss://first:9", "wss://second:9"].map(String::from).into();
        last.prefer(Pace::SIDE_BY_SIDE, rec.as_deref(), &mut urls);
        assert_eq!(urls, vec!["wss://first:9", "wss://second:9"]);
    }

    /// t-18252 (agent-69 MUST 2): slow `ONE_BY_ONE` rounds keep the original order (no 25 s wait on a stale LAN address), while
    /// preserving the memory for a later fast round if the record has not changed. A changed record still clears it.
    #[test]
    fn last_dial_is_not_preferred_in_one_by_one_rounds() {
        let mut last = LastDial::default();
        let rec = Some("rec-1".to_string());
        last.finish(true, Some(("wss://second:9".into(), rec.clone())));

        let mut urls: Vec<String> = ["wss://first:9", "wss://second:9"].map(String::from).into();
        last.prefer(Pace::ONE_BY_ONE, rec.as_deref(), &mut urls);
        assert_eq!(
            urls,
            vec!["wss://first:9", "wss://second:9"],
            "ONE_BY_ONE keeps the original order"
        );
        assert_ne!(
            last,
            LastDial::default(),
            "memory is kept for later fast rounds"
        );
        // Fast round still prefers it.
        last.prefer(Pace::SIDE_BY_SIDE, rec.as_deref(), &mut urls);
        assert_eq!(urls, vec!["wss://second:9", "wss://first:9"]);

        // Changed record clears even in ONE_BY_ONE.
        let mut urls: Vec<String> = ["wss://first:9", "wss://second:9"].map(String::from).into();
        last.prefer(Pace::ONE_BY_ONE, Some("rec-2"), &mut urls);
        assert_eq!(last, LastDial::default());
        assert_eq!(urls, vec!["wss://first:9", "wss://second:9"]);
    }

    /// t-18252 (agent-305): when the remembered address hangs (not refused) on a new network, the working address second in line still
    /// connects after one head start, as early as an unremembered dead address ahead of it today.
    #[tokio::test]
    async fn a_remembered_address_that_hangs_still_lets_the_second_connect_as_early_as_today() {
        let mut last = LastDial::default();
        let rec = Some("rec-1".to_string());
        last.finish(true, Some(("wss://hang:9".into(), rec.clone())));
        let mut urls: Vec<String> = ["wss://work:9", "wss://hang:9", "wss://other:9"]
            .map(String::from)
            .into();
        last.prefer(Pace::SIDE_BY_SIDE, rec.as_deref(), &mut urls);
        assert_eq!(urls[0], "wss://hang:9");
        assert_eq!(urls[1], "wss://work:9");

        let start = tokio::time::Instant::now();
        let winner = Arc::new(std::sync::Mutex::new(None));
        let winner_talk = Arc::clone(&winner);
        let r = dial_round(
            &urls,
            (false, QUICK),
            &AtomicBool::new(false),
            async |_: &[String]| Err(LinkError::Closed),
            |url: String| async move {
                if url == "wss://hang:9" {
                    std::future::pending::<()>().await;
                }
                Ok(url)
            },
            async |_: &str, tcp: String| Ok(tcp),
            async move |url: &str, _: String| {
                *winner_talk.lock().unwrap() = Some(url.to_string());
                Ok(())
            },
        )
        .await;
        let elapsed = start.elapsed();
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(winner.lock().unwrap().as_deref(), Some("wss://work:9"));
        // `QUICK` has `head_start = 50 ms` and `limit = 200 ms`: second connects well before `limit`.
        assert!(
            elapsed < QUICK.limit,
            "working second address waited too long behind hanging remembered one: {elapsed:?}"
        );
    }

    /// t-19500: the notice to an old hub rests a whole minute in one sleep; the stop ends it with the link and waits for none of it.
    #[test]
    fn the_stop_ends_what_runs_beside_the_link_at_once() {
        struct Certs;
        impl CertSource for Certs {
            fn current(&self) -> Option<(String, String)> {
                None
            }
            fn welcomed(&self, _: &[String]) {}
            fn accepted(&self, _: &str) {}
        }
        let dir = std::env::temp_dir().join(format!("agora-uplink-beside-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let certs: Arc<dyn CertSource> = Arc::new(Certs);
        let held = Arc::downgrade(&certs);
        let link = HubLink {
            shared: None,
            mesh_out: None,
            url: "ws://127.0.0.1:9".into(),
            ca_pem: String::new(),
            cert_pem: String::new(),
            key_pem: String::new(),
            commands: None,
            grants: None,
            mesh: None,
            devices: None,
            state_dir: None,
            certs: Some(certs),
            spawner: None,
            holder_confined: None,
        };
        let sink = Arc::new(EventSink::open(&dir.join("events"), "n1").unwrap());
        let handle = spawn(sink, link).unwrap();
        std::thread::sleep(Duration::from_millis(500));
        assert!(held.upgrade().is_some(), "it runs");
        let from = std::time::Instant::now();
        drop(handle);
        assert!(
            from.elapsed() < Duration::from_secs(10),
            "{:?}",
            from.elapsed()
        );
        assert!(
            held.upgrade().is_none(),
            "nothing that held the link is left"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// t-18252 (agent-69): end-to-end through `run_once_noting_with_together` with a real TLS hub and a kept `HubRecord`. The hub
    /// accepts the node on the second address; on the next fast reconnect, the second address is dialled first and accepted before the
    /// first address gets any connection.
    #[tokio::test]
    async fn a_reconnect_tries_the_second_record_address_first_before_the_first() {
        reconnect_with_last_dial(false, false).await;
    }

    #[tokio::test]
    async fn a_fresh_process_hint_dials_the_last_record_address_first_over_tls() {
        reconnect_with_last_dial(true, false).await;
    }

    #[tokio::test]
    async fn spawn_loads_the_hint_before_its_first_dial() {
        reconnect_with_last_dial(true, true).await;
    }

    async fn reconnect_with_last_dial(fresh: bool, spawned: bool) {
        use crate::hub_notify::tests::{leaf, test_ca};
        use rustls::pki_types::{pem::PemObject, CertificateDer, PrivateKeyDer};

        let dir = std::env::temp_dir().join(format!(
            "agora-last-dial-{fresh}-{spawned}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let ca = test_ca("hub");
        let (server_cert, server_key) = leaf(&ca, true);
        let (client_cert, client_key) = leaf(&ca, false);
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let mut roots = rustls::RootCertStore::empty();
        roots
            .add(
                CertificateDer::pem_slice_iter(ca.pem.as_bytes())
                    .next()
                    .unwrap()
                    .unwrap(),
            )
            .unwrap();
        let verifier = rustls::server::WebPkiClientVerifier::builder_with_provider(
            Arc::new(roots),
            Arc::clone(&provider),
        )
        .build()
        .unwrap();
        let tls_cfg = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_client_cert_verifier(verifier)
            .with_single_cert(
                CertificateDer::pem_slice_iter(server_cert.as_bytes())
                    .collect::<Result<_, _>>()
                    .unwrap(),
                PrivateKeyDer::from_pem_slice(server_key.as_bytes()).unwrap(),
            )
            .unwrap();
        let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(tls_cfg));

        let first = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let first_port = first.local_addr().unwrap().port();
        let first_hits = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let first_hits_task = Arc::clone(&first_hits);
        let first_task = tokio::spawn(async move {
            while let Ok((tcp, _)) = first.accept().await {
                first_hits_task.fetch_add(1, Ordering::SeqCst);
                drop(tcp);
            }
        });

        let second = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let second_port = second.local_addr().unwrap().port();
        let accepted = Arc::new(AtomicBool::new(false));
        let accepted_srv = Arc::clone(&accepted);
        let finish_spawn = Arc::new(AtomicBool::new(false));
        let finish_server = Arc::clone(&finish_spawn);
        let second_task = tokio::spawn(async move {
            for round in 0..2 {
                let (tcp, _) = second.accept().await.unwrap();
                let tls = acceptor.accept(tcp).await.unwrap();
                let mut c = ws::accept(tls).await.unwrap();
                let hello = c.recv().await.unwrap().unwrap();
                assert_eq!(hello.kind, kinds::HELLO);
                let welcome = Welcome {
                    chosen_generation: 1,
                    ..Default::default()
                };
                c.send(&frame(
                    STREAM_CONTROL,
                    kinds::WELCOME,
                    welcome.encode_to_vec(),
                ))
                .await
                .unwrap();
                let resume = c.recv().await.unwrap().unwrap();
                assert_eq!(resume.kind, kinds::RESUME);
                c.send(&frame(
                    STREAM_CONTROL,
                    kinds::RESUME_OK,
                    ResumeOk { from_seq: 1 }.encode_to_vec(),
                ))
                .await
                .unwrap();
                // Wait until the client has observed ResumeOk before closing the socket.
                if spawned && round == 1 {
                    while !finish_server.load(Ordering::Acquire) {
                        tokio::time::sleep(Duration::from_millis(5)).await;
                    }
                } else {
                    while !accepted_srv.load(Ordering::Acquire) {
                        tokio::time::sleep(Duration::from_millis(5)).await;
                    }
                }
                drop(c);
            }
        });

        // Epoch 1 keeps the link's own address (`first`) ahead of the record's address (`second`).
        let mut record = agora_protocol::v1::HubRecord {
            group_id: "0123456789abcdef0123456789abcdef".into(),
            epoch: 1,
            serial: 1,
            hub_name: "hub".into(),
            addresses: vec![format!("localhost:{second_port}")],
            ..Default::default()
        };
        if spawned {
            // An unspecified address is not an interface address: it selects the
            // paced remote branch without any dial outside these local listeners.
            record.addresses.insert(0, format!("0.0.0.0:{first_port}"));
        }
        agora_platform::write_private_durable(
            &dir.join(crate::hub_record::FILE),
            &record.encode_to_vec(),
        )
        .unwrap();

        let link = HubLink {
            shared: None,
            mesh_out: None,
            url: format!("wss://localhost:{first_port}"),
            ca_pem: ca.pem.clone(),
            cert_pem: client_cert,
            key_pem: client_key,
            commands: None,
            grants: None,
            mesh: None,
            devices: None,
            state_dir: Some(dir.clone()),
            certs: None,
            spawner: None,
            holder_confined: None,
        };
        let sink = Arc::new(EventSink::open(&dir.join("events"), "n1").unwrap());
        let mut last_dial = LastDial::default();

        // Round 1: `first` is tried first and drops TCP, so `second` answers and accepts.
        accepted.store(false, Ordering::Release);
        let connected = std::sync::Mutex::new(None);
        let r1 = run_once_noting_with_together(
            &link,
            &sink,
            &AtomicBool::new(false),
            &accepted,
            PolicyOffers::default(),
            Some(&connected),
            Some(&mut last_dial),
            Pace::SIDE_BY_SIDE,
            Some(false),
        )
        .await;
        assert!(
            accepted.load(Ordering::Acquire),
            "round 1 must be accepted (got {r1:?})"
        );
        assert!(
            first_hits.load(Ordering::SeqCst) >= 1,
            "round 1 must try the first address first"
        );
        last_dial.finish(true, connected.lock().unwrap().take());

        if fresh {
            let saved = last_dial::Saver::default();
            saved.note(&dir, last_dial.clone());
            tokio::time::timeout(Duration::from_secs(5), async {
                while last_dial::read(&dir) != last_dial {
                    tokio::task::yield_now().await;
                }
            })
            .await
            .unwrap();
            // This value has no memory of round 1: the record-bound hint is its
            // only source for round 2's preference. TLS and Resume still run.
            last_dial = last_dial::read(&dir);
        }

        // Round 2: `second` is now remembered, so it connects and is accepted before `first` gets any hit.
        first_hits.store(0, Ordering::SeqCst);
        if spawned {
            let urls = crate::hub_record::dial_urls(&link.url, link.state_dir.as_deref());
            assert!(
                !all_on_this_machine(&urls).await,
                "fixture must select paced dials"
            );
            let uplink = crate::uplink_client::spawn(Arc::clone(&sink), link.clone()).unwrap();
            let connected_in_time = tokio::time::timeout(Duration::from_secs(20), async {
                while sink.hub_link() != crate::daemon::HubLinkState::Up {
                    tokio::task::yield_now().await;
                }
            })
            .await;
            let hits = first_hits.load(Ordering::SeqCst);
            finish_spawn.store(true, Ordering::Release);
            tokio::task::spawn_blocking(move || uplink.end(Duration::from_secs(5)))
                .await
                .unwrap();
            first_task.abort();
            second_task.abort();
            drop(sink);
            let _ = std::fs::remove_dir_all(&dir);
            connected_in_time.unwrap();
            assert_eq!(
                hits, 0,
                "spawn must load the hint before its first dial, not after a reconnect"
            );
            return;
        }
        accepted.store(false, Ordering::Release);
        let connected = std::sync::Mutex::new(None);
        let r2 = run_once_noting_with_together(
            &link,
            &sink,
            &AtomicBool::new(false),
            &accepted,
            PolicyOffers::default(),
            Some(&connected),
            Some(&mut last_dial),
            Pace::SIDE_BY_SIDE,
            Some(false),
        )
        .await;
        assert!(
            accepted.load(Ordering::Acquire),
            "round 2 must be accepted (got {r2:?})"
        );
        assert_eq!(
            first_hits.load(Ordering::SeqCst),
            0,
            "round 2 must connect to the remembered second address before trying the first"
        );

        first_task.abort();
        second_task.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// t-12911: one address after the other, the round's error is the most telling one in either order; alike, the later.
    #[tokio::test]
    async fn a_round_ends_with_its_most_telling_error_in_either_order() {
        let closed = || LinkError::Transport("Connection refused (os error 111)".into());
        let away = || LinkError::Transport("No route to host (os error 113)".into());
        let untrusted = || LinkError::Transport("invalid peer certificate: UnknownIssuer".into());
        let machine = || LinkError::Transport("received fatal alert: UnknownCA".into());
        let old = || LinkError::Refused(ErrorCode::HubSuperseded.as_str().into());
        type Make<'a> = &'a dyn Fn() -> LinkError;
        let round = async |errors: [Make; 2]| {
            let urls = ["0".to_string(), "1".to_string()];
            let r = dial_round(
                &urls,
                (false, Pace::ONE_BY_ONE),
                &AtomicBool::new(false),
                async |_: &[String]| Err::<(usize, ()), _>(LinkError::Closed),
                |url: String| async move { Ok(url) },
                async |url: &str, _: String| Err::<(), _>(errors[url.parse::<usize>().unwrap()]()),
                async |_: &str, ()| Ok(()),
            )
            .await;
            r.unwrap_err().link_state()
        };
        let pairs: [(Make, Make); 5] = [
            (&untrusted, &closed),
            (&machine, &closed),
            (&machine, &untrusted),
            (&old, &closed),
            (&machine, &old),
        ];
        for (more, less) in pairs {
            let want = more().link_state();
            assert_eq!(round([more, less]).await, want);
            assert_eq!(round([less, more]).await, want);
        }
        assert_eq!(round([&closed, &away]).await, away().link_state());
        assert_eq!(round([&away, &closed]).await, closed().link_state());
    }

    /// F517906: with a kept hub record that cannot be read, a hub behind the one this node follows could not be told: none is dialled, and
    /// `agora status` gets its own code.
    #[cfg(unix)]
    #[tokio::test]
    async fn no_hub_is_dialled_while_the_kept_record_cannot_be_read() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("agora-link-sealed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(crate::hub_record::FILE);
        agora_platform::write_private_durable(&file, b"").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
        let hub = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let link = HubLink {
            shared: None,
            mesh_out: None,
            url: format!("ws://{}", hub.local_addr().unwrap()),
            ca_pem: String::new(),
            cert_pem: String::new(),
            key_pem: String::new(),
            commands: None,
            grants: None,
            mesh: None,
            devices: Some(Arc::new(crate::device_trust::DeviceTrust::new(
                "n1",
                &dir.join(crate::approvals::TRUSTED_DEVICES_FILE),
            ))),
            state_dir: Some(dir.clone()),
            certs: None,
            spawner: None,
            holder_confined: None,
        };
        let sink = Arc::new(EventSink::open(&dir.join("events"), "n1").unwrap());
        let stop = AtomicBool::new(false);
        let r = tokio::select! {
            r = run_once(&link, &sink, &stop) => r,
            _ = hub.accept() => panic!("dialled"),
        };
        let crate::link_state::LinkState::Down { code, .. } = r.unwrap_err().link_state() else {
            panic!("down expected")
        };
        assert_eq!(code, "link.record_unreadable");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// t-12911: two addresses, one where the hub refuses this machine's certificate and one where nothing listens: the state says the
    /// refusal, whichever address is dialled first.
    #[tokio::test]
    async fn a_refused_certificate_is_said_and_not_the_closed_address_beside_it() {
        use crate::hub_notify::tests::{leaf, old_hub, test_ca};
        let base = std::env::temp_dir().join(format!("agora-link-reason-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        for hub_first in [false, true] {
            let dir = base.join(hub_first.to_string());
            std::fs::create_dir_all(&dir).unwrap();
            let (ca, other) = (test_ca("hub"), test_ca("other"));
            let (cert_pem, key_pem) = leaf(&other, false);
            let (hub, _task) = old_hub(&ca, None, None);
            // Held without listening, so nothing else takes the port meanwhile.
            let held = tokio::net::TcpSocket::new_v4().unwrap();
            held.bind("127.0.0.1:0".parse().unwrap()).unwrap();
            let closed = format!("wss://localhost:{}", held.local_addr().unwrap().port());
            let (first, second) = if hub_first {
                (&hub, &closed)
            } else {
                (&closed, &hub)
            };
            // After a takeover the kept record's address goes before the link's own.
            let record = agora_protocol::v1::HubRecord {
                group_id: "0123456789abcdef0123456789abcdef".into(),
                epoch: 2,
                serial: 1,
                hub_name: "mac".into(),
                addresses: vec![first.trim_start_matches("wss://").into()],
                ..Default::default()
            };
            agora_platform::write_private_durable(
                &dir.join(crate::hub_record::FILE),
                &record.encode_to_vec(),
            )
            .unwrap();
            assert_eq!(
                crate::hub_record::dial_urls(second, Some(&dir)),
                [first.clone(), second.clone()]
            );
            let link = HubLink {
                shared: None,
                mesh_out: None,
                url: second.clone(),
                ca_pem: ca.pem.clone(),
                cert_pem,
                key_pem,
                commands: None,
                grants: None,
                mesh: None,
                devices: None,
                state_dir: Some(dir.clone()),
                certs: None,
                spawner: None,
                holder_confined: None,
            };
            let sink = Arc::new(EventSink::open(&dir.join("events"), "n1").unwrap());
            let e = run_once(&link, &sink, &AtomicBool::new(false))
                .await
                .unwrap_err();
            let crate::link_state::LinkState::Down { code, param } = e.link_state() else {
                panic!("down expected")
            };
            assert_eq!(
                code, "link.machine_certificate",
                "hub first {hub_first}: {param}"
            );
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    /// ADR-0039 Amendment D: a legacy `BoardJoin` is answered only once the hub acknowledged this run's latest `NodeOnline`, and not
    /// at all when the link closed first.
    #[tokio::test]
    async fn a_legacy_join_waits_until_the_hub_holds_this_runs_start() {
        let dir = std::env::temp_dir().join(format!("agora-join-start-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sink = Arc::new(EventSink::open(&dir, "n1").unwrap());
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<CommandResponse>();
        assert!(start_held_by_hub(&sink, &tx).await, "no start recorded");

        sink.node_online("n1");
        sink.node_resources("n1", 0, 0, 0);
        sink.node_online("n1");
        let start = sink.last_online();
        assert!(start > 1);
        let waiting = tokio::spawn({
            let (sink, tx) = (Arc::clone(&sink), tx.clone());
            async move { start_held_by_hub(&sink, &tx).await }
        });
        tokio::time::sleep(START_HELD_POLL * 3).await;
        assert!(!waiting.is_finished());
        sink.ack(start - 1);
        tokio::time::sleep(START_HELD_POLL * 3).await;
        assert!(!waiting.is_finished(), "an earlier start does not count");
        sink.ack(start);
        assert!(tokio::time::timeout(Duration::from_secs(5), waiting)
            .await
            .unwrap()
            .unwrap());

        sink.node_online("n1");
        let closing = tokio::spawn({
            let (sink, tx) = (Arc::clone(&sink), tx.clone());
            async move { start_held_by_hub(&sink, &tx).await }
        });
        drop(rx);
        assert!(!tokio::time::timeout(Duration::from_secs(5), closing)
            .await
            .unwrap()
            .unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0191 (t-11005): a writer's end of a check on a link that did not agree `flow.check_end.v1` is refused at the link, so it
    /// never reaches the mesh's `end_run`; once agreed, and for every other request, the guard lets it through.
    #[test]
    fn a_check_end_on_a_link_that_did_not_agree_it_is_refused_at_the_link() {
        use agora_protocol::handshake::{FLOW_CHECK_END_V1, FLOW_SHARED_V1};
        let end = CommandRequest {
            request_id: "r-9".into(),
            command: Some(command_request::Command::FlowCheckEnd(
                agora_protocol::v1::FlowCheckEnd {
                    project_id: "p".into(),
                    flow_sha256: vec![1; 32],
                    run_id: vec![7; 16],
                },
            )),
            ..Default::default()
        };
        let Some(CommandResponse {
            request_id,
            result: Some(command_response::Result::Err(info)),
        }) = command_not_agreed(&end, &[FLOW_SHARED_V1.to_string()])
        else {
            panic!("expected a refusal");
        };
        assert_eq!(request_id, "r-9");
        assert_eq!(info.code, "protocol.capability_missing");
        assert_eq!(
            info.params["capability"].value,
            Some(agora_protocol::v1::param_value::Value::Str(
                FLOW_CHECK_END_V1.into()
            ))
        );
        assert!(command_not_agreed(
            &end,
            &[FLOW_SHARED_V1.to_string(), FLOW_CHECK_END_V1.to_string()]
        )
        .is_none());
        let other = CommandRequest {
            command: Some(command_request::Command::FlowCheckRun(Default::default())),
            ..Default::default()
        };
        assert!(command_not_agreed(&other, &[]).is_none());
    }

    #[test]
    fn a_one_card_flow_stop_requires_flow_stop_task_v1() {
        use crate::daemon::FlowPolicy::{Give, GiveAndCheck, Off};
        use agora_protocol::handshake::{FLOW_SHARED_V1, FLOW_STOP_TASK_V1};
        assert_eq!(flow_stop_task_capability(true, Off), None);
        assert_eq!(
            flow_stop_task_capability(true, Give),
            Some(FLOW_STOP_TASK_V1)
        );
        assert_eq!(
            flow_stop_task_capability(true, GiveAndCheck),
            Some(FLOW_STOP_TASK_V1)
        );
        assert_eq!(flow_stop_task_capability(false, Give), None);

        let one_card = CommandRequest {
            request_id: "r-stop-1".into(),
            command: Some(command_request::Command::FlowStop(
                agora_protocol::v1::FlowStop {
                    project_id: "p".into(),
                    flow_sha256: vec![2; 32],
                    task_id: "t-1".into(),
                },
            )),
            ..Default::default()
        };
        assert!(command_not_agreed(&one_card, &[FLOW_SHARED_V1.to_string()]).is_some());
        assert!(command_not_agreed(
            &one_card,
            &[FLOW_SHARED_V1.to_string(), FLOW_STOP_TASK_V1.to_string()]
        )
        .is_none());

        let whole = CommandRequest {
            request_id: "r-stop-all".into(),
            command: Some(command_request::Command::FlowStop(
                agora_protocol::v1::FlowStop {
                    project_id: "p".into(),
                    flow_sha256: vec![2; 32],
                    task_id: String::new(),
                },
            )),
            ..Default::default()
        };
        assert!(command_not_agreed(&whole, &[FLOW_SHARED_V1.to_string()]).is_none());
    }

    #[test]
    fn existing_job_commands_still_refused_without_job_v1() {
        let other = CommandRequest {
            command: Some(command_request::Command::FlowCheckRun(Default::default())),
            ..Default::default()
        };
        assert!(command_not_agreed(&other, &[]).is_none());
        for cmd in [
            command_request::Command::JobCancel(agora_protocol::v1::JobCancel::default()),
            command_request::Command::JobTailRead(agora_protocol::v1::JobTailRead::default()),
        ] {
            let req = CommandRequest {
                command: Some(cmd),
                ..Default::default()
            };
            assert!(command_not_agreed(&req, &[]).is_some());
            assert!(
                command_not_agreed(&req, &[agora_protocol::handshake::JOB_V1.to_string()])
                    .is_none()
            );
        }
    }

    #[test]
    fn a_hub_handoff_delivery_is_refused_until_the_node_keeps_an_inbox() {
        let answer = handoff_not_taken("r-1");
        assert_eq!(answer.request_id, "r-1");
        let Some(command_response::Result::Err(info)) = answer.result else {
            panic!("expected a refusal");
        };
        assert_eq!(info.code, "protocol.capability_missing");
        assert_eq!(
            info.params["capability"].value,
            Some(agora_protocol::v1::param_value::Value::Str(
                agora_protocol::handshake::TASK_HANDOFF_V1.into()
            ))
        );
    }

    /// t-966, RFC 6874: a scoped IPv6 hub is written `[v6%25zone]` in a URL. The TLS name is the bare address (a certificate names no
    /// zone); the address to dial carries the zone as the system reads it (`%zone`), never the `%25` (which std would read as zone 25…).
    #[test]
    fn a_scoped_ipv6_url_dials_its_zone_and_names_the_bare_address() {
        assert_eq!(
            split_url("wss://[fe80::1%252]:7443/x").unwrap(),
            (true, "fe80::1".into(), "[fe80::1%2]:7443".into())
        );
        assert_eq!(
            split_url("wss://[fe80::1%253]").unwrap(),
            (true, "fe80::1".into(), "[fe80::1%3]:443".into())
        );
        // An interface by name is refused here as no host: the system would not resolve `[fe80::1%eth0]:443`.
        assert!("[fe80::1%eth0]:443"
            .parse::<std::net::SocketAddr>()
            .is_err());
        assert!(split_url("wss://[fe80::1%25eth0]:7443").is_err());
        let (_, host, _) = split_url("wss://[fe80::1%252]:7443").unwrap();
        assert!(matches!(
            ServerName::try_from(host),
            Ok(ServerName::IpAddress(_))
        ));
        // The round trip of a scoped listener: its URL dials the very same socket address, zone included.
        let listener: std::net::SocketAddr =
            std::net::SocketAddrV6::new("fe80::1".parse().unwrap(), 7443, 0, 2).into();
        let url = format!(
            "wss://{}",
            agora_protocol::dial::url_authority(&listener.to_string())
        );
        assert_eq!(url, "wss://[fe80::1%252]:7443");
        let (_, _, dial) = split_url(&url).unwrap();
        assert_eq!(dial.parse::<std::net::SocketAddr>().unwrap(), listener);
        for bad in [
            // The raw delimiter, an empty zone, a zone with characters RFC 6874 does not allow unencoded.
            "wss://[fe80::1%2]:7443",
            "wss://[fe80::1%25]:7443",
            "wss://[fe80::1%25e/0]:7443",
            "wss://[fe80::1%25e%300]:7443",
            "wss://[fe80::1%25e:0]:7443",
            // A zone outside brackets, or on an IPv4 address or a name.
            "wss://127.0.0.1%252:7443",
            "wss://hub%252:7443",
            "wss://hub%25:7443",
        ] {
            assert!(split_url(bad).is_err(), "{bad}");
        }
    }

    /// t-966 point 4: the WebSocket upgrade (`ws::connect`, which the node gives the link's URL after dialling) takes the scoped URL
    /// as it is.
    #[tokio::test]
    async fn the_websocket_upgrade_takes_a_scoped_url() {
        use tokio::net::{TcpListener, TcpStream};
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (s, _) = l.accept().await.unwrap();
            ws::accept(s).await.is_ok()
        });
        let c = TcpStream::connect(addr).await.unwrap();
        assert!(ws::connect(c, "ws://[fe80::1%252]:7443/").await.is_ok());
        assert!(server.await.unwrap());
    }

    #[test]
    fn urls_split_into_scheme_host_and_address() {
        assert_eq!(
            split_url("wss://hub.example:7443/x").unwrap(),
            (true, "hub.example".into(), "hub.example:7443".into())
        );
        assert_eq!(
            split_url("ws://127.0.0.1:9").unwrap(),
            (false, "127.0.0.1".into(), "127.0.0.1:9".into())
        );
        assert_eq!(
            split_url("wss://hub").unwrap(),
            (true, "hub".into(), "hub:443".into())
        );
        assert!(split_url("http://x").is_err());
        assert!(split_url("wss://").is_err());
        // F970: an IPv6 hub (`agora join [v6]` stores `wss://[v6]:port`): the host is the address the hub's certificate names,
        // without brackets; the address to dial keeps them.
        assert_eq!(
            split_url("wss://[::1]:7443/x").unwrap(),
            (true, "::1".into(), "[::1]:7443".into())
        );
        assert_eq!(
            split_url("wss://[fd00::5]").unwrap(),
            (true, "fd00::5".into(), "[fd00::5]:443".into())
        );
        let (_, host, _) = split_url("wss://[::1]:7443").unwrap();
        assert!(matches!(
            ServerName::try_from(host),
            Ok(ServerName::IpAddress(_))
        ));
        assert_eq!(
            split_url("wss://[::1]:7443?x=1").unwrap(),
            (true, "::1".into(), "[::1]:7443".into())
        );
        assert_eq!(
            split_url("wss://[::1]?x=1").unwrap(),
            (true, "::1".into(), "[::1]:443".into())
        );
        for bad in [
            "wss://[::1",
            "wss://[::1]x:7443",
            "wss://[]:7443",
            "wss://[]",
        ] {
            assert!(split_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn f424_a_hub_url_refuses_a_malformed_authority() {
        assert_eq!(
            split_url("wss://hub.example:7443/x").unwrap(),
            (true, "hub.example".into(), "hub.example:7443".into())
        );
        println!("CONTROL OK");

        let actual = split_url("wss://hub.example:not-a-port/x");
        println!("EXPECTED: Err(..)");
        println!("ACTUAL: {actual:?}");
        if actual.is_err() {
            println!("PROBLEM NOT REPRODUCED");
        } else {
            println!("PROBLEM CONFIRMED");
        }
        assert!(actual.is_err());
    }

    #[test]
    fn verifies_f424_hub_url_authority_boundaries() {
        for valid in [
            "wss://hub.example",
            "wss://hub.example:1/x",
            "wss://hub.example:65535/x",
            "wss://[2001:db8::1]:7443/x",
        ] {
            assert!(split_url(valid).is_ok(), "{valid}");
        }
        for invalid in [
            "wss://hub.example:0/x",
            "wss://hub.example:65536/x",
            "wss://hub.example:not-a-port/x",
            "wss://[hub.example]:7443/x",
            "wss://[127.0.0.1]:7443/x",
            "wss://2001:db8::1/x",
        ] {
            assert!(split_url(invalid).is_err(), "{invalid}");
        }
        println!("FIX VERIFIED");
    }

    /// ADR-0086 step 3: a node that follows epoch 2 sends its record in its `Hello` and refuses a hub that answers with a lower epoch
    /// (the old hub), whatever certificate it had; a node on epoch 1 still talks to a hub without a record (one restored from an older
    /// backup), so a restore does not strand every machine.
    #[test]
    fn a_node_that_followed_a_takeover_refuses_a_hub_behind_it() {
        use agora_protocol::v1::HubRecord;
        let run = |name: &str, kept_epoch: u64, hub_epoch: u64| {
            let dir =
                std::env::temp_dir().join(format!("agora-floor-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let sink = Arc::new(EventSink::open(&dir, "n1").unwrap());
            let kept = HubRecord {
                group_id: "0123456789abcdef0123456789abcdef".into(),
                epoch: kept_epoch,
                serial: 1,
                ..Default::default()
            };
            agora_platform::write_private_durable(
                &dir.join(crate::hub_record::FILE),
                &kept.encode_to_vec(),
            )
            .unwrap();
            let devices = Arc::new(crate::device_trust::DeviceTrust::new(
                "n1",
                &dir.join(crate::approvals::TRUSTED_DEVICES_FILE),
            ));
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            let r = rt.block_on(async {
                let (node_io, hub_io) = tokio::io::duplex(64 * 1024);
                let hub = tokio::spawn(async move {
                    let mut c = ws::accept(hub_io).await.unwrap();
                    let hello = c.recv().await.unwrap().unwrap();
                    let hello =
                        agora_protocol::v1::Hello::decode(hello.payload.as_slice()).unwrap();
                    let welcome = Welcome {
                        chosen_generation: 1,
                        hub_epoch,
                        ..Default::default()
                    };
                    let w = frame(STREAM_CONTROL, kinds::WELCOME, welcome.encode_to_vec());
                    c.send(&w).await.unwrap();
                    // A node that goes on asks to resume; the fake hub then closes.
                    let next = c.recv().await.ok().flatten().map(|f| f.kind);
                    (hello, next)
                });
                let conn = ws::connect(node_io, "ws://hub/").await.unwrap();
                let stop = AtomicBool::new(false);
                let none = AtomicBool::new(false);
                let place = crate::hub_record::Place {
                    dir: dir.clone(),
                    ca_pem: String::new(),
                    pin: None,
                };
                let talk = converse(
                    conn,
                    &sink,
                    &stop,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    FAST,
                    Some(devices),
                    &none,
                    None,
                    false,
                    Some(place),
                    None,
                );
                let r = tokio::time::timeout(Duration::from_secs(5), talk)
                    .await
                    .unwrap();
                (r, hub.await.unwrap())
            });
            let connected = crate::hub_record::connected(&dir);
            let _ = std::fs::remove_dir_all(&dir);
            (r, connected)
        };
        // Following epoch 2, a hub at epoch 1 is refused before anything is resumed, and the record went in the Hello.
        let ((r, (hello, next)), connected) = run("behind", 2, 1);
        assert!(
            matches!(&r, Err(LinkError::Refused(c)) if c == "hub.superseded"),
            "{r:?}"
        );
        assert_eq!(hello.known_hub_epoch, 2);
        assert_eq!(hello.hub_record.map(|h| h.epoch), Some(2));
        assert_ne!(next, Some(kinds::RESUME));
        assert_eq!(connected, None);
        // The hub it follows: resumed, and the epoch reached is noted for `agora status`.
        let ((_, (_, next)), connected) = run("same", 2, 2);
        assert_eq!(next, Some(kinds::RESUME));
        assert_eq!(connected, Some(2));
        // On epoch 1 a hub without its record (restored) is still served.
        let ((_, (_, next)), _) = run("restored", 1, 0);
        assert_eq!(next, Some(kinds::RESUME));
    }

    /// ADR-0156 slice 1 (t-2154, agent-113's review of step 1): a machine offers `usage.quota_routes.v1` only while it shares its plan
    /// limits (the sink holds the agreement), and its route rows are agreed only while the connected hub listed the capability in its
    /// Welcome; the word ends with the connection, so a reconnect to a hub without it sends none.
    #[test]
    fn route_rows_are_offered_by_a_sharing_machine_and_agreed_only_while_the_hub_says_so() {
        let run = |name: &str, shares: bool, hub_agrees: bool| {
            let dir =
                std::env::temp_dir().join(format!("agora-routes-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let sink = Arc::new(EventSink::open(&dir, "n1").unwrap());
            let agreement = Arc::new(crate::quota_routes::HubAgreement::default());
            if shares {
                sink.set_quota_routes(Arc::clone(&agreement));
            }
            let seen = Arc::clone(&agreement);
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            let (hello, during) = rt.block_on(async {
                let (node_io, hub_io) = tokio::io::duplex(64 * 1024);
                let hub = tokio::spawn(async move {
                    let mut c = ws::accept(hub_io).await.unwrap();
                    let hello = c.recv().await.unwrap().unwrap();
                    let hello =
                        agora_protocol::v1::Hello::decode(hello.payload.as_slice()).unwrap();
                    let capabilities = if hub_agrees {
                        vec![agora_protocol::handshake::QUOTA_ROUTES_V1.to_string()]
                    } else {
                        Vec::new()
                    };
                    let welcome = Welcome {
                        chosen_generation: 1,
                        capabilities,
                        ..Default::default()
                    };
                    let w = frame(STREAM_CONTROL, kinds::WELCOME, welcome.encode_to_vec());
                    c.send(&w).await.unwrap();
                    // The node asks to resume once the Welcome is taken: what it holds then is the connection's word.
                    let next = c.recv().await.ok().flatten().map(|f| f.kind);
                    assert_eq!(next, Some(kinds::RESUME));
                    (hello, seen.current())
                });
                let conn = ws::connect(node_io, "ws://hub/").await.unwrap();
                let stop = AtomicBool::new(false);
                let none = AtomicBool::new(false);
                let talk = converse(
                    conn, &sink, &stop, None, None, None, None, None, None, FAST, None, &none,
                    None, false, None, None,
                );
                let _ = tokio::time::timeout(Duration::from_secs(5), talk)
                    .await
                    .unwrap();
                hub.await.unwrap()
            });
            let after = agreement.current();
            let _ = std::fs::remove_dir_all(&dir);
            let offered = hello
                .capabilities
                .iter()
                .any(|c| c == agora_protocol::handshake::QUOTA_ROUTES_V1);
            (offered, during, after)
        };
        // A machine that keeps its plan limits to itself never offers it, and nothing is agreed, even with a hub that would.
        assert_eq!(run("private", false, true), (false, 0, 0));
        // A sharing machine offers it; a hub that agrees opens the word for this connection only.
        let (offered, during, after) = run("agreed", true, true);
        assert!(offered);
        assert_ne!(during, 0);
        assert_eq!(after, 0, "the word ends with the connection");
        // A hub that does not list it (an older hub) gets no route row.
        assert_eq!(run("older", true, false), (true, 0, 0));
    }

    /// ADR-0161: the agents' activity lines go only to a hub that agreed on `agent.activity.v1`, as `AGENT_ACTIVITY` frames on the
    /// events stream, and each new link is sent the lines there are (the resend at a welcome).
    #[test]
    fn activity_lines_go_only_to_a_hub_that_agreed_and_again_at_each_welcome() {
        use agora_adapters::host::{ChatItem, ToolItem};
        let dir = std::env::temp_dir().join(format!("agora-activity-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sink = Arc::new(EventSink::open(&dir, "n1").unwrap());
        let board = Arc::new(crate::chat::ChatBoard::new());
        sink.set_activity(Arc::new(crate::activity::Activity::new(Arc::clone(&board))));
        let agent = agora_core::AgentId::new("agent-1");
        board.set_working(&agent, true);
        let call = ToolItem {
            call_id: "c1".into(),
            tool: Some("Edit".into()),
            kind: "edit".into(),
            status: "in_progress".into(),
            locations: Some(vec![("src/a.rs".into(), 0)]),
            ..Default::default()
        };
        board.push_item(&agent, &ChatItem::Tool(call), 10);
        let run = |hub_agrees: bool| {
            let tail = sink.next_seq();
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            rt.block_on(async {
                let (node_io, hub_io) = tokio::io::duplex(64 * 1024);
                let hub = tokio::spawn(async move {
                    let mut c = ws::accept(hub_io).await.unwrap();
                    let hello = c.recv().await.unwrap().unwrap();
                    let hello =
                        agora_protocol::v1::Hello::decode(hello.payload.as_slice()).unwrap();
                    let capabilities = if hub_agrees {
                        vec![agora_protocol::handshake::AGENT_ACTIVITY_V1.to_string()]
                    } else {
                        Vec::new()
                    };
                    let welcome = Welcome {
                        chosen_generation: 1,
                        capabilities,
                        ..Default::default()
                    };
                    let w = frame(STREAM_CONTROL, kinds::WELCOME, welcome.encode_to_vec());
                    c.send(&w).await.unwrap();
                    assert_eq!(c.recv().await.unwrap().unwrap().kind, kinds::RESUME);
                    let ok = ResumeOk { from_seq: tail };
                    c.send(&frame(STREAM_CONTROL, kinds::RESUME_OK, ok.encode_to_vec()))
                        .await
                        .unwrap();
                    // Everything the node sends for a while: its first look comes at once.
                    let mut lines = Vec::new();
                    let until = tokio::time::Instant::now() + Duration::from_millis(1500);
                    while let Ok(Ok(Some(f))) = tokio::time::timeout_at(until, c.recv()).await {
                        if (f.stream_id, f.kind) == (STREAM_EVENTS, kinds::AGENT_ACTIVITY) {
                            lines.push(
                                agora_protocol::v1::AgentActivity::decode(f.payload.as_slice())
                                    .unwrap(),
                            );
                        }
                    }
                    (hello, lines)
                });
                let conn = ws::connect(node_io, "ws://hub/").await.unwrap();
                let stop = AtomicBool::new(false);
                let none = AtomicBool::new(false);
                let talk = converse(
                    conn, &sink, &stop, None, None, None, None, None, None, FAST, None, &none,
                    None, false, None, None,
                );
                let _ = tokio::time::timeout(Duration::from_secs(3), talk).await;
                hub.await.unwrap()
            })
        };
        let (hello, older) = run(false);
        assert!(hello
            .capabilities
            .iter()
            .any(|c| c == agora_protocol::handshake::AGENT_ACTIVITY_V1));
        assert!(older.is_empty(), "a hub that did not agree gets no line");
        let want = |l: &agora_protocol::v1::AgentActivity| {
            (
                l.agent_id.as_str(),
                l.tool_kind,
                l.path.as_str(),
                l.node_id.as_str(),
            ) == (
                "agent-1",
                agora_protocol::v1::ToolKind::Edit as i32,
                "src/a.rs",
                "",
            )
        };
        let (_, agreed) = run(true);
        assert!(agreed.len() == 1 && want(&agreed[0]), "{agreed:?}");
        // The next link (a welcome) is sent the line again, though it did not change.
        let (_, again) = run(true);
        assert!(again.len() == 1 && want(&again[0]), "{again:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// t-19067: a link with nothing to say sleeps, and each thing it says wakes it. The look of once a second is taken away here, so a
    /// source whose wake is missing is never heard.
    #[test]
    fn whatever_a_quiet_link_has_to_say_wakes_it() {
        let dir = std::env::temp_dir().join(format!("agora-link-wake-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let sink = Arc::new(EventSink::open(&dir, "n1").unwrap());
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let (node_io, hub_io) = tokio::io::duplex(64 * 1024);
        let stop = Arc::new(AtomicBool::new(false));
        let handle = UplinkHandle {
            stop: Arc::clone(&stop),
            wake: Arc::clone(sink.link_wake()),
            thread: None,
        };
        let online = |sink: &EventSink| {
            sink.record_bodies(vec![agora_protocol::v1::event::Body::NodeOnline(
                Default::default(),
            )])
        };
        let hub_sink = Arc::clone(&sink);
        let hub = async move {
            let mut c = ws::accept(hub_io).await.unwrap();
            c.recv().await.unwrap().unwrap();
            let welcome = Welcome {
                chosen_generation: 1,
                capabilities: vec![
                    agora_protocol::handshake::GIT_CLONE_V1.into(),
                    agora_protocol::handshake::AGENT_SELF_UPDATE_V1.into(),
                ],
                ..Default::default()
            };
            c.send(&frame(
                STREAM_CONTROL,
                kinds::WELCOME,
                welcome.encode_to_vec(),
            ))
            .await
            .unwrap();
            assert_eq!(c.recv().await.unwrap().unwrap().kind, kinds::RESUME);
            let ok = ResumeOk { from_seq: 1 };
            c.send(&frame(STREAM_CONTROL, kinds::RESUME_OK, ok.encode_to_vec()))
                .await
                .unwrap();
            let sink = hub_sink;
            sink.set_clone_link(true);
            for (what, kind) in [
                ("an event", kinds::EVENT),
                ("the event after it", kinds::EVENT),
                ("a clone's line", kinds::REPO_CLONE_PROGRESS),
                ("an updater's line", kinds::AGENT_SELF_UPDATE_OUTPUT),
            ] {
                // Long enough for the link to have gone to sleep, except for the event that follows another closely.
                if what != "the event after it" {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                }
                match kind {
                    kinds::EVENT => online(&sink),
                    kinds::REPO_CLONE_PROGRESS => sink.push_clone_line(Default::default()),
                    _ => sink.push_self_update_line(Default::default()),
                }
                let f = tokio::time::timeout(Duration::from_secs(20), c.recv()).await;
                let f = f.unwrap_or_else(|_| panic!("{what} woke nobody"));
                assert_eq!(f.unwrap().unwrap().kind, kind, "{what}");
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
            drop(handle);
            // Kept open: the link ends by its stop, not by the hub's end.
            tokio::time::sleep(Duration::from_secs(20)).await;
        };
        let accepted = AtomicBool::new(false);
        let long = Duration::from_secs(120);
        let asleep = Liveness {
            ping_every: long,
            deadline: long,
            suspended_after: long,
            post_deadline: POST_DEADLINE,
            rest: long,
        };
        let ended = rt.block_on(async {
            let talk = async {
                let conn = ws::connect(node_io, "ws://hub/").await.unwrap();
                converse(
                    conn, &sink, &stop, None, None, None, None, None, None, asleep, None,
                    &accepted, None, false, None, None,
                )
                .await
            };
            tokio::select! {
                () = hub => None,
                ended = talk => Some(ended),
            }
        });
        let _ = std::fs::remove_dir_all(&dir);
        let ended = ended.expect("the stop woke nobody");
        assert!(ended.is_ok(), "{ended:?}");
    }

    /// t-16256: the hub's stop and start of one flow, as it sends them one after the other, with the first held on its way to the disk:
    /// the second waits for it, so the machine ends with what the hub said last. Another project's statement is answered meanwhile.
    #[test]
    fn a_flows_stop_and_start_are_carried_out_in_the_order_the_hub_sent_them() {
        use crate::mesh_server::hub_team::tests as teams;
        use agora_protocol::v1;
        use command_request::Command as C;
        // Whether the flow is in force once `first` (held) and then the rest were answered; `running`: it was before.
        let in_force_after = |tag: &str, running: bool, sent: fn(C, C, C) -> [C; 3]| {
            let d = teams::dir(tag);
            let owner = teams::key();
            teams::trust(&d.0, "d1", &owner);
            let mesh = Arc::new(
                crate::mesh_server::MeshServer::new(
                    &d.0.join("m"),
                    agora_mesh::broker::Limits::default(),
                )
                .unwrap(),
            );
            mesh.set_hub_statements(Arc::new(teams::teams_in(&d.0, "n", &["p", "q"])));
            let until = crate::grants::now_ms() + 60_000;
            let enable = |version: u64| {
                C::FlowEnable(v1::FlowEnable {
                    expected_team_version: version - 1,
                    statement: Some(teams::flow_statement(&owner, "d1", version, b"one", until)),
                })
            };
            let C::FlowEnable(v1::FlowEnable {
                statement: Some(one),
                ..
            }) = enable(3)
            else {
                unreachable!()
            };
            let stop = C::FlowStop(v1::FlowStop {
                project_id: "p".into(),
                flow_sha256: one.flow_sha256,
                task_id: String::new(),
            });
            let request = |id: usize, command: C| CommandRequest {
                request_id: id.to_string(),
                command: Some(command),
                ..Default::default()
            };
            mesh.take_team_statement(&teams::statement(3, None))
                .unwrap();
            if running {
                mesh.take_shared_flow(&request(0, enable(3))).unwrap();
            }
            // A start after a stop is signed at the newer team version; a start before it at the one kept.
            let start = enable(if running { 4 } else { 3 });
            let [first, second, third] =
                sent(stop, C::TeamStatement(teams::statement(4, None)), start);
            let mut other = teams::statement(1, None);
            other.project_id = "q".into();
            let (reached, mut held) = tokio::sync::mpsc::unbounded_channel();
            let (open, gate) = std::sync::mpsc::channel::<()>();
            let statements = mesh.hub_statements().unwrap();
            *statements.before_flow.lock().unwrap() = Some(Box::new(move || {
                let _ = reached.send(());
                let _ = gate.recv();
            }));
            let sink = Arc::new(EventSink::open(&d.0.join("events"), "n").unwrap());
            // Two blocking threads: the one held, and one that takes the rest in turn, so what overtakes the first is done before the
            // other project's answer opens the gate.
            let rt = tokio::runtime::Builder::new_current_thread()
                .max_blocking_threads(2)
                .enable_all()
                .build()
                .unwrap();
            let answered = rt.block_on(async {
                let (node_io, hub_io) = tokio::io::duplex(64 * 1024);
                let hub = async move {
                    let mut c = ws::accept(hub_io).await.unwrap();
                    c.recv().await.unwrap().unwrap();
                    let welcome = Welcome {
                        chosen_generation: 1,
                        capabilities: vec![agora_protocol::handshake::FLOW_SHARED_V1.into()],
                        ..Default::default()
                    };
                    let w = frame(STREAM_CONTROL, kinds::WELCOME, welcome.encode_to_vec());
                    c.send(&w).await.unwrap();
                    assert_eq!(c.recv().await.unwrap().unwrap().kind, kinds::RESUME);
                    let ok = ResumeOk { from_seq: 1 };
                    c.send(&frame(STREAM_CONTROL, kinds::RESUME_OK, ok.encode_to_vec()))
                        .await
                        .unwrap();
                    let command =
                        |id, what| frame(STREAM_COMMANDS, 0, request(id, what).encode_to_vec());
                    c.send(&command(1, first)).await.unwrap();
                    held.recv().await.unwrap();
                    c.send(&command(2, second)).await.unwrap();
                    c.send(&command(3, third)).await.unwrap();
                    c.send(&command(4, C::TeamStatement(other))).await.unwrap();
                    let mut answered = Vec::new();
                    while answered.len() < 4 {
                        let f = c.recv().await.unwrap().unwrap();
                        if f.stream_id != STREAM_COMMANDS {
                            continue;
                        }
                        let answer = CommandResponse::decode(f.payload.as_slice()).unwrap();
                        if answer.request_id == "4" {
                            open.send(()).unwrap();
                        }
                        assert!(
                            matches!(answer.result, Some(command_response::Result::Ok(_))),
                            "{answer:?}"
                        );
                        answered.push(answer.request_id);
                    }
                    answered
                };
                let (stop, none) = (AtomicBool::new(false), AtomicBool::new(false));
                let slow = Liveness {
                    ping_every: Duration::from_secs(60),
                    deadline: Duration::from_secs(120),
                    suspended_after: Duration::from_secs(120),
                    post_deadline: POST_DEADLINE,
                    rest: REST,
                };
                let talk = async {
                    let conn = ws::connect(node_io, "ws://hub/").await.unwrap();
                    converse(
                        conn,
                        &sink,
                        &stop,
                        None,
                        None,
                        None,
                        Some(Arc::clone(&mesh)),
                        None,
                        None,
                        slow,
                        None,
                        &none,
                        None,
                        false,
                        None,
                        None,
                    )
                    .await
                };
                tokio::select! {
                    answered = hub => answered,
                    ended = talk => panic!("the link ended: {ended:?}"),
                }
            });
            let kept = statements.kept("p").unwrap();
            (answered, kept.flow.is_some())
        };
        let stopped_then_started =
            in_force_after("stop-start", true, |stop, team, start| [stop, team, start]);
        let started_then_stopped =
            in_force_after("start-stop", false, |stop, team, start| [start, team, stop]);
        let order = ["4", "1", "2", "3"].map(String::from).to_vec();
        assert_eq!(
            (stopped_then_started, started_then_stopped),
            ((order.clone(), true), (order, false))
        );
    }

    /// ADR-0086 step 3: the serving dial never trusts the CA set aside at a takeover. With the new CA pinned, the old hub (its server
    /// certificate of the CA before) is not reached at all; only the proof-only notify, with its own connector, reaches it.
    #[test]
    fn the_serving_dial_never_trusts_the_ca_before_a_takeover() {
        use crate::hub_notify::tests::{leaf, old_hub, test_ca};
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let (old, new) = (test_ca("old"), test_ca("new"));
            let (cert, key) = leaf(&old, false);
            let (url, hub) = old_hub(&old, Some(2), None);
            let link = HubLink {
                shared: None,
                mesh_out: None,
                url: url.clone(),
                ca_pem: new.pem.clone(),
                cert_pem: cert.clone(),
                key_pem: key.clone(),
                commands: None,
                grants: None,
                mesh: None,
                devices: None,
                state_dir: None,
                certs: None,
                spawner: None,
                holder_confined: None,
            };
            assert!(dial_hub(&link, &url).await.is_err());
            // The same old hub, through the proof-only notify (which trusts the CA before): reached.
            let (url2, hub2) = old_hub(&old, Some(2), None);
            let r = agora_protocol::v1::HubRecord {
                epoch: 2,
                ..Default::default()
            };
            assert_eq!(
                crate::hub_notify::notify_once(&url2, &old.pem, &cert, &key, &r).await,
                crate::hub_notify::Outcome::Answered
            );
            hub.abort();
            let _ = hub2.await;
        });
    }

    /// What the fake hub does once the handshake is over.
    #[derive(Clone)]
    enum Hub {
        /// ADR-0019 Amendment A: answers pings, `ReleaseList` with one release (its manifest, signature) and `ReleaseFetch` with
        /// stream 1000, on which it sends the program as the node's credit allows, then its end and close.
        Releases(Arc<(Vec<u8>, String, Vec<u8>)>),
        /// Answers every `PING` with a `PONG` and says nothing else: an idle but healthy hub.
        Answers,
        /// Keeps the connection open and never sends or reads anything again: a frozen hub, a sleeping laptop, a dead NAT entry.
        Stalls,
        /// t-6238: says it refused this event of the node's (`EventRefused`, frame kind 17), then ends the connection.
        RefusesEvent(u64),
    }

    const FAST: Liveness = Liveness {
        ping_every: Duration::from_millis(50),
        deadline: Duration::from_millis(400),
        suspended_after: Duration::from_millis(250),
        post_deadline: POST_DEADLINE,
        rest: REST,
    };

    /// [`FAST`] for the tests that hold the disk: a machine busy with other work may leave this runtime's one thread unrun for longer
    /// than 250 ms, which [`FAST`] reads as a sleep (WHITE, 2026-12-27). Their disk is held longer than both waits.
    const DISK_LIVE: Liveness = Liveness {
        ping_every: Duration::from_millis(50),
        deadline: Duration::from_millis(1250),
        suspended_after: Duration::from_millis(1000),
        post_deadline: POST_DEADLINE,
        rest: REST,
    };
    const DISK_HELD: Duration = Duration::from_millis(3500);

    /// Runs a node's conversation against a fake hub on loopback until it ends or `stop_after` passes; returns how it ended
    /// and how long it took.
    fn talk(name: &str, hub: Hub, stop_after: Duration) -> (Result<(), LinkError>, Duration) {
        talk_frozen(name, hub, stop_after, None, FAST)
    }

    /// [`talk`], with the whole runtime (the node's conversation and the fake hub alike) blocked for `freeze.1` after `freeze.0`:
    /// what a stopped process or a sleeping machine looks like from inside.
    fn talk_frozen(
        name: &str,
        hub: Hub,
        stop_after: Duration,
        freeze: Option<(Duration, Duration)>,
        live: Liveness,
    ) -> (Result<(), LinkError>, Duration) {
        talk_posting(name, hub, stop_after, freeze, live, None)
    }

    /// [`talk_frozen`], with this node's mesh posts going out on the connection through `mesh_out`.
    fn talk_posting(
        name: &str,
        hub: Hub,
        stop_after: Duration,
        freeze: Option<(Duration, Duration)>,
        live: Liveness,
        mesh_out: Option<Arc<MeshOut>>,
    ) -> (Result<(), LinkError>, Duration) {
        let dir = std::env::temp_dir().join(format!("agora-link-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let sink = Arc::new(EventSink::open(&dir, "n1").unwrap());
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let got = rt.block_on(async {
            let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = l.local_addr().unwrap();
            tokio::spawn(async move {
                let (s, _) = l.accept().await.unwrap();
                let mut c = ws::accept(s).await.unwrap();
                let hello = c.recv().await.unwrap().unwrap();
                assert_eq!(hello.kind, kinds::HELLO);
                let welcome = Welcome {
                    chosen_generation: 1,
                    ..Default::default()
                };
                c.send(&frame(
                    STREAM_CONTROL,
                    kinds::WELCOME,
                    welcome.encode_to_vec(),
                ))
                .await
                .unwrap();
                let resume = c.recv().await.unwrap().unwrap();
                assert_eq!(resume.kind, kinds::RESUME);
                let ok = ResumeOk { from_seq: 1 };
                c.send(&frame(STREAM_CONTROL, kinds::RESUME_OK, ok.encode_to_vec()))
                    .await
                    .unwrap();
                match hub {
                    Hub::Answers => {
                        while let Ok(Some(f)) = c.recv().await {
                            if (f.stream_id, f.kind) == (STREAM_CONTROL, kinds::PING) {
                                let _ =
                                    c.send(&frame(STREAM_CONTROL, kinds::PONG, f.payload)).await;
                            }
                        }
                    }
                    Hub::Stalls => {
                        tokio::time::sleep(Duration::from_secs(60)).await;
                        drop(c);
                    }
                    Hub::RefusesEvent(seq) => {
                        let refused = EventRefused {
                            seq,
                            error: Some(agora_protocol::v1::ErrorInfo {
                                code: "hub.event_divergent".into(),
                                ..Default::default()
                            }),
                        };
                        let _ = c
                            .send(&frame(
                                STREAM_EVENTS,
                                kinds::EVENT_REFUSED,
                                refused.encode_to_vec(),
                            ))
                            .await;
                        let _ = c.close().await;
                    }
                    Hub::Releases(r) => {
                        let (manifest, sig, program) = (&r.0, &r.1, &r.2);
                        let mut sent = 0usize;
                        let answer = |id: String, ok: agora_protocol::v1::command_ok::Result| {
                            frame(
                                STREAM_COMMANDS,
                                1,
                                CommandResponse {
                                    request_id: id,
                                    result: Some(command_response::Result::Ok(
                                        agora_protocol::v1::CommandOk { result: Some(ok) },
                                    )),
                                }
                                .encode_to_vec(),
                            )
                        };
                        while let Ok(Some(f)) = c.recv().await {
                            match (f.stream_id, f.kind) {
                                (STREAM_CONTROL, kinds::PING) => {
                                    let _ = c
                                        .send(&frame(STREAM_CONTROL, kinds::PONG, f.payload))
                                        .await;
                                }
                                (STREAM_COMMANDS, 0) => {
                                    let req = CommandRequest::decode(f.payload.as_slice()).unwrap();
                                    let ok = match req.command {
                                        Some(command_request::Command::ReleaseList(_)) => {
                                            agora_protocol::v1::command_ok::Result::ReleaseList(
                                                agora_protocol::v1::ReleaseListResult {
                                                    releases: vec![
                                                        agora_protocol::v1::ReleaseEntry {
                                                            version: "0.3.50".into(),
                                                            channel: "stable".into(),
                                                            manifest: manifest.clone(),
                                                            manifest_sig: sig.clone(),
                                                            ..Default::default()
                                                        },
                                                    ],
                                                    hub_version: "0.3.50".into(),
                                                    available: Vec::new(),
                                                },
                                            )
                                        }
                                        Some(command_request::Command::ReleaseFetch(_)) => {
                                            agora_protocol::v1::command_ok::Result::ReleaseFetch(
                                                agora_protocol::v1::ReleaseFetchResult {
                                                    stream: 1000,
                                                    size: program.len() as u64,
                                                    sha256: crate::release::tests::sha_hex(program),
                                                },
                                            )
                                        }
                                        _ => continue,
                                    };
                                    let _ = c.send(&answer(req.request_id, ok)).await;
                                }
                                (1000, kinds::RELEASE_CREDIT) => {
                                    let credit = agora_protocol::v1::PreviewCredit::decode(
                                        f.payload.as_slice(),
                                    )
                                    .unwrap();
                                    let until = (sent + credit.bytes as usize).min(program.len());
                                    while sent < until {
                                        let n = (until - sent).min(16 * 1024);
                                        let _ = c
                                            .send(&frame(
                                                1000,
                                                kinds::RELEASE_DATA,
                                                program[sent..sent + n].to_vec(),
                                            ))
                                            .await;
                                        sent += n;
                                    }
                                    if sent == program.len() {
                                        let _ = c
                                            .send(&frame(1000, kinds::RELEASE_END, Vec::new()))
                                            .await;
                                        let _ =
                                            c.send(&frame(1000, STREAM_CLOSE, Vec::new())).await;
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                }
            });
            let tcp = TcpStream::connect(addr).await.unwrap();
            let conn = ws::connect(tcp, &format!("ws://{addr}/")).await.unwrap();
            let stop = Arc::new(AtomicBool::new(false));
            let stopper = Arc::clone(&stop);
            tokio::spawn(async move {
                tokio::time::sleep(stop_after).await;
                stopper.store(true, Ordering::Release);
            });
            if let Some((after, length)) = freeze {
                tokio::spawn(async move {
                    tokio::time::sleep(after).await;
                    std::thread::sleep(length);
                });
            }
            let started = std::time::Instant::now();
            let r = converse(
                conn,
                &sink,
                &stop,
                None,
                mesh_out.as_deref(),
                None,
                None,
                None,
                None,
                live,
                None,
                &AtomicBool::new(false),
                None,
                false,
                None,
                None,
            )
            .await;
            (r, started.elapsed())
        });
        // The test's folder goes with it (before, every run left its agora-link-* folders in the temp folder).
        drop(sink);
        let _ = std::fs::remove_dir_all(&dir);
        got
    }

    /// t-6238 (the event resend audit's S5): a hub that refused one of the node's events says which before it ends the link; the
    /// node ends the conversation with that number, not as a dropped connection, and holds off before it dials again.
    #[test]
    fn a_hub_that_refuses_an_event_ends_the_link_saying_which_and_the_node_holds_off() {
        let (r, took) = talk("refuses", Hub::RefusesEvent(57), Duration::from_secs(10));
        assert!(
            matches!(r, Err(LinkError::EventRefused { seq: 57 })),
            "{r:?}"
        );
        assert!(took < Duration::from_secs(5), "{took:?}");
        let Err(e) = r else { unreachable!() };
        assert_eq!(
            e.link_state(),
            crate::link_state::LinkState::down(crate::link_state::EVENT_REFUSED, "57")
        );
        // Ten minutes, then doubling in a row up to an hour; the hub is not dialled again at once.
        let minutes = |n| event_refused_wait(n).as_secs() / 60;
        assert_eq!([0, 1, 2, 3, 40].map(minutes), [10, 20, 40, 60, 60]);
    }

    /// t-6238: what `agora status` and `agora doctor` read back after a refusal: its code and the event's number.
    #[test]
    fn a_refused_event_is_written_where_status_and_doctor_read_it() {
        struct Gone(std::path::PathBuf);
        impl Drop for Gone {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let dir =
            Gone(std::env::temp_dir().join(format!("agora-link-refused-{}", std::process::id())));
        let _ = std::fs::remove_dir_all(&dir.0);
        std::fs::create_dir_all(&dir.0).unwrap();
        LinkError::EventRefused { seq: 9 }
            .link_state()
            .write(&dir.0);
        assert_eq!(
            crate::link_state::LinkState::read(&dir.0),
            Some(crate::link_state::LinkState::down(
                crate::link_state::EVENT_REFUSED,
                "9"
            ))
        );
    }

    #[test]
    fn a_hub_that_goes_silent_is_dropped_after_the_deadline_so_the_node_dials_again() {
        // A scheduling gap on a busy runner must not turn this silence test into the
        // suspension test below. Keep the silence deadline and both time bounds.
        let stop = Duration::from_secs(10);
        let live = Liveness {
            suspended_after: stop,
            ..FAST
        };
        let (r, took) = talk_frozen("stalls", Hub::Stalls, stop, None, live);
        assert!(matches!(r, Err(LinkError::Silent)), "{r:?}");
        assert!(took >= FAST.deadline, "{took:?}");
        assert!(took < Duration::from_secs(5), "{took:?}");
    }

    /// A link that does not end (a send to a hub that takes nothing) costs the node's stop its bound and no more; one that ends at once
    /// costs next to nothing.
    #[test]
    fn a_link_that_does_not_end_holds_the_stop_only_for_its_bound() {
        let ends_in = |busy: Duration| {
            let stop = Arc::new(AtomicBool::new(false));
            let seen = Arc::clone(&stop);
            let thread = std::thread::spawn(move || {
                while !seen.load(Ordering::Acquire) {
                    std::thread::sleep(Duration::from_millis(1));
                }
                std::thread::sleep(busy);
            });
            let link = UplinkHandle {
                stop,
                wake: Arc::default(),
                thread: Some(thread),
            };
            let began = std::time::Instant::now();
            link.end(Duration::from_millis(300));
            began.elapsed()
        };
        let stuck = ends_in(Duration::from_secs(30));
        assert!(stuck >= Duration::from_millis(300), "{stuck:?}");
        assert!(stuck < Duration::from_secs(10), "{stuck:?}");
        assert!(ends_in(Duration::ZERO) < Duration::from_millis(300));
    }

    /// ADR-0070: after the process was suspended (here: the runtime blocked, as a stopped process is), the node gives the link up
    /// at once instead of waiting for the silence deadline, and dials again without a backoff.
    #[test]
    fn a_node_that_was_suspended_gives_the_link_up_at_once() {
        let freeze = (Duration::from_millis(200), Duration::from_millis(800));
        let (r, took) = talk_frozen(
            "suspended",
            Hub::Answers,
            Duration::from_secs(10),
            Some(freeze),
            FAST,
        );
        assert!(matches!(r, Err(LinkError::Suspended)), "{r:?}");
        // Right after it ran again, not at the silence deadline counted from then.
        assert!(took >= freeze.0 + freeze.1, "{took:?}");
        assert!(took < freeze.0 + freeze.1 + FAST.deadline, "{took:?}");
    }

    /// A hub that restarts is dialled again within [`REDIAL_FAST_MAX`] of coming back, however long it was away within the
    /// first minutes; only a hub away for longer is dialled less often.
    #[test]
    fn a_node_redials_a_restarting_hub_within_a_second_and_a_half() {
        let ms = |a, away_s, j| redial_wait(a, Duration::from_secs(away_s), j).as_millis();
        assert_eq!(
            (0..6).map(|a| ms(a, 0, 0)).collect::<Vec<_>>(),
            [500, 1000, 1500, 1500, 1500, 1500]
        );
        // Jitter only shortens a wait, by at most a fifth.
        assert_eq!(ms(5, 0, 255), 1200);
        assert_eq!(ms(0, 0, 255), 400);
        assert!((0..=255).all(|j| ms(40, 299, j) <= 1500));
        // Away for five minutes: the waits grow to half a minute, and never overflow.
        assert_eq!(ms(3, 300, 0), 4000);
        assert_eq!(ms(u32::MAX, 3600, 0), 30_000);
    }

    /// Before, a connection had to last 30 s to start the schedule over, so a hub restarted twice in a row was redialled after
    /// 16 s or 30 s the second time (measured: 28 s after a two-second outage).
    #[test]
    fn a_healthy_connection_starts_the_schedule_over() {
        let t0 = std::time::Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        let mut r = Redial::default();
        // The hub is away for 20 s: eight failed dials, none waiting longer than the fast cap.
        for s in 0..8 {
            assert!(r.next(false, at(s * 2), 0) <= REDIAL_FAST_MAX);
        }
        // It is back, the node's connection is accepted and kept for 10 s, then the hub restarts again.
        assert_eq!(r.next(true, at(30), 0), REDIAL_MIN);
        assert_eq!(r.next(false, at(31), 0), Duration::from_millis(1000));
        // A connection the hub accepted but did not keep (`healthy` false) does not.
        assert_eq!(r.next(false, at(32), 0), REDIAL_FAST_MAX);
        // Five minutes without the hub: the slow schedule.
        assert!(r.next(false, at(30 + 301), 0) > REDIAL_FAST_MAX);
    }

    /// t-15573: after a laptop woke, its log could not say why the link took 40 s, nor when it stood.
    #[test]
    fn the_log_says_once_how_long_the_hub_was_away() {
        let t0 = std::time::Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let mut a = Away::default();
        a.dialling();
        assert_eq!(a.back(at(10)), None, "the first connection is no return");
        a.lost(at(1000));
        for ms in [1500, 2500, 4000] {
            a.dialling();
            a.lost(at(ms));
        }
        a.dialling();
        assert_eq!(
            a.back(at(44_300)).as_deref(),
            Some("hub link: up again after 43.3 s, dials: 4")
        );
        assert_eq!(a.back(at(45_000)), None, "said once");
        // The next time starts anew.
        a.lost(at(60_000));
        a.dialling();
        assert_eq!(
            a.back(at(60_500)).as_deref(),
            Some("hub link: up again after 0.5 s, dials: 1")
        );
    }

    #[test]
    fn a_short_wait_is_not_a_suspension() {
        let w = Wake::now();
        assert!(!w.jumped(Duration::from_secs(10)));
        let earlier = Wake {
            mono: std::time::Instant::now(),
            wall: std::time::SystemTime::now() - Duration::from_secs(60),
        };
        assert!(
            earlier.jumped(Duration::from_secs(10)),
            "the wall clock saw a sleep"
        );
    }

    /// F517950: the wait before the next dial ends when the machine slept during it, and only then before its time.
    #[test]
    fn a_wait_between_dials_ends_when_the_machine_wakes() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        // The wall clock moved on an hour while the monotonic clock stood still.
        let woke = || Wake {
            wall: std::time::SystemTime::now() - Duration::from_secs(3600),
            ..Wake::now()
        };
        let (stop, stopping) = (AtomicBool::new(false), AtomicBool::new(true));
        rt.block_on(async {
            let took = |t: tokio::time::Instant| t.elapsed();
            let (short, t) = (Duration::from_millis(400), tokio::time::Instant::now());
            assert!(!hold_off(short, &stop, Wake::now).await);
            assert!(took(t) >= short, "awake: the whole wait");
            let t = tokio::time::Instant::now();
            assert!(hold_off(REDIAL_SLOW_MAX, &stop, woke).await);
            assert!(took(t) < REDIAL_SLOW_MAX / 3, "{:?}", took(t));
            let t = tokio::time::Instant::now();
            assert!(!hold_off(REDIAL_SLOW_MAX, &stopping, Wake::now).await);
            assert!(
                took(t) <= Duration::from_secs(1),
                "a node that stops does not wait"
            );
        });
    }

    /// F517950: a sleep during a dial ends it; once the hub took the connection, a sleep is the conversation's to see, and nothing here
    /// looks at the clocks any more.
    #[test]
    fn a_dial_is_given_up_when_the_machine_wakes_but_not_a_connection() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        let looks = std::cell::Cell::new(0u32);
        let woke = || {
            looks.set(looks.get() + 1);
            Wake {
                wall: std::time::SystemTime::now() - Duration::from_secs(3600),
                ..Wake::now()
            }
        };
        let ends = |accepted: bool, within: Duration| {
            let accepted = AtomicBool::new(accepted);
            rt.block_on(async {
                let dial = slept_while_dialling(&accepted, woke);
                tokio::time::timeout(within, dial).await.is_ok()
            })
        };
        assert!(ends(false, Duration::from_secs(10)), "still dialling");
        assert_eq!(looks.replace(0), 1);
        assert!(!ends(true, REDIAL_STEP * 6), "connected");
        assert_eq!(looks.get(), 0);
    }

    /// #915: a mesh post the hub never answers (here: a hub that answers pings and nothing else) is not lost without a word. Its
    /// sender is told `node.timeout` after the post deadline, and the link itself stays up.
    #[test]
    fn a_mesh_post_the_hub_never_answers_fails_with_node_timeout() {
        const POSTS: Liveness = Liveness {
            ping_every: Duration::from_millis(50),
            deadline: Duration::from_millis(1500),
            suspended_after: Duration::from_millis(1000),
            post_deadline: Duration::from_millis(300),
            rest: REST,
        };
        let out = MeshOut::new();
        let (tx, rx) = std::sync::mpsc::channel();
        let poster = Arc::clone(&out);
        std::thread::spawn(move || {
            // Once the conversation is up (its queue exists); a post before that fails at once with `node.offline`. Waits for the
            // queue itself rather than a fixed time: a loaded CI runner took longer than 200 ms to connect (windows-latest, #967).
            let up = std::time::Instant::now() + Duration::from_secs(10);
            while poster
                .jobs
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_none()
                && std::time::Instant::now() < up
            {
                std::thread::sleep(Duration::from_millis(5));
            }
            let sent = std::time::Instant::now();
            crate::mesh_server::RemoteLink::post(
                &*poster,
                "a1",
                "beta/b1",
                "hello",
                &[],
                Box::new(move |r| {
                    let _ = tx.send((r, sent.elapsed()));
                }),
            );
        });
        // Long enough after a late connect for the post's deadline and the next expiry check to pass while the link is still up.
        let (r, _) = talk_posting(
            "post-timeout",
            Hub::Answers,
            Duration::from_millis(3000),
            None,
            POSTS,
            Some(out),
        );
        assert!(r.is_ok(), "the link stays up: {r:?}");
        let (answer, after) = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(answer, Err("node.timeout".to_string()));
        assert!(after >= POSTS.post_deadline, "{after:?}");
    }

    /// ADR-0019 Amendment A (agora-ac's review of N3a): a grant never stands in for an update's signature, nor does a grant policy
    /// stop one: under a policy that asks a grant for every command, a `NodeUpdate` from the hub passes the gate (its signature is
    /// checked where it runs), while an ordinary command is stopped there.
    #[test]
    fn a_grant_policy_never_stops_a_signed_update_at_the_gate() {
        struct Never;
        impl crate::approvals::Verifier for Never {
            fn verify(&self, _: &str, _: &[u8], _: &[u8]) -> bool {
                false
            }
        }
        let grants = crate::grants::Grants::new(
            "node-a",
            Arc::new(crate::approvals::NodeApprovals::new(
                "node-a",
                Box::new(Never),
            )),
            crate::grants::SignedCommands(vec!["*".into()]),
        );
        let code = |command: command_request::Command| {
            let resp = run_local(
                None,
                CommandRequest {
                    request_id: "r".into(),
                    command: Some(command),
                    ..Default::default()
                },
                Some(&grants),
            );
            match resp.result {
                Some(command_response::Result::Err(e)) => e.code,
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(
            code(command_request::Command::AgentList(Default::default())),
            "approval.grant_required"
        );
        assert_ne!(
            code(command_request::Command::NodeUpdate(Default::default())),
            "approval.grant_required"
        );
    }

    /// ADR-0019 Amendment A: a stream id held for one release is not taken for another; a hub that sends past the credit (more than
    /// the fetch holds) loses the stream; a close ends it.
    #[test]
    fn a_release_stream_id_is_held_once_and_an_overflow_drops_it() {
        let out = MeshOut::new();
        let _connection = out.connect();
        let generation = out.release_generation().unwrap();
        let _rx = out.take_release(1000, generation).unwrap();
        assert_eq!(
            out.take_release(1000, generation).unwrap_err().code,
            ErrorCode::ProtocolInvalidMessage
        );
        for _ in 0..RELEASE_FRAMES {
            out.deliver_release(frame(1000, kinds::RELEASE_DATA, vec![1]));
        }
        assert!(out.holds_release(1000));
        out.deliver_release(frame(1000, kinds::RELEASE_DATA, vec![1]));
        assert!(
            !out.holds_release(1000),
            "one frame past what the fetch holds drops the stream"
        );
        let _rx = out.take_release(1001, generation).unwrap();
        out.deliver_release(frame(1001, STREAM_CLOSE, Vec::new()));
        assert!(!out.holds_release(1001));
    }

    #[test]
    fn dropping_the_previous_release_after_reconnect_preserves_the_new_release_f2728() {
        let out = MeshOut::new();
        let _first = out.connect();
        let generation = out.release_generation().unwrap();
        let mut previous = MeshReleaseStream {
            out: Arc::clone(&out),
            generation,
            stream: 1000,
            rx: out.take_release(1000, generation).unwrap(),
            ended: false,
        };
        out.disconnect();
        assert!(matches!(
            previous.recv(Duration::ZERO),
            crate::updates::Received::Ended
        ));
        let mut current = out.connect();
        let current_generation = out.release_generation().unwrap();
        let _release = out.take_release(1000, current_generation).unwrap();

        assert!(!previous.send(kinds::RELEASE_CREDIT, Vec::new()));
        drop(previous);

        assert!(out.holds_release(1000));
        assert!(current.release_out.try_recv().is_err());
    }

    /// ADR-0019 Amendment A (t-601): over a real connection, the node lists the hub's releases, fetches the binary on the stream the
    /// hub names under its own credit, and checks it; the frames reach the fetch through the link's release streams.
    #[test]
    fn a_release_binary_comes_over_the_link_under_the_nodes_credit() {
        use crate::release::tests::{manifest, sha_hex, Key};
        const LINK: Liveness = Liveness {
            ping_every: Duration::from_millis(50),
            deadline: Duration::from_millis(3000),
            suspended_after: Duration::from_millis(2000),
            post_deadline: POST_DEADLINE,
            rest: REST,
        };
        let key = Key::new();
        let program: Vec<u8> = (0..600_000u32).map(|i| (i * 13 % 241) as u8).collect();
        let text = manifest("0.3.50", "stable", &program);
        let sig = key.sign(crate::release::MANIFEST_NAMESPACE, text.as_bytes());
        let wanted = crate::updates::Wanted {
            version: "0.3.50".into(),
            channel: "stable".into(),
            target: "x86_64-unknown-linux-gnu".into(),
            manifest_sha256: sha_hex(text.as_bytes()),
            binary_sha256: sha_hex(&program),
        };
        let hub = Hub::Releases(Arc::new((text.into_bytes(), sig, program.clone())));
        let dir = std::env::temp_dir().join(format!("agora-link-release-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let out = MeshOut::new();
        let (tx, rx) = std::sync::mpsc::channel();
        let fetcher = Arc::clone(&out);
        let (public, staging) = (key.public(), dir.clone());
        std::thread::spawn(move || {
            let up = std::time::Instant::now() + Duration::from_secs(10);
            while fetcher
                .jobs
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_none()
                && std::time::Instant::now() < up
            {
                std::thread::sleep(Duration::from_millis(5));
            }
            let _ = tx.send(crate::updates::fetch_release(
                &fetcher, &public, &wanted, &staging,
            ));
        });
        let (r, _) = talk_posting(
            "release",
            hub,
            Duration::from_millis(4000),
            None,
            LINK,
            Some(Arc::clone(&out)),
        );
        assert!(r.is_ok(), "the link stays up: {r:?}");
        let (file, t) = rx.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), program);
        assert_eq!(t.size, 600_000);
        // The stream was let go once fetched, and every release stream ends with the connection.
        assert!(out
            .releases
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .streams
            .is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_idle_hub_that_answers_pings_is_never_dropped() {
        // Three deadlines with nothing but pings and pongs on the link. Pings as often as FAST, but a deadline and a suspension
        // threshold a loaded CI runner cannot reach by pausing this test's thread (FAST's 250 ms "suspended" was reached on macOS
        // runners: the link was given up although the hub answered every ping).
        const IDLE: Liveness = Liveness {
            ping_every: Duration::from_millis(50),
            deadline: Duration::from_millis(1500),
            suspended_after: Duration::from_millis(1000),
            post_deadline: POST_DEADLINE,
            rest: REST,
        };
        let (r, took) = talk_frozen("answers", Hub::Answers, IDLE.deadline * 3, None, IDLE);
        assert!(r.is_ok(), "{r:?}");
        assert!(took >= IDLE.deadline * 3, "{took:?}");
    }

    /// #1133: a routed unsigned `AgentStart` of a registry kind that fetches its program is refused where the hub's commands enter
    /// the node, with no `signed_commands` at all and under a live grant for `agent.start`; a hand-made kind passes this gate.
    #[test]
    fn a_routed_unsigned_start_of_a_fetching_registry_kind_is_refused_whatever_the_policy() {
        struct Fake;
        impl crate::approvals::Verifier for Fake {
            fn verify(&self, device: &str, message: &[u8], signature: &[u8]) -> bool {
                device == "dev" && signature == message
            }
        }
        let approvals = std::sync::Arc::new(crate::approvals::NodeApprovals::new(
            "node-a",
            Box::new(Fake),
        ));
        let open = crate::grants::Grants::new(
            "node-a",
            std::sync::Arc::clone(&approvals),
            crate::grants::SignedCommands::default(),
        );
        open.set_signed_start_check(Box::new(|kind| kind == "registry-gemini"));
        let granted = crate::grants::Grants::new(
            "node-a",
            approvals,
            crate::grants::SignedCommands(vec!["agent.start".into()]),
        );
        granted.set_signed_start_check(Box::new(|kind| kind == "registry-gemini"));
        let now = crate::grants::now_ms();
        let commands = vec!["agent.start".to_string()];
        let expires = now + 60_000;
        let message = crate::grants::signed_message("node-a", "g", "node", &commands, expires);
        granted
            .create(
                &agora_protocol::v1::GrantCreate {
                    grant_id: "g".into(),
                    scope: "node".into(),
                    commands,
                    expires_at_ms: expires,
                    signer_device_id: "dev".into(),
                    signature: message,
                },
                now,
            )
            .unwrap();
        let start = |kind: &str| CommandRequest {
            request_id: "r".into(),
            command: Some(command_request::Command::AgentStart(
                agora_protocol::v1::AgentStart {
                    kind: kind.into(),
                    ..Default::default()
                },
            )),
            ..Default::default()
        };
        let rule = |resp: CommandResponse| {
            let Some(command_response::Result::Err(e)) = resp.result else {
                panic!("not refused: {resp:?}");
            };
            match e.params.get("rule").and_then(|p| p.value.clone()) {
                Some(agora_protocol::v1::param_value::Value::Str(s)) => (e.code, s),
                other => (e.code, format!("{other:?}")),
            }
        };
        for g in [None, Some(&open), Some(&granted)] {
            assert_eq!(
                rule(run_local(None, start("registry-gemini"), g)),
                (
                    "node.policy_denied".to_string(),
                    "registry_signed_start".to_string()
                )
            );
        }
        // A hand-made kind (and a registry kind that runs its own program) is not stopped here: it goes on to the node (no socket in
        // this test, so the next refusal is another one).
        for kind in ["codex", "registry-goose"] {
            let (_, r) = rule(run_local(None, start(kind), Some(&open)));
            assert_ne!(r, "registry_signed_start", "{kind}");
        }
        // Without the node's check, every registry kind is held to it: the stricter reading.
        assert_eq!(
            rule(run_local(None, start("registry-goose"), None)).1,
            "registry_signed_start"
        );
    }

    /// ADR-0059: a routed `AgentStart` that chose launch options carries no signature over them, so it is refused where the hub's
    /// commands enter the node, with or without grants, and even under a live grant for `agent.start` (a grant never covers one).
    #[test]
    fn a_routed_start_with_launch_options_is_refused_even_under_a_grant() {
        struct Fake;
        impl crate::approvals::Verifier for Fake {
            fn verify(&self, device: &str, message: &[u8], signature: &[u8]) -> bool {
                device == "dev" && signature == message
            }
        }
        let approvals = std::sync::Arc::new(crate::approvals::NodeApprovals::new(
            "node-a",
            Box::new(Fake),
        ));
        let grants = crate::grants::Grants::new(
            "node-a",
            approvals,
            crate::grants::SignedCommands(vec!["agent.start".into()]),
        );
        let now = crate::grants::now_ms();
        let commands = vec!["agent.start".to_string()];
        let expires = now + 60_000;
        let message = crate::grants::signed_message("node-a", "g", "node", &commands, expires);
        grants
            .create(
                &agora_protocol::v1::GrantCreate {
                    grant_id: "g".into(),
                    scope: "node".into(),
                    commands,
                    expires_at_ms: expires,
                    signer_device_id: "dev".into(),
                    signature: message,
                },
                now,
            )
            .unwrap();
        let start = |options: Vec<String>| CommandRequest {
            request_id: "r".into(),
            command: Some(command_request::Command::AgentStart(
                agora_protocol::v1::AgentStart {
                    kind: "codex".into(),
                    launch_options: options,
                    ..Default::default()
                },
            )),
            ..Default::default()
        };
        for g in [None, Some(&grants)] {
            let resp = run_local(None, start(vec!["skip-permissions".into()]), g);
            let Some(command_response::Result::Err(e)) = resp.result else {
                panic!("not refused: {resp:?}");
            };
            assert_eq!(e.code, "agent.option_forbidden");
            assert!(e.params.contains_key("policy"));
        }
        // ADR-0066: a model or effort chosen over the hub is refused the same way, naming the setting.
        let with_setting = CommandRequest {
            request_id: "r".into(),
            command: Some(command_request::Command::AgentStart(
                agora_protocol::v1::AgentStart {
                    kind: "codex".into(),
                    settings: vec![agora_protocol::v1::LaunchSetting {
                        id: "model".into(),
                        value: "gpt-6.1-sol".into(),
                    }],
                    ..Default::default()
                },
            )),
            ..Default::default()
        };
        for g in [None, Some(&grants)] {
            let resp = run_local(None, with_setting.clone(), g);
            let Some(command_response::Result::Err(e)) = resp.result else {
                panic!("not refused: {resp:?}");
            };
            assert_eq!(e.code, "agent.option_forbidden");
            assert!(
                matches!(e.params.get("option").and_then(|p| p.value.as_ref()), Some(agora_protocol::v1::param_value::Value::Str(s)) if s == "model"),
                "{e:?}"
            );
        }
        // Without options the grant lets it through to the node (here: no control socket, so `commands.routed`).
        let resp = run_local(None, start(Vec::new()), Some(&grants));
        let Some(command_response::Result::Err(e)) = resp.result else {
            panic!("{resp:?}");
        };
        assert_eq!(e.code, "node.policy_denied");
    }

    /// The node's end of an in-memory link whose writes (and flushes) never complete once the hub's last frame has been read: what
    /// a full send buffer to a hub that stopped reading looks like.
    struct FullAfterLast {
        inner: tokio::io::DuplexStream,
        last_sent: Arc<AtomicBool>,
        full: bool,
    }

    impl AsyncRead for FullAfterLast {
        fn poll_read(
            mut self: std::pin::Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
            buf: &mut tokio::io::ReadBuf<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            let before = buf.filled().len();
            let r = std::pin::Pin::new(&mut self.inner).poll_read(cx, buf);
            if buf.filled().len() > before && self.last_sent.load(Ordering::Acquire) {
                self.full = true;
            }
            r
        }
    }

    impl AsyncWrite for FullAfterLast {
        fn poll_write(
            mut self: std::pin::Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
            b: &[u8],
        ) -> std::task::Poll<std::io::Result<usize>> {
            if self.full {
                return std::task::Poll::Pending;
            }
            std::pin::Pin::new(&mut self.inner).poll_write(cx, b)
        }
        fn poll_flush(
            mut self: std::pin::Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            if self.full {
                return std::task::Poll::Pending;
            }
            std::pin::Pin::new(&mut self.inner).poll_flush(cx)
        }
        fn poll_shutdown(
            mut self: std::pin::Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            std::pin::Pin::new(&mut self.inner).poll_shutdown(cx)
        }
    }

    /// F1701: the hub reports a gap the node can no longer serve (ADR-0054), so the node sends `SnapshotRequired`; the hub has
    /// stopped reading. That send is bounded like every other one: the link is given up as silent, not waited on for ever (before,
    /// the conversation never ended: no silence deadline, no stop, no redial).
    #[test]
    fn a_resync_announcement_to_a_hub_that_stopped_reading_ends_the_link_as_silent() {
        let dir =
            std::env::temp_dir().join(format!("agora-link-{}-resync-full", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // A small buffer that already dropped its oldest events.
        let sink = Arc::new(EventSink::open_with_cap(&dir, "n1", 600).unwrap());
        for i in 0..40 {
            sink.node_resources("n1", i, i, 0);
        }
        assert!(sink.oldest_retained() > 1);
        let tail = sink.next_seq();
        let live = Liveness {
            ping_every: Duration::from_millis(100),
            deadline: Duration::from_millis(500),
            suspended_after: Duration::from_secs(60),
            post_deadline: POST_DEADLINE,
            rest: REST,
        };
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let r = rt.block_on(async {
            let (node_io, hub_io) = tokio::io::duplex(64 * 1024);
            let last_sent = Arc::new(AtomicBool::new(false));
            let hub_last = Arc::clone(&last_sent);
            let hub = tokio::spawn(async move {
                let mut c = ws::accept(hub_io).await.unwrap();
                assert_eq!(c.recv().await.unwrap().unwrap().kind, kinds::HELLO);
                let welcome = Welcome {
                    chosen_generation: 1,
                    ..Default::default()
                };
                let w = frame(STREAM_CONTROL, kinds::WELCOME, welcome.encode_to_vec());
                c.send(&w).await.unwrap();
                assert_eq!(c.recv().await.unwrap().unwrap().kind, kinds::RESUME);
                let ok = |from_seq| {
                    frame(
                        STREAM_CONTROL,
                        kinds::RESUME_OK,
                        ResumeOk { from_seq }.encode_to_vec(),
                    )
                };
                c.send(&ok(tail)).await.unwrap();
                // The gap, then the hub reads nothing more.
                hub_last.store(true, Ordering::Release);
                c.send(&ok(1)).await.unwrap();
                std::future::pending::<()>().await;
            });
            let io = FullAfterLast {
                inner: node_io,
                last_sent,
                full: false,
            };
            let conn = ws::connect(io, "ws://hub/").await.unwrap();
            let stop = AtomicBool::new(false);
            let none = AtomicBool::new(false);
            let talk = converse(
                conn, &sink, &stop, None, None, None, None, None, None, live, None, &none, None,
                false, None, None,
            );
            let r = tokio::time::timeout(live.deadline * 10, talk).await;
            hub.abort();
            r
        });
        let _ = std::fs::remove_dir_all(&dir);
        assert!(matches!(r, Ok(Err(LinkError::Silent))), "{r:?}");
    }

    /// t-2416: the hub offers its record, signed by a browser this machine does not trust yet, and the node refuses it. The owner then
    /// trusts that browser (`agora node trust --from-hub`): the link takes the record within a few seconds, with no restart and no new
    /// offer from the hub, and the refusal `agora status` and `agora doctor` read is gone.
    #[test]
    fn a_record_refused_for_its_signer_is_taken_on_the_same_link_once_its_device_is_trusted() {
        use crate::hub_record::tests::{ca, key, record, sign};
        use ring::signature::KeyPair;
        let dir = std::env::temp_dir().join(format!("agora-link-{}-retake", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sink = Arc::new(EventSink::open(&dir, "n1").unwrap());
        let tail = sink.next_seq();
        let file = dir.join(crate::approvals::TRUSTED_DEVICES_FILE);
        let devices = Arc::new(crate::device_trust::DeviceTrust::new("n1", &file));
        let (pinned, browser) = (ca(), key());
        let offered = sign(&browser, record(&pinned, 1, 1, ""), "web-browser");
        let place = crate::hub_record::Place {
            dir: dir.clone(),
            ca_pem: pinned.0.clone(),
            pin: None,
        };
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let (answer, taken) = rt.block_on(async {
            let (node_io, hub_io) = tokio::io::duplex(64 * 1024);
            let (answer_tx, answer_rx) = tokio::sync::oneshot::channel();
            let hub_offer = offered.clone();
            let hub = tokio::spawn(async move {
                let mut c = ws::accept(hub_io).await.unwrap();
                assert_eq!(c.recv().await.unwrap().unwrap().kind, kinds::HELLO);
                let welcome = Welcome {
                    chosen_generation: 1,
                    ..Default::default()
                };
                c.send(&frame(
                    STREAM_CONTROL,
                    kinds::WELCOME,
                    welcome.encode_to_vec(),
                ))
                .await
                .unwrap();
                assert_eq!(c.recv().await.unwrap().unwrap().kind, kinds::RESUME);
                c.send(&frame(
                    STREAM_CONTROL,
                    kinds::RESUME_OK,
                    ResumeOk { from_seq: tail }.encode_to_vec(),
                ))
                .await
                .unwrap();
                // One offer, as at a connection; never offered again on this link.
                let req = CommandRequest {
                    request_id: "offer-1".into(),
                    command: Some(command_request::Command::HubRecordOffer(
                        agora_protocol::v1::HubRecordOffer {
                            record: Some(hub_offer),
                        },
                    )),
                    ..Default::default()
                };
                c.send(&frame(STREAM_COMMANDS, 0, req.encode_to_vec()))
                    .await
                    .unwrap();
                let mut answer_tx = Some(answer_tx);
                while let Ok(Some(f)) = c.recv().await {
                    if (f.stream_id, f.kind) == (STREAM_COMMANDS, 1) {
                        let r = CommandResponse::decode(f.payload.as_slice()).unwrap();
                        if let Some(tx) = answer_tx.take() {
                            let _ = tx.send(r.result);
                        }
                    }
                }
            });
            let conn = ws::connect(node_io, "ws://hub/").await.unwrap();
            let stop = AtomicBool::new(false);
            let none = AtomicBool::new(false);
            let talk = converse(
                conn,
                &sink,
                &stop,
                None,
                None,
                None,
                None,
                None,
                None,
                // A quiet hub: no ping and no silence deadline within the test (the record is taken within RETAKE_EVERY).
                Liveness {
                    ping_every: Duration::from_secs(3600),
                    deadline: Duration::from_secs(30),
                    suspended_after: Duration::from_secs(60),
                    post_deadline: POST_DEADLINE,
                    rest: REST,
                },
                Some(Arc::clone(&devices)),
                &none,
                None,
                false,
                Some(place),
                None,
            );
            let owner = async {
                let answer = answer_rx.await.unwrap();
                // The refusal is answered and noted; then the owner trusts the browser as one of their own devices.
                assert!(crate::hub_record::last_untrusted(&dir).is_some());
                crate::device_trust::confirm(
                    &file,
                    "web-browser",
                    browser.public_key().as_ref(),
                    true,
                )
                .unwrap();
                let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
                while crate::hub_record::read(&dir).is_none()
                    && tokio::time::Instant::now() < deadline
                {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                stop.store(true, Ordering::Release);
                (answer, crate::hub_record::read(&dir))
            };
            let (out, _) = tokio::join!(owner, talk);
            hub.abort();
            out
        });
        let untrusted = crate::hub_record::last_untrusted(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            matches!(&answer, Some(command_response::Result::Err(e)) if e.code == "hub.record_untrusted"),
            "{answer:?}"
        );
        assert_eq!(taken, Some(offered), "taken on the same link, no new offer");
        assert_eq!(untrusted, None);
    }

    /// t-13496: while the disk holds the event log for longer than a sleep, or a silent hub, would be allowed (a batch waits to be read, an
    /// acknowledgement to be written), the hub keeps hearing from the node and the link stays; afterwards everything arrives, in order, once.
    #[test]
    fn a_busy_disk_does_not_drop_the_link() {
        const EVENTS: u64 = 1000;
        const BUSY: Duration = DISK_HELD;
        let dir = std::env::temp_dir().join(format!("agora-link-{}-busy", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let sink = Arc::new(EventSink::open(&dir, "n1").unwrap());
        (0..EVENTS).for_each(|i| sink.node_resources("n1", 1, u32::try_from(i).unwrap(), 0));
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let (r, pings, seqs) = rt.block_on(async {
            let (node_io, hub_io) = tokio::io::duplex(64 * 1024);
            let (log, hub_stop) = (Arc::clone(&sink), Arc::clone(&stop));
            let hub = tokio::spawn(async move {
                let mut c = ws::accept(hub_io).await.unwrap();
                assert_eq!(c.recv().await.unwrap().unwrap().kind, kinds::HELLO);
                let welcome = Welcome {
                    chosen_generation: 1,
                    ..Default::default()
                };
                let w = frame(STREAM_CONTROL, kinds::WELCOME, welcome.encode_to_vec());
                c.send(&w).await.unwrap();
                assert_eq!(c.recv().await.unwrap().unwrap().kind, kinds::RESUME);
                let ok = ResumeOk { from_seq: 1 }.encode_to_vec();
                c.send(&frame(STREAM_CONTROL, kinds::RESUME_OK, ok))
                    .await
                    .unwrap();
                let (mut seqs, mut busy, mut pings) = (Vec::new(), None, 0);
                while let Ok(Some(f)) = c.recv().await {
                    match (f.stream_id, f.kind) {
                        (STREAM_CONTROL, kinds::PING) => {
                            let waiting = |t: &std::time::Instant| t.elapsed() < BUSY;
                            pings += u32::from(busy.as_ref().is_some_and(waiting));
                            let _ = c.send(&frame(STREAM_CONTROL, kinds::PONG, f.payload)).await;
                        }
                        (STREAM_EVENTS, kinds::EVENT) => {
                            let e = agora_protocol::v1::Event::decode(f.payload.as_slice());
                            seqs.push(e.unwrap().seq);
                            if busy.is_none() {
                                let (tx, held) = tokio::sync::oneshot::channel();
                                let log = Arc::clone(&log);
                                std::thread::spawn(move || {
                                    let _held = log.hold_log();
                                    let _ = tx.send(());
                                    std::thread::sleep(BUSY);
                                });
                                held.await.unwrap();
                                busy = Some(std::time::Instant::now());
                            }
                            let up_to_seq = seqs.len() as u64;
                            let ack = EventAck { up_to_seq }.encode_to_vec();
                            let _ = c.send(&frame(STREAM_EVENTS, kinds::EVENT_ACK, ack)).await;
                            if up_to_seq == EVENTS {
                                tokio::time::sleep(Duration::from_millis(100)).await;
                                hub_stop.store(true, Ordering::Release);
                            }
                        }
                        _ => {}
                    }
                }
                (pings, seqs)
            });
            let conn = ws::connect(node_io, "ws://hub/").await.unwrap();
            let none = AtomicBool::new(false);
            let talk = converse(
                conn, &sink, &stop, None, None, None, None, None, None, DISK_LIVE, None, &none,
                None, false, None, None,
            );
            let r = tokio::time::timeout(Duration::from_secs(30), talk).await;
            let (pings, seqs) = hub.await.unwrap();
            (r, pings, seqs)
        });
        // The last acknowledgement is written beside the link, which did not wait for it: the runtime does.
        drop(rt);
        let acked = sink.acked();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(matches!(r, Ok(Ok(()))), "{r:?}");
        // A loop that waited for the disk sends none; how many get through on a starved machine says nothing about the link.
        assert!(pings >= 1, "{pings} pings while the disk was busy");
        assert!(seqs.iter().copied().eq(1..=EVENTS), "{} events", seqs.len());
        assert_eq!(acked, EVENTS);
    }

    /// The node's end of a link on which, once `on`, a whole frame is always waiting to be received: a hub that never pauses.
    struct Flood {
        inner: tokio::io::DuplexStream,
        on: Arc<AtomicBool>,
        frame: Vec<u8>,
        at: usize,
    }

    impl AsyncRead for Flood {
        fn poll_read(
            mut self: std::pin::Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
            buf: &mut tokio::io::ReadBuf<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            let this = &mut *self;
            if !this.on.load(Ordering::Acquire) {
                return std::pin::Pin::new(&mut this.inner).poll_read(cx, buf);
            }
            // The runtime's other tasks (the hub) still get their turn.
            std::task::ready!(tokio::task::coop::poll_proceed(cx)).made_progress();
            let n = buf.remaining().min(this.frame.len() - this.at);
            buf.put_slice(&this.frame[this.at..this.at + n]);
            this.at = (this.at + n) % this.frame.len();
            std::task::Poll::Ready(Ok(()))
        }
    }

    impl AsyncWrite for Flood {
        fn poll_write(
            mut self: std::pin::Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
            b: &[u8],
        ) -> std::task::Poll<std::io::Result<usize>> {
            std::pin::Pin::new(&mut self.inner).poll_write(cx, b)
        }
        fn poll_flush(
            mut self: std::pin::Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            std::pin::Pin::new(&mut self.inner).poll_flush(cx)
        }
        fn poll_shutdown(
            mut self: std::pin::Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            std::pin::Pin::new(&mut self.inner).poll_shutdown(cx)
        }
    }

    /// t-13496 (agent-305's review): a hub that sends without a pause does not hold the node's events up.
    #[test]
    fn events_go_out_beside_a_hub_that_never_pauses() {
        let dir = std::env::temp_dir().join(format!("agora-link-{}-flood", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let sink = Arc::new(EventSink::open(&dir, "n1").unwrap());
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let got = rt.block_on(async {
            let (node_io, hub_io) = tokio::io::duplex(64 * 1024);
            let on = Arc::new(AtomicBool::new(false));
            let (log, flood, stop) = (
                Arc::clone(&sink),
                Arc::clone(&on),
                Arc::new(AtomicBool::new(false)),
            );
            let hub = tokio::spawn(async move {
                let mut c = ws::accept(hub_io).await.unwrap();
                assert_eq!(c.recv().await.unwrap().unwrap().kind, kinds::HELLO);
                let welcome = Welcome {
                    chosen_generation: 1,
                    ..Default::default()
                };
                let w = frame(STREAM_CONTROL, kinds::WELCOME, welcome.encode_to_vec());
                c.send(&w).await.unwrap();
                assert_eq!(c.recv().await.unwrap().unwrap().kind, kinds::RESUME);
                let ok = ResumeOk { from_seq: 1 }.encode_to_vec();
                c.send(&frame(STREAM_CONTROL, kinds::RESUME_OK, ok))
                    .await
                    .unwrap();
                tokio::time::sleep(Duration::from_millis(200)).await;
                flood.store(true, Ordering::Release);
                tokio::time::sleep(Duration::from_millis(50)).await;
                (0..200).for_each(|i| log.node_resources("n1", 1, i, 0));
                let mut events = 0;
                while let Ok(Some(f)) = c.recv().await {
                    events += u32::from((f.stream_id, f.kind) == (STREAM_EVENTS, kinds::EVENT));
                    if events == 200 {
                        break;
                    }
                }
                events
            });
            let pong = frame(STREAM_CONTROL, kinds::PONG, Vec::new());
            let body = pong.encode(1024).unwrap();
            let mut raw = vec![0x82, u8::try_from(body.len()).unwrap()];
            assert!(body.len() < 126, "a frame with a short length");
            raw.extend(body);
            let io = Flood {
                inner: node_io,
                on,
                frame: raw,
                at: 0,
            };
            let conn = ws::connect(io, "ws://hub/").await.unwrap();
            let none = AtomicBool::new(false);
            let live = Liveness {
                suspended_after: Duration::from_secs(10),
                ..SLOW_LIVE
            };
            let talk = converse(
                conn, &sink, &stop, None, None, None, None, None, None, live, None, &none, None,
                false, None, None,
            );
            tokio::select! {
                r = talk => Err(format!("the link ended: {r:?}")),
                got = tokio::time::timeout(Duration::from_secs(5), hub) => Ok(got.map(|n| n.unwrap()).ok()),
            }
        });
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(got, Ok(Some(200)));
    }

    /// t-13496 (agent-305's review): while the resume waits for the disk, a stop ends the link, a hub that fell silent is noticed, and one that
    /// answers keeps the link; what that one sent meanwhile is not lost.
    #[test]
    fn a_resume_that_waits_for_the_disk_still_sees_a_stop_and_a_silent_hub() {
        const BUSY: Duration = Duration::from_millis(2500);
        let run = |name: &str, answers: bool, refuses: bool, stop_after: Option<Duration>| {
            let dir = std::env::temp_dir()
                .join(format!("agora-link-{}-resume-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            let sink = Arc::new(EventSink::open(&dir, "n1").unwrap());
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            let out = rt.block_on(async {
                let (node_io, hub_io) = tokio::io::duplex(64 * 1024);
                let log = Arc::clone(&sink);
                let hub = tokio::spawn(async move {
                    let mut c = ws::accept(hub_io).await.unwrap();
                    assert_eq!(c.recv().await.unwrap().unwrap().kind, kinds::HELLO);
                    let welcome = Welcome {
                        chosen_generation: 1,
                        ..Default::default()
                    };
                    let w = frame(STREAM_CONTROL, kinds::WELCOME, welcome.encode_to_vec());
                    c.send(&w).await.unwrap();
                    assert_eq!(c.recv().await.unwrap().unwrap().kind, kinds::RESUME);
                    let (tx, held) = tokio::sync::oneshot::channel();
                    std::thread::spawn(move || {
                        let _held = log.hold_log();
                        let _ = tx.send(());
                        std::thread::sleep(BUSY);
                    });
                    held.await.unwrap();
                    let ok = ResumeOk { from_seq: 1 }.encode_to_vec();
                    c.send(&frame(STREAM_CONTROL, kinds::RESUME_OK, ok))
                        .await
                        .unwrap();
                    if refuses {
                        let refused = EventRefused {
                            seq: 7,
                            ..Default::default()
                        };
                        let refused = refused.encode_to_vec();
                        c.send(&frame(STREAM_EVENTS, kinds::EVENT_REFUSED, refused))
                            .await
                            .unwrap();
                        c.close().await;
                        std::future::pending::<()>().await;
                    }
                    let req = CommandRequest {
                        request_id: "early".into(),
                        command: Some(command_request::Command::DirectoryInspect(
                            Default::default(),
                        )),
                        ..Default::default()
                    };
                    c.send(&frame(STREAM_COMMANDS, 0, req.encode_to_vec()))
                        .await
                        .unwrap();
                    while let Ok(Some(f)) = c.recv().await {
                        if (f.stream_id, f.kind) == (STREAM_COMMANDS, 1) {
                            return true;
                        }
                        if answers && (f.stream_id, f.kind) == (STREAM_CONTROL, kinds::PING) {
                            let _ = c.send(&frame(STREAM_CONTROL, kinds::PONG, f.payload)).await;
                        }
                    }
                    false
                });
                let conn = ws::connect(node_io, "ws://hub/").await.unwrap();
                let stop = Arc::new(AtomicBool::new(false));
                if let Some(after) = stop_after {
                    let stop = Arc::clone(&stop);
                    tokio::spawn(async move {
                        tokio::time::sleep(after).await;
                        stop.store(true, Ordering::Release);
                    });
                }
                let none = AtomicBool::new(false);
                let started = std::time::Instant::now();
                let talk = converse(
                    conn, &sink, &stop, None, None, None, None, None, None, DISK_LIVE, None, &none,
                    None, false, None, None,
                );
                tokio::select! {
                    // First: the hub's end is what ends the link then.
                    biased;
                    answered = hub => { assert!(answered.unwrap()); (None, started.elapsed()) }
                    r = talk => (Some(r), started.elapsed()),
                }
            });
            drop(rt);
            let _ = std::fs::remove_dir_all(&dir);
            out
        };
        let (r, took) = run("stop", true, false, Some(Duration::from_millis(200)));
        assert!(matches!(r, Some(Err(LinkError::Closed))), "{r:?}");
        assert!(took < Duration::from_millis(2000), "{took:?}");
        let (r, took) = run("silent", false, false, None);
        assert!(matches!(r, Some(Err(LinkError::Silent))), "{r:?}");
        // Noticed after the deadline, before the disk lets go.
        assert!(took < BUSY, "{took:?}");
        // It refused an event and closed: that is what is said, however long the disk takes.
        let (r, took) = run("refuses", true, true, None);
        assert!(
            matches!(r, Some(Err(LinkError::EventRefused { seq: 7 }))),
            "{r:?}"
        );
        assert!(took >= BUSY, "{took:?}");
        let (r, took) = run("answers", true, false, None);
        assert!(r.is_none(), "{r:?}");
        assert!(took >= BUSY, "{took:?}");
    }

    /// What a hub sends while the node waits for the disk is bounded in frames and in bytes, and given back in order.
    #[test]
    fn what_is_kept_beside_a_slow_disk_is_bounded() {
        let mut heard = Heard::now();
        let sized = |n| frame(STREAM_CONTROL, kinds::PONG, vec![0; n]);
        heard.keep(sized(HEARD_KEPT_BYTES - 1));
        assert!(!heard.full());
        heard.keep(sized(1));
        assert!(heard.full());
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        rt.block_on(async {
            let (io, peer) = tokio::io::duplex(1024);
            let (conn, _hub) = tokio::join!(ws::connect(io, "ws://hub/"), ws::accept(peer));
            let mut conn = conn.unwrap();
            let first = heard.next(&mut conn).await.unwrap().unwrap();
            assert_eq!(first.payload.len(), HEARD_KEPT_BYTES - 1);
        });
        assert_eq!((heard.bytes, heard.full()), (1, false));
        (1..HEARD_KEPT).for_each(|_| heard.keep(sized(0)));
        assert!(heard.full());
    }

    /// How long [`SlowOnce`] holds its slow write: longer than [`SLOW_LIVE`]'s `suspended_after`, well within its send deadline
    /// (as a send of 10 to 25 s is with the real [`Liveness::DEFAULT`]).
    const SLOW_SEND: Duration = Duration::from_millis(1200);

    const SLOW_LIVE: Liveness = Liveness {
        // No ping while the test runs, so the slow write is the one under test.
        ping_every: Duration::from_secs(3600),
        deadline: Duration::from_secs(5),
        suspended_after: Duration::from_millis(500),
        post_deadline: POST_DEADLINE,
        rest: REST,
    };

    /// The node's end of an in-memory link whose first write after `armed` is set takes [`SLOW_SEND`]: a hub that reads slowly.
    struct SlowOnce {
        inner: tokio::io::DuplexStream,
        armed: Arc<AtomicBool>,
        delay: Option<std::pin::Pin<Box<tokio::time::Sleep>>>,
    }

    impl AsyncRead for SlowOnce {
        fn poll_read(
            mut self: std::pin::Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
            buf: &mut tokio::io::ReadBuf<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            std::pin::Pin::new(&mut self.inner).poll_read(cx, buf)
        }
    }

    impl AsyncWrite for SlowOnce {
        fn poll_write(
            mut self: std::pin::Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
            b: &[u8],
        ) -> std::task::Poll<std::io::Result<usize>> {
            use std::future::Future;
            let this = &mut *self;
            if this.delay.is_none() && this.armed.swap(false, Ordering::AcqRel) {
                this.delay = Some(Box::pin(tokio::time::sleep(SLOW_SEND)));
            }
            if let Some(d) = this.delay.as_mut() {
                std::task::ready!(d.as_mut().poll(cx));
                this.delay = None;
            }
            std::pin::Pin::new(&mut this.inner).poll_write(cx, b)
        }
        fn poll_flush(
            mut self: std::pin::Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            std::pin::Pin::new(&mut self.inner).poll_flush(cx)
        }
        fn poll_shutdown(
            mut self: std::pin::Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            std::pin::Pin::new(&mut self.inner).poll_shutdown(cx)
        }
    }

    /// What makes the node send while the hub reads slowly.
    #[derive(Clone, Copy, Debug)]
    enum SlowSend {
        /// A routed command, whose answer the node sends.
        Answer,
        /// A gap the node can no longer serve (ADR-0054), so it sends `SnapshotRequired`.
        Resync,
    }

    /// Runs a node's conversation where the one send `trigger` causes takes [`SLOW_SEND`], then stops it a moment after the hub has
    /// read that send; returns how the conversation ended.
    fn slow_send(
        name: &str,
        trigger: SlowSend,
    ) -> Result<Result<(), LinkError>, tokio::time::error::Elapsed> {
        let dir =
            std::env::temp_dir().join(format!("agora-link-{}-slow-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let sink = Arc::new(match trigger {
            SlowSend::Answer => EventSink::open(&dir, "n1").unwrap(),
            // A small buffer that already dropped its oldest events.
            SlowSend::Resync => {
                let sink = EventSink::open_with_cap(&dir, "n1", 600).unwrap();
                for i in 0..40 {
                    sink.node_resources("n1", i, i, 0);
                }
                assert!(sink.oldest_retained() > 1);
                sink
            }
        });
        let tail = sink.next_seq();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let r = rt.block_on(async {
            let (node_io, hub_io) = tokio::io::duplex(64 * 1024);
            let armed = Arc::new(AtomicBool::new(false));
            let hub_armed = Arc::clone(&armed);
            let (seen_tx, seen_rx) = tokio::sync::oneshot::channel::<()>();
            let hub = tokio::spawn(async move {
                let mut c = ws::accept(hub_io).await.unwrap();
                assert_eq!(c.recv().await.unwrap().unwrap().kind, kinds::HELLO);
                let welcome = Welcome {
                    chosen_generation: 1,
                    ..Default::default()
                };
                let w = frame(STREAM_CONTROL, kinds::WELCOME, welcome.encode_to_vec());
                c.send(&w).await.unwrap();
                assert_eq!(c.recv().await.unwrap().unwrap().kind, kinds::RESUME);
                let ok = |from_seq| {
                    frame(
                        STREAM_CONTROL,
                        kinds::RESUME_OK,
                        ResumeOk { from_seq }.encode_to_vec(),
                    )
                };
                c.send(&ok(tail)).await.unwrap();
                // The node's next write is slow: the one this frame makes it send.
                hub_armed.store(true, Ordering::Release);
                let expected = match trigger {
                    SlowSend::Answer => {
                        let req = CommandRequest {
                            request_id: "r1".into(),
                            command: Some(command_request::Command::DirectoryInspect(
                                Default::default(),
                            )),
                            ..Default::default()
                        };
                        c.send(&frame(STREAM_COMMANDS, 0, req.encode_to_vec()))
                            .await
                            .unwrap();
                        (STREAM_COMMANDS, 1)
                    }
                    SlowSend::Resync => {
                        c.send(&ok(1)).await.unwrap();
                        (STREAM_CONTROL, kinds::SNAPSHOT_REQUIRED)
                    }
                };
                let mut seen = Some(seen_tx);
                while let Ok(Some(f)) = c.recv().await {
                    if (f.stream_id, f.kind) == expected {
                        if let Some(tx) = seen.take() {
                            let _ = tx.send(());
                        }
                    }
                }
            });
            let io = SlowOnce {
                inner: node_io,
                armed,
                delay: None,
            };
            let conn = ws::connect(io, "ws://hub/").await.unwrap();
            let stop = AtomicBool::new(false);
            let none = AtomicBool::new(false);
            let talk = converse(
                conn, &sink, &stop, None, None, None, None, None, None, SLOW_LIVE, None, &none,
                None, false, None, None,
            );
            let stopper = async {
                if seen_rx.await.is_ok() {
                    // Long enough for the conversation to come back to the top of its loop after the slow send.
                    tokio::time::sleep(Duration::from_millis(300)).await;
                }
                stop.store(true, Ordering::Release);
                std::future::pending::<()>().await;
            };
            let r = tokio::time::timeout(Duration::from_secs(10), async {
                tokio::select! {
                    r = talk => r,
                    () = stopper => unreachable!(),
                }
            })
            .await;
            hub.abort();
            r
        });
        let _ = std::fs::remove_dir_all(&dir);
        r
    }

    /// F1700: a send that takes longer than a ping interval but less than the send deadline (a hub that reads slowly) is not taken
    /// for a suspension: the link stays up. Before, the time the send took counted as time the process did not run, and the link was
    /// given up and dialled again. Both for an answer to a routed command and for the resync announcement after a gap (review of
    /// #1221: that send was still counted).
    #[test]
    fn a_slow_send_is_not_taken_for_a_suspension() {
        for trigger in [SlowSend::Answer, SlowSend::Resync] {
            let started = std::time::Instant::now();
            let r = slow_send(&format!("{trigger:?}"), trigger);
            assert!(matches!(r, Ok(Ok(()))), "{trigger:?}: {r:?}");
            assert!(
                started.elapsed() >= SLOW_SEND,
                "{trigger:?}: the send was slow"
            );
        }
    }

    #[test]
    fn f457_uplink_split_url_rejects_plus_in_port() {
        assert!(split_url("wss://hub.example.com:+7443/").is_err());
        assert!(split_url("wss://[::1]:+7443/").is_err());
    }

    /// F2415 (agent-182's t-966 audit): a takeover record's CA is signed only by its fingerprint. A certificate appended to the PEM of an
    /// owner-signed record was pinned with it, and the serving dial trusted a hub of that CA (a man in the middle of the hub link until
    /// the next takeover). The real offer, the real link-folder pin and the real dial.
    mod takeover_pem {
        use super::*;
        use crate::hub_notify::tests::{leaf, old_hub, test_ca, TestCa};
        use ring::rand::SystemRandom;
        use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};

        fn owner_key() -> EcdsaKeyPair {
            let rng = SystemRandom::new();
            let pk = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
            EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pk.as_ref(), &rng).unwrap()
        }

        fn record(
            ca: &TestCa,
            epoch: u64,
            serial: u64,
            k: &EcdsaKeyPair,
        ) -> agora_protocol::v1::HubRecord {
            let mut r = agora_protocol::v1::HubRecord {
                group_id: "0123456789abcdef0123456789abcdef".into(),
                epoch,
                serial,
                hub_name: "hub".into(),
                addresses: vec!["localhost:7443".into()],
                ca_fingerprint: crate::hub_record::fingerprints(&ca.pem)[0].clone(),
                ca_cert_pem: ca.pem.clone(),
                issued_at_ms: 1,
                signer_device_id: "web-mine".into(),
                ..Default::default()
            };
            r.signature = k
                .sign(
                    &SystemRandom::new(),
                    &agora_protocol::hub_record::signed_message(&r),
                )
                .unwrap()
                .as_ref()
                .to_vec();
            r
        }

        /// Whether the serving dial, with `ca_pem` pinned, reaches a hub whose certificate is `shown`'s.
        fn reaches(ca_pem: &str, shown: &TestCa) -> bool {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            rt.block_on(async {
                let (cert, key) = leaf(shown, false);
                let (url, hub) = old_hub(shown, Some(2), None);
                let l = HubLink {
                    shared: None,
                    mesh_out: None,
                    url: url.clone(),
                    ca_pem: ca_pem.to_string(),
                    cert_pem: cert,
                    key_pem: key,
                    commands: None,
                    grants: None,
                    mesh: None,
                    devices: None,
                    state_dir: None,
                    certs: None,
                    spawner: None,
                    holder_confined: None,
                };
                let r = dial_hub(&l, &url).await;
                hub.abort();
                r.is_ok()
            })
        }

        /// One node that joined the hub of `old` and kept its first record is offered `takeover`: what `offer` said and the CA the link
        /// folder pins after it.
        fn offered(
            tag: &str,
            old: &TestCa,
            k: &EcdsaKeyPair,
            takeover: &agora_protocol::v1::HubRecord,
        ) -> (String, String) {
            let base = std::env::temp_dir().join(format!("f2415-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&base);
            let (state, link) = (base.join("state"), base.join("link"));
            std::fs::create_dir_all(&state).unwrap();
            std::fs::create_dir_all(&link).unwrap();
            let file = state.join(crate::approvals::TRUSTED_DEVICES_FILE);
            crate::device_trust::confirm(&file, "web-mine", k.public_key().as_ref(), true).unwrap();
            let devices = crate::device_trust::DeviceTrust::new("m", &file);
            let renewer = crate::link_renewal::Renewer::new(
                link.clone(),
                || None,
                || Ok(Box::new(()) as Box<dyn std::any::Any + Send>),
            );
            renewer.set_running_id("m");
            std::fs::write(link.join("node-id"), "m").unwrap();
            std::fs::write(link.join("ca.pem"), &old.pem).unwrap();
            std::fs::write(link.join("url"), "wss://localhost:7443").unwrap();
            let place = crate::hub_record::Place {
                dir: state.clone(),
                ca_pem: old.pem.clone(),
                pin: Some(renewer.clone() as std::sync::Arc<dyn CertSource>),
            };
            let now = crate::grants::now_ms();
            crate::hub_record::offer(&place, &devices, &record(old, 1, 1, k), now).unwrap();
            let said = format!(
                "{:?}",
                crate::hub_record::offer(&place, &devices, takeover, now)
            );
            let pinned = std::fs::read_to_string(link.join("ca.pem")).unwrap();
            let _ = std::fs::remove_dir_all(&base);
            (said, pinned)
        }

        #[test]
        fn a_certificate_appended_to_a_signed_takeover_record_is_refused_and_never_trusted() {
            let (old, new, rogue) = (
                test_ca("old hub"),
                test_ca("new hub"),
                test_ca("someone else"),
            );
            let k = owner_key();
            let signed = record(&new, 2, 1, &k);
            // Control: the record as the owner signed it is pinned, its CA's hub is reached, the third CA's is not.
            let (said, pinned) = offered("control", &old, &k, &signed);
            assert!(said.starts_with("Ok(New"), "{said}");
            assert_eq!(pinned, new.pem);
            assert!(reaches(&pinned, &new));
            assert!(!reaches(&pinned, &rogue));
            // The same signed record with the third CA's certificate appended after the signature: refused, nothing pinned.
            let mut bundled = signed.clone();
            bundled.ca_cert_pem = format!("{}{}", new.pem, rogue.pem);
            let (said, pinned) = offered("case", &old, &k, &bundled);
            assert!(
                said.contains("HubRecordInvalid") && said.contains("ca_cert_pem"),
                "{said}"
            );
            assert_eq!(pinned, old.pem, "the link folder's CA moved");
            assert!(!reaches(&pinned, &rogue));
        }

        /// A folder that pinned such a bundle before the fix: the dial trusts its first certificate only (the one the owner signed), so
        /// the appended CA's hub is refused without the folder being pinned again.
        #[test]
        fn a_bundle_pinned_before_the_fix_trusts_only_its_first_certificate() {
            let (new, rogue) = (test_ca("new hub"), test_ca("someone else"));
            let bundle = format!("{}{}", new.pem, rogue.pem);
            assert!(reaches(&bundle, &new));
            assert!(!reaches(&bundle, &rogue));
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod budget_tests {
    use super::*;
    use tokio::time::Instant;

    #[test]
    fn rate_times_trip_plus_slack() {
        let ms = Duration::from_millis;
        assert_eq!(PreviewBudget::estimate(12500, ms(20), ms(40)), 49152);
        assert_eq!(PreviewBudget::estimate(250000, ms(20), ms(2)), 400000);
        assert_eq!(PreviewBudget::estimate(1000000, ms(80), ms(80)), 1375000);
    }

    #[test]
    fn shared_limit_and_replies() {
        let mut b = PreviewBudget::new();
        assert!(!b.active());
        b.typed = Some(Instant::now());
        assert!(b.active());
        for i in 1..=3u64 {
            assert!(b.fits(16384));
            b.sent += 16384;
            assert_eq!(b.ping().payload, (i * 16384).to_be_bytes());
        }
        assert!(!b.fits(1));
        for data in [&[][..], &[1, 2], &u64::MAX.to_be_bytes()] {
            b.pong(data);
            assert!(!b.fits(1));
        }
        b.pong(&16384u64.to_be_bytes());
        b.pong(&16384u64.to_be_bytes());
        assert!(b.fits(16384));
        assert!(!b.fits(16385));
        b.pong(&b.sent.to_be_bytes());
        assert!(b.pending.is_none());
        assert!(b.fits(49152));
    }

    #[test]
    fn typing_expires_and_late_probe_cannot_return_new_credit() {
        let mut b = PreviewBudget::new();
        b.typed = Some(Instant::now() - Duration::from_secs(3));
        b.sent = 49152;
        b.ping();
        assert!(!b.active());
        b.typed = Some(Instant::now());
        assert!(b.active());
        b.sent += 49152;
        b.ping();
        b.pong(&49152u64.to_be_bytes());
        assert!(!b.fits(1));
    }

    #[test]
    fn slow_reply_keeps_pacing_and_a_missing_reply_retries_after_a_pause() {
        let mut b = PreviewBudget::new();
        b.typed = Some(Instant::now());
        b.sent = 49152;
        b.ping();
        b.pending = Some(Instant::now() - Duration::from_secs(2));
        assert!(b.active());
        b.pong(&49152u64.to_be_bytes());
        assert!(b.fits(49152));
        b.sent += 49152;
        b.ping();
        b.pending = Some(Instant::now() - Duration::from_secs(5));
        assert!(!b.active());
        b.typed = Some(Instant::now());
        assert!(!b.active());

        b.retry = Some(Instant::now() - Duration::from_secs(1));
        b.typed = Some(Instant::now());
        assert!(b.active());
        assert!(b.fits(49152));
    }

    #[test]
    fn old_path_ages_out_and_only_a_long_pause_resets_estimates() {
        let mut b = PreviewBudget::new();
        let t = b.epoch;
        b.observe(t, Duration::from_millis(2));
        b.observe(t + Duration::from_secs(11), Duration::from_millis(80));
        assert_eq!(b.last_least, Duration::from_millis(2));
        b.observe(t + Duration::from_secs(22), Duration::from_millis(90));
        assert_eq!(b.least.min(b.last_least), Duration::from_millis(80));
        b.typed = Some(t - Duration::from_secs(3));
        assert!(!b.active());
        b.typed = Some(t);
        assert!(b.active());
        assert_eq!(b.least.min(b.last_least), Duration::from_millis(80));
        b.typed = Some(t - Duration::from_secs(11));
        assert!(!b.active());
        b.typed = Some(t);
        assert!(b.active());
        assert_eq!(b.least.min(b.last_least), Duration::MAX);
    }

    #[test]
    fn only_a_blocked_window_on_an_uncongested_trip_grows_quickly() {
        let mut b = PreviewBudget::new();
        b.observe(Instant::now(), Duration::from_millis(80));
        for (blocked, ms, multiple) in
            [(false, 80, 1), (true, 81, 2), (true, 110, 2), (true, 80, 2)]
        {
            b.held = blocked.then(|| (1, frame(1000, kinds::PREVIEW_DATA, vec![42])));
            b.sent += 16384;
            b.ping();
            b.sample = Some((b.sent, Instant::now() - Duration::from_millis(ms)));
            b.interval = None;
            b.pong(&b.sent.to_be_bytes());
            assert_eq!(b.window, PreviewBudget::LIMIT * multiple);
        }
        assert!(!b.starting);
    }

    #[test]
    fn held_preview_is_discarded_on_close_or_released_on_idle_tick() {
        tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap()
            .block_on(async {
                let (tx, mut rx) = tokio::sync::mpsc::channel(2);
                let mut live = std::collections::HashMap::new();
                for close in [true, false] {
                    let mut b = PreviewBudget::new();
                    b.sent = 49152;
                    b.typed = Some(Instant::now());
                    live.insert(1000, 1);
                    tx.send((1, frame(1000, kinds::PREVIEW_DATA, vec![42])))
                        .await
                        .unwrap();
                    assert!(b.next(&mut rx, &live, true).await.is_none());
                    assert!(b.probe_due());
                    b.ping();
                    assert!(!b.probe_due());
                    // Simulate the incoming close or a tick crossing the idle deadline.
                    b.typed = Some(Instant::now() - Duration::from_millis(1990));
                    tokio::select! {
                        _ = tokio::time::sleep(TICK) => {},
                        _ = b.next(&mut rx, &live, true) => panic!("data escaped budget"),
                    }
                    if close {
                        live.remove(&1000);
                        b.typed = Some(Instant::now());
                    }
                    let active = b.active();
                    assert_eq!(active, close);
                    let out = tokio::time::timeout(TICK, b.next(&mut rx, &live, active))
                        .await
                        .unwrap();
                    assert_eq!(out.map(|f| f.payload), (!close).then(|| vec![42]));
                    assert!(b.held.is_none());
                }
            });
    }
}
