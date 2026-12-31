//! What an agent's process may touch (ADR-0047): the owner's `sandbox` setting turned into the paths handed to
//! `agora_platform::Sandbox`. Pure and testable; enforcement lives in `agora-platform`.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};

/// How strictly agents are confined. The default is off; a value that is not understood is the strictest one that exists, because a
/// typo must never widen what agents may touch (the rule `read_policy` follows).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Level {
    #[default]
    Off,
    /// Writes only in the agent's worktree, its git folders and a temp folder; reads the system and what the owner listed.
    Worktree,
    /// As `Worktree`, and no network. Not enforceable yet (Landlock's network rules arrive with a newer kernel ABI), so a node
    /// set to it refuses to start agents instead of pretending.
    WorktreeOffline,
}

impl Level {
    pub fn parse(s: &str) -> Level {
        match s.trim() {
            "off" => Level::Off,
            "worktree" => Level::Worktree,
            _ => Level::WorktreeOffline,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Level::Off => "off",
            Level::Worktree => "worktree",
            Level::WorktreeOffline => "worktree-offline",
        }
    }

    /// The stricter of two levels (`off` < `worktree` < `worktree-offline`).
    pub fn strictest(self, other: Level) -> Level {
        let rank = |l: Level| match l {
            Level::Off => 0,
            Level::Worktree => 1,
            Level::WorktreeOffline => 2,
        };
        if rank(other) > rank(self) {
            other
        } else {
            self
        }
    }
}

/// ADR-0047 decision 1: the node's confinement as the policy file sets it: one [`SandboxPolicy`] for every agent, whose level is the
/// default, and levels per project (`sandbox.project.<id> = <level>`) and per agent kind (`sandbox.kind.<kind> = <level>`). A line only
/// raises: an agent's level is the strictest of the default, its project's line and its kind's line, so a project or kind line never
/// lets an agent out of the confinement the default gives it. The policy is reached only through [`Self::for_agent`] (one agent's,
/// with its level) or [`Self::any_confined`] (whether any agent may be), so no caller can read the default level by mistake.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sandboxes {
    policy: SandboxPolicy,
    by_project: Vec<(String, Level)>,
    by_kind: std::collections::BTreeMap<String, Level>,
    /// The policy file exists and could not be read ([`Self::unreadable`]).
    unreadable: bool,
}

/// Whether a `sandbox.project.<line>` names `project`: the same project id (as ids compare, ADR-0115), or, for a line without a
/// `#<root>`, any project of that remote whatever its root (`github.com/acme/app` names `github.com/acme/app#<root>`): the natural
/// spelling must never match nothing and leave the project unconfined (agora-ac's review).
pub fn line_names(line: &str, project: &str) -> bool {
    if agora_core::same_project(line, project) {
        return true;
    }
    if line.contains('#') {
        return false;
    }
    let remote = project
        .rsplit_once('#')
        .map_or(project, |(remote, _)| remote);
    agora_core::same_project(&format!("{line}#r"), &format!("{remote}#r"))
}

impl From<SandboxPolicy> for Sandboxes {
    fn from(policy: SandboxPolicy) -> Self {
        Self::new(policy)
    }
}

impl Sandboxes {
    /// Every agent confined as `policy` says, with no project or kind line.
    pub fn new(policy: SandboxPolicy) -> Self {
        Self {
            policy,
            ..Self::default()
        }
    }

    /// ADR-0047 decision 1 (maintainer, 2026-11-30): the policy file exists and could not be read, so any line in it may have
    /// confined any agent. The node fails closed: every start is refused ([`Self::is_unreadable`]), and should one get past, it is
    /// held to the strictest level with no extra folders, never to none.
    pub fn unreadable() -> Self {
        Self {
            policy: SandboxPolicy {
                level: Level::WorktreeOffline,
                ..SandboxPolicy::default()
            },
            unreadable: true,
            ..Self::default()
        }
    }

    /// Whether the policy file could not be read: then no agent is started ([`Self::unreadable`]).
    /// The node's own paths ([`SandboxPolicy::node_paths`]).
    pub fn node_paths(&self) -> Vec<PathBuf> {
        self.policy.node_paths()
    }

    pub fn is_unreadable(&self) -> bool {
        self.unreadable
    }

    /// A project's line; a second line for the same project (compared as project ids are, case folded) keeps the stricter.
    pub fn set_project(&mut self, project: &str, level: Level) {
        match self
            .by_project
            .iter_mut()
            .find(|(p, _)| agora_core::same_project(p, project))
        {
            Some((_, l)) => *l = l.strictest(level),
            None => self.by_project.push((project.to_string(), level)),
        }
    }

    /// A kind's line; a second line for the same kind keeps the stricter.
    pub fn set_kind(&mut self, kind: &str, level: Level) {
        let l = self.by_kind.entry(kind.to_string()).or_default();
        *l = l.strictest(level);
    }

    /// The level of an agent of `kind` in `project`: the strictest of the default and the lines that name either (every project line
    /// that names it: [`line_names`]).
    pub fn level_for(&self, project: &str, kind: &str) -> Level {
        let mut level = self.policy.level;
        for (_, l) in self
            .by_project
            .iter()
            .filter(|(p, _)| line_names(p, project))
        {
            level = level.strictest(*l);
        }
        if let Some(l) = self.by_kind.get(kind) {
            level = level.strictest(*l);
        }
        level
    }

    /// The confinement of an agent of `kind` in `project`: the node's policy with that agent's level.
    pub fn for_agent(&self, project: &str, kind: &str) -> SandboxPolicy {
        let mut p = self.policy.clone();
        p.level = self.level_for(project, kind);
        p
    }

    /// Whether any agent may be confined here (the default, or any project or kind line, is not `off`): what the node needs for every
    /// confined agent whatever runs (its control token, ADR-0082) is set up when this holds.
    pub fn any_confined(&self) -> bool {
        self.policy.level != Level::Off
            || self.by_project.iter().any(|(_, l)| *l != Level::Off)
            || self.by_kind.values().any(|l| *l != Level::Off)
    }

    /// Whether any agent may be kept off the network (`worktree-offline`, by default or by a line).
    pub fn any_offline(&self) -> bool {
        self.policy.level == Level::WorktreeOffline
            || self
                .by_project
                .iter()
                .any(|(_, l)| *l == Level::WorktreeOffline)
            || self.by_kind.values().any(|l| *l == Level::WorktreeOffline)
    }

    /// The project and kind lines with their levels, for `agora doctor` to list.
    pub fn lines(&self) -> Vec<(String, Level)> {
        self.by_project
            .iter()
            .map(|(p, l)| (format!("sandbox.project.{p}"), *l))
            .chain(
                self.by_kind
                    .iter()
                    .map(|(k, l)| (format!("sandbox.kind.{k}"), *l)),
            )
            .collect()
    }

    /// The policy at the strictest level any agent may have here (the default or a line), for checks that must hold for every
    /// confined agent (`agora doctor`): `off` only when no agent is confined.
    pub fn strictest(&self) -> SandboxPolicy {
        let mut p = self.policy.clone();
        for l in self
            .by_project
            .iter()
            .map(|(_, l)| *l)
            .chain(self.by_kind.values().copied())
        {
            p.level = p.level.strictest(l);
        }
        p
    }

    /// ADR-0160 Amendment A: whether confined terminal agents start through the holder (`sandbox.hold = on`).
    pub fn hold(&self) -> bool {
        self.policy.hold
    }

    /// The kinds whose manifests may widen confinement (`sandbox.trust_manifest`), the same for every agent.
    pub fn trusted_kinds(&self) -> &[String] {
        &self.policy.trusted_kinds
    }

    /// The node's own settings of the policy (its folders, its control token, ...), never its level: set by the node at start.
    pub fn settings_mut(&mut self) -> &mut SandboxPolicy {
        &mut self.policy
    }
}

/// The node's confinement settings: the level and the extra paths the owner allows every agent (`sandbox.read`, `sandbox.write`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SandboxPolicy {
    pub level: Level,
    pub read: Vec<PathBuf>,
    pub write: Vec<PathBuf>,
    /// Kinds whose manifests may ask for more (`sandbox.trust_manifest = kind, kind`). Empty: no manifest widens anything, so a
    /// community manifest can never reach `~/.ssh` by asking.
    pub trusted_kinds: Vec<String>,
    /// The node's own folders and sockets, closed to every confined agent whatever else is open (set by the node, not the policy
    /// file): its data (trusted devices, policy, ledger), identity, logs, hub folder, control socket and the agents' mesh sockets.
    pub protect: Vec<PathBuf>,
    /// ADR-0098: the node's configured data directory owns generated Git files.
    pub data_dir: Option<PathBuf>,
    /// ADR-0082: the control token file, set by the node where it requires the token (Linux, confinement on). A profile whose read or
    /// write grants contain it is refused at the start (`control_token_reachable`).
    pub control_token: Option<PathBuf>,
    /// ADR-0083: names of environment variables the owner lets through to confined agents although the node scrubs them
    /// (`sandbox.pass_env = NAME, ...`). Names only, never values; any malformed entry empties the list.
    pub pass_env: Vec<String>,
    /// ADR-0083: unix sockets the owner adds to every confined agent's allow-list (`sandbox.sockets = <path>, ...`), each of which
    /// hands the agent whatever the socket's service can do for the user. On Windows only an AF_UNIX socket file that exists at the
    /// start is granted (Amendment A); a named pipe is ignored and `agora doctor` names it.
    pub sockets: Vec<PathBuf>,
    /// ADR-0160 Amendment A (t-6584 step 4): a confined agent starts through the machine's holder, so it keeps running when the node
    /// restarts or updates (Linux; macOS terminal agents; a holder of link version 7). On by default since the default-on commit
    /// (no line); `sandbox.hold = off` turns it off, and so does any value but `on` or `off` (a line not understood), which never keeps
    /// more than the person wrote.
    pub hold: bool,
    /// #1146: the folders in the node's home that a user may reach through a link of their own (set by the node: its installed agents,
    /// `<home>/agents`, and its worktrees, `~/proj -> <home>/worktrees/x`). Any other path of the node's reached through a link spelled
    /// outside it refuses the start.
    pub link_ok: Vec<PathBuf>,
}

impl Default for SandboxPolicy {
    /// No confinement, no extra paths, and `hold` on (ADR-0160 Amendment A, the default-on commit): it changes nothing while no agent
    /// is confined.
    fn default() -> Self {
        Self {
            level: Level::default(),
            read: Vec::new(),
            write: Vec::new(),
            trusted_kinds: Vec::new(),
            protect: Vec::new(),
            data_dir: None,
            control_token: None,
            pass_env: Vec::new(),
            sockets: Vec::new(),
            hold: true,
            link_ok: Vec::new(),
        }
    }
}

/// ADR-0083: variables that point at a socket, and through it at something the user's session can do: the ssh-agent (signs with every
/// key), gpg-agent, the session bus (starts programs outside the sandbox), the docker daemon (root on the machine), a tmux server
/// (keystrokes into the owner's shells). A confined agent does not inherit them from the node; `sandbox.pass_env` lets one through.
/// The scrub is the only layer where the system cannot refuse the connection itself (`agora_platform::socket_confinement`).
pub const SOCKET_VARIABLES: &[&str] = &[
    "SSH_AUTH_SOCK",
    "GPG_AGENT_INFO",
    "DBUS_SESSION_BUS_ADDRESS",
    "DOCKER_HOST",
    "TMUX",
    "TMUX_PANE",
];

/// `p` with its symbolic links resolved, as far as it exists: the nearest existing parent is resolved and the rest kept as written,
/// so a socket that is not there yet (or a link to the node's folder) is judged by where it would really be.
fn canonical(p: &Path) -> PathBuf {
    let mut rest = Vec::new();
    let mut at = p;
    loop {
        if let Ok(real) = std::fs::canonicalize(at) {
            return rest.iter().rev().fold(real, |acc, c| acc.join(c));
        }
        match (at.parent(), at.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name.to_os_string());
                at = parent;
            }
            _ => return p.to_path_buf(),
        }
    }
}

