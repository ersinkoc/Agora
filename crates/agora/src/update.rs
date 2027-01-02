//! `agora update`: replaces this program with the newest release (ADR-0019). The release is checked before anything changes. From
//! 0.3.50 on (ADR-0019 Amendment A), against the release's signed manifest (`agora_node::release`: its signature
//! under the release key this program carries, or the one the owner pinned in `<AGORA_HOME>/release-key` or `--release-key`; the
//! version, channel and target it names; the program's size and SHA-256), with no program run to check it. An older release: its
//! SHA-256 against the published `.sha256` and its signature (`ssh-keygen -Y verify`, as `agora hub ssh install` checks on the other
//! machine) against the pinned key. Running agents
//! are not touched; the new program runs when the node is started again, and agents are resumed by their own session ids.

use agora_platform::SecondName;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

use agora_i18n::key;
use agora_protocol::release::newer_dotted as newer;

use crate::releasehost::release_curl;
use crate::{home, Opts, Say};

/// The release target of this program, `None` for a platform that ships no binary (one definition, shared with the node).
pub fn target() -> Option<(&'static str, &'static str)> {
    agora_protocol::release::this_target()
}

/// `v1.2.3` at the end of the address a `releases/latest` request ended at, as `1.2.3`.
pub fn version_from_redirect(url: &str) -> Option<String> {
    let tag = url.trim().trim_end_matches('/').rsplit('/').next()?;
    let v = tag.strip_prefix('v')?;
    (!v.is_empty() && v.chars().all(|c| c.is_ascii_digit() || c == '.')).then(|| v.to_string())
}

/// Why a file was not fetched. The helpers below have no language of their own: who tells the person words it ([`FetchError::text`]).
#[derive(Debug)]
pub(crate) enum FetchError {
    /// This machine has no curl.
    NoCurl,
    /// It passed the size such a file may have.
    TooLarge,
    /// The address did not give it.
    NotFetched(String),
    /// A signature that is no text.
    SignatureNotText,
    /// curl's or the system's own words.
    Said(String),
}

impl FetchError {
    pub(crate) fn text(&self, say: &Say) -> String {
        match self {
            Self::NoCurl => say.text(key!("cli-reason-curl-missing"), &[]),
            Self::TooLarge => say.text(key!("cli-reason-file-too-large"), &[]),
            Self::NotFetched(url) => say.text(
                key!("cli-reason-fetch-failed"),
                &[("url", url.clone().into())],
            ),
            Self::SignatureNotText => say.text(key!("cli-reason-signature-not-text"), &[]),
            Self::Said(words) => words.clone(),
        }
    }
}

pub(crate) fn curl(url: &str, args: &[&str]) -> Result<String, FetchError> {
    let out = release_curl(url)
        .args(["--show-error", "--max-time", "300"])
        .args(args)
        .arg("--url")
        .arg(url)
        .stdin(Stdio::null())
        .output()
        .map_err(|_| FetchError::NoCurl)?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(FetchError::Said(
            String::from_utf8_lossy(&out.stderr).trim().to_string(),
        ))
    }
}

/// How long a small release file (the manifest, its signature) may take to arrive.
const SMALL_FETCH_SECONDS: &str = "60";

/// `url`'s body, at most `max` bytes (ADR-0019 Amendment A: the manifest and its signature): curl is told the limit, and the body is
/// read through it too, since a body sent without a length passes curl's own check. Larger, or a failed fetch: `Err`.
pub(crate) fn fetch_small(url: &str, max: usize) -> Result<Vec<u8>, FetchError> {
    fetch_optional_small(url, max)?.ok_or_else(|| small_fetch_error(url))
}

pub(crate) fn small_fetch_error(url: &str) -> FetchError {
    FetchError::NotFetched(url.to_string())
}

/// Why a program's download was refused.
enum Download {
    /// It passed the size it may have.
    TooLarge,
    /// It was not fetched, or not written here.
    Failed(FetchError),
}

/// F2510: `url`'s body written to `file`, refused as soon as it passes `max` bytes, so a host cannot fill the disk with a program larger
/// than its signed entry. curl is told the limit (a body announced larger is not fetched at all), and the body is copied through it
/// too, since one sent without a length passes curl's own check.
fn fetch_program(url: &str, file: &Path, max: u64) -> Result<(), Download> {
    use std::io::Read;
    let mut child = release_curl(url)
        .args([
            "--show-error",
            "--max-time",
            "300",
            "--max-filesize",
            &max.to_string(),
            "--url",
            url,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| Download::Failed(FetchError::NoCurl))?;
    let copied = match (child.stdout.take(), std::fs::File::create(file)) {
        (Some(out), Ok(mut to)) => std::io::copy(&mut out.take(max + 1), &mut to)
            .map_err(|e| FetchError::Said(e.to_string())),
        (_, Err(e)) => Err(FetchError::Said(e.to_string())),
        (None, Ok(_)) => Err(small_fetch_error(url)),
    };
    let over = matches!(copied, Ok(n) if n > max);
    if over || copied.is_err() {
        let _ = child.kill();
    }
    let done = child.wait_with_output();
    if over {
        return Err(Download::TooLarge);
    }
    copied.map_err(Download::Failed)?;
    match done {
        Ok(o) if o.status.success() => Ok(()),
        // curl's own "maximum file size exceeded": the length the host announced is over the limit, so nothing was read.
        Ok(o) if o.status.code() == Some(63) => Err(Download::TooLarge),
        Ok(o) => Err(Download::Failed(FetchError::Said(
            String::from_utf8_lossy(&o.stderr).trim().to_string(),
        ))),
        Err(e) => Err(Download::Failed(FetchError::Said(e.to_string()))),
    }
}

/// Whether curl's exit code and what it wrote (the body, then the status on a line of its own) say that the server answered 404. `--fail`
/// writes no body on an HTTP error and ends with 22, which also covers 5xx and other HTTP errors, so the status decides. Over HTTP/2 an
/// older curl, macOS's own 8.7.1 among them, ends with 56 ("failure in receiving") for the same complete answer (F518968).
fn is_not_found(code: Option<i32>, written: &[u8]) -> bool {
    matches!(code, Some(22 | 56)) && written == b"\n404"
}

/// Like `fetch_small`, with a clean HTTP 404 reported separately from other fetch failures.
fn fetch_optional_small(url: &str, max: usize) -> Result<Option<Vec<u8>>, FetchError> {
    use std::io::Read;
    const STATUS_BYTES: usize = b"\n404".len();
    let output_limit = max + STATUS_BYTES;
    let mut child = release_curl(url)
        .args([
            "--max-time",
            SMALL_FETCH_SECONDS,
            "--max-filesize",
            &max.to_string(),
            "--write-out",
            "\n%{http_code}",
            "--url",
            url,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| FetchError::NoCurl)?;
    let mut body = Vec::new();
    let read = match child.stdout.take() {
        Some(out) => out
            .take(output_limit as u64 + 1)
            .read_to_end(&mut body)
            .is_ok(),
        None => false,
    };
    if !read || body.len() > output_limit {
        let _ = child.kill();
        let _ = child.wait();
        return Err(FetchError::TooLarge);
    }
    match child.wait() {
        Ok(status) if status.success() => {
            let Some(end) = body.len().checked_sub(STATUS_BYTES) else {
                return Err(small_fetch_error(url));
            };
            if body[end] != b'\n' || !body[end + 1..].iter().all(u8::is_ascii_digit) {
                return Err(small_fetch_error(url));
            }
            body.truncate(end);
            Ok(Some(body))
        }
        Ok(status) if is_not_found(status.code(), &body) => Ok(None),
        // curl's own "maximum file size exceeded": the length the host announced is over the limit, so nothing was read.
        Ok(status) if status.code() == Some(63) => Err(FetchError::TooLarge),
        _ => Err(small_fetch_error(url)),
    }
}

/// ADR-0142 Amendment B: the first-party agent list a release at `root` publishes (`agora-agent-list.json` and its `.sig`), each
/// bounded. A clean HTTP 404 for the payload means this release has no list. Other fetch errors, and a missing signature for a
/// present list, return an error with a detail word.
pub(crate) fn release_agent_list(root: &str) -> Result<Option<(String, String)>, &'static str> {
    release_agent_list_of(agora_adapters::agent_install::FirstParty::One, root)
}

/// ADR-0142 Amendment C: [`release_agent_list`] for `which` list (the second is `agora-agent-list-2.json`; a release without it
/// answers a clean 404, and nothing is kept).
pub(crate) fn release_agent_list_of(
    which: agora_adapters::agent_install::FirstParty,
    root: &str,
) -> Result<Option<(String, String)>, &'static str> {
    let file = match which {
        agora_adapters::agent_install::FirstParty::One => agora_protocol::release::AGENT_LIST_FILE,
        agora_adapters::agent_install::FirstParty::Two => {
            agora_protocol::release::AGENT_LIST_2_FILE
        }
    };
    release_signed_file(root, file, agora_adapters::agent_packages::MAX_LIST_BYTES)
}

/// ADR-0117 Amendment A: the detection-rule list a release at `root` publishes (`agora-detection-rules.json` and its `.sig`), under
/// the same rules as [`release_agent_list`].
pub(crate) fn release_rules_list(root: &str) -> Result<Option<(String, String)>, &'static str> {
    release_signed_file(
        root,
        agora_protocol::release::RULES_LIST_FILE,
        agora_adapters::rules_update::MAX_RULES_LIST_BYTES,
    )
}

/// A release's signed file `file` beside its manifest, at most `max` bytes, and its armoured signature `<file>.sig`.
fn release_signed_file(
    root: &str,
    file: &str,
    max: usize,
) -> Result<Option<(String, String)>, &'static str> {
    let Some(payload) =
        fetch_optional_small(&format!("{root}/{file}"), max).map_err(|_| "fetch_failed")?
    else {
        return Ok(None);
    };
    let sig = fetch_small(
        &format!("{root}/{file}.sig"),
        agora_protocol::sshsig::MAX_SIGNATURE_TEXT,
    )
    .map_err(|_| "no_signature")?;
    Ok(Some((
        String::from_utf8(payload).map_err(|_| "malformed")?,
        String::from_utf8(sig).map_err(|_| "signature")?,
    )))
}

/// How often `agora update` on the newest release looks for its agent list again (so a machine that is never behind still gets a
/// list before the kept one runs out).
const AGENT_LIST_REFRESH: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);

