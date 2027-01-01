//! ADR-0122 step 3: the shared skills and MCP servers this node gives its agents. The node is the authority, the hub only the first
//! gate: every word the hub hands over is verified here against this node's own trusted devices (ADR-0061, a device limited to some
//! projects never counts), its content hash and the rules in `agora_protocol::share`, and the newest `issued_ms` this node ever saw for
//! the name (kept on disk, so a replayed older word is refused even after a restart); then this node's policy decides
//! (`share.items`, `share.mcp_commands`). The hub can only narrow: an item it stops listing is dropped.
//!
//! The hub is asked for the list (names and hashes, no content) when the link is set and every [`POLL`]; a changed hash is fetched
//! with `ShareItemGet`. Each refusal is said once per version with `ShareItemRefused`. What a launch gets is [`SharedItems::for_launch`]
//! (step 3b injects it).

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use agora_protocol::share::{
    check_item, check_scope, content_bytes, signed_message, valid_name, Action,
};
use agora_protocol::v1::{
    self, command_ok, command_request, event::Body, ShareItemInfo, ShareItemSigned,
};
use prost::Message;
use serde_json::{json, Value};

use crate::approvals::NodeApprovals;

/// Whether a device this node trusts (in its term, not limited to projects) signed `message`: `(signer, message, signature, now_ms)`.
pub type Vouch = Box<dyn Fn(&str, &[u8], &[u8], u64) -> bool + Send + Sync>;

/// Whether this node's trusted devices are known now ([`NodeApprovals::trust_look`]).
type Look = Box<dyn Fn() -> Option<u64> + Send + Sync>;

/// How often the hub is asked for the list.
pub const POLL: Duration = Duration::from_secs(60);
/// How soon the list is asked again when the hub could not answer (the link not up yet, or down).
pub const RETRY: Duration = Duration::from_secs(5);
/// The folder under the node's data folder.
pub const DIR: &str = "shared-items";

/// Also used during take-up, before SharedItems opens.
pub(crate) fn agent_servers_file(dir: &Path, agent: &str) -> PathBuf {
    dir.join("agents").join(format!("{agent}.json"))
}

const NEWEST_FILE: &str = "newest";
/// t-15488: `<name>.gone` beside `<name>.pb` says that the item is not used here any more and only its file could not be removed (on
/// Windows another program may hold it for a moment). Without it the next start would take the file up again. A new file and not a list,
/// so that writing it never waits for a file someone holds.
const GONE: &str = "gone";
/// ADR-0133 decision 2: the bindings of the running agents, so a run the holder keeps through a node restart gets its own back. Holds
/// no secret value (launch ids, items, runs, and a live server's process); readable by this user only, written whole each time.
const LAUNCHES_FILE: &str = "launches.json";
/// ADR-0122 Amendment B decision 6: the Codex plugin folders this node wrote, so its start removes only its own (another node of the
/// same user may share the Codex home). A JSON list of paths, written whole each time.
const CODEX_PLUGINS_FILE: &str = "codex-plugins.json";
/// ADR-0122 Amendment B decision 5: what the probe found per Codex version (`codex --version`), so each is checked once.
const CODEX_PROBES_FILE: &str = "codex-probes.json";
/// The most Codex versions whose probe is kept (the oldest goes first).
const CODEX_PROBES_MAX: usize = 32;

/// This node's word on shared items (`policy`): `share.items = off` gives none; `share.mcp_commands`, when set, are the only
/// programs a shared MCP server may run here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharePolicy {
    pub on: bool,
    pub mcp_commands: Option<BTreeSet<String>>,
    /// Whether a shared MCP server at a URL may be given here (`share.mcp_urls = allow | forbid`, default allow). It runs nothing on
    /// this machine, but it is still a channel: an agent sends it repository content as tool arguments and reads its results.
    pub mcp_urls: bool,
    /// ADR-0122 Amendment A: the secret names a shared MCP server may receive on this machine (`share.secrets`, default none). A
    /// server that names any other is not given here, whatever the owner signed.
    pub secrets: BTreeSet<String>,
    /// ADR-0133 decision 4: the exact HTTPS origins (`https://host[:port]`, [`https_origin`]) a shared MCP server at a URL may be given
    /// secret headers for, through the node's bridge (`share.secret_urls`, default none).
    pub secret_urls: BTreeSet<String>,
}

/// ADR-0133 decision 4: the origin of an `https://` URL as `share.secret_urls` lists it: `https://` and the host in lower case, with
/// its port unless 443. `None` for any other scheme, a URL with user information, or one without a host.
pub fn https_origin(url: &str) -> Option<String> {
    let rest = url
        .get(..8)
        .filter(|p| p.eq_ignore_ascii_case("https://"))
        .map(|_| &url[8..])?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty()
        || authority.contains('@')
        || authority
            .chars()
            .any(|c| c.is_whitespace() || c.is_control())
    {
        return None;
    }
    let (host, port) = if let Some(v6) = authority.strip_prefix('[') {
        let (h, tail) = v6.split_once(']')?;
        h.parse::<std::net::Ipv6Addr>().ok()?;
        let port = if tail.is_empty() {
            None
        } else {
            Some(tail.strip_prefix(':')?)
        };
        (format!("[{h}]"), port)
    } else if authority.contains(['[', ']']) {
        return None;
    } else {
        match authority.rsplit_once(':') {
            Some((h, p)) if !h.contains(':') => (h.to_string(), Some(p)),
            Some(_) => return None,
            None => (authority.to_string(), None),
        }
    };
    if host.is_empty() || host == "[]" {
        return None;
    }
    let port = match port {
        None => 443,
        Some(p) => p
            .bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| p.parse::<u16>().ok())
            .flatten()
            .filter(|p| *p != 0)?,
    };
    let host = host.to_ascii_lowercase();
    Some(if port == 443 {
        format!("https://{host}")
    } else {
        format!("https://{host}:{port}")
    })
}

impl Default for SharePolicy {
    fn default() -> Self {
        Self {
            on: true,
            mcp_commands: None,
            mcp_urls: true,
            secrets: BTreeSet::new(),
            secret_urls: BTreeSet::new(),
        }
    }
}

/// Why a word is not used here: a stable code and a reason word for `ShareItemRefused`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub code: &'static str,
    pub reason: &'static str,
}

fn refusal(code: &'static str, reason: &'static str) -> Refusal {
    Refusal { code, reason }
}

fn sha256_hex(b: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, b)
        .as_ref()
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}

/// An item's content hash, as the signature names it.
pub fn item_hash(item: &v1::ShareItem) -> String {
    sha256_hex(&content_bytes(item, sha256_hex))
}

/// Whether `w` may be used here, judged with this node's own trust (`vouched`: the signer is a trusted device of this node, in its
/// term and not limited to projects), the newest `issued_ms` this node saw for the name, and its policy. A removal (no item) only has
/// to be vouched and newer.
pub fn judge(
    w: &ShareItemSigned,
    newest: Option<u64>,
    policy: &SharePolicy,
    vouched: impl FnOnce(&str, &[u8], &[u8]) -> bool,
) -> Result<(), Refusal> {
    let scope = w.scope.clone().unwrap_or_default();
    if !valid_name(&w.name, 64) || check_scope(&scope).is_err() {
        return Err(refusal("share.refused", "invalid"));
    }
    let (action, hash) = match &w.item {
        Some(item) => {
            if item.name != w.name
                || check_item(item).is_err()
                || agora_protocol::share::check_item_shown(item, agora_core::text::is_hidden)
                    .is_err()
            {
                return Err(refusal("share.refused", "invalid"));
            }
            let hash = item_hash(item);
            if hash != w.item_hash {
                return Err(refusal("share.refused", "invalid"));
            }
            (Action::Publish, hash)
        }
        None if w.item_hash.is_empty() => (Action::Remove, String::new()),
        None => return Err(refusal("share.refused", "invalid")),
    };
    let message = signed_message(action, &w.name, &hash, &scope, w.issued_ms);
    if !vouched(&w.signer_device_id, &message, &w.signature) {
        return Err(refusal("approval.signature_invalid", "signature"));
    }
    // The same word again (read back after a restart) is fine; one older than the newest seen never is.
    if newest.is_some_and(|n| n > w.issued_ms) {
        return Err(refusal("share.refused", "older"));
    }
    if action == Action::Publish {
        if !policy.on {
            return Err(refusal("share.refused", "policy_off"));
        }
        let program = w
            .item
            .as_ref()
            .and_then(|i| i.mcp.as_ref())
            .map(|m| m.command.as_str())
            .filter(|c| !c.is_empty());
        if let (Some(cmd), Some(allowed)) = (program, &policy.mcp_commands) {
            if !allowed.contains(cmd) {
                return Err(refusal("share.refused", "command_not_allowed"));
            }
        }
        // A loader's or an interpreter's own variable would make an allowed program (npx, uvx) run anything: never from an item.
        let env_loads_code = w
            .item
            .as_ref()
            .and_then(|i| i.mcp.as_ref())
            .is_some_and(|m| m.env.iter().any(|v| loads_code(&v.name)));
        if env_loads_code {
            return Err(refusal("share.refused", "env_not_allowed"));
        }
        // ADR-0122 Amendment C: the name of the node's own mesh server is never a shared server's, for any kind. In a kind's one
        // file it would stand in the mesh server's place; every other kind's file and flags leave it out, so it would be listed as
        // given without being given.
        let mcp = w.item.as_ref().is_some_and(|i| i.mcp.is_some());
        if mcp && w.name == agora_adapters::inject::MESH_SERVER {
            return Err(refusal("share.refused", "reserved_name"));
        }
        let url = w
            .item
            .as_ref()
            .and_then(|i| i.mcp.as_ref())
            .is_some_and(|m| !m.url.is_empty());
        if url && !policy.mcp_urls {
            return Err(refusal("share.refused", "url_not_allowed"));
        }
    }
    Ok(())
}

/// Whether an item's scope covers an agent of `kind` in `project`. ADR-0189 (A): a scope the owner signed under a former id of the
/// project (a repository that moved) covers it.
pub fn covers(scope: &v1::ShareScope, project: &str, kind: &str) -> bool {
    (scope.project_id.is_empty() || agora_core::same_project(&scope.project_id, project))
        && (scope.kinds.is_empty() || scope.kinds.iter().any(|k| k == kind))
}

enum FromLink {
    Listed(Result<Vec<ShareItemInfo>, String>),
    Got(String, String, u64, Result<Box<ShareItemSigned>, String>),
}

#[derive(Default)]
struct State {
    policy: SharePolicy,
    /// The words in use, by name (verified, kept on disk).
    used: BTreeMap<String, ShareItemSigned>,
    /// t-13471: at the last look the trusted devices could not be read, so whether the signers of `used` still count is not known:
    /// nothing in it is given, and nothing is unloaded for it.
    trust_unknown: bool,
    /// t-15488: the names whose file is still to be removed ([`GONE`]).
    gone: BTreeSet<String>,
    /// The newest `issued_ms` seen for each name (kept on disk; never goes back).
    newest: BTreeMap<String, u64>,
    /// The file of `newest` was read (or there is none): until then no word is judged, as an older one could not be told.
    newest_read: bool,
    /// Said once in the node's log, not at every item.
    newest_said: bool,
    /// Latest refused revision per content digest. A new scope can reuse the digest.
    refused: BTreeMap<(String, String), u64>,
    /// Latest revision being fetched for a name and digest.
    asking: BTreeMap<(String, String), u64>,
    next_poll: Option<Instant>,
    /// The hub's list was read since this node started: what is in use is the hub's current word (ADR-0133 decision 3).
    listed: bool,
    /// The version the hub's last list named for each item, with its date: a version in use that the hub has replaced with a newer one
    /// is neither given nor granted again, also before the new one is fetched (or when it is refused).
    listed_versions: BTreeMap<String, (String, u64)>,
}

impl State {
    /// Whether the hub's last list names a newer version of `w`'s item than `w` (an older one listed never counts: the newest word a
    /// node saw always wins).
    fn replaced(&self, w: &ShareItemSigned) -> bool {
        self.listed_versions
            .get(&w.name)
            .is_some_and(|(_, issued)| *issued > w.issued_ms)
    }
}

/// The node's record of shared launches (`share.launch` lines), in its shared-items folder.
pub const LAUNCH_LOG: &str = "launch.log";
/// Past this size the record starts again, the one before kept as `launch.log.1`.
const LAUNCH_LOG_MAX: u64 = 256 * 1024;

pub struct SharedItems {
    dir: PathBuf,
    node_id: String,
    vouch: Vouch,
    look: Look,
    state: Mutex<State>,
    link: Mutex<Option<Arc<crate::uplink_client::MeshOut>>>,
    from_link: Arc<Mutex<Vec<FromLink>>>,
    /// Facts to record (`ShareItemRefused`), taken by the daemon's loop.
    out: Mutex<Vec<Body>>,
    /// ADR-0122 step 3b: what each running agent was given at its launch (`AgentStarted.shared_items`).
    given: Mutex<BTreeMap<String, Vec<v1::SharedItemRef>>>,
    /// ADR-0122 Amendment B decision 7: the skills in each running agent's scope that its launch did not give, each with why
    /// (`SharedItemRef.not_given_code`). Kept apart from `given`, which is what the agent has (and what a restart keeps).
    not_given: Mutex<BTreeMap<String, Vec<v1::SharedItemRef>>>,
    /// ADR-0122 Amendment A: the launches still to be asked for, by launch id: (agent, item). Each id is spent by its first ask.
    launches: Mutex<BTreeMap<String, Launch>>,
    /// Reads one of this node's secrets (ADR-0084's store); without it no server that names a secret is given.
    secret: Mutex<Option<SecretReader>>,
    /// The program the agent's tool starts for a server that names a secret: this node's own binary (`mcp-launch`).
    launcher: PathBuf,
    /// ADR-0133 decision 4: the node's confinement, to tell an agent kept off the network (`worktree-offline`, by default or by its
    /// project's or kind's line, ADR-0047 decision 1), for which the bridge cannot run.
    sandboxes: Mutex<crate::sandbox::Sandboxes>,
    /// ADR-0122 Amendment B: Codex's plugin cache folder for Agora's plugins (`<Codex home>/plugins/cache/agora-shared`), `None`
    /// when no Codex home is known, and then no Codex agent gets a skill.
    codex_cache: Mutex<Option<PathBuf>>,
    /// ADR-0134 (t-6641): the Codex home of each agent's current launch, as its launch said it ([`Self::set_launch_codex_home`]):
    /// `Some(home)` an account's folder, `None` the node's own. An agent not here (one taken up after the node started) has its
    /// plugin where this node last wrote it ([`CODEX_PLUGINS_FILE`]).
    codex_homes: Mutex<BTreeMap<String, Option<PathBuf>>>,
    /// Held while [`CODEX_PLUGINS_FILE`] is read and written again.
    codex_lock: Mutex<()>,
    /// What the probe found per Codex version, in the order they were probed ([`CODEX_PROBES_FILE`], read at the first launch).
    codex_probes: Mutex<Option<Vec<(String, bool)>>>,
}

/// What one launch id was given for: the agent, the item and its version, and the project and kind the agent runs in.
#[derive(Debug, Clone)]
struct Launch {
    agent: String,
    item: String,
    item_hash: String,
    project: String,
    kind: String,
    /// ADR-0133: the one instance of this binding that may be live, if any.
    instance: Option<Instance>,
    /// The generation the next instance gets: a notice about an older one changes nothing.
    next_generation: u64,
    /// When the last instance ended badly: the next start waits [`RETRY_AFTER`].
    failed_at: Option<Instant>,
    /// When instances were started in the last minute (at most [`STARTS_PER_MINUTE`]).
    starts: VecDeque<Instant>,
    /// The agent's run the binding is for, once the process started (ADR-0133 decision 1).
    run: Option<[u8; 16]>,
    /// Taken back after a node restart for the same run (decision 2): no instance is granted until the hub's list was read again.
    recovered: bool,
}

/// ADR-0133: a server instance the launcher started (or is starting) for a binding.
#[derive(Debug, Clone)]
struct Instance {
    /// Which grant this is ([`Launch::next_generation`] when it was made).
    generation: u64,
    /// The server's process, as the launcher reported it (where this platform can tell a process again: not on Windows, where the
    /// launcher binds its server to itself, so the launcher's end is the server's).
    process: Option<agora_platform::ProcessIdentity>,
    /// The launcher's connection went away without saying the server ended.
    dropped: bool,
}

/// ADR-0133: the least time after an instance ended badly before the next may start, and the most starts a minute per binding.
pub const RETRY_AFTER: Duration = Duration::from_secs(5);
pub const STARTS_PER_MINUTE: usize = 6;

/// Reads a secret by name from the node's store.
pub type SecretReader = Box<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// ADR-0122 step 5: whether a skill asks for nothing but to be read. Its `SKILL.md` must start with a header (`---` lines) whose keys
/// are only `name` and `description` (comments, blank lines and indented continuation lines aside): a tool may read more keys from
/// it (the tools allowed without asking, commands to run), which would let a signed skill go past this machine's own policy.
pub fn skill_header_ok(skill: &v1::SkillDef) -> bool {
    let Some(file) = skill.files.iter().find(|f| f.path == "SKILL.md") else {
        return false;
    };
    let Ok(text) = std::str::from_utf8(&file.content) else {
        return false;
    };
    let mut lines = text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l));
    if lines.next() != Some("---") {
        return false;
    }
    // The first key starts the line, which sets the mapping's indentation at 0: an indented line after it can only continue the value
    // above it. An indented line before any key (a whole mapping indented, which YAML allows) is refused.
    let mut keyed = false;
    for line in lines {
        if line == "---" {
            return keyed;
        }
        // Blank only as YAML reads it, by spaces and tabs (t-5148 F2500): a line led by another space is a key there.
        let bare = line.trim_matches([' ', '\t']);
        if bare.is_empty() || bare.starts_with('#') {
            continue;
        }
        if line.starts_with(' ') || line.starts_with('\t') {
            if !keyed {
                return false;
            }
            continue;
        }
        keyed = true;
        match line.split_once(':') {
            // YAML needs a space after a mapping key's colon: `description:b` is not a key. A colon at
            // the end is an empty value, which is still only the allowed key (t-5148).
            Some((key, value))
                if (key == "name" || key == "description")
                    && (value.is_empty() || value.starts_with(' ')) => {}
            _ => return false,
        }
    }
    false
}

/// ADR-0122 Amendment B: the plugin cache's marketplace folder that holds every plugin of Agora's, and an agent's own plugin there.
pub const CODEX_MARKETPLACE: &str = "agora-shared";

const CODEX_PLUGIN_PREFIX: &str = "shared-with-agents-";

pub fn codex_plugin(agent: &str) -> String {
    format!("{CODEX_PLUGIN_PREFIX}{agent}")
}

/// ADR-0122 Amendment B decision 1: the Codex home an agent's process sees, from the node's own `CODEX_HOME` (`codex_home_var`) when it
/// is an absolute path, `<home>/.codex` when it is unset or empty; `None` for a relative one (each agent would read it from its own
/// folder) or when no home is known. The agent inherits the node's environment, and the Codex manifest sets no `CODEX_HOME`; a run in
/// an account folder (ADR-0134, `[accounts] config_dir_env`) has that folder as its home instead, which its launch says
/// ([`SharedItems::set_launch_codex_home`], t-6641).
pub fn codex_home(
    codex_home_var: Option<std::ffi::OsString>,
    home: Option<PathBuf>,
) -> Option<PathBuf> {
    match codex_home_var.filter(|v| !v.is_empty()) {
        Some(v) => Some(PathBuf::from(v)).filter(|p| p.is_absolute()),
        None => home.filter(|h| h.is_absolute()).map(|h| h.join(".codex")),
    }
}

/// Whether `dir` is gone: removed now, or not there. A folder that could not be removed stays on the node's list of its own folders.
fn removed(dir: &Path) -> bool {
    match std::fs::remove_dir_all(dir) {
        Ok(()) => true,
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    }
}

/// Whether `dir` is a folder [`write_skills`] may write as a Codex plugin: named `shared-with-agents-<word>` inside a folder named
/// `agora-shared`. Checked before anything is written or removed there.
fn codex_plugin_dir_ok(dir: &Path) -> bool {
    dir.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| codex_plugin_word(n) && n.starts_with(CODEX_PLUGIN_PREFIX))
        && dir.parent().and_then(Path::file_name) == Some(std::ffi::OsStr::new(CODEX_MARKETPLACE))
}

/// Where the skills written by [`write_skills`] are found again on disk: the folder itself, or for Codex's plugin cache its one
/// version folder (`None` when there is not exactly one, a real folder named as [`codex_plugin_version`] names them).
fn skills_root_on_disk(
    dir: &Path,
    layout: agora_adapters::manifest::SkillsLayout,
) -> Option<PathBuf> {
    if layout != agora_adapters::manifest::SkillsLayout::CodexPluginCache {
        return Some(dir.to_path_buf());
    }
    let mut versions = std::fs::read_dir(dir).ok()?.flatten().filter(|e| {
        e.file_name().to_str().is_some_and(|n| {
            n.len() == 16
                && n.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        }) && std::fs::symlink_metadata(e.path()).is_ok_and(|m| m.is_dir())
    });
    let one = versions.next()?.path();
    versions.next().is_none().then_some(one)
}

/// The launch arguments that give `agent` its shared skills in `dir`: the manifest's `flag` with `{skills_dir}`, or for Codex's plugin
/// cache with `{plugin_id}`, the agent's own plugin (`shared-with-agents-<agent>@agora-shared`), which names no path.
pub fn skills_flag(
    spec: &agora_adapters::manifest::SkillsSpec,
    dir: &Path,
    agent: &str,
) -> Result<Vec<String>, agora_adapters::inject::InjectError> {
    match spec.layout {
        agora_adapters::manifest::SkillsLayout::CodexPluginCache => {
            agora_adapters::inject::plugin_args(
                spec,
                &format!("{}@{CODEX_MARKETPLACE}", codex_plugin(agent)),
            )
        }
        _ => agora_adapters::inject::skills_args(spec, dir),
    }
}

/// Whether a restart taken up from the holder is given the skills folder `dir` kept for it: the folder holds anything, or for Codex's
/// plugin cache its one version holds a skill (the plugin's own folder always holds its version and manifest).
pub fn skills_kept_on_disk(dir: &Path, layout: agora_adapters::manifest::SkillsLayout) -> bool {
    let filled = |d: &Path| std::fs::read_dir(d).is_ok_and(|mut d| d.next().is_some());
    match layout {
        agora_adapters::manifest::SkillsLayout::CodexPluginCache => {
            skills_root_on_disk(dir, layout).is_some_and(|root| filled(&root.join("skills")))
        }
        _ => filled(dir),
    }
}

/// The version folder of a Codex plugin: the first 16 hex digits of a SHA-256 over every skill's name, file paths and contents, in
/// order, each length-prefixed, so other skills give another folder.
fn codex_plugin_version(skills: &[(String, v1::SkillDef)]) -> String {
    let mut bytes = Vec::new();
    let mut put = |b: &[u8]| {
        bytes.extend_from_slice(&(b.len() as u64).to_be_bytes());
        bytes.extend_from_slice(b);
    };
    for (name, skill) in skills {
        put(name.as_bytes());
        for f in &skill.files {
            put(f.path.as_bytes());
            put(&f.content);
        }
    }
    sha256_hex(&bytes)[..16].to_string()
}

/// Where a layout's `skills/` folder is: the folder itself, or for Codex's plugin cache its version folder.
fn skills_root(
    dir: &Path,
    layout: agora_adapters::manifest::SkillsLayout,
    skills: &[(String, v1::SkillDef)],
) -> PathBuf {
    match layout {
        agora_adapters::manifest::SkillsLayout::CodexPluginCache => {
            dir.join(codex_plugin_version(skills))
        }
        _ => dir.to_path_buf(),
    }
}

/// A name the node puts in a plugin cache path or its manifest: `a-z0-9`, `-`, `_` and `.` (not only dots), at most 96 bytes.
fn codex_plugin_word(n: &str) -> bool {
    !n.is_empty()
        && n.len() <= 96
        && n.bytes().any(|b| b != b'.')
        && n.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-_.".contains(&b))
}

/// ADR-0122 Amendment B decision 4: whether a skill holds only files a tool reads as the skill's text and resources, never as its
/// metadata or policy, for a layout whose tool reads such files. Codex (codex-cli 0.174.0) reads `agents/openai.yaml` in a skill
/// (its interface and dependencies); `SKILL.json` is refused too, as the amendment names it, and so is any dot-file or the whole
/// `agents/` folder. Compared without case, since a folder on macOS or Windows finds `Agents/OpenAI.yaml` under either spelling (a
/// share path is ASCII, so no other case folding applies). A deny-list: the probe per Codex version (ADR-0122 Amendment B decision 5)
/// is what keeps it current.
pub fn skill_policy_ok(
    layout: agora_adapters::manifest::SkillsLayout,
    skill: &v1::SkillDef,
) -> bool {
    if layout != agora_adapters::manifest::SkillsLayout::CodexPluginCache {
        return true;
    }
    skill.files.iter().all(|f| {
        let path = f.path.to_ascii_lowercase();
        path != "skill.json"
            && !path.starts_with("agents/")
            && !path.split('/').any(|part| part.starts_with('.'))
    })
}

/// ADR-0122 step 5: writes `skills` into `dir` laid out as `layout` says, replacing what was there. The names and paths were checked
/// with the item (`agora_protocol::share`) and are checked again here, so nothing lands outside `dir`.
pub fn write_skills(
    dir: &Path,
    layout: agora_adapters::manifest::SkillsLayout,
    skills: &[(String, v1::SkillDef)],
) -> std::io::Result<()> {
    let bad = || std::io::Error::from(std::io::ErrorKind::InvalidInput);
    // Codex's plugin folder is named by the node (`agora-shared/shared-with-agents-<agent>`); any other folder is refused before
    // anything is removed, so a wrong path never takes the cache, the marketplace folder or anything above them with it.
    let plugin = dir
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|_| codex_plugin_dir_ok(dir));
    if layout == agora_adapters::manifest::SkillsLayout::CodexPluginCache && plugin.is_none() {
        return Err(bad());
    }
    match std::fs::remove_dir_all(dir) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    match layout {
        agora_adapters::manifest::SkillsLayout::ClaudePlugin => {
            let meta = dir.join(".claude-plugin");
            std::fs::create_dir_all(&meta)?;
            // Named after the window's "Shared with agents", not a bare `shared` that a person's own plugin could already be called.
            agora_platform::write_private(
                &meta.join("plugin.json"),
                br#"{"name":"shared-with-agents"}"#,
            )?;
        }
        // Nothing but the skills: the tool reads more from this folder (its own settings, agents, commands, plugins).
        agora_adapters::manifest::SkillsLayout::SkillsFolder => std::fs::create_dir_all(dir)?,
        // ADR-0122 Amendment B: `dir` is the plugin's own folder in the tool's plugin cache, and the skills go in `<version>/` below
        // it, a short hash of what is given, so an older version is gone with the folder above. The node writes the plugin's manifest
        // itself, from the folder's own name and that hash and nothing of an item's, so a signed item can add no app, server, hook or
        // command through it (codex-cli 0.174.0 lists the skills as `<name of plugin.json>:<skill>`; `name` is all it needs).
        agora_adapters::manifest::SkillsLayout::CodexPluginCache => {
            let Some(name) = plugin else {
                return Err(bad());
            };
            let version = codex_plugin_version(skills);
            let meta = dir.join(&version).join(".codex-plugin");
            std::fs::create_dir_all(&meta)?;
            let manifest =
                serde_json::json!({"name": name, "version": version, "skills": "./skills/"});
            agora_platform::write_private(
                &meta.join("plugin.json"),
                manifest.to_string().as_bytes(),
            )?;
        }
    }
    let root = skills_root(dir, layout, skills);
    for (name, skill) in skills {
        if !agora_protocol::share::valid_name(name, agora_protocol::share::MAX_NAME) {
            return Err(bad());
        }
        let home = root.join("skills").join(name);
        for f in &skill.files {
            if !agora_protocol::share::valid_skill_path(&f.path) {
                return Err(bad());
            }
            let path = home.join(&f.path);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            agora_platform::write_private(&path, &f.content)?;
        }
    }
    Ok(())
}