/// Whether `name` can be an environment variable name the policy passes through: letters, digits and `_`, not starting with a digit.
/// Nothing else: no `=`, no pattern, no empty name.
fn is_env_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// `sandbox.pass_env`: a comma-separated list of variable names. One entry that is not a plain name (a `*`, an `=`, a value) makes the
/// whole list empty: a typo never widens what an agent receives, and it is never read as a value.
pub fn parse_pass_env(v: &str) -> Vec<String> {
    let names: Vec<&str> = v
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if names.iter().all(|n| is_env_name(n)) {
        names.into_iter().map(str::to_string).collect()
    } else {
        Vec::new()
    }
}

impl SandboxPolicy {
    /// The inherited variables a confined agent's environment leaves out: [`SOCKET_VARIABLES`] but the ones the owner passed. Empty
    /// when agents are not confined at all (the caller applies it only to confined starts).
    pub fn scrubbed_env(&self) -> Vec<String> {
        SOCKET_VARIABLES
            .iter()
            .filter(|n| !self.pass_env.iter().any(|p| p == *n))
            .map(|n| (*n).to_string())
            .collect()
    }
}

/// The system folders every program needs to run.
const SYSTEM_READ: &[&str] = &[
    "/usr", "/lib", "/lib32", "/lib64", "/bin", "/sbin", "/etc", "/opt", "/proc", "/sys", "/run",
    "/var",
];

/// [`SYSTEM_READ`] where one of them holds, by where it really is, a place an agent must not read (`avoid`: the person's home folder
/// and the node's closed paths): Fedora Atomic links `/home` to `/var/home`, so `/var` holds them, and Landlock cannot grant a folder
/// "but" a part of it. Such a folder is granted as its entries instead, all but the one on the way there, down to it; an entry that is
/// a link leading there, or a folder that cannot be listed, is left out (never wider). Every other one is granted whole, as before.
fn system_reads(avoid: &[PathBuf]) -> Vec<PathBuf> {
    let avoid: Vec<PathBuf> = avoid.iter().map(|p| canonical(p)).collect();
    let mut out = Vec::new();
    for s in SYSTEM_READ {
        split_read(Path::new(s), &avoid, 0, &mut out);
    }
    out
}

/// What [`system_reads`] keeps out: the person's home folder and the folder of homes it is in (other people's homes, never granted on
/// a usual layout where `/home` is no system folder; not when that is `/`), and the node's own paths.
fn avoid_paths(home: Option<PathBuf>, node: impl Iterator<Item = PathBuf>) -> Vec<PathBuf> {
    let homes = home.as_ref().map(|h| canonical(h)).and_then(|h| {
        h.parent()
            .filter(|p| p.parent().is_some())
            .map(Path::to_path_buf)
    });
    home.into_iter().chain(homes).chain(node).collect()
}

/// See [`system_reads`]: `p` whole, or its entries but the way to `avoid`.
fn split_read(p: &Path, avoid: &[PathBuf], depth: usize, out: &mut Vec<PathBuf>) {
    let real = canonical(p);
    // At or below a place to avoid (also through a link from elsewhere, `/var/x -> ~/notes`): left out (agora-ac's review).
    if avoid.iter().any(|a| real.starts_with(a)) {
        return;
    }
    if !avoid.iter().any(|a| a.starts_with(&real)) {
        out.push(p.to_path_buf());
        return;
    }
    // A link on the way to one (a link could lead back up), and anything past a depth no real path has: left out.
    let link = std::fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink());
    if link || depth >= 64 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(p) else {
        return;
    };
    for e in entries.flatten() {
        split_read(&e.path(), avoid, depth + 1, out);
    }
}

/// A path from a manifest or from the node's `policy`: absolute, or `~/` (`~\` too) below the home folder. Anything else (relative
/// paths, `..`) is ignored, never guessed at.
pub fn expand(p: &str) -> Option<PathBuf> {
    let p = p.trim();
    let path = match p.strip_prefix("~/").or_else(|| p.strip_prefix("~\\")) {
        Some(rest) => crate::usage_files::home_dir()?.join(rest),
        None => PathBuf::from(p),
    };
    (path.is_absolute()
        && !path
            .components()
            .any(|c| c == std::path::Component::ParentDir))
    .then_some(path)
}

/// `<common>/packed-refs`, made empty if it is missing (the platform skips paths that do not exist; git reads an empty file as no
/// packed refs). Git rewrites it to delete a branch and tries to on a commit or checkout, printing an error when it cannot; it holds
/// only refs, which a confined agent can already move. `None` if it cannot be made.
fn packed_refs(common: &Path) -> Option<PathBuf> {
    let path = common.join("packed-refs");
    if !path.is_file() {
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .ok()?;
    }
    Some(path)
}

/// The parts of the shared Git folder a commit in `worktree` needs, as `(write, read)`: its own admin folder (index, HEAD) and the
/// common `objects`, `refs` and `logs/refs` are written; the common folder itself (`config`, `hooks`) is only read, so nothing planted
/// there runs in the user's or the node's git.
fn narrow_git(worktree: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut write = Vec::new();
    let mut read = Vec::new();
    if let Some((admin, common)) = git_dirs(worktree) {
        write.push(admin);
        write.push(common.join("objects"));
        write.push(common.join("refs"));
        // A commit appends to the branch's reflog, which `git worktree add` already created under `logs/refs/heads`.
        write.push(common.join("logs").join("refs"));
        read.push(common);
    }
    (write, read)
}

/// The worktree's own admin folder and its checkout's shared Git folder, from the worktree's `.git` file, but only when they check
/// out: the agent can rewrite that file, so its `gitdir:` alone must never decide what the profile opens. The admin folder must be
/// `<common>/worktrees/<name>`, its `gitdir` file must point back at this worktree, and `<common>` must hold `HEAD`, `objects` and
/// `refs`. A relative `gitdir:` is read from the worktree, as git does. The `.git` file must be a plain file, not a link: through a
/// link to another worktree's `.git`, that worktree's `gitdir:` and back-pointer agree and its repository would open. `None` (no
/// Git access) for anything else.
pub fn git_dirs(worktree: &Path) -> Option<(PathBuf, PathBuf)> {
    let real = |p: &Path| std::fs::canonicalize(p).ok();
    let own = worktree.join(".git");
    if !std::fs::symlink_metadata(&own).ok()?.file_type().is_file() {
        return None;
    }
    // This worktree's `.git` by its real folder, never by following a link at `.git` itself.
    let real_wt = real(worktree)?;
    let own = real_wt.join(".git");
    // Read once, bounded, without following a link or waiting on a FIFO swapped in after the look above.
    let read = |p: &Path| {
        crate::git::read_link_file(p)
            .ok()
            .and_then(|b| String::from_utf8(b).ok())
    };
    let text = read(&own)?;
    let named = PathBuf::from(text.trim().strip_prefix("gitdir:")?.trim());
    let admin = real(&if named.is_absolute() {
        named
    } else {
        own.with_file_name(named)
    })?;
    if admin.parent()?.file_name()? != "worktrees" {
        return None;
    }
    let common = admin.parent()?.parent()?.to_path_buf();
    // A shared Git folder planted inside the worktree is the agent's own to forge (its `objects` can be a link to anywhere): never one.
    if common.starts_with(&real_wt) {
        return None;
    }
    if !(common.join("HEAD").is_file()
        && common.join("objects").is_dir()
        && common.join("refs").is_dir())
    {
        return None;
    }
    // The back-pointer git keeps in the admin folder: it must name this worktree's `.git`.
    let back = read(&admin.join("gitdir"))?;
    let back = PathBuf::from(back.trim());
    let back = if back.is_absolute() {
        back
    } else {
        admin.join(back)
    };
    (real(&back)? == own).then_some((admin, common))
}

/// A worktree's shared Git folder (`<main>/.git`), checked as [`git_dirs`] does; git needs to write there (and to the object store
/// and refs) where the profile is not narrowed.
pub fn common_git_dir(worktree: &Path) -> Option<PathBuf> {
    git_dirs(worktree).map(|(_, common)| common)
}

/// Folders below the home folder that hold secrets, never opened to an agent through a selected directory. agora-adapters'
/// `NOT_INSTALL_DIRS` (manifest `install_dirs`, #1262) holds the same list: keep the two together.
const SECRET_HOME_FOLDERS: &[&str] = &[
    ".ssh",
    ".gnupg",
    ".aws",
    ".kube",
    ".docker",
    ".azure",
    ".config/gcloud",
    ".config/gh",
];

/// True for a directory a confined agent may not be launched in (ADR-0052 with ADR-0047): a filesystem root, the home folder or a
/// folder that contains it, a secret folder below it or a folder that contains one, and the node's own folders (`node_home`, the folder that holds its data and
/// keys, other than the `worktree_root` inside it) or any folder that contains them. Without this, selecting `/` or the home folder
/// would quietly turn `sandbox = worktree` into no confinement. All paths are canonical.
pub fn refused_directory(
    selected: &Path,
    home: Option<&Path>,
    node_home: &Path,
    worktree_root: &Path,
) -> bool {
    selected.parent().is_none()
        || home.is_some_and(|h| {
            // The home folder or a folder that holds it, and a folder that holds a secret one (`~/.config` holds
            // `~/.config/gh`): fine to look into, not to launch in.
            h.starts_with(selected)
                || SECRET_HOME_FOLDERS
                    .iter()
                    .any(|f| h.join(f).starts_with(selected))
        })
        || node_home.starts_with(selected)
        || private_folder(selected, home, node_home, worktree_root)
}

/// #1262: a kind's install folder the node does not search: one whose real path is a secret folder of the home, a folder in one or one
/// that holds one (a link from `~/.tool/bin` to `~/.ssh`), or is, lies in or holds one of the node's own paths (a link to its data), as
/// [`SandboxPolicy::program_folder_opened`] judges a program's folder.
/// The manifest's words were checked at load; this checks where they really lead.
pub fn install_dir_refused(dir: &Path, home: &Path, node_paths: &[PathBuf]) -> bool {
    install_dir_refusal(dir, home, node_paths).is_some()
}

/// Why [`install_dir_refused`] leaves `dir` out: `secret` (it is, holds or leads into a secret folder of the home) or `node` (it is,
/// lies in or holds one of the node's own paths, [`SandboxPolicy::node_paths`]), judged by where the paths really are, as
/// [`SandboxPolicy::program_folder_opened`] judges a program's folder: a program found there opens its folder to a confined agent.
pub fn install_dir_refusal(
    dir: &Path,
    home: &Path,
    node_paths: &[PathBuf],
) -> Option<&'static str> {
    let (real, home) = (canonical(dir), canonical(home));
    let secret = SECRET_HOME_FOLDERS.iter().any(|f| {
        let secret = f.split('/').fold(home.clone(), |p, c| p.join(c));
        real.starts_with(&secret) || secret.starts_with(&real)
    });
    if secret {
        return Some("secret");
    }
    node_paths
        .iter()
        .map(|p| canonical(p))
        .any(|p| p.starts_with(&real) || real.starts_with(&p))
        .then_some("node")
}

/// A folder kept from agents and from folder listings (ADR-0052, ADR-0053): a secret folder below the home folder or a folder below
/// one, or inside the node's own folder anything but the worktrees it made. All paths are canonical.
pub fn private_folder(
    dir: &Path,
    home: Option<&Path>,
    node_home: &Path,
    worktree_root: &Path,
) -> bool {
    // Compared as the machine compares names (`agora_platform::path_within`): a verbatim and a plain spelling of the same folder, or
    // another case on Windows, never let a folder of the node's own through (0.3.66, ci.yml Windows).
    let within = agora_platform::path_within;
    home.is_some_and(|h| SECRET_HOME_FOLDERS.iter().any(|f| within(dir, &h.join(f))))
        || (within(dir, node_home) && !within(dir, worktree_root))
}