/// Keeps release `version`'s first-party agent list on this machine (ADR-0142 Amendment B) when it opens under the pinned release
/// key and is not older than the one kept: after an update, and (`refresh`) when this program is already the newest, at most once
/// in [`AGENT_LIST_REFRESH`] since the kept list was written. Never fails the command: a release without a list changes nothing,
/// and one that does not open is reported and the kept list stays as it was.
fn keep_release_agent_list(say: &Say, o: &Opts, base: &str, version: &str, refresh: bool) {
    // ADR-0142 Amendment C: the second list too, kept on its own (an older release has none).
    for which in [
        agora_adapters::agent_install::FirstParty::One,
        agora_adapters::agent_install::FirstParty::Two,
    ] {
        keep_release_agent_list_of(which, say, o, base, version, refresh);
    }
}

fn keep_release_agent_list_of(
    which: agora_adapters::agent_install::FirstParty,
    say: &Say,
    o: &Opts,
    base: &str,
    version: &str,
    refresh: bool,
) {
    let h = home();
    let kept = which.path(&h);
    if refresh
        && std::fs::metadata(&kept)
            .and_then(|m| m.modified())
            .is_ok_and(|t| t.elapsed().is_ok_and(|e| e < AGENT_LIST_REFRESH))
    {
        return;
    }
    let root = format!("{}/v{version}", base.trim_end_matches('/'));
    let result = match release_agent_list_of(which, &root) {
        Ok(None) => return,
        Ok(Some((payload, sig))) => {
            let key_file = o
                .release_key
                .clone()
                .unwrap_or_else(|| h.join("release-key"));
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
            agora_node::release::pinned_key(&key_file)
                .map_err(|e| e.code.as_str().to_string())
                .and_then(|key| {
                    match which {
                        agora_adapters::agent_install::FirstParty::One => {
                            agora_adapters::agent_install::keep_first_party(
                                &h, &payload, &sig, &key, now,
                            )
                        }
                        agora_adapters::agent_install::FirstParty::Two => {
                            agora_adapters::agent_install::keep_first_party_2(
                                &h, &payload, &sig, &key, now,
                            )
                        }
                    }
                    .map(|_| ())
                    .map_err(|e| e.detail)
                })
        }
        Err(why) => Err(why.to_string()),
    };
    if let Err(reason) = result {
        say.err(
            key!("cli-update-agent-list-refused"),
            &[("version", version.into()), ("reason", reason.into())],
        );
    }
}

/// Keeps release `version`'s detection-rule list on this machine (ADR-0117 Amendment A), only when the node's own policy says
/// `manifests.updates = on`: with it off nothing is fetched or written. The list is kept as the node keeps one it was handed
/// (`rule_updates::keep`: under the release key the node itself checks it with, `<AGORA_HOME>/release-key` or the program's own, and
/// not older than the one kept), after an update and (`refresh`) when this program is already the newest, at most once in
/// [`AGENT_LIST_REFRESH`] since the kept list was written. Never fails the command: a release without a list changes nothing, and one
/// that does not open is reported and the kept list stays as it was.
fn keep_release_rules_list(say: &Say, o: &Opts, base: &str, version: &str, refresh: bool) {
    let h = home();
    let policy = agora_node::daemon::read_policy(
        &o.data
            .clone()
            .unwrap_or_else(|| h.join("data"))
            .join(agora_node::daemon::POLICY_FILE),
    );
    if !policy.manifest_updates {
        return;
    }
    let kept = agora_adapters::agent_install::rules_list_path(&h);
    if refresh
        && std::fs::metadata(&kept)
            .and_then(|m| m.modified())
            .is_ok_and(|t| t.elapsed().is_ok_and(|e| e < AGENT_LIST_REFRESH))
    {
        return;
    }
    let root = format!("{}/v{version}", base.trim_end_matches('/'));
    let result = match release_rules_list(&root) {
        Ok(None) => return,
        Ok(Some((payload, sig))) => {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
            agora_node::manifests::rule_updates::keep(true, &h, &payload, &sig, now)
                .map(|_| ())
                .map_err(|e| e.detail)
        }
        Err(why) => Err(why.to_string()),
    };
    if let Err(reason) = result {
        say.err(
            key!("cli-update-rules-list-refused"),
            &[("version", version.into()), ("reason", reason.into())],
        );
    }
}

fn sha256_hex(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let d = ring::digest::digest(&ring::digest::SHA256, &bytes);
    Ok(d.as_ref().iter().map(|b| format!("{b:02x}")).collect())
}

/// The release key the owner pinned, if there is one.
fn release_key(o: &Opts) -> Option<PathBuf> {
    let path = o
        .release_key
        .clone()
        .unwrap_or_else(|| home().join("release-key"));
    path.exists().then_some(path)
}

/// Only CLI downloads use this folder. The hub's release store and the root updater have
/// separate lifetimes. The lock file stays put so two callers always lock the same file.
struct UpdateWork {
    root: PathBuf,
    _lock: std::fs::File,
}

impl UpdateWork {
    fn take(home: &Path) -> Result<Option<Self>, &'static str> {
        let root = home.join("update-work");
        let bad = key!("cli-update-folder");
        // A repair must still be possible with a read-only home. Never sweep the fallback
        // directory, which can be shared with other users and versions of this program.
        // Do not create a missing home during a repair run as another user.
        if agora_platform::directory_identity(home).is_err()
            || agora_platform::ensure_private_dir(home).is_err()
        {
            return Ok(None);
        }
        let lock = match agora_platform::ensure_private_dir(&root)
            .and_then(|()| agora_platform::open_lock_private(&root.join("lock")))
        {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::InvalidInput => return Err(bad),
            Err(_) => return Ok(None),
        };
        match lock.try_lock() {
            Ok(()) => {}
            Err(std::fs::TryLockError::WouldBlock) => return Err(key!("cli-update-running")),
            Err(std::fs::TryLockError::Error(_)) => return Ok(None),
        }
        // A stopped process loses its lock. Only take plain directories with exactly the
        // names create_staging_dir makes. A busy file on Windows can wait for another run.
        if let Ok(entries) = std::fs::read_dir(&root) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let Some(hex) = name.to_str().and_then(|s| s.strip_prefix("agora-update-")) else {
                    continue;
                };
                if is_random_hex(hex) && agora_platform::directory_identity(&entry.path()).is_ok() {
                    let _ = std::fs::remove_dir_all(entry.path());
                }
            }
        }
        Ok(Some(Self { root, _lock: lock }))
    }
}

struct DownloadDir(PathBuf);

impl DownloadDir {
    fn make(work: Option<&UpdateWork>) -> std::io::Result<Self> {
        if let Some(work) = work {
            if let Ok(dir) = create_staging_dir(&work.root) {
                return Ok(Self(dir));
            }
        }
        create_staging_dir(&std::env::temp_dir()).map(Self)
    }
}

impl Drop for DownloadDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The fetched program where it will be installed from: beside the program it replaces, in the program's own folder. Only this copy is
/// checked, asked and put in place. The folder it was fetched into can be the shared temp folder (a home that cannot be written), where
/// another program of this user could change a file after its check (t-18525). Whatever is left of it goes when the update ends.
struct Ready(PathBuf);

/// What follows the program's name in the name of a [`Ready`] copy, before its random part.
const READY: &str = ".new-";
/// A copy this old belongs to no update that still runs: one is only copied, checked, asked twice and put in place.
const READY_ENDED: std::time::Duration = std::time::Duration::from_secs(60 * 60);

impl Drop for Ready {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

impl Ready {
    /// This run's own place beside `exe`, asked before anything is fetched whether it can be written. A name of its own, since a home
    /// that cannot be used has no lock to keep two updates apart: neither may take away or fill the other's checked copy.
    fn place(exe: &Path) -> std::io::Result<PathBuf> {
        Self::clear_ended(exe);
        let beside = agora_node::updates::beside(exe, &format!("{READY}{}", random_hex()?));
        std::fs::File::create_new(&beside)?;
        std::fs::remove_file(&beside)?;
        Ok(beside)
    }

    /// Removes the copies that updates left which were stopped halfway: this name exactly, and older than any update takes.
    fn clear_ended(exe: &Path) {
        let (Some(dir), Some(name)) = (exe.parent(), exe.file_name().and_then(|n| n.to_str()))
        else {
            return;
        };
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let file = entry.file_name();
            let ours = file
                .to_str()
                .and_then(|f| f.strip_prefix(name)?.strip_prefix(READY))
                .is_some_and(is_random_hex);
            let ended = || {
                let meta = std::fs::symlink_metadata(entry.path()).ok()?;
                let age = meta.modified().ok()?.elapsed().ok()?;
                Some(meta.is_file() && age > READY_ENDED)
            };
            if ours && ended() == Some(true) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }

    /// Copies `file` to `beside`, then `check`s the copy, then asks it whether it is `version`.
    fn make(
        say: &Say,
        file: &Path,
        beside: &Path,
        version: &str,
        check: impl FnOnce(&Path) -> Result<(), (&'static str, String)>,
    ) -> Result<Self, (&'static str, String)> {
        let fail = |e: std::io::Error| (key!("cli-update-failed"), e.to_string());
        if let Ok(meta) = file.metadata() {
            room_for(say, beside, meta.len())?;
        }
        // A new file each time: macOS stops a program written in place over one it has run (another host's, refused just before).
        match std::fs::remove_file(beside) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(fail(e)),
            _ => {}
        }
        let ready = Self(beside.to_path_buf());
        std::fs::copy(file, beside).map_err(fail)?;
        check(beside)?;
        // t-581 F2: a signature binds the bytes, not the version, so a release host could serve an older signed program under a newer
        // tag. The program must say it is the version it was fetched as (`agora --version` prints `Agora X.Y.Z` in every language).
        match program_version(beside) {
            Some(got) if got == version => Ok(ready),
            got => Err(version_refusal(got)),
        }
    }
}

/// A missing measurement says nothing. The actual write still handles a quota or a disk
/// that filled up in the meantime.
fn room_for(say: &Say, file: &Path, bytes: u64) -> Result<(), (&'static str, String)> {
    if let Some(dir) = file.parent() {
        if agora_platform::free_space(dir).is_ok_and(|free| free < bytes) {
            let why = say.text(
                key!("cli-update-space"),
                &[
                    ("dir", dir.display().to_string().into()),
                    (
                        "megabytes",
                        i64::try_from(bytes.div_ceil(1_000_000))
                            .unwrap_or(i64::MAX)
                            .into(),
                    ),
                ],
            );
            return Err((key!("cli-update-failed"), why));
        }
    }
    Ok(())
}

/// 32 random hex digits, for a name nobody else has.
fn random_hex() -> std::io::Result<String> {
    let mut rand = [0u8; 16];
    getrandom::getrandom(&mut rand)
        .map_err(|e| std::io::Error::other(format!("random bytes unavailable: {e}")))?;
    Ok(rand.iter().map(|b| format!("{b:02x}")).collect())
}

/// Whether `s` is what [`random_hex`] gives.
fn is_random_hex(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub(crate) fn create_staging_dir(base: &Path) -> std::io::Result<PathBuf> {
    let dir = base.join(format!("agora-update-{}", random_hex()?));
    // F2511: made private as it is made (`ensure_private_dir` creates a missing folder 0700, owner-only on Windows), never first with
    // the umask's mode: in a shared temp folder anyone could put a link into it before it was closed. A name already there is refused.
    if std::fs::symlink_metadata(&dir).is_ok() {
        return Err(std::io::Error::from(std::io::ErrorKind::AlreadyExists));
    }
    if let Err(e) = agora_platform::ensure_private_dir(&dir) {
        let _ = std::fs::remove_dir_all(&dir);
        return Err(e);
    }
    Ok(dir)
}

/// Downloads `version` into `dir`, checks it and returns the path of the new program.
struct DownloadedProgram {
    /// As it was fetched, beside its signed list: only the machine's root updater is given these, and it checks them itself.
    program: PathBuf,
    /// The checked copy that is installed; `None` for `--check`, which takes no program.
    ready: Option<Ready>,
    signed_manifest: Option<(Vec<u8>, String)>,
}

/// `--check`: a host's signed list names this release for this platform and the release key accepts it (a release before signed lists
/// has no list to ask: its claim is all there is). No program is taken.
fn check_listed(
    say: &Say,
    base: &str,
    version: &str,
    o: &Opts,
) -> Result<DownloadedProgram, (&'static str, String)> {
    let (triple, _) = target().ok_or((
        key!("cli-update-failed"),
        say.text(key!("cli-reason-no-platform-release"), &[]),
    ))?;
    // A release before signed lists has no list to ask: its claim is all there is. Every other claim is checked as `agora update` checks
    // it, under the release key this program holds (the pinned file, else the built-in one), unless `--unsigned` was typed.
    if agora_protocol::release::requires_manifest(version) && !o.unsigned {
        listed(say, base, version, triple, o)?;
    }
    Ok(DownloadedProgram {
        program: PathBuf::new(),
        ready: None,
        signed_manifest: None,
    })
}

fn fetch(
    say: &Say,
    base: &str,
    version: &str,
    o: &Opts,
    dir: &Path,
    beside: &Path,
) -> Result<DownloadedProgram, (&'static str, String)> {
    let (triple, ext) = target().ok_or((
        key!("cli-update-failed"),
        say.text(key!("cli-reason-no-platform-release"), &[]),
    ))?;
    let name = format!("agora-{triple}{ext}");
    let url = format!("{}/v{version}/{name}", base.trim_end_matches('/'));
    let fail = |e: FetchError| (key!("cli-update-failed"), e.text(say));
    let file = dir.join(&name);
    if agora_protocol::release::requires_manifest(version) {
        return fetch_with_manifest(say, base, version, triple, o, &url, &file, beside);
    }
    match fetch_program(&url, &file, agora_protocol::release::MAX_PROGRAM_BYTES) {
        Ok(()) => {}
        Err(Download::TooLarge) => return Err((key!("cli-update-too-large"), String::new())),
        Err(Download::Failed(e)) => return Err(fail(e)),
    }
    let sum_text = curl(&format!("{url}.sha256"), &[]).map_err(fail)?;
    let want = sum_text
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    let ready = Ready::make(say, &file, beside, version, |copy| {
        if want.len() != 64 || sha256_hex(copy).map_err(|e| fail(FetchError::Said(e)))? != want {
            return Err((key!("cli-update-checksum"), String::new()));
        }
        match (release_key(o), o.unsigned) {
            (Some(key_file), _) => {
                let sig = dir.join(format!("{name}.sig"));
                curl(&format!("{url}.sig"), &["-o", &sig.to_string_lossy()]).map_err(fail)?;
                let status = Command::new("ssh-keygen")
                    .args(["-Y", "verify", "-f"])
                    .arg(&key_file)
                    .args(["-I", "agora-release", "-n", "file", "-s"])
                    .arg(&sig)
                    .stdin(
                        std::fs::File::open(copy)
                            .map_err(|e| fail(FetchError::Said(e.to_string())))?,
                    )
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .map_err(|_| {
                        (
                            key!("cli-update-failed"),
                            say.text(key!("cli-reason-ssh-keygen-missing"), &[]),
                        )
                    })?;
                if !status.success() {
                    return Err((key!("cli-update-signature"), String::new()));
                }
                Ok(())
            }
            (None, true) => Ok(()),
            (None, false) => Err((key!("cli-update-needs-key"), String::new())),
        }
    })?;
    Ok(DownloadedProgram {
        program: file,
        ready: Some(ready),
        signed_manifest: None,
    })
}

/// The program does not say it is the version it was fetched as: with what it says, or (it said nothing, which a file that is not an
/// Agora program does) in words that do not quote an empty answer.
fn version_refusal(got: Option<String>) -> (&'static str, String) {
    match got.filter(|g| !g.is_empty()) {
        Some(got) => (key!("cli-update-version-mismatch"), got),
        None => (key!("cli-update-version-unknown"), String::new()),
    }
}

/// The refusal for a signed list that does not fit this download, by the part of it that did not: plain words, never the list's
/// field names.
fn manifest_refusal(field: Option<&str>) -> &'static str {
    match field {
        Some("version") => key!("cli-update-manifest-version"),
        Some("channel") => key!("cli-update-manifest-channel"),
        Some("target") | Some("targets") => key!("cli-update-manifest-target"),
        _ => key!("cli-update-manifest"),
    }
}

/// ADR-0019 Amendment A: fetches `version`'s signed manifest, checks it (under the pinned key, unless `--unsigned` and the release has
/// no signature), then the program at `url` against this target's entry; and, as before, that the program says it is `version`.
/// What a refused release looks like to the person: the message id and its detail.
fn refused_release(e: agora_protocol::Error) -> (&'static str, String) {
    let binary =
        matches!(e.params.get("what"), Some(agora_protocol::ParamValue::Str(w)) if w == "binary");
    let id = match e.code {
        // The program is not the one the signed manifest names: its checksum does not match.
        agora_protocol::ErrorCode::UpdateSignature if binary => key!("cli-update-checksum"),
        agora_protocol::ErrorCode::UpdateTooLarge => key!("cli-update-too-large"),
        agora_protocol::ErrorCode::UpdateSignature => key!("cli-update-signature"),
        _ => manifest_refusal(match e.params.get("field") {
            Some(agora_protocol::ParamValue::Str(f)) => Some(f.as_str()),
            _ => None,
        }),
    };
    let detail = e
        .params
        .values()
        .find_map(|v| match v {
            agora_protocol::ParamValue::Str(s) => Some(s.clone()),
            _ => None,
        })
        .unwrap_or_default();
    (id, detail)
}

/// A release's manifest as one host serves it, checked as far as a program is not needed: signature under the pinned key (unless
/// `--unsigned`), then the entry for this platform. The manifest's bytes and signature come back for the hub to keep.
#[allow(clippy::type_complexity)]
fn listed(
    say: &Say,
    base: &str,
    version: &str,
    triple: &str,
    o: &Opts,
) -> Result<(Vec<u8>, Option<String>, agora_node::release::Target), (&'static str, String)> {
    use agora_node::release;
    let fail = |e: FetchError| (key!("cli-update-failed"), e.text(say));
    let refused = refused_release;
    let manifest_url = format!(
        "{}/v{version}/{}",
        base.trim_end_matches('/'),
        release::MANIFEST_FILE
    );
    // Both bounded (a hostile or broken host could send an endless file): the manifest to its cap, the signature to the SSHSIG cap.
    // t-10451: an address that answers a clean "not found" for the signed list has not published this release (yet: a repository's new
    // address before its transfer): told apart from one that serves something, which is checked and refused as it is.
    let bytes =
        match fetch_optional_small(&manifest_url, release::MAX_MANIFEST_BYTES).map_err(fail)? {
            Some(bytes) => bytes,
            None => return Err((key!("cli-update-not-published"), String::new())),
        };
    let sig = fetch_small(
        &format!("{manifest_url}.sig"),
        agora_protocol::sshsig::MAX_SIGNATURE_TEXT,
    )
    .map(|b| String::from_utf8_lossy(&b).into_owned());
    let (manifest, signed) = match (sig, o.unsigned) {
        (Ok(sig), _) => {
            let key_file = o
                .release_key
                .clone()
                .unwrap_or_else(|| home().join("release-key"));
            let key = release::pinned_key(&key_file).map_err(refused)?;
            let manifest =
                release::verify_manifest(bytes.as_slice(), &sig, &key).map_err(refused)?;
            (manifest, (!o.unsigned).then_some(sig))
        }
        // A release published without the release key: only when the person typed --unsigned, every other check holding.
        (Err(_), true) => (release::read_manifest(&bytes).map_err(refused)?, None),
        (Err(_), false) => return Err((key!("cli-update-signature"), String::new())),
    };
    let entry = release::entry(&manifest, version, release::channel_of(version), triple)
        .map_err(refused)?
        .clone();
    Ok((bytes, signed, entry))
}

#[allow(clippy::too_many_arguments)]
fn fetch_with_manifest(
    say: &Say,
    base: &str,
    version: &str,
    triple: &str,
    o: &Opts,
    url: &str,
    file: &Path,
    beside: &Path,
) -> Result<DownloadedProgram, (&'static str, String)> {
    use agora_node::release;
    let fail = |e: FetchError| (key!("cli-update-failed"), e.text(say));
    let refused = refused_release;
    let (bytes, signed, entry) = listed(say, base, version, triple, o)?;
    room_for(say, file, entry.size)?;
    // F2510: no more of the program than its signed entry's size (never more than MAX_PROGRAM_BYTES) reaches the disk.
    match fetch_program(url, file, entry.size.min(release::MAX_PROGRAM_BYTES)) {
        Ok(()) => {}
        Err(Download::TooLarge) => return Err((key!("cli-update-too-large"), String::new())),
        Err(Download::Failed(e)) => return Err(fail(e)),
    }
    let ready = Ready::make(say, file, beside, version, |copy| {
        release::check_program(copy, &entry).map_err(refused)
    })?;
    Ok(DownloadedProgram {
        program: file.to_path_buf(),
        ready: Some(ready),
        signed_manifest: signed.map(|sig| (bytes, sig)),
    })
}

/// How long a downloaded program may take to say its version.
const VERSION_WAIT: std::time::Duration = std::time::Duration::from_secs(20);
/// How long it may take to say the holder link version it speaks (t-15499): it said its version already, so it runs here.
const LINK_VERSION_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// The version the program at `file` says it is (the word after `Agora` in its `--version` line), or `None` when it says none in
/// [`VERSION_WAIT`]. Only run after its checksum (and, unless `--unsigned`, its signature) checked out.
fn program_version(file: &Path) -> Option<String> {
    agora_platform::set_executable(file, true).ok()?;
    installed_version(file)
}

/// The version an installed program says it is, as [`program_version`] reads it, without touching the file (t-6046: the root-owned
/// copy the login services run, which this user cannot change).
pub(crate) fn installed_version(file: &Path) -> Option<String> {
    start_version(file).ok().flatten()
}

/// An error means that the program did not start.
fn start_version(file: &Path) -> std::io::Result<Option<String>> {
    let mut cmd = Command::new(file);
    cmd.arg("--version").env("AGORA_LANG", "en");
    Ok(output_of(cmd, VERSION_WAIT)?.and_then(|out| version_in(&out)))
}

/// t-15499: the holder link version the checked program at `file` speaks. It gets no environment (on Windows only the system's folder,
/// without which no program starts well), so it knows no home, and a program that answers anything but a number (a release from before
/// the question) gives `None`.
fn link_version(file: &Path) -> Option<u16> {
    let mut cmd = Command::new(file);
    cmd.args(["hold", crate::hold::LINK_VERSION_ARG]);
    cmd.env_clear();
    if let Some(system) = std::env::var_os("SystemRoot") {
        cmd.env("SystemRoot", system);
    }
    output_of(cmd, LINK_VERSION_WAIT).ok()??.trim().parse().ok()
}

/// t-15499: said before the program is replaced: agents run in a holder older than the new program. `file` is that program, checked;
/// one that does not answer is taken to speak what this program does.
fn say_older_keeper(say: &Say, home: &Path, file: &Path, version: &str) {
    use agora_node::holder_note::{read_identity, Place};
    let speaks = link_version(file);
    // ADR-0079 Amendment B: an earlier release that does not know the question does not know the second place either. A later one that gave
    // no answer (a slow disk) knows it.
    if speaks.is_none() && crate::releasehost::newer_version(env!("CARGO_PKG_VERSION"), version) {
        if let Some((_, _, agents)) = read_identity(home, Place::Second).filter(|k| k.2 > 0) {
            say.out(
                key!("cli-update-keeper-unknown"),
                &[
                    ("count", i64::try_from(agents).unwrap_or(i64::MAX).into()),
                    ("version", version.to_string().into()),
                    ("current", env!("CARGO_PKG_VERSION").into()),
                ],
            );
            return;
        }
    }
    let newest = speaks.unwrap_or(agora_node::holder_link::LINK_VERSION_NEWEST);
    let older = agora_node::holder_note::older_keepers(home, newest);
    if !older.is_empty() {
        let agents: usize = older.iter().map(|k| k.1).sum();
        let pids: Vec<String> = older.iter().map(|k| k.0.to_string()).collect();
        say.out(
            key!("cli-update-keeper-older"),
            &[
                ("count", i64::try_from(agents).unwrap_or(i64::MAX).into()),
                ("pid", pids.join(", ").into()),
                (
                    "keepers",
                    i64::try_from(pids.len()).unwrap_or(i64::MAX).into(),
                ),
            ],
        );
    }
}

/// What `cmd` wrote to its output, when it ended within `wait` and wrote text; an error means that it did not start.
fn output_of(mut cmd: Command, wait: std::time::Duration) -> std::io::Result<Option<String>> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let end = std::time::Instant::now() + wait;
    // A program just written can be "busy" while a child that some thread of this process forked before the file was closed has not
    // exec'd yet (ETXTBSY): tried again until the same limit (F2451's review).
    let mut child = loop {
        match cmd.spawn() {
            Ok(c) => break c,
            Err(e)
                if e.kind() == std::io::ErrorKind::ExecutableFileBusy
                    && std::time::Instant::now() < end =>
            {
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            Err(e) => return Err(e),
        }
    };
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if std::time::Instant::now() < end => {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Ok(None);
            }
        }
    }
    let mut out = String::new();
    if let Some(mut stdout) = child.stdout.take() {
        if std::io::Read::read_to_string(&mut stdout, &mut out).is_ok() {
            return Ok(Some(out));
        }
    }
    Ok(None)
}

