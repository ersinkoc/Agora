//! ADR-0171 (t-5890 step 2): a new folder and a repository clone, made by the node from the Start an agent dialog.
//!
//! - `FolderCreate`: one new folder `name` inside the folder `parent`. The parent is the folder its handle really holds (a link swapped
//!   in between cannot move it), never one of the node's own folders; the name is one plain component; an existing name is refused,
//!   never reused.
//! - `RepoClone`: the node runs `git clone` itself, with the machine's own credentials, into `parent`/`name`. Only network addresses
//!   (`https://`, `ssh://`, scp-like `user@host:path`, GitHub's `owner/repo`), checked here before git sees them; git runs with every
//!   other protocol off (submodules included), no prompt, no input, the node's environment without `AGORA_*`, in its own process tree,
//!   at most [`RUN_LIMIT`], and can be cancelled. Progress lines go out bounded, without credentials, at most two a second; the outcome
//!   is the event `RepoCloneFinished`, the audit, with the address without credentials. git clones into a private folder of the node's
//!   own (t-6112), never by a path inside the project: a folder above the target swapped for a link while git runs cannot move where it
//!   writes. Only after a clean exit does the node move what git cloned into the target folder it made (or was given empty) and holds
//!   open, through the handles; on a failure the staging is removed and the project is left as it was.
//!
//! Who may: the routed commands arrive here only after a trusted device's signature was verified where the hub's command entered
//! (`grants::folder_action`); the local socket is the owner. The machine's policy (`files.folder_create`, `git.clone`) can switch each off.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::io::Read;
use std::net::Ipv6Addr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use agora_protocol::v1::{self, event::Body};
use agora_protocol::{Error, ErrorCode};

/// The capabilities a node offers while its policy allows each.
pub const FOLDER_CAPABILITY: &str = agora_protocol::handshake::FILES_FOLDER_CREATE_V1;
pub const CLONE_CAPABILITY: &str = agora_protocol::handshake::GIT_CLONE_V1;
/// Longest a clone may run before its whole tree is ended (ADR-0171 open question 2).
pub const RUN_LIMIT: Duration = Duration::from_secs(30 * 60);
/// Longest progress line sent, in bytes (cut on a character boundary).
pub const MAX_LINE: usize = 200;
/// Least time between two progress lines sent for one clone (two a second).
pub const LINE_GAP: Duration = Duration::from_millis(500);
/// Most clones one node runs at once.
pub const MAX_RUNNING: usize = 8;
/// Longest address, branch or folder name taken, in bytes.
const MAX_ADDRESS: usize = 2048;
const MAX_NAME: usize = 255;
const MAX_BRANCH: usize = 255;
/// Longest stretch of output without a line end that is kept before it is cut.
const MAX_PENDING: usize = 4096;
/// The folder below the node's data folder where a running clone's marker lives.
const MARKERS: &str = "clones";
/// The node's own private folder below its data folder where git clones before the result is moved into its target (t-6112), one
/// folder per clone id. A confined agent cannot write the node's data folder, so nothing it does reaches where git writes.
const STAGING: &str = "clone-staging";

/// Why an address is not cloned from (`git.clone_address`'s `reason`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressRefusal {
    Empty,
    Scheme,
    Option,
    Userinfo,
    Local,
}

impl AddressRefusal {
    pub fn word(self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::Scheme => "scheme",
            Self::Option => "option",
            Self::Userinfo => "userinfo",
            Self::Local => "local",
        }
    }
}

/// An address the node clones from, as it gives it to git.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    /// What git is given; never carries a password or an https user (those are refused).
    pub url: String,
    /// The host, for `git.clone_auth`.
    pub host: String,
    /// The repository's name: the last path part without `.git` (the default folder name).
    pub repo: String,
}

/// Parses what the person typed (ADR-0171 decision 2). Accepted: `https://host[:port]/path`, `ssh://[user@]host[:port]/path`, scp-like
/// `[user@]host:path` (an IPv6 host in brackets) and GitHub's `owner/repo` (`https://github.com/owner/repo.git`). Refused: an empty
/// address, one starting with `-`
/// (an option), a password or an https user (a token is a credential), `file://`, a local path, a transport helper (`ext::`, `fd::`)
/// and every other scheme.
pub fn parse_address(input: &str) -> Result<Address, AddressRefusal> {
    let a = input.trim();
    if a.is_empty() {
        return Err(AddressRefusal::Empty);
    }
    if a.starts_with('-') {
        return Err(AddressRefusal::Option);
    }
    if a.len() > MAX_ADDRESS || a.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(AddressRefusal::Scheme);
    }
    let lower = a.to_ascii_lowercase();
    if lower.starts_with("file:")
        || a.starts_with('/')
        || a.starts_with('\\')
        || a.starts_with('.')
        || a.starts_with('~')
        || windows_drive(a)
    {
        return Err(AddressRefusal::Local);
    }
    for (scheme, user_allowed) in [("https://", false), ("ssh://", true)] {
        if let Some(rest) = lower.strip_prefix(scheme) {
            let rest = &a[a.len() - rest.len()..];
            return url_form(scheme, rest, user_allowed);
        }
    }
    // A transport helper (`ext::sh -c …`, `fd::3`), any other scheme, or anything git would read as one. The `::` in a
    // bracketed IPv6 host is not a helper: its separator is the colon after the closing bracket.
    if a.contains("://") {
        return Err(AddressRefusal::Scheme);
    }
    let colon = scp_colon(a);
    if a.contains("::") && colon.is_none() {
        return Err(AddressRefusal::Scheme);
    }
    // git's own rule: a colon before any slash makes it scp-like; otherwise it is a path (or GitHub's short form here).
    match (colon, a.find('/')) {
        (Some(colon), slash) if slash.is_none_or(|s| colon < s) => scp_form(a, colon),
        (None, Some(_)) => github_form(a),
        _ => Err(AddressRefusal::Scheme),
    }
}

fn windows_drive(a: &str) -> bool {
    let b = a.as_bytes();
    b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':'
}

/// The colon that separates a scp-like authority from its path. A bracketed IPv6 host holds colons of its own: its separator is
/// the one after `]`. An unbracketed `::` is a transport helper, not a host, and has none.
fn scp_colon(a: &str) -> Option<usize> {
    if let Some(open) = a.find('[') {
        if open == 0 || (a.as_bytes()[open - 1] == b'@' && !a[..open - 1].contains(':')) {
            let after = open + a[open..].find(']')? + 1;
            return (a.as_bytes().get(after) == Some(&b':')).then_some(after);
        }
    }
    if a.contains("::") {
        return None;
    }
    a.find(':')
}

