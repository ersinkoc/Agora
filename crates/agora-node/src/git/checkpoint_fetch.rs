//! ADR-0156 slice 3 (t-3205 S4b, agora-ac P4): a transfer's target fetches the holder's checkpoint its checkout lacks, only under the
//! machine's own policy `task.checkpoint_fetch = on` (off by default, ADR-0156 note 3).
//!
//! The node runs network Git in a private repository. It publishes only the resulting objects and private refs to the checkout.
//! - it runs only after the read-only look ([`super::checkpoint_reach`]) found something missing, within a bound per project
//!   ([`CheckpointFetch`]), and a failed or refused fetch leaves the look's answer: not reachable, with no retry;
//! - it is refused when the checkout's own config (the repository's or the worktree's, which an agent may write) sets a key that runs a
//!   program or changes where or how git connects ([`RUNS_PROGRAMS`]). The fetch reads a private config derived from the checked
//!   copy and the person's own global and system settings;
//! - the remote is one remote of the checkout (the branch's configured remote, else the only remote), whose URL the fetch reaches
//!   through a remote of its own, defined only on its command line with a random name ([`remote_env`]): no `remote.<name>.*` or
//!   `remote.<url>.*` key and no `url.<base>.insteadOf` rule of the checkout applies, even one written after the check; the person's own
//!   rewrite rules the node applies itself ([`rewritten`]). A `remote.<url>.*` key set before the check still refuses the fetch, and the
//!   fetch names its own upload program (`--upload-pack`) and maps no refs beyond its refspecs (`--refmap=`) (t-3596 F2). The URL holds
//!   a `/`, so no legacy `.git/remotes/<url>` or `.git/branches/<url>` file applies either (git reads those only for a name without
//!   one);
//! - ssh runs as the person set it outside the checkout (`GIT_SSH_COMMAND`, which wins over any config), so a `core.sshCommand` an agent
//!   writes after the check is never run (t-3596);
//! - credential helpers are the person's alone: the fetch empties git's helper list and adds back only the helpers set outside the
//!   checkout, so a `credential.helper` an agent writes after the check is never run on a server's 401; and no
//!   `core.alternateRefsCommand` runs (blanked on the command line), even when the checkout has alternates (t-3596 F1);
//! - only `https` and `ssh` connect (`GIT_ALLOW_PROTOCOL`, which overrides every `protocol.*` setting): no `file`, no `ext::`, no
//!   remote helper;
//! - no tags, no submodules, no hooks ([`super::HARDENED`]), no automatic maintenance, no `FETCH_HEAD`, no prompt (no terminal, no
//!   askpass), and one deadline ([`agora_platform::GIT_FETCH_DEADLINE`]: 3 s, 10 s on Windows, where each Git start costs far more)
//!   that stops the whole process tree (ssh included); a fetch that ran out of time says so to the person, not what is missing;
//! - the branch goes only into `refs/agora/checkpoint/<task in hex>/branch` (and a branch-less checkpoint's commits into `.../commit-<n>`),
//!   so the person's refs never move.

use super::{checkpoint_reach_at, CheckpointReach, GitError, Pin};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

mod snapshot;
pub(crate) use snapshot::sweep_fetch_snapshots;
use snapshot::Snapshot;

/// The transports a fetch may use on a node.
const ALLOWED: &str = "https:ssh";
/// At most this many fetches a minute per project (counted when one starts, so a failing remote counts too): a hub or a leader that asks
/// again and again does not turn into a stream of connections.
const PER_PROJECT: usize = 6;
const MINUTE_MS: u64 = 60_000;
/// The fetch's own deadline (ADR-0156 slice 3, P4), longer on Windows ([`agora_platform::GIT_FETCH_DEADLINE`]).
const DEADLINE: Duration = agora_platform::GIT_FETCH_DEADLINE;
/// A task ID longer than this gets no private ref, and so no fetch.
const MAX_TASK_BYTES: usize = 64;
/// Config keys (as `git config --name-only` prints them, lower case) that make a fetch run a program, ask for or send credentials, or
/// connect elsewhere or otherwise. Set in the checkout's own config (scope `local` or `worktree`, which an agent may write), the node
/// does not fetch.
/// `fetch.*`, `transfer.*` and `bundle.*` too: `fetch.bundleURI` makes git copy or import a file it names (any file the node can read)
/// before it connects, which `GIT_ALLOW_PROTOCOL` does not stop (agora-ac F1, measured on git 2.53).
const RUNS_PROGRAMS: &str = r"^(core\.(sshcommand|gitproxy|askpass|alternaterefscommand)|credential\..*|url\..*|http\..*|protocol\..*|fetch\..*|transfer\..*|bundle\..*)$";

/// The node's checkpoint fetches: present only while the policy's `task.checkpoint_fetch` is on.
pub(crate) struct CheckpointFetch {
    allowed: &'static str,
    /// [`DEADLINE`]; a test that is not about the deadline gives itself more (t-10871: git starting slowly on a loaded machine missed it).
    deadline: Duration,
    /// The looks' own deadline before and after the fetch ([`agora_platform::GIT_LOOK_DEADLINE`]); a test not about it gives more, as
    /// for [`Self::deadline`].
    look: Duration,
    data_dir: Option<PathBuf>,
    started: Mutex<HashMap<String, VecDeque<u64>>>,
}

impl CheckpointFetch {
    pub(crate) fn new() -> Self {
        Self::with_transports(ALLOWED)
    }

    pub(crate) fn in_data_dir(mut self, data_dir: PathBuf) -> Self {
        self.data_dir = Some(data_dir);
        self
    }

    /// With other transports: a test fetches from a folder (`file`), which a node never does.
    fn with_transports(allowed: &'static str) -> Self {
        Self {
            allowed,
            deadline: DEADLINE,
            look: agora_platform::GIT_LOOK_DEADLINE,
            data_dir: None,
            started: Mutex::new(HashMap::new()),
        }
    }

    /// With another deadline than the node's [`DEADLINE`] and [`agora_platform::GIT_LOOK_DEADLINE`], for the fetch and its looks
    /// (tests that are not about them).
    #[cfg(test)]
    fn with_deadline(mut self, deadline: Duration) -> Self {
        self.deadline = deadline;
        self.look = deadline;
        self
    }

    /// Whether one more fetch for `project` at `now_ms` stays within [`PER_PROJECT`] a minute; counted when it does.
    fn take(&self, project: &str, now_ms: u64) -> bool {
        let mut started = self.started.lock().unwrap_or_else(|e| e.into_inner());
        started.retain(|_, times| {
            times
                .back()
                .is_some_and(|at| now_ms.saturating_sub(*at) < MINUTE_MS)
        });
        let times = started.entry(project.to_owned()).or_default();
        while times
            .front()
            .is_some_and(|at| now_ms.saturating_sub(*at) >= MINUTE_MS)
        {
            times.pop_front();
        }
        if times.len() >= PER_PROJECT {
            return false;
        }
        times.push_back(now_ms);
        true
    }
}

/// What `checkout` holds of task `task`'s checkpoint (its `commits` and `branch`), as [`super::checkpoint_reach`] reads it; when something is
/// missing and `fetch` is on (within its bound), after one fetch from the checkout's remote, looked at again. A fetch that fails or is
/// refused leaves the first answer, except one refused for a lock on the node's private ref ([`CheckpointReach::Locked`]) and one that
/// ran out of time ([`GitError::TimedOut`]: the person hears that the copy could not be checked in time, not that it lacks the work).
pub(crate) fn checkpoint_look(
    checkout: &Path,
    project: &str,
    task: &str,
    commits: &[String],
    branch: &str,
    fetch: Option<&CheckpointFetch>,
    now_ms: u64,
) -> Result<CheckpointReach, GitError> {
    let look = fetch.map_or(agora_platform::GIT_LOOK_DEADLINE, |f| f.look);
    let first = checkpoint_reach_at(checkout, commits, branch, None, look)?;
    if first == CheckpointReach::Reachable {
        // t-5325: the checkout holds the checkpoint without the private refs an earlier fetch wrote, so they have served.
        drop_private_refs(checkout, task);
    }
    let (CheckpointReach::Missing(_), Some(fetch)) = (&first, fetch) else {
        return Ok(first);
    };
    if !fetch.take(&agora_core::fold_project_id(project), now_ms) {
        crate::log_line!("checkpoint fetch: too many this minute, not fetched");
        return Ok(first);
    }
    match fetch_checkpoint(checkout, task, commits, branch, fetch) {
        Ok(fetched) => checkpoint_reach_at(checkout, commits, branch, fetched.as_deref(), look),
        // t-5325: a lock left on the node's private ref blocks every later fetch of this checkpoint until the person removes it, so
        // the transfer names it (`task.checkpoint_ref_locked`) instead of what is missing.
        Err(GitError::PrivateRefLocked(at)) => {
            crate::log_line!("checkpoint fetch: not fetched, {} is taken", at.display());
            Ok(CheckpointReach::Locked(at))
        }
        Err(GitError::TimedOut) => {
            crate::log_line!("checkpoint fetch: not fetched, it ran out of time");
            Err(GitError::TimedOut)
        }
        Err(e) => {
            crate::log_line!("checkpoint fetch: not fetched ({})", e.to_protocol());
            Ok(first)
        }
    }
}

/// How long a checkpoint's private refs are kept after they were last written, at most (the sweep at node start, t-5325).
pub(crate) const PRIVATE_REF_AGE: Duration = Duration::from_secs(14 * 24 * 60 * 60);

/// The node's private ref folder of task `task`'s checkpoint.
fn private_folder(task: &str) -> String {
    format!("refs/agora/checkpoint/{}", hex(task))
}

/// t-5325: removes task `task`'s private refs from `checkout` (its common Git folder), through held folders ([`private_ref`]); said in
/// the log, never an error for the look: refs it cannot remove stay.
fn drop_private_refs(checkout: &Path, task: &str) {
    if task.is_empty() || task.len() > MAX_TASK_BYTES {
        return;
    }
    let folder = private_folder(task);
    match snapshot::held_common(checkout)
        .and_then(|common| super::private_ref::remove_folder(&common, &folder, None))
    {
        Ok(super::private_ref::Removal::Done) => {
            crate::log_line!("checkpoint refs: removed {folder}, the checkout holds the checkpoint")
        }
        Ok(_) => {}
        Err(e) => crate::log_line!("checkpoint refs: {folder} not removed ({e:?})"),
    }
}

/// t-5325: at node start, removes from each of `checkouts` the checkpoints' private refs not written for [`PRIVATE_REF_AGE`] (a ref a
/// `git pack-refs` packed is reported and left in place). Said in the log; a checkout it cannot hold is skipped.
pub(crate) fn sweep_private_refs(checkouts: &[PathBuf], now: std::time::SystemTime) {
    let Some(cutoff) = now.checked_sub(PRIVATE_REF_AGE) else {
        return;
    };
    for checkout in checkouts {
        let Ok(common) = snapshot::held_common(checkout) else {
            continue;
        };
        if let Ok(count @ 1..) = snapshot::packed_checkpoints(&common) {
            crate::log_line!(
                "checkpoint refs in {}: packed checkpoint refs retained: {count} (see the board manual)",
                checkout.display()
            );
        }
        let names = match super::private_ref::subfolders(&common, "refs/agora/checkpoint") {
            Ok(names) => names,
            Err(e) => {
                crate::log_line!(
                    "checkpoint refs in {}: not swept ({e:?})",
                    checkout.display()
                );
                continue;
            }
        };
        for name in names {
            let folder = format!("refs/agora/checkpoint/{name}");
            match super::private_ref::remove_folder(&common, &folder, Some(cutoff)) {
                Ok(super::private_ref::Removal::Done) => crate::log_line!(
                    "checkpoint refs in {}: removed {folder}, not written for 14 days",
                    checkout.display()
                ),
                Ok(_) => {}
                Err(e) => crate::log_line!(
                    "checkpoint refs in {}: {folder} not removed ({e:?})",
                    checkout.display()
                ),
            }
        }
    }
}