/// t-15503: what the program at `file` (just installed) says of the manifests folder: each own file older than its built-in kind,
/// `(kind, file name, version, built-in version)`. Asked of the new program, not this one (only it knows its built-in versions), with
/// the same time limit as `--version` and no shell. Nothing when it does not start, runs too long or answers something else.
fn older_manifests(file: &Path, o: &Opts) -> Vec<(String, String, String, String)> {
    let mut cmd = Command::new(file);
    cmd.args(["manifests", "older", "--json"]);
    if let Some(dir) = &o.manifests {
        cmd.arg("--manifests").arg(dir);
    }
    cmd.env("AGORA_LANG", "en")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let Ok(mut child) = cmd.spawn() else {
        return Vec::new();
    };
    let end = std::time::Instant::now() + VERSION_WAIT;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if std::time::Instant::now() < end => {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Vec::new();
            }
        }
    }
    let mut out = String::new();
    if let Some(mut stdout) = child.stdout.take() {
        let _ = std::io::Read::read_to_string(&mut stdout, &mut out);
    }
    let text = |v: &serde_json::Value, k: &str| v.get(k)?.as_str().map(str::to_string);
    serde_json::from_str::<Vec<serde_json::Value>>(out.trim())
        .unwrap_or_default()
        .iter()
        .filter_map(|v| {
            Some((
                text(v, "kind")?,
                text(v, "file")?,
                text(v, "from")?,
                text(v, "shipped")?,
            ))
        })
        .take(32)
        .collect()
}

/// The version in a `--version` line: the word after [`agora_core::brand::VERSION_WORD`], on the first line.
fn version_in(output: &str) -> Option<String> {
    let mut words = output.lines().next()?.split_whitespace();
    (words.next()? == agora_core::brand::VERSION_WORD)
        .then(|| words.next())
        .flatten()
        .filter(|v| {
            !v.is_empty()
                && v.chars()
                    .all(|c| c.is_ascii_alphanumeric() || ".-+".contains(c))
        })
        .map(str::to_string)
}

/// A `--release-key FILE` the person typed that is not there refuses (exit 2): a typo never quietly means another trust root. Only
/// the default `<home>/release-key` (or `<hub>/release-key`) being absent falls back to the key this program carries.
pub(crate) fn typed_key_missing(say: &Say, o: &Opts) -> Option<ExitCode> {
    let key = o.release_key.as_ref()?;
    if std::fs::symlink_metadata(key).is_ok() {
        return None;
    }
    say.err(
        key!("cli-release-key-missing"),
        &[("path", key.display().to_string().into())],
    );
    Some(ExitCode::from(2))
}

#[derive(Debug, PartialEq, Eq)]
enum RootSubmission {
    Manual,
    /// t-10452: the login services that run the root copy run another Agora folder than this update's.
    OtherFolder(PathBuf),
    /// t-10452: the Agora folder those login services run cannot be read from their registration.
    FolderUnknown,
    InboxUnwritable,
    WatcherInactive,
    Busy,
    Incomplete,
    Queued,
}

/// t-10452: where these login services (by name, the ones that run the root copy) stand to the Agora folder `home`, as `home_of`
/// reads each one's folder from its registration. The machine's root updater serves the folder its login services run, so `agora
/// update` asks it only for that folder; one run under another folder, such as a test's scratch one, leaves the machine's updater
/// alone. Nothing here can send a submission elsewhere: a folder that matches no service only turns it off.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ServiceFolder {
    /// One of them runs `home`, written however it is (through a link too).
    This,
    /// They run another folder: the first one that can be read.
    Other(PathBuf),
    /// None of their folders can be read (or there are none).
    Unknown,
}

pub(crate) fn service_folder(
    services: &[String],
    home: &Path,
    home_of: impl Fn(&str) -> Option<PathBuf>,
) -> ServiceFolder {
    let same = |a: &Path, b: &Path| {
        a == b
            || std::fs::canonicalize(a)
                .is_ok_and(|a| std::fs::canonicalize(b).is_ok_and(|b| a == b))
    };
    let home = std::path::absolute(home).unwrap_or_else(|_| home.to_path_buf());
    let folders: Vec<PathBuf> = services.iter().filter_map(|name| home_of(name)).collect();
    if folders.iter().any(|folder| same(folder, &home)) {
        ServiceFolder::This
    } else {
        folders
            .into_iter()
            .next()
            .map_or(ServiceFolder::Unknown, ServiceFolder::Other)
    }
}

fn submit_root_update(base: &str, version: &str, download: &DownloadedProgram) -> RootSubmission {
    use agora_node::release::MANIFEST_FILE;
    use agora_node::root_step::{managed, signed_release::MAX_CHECKSUM_BYTES};
    use std::io::ErrorKind;

    let (Some((manifest, signature)), Some((target, _))) = (&download.signed_manifest, target())
    else {
        return RootSubmission::Manual;
    };
    let inbox = match agora_platform::RootUpdateInbox::open(Path::new(managed::INBOX)) {
        Ok(inbox) => inbox,
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::Unsupported) => {
            return RootSubmission::Manual;
        }
        Err(_) => return RootSubmission::InboxUnwritable,
    };
    if !agora_platform::root_update_watcher_active() {
        return RootSubmission::WatcherInactive;
    }
    let (Some(stage), Some(asset)) = (
        download.program.parent(),
        download
            .program
            .file_name()
            .and_then(std::ffi::OsStr::to_str),
    ) else {
        return RootSubmission::Incomplete;
    };
    let signature_name = format!("{asset}.sig");
    let checksum_name = format!("{asset}.sha256");
    let root = format!("{}/v{version}", base.trim_end_matches('/'));
    let sidecars = [
        (&signature_name, agora_protocol::sshsig::MAX_SIGNATURE_TEXT),
        (&checksum_name, MAX_CHECKSUM_BYTES),
    ];
    let retained = (|| {
        for (name, max) in sidecars {
            let data = fetch_small(&format!("{root}/{name}"), max)
                .map_err(|_| std::io::Error::from(std::io::ErrorKind::Other))?;
            std::fs::write(stage.join(name), data)?;
        }
        std::fs::write(stage.join(MANIFEST_FILE), manifest)?;
        std::fs::write(stage.join(format!("{MANIFEST_FILE}.sig")), signature)
    })();
    if retained.is_err() {
        return RootSubmission::Incomplete;
    }
    match managed::publish(inbox, stage, target) {
        Ok(()) => RootSubmission::Queued,
        Err(error) if error.kind() == ErrorKind::WouldBlock => RootSubmission::Busy,
        Err(error) if error.kind() == ErrorKind::PermissionDenied => {
            RootSubmission::InboxUnwritable
        }
        Err(_) => RootSubmission::Incomplete,
    }
}