impl SandboxPolicy {
    /// The node's own paths a folder opened to agents must neither be, lie in, nor hold: its protected folders and sockets, its data
    /// folder and its control token. One list for a program's folder ([`Self::program_folder_opened`]) and a kind's install folders
    /// ([`install_dir_refused`]).
    pub fn node_paths(&self) -> Vec<PathBuf> {
        self.protect
            .iter()
            .chain(self.data_dir.iter())
            .chain(self.control_token.iter())
            .cloned()
            .collect()
    }

    /// The folder of the file a bare program name starts from (`agora_platform::program_file`: Windows only), opened for reading as a
    /// program named by path is: a confined `codex` found on `PATH` gets its folder as `C:\...\codex.exe` would. `None` elsewhere, where
    /// no folder has it, and where [`Self::program_folder_opened`] refuses the folder. The tests' view of
    /// [`Self::bare_program_reads`].
    #[cfg(test)]
    fn bare_program_dir(&self, program: &str, home: Option<&Path>) -> Option<PathBuf> {
        self.program_folder_opened(&agora_platform::program_file(program, None)?, home)
    }

    /// What a bare program name opens to read: its folder, on itself and its direct files only (`Sandbox::read_here`, no tree walked:
    /// npm's global folder holds every global package), and, for an npm command shim, the one package folder the shim runs
    /// (`agora_platform::npm_package`), whole.
    fn bare_program_reads(
        &self,
        program: &str,
        home: Option<&Path>,
    ) -> Option<(PathBuf, Option<PathBuf>)> {
        let file = agora_platform::program_file(program, None)?;
        let dir = self.program_folder_opened(&file, home)?;
        Some((dir, agora_platform::npm_package(&file)))
    }

    /// `file`'s folder, unless opening it for reading would open more than the program's own folder may (agora-86's review, and the
    /// security review of 6ae7c0df), judged by where the paths really are. Refused:
    /// - a filesystem root;
    /// - the person's home or a folder above it (the whole profile);
    /// - a secret folder of the home, a folder in one, or a folder that holds one (`~/.config` holds `~/.config/gh`), as
    ///   `refused_directory` judges a launch folder;
    /// - a profile data root or a folder above it (`AppData\Roaming`, `AppData\Local`, `AppData\LocalLow`: browsers' profiles, tools'
    ///   tokens); a program folder inside one (`AppData\Roaming\npm`) is still opened;
    /// - the system's temp folder or a folder above it, and any folder inside another agent's private temp folder (`agent_temp`);
    /// - a folder at or below the node's own paths, or one that holds them (its data, identity, control token: `protect`, `data_dir`,
    ///   `control_token`).
    fn program_folder_opened(&self, file: &Path, home: Option<&Path>) -> Option<PathBuf> {
        let dir = file.parent()?;
        // Never a filesystem root.
        dir.parent()?;
        let real = canonical(dir);
        let home = home.map(canonical);
        let in_home_secret = home.as_ref().is_some_and(|h| {
            SECRET_HOME_FOLDERS.iter().any(|f| {
                let secret = f.split('/').fold(h.clone(), |p, c| p.join(c));
                real.starts_with(&secret) || secret.starts_with(&real)
            })
        });
        let holds_profile_data = home.as_ref().is_some_and(|h| {
            ["Roaming", "Local", "LocalLow"]
                .iter()
                .any(|f| h.join("AppData").join(f).starts_with(&real))
        });
        let in_temp = std::iter::once(std::env::temp_dir())
            .chain(agora_platform::private_temp_base())
            .map(|temp| canonical(&temp))
            .any(|temp| {
                temp.starts_with(&real)
                    || real.strip_prefix(&temp).is_ok_and(|rest| {
                        rest.components()
                            .next()
                            .is_some_and(|c| is_agent_temp_name(c.as_os_str()))
                    })
            });
        if holds_profile_data || in_temp {
            return None;
        }
        let node = self
            .node_paths()
            .iter()
            .map(|p| canonical(p))
            .any(|p| p.starts_with(&real) || real.starts_with(&p));
        let opens_home = home.as_ref().is_some_and(|h| h.starts_with(&real));
        (!in_home_secret && !node && !opens_home).then(|| dir.to_path_buf())
    }
}

/// ADR-0050 Amendment F: below the node's data folder, the owner-only file holding the machine's program readers SID and the program
/// trees kept open to it (`agora confinement forget-programs` takes them back).
pub const PROGRAM_READERS_FILE: &str = "program-readers";

const AGENT_TEMP_PREFIX: char = 'a';
const AGENT_TEMP_DIGEST_LEN: usize = 7;

fn is_agent_temp_name(name: &OsStr) -> bool {
    let name = name.to_string_lossy().to_ascii_lowercase();
    name.starts_with("agora-agent-")
        || name.strip_prefix(AGENT_TEMP_PREFIX).is_some_and(|digest| {
            digest.len() == AGENT_TEMP_DIGEST_LEN
                && digest
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        })
}

/// A stable private temp folder for the worktree's full path. The short name leaves room for a helper's Unix socket underneath it.
/// The node points `TMPDIR`, `TEMP` and `TMP` at it where [`agora_platform::PRIVATE_TEMP`] is set. `None` where there is no place the
/// other agents cannot open ([`agora_platform::private_temp_base`]): the agent then has no private temp folder.
pub fn agent_temp(worktree: &Path) -> Option<PathBuf> {
    agora_platform::private_temp_base().map(|base| base.join(agent_temp_name(worktree)))
}

fn agent_temp_name(worktree: &Path) -> String {
    let digest = ring::digest::digest(
        &ring::digest::SHA256,
        worktree.as_os_str().as_encoded_bytes(),
    );
    // Six digest bytes encode to eight ASCII characters. Keep the first seven, or 42 bits.
    let encoded = URL_SAFE_NO_PAD.encode(&digest.as_ref()[..6]);
    format!("{AGENT_TEMP_PREFIX}{}", &encoded[..AGENT_TEMP_DIGEST_LEN])
}

/// The name a process kept through an upgrade may still be using.
fn legacy_agent_temp(worktree: &Path) -> PathBuf {
    let name: String = worktree.file_name().map_or_else(
        || "agent".into(),
        |n| n.to_string_lossy().chars().take(48).collect(),
    );
    let place = crate::gitconfig::place_hash(worktree);
    std::env::temp_dir().join(format!("agora-agent-{name}-{place:08x}"))
}

/// Makes the agent's private temp folder exist, private to this user from its creation (`agora_platform::ensure_private_dir`: never
/// open to what the system's temp folder passes on). One that is there already (another agent in the same worktree, a relaunch) is
/// left as it is: changing its permissions would take a running agent's away. Whether it may be granted: a link or anything but a
/// folder at its place is not, and the agent gets no temp folder of its own.
fn make_agent_temp(temp: &Path) -> bool {
    match std::fs::symlink_metadata(temp) {
        Ok(m) => m.is_dir() && !m.file_type().is_symlink(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            agora_platform::ensure_private_dir(temp).is_ok()
        }
        Err(_) => false,
    }
}

/// The private temp folder `sandbox` grants the agent in `worktree`: `None` where there is no place for one ([`agent_temp`]) or it could
/// not be made. What the agent is told of its temp folder (`TMPDIR`), its sockets there and the log all follow this one answer.
pub(crate) fn granted_temp(sandbox: &agora_platform::Sandbox, worktree: &Path) -> Option<PathBuf> {
    agent_temp(worktree).filter(|temp| agora_platform::PRIVATE_TEMP && sandbox.write.contains(temp))
}

/// Removes every temp folder the worktree's agent may have, only after the worktree is removed. An agent kept across an upgrade may still
/// use the old name, or the new one in the node's own temp folder where that is no longer taken ([`agora_platform::private_temp_base`]).
pub(crate) fn remove_agent_temp(worktree: &Path) {
    if !agora_platform::PRIVATE_TEMP {
        return;
    }
    let before = std::env::temp_dir().join(agent_temp_name(worktree));
    if let Some(temp) = agent_temp(worktree).filter(|temp| *temp != before) {
        remove_agent_temp_dir(&temp);
    }
    remove_agent_temp_dir(&before);
    remove_agent_temp_dir(&legacy_agent_temp(worktree));
}

/// A link at the temp name is removed, never followed (`std::fs::remove_dir_all` does not follow links).
fn remove_agent_temp_dir(temp: &Path) {
    if std::fs::symlink_metadata(temp).is_ok() {
        let _ = std::fs::remove_dir_all(temp);
    }
}

/// Whether the private temp folder of the agent in `worktree` ([`agent_temp`]) was there before a confinement profile was made for it
/// (making one makes the folder). A start the node refuses or that fails after that takes back only a folder its own profile made
/// ([`Self::take_back`]): the folder of an agent that ran there before (a restart, a resume, another agent in the same worktree) stays.
pub(crate) struct TempBefore {
    /// `None` where the agent has none ([`agent_temp`]).
    temp: Option<PathBuf>,
    existed: bool,
}

impl TempBefore {
    pub(crate) fn of(worktree: &Path) -> Self {
        let temp = agent_temp(worktree);
        let existed = temp
            .as_ref()
            .is_some_and(|t| std::fs::symlink_metadata(t).is_ok());
        Self { temp, existed }
    }

    /// Abort takes back only the new name it might have created, never a kept process's legacy folder.
    pub(crate) fn take_back(&self) {
        if let Some(temp) = self.temp.as_ref().filter(|_| !self.existed) {
            if agora_platform::PRIVATE_TEMP {
                remove_agent_temp_dir(temp);
            }
        }
    }
}

/// Whether `file` lies below any of the `write` folders, by name and by where the names lead (a folder that is a link into a writable
/// one). Fails closed: a folder whose place cannot be resolved counts as under a grant, and a grant that cannot be resolved is compared
/// by name only.
fn under_a_grant(file: &Path, write: &[PathBuf]) -> bool {
    if write.iter().any(|w| file.starts_with(w)) {
        return true;
    }
    let (Some(parent), Some(name)) = (file.parent(), file.file_name()) else {
        return true;
    };
    let Ok(parent) = std::fs::canonicalize(parent) else {
        return true;
    };
    let real = parent.join(name);
    write
        .iter()
        .any(|w| std::fs::canonicalize(w).is_ok_and(|w| real.starts_with(w)))
}

/// #1114: whether one of the node's own paths lies at or below a grant: by name; by its name in its real parent folder (a link there
/// that an agent may write could be swapped); or by where it really leads, a folder that is itself a link included (`--data` naming a
/// link into `/tmp`). A path that does not exist yet is judged by its nearest existing folder ([`canonical`]) instead of failing closed
/// as [`under_a_grant`] does: below a folder the agent cannot write it cannot make the rest of the name lead anywhere else. Except a
/// link on the way whose target is missing (`--manifests` naming a link into `/tmp` after a reboot cleared it): where it leads cannot
/// be resolved, and an agent that may write there could make it, so it fails closed.
fn reaches(path: &Path, grants: &[PathBuf]) -> bool {
    if grants.iter().any(|g| path.starts_with(g)) {
        return true;
    }
    if path.ancestors().any(|a| {
        std::fs::symlink_metadata(a).is_ok_and(|m| m.file_type().is_symlink())
            && std::fs::canonicalize(a).is_err()
    }) {
        return true;
    }
    let named = match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => canonical(parent).join(name),
        _ => canonical(path),
    };
    let real = canonical(path);
    grants
        .iter()
        .filter_map(|g| std::fs::canonicalize(g).ok())
        .any(|g| named.starts_with(&g) || real.starts_with(&g))
}

impl SandboxPolicy {
    /// Whether the owner's own `sandbox.read` already grants the global git configuration (`~/.gitconfig`): then the node does not give
    /// the agent a file of its own (ADR-0078, decision 4) and the explicit choice stands as it is.
    pub fn grants_gitconfig(&self) -> bool {
        crate::usage_files::home_dir()
            .map(|h| h.join(".gitconfig"))
            .is_some_and(|g| self.read.contains(&g))
    }