/// One fetch of the checkpoint from the checkout's remote (see the module): the branch into its private ref, or, for a checkpoint with
/// no branch, its commits. The private ref of the branch when one was fetched.
fn fetch_checkpoint(
    checkout: &Path,
    task: &str,
    commits: &[String],
    branch: &str,
    fetch: &CheckpointFetch,
) -> Result<Option<String>, GitError> {
    let deadline = Instant::now() + fetch.deadline;
    let refused = |what: &str| GitError::Io(format!("checkpoint fetch refused: {what}"));
    if task.is_empty() || task.len() > MAX_TASK_BYTES {
        return Err(refused("task"));
    }
    let private = private_folder(task);
    super::with_links(checkout, || {
        let snapshot = Snapshot::prepare(checkout, fetch.data_dir.as_deref(), deadline)?;
        let remote = remote_of(checkout, branch, deadline)?.ok_or_else(|| refused("remote"))?;
        let url = config_value(checkout, &format!("remote.{remote}.url"), deadline)?
            .filter(|url| url_ok(url))
            .ok_or_else(|| refused("url"))?;
        if url_names_a_remote(checkout, &url, deadline)? {
            return Err(refused("remote config"));
        }
        let refspecs: Vec<String> = if branch.is_empty() {
            commits
                .iter()
                .enumerate()
                .map(|(i, commit)| format!("+{commit}:{private}/commit-{i}"))
                .collect()
        } else {
            vec![format!("+refs/heads/{branch}:{private}/branch")]
        };
        // The person's own `url.<base>.insteadOf` rules, applied here: git will not rewrite the URL again (see `remote_env`).
        let url = rewritten(&url, &person_config(checkout, INSTEAD_OF, deadline)?);
        if !url_ok(&url) {
            return Err(refused("url"));
        }
        let ssh = trusted_ssh_command(checkout, deadline)?;
        // The helper list is reset and refilled through `GIT_CONFIG_COUNT` (git 2.31 and later); a git that ignores it would keep a
        // helper written in the window, so it does not fetch.
        if !super::config_env_supported() {
            return Err(refused("git"));
        }
        let remote = fetch_remote_name().ok_or_else(|| refused("random"))?;
        let mut config = credential_env(&trusted_credential_helpers(checkout, deadline)?);
        config.extend(remote_env(&remote, &url));
        // A test writes the checkout's config here, between the check above and the fetch, as an agent that times it could.
        #[cfg(test)]
        BEFORE_FETCH.with(|hook| {
            if let Some(hook) = hook.borrow().as_ref() {
                hook(checkout);
            }
        });
        let mut command = snapshot.command(checkout);
        // Prefer a complete pack even when the node has GIT_CONFIG_PARAMETERS.
        command.args(["-c", "fetch.unpackLimit=1"]);
        command
            .command
            .env("GIT_ALLOW_PROTOCOL", fetch.allowed)
            .env("SSH_ASKPASS_REQUIRE", "never")
            // Git Credential Manager's own setting beats `credential.interactive=never`: a person's `GCM_INTERACTIVE=always` would
            // open its window on a 401 of this background fetch. The person's helpers stay (stored credentials), only asking goes.
            .env("GCM_INTERACTIVE", "never")
            .env_remove("GIT_ASKPASS")
            .env_remove("SSH_ASKPASS");
        // t-3596: git prefers GIT_SSH_COMMAND to every config, so a `core.sshCommand` an agent writes after the check is never run.
        if let Some(ssh) = &ssh {
            command.command.env("GIT_SSH_COMMAND", ssh);
        }
        // t-3596 F1: git reads `GIT_CONFIG_COUNT` after every config file (and before `-c`), so the empty `credential.helper` drops
        // every helper the files listed, the checkout's included (URL-specific ones too), and only the person's come back. The fetch's
        // own remote is defined there too ([`remote_env`]).
        command
            .command
            .env("GIT_CONFIG_COUNT", config.len().to_string());
        for (i, (key, value)) in config.iter().enumerate() {
            command
                .command
                .env(format!("GIT_CONFIG_KEY_{i}"), key)
                .env(format!("GIT_CONFIG_VALUE_{i}"), value);
        }
        let args = fetch_args(&remote, &refspecs);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let (status, _) = super::bounded(command, &args, deadline, 0)?;
        if !status.success() {
            return Err(GitError::Command {
                args: "fetch".into(),
                stderr: String::new(),
            });
        }
        snapshot.publish(checkout, &refspecs, deadline)?;
        Ok((!branch.is_empty()).then(|| format!("{private}/branch")))
    })
}

