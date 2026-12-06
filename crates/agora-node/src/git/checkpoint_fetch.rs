//! ADR-0156 slice 3 (t-3205 S4b, agora-ac P4): a transfer's target fetches the holder's checkpoint its checkout lacks, only under the
//! machine's own policy `task.checkpoint_fetch = on` (off by default, ADR-0156 note 3).
//!
//! The fetch is network git run by the node, which is not confined, in a checkout an agent can write. So:
//! - it runs only after the read-only look ([`super::checkpoint_reach`]) found something missing, within a bound per project
//!   ([`CheckpointFetch`]), and a failed or refused fetch leaves the look's answer: not reachable, with no retry;
//! - it is refused when the checkout's own config (the repository's or the worktree's, which an agent may write) sets a key that runs a
//!   program or changes where or how git connects ([`RUNS_PROGRAMS`]); the person's own global and system settings are kept;
//! - the remote is one remote of the checkout (the branch's configured remote, else the only remote), fetched by its URL rather than its
//!   name, so no `remote.<name>.*` setting applies and no remote-tracking branch moves;
//! - ssh runs as the person set it outside the checkout (`GIT_SSH_COMMAND`, which wins over any config), so a `core.sshCommand` an agent
//!   writes after the check is never run (t-3596);
//! - only `https` and `ssh` connect (`GIT_ALLOW_PROTOCOL`, which overrides every `protocol.*` setting): no `file`, no `ext::`, no
//!   remote helper;
//! - no tags, no submodules, no hooks ([`super::HARDENED`]), no automatic maintenance, no `FETCH_HEAD`, no prompt (no terminal, no
//!   askpass), and one 3 s deadline that stops the whole process tree (ssh included);
//! - the branch goes only into `refs/agora/checkpoint/<task in hex>/branch` (and a branch-less checkpoint's commits into `.../commit-<n>`),
//!   so the person's refs never move.

use super::{checkpoint_reach, checkpoint_reach_at, refs_only, CheckpointReach, GitError};
use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The transports a fetch may use on a node.
const ALLOWED: &str = "https:ssh";
/// At most this many fetches a minute per project (counted when one starts, so a failing remote counts too): a hub or a leader that asks
/// again and again does not turn into a stream of connections.
const PER_PROJECT: usize = 6;
const MINUTE_MS: u64 = 60_000;
/// The fetch's own deadline, as the look's (ADR-0156 slice 3, P4).
const DEADLINE: Duration = Duration::from_secs(3);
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
    started: Mutex<HashMap<String, VecDeque<u64>>>,
}

impl CheckpointFetch {
    pub(crate) fn new() -> Self {
        Self::with_transports(ALLOWED)
    }