/// Only show a local path, never a URL authority, query, fragment or control character.
fn local_release_folder(base: &str) -> Option<&str> {
    let path = base.strip_prefix("file://")?.split(['?', '#']).next()?;
    let path = path.strip_prefix("localhost").unwrap_or(path);
    (path.starts_with('/')
        && !path.starts_with("//")
        && !path
            .chars()
            .any(|c| c.is_control() || agora_core::text::is_hidden(c)))
    .then_some(path)
}

/// The version `<base without /download>/latest` ends up at, from the release host at `base`; `None` when it cannot say.
pub(crate) fn latest_of(base: &str) -> Option<String> {
    let latest = format!(
        "{}/latest",
        base.trim_end_matches('/').trim_end_matches("/download")
    );
    // The second `--max-time` is the one curl uses: a host that never answers costs a minute, not the five of a download.
    curl(
        &latest,
        &[
            "--max-time",
            SMALL_FETCH_SECONDS,
            "-o",
            agora_platform::NULL_DEVICE,
            "-w",
            "%{url_effective}",
        ],
    )
    .ok()
    .as_deref()
    .and_then(version_from_redirect)
}

/// The word that says why a host's files were not taken, for the line that names the host (`cli-update-host-refused`).
fn why_not(id: &str) -> &'static str {
    if id == key!("cli-update-signature") {
        "signature"
    } else if id == key!("cli-update-too-large") {
        "size"
    } else if id == key!("cli-update-checksum") {
        "checksum"
    } else if id.starts_with("cli-update-manifest") {
        "manifest"
    } else if id == key!("cli-update-not-published") {
        "absent"
    } else {
        "fetch"
    }
}

pub fn update(say: &Say, o: &Opts) -> ExitCode {
    if let Some(code) = typed_key_missing(say, o) {
        return code;
    }
    let work = if o.check {
        None
    } else {
        match UpdateWork::take(&home()) {
            Ok(work) => work,
            Err(id) => {
                say.err(id, &[]);
                return ExitCode::from(1);
            }
        }
    };
    // The hosts (`releasehost`): the one the owner named, else the default list. The newest release is where `<base without
    // /download>/latest` ends up on the host that names the highest version; `--version` names one and skips the question.
    let hosts = crate::releasehost::Hosts::current(o.release_url.as_deref());
    let current = env!("CARGO_PKG_VERSION");
    // What each host says is its newest release (not asked when `--version` names one), and the hosts that the files are tried at, in
    // order: those that name `wanted`.
    let answers = if o.version.is_some() {
        vec![None; hosts.bases.len()]
    } else {
        hosts.answers(latest_of)
    };
    let mut excluded = vec![false; hosts.bases.len()];
    let (mut wanted, mut order) = match &o.version {
        Some(v) => (
            v.trim_start_matches('v').to_string(),
            (0..hosts.bases.len()).collect::<Vec<_>>(),
        ),
        None => match crate::releasehost::Hosts::named_by(&answers, &excluded) {
            Some(named) => named,
            None => {
                if o.check {
                    if let Some(folder) = o.release_url.as_deref().and_then(local_release_folder) {
                        say.err(
                            key!("cli-update-check-folder"),
                            &[(
                                "folder",
                                agora_node::device_trust::shown(folder, 1024).into(),
                            )],
                        );
                        return ExitCode::from(1);
                    }
                }
                let message = if o.check {
                    key!("cli-update-check-failed")
                } else {
                    key!("cli-update-release-not-found")
                };
                say.err(message, &[]);
                return ExitCode::from(1);
            }
        },
    };
    let mut base = hosts.bases[order.first().copied().unwrap_or(0)].clone();
    if o.version.is_none() && !newer(&wanted, current) {
        say.out(key!("cli-update-current"), &[("version", current.into())]);
        if !o.check {
            missing_second_name(say);
            keep_release_agent_list(say, o, &base, &wanted, true);
            keep_release_rules_list(say, o, &base, &wanted, true);
            // A hub updated before C0 keeps nothing for its nodes: this program's own release is kept now.
            if wanted == current {
                keep_for_hub(say, o, &wanted);
            }
        }
        return ExitCode::SUCCESS;
    }
    // `--check --version` with the running version: there is nothing to look for, so no address is asked.
    if o.check && wanted == current {
        say.out(key!("cli-update-same"), &[("version", current.into())]);
        return ExitCode::SUCCESS;
    }
    // An older version than this one is installed only when it was asked for by name (`--version`), and the command says so.
    if !o.check && o.version.is_some() && newer(current, &wanted) {
        say.out(
            key!("cli-update-older"),
            &[
                ("version", wanted.clone().into()),
                ("current", current.into()),
            ],
        );
    }
    // `--check` takes nothing: it only asks that a host's signed list names the release (below), so it needs no folder.
    // ADR-0188 (S3): never over the second name `wing`, a link to this program: `own_program` gives the program beside it or behind it,
    // and a `wing` that is neither is not this program's file to replace (`--check` replaces nothing, so it only needs the program).
    let Some(exe) = agora_platform::own_program()
        .ok()
        .filter(|exe| o.check || replaceable(exe))
    else {
        say.err(
            key!("cli-update-failed"),
            &[(
                "reason",
                say.text(key!("cli-reason-no-own-program"), &[]).into(),
            )],
        );
        return ExitCode::from(1);
    };
    let dir = if o.check {
        None
    } else {
        match DownloadDir::make(work.as_ref()) {
            Ok(dir) => Some(dir),
            Err(error) => {
                say.err(
                    key!("cli-update-failed"),
                    &[("reason", error.to_string().into())],
                );
                return ExitCode::from(1);
            }
        }
    };
    // The new program lands beside the old one first ([`Ready`]), so the final step is one rename on the same disk.
    let beside = if o.check {
        PathBuf::new()
    } else {
        match Ready::place(&exe) {
            Ok(beside) => beside,
            Err(error) => {
                say.err(
                    key!("cli-update-failed"),
                    &[("reason", error.to_string().into())],
                );
                return ExitCode::from(1);
            }
        }
    };
    // The release comes from the first host that has it whole and that the key accepts. A host that does not (it cannot be reached, it
    // lacks the files, what it serves does not check out) hands over to the next that names the same release; when none does, and the
    // release was not asked for by name, the hosts that failed are left out and the next highest release is tried (a host that names a
    // release it does not serve, or one that is not the project's, never keeps the others from updating). Every host's files are
    // checked under the same pinned key, so no host is trusted by being asked.
    let mut first_error = None;
    // t-10451: an address that has not published the release, kept for the error only when no other address answers better.
    let mut not_published = None;
    let fetched = loop {
        let mut got = None;
        // t-10451: the addresses passed by because they have not published the release (a clean "not found"): said only when no address
        // gives it, so a repository's new address that does not exist yet does not read like a failure on every update.
        let mut unpublished = Vec::new();
        for &i in &order {
            // `--check` asks only for the host's signed list (a release below the first with one has none: its claim stands as it is).
            let attempt = if let Some(dir) = &dir {
                fetch(say, &hosts.bases[i], &wanted, o, &dir.0, &beside)
            } else {
                check_listed(say, &hosts.bases[i], &wanted, o)
            };
            match attempt {
                Ok(download) => {
                    base = hosts.bases[i].clone();
                    got = Some(Ok(download));
                    break;
                }
                Err(e) if e.0 == key!("cli-update-not-published") => {
                    unpublished.push(i);
                    not_published.get_or_insert(e);
                }
                Err(e) => {
                    // Said at once (never silent): which address was passed by, and why.
                    say.out(
                        key!("cli-update-host-refused"),
                        &[
                            ("host", hosts.bases[i].clone().into()),
                            ("version", wanted.clone().into()),
                            ("why", why_not(e.0).into()),
                        ],
                    );
                    first_error.get_or_insert(e);
                }
            }
        }
        if let Some(done) = got {
            break done;
        }
        for i in unpublished {
            say.out(
                key!("cli-update-host-refused"),
                &[
                    ("host", hosts.bases[i].clone().into()),
                    ("version", wanted.clone().into()),
                    ("why", "absent".into()),
                ],
            );
        }
        if o.version.is_none() {
            for &i in &order {
                excluded[i] = true;
            }
            match crate::releasehost::Hosts::named_by(&answers, &excluded) {
                Some((next, hosts_of)) if newer(&next, current) => {
                    say.out(
                        key!("cli-update-host-skipped"),
                        &[
                            ("version", wanted.clone().into()),
                            ("next", next.clone().into()),
                        ],
                    );
                    wanted = next;
                    order = hosts_of;
                    continue;
                }
                // The hosts that name a newer release serve nothing that checks out, and the others are not ahead of this program: it is
                // up to date as far as anything checked says (the hub's check ends the same way), and the passed-by hosts were named above.
                Some((at, hosts_of)) => {
                    say.out(key!("cli-update-current"), &[("version", current.into())]);
                    if !o.check {
                        missing_second_name(say);
                        let kept = hosts.bases[hosts_of[0]].clone();
                        keep_release_agent_list(say, o, &kept, &at, true);
                        keep_release_rules_list(say, o, &kept, &at, true);
                        if at == current {
                            keep_for_hub(say, o, &at);
                        }
                    }
                    return ExitCode::SUCCESS;
                }
                None => {}
            }
        }
        break Err(first_error
            .take()
            .or_else(|| not_published.take())
            .unwrap_or((key!("cli-update-failed"), String::new())));
    };
    if o.check && fetched.is_ok() {
        // A plain `agora update` installs the newest release, not the one named here, so the command names it too.
        let available = if o.version.is_some() {
            key!("cli-update-available-named")
        } else {
            key!("cli-update-available")
        };
        say.out(
            available,
            &[("version", wanted.into()), ("current", current.into())],
        );
        return ExitCode::SUCCESS;
    }
    let result = fetched.and_then(|download| {
        let checked = download.ready.as_ref().map_or(&beside, |ready| &ready.0);
        say_older_keeper(say, &home(), checked, &wanted);
        agora_platform::replace_program(checked, &exe)
            .map(|second| (download, second))
            .map_err(|e| (key!("cli-update-failed"), e.to_string()))
    });
    match result {
        Ok((download, second)) => {
            say.out(
                key!("cli-update-done"),
                &[("version", wanted.clone().into())],
            );
            match &second {
                SecondName::Ours(_) => {}
                SecondName::NotRenewed(second) => say.out(
                    key!("cli-update-second-name-not-renewed"),
                    &[("file", second.display().to_string().into())],
                ),
                // One that was not this program before the update is not renewed by it: said once, with the fix. Only where the
                // second name is a file of the program (Windows); where it is a symlink, a plain `wing` is another program.
                SecondName::Other(second) if !agora_platform::SECOND_NAME_IS_LINK => say.out(
                    key!("cli-update-second-name-stale"),
                    &[("file", second.display().to_string().into())],
                ),
                // A machine that is updated is an installed one: it gets the second name too, where that hides nothing of the person's.
                SecondName::Absent => give_second_name(say, &exe),
                SecondName::Other(_) => {}
            }
            // t-15503: the new program knows its own built-in manifests; an older own copy in the folder is named, with its step.
            for (kind, file, from, shipped) in older_manifests(&exe, o) {
                say.out(
                    key!("cli-update-manifest-older"),
                    &[
                        ("kind", kind.into()),
                        ("file", file.into()),
                        ("from", from.into()),
                        ("shipped", shipped.into()),
                    ],
                );
            }
            keep_release_agent_list(say, o, &base, &wanted, false);
            keep_release_rules_list(say, o, &base, &wanted, false);
            // An older release asked for by name stays this machine's alone: its nodes are offered only newer ones.
            if !newer(current, &wanted) {
                keep_for_hub(say, o, &wanted);
            }
            // macOS asks again whether the new program may use the local network; until then a node started by the login service
            // cannot reach a hub on another machine.
            if agora_platform::SERVICES_NEED_NETWORK_PERMISSION_AFTER_UPDATE
                && crate::servicecmd::any_registered()
            {
                say.out(key!("cli-update-local-network"), &[]);
            }
            // ADR-0048 Amendment F item 3: the desktop app updates on its own; `agora update` names the release's installer for it and
            // installs nothing itself.
            // t-4396: an app whose version this system reads gets the note only while it is older than the release.
            if let Some(app) = agora_platform::find_desktop_app() {
                let mut have = agora_platform::desktop_app_version(&app);
                // t-8836: an AppImage under the release's own name carries no version; it is the wanted release when the release's
                // signed installers' manifest names exactly its bytes.
                if have.is_none() && appimage_is_the_release(o, &base, &wanted, &app.path) {
                    have = Some(wanted.clone());
                }
                if let (Some(note), Some(file)) = (
                    desktop_note(have.as_deref(), &wanted),
                    desktop_installer(std::env::consts::OS, std::env::consts::ARCH, &app.path),
                ) {
                    say.out(
                        note,
                        &[
                            ("app", app.path.display().to_string().into()),
                            ("have", have.unwrap_or_default().into()),
                            ("version", wanted.clone().into()),
                            (
                                "url",
                                format!("{}/v{wanted}/{file}", base.trim_end_matches('/')).into(),
                            ),
                        ],
                    );
                }
            }
            // t-5157: an update that leaves the namespace profile naming another program ends namespace mode for confined agents;
            // said last, with the command that gives it back.
            // t-6046: when the login services run the root-owned copy the profile names, that is all it is: one install line for
            // an administrator, then the restart.
            // ADR-0151 Amendment A: and leaves the step in a note the node reports, so the owner's window shows it too.
            let moved = crate::confinementcmd::ProfileMoved::here();
            let services = crate::servicecmd::registered_programs();
            let step = moved.as_ref().and_then(|m| {
                m.root_step(
                    &services,
                    || installed_version(m.named()),
                    &wanted,
                    agora_platform::service_restart_command,
                )
            });
            // t-10452: the machine's root updater is asked only for the Agora folder its login services run: an update run under
            // another folder (a test's scratch one) never reaches it, and says so before the manual step.
            let submission = match moved.as_ref().filter(|profile| {
                step.as_ref()
                    .is_some_and(crate::confinementcmd::RootStep::needs_install)
                    && profile.named() == Path::new(agora_protocol::ROOT_STEP_PROGRAM)
            }) {
                None => RootSubmission::Manual,
                Some(profile) => match service_folder(
                    &profile.services_running_named(&services),
                    &home(),
                    agora_platform::service_home,
                ) {
                    ServiceFolder::This => submit_root_update(&base, &wanted, &download),
                    ServiceFolder::Other(folder) => RootSubmission::OtherFolder(folder),
                    ServiceFolder::Unknown => RootSubmission::FolderUnknown,
                },
            };
            match &submission {
                RootSubmission::Queued => {
                    let id = if crate::rootstepcmd::stuck_after_publish() {
                        key!("cli-root-update-stuck")
                    } else {
                        key!("cli-root-update-queued")
                    };
                    say.out(id, &[("version", wanted.clone().into())]);
                }
                RootSubmission::InboxUnwritable => {
                    say.out(key!("cli-root-update-inbox-unwritable"), &[])
                }
                RootSubmission::WatcherInactive => {
                    say.out(key!("cli-root-update-watcher-inactive"), &[])
                }
                RootSubmission::OtherFolder(folder) => say.out(
                    key!("cli-root-update-other-folder"),
                    &[
                        ("folder", folder.display().to_string().into()),
                        ("home", home().display().to_string().into()),
                    ],
                ),
                RootSubmission::FolderUnknown => {
                    say.out(key!("cli-root-update-folder-unknown"), &[])
                }
                RootSubmission::Busy => say.out(key!("cli-root-update-busy"), &[]),
                RootSubmission::Incomplete => say.out(key!("cli-root-update-submit-failed"), &[]),
                RootSubmission::Manual => {}
            }
            if submission != RootSubmission::Queued {
                match (&step, &moved) {
                    (Some(step), _) => step.say(say),
                    (None, Some(m)) => m.say(say),
                    (None, None) => {}
                }
            }
            let manual_step = if submission == RootSubmission::Queued {
                None
            } else {
                step.as_ref()
            };
            crate::confinementcmd::RootStep::leave_note(manual_step, &home(), &wanted);
            ExitCode::SUCCESS
        }
        Err((id, reason)) => {
            say.err(id, &[("reason", reason.into())]);
            ExitCode::from(1)
        }
    }
}

