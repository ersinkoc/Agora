//! User-signed grants for the commands a client sends through the hub (ADR-0041).
//!
//! A node whose policy has a `signed_commands` line refuses those commands when they arrive routed through the hub, unless
//! a live grant covers them. A grant is signed by a trusted device (the devices of ADR-0028) and verified here, so a hub
//! that forges one fails the check. Grants live in memory only: a restart ends them on purpose. Ordinary local commands bypass
//! the grant check. Reviewed Preview input checks its device signature and applicable grants on the local socket too (ADR-0153).
//!
//! A grant lasts only as long as the trust of the device that signed it (audit F270): when the trusted devices change (a device
//! removed, revoked, re-trusted, its limits narrowed), every live grant is checked again before the next command it would cover, and
//! one whose signer no longer vouches for it, in the same term of trust and within its limits, ends for good. An endorsed device's
//! grant also ends when the device's trust runs out.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard};

use agora_protocol::v1::{self, command_request::Command as Cmd};
use agora_protocol::{Error, ErrorCode};

use crate::approvals::{NodeApprovals, Term};
use crate::control::{agent_of_terminal, command_name};
use crate::device_trust::OwnerRefusal;

mod bound_input;
mod nonce;

use nonce::NonceStore;

/// A grant lasts at most this long after it is issued (8 hours).
pub const MAX_TTL_MS: u64 = 8 * 60 * 60 * 1000;
/// ADR-0156 slice 1 (t-2154): a quota group is taken only within this long of when the owner's device signed it, either way.
pub const QUOTA_GROUP_WINDOW_MS: u64 = 15 * 60 * 1000;
/// Slack for the clock difference between the signing device and this node.
const SKEW_MS: u64 = 60 * 1000;
/// ADR-0169 (t-6004 S4b-2): the most flow check run ids kept at once ([`Grants::spend_flow_run`]).
pub const FLOW_RUNS: usize = 16_384;
const MAX_LIVE: usize = 64;
const MAX_COMMANDS: usize = 32;
const SPENT_MEMORY: usize = 4096;

/// The exact bytes a device signs for a grant: a domain tag, then node id, grant id, scope, the commands joined by commas
/// and the expiry in decimal milliseconds, NUL-separated.
pub fn signed_message(
    node_id: &str,
    grant_id: &str,
    scope: &str,
    commands: &[String],
    expires_at_ms: u64,
) -> Vec<u8> {
    let mut m = b"agora-grant-v1".to_vec();
    for part in [
        node_id,
        grant_id,
        scope,
        &commands.join(","),
        &expires_at_ms.to_string(),
    ] {
        m.push(0);
        m.extend_from_slice(part.as_bytes());
    }
    m
}

/// Milliseconds since the Unix epoch (a clock before it counts as 0, which expires every grant).
pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// Which routed commands need a grant. Patterns are exact command names or a prefix ending in `*`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SignedCommands(pub Vec<String>);

pub(crate) fn matches(pattern: &str, name: &str) -> bool {
    match pattern.strip_suffix('*') {
        Some(prefix) => name.starts_with(prefix),
        None => pattern == name,
    }
}

impl SignedCommands {
    /// What a node with limited devices (`device.<id>.projects`, ADR-0049) needs signed when its owner wrote no `signed_commands`
    /// line: everything that changes something, so the device limits bind every such command and not only the ones the owner listed.
    pub fn team_default() -> Self {
        Self(
            [
                "agent.start",
                "agent.stop",
                "agent.prompt",
                "agent.set_mode",
                "agent.set_model",
                // ADR-0090: handled by this node; listed so a limited device's grant covers them (a MODE-category option is a mode
                // switch).
                "agent.set_config",
                "agent.cancel_turn",
                // ADR-0095: it claims a task and prompts an agent, like `agent.prompt`.
                "task.dispatch",
                "terminal.open",
                "terminal.input",
                "files.write",
                "worktree.create",
                "worktree.remove",
            ]
            .map(String::from)
            .to_vec(),
        )
    }

    /// Whether `name` needs a grant, as the gate asks it for a command whose target it does not know (the stricter reading: an
    /// `agent.prompt` is taken as one to a terminal agent). See [`Self::requires_as`].
    pub fn requires(&self, name: &str) -> bool {
        self.requires_as(name, TERMINAL_INPUT.contains(&name) || name == BOUND_PROMPT)
    }

    /// ADR-0041 Amendment A: whether `name` needs a grant, `typing` saying whether this command types into a terminal agent (the
    /// effect class [`TERMINAL_INPUT`]): a line that names any member of the class, or a pattern that matches one, gates every member.
    /// A command outside the class (an `agent.prompt` to an adapter agent) is gated by its own name.
    pub fn requires_as(&self, name: &str, typing: bool) -> bool {
        self.0.iter().any(|p| covers(p, name, typing))
    }

    /// The commands the line gates, as `agora doctor` and a grant list show them: its own patterns, then the members of the effect class
    /// that it gates without naming them.
    pub fn shown(&self) -> Vec<String> {
        let mut out = self.0.clone();
        if TERMINAL_INPUT.iter().any(|m| self.requires_as(m, true)) {
            for m in TERMINAL_INPUT {
                if !self.0.iter().any(|p| matches(p, m)) {
                    out.push(m.to_string());
                }
            }
        }
        out
    }
}

/// ADR-0041 Amendment A: the commands that type into a terminal agent, one effect however it is carried: `terminal.input` writes to its
/// terminal, `agent.prompt` types its text and Enter there (to a terminal agent; one to an adapter agent goes through its adapter's
/// protocol and is not in the class), and `task.dispatch` pastes its prompt there the same way.
/// ADR-0199: `agent.attach` writes a file, so a typing grant also covers an upload for a chat agent.
pub const TERMINAL_INPUT: [&str; 4] = [
    "terminal.input",
    "agent.prompt",
    "task.dispatch",
    "agent.attach",
];
const BOUND_PROMPT: &str = "agent.prompt_bound";

/// Whether `pattern` (from a `signed_commands` line or a grant's commands) covers `name`: by its own name, or, when the command types
/// into a terminal agent (`typing`), by any member of [`TERMINAL_INPUT`]. ADR-0153 also accepts the existing prompt policy name for
/// bound input to an adapter.
fn covers(pattern: &str, name: &str, typing: bool) -> bool {
    matches(pattern, name)
        || if typing {
            TERMINAL_INPUT.iter().any(|m| matches(pattern, m))
        } else {
            name == BOUND_PROMPT && matches(pattern, "agent.prompt")
        }
}

#[derive(Default)]
struct State {
    live: Vec<Live>,
    spent: VecDeque<String>,
}

/// A live grant, with what it takes to check again that its signer still vouches for it (audit F270).
#[derive(Clone)]
struct Live {
    info: v1::GrantInfo,
    deadline: crate::until::Until,
    signature: Vec<u8>,
    /// The signer's term of trust when the grant was made: a later term (the device removed and trusted again) does not carry it.
    since: Option<u64>,
    /// When the signer's trust ends by itself (an endorsed device), as last checked.
    until: Option<u64>,
    /// The trust generation it was last checked under ([`NodeApprovals::trust_generation`]).
    checked: u64,
}

impl Live {
    /// Still to be checked against the trust held at `generation`: the trust changed since, or the signer's term ran out.
    fn stale(&self, generation: u64, now_ms: u64) -> bool {
        self.checked < generation || self.until.is_some_and(|u| now_ms >= u)
    }
}

