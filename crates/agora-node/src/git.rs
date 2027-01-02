//! Git operations on a node: checkout discovery, worktrees, status and diff (ADR-0003).
//!
//! Uses the `git` command line (stable, ubiquitous, no extra dependency). Every call runs with a clean locale,
//! no prompts, and paths/branches after `--` or validated first, so repository content cannot inject options.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use agora_core::{ProjectId, Worktree, WorktreeError};

mod checkpoint_fetch;
mod diff_index;
mod private_ref;
mod ref_paths;
#[cfg(test)]
mod test_slots;
pub mod trusted_alternates;
mod utf16;

use agora_protocol::{Error, ErrorCode};
pub(crate) use checkpoint_fetch::{
    checkpoint_look, sweep_fetch_snapshots, sweep_private_refs, CheckpointFetch,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitError {
    /// The node could not make a private index for a diff (e.g. disk full or no access to the data
    /// directory). Internal like other Git I/O failures: the window shows its failed read and Retry.
    IndexCopy,
    NotARepository(PathBuf),
    /// Uncommitted changes block the operation.
    Dirty(PathBuf),
    /// t-19520: something in the worktree is open in a program (Windows), so git could only remove a part of it: nothing was removed.
    InUse(PathBuf),
    BranchExists(String),
    /// The branch has commits that exist on no other branch or remote.
    Unmerged(String),
    InvalidBranch(String),
    /// The Git folders no longer match the pin (T8b). Reject the result if a linked worktree's `commondir`
    /// or alternates changed, or if a plain checkout's Git directory was replaced or no longer passes the layout checks.
    LinksMoved(PathBuf),
    /// git itself failed; `stderr` is for logs, never for users.
    Command {
        args: String,
        stderr: String,
    },
    Io(String),
    /// A bounded Git run passed its deadline and its whole process tree was stopped (a checkpoint's look or fetch says so to the person,
    /// `task.checkpoint_unchecked` `timeout`; nothing is known about what was asked).
    TimedOut,
    /// t-13471: Git is there but could not be started, or its folder not be looked at, because this machine is short of something for
    /// now: open files (`files`), or processes or memory. What was asked is not known, so it is never taken for "no repository".
    NoRoom {
        files: bool,
    },
    /// t-5325: the node refused to write one of its own private refs (`refs/agora/...`).
    PrivateRef(PrivateRefRefusal),
    /// t-5325: `<ref>.lock`, at this path on this machine, stayed taken past the wait (by a git that is writing it, or left by one
    /// that crashed: the person removes it; the node never removes a lock it did not make).
    PrivateRefLocked(PathBuf),
}

/// t-5325: why the node refused to write one of its private refs ([`private_ref`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrivateRefRefusal {
    /// A link (or something that is not a folder or a plain file) stood on the ref's path.
    Link,
    /// Not one of the node's own ref names, or not plain components.
    Name,
    /// Not a full lower-case object id.
    Oid,
    /// The checkout keeps its refs in reftable, not files.
    Reftable,
}

impl GitError {
    /// Map to the protocol error `{ code, params }` at the boundary.
    pub fn to_protocol(&self) -> Error {
        let path = |p: &Path| p.display().to_string();
        match self {
            Self::NotARepository(p) => {
                Error::new(ErrorCode::ProtocolInvalidMessage).with("field", path(p).as_str())
            }
            Self::Dirty(p) => Error::new(ErrorCode::WorktreeDirty).with("path", path(p).as_str()),
            Self::BranchExists(b) => {
                Error::new(ErrorCode::WorktreeExists).with("branch", b.as_str())
            }
            Self::Unmerged(b) => Error::new(ErrorCode::WorktreeUnmerged).with("branch", b.as_str()),
            Self::InvalidBranch(_) => {
                Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "branch")
            }
            Self::NoRoom { files: true } => no_open_files(),
            Self::NoRoom { files: false } => Error::new(ErrorCode::NodeResourceLimit)
                .with("resource", "processes")
                .with("limit", 0),
            Self::IndexCopy => {
                Error::new(ErrorCode::Internal).with("incident_id", "git.index_copy")
            }
            Self::LinksMoved(_)
            | Self::InUse(_)
            | Self::Command { .. }
            | Self::Io(_)
            | Self::TimedOut
            | Self::PrivateRef(_)
            | Self::PrivateRefLocked(_) => {
                Error::new(ErrorCode::Internal).with("incident_id", "unassigned")
            }
        }
    }
}

/// The refusal of a command that could not be carried out because no more files can be opened.
pub(crate) fn no_open_files() -> Error {
    let limit = agora_platform::open_files_limit().unwrap_or_default();
    Error::new(ErrorCode::NodeResourceLimit)
        .with("resource", "open_files")
        .with("limit", i64::try_from(limit).unwrap_or(i64::MAX))
}

/// Git could not be started, or its output not be read.
fn not_run(e: &std::io::Error) -> GitError {
    use std::io::ErrorKind::{OutOfMemory, WouldBlock};
    if agora_platform::out_of_open_files(e) {
        GitError::NoRoom { files: true }
    } else if matches!(e.kind(), OutOfMemory | WouldBlock) {
        GitError::NoRoom { files: false }
    } else {
        GitError::Io(e.to_string())
    }
}

/// The most files the questions about a checkout hold open at once, with some to spare: two Git processes side by side (three pipes and
/// a null device each) and the look at the Git folder before each.
const FILES_OF_A_LOOK: usize = 24;

/// An error of a question about a checkout, for an answer that depends on it: the look at its Git folder before Git runs fails
/// without a reason, so a refusal while there is no room for the files of that look is no answer. Git's own refusal is one.
fn unanswered(e: GitError) -> GitError {
    match e {
        GitError::NotARepository(_) | GitError::LinksMoved(_)
            if !agora_platform::room_for_open_files(FILES_OF_A_LOOK) =>
        {
            GitError::NoRoom { files: true }
        }
        e => e,
    }
}

impl std::fmt::Display for GitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.to_protocol())
    }
}

impl std::error::Error for GitError {}

/// A project's working copy found on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckoutInfo {
    pub root: PathBuf,
    pub project: ProjectId,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitStatus {
    /// Changed paths including untracked files.
    pub files_changed: u32,
    /// Line counts of tracked changes against HEAD.
    pub insertions: u32,
    pub deletions: u32,
    pub head_commit: String,
    /// t-17968: the branch checked out (`# branch.head`), empty on a detached HEAD; `None` where the read did not say it.
    pub branch: Option<String>,
}

/// Settings that would let a repository run a program when the node reads it, switched off for every git the node runs. The node's
/// git is not confined, and an agent may write the git config and hooks a worktree uses (its checkout's `.git`): a planted
/// `core.fsmonitor` runs on `status`, a `post-checkout` hook on `worktree add`, an external diff or a textconv on `diff`.
/// Filter drivers (`.gitattributes` + `filter.<name>.clean`/`smudge`/`process`) have no single switch; [`hardened`] blanks each
/// one the repository's own config defines. Force the short gitlink format so diff does not expand submodule commits or contents.
const HARDENED: [&str; 10] = [
    "-c",
    "core.fsmonitor=false",
    "-c",
    "core.hooksPath=/dev/null",
    "-c",
    "diff.external=",
    "-c",
    "diff.submodule=short",
    "-c",
    "core.attributesFile=/dev/null",
];

/// The name and address a node git writes where git records who moved a ref (a reflog line), in place of the config's `user.name`
/// and `user.email`: an agent may write the config, and a line that reaches a file through a link ([`ref_paths`]) must not carry its
/// text (t-5315). The node itself makes no commit.
const NODE_IDENT: (&str, &str) = ("node", "node@node.invalid");

/// `git -C dir` with [`HARDENED`] and the node's environment (no prompts, no optional locks, plain English output), and with every
/// filter driver defined in the repository's own config (see [`repository_filters`]) blanked.
pub(crate) fn hardened(dir: &Path) -> GitCommand {
    let pinned = pin(dir);
    let filters = Filters::of(dir, &pinned, None);
    hardened_with(dir, &filters, pinned, None)
}

/// The filter drivers to blank for one repository, asked right before each command. An agent that can write the config could still
/// add one between the question and the command; [`plain_hardened`] pins a node-made worktree's Git folders so that, where the shared
/// config is read-only to agents (macOS, Windows), there is no config it can write (T8b). Never kept from one round to the next: keyed on
/// a config file's size and time, an agent could write one of the same size, set the old time back and run its own filter at leisure;
/// includes add to it.
#[derive(Debug, PartialEq, Eq)]
enum Filters {
    Blank(Vec<String>),
    /// One of them cannot be named back to git (not UTF-8), or git could not answer: nothing runs.
    Refuse,
}

impl Filters {
    fn query(dir: &Path, pinned: &Pin) -> GitCommand {
        let mut command = plain_hardened(dir, pinned.clone());
        command.args([
            "config",
            "--show-scope",
            "--name-only",
            "-z",
            "--get-regexp",
            r"^filter\..*\.(clean|smudge|process)$",
        ]);
        command
    }

    fn of(dir: &Path, pinned: &Pin, until: Option<std::time::Instant>) -> Self {
        let out = Self::query(dir, pinned).output_until(until);

        match out {
            Ok(o) => Self::from_answer(o.status.code(), &o.stdout),
            Err(_) => Self::Refuse,
        }
    }

    /// 0 is a list, and 1 "no such key" only with nothing printed; anything else (129 for a git before 2.26 that does not know
    /// `--show-scope`, 128 for a config it cannot read, a signal) is a refusal, not "nothing to blank".
    fn from_answer(code: Option<i32>, out: &[u8]) -> Self {
        match code {
            Some(0) => repository_filters(out).map_or(Self::Refuse, Self::Blank),
            Some(1) if out.is_empty() => Self::Blank(vec![]),
            _ => Self::Refuse,
        }
    }
}

fn hardened_with(
    dir: &Path,
    filters: &Filters,
    pinned: Pin,
    until: Option<std::time::Instant>,
) -> GitCommand {
    let mut c = plain_hardened(dir, pinned);
    match filters {
        Filters::Blank(keys) if keys.is_empty() => {}
        // Through the environment, not `-c`: a filter's name may hold a `=`, which `-c name=value` splits at, leaving it on.
        Filters::Blank(keys) if config_env_supported_until(until) => {
            c.command.env("GIT_CONFIG_COUNT", keys.len().to_string());
            for (i, key) in keys.iter().enumerate() {
                c.command
                    .env(format!("GIT_CONFIG_KEY_{i}"), key)
                    .env(format!("GIT_CONFIG_VALUE_{i}"), "");
            }
        }
        // A filter that cannot be blanked (a name that is not UTF-8, or a git older than 2.31 that ignores `GIT_CONFIG_KEY_n`):
        // a `-c` key with no section makes every git refuse to start, so nothing runs.
        Filters::Blank(_) | Filters::Refuse => {
            c.args(REFUSED);
        }
    }
    c
}

/// A `-c` key with no section: every git refuses to start on it ("key does not contain a section"), so nothing runs.
const REFUSED: [&str; 2] = ["-c", "refused-filter-driver"];

/// Whether this machine's git reads `GIT_CONFIG_COUNT`/`GIT_CONFIG_KEY_n` (git 2.31 and later). Git's answer is kept for the node's run.
fn config_env_supported() -> bool {
    config_env_supported_until(None)
}

fn config_env_supported_until(until: Option<std::time::Instant>) -> bool {
    static SUPPORTED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    config_env_answer(&SUPPORTED, agora_platform::git_command, until)
}

/// [`config_env_supported`] with its memory and its git given. Only what git itself said is remembered: it named the value, or it ended
/// with 1, "no such key". One that could not be started (not installed yet, no process to spare) or ended otherwise says nothing about
/// git's age, so this call gets "no" and the next one asks again (t-13694).
fn config_env_answer(
    known: &std::sync::OnceLock<bool>,
    git: impl Fn() -> Command,
    until: Option<std::time::Instant>,
) -> bool {
    if let Some(answer) = known.get() {
        return *answer;
    }
    let mut command = git();
    command
        .args(["config", "--get", "probe.configenv"])
        .env("GIT_CONFIG_COUNT", "1")
        .env("GIT_CONFIG_KEY_0", "probe.configenv")
        .env("GIT_CONFIG_VALUE_0", "yes")
        .env("GIT_CONFIG_NOSYSTEM", "1");
    let said = output_until(&mut command, until);
    let answer = match said {
        Ok(o) if o.status.success() => o.stdout.trim_ascii() == b"yes",
        Ok(o) if o.status.code() == Some(1) => false,
        _ => return false,
    };
    *known.get_or_init(|| answer)
}

/// Object-store settings recorded before an agent runs in its worktree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Alternates {
    /// Registry entries written before this check retain their original behavior.
    Legacy,
    /// An unreadable or unsupported layout cannot be used as a baseline.
    Unreadable,
    Recorded {
        local: Option<Vec<u8>>,
        http: Option<Vec<u8>>,
    },
}

impl Alternates {
    fn read(common: &Path) -> Self {
        fn files(common: &Path) -> std::io::Result<Alternates> {
            for dir in [
                common.to_path_buf(),
                common.join("objects"),
                common.join("objects/info"),
            ] {
                match std::fs::symlink_metadata(dir) {
                    Ok(meta) if meta.is_dir() && !is_link(&meta) => {}
                    Ok(_) => return Ok(Alternates::Unreadable),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                        return Ok(Alternates::Recorded {
                            local: None,
                            http: None,
                        });
                    }
                    Err(error) => return Err(error),
                }
            }
            let read = |name| match read_link_file(&common.join("objects/info").join(name)) {
                Ok(content) => Ok(Some(content)),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(error) => Err(error),
            };
            Ok(Alternates::Recorded {
                local: read("alternates")?,
                http: read("http-alternates")?,
            })
        }
        files(common).unwrap_or(Self::Unreadable)
    }

    fn still_holds(&self, common: &Path) -> bool {
        match self {
            Self::Legacy => true,
            Self::Unreadable => false,
            Self::Recorded { .. } => Self::read(common) == *self,
        }
    }
}

/// One worktree this node made, recorded by [`create_worktree`] as soon as `git worktree add` returns, before any agent runs there:
/// its Git folders (plain canonical spellings), what git wrote into the admin folder's `commondir` and `gitdir`, and the project of
/// the checkout it was made from. Also records the shared folder's alternates files.
#[derive(Clone)]
struct Made {
    work: PathBuf,
    admin: PathBuf,
    common: PathBuf,
    /// The worktree's own `.git` file as git wrote it (ADR-0064: a clean-up checks it is still that before it acts).
    dotgit: Vec<u8>,
    commondir: Vec<u8>,
    gitdir: Vec<u8>,
    project: Option<ProjectId>,
    alternates: Alternates,
    trusted_record: Option<String>,
}

/// Every worktree this node made and has not removed. Its `.git` file and everything it names can be rewritten by the agent working
/// there, which can also build a whole repository inside the worktree whose `worktrees/<name>/gitdir` points back at it, so a check
/// of the file at the time of a command proves nothing; what git said when the node made the worktree does. The node's git there is
/// pinned to these folders ([`plain_hardened`]), but git still reads branch refs through the admin folder's `commondir`, which the
/// agent can also rewrite: every command checks that it still names the recorded shared folder ([`links_hold`]), and removal puts
/// back the recorded `.git`, `commondir` and `gitdir` first. The project comes from here too, not from the worktree's HEAD, which
/// the agent can move. The workspace registry restores valid recorded pins after a restart. Worktrees without a record use
/// [`crate::sandbox::git_dirs`] and the identity Git computes; the ledger retains the project for an agent kept by the holder.
static MADE: Mutex<Vec<Made>> = Mutex::new(Vec::new());

fn made() -> std::sync::MutexGuard<'static, Vec<Made>> {
    // A panic while holding the lock leaves a plain list behind, still valid.
    MADE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Records `work`'s Git folders, links and project (see [`MADE`]); nothing when they do not check out.
fn record_made(work: &Path, checkout: Option<&Path>) {
    let plain = agora_platform::canonicalize_plain;
    let Some((Ok(work), Ok(admin), Ok(common))) = crate::sandbox::git_dirs(work)
        .map(|(admin, common)| (plain(work), plain(&admin), plain(&common)))
    else {
        return;
    };
    let (Ok(dotgit), Ok(commondir), Ok(gitdir)) = (
        read_link_file(&work.join(".git")),
        read_link_file(&admin.join("commondir")),
        read_link_file(&admin.join("gitdir")),
    ) else {
        return;
    };
    if !links_hold(&admin, &common) {
        return;
    }
    let alternates = Alternates::read(&common);
    let trusted_record = if checkout.is_some()
        && matches!(alternates, Alternates::Recorded { local: Some(_), .. })
    {
        // A worktree created from a registered checkout must keep that registration.
        Some(trusted_for_common(&common).unwrap_or_default())
    } else {
        None
    };
    // Keep the source checkout's project before any agent runs here.
    // ADR-0052 Amendment A (option A): the source checkout's own `.agent-project.json` id when it has one.
    let project = checkout.and_then(|checkout| {
        discover_checkout(checkout)
            .ok()
            .map(|c| crate::directory::checkout_project(&c))
    });
    let mut list = made();
    list.retain(|m| m.work != work);
    list.push(Made {
        work,
        admin,
        common,
        dotgit,
        commondir,
        gitdir,
        project,
        alternates,
        trusted_record,
    });
}

/// What the node recorded of a worktree it made ([`MADE`]): its Git folders, link files and shared alternate object-store settings.
/// ADR-0064 keeps the record on disk (`crate::workspaces`) so a restarted node or `agora workspaces` can verify it against the state
/// captured at creation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MadeLinks {
    pub work: PathBuf,
    pub admin: PathBuf,
    pub common: PathBuf,
    pub dotgit: Vec<u8>,
    pub commondir: Vec<u8>,
    pub gitdir: Vec<u8>,
    pub(crate) alternates: Alternates,
    pub(crate) trusted_record: Option<String>,
}

impl MadeLinks {
    /// Whether the worktree's `.git`, the admin folder's `commondir` and `gitdir` still hold exactly what was recorded, each read once
    /// without following a link ([`read_link_file`]), and `commondir` still names the recorded shared folder ([`links_hold`]).
    pub fn still_hold(&self) -> bool {
        let same =
            |file: PathBuf, recorded: &[u8]| read_link_file(&file).is_ok_and(|now| now == recorded);
        same(self.work.join(".git"), &self.dotgit)
            && same(self.admin.join("commondir"), &self.commondir)
            && same(self.admin.join("gitdir"), &self.gitdir)
            && links_hold(&self.admin, &self.common)
    }
}

/// The record of the worktree this node made at exactly `work` (not a folder inside one), as [`MadeLinks`].
pub fn made_links(work: &Path) -> Option<MadeLinks> {
    let work = agora_platform::canonicalize_plain(work).ok()?;
    made().iter().find(|m| m.work == work).map(|m| MadeLinks {
        work: m.work.clone(),
        admin: m.admin.clone(),
        common: m.common.clone(),
        dotgit: m.dotgit.clone(),
        commondir: m.commondir.clone(),
        gitdir: m.gitdir.clone(),
        alternates: m.alternates.clone(),
        trusted_record: m.trusted_record.clone(),
    })
}

/// ADR-0064: takes back the record of a worktree this node made before it restarted (from `crate::workspaces`), so its git there is
/// pinned to the recorded folders as it was before the restart. Only while the links still hold what was recorded
/// ([`MadeLinks::still_hold`]) and nothing is recorded for that folder yet; whether it was taken.
pub fn adopt_made(links: &MadeLinks) -> bool {
    if !links.still_hold() {
        return false;
    }
    let mut list = made();
    if list.iter().any(|m| m.work == links.work) {
        return true;
    }
    list.push(Made {
        work: links.work.clone(),
        admin: links.admin.clone(),
        common: links.common.clone(),
        dotgit: links.dotgit.clone(),
        commondir: links.commondir.clone(),
        gitdir: links.gitdir.clone(),
        project: None,
        alternates: links.alternates.clone(),
        trusted_record: links.trusted_record.clone(),
    });
    true
}

/// Test hook: forgets the record of the worktree at `work`, as a node that restarts has none ([`MADE`]).
#[doc(hidden)]
pub fn forget_made_worktree(work: &Path) {
    if let Ok(work) = agora_platform::canonicalize_plain(work) {
        made().retain(|m| m.work != work);
    }
}

/// The record of the worktree this node made that `dir` is, or is inside.
fn made_dirs(dir: &Path) -> Option<Made> {
    let dir = agora_platform::canonicalize_plain(dir).ok()?;
    made()
        .iter()
        .filter(|m| dir.starts_with(&m.work))
        // The innermost one, should one worktree have been made inside another.
        .max_by_key(|m| m.work.components().count())
        .cloned()
}

/// How a linked worktree's Git folders were found: recorded when the node made the worktree, or read from the folder's `.git` file and
/// verified by [`crate::sandbox::git_dirs`] (then an agent may have built them, so what they hold is checked too, [`dirs_contained`]).
#[derive(Clone, PartialEq, Eq)]
enum Found {
    Made(Alternates, Option<String>),
    OnDisk,
}

/// Where the node's Git command looks for its repository.
#[derive(Clone, PartialEq, Eq)]
enum Pin {
    Refused,
    Moved,
    /// `(GIT_DIR, GIT_COMMON_DIR, GIT_WORK_TREE)` of a linked worktree.
    Dirs(PathBuf, PathBuf, PathBuf, Found),
    /// Git directory, checkout root and filesystem identity of the Git directory. G019 pins the
    /// work tree to the folder holding `.git` so repository config cannot relocate it with `core.worktree`.
    Plain(
        PathBuf,
        PathBuf,
        agora_platform::DirectoryIdentity,
        Option<trusted_alternates::Baseline>,
    ),
}

/// A node-made worktree keeps the folders recorded in [`MADE`]. For other selections, check the
/// nearest enclosing `.git`, including when the selected folder is below another agent's checkout.
/// Repository config can redirect the work tree with `core.worktree`, and `commondir` can redirect
/// object and ref reads. [`pin_at`] checks the layout before giving Git explicit paths.
fn pin(dir: &Path) -> Pin {
    if let Some(m) = made_dirs(dir) {
        if !made_alternates_hold(&m.common, &m.alternates, m.trusted_record.as_deref()) {
            return Pin::Moved;
        }
        return Pin::Dirs(
            m.admin,
            m.common,
            m.work,
            Found::Made(m.alternates, m.trusted_record),
        );
    }
    let plain = agora_platform::canonicalize_plain;
    let Ok(dir) = plain(dir) else {
        return Pin::Refused;
    };
    let home = crate::usage_files::home_dir().and_then(|path| plain(&path).ok());
    let temp = plain(&std::env::temp_dir()).ok();
    enclosing_pin(&dir, home.as_deref(), temp.as_deref())
}

fn enclosing_pin(dir: &Path, home: Option<&Path>, temp: Option<&Path>) -> Pin {
    let Ok(start) = agora_platform::directory_identity(dir) else {
        return Pin::Refused;
    };
    for ancestor in dir.ancestors() {
        // A directly selected checkout may be at a ceiling, the root of a drive or share included. Nested folders do not inherit a
        // repository from the filesystem root, the home or shared temporary folder, another volume or a folder other users can write.
        if ancestor != dir
            && (ancestor.parent().is_none()
                || Some(ancestor) == home
                || Some(ancestor) == temp
                || !agora_platform::directory_identity(ancestor)
                    .is_ok_and(|identity| start.same_volume(identity))
                || !std::fs::symlink_metadata(ancestor)
                    .is_ok_and(|meta| meta.is_dir() && !agora_platform::is_public_directory(&meta)))
        {
            break;
        }
        let dotgit = ancestor.join(".git");
        match std::fs::symlink_metadata(&dotgit) {
            Ok(meta) => return pin_at(ancestor, &dotgit, &meta),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                if !matches!(trusted_alternates::verified(ancestor), Ok(None)) {
                    return Pin::Moved;
                }
            }
            Err(_) => return Pin::Refused,
        }
    }
    Pin::Refused
}

/// A linked worktree keeps the folders verified by [`crate::sandbox::git_dirs`]. For a plain
/// checkout, a `.git` file must name a Git directory inside its checkout. Pointing at another
/// repository could expose its tracked files as deletions in the diff. This also excludes
/// submodule and separate Git directory layouts whose Git data lives outside the checkout.
/// [`self_contained`] rejects external storage through `commondir`, alternates or links.
fn pin_at(work: &Path, dotgit: &Path, meta: &std::fs::Metadata) -> Pin {
    let Ok(trusted) = trusted_alternates::verified(work) else {
        return Pin::Moved;
    };
    if trusted.is_some() && !meta.is_dir() {
        return Pin::Moved;
    }
    if is_link(meta) {
        return Pin::Refused;
    }
    let git_dir = if meta.is_file() {
        let plain = agora_platform::canonicalize_plain;
        if let Some((Ok(admin), Ok(common))) =
            crate::sandbox::git_dirs(work).map(|(admin, common)| (plain(&admin), plain(&common)))
        {
            // A layout an agent can build inside its own folder (review of t-688): its shared folder's `objects` or `refs` may be links
            // into another repository, which git_dirs' checks follow. Its contents must be its own, as for a plain repository.
            if !dirs_contained(&admin, &common) {
                return Pin::Refused;
            }
            return Pin::Dirs(admin, common, work.to_path_buf(), Found::OnDisk);
        }
        let Some(git_dir) = gitfile_target(dotgit).filter(|path| path.starts_with(work)) else {
            return Pin::Refused;
        };
        git_dir
    } else if meta.is_dir() {
        dotgit.to_path_buf()
    } else {
        return Pin::Refused;
    };
    let Ok(identity) = agora_platform::directory_identity(&git_dir) else {
        return Pin::Refused;
    };
    if trusted.is_some() || self_contained(&git_dir) {
        Pin::Plain(git_dir, work.to_path_buf(), identity, trusted)
    } else {
        Pin::Refused
    }
}

/// A link: a symbolic link, or on Windows a name-surrogate reparse point (a symbolic link or a junction; std reports both as links). Other
/// reparse points (OneDrive placeholders, deduplicated files) are not links and are read as what they are.
fn is_link(meta: &std::fs::Metadata) -> bool {
    meta.file_type().is_symlink()
}

/// A linked worktree's Git folders found on disk ([`Found::OnDisk`]) take nothing from elsewhere: the admin folder and its `HEAD` and
/// `index` are no links, and the shared folder passes [`self_contained`].
fn dirs_contained(admin: &Path, common: &Path) -> bool {
    admin_links_free(admin) && self_contained(common)
}

/// A worktree's admin folder, its `HEAD`, its `index` and its own `refs/` (git reads `refs/worktree`, `refs/bisect` and
/// `refs/rewritten` there, and a link in it would take refs from another repository) are no links.
fn admin_links_free(admin: &Path) -> bool {
    let not_link = |p: &Path| match std::fs::symlink_metadata(p) {
        Ok(meta) => !is_link(&meta),
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    };
    not_link(admin)
        && not_link(&admin.join("HEAD"))
        && not_link(&admin.join("index"))
        && not_link(&admin.join("refs"))
        && refs_without_links(&admin.join("refs"))
}

/// The Git folder a `.git` file names (`gitdir: <path>`, a relative path taken from the file's folder), plain; read once with
/// [`read_link_file`]. `None` for anything git would not read as one.
fn gitfile_target(dotgit: &Path) -> Option<PathBuf> {
    let text = String::from_utf8(read_link_file(dotgit).ok()?).ok()?;
    let named = PathBuf::from(text.trim().strip_prefix("gitdir:")?.trim());
    let named = if named.is_absolute() {
        named
    } else {
        dotgit.parent()?.join(named)
    };
    agora_platform::canonicalize_plain(&named).ok()
}

/// Whether a plain Git folder an agent may have written takes nothing from elsewhere (G019): no `commondir`, no `objects/info/alternates`
/// or `http-alternates`, and no link (or Windows reparse point) at `HEAD`, `index`, `config`, `packed-refs`, `objects`, its first level
/// (`pack`, `info`, the fan-out folders) or anywhere in `refs/`. Through any of them git would read another repository's objects and refs
/// and the node's diff would print that repository's files. At most [`MAX_REF_ENTRIES`] entries of `refs/` are looked at; more is refused.
/// A checkout whose `.git` entries are links (an old `repo` tool layout) is refused too.
fn self_contained(git_dir: &Path) -> bool {
    let absent = |p: &Path| {
        std::fs::symlink_metadata(p).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
    };
    no_commondir(git_dir)
        && absent(&git_dir.join("objects/info/alternates"))
        && absent(&git_dir.join("objects/info/http-alternates"))
        && links_free(git_dir)
}

/// The part of [`self_contained`] every pinned Git folder must pass, a node-made worktree's shared folder included (review of t-688:
/// its own confined agent may write `objects` and `refs` there, and a ref linked into another repository makes HEAD name that
/// repository's commit): no link at the folder, `HEAD`, `index`, `config`, `packed-refs`, `objects` (and its first level) or anywhere
/// in `refs/`. A legitimate clone never has one. Alternates are not refused here: `git clone --reference`/`--shared` makes them.
fn links_free(git_dir: &Path) -> bool {
    let link_or_error = |p: &Path| match std::fs::symlink_metadata(p) {
        Ok(meta) => is_link(&meta),
        Err(error) => error.kind() != std::io::ErrorKind::NotFound,
    };
    if link_or_error(git_dir)
        || [
            "HEAD",
            "index",
            "config",
            "packed-refs",
            "objects",
            "refs",
            "worktrees",
        ]
        .iter()
        .any(|n| link_or_error(&git_dir.join(n)))
    {
        return false;
    }
    // `objects/` and `objects/pack` (a pack and its index linked from another repository would serve its objects).
    entries_free(&git_dir.join("objects"))
        && entries_free(&git_dir.join("objects/pack"))
        && refs_without_links(&git_dir.join("refs"))
}

/// Whether no entry directly in `dir` is a link (by the listing's own entry type: no extra call per entry, and a link is a link there
/// too); a folder that is not there has none.
fn entries_free(dir: &Path) -> bool {
    match std::fs::read_dir(dir) {
        Ok(mut entries) => entries
            .all(|entry| entry.is_ok_and(|entry| entry.file_type().is_ok_and(|t| !t.is_symlink()))),
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    }
}

/// The most entries of `refs/` [`self_contained`] looks at: a large repository's many unpacked remote branches fit (a `git gc` packs
/// them); more is refused.
const MAX_REF_ENTRIES: usize = 65_536;

/// Whether no entry anywhere below `refs` is a link, looking at no more than [`MAX_REF_ENTRIES`] (more is `false`).
fn refs_without_links(refs: &Path) -> bool {
    let mut stack = vec![refs.to_path_buf()];
    let mut seen = 0usize;
    while let Some(dir) = stack.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => return false,
        };
        for entry in entries {
            seen += 1;
            let Ok(entry) = entry else { return false };
            let Ok(t) = entry.file_type() else {
                return false;
            };
            if seen > MAX_REF_ENTRIES || t.is_symlink() {
                return false;
            }
            if t.is_dir() {
                stack.push(entry.path());
            }
        }
    }
    true
}

/// Whether `git_dir` has no `commondir` (which would take its objects, refs and config from another folder); anything but "not there"
/// counts as one.
fn no_commondir(git_dir: &Path) -> bool {
    std::fs::symlink_metadata(git_dir.join("commondir"))
        .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
}

/// Whether the admin folder's `commondir` (a plain file, as git writes it) still names `common`. git's ref store reads it even when
/// `GIT_COMMON_DIR` is set (measured with git 2.53, unlike what `git help repository-layout` says): config and objects stay pinned, but HEAD's
/// branch and every other shared ref would come from the repository it names, and a git process the node's git starts without the
/// pinning (`git worktree remove` runs a `status` in the worktree) would read that repository's config. Read as git reads it:
/// trailing line ends dropped, a relative path taken from the admin folder. Read once with [`read_link_file`]: a link, a FIFO or a
/// long file there is a refusal, never followed, waited on or read whole.
fn links_hold(admin: &Path, common: &Path) -> bool {
    let Some(text) = read_link_file(&admin.join("commondir"))
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
    else {
        return false;
    };
    let named = text.trim_end_matches(['\n', '\r']);
    if named.is_empty() {
        return false;
    }
    let canonical = agora_platform::canonicalize_plain;
    match (canonical(&admin.join(named)), canonical(common)) {
        (Ok(named), Ok(common)) => named == common,
        _ => false,
    }
}

/// The most a git link file (`.git`, `commondir`, `gitdir`) is read: a path (at most 4096 bytes on Linux) and `gitdir: `. An agent may
/// write these files; anything longer is not one git wrote.
pub(crate) const LINK_FILE_MAX: u64 = 4096 + 64;

/// A git link file an agent may have rewritten, read as [`agora_platform::read_small_regular_file_no_follow`] reads it: only a plain
/// file of at most [`LINK_FILE_MAX`] bytes, opened once without following a link or waiting on a FIFO.
pub(crate) fn read_link_file(path: &Path) -> std::io::Result<Vec<u8>> {
    agora_platform::read_small_regular_file_no_follow(path, LINK_FILE_MAX)
}

fn trusted_for_common(common: &Path) -> Option<String> {
    let checkout = common.parent()?;
    if checkout.join(".git") != common {
        return None;
    }
    trusted_alternates::verified(checkout)
        .ok()
        .flatten()?
        .fingerprint()
}

fn made_alternates_hold(
    common: &Path,
    snapshot: &Alternates,
    trusted_record: Option<&str>,
) -> bool {
    snapshot.still_holds(common)
        && trusted_record.is_none_or(|record| trusted_for_common(common).as_deref() == Some(record))
}

/// A stored pin is checked both before starting Git and after collecting its output.
fn verify_pin(pinned: &Pin, dir: &Path) -> Result<(), GitError> {
    let holds = match pinned {
        Pin::Refused => return Err(GitError::NotARepository(dir.to_path_buf())),
        Pin::Moved => false,
        Pin::Dirs(admin, common, _, found) => {
            links_hold(admin, common)
                && match found {
                    Found::Made(alternates, trusted_record) => {
                        admin_links_free(admin)
                            && links_free(common)
                            && made_alternates_hold(common, alternates, trusted_record.as_deref())
                    }
                    Found::OnDisk => dirs_contained(admin, common),
                }
        }
        Pin::Plain(_, work, _, _) => {
            let dotgit = work.join(".git");
            agora_platform::canonicalize_plain(dir).is_ok_and(|dir| dir.starts_with(work))
                && std::fs::symlink_metadata(&dotgit)
                    .is_ok_and(|meta| *pinned == pin_at(work, &dotgit, &meta))
        }
    };
    if holds {
        Ok(())
    } else {
        Err(GitError::LinksMoved(dir.to_path_buf()))
    }
}

/// Check the operation's original pin again before returning the combined result. Individual
/// commands also check their pins, so a change between commands causes the operation to fail
/// when its original Git directory or `commondir` binding no longer holds.
fn with_links<T>(dir: &Path, f: impl FnOnce() -> Result<T, GitError>) -> Result<T, GitError> {
    let pinned = pin(dir);
    verify_pin(&pinned, dir)?;
    let out = f();
    verify_pin(&pinned, dir)?;
    out
}

/// [`with_links`] for a read that compares the work tree (`status`, `diff`): git then resolves the HEAD of each checked-out submodule
/// through that submodule's `.git`, a path the agent writes. So every submodule must also pass [`submodules_contained`], before the
/// read and once it has run (G019, F2410: the node's diff printed another repository's HEAD, or the text of any file a ref there
/// linked to that is as long as an object name).
fn with_work_tree_links<T>(
    dir: &Path,
    until: Option<std::time::Instant>,
    f: impl FnOnce() -> Result<T, GitError>,
) -> Result<T, GitError> {
    checked_links(dir, LinkRead::Ordinary(until), f)
}

#[derive(Clone, Copy)]
enum LinkRead {
    Ordinary(Option<Instant>),
    Cleanup(Instant),
}

fn checked_links<T>(
    dir: &Path,
    read: LinkRead,
    f: impl FnOnce() -> Result<T, GitError>,
) -> Result<T, GitError> {
    let pinned = pin(dir);
    verify_pin(&pinned, dir)?;
    submodules_contained(dir, &pinned, read)?;
    let out = f();
    verify_pin(&pinned, dir)?;
    submodules_contained(dir, &pinned, read)?;
    out
}

/// The gitlinks of a Git folder's index, by the index's contents ([`gitlinks`]); one entry per Git folder.
type GitlinkCache = std::collections::HashMap<PathBuf, (u64, Vec<String>)>;
static GITLINKS: Mutex<Option<GitlinkCache>> = Mutex::new(None);

/// The most of an index file [`gitlinks`] reads to know whether it changed; a larger index is listed by git every time.
const MAX_CACHED_INDEX: u64 = 64 * 1024 * 1024;

/// The paths (from the checkout's root) of every submodule in the index of the checkout `pinned` names. The status poller asks this
/// for every running workspace on every round, so git lists them again only when the index's contents changed: the cache is keyed by a
/// hash of the whole file, with a key random to this node run, never by its size or times, which the agent that writes the index can
/// set back. And git lists exactly the bytes that were hashed, from a private copy in the node's data folder, which no confined agent
/// can write: an index swapped for another and back while git reads it (timed with inotify) can never put another index's list under
/// this one's hash (review of F2410). Without a data folder (a command-line process) or an index too large to copy, git lists the live
/// index and nothing is kept.
fn gitlinks(
    dir: &Path,
    pinned: &Pin,
    admin: &Path,
    read: LinkRead,
) -> Result<Vec<String>, GitError> {
    use std::hash::BuildHasher;
    use std::sync::atomic::{AtomicU64, Ordering};
    static KEY: std::sync::OnceLock<std::collections::hash_map::RandomState> =
        std::sync::OnceLock::new();
    static COPY: AtomicU64 = AtomicU64::new(0);
    let index = match agora_platform::read_small_regular_file_no_follow(
        &admin.join("index"),
        MAX_CACHED_INDEX,
    ) {
        Ok(bytes) => Some(bytes),
        // No index yet (a checkout with nothing added) lists nothing; not kept, so the next call reads it again.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(_) => None,
    };
    let Some((bytes, data)) = index.zip(trusted_alternates::data_dir()) else {
        return list_gitlinks(dir, pinned, None, read);
    };
    let digest = KEY.get_or_init(Default::default).hash_one(&bytes);
    let cached = GITLINKS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .and_then(|cache| cache.get(admin))
        .filter(|(d, _)| *d == digest)
        .map(|(_, links)| links.clone());
    if let Some(links) = cached {
        return Ok(links);
    }
    let copy = data.join(format!(
        "git-index-{}-{}",
        std::process::id(),
        COPY.fetch_add(1, Ordering::Relaxed)
    ));
    // Removed on every way out, an error or a panic included.
    let copy = RemovedOnDrop(copy);
    agora_platform::write_private(&copy.0, &bytes).map_err(|e| GitError::Io(e.to_string()))?;
    #[cfg(test)]
    around_listing(false);
    let listed = list_gitlinks(dir, pinned, Some(&copy.0), read);
    drop(copy);
    #[cfg(test)]
    around_listing(true);
    let links = listed?;
    let mut cache = GITLINKS.lock().unwrap_or_else(PoisonError::into_inner);
    let cache = cache.get_or_insert_with(Default::default);
    // Bounded: one entry per Git folder ever read; workspaces come and go.
    if cache.len() >= 256 {
        cache.clear();
    }
    cache.insert(admin.to_path_buf(), (digest, links.clone()));
    Ok(links)
}

/// The name [`gitlinks`] gives a private copy of an index: `git-index-<pid>-<n>`, digits only.
const INDEX_COPY_PREFIX: &str = "git-index-";

/// The process id in a name [`gitlinks`] gives its index copies, when `name` is exactly such a name.
fn index_copy_pid(name: &str) -> Option<u32> {
    let name = name.strip_suffix(".lock").unwrap_or(name);
    let (pid, n) = name.strip_prefix(INDEX_COPY_PREFIX)?.split_once('-')?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !digits(pid) || !digits(n) {
        return None;
    }
    pid.parse().ok()
}

/// A copy younger than this is never a leftover: a listing holds its copy for the moment `git ls-files` runs.
const INDEX_COPY_SETTLE: std::time::Duration = std::time::Duration::from_secs(10 * 60);
/// A copy older than this is a leftover whatever its process id says: an id from another PID namespace (a containerised
/// `agora workspaces` sharing the data folder) or one the system gave again to another process says nothing about the copy.
const INDEX_COPY_STALE: std::time::Duration = std::time::Duration::from_secs(60 * 60);

/// Removes the private index copies [`gitlinks`] left in the node's data folder `data` when its process was killed between writing
/// one and removing it (G019): a regular file named exactly `git-index-<pid>-<n>`, older than ten minutes when its process is gone
/// and is not this one, or older than an hour whatever its process id says (that id may mean nothing in this PID namespace, or
/// another process by now). Its age is read from the opened file, never through a link; a time in the future (a clock set back)
/// counts as fresh. Called once at node start, after the node took its data folder's lock, on that folder only. A command-line
/// process listing right now keeps its copy; a process the system cannot answer for counts as alive; a link, a folder or any other
/// name is left alone. Returns how many were removed.
pub fn sweep_index_copies(data: &Path) -> usize {
    let now = std::time::SystemTime::now();
    let mut n = sweep_index_copies_at(data, now);
    let looks = data.join("git-looks");
    if std::fs::symlink_metadata(&looks).is_ok_and(|m| m.is_dir() && !is_link(&m))
        && agora_platform::ensure_private_dir(&looks).is_ok()
    {
        n += sweep_index_copies_at(&looks, now);
    }
    n
}

fn sweep_index_copies_at(data: &Path, now: std::time::SystemTime) -> usize {
    let Ok(entries) = std::fs::read_dir(data) else {
        return 0;
    };
    let own = std::process::id();
    let mut removed = 0;
    for entry in entries.flatten() {
        let Some(pid) = entry.file_name().to_str().and_then(index_copy_pid) else {
            continue;
        };
        // `DirEntry::file_type` does not follow a link: a link named like a copy is never followed nor removed.
        if !entry.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        let path = entry.path();
        let Some(age) = agora_platform::open_read_no_follow(&path)
            .and_then(|f| f.metadata())
            .ok()
            .filter(std::fs::Metadata::is_file)
            .and_then(|m| m.modified().ok())
            .and_then(|at| now.duration_since(at).ok())
        else {
            continue;
        };
        let leftover = age > INDEX_COPY_STALE
            || (age > INDEX_COPY_SETTLE && pid != own && !agora_platform::process_exists(pid));
        if leftover && std::fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// A file of the node's own, removed when this is dropped.
struct RemovedOnDrop(PathBuf);

impl Drop for RemovedOnDrop {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// A test's hook around [`gitlinks`]'s listing: called with `false` just before git lists the index and with `true` once it has.
#[cfg(test)]
type AroundListing = Box<dyn FnMut(bool)>;
#[cfg(test)]
thread_local! {
    static AROUND_LISTING: std::cell::RefCell<Option<AroundListing>> = const { std::cell::RefCell::new(None) };
}
#[cfg(test)]
fn around_listing(after: bool) {
    AROUND_LISTING.with(|hook| {
        if let Some(hook) = hook.borrow_mut().as_mut() {
            hook(after);
        }
    });
}

/// The submodules git lists in an index: the checkout's own, or `copy` of it ([`gitlinks`]). `ls-files --stage` reads only the index,
/// no file and no submodule, so it needs no filter question.
fn list_gitlinks(
    dir: &Path,
    pinned: &Pin,
    copy: Option<&Path>,
    read: LinkRead,
) -> Result<Vec<String>, GitError> {
    let mut command = plain_hardened(dir, pinned.clone());
    if let Some(copy) = copy {
        command.command.env("GIT_INDEX_FILE", copy);
    }
    command.args(["ls-files", "--stage", "-z", "--full-name", "--", ":/"]);
    let out = match read {
        LinkRead::Ordinary(until) => command.output_until(until)?,
        LinkRead::Cleanup(until) => workspace_output(&mut command, until)?,
    };
    if !out.status.success() {
        return Err(GitError::Command {
            args: "ls-files --stage".into(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        });
    }
    let mut links = Vec::new();
    // `mode oid stage<TAB>name` entries; a submodule's mode is 160000.
    for entry in out.stdout.split(|b| *b == 0) {
        let Some(rest) = entry.strip_prefix(b"160000 ") else {
            continue;
        };
        let name = rest
            .iter()
            .position(|b| *b == b'\t')
            .and_then(|tab| std::str::from_utf8(&rest[tab + 1..]).ok());
        // A name that is not UTF-8 cannot be looked at here: refused, never skipped.
        let Some(name) = name else {
            return Err(GitError::LinksMoved(dir.to_path_buf()));
        };
        links.push(name.to_owned());
    }
    Ok(links)
}

/// Whether every checked-out submodule of the checkout keeps its Git data where git itself puts it (G019, F2410). A submodule's `.git`
/// is a plain file naming a folder below the pinned admin folder's `modules` (`.git/modules/<name>` in a checkout,
/// `.git/worktrees/<name>/modules/<name>` in a linked worktree), or a plain folder of its own; either Git folder must pass
/// [`self_contained`] (no `commondir`, alternates or link at its refs, `HEAD`, `config` and the rest). A `.git` that is a link or
/// anything else, or a name git would follow elsewhere, is a refusal. A submodule that is not checked out (no `.git`) is not looked at:
/// git does not look either.
fn submodules_contained(dir: &Path, pinned: &Pin, read: LinkRead) -> Result<(), GitError> {
    let (admin, work) = match pinned {
        Pin::Dirs(admin, _, work, _) => (admin, work),
        Pin::Plain(git_dir, work, _, _) => (git_dir, work),
        Pin::Refused => return Err(GitError::NotARepository(dir.to_path_buf())),
        Pin::Moved => return Err(GitError::LinksMoved(dir.to_path_buf())),
    };
    let links = gitlinks(dir, pinned, admin, read)?;
    if links.is_empty() {
        return Ok(());
    }
    let modules = admin.join("modules");
    let modules = std::fs::symlink_metadata(&modules)
        .ok()
        .filter(|meta| meta.is_dir() && !is_link(meta))
        .and_then(|_| agora_platform::canonicalize_plain(&modules).ok());
    let held = |name: &String| {
        let dotgit = work.join(name).join(".git");
        match std::fs::symlink_metadata(&dotgit) {
            Err(e) => e.kind() == std::io::ErrorKind::NotFound,
            Ok(meta) if is_link(&meta) => false,
            Ok(meta) if meta.is_dir() => self_contained(&dotgit),
            Ok(meta) if meta.is_file() => match (gitfile_target(&dotgit), &modules) {
                (Some(git_dir), Some(modules)) => {
                    git_dir != *modules && git_dir.starts_with(modules) && self_contained(&git_dir)
                }
                _ => false,
            },
            Ok(_) => false,
        }
    };
    if links.iter().all(held) {
        Ok(())
    } else {
        Err(GitError::LinksMoved(dir.to_path_buf()))
    }
}

// Timed setup questions need complete bytes (including non-UTF-8 paths), and the
// exit code distinguishes an empty answer from a refusal. Never parse a partial answer.
fn output_until(
    command: &mut Command,
    until: Option<std::time::Instant>,
) -> Result<std::process::Output, GitError> {
    use std::process::Stdio;
    if until.is_none() {
        return command.output().map_err(|error| not_run(&error));
    }
    check_time(until)?;
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let (mut child, tree) =
        agora_platform::spawn_git_reader(command, true).map_err(|error| not_run(&error))?;
    let (stdout, cut, status) = finish_capped(&mut child, tree.as_ref(), u64::MAX, until)?;
    if cut {
        return Err(GitError::TimedOut);
    }
    Ok(std::process::Output {
        stdout,
        status,
        stderr: Vec::new(),
    })
}

fn check_time(until: Option<std::time::Instant>) -> Result<(), GitError> {
    if time_up(until) {
        return Err(GitError::TimedOut);
    }
    Ok(())
}

pub(crate) struct GitCommand {
    command: Command,
    pinned: Pin,
    dir: PathBuf,
}

impl GitCommand {
    pub(crate) fn args(
        &mut self,
        args: impl IntoIterator<Item = impl AsRef<std::ffi::OsStr>>,
    ) -> &mut Self {
        self.command.args(args);
        #[cfg(test)]
        tests::stall_git(&mut self.command);
        self
    }

    pub(crate) fn output(&mut self) -> Result<std::process::Output, GitError> {
        self.output_until(None)
    }

    fn output_until(
        &mut self,
        until: Option<std::time::Instant>,
    ) -> Result<std::process::Output, GitError> {
        self.verify()?;
        check_time(until)?;
        #[cfg(test)]
        GIT_STARTS.with(|n| n.set(n.get() + 1));
        let output = output_until(&mut self.command, until);
        self.verify()?;
        output
    }

    fn spawn_piped(&mut self) -> Result<agora_platform::GitReader, GitError> {
        self.spawn_reader(None).map(|(child, _)| child)
    }

    fn spawn_reader(
        &mut self,
        until: Option<std::time::Instant>,
    ) -> Result<(agora_platform::GitReader, Option<agora_platform::ChildTree>), GitError> {
        self.verify()?;
        check_time(until)?;
        #[cfg(test)]
        GIT_STARTS.with(|n| n.set(n.get() + 1));
        self.command
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null());
        agora_platform::spawn_git_reader(&mut self.command, until.is_some())
            .map_err(|error| not_run(&error))
    }

    fn verify(&self) -> Result<(), GitError> {
        debug_assert!(
            !diff_index::is_diff(self.command.get_args())
                || self
                    .command
                    .get_envs()
                    .any(|(key, value)| key == "GIT_INDEX_FILE" && value.is_some()),
            "a porcelain diff needs its private index"
        );
        verify_pin(&self.pinned, &self.dir)
    }
}

/// Set explicit Git and work tree paths so Git cannot discover a different repository or follow
/// a rewritten `.git` file. Git can still consult the linked worktree's admin `commondir` when
/// resolving branch refs (see [`links_hold`]). [`GitCommand`] checks the pin before starting Git
/// and after reading output. A refused pin prevents the command from starting.
fn plain_hardened(dir: &Path, pinned: Pin) -> GitCommand {
    let mut c = agora_platform::git_command();
    if agora_platform::GIT_NEEDS_LONG_PATHS {
        c.args(["-c", "core.longpaths=true"]);
    }
    c.args(HARDENED)
        .arg("-C")
        .arg(dir)
        .env("LC_ALL", "C")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_COMMITTER_NAME", NODE_IDENT.0)
        .env("GIT_COMMITTER_EMAIL", NODE_IDENT.1)
        .env("GIT_AUTHOR_NAME", NODE_IDENT.0)
        .env("GIT_AUTHOR_EMAIL", NODE_IDENT.1)
        .env_remove("GIT_CONFIG_COUNT")
        .env_remove("GIT_ALTERNATE_OBJECT_DIRECTORIES")
        .env_remove("GIT_OBJECT_DIRECTORY")
        .env_remove("GIT_DIR")
        .env_remove("GIT_COMMON_DIR")
        .env_remove("GIT_WORK_TREE");
    match &pinned {
        Pin::Refused | Pin::Moved => {}
        Pin::Dirs(admin, common, work, _) => {
            c.env("GIT_DIR", admin)
                .env("GIT_COMMON_DIR", common)
                .env("GIT_WORK_TREE", work);
        }
        Pin::Plain(git_dir, work, _, _) => {
            // GIT_COMMON_DIR too: a `commondir` written and taken away again while the command runs (between the two checks) then
            // cannot bring another repository's config or objects; git still reads refs through it (see [`links_hold`]).
            c.env("GIT_DIR", git_dir)
                .env("GIT_COMMON_DIR", git_dir)
                .env("GIT_WORK_TREE", work);
        }
    }
    GitCommand {
        command: c,
        pinned,
        dir: dir.to_path_buf(),
    }
}

/// The filter-driver keys to blank, from `git config --show-scope --name-only -z` output (`scope NUL key NUL` pairs): those set in the
/// repository's own config (`local`, `worktree`, and what they include), which an agent can write. The user's global and system
/// filters (Git LFS) are kept. `None` when one of them is not UTF-8 and so cannot be named back to git.
fn repository_filters(out: &[u8]) -> Option<Vec<String>> {
    let fields: Vec<&[u8]> = out.split(|b| *b == 0).collect();
    fields
        .as_chunks::<2>()
        .0
        .iter()
        .filter(|[scope, _]| matches!(*scope, b"local" | b"worktree"))
        .map(|[_, key]| std::str::from_utf8(key).ok().map(str::to_owned))
        .collect()
}

/// [`plain_hardened`] for a command that only reads or moves refs and never reads a file's contents (`rev-parse`, `rev-list`,
/// `log` without a patch, `show-ref`, `symbolic-ref`, `update-ref`, `remote`, `worktree list`): a filter driver runs only when git
/// hashes or checks out a file, so these skip the filter question and cost one git process instead of two (about a second each on
/// Windows). Anything that can touch a file's contents (`status`, `diff`, `add`, `worktree add`/`remove`, `ls-files`) goes
/// through [`hardened`]. A `log` format must not ask for signatures (`%G?` and friends; measured: with them, or with the default
/// format, `log.showSignature` + `gpg.program` from the repository's config runs that program).
pub(crate) fn refs_only(dir: &Path) -> GitCommand {
    plain_hardened(dir, pin(dir))
}

/// [`git`] for the commands [`refs_only`] names.
/// ADR-0172: the folder's `origin` URL as git reads it (no network), or `None`.
pub(crate) fn origin_url(dir: &Path) -> Option<String> {
    git_refs(dir, &["remote", "get-url", "origin"])
        .ok()
        .map(|url| url.trim().to_owned())
        .filter(|url| !url.is_empty())
}

fn git_refs(dir: &Path, args: &[&str]) -> Result<String, GitError> {
    run(refs_only(dir), args)
}

fn git(dir: &Path, args: &[&str]) -> Result<String, GitError> {
    run(hardened(dir), args)
}

/// [`run`] stopped at `until` when one is given (t-5165): `None` when the time ran out first; git is then killed and reaped. A git
/// that fails answers its args with no stderr (it is not read on this path).
fn run_until(
    mut command: GitCommand,
    args: &[&str],
    until: Option<std::time::Instant>,
) -> Result<Option<String>, GitError> {
    if until.is_none() {
        return run(command, args).map(Some);
    }
    let index = diff_index::begin(&mut command, args, until)?;
    let (mut child, tree) = command.args(args).spawn_reader(until)?;
    let (out, timed_out, status) = finish_capped(&mut child, tree.as_ref(), u64::MAX, until)?;
    command.verify()?;
    if !timed_out && status.success() {
        if let Some(index) = index {
            index.keep();
        }
    }
    if timed_out {
        Ok(None)
    } else if status.success() {
        Ok(Some(String::from_utf8_lossy(&out).into_owned()))
    } else {
        Err(GitError::Command {
            args: args.join(" "),
            stderr: String::new(),
        })
    }
}

fn run(mut command: GitCommand, args: &[&str]) -> Result<String, GitError> {
    let index = diff_index::begin(&mut command, args, None)?;
    let out = command.args(args).output()?;
    if out.status.success() {
        if let Some(index) = index {
            index.keep();
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(GitError::Command {
            args: args.join(" "),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        })
    }
}

/// Find the checkout containing `path` and compute its machine-independent project identity. In a worktree this node made, the root is
/// that worktree and the project the one of the checkout it was made from, recorded before its agent ran ([`MADE`]): its agent can
/// move its branch to a root commit of its own or change the remote, and neither makes it another project.
pub fn discover_checkout(path: &Path) -> Result<CheckoutInfo, GitError> {
    if let Some(Made {
        work,
        project: Some(project),
        ..
    }) = made_dirs(path)
    {
        return Ok(CheckoutInfo {
            root: work,
            project,
        });
    }
    with_links(path, || compute_checkout(path)).map_err(unanswered)
}

/// How long a node's start waits for Git's answers about its own projects, all of them together. Git reads a project's whole history for
/// it, so a large one on a slow disk takes seconds; what takes this long does not answer (a network drive that is gone). A new release
/// that does not say it is up within `UPDATE_START_WAIT` (60 s, `crates/agora/src/supervise.rs`) is put back, so this and
/// the folder coverage look (`FOLDERS_WAIT` in [`crate::daemon`]) stay below that. The complete startup identity, including its portable
/// id, is read within this budget; the resume worker's first round no longer holds the control socket back.
pub(crate) const CHECKOUTS_WAIT: std::time::Duration = std::time::Duration::from_secs(40);

/// [`discover_checkout`] for project checks such as the doctor, in input order: four at a time (t-13820).
/// One without an answer after [`CHECKOUTS_WAIT`] is [`GitError::TimedOut`]. Node startup uses the same budget for its complete identity look.
pub(crate) fn discover_checkouts(projects: &[PathBuf]) -> Vec<Result<CheckoutInfo, GitError>> {
    asked_within(projects, CHECKOUTS_WAIT, discover_checkout)
}

/// `ask` about each of `paths`, for at most `limit` altogether: four at a time, and every one still in the queue at once when no answer came
/// for a quarter of it (the four hang, and the others may well answer). A thread past the limit is left behind and not waited for: it hangs
/// in the system (as the Git it started may), where nothing can end it. A thread that cannot be started leaves that folder unresolved:
/// looking it up on this caller would escape the wait bound.
pub(crate) fn asked_within<T: Send + 'static>(
    paths: &[PathBuf],
    limit: std::time::Duration,
    ask: impl Fn(&Path) -> Result<T, GitError> + Clone + Send + 'static,
) -> Vec<Result<T, GitError>> {
    asked_within_starting(paths, limit, ask, |job| {
        std::thread::Builder::new()
            .name("checkout".into())
            .spawn(job)
            .map(|_| ())
    })
}

fn asked_within_starting<T: Send + 'static>(
    paths: &[PathBuf],
    limit: std::time::Duration,
    ask: impl Fn(&Path) -> Result<T, GitError> + Clone + Send + 'static,
    mut start: impl FnMut(Box<dyn FnOnce() + Send>) -> std::io::Result<()>,
) -> Vec<Result<T, GitError>> {
    let until = std::time::Instant::now() + limit;
    let mut answers: Vec<Option<Result<T, GitError>>> = paths.iter().map(|_| None).collect();
    let (tell, told) = std::sync::mpsc::channel();
    let (mut next, mut running, mut together) = (0, 0, 4);
    loop {
        while next < paths.len() && running < together {
            let (at, path) = (next, paths[next].clone());
            let (its_ask, its_tell) = (ask.clone(), tell.clone());
            let begun = start(Box::new(move || {
                let _ = its_tell.send((at, its_ask(&path)));
            }));
            match begun {
                Ok(_) => running += 1,
                Err(_) => answers[at] = Some(Err(GitError::TimedOut)),
            }
            next += 1;
        }
        let left = until.saturating_duration_since(std::time::Instant::now());
        if running == 0 {
            break;
        }
        match told.recv_timeout(left.min(limit / 4)) {
            Ok((at, answer)) => {
                answers[at] = Some(answer);
                running -= 1;
            }
            Err(_) if std::time::Instant::now() >= until => break,
            Err(_) => together = usize::MAX,
        }
    }
    answers
        .into_iter()
        .map(|a| a.unwrap_or(Err(GitError::TimedOut)))
        .collect()
}

/// Explain a refused separate worktree only after discovery failed. Ask on the node, whose PATH
/// can differ from the calling terminal's. Keep the same pin checks as discovery for every ref read.
pub(crate) fn worktree_failure(dir: &Path) -> &'static str {
    worktree_failure_with(dir, agora_platform::git_command())
}

fn worktree_failure_with(dir: &Path, mut git: Command) -> &'static str {
    if !agora_platform::no_console_window(&mut git)
        .arg("--version")
        .output()
        .is_ok_and(|out| out.status.success())
    {
        return "git_missing";
    }
    if git_refs(dir, &["symbolic-ref", "--quiet", "HEAD"]).is_ok()
        && refs_only(dir)
            .args(["rev-parse", "--verify", "--quiet", "HEAD"])
            .output()
            .is_ok_and(|out| out.status.code() == Some(1))
    {
        return "no_commit";
    }
    "no_checkout"
}

/// The root of the checkout `path` is in, for a caller that needs only that: read from the folders themselves, as every Git command's
/// pin is ([`pin`]), so no Git runs for it (t-13820: a node's start asks this for each agent it takes up again). `None` outside a
/// checkout, and for one whose `.git` is refused.
pub(crate) fn checkout_root(path: &Path) -> Option<PathBuf> {
    match pin(path) {
        Pin::Refused | Pin::Moved => None,
        Pin::Dirs(_, _, work, _) | Pin::Plain(_, work, ..) => Some(work),
    }
}

fn compute_checkout(path: &Path) -> Result<CheckoutInfo, GitError> {
    // The identity queries are asked at `path` side by side with the root query. When `path` is the checkout's root (a project's own
    // folder, as a rule) those are the answers asked at the root, and the start saves one serial git round (about 50 ms each on
    // Windows, where a git process is slow to start). Otherwise they are dropped and asked again at the root, as before: the `.git`
    // checks in `git_command` must see the checkout's own `.git` (a linked `.git` is refused even when asked from a subfolder). A thread
    // that cannot be started is no error: that query then runs in order instead.
    let (top, early) = std::thread::scope(|s| {
        let early = std::thread::Builder::new()
            .spawn_scoped(s, || identity_queries(path))
            .ok();
        let top = git_refs(path, &["rev-parse", "--show-toplevel"]);
        (top, early.and_then(|h| h.join().ok()))
    });
    let root = top.map_err(|e| match unanswered(e) {
        e @ GitError::NoRoom { .. } => e,
        _ => GitError::NotARepository(path.to_path_buf()),
    })?;
    // Rebuilt from its parts so it uses this system's separator: git for Windows answers `C:/...`.
    let root = root.strip_suffix('\n').unwrap_or(&root);
    let root: PathBuf = Path::new(root).components().collect();
    let (roots, remote) = match early {
        Some(answers) if same_folder(path, &root) => answers,
        _ => identity_queries(&root),
    };
    // A repository can have several root commits; the lexicographically smallest is a stable choice.
    let roots = roots.map_err(unanswered)?;
    // A checkout without `origin` has none. One that could not be asked is not such a checkout: without its remote it would be
    // another project, and a first start would record that one.
    let remote = match remote.map_err(unanswered) {
        Ok(url) => Some(url),
        Err(e @ GitError::NoRoom { .. }) => return Err(e),
        Err(_) => None,
    };
    let root_commit = roots
        .lines()
        .min()
        .ok_or_else(|| GitError::NotARepository(root.clone()))?
        .to_string();
    let project = ProjectId::new(remote.as_deref().map(str::trim), &root_commit)
        .or_else(|_| ProjectId::new(None, &root_commit))
        .map_err(|_| GitError::NotARepository(root.clone()))?;
    Ok(CheckoutInfo { root, project })
}

/// The two identity queries of a checkout asked at `dir`: its root commits and its `origin` URL, side by side (one serial git spawn
/// less, which shows on Windows).
fn identity_queries(dir: &Path) -> (Result<String, GitError>, Result<String, GitError>) {
    let query_remote = || git_refs(dir, &["remote", "get-url", "origin"]);
    std::thread::scope(|s| {
        let remote = std::thread::Builder::new()
            .spawn_scoped(s, query_remote)
            .ok();
        let roots = git_refs(dir, &["rev-list", "--max-parents=0", "HEAD"]);
        let remote = match remote {
            Some(handle) => handle.join().unwrap_or_else(|_| query_remote()),
            None => query_remote(),
        };
        (roots, remote)
    })
}

/// `a` and `b` are one folder (both resolve to the same path); false when either cannot be resolved.
fn same_folder(a: &Path, b: &Path) -> bool {
    matches!((std::fs::canonicalize(a), std::fs::canonicalize(b)), (Ok(x), Ok(y)) if x == y)
}

/// Create a worktree at `path` on a new branch `branch`, starting from `base` (default: HEAD).
pub fn create_worktree(
    checkout: &Path,
    path: &Path,
    branch: &str,
    base: Option<&str>,
) -> Result<(), GitError> {
    // Reuse the domain rules for branch names before they reach git.
    let probe = agora_core::Checkout {
        id: agora_core::CheckoutId::new("probe"),
        project: ProjectId::new(None, &"0".repeat(40))
            .map_err(|_| GitError::InvalidBranch(branch.into()))?,
        node: agora_core::NodeId::new("probe"),
        path: String::new(),
    };
    Worktree::new(agora_core::WorktreeId::new("probe"), &probe, "", branch)
        .map_err(|WorktreeError::InvalidBranch| GitError::InvalidBranch(branch.into()))?;
    if branch_exists(checkout, branch)? {
        return Err(GitError::BranchExists(branch.into()));
    }
    let path = path.to_string_lossy();
    let mut args = vec!["worktree", "add", "-b", branch, "--", path.as_ref()];
    if let Some(base) = base {
        if base.starts_with('-') {
            return Err(GitError::InvalidBranch(base.into()));
        }
        args.push(base);
    }
    // t-5315: the new branch's log, never written through a link an agent of this checkout may have put on its way. Its ref and the
    // config (a base sets the upstream) are the pin's ([`links_free`]). The look once git has run is the start's
    // ([`create_start_worktree`]), which can take back what git made.
    ref_paths::refuse_linked(&pinned_common(checkout)?, &[branch_log(branch)])?;
    git(checkout, &args)?;
    record_made(Path::new(path.as_ref()), Some(checkout));
    Ok(())
}

/// Where git keeps `branch`'s log, relative to the shared Git folder.
fn branch_log(branch: &str) -> String {
    format!("logs/refs/heads/{branch}")
}

/// The shared Git folder the node's git is pinned to for `dir` (t-5315): a linked worktree's recorded shared folder, or a plain
/// checkout's own Git folder.
fn pinned_common(dir: &Path) -> Result<PathBuf, GitError> {
    match pin(dir) {
        Pin::Refused => Err(GitError::NotARepository(dir.to_path_buf())),
        Pin::Moved => Err(GitError::LinksMoved(dir.to_path_buf())),
        Pin::Dirs(_, common, _, _) => Ok(common),
        Pin::Plain(git_dir, ..) => Ok(git_dir),
    }
}

/// Receipt for a worktree made for one pending start. Ordinary worktree removal never deletes a branch.
pub(crate) struct StartWorktree {
    checkout: PathBuf,
    worktree: PathBuf,
    branch: String,
    initial: String,
}

/// Snapshot the base before creation, so later commits cannot be mistaken for disposable initial state.
/// Git still receives the original base expression to preserve its upstream setup; a moving base conservatively keeps the branch.
pub(crate) fn create_start_worktree(
    checkout: &Path,
    worktree: &Path,
    branch: &str,
    base: Option<&str>,
) -> Result<StartWorktree, GitError> {
    let expression = base.unwrap_or("HEAD");
    if expression.starts_with('-') {
        return Err(GitError::InvalidBranch(expression.into()));
    }
    let initial = git_refs(
        checkout,
        &[
            "rev-parse",
            "--verify",
            "--end-of-options",
            &format!("{expression}^{{commit}}"),
        ],
    )?
    .trim()
    .to_owned();
    // t-5359: git makes the new branch before the worktree and keeps it when the worktree cannot be made (its folder is there, or a
    // link or a file stands at `.git/worktrees`), so a retry would find it taken. A branch that was not there before this start is
    // its own to take back; one that was is never touched.
    if branch_exists(checkout, branch)? {
        return Err(GitError::BranchExists(branch.into()));
    }
    let common = pinned_common(checkout)?;
    let start = StartWorktree {
        checkout: checkout.to_path_buf(),
        worktree: worktree.to_path_buf(),
        branch: branch.to_owned(),
        initial,
    };
    if let Err(e) = create_worktree(checkout, worktree, branch, base) {
        // Nothing of the worktree is removed: its folder may be one that was there before. The branch goes only on the rollback's
        // terms (direct, unused, still at the initial commit); a failure to take it back leaves it, as before, behind the first error.
        let _ = start.delete_branch();
        return Err(e);
    }
    start.unlinked_after(&common)
}

impl StartWorktree {
    /// t-5315: the look once git has made the branch. A link put on the way to its log while git ran (git followed it) takes the start
    /// back, so the worktree and branch are not left behind; the rollback's own look keeps the log's deletion off that link, and a
    /// branch it cannot delete so stays.
    fn unlinked_after(self, common: &Path) -> Result<Self, GitError> {
        match ref_paths::refuse_linked(common, &[branch_log(&self.branch)]) {
            Ok(()) => Ok(self),
            Err(refused) => {
                let _ = self.rollback();
                Err(refused)
            }
        }
    }

    /// Where the worktree was made.
    pub(crate) fn path(&self) -> &Path {
        &self.worktree
    }

    /// Remove this failed start's worktree first, then its branch only if still unused and at the initial commit.
    /// Changed, symbolic or checked-out branches are kept; a ref lock makes the commit comparison and deletion atomic.
    pub(crate) fn rollback(self) -> Result<(), GitError> {
        remove_worktree(&self.checkout, &self.worktree, true)?;
        self.delete_branch()
    }

    /// Delete this start's branch only if it is still a direct ref, checked out nowhere, and at the initial commit.
    fn delete_branch(&self) -> Result<(), GitError> {
        let reference = format!("refs/heads/{}", self.branch);
        let checked_out = format!("branch {reference}");
        if git_refs(&self.checkout, &["worktree", "list", "--porcelain", "-z"])?
            .split('\0')
            .any(|field| field == checked_out)
        {
            return Ok(());
        }
        // Exit 1 means a direct ref. A symbolic ref or an inspection error must not authorize deletion.
        let symbolic = refs_only(&self.checkout)
            .args(["symbolic-ref", "--quiet", &reference])
            .output()?;
        if symbolic.status.code() != Some(1) {
            return Ok(());
        }
        // t-5315: deleting the ref deletes its log, never through a link on its way (a folder link would have git delete a file of
        // the same name elsewhere). The ref and `packed-refs` are the pin's ([`links_free`]).
        let common = pinned_common(&self.checkout)?;
        let written = [branch_log(&self.branch)];
        ref_paths::refuse_linked(&common, &written)?;
        // Never follow a symbolic ref even if another process rewrites it after the check above.
        git_refs(
            &self.checkout,
            &["update-ref", "--no-deref", "-d", &reference, &self.initial],
        )?;
        ref_paths::refuse_linked(&common, &written)
    }
}

fn branch_exists(dir: &Path, branch: &str) -> Result<bool, GitError> {
    match git_refs(
        dir,
        &[
            "show-ref",
            "--verify",
            "--quiet",
            &format!("refs/heads/{branch}"),
        ],
    ) {
        Ok(_) => Ok(true),
        Err(GitError::Command { .. }) => Ok(false),
        Err(e) => Err(e),
    }
}

/// Passed to every `status` and `diff` the node runs: git looks inside a submodule with that submodule's own config, whose filter
/// drivers [`hardened`] does not see (measured: a clean filter planted in `.git/modules/<name>/config` ran on the node's `status`).
/// A submodule moved to another commit still shows; edits inside it do not. [`remove_worktree`] refuses a worktree with a checked-out
/// submodule unless forced ([`has_submodules`], what git itself refuses without `--force`), so it loses nothing.
const SUBMODULE_COMMITS_ONLY: &str = "--ignore-submodules=dirty";

fn is_dirty(worktree: &Path, until: Instant) -> Result<bool, GitError> {
    Ok(!workspace_read(
        until,
        worktree,
        &["status", "--porcelain", SUBMODULE_COMMITS_ONLY],
    )?
    .trim_ascii()
    .is_empty())
}

/// Whether the index tells git not to look at a tracked file that may hold an edit: `assume-unchanged` (`git ls-files -v` shows its
/// letter in lower case), or `skip-worktree` on a file that is on the disk (a sparse checkout leaves its files out, and a flag on a file
/// that is not there hides nothing). `git status` and `git worktree remove` see neither, so what they call clean could lose an edit
/// (evidence audit F3, T72). Any such file keeps the worktree.
fn hides_changes(worktree: &Path, until: Instant) -> Result<bool, GitError> {
    let listing = workspace_read(until, worktree, &["ls-files", "-v", "-z"])?;
    for entry in listing.split(|b| *b == 0).filter(|e| !e.is_empty()) {
        // Ordinary tracked names need no decoding. Never look up a skipped file under a lossy spelling.
        let [tag, b' ', name @ ..] = entry else {
            return Ok(true);
        };
        if tag.is_ascii_lowercase() {
            return Ok(true);
        }
        if *tag == b'S' {
            let Ok(path) = std::str::from_utf8(name) else {
                return Ok(true);
            };
            if present(std::fs::symlink_metadata(worktree.join(path)))? {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// The branch checked out in a worktree (`None` when HEAD is detached).
fn current_branch(worktree: &Path, until: Instant) -> Result<Option<String>, GitError> {
    let out = workspace_output(
        refs_only(worktree).args(["symbolic-ref", "--quiet", "--short", "HEAD"]),
        until,
    )?;
    match out.status.code() {
        Some(0) => Ok(Some(
            std::str::from_utf8(&out.stdout)
                .map_err(|_| GitError::Io(String::new()))?
                .trim()
                .to_owned(),
        )),
        Some(1) => Ok(None),
        _ => Err(GitError::Command {
            args: "symbolic-ref".into(),
            stderr: String::new(),
        }),
    }
}

/// t-15605: where a task's agent stands: its branch (empty when HEAD is detached) and the commit, or which look ran out of time. A
/// first look that timed out leaves both empty, never a branch taken for a detached HEAD; a late second one leaves only the commit
/// empty.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct TaskPosition {
    pub branch: String,
    pub head: String,
    /// The Git look that did not answer within [`agora_platform::GIT_LOOK_DEADLINE`]: `symbolic-ref` or `rev-parse`.
    pub timed_out: Option<&'static str>,
}

/// [`TaskPosition`] of `worktree`, both looks within one [`agora_platform::GIT_LOOK_DEADLINE`] (3 s, 4 s on Windows, where a Git start
/// can take a good part of a second under load).
pub(crate) fn task_position(worktree: &Path) -> TaskPosition {
    task_position_until(
        worktree,
        std::time::Instant::now() + agora_platform::GIT_LOOK_DEADLINE,
    )
}

fn task_position_until(worktree: &Path, deadline: std::time::Instant) -> TaskPosition {
    with_links(worktree, || {
        let timed_out = |look| TaskPosition {
            timed_out: Some(look),
            ..TaskPosition::default()
        };
        let branch = match task_ref(
            worktree,
            &["symbolic-ref", "--quiet", "--short", "HEAD"],
            deadline,
        ) {
            Ok(branch) => branch,
            Err(GitError::TimedOut) => return Ok(timed_out("symbolic-ref")),
            // Not a branch: a detached HEAD (or no checkout, which the next look says).
            Err(_) => String::new(),
        };
        let reference = if branch.is_empty() {
            "HEAD".into()
        } else {
            format!("refs/heads/{branch}")
        };
        let head = match task_ref(
            worktree,
            &["rev-parse", "--verify", "--end-of-options", &reference],
            deadline,
        ) {
            Ok(head) => head,
            // The branch is known and true; only its commit is not (a card then shows the branch and no History).
            Err(GitError::TimedOut) => {
                return Ok(TaskPosition {
                    branch,
                    ..timed_out("rev-parse")
                })
            }
            Err(_) => String::new(),
        };
        Ok(TaskPosition {
            branch,
            head,
            timed_out: None,
        })
    })
    .unwrap_or_default()
}

/// What a checkout holds of a task checkpoint's refs (ADR-0156 decision 9): every commit, and the branch, or the first one it lacks.
#[cfg_attr(not(test), allow(dead_code))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CheckpointReach {
    Reachable,
    /// Every commit is held, and the branch only at the private ref this look's own fetch just wrote (t-3933): the target's prompt
    /// names it, since the checkout has no branch of that name to check out.
    Fetched(String),
    /// The first commit or branch the checkout does not hold, as the checkpoint names it.
    Missing(String),
    /// t-5325: something is missing, and the fetch for it was refused because `<ref>.lock` of the node's private ref, at this path,
    /// stayed taken (a git that crashed while writing it left it; the person removes it).
    Locked(PathBuf),
}

/// The most remotes a branch is looked for under (`refs/remotes/<remote>/<branch>`); a checkout with more is looked at under the first.
const CHECKPOINT_REMOTES: usize = 8;

/// Whether `checkout` holds each commit a checkpoint names (as a commit object) and its branch (`refs/heads/<branch>`, or a remote's
/// `refs/remotes/<remote>/<branch>`). Read only, from what the checkout already has: no fetch, and `GIT_NO_LAZY_FETCH` keeps a partial
/// clone from fetching a missing object. The names were checked by `agora_core::task_transfer` (full object names, a git branch name)
/// and go after `--end-of-options`; the whole look is bounded by one deadline ([`agora_platform::GIT_LOOK_DEADLINE`]: 3 s, 4 s on
/// Windows, where each of its Git starts costs far more).
// Called by the node board's transfer (t-3205 S5); until then only its test uses it.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn checkpoint_reach(
    checkout: &Path,
    commits: &[String],
    branch: &str,
) -> Result<CheckpointReach, GitError> {
    checkpoint_reach_at(
        checkout,
        commits,
        branch,
        None,
        agora_platform::GIT_LOOK_DEADLINE,
    )
}

/// [`checkpoint_reach`], where the branch also counts as held at `fetched`: the private ref the node's own fetch just wrote from the
/// remote's branch ([`checkpoint_fetch`]), named only when that fetch succeeded, so an older one never counts; within `wait`.
fn checkpoint_reach_at(
    checkout: &Path,
    commits: &[String],
    branch: &str,
    fetched: Option<&str>,
    wait: std::time::Duration,
) -> Result<CheckpointReach, GitError> {
    use std::time::Instant;
    let deadline = Instant::now() + wait;
    // Checked again here, before any git call: a name the writer would have refused is missing, never passed to git.
    use agora_core::task_transfer::{branch_ok, object_name_ok};
    if let Some(bad) = commits.iter().find(|c| !object_name_ok(c)) {
        return Ok(CheckpointReach::Missing(bad.clone()));
    }
    if !branch.is_empty() && !branch_ok(branch) {
        return Ok(CheckpointReach::Missing(branch.to_owned()));
    }
    with_links(checkout, || {
        // One Git start answers every commit, the branch and the fetched ref (t-14213: one start per name took seconds on a loaded
        // Windows machine); the answers are taken in the order the names were asked one by one before.
        let mut names: Vec<String> = commits.iter().map(|c| format!("{c}^{{commit}}")).collect();
        if !branch.is_empty() {
            names.push(format!("refs/heads/{branch}^{{commit}}"));
            if let Some(fetched) = fetched {
                names.push(format!("{fetched}^{{commit}}"));
            }
        }
        let held = held_commits(checkout, &names, deadline)?;
        if let Some(i) = held.iter().take(commits.len()).position(|h| !h) {
            return Ok(CheckpointReach::Missing(commits[i].clone()));
        }
        if branch.is_empty() || held[commits.len()] {
            return Ok(CheckpointReach::Reachable);
        }
        if let Some(fetched) = fetched {
            if held[commits.len() + 1] {
                return Ok(CheckpointReach::Fetched(fetched.to_owned()));
            }
        }
        let remotes = task_ref(checkout, &["remote"], deadline)?;
        let names: Vec<String> = remotes
            .lines()
            .map(str::trim)
            .filter(|r| branch_ok(r) && !r.contains('/'))
            .take(CHECKPOINT_REMOTES)
            .map(|remote| format!("refs/remotes/{remote}/{branch}^{{commit}}"))
            .collect();
        if held_commits(checkout, &names, deadline)?.contains(&true) {
            return Ok(CheckpointReach::Reachable);
        }
        Ok(CheckpointReach::Missing(branch.to_owned()))
    })
}

/// The most bytes of names one `git cat-file --batch-check` is given: it and its answer (a name and ` missing` at most, per line) stay
/// within any pipe's buffer (4 KiB on Windows), so writing the names before Git reads, and reading the answer only once it has
/// exited, never waits on the other side. A name is at most about 430 bytes (a remote and a branch of 200 each).
const BATCH_INPUT_MAX: usize = 2048;

/// Whether each of `names` (revisions that peel to a commit, `<name>^{commit}`, checked before: no space, `:` or line break) is a commit
/// the checkout at `dir` holds, in order, read only and from what it already has (`GIT_NO_LAZY_FETCH`: a partial clone's missing object
/// stays missing): one `git cat-file --batch-check` per [`BATCH_INPUT_MAX`] bytes of names, within `deadline`; where the batch fails, one
/// `git rev-parse --verify` per name of it.
fn held_commits(
    dir: &Path,
    names: &[String],
    deadline: std::time::Instant,
) -> Result<Vec<bool>, GitError> {
    let mut held = Vec::with_capacity(names.len());
    let mut rest = names;
    while !rest.is_empty() {
        let mut take = 0;
        let mut input = String::new();
        while let Some(name) = rest.get(take) {
            if take > 0 && input.len() + name.len() + 1 > BATCH_INPUT_MAX {
                break;
            }
            input.push_str(name);
            input.push('\n');
            take += 1;
        }
        let mut command = refs_only(dir);
        command.command.env("GIT_NO_LAZY_FETCH", "1");
        let args = ["cat-file", "--batch-check=%(objecttype)"];
        let keep = (2 * BATCH_INPUT_MAX) as u64;
        let (status, bytes) = bounded_io(
            command,
            &args,
            deadline,
            Some(input.as_bytes()),
            std::process::Stdio::piped(),
            keep,
        )?;
        let answer = String::from_utf8_lossy(&bytes);
        let lines: Vec<&str> = answer.lines().collect();
        if status.success() && lines.len() == take {
            // `commit` for a commit it holds; `<name> missing` for any other (absent, or not a commit).
            held.extend(lines.iter().map(|line| *line == "commit"));
        } else {
            // A batch that failed (a config git cannot read, a Git that ended early) answers nothing: these names are asked one by
            // one, as before this was one start, so each answer stays what it was (a name that does not resolve is missing).
            for name in &rest[..take] {
                let one = ["rev-parse", "--verify", "--quiet", "--end-of-options", name];
                held.push(match task_ref(dir, &one, deadline) {
                    Ok(_) => true,
                    Err(GitError::Command { .. }) => false,
                    Err(e) => return Err(e),
                });
            }
        }
        rest = &rest[take..];
    }
    Ok(held)
}

// These two refs-only commands have short output. Wait for exit before
// reading it; a process that stalls or fills its pipe is stopped at the deadline.
fn task_ref(dir: &Path, args: &[&str], deadline: std::time::Instant) -> Result<String, GitError> {
    let mut command = refs_only(dir);
    command.command.env("GIT_NO_LAZY_FETCH", "1");
    let (status, bytes) = bounded(command, args, deadline, 1024)?;
    if status.success() {
        Ok(String::from_utf8_lossy(&bytes).trim().to_owned())
    } else {
        Err(GitError::Command {
            args: args.join(" "),
            stderr: String::new(),
        })
    }
}

/// Runs `command` with `args` in its own process group until it exits or `deadline` passes (then its whole tree is stopped), with no
/// input, and keeps at most `keep` bytes of its output, read once it exited (a command whose output fills its pipe waits, and is
/// stopped at the deadline). Its exit status and those bytes.
fn bounded(
    command: GitCommand,
    args: &[&str],
    deadline: std::time::Instant,
    keep: u64,
) -> Result<(std::process::ExitStatus, Vec<u8>), GitError> {
    let stdout = if keep == 0 {
        std::process::Stdio::null()
    } else {
        std::process::Stdio::piped()
    };
    bounded_output(command, args, deadline, stdout, keep)
}

fn bounded_output(
    command: GitCommand,
    args: &[&str],
    deadline: std::time::Instant,
    stdout: std::process::Stdio,
    keep: u64,
) -> Result<(std::process::ExitStatus, Vec<u8>), GitError> {
    bounded_io(command, args, deadline, None, stdout, keep)
}

#[cfg(test)]
thread_local! {
    /// How many Git processes this thread started, by [`bounded_io`] or [`GitCommand`] (a test counts the starts of one look or
    /// one diff).
    static GIT_STARTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// t-15605: the Git command in `args`, past its `-c name=value` settings (`fetch` of `-c gc.auto=0 fetch …`): what a log line names.
fn git_call<'a>(args: &[&'a str]) -> &'a str {
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match *arg {
            "-c" => {
                rest.next();
            }
            a if a.starts_with('-') => {}
            a => return a,
        }
    }
    ""
}

/// [`bounded_output`], with `input` written to Git's standard input and closed (none: no input at all). `input` must fit in a pipe's
/// buffer ([`BATCH_INPUT_MAX`]): it is written before Git reads, in this thread.
fn bounded_io(
    mut command: GitCommand,
    args: &[&str],
    deadline: std::time::Instant,
    input: Option<&[u8]>,
    stdout: std::process::Stdio,
    keep: u64,
) -> Result<(std::process::ExitStatus, Vec<u8>), GitError> {
    use std::io::Read;
    use std::time::{Duration, Instant};
    let io = |error: std::io::Error| GitError::Io(error.to_string());
    let expired = || GitError::TimedOut;
    if Instant::now() >= deadline {
        return Err(expired());
    }
    command.verify()?;
    command
        .args(args)
        .command
        .stdin(if input.is_some() {
            std::process::Stdio::piped()
        } else {
            std::process::Stdio::null()
        })
        .stdout(stdout)
        .stderr(std::process::Stdio::null());
    // Windows: git's own children (a remote helper, a credential helper, `sh`, `ssh`) are in the tree too; a process group does it on Unix.
    let (mut child, tree) =
        agora_platform::spawn_bounded_child(&mut command.command).map_err(io)?;
    #[cfg(test)]
    GIT_STARTS.with(|n| n.set(n.get() + 1));
    // Within a pipe's buffer, so this never waits for Git; a Git that already ended (a broken pipe) answers below by its status and
    // output, and dropping the pipe closes its input.
    if let (Some(input), Some(mut pipe)) = (input, child.stdin.take()) {
        use std::io::Write;
        let _ = pipe.write_all(input);
    }
    let status = loop {
        match agora_platform::try_wait_group(&mut child) {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
            result => {
                agora_platform::kill_process_tree(&mut child);
                tree.end();
                if result.is_ok() {
                    // t-15605: which call; no path or branch name.
                    let call = git_call(args);
                    crate::log_line!("git: {call} did not answer in time");
                }
                return Err(result.err().map_or_else(expired, io));
            }
        }
    };
    // What git left running (a helper that has its output) would hold the pipe open and the read below past the deadline: ended first,
    // as `try_wait_group` ends what is left in the group on Unix.
    tree.end();
    let mut bytes = Vec::new();
    if let Some(output) = child.stdout.take() {
        output.take(keep).read_to_end(&mut bytes).map_err(io)?;
    }
    command.verify()?;
    Ok((status, bytes))
}

/// Commits on `branch` that no other branch or remote has.
fn unmerged_commits(dir: &Path, branch: &str, until: Instant) -> Result<u32, GitError> {
    let tip = format!("refs/heads/{branch}");
    // For `--branches` the pattern is relative to refs/heads/.
    let exclude = format!("--exclude={branch}");
    let n = workspace_text(
        refs_only(dir),
        &[
            "rev-list",
            "--count",
            &tip,
            "--not",
            &exclude,
            "--branches",
            "--remotes",
        ],
        until,
    )?;
    // An answer that is not a number counts as some (keep the work), as for a detached HEAD.
    Ok(n.trim().parse().unwrap_or(u32::MAX))
}

/// Commits of the worktree's HEAD that no branch or remote has. An answer that is not a number counts as some (keep the work).
fn detached_commits(worktree: &Path, until: Instant) -> Result<u32, GitError> {
    let n = workspace_text(
        workspace_command(worktree, until)?,
        &[
            "rev-list",
            "--count",
            "HEAD",
            "--not",
            "--branches",
            "--remotes",
        ],
        until,
    )?;
    Ok(n.trim().parse().unwrap_or(u32::MAX))
}

/// Whether removing `worktree` without `--force` would be refused by git for its submodules (`validate_no_submodules`): its admin
/// folder holds a `modules` folder, or a submodule in its index is checked out (has a `.git`).
fn has_submodules(worktree: &Path, until: Instant) -> Result<bool, GitError> {
    let modules = workspace_text(
        refs_only(worktree),
        &["rev-parse", "--git-path", "modules"],
        until,
    )?;
    let modules = Path::new(modules.trim());
    if present(std::fs::metadata(worktree.join(modules)))? {
        return Ok(true);
    }
    // `-z` entries are `mode oid stage<TAB>name`; a submodule's mode is 160000.
    let listed = workspace_read(until, worktree, &["ls-files", "--stage", "-z"])?;
    for entry in listed
        .split(|b| *b == 0)
        .filter(|e| e.starts_with(b"160000 "))
    {
        let Some(name) = entry
            .splitn(2, |b| *b == b'\t')
            .nth(1)
            .and_then(|n| std::str::from_utf8(n).ok())
        else {
            return Ok(true);
        };
        if present(std::fs::symlink_metadata(worktree.join(name).join(".git")))? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// A clean-up may start on a cold disk and has no window reply deadline. All Git processes of one check share this time.
pub(crate) fn workspace_deadline() -> Instant {
    #[cfg(test)]
    if let Some(duration) = tests::CHECK_TIME.with(|s| s.take()) {
        return Instant::now() + duration;
    }
    Instant::now() + std::time::Duration::from_secs(120)
}

/// An unreadable folder can be omitted from a successful status. Drain both pipes, retaining only whether Git wrote a
/// diagnostic. A diagnostic disqualifies even an otherwise valid empty answer. Never put its contents in an error or log.
fn workspace_output(
    command: &mut GitCommand,
    until: Instant,
) -> Result<std::process::Output, GitError> {
    use agora_platform::{QuietPipe, Taken};
    use std::process::Stdio;
    let io = |e: std::io::Error| GitError::Io(e.to_string());
    command.verify()?;
    check_time(Some(until))?;
    let (mut child, tree) = agora_platform::spawn_bounded_child(
        command
            .command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    )
    .map_err(|e| not_run(&e))?;
    #[cfg(test)]
    GIT_STARTS.with(|n| n.set(n.get() + 1));
    let mut warned = false;
    let result = (|| {
        let missing = || GitError::Io(String::new());
        let mut out = QuietPipe::new(child.stdout.take().ok_or_else(missing)?).map_err(io)?;
        let mut err = QuietPipe::new(child.stderr.take().ok_or_else(missing)?).map_err(io)?;
        let mut stdout = Vec::new();
        let mut buf = [0; 16384];
        loop {
            check_time(Some(until))?;
            let a = out.take(&mut buf).map_err(io)?;
            if let Taken::Bytes(n) = a {
                stdout.extend_from_slice(&buf[..n]);
            }
            let b = err.take(&mut buf).map_err(io)?;
            warned |= matches!(b, Taken::Bytes(_));
            if a == Taken::Closed && b == Taken::Closed {
                if let Some(status) = agora_platform::try_wait_group(&mut child).map_err(io)? {
                    return Ok(std::process::Output {
                        status,
                        stdout,
                        stderr: Vec::new(),
                    });
                }
            }
            if !matches!(a, Taken::Bytes(_)) && !matches!(b, Taken::Bytes(_)) {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }
    })();
    tree.end();
    if result.is_err() {
        agora_platform::kill_process_tree(&mut child);
    }
    command.verify()?;
    check_time(Some(until))?;
    let output = result?;
    // Exit 1 also carries an answer for symbolic-ref and check-ignore.
    if warned && matches!(output.status.code(), Some(0 | 1)) {
        return Err(GitError::Io(String::new()));
    }
    Ok(output)
}

fn workspace_command(dir: &Path, until: Instant) -> Result<GitCommand, GitError> {
    let pinned = pin(dir);
    let out = workspace_output(&mut Filters::query(dir, &pinned), until)?;
    let filters = Filters::from_answer(out.status.code(), &out.stdout);
    Ok(hardened_with(dir, &filters, pinned, Some(until)))
}

fn workspace_text(command: GitCommand, args: &[&str], until: Instant) -> Result<String, GitError> {
    String::from_utf8(workspace_bytes(command, args, until)?)
        .map_err(|_| GitError::Io(String::new()))
}

fn workspace_bytes(
    mut command: GitCommand,
    args: &[&str],
    until: Instant,
) -> Result<Vec<u8>, GitError> {
    let out = workspace_output(command.args(args), until)?;
    if !out.status.success() {
        return Err(GitError::Command {
            args: args.join(" "),
            stderr: String::new(),
        });
    }
    Ok(out.stdout)
}

fn workspace_read(until: Instant, dir: &Path, args: &[&str]) -> Result<Vec<u8>, GitError> {
    workspace_bytes(workspace_command(dir, until)?, args, until)
}

/// Only a missing path means there is no file to protect.
fn present(meta: std::io::Result<std::fs::Metadata>) -> Result<bool, GitError> {
    match meta {
        Ok(_) => Ok(true),
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
            ) =>
        {
            Ok(false)
        }
        Err(e) => Err(GitError::Io(e.to_string())),
    }
}

/// Why removing a worktree would lose work ([`keeps_work`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Keeps {
    /// Uncommitted changes, untracked files included.
    Changes,
    /// A checked-out submodule (git itself refuses to remove it without `--force`).
    Submodules,
    /// Commits on this branch (`HEAD` when detached) that no other branch or remote has.
    Unmerged(String),
}

/// What removing `worktree` without force would lose (`None`: nothing), with the checks [`remove_worktree`] makes: pinned and
/// link-checked like every read ([`with_links`]). Any answer git could not give is an error, never "nothing".
pub fn keeps_work(checkout: &Path, worktree: &Path) -> Result<Option<Keeps>, GitError> {
    let until = workspace_deadline();
    checked_links(worktree, LinkRead::Cleanup(until), || {
        if is_dirty(worktree, until)? || hides_changes(worktree, until)? {
            return Ok(Some(Keeps::Changes));
        }
        if has_submodules(worktree, until)? {
            return Ok(Some(Keeps::Submodules));
        }
        match current_branch(worktree, until)? {
            Some(branch) => {
                if unmerged_commits(checkout, &branch, until)? > 0 {
                    return Ok(Some(Keeps::Unmerged(branch)));
                }
            }
            // A detached HEAD: commits made there are on no branch, and removing the worktree drops the only HEAD that has them.
            None => {
                if detached_commits(worktree, until)? > 0 {
                    return Ok(Some(Keeps::Unmerged("HEAD".into())));
                }
            }
        }
        Ok(None)
    })
}

/// ADR-0064 (the maintainer's rule, 2026-11-27): the ignored paths in `worktree` that git would let `git worktree remove` take without
/// `--force`: each path an ignore rule matches, as `git status --ignored=matching` reports it (a folder a rule matches as a whole is one
/// entry ending in `/`; a file matched by its own rule is listed by itself, wherever it is). Pinned and link-checked like every read; an
/// answer git could not give is an error.
pub fn ignored_paths(worktree: &Path) -> Result<Vec<String>, GitError> {
    let until = workspace_deadline();
    checked_links(worktree, LinkRead::Cleanup(until), || {
        let out = workspace_read(
            until,
            worktree,
            &[
                "status",
                "--porcelain=v1",
                "-z",
                "--ignored=matching",
                "--untracked-files=all",
                // Defence in depth (G019): never a git inside a submodule, with its own config (keeps_work refuses one first).
                SUBMODULE_COMMITS_ONLY,
            ],
        )?;
        Ok(out
            .split(|b| *b == 0)
            .filter_map(|e| e.strip_prefix(b"!! "))
            .filter(|p| !p.is_empty())
            // A quoted byte spelling never matches a disposable directory or file suffix.
            .map(|p| {
                std::str::from_utf8(p)
                    .map(str::to_owned)
                    .unwrap_or_else(|_| format!("\"{}\"", p.escape_ascii()))
            })
            .collect())
    })
}

/// ADR-0064 decision 4: whether `name`, a folder at the top of `worktree`, is build output git ignores and holds nothing tracked in
/// (`git ls-files` lists nothing below it, and `git check-ignore` says it is ignored). Pinned and link-checked like every read.
pub(crate) fn ignored_untracked_until(
    worktree: &Path,
    name: &str,
    until: Instant,
) -> Result<bool, GitError> {
    if name.is_empty() || name.starts_with('-') || name.contains(['/', '\\']) {
        return Ok(false);
    }
    with_links(worktree, || {
        if !workspace_read(until, worktree, &["ls-files", "-z", "--", name])?.is_empty() {
            return Ok(false);
        }
        // Exit 0: ignored; 1: not ignored; anything else is git failing.
        let mut command = workspace_command(worktree, until)?;
        let out = workspace_output(command.args(["check-ignore", "-q", "--", name]), until)?;
        match out.status.code() {
            Some(0) => Ok(true),
            Some(1) => Ok(false),
            _ => Err(GitError::Command {
                args: "check-ignore".into(),
                stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
            }),
        }
    })
}

/// Remove a worktree. Refuses to discard uncommitted changes, unmerged commits or a checked-out submodule unless `force` is set.
/// The branch itself is never deleted. On Windows a worktree with a file open in it, or a program's working folder, is refused before git is
/// called ([`GitError::InUse`], t-19520): git would delete up to that file, forget the worktree all the same and leave the rest.
///
/// Those checks are the node's own, pinned and link-checked like every read ([`with_links`]), and git is then always told `--force`:
/// without it git runs its own `status` in the worktree, a process the node cannot pin, which follows the admin folder's links to
/// whatever config they name (T8b). In a worktree this node made, its `.git` file and admin `commondir` and `gitdir` are put back
/// first as recorded ([`MADE`]); in any other, links that moved make the checks, and so the removal, refuse.
pub fn remove_worktree(checkout: &Path, worktree: &Path, force: bool) -> Result<(), GitError> {
    // Before git removes it: the folder must still exist to be spelled canonically.
    let removing = agora_platform::canonicalize_plain(worktree);
    let forgotten = made_dirs(worktree).map(|m| m.admin);
    if let Some(m) = made_dirs(worktree).filter(|m| removing.as_ref().is_ok_and(|r| *r == m.work)) {
        // As git wrote it: with other bytes that name the same folder (a path spelled with `\\` on Windows) a removal that then fails would
        // read as links that moved ([`MadeLinks::still_hold`]), for good (t-19520).
        put_back(&m.work.join(".git"), &m.dotgit);
        let safe_dir = |p: &Path| {
            std::fs::symlink_metadata(p).is_ok_and(|meta| meta.is_dir() && !is_link(&meta))
        };
        if safe_dir(&m.admin) && m.admin.parent().is_some_and(safe_dir) {
            put_back(&m.admin.join("commondir"), &m.commondir);
            put_back(&m.admin.join("gitdir"), &m.gitdir);
        }
    }
    if !force {
        match keeps_work(checkout, worktree)? {
            None => {}
            Some(Keeps::Changes | Keeps::Submodules) => {
                return Err(GitError::Dirty(worktree.to_path_buf()))
            }
            Some(Keeps::Unmerged(branch)) => return Err(GitError::Unmerged(branch)),
        }
    }
    let path = worktree.to_string_lossy();
    // Bound the last filter lookup too. Once removal starts, keep the claim until it finishes.
    let until = (!force).then(workspace_deadline);
    let command = match until {
        Some(end) => workspace_command(checkout, end)?,
        None => hardened(checkout),
    };
    check_time(until)?;
    if agora_platform::folder_in_use(worktree) {
        return Err(GitError::InUse(worktree.to_path_buf()));
    }
    run(
        command,
        &["worktree", "remove", "--force", "--", path.as_ref()],
    )?;
    if let Ok(work) = removing {
        made().retain(|m| m.work != work);
    }
    if let Some(admin) = forgotten {
        diff_index::forget(&admin);
    }
    // Its agent's private temp folder goes with it.
    crate::sandbox::remove_agent_temp(worktree);
    Ok(())
}

/// t-19520: whether the worktree recorded in `links` is one git removed only a part of: git has forgotten it (no admin folder; the
/// repository it came from is there), and its `.git` is gone or still what git wrote (or what nodes before t-19520 put back before they
/// called git), so nobody points it elsewhere. Also true of a whole one whose admin folder went another way: it says nothing about what is
/// there ([`rest_keeps`]).
pub(crate) fn part_removed(links: &MadeLinks) -> bool {
    let missing = |p: &Path| {
        std::fs::symlink_metadata(p).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
    };
    let dotgit = links.work.join(".git");
    let ours = |now: Vec<u8>| {
        now == links.dotgit || now == format!("gitdir: {}\n", links.admin.display()).into_bytes()
    };
    missing(&links.admin)
        && std::fs::symlink_metadata(links.common.join("objects")).is_ok_and(|m| m.is_dir())
        && (missing(&dotgit) || read_link_file(&dotgit).is_ok_and(ours))
}

/// The most entries [`rest_keeps`] looks at, and the largest file it reads.
const REST_ENTRIES: usize = 200_000;
const REST_FILE: u64 = 64 << 20;

/// t-19520: what keeps the rest of a worktree its repository has forgotten ([`part_removed`]), as [`keeps_work`] says it of a whole one:
/// commits only its branch has, or a file that is not on `branch` of `checkout` as it is. Nobody has asked before: git may have stopped
/// half-way, or the admin folder gone another way (`git worktree prune`, an agent). A file is on the branch when it is a plain file at a
/// path the branch has, with the branch's very content (its object id computed here, as it is on the disk or with its CRLF line ends as
/// LF). Git is asked in the checkout only, never in `work`. The folders `output` names at the top, each beside its project file on the
/// branch, are passed over when git ignores them there and the branch has nothing in them: that is build output. A link, any other file,
/// one over [`REST_FILE`], and a repository of another object format count as changes.
pub(crate) fn rest_keeps(
    checkout: &Path,
    work: &Path,
    branch: &str,
    output: &[(&str, &str)],
) -> Result<Option<Keeps>, GitError> {
    let until = workspace_deadline();
    if with_links(checkout, || unmerged_commits(checkout, branch, until))? > 0 {
        return Ok(Some(Keeps::Unmerged(branch.to_string())));
    }
    let same = rest_is_on_branch(checkout, work, branch, output, until)?;
    Ok((!same).then_some(Keeps::Changes))
}

/// Whether git in `checkout` ignores a folder `name` at the top, whether there is one or not.
fn ignores_folder(checkout: &Path, name: &str, until: Instant) -> Result<bool, GitError> {
    with_links(checkout, || {
        let mut command = workspace_command(checkout, until)?;
        let folder = format!("{name}/");
        let out = workspace_output(command.args(["check-ignore", "-q", "--", &folder]), until)?;
        Ok(out.status.code() == Some(0))
    })
}

/// See [`rest_keeps`].
fn rest_is_on_branch(
    checkout: &Path,
    work: &Path,
    branch: &str,
    output: &[(&str, &str)],
    until: Instant,
) -> Result<bool, GitError> {
    let list = with_links(checkout, || {
        let of = format!("refs/heads/{branch}");
        workspace_read(
            until,
            checkout,
            &["ls-tree", "-r", "-z", "--full-tree", &of],
        )
    })?;
    let mut on: std::collections::HashMap<&[u8], &[u8]> = std::collections::HashMap::new();
    let mut tops: std::collections::HashSet<&[u8]> = std::collections::HashSet::new();
    for e in list.split(|b| *b == 0).filter(|e| !e.is_empty()) {
        // `<mode> blob <id>\t<path>`; a submodule (`commit`) or a link (120000) proves no file.
        let Some(tab) = e.iter().position(|b| *b == b'\t') else {
            return Ok(false);
        };
        let path = &e[tab + 1..];
        tops.extend(path.split(|b| *b == b'/').next());
        let w: Vec<&[u8]> = e[..tab].split(|b| *b == b' ').collect();
        if let [b"100644" | b"100755", b"blob", id] = w[..] {
            on.insert(path, id);
        }
    }
    let mut built: Vec<&str> = Vec::new();
    for (beside, name) in output {
        if on.contains_key(beside.as_bytes())
            && !tops.contains(name.as_bytes())
            && ignores_folder(checkout, name, until)?
        {
            built.push(name);
        }
    }
    let io = |e: std::io::Error| GitError::Io(e.to_string());
    let mut seen = 0usize;
    let mut next = vec![(work.to_path_buf(), String::new())];
    while let Some((dir, at)) = next.pop() {
        for e in std::fs::read_dir(&dir).map_err(io)? {
            let e = e.map_err(io)?;
            seen += 1;
            check_time(Some(until))?;
            let name = e.file_name();
            let (Some(name), Ok(meta)) = (name.to_str(), std::fs::symlink_metadata(e.path()))
            else {
                return Ok(false);
            };
            if seen > REST_ENTRIES || is_link(&meta) || agora_platform::is_reparse_point(&meta) {
                return Ok(false);
            }
            let path = format!("{at}{name}");
            if at.is_empty() && name == ".git" && meta.is_file() {
                // What git wrote there ([`part_removed`]).
            } else if meta.is_dir() {
                if !(at.is_empty() && built.contains(&name)) {
                    next.push((e.path(), format!("{path}/")));
                }
            } else {
                let Some(id) = on.get(path.as_bytes()) else {
                    return Ok(false);
                };
                if !meta.is_file() || meta.len() > REST_FILE {
                    return Ok(false);
                }
                let data = std::fs::read(e.path()).map_err(io)?;
                if blob_id(&data).as_bytes() != *id && blob_id(&with_lf(&data)).as_bytes() != *id {
                    return Ok(false);
                }
            }
        }
    }
    Ok(true)
}

/// Removes what is left of such a worktree ([`part_removed`], after [`rest_keeps`]), and forgets it as [`remove_worktree`] does.
pub(crate) fn remove_rest(links: &MadeLinks) -> Result<(), GitError> {
    if agora_platform::folder_in_use(&links.work) {
        return Err(GitError::InUse(links.work.clone()));
    }
    std::fs::remove_dir_all(&links.work).map_err(|e| GitError::Io(e.to_string()))?;
    made().retain(|m| m.work != links.work);
    diff_index::forget(&links.admin);
    crate::sandbox::remove_agent_temp(&links.work);
    Ok(())
}

/// The object id git gives a file that holds `data` (SHA-1 repositories).
fn blob_id(data: &[u8]) -> String {
    let mut c = ring::digest::Context::new(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY);
    c.update(format!("blob {}\0", data.len()).as_bytes());
    c.update(data);
    c.finish()
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// `data` with each CRLF as LF, as git stores a text file it wrote out with CRLF line ends.
fn with_lf(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    for (i, b) in data.iter().enumerate() {
        if *b != b'\r' || data.get(i + 1) != Some(&b'\n') {
            out.push(*b);
        }
    }
    out
}

/// Writes `contents` as a new file at `file`, which an agent may have rewritten. The old entry is unlinked, not written through (it
/// may be a link to anywhere), and the new file is created only if nothing took its place; a folder there is left for git to refuse.
fn put_back(file: &Path, contents: &[u8]) {
    use std::io::Write;
    if std::fs::symlink_metadata(file).is_ok_and(|m| !m.is_dir()) {
        let _ = std::fs::remove_file(file);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(file)
    {
        let _ = f.write_all(contents);
    }
}

fn parse_shortstat(s: &str) -> (u32, u32) {
    let num_before = |word: &str| {
        s.split(',')
            .find(|p| p.contains(word))
            .and_then(|p| p.split_whitespace().next())
            .and_then(|n| n.parse().ok())
    };
    (
        num_before("insertion").unwrap_or(0),
        num_before("deletion").unwrap_or(0),
    )
}

/// How many files a `--shortstat` line counts; nothing changed prints nothing.
fn shortstat_files(s: &str) -> u32 {
    s.split_whitespace()
        .next()
        .and_then(|n| n.parse().ok())
        .unwrap_or(0)
}

/// How many files git does not track are in what [`parse_status_v2`] reads.
fn untracked_entries(listed: &str) -> u32 {
    let n = listed.lines().filter(|l| l.starts_with("? ")).count();
    u32::try_from(n).unwrap_or(u32::MAX)
}

pub fn status(worktree: &Path) -> Result<GitStatus, GitError> {
    with_work_tree_links(worktree, None, || status_unchecked(worktree, None))?
        // Never: with no time bound git is waited for, so nothing is cut.
        .ok_or_else(|| GitError::Io("status cut with no time bound".into()))
}

/// [`status`] stopped at `until` (t-5165): `None` when the time ran out first. The counts hash every changed tracked file, so a
/// file of some GiB keeps git at them for seconds; what was counted by then is not a count, so none is answered.
pub fn status_until(
    worktree: &Path,
    until: std::time::Instant,
) -> Result<Option<GitStatus>, GitError> {
    match with_work_tree_links(worktree, Some(until), || {
        status_unchecked(worktree, Some(until))
    }) {
        Err(GitError::TimedOut) => Ok(None),
        answer => answer,
    }
}

fn status_unchecked(
    worktree: &Path,
    until: Option<std::time::Instant>,
) -> Result<Option<GitStatus>, GitError> {
    // A git process costs about a second on a busy Windows machine. The filter question is asked once for both commands that read
    // files, right before the first; the commit comes from the same `status` as the changed paths (`# branch.oid`) instead of a
    // `rev-parse` of its own.
    // Both commands take the pathspec `.`, like [`diff`]: without one git reports the whole checkout even when run in a folder
    // inside it (a workspace selected inside a repository, ADR-0053), and the count would include files the diff never lists. At a
    // checkout's root `.` is everything, so a worktree the node made is counted as before.
    // Every untracked file is one entry, as [`diff`] lists each: by default git shows a new folder as one `? dir/` line, and the
    // repository's own `status.showUntrackedFiles=no` would hide them all.
    let pinned = pin(worktree);
    let filters = Filters::of(worktree, &pinned, until);
    let git = |args: &[&str]| {
        run_until(
            hardened_with(worktree, &filters, pinned.clone(), until),
            args,
            until,
        )
    };
    let Some(listed) = git(&[
        "status",
        "--porcelain=v2",
        "--branch",
        "--untracked-files=all",
        SUBMODULE_COMMITS_ONLY,
        "--",
        ".",
    ])?
    else {
        return Ok(None);
    };
    let (files_changed, head_commit, branch) = parse_status_v2(&listed);
    // With a real HEAD and no entries the tracked diff for this same pathspec and submodule
    // policy is empty. Keep the fresh, verified status above on every pass.
    if files_changed == 0 && !head_commit.is_empty() {
        return Ok(Some(GitStatus {
            files_changed,
            insertions: 0,
            deletions: 0,
            head_commit,
            branch,
        }));
    }
    // #941: on a branch with no commit yet there is no HEAD to count against; every tracked file is new (git's empty tree).
    let (counted, held) = tracked_diff(worktree, ".", until, |base, scope| {
        let mut args = vec![
            "diff",
            "-M",
            "--no-ext-diff",
            "--no-textconv",
            SUBMODULE_COMMITS_ONLY,
            "--shortstat",
            base,
            "--",
        ];
        args.extend(scope);
        git(&args)
    })?;
    let Some(counted) = counted else {
        return Ok(None);
    };
    let (insertions, deletions) = parse_shortstat(&counted);
    Ok(Some(GitStatus {
        // F518751: the files of the diff, not the entries of `status`, which compares HEAD with the index and the index with the
        // disk apart: a `mv` of which only the new name was added is two entries there and one file in the list.
        files_changed: shortstat_files(&counted)
            .saturating_add(untracked_entries(&listed))
            .saturating_add(held.len() as u32),
        insertions,
        deletions,
        head_commit,
        branch,
    }))
}

/// Changed paths (every entry line; renames are one line, paths are quoted) and the commit (`# branch.oid`, empty on a branch with no
/// commit yet) and the branch (`# branch.head`, empty when HEAD is detached; `None` without the line) from
/// `git status --porcelain=v2 --branch`.
fn parse_status_v2(out: &str) -> (u32, String, Option<String>) {
    let mut changed = 0;
    let mut head = String::new();
    let mut branch = None;
    for line in out.lines() {
        if let Some(oid) = line.strip_prefix("# branch.oid ") {
            if oid != "(initial)" {
                head = oid.to_string();
            }
        } else if let Some(name) = line.strip_prefix("# branch.head ") {
            branch = Some(if name == "(detached)" {
                String::new()
            } else {
                name.to_string()
            });
        } else if !line.starts_with('#') && !line.is_empty() {
            changed += 1;
        }
    }
    (changed, head, branch)
}

/// ADR-0173 (t-5974): what one look at a shared folder finds: every path `git status --porcelain=v1 -z --untracked-files=all` lists
/// (with the pathspec `.` and the submodule rule of [`status_until`], so it never names more than the changes count), relative to the
/// folder, a rename by its new name; and how many commits the folder's upstream lacks (`rev-list --count @{upstream}..HEAD`; 0 when
/// it has no upstream, which is not looked at).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HeldLook {
    pub paths: Vec<String>,
    pub ahead: u32,
}

/// The most of `git status`'s list one held look reads; a longer list is no look at all, so the clocks stay as they were.
const MAX_HELD_READ: u64 = 16 * 1024 * 1024;

/// [`HeldLook`] of `worktree`, through the hardened runner, git stopped at `until`. `prefix` is the folder's place in its checkout
/// (`rev-parse --show-prefix`, which `git status` puts before every path): asked when `None`, and handed back to be kept. `Ok(None)`:
/// the time or the read cap ran out, nothing to go on.
pub fn held_look_until(
    worktree: &Path,
    prefix: Option<&str>,
    until: std::time::Instant,
) -> Result<Option<(HeldLook, String)>, GitError> {
    match with_work_tree_links(worktree, Some(until), || {
        held_look_unchecked(worktree, prefix, until)
    }) {
        Err(GitError::TimedOut) => Ok(None),
        answer => answer,
    }
}

fn held_look_unchecked(
    worktree: &Path,
    prefix: Option<&str>,
    until: std::time::Instant,
) -> Result<Option<(HeldLook, String)>, GitError> {
    let pinned = pin(worktree);
    let filters = Filters::of(worktree, &pinned, Some(until));
    let command = || hardened_with(worktree, &filters, pinned.clone(), Some(until));
    let prefix = match prefix {
        Some(p) => p.to_string(),
        None => match run_until(command(), &["rev-parse", "--show-prefix"], Some(until))? {
            Some(p) => p.trim_end_matches(['\n', '\r']).to_string(),
            None => return Ok(None),
        },
    };
    let args = [
        "status",
        "--porcelain=v1",
        "-z",
        "--untracked-files=all",
        SUBMODULE_COMMITS_ONLY,
        "--",
        ".",
    ];
    let mut status = command();
    let (mut child, tree) = status.args(args).spawn_reader(Some(until))?;
    let (listed, timed_out, done) =
        finish_capped(&mut child, tree.as_ref(), MAX_HELD_READ, Some(until))?;
    let cut = timed_out || listed.len() as u64 >= MAX_HELD_READ;
    status.verify()?;
    if cut {
        return Ok(None);
    }
    if !done.success() {
        return Err(GitError::Command {
            args: args.join(" "),
            stderr: String::new(),
        });
    }
    let paths = parse_status_v1_z(&listed, &prefix);
    let ahead = match run_until(
        command(),
        &["rev-list", "--count", "@{upstream}..HEAD"],
        Some(until),
    ) {
        Ok(Some(n)) => n.trim().parse().unwrap_or(0),
        Ok(None) => return Ok(None),
        // No upstream, or no commit yet: nothing is ahead of anything.
        Err(GitError::Command { .. }) => 0,
        Err(e) => return Err(e),
    };
    Ok(Some((HeldLook { paths, ahead }, prefix)))
}

/// `git status --porcelain=v1 -z` read back: one path per record (`XY path`), relative to the folder (its `prefix` taken off); a
/// rename or copy (`R` or `C` in either column) is followed by its old name, which is skipped.
fn parse_status_v1_z(out: &[u8], prefix: &str) -> Vec<String> {
    let mut paths = Vec::new();
    let mut fields = out.split(|&b| b == 0);
    while let Some(record) = fields.next() {
        if record.len() < 4 {
            continue;
        }
        let (xy, path) = (&record[..2], &record[3..]);
        if xy.iter().any(|c| matches!(c, b'R' | b'C')) {
            let _ = fields.next();
        }
        let path = String::from_utf8_lossy(path);
        let path = path.strip_prefix(prefix).unwrap_or(&path);
        if !path.is_empty() {
            paths.push(path.to_string());
        }
    }
    paths
}

/// git's empty tree, what a branch with no commit yet is compared with (#941): every file is new. Its id depends on the repository's
/// hash; a git too old to answer `--show-object-format` knows only SHA-1.
fn empty_tree(dir: &Path, until: Option<std::time::Instant>) -> Result<&'static str, GitError> {
    Ok(
        match refs_until(dir, &["rev-parse", "--show-object-format"], until) {
            Err(GitError::TimedOut) => return Err(GitError::TimedOut),
            Ok(format) if format.trim() == "sha256" => {
                "6ef19b41225c5369f1c104d45d8d85efa9b057b53b14b4b9b939dd74decc5321"
            }
            _ => "4b825dc642cb6eb9a060e54bf8d69288fbee4904",
        },
    )
}

/// Whether HEAD names no commit: a repository (or a branch) with no commit yet.
fn no_commit_yet(dir: &Path, until: Option<std::time::Instant>) -> Result<bool, GitError> {
    match refs_until(dir, &["rev-parse", "--verify", "-q", "HEAD"], until) {
        Err(GitError::TimedOut) => Err(GitError::TimedOut),
        other => Ok(other.is_err()),
    }
}

fn refs_until(
    dir: &Path,
    args: &[&str],
    until: Option<std::time::Instant>,
) -> Result<String, GitError> {
    run_until(refs_only(dir), args, until)?.ok_or(GitError::TimedOut)
}

/// Most untracked files a diff shows, and the most bytes of one it reads.
const MAX_UNTRACKED: usize = 50;
const MAX_UNTRACKED_BYTES: u64 = 64 * 1024;
/// The most bytes read of an untracked file asked for alone (F518752): as many as one answer's diff text holds.
const MAX_UNTRACKED_ALONE: u64 = 512 * 1024;

/// The most diff output ever held in memory; what is beyond it is dropped as it is read.
const MAX_DIFF_READ: u64 = 1024 * 1024;

/// Leave one second for the reply before the uplink's ROUTED_DEADLINE (25 s).
/// The diff and its paths share one deadline, counted from receipt on the control connection.
pub(crate) const WINDOW_GIT_TIME: std::time::Duration = std::time::Duration::from_secs(24);
/// The terminal waits only ten seconds for history at a commit.
pub(crate) const WINDOW_LOG_TIME: std::time::Duration = std::time::Duration::from_secs(9);

/// Read at most `cap` bytes. On Unix killing Git alone ends its output: `HARDENED` disables external
/// diff, textconv, fsmonitor and hooks, filter drivers are blanked, and a pipe has no pager.
/// Git for Windows can start the real Git with the same output pipe even with all those helpers
/// disabled. At the deadline end its job before joining the reader.
fn read_capped(
    child: &mut agora_platform::GitReader,
    tree: Option<&agora_platform::ChildTree>,
    cap: u64,
    until: Option<std::time::Instant>,
) -> (std::io::Result<Vec<u8>>, bool) {
    use std::io::Read;
    let Some(out) = child.stdout.take() else {
        return (Ok(Vec::new()), false);
    };
    let read = move || {
        let mut buf = Vec::new();
        out.take(cap).read_to_end(&mut buf)?;
        Ok(buf)
    };
    let Some(until) = until else {
        return (read(), false);
    };
    let (done, finished) = std::sync::mpsc::channel();
    let reader = std::thread::spawn(move || {
        let buf = read();
        let _ = done.send(());
        buf
    });
    let timed_out = finished
        .recv_timeout(until.saturating_duration_since(std::time::Instant::now()))
        .is_err();
    if timed_out {
        if let Some(tree) = tree {
            tree.end();
        }
        let _ = child.kill();
    }
    let bytes = reader
        .join()
        .unwrap_or_else(|_| Err(std::io::ErrorKind::Other.into()));
    (bytes, timed_out)
}

/// Reads at most `cap` bytes of `child`'s output (stopped at `until` when one is given), stops it if the cap or the time cut that
/// output, and waits for it: the output, whether the time cut it, and how the process ended.
fn finish_capped(
    child: &mut agora_platform::GitReader,
    tree: Option<&agora_platform::ChildTree>,
    cap: u64,
    until: Option<std::time::Instant>,
) -> Result<(Vec<u8>, bool, std::process::ExitStatus), GitError> {
    let (bytes, mut timed_out) = read_capped(child, tree, cap, until);
    // A partial config or submodule listing cannot be trusted. Reap the child
    // before reporting read errors, just as on a timeout or at the cap.
    let stop = |child: &mut agora_platform::GitReader| {
        if let Some(tree) = tree {
            tree.end();
        }
        let _ = child.kill();
    };
    if !timed_out {
        match bytes.as_ref() {
            Ok(buf) if (buf.len() as u64) < cap => {
                if let Some(end) = until {
                    // Git can close stdout before its exit handlers run (t-5542).
                    // Give those handlers only the time left in this request.
                    loop {
                        match child.try_wait() {
                            Ok(Some(_)) => break,
                            Ok(None) => {}
                            Err(error) => {
                                stop(child);
                                let _ = child.wait();
                                return Err(GitError::Io(error.to_string()));
                            }
                        }
                        let left = end.saturating_duration_since(std::time::Instant::now());
                        if left.is_zero() {
                            timed_out = true;
                            stop(child);
                            break;
                        }
                        std::thread::sleep(left.min(std::time::Duration::from_millis(1)));
                    }
                }
            }
            _ => stop(child),
        }
    }
    let status = child.wait().map_err(|e| GitError::Io(e.to_string()))?;
    let buf = match bytes {
        Ok(buf) => buf,
        Err(_) if timed_out => Vec::new(),
        Err(e) => return Err(GitError::Io(e.to_string())),
    };
    Ok((buf, timed_out, status))
}

/// Like [`git`], keeping at most `cap` bytes of stdout (the process is stopped when it has produced that much).
#[cfg(test)]
fn git_capped(dir: &Path, args: &[&str], cap: u64) -> Result<String, GitError> {
    git_capped_until(dir, args, cap, None).map(|(text, _)| text)
}

/// [`git_capped`], stopped at `until` when one is given; the second value says the time cut the text (what git wrote by then).
#[cfg(test)]
fn git_capped_until(
    dir: &Path,
    args: &[&str],
    cap: u64,
    until: Option<std::time::Instant>,
) -> Result<(String, bool), GitError> {
    capped_until(hardened(dir), args, cap, until)
}

/// Whether the optional deadline `until` has already passed.
fn time_up(until: Option<std::time::Instant>) -> bool {
    until.is_some_and(|u| std::time::Instant::now() >= u)
}

/// [`git_capped_until`] with a command already made, so that several commands can share one filter answer ([`diff_unchecked`]).
fn capped_until(
    mut command: GitCommand,
    args: &[&str],
    cap: u64,
    until: Option<std::time::Instant>,
) -> Result<(String, bool), GitError> {
    if time_up(until) {
        return Ok((String::new(), true));
    }
    let index = diff_index::begin(&mut command, args, until)?;
    let (mut child, tree) = command.args(args).spawn_reader(until)?;
    let (buf, timed_out, status) = finish_capped(&mut child, tree.as_ref(), cap, until)?;
    command.verify()?;
    if !timed_out && (buf.len() as u64) < cap && status.success() {
        if let Some(index) = index {
            index.keep();
        }
    }
    if timed_out || buf.len() as u64 >= cap || status.success() {
        Ok((capped_text(buf, cap), timed_out))
    } else {
        Err(GitError::Command {
            args: args.join(" "),
            stderr: String::new(),
        })
    }
}

/// The text of at most `cap` bytes of output: a character the cap cut in two is dropped, and since a lossy replacement (U+FFFD,
/// three bytes) can be longer than the bytes it stands for, the text is cut back to the cap at a character boundary (a commit
/// message with an en dash at the cap made `git_capped` return 101 bytes for a 100-byte cap, CI run on 0352b115).
fn capped_text(mut buf: Vec<u8>, cap: u64) -> String {
    if buf.len() as u64 >= cap {
        if let Err(e) = std::str::from_utf8(&buf) {
            if e.error_len().is_none() {
                buf.truncate(e.valid_up_to());
            }
        }
    }
    let mut text = String::from_utf8_lossy(&buf).into_owned();
    let cap = usize::try_from(cap).unwrap_or(usize::MAX);
    if text.len() > cap {
        let mut end = cap;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
    }
    text
}

/// [`git_capped`] keeping the bytes as git wrote them (file names need not be UTF-8), and saying whether the cap, or the time when
/// `until` is given (t-5149 F2482), cut them.
fn git_capped_bytes_until(
    dir: &Path,
    args: &[&str],
    cap: u64,
    until: Option<std::time::Instant>,
) -> Result<(Vec<u8>, bool), GitError> {
    let pinned = pin(dir);
    let filters = Filters::of(dir, &pinned, until);
    capped_bytes_until(
        hardened_with(dir, &filters, pinned, until),
        args,
        cap,
        until,
    )
}

/// [`git_capped_bytes_until`] with a command already made, so that several commands can share one filter answer ([`diff_unchecked`]).
fn capped_bytes_until(
    mut command: GitCommand,
    args: &[&str],
    cap: u64,
    until: Option<std::time::Instant>,
) -> Result<(Vec<u8>, bool), GitError> {
    if time_up(until) {
        return Ok((Vec::new(), true));
    }
    let index = diff_index::begin(&mut command, args, until)?;
    let (mut child, tree) = command.args(args).spawn_reader(until)?;
    let (buf, timed_out, status) = finish_capped(&mut child, tree.as_ref(), cap, until)?;
    let cut = timed_out || buf.len() as u64 >= cap;
    command.verify()?;
    if !cut && status.success() {
        if let Some(index) = index {
            index.keep();
        }
    }
    if cut || status.success() {
        Ok((buf, cut))
    } else {
        Err(GitError::Command {
            args: args.join(" "),
            stderr: String::new(),
        })
    }
}

/// New files opened per `changed_paths` to tell whether they are binary (ADR-0071's cost bound: 500 × 8,000 bytes).
const MAX_SNIFFED: usize = 500;
/// ADR-0071: the most changed files a diff names.
pub const MAX_CHANGED_PATHS: usize = 5_000;
/// The most bytes of git's name list read for them (5,000 long names fit).
const MAX_CHANGED_READ: u64 = 4 * 1024 * 1024;

/// How a file changed (ADR-0071), as git's name-status letters say it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
    Renamed,
    Copied,
    TypeChanged,
}

/// One changed file of a diff's scope (ADR-0071): its name as git gives it (bytes), how it changed, where a rename or copy came from,
/// and whether git counts no lines for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedFile {
    pub path: Vec<u8>,
    pub kind: ChangeKind,
    pub old_path: Vec<u8>,
    pub binary: bool,
    pub line_counts: Option<(u32, u32)>,
}

/// `git diff --raw --numstat -z` read back: the raw records (`:<modes> <ids> <status>` then one name, or two for a rename or copy) in
/// git's order, with the numeric counts or binary marker from complete numstat records.
fn parse_raw_numstat(out: &[u8]) -> Vec<ChangedFile> {
    let mut fields = out.split(|&b| b == 0).peekable();
    let mut files: Vec<ChangedFile> = Vec::new();
    let mut stats = std::collections::HashMap::new();
    while let Some(f) = fields.next() {
        if f.is_empty() {
            continue;
        }
        if f.first() == Some(&b':') {
            let status = f.rsplit(|&b| b == b' ').next().unwrap_or_default();
            let kind = match status.first() {
                Some(b'A') => ChangeKind::Added,
                Some(b'M') => ChangeKind::Modified,
                Some(b'D') => ChangeKind::Deleted,
                Some(b'R') => ChangeKind::Renamed,
                Some(b'C') => ChangeKind::Copied,
                Some(b'T') => ChangeKind::TypeChanged,
                _ => {
                    fields.next();
                    continue;
                }
            };
            let first = fields.next().unwrap_or_default().to_vec();
            let (path, old_path) = if matches!(kind, ChangeKind::Renamed | ChangeKind::Copied) {
                (fields.next().unwrap_or_default().to_vec(), first)
            } else {
                (first, Vec::new())
            };
            if !path.is_empty() {
                files.push(ChangedFile {
                    path,
                    kind,
                    old_path,
                    binary: false,
                    line_counts: None,
                });
            }
        } else {
            // numstat: `added\tremoved\tname`, or `added\tremoved\t` and then the two names of a rename or copy.
            let mut parts = f.splitn(3, |&b| b == b'\t');
            let (Some(added), Some(removed), Some(name)) =
                (parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            let name = if name.is_empty() {
                fields.next();
                fields.next().unwrap_or_default()
            } else {
                name
            };
            if added == b"-" && removed == b"-" {
                stats.insert(name, None);
            } else {
                let count = |bytes| std::str::from_utf8(bytes).ok()?.parse::<u32>().ok();
                if let Some(counts) = count(added).zip(count(removed)) {
                    stats.insert(name, Some(counts));
                }
            }
        }
    }
    for f in &mut files {
        if let Some(&counts) = stats.get(f.path.as_slice()) {
            f.binary = counts.is_none();
            f.line_counts = counts;
        }
    }
    files
}

/// Whether an untracked file reads as binary: its first 8,000 bytes hold a NUL, as git decides. Only a plain file is opened (never a
/// link, a FIFO or a device), and nothing of it is kept.
/// `out` up to its last NUL when a cap `cut` it: a cut read can end inside a name, and only whole NUL-ended fields are names.
fn whole_fields(out: &[u8], cut: bool) -> &[u8] {
    if !cut {
        return out;
    }
    out.iter()
        .rposition(|&b| b == 0)
        .map_or(&[], |at| &out[..=at])
}

fn within_worktree_rel(p: &str) -> bool {
    !p.is_empty()
        && !p.contains('\0')
        && Path::new(p).components().all(|c| {
            matches!(
                c,
                std::path::Component::Normal(_) | std::path::Component::CurDir
            )
        })
}

fn untracked_binary(worktree: &Path, rel: &str) -> bool {
    use std::ffi::OsStr;
    use std::io::Read;
    if !within_worktree_rel(rel) {
        return false;
    }
    let parts: Vec<&OsStr> = Path::new(rel)
        .components()
        .filter_map(|c| match c {
            std::path::Component::Normal(s) => Some(s),
            _ => None,
        })
        .collect();
    let Some((leaf, dirs)) = parts.split_last() else {
        return false;
    };
    let Ok(mut dir) = agora_platform::ConfinedDir::open_root(worktree) else {
        return false;
    };
    for part in dirs {
        let Ok(next) = dir.subdir(part, false) else {
            return false;
        };
        dir = next;
    }
    let Ok(file) = dir.open_read(leaf) else {
        return false;
    };
    if !file.metadata().is_ok_and(|m| m.is_file()) {
        return false;
    }
    let mut head = Vec::new();
    file.take(8_000).read_to_end(&mut head).is_ok() && head.contains(&0)
}

/// ADR-0071: every changed file in the scope [`diff_with`] shows (the same base, pathspec and hardening): the tracked changes as git's
/// name-status says them, renames found, then the untracked files the diff shows as added. At most [`MAX_CHANGED_PATHS`]; the flag says
/// more were left out. Names are as git wrote them, relative to the workspace.
pub fn changed_paths(
    worktree: &Path,
    path: Option<&str>,
) -> Result<(Vec<ChangedFile>, bool), GitError> {
    with_work_tree_links(worktree, None, || {
        changed_paths_unchecked(worktree, path, None)
    })
}

/// [`changed_paths`] for a window (t-5149 F2482): git is stopped at `until`, and a list the time cut says so as the cap does.
pub fn changed_paths_until(
    worktree: &Path,
    path: Option<&str>,
    until: std::time::Instant,
) -> Result<(Vec<ChangedFile>, bool), GitError> {
    if time_up(Some(until)) {
        return Ok((Vec::new(), true));
    }
    match with_work_tree_links(worktree, Some(until), || {
        changed_paths_unchecked(worktree, path, Some(until))
    }) {
        Err(GitError::TimedOut) => Ok((Vec::new(), true)),
        answer => answer,
    }
}

fn changed_paths_unchecked(
    worktree: &Path,
    path: Option<&str>,
    until: Option<std::time::Instant>,
) -> Result<(Vec<ChangedFile>, bool), GitError> {
    changed_paths_capped(worktree, path, until, MAX_CHANGED_READ)
}

fn changed_paths_capped(
    worktree: &Path,
    path: Option<&str>,
    until: Option<std::time::Instant>,
    cap: u64,
) -> Result<(Vec<ChangedFile>, bool), GitError> {
    if let Some(p) = path {
        if !within_worktree_rel(p) {
            return Err(GitError::Io("path escapes worktree".into()));
        }
    }
    let literal = path.map(|p| format!(":(literal){p}"));
    let whole = literal.as_deref().unwrap_or(".");
    let mut ls = vec!["ls-files", "--others", "--exclude-standard", "-z"];
    if let Some(p) = &literal {
        ls.extend(["--", p]);
    }
    let (listed, ls_cut) = git_capped_bytes_until(worktree, &ls, cap, until)?;
    let new = new_paths(worktree, whole_fields(&listed, ls_cut), ls_cut);
    let tracked = tracked_paths(worktree, whole, until, cap)?;
    Ok(join_paths(tracked, new))
}

type Paths = (Vec<ChangedFile>, bool);

fn tracked_paths(
    worktree: &Path,
    whole: &str,
    until: Option<std::time::Instant>,
    cap: u64,
) -> Result<Paths, GitError> {
    if time_up(until) {
        return Ok((Vec::new(), true));
    }
    let ((raw, cut), held) = tracked_diff(worktree, whole, until, |base, scope| {
        let mut args = vec![
            "diff",
            "--raw",
            "--numstat",
            "-z",
            "-M",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            SUBMODULE_COMMITS_ONLY,
            "--relative",
            base,
            "--",
        ];
        args.extend(scope);
        git_capped_bytes_until(worktree, &args, cap, until)
    })?;
    let mut files = parse_raw_numstat(whole_fields(&raw, cut));
    // Named with no counts: the window lists them and says that they could not be read.
    files.extend(held.into_iter().map(|path| ChangedFile {
        path: path.into_bytes(),
        kind: ChangeKind::Modified,
        old_path: Vec::new(),
        binary: false,
        line_counts: None,
    }));
    Ok((files, cut))
}

fn new_paths(worktree: &Path, listed: &[u8], cut: bool) -> Paths {
    let mut files = Vec::new();
    let mut sniffed = 0;
    for name in listed.split(|&b| b == 0).filter(|n| !n.is_empty()) {
        if std::str::from_utf8(name).is_ok_and(|n| !within_worktree_rel(n)) {
            continue;
        }
        if files.len() > MAX_CHANGED_PATHS {
            break;
        }
        // At most MAX_SNIFFED new files are opened to tell binary ones (8,000 bytes each); the rest count as text.
        let binary = sniffed < MAX_SNIFFED
            && std::str::from_utf8(name).is_ok_and(|n| {
                sniffed += 1;
                untracked_binary(worktree, n)
            });
        files.push(ChangedFile {
            path: name.to_vec(),
            kind: ChangeKind::Added,
            old_path: Vec::new(),
            binary,
            line_counts: None,
        });
    }
    (files, cut)
}

fn join_paths((mut files, mut cut): Paths, (new, ls_cut): Paths) -> Paths {
    files.extend(new);
    cut |= ls_cut;
    if files.len() > MAX_CHANGED_PATHS {
        files.truncate(MAX_CHANGED_PATHS);
        cut = true;
    }
    (files, cut)
}

/// A changed secret file (ADR-0080): named, counted, never shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretChange {
    pub path: String,
    pub added: u32,
    pub removed: u32,
}

/// [`diff_with`] hiding secret files (the default; ADR-0080), without the list of them.
pub fn diff(worktree: &Path, path: Option<&str>) -> Result<String, GitError> {
    diff_with(worktree, path, false).map(|(text, _)| text)
}

/// Unified diff of the changes against HEAD, optionally for one path. A new file that git does not track yet is shown as
/// all-added (what a reviewer would see), without touching the index. With no commit yet (#941) every file is new: the diff is
/// against git's empty tree.
///
/// ADR-0080: unless `show_secret` (the owner's policy), a file whose name is secret appears as its `diff --git` header (and its
/// mode and rename lines, which hold names only) without hunks or blob ids; its line counts are returned beside the text.
pub fn diff_with(
    worktree: &Path,
    path: Option<&str>,
    show_secret: bool,
) -> Result<(String, Vec<SecretChange>), GitError> {
    with_work_tree_links(worktree, None, || {
        diff_unchecked(worktree, path, show_secret, None, None)
    })
    .map(|(text, secret, _)| (text, secret))
}

/// [`diff_with`] for a window (t-5149 F2482): git is stopped at `until`, and the third value says the time cut the text. A changed
/// tracked file of some GiB keeps git hashing it for longer than the hub waits for an answer ([`WINDOW_GIT_TIME`]).
pub fn diff_until(
    worktree: &Path,
    path: Option<&str>,
    show_secret: bool,
    until: std::time::Instant,
) -> Result<(String, Vec<SecretChange>, bool), GitError> {
    if time_up(Some(until)) {
        return Ok((String::new(), Vec::new(), true));
    }
    match with_work_tree_links(worktree, Some(until), || {
        diff_unchecked(worktree, path, show_secret, Some(until), None)
    }) {
        Err(GitError::TimedOut) => Ok((String::new(), Vec::new(), true)),
        answer => answer,
    }
}

#[derive(Default)]
pub(crate) struct WindowDiff {
    pub text: String,
    pub secret: Vec<SecretChange>,
    pub text_cut: bool,
    pub paths: Vec<ChangedFile>,
    pub paths_cut: bool,
}

/// The window has one deadline for both answers. Keep the new names from the
/// verified text read so they survive even when no time remains for numstat.
pub(crate) fn window_diff(
    worktree: &Path,
    path: Option<&str>,
    show_secret: bool,
    until: std::time::Instant,
) -> Result<WindowDiff, GitError> {
    if path.is_some_and(|p| !within_worktree_rel(p)) {
        return Err(GitError::Io("path escapes worktree".into()));
    }
    let cut = || WindowDiff {
        text_cut: true,
        paths_cut: true,
        ..Default::default()
    };
    if time_up(Some(until)) {
        return Ok(cut());
    }
    let mut new = Paths::default();
    let (text, secret, text_cut) = match with_work_tree_links(worktree, Some(until), || {
        diff_unchecked(worktree, path, show_secret, Some(until), Some(&mut new))
    }) {
        Err(GitError::TimedOut) => return Ok(cut()),
        other => other?,
    };
    // If hashing ran out of time, do not start hashing the same files again
    // during the final check's allowance. A byte cap alone still permits numstat.
    let (paths, paths_cut) = if time_up(Some(until)) || (text_cut && !new.1) {
        join_paths((Vec::new(), true), new)
    } else {
        let literal = path.map(|p| format!(":(literal){p}"));
        let tracked = with_work_tree_links(worktree, Some(until), || {
            tracked_paths(
                worktree,
                literal.as_deref().unwrap_or("."),
                Some(until),
                MAX_CHANGED_READ,
            )
        });
        // The name list is optional, except for snapshot and resource failures.
        match tracked {
            Err(e @ (GitError::IndexCopy | GitError::NoRoom { .. })) => return Err(e),
            Err(GitError::TimedOut) => join_paths((Vec::new(), true), new),
            Err(_) => Paths::default(),
            Ok(tracked) => join_paths(tracked, new),
        }
    };
    Ok(WindowDiff {
        text,
        secret,
        text_cut,
        paths,
        paths_cut,
    })
}

/// The most changed files left out of a diff because they cannot be opened (they go to git as arguments).
const MAX_HELD_BACK: usize = 100;

/// Runs a diff of the tracked files against `HEAD`, or against git's empty tree on a branch with no commit yet (#941). `run` gets the base
/// and the pathspecs.
///
/// F518757: git hashes every changed tracked file and gives the whole diff up when one cannot be opened (another user's, no read
/// permission, held by a program on Windows). Then those files are found and left out, so the others are still shown; their names are
/// the second value. Asked only when git failed, so a usual diff costs what it did.
fn tracked_diff<T>(
    worktree: &Path,
    scope: &str,
    until: Option<std::time::Instant>,
    run: impl Fn(&str, &[&str]) -> Result<T, GitError>,
) -> Result<(T, Vec<String>), GitError> {
    let failed = match run("HEAD", &[scope]) {
        Ok(out) => return Ok((out, Vec::new())),
        Err(e @ (GitError::TimedOut | GitError::IndexCopy | GitError::NoRoom { .. })) => {
            return Err(e)
        }
        Err(e) => e,
    };
    let mut base = "HEAD";
    if no_commit_yet(worktree, until)? {
        base = empty_tree(worktree, until)?;
        match run(base, &[scope]) {
            Ok(out) => return Ok((out, Vec::new())),
            Err(e @ (GitError::TimedOut | GitError::IndexCopy | GitError::NoRoom { .. })) => {
                return Err(e)
            }
            Err(_) => {}
        }
    }
    // Whatever stops the search (no time left, say), the diff's own error is the one to tell.
    let held = match unopened_changes(worktree, base, scope, until) {
        Ok(held) if !held.is_empty() && held.len() <= MAX_HELD_BACK => held,
        Err(e @ (GitError::TimedOut | GitError::IndexCopy | GitError::NoRoom { .. })) => {
            return Err(e)
        }
        _ => return Err(failed),
    };
    let without: Vec<String> = held
        .iter()
        .map(|p| format!(":(exclude,literal){p}"))
        .collect();
    let mut specs = vec![scope];
    specs.extend(without.iter().map(String::as_str));
    run(base, &specs).map(|out| (out, held))
}

/// The changed tracked files of `scope` that are on the disk and cannot be opened. `--raw` alone reads no file.
fn unopened_changes(
    worktree: &Path,
    base: &str,
    scope: &str,
    until: Option<std::time::Instant>,
) -> Result<Vec<String>, GitError> {
    let (raw, cut) = git_capped_bytes_until(
        worktree,
        &[
            "diff",
            "--raw",
            "--no-renames",
            "-z",
            "--no-ext-diff",
            "--no-textconv",
            SUBMODULE_COMMITS_ONLY,
            "--relative",
            base,
            "--",
            scope,
        ],
        MAX_CHANGED_READ,
        until,
    )?;
    let in_time = || match until {
        Some(u) if std::time::Instant::now() >= u => Err(GitError::TimedOut),
        _ => Ok(()),
    };
    // Git stopped by the time gives a part of the list, or none of it.
    in_time()?;
    let mut held = Vec::new();
    for f in parse_raw_numstat(whole_fields(&raw, cut)) {
        // One more than is ever left out says that there are too many. The time is shared with the diff itself (t-5149).
        if held.len() > MAX_HELD_BACK {
            break;
        }
        in_time()?;
        let Ok(name) = String::from_utf8(f.path) else {
            continue;
        };
        if cannot_be_opened(&worktree.join(&name)) {
            held.push(name);
        }
    }
    Ok(held)
}

/// Whether `file` is a plain file on the disk that cannot be opened. The open follows no link and waits on nothing (a FIFO put there
/// meanwhile); what refused it is looked at only afterwards, since a link refuses it too and git reads a link's own text.
fn cannot_be_opened(file: &Path) -> bool {
    match agora_platform::open_read_no_follow(file) {
        Ok(_) => false,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => std::fs::symlink_metadata(file).is_ok_and(|m| m.is_file()),
    }
}

fn diff_unchecked(
    worktree: &Path,
    path: Option<&str>,
    show_secret: bool,
    until: Option<std::time::Instant>,
    new: Option<&mut Paths>,
) -> Result<(String, Vec<SecretChange>, bool), GitError> {
    // Always a pathspec: without one git diffs the whole checkout even when run in a folder inside it (a selected workspace),
    // while `ls-files` below lists only that folder. A named path is a name, not a pattern: a file name may hold `*`, `?` or `[`,
    // which git would otherwise match against other files too (`a[1].txt` would show `a1.txt`).
    let literal = path.map(|p| format!(":(literal){p}"));
    let whole = literal.as_deref().unwrap_or(".");
    // The filter question is asked once for the diff and the list of new files, right before the first, by the same rule as
    // [`status_unchecked`]: one answer for the commands of one call, the diff's retries included. Each git costs time on Windows.
    if time_up(until) {
        return Ok((String::new(), Vec::new(), true));
    }
    let pinned = pin(worktree);
    let filters = Filters::of(worktree, &pinned, until);
    let command = || hardened_with(worktree, &filters, pinned.clone(), until);
    // List new files before hashing a tracked file can use the entire budget.
    // Append their text and names last, in the same order as an unbounded diff.
    let mut ls = vec!["ls-files", "--others", "--exclude-standard", "-z"];
    if let Some(p) = &literal {
        ls.extend(["--", p]);
    }
    let (listed, ls_cut) = match until {
        Some(_) => {
            let (bytes, ls_cut) = capped_bytes_until(command(), &ls, MAX_CHANGED_READ, until)?;
            let names = whole_fields(&bytes, ls_cut);
            if let Some(new) = new {
                *new = new_paths(worktree, names, ls_cut);
            }
            (String::from_utf8_lossy(names).into_owned(), ls_cut)
        }
        None => (run(command(), &ls)?, false),
    };
    let names: Vec<&str> = listed
        .split('\0')
        .filter(|n| !n.is_empty())
        .take(MAX_UNTRACKED)
        .collect();
    let mut new_secret = Vec::new();
    let new_text = if names.is_empty() {
        String::new()
    } else {
        let most = if path.is_some() {
            MAX_UNTRACKED_ALONE
        } else {
            MAX_UNTRACKED_BYTES
        };
        untracked_diff(worktree, &names, most, show_secret, &mut new_secret)?
    };
    // The final submodule check may need another Git process if the index
    // changed or was too large to cache. Leave it up to one second, even
    // when hashing a tracked file would otherwise consume all remaining time.
    let tracked_until = until.map(|end| {
        let left = end.saturating_duration_since(std::time::Instant::now());
        end - (left / 4).min(std::time::Duration::from_secs(1))
    });
    // HEAD is asked about only when the diff against it fails: a commit is the usual case, and each git costs time on Windows.
    let ((tracked, timed_out), _) =
        match tracked_diff(worktree, whole, tracked_until, |base, scope| {
            let mut args = vec![
                "diff",
                // F518750: the names a window reads from the text, and the pairs of a rename, are the same whatever the person's or
                // the repository's git is set to (`diff.mnemonicPrefix`, `diff.noprefix`, `diff.renames`).
                "--src-prefix=a/",
                "--dst-prefix=b/",
                "-M",
                "--no-color",
                "--no-ext-diff",
                "--no-textconv",
                SUBMODULE_COMMITS_ONLY,
                // Names from the folder the diff runs in, like `ls-files` and like the paths `git.diff` and `files.read`
                // take: without it a workspace that is a folder inside a repository (ADR-0053) gets tracked files named from the
                // repository's root (`web/a.txt`) and untracked ones from the folder (`b.txt`). At a checkout's root it changes
                // nothing.
                "--relative",
                base,
                "--",
            ];
            args.extend(scope);
            capped_until(command(), &args, MAX_DIFF_READ, tracked_until)
        }) {
            Err(GitError::TimedOut) => return Ok((new_text, new_secret, true)),
            other => other?,
        };
    let (mut out, mut secret) = if show_secret {
        (tracked, Vec::new())
    } else {
        hide_secret_sections(&tracked)
    };
    // #940: a UTF-16 text file git called binary, as text. After the secret files were cut: no hidden one is decoded.
    out = utf16::decode_sections(worktree, std::mem::take(&mut out), show_secret);
    out.push_str(&new_text);
    secret.extend(new_secret);
    Ok((out, secret, timed_out || ls_cut))
}

/// Lines starting with these name a change without showing any content (a mode, a rename).
const HEADER_KEEP: &[&str] = &[
    "old mode ",
    "new mode ",
    "new file mode ",
    "deleted file mode ",
    "rename from ",
    "rename to ",
    "copy from ",
    "copy to ",
];

/// Git's C-style quoting undone (`"a/\303\251"` as the path it names); an unquoted name is returned as is.
fn unquote(name: &str) -> String {
    let Some(inner) = name.strip_prefix('"').and_then(|n| n.strip_suffix('"')) else {
        return name.to_string();
    };
    let mut out = Vec::new();
    let b = inner.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'\\' || i + 1 >= b.len() {
            out.push(b[i]);
            i += 1;
            continue;
        }
        i += 1;
        let c = b[i];
        if c.is_ascii_digit() {
            let end = (i + 3).min(b.len());
            let v = std::str::from_utf8(&b[i..end])
                .ok()
                .and_then(|o| u8::from_str_radix(o, 8).ok());
            out.push(v.unwrap_or(c));
            i = end;
        } else {
            out.push(match c {
                b'a' => 0x07,
                b'b' => 0x08,
                b't' => b'\t',
                b'n' => b'\n',
                b'v' => 0x0b,
                b'f' => 0x0c,
                b'r' => b'\r',
                other => other,
            });
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The paths a `diff --git` section names: from its extra header lines (rename, copy, `---`, `+++`), and, since a section without
/// hunks has no others, every way its first line can be split into an `a/` and a `b/` name. Every one of them is checked
/// (a file counts as secret when any is); the last element's first value is the name shown for the file (its new name).
fn section_paths(section: &[&str]) -> (Vec<String>, String) {
    let strip = |p: &str| -> String {
        let p = unquote(p.trim_end_matches(['\n', '\r']).trim_end_matches('\t'));
        p.strip_prefix("a/")
            .or_else(|| p.strip_prefix("b/"))
            .unwrap_or(&p)
            .to_string()
    };
    let mut all = Vec::new();
    let mut shown = None;
    for line in &section[1..] {
        if let Some(r) = line
            .strip_prefix("rename to ")
            .or_else(|| line.strip_prefix("copy to "))
        {
            let p = unquote(r.trim_end());
            shown.get_or_insert(p.clone());
            all.push(p);
        } else if let Some(r) = line
            .strip_prefix("rename from ")
            .or_else(|| line.strip_prefix("copy from "))
        {
            all.push(unquote(r.trim_end()));
        } else if let Some(r) = line.strip_prefix("+++ ") {
            if r.trim_end() != "/dev/null" {
                let p = strip(r);
                shown.get_or_insert(p.clone());
                all.push(p);
            }
        } else if let Some(r) = line.strip_prefix("--- ") {
            if r.trim_end() != "/dev/null" {
                all.push(strip(r));
            }
        }
        if line.starts_with("@@") {
            break;
        }
    }
    let rest = section[0]
        .trim_end()
        .strip_prefix("diff --git ")
        .unwrap_or("");
    let mut guess = None;
    for (i, _) in rest.match_indices(' ') {
        let (a, b) = (&rest[..i], rest[i + 1..].trim_start());
        if !(b.starts_with("b/") || b.starts_with("\"b/")) {
            continue;
        }
        let (pa, pb) = (strip(a), strip(b));
        if pa == pb {
            guess.get_or_insert(pb.clone());
        }
        all.push(pa);
        all.push(pb);
    }
    let shown = shown
        .or(guess)
        .unwrap_or_else(|| all.last().cloned().unwrap_or_default());
    (all, shown)
}

/// ADR-0080: `diff` with each secret file's section cut to its header lines that hold names only; the line counts of what was
/// cut (hunk lines starting with `+` and `-`) come back beside it.
fn hide_secret_sections(diff: &str) -> (String, Vec<SecretChange>) {
    let lines: Vec<&str> = diff.split_inclusive('\n').collect();
    let mut out = String::with_capacity(diff.len());
    let mut secret = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if !lines[i].starts_with("diff --git ") {
            out.push_str(lines[i]);
            i += 1;
            continue;
        }
        let mut end = i + 1;
        while end < lines.len() && !lines[end].starts_with("diff --git ") {
            end += 1;
        }
        let section = &lines[i..end];
        i = end;
        let (paths, shown) = section_paths(section);
        if !paths.iter().any(|p| agora_core::secrets::is_secret_path(p)) {
            section.iter().for_each(|l| out.push_str(l));
            continue;
        }
        let (mut added, mut removed, mut in_hunk) = (0u32, 0u32, false);
        for line in section {
            if line.starts_with("@@") {
                in_hunk = true;
            } else if in_hunk {
                match line.as_bytes().first() {
                    Some(b'+') => added = added.saturating_add(1),
                    Some(b'-') => removed = removed.saturating_add(1),
                    _ => {}
                }
            }
        }
        out.push_str(section[0]);
        for line in &section[1..] {
            if HEADER_KEEP.iter().any(|k| line.starts_with(k)) {
                out.push_str(line);
            }
        }
        secret.push(SecretChange {
            path: shown,
            added,
            removed,
        });
    }
    (out, secret)
}

/// The diff of each untracked file against nothing, built here rather than by `git diff --no-index`. git given a path in the
/// worktree opens it itself, and the agent working there can swap a folder above it for a link between `ls-files` and that open
/// (measured: git follows a linked folder, though not a link in the file's own place), so the node would show a file from
/// anywhere; a copy on disk to diff instead is one more place to race (a shared temporary folder is the agent's to write on
/// Linux). Each file is read the way `files.read` reads it ([`crate::files::Files::untracked`]: checked on the open handle,
/// regular files only, at most `most` bytes; a link shows as a link), and the text is git's own for a new file
/// ([`new_file_diff`]). Files that are not plain, too large, or lead out of the worktree are left out, as before.
fn untracked_diff(
    worktree: &Path,
    names: &[&str],
    most: u64,
    show_secret: bool,
    secret: &mut Vec<SecretChange>,
) -> Result<String, GitError> {
    // Read with secrets allowed so that a secret file can be counted; what it holds never reaches the text below (ADR-0080).
    let files = crate::files::Files::open(worktree, most)
        .map_err(|e| GitError::Io(format!("{e:?}")))?
        .with_secret_shown(true);
    let mut out = Vec::new();
    for name in names {
        let (mode, data) = match files.untracked(name) {
            Ok(crate::files::Untracked::File { data, executable }) => {
                (if executable { "100755" } else { "100644" }, data)
            }
            Ok(crate::files::Untracked::Link(target)) => ("120000", target),
            Err(_) => continue,
        };
        // A file is secret by its own name or by where its folder leads (a folder linked to `.ssh`).
        if !show_secret && files.resolves_secret(name) {
            let lines =
                u32::try_from(data.split_inclusive(|c| *c == b'\n').count()).unwrap_or(u32::MAX);
            let binary = data[..data.len().min(8000)].contains(&0);
            secret.push(SecretChange {
                path: (*name).to_string(),
                added: if binary || mode == "120000" { 0 } else { lines },
                removed: 0,
            });
            let q = |p: &str| quote_path(&format!("{p}/{name}"));
            out.extend(
                format!("diff --git {} {}\nnew file mode {mode}\n", q("a"), q("b")).into_bytes(),
            );
            continue;
        }
        out.extend(new_file_diff(name, mode, &data));
    }
    Ok(String::from_utf8_lossy(&out).into_owned())
}

/// What `git diff --no-index /dev/null <name>` prints for a new file of `mode` holding `data` (checked against git in
/// `new_file_diffs_match_git`): the blob id abbreviated to 7, `Binary files ... differ` when a NUL is in the first 8000 bytes,
/// names quoted as git quotes them by default, and a tab after a `+++` name that holds a space. The bytes are shown as they are on
/// disk: no `core.autocrlf`/`eol` conversion (git for Windows, `autocrlf=true` by default, would show CRLF lines without the CR).
fn new_file_diff(name: &str, mode: &str, data: &[u8]) -> Vec<u8> {
    use std::io::Write;
    let mut blob = format!("blob {}\0", data.len()).into_bytes();
    blob.extend_from_slice(data);
    let id = ring::digest::digest(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY, &blob);
    let abbrev: String = id.as_ref()[..4]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>()[..7]
        .to_string();
    let (a, b) = (
        quote_path(&format!("a/{name}")),
        quote_path(&format!("b/{name}")),
    );
    let mut out = Vec::new();
    // Writing to a Vec cannot fail.
    let _ = write!(
        out,
        "diff --git {a} {b}\nnew file mode {mode}\nindex 0000000..{abbrev}\n"
    );
    if data.is_empty() {
        return out;
    }
    // #940: UTF-16 text with a byte-order mark (Windows PowerShell's `>`) is shown as its text, with or without a zero byte.
    let decoded;
    let data = if let Some(text) = agora_core::text::utf16_text(data) {
        decoded = text;
        if decoded.is_empty() {
            return out;
        }
        decoded.as_bytes()
    } else if data[..data.len().min(8000)].contains(&0) {
        let _ = writeln!(out, "Binary files /dev/null and {b} differ");
        return out;
    } else {
        data
    };
    let tab = if b.contains(' ') { "\t" } else { "" };
    let lines: Vec<&[u8]> = data.split_inclusive(|c| *c == b'\n').collect();
    let range = if lines.len() == 1 {
        "1".to_string()
    } else {
        format!("1,{}", lines.len())
    };
    let _ = write!(out, "--- /dev/null\n+++ {b}{tab}\n@@ -0,0 +{range} @@\n");
    for line in &lines {
        out.push(b'+');
        out.extend_from_slice(line);
    }
    if !data.ends_with(b"\n") {
        out.extend_from_slice(b"\n\\ No newline at end of file\n");
    }
    out
}

/// A path as git prints it with `core.quotePath` at its default: in double quotes with C escapes (octal for other control bytes,
/// DEL and every byte of a non-ASCII character) when it holds any of those, a double quote or a backslash; as is otherwise.
fn quote_path(path: &str) -> String {
    let needs = |c: u8| c < 0x20 || c == b'"' || c == b'\\' || c >= 0x7f;
    if !path.bytes().any(needs) {
        return path.to_string();
    }
    let mut out = String::from("\"");
    for c in path.bytes() {
        match c {
            0x07 => out.push_str("\\a"),
            0x08 => out.push_str("\\b"),
            b'\t' => out.push_str("\\t"),
            b'\n' => out.push_str("\\n"),
            0x0b => out.push_str("\\v"),
            0x0c => out.push_str("\\f"),
            b'\r' => out.push_str("\\r"),
            b'"' => out.push_str("\\\""),
            b'\\' => out.push_str("\\\\"),
            c if needs(c) => out.push_str(&format!("\\{c:03o}")),
            c => out.push(char::from(c)),
        }
    }
    out.push('"');
    out
}

/// One commit of [`log`].
pub struct Commit {
    pub id: String,
    pub subject: String,
    pub author: String,
    pub at_ms: u64,
}

/// The newest `limit` commits reachable from HEAD. A workspace with no commit yet has an empty log.
pub fn log(worktree: &Path, limit: usize) -> Result<Vec<Commit>, GitError> {
    log_until(
        worktree,
        limit,
        "HEAD",
        std::time::Instant::now() + WINDOW_LOG_TIME,
    )
}

pub(crate) fn log_until(
    worktree: &Path,
    limit: usize,
    revision: &str,
    until: std::time::Instant,
) -> Result<Vec<Commit>, GitError> {
    with_links(worktree, || log_unchecked(worktree, limit, revision, until))
}

fn log_unchecked(
    worktree: &Path,
    limit: usize,
    revision: &str,
    until: std::time::Instant,
) -> Result<Vec<Commit>, GitError> {
    if revision == "HEAD" && no_commit_yet(worktree, Some(until))? {
        return Ok(Vec::new());
    }
    let n = format!("-n{limit}");
    // Git terminates each commit with NUL under -z. Use NUL between its four fields too:
    // a commit's author and subject can contain other ASCII control characters.
    let out = refs_until(
        worktree,
        &[
            "log",
            &n,
            "--no-color",
            "-z",
            "--format=%H%x00%an%x00%ct%x00%s",
            revision,
            "--",
        ],
        Some(until),
    )?;
    let mut fields = out.split_terminator('\0');
    let records = std::iter::from_fn(|| {
        Some((
            fields.next()?,
            fields.next()?,
            fields.next()?,
            fields.next()?,
        ))
    });
    Ok(records
        .filter_map(|(id, author, ct, subject)| {
            Some(Commit {
                id: id.to_string(),
                author: author.to_string(),
                at_ms: ct.parse::<u64>().ok()?.saturating_mul(1000),
                subject: subject.to_string(),
            })
        })
        .collect())
}

/// Adds `rel` to the worktree's private ignore list (`info/exclude` of its git dir), so a file the node wrote stays
/// out of `git status` and `git add .` without touching a tracked `.gitignore`. Best effort: failure only means the
/// file shows up as untracked. Never follows a link (or junction) at `info` or `info/exclude`, nor writes through a
/// hard-linked `exclude`.
pub fn exclude_locally(worktree: &Path, rel: &Path) {
    use std::ffi::OsStr;
    use std::io::{Read, Write};
    use std::sync::atomic::{AtomicU64, Ordering};
    static TMP: AtomicU64 = AtomicU64::new(0);
    const MAX_EXCLUDE_BYTES: usize = 1024 * 1024;
    let line = format!("/{}", rel.to_string_lossy().replace('\\', "/"));
    if line.contains(['\n', '\r', '\0']) {
        return;
    }
    let Ok(common) = pinned_common(worktree) else {
        return;
    };
    let Ok(root) = agora_platform::ConfinedDir::open_root(&common) else {
        return;
    };
    if !root
        .real_path()
        .is_ok_and(|real| agora_platform::plain_spelling(real) == common)
    {
        return;
    }
    let Ok(info) = root.subdir(OsStr::new("info"), true) else {
        return;
    };
    let exclude = OsStr::new("exclude");
    let mut existing = Vec::new();
    match info.entry(exclude) {
        Ok(None) => {}
        Ok(Some(entry)) if entry.kind == agora_platform::EntryKind::File && entry.links == 1 => {
            let Ok(file) = info.open_read(exclude) else {
                return;
            };
            if file
                .take(MAX_EXCLUDE_BYTES as u64 + 1)
                .read_to_end(&mut existing)
                .is_err()
                || existing.len() > MAX_EXCLUDE_BYTES
            {
                return;
            }
        }
        _ => return,
    }
    if String::from_utf8_lossy(&existing)
        .lines()
        .any(|l| l == line)
    {
        return;
    }
    let tmp_name = format!(
        "exclude.tmp.{}.{}",
        std::process::id(),
        TMP.fetch_add(1, Ordering::Relaxed)
    );
    let tmp = OsStr::new(&tmp_name);
    let Ok(mut out) = info.create_new(tmp, 0o644) else {
        return;
    };
    if !existing.is_empty() && !existing.ends_with(b"\n") {
        existing.push(b'\n');
    }
    existing.extend_from_slice(line.as_bytes());
    existing.push(b'\n');
    if out.write_all(&existing).is_err() || info.rename_over(&out, tmp, exclude).is_err() {
        let _ = info.remove_owned(&out, tmp);
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)] // expect is allowed in tests
mod tests {
    #[test]
    fn secret_sections_are_cut_to_their_names_and_counted() {
        let diff = "diff --git a/.env b/.env\nindex 1111111..2222222 100644\n--- a/.env\n+++ b/.env\n@@ -1,2 +1,3 @@\n A=1\n-B=2\n+B=3\n+C=4\n\
diff --git a/x.txt b/x.txt\nindex 1..2 100644\n--- a/x.txt\n+++ b/x.txt\n@@ -1 +1 @@\n-one\n+two\n\
diff --git a/old.txt b/keys/server.pem\nsimilarity index 80%\nrename from old.txt\nrename to keys/server.pem\nindex 1..2 100644\n--- a/old.txt\n+++ b/keys/server.pem\n@@ -1 +1 @@\n-aaa\n+bbb\n\
diff --git \"a/\\303\\251.pem\" \"b/\\303\\251.pem\"\nindex 1..2 100644\n--- \"a/\\303\\251.pem\"\n+++ \"b/\\303\\251.pem\"\n@@ -1 +1 @@\n-q\n+r\n\
diff --git a/.ssh/known b/.ssh/known\nold mode 100644\nnew mode 100755\n";
        let (out, secret) = hide_secret_sections(diff);
        for leaked in [
            "A=1",
            "B=2",
            "B=3",
            "C=4",
            "aaa",
            "bbb",
            "index 1111111",
            "@@ -1,2",
        ] {
            assert!(!out.contains(leaked), "{leaked}\n{out}");
        }
        // The ordinary file is untouched, byte for byte.
        assert!(out.contains("diff --git a/x.txt b/x.txt\nindex 1..2 100644\n--- a/x.txt\n+++ b/x.txt\n@@ -1 +1 @@\n-one\n+two\n"));
        assert!(out.contains("rename from old.txt\nrename to keys/server.pem\n"));
        assert!(out.contains("old mode 100644\nnew mode 100755\n"));
        let got: Vec<(&str, u32, u32)> = secret
            .iter()
            .map(|c| (c.path.as_str(), c.added, c.removed))
            .collect();
        assert_eq!(
            got,
            vec![
                (".env", 2, 1),
                ("keys/server.pem", 1, 1),
                ("\u{e9}.pem", 1, 1),
                (".ssh/known", 0, 0),
            ]
        );
    }

    #[test]
    fn a_diff_without_secret_files_is_returned_unchanged() {
        let diff = "diff --git a/b.txt b/b.txt\nindex 1..2 100644\n--- a/b.txt\n+++ b/b.txt\n@@ -1 +1 @@\n-x\n+y\n";
        assert_eq!(hide_secret_sections(diff), (diff.to_string(), Vec::new()));
    }

    use std::fs;
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    thread_local! {
        pub(super) static CHECK_TIME: std::cell::Cell<Option<std::time::Duration>> = const { std::cell::Cell::new(None) };
        static REPLY: std::cell::Cell<Option<(&'static str, &'static str)>> = const { std::cell::Cell::new(None) };
        static STALL: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
    }

    // Replace just the selected command, on this test thread only. The sleep has a backstop
    // so a regression fails the test instead of wedging the suite.
    pub(super) fn stall_git(c: &mut Command) {
        if let Some((arg, reply)) = REPLY.with(|s| s.get()) {
            if c.get_args().any(|a| a == arg) {
                REPLY.with(|s| s.set(None));
                *c = raw_git();
                c.args(["-c", &format!("alias.test-reply={reply}"), "test-reply"]);
                return;
            }
        }
        if STALL
            .with(|s| s.get())
            .is_some_and(|needle| c.get_args().any(|a| a == needle))
        {
            STALL.with(|s| s.set(None));
            #[cfg(unix)]
            {
                *c = Command::new("sleep");
                c.arg("30");
            }
            #[cfg(windows)]
            {
                *c = raw_git();
                c.args(["-c", "alias.hold=!sleep 30", "hold"]);
            }
        }
    }

    fn stalled(needle: &'static str, call: impl FnOnce(std::time::Instant) -> bool) {
        use std::time::{Duration, Instant};
        STALL.with(|s| s.set(Some(needle)));
        let start = Instant::now();
        // Give a loaded Windows builder time to reach the selected command.
        let until = start + Duration::from_secs(if cfg!(windows) { 15 } else { 3 });
        let expired = call(until);
        let took = start.elapsed();
        assert_eq!(
            STALL.with(|s| s.replace(None)),
            None,
            "never asked {needle}"
        );
        eprintln!("{needle} took {took:?}");
        assert!(
            expired && took < Duration::from_secs(30),
            "{needle}: {took:?}"
        );
    }

    // Exercise raw Git names even on a disk that cannot create one. Only the name of a skipped entry is
    // needed to decide whether it might conceal an edit.
    #[test]
    fn t19077_v3_an_ordinary_non_utf8_name_does_not_keep_a_clean_workspace() {
        let (_repo, work, ws) = cleanup_fixture();
        REPLY.with(|s| s.set(Some(("-v", r"!printf 'H caf\351.txt\000'"))));
        let action = clean_one(&ws, &work, false);
        assert!(REPLY.with(|s| s.take()).is_none());
        assert_eq!(action, crate::workspaces::Action::Removed);
    }

    #[test]
    fn t19077_v3_a_skipped_non_utf8_name_may_hide_an_edit() {
        use crate::workspaces::{Action, Reason, State};
        let (_repo, work, ws) = cleanup_fixture();
        REPLY.with(|s| s.set(Some(("-v", r"!printf 'S caf\351.txt\000'"))));
        let action = clean_one(&ws, &work, false);
        assert!(REPLY.with(|s| s.take()).is_none());
        assert_eq!(action, Action::Kept(State::LeftBehind(Reason::Changes)));
        assert!(work.join("a.txt").is_file());
    }

    #[test]
    fn t19077_v2_cleanup_has_time_for_a_cold_repository() {
        let start = Instant::now();
        assert!(workspace_deadline() >= start + std::time::Duration::from_secs(120));
    }

    fn cleanup_fixture() -> (Repo, PathBuf, crate::workspaces::Workspaces) {
        let repo = Repo::new(None);
        let work = repo.wt("clean");
        let ws = crate::workspaces::Workspaces::open(
            &repo.dir.join("data"),
            work.parent().expect("worktree root"),
        )
        .expect("registry");
        create_worktree(&repo.dir, &work, "clean", None).expect("worktree");
        assert!(ws.record_made(&work, &repo.dir, "clean", 1));
        (repo, work, ws)
    }

    fn clean_one(
        ws: &crate::workspaces::Workspaces,
        work: &Path,
        build: bool,
    ) -> crate::workspaces::Action {
        use crate::workspaces::{Clean, Users};
        let how = Clean {
            by_node: false,
            older_than_ms: None,
            dry_run: false,
            from_window: true,
        };
        ws.clean_chosen(
            &Users::default,
            2,
            &[work.to_owned()],
            how,
            build,
            &std::sync::atomic::AtomicBool::new(false),
        )
        .expect("recorded")
        .remove(0)
        .action
    }

    #[test]
    fn t19077_v2_a_warning_even_on_success_keeps_the_workspace() {
        use crate::workspaces::{Action, Reason, State};
        let (_repo, work, ws) = cleanup_fixture();
        REPLY.with(|s| s.set(Some(("--porcelain", "!echo unreadable >&2; exit 0"))));
        let action = clean_one(&ws, &work, false);
        assert!(REPLY.with(|s| s.take()).is_none());
        assert_eq!(action, Action::Kept(State::LeftBehind(Reason::GitFailed)));
        assert!(work.join("a.txt").is_file());
    }

    #[test]
    fn t19077_v2_a_failed_status_still_allows_a_person_to_remove_verified_build_output() {
        use crate::workspaces::Action;
        let (_repo, work, ws) = cleanup_fixture();
        fs::write(work.join("Cargo.toml"), "").expect("marker");
        fs::write(work.join(".gitignore"), "target/\n").expect("ignore");
        fs::create_dir(work.join("target")).expect("build");
        REPLY.with(|s| s.set(Some(("--porcelain", "!exit 128"))));
        let action = clean_one(&ws, &work, true);
        assert!(REPLY.with(|s| s.take()).is_none());
        assert_eq!(
            action,
            Action::BuildOutputRemoved(vec!["target".to_owned()])
        );
        assert!(work.join("a.txt").is_file() && !work.join("target").exists());
    }

    #[cfg(unix)]
    #[test]
    fn t19077_v2_an_unreadable_untracked_directory_keeps_the_workspace() {
        use crate::workspaces::{Action, Reason, State};
        use std::os::unix::fs::PermissionsExt;
        let (_repo, work, ws) = cleanup_fixture();
        let shut = work.join("private");
        fs::create_dir(&shut).expect("folder");
        fs::write(shut.join("notes"), "keep").expect("notes");
        fs::set_permissions(&shut, fs::Permissions::from_mode(0o000)).expect("close");
        if fs::read_dir(&shut).is_ok() {
            fs::set_permissions(&shut, fs::Permissions::from_mode(0o700)).expect("restore");
            return; // root
        }
        let action = clean_one(&ws, &work, false);
        let _ = fs::set_permissions(&shut, fs::Permissions::from_mode(0o700));
        assert_eq!(action, Action::Kept(State::LeftBehind(Reason::GitFailed)));
        assert!(shut.join("notes").is_file());
    }

    #[cfg(unix)]
    #[test]
    fn t19077_v2_an_inaccessible_skipped_file_is_not_absent() {
        let repo = Repo::new(None);
        let dir = repo.dir.join("docs");
        fs::create_dir(&dir).expect("folder");
        fs::write(dir.join("notes"), "keep").expect("write");
        repo.commit("notes");
        repo.git(&["update-index", "--skip-worktree", "docs/notes"]);
        fs::rename(&dir, repo.dir.join("saved")).expect("save");
        std::os::unix::fs::symlink("docs", &dir).expect("loop");
        assert!(hides_changes(&repo.dir, workspace_deadline()).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn t19077_v2_an_inaccessible_modules_folder_is_not_absent() {
        let repo = Repo::new(None);
        std::os::unix::fs::symlink("modules", repo.dir.join(".git/modules")).expect("loop");
        assert!(has_submodules(&repo.dir, workspace_deadline()).is_err());
    }

    /// On a disk that takes such a name (macOS does not): the real file, its clean copy and one with a hidden edit.
    #[cfg(unix)]
    #[test]
    fn t19077_a_real_name_outside_utf8_keeps_only_the_hidden_edit() {
        use crate::workspaces::{Clean, Users, Workspaces};
        use std::os::unix::ffi::OsStrExt;
        let name = std::ffi::OsStr::from_bytes(b"caf\xe9.txt");
        let repo = Repo::new(None);
        if fs::write(repo.dir.join(name), "one\n").is_err() {
            return;
        }
        repo.commit("caf");
        let (plain, kept) = (repo.wt("plain"), repo.wt("kept"));
        let ws = Workspaces::open(&repo.dir.join("data"), plain.parent().expect("root"))
            .expect("registry");
        for (path, branch) in [(&plain, "plain"), (&kept, "kept")] {
            create_worktree(&repo.dir, path, branch, None).expect("worktree");
            assert!(ws.record_made(path, &repo.dir, branch, 1));
        }
        assert!(raw_git()
            .arg("-C")
            .arg(&kept)
            .args(["update-index", "--skip-worktree"])
            .arg(name)
            .status()
            .expect("git")
            .success());
        fs::write(kept.join(name), "changed and hidden\n").expect("write");
        let how = Clean {
            by_node: false,
            older_than_ms: None,
            dry_run: false,
            from_window: true,
        };
        let done = ws
            .clean_chosen(
                &Users::default,
                2,
                &[plain.clone(), kept.clone()],
                how,
                false,
                &std::sync::atomic::AtomicBool::new(false),
            )
            .expect("recorded");
        assert!(!plain.exists() && kept.exists(), "{done:?}");
    }

    #[test]
    fn t19077_a_drive_lost_after_the_folder_probe_spares_the_workspace_and_the_pass_continues() {
        use crate::workspaces::{Action, Clean, Reason, State, Users, Workspaces};
        let repo = Repo::new(None);
        let slow = repo.wt("slow");
        let next = repo.wt("next");
        let ws = Workspaces::open(
            &repo.dir.join("data"),
            slow.parent().expect("worktree root"),
        )
        .expect("registry");
        for (path, branch) in [(&slow, "slow"), (&next, "next")] {
            create_worktree(&repo.dir, path, branch, None).expect("worktree");
            assert!(ws.record_made(path, &repo.dir, branch, 1));
        }
        let how = Clean {
            by_node: false,
            older_than_ms: None,
            dry_run: false,
            from_window: true,
        };
        // Both folders answer. Only the first status after the folder check hangs.
        CHECK_TIME.with(|s| {
            s.set(Some(std::time::Duration::from_secs(if cfg!(windows) {
                15
            } else {
                3
            })))
        });
        STALL.with(|s| s.set(Some("--porcelain")));
        let start = std::time::Instant::now();
        let done = ws
            .clean_chosen(
                &Users::default,
                2,
                &[slow.clone(), next.clone()],
                how,
                false,
                &std::sync::atomic::AtomicBool::new(false),
            )
            .expect("both workspaces recorded");
        let took = start.elapsed();
        assert_eq!(STALL.with(|s| s.replace(None)), None);
        // The stand-in returns success after 30 s. Waiting for it would remove both; do not time the healthy
        // workspace against that limit (a busy Windows machine may take seconds per Git process).
        assert_eq!(
            done[0].action,
            Action::Kept(State::LeftBehind(Reason::GitFailed)),
            "{took:?}: {done:?}"
        );
        assert_eq!(done[1].action, Action::Removed);
        assert!(slow.join("a.txt").is_file() && !next.exists());
        assert_eq!(ws.records().len(), 1);
    }

    #[test]
    fn t19077_expired_checks_neither_assume_a_detached_head_nor_allow_build_output_removal() {
        let repo = Repo::new(None);
        let past = Instant::now();
        assert!(matches!(
            current_branch(&repo.dir, past),
            Err(GitError::TimedOut)
        ));
        assert!(matches!(
            ignored_untracked_until(&repo.dir, "target", past),
            Err(GitError::TimedOut)
        ));
    }

    #[test]
    fn t18734_index() {
        let r = Repo::new(None);
        stalled("--stage", |u| {
            status_until(&r.dir, u).expect("read").is_none()
        });
    }

    #[test]
    fn t18734_filters() {
        let r = Repo::new(None);
        stalled("--show-scope", |u| {
            changed_paths_until(&r.dir, None, u).expect("read").1
        });
    }

    #[test]
    fn t18734_unborn() {
        let r = Repo::unborn();
        fs::write(r.dir.join("a"), "one").expect("read");
        r.git(&["add", "a"]);
        for needle in ["--verify", "--show-object-format"] {
            stalled(needle, |u| status_until(&r.dir, u).expect("read").is_none());
        }
    }

    #[test]
    fn t18734_stdout_ends_while_git_is_still_running() {
        let r = Repo::new(None);
        stalled("log", |u| {
            let (mut child, tree) = refs_only(&r.dir)
                .args(["log"])
                .spawn_reader(Some(u))
                .expect("spawn");
            // Model a closed stdout on both platforms. No writer remains to keep the reader waiting.
            drop(child.stdout.take());
            let (_, cut, _) =
                finish_capped(&mut child, tree.as_ref(), 100, Some(u)).expect("finish");
            cut
        });
    }

    #[test]
    fn t18734_diff_filters() {
        let r = Repo::new(None);
        stalled("--show-scope", |u| {
            diff_until(&r.dir, None, false, u).expect("diff").2
        });
    }

    #[test]
    fn t18734_history() {
        let r = Repo::new(None);
        for needle in ["--verify", "log"] {
            stalled(needle, |u| {
                matches!(log_until(&r.dir, 30, "HEAD", u), Err(GitError::TimedOut))
            });
        }
    }

    #[test]
    fn t18734_with_time_to_spare() {
        let r = Repo::new(None);
        let cached = trusted_alternates::data_dir().is_some();
        fs::write(r.dir.join("a.txt"), "two\n").expect("read");
        let until = std::time::Instant::now() + std::time::Duration::from_secs(120);
        let count = |call: &dyn Fn()| {
            let before = GIT_STARTS.with(|n| n.get());
            call();
            GIT_STARTS.with(|n| n.get()) - before
        };
        let status_call = || {
            assert_eq!(
                status_until(&r.dir, until)
                    .expect("read")
                    .expect("read")
                    .files_changed,
                1
            )
        };
        let diff_call = || {
            assert!(diff_until(&r.dir, None, false, until)
                .expect("read")
                .0
                .contains("+two"))
        };
        let paths_call = || {
            assert_eq!(
                changed_paths_until(&r.dir, None, until)
                    .expect("read")
                    .0
                    .len(),
                1
            )
        };
        let history = || assert_eq!(log_until(&r.dir, 30, "HEAD", until).expect("read").len(), 1);
        let counts = [
            count(&status_call),
            count(&diff_call),
            count(&paths_call),
            count(&history),
        ];
        fs::write(r.dir.join("new.txt"), "hello\n").expect("write");
        let combined = count(&|| {
            let answer = window_diff(&r.dir, None, false, until).expect("window");
            assert!(!answer.text_cut && !answer.paths_cut);
            assert!(
                answer.text.find("+two").expect("tracked")
                    < answer.text.find("+hello").expect("new")
            );
            assert_eq!(
                answer
                    .paths
                    .iter()
                    .map(|f| f.path.as_slice())
                    .collect::<Vec<_>>(),
                [b"a.txt".as_slice(), b"new.txt"]
            );
        });
        assert_eq!(combined + 2, counts[1] + counts[2]);
        eprintln!("status/diff/paths/log starts {counts:?}, window {combined}");
        // Two index listings per call without node data. With it, only the first
        // status lists the index. The same bytes then hit the cache.
        if cached {
            assert_eq!(counts, [4, 3, 4, 2]);
        } else {
            assert_eq!(counts, [5, 5, 6, 2]);
        }
    }

    #[test]
    fn t18734_post_check_discards_the_answer() {
        let r = Repo::unborn();
        fs::write(r.dir.join("a"), "one").expect("write");
        stalled("--stage", |u| {
            let answer = with_work_tree_links(&r.dir, Some(u), || {
                r.git(&["add", "a"]);
                Ok("unchecked")
            });
            matches!(answer, Err(GitError::TimedOut))
        });
    }

    #[test]
    fn t18734_a_late_probe_is_not_cached() {
        let known = std::sync::OnceLock::new();
        assert!(!config_env_answer(
            &known,
            raw_git,
            Some(std::time::Instant::now())
        ));
        assert_eq!(known.get(), None);
        assert!(config_env_answer(
            &known,
            raw_git,
            Some(std::time::Instant::now() + WINDOW_GIT_TIME)
        ));
    }

    /// t-15605: a log line names the Git call, past the `-c` settings before it.
    #[test]
    fn a_log_line_names_the_git_call_past_its_settings() {
        assert_eq!(
            git_call(&["-c", "gc.auto=0", "-c", "x=y", "fetch", "--quiet"]),
            "fetch"
        );
        assert_eq!(
            git_call(&["symbolic-ref", "--quiet", "HEAD"]),
            "symbolic-ref"
        );
        assert_eq!(git_call(&["-c"]), "");
    }

    /// t-15605: a task's place is the branch and its commit, a detached HEAD answers with no branch, and a first look that runs out of
    /// time leaves both empty and says which look it was. A deadline of "now" is past before any Git starts: `bounded_io` looks at it
    /// before it starts one, so this cannot come out either way by chance.
    #[test]
    fn a_tasks_place_is_empty_after_a_look_that_ran_out_of_time() {
        let repo = Repo::new(None);
        repo.git(&["commit", "--allow-empty", "-q", "-m", "one"]);
        let commit = repo.git(&["rev-parse", "HEAD"]).trim().to_string();
        let place = TaskPosition {
            branch: "main".into(),
            head: commit.clone(),
            timed_out: None,
        };
        assert_eq!(task_position(&repo.dir), place);
        let late = task_position_until(&repo.dir, std::time::Instant::now());
        let empty = TaskPosition {
            timed_out: Some("symbolic-ref"),
            ..TaskPosition::default()
        };
        assert_eq!(late, empty);
        repo.git(&["checkout", "-q", "--detach"]);
        let detached = TaskPosition {
            head: commit,
            ..TaskPosition::default()
        };
        assert_eq!(task_position(&repo.dir), detached);
    }

    #[test]
    fn owner_reference_clone_reports_its_own_changes() {
        let source = Repo::new(None);
        let clone = source.dir.join("reference");
        assert!(raw_git()
            .args(["clone", "--quiet", "--no-local", "--reference"])
            .arg(&source.dir)
            .arg(&source.dir)
            .arg(&clone)
            .status()
            .expect("reference clone")
            .success());

        let data = source.dir.join("data");
        fs::create_dir(&data).expect("data directory");
        trusted_alternates::set_test_data(&data);
        let shared = source.dir.join("shared");
        assert!(raw_git()
            .args(["clone", "--quiet", "--shared"])
            .arg(&source.dir)
            .arg(&shared)
            .status()
            .expect("shared clone")
            .success());
        trusted_alternates::Baseline::capture(&shared)
            .expect("shared clone settings")
            .save(&data)
            .expect("shared clone record");
        assert!(status(&shared).is_ok());

        let baseline = trusted_alternates::Baseline::capture(&clone).expect("reference settings");
        baseline.save(&data).expect("private record");
        let work = source.wt("w1");
        create_worktree(&clone, &work, "registered", None)
            .expect("worktree from registered checkout");
        let links = made_links(&work).expect("recorded derived worktree");
        assert!(links.trusted_record.is_some());
        assert!(status(&work).is_ok());
        forget_made_worktree(&work);
        assert!(adopt_made(&links));
        assert!(status(&work).is_ok());

        fs::write(clone.join("a.txt"), "owner change\n").expect("local change");
        assert!(diff(&clone, None)
            .expect("owner checkout diff")
            .contains("+owner change"));

        let original = pin(&clone);
        let extra = clone.join(".git/objects/info/http-alternates");
        fs::write(&extra, []).expect("empty alternate");
        assert!(matches!(pin(&clone), Pin::Moved));
        assert!(matches!(
            verify_pin(&original, &clone),
            Err(GitError::LinksMoved(_))
        ));
        fs::remove_file(extra).expect("restore absence");

        let source_objects = source.dir.join(".git/objects");
        let saved_objects = source.dir.join("original-objects");
        fs::rename(&source_objects, &saved_objects).expect("move ordinary object store");
        fs::create_dir(&source_objects).expect("replacement directory");
        assert!(matches!(pin(&clone), Pin::Moved));
        assert!(matches!(pin(&work), Pin::Moved));
        fs::remove_dir(&source_objects).expect("remove empty replacement");
        fs::rename(saved_objects, source_objects).expect("restore ordinary object store");

        let git_dir = clone.join(".git");
        let saved_git_dir = clone.join("original-git");
        fs::rename(&git_dir, &saved_git_dir).expect("move ordinary Git directory");
        assert!(matches!(pin(&clone), Pin::Moved));
        fs::rename(saved_git_dir, git_dir).expect("restore ordinary Git directory");

        trusted_alternates::revoke(&data, &clone).expect("revoke");
        assert!(matches!(pin(&clone), Pin::Refused));
        assert!(matches!(pin(&work), Pin::Moved));
        forget_made_worktree(&work);
    }

    #[test]
    fn made_worktree_rejects_an_added_empty_alternates_file() {
        let repo = Repo::new(None);
        let work = repo.wt("w1");
        create_worktree(&repo.dir, &work, "alternates", None).expect("worktree");
        let original = pin(&work);
        assert!(verify_pin(&original, &work).is_ok());
        let registry = repo.dir.join("data");
        let worktree_root = work.parent().expect("worktree root");
        let workspaces =
            crate::workspaces::Workspaces::open(&registry, worktree_root).expect("registry");
        assert!(workspaces.record_made(&work, &repo.dir, "alternates", 1));

        let info = repo.dir.join(".git/objects/info");
        fs::create_dir_all(&info).expect("objects info");
        for name in ["alternates", "http-alternates"] {
            let file = info.join(name);
            // Empty files test the presence boundary without supplying another object store.
            fs::write(&file, []).expect("empty alternate");
            for candidate in [&original, &pin(&work)] {
                assert!(matches!(
                    verify_pin(candidate, &work),
                    Err(GitError::LinksMoved(_))
                ));
            }
            forget_made_worktree(&work);
            crate::workspaces::Workspaces::open(&registry, worktree_root).expect("reopen registry");
            assert!(matches!(pin(&work), Pin::Moved));
            fs::remove_file(file).expect("restore absence");
        }
        assert!(verify_pin(&original, &work).is_ok());
        forget_made_worktree(&work);
    }

    #[test]
    fn made_worktree_keeps_its_recorded_reference_clone_alternates() {
        let source = Repo::new(None);
        let clone = source.dir.join("reference");
        assert!(raw_git()
            .args(["clone", "--quiet", "--no-local", "--reference"])
            .arg(&source.dir)
            .arg(&source.dir)
            .arg(&clone)
            .status()
            .expect("reference clone")
            .success());

        // The general plain checkout policy rejects alternates. Prepare an ordinary
        // reference checkout with Git to exercise the recorded linked-worktree path.
        let work = source.wt("w1");
        assert!(raw_git()
            .arg("-C")
            .arg(&clone)
            .args(["worktree", "add", "--quiet", "-b", "fixture"])
            .arg(&work)
            .status()
            .expect("worktree")
            .success());
        record_made(&work, None);
        let links = made_links(&work).expect("recorded links");
        assert!(matches!(
            links.alternates,
            Alternates::Recorded {
                local: Some(_),
                http: None
            }
        ));

        fs::write(work.join("a.txt"), "reference clone change\n").expect("local change");
        assert!(diff(&work, None)
            .expect("diff")
            .contains("+reference clone change"));
        forget_made_worktree(&work);
        assert!(adopt_made(&links));
        assert!(diff(&work, None)
            .expect("diff after adoption")
            .contains("+reference clone change"));
        forget_made_worktree(&work);
    }

    /// t-13820: the root without a Git process is the one Git says, from a subfolder and in a linked worktree too, and a repository with
    /// no commit yet has one as well; a folder outside any checkout has none.
    #[test]
    fn the_root_read_from_the_folders_is_the_checkouts() {
        let repo = Repo::new(None);
        let nested = repo.dir.join("src").join("deep");
        fs::create_dir_all(&nested).expect("nested folder");
        for at in [&repo.dir, &nested] {
            let said = discover_checkout(at).expect("checkout").root;
            assert_eq!(checkout_root(at), Some(said), "{}", at.display());
        }
        let linked = repo.dir.with_extension("linked");
        repo.git(&[
            "worktree",
            "add",
            "-q",
            "--detach",
            &linked.to_string_lossy(),
        ]);
        let said = discover_checkout(&linked).expect("linked").root;
        assert_eq!(checkout_root(&linked), Some(said));
        let _ = fs::remove_dir_all(&linked);

        let plain = repo.dir.with_extension("plain");
        fs::create_dir_all(&plain).expect("folder");
        assert_eq!(checkout_root(&plain), None, "outside a checkout");
        let _ = fs::remove_dir_all(&plain);

        let unborn = Repo::unborn();
        let sub = unborn.dir.join("sub");
        fs::create_dir_all(&sub).expect("folder");
        assert!(discover_checkout(&sub).is_err(), "no commit yet");
        assert_eq!(checkout_root(&sub), Some(unborn.dir.clone()));
    }

    #[test]
    fn g019_nested_local_checkout_selects_the_plain_pin() {
        let repo = Repo::new(None);
        let nested = repo.dir.join("src").join("local");
        fs::create_dir_all(&nested).expect("nested folder");
        assert!(matches!(pin(&nested), Pin::Plain(..)));
        assert_eq!(discover_checkout(&nested).expect("checkout").root, repo.dir);
        assert!(matches!(
            enclosing_pin(&nested, Some(&repo.dir), None),
            Pin::Refused
        ));
        assert!(matches!(
            enclosing_pin(&nested, None, Some(&repo.dir)),
            Pin::Refused
        ));
        assert!(matches!(
            enclosing_pin(&repo.dir, Some(&repo.dir), None),
            Pin::Plain(..)
        ));

        fs::write(nested.join("local.txt"), "old\n").expect("tracked file in selection");
        repo.commit("nested file");
        fs::write(nested.join("local.txt"), "new\n").expect("change in selection");
        fs::write(repo.dir.join("a.txt"), "outside the selection\n").expect("change at root");
        let patch = diff(&nested, None).expect("nested diff");
        assert!(patch.contains("+new"));
        assert!(!patch.contains("outside the selection"));
    }

    #[test]
    fn g019_plain_pin_rechecks_directory_identity() {
        let repo = Repo::new(None);
        let git_dir = repo.dir.join(".git");
        let saved = repo.dir.join("old-directory");
        let command = refs_only(&repo.dir);
        assert!(command.verify().is_ok());
        // Compare normal directory identities without starting a Git command.
        fs::rename(&git_dir, &saved).expect("save directory");
        fs::create_dir(&git_dir).expect("different directory");
        assert!(matches!(command.verify(), Err(GitError::LinksMoved(_))));
    }

    /// Plain git for the controls, with none of the repository-location variables a calling git (a hook) may have set, which would
    /// make it ignore the `.git` a test planted.
    fn raw_git() -> Command {
        let mut c = Command::new("git");
        for v in [
            "GIT_DIR",
            "GIT_COMMON_DIR",
            "GIT_WORK_TREE",
            "GIT_INDEX_FILE",
            "GIT_OBJECT_DIRECTORY",
            "GIT_CONFIG_COUNT",
        ] {
            c.env_remove(v);
        }
        c
    }

    /// Windows canonicalizes to `\\?\C:\...`, which git cannot use; drop the verbatim prefix.
    fn plain(p: PathBuf) -> PathBuf {
        match p.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
            Some(rest) => PathBuf::from(rest),
            None => p,
        }
    }

    #[test]
    fn long_path_edit_is_not_a_deletion_f517860() {
        let r = Repo::new(None);
        let rel = format!(
            "{}değişiklik.txt",
            "a-long-directory-name-for-the-windows-path-test/".repeat(6)
        );
        let file = r.dir.join(&rel);
        fs::create_dir_all(file.parent().expect("parent")).expect("create deep directory");
        fs::write(&file, "first\n").expect("write long path");
        r.git(&["-c", "core.longpaths=true", "add", "--", &rel]);
        r.git(&[
            "-c",
            "core.longpaths=true",
            "commit",
            "-qm",
            "add long path",
        ]);
        r.git(&["config", "--local", "core.longpaths", "false"]);
        fs::write(&file, "second line\n").expect("edit long path");
        let (files, cut) = changed_paths(&r.dir, None).expect("list edit");
        assert!(!cut);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, rel.as_bytes());
        assert_eq!(files[0].kind, ChangeKind::Modified);
        assert!(diff(&r.dir, Some(&rel))
            .expect("diff long path")
            .contains("+second line"));
        fs::remove_file(&file).expect("delete long path");
        let (files, cut) = changed_paths(&r.dir, None).expect("list deletion");
        assert!(!cut);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].kind, ChangeKind::Deleted);
        assert_eq!(
            r.git(&["config", "--local", "core.longpaths"]).trim(),
            "false"
        );
    }

    /// A temporary repository with one commit on `main`, removed on drop.
    struct Repo {
        dir: PathBuf,
        extra_dirs: std::sync::Mutex<Vec<PathBuf>>,
    }

    impl Repo {
        fn new(remote: Option<&str>) -> Self {
            let r = Self::unborn();
            if let Some(url) = remote {
                r.git(&["remote", "add", "origin", url]);
            }
            fs::write(r.dir.join("a.txt"), "one\n").expect("write");
            r.commit("first");
            r
        }

        /// A temporary repository on `main` with no commit yet.
        fn unborn() -> Self {
            super::test_slots::enter();
            static N: AtomicU32 = AtomicU32::new(0);
            let nonce = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos();
            let dir = std::env::temp_dir().join(format!(
                "agora-git-{}-{}-{nonce}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&dir).expect("mkdir");
            // Canonicalize: macOS temp dirs are symlinks and git reports real paths.
            let dir = plain(dir.canonicalize().expect("canonicalize"));
            let r = Self {
                dir,
                extra_dirs: std::sync::Mutex::new(Vec::new()),
            };
            assert!(raw_git()
                .arg("-C")
                .arg(&r.dir)
                .args(["init", "-q", "-b", "main"])
                .status()
                .expect("git init")
                .success());
            r
        }

        fn git(&self, args: &[&str]) -> String {
            git(
                &self.dir,
                &[
                    &[
                        "-c",
                        "user.name=t",
                        "-c",
                        "user.email=t@example.com",
                        "-c",
                        "commit.gpgsign=false",
                        // A commit would start Git's upkeep in the background, which writes to `.git` while a test compares it.
                        "-c",
                        "maintenance.auto=false",
                    ],
                    args,
                ]
                .concat(),
            )
            .unwrap_or_else(|e| panic!("git {args:?}: {e:?}"))
        }

        fn commit(&self, msg: &str) {
            self.git(&["add", "-A"]);
            self.git(&["commit", "-q", "-m", msg]);
        }

        fn wt(&self, name: &str) -> PathBuf {
            let path = self.dir.with_file_name(format!(
                "{}-{name}",
                self.dir.file_name().expect("name").to_string_lossy()
            ));
            self.extra_dirs
                .lock()
                .expect("extra dirs")
                .push(path.clone());
            path
        }

        fn extra_dir(&self, name: &str) -> PathBuf {
            let path = self.dir.with_file_name(format!(
                "{}-{name}",
                self.dir.file_name().expect("name").to_string_lossy()
            ));
            fs::create_dir(&path).expect("mkdir extra");
            self.extra_dirs
                .lock()
                .expect("extra dirs")
                .push(path.clone());
            path
        }
    }

    impl Drop for Repo {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
            for path in self.extra_dirs.get_mut().expect("extra dirs").drain(..) {
                let _ = fs::remove_dir_all(path);
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn only_a_plain_file_counts_as_one_that_cannot_be_opened() {
        use std::os::unix::fs::PermissionsExt;
        let r = Repo::new(None);
        let d = r.dir.as_path();
        fs::write(d.join("shut"), "x").expect("write");
        std::fs::set_permissions(d.join("shut"), std::fs::Permissions::from_mode(0o000))
            .expect("mode");
        std::os::unix::fs::symlink("shut", d.join("link")).expect("link");
        std::os::unix::fs::symlink("nowhere", d.join("dead")).expect("link");
        let fifo = std::process::Command::new("mkfifo")
            .arg(d.join("fifo"))
            .status();
        assert!(fifo.expect("mkfifo").success());
        for other in ["a.txt", "link", "dead", "fifo", "gone"] {
            assert!(!cannot_be_opened(&d.join(other)), "{other}");
        }
        if std::fs::File::open(d.join("shut")).is_err() {
            assert!(cannot_be_opened(&d.join("shut")));
            // No time left: the search ends before it opens anything.
            fs::write(d.join("a.txt"), "changed\n").expect("write");
            let past = std::time::Instant::now();
            assert!(unopened_changes(d, "HEAD", ".", Some(past)).is_err());
        }
    }

    // F518757: git gives the whole diff up at one file it cannot open.
    #[cfg(unix)]
    #[test]
    fn one_file_that_cannot_be_opened_does_not_hide_the_other_changes() {
        use std::os::unix::fs::PermissionsExt;
        for committed in [true, false] {
            let r = Repo::new(None);
            let d = r.dir.as_path();
            for f in ["a.txt", "b[1].txt", "c.txt"] {
                fs::write(d.join(f), "one\n").expect("test");
            }
            r.commit("files");
            if !committed {
                r.git(&["checkout", "-q", "--orphan", "fresh"]);
            }
            fs::write(d.join("a.txt"), "one\ntwo\n").expect("test");
            fs::write(d.join("b[1].txt"), "one\nhidden\n").expect("test");
            let shut = d.join("b[1].txt");
            std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o000)).expect("test");
            if std::fs::File::open(&shut).is_ok() {
                return; // root opens every file
            }
            let text = diff(d, None).expect("test");
            assert!(text.contains("+two"), "{text}");
            assert!(!text.contains("b[1].txt"), "{text}");
            let (files, cut) = changed_paths(d, None).expect("test");
            let named = files.iter().find(|f| f.path == b"b[1].txt").expect("test");
            assert_eq!(
                (named.kind, named.line_counts, cut),
                (ChangeKind::Modified, None, false)
            );
            assert_eq!(files.len() as u32, status(d).expect("test").files_changed);
            assert_eq!(diff(d, Some("b[1].txt")).expect("test"), "");
            std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o644)).expect("test");
            assert!(diff(d, None).expect("test").contains("+hidden"));
        }
    }

    /// ADR-0071: every changed file of the diff's scope, as git names it: modified, deleted, renamed (with where it came from), a binary
    /// one marked, and the untracked ones the diff shows as added (a binary one by its NUL). A path limits the scope as for the diff.
    #[test]
    fn the_diff_names_every_changed_file() {
        let r = Repo::new(None);
        fs::write(r.dir.join("b.txt"), "bee\n").expect("write");
        fs::write(
            r.dir.join("c.txt"),
            "a long enough line to be found again\nand another\n",
        )
        .expect("write");
        fs::write(r.dir.join("blob.bin"), [0u8, 1, 2, 0, 3]).expect("write");
        r.commit("second");
        fs::write(r.dir.join("a.txt"), "two\n").expect("write");
        fs::remove_file(r.dir.join("b.txt")).expect("rm");
        r.git(&["mv", "c.txt", "d.txt"]);
        fs::write(r.dir.join("blob.bin"), [0u8, 9, 9, 0]).expect("write");
        fs::write(r.dir.join("new.txt"), "new\n").expect("write");
        fs::write(r.dir.join("new.bin"), [7u8, 0, 7]).expect("write");

        let (files, cut) = changed_paths(&r.dir, None).expect("paths");
        assert!(!cut);
        let find = |p: &str| {
            files
                .iter()
                .find(|f| f.path == p.as_bytes())
                .unwrap_or_else(|| panic!("{p}: {files:?}"))
        };
        assert_eq!(find("a.txt").kind, ChangeKind::Modified);
        assert_eq!(find("b.txt").kind, ChangeKind::Deleted);
        let d = find("d.txt");
        assert_eq!(
            (d.kind, d.old_path.as_slice()),
            (ChangeKind::Renamed, b"c.txt".as_slice())
        );
        assert!(find("blob.bin").binary && !find("a.txt").binary);
        assert_eq!(find("blob.bin").line_counts, None);
        assert_eq!(find("a.txt").line_counts, Some((1, 1)));
        assert_eq!(find("b.txt").line_counts, Some((0, 1)));
        assert_eq!(d.line_counts, Some((0, 0)));
        assert_eq!(find("new.txt").line_counts, None);
        assert_eq!(find("new.txt").kind, ChangeKind::Added);
        assert!(!find("new.txt").binary && find("new.bin").binary);
        assert_eq!(files.len(), 6, "{files:?}");
        // A path limits it as it limits the diff.
        let (one, _) = changed_paths(&r.dir, Some("a.txt")).expect("paths");
        assert_eq!(
            one.iter().map(|f| f.path.clone()).collect::<Vec<_>>(),
            vec![b"a.txt".to_vec()]
        );
    }

    /// ADR-0071: git's `--raw --numstat -z` output is read back exactly, a rename's two names and a binary's `-` counts included.
    #[test]
    fn a_cut_name_list_keeps_only_whole_names() {
        assert_eq!(whole_fields(b"a.txt\0src/secr", true), b"a.txt\0");
        assert_eq!(whole_fields(b"src/secr", true), b"");
        // Negative control: an uncut list is read as it is.
        assert_eq!(whole_fields(b"a.txt\0b", false), b"a.txt\0b");
    }

    /// F1 of the t-625 review: a new file is judged by what was opened, without following a link or waiting on a FIFO.
    #[test]
    fn telling_a_binary_file_never_follows_a_link_or_waits() {
        let r = Repo::new(None);
        fs::write(r.dir.join("b.bin"), b"x\0y").expect("write");
        fs::write(r.dir.join("t.txt"), b"text").expect("write");
        assert!(untracked_binary(&r.dir, "b.bin"));
        assert!(!untracked_binary(&r.dir, "t.txt"));
        if agora_platform::symlink(&r.dir.join("b.bin"), &r.dir.join("link.bin")).is_ok() {
            assert!(!untracked_binary(&r.dir, "link.bin"));
        }
        let fifo = r.dir.join("pipe");
        if Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .is_ok_and(|s| s.success())
            && fs::metadata(&fifo).is_ok_and(|m| !m.is_file())
        {
            let (tx, rx) = std::sync::mpsc::channel();
            let dir = r.dir.clone();
            std::thread::spawn(move || {
                let _ = tx.send(untracked_binary(&dir, "pipe"));
            });
            assert_eq!(
                rx.recv_timeout(std::time::Duration::from_secs(5)),
                Ok(false),
                "a FIFO is not waited on"
            );
        }
    }

    #[test]
    fn raw_numstat_output_is_read_back() {
        let out = b":100644 100644 aaa bbb M\0a.txt\0:100644 100644 aaa aaa R100\0old.txt\0new.txt\0:000000 100644 0 ccc A\0x.bin\x003\t1\ta.txt\x000\t0\t\0old.txt\0new.txt\0-\t-\tx.bin\0";
        let files = parse_raw_numstat(out);
        assert_eq!(files.len(), 3);
        assert_eq!(
            (
                files[1].kind,
                files[1].path.as_slice(),
                files[1].old_path.as_slice()
            ),
            (
                ChangeKind::Renamed,
                b"new.txt".as_slice(),
                b"old.txt".as_slice()
            )
        );
        assert!(files[2].binary && !files[0].binary && !files[1].binary);
        assert_eq!(files[0].line_counts, Some((3, 1)));
        assert_eq!(files[1].line_counts, Some((0, 0)));
        assert_eq!(files[2].line_counts, None);
        let cut = out.iter().position(|&b| b == b'3').expect("first count");
        assert!(parse_raw_numstat(whole_fields(&out[..cut], true))
            .iter()
            .all(|file| file.line_counts.is_none()));
    }

    /// Git for Windows can start the real git as a child. Force a second writer on every installation:
    /// the alias shell inherits stdout and holds it for six seconds even if the git we started is killed.
    #[cfg(windows)]
    #[test]
    fn a_git_deadline_ends_the_program_holding_its_output() {
        use std::time::{Duration, Instant};
        let r = Repo::new(None);
        let command = hardened(&r.dir);
        let started = Instant::now();
        let (out, cut) = capped_until(
            command,
            &[
                "-c",
                "alias.pipehold=!echo ready; sleep 6; echo late",
                "pipehold",
            ],
            1024,
            Some(started + Duration::from_secs(2)),
        )
        .expect("alias");
        let took = started.elapsed();
        assert!(cut, "not cut in {took:?}: {out:?}");
        assert!(took < Duration::from_secs(5), "waited {took:?}: {out:?}");
        assert_eq!(out.trim(), "ready");
    }

    // NTFS allocates the full length unless the file is marked sparse first. Never grow the
    // fixture if that failed. As on Unix, git still has to read and hash two GiB of zeros.
    #[cfg(any(unix, windows))]
    fn grow_slow_diff_fixture(path: &Path) {
        #[cfg(windows)]
        {
            let marked = Command::new("fsutil")
                .args(["sparse", "setflag"])
                .arg(path)
                .output()
                .expect("mark the test file sparse");
            assert!(marked.status.success(), "fsutil sparse setflag: {marked:?}");
        }
        fs::OpenOptions::new()
            .write(true)
            .open(path)
            .expect("open")
            .set_len(2 << 30)
            .expect("grow");
    }

    /// t-5149 F2482: a window's diff stops its gits at its time bound and says the text and the names were cut. A tracked file grown
    /// to 2 GiB (sparse) keeps git hashing it for seconds; with a bound of 300 ms the answer comes long
    /// before that. Control: the same calls with time to spare answer in full and say nothing was cut.
    #[cfg(any(unix, windows))]
    #[test]
    fn a_windows_diff_stops_git_at_its_time_bound_and_says_it_was_cut() {
        use std::time::{Duration, Instant};
        let r = Repo::new(None);
        fs::write(r.dir.join("a.txt"), "two\n").expect("write");
        let spare = Instant::now() + Duration::from_secs(120);
        let (d, _, timed_out) = diff_until(&r.dir, None, false, spare).expect("diff");
        assert!(!timed_out && d.contains("+two"), "{d}");
        let (names, cut) = changed_paths_until(&r.dir, None, spare).expect("paths");
        assert!(!cut && names.len() == 1, "{names:?}");

        grow_slow_diff_fixture(&r.dir.join("a.txt"));
        let started = Instant::now();
        let until = started + Duration::from_millis(300);
        let (_, _, timed_out) = diff_until(&r.dir, None, false, until).expect("diff");
        let (_, cut) = changed_paths_until(&r.dir, None, until).expect("paths");
        let took = started.elapsed();
        assert!(timed_out, "the diff was not cut ({took:?})");
        assert!(cut, "the names were not cut ({took:?})");
        assert!(took < Duration::from_secs(5), "{took:?}");
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn t18734_a_slow_tracked_file_keeps_the_new_file() {
        let r = Repo::new(None);
        trusted_alternates::set_test_data(&r.extra_dir("data"));
        grow_slow_diff_fixture(&r.dir.join("a.txt"));
        fs::write(r.dir.join("new.txt"), "hello\n").expect("write");
        // Force a cache miss on the last submodule check, just as a concurrent
        // git add would. Stall the tracked read regardless of hashing speed.
        let dir = r.dir.clone();
        fs::write(dir.join("other.txt"), "other\n").expect("write");
        diff_index::BEFORE_CHECK.with(|hook| {
            hook.set(Some(Box::new(move || {
                git(&dir, &["add", "--", "other.txt"]).expect("add during copy");
            })))
        });
        stalled("diff", |until| {
            let answer = window_diff(&r.dir, None, false, until).expect("window");
            assert!(
                answer.text.contains("+hello") && answer.paths.iter().any(|f| f.path == b"new.txt"),
                "{:?} {:?}",
                answer.text,
                answer.paths
            );
            answer.text_cut && answer.paths_cut
        });
        assert!(r.git(&["ls-files", "other.txt"]).contains("other.txt"));
    }

    #[test]
    fn t18734_a_late_head_check_keeps_new_text() {
        let r = Repo::unborn();
        trusted_alternates::set_test_data(&r.extra_dir("data"));
        fs::write(r.dir.join("new.txt"), "hello\n").expect("write");
        stalled("--verify", |until| {
            let answer = window_diff(&r.dir, None, false, until).expect("window");
            assert!(
                answer.text.contains("+hello") && answer.paths.iter().any(|f| f.path == b"new.txt")
            );
            answer.text_cut
        });
    }

    #[test]
    fn an_expired_until_starts_no_git() {
        use std::time::{Duration, Instant};
        let r = Repo::new(None);
        fs::write(r.dir.join("a.txt"), "two\n").expect("write");
        let past = Instant::now() - Duration::from_secs(1);
        let before = GIT_STARTS.with(std::cell::Cell::get);
        let (_, _, timed_out) = diff_until(&r.dir, None, false, past).expect("diff");
        let (_, cut) = changed_paths_until(&r.dir, None, past).expect("paths");
        let starts = GIT_STARTS.with(std::cell::Cell::get) - before;
        assert!(timed_out, "expired diff was not marked cut");
        assert!(cut, "expired paths were not marked cut");
        assert_eq!(starts, 0, "expired deadline started {starts} git processes");
    }

    #[test]
    fn a_name_list_cut_by_the_cap_with_time_left_still_shows_new_files() {
        use std::time::{Duration, Instant};
        let r = Repo::new(None);
        fs::write(r.dir.join("a.txt"), "two\n").expect("write");
        fs::write(r.dir.join("new.txt"), "hello\n").expect("write");
        let spare = Instant::now() + Duration::from_secs(120);
        let (files, cut) =
            changed_paths_capped(&r.dir, None, Some(spare), 16).expect("capped paths");
        assert!(cut, "tiny cap did not cut the list");
        assert!(
            files.iter().any(|f| f.path == b"new.txt"),
            "new.txt was dropped when cap cut the diff with time left: {files:?}"
        );
    }

    /// ADR-0173 (t-5974): a held look lists every changed path relative to the folder (an untracked file in a new folder, a rename by
    /// its new name, nothing outside the folder) and counts the commits its upstream lacks; with no upstream that is 0.
    #[test]
    fn a_held_look_lists_the_folders_changed_paths_and_counts_the_commits_ahead() {
        use std::time::{Duration, Instant};
        let r = Repo::new(None);
        let spare = || Instant::now() + Duration::from_secs(120);
        let (look, prefix) = held_look_until(&r.dir, None, spare())
            .expect("look")
            .expect("in time");
        assert_eq!((look, prefix.as_str()), (HeldLook::default(), ""));
        fs::create_dir_all(r.dir.join("sub/new")).expect("mkdir");
        fs::write(r.dir.join("sub/b.txt"), "b\n").expect("write");
        r.git(&["add", "sub/b.txt"]);
        r.commit("b");
        r.git(&["remote", "add", "origin", "https://example.invalid/r.git"]);
        r.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
        r.git(&["config", "branch.main.remote", "origin"]);
        r.git(&["config", "branch.main.merge", "refs/heads/main"]);
        fs::write(r.dir.join("c.txt"), "c\n").expect("write");
        r.git(&["add", "c.txt"]);
        r.commit("c");
        r.git(&["mv", "sub/b.txt", "sub/b2.txt"]);
        fs::write(r.dir.join("sub/new/x.txt"), "x\n").expect("write");
        fs::write(r.dir.join("a.txt"), "changed\n").expect("write");
        let sub = r.dir.join("sub");
        let (look, prefix) = held_look_until(&sub, None, spare())
            .expect("look")
            .expect("in time");
        assert_eq!(prefix, "sub/");
        let mut paths = look.paths.clone();
        paths.sort();
        assert_eq!(paths, ["b2.txt", "new/x.txt"]);
        assert_eq!(look.ahead, 1);
        let (again, _) = held_look_until(&sub, Some(&prefix), spare())
            .expect("look")
            .expect("in time");
        assert_eq!(again, look);
    }

    /// t-5165: the counts stop git at their time bound and answer none, never a count git had not finished. A tracked file grown to
    /// 2 GiB (sparse) keeps `--shortstat` hashing it for seconds; the bound is 300 ms. Control: with time to spare the
    /// counts come.
    #[cfg(any(unix, windows))]
    #[test]
    fn the_counts_stop_git_at_their_time_bound_and_answer_none() {
        use std::time::{Duration, Instant};
        let r = Repo::new(None);
        fs::write(r.dir.join("a.txt"), "two\n").expect("write");
        let spare = Instant::now() + Duration::from_secs(120);
        let st = status_until(&r.dir, spare)
            .expect("status")
            .expect("counted");
        assert_eq!((st.files_changed, st.insertions, st.deletions), (1, 1, 1));

        grow_slow_diff_fixture(&r.dir.join("a.txt"));
        let started = Instant::now();
        let st = status_until(&r.dir, started + Duration::from_millis(300)).expect("status");
        let took = started.elapsed();
        assert!(st.is_none(), "counted {st:?} in {took:?}");
        assert!(took < Duration::from_secs(5), "{took:?}");
    }

    /// #941 (RM-35): a repository with no commit yet is a normal state, not a failure. Its files are all new: what is staged and
    /// what git does not track yet both show as added (secret files by name only), the counts are what `git status` shows, and
    /// there is no commit.
    #[test]
    fn a_repository_with_no_commit_yet_shows_its_files_as_new() {
        let r = Repo::unborn();
        fs::write(r.dir.join("b.txt"), "hello\n").expect("write");
        fs::write(r.dir.join("s.txt"), "staged\nfile\n").expect("write");
        fs::write(r.dir.join(".env"), "KEY=fake\n").expect("write");
        r.git(&["add", "s.txt"]);

        let (d, secret) = diff_with(&r.dir, None, false).expect("diff");
        assert!(
            d.contains("diff --git a/b.txt b/b.txt\nnew file mode 100644\n"),
            "{d}"
        );
        assert!(d.contains("+hello\n"), "{d}");
        assert!(
            d.contains("diff --git a/s.txt b/s.txt\nnew file mode 100644\n"),
            "{d}"
        );
        assert!(d.contains("+staged\n+file\n"), "{d}");
        assert!(!d.contains("KEY=fake"), "{d}");
        let got: Vec<(&str, u32, u32)> = secret
            .iter()
            .map(|c| (c.path.as_str(), c.added, c.removed))
            .collect();
        assert_eq!(got, vec![(".env", 1, 0)]);
        // One path, as `git.diff` with a path asks.
        let one = diff(&r.dir, Some("s.txt")).expect("diff one");
        assert!(one.contains("+staged\n") && !one.contains("b.txt"), "{one}");

        let st = status(&r.dir).expect("status");
        assert_eq!(st.files_changed, 3);
        // Line counts are of tracked changes: the staged file's two lines.
        assert_eq!((st.insertions, st.deletions), (2, 0));
        assert_eq!(st.head_commit, "");
        assert!(log(&r.dir, 5).expect("log").is_empty());
    }

    /// #941: the empty tree is the repository's own; a SHA-256 repository has another id for it.
    #[test]
    fn a_sha256_repository_with_no_commit_yet_shows_its_files_as_new() {
        let r = Repo::unborn();
        fs::remove_dir_all(r.dir.join(".git")).expect("rm .git");
        if git(&r.dir, &["init", "-q", "--object-format=sha256"]).is_err() {
            return; // a git without SHA-256 repositories
        }
        fs::write(r.dir.join("s.txt"), "staged\n").expect("write");
        r.git(&["add", "s.txt"]);
        assert!(diff(&r.dir, None).expect("diff").contains("+staged\n"));
        let st = status(&r.dir).expect("status");
        assert_eq!((st.files_changed, st.insertions), (1, 1));
    }

    /// t-13820: folders Git never answers for, more of them than are asked at a time, hold up neither the others nor the start: all
    /// together take one limit, the others have their answers, and the order stays.
    #[test]
    fn projects_git_does_not_answer_for_are_left_after_one_limit() {
        let paths: Vec<PathBuf> = [
            "hangs", "a", "hangs", "hangs", "hangs", "hangs", "gone", "b", "hangs", "c",
        ]
        .map(PathBuf::from)
        .into();
        let (hold, held) = std::sync::mpsc::channel::<()>();
        let held = std::sync::Arc::new(std::sync::Mutex::new(held));
        let started = std::time::Instant::now();
        let limit = std::time::Duration::from_secs(4);
        let answers = asked_within(&paths, limit, move |p| {
            match p.to_str() {
                // Until the test ends.
                Some("hangs") => {
                    let _ = held.lock().map(|h| h.recv());
                }
                Some("gone") => return Err(GitError::NotARepository(p.into())),
                _ => {}
            }
            Ok(p.to_path_buf())
        });
        let took = started.elapsed();
        drop(hold);
        assert!(took >= limit && took < limit * 2, "{took:?}");
        assert_eq!(answers.len(), paths.len());
        for (p, answer) in paths.iter().zip(answers) {
            match p.to_str() {
                Some("hangs") => assert!(matches!(answer, Err(GitError::TimedOut))),
                Some("gone") => assert!(matches!(answer, Err(GitError::NotARepository(_)))),
                _ => assert_eq!(answer.expect("an answer"), *p),
            }
        }
    }

    #[test]
    fn t18818_worker_creation_failure_never_looks_up_on_the_caller() {
        let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let seen = std::sync::Arc::clone(&calls);
        let answers = asked_within_starting(
            &[PathBuf::from("unresolved")],
            std::time::Duration::from_millis(100),
            move |_| {
                seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                Ok(())
            },
            |_| Err(std::io::Error::other("injected worker creation failure")),
        );
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 0);
        assert!(matches!(answers.as_slice(), [Err(GitError::TimedOut)]));
    }

    #[test]
    fn discovers_checkout_and_project_identity() {
        let r = Repo::new(Some("git@github.com:Owner/Repo.git"));
        let sub = r.dir.join("sub");
        fs::create_dir_all(&sub).expect("mkdir");
        let info = discover_checkout(&sub).expect("discover");
        assert_eq!(info.root, r.dir);
        // Spelled as this system spells it, not only equal as a path: the web compares the text, and on Windows git answers
        // `C:/...` where every other path the node reports is `C:\...`, so one folder showed up twice.
        assert_eq!(info.root.as_os_str(), r.dir.as_os_str());
        assert_eq!(info.project.remote(), Some("github.com/owner/repo"));
        assert_eq!(info.project.root_commit().len(), 40);
    }

    /// A folder whose `.git` links to another repository's `.git` is refused, also when asked from a subfolder: git itself
    /// finds the link from there, so the identity queries must run at the resolved root, where the link is seen.
    #[cfg(unix)]
    #[test]
    fn a_linked_dot_git_is_refused_from_a_subfolder_too() {
        let other = Repo::new(Some("git@github.com:Other/Repo.git"));
        let linked = other.wt("linked");
        fs::create_dir_all(linked.join("sub")).expect("mkdir");
        agora_platform::symlink(&other.dir.join(".git"), &linked.join(".git")).expect("symlink");
        let from_sub = discover_checkout(&linked.join("sub"));
        let from_root = discover_checkout(&linked);
        let _ = fs::remove_dir_all(&linked);
        assert!(from_sub.is_err(), "linked/sub discovered: {from_sub:?}");
        assert!(from_root.is_err(), "linked discovered: {from_root:?}");
    }

    /// From the root, the identity queries asked side by side with the root query are used; from a subfolder they are dropped and asked
    /// again at the root. Both give the root's own identity, its remote included.
    #[test]
    fn the_identity_is_the_roots_from_the_root_and_from_a_subfolder() {
        let r = Repo::new(Some("git@github.com:Acme/Thing.git"));
        fs::create_dir_all(r.dir.join("sub/deeper")).expect("mkdir");
        let from_root = discover_checkout(&r.dir).expect("from the root");
        let from_sub = discover_checkout(&r.dir.join("sub/deeper")).expect("from a subfolder");
        assert!(from_root.project.remote().is_some(), "{from_root:?}");
        assert_eq!(from_root.project, from_sub.project);
        assert_eq!(from_root.root, from_sub.root);
    }

    #[test]
    fn repository_without_a_remote_uses_the_root_commit_only() {
        let r = Repo::new(None);
        let info = discover_checkout(&r.dir).expect("discover");
        assert_eq!(info.project.remote(), None);
    }

    #[test]
    fn separate_worktree_needs_git_even_in_a_checkout() {
        let r = Repo::new(None);
        let missing = Command::new(r.dir.join("no-such-git"));
        assert_eq!(worktree_failure_with(&r.dir, missing), "git_missing");
    }

    #[test]
    fn separate_worktree_needs_a_working_git_launcher() {
        let r = Repo::new(None);
        // A launcher can exist but fail before Git runs. Use Git's own shell on every platform.
        let mut launcher = raw_git();
        launcher
            .current_dir(&r.dir)
            .args(["-c", "alias.fail-probe=!false", "fail-probe"]);
        assert_eq!(worktree_failure_with(&r.dir, launcher), "git_missing");
    }

    #[test]
    fn separate_worktree_needs_a_first_commit() {
        let r = Repo::unborn();
        assert!(discover_checkout(&r.dir).is_err());
        assert_eq!(worktree_failure(&r.dir), "no_commit");
    }

    #[test]
    fn not_a_repository_is_an_error() {
        let dir = std::env::temp_dir().join(format!("agora-not-git-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("mkdir");
        assert!(matches!(
            discover_checkout(&dir),
            Err(GitError::NotARepository(_))
        ));
        assert_eq!(worktree_failure(&dir), "no_checkout");
        let _ = fs::remove_dir_all(dir);
    }

    /// t-5359: git makes a start's new branch before its worktree and keeps it when the worktree cannot be made, so the next start on
    /// that branch was refused ("branch exists"). The start takes back the branch it made, and leaves the folder that was in the way.
    #[test]
    fn a_start_whose_worktree_cannot_be_made_leaves_no_branch_behind() {
        let r = Repo::new(None);
        let busy = r.wt("busy");
        fs::create_dir_all(&busy).expect("mkdir");
        fs::write(busy.join("mine.txt"), "kept\n").expect("write");
        let failed = create_start_worktree(&r.dir, &busy, "agent/one", None);
        assert!(failed.is_err(), "the folder is in the way");
        assert!(!branch_exists(&r.dir, "agent/one").expect("look"));
        assert_eq!(
            fs::read_to_string(busy.join("mine.txt")).expect("read"),
            "kept\n"
        );
        // The same start goes through once the way is clear.
        let start = create_start_worktree(&r.dir, &r.wt("w1"), "agent/one", None).expect("start");
        assert!(branch_exists(&r.dir, "agent/one").expect("look"));
        start.rollback().expect("rollback");
        assert!(!branch_exists(&r.dir, "agent/one").expect("look"));

        // Measured with git 2.53: a link or a file at `.git/worktrees` fails the worktree after the branch is made.
        let _ = fs::remove_dir(r.dir.join(".git/worktrees"));
        fs::write(r.dir.join(".git/worktrees"), "").expect("write");
        let failed = create_start_worktree(&r.dir, &r.wt("w2"), "agent/two", None);
        assert!(failed.is_err());
        assert!(!branch_exists(&r.dir, "agent/two").expect("look"));
    }

    /// t-5359: a branch that was there before the start is the person's, refused and never deleted, even at the start's commit.
    #[test]
    fn a_start_on_an_existing_branch_keeps_it() {
        let r = Repo::new(None);
        r.git(&["branch", "agent/kept"]);
        let failed = create_start_worktree(&r.dir, &r.wt("w1"), "agent/kept", None);
        assert!(
            matches!(failed, Err(GitError::BranchExists(_))),
            "{:?}",
            failed.err()
        );
        assert!(branch_exists(&r.dir, "agent/kept").expect("look"));
    }

    /// t-5315: an agent the node confines to its worktree may still write its checkout's `refs` and `logs/refs` (on Linux its whole Git
    /// folder, config included), and git follows a link there. A branch the node makes appends its reflog line through a link at the
    /// log, in the name the config gives. The node refuses, and the file the link names is unchanged.
    #[test]
    fn a_branch_the_node_makes_writes_nothing_through_a_linked_reflog() {
        let r = Repo::new(None);
        r.git(&["config", "user.name", "INJECTED;echo hi;#"]);
        let outside = r.wt("w2");
        fs::create_dir_all(&outside).expect("mkdir");
        let target = outside.join("target");
        fs::write(&target, "kept\n").expect("write");
        let logs = r.dir.join(".git/logs/refs/heads/agent");
        fs::create_dir_all(&logs).expect("mkdir");
        if let Err(e) = agora_platform::symlink_file(&target, &logs.join("one")) {
            // Windows without Developer Mode or elevation: the folder case below covers this system.
            eprintln!("skipped: no file symlink here ({e})");
            return;
        }
        let made = create_worktree(&r.dir, &r.wt("w1"), "agent/one", None);
        assert_eq!(fs::read_to_string(&target).expect("read"), "kept\n");
        assert!(matches!(made, Err(GitError::LinksMoved(_))), "{made:?}");
    }

    /// t-4618 r4: a new branch's log hard-linked to a file elsewhere (its second name) would have git append its line to that file.
    /// The node refuses, and the file is unchanged. A hard link needs no privilege, so this runs on every system.
    #[test]
    fn a_branch_the_node_makes_writes_nothing_through_a_hard_linked_reflog() {
        let r = Repo::new(None);
        let outside = r.wt("w2");
        fs::create_dir_all(&outside).expect("mkdir");
        let target = outside.join("target");
        fs::write(&target, "kept\n").expect("write");
        let logs = r.dir.join(".git/logs/refs/heads/agent");
        fs::create_dir_all(&logs).expect("mkdir");
        fs::hard_link(&target, logs.join("one")).expect("hard link");
        let made = create_worktree(&r.dir, &r.wt("w1"), "agent/one", None);
        assert_eq!(fs::read_to_string(&target).expect("read"), "kept\n");
        assert!(matches!(made, Err(GitError::LinksMoved(_))), "{made:?}");
    }

    /// t-5315: a link at a folder on the way to a new branch's log or ref (a junction on Windows, which needs no privilege) would have
    /// git create the log or the ref in the folder it names. Nothing new appears there. A link in `refs` the pin refuses already
    /// ([`links_free`]); one in `logs` it does not.
    #[test]
    fn a_branch_the_node_makes_writes_nothing_through_a_linked_folder() {
        for linked in ["logs", "logs/refs", "logs/refs/heads", "refs/heads"] {
            let r = Repo::new(None);
            let outside = r.wt("w2");
            let real = r.dir.join(".git").join(linked);
            // The folder's content moves to where the link leads, so the repository still reads as it was.
            fs::rename(&real, &outside).expect("move");
            if agora_platform::link_dir(&outside, &real).is_err() {
                return;
            }
            let before = names(&outside);
            let made = create_worktree(&r.dir, &r.wt("w1"), "agent/one", None);
            assert_eq!(names(&outside), before, "{linked}");
            assert!(made.is_err(), "{linked}");
        }
    }

    /// t-5315: a failed start deletes the branch it made, and git rewrites `packed-refs` to do it, at the file a link there names. The
    /// pin refuses that link ([`links_free`]); this keeps it so.
    #[test]
    fn a_failed_starts_branch_is_deleted_through_no_linked_packed_refs() {
        let r = Repo::new(None);
        let start = create_start_worktree(&r.dir, &r.wt("w1"), "agent/one", None).expect("start");
        r.git(&["pack-refs", "--all"]);
        let outside = r.wt("w2");
        fs::create_dir_all(&outside).expect("mkdir");
        let target = outside.join("target");
        let packed = r.dir.join(".git/packed-refs");
        fs::rename(&packed, &target).expect("move");
        let kept = fs::read(&target).expect("read");
        if let Err(e) = agora_platform::symlink_file(&target, &packed) {
            eprintln!("skipped: no file symlink here ({e})");
            return;
        }
        let rolled = start.rollback();
        assert_eq!(fs::read(&target).expect("read"), kept);
        assert!(rolled.is_err());
    }

    /// t-5315 (review F1): a link put on the way to a start's branch log while git makes it is seen once git has run, and the start is
    /// taken back rather than left behind: the worktree goes, and the branch whose log would be deleted through the link stays.
    #[test]
    fn a_start_whose_log_was_linked_while_git_ran_is_taken_back() {
        let r = Repo::new(None);
        let common = pinned_common(&r.dir).expect("pin");
        let start = create_start_worktree(&r.dir, &r.wt("w1"), "agent/one", None).expect("start");
        // What an agent does while `git worktree add` runs: the log's folder swapped for a link to a folder of the person's.
        let outside = r.wt("w2");
        let real = r.dir.join(".git/logs/refs/heads/agent");
        fs::rename(&real, &outside).expect("move");
        if agora_platform::link_dir(&outside, &real).is_err() {
            return;
        }
        let before = names(&outside);
        let taken = start.unlinked_after(&common);
        assert!(
            matches!(taken, Err(GitError::LinksMoved(_))),
            "{:?}",
            taken.err()
        );
        assert!(!r.wt("w1").exists());
        assert_eq!(names(&outside), before);
    }

    /// t-5315: a failed start's branch log is deleted with it; through a link at a folder on its way git would delete a file of the
    /// same name in the folder the link names.
    #[test]
    fn a_failed_starts_branch_log_is_deleted_through_no_linked_folder() {
        let r = Repo::new(None);
        let start = create_start_worktree(&r.dir, &r.wt("w1"), "agent/one", None).expect("start");
        let outside = r.wt("w2");
        let real = r.dir.join(".git/logs/refs/heads");
        fs::rename(&real, &outside).expect("move");
        if agora_platform::link_dir(&outside, &real).is_err() {
            return;
        }
        let before = names(&outside.join("agent"));
        let rolled = start.rollback();
        assert_eq!(names(&outside.join("agent")), before);
        assert!(matches!(rolled, Err(GitError::LinksMoved(_))), "{rolled:?}");
    }

    /// t-5315: what git writes in a new branch's reflog names the node, never the config's `user.name`, which an agent may write: a
    /// line that reaches a file through a link set up after the node's look carries no text of the agent's.
    #[test]
    fn a_branchs_reflog_names_the_node_not_the_config() {
        let r = Repo::new(None);
        r.git(&["config", "user.name", "INJECTED;echo hi;#"]);
        r.git(&["config", "user.email", "agent@example.com"]);
        create_worktree(&r.dir, &r.wt("w1"), "agent/one", None).expect("create");
        let log = fs::read_to_string(r.dir.join(".git/logs/refs/heads/agent/one")).expect("log");
        assert!(!log.contains("INJECTED"), "{log}");
        assert!(!log.contains("agent@example.com"), "{log}");
    }

    fn names(dir: &Path) -> Vec<std::ffi::OsString> {
        let mut names: Vec<_> = fs::read_dir(dir)
            .expect("list")
            .map(|e| e.expect("entry").file_name())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn creates_a_worktree_on_a_new_branch_and_rejects_an_existing_one() {
        let r = Repo::new(None);
        create_worktree(&r.dir, &r.wt("w1"), "agent/one", None).expect("create");
        assert_eq!(
            current_branch(&r.wt("w1"), workspace_deadline())
                .expect("branch")
                .as_deref(),
            Some("agent/one")
        );
        let again = create_worktree(&r.dir, &r.wt("w2"), "agent/one", None);
        assert_eq!(again, Err(GitError::BranchExists("agent/one".into())));
        assert_eq!(
            again.err().map(|e| e.to_protocol().code),
            Some(ErrorCode::WorktreeExists)
        );
    }

    #[test]
    fn rejects_invalid_branch_names_and_option_like_bases() {
        let r = Repo::new(None);
        // Each is a name git refuses: it must come back as InvalidBranch (protocol.invalid_message, field=branch),
        // never as the Internal error a failed git command maps to.
        for b in [
            "",
            "-x",
            "a..b",
            "a b",
            "agent/.hidden",
            "a.lock/b",
            "a/b.lock",
            "a/",
            "a.",
            "a@{1}",
            "a:b",
            "HEAD",
        ] {
            let got = create_worktree(&r.dir, &r.wt("w1"), b, None);
            assert!(matches!(got, Err(GitError::InvalidBranch(_))), "{b:?}");
            let err = got.err().map(|e| e.to_protocol());
            assert_eq!(
                err.as_ref().map(|e| &e.code),
                Some(&ErrorCode::ProtocolInvalidMessage),
                "{b:?}"
            );
            assert_eq!(
                err.as_ref().and_then(|e| e.params.get("field")),
                Some(&agora_protocol::ParamValue::Str("branch".into())),
                "{b:?}"
            );
            assert!(!r.wt("w1").exists(), "{b:?}");
        }
        assert!(matches!(
            create_worktree(&r.dir, &r.wt("w1"), "ok", Some("--force")),
            Err(GitError::InvalidBranch(_))
        ));
    }

    #[test]
    fn removing_a_clean_worktree_with_no_extra_commits_works_and_keeps_the_branch() {
        let r = Repo::new(None);
        create_worktree(&r.dir, &r.wt("w1"), "agent/one", None).expect("create");
        remove_worktree(&r.dir, &r.wt("w1"), false).expect("remove");
        assert!(!r.wt("w1").exists());
        assert!(
            branch_exists(&r.dir, "agent/one").expect("exists"),
            "work is never deleted with the worktree"
        );
    }

    /// Follow-ups, t-598: a confined agent's private temp folder (where the system keeps one per agent: macOS, Windows) goes with its
    /// worktree; one left when the removal is refused stays. Elsewhere there is none to remove.
    #[test]
    fn removing_a_worktree_removes_its_agents_private_temp_folder() {
        let r = Repo::new(None);
        create_worktree(&r.dir, &r.wt("tmpgo"), "agent/tmpgo", None).expect("create");
        let temp = crate::sandbox::agent_temp(&r.wt("tmpgo")).expect("a temp folder");
        fs::create_dir_all(temp.join("sub")).expect("temp");
        fs::write(temp.join("sub").join("f"), "x").expect("write");
        // Refused (a change in the worktree): the temp folder stays with it.
        fs::write(r.wt("tmpgo").join("new.txt"), "x").expect("write");
        assert!(remove_worktree(&r.dir, &r.wt("tmpgo"), false).is_err());
        assert!(temp.exists());
        remove_worktree(&r.dir, &r.wt("tmpgo"), true).expect("forced");
        assert_eq!(temp.exists(), !agora_platform::PRIVATE_TEMP);
        let _ = fs::remove_dir_all(&temp);
    }

    /// A link at the temp folder's place (the folder swapped for one) is removed, never followed: what it points at stays.
    #[cfg(windows)]
    #[test]
    fn removing_a_worktree_never_follows_a_link_at_its_temp_folders_place() {
        let r = Repo::new(None);
        create_worktree(&r.dir, &r.wt("tmplink"), "agent/tmplink", None).expect("create");
        let temp = crate::sandbox::agent_temp(&r.wt("tmplink")).expect("a temp folder");
        let target = r.dir.with_extension("target");
        fs::create_dir_all(&target).expect("target");
        fs::write(target.join("keep.txt"), "x").expect("write");
        let _ = fs::remove_dir_all(&temp);
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(&temp)
            .arg(&target)
            .output()
            .expect("mklink");
        assert!(made.status.success(), "{made:?}");
        remove_worktree(&r.dir, &r.wt("tmplink"), true).expect("remove");
        assert!(fs::symlink_metadata(&temp).is_err(), "the link stayed");
        assert!(target.join("keep.txt").exists(), "the link was followed");
        let _ = fs::remove_dir_all(&target);
    }

    #[test]
    fn dirty_worktree_is_refused_unless_forced() {
        let r = Repo::new(None);
        create_worktree(&r.dir, &r.wt("w1"), "agent/one", None).expect("create");
        fs::write(r.wt("w1").join("new.txt"), "x").expect("write");
        let err = remove_worktree(&r.dir, &r.wt("w1"), false);
        assert_eq!(err, Err(GitError::Dirty(r.wt("w1"))));
        assert_eq!(
            err.err().map(|e| e.to_protocol().code),
            Some(ErrorCode::WorktreeDirty)
        );
        assert!(r.wt("w1").exists());
        remove_worktree(&r.dir, &r.wt("w1"), true).expect("forced");
        assert!(!r.wt("w1").exists());
    }

    #[test]
    fn unmerged_commits_block_removal_until_merged_or_forced() {
        let r = Repo::new(None);
        create_worktree(&r.dir, &r.wt("w1"), "agent/one", None).expect("create");
        let w = r.wt("w1");
        fs::write(w.join("work.txt"), "work").expect("write");
        git(&w, &["add", "-A"]).expect("add");
        git(
            &w,
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@example.com",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "-q",
                "-m",
                "work",
            ],
        )
        .expect("commit");
        assert_eq!(
            remove_worktree(&r.dir, &w, false),
            Err(GitError::Unmerged("agent/one".into()))
        );
        // Merge it into main: now the commits exist on another branch.
        r.git(&["merge", "-q", "--ff-only", "agent/one"]);
        remove_worktree(&r.dir, &w, false).expect("removable after merge");
    }

    // Compare with the command that a clean status skips, including when a Git setting hides an edit.
    fn check_shortstat(r: &Repo) -> GitStatus {
        let st = status(&r.dir).expect("status");
        let counted = r.git(&[
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            SUBMODULE_COMMITS_ONLY,
            "--shortstat",
            "HEAD",
            "--",
            ".",
        ]);
        if st.files_changed == 0 {
            assert!(counted.trim().is_empty(), "{counted}");
        }
        assert_eq!((st.insertions, st.deletions), parse_shortstat(&counted));
        st
    }

    #[test]
    fn clean_status_needs_no_second_count_even_with_index_and_line_ending_rules() {
        let r = Repo::new(None);
        assert_eq!(check_shortstat(&r).files_changed, 0);
        r.git(&["update-index", "--assume-unchanged", "a.txt"]);
        fs::write(r.dir.join("a.txt"), "hidden change\n").expect("write");
        assert_eq!(check_shortstat(&r).files_changed, 0);
        r.git(&["update-index", "--no-assume-unchanged", "a.txt"]);
        assert_eq!(check_shortstat(&r).files_changed, 1);
        fs::write(r.dir.join("a.txt"), "one\n").expect("restore");
        fs::write(r.dir.join(".gitattributes"), "*.txt text eol=lf\n").expect("attributes");
        r.commit("normalize text");
        fs::write(r.dir.join("a.txt"), "one\r\n").expect("CRLF only");
        check_shortstat(&r);
        fs::write(r.dir.join("a.txt"), "one\n").expect("LF");
        r.git(&["update-index", "--chmod=+x", "a.txt"]);
        // Only the index has the mode: the disk is as HEAD where git reads modes from it, so nothing is listed there (F518751).
        let listed = changed_paths(&r.dir, None).expect("paths").0.len();
        assert_eq!(check_shortstat(&r).files_changed as usize, listed);
        r.git(&["update-index", "--chmod=-x", "a.txt"]);
        fs::write(r.dir.join("new.txt"), "new\n").expect("untracked");
        assert_eq!(check_shortstat(&r).files_changed, 1);
        r.git(&["add", "--intent-to-add", "new.txt"]);
        assert_eq!(check_shortstat(&r).files_changed, 1);
        r.git(&["add", "new.txt"]);
        assert_eq!(check_shortstat(&r).insertions, 1);
        r.git(&["commit", "-q", "-m", "add file"]);
        assert_eq!(check_shortstat(&r).files_changed, 0);
        r.git(&["mv", "new.txt", "moved.txt"]);
        check_shortstat(&r);
        r.commit("move");
        fs::remove_file(r.dir.join("moved.txt")).expect("remove");
        assert_eq!(check_shortstat(&r).deletions, 1);
    }

    // t-14204: diff can refresh a timestamp-only change even with GIT_OPTIONAL_LOCKS=0.
    // Turning off diff.autoRefreshIndex alone would put both untouched files in the raw list.
    #[test]
    fn a_look_leaves_the_checkout_index_alone() {
        use std::collections::BTreeMap;
        use std::time::{Duration, SystemTime};
        type Tree = BTreeMap<PathBuf, (SystemTime, Vec<u8>)>;
        fn record(path: &Path, tree: &mut Tree) {
            let meta = fs::symlink_metadata(path).expect("index fixture");
            let bytes = if meta.is_file() {
                fs::read(path).expect("index fixture")
            } else {
                Vec::new()
            };
            tree.insert(
                path.to_owned(),
                (meta.modified().expect("index fixture"), bytes),
            );
            if meta.is_dir() {
                for entry in fs::read_dir(path).expect("index fixture") {
                    record(&entry.expect("index fixture").path(), tree);
                }
            }
        }
        let r = Repo::new(None);
        let data = r.extra_dir("look");
        trusted_alternates::set_test_data(&data);
        r.git(&["config", "diff.autoRefreshIndex", "true"]);
        for name in ["b", "c"] {
            fs::write(r.dir.join(name), "same\n").expect("index fixture");
        }
        fs::write(r.dir.join("bin"), [0, 1, 2]).expect("index fixture");
        r.commit("four files");
        for name in ["b", "c", "bin"] {
            fs::OpenOptions::new()
                .write(true)
                .open(r.dir.join(name))
                .expect("index fixture")
                .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000))
                .expect("index fixture");
        }
        fs::write(r.dir.join("a.txt"), "one\ntwo\n").expect("index fixture");
        let snapshot = || {
            let mut tree = Tree::new();
            record(&r.dir.join(".git"), &mut tree);
            tree
        };
        let before = snapshot();
        let s = status(&r.dir).expect("index fixture");
        assert_eq!((s.files_changed, s.insertions, s.deletions), (1, 1, 0));
        let (paths, cut) = changed_paths(&r.dir, None).expect("index fixture");
        assert!(!cut);
        assert_eq!(paths.len(), 1);
        assert_eq!(paths[0].path, b"a.txt");
        assert!(diff(&r.dir, None).expect("index fixture").contains("+two"));
        let after = snapshot();
        let changed: std::collections::BTreeSet<_> = before
            .keys()
            .chain(after.keys())
            .filter(|path| before.get(*path) != after.get(*path))
            .collect();
        assert!(changed.is_empty(), "changed paths: {changed:?}");
    }

    #[test]
    fn a_look_uses_the_linked_checkout_index_and_keeps_real_changes() {
        let r = Repo::new(None);
        let data = r.extra_dir("linked-index");
        trusted_alternates::set_test_data(&data);
        let other = r.wt("linked");
        create_worktree(&r.dir, &other, "linked", None).expect("index fixture");
        fs::write(other.join("new.txt"), b"new\n").expect("index fixture");
        git(&other, &["add", "--", "new.txt"]).expect("index fixture");
        let admin = match pin(&other) {
            Pin::Dirs(admin, ..) => admin,
            _ => panic!("missing linked checkout"),
        };
        let index = admin.join("index");
        let before = fs::read(&index).expect("index fixture");
        assert!(diff(&other, None).expect("index fixture").contains("+new"));
        assert!(diff(&r.dir, None).expect("index fixture").is_empty());
        assert_eq!(fs::read(&index).expect("index fixture"), before);
        assert!(!admin.join("index.lock").exists());
    }

    #[test]
    fn a_look_notices_a_replaced_index_with_the_same_length_and_time() {
        let r = Repo::new(None);
        let data = r.extra_dir("same-tick");
        trusted_alternates::set_test_data(&data);
        let file = r.dir.join("a.txt");
        let idx = r.dir.join(".git/index");
        let stamp = || {
            let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_500_000_000);
            fs::File::options()
                .write(true)
                .open(&idx)
                .expect("index fixture")
                .set_modified(time)
                .expect("index fixture");
            fs::metadata(&idx).expect("index fixture").len()
        };
        r.git(&["update-index", "--assume-unchanged", "a.txt"]);
        let size = stamp();
        fs::write(&file, b"two\n").expect("index fixture");
        assert!(diff(&r.dir, None).expect("index fixture").is_empty());
        r.git(&["update-index", "--no-assume-unchanged", "a.txt"]);
        assert_eq!(stamp(), size);
        assert!(diff(&r.dir, None).expect("index fixture").contains("+two"));
        r.git(&["add", "--", "a.txt"]);
        fs::write(&file, b"six\n").expect("index fixture");
        assert!(diff(&r.dir, None).expect("index fixture").contains("+six"));
        r.commit("six");
        assert!(diff(&r.dir, None).expect("index fixture").is_empty());
    }

    #[test]
    fn a_look_cannot_fall_back_to_the_real_index_on_a_copy_error() {
        let r = Repo::new(None);
        let file = r.dir.join("a.txt");
        trusted_alternates::set_test_data(&file);
        fs::write(&file, "edited").expect("index fixture");
        assert!(changed_paths(&r.dir, None).is_err());
        assert_eq!(
            diff(&r.dir, None)
                .expect_err("no snapshot")
                .to_protocol()
                .code,
            ErrorCode::Internal
        );
    }

    #[test]
    fn a_look_that_does_not_finish_discards_its_lock_and_copy() {
        let r = Repo::new(None);
        let data = r.extra_dir("aborted");
        trusted_alternates::set_test_data(&data);
        let private = {
            let mut command = hardened(&r.dir);
            let _guard = diff_index::begin(&mut command, &["diff"], None)
                .expect("index fixture")
                .expect("index fixture");
            let private = command
                .command
                .get_envs()
                .find_map(|(name, v)| (name == "GIT_INDEX_FILE").then_some(v).flatten())
                .map(PathBuf::from)
                .expect("index fixture");
            assert!(private.starts_with(&data));
            assert!(private.is_file());
            fs::write(private.with_extension("lock"), b"").expect("index fixture");
            let mut second = hardened(&r.dir);
            let _other = diff_index::begin(&mut second, &["diff"], None).expect("parallel copy");
            let second_file = second
                .command
                .get_envs()
                .find_map(|(name, v)| (name == "GIT_INDEX_FILE").then_some(v).flatten())
                .expect("second index");
            assert_ne!(Path::new(second_file), private);
            private
        };
        assert!(!private.exists() && !private.with_extension("lock").exists());
        assert!(diff(&r.dir, None).expect("index fixture").is_empty());
        assert!(!r.dir.join(".git/index.lock").exists());
    }

    #[test]
    fn a_look_retries_an_index_replaced_during_the_copy() {
        let r = Repo::new(None);
        let data = r.extra_dir("reread");
        trusted_alternates::set_test_data(&data);
        let dir = r.dir.clone();
        fs::write(dir.join("new.txt"), "added\n").expect("new file");
        diff_index::BEFORE_CHECK.with(|hook| {
            hook.set(Some(Box::new(move || {
                git(&dir, &["add", "--", "new.txt"]).expect("add during copy");
            })))
        });
        assert!(diff(&r.dir, None).expect("retry").contains("+added"));
    }

    #[test]
    fn a_look_does_not_create_a_new_split_base() {
        let r = Repo::new(None);
        let data = r.extra_dir("whole-index");
        trusted_alternates::set_test_data(&data);
        r.git(&["config", "core.splitIndex", "true"]);
        fs::File::options()
            .write(true)
            .open(r.dir.join("a.txt"))
            .expect("file")
            .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000))
            .expect("touch");
        assert!(diff(&r.dir, None).expect("look").is_empty());
        assert!(!fs::read_dir(r.dir.join(".git"))
            .expect("admin")
            .filter_map(Result::ok)
            .any(|e| e.file_name().to_string_lossy().starts_with("sharedindex.")));
    }

    #[test]
    fn a_look_at_a_split_index_only_keeps_the_shared_file_alive() {
        let r = Repo::new(None);
        let data = r.extra_dir("split-data");
        trusted_alternates::set_test_data(&data);
        r.git(&["update-index", "--split-index"]);
        let admin = r.dir.join(".git");
        let index = admin.join("index");
        let bytes = fs::read(&index).expect("split index");
        let shared = fs::read_dir(&admin)
            .expect("admin folder")
            .filter_map(Result::ok)
            .find(|e| e.file_name().to_string_lossy().starts_with("sharedindex."))
            .expect("shared index")
            .path();
        let base = fs::read(&shared).expect("shared bytes");
        fs::write(r.dir.join("a.txt"), "edited\n").expect("edit");
        assert!(diff(&r.dir, None).expect("split").contains("+edited"));
        assert_eq!(fs::read(&index).expect("split again"), bytes);
        assert_eq!(fs::read(&shared).expect("shared again"), base);
        assert!(!admin.join("index.lock").exists());
    }

    // Run by hand: the time between Git creating its lock and publishing the refresh varies by filesystem.
    #[test]
    #[ignore = "observes an actual Git refresh and interrupts that child"]
    fn a_look_killed_while_git_holds_its_private_lock() {
        let r = Repo::new(None);
        let data = r.extra_dir("kill-data");
        trusted_alternates::set_test_data(&data);
        for n in 0..500 {
            fs::write(r.dir.join(n.to_string()), b"same\n").expect("write fixture");
        }
        r.commit("files");
        for n in 0..500 {
            fs::File::options()
                .write(true)
                .open(r.dir.join(n.to_string()))
                .expect("touch")
                .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000))
                .expect("mtime");
        }
        let index = r.dir.join(".git/index");
        let before = fs::read(&index).expect("before");
        let args = [
            "diff",
            "--raw",
            "--numstat",
            "-z",
            "-M",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            SUBMODULE_COMMITS_ONLY,
            "--relative",
            "HEAD",
            "--",
            ".",
        ];
        let mut command = hardened(&r.dir);
        let look = diff_index::begin(&mut command, &args, None).expect("index");
        let copy = command
            .command
            .get_envs()
            .find_map(|(name, v)| (name == "GIT_INDEX_FILE").then_some(v).flatten())
            .map(PathBuf::from)
            .expect("private index");
        assert!(copy.starts_with(&data));
        let lock = copy.with_extension("lock");
        command.args(args).verify().expect("pin");
        let (mut child, tree) =
            agora_platform::spawn_bounded_child(&mut command.command).expect("git");
        let end = std::time::Instant::now() + std::time::Duration::from_secs(45);
        while !lock.exists()
            && std::time::Instant::now() < end
            && child.try_wait().expect("wait").is_none()
        {
            std::thread::yield_now();
        }
        let observed = lock.exists();
        agora_platform::kill_tree(&mut child, &tree);
        let result = child.wait().expect("collect child");
        assert!(observed && !result.success(), "missed the lock window");
        drop(look);
        assert!(!lock.exists() && !copy.exists());
        assert_eq!(fs::read(&index).expect("unchanged"), before);
        assert!(!index.with_extension("lock").exists());
        assert!(diff(&r.dir, None).expect("next look").is_empty());
    }

    #[test]
    fn status_and_diff_report_changes() {
        let r = Repo::new(None);
        let clean = status(&r.dir).expect("status");
        assert_eq!(
            (clean.files_changed, clean.insertions, clean.deletions),
            (0, 0, 0)
        );
        assert_eq!(clean.head_commit, r.git(&["rev-parse", "HEAD"]).trim());
        fs::write(r.dir.join("a.txt"), "one\ntwo\nthree\n").expect("write");
        fs::write(r.dir.join("untracked.txt"), "u").expect("write");
        let s = status(&r.dir).expect("status");
        assert_eq!((s.files_changed, s.insertions, s.deletions), (2, 2, 0));
        let d = diff(&r.dir, None).expect("diff");
        assert!(d.contains("+two") && d.contains("+three"));
        assert!(diff(&r.dir, Some("nothing-here.txt"))
            .expect("diff")
            .is_empty());
    }

    // F518750 (t-13509): these are a person's own settings of git (`diff.mnemonicPrefix` is a common one), or the repository's. A window
    // reads the names from the diff's text, and showed each file twice: once as `w/a.txt`, once as "not read".
    #[test]
    fn a_diff_names_files_the_same_way_whatever_git_is_set_to() {
        let r = Repo::new(None);
        fs::write(r.dir.join("moved.txt"), "1\n2\n3\n4\n5\n").expect("write");
        fs::write(r.dir.join("kept.txt"), "k1\nk2\nk3\nk4\nk5\n").expect("write");
        r.commit("files");
        fs::write(r.dir.join("a.txt"), "changed\n").expect("write");
        r.git(&["mv", "moved.txt", "there.txt"]);
        fs::write(r.dir.join("copy.txt"), "k1\nk2\nk3\nk4\nk5\n").expect("write");
        fs::write(r.dir.join("kept.txt"), "k1\nk2\nk3\nk4\nk5\nk6\n").expect("write");
        r.git(&["add", "copy.txt"]);
        let want = diff(&r.dir, None).expect("diff");
        assert!(want.contains("diff --git a/a.txt b/a.txt\n"), "{want}");
        assert!(want.contains("rename to there.txt\n"), "{want}");
        let count = status(&r.dir).expect("status").files_changed;
        for (key, value) in [
            ("diff.mnemonicPrefix", "true"),
            ("diff.noprefix", "true"),
            ("diff.renames", "false"),
            ("diff.renames", "copies"),
            ("diff.srcPrefix", "old/"),
            ("status.renames", "false"),
        ] {
            r.git(&["config", key, value]);
            assert_eq!(diff(&r.dir, None).expect("diff"), want, "{key}={value}");
            assert_eq!(
                status(&r.dir).expect("status").files_changed,
                count,
                "{key}={value}"
            );
            r.git(&["config", "--unset", key]);
        }
    }

    // F518751 (t-13509): `git status` compares twice (HEAD with the index, the index with the disk) and lists what each finds, so a
    // `mv` of which only the new name was added counted as two files beside a list of one, and a file added and removed again as one.
    #[test]
    fn the_count_of_changed_files_is_the_length_of_their_list() {
        let r = Repo::new(None);
        fs::write(r.dir.join("old.txt"), "1\n2\n3\n4\n5\n").expect("write");
        r.commit("files");
        let same = |what: &str| {
            let counted = status(&r.dir).expect("status").files_changed;
            let (listed, cut) = changed_paths(&r.dir, None).expect("paths");
            assert!(!cut);
            assert_eq!(counted as usize, listed.len(), "{what}: {listed:?}");
            counted
        };
        fs::rename(r.dir.join("old.txt"), r.dir.join("new.txt")).expect("mv");
        assert_eq!(same("moved, not added"), 2);
        r.git(&["add", "new.txt"]);
        assert_eq!(same("moved, the new name added"), 1);
        fs::write(r.dir.join("short.txt"), "x\n").expect("write");
        r.git(&["add", "short.txt"]);
        fs::remove_file(r.dir.join("short.txt")).expect("rm");
        assert_eq!(same("added and removed again"), 1);
        fs::write(r.dir.join("other.txt"), "x\n").expect("write");
        fs::write(r.dir.join("a.txt"), "changed\n").expect("write");
        assert_eq!(same("a new and a changed file"), 3);
    }

    #[test]
    fn a_conflict_counts_each_file_once() {
        let r = Repo::new(None);
        r.git(&["checkout", "-q", "-b", "other"]);
        fs::write(r.dir.join("a.txt"), "theirs\n").expect("write");
        r.commit("theirs");
        r.git(&["checkout", "-q", "-"]);
        fs::write(r.dir.join("a.txt"), "ours\n").expect("write");
        r.commit("ours");
        let merged = raw_git()
            .arg("-C")
            .arg(&r.dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(["merge", "other"])
            .output();
        assert!(!merged.expect("git").status.success(), "a conflict");
        let text = fs::read_to_string(r.dir.join("a.txt")).expect("read");
        assert!(text.contains("<<<<<<< "), "a conflict: {text}");
        assert_eq!(status(&r.dir).expect("status").files_changed, 1);
        assert_eq!(changed_paths(&r.dir, None).expect("paths").0.len(), 1);
    }

    // F518752 (t-13509): the window offers to read one file on its own; a new file over the 64 KiB of the whole diff stayed unread then too.
    #[test]
    fn a_large_new_file_is_read_when_it_is_asked_for_alone() {
        let r = Repo::new(None);
        let text = "a line of the new file\n".repeat(8_000);
        assert!(text.len() as u64 > MAX_UNTRACKED_BYTES);
        fs::write(r.dir.join("large.txt"), &text).expect("write");
        assert_eq!(diff(&r.dir, None).expect("diff"), "");
        let alone = diff(&r.dir, Some("large.txt")).expect("diff");
        assert!(alone.contains("@@ -0,0 +1,8000 @@\n"));
        assert_eq!(
            alone
                .lines()
                .filter(|l| *l == "+a line of the new file")
                .count(),
            8_000
        );
        fs::write(r.dir.join("huge.txt"), "0123456\n".repeat(80_000)).expect("write");
        assert_eq!(diff(&r.dir, Some("huge.txt")).expect("diff"), "");
    }

    #[test]
    fn a_workspace_inside_a_checkout_diffs_only_its_own_folder() {
        let r = Repo::new(None);
        fs::create_dir_all(r.dir.join("web")).expect("dir");
        fs::write(r.dir.join("web/w.txt"), "web\n").expect("write");
        r.commit("web");
        fs::write(r.dir.join("a.txt"), "one\nOUTSIDE\n").expect("write");
        fs::write(r.dir.join("web/w.txt"), "web\nINSIDE\n").expect("write");
        let d = diff(&r.dir.join("web"), None).expect("diff");
        assert!(d.contains("+INSIDE") && !d.contains("OUTSIDE"), "{d}");
        // At the checkout's root everything still shows.
        assert!(diff(&r.dir, None).expect("diff").contains("+OUTSIDE"));
    }

    /// The files one diff names: the new name of each `diff --git` entry (`rename to` for a rename, the second half of `a/P b/P`
    /// otherwise, split in the middle so a folder named `x b` is not cut at its own " b/", as the web's `parseDiff` does), and
    /// whether it was deleted.
    fn diff_paths(d: &str) -> Vec<(String, bool)> {
        let mut out: Vec<(String, bool)> = Vec::new();
        for line in d.lines() {
            if let Some(rest) = line.strip_prefix("diff --git ") {
                let half = (rest.len() - 5) / 2;
                let name = if rest.get(2 + half..5 + half) == Some(" b/") {
                    &rest[5 + half..]
                } else {
                    // Two different names: a rename, whose `rename to` follows.
                    &rest[rest.rfind(" b/").expect("b/") + 3..]
                };
                out.push((name.to_string(), false));
            } else if let Some(to) = line.strip_prefix("rename to ") {
                out.last_mut().expect("entry").0 = to.to_string();
            } else if line.starts_with("deleted file mode") {
                out.last_mut().expect("entry").1 = true;
            }
        }
        out
    }

    /// A repository whose `web/` folder is the workspace, with changes inside it, outside it and across its edge.
    fn folder_workspace() -> Repo {
        let r = Repo::new(None);
        for (name, body) in [
            ("web/w.txt", &b"web\n"[..]),
            ("web/old.txt", b"old one\nstays\n"),
            ("web/m.txt", b"move me\n"),
            ("web/img.bin", b"\0\x01\x02"),
            ("web/x b/f.txt", b"f\n"),
            ("in.txt", b"in\n"),
        ] {
            fs::create_dir_all(r.dir.join(name).parent().expect("parent")).expect("dir");
            fs::write(r.dir.join(name), body).expect("write");
        }
        r.commit("layout");
        fs::write(r.dir.join("a.txt"), "one\nOUTSIDE\n").expect("write");
        fs::write(r.dir.join("web/w.txt"), "web\nINSIDE\n").expect("write");
        fs::write(r.dir.join("web/new.txt"), "new\n").expect("write");
        fs::write(r.dir.join("web/new.bin"), b"\0\x05").expect("write");
        fs::write(r.dir.join("web/img.bin"), b"\0\x09\x09").expect("write");
        fs::write(r.dir.join("web/x b/f.txt"), "f\ng\n").expect("write");
        fs::create_dir_all(r.dir.join("web/in b")).expect("dir");
        r.git(&["mv", "web/old.txt", "web/renamed.txt"]);
        r.git(&["mv", "in.txt", "web/in b/in.txt"]);
        r.git(&["mv", "web/m.txt", "moved.txt"]);
        r
    }

    #[test]
    fn a_folder_workspace_names_every_file_from_the_folder() {
        let r = folder_workspace();
        let web = r.dir.join("web");
        let d = diff(&web, None).expect("diff");
        let mut paths = diff_paths(&d);
        paths.sort();
        let want = |p: &str, deleted| (p.to_string(), deleted);
        assert_eq!(
            paths,
            vec![
                want("img.bin", false),
                want("in b/in.txt", false), // renamed in across the edge: a new file here
                want("m.txt", true),        // renamed out across the edge: gone from here
                want("new.bin", false),
                want("new.txt", false),
                want("renamed.txt", false), // a rename inside the folder
                want("w.txt", false),
                want("x b/f.txt", false),
            ],
            "{d}"
        );
        assert!(d.contains("rename from old.txt\n"), "{d}");
        assert!(
            d.contains("Binary files a/img.bin and b/img.bin differ"),
            "{d}"
        );
        assert!(
            !d.contains("web/") && !d.contains("OUTSIDE") && !d.contains("moved.txt"),
            "{d}"
        );
        // Each name works as the path of `git.diff` and `files.read` (a deleted file has nothing left to read).
        let files = crate::files::Files::open(&web, 1 << 20).expect("files");
        for (p, deleted) in &paths {
            let one = diff(&web, Some(p)).expect("diff of one file");
            assert_eq!(diff_paths(&one).len(), 1, "{p}: {one}");
            assert!(one.contains(&format!(" b/{p}")), "{p}: {one}");
            assert_eq!(files.read(p).is_ok(), !deleted, "{p}");
        }
    }

    #[test]
    fn a_root_workspace_diff_is_what_git_prints() {
        let r = folder_workspace();
        // Without `--relative`, as before: at a checkout's root the flag changes nothing.
        let mut want = git(
            &r.dir,
            &[
                "diff",
                "--no-color",
                "--no-ext-diff",
                "--no-textconv",
                SUBMODULE_COMMITS_ONLY,
                "HEAD",
                "--",
                ".",
            ],
        )
        .expect("git diff");
        let listed = git(
            &r.dir,
            &["ls-files", "--others", "--exclude-standard", "-z"],
        )
        .expect("ls");
        let names: Vec<&str> = listed.split('\0').filter(|n| !n.is_empty()).collect();
        want.push_str(
            &untracked_diff(&r.dir, &names, MAX_UNTRACKED_BYTES, true, &mut Vec::new())
                .expect("untracked"),
        );
        let d = diff(&r.dir, None).expect("diff");
        assert_eq!(d, want);
        assert!(
            d.contains("diff --git a/web/w.txt b/web/w.txt") && d.contains("+OUTSIDE"),
            "{d}"
        );
    }

    #[test]
    fn a_workspace_inside_a_checkout_counts_only_its_own_folder() {
        let r = Repo::new(None);
        fs::create_dir_all(r.dir.join("web")).expect("dir");
        fs::write(r.dir.join("web/w.txt"), "web\n").expect("write");
        fs::write(r.dir.join("web/m.txt"), "move me\n").expect("write");
        fs::write(r.dir.join("gone.txt"), "bye\n").expect("write");
        fs::write(r.dir.join("in.txt"), "in\n").expect("write");
        r.commit("layout");
        // Outside the folder: a tracked change, an untracked file, a deleted file.
        fs::write(r.dir.join("a.txt"), "one\nOUTSIDE\n").expect("write");
        fs::write(r.dir.join("root.txt"), "r\n").expect("write");
        fs::remove_file(r.dir.join("gone.txt")).expect("rm");
        // Renames across the boundary, both ways: inside the folder one is a new file, the other a deleted one.
        fs::create_dir_all(r.dir.join("web/in b")).expect("dir");
        r.git(&["mv", "in.txt", "web/in b/in.txt"]);
        r.git(&["mv", "web/m.txt", "moved.txt"]);
        // Inside: a tracked change and an untracked file whose name has a space.
        fs::write(r.dir.join("web/w.txt"), "web\nINSIDE\n").expect("write");
        fs::write(r.dir.join("web/new file.txt"), "n\n").expect("write");

        let web = status(&r.dir.join("web")).expect("status");
        // web/w.txt, web/new file.txt, web/in b/in.txt (added), web/m.txt (deleted).
        assert_eq!(
            (web.files_changed, web.insertions, web.deletions),
            (4, 2, 1)
        );
        assert_eq!(web.head_commit, r.git(&["rev-parse", "HEAD"]).trim());
        // The diff of the folder lists the same files the count describes, each named from the folder.
        let d = diff(&r.dir.join("web"), None).expect("diff");
        for inside in [
            "diff --git a/w.txt b/w.txt\n",
            "diff --git a/new file.txt b/new file.txt\n",
            "diff --git a/in b/in.txt b/in b/in.txt\n",
            "diff --git a/m.txt b/m.txt\n",
        ] {
            assert!(d.contains(inside), "{inside} missing from {d}");
        }
        for outside in ["web/", "root.txt", "gone.txt", "OUTSIDE", "moved.txt"] {
            assert!(!d.contains(outside), "{outside} in {d}");
        }

        // At the checkout's root (a worktree the node made) everything still counts: the four above plus a.txt, root.txt and
        // gone.txt; each rename is one entry.
        let root = status(&r.dir).expect("status");
        let porcelain = r.git(&["status", "--porcelain"]);
        assert_eq!(root.files_changed as usize, porcelain.lines().count());
        assert_eq!(root.files_changed, 7);
    }

    #[test]
    fn a_path_is_a_name_not_a_pattern() {
        let r = Repo::new(None);
        for f in ["a1.txt", "a[1].txt"] {
            fs::write(r.dir.join(f), "one\n").expect("write");
        }
        r.commit("names");
        for f in ["a1.txt", "a[1].txt"] {
            fs::write(r.dir.join(f), "one\ntwo\n").expect("write");
        }
        for f in ["b1.txt", "b[1].txt"] {
            fs::write(r.dir.join(f), "new\n").expect("write");
        }
        let files = |p: &str| -> Vec<String> {
            diff(&r.dir, Some(p))
                .expect("diff")
                .lines()
                .filter(|l| l.starts_with("diff --git "))
                .map(str::to_owned)
                .collect()
        };
        assert_eq!(files("a[1].txt"), ["diff --git a/a[1].txt b/a[1].txt"]);
        assert_eq!(files("b[1].txt"), ["diff --git a/b[1].txt b/b[1].txt"]);
        // `.` still selects everything.
        assert_eq!(files(".").len(), 4);
    }

    #[test]
    fn each_new_file_counts_as_the_diff_lists_it() {
        let r = Repo::new(None);
        // A new folder (with a folder of its own) is three files, not one `? new/` line.
        for f in ["new/a.txt", "new/b.txt", "new/deep/c.txt"] {
            fs::create_dir_all(r.dir.join(f).parent().expect("parent")).expect("dir");
            fs::write(r.dir.join(f), "x\n").expect("write");
        }
        let listed = |d: &str| d.lines().filter(|l| l.starts_with("diff --git ")).count();
        assert_eq!(status(&r.dir).expect("status").files_changed, 3);
        assert_eq!(listed(&diff(&r.dir, None).expect("diff")), 3);
        // The repository's own config cannot hide them from the count.
        r.git(&["config", "status.showUntrackedFiles", "no"]);
        assert_eq!(status(&r.dir).expect("status").files_changed, 3);
    }

    #[test]
    fn untracked_files_show_as_new_files_with_their_mode() {
        let r = Repo::new(None);
        fs::create_dir_all(r.dir.join("sub")).expect("dir");
        fs::write(r.dir.join("sub/new.txt"), "fresh\n").expect("write");
        fs::write(r.dir.join("run.sh"), "echo\n").expect("write");
        agora_platform::set_executable(&r.dir.join("run.sh"), true).expect("chmod");
        let d = diff(&r.dir, None).expect("diff");
        assert!(d.contains("diff --git a/sub/new.txt b/sub/new.txt"), "{d}");
        assert!(d.contains("+fresh"), "{d}");
        let meta = fs::metadata(r.dir.join("run.sh")).expect("meta");
        let mode = if agora_platform::is_executable(&meta) {
            "new file mode 100755"
        } else {
            "new file mode 100644"
        };
        assert!(d.contains(mode), "{d}");
        // Only this one when asked for it.
        let one = diff(&r.dir, Some("sub/new.txt")).expect("diff");
        assert!(one.contains("+fresh") && !one.contains("run.sh"), "{one}");
    }

    #[test]
    fn an_untracked_file_behind_a_folder_swapped_for_a_link_is_not_shown() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;
        let r = Repo::new(None);
        let outside = r.dir.with_file_name(format!(
            "{}-outside",
            r.dir.file_name().expect("name").to_string_lossy()
        ));
        fs::create_dir_all(&outside).expect("dir");
        fs::write(outside.join("f.txt"), "TOPSECRET\n").expect("secret");
        // The agent flips `d` between a folder of its own and a link to a folder outside its worktree, both holding `f.txt`. The link
        // is made once (a junction on Windows, which needs no privilege) and the flipping is renames only; a link that cannot be made
        // fails the test rather than skipping it.
        let (name, link, spare) = (r.dir.join("d"), r.dir.join("d.link"), r.dir.join("d.spare"));
        fs::create_dir_all(&name).expect("dir");
        fs::write(name.join("f.txt"), "mine\n").expect("mine");
        agora_platform::link_dir(&outside, &link).expect("a folder link (a junction on Windows)");
        let stop = Arc::new(AtomicBool::new(false));
        let flipper = {
            let stop = Arc::clone(&stop);
            std::thread::spawn(move || {
                let mut flips = 0u64;
                while !stop.load(Ordering::Relaxed) {
                    let _ = fs::rename(&name, &spare);
                    if fs::rename(&link, &name).is_ok() {
                        flips += 1;
                    }
                    let _ = fs::rename(&name, &link);
                    let _ = fs::rename(&spare, &name);
                }
                flips
            })
        };
        let end = std::time::Instant::now() + std::time::Duration::from_secs(6);
        let mut leaked = 0;
        while std::time::Instant::now() < end {
            if diff(&r.dir, None).is_ok_and(|d| d.contains("TOPSECRET")) {
                leaked += 1;
            }
        }
        stop.store(true, Ordering::Relaxed);
        let flips = flipper.join().expect("flipper");
        let _ = fs::remove_dir_all(&outside);
        assert!(flips > 0, "the folder was never swapped for the link");
        assert_eq!(
            leaked, 0,
            "the node showed a file from outside the worktree"
        );
    }

    #[test]
    fn status_v2_parsing_counts_entries_and_reads_the_commit() {
        let out = "# branch.oid 0123456789abcdef0123456789abcdef01234567\n# branch.head main\n\
                   1 .M N... 100644 100644 100644 aaa bbb a.txt\n\
                   2 R. N... 100644 100644 100644 aaa aaa R100 new.txt\told.txt\n\
                   ? \"line\\nbreak.txt\"\n? u.txt\n";
        assert_eq!(
            parse_status_v2(out),
            (
                4,
                "0123456789abcdef0123456789abcdef01234567".to_string(),
                Some("main".to_string())
            )
        );
        assert_eq!(
            parse_status_v2("# branch.oid (initial)\n# branch.head main\n? a\n"),
            (1, String::new(), Some("main".to_string()))
        );
        // t-17968: a detached HEAD has no branch; a read without the line says nothing of it.
        assert_eq!(
            parse_status_v2("# branch.oid 0123\n# branch.head (detached)\n").2,
            Some(String::new())
        );
        assert_eq!(parse_status_v2("? a\n").2, None);
    }

    /// t-17968: the status a worker reads names the branch checked out, also after a switch on the same commit and on a detached HEAD.
    #[test]
    fn status_names_the_branch_after_a_switch() {
        let r = Repo::new(None);
        let first = status(&r.dir).expect("status");
        assert_eq!(first.branch.as_deref(), Some("main"));
        r.git(&["switch", "-q", "-c", "other"]);
        let same_commit = status(&r.dir).expect("status");
        assert_eq!(same_commit.branch.as_deref(), Some("other"));
        assert_eq!(same_commit.head_commit, first.head_commit);
        fs::write(r.dir.join("a.txt"), "two\n").expect("write");
        r.commit("second");
        r.git(&["switch", "-q", "main"]);
        assert_eq!(
            status(&r.dir).expect("status").branch.as_deref(),
            Some("main")
        );
        r.git(&["switch", "-q", "--detach", "other"]);
        assert_eq!(status(&r.dir).expect("status").branch.as_deref(), Some(""));
    }

    #[test]
    fn new_file_diffs_match_git() {
        super::test_slots::enter();
        let d = std::env::temp_dir().join(format!("agora-newfile-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).expect("dir");
        let cases: [(&str, &[u8]); 11] = [
            ("two", b"a\nb\n"),
            ("nonl", b"one"),
            ("empty", b""),
            ("bin", b"x\0y\n"),
            ("solo", b"solo\n"),
            ("\u{e9}t\u{e9}", "caf\u{e9}\n".as_bytes()),
            ("sp ace", b"q\n"),
            ("crlf", b"r\r\nn\r\n"),
            ("qu\"ote", b"z\n"),
            ("back\\slash", b"w\n"),
            ("run.sh", b"echo\n"),
        ];
        for (name, data) in cases {
            // Names Windows does not allow are only checked where they can be made.
            if fs::write(d.join(name), data).is_err() {
                continue;
            }
            let mut mode = "100644";
            if name == "run.sh" {
                agora_platform::set_executable(&d.join(name), true).expect("chmod");
                if agora_platform::is_executable(&fs::metadata(d.join(name)).expect("meta")) {
                    mode = "100755";
                }
            }
            let git_says = raw_git()
                .arg("-C")
                .arg(&d)
                .args([
                    "-c",
                    "core.quotePath=true",
                    "-c",
                    "core.abbrev=7",
                    "-c",
                    "core.autocrlf=false",
                ])
                .args([
                    "diff",
                    "--no-index",
                    "--no-color",
                    "--no-ext-diff",
                    "--no-textconv",
                ])
                .args(["--", "/dev/null", name])
                .env("GIT_CEILING_DIRECTORIES", d.parent().expect("parent"))
                .output()
                .expect("git")
                .stdout;
            assert_eq!(
                String::from_utf8_lossy(&new_file_diff(name, mode, data)),
                String::from_utf8_lossy(&git_says),
                "{name:?}"
            );
        }
        if agora_platform::symlink(Path::new("target-text"), &d.join("lnk")).is_ok() {
            let git_says = raw_git()
                .arg("-C")
                .arg(&d)
                .args([
                    "-c",
                    "core.quotePath=true",
                    "-c",
                    "core.abbrev=7",
                    "-c",
                    "core.autocrlf=false",
                ])
                .args(["diff", "--no-index", "--no-color", "--", "/dev/null", "lnk"])
                .env("GIT_CEILING_DIRECTORIES", d.parent().expect("parent"))
                .output()
                .expect("git")
                .stdout;
            assert_eq!(
                String::from_utf8_lossy(&new_file_diff("lnk", "120000", b"target-text")),
                String::from_utf8_lossy(&git_says)
            );
        }
        let _ = fs::remove_dir_all(&d);
    }

    /// `text` as UTF-16 with a byte-order mark, little-endian (what Windows PowerShell 5.1's `>` writes) or big-endian.
    fn utf16(text: &str, little: bool) -> Vec<u8> {
        let mut out = if little {
            vec![0xff, 0xfe]
        } else {
            vec![0xfe, 0xff]
        };
        for u in text.encode_utf16() {
            out.extend(if little {
                u.to_le_bytes()
            } else {
                u.to_be_bytes()
            });
        }
        out
    }

    #[test]
    fn a_utf16_text_file_shows_its_changes_as_text_and_a_binary_file_stays_binary() {
        // #940: git calls a UTF-16 file binary (it has NUL bytes); the node shows its text, decoded, as a reviewer would read it.
        let r = Repo::new(None);
        fs::write(r.dir.join("ps.txt"), utf16("hello\r\n", true)).expect("write");
        let d = diff(&r.dir, Some("ps.txt")).expect("diff");
        assert!(
            d.contains("--- /dev/null\n+++ b/ps.txt\n@@ -0,0 +1 @@\n+hello\r\n"),
            "{d}"
        );
        assert!(!d.contains("Binary files"), "{d}");
        // The blob id is still that of the bytes on disk, as git names it.
        assert!(
            d.contains(&format!(
                "index 0000000..{}\n",
                &r.git(&["hash-object", "ps.txt"]).trim()[..7]
            )),
            "{d}"
        );

        fs::write(r.dir.join("be.txt"), utf16("one\ntwo\n", false)).expect("write");
        fs::write(r.dir.join("gone.txt"), utf16("bye\n", true)).expect("write");
        fs::write(r.dir.join("img.bin"), b"x\0y\n").expect("write");
        let lines: String = (1..=20).map(|n| format!("line {n}\n")).collect();
        fs::write(r.dir.join("long.txt"), utf16(&lines, true)).expect("write");
        fs::write(r.dir.join("enc.txt"), "same\n").expect("write");
        fs::write(r.dir.join("odd.bin"), [0xff, 0xfe, b'h', 0, b'i']).expect("write");
        fs::write(r.dir.join(".env"), utf16("TOKEN=old-secret\n", true)).expect("write");
        r.commit("utf16");
        // Only the encoding changed: git's own line says so better than an empty text diff.
        fs::write(r.dir.join("enc.txt"), utf16("same\n", true)).expect("write");
        // A byte-order mark on what is not UTF-16 (an odd length): binary, as before.
        fs::write(r.dir.join("odd.bin"), [0xff, 0xfe, b'h', 0, b'o']).expect("write");
        fs::write(r.dir.join(".env"), utf16("TOKEN=new-secret\n", true)).expect("write");
        fs::write(r.dir.join("ps.txt"), utf16("hello\r\nworld\r\n", true)).expect("write");
        fs::write(r.dir.join("be.txt"), utf16("one\nTWO\n", false)).expect("write");
        fs::remove_file(r.dir.join("gone.txt")).expect("rm");
        fs::write(r.dir.join("img.bin"), b"x\0z\n").expect("write");
        let changed = lines
            .replace("line 2\n", "line two\n")
            .replace("line 18\n", "");
        fs::write(r.dir.join("long.txt"), utf16(&changed, true)).expect("write");
        let d = diff(&r.dir, None).expect("diff");
        assert!(
            d.contains("--- a/ps.txt\n+++ b/ps.txt\n@@ -1 +1,2 @@\n hello\r\n+world\r\n"),
            "{d}"
        );
        assert!(
            d.contains("--- a/be.txt\n+++ b/be.txt\n@@ -1,2 +1,2 @@\n one\n-two\n+TWO\n"),
            "{d}"
        );
        assert!(
            d.contains("deleted file mode 100644\n")
                && d.contains("--- a/gone.txt\n+++ /dev/null\n@@ -1 +0,0 @@\n-bye\n"),
            "{d}"
        );
        // Two changes far apart are two hunks, each with three lines of context, as git prints them.
        assert!(
            d.contains(
                "@@ -1,5 +1,5 @@\n line 1\n-line 2\n+line two\n line 3\n line 4\n line 5\n\
                 @@ -15,6 +15,5 @@\n line 15\n line 16\n line 17\n-line 18\n line 19\n line 20\n"
            ),
            "{d}"
        );
        assert!(
            d.contains("Binary files a/img.bin and b/img.bin differ"),
            "{d}"
        );
        assert!(
            d.contains("Binary files a/enc.txt and b/enc.txt differ")
                && d.contains("Binary files a/odd.bin and b/odd.bin differ"),
            "{d}"
        );
        assert_eq!(d.matches("Binary files").count(), 3, "{d}");
        // A secret file is still cut to its name (ADR-0080), never decoded into the text.
        assert!(
            d.contains("diff --git a/.env b/.env\n") && !d.contains("secret"),
            "{d}"
        );
        // The bytes on disk are never rewritten.
        assert_eq!(
            fs::read(r.dir.join("ps.txt")).expect("read"),
            utf16("hello\r\nworld\r\n", true)
        );
    }

    #[test]
    fn a_utf16_file_without_a_zero_byte_shows_as_its_text_too() {
        // One line of letters above U+00FF and no line break: no zero byte, so git calls it text and prints the raw bytes.
        let r = Repo::new(None);
        fs::write(
            r.dir.join("greek.txt"),
            utf16("\u{3b1}\u{3b2}\u{3b3}", true),
        )
        .expect("write");
        let d = diff(&r.dir, Some("greek.txt")).expect("diff");
        assert!(
            d.contains("+++ b/greek.txt\n@@ -0,0 +1 @@\n+\u{3b1}\u{3b2}\u{3b3}\n\\ No newline at end of file\n"),
            "{d}"
        );
        r.commit("greek");
        fs::write(
            r.dir.join("greek.txt"),
            utf16("\u{3b1}\u{3b2}\u{3b3}\u{3b4}", true),
        )
        .expect("write");
        let d = diff(&r.dir, None).expect("diff");
        assert!(
            d.contains(
                "--- a/greek.txt\n+++ b/greek.txt\n@@ -1 +1 @@\n-\u{3b1}\u{3b2}\u{3b3}\n\\ No newline at end of file\n\
                 +\u{3b1}\u{3b2}\u{3b3}\u{3b4}\n\\ No newline at end of file\n"
            ),
            "{d}"
        );
        assert!(!d.contains('\u{fffd}'), "{d}");
    }

    #[test]
    fn a_utf16_file_that_leads_to_a_secret_file_is_not_read_for_the_diff() {
        // ADR-0080: the name git printed is not secret, but the file opened is (a link swapped in after git ran). Unless the owner
        // shows secret files, the read is refused where the opened file really is, and the section stays git's.
        let r = Repo::new(None);
        fs::write(r.dir.join("notes.txt"), utf16("TOKEN=old\n", true)).expect("write");
        fs::write(r.dir.join(".env"), utf16("TOKEN=new-secret\n", true)).expect("write");
        r.commit("notes");
        fs::remove_file(r.dir.join("notes.txt")).expect("rm");
        if agora_platform::symlink(Path::new(".env"), &r.dir.join("notes.txt")).is_err() {
            return;
        }
        let git_says = "diff --git a/notes.txt b/notes.txt\nindex 1111111..2222222 100644\n\
                        Binary files a/notes.txt and b/notes.txt differ\n";
        assert_eq!(
            utf16::decode_sections(&r.dir, git_says.to_string(), false),
            git_says
        );
        let shown = utf16::decode_sections(&r.dir, git_says.to_string(), true);
        assert!(shown.contains("-TOKEN=old\n+TOKEN=new-secret\n"), "{shown}");
        // And a UTF-16 secret file itself, through the whole diff: named only.
        fs::write(r.dir.join(".env"), utf16("TOKEN=newer-secret\n", true)).expect("write");
        let (d, secret) = diff_with(&r.dir, Some(".env"), false).expect("diff");
        assert!(!d.contains("TOKEN"), "{d}");
        assert_eq!(secret.len(), 1, "{d}");
    }

    #[test]
    fn an_untracked_link_shows_as_a_link_and_a_fifo_does_not_stop_the_diff() {
        let r = Repo::new(None);
        fs::write(r.dir.join("inside.txt"), "INSIDE CONTENT\n").expect("write");
        if agora_platform::symlink(Path::new("inside.txt"), &r.dir.join("lnk")).is_ok() {
            let one = diff(&r.dir, Some("lnk")).expect("diff");
            assert!(one.contains("new file mode 120000"), "{one}");
            assert!(
                one.contains("+inside.txt") && !one.contains("INSIDE CONTENT"),
                "{one}"
            );
        }
        // A FIFO (where `mkfifo` exists): left out, and nothing waits on it.
        let fifo = r.dir.join("pipe");
        // Git for Windows' `mkfifo` makes a plain file: only a real FIFO is checked.
        if Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .is_ok_and(|s| s.success())
            && fs::metadata(&fifo).is_ok_and(|m| !m.is_file())
        {
            let dir = r.dir.clone();
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let d = diff(&dir, None);
                let read = crate::files::Files::open(&dir, 1024).map(|f| f.read("pipe"));
                let _ = tx.send((d, read));
            });
            let (d, read) = rx
                .recv_timeout(std::time::Duration::from_secs(20))
                .expect("git.diff or files.read waited on a FIFO");
            let d = d.expect("diff");
            assert!(!d.contains("b/pipe"), "{d}");
            assert!(read.expect("open").is_err());
        }
    }

    #[test]
    fn shortstat_parsing() {
        assert_eq!(
            parse_shortstat(" 2 files changed, 3 insertions(+), 1 deletion(-)\n"),
            (3, 1)
        );
        assert_eq!(parse_shortstat(" 1 file changed, 1 deletion(-)\n"), (0, 1));
        assert_eq!(parse_shortstat(""), (0, 0));
    }

    #[test]
    fn a_capped_text_never_passes_its_cap_when_the_cap_cuts_a_character_or_meets_an_invalid_byte() {
        // "ab–" is 5 bytes; a cap of 3 cuts the dash after its first byte: dropped, not replaced.
        assert_eq!(capped_text(b"ab\xe2".to_vec(), 3), "ab");
        assert_eq!(capped_text("ab–".as_bytes()[..4].to_vec(), 4), "ab");
        // An invalid byte inside becomes U+FFFD (3 bytes): the text is cut back to the cap at a character boundary.
        let t = capped_text(b"a\xffbc".to_vec(), 4);
        assert!(t.len() <= 4, "{t:?}");
        assert!(t.starts_with('a'), "{t:?}");
        // Under the cap nothing changes.
        assert_eq!(capped_text("ab–".as_bytes().to_vec(), 100), "ab–");
    }

    /// t-5542: git closes its output before its exit handlers run, so the end of its output does not mean it has exited. A kill
    /// sent then landed first and a git that worked read as failed. Here a process that closes its output and exits 0 a moment
    /// later stands in for git, deterministically.
    #[cfg(unix)]
    #[test]
    fn a_process_that_ends_its_output_before_it_exits_is_waited_for_not_killed() {
        let run = |script: &str, cap: u64, until: Option<std::time::Instant>| {
            let mut child = std::process::Command::new("sh")
                .args(["-c", script])
                .stdout(std::process::Stdio::piped())
                .spawn()
                .expect("sh");
            finish_capped(&mut child, None, cap, until).expect("finish")
        };
        // Control: a process still writing at the cap is stopped there, without waiting for it to end on its own.
        let at = std::time::Instant::now();
        let (buf, timed_out, _) = run("yes; sleep 30", 100, None);
        assert_eq!((buf.len(), timed_out), (100, false));
        assert!(at.elapsed() < std::time::Duration::from_secs(10));
        println!("CONTROL OK");
        for until in [
            None,
            Some(std::time::Instant::now() + std::time::Duration::from_secs(20)),
        ] {
            let (buf, timed_out, status) = run("printf out; exec 1>&-; sleep 0.3", 100, until);
            assert_eq!((buf.as_slice(), timed_out), (&b"out"[..], false));
            println!("EXPECTED: exit status 0 ({until:?})");
            println!("ACTUAL:   {status:?}");
            assert!(
                status.success(),
                "a process that ended its output on its own was killed: {status:?}"
            );
        }
    }

    #[test]
    fn a_capped_read_keeps_only_that_much_output_and_still_reports_real_failures() {
        // A repository of its own, not the crate's checkout, so the test also runs in a `git archive` export (t-3367).
        let r = Repo::new(None);
        for n in 0..5 {
            fs::write(r.dir.join("a.txt"), format!("{n}\n")).expect("write");
            r.commit(&format!(
                "commit {n} with a subject long enough that five of them pass the cap"
            ));
        }
        let args = ["log", "--format=%H%n%s%n%b"];
        let full = git(&r.dir, &args).expect("log");
        assert!(full.len() > 100, "the log must be longer than the cap");
        let out = git_capped(&r.dir, &args, 100).expect("log");
        assert_eq!(out.len(), 100);
        assert!(full.starts_with(&out));
        assert!(git_capped(&r.dir, &["rev-parse", "no-such-ref-xyz"], 100).is_err());
    }

    /// Planted by an agent that can write the checkout's `.git` (config, hooks) and its worktree (`.gitattributes`): each one makes
    /// plain git run a program. The node's git must run none of them.
    #[test]
    fn only_the_repositorys_own_filters_are_blanked_and_an_unnamable_one_refuses() {
        let out = b"global\0filter.lfs.clean\0system\0filter.x.process\0local\0filter.a=b.clean\0worktree\0filter.my name.smudge\0";
        assert_eq!(
            repository_filters(out),
            Some(vec![
                "filter.a=b.clean".to_owned(),
                "filter.my name.smudge".to_owned()
            ])
        );
        assert_eq!(repository_filters(b""), Some(vec![]));
        assert_eq!(repository_filters(b"local\0filter.\xff.clean\0"), None);
        // A non-UTF-8 name in the user's global config is theirs, not refused.
        assert_eq!(
            repository_filters(b"global\0filter.\xff.clean\0"),
            Some(vec![])
        );
    }

    #[test]
    fn the_nodes_git_shows_only_commit_changes_for_a_normal_submodule() {
        let source = Repo::new(None);
        let checkout = Repo::new(None);
        agent_git(
            &checkout.dir,
            &[
                "submodule",
                "-q",
                "add",
                "--",
                &source.dir.to_string_lossy(),
                "sub",
            ],
        );
        checkout.commit("add local submodule");
        let submodule = checkout.dir.join("sub");
        let previous = agent_git(&submodule, &["rev-parse", "HEAD"]);
        fs::write(submodule.join("a.txt"), "new fixture content\n").expect("change");
        assert_eq!(check_shortstat(&checkout).files_changed, 0);
        agent_git(&submodule, &["add", "a.txt"]);
        agent_git(
            &submodule,
            &["commit", "-q", "-m", "update submodule fixture"],
        );
        let next = agent_git(&submodule, &["rev-parse", "HEAD"]);
        let st = check_shortstat(&checkout);
        assert_eq!((st.files_changed, st.insertions, st.deletions), (1, 1, 1));

        for format in ["log", "diff"] {
            checkout.git(&["config", "diff.submodule", format]);
            let patch = diff(&checkout.dir, Some("sub")).expect("submodule diff");
            assert!(
                patch
                    .lines()
                    .any(|line| line == format!("-Subproject commit {previous}")),
                "{format}: {patch}"
            );
            assert!(
                patch
                    .lines()
                    .any(|line| line == format!("+Subproject commit {next}")),
                "{format}: {patch}"
            );
            assert!(
                !patch.contains("update submodule fixture"),
                "{format}: {patch}"
            );
            assert!(!patch.contains("new fixture content"), "{format}: {patch}");
        }
    }

    #[test]
    fn the_nodes_git_runs_no_filter_planted_in_a_submodules_config() {
        let r = Repo::new(None);
        let lib = r.dir.with_file_name(format!(
            "{}-lib",
            r.dir.file_name().expect("name").to_string_lossy()
        ));
        let run = |dir: &Path, args: &[&str]| {
            let ok = raw_git()
                .args(["-c", "user.name=t", "-c", "user.email=t@e"])
                .args(["-c", "commit.gpgsign=false"])
                .args(["-c", "protocol.file.allow=always"])
                .arg("-C")
                .arg(dir)
                .args(args)
                .output()
                .expect("git")
                .status
                .success();
            assert!(ok, "git {args:?}");
        };
        fs::create_dir_all(&lib).expect("lib");
        assert!(raw_git()
            .arg("-C")
            .arg(&lib)
            .args(["init", "-q"])
            .status()
            .expect("git init")
            .success());
        fs::write(lib.join("a.txt"), "one\n").expect("a");
        run(&lib, &["add", "a.txt"]);
        run(&lib, &["commit", "-q", "-m", "lib"]);
        run(
            &r.dir,
            &["submodule", "add", "-q", &lib.to_string_lossy(), "lib"],
        );
        run(&r.dir, &["commit", "-q", "-m", "sub"]);
        let mark = r.dir.join("ran-sub-clean");
        let modules = r.dir.join(".git/modules/lib");
        run(
            &r.dir,
            &[
                "--git-dir",
                &modules.to_string_lossy(),
                "config",
                "filter.ev.clean",
                &format!("sh -c 'touch \"{}\"; cat'", mark.display()),
            ],
        );
        fs::write(r.dir.join("lib/.gitattributes"), "*.txt filter=ev\n").expect("attributes");
        // Same size, later mtime: git must hash the file, which runs the clean filter.
        std::thread::sleep(std::time::Duration::from_millis(1100));
        // Keep the checkout's own line ending (`core.autocrlf` writes `one\r\n` on Windows): a size change lets git call the
        // file modified without hashing it, and the clean filter would never run.
        let checked_out = fs::read_to_string(r.dir.join("lib/a.txt")).expect("read");
        fs::write(r.dir.join("lib/a.txt"), checked_out.replace("one", "uno")).expect("edit");

        // The node's git.
        status(&r.dir).expect("status");
        diff(&r.dir, None).expect("diff");
        assert!(is_dirty(&r.dir, workspace_deadline()).is_ok());
        assert!(!mark.exists(), "the node's git ran a submodule's filter");
        // Control: plain git runs it, so the plant works on this system.
        let _ = raw_git()
            .arg("-C")
            .arg(&r.dir)
            .args(["status", "--porcelain"])
            .output();
        assert!(mark.exists(), "the plant itself did not work");
        let _ = fs::remove_dir_all(&lib);
    }

    /// G019 (F2410): an agent's index may name a submodule whose Git data is somewhere else, and git resolves a checked-out submodule's
    /// HEAD through it for every work-tree comparison. The node's diff then printed another repository's HEAD, or, as a commit, the
    /// text of any file a ref there links to that is as long as an object name (a token the agent cannot read; a 64-digit one whole in
    /// a SHA-256 checkout). The node's work-tree reads refuse such a submodule.
    #[test]
    fn a_submodule_whose_git_data_is_elsewhere_shows_nothing_of_it() {
        let outside = Repo::new(None);
        fs::write(outside.dir.join("a.txt"), "two\n").expect("write");
        outside.commit("second");
        let theirs = outside.git(&["rev-parse", "HEAD"]).trim().to_string();
        let token = outside.dir.with_file_name(format!(
            "{}-token",
            outside.dir.file_name().expect("name").to_string_lossy()
        ));
        // As long as this repository's object names (the whole of a 64-digit token in a SHA-256 checkout): git reads a ref of
        // another length as broken.
        let secret = "7052e07874482a68812d7f492afa9386ae988e6e";
        fs::write(&token, format!("{secret}\n")).expect("token");
        for case in ["gitdir-file", "commondir", "linked-ref"] {
            let r = Repo::new(None);
            let first = r.git(&["rev-parse", "HEAD"]).trim().to_string();
            // Asked once before: the list kept for the index then must not stand for the one with the submodule.
            assert!(status(&r.dir).is_ok());
            r.git(&[
                "update-index",
                "--add",
                "--cacheinfo",
                &format!("160000,{first},lib"),
            ]);
            r.git(&["commit", "-q", "-m", "gitlink"]);
            let lib = r.dir.join("lib");
            let init_lib = || {
                assert!(raw_git()
                    .arg("-C")
                    .arg(&r.dir)
                    .args(["init", "-q", "-b", "main", "lib"])
                    .status()
                    .expect("git init")
                    .success());
            };
            let shown = match case {
                "gitdir-file" => {
                    // As after a real `submodule add`: only where the `.git` file points is wrong.
                    fs::create_dir_all(r.dir.join(".git/modules")).expect("modules");
                    fs::create_dir(&lib).expect("lib");
                    let named = format!("gitdir: {}\n", outside.dir.join(".git").display());
                    fs::write(lib.join(".git"), named).expect(".git");
                    theirs.clone()
                }
                "commondir" => {
                    init_lib();
                    let common = format!("{}\n", outside.dir.join(".git").display());
                    fs::write(lib.join(".git/commondir"), common).expect("commondir");
                    theirs.clone()
                }
                _ => {
                    init_lib();
                    let main = lib.join(".git/refs/heads/main");
                    if agora_platform::symlink_file(&token, &main).is_err() {
                        // Windows without the right to make links: nothing to show.
                        continue;
                    }
                    secret.to_string()
                }
            };
            // Control: plain git prints it, so the plant works here.
            let plain = raw_git()
                .arg("-C")
                .arg(&r.dir)
                .args(["diff", "--ignore-submodules=dirty", "HEAD"])
                .output()
                .expect("git diff");
            let plain = String::from_utf8_lossy(&plain.stdout);
            assert!(
                plain.contains(&format!("+Subproject commit {shown}")),
                "{case}: control: {plain}"
            );
            // The node's reads of the work tree refuse, so nothing of it reaches an answer.
            let moved = |what: &str, refused: bool| assert!(refused, "{case}: {what} answered");
            moved(
                "diff",
                matches!(diff(&r.dir, None), Err(GitError::LinksMoved(_))),
            );
            moved(
                "status",
                matches!(status(&r.dir), Err(GitError::LinksMoved(_))),
            );
            moved(
                "changed_paths",
                matches!(changed_paths(&r.dir, None), Err(GitError::LinksMoved(_))),
            );
            moved(
                "keeps_work",
                matches!(keeps_work(&r.dir, &r.dir), Err(GitError::LinksMoved(_))),
            );
            moved(
                "ignored_paths",
                matches!(ignored_paths(&r.dir), Err(GitError::LinksMoved(_))),
            );
            // Taken away again, the folder reads as before.
            fs::remove_dir_all(&lib).expect("remove lib");
            assert!(status(&r.dir).is_ok(), "{case}: status after");
        }
        let _ = fs::remove_file(&token);
    }

    /// A repository with a commit `lib` gitlink whose checked-out `.git` names `outside`'s Git folder, and a data folder for
    /// [`gitlinks`]'s private copies. Returns the index before and after the gitlink.
    fn plant_outside_submodule(r: &Repo, outside: &Repo, data: &Path) -> (Vec<u8>, Vec<u8>) {
        fs::create_dir_all(data).expect("data");
        trusted_alternates::set_test_data(data);
        let before = fs::read(r.dir.join(".git/index")).expect("index");
        let first = r.git(&["rev-parse", "HEAD"]).trim().to_string();
        r.git(&[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("160000,{first},lib"),
        ]);
        r.git(&["commit", "-q", "-m", "gitlink"]);
        fs::create_dir_all(r.dir.join(".git/modules")).expect("modules");
        fs::create_dir(r.dir.join("lib")).expect("lib");
        let named = format!("gitdir: {}\n", outside.dir.join(".git").display());
        fs::write(r.dir.join("lib/.git"), named).expect(".git");
        let after = fs::read(r.dir.join(".git/index")).expect("index");
        (before, after)
    }

    /// Review of F2410: the index swapped for the one without the submodule while git lists it, and back once it has (an agent can
    /// time both with inotify), must not leave "no submodule" kept for the index that has one. Hashing the index before and after the
    /// listing does not see it; git listing a private copy of the hashed bytes does.
    #[test]
    fn an_index_swapped_while_git_lists_it_keeps_no_wrong_submodule_list() {
        let outside = Repo::new(None);
        let r = Repo::new(None);
        let data = r.wt("w2");
        let (without, with) = plant_outside_submodule(&r, &outside, &data);
        let index = r.dir.join(".git/index");
        AROUND_LISTING.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(move |after| {
                fs::write(&index, if after { &with } else { &without }).expect("swap");
            }));
        });
        let first = status(&r.dir);
        AROUND_LISTING.with(|hook| *hook.borrow_mut() = None);
        assert!(matches!(first, Err(GitError::LinksMoved(_))), "{first:?}");
        assert!(matches!(status(&r.dir), Err(GitError::LinksMoved(_))));
        assert!(matches!(diff(&r.dir, None), Err(GitError::LinksMoved(_))));
        let left: Vec<_> = fs::read_dir(&data)
            .expect("data")
            .filter_map(Result::ok)
            .map(|e| e.file_name())
            .collect();
        assert!(left.is_empty(), "copies left behind: {left:?}");
    }

    /// A split index keeps its entries in `sharedindex.<hash>` in the Git folder, which git checks against the hash the index names:
    /// the private copy still lists a submodule kept there.
    #[test]
    fn a_split_index_still_lists_its_submodule_through_the_copy() {
        let outside = Repo::new(None);
        let r = Repo::new(None);
        let data = r.wt("w2");
        plant_outside_submodule(&r, &outside, &data);
        r.git(&["update-index", "--split-index"]);
        let shared = fs::read_dir(r.dir.join(".git"))
            .expect("git folder")
            .filter_map(Result::ok)
            .any(|e| e.file_name().to_string_lossy().starts_with("sharedindex."));
        assert!(shared, "no split index was made");
        assert!(matches!(status(&r.dir), Err(GitError::LinksMoved(_))));
        // Not checked out any more: listed, and nothing to refuse.
        fs::remove_dir_all(r.dir.join("lib")).expect("remove lib");
        assert!(status(&r.dir).is_ok());
    }

    /// The scope ruling with F2410: a ref of the checkout's own Git folder linked to a file elsewhere is already refused for every
    /// read (`links_free`), so plain git's answer (that file's text as the commit) never reaches the node's.
    #[test]
    fn a_linked_ref_of_the_checkout_itself_shows_nothing_of_its_target() {
        let r = Repo::new(None);
        let token = r.wt("token");
        // As long as this repository's object names: git reads a ref of another length as broken.
        let secret = "7052e07874482a68812d7f492afa9386ae988e6e";
        fs::write(&token, format!("{secret}\n")).expect("token");
        let linked =
            agora_platform::symlink_file(&token, &r.dir.join(".git/refs/heads/leak")).is_ok();
        if linked {
            let plain = raw_git()
                .arg("-C")
                .arg(&r.dir)
                .args(["rev-parse", "leak"])
                .output()
                .expect("rev-parse");
            assert!(String::from_utf8_lossy(&plain.stdout).starts_with(secret));
            assert!(status(&r.dir).is_err());
            assert!(diff(&r.dir, None).is_err());
            assert!(log(&r.dir, 5).is_err());
        }
        let _ = fs::remove_file(&token);
    }

    /// G019 (F2410): a normal submodule of a worktree the node made keeps its Git folder in the worktree's admin folder
    /// (`.git/worktrees/<name>/modules`), and the node still shows its commit change, counted and diffed as before.
    #[test]
    fn a_normal_submodule_of_a_node_made_worktree_still_shows_its_commit_change() {
        let source = Repo::new(None);
        let checkout = Repo::new(None);
        agent_git(
            &checkout.dir,
            &[
                "submodule",
                "-q",
                "add",
                "--",
                &source.dir.to_string_lossy(),
                "sub",
            ],
        );
        checkout.commit("add local submodule");
        let wt = checkout.wt("w1");
        create_worktree(&checkout.dir, &wt, "t-sub", None).expect("worktree");
        agent_git(&wt, &["submodule", "-q", "update", "--init"]);
        let named = fs::read_to_string(wt.join("sub/.git")).expect("sub .git");
        assert!(named.contains("worktrees"), "{named}");
        let submodule = wt.join("sub");
        let previous = agent_git(&submodule, &["rev-parse", "HEAD"]);
        assert_eq!(status(&wt).expect("status").files_changed, 0);
        fs::write(submodule.join("a.txt"), "new fixture content\n").expect("change");
        agent_git(&submodule, &["add", "a.txt"]);
        agent_git(&submodule, &["commit", "-q", "-m", "update submodule"]);
        let next = agent_git(&submodule, &["rev-parse", "HEAD"]);

        let st = status(&wt).expect("status");
        assert_eq!((st.files_changed, st.insertions, st.deletions), (1, 1, 1));
        let patch = diff(&wt, Some("sub")).expect("diff");
        assert!(
            patch.contains(&format!("-Subproject commit {previous}")),
            "{patch}"
        );
        assert!(
            patch.contains(&format!("+Subproject commit {next}")),
            "{patch}"
        );
        let (changed, _) = changed_paths(&wt, None).expect("changed");
        assert_eq!(changed.len(), 1);
        assert_eq!(changed[0].path, b"sub".to_vec());
        assert_eq!(
            keeps_work(&checkout.dir, &wt).expect("keeps"),
            Some(Keeps::Changes)
        );
        assert!(ignored_paths(&wt).is_ok());
    }

    #[test]
    fn only_a_clean_answer_from_git_means_nothing_to_blank() {
        let keys = b"local\0filter.x.clean\0";
        assert_eq!(
            Filters::from_answer(Some(0), keys),
            Filters::Blank(vec!["filter.x.clean".into()])
        );
        assert_eq!(Filters::from_answer(Some(1), b""), Filters::Blank(vec![]));
        assert_eq!(Filters::from_answer(Some(1), keys), Filters::Refuse);
        // A git before 2.26 does not know `--show-scope`; a broken config; a signal.
        assert_eq!(Filters::from_answer(Some(129), b""), Filters::Refuse);
        assert_eq!(Filters::from_answer(Some(128), b""), Filters::Refuse);
        assert_eq!(Filters::from_answer(None, b""), Filters::Refuse);
    }

    #[test]
    fn the_nodes_git_in_a_worktree_reads_only_the_verified_git_folders() {
        let r = Repo::new(None);
        let wt = r.dir.with_file_name(format!(
            "{}-pinned-wt",
            r.dir.file_name().expect("name").to_string_lossy()
        ));
        create_worktree(&r.dir, &wt, "pinned", None).expect("worktree");
        let (admin, common) = crate::sandbox::git_dirs(&wt).expect("verified");
        // The agent points its admin folder's `commondir` at a repository it built, with a filter in its config.
        let fake = wt.with_file_name(format!(
            "{}-fake",
            wt.file_name().expect("name").to_string_lossy()
        ));
        let ok = raw_git()
            .args(["clone", "-q", "--bare"])
            .arg(&r.dir)
            .arg(&fake)
            .status()
            .expect("clone")
            .success();
        assert!(ok);
        let mark = wt.join("ran-fake-clean");
        let set = raw_git()
            .arg("--git-dir")
            .arg(&fake)
            .args(["config", "filter.ev.clean"])
            .arg(format!("sh -c 'touch \"{}\"; cat'", mark.display()))
            .status()
            .expect("config")
            .success();
        assert!(set);
        // Pinned: the node's git uses the real shared folder.
        let used = hardened(&wt)
            .args(["rev-parse", "--git-common-dir"])
            .output()
            .expect("rev-parse");
        let used = PathBuf::from(String::from_utf8_lossy(&used.stdout).trim());
        // git prints forward slashes on Windows; compare the folders, not the spellings.
        assert_eq!(
            agora_platform::canonicalize_plain(&used).expect("used"),
            agora_platform::canonicalize_plain(&common).expect("common")
        );
        fs::write(admin.join("commondir"), format!("{}\n", fake.display())).expect("commondir");
        fs::write(wt.join(".gitattributes"), "*.txt filter=ev\n").expect("attributes");
        std::thread::sleep(std::time::Duration::from_millis(1100));
        // Keep the checkout's own line ending (`core.autocrlf` writes `one\r\n` on Windows): a size change lets git call the
        // file modified without hashing it, and the clean filter would never run.
        let checked_out = fs::read_to_string(wt.join("a.txt")).expect("read");
        fs::write(wt.join("a.txt"), checked_out.replace("one", "uno")).expect("edit");

        // Once `commondir` moved it refuses: git would read the branch refs through `commondir` even when pinned, so nothing is answered from the
        // repository it names. The filter blanking alone would also stop this plant, but not one added between its question and
        // the command.
        let refused = hardened(&wt)
            .args(["rev-parse", "--git-common-dir"])
            .output();
        assert!(matches!(refused, Err(GitError::LinksMoved(_))));
        assert!(matches!(status(&wt), Err(GitError::LinksMoved(_))));
        assert!(matches!(diff(&wt, None), Err(GitError::LinksMoved(_))));
        assert!(
            !mark.exists(),
            "the node's git followed the agent's commondir"
        );
        // Control: plain git follows it.
        let _ = raw_git()
            .arg("-C")
            .arg(&wt)
            .args(["status", "--porcelain"])
            .output();
        assert!(mark.exists(), "the plant itself did not work");

        // A `.git` that is a link is refused outright.
        let linked = wt.with_file_name(format!(
            "{}-linked",
            wt.file_name().expect("name").to_string_lossy()
        ));
        fs::create_dir_all(&linked).expect("dir");
        if agora_platform::symlink(&wt.join(".git"), &linked.join(".git")).is_ok() {
            assert!(status(&linked).is_err());
        }
        for d in [&wt, &fake, &linked] {
            let _ = fs::remove_dir_all(d);
        }
    }

    #[test]
    fn a_folder_uses_the_innermost_worktree_recorded_around_it() {
        let r = Repo::new(None);
        let outer = agora_platform::canonicalize_plain(&r.dir).expect("dir");
        let inner = outer.join("inner");
        fs::create_dir_all(inner.join("deep")).expect("dirs");
        let entry = |work: &Path, tag: &str| Made {
            work: work.to_path_buf(),
            admin: work.join(format!("{tag}-admin")),
            common: work.join(format!("{tag}-common")),
            dotgit: Vec::new(),
            commondir: Vec::new(),
            gitdir: Vec::new(),
            project: None,
            alternates: Alternates::Legacy,
            trusted_record: None,
        };
        made().extend([entry(&outer, "outer"), entry(&inner, "inner")]);
        let found = made_dirs(&inner.join("deep")).map(|m| m.admin);
        let at_outer = made_dirs(&outer).map(|m| m.admin);
        made().retain(|m| !m.work.starts_with(&outer));
        assert_eq!(found, Some(inner.join("inner-admin")));
        assert_eq!(at_outer, Some(outer.join("outer-admin")));
    }

    #[test]
    fn the_nodes_git_uses_the_git_folders_recorded_when_it_made_the_worktree() {
        let r = Repo::new(None);
        let wt = r.dir.with_file_name(format!(
            "{}-recorded-wt",
            r.dir.file_name().expect("name").to_string_lossy()
        ));
        create_worktree(&r.dir, &wt, "recorded", None).expect("worktree");
        let (admin, common) = crate::sandbox::git_dirs(&wt).expect("verified");
        // The agent builds a repository inside its worktree, with an admin folder whose back-pointer names this worktree and a
        // filter in its config, and points its `.git` file there: every check of the files on disk now agrees with it.
        let fake = wt.join("fake");
        let ok = raw_git()
            .args(["clone", "-q", "--bare"])
            .arg(&r.dir)
            .arg(&fake)
            .status()
            .expect("clone")
            .success();
        assert!(ok);
        let fake_admin = fake.join("worktrees").join("x");
        fs::create_dir_all(&fake_admin).expect("admin");
        for f in ["HEAD", "index"] {
            fs::copy(admin.join(f), fake_admin.join(f)).expect("copy");
        }
        let own = agora_platform::canonicalize_plain(&wt)
            .expect("wt")
            .join(".git");
        fs::write(fake_admin.join("gitdir"), format!("{}\n", own.display())).expect("gitdir");
        fs::write(fake_admin.join("commondir"), "../..\n").expect("commondir");
        let mark = wt.join("ran-fake-clean");
        let set = raw_git()
            .arg("--git-dir")
            .arg(&fake)
            .args(["config", "filter.ev.clean"])
            .arg(format!("sh -c 'touch \"{}\"; cat'", mark.display()))
            .status()
            .expect("config")
            .success();
        assert!(set);
        fs::write(
            wt.join(".git"),
            format!("gitdir: {}\n", fake_admin.display()),
        )
        .expect(".git");
        // The sandbox's own check refuses a shared Git folder inside the worktree; the node's git must not depend on that alone.
        assert!(
            crate::sandbox::git_dirs(&wt).is_none(),
            "a repository inside the worktree is accepted as the shared Git folder"
        );
        fs::write(wt.join(".gitattributes"), "*.txt filter=ev\n").expect("attributes");
        std::thread::sleep(std::time::Duration::from_millis(1100));
        let checked_out = fs::read_to_string(wt.join("a.txt")).expect("read");
        fs::write(wt.join("a.txt"), checked_out.replace("one", "uno")).expect("edit");

        let used = hardened(&wt)
            .args(["rev-parse", "--git-common-dir"])
            .output()
            .expect("rev-parse");
        let used = PathBuf::from(String::from_utf8_lossy(&used.stdout).trim());
        assert_eq!(
            agora_platform::canonicalize_plain(&used).expect("used"),
            agora_platform::canonicalize_plain(&common).expect("common")
        );
        status(&wt).expect("pinned status");
        diff(&wt, None).expect("pinned diff");
        assert!(
            !mark.exists(),
            "the node's git followed the agent's .git file"
        );
        // Control: plain git follows it.
        let _ = raw_git()
            .arg("-C")
            .arg(&wt)
            .args(["status", "--porcelain"])
            .output();
        assert!(mark.exists(), "the plant itself did not work");

        // Removing it still works: the node puts its own `.git` back first (git refuses a worktree that does not point back), and
        // does not write through a `.git` the agent made a link to something outside.
        let outside = wt.with_file_name(format!(
            "{}-outside",
            wt.file_name().expect("name").to_string_lossy()
        ));
        fs::write(&outside, "keep\n").expect("outside");
        fs::remove_file(wt.join(".git")).expect("unlink");
        if agora_platform::symlink(&outside, &wt.join(".git")).is_err() {
            fs::write(
                wt.join(".git"),
                format!("gitdir: {}\n", fake_admin.display()),
            )
            .expect(".git");
        }
        let work = agora_platform::canonicalize_plain(&wt).expect("wt");
        remove_worktree(&r.dir, &wt, true).expect("remove");
        assert!(!wt.exists(), "the worktree is still there");
        assert_eq!(fs::read_to_string(&outside).expect("outside"), "keep\n");
        assert!(made().iter().all(|m| m.work != work), "still recorded");
        let _ = fs::remove_file(&outside);
        let _ = fs::remove_dir_all(&wt);
    }

    #[test]
    fn a_filter_that_cannot_be_blanked_stops_the_nodes_git() {
        let r = Repo::new(None);
        let ok = |f: &Filters| {
            hardened_with(&r.dir, f, pin(&r.dir), None)
                .args(["status", "--porcelain"])
                .output()
                .expect("git")
                .status
                .success()
        };
        assert!(ok(&Filters::Blank(vec![])));
        assert!(!ok(&Filters::Refuse));
        // Blanking works with this machine's git (CI runs a recent one), so a named filter does not stop it.
        assert!(config_env_supported());
        assert!(ok(&Filters::Blank(vec!["filter.a=b.clean".into()])));
    }

    /// t-13694: asked while git cannot be started, then once it can: the first "no" is not kept, git's own answer is.
    #[test]
    fn a_git_that_could_not_be_started_is_asked_again_and_its_own_answer_is_kept() {
        let missing = || Command::new(std::env::temp_dir().join("agora-no-git-here/git"));
        let known = std::sync::OnceLock::new();
        assert!(!config_env_answer(&known, missing, None));
        assert_eq!(known.get(), None);
        assert!(config_env_answer(&known, raw_git, None));
        assert!(
            config_env_answer(&known, missing, None),
            "git's answer is kept"
        );
        // A git too old for it ends with 1 ("no such key"), and that is kept too.
        let old = || {
            let mut c = raw_git();
            c.args(["-c", "alias.old=!exit 1 #", "old"]);
            c
        };
        let known = std::sync::OnceLock::new();
        assert!(!config_env_answer(&known, old, None));
        assert_eq!(known.get(), Some(&false));
    }

    #[test]
    fn the_nodes_git_runs_no_program_a_repository_plants() {
        let r = Repo::new(None);
        let mark = |n: &str| r.dir.join(format!("ran-{n}"));
        let touch = |n: &str| {
            format!(
                "sh -c 'touch \"{}\"; cat \"$0\" 2>/dev/null' ",
                mark(n).display()
            )
        };
        r.git(&["config", "core.fsmonitor", &touch("fsmonitor")]);
        r.git(&["config", "diff.external", &touch("external")]);
        r.git(&["config", "diff.conv.textconv", &touch("textconv")]);
        // A clean filter runs when git hashes a changed tracked file (status, diff); a `=` in the name defeats `-c name=`.
        r.git(&["config", "filter.a=b.clean", &touch("clean")]);
        fs::write(r.dir.join(".gitattributes"), "*.txt diff=conv filter=a=b\n")
            .expect("attributes");
        let hook = r.dir.join(".git/hooks/post-checkout");
        fs::write(
            &hook,
            format!("#!/bin/sh\ntouch \"{}\"\n", mark("hook").display()),
        )
        .expect("hook");
        let _ = Command::new("chmod").arg("+x").arg(&hook).status();
        fs::write(r.dir.join("a.txt"), "two\n").expect("change");
        let planted = ["fsmonitor", "external", "textconv", "hook", "clean"];

        // Plain git, as an unhardened node would run it: which plants work on this system.
        let plain = |args: &[&str]| {
            let _ = raw_git().arg("-C").arg(&r.dir).args(args).output();
        };
        plain(&["status", "--porcelain"]);
        plain(&["diff", "HEAD"]);
        plain(&[
            "worktree",
            "add",
            "-q",
            "-b",
            "plain-wt",
            "--",
            "../plain-wt-probe",
        ]);
        let effective: Vec<&str> = planted
            .iter()
            .copied()
            .filter(|n| mark(n).exists())
            .collect();
        assert!(
            effective.contains(&"fsmonitor") && effective.contains(&"clean"),
            "the plant itself did not work: {effective:?}"
        );
        for n in planted {
            let _ = fs::remove_file(mark(n));
        }

        // The node's git.
        status(&r.dir).expect("status");
        diff(&r.dir, None).expect("diff");
        let wt = r.dir.with_file_name(format!(
            "{}-hardened-wt",
            r.dir.file_name().expect("name").to_string_lossy()
        ));
        create_worktree(&r.dir, &wt, "hardened-wt", None).expect("worktree");
        log(&r.dir, 5).expect("log");
        for n in &effective {
            assert!(!mark(n).exists(), "the node's git ran the planted {n}");
        }
        let _ = fs::remove_dir_all(wt);
        let _ = fs::remove_dir_all(r.dir.with_file_name("plain-wt-probe"));
    }

    /// The agent's own git in `dir` (plain, unconfined, following whatever the worktree's links say), with an identity; its output.
    fn agent_git(dir: &Path, args: &[&str]) -> String {
        let out = raw_git()
            .arg("-C")
            .arg(dir)
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@example.com",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "protocol.file.allow=always",
            ])
            .args(args)
            .output()
            .expect("git");
        assert!(out.status.success(), "git {args:?}: {out:?}");
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    /// A worktree whose admin folder's `commondir` names another bare repository (T8b: the agent may write its admin folder and the
    /// shared object store). That repository sits inside the admin folder and shares the real objects. Its branches are `refs`, and with
    /// `mark` its config defines a clean filter `probe` that touches `mark`. Returns its path.
    fn common_dir_elsewhere(
        admin: &Path,
        common: &Path,
        refs: &[(&str, &str)],
        mark: Option<&Path>,
    ) -> PathBuf {
        // `git_dirs` answers canonical paths, verbatim (`\\?\C:\...`) on Windows, which git cannot use.
        let (admin, common) = (plain(admin.to_path_buf()), plain(common.to_path_buf()));
        let other = admin.join("other.git");
        let ok = raw_git()
            .args(["init", "-q", "--bare"])
            .arg(&other)
            .status()
            .expect("init")
            .success();
        assert!(ok);
        let objects = common
            .join("objects")
            .display()
            .to_string()
            .replace('\\', "/");
        fs::write(
            other.join("objects/info/alternates"),
            format!("{objects}\n"),
        )
        .expect("alternates");
        for (branch, oid) in refs {
            fs::write(other.join("refs/heads").join(branch), format!("{oid}\n")).expect("ref");
        }
        if let Some(mark) = mark {
            let set = raw_git()
                .arg("--git-dir")
                .arg(&other)
                .args(["config", "filter.probe.clean"])
                .arg(format!("sh -c 'touch \"{}\"; cat'", mark.display()))
                .status()
                .expect("config")
                .success();
            assert!(set);
        }
        fs::write(admin.join("commondir"), format!("{}\n", other.display())).expect("commondir");
        other
    }

    /// The same contents with a newer modification time, so the next `status` hashes the file again (through its clean filter).
    fn restat(file: &Path) {
        std::thread::sleep(std::time::Duration::from_millis(1100));
        let text = fs::read(file).expect("read");
        fs::write(file, text).expect("write");
    }

    /// T8b: removing a worktree runs no filter driver from a config its admin folder's `commondir` was pointed at; the node's own
    /// checks decide, on the links it recorded.
    #[test]
    fn removing_a_worktree_runs_no_filter_from_a_common_dir_its_agent_named() {
        removal_with_a_moved_common_dir("links-rm", true);
    }

    /// The same with no record of the worktree (a restarted node): the moved link makes the node's checks refuse.
    #[test]
    fn removing_an_unrecorded_worktree_runs_no_filter_from_a_common_dir_its_agent_named() {
        removal_with_a_moved_common_dir("links-rm-unrec", false);
    }

    fn removal_with_a_moved_common_dir(name: &str, recorded: bool) {
        let r = Repo::new(None);
        let wt = r.wt(name);
        create_worktree(&r.dir, &wt, name, None).expect("worktree");
        if !recorded {
            forget_made_worktree(&wt);
        }
        let (admin, common) = crate::sandbox::git_dirs(&wt).expect("verified");
        // The agent's own commit, kept on a second branch too, so nothing on its branch is unmerged.
        fs::write(wt.join(".gitattributes"), "a.txt filter=probe\n").expect("attributes");
        agent_git(&wt, &["add", "-A"]);
        agent_git(&wt, &["commit", "-q", "-m", "attributes"]);
        agent_git(&wt, &["branch", &format!("{name}-kept")]);
        let tip = agent_git(&wt, &["rev-parse", "HEAD"]);
        let mark = r.wt(&format!("{name}-ran"));
        common_dir_elsewhere(&admin, &common, &[(name, &tip)], Some(&mark));
        restat(&wt.join("a.txt"));
        // Control: git that follows the admin folder's links runs the filter.
        let _ = raw_git()
            .env("GIT_OPTIONAL_LOCKS", "0")
            .arg("-C")
            .arg(&wt)
            .args(["status", "--porcelain"])
            .output();
        assert!(mark.exists(), "the plant itself did not work");
        fs::remove_file(&mark).expect("reset");
        restat(&wt.join("a.txt"));

        let removed = remove_worktree(&r.dir, &wt, false);
        assert!(!mark.exists(), "the node's removal ran the filter");
        if recorded {
            assert_eq!(removed, Ok(()));
            assert!(!wt.exists(), "not removed");
        } else {
            assert!(
                matches!(removed, Err(GitError::LinksMoved(_))),
                "{removed:?}"
            );
        }
        let _ = fs::remove_file(&mark);
        let _ = remove_worktree(&r.dir, &wt, true);
        let _ = fs::remove_dir_all(&wt);
    }

    /// T8b: once a worktree's `commondir` names another repository, the node's reads there are refused rather than answered from
    /// refs it did not record; a worktree the node made keeps the identity it was made with, and one it has no record of is refused.
    #[test]
    fn the_nodes_reads_refuse_a_worktree_whose_common_dir_link_moved() {
        let r = Repo::new(Some("https://example.com/links.git"));
        let checkout = discover_checkout(&r.dir).expect("checkout").project;
        let wt = r.wt("links-read");
        create_worktree(&r.dir, &wt, "links-read", None).expect("worktree");
        let (admin, common) = crate::sandbox::git_dirs(&wt).expect("verified");
        status(&wt).expect("status before");
        // A root commit of the agent's own, in the shared object store it may write, named by the other repository's branch.
        let tree = agent_git(&wt, &["rev-parse", "HEAD^{tree}"]);
        let other = agent_git(&wt, &["commit-tree", &tree, "-m", "another root"]);
        common_dir_elsewhere(&admin, &common, &[("links-read", &other)], None);
        // Control: plain git now reads the other branch.
        assert_eq!(agent_git(&wt, &["rev-parse", "HEAD"]), other);

        assert!(status(&wt).is_err(), "status answered: {:?}", status(&wt));
        assert!(log(&wt, 5).is_err(), "log answered");
        assert!(diff(&wt, None).is_err(), "diff answered");
        assert_eq!(
            discover_checkout(&wt).map(|c| c.project),
            Ok(checkout.clone())
        );
        // With no record of it (a restarted node), the identity is not read from the other repository either.
        let work = agora_platform::canonicalize_plain(&wt).expect("wt");
        made().retain(|m| m.work != work);
        assert!(
            discover_checkout(&wt).is_err(),
            "identity answered: {:?}",
            discover_checkout(&wt)
        );
        assert!(status(&wt).is_err(), "status answered with no record");
        let _ = remove_worktree(&r.dir, &wt, true);
        let _ = fs::remove_dir_all(&wt);
    }

    /// The project of a worktree the node made is the one of the checkout it was made from, not one its agent gives it by moving its
    /// branch to a root commit of its own or changing the shared remote.
    #[test]
    fn a_node_made_worktree_keeps_the_identity_of_its_checkout() {
        let r = Repo::new(Some("https://example.com/identity.git"));
        let checkout = discover_checkout(&r.dir).expect("checkout").project;
        let wt = r.wt("identity");
        create_worktree(&r.dir, &wt, "identity", None).expect("worktree");
        let tree = agent_git(&wt, &["rev-parse", "HEAD^{tree}"]);
        let other = agent_git(&wt, &["commit-tree", &tree, "-m", "another root"]);
        agent_git(&wt, &["update-ref", "refs/heads/identity", &other]);
        agent_git(
            &wt,
            &[
                "config",
                "remote.origin.url",
                "https://example.com/other.git",
            ],
        );
        // Control: read from the worktree's HEAD, the root is now the agent's.
        assert_eq!(
            agent_git(&wt, &["rev-list", "--max-parents=0", "HEAD"]),
            other
        );

        let found = discover_checkout(&wt).expect("worktree");
        assert_eq!(found.project, checkout);
        assert_eq!(
            found.root,
            agora_platform::canonicalize_plain(&wt).expect("wt")
        );
        fs::create_dir_all(wt.join("inner")).expect("inner");
        assert_eq!(
            discover_checkout(&wt.join("inner")).map(|c| c.project),
            Ok(checkout)
        );
        let _ = remove_worktree(&r.dir, &wt, true);
        let _ = fs::remove_dir_all(&wt);
    }

    /// The node removes a worktree with `--force` after its own checks, so it refuses one with a checked-out submodule itself, as git
    /// would without `--force`: edits inside the submodule are not seen by its `status` (`SUBMODULE_COMMITS_ONLY`).
    #[test]
    fn a_worktree_with_a_checked_out_submodule_is_removed_only_when_forced() {
        let sub = Repo::new(None);
        let r = Repo::new(None);
        agent_git(
            &r.dir,
            &[
                "submodule",
                "-q",
                "add",
                "--",
                &sub.dir.display().to_string(),
                "sub",
            ],
        );
        agent_git(&r.dir, &["commit", "-q", "-m", "submodule"]);
        let wt = r.wt("with-sub");
        create_worktree(&r.dir, &wt, "with-sub", None).expect("worktree");
        agent_git(&wt, &["submodule", "-q", "update", "--init"]);
        assert_eq!(
            remove_worktree(&r.dir, &wt, false),
            Err(GitError::Dirty(wt.clone()))
        );
        assert!(wt.join("sub").join("a.txt").exists(), "removed");
        remove_worktree(&r.dir, &wt, true).expect("forced");
        assert!(!wt.exists());
        let _ = fs::remove_dir_all(&wt);
    }

    /// A `commondir` longer than a git link file can be is refused unread, even when its first line names the real shared folder.
    #[test]
    fn a_commondir_longer_than_a_link_file_is_refused_unread() {
        let r = Repo::new(None);
        let wt = r.wt("links-long");
        create_worktree(&r.dir, &wt, "links-long", None).expect("worktree");
        let (admin, common) = crate::sandbox::git_dirs(&wt).expect("verified");
        let cd = admin.join("commondir");
        let orig = fs::read(&cd).expect("commondir");
        let mut padded = orig.clone();
        padded.extend(std::iter::repeat_n(b'\n', 8192));
        fs::write(&cd, &padded).expect("padded");
        assert!(!links_hold(&admin, &common), "a padded commondir held");
        assert!(matches!(status(&wt), Err(GitError::LinksMoved(_))));
        fs::write(&cd, &orig).expect("reset");
        status(&wt).expect("status once put back");
        let _ = remove_worktree(&r.dir, &wt, true);
        let _ = fs::remove_dir_all(&wt);
    }

    /// A huge sparse `commondir` (no disk used) is refused without being read. Unix only: NTFS does not make a file sparse unless
    /// asked, so the same length would be allocated there.
    #[cfg(unix)]
    #[test]
    fn a_huge_sparse_commondir_is_refused_unread() {
        let r = Repo::new(None);
        let wt = r.wt("links-sparse");
        create_worktree(&r.dir, &wt, "links-sparse", None).expect("worktree");
        let (admin, common) = crate::sandbox::git_dirs(&wt).expect("verified");
        let cd = admin.join("commondir");
        let orig = fs::read(&cd).expect("commondir");
        fs::OpenOptions::new()
            .write(true)
            .open(&cd)
            .expect("open")
            .set_len(1 << 36)
            .expect("sparse");
        let started = std::time::Instant::now();
        assert!(!links_hold(&admin, &common), "a sparse commondir held");
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
        fs::remove_file(&cd).expect("unlink");
        fs::write(&cd, &orig).expect("reset");
        let _ = remove_worktree(&r.dir, &wt, true);
        let _ = fs::remove_dir_all(&wt);
    }

    /// The link check never waits on a FIFO put where `commondir` was, however the swap and the check interleave.
    #[test]
    fn the_link_check_never_waits_on_a_fifo_swapped_in() {
        use std::sync::atomic::AtomicBool;
        use std::sync::Arc;
        let r = Repo::new(None);
        let wt = r.wt("links-fifo");
        create_worktree(&r.dir, &wt, "links-fifo", None).expect("worktree");
        let (admin, common) = crate::sandbox::git_dirs(&wt).expect("verified");
        let cd = admin.join("commondir");
        let orig = fs::read(&cd).expect("commondir");
        let fifo = admin.join("fifo-probe");
        // No FIFOs on this system. Git for Windows' `mkfifo` succeeds but writes a `fifo-probe.lnk` shortcut that the system's own
        // calls never see as `fifo-probe`, so there the swap below never happened and the test only spun.
        if !Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .is_ok_and(|s| s.success())
            || fs::symlink_metadata(&fifo).is_err()
        {
            let _ = fs::remove_file(admin.join("fifo-probe.lnk"));
            let _ = remove_worktree(&r.dir, &wt, true);
            let _ = fs::remove_dir_all(&wt);
            return;
        }
        let _ = fs::remove_file(&fifo);
        let stop = Arc::new(AtomicBool::new(false));
        let (a, o, s) = (admin.clone(), orig.clone(), stop.clone());
        // Swaps `commondir` between the plain file and a FIFO until told to stop.
        let swapper = std::thread::spawn(move || {
            while !s.load(Ordering::Relaxed) {
                let f = a.join("plain-probe");
                fs::write(&f, &o).expect("plain");
                fs::rename(&f, a.join("commondir")).expect("rename");
                let p = a.join("fifo-probe");
                let _ = fs::remove_file(&p);
                if Command::new("mkfifo")
                    .arg(&p)
                    .status()
                    .is_ok_and(|s| s.success())
                {
                    fs::rename(&p, a.join("commondir")).expect("rename");
                }
            }
        });
        let done = Arc::new(AtomicU32::new(0));
        let (a, c, d, s) = (admin.clone(), common.clone(), done.clone(), stop.clone());
        let checker = std::thread::spawn(move || {
            while !s.load(Ordering::Relaxed) {
                let _ = links_hold(&a, &c);
                d.fetch_add(1, Ordering::Relaxed);
            }
        });
        let mut last = 0;
        let mut stuck = false;
        for _ in 0..12 {
            std::thread::sleep(std::time::Duration::from_millis(250));
            // A wait on a FIFO never ends; a loaded machine can let the checker stand still for longer than one look.
            let patience = std::time::Instant::now() + std::time::Duration::from_secs(10);
            let mut now = done.load(Ordering::Relaxed);
            while now == last && std::time::Instant::now() < patience {
                std::thread::sleep(std::time::Duration::from_millis(20));
                now = done.load(Ordering::Relaxed);
            }
            if now == last {
                stuck = true;
                break;
            }
            last = now;
        }
        stop.store(true, Ordering::Relaxed);
        swapper.join().expect("swapper");
        // A check that waits on the FIFO is let go: opened for reading and writing, which never waits, it has a writer, which closes.
        let _ = fs::OpenOptions::new().read(true).write(true).open(&cd);
        // One stuck on a FIFO that was renamed away cannot be reached: left behind, the test fails below.
        if !stuck {
            checker.join().expect("checker");
        }
        let _ = fs::remove_file(&cd);
        fs::write(&cd, &orig).expect("reset");
        assert!(!stuck, "the link check waited on a FIFO");
        assert!(last > 0);
        let _ = remove_worktree(&r.dir, &wt, true);
        let _ = fs::remove_dir_all(&wt);
    }

    /// G019: the index copies a killed node left are removed at the next start; a live process's copy, this process's own, a name
    /// that is not exactly a copy's, a folder and a link named like a copy (and what it points to) are kept.
    #[test]
    fn a_dead_processs_index_copies_are_swept_and_nothing_else() {
        let r = Repo::new(None);
        let data = r.wt("sweep");
        fs::create_dir_all(&data).expect("data");
        // Twenty minutes on: past the settle time, before the age that removes a copy whatever its process.
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(20 * 60);
        // No process has this id: above every system's largest.
        let dead = 99_999_999u32;
        let own = std::process::id();
        let file = |name: &str| {
            fs::write(data.join(name), b"index").expect("write");
            name.to_string()
        };
        let gone = [
            file(&format!("git-index-{dead}-0")),
            file(&format!("git-index-{dead}-17")),
            file(&format!("git-index-{dead}-17.lock")),
        ];
        let kept = [
            file(&format!("git-index-{own}-3")),
            file(&format!("git-index-{dead}")),
            file(&format!("git-index-{dead}-1-2")),
            file(&format!("git-index-x{dead}-1")),
            file(&format!("git-index-{dead}-")),
            file("git-index--1"),
            file("trusted-devices"),
        ];
        fs::create_dir_all(data.join(format!("git-index-{dead}-5"))).expect("folder");
        // A live process's copy (Unix: a child that sleeps) and a link named like a dead process's copy, pointing outside.
        #[cfg(unix)]
        let (mut child, live, outside) = {
            let child = Command::new("sleep").arg("30").spawn().expect("sleep");
            let live = file(&format!("git-index-{}-0", child.id()));
            let outside = r.wt("outside-target");
            fs::write(&outside, b"not the node's").expect("target");
            std::os::unix::fs::symlink(&outside, data.join(format!("git-index-{dead}-9")))
                .expect("link");
            (child, live, outside)
        };
        assert_eq!(sweep_index_copies_at(&data, later), gone.len());
        for name in &gone {
            assert!(!data.join(name).exists(), "{name} removed");
        }
        for name in &kept {
            assert!(data.join(name).exists(), "{name} kept");
        }
        assert!(
            data.join(format!("git-index-{dead}-5")).is_dir(),
            "a folder is kept"
        );
        #[cfg(unix)]
        {
            assert!(data.join(&live).exists(), "a live process's copy is kept");
            assert!(outside.exists(), "the link's target is untouched");
            assert!(
                data.join(format!("git-index-{dead}-9"))
                    .symlink_metadata()
                    .is_ok(),
                "the link is kept"
            );
        }
        // Nothing left to remove while the child lives; a missing folder is no error.
        assert_eq!(sweep_index_copies_at(&data, later), 0);
        assert_eq!(sweep_index_copies(&data.join("missing")), 0);
        #[cfg(unix)]
        {
            let _ = child.kill();
            let _ = child.wait();
            // Once that process is gone, its copy is a leftover too.
            assert_eq!(sweep_index_copies_at(&data, later), 1);
            let _ = fs::remove_file(&outside);
        }
        let _ = fs::remove_dir_all(&data);
    }

    /// The age rule: a fresh copy of a gone process is kept (a listing may be running in another PID namespace, where its id means
    /// nothing here), one past ten minutes is removed, one past an hour is removed whatever its id (a live process, this one), and a
    /// time in the future counts as fresh.
    #[test]
    fn an_index_copys_age_decides_with_its_process() {
        let r = Repo::new(None);
        let data = r.wt("sweep-age");
        fs::create_dir_all(&data).expect("data");
        let now = std::time::SystemTime::now();
        let minutes = |m: u64| std::time::Duration::from_secs(m * 60);
        let copy = |name: &str, at: std::time::SystemTime| {
            let path = data.join(name);
            fs::write(&path, b"index").expect("write");
            fs::File::options()
                .write(true)
                .open(&path)
                .expect("open")
                .set_modified(at)
                .expect("set the time");
            path
        };
        let dead = 99_999_999u32;
        let own = std::process::id();
        let fresh_dead = copy(&format!("git-index-{dead}-1"), now - minutes(5));
        let settled_dead = copy(&format!("git-index-{dead}-2"), now - minutes(11));
        let old_own = copy(&format!("git-index-{own}-3"), now - minutes(61));
        let settled_own = copy(&format!("git-index-{own}-4"), now - minutes(30));
        let future_dead = copy(&format!("git-index-{dead}-5"), now + minutes(120));
        assert_eq!(sweep_index_copies_at(&data, now), 2);
        assert!(
            fresh_dead.exists(),
            "a fresh copy is kept, its process gone or not"
        );
        assert!(
            !settled_dead.exists(),
            "a gone process's copy past ten minutes is removed"
        );
        assert!(
            !old_own.exists(),
            "past an hour, whatever its process id says"
        );
        assert!(
            settled_own.exists(),
            "a live process's copy under an hour is kept"
        );
        assert!(future_dead.exists(), "a time in the future counts as fresh");
        let _ = fs::remove_dir_all(&data);
    }

    /// ADR-0156 decision 9 (t-3205 S4): a checkpoint's refs are reachable only when the checkout holds each commit and the branch,
    /// locally or as a remote's; the first missing one is named, and an object that is not a commit does not count.
    #[test]
    fn a_checkpoint_is_reachable_only_with_every_commit_and_its_branch() {
        let r = Repo::new(None);
        fs::write(r.dir.join("a.txt"), "two\n").expect("write");
        r.commit("two");
        let head = r.git(&["rev-parse", "HEAD"]).trim().to_owned();
        let blob = r.git(&["rev-parse", "HEAD:a.txt"]).trim().to_owned();
        let absent = "0123456789abcdef0123456789abcdef01234567".to_string();
        let reach = |commits: &[String], branch: &str| {
            checkpoint_reach(&r.dir, commits, branch).expect("reach")
        };
        assert_eq!(
            reach(std::slice::from_ref(&head), "main"),
            CheckpointReach::Reachable
        );
        assert_eq!(
            reach(&[head.clone(), absent.clone()], ""),
            CheckpointReach::Missing(absent.clone())
        );
        assert_eq!(
            reach(std::slice::from_ref(&blob), ""),
            CheckpointReach::Missing(blob.clone()),
            "a blob is not a commit"
        );
        assert_eq!(
            reach(std::slice::from_ref(&head), "gone"),
            CheckpointReach::Missing("gone".into())
        );
        // A branch only a remote has counts once the checkout holds the remote's ref.
        r.git(&["update-ref", "refs/remotes/origin/pushed", &head]);
        assert_eq!(
            reach(&[], "pushed"),
            CheckpointReach::Missing("pushed".into()),
            "only under a remote the checkout names"
        );
        r.git(&["remote", "add", "origin", "https://example.invalid/x.git"]);
        assert_eq!(reach(&[], "pushed"), CheckpointReach::Reachable);
        assert_eq!(
            reach(&[], "origin/pushed"),
            CheckpointReach::Missing("origin/pushed".into()),
            "no remote is named twice"
        );
        // A name the writer would have refused never reaches git.
        for (commits, branch) in [
            (vec![head[..12].to_owned()], ""),
            (vec![], "-delete"),
            (vec![], "a..b"),
            (vec![], "HEAD@{1}"),
        ] {
            assert!(
                matches!(reach(&commits, branch), CheckpointReach::Missing(_)),
                "{commits:?} {branch}"
            );
        }
    }

    /// t-14213: a look asks Git once for every commit and the branch, not once each (each start took seconds on a loaded Windows
    /// machine); a branch only a remote has costs two more (`git remote`, then its refs), never one per remote.
    #[test]
    fn a_checkpoints_look_starts_git_once_for_all_it_names() {
        let r = Repo::new(None);
        let mut commits = Vec::new();
        for i in 0..agora_core::task_transfer::MAX_COMMITS {
            fs::write(r.dir.join("a.txt"), format!("{i}\n")).expect("write");
            r.commit(&format!("c{i}"));
            commits.push(r.git(&["rev-parse", "HEAD"]).trim().to_owned());
        }
        let starts = |commits: &[String], branch: &str| {
            let before = GIT_STARTS.with(|n| n.get());
            let minute = std::time::Duration::from_secs(60);
            let reach = checkpoint_reach_at(&r.dir, commits, branch, None, minute).expect("reach");
            (reach, GIT_STARTS.with(|n| n.get()) - before)
        };
        assert_eq!(starts(&commits, "main"), (CheckpointReach::Reachable, 1));
        let absent = "0123456789abcdef0123456789abcdef01234567".to_string();
        let mut with_absent = commits.clone();
        with_absent[7] = absent.clone();
        assert_eq!(
            starts(&with_absent, "main"),
            (CheckpointReach::Missing(absent), 1)
        );
        let head = commits.last().expect("a commit").clone();
        for remote in ["a", "b", "c", "origin"] {
            r.git(&["remote", "add", remote, "https://example.invalid/x.git"]);
        }
        r.git(&["update-ref", "refs/remotes/origin/pushed", &head]);
        assert_eq!(starts(&commits, "pushed"), (CheckpointReach::Reachable, 3));
        assert_eq!(
            starts(&commits, "gone"),
            (CheckpointReach::Missing("gone".into()), 3)
        );
    }

    /// A diff asks Git about the repository's filters once for its two commands (the tracked diff and the list of new files), as
    /// the status does: each start costs time on Windows, and the window asks for the diff each time a followed agent's changes move.
    #[test]
    fn a_diff_asks_about_filters_once_for_its_two_commands() {
        let r = Repo::new(None);
        fs::write(r.dir.join("a.txt"), "first\n").expect("write");
        r.commit("first");
        fs::write(r.dir.join("a.txt"), "second\n").expect("write");
        fs::write(r.dir.join("new.txt"), "new\n").expect("write");
        let before = GIT_STARTS.with(|n| n.get());
        let (text, _, timed_out) = diff_unchecked(&r.dir, None, false, None, None).expect("diff");
        let starts = GIT_STARTS.with(|n| n.get()) - before;
        assert!(
            text.contains("+second") && text.contains("new.txt"),
            "{text}"
        );
        assert!(!timed_out);
        assert_eq!(starts, 3, "filters, diff, ls-files");
    }

    /// t-14213: the one Git start of a look never fetches what a partial clone lacks: a commit only its promisor remote has stays
    /// missing, and the remote's upload program never runs (as F2766 for the diff).
    #[test]
    fn a_checkpoints_look_never_fetches_from_a_promisor_remote() {
        let r = Repo::new(None);
        fs::write(r.dir.join("a.txt"), "promisor\n").expect("write");
        r.commit("promisor");
        let head = r.git(&["rev-parse", "HEAD"]).trim().to_owned();
        let absent = "0123456789abcdef0123456789abcdef01234567".to_string();
        let marker = r.dir.join("pwned-t14213");
        let cfg_path = r.dir.join(".git/config");
        let mut cfg = fs::read_to_string(&cfg_path).expect("test setup");
        cfg.push_str(&format!(
            "\n[core]\n\trepositoryformatversion = 1\n[extensions]\n\tpartialClone = origin\n[remote \"origin\"]\n\turl = .\n\tpromisor = true\n\tuploadpack = touch {}\n",
            // Forward slashes: a backslash in a config value is an escape, and `\U` would make every git here fail (so pass for
            // the wrong reason) on Windows.
            marker.display().to_string().replace('\\', "/")
        ));
        fs::write(&cfg_path, cfg).expect("test setup");
        assert_eq!(
            // Not about the deadline: a minute, as for the fetch's tests (t-10871), so a loaded machine's slow starts do not answer.
            checkpoint_reach_at(
                &r.dir,
                &[head, absent.clone()],
                "main",
                None,
                std::time::Duration::from_secs(60)
            )
            .expect("reach"),
            CheckpointReach::Missing(absent)
        );
        assert!(!marker.exists(), "the look must never lazily fetch");
    }

    #[test]
    fn exclude_locally_never_follows_a_link_or_hard_link() {
        let plain = Repo::new(None);
        exclude_locally(&plain.dir, Path::new(".claude/CLAUDE.md"));
        exclude_locally(&plain.dir, Path::new(".claude/CLAUDE.md"));
        let content = fs::read_to_string(plain.dir.join(".git/info/exclude")).expect("exclude");
        assert_eq!(
            content
                .lines()
                .filter(|l| *l == "/.claude/CLAUDE.md")
                .count(),
            1
        );

        // Hard-linked `.git/info/exclude` to an external canary file: never written through.
        let hard = Repo::new(None);
        let canary = hard.dir.join("canary.txt");
        fs::write(&canary, "keep\n").expect("write canary");
        let exclude = hard.dir.join(".git/info/exclude");
        let _ = fs::remove_file(&exclude);
        fs::create_dir_all(exclude.parent().expect("info")).expect("mkdir info");
        fs::hard_link(&canary, &exclude).expect("hard_link");
        exclude_locally(&hard.dir, Path::new(".claude/CLAUDE.md"));
        assert_eq!(fs::read_to_string(&canary).expect("canary"), "keep\n");

        // Linked `.git/info` directory (junction on Windows, symlink on Unix): never followed.
        let linked = Repo::new(None);
        let outside = linked.dir.join("outside");
        fs::create_dir_all(&outside).expect("mkdir outside");
        let outside_exclude = outside.join("exclude");
        fs::write(&outside_exclude, "sentinel\n").expect("write sentinel");
        let info = linked.dir.join(".git").join("info");
        if info.exists() {
            fs::remove_dir_all(&info).expect("rm info");
        }
        agora_platform::link_dir(&outside, &info).expect("link info");
        exclude_locally(&linked.dir, Path::new(".claude/CLAUDE.md"));
        assert_eq!(
            fs::read_to_string(&outside_exclude).expect("outside exclude"),
            "sentinel\n"
        );

        // A linked worktree: the line lands in the common dir's `info/exclude`, where git reads it.
        let main = Repo::new(None);
        let work = main.wt("excl");
        main.git(&[
            "worktree",
            "add",
            "--quiet",
            "-b",
            "excl",
            &work.to_string_lossy(),
        ]);
        exclude_locally(&work, Path::new(".claude/CLAUDE.md"));
        let common =
            fs::read_to_string(main.dir.join(".git/info/exclude")).expect("common exclude");
        assert!(
            common.lines().any(|l| l == "/.claude/CLAUDE.md"),
            "{common}"
        );
    }

    #[test]
    fn promisor_lazy_fetch_cannot_execute_uploadpack_f2766() {
        let r = Repo::new(None);
        fs::write(r.dir.join("a.txt"), "hello\n").expect("test setup");
        r.git(&["add", "a.txt"]);
        r.git(&["commit", "-q", "-m", "init"]);
        let blob_oid = r.git(&["rev-parse", "HEAD:a.txt"]);
        let blob_oid = blob_oid.trim();
        let obj = r
            .dir
            .join(".git/objects")
            .join(&blob_oid[..2])
            .join(&blob_oid[2..]);
        fs::remove_file(&obj).expect("test setup");
        fs::write(r.dir.join("a.txt"), "changed\n").expect("test setup");

        let marker = r.dir.join("pwned-f2766");
        let cfg_path = r.dir.join(".git/config");
        let mut cfg = fs::read_to_string(&cfg_path).expect("test setup");
        cfg.push_str(&format!(
            "\n[core]\n\trepositoryformatversion = 1\n[extensions]\n\tpartialClone = origin\n[remote \"origin\"]\n\turl = .\n\tpromisor = true\n\tuploadpack = touch {}\n",
            // Forward slashes: a backslash in a config value is an escape, and `\U` would make every git here fail (so pass for
            // the wrong reason) on Windows.
            marker.display().to_string().replace('\\', "/")
        ));
        fs::write(&cfg_path, cfg).expect("test setup");

        let _ = diff(&r.dir, None);
        assert!(
            !marker.exists(),
            "GIT_NO_LAZY_FETCH=1 must prevent promisor lazy-fetch execution"
        );
    }

    #[test]
    fn worktree_symlink_admin_or_worktrees_dir_cannot_escape_f2767() {
        let r = Repo::new(None);
        fs::write(r.dir.join("a.txt"), "hello\n").expect("test setup");
        r.git(&["add", "a.txt"]);
        r.git(&["commit", "-q", "-m", "init"]);

        let outside = r.extra_dir("outside-f2767");
        fs::write(outside.join("commondir"), "KEEP_ME\n").expect("test setup");

        let wt = r.wt("wt-f2767");
        create_worktree(&r.dir, &wt, "b-f2767", None).expect("test setup");
        let admin = r
            .dir
            .join(".git/worktrees")
            .join(wt.file_name().expect("test setup"));
        fs::remove_dir_all(&admin).expect("test setup");
        agora_platform::link_dir(&outside, &admin).expect("test setup");

        let _ = remove_worktree(&r.dir, &wt, true);
        assert_eq!(
            fs::read_to_string(outside.join("commondir")).expect("test setup"),
            "KEEP_ME\n"
        );

        let r2 = Repo::new(None);
        fs::write(r2.dir.join("a.txt"), "hello\n").expect("test setup");
        r2.git(&["add", "a.txt"]);
        r2.git(&["commit", "-q", "-m", "init"]);
        let outside2 = r2.extra_dir("outside2-f2767");
        agora_platform::link_dir(&outside2, &r2.dir.join(".git/worktrees")).expect("test setup");
        assert!(create_worktree(&r2.dir, &r2.wt("wt2"), "b2-f2767", None).is_err());
    }

    #[test]
    fn changed_paths_rejects_parent_traversal_and_symlink_parents_f2768() {
        let r = Repo::new(None);
        let sub = r.dir.join("sub");
        fs::create_dir_all(&sub).expect("test setup");
        fs::write(sub.join("in.txt"), "ok\n").expect("test setup");
        r.git(&["add", "sub/in.txt"]);
        r.git(&["commit", "-q", "-m", "init"]);
        fs::write(r.dir.join("secret.bin"), b"top-secret\0bytes").expect("test setup");
        fs::write(sub.join("inside.txt"), "inside\n").expect("test setup");

        assert!(changed_paths(&sub, Some("..")).is_err());
        assert!(changed_paths(&sub, Some("../secret.bin")).is_err());
        let (files, _) = changed_paths(&sub, None).expect("test setup");
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, b"inside.txt");
    }
}