/// ADR-0019 Amendment C, C0 (t-5509): on the machine that runs the hub ([`hub_that_keeps`]), the release `agora update` installed
/// is kept for the hub's nodes too, exactly as `agora hub releases add` keeps it (every program of the manifest downloaded and checked,
/// the newest three of each channel kept), under the key this update checked it with. So the window can offer it to the other machines
/// without a second command. Never with `--unsigned`, never again for a release kept already, and never fails the command: a release
/// that cannot be kept is reported, with the command that keeps it by hand.
fn keep_for_hub(say: &Say, o: &Opts, version: &str) {
    if o.unsigned {
        return;
    }
    let Some(hub) = hub_that_keeps(o) else {
        return;
    };
    if !hub.is_dir() || agora_hub::releases::dir_in(&hub).join(version).exists() {
        return;
    }
    let key_file = o
        .release_key
        .clone()
        .unwrap_or_else(|| home().join("release-key"));
    match crate::releasescmd::add(say, o, &hub, version, &key_file) {
        Ok(m) => {
            // What it took on this disk, rounded up to whole megabytes (a hub's machine keeps up to three per channel).
            let bytes: u64 = m.targets.iter().map(|t| t.size).sum();
            let megabytes = bytes.div_ceil(1_000_000);
            say.out(
                key!("cli-update-hub-kept"),
                &[
                    ("version", m.version.clone().into()),
                    ("count", i64::try_from(m.targets.len()).unwrap_or(0).into()),
                    (
                        "megabytes",
                        i64::try_from(megabytes).unwrap_or(i64::MAX).into(),
                    ),
                ],
            );
        }
        Err((_, reason)) => say.err(
            key!("cli-update-hub-keep-failed"),
            &[("version", version.into()), ("reason", reason.into())],
        ),
    }
}

/// The hub's data folder releases are kept in: `--hub-dir`, else the one `machine.toml` names for this machine's hub (a hub set up by
/// `agora` may keep it elsewhere than `<home>/hub`, as `hub-lan`), else `<home>/hub`. `None` on a machine whose settings name neither a
/// hub nor a standby: a folder left there by an earlier hub serves no machine (214 MB a release on a Mac that had joined another hub),
/// unless a hub started by hand answers at the address it wrote there.
fn hub_that_keeps(o: &Opts) -> Option<PathBuf> {
    let usual = crate::hubcli::hub_dir(o);
    if o.hub_dir.is_some() {
        return Some(usual);
    }
    match crate::frontdoor::load(&home()) {
        Some(m) if m.has("hub") => Some(m.hub_dir),
        Some(m) if !m.has("standby") => crate::hubcli::own_hub_addr(&usual)
            .and_then(|a| a.parse().ok())
            .is_some_and(crate::frontdoor::answers)
            .then_some(usual),
        _ => Some(usual),
    }
}

/// t-4396: the note `agora update` gives for the desktop app whose version is `have` (when this system can read it) once the release is
/// `wanted`: none when the app is that version or newer, the older app's note when it is older, the plain one when its version is unknown.
fn desktop_note(have: Option<&str>, wanted: &str) -> Option<&'static str> {
    match have {
        Some(v) if newer(wanted, v) => Some(key!("cli-update-desktop-app-older")),
        Some(v) if v == wanted || newer(v, wanted) => None,
        _ => Some(key!("cli-update-desktop-app")),
    }
}

/// t-8836: whether the AppImage at `app`, named as the release publishes it, is exactly release `wanted`'s: the release's installers'
/// manifest (ADR-0019 Amendment B) verifies under the pinned key, names `wanted`, and lists this file's size and SHA-256. The file is
/// only read. A missing or unreadable manifest, any signature or version that differs, any other name or bytes: `false`, and the note
/// stays as it was for an app whose version cannot be read.
fn appimage_is_the_release(o: &Opts, base: &str, wanted: &str, app: &Path) -> bool {
    use agora_node::release as r;
    const SYSTEM: &str = "linux-x86_64";
    const FILE: &str = "agora-desktop-linux-x86_64.AppImage";
    if app.file_name().and_then(|n| n.to_str()) != Some(FILE) {
        return false;
    }
    let url = format!(
        "{}/v{wanted}/{}",
        base.trim_end_matches('/'),
        r::DESKTOP_MANIFEST_FILE
    );
    let Ok(bytes) = fetch_small(&url, r::MAX_DESKTOP_MANIFEST_BYTES) else {
        return false;
    };
    let Ok(sig) = fetch_small(
        &format!("{url}.sig"),
        agora_protocol::sshsig::MAX_SIGNATURE_TEXT,
    ) else {
        return false;
    };
    let key_file = o
        .release_key
        .clone()
        .unwrap_or_else(|| home().join("release-key"));
    let Ok(key) = r::pinned_key(&key_file) else {
        return false;
    };
    r::verify_desktop_manifest(&bytes, &String::from_utf8_lossy(&sig), &key)
        .is_ok_and(|m| r::is_release_installer(&m, wanted, SYSTEM, FILE, app))
}