    /// Prepares the generated Git file when its directory can be kept private except for the file's own read grant.
    pub fn git_config(&self, profile: &agora_platform::Sandbox) -> Option<PathBuf> {
        if self.level == Level::Off || self.grants_gitconfig() {
            return None;
        }
        let data_dir = std::fs::canonicalize(self.data_dir.as_ref()?).ok()?;
        data_dir.to_str()?;
        let directory = crate::gitconfig::directory(&data_dir);
        // An existing directory can have a different spelling on a case-insensitive volume.
        let resolved = std::fs::canonicalize(&directory).unwrap_or(directory);
        if under_a_grant(&resolved, &profile.read) || under_a_grant(&resolved, &profile.write) {
            return None;
        }
        crate::gitconfig::write_for(&data_dir)
    }

    /// t-11636 slice 5b: for a look at what a launch of this agent is given ([`Self::git_config`] writes nothing here): `recorded`, the
    /// Git file the session ledger says its launch got, when [`Self::git_config`] would give one to `profile` now and `recorded` is a
    /// file of that folder with a name [`crate::gitconfig::write_for`] gives, that is there. The ledger is not trusted for more: a name
    /// of another shape or folder, or one that is gone, is `None`.
    pub fn launch_git_config(
        &self,
        profile: &agora_platform::Sandbox,
        recorded: &Path,
    ) -> Option<PathBuf> {
        if self.level == Level::Off || self.grants_gitconfig() {
            return None;
        }
        let data_dir = std::fs::canonicalize(self.data_dir.as_ref()?).ok()?;
        data_dir.to_str()?;
        let directory = crate::gitconfig::directory(&data_dir);
        let resolved = std::fs::canonicalize(&directory).unwrap_or(directory.clone());
        if under_a_grant(&resolved, &profile.read) || under_a_grant(&resolved, &profile.write) {
            return None;
        }
        let name = recorded.file_name()?;
        let ours = crate::gitconfig::launch_file_name(name) && directory.join(name) == recorded;
        let file = std::fs::symlink_metadata(recorded).is_ok_and(|m| m.file_type().is_file());
        (ours && file).then(|| recorded.to_path_buf())
    }

    /// The paths for one agent, or `None` when agents are not confined.
    pub fn profile(
        &self,
        kind: &str,
        needs: Option<&agora_adapters::manifest::SandboxNeeds>,
        worktree: &Path,
        program: &str,
    ) -> Option<agora_platform::Sandbox> {
        if self.level == Level::Off {
            return None;
        }
        let mut sb = self.files(kind, needs, worktree, program);
        // ADR-0083: unix sockets only where the agent was given them (what the system can refuse, `socket_confinement`): its worktree,
        // its private temp folder and what the owner listed, outside the node's own folders; the supervisor adds its mesh socket.
        sb.confine_sockets = true;
        sb.sockets.push(worktree.to_path_buf());
        sb.sockets.extend(granted_temp(&sb, worktree));
        let protect: Vec<PathBuf> = self.protect.iter().map(|p| canonical(p)).collect();
        sb.sockets.extend(
            self.sockets
                .iter()
                .filter(|s| {
                    let real = canonical(s);
                    !self.protect.iter().any(|p| s.starts_with(p))
                        && !protect.iter().any(|p| real.starts_with(p))
                })
                .cloned(),
        );
        // ADR-0047 `worktree-offline`: as `worktree`, and no network but this machine; the supervisor adds the agent's own sockets.
        if self.level == Level::WorktreeOffline {
            sb.offline = true;
        }
        Some(sb)
    }

    /// The file part of an agent's profile (both confined levels).
    fn files(
        &self,
        kind: &str,
        needs: Option<&agora_adapters::manifest::SandboxNeeds>,
        worktree: &Path,
        program: &str,
    ) -> agora_platform::Sandbox {
        // Where only a refusal keeps the node's paths closed (Linux), the system folders never hold them or the person's home.
        let mut read: Vec<PathBuf> = if agora_platform::PROTECTED_PATHS_BY_REFUSAL {
            let avoid = avoid_paths(
                crate::usage_files::home_dir(),
                self.protect
                    .iter()
                    .chain(self.data_dir.iter())
                    .chain(self.control_token.iter())
                    .cloned(),
            );
            system_reads(&avoid)
        } else {
            SYSTEM_READ.iter().map(PathBuf::from).collect()
        };
        // The agent's own program folder, when it is named by path (never a filesystem root).
        let mut read_here = Vec::new();
        // ADR-0050 Amendment F: of those, the program trees a Windows node keeps open to its program readers SID, each judged as a
        // program's own folder by `program_folder_opened` (one refused there is still read by this run alone, as before).
        let mut programs = Vec::new();
        let home = crate::usage_files::home_dir();
        if program.contains(['/', std::path::MAIN_SEPARATOR]) {
            if let Some(dir) = Path::new(program).parent() {
                // Never a filesystem root, as written or once `..` and links are resolved (`/tmp/..` is `/`).
                if !dir.as_os_str().is_empty()
                    && dir.parent().is_some()
                    && canonical(dir).parent().is_some()
                {
                    read.push(dir.to_path_buf());
                    if self
                        .program_folder_opened(Path::new(program), home.as_deref())
                        .is_some()
                    {
                        programs.push(dir.to_path_buf());
                    }
                }
            }
        } else if let Some((dir, package)) = self.bare_program_reads(program, home.as_deref()) {
            read_here.push(dir);
            if let Some(package) = package {
                if self
                    .program_folder_opened(&package.join("package.json"), home.as_deref())
                    .is_some()
                {
                    programs.push(package.clone());
                }
                read.push(package);
            }
        }
        let program_readers = self.data_dir.as_ref().map(|d| d.join(PROGRAM_READERS_FILE));
        read.extend(self.read.iter().cloned());
        if agora_platform::NARROW_GIT_WRITES {
            let mut sb = self.narrow_profile(kind, needs, worktree, read);
            sb.read_here = read_here;
            sb.programs = programs;
            sb.program_readers = program_readers;
            return sb;
        }
        let mut write = vec![worktree.to_path_buf(), PathBuf::from("/tmp")];
        write.extend(
            agora_platform::SANDBOX_DEVICE_WRITES
                .iter()
                .map(PathBuf::from),
        );
        if agora_platform::PRIVATE_TEMP {
            // It must exist before the profile is made: the platform skips folders that do not.
            write.extend(agent_temp(worktree).filter(|temp| make_agent_temp(temp)));
        }
        if agora_platform::GIT_CONFIG_READ_ONLY {
            let (git_write, git_read) = narrow_git(worktree);
            write.extend(git_write);
            // macOS's profile also opens a listed file's `<name>.*` siblings (here `packed-refs.lock`), so a ref can be deleted there; on
            // Linux (G018) only the file itself, which git never rewrites in place, so a confined agent cannot delete a branch or tag.
            write.extend(git_read.iter().filter_map(|common| packed_refs(common)));
            read.extend(git_read);
        } else {
            write.extend(common_git_dir(worktree));
        }
        write.extend(self.write.iter().cloned());
        if let Some(needs) = needs.filter(|_| self.trusted_kinds.iter().any(|k| k == kind)) {
            read.extend(needs.read.iter().filter_map(|p| expand(p)));
            write.extend(needs.write.iter().filter_map(|p| expand(p)));
        }
        let mut sb = agora_platform::Sandbox::new(read, write);
        sb.deny = self.protect.clone();
        // The worktree the node made is the one folder of its home the agent gets back; checked again at every start, so a worktree
        // the agent turned into a link stays closed.
        sb.reopen = vec![worktree.to_path_buf()];
        sb.read_here = read_here;
        sb.programs = programs;
        sb.program_readers = program_readers;
        sb
    }

    /// The profile where permissions are granted folder by folder (ADR-0050): the shared Git folder is readable, and only the parts a
    /// commit needs are writable, so a planted hook or config cannot be left behind.
    fn narrow_profile(
        &self,
        kind: &str,
        needs: Option<&agora_adapters::manifest::SandboxNeeds>,
        worktree: &Path,
        mut read: Vec<PathBuf>,
    ) -> agora_platform::Sandbox {
        let mut write = vec![worktree.to_path_buf()];
        write.extend(agent_temp(worktree).filter(|temp| make_agent_temp(temp)));
        let (git_write, git_read) = narrow_git(worktree);
        write.extend(git_write);
        read.extend(git_read);
        write.extend(self.write.iter().cloned());
        if let Some(needs) = needs.filter(|_| self.trusted_kinds.iter().any(|k| k == kind)) {
            read.extend(needs.read.iter().filter_map(|p| expand(p)));
            write.extend(needs.write.iter().filter_map(|p| expand(p)));
        }
        let mut sb = agora_platform::Sandbox::new(read, write);
        sb.deny = self.protect.clone();
        // The worktree the node made is the one folder of its home the agent gets back; checked again at every start, so a worktree
        // the agent turned into a link stays closed.
        sb.reopen = vec![worktree.to_path_buf()];
        sb
    }

    /// ADR-0082, decision 4: whether `profile` lets the agent read or write the control token file (a grant that is the file, or any
    /// folder above it, by name or by where the names lead). Always false when the node does not require the token.
    pub fn token_reachable(&self, profile: &agora_platform::Sandbox) -> bool {
        let Some(file) = &self.control_token else {
            return false;
        };
        self.path_reachable(file, profile)
    }

    /// Whether `profile` lets the agent read or write `path` (a grant that is the path, or any folder above it, by name or by where the
    /// names lead). Landlock cannot say "except", so such a path must lie outside every grant (ADR-0082, ADR-0084).
    pub fn path_reachable(&self, path: &Path, profile: &agora_platform::Sandbox) -> bool {
        let grants: Vec<PathBuf> = profile
            .read
            .iter()
            .chain(profile.write.iter())
            .cloned()
            .collect();
        under_a_grant(path, &grants)
    }

    /// #1114: the first of the node's own paths (`protect`, and its data folder) that `profile` lets the agent read or write, where only
    /// a refusal keeps them closed (`agora_platform::PROTECTED_PATHS_BY_REFUSAL`: Linux, whose Landlock cannot say "except", so
    /// `Sandbox::deny` is ignored there). `None` where the system enforces `deny` itself, and when agents are not confined.
    pub fn protected_reachable(&self, profile: &agora_platform::Sandbox) -> Option<&Path> {
        if !agora_platform::PROTECTED_PATHS_BY_REFUSAL || self.level == Level::Off {
            return None;
        }
        self.first_protected_reachable(profile)
    }

    /// #1150: the paths [`Self::token_reachable`] and [`Self::protected_reachable`] keep out of every grant, for the platform to check
    /// again on what it opens (`agora_platform::Sandbox::closed`): the control token file, and where only a refusal keeps them closed
    /// (Linux) the node's own paths and its data folder. Empty elsewhere and when agents are not confined.
    pub fn closed_paths(&self) -> Vec<PathBuf> {
        if !agora_platform::PROTECTED_PATHS_BY_REFUSAL || self.level == Level::Off {
            return Vec::new();
        }
        self.control_token
            .iter()
            .chain(self.protect.iter())
            .chain(self.data_dir.iter())
            .cloned()
            .collect()
    }