    /// With other transports: a test fetches from a folder (`file`), which a node never does.
    fn with_transports(allowed: &'static str) -> Self {
        Self {
            allowed,
            started: Mutex::new(HashMap::new()),
        }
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

/// What `checkout` holds of task `task`'s checkpoint (its `commits` and `branch`), as [`checkpoint_reach`] reads it; when something is
/// missing and `fetch` is on (within its bound), after one fetch from the checkout's remote, looked at again. A fetch that fails or is
/// refused leaves the first answer.
pub(crate) fn checkpoint_look(
    checkout: &Path,
    project: &str,
    task: &str,
    commits: &[String],
    branch: &str,
    fetch: Option<&CheckpointFetch>,
    now_ms: u64,
) -> Result<CheckpointReach, GitError> {
    let first = checkpoint_reach(checkout, commits, branch)?;
    let (CheckpointReach::Missing(_), Some(fetch)) = (&first, fetch) else {
        return Ok(first);
    };
    if !fetch.take(&agora_core::fold_project_id(project), now_ms) {
        crate::log_line!("checkpoint fetch: too many this minute, not fetched");
        return Ok(first);
    }
    match fetch_checkpoint(checkout, task, commits, branch, fetch.allowed) {
        Ok(fetched) => checkpoint_reach_at(checkout, commits, branch, fetched.as_deref()),
        Err(e) => {
            crate::log_line!("checkpoint fetch: not fetched ({})", e.to_protocol());
            Ok(first)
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
    allowed: &str,
) -> Result<Option<String>, GitError> {
    let deadline = Instant::now() + DEADLINE;
    let refused = |what: &str| GitError::Io(format!("checkpoint fetch refused: {what}"));
    if task.is_empty() || task.len() > MAX_TASK_BYTES {
        return Err(refused("task"));
    }
    let private = format!("refs/agora/checkpoint/{}", hex(task));
    super::with_links(checkout, || {
        if checkout_runs_programs(checkout, deadline)? {
            return Err(refused("config"));
        }
        let remote = remote_of(checkout, branch, deadline)?.ok_or_else(|| refused("remote"))?;
        let url = config_value(checkout, &format!("remote.{remote}.url"), deadline)?
            .filter(|url| url_ok(url))
            .ok_or_else(|| refused("url"))?;
        let refspecs: Vec<String> = if branch.is_empty() {
            commits
                .iter()
                .enumerate()
                .map(|(i, commit)| format!("+{commit}:{private}/commit-{i}"))
                .collect()
        } else {
            vec![format!("+refs/heads/{branch}:{private}/branch")]
        };
        let ssh = trusted_ssh_command(checkout, deadline)?;
        // A test writes the checkout's config here, between the check above and the fetch, as an agent that times it could.
        #[cfg(test)]
        BEFORE_FETCH.with(|hook| {
            if let Some(hook) = hook.borrow().as_ref() {
                hook(checkout);
            }
        });
        let mut command = refs_only(checkout);
        command
            .command
            .env("GIT_ALLOW_PROTOCOL", allowed)
            .env("SSH_ASKPASS_REQUIRE", "never")
            .env_remove("GIT_ASKPASS")
            .env_remove("SSH_ASKPASS");
        // t-3596: git prefers GIT_SSH_COMMAND to every config, so a `core.sshCommand` an agent writes after the check is never run.
        if let Some(ssh) = &ssh {
            command.command.env("GIT_SSH_COMMAND", ssh);
        }
        let args = fetch_args(&url, &refspecs);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let (status, _) = super::bounded(command, &args, deadline, 0)?;
        if !status.success() {
            return Err(GitError::Command {
                args: "fetch".into(),
                stderr: String::new(),
            });
        }
        Ok((!branch.is_empty()).then(|| format!("{private}/branch")))
    })
}

/// The fetch's arguments after the node's hardened `git -C <checkout>`: no automatic maintenance or garbage collection, no submodules,
/// no prompt, then `fetch` of `refspecs` from `url` with no tags, no `FETCH_HEAD`, nothing pruned, and the URL after
/// `--end-of-options`.
fn fetch_args(url: &str, refspecs: &[String]) -> Vec<String> {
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
        // A key written between the config read and the fetch (T8b's window) still never copies a file in (agora-ac F1).
        "-c",
        "fetch.bundleURI=",
        "-c",
        "transfer.bundleURI=false",
        "fetch",
        "--quiet",
        "--no-tags",
        "--no-recurse-submodules",
        "--no-write-fetch-head",
        "--no-auto-maintenance",
        "--no-prune",
        "--end-of-options",
        url,
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    args.extend(refspecs.iter().cloned());
    args
}

/// Whether the checkout's own config sets one of [`RUNS_PROGRAMS`]. Fails closed: an answer git could not give, one too long to read
/// whole, or a key that is not UTF-8 is an error, and the node does not fetch.
fn checkout_runs_programs(checkout: &Path, deadline: Instant) -> Result<bool, GitError> {
    const KEEP: u64 = 64 * 1024;
    let (status, out) = super::bounded(
        refs_only(checkout),
        &[
            "config",
            "--show-scope",
            "--name-only",
            "-z",
            "--get-regexp",
            RUNS_PROGRAMS,
        ],
        deadline,
        KEEP,
    )?;
    let unreadable = || GitError::Io("checkpoint fetch: config not read".into());
    match status.code() {
        Some(0) if (out.len() as u64) < KEEP => super::repository_filters(&out)
            .map(|keys| !keys.is_empty())
            .ok_or_else(unreadable),
        Some(1) if out.is_empty() => Ok(false),
        _ => Err(unreadable()),
    }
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
            let (status, out) = super::bounded(refs_only(checkout), &["remote"], deadline, 4096)?;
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
        refs_only(checkout),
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

/// The ssh command the fetch is given as `GIT_SSH_COMMAND` (t-3596), which git prefers to every `core.sshCommand`: `None` when the node's
/// own environment already sets one; else the last `core.sshCommand` from a scope an agent cannot write (system, global, the command
/// line), else the node's `GIT_SSH` (a program, quoted for the shell), else `ssh`. The person's own choice is kept; one the checkout's
/// config gains after [`checkout_runs_programs`] read it is not. Fails closed, as that check does.
fn trusted_ssh_command(checkout: &Path, deadline: Instant) -> Result<Option<String>, GitError> {
    if std::env::var_os("GIT_SSH_COMMAND").is_some() {
        return Ok(None);
    }
    const KEEP: u64 = 64 * 1024;
    let (status, out) = super::bounded(
        refs_only(checkout),
        &[
            "config",
            "--show-scope",
            "-z",
            "--get-regexp",
            r"^core\.sshcommand$",
        ],
        deadline,
        KEEP,
    )?;
    let unreadable = || GitError::Io("checkpoint fetch: config not read".into());
    let configured = match status.code() {
        Some(0) if (out.len() as u64) < KEEP => outside_checkout(&out).ok_or_else(unreadable)?,
        Some(1) if out.is_empty() => None,
        _ => return Err(unreadable()),
    };
    Ok(Some(configured.unwrap_or_else(|| {
        std::env::var("GIT_SSH").map_or_else(|_| "ssh".to_owned(), |program| shell_quoted(&program))
    })))
}

/// The last value in `git config --show-scope -z --get-regexp` output (`scope NUL key LF value NUL`, repeated) from a scope that is
/// not the checkout's own (`local`, `worktree`); `None` inside when there is none, `None` outside when the output does not read.
fn outside_checkout(out: &[u8]) -> Option<Option<String>> {
    let fields: Vec<&[u8]> = out.split(|b| *b == 0).collect();
    let (pairs, rest) = fields.as_chunks::<2>();
    if rest.iter().any(|f| !f.is_empty()) {
        return None;
    }
    let mut last = None;
    for [scope, entry] in pairs {
        let entry = std::str::from_utf8(entry).ok()?;
        let (_, value) = entry.split_once('\n')?;
        if !matches!(*scope, b"local" | b"worktree") {
            last = Some(value.to_owned());
        }
    }
    Some(last)
}

/// `text` as one word for `sh`: in single quotes, each single quote closed, escaped and opened again.
fn shell_quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// A URL the node passes to git: not empty, not an option, no control or space characters. Which transports it may use is
/// `GIT_ALLOW_PROTOCOL`'s to say.
fn url_ok(url: &str) -> bool {
    !url.is_empty()
        && url.len() <= 2048
        && !url.starts_with('-')
        && !url.chars().any(|c| c.is_control() || c.is_whitespace())
}

/// What a test runs on the checkout right before the fetch starts.
#[cfg(test)]
type BeforeFetch = Option<Box<dyn Fn(&Path)>>;

#[cfg(test)]
thread_local! {
    /// t-3596's seam for the check-then-fetch window.
    static BEFORE_FETCH: std::cell::RefCell<BeforeFetch> = const { std::cell::RefCell::new(None) };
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

    fn git(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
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
            .args(args)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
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

    /// The production transports and flags, exactly: a change here is a change to what the node lets git do.
    #[test]
    fn a_node_fetches_over_https_and_ssh_only_with_no_tags_submodules_or_fetch_head() {
        assert_eq!(ALLOWED, "https:ssh");
        assert_eq!(CheckpointFetch::new().allowed, "https:ssh");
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
                "fetch.bundleURI=",
                "-c",
                "transfer.bundleURI=false",
                "fetch",
                "--quiet",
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
        let fetch = CheckpointFetch::with_transports("file");
        assert_eq!(
            look(&down, Some(&fetch), &tip, 0),
            CheckpointReach::Reachable
        );
        let private = format!("refs/agora/checkpoint/{}/branch", hex("t-1"));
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

    /// A checkpoint with commits and no branch fetches the commits themselves.
    #[test]
    fn a_checkpoint_without_a_branch_fetches_its_commits() {
        let (root, tip) = remote_and_clone("commits");
        let down = root.join("down");
        git(
            &root.join("up"),
            &["config", "uploadpack.allowAnySHA1InWant", "true"],
        );
        let fetch = CheckpointFetch::with_transports("file");
        assert_eq!(
            checkpoint_look(
                &down,
                "p",
                "t-1",
                std::slice::from_ref(&tip),
                "",
                Some(&fetch),
                0
            )
            .unwrap(),
            CheckpointReach::Reachable
        );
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
        let fetch = CheckpointFetch::new();
        assert_eq!(
            look(&down, Some(&fetch), &tip, 0),
            CheckpointReach::Missing(tip.clone())
        );
        let marker = root.join("ran");
        let script = root.join("ext.sh");
        std::fs::write(
            &script,
            format!("#!/bin/sh\ntouch '{}'\n", marker.display()),
        )
        .unwrap();
        let _ = Command::new("chmod").arg("755").arg(&script).status();
        let ext = format!("ext::{}", script.display());
        assert!(url_ok(&ext));
        git(&down, &["remote", "set-url", "origin", &ext]);
        assert_eq!(
            look(&down, Some(&fetch), &tip, 0),
            CheckpointReach::Missing(tip.clone())
        );
        assert!(!marker.exists(), "the ext:: command never ran");
        // GIT_ALLOW_PROTOCOL overrides the checkout's own protocol settings (which also stop the fetch on their own, below).
        let (status, _) = {
            let mut command = refs_only(&down);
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
                Instant::now() + DEADLINE,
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
        let fetch = CheckpointFetch::with_transports("file");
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
        let mut command = refs_only(&down);
        command.command.env("GIT_ALLOW_PROTOCOL", ALLOWED);
        let refspec = format!(
            "+refs/heads/feat:refs/agora/checkpoint/{}/branch",
            hex("t-1")
        );
        let args = fetch_args("https://127.0.0.1:9/r.git", &[refspec]);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let (status, _) =
            super::super::bounded(command, &args, Instant::now() + DEADLINE, 0).unwrap();
        assert!(!status.success(), "nothing listens there");
        let after = refs(&down);
        assert!(
            !after.contains("refs/bundles/") && !after.contains("refs/agora/"),
            "{after}"
        );
        let held = Command::new("git")
            .arg("-C")
            .arg(&down)
            .args(["cat-file", "-e", &format!("{tip}^{{commit}}")])
            .status()
            .unwrap();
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
        let fetch = CheckpointFetch::with_transports("file");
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
            CheckpointReach::Reachable
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// At most six fetches a minute per project, counted when they start (failed ones too); another project has its own count.
    #[test]
    fn fetches_are_bounded_per_project() {
        let fetch = CheckpointFetch::new();
        for i in 0..6 {
            assert!(fetch.take("p", 1_000 + i));
        }
        assert!(!fetch.take("p", 2_000));
        assert!(fetch.take("q", 2_000));
        assert!(fetch.take("p", 61_000));
        // The seventh look, once the bound is reached, fetches nothing.
        let (root, tip) = remote_and_clone("bound");
        let down = root.join("down");
        let files = CheckpointFetch::with_transports("file");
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
        assert!(url_ok("git@h:r.git"));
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
            format!("#!/bin/sh\ntouch '{}'\nexit 1\n", marker.display()),
        )
        .unwrap();
        let _ = Command::new("chmod").arg("755").arg(&script).status();
        let planted = script.display().to_string();
        let fetch = CheckpointFetch::new();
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
        let out = b"system\0core.sshcommand\nold\0global\0core.sshcommand\nssh -i k\0local\0core.sshcommand\nplanted\0";
        assert_eq!(outside_checkout(out), Some(Some("ssh -i k".to_owned())));
        assert_eq!(
            outside_checkout(b"local\0core.sshcommand\na\0worktree\0core.sshcommand\nb\0"),
            Some(None)
        );
        assert_eq!(outside_checkout(b""), Some(None));
        assert_eq!(
            outside_checkout(b"global\0core.sshcommand-no-value\0"),
            None
        );
        assert_eq!(
            outside_checkout(b"global\0core.sshcommand\nx\0dangling"),
            None
        );
        assert_eq!(shell_quoted("/opt/my ssh/plink"), "'/opt/my ssh/plink'");
        assert_eq!(shell_quoted("it's"), r"'it'\''s'");
    }
}