/// ADR-0188 (S3): `agora doctor`'s line for a second name beside this program that is not it: an earlier version's copy that an update
/// could not renew stays behind for good, so it is said, with the file (the update says it too). Only where the second name is a file
/// of the program (Windows): where it is a symlink, a plain `wing` is another program, which the installer named once.
pub(crate) fn second_name_doctor() -> Vec<agora_node::doctor::Check> {
    use agora_node::doctor::{Check, Status};
    if agora_platform::SECOND_NAME_IS_LINK {
        return Vec::new();
    }
    let Ok(program) = agora_platform::own_program() else {
        return Vec::new();
    };
    match agora_platform::second_name_beside(&program) {
        SecondName::Other(file) => vec![Check {
            id: "second-name-stale",
            status: Status::Warn,
            detail: file.display().to_string(),
            args: Vec::new(),
        }],
        SecondName::Absent | SecondName::Ours(_) | SecondName::NotRenewed(_) => Vec::new(),
    }
}

/// ADR-0188 (S3): the `PATH` of the person at this terminal, or `None` when this run may have another one: started by a service, a script
/// or an agent (no terminal, or an agent's variables), or by `sudo`, which gives its own `PATH`.
fn person_path() -> Option<std::ffi::OsString> {
    use std::io::IsTerminal;
    let own = std::io::stdin().is_terminal()
        && std::io::stdout().is_terminal()
        && ["SUDO_USER", "AGORA_AGENT_SOCKET"]
            .iter()
            .all(|v| std::env::var_os(v).is_none());
    own.then(|| std::env::var_os("PATH")).flatten()
}

/// ADR-0188 (S3): whether an update may make the second name beside `program`: the program has its own name and is not the root step's
/// copy, nothing of the second name is beside it (a link that leads nowhere counts), and no folder of `path` ([`person_path`]) has a
/// program of that name, which ours could hide. A `PATH` that is not known (`None`) may hold one: nothing is made then.
fn may_make_second_name(program: &Path, path: Option<std::ffi::OsString>) -> bool {
    let taken = |dir: &Path| {
        ["", ".exe", ".com", ".cmd", ".bat"]
            .iter()
            .filter(|end| end.is_empty() || !agora_platform::SECOND_NAME_IS_LINK)
            .any(|end| {
                std::fs::symlink_metadata(dir.join(format!("{}{end}", agora_platform::SECOND_NAME)))
                    .is_ok_and(|m| !m.is_dir())
            })
    };
    agora_platform::file_named(program, agora_platform::PROGRAM_NAME)
        && program != Path::new(agora_protocol::ROOT_STEP_PROGRAM)
        && !program.parent().is_none_or(taken)
        && path.is_some_and(|p| !std::env::split_paths(&p).any(|dir| taken(&dir)))
}

/// ADR-0188 (S3): makes the second name beside `program` and says so, where [`may_make_second_name`] allows it.
fn give_second_name(say: &Say, program: &Path) {
    if !may_make_second_name(program, person_path()) {
        return;
    }
    match agora_platform::make_second_name(program) {
        Ok(second) => say.out(
            key!("cli-update-second-name-made"),
            &[("file", second.display().to_string().into())],
        ),
        Err(_) => say.out(key!("cli-update-second-name-not-made"), &[]),
    }
}

/// t-14167: an update with nothing to install gives a missing second name too. The version that installed this one may not have known it,
/// and until the next release every `agora update` ends here.
fn missing_second_name(say: &Say) {
    if let Ok(program) = agora_platform::own_program() {
        give_second_name(say, &program);
    }
}

/// ADR-0188 (S3): whether `program` is a file `agora update` may write over: any name but the second one, `wing`.
fn replaceable(program: &Path) -> bool {
    !agora_platform::file_named(program, agora_platform::SECOND_NAME)
}