/// `https://` or `ssh://` followed by `[user@]host[:port]/path`.
fn url_form(scheme: &str, rest: &str, user_allowed: bool) -> Result<Address, AddressRefusal> {
    let (authority, path) = rest.split_once('/').ok_or(AddressRefusal::Scheme)?;
    let host_port = match authority.rsplit_once('@') {
        Some((user, host)) => {
            if user.contains(':') || !user_allowed {
                return Err(AddressRefusal::Userinfo);
            }
            if !plain_user(user) {
                return Err(AddressRefusal::Scheme);
            }
            host
        }
        None => authority,
    };
    let host = match host_port.rsplit_once(':') {
        Some((h, port)) if !h.starts_with('[') || h.ends_with(']') => {
            if port.is_empty()
                || port.len() > 5
                || !port.bytes().all(|b| b.is_ascii_digit())
                || !port.parse::<u16>().is_ok_and(|p| p != 0)
            {
                return Err(AddressRefusal::Scheme);
            }
            h
        }
        _ => host_port,
    };
    if !plain_host(host) || !plain_path(path) {
        return Err(AddressRefusal::Scheme);
    }
    Ok(Address {
        url: format!("{scheme}{rest}"),
        host: host.to_ascii_lowercase(),
        repo: repo_name(path),
    })
}

/// scp-like `[user@]host:path`.
fn scp_form(a: &str, colon: usize) -> Result<Address, AddressRefusal> {
    let (authority, path) = (&a[..colon], &a[colon + 1..]);
    let host = match authority.rsplit_once('@') {
        Some((user, host)) => {
            if !plain_user(user) {
                return Err(AddressRefusal::Scheme);
            }
            host
        }
        None => authority,
    };
    if !plain_host(host) || !plain_path(path) {
        return Err(AddressRefusal::Scheme);
    }
    Ok(Address {
        url: a.to_string(),
        host: host.to_ascii_lowercase(),
        repo: repo_name(path),
    })
}

/// GitHub's short form `owner/repo` (ADR-0171 open question 1).
fn github_form(a: &str) -> Result<Address, AddressRefusal> {
    let (owner, repo) = a.split_once('/').ok_or(AddressRefusal::Scheme)?;
    let repo = repo.strip_suffix(".git").unwrap_or(repo);
    let word = |w: &str| {
        !w.is_empty()
            && w.len() <= 100
            && !w.starts_with(['-', '.'])
            && w.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    };
    if !word(owner) || !word(repo) {
        return Err(AddressRefusal::Scheme);
    }
    Ok(Address {
        url: format!("https://github.com/{owner}/{repo}.git"),
        host: "github.com".into(),
        repo: repo.to_string(),
    })
}

/// A user name with no second meaning: letters, digits, `._-`, not starting with `-`.
fn plain_user(u: &str) -> bool {
    !u.is_empty()
        && !u.starts_with('-')
        && u.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// A host name or address: letters, digits, `.-`, or a bracketed IPv6 address; never starting with `-` (ssh would read an option).
fn plain_host(h: &str) -> bool {
    if let Some(inner) = h.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
        return inner.parse::<Ipv6Addr>().is_ok();
    }
    h.len() > 1
        && h.len() <= 253
        && h.bytes().next().is_some_and(|b| b.is_ascii_alphanumeric())
        && h.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
}

/// A repository path: not empty, not starting with `-`, no `\`, `?` or `#` and no control character (checked before).
fn plain_path(p: &str) -> bool {
    let p = p.trim_start_matches('/');
    // No query and no fragment: nothing a repository path needs, and where a token typed into an address would hide (F2, T133).
    !p.is_empty() && !p.starts_with('-') && !p.contains(['\\', '?', '#'])
}

/// The last path part without a trailing `/` or `.git`.
fn repo_name(path: &str) -> String {
    let last = path.trim_end_matches('/').rsplit('/').next().unwrap_or("");
    last.strip_suffix(".git").unwrap_or(last).to_string()
}

/// Why a name is not one new folder (`files.folder_name`'s `reason`), or `None` when it is one.
pub fn folder_name_refusal(name: &str) -> Option<&'static str> {
    if name.is_empty() {
        Some("empty")
    } else if name.len() > MAX_NAME {
        Some("too_long")
    } else if name.contains(['/', '\\']) {
        Some("separator")
    } else if name == "." || name == ".." {
        Some("dot")
    } else if name.eq_ignore_ascii_case(".git") || name.eq_ignore_ascii_case("git~1") {
        // Git's own directory (a volume that ignores case opens `.GIT`; `GIT~1` is its short name on NTFS): a clone's content that
        // holds `HEAD` and `config` would make the folder a git directory its parent's git reads (evidence audit F1, T133).
        Some("refused")
    } else if name.chars().any(char::is_control)
        || !agora_platform::valid_component(OsStr::new(name))
    {
        Some("refused")
    } else {
        None
    }
}

fn name_error(name: &str, reason: &str) -> Error {
    Error::new(ErrorCode::FilesFolderName)
        .with("name", name.chars().take(64).collect::<String>().as_str())
        .with("reason", reason)
}

fn address_error(r: AddressRefusal) -> Error {
    Error::new(ErrorCode::GitCloneAddress).with("reason", r.word())
}

/// A branch git takes as a name, not an option or a range: not starting with `-`, no space, control character, `..`, `~^:?*[\`.
fn plain_branch(b: &str) -> bool {
    !b.is_empty()
        && b.len() <= MAX_BRANCH
        && !b.starts_with(['-', '/', '.'])
        && !b.ends_with(['/', '.'])
        && !b.contains("..")
        && !b.contains("@{")
        && !b
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || "~^:?*[\\".contains(c))
}