type Resolver = Box<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// What a directory action lands in, for a device limited to some projects (ADR-0049, ADR-0052, ADR-0053).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place<'a> {
    /// A folder path as the request names it, or for `directory.inspect` also a registered project's id or name.
    Folder(&'a str),
    /// The node's own id of an agent (`agent.resume`).
    Agent(&'a str),
    /// ADR-0171 (t-5890 step 3): the real path of a folder the node has open (a new folder's or a clone's parent), as its handle
    /// says; placed as it is, never resolved again, so a link swapped in after the request's check cannot move it.
    Opened(&'a std::path::Path),
}

/// The project a [`Place`] belongs to by the node's own records (never by what the request or the folder claims), or `None` when
/// the node does not know it as part of any project.
pub type PlaceResolver = Box<dyn Fn(Place<'_>) -> Option<String> + Send + Sync>;

/// Refusal to record a signed action's nonce.
#[derive(Debug, PartialEq, Eq)]
enum NonceSpendError {
    Used,
    Unavailable,
}

pub struct Grants {
    node_id: String,
    approvals: Arc<NodeApprovals>,
    /// t-3740: swapped when the policy file's `signed_commands` line changes ([`Self::follow_policy`]).
    policy: Mutex<SignedCommands>,
    /// t-3740: the policy file this node follows for its `signed_commands` line, and what it read there.
    policy_file: Option<(std::path::PathBuf, Mutex<PolicyRead>)>,
    /// ADR-0041 Amendment C (t-3922): how typing is gated by the set in force, set with it ([`Self::typing`]). Unset: not known (a
    /// node built without [`Self::with_typing`] that has not applied a policy text yet).
    typing: Mutex<Option<crate::typing::Typing>>,
    state: Mutex<State>,
    directory_nonces: NonceStore,
    preview_status_nonces: NonceStore,
    /// ADR-0169 decision 4 (t-6004 S4b-2): the run ids of flow checks taken here, a budget of their own, so a flow's checks never
    /// fill the store the owner's signed actions need.
    flow_run_nonces: NonceStore,
    /// Agent id to project id, for grants scoped to a project.
    project_of: Mutex<Option<Resolver>>,
    /// What each trusted device may sign (ADR-0049).
    limits: Arc<crate::limits::DeviceLimits>,
    /// Which project a directory action lands in, for limited devices. Unset: a limited device can take no directory action.
    places: Mutex<Option<PlaceResolver>>,
    /// #1133: whether a start of a kind must be signed (the node's loaded manifests say). Unset: every `registry-*` kind.
    signed_starts: Mutex<Option<KindCheck>>,
    /// ADR-0041 Amendment A: whether an agent (the node's own id) runs behind an adapter, so a prompt to it does not type into a terminal.
    /// Unset: every agent is taken as a terminal agent (the stricter reading).
    adapter_agent: Mutex<Option<KindCheck>>,
    /// t-3777 (agora-ac): whether a live standing grant for another machine's starts (ADR-0119) holds a grant id. Unset: none does.
    remote_grant: Mutex<Option<KindCheck>>,
    /// ADR-0149 (t-832 F1): the trusted-devices file, whose owner marks (ADR-0086 step 2) say which devices are the owner's own.
    /// Unset: no device is, and the default login is refused to every one.
    owner_file: Option<std::path::PathBuf>,
}

/// t-3740: what [`Grants::follow_policy`] read in the policy file: the text whose set is in force, and a text that would ungate
/// something, waiting to be read the same once more.
#[derive(Default)]
struct PolicyRead {
    applied: Option<String>,
    pending: Option<String>,
}

/// Whether something holds for an agent kind, by the node's own manifests.
pub type KindCheck = Box<dyn Fn(&str) -> bool + Send + Sync>;

/// What a command is about, as far as a grant's scope can tell.
#[derive(Default)]
struct Subject {
    agent: Option<String>,
    project: Option<String>,
}

fn subject(c: &Cmd) -> Subject {
    let mut s = Subject::default();
    match c {
        Cmd::AgentStart(a) => s.project = Some(a.project_id.clone()),
        Cmd::AgentStop(a) => s.agent = Some(a.agent_id.clone()),
        Cmd::AgentAttach(a) => s.agent = Some(a.agent_id.clone()),
        Cmd::AgentImageRead(a) => s.agent = Some(a.agent_id.clone()),
        Cmd::AgentPrompt(a) => s.agent = Some(a.agent_id.clone()),
        Cmd::AgentPromptBound(a) => s.agent = Some(a.agent_id.clone()),
        Cmd::AgentSetMode(a) => s.agent = Some(a.agent_id.clone()),
        Cmd::AgentSetModel(a) => s.agent = Some(a.agent_id.clone()),
        Cmd::AgentSetConfig(a) => s.agent = Some(a.agent_id.clone()),
        Cmd::AgentCancelTurn(a) => s.agent = Some(a.agent_id.clone()),
        // ADR-0095: the agent, so a project grant is matched against the agent's real project, never the command's `project_id`.
        Cmd::TaskDispatch(a) => s.agent = Some(a.agent_id.clone()),
        Cmd::DeliverTaskAcceptanceNotice(n) => s.agent = Some(n.agent_id.clone()),
        // ADR-0108: the hub passes the person's forget on with the node's own id of the agent; an agent grant covers it.
        Cmd::AgentForget(a) => s.agent = Some(a.agent_id.clone()),
        Cmd::TerminalInput(t) => {
            s.agent = agent_of_terminal(&t.terminal_id).map(|a| a.as_str().to_string());
        }
        Cmd::TerminalResize(t) => {
            s.agent = agent_of_terminal(&t.terminal_id).map(|a| a.as_str().to_string());
        }
        // Watching names its agent, so a grant for that agent (or its project) covers it, as it covers typing into it.
        Cmd::TerminalSubscribe(t) => {
            s.agent = agent_of_terminal(&t.terminal_id).map(|a| a.as_str().to_string());
        }
        Cmd::ChatSubscribe(c) => s.agent = Some(c.agent_id.clone()),
        Cmd::ChatHistory(c) => s.agent = Some(c.agent_id.clone()),
        Cmd::ChatEarlierHistory(c) => s.agent = Some(c.agent_id.clone()),
        Cmd::TaskAnchorConversationRead(c) => s.agent = Some(c.agent_id.clone()),
        Cmd::LocalTaskReviewDecide(c) => s.project = Some(c.project_id.clone()),
        // ADR-0163 (t-6186): the owner's edit of a card on this node's own board is that project's.
        Cmd::BoardEdit(c) => s.project = Some(c.project_id.clone()),
        // ADR-0163 (t-6381): so is a read of a card there.
        Cmd::TaskRead(c) => s.project = Some(c.project_id.clone()),
        Cmd::BoardJoinV2(c) => s.project = Some(c.project_id.clone()),
        Cmd::BoardJoinCommit(c) => s.project = Some(c.project_id.clone()),
        // Commands about a worktree or a new terminal name no agent: only a `node` grant covers them.
        _ => {}
    }
    s
}

fn valid_scope(scope: &str) -> bool {
    scope == "node"
        || scope
            .strip_prefix("agent:")
            .or_else(|| scope.strip_prefix("project:"))
            .is_some_and(|id| !id.is_empty() && id.len() <= 128 && !id.contains('\0'))
}

fn invalid(field: &str) -> Error {
    Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field)
}

impl Grants {
    /// The node these grants are for.
    pub(crate) fn node_id(&self) -> &str {
        &self.node_id
    }

    pub fn new(node_id: &str, approvals: Arc<NodeApprovals>, policy: SignedCommands) -> Self {
        Self {
            node_id: node_id.to_string(),
            approvals,
            policy: Mutex::new(policy),
            policy_file: None,
            typing: Mutex::new(None),
            state: Mutex::new(State::default()),
            directory_nonces: NonceStore::default(),
            preview_status_nonces: NonceStore::default(),
            flow_run_nonces: NonceStore::default(),
            project_of: Mutex::new(None),
            limits: Arc::new(crate::limits::DeviceLimits::default()),
            places: Mutex::new(None),
            signed_starts: Mutex::new(None),
            adapter_agent: Mutex::new(None),
            remote_grant: Mutex::new(None),
            owner_file: None,
        }
    }

    /// ADR-0149 (t-832 F1): which devices are the owner's own, by the owner marks beside `trusted_devices` (read at each query, so
    /// as trusted now).
    #[must_use]
    pub fn with_owner_file(mut self, trusted_devices: std::path::PathBuf) -> Self {
        self.owner_file = Some(trusted_devices);
        self
    }

    /// Whether `device` is one of the owner's own devices with the key it is trusted with now (ADR-0086 step 2's mark); never without
    /// the trusted-devices file.
    pub(crate) fn is_owner_device(&self, device: &str) -> bool {
        self.owner_file.as_deref().is_some_and(|file| {
            let (entries, _) = crate::device_trust::read_entries(file);
            entries
                .iter()
                .find(|e| e.id == device)
                .is_some_and(|e| crate::device_trust::is_owner(file, e))
        })
    }

    /// Tells grants which project a folder or an agent belongs to, so a device limited to some projects can take directory actions
    /// inside them.
    /// #1133: how to tell a kind whose start must be signed (`crate::manifests::needs_signed_start` over the node's kinds).
    pub fn set_signed_start_check(&self, f: KindCheck) {
        *self.signed_starts.lock().unwrap_or_else(|e| e.into_inner()) = Some(f);
    }

    /// #1133 ("startable, but always signed"): whether a start of `kind` that reaches the node through the hub must carry a person's
    /// device signature (a routed `AgentLaunch`), so that an unsigned `AgentStart` of it is refused whatever `signed_commands` says.
    /// Without a check set, every registry kind (`registry-*`) does: the stricter reading.
    pub fn start_needs_signature(&self, kind: &str) -> bool {
        match &*self.signed_starts.lock().unwrap_or_else(|e| e.into_inner()) {
            Some(f) => f(kind),
            None => kind.starts_with(crate::manifests::REGISTRY_PREFIX),
        }
    }

    /// ADR-0041 Amendment A: how to tell an agent that runs behind an adapter (its prompts go through its adapter's protocol, not a
    /// terminal).
    pub fn set_adapter_check(&self, f: KindCheck) {
        *self.adapter_agent.lock().unwrap_or_else(|e| e.into_inner()) = Some(f);
    }

    /// t-3777 (agora-ac): how to tell a grant id a live standing grant for another machine's starts holds (the spawner's,
    /// `crate::spawn::Spawner::holds_remote_grant`).
    pub fn set_remote_grant_check(&self, f: KindCheck) {
        *self.remote_grant.lock().unwrap_or_else(|e| e.into_inner()) = Some(f);
    }

    /// Whether `id` is a live helper grant's (an approval id) or a live standing grant's for another machine's starts: a typing or
    /// command grant never takes it, so ending one never ends the other.
    fn id_held_elsewhere(&self, id: &str) -> bool {
        self.approvals.helper_grants().iter().any(|h| h.id == id)
            || self
                .remote_grant
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
                .is_some_and(|held| held(id))
    }

    /// ADR-0041 Amendment A: whether this command types into a terminal agent ([`TERMINAL_INPUT`]); an `agent.prompt` to an agent known
    /// to run behind an adapter does not.
    fn types_into_terminal(&self, name: &str, agent: Option<&str>) -> bool {
        if !matches!(name, "agent.prompt" | BOUND_PROMPT) {
            return TERMINAL_INPUT.contains(&name);
        }
        let guard = self.adapter_agent.lock().unwrap_or_else(|e| e.into_inner());
        !matches!((guard.as_ref(), agent), (Some(f), Some(a)) if f(a))
    }

    pub fn set_place_resolver(&self, f: PlaceResolver) {
        *self.places.lock().unwrap_or_else(|e| e.into_inner()) = Some(f);
    }

    /// May a device limited to some projects take this directory action? Only inside a project it may act in, judged by the node's
    /// own records of where that project is: a folder the node already knows for that project (a registered checkout, or a folder an
    /// agent of that project was launched in) or a folder inside one; for a launch also the project the request was signed for, which
    /// the launch itself then checks against the folder's identity. Never a new identity (`create_project_id`), never a changed one
    /// (`accept_identity_change`), never the home folder or a folder the node knows for no project or for another project.
    fn limited_directory_allowed(&self, device: &str, c: &Cmd) -> bool {
        let guard = self.places.lock().unwrap_or_else(|e| e.into_inner());
        let Some(place_of) = guard.as_ref() else {
            return false;
        };
        let (place, signed_project) = match c {
            Cmd::DirectoryInspect(d) if !d.create_project_id => (Place::Folder(&d.path), None),
            Cmd::DirectoryList(d) if !d.path.is_empty() => (Place::Folder(&d.path), None),
            Cmd::AgentLaunch(a) if !a.accept_identity_change => {
                (Place::Folder(&a.path), Some(a.project_id.as_str()))
            }
            Cmd::AgentResume(a) => (Place::Agent(&a.agent_id), None),
            // ADR-0171: a new folder or a clone goes into a folder of one of the device's projects.
            Cmd::FolderCreate(f) => (Place::Folder(&f.parent), None),
            Cmd::RepoClone(r) => (Place::Folder(&r.parent), None),
            _ => return false,
        };
        let Some(project) = place_of(place) else {
            return false;
        };
        // ADR-0115: signed for the folder's id in an older spelling is the same project.
        signed_project.is_none_or(|p| agora_core::same_project(p, &project))
            && self.limits.allows_project(device, &project)
    }

    pub fn with_directory_nonce_file(mut self, path: std::path::PathBuf) -> Self {
        let mut status_path = path.as_os_str().to_os_string();
        status_path.push(".preview-status");
        self.preview_status_nonces.set_file(status_path.into());
        let mut runs_path = path.as_os_str().to_os_string();
        runs_path.push(".flow-runs");
        self.flow_run_nonces.set_file(runs_path.into());
        self.directory_nonces.set_file(path);
        self
    }

    /// Directory actions are always exact-path, short-lived, owner-signed and single-use on the routed path.
    pub fn directory_action(&self, c: &Cmd, now: u64) -> Result<(), Error> {
        let (launch_options, confirmed): (&[String], &[String]) = match c {
            Cmd::AgentLaunch(a) => (&a.launch_options, &a.confirmed_launch_options),
            _ => (&[], &[]),
        };
        // ADR-0066: the settings, in the order the request carries them (the order that was signed).
        let settings: Vec<(String, String)> = match c {
            Cmd::AgentLaunch(a) => a
                .settings
                .iter()
                .map(|st| (st.id.clone(), st.value.clone()))
                .collect(),
            _ => Vec::new(),
        };
        // ADR-0134 decision 4 (M3.10): the account a launch chose (an id or `none`), signed with it.
        let account = match c {
            Cmd::AgentLaunch(a) => a.account_id.as_str(),
            _ => "",
        };
        // ADR-0154: the earlier conversation a launch picked (the tool's own id), signed with it.
        let session = match c {
            Cmd::AgentLaunch(a) => a.resume_session_id.as_str(),
            _ => "",
        };
        let (auth, op, path, kind, project, option, identity_change) = match c {
            Cmd::DirectoryInspect(d) => (
                d.authorization.as_ref(),
                "inspect",
                d.path.as_str(),
                "",
                "",
                d.create_project_id,
                false,
            ),
            Cmd::DirectoryList(d) => (
                d.authorization.as_ref(),
                "list",
                d.path.as_str(),
                "",
                "",
                false,
                false,
            ),
            Cmd::AgentLaunch(a) => (
                a.authorization.as_ref(),
                "launch",
                a.path.as_str(),
                a.kind.as_str(),
                a.project_id.as_str(),
                a.separate_worktree,
                a.accept_identity_change,
            ),
            // ADR-0060: the agent id stands in the path field; the node takes its folder, kind and project from its own ledger.
            Cmd::AgentResume(a) => (
                a.authorization.as_ref(),
                "resume",
                a.agent_id.as_str(),
                "",
                "",
                a.new_session,
                false,
            ),
            _ => return Ok(()),
        };
        let bad =
            || Error::new(ErrorCode::ApprovalSignatureInvalid).with("approval_id", "directory");
        let a = auth.ok_or_else(bad)?;
        if [path, kind, project, a.nonce.as_str(), a.device_id.as_str()]
            .iter()
            .any(|s| s.contains('\0') || s.len() > 4096)
            // The lists are signed length-prefixed, so their contents cannot be confused; the node checks each id afterwards
            // (`agent.option_invalid`). Only their size is bounded here.
            || launch_options.len() > 16
            || confirmed.len() > 16
            || launch_options.iter().chain(confirmed).any(|o| o.len() > 64)
            || settings.len() > agora_adapters::manifest::MAX_LAUNCH_SETTINGS
            || settings
                .iter()
                .any(|(id, value)| id.len() > 64 || value.len() > 128)
            || account.len() > 64
            || account.contains('\0')
            // ADR-0154: the fields are NUL-joined, so a session id that could shift them is refused before the message is built.
            || session.len() > 128
            || session.contains('\0')
            || a.nonce.len() != 32
            || !a.nonce.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(bad());
        }
        // ADR-0059: chosen launch options are signed too, under their own domain (a hub can neither add nor remove one).
        // ADR-0066: chosen settings too, under a domain of their own: a launch with settings verifies only over `directory-action-v4`.
        // ADR-0134 decision 4 (M3.10): a launch that chose an account verifies only over `directory-action-v5`.
        // ADR-0154: one that picked an earlier conversation only over `directory-action-v6` (with the account as sent, maybe empty).
        let msg = if !session.is_empty() {
            crate::directory::launch_signed_message_v6(
                &self.node_id,
                path,
                kind,
                project,
                option,
                identity_change,
                launch_options,
                confirmed,
                &settings,
                account,
                session,
                &a.nonce,
                a.expires_at_ms,
            )
        } else if !account.is_empty() {
            crate::directory::launch_signed_message_v5(
                &self.node_id,
                path,
                kind,
                project,
                option,
                identity_change,
                launch_options,
                confirmed,
                &settings,
                account,
                &a.nonce,
                a.expires_at_ms,
            )
        } else if !settings.is_empty() {
            crate::directory::launch_signed_message_v4(
                &self.node_id,
                path,
                kind,
                project,
                option,
                identity_change,
                launch_options,
                confirmed,
                &settings,
                &a.nonce,
                a.expires_at_ms,
            )
        } else if launch_options.is_empty() && confirmed.is_empty() {
            crate::directory::signed_message(
                &self.node_id,
                op,
                path,
                kind,
                project,
                option,
                identity_change,
                &a.nonce,
                a.expires_at_ms,
            )
        } else {
            crate::directory::launch_signed_message(
                &self.node_id,
                path,
                kind,
                project,
                option,
                identity_change,
                launch_options,
                confirmed,
                &a.nonce,
                a.expires_at_ms,
            )
        };
        // t-2937: a signature outside its time window (a clock far off) is told it ran out, but only to a device this node trusts: an
        // untrusted device or a bad signature still reads as `approval.signature_invalid`. Judged with the check that is not a use
        // (review F1): a verified signature renews an endorsed device's trust (ADR-0061), so an old request a hub replays must
        // never count as one. The trust file is read first, so a device the owner just removed reads as untrusted.
        if a.expires_at_ms <= now || a.expires_at_ms > now.saturating_add(5 * 60 * 1000) {
            self.approvals.trust_generation();
            return Err(
                if self
                    .approvals
                    .vouches(&a.device_id, &msg, &a.signature)
                    .is_some()
                {
                    Error::new(ErrorCode::ApprovalExpired).with("approval_id", "directory")
                } else {
                    bad()
                },
            );
        }
        if !self
            .approvals
            .check_device(&a.device_id, &msg, &a.signature)
        {
            return Err(bad());
        }
        // ADR-0134 decision 4 and K17: an account (or `none`) needs an unlimited device marked as the owner's own.
        let owners = || !self.limits.is_limited(&a.device_id) && self.is_owner_device(&a.device_id);
        if !account.is_empty() && !owners() {
            return Err(Error::new(ErrorCode::AuthForbidden).with("action", "accounts"));
        }
        // ADR-0154: so does an earlier conversation (its list is the owner's alone).
        if !session.is_empty() && !owners() {
            return Err(Error::new(ErrorCode::AuthForbidden).with("action", "sessions"));
        }
        // Checked after the signature, so only a device this node trusts learns whether a folder lies in its projects.
        if self.limits.is_limited(&a.device_id) && !self.limited_directory_allowed(&a.device_id, c)
        {
            return Err(Error::new(ErrorCode::AuthForbidden).with("action", "directory"));
        }
        self.spend_nonce(&a.device_id, &a.nonce, a.expires_at_ms, now)
            .map_err(|_| bad())?;
        self.approvals.renew_use(&a.device_id);
        Ok(())
    }

    /// ADR-0171: checks a `FolderCreate` or `RepoClone` the hub routed here: a device this node trusts signed exactly it
    /// (`folder-create-v1`: this node, the parent and the name; `repo-clone-v1`: this node, the address as sent, the parent, the name,
    /// the branch and the submodule choice; then the nonce and the expiry), at most five minutes ahead, with a nonce never used (the
    /// directory actions' cache). A device limited to some projects may act only inside a folder of one of them, judged by the node's own
    /// records as for a directory action. A grant never stands in for the signature. Other commands pass.
    pub fn folder_action(&self, c: &Cmd, now: u64) -> Result<(), Error> {
        let (auth, msg) = match c {
            Cmd::FolderCreate(f) => (
                f.authorization.as_ref(),
                agora_protocol::repo_clone::folder_create_message(
                    &self.node_id,
                    &f.parent,
                    &f.name,
                    f.authorization.as_ref().map_or("", |a| a.nonce.as_str()),
                    f.authorization.as_ref().map_or(0, |a| a.expires_at_ms),
                ),
            ),
            Cmd::RepoClone(r) => (
                r.authorization.as_ref(),
                agora_protocol::repo_clone::repo_clone_message(
                    &agora_protocol::repo_clone::CloneRequest {
                        node_id: &self.node_id,
                        address: &r.address,
                        parent: &r.parent,
                        name: &r.name,
                        branch: &r.branch,
                        submodules: r.submodules,
                    },
                    r.authorization.as_ref().map_or("", |a| a.nonce.as_str()),
                    r.authorization.as_ref().map_or(0, |a| a.expires_at_ms),
                ),
            ),
            _ => return Ok(()),
        };
        let bad =
            || Error::new(ErrorCode::ApprovalSignatureInvalid).with("approval_id", "directory");
        let a = auth.ok_or_else(bad)?;
        if a.device_id.is_empty()
            || a.device_id.len() > 4096
            || a.device_id.contains('\0')
            || a.nonce.len() != 32
            || !a.nonce.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(bad());
        }
        if a.expires_at_ms <= now || a.expires_at_ms > now.saturating_add(5 * 60 * 1000) {
            self.approvals.trust_generation();
            return Err(
                if self
                    .approvals
                    .vouches(&a.device_id, &msg, &a.signature)
                    .is_some()
                {
                    Error::new(ErrorCode::ApprovalExpired).with("approval_id", "directory")
                } else {
                    bad()
                },
            );
        }
        if !self
            .approvals
            .check_device(&a.device_id, &msg, &a.signature)
        {
            return Err(bad());
        }
        // Checked after the signature, so only a device this node trusts learns whether a folder lies in its projects.
        if self.limits.is_limited(&a.device_id) && !self.limited_directory_allowed(&a.device_id, c)
        {
            return Err(Error::new(ErrorCode::AuthForbidden).with("action", "directory"));
        }
        self.spend_nonce(&a.device_id, &a.nonce, a.expires_at_ms, now)
            .map_err(|_| bad())?;
        self.approvals.renew_use(&a.device_id);
        Ok(())
    }

    /// ADR-0210 section 8: checks an `AgentsPause` or `AgentsResume` the hub routed here: a device this node trusts signed exactly it for
    /// this node, at most five minutes ahead, with a nonce never used (the directory actions' cache). A device limited to some projects
    /// must name one of them; the whole machine is not its, and neither is the setting for every later pause of it. A request this node would refuse whoever signed it is refused before its
    /// nonce is spent. A grant never stands in for the signature. Other commands pass.
    pub fn pause_action(&self, c: &Cmd, now: u64) -> Result<(), Error> {
        let bad = || Error::new(ErrorCode::ApprovalSignatureInvalid).with("approval_id", "pause");
        let (auth, project) = match c {
            Cmd::AgentsPause(p) => (&p.authorization, &p.project_id),
            Cmd::AgentsResume(r) => (&r.authorization, &r.project_id),
            _ => return Ok(()),
        };
        let a = auth.as_ref().ok_or_else(bad)?;
        if a.device_id.is_empty()
            || a.device_id.len() > 4096
            || a.device_id.contains('\0')
            || a.nonce.len() != 32
            || !a.nonce.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(bad());
        }
        use agora_protocol::pause::{pause_message, resume_message, PauseRequest};
        let msg = match c {
            Cmd::AgentsPause(p) => {
                let sha = |text: &str| {
                    let hash = ring::digest::digest(&ring::digest::SHA256, text.as_bytes());
                    <[u8; 32]>::try_from(hash.as_ref()).map_err(|_| bad())
                };
                pause_message(
                    &PauseRequest {
                        node_id: &self.node_id,
                        pause_id: &p.pause_id,
                        project_id: &p.project_id,
                        message_sha256: &sha(&p.message)?,
                        off_message_sha256: &sha(&p.off_message)?,
                        wait_ms: p.wait_ms,
                        after_restart: v1::AgentsPauseAfterRestart::try_from(p.after_restart)
                            .map_err(|_| bad())?,
                        save_setting: p.save_setting,
                    },
                    &a.nonce,
                    a.expires_at_ms,
                )
            }
            Cmd::AgentsResume(r) => resume_message(
                &self.node_id,
                &r.pause_id,
                &r.project_id,
                &a.nonce,
                a.expires_at_ms,
            ),
            _ => return Ok(()),
        };
        if a.expires_at_ms <= now || a.expires_at_ms > now.saturating_add(5 * 60 * 1000) {
            self.approvals.trust_generation();
            let vouched = self.approvals.vouches(&a.device_id, &msg, &a.signature);
            return Err(if vouched.is_some() {
                Error::new(ErrorCode::ApprovalExpired).with("approval_id", "pause")
            } else {
                bad()
            });
        }
        if !self
            .approvals
            .check_device(&a.device_id, &msg, &a.signature)
        {
            return Err(bad());
        }
        // After the signature, so only a device this node trusts learns that it is limited, or what is wrong with its request.
        let for_the_machine = matches!(c, Cmd::AgentsPause(p) if p.save_setting);
        if self.limits.is_limited(&a.device_id)
            && (for_the_machine
                || project.is_empty()
                || !self.limits.allows_project(&a.device_id, project))
        {
            return Err(Error::new(ErrorCode::AuthForbidden).with("action", "pause"));
        }
        match c {
            Cmd::AgentsPause(p) => drop(crate::control::pausing::check_pause(p)?),
            Cmd::AgentsResume(r) if !r.pause_id.is_empty() => {
                crate::control::pausing::check_id(&r.pause_id)?;
            }
            _ => {}
        }
        self.spend_nonce(&a.device_id, &a.nonce, a.expires_at_ms, now)
            .map_err(|_| bad())?;
        self.approvals.renew_use(&a.device_id);
        Ok(())
    }

    /// ADR-0172 decisions 3 and 4: checks a `ProjectGitHubConnect` the hub routed here: a device this node trusts, and not one the
    /// owner limited to some projects (binding a project's GitHub is the owner's), signed exactly it (`project-github-connect-v1`:
    /// this node, the project, the repository, then the nonce and the expiry), at most five minutes ahead, with a nonce never used (the
    /// directory actions' cache). A grant never stands in for the signature. Other commands pass.
    pub fn github_connect_action(&self, c: &Cmd, now: u64) -> Result<(), Error> {
        let Cmd::ProjectGithubConnect(g) = c else {
            return Ok(());
        };
        let msg = agora_protocol::github_connect::project_github_connect_message(
            &self.node_id,
            &g.project_id,
            &g.repository,
            g.authorization.as_ref().map_or("", |a| a.nonce.as_str()),
            g.authorization.as_ref().map_or(0, |a| a.expires_at_ms),
        );
        let bad = || Error::new(ErrorCode::ApprovalSignatureInvalid).with("approval_id", "github");
        let a = g.authorization.as_ref().ok_or_else(bad)?;
        if a.device_id.is_empty()
            || a.device_id.len() > 4096
            || a.device_id.contains('\0')
            || a.nonce.len() != 32
            || !a.nonce.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(bad());
        }
        if a.expires_at_ms <= now || a.expires_at_ms > now.saturating_add(5 * 60 * 1000) {
            self.approvals.trust_generation();
            return Err(
                if self
                    .approvals
                    .vouches(&a.device_id, &msg, &a.signature)
                    .is_some()
                {
                    Error::new(ErrorCode::ApprovalExpired).with("approval_id", "github")
                } else {
                    bad()
                },
            );
        }
        if !self
            .approvals
            .check_device(&a.device_id, &msg, &a.signature)
        {
            return Err(bad());
        }
        // Checked after the signature, so only a device this node trusts learns that it is limited.
        if self.limits.is_limited(&a.device_id) {
            return Err(Error::new(ErrorCode::AuthForbidden).with("action", "github"));
        }
        self.spend_nonce(&a.device_id, &a.nonce, a.expires_at_ms, now)
            .map_err(|_| bad())?;
        self.approvals.renew_use(&a.device_id);
        Ok(())
    }

    /// ADR-0171 decision 5 (t-5890 step 3): the second look at a new folder's or a clone's parent, once the node has it open: a
    /// request signed by a device limited to some projects ([`Self::folder_action`] verified it on the hub's path) acts only when the
    /// folder its handle really holds is in one of them. The first look placed the folder as the request spelled it; an agent of the
    /// project can swap a link in between, so this one is what decides. A request with no signer (the local socket, the owner) or one
    /// from a device limited to nothing passes.
    pub fn opened_folder_allowed(
        &self,
        authorization: Option<&v1::DirectoryAuthorization>,
        real: &std::path::Path,
    ) -> Result<(), Error> {
        let Some(device) = authorization
            .map(|a| a.device_id.as_str())
            .filter(|d| !d.is_empty())
        else {
            return Ok(());
        };
        if !self.limits.is_limited(device) {
            return Ok(());
        }
        let guard = self.places.lock().unwrap_or_else(|e| e.into_inner());
        let allowed = guard
            .as_ref()
            .and_then(|place_of| place_of(Place::Opened(real)))
            .is_some_and(|project| self.limits.allows_project(device, &project));
        if allowed {
            Ok(())
        } else {
            Err(Error::new(ErrorCode::AuthForbidden).with("action", "directory"))
        }
    }

    /// ADR-0134 decision 4 (M3.10): checks an `AgentAccounts` the hub routed here: a device this node trusts signed exactly it (over
    /// `directory-action-v1` with the operation `accounts` and the kind), unexpired and at most 5 minutes ahead, with a new nonce. The
    /// accounts are the owner's, so a device the owner limited to some projects, or one not marked as the owner's own (K17), is refused
    /// (`auth.forbidden`, `action: accounts`). A grant never stands in for the signature.
    pub fn accounts_action(&self, q: &v1::AgentAccounts, now: u64) -> Result<(), Error> {
        self.account_query("accounts", "", &q.kind, q.authorization.as_ref(), now)
    }

    /// ADR-0154: checks an `AgentSessions`, in the node's command handler for every path (the hub's and the local socket's alike),
    /// as [`Self::accounts_action`] does (an unlimited device marked as the owner's own, `auth.forbidden {action: sessions}`
    /// otherwise), signed over `directory-action-v1` with the operation `sessions`, the folder in the path field and the kind. The account the request names is not signed: every account is the owner's, and the node
    /// lists only within the one named. A grant never stands in for the signature.
    pub fn sessions_action(&self, q: &v1::AgentSessions, now: u64) -> Result<(), Error> {
        if q.account_id.len() > 64 || q.account_id.contains('\0') {
            return Err(
                Error::new(ErrorCode::ApprovalSignatureInvalid).with("approval_id", "sessions")
            );
        }
        self.account_query("sessions", &q.path, &q.kind, q.authorization.as_ref(), now)
    }

    /// ADR-0182. A grant cannot substitute for either the signed item or the owner's launch decision.
    pub(crate) fn prompt_launch_action(
        &self,
        a: &v1::AgentLaunch,
        revision: &str,
        now: u64,
    ) -> Result<(), Error> {
        let settings = a
            .settings
            .iter()
            .flat_map(|s| [s.id.clone(), s.value.clone()])
            .collect::<Vec<_>>();
        let data = crate::directory::signed_list(&[
            a.project_id.clone(),
            a.kind.clone(),
            u8::from(a.separate_worktree).to_string(),
            u8::from(a.accept_identity_change).to_string(),
            crate::directory::signed_list(&a.launch_options),
            crate::directory::signed_list(&a.confirmed_launch_options),
            crate::directory::signed_list(&settings),
            a.account_id.clone(),
            a.resume_session_id.clone(),
            revision.to_string(),
        ]);
        let hash = ring::digest::digest(&ring::digest::SHA256, data.as_bytes());
        self.account_query(
            "prompt_launch",
            &a.path,
            &crate::device_trust::hex(hash.as_ref()),
            a.authorization.as_ref(),
            now,
        )
    }

    /// ADR-0179. Bind the complete plan and explicit choice to an owner signature.
    pub fn restart_action(&self, q: &v1::AgentRestart, now: u64) -> Result<(), Error> {
        let Some(p) = &q.plan else {
            return self.account_query(
                "restart_plan",
                &q.agent_id,
                "plan",
                q.authorization.as_ref(),
                now,
            );
        };
        self.account_query(
            "restart",
            &q.agent_id,
            &Self::restart_digest(p, q.new_session, None),
            q.authorization.as_ref(),
            now,
        )
    }

    pub(crate) fn prompt_review_action(
        &self,
        q: &v1::AgentPromptReview,
        now: u64,
    ) -> Result<(), Error> {
        match (&q.plan, q.replacement_revision.is_empty()) {
            (None, true) => self.account_query(
                "prompt_review",
                &q.agent_id,
                "read",
                q.authorization.as_ref(),
                now,
            ),
            (Some(p), false) if p.agent_id == q.agent_id && !p.prompt_revision.is_empty() => self
                .account_query(
                    "prompt_upgrade",
                    &q.agent_id,
                    &Self::restart_digest(p, true, Some(&q.replacement_revision)),
                    q.authorization.as_ref(),
                    now,
                ),
            _ => Err(Error::new(ErrorCode::ApprovalSignatureInvalid)
                .with("approval_id", "prompt_review")),
        }
    }

    fn restart_digest(p: &v1::AgentRestartPlan, fresh: bool, replacement: Option<&str>) -> String {
        let settings = p
            .settings
            .iter()
            .flat_map(|s| [s.id.clone(), s.value.clone()])
            .collect::<Vec<_>>();
        let mut fields = vec![
            p.agent_id.clone(),
            p.run_id.clone(),
            p.path.clone(),
            p.project_id.clone(),
            p.kind.clone(),
            p.account_id.clone(),
            crate::directory::signed_list(&settings),
            crate::directory::signed_list(&p.launch_options),
            u8::from(p.skips_permissions).to_string(),
            p.session_id.clone(),
            u8::from(fresh).to_string(),
        ];
        if !p.prompt_revision.is_empty() {
            fields.push(p.prompt_revision.clone());
        }
        if let Some(target) = replacement {
            fields.push(target.to_string());
        }
        let data = crate::directory::signed_list(&fields);
        let digest = ring::digest::digest(&ring::digest::SHA256, data.as_bytes());
        crate::device_trust::hex(digest.as_ref())
    }

    /// ADR-0149: the default login has its own signing operation and can never use a grant.
    pub fn default_login_action(&self, q: &v1::AgentDefaultLogin, now: u64) -> Result<(), Error> {
        let operation = if q.kind.is_empty() {
            "default_login_kinds"
        } else {
            "default_login"
        };
        self.account_query(operation, "", &q.kind, q.authorization.as_ref(), now)
    }

    /// ADR-0125 Amendment A: authenticates the device and exact routed Review decision.
    /// The caller still applies the project scope, grant policy and current report revision.
    pub fn local_review_decision<'a>(
        &self,
        request: &'a v1::LocalTaskReviewDecide,
        now: u64,
    ) -> Result<&'a str, Error> {
        let action = "board.local_review.decide";
        let bad = || Error::new(ErrorCode::ApprovalSignatureInvalid).with("approval_id", action);
        let forbidden = || Error::new(ErrorCode::AuthForbidden).with("action", action);
        let authorization = request.authorization.as_ref().ok_or_else(bad)?;
        if request.project_id.is_empty()
            || request.project_id.len() > 512
            || request.project_id.chars().any(char::is_control)
            || request.task_id.is_empty()
            || request.task_id.len() > 128
            || request.task_id.chars().any(char::is_control)
            || request.report_revision == 0
            || authorization.device_id.is_empty()
            || authorization.device_id.len() > 4096
            || authorization.device_id.contains('\0')
            || authorization.nonce.len() != 32
            || !authorization
                .nonce
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit())
            || authorization.signature.len() != 64
            || authorization.expires_at_ms <= now
            || authorization.expires_at_ms > now.saturating_add(5 * 60 * 1000)
        {
            return Err(bad());
        }
        // ADR-0125 Amendment E: words the board would refuse are said as such, before any signature is looked at.
        if !agora_protocol::local_review::return_note_ok(&request.return_note, request.decision()) {
            return Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "return_note"));
        }
        // With words the owner signed them too (v2); without, v1 as before. Neither form covers the other.
        let message = if request.return_note.is_empty() {
            agora_protocol::local_review::signed_message(&self.node_id, request)
        } else {
            agora_protocol::local_review::signed_message_v2(&self.node_id, request)
        }
        .ok_or_else(bad)?;
        let device = &authorization.device_id;
        self.owner_signed(device, &message, &authorization.signature, now)
            .map_err(|r| {
                r.error(|code| {
                    if code == ErrorCode::AuthForbidden {
                        forbidden()
                    } else {
                        bad()
                    }
                })
            })?;
        self.spend_nonce(
            device,
            &authorization.nonce,
            authorization.expires_at_ms,
            now,
        )
        .map_err(|_| bad())?;
        Ok(device)
    }

    /// ADR-0163 Amendment B: checks a person's Mark done or Send to review on this node's own board (`BoardTaskFinish`): signed by
    /// one of the owner's devices this node trusts, not limited to projects, over `agora_protocol::board_finish::signed_message` with
    /// this node's id and `project_id` (so a signature for another machine or project does not verify), expiring within 5 minutes,
    /// its nonce spent once. Returns the signing device. An unsigned finish is refused as `approval.signature_invalid`, an untrusted or
    /// limited device as `auth.forbidden`.
    pub fn board_finish<'a>(
        &self,
        project_id: &str,
        finish: &'a v1::BoardTaskFinish,
        now: u64,
    ) -> Result<&'a str, Error> {
        let action = "board.finish";
        let bad = || Error::new(ErrorCode::ApprovalSignatureInvalid).with("approval_id", action);
        let forbidden = || Error::new(ErrorCode::AuthForbidden).with("action", action);
        let authorization = finish.authorization.as_ref().ok_or_else(bad)?;
        if project_id.is_empty()
            || project_id.len() > 512
            || project_id.chars().any(char::is_control)
            || finish.task_id.is_empty()
            || finish.task_id.len() > 128
            || finish.task_id.chars().any(char::is_control)
            || finish.reason.len() > agora_mesh::mcp::TASK_RELEASE_REASON_BYTES
            || authorization.device_id.is_empty()
            || authorization.device_id.len() > 4096
            || authorization.device_id.contains('\0')
            || authorization.nonce.len() != 32
            || !authorization
                .nonce
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit())
            || authorization.signature.len() != 64
            || authorization.expires_at_ms <= now
            || authorization.expires_at_ms > now.saturating_add(5 * 60 * 1000)
        {
            return Err(bad());
        }
        let message =
            agora_protocol::board_finish::signed_message(&self.node_id, project_id, finish)
                .ok_or_else(bad)?;
        let device = &authorization.device_id;
        self.owner_signed(device, &message, &authorization.signature, now)
            .map_err(|r| {
                r.error(|code| {
                    if code == ErrorCode::AuthForbidden {
                        forbidden()
                    } else {
                        bad()
                    }
                })
            })?;
        self.spend_nonce(
            device,
            &authorization.nonce,
            authorization.expires_at_ms,
            now,
        )
        .map_err(|_| bad())?;
        Ok(device)
    }

    fn account_query(
        &self,
        operation: &'static str,
        path: &str,
        kind: &str,
        authorization: Option<&v1::DirectoryAuthorization>,
        now: u64,
    ) -> Result<(), Error> {
        let bad = || Error::new(ErrorCode::ApprovalSignatureInvalid).with("approval_id", operation);
        let a = authorization.ok_or_else(bad)?;
        if a.device_id.is_empty()
            || a.device_id.len() > 4096
            || a.device_id.contains('\0')
            || kind.is_empty() != (operation == "default_login_kinds")
            || kind.len() > 64
            || kind.contains('\0')
            // Sessions name a folder, restarts name a local agent.
            || path.is_empty() == matches!(operation, "sessions" | "restart_plan" | "restart" | "prompt_launch" | "prompt_review" | "prompt_upgrade")
            || path.len() > 4096
            || path.contains('\0')
            || a.nonce.len() != 32
            || !a.nonce.bytes().all(|b| b.is_ascii_hexdigit())
            || a.expires_at_ms <= now
            || a.expires_at_ms > now.saturating_add(5 * 60 * 1000)
        {
            return Err(bad());
        }
        let msg = crate::directory::signed_message(
            &self.node_id,
            operation,
            path,
            kind,
            "",
            false,
            false,
            &a.nonce,
            a.expires_at_ms,
        );
        if !self
            .approvals
            .check_device(&a.device_id, &msg, &a.signature)
        {
            return Err(bad());
        }
        if self.limits.is_limited(&a.device_id) {
            return Err(Error::new(ErrorCode::AuthForbidden).with("action", operation));
        }
        // ADR-0149 decision 3 (t-832 F1): the default login is the owner's to read, and the node checks that itself rather than leave it
        // to the hub ("the hub cannot widen node policy"): only a device marked as the owner's own. Another person's device trusted with
        // `--include-others`, or an endorsed one, is refused even without a project limit, and so is a co-owner's (the open
        // "Co-owners and the hub record" decision covers both). K17 (the maintainer, 2026-12-03): the account list follows the same rule.
        if !self.is_owner_device(&a.device_id) {
            let action = match operation {
                "accounts" | "sessions" => operation,
                _ => "default_login",
            };
            return Err(Error::new(ErrorCode::AuthForbidden).with("action", action));
        }
        self.spend_nonce(&a.device_id, &a.nonce, a.expires_at_ms, now)
            .map_err(|_| bad())?;
        self.approvals.renew_use(&a.device_id);
        Ok(())
    }

    /// ADR-0064 decision 3: checks a `WorkspacesList` or `WorkspacesClean` the hub routed here: a device this node trusts signed
    /// exactly it (the list over `directory-action-v1` with the operation `workspaces`, the clean over `workspaces-clean-v1` with its
    /// paths and flags), unexpired and at most 5 minutes ahead, with a new nonce. Both concern the whole machine, so a device the owner
    /// limited to some projects is refused (`auth.forbidden`, `action: workspaces`). A grant never stands in for the signature.
    pub fn workspaces_action(&self, c: &Cmd, now: u64) -> Result<(), Error> {
        let bad =
            || Error::new(ErrorCode::ApprovalSignatureInvalid).with("approval_id", "workspaces");
        let auth = match c {
            Cmd::WorkspacesList(l) => l.authorization.as_ref(),
            Cmd::WorkspacesClean(w) => {
                if w.paths.len() > 500
                    || w.paths
                        .iter()
                        .any(|p| p.is_empty() || p.len() > 4096 || p.contains('\0'))
                {
                    return Err(bad());
                }
                w.authorization.as_ref()
            }
            _ => return Ok(()),
        };
        let a = auth.ok_or_else(bad)?;
        if a.device_id.is_empty()
            || a.device_id.len() > 4096
            || a.device_id.contains('\0')
            || a.nonce.len() != 32
            || !a.nonce.bytes().all(|b| b.is_ascii_hexdigit())
            || a.expires_at_ms <= now
            || a.expires_at_ms > now.saturating_add(5 * 60 * 1000)
        {
            return Err(bad());
        }
        let msg = match c {
            Cmd::WorkspacesClean(w) => crate::directory::workspaces_clean_signed_message(
                &self.node_id,
                &w.paths,
                w.build_output_only,
                w.dry_run,
                &a.nonce,
                a.expires_at_ms,
            ),
            _ => crate::directory::signed_message(
                &self.node_id,
                "workspaces",
                "",
                "",
                "",
                false,
                false,
                &a.nonce,
                a.expires_at_ms,
            ),
        };
        if !self
            .approvals
            .check_device(&a.device_id, &msg, &a.signature)
        {
            return Err(bad());
        }
        // After the signature, as for a directory action: only a trusted device learns that it is limited.
        if self.limits.is_limited(&a.device_id) {
            return Err(Error::new(ErrorCode::AuthForbidden).with("action", "workspaces"));
        }
        self.spend_nonce(&a.device_id, &a.nonce, a.expires_at_ms, now)
            .map_err(|_| bad())?;
        self.approvals.renew_use(&a.device_id);
        Ok(())
    }

    /// ADR-0142 item 4: checks an `AgentInstall` the hub routed here: a device this node trusts signed exactly it (`agent-install-v1`:
    /// this node, the name, the version, the plan's hash, the nonce, the expiry), unexpired and at most 10 minutes ahead, with a nonce
    /// never used before (kept until it expires, across a restart). Installing a program concerns the whole machine, so a device the
    /// owner limited to some projects is refused (`auth.forbidden`, `action: agent_install`). A grant never stands in for the
    /// signature. Whether the plan still hashes to what was signed is the install's own check, under its lock.
    pub fn agent_install_action(&self, c: &v1::AgentInstall, now: u64) -> Result<(), Error> {
        let name: String = c.name.chars().take(64).collect();
        let bad = |detail: &str| {
            Error::new(ErrorCode::AgentInstallNotApproved)
                .with("name", name.as_str())
                .with("detail", detail)
        };
        let a = c.authorization.as_ref().ok_or_else(|| bad("signature"))?;
        if a.device_id.is_empty()
            || a.device_id.len() > 4096
            || a.device_id.contains('\0')
            || a.nonce.len() != 32
            || !a.nonce.bytes().all(|b| b.is_ascii_hexdigit())
            || c.action_hash.len() != 32
            || c.name.is_empty()
            || c.name.len() > 64
            || c.version.len() > 64
        {
            return Err(bad("signature"));
        }
        if a.expires_at_ms <= now || a.expires_at_ms > now.saturating_add(10 * 60 * 1000) {
            return Err(bad("expired"));
        }
        let msg = agora_protocol::agent_install::signed_message(
            &self.node_id,
            &c.name,
            &c.version,
            &c.action_hash,
            &a.nonce,
            a.expires_at_ms,
        );
        if !self
            .approvals
            .check_device(&a.device_id, &msg, &a.signature)
        {
            return Err(bad("signature"));
        }
        // After the signature, as for the other signed actions: only a trusted device learns that it is limited.
        if self.limits.is_limited(&a.device_id) {
            return Err(Error::new(ErrorCode::AuthForbidden).with("action", "agent_install"));
        }
        self.spend_nonce(&a.device_id, &a.nonce, a.expires_at_ms, now)
            .map_err(|_| bad("nonce"))?;
        self.approvals.renew_use(&a.device_id);
        Ok(())
    }

    /// ADR-0166 item 3: checks an `AgentSelfUpdate` the hub routed here: a device this node trusts signed exactly it
    /// (`agent-self-update-v1`: this node, the kind, whether it only checks, the plan's hash, the nonce and the expiry; never an
    /// `agent-install-v1` signature), at most 10 minutes ahead, with a nonce never used. Running a program on the machine concerns the
    /// whole machine, so a device the owner limited to some projects is refused (`auth.forbidden`, `action: agent_self_update`). A
    /// grant never stands in for the signature. Whether the plan is what the node would run is the run's own check, under its lock.
    pub fn agent_self_update_action(&self, c: &v1::AgentSelfUpdate, now: u64) -> Result<(), Error> {
        let kind: String = c.kind.chars().take(64).collect();
        let bad = |detail: &str| {
            Error::new(ErrorCode::AgentUpdateNotApproved)
                .with("kind", kind.as_str())
                .with("detail", detail)
        };
        let a = c.authorization.as_ref().ok_or_else(|| bad("signature"))?;
        if a.device_id.is_empty()
            || a.device_id.len() > 4096
            || a.device_id.contains('\0')
            || a.nonce.len() != 32
            || !a.nonce.bytes().all(|b| b.is_ascii_hexdigit())
            || c.action_hash.len() != 32
            || c.kind.is_empty()
            || c.kind.len() > 64
        {
            return Err(bad("signature"));
        }
        if a.expires_at_ms <= now || a.expires_at_ms > now.saturating_add(10 * 60 * 1000) {
            return Err(bad("expired"));
        }
        let msg = agora_protocol::agent_self_update::signed_message(
            &self.node_id,
            &c.kind,
            c.check,
            &c.action_hash,
            &a.nonce,
            a.expires_at_ms,
        );
        if !self
            .approvals
            .check_device(&a.device_id, &msg, &a.signature)
        {
            return Err(bad("signature"));
        }
        if self.limits.is_limited(&a.device_id) {
            return Err(Error::new(ErrorCode::AuthForbidden).with("action", "agent_self_update"));
        }
        self.spend_nonce(&a.device_id, &a.nonce, a.expires_at_ms, now)
            .map_err(|_| bad("nonce"))?;
        self.approvals.renew_use(&a.device_id);
        Ok(())
    }

    /// ADR-0019 Amendment A decision 4 (t-601): checks a `NodeUpdate` the hub routed here: a device this node trusts signed exactly it
    /// (`agora-node-update-v1`: this node, the version, its channel, the target, the manifest's and the binary's SHA-256, the expiry,
    /// the nonce), unexpired and at most 15 minutes ahead, with a nonce never used before (kept until it expires, across a restart).
    /// Replacing the program that enforces every limit concerns the whole machine, so a device the owner limited to some projects is
    /// refused (`auth.forbidden`, `action: node_update`). A grant never stands in for the signature. Whether the release is newer, of
    /// this node's channel and target, and what its manifest and binary hash to, is the update's own check, on what it fetched.
    pub fn node_update_action(&self, u: &v1::NodeUpdate, now: u64) -> Result<(), Error> {
        let bad = || Error::new(ErrorCode::UpdateSignature).with("what", "decision");
        let hex64 = |s: &str| {
            s.len() == 64
                && s.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        };
        let plain = |s: &str| {
            !s.is_empty()
                && s.len() <= 64
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        };
        if u.signer_device_id.is_empty()
            || u.signer_device_id.len() > 4096
            || u.signer_device_id.contains('\0')
            || u.nonce.len() != 32
            || !u.nonce.bytes().all(|b| b.is_ascii_hexdigit())
            || !agora_protocol::release::version_shape(&u.version)
            || u.channel != agora_protocol::release::channel_of(&u.version)
            || !plain(&u.target)
            || !hex64(&u.manifest_sha256)
            || !hex64(&u.binary_sha256)
            || u.expires_at_ms <= now
            || u.expires_at_ms > now.saturating_add(15 * 60 * 1000)
        {
            return Err(bad());
        }
        let msg = agora_protocol::node_update::signed_message(
            &self.node_id,
            &u.version,
            &u.channel,
            &u.target,
            &u.manifest_sha256,
            &u.binary_sha256,
            u.expires_at_ms,
            &u.nonce,
        );
        if !self
            .approvals
            .check_device(&u.signer_device_id, &msg, &u.signature)
        {
            return Err(bad());
        }
        // After the signature, as for the other signed actions: only a trusted device learns that it is limited.
        if self.limits.is_limited(&u.signer_device_id) {
            return Err(Error::new(ErrorCode::AuthForbidden).with("action", "node_update"));
        }
        self.spend_nonce(&u.signer_device_id, &u.nonce, u.expires_at_ms, now)
            .map_err(|_| bad())?;
        self.approvals.renew_use(&u.signer_device_id);
        Ok(())
    }

    /// ADR-0019 Amendment D (t-6297): checks a person's decision to restart this machine's Agora (`NodeRestart`), from the hub or the
    /// local socket alike: one of this node's trusted devices signed exactly it under `agora-node-restart-v1` (this node's own id, the
    /// expiry, the nonce), the expiry in the future and at most 5 minutes ahead, with a nonce never used before (kept on disk until it
    /// expires, so it stays spent across the restart it causes). A restart touches every project's agents here, so a device the owner
    /// limited to some projects is refused (`auth.forbidden`, `action: node_restart`), said only after the signature.
    pub fn node_restart_action(&self, r: &v1::NodeRestart, now: u64) -> Result<(), Error> {
        const AHEAD_MS: u64 = 5 * 60 * 1000;
        let bad = || Error::new(ErrorCode::UpdateSignature).with("what", "decision");
        if r.signer_device_id.is_empty()
            || r.signer_device_id.len() > 4096
            || r.signer_device_id.contains('\0')
            || r.nonce.len() != 32
            || !r.nonce.bytes().all(|b| b.is_ascii_hexdigit())
            || r.expires_at_ms <= now
            || r.expires_at_ms > now.saturating_add(AHEAD_MS)
        {
            return Err(bad());
        }
        let msg =
            agora_protocol::node_restart::signed_message(&self.node_id, r.expires_at_ms, &r.nonce);
        if !self
            .approvals
            .check_device(&r.signer_device_id, &msg, &r.signature)
        {
            return Err(bad());
        }
        if self.limits.is_limited(&r.signer_device_id) {
            return Err(Error::new(ErrorCode::AuthForbidden).with("action", "node_restart"));
        }
        self.spend_nonce(&r.signer_device_id, &r.nonce, r.expires_at_ms, now)
            .map_err(|_| bad())?;
        self.approvals.renew_use(&r.signer_device_id);
        Ok(())
    }

    /// ADR-0067 Amendment A3 (t-6760): checks a `RemoteAccess` the hub routed here, as [`Self::node_restart_action`] checks a restart:
    /// one of this node's trusted devices signed exactly it under `agora-remote-access-v1` (this node's own id, the operation, the port,
    /// the expiry, the nonce as 32 lowercase hex), the expiry in the future and at most 5 minutes ahead, with a nonce never used before
    /// (kept on disk until it expires). `port` is 0 or a TCP port, and 0 for `off`. A way in concerns the whole machine, so a device
    /// the owner limited to some projects is refused (`auth.forbidden`, `action: remote_access`), said only after the signature.
    pub fn remote_access_action(
        &self,
        r: &v1::RemoteAccess,
        now: u64,
    ) -> Result<crate::remote_access::Ask, Error> {
        const AHEAD_MS: u64 = 5 * 60 * 1000;
        let bad = || {
            Error::new(ErrorCode::DeviceSignatureInvalid)
                .with("device_id", r.signer_device_id.as_str())
        };
        let invalid =
            |field: &str| Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field);
        let Some(word) = agora_protocol::remote_access::operation_word(r.operation) else {
            return Err(invalid("operation"));
        };
        let operation =
            v1::RemoteAccessOp::try_from(r.operation).map_err(|_| invalid("operation"))?;
        let port = u16::try_from(r.port).map_err(|_| invalid("port"))?;
        if operation == v1::RemoteAccessOp::Off && port != 0 {
            return Err(invalid("port"));
        }
        let nonce: String = r.nonce.iter().map(|b| format!("{b:02x}")).collect();
        if r.signer_device_id.is_empty()
            || r.signer_device_id.len() > 4096
            || r.signer_device_id.contains('\0')
            || r.nonce.len() != 16
            || r.expires_at_ms <= now
            || r.expires_at_ms > now.saturating_add(AHEAD_MS)
        {
            return Err(bad());
        }
        let msg = agora_protocol::remote_access::signed_message(
            &self.node_id,
            word,
            r.port,
            r.expires_at_ms,
            &nonce,
        );
        if !self
            .approvals
            .check_device(&r.signer_device_id, &msg, &r.signature)
        {
            return Err(bad());
        }
        if self.limits.is_limited(&r.signer_device_id) {
            return Err(Error::new(ErrorCode::AuthForbidden).with("action", "remote_access"));
        }
        self.spend_nonce(&r.signer_device_id, &nonce, r.expires_at_ms, now)
            .map_err(|_| bad())?;
        self.approvals.renew_use(&r.signer_device_id);
        Ok(crate::remote_access::Ask { operation, port })
    }

    /// ADR-0067 Amendment B (t-15510): checks a `RemoteProxy` the hub routed here, as [`Self::remote_access_action`] checks A3's request,
    /// under its own `agora-remote-proxy-v1` (this node's own id, the signing device, the operation, the header, the host, the expiry, the
    /// nonce as 32 lowercase hex), so a signature of one never stands for the other. The header and the host are checked here for their
    /// shape only (ASCII lower case, 1 to 64 and 1 to 253 bytes); whether they are a header and a public name the hub accepts is the
    /// runner's check, with the code `agora remote proxy` uses. A device the owner limited to some projects is refused (`auth.forbidden`,
    /// `action: remote_proxy`), said only after the signature.
    pub fn remote_proxy_action(
        &self,
        r: &v1::RemoteProxy,
        now: u64,
    ) -> Result<crate::remote_proxy::Ask, Error> {
        const AHEAD_MS: u64 = 5 * 60 * 1000;
        let bad = || {
            Error::new(ErrorCode::DeviceSignatureInvalid)
                .with("device_id", r.signer_device_id.as_str())
        };
        let invalid =
            |field: &str| Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field);
        let Some(word) = agora_protocol::remote_proxy::operation_word(r.operation) else {
            return Err(invalid("operation"));
        };
        let operation =
            v1::RemoteProxyOp::try_from(r.operation).map_err(|_| invalid("operation"))?;
        let plain = |x: &str, most: usize| {
            !x.is_empty()
                && x.len() <= most
                && x.bytes()
                    .all(|b| b.is_ascii_graphic() && !b.is_ascii_uppercase())
        };
        if !plain(&r.header, 64) {
            return Err(invalid("header"));
        }
        if !plain(&r.host, 253) {
            return Err(invalid("host"));
        }
        let nonce: String = r.nonce.iter().map(|b| format!("{b:02x}")).collect();
        if r.signer_device_id.is_empty()
            || r.signer_device_id.len() > 4096
            || r.signer_device_id.contains('\0')
            || r.nonce.len() != 16
            || r.expires_at_ms <= now
            || r.expires_at_ms > now.saturating_add(AHEAD_MS)
        {
            return Err(bad());
        }
        let msg = agora_protocol::remote_proxy::signed_message(
            &agora_protocol::remote_proxy::ProxyRequest {
                node_id: &self.node_id,
                signer_device_id: &r.signer_device_id,
                operation: word,
                header: &r.header,
                host: &r.host,
                expires_at_ms: r.expires_at_ms,
                nonce: &nonce,
            },
        );
        if !self
            .approvals
            .check_device(&r.signer_device_id, &msg, &r.signature)
        {
            return Err(bad());
        }
        if self.limits.is_limited(&r.signer_device_id) {
            return Err(Error::new(ErrorCode::AuthForbidden).with("action", "remote_proxy"));
        }
        self.spend_nonce(&r.signer_device_id, &nonce, r.expires_at_ms, now)
            .map_err(|_| bad())?;
        self.approvals.renew_use(&r.signer_device_id);
        Ok(crate::remote_proxy::Ask {
            operation,
            header: r.header.clone(),
            host: r.host.clone(),
        })
    }

    /// ADR-0156 slice 1 (t-2154): checks a quota group the hub routed here (`group` is `Some` for a `QuotaGroupSet`, `None` for a
    /// `QuotaGroupClear`): one of this node's owner devices (`trusted-devices.owners`, as for the default login) signed exactly it under
    /// `agora-quota-share-v1` (this node, the kind, the account, the group or the clear, the time, the nonce), signed at most 15 minutes
    /// before or after now, with a nonce never used before (kept for those 15 minutes, across a restart). A group concerns the whole
    /// machine, so a device the owner limited to some projects is refused (`auth.forbidden`, `action: quota_group`). The shapes:
    /// the kind as a manifest names one, the account at most 128 bytes without control characters (empty: the default login), the group
    /// a group name. Whether it is newer than the word in force is the store's own check (`quota_groups`).
    #[allow(clippy::too_many_arguments)] // the fields the signature binds, each on its own
    pub fn quota_group_action(
        &self,
        kind: &str,
        account: &str,
        group: Option<&str>,
        signed_at_ms: u64,
        nonce: &str,
        device: &str,
        signature: &[u8],
        now: u64,
    ) -> Result<(), Error> {
        const WINDOW_MS: u64 = QUOTA_GROUP_WINDOW_MS;
        let invalid =
            |field: &str| Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field);
        let bad =
            || Error::new(ErrorCode::ApprovalSignatureInvalid).with("approval_id", "quota_group");
        let kind_ok = kind.len() <= 64
            && kind
                .bytes()
                .next()
                .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            && kind
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        if !kind_ok {
            return Err(invalid("kind"));
        }
        if account.len() > 128 || account.chars().any(char::is_control) {
            return Err(invalid("account"));
        }
        if group.is_some_and(|g| !agora_protocol::quota_share::is_group_name(g)) {
            return Err(invalid("group"));
        }
        if device.is_empty()
            || device.len() > 4096
            || device.contains('\0')
            || nonce.len() != 32
            || !nonce.bytes().all(|b| b.is_ascii_hexdigit())
            || signature.len() != 64
            || signed_at_ms.abs_diff(now) > WINDOW_MS
        {
            return Err(bad());
        }
        let message = match group {
            Some(g) => agora_protocol::quota_share::group_set_message(
                &self.node_id,
                kind,
                account,
                g,
                signed_at_ms,
                nonce,
            ),
            None => agora_protocol::quota_share::group_clear_message(
                &self.node_id,
                kind,
                account,
                signed_at_ms,
                nonce,
            ),
        };
        let forbidden = || Error::new(ErrorCode::AuthForbidden).with("action", "quota_group");
        // The device is limited only after the signature, as for the other signed actions (`owner_signed`).
        self.owner_signed(device, &message, signature, now)
            .map_err(|r| {
                r.error(|code| {
                    if code == ErrorCode::AuthForbidden {
                        forbidden()
                    } else {
                        bad()
                    }
                })
            })?;
        self.spend_nonce(device, nonce, signed_at_ms.saturating_add(WINDOW_MS), now)
            .map_err(|_| bad())
    }

    /// t-5861 step 0: the owner's signature on a signed action, the one check every such action makes: one of the owner's own devices
    /// this node trusts, not limited to projects (by an endorser or the policy file), signed exactly `message`. `Err(AuthForbidden)` for
    /// a device that may not (told only after its signature checked, so only a trusted device learns that it is limited), and
    /// `Err(ApprovalSignatureInvalid)` for anything else (no owner file, an unknown device, a wrong signature). The caller checks the
    /// action's own shape first and maps the code to its error.
    /// ADR-0170 (t-5861): spends a start grant's id once, by its signer, until its issue window is over (kept across a restart, as
    /// every signed action's nonce is): false when it was spent, so a replayed `StartGrantSet` is refused.
    /// ADR-0169 decision 4 (t-6004 S4b-2): spends a flow check's 16-byte `run_id` once, until `until_ms` (its statement's end), kept
    /// across a restart: `flow.check_refused` `replayed` when it was spent before, `node.resource_limit` when the store is full or
    /// cannot be read or written. At most [`FLOW_RUNS`]: each project's checks are at most 120 an hour and a statement lives at most a
    /// day, so the store holds a few projects' busiest day (about 50 bytes each, under the store's 2 MiB file).
    pub(crate) fn spend_flow_run(
        &self,
        run_id: &[u8],
        until_ms: u64,
        now: u64,
    ) -> Result<(), Error> {
        let hex: String = run_id.iter().map(|b| format!("{b:02x}")).collect();
        self.flow_run_nonces
            .spend("flow", &hex, until_ms, now, FLOW_RUNS, None)
            .map_err(|e| match e {
                NonceSpendError::Used => crate::flow_checks::refused("replayed"),
                _ => Error::new(ErrorCode::NodeResourceLimit)
                    .with("resource", "flow_runs")
                    .with("limit", i64::try_from(FLOW_RUNS).unwrap_or(i64::MAX)),
            })
    }

    pub(crate) fn spend_start_grant(&self, g: &v1::StartGrant, now: u64) -> bool {
        let until = g
            .issued_at_ms
            .saturating_add(agora_protocol::start_grant::ISSUE_WINDOW_MS);
        self.spend_nonce(&g.signer_device_id, &g.grant_id, until, now)
            .is_ok()
    }

    /// t-11955: a signature that verified on a machine that cannot read its revocations file whole is refused naming the file
    /// ([`OwnerRefusal::TrustFileUnreadable`]); every other refusal is `auth.forbidden` or `approval.signature_invalid`, as before.
    pub(crate) fn owner_signed(
        &self,
        device: &str,
        message: &[u8],
        signature: &[u8],
        now: u64,
    ) -> Result<(), OwnerRefusal> {
        let file = self
            .owner_file
            .as_deref()
            .ok_or(OwnerRefusal::Code(ErrorCode::ApprovalSignatureInvalid))?;
        crate::device_trust::DeviceTrust::new(&self.node_id, file)
            .verify_owner_action(device, message, signature, now)
            .map_err(|r| match r {
                OwnerRefusal::Code(code) if code != ErrorCode::AuthForbidden => {
                    OwnerRefusal::Code(ErrorCode::ApprovalSignatureInvalid)
                }
                r => r,
            })?;
        if self.limits.is_limited(device) {
            return Err(OwnerRefusal::Code(ErrorCode::AuthForbidden));
        }
        Ok(())
    }

    /// ADR-0155 slice 2 (t-2128): checks the owner's grant to a project's leader as the team writer takes it: the shape
    /// (`agora_protocol::team_grant::shape`: actions known, sorted and unique; at most 24 h, not yet expired, signed within 15 minutes of
    /// this machine's clock; a 32-character lowercase hex nonce; a 64-byte signature) and the signature of one of the owner's own devices
    /// this node trusts, not limited to projects (by an endorser or the policy file), over `agora-team-grant-v1` (docs/specs/protocol.md "The leader's grant"). No device's
    /// trust is renewed, as for a quota group. No nonce is kept: a grant names the exact next team version, so it applies once.
    pub fn team_grant_action(
        &self,
        g: &agora_protocol::v1::TeamGrant,
        now: u64,
    ) -> Result<(), Error> {
        use agora_protocol::team_grant::{message_of, shape, GrantShape};
        let bad =
            || Error::new(ErrorCode::ApprovalSignatureInvalid).with("approval_id", "team_grant");
        // t-2128 S7a: the shape the hub holds a shared project's grant to as well.
        match shape(g, now) {
            Ok(()) => {}
            Err(GrantShape::Invalid) => {
                return Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "grant"))
            }
            Err(GrantShape::Expired) => {
                return Err(Error::new(ErrorCode::TeamGrantExpired)
                    .with("project_id", g.project_id.as_str()))
            }
            Err(GrantShape::Signature) => return Err(bad()),
        }
        let device = g.signer_device_id.as_str();
        let forbidden = || Error::new(ErrorCode::AuthForbidden).with("action", "team_grant");
        // The device is limited only after the signature, as for the other signed actions (`owner_signed`).
        self.owner_signed(device, &message_of(g), &g.signature, now)
            .map_err(|r| {
                r.error(|code| {
                    if code == ErrorCode::AuthForbidden {
                        forbidden()
                    } else {
                        bad()
                    }
                })
            })?;
        Ok(())
    }

    /// ADR-0155 slice 2: checks a grant this node took earlier again at a leader action: the owner's own trusted device, not limited, still
    /// vouches for its signed bytes. A check, not a use: no device's trust is renewed (t-2128 review, C1), and the signing time is not
    /// held to a window (the grant was taken when it was fresh; its expiry is checked by the caller).
    pub fn team_grant_vouched(
        &self,
        g: &agora_protocol::v1::TeamGrant,
        now: u64,
    ) -> Result<(), Error> {
        let bad =
            || Error::new(ErrorCode::ApprovalSignatureInvalid).with("approval_id", "team_grant");
        let device = g.signer_device_id.as_str();
        if device.is_empty()
            || device.len() > 4096
            || device.contains('\0')
            || g.signature.len() != 64
        {
            return Err(bad());
        }
        self.owner_signed(
            device,
            &agora_protocol::team_grant::message_of(g),
            &g.signature,
            now,
        )
        .map_err(|r| r.error(|_| bad()))?;
        Ok(())
    }

    /// ADR-0169 decision 5 (t-6003 S3b): checks the owner's statement that enables a flow, as the board's writer takes it: the shape
    /// (`agora_protocol::flow::shape`: names, a flow of 1 byte to 64 KiB, bindings sorted and bound, a budget within its caps, at most
    /// 24 h, not yet expired, signed within 15 minutes of this machine's clock, a 32-character lowercase hex nonce, a 64-byte signature),
    /// that `flow_sha256` is the SHA-256 of `flow` (the bytes are signed through their hash), and the signature of one of the owner's own
    /// devices this node trusts, not limited to projects, over `agora-flow-enable-v1`. No device's trust is renewed. No nonce is kept: a
    /// statement names the exact next team version, so it applies once. ADR-0169 Amendment D (t-11088 b4b): or over
    /// `agora-flow-enable-v2`; the domain the signature holds in gives what the statement does ([`agora_protocol::flow::enables`]), which
    /// is returned. A limited device's signature is `auth.forbidden` in either domain, any other `approval.signature_invalid`.
    pub fn flow_statement_action(
        &self,
        s: &agora_protocol::v1::FlowStatement,
        now: u64,
    ) -> Result<agora_protocol::flow::Enables, Error> {
        self.flow_statement_shaped(s, now)?;
        let mut forbidden = false;
        // t-11955: a signature that verified on a machine that cannot read its revocations file is answered naming the file.
        let mut unreadable = None;
        let meaning = agora_protocol::flow::enables(s, |message| {
            match self.owner_signed(&s.signer_device_id, message, &s.signature, now) {
                Ok(()) => true,
                Err(r) => {
                    forbidden |= r.code() == ErrorCode::AuthForbidden;
                    if let OwnerRefusal::TrustFileUnreadable(e) = r {
                        unreadable = Some(e);
                    }
                    false
                }
            }
        });
        match (meaning, unreadable) {
            (Some(meaning), _) => Ok(meaning),
            (None, Some(e)) => Err(e),
            (None, None) if forbidden => {
                Err(Error::new(ErrorCode::AuthForbidden).with("action", "flow"))
            }
            (None, None) => Err(flow_signature_invalid()),
        }
    }

    /// ADR-0185: [`Self::flow_statement_action`] for a pinned enable: the same shape, hash and device checks, with the signature taken
    /// over the specialist message (its own domain), never over the ordinary one.
    pub fn flow_specialist_action(
        &self,
        enable: &agora_protocol::v1::SpecialistFlowEnable,
        now: u64,
    ) -> Result<(), Error> {
        let s = enable.statement.as_ref().ok_or_else(flow_invalid)?;
        self.flow_statement_signed(s, now, || {
            // ADR-0169 Amendment D: a pinned enable is signed in its own domain and replaces every flow in force; a replaced hash beside
            // it would be unsigned.
            if !s.replaces_flow_sha256.is_empty() {
                return Err(agora_protocol::flow::FlowShape::Invalid);
            }
            agora_protocol::flow::specialist_message(enable, now)
        })
    }

    /// The shape of a statement taken now and the hash of its flow, before any signature.
    fn flow_statement_shaped(
        &self,
        s: &agora_protocol::v1::FlowStatement,
        now: u64,
    ) -> Result<(), Error> {
        use agora_protocol::flow::{shape, FlowShape};
        match shape(s, now) {
            Ok(()) => {}
            Err(FlowShape::Invalid) => return Err(flow_invalid()),
            Err(FlowShape::Expired) => return Err(Error::new(ErrorCode::FlowNotEnabled)),
            Err(FlowShape::Signature) => return Err(flow_signature_invalid()),
        }
        if !flow_hash_ok(s) {
            return Err(flow_invalid());
        }
        Ok(())
    }

    fn flow_statement_signed(
        &self,
        s: &agora_protocol::v1::FlowStatement,
        now: u64,
        signed: impl FnOnce() -> Result<Vec<u8>, agora_protocol::flow::FlowShape>,
    ) -> Result<(), Error> {
        use agora_protocol::flow::FlowShape;
        self.flow_statement_shaped(s, now)?;
        // The device is limited only after the signature, as for the other signed actions (`owner_signed`).
        let message = signed().map_err(|e| match e {
            FlowShape::Invalid => flow_invalid(),
            FlowShape::Expired => Error::new(ErrorCode::FlowNotEnabled),
            FlowShape::Signature => flow_signature_invalid(),
        })?;
        self.owner_signed(&s.signer_device_id, &message, &s.signature, now)
            .map_err(|r| {
                r.error(|code| {
                    if code == ErrorCode::AuthForbidden {
                        Error::new(ErrorCode::AuthForbidden).with("action", "flow")
                    } else {
                        flow_signature_invalid()
                    }
                })
            })
    }

    /// ADR-0169 decisions 3 and 4 (t-6003 S3b): checks a flow statement this node took earlier again, before a give or a check of that
    /// flow reaches an agent here: not expired by this machine's clock, `flow_sha256` still the hash of `flow`, and the owner's own
    /// trusted device, not limited, still vouching for its signed bytes. A check, not a use: no device's trust is renewed, and the signing
    /// time is not held to a window (the statement was taken when it was fresh). That it is the flow in force at the team version this node
    /// keeps is the caller's check. ADR-0169 Amendment D (t-11088 b4b): signed in either domain, as [`agora_protocol::flow::enables`] reads
    /// it.
    pub fn flow_statement_vouched(
        &self,
        s: &agora_protocol::v1::FlowStatement,
        now: u64,
    ) -> Result<(), Error> {
        self.flow_statement_vouched_as(s, now).map(|_| ())
    }

    /// ADR-0169 Amendment D (t-11088 b4c): [`Self::flow_statement_vouched`], with what the statement does to the flows in force, as the
    /// domain its signature holds in says (a relayed statement is kept as the owner signed it).
    pub fn flow_statement_vouched_as(
        &self,
        s: &agora_protocol::v1::FlowStatement,
        now: u64,
    ) -> Result<agora_protocol::flow::Enables, Error> {
        self.flow_vouched(s, now, |verifies| {
            agora_protocol::flow::enables(s, verifies)
        })
    }

    /// ADR-0185: [`Self::flow_statement_vouched`] for a pinned enable: the same checks, with the signature over the specialist message
    /// (its own domain, judged at the time it was signed), never over the ordinary one.
    pub fn flow_specialist_vouched(
        &self,
        enable: &agora_protocol::v1::SpecialistFlowEnable,
        now: u64,
    ) -> Result<(), Error> {
        let s = enable.statement.as_ref().ok_or_else(flow_invalid)?;
        let message = agora_protocol::flow::specialist_message(enable, s.issued_at_ms)
            .map_err(|_| flow_signature_invalid())?;
        // A replaced hash beside a pinned enable is not the owner's (Amendment D).
        self.flow_vouched(s, now, |verifies| {
            (s.replaces_flow_sha256.is_empty() && verifies(&message)).then_some(())
        })
    }

    /// `holds` is given whether the owner's signature holds over some bytes, and says what the statement's own bytes signed mean
    /// (`None`: signed by nobody this node trusts).
    fn flow_vouched<T>(
        &self,
        s: &agora_protocol::v1::FlowStatement,
        now: u64,
        holds: impl FnOnce(&mut dyn FnMut(&[u8]) -> bool) -> Option<T>,
    ) -> Result<T, Error> {
        if s.expires_at_ms <= now {
            return Err(Error::new(ErrorCode::FlowNotEnabled));
        }
        let device = s.signer_device_id.as_str();
        if device.is_empty()
            || device.len() > 4096
            || device.contains('\0')
            || s.signature.len() != 64
            || !flow_hash_ok(s)
        {
            return Err(flow_signature_invalid());
        }
        let mut verifies = |message: &[u8]| {
            self.owner_signed(device, message, &s.signature, now)
                .is_ok()
        };
        holds(&mut verifies).ok_or_else(flow_signature_invalid)
    }

    /// ADR-0088: checks a `PreviewOpen` the hub routed here: a device this node trusts signed exactly this open (this node, this port,
    /// this lifetime) under `preview-action-v1`, the signature is unexpired and at most 5 minutes ahead, and its nonce is new (kept,
    /// on disk, until the signature's expiry). The signing device's id, which the forward names as its creator. A device the owner
    /// limited to some projects opens no preview (a forward reaches the whole machine's loopback, not a project). A grant never
    /// stands in for the signature.
    pub fn preview_action(
        &self,
        open: &agora_protocol::v1::PreviewOpen,
        now: u64,
    ) -> Result<String, Error> {
        let bad = || Error::new(ErrorCode::ApprovalSignatureInvalid).with("approval_id", "preview");
        let a = open.authorization.as_ref().ok_or_else(bad)?;
        if a.device_id.is_empty()
            || a.device_id.len() > 4096
            || a.device_id.contains('\0')
            || a.nonce.len() != 32
            || !a.nonce.bytes().all(|b| b.is_ascii_hexdigit())
            || a.expires_at_ms <= now
            || a.expires_at_ms > now.saturating_add(5 * 60 * 1000)
        {
            return Err(bad());
        }
        let msg = crate::preview::signed_message(
            &self.node_id,
            open.port,
            open.expires_seconds,
            &a.nonce,
            a.expires_at_ms,
        );
        if !self
            .approvals
            .check_device(&a.device_id, &msg, &a.signature)
        {
            return Err(bad());
        }
        // After the signature, as for a directory action: only a trusted device learns that it is limited.
        if self.limits.is_limited(&a.device_id) {
            return Err(Error::new(ErrorCode::AuthForbidden).with("action", "preview"));
        }
        self.spend_nonce(&a.device_id, &a.nonce, a.expires_at_ms, now)
            .map_err(|_| bad())?;
        self.approvals.renew_use(&a.device_id);
        Ok(a.device_id.clone())
    }

    /// t-606: checks an `AgentSignIn` the hub routed here: a device this node trusts signed exactly it (`agora-agent-sign-in-v1`: this
    /// node, the pending sign-in's id, the method, its hash, the nonce, the expiry), unexpired and at most 10 minutes ahead, with a nonce
    /// never used before (kept until it expires, across a restart). Signing an agent in acts for the account on the whole machine, so a
    /// device the owner limited to some projects is refused (`auth.forbidden`, `action: agent_sign_in`). A grant never stands in for
    /// the signature. Whether the hash is that of the method this node announced is the pending sign-in's own check.
    pub fn agent_sign_in(&self, c: &v1::AgentSignIn, now: u64) -> Result<(), Error> {
        let bad =
            || Error::new(ErrorCode::ApprovalSignatureInvalid).with("approval_id", "agent_sign_in");
        let a = c.authorization.as_ref().ok_or_else(bad)?;
        if a.device_id.is_empty()
            || a.device_id.len() > 4096
            || a.device_id.contains('\0')
            || a.nonce.len() != 32
            || !a.nonce.bytes().all(|b| b.is_ascii_hexdigit())
            || c.method_hash.len() != 32
            || c.agent_id.is_empty()
            || c.agent_id.len() > 64
            || c.method_id.is_empty()
            || c.method_id.len() > 64
            || a.expires_at_ms <= now
            || a.expires_at_ms > now.saturating_add(10 * 60 * 1000)
        {
            return Err(bad());
        }
        let msg = agora_protocol::sign_in::signed_message(
            &self.node_id,
            &c.agent_id,
            &c.method_id,
            &c.method_hash,
            &a.nonce,
            a.expires_at_ms,
        );
        if !self
            .approvals
            .check_device(&a.device_id, &msg, &a.signature)
        {
            return Err(bad());
        }
        // After the signature, as for the other signed actions: only a trusted device learns that it is limited.
        if self.limits.is_limited(&a.device_id) {
            return Err(Error::new(ErrorCode::AuthForbidden).with("action", "agent_sign_in"));
        }
        self.spend_nonce(&a.device_id, &a.nonce, a.expires_at_ms, now)
            .map_err(|_| bad())?;
        self.approvals.renew_use(&a.device_id);
        Ok(())
    }

    /// Records a signed action's nonce as used until `expires_at_ms`, in memory and (when the node has one) in the nonce file, so a
    /// restart does not forget it. `Err` when it was used already, the store is full, or the file cannot be read or written.
    fn spend_nonce(
        &self,
        device: &str,
        nonce: &str,
        expires_at_ms: u64,
        now: u64,
    ) -> Result<(), NonceSpendError> {
        self.directory_nonces
            .spend(device, nonce, expires_at_ms, now, 4096, None)
    }

    /// Limits what each device may sign (`device.<id>.projects` in the policy file; ADR-0049).
    pub fn with_limits(mut self, limits: Arc<crate::limits::DeviceLimits>) -> Self {
        self.limits = limits;
        self
    }

    /// Tells grants how to find an agent's project (a grant scoped to a project covers that project's agents).
    pub fn set_project_resolver(&self, f: Resolver) {
        *self.project_of.lock().unwrap_or_else(|e| e.into_inner()) = Some(f);
    }

    fn st(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Does a routed command need a grant at all on this node? The commands gated now.
    pub fn policy(&self) -> SignedCommands {
        self.policy
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// ADR-0041 Amendment B, A2 (t-3740): follows the policy file `path` for its `signed_commands` line, so `agora node typing
    /// ask|free` applies with no restart ([`Self::follow_policy`]).
    #[must_use]
    pub fn with_policy_file(mut self, path: std::path::PathBuf) -> Self {
        self.policy_file = Some((path, Mutex::new(PolicyRead::default())));
        self
    }

    /// ADR-0041 Amendment C (t-3922): how typing is gated by the set this node starts with (`crate::typing::typing_of` of the
    /// policy it read at its start).
    #[must_use]
    pub fn with_typing(self, typing: crate::typing::Typing) -> Self {
        *self.typing.lock().unwrap_or_else(|e| e.into_inner()) = Some(typing);
        self
    }

    /// ADR-0041 Amendment C (t-3922): how typing is gated now, as the node applies it: changed only with the set in force, so a text
    /// that ungates is reflected only once it applies (read twice in a row), and one that gates, or a file that cannot be read, at once.
    pub fn typing(&self) -> Option<crate::typing::Typing> {
        *self.typing.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// t-3740: reads the followed policy file again (the node does every 2 s, off every hot path) and, when its text changed, takes
    /// the commands it gates as [`crate::daemon::Policy::effective_signed_commands`] says, so a device limited to projects keeps typing
    /// gated. Returns the new set when the commands gated changed.
    /// Fail-closed (agora-ac's F1): a set that gates everything the one in force does (it lists every pattern of it) applies at once; one
    /// that ungates anything applies only when the same text comes back at the next read, so a file seen half written (an editor that
    /// truncates and then writes, a write cut short) never ungates. A file that cannot be read gates everything that changes something
    /// at once, beside the set in force ([`Self::policy_unreadable`]); a missing one reads as an empty file, which gates nothing once it
    /// is seen twice, as at the node's start without one.
    /// Only `signed_commands` (and the device limits it is read with) is followed: a key the node reads only at its start must not be
    /// made part of [`crate::daemon::Policy::effective_signed_commands`] without being followed here too.
    pub fn follow_policy(&self) -> Option<SignedCommands> {
        let (path, read) = self.policy_file.as_ref()?;
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(_) => return self.policy_unreadable(read),
        };
        let mut read = read.lock().unwrap_or_else(|e| e.into_inner());
        if read.applied.as_deref() == Some(text.as_str()) {
            read.pending = None;
            return None;
        }
        let read_now = crate::daemon::policy_of(&text);
        let next = read_now.effective_signed_commands();
        let mut policy = self.policy.lock().unwrap_or_else(|e| e.into_inner());
        let tightens = policy.0.iter().all(|p| next.0.contains(p));
        if !tightens && read.pending.as_deref() != Some(text.as_str()) {
            read.pending = Some(text);
            return None;
        }
        read.applied = Some(text);
        read.pending = None;
        // Under the set's lock, so `typing` never says a text other than the one in force.
        *self.typing.lock().unwrap_or_else(|e| e.into_inner()) =
            Some(crate::typing::typing_of(&read_now));
        if *policy == next {
            return None;
        }
        policy.clone_from(&next);
        Some(next)
    }

    /// A followed policy file that cannot be read now may say anything, so the node takes the stricter reading, as at its start
    /// ([`crate::daemon::SignedUnread::File`]; agent-191's call on agora-ac's N1): everything that changes something is gated at once,
    /// beside the set in force. A readable text that gates less applies only when it is read twice in a row, as any that ungates.
    fn policy_unreadable(&self, read: &Mutex<PolicyRead>) -> Option<SignedCommands> {
        let mut read = read.lock().unwrap_or_else(|e| e.into_inner());
        read.applied = None;
        read.pending = None;
        let mut policy = self.policy.lock().unwrap_or_else(|e| e.into_inner());
        *self.typing.lock().unwrap_or_else(|e| e.into_inner()) = Some(
            crate::typing::Typing::UnreadAsks(crate::daemon::SignedUnread::File),
        );
        let mut next = policy.clone();
        for command in SignedCommands::team_default().0 {
            if !next.requires_as(&command, false) {
                next.0.push(command);
            }
        }
        if *policy == next {
            return None;
        }
        policy.clone_from(&next);
        Some(next)
    }

    /// Accepts a grant signed by a trusted device. Nothing changes unless every check passes.
    pub fn create(&self, g: &v1::GrantCreate, now_ms: u64) -> Result<(), Error> {
        if g.grant_id.is_empty() || g.grant_id.len() > 128 || g.grant_id.contains('\0') {
            return Err(invalid("grant_id"));
        }
        if !valid_scope(&g.scope) {
            return Err(invalid("scope"));
        }
        if g.commands.is_empty()
            || g.commands.len() > MAX_COMMANDS
            || g.commands
                .iter()
                .any(|c| c.is_empty() || c.len() > 64 || c.contains([',', '\0']))
        {
            return Err(invalid("commands"));
        }
        let bad = || {
            Error::new(ErrorCode::ApprovalSignatureInvalid).with("approval_id", g.grant_id.as_str())
        };
        // Signature first: whether the grant is expired or a replay is said only to a device this node trusts.
        let message = signed_message(
            &self.node_id,
            &g.grant_id,
            &g.scope,
            &g.commands,
            g.expires_at_ms,
        );
        let Some((checked, term)) =
            self.approvals
                .check_device_term(&g.signer_device_id, &message, &g.signature)
        else {
            return Err(bad());
        };
        // A device the policy limits to some projects cannot grant beyond them, whatever it signed.
        if !self.limits.allows_scope(&g.signer_device_id, &g.scope) {
            return Err(Error::new(ErrorCode::AuthForbidden).with("action", "grant.create"));
        }
        if g.expires_at_ms <= now_ms {
            return Err(
                Error::new(ErrorCode::ApprovalExpired).with("approval_id", g.grant_id.as_str())
            );
        }
        if g.expires_at_ms > now_ms.saturating_add(MAX_TTL_MS + SKEW_MS) {
            return Err(invalid("expires_at_ms"));
        }
        // t-3777 (agora-ac): an id a helper grant or another machine's standing grant holds is not taken (said after the signature, as
        // a replay is), so `GrantRevoke` of it never ends both.
        if self.id_held_elsewhere(&g.grant_id) {
            return Err(invalid("grant_id"));
        }
        let mut st = self.st();
        st.live.retain(|x| !x.deadline.ended(now_ms));
        if st.spent.iter().any(|s| *s == g.grant_id) || st.live.len() >= MAX_LIVE {
            return Err(bad());
        }
        st.spent.push_back(g.grant_id.clone());
        while st.spent.len() > SPENT_MEMORY {
            st.spent.pop_front();
        }
        st.live.push(Live {
            info: v1::GrantInfo {
                grant_id: g.grant_id.clone(),
                scope: g.scope.clone(),
                commands: g.commands.clone(),
                expires_at_ms: g.expires_at_ms,
                signer_device_id: g.signer_device_id.clone(),
                kind: String::new(),
                folder: String::new(),
                remaining: 0,
            },
            deadline: crate::until::Until::new(now_ms, g.expires_at_ms),
            signature: g.signature.clone(),
            since: term.since,
            until: term.until,
            checked,
        });
        drop(st);
        self.approvals.renew_use(&g.signer_device_id);
        Ok(())
    }

    /// Checks again every live grant made or last checked under older trust, or whose signer's term ran out, and ends each one its
    /// signer no longer vouches for (audit F270). Returns the trust generation the live grants now stand under, or `None` when there
    /// are none (then nothing is read). A grant that fails ends for good: trusting its signer again later does not bring it back. Only
    /// while the trusted devices cannot be read none ends (t-13471, [`NodeApprovals::trust_look`]); it stays stale, so it covers nothing.
    fn recheck(&self, now_ms: u64) -> Option<u64> {
        if self.st().live.is_empty() {
            return None;
        }
        // One read of the trusted-devices file (compared with what was read last); signatures are checked only after a change.
        let look = self.approvals.trust_look();
        let generation = self.approvals.trust_generation();
        let stale: Vec<Live> = self
            .st()
            .live
            .iter()
            .filter(|g| g.stale(generation, now_ms))
            .cloned()
            .collect();
        if stale.is_empty() {
            return Some(generation);
        }
        // Checked without holding the grants: the limits may ask the supervisor for an agent's project.
        let verdicts: Vec<(String, Option<(u64, Term)>)> = stale
            .into_iter()
            .map(|g| {
                let verdict = self.still_vouched(&g, now_ms);
                (g.info.grant_id, verdict)
            })
            .collect();
        let known = verdicts.iter().all(|(_, v)| v.is_some())
            || look.is_some() && self.approvals.trust_look() == look;
        let mut st = self.st();
        for (id, verdict) in verdicts {
            match verdict {
                Some((at, term)) => {
                    if let Some(x) = st.live.iter_mut().find(|x| x.info.grant_id == id) {
                        x.checked = x.checked.max(at);
                        x.until = term.until;
                    }
                }
                None if known => st.live.retain(|x| x.info.grant_id != id),
                None => {}
            }
        }
        Some(generation)
    }

    /// Does the grant's signer still vouch for it: its signature verifies under the devices trusted now, in the term it was made in,
    /// before that term ends, and the device may still sign its scope (ADR-0049)? A check, not a use: nothing is renewed.
    fn still_vouched(&self, g: &Live, now_ms: u64) -> Option<(u64, Term)> {
        let i = &g.info;
        let message = signed_message(
            &self.node_id,
            &i.grant_id,
            &i.scope,
            &i.commands,
            i.expires_at_ms,
        );
        let (at, term) = self
            .approvals
            .vouches(&i.signer_device_id, &message, &g.signature)?;
        let holds = term.since == g.since
            && term.until.is_none_or(|u| now_ms < u)
            && self.limits.allows_scope(&i.signer_device_id, &i.scope);
        holds.then_some((at, term))
    }

    /// Live grants, then live helper grants (ADR-0057: `mesh.agent_start` for one agent, ending with it).
    pub fn list(&self, now_ms: u64) -> Vec<v1::GrantInfo> {
        self.recheck(now_ms);
        let mut out: Vec<v1::GrantInfo> = {
            let mut st = self.st();
            st.live.retain(|x| !x.deadline.ended(now_ms));
            // ADR-0041 Amendment A: a grant is listed with the commands it covers, the effect class spelled out.
            st.live
                .iter()
                .map(|x| v1::GrantInfo {
                    commands: SignedCommands(x.info.commands.clone()).shown(),
                    ..x.info.clone()
                })
                .collect()
        };
        out.extend(
            self.approvals
                .helper_grants()
                .into_iter()
                .map(|g| v1::GrantInfo {
                    grant_id: g.id,
                    scope: format!("agent:{}", g.agent.as_str()),
                    commands: vec!["mesh.agent_start".into()],
                    expires_at_ms: 0,
                    signer_device_id: g.signer_device_id,
                    kind: g.kind,
                    folder: g.folder,
                    remaining: g.remaining,
                }),
        );
        out
    }

    /// Ends a grant, or a helper grant by its approval id. An id that is not live is not an error (ending access is always allowed
    /// and idempotent).
    pub fn revoke(&self, grant_id: &str) {
        self.st().live.retain(|x| x.info.grant_id != grant_id);
        self.approvals.revoke_helper_grant(grant_id);
    }

    /// Lets a routed command through, or refuses it with `approval.grant_required`. Commands the policy does not list pass. A grant
    /// covers a command only while its signer still vouches for it ([`Self::recheck`]); when that cannot be told, it does not.
    pub fn gate(&self, c: &Cmd, now_ms: u64) -> Result<(), Error> {
        let name = command_name(c);
        let subject = subject(c);
        // ADR-0041 Amendment A: the gate follows the effect: typing into a terminal agent, whichever command carries it.
        let typing = self.types_into_terminal(name, subject.agent.as_deref());
        if !self
            .policy
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .requires_as(name, typing)
        {
            return Ok(());
        }
        let project = subject.project.clone().or_else(|| {
            let agent = subject.agent.as_deref()?;
            let guard = self.project_of.lock().unwrap_or_else(|e| e.into_inner());
            guard.as_ref().and_then(|f| f(agent))
        });
        let generation = self.recheck(now_ms);
        let mut st = self.st();
        st.live.retain(|x| !x.deadline.ended(now_ms));
        let covered = st.live.iter().any(|x| {
            let g = &x.info;
            generation.is_some_and(|at| !x.stale(at, now_ms))
                && g.commands.iter().any(|p| covers(p, name, typing))
                && match g.scope.split_once(':') {
                    None => g.scope == "node",
                    Some(("agent", id)) => subject.agent.as_deref() == Some(id),
                    // ADR-0115: a grant signed for a GitHub project's id in another case (before this node folded it) is that project's.
                    Some(("project", id)) => project
                        .as_deref()
                        .is_some_and(|p| agora_core::same_project(p, id)),
                    Some(_) => false,
                }
        });
        if covered {
            Ok(())
        } else {
            Err(Error::new(ErrorCode::ApprovalGrantRequired).with("command", name))
        }
    }
}

/// ADR-0169: a flow statement whose shape, flow or hash is not one (`protocol.invalid_message` `field` `flow`).
fn flow_invalid() -> Error {
    Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "flow")
}