/// The fetch's arguments after the node's hardened `git -C <checkout>`: no automatic maintenance or garbage collection, no submodules,
/// no prompt, then `fetch` of `refspecs` from `remote` (the fetch's own, [`remote_env`]) with no tags, no `FETCH_HEAD`, nothing
/// pruned, and the remote after `--end-of-options`.
fn fetch_args(remote: &str, refspecs: &[String]) -> Vec<String> {
    let mut args: Vec<String> = [
        "-c",
        "gc.auto=0",
        "-c",
        "maintenance.auto=false",
        "-c",
        "fetch.recurseSubmodules=false",
        "-c",
        "submodule.recurse=false",
        "-c",
        "core.askPass=",
        "-c",
        "credential.interactive=never",
        // t-3596 F1: an empty command lists no alternate refs and runs nothing, whatever the checkout's config gained in the window.
        "-c",
        "core.alternateRefsCommand=",
        // A key written between the config read and the fetch (T8b's window) still never copies a file in (agora-ac F1).
        "-c",
        "fetch.bundleURI=",
        "-c",
        "transfer.bundleURI=false",
        "fetch",
        "--quiet",
        // t-3596 F2: these win over a `remote.<url>.uploadpack` or `.fetch` the checkout's config gains after the check.
        "--upload-pack=git-upload-pack",
        "--refmap=",
        "--no-tags",
        "--no-recurse-submodules",
        "--no-write-fetch-head",
        "--no-auto-maintenance",
        "--no-prune",
        "--end-of-options",
        remote,
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    args.extend(refspecs.iter().cloned());
    args
}

/// The remote a checkpoint is fetched from: the branch's configured remote (`branch.<branch>.remote`), else the checkout's only remote.
/// `None` when there is none, more than one and none configured, or a name that is not a plain remote name (`.`, an option, a path).
fn remote_of(checkout: &Path, branch: &str, deadline: Instant) -> Result<Option<String>, GitError> {
    let configured = if branch.is_empty() {
        None
    } else {
        config_value(checkout, &format!("branch.{branch}.remote"), deadline)?
    };
    let remote = match configured {
        Some(remote) => remote,
        None => {
            let (status, out) = super::bounded(git_in(checkout), &["remote"], deadline, 4096)?;
            let listed = String::from_utf8_lossy(&out);
            let mut remotes = listed.lines().map(str::trim).filter(|r| !r.is_empty());
            match (status.success(), remotes.next(), remotes.next()) {
                (true, Some(only), None) => only.to_owned(),
                _ => return Ok(None),
            }
        }
    };
    let plain =
        remote != "." && !remote.contains('/') && agora_core::task_transfer::branch_ok(&remote);
    Ok(plain.then_some(remote))
}

/// One config value of the checkout (`git config --get`), `None` when it is not set.
fn config_value(checkout: &Path, key: &str, deadline: Instant) -> Result<Option<String>, GitError> {
    let (status, out) = super::bounded(
        git_in(checkout),
        &["config", "--get", "--end-of-options", key],
        deadline,
        4096,
    )?;
    match status.code() {
        Some(0) => Ok(Some(String::from_utf8_lossy(&out).trim().to_owned())),
        Some(1) => Ok(None),
        _ => Err(GitError::Io("checkpoint fetch: config not read".into())),
    }
}

/// Credential helper keys: `credential.helper` and the URL-specific `credential.<url>.helper`.
const CREDENTIAL_HELPERS: &str = r"^credential\.(.*\.)?helper$";

/// The ssh command the fetch is given as `GIT_SSH_COMMAND` (t-3596), which git prefers to every `core.sshCommand`: `None` when the node's
/// own environment already sets one; else the last `core.sshCommand` from a scope an agent cannot write (system, global, the command
/// line), else the node's `GIT_SSH` (a program, quoted for the shell), else `ssh`. The person's own choice is kept; one the checkout's
/// config gains after the snapshot is prepared is not. Fails closed when the config cannot be read.
fn trusted_ssh_command(checkout: &Path, deadline: Instant) -> Result<Option<String>, GitError> {
    // A test names its own ssh command here, as the person's environment could.
    #[cfg(test)]
    if let Some(ssh) = TEST_SSH.with(|ssh| ssh.borrow().clone()) {
        return Ok(Some(ssh));
    }
    if std::env::var_os("GIT_SSH_COMMAND").is_some() {
        return Ok(None);
    }
    let configured = person_config(checkout, r"^core\.sshcommand$", deadline)?
        .pop()
        .map(|entry| entry.value);
    Ok(Some(configured.unwrap_or_else(|| {
        std::env::var("GIT_SSH").map_or_else(|_| "ssh".to_owned(), |program| shell_quoted(&program))
    })))
}

/// The person's credential helpers (t-3596 F1), in git's order, as key and value: those from the system and global config. The
/// command line's (`GIT_CONFIG_PARAMETERS`, `-c`) are left out because git reads them after the fetch's own list, so they still apply.
/// Fails closed when the config cannot be read.
fn trusted_credential_helpers(
    checkout: &Path,
    deadline: Instant,
) -> Result<Vec<(String, String)>, GitError> {
    Ok(person_config(checkout, CREDENTIAL_HELPERS, deadline)?
        .into_iter()
        .filter(|entry| entry.scope != "command")
        .map(|entry| (entry.key, entry.value))
        .collect())
}

/// The fetch's `GIT_CONFIG_KEY_n`/`GIT_CONFIG_VALUE_n` pairs: an empty `credential.helper`, which empties git's helper list, then the
/// person's `helpers` again. Through the environment, not `-c`: a URL in a key may hold a `=`.
fn credential_env(helpers: &[(String, String)]) -> Vec<(String, String)> {
    std::iter::once(("credential.helper".to_owned(), String::new()))
        .chain(helpers.iter().cloned())
        .collect()
}

/// `url.<base>.insteadOf` keys, as `git config` prints them.
const INSTEAD_OF: &str = r"^url\..*\.insteadof$";

/// `url` rewritten by the person's `url.<base>.insteadOf` `rules` as git rewrites it: the longest matching prefix, the first of equal
/// length, replaced by its base; `url` itself when none matches.
fn rewritten(url: &str, rules: &[ConfigEntry]) -> String {
    let mut best: Option<(&str, &str)> = None;
    for rule in rules {
        let Some(base) = rule
            .key
            .strip_prefix("url.")
            .and_then(|key| key.strip_suffix(".insteadof"))
        else {
            continue;
        };
        if url.starts_with(rule.value.as_str())
            && best.is_none_or(|(_, prefix)| prefix.len() < rule.value.len())
        {
            best = Some((base, rule.value.as_str()));
        }
    }
    best.map_or_else(
        || url.to_owned(),
        |(base, prefix)| format!("{base}{}", &url[prefix.len()..]),
    )
}

/// The name of the fetch's own remote: `agora-cpf-` and 128 random bits, so the checkout's config can hold no key for it. `None` when
/// the system has no randomness to give.
fn fetch_remote_name() -> Option<String> {
    let mut raw = [0u8; 16];
    getrandom::getrandom(&mut raw).ok()?;
    Some(raw.iter().fold("agora-cpf-".to_owned(), |mut name, b| {
        use std::fmt::Write;
        let _ = write!(name, "{b:02x}");
        name
    }))
}

/// The fetch's own remote, `remote`, defined only for this fetch (the follow-up of t-3596): its URL is its own name, which git rewrites
/// to `url` by the fetch's `url.<url>.insteadOf`. A fetch by that name reads no `remote.<url>.*` key (`url`, `proxy`, `uploadpack`, ...)
/// of the checkout's config, and git rewrites a URL once, by the longest matching prefix: the whole name, which the checkout's config
/// cannot know, so none of its `url.<base>.insteadOf` rules reaches `url`, even one written between the node's check and the fetch.
fn remote_env(remote: &str, url: &str) -> [(String, String); 2] {
    [
        (format!("remote.{remote}.url"), remote.to_owned()),
        (format!("url.{url}.insteadOf"), remote.to_owned()),
    ]
}

/// One entry of `git config --show-scope -z --get-regexp` output.
#[derive(Debug, PartialEq, Eq)]
struct ConfigEntry {
    scope: String,
    key: String,
    value: String,
}

/// The checkout's config entries whose keys match `regexp`, from scopes outside the checkout (see [`outside_checkout`]). Fails closed:
/// an answer git could not give, one too long to read whole, or one that does not read is an error.
fn person_config(
    checkout: &Path,
    regexp: &str,
    deadline: Instant,
) -> Result<Vec<ConfigEntry>, GitError> {
    const KEEP: u64 = 64 * 1024;
    let (status, out) = super::bounded(
        git_in(checkout),
        &["config", "--show-scope", "-z", "--get-regexp", regexp],
        deadline,
        KEEP,
    )?;
    let unreadable = || GitError::Io("checkpoint fetch: config not read".into());
    match status.code() {
        Some(0) if (out.len() as u64) < KEEP => outside_checkout(&out).ok_or_else(unreadable),
        Some(1) if out.is_empty() => Ok(Vec::new()),
        _ => Err(unreadable()),
    }
}

/// The entries in `git config --show-scope -z --get-regexp` output (`scope NUL key LF value NUL`, repeated) from a scope that is not
/// the checkout's own (`local`, `worktree`, and the files they include), in git's order; `None` when the output does not read.
fn outside_checkout(out: &[u8]) -> Option<Vec<ConfigEntry>> {
    let fields: Vec<&[u8]> = out.split(|b| *b == 0).collect();
    let (pairs, rest) = fields.as_chunks::<2>();
    if rest.iter().any(|f| !f.is_empty()) {
        return None;
    }
    let mut kept = Vec::new();
    for [scope, entry] in pairs {
        let scope = std::str::from_utf8(scope).ok()?;
        let (key, value) = std::str::from_utf8(entry).ok()?.split_once('\n')?;
        if !matches!(scope, "local" | "worktree") {
            kept.push(ConfigEntry {
                scope: scope.to_owned(),
                key: key.to_owned(),
                value: value.to_owned(),
            });
        }
    }
    Some(kept)
}

/// `text` as one word for `sh`: in single quotes, each single quote closed, escaped and opened again.
fn shell_quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// Whether some scope's config has a key `remote.<url>.*` for exactly this URL, which git applies to a fetch by that URL (t-3596 F2):
/// `url` sends it elsewhere, `uploadpack` runs another program on the server. Fails closed when the config cannot be read.
fn url_names_a_remote(checkout: &Path, url: &str, deadline: Instant) -> Result<bool, GitError> {
    const KEEP: u64 = 64 * 1024;
    let (status, out) = super::bounded(
        git_in(checkout),
        &["config", "--name-only", "-z", "--get-regexp", r"^remote\."],
        deadline,
        KEEP,
    )?;
    let unreadable = || GitError::Io("checkpoint fetch: config not read".into());
    match status.code() {
        Some(0) if (out.len() as u64) < KEEP => names_remote(&out, url).ok_or_else(unreadable),
        Some(1) if out.is_empty() => Ok(false),
        _ => Err(unreadable()),
    }
}

/// Whether `git config --name-only -z` output (`key NUL`, repeated) holds a `remote.<url>.<name>` key; `None` when it does not read.
/// A key with no subsection (`remote.pushDefault`) names no remote and is skipped.
fn names_remote(out: &[u8], url: &str) -> Option<bool> {
    let mut found = false;
    for key in out.split(|b| *b == 0).filter(|key| !key.is_empty()) {
        let key = std::str::from_utf8(key).ok()?;
        let Some((remote, _)) = key.strip_prefix("remote.")?.rsplit_once('.') else {
            continue;
        };
        found |= remote == url;
    }
    Some(found)
}

/// The node's hardened Git in `checkout`, for every command of the fetch. Under test it also reads neither the system nor the global
/// config, so a test reaches none of the person's settings or credential helpers (Git Credential Manager is kept from asking by the
/// fetch itself, as for the person).
fn git_in(checkout: &Path) -> super::GitCommand {
    git_pinned(checkout, super::pin(checkout))
}

fn git_pinned(checkout: &Path, pinned: Pin) -> super::GitCommand {
    #[allow(unused_mut)]
    let mut command = super::plain_hardened(checkout, pinned);
    #[cfg(test)]
    tests::away_from_the_persons_config(&mut command.command);
    command
}

/// A URL the node passes to git: not empty, not an option, no control or space characters, and a `/` somewhere (git reads a legacy
/// `.git/remotes/<name>` or `.git/branches/<name>` file, which an agent can write, only for a name without one; measured on git 2.53,
/// t-3596 F2). Which transports it may use is `GIT_ALLOW_PROTOCOL`'s to say.
fn url_ok(url: &str) -> bool {
    !url.is_empty()
        && url.len() <= 2048
        && !url.starts_with('-')
        && url.contains('/')
        && !url.chars().any(|c| c.is_control() || c.is_whitespace())
}

/// What a test runs on the checkout right before the fetch starts.
#[cfg(test)]
type BeforeFetch = Option<Box<dyn Fn(&Path)>>;

#[cfg(test)]
thread_local! {
    static TEST_SSH: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
thread_local! {
    /// t-3596's seam for the check-then-fetch window.
    static BEFORE_FETCH: std::cell::RefCell<BeforeFetch> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
thread_local! {
    /// t-5325's seam: what a test runs on the checkout right before the private refs are written, after every check of the publish.
    static BEFORE_PUBLISH: std::cell::RefCell<BeforeFetch> = const { std::cell::RefCell::new(None) };
}

fn hex(text: &str) -> String {
    use std::fmt::Write;
    text.bytes().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::process::Command;

    /// The deadline of a test that is not about the deadline (t-10871): the node's [`DEADLINE`] is 3 s, which a fetch's few git
    /// processes miss when they start slowly on a loaded machine (full-suite runs on WHITE and gmktec), and the look then keeps its first
    /// answer. Only [`the_deadline_ends_what_the_fetch_started`] keeps the node's own.
    const LOADED: Duration = Duration::from_secs(60);

    /// The node's fetch ([`CheckpointFetch::new`]) with the [`LOADED`] deadline.
    fn node_fetch() -> CheckpointFetch {
        CheckpointFetch::new().with_deadline(LOADED)
    }

    /// A fetch with transports `allowed` (a folder, `file`, which a node never fetches from) and the [`LOADED`] deadline.
    fn fetch_with(allowed: &'static str) -> CheckpointFetch {
        CheckpointFetch::with_transports(allowed).with_deadline(LOADED)
    }

    /// Keeps a test's git away from the person's own settings: no system config (Git for Windows' sets `credential.helper=manager`), no
    /// global config, and Git Credential Manager never asks, so no test starts the person's credential helpers or reads their config.
    /// Nor does it start the program a shell names for passwords (Git Bash's login shell names one that opens a window and waits).
    pub(super) fn away_from_the_person(command: &mut Command) -> &mut Command {
        away_from_the_persons_config(command)
            .env("GCM_INTERACTIVE", "never")
            .env_remove("GIT_ASKPASS")
            .env_remove("SSH_ASKPASS")
    }

    /// [`away_from_the_person`] without `GCM_INTERACTIVE`, for the node's own commands ([`git_in`](super::git_in)): the fetch says
    /// that itself, so a test sees what the node sets, not what the test would.
    pub(super) fn away_from_the_persons_config(command: &mut Command) -> &mut Command {
        command
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env(
                "GIT_CONFIG_GLOBAL",
                std::env::temp_dir().join("agora-cpf-no-global-config"),
            )
            .env("GIT_TERMINAL_PROMPT", "0")
    }

    /// `path` with `/` between its parts. A Windows path's `\` is an escape in git's config text and in `sh`, and a URL needs `/`.
    fn slash(path: &Path) -> String {
        path.display().to_string().replace('\\', "/")
    }

    fn git(dir: &Path, args: &[&str]) -> String {
        let mut command = Command::new("git");
        command
            .arg("-C")
            .arg(dir)
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args);
        let out = away_from_the_person(&mut command).output().unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }

    /// A remote (`up`, with a branch `feat` the clone has not fetched yet) and its clone (`down`, with `origin` its only remote). The
    /// branch's tip, which the clone lacks.
    fn remote_and_clone(name: &str) -> (std::path::PathBuf, String) {
        crate::git::test_slots::enter();
        let root = std::env::temp_dir().join(format!("agora-cpf-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let up = root.join("up");
        std::fs::create_dir_all(&up).unwrap();
        git(&up, &["init", "-q", "-b", "main"]);
        git(&up, &["commit", "-q", "--allow-empty", "-m", "a"]);
        git(Path::new(&root), &["clone", "-q", "up", "down"]);
        git(&up, &["checkout", "-q", "-b", "feat"]);
        git(&up, &["commit", "-q", "--allow-empty", "-m", "b"]);
        let tip = git(&up, &["rev-parse", "HEAD"]);
        (root, tip)
    }

    fn refs(dir: &Path) -> String {
        git(dir, &["for-each-ref", "--format=%(objectname) %(refname)"])
    }

    fn look(down: &Path, fetch: Option<&CheckpointFetch>, tip: &str, now: u64) -> CheckpointReach {
        checkpoint_look(down, "p", "t-1", &[tip.to_owned()], "feat", fetch, now).unwrap()
    }

    #[test]
    fn the_fetch_config_stays_private_when_the_checkout_config_changes() {
        let (root, _) = remote_and_clone("private-config");
        let down = root.join("down");
        git(&down, &["config", "extensions.worktreeConfig", "true"]);
        let snapshot = Snapshot::prepare(&down, None, Instant::now() + LOADED).unwrap();
        for key in [
            "http.proxy",
            "http.extraHeader",
            "http.sslCAInfo",
            "http.sslCAPath",
            "http.cookieFile",
            "http.saveCookies",
            "http.curloptResolve",
            "http.sslVerify",
            "http.delegation",
        ] {
            git(&down, &["config", key, "fixture"]);
            git(&down, &["config", "--worktree", key, "worktree-fixture"]);
            let (status, out) = super::super::bounded(
                snapshot.command(&down),
                &["config", "--show-scope", "--get", key],
                Instant::now() + LOADED,
                1024,
            )
            .unwrap();
            assert_eq!(status.code(), Some(1), "{key}: {out:?}");
            assert!(out.is_empty(), "{key}: {out:?}");
        }
        drop(snapshot);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_checkpoint_fetch_refuses_a_promisor_remote() {
        let (root, tip) = remote_and_clone("promisor");
        let down = root.join("down");
        git(&down, &["config", "remote.origin.promisor", "true"]);
        let fetch = fetch_with("file");
        let error = fetch_checkpoint(&down, "t-1", &[tip], "feat", &fetch).unwrap_err();
        assert!(matches!(error, GitError::Io(reason) if reason.contains("promisor remote")));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_shallow_checkpoint_fetch_keeps_the_checkout_boundary() {
        let (root, tip) = remote_and_clone("shallow");
        // `--no-local` keeps git's own transport (and so the depth) without a `file:///C:/...` address: that clone failed under Git for
        // Windows 2.56.1.windows.2 (t-18118, AERO). A person's checkout fetches from its own remote, never from such an address.
        git(
            &root,
            &[
                "clone",
                "-q",
                "--no-local",
                "--depth=1",
                "--branch=main",
                "up",
                "shallow",
            ],
        );
        let down = root.join("shallow");
        let boundary = down.join(".git/shallow");
        let before = std::fs::read(&boundary).unwrap();
        let fetch = fetch_with("file");
        assert_eq!(
            look(&down, Some(&fetch), &tip, 0),
            CheckpointReach::Fetched(format!("refs/agora/checkpoint/{}/branch", hex("t-1")))
        );
        assert_eq!(std::fs::read(boundary).unwrap(), before);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_sweep_reports_packed_checkpoints_without_rewriting_them() {
        let (root, _) = remote_and_clone("packed-checkpoints");
        let down = root.join("down");
        let common = snapshot::held_common(&down).unwrap();
        assert_eq!(snapshot::packed_checkpoints(&common).unwrap(), 0);
        let branch = "refs/agora/checkpoint/742d31/branch";
        let commit = "refs/agora/checkpoint/742d32/commit-0";
        for name in [branch, commit, "refs/agora/other/branch", "refs/tags/kept"] {
            git(&down, &["update-ref", name, "HEAD"]);
        }
        git(&down, &["pack-refs", "--all"]);
        let packed = down.join(".git/packed-refs");
        let before = std::fs::read(&packed).unwrap();
        assert_eq!(snapshot::packed_checkpoints(&common).unwrap(), 2);
        drop(common);
        let names = refs(&down);
        sweep_private_refs(
            std::slice::from_ref(&down),
            std::time::SystemTime::now() + PRIVATE_REF_AGE + Duration::from_secs(60),
        );
        assert_eq!(std::fs::read(packed).unwrap(), before);
        assert_eq!(refs(&down), names);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-5325: once the checkout holds the checkpoint without them (here a branch made from the private ref), the next look removes
    /// the task's private refs; the sweep at node start removes another task's only once they were not written for 14 days.
    #[test]
    fn a_checkpoints_private_refs_go_once_the_checkout_holds_it_or_they_age() {
        let (root, tip) = remote_and_clone("drop-refs");
        let down = root.join("down");
        let fetch = fetch_with("file");
        let private = format!("refs/agora/checkpoint/{}", hex("t-1"));
        assert_eq!(
            look(&down, Some(&fetch), &tip, 0),
            CheckpointReach::Fetched(format!("{private}/branch"))
        );
        // Another task's refs, as an earlier fetch left them.
        let other = format!("refs/agora/checkpoint/{}/branch", hex("t-2"));
        git(&down, &["update-ref", "--no-deref", &other, &tip]);
        git(&down, &["branch", "feat", &format!("{private}/branch")]);
        assert_eq!(
            look(&down, Some(&fetch), &tip, 0),
            CheckpointReach::Reachable
        );
        assert!(!down.join(".git").join(&private).exists(), "removed");
        assert_eq!(
            git(&down, &["rev-parse", &other]),
            tip,
            "another task's stays"
        );
        let now = std::time::SystemTime::now();
        sweep_private_refs(std::slice::from_ref(&down), now);
        assert_eq!(git(&down, &["rev-parse", &other]), tip, "written today");
        sweep_private_refs(
            std::slice::from_ref(&down),
            now + PRIVATE_REF_AGE + Duration::from_secs(60),
        );
        assert!(
            !down.join(".git").join(&other).exists(),
            "not written for 14 days"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_checkpoint_fetch_refuses_checkout_config_includes() {
        let (root, _) = remote_and_clone("includes");
        let down = root.join("down");
        git(&down, &["config", "include.path", "fixture-config"]);
        assert!(matches!(
            Snapshot::prepare(&down, None, Instant::now() + LOADED),
            Err(GitError::Io(reason)) if reason.contains("checkout config")
        ));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_snapshot_refuses_a_replaced_checkout_git_directory() {
        let (root, _) = remote_and_clone("replaced-git");
        let down = root.join("down");
        let snapshot = Snapshot::prepare(&down, None, Instant::now() + LOADED).unwrap();
        std::fs::rename(down.join(".git"), down.join("previous-git")).unwrap();
        git(&down, &["init", "-q", "-b", "main"]);
        assert!(matches!(
            snapshot.command(&down).verify(),
            Err(GitError::LinksMoved(_))
        ));
        drop(snapshot);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The production transports and flags, exactly: a change here is a change to what the node lets git do.
    #[test]
    fn a_node_fetches_over_https_and_ssh_only_with_no_tags_submodules_or_fetch_head() {
        assert_eq!(ALLOWED, "https:ssh");
        assert_eq!(node_fetch().allowed, "https:ssh");
        assert_eq!(
            fetch_args(
                "https://h/r.git",
                &["+refs/heads/b:refs/agora/checkpoint/74/branch".into()]
            ),
            [
                "-c",
                "gc.auto=0",
                "-c",
                "maintenance.auto=false",
                "-c",
                "fetch.recurseSubmodules=false",
                "-c",
                "submodule.recurse=false",
                "-c",
                "core.askPass=",
                "-c",
                "credential.interactive=never",
                "-c",
                "core.alternateRefsCommand=",
                "-c",
                "fetch.bundleURI=",
                "-c",
                "transfer.bundleURI=false",
                "fetch",
                "--quiet",
                "--upload-pack=git-upload-pack",
                "--refmap=",
                "--no-tags",
                "--no-recurse-submodules",
                "--no-write-fetch-head",
                "--no-auto-maintenance",
                "--no-prune",
                "--end-of-options",
                "https://h/r.git",
                "+refs/heads/b:refs/agora/checkpoint/74/branch",
            ]
        );
    }

    /// Off (no `CheckpointFetch`), a missing branch stays missing and nothing is fetched; on, it is fetched into the private ref only (no
    /// branch, remote-tracking branch or `FETCH_HEAD` moves) and counts; once fetched, a look with the fetch off still does not count the
    /// private ref.
    #[test]
    fn a_missing_branch_is_fetched_into_a_private_ref_only_while_the_policy_is_on() {
        let (root, tip) = remote_and_clone("on");
        let down = root.join("down");
        let before = refs(&down);
        assert_eq!(
            look(&down, None, &tip, 0),
            CheckpointReach::Missing(tip.clone())
        );
        assert_eq!(refs(&down), before, "nothing fetched while off");
        let fetch = fetch_with("file");
        let private = format!("refs/agora/checkpoint/{}/branch", hex("t-1"));
        // t-3933: held only at the private ref this look wrote, which the look names for the target's prompt.
        assert_eq!(
            look(&down, Some(&fetch), &tip, 0),
            CheckpointReach::Fetched(private.clone())
        );
        let after = refs(&down);
        assert!(after.contains(&format!("{tip} {private}")));
        let others: Vec<&str> = after.lines().filter(|l| !l.ends_with(&private)).collect();
        assert_eq!(others.join("\n"), before, "only the private ref moved");
        assert!(!down.join(".git/FETCH_HEAD").exists());
        // The commit is there now, but the branch is not one the checkout names: off again, only the commit counts.
        assert_eq!(
            checkpoint_look(&down, "p", "t-1", &[], "feat", None, 0).unwrap(),
            CheckpointReach::Missing("feat".into())
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-5325: a hard link to a file the node may write, planted at the private ref's log name after the publish's last check and right
    /// before the ref is written, is never written through: the node writes the ref itself and opens nothing under `logs/`.
    #[cfg(unix)]
    #[test]
    fn a_link_planted_at_the_reflog_before_the_ref_write_is_never_written_through() {
        let (root, tip) = remote_and_clone("planted-log");
        let down = root.join("down");
        let canary = root.join("canary");
        std::fs::write(&canary, "keep\n").unwrap();
        let private = format!("refs/agora/checkpoint/{}/branch", hex("t-1"));
        let log = down.join(".git/logs").join(&private);
        let (planted, at) = (canary.clone(), log.clone());
        BEFORE_PUBLISH.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(move |_: &Path| {
                std::fs::create_dir_all(at.parent().unwrap()).unwrap();
                std::fs::hard_link(&planted, &at).unwrap();
            }))
        });
        let fetch = fetch_with("file");
        let reach = look(&down, Some(&fetch), &tip, 0);
        BEFORE_PUBLISH.with(|hook| *hook.borrow_mut() = None);
        assert_eq!(
            std::fs::read_to_string(&canary).unwrap(),
            "keep\n",
            "nothing appended through the planted link"
        );
        assert_eq!(reach, CheckpointReach::Fetched(private.clone()));
        assert!(refs(&down).contains(&format!("{tip} {private}")));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-5325: a checkout whose refs are in reftable is refused before anything is fetched (the node writes its refs as files); one
    /// that says `files` outright is fetched.
    #[test]
    fn a_reftable_checkout_is_refused_and_files_is_fetched() {
        let (root, tip) = remote_and_clone("reftable");
        // As in `a_shallow_checkpoint_fetch_keeps_the_checkout_boundary`: git's own transport without a `file:///C:/...` address.
        git(
            &root,
            &[
                "clone",
                "-q",
                "--no-local",
                "--ref-format=reftable",
                "--branch=main",
                "up",
                "rt",
            ],
        );
        let rt = root.join("rt");
        let before = refs(&rt);
        assert!(matches!(
            Snapshot::prepare(&rt, None, Instant::now() + LOADED),
            Err(GitError::PrivateRef(
                crate::git::PrivateRefRefusal::Reftable
            ))
        ));
        let fetch = fetch_with("file");
        assert_ne!(
            look(&rt, Some(&fetch), &tip, 0),
            CheckpointReach::Fetched(format!("refs/agora/checkpoint/{}/branch", hex("t-1")))
        );
        assert_eq!(refs(&rt), before, "nothing written");
        let down = root.join("down");
        git(&down, &["config", "core.repositoryFormatVersion", "1"]);
        git(&down, &["config", "extensions.refStorage", "files"]);
        assert_eq!(
            look(&down, Some(&fetch), &tip, 0),
            CheckpointReach::Fetched(format!("refs/agora/checkpoint/{}/branch", hex("t-1")))
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A checkpoint with commits and no branch fetches the commits themselves.
    #[test]
    fn a_checkpoint_without_a_branch_fetches_its_commits() {
        let (root, tip) = remote_and_clone("commits");
        let down = root.join("down");
        git(
            &root.join("up"),
            &["config", "uploadpack.allowAnySHA1InWant", "true"],
        );
        let fetch = fetch_with("file");
        let reach = checkpoint_look(
            &down,
            "p",
            "t-1",
            std::slice::from_ref(&tip),
            "",
            Some(&fetch),
            0,
        )
        .unwrap();
        assert_eq!(reach, CheckpointReach::Reachable);
        assert!(refs(&down).contains(&format!("refs/agora/checkpoint/{}/commit-0", hex("t-1"))));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// With the node's own transports, a remote that is a folder (`file`) or a command (`ext::`) is never fetched from, also when the
    /// checkout's config would allow it.
    #[test]
    fn a_folder_or_command_remote_is_refused_with_the_nodes_transports() {
        let (root, tip) = remote_and_clone("transports");
        let down = root.join("down");
        let before = refs(&down);
        let fetch = node_fetch();
        assert_eq!(
            look(&down, Some(&fetch), &tip, 0),
            CheckpointReach::Missing(tip.clone())
        );
        let marker = root.join("ran");
        let script = root.join("ext.sh");
        std::fs::write(&script, format!("#!/bin/sh\ntouch '{}'\n", slash(&marker))).unwrap();
        let _ = Command::new("chmod").arg("755").arg(&script).status();
        let ext = format!("ext::{}", slash(&script));
        assert!(url_ok(&ext));
        git(&down, &["remote", "set-url", "origin", &ext]);
        assert_eq!(
            look(&down, Some(&fetch), &tip, 0),
            CheckpointReach::Missing(tip.clone())
        );
        assert!(!marker.exists(), "the ext:: command never ran");
        // GIT_ALLOW_PROTOCOL overrides the checkout's own protocol settings (which also stop the fetch on their own, below).
        let (status, _) = {
            let mut command = git_in(&down);
            command.command.env("GIT_ALLOW_PROTOCOL", ALLOWED);
            let url = format!("file://{}", root.join("up").display());
            super::super::bounded(
                command,
                &[
                    "-c",
                    "protocol.file.allow=always",
                    "fetch",
                    "--quiet",
                    &url,
                    "+refs/heads/feat:refs/agora/x",
                ],
                Instant::now() + LOADED,
                0,
            )
            .unwrap()
        };
        assert!(!status.success());
        assert_eq!(refs(&down), before);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A checkout whose own config sets a key that runs a program or changes how git connects is not fetched from; the same key in the
    /// person's global config would not stop it (only scopes `local` and `worktree` count).
    #[test]
    fn a_checkout_whose_config_runs_a_program_is_not_fetched_from() {
        let fetch = fetch_with("file");
        for (key, value) in [
            ("core.sshCommand", "touch ran"),
            ("credential.helper", "!touch ran"),
            ("url.file:///elsewhere/.insteadOf", "x"),
            ("http.proxy", "http://127.0.0.1:1"),
            ("protocol.file.allow", "always"),
            ("fetch.bundleURI", "/etc/hostname"),
            ("transfer.bundleURI", "true"),
            ("bundle.version", "1"),
        ] {
            let (root, tip) = remote_and_clone("config");
            let down = root.join("down");
            git(&down, &["config", key, value]);
            assert_eq!(
                look(&down, Some(&fetch), &tip, 0),
                CheckpointReach::Missing(tip.clone()),
                "{key}"
            );
            assert!(!refs(&down).contains("refs/agora/"), "{key}");
            let _ = std::fs::remove_dir_all(&root);
        }
        assert!(
            super::super::repository_filters(b"global\0core.sshcommand\0")
                .is_some_and(|k| k.is_empty())
        );
    }

    /// `fetch.bundleURI` written into the checkout's config after the node read it (the T8b window) still copies nothing in: the fetch's
    /// own `-c fetch.bundleURI=` wins, so the bundle is never imported (no `refs/bundles/`, no object) and nothing lands under
    /// `objects/bundles` (agora-ac F1).
    #[test]
    fn a_bundle_uri_in_the_checkouts_config_is_never_followed() {
        let (root, tip) = remote_and_clone("bundle");
        let up = root.join("up");
        let down = root.join("down");
        let bundle = root.join("x.bundle");
        git(
            &up,
            &["bundle", "create", "-q", bundle.to_str().unwrap(), "feat"],
        );
        git(
            &down,
            &["config", "fetch.bundleURI", bundle.to_str().unwrap()],
        );
        let mut command = git_in(&down);
        command.command.env("GIT_ALLOW_PROTOCOL", ALLOWED);
        let refspec = format!(
            "+refs/heads/feat:refs/agora/checkpoint/{}/branch",
            hex("t-1")
        );
        let args = fetch_args("https://127.0.0.1:9/r.git", &[refspec]);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let (status, _) =
            super::super::bounded(command, &args, Instant::now() + LOADED, 0).unwrap();
        assert!(!status.success(), "nothing listens there");
        let after = refs(&down);
        assert!(
            !after.contains("refs/bundles/") && !after.contains("refs/agora/"),
            "{after}"
        );
        let mut held = Command::new("git");
        held.arg("-C")
            .arg(&down)
            .args(["cat-file", "-e", &format!("{tip}^{{commit}}")]);
        let held = away_from_the_person(&mut held).status().unwrap();
        assert!(!held.success(), "the bundle's commit was not imported");
        let bundles = down.join(".git/objects/bundles");
        assert!(!bundles.exists() || std::fs::read_dir(&bundles).unwrap().next().is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The remote: the branch's configured one, else the only one; two remotes and none configured, or a configured `.`, fetch nothing.
    #[test]
    fn the_remote_is_the_branchs_own_or_the_only_one() {
        let (root, tip) = remote_and_clone("remote");
        let down = root.join("down");
        let fetch = fetch_with("file");
        git(&down, &["remote", "add", "second", "file:///nowhere"]);
        assert_eq!(
            look(&down, Some(&fetch), &tip, 0),
            CheckpointReach::Missing(tip.clone())
        );
        git(&down, &["config", "branch.feat.remote", "."]);
        assert_eq!(
            look(&down, Some(&fetch), &tip, 0),
            CheckpointReach::Missing(tip.clone())
        );
        git(&down, &["config", "branch.feat.remote", "origin"]);
        assert_eq!(
            look(&down, Some(&fetch), &tip, 0),
            CheckpointReach::Fetched(format!("refs/agora/checkpoint/{}/branch", hex("t-1")))
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// At most six fetches a minute per project, counted when they start (failed ones too); another project has its own count.
    #[test]
    fn fetches_are_bounded_per_project() {
        let fetch = node_fetch();
        for i in 0..6 {
            assert!(fetch.take("p", 1_000 + i));
        }
        assert!(!fetch.take("p", 2_000));
        assert!(fetch.take("q", 2_000));
        assert!(fetch.take("p", 61_000));
        // The seventh look, once the bound is reached, fetches nothing.
        let (root, tip) = remote_and_clone("bound");
        let down = root.join("down");
        let files = fetch_with("file");
        for _ in 0..6 {
            assert!(files.take("p", 0));
        }
        assert_eq!(
            look(&down, Some(&files), &tip, 1),
            CheckpointReach::Missing(tip.clone())
        );
        assert!(!refs(&down).contains("refs/agora/"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_url_that_is_an_option_or_holds_a_space_is_refused() {
        assert!(url_ok("https://h/r.git"));
        assert!(url_ok("git@h:org/r.git"));
        // t-3596 F2: a name without a `/` could be a legacy remotes or branches file of the checkout's.
        assert!(!url_ok("git@h:r.git"));
        assert!(!url_ok(""));
        assert!(!url_ok("--upload-pack=x"));
        assert!(!url_ok("https://h/r .git"));
        assert!(!url_ok("https://h/\nr"));
    }

    /// t-3596: `core.sshCommand` written into the checkout's config after the node checked it and before the fetch (the window an
    /// agent can time with inotify) is never run: the fetch is told which ssh command to run from what an agent cannot write. The same
    /// key there before the check still refuses the fetch, and nothing runs.
    #[test]
    fn an_ssh_command_written_after_the_config_check_is_never_run() {
        let (root, tip) = remote_and_clone("ssh-window");
        let down = root.join("down");
        // Nothing listens on port 9: the node's own ssh, if it is run, fails at once.
        git(
            &down,
            &["remote", "set-url", "origin", "ssh://127.0.0.1:9/r.git"],
        );
        let marker = root.join("ran");
        let script = root.join("planted-ssh.sh");
        std::fs::write(
            &script,
            format!("#!/bin/sh\ntouch '{}'\nexit 1\n", slash(&marker)),
        )
        .unwrap();
        let _ = Command::new("chmod").arg("755").arg(&script).status();
        let planted = slash(&script);
        let fetch = node_fetch();
        // Control: written before the check, the key refuses the fetch.
        git(&down, &["config", "core.sshCommand", &planted]);
        assert_eq!(
            look(&down, Some(&fetch), &tip, 0),
            CheckpointReach::Missing(tip.clone())
        );
        assert!(!marker.exists(), "refused before any ssh ran");
        git(&down, &["config", "--unset", "core.sshCommand"]);
        // Written in the window: after the check, before the fetch.
        BEFORE_FETCH.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(move |checkout: &Path| {
                let config = checkout.join(".git/config");
                let mut text = std::fs::read_to_string(&config).unwrap();
                text.push_str(&format!("[core]\n\tsshCommand = {planted}\n"));
                std::fs::write(&config, text).unwrap();
            }));
        });
        let reach = look(&down, Some(&fetch), &tip, 0);
        BEFORE_FETCH.with(|hook| *hook.borrow_mut() = None);
        assert_eq!(reach, CheckpointReach::Missing(tip.clone()));
        assert!(
            !marker.exists(),
            "the ssh command written in the window ran"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-3596: the ssh command given to the fetch is the person's (system, global or command-line scope, the last one), never the
    /// checkout's own; a malformed answer fails closed; a program from `GIT_SSH` stays one word for the shell.
    #[test]
    fn the_fetchs_ssh_command_comes_from_outside_the_checkout() {
        let last =
            |out: &[u8]| outside_checkout(out).map(|kept| kept.into_iter().last().map(|e| e.value));
        let out = b"system\0core.sshcommand\nold\0global\0core.sshcommand\nssh -i k\0local\0core.sshcommand\nplanted\0";
        assert_eq!(last(out), Some(Some("ssh -i k".to_owned())));
        assert_eq!(
            last(b"local\0core.sshcommand\na\0worktree\0core.sshcommand\nb\0"),
            Some(None)
        );
        assert_eq!(last(b""), Some(None));
        assert_eq!(last(b"global\0core.sshcommand-no-value\0"), None);
        assert_eq!(last(b"global\0core.sshcommand\nx\0dangling"), None);
        assert_eq!(shell_quoted("/opt/my ssh/plink"), "'/opt/my ssh/plink'");
        assert_eq!(shell_quoted("it's"), r"'it'\''s'");
    }

    /// t-3596 F1: the fetch's helper list starts empty and then holds the person's helpers (system and global, in git's order,
    /// URL-specific ones under their own key) and none of the checkout's; the command line's are left to git, which reads them later.
    #[test]
    fn the_fetchs_credential_helpers_are_the_persons_own() {
        let out = b"system\0credential.helper\ncache\0global\0credential.https://h.example.helper\n!gh auth git-credential\0\
local\0credential.helper\n!planted\0worktree\0credential.https://h.example.helper\n!planted\0command\0credential.helper\nstore\0";
        let kept: Vec<(String, String)> = outside_checkout(out)
            .unwrap()
            .into_iter()
            .filter(|entry| entry.scope != "command")
            .map(|entry| (entry.key, entry.value))
            .collect();
        let pair = |k: &str, v: &str| (k.to_owned(), v.to_owned());
        assert_eq!(
            credential_env(&kept),
            [
                pair("credential.helper", ""),
                pair("credential.helper", "cache"),
                pair(
                    "credential.https://h.example.helper",
                    "!gh auth git-credential"
                ),
            ]
        );
        assert_eq!(credential_env(&[]), [pair("credential.helper", "")]);
    }

    /// A server on 127.0.0.1 that answers every request with 401, so git asks its credential helpers. Its port.
    fn unauthorized_server() -> u16 {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut seen = Vec::new();
                let mut buf = [0u8; 1024];
                while !seen.windows(4).any(|w| w == b"\r\n\r\n") {
                    match stream.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => seen.extend_from_slice(&buf[..n]),
                    }
                }
                let _ = stream.write_all(
                    b"HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"r\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
            }
        });
        port
    }

    /// A shell script at `root/<name>.sh` that creates `root/<name>.ran`. Its path and the marker's.
    fn marker_script(root: &Path, name: &str) -> (String, std::path::PathBuf) {
        let marker = root.join(format!("{name}.ran"));
        let script = root.join(format!("{name}.sh"));
        std::fs::write(
            &script,
            format!("#!/bin/sh\ntouch '{}'\nexit 0\n", slash(&marker)),
        )
        .unwrap();
        let _ = Command::new("chmod").arg("755").arg(&script).status();
        (slash(&script), marker)
    }

    /// The look with `config` appended to the checkout's `.git/config` in the window: after the node's check, before the fetch.
    fn look_writing_in_the_window(
        down: &Path,
        fetch: &CheckpointFetch,
        tip: &str,
        config: String,
    ) -> CheckpointReach {
        BEFORE_FETCH.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(move |checkout: &Path| {
                let path = checkout.join(".git/config");
                let mut text = std::fs::read_to_string(&path).unwrap();
                text.push_str(&config);
                std::fs::write(&path, text).unwrap();
            }));
        });
        let reach = look(down, Some(fetch), tip, 0);
        BEFORE_FETCH.with(|hook| *hook.borrow_mut() = None);
        reach
    }

    /// t-3596 F1: a `credential.helper` written into the checkout's config in the window, plain or for the remote's URL, is never run
    /// when the server answers 401; the same server does start a helper git is given (the control), and one written before the
    /// check still refuses the fetch.
    #[test]
    fn a_credential_helper_written_after_the_config_check_is_never_run() {
        let (root, tip) = remote_and_clone("credential-window");
        let down = root.join("down");
        let url = format!("http://127.0.0.1:{}/r.git", unauthorized_server());
        git(&down, &["remote", "set-url", "origin", &url]);
        let fetch = fetch_with("http");
        // Control: a 401 from this server starts the helpers git is given.
        let (given, given_ran) = marker_script(&root, "given");
        let mut control = Command::new("git");
        control.arg("-C").arg(&down).args([
            "-c",
            "credential.helper=",
            "-c",
            &format!("credential.helper=!{given}"),
            "ls-remote",
            &url,
        ]);
        let _ = away_from_the_person(&mut control).output().unwrap();
        assert!(given_ran.exists(), "the server's 401 starts a helper");
        // Written before the check, the key refuses the fetch.
        let (before, before_ran) = marker_script(&root, "before");
        git(
            &down,
            &["config", "credential.helper", &format!("!{before}")],
        );
        assert_eq!(
            look(&down, Some(&fetch), &tip, 0),
            CheckpointReach::Missing(tip.clone())
        );
        assert!(!before_ran.exists(), "refused before any helper ran");
        git(&down, &["config", "--unset", "credential.helper"]);
        // Written in the window: the plain key, then the remote's URL-specific one.
        let (plain, plain_ran) = marker_script(&root, "plain");
        let reach = look_writing_in_the_window(
            &down,
            &fetch,
            &tip,
            format!("[credential]\n\thelper = !{plain}\n"),
        );
        assert_eq!(reach, CheckpointReach::Missing(tip.clone()));
        assert!(!plain_ran.exists(), "the helper written in the window ran");
        let (scoped, scoped_ran) = marker_script(&root, "scoped");
        git(&down, &["config", "--remove-section", "credential"]);
        let reach = look_writing_in_the_window(
            &down,
            &fetch,
            &tip,
            format!("[credential \"{url}\"]\n\thelper = !{scoped}\n"),
        );
        assert_eq!(reach, CheckpointReach::Missing(tip.clone()));
        assert!(
            !scoped_ran.exists(),
            "the URL-specific helper written in the window ran"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-3596 F1: with alternates in the checkout, a `core.alternateRefsCommand` written into its config in the window is never run,
    /// and the fetch still brings the checkpoint in; the same key does run in a plain fetch (the control).
    #[test]
    fn an_alternate_refs_command_written_after_the_config_check_is_never_run() {
        let (root, tip) = remote_and_clone("alternates-window");
        // A checkout whose alternates the node recorded (as for a shared clone it made), lending objects from `lend`, which lacks
        // the checkpoint: the fetch's negotiation asks for the alternate's refs.
        let data = root.join("data");
        std::fs::create_dir_all(&data).unwrap();
        super::super::trusted_alternates::set_test_data(&data);
        git(&root, &["clone", "-q", "down", "lend"]);
        git(&root, &["clone", "-q", "--shared", "lend", "shared"]);
        let down = root.join("shared");
        let up = root.join("up");
        git(&down, &["remote", "set-url", "origin", &slash(&up)]);
        super::super::trusted_alternates::Baseline::capture(&down)
            .unwrap()
            .save(&data)
            .unwrap();
        let (planted, planted_ran) = marker_script(&root, "alternates");
        let fetch = fetch_with("file");
        let reach = look_writing_in_the_window(
            &down,
            &fetch,
            &tip,
            format!("[core]\n\talternateRefsCommand = {planted}\n"),
        );
        assert!(matches!(reach, CheckpointReach::Fetched(_)), "{reach:?}");
        assert!(
            !planted_ran.exists(),
            "the alternate refs command written in the window ran"
        );
        // Control: git runs that key in a plain fetch from the same checkout.
        git(&up, &["commit", "-q", "--allow-empty", "-m", "c"]);
        git(&down, &["fetch", "-q", &slash(&up), "feat:refs/control"]);
        assert!(planted_ran.exists(), "a plain fetch runs the key");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-3596 F2: a `remote.<url>.*` key for exactly the fetch's URL, from any scope, is found; another remote's is not; a key that
    /// does not read fails closed.
    #[test]
    fn a_remote_keyed_by_the_fetchs_url_is_found() {
        let url = "ssh://h/r.git";
        assert_eq!(
            names_remote(b"remote.origin.url\0remote.ssh://h/r.git.uploadpack\0", url),
            Some(true)
        );
        assert_eq!(
            names_remote(b"remote.origin.url\0remote.ssh://h/r.git.x.url\0", url),
            Some(false)
        );
        assert_eq!(names_remote(b"", url), Some(false));
        // t-3596 F3: `remote.pushDefault` (a common global key) names no remote.
        assert_eq!(
            names_remote(b"remote.pushdefault\0remote.origin.url\0", url),
            Some(false)
        );
        assert_eq!(
            names_remote(b"remote.pushdefault\0remote.ssh://h/r.git.url\0", url),
            Some(true)
        );
        assert_eq!(names_remote(b"remote\0", url), None);
        assert_eq!(names_remote(b"remote.\xff.url\0", url), None);
    }

    /// The fetch's 3 s deadline ends what git started too, not only git (follow-ups: "A git the node bounds stops only `git.exe` on
    /// Windows"): an ssh that never answers is stopped at the deadline with its own children, and the look comes back then.
    #[test]
    fn the_deadline_ends_what_the_fetch_started() {
        let (root, tip) = remote_and_clone("deadline-tree");
        let down = root.join("down");
        git(
            &down,
            &["remote", "set-url", "origin", "ssh://127.0.0.1/r.git"],
        );
        let pid_file = root.join("ssh.pid");
        let stub = root.join("ssh-sleeps.sh");
        // Its own process id as the system knows it (Git for Windows' sh: `/proc/$$/winpid`), then a wait far past the deadline.
        std::fs::write(
            &stub,
            format!(
                "#!/bin/sh\ncat /proc/$$/winpid > '{p}' 2>/dev/null || echo $$ > '{p}'\nsleep 30\n",
                p = slash(&pid_file)
            ),
        )
        .unwrap();
        let _ = Command::new("chmod").arg("755").arg(&stub).status();
        TEST_SSH.with(|ssh| *ssh.borrow_mut() = Some(slash(&stub)));
        let fetch = CheckpointFetch::new();
        // The node's own deadline, which this test is about. On a loaded machine the checks before the fetch can use it up before ssh
        // starts (t-10871): such a look shows nothing about what the deadline ends, so it is asked again (a minute later by the limit's
        // own clock) until ssh started, within a generous bound.
        let until = Instant::now() + Duration::from_secs(120);
        let mut attempt = 0u64;
        loop {
            let _ = std::fs::remove_file(&pid_file);
            let began = Instant::now();
            // The fetch ran out of time: said so to the person, not that the copy lacks the work.
            assert_eq!(
                checkpoint_look(
                    &down,
                    "p",
                    "t-1",
                    std::slice::from_ref(&tip),
                    "feat",
                    Some(&fetch),
                    attempt * 2 * MINUTE_MS
                ),
                Err(GitError::TimedOut)
            );
            let took = began.elapsed();
            assert!(
                took < agora_platform::GIT_LOOK_DEADLINE
                    + DEADLINE
                    + std::time::Duration::from_secs(3),
                "the look came back after {took:?}"
            );
            attempt += 1;
            let started = std::fs::read_to_string(&pid_file)
                .ok()
                .and_then(|p| p.trim().parse::<u32>().ok());
            if started.is_some() || Instant::now() >= until {
                break;
            }
        }
        TEST_SSH.with(|ssh| *ssh.borrow_mut() = None);
        let pid: u32 = std::fs::read_to_string(&pid_file)
            .expect("the ssh stub ran")
            .trim()
            .parse()
            .unwrap();
        let gone_by = Instant::now() + std::time::Duration::from_secs(5);
        while agora_platform::process_start_time(pid).is_some() && Instant::now() < gone_by {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let left = agora_platform::process_start_time(pid).is_some();
        if left {
            let _ = agora_platform::terminate_process(pid);
        }
        assert!(!left, "the ssh git started outlived the fetch's deadline");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Git Credential Manager's own `GCM_INTERACTIVE` beats `credential.interactive=never`, so a person who set it to `always` could get
    /// a GCM window on a 401 during this background fetch (follow-ups, agora-ac and white/agent-85, 2026-12-07). The fetch sets it to
    /// `never` for everything it starts: what git starts (here its ssh, as a credential helper would be) sees `never`.
    #[test]
    fn what_the_fetch_starts_is_told_never_to_ask() {
        let (root, tip) = remote_and_clone("gcm-never");
        let down = root.join("down");
        git(
            &down,
            &["remote", "set-url", "origin", "ssh://127.0.0.1/r.git"],
        );
        let seen = root.join("gcm.txt");
        let stub = root.join("ssh-env.sh");
        std::fs::write(
            &stub,
            format!(
                "#!/bin/sh\necho \"${{GCM_INTERACTIVE-unset}}\" > '{}'\nexit 1\n",
                slash(&seen)
            ),
        )
        .unwrap();
        let _ = Command::new("chmod").arg("755").arg(&stub).status();
        TEST_SSH.with(|ssh| *ssh.borrow_mut() = Some(slash(&stub)));
        let reach = look(&down, Some(&node_fetch()), &tip, 0);
        TEST_SSH.with(|ssh| *ssh.borrow_mut() = None);
        assert_eq!(reach, CheckpointReach::Missing(tip.clone()));
        assert_eq!(
            std::fs::read_to_string(&seen)
                .expect("the ssh stub ran")
                .trim(),
            "never"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-3596 F2: over ssh, a `remote.<url>.url` or `.uploadpack` for the fetch's own URL set before the check refuses the fetch (no ssh
    /// runs), and an upload program written in the window is never asked for: the server is asked for `git-upload-pack` (the control
    /// shows what a plain fetch asks for).
    #[test]
    fn a_remote_keyed_by_the_fetchs_url_never_redirects_or_changes_the_upload_program() {
        let (root, tip) = remote_and_clone("remote-url-window");
        let down = root.join("down");
        let url = "ssh://127.0.0.1/r.git";
        git(&down, &["remote", "set-url", "origin", url]);
        let log = root.join("ssh.log");
        let stub = root.join("ssh-stub.sh");
        std::fs::write(
            &stub,
            format!("#!/bin/sh\necho \"$@\" >> '{}'\nexit 1\n", slash(&log)),
        )
        .unwrap();
        let _ = Command::new("chmod").arg("755").arg(&stub).status();
        TEST_SSH.with(|ssh| *ssh.borrow_mut() = Some(slash(&stub)));
        let fetch = node_fetch();
        let asked = || std::fs::read_to_string(&log).unwrap_or_default();
        // Control: the server is asked for git-upload-pack on the URL's path.
        assert_eq!(
            look(&down, Some(&fetch), &tip, 0),
            CheckpointReach::Missing(tip.clone())
        );
        assert!(
            asked().contains("127.0.0.1 git-upload-pack '/r.git'"),
            "{}",
            asked()
        );
        // Set before the check, either key refuses the fetch before any ssh runs.
        for (name, value) in [
            ("url", "ssh://evil.example/other.git"),
            ("uploadpack", "evil"),
        ] {
            let _ = std::fs::remove_file(&log);
            let key = format!("remote.{url}.{name}");
            git(&down, &["config", &key, value]);
            assert_eq!(
                look(&down, Some(&fetch), &tip, 0),
                CheckpointReach::Missing(tip.clone())
            );
            assert_eq!(asked(), "", "{name}: refused before ssh");
            git(&down, &["config", "--unset", &key]);
        }
        // Written in the window, the upload program is not the one asked for.
        let _ = std::fs::remove_file(&log);
        let reach = look_writing_in_the_window(
            &down,
            &fetch,
            &tip,
            format!("[remote \"{url}\"]\n\tuploadpack = evil\n"),
        );
        TEST_SSH.with(|ssh| *ssh.borrow_mut() = None);
        assert_eq!(reach, CheckpointReach::Missing(tip.clone()));
        assert!(asked().contains("git-upload-pack '/r.git'"), "{}", asked());
        assert!(
            !asked().contains("evil"),
            "the planted upload program was asked for: {}",
            asked()
        );
        let _ = std::fs::remove_file(&log);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-3596 F2: a `remote.<url>.fetch` written in the window maps no other ref: only the private ref moves.
    #[test]
    fn a_fetch_refspec_written_after_the_config_check_moves_no_other_ref() {
        let (root, tip) = remote_and_clone("refmap-window");
        let down = root.join("down");
        // As a URL: git ignores a `remote.<name>` section whose name starts with `/`.
        let url = format!("file://{}", root.join("up").display());
        git(&down, &["remote", "set-url", "origin", &url]);
        let before = refs(&down);
        let fetch = fetch_with("file");
        let reach = look_writing_in_the_window(
            &down,
            &fetch,
            &tip,
            format!("[remote \"{url}\"]\n\tfetch = +refs/heads/*:refs/heads/stolen/*\n"),
        );
        let private = format!("refs/agora/checkpoint/{}/branch", hex("t-1"));
        assert_eq!(reach, CheckpointReach::Fetched(private.clone()));
        let after = refs(&down);
        let others: Vec<&str> = after.lines().filter(|l| !l.ends_with(&private)).collect();
        assert_eq!(others.join("\n"), before, "only the private ref moved");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A repository `root/<name>` whose branch `feat` holds one commit of its own, for a fetch sent there instead. Its URL and tip.
    fn other_repository(root: &Path, name: &str) -> (String, String) {
        let other = root.join(name);
        std::fs::create_dir_all(&other).unwrap();
        git(&other, &["init", "-q", "-b", "feat"]);
        git(&other, &["commit", "-q", "--allow-empty", "-m", "other"]);
        (
            format!("file://{}", slash(&other)),
            git(&other, &["rev-parse", "HEAD"]),
        )
    }

    /// The follow-up of t-3596: a `remote.<url>.url` or a `url.<base>.insteadOf` written into the checkout's config in the window, for the
    /// fetch's exact URL or a prefix of the fetch's own remote name, never sends the fetch to another repository: the private ref holds
    /// the checkpoint's own tip. The same keys do send a plain fetch by that URL there (the control).
    #[test]
    fn a_remote_url_or_rewrite_written_after_the_config_check_never_redirects() {
        let (root, tip) = remote_and_clone("redirect-window");
        let down = root.join("down");
        // As a URL: git ignores a `remote.<name>` section whose name starts with `/`.
        let url = format!("file://{}", slash(&root.join("up")));
        git(&down, &["remote", "set-url", "origin", &url]);
        let (other, other_tip) = other_repository(&root, "other");
        let fetch = fetch_with("file");
        let private = format!("refs/agora/checkpoint/{}/branch", hex("t-1"));
        for (what, config) in [
            ("remote.<url>.url", format!("[remote \"{url}\"]\n\turl = {other}\n")),
            ("url.<base>.insteadOf", format!("[url \"{other}\"]\n\tinsteadOf = {url}\n")),
            (
                "insteadOf for the fetch's own remote name and URL",
                format!("[url \"{other}\"]\n\tinsteadOf = agora-cpf-\n\tinsteadOf = agora\n\tinsteadOf = a\n"),
            ),
            (
                "all of them, with legacy remote files",
                format!(
                    "[remote \"{url}\"]\n\turl = {other}\n[url \"{other}\"]\n\tinsteadOf = {url}\n\tinsteadOf = agora-cpf-\n"
                ),
            ),
        ] {
            let before = std::fs::read_to_string(down.join(".git/config")).unwrap();
            if what == "all of them, with legacy remote files" {
                // Read by git only for a remote name with no `/`, and only when the config does not define that remote.
                for dir in ["remotes", "branches"] {
                    std::fs::create_dir_all(down.join(".git").join(dir)).unwrap();
                    for name in ["origin", "agora-cpf-", "agora"] {
                        std::fs::write(down.join(".git").join(dir).join(name), format!("URL: {other}\n{other}\n")).unwrap();
                    }
                }
            }
            let reach = look_writing_in_the_window(&down, &fetch, &tip, config);
            assert_eq!(reach, CheckpointReach::Fetched(private.clone()), "{what}");
            assert_eq!(git(&down, &["rev-parse", &private]), tip, "{what}: fetched from elsewhere");
            // Control: the key sends a plain fetch by that URL to the other repository.
            if what != "insteadOf for the fetch's own remote name and URL" && what != "all of them, with legacy remote files" {
                git(&down, &["-c", "protocol.file.allow=always", "fetch", "-q", "--refmap=", &url, "+refs/heads/feat:refs/control"]);
                assert_eq!(git(&down, &["rev-parse", "refs/control"]), other_tip, "{what}: the control");
                git(&down, &["update-ref", "-d", "refs/control"]);
            }
            std::fs::write(down.join(".git/config"), before).unwrap();
            git(&down, &["update-ref", "-d", &private]);
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Count requests to the fixture, not other local connections (including a preview's TLS check).
    /// The two proxy controls send an absolute URI and the direct control sends a path.
    fn counting_listener() -> (u16, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        use std::io::{BufRead, BufReader, Read};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = seen.clone();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                if stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .is_err()
                {
                    continue;
                }
                let mut line = Vec::new();
                if BufReader::new((&mut stream).take(256))
                    .read_until(b'\n', &mut line)
                    .is_err()
                {
                    continue;
                }
                let Some(target) = line
                    .strip_prefix(b"GET ")
                    .and_then(|r| r.split(|&b| b == b' ').next())
                else {
                    continue;
                };
                if target.ends_with(b"/r.git/info/refs?service=git-upload-pack") {
                    count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                }
            }
        });
        (port, seen)
    }

    #[test]
    fn only_a_request_for_the_fixture_counts() {
        use std::io::{Read, Write};
        let (port, seen) = counting_listener();
        let offer = |bytes: &[u8]| {
            let mut socket = std::net::TcpStream::connect(("127.0.0.1", port)).expect("fixture");
            socket
                .set_read_timeout(Some(Duration::from_secs(5)))
                .expect("timeout");
            if !bytes.is_empty() {
                let _ = socket.write_all(bytes);
            }
            let _ = socket.shutdown(std::net::Shutdown::Write);
            // The listener counts before closing, so no sleeps are needed.
            let mut end = [0];
            match socket.read(&mut end) {
                Ok(0) => {}
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted
                    ) => {}
                other => panic!("listener did not close: {other:?}"),
            }
            seen.load(std::sync::atomic::Ordering::SeqCst)
        };
        assert_eq!(offer(b""), 0);
        assert_eq!(offer(b"\x16\x03\x01"), 0);
        assert_eq!(offer(b"GET / HTTP/1.1\r\n\r\n"), 0);
        assert_eq!(
            offer(b"GET /r.git/info/refs?service=git-upload-pack HTTP/1.1\r\n\r\n"),
            1
        );
        assert_eq!(offer(b"GET http://127.0.0.1:1234/r.git/info/refs?service=git-upload-pack HTTP/1.1\r\n\r\n"),2);
    }

    /// The follow-up of t-3596: a `remote.<url>.proxy` written into the checkout's config in the window is never connected to; the
    /// fetch goes to the server itself. The same key does send a plain fetch by that URL through the proxy (the control).
    #[test]
    fn a_remote_proxy_written_after_the_config_check_is_never_used() {
        let (root, tip) = remote_and_clone("proxy-window");
        let down = root.join("down");
        let url = format!("http://127.0.0.1:{}/r.git", unauthorized_server());
        git(&down, &["remote", "set-url", "origin", &url]);
        let (proxy, offered) = counting_listener();
        let fetch = fetch_with("http");
        let config = format!("[remote \"{url}\"]\n\tproxy = http://127.0.0.1:{proxy}\n");
        let before = std::fs::read_to_string(down.join(".git/config")).unwrap();
        let reach = look_writing_in_the_window(&down, &fetch, &tip, config);
        assert_eq!(reach, CheckpointReach::Missing(tip.clone()));
        assert_eq!(
            offered.load(std::sync::atomic::Ordering::SeqCst),
            0,
            "the planted proxy was used"
        );
        // Control: a plain fetch by that URL goes through it.
        let mut control = Command::new("git");
        control.arg("-C").arg(&down).args(["ls-remote", &url]);
        let _ = away_from_the_person(&mut control).output().unwrap();
        assert!(
            offered.load(std::sync::atomic::Ordering::SeqCst) > 0,
            "the control's proxy"
        );
        std::fs::write(down.join(".git/config"), before).unwrap();
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-5306: the checkout's own config files a window test writes: the repository's, and the worktree's (with
    /// `extensions.worktreeConfig` on, so git reads it).
    const WINDOW_FILES: [&str; 2] = [".git/config", ".git/config.worktree"];

    /// Appends `config` to `file` of the checkout (one of [`WINDOW_FILES`]); for the worktree's file, `extensions.worktreeConfig` is
    /// turned on first. The checkout's config as it was before, to put back with [`window_restore`].
    fn window_append(down: &Path, file: &str, config: &str) -> String {
        let before = std::fs::read_to_string(down.join(".git/config")).unwrap();
        if file.ends_with(".worktree") {
            git(down, &["config", "extensions.worktreeConfig", "true"]);
        }
        let path = down.join(file);
        let mut text = std::fs::read_to_string(&path).unwrap_or_default();
        text.push_str(config);
        std::fs::write(&path, text).unwrap();
        before
    }

    fn window_restore(down: &Path, before: String) {
        std::fs::write(down.join(".git/config"), before).unwrap();
        let _ = std::fs::remove_file(down.join(".git/config.worktree"));
    }

    /// t-5306: the look with `config` appended to `file` in the window, after the node's check and before the fetch. With the worktree's
    /// file, `extensions.worktreeConfig` is on before the look, so the check reads that file too. The checkout's config is put back.
    fn window_write(
        down: &Path,
        fetch: &CheckpointFetch,
        tip: &str,
        file: &'static str,
        config: String,
    ) -> CheckpointReach {
        let before = std::fs::read_to_string(down.join(".git/config")).unwrap();
        if file.ends_with(".worktree") {
            git(down, &["config", "extensions.worktreeConfig", "true"]);
        }
        BEFORE_FETCH.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(move |checkout: &Path| {
                let path = checkout.join(file);
                let mut text = std::fs::read_to_string(&path).unwrap_or_default();
                text.push_str(&config);
                std::fs::write(&path, text).unwrap();
            }));
        });
        let reach = look(down, Some(fetch), tip, 0);
        BEFORE_FETCH.with(|hook| *hook.borrow_mut() = None);
        window_restore(down, before);
        reach
    }

    /// t-5306: a window test's control: `config` in `file` of the checkout, and a plain `git ls-remote url` there, as the person's git
    /// runs it. The checkout's config is put back.
    fn window_control(down: &Path, file: &str, config: &str, url: &str) {
        let before = window_append(down, file, config);
        let mut control = Command::new("git");
        // The loopback fixture CA has no revocation service. Use Git for Windows' bundled OpenSSL
        // backend for this control so Schannel's revocation lookup cannot mask the CA assertion.
        if url.starts_with("https://")
            && agora_platform::platform_key().is_some_and(|key| key.starts_with("windows-"))
        {
            control.args(["-c", "http.sslBackend=openssl"]);
        }
        control.arg("-C").arg(down).args(["ls-remote", url]);
        let _ = away_from_the_person(&mut control).output().unwrap();
        window_restore(down, before);
    }

    /// The heads of the requests a fixture server received.
    type Heads = std::sync::Arc<Mutex<Vec<String>>>;

    /// Reads one request head (up to its empty line) from `stream`; `None` when the stream ends or fails first.
    fn window_head(stream: &mut impl std::io::Read) -> Option<String> {
        let mut seen = Vec::new();
        let mut buf = [0u8; 1024];
        while !seen.windows(4).any(|w| w == b"\r\n\r\n") {
            match stream.read(&mut buf) {
                Ok(0) | Err(_) => return None,
                Ok(n) => seen.extend_from_slice(&buf[..n]),
            }
        }
        Some(String::from_utf8_lossy(&seen).into_owned())
    }

    /// t-5306: a server on 127.0.0.1 that keeps each request's head and answers it with a 401 that sets a cookie. Its port and the heads.
    fn window_recording_server() -> (u16, Heads) {
        use std::io::Write;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let heads = Heads::default();
        let kept = heads.clone();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                if let Some(head) = window_head(&mut stream) {
                    kept.lock().unwrap().push(head);
                }
                let _ = stream.write_all(
                    b"HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"r\"\r\nSet-Cookie: served=fixture; Path=/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
            }
        });
        (port, heads)
    }

    /// t-5306: an https server on 127.0.0.1 whose certificate a CA of the test's own signed (`root/window-ca.pem`, which no system trusts),
    /// counting the requests it reads after a completed handshake and answering each with a 401. Its port, the CA file and the count.
    fn window_https_server(
        root: &Path,
    ) -> (
        u16,
        std::path::PathBuf,
        std::sync::Arc<std::sync::atomic::AtomicUsize>,
    ) {
        use rcgen::{BasicConstraints, CertificateParams, IsCa, Issuer, KeyPair, SanType};
        use std::io::Write;
        use std::sync::Arc;
        let ca_key = KeyPair::generate().unwrap();
        let mut params = CertificateParams::new(Vec::<String>::new()).unwrap();
        params.distinguished_name = rcgen::DistinguishedName::new();
        params
            .distinguished_name
            .push(rcgen::DnType::CommonName, "agora checkpoint fetch test CA");
        params.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
        let ca = params.self_signed(&ca_key).unwrap();
        let issuer = Issuer::from_ca_cert_pem(&ca.pem(), &ca_key).unwrap();
        let leaf_key = KeyPair::generate().unwrap();
        let mut leaf = CertificateParams::new(Vec::<String>::new()).unwrap();
        leaf.subject_alt_names = vec![SanType::IpAddress(std::net::IpAddr::V4(
            std::net::Ipv4Addr::LOCALHOST,
        ))];
        let leaf = leaf.signed_by(&leaf_key, &issuer).unwrap();
        let ca_file = root.join("window-ca.pem");
        std::fs::write(&ca_file, ca.pem()).unwrap();
        let config = Arc::new(
            rustls::ServerConfig::builder_with_provider(Arc::new(
                rustls::crypto::ring::default_provider(),
            ))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(
                vec![leaf.der().clone()],
                rustls::pki_types::PrivateKeyDer::Pkcs8(leaf_key.serialize_der().into()),
            )
            .unwrap(),
        );
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let requests = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = requests.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let config = Arc::clone(&config);
                let count = count.clone();
                std::thread::spawn(move || {
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                    let tls = rustls::ServerConnection::new(config).unwrap();
                    let mut stream = rustls::StreamOwned::new(tls, stream);
                    if window_head(&mut stream).is_some() {
                        count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        let _ = stream.write_all(
                            b"HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"r\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        );
                    }
                });
            }
        });
        (port, ca_file, requests)
    }

    /// t-5306 (t-4618's proof): an `http.proxy` written into the checkout's config or its worktree's config in the window is never
    /// connected to. The same key in the same file sends a plain `git ls-remote` through it (the control).
    #[test]
    fn an_http_proxy_written_in_the_window_is_never_used() {
        let (root, tip) = remote_and_clone("http-proxy-window");
        let down = root.join("down");
        let url = format!("http://127.0.0.1:{}/r.git", unauthorized_server());
        git(&down, &["remote", "set-url", "origin", &url]);
        let fetch = fetch_with("http");
        let mut used = Vec::new();
        for file in WINDOW_FILES {
            let (proxy, offered) = counting_listener();
            let config = format!("[http]\n\tproxy = http://127.0.0.1:{proxy}\n");
            let reach = window_write(&down, &fetch, &tip, file, config.clone());
            assert_eq!(reach, CheckpointReach::Missing(tip.clone()));
            if offered.load(std::sync::atomic::Ordering::SeqCst) != 0 {
                used.push(format!("{file}: the proxy written in the window was used"));
            }
            let seen = offered.load(std::sync::atomic::Ordering::SeqCst);
            window_control(&down, file, &config, &url);
            assert!(
                offered.load(std::sync::atomic::Ordering::SeqCst) > seen,
                "{file}: the control's proxy"
            );
        }
        assert!(used.is_empty(), "{used:#?}");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-5306: an `http.curloptResolve` written in the window never sends the fetch to another address. The remote's host is a name no
    /// resolver knows (`.invalid`), and the planted rule points it at a second server on 127.0.0.1, which must see nothing. The same rule
    /// in the same file sends a plain `git ls-remote` there (the control).
    #[test]
    fn an_http_resolve_written_in_the_window_reaches_no_other_address() {
        let (root, tip) = remote_and_clone("http-resolve-window");
        let down = root.join("down");
        let fetch = fetch_with("http");
        let mut used = Vec::new();
        for file in WINDOW_FILES {
            let (port, offered) = counting_listener();
            let url = format!("http://agora-fixture.invalid:{port}/r.git");
            git(&down, &["remote", "set-url", "origin", &url]);
            let config =
                format!("[http]\n\tcurloptResolve = agora-fixture.invalid:{port}:127.0.0.1\n");
            let reach = window_write(&down, &fetch, &tip, file, config.clone());
            assert_eq!(reach, CheckpointReach::Missing(tip.clone()));
            if offered.load(std::sync::atomic::Ordering::SeqCst) != 0 {
                used.push(format!(
                    "{file}: the address written in the window was used"
                ));
            }
            let seen = offered.load(std::sync::atomic::Ordering::SeqCst);
            window_control(&down, file, &config, &url);
            assert!(
                offered.load(std::sync::atomic::Ordering::SeqCst) > seen,
                "{file}: the control's address"
            );
        }
        assert!(used.is_empty(), "{used:#?}");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-5306: an `http.extraHeader` written in the window is never sent: the server reads every request's head, gets the fetch's
    /// request, and the header is not in it. The same key in the same file adds it to a plain `git ls-remote` (the control).
    #[test]
    fn an_http_extra_header_written_in_the_window_is_never_sent() {
        let (root, tip) = remote_and_clone("http-header-window");
        let down = root.join("down");
        let fetch = fetch_with("http");
        let planted = |heads: &Heads| {
            heads.lock().unwrap().iter().any(|head| {
                head.to_ascii_lowercase()
                    .contains("x-agora-planted: window")
            })
        };
        let mut used = Vec::new();
        for file in WINDOW_FILES {
            let (port, heads) = window_recording_server();
            let url = format!("http://127.0.0.1:{port}/r.git");
            git(&down, &["remote", "set-url", "origin", &url]);
            let config = "[http]\n\textraHeader = X-Agora-Planted: window\n".to_owned();
            let reach = window_write(&down, &fetch, &tip, file, config.clone());
            assert_eq!(reach, CheckpointReach::Missing(tip.clone()));
            assert!(
                !heads.lock().unwrap().is_empty(),
                "{file}: the fetch reached the server"
            );
            if planted(&heads) {
                used.push(format!("{file}: the header written in the window was sent"));
            }
            heads.lock().unwrap().clear();
            window_control(&down, file, &config, &url);
            assert!(planted(&heads), "{file}: the control's header");
        }
        assert!(used.is_empty(), "{used:#?}");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-5306: an `http.cookieFile` with `http.saveCookies` written in the window is neither read nor written: the cookie it holds is not
    /// sent, and the file stays as it was although the server sets a cookie. The same keys in the same file send that cookie with a plain
    /// `git ls-remote` (the control). On the code before t-4618 only the read half failed: git ends on the 401 before curl saves the jar,
    /// so the "not written" half guards a fetch that gets further than this fixture's.
    #[test]
    fn a_cookie_file_written_in_the_window_is_neither_read_nor_written() {
        let (root, tip) = remote_and_clone("http-cookie-window");
        let down = root.join("down");
        let fetch = fetch_with("http");
        let jar_text = "127.0.0.1\tFALSE\t/\tFALSE\t4102444800\tplanted\twindow\n";
        let sent = |heads: &Heads| {
            heads
                .lock()
                .unwrap()
                .iter()
                .any(|head| head.contains("planted=window"))
        };
        let mut used = Vec::new();
        for (i, file) in WINDOW_FILES.into_iter().enumerate() {
            let (port, heads) = window_recording_server();
            let url = format!("http://127.0.0.1:{port}/r.git");
            git(&down, &["remote", "set-url", "origin", &url]);
            let jar = root.join(format!("jar-{i}.txt"));
            std::fs::write(&jar, jar_text).unwrap();
            let config = format!(
                "[http]\n\tcookieFile = {}\n\tsaveCookies = true\n",
                slash(&jar)
            );
            let reach = window_write(&down, &fetch, &tip, file, config.clone());
            assert_eq!(reach, CheckpointReach::Missing(tip.clone()));
            assert!(
                !heads.lock().unwrap().is_empty(),
                "{file}: the fetch reached the server"
            );
            if sent(&heads) {
                used.push(format!(
                    "{file}: the cookie file written in the window was read"
                ));
            }
            if std::fs::read_to_string(&jar).unwrap() != jar_text {
                used.push(format!(
                    "{file}: the cookie file written in the window was written"
                ));
            }
            heads.lock().unwrap().clear();
            window_control(&down, file, &config, &url);
            assert!(sent(&heads), "{file}: the control's cookie");
        }
        assert!(used.is_empty(), "{used:#?}");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-5306: TLS verification turned off (`http.sslVerify = false`) or rooted in another CA (`http.sslCAInfo`) in the window: the
    /// fetch from an https server whose CA nothing trusts still fails on verification, and the server reads no request from it. A plain
    /// `git ls-remote` fails there too (the fixture), and one with the key in the same file gets through (the control).
    #[test]
    fn tls_verification_turned_off_or_rerooted_in_the_window_still_fails() {
        let (root, tip) = remote_and_clone("http-tls-window");
        let down = root.join("down");
        let (port, ca, requests) = window_https_server(&root);
        let url = format!("https://127.0.0.1:{port}/r.git");
        git(&down, &["remote", "set-url", "origin", &url]);
        let read = || requests.load(std::sync::atomic::Ordering::SeqCst);
        // The fixture: unverified, git sends no request.
        window_control(&down, ".git/config", "", &url);
        assert_eq!(read(), 0, "an untrusted certificate was accepted");
        let fetch = fetch_with("https");
        let mut used = Vec::new();
        for file in WINDOW_FILES {
            for config in [
                "[http]\n\tsslVerify = false\n".to_owned(),
                format!("[http]\n\tsslCAInfo = {}\n", slash(&ca)),
            ] {
                let before = read();
                let reach = window_write(&down, &fetch, &tip, file, config.clone());
                assert_eq!(reach, CheckpointReach::Missing(tip.clone()));
                if read() != before {
                    used.push(format!(
                        "{file}: {config:?} written in the window let the fetch through"
                    ));
                }
                let seen = read();
                window_control(&down, file, &config, &url);
                assert!(read() > seen, "{file}: the control's {config:?}");
            }
        }
        assert!(used.is_empty(), "{used:#?}");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-5306 (for t-4618 r3), t-5325: a link in place of a folder on the private ref's reflog path
    /// (`logs/refs/agora/checkpoint/<task in hex>`, a middle component, not the file) is never written through: git appends to a
    /// reflog that exists, so a planted link once had the node write into a file of the agent's choosing. Since t-5325 the node writes
    /// the private ref itself and opens nothing under `logs/`, so the fetch goes on and brings the checkpoint in, and the file where
    /// the link leads stays as it was.
    #[cfg(unix)]
    #[test]
    fn a_linked_reflog_folder_is_never_written_through() {
        let (root, tip) = remote_and_clone("reflog-link");
        let down = root.join("down");
        let fetch = fetch_with("file");
        let outside = root.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("branch"), b"unchanged").unwrap();
        let logs = down.join(".git/logs/refs/agora/checkpoint");
        std::fs::create_dir_all(&logs).unwrap();
        std::os::unix::fs::symlink(&outside, logs.join(hex("t-1"))).unwrap();
        // git would log every ref update with this (agent-207): the node's own write must still log nothing.
        git(&down, &["config", "core.logAllRefUpdates", "always"]);
        let private = format!("refs/agora/checkpoint/{}/branch", hex("t-1"));
        assert_eq!(
            look(&down, Some(&fetch), &tip, 0),
            CheckpointReach::Fetched(private.clone())
        );
        assert_eq!(
            std::fs::read(outside.join("branch")).unwrap(),
            b"unchanged",
            "nothing written where the link leads"
        );
        assert_eq!(
            std::fs::read_dir(&outside).unwrap().count(),
            1,
            "nothing added where the link leads"
        );
        assert!(refs(&down).contains(&format!("{tip} {private}")));
        assert!(
            std::fs::symlink_metadata(logs.join(hex("t-1")))
                .unwrap()
                .file_type()
                .is_symlink(),
            "the planted link is left as it was, not replaced"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The person's own `url.<base>.insteadOf` rules still apply, as git applies them: the longest prefix wins, the first of equal
    /// length, and a URL no rule matches is kept.
    #[test]
    fn the_persons_url_rewrites_are_applied_by_the_node() {
        let rule = |base: &str, prefix: &str| ConfigEntry {
            scope: "global".into(),
            key: format!("url.{base}.insteadof"),
            value: prefix.into(),
        };
        let rules = [
            rule("git@github.com:", "https://github.com/"),
            rule("ssh://mirror/", "https://github.com/org/"),
            rule("ssh://second/", "https://github.com/org/"),
            rule("ssh://dotted.example.insteadof/", "https://x/"),
        ];
        assert_eq!(
            rewritten("https://github.com/org/r.git", &rules),
            "ssh://mirror/r.git"
        );
        assert_eq!(
            rewritten("https://github.com/me/r.git", &rules),
            "git@github.com:me/r.git"
        );
        assert_eq!(
            rewritten("https://x/r.git", &rules),
            "ssh://dotted.example.insteadof/r.git"
        );
        assert_eq!(
            rewritten("https://gitlab.com/r.git", &rules),
            "https://gitlab.com/r.git"
        );
        assert_eq!(
            rewritten("https://gitlab.com/r.git", &[]),
            "https://gitlab.com/r.git"
        );
    }
}