/// Progress text as it is sent: credentials removed from any `scheme://user:pass@` in it, control characters dropped, at most
/// [`MAX_LINE`] bytes cut on a character boundary.
pub fn clean_line(text: &str) -> String {
    let mut out = String::with_capacity(text.len().min(MAX_LINE * 2));
    let mut rest = text;
    while let Some(i) = rest.find("://") {
        let (head, tail) = rest.split_at(i + 3);
        out.push_str(head);
        let end = tail
            .find(|c: char| c == '/' || c.is_whitespace() || c == '\'' || c == '"')
            .unwrap_or(tail.len());
        let authority = &tail[..end];
        out.push_str(
            authority
                .rsplit_once('@')
                .map_or(authority, |(_, host)| host),
        );
        rest = &tail[end..];
    }
    out.push_str(rest);
    let mut clean: String = out
        .chars()
        .filter(|c| *c == '\t' || !c.is_control())
        .collect();
    if clean.len() > MAX_LINE {
        let mut end = MAX_LINE;
        while !clean.is_char_boundary(end) {
            end -= 1;
        }
        clean.truncate(end);
    }
    clean
}

/// The first `NN%` in a progress line, 0 to 100.
pub fn percent(line: &str) -> u32 {
    line.split_whitespace()
        .find_map(|w| w.strip_suffix('%').and_then(|n| n.parse::<u32>().ok()))
        .map_or(0, |n| n.min(100))
}

/// Whether git's last words say the host refused the machine's credentials or it had none (`git.clone_auth`).
pub fn says_auth(lines: &[String]) -> bool {
    const SIGNS: [&str; 6] = [
        "authentication failed",
        "could not read username",
        "could not read password",
        "permission denied (publickey",
        "terminal prompts disabled",
        "host key verification failed",
    ];
    lines.iter().any(|l| {
        let l = l.to_ascii_lowercase();
        SIGNS.iter().any(|s| l.contains(s))
    })
}

pub type OutputFn = dyn Fn(v1::RepoCloneProgress) + Send + Sync;
pub type FinishedFn = dyn Fn(&v1::RepoCloneFinished) + Send + Sync;
pub type GitFn = dyn Fn() -> Option<PathBuf> + Send + Sync;

/// Whether this machine offers new folders now (`files.folder_create`, read again at each dial). `None` (no data folder): not offered.
pub fn folders_offered_for(data: Option<&Path>) -> bool {
    data.is_some_and(|d| {
        !crate::daemon::read_policy(&d.join(crate::daemon::POLICY_FILE)).folder_create_off
    })
}

/// Whether this machine offers clones now (`git.clone`, read again at each dial). `None` (no data folder): not offered.
pub fn clones_offered_for(data: Option<&Path>) -> bool {
    data.is_some_and(|d| {
        !crate::daemon::read_policy(&d.join(crate::daemon::POLICY_FILE)).git_clone_off
    })
}

/// The node's own folders a new folder or a clone never goes into (ADR-0052's refusals, as a folder listing keeps them out of sight).
#[derive(Debug, Clone, Default)]
pub struct Protected {
    pub home: Option<PathBuf>,
    pub node_home: PathBuf,
    pub worktree_root: PathBuf,
}

/// The new folders and clones of one node.
pub struct Clones {
    node_id: String,
    data_dir: PathBuf,
    /// The node's policy file, read again at each command. `None` (tests): `folders_off` / `clones_off` decide.
    policy: Option<PathBuf>,
    folders_off: bool,
    clones_off: bool,
    protected: Protected,
    events: Option<Arc<crate::daemon::EventSink>>,
    git: Arc<GitFn>,
    output: Arc<OutputFn>,
    finished: Arc<FinishedFn>,
    run_limit: Duration,
    runs: AtomicU64,
    running: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
    opened: Option<Arc<OpenedFn>>,
}

/// ADR-0171 decision 5 (t-5890 step 3): judges the folder a request's parent really is once the node has it open, by the request's
/// signer ([`crate::grants::Grants::opened_folder_allowed`]).
pub type OpenedFn =
    dyn Fn(Option<&v1::DirectoryAuthorization>, &Path) -> Result<(), Error> + Send + Sync;

impl Clones {
    pub fn new(
        node_id: String,
        data_dir: PathBuf,
        protected: Protected,
        events: Option<Arc<crate::daemon::EventSink>>,
    ) -> Self {
        Self {
            node_id,
            data_dir,
            policy: None,
            folders_off: false,
            clones_off: false,
            protected,
            events,
            git: Arc::new(|| {
                if agora_platform::git_is_stand_in() {
                    return None;
                }
                crate::doctor::locate("git")
            }),
            output: Arc::new(|_| {}),
            finished: Arc::new(|_| {}),
            run_limit: RUN_LIMIT,
            runs: AtomicU64::new(0),
            running: Arc::new(Mutex::new(HashMap::new())),
            opened: None,
        }
    }

    /// ADR-0171 decision 5 (t-5890 step 3): the second look at an opened parent for a device limited to some projects. Without it
    /// (tests, a node with no grants) every opened parent passes, as the local socket's do.
    #[must_use]
    pub fn with_opened_check(mut self, check: Arc<OpenedFn>) -> Self {
        self.opened = Some(check);
        self
    }