/// The desktop installer a release carries for this system (ADR-0048 Amendment F item 3, named by release.yml's `desktop` job), given
/// the app found here: on Linux the AppImage for an AppImage and the `.deb` for an installed program. `None` where no release builds
/// one (Linux and Windows on Arm, macOS on Intel).
fn desktop_installer(os: &str, arch: &str, app: &Path) -> Option<&'static str> {
    match (os, arch) {
        ("linux", "x86_64") => Some(
            if app
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("AppImage"))
            {
                "agora-desktop-linux-x86_64.AppImage"
            } else {
                "agora-desktop-linux-amd64.deb"
            },
        ),
        ("macos", "aarch64") => Some("agora-desktop-macos-arm64.dmg"),
        ("windows", "x86_64") => Some("agora-desktop-windows-x64.setup.exe"),
        _ => None,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn oversized_programs_are_not_reported_as_checksum_failures() {
        use agora_protocol::{Error, ErrorCode};
        let (size, _) = refused_release(Error::new(ErrorCode::UpdateTooLarge));
        assert_eq!(size, "cli-update-too-large");
        assert_eq!(why_not(size), "size");
        let (checksum, _) =
            refused_release(Error::new(ErrorCode::UpdateSignature).with("what", "binary"));
        assert_eq!(checksum, "cli-update-checksum");
        assert_eq!(why_not(checksum), "checksum");
    }

    #[test]
    fn cli_guidance_for_a_folder_excludes_the_authority_and_query() {
        assert_eq!(
            local_release_folder("file:///tmp/builds?test#part"),
            Some("/tmp/builds")
        );
        assert_eq!(
            local_release_folder("file://localhost/C:/test#part"),
            Some("/C:/test")
        );
        for base in [
            "file://user@host/path",
            "file:////host/path",
            "file:///dir\nnext",
            "https://example.test/x",
        ] {
            assert_eq!(local_release_folder(base), None);
        }
    }

    /// F518968: macOS's own curl (8.7.1) ends with 56 for a 404 over HTTP/2, 22 over HTTP/1.1. Both are the server's "not found"; a
    /// connection that broke before an answer, another HTTP error and an answer with a body are not.
    #[test]
    fn a_404_is_not_found_whichever_code_curl_ends_with() {
        assert!(is_not_found(Some(22), b"\n404"));
        assert!(is_not_found(Some(56), b"\n404"));
        for (code, written) in [
            (Some(56), &b"\n000"[..]),
            (Some(56), b"\n200"),
            (Some(56), b"\n503"),
            (Some(22), b"\n503"),
            (Some(22), b"half\n404"),
            (Some(56), b""),
            (Some(28), b"\n404"),
            (Some(0), b"\n404"),
            (None, b"\n404"),
        ] {
            assert!(!is_not_found(code, written), "{code:?} {written:?}");
        }
    }

    /// t-10452: the root updater is asked for the Agora folder a login service running the root copy runs, written however it is
    /// (through a link too); for another folder the update names the services' one, and with none readable it says so.
    #[test]
    fn the_root_updater_is_asked_only_for_the_folder_its_login_services_run() {
        let base = std::env::temp_dir().join(format!("agora-update-folder-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (home, scratch) = (base.join("home"), base.join("scratch"));
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&scratch).unwrap();
        // A link to the folder exists only where links are made here (Unix); every use of it below is Unix-only too.
        #[cfg(unix)]
        let linked = base.join("linked");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&home, &linked).unwrap();
        let node = |name: &str| (name == "agora-node").then(|| home.clone());
        let services = ["agora-node".to_owned()];
        let other = ServiceFolder::Other(home.clone());

        // A real update, under the services' own folder (or a link to it): the updater is asked.
        assert_eq!(service_folder(&services, &home, node), ServiceFolder::This);
        #[cfg(unix)]
        assert_eq!(
            service_folder(&services, &linked, node),
            ServiceFolder::This
        );
        // And a service registered through the link, for an update under the folder itself.
        #[cfg(unix)]
        assert_eq!(
            service_folder(&services, &home, |_| Some(linked.clone())),
            ServiceFolder::This
        );
        // An update under another folder (a test's scratch home): never; it is told the services' folder.
        assert_eq!(service_folder(&services, &scratch, node), other);
        assert_eq!(
            service_folder(&services, &base.join("missing"), node),
            other
        );
        // A service whose folder cannot be read, or none: never, and said so.
        assert_eq!(
            service_folder(&["agora-standby".to_owned()], &home, node),
            ServiceFolder::Unknown
        );
        assert_eq!(
            service_folder(&services, &home, |_| None),
            ServiceFolder::Unknown
        );
        assert_eq!(service_folder(&[], &home, node), ServiceFolder::Unknown);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_refused_signed_list_and_an_unnamed_version_are_told_in_plain_words() {
        // The part of the list that did not fit picks the sentence; none of the list's field names is ever quoted.
        for (field, id) in [
            (Some("version"), "cli-update-manifest-version"),
            (Some("channel"), "cli-update-manifest-channel"),
            (Some("target"), "cli-update-manifest-target"),
            (Some("targets"), "cli-update-manifest-target"),
            (Some("json"), "cli-update-manifest"),
            (Some("size"), "cli-update-manifest"),
            (None, "cli-update-manifest"),
        ] {
            assert_eq!(manifest_refusal(field), id, "{field:?}");
        }
        // A program that says another version is quoted; one that says nothing is not quoted as an empty answer.
        assert_eq!(
            version_refusal(Some("0.3.1".into())),
            ("cli-update-version-mismatch", "0.3.1".to_string())
        );
        for none in [None, Some(String::new())] {
            assert_eq!(
                version_refusal(none),
                ("cli-update-version-unknown", String::new())
            );
        }
    }

    /// ADR-0188 (S3): an update makes the second name only where nothing of that name is beside the program or on `PATH`, and never
    /// beside the root step's copy or for a program of another name.
    #[test]
    fn an_update_makes_the_second_name_only_where_it_hides_nothing() {
        let dir = std::env::temp_dir().join(format!("agora-update-made-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["bin", "theirs", "empty"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let exe = std::env::consts::EXE_SUFFIX;
        let program = dir.join("bin").join(format!("agora{exe}"));
        std::fs::write(&program, b"program").unwrap();
        let path =
            |dirs: &[&str]| Some(std::env::join_paths(dirs.iter().map(|d| dir.join(d))).unwrap());
        // Another `PATH` than the person's may lack the folder their own `wing` is in: not known, so none is made.
        assert!(!may_make_second_name(&program, None));
        assert!(may_make_second_name(
            &program,
            path(&["bin", "empty", "missing"])
        ));
        // A person's own `wing` anywhere on PATH, behind our folder too.
        std::fs::write(dir.join("theirs").join(format!("wing{exe}")), b"theirs").unwrap();
        assert!(!may_make_second_name(&program, path(&["bin", "theirs"])));
        assert!(may_make_second_name(&program, path(&["bin", "empty"])));
        // A folder named `wing` is no program.
        std::fs::create_dir_all(dir.join("empty/wing")).unwrap();
        assert!(may_make_second_name(&program, path(&["empty"])));
        assert!(!may_make_second_name(
            &dir.join("bin/agora-0.3"),
            path(&["empty"])
        ));
        assert!(!may_make_second_name(
            Path::new(agora_protocol::ROOT_STEP_PROGRAM),
            path(&["empty"])
        ));
        let made = agora_platform::make_second_name(&program).unwrap();
        assert!(made.is_file());
        assert!(
            !may_make_second_name(&program, path(&["empty"])),
            "made already"
        );
        #[cfg(unix)]
        {
            std::fs::remove_file(&made).unwrap();
            std::os::unix::fs::symlink("gone", &made).unwrap();
            assert!(
                !may_make_second_name(&program, path(&["empty"])),
                "a link to nowhere"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_update_never_writes_over_the_second_name() {
        assert!(replaceable(Path::new("/home/u/.local/bin/agora")));
        assert!(replaceable(Path::new(r"C:\Users\u\agora.exe")));
        assert!(replaceable(Path::new("/opt/tools/agora-0.3")));
        assert!(!replaceable(Path::new("/home/u/.local/bin/wing")));
        assert!(!replaceable(Path::new("WING.EXE")));
    }

    #[test]
    fn the_desktop_installer_is_the_one_the_release_carries_for_this_system() {
        let appimage = Path::new("/home/u/.local/bin/Agora_0.3.60_amd64.AppImage");
        let deb = Path::new("/usr/bin/agora-desktop");
        assert_eq!(
            desktop_installer("linux", "x86_64", appimage),
            Some("agora-desktop-linux-x86_64.AppImage")
        );
        assert_eq!(
            desktop_installer("linux", "x86_64", deb),
            Some("agora-desktop-linux-amd64.deb")
        );
        assert_eq!(
            desktop_installer("macos", "aarch64", Path::new("/Applications/Agora.app")),
            Some("agora-desktop-macos-arm64.dmg")
        );
        assert_eq!(
            desktop_installer("windows", "x86_64", Path::new(r"C:\A\Agora.exe")),
            Some("agora-desktop-windows-x64.setup.exe")
        );
        // No release builds these.
        assert_eq!(desktop_installer("linux", "aarch64", appimage), None);
        assert_eq!(
            desktop_installer("macos", "x86_64", Path::new("/Applications/Agora.app")),
            None
        );
        assert_eq!(desktop_installer("windows", "aarch64", deb), None);
    }

    /// F2451's review: a program just written is "busy" while a child some other thread forked before the file was closed has not
    /// exec'd yet. Here that child waits 1.5 s before exec, longer than the old 1 s of retries: the program is run once it is free,
    /// within the limit. It holds a copy of every descriptor of the test process meanwhile, so the case runs alone in a process of its
    /// own (this test binary again, with only it selected).
    #[cfg(unix)]
    #[test]
    fn a_busy_program_is_run_once_it_is_free_within_the_limit() {
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "update::tests::busy_program_alone",
                "--test-threads",
                "1",
                "--nocapture",
            ])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout).into_owned()
            + &String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success() && text.contains("1 passed"), "{text}");
    }

    /// t-15499: the checked program is asked with no environment; only a number is an answer, and one that hangs is ended in time.
    #[cfg(unix)]
    #[test]
    fn a_program_says_its_link_version_as_a_number_or_nothing() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("agora-link-version-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let program = dir.join("program");
        let answers = |script: &str| {
            std::fs::write(&program, format!("#!/bin/sh\n{script}\n")).unwrap();
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
            link_version(&program)
        };
        assert_eq!(
            answers("[ \"$1 $2\" = 'hold link-version' ] && echo 12"),
            Some(12)
        );
        assert_eq!(answers("echo \"${HOME:-7}\""), Some(7));
        assert_eq!(answers("echo 'Unknown command'; exit 2"), None);
        assert_eq!(answers("echo -1"), None);
        assert_eq!(answers("echo 99999999"), None);
        let asked = std::time::Instant::now();
        assert_eq!(answers("exec /bin/sleep 60"), None);
        assert!(asked.elapsed() < std::time::Duration::from_secs(30));
        assert_eq!(link_version(&dir.join("none")), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The case of [`a_busy_program_is_run_once_it_is_free_within_the_limit`], run by it in a process of its own.
    #[cfg(unix)]
    #[test]
    #[ignore = "run alone by a_busy_program_is_run_once_it_is_free_within_the_limit"]
    fn busy_program_alone() {
        use std::io::{Read, Write};
        use std::os::unix::process::CommandExt;
        let dir = std::env::temp_dir().join(format!("agora-busy-update-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let program = dir.join("program");
        let mut file = std::fs::File::create(&program).unwrap();
        file.write_all(b"#!/bin/sh\necho 'Agora 9.9.9'\n").unwrap();
        // While the file is open for writing, another thread forks; its child says so, then waits 1.5 s before exec.
        let (mut forked, mut tell) = std::io::pipe().unwrap();
        let sibling = std::thread::spawn(move || {
            let mut cmd = std::process::Command::new("/bin/sh");
            cmd.args(["-c", "exit 0"]);
            // SAFETY: between fork and exec the child only writes one byte to a pipe and sleeps.
            unsafe {
                cmd.pre_exec(move || {
                    let _ = tell.write(b"f");
                    std::thread::sleep(std::time::Duration::from_millis(1500));
                    Ok(())
                });
            }
            let _ = cmd.status();
        });
        let mut byte = [0u8; 1];
        forked.read_exact(&mut byte).unwrap();
        drop(file);
        agora_platform::set_executable(&program, true).unwrap();
        assert_eq!(program_version(&program).as_deref(), Some("9.9.9"));
        sibling.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_newest_version_comes_from_the_end_of_the_redirect() {
        assert_eq!(
            version_from_redirect("https://github.com/o/r/releases/tag/v0.2.0"),
            Some("0.2.0".into())
        );
        assert_eq!(
            version_from_redirect("https://github.com/o/r/releases/tag/v0.2.0/\n"),
            Some("0.2.0".into())
        );
        assert_eq!(
            version_from_redirect("https://github.com/o/r/releases"),
            None
        );
        assert_eq!(version_from_redirect("https://x/tag/v1.2-beta"), None);
    }

    #[test]
    fn the_desktop_note_names_the_installer_only_for_an_older_or_unknown_app() {
        // t-4396: an app already at the release (or newer) gets no note; an older one is told it is older; one whose version this
        // system cannot read keeps the "if it is older" note.
        assert_eq!(desktop_note(Some("0.3.61"), "0.3.61"), None);
        assert_eq!(desktop_note(Some("0.3.62"), "0.3.61"), None);
        assert_eq!(
            desktop_note(Some("0.3.60"), "0.3.61"),
            Some("cli-update-desktop-app-older")
        );
        assert_eq!(desktop_note(None, "0.3.61"), Some("cli-update-desktop-app"));
        assert_eq!(
            desktop_note(Some("odd"), "0.3.61"),
            Some("cli-update-desktop-app")
        );
    }

    #[test]
    fn only_a_clearly_newer_version_updates() {
        assert!(newer("0.2.0", "0.1.0") && newer("0.10.0", "0.9.9") && newer("1.0.0", "0.99.0"));
        assert!(
            !newer("0.1.0", "0.1.0")
                && !newer("0.1.0", "0.2.0")
                && !newer("x", "0.1.0")
                && !newer("0.2", "x")
        );
    }

    #[test]
    fn this_platform_has_a_release_or_says_so() {
        // Whatever this runs on, the answer is a known triple or nothing, never a guess.
        if let Some((t, _)) = target() {
            assert!(t.contains('-'));
        }
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn a_copy_beside_the_program_has_its_own_name_and_only_an_ended_updates_one_goes() {
        let dir = std::env::temp_dir().join(format!("agora-ready-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("agora");
        let (one, two) = (Ready::place(&exe).unwrap(), Ready::place(&exe).unwrap());
        assert_ne!(one, two);
        assert!(!one.exists() && !two.exists());
        // One stopped long ago, one that may still run, and names that are not ours.
        let others = [
            "agora.new-1",
            "agora.new-notes",
            "other.new-0123456789abcdef0123456789abcdef",
        ];
        let others = others.map(|n| dir.join(n));
        for file in [&one, &two].into_iter().chain(&others) {
            std::fs::write(file, b"x").unwrap();
            if *file != two {
                let old = std::time::SystemTime::now() - 2 * READY_ENDED;
                let open = std::fs::OpenOptions::new().write(true).open(file).unwrap();
                open.set_modified(old).unwrap();
            }
        }
        Ready::place(&exe).unwrap();
        assert!(!one.exists() && two.exists() && others.iter().all(|o| o.exists()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn create_staging_dir_creates_unique_private_directory() {
        let base = std::env::temp_dir().join(format!("agora-update-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let d1 = create_staging_dir(&base).unwrap();
        let d2 = create_staging_dir(&base).unwrap();
        assert_ne!(d1, d2);
        assert!(d1.is_dir() && d2.is_dir());
        assert!(agora_platform::ensure_private_dir(&d1).is_ok());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn the_version_is_the_word_after_agora_on_the_first_line() {
        assert_eq!(version_in("Agora 0.3.48\n"), Some("0.3.48".into()));
        assert_eq!(version_in("Agora 1.0.0-rc.1"), Some("1.0.0-rc.1".into()));
        for bad in [
            "",
            "agora 0.3.48",
            "Agora",
            "Agora 0.3.48;rm",
            "other\nAgora 0.3.48",
            "updated-program",
        ] {
            assert_eq!(version_in(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn f419_newer_ignores_trailing_zeros_and_rejects_plus() {
        assert!(!newer("1.2.0", "1.2"));
        assert!(!newer("1.2", "1.2.0"));
        assert!(!newer("+2.0.0", "1.0.0"));
        assert!(newer("1.2.1", "1.2.0"));
    }
}