/// ADR-0169: a flow statement's signature that does not check (`approval.signature_invalid` `approval_id` `flow`).
fn flow_signature_invalid() -> Error {
    Error::new(ErrorCode::ApprovalSignatureInvalid).with("approval_id", "flow")
}

/// Whether `flow_sha256` is the SHA-256 of `flow`: the owner signs the flow's bytes through their hash, so a checker hashes them itself.
fn flow_hash_ok(s: &agora_protocol::v1::FlowStatement) -> bool {
    s.flow_sha256.as_slice() == ring::digest::digest(&ring::digest::SHA256, &s.flow).as_ref()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::approvals::Verifier;

    struct Fake;
    impl Verifier for Fake {
        fn verify(&self, device: &str, message: &[u8], signature: &[u8]) -> bool {
            device == "dev-1" && sign(message) == signature
        }
    }
    fn sign(message: &[u8]) -> Vec<u8> {
        let mut s = b"secret".to_vec();
        s.extend_from_slice(message);
        s
    }

    const NOW: u64 = 1_000_000;
    const HOUR: u64 = 3_600_000;

    fn grants(policy: &[&str]) -> Grants {
        let approvals = Arc::new(NodeApprovals::new("node-a", Box::new(Fake)));
        Grants::new(
            "node-a",
            approvals,
            SignedCommands(policy.iter().map(|s| (*s).to_string()).collect()),
        )
    }

    /// ADR-0169 Amendment D (t-11088 b4b): what an owner's statement does is the domain its signature holds in: under
    /// `agora-flow-enable-v1` it replaces every flow in force, under `-v2` it adds one beside them (no replaced hash) or replaces the one
    /// named. A hash put beside a signature that does not cover it is a bad signature, a pinned enable with one is refused as invalid. A
    /// limited device is forbidden in either domain, never told its signature is bad. A kept statement is vouched for in either domain.
    #[test]
    fn a_flow_statement_does_what_the_domain_its_signature_holds_in_says() {
        use agora_protocol::flow::{message_of, message_v2_of, specialist_message, Enables};
        use ring::rand::SystemRandom;
        use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};

        let rng = SystemRandom::new();
        let algorithm = &ECDSA_P256_SHA256_FIXED_SIGNING;
        let key = EcdsaKeyPair::generate_pkcs8(algorithm, &rng).unwrap();
        let key = EcdsaKeyPair::from_pkcs8(algorithm, key.as_ref(), &rng).unwrap();
        let dir = std::env::temp_dir().join(format!("agora-flow-domains-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join(crate::approvals::TRUSTED_DEVICES_FILE);
        crate::device_trust::confirm(&file, "dev-1", key.public_key().as_ref(), true).unwrap();
        let checker = grants(&[]).with_owner_file(file.clone());
        let limited = grants(&[])
            .with_owner_file(file.clone())
            .with_limits(Arc::new(crate::limits::DeviceLimits::new(
                [("dev-1".into(), ["p".into()].into())].into(),
            )));
        let flow = b"format = 1\n".to_vec();
        let base = agora_protocol::v1::FlowStatement {
            project_id: "p".into(),
            name: "f".into(),
            flow_sha256: ring::digest::digest(&ring::digest::SHA256, &flow)
                .as_ref()
                .to_vec(),
            flow,
            team_version: 3,
            issued_at_ms: NOW,
            expires_at_ms: NOW + HOUR,
            nonce: "00112233445566778899aabbccddeeff".into(),
            signer_device_id: "dev-1".into(),
            ..Default::default()
        };
        let signed =
            |mut s: agora_protocol::v1::FlowStatement,
             message: &dyn Fn(&agora_protocol::v1::FlowStatement) -> Vec<u8>| {
                s.signature = key.sign(&rng, &message(&s)).unwrap().as_ref().to_vec();
                s
            };
        let replacing = agora_protocol::v1::FlowStatement {
            replaces_flow_sha256: vec![5; 32],
            ..base.clone()
        };
        let v1 = signed(base.clone(), &message_of);
        let adds = signed(base.clone(), &message_v2_of);
        let replaces = signed(replacing.clone(), &message_v2_of);
        let with_hash = |s: &agora_protocol::v1::FlowStatement| agora_protocol::v1::FlowStatement {
            replaces_flow_sha256: vec![5; 32],
            ..s.clone()
        };
        let signature = Error::new(ErrorCode::ApprovalSignatureInvalid).with("approval_id", "flow");
        let forbidden = Error::new(ErrorCode::AuthForbidden).with("action", "flow");
        let invalid = Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "flow");
        assert_eq!(
            checker.flow_statement_action(&v1, NOW),
            Ok(Enables::ReplacesAll)
        );
        assert_eq!(
            checker.flow_statement_action(&adds, NOW),
            Ok(Enables::AddsBeside)
        );
        assert_eq!(
            checker.flow_statement_action(&replaces, NOW),
            Ok(Enables::Replaces([5; 32]))
        );
        for kept in [&v1, &adds, &replaces] {
            assert_eq!(checker.flow_statement_vouched(kept, NOW), Ok(()));
        }
        // A hash added after a v1 or a v2 add was signed, or taken away from a replacement: signed by nobody.
        let stripped = agora_protocol::v1::FlowStatement {
            replaces_flow_sha256: Vec::new(),
            ..replaces.clone()
        };
        for forged in [with_hash(&v1), with_hash(&adds), stripped] {
            assert_eq!(
                checker.flow_statement_action(&forged, NOW),
                Err(signature.clone())
            );
            assert_eq!(
                checker.flow_statement_vouched(&forged, NOW),
                Err(signature.clone())
            );
        }
        // A hash neither empty nor of 32 bytes fails the shape.
        let short = agora_protocol::v1::FlowStatement {
            replaces_flow_sha256: vec![5; 5],
            ..v1.clone()
        };
        assert_eq!(
            checker.flow_statement_action(&short, NOW),
            Err(invalid.clone())
        );
        // A limited device: forbidden in each domain.
        for s in [&v1, &adds, &replaces] {
            assert_eq!(
                limited.flow_statement_action(s, NOW),
                Err(forbidden.clone())
            );
        }
        // A pinned enable is signed in its own domain and replaces every flow in force: a hash beside it is refused.
        let pinned = |s: agora_protocol::v1::FlowStatement| {
            let mut s = agora_protocol::v1::FlowStatement {
                bindings: vec![agora_protocol::v1::FlowRoleBinding {
                    slot: "developer".into(),
                    to: Some(agora_protocol::v1::flow_role_binding::To::Agent(
                        agora_protocol::v1::TeamAgentIdentity {
                            node_id: "node-a".into(),
                            agent_id: "a".into(),
                            first_run_id: vec![1; 16],
                        },
                    )),
                }],
                // The shape asks for a signature's length before the message is made.
                signature: vec![0; 64],
                ..s
            };
            let mut e = agora_protocol::v1::SpecialistFlowEnable {
                statement: Some(s.clone()),
                pins: vec![agora_protocol::v1::SpecialistFlowBinding {
                    slot: "developer".into(),
                    role: Some(agora_protocol::v1::SpecialistRevision { id: 1, revision: 2 }),
                    run_id: vec![1; 16],
                }],
                expected_team_version: 2,
            };
            let message = specialist_message(&e, NOW).unwrap();
            s.signature = key.sign(&rng, &message).unwrap().as_ref().to_vec();
            e.statement = Some(s);
            e
        };
        let ordinary_pinned = pinned(base.clone());
        let hashed_pinned = pinned(replacing);
        let pinned_result = (
            checker.flow_specialist_action(&ordinary_pinned, NOW),
            checker.flow_specialist_action(&hashed_pinned, NOW),
            checker.flow_specialist_vouched(&ordinary_pinned, NOW),
            checker.flow_specialist_vouched(&hashed_pinned, NOW),
        );
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(
            pinned_result,
            (Ok(()), Err(invalid), Ok(()), Err(signature))
        );
    }

    /// ADR-0169 (t-6003 S3b): a flow statement is refused before any signature for its shape, its expiry, or a `flow_sha256` that is not
    /// the hash of its flow; without an owner device this node trusts, it is refused as a signature. The owner-signed path is the control
    /// layer's `FlowEnable` test.
    #[test]
    fn a_flow_statement_is_held_to_its_shape_its_hash_and_an_owner_device() {
        let g = grants(&[]);
        let flow = b"format = 1\n".to_vec();
        let ok = agora_protocol::v1::FlowStatement {
            project_id: "p".into(),
            name: "f".into(),
            flow_sha256: ring::digest::digest(&ring::digest::SHA256, &flow)
                .as_ref()
                .to_vec(),
            flow,
            team_version: 1,
            issued_at_ms: NOW,
            expires_at_ms: NOW + HOUR,
            nonce: "00112233445566778899aabbccddeeff".into(),
            signer_device_id: "dev-1".into(),
            signature: vec![1; 64],
            ..Default::default()
        };
        let code = |r: Result<(), Error>| r.unwrap_err().code;
        let code_of = |r: Result<agora_protocol::flow::Enables, Error>| r.unwrap_err().code;
        // No owner file here: a well-formed statement fails only at the signature.
        assert_eq!(
            code_of(g.flow_statement_action(&ok, NOW)),
            ErrorCode::ApprovalSignatureInvalid
        );
        assert_eq!(
            code(g.flow_statement_vouched(&ok, NOW)),
            ErrorCode::ApprovalSignatureInvalid
        );
        let other_hash = agora_protocol::v1::FlowStatement {
            flow_sha256: vec![0; 32],
            ..ok.clone()
        };
        assert_eq!(
            code_of(g.flow_statement_action(&other_hash, NOW)),
            ErrorCode::ProtocolInvalidMessage
        );
        assert_eq!(
            code(g.flow_statement_vouched(&other_hash, NOW)),
            ErrorCode::ApprovalSignatureInvalid
        );
        assert_eq!(
            code_of(g.flow_statement_action(&ok, NOW + HOUR)),
            ErrorCode::FlowNotEnabled
        );
        assert_eq!(
            code(g.flow_statement_vouched(&ok, NOW + HOUR)),
            ErrorCode::FlowNotEnabled
        );
        // A fresh statement must be signed near this machine's clock; a kept one is not held to that window.
        assert_eq!(
            code_of(g.flow_statement_action(&ok, NOW + HOUR / 2)),
            ErrorCode::ApprovalSignatureInvalid
        );
        let no_project = agora_protocol::v1::FlowStatement {
            project_id: String::new(),
            ..ok.clone()
        };
        assert_eq!(
            code_of(g.flow_statement_action(&no_project, NOW)),
            ErrorCode::ProtocolInvalidMessage
        );
    }

    /// t-3777 (agora-ac): a grant id that a live helper grant (an approval id) or another machine's standing grant holds is refused, so
    /// an End of that id never ends a typing or command grant beside it, nor it beside one.
    #[test]
    fn a_grant_id_a_helper_or_remote_grant_holds_is_refused() {
        let g = grants(&["agent.prompt"]);
        let message =
            crate::approvals::start_signed_message("node-a", "ap-1", true, 3, false, "{}");
        g.approvals.add_helper_grant(
            crate::approvals::HelperGrant {
                id: "ap-1".into(),
                agent: agora_core::AgentId::new("a-1"),
                kind: "codex".into(),
                folder: "/w".into(),
                worktree: false,
                remaining: 2,
                helpers_may_start: false,
                signer_device_id: "dev-1".into(),
            },
            message.clone(),
            sign(&message),
        );
        assert_eq!(
            g.approvals.helper_grants().len(),
            1,
            "the helper grant is live"
        );
        let twin = |g: &Grants, id: &str| {
            matches!(
                g.create(&grant(id, "node", &["agent.prompt"], NOW + HOUR), NOW),
                Err(e) if e.code == ErrorCode::ProtocolInvalidMessage
                    && e.params.get("field")
                        == Some(&agora_protocol::ParamValue::Str("grant_id".into()))
            )
        };
        assert!(twin(&g, "ap-1"), "a helper grant's id");
        assert_eq!(g.list(NOW).len(), 1, "only the helper grant is listed");
        g.create(&grant("g-1", "node", &["agent.prompt"], NOW + HOUR), NOW)
            .unwrap();
        // Ending the typing grant leaves the helper grant.
        g.revoke("g-1");
        assert_eq!(g.approvals.helper_grants().len(), 1);
        // Another machine's standing grant, as the spawner says it holds the id.
        g.set_remote_grant_check(Box::new(|id| id == "rq-1"));
        assert!(twin(&g, "rq-1"), "a remote grant's id");
        g.create(&grant("g-2", "node", &["agent.prompt"], NOW + HOUR), NOW)
            .unwrap();
    }

    #[test]
    fn a_failed_nonce_write_can_be_retried_once_storage_recovers() {
        let dir =
            std::env::temp_dir().join(format!("agora-nonce-write-retry-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("nonces");
        let checker = grants(&[]).with_directory_nonce_file(path.clone());
        let spend = |checker: &Grants| checker.spend_nonce("dev-1", "same", NOW + HOUR, NOW);

        assert_eq!(spend(&checker), Err(NonceSpendError::Unavailable));
        std::fs::create_dir(&dir).unwrap();
        let retry = spend(&checker);
        let reopened = grants(&[]).with_directory_nonce_file(path);
        let already_used = spend(&reopened);
        std::fs::remove_dir_all(&dir).unwrap();

        assert_eq!(retry, Ok(()));
        assert_eq!(already_used, Err(NonceSpendError::Used));
    }

    /// ADR-0169 (t-6004 S4b-2): a flow check's run id is spent once, across a restart, in a store of its own: the owner's signed
    /// actions never see it, and a run id equal to a signed action's nonce is still new.
    #[test]
    fn a_flow_checks_run_id_is_taken_once_in_a_store_of_its_own() {
        let dir = std::env::temp_dir().join(format!("agora-flow-runs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("nonces");
        let checker = grants(&[]).with_directory_nonce_file(path.clone());
        let run = [7u8; 16];
        let code = |r: Result<(), Error>| r.map_err(|e| e.code.as_str().to_string());
        assert_eq!(code(checker.spend_flow_run(&run, NOW + HOUR, NOW)), Ok(()));
        let again = checker.spend_flow_run(&run, NOW + HOUR, NOW).unwrap_err();
        assert_eq!(again.code, ErrorCode::FlowCheckRefused);
        assert!(format!("{:?}", again.params).contains("replayed"));
        // The signed actions' store is another: the same text as a device's nonce is not used there.
        let hex = "07".repeat(16);
        assert_eq!(checker.spend_nonce("flow", &hex, NOW + HOUR, NOW), Ok(()));
        // Kept across a restart, and gone after its end.
        let reopened = grants(&[]).with_directory_nonce_file(path.clone());
        assert!(reopened.spend_flow_run(&run, NOW + HOUR, NOW).is_err());
        assert_eq!(
            code(reopened.spend_flow_run(&run, NOW + 2 * HOUR, NOW + HOUR + 1)),
            Ok(())
        );
        assert!(dir.join("nonces.flow-runs").is_file());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_full_nonce_store_only_reports_known_nonces_as_used() {
        let checker = grants(&[]);
        let expires = NOW + HOUR;
        checker
            .directory_nonces
            .live(NOW)
            .unwrap()
            .extend((0..4096).map(|id| (format!("dev-1:{id}"), expires)));

        assert_eq!(
            checker.spend_nonce("dev-1", "0", expires, NOW),
            Err(NonceSpendError::Used)
        );
        assert_eq!(
            checker.spend_nonce("dev-1", "new", expires, NOW),
            Err(NonceSpendError::Unavailable)
        );
    }

    #[test]
    fn choosing_an_account_requires_an_unlimited_owner_device() {
        use ring::rand::SystemRandom;
        use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};

        let rng = SystemRandom::new();
        let algorithm = &ECDSA_P256_SHA256_FIXED_SIGNING;
        let key = EcdsaKeyPair::generate_pkcs8(algorithm, &rng).unwrap();
        let key = EcdsaKeyPair::from_pkcs8(algorithm, key.as_ref(), &rng).unwrap();
        let dir = std::env::temp_dir().join(format!("agora-account-owner-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join(crate::approvals::TRUSTED_DEVICES_FILE);
        let mark = |owner| {
            crate::device_trust::confirm(&file, "dev-1", key.public_key().as_ref(), owner).unwrap();
        };
        let launch = |account: &str, nonce: &str| {
            let (path, kind, project, expiry) = ("/fixture", "fake", "p", NOW + 1000);
            let msg = if account.is_empty() {
                crate::directory::signed_message(
                    "node-a", "launch", path, kind, project, false, false, nonce, expiry,
                )
            } else {
                crate::directory::launch_signed_message_v5(
                    "node-a",
                    path,
                    kind,
                    project,
                    false,
                    false,
                    &[],
                    &[],
                    &[],
                    account,
                    nonce,
                    expiry,
                )
            };
            Cmd::AgentLaunch(v1::AgentLaunch {
                path: path.into(),
                kind: kind.into(),
                project_id: project.into(),
                account_id: account.into(),
                authorization: Some(v1::DirectoryAuthorization {
                    device_id: "dev-1".into(),
                    nonce: nonce.into(),
                    expires_at_ms: expiry,
                    signature: sign(&msg),
                }),
                ..Default::default()
            })
        };
        let checker = grants(&[]).with_owner_file(file.clone());
        let limited = grants(&[])
            .with_owner_file(file.clone())
            .with_limits(Arc::new(crate::limits::DeviceLimits::new(
                [("dev-1".into(), ["p".into()].into())].into(),
            )));
        let choose = launch("none", &"1".repeat(32));
        mark(false);
        let unmarked = checker.directory_action(&choose, NOW);
        let implied = checker.directory_action(&launch("", &"2".repeat(32)), NOW);
        mark(true);
        let restricted = limited.directory_action(&choose, NOW);
        let allowed = checker.directory_action(&choose, NOW);
        std::fs::remove_dir_all(&dir).unwrap();

        let forbidden = Error::new(ErrorCode::AuthForbidden).with("action", "accounts");
        assert_eq!(unmarked, Err(forbidden.clone()));
        assert_eq!(restricted, Err(forbidden));
        assert_eq!(implied, Ok(()));
        assert_eq!(allowed, Ok(()), "a refusal must leave the nonce available");
    }

    /// t-3542: a signed action refused because its device is limited renews nothing: an endorsed device's trust runs on from a use
    /// (ADR-0061), and a refused request is not one. The same request from the same device, unlimited, renews it.
    #[test]
    fn a_limited_devices_refused_action_does_not_renew_its_trust() {
        use ring::rand::SystemRandom;
        use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};

        let rng = SystemRandom::new();
        let algorithm = &ECDSA_P256_SHA256_FIXED_SIGNING;
        let key = EcdsaKeyPair::generate_pkcs8(algorithm, &rng).unwrap();
        let key = EcdsaKeyPair::from_pkcs8(algorithm, key.as_ref(), &rng).unwrap();
        let h: String = key
            .public_key()
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let dir = std::env::temp_dir().join(format!("agora-limited-renew-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join(crate::approvals::TRUSTED_DEVICES_FILE);
        // dev-1, endorsed by dev-0, trusted for 10 more days: a use renews it to 90.
        let end = now_ms() + 10 * 24 * HOUR;
        std::fs::write(
            &file,
            format!("dev-0 {h}\ndev-1 {h} since=1 expires={end} via=dev-0\n"),
        )
        .unwrap();
        let expires = || {
            crate::device_trust::read_entries(&file)
                .0
                .into_iter()
                .find(|e| e.id == "dev-1")
                .and_then(|e| e.expires_ms)
        };
        let list = |nonce: &str| {
            let expiry = NOW + 1000;
            let msg = crate::directory::signed_message(
                "node-a",
                "workspaces",
                "",
                "",
                "",
                false,
                false,
                nonce,
                expiry,
            );
            Cmd::WorkspacesList(v1::WorkspacesList {
                authorization: Some(v1::DirectoryAuthorization {
                    device_id: "dev-1".into(),
                    nonce: nonce.into(),
                    expires_at_ms: expiry,
                    signature: sign(&msg),
                }),
            })
        };
        let trust = Arc::new(crate::device_trust::DeviceTrust::new("node-a", &file));
        let limited = grants(&[]).with_limits(Arc::new(crate::limits::DeviceLimits::new(
            [("dev-1".into(), ["p".into()].into())].into(),
        )));
        limited.approvals.set_device_trust(Arc::clone(&trust));
        let refused = limited.workspaces_action(&list(&"1".repeat(32)), NOW);
        let after_refusal = expires();
        let unlimited = grants(&[]);
        unlimited.approvals.set_device_trust(trust);
        let allowed = unlimited.workspaces_action(&list(&"2".repeat(32)), NOW);
        let after_use = expires();
        std::fs::remove_dir_all(&dir).unwrap();

        assert_eq!(
            refused,
            Err(Error::new(ErrorCode::AuthForbidden).with("action", "workspaces"))
        );
        assert_eq!(
            after_refusal,
            Some(end),
            "a refused request renewed the device"
        );
        assert_eq!(allowed, Ok(()));
        assert!(
            after_use.is_some_and(|e| e > end),
            "a use renews the device"
        );
    }

    /// ADR-0172 decisions 3 and 4 (t-6009): a routed GitHub connect needs a device this node trusts, signed over exactly this node, this
    /// project and this repository (`project-github-connect-v1`), at most five minutes ahead, with a nonce never used; a device limited
    /// to some projects learns it is forbidden only after a valid signature, and a refusal leaves the nonce unspent. Other commands
    /// pass untouched.
    #[test]
    fn a_github_connect_needs_a_fresh_owner_signature_over_exactly_it() {
        let ask = |device: &str, signed: [&str; 3], nonce: &str, expiry: u64, good: bool| {
            let msg = agora_protocol::github_connect::project_github_connect_message(
                signed[0], signed[1], signed[2], nonce, expiry,
            );
            Cmd::ProjectGithubConnect(v1::ProjectGitHubConnect {
                project_id: "p-1".into(),
                repository: "owner/repo".into(),
                authorization: Some(v1::DirectoryAuthorization {
                    device_id: device.into(),
                    nonce: nonce.into(),
                    expires_at_ms: expiry,
                    signature: if good { sign(&msg) } else { b"forged".to_vec() },
                }),
            })
        };
        const EXACT: [&str; 3] = ["node-a", "p-1", "owner/repo"];
        let n = |c: char| c.to_string().repeat(32);
        let soon = NOW + 60_000;
        let invalid =
            Err(Error::new(ErrorCode::ApprovalSignatureInvalid).with("approval_id", "github"));
        let expired = Err(Error::new(ErrorCode::ApprovalExpired).with("approval_id", "github"));
        let g = grants(&[]);

        let unsigned = Cmd::ProjectGithubConnect(v1::ProjectGitHubConnect {
            project_id: "p-1".into(),
            repository: "owner/repo".into(),
            authorization: None,
        });
        assert_eq!(
            g.github_connect_action(&unsigned, NOW),
            invalid,
            "no authorization"
        );
        assert_eq!(
            g.github_connect_action(&ask("dev-1", EXACT, &n('1'), soon, false), NOW),
            invalid,
            "a bad signature"
        );
        for other in [
            ["node-b", "p-1", "owner/repo"],
            ["node-a", "p-2", "owner/repo"],
            ["node-a", "p-1", "owner/other"],
        ] {
            assert_eq!(
                g.github_connect_action(&ask("dev-1", other, &n('1'), soon, true), NOW),
                invalid,
                "signed over {other:?}"
            );
        }
        // The hub swaps what a valid signature names: the command no longer matches the signed bytes.
        let swapped = |project: &str, repository: &str| {
            let Cmd::ProjectGithubConnect(mut c) = ask("dev-1", EXACT, &n('1'), soon, true) else {
                unreachable!()
            };
            c.project_id = project.into();
            c.repository = repository.into();
            Cmd::ProjectGithubConnect(c)
        };
        assert_eq!(
            g.github_connect_action(&swapped("p-2", "owner/repo"), NOW),
            invalid,
            "another project"
        );
        assert_eq!(
            g.github_connect_action(&swapped("p-1", "owner/other"), NOW),
            invalid,
            "another repository"
        );
        assert_eq!(
            g.github_connect_action(&ask("dev-1", EXACT, &n('1'), NOW, true), NOW),
            expired,
            "expired"
        );
        assert_eq!(
            g.github_connect_action(
                &ask("dev-1", EXACT, &n('1'), NOW + 5 * 60 * 1000 + 1, true),
                NOW
            ),
            expired,
            "more than five minutes ahead"
        );
        assert_eq!(
            g.github_connect_action(&ask("dev-2", EXACT, &n('1'), soon, true), NOW),
            invalid,
            "an untrusted device"
        );
        // None of the refusals above spent the nonce.
        assert_eq!(
            g.github_connect_action(&ask("dev-1", EXACT, &n('1'), soon, true), NOW),
            Ok(())
        );
        assert_eq!(
            g.github_connect_action(&ask("dev-1", EXACT, &n('1'), soon, true), NOW),
            invalid,
            "a replayed nonce"
        );

        let limits = Arc::new(crate::limits::DeviceLimits::new(
            [("dev-1".to_string(), ["p-1".to_string()].into())].into(),
        ));
        let approvals = Arc::new(NodeApprovals::new("node-a", Box::new(Fake)));
        let limited = Grants::new("node-a", approvals, SignedCommands(vec![])).with_limits(limits);
        assert_eq!(
            limited.github_connect_action(&ask("dev-1", EXACT, &n('2'), soon, false), NOW),
            invalid,
            "a limited device with a bad signature learns nothing"
        );
        assert_eq!(
            limited.github_connect_action(&ask("dev-1", EXACT, &n('2'), soon, true), NOW),
            Err(Error::new(ErrorCode::AuthForbidden).with("action", "github")),
            "a limited device, even of this very project"
        );
        assert_eq!(
            g.github_connect_action(&prompt("a-1"), NOW),
            Ok(()),
            "another command"
        );
    }

    /// t-2937: a folder signature outside its time window (a browser clock far off) is refused as expired, not as an untrusted device,
    /// but only once the signature verifies: an untrusted device or a bad signature still reads as `approval.signature_invalid`. The
    /// refusal leaves the nonce unspent.
    #[test]
    fn an_expired_folder_signature_reads_as_expired_only_for_a_trusted_device() {
        let inspect = |device: &str, expiry: u64, good: bool| {
            let nonce = "1".repeat(32);
            let msg = crate::directory::signed_message(
                "node-a", "inspect", "/fixture", "", "", false, false, &nonce, expiry,
            );
            Cmd::DirectoryInspect(v1::DirectoryInspect {
                path: "/fixture".into(),
                authorization: Some(v1::DirectoryAuthorization {
                    device_id: device.into(),
                    nonce,
                    expires_at_ms: expiry,
                    signature: if good { sign(&msg) } else { b"forged".to_vec() },
                }),
                ..Default::default()
            })
        };
        let checker = grants(&[]);
        let expired = Error::new(ErrorCode::ApprovalExpired).with("approval_id", "directory");
        let untrusted =
            Error::new(ErrorCode::ApprovalSignatureInvalid).with("approval_id", "directory");
        let past = checker.directory_action(&inspect("dev-1", NOW, true), NOW);
        let ahead = checker.directory_action(&inspect("dev-1", NOW + 5 * 60 * 1000 + 1, true), NOW);
        let stranger = checker.directory_action(&inspect("dev-2", NOW - 1, true), NOW);
        let forged = checker.directory_action(&inspect("dev-1", NOW - 1, false), NOW);
        let fresh = checker.directory_action(&inspect("dev-1", NOW + 1000, true), NOW);

        assert_eq!(past, Err(expired.clone()));
        assert_eq!(ahead, Err(expired));
        assert_eq!(stranger, Err(untrusted.clone()));
        assert_eq!(forged, Err(untrusted));
        assert_eq!(
            fresh,
            Ok(()),
            "an expired refusal must leave the nonce available"
        );
    }

    /// ADR-0154: a launch that picked an earlier conversation verifies only over `directory-action-v6` (so no hub can add, swap or
    /// drop the session), refuses a session id that could shift the NUL-joined fields before building the message, and needs an
    /// unlimited device marked as the owner's own; so does the list of a kind's conversations (`sessions`).
    #[test]
    fn a_picked_conversation_is_signed_over_v6_and_is_the_owners_alone() {
        use ring::rand::SystemRandom;
        use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};

        let rng = SystemRandom::new();
        let algorithm = &ECDSA_P256_SHA256_FIXED_SIGNING;
        let key = EcdsaKeyPair::generate_pkcs8(algorithm, &rng).unwrap();
        let key = EcdsaKeyPair::from_pkcs8(algorithm, key.as_ref(), &rng).unwrap();
        let dir = std::env::temp_dir().join(format!("agora-session-owner-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join(crate::approvals::TRUSTED_DEVICES_FILE);
        let mark = |owner| {
            crate::device_trust::confirm(&file, "dev-1", key.public_key().as_ref(), owner).unwrap();
        };
        let (path, kind, project, expiry) = ("/fixture", "fake", "p", NOW + 1000);
        // Signed over `signed`, sent with `sent` as its session.
        let launch = |signed: &str, sent: &str, nonce: &str| {
            let msg = if signed.is_empty() {
                crate::directory::signed_message(
                    "node-a", "launch", path, kind, project, false, false, nonce, expiry,
                )
            } else {
                crate::directory::launch_signed_message_v6(
                    "node-a",
                    path,
                    kind,
                    project,
                    false,
                    false,
                    &[],
                    &[],
                    &[],
                    "",
                    signed,
                    nonce,
                    expiry,
                )
            };
            Cmd::AgentLaunch(v1::AgentLaunch {
                path: path.into(),
                kind: kind.into(),
                project_id: project.into(),
                resume_session_id: sent.into(),
                authorization: Some(v1::DirectoryAuthorization {
                    device_id: "dev-1".into(),
                    nonce: nonce.into(),
                    expires_at_ms: expiry,
                    signature: sign(&msg),
                }),
                ..Default::default()
            })
        };
        let list = |signed_path: &str, sent_path: &str, nonce: &str| v1::AgentSessions {
            kind: kind.into(),
            path: sent_path.into(),
            account_id: String::new(),
            authorization: Some(v1::DirectoryAuthorization {
                device_id: "dev-1".into(),
                nonce: nonce.into(),
                expires_at_ms: expiry,
                signature: sign(&crate::directory::signed_message(
                    "node-a",
                    "sessions",
                    signed_path,
                    kind,
                    "",
                    false,
                    false,
                    nonce,
                    expiry,
                )),
            }),
        };
        let checker = grants(&[]).with_owner_file(file.clone());
        let limited = grants(&[])
            .with_owner_file(file.clone())
            .with_limits(Arc::new(crate::limits::DeviceLimits::new(
                [("dev-1".into(), ["p".into()].into())].into(),
            )));
        let id = "0f3c2a9e-1b2d-4c5e-8f00-123456789abc";
        let n = |c: char| c.to_string().repeat(32);
        let bad = Error::new(ErrorCode::ApprovalSignatureInvalid).with("approval_id", "directory");
        let forbidden = Error::new(ErrorCode::AuthForbidden).with("action", "sessions");

        mark(false);
        let unmarked = checker.directory_action(&launch(id, id, &n('1')), NOW);
        let unmarked_list = checker.sessions_action(&list(path, path, &n('2')), NOW);
        mark(true);
        let restricted = limited.directory_action(&launch(id, id, &n('1')), NOW);
        let restricted_list = limited.sessions_action(&list(path, path, &n('2')), NOW);
        // A signature over no session (v1) does not carry one, nor over another one; one over a session does not start without it.
        let added = checker.directory_action(&launch("", id, &n('3')), NOW);
        let swapped = checker.directory_action(&launch(id, "other-session", &n('4')), NOW);
        let dropped = checker.directory_action(&launch(id, "", &n('5')), NOW);
        // NUL or an over-long id is refused before the message is built, even signed as sent.
        let nul = format!("{id}\0x");
        let shifted = checker.directory_action(&launch(&nul, &nul, &n('6')), NOW);
        let long = "a".repeat(129);
        let too_long = checker.directory_action(&launch(&long, &long, &n('7')), NOW);
        let other_folder = checker.sessions_action(&list("/elsewhere", path, &n('8')), NOW);
        let no_folder = checker.sessions_action(&list("", "", &n('9')), NOW);
        let allowed = checker.directory_action(&launch(id, id, &n('1')), NOW);
        let allowed_list = checker.sessions_action(&list(path, path, &n('2')), NOW);
        let replayed = checker.directory_action(&launch(id, id, &n('1')), NOW);
        std::fs::remove_dir_all(&dir).unwrap();

        assert_eq!(unmarked, Err(forbidden.clone()));
        assert_eq!(unmarked_list, Err(forbidden.clone()));
        assert_eq!(restricted, Err(forbidden.clone()));
        assert_eq!(restricted_list, Err(forbidden));
        for (name, got) in [
            ("added", added),
            ("swapped", swapped),
            ("dropped", dropped),
            ("shifted", shifted),
            ("too long", too_long),
            ("replayed", replayed),
        ] {
            assert_eq!(got, Err(bad.clone()), "{name}");
        }
        let bad_list =
            Error::new(ErrorCode::ApprovalSignatureInvalid).with("approval_id", "sessions");
        assert_eq!(other_folder, Err(bad_list.clone()));
        assert_eq!(no_folder, Err(bad_list));
        assert_eq!(allowed, Ok(()), "a refusal must leave the nonce available");
        assert_eq!(allowed_list, Ok(()));
    }

    #[test]
    fn a_local_return_with_words_is_signed_with_them_and_bad_words_are_said_as_such() {
        // t-17355 (ADR-0125 Amendment E): the v2 bytes cover the words; a v2 signature over other words, or a v1 one, holds for no
        // request with words, and a request without words still takes v1 only.
        use ring::rand::SystemRandom;
        use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};
        let rng = SystemRandom::new();
        let algorithm = &ECDSA_P256_SHA256_FIXED_SIGNING;
        let bytes = EcdsaKeyPair::generate_pkcs8(algorithm, &rng).unwrap();
        let key = EcdsaKeyPair::from_pkcs8(algorithm, bytes.as_ref(), &rng).unwrap();
        let dir =
            std::env::temp_dir().join(format!("agora-local-review-words-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join(crate::approvals::TRUSTED_DEVICES_FILE);
        let fixtures: serde_json::Value = serde_json::from_str(include_str!(
            "../../../schema/fixtures/signing/local-task-review-v2.json"
        ))
        .unwrap();
        for case in fixtures["cases"].as_array().unwrap() {
            let field = |key: &str| case[key].as_str().unwrap();
            let (device, writer) = (field("device"), field("writer"));
            crate::device_trust::confirm(&file, device, key.public_key().as_ref(), true).unwrap();
            let check = Grants::new(
                writer,
                Arc::new(NodeApprovals::new(writer, Box::new(Fake))),
                SignedCommands::default(),
            )
            .with_owner_file(file.clone())
            .with_directory_nonce_file(dir.join(format!("nonces-{writer}")));
            let mut request = v1::LocalTaskReviewDecide {
                project_id: field("project").into(),
                task_id: field("task").into(),
                report_revision: field("report_revision").parse().unwrap(),
                decision: v1::TaskReviewDecision::Return as i32,
                authorization: Some(v1::DirectoryAuthorization {
                    device_id: device.into(),
                    nonce: field("nonce").into(),
                    expires_at_ms: field("expires_at_ms").parse().unwrap(),
                    signature: Vec::new(),
                }),
                return_note: field("return_note").into(),
            };
            let now = request.authorization.as_ref().unwrap().expires_at_ms - 1;
            let v2 = agora_protocol::local_review::signed_message_v2(writer, &request).unwrap();
            let hex: String = v2.iter().map(|b| format!("{b:02x}")).collect();
            assert_eq!(hex, field("hex"), "{}", field("name"));
            let sign = |message: &[u8]| key.sign(&rng, message).unwrap().as_ref().to_vec();
            let code = |request: &v1::LocalTaskReviewDecide| {
                check.local_review_decision(request, now).unwrap_err().code
            };
            // Signed without the words (v1 bytes): refused with them.
            let mut bare = request.clone();
            bare.return_note.clear();
            let v1_bytes = agora_protocol::local_review::signed_message(writer, &bare).unwrap();
            request.authorization.as_mut().unwrap().signature = sign(&v1_bytes);
            assert_eq!(code(&request), ErrorCode::ApprovalSignatureInvalid);
            // Signed over other words: refused.
            let mut other = request.clone();
            other.return_note.push('!');
            let other_bytes =
                agora_protocol::local_review::signed_message_v2(writer, &other).unwrap();
            request.authorization.as_mut().unwrap().signature = sign(&other_bytes);
            assert_eq!(code(&request), ErrorCode::ApprovalSignatureInvalid);
            // The words taken away from a v2 signature: refused too, as v1 bytes are another domain.
            request.authorization.as_mut().unwrap().signature = sign(&v2);
            let mut stripped = request.clone();
            stripped.return_note.clear();
            assert_eq!(code(&stripped), ErrorCode::ApprovalSignatureInvalid);
            // Words the board would refuse are said as such, whatever was signed: too long, a control character, with an Accept.
            for (note, decision) in [
                ("x".repeat(1025), v1::TaskReviewDecision::Return),
                ("tab\there".to_owned(), v1::TaskReviewDecision::Return),
                ("ok".to_owned(), v1::TaskReviewDecision::Accept),
            ] {
                let mut bad = request.clone();
                bad.return_note = note;
                bad.decision = decision as i32;
                let error = check.local_review_decision(&bad, now).unwrap_err();
                assert_eq!(error.code, ErrorCode::ProtocolInvalidMessage);
                assert_eq!(
                    error.params.get("field"),
                    Some(&agora_protocol::ParamValue::Str("return_note".into()))
                );
            }
            // The words as signed: taken, once.
            assert_eq!(check.local_review_decision(&request, now).unwrap(), device);
            assert_eq!(code(&request), ErrorCode::ApprovalSignatureInvalid);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn local_review_decisions_bind_the_board_and_require_a_fresh_owner_signature() {
        use ring::rand::SystemRandom;
        use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};
        let rng = SystemRandom::new();
        let algorithm = &ECDSA_P256_SHA256_FIXED_SIGNING;
        let bytes = EcdsaKeyPair::generate_pkcs8(algorithm, &rng).unwrap();
        let key = EcdsaKeyPair::from_pkcs8(algorithm, bytes.as_ref(), &rng).unwrap();
        let dir =
            std::env::temp_dir().join(format!("agora-local-review-auth-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join(crate::approvals::TRUSTED_DEVICES_FILE);

        let fixtures: serde_json::Value = serde_json::from_str(include_str!(
            "../../../schema/fixtures/signing/local-task-review-v1.json"
        ))
        .unwrap();
        for case in fixtures["cases"].as_array().unwrap() {
            let field = |key: &str| case[key].as_str().unwrap();
            let device = field("device");
            let writer = field("writer");
            crate::device_trust::confirm(&file, device, key.public_key().as_ref(), true).unwrap();
            let verifier = || {
                Grants::new(
                    writer,
                    Arc::new(NodeApprovals::new(writer, Box::new(Fake))),
                    SignedCommands::default(),
                )
                .with_owner_file(file.clone())
                .with_directory_nonce_file(dir.join("nonces"))
            };
            let check = verifier();
            let mut request = v1::LocalTaskReviewDecide {
                project_id: field("project").into(),
                task_id: field("task").into(),
                report_revision: field("report_revision").parse().unwrap(),
                decision: if field("decision") == "accept" {
                    v1::TaskReviewDecision::Accept as i32
                } else {
                    v1::TaskReviewDecision::Return as i32
                },
                authorization: Some(v1::DirectoryAuthorization {
                    device_id: device.into(),
                    nonce: field("nonce").into(),
                    expires_at_ms: field("expires_at_ms").parse().unwrap(),
                    signature: Vec::new(),
                }),
                return_note: String::new(),
            };
            let message = agora_protocol::local_review::signed_message(writer, &request).unwrap();
            let hex: String = message.iter().map(|b| format!("{b:02x}")).collect();
            assert_eq!(hex, field("hex"), "{}", field("name"));
            let authorization = request.authorization.as_mut().unwrap();
            let expiry = authorization.expires_at_ms;
            authorization.signature = key.sign(&rng, &message).unwrap().as_ref().to_vec();
            let now = expiry - 1;
            let invalid = |grants: &Grants, request: &v1::LocalTaskReviewDecide, at| {
                assert_eq!(
                    grants.local_review_decision(request, at).unwrap_err().code,
                    ErrorCode::ApprovalSignatureInvalid
                );
            };
            let resign = |request: &mut v1::LocalTaskReviewDecide| {
                let message =
                    agora_protocol::local_review::signed_message(writer, request).unwrap();
                request.authorization.as_mut().unwrap().signature =
                    key.sign(&rng, &message).unwrap().as_ref().to_vec();
            };

            let mut changed = request.clone();
            changed.project_id.push('x');
            invalid(&check, &changed, now);
            changed = request.clone();
            changed.task_id.push('x');
            invalid(&check, &changed, now);
            changed = request.clone();
            changed.report_revision += 1;
            invalid(&check, &changed, now);
            changed = request.clone();
            changed.decision = if request.decision() == v1::TaskReviewDecision::Accept {
                v1::TaskReviewDecision::Return as i32
            } else {
                v1::TaskReviewDecision::Accept as i32
            };
            invalid(&check, &changed, now);
            let wrong_writer = grants(&[]).with_owner_file(file.clone());
            invalid(&wrong_writer, &request, now);
            invalid(&check, &request, expiry);
            changed = request.clone();
            changed.authorization.as_mut().unwrap().expires_at_ms = now + 5 * 60 * 1000 + 1;
            resign(&mut changed);
            invalid(&check, &changed, now);

            let mut unsigned = request.clone();
            unsigned.authorization.as_mut().unwrap().signature[0] ^= 1;
            invalid(&check, &unsigned, now);
            crate::device_trust::confirm(&file, device, key.public_key().as_ref(), false).unwrap();
            invalid(&check, &unsigned, now);
            assert_eq!(
                check.local_review_decision(&request, now).unwrap_err().code,
                ErrorCode::AuthForbidden
            );
            crate::device_trust::confirm(&file, device, key.public_key().as_ref(), true).unwrap();
            let limited = verifier().with_limits(Arc::new(crate::limits::DeviceLimits::new(
                [(device.to_string(), [field("project").to_string()].into())].into(),
            )));
            invalid(&limited, &unsigned, now);
            assert_eq!(
                limited
                    .local_review_decision(&request, now)
                    .unwrap_err()
                    .code,
                ErrorCode::AuthForbidden
            );

            assert_eq!(check.local_review_decision(&request, now).unwrap(), device);
            invalid(&check, &request, now);
            invalid(&verifier(), &request, now);
            request.authorization.as_mut().unwrap().nonce = "f".repeat(32);
            resign(&mut request);
            let issued_at_ms = now.max(super::now_ms());
            let mut revocation = v1::DeviceRevocation {
                device_id: device.into(),
                revoker_device_id: device.into(),
                issued_at_ms,
                signature: Vec::new(),
            };
            revocation.signature = key
                .sign(&rng, &crate::device_trust::revoke_message(&revocation))
                .unwrap()
                .as_ref()
                .to_vec();
            crate::device_trust::DeviceTrust::new(writer, &file)
                .revoke(&revocation, issued_at_ms)
                .unwrap();
            invalid(&check, &request, now);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// ADR-0163 Amendment B: a person's finish binds this machine, the project, the task, the target, the claim it read and its reason,
    /// and needs a fresh signature of a trusted, unlimited owner device, spent once.
    #[test]
    fn a_persons_finish_binds_the_board_and_requires_a_fresh_owner_signature() {
        use ring::rand::SystemRandom;
        use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};
        let rng = SystemRandom::new();
        let algorithm = &ECDSA_P256_SHA256_FIXED_SIGNING;
        let bytes = EcdsaKeyPair::generate_pkcs8(algorithm, &rng).unwrap();
        let key = EcdsaKeyPair::from_pkcs8(algorithm, bytes.as_ref(), &rng).unwrap();
        let dir =
            std::env::temp_dir().join(format!("agora-board-finish-auth-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir(&dir).unwrap();

        let fixtures: serde_json::Value = serde_json::from_str(include_str!(
            "../../../schema/fixtures/signing/board-finish-v1.json"
        ))
        .unwrap();
        // Each case in a folder of its own: a case revokes its device, and a later case signs with the same id.
        for (n, case) in fixtures["cases"].as_array().unwrap().iter().enumerate() {
            let dir = dir.join(n.to_string());
            std::fs::create_dir(&dir).unwrap();
            let file = dir.join(crate::approvals::TRUSTED_DEVICES_FILE);
            let field = |key: &str| case[key].as_str().unwrap();
            let device = field("device");
            let writer = field("writer");
            let project = field("project");
            crate::device_trust::confirm(&file, device, key.public_key().as_ref(), true).unwrap();
            let verifier = || {
                Grants::new(
                    writer,
                    Arc::new(NodeApprovals::new(writer, Box::new(Fake))),
                    SignedCommands::default(),
                )
                .with_owner_file(file.clone())
                .with_directory_nonce_file(dir.join("nonces"))
            };
            let check = verifier();
            let mut finish = v1::BoardTaskFinish {
                task_id: field("task").into(),
                target: if field("target") == "done" {
                    v1::TaskFinishTarget::Done as i32
                } else {
                    v1::TaskFinishTarget::Review as i32
                },
                claim_revision: field("claim_revision").parse().unwrap(),
                reason: field("reason").into(),
                authorization: Some(v1::DirectoryAuthorization {
                    device_id: device.into(),
                    nonce: field("nonce").into(),
                    expires_at_ms: field("expires_at_ms").parse().unwrap(),
                    signature: Vec::new(),
                }),
            };
            let message =
                agora_protocol::board_finish::signed_message(writer, project, &finish).unwrap();
            let hex: String = message.iter().map(|b| format!("{b:02x}")).collect();
            assert_eq!(hex, field("hex"), "{}", field("name"));
            let authorization = finish.authorization.as_mut().unwrap();
            let expiry = authorization.expires_at_ms;
            authorization.signature = key.sign(&rng, &message).unwrap().as_ref().to_vec();
            let now = expiry - 1;
            let invalid = |grants: &Grants, project: &str, finish: &v1::BoardTaskFinish, at| {
                assert_eq!(
                    grants.board_finish(project, finish, at).unwrap_err().code,
                    ErrorCode::ApprovalSignatureInvalid
                );
            };
            let resign = |finish: &mut v1::BoardTaskFinish| {
                let message =
                    agora_protocol::board_finish::signed_message(writer, project, finish).unwrap();
                finish.authorization.as_mut().unwrap().signature =
                    key.sign(&rng, &message).unwrap().as_ref().to_vec();
            };

            // Each bound field, another project and another machine.
            invalid(&check, &format!("{project}x"), &finish, now);
            let mut changed = finish.clone();
            changed.task_id.push('x');
            invalid(&check, project, &changed, now);
            changed = finish.clone();
            changed.target = if finish.target() == v1::TaskFinishTarget::Done {
                v1::TaskFinishTarget::Review as i32
            } else {
                v1::TaskFinishTarget::Done as i32
            };
            invalid(&check, project, &changed, now);
            changed = finish.clone();
            changed.claim_revision += 1;
            invalid(&check, project, &changed, now);
            changed = finish.clone();
            changed.reason.push('x');
            invalid(&check, project, &changed, now);
            let wrong_writer = grants(&[]).with_owner_file(file.clone());
            invalid(&wrong_writer, project, &finish, now);
            // Unsigned, an unknown target, a reason over the bound, expired, or expiring too far ahead.
            changed = finish.clone();
            changed.authorization = None;
            invalid(&check, project, &changed, now);
            changed = finish.clone();
            changed.target = v1::TaskFinishTarget::Unspecified as i32;
            invalid(&check, project, &changed, now);
            changed = finish.clone();
            changed.reason = "x".repeat(agora_mesh::mcp::TASK_RELEASE_REASON_BYTES + 1);
            resign(&mut changed);
            invalid(&check, project, &changed, now);
            invalid(&check, project, &finish, expiry);
            changed = finish.clone();
            changed.authorization.as_mut().unwrap().expires_at_ms = now + 5 * 60 * 1000 + 1;
            resign(&mut changed);
            invalid(&check, project, &changed, now);

            // A changed signature; a device no longer trusted, or one limited to projects, is forbidden.
            let mut flipped = finish.clone();
            flipped.authorization.as_mut().unwrap().signature[0] ^= 1;
            invalid(&check, project, &flipped, now);
            crate::device_trust::confirm(&file, device, key.public_key().as_ref(), false).unwrap();
            invalid(&check, project, &flipped, now);
            assert_eq!(
                check.board_finish(project, &finish, now).unwrap_err().code,
                ErrorCode::AuthForbidden
            );
            crate::device_trust::confirm(&file, device, key.public_key().as_ref(), true).unwrap();
            let limited = verifier().with_limits(Arc::new(crate::limits::DeviceLimits::new(
                [(device.to_string(), [project.to_string()].into())].into(),
            )));
            assert_eq!(
                limited
                    .board_finish(project, &finish, now)
                    .unwrap_err()
                    .code,
                ErrorCode::AuthForbidden
            );

            // Taken once: the same nonce is refused again, here and by a fresh check over the same nonce file.
            assert_eq!(check.board_finish(project, &finish, now).unwrap(), device);
            invalid(&check, project, &finish, now);
            invalid(&verifier(), project, &finish, now);

            // A revoked device signs nothing.
            finish.authorization.as_mut().unwrap().nonce = "f".repeat(32);
            resign(&mut finish);
            let issued_at_ms = now.max(super::now_ms());
            let mut revocation = v1::DeviceRevocation {
                device_id: device.into(),
                revoker_device_id: device.into(),
                issued_at_ms,
                signature: Vec::new(),
            };
            revocation.signature = key
                .sign(&rng, &crate::device_trust::revoke_message(&revocation))
                .unwrap()
                .as_ref()
                .to_vec();
            crate::device_trust::DeviceTrust::new(writer, &file)
                .revoke(&revocation, issued_at_ms)
                .unwrap();
            invalid(&check, project, &finish, now);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn grant(id: &str, scope: &str, commands: &[&str], expires: u64) -> v1::GrantCreate {
        let commands: Vec<String> = commands.iter().map(|s| (*s).to_string()).collect();
        let signature = sign(&signed_message("node-a", id, scope, &commands, expires));
        v1::GrantCreate {
            grant_id: id.into(),
            scope: scope.into(),
            commands,
            expires_at_ms: expires,
            signer_device_id: "dev-1".into(),
            signature,
        }
    }

    fn prompt(agent: &str) -> Cmd {
        Cmd::AgentPrompt(v1::AgentPrompt {
            attachment_ids: Vec::new(),
            agent_id: agent.into(),
            text: "hi".into(),
        })
    }

    fn typing(agent: &str) -> Cmd {
        Cmd::TerminalInput(v1::TerminalInput {
            terminal_id: format!("t-{agent}"),
            data: b"ls\n".to_vec(),
        })
    }

    fn refused(r: Result<(), Error>) -> bool {
        matches!(r, Err(e) if e.code == ErrorCode::ApprovalGrantRequired)
    }

    /// ADR-0041 Amendment B, A2 (t-3740): the node follows its policy file's `signed_commands` line with no restart (`agora node typing
    /// free`, then `ask`). Fail-closed (agora-ac's F1): a set that gates more applies at the first read; one that ungates anything only
    /// when the same text is read twice, so a file seen empty or half written once changes nothing. A file that cannot be read gates
    /// everything that changes something at once, beside the set in force, and a missing one, seen twice, gates nothing.
    #[test]
    fn the_signed_commands_line_is_followed_with_no_restart_and_ungates_only_on_a_second_equal_read(
    ) {
        let dir = std::env::temp_dir().join(format!("agora-follow-policy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(crate::daemon::POLICY_FILE);
        let text = "mesh.remote = true\nsigned_commands = files.write, agent.prompt\n";
        std::fs::write(&file, text).unwrap();
        let g = grants(&["files.write", "agent.prompt"]).with_policy_file(file.clone());
        assert_eq!(g.follow_policy(), None, "the set the node started with");
        assert!(refused(g.gate(&typing("a-1"), NOW)));
        // Seen truncated, or half written, once: nothing changes, and the whole text back changes nothing either.
        for half in ["", "mesh.remote = true\nsigned_commands = files.wr"] {
            std::fs::write(&file, half).unwrap();
            assert_eq!(g.follow_policy(), None, "{half:?}");
            assert!(refused(g.gate(&typing("a-1"), NOW)), "{half:?}");
            std::fs::write(&file, text).unwrap();
            assert_eq!(g.follow_policy(), None);
            assert_eq!(g.follow_policy(), None);
            assert!(refused(g.gate(&typing("a-1"), NOW)));
        }
        // `free`: it ungates, so it applies at the second equal read.
        let freed = crate::typing::free(text).unwrap().unwrap();
        std::fs::write(&file, &freed).unwrap();
        assert_eq!(g.follow_policy(), None, "read once");
        assert!(refused(g.gate(&typing("a-1"), NOW)));
        assert_eq!(
            g.follow_policy(),
            Some(SignedCommands(vec!["files.write".into()]))
        );
        assert_eq!(g.gate(&typing("a-1"), NOW), Ok(()));
        assert_eq!(g.gate(&prompt("a-1"), NOW), Ok(()));
        assert_eq!(g.follow_policy(), None, "nothing changed");
        // Unreadable (a folder in its place): it may say anything, so everything that changes something is gated at once, beside
        // the set in force (agent-191's call on agora-ac's N1), and once only: reading it unreadable again changes nothing.
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        assert_eq!(
            g.follow_policy(),
            Some({
                let mut all = SignedCommands(vec!["files.write".into()]);
                all.0.extend(
                    SignedCommands::team_default()
                        .0
                        .into_iter()
                        .filter(|c| c != "files.write"),
                );
                all
            })
        );
        assert!(refused(g.gate(&typing("a-1"), NOW)));
        assert_eq!(g.follow_policy(), None, "once");
        // Readable again with the text it had: that gates less, so it waits for the second equal read.
        std::fs::remove_dir(&file).unwrap();
        std::fs::write(&file, &freed).unwrap();
        assert_eq!(g.follow_policy(), None, "read once");
        assert!(refused(g.gate(&typing("a-1"), NOW)));
        assert_eq!(
            g.follow_policy(),
            Some(SignedCommands(vec!["files.write".into()]))
        );
        assert_eq!(g.gate(&typing("a-1"), NOW), Ok(()));
        std::fs::remove_file(&file).unwrap();
        // `ask`: it gates more, so it applies at the first read.
        std::fs::write(&file, crate::typing::ask(&freed).unwrap()).unwrap();
        assert_eq!(
            g.follow_policy(),
            Some(SignedCommands(vec![
                "files.write".into(),
                "terminal.input".into()
            ]))
        );
        assert!(refused(g.gate(&typing("a-1"), NOW)));
        assert!(refused(g.gate(&prompt("a-1"), NOW)), "the whole class");
        // Gone: as a node that starts with no policy file, nothing is gated, once it is seen gone twice.
        std::fs::remove_file(&file).unwrap();
        assert_eq!(g.follow_policy(), None);
        assert!(refused(g.gate(&typing("a-1"), NOW)));
        assert_eq!(g.follow_policy(), Some(SignedCommands::default()));
        assert_eq!(g.gate(&typing("a-1"), NOW), Ok(()));
        // The step after t-3740: a `signed_commands` line the parser cannot take gates everything that changes something; that gates
        // more, so it applies at the first read, and fixing the line (which ungates) waits for the second.
        std::fs::write(&file, "signed_commands terminal.input\n").unwrap();
        assert_eq!(g.follow_policy(), Some(SignedCommands::team_default()));
        assert!(refused(g.gate(&typing("a-1"), NOW)));
        std::fs::write(&file, "signed_commands = files.write\n").unwrap();
        assert_eq!(g.follow_policy(), None);
        assert!(refused(g.gate(&typing("a-1"), NOW)));
        assert_eq!(
            g.follow_policy(),
            Some(SignedCommands(vec!["files.write".into()]))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0041 Amendment C (t-3922): the mode the node says moves with the set in force, never ahead of it: the one it started with,
    /// a text that ungates only at its second equal read, one that gates and a file that cannot be read at once, a device limited to
    /// projects as `TEAM`, and a line it cannot parse with its own reason.
    #[test]
    fn the_typing_mode_moves_with_the_set_in_force_and_never_ahead_of_it() {
        use crate::daemon::SignedUnread;
        use crate::typing::Typing;
        let dir = std::env::temp_dir().join(format!("agora-typing-mode-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(crate::daemon::POLICY_FILE);
        let asks = "signed_commands = files.write, terminal.input\n";
        std::fs::write(&file, asks).unwrap();
        assert_eq!(
            grants(&[]).with_policy_file(file.clone()).typing(),
            None,
            "not known before a text applies"
        );
        let g = grants(&["files.write", "terminal.input"])
            .with_policy_file(file.clone())
            .with_typing(Typing::Asks);
        assert_eq!(g.typing(), Some(Typing::Asks), "the one it started with");
        g.follow_policy();
        assert_eq!(g.typing(), Some(Typing::Asks));
        // `free` ungates: said only once it applies.
        std::fs::write(&file, crate::typing::free(asks).unwrap().unwrap()).unwrap();
        g.follow_policy();
        assert_eq!(g.typing(), Some(Typing::Asks), "read once");
        assert!(refused(g.gate(&typing("a-1"), NOW)));
        g.follow_policy();
        assert_eq!(g.typing(), Some(Typing::NeverAsks));
        assert_eq!(g.gate(&typing("a-1"), NOW), Ok(()));
        // A device limited to projects gates at once, whatever the line says.
        std::fs::write(
            &file,
            "device.web-1.projects = shop\nsigned_commands = files.write\n",
        )
        .unwrap();
        g.follow_policy();
        assert_eq!(g.typing(), Some(Typing::TeamAsks));
        assert!(refused(g.gate(&typing("a-1"), NOW)));
        // A file that cannot be read: at once, with its own reason.
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        g.follow_policy();
        assert_eq!(g.typing(), Some(Typing::UnreadAsks(SignedUnread::File)));
        std::fs::remove_dir(&file).unwrap();
        // A line it cannot parse gates more, so at once, with the line's reason.
        std::fs::write(&file, "signed_commands terminal.input\n").unwrap();
        g.follow_policy();
        assert_eq!(g.typing(), Some(Typing::UnreadAsks(SignedUnread::Line)));
        // Fixed to a line that ungates typing: the second equal read.
        std::fs::write(&file, "signed_commands = files.write\n").unwrap();
        g.follow_policy();
        assert_eq!(g.typing(), Some(Typing::UnreadAsks(SignedUnread::Line)));
        g.follow_policy();
        assert_eq!(g.typing(), Some(Typing::NeverAsks));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_signed_bytes_are_the_ones_the_web_client_builds() {
        // The same literal is asserted in apps/web/src/net/grant.test.ts: both sides must agree byte for byte.
        let m = signed_message(
            "laptop",
            "g1",
            "agent:a-1",
            &["agent.prompt".to_string(), "terminal.input".to_string()],
            1234,
        );
        assert_eq!(
            m,
            b"agora-grant-v1\0laptop\0g1\0agent:a-1\0agent.prompt,terminal.input\x001234".to_vec()
        );
    }

    #[test]
    fn without_the_policy_line_nothing_changes() {
        let g = grants(&[]);
        assert!(g.gate(&prompt("a-1"), NOW).is_ok());
        assert!(g.gate(&typing("a-1"), NOW).is_ok());
    }

    #[test]
    fn a_listed_command_without_a_grant_is_refused_and_unlisted_ones_pass() {
        let g = grants(&["agent.prompt", "terminal.*"]);
        assert!(refused(g.gate(&prompt("a-1"), NOW)));
        assert!(refused(g.gate(&typing("a-1"), NOW)));
        let list = Cmd::AgentList(v1::AgentList::default());
        assert!(g.gate(&list, NOW).is_ok(), "reading stays free");
    }

    fn stop(agent: &str) -> Cmd {
        Cmd::AgentStop(v1::AgentStop {
            agent_id: agent.into(),
            ..Default::default()
        })
    }

    fn dispatch(agent: &str) -> Cmd {
        Cmd::TaskDispatch(v1::TaskDispatch {
            replace_claim_revision: 0,
            agent_id: agent.into(),
            ..Default::default()
        })
    }

    #[test]
    fn a_valid_grant_allows_its_scope_and_commands_only() {
        let g = grants(&["agent.stop", "terminal.input"]);
        g.create(
            &grant("g1", "agent:a-1", &["terminal.input"], NOW + HOUR),
            NOW,
        )
        .unwrap();
        assert!(g.gate(&typing("a-1"), NOW).is_ok());
        assert!(refused(g.gate(&typing("a-2"), NOW)), "another agent");
        assert!(refused(g.gate(&stop("a-1"), NOW)), "another command");
        assert!(refused(g.gate(&typing("a-1"), NOW + HOUR)), "expired");
    }

    #[test]
    fn a_grant_that_expired_does_not_return_after_the_clock_moves_back() {
        let g = grants(&["terminal.input"]);
        g.create(
            &grant("g-clock", "agent:a-1", &["terminal.input"], NOW + HOUR),
            NOW,
        )
        .unwrap();
        assert!(g.gate(&typing("a-1"), NOW + HOUR - 1).is_ok());
        assert!(refused(g.gate(&typing("a-1"), NOW + HOUR)));
        assert!(
            refused(g.gate(&typing("a-1"), NOW + HOUR - 1)),
            "an expired signed grant must stay ended after a clock rollback"
        );
    }

    #[test]
    fn a_typing_grant_ends_after_steady_time_even_when_wall_time_stalls() {
        let g = grants(&["terminal.input"]);
        g.create(
            &grant("g-steady", "agent:a-1", &["terminal.input"], NOW + 5),
            NOW,
        )
        .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert!(refused(g.gate(&typing("a-1"), NOW)));
    }

    #[test]
    fn attaching_uses_the_targets_prompt_grant() {
        assert!(crate::uplink_client::CAPABILITIES
            .contains(&agora_protocol::handshake::AGENT_ATTACH_V1));
        // ADR-0199 Amendment B: the hub sends a prompt of images alone only to a node that offers both.
        assert!(crate::uplink_client::CAPABILITIES
            .contains(&agora_protocol::handshake::CHAT_IMAGES_ONLY_V1));
        let attach = |agent: &str| {
            Cmd::AgentAttach(v1::AgentAttach {
                agent_id: agent.into(),
                ..Default::default()
            })
        };
        let g = grants(&["agent.prompt"]);
        g.set_adapter_check(Box::new(|id| id == "chat"));
        assert!(refused(g.gate(&attach("chat"), NOW)));
        assert!(refused(g.gate(&attach("terminal"), NOW)));
        g.create(
            &grant("g1", "agent:chat", &["agent.prompt"], NOW + HOUR),
            NOW,
        )
        .unwrap();
        assert!(g.gate(&attach("chat"), NOW).is_ok());
        assert!(refused(g.gate(&attach("terminal"), NOW)));
        g.create(
            &grant("g2", "agent:terminal", &["terminal.input"], NOW + HOUR),
            NOW,
        )
        .unwrap();
        assert!(g.gate(&attach("terminal"), NOW).is_ok());
        assert!(refused(g.gate(&attach("other"), NOW)));
        // A terminal.input grant covers the file write. Sending it still needs the chat agent's prompt right.
        let g = grants(&["agent.prompt", "terminal.input"]);
        g.set_adapter_check(Box::new(|id| id == "chat"));
        g.create(
            &grant("g3", "agent:chat", &["terminal.input"], NOW + HOUR),
            NOW,
        )
        .unwrap();
        assert!(g.gate(&attach("chat"), NOW).is_ok());
        let chat = Cmd::AgentPrompt(v1::AgentPrompt {
            agent_id: "chat".into(),
            attachment_ids: vec![vec![7; 16]],
            ..Default::default()
        });
        assert!(refused(g.gate(&chat, NOW)));
        g.create(
            &grant("g4", "agent:chat", &["agent.prompt"], NOW + HOUR),
            NOW,
        )
        .unwrap();
        assert!(g.gate(&chat, NOW).is_ok());
        let g = grants(&["terminal.input"]);
        g.set_adapter_check(Box::new(|id| id == "chat"));
        assert!(refused(g.gate(&attach("chat"), NOW)));
        assert!(refused(g.gate(&attach("terminal"), NOW)));
        assert!(refused(
            grants(&["agent.attach"]).gate(&attach("terminal"), NOW)
        ));
    }

    #[test]
    fn a_bound_prompt_inherits_the_existing_grant_on_its_real_agent() {
        let bound = |agent: &str| {
            Cmd::AgentPromptBound(v1::AgentPromptBound {
                agent_id: agent.into(),
                ..Default::default()
            })
        };
        for policy in ["terminal.input", "agent.prompt", "task.dispatch"] {
            let g = grants(&[policy]);
            g.set_adapter_check(Box::new(|id| id == "adapter"));
            assert!(refused(g.gate(&bound("terminal"), NOW)), "{policy}");
            assert_eq!(
                g.gate(&bound("adapter"), NOW).is_err(),
                policy == "agent.prompt"
            );
            g.create(&grant("g1", "agent:terminal", &[policy], NOW + HOUR), NOW)
                .unwrap();
            assert!(g.gate(&bound("terminal"), NOW).is_ok(), "{policy}");
            assert!(refused(g.gate(&bound("other"), NOW)), "{policy}");
        }

        let g = grants(&["agent.prompt", "agent.prompt_bound"]);
        g.set_project_resolver(Box::new(|id| (id == "terminal").then(|| "p".into())));
        g.create(
            &grant("project", "project:p", &["agent.prompt_bound"], NOW + HOUR),
            NOW,
        )
        .unwrap();
        assert!(g.gate(&bound("terminal"), NOW).is_ok());
        assert!(refused(g.gate(&bound("other"), NOW)));
        assert!(refused(g.gate(&prompt("terminal"), NOW)));
    }

    /// ADR-0041 Amendment A: the gate follows the effect. A line that names any command that types into a terminal agent (or a
    /// pattern that matches one) gates all three: `terminal.input`, `agent.prompt` to a terminal agent and `task.dispatch`.
    #[test]
    fn a_line_naming_one_form_of_typing_gates_every_form() {
        for line in [
            &["terminal.input"][..],
            &["agent.prompt"],
            &["task.dispatch"],
            &["terminal.*"],
            &["agent.*"],
            &["task.*"],
        ] {
            let g = grants(line);
            assert!(refused(g.gate(&typing("a-1"), NOW)), "{line:?} typing");
            assert!(refused(g.gate(&prompt("a-1"), NOW)), "{line:?} prompt");
            assert!(refused(g.gate(&dispatch("a-1"), NOW)), "{line:?} dispatch");
        }
        // A line with none of them leaves them free, and the class gates nothing else.
        let g = grants(&["agent.stop", "files.write"]);
        assert!(g.gate(&typing("a-1"), NOW).is_ok());
        assert!(g.gate(&prompt("a-1"), NOW).is_ok());
        assert!(g.gate(&dispatch("a-1"), NOW).is_ok());
        let g = grants(&["terminal.input"]);
        assert!(
            g.gate(&stop("a-1"), NOW).is_ok(),
            "not typing: not gated by the class"
        );
    }

    /// ADR-0041 Amendment A, point 2: one grant for typing into an agent covers a prompt and a dispatch to that agent too (and the
    /// other way round), for its scope only.
    #[test]
    fn a_grant_for_one_form_of_typing_covers_every_form_for_its_scope() {
        let g = grants(&["terminal.input", "agent.prompt", "task.dispatch"]);
        g.create(
            &grant("g1", "agent:a-1", &["terminal.input"], NOW + HOUR),
            NOW,
        )
        .unwrap();
        assert!(g.gate(&typing("a-1"), NOW).is_ok());
        assert!(g.gate(&prompt("a-1"), NOW).is_ok());
        assert!(g.gate(&dispatch("a-1"), NOW).is_ok());
        assert!(refused(g.gate(&prompt("a-2"), NOW)), "another agent");
        let g = grants(&["terminal.input"]);
        g.create(
            &grant("g2", "agent:a-1", &["agent.prompt"], NOW + HOUR),
            NOW,
        )
        .unwrap();
        assert!(g.gate(&typing("a-1"), NOW).is_ok());
        // The list says what the grant covers, the class spelled out.
        let listed = g.list(NOW);
        assert_eq!(
            listed[0].commands,
            vec![
                "agent.prompt",
                "terminal.input",
                "task.dispatch",
                "agent.attach"
            ]
        );
    }

    /// ADR-0041 Amendment A, point 3: a prompt to an adapter agent goes through its adapter's protocol, not a terminal: it is gated by
    /// its own name only. Without a way to tell, every agent is taken as a terminal agent (the stricter reading).
    #[test]
    fn a_prompt_to_an_adapter_agent_is_gated_by_its_own_name() {
        let g = grants(&["terminal.input"]);
        assert!(
            refused(g.gate(&prompt("chat-1"), NOW)),
            "unknown: taken as a terminal agent"
        );
        g.set_adapter_check(Box::new(|agent| agent == "chat-1"));
        assert!(
            g.gate(&prompt("chat-1"), NOW).is_ok(),
            "an adapter agent: not typing"
        );
        assert!(
            refused(g.gate(&prompt("term-1"), NOW)),
            "a terminal agent: typing"
        );
        let g = grants(&["agent.prompt"]);
        g.set_adapter_check(Box::new(|agent| agent == "chat-1"));
        assert!(
            refused(g.gate(&prompt("chat-1"), NOW)),
            "its own name gates it"
        );
        assert!(
            refused(g.gate(&typing("term-1"), NOW)),
            "the line names the class too"
        );
    }

    /// ADR-0108: the forget the hub passes on goes through the gate like any routed command: free unless the policy lists
    /// `agent.forget`, and then covered by a live grant for that agent (the gate names the agent the forget names) or its project.
    #[test]
    fn a_forget_the_hub_passes_on_needs_a_grant_for_its_agent_only_when_the_policy_lists_it() {
        let forget = |a: &str| Cmd::AgentForget(v1::AgentForget { agent_id: a.into() });
        assert!(
            grants(&[]).gate(&forget("a-1"), NOW).is_ok(),
            "unlisted: free"
        );
        let g = grants(&["agent.forget"]);
        assert!(refused(g.gate(&forget("a-1"), NOW)), "listed, no grant");
        g.create(
            &grant("g1", "agent:a-1", &["agent.forget"], NOW + HOUR),
            NOW,
        )
        .unwrap();
        assert!(g.gate(&forget("a-1"), NOW).is_ok());
        assert!(refused(g.gate(&forget("a-2"), NOW)), "another agent");
        g.set_project_resolver(Box::new(|a| (a == "a-3").then(|| "p-3".to_string())));
        g.create(&grant("g2", "project:p-3", &["agent.*"], NOW + HOUR), NOW)
            .unwrap();
        assert!(g.gate(&forget("a-3"), NOW).is_ok(), "its project's grant");
        assert!(refused(g.gate(&forget("a-4"), NOW)));
    }

    #[test]
    fn watching_a_terminal_or_a_chat_is_covered_by_a_grant_for_that_agent() {
        let g = grants(&["terminal.*", "chat.subscribe"]);
        g.set_project_resolver(Box::new(|a| (a == "a-3").then(|| "p-3".to_string())));
        let watch = |a: &str| {
            Cmd::TerminalSubscribe(v1::TerminalSubscribe {
                terminal_id: format!("t-{a}"),
                ..Default::default()
            })
        };
        let follow = |a: &str| Cmd::ChatSubscribe(v1::ChatSubscribe { agent_id: a.into() });
        assert!(refused(g.gate(&watch("a-1"), NOW)));
        assert!(refused(g.gate(&follow("a-1"), NOW)));
        g.create(
            &grant(
                "g1",
                "agent:a-1",
                &["terminal.*", "chat.subscribe"],
                NOW + HOUR,
            ),
            NOW,
        )
        .unwrap();
        assert!(g.gate(&watch("a-1"), NOW).is_ok());
        assert!(g.gate(&follow("a-1"), NOW).is_ok());
        assert!(refused(g.gate(&watch("a-2"), NOW)), "another agent");
        assert!(refused(g.gate(&follow("a-2"), NOW)), "another agent");
        // A project grant covers its agents.
        g.create(
            &grant("g2", "project:p-3", &["terminal.subscribe"], NOW + HOUR),
            NOW,
        )
        .unwrap();
        assert!(g.gate(&watch("a-3"), NOW).is_ok());
        assert!(refused(g.gate(&watch("a-2"), NOW)));
        // A machine-wide grant still covers every agent.
        g.create(
            &grant("g3", "node", &["terminal.subscribe"], NOW + HOUR),
            NOW,
        )
        .unwrap();
        assert!(g.gate(&watch("a-2"), NOW).is_ok());
        assert!(refused(g.gate(&follow("a-2"), NOW)), "another command");
    }

    #[test]
    fn a_node_grant_covers_every_agent_and_a_project_grant_its_agents() {
        let g = grants(&["agent.prompt", "agent.start"]);
        g.set_project_resolver(Box::new(|a| (a == "a-1").then(|| "p-1".to_string())));
        g.create(&grant("g1", "project:p-1", &["agent.*"], NOW + HOUR), NOW)
            .unwrap();
        assert!(g.gate(&prompt("a-1"), NOW).is_ok());
        assert!(refused(g.gate(&prompt("a-2"), NOW)));
        let start = |p: &str| {
            Cmd::AgentStart(v1::AgentStart {
                project_id: p.into(),
                ..Default::default()
            })
        };
        assert!(g.gate(&start("p-1"), NOW).is_ok());
        assert!(refused(g.gate(&start("p-2"), NOW)));
        g.create(&grant("g2", "node", &["agent.prompt"], NOW + HOUR), NOW)
            .unwrap();
        assert!(g.gate(&prompt("a-2"), NOW).is_ok());
    }

    /// ADR-0115: a project grant signed with a GitHub repository's id in its remote's case covers the project once this node folds the
    /// id, and the other way round; another repository or host does not match loosely.
    #[test]
    fn a_project_grant_in_another_case_of_a_github_id_covers_the_folded_project() {
        let root = "0123456789abcdef0123456789abcdef01234567";
        let start = |p: String| {
            Cmd::AgentStart(v1::AgentStart {
                project_id: p,
                ..Default::default()
            })
        };
        let g = grants(&["agent.start"]);
        g.create(
            &grant(
                "g1",
                &format!("project:github.com/O/R#{root}"),
                &["agent.*"],
                NOW + HOUR,
            ),
            NOW,
        )
        .unwrap();
        g.create(
            &grant(
                "g2",
                &format!("project:git.example.org/O/R#{root}"),
                &["agent.*"],
                NOW + HOUR,
            ),
            NOW,
        )
        .unwrap();
        assert!(g
            .gate(&start(format!("github.com/o/r#{root}")), NOW)
            .is_ok());
        assert!(g
            .gate(&start(format!("github.com/O/R#{root}")), NOW)
            .is_ok());
        assert!(refused(
            g.gate(&start(format!("github.com/o/r2#{root}")), NOW)
        ));
        assert!(refused(
            g.gate(&start(format!("git.example.org/o/r#{root}")), NOW)
        ));
    }

    #[test]
    fn a_bad_signature_wrong_node_or_wrong_signer_creates_nothing() {
        let g = grants(&["agent.prompt"]);
        let mut forged = grant("g1", "node", &["agent.prompt"], NOW + HOUR);
        forged.signature = b"nope".to_vec();
        assert!(g.create(&forged, NOW).is_err());
        // Signed for another node.
        let cmds = vec!["agent.prompt".to_string()];
        let mut other = grant("g2", "node", &["agent.prompt"], NOW + HOUR);
        other.signature = sign(&signed_message("node-b", "g2", "node", &cmds, NOW + HOUR));
        assert!(g.create(&other, NOW).is_err());
        // Changed after signing.
        let mut widened = grant("g3", "agent:a-1", &["agent.prompt"], NOW + HOUR);
        widened.scope = "node".into();
        assert!(g.create(&widened, NOW).is_err());
        let mut stranger = grant("g4", "node", &["agent.prompt"], NOW + HOUR);
        stranger.signer_device_id = "dev-2".into();
        assert!(g.create(&stranger, NOW).is_err());
        assert!(refused(g.gate(&prompt("a-1"), NOW)));
        assert!(g.list(NOW).is_empty());
    }

    #[test]
    fn expired_far_future_and_replayed_grants_are_refused() {
        let g = grants(&["agent.prompt"]);
        let e = g
            .create(&grant("g1", "node", &["agent.prompt"], NOW), NOW)
            .unwrap_err();
        assert_eq!(e.code, ErrorCode::ApprovalExpired);
        assert!(g
            .create(
                &grant(
                    "g2",
                    "node",
                    &["agent.prompt"],
                    NOW + MAX_TTL_MS + 10 * SKEW_MS
                ),
                NOW
            )
            .is_err());
        g.create(&grant("g3", "node", &["agent.prompt"], NOW + HOUR), NOW)
            .unwrap();
        g.revoke("g3");
        assert!(
            g.create(&grant("g3", "node", &["agent.prompt"], NOW + HOUR), NOW)
                .is_err(),
            "a spent id is not accepted again, even after it was revoked"
        );
    }

    #[test]
    fn revoking_ends_the_grant_and_malformed_grants_are_refused() {
        let g = grants(&["agent.prompt"]);
        g.create(&grant("g1", "node", &["agent.prompt"], NOW + HOUR), NOW)
            .unwrap();
        assert_eq!(g.list(NOW).len(), 1);
        g.revoke("g1");
        g.revoke("never-existed");
        assert!(refused(g.gate(&prompt("a-1"), NOW)));
        for bad in [
            grant("g2", "everything", &["agent.prompt"], NOW + HOUR),
            grant("g3", "agent:", &["agent.prompt"], NOW + HOUR),
            grant("g4", "node", &[], NOW + HOUR),
            grant("", "node", &["agent.prompt"], NOW + HOUR),
            grant("g5", "node", &["a,b"], NOW + HOUR),
        ] {
            assert!(g.create(&bad, NOW).is_err());
        }
    }

    #[test]
    fn a_device_limited_to_some_projects_cannot_grant_beyond_them() {
        let limits = Arc::new(crate::limits::DeviceLimits::new(
            [("dev-1".to_string(), ["p-1".to_string()].into())].into(),
        ));
        limits.set_project_resolver(Box::new(|a| match a {
            "a-1" => Some("p-1".into()),
            "a-2" => Some("p-2".into()),
            _ => None,
        }));
        let approvals = Arc::new(NodeApprovals::new("node-a", Box::new(Fake)));
        let g = Grants::new(
            "node-a",
            approvals,
            SignedCommands(vec!["agent.prompt".into()]),
        )
        .with_limits(limits);
        let forbidden =
            |r: Result<(), Error>| matches!(r, Err(e) if e.code == ErrorCode::AuthForbidden);
        for scope in ["node", "project:p-2", "agent:a-2", "agent:a-3"] {
            assert!(
                forbidden(g.create(&grant("g", scope, &["agent.prompt"], NOW + HOUR), NOW)),
                "{scope}"
            );
        }
        assert!(g.list(NOW).is_empty());
        g.create(
            &grant("g-ok1", "project:p-1", &["agent.prompt"], NOW + HOUR),
            NOW,
        )
        .unwrap();
        g.create(
            &grant("g-ok2", "agent:a-1", &["agent.prompt"], NOW + HOUR),
            NOW,
        )
        .unwrap();
        assert_eq!(g.list(NOW).len(), 2);
    }

    /// ADR-0041 Amendment A with ADR-0049: under the team default (all three typing commands listed), a project-limited device's typing
    /// grant covers a prompt and a dispatch to an agent of its own project through the class, and nothing of another project.
    #[test]
    fn a_limited_devices_typing_grant_covers_the_class_within_its_project_only() {
        let limits = Arc::new(crate::limits::DeviceLimits::new(
            [("dev-1".to_string(), ["p-1".to_string()].into())].into(),
        ));
        let resolve = |a: &str| match a {
            "a-1" => Some("p-1".to_string()),
            "a-2" => Some("p-2".to_string()),
            _ => None,
        };
        limits.set_project_resolver(Box::new(resolve));
        let approvals = Arc::new(NodeApprovals::new("node-a", Box::new(Fake)));
        let g =
            Grants::new("node-a", approvals, SignedCommands::team_default()).with_limits(limits);
        g.set_project_resolver(Box::new(resolve));
        g.create(
            &grant("g-p1", "project:p-1", &["terminal.input"], NOW + HOUR),
            NOW,
        )
        .unwrap();
        assert!(
            g.gate(&prompt("a-1"), NOW).is_ok(),
            "a prompt to its own project's agent"
        );
        assert!(
            g.gate(&dispatch("a-1"), NOW).is_ok(),
            "a dispatch to its own project's agent"
        );
        assert!(
            refused(g.gate(&prompt("a-2"), NOW)),
            "another project's agent"
        );
        assert!(
            refused(g.gate(&dispatch("a-2"), NOW)),
            "another project's agent"
        );
        assert!(
            refused(g.gate(&stop("a-1"), NOW)),
            "the class covers typing only"
        );
    }

    /// Trusts exactly these devices, each in its term (signatures as [`sign`] makes them).
    struct Trusted(Vec<(&'static str, Term)>);
    impl Verifier for Trusted {
        fn verify(&self, device: &str, message: &[u8], signature: &[u8]) -> bool {
            self.0.iter().any(|(d, _)| *d == device) && sign(message) == signature
        }
        fn term(&self, device: &str) -> Option<Term> {
            self.0.iter().find(|(d, _)| *d == device).map(|(_, t)| *t)
        }
    }

    fn signed_by(device: &str, id: &str, scope: &str, cmd: &str) -> v1::GrantCreate {
        v1::GrantCreate {
            signer_device_id: device.into(),
            ..grant(id, scope, &[cmd], NOW + HOUR)
        }
    }

    const FOREVER: Term = Term {
        since: Some(1),
        until: None,
    };

    #[test]
    fn a_grant_ends_when_its_signer_is_no_longer_trusted() {
        // Audit F270: the device that signed a grant is revoked; the grant covers nothing from the next command on, and trusting
        // the device again does not bring it back. A grant from a device that stays trusted works unchanged.
        let approvals = Arc::new(NodeApprovals::new(
            "node-a",
            Box::new(Trusted(vec![("stolen", FOREVER), ("owner", FOREVER)])),
        ));
        let g = Grants::new(
            "node-a",
            Arc::clone(&approvals),
            SignedCommands(vec!["agent.prompt".into(), "terminal.input".into()]),
        );
        g.create(&signed_by("stolen", "g-s", "node", "agent.prompt"), NOW)
            .unwrap();
        g.create(
            &signed_by("owner", "g-o", "agent:a-1", "terminal.input"),
            NOW,
        )
        .unwrap();
        // An agent only the stolen device's node grant covers (the owner's covers a-1, and since ADR-0041 Amendment A its typing grant
        // covers prompts to a-1 too).
        assert!(g.gate(&prompt("a-2"), NOW).is_ok());

        approvals.set_verifier(Box::new(Trusted(vec![("owner", FOREVER)])));
        assert!(refused(g.gate(&prompt("a-2"), NOW + 1)), "revoked signer");
        assert!(g.gate(&typing("a-1"), NOW + 1).is_ok(), "the other device");
        let live: Vec<String> = g.list(NOW + 1).into_iter().map(|x| x.grant_id).collect();
        assert_eq!(live, ["g-o"]);

        approvals.set_verifier(Box::new(Trusted(vec![
            ("stolen", FOREVER),
            ("owner", FOREVER),
        ])));
        assert!(
            refused(g.gate(&prompt("a-2"), NOW + 2)),
            "trusted again: the old grant stays ended"
        );
        assert!(g.gate(&typing("a-1"), NOW + 2).is_ok());
    }

    /// t-13471: while the trusted-devices file is there and cannot be read, a grant covers nothing and is not ended; read again, it holds.
    #[test]
    fn a_grant_outlives_a_look_that_could_not_read_the_trusted_devices() {
        let dir = std::env::temp_dir().join(format!("agora-unread-grant-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(crate::approvals::TRUSTED_DEVICES_FILE);
        let away = dir.join("away");
        std::fs::write(&file, "").unwrap();
        let trusted = || Box::new(Trusted(vec![("owner", FOREVER)]));
        let approvals = Arc::new(NodeApprovals::new("node-a", trusted()));
        approvals.follow_trust_file(&file);
        approvals.set_verifier(trusted());
        let g = Grants::new(
            "node-a",
            Arc::clone(&approvals),
            SignedCommands(vec!["agent.prompt".into()]),
        );
        g.create(&signed_by("owner", "g-o", "node", "agent.prompt"), NOW)
            .unwrap();
        assert!(g.gate(&prompt("a-1"), NOW).is_ok());

        std::fs::rename(&file, &away).unwrap();
        std::fs::create_dir(&file).unwrap();
        assert!(refused(g.gate(&prompt("a-1"), NOW + 1)), "not known");
        assert!(
            refused(g.gate(&prompt("a-1"), NOW + 1)),
            "nor the next time"
        );
        assert_eq!(g.list(NOW + 1).len(), 1, "kept");
        std::fs::remove_dir(&file).unwrap();
        std::fs::rename(&away, &file).unwrap();
        approvals.set_verifier(trusted());
        assert!(g.gate(&prompt("a-1"), NOW + 2).is_ok(), "read again");

        // Gone is not "could not be read": nobody is trusted, and the grant ends for good.
        std::fs::remove_file(&file).unwrap();
        assert!(refused(g.gate(&prompt("a-1"), NOW + 3)));
        std::fs::write(&file, "").unwrap();
        approvals.set_verifier(trusted());
        assert!(refused(g.gate(&prompt("a-1"), NOW + 4)), "stays ended");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_grant_ends_with_its_signers_term() {
        let term = Term {
            since: Some(1),
            until: Some(NOW + 100),
        };
        let approvals = Arc::new(NodeApprovals::new(
            "node-a",
            Box::new(Trusted(vec![("endorsed", term), ("owner", FOREVER)])),
        ));
        let g = Grants::new(
            "node-a",
            Arc::clone(&approvals),
            SignedCommands(vec!["agent.prompt".into()]),
        );
        // An endorsed device's trust ends before its grant does: covered up to the last millisecond, then never again.
        g.create(&signed_by("endorsed", "g-e", "node", "agent.prompt"), NOW)
            .unwrap();
        assert!(g.gate(&prompt("a-1"), NOW + 99).is_ok());
        assert!(refused(g.gate(&prompt("a-1"), NOW + 100)));
        assert!(refused(g.gate(&prompt("a-1"), NOW + 99)), "stays ended");

        // The same device trusted afresh (removed and trusted again, unseen by this node): a new term, the old grant does not carry.
        g.create(&signed_by("owner", "g-o", "node", "agent.prompt"), NOW)
            .unwrap();
        approvals.set_verifier(Box::new(Trusted(vec![(
            "owner",
            Term {
                since: Some(2),
                until: None,
            },
        )])));
        assert!(refused(g.gate(&prompt("a-1"), NOW + 1)), "a later term");
    }

    #[test]
    fn a_grant_ends_when_its_signers_limits_no_longer_allow_its_scope() {
        // ADR-0061: a device endorsed by a limited device inherits its limit through the trusted-devices file (`projects=`).
        let dir = std::env::temp_dir().join(format!("agora-grants-f270-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(crate::approvals::TRUSTED_DEVICES_FILE);
        let key = format!("04{}", "11".repeat(64));
        let line = |projects: &str| {
            format!("owner {key}\nmember {key} since=1 expires=99999999999999 via=owner projects={projects}\n")
        };
        std::fs::write(&file, line("p-1")).unwrap();
        let limits = Arc::new(crate::limits::DeviceLimits::default());
        limits.follow_trust_file(&file);
        let trusted = || Box::new(Trusted(vec![("member", FOREVER), ("owner", FOREVER)]));
        let approvals = Arc::new(NodeApprovals::new("node-a", trusted()));
        let g = Grants::new(
            "node-a",
            Arc::clone(&approvals),
            SignedCommands(vec!["agent.start".into()]),
        )
        .with_limits(limits);
        let start = |p: &str| {
            Cmd::AgentStart(v1::AgentStart {
                project_id: p.into(),
                ..Default::default()
            })
        };
        g.create(
            &signed_by("member", "g-m", "project:p-1", "agent.start"),
            NOW,
        )
        .unwrap();
        assert!(g.gate(&start("p-1"), NOW).is_ok());

        // Narrowed to p-2. The node reads the changed file again (here: the verifier replaced, as the reload does).
        std::fs::write(&file, line("p-2")).unwrap();
        approvals.set_verifier(trusted());
        assert!(refused(g.gate(&start("p-1"), NOW)));
        // Widened back: the grant stays ended.
        std::fs::write(&file, line("p-1")).unwrap();
        approvals.set_verifier(trusted());
        assert!(refused(g.gate(&start("p-1"), NOW)));
        assert!(g.list(NOW).is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_team_default_covers_every_command_that_changes_something_and_no_reading() {
        let d = SignedCommands::team_default();
        for name in [
            "agent.start",
            "agent.stop",
            "agent.prompt",
            "agent.set_mode",
            "agent.set_model",
            "agent.set_config",
            "agent.cancel_turn",
            "task.dispatch",
            "terminal.input",
            "files.write",
            "worktree.remove",
        ] {
            assert!(d.requires(name), "{name}");
        }
        for name in [
            "agent.list",
            "files.read",
            "git.diff",
            "terminal.subscribe",
            "project.list",
            "usage.report",
        ] {
            assert!(!d.requires(name), "{name}");
        }
    }
}