    /// The parent as its handle holds it now, judged by the request's signer.
    fn opened_allowed(
        &self,
        dir: &agora_platform::ConfinedDir,
        authorization: Option<&v1::DirectoryAuthorization>,
    ) -> Result<(), Error> {
        let Some(check) = &self.opened else {
            return Ok(());
        };
        let real = dir
            .real_path()
            .map_err(|_| Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "parent"))?;
        check(authorization, &real)
    }

    /// Reads `files.folder_create` and `git.clone` from the node's policy file at each command.
    #[must_use]
    pub fn with_policy_file(mut self, path: PathBuf) -> Self {
        self.policy = Some(path);
        self
    }

    /// Where each progress line goes (the uplink, once the hub agrees on the capability; none until then).
    #[must_use]
    pub fn with_output(mut self, output: Arc<OutputFn>) -> Self {
        self.output = output;
        self
    }

    /// Also told each outcome as it is recorded (tests; the event is what the hub gets).
    #[must_use]
    pub fn with_finished(mut self, finished: Arc<FinishedFn>) -> Self {
        self.finished = finished;
        self
    }

    /// Tests: switched off as by the policy, without a policy file.
    #[must_use]
    pub fn with_off(mut self, folders_off: bool, clones_off: bool) -> Self {
        self.folders_off = folders_off;
        self.clones_off = clones_off;
        self
    }

    /// Tests: the git program and the run's time limit.
    #[must_use]
    pub fn with_git(mut self, git: Arc<GitFn>, run_limit: Duration) -> Self {
        self.git = git;
        self.run_limit = run_limit;
        self
    }

    fn off(&self) -> (bool, bool) {
        self.policy
            .as_deref()
            .map_or((self.folders_off, self.clones_off), |p| {
                let p = crate::daemon::read_policy(p);
                (p.folder_create_off, p.git_clone_off)
            })
    }

    fn policy_denied(&self, rule: &str) -> Error {
        Error::new(ErrorCode::NodePolicyDenied)
            .with("rule", rule)
            .with("node_id", self.node_id.as_str())
    }

    /// The parent folder as its open handle really holds it: absolute, canonical, a folder, never one of the node's own. `exact`
    /// (a request routed through the hub, t-5890 step 3): it must also be spelled as its real path, so no link and no `..` on the way,
    /// as a start's folder must (the hub judged that spelling against the person's projects; a link inside a project that leads out
    /// of it is refused here for every device, one the node does not limit included).
    fn parent(
        &self,
        requested: &str,
        exact: bool,
    ) -> Result<(agora_platform::ConfinedDir, PathBuf), Error> {
        let invalid = || Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "parent");
        if requested.is_empty() || requested.len() > 4096 || requested.contains('\0') {
            return Err(invalid());
        }
        let asked = PathBuf::from(requested);
        if !asked.is_absolute() {
            return Err(invalid());
        }
        let real = std::fs::canonicalize(&asked).map_err(|_| invalid())?;
        let dir = agora_platform::ConfinedDir::open_root(&real).map_err(|_| invalid())?;
        if dir.real_path().map_err(|_| invalid())? != real {
            return Err(invalid());
        }
        if exact && asked != agora_platform::plain_spelling(real.clone()) {
            return Err(invalid());
        }
        self.not_protected(&real)?;
        Ok((dir, real))
    }

    fn not_protected(&self, path: &Path) -> Result<(), Error> {
        let p = &self.protected;
        if crate::sandbox::private_folder(path, p.home.as_deref(), &p.node_home, &p.worktree_root) {
            return Err(
                Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "directory.protected")
            );
        }
        Ok(())
    }

    /// `FolderCreate`: one new folder, never an existing one. Answers its canonical path, as a folder listing spells it.
    pub fn folder_create(&self, req: &v1::FolderCreate) -> Result<v1::FolderCreateResult, Error> {
        if self.off().0 {
            return Err(self.policy_denied("folder_create_off"));
        }
        if let Some(reason) = folder_name_refusal(&req.name) {
            return Err(name_error(&req.name, reason));
        }
        let (dir, real) = self.parent(&req.parent, req.authorization.is_some())?;
        self.opened_allowed(&dir, req.authorization.as_ref())?;
        let name = OsStr::new(&req.name);
        let target = real.join(name);
        self.not_protected(&target)?;
        let exists =
            || Error::new(ErrorCode::FilesFolderExists).with("path", shown(&target).as_str());
        match dir.entry(name) {
            Ok(None) => {}
            Ok(Some(_)) => return Err(exists()),
            Err(_) => return Err(name_error(&req.name, "refused")),
        }
        let made = dir.subdir(name, true).map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                exists()
            } else {
                name_error(&req.name, "refused")
            }
        })?;
        let path = made.real_path().unwrap_or(target);
        Ok(v1::FolderCreateResult { path: shown(&path) })
    }

    /// `RepoClone`: checks everything git will be given, then clones on a thread and answers at once.
    pub fn start(&self, req: &v1::RepoClone) -> Result<v1::RepoCloneStarted, Error> {
        if self.off().1 {
            return Err(self.policy_denied("git_clone_off"));
        }
        let address = parse_address(&req.address).map_err(address_error)?;
        if !req.branch.is_empty() && !plain_branch(&req.branch) {
            return Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "branch"));
        }
        let name = if req.name.is_empty() {
            address.repo.as_str()
        } else {
            req.name.as_str()
        };
        if let Some(reason) = folder_name_refusal(name) {
            return Err(name_error(name, reason));
        }
        let (dir, real) = self.parent(&req.parent, req.authorization.is_some())?;
        self.opened_allowed(&dir, req.authorization.as_ref())?;
        let target = real.join(name);
        self.not_protected(&target)?;
        let target_error = |reason: &str| {
            Error::new(ErrorCode::GitCloneTarget)
                .with("path", shown(&target).as_str())
                .with("reason", reason)
        };
        let created = match dir.entry(OsStr::new(name)) {
            Ok(None) => true,
            Ok(Some(e)) if e.kind == agora_platform::EntryKind::Folder => {
                if std::fs::read_dir(&target).map_or(true, |mut d| d.next().is_some()) {
                    return Err(target_error("not_empty"));
                }
                false
            }
            Ok(Some(_)) => return Err(target_error("not_folder")),
            Err(_) => return Err(name_error(name, "refused")),
        };
        let git = (self.git)().ok_or_else(|| {
            Error::new(ErrorCode::GitCloneFailed)
                .with("exit_code", "0")
                .with("detail", "start")
        })?;
        // The target is made (or opened) here through the parent's handle, never through a link, and must be where it was asked. The
        // node holds it open until the clone ends: what git cloned is moved into this very folder (t-6112).
        let os_name = OsStr::new(name);
        let held = dir
            .subdir(os_name, created)
            .map_err(|_| name_error(name, "refused"))?;
        if held.real_path().ok().as_ref() != Some(&target) {
            if created {
                remove_made(&dir, os_name);
            }
            return Err(name_error(name, "refused"));
        }
        let start_failed = |detail: &str| {
            if created {
                remove_made(&dir, os_name);
            }
            Error::new(ErrorCode::GitCloneFailed)
                .with("exit_code", "0")
                .with("detail", detail)
        };
        // git's own folder: the node's, private. On the target's volume the result is moved in; on another it is copied in through the
        // handles (step 2).
        let staging = self.data_dir.join(STAGING);
        let staging_dir = agora_platform::ensure_private_dir(&staging)
            .and_then(|()| agora_platform::ConfinedDir::open_root(&staging))
            .map_err(|_| start_failed("start"))?;
        let copy = !staging_dir
            .same_volume(&held)
            .map_err(|_| start_failed("start"))?;
        let clone_id = format!(
            "cl-{}-{}",
            crate::daemon::now_ms(),
            self.runs.fetch_add(1, Ordering::Relaxed)
        );
        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut running = self.running.lock().unwrap_or_else(|e| e.into_inner());
            if running.len() >= MAX_RUNNING {
                if created {
                    remove_made(&dir, os_name);
                }
                return Err(Error::new(ErrorCode::NodeResourceLimit)
                    .with("resource", "git.clone")
                    .with("limit", MAX_RUNNING.to_string().as_str()));
            }
            running.insert(clone_id.clone(), Arc::clone(&cancel));
        }
        let stage = staging.join(&clone_id);
        if staging_dir.subdir(OsStr::new(&clone_id), true).is_err() {
            self.running
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&clone_id);
            return Err(start_failed("start"));
        }
        let job = Job {
            clone_id: clone_id.clone(),
            node_id: self.node_id.clone(),
            git,
            address: address.clone(),
            parent: dir,
            name: os_name.to_os_string(),
            held,
            stage: stage.clone(),
            copy,
            target: target.clone(),
            created,
            branch: req.branch.clone(),
            submodules: req.submodules,
            cancel,
            run_limit: self.run_limit,
            markers: self.data_dir.join(MARKERS),
            events: self.events.clone(),
            output: Arc::clone(&self.output),
            finished: Arc::clone(&self.finished),
            running: Arc::clone(&self.running),
        };
        let spawned = std::thread::Builder::new()
            .name("agora-clone".into())
            .spawn(move || job.run());
        if spawned.is_err() {
            self.running
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&clone_id);
            // The job (with its handles) went with the failed spawn: the parent is opened again only to take back the empty folder,
            // which is removed only as an empty folder, never through a link.
            let _ = std::fs::remove_dir_all(&stage);
            if created {
                if let Ok(dir) = agora_platform::ConfinedDir::open_root(&real) {
                    remove_made(&dir, os_name);
                }
            }
            return Err(Error::new(ErrorCode::Internal).with("incident_id", "repo_clone_thread"));
        }
        Ok(v1::RepoCloneStarted {
            clone_id,
            path: shown(&target),
            address: address.url,
        })
    }

    /// `RepoCloneCancel`: stops a running clone (it ends as `git.clone_failed`, `cancelled`). An id the node does not run is
    /// `protocol.invalid_message` (`clone_id`).
    pub fn cancel(&self, req: &v1::RepoCloneCancel) -> Result<(), Error> {
        let running = self.running.lock().unwrap_or_else(|e| e.into_inner());
        let flag = running.get(&req.clone_id).ok_or_else(|| {
            Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "clone_id")
        })?;
        flag.store(true, Ordering::Release);
        Ok(())
    }

    /// At the node's start: every clone a marker says started and nothing says ended was cut off by the node's own stop; each is
    /// recorded as `git.clone_failed` (`interrupted`) and its marker removed. What git had cloned was only in the node's staging, which
    /// goes; the target folder is left as it was (empty).
    pub fn finish_interrupted(&self) {
        let _ = std::fs::remove_dir_all(self.data_dir.join(STAGING));
        let Ok(entries) = std::fs::read_dir(self.data_dir.join(MARKERS)) else {
            return;
        };
        for e in entries.flatten() {
            let id = e.file_name().to_string_lossy().into_owned();
            let text = std::fs::read_to_string(e.path()).unwrap_or_default();
            let mut lines = text.lines();
            let (address, path) = (lines.next().unwrap_or(""), lines.next().unwrap_or(""));
            if valid_id(&id) {
                record(
                    self.events.as_deref(),
                    &*self.finished,
                    v1::RepoCloneFinished {
                        clone_id: id,
                        node_id: self.node_id.clone(),
                        address: clean_line(address),
                        path: path.chars().take(4096).collect(),
                        error_code: ErrorCode::GitCloneFailed.as_str().to_string(),
                        detail: "interrupted".into(),
                        exit_code: 0,
                    },
                );
            }
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// A path as people and programs spell it (no `\\?\` on Windows).
fn shown(p: &Path) -> String {
    agora_platform::canonicalize_plain(p)
        .unwrap_or_else(|_| p.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

/// Takes back the empty folder `name` the node made in `dir` for a clone that did not happen or failed: only while it is a folder
/// (a link put there is left alone on every system, never removed or followed) and empty (the folder removal refuses one that is not).
fn remove_made(dir: &agora_platform::ConfinedDir, name: &OsStr) {
    if dir
        .entry(name)
        .is_ok_and(|e| e.is_some_and(|e| e.kind == agora_platform::EntryKind::Folder))
    {
        let _ = dir.remove_dir(name);
    }
}

/// A clone id this node makes (`cl-<ms>-<n>`), so a marker's file name is never taken as anything else.
fn valid_id(id: &str) -> bool {
    id.len() <= 64
        && id.strip_prefix("cl-").is_some_and(|rest| {
            rest.bytes().next().is_some_and(|b| b.is_ascii_digit())
                && rest.bytes().all(|b| b.is_ascii_digit() || b == b'-')
        })
}

fn record(events: Option<&crate::daemon::EventSink>, hook: &FinishedFn, f: v1::RepoCloneFinished) {
    hook(&f);
    if let Some(events) = events {
        events.record_bodies(vec![Body::RepoCloneFinished(f)]);
    }
}

/// One clone, on its own thread.
struct Job {
    clone_id: String,
    node_id: String,
    git: PathBuf,
    address: Address,
    /// The parent folder as the node opened and judged it, and the target's name in it.
    parent: agora_platform::ConfinedDir,
    name: std::ffi::OsString,
    /// The target folder, held open from the start: what git cloned is moved into it.
    held: agora_platform::ConfinedDir,
    /// This clone's own folder in the node's staging; git runs in it and clones into `name` there.
    stage: PathBuf,
    /// The staging is on another volume than the target: what git cloned is copied in, not moved.
    copy: bool,
    target: PathBuf,
    created: bool,
    branch: String,
    submodules: bool,
    cancel: Arc<AtomicBool>,
    run_limit: Duration,
    markers: PathBuf,
    events: Option<Arc<crate::daemon::EventSink>>,
    output: Arc<OutputFn>,
    finished: Arc<FinishedFn>,
    running: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
}

/// How a run ended, before it is recorded.
struct Ended {
    code: Option<ErrorCode>,
    detail: &'static str,
    exit_code: i32,
}

impl Job {
    fn run(self) {
        let marker = self.markers.join(&self.clone_id);
        let _ = std::fs::create_dir_all(&self.markers).and_then(|()| {
            agora_platform::write_private(
                &marker,
                format!("{}\n{}\n", self.address.url, shown(&self.target)).as_bytes(),
            )
        });
        let mut ended = self.exec();
        if ended.code.is_none() {
            if let Err(detail) = self.place() {
                ended = Ended {
                    code: Some(ErrorCode::GitCloneFailed),
                    detail,
                    exit_code: 0,
                };
            }
        }
        // Where the target folder really is now (it moves with a folder above it), read before an empty one is taken back; then the
        // handle is let go, so on Windows that folder really goes (a held one is only marked for removal).
        let held = self.held;
        let path = held
            .real_path()
            .map(|p| {
                agora_platform::plain_spelling(p)
                    .to_string_lossy()
                    .into_owned()
            })
            .unwrap_or_else(|_| shown(&self.target));
        drop(held);
        let _ = std::fs::remove_dir_all(&self.stage);
        if ended.code.is_some() && self.created {
            remove_made(&self.parent, &self.name);
        }
        // Out of the running list before its outcome is told, so a cancel that comes after the outcome is refused; the marker stays
        // until the outcome is recorded, so a stop in between is still recorded at the next start.
        self.running
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.clone_id);
        record(
            self.events.as_deref(),
            &*self.finished,
            v1::RepoCloneFinished {
                clone_id: self.clone_id.clone(),
                node_id: self.node_id.clone(),
                address: self.address.url.clone(),
                path,
                error_code: ended
                    .code
                    .map(|c| c.as_str().to_string())
                    .unwrap_or_default(),
                detail: ended.detail.to_string(),
                exit_code: ended.exit_code,
            },
        );
        let _ = std::fs::remove_file(&marker);
    }

    /// t-6112: after a clean exit, puts what git cloned (each entry of its folder in the staging) into the target folder the node
    /// holds, through the handles and never replacing anything: moved as itself on one volume, copied through the handles across two
    /// (step 2: folders made new, files read and written, links copied as links, nothing followed), and copied too when a move finds
    /// the volumes differ after all (a bind mount). A folder above the target swapped for a link meanwhile changes nothing: the held
    /// folder gets it wherever it is. On a failure (`place`, or `cancelled` when a cancel comes during a copy) what was put there is
    /// taken back through the handles, so the target is as it was. A move Windows refuses for a moment (a scanner holding a file below
    /// it) is tried again for up to two seconds.
    fn place(&self) -> Result<(), &'static str> {
        let cloned = agora_platform::ConfinedDir::open_root(&self.stage)
            .and_then(|stage| stage.subdir(&self.name, false))
            .map_err(|_| "place")?;
        let mut names = Vec::new();
        cloned
            .visit(|item| {
                names.push(item.name);
                std::ops::ControlFlow::Continue(())
            })
            .map_err(|_| "place")?;
        let mut placed = Vec::new();
        for name in names {
            // A name taken in the target meanwhile is never touched, neither replaced nor taken back.
            if !matches!(self.held.entry(&name), Ok(None)) {
                self.take_back(&placed);
                return Err("place");
            }
            if let Err(detail) = self.place_one(&cloned, &name) {
                placed.push(name);
                self.take_back(&placed);
                return Err(detail);
            }
            placed.push(name);
        }
        Ok(())
    }

    /// One entry: moved, or copied when the volumes differ.
    fn place_one(
        &self,
        cloned: &agora_platform::ConfinedDir,
        name: &OsStr,
    ) -> Result<(), &'static str> {
        if !self.copy {
            let mut tries = 0;
            loop {
                match cloned.move_into(name, &self.held, name) {
                    Ok(()) => return Ok(()),
                    Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => break,
                    Err(e)
                        if tries < 20
                            && matches!(
                                e.kind(),
                                std::io::ErrorKind::PermissionDenied
                                    | std::io::ErrorKind::ResourceBusy
                            ) =>
                    {
                        tries += 1;
                        std::thread::sleep(Duration::from_millis(100));
                    }
                    Err(_) => return Err("place"),
                }
            }
        }
        let mut go_on = || !self.cancel.load(Ordering::Acquire);
        cloned
            .copy_into(name, &self.held, name, &mut go_on)
            .map_err(|e| {
                if e.kind() == std::io::ErrorKind::Interrupted {
                    "cancelled"
                } else {
                    "place"
                }
            })
    }

    /// Takes back what [`Self::place`] put in the target folder (the last one possibly only in part), through the held handle.
    fn take_back(&self, placed: &[std::ffi::OsString]) {
        for name in placed {
            let _ = self.held.remove_tree(name);
        }
    }

    fn command(&self) -> std::process::Command {
        let mut cmd = std::process::Command::new(&self.git);
        // Every protocol but https and ssh is off, submodules included (`protocol.allow` and `GIT_ALLOW_PROTOCOL`); `file` and `ext`
        // are named too, as the ADR says.
        cmd.args([
            "-c",
            "protocol.allow=never",
            "-c",
            "protocol.https.allow=always",
            "-c",
            "protocol.ssh.allow=always",
            "-c",
            "protocol.file.allow=never",
            "-c",
            "protocol.ext.allow=never",
            "clone",
            "--progress",
        ]);
        if !self.branch.is_empty() {
            cmd.arg("--branch").arg(&self.branch);
        }
        if self.submodules {
            cmd.arg("--recurse-submodules");
        }
        // Into `name` inside this clone's own staging folder, named relative to it, so git's messages show the folder's name and never
        // the node's data folder.
        cmd.arg("--").arg(&self.address.url).arg(&self.name);
        cmd.current_dir(&self.stage)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .env_clear();
        for (k, v) in std::env::vars_os() {
            let name = k.to_string_lossy().to_ascii_uppercase();
            if name.starts_with("AGORA_")
                || matches!(
                    name.as_str(),
                    "GIT_ASKPASS"
                        | "SSH_ASKPASS"
                        | "GIT_ALLOW_PROTOCOL"
                        | "GIT_PROTOCOL_FROM_USER"
                        | "LC_ALL"
                )
            {
                continue;
            }
            cmd.env(k, v);
        }
        // No prompt: a missing credential fails instead of waiting. git's own messages in English, so their words can be read.
        cmd.env("GIT_TERMINAL_PROMPT", "0")
            .env("GCM_INTERACTIVE", "never")
            .env("GIT_ALLOW_PROTOCOL", "https:ssh")
            .env("LC_MESSAGES", "C")
            .env("LANGUAGE", "C");
        cmd
    }

    fn exec(&self) -> Ended {
        let failed = |detail| Ended {
            code: Some(ErrorCode::GitCloneFailed),
            detail,
            exit_code: 0,
        };
        let mut cmd = self.command();
        let Ok((mut child, tree)) = agora_platform::spawn_bounded_child(&mut cmd) else {
            return failed("start");
        };
        let (tx, rx) = mpsc::channel::<String>();
        if let Some(stderr) = child.stderr.take() {
            let _ = std::thread::Builder::new()
                .name("agora-clone-out".into())
                .spawn(move || read_lines(stderr, &tx));
        }
        let mut seq = 0u64;
        let mut last_sent: Option<Instant> = None;
        let mut pending: Option<v1::RepoCloneProgress> = None;
        let mut tail: Vec<String> = Vec::new();
        let mut take = |line: String, pending: &mut Option<v1::RepoCloneProgress>| {
            seq += 1;
            if tail.len() == 20 {
                tail.remove(0);
            }
            tail.push(line.clone());
            *pending = Some(v1::RepoCloneProgress {
                clone_id: self.clone_id.clone(),
                node_id: self.node_id.clone(),
                seq,
                percent: percent(&line),
                line,
            });
        };
        let flush = |pending: &mut Option<v1::RepoCloneProgress>,
                     last: &mut Option<Instant>,
                     force: bool| {
            if pending.is_some() && (force || last.is_none_or(|t| t.elapsed() >= LINE_GAP)) {
                if let Some(p) = pending.take() {
                    (self.output)(p);
                    *last = Some(Instant::now());
                }
            }
        };
        let start = Instant::now();
        let status = loop {
            while let Ok(l) = rx.try_recv() {
                take(l, &mut pending);
            }
            flush(&mut pending, &mut last_sent, false);
            if self.cancel.load(Ordering::Acquire) {
                agora_platform::kill_tree(&mut child, &tree);
                break Err("cancelled");
            }
            match agora_platform::try_wait_tree(&mut child, &tree) {
                Ok(Some(s)) => break Ok(s),
                Ok(None) if start.elapsed() >= self.run_limit => {
                    agora_platform::kill_tree(&mut child, &tree);
                    break Err("timeout");
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(50)),
                Err(_) => {
                    agora_platform::kill_tree(&mut child, &tree);
                    break Err("exit");
                }
            }
        };
        // What the reader still holds comes for a moment, never waiting on a pipe a grandchild may keep open.
        let until = Instant::now() + Duration::from_millis(500);
        while let Ok(l) = rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
            take(l, &mut pending);
        }
        flush(&mut pending, &mut last_sent, true);
        match status {
            Err(detail) => failed(detail),
            Ok(s) if s.success() => Ended {
                code: None,
                detail: "",
                exit_code: 0,
            },
            Ok(s) if says_auth(&tail) => Ended {
                code: Some(ErrorCode::GitCloneAuth),
                detail: "",
                exit_code: s.code().unwrap_or(-1),
            },
            Ok(s) => Ended {
                code: Some(ErrorCode::GitCloneFailed),
                detail: "exit",
                exit_code: s.code().unwrap_or(-1),
            },
        }
    }
}