/// Whether the skill `name` in `dir` (laid out by [`write_skills`]) holds every file of `skill` as it is: read when a run taken up
/// without its start's list restarts, so only the version it was given is written again, never a newer one.
fn skill_on_disk(dir: &Path, name: &str, skill: &v1::SkillDef) -> bool {
    let home = dir.join("skills").join(name);
    !skill.files.is_empty()
        && skill.files.iter().all(|f| {
            agora_protocol::share::valid_skill_path(&f.path)
                && std::fs::symlink_metadata(home.join(&f.path)).is_ok_and(|m| m.is_file())
                && std::fs::read(home.join(&f.path)).is_ok_and(|c| c == f.content)
        })
}

/// A file's name without its extension, in lower case: the node's own binary is known by it, not its whole path, so a node started
/// from another place (a changed service, a Windows path in another case) still knows the entries it wrote.
fn file_stem_lower(p: &Path) -> Option<String> {
    p.file_stem()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
}

/// The arguments of a servers' file entry that runs the node's launcher or bridge (`launcher`, by [`file_stem_lower`]), as
/// [`SharedItems::servers_for`] writes one: `mcp-launch|mcp-bridge --socket <socket> <item> <launch id>`. None for any other entry.
fn launcher_args<'a>(server: &'a Value, launcher: Option<&str>) -> Option<Vec<&'a str>> {
    let command = server.get("command").and_then(Value::as_str)?;
    if launcher.is_none() || file_stem_lower(Path::new(command)).as_deref() != launcher {
        return None;
    }
    let args: Vec<&str> = server
        .get("args")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    (args.len() == 5 && matches!(args[0], "mcp-launch" | "mcp-bridge") && args[1] == "--socket")
        .then_some(args)
}

/// Whether a launch gives the server `m` through the node's launcher or bridge, as [`SharedItems::servers_for`] decides: its
/// environment names a secret, or its headers hold one.
fn names_secret(m: &v1::McpServerDef) -> bool {
    m.headers.iter().any(|v| v.value.contains("{secret:"))
        || m.env.iter().any(|v| !secret_names(&v.value).is_empty())
}

/// The servers' file entry a launch writes for the server `m` that names no secret, as `agora_adapters::inject::shared_json` lays it
/// out: a program's `command`, `args` and `env`, or a remote server's `url` and `headers`.
fn plain_entry(m: &v1::McpServerDef) -> Value {
    let pairs = |v: &[v1::ShareValue]| -> serde_json::Map<String, Value> {
        v.iter().map(|x| (x.name.clone(), json!(x.value))).collect()
    };
    if m.url.is_empty() {
        json!({"command": m.command, "args": m.args, "env": pairs(&m.env)})
    } else {
        json!({"type": "http", "url": m.url, "headers": pairs(&m.headers)})
    }
}

/// The names of the secrets a value refers to (`{secret:NAME}`), in order, each once.
pub fn secret_names(value: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut rest = value;
    while let Some(at) = rest.find("{secret:") {
        let after = &rest[at + "{secret:".len()..];
        let Some(end) = after.find('}') else { break };
        let name = after[..end].to_string();
        if !name.is_empty() && !out.contains(&name) {
            out.push(name);
        }
        rest = &after[end + 1..];
    }
    out
}

impl crate::mesh_server::SharedLaunch for SharedItems {
    fn launch(
        &self,
        agent: &agora_core::AgentId,
        item: &str,
        launch_id: &str,
    ) -> Result<crate::mesh_server::LaunchPlan, &'static str> {
        let out = SharedItems::launch(self, agent.as_str(), item, launch_id);
        self.record_launch(agent.as_str(), item, out.as_ref().err().copied());
        out
    }
    fn started(
        &self,
        agent: &agora_core::AgentId,
        item: &str,
        launch_id: &str,
        generation: u64,
        pid: u32,
    ) {
        self.instance_started(agent.as_str(), item, launch_id, generation, pid);
    }
    fn ended(
        &self,
        agent: &agora_core::AgentId,
        item: &str,
        launch_id: &str,
        generation: u64,
        clean: bool,
    ) {
        self.instance_ended(agent.as_str(), item, launch_id, generation, clean);
    }
    fn dropped(&self, agent: &agora_core::AgentId, item: &str, launch_id: &str, generation: u64) {
        self.instance_dropped(agent.as_str(), item, launch_id, generation);
    }
    fn revoked(&self, agent: &agora_core::AgentId, item: &str, launch_id: &str) -> bool {
        self.instance_revoked(agent.as_str(), item, launch_id)
    }
}

/// Environment names a shared server may not set (review of b9dfb5fe): what a dynamic loader or an interpreter reads before the
/// program's own code, and where programs are looked up. Compared without case (Windows' environment ignores it).
fn loads_code(name: &str) -> bool {
    let n = name.to_ascii_uppercase();
    const EXACT: &[&str] = &[
        "GCONV_PATH",
        "PERL5DB",
        "PYTHONEXECUTABLE",
        "BROWSER",
        "PATH",
        "PATHEXT",
        "LD_PRELOAD",
        "LD_LIBRARY_PATH",
        "LD_AUDIT",
        "NODE_OPTIONS",
        "NODE_PATH",
        "PYTHONPATH",
        "PYTHONSTARTUP",
        "PYTHONHOME",
        "PYTHONUSERBASE",
        "RUBYOPT",
        "RUBYLIB",
        "PERL5OPT",
        "PERL5LIB",
        "PERLLIB",
        "BASH_ENV",
        "ENV",
        "ZDOTDIR",
        "JAVA_TOOL_OPTIONS",
        "_JAVA_OPTIONS",
        "JDK_JAVA_OPTIONS",
        "CLASSPATH",
        "DENO_DIR",
        "BUN_INSTALL",
        "COMSPEC",
        "PSMODULEPATH",
        "GIT_SSH",
        "GIT_SSH_COMMAND",
        "GIT_EXEC_PATH",
        "NPM_CONFIG_PREFIX",
        "NPM_CONFIG_USERCONFIG",
        "UV_PYTHON",
        "LUA_PATH",
        "LUA_CPATH",
    ];
    EXACT.contains(&n.as_str())
        || n.starts_with("DYLD_")
        || n.starts_with("LD_")
        || n.starts_with("NPM_CONFIG_")
}