    /// [`Self::protected_reachable`] on every system (the unit tests' entry). Only a grant at or above a protected path counts: one below
    /// it (the agent's own worktree in the node's folder, a program `agora agent install` keeps there) is the opening the node meant. A
    /// write grant at or below the data folder counts too (T86): it would let a confined agent rewrite what the node keeps there for
    /// others (another agent's hooks file, whose commands that agent's tool runs); the node's own files there are only ever read. The
    /// one exception is what the node itself makes for one start below its runner root (`<data>/runner/<agent>.<random>`, #1150): a
    /// folder strictly below that root, never the root itself. And a grant spelled outside one of the node's paths whose real place is
    /// inside it (`~/notes -> <home>/link`, a link anyone who may write there could plant) counts (#1146): the node names its own
    /// openings there by their own path; only [`Self::link_ok`] (installed agents, worktrees) may be reached through a user's link.
    fn first_protected_reachable(&self, profile: &agora_platform::Sandbox) -> Option<&Path> {
        let grants: Vec<PathBuf> = profile
            .read
            .iter()
            .chain(profile.write.iter())
            .cloned()
            .collect();
        let reached = self
            .protect
            .iter()
            .chain(self.data_dir.iter())
            .find(|p| reaches(p, &grants))
            .map(PathBuf::as_path);
        let linked_ok: Vec<PathBuf> = self.link_ok.iter().map(|p| canonical(p)).collect();
        let led_in = || {
            self.protect.iter().chain(self.data_dir.iter()).find(|p| {
                let real = canonical(p);
                grants.iter().any(|g| {
                    let g_real = canonical(g);
                    g_real.starts_with(&real)
                        && !g.starts_with(p)
                        && !g.starts_with(&real)
                        && !linked_ok.iter().any(|ok| g_real.starts_with(ok))
                })
            })
        };
        reached
            .or_else(|| led_in().map(PathBuf::as_path))
            .or_else(|| {
                let data = self.data_dir.as_deref()?;
                let real = canonical(data);
                let runner = data.join(crate::runner_folders::ROOT_NAME);
                let runner_real = canonical(&runner);
                let below = |w: &Path, at: &Path, at_real: &Path| {
                    let w_real = canonical(w);
                    // Below the folder as written only without `..`: `runner/../hooks` starts with `runner` and is not below it.
                    let plain = !w.components().any(|c| c == std::path::Component::ParentDir);
                    (plain && w.starts_with(at) && w != at)
                        || (w_real.starts_with(at_real) && w_real != at_real)
                };
                profile
                    .write
                    .iter()
                    .filter(|w| !below(w, &runner, &runner_real))
                    .any(|w| w.starts_with(data) || canonical(w).starts_with(&real))
                    .then_some(data)
            })
    }

    /// Whether agents can be started under this policy on this machine.
    pub fn enforceable(&self) -> bool {
        match self.level {
            Level::Off => true,
            Level::Worktree => agora_platform::sandbox_supported(),
            Level::WorktreeOffline => {
                agora_platform::sandbox_supported() && agora_platform::offline_supported()
            }
        }
    }