/// Splits git's error output into lines on `\n` or `\r` (a progress redraw is a line too), skipping empty ones, each cleaned
/// ([`clean_line`]); a stretch longer than [`MAX_PENDING`] without a line end is sent cut and the rest of it dropped.
fn read_lines(mut stream: impl Read, tx: &mpsc::Sender<String>) {
    let mut buf = [0u8; 4096];
    let mut line = Vec::new();
    let mut skipping = false;
    let send = |bytes: &[u8]| {
        let text = clean_line(&String::from_utf8_lossy(bytes));
        if !text.trim().is_empty() {
            let _ = tx.send(text);
        }
    };
    loop {
        let n = match stream.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        for &b in &buf[..n] {
            if b == b'\n' || b == b'\r' {
                if !skipping {
                    send(&line);
                }
                line.clear();
                skipping = false;
            } else if !skipping {
                line.push(b);
                if line.len() > MAX_PENDING {
                    send(&line);
                    line.clear();
                    skipping = true;
                }
            }
        }
    }
    if !skipping {
        send(&line);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn the_four_address_forms_are_taken_and_normalized() {
        let a = parse_address("owner/repo").unwrap();
        assert_eq!(a.url, "https://github.com/owner/repo.git");
        assert_eq!((a.host.as_str(), a.repo.as_str()), ("github.com", "repo"));
        assert_eq!(
            parse_address("owner/repo.git").unwrap().url,
            "https://github.com/owner/repo.git"
        );
        let a = parse_address("  https://git.example.com:8443/team/app.git  ").unwrap();
        assert_eq!(a.url, "https://git.example.com:8443/team/app.git");
        assert_eq!(
            (a.host.as_str(), a.repo.as_str()),
            ("git.example.com", "app")
        );
        let a = parse_address("ssh://git@host.example/srv/repo/").unwrap();
        assert_eq!((a.host.as_str(), a.repo.as_str()), ("host.example", "repo"));
        let a = parse_address("git@github.com:owner/repo.git").unwrap();
        assert_eq!(a.url, "git@github.com:owner/repo.git");
        assert_eq!((a.host.as_str(), a.repo.as_str()), ("github.com", "repo"));
        assert_eq!(parse_address("host:repo").unwrap().repo, "repo");
        // A colon after the host separator is part of the path, not another separator (ADR-0171's default folder name).
        assert_eq!(
            parse_address("https://git.example.com/team/tool:clone.git")
                .unwrap()
                .repo,
            "tool:clone"
        );
        assert_eq!(
            parse_address("git@git.example.com:team/tool:clone.git")
                .unwrap()
                .repo,
            "tool:clone"
        );
        assert_eq!(
            parse_address("HTTPS://GitHub.com/o/r").unwrap().host,
            "github.com"
        );
        assert!(parse_address("https://[::1]:22/x").is_ok());
    }

    #[test]
    fn a_bracketed_ipv6_scp_like_host_is_taken() {
        let a = parse_address("git@[::1]:owner/repo.git").unwrap();
        assert_eq!(a.url, "git@[::1]:owner/repo.git");
        assert_eq!((a.host.as_str(), a.repo.as_str()), ("[::1]", "repo"));
        // The same host without a user, and a full IPv6 literal, are scp-like hosts too.
        let a = parse_address("[2001:db8::1]:o/r.git").unwrap();
        assert_eq!((a.host.as_str(), a.repo.as_str()), ("[2001:db8::1]", "r"));
        // An `@` inside the repository path must not confuse the host bracket check.
        let a = parse_address("git@[2001:db8::1]:org/repo@v1.git").unwrap();
        assert_eq!(a.url, "git@[2001:db8::1]:org/repo@v1.git");
        assert_eq!(
            (a.host.as_str(), a.repo.as_str()),
            ("[2001:db8::1]", "repo@v1")
        );
        // Brackets promise an IPv6 literal: malformed ones are not hosts for Git either.
        for bad in [
            "git@[::::]:o/r.git",
            "[gggg::1]:o/r.git",
            "ssh://[::::]/o/r",
        ] {
            assert_eq!(parse_address(bad), Err(AddressRefusal::Scheme), "{bad}");
        }
    }

    #[test]
    fn local_option_credential_and_other_addresses_are_refused_with_their_reason() {
        use AddressRefusal::*;
        for (input, why) in [
            ("", Empty),
            ("   ", Empty),
            ("-uhttps://x/y", Option),
            ("--upload-pack=touch /tmp/x", Option),
            ("https://user:secret@github.com/o/r", Userinfo),
            ("https://ghp_token@github.com/o/r", Userinfo),
            ("ssh://git:pw@host/x", Userinfo),
            ("file:///etc", Local),
            ("FILE://x/y", Local),
            ("/home/a/repo", Local),
            ("./repo", Local),
            ("../repo", Local),
            ("~/repo", Local),
            ("C:\\repos\\x", Local),
            ("c:/repos/x", Local),
            ("\\\\server\\share", Local),
            ("ext::sh -c touch% /tmp/pwned", Scheme),
            ("ext::sh", Scheme),
            ("fd::3", Scheme),
            ("http://example.com/x", Scheme),
            ("git://example.com/x", Scheme),
            ("ftp://example.com/x", Scheme),
            ("https://-oProxyCommand=x/y", Scheme),
            ("ssh://-oProxyCommand=x/y", Scheme),
            ("-oProxyCommand=x:y", Option),
            ("host:-upload-pack", Scheme),
            ("https://host", Scheme),
            ("https://host/", Scheme),
            ("https://host:0/o/r", Scheme),
            ("https://host:65536/o/r", Scheme),
            ("https://host:99999/o/r", Scheme),
            ("owner/re po", Scheme),
            // A query or a fragment has no place in a clone address: a token there is a credential the audit would keep (F2, T133).
            ("https://host.example/r?token=x", Scheme),
            ("https://host.example/r#frag", Scheme),
            ("ssh://host.example/r?x=1", Scheme),
            ("git@host.example:o/r?x", Scheme),
            ("git@host.example:o/r#x", Scheme),
            ("owner/-repo", Scheme),
            ("a/b/c", Scheme),
            ("justaword", Scheme),
            ("x\u{7}y/z", Scheme),
        ] {
            assert_eq!(parse_address(input), Err(why), "{input:?}");
        }
    }

    #[test]
    fn a_folder_name_is_one_plain_part() {
        assert_eq!(folder_name_refusal("new-project"), None);
        assert_eq!(folder_name_refusal("çalışma"), None);
        assert_eq!(folder_name_refusal("my app"), None);
        assert_eq!(folder_name_refusal(""), Some("empty"));
        assert_eq!(folder_name_refusal(&"a".repeat(256)), Some("too_long"));
        assert_eq!(folder_name_refusal("a/b"), Some("separator"));
        assert_eq!(folder_name_refusal("a\\b"), Some("separator"));
        assert_eq!(folder_name_refusal("."), Some("dot"));
        assert_eq!(folder_name_refusal(".."), Some("dot"));
        assert_eq!(folder_name_refusal("a\u{0}b"), Some("refused"));
        assert_eq!(folder_name_refusal("a\nb"), Some("refused"));
    }

    #[test]
    fn a_branch_is_a_name_never_an_option() {
        assert!(plain_branch("main"));
        assert!(plain_branch("release/1.2"));
        for b in [
            "-b",
            "--upload-pack=x",
            "a..b",
            "a b",
            "a~1",
            "a:b",
            "/a",
            "a/",
            "a.",
            "x@{1}",
            ".hidden",
        ] {
            assert!(!plain_branch(b), "{b}");
        }
    }

    #[test]
    fn progress_is_cleaned_bounded_and_read_for_its_percent() {
        assert_eq!(
            clean_line("fatal: unable to access 'https://user:tok@github.com/o/r.git/': 403"),
            "fatal: unable to access 'https://github.com/o/r.git/': 403"
        );
        assert_eq!(
            clean_line("ssh://git@host/x and https://a:b@c/d"),
            "ssh://host/x and https://c/d"
        );
        assert_eq!(clean_line("a\u{1b}[31mred\u{7}"), "a[31mred");
        let long = "é".repeat(150);
        let cut = clean_line(&long);
        assert!(cut.len() <= MAX_LINE && cut.chars().all(|c| c == 'é'));
        assert_eq!(percent("Receiving objects:  42% (420/1000), 1.20 MiB"), 42);
        assert_eq!(percent("Cloning into 'repo'..."), 0);
        assert_eq!(percent("Resolving deltas: 100% (5/5), done."), 100);
    }

    #[test]
    fn the_last_words_say_when_the_host_refused_the_machine() {
        let l = |s: &str| vec![s.to_string()];
        assert!(says_auth(&l(
            "fatal: Authentication failed for 'https://github.com/o/r.git/'"
        )));
        assert!(says_auth(&l(
            "git@github.com: Permission denied (publickey)."
        )));
        assert!(says_auth(&l(
            "fatal: could not read Username for 'https://github.com': terminal prompts disabled"
        )));
        assert!(!says_auth(&l(
            "fatal: repository 'https://github.com/o/r.git/' not found"
        )));
    }

    #[test]
    fn only_the_node_own_clone_ids_are_taken_from_markers() {
        assert!(valid_id("cl-1796900000000-0"));
        for id in ["", "cl-", "cl-x", "su-1-0", "cl-1/../x", "../cl-1"] {
            assert!(!valid_id(id), "{id}");
        }
    }
}