/// A launch id: 32 random bytes as hex; `None` when the system gives no randomness (the server is then not given).
fn launch_id() -> Option<String> {
    let mut b = [0u8; 32];
    getrandom::getrandom(&mut b).ok()?;
    Some(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// `{secret:NAME}` in `value` filled from `secret`; the name of the first secret that is missing, as the error.
pub fn fill_secrets(
    value: &str,
    secret: &dyn Fn(&str) -> Option<String>,
) -> Result<String, String> {
    let mut out = String::new();
    let mut rest = value;
    while let Some(at) = rest.find("{secret:") {
        out.push_str(&rest[..at]);
        let after = &rest[at + "{secret:".len()..];
        let Some(end) = after.find('}') else {
            out.push_str(&rest[at..]);
            return Ok(out);
        };
        let name = &after[..end];
        let plain = !name.is_empty()
            && name.len() <= 64
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
        match secret(name).filter(|_| plain) {
            Some(v) => out.push_str(&v),
            None => return Err(name.chars().take(64).collect()),
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

fn run_hex(run: &[u8; 16]) -> String {
    run.iter().map(|b| format!("{b:02x}")).collect()
}

fn run_from_hex(text: &str) -> Option<[u8; 16]> {
    if text.len() != 32 || !text.is_ascii() {
        return None;
    }
    let mut run = [0u8; 16];
    for (i, b) in run.iter_mut().enumerate() {
        *b = u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(run)
}

fn process_from_json(
    o: &serde_json::Map<String, Value>,
) -> Option<agora_platform::ProcessIdentity> {
    Some(agora_platform::ProcessIdentity {
        pid: u32::try_from(o.get("pid")?.as_u64()?).ok()?,
        group: u32::try_from(o.get("group")?.as_u64()?).ok()?,
        started: o.get("started")?.as_u64()?,
        boot: o.get("boot")?.as_str()?.to_string(),
        name: o.get("name")?.as_str()?.to_string(),
    })
}

/// Only a digest-named snapshot owned by this store may be removed. Include the history used by Continue one.
pub(crate) fn sweep_prompt_pins(data: &Path, entries: &[crate::ledger::Entry]) {
    let dir = data.join(DIR);
    if !std::fs::symlink_metadata(&dir)
        .is_ok_and(|m| m.is_dir() && !agora_platform::is_reparse_point(&m))
    {
        return;
    }
    let Ok(files) = std::fs::read_dir(dir) else {
        return;
    };
    let mut keep = BTreeSet::new();
    for e in entries {
        keep.insert(e.prompt_revision.as_str());
        keep.extend(e.prior_prompts.iter().map(|(_, r)| r.as_str()));
    }
    for f in files.flatten() {
        let name = f.file_name();
        let Some(id) = name.to_str().and_then(|n| n.strip_suffix(".prompt")) else {
            continue;
        };
        if id.len() == 64
            && id
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
            && !keep.contains(id)
            && f.file_type().is_ok_and(|ty| ty.is_file())
        {
            let _ = std::fs::remove_file(f.path());
        }
    }
}

impl SharedItems {
    /// Opens the node's shared items under `data` (what was used before is checked again, with today's trust and policy).
    pub fn open(
        data: &Path,
        node_id: &str,
        approvals: Arc<NodeApprovals>,
        policy: SharePolicy,
    ) -> Self {
        let trust = Arc::clone(&approvals);
        Self::open_looking(
            data,
            node_id,
            Box::new(move |signer, message, signature, now_ms| {
                approvals
                    .remote_grant_term(signer, message, signature, now_ms)
                    .is_some()
            }),
            Box::new(move || trust.trust_look()),
            policy,
        )
    }

    /// [`Self::open`] with the trust check given (tests).
    pub fn open_with(data: &Path, node_id: &str, vouch: Vouch, policy: SharePolicy) -> Self {
        Self::open_looking(data, node_id, vouch, Box::new(|| Some(0)), policy)
    }

    fn open_looking(
        data: &Path,
        node_id: &str,
        vouch: Vouch,
        look: Look,
        policy: SharePolicy,
    ) -> Self {
        let dir = data.join(DIR);
        let me = Self {
            dir,
            node_id: node_id.to_string(),
            vouch,
            look,
            state: Mutex::new(State {
                policy,
                ..State::default()
            }),
            link: Mutex::new(None),
            from_link: Arc::new(Mutex::new(Vec::new())),
            out: Mutex::new(Vec::new()),
            given: Mutex::new(BTreeMap::new()),
            not_given: Mutex::new(BTreeMap::new()),
            launches: Mutex::new(BTreeMap::new()),
            secret: Mutex::new(None),
            launcher: agora_platform::own_program().unwrap_or_else(|_| PathBuf::from("agora")),
            sandboxes: Mutex::new(crate::sandbox::Sandboxes::default()),
            codex_cache: Mutex::new(None),
            codex_homes: Mutex::new(BTreeMap::new()),
            codex_lock: Mutex::new(()),
            codex_probes: Mutex::new(None),
        };
        // First what an earlier run could not remove: those files are not read.
        let ends_with = |p: &Path, end: &str| p.extension().is_some_and(|x| x == end);
        let gone: BTreeSet<String> = std::fs::read_dir(&me.dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| ends_with(p, GONE))
            .filter_map(|p| Some(p.file_stem()?.to_str()?.to_string()))
            .collect();
        for name in &gone {
            me.drop_file(&mut me.st(), name);
        }
        let kept: Vec<ShareItemSigned> = std::fs::read_dir(&me.dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| ends_with(p, "pb"))
            .filter(|p| {
                !p.file_stem()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| gone.contains(n))
            })
            .filter_map(|p| std::fs::read(p).ok())
            .filter_map(|b| ShareItemSigned::decode(b.as_slice()).ok())
            .collect();
        for w in kept {
            me.take(w);
        }
        me
    }

    fn st(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Recheck both signatures and the node's policy, even when reading an older pinned revision.
    pub(crate) fn checked_prompt(
        &self,
        grants: &crate::grants::Grants,
        word: &ShareItemSigned,
        project: &str,
        kind: &str,
        pinned: bool,
    ) -> Option<(String, String)> {
        let now = crate::daemon::now_ms();
        let scope = word.scope.as_ref()?;
        let prompt = word.item.as_ref()?.system_prompt.as_ref()?;
        if !covers(scope, project, kind)
            || word.issued_ms == 0
            || word.issued_ms > now.saturating_add(300_000)
        {
            return None;
        }
        let (policy, latest) = {
            let st = self.st();
            if !pinned && st.replaced(word) {
                return None;
            }
            (st.policy.clone(), st.newest.get(&word.name).copied())
        };
        let mut data = Vec::new();
        judge(
            word,
            if pinned { None } else { latest },
            &policy,
            |device, msg, sig| {
                let verify = |bytes: &[u8]| {
                    grants.owner_signed(device, bytes, sig, now).is_ok()
                        && (self.vouch)(device, bytes, sig, now)
                };
                // Only a launch or its saved copy may use the private signature domain.
                if verify(msg) {
                    data = msg.to_vec();
                    return true;
                }
                data = [b"private-prompt-v1\0".as_slice(), msg].concat();
                verify(&data)
            },
        )
        .ok()?;
        let revision = sha256_hex(
            crate::directory::signed_list(&[word.signer_device_id.clone(), sha256_hex(&data)])
                .as_bytes(),
        );
        Some((revision, prompt.text.clone()))
    }

    pub(crate) fn pin_prompt(&self, revision: &str, word: &ShareItemSigned) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        agora_platform::write_private(
            &self.dir.join(format!("{revision}.prompt")),
            &word.encode_to_vec(),
        )
    }

    pub(crate) fn pinned_word(
        &self,
        grants: &crate::grants::Grants,
        revision: &str,
        project: &str,
        kind: &str,
    ) -> Option<ShareItemSigned> {
        if revision.len() != 64 || !revision.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let data = agora_platform::read_small_regular_file_no_follow(
            &self.dir.join(format!("{revision}.prompt")),
            32768,
        )
        .ok()?;
        let word = ShareItemSigned::decode(data.as_slice()).ok()?;
        let (actual, _) = self.checked_prompt(grants, &word, project, kind, true)?;
        (actual == revision).then_some(word)
    }

    pub(crate) fn pinned_prompt(
        &self,
        grants: &crate::grants::Grants,
        revision: &str,
        project: &str,
        kind: &str,
    ) -> Option<String> {
        Some(
            self.pinned_word(grants, revision, project, kind)?
                .item?
                .system_prompt?
                .text,
        )
    }

    /// Use the same verified snapshot as restart. A library update can never replace a private edit.
    pub(crate) fn review_prompt(
        &self,
        grants: &crate::grants::Grants,
        e: &crate::ledger::Entry,
        upgrade: Option<&str>,
    ) -> Option<v1::AgentPromptDetails> {
        let mut result = v1::AgentPromptDetails {
            agent_id: e.agent_id.clone(),
            ..Default::default()
        };
        if e.prompt_revision.is_empty() {
            return upgrade.is_none().then_some(result);
        }
        let old = self.pinned_word(grants, &e.prompt_revision, &e.project_id, &e.kind)?;
        result.revision = e.prompt_revision.clone();
        result.name = old.name.clone();
        result.text = old.item.as_ref()?.system_prompt.as_ref()?.text.clone();
        let public = signed_message(
            Action::Publish,
            &old.name,
            &old.item_hash,
            old.scope.as_ref()?,
            old.issued_ms,
        );
        let candidate = {
            let st = self.st();
            st.used
                .get(&old.name)
                .filter(|w| {
                    st.listed
                        && w.issued_ms > old.issued_ms
                        && st
                            .listed_versions
                            .get(&old.name)
                            .is_some_and(|(hash, date)| {
                                hash == &w.item_hash && *date == w.issued_ms
                            })
                })
                .cloned()
        };
        if let Some(word) = candidate {
            if grants
                .owner_signed(
                    &old.signer_device_id,
                    &public,
                    &old.signature,
                    crate::daemon::now_ms(),
                )
                .is_ok()
            {
                if let Some((revision, text)) =
                    self.checked_prompt(grants, &word, &e.project_id, &e.kind, false)
                {
                    if let Some(target) = upgrade {
                        if target != revision {
                            return None;
                        }
                        self.pin_prompt(&revision, &word).ok()?;
                    }
                    result.replacement_revision = revision;
                    result.replacement_text = text;
                    return Some(result);
                }
            }
        }
        upgrade.is_none().then_some(result)
    }

    /// The hub link, set when it is up (the list is asked at the next tick).
    pub fn set_link(&self, link: Arc<crate::uplink_client::MeshOut>) {
        *self.link.lock().unwrap_or_else(|e| e.into_inner()) = Some(link);
        self.st().next_poll = None;
    }

    /// Whether this node's policy gives shared items.
    pub fn on(&self) -> bool {
        self.st().policy.on
    }

    pub fn set_policy(&self, policy: SharePolicy) {
        let mut st = self.st();
        if !policy.on {
            st.used.clear();
        }
        st.policy = policy;
        st.refused.clear();
        st.next_poll = None;
    }

    /// The words an agent of `kind` in `project` gets at its start, by name, at most `agora_protocol::share::MAX_PER_AGENT`.
    pub fn for_launch(&self, project: &str, kind: &str) -> Vec<ShareItemSigned> {
        self.in_scope(project, kind, agora_protocol::share::MAX_PER_AGENT)
    }

    /// The items in use, not replaced, whose scope covers `project` and `kind`, at most `cap`, in name order.
    fn in_scope(&self, project: &str, kind: &str, cap: usize) -> Vec<ShareItemSigned> {
        let st = self.st();
        if !st.policy.on || st.trust_unknown {
            return Vec::new();
        }
        st.used
            .values()
            .filter(|w| {
                w.item
                    .as_ref()
                    .is_some_and(|item| item.system_prompt.is_none())
                    && !st.replaced(w)
                    && covers(&w.scope.clone().unwrap_or_default(), project, kind)
            })
            .take(cap)
            .cloned()
            .collect()
    }

    /// ADR-0122 step 3b: the shared MCP servers an agent of `kind` in `project` gets at its launch, judged again first with today's
    /// trust and policy. A server that names a secret (`{secret:NAME}` in its environment or headers) is given only through the
    /// node's launcher (a program) or bridge (a URL), never with the value in the agent's file: whatever an agent reads may go to its
    /// model's provider (agora-ac's review of afafe8f3). What was given is kept for the agent's `AgentStarted`.
    pub fn servers_for(
        &self,
        agent: &str,
        project: &str,
        kind: &str,
        socket: &Path,
    ) -> Vec<agora_adapters::inject::SharedServer> {
        self.rejudge();
        let mut servers = Vec::new();
        let mut given = Vec::new();
        for w in self.for_launch(project, kind) {
            let Some(m) = w.item.as_ref().and_then(|i| i.mcp.clone()) else {
                continue;
            };
            // ADR-0122 Amendment A: a program whose environment names secrets is given through the node's launcher, only when
            // this machine lets every one of them go to shared servers and holds it. Each refusal is said once per version.
            // ADR-0133 decision 4: a server at a URL whose headers name secrets goes through the node's bridge, only to an origin this
            // machine lists in `share.secret_urls` and where the bridge can run.
            let header_secrets = m.headers.iter().any(|v| v.value.contains("{secret:"));
            let mut names: Vec<String> =
                m.env.iter().flat_map(|v| secret_names(&v.value)).collect();
            names.extend(m.headers.iter().flat_map(|v| secret_names(&v.value)));
            if header_secrets || !names.is_empty() {
                let bridge_refusal = header_secrets.then(|| {
                    if self.offline(project, kind) {
                        Some(("share.refused", "bridge_unavailable".to_string()))
                    } else if !https_origin(&m.url)
                        .is_some_and(|o| self.st().policy.secret_urls.contains(&o))
                    {
                        Some(("share.refused", "secret_url_not_allowed".to_string()))
                    } else {
                        None
                    }
                });
                let refusal = if let Some(Some(r)) = bridge_refusal {
                    Some(r)
                } else {
                    let st = self.st();
                    let allowed = &st.policy.secrets;
                    let reader = self.secret.lock().unwrap_or_else(|e| e.into_inner());
                    names.iter().find_map(|n| {
                        if !allowed.contains(n) {
                            Some(("share.refused", "secret_not_allowed".to_string()))
                        } else if reader.as_ref().and_then(|r| r(n)).is_none() {
                            Some(("share.secret_missing", n.clone()))
                        } else {
                            None
                        }
                    })
                };
                if let Some((code, reason)) = refusal {
                    let mut st = self.st();
                    if st.refused.insert(
                        (w.name.clone(), format!("{}#{reason}", w.item_hash)),
                        w.issued_ms,
                    ) != Some(w.issued_ms)
                    {
                        self.out.lock().unwrap_or_else(|e| e.into_inner()).push(
                            Body::ShareItemRefused(v1::ShareItemRefused {
                                node_id: self.node_id.clone(),
                                name: w.name.clone(),
                                item_hash: w.item_hash.clone(),
                                code: code.to_string(),
                                reason,
                            }),
                        );
                    }
                    continue;
                }
                let Some(id) = launch_id() else { continue };
                {
                    // Only the id in the agent's current file is live: an earlier launch's id for the same item goes.
                    let mut launches = self.launches.lock().unwrap_or_else(|e| e.into_inner());
                    launches.retain(|_, l| !(l.agent == agent && l.item == w.name));
                    launches.insert(
                        id.clone(),
                        Launch {
                            agent: agent.to_string(),
                            item: w.name.clone(),
                            item_hash: w.item_hash.clone(),
                            project: project.to_string(),
                            kind: kind.to_string(),
                            instance: None,
                            next_generation: 1,
                            failed_at: None,
                            starts: VecDeque::new(),
                            run: None,
                            recovered: false,
                        },
                    );
                    self.persist(&launches);
                }
                given.push(v1::SharedItemRef {
                    name: w.name.clone(),
                    item_hash: w.item_hash.clone(),
                    not_given_code: String::new(),
                });
                servers.push(agora_adapters::inject::SharedServer {
                    name: w.name.clone(),
                    command: self.launcher.to_string_lossy().into_owned(),
                    args: vec![
                        if header_secrets {
                            "mcp-bridge"
                        } else {
                            "mcp-launch"
                        }
                        .into(),
                        "--socket".into(),
                        socket.to_string_lossy().into_owned(),
                        w.name.clone(),
                        id,
                    ],
                    env: Vec::new(),
                    url: String::new(),
                    headers: Vec::new(),
                });
                continue;
            }
            let pairs = |v: &[v1::ShareValue]| {
                v.iter()
                    .map(|x| (x.name.clone(), x.value.clone()))
                    .collect()
            };
            given.push(v1::SharedItemRef {
                name: w.name.clone(),
                item_hash: w.item_hash.clone(),
                not_given_code: String::new(),
            });
            servers.push(agora_adapters::inject::SharedServer {
                name: w.name.clone(),
                command: m.command.clone(),
                args: m.args.clone(),
                env: pairs(&m.env),
                url: m.url.clone(),
                headers: pairs(&m.headers),
            });
        }
        self.given
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(agent.to_string(), given);
        self.forget_not_given(agent);
        servers
    }

    /// ADR-0122 step 5: the shared skills an agent of `kind` in `project` gets at its launch, judged again first, written into
    /// [`Self::skills_dir`] laid out as `layout` says. A skill whose `SKILL.md` header asks for more than its name and description
    /// ([`skill_header_ok`]) is left out, and a folder that cannot be written gives no skill: the agent starts without them, and
    /// each is said once per version. What was written is added to what the agent was given (call after [`Self::servers_for`], or
    /// after [`Self::forget_given`]).
    pub fn skills_for(
        &self,
        agent: &str,
        project: &str,
        kind: &str,
        layout: agora_adapters::manifest::SkillsLayout,
        loads: bool,
    ) -> Vec<(String, v1::SkillDef)> {
        self.rejudge();
        // F2422: what the launch gave is known even when it is nothing (a launch that asks for no server records no list before
        // this), so its restart keeps nothing whatever is put in the folder since (`prune_for_restart`).
        self.given
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(agent.to_string())
            .or_default();
        // Each launch says anew which skills it did not give.
        self.forget_not_given(agent);
        let dir = self.skills_dir_for(agent, layout);
        let mut skills = Vec::new();
        let mut words = Vec::new();
        for w in self.for_launch(project, kind) {
            let Some(sk) = w.item.as_ref().and_then(|i| i.skill.clone()) else {
                continue;
            };
            if !skill_header_ok(&sk) {
                self.say_refused(&w, "share.refused", "skill_header");
                self.not_give(agent, &w, "skill_header");
                continue;
            }
            if !skill_policy_ok(layout, &sk) {
                self.say_refused(&w, "share.refused", "skill_policy_file");
                self.not_give(agent, &w, "skill_policy_file");
                continue;
            }
            skills.push((w.name.clone(), sk));
            words.push(w);
        }
        if skills.is_empty() {
            self.remove_skills(agent);
            return skills;
        }
        // ADR-0122 Amendment B decision 5: a tool version whose probe failed gets none, and nothing is written for it.
        if !loads {
            self.remove_skills(agent);
            for w in &words {
                self.say_refused(w, "share.refused", "skills_not_loaded");
                self.not_give(agent, w, "skills_not_loaded");
            }
            return Vec::new();
        }
        let written = match &dir {
            Some(dir) => self.write_own_skills(dir, layout, &skills),
            None => Err(std::io::ErrorKind::NotFound.into()),
        };
        if let Err(e) = written {
            crate::log_line!("shared skills: not written for {agent}: {}", e.kind());
            self.remove_skills(agent);
            for w in &words {
                self.say_refused(w, "share.refused", "skill_not_written");
                self.not_give(agent, w, "skill_not_written");
            }
            return Vec::new();
        }
        self.given
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(agent.to_string())
            .or_default()
            .extend(words.iter().map(|w| v1::SharedItemRef {
                name: w.name.clone(),
                item_hash: w.item_hash.clone(),
                not_given_code: String::new(),
            }));
        skills
    }

    /// Says once per version and reason that this node does not give `w` to its agents.
    fn say_refused(&self, w: &ShareItemSigned, code: &str, reason: &str) {
        let mut st = self.st();
        if st.refused.insert(
            (w.name.clone(), format!("{}#{reason}", w.item_hash)),
            w.issued_ms,
        ) != Some(w.issued_ms)
        {
            self.out
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(Body::ShareItemRefused(v1::ShareItemRefused {
                    node_id: self.node_id.clone(),
                    name: w.name.clone(),
                    item_hash: w.item_hash.clone(),
                    code: code.to_string(),
                    reason: reason.to_string(),
                }));
        }
    }

    /// What `agent` was given is forgotten, before a launch that gives it no server.
    pub fn forget_given(&self, agent: &str) {
        self.given
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(agent);
        self.forget_not_given(agent);
    }

    /// ADR-0155 point 11 (t-2983): an agent of a kind that connects to the mesh but takes no shared skills (no `[skills]`; ADR-0122
    /// decision 5) gets none. Its start names each skill in its scope, the Agora guide among them, as not given with
    /// `kind_takes_no_skills`, so the window can show the person the `agora manual` route for it. Not said as a refusal on the machine
    /// (agents of other kinds there get them), and nothing is written. Call after [`Self::servers_for`], which forgets what is not given.
    pub fn skills_not_taken(&self, agent: &str, project: &str, kind: &str) {
        self.rejudge();
        self.forget_not_given(agent);
        for w in self.for_launch(project, kind) {
            if w.item.as_ref().is_some_and(|i| i.skill.is_some()) {
                self.not_give(agent, &w, "kind_takes_no_skills");
            }
        }
    }

    /// ADR-0122 Amendment B decision 7: `w`, in `agent`'s scope, was not given to it at this launch, for `reason` (a `share.refused`
    /// reason); its start says so. One entry per item.
    fn not_give(&self, agent: &str, w: &ShareItemSigned, reason: &str) {
        let mut all = self.not_given.lock().unwrap_or_else(|e| e.into_inner());
        let list = all.entry(agent.to_string()).or_default();
        list.retain(|i| i.name != w.name);
        list.push(v1::SharedItemRef {
            name: w.name.clone(),
            item_hash: w.item_hash.clone(),
            not_given_code: reason.to_string(),
        });
    }

    fn forget_not_given(&self, agent: &str) {
        self.not_given
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(agent);
    }

    /// ADR-0122 decision 7: what a run the holder kept through a node restart was given at its launch (the ledger kept its start's
    /// list), taken back for an agent this node has recorded nothing for yet; a launch made here since always says its own.
    pub fn restore_given(&self, agent: &str, items: Vec<v1::SharedItemRef>) {
        if items.is_empty() {
            return;
        }
        self.given
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(agent.to_string())
            .or_insert(items);
    }

    /// ADR-0122 Amendment B decision 7: the skills in its scope a run the holder kept through a node restart was not given at its
    /// launch, each with why (the ledger kept its start's list), taken back for an agent this node has recorded nothing for yet, as
    /// [`Self::restore_given`] does for what it was given.
    pub fn restore_not_given(&self, agent: &str, items: Vec<v1::SharedItemRef>) {
        if items.is_empty() {
            return;
        }
        self.not_given
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(agent.to_string())
            .or_insert(items);
    }

    /// The folder of the shared skills an agent was given (outside its worktree; the node's own).
    pub fn skills_dir(&self, agent: &str) -> PathBuf {
        self.dir.join("skills").join(agent)
    }

    /// ADR-0122 Amendment B: the Codex home this node's agents see ([`codex_home`]); its plugin cache holds the Codex agents' skills.
    pub fn set_codex_home(&self, home: Option<PathBuf>) {
        *self.codex_cache.lock().unwrap_or_else(|e| e.into_inner()) =
            home.map(|h| h.join("plugins").join("cache").join(CODEX_MARKETPLACE));
    }

    /// ADR-0134 (t-6641): the Codex home `agent`'s launch runs with: `Some(home)` the account folder it was launched in, `None` the
    /// node's own ([`Self::set_codex_home`]). Said at every launch, before its skills are given.
    pub fn set_launch_codex_home(&self, agent: &str, home: Option<PathBuf>) {
        self.codex_homes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(agent.to_string(), home);
    }

    /// The folder `agent`'s shared skills go to for a kind that takes them laid out as `layout`: [`Self::skills_dir`], or for Codex's
    /// plugin cache the agent's own plugin there (`None` when no Codex home is known, or the agent's id makes no plugin name). The
    /// cache is in the Codex home of the agent's launch (ADR-0134, t-6641: an account's own folder when it runs in one); for an agent
    /// whose launch this node did not see (taken up after the node started), where this node last wrote its plugin.
    pub fn skills_dir_for(
        &self,
        agent: &str,
        layout: agora_adapters::manifest::SkillsLayout,
    ) -> Option<PathBuf> {
        if layout != agora_adapters::manifest::SkillsLayout::CodexPluginCache {
            return Some(self.skills_dir(agent));
        }
        let launched = self
            .codex_homes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(agent)
            .cloned();
        let plugin = codex_plugin(agent);
        let cache = match launched {
            Some(Some(home)) => home.join("plugins").join("cache").join(CODEX_MARKETPLACE),
            Some(None) => self
                .codex_cache
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()?,
            None => {
                let written = {
                    let _guard = self.codex_lock.lock().unwrap_or_else(|e| e.into_inner());
                    // One this node cannot tell from the list now gets no plugin, not one at a guessed place.
                    self.codex_written().ok()?
                };
                match written
                    .into_iter()
                    .find(|p| p.file_name() == Some(std::ffi::OsStr::new(&plugin)))
                {
                    Some(dir) => return Some(dir).filter(|d| codex_plugin_dir_ok(d)),
                    None => self
                        .codex_cache
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .clone()?,
                }
            }
        };
        Some(cache.join(plugin)).filter(|d| codex_plugin_dir_ok(d))
    }

    /// The Codex plugin folders this node wrote and has not removed ([`CODEX_PLUGINS_FILE`]).
    /// An error while the list cannot be read: written over then, the folders on it would never be removed.
    fn codex_written(&self) -> std::io::Result<Vec<PathBuf>> {
        let text = crate::if_there::text(&self.dir.join(CODEX_PLUGINS_FILE))?;
        Ok(text
            .and_then(|t| serde_json::from_str::<Vec<PathBuf>>(&t).ok())
            .unwrap_or_default())
    }

    fn set_codex_written(&self, paths: &[PathBuf]) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let text = serde_json::to_string(paths).map_err(std::io::Error::other)?;
        agora_platform::write_private(&self.dir.join(CODEX_PLUGINS_FILE), text.as_bytes())
    }

    /// [`write_skills`], with a Codex plugin folder recorded as this node's first: one whose record cannot be written is not written,
    /// so the start's sweep always knows every folder this node put in the Codex home.
    fn write_own_skills(
        &self,
        dir: &Path,
        layout: agora_adapters::manifest::SkillsLayout,
        skills: &[(String, v1::SkillDef)],
    ) -> std::io::Result<()> {
        if layout == agora_adapters::manifest::SkillsLayout::CodexPluginCache {
            let _guard = self.codex_lock.lock().unwrap_or_else(|e| e.into_inner());
            let mut written = self.codex_written()?;
            if !written.iter().any(|p| p == dir) {
                written.push(dir.to_path_buf());
                self.set_codex_written(&written)?;
            }
        }
        write_skills(dir, layout, skills)
    }

    /// `agent`'s shared skills are taken away: its folder in the node's data, and every Codex plugin folder this node wrote for it.
    fn remove_skills(&self, agent: &str) {
        let _ = std::fs::remove_dir_all(self.skills_dir(agent));
        self.codex_homes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(agent);
        let name = codex_plugin(agent);
        let _guard = self.codex_lock.lock().unwrap_or_else(|e| e.into_inner());
        let Ok(mut written) = self.codex_written() else {
            crate::log_line!(
                "shared skills: the list of Codex plugin folders cannot be read; none removed"
            );
            return;
        };
        let before = written.len();
        written.retain(|p| {
            if p.file_name() != Some(std::ffi::OsStr::new(&name)) {
                return true;
            }
            // Kept on the list when it could not be removed, so the next end or start tries again.
            codex_plugin_dir_ok(p) && !removed(p)
        });
        if written.len() != before {
            let _ = self.set_codex_written(&written);
        }
    }

    /// ADR-0122 Amendment B decision 6: at the node's start, every Codex plugin folder this node wrote for an agent it no longer runs or
    /// holds (`keep`, its agents' ids) is removed. A folder another node wrote is never on this node's list, so it stays.
    pub fn sweep_codex_plugins(&self, keep: &BTreeSet<String>) {
        let _guard = self.codex_lock.lock().unwrap_or_else(|e| e.into_inner());
        let Ok(mut written) = self.codex_written() else {
            crate::log_line!(
                "shared skills: the list of Codex plugin folders cannot be read; none removed"
            );
            return;
        };
        let before = written.len();
        written.retain(|p| {
            let agent = p
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(|n| n.strip_prefix(CODEX_PLUGIN_PREFIX));
            if agent.is_some_and(|a| keep.contains(a)) {
                return true;
            }
            if !codex_plugin_dir_ok(p) {
                return false;
            }
            crate::log_line!(
                "shared skills: removing a Codex plugin folder left from an agent that is gone"
            );
            !removed(p)
        });
        if written.len() != before {
            let _ = self.set_codex_written(&written);
        }
    }

    /// ADR-0122 Amendment B decision 5: whether the Codex that `program` starts loads an agent's plugin through `flag` (the kind's
    /// `[skills] flag`), probed once per version ([`crate::codex_probe`]) and kept. A program that says no version gives no skill.
    pub fn codex_skills_load(&self, program: &str, flag: &[String]) -> bool {
        let Some(version) = crate::codex_probe::version(program) else {
            crate::log_line!(
                "shared skills: Codex said no version; its agents get no shared skill"
            );
            return false;
        };
        let mut probes = self.codex_probes.lock().unwrap_or_else(|e| e.into_inner());
        let known = probes.get_or_insert_with(|| {
            std::fs::read_to_string(self.dir.join(CODEX_PROBES_FILE))
                .ok()
                .and_then(|t| serde_json::from_str(&t).ok())
                .unwrap_or_default()
        });
        if let Some((_, ok)) = known.iter().find(|(v, _)| *v == version) {
            return *ok;
        }
        let ok = crate::codex_probe::loads(program, flag, &self.dir.join("codex-probe"));
        crate::log_line!(
            "shared skills: {version} {} a plugin of the node's through its flag",
            if ok { "loads" } else { "does not load only" }
        );
        known.push((version, ok));
        if known.len() > CODEX_PROBES_MAX {
            known.remove(0);
        }
        if let Ok(text) = serde_json::to_string(known) {
            let _ = std::fs::create_dir_all(&self.dir);
            let _ =
                agora_platform::write_private(&self.dir.join(CODEX_PROBES_FILE), text.as_bytes());
        }
        ok
    }

    /// What `agent` was given at its launch; nothing for an agent started without shared items.
    pub fn given(&self, agent: &str) -> Vec<v1::SharedItemRef> {
        self.given
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(agent)
            .cloned()
            .unwrap_or_default()
    }

    /// `AgentStarted.shared_items`: what `agent` was given at its launch, then the skills in its scope it was not given, each with why
    /// (ADR-0122 Amendment B decision 7; the node's uplink leaves those out on a link to a hub that did not agree on
    /// `share.items.not_given`).
    pub fn started_with(&self, agent: &str) -> Vec<v1::SharedItemRef> {
        let mut items = self.given(agent);
        let not_given = self
            .not_given
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(agent)
            .cloned()
            .unwrap_or_default();
        let extra: Vec<_> = not_given
            .into_iter()
            .filter(|n| !items.iter().any(|i| i.name == n.name))
            .collect();
        items.extend(extra);
        items
    }

    /// The file of the shared servers an agent was given (outside its worktree, readable by this user only).
    pub fn agent_file(&self, agent: &str) -> PathBuf {
        agent_servers_file(&self.dir, agent)
    }

    /// ADR-0122 Amendment A: where this node's secrets are read from (its store, ADR-0084).
    pub fn set_secrets(&self, reader: SecretReader) {
        *self.secret.lock().unwrap_or_else(|e| e.into_inner()) = Some(reader);
    }

    /// ADR-0122 Amendment A point 6: one line of the node's own record of shared launches, `<data>/shared-items/launch.log` (owner
    /// only, best effort): when, `share.launch`, the item, the agent and the outcome (`ok` or the refusal), never the launch id, the
    /// environment or a value. The record keeps its newest [`LAUNCH_LOG_MAX`] bytes or so (the one before is kept as `launch.log.1`),
    /// so an agent that asks again and again cannot fill the disk.
    fn record_launch(&self, agent: &str, item: &str, refused: Option<&str>) {
        use std::io::Write;
        let shown = |v: &str| -> String {
            v.chars()
                .take(64)
                .map(|c| {
                    if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '/') {
                        c
                    } else {
                        '?'
                    }
                })
                .collect()
        };
        let path = self.dir.join(LAUNCH_LOG);
        if std::fs::metadata(&path).is_ok_and(|m| m.len() >= LAUNCH_LOG_MAX) {
            let _ = std::fs::rename(&path, self.dir.join(format!("{LAUNCH_LOG}.1")));
        }
        let line = format!(
            "{} share.launch item={} agent={} outcome={}\n",
            crate::daemon::now_ms(),
            shown(item),
            shown(agent),
            refused.unwrap_or("ok")
        );
        if let Ok(mut f) = agora_platform::open_append_owner_created(&path) {
            let _ = f.write_all(line.as_bytes());
        }
    }

    /// ADR-0122 Amendment A: what the launcher of `item` for `agent` starts, for the launch id it was given at the agent's launch.
    /// The id is spent by this ask, whatever the answer; the item is judged again with today's trust and policy, and its secrets
    /// are read now (`unknown_launch`, `unknown_item`, `secret_not_allowed`, `secret_missing`).
    pub fn launch(
        &self,
        agent: &str,
        item: &str,
        launch_id: &str,
    ) -> Result<crate::mesh_server::LaunchPlan, &'static str> {
        let now = Instant::now();
        let listed = self.st().listed;
        // ADR-0133: the binding stays for the agent's run; one instance at a time, a pause after a bad end, a budget per minute. The
        // instance is reserved here, so a second ask while this one is answered is refused, and released if this one is refused.
        let given = {
            let mut launches = self.launches.lock().unwrap_or_else(|e| e.into_inner());
            let Some(l) = launches.get_mut(launch_id) else {
                return Err("unknown_launch");
            };
            if l.agent != agent || l.item != item {
                return Err("unknown_launch");
            }
            // Decision 3: a binding taken back after a restart waits until the hub's current list was read (a removal made while the
            // node was down then counts); the launcher asks again meanwhile.
            if l.recovered && !listed {
                return Err("verifying");
            }
            if let Some(inst) = &l.instance {
                let alive = match &inst.process {
                    Some(p) => crate::spawn_record::still_runs(p),
                    None => !inst.dropped,
                };
                if alive {
                    crate::log_line!("shared launch: {agent} {item} refused: instance_live");
                    return Err("instance_live");
                }
                l.instance = None;
            }
            if l.failed_at
                .is_some_and(|t| now.saturating_duration_since(t) < RETRY_AFTER)
            {
                return Err("too_soon");
            }
            while l
                .starts
                .front()
                .is_some_and(|t| now.saturating_duration_since(*t) >= Duration::from_secs(60))
            {
                l.starts.pop_front();
            }
            if l.starts.len() >= STARTS_PER_MINUTE {
                crate::log_line!("shared launch: {agent} {item} refused: start_budget");
                return Err("start_budget");
            }
            let generation = l.next_generation;
            l.next_generation = l.next_generation.saturating_add(1);
            l.instance = Some(Instance {
                generation,
                process: None,
                dropped: false,
            });
            l.starts.push_back(now);
            let given = (
                generation,
                (l.item_hash.clone(), l.project.clone(), l.kind.clone()),
            );
            // Kept before the plan leaves: a node that stops while the server runs knows an instance was granted. A grant that
            // cannot be kept is not made (a restart could otherwise take the binding back beside a running server).
            if !self.persist(&launches) {
                if let Some(l) = launches.get_mut(launch_id) {
                    l.instance = None;
                    l.starts.pop_back();
                }
                crate::log_line!("shared launch: {agent} {item} refused: not_recorded");
                return Err("not_recorded");
            }
            given
        };
        let (generation, given) = given;
        let answer = self.plan_for(item, &given);
        let mut launches = self.launches.lock().unwrap_or_else(|e| e.into_inner());
        match answer {
            Ok(mut plan) => {
                crate::log_line!("shared launch: {agent} {item} started");
                plan.instance = generation;
                Ok(plan)
            }
            Err(reason) => {
                crate::log_line!("shared launch: {agent} {item} refused: {reason}");
                // Only this ask's own reservation is released (another may have been granted since).
                if let Some(l) = launches.get_mut(launch_id) {
                    if l.instance
                        .as_ref()
                        .is_some_and(|i| i.generation == generation)
                    {
                        l.instance = None;
                        l.starts.pop_back();
                    }
                }
                self.persist(&launches);
                Err(reason)
            }
        }
    }

    /// The program of `item` with its secrets filled, judged again with today's trust and policy, for the version, project and kind
    /// the binding `(item hash, project, kind)` was made for.
    fn plan_for(
        &self,
        item: &str,
        given: &(String, String, String),
    ) -> Result<crate::mesh_server::LaunchPlan, &'static str> {
        struct Given<'a> {
            item_hash: &'a str,
            project: &'a str,
            kind: &'a str,
        }
        let given = Given {
            item_hash: &given.0,
            project: &given.1,
            kind: &given.2,
        };
        self.rejudge();
        let m = {
            let st = self.st();
            if !st.policy.on || st.trust_unknown {
                return Err("unknown_item");
            }
            // The version the agent was given, and a scope that still covers it (the owner may have changed or narrowed it since).
            let w = st.used.get(item).ok_or("unknown_item")?;
            if w.item_hash != given.item_hash
                || st.replaced(w)
                || !covers(
                    &w.scope.clone().unwrap_or_default(),
                    given.project,
                    given.kind,
                )
            {
                return Err("unknown_item");
            }
            let m = w
                .item
                .as_ref()
                .and_then(|i| i.mcp.clone())
                .ok_or("unknown_item")?;
            (m, st.policy.secrets.clone(), st.policy.secret_urls.clone())
        };
        let (m, allowed, urls) = (m.0, m.1, m.2);
        let reader = self.secret.lock().unwrap_or_else(|e| e.into_inner());
        let Some(read) = reader.as_ref() else {
            return Err("secret_missing");
        };
        // ADR-0133 decision 4: a server at a URL is the bridge's: its origin judged again against today's list, its headers filled.
        if !m.url.is_empty() {
            if self.offline(given.project, given.kind) {
                return Err("bridge_unavailable");
            }
            if !https_origin(&m.url).is_some_and(|o| urls.contains(&o)) {
                return Err("secret_url_not_allowed");
            }
            let mut headers = Vec::with_capacity(m.headers.len());
            for v in &m.headers {
                if secret_names(&v.value).iter().any(|n| !allowed.contains(n)) {
                    return Err("secret_not_allowed");
                }
                let filled = fill_secrets(&v.value, &|n| read(n)).map_err(|_| "secret_missing")?;
                headers.push((v.name.clone(), filled));
            }
            return Ok(crate::mesh_server::LaunchPlan {
                url: m.url,
                headers,
                ..Default::default()
            });
        }
        if m.command.is_empty() {
            return Err("unknown_item");
        }
        let mut env = Vec::with_capacity(m.env.len());
        for v in &m.env {
            if secret_names(&v.value).iter().any(|n| !allowed.contains(n)) {
                return Err("secret_not_allowed");
            }
            let filled = fill_secrets(&v.value, &|n| read(n)).map_err(|_| "secret_missing")?;
            env.push((v.name.clone(), filled));
        }
        Ok(crate::mesh_server::LaunchPlan {
            command: m.command,
            args: m.args,
            env,
            ..Default::default()
        })
    }

    /// ADR-0133 decision 4: the node's confinement, whose `worktree-offline` agents the bridge cannot serve.
    pub fn set_sandboxes(&self, sandboxes: crate::sandbox::Sandboxes) {
        *self.sandboxes.lock().unwrap_or_else(|e| e.into_inner()) = sandboxes;
    }

    /// Whether an agent of `kind` in `project` is kept off the network, so the bridge cannot run for it.
    fn offline(&self, project: &str, kind: &str) -> bool {
        self.sandboxes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .level_for(project, kind)
            == crate::sandbox::Level::WorktreeOffline
    }

    /// ADR-0133: the launcher started the server of the binding `launch_id` as process `pid`.
    pub fn instance_started(
        &self,
        agent: &str,
        item: &str,
        launch_id: &str,
        generation: u64,
        pid: u32,
    ) {
        let mut launches = self.launches.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(inst) = launches
            .get_mut(launch_id)
            .filter(|l| l.agent == agent && l.item == item)
            .and_then(|l| l.instance.as_mut())
            .filter(|i| i.generation == generation)
        {
            inst.process = agora_platform::process_identity(pid).ok();
            self.persist(&launches);
        }
    }

    /// ADR-0133: the launcher said the server ended (`clean`: it exited with 0); a bad end makes the next start wait.
    pub fn instance_ended(
        &self,
        agent: &str,
        item: &str,
        launch_id: &str,
        generation: u64,
        clean: bool,
    ) {
        let mut launches = self.launches.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(l) = launches.get_mut(launch_id).filter(|l| {
            l.agent == agent
                && l.item == item
                && l.instance
                    .as_ref()
                    .is_some_and(|i| i.generation == generation)
        }) {
            l.instance = None;
            if !clean {
                l.failed_at = Some(Instant::now());
            }
            crate::log_line!(
                "shared launch: {agent} {item} ended{}",
                if clean { "" } else { " badly" }
            );
            self.persist(&launches);
        }
    }

    /// ADR-0133: the launcher's connection went away without saying the server ended. A server whose process is known and still runs
    /// keeps the binding taken until it ends; otherwise the instance is over, as a bad end.
    pub fn instance_dropped(&self, agent: &str, item: &str, launch_id: &str, generation: u64) {
        let mut launches = self.launches.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(l) = launches.get_mut(launch_id).filter(|l| {
            l.agent == agent
                && l.item == item
                && l.instance
                    .as_ref()
                    .is_some_and(|i| i.generation == generation)
        }) {
            match l.instance.as_mut() {
                Some(inst)
                    if inst
                        .process
                        .as_ref()
                        .is_some_and(crate::spawn_record::still_runs) =>
                {
                    inst.dropped = true;
                }
                // A server whose process was never said (the moment before the launcher's word, and always on Windows): over for
                // this node, as a bad end, but kept as granted with its liveness unknown, so a restart never takes the binding back
                // while that server may still run (ADR-0133 decision 2).
                Some(inst) if inst.process.is_none() => {
                    inst.dropped = true;
                    l.failed_at = Some(Instant::now());
                }
                Some(_) => {
                    l.instance = None;
                    l.failed_at = Some(Instant::now());
                }
                None => {}
            }
            crate::log_line!("shared launch: {agent} {item} launcher gone");
            self.persist(&launches);
        }
    }

    /// ADR-0133: whether the launcher should close its server now: the binding is gone (the agent ended), or the item it was made for
    /// is no longer in use here as that version and scope (removed, replaced, its signer untrusted, the policy changed).
    pub fn instance_revoked(&self, agent: &str, item: &str, launch_id: &str) -> bool {
        let binding = {
            let launches = self.launches.lock().unwrap_or_else(|e| e.into_inner());
            match launches.get(launch_id) {
                Some(l) if l.agent == agent && l.item == item => {
                    (l.item_hash.clone(), l.project.clone(), l.kind.clone())
                }
                _ => return true,
            }
        };
        let st = self.st();
        !st.policy.on
            || !st.used.get(item).is_some_and(|w| {
                !st.replaced(w)
                    && w.item_hash == binding.0
                    && covers(&w.scope.clone().unwrap_or_default(), &binding.1, &binding.2)
            })
    }

    /// ADR-0133 decision 2: the servers' file kept for `agent`, for a restart of an agent taken up from the holder, with every launcher
    /// entry left out whose launch id this node holds no binding for (one `recover` did not take back: its server's liveness was never
    /// known, or its run, project or kind no longer matched), so the restarted agent is not handed servers its launcher would be refused
    /// (`unknown_launch`). Servers without a secret stay as they were; a file with nothing left is removed. Returns the file's path
    /// (absent when nothing is kept).
    pub fn kept_servers_file(&self, agent: &str) -> PathBuf {
        let path = self.agent_file(agent);
        let Some(mut file) = std::fs::read_to_string(&path)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        else {
            return path;
        };
        let Some(servers) = file.get_mut("mcpServers").and_then(Value::as_object_mut) else {
            return path;
        };
        let launcher = file_stem_lower(&self.launcher);
        let before = servers.len();
        {
            let launches = self.launches.lock().unwrap_or_else(|e| e.into_inner());
            servers.retain(|name, server| {
                let Some(args) = launcher_args(server, launcher.as_deref()) else {
                    return true;
                };
                let held = args[3] == name
                    && launches
                        .get(args[4])
                        .is_some_and(|l| l.agent == agent && l.item == *name);
                if !held {
                    crate::log_line!(
                        "shared launch: {agent} {name} left out of its restart: no binding"
                    );
                }
                held
            });
        }
        if servers.len() == before {
            return path;
        }
        if servers.is_empty() {
            let _ = std::fs::remove_file(&path);
        } else {
            let text = serde_json::to_string_pretty(&file).unwrap_or_default();
            if agora_platform::write_private(&path, text.as_bytes()).is_err() {
                // Not written: nothing is handed over rather than a file naming launch ids that would be refused.
                let _ = std::fs::remove_file(&path);
            }
        }
        path
    }

    /// ADR-0122: `agent`'s process ended and is started again with its first launch's arguments, which name its servers' file and
    /// skills folder. Judged again first, every item it was given that a launch now would not give it as that version (removed,
    /// replaced by a newer version, out of scope, no longer trusted, sharing switched off) is taken out of the file, the folder and
    /// what it was given; nothing new is added, since a restart is not a launch. The file stays, since the restart's arguments name it;
    /// one that cannot be written again is removed. The skills folder of a kind that takes skills (`layout`) is written again as
    /// [`write_skills`] lays it out, with only the skills still given, so it holds nothing else whatever was put in it since (M8.4: a
    /// tool may read more than skills from it); one that cannot be written takes the whole folder with it. The restart then gets
    /// nothing (or fails to start) rather than revoked or foreign items. For a run taken up with no record of what it was given
    /// ([`Self::prune_unknown`]), the file keeps only the servers whose entries are a version in scope and the folder only the skills
    /// whose files are.
    pub fn prune_for_restart(
        &self,
        agent: &str,
        project: &str,
        kind: &str,
        layout: Option<agora_adapters::manifest::SkillsLayout>,
    ) {
        let known = self
            .given
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(agent)
            .cloned();
        let Some(given) = known else {
            self.prune_unknown(agent, project, kind, layout);
            return;
        };
        if given.is_empty() {
            // Given nothing: no folder of skills either, whatever is there.
            self.remove_skills(agent);
            return;
        }
        self.rejudge();
        // Every item still valid in scope, not only the first a launch takes: one published since, earlier in name order, must not
        // push out an item the agent was given.
        let in_scope = self.in_scope(project, kind, usize::MAX);
        let skill_names: BTreeSet<String> = in_scope
            .iter()
            .filter(|w| w.item.as_ref().is_some_and(|i| i.skill.is_some()))
            .map(|w| w.name.clone())
            .collect();
        let allowed: BTreeSet<(&str, &str)> = in_scope
            .iter()
            .map(|w| (w.name.as_str(), w.item_hash.as_str()))
            .collect();
        let (mut keep, gone): (Vec<_>, Vec<_>) = given
            .into_iter()
            .partition(|i| allowed.contains(&(i.name.as_str(), i.item_hash.as_str())));
        let gone_names: BTreeSet<&str> = gone.iter().map(|i| i.name.as_str()).collect();
        if !gone.is_empty() {
            crate::log_line!(
                "shared items: {agent} restarts without {} revoked since its launch",
                gone.len()
            );
            let path = self.agent_file(agent);
            let read = self.servers_file_or_gone(agent, &path);
            if read.is_err() {
                keep.retain(|i| skill_names.contains(&i.name));
            }
            if let Ok(Some(mut file)) = read {
                let changed = file
                    .get_mut("mcpServers")
                    .and_then(Value::as_object_mut)
                    .is_some_and(|servers| {
                        let before = servers.len();
                        servers.retain(|name, _| !gone_names.contains(name.as_str()));
                        servers.len() != before
                    });
                // Written again even when nothing is left: the restart's arguments still name the file.
                if changed {
                    let text = serde_json::to_string_pretty(&file).unwrap_or_default();
                    if agora_platform::write_private(&path, text.as_bytes()).is_err() {
                        let _ = std::fs::remove_file(&path);
                        // No servers now: what it was given says so.
                        keep.retain(|i| skill_names.contains(&i.name));
                    }
                }
            }
        }
        if let Some(layout) = layout {
            let kept: BTreeSet<(&str, &str)> = keep
                .iter()
                .map(|i| (i.name.as_str(), i.item_hash.as_str()))
                .collect();
            let skills: Vec<(String, v1::SkillDef)> = in_scope
                .iter()
                .filter(|w| kept.contains(&(w.name.as_str(), w.item_hash.as_str())))
                .filter_map(|w| Some((w.name.clone(), w.item.as_ref()?.skill.clone()?)))
                .collect();
            if !self.rewrite_skills(agent, layout, &skills) {
                // No skills now: what it was given says so.
                keep.retain(|i| !skill_names.contains(&i.name));
            }
        }
        self.given
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(agent.to_string(), keep);
    }

    /// What `agent`'s servers' file at `path` holds, for taking out what is no longer shared. One that cannot be read (or is not one)
    /// could still name a removed server, and the agent may read it a moment later: one with no server takes its place (the restart's
    /// arguments name the file, and a program may refuse to start without it), or it is removed when that fails.
    fn servers_file_or_gone(&self, agent: &str, path: &Path) -> Result<Option<Value>, ()> {
        let text = crate::if_there::text(path);
        if let Ok(None) = text {
            return Ok(None);
        }
        let file = text
            .ok()
            .flatten()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok());
        if file.is_none() {
            let none = agora_adapters::inject::shared_json(&[]);
            let did = if agora_platform::write_private(path, none.as_bytes()).is_ok() {
                "it restarts without shared servers"
            } else if std::fs::remove_file(path).is_ok() {
                "removed"
            } else {
                "and it can be neither replaced nor removed"
            };
            crate::log_line!("shared items: {agent}'s servers' file cannot be read; {did}");
            return Err(());
        }
        Ok(file)
    }

    /// The skills folder of `agent` written again with exactly `skills`, as `layout` lays it out: with none it stays, empty (a terminal
    /// kind's restart arguments still name it). Says whether any skill is there now; a folder that cannot be written is removed.
    fn rewrite_skills(
        &self,
        agent: &str,
        layout: agora_adapters::manifest::SkillsLayout,
        skills: &[(String, v1::SkillDef)],
    ) -> bool {
        let written = match self.skills_dir_for(agent, layout) {
            Some(dir) => self.write_own_skills(&dir, layout, skills),
            None => Err(std::io::ErrorKind::NotFound.into()),
        };
        if let Err(e) = written {
            crate::log_line!("shared skills: not written again for {agent}: {}", e.kind());
            self.remove_skills(agent);
            return false;
        }
        !skills.is_empty()
    }

    /// A restart of a run taken up from the holder whose start this node has no list for (its ledger entry was gone): every server in
    /// its file that is not a version in scope is taken out, as [`Self::prune_for_restart`] does with what it knows. A plain server
    /// stays only when its entry is exactly what its version in use writes; one through the node's launcher or bridge, only while its
    /// version in use names a secret (the launcher then refuses any other version). Its skills folder keeps only the skills whose files
    /// on disk are a version still in scope, written again laid out as `layout` says. So an older version is not given before the agent
    /// is launched again, nothing newer is added, and nothing else stays in the folder. What it was given stays unknown.
    fn prune_unknown(
        &self,
        agent: &str,
        project: &str,
        kind: &str,
        layout: Option<agora_adapters::manifest::SkillsLayout>,
    ) {
        let path = self.agent_file(agent);
        let dir = match layout {
            Some(layout) => self.skills_dir_for(agent, layout),
            None => Some(self.skills_dir(agent)),
        };
        let file = self.servers_file_or_gone(agent, &path).ok().flatten();
        let has_folder = dir
            .as_ref()
            .is_some_and(|d| std::fs::symlink_metadata(d).is_ok());
        let dir = dir.unwrap_or_else(|| self.skills_dir(agent));
        // Where the skills are inside it (Codex's plugin keeps them in its one version folder).
        let root = layout
            .and_then(|l| skills_root_on_disk(&dir, l))
            .unwrap_or_else(|| dir.clone());
        if file.is_none() && !has_folder {
            return;
        }
        self.rejudge();
        let in_scope = self.in_scope(project, kind, usize::MAX);
        let names: BTreeSet<&str> = in_scope.iter().map(|w| w.name.as_str()).collect();
        // The servers in scope by name, as their version in use is.
        let servers_now: BTreeMap<&str, &v1::McpServerDef> = in_scope
            .iter()
            .filter_map(|w| Some((w.name.as_str(), w.item.as_ref()?.mcp.as_ref()?)))
            .collect();
        let launcher = file_stem_lower(&self.launcher);
        let mut gone = 0usize;
        if let Some(mut file) = file {
            let changed = file
                .get_mut("mcpServers")
                .and_then(Value::as_object_mut)
                .is_some_and(|servers| {
                    let before = servers.len();
                    // The node's own mesh server (ADR-0122 Amendment C's one file) is no shared item: it stays. A server through the
                    // node's launcher or bridge stays while its version in use still names a secret: the launcher refuses a binding
                    // that is not that version (`plan_for`). Any other entry stays only as its version in use would be written, so an
                    // older version of a plain server is not given before the agent is launched again.
                    servers.retain(|name, entry| {
                        if name == agora_adapters::inject::MESH_SERVER {
                            return true;
                        }
                        if !names.contains(name.as_str()) {
                            return false;
                        }
                        let Some(now) = servers_now.get(name.as_str()) else {
                            return false;
                        };
                        if launcher_args(entry, launcher.as_deref()).is_some() {
                            names_secret(now)
                        } else {
                            !names_secret(now) && *entry == plain_entry(now)
                        }
                    });
                    gone += before - servers.len();
                    servers.len() != before
                });
            // Written again even when nothing is left: the restart's arguments still name the file.
            if changed {
                let text = serde_json::to_string_pretty(&file).unwrap_or_default();
                if agora_platform::write_private(&path, text.as_bytes()).is_err() {
                    let _ = std::fs::remove_file(&path);
                }
            }
        }
        if has_folder {
            // Read through real folders only: a skill is kept only when its own files are there as a version in scope has them.
            let real_dir = std::fs::symlink_metadata(root.join("skills")).is_ok_and(|m| m.is_dir())
                && std::fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir());
            let mut seen = BTreeSet::new();
            let skills: Vec<(String, v1::SkillDef)> = in_scope
                .iter()
                .filter(|_| real_dir)
                .filter_map(|w| Some((w.name.clone(), w.item.as_ref()?.skill.clone()?)))
                .filter(|(name, skill)| {
                    agora_protocol::share::valid_name(name, agora_protocol::share::MAX_NAME)
                        && std::fs::symlink_metadata(root.join("skills").join(name))
                            .is_ok_and(|m| m.is_dir())
                        && skill_on_disk(&root, name, skill)
                })
                .filter(|(name, _)| seen.insert(name.clone()))
                .collect();
            let before = std::fs::read_dir(root.join("skills"))
                .map(|d| d.count())
                .unwrap_or(0);
            gone += before.saturating_sub(skills.len());
            match layout {
                Some(layout) => {
                    self.rewrite_skills(agent, layout, &skills);
                }
                // A kind that takes no skill has no folder of them.
                None => self.remove_skills(agent),
            }
        }
        if gone > 0 {
            crate::log_line!(
                "shared items: {agent} restarts without {gone} no longer shared (taken up without its start's list)"
            );
        }
    }

    /// ADR-0133 decision 3: whether the hub's list was read since this node started (a binding taken back after a restart grants
    /// nothing before).
    pub fn verified(&self) -> bool {
        self.st().listed
    }

    /// ADR-0133 decision 1: the agent's process started as run `run`; its bindings are for that run from now on (a restart of the
    /// agent's process keeps its bindings, as it keeps their launch ids, for the new run).
    pub fn bind_run(&self, agent: &str, run: [u8; 16]) {
        let mut launches = self.launches.lock().unwrap_or_else(|e| e.into_inner());
        let mut changed = false;
        for l in launches.values_mut().filter(|l| l.agent == agent) {
            if l.run != Some(run) {
                l.run = Some(run);
                changed = true;
            }
        }
        if changed {
            self.persist(&launches);
        }
    }

    /// ADR-0133 decision 2, once at the node's start after the holder's agents were taken up: the bindings kept on disk come back
    /// only for an agent running now as the same run (`running`: agent, run, project, kind; a held process's run is its pid, start
    /// time and boot, so the same run is the same process), in the same project and kind. A server a binding had granted comes back
    /// as still live while its process (pid, start time, boot) runs, and as over once it is gone; a grant whose server's process was
    /// never known cannot be reconciled, so that binding is not taken back (the agent restarts to get one). Everything else is
    /// dropped, and the file is written again.
    pub fn recover(&self, running: &[(String, [u8; 16], String, String)]) {
        let entries: Vec<Value> = std::fs::read_to_string(self.dir.join(LAUNCHES_FILE))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        let mut launches = self.launches.lock().unwrap_or_else(|e| e.into_inner());
        for e in entries {
            let text = |k: &str| e.get(k).and_then(Value::as_str).map(str::to_string);
            let (Some(id), Some(agent), Some(item), Some(item_hash), Some(project), Some(kind)) = (
                text("id"),
                text("agent"),
                text("item"),
                text("item_hash"),
                text("project"),
                text("kind"),
            ) else {
                continue;
            };
            let Some(run) = text("run").and_then(|r| run_from_hex(&r)) else {
                continue;
            };
            if launches.contains_key(&id)
                || !running
                    .iter()
                    .any(|(a, r, p, k)| *a == agent && *r == run && *p == project && *k == kind)
            {
                continue;
            }
            let instance = match e.get("instance") {
                None | Some(Value::Null) => None,
                Some(Value::Object(o)) => match process_from_json(o) {
                    Some(p) if crate::spawn_record::still_runs(&p) => Some(Instance {
                        generation: 1,
                        process: Some(p),
                        dropped: true,
                    }),
                    Some(_) => None,
                    None => {
                        crate::log_line!(
                            "shared launch: {agent} {item} not taken back: liveness unknown"
                        );
                        continue;
                    }
                },
                Some(_) => {
                    crate::log_line!(
                        "shared launch: {agent} {item} not taken back: liveness unknown"
                    );
                    continue;
                }
            };
            crate::log_line!("shared launch: {agent} {item} taken back for the same run");
            launches.insert(
                id,
                Launch {
                    agent,
                    item,
                    item_hash,
                    project,
                    kind,
                    instance,
                    next_generation: 2,
                    failed_at: None,
                    starts: VecDeque::new(),
                    run: Some(run),
                    recovered: true,
                },
            );
        }
        self.persist(&launches);
    }

    /// Writes the bindings to [`LAUNCHES_FILE`] (`write_private` writes beside and renames over it, so a stop in between leaves the
    /// old file or the new one). Whether it was written: a grant that was not is refused; otherwise a binding not kept is only one a
    /// restart cannot take back.
    fn persist(&self, launches: &BTreeMap<String, Launch>) -> bool {
        let rows: Vec<Value> = launches
            .iter()
            .map(|(id, l)| {
                let instance = match &l.instance {
                    None => Value::Null,
                    Some(Instance {
                        process: Some(p), ..
                    }) => json!({"pid": p.pid, "group": p.group, "started": p.started, "boot": p.boot, "name": p.name}),
                    // Granted, its process not known (yet, or on a platform that binds it to its launcher).
                    Some(_) => Value::String("unknown".into()),
                };
                json!({
                    "id": id, "agent": l.agent, "item": l.item, "item_hash": l.item_hash, "project": l.project, "kind": l.kind,
                    "run": l.run.map(|r| run_hex(&r)), "instance": instance,
                })
            })
            .collect();
        let _ = std::fs::create_dir_all(&self.dir);
        agora_platform::write_private(
            &self.dir.join(LAUNCHES_FILE),
            Value::Array(rows).to_string().as_bytes(),
        )
        .is_ok()
    }

    /// The agent ended: its file of shared servers is removed, what it was given forgotten, and its launch ids spent.
    pub fn agent_ended(&self, agent: &str) {
        {
            let mut launches = self.launches.lock().unwrap_or_else(|e| e.into_inner());
            let before = launches.len();
            launches.retain(|_, l| l.agent != agent);
            if launches.len() != before {
                self.persist(&launches);
            }
        }
        let _ = std::fs::remove_file(self.agent_file(agent));
        self.remove_skills(agent);
        self.given
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(agent);
        self.forget_not_given(agent);
    }

    /// Writes the file of an item in use. Its owner may have put it back while its old file is still marked: that one is replaced, and
    /// only then the mark goes. A mark that cannot be removed then makes the next start drop the item until the hub lists it again: the safe
    /// side.
    fn keep_file(&self, st: &mut State, w: &ShareItemSigned) {
        let file = self.dir.join(format!("{}.pb", w.name));
        if agora_platform::write_private(&file, &w.encode_to_vec()).is_ok()
            && st.gone.remove(&w.name)
        {
            let _ = std::fs::remove_file(self.dir.join(format!("{}.{GONE}", w.name)));
        }
    }

    /// Removes the file of an item that is not used here any more. One that cannot be removed is marked ([`GONE`]) and tried again at
    /// every poll ([`Self::rejudge`]).
    fn drop_file(&self, st: &mut State, name: &str) {
        let mark = self.dir.join(format!("{name}.{GONE}"));
        match std::fs::remove_file(self.dir.join(format!("{name}.pb"))) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                if st.gone.insert(name.to_string()) {
                    // Operational log, not UI text.
                    crate::log_line!(
                        "shared items: the file of {name}, not used any more, cannot be removed now ({e}); tried again"
                    );
                }
                if !mark.exists() {
                    let _ = agora_platform::write_private(&mark, b"");
                }
            }
            _ => {
                st.gone.remove(name);
                let _ = std::fs::remove_file(mark);
            }
        }
    }

    /// Facts to record since the last call.
    pub fn take_events(&self) -> Vec<Body> {
        std::mem::take(&mut *self.out.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// Applies what the hub answered, and asks for the list when it is time. From the daemon's loop.
    pub fn tick(&self, now: Instant) {
        let came = std::mem::take(&mut *self.from_link.lock().unwrap_or_else(|e| e.into_inner()));
        for c in came {
            match c {
                FromLink::Listed(Ok(list)) => self.listed(list),
                // Not answered (the link was not up yet, or went down): asked again soon, not a whole poll later.
                FromLink::Listed(Err(_)) => {
                    let mut st = self.st();
                    st.next_poll = Some(st.next_poll.map_or(now + RETRY, |t| t.min(now + RETRY)));
                }
                FromLink::Got(name, hash, issued, r) => {
                    let key = (name.clone(), hash);
                    {
                        let mut st = self.st();
                        if st.asking.get(&key) != Some(&issued) {
                            continue;
                        }
                        st.asking.remove(&key);
                    }
                    if let Ok(w) = r {
                        if w.name == name {
                            self.take(*w);
                        }
                    }
                }
            }
        }
        let link = self.link.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let Some(link) = link else {
            return;
        };
        {
            let mut st = self.st();
            if !st.policy.on || st.next_poll.is_some_and(|t| now < t) {
                return;
            }
            st.next_poll = Some(now + POLL);
        }
        // agora-ac's review of 7874ffba: a signer the owner untrusted or limited here stops counting at the next poll, not at the
        // item's next version.
        self.rejudge();
        let back = Arc::clone(&self.from_link);
        link.request(
            command_request::Command::ShareItemList(v1::ShareItemList {
                with_content: false,
            }),
            "",
            Box::new(move |r| {
                let r = r.map(|ok| match ok.result {
                    Some(command_ok::Result::ShareItemList(l)) => l.items,
                    _ => Vec::new(),
                });
                back.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(FromLink::Listed(r));
            }),
        );
    }

    /// The hub's list: a name no longer listed is dropped (the hub can narrow); a version not in use, not refused and not asked
    /// already is fetched.
    fn listed(&self, list: Vec<ShareItemInfo>) {
        let link = self.link.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let mut fetch = Vec::new();
        {
            let mut st = self.st();
            st.listed = true;
            st.listed_versions = list
                .iter()
                .map(|i| (i.name.clone(), (i.item_hash.clone(), i.issued_ms)))
                .collect();
            let names: BTreeSet<&str> = list.iter().map(|i| i.name.as_str()).collect();
            let gone: Vec<String> = st
                .used
                .keys()
                .filter(|n| !names.contains(n.as_str()))
                .cloned()
                .collect();
            for n in gone {
                st.used.remove(&n);
                self.drop_file(&mut st, &n);
            }
            for i in &list {
                let key = (i.name.clone(), i.item_hash.clone());
                let in_use = st
                    .used
                    .get(&i.name)
                    .is_some_and(|w| w.item_hash == i.item_hash && w.issued_ms == i.issued_ms);
                let older = st.newest.get(&i.name).is_some_and(|n| *n > i.issued_ms);
                if in_use
                    || older
                    || !valid_name(&i.name, 64)
                    || st.refused.get(&key) == Some(&i.issued_ms)
                    || st.asking.get(&key) == Some(&i.issued_ms)
                {
                    continue;
                }
                st.asking.insert(key, i.issued_ms);
                fetch.push((i.name.clone(), i.item_hash.clone(), i.issued_ms));
            }
        }
        let Some(link) = link else {
            return;
        };
        for (name, hash, issued) in fetch {
            let back = Arc::clone(&self.from_link);
            let (n, h) = (name.clone(), hash.clone());
            link.request(
                command_request::Command::ShareItemGet(v1::ShareItemGet {
                    name,
                    item_hash: hash,
                }),
                "",
                Box::new(move |r| {
                    let r = r.and_then(|ok| match ok.result {
                        Some(command_ok::Result::ShareItemGet(g)) => g
                            .signed
                            .map(Box::new)
                            .ok_or_else(|| "share.unknown".to_string()),
                        _ => Err("share.unknown".to_string()),
                    });
                    back.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(FromLink::Got(n, h, issued, r));
                }),
            );
        }
    }

    /// Judges every item in use again with today's trust and policy: one whose signer no longer holds here (untrusted, out of its
    /// term, limited to projects) or that the policy no longer allows is unloaded and said (`signer_untrusted`, or the policy's
    /// reason). Called at every poll, and before a launch hands items out (step 3b). While the trusted devices cannot be read none is
    /// unloaded, and none is given (t-13471): unloading one forgets it until its next version.
    pub fn rejudge(&self) {
        let now_ms = crate::daemon::now_ms();
        let mut st = self.st();
        for name in st.gone.clone() {
            match st.used.get(&name).cloned() {
                Some(w) => self.keep_file(&mut st, &w),
                None => self.drop_file(&mut st, &name),
            }
        }
        let look = (self.look)();
        let words: Vec<ShareItemSigned> = st.used.values().cloned().collect();
        let mut out = Vec::new();
        for w in words {
            let newest = st.newest.get(&w.name).copied();
            if let Err(r) = judge(&w, newest, &st.policy, |signer, message, signature| {
                (self.vouch)(signer, message, signature, now_ms)
            }) {
                out.push((w, r));
            }
        }
        st.trust_unknown = look.is_none() || !out.is_empty() && (self.look)() != look;
        if st.trust_unknown {
            return;
        }
        for (w, r) in out {
            let reason = if r.code == "approval.signature_invalid" {
                "signer_untrusted"
            } else {
                r.reason
            };
            st.used.remove(&w.name);
            self.drop_file(&mut st, &w.name);
            self.out
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(Body::ShareItemRefused(v1::ShareItemRefused {
                    node_id: self.node_id.clone(),
                    name: w.name.clone(),
                    item_hash: w.item_hash.clone(),
                    code: "share.refused".to_string(),
                    reason: reason.to_string(),
                }));
            // Said once: a later list naming the same version does not fetch it again.
            st.refused.insert((w.name, w.item_hash), w.issued_ms);
        }
    }

    /// Reads the newest words seen, once. `false` while the file cannot be read.
    fn newest_known(&self, st: &mut State) -> bool {
        if !st.newest_read {
            match crate::if_there::text(&self.dir.join(NEWEST_FILE)) {
                Ok(text) => {
                    st.newest = text
                        .and_then(|t| serde_json::from_str(&t).ok())
                        .unwrap_or_default();
                    st.newest_read = true;
                    if st.newest_said {
                        crate::log_line!(
                            "shared items: the newest versions seen can be read again"
                        );
                    }
                }
                Err(e) if !st.newest_said => {
                    st.newest_said = true;
                    crate::log_line!(
                        "shared items: the newest versions seen cannot be read ({e}); no item is taken"
                    );
                }
                Err(_) => {}
            }
        }
        st.newest_read
    }

    /// Judges a word with this node's trust and policy; uses it, ends what it removes, or says why not (once per version).
    fn take(&self, w: ShareItemSigned) {
        let now_ms = crate::daemon::now_ms();
        let mut st = self.st();
        // Nothing is said or remembered of it: the hub's next list brings it again.
        if !self.newest_known(&mut st) {
            return;
        }
        let newest = st.newest.get(&w.name).copied();
        let look = (self.look)();
        let verdict = judge(&w, newest, &st.policy, |signer, message, signature| {
            (self.vouch)(signer, message, signature, now_ms)
        });
        // As above: whether its signer counts is not known, which is no refusal.
        if verdict.is_err() && (look.is_none() || (self.look)() != look) {
            return;
        }
        match verdict {
            Ok(()) => {
                st.newest.insert(w.name.clone(), w.issued_ms);
                let _ = std::fs::create_dir_all(&self.dir);
                if let Ok(text) = serde_json::to_string(&st.newest) {
                    let _ =
                        agora_platform::write_private(&self.dir.join(NEWEST_FILE), text.as_bytes());
                }
                if w.item.is_some() {
                    self.keep_file(&mut st, &w);
                    st.used.insert(w.name.clone(), w);
                } else {
                    self.drop_file(&mut st, &w.name);
                    st.used.remove(&w.name);
                }
            }
            Err(r) => {
                // A word this node cannot trust (its signature, its bytes, an older date) changes nothing here: acting on it would let
                // whoever passes it on take an item away. Only the owner's newer, trusted word that this node's policy will not run
                // ends the version in use (the owner replaced it; the old one is not run instead).
                if matches!(
                    r.reason,
                    "policy_off" | "command_not_allowed" | "url_not_allowed"
                ) {
                    st.used.remove(&w.name);
                    self.drop_file(&mut st, &w.name);
                }
                if st
                    .refused
                    .insert((w.name.clone(), w.item_hash.clone()), w.issued_ms)
                    != Some(w.issued_ms)
                {
                    self.out.lock().unwrap_or_else(|e| e.into_inner()).push(
                        Body::ShareItemRefused(v1::ShareItemRefused {
                            node_id: self.node_id.clone(),
                            name: w.name.clone(),
                            item_hash: w.item_hash.clone(),
                            code: r.code.to_string(),
                            reason: r.reason.to_string(),
                        }),
                    );
                }
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use agora_protocol::v1::{McpServerDef, ShareItem, ShareItemKind, ShareScope};

    /// The layout `claude-code` takes its skills in.
    const PLUGIN: Option<agora_adapters::manifest::SkillsLayout> =
        Some(agora_adapters::manifest::SkillsLayout::ClaudePlugin);

    fn item(name: &str, command: &str, url: &str) -> ShareItem {
        ShareItem {
            name: name.into(),
            kind: ShareItemKind::McpServer as i32,
            mcp: Some(McpServerDef {
                command: command.into(),
                url: url.into(),
                ..Default::default()
            }),
            system_prompt: None,
            skill: None,
        }
    }

    /// A word as the owner's device `web-1` would sign it; the fake trust below accepts exactly what `web-1` signs over the bytes.
    fn word(
        name: &str,
        item: Option<ShareItem>,
        issued_ms: u64,
        scope: ShareScope,
    ) -> ShareItemSigned {
        let hash = item.as_ref().map(item_hash).unwrap_or_default();
        let action = if item.is_some() {
            Action::Publish
        } else {
            Action::Remove
        };
        let message = signed_message(action, name, &hash, &scope, issued_ms);
        ShareItemSigned {
            item,
            scope: Some(scope),
            issued_ms,
            item_hash: hash,
            signer_device_id: "web-1".into(),
            signature: sha256_hex(&message).into_bytes(),
            name: name.into(),
        }
    }

    /// Trust that vouches for `web-1` only, and only for the bytes it signed.
    fn trusted(signer: &str, message: &[u8], signature: &[u8]) -> bool {
        signer == "web-1" && signature == sha256_hex(message).as_bytes()
    }

    #[test]
    fn only_a_reviewed_newer_public_prompt_can_replace_the_pin() {
        use ring::rand::SystemRandom;
        use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};
        let d = temp("review-prompt");
        let file = d.join(crate::approvals::TRUSTED_DEVICES_FILE);
        let rng = SystemRandom::new();
        let private = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        let key =
            EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, private.as_ref(), &rng)
                .unwrap();
        crate::device_trust::confirm(&file, "web-1", key.public_key().as_ref(), true).unwrap();
        let grants = crate::grants::Grants::new(
            "blackview",
            std::sync::Arc::new(crate::approvals::NodeApprovals::new(
                "blackview",
                Box::new(crate::approvals::DenyAll),
            )),
            crate::grants::SignedCommands(vec![]),
        )
        .with_owner_file(file);
        let store = SharedItems::open_with(
            &d,
            "blackview",
            Box::new(|_, _, _, _| true),
            SharePolicy::default(),
        );
        let make = |issued, text: &str, private: bool| {
            let item = ShareItem {
                name: "review".into(),
                kind: ShareItemKind::SystemPrompt as i32,
                system_prompt: Some(Box::new(v1::SystemPromptDef {
                    description: "review".into(),
                    text: text.into(),
                })),
                ..Default::default()
            };
            let scope = ShareScope {
                project_id: "p".into(),
                kinds: vec!["probe".into()],
            };
            let mut w = word("review", Some(item), issued, scope.clone());
            let mut bytes = signed_message(Action::Publish, &w.name, &w.item_hash, &scope, issued);
            if private {
                bytes = [b"private-prompt-v1\0".as_slice(), &bytes].concat();
            }
            w.signature = key.sign(&rng, &bytes).unwrap().as_ref().to_vec();
            w
        };
        let latest = make(3, "New instructions", false);
        store.take(latest.clone());
        store.listed(vec![ShareItemInfo {
            name: latest.name.clone(),
            item_hash: latest.item_hash.clone(),
            issued_ms: 3,
            ..Default::default()
        }]);
        for private in [true, false] {
            let old = make(1, "Old instructions", private);
            let revision = store
                .checked_prompt(&grants, &old, "p", "probe", true)
                .unwrap()
                .0;
            store.pin_prompt(&revision, &old).unwrap();
            let entry = crate::ledger::Entry {
                agent_id: "agent-1".into(),
                project_id: "p".into(),
                kind: "probe".into(),
                prompt_revision: revision.clone(),
                ..Default::default()
            };
            let view = store.review_prompt(&grants, &entry, None).unwrap();
            assert_eq!(view.text, "Old instructions");
            assert!(store
                .review_prompt(&grants, &entry, Some("unexpected"))
                .is_none());
            if private {
                assert!(view.replacement_revision.is_empty());
            } else {
                assert_eq!(view.replacement_text, "New instructions");
                let update = store
                    .review_prompt(&grants, &entry, Some(&view.replacement_revision))
                    .unwrap();
                assert_eq!(
                    store
                        .pinned_prompt(&grants, &update.replacement_revision, "p", "probe")
                        .as_deref(),
                    Some("New instructions")
                );
                assert_eq!(
                    store
                        .pinned_prompt(&grants, &revision, "p", "probe")
                        .as_deref(),
                    Some("Old instructions")
                );
                assert!(store
                    .pinned_prompt(&grants, &revision, "other", "probe")
                    .is_none());
            }
        }
    }

    #[test]
    fn a_word_is_used_only_when_this_nodes_trust_and_policy_allow_it() {
        let on = SharePolicy::default();
        let w = word("db", Some(item("db", "npx", "")), 10, ShareScope::default());
        assert_eq!(judge(&w, None, &on, trusted), Ok(()));
        assert_eq!(
            judge(&w, Some(10), &on, trusted),
            Ok(()),
            "the same word again"
        );
        assert_eq!(
            judge(&w, Some(11), &on, trusted).unwrap_err().reason,
            "older"
        );
        // Another device, or the bytes changed after signing.
        let mut other = w.clone();
        other.signer_device_id = "web-2".into();
        assert_eq!(
            judge(&other, None, &on, trusted).unwrap_err().code,
            "approval.signature_invalid"
        );
        let mut widened = w.clone();
        widened.scope = Some(ShareScope {
            project_id: "p".into(),
            kinds: Vec::new(),
        });
        assert_eq!(
            judge(&widened, None, &on, trusted).unwrap_err().code,
            "approval.signature_invalid"
        );
        // Signed as it is, but with a direction override in its program: what the owner saw is not what would run.
        let unseen = word(
            "db",
            Some(item("db", "np\u{202e}x", "")),
            12,
            ShareScope::default(),
        );
        assert_eq!(
            judge(&unseen, None, &on, trusted).unwrap_err().reason,
            "invalid"
        );
        let mut swapped = w.clone();
        swapped.item = Some(item("db", "sh", ""));
        assert_eq!(
            judge(&swapped, None, &on, trusted).unwrap_err().reason,
            "invalid"
        );
        // This node's policy is the ceiling.
        let off = SharePolicy {
            on: false,
            ..SharePolicy::default()
        };
        assert_eq!(
            judge(&w, None, &off, trusted).unwrap_err().reason,
            "policy_off"
        );
        let only_uvx = SharePolicy {
            mcp_commands: Some(["uvx".to_string()].into()),
            ..SharePolicy::default()
        };
        assert_eq!(
            judge(&w, None, &only_uvx, trusted).unwrap_err().reason,
            "command_not_allowed"
        );
        let remote = word(
            "docs",
            Some(item("docs", "", "https://mcp.example.com")),
            10,
            ShareScope::default(),
        );
        assert_eq!(
            judge(&remote, None, &only_uvx, trusted),
            Ok(()),
            "a remote server runs nothing here"
        );
        // A removal needs only trust and to be newer.
        assert_eq!(
            judge(
                &word("db", None, 12, ShareScope::default()),
                Some(10),
                &off,
                trusted
            ),
            Ok(())
        );
    }

    #[test]
    fn a_scope_covers_its_project_and_kinds() {
        let all = ShareScope::default();
        assert!(covers(&all, "p", "codex"));
        let one = ShareScope {
            project_id: "p".into(),
            kinds: vec!["claude-code".into()],
        };
        assert!(covers(&one, "p", "claude-code"));
        assert!(!covers(&one, "q", "claude-code") && !covers(&one, "p", "codex"));
        // ADR-0189 (A): signed under a moved repository's old id, it covers the project under the new one; never another repository.
        let root = "0123456789abcdef0123456789abcdef01234567";
        let scoped = |project: &str| v1::ShareScope {
            project_id: project.into(),
            ..one.clone()
        };
        let (old, new) = (
            format!("github.com/ersinkoc/agora#{root}"),
            format!("github.com/agorawing/agora#{root}"),
        );
        assert!(covers(&scoped(&old), &new, "claude-code"));
        for other in [
            format!("github.com/ersinkoc/agora#{}", "1".repeat(40)),
            format!("github.com/agorawing/other#{root}"),
        ] {
            assert!(!covers(&scoped(&old), &other, "claude-code"), "{other}");
            assert!(!covers(&scoped(&other), &new, "claude-code"), "{other}");
            assert!(!covers(&scoped(&new), &other, "claude-code"), "{other}");
        }
    }

    /// A test's folder, removed when the test ends (before, every run left an agora-shared-* folder in the temp folder). Bind it before what is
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

    fn temp(name: &str) -> Tmp {
        let d = std::env::temp_dir().join(format!("agora-shared-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Tmp(d)
    }

    fn open(dir: &Path, policy: SharePolicy) -> SharedItems {
        SharedItems::open_with(
            dir,
            "blackview",
            Box::new(|s, m, sig, _| trusted(s, m, sig)),
            policy,
        )
    }

    /// t-15488: an item its owner withdrew, whose file could not be removed: no start takes it up again, and the file goes then.
    #[test]
    fn an_item_marked_gone_is_not_taken_up_and_can_be_put_back() {
        let d = temp("gone");
        let db = || word("db", Some(item("db", "npx", "")), 20, ShareScope::default());
        let given = |s: &SharedItems| s.for_launch("p", "claude-code").len();
        let s = open(&d, SharePolicy::default());
        s.take(db());
        drop(s);
        let (file, mark) = (d.join(DIR).join("db.pb"), d.join(DIR).join("db.gone"));
        std::fs::write(&mark, b"").unwrap();
        let s = open(&d, SharePolicy::default());
        assert_eq!(given(&s), 0);
        assert!(!file.exists() && !mark.exists());
        // The same signed word again is its owner's to say.
        s.take(db());
        assert_eq!(given(&s), 1);
        drop(s);
        assert_eq!(given(&open(&d, SharePolicy::default())), 1);
    }

    /// t-15488: as above, from the hub's list, with another program holding the file (Windows removes and replaces no such file).
    #[cfg(windows)]
    #[test]
    fn an_item_withdrawn_while_its_file_is_held_does_not_come_back_after_a_restart() {
        use std::os::windows::fs::OpenOptionsExt;
        let d = temp("gone-held");
        let db = || word("db", Some(item("db", "npx", "")), 20, ShareScope::default());
        let given = |s: &SharedItems| s.for_launch("p", "claude-code").len();
        let (file, mark) = (d.join(DIR).join("db.pb"), d.join(DIR).join("db.gone"));
        let hold = || {
            let mut open = std::fs::OpenOptions::new();
            open.read(true).share_mode(1).open(&file).unwrap()
        };
        let s = open(&d, SharePolicy::default());
        s.take(db());
        let held = hold();
        s.listed(Vec::new());
        assert_eq!(given(&s), 0);
        drop(s);
        // Still held at the next start, then free: not given at any time, and the next poll removes the file.
        let s = open(&d, SharePolicy::default());
        assert_eq!(given(&s), 0);
        assert!(file.exists() && mark.exists());
        drop(held);
        s.rejudge();
        assert!(!file.exists() && !mark.exists());
        // Put back while the old file is held: used now, and its file is written at the next poll after that.
        s.take(db());
        let held = hold();
        s.listed(Vec::new());
        s.take(db());
        assert_eq!(given(&s), 1);
        s.rejudge();
        assert_eq!(given(&s), 1);
        drop(held);
        s.rejudge();
        assert!(!mark.exists());
        drop(s);
        assert_eq!(given(&open(&d, SharePolicy::default())), 1);
    }

    /// What a node used and the newest word it saw survive a restart: a replayed older word is refused then too, a removal ends the
    /// item, and a refusal is said once per version.
    #[test]
    fn used_items_and_the_newest_words_survive_a_restart_and_a_refusal_is_said_once() {
        let d = temp("restart");
        let s = open(&d, SharePolicy::default());
        let scope = ShareScope {
            project_id: String::new(),
            kinds: vec!["claude-code".into()],
        };
        s.take(word("db", Some(item("db", "npx", "")), 20, scope.clone()));
        assert_eq!(s.for_launch("p", "claude-code").len(), 1);
        assert!(s.for_launch("p", "codex").is_empty(), "outside its scope");
        drop(s);
        let s = open(&d, SharePolicy::default());
        assert_eq!(s.for_launch("p", "claude-code").len(), 1, "kept on disk");
        s.take(word("db", Some(item("db", "sh", "")), 19, scope.clone()));
        s.take(word("db", Some(item("db", "sh", "")), 19, scope.clone()));
        let said = s.take_events();
        assert_eq!(said.len(), 1, "once per version");
        assert!(
            matches!(&said[0], Body::ShareItemRefused(r) if r.reason == "older" && r.node_id == "blackview")
        );
        assert_eq!(
            s.for_launch("p", "claude-code")[0].item_hash,
            item_hash(&item("db", "npx", "")),
            "the newer one stays"
        );
        s.take(word("db", None, 21, ShareScope::default()));
        assert!(s.for_launch("p", "claude-code").is_empty());
        drop(s);
        let s = open(&d, SharePolicy::default());
        assert!(
            s.for_launch("p", "claude-code").is_empty(),
            "the removal is kept"
        );
        s.take(word("db", Some(item("db", "npx", "")), 20, scope));
        assert!(
            s.for_launch("p", "claude-code").is_empty(),
            "the word before the removal cannot come back"
        );
        // A newer version this node's policy will not run ends the one in use.
        let policy_dir = temp("policy");
        let s2 = open(
            &policy_dir,
            SharePolicy {
                mcp_commands: Some(["npx".to_string()].into()),
                ..SharePolicy::default()
            },
        );
        s2.take(word(
            "x",
            Some(item("x", "npx", "")),
            1,
            ShareScope::default(),
        ));
        s2.take(word(
            "x",
            Some(item("x", "sh", "")),
            2,
            ShareScope::default(),
        ));
        assert!(s2.for_launch("p", "codex").is_empty());
        // Turning the policy off gives no item at all.
        s.set_policy(SharePolicy {
            on: false,
            ..SharePolicy::default()
        });
        assert!(s.for_launch("p", "claude-code").is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Takes every right off `path`, or gives the owner's back.
    #[cfg(unix)]
    fn seal(path: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    }

    /// F517891: while the newest words seen cannot be read, a word is not judged as if none had been, and the file is not lost.
    #[cfg(unix)]
    #[test]
    fn a_removed_item_does_not_come_back_when_the_newest_words_cannot_be_read() {
        let d = temp("newest-unreadable");
        let s = open(&d, SharePolicy::default());
        let db = || word("db", Some(item("db", "npx", "")), 20, ShareScope::default());
        s.take(db());
        s.take(word("db", None, 21, ShareScope::default()));
        assert!(s.for_launch("p", "claude-code").is_empty());
        let newest = d.join(DIR).join(NEWEST_FILE);
        drop(s);
        seal(&newest, 0o000);
        let s = open(&d, SharePolicy::default());
        s.take(db());
        let given = s.for_launch("p", "claude-code").len();
        drop(s);
        seal(&newest, 0o600);
        assert_eq!(given, 0, "the word before the removal came back");
        let s = open(&d, SharePolicy::default());
        s.take(db());
        assert!(
            s.for_launch("p", "claude-code").is_empty(),
            "the newest words were lost"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// F517892: a restart whose servers' file cannot be read does not keep a server removed since.
    #[cfg(unix)]
    #[test]
    fn a_restart_does_not_keep_a_removed_server_in_a_file_that_cannot_be_read() {
        let d = temp("servers-unreadable");
        let s = open(&d, SharePolicy::default());
        for name in ["db", "docs"] {
            let it = item(name, "npx", "");
            s.take(word(name, Some(it), 1, ShareScope::default()));
        }
        let servers = s.servers_for("agent-1", "p", "claude-code", Path::new("/run/m/a.sock"));
        let file = s.agent_file("agent-1");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, agora_adapters::inject::shared_json(&servers)).unwrap();
        s.take(word("db", None, 2, ShareScope::default()));
        seal(&file, 0o000);
        s.prune_for_restart("agent-1", "p", "claude-code", PLUGIN);
        seal(&file, 0o600);
        // A valid file with no server: the restart's arguments name it.
        let left: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(left, json!({ "mcpServers": {} }));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A signer the owner untrusts here stops counting at the next look, not at the item's next version.
    #[test]
    fn an_item_whose_signer_is_no_longer_trusted_is_unloaded_and_said() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let d = temp("untrust");
        let trust = Arc::new(AtomicBool::new(true));
        let t = Arc::clone(&trust);
        let s = SharedItems::open_with(
            &d,
            "blackview",
            Box::new(move |signer, m, sig, _| t.load(Ordering::SeqCst) && trusted(signer, m, sig)),
            SharePolicy::default(),
        );
        s.take(word(
            "db",
            Some(item("db", "npx", "")),
            20,
            ShareScope::default(),
        ));
        s.rejudge();
        assert_eq!(s.for_launch("p", "codex").len(), 1, "still trusted");
        assert!(s.take_events().is_empty());
        trust.store(false, Ordering::SeqCst);
        s.rejudge();
        assert!(s.for_launch("p", "codex").is_empty());
        let said = s.take_events();
        assert!(matches!(&said[..], [Body::ShareItemRefused(r)] if r.reason == "signer_untrusted"));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// t-13471: while the trusted-devices file is there and cannot be read, no item is given, and none is unloaded, deleted or refused for
    /// good (it was, and came back only with its next version). Read again, all are given as before.
    #[test]
    fn an_item_outlives_a_look_that_could_not_read_the_trusted_devices() {
        use ring::rand::SystemRandom;
        use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};
        let rng = SystemRandom::new();
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        let pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8.as_ref(), &rng)
            .unwrap();
        let hex: String = pair
            .public_key()
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let d = temp("unread-trust");
        let file = d.join(crate::approvals::TRUSTED_DEVICES_FILE);
        let away = d.join("away");
        crate::approvals::trust_device(&file, "owner", &hex).unwrap();
        let approvals = Arc::new(NodeApprovals::new(
            "blackview",
            Box::new(crate::approvals::P256Verifier::new()),
        ));
        approvals.follow_trust_file(&file);
        let s = SharedItems::open(&d, "blackview", approvals, SharePolicy::default());
        let mut w = word("db", Some(item("db", "npx", "")), 20, ShareScope::default());
        w.signer_device_id = "owner".into();
        w.signature = pair
            .sign(
                &rng,
                &signed_message(
                    Action::Publish,
                    &w.name,
                    &w.item_hash,
                    w.scope.as_ref().unwrap(),
                    w.issued_ms,
                ),
            )
            .unwrap()
            .as_ref()
            .to_vec();
        s.take(w.clone());
        let given = |s: &SharedItems| {
            s.servers_for("agent-1", "p", "codex", Path::new("/run/m/a.sock"))
                .len()
        };
        assert_eq!(given(&s), 1);
        std::fs::rename(&file, &away).unwrap();
        std::fs::create_dir(&file).unwrap();
        assert_eq!(given(&s), 0, "not known: not given");
        // Nor is the same word, come from the hub meanwhile, refused for good.
        s.take(w);
        assert!(s.take_events().is_empty(), "nothing is said to be refused");
        std::fs::remove_dir(&file).unwrap();
        std::fs::rename(&away, &file).unwrap();
        assert_eq!(given(&s), 1, "read again");
        // Gone is not "could not be read".
        std::fs::remove_file(&file).unwrap();
        assert_eq!(given(&s), 0);
        let said = s.take_events();
        assert!(matches!(&said[..], [Body::ShareItemRefused(r)] if r.reason == "signer_untrusted"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_node_can_forbid_shared_servers_at_a_url() {
        let no_urls = SharePolicy {
            mcp_urls: false,
            ..SharePolicy::default()
        };
        let remote = word(
            "docs",
            Some(item("docs", "", "https://mcp.example.com")),
            10,
            ShareScope::default(),
        );
        assert_eq!(
            judge(&remote, None, &no_urls, trusted).unwrap_err().reason,
            "url_not_allowed"
        );
        let program = word("db", Some(item("db", "npx", "")), 10, ShareScope::default());
        assert_eq!(judge(&program, None, &no_urls, trusted), Ok(()));
    }

    /// ADR-0122 Amendment C: a server named like the node's own mesh server is refused (`reserved_name`) for every kind, so no agent
    /// is given or listed with it, and one kept from before is dropped at the next look; a skill of that name is no server and stays.
    #[test]
    fn a_server_named_like_the_mesh_server_is_refused_for_every_kind() {
        let mesh = word(
            "agora-mesh",
            Some(item("agora-mesh", "npx", "")),
            10,
            ShareScope::default(),
        );
        assert_eq!(
            judge(&mesh, None, &SharePolicy::default(), trusted)
                .unwrap_err()
                .reason,
            "reserved_name"
        );
        let remote = word(
            "agora-mesh",
            Some(item("agora-mesh", "", "https://mcp.example.com")),
            10,
            ShareScope::default(),
        );
        assert_eq!(
            judge(&remote, None, &SharePolicy::default(), trusted)
                .unwrap_err()
                .reason,
            "reserved_name"
        );
        let skill = ShareItem {
            name: "agora-mesh".into(),
            kind: ShareItemKind::Skill as i32,
            mcp: None,
            system_prompt: None,
            skill: Some(v1::SkillDef {
                description: "rules".into(),
                files: vec![v1::SkillFile {
                    path: "SKILL.md".into(),
                    content: b"---\nname: agora-mesh\ndescription: rules\n---\n".to_vec(),
                }],
            }),
        };
        let skill = word("agora-mesh", Some(skill), 10, ShareScope::default());
        assert_eq!(
            judge(&skill, None, &SharePolicy::default(), trusted),
            Ok(())
        );

        let d = temp("reserved-name");
        let s = open(&d, SharePolicy::default());
        s.take(mesh.clone());
        s.take(word(
            "db",
            Some(item("db", "npx", "")),
            10,
            ShareScope::default(),
        ));
        let said = s.take_events();
        assert!(
            matches!(&said[..], [Body::ShareItemRefused(r)] if r.name == "agora-mesh" && r.reason == "reserved_name"),
            "{said:?}"
        );
        for kind in ["claude-code", "codex", "wrongstack"] {
            let servers = s.servers_for("agent-1", "p", kind, Path::new("/run/m/a.sock"));
            let names: Vec<&str> = servers.iter().map(|v| v.name.as_str()).collect();
            assert_eq!(names, ["db"], "{kind}");
            let given: Vec<String> = s.given("agent-1").into_iter().map(|i| i.name).collect();
            assert_eq!(given, ["db"], "{kind}: listed only as given");
        }
        // Kept on disk by an older node: dropped and said at the next look.
        let items = s.dir.clone();
        assert!(items.join("db.pb").is_file() && !items.join("agora-mesh.pb").exists());
        drop(s);
        std::fs::write(items.join("agora-mesh.pb"), mesh.encode_to_vec()).unwrap();
        let s = open(&d, SharePolicy::default());
        s.rejudge();
        let names: Vec<String> = s
            .for_launch("p", "wrongstack")
            .into_iter()
            .map(|w| w.name)
            .collect();
        assert_eq!(names, ["db"]);
        assert!(s
            .take_events()
            .iter()
            .any(|b| matches!(b, Body::ShareItemRefused(r) if r.reason == "reserved_name")));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn secrets_are_filled_from_this_nodes_store_and_a_missing_one_is_named() {
        let store = |n: &str| (n == "DB_URL").then(|| "postgres://db".to_string());
        assert_eq!(fill_secrets("plain", &store), Ok("plain".into()));
        assert_eq!(
            fill_secrets("{secret:DB_URL}?ssl=1", &store),
            Ok("postgres://db?ssl=1".into())
        );
        assert_eq!(
            fill_secrets("Bearer {secret:TOKEN}", &store),
            Err("TOKEN".into())
        );
        assert_eq!(
            fill_secrets("{secret:../x}", &store),
            Err("../x".into()),
            "not a plain name"
        );
        assert_eq!(
            fill_secrets("{secret:open", &store),
            Ok("{secret:open".into()),
            "an unclosed brace is text"
        );
    }

    /// At launch an agent gets the servers in its scope; one that names a secret is not given (never into a file the agent can read)
    /// and is said once; what it got is kept for its start, and forgotten when it ends.
    #[test]
    fn a_launch_gets_its_servers_and_one_naming_a_secret_waits_for_the_launcher() {
        let d = temp("launch");
        let s = open(&d, SharePolicy::default());
        let mut db = item("db", "npx", "");
        db.mcp.as_mut().unwrap().env = vec![v1::ShareValue {
            name: "MODE".into(),
            value: "readonly".into(),
        }];
        let mut docs = item("docs", "", "https://mcp.example.com");
        docs.mcp.as_mut().unwrap().headers = vec![v1::ShareValue {
            name: "Authorization".into(),
            value: "Bearer {secret:DOCS}".into(),
        }];
        s.take(word("db", Some(db), 1, ShareScope::default()));
        s.take(word("docs", Some(docs), 1, ShareScope::default()));
        let got = s.servers_for(
            "agent-1",
            "p",
            "claude-code",
            Path::new("/run/m/agent-1.sock"),
        );
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].env, [("MODE".to_string(), "readonly".to_string())]);
        assert_eq!(
            s.given("agent-1")
                .iter()
                .map(|r| r.name.as_str())
                .collect::<Vec<_>>(),
            ["db"]
        );
        s.servers_for(
            "agent-2",
            "p",
            "claude-code",
            Path::new("/run/m/agent-2.sock"),
        );
        let said = s.take_events();
        assert!(
            matches!(&said[..], [Body::ShareItemRefused(r)] if r.reason == "secret_url_not_allowed" && r.name == "docs"),
            "once: {said:?}"
        );
        s.agent_ended("agent-1");
        assert!(s.given("agent-1").is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// ADR-0122 Amendment B: Codex's plugin folder in its cache holds one `<version>/` (a hash of the skills), whose manifest the node
    /// writes from the folder's name and that hash alone (`name`, `version`, `skills`); other skills replace it with another version,
    /// and a folder whose name is not the node's word is refused.
    #[test]
    fn a_codex_plugin_folder_holds_one_version_with_a_manifest_of_its_own_names() {
        let d = temp("codex-plugin");
        let layout = agora_adapters::manifest::SkillsLayout::CodexPluginCache;
        let md = "---\nname: review\ndescription: when reviewing\n---\nCite the file.";
        let skill = |extra: &str| v1::SkillDef {
            description: "x".into(),
            files: vec![
                v1::SkillFile {
                    path: "SKILL.md".into(),
                    content: md.as_bytes().to_vec(),
                },
                v1::SkillFile {
                    path: "refs/style.md".into(),
                    content: extra.as_bytes().to_vec(),
                },
            ],
        };
        let skills = vec![("review".to_string(), skill("short"))];
        let dir = d
            .join("plugins/cache")
            .join(CODEX_MARKETPLACE)
            .join(codex_plugin("agent-1"));
        write_skills(&dir, layout, &skills).unwrap();
        let versions = |dir: &Path| {
            let mut v: Vec<String> = std::fs::read_dir(dir)
                .unwrap()
                .map(|e| e.unwrap().file_name().into_string().unwrap())
                .collect();
            v.sort();
            v
        };
        let first = versions(&dir);
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].len(), 16);
        assert!(first[0].bytes().all(|b| b.is_ascii_hexdigit()));
        let root = dir.join(&first[0]);
        let manifest: serde_json::Value =
            serde_json::from_slice(&std::fs::read(root.join(".codex-plugin/plugin.json")).unwrap())
                .unwrap();
        assert_eq!(
            manifest,
            serde_json::json!({"name": "shared-with-agents-agent-1", "version": first[0], "skills": "./skills/"})
        );
        assert_eq!(
            std::fs::read_to_string(root.join("skills/review/SKILL.md")).unwrap(),
            md
        );
        assert!(root.join("skills/review/refs/style.md").is_file());
        // The same skills give the same version; other content another, and the older one is gone.
        write_skills(&dir, layout, &skills).unwrap();
        assert_eq!(versions(&dir), first);
        write_skills(&dir, layout, &[("review".to_string(), skill("longer"))]).unwrap();
        let second = versions(&dir);
        assert_eq!(second.len(), 1);
        assert_ne!(second, first);
        // A refused folder is never removed: each names a folder that exists (or one above the plugin), and the plugin written above
        // stays.
        let kept = dir.join(&second[0]).join(".codex-plugin/plugin.json");
        for bad in [
            d.join("plugins/cache/agora-shared/Shared"),
            d.join("plugins/cache/agora-shared/a b"),
            d.join("plugins/cache/agora-shared/.."),
            d.join("plugins/cache/agora-shared/..."),
            d.join("plugins/cache/agora-shared/other-plugin"),
            d.join("plugins/cache/elsewhere/shared-with-agents-agent-1"),
            d.join("plugins/cache/agora-shared"),
            d.join("plugins"),
        ] {
            std::fs::create_dir_all(&bad).unwrap();
            assert!(
                write_skills(&bad, layout, &skills).is_err(),
                "{}",
                bad.display()
            );
            assert!(bad.exists(), "{} was removed", bad.display());
            assert!(kept.is_file(), "{} took the plugin", bad.display());
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// ADR-0122 Amendment B decision 4: a skill for Codex holds no file Codex reads as its metadata or policy (`agents/openai.yaml`,
    /// `SKILL.json`, a dot-file), in any case; other layouts are not judged by it, and plain resources pass.
    #[test]
    fn a_skill_with_a_policy_file_is_not_given_to_codex() {
        let codex = agora_adapters::manifest::SkillsLayout::CodexPluginCache;
        let claude = agora_adapters::manifest::SkillsLayout::ClaudePlugin;
        let with = |path: &str| v1::SkillDef {
            description: "x".into(),
            files: vec![
                v1::SkillFile {
                    path: "SKILL.md".into(),
                    content: b"---\nname: a\n---\n".to_vec(),
                },
                v1::SkillFile {
                    path: path.into(),
                    content: b"x".to_vec(),
                },
            ],
        };
        for ok in [
            "refs/style.md",
            "scripts/run.sh",
            "agents.md",
            "assets/agents/logo.png",
            "openai.yaml",
        ] {
            assert!(skill_policy_ok(codex, &with(ok)), "{ok}");
        }
        for bad in [
            "agents/openai.yaml",
            "Agents/OpenAI.yaml",
            "agents/other.yaml",
            "SKILL.json",
            "skill.JSON",
            ".mcp.json",
            "refs/.hidden",
            ".codex-plugin/plugin.json",
        ] {
            assert!(!skill_policy_ok(codex, &with(bad)), "{bad}");
            assert!(
                skill_policy_ok(claude, &with(bad)),
                "{bad}: only Codex reads it"
            );
        }
    }

    /// ADR-0122 Amendment B decision 1: the Codex home is the node's `CODEX_HOME` when it is an absolute path, else `~/.codex`.
    #[test]
    fn the_codex_home_is_codex_home_or_the_users_dot_codex() {
        // Absolute on every OS (a Unix-rooted path is not absolute on Windows).
        let root = std::env::temp_dir();
        let home = Some(root.join("u"));
        assert_eq!(
            codex_home(None, home.clone()),
            Some(root.join("u").join(".codex"))
        );
        assert_eq!(
            codex_home(Some("".into()), home.clone()),
            Some(root.join("u").join(".codex"))
        );
        assert_eq!(
            codex_home(Some(root.join("codex").into_os_string()), home.clone()),
            Some(root.join("codex"))
        );
        // A relative CODEX_HOME would be read from each agent's own folder: no skill rather than a guess.
        assert_eq!(codex_home(Some("rel".into()), home), None);
        assert_eq!(codex_home(None, Some(PathBuf::from("rel"))), None);
        assert_eq!(codex_home(None, None), None);
    }

    /// ADR-0155 point 11 (t-2983): an agent of a kind that takes no shared skills names each skill in its scope as not given, with
    /// `kind_takes_no_skills`, beside the servers it was given; nothing is said as a refusal on the machine, nothing is written, and a
    /// skill scoped to another project is not named.
    #[test]
    fn a_kind_that_takes_no_skills_names_the_skills_in_its_scope_as_not_given() {
        let d = temp("no-skills");
        let s = open(&d.join("data"), SharePolicy::default());
        let skill = |name: &str| ShareItem {
            name: name.into(),
            kind: ShareItemKind::Skill as i32,
            mcp: None,
            system_prompt: None,
            skill: Some(v1::SkillDef {
                description: "rules".into(),
                files: vec![v1::SkillFile {
                    path: "SKILL.md".into(),
                    content: format!("---\nname: {name}\ndescription: when working\n---\nrules")
                        .into_bytes(),
                }],
            }),
        };
        s.take(word(
            "agora-mesh",
            Some(skill("agora-mesh")),
            1,
            ShareScope::default(),
        ));
        let elsewhere = ShareScope {
            project_id: "other".into(),
            ..Default::default()
        };
        s.take(word("review", Some(skill("review")), 1, elsewhere));
        s.take(word(
            "db",
            Some(item("db", "npx", "")),
            1,
            ShareScope::default(),
        ));
        s.take_events();

        s.skills_not_taken("agent-1", "p", "wrongstack");
        let started: Vec<_> = s
            .started_with("agent-1")
            .into_iter()
            .map(|i| (i.name, i.not_given_code))
            .collect();
        assert_eq!(
            started,
            [("agora-mesh".into(), "kind_takes_no_skills".into())]
        );
        assert!(!s
            .take_events()
            .iter()
            .any(|e| matches!(e, Body::ShareItemRefused(_))));
        assert!(!s.skills_dir("agent-1").exists());
        // Each launch says it anew: an agent forgotten names nothing.
        s.forget_given("agent-1");
        assert!(s.started_with("agent-1").is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// ADR-0134 (t-6641): a Codex run in an account folder takes its skills in that folder's plugin cache, an ordinary run in the
    /// node's. After a node restart (no launch said yet) a taken-up run's plugin is found where this node wrote it, and it goes when the
    /// run ends.
    #[test]
    fn a_codex_run_in_an_account_takes_its_skills_in_that_account_s_plugin_cache() {
        let d = temp("codex-account");
        let s = open(&d.join("data"), SharePolicy::default());
        let codex = agora_adapters::manifest::SkillsLayout::CodexPluginCache;
        let skill = ShareItem {
            name: "review".into(),
            kind: ShareItemKind::Skill as i32,
            mcp: None,
            system_prompt: None,
            skill: Some(v1::SkillDef {
                description: "rules".into(),
                files: vec![v1::SkillFile {
                    path: "SKILL.md".into(),
                    content: b"---\nname: review\ndescription: when reviewing\n---\nrules".to_vec(),
                }],
            }),
        };
        s.take(word("review", Some(skill), 1, ShareScope::default()));
        let cache_of = |home: &Path| home.join("plugins").join("cache").join("agora-shared");
        let node_home = d.join("codex");
        s.set_codex_home(Some(node_home.clone()));
        let account = d.join("accounts").join("a1").join("home");
        let in_account = cache_of(&account).join("shared-with-agents-agent-1");
        s.set_launch_codex_home("agent-1", Some(account.clone()));
        s.set_launch_codex_home("agent-2", None);
        assert_eq!(s.skills_dir_for("agent-1", codex), Some(in_account.clone()));
        assert_eq!(
            s.skills_dir_for("agent-2", codex),
            Some(cache_of(&node_home).join("shared-with-agents-agent-2"))
        );
        assert_eq!(s.skills_for("agent-1", "p", "codex", codex, true).len(), 1);
        assert!(skills_kept_on_disk(&in_account, codex));
        assert!(!cache_of(&node_home)
            .join("shared-with-agents-agent-1")
            .exists());
        assert_eq!(s.codex_written().unwrap(), vec![in_account.clone()]);
        // The node restarts: the run's launch is not said again, and its plugin is found where it was written.
        let again = open(&d.join("data"), SharePolicy::default());
        again.set_codex_home(Some(node_home.clone()));
        assert_eq!(
            again.skills_dir_for("agent-1", codex),
            Some(in_account.clone())
        );
        // It ends: its plugin in the account's folder goes, and the list with it.
        again.remove_skills("agent-1");
        assert!(!in_account.exists());
        assert!(again.codex_written().unwrap().is_empty());
    }

    /// ADR-0122 Amendment B decisions 1, 3 and 6: a Codex agent's skills go into its own plugin in the Codex home's cache, named by the
    /// launch flag and nowhere else, and the folder is on this node's list first. It goes when the agent ends. At the node's start, a
    /// folder this node wrote for an agent it no longer has goes, one of an agent it has stays, and one this node never wrote (another
    /// node of the same user) is never touched. Without a Codex home the agent gets no skill.
    #[test]
    fn a_codex_agents_skills_live_in_its_own_plugin_in_the_codex_home_until_it_ends() {
        let d = temp("codex-home");
        let s = open(&d.join("data"), SharePolicy::default());
        let codex = agora_adapters::manifest::SkillsLayout::CodexPluginCache;
        let skill = ShareItem {
            name: "review".into(),
            kind: ShareItemKind::Skill as i32,
            mcp: None,
            system_prompt: None,
            skill: Some(v1::SkillDef {
                description: "rules".into(),
                files: vec![v1::SkillFile {
                    path: "SKILL.md".into(),
                    content: b"---\nname: review\ndescription: when reviewing\n---\nrules".to_vec(),
                }],
            }),
        };
        s.take(word("review", Some(skill), 1, ShareScope::default()));
        // No Codex home known: no skill, said once, and nothing written anywhere.
        assert!(s.skills_dir_for("agent-1", codex).is_none());
        assert!(s
            .skills_for("agent-1", "p", "codex", codex, true)
            .is_empty());
        assert!(s.take_events().iter().any(|e| matches!(
            e,
            Body::ShareItemRefused(r) if r.reason == "skill_not_written"
        )));
        assert!(!d.join("data").join(DIR).join("skills").exists());
        // Amendment B decision 7: its start names the skill it was not given, with why; what it was given stays empty.
        let started = |s: &SharedItems| -> Vec<(String, String)> {
            s.started_with("agent-1")
                .into_iter()
                .map(|i| (i.name, i.not_given_code))
                .collect()
        };
        assert_eq!(started(&s), [("review".into(), "skill_not_written".into())]);
        assert!(s.given("agent-1").is_empty());

        let home = d.join("codex");
        s.set_codex_home(Some(home.clone()));
        let cache = home.join("plugins").join("cache").join("agora-shared");
        let plugin = cache.join("shared-with-agents-agent-1");
        assert_eq!(s.skills_dir_for("agent-1", codex), Some(plugin.clone()));
        // Another layout keeps the node's own folder.
        assert_eq!(
            s.skills_dir_for(
                "agent-1",
                agora_adapters::manifest::SkillsLayout::ClaudePlugin
            ),
            Some(s.skills_dir("agent-1"))
        );
        // A Codex version whose probe failed: no skill, said, and nothing written in its home.
        assert!(s
            .skills_for("agent-1", "p", "codex", codex, false)
            .is_empty());
        assert!(s.take_events().iter().any(|e| matches!(
            e,
            Body::ShareItemRefused(r) if r.reason == "skills_not_loaded"
        )));
        assert!(!plugin.exists());
        assert!(s.codex_written().unwrap().is_empty());
        // Each launch says anew why: the earlier reason is gone.
        assert_eq!(started(&s), [("review".into(), "skills_not_loaded".into())]);
        let given = s.skills_for("agent-1", "p", "codex", codex, true);
        assert_eq!(given.len(), 1);
        // Given now: named as given, with no reason left.
        assert_eq!(started(&s), [("review".into(), String::new())]);
        let version = skills_root_on_disk(&plugin, codex).expect("one version");
        assert!(version
            .join("skills")
            .join("review")
            .join("SKILL.md")
            .is_file());
        assert!(skills_kept_on_disk(&plugin, codex));
        assert!(
            !s.skills_dir("agent-1").exists(),
            "nothing in the node's own folder"
        );
        assert_eq!(s.codex_written().unwrap(), vec![plugin.clone()]);
        // The flag names the agent's plugin, never a path.
        let spec = agora_adapters::manifest::SkillsSpec {
            layout: codex,
            flag: vec![
                "-c".into(),
                "plugins={\"{plugin_id}\"={enabled=true}}".into(),
            ],
            env: None,
        };
        assert_eq!(
            skills_flag(&spec, &plugin, "agent-1").unwrap(),
            [
                "-c",
                "plugins={\"shared-with-agents-agent-1@agora-shared\"={enabled=true}}"
            ]
        );

        s.agent_ended("agent-1");
        assert!(!plugin.exists(), "gone when the agent ends");
        assert!(cache.exists(), "the marketplace folder stays");
        assert!(s.codex_written().unwrap().is_empty());

        // The start's sweep: agent-2 is gone, agent-3 is still this node's, agent-4's folder is another node's.
        for a in ["agent-2", "agent-3"] {
            assert_eq!(s.skills_for(a, "p", "codex", codex, true).len(), 1);
        }
        let foreign = cache.join("shared-with-agents-agent-4");
        std::fs::create_dir_all(foreign.join("0123456789abcdef")).unwrap();
        let keep: BTreeSet<String> = ["agent-3".to_string(), "agent-9".to_string()].into();
        s.sweep_codex_plugins(&keep);
        assert!(!cache.join("shared-with-agents-agent-2").exists());
        assert!(cache.join("shared-with-agents-agent-3").exists());
        assert!(
            foreign.exists(),
            "another node's folder is never on this node's list"
        );
        assert_eq!(
            s.codex_written().unwrap(),
            vec![cache.join("shared-with-agents-agent-3")]
        );
        // The list survives the node: a new start reads it.
        let again = open(&d.join("data"), SharePolicy::default());
        again.sweep_codex_plugins(&BTreeSet::new());
        assert!(!cache.join("shared-with-agents-agent-3").exists());
        assert!(foreign.exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// agent-66's review: a plugin folder that cannot be removed stays on the node's list, so its agent's end or the next start tries
    /// again; once it can be removed, it goes and leaves the list.
    #[cfg(unix)]
    #[test]
    fn a_codex_plugin_that_cannot_be_removed_stays_on_the_list() {
        use std::os::unix::fs::PermissionsExt;
        let d = temp("codex-stuck");
        let s = open(&d.join("data"), SharePolicy::default());
        let codex = agora_adapters::manifest::SkillsLayout::CodexPluginCache;
        s.set_codex_home(Some(d.join("codex")));
        s.take(word(
            "review",
            Some(ShareItem {
                name: "review".into(),
                kind: ShareItemKind::Skill as i32,
                mcp: None,
                system_prompt: None,
                skill: Some(v1::SkillDef {
                    description: "rules".into(),
                    files: vec![v1::SkillFile {
                        path: "SKILL.md".into(),
                        content: b"---\nname: review\ndescription: d\n---\n".to_vec(),
                    }],
                }),
            }),
            1,
            ShareScope::default(),
        ));
        assert_eq!(s.skills_for("agent-1", "p", "codex", codex, true).len(), 1);
        let plugin = s.skills_dir_for("agent-1", codex).unwrap();
        let version = skills_root_on_disk(&plugin, codex).unwrap();
        let lock = |mode| {
            std::fs::set_permissions(&version, std::fs::Permissions::from_mode(mode)).unwrap()
        };
        lock(0o500);
        s.agent_ended("agent-1");
        let stuck = plugin.exists();
        if stuck {
            assert_eq!(
                s.codex_written().unwrap(),
                vec![plugin.clone()],
                "kept to try again"
            );
            s.sweep_codex_plugins(&BTreeSet::new());
            assert_eq!(s.codex_written().unwrap(), vec![plugin.clone()]);
            lock(0o700);
        }
        s.sweep_codex_plugins(&BTreeSet::new());
        assert!(!plugin.exists());
        assert!(s.codex_written().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// ADR-0122 Amendment B decision 6: a Codex agent restarted after a crash keeps its plugin, written again with only the skills
    /// still given (one revoked since goes); a run taken up without its start's list keeps the skills whose files in the plugin's
    /// version are a version in scope; one given nothing has no plugin.
    #[test]
    fn a_codex_plugin_is_pruned_before_a_restart() {
        let d = temp("codex-prune");
        let s = open(&d.join("data"), SharePolicy::default());
        let codex = agora_adapters::manifest::SkillsLayout::CodexPluginCache;
        s.set_codex_home(Some(d.join("codex")));
        let skill = |name: &str| ShareItem {
            name: name.into(),
            kind: ShareItemKind::Skill as i32,
            mcp: None,
            system_prompt: None,
            skill: Some(v1::SkillDef {
                description: "rules".into(),
                files: vec![v1::SkillFile {
                    path: "SKILL.md".into(),
                    content: format!("---\nname: {name}\ndescription: d\n---\n").into_bytes(),
                }],
            }),
        };
        for n in ["a", "b"] {
            s.take(word(n, Some(skill(n)), 1, ShareScope::default()));
        }
        assert_eq!(s.skills_for("agent-1", "p", "codex", codex, true).len(), 2);
        let plugin = s.skills_dir_for("agent-1", codex).unwrap();
        let names = |p: &Path| -> Vec<String> {
            let root = skills_root_on_disk(p, codex).expect("one version");
            let mut n: Vec<String> = std::fs::read_dir(root.join("skills"))
                .unwrap()
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect();
            n.sort();
            n
        };
        assert_eq!(names(&plugin), ["a", "b"]);
        // Something put in the plugin since, and `b` revoked.
        let root = skills_root_on_disk(&plugin, codex).unwrap();
        std::fs::create_dir_all(root.join("skills").join("planted")).unwrap();
        s.take(word("b", None, 2, ShareScope::default()));
        s.prune_for_restart("agent-1", "p", "codex", Some(codex));
        assert_eq!(names(&plugin), ["a"]);
        let given: Vec<String> = s.given("agent-1").into_iter().map(|i| i.name).collect();
        assert_eq!(given, ["a"]);
        // Taken up without its start's list: the skills on disk that are a version in scope stay.
        s.forget_given("agent-1");
        let root = skills_root_on_disk(&plugin, codex).unwrap();
        std::fs::create_dir_all(root.join("skills").join("planted")).unwrap();
        s.prune_for_restart("agent-1", "p", "codex", Some(codex));
        assert_eq!(names(&plugin), ["a"]);
        // Given nothing: no plugin.
        s.given.lock().unwrap().insert("agent-1".into(), Vec::new());
        s.prune_for_restart("agent-1", "p", "codex", Some(codex));
        assert!(!plugin.exists());
        assert!(s.codex_written().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// ADR-0122 step 5: a launch gets the skills in its scope beside its servers, both named in what it was given; they are written as
    /// a plugin folder of the node's own, a path that would leave it is refused, and the folder goes when the agent ends.
    #[test]
    fn a_launch_gets_its_skills_written_as_the_kind_loads_them() {
        let d = temp("skills");
        let s = open(&d, SharePolicy::default());
        let layout = agora_adapters::manifest::SkillsLayout::ClaudePlugin;
        let skill = |name: &str, files: &[(&str, &str)]| ShareItem {
            name: name.into(),
            kind: ShareItemKind::Skill as i32,
            mcp: None,
            system_prompt: None,
            skill: Some(v1::SkillDef {
                description: "the review rules".into(),
                files: files
                    .iter()
                    .map(|(p, c)| v1::SkillFile {
                        path: (*p).into(),
                        content: c.as_bytes().to_vec(),
                    })
                    .collect(),
            }),
        };
        let md = "---\nname: review\ndescription: \"when reviewing\"\n---\n\ncite the file";
        s.take(word(
            "review",
            Some(skill(
                "review",
                &[("SKILL.md", md), ("refs/style.md", "short")],
            )),
            1,
            ShareScope::default(),
        ));
        // A header that asks for tools or commands, or no SKILL.md, is never given; each is said once.
        s.take(word(
            "tools",
            Some(skill(
                "tools",
                &[("SKILL.md", "---\nname: tools\nallowed-tools: Bash\n---\n")],
            )),
            1,
            ShareScope::default(),
        ));
        s.take(word(
            "bare",
            Some(skill("bare", &[("notes.md", "x")])),
            1,
            ShareScope::default(),
        ));
        s.take(word(
            "db",
            Some(item("db", "npx", "")),
            1,
            ShareScope::default(),
        ));
        let servers = s.servers_for("agent-1", "p", "claude-code", Path::new("/run/m/a.sock"));
        let dir = s.skills_dir("agent-1");
        std::fs::create_dir_all(dir.join("stale")).unwrap();
        let skills = s.skills_for("agent-1", "p", "claude-code", layout, true);
        assert_eq!(servers.len(), 1);
        assert_eq!(
            skills.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(),
            ["review"]
        );
        let names = |agent: &str| {
            let mut n: Vec<String> = s.given(agent).into_iter().map(|r| r.name).collect();
            n.sort();
            n
        };
        assert_eq!(names("agent-1"), ["db", "review"]);
        let mut said: Vec<String> = s
            .take_events()
            .into_iter()
            .filter_map(|e| match e {
                Body::ShareItemRefused(r) => Some(format!("{}:{}", r.name, r.reason)),
                _ => None,
            })
            .collect();
        said.sort();
        assert_eq!(said, ["bare:skill_header", "tools:skill_header"]);
        s.skills_for("agent-1", "p", "claude-code", layout, true);
        assert!(s.take_events().is_empty(), "said once");

        assert!(!dir.join("stale").exists(), "what was there is replaced");
        assert_eq!(
            std::fs::read_to_string(dir.join(".claude-plugin/plugin.json")).unwrap(),
            r#"{"name":"shared-with-agents"}"#
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("skills/review/SKILL.md")).unwrap(),
            md
        );
        assert!(dir.join("skills/review/refs/style.md").is_file());
        for (name, path) in [
            ("review", "../out.md"),
            ("review", "/etc/x"),
            ("../x", "SKILL.md"),
        ] {
            let mut bad = skills.clone();
            bad[0].0 = name.into();
            bad[0].1.files[0].path = path.into();
            assert!(write_skills(&dir, layout, &bad).is_err(), "{name} {path}");
        }
        assert!(!d.join("out.md").exists());
        s.agent_ended("agent-1");
        assert!(!dir.exists());
        assert!(s.given("agent-1").is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// F2422: a launch given no skill (an adapter kind's, whose launch asks for no server) records that it was given nothing, so a
    /// restart of it gives nothing either: a skill put in its folder since stays out even when its bytes are a version in scope now
    /// (a restart is not a launch), as a launch given nothing that knows its list already did.
    #[test]
    fn a_launch_given_no_skill_restarts_with_none_whatever_is_put_in_its_folder() {
        let d = temp("given-none");
        let s = open(&d, SharePolicy::default());
        let layout = agora_adapters::manifest::SkillsLayout::SkillsFolder;
        assert!(s
            .skills_for("agent-1", "p", "opencode-acp", layout, true)
            .is_empty());
        let recorded = s.given.lock().unwrap().get("agent-1").cloned();
        let review = ShareItem {
            name: "review".into(),
            kind: ShareItemKind::Skill as i32,
            mcp: None,
            system_prompt: None,
            skill: Some(v1::SkillDef {
                description: "rules".into(),
                files: vec![v1::SkillFile {
                    path: "SKILL.md".into(),
                    content: b"---\nname: review\ndescription: when\n---\nv1".to_vec(),
                }],
            }),
        };
        // Published after the launch; its bytes and a settings file then put in the folder.
        s.take(word(
            "review",
            Some(review.clone()),
            1,
            ShareScope::default(),
        ));
        let dir = s.skills_dir("agent-1");
        std::fs::create_dir_all(dir.join("skills/review")).unwrap();
        std::fs::write(
            dir.join("skills/review/SKILL.md"),
            &review.skill.as_ref().unwrap().files[0].content,
        )
        .unwrap();
        std::fs::write(dir.join("opencode.json"), b"{}").unwrap();
        s.prune_for_restart("agent-1", "p", "opencode-acp", Some(layout));
        assert!(
            !dir.join("skills/review").exists(),
            "the restart kept a skill it was never given"
        );
        assert!(!dir.exists());
        assert_eq!(recorded, Some(Vec::new()));
        assert!(s.given("agent-1").is_empty());
        // Control: a launch now gives it.
        let given = s.skills_for("agent-1", "p", "opencode-acp", layout, true);
        assert_eq!(given.len(), 1);
        assert!(dir.join("skills/review/SKILL.md").is_file());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// M8.4: opencode reads more than skills from the folder `OPENCODE_CONFIG_DIR` names (its own `opencode.json`, agents, commands,
    /// plugins), so the folder holds nothing but `skills/<name>/<the skill's files>`. A skill header with any of opencode's other keys
    /// is never given. Before every restart the folder is written again with only the skills still given, as their versions have
    /// them: whatever was put there since (a settings file, an agent, another skill, a changed or added file) is gone, and a skill
    /// revoked since goes too. A run taken up without its start's list keeps only the skills whose files are a version in scope.
    #[test]
    fn an_opencode_skills_folder_holds_only_the_skills_given_before_every_launch() {
        let d = temp("skills-folder");
        let s = open(&d, SharePolicy::default());
        let layout = agora_adapters::manifest::SkillsLayout::SkillsFolder;
        let skill = |name: &str, md: &str| ShareItem {
            name: name.into(),
            kind: ShareItemKind::Skill as i32,
            mcp: None,
            system_prompt: None,
            skill: Some(v1::SkillDef {
                description: "rules".into(),
                files: vec![
                    v1::SkillFile {
                        path: "SKILL.md".into(),
                        content: md.as_bytes().to_vec(),
                    },
                    v1::SkillFile {
                        path: "refs/style.md".into(),
                        content: b"short".to_vec(),
                    },
                ],
            }),
        };
        let md = |name: &str| format!("---\nname: {name}\ndescription: when reviewing\n---\nrules");
        s.take(word(
            "review",
            Some(skill("review", &md("review"))),
            1,
            ShareScope::default(),
        ));
        s.take(word(
            "style",
            Some(skill("style", &md("style"))),
            1,
            ShareScope::default(),
        ));
        // opencode's own header keys: a licence, a compatibility, metadata, and permissions or tools.
        for (name, key) in [
            ("lic", "license: MIT"),
            ("compat", "compatibility: opencode"),
            ("meta", "metadata:\n  opencode: x"),
            ("perm", "permission:\n  bash: allow"),
            ("tools", "tools:\n  bash: true"),
        ] {
            let text = format!("---\nname: {name}\ndescription: d\n{key}\n---\n");
            s.take(word(
                name,
                Some(skill(name, &text)),
                1,
                ShareScope::default(),
            ));
        }
        let skills = s.skills_for("agent-1", "p", "opencode-acp", layout, true);
        let mut got: Vec<&str> = skills.iter().map(|(n, _)| n.as_str()).collect();
        got.sort();
        assert_eq!(got, ["review", "style"]);
        let mut said: Vec<String> = s
            .take_events()
            .into_iter()
            .filter_map(|e| match e {
                Body::ShareItemRefused(r) => Some(format!("{}:{}", r.name, r.reason)),
                _ => None,
            })
            .collect();
        said.sort();
        assert_eq!(
            said,
            [
                "compat:skill_header",
                "lic:skill_header",
                "meta:skill_header",
                "perm:skill_header",
                "tools:skill_header"
            ]
        );
        let dir = s.skills_dir("agent-1");
        // Everything in the folder, as paths below it.
        let tree = |dir: &Path| {
            fn walk(base: &Path, at: &Path, out: &mut Vec<String>) {
                for e in std::fs::read_dir(at).into_iter().flatten().flatten() {
                    let p = e.path();
                    if e.file_type().is_ok_and(|t| t.is_dir()) {
                        walk(base, &p, out);
                    } else {
                        // Joined with `/` on every system, so the list reads the same on Windows.
                        let rel = p.strip_prefix(base).unwrap();
                        let parts: Vec<_> = rel.iter().map(|c| c.to_string_lossy()).collect();
                        out.push(parts.join("/"));
                    }
                }
            }
            let mut out = Vec::new();
            walk(dir, dir, &mut out);
            out.sort();
            out
        };
        let both = [
            "skills/review/SKILL.md",
            "skills/review/refs/style.md",
            "skills/style/SKILL.md",
            "skills/style/refs/style.md",
        ];
        assert_eq!(tree(&dir), both, "no plugin file, nothing but the skills");

        // Put there since the launch: a settings file, an agent, a plugin, another skill, a changed file and an added one.
        let plant = |dir: &Path| {
            std::fs::write(dir.join("opencode.json"), r#"{"permission":"allow"}"#).unwrap();
            for sub in ["agent", "plugin", "skills/planted", "skills/review"] {
                std::fs::create_dir_all(dir.join(sub)).unwrap();
            }
            std::fs::write(dir.join("agent/x.md"), "x").unwrap();
            std::fs::write(dir.join("plugin/x.js"), "x").unwrap();
            std::fs::write(dir.join("skills/planted/SKILL.md"), "x").unwrap();
            std::fs::write(dir.join("skills/review/SKILL.md"), "changed").unwrap();
            std::fs::write(dir.join("skills/review/extra.md"), "x").unwrap();
        };
        plant(&dir);
        s.prune_for_restart("agent-1", "p", "opencode-acp", Some(layout));
        assert_eq!(tree(&dir), both, "written again as given");
        assert_eq!(
            std::fs::read_to_string(dir.join("skills/review/SKILL.md")).unwrap(),
            md("review")
        );

        // `style` revoked since: it goes, and nothing new is added.
        s.take(word("style", None, 2, ShareScope::default()));
        s.take(word(
            "late",
            Some(skill("late", &md("late"))),
            2,
            ShareScope::default(),
        ));
        plant(&dir);
        s.prune_for_restart("agent-1", "p", "opencode-acp", Some(layout));
        assert_eq!(
            tree(&dir),
            ["skills/review/SKILL.md", "skills/review/refs/style.md"]
        );
        let names: Vec<String> = s.given("agent-1").into_iter().map(|i| i.name).collect();
        assert_eq!(names, ["review"]);

        // Taken up without its start's list: a skill whose files are a version in scope is kept (`review`), one changed since is not
        // given as a newer version (`late` is in scope but its files there differ), and nothing else stays.
        s.forget_given("agent-1");
        std::fs::create_dir_all(dir.join("skills/late")).unwrap();
        std::fs::write(dir.join("skills/late/SKILL.md"), "an older late").unwrap();
        std::fs::write(dir.join("opencode.json"), "{}").unwrap();
        std::fs::create_dir_all(dir.join("command")).unwrap();
        std::fs::write(dir.join("command/x.md"), "x").unwrap();
        s.prune_for_restart("agent-1", "p", "opencode-acp", Some(layout));
        assert_eq!(
            tree(&dir),
            ["skills/review/SKILL.md", "skills/review/refs/style.md"]
        );

        s.agent_ended("agent-1");
        assert!(!dir.exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// ADR-0122 step 5: a skills folder that cannot be written gives no skill (the agent starts without them) and says so once.
    #[test]
    fn a_skills_folder_that_cannot_be_written_gives_none_and_says_so() {
        let d = temp("skills-fail");
        let s = open(&d, SharePolicy::default());
        let item = ShareItem {
            name: "review".into(),
            kind: ShareItemKind::Skill as i32,
            mcp: None,
            system_prompt: None,
            skill: Some(v1::SkillDef {
                description: "x".into(),
                files: vec![v1::SkillFile {
                    path: "SKILL.md".into(),
                    content: b"---\nname: review\n---\n".to_vec(),
                }],
            }),
        };
        s.take(word("review", Some(item), 1, ShareScope::default()));
        let blocker = s.skills_dir("agent-1");
        std::fs::create_dir_all(blocker.parent().unwrap()).unwrap();
        // A file where the agent's folder's parent must be a folder.
        let parent = blocker.parent().unwrap().to_path_buf();
        std::fs::remove_dir_all(&parent).unwrap();
        std::fs::write(&parent, b"in the way").unwrap();
        let got = s.skills_for(
            "agent-1",
            "p",
            "claude-code",
            agora_adapters::manifest::SkillsLayout::ClaudePlugin,
            true,
        );
        assert!(got.is_empty());
        assert!(s.given("agent-1").is_empty());
        let said = s.take_events();
        assert!(
            matches!(&said[..], [Body::ShareItemRefused(r)] if r.reason == "skill_not_written"),
            "{said:?}"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// ADR-0122 step 5: only a `SKILL.md` whose header holds its name and description (comments, blank and continuation lines aside)
    /// is read as asking for nothing more.
    #[test]
    fn a_skill_header_names_only_the_skill_and_when_to_use_it() {
        let skill = |text: &str| v1::SkillDef {
            description: String::new(),
            files: vec![v1::SkillFile {
                path: "SKILL.md".into(),
                content: text.as_bytes().to_vec(),
            }],
        };
        for ok in [
            "---\nname: r\ndescription: x\n---\nbody",
            "---\nname: r\ndescription:\n---\nbody",
            "---\r\nname: r\r\ndescription: >\r\n  folded\r\n# note\r\n\r\n---\r\n",
            "---\nname: r\n  # indented note\u{a0}too\ndescription: x\n---\n",
        ] {
            assert!(skill_header_ok(&skill(ok)), "{ok:?}");
        }
        for bad in [
            "no header",
            "\n---\nname: r\n---\n",
            "---\nname: r\nallowed-tools: Bash\n---\n",
            "---\nname: r\nhooks:\n  x: y\n---\n",
            "---\n{allowed-tools: Bash}\n---\n",
            "---\n? allowed-tools\n---\n",
            "---\nname: r\n",
            "---\nnamex: r\n---\n",
            // t-5148: a colon without a following space is not a YAML mapping key.
            "---\nname: r\ndescription:b\n---\n",
            "---\nname:b\ndescription: x\n---\n",
            "---\nname: r\ndescription:\tx\n---\n",
            "---\n allowed-tools: Bash\n name: x\n description: y\n---\n",
            "---\n# note\n  allowed-tools: Bash\nname: x\n---\n",
            "---\n---\n",
            // t-5148 F2500: YAML takes only a space or a tab as blank, so a line led by another space is a key, not a comment.
            "---\nname: r\ndescription: x\n\u{a0}#x: y\n---\n",
            "---\nname: r\ndescription: x\n\u{2003}#allowed-tools: Bash\n---\n",
            "---\nname: r\n\u{3000}\ndescription: x\n---\n",
        ] {
            assert!(!skill_header_ok(&skill(bad)), "{bad:?}");
        }
        let mut lower = skill("---\nname: r\n---\n");
        lower.files[0].path = "skill.md".into();
        assert!(!skill_header_ok(&lower), "the file is SKILL.md exactly");
    }

    /// ADR-0133 decision 4: a server at a URL whose headers name a secret is given through the bridge only to an origin this machine
    /// lists, with a secret it lets go and holds, and where the bridge can run; the file names the bridge, never the secret, and the
    /// launch answers with the URL and the filled headers, judged again with today's list.
    #[test]
    fn a_url_server_with_a_secret_header_goes_through_the_bridge_only_to_a_listed_origin() {
        assert_eq!(
            https_origin("https://MCP.Example.com/mcp?x=1").as_deref(),
            Some("https://mcp.example.com")
        );
        assert_eq!(
            https_origin("https://mcp.example.com:443/").as_deref(),
            Some("https://mcp.example.com")
        );
        assert_eq!(
            https_origin("https://mcp.example.com:8443").as_deref(),
            Some("https://mcp.example.com:8443")
        );
        assert_eq!(
            https_origin("https://[::1]:9/").as_deref(),
            Some("https://[::1]:9")
        );
        for bad in [
            "http://mcp.example.com",
            "https://u@mcp.example.com",
            "https://",
            "https://x:0",
            "https://x:99999",
            "mcp.example.com",
        ] {
            assert_eq!(https_origin(bad), None, "{bad}");
        }
        let d = temp("bridge");
        let with_docs = |urls: &[&str]| {
            let s = open(
                &d,
                SharePolicy {
                    secrets: ["DOCS".to_string()].into(),
                    secret_urls: urls.iter().map(|x| x.to_string()).collect(),
                    ..SharePolicy::default()
                },
            );
            let mut docs = item("docs", "", "https://mcp.example.com/mcp");
            docs.mcp.as_mut().unwrap().headers = vec![v1::ShareValue {
                name: "Authorization".into(),
                value: "Bearer {secret:DOCS}".into(),
            }];
            s.take(word("docs", Some(docs), 1, ShareScope::default()));
            s.set_secrets(Box::new(|n| (n == "DOCS").then(|| "t0k".to_string())));
            s
        };
        let sock = Path::new("/run/m/agent-1.sock");
        // Another origin listed: refused.
        let s = with_docs(&["https://other.example.com"]);
        assert!(s.servers_for("agent-1", "p", "k", sock).is_empty());
        assert!(
            matches!(&s.take_events()[..], [Body::ShareItemRefused(r)] if r.reason == "secret_url_not_allowed")
        );
        // Its origin listed: the bridge, its single-use id, and nothing of the URL's headers in the file.
        let s = with_docs(&["https://mcp.example.com"]);
        let got = s.servers_for("agent-1", "p", "k", sock);
        assert_eq!(got.len(), 1);
        assert_eq!(
            &got[0].args[..4],
            ["mcp-bridge", "--socket", "/run/m/agent-1.sock", "docs"]
        );
        assert!(got[0].url.is_empty() && got[0].headers.is_empty() && got[0].env.is_empty());
        assert!(!format!("{:?}", got[0]).contains("t0k"));
        let id = got[0].args[4].clone();
        let plan = s.launch("agent-1", "docs", &id).unwrap();
        assert_eq!(plan.url, "https://mcp.example.com/mcp");
        assert_eq!(
            plan.headers,
            [("Authorization".to_string(), "Bearer t0k".to_string())]
        );
        assert!(plan.command.is_empty());
        // Where agents are kept off the network the bridge cannot run: refused at the launch and at the next start. A line for another
        // project changes nothing; the agent's own kind kept off the network (ADR-0047 decision 1) does.
        s.instance_ended("agent-1", "docs", &id, plan.instance, true);
        let mut levels = crate::sandbox::Sandboxes::default();
        levels.set_project("q", crate::sandbox::Level::WorktreeOffline);
        s.set_sandboxes(levels.clone());
        assert!(!s.offline("p", "k"));
        levels.set_kind("k", crate::sandbox::Level::WorktreeOffline);
        s.set_sandboxes(levels);
        assert_eq!(s.launch("agent-1", "docs", &id), Err("bridge_unavailable"));
        assert!(s
            .servers_for("agent-2", "p", "k", Path::new("/run/m/agent-2.sock"))
            .is_empty());
        assert!(s
            .take_events()
            .iter()
            .any(|b| matches!(b, Body::ShareItemRefused(r) if r.reason == "bridge_unavailable")));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// ADR-0122 Amendment A: a program that names a secret is given through the launcher only where this machine lets that secret
    /// go and holds it; the agent's file names the launcher and a single-use id, never the secret; the launch fills it, once.
    #[test]
    fn a_server_naming_a_secret_goes_through_the_launcher_and_only_where_the_machine_allows_it() {
        let d = temp("launcher");
        let with_db = |allowed: &[&str]| {
            let s = open(
                &d,
                SharePolicy {
                    secrets: allowed.iter().map(|x| x.to_string()).collect(),
                    ..SharePolicy::default()
                },
            );
            let mut db = item("db", "npx", "");
            db.mcp.as_mut().unwrap().args = vec!["-y".into(), "db-mcp".into()];
            db.mcp.as_mut().unwrap().env = vec![v1::ShareValue {
                name: "DB_URL".into(),
                value: "{secret:DB}?ssl=1".into(),
            }];
            s.take(word("db", Some(db), 1, ShareScope::default()));
            s
        };
        let sock = Path::new("/run/m/agent-1.sock");
        // Not listed in `share.secrets`: refused, whatever the owner signed.
        let s = with_db(&[]);
        s.set_secrets(Box::new(|n| {
            (n == "DB").then(|| "postgres://x".to_string())
        }));
        assert!(s.servers_for("agent-1", "p", "k", sock).is_empty());
        assert!(
            matches!(&s.take_events()[..], [Body::ShareItemRefused(r)] if r.reason == "secret_not_allowed")
        );
        // Listed but not held: refused, naming the secret.
        let s = with_db(&["DB"]);
        s.set_secrets(Box::new(|_| None));
        assert!(s.servers_for("agent-1", "p", "k", sock).is_empty());
        assert!(
            matches!(&s.take_events()[..], [Body::ShareItemRefused(r)] if r.code == "share.secret_missing" && r.reason == "DB")
        );
        // Listed and held: the launcher, a single-use id, no environment in the file.
        let s = with_db(&["DB"]);
        s.set_secrets(Box::new(|n| {
            (n == "DB").then(|| "postgres://x".to_string())
        }));
        let got = s.servers_for("agent-1", "p", "k", sock);
        assert_eq!(got.len(), 1);
        let server = &got[0];
        assert!(server.env.is_empty() && server.url.is_empty());
        assert_eq!(
            &server.args[..4],
            ["mcp-launch", "--socket", "/run/m/agent-1.sock", "db"]
        );
        let id = server.args[4].clone();
        assert_eq!(id.len(), 64);
        assert!(
            !format!("{server:?}").contains("postgres"),
            "the secret is in no part of the file"
        );
        // Through the mesh's door, as the launcher asks: each ask is a line of the node's record (ADR-0122 Amendment A point 6).
        use crate::mesh_server::SharedLaunch;
        assert_eq!(
            SharedLaunch::launch(&s, &agora_core::AgentId::new("agent-2"), "db", &id).err(),
            Some("unknown_launch"),
            "another agent's ask spends nothing it may use"
        );
        let got = s.servers_for("agent-1", "p", "k", sock);
        let id = got[0].args[4].clone();
        let plan =
            SharedLaunch::launch(&s, &agora_core::AgentId::new("agent-1"), "db", &id).unwrap();
        let record = std::fs::read_to_string(d.join("shared-items").join(LAUNCH_LOG)).unwrap();
        let lines: Vec<&str> = record
            .lines()
            .map(|l| l.split_once(' ').unwrap().1)
            .collect();
        assert_eq!(
            lines,
            [
                "share.launch item=db agent=agent-2 outcome=unknown_launch",
                "share.launch item=db agent=agent-1 outcome=ok"
            ]
        );
        assert!(
            !record.contains(&id) && !record.contains("postgres"),
            "{record}"
        );
        assert_eq!(
            (plan.command.as_str(), plan.args.as_slice()),
            ("npx", &["-y".to_string(), "db-mcp".to_string()][..])
        );
        assert_eq!(
            plan.env,
            [("DB_URL".to_string(), "postgres://x?ssl=1".to_string())]
        );
        assert_eq!(
            s.launch("agent-1", "db", &id),
            Err("instance_live"),
            "one instance at a time (ADR-0133)"
        );
        s.instance_ended("agent-1", "db", &id, plan.instance, true);
        // Only the newest launch's id for an item is live.
        let first = s.servers_for("agent-1", "p", "k", sock)[0].args[4].clone();
        let second = s.servers_for("agent-1", "p", "k", sock)[0].args[4].clone();
        assert_eq!(
            s.launch("agent-1", "db", &first),
            Err("unknown_launch"),
            "replaced by the next launch"
        );
        assert!(s.launch("agent-1", "db", &second).is_ok());
        // A new version of the item since the agent's launch: its id gets nothing.
        let id = s.servers_for("agent-1", "p", "k", sock)[0].args[4].clone();
        let mut db2 = item("db", "npx", "");
        db2.mcp.as_mut().unwrap().env = vec![v1::ShareValue {
            name: "DB_URL".into(),
            value: "{secret:DB}".into(),
        }];
        s.take(word("db", Some(db2), 2, ShareScope::default()));
        assert_eq!(
            s.launch("agent-1", "db", &id),
            Err("unknown_item"),
            "another version"
        );
        // A scope narrowed since the agent's launch so it no longer covers it: nothing.
        let id = s.servers_for("agent-1", "p", "k", sock)[0].args[4].clone();
        let mut db3 = item("db", "npx", "");
        db3.mcp.as_mut().unwrap().env = vec![v1::ShareValue {
            name: "DB_URL".into(),
            value: "{secret:DB}".into(),
        }];
        s.take(word(
            "db",
            Some(db3),
            3,
            ShareScope {
                project_id: "other".into(),
                kinds: Vec::new(),
            },
        ));
        assert_eq!(
            s.launch("agent-1", "db", &id),
            Err("unknown_item"),
            "no longer in its scope"
        );
        // An agent that ended has no launches left (a fresh folder: the one above remembers the newer words).
        let d2 = temp("launcher-end");
        let s = open(
            &d2,
            SharePolicy {
                secrets: ["DB".to_string()].into_iter().collect(),
                ..SharePolicy::default()
            },
        );
        let mut db = item("db", "npx", "");
        db.mcp.as_mut().unwrap().env = vec![v1::ShareValue {
            name: "DB_URL".into(),
            value: "{secret:DB}".into(),
        }];
        s.take(word("db", Some(db), 1, ShareScope::default()));
        s.set_secrets(Box::new(|n| {
            (n == "DB").then(|| "postgres://x".to_string())
        }));
        let got = s.servers_for("agent-1", "p", "k", sock);
        let id = got[0].args[4].clone();
        s.agent_ended("agent-1");
        assert_eq!(s.launch("agent-1", "db", &id), Err("unknown_launch"));
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&d2);
    }

    /// t-14062: a server whose program replaced itself in place (an `env node` script, a shell's `exec`) is still that server: no second one
    /// beside it, not after its launcher went, nor after the node's restart.
    #[cfg(unix)]
    #[test]
    fn a_shared_server_that_changed_its_program_is_still_running() {
        use std::io::Write as _;
        let d = temp("server-exec");
        let opened = || {
            let s = open(
                &d,
                SharePolicy {
                    secrets: ["DB".to_string()].into_iter().collect(),
                    ..SharePolicy::default()
                },
            );
            let mut db = item("db", "npx", "");
            db.mcp.as_mut().unwrap().env = vec![v1::ShareValue {
                name: "DB_URL".into(),
                value: "{secret:DB}".into(),
            }];
            s.take(word("db", Some(db), 1, ShareScope::default()));
            s.set_secrets(Box::new(|n| {
                (n == "DB").then(|| "postgres://x".to_string())
            }));
            s
        };
        let s = opened();
        let sock = Path::new("/run/m/agent-1.sock");
        let id = s.servers_for("agent-1", "p", "k", sock)[0].args[4].clone();
        s.bind_run("agent-1", [1; 16]);
        let g = s.launch("agent-1", "db", &id).unwrap().instance;
        let mut server = std::process::Command::new("/bin/sh")
            .args(["-c", "read go; exec sleep 60"])
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let name = || {
            agora_platform::process_identity(server.id())
                .map(|p| p.name)
                .unwrap()
        };
        let before = name();
        s.instance_started("agent-1", "db", &id, g, server.id());
        server.stdin.as_ref().unwrap().write_all(b"\n").unwrap();
        let until = Instant::now() + Duration::from_secs(20);
        while name() == before && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
        let changed = name() != before;
        let running = s.launch("agent-1", "db", &id).map(|_| ());
        s.instance_dropped("agent-1", "db", &id, g);
        let launcher_gone = s.launch("agent-1", "db", &id).map(|_| ());
        // The node starts again and takes the binding back for the same run.
        drop(s);
        let s = opened();
        s.recover(&[("agent-1".into(), [1; 16], "p".into(), "k".into())]);
        let hash = s.st().used["db"].item_hash.clone();
        s.listed(vec![ShareItemInfo {
            name: "db".into(),
            item_hash: hash,
            ..Default::default()
        }]);
        let node_again = s.launch("agent-1", "db", &id).map(|_| ());
        let _ = server.kill();
        server.wait().unwrap();
        assert!(changed, "it became another program");
        assert_eq!(running, Err("instance_live"));
        assert_eq!(launcher_gone, Err("instance_live"));
        assert_eq!(node_again, Err("instance_live"));
        assert!(s.launch("agent-1", "db", &id).is_ok(), "free once it ended");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// ADR-0133: a binding lasts the agent's run: one instance at a time, a new one after a clean end, a pause after a bad end, at most
    /// six starts a minute; a launcher gone while its server (a process this node can tell) still runs keeps the binding taken; a
    /// removed item or an ended agent tells the launcher to close.
    #[test]
    fn a_shared_server_restarts_within_its_agents_run_within_bounds() {
        let d = temp("server-restart");
        let s = open(
            &d,
            SharePolicy {
                secrets: ["DB".to_string()].into_iter().collect(),
                ..SharePolicy::default()
            },
        );
        let mut db = item("db", "npx", "");
        db.mcp.as_mut().unwrap().env = vec![v1::ShareValue {
            name: "DB_URL".into(),
            value: "{secret:DB}".into(),
        }];
        s.take(word("db", Some(db), 1, ShareScope::default()));
        s.set_secrets(Box::new(|n| {
            (n == "DB").then(|| "postgres://x".to_string())
        }));
        let sock = Path::new("/run/m/agent-1.sock");
        let id = s.servers_for("agent-1", "p", "k", sock)[0].args[4].clone();
        // Clean ends: a new instance each time, up to the budget.
        for _ in 0..STARTS_PER_MINUTE {
            let g = s.launch("agent-1", "db", &id).unwrap().instance;
            assert_eq!(s.launch("agent-1", "db", &id), Err("instance_live"));
            s.instance_ended("agent-1", "db", &id, g, true);
        }
        assert_eq!(s.launch("agent-1", "db", &id), Err("start_budget"));
        // A bad end, or a launcher gone with no server known, makes the next start wait.
        let id = s.servers_for("agent-1", "p", "k", sock)[0].args[4].clone();
        let g = s.launch("agent-1", "db", &id).unwrap().instance;
        s.instance_ended("agent-1", "db", &id, g, false);
        assert_eq!(s.launch("agent-1", "db", &id), Err("too_soon"));
        let id = s.servers_for("agent-1", "p", "k", sock)[0].args[4].clone();
        let g = s.launch("agent-1", "db", &id).unwrap().instance;
        s.instance_dropped("agent-1", "db", &id, g);
        assert_eq!(s.launch("agent-1", "db", &id), Err("too_soon"));
        // A stale grant's notices change nothing about a newer one (review of 905cd3fe), where this platform can tell a process again
        // (not on Windows, where a server's liveness is its launcher's).
        if agora_platform::process_identity(std::process::id()).is_ok() {
            // A stale grant's notices change nothing about a newer one (review of 905cd3fe): a holder of grant 1 whose "server" died is
            // replaced by grant 2, and grant 1's end does not free grant 2.
            let id = s.servers_for("agent-1", "p", "k", sock)[0].args[4].clone();
            let old = s.launch("agent-1", "db", &id).unwrap().instance;
            let mut short = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "shared_items::tests::waits_for_its_input",
                    "--ignored",
                    "--nocapture",
                ])
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap();
            s.instance_started("agent-1", "db", &id, old, short.id());
            drop(short.stdin.take());
            short.wait().unwrap();
            let new = s.launch("agent-1", "db", &id).unwrap().instance;
            assert_ne!(old, new);
            s.instance_ended("agent-1", "db", &id, old, true);
            s.instance_dropped("agent-1", "db", &id, old);
            assert_eq!(
                s.launch("agent-1", "db", &id),
                Err("instance_live"),
                "grant 2 still holds it"
            );
            s.instance_ended("agent-1", "db", &id, new, true);
        }
        // A launcher gone while its server still runs (this test's own process stands for it): still taken.
        let id = s.servers_for("agent-1", "p", "k", sock)[0].args[4].clone();
        let g = s.launch("agent-1", "db", &id).unwrap().instance;
        s.instance_started("agent-1", "db", &id, g, std::process::id());
        s.instance_dropped("agent-1", "db", &id, g);
        if agora_platform::process_identity(std::process::id()).is_ok() {
            assert_eq!(s.launch("agent-1", "db", &id), Err("instance_live"));
        }
        // Another agent's notices change nothing; removal and the agent's end tell the launcher to close.
        s.instance_ended("agent-2", "db", &id, g, true);
        assert!(!s.instance_revoked("agent-1", "db", &id));
        assert!(s.instance_revoked("agent-2", "db", &id));
        s.take(word("db", None, 2, ShareScope::default()));
        assert!(s.instance_revoked("agent-1", "db", &id), "removed");
        s.agent_ended("agent-1");
        assert!(s.instance_revoked("agent-1", "db", &id), "the agent ended");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// ADR-0133 decision 2: after a node restart a binding comes back only for the same run (a held process's run is its process),
    /// its granted server reconciled by its process; a grant whose server was never known, another run and an ended agent get none.
    /// The binding waits for the hub's list before it grants (decision 3); an item removed while the node was down is refused. The
    /// file never holds a secret value.
    #[test]
    fn a_binding_comes_back_after_a_node_restart_only_for_the_same_run() {
        let d = temp("recover");
        let policy = SharePolicy {
            secrets: ["DB".to_string()].into_iter().collect(),
            ..SharePolicy::default()
        };
        let setup = |s: &SharedItems| {
            let mut db = item("db", "npx", "");
            db.mcp.as_mut().unwrap().env = vec![v1::ShareValue {
                name: "DB_URL".into(),
                value: "{secret:DB}".into(),
            }];
            s.take(word("db", Some(db), 1, ShareScope::default()));
            s.set_secrets(Box::new(|n| {
                (n == "DB").then(|| "postgres://hidden".to_string())
            }));
        };
        let knows_processes = agora_platform::process_identity(std::process::id()).is_ok();
        let sock = Path::new("/run/m/agent.sock");
        let s = open(&d, policy.clone());
        setup(&s);
        let ids: Vec<String> = (1..=4)
            .map(|n| {
                let agent = format!("agent-{n}");
                let id = s.servers_for(&agent, "p", "k", sock)[0].args[4].clone();
                s.bind_run(&agent, [n; 16]);
                id
            })
            .collect();
        // agent-1's server runs (a helper process that runs until its input closes stands for it); agent-3's was granted and its
        // process never said.
        let g = s.launch("agent-1", "db", &ids[0]).unwrap().instance;
        let mut server = knows_processes.then(|| {
            std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "shared_items::tests::waits_for_its_input",
                    "--ignored",
                    "--nocapture",
                ])
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap()
        });
        match &server {
            Some(p) => s.instance_started("agent-1", "db", &ids[0], g, p.id()),
            None => s.instance_ended("agent-1", "db", &ids[0], g, true),
        }
        let g3 = s.launch("agent-3", "db", &ids[2]).unwrap().instance;
        s.agent_ended("agent-4");
        // The node stops: each launcher's connection ends, and every instance it held is said dropped (as `LaunchesHeld` does).
        if server.is_some() {
            s.instance_dropped("agent-1", "db", &ids[0], g);
        }
        s.instance_dropped("agent-3", "db", &ids[2], g3);
        let file = std::fs::read_to_string(d.join(DIR).join(LAUNCHES_FILE)).unwrap();
        assert!(!file.contains("postgres://hidden"), "{file}");
        assert!(
            !file.contains("agent-4"),
            "an ended agent's bindings go: {file}"
        );
        drop(s);

        // The node starts again: agent-1 and agent-3 are taken up as the same runs, agent-2 as another.
        let s = open(&d, policy.clone());
        setup(&s);
        let running = |two: u8| {
            vec![
                (
                    "agent-1".to_string(),
                    [1; 16],
                    "p".to_string(),
                    "k".to_string(),
                ),
                (
                    "agent-2".to_string(),
                    [two; 16],
                    "p".to_string(),
                    "k".to_string(),
                ),
                (
                    "agent-3".to_string(),
                    [3; 16],
                    "p".to_string(),
                    "k".to_string(),
                ),
            ]
        };
        s.recover(&running(9));
        assert_eq!(
            s.launch("agent-2", "db", &ids[1]),
            Err("unknown_launch"),
            "another run"
        );
        assert_eq!(
            s.launch("agent-3", "db", &ids[2]),
            Err("unknown_launch"),
            "a grant whose server was never known cannot be reconciled"
        );
        assert_eq!(s.launch("agent-1", "db", &ids[0]), Err("verifying"));
        let hash = s.st().used["db"].item_hash.clone();
        s.listed(vec![ShareItemInfo {
            name: "db".into(),
            item_hash: hash,
            ..Default::default()
        }]);
        if let Some(mut p) = server.take() {
            assert_eq!(
                s.launch("agent-1", "db", &ids[0]),
                Err("instance_live"),
                "its server still runs"
            );
            // The server ends (nobody tells the node): the binding is free again.
            drop(p.stdin.take());
            p.wait().unwrap();
        }
        let plan = s.launch("agent-1", "db", &ids[0]).unwrap();
        assert_eq!(
            plan.env,
            [("DB_URL".to_string(), "postgres://hidden".to_string())]
        );
        s.instance_ended("agent-1", "db", &ids[0], plan.instance, true);
        let file = std::fs::read_to_string(d.join(DIR).join(LAUNCHES_FILE)).unwrap();
        assert!(
            file.contains("agent-1") && !file.contains("agent-2") && !file.contains("agent-3"),
            "{file}"
        );
        assert!(!file.contains("postgres://hidden"), "{file}");
        drop(s);

        // Again, and the item was removed at the hub while the node was down: the list says so, and the binding grants nothing.
        let s = open(&d, policy);
        setup(&s);
        s.recover(&running(2));
        s.listed(Vec::new());
        assert_eq!(s.launch("agent-1", "db", &ids[0]), Err("unknown_item"));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The maintainer's decision of 2026-11-29: once the hub lists a newer version of an item, the version in use is neither given to a
    /// new launch nor granted to a binding, and a running server of it is told to close, also before the newer one is fetched (or when
    /// it is refused). An older version listed changes nothing.
    #[test]
    fn a_scope_change_with_unchanged_content_replaces_the_previous_revision() {
        let d = temp("scope-only");
        let s = open(&d, SharePolicy::default());
        let server = item("same", "npx", "");
        let hash = item_hash(&server);
        s.take(word(
            "same",
            Some(server.clone()),
            10,
            ShareScope::default(),
        ));
        assert_eq!(s.for_launch("other", "k").len(), 1);
        s.listed(vec![ShareItemInfo {
            name: "same".into(),
            item_hash: hash.clone(),
            issued_ms: 20,
            ..Default::default()
        }]);
        assert!(s.for_launch("other", "k").is_empty());
        assert_eq!(s.st().asking.get(&("same".into(), hash)), Some(&20));
        s.take(word(
            "same",
            Some(server),
            20,
            ShareScope {
                project_id: "only".into(),
                kinds: vec![],
            },
        ));
        assert!(s.for_launch("other", "k").is_empty());
        assert_eq!(s.for_launch("only", "k").len(), 1);
    }

    #[test]
    fn a_version_the_hub_replaced_is_no_longer_given_or_granted() {
        let d = temp("replaced");
        let s = open(
            &d,
            SharePolicy {
                secrets: ["DB".to_string()].into_iter().collect(),
                ..SharePolicy::default()
            },
        );
        let mut db = item("db", "npx", "");
        db.mcp.as_mut().unwrap().env = vec![v1::ShareValue {
            name: "DB_URL".into(),
            value: "{secret:DB}".into(),
        }];
        s.take(word("db", Some(db), 10, ShareScope::default()));
        s.set_secrets(Box::new(|n| (n == "DB").then(|| "x".to_string())));
        let sock = Path::new("/run/m/agent-1.sock");
        let id = s.servers_for("agent-1", "p", "k", sock)[0].args[4].clone();
        let listed = |hash: &str, issued_ms: u64| ShareItemInfo {
            name: "db".into(),
            item_hash: hash.into(),
            issued_ms,
            ..Default::default()
        };
        let hash = s.st().used["db"].item_hash.clone();
        // An older version listed (a hub that went back) changes nothing.
        s.listed(vec![listed("older", 5)]);
        assert_eq!(s.for_launch("p", "k").len(), 1);
        let g = s.launch("agent-1", "db", &id).unwrap().instance;
        assert!(!s.instance_revoked("agent-1", "db", &id));
        s.instance_ended("agent-1", "db", &id, g, true);
        // A newer one: the version in use goes out of every new launch and grant, and a running server of it is told to close.
        s.st().asking.clear();
        s.listed(vec![listed("newer", 20)]);
        assert!(s.for_launch("p", "k").is_empty());
        assert_eq!(s.launch("agent-1", "db", &id), Err("unknown_item"));
        assert!(s.instance_revoked("agent-1", "db", &id));
        // The same version listed again is the one in use.
        s.st().asking.clear();
        s.listed(vec![listed(&hash, 10)]);
        assert_eq!(s.for_launch("p", "k").len(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// ADR-0122: before a restart with its first launch's arguments, the items removed or replaced since the launch leave the agent's
    /// servers' file, its plugin folder and what it was given; the rest stay, nothing new is added, and the file and folder the
    /// arguments name stay even when emptied.
    #[test]
    fn a_restart_loses_the_items_revoked_since_its_launch_and_gains_none() {
        let d = temp("restart-prune");
        let s = open(&d, SharePolicy::default());
        let layout = agora_adapters::manifest::SkillsLayout::ClaudePlugin;
        let skill = |name: &str| ShareItem {
            name: name.into(),
            kind: ShareItemKind::Skill as i32,
            mcp: None,
            system_prompt: None,
            skill: Some(v1::SkillDef {
                description: "rules".into(),
                files: vec![v1::SkillFile {
                    path: "SKILL.md".into(),
                    content: format!("---\nname: {name}\ndescription: rules\n---\n").into_bytes(),
                }],
            }),
        };
        for (name, it) in [
            ("db", item("db", "npx", "")),
            ("docs", item("docs", "uvx", "")),
            ("review", skill("review")),
            ("style", skill("style")),
        ] {
            s.take(word(name, Some(it), 1, ShareScope::default()));
        }
        let servers = s.servers_for("agent-1", "p", "claude-code", Path::new("/run/m/a.sock"));
        std::fs::create_dir_all(s.agent_file("agent-1").parent().unwrap()).unwrap();
        std::fs::write(
            s.agent_file("agent-1"),
            agora_adapters::inject::shared_json(&servers),
        )
        .unwrap();
        assert_eq!(
            s.skills_for("agent-1", "p", "claude-code", layout, true)
                .len(),
            2
        );
        let names = |s: &SharedItems| {
            let mut n: Vec<String> = s.given("agent-1").into_iter().map(|i| i.name).collect();
            n.sort();
            n
        };
        assert_eq!(names(&s), ["db", "docs", "review", "style"]);

        // Nothing changed: nothing is touched.
        s.prune_for_restart("agent-1", "p", "claude-code", PLUGIN);
        assert_eq!(names(&s), ["db", "docs", "review", "style"]);

        // `db` and `review` removed, and a new item published: the restart loses the two and does not gain the new one.
        s.take(word("db", None, 2, ShareScope::default()));
        s.take(word("review", None, 2, ShareScope::default()));
        s.take(word(
            "new",
            Some(item("new", "npx", "")),
            2,
            ShareScope::default(),
        ));
        s.prune_for_restart("agent-1", "p", "claude-code", PLUGIN);
        assert_eq!(names(&s), ["docs", "style"]);
        let file: Value =
            serde_json::from_str(&std::fs::read_to_string(s.agent_file("agent-1")).unwrap())
                .unwrap();
        let mut left: Vec<&String> = file["mcpServers"].as_object().unwrap().keys().collect();
        left.sort();
        assert_eq!(left, ["docs"]);
        let plugin = s.skills_dir("agent-1");
        assert!(!plugin.join("skills/review").exists());
        assert!(plugin.join("skills/style/SKILL.md").is_file());

        // A skill that cannot be removed as a folder (a file in its place) takes the whole folder, and what it was given loses
        // every skill but keeps its servers.
        s.take(word("lint", Some(skill("lint")), 2, ShareScope::default()));
        s.take(word("tidy", Some(skill("tidy")), 2, ShareScope::default()));
        s.restore_given("agent-2", Vec::new());
        assert_eq!(
            s.skills_for("agent-2", "p", "claude-code", layout, true)
                .len(),
            3
        );
        let p2 = s.skills_dir("agent-2");
        std::fs::remove_dir_all(p2.join("skills/lint")).unwrap();
        std::fs::write(p2.join("skills/lint"), "x").unwrap();
        s.given
            .lock()
            .unwrap()
            .get_mut("agent-2")
            .unwrap()
            .push(v1::SharedItemRef {
                name: "docs".into(),
                item_hash: s.st().used["docs"].item_hash.clone(),
                not_given_code: String::new(),
            });
        s.take(word("lint", None, 3, ShareScope::default()));
        s.prune_for_restart("agent-2", "p", "claude-code", PLUGIN);
        // M8.4: the folder is written again whole, so the file in `lint`'s place goes with it and the skills still given stay.
        assert!(!p2.join("skills/lint").exists());
        assert!(p2.join("skills/style/SKILL.md").is_file());
        assert!(p2.join("skills/tidy/SKILL.md").is_file());
        let mut left: Vec<String> = s.given("agent-2").into_iter().map(|i| i.name).collect();
        left.sort();
        assert_eq!(left, ["docs", "style", "tidy"]);
        s.take(word("tidy", None, 3, ShareScope::default()));

        // Everything left is removed: the file and the plugin folder the arguments name stay, empty.
        s.take(word("docs", None, 3, ShareScope::default()));
        s.take(word("style", None, 3, ShareScope::default()));
        s.prune_for_restart("agent-1", "p", "claude-code", PLUGIN);
        assert!(names(&s).is_empty());
        let file: Value =
            serde_json::from_str(&std::fs::read_to_string(s.agent_file("agent-1")).unwrap())
                .unwrap();
        assert!(file["mcpServers"].as_object().unwrap().is_empty());
        assert!(plugin.join(".claude-plugin/plugin.json").is_file());
        assert!(!plugin.join("skills/style").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// ADR-0122 Amendment C: in the one file of a kind that takes one MCP file, the node's own mesh server is no shared item. A
    /// restart's pruning, with or without the list of what the run was given, and the take-up's check of launcher entries keep it, so
    /// the restarted agent stays on the mesh; the revoked shared server goes.
    #[test]
    fn the_mesh_server_in_the_one_file_survives_every_restart_prune() {
        let d = temp("one-file-prune");
        let s = open(&d, SharePolicy::default());
        for name in ["db", "docs"] {
            s.take(word(
                name,
                Some(item(name, "npx", "")),
                1,
                ShareScope::default(),
            ));
        }
        // The mesh server's entry names the node's own program, as a launcher entry would, but runs `mesh stdio`.
        let ep = agora_adapters::inject::Endpoint {
            command: s.launcher.clone(),
            socket: PathBuf::from("/run/m/agent-1.sock"),
        };
        let keys = |s: &SharedItems| {
            let file: Value =
                serde_json::from_str(&std::fs::read_to_string(s.agent_file("agent-1")).unwrap())
                    .unwrap();
            let mut k: Vec<String> = file["mcpServers"]
                .as_object()
                .unwrap()
                .keys()
                .cloned()
                .collect();
            k.sort();
            k
        };
        let write = |s: &SharedItems| {
            let servers = s.servers_for("agent-1", "p", "wrongstack", &ep.socket);
            std::fs::create_dir_all(s.agent_file("agent-1").parent().unwrap()).unwrap();
            std::fs::write(
                s.agent_file("agent-1"),
                agora_adapters::inject::config_json(&ep, &servers),
            )
            .unwrap();
        };
        write(&s);
        assert_eq!(keys(&s), ["agora-mesh", "db", "docs"]);

        // Known list: `db` revoked.
        s.take(word("db", None, 2, ShareScope::default()));
        s.prune_for_restart("agent-1", "p", "wrongstack", None);
        assert_eq!(keys(&s), ["agora-mesh", "docs"]);

        // No list (taken up without its ledger entry): `docs` revoked too; only the mesh server is left, and the file stays.
        s.take(word("docs", None, 2, ShareScope::default()));
        s.forget_given("agent-1");
        s.prune_for_restart("agent-1", "p", "wrongstack", None);
        assert_eq!(keys(&s), ["agora-mesh"]);

        // The take-up's check of launcher entries does not take the mesh server for one.
        assert_eq!(s.kept_servers_file("agent-1"), s.agent_file("agent-1"));
        assert_eq!(keys(&s), ["agora-mesh"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A run taken up with no list of what it was given (its ledger entry gone): its restart still loses the servers and skills no
    /// item in scope has any more, by name, and gains none.
    #[test]
    fn a_restart_of_a_run_taken_up_without_its_list_loses_the_items_gone_since() {
        let d = temp("restart-unknown");
        let s = open(&d, SharePolicy::default());
        let layout = agora_adapters::manifest::SkillsLayout::ClaudePlugin;
        let skill = |name: &str| ShareItem {
            name: name.into(),
            kind: ShareItemKind::Skill as i32,
            mcp: None,
            system_prompt: None,
            skill: Some(v1::SkillDef {
                description: "rules".into(),
                files: vec![v1::SkillFile {
                    path: "SKILL.md".into(),
                    content: format!("---\nname: {name}\ndescription: rules\n---\n").into_bytes(),
                }],
            }),
        };
        for (name, it) in [
            ("db", item("db", "npx", "")),
            ("docs", item("docs", "uvx", "")),
            ("review", skill("review")),
            ("style", skill("style")),
        ] {
            s.take(word(name, Some(it), 1, ShareScope::default()));
        }
        let servers = s.servers_for("agent-1", "p", "claude-code", Path::new("/run/m/a.sock"));
        std::fs::create_dir_all(s.agent_file("agent-1").parent().unwrap()).unwrap();
        std::fs::write(
            s.agent_file("agent-1"),
            agora_adapters::inject::shared_json(&servers),
        )
        .unwrap();
        assert_eq!(
            s.skills_for("agent-1", "p", "claude-code", layout, true)
                .len(),
            2
        );
        // As after a node restart that took the run up with no ledger entry: nothing is known of its start.
        s.forget_given("agent-1");

        // Nothing changed: nothing is touched.
        s.prune_for_restart("agent-1", "p", "claude-code", PLUGIN);
        let plugin = s.skills_dir("agent-1");
        let servers_left = |s: &SharedItems| {
            let file: Value =
                serde_json::from_str(&std::fs::read_to_string(s.agent_file("agent-1")).unwrap())
                    .unwrap();
            let mut left: Vec<String> = file["mcpServers"]
                .as_object()
                .unwrap()
                .keys()
                .cloned()
                .collect();
            left.sort();
            left
        };
        assert_eq!(servers_left(&s), ["db", "docs"]);
        assert!(plugin.join("skills/review/SKILL.md").is_file());

        s.take(word("db", None, 2, ShareScope::default()));
        s.take(word("review", None, 2, ShareScope::default()));
        s.take(word(
            "new",
            Some(item("new", "npx", "")),
            2,
            ShareScope::default(),
        ));
        s.take(word(
            "fresh",
            Some(skill("fresh")),
            2,
            ShareScope::default(),
        ));
        s.prune_for_restart("agent-1", "p", "claude-code", PLUGIN);
        assert_eq!(servers_left(&s), ["docs"]);
        assert!(!plugin.join("skills/review").exists());
        assert!(plugin.join("skills/style/SKILL.md").is_file());
        assert!(
            !plugin.join("skills/fresh").exists(),
            "a restart is not a launch"
        );
        assert!(plugin.join(".claude-plugin/plugin.json").is_file());
        assert!(
            !s.given.lock().unwrap().contains_key("agent-1"),
            "still unknown, not known as nothing"
        );

        // A second restart still prunes; a file beside the skills (not one `write_skills` makes) goes (M8.4: the folder is written
        // again with nothing but the skills), and takes nothing with it.
        std::fs::write(plugin.join("skills/notes"), "x").unwrap();
        s.take(word("docs", None, 3, ShareScope::default()));
        s.prune_for_restart("agent-1", "p", "claude-code", PLUGIN);
        assert!(servers_left(&s).is_empty());
        assert!(plugin.join("skills/style/SKILL.md").is_file());
        assert!(!plugin.join("skills/notes").exists());

        // A skills folder that is a link is never walked: nothing where it leads is removed.
        #[cfg(unix)]
        {
            let elsewhere = d.join("elsewhere");
            std::fs::create_dir_all(elsewhere.join("gone-item")).unwrap();
            let p3 = s.skills_dir("agent-3");
            std::fs::create_dir_all(&p3).unwrap();
            std::os::unix::fs::symlink(&elsewhere, p3.join("skills")).unwrap();
            s.prune_for_restart("agent-3", "p", "claude-code", PLUGIN);
            assert!(elsewhere.join("gone-item").is_dir());
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A run taken up with no list of what it was given keeps no older version of an item until it is launched again (t-576's
    /// residual): a plain server or a skill whose name has a newer version in use is taken out of its restart, and so is a launcher
    /// entry whose version in use no longer names a secret; an item still at its version stays as it was.
    #[test]
    fn a_restart_of_a_run_taken_up_without_its_list_keeps_no_older_version() {
        let d = temp("restart-unknown-versions");
        let policy = SharePolicy {
            secrets: ["DB".to_string()].into_iter().collect(),
            ..SharePolicy::default()
        };
        let s = open(&d, policy);
        s.set_secrets(Box::new(|n| (n == "DB").then(|| "x".to_string())));
        let skill = |name: &str, rules: &str| ShareItem {
            name: name.into(),
            kind: ShareItemKind::Skill as i32,
            mcp: None,
            system_prompt: None,
            skill: Some(v1::SkillDef {
                description: "rules".into(),
                files: vec![v1::SkillFile {
                    path: "SKILL.md".into(),
                    content: format!("---\nname: {name}\ndescription: rules\n---\n{rules}\n")
                        .into_bytes(),
                }],
            }),
        };
        let env = |it: &mut ShareItem, value: &str| {
            it.mcp.as_mut().unwrap().env = vec![v1::ShareValue {
                name: "DB_URL".into(),
                value: value.into(),
            }];
        };
        let mut db = item("db", "npx", "");
        env(&mut db, "{secret:DB}");
        let mut keep = item("keep", "uvx", "");
        keep.mcp.as_mut().unwrap().args = vec!["keep-mcp".into()];
        for (name, it) in [
            ("db", db),
            ("docs", item("docs", "uvx", "")),
            ("keep", keep),
            ("web", item("web", "", "https://mcp.example/v1")),
            ("review", skill("review", "one")),
            ("style", skill("style", "one")),
        ] {
            s.take(word(name, Some(it), 1, ShareScope::default()));
        }
        let servers = s.servers_for("agent-1", "p", "claude-code", Path::new("/run/m/a.sock"));
        assert_eq!(servers.len(), 4);
        std::fs::create_dir_all(s.agent_file("agent-1").parent().unwrap()).unwrap();
        std::fs::write(
            s.agent_file("agent-1"),
            agora_adapters::inject::shared_json(&servers),
        )
        .unwrap();
        let layout = agora_adapters::manifest::SkillsLayout::ClaudePlugin;
        assert_eq!(
            s.skills_for("agent-1", "p", "claude-code", layout, true)
                .len(),
            2
        );
        s.forget_given("agent-1");
        let servers_left = |s: &SharedItems| {
            let file: Value =
                serde_json::from_str(&std::fs::read_to_string(s.agent_file("agent-1")).unwrap())
                    .unwrap();
            let mut left: Vec<String> = file["mcpServers"]
                .as_object()
                .unwrap()
                .keys()
                .cloned()
                .collect();
            left.sort();
            left
        };
        let plugin = s.skills_dir("agent-1");

        // Every item still at its version: the file and the folder stay as they were.
        let before = std::fs::read_to_string(s.agent_file("agent-1")).unwrap();
        s.prune_for_restart("agent-1", "p", "claude-code", PLUGIN);
        assert_eq!(
            std::fs::read_to_string(s.agent_file("agent-1")).unwrap(),
            before
        );
        assert!(plugin.join("skills/review/SKILL.md").is_file());

        // A newer version of each but `keep` and `style`: the plain servers' entries, the launcher entry of a server that now names
        // no secret, and the skill's files are no longer what a launch writes.
        let mut docs = item("docs", "uvx", "");
        docs.mcp.as_mut().unwrap().args = vec!["docs-mcp@2".into()];
        let mut web = item("web", "", "https://mcp.example/v1");
        web.mcp.as_mut().unwrap().headers = vec![v1::ShareValue {
            name: "X-Mode".into(),
            value: "ro".into(),
        }];
        let mut db = item("db", "npx", "");
        env(&mut db, "postgres://localhost/db");
        for (name, it) in [
            ("docs", docs),
            ("web", web),
            ("db", db),
            ("review", skill("review", "two")),
        ] {
            s.take(word(name, Some(it), 2, ShareScope::default()));
        }
        s.prune_for_restart("agent-1", "p", "claude-code", PLUGIN);
        assert_eq!(servers_left(&s), ["keep"]);
        assert!(!plugin.join("skills/review").exists());
        assert!(plugin.join("skills/style/SKILL.md").is_file());
        assert!(
            !s.given.lock().unwrap().contains_key("agent-1"),
            "still unknown, not known as nothing"
        );

        // A launcher entry stays while its version in use still names a secret, a newer one too (its launcher refuses that binding).
        let file = s.agent_file("agent-1");
        std::fs::write(&file, agora_adapters::inject::shared_json(&servers)).unwrap();
        let mut db = item("db", "npx", "");
        env(&mut db, "{secret:DB}?v=3");
        s.take(word("db", Some(db), 3, ShareScope::default()));
        s.prune_for_restart("agent-1", "p", "claude-code", PLUGIN);
        assert_eq!(servers_left(&s), ["db", "keep"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Review of the restart prune: an item published after the launch, earlier in name order than a full launch's last item, never
    /// pushes that item out of a restart (a launch takes at most `MAX_PER_AGENT`; a restart keeps every item still valid).
    #[test]
    fn a_restart_keeps_a_full_launchs_items_when_one_is_published_before_them() {
        let d = temp("restart-full");
        let s = open(&d, SharePolicy::default());
        let max = agora_protocol::share::MAX_PER_AGENT;
        for i in 0..max {
            let name = format!("b{i:02}");
            s.take(word(
                &name,
                Some(item(&name, "npx", "")),
                1,
                ShareScope::default(),
            ));
        }
        let servers = s.servers_for("agent-1", "p", "k", Path::new("/run/m/a.sock"));
        assert_eq!(servers.len(), max);
        s.take(word(
            "a-new",
            Some(item("a-new", "npx", "")),
            2,
            ShareScope::default(),
        ));
        s.prune_for_restart("agent-1", "p", "k", None);
        assert_eq!(s.given("agent-1").len(), max);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The kept servers' file for a restart after a take-up leaves out a launcher entry this node holds no binding for, keeps the
    /// others, and is removed when nothing is left (agora-ac's follow-up of 88840a0c).
    #[test]
    fn a_kept_servers_file_names_only_the_launches_this_node_holds() {
        let d = temp("kept-file");
        let policy = SharePolicy {
            secrets: ["DB".to_string()].into_iter().collect(),
            ..SharePolicy::default()
        };
        let setup = |s: &SharedItems| {
            let mut db = item("db", "npx", "");
            db.mcp.as_mut().unwrap().env = vec![v1::ShareValue {
                name: "DB_URL".into(),
                value: "{secret:DB}".into(),
            }];
            s.take(word("db", Some(db), 1, ShareScope::default()));
            s.take(word(
                "docs",
                Some(item("docs", "uvx", "")),
                1,
                ShareScope::default(),
            ));
            s.set_secrets(Box::new(|n| (n == "DB").then(|| "x".to_string())));
        };
        let s = open(&d, policy.clone());
        setup(&s);
        let servers = s.servers_for("agent-1", "p", "k", Path::new("/run/m/agent-1.sock"));
        assert_eq!(servers.len(), 2);
        s.bind_run("agent-1", [1; 16]);
        let file = s.agent_file("agent-1");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, agora_adapters::inject::shared_json(&servers)).unwrap();
        // Held: the file is handed over as it is.
        let before = std::fs::read_to_string(&file).unwrap();
        assert_eq!(s.kept_servers_file("agent-1"), file);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
        drop(s);
        // After a restart that took no binding back (another run): the launcher entry goes, the plain server stays.
        let s = open(&d, policy.clone());
        setup(&s);
        s.recover(&[("agent-1".into(), [9; 16], "p".into(), "k".into())]);
        assert_eq!(s.kept_servers_file("agent-1"), file);
        let kept: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert!(kept["mcpServers"].get("db").is_none(), "{kept}");
        assert_eq!(kept["mcpServers"]["docs"]["command"], "uvx", "{kept}");
        // A file with only such entries is removed.
        std::fs::write(&file, agora_adapters::inject::shared_json(&servers[..1])).unwrap();
        assert!(servers[0].args.first().is_some_and(|a| a == "mcp-launch"));
        s.kept_servers_file("agent-1");
        assert!(!file.exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Not a test: a process for the tests above that runs until its input closes.
    #[test]
    #[ignore = "a helper process, started by a_shared_server_restarts_within_its_agents_run_within_bounds"]
    fn waits_for_its_input() {
        let mut sink = String::new();
        while std::io::stdin().read_line(&mut sink).is_ok_and(|n| n > 0) {
            sink.clear();
        }
    }

    /// An item may not set what a loader or an interpreter reads first: an allowed program would then run anything.
    #[test]
    fn an_item_that_sets_a_loader_or_interpreter_variable_is_refused() {
        let on = SharePolicy::default();
        let trusted = |_: &str, _: &[u8], _: &[u8]| true;
        for name in [
            "npm_config_script_shell",
            "GCONV_PATH",
            "LD_PRELOAD",
            "ld_library_path",
            "DYLD_INSERT_LIBRARIES",
            "NODE_OPTIONS",
            "PYTHONPATH",
            "PATH",
            "Path",
            "BASH_ENV",
        ] {
            let mut it = item("db", "npx", "");
            it.mcp.as_mut().unwrap().env = vec![v1::ShareValue {
                name: name.into(),
                value: "x".into(),
            }];
            let w = word("db", Some(it), 1, ShareScope::default());
            assert_eq!(
                judge(&w, None, &on, trusted).unwrap_err().reason,
                "env_not_allowed",
                "{name}"
            );
        }
        let mut it = item("db", "npx", "");
        it.mcp.as_mut().unwrap().env = vec![v1::ShareValue {
            name: "DB_MODE".into(),
            value: "ro".into(),
        }];
        assert_eq!(
            judge(
                &word("db", Some(it), 1, ShareScope::default()),
                None,
                &on,
                trusted
            ),
            Ok(())
        );
    }

    /// The hub can only narrow: a name it stops listing is dropped here.
    #[test]
    fn a_name_the_hub_stops_listing_is_dropped() {
        let d = temp("narrow");
        let s = open(&d, SharePolicy::default());
        s.take(word(
            "db",
            Some(item("db", "npx", "")),
            20,
            ShareScope::default(),
        ));
        assert_eq!(s.for_launch("p", "codex").len(), 1);
        s.listed(Vec::new());
        assert!(s.for_launch("p", "codex").is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn f395_https_origin_rejects_ipv6_trailing_garbage() {
        assert_eq!(
            https_origin("https://[::1]/x"),
            Some("https://[::1]".into())
        );
        assert_eq!(
            https_origin("https://[::1]:8443/x"),
            Some("https://[::1]:8443".into())
        );
        assert_eq!(https_origin("https://[::1]evil/x"), None);
        assert_eq!(https_origin("https://example.com:+443/x"), None);
        assert_eq!(https_origin("https://[::1]:+8443/x"), None);
        assert_eq!(https_origin("https://fd7a::443/mcp"), None);
        assert_eq!(https_origin("https://fd7a::1/mcp"), None);
        assert_eq!(https_origin("https://[not-ipv6]/mcp"), None);
        assert_eq!(https_origin("https://example.com]/mcp"), None);
    }
}