    /// #897: whether an agent started as a plain process (an adapter or ACP bridge, not a terminal) can be confined at this level here.
    pub fn enforceable_for_commands(&self) -> bool {
        matches!(self.level, Level::Off)
            || (self.enforceable() && agora_platform::COMMAND_CONFINEMENT_SUPPORTED)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// A linked worktree as `git worktree add` leaves it: `<root>/wt/.git` names `<root>/main/.git/worktrees/wt`, whose
    /// `gitdir` file points back. Paths are canonical, as the profile's are. Returns (worktree, common git folder, admin folder).
    fn linked_worktree(root: &Path) -> (PathBuf, PathBuf, PathBuf) {
        let _ = std::fs::remove_dir_all(root);
        std::fs::create_dir_all(root).unwrap();
        let root = std::fs::canonicalize(root).unwrap();
        let (wt, common) = (root.join("wt"), root.join("main").join(".git"));
        let admin = common.join("worktrees").join("wt");
        std::fs::create_dir_all(&wt).unwrap();
        std::fs::create_dir_all(&admin).unwrap();
        std::fs::create_dir_all(common.join("objects")).unwrap();
        std::fs::create_dir_all(common.join("refs")).unwrap();
        std::fs::write(common.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        std::fs::write(wt.join(".git"), format!("gitdir: {}\n", admin.display())).unwrap();
        std::fs::write(
            admin.join("gitdir"),
            format!("{}\n", wt.join(".git").display()),
        )
        .unwrap();
        (wt, common, admin)
    }

    #[test]
    fn a_git_file_linked_to_another_worktrees_opens_nothing() {
        let root = std::env::temp_dir().join(format!("agora-gitlink-{}", std::process::id()));
        let (mine, _, _) = linked_worktree(&root.join("mine"));
        let (theirs, their_common, their_admin) = linked_worktree(&root.join("theirs"));
        assert!(git_dirs(&theirs).is_some());
        // The agent swaps its `.git` file for a link to another worktree's: read through the link, that file's `gitdir:` and the
        // back-pointer agree, so only refusing the link keeps the other repository closed.
        std::fs::remove_file(mine.join(".git")).unwrap();
        if agora_platform::symlink(&theirs.join(".git"), &mine.join(".git")).is_err() {
            let _ = std::fs::remove_dir_all(&root);
            return; // No links on this system.
        }
        assert_eq!(git_dirs(&mine), None);
        let policy = SandboxPolicy {
            level: Level::Worktree,
            ..SandboxPolicy::default()
        };
        let sb = policy.profile("k", None, &mine, "agent").unwrap();
        assert!(!sb
            .write
            .iter()
            .any(|w| w.starts_with(&their_common) || w == &their_admin));
        let _ = std::fs::remove_dir_all(agent_temp(&mine).unwrap()); // the profile made it (before, every run left one)
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_worktrees_git_file_alone_never_decides_what_becomes_writable() {
        let root = std::env::temp_dir().join(format!("agora-gitdir-{}", std::process::id()));
        let (wt, common, admin) = linked_worktree(&root);
        assert_eq!(git_dirs(&wt), Some((admin.clone(), common.clone())));

        // A relative `gitdir:` is read from the worktree, as git does.
        std::fs::write(wt.join(".git"), "gitdir: ../main/.git/worktrees/wt\n").unwrap();
        assert_eq!(git_dirs(&wt), Some((admin.clone(), common.clone())));

        // The agent points its `.git` file somewhere else that looks like a repository's worktree folder: the back-pointer
        // there does not name this worktree, so nothing opens.
        let elsewhere = root.join("elsewhere").join(".git");
        let decoy = elsewhere.join("worktrees").join("x");
        std::fs::create_dir_all(&decoy).unwrap();
        std::fs::create_dir_all(elsewhere.join("objects")).unwrap();
        std::fs::create_dir_all(elsewhere.join("refs")).unwrap();
        std::fs::write(elsewhere.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        std::fs::write(decoy.join("gitdir"), "/somewhere/else/.git\n").unwrap();
        std::fs::write(wt.join(".git"), format!("gitdir: {}\n", decoy.display())).unwrap();
        assert_eq!(git_dirs(&wt), None);
        let policy = SandboxPolicy {
            level: Level::Worktree,
            ..SandboxPolicy::default()
        };
        let sb = policy.narrow_profile("k", None, &wt, vec![]);
        assert!(!sb.write.iter().any(|w| w.starts_with(&elsewhere)));
        assert!(!sb.read.iter().any(|r| r.starts_with(&elsewhere)));

        // Nor does a folder that is not under a `worktrees` folder, or one with no repository around it.
        let plain = root.join("plain");
        std::fs::create_dir_all(&plain).unwrap();
        std::fs::write(
            plain.join("gitdir"),
            format!("{}\n", wt.join(".git").display()),
        )
        .unwrap();
        std::fs::write(wt.join(".git"), format!("gitdir: {}\n", plain.display())).unwrap();
        assert_eq!(git_dirs(&wt), None);
        let bare = root.join("bare").join("worktrees").join("wt");
        std::fs::create_dir_all(&bare).unwrap();
        std::fs::write(
            bare.join("gitdir"),
            format!("{}\n", wt.join(".git").display()),
        )
        .unwrap();
        std::fs::write(wt.join(".git"), format!("gitdir: {}\n", bare.display())).unwrap();
        assert_eq!(git_dirs(&wt), None);
        let _ = std::fs::remove_dir_all(agent_temp(&wt).unwrap()); // the profile made it (before, every run left one)
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_narrow_profile_never_makes_the_shared_git_folder_itself_writable() {
        let root = std::env::temp_dir().join(format!("agora-narrow-{}", std::process::id()));
        let (wt, common, admin) = linked_worktree(&root);
        let policy = SandboxPolicy {
            level: Level::Worktree,
            ..SandboxPolicy::default()
        };
        let sb = policy.narrow_profile("k", None, &wt, vec![]);
        assert!(sb.write.contains(&wt) && sb.write.contains(&admin));
        assert!(
            sb.write.contains(&common.join("objects")) && sb.write.contains(&common.join("refs"))
        );
        // The branch reflog a commit appends to, and nothing else under `logs`.
        assert!(sb.write.contains(&common.join("logs").join("refs")));
        assert!(!sb.write.contains(&common.join("logs")));
        assert!(!sb.write.contains(&common) && !sb.write.contains(&common.join("hooks")));
        assert!(sb.read.contains(&common));
        let _ = std::fs::remove_dir_all(agent_temp(&wt).unwrap()); // the profile made it (before, every run left one)
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_confined_launch_refuses_roots_the_home_folder_secret_folders_and_the_nodes_own_folder() {
        let (home, node) = (Path::new("/home/u"), Path::new("/home/u/.agora"));
        let wt = Path::new("/home/u/.agora/worktrees");
        let no = |p: &str| refused_directory(Path::new(p), Some(home), node, wt);
        assert!(no("/") && no("/home") && no("/home/u"));
        assert!(no("/home/u/.ssh") && no("/home/u/.ssh/keys") && no("/home/u/.config/gcloud"));
        assert!(no("/home/u/.agora") && no("/home/u/.agora/data"));
        // A project, a subfolder of one, and a worktree the node made are fine.
        assert!(!no("/home/u/code/app") && !no("/home/u/code/app/src"));
        assert!(!no("/home/u/.agora/worktrees/shell-1"));
        assert!(!no("/srv/shop"));
    }

    #[test]
    fn two_worktrees_of_the_same_name_never_share_a_private_temp_folder() {
        // Audit F841: two projects' `web` folders (a directory launch uses the folder itself as the worktree).
        let t = |p: &str| agent_temp(Path::new(p)).unwrap();
        assert_ne!(t("/work/client-a/web"), t("/work/client-b/web"));
        // The same worktree keeps its folder across restarts.
        assert_eq!(t("/work/client-a/web"), t("/work/client-a/web"));
        let name = t("/work/client-a/web");
        let name = name.file_name().unwrap();
        assert!(is_agent_temp_name(name));
        assert_eq!(name.len(), 8);
        // t-5285: a 48-byte Mac temp root and WrongStack's own socket components fit in `sun_path` with terminator room.
        let default_temp = PathBuf::from(format!("/{}", "t".repeat(47)));
        let socket = default_temp
            .join(name)
            .join("wskb-v11")
            .join("x".repeat(29));
        assert!(socket.to_string_lossy().len() < 104);
        // Long names use the entire path in their digest.
        for long in ["x".repeat(255), "𝔵".repeat(63)] {
            assert_eq!(t(&format!("/work/a/{long}")).file_name().unwrap().len(), 8);
        }
        let (a, b) = (
            t(&format!("/work/{}1", "y".repeat(100))),
            t(&format!("/work/{}2", "y".repeat(100))),
        );
        assert_ne!(a, b);
    }

    #[test]
    fn a_temp_folder_that_cannot_be_made_is_neither_granted_nor_named_to_the_agent() {
        if !agora_platform::PRIVATE_TEMP || !agora_platform::sandbox_supported() {
            return;
        }
        let wt = std::env::temp_dir().join(format!("agora-notemp-{}", std::process::id()));
        std::fs::create_dir_all(&wt).unwrap();
        let temp = agent_temp(&wt).unwrap();
        let _ = std::fs::remove_dir_all(&temp);
        let policy = SandboxPolicy {
            level: Level::Worktree,
            ..Default::default()
        };
        let answer = || {
            let sb = policy.profile("shy", None, &wt, "sh").unwrap();
            let told = crate::supervisor::launch_temp(Some(&sb), &wt);
            (
                sb.write.contains(&temp),
                sb.sockets.contains(&temp),
                told.map(PathBuf::from),
            )
        };
        // A file is in its place: nothing can be made there.
        std::fs::write(&temp, "x").unwrap();
        let refused = answer();
        std::fs::remove_file(&temp).unwrap();
        // The control: free again, it is made, granted and named.
        let made = answer();
        let _ = std::fs::remove_dir_all(&temp);
        let _ = std::fs::remove_dir_all(&wt);
        assert_eq!(refused, (false, false, None));
        assert_eq!(made, (true, true, Some(temp)));
        assert_eq!(crate::supervisor::launch_temp(None, &wt), None);
    }

    #[test]
    fn a_failed_start_leaves_the_legacy_temp_until_the_worktree_is_removed() {
        if !agora_platform::PRIVATE_TEMP {
            return;
        }
        let worktree = std::env::temp_dir().join(format!("agora-t5285-{}", std::process::id()));
        let old = legacy_agent_temp(&worktree);
        let current = agent_temp(&worktree).unwrap();
        assert!(make_agent_temp(&old));
        let before = TempBefore::of(&worktree);
        assert!(make_agent_temp(&current));
        before.take_back();
        assert!(old.is_dir());
        assert!(!current.exists());
        assert!(make_agent_temp(&current));
        remove_agent_temp(&worktree);
        assert!(!old.exists());
        assert!(!current.exists());
    }

    /// ADR-0047 decision 1: a project's or kind's line only raises an agent's level (never below the default), two lines for one
    /// name keep the stricter, project ids compare as projects do (case folded), and what the node sets up for every confined agent
    /// follows any line that confines.
    #[test]
    fn a_project_or_kind_line_only_raises_an_agents_level() {
        use Level::{Off, Worktree, WorktreeOffline};
        let mut s = Sandboxes::default();
        assert_eq!(s.level_for("p", "k"), Off);
        assert!(!s.any_confined() && !s.any_offline());
        assert_eq!(s.strictest().level, Off);
        s.set_kind("claude-code", Worktree);
        assert!(s.any_confined() && !s.any_offline());
        assert_eq!(s.level_for("p", "claude-code"), Worktree);
        assert_eq!(s.level_for("p", "codex"), Off);
        s.set_project(
            "github.com/Acme/App#0123456789abcdef0123456789abcdef01234567",
            WorktreeOffline,
        );
        assert_eq!(
            s.level_for(
                "github.com/acme/app#0123456789abcdef0123456789abcdef01234567",
                "codex"
            ),
            WorktreeOffline
        );
        assert_eq!(
            s.level_for(
                "github.com/acme/app#0123456789abcdef0123456789abcdef01234567",
                "claude-code"
            ),
            WorktreeOffline
        );
        assert!(s.any_offline());
        assert_eq!(s.strictest().level, WorktreeOffline);
        // A line without the root names every project of that remote, whatever its root and its case; another remote it does not.
        s.set_project("gitlab.com/Team/Tool", Worktree);
        assert_eq!(
            s.level_for("gitlab.com/team/tool#abcdef", "codex"),
            Worktree
        );
        assert_eq!(s.level_for("gitlab.com/team/tool2#abcdef", "codex"), Off);
        assert_eq!(s.level_for("gitlab.com/team/tool", "codex"), Worktree);
        assert!(line_names("folder:x", "folder:x") && !line_names("folder:x", "folder:y"));
        assert!(!line_names(
            "github.com/acme/app#0000",
            "github.com/acme/app#1111"
        ));
        // A second line for one name keeps the stricter; `off` lowers nothing.
        s.set_project(
            "github.com/acme/app#0123456789abcdef0123456789abcdef01234567",
            Off,
        );
        s.set_kind("claude-code", Off);
        assert_eq!(
            s.level_for(
                "github.com/acme/app#0123456789abcdef0123456789abcdef01234567",
                "codex"
            ),
            WorktreeOffline
        );
        assert_eq!(s.level_for("p", "claude-code"), Worktree);
        // Over a confining default, an `off` line changes nothing.
        let mut d = Sandboxes::new(SandboxPolicy {
            level: Worktree,
            ..SandboxPolicy::default()
        });
        d.set_kind("codex", Off);
        d.set_project("p", Off);
        assert_eq!(d.level_for("p", "codex"), Worktree);
        assert_eq!(d.for_agent("p", "codex").level, Worktree);
        assert!(d.any_confined());
    }

    /// #1146 residual (Fedora Atomic, `/home -> /var/home`): a system folder that holds the person's home or a node path is granted as
    /// its entries but the way there; a link on the way is left out; one that holds neither is granted whole.
    #[test]
    fn a_system_folder_holding_the_home_is_granted_without_it() {
        if !agora_platform::PROTECTED_PATHS_BY_REFUSAL {
            return;
        }
        let base = std::env::temp_dir().join(format!("agora-sysread-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        for d in [
            "var/lib",
            "var/log",
            "var/home/u/.agora",
            "var/home/u/notes",
            "var/home/other",
            "usr/bin",
        ] {
            std::fs::create_dir_all(base.join(d)).unwrap();
        }
        let base = std::fs::canonicalize(&base).unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(base.join("var/home"), base.join("home")).unwrap();
            std::os::unix::fs::symlink(base.join("var"), base.join("var/up")).unwrap();
            // A link from elsewhere into the home (agora-ac's review).
            std::os::unix::fs::symlink(base.join("var/home/u/notes"), base.join("var/x")).unwrap();
        }
        // The home and the node's folder as the node spells them, through the link.
        let avoid: Vec<PathBuf> = avoid_paths(
            Some(base.join("home/u")),
            std::iter::once(base.join("home/u/.agora")),
        )
        .iter()
        .map(|p| canonical(p))
        .collect();
        assert!(
            avoid.contains(&base.join("var/home")),
            "the folder of homes: {avoid:?}"
        );
        let mut out = Vec::new();
        split_read(&base.join("var"), &avoid, 0, &mut out);
        split_read(&base.join("usr"), &avoid, 0, &mut out);
        out.sort();
        let mut want = vec![base.join("usr"), base.join("var/lib"), base.join("var/log")];
        want.sort();
        assert_eq!(
            out, want,
            "the homes, the node folder, a link into the home and the link back up are left out"
        );
        // Without the folder of homes, another person's home is the one entry kept there.
        let mut out = Vec::new();
        split_read(&base.join("var"), &avoid[..1], 0, &mut out);
        assert!(out.contains(&base.join("var/home/other")) && !out.contains(&base.join("var/x")));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn an_unknown_level_is_the_strictest_never_off() {
        assert_eq!(Level::parse("off"), Level::Off);
        assert_eq!(Level::parse(" worktree "), Level::Worktree);
        assert_eq!(Level::parse("wortree"), Level::WorktreeOffline);
        assert_eq!(Level::parse(""), Level::WorktreeOffline);
    }

    #[test]
    fn the_profile_lets_an_agent_write_in_its_worktree_and_nowhere_listed_by_default() {
        let dir = std::env::temp_dir().join(format!("agora-sbx-{}", std::process::id()));
        let (wt, _, _) = linked_worktree(&dir);
        let (dir, main) = (
            wt.parent().unwrap().to_path_buf(),
            wt.parent().unwrap().join("main"),
        );
        let p = SandboxPolicy {
            level: Level::Worktree,
            read: vec!["/home/x/.cfg".into()],
            write: vec!["/home/x/.cache/agent".into()],
            trusted_kinds: vec![],
            protect: vec!["/node/home".into()],
            data_dir: None,
            control_token: None,
            pass_env: vec![],
            sockets: vec!["/run/user/1/keep.sock".into(), "/node/home/m/x".into()],
            hold: false,
            link_ok: vec![],
        };
        let sb = p.profile("k", None, &wt, "/home/x/bin/agent").unwrap();
        // `worktree` leaves the network alone; `worktree-offline` asks for it to be cut, keeping the node's sockets.
        assert!(!sb.offline);
        let offline = SandboxPolicy {
            level: Level::WorktreeOffline,
            ..p.clone()
        }
        .profile("k", None, &wt, "/home/x/bin/agent")
        .unwrap();
        assert!(offline.offline);
        // ADR-0083: the allow-list is the worktree and what the owner listed (not a socket below the node's own folders, also through a link).
        assert!(sb.confine_sockets && offline.confine_sockets);
        assert!(sb.sockets.contains(&wt) && !sb.sockets.contains(&PathBuf::from("/tmp")));
        assert!(sb.sockets.contains(&PathBuf::from("/run/user/1/keep.sock")));
        assert!(!sb.sockets.contains(&PathBuf::from("/node/home/m/x")));
        assert_eq!(offline.write, sb.write);
        assert!(sb.write.contains(&wt));
        assert!(sb.write.contains(&PathBuf::from("/home/x/.cache/agent")));
        if agora_platform::GIT_CONFIG_READ_ONLY {
            // The shared Git folder is read-only apart from `objects`, `refs` and `logs/refs`: no planted `config` or `hooks`.
            assert!(!sb.write.contains(&main.join(".git")) && sb.read.contains(&main.join(".git")));
            assert!(sb.write.contains(&main.join(".git").join("objects")));
            assert!(sb.write.contains(&main.join(".git").join("refs")));
            if !agora_platform::NARROW_GIT_WRITES {
                // macOS: made if missing, so a branch delete and a commit's ref update can rewrite it.
                assert!(sb.write.contains(&main.join(".git").join("packed-refs")));
                assert!(main.join(".git").join("packed-refs").is_file());
            }
        } else {
            assert!(sb.write.contains(&main.join(".git")));
        }
        if !agora_platform::NARROW_GIT_WRITES {
            assert!(
                sb.read.contains(&PathBuf::from("/home/x/bin")) && sb.read.contains(&"/usr".into())
            );
        }
        assert!(!sb.write.iter().any(|w| w == Path::new("/home/x")));
        assert!(SandboxPolicy::default()
            .profile("k", None, &wt, "agent")
            .is_none());

        // A manifest's request is honoured only for a kind the owner trusts, and only for sane paths.
        // Absolute on every system (a drive letter on Windows).
        let (data, out) = (dir.join("data"), dir.join("out"));
        let needs = agora_adapters::manifest::SandboxNeeds {
            read: vec![
                data.to_string_lossy().into_owned(),
                "relative".into(),
                format!("{}/../etc", dir.display()),
            ],
            write: vec![out.to_string_lossy().into_owned()],
        };
        let untrusted = p.profile("k", Some(&needs), &wt, "agent").unwrap();
        assert!(!untrusted.read.contains(&data));
        let trusting = SandboxPolicy {
            trusted_kinds: vec!["k".into()],
            ..p
        };
        let sb = trusting.profile("k", Some(&needs), &wt, "agent").unwrap();
        assert!(sb.read.contains(&data) && sb.write.contains(&out));
        assert!(!sb.read.iter().any(|r| r == Path::new("relative")
            || r.components().any(|c| c == std::path::Component::ParentDir)));
        assert!(trusting
            .profile("other", Some(&needs), &wt, "agent")
            .unwrap()
            .write
            .iter()
            .all(|w| *w != out));
        let _ = std::fs::remove_dir_all(agent_temp(&wt).unwrap()); // the profile made it (before, every run left one)
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_grant_that_contains_the_control_token_makes_it_reachable() {
        let base = std::fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("agora-adr82-reach-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("home/worktrees/a")).unwrap();
        std::fs::create_dir_all(base.join("home2")).unwrap();
        let tok = base.join("home/control.token");
        let policy = SandboxPolicy {
            level: Level::Worktree,
            control_token: Some(tok.clone()),
            ..SandboxPolicy::default()
        };
        let grant = |read: &[&Path], write: &[&Path]| {
            agora_platform::Sandbox::new(
                read.iter().map(|p| p.to_path_buf()).collect(),
                write.iter().map(|p| p.to_path_buf()).collect(),
            )
        };
        // Outside every grant, also beside it and in a folder of the same name prefix.
        let (wt, home2) = (base.join("home/worktrees/a"), base.join("home2"));
        assert!(!policy.token_reachable(&grant(&[Path::new("/usr")], &[&wt, &home2])));
        // The folder above, the home itself and the file itself, as read or as write grants.
        for g in [base.clone(), base.join("home"), tok.clone()] {
            assert!(policy.token_reachable(&grant(&[&g], &[])), "{g:?}");
            assert!(policy.token_reachable(&grant(&[], &[&g])), "{g:?}");
        }
        // Where a link leads counts too: a grant that is a link to the home.
        #[cfg(unix)]
        {
            let link = base.join("link");
            std::os::unix::fs::symlink(base.join("home"), &link).unwrap();
            assert!(policy.token_reachable(&grant(&[&link], &[])));
        }
        // A node that does not require the token refuses nothing.
        let off = SandboxPolicy::default();
        assert!(!off.token_reachable(&grant(&[Path::new("/")], &[Path::new("/")])));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_link_to_a_missing_place_on_the_way_to_one_of_the_nodes_paths_counts_as_reached() {
        let base = std::fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("agora-1114-dangling-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (home, open) = (base.join("home"), base.join("open"));
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&open).unwrap();
        // `--manifests ~/m/manifests` where `~/m` leads into a granted folder whose target is gone (a reboot cleared `/tmp`): an agent
        // that may write there makes the target and puts manifests in it. Also the protected path itself as such a link.
        let (mlink, self_link) = (home.join("mlink"), home.join("self-link"));
        if agora_platform::symlink(&open.join("later"), &mlink).is_err()
            || agora_platform::symlink(&open.join("gone"), &self_link).is_err()
        {
            let _ = std::fs::remove_dir_all(&base);
            return; // No links on this system.
        }
        let grants = vec![open.clone()];
        assert!(reaches(&mlink.join("manifests"), &grants));
        assert!(reaches(&self_link, &grants));
        // Fail closed: wherever the missing target would be, the place cannot be known.
        assert!(reaches(
            &mlink.join("manifests"),
            &[Path::new("/usr").to_path_buf()]
        ));
        // A missing path with no link on its way is still judged by its nearest existing folder.
        assert!(!reaches(&home.join("missing/manifests"), &grants));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_grant_at_or_above_one_of_the_nodes_paths_makes_it_reachable() {
        let base = std::fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("agora-1114-reach-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (home, data, open) = (base.join("home"), base.join("data"), base.join("open"));
        std::fs::create_dir_all(home.join("worktrees/a")).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(&open).unwrap();
        let policy = SandboxPolicy {
            level: Level::Worktree,
            protect: vec![home.clone(), base.join("missing/deeper/manifests")],
            data_dir: Some(data.clone()),
            ..SandboxPolicy::default()
        };
        let grant = |read: &[&Path], write: &[&Path]| {
            agora_platform::Sandbox::new(
                read.iter().map(|p| p.to_path_buf()).collect(),
                write.iter().map(|p| p.to_path_buf()).collect(),
            )
        };
        let wt = home.join("worktrees/a");
        // Outside every grant; a grant below the node's folder (its own worktree) is the opening the node meant; a path that does not
        // exist yet below no grant is not refused.
        assert_eq!(
            policy.first_protected_reachable(&grant(&[Path::new("/usr"), &open], &[&wt])),
            None
        );
        // The folder above, the node's folder, the data folder (in `data_dir` though not in `protect`), as read or write grants.
        for (g, hit) in [(&base, &home), (&home, &home), (&data, &data)] {
            assert_eq!(
                policy.first_protected_reachable(&grant(&[g], &[])),
                Some(hit.as_path())
            );
            assert_eq!(
                policy.first_protected_reachable(&grant(&[], &[g])),
                Some(hit.as_path())
            );
        }
        // A path that does not exist yet, below a grant.
        assert!(policy
            .first_protected_reachable(&grant(&[&base.join("missing")], &[]))
            .is_some());
        // T86: a write grant below the data folder is refused (it would reach other agents' hooks files); a read grant there is the
        // node's own file for the agent.
        let hooks = data.join("hooks");
        std::fs::create_dir_all(&hooks).unwrap();
        assert_eq!(
            policy.first_protected_reachable(&grant(&[], &[&hooks])),
            Some(data.as_path())
        );
        assert_eq!(
            policy.first_protected_reachable(&grant(&[&hooks.join("a.json")], &[])),
            None
        );
        // A start's own runner folder below `<data>/runner` is the node's grant (#1150); the root itself is not.
        let runner = data.join(crate::runner_folders::ROOT_NAME);
        std::fs::create_dir_all(runner.join("agent-1.0123456789abcdef")).unwrap();
        assert_eq!(
            policy.first_protected_reachable(&grant(
                &[],
                &[&runner.join("agent-1.0123456789abcdef")]
            )),
            None
        );
        assert_eq!(
            policy.first_protected_reachable(&grant(&[], &[&runner])),
            Some(data.as_path())
        );
        // #1146: a read grant spelled outside the data folder that a link leads into it (to a file below it) is refused; the same file
        // named by its own path is the node's opening.
        let into = base.join("into-hooks");
        if agora_platform::symlink(&hooks, &into).is_ok() {
            std::fs::write(hooks.join("a.json"), "{}").unwrap();
            assert_eq!(
                policy.first_protected_reachable(&grant(&[&into.join("a.json")], &[])),
                Some(data.as_path())
            );
            assert_eq!(
                policy.first_protected_reachable(&grant(&[&into], &[])),
                Some(data.as_path())
            );
        }
        // The same for the rest of the node's home (`<home>/link` holds its client key): refused through a link spelled outside; its
        // installed agents and worktrees (`link_ok`) may be reached through a user's link.
        let (keys, agents) = (home.join("link"), home.join("agents/x"));
        std::fs::create_dir_all(&keys).unwrap();
        std::fs::create_dir_all(&agents).unwrap();
        let (to_keys, to_agents, to_wt) = (
            base.join("to-keys"),
            base.join("to-agents"),
            base.join("to-wt"),
        );
        if agora_platform::symlink(&keys, &to_keys).is_ok()
            && agora_platform::symlink(&agents, &to_agents).is_ok()
            && agora_platform::symlink(&wt, &to_wt).is_ok()
        {
            let with_ok = SandboxPolicy {
                link_ok: vec![home.join("agents"), home.join("worktrees")],
                ..policy.clone()
            };
            assert_eq!(
                with_ok.first_protected_reachable(&grant(&[&to_keys], &[])),
                Some(home.as_path())
            );
            assert_eq!(
                with_ok.first_protected_reachable(&grant(&[&to_agents], &[])),
                None
            );
            assert_eq!(
                with_ok.first_protected_reachable(&grant(&[], &[&to_wt])),
                None
            );
            // Without the node saying so, an installed agent reached through a link is refused like the rest.
            assert_eq!(
                policy.first_protected_reachable(&grant(&[&to_agents], &[])),
                Some(home.as_path())
            );
        }
        // Where links lead counts: a grant that is a link to the node's folder, and a data folder that is a link into a grant.
        let link = base.join("link");
        let linked_data = base.join("linked-data");
        if agora_platform::symlink(&home, &link).is_ok()
            && agora_platform::symlink(&open.join("d"), &linked_data).is_ok()
        {
            std::fs::create_dir_all(open.join("d")).unwrap();
            assert!(policy
                .first_protected_reachable(&grant(&[&link], &[]))
                .is_some());
            let linked = SandboxPolicy {
                protect: vec![linked_data.clone()],
                data_dir: None,
                ..policy.clone()
            };
            assert_eq!(
                linked.first_protected_reachable(&grant(&[&open], &[])),
                Some(linked_data.as_path())
            );
        }
        // Only where the system cannot keep them closed itself, and only when agents are confined.
        let wide = grant(&[&base], &[]);
        assert_eq!(
            policy.protected_reachable(&wide).is_some(),
            agora_platform::PROTECTED_PATHS_BY_REFUSAL
        );
        let off = SandboxPolicy {
            level: Level::Off,
            ..policy.clone()
        };
        assert_eq!(off.protected_reachable(&wide), None);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn socket_variables_are_scrubbed_unless_the_owner_names_them() {
        let mut p = SandboxPolicy::default();
        for n in [
            "SSH_AUTH_SOCK",
            "GPG_AGENT_INFO",
            "DBUS_SESSION_BUS_ADDRESS",
            "DOCKER_HOST",
            "TMUX",
            "TMUX_PANE",
        ] {
            assert!(p.scrubbed_env().iter().any(|s| s == n), "{n}");
        }
        p.pass_env = parse_pass_env("SSH_AUTH_SOCK, DOCKER_HOST");
        let left = p.scrubbed_env();
        assert!(!left
            .iter()
            .any(|s| s == "SSH_AUTH_SOCK" || s == "DOCKER_HOST"));
        assert!(left.iter().any(|s| s == "TMUX"));
    }

    #[test]
    fn a_malformed_pass_env_passes_nothing() {
        assert_eq!(parse_pass_env("A_B, c1"), ["A_B", "c1"]);
        assert!(parse_pass_env("").is_empty());
        for bad in [
            "SSH_AUTH_SOCK=/tmp/x",
            "SSH_*",
            "1ABC",
            "A B",
            "SSH_AUTH_SOCK, ",
            "OK, $HOME",
            "OK,é",
        ] {
            let got = parse_pass_env(bad);
            // A trailing comma is not malformed; every other bad entry empties the whole list.
            if bad == "SSH_AUTH_SOCK, " {
                assert_eq!(got, ["SSH_AUTH_SOCK"]);
            } else {
                assert!(got.is_empty(), "{bad}: {got:?}");
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn an_owner_socket_that_leads_into_the_nodes_folder_through_a_link_is_dropped() {
        let dir = std::env::temp_dir().join(format!("agora-sock-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (home, wt) = (dir.join("home"), dir.join("wt"));
        std::fs::create_dir_all(home.join("m")).unwrap();
        std::fs::create_dir_all(&wt).unwrap();
        std::os::unix::fs::symlink(&home, dir.join("alias")).unwrap();
        let p = SandboxPolicy {
            level: Level::Worktree,
            protect: vec![home.clone()],
            sockets: vec![
                dir.join("alias/m/agent.1"),
                home.join("m/agent.1"),
                dir.join("ok.sock"),
            ],
            ..Default::default()
        };
        let sb = p.profile("k", None, &wt, "/bin/sh").unwrap();
        assert!(sb.sockets.contains(&dir.join("ok.sock")));
        assert!(
            !sb.sockets.iter().any(|s| s.ends_with("agent.1")),
            "{:?}",
            sb.sockets
        );
        let _ = std::fs::remove_dir_all(agent_temp(&wt).unwrap()); // the profile made it (before, every run left one)
        let _ = std::fs::remove_dir_all(dir);
    }

    /// agora-86's review of the bare-program folder: a program found inside the node's own folder (its home, its data), in a folder
    /// that holds the node's folder, or in a secret folder of the home, does not get that folder opened; one elsewhere does.
    #[test]
    fn a_program_folder_holding_or_inside_the_nodes_paths_or_a_secret_folder_is_not_opened() {
        let root = std::env::temp_dir().join(format!("agora-sb-progdir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (node_home, person, tools) =
            (root.join("node"), root.join("person"), root.join("tools"));
        for d in [
            node_home.join("agents/bin"),
            node_home.join("data"),
            person.join(".ssh"),
            tools.clone(),
        ] {
            std::fs::create_dir_all(&d).unwrap();
        }
        let p = SandboxPolicy {
            level: Level::Worktree,
            protect: vec![node_home.clone()],
            data_dir: Some(node_home.join("data")),
            ..Default::default()
        };
        let home = Some(person.as_path());
        // Inside the node's home: refused (a PATH entry into the node's own folder).
        assert_eq!(
            p.program_folder_opened(&node_home.join("agents/bin/tool.exe"), home),
            None
        );
        assert_eq!(
            p.program_folder_opened(&node_home.join("data/tool.exe"), home),
            None
        );
        // A folder that holds the node's home: refused.
        assert_eq!(p.program_folder_opened(&root.join("tool.exe"), home), None);
        // A secret folder of the person's home: refused; the home itself too.
        assert_eq!(
            p.program_folder_opened(&person.join(".ssh/tool.exe"), home),
            None
        );
        assert_eq!(
            p.program_folder_opened(&person.join("tool.exe"), home),
            None
        );
        // A folder that holds a secret folder (`~/.config` holds `~/.config/gh`), and one inside it: refused.
        std::fs::create_dir_all(person.join(".config").join("gh")).unwrap();
        assert_eq!(
            p.program_folder_opened(&person.join(".config").join("tool.exe"), home),
            None
        );
        assert_eq!(
            p.program_folder_opened(&person.join(".config").join("gh").join("tool.exe"), home),
            None
        );
        // A profile data root or the folder above it: refused; a program folder inside one is opened.
        let npm = person.join("AppData").join("Roaming").join("npm");
        std::fs::create_dir_all(&npm).unwrap();
        assert_eq!(
            p.program_folder_opened(
                &person.join("AppData").join("Roaming").join("tool.exe"),
                home
            ),
            None
        );
        assert_eq!(
            p.program_folder_opened(&person.join("AppData").join("tool.exe"), home),
            None
        );
        assert_eq!(
            p.program_folder_opened(&npm.join("tool.exe"), home),
            Some(npm.clone())
        );
        // The system's temp folder, and a folder inside another agent's private temp folder: refused.
        let temp = std::env::temp_dir();
        assert_eq!(p.program_folder_opened(&temp.join("tool.exe"), home), None);
        let legacy = temp.join(format!("agora-agent-other-{}", std::process::id()));
        let current = temp.join(format!("a{:07x}", std::process::id() & 0x0fff_ffff));
        for other in [legacy, current] {
            std::fs::create_dir_all(&other).unwrap();
            assert_eq!(p.program_folder_opened(&other.join("tool.exe"), home), None);
            let _ = std::fs::remove_dir_all(&other);
        }
        // Elsewhere: opened.
        assert_eq!(
            p.program_folder_opened(&tools.join("tool.exe"), home),
            Some(tools.clone())
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Follow-ups, t-598: an agent's private temp folder is made private from its creation; one that is there already (another agent in
    /// the same worktree) is used as it is, its permissions untouched; a file or a link at its place is not given to the agent.
    #[test]
    fn an_agent_temp_folder_is_made_private_and_an_existing_one_is_left_as_it_is() {
        let root = std::env::temp_dir().join(format!("agora-sb-temp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let fresh = root.join("fresh");
        assert!(make_agent_temp(&fresh) && fresh.is_dir());
        let file = root.join("file");
        std::fs::write(&file, "x").unwrap();
        assert!(!make_agent_temp(&file));
        let existing = root.join("existing");
        std::fs::create_dir_all(&existing).unwrap();
        #[cfg(windows)]
        let acl = |p: &Path| {
            let out = std::process::Command::new("icacls")
                .arg(p)
                .output()
                .unwrap();
            String::from_utf8_lossy(&out.stdout).into_owned()
        };
        #[cfg(windows)]
        {
            // What a running agent was given there (here: an entry for `Everyone`) stays.
            let out = std::process::Command::new("icacls")
                .arg(&existing)
                .args(["/grant", "*S-1-1-0:(RX)"])
                .output()
                .unwrap();
            assert!(out.status.success());
            assert!(acl(&fresh).lines().all(|l| !l.contains("(I)")));
        }
        assert!(make_agent_temp(&existing));
        #[cfg(windows)]
        {
            assert!(acl(&existing).contains("Everyone"), "{}", acl(&existing));
            let link = root.join("link");
            let made = std::process::Command::new("cmd")
                .args(["/c", "mklink", "/J"])
                .arg(&link)
                .arg(&existing)
                .output()
                .unwrap();
            assert!(made.status.success(), "{made:?}");
            assert!(!make_agent_temp(&link));
        }
        let _ = std::process::Command::new("cmd")
            .args(["/c", "rmdir", "/s", "/q"])
            .arg(&root)
            .output();
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Follow-ups, "Windows confinement with real agents": a program named by bare name gets the folder it starts from opened, as one
    /// named by path does, but never the person's home or a folder above it. Only where the platform names that file (Windows).
    #[test]
    fn a_bare_program_name_opens_its_folder_never_the_home_or_above() {
        let p = SandboxPolicy {
            level: Level::Worktree,
            ..Default::default()
        };
        let Some(file) = agora_platform::program_file("cmd", None) else {
            assert_eq!(p.bare_program_dir("cmd", None), None);
            return;
        };
        let dir = file.parent().unwrap().to_path_buf();
        assert_eq!(p.bare_program_dir("cmd", None), Some(dir.clone()));
        assert_eq!(
            p.bare_program_dir("cmd", Some(&dir.join("me"))),
            None,
            "a home below it"
        );
        assert_eq!(
            p.bare_program_dir("cmd", Some(&dir)),
            None,
            "the home itself"
        );
        assert_eq!(
            p.bare_program_dir("definitely-not-installed-xyz", None),
            None
        );
        let wt = std::env::temp_dir().join(format!("agora-sb-bare-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&wt);
        // On itself and its direct files only, never as a tree (npm's global folder holds every global package).
        let sb = p.profile("k", None, &wt, "cmd").unwrap();
        assert!(sb.read_here.contains(&dir) && !sb.read.contains(&dir));
        let _ = std::fs::remove_dir_all(agent_temp(&wt).unwrap()); // the profile made it (before, every run left one)
        let _ = std::fs::remove_dir_all(&wt);
    }

    #[test]
    fn root_program_parent_is_not_added_to_sandbox_read() {
        let wt = std::env::temp_dir().join(format!("agora-sb-root-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&wt);
        let p = SandboxPolicy {
            level: Level::Worktree,
            ..Default::default()
        };
        let sb = p.profile("k", None, &wt, "/agent").unwrap();
        assert!(!sb.read.contains(&PathBuf::from("/")));
        let ctrl = p.profile("k", None, &wt, "/usr/local/bin/agent").unwrap();
        assert!(ctrl.read.contains(&PathBuf::from("/usr/local/bin")));
        let _ = std::fs::remove_dir_all(agent_temp(&wt).unwrap()); // the profile made it (before, every run left one)
        let _ = std::fs::remove_dir_all(&wt);
    }

    #[cfg(unix)]
    #[test]
    fn an_install_folder_that_leads_to_a_secret_one_is_not_searched() {
        let home = std::env::temp_dir().join(format!("agora-install-dir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join(".ssh")).unwrap();
        std::fs::create_dir_all(home.join(".tool/bin")).unwrap();
        std::os::unix::fs::symlink(home.join(".ssh"), home.join("link")).unwrap();
        assert!(!install_dir_refused(&home.join(".tool/bin"), &home, &[]));
        // A link to the secret folder, the secret folder itself, and the home that holds them all.
        assert!(install_dir_refused(&home.join("link"), &home, &[]));
        assert!(install_dir_refused(&home.join(".ssh"), &home, &[]));
        assert!(install_dir_refused(&home, &home, &[]));
        let _ = std::fs::remove_dir_all(&home);
    }

    /// The follow-up of #1262's review: an install folder is never searched when it is one of the node's own paths, lies inside one, or
    /// holds one, judged where it really leads (a link from `~/.tool/bin` to the node's data), as a program's folder is
    /// (`program_folder_opened`); an unrelated folder is kept. No link needed for the direct cases, so they run everywhere.
    #[test]
    fn an_install_folder_in_or_around_the_nodes_own_paths_is_not_searched() {
        let root = std::env::temp_dir().join(format!("agora-install-node-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (home, agora) = (root.join("home"), root.join("home/agora-home"));
        let (data, token) = (agora.join("data"), root.join("run/token"));
        for d in [
            &data,
            &home.join(".tool/bin"),
            &token.parent().unwrap().to_path_buf(),
        ] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(&token, b"t").unwrap();
        let node = SandboxPolicy {
            protect: vec![agora.clone()],
            data_dir: Some(data.clone()),
            control_token: Some(token.clone()),
            ..Default::default()
        }
        .node_paths();
        let why = |d: &Path| install_dir_refusal(d, &home, &node);
        assert_eq!(
            why(&home.join(".tool/bin")),
            None,
            "an unrelated folder is kept"
        );
        assert_eq!(why(&data), Some("node"), "the node's data itself");
        assert_eq!(why(&data.join("bin")), Some("node"), "a folder inside it");
        assert_eq!(
            why(&agora),
            Some("node"),
            "the node's home, which holds the data"
        );
        assert_eq!(
            why(&root.join("run")),
            Some("node"),
            "a folder that holds the control token"
        );
        assert_eq!(
            why(&home.join(".ssh")),
            Some("secret"),
            "the secret-folder reason stays"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn an_install_folder_that_links_into_the_nodes_data_is_not_searched() {
        let root = std::env::temp_dir().join(format!("agora-install-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (home, data) = (root.join("home"), root.join("agora/data"));
        std::fs::create_dir_all(home.join(".tool")).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        std::os::unix::fs::symlink(&data, home.join(".tool/bin")).unwrap();
        let node = SandboxPolicy {
            data_dir: Some(data.clone()),
            ..Default::default()
        }
        .node_paths();
        assert_eq!(
            install_dir_refusal(&home.join(".tool/bin"), &home, &node),
            Some("node")
        );
        assert!(install_dir_refused(&home.join(".tool/bin"), &home, &node));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn forged_in_worktree_git_dir_with_symlinked_objects_is_rejected() {
        let root = std::env::temp_dir().join(format!("agora-forged-git-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let wt = root.join("wt");
        let victim = root.join("victim");
        let forged_common = wt.join(".forged_common");
        let admin = forged_common.join("worktrees/mine");
        std::fs::create_dir_all(&admin).unwrap();
        std::fs::create_dir_all(&victim).unwrap();
        std::fs::write(forged_common.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        std::os::unix::fs::symlink(&victim, forged_common.join("objects")).unwrap();
        std::fs::create_dir_all(forged_common.join("refs")).unwrap();
        std::fs::write(wt.join(".git"), "gitdir: .forged_common/worktrees/mine\n").unwrap();
        std::fs::write(
            admin.join("gitdir"),
            format!("{}\n", wt.join(".git").display()),
        )
        .unwrap();

        assert_eq!(git_dirs(&wt), None);
        let policy = SandboxPolicy {
            level: Level::Worktree,
            ..Default::default()
        };
        let sb = policy.profile("k", None, &wt, "/usr/bin/env").unwrap();
        assert!(
            !sb.write.iter().any(|p| canonical(p) == canonical(&victim)),
            "forged gitdir symlink must not enter Sandbox::write"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn runner_dotdot_traversal_into_data_dir_is_caught_by_protected_reachable() {
        let root = std::env::temp_dir().join(format!("agora-runner-dotdot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let data = root.join("data");
        std::fs::create_dir_all(data.join(crate::runner_folders::ROOT_NAME)).unwrap();
        std::fs::create_dir_all(data.join("hooks")).unwrap();
        let policy = SandboxPolicy {
            level: Level::Worktree,
            data_dir: Some(data.clone()),
            ..Default::default()
        };
        let traversal = data
            .join(crate::runner_folders::ROOT_NAME)
            .join("..")
            .join("hooks");
        let sb = agora_platform::Sandbox {
            write: vec![traversal],
            ..Default::default()
        };
        assert_eq!(
            policy.first_protected_reachable(&sb),
            Some(data.as_path()),
            "runner/../hooks must not bypass protected_reachable"
        );
        let legit = data
            .join(crate::runner_folders::ROOT_NAME)
            .join("agent.1234");
        let sb_ok = agora_platform::Sandbox {
            write: vec![legit],
            ..Default::default()
        };
        assert_eq!(policy.first_protected_reachable(&sb_ok), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn path_qualified_program_parent_cannot_open_filesystem_root() {
        let root = std::env::temp_dir().join(format!("agora-prog-root-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let wt = root.join("wt");
        std::fs::create_dir_all(&wt).unwrap();
        let policy = SandboxPolicy {
            level: Level::Worktree,
            ..Default::default()
        };
        let sb = policy.profile("k", None, &wt, "/tmp/../agent").unwrap();
        assert!(
            !sb.read.iter().any(|p| canonical(p) == Path::new("/")),
            "path-qualified /tmp/../agent must never open / in Sandbox::read: {:?}",
            sb.read
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
