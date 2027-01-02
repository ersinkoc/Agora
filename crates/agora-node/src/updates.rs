//! ADR-0019 Amendment A (t-601): a node's update from its hub, the fetch and its checks. The hub's word is never trusted: the node
//! takes the release the person signed (`NodeUpdate`: version, channel, target, the manifest's and the binary's SHA-256), asks the hub
//! for its releases of that channel (`ReleaseList`), checks that the manifest the hub hands over is the one signed (its SHA-256) and
//! that the release key this node pins signed it (`release::verify_manifest`), that it names this version, channel and target and the
//! binary signed, then fetches that binary on a stream of its link under its own credit (`ReleaseFetch`, frame kinds 23 to 25) into a
//! private staging folder, and checks the file's size and SHA-256 against its own copy of the entry before anything uses it. Applying
//! it (the swap) is a later step.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use agora_protocol::frame::kinds::{RELEASE_CREDIT, RELEASE_DATA, RELEASE_END};
use agora_protocol::sshsig::PublicKey;
use agora_protocol::{v1, Error, ErrorCode};
use prost::Message;

use crate::release;

/// The credit this node grants a release stream at a time; more as it writes half of it.
pub const WINDOW: u32 = 256 * 1024;
/// How long the node waits for the hub's next frame of a release stream.
pub const FRAME_WAIT: Duration = Duration::from_secs(60);
/// How long one release stream may take on the node, every frame together: the hub's own limit (30 minutes, docs/specs/protocol.md)
/// and a margin. A hub that keeps sending within the credit but never finishes holds the node's one update no longer than this (t-633).
pub const STREAM_DEADLINE: Duration = Duration::from_secs(35 * 60);
/// How long the node waits for the hub's answer to `ReleaseList` or `ReleaseFetch`. Coupled with the hub's wait for the first credit on a
/// release stream (`agora_hub::releases::FIRST_CREDIT`): the hub's must not be longer, or a node that gave up here leaves its place on
/// the hub taken and its retry gets `update.busy` (t-633 O2; `crates/agora/tests/release_waits.rs` checks the two).
pub const ANSWER_WAIT: Duration = Duration::from_secs(30);

/// What the hub gives an update: its releases and one binary's stream (the uplink's `MeshOut`; a fake hub in tests).
pub trait ReleaseSource {
    /// `ReleaseList` for `channel`.
    fn list(&self, channel: &str) -> Result<v1::ReleaseListResult, Error>;
    /// `ReleaseFetch`: the hub's answer and the stream it named, taken before any credit is granted.
    fn fetch(
        &self,
        version: &str,
        target: &str,
    ) -> Result<(v1::ReleaseFetchResult, Box<dyn ReleaseStream>), Error>;
}

/// One release stream as the node sees it.
pub trait ReleaseStream {
    /// The hub's next frame, waiting at most `wait`.
    fn recv(&mut self, wait: Duration) -> Received;
    /// Sends one of the node's frames (its credit, its end); `false` when the link is gone.
    fn send(&mut self, kind: u8, payload: Vec<u8>) -> bool;
}

impl ReleaseStream for crate::uplink_client::MeshReleaseStream {
    fn recv(&mut self, wait: Duration) -> Received {
        crate::uplink_client::MeshReleaseStream::recv(self, wait)
    }
    fn send(&mut self, kind: u8, payload: Vec<u8>) -> bool {
        crate::uplink_client::MeshReleaseStream::send(self, kind, payload)
    }
}

/// What a release stream gave.
#[derive(Debug, PartialEq, Eq)]
pub enum Received {
    /// One frame: its kind and payload.
    Frame(u8, Vec<u8>),
    /// The stream (or the link) ended.
    Ended,
    /// Nothing came in time.
    TimedOut,
}

/// The release a person's signed decision names (`NodeUpdate`, checked by `Grants::node_update_action`), or the one this node's
/// `update.auto` chose ([`choose_by_policy`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wanted {
    pub version: String,
    pub channel: String,
    pub target: String,
    pub manifest_sha256: String,
    pub binary_sha256: String,
}

impl From<&v1::NodeUpdate> for Wanted {
    fn from(u: &v1::NodeUpdate) -> Self {
        Self {
            version: u.version.clone(),
            channel: u.channel.clone(),
            target: u.target.clone(),
            manifest_sha256: u.manifest_sha256.clone(),
            binary_sha256: u.binary_sha256.clone(),
        }
    }
}

fn sha256_hex(b: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, b)
        .as_ref()
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}

fn signature(what: &str) -> Error {
    Error::new(ErrorCode::UpdateSignature).with("what", what)
}

/// The release `w` from `src`, checked as the module says, as a file in `staging` (a private folder of this update's own), with its
/// entry. Nothing of the hub's is believed: the manifest must be the one signed and verify under `key`, the binary the one it names
/// and the person signed, the stream within this node's credit and no longer than the entry. On any refusal the file is removed.
pub fn fetch_release(
    src: &dyn ReleaseSource,
    key: &PublicKey,
    w: &Wanted,
    staging: &Path,
) -> Result<(PathBuf, release::Target), Error> {
    let listed = src.list(&w.channel)?;
    let entry = listed
        .releases
        .iter()
        .find(|e| e.version == w.version)
        .ok_or_else(|| {
            Error::new(ErrorCode::UpdateNotAvailable).with("version", w.version.as_str())
        })?;
    // The manifest the person's device saw and signed, byte for byte, then the release key's signature over it.
    if entry.manifest.len() > release::MAX_MANIFEST_BYTES
        || sha256_hex(&entry.manifest) != w.manifest_sha256
    {
        return Err(signature("manifest"));
    }
    let manifest = release::verify_manifest(&entry.manifest, &entry.manifest_sig, key)?;
    let target = release::entry(&manifest, &w.version, &w.channel, &w.target)?.clone();
    if target.sha256 != w.binary_sha256 {
        return Err(signature("binary"));
    }
    if target.size > release::MAX_PROGRAM_BYTES {
        return Err(Error::new(ErrorCode::UpdateTooLarge));
    }
    let (answer, mut stream) = src.fetch(&w.version, &w.target)?;
    if answer.size != target.size || answer.sha256 != target.sha256 {
        return Err(signature("binary"));
    }
    let file = staging.join(&target.file);
    let received = receive(stream.as_mut(), &file, target.size)
        .and_then(|()| release::check_program(&file, &target));
    if let Err(e) = received {
        let _ = std::fs::remove_file(&file);
        return Err(e);
    }
    Ok((file, target))
}

/// Writes the stream's `size` bytes to `file` (created new), granting [`WINDOW`] of credit at a time and more as half of it is
/// written. More than `size`, or data past the credit, is refused (`update.signature`, binary) and the stream ended; an end before
/// `size` bytes is `update.not_available`, a silent hub or one not done within [`STREAM_DEADLINE`] `node.timeout` (the stream ended
/// as expired), a lost link `node.offline`.
fn receive(stream: &mut dyn ReleaseStream, file: &Path, size: u64) -> Result<(), Error> {
    receive_within(stream, file, size, STREAM_DEADLINE)
}

/// [`receive`] with the whole stream's deadline `total`.
fn receive_within(
    stream: &mut dyn ReleaseStream,
    file: &Path,
    size: u64,
    total: Duration,
) -> Result<(), Error> {
    let deadline = std::time::Instant::now() + total;
    let end = |stream: &mut dyn ReleaseStream, why: v1::PreviewCloseReason, got: u64| {
        let e = v1::PreviewEnd {
            reason: why as i32,
            bytes_to_target: got,
            bytes_from_target: 0,
        };
        let _ = stream.send(RELEASE_END, e.encode_to_vec());
    };
    let mut out = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(file)
        .map_err(|_| Error::new(ErrorCode::Internal).with("incident_id", "update.staging"))?;
    let first = u32::try_from(size.min(u64::from(WINDOW)))
        .unwrap_or(WINDOW)
        .max(1);
    if !stream.send(
        RELEASE_CREDIT,
        v1::PreviewCredit { bytes: first }.encode_to_vec(),
    ) {
        return Err(Error::new(ErrorCode::NodeOffline));
    }
    let mut credit = u64::from(first);
    let mut got: u64 = 0;
    let mut owed: u64 = 0;
    loop {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            end(stream, v1::PreviewCloseReason::Expired, got);
            return Err(Error::new(ErrorCode::NodeTimeout));
        }
        match stream.recv(FRAME_WAIT.min(left)) {
            Received::Frame(RELEASE_DATA, data) => {
                let n = data.len() as u64;
                if n > credit || got + n > size {
                    end(stream, v1::PreviewCloseReason::Protocol, got);
                    return Err(signature("binary"));
                }
                out.write_all(&data).map_err(|_| {
                    Error::new(ErrorCode::Internal).with("incident_id", "update.staging")
                })?;
                credit -= n;
                got += n;
                owed += n;
                let left = size - got;
                if owed >= u64::from(WINDOW / 2) && left > credit {
                    let more = u32::try_from(owed.min(left - credit)).unwrap_or(WINDOW);
                    if !stream.send(
                        RELEASE_CREDIT,
                        v1::PreviewCredit { bytes: more }.encode_to_vec(),
                    ) {
                        return Err(Error::new(ErrorCode::NodeOffline));
                    }
                    credit += u64::from(more);
                    owed = 0;
                }
            }
            Received::Frame(RELEASE_END, _) if got == size => break,
            Received::Frame(RELEASE_END, _) => {
                return Err(Error::new(ErrorCode::UpdateNotAvailable));
            }
            Received::Frame(_, _) => {}
            Received::Ended if got == size => break,
            Received::Ended => return Err(Error::new(ErrorCode::NodeOffline)),
            Received::TimedOut => {
                end(stream, v1::PreviewCloseReason::Expired, got);
                return Err(Error::new(ErrorCode::NodeTimeout));
            }
        }
    }
    out.flush()
        .and_then(|()| out.sync_all())
        .map_err(|_| Error::new(ErrorCode::Internal).with("incident_id", "update.staging"))
}

// ---- an update on this node ------------------------------------------------------------------------------------------------

/// The capability a node offers once it applies updates from its hub (offered when the apply step is built).
pub const CAPABILITY: &str = agora_protocol::handshake::NODE_UPDATE_V1;
/// Set by a supervisor that restarts its node into an update and puts the previous program back when the new one fails
/// (`AGORA_SUPERVISOR=update-v1`); without it an update is `update.supervisor_too_old` until the service is restarted once.
pub const SUPERVISOR_ENV: &str = "AGORA_SUPERVISOR";
pub const SUPERVISOR_UPDATE: &str = "update-v1";
static SUPERVISED: OnceLock<Option<PathBuf>> = OnceLock::new();

/// Takes what this process's supervisor told it ([`SUPERVISOR_ENV`], [`PROGRAM_ENV`]) out of the environment, so nothing started from
/// here inherits it: an Agora in an agent's shell would take it for its own, offer the update, and put it over the outer program
/// (t-19541). `own` says whether the words can be for this process ([`agora_platform::end_with_supervisor`]; otherwise they only go) and
/// is asked once they are out, as it may start a thread. Call this at the very start of `main`, before any other thread exists (it
/// changes the environment).
pub fn take_supervisor_words(own: impl FnOnce() -> bool) {
    let supervisor = std::env::var(SUPERVISOR_ENV).ok();
    let program = std::env::var_os(PROGRAM_ENV);
    std::env::remove_var(SUPERVISOR_ENV);
    std::env::remove_var(PROGRAM_ENV);
    let own = own();
    let program = program
        .filter(|p| own && supervised_by(supervisor.as_deref(), Some(p)))
        .map(PathBuf::from);
    let _ = SUPERVISED.set(program);
}

/// The program this process runs, as its supervisor resolved it, when that supervisor restarts it into an update and puts the previous
/// one back ([`take_supervisor_words`]). `None` otherwise: an older supervisor, or a role started by hand.
pub fn supervised_program() -> Option<&'static Path> {
    SUPERVISED.get()?.as_deref()
}

/// Whether this process runs under a supervisor that restarts into an update and names the program it runs
/// ([`supervised_program`]): only then does the node offer [`CAPABILITY`].
pub fn supervised_for_updates() -> bool {
    supervised_program().is_some()
}

/// ADR-0019 Amendment D (t-6297): whether this node offers `node.restart.v1`: under a supervisor that restarts it
/// ([`supervised_for_updates`]) and while its policy in `data` allows a restart from the window (`node.restart`, read at each dial).
pub fn restart_offered_for(data: Option<&Path>) -> bool {
    supervised_for_updates()
        && data.is_some_and(|d| {
            !crate::daemon::read_policy(&d.join(crate::daemon::POLICY_FILE)).restart_off
        })
}

/// [`supervised_for_updates`] on the two values: the supervisor says `update-v1` and names the program it runs; either alone is not.
pub fn supervised_by(supervisor: Option<&str>, program: Option<&std::ffi::OsStr>) -> bool {
    supervisor == Some(SUPERVISOR_UPDATE) && program.is_some_and(|p| !p.is_empty())
}

/// ADR-0019 Amendment A decision 4 (t-645 step 4): `(update_auto, update_auto_off)` for `NodeOnline` and `agora status`: `update.auto`
/// as the policy says it (`off` for an unreadable file), and, when it is set but does nothing, why: `unreadable`, `channel` (not the
/// channel the node follows: it never switches channels), `supervisor` (no supervisor that restarts into an update); empty otherwise.
pub fn auto_words(
    auto: crate::daemon::UpdateAuto,
    preview: bool,
    unreadable: bool,
    supervised: bool,
) -> (&'static str, &'static str) {
    use crate::daemon::UpdateAuto;
    if unreadable {
        return ("off", "unreadable");
    }
    let (word, wants_preview) = match auto {
        UpdateAuto::Off => return ("off", ""),
        UpdateAuto::Stable => ("stable", false),
        UpdateAuto::Preview => ("preview", true),
    };
    if wants_preview != preview {
        (word, "channel")
    } else if !supervised {
        (word, "supervisor")
    } else {
        (word, "")
    }
}

/// `<data>/update-failed`: the releases that failed here (`version sha256` per line), never applied again.
pub const FAILED_FILE: &str = "update-failed";
/// `<data>/update-staging`: each update's own private folder, under it; removed at the next
/// start ([`clear_staging`]) and before the next update.
pub const STAGING_DIR: &str = "update-staging";

/// The step that puts a fetched and checked release in place and restarts into it (the supervisor's part, ADR-0019 Amendment A
/// decisions 5 and 6). `Ok` only when it handed over (the process is about to end).
pub trait Apply: Send + Sync {
    fn apply(&self, staged: &Path, target: &release::Target, version: &str) -> Result<(), Error>;

    /// ADR-0019 Amendment D (t-6297): restart into the program that runs, without a swap: the restart marker ([`mark_restart`]), then
    /// the same clean stop and end with [`EXIT_UPDATE`]. `Ok` only when the stop was asked (the process is about to end). A step that
    /// cannot restart says so as a supervisor that cannot.
    fn restart(&self) -> Result<(), Error> {
        Err(Error::new(ErrorCode::UpdateSupervisorTooOld))
    }
}

/// The exit code a node ends with to hand over to the release it just put in place: its supervisor starts the program again at once
/// and puts the previous one back if the new one does not start ([`HANDOFF_FILE`]).
pub const EXIT_UPDATE: i32 = 75;
/// Set by a supervisor that restarts into an update: the program path it resolved at its start, the one an update replaces (never the
/// node's own `current_exe`, which a replaced file can make `… (deleted)`).
pub const PROGRAM_ENV: &str = "AGORA_PROGRAM";
/// `<home>/run/node.version`: `version pid` of the node, written once it is up on this machine (its control socket bound, its ledger
/// read). What the supervisor waits for after an update; whether the node reaches its hub is said apart and never puts it back.
pub const VERSION_FILE: &str = "node.version";
/// `<home>/run/node.update`: the update a node handed to its supervisor (the release, its binary's SHA-256, the previous program, the
/// data folder), written before the swap; read only after an exit with [`EXIT_UPDATE`].
pub const HANDOFF_FILE: &str = "node.update";
/// `<home>/run/node.update.unchecked`: an update whose new node had not said it was up when its supervisor was asked to stop, in the
/// lines of [`HANDOFF_FILE`]. The next supervisor finishes its check (t-601).
pub const UNCHECKED_FILE: &str = "node.update.unchecked";
/// ADR-0019 Amendment D decision D3 (t-6297): `<home>/run/node.restart`, the pid of a node that is about to end with [`EXIT_UPDATE`]
/// only to start again as it is (no update, nothing to check or put back). Written right before the stop ([`mark_restart`]); its
/// supervisor reads and removes it after an exit with [`EXIT_UPDATE`] from that pid ([`take_restart`]) and starts the same program at
/// once, not counted as a crash.
pub const RESTART_FILE: &str = "node.restart";
/// ADR-0019 Amendment D decision D3: `<home>/run/hub.restart`, the same marker for the hub (D2's `HubRestartPlain`), read by the hub's
/// supervisor in the same way.
pub const HUB_RESTART_FILE: &str = "hub.restart";
/// How long after its own start a node refuses a restart from the window (`node.restart_too_soon`), so a window that resends, or a
/// replayed batch of signed decisions, cannot hold a machine in a restart loop.
pub const RESTART_AFTER_START_MS: u64 = 2 * 60 * 1000;

/// Writes the restart marker ([`RESTART_FILE`] in `run_dir`) for `pid`: owner-only, written whole.
pub fn mark_restart(run_dir: &Path, pid: u32) -> std::io::Result<()> {
    agora_platform::write_private(&run_dir.join(RESTART_FILE), format!("{pid}\n").as_bytes())
}

/// Writes the hub's restart marker ([`HUB_RESTART_FILE`] in `run_dir`) for `pid`, as [`mark_restart`] does the node's.
pub fn mark_hub_restart(run_dir: &Path, pid: u32) -> std::io::Result<()> {
    agora_platform::write_private(
        &run_dir.join(HUB_RESTART_FILE),
        format!("{pid}\n").as_bytes(),
    )
}

/// The one reader of a supervisor's markers (`node.restart`, `hub.restart`, and C3's `node.back`): a line whose last word is the pid
/// of the child it is for, after any words it carries. Gives those words (empty for a bare pid) when it names `pid`. The file is
/// removed in any case: one naming another child, or no pid at all, is stale and never read again.
pub fn take_pid_marker(path: &Path, pid: u32) -> Option<String> {
    let text = std::fs::read_to_string(path).ok();
    let _ = std::fs::remove_file(path);
    let text = text?;
    let mut words: Vec<&str> = text.split_whitespace().collect();
    let named = words.pop()?.parse::<u32>().ok()?;
    (named == pid).then(|| words.join(" "))
}

/// Whether the node `pid` that just ended asked to be restarted as it is ([`RESTART_FILE`] in `run_dir` names it). The marker is
/// removed in any case: a stale one (another pid, or not a pid) is ignored and never read again.
pub fn take_restart(run_dir: &Path, pid: u32) -> bool {
    take_pid_marker(&run_dir.join(RESTART_FILE), pid).is_some_and(|words| words.is_empty())
}

/// Whether the hub `pid` that just ended asked to be restarted as it is ([`HUB_RESTART_FILE`] in `run_dir`), as [`take_restart`].
pub fn take_hub_restart(run_dir: &Path, pid: u32) -> bool {
    take_pid_marker(&run_dir.join(HUB_RESTART_FILE), pid).is_some_and(|words| words.is_empty())
}

/// Says that this node (`version`, `pid`) is up on this machine ([`VERSION_FILE`] in `run_dir`).
pub fn write_started(run_dir: &Path, version: &str, pid: u32) -> std::io::Result<()> {
    agora_platform::write_private(
        &run_dir.join(VERSION_FILE),
        format!("{version} {pid}\n").as_bytes(),
    )
}

/// The version and pid in [`VERSION_FILE`], when there is one.
pub fn read_started(run_dir: &Path) -> Option<(String, u32)> {
    let text = std::fs::read_to_string(run_dir.join(VERSION_FILE)).ok()?;
    let mut words = text.split_whitespace();
    let version = words.next()?.to_string();
    let pid = words.next()?.parse().ok()?;
    agora_protocol::release::version_shape(&version).then_some((version, pid))
}

/// An update handed to the supervisor ([`HANDOFF_FILE`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Handoff {
    pub version: String,
    pub sha256: String,
    pub previous: PathBuf,
    pub data_dir: PathBuf,
}

impl Handoff {
    /// Writes it in `run_dir`, one `key=value` per line.
    pub fn write(&self, run_dir: &Path) -> std::io::Result<()> {
        self.write_as(&run_dir.join(HANDOFF_FILE))
    }

    /// Keeps it for the next supervisor ([`UNCHECKED_FILE`]): its new node had not said it was up when this one was asked to stop.
    pub fn keep_unchecked(&self, run_dir: &Path) -> std::io::Result<()> {
        self.write_as(&run_dir.join(UNCHECKED_FILE))
    }

    /// The update a stopped supervisor left unchecked, when it is whole and private to this user (a regular file of its own, not a
    /// link, that no other user can read or write, as [`Self::keep_unchecked`] writes it); taken (the file is removed either way).
    pub fn take_unchecked(run_dir: &Path) -> Option<Self> {
        let file = run_dir.join(UNCHECKED_FILE);
        let h = read_private_text(&file).and_then(|text| Self::parse(&text));
        let _ = std::fs::remove_file(file);
        h
    }

    fn write_as(&self, file: &Path) -> std::io::Result<()> {
        let text = format!(
            "version={}\nsha256={}\nprevious={}\ndata={}\n",
            self.version,
            self.sha256,
            self.previous.display(),
            self.data_dir.display()
        );
        agora_platform::write_private(file, text.as_bytes())
    }

    /// The one in `run_dir`, when it is whole.
    pub fn read(run_dir: &Path) -> Option<Self> {
        Self::read_as(&run_dir.join(HANDOFF_FILE))
    }

    fn read_as(file: &Path) -> Option<Self> {
        Self::parse(&std::fs::read_to_string(file).ok()?)
    }

    fn parse(text: &str) -> Option<Self> {
        let get = |k: &str| {
            text.lines()
                .find_map(|l| l.strip_prefix(k).and_then(|r| r.strip_prefix('=')))
                .map(str::to_string)
        };
        let h = Self {
            version: get("version")?,
            sha256: get("sha256")?,
            previous: PathBuf::from(get("previous")?),
            data_dir: PathBuf::from(get("data")?),
        };
        agora_protocol::release::version_shape(&h.version).then_some(h)
    }

    /// Forgets it (the supervisor took it, or it was not used).
    pub fn clear(run_dir: &Path) {
        let _ = std::fs::remove_file(run_dir.join(HANDOFF_FILE));
    }
}

/// The text of a small file only this user can have written or read: opened without following a link, a regular file, not owned by
/// another user or open to others (Unix; on Windows `write_private`'s owner-only ACL protects it).
fn read_private_text(path: &Path) -> Option<String> {
    use std::io::Read;
    let file = agora_platform::open_read_no_follow(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file()
        || agora_platform::others_can_write(&meta)
        || agora_platform::others_can_read(&meta)
    {
        return None;
    }
    let mut text = String::new();
    file.take(4096).read_to_string(&mut text).ok()?;
    Some(text)
}

/// `path` with `suffix` added to its file name (`agora` → `agora.new`).
pub fn beside(path: &Path, suffix: &str) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(suffix);
    PathBuf::from(p)
}

/// A copy of `from` at `to` (replacing it), on disk before this returns.
fn copy_synced(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::copy(from, to)?;
    std::fs::OpenOptions::new().write(true).open(to)?.sync_all()
}

/// ADR-0019 Amendment A decision 5: the swap. The checked release is copied beside the program (`<program>.new`, on its disk, synced),
/// the running program is copied (never linked) to `<program>.previous`, the hand-off is written, and the new file is renamed over the
/// program ([`agora_platform::replace_program`]: Windows moves the running one aside first). Then the node is asked to stop cleanly
/// and end with [`EXIT_UPDATE`]; its supervisor starts the program again at once. On a failure before the rename nothing changed.
pub struct Swap {
    program: PathBuf,
    run_dir: PathBuf,
    data_dir: PathBuf,
    stop: Box<dyn Fn() + Send + Sync>,
}

impl Swap {
    pub fn new(
        program: PathBuf,
        run_dir: PathBuf,
        data_dir: PathBuf,
        stop: Box<dyn Fn() + Send + Sync>,
    ) -> Self {
        Self {
            program,
            run_dir,
            data_dir,
            stop,
        }
    }
}

impl Apply for Swap {
    fn apply(&self, staged: &Path, target: &release::Target, version: &str) -> Result<(), Error> {
        let fail = || Error::new(ErrorCode::Internal).with("incident_id", "update.swap");
        let new = beside(&self.program, ".new");
        let previous = beside(&self.program, ".previous");
        let undo = || {
            let _ = std::fs::remove_file(&new);
            Handoff::clear(&self.run_dir);
        };
        let handoff = Handoff {
            version: version.to_string(),
            sha256: target.sha256.clone(),
            previous: previous.clone(),
            data_dir: self.data_dir.clone(),
        };
        let prepared = copy_synced(staged, &new)
            .and_then(|()| copy_synced(&self.program, &previous))
            .and_then(|()| handoff.write(&self.run_dir));
        if prepared.is_err() {
            undo();
            return Err(fail());
        }
        // The staged file was checked; its copy is checked again before it replaces anything (a short or changed copy is refused).
        if let Err(e) = release::check_program(&new, target) {
            undo();
            return Err(e);
        }
        if agora_platform::replace_program(&new, &self.program).is_err() {
            undo();
            return Err(fail());
        }
        (self.stop)();
        Ok(())
    }

    fn restart(&self) -> Result<(), Error> {
        mark_restart(&self.run_dir, std::process::id())
            .map_err(|_| Error::new(ErrorCode::Internal).with("incident_id", "node.restart"))?;
        (self.stop)();
        Ok(())
    }
}

/// Whether `version` with binary `sha256` failed here before (`<data>/update-failed`), or may have: a list that cannot be read says
/// nothing, and a release that failed is never applied again.
pub fn failed_before(data_dir: &Path, version: &str, sha256: &str) -> bool {
    match crate::if_there::text(&data_dir.join(FAILED_FILE)) {
        Ok(list) => list.is_some_and(|l| lists(&l, version, sha256)),
        Err(e) => {
            crate::log_line!("update: the list of failed releases cannot be read ({e})");
            true
        }
    }
}

fn lists(failed: &str, version: &str, sha256: &str) -> bool {
    failed
        .lines()
        .any(|l| l.split_whitespace().eq([version, sha256]))
}

/// Records that `version` with binary `sha256` failed here: it is never applied again, by a decision or by policy.
pub fn record_failed(data_dir: &Path, version: &str, sha256: &str) -> std::io::Result<()> {
    let path = data_dir.join(FAILED_FILE);
    // Written whole, so read whole first: the releases already on it stay.
    let mut text = crate::if_there::text(&path)?.unwrap_or_default();
    if lists(&text, version, sha256) {
        return Ok(());
    }
    text.push_str(&format!("{version} {sha256}\n"));
    agora_platform::write_private(&path, text.as_bytes())
}

/// `<data>/update-pending`: the release this node is about to hand over to its supervisor (`version sha256 person|policy`), written
/// before the swap by the node itself (so any supervisor will do) and read once by the node that starts next: the new release says it
/// is done, the program put back says the release was put back (ADR-0019 Amendment A; the supervisor's own notes stay local).
pub const PENDING_FILE: &str = "update-pending";

/// Records the release about to be put in place, and whether this node's policy asked for it (`update.auto`) or a person did.
pub fn record_pending(
    data_dir: &Path,
    version: &str,
    sha256: &str,
    by_policy: bool,
) -> std::io::Result<()> {
    let by = if by_policy { "policy" } else { "person" };
    // Whole and on disk before the swap (beside it and renamed over it, never through a link).
    agora_platform::write_private_durable(
        &data_dir.join(PENDING_FILE),
        format!("{version} {sha256} {by}\n").as_bytes(),
    )
}

/// How the update the previous node handed over went, read once by this node (`current` is its version) and forgotten: `done` when
/// it runs that release, `put_back` when that release was recorded as failed meanwhile (the supervisor put the previous program back),
/// nothing otherwise (it ended before the swap, another release failed, or the file is garbled): never a guess. With whether the
/// policy asked for it.
pub fn previous_outcome(data_dir: &Path, current: &str) -> Option<(String, &'static str, bool)> {
    let path = data_dir.join(PENDING_FILE);
    // A small regular file of this node's own, never through a link; read once, whatever it holds.
    let bytes = agora_platform::read_small_regular_file_no_follow(&path, 4096);
    let _ = std::fs::remove_file(&path);
    let bytes = bytes.ok()?;
    let text = std::str::from_utf8(&bytes).ok()?;
    let mut words = text.split_whitespace();
    let (version, sha256, by) = (words.next()?, words.next()?, words.next()?);
    let whole = words.next().is_none()
        && agora_protocol::release::version_shape(version)
        && sha256.len() == 64
        && sha256.bytes().all(|b| b.is_ascii_hexdigit())
        && matches!(by, "person" | "policy");
    if !whole {
        return None;
    }
    let stage = if version == current {
        "done"
    } else if matches!(crate::if_there::text(&data_dir.join(FAILED_FILE)), Ok(Some(l)) if lists(&l, version, sha256))
    {
        "put_back"
    } else {
        return None;
    };
    Some((version.to_string(), stage, by == "policy"))
}

/// A node's updates from its hub: the checks a `NodeUpdate` passes before anything is fetched, the fetch on a thread of its own, its
/// progress as `NodeUpdateProgress` events, one at a time.
pub struct Updates {
    node_id: String,
    grants: Arc<crate::grants::Grants>,
    data_dir: PathBuf,
    key_file: Mutex<PathBuf>,
    preview: bool,
    supervisor: bool,
    current: String,
    target: Option<String>,
    source: Mutex<Option<Arc<dyn ReleaseSource + Send + Sync>>>,
    apply: Mutex<Option<Arc<dyn Apply>>>,
    events: Option<Arc<crate::daemon::EventSink>>,
    busy: Arc<AtomicBool>,
    /// t-645 step 4: the policy file `update.auto` is read from at each round of its schedule.
    policy_file: Mutex<Option<PathBuf>>,
    /// The releases the policy already asked for in this process: never asked again by it (a refusal is said once per release; a
    /// put-back is in `update-failed`). One that failed only because the hub could not be reached is taken out again.
    tried: Arc<Mutex<std::collections::HashSet<String>>>,
    /// ADR-0142 Amendment B: the folder the first-party agent list a hub hands on is kept in (`<AGORA_HOME>`); `None`: not taken.
    agent_home: Mutex<Option<PathBuf>>,
    /// The last list a hub handed on that was refused (its release and why), so a refusal is logged once, not every round.
    agent_list_refused: Mutex<Option<(String, String)>>,
    /// ADR-0142 Amendment C: the same for the second list.
    agent_list_2_refused: Mutex<Option<(String, String)>>,
    /// The same for the last detection-rule list a hub handed on that was refused (ADR-0117 Amendment A step S4).
    rules_list_refused: Mutex<Option<(String, String)>>,
    /// ADR-0019 Amendment D: when this process started (ms since the epoch), for `node.restart_too_soon`.
    started_ms: u64,
}

/// ADR-0142 Amendment B: how often a node asks its hub for the newest first-party agent list (and how long it waits when the hub keeps
/// no releases): a list lasts 180 days, so once a day is ample.
pub const AGENT_LIST_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
/// How long after its start a node first asks (before its own offset, [`agent_list_offset`]).
pub const AGENT_LIST_FIRST: Duration = Duration::from_secs(2 * 60);
/// The most a node's own offset adds to each wait, so the nodes of a hub do not all ask at once.
pub const AGENT_LIST_SPREAD: Duration = Duration::from_secs(10 * 60);

/// This node's offset for the agent list's rounds: from its id (FNV-1a), the same at every start, below [`AGENT_LIST_SPREAD`].
pub fn agent_list_offset(node_id: &str) -> Duration {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in node_id.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    Duration::from_secs(h % AGENT_LIST_SPREAD.as_secs())
}

/// Releases the slot after a failed update and holds it through a successful restart handover.
struct Free(Option<Arc<AtomicBool>>);

impl Free {
    fn keep(&mut self) {
        self.0 = None;
    }
}

impl Drop for Free {
    fn drop(&mut self) {
        if let Some(busy) = &self.0 {
            busy.store(false, Ordering::Release);
        }
    }
}

impl Updates {
    /// This node's updates: its id and grants (the signature check), its data folder, the channel its policy follows. The release key
    /// is `<data>/../release-key` until told otherwise ([`Self::set_key_file`]); the supervisor's support is what
    /// the program took at its start ([`take_supervisor_words`]).
    pub fn new(
        node_id: &str,
        grants: Arc<crate::grants::Grants>,
        data_dir: &Path,
        preview: bool,
        events: Option<Arc<crate::daemon::EventSink>>,
    ) -> Self {
        Self {
            node_id: node_id.to_string(),
            grants,
            data_dir: data_dir.to_path_buf(),
            key_file: Mutex::new(data_dir.parent().unwrap_or(data_dir).join("release-key")),
            preview,
            // The same rule as the capability and `NodeOnline` (the supervisor's word and the program it names).
            supervisor: supervised_for_updates(),
            current: env!("CARGO_PKG_VERSION").to_string(),
            target: agora_protocol::release::this_target().map(|(t, _)| t.to_string()),
            source: Mutex::new(None),
            apply: Mutex::new(None),
            events,
            busy: Arc::default(),
            policy_file: Mutex::new(None),
            tried: Arc::default(),
            agent_home: Mutex::new(None),
            agent_list_refused: Mutex::new(None),
            agent_list_2_refused: Mutex::new(None),
            rules_list_refused: Mutex::new(None),
            started_ms: crate::grants::now_ms(),
        }
    }

    /// Where the first-party agent list a hub hands on is kept (ADR-0142 Amendment B): `<AGORA_HOME>`.
    pub fn set_agent_home(&self, home: PathBuf) {
        *self.agent_home.lock().unwrap_or_else(|e| e.into_inner()) = Some(home);
    }

    /// ADR-0142 Amendment B: keeps the first-party agent list `listed` carries (on its newest entry that has one) when it opens under
    /// this node's pinned release key and is not older than the one kept (`agent_install::keep_first_party`). Only handed on by the
    /// hub: a list that does not open is refused here, said in the node's log once for each release and reason (not every round), and
    /// the kept list stays as it was. `None` when
    /// there is nothing to take (no list in the answer, or no folder to keep it in); otherwise the list's version or the refusal's
    /// detail word. Never touches an update.
    pub fn take_agent_list(
        &self,
        listed: &v1::ReleaseListResult,
        now_ms: u64,
    ) -> Option<Result<u64, String>> {
        self.take_agent_list_of(
            agora_adapters::agent_install::FirstParty::One,
            listed,
            now_ms,
        )
    }

    /// ADR-0142 Amendment C: [`Self::take_agent_list`] for the second list (`ReleaseEntry.agent_list_2`), kept on its own with its own
    /// record; the first is taken as before whatever this one does.
    pub fn take_agent_list_2(
        &self,
        listed: &v1::ReleaseListResult,
        now_ms: u64,
    ) -> Option<Result<u64, String>> {
        self.take_agent_list_of(
            agora_adapters::agent_install::FirstParty::Two,
            listed,
            now_ms,
        )
    }

    fn take_agent_list_of(
        &self,
        which: agora_adapters::agent_install::FirstParty,
        listed: &v1::ReleaseListResult,
        now_ms: u64,
    ) -> Option<Result<u64, String>> {
        use agora_adapters::agent_install::FirstParty;
        let home = self
            .agent_home
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()?;
        let pair = |e: &v1::ReleaseEntry| match which {
            FirstParty::One => (e.agent_list.clone(), e.agent_list_sig.clone()),
            FirstParty::Two => (e.agent_list_2.clone(), e.agent_list_2_sig.clone()),
        };
        let entry = listed.releases.iter().find(|e| !pair(e).0.is_empty())?;
        let (list_bytes, list_sig) = pair(entry);
        let key_file = self
            .key_file
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let taken = std::str::from_utf8(&list_bytes)
            .map_err(|_| "malformed".to_string())
            .and_then(|payload| {
                let key = release::pinned_key(&key_file).map_err(|_| "release_key".to_string())?;
                match which {
                    FirstParty::One => agora_adapters::agent_install::keep_first_party(
                        &home, payload, &list_sig, &key, now_ms,
                    ),
                    FirstParty::Two => agora_adapters::agent_install::keep_first_party_2(
                        &home, payload, &list_sig, &key, now_ms,
                    ),
                }
                .map(|l| l.version)
                .map_err(|e| e.detail)
            });
        let refused = taken
            .as_ref()
            .err()
            .map(|why| (entry.version.clone(), why.clone()));
        let mut last = match which {
            FirstParty::One => &self.agent_list_refused,
            FirstParty::Two => &self.agent_list_2_refused,
        }
        .lock()
        .unwrap_or_else(|e| e.into_inner());
        if let Some((version, why)) = &refused {
            if last.as_ref() != refused.as_ref() {
                let what = match which {
                    FirstParty::One => "agent list",
                    FirstParty::Two => "second agent list",
                };
                crate::log_line!(
                    "updates: the {what} of release {version} from the hub was not kept: {why}"
                );
            }
        }
        *last = refused;
        Some(taken)
    }

    /// ADR-0117 Amendment A step S4: keeps the signed detection-rule list `listed` carries (on its newest entry that has one) only
    /// under this node's own `manifests.updates`, read again from the policy file each time: with it off (the default, also for a
    /// policy file the node cannot read) nothing is read or written. With it on, the list is kept only when it opens under the pinned
    /// release key against this machine's own rule-list record (`manifests::rule_updates::keep`); a list that does not is refused,
    /// said in the node's log once for each release and reason, and the kept list stays as it was. The manifests lay a kept list over
    /// the built-in kinds when they load next. `None` when there is nothing to take (the policy off, no list in the answer, or no
    /// folder to keep it in); otherwise the list's version or the refusal's detail word. Never touches an update.
    pub fn take_rules_list(
        &self,
        listed: &v1::ReleaseListResult,
        now_ms: u64,
    ) -> Option<Result<u64, String>> {
        let home = self
            .agent_home
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()?;
        let entry = listed
            .releases
            .iter()
            .find(|e| !e.detection_rules.is_empty())?;
        let policy_file = self
            .policy_file
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()?;
        if !crate::daemon::read_policy(&policy_file).manifest_updates {
            return None;
        }
        let taken = std::str::from_utf8(&entry.detection_rules)
            .map_err(|_| "malformed".to_string())
            .and_then(|payload| {
                crate::manifests::rule_updates::keep(
                    true,
                    &home,
                    payload,
                    &entry.detection_rules_sig,
                    now_ms,
                )
                .map_err(|e| e.detail)
            })
            .and_then(|kept| kept.map(|l| l.version).ok_or_else(|| "off".to_string()));
        let refused = taken
            .as_ref()
            .err()
            .map(|why| (entry.version.clone(), why.clone()));
        let mut last = self
            .rules_list_refused
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some((version, why)) = &refused {
            if last.as_ref() != refused.as_ref() {
                crate::log_line!(
                    "updates: the detection-rule list of release {version} from the hub was not kept: {why}"
                );
            }
        }
        *last = refused;
        Some(taken)
    }

    /// One round of the first-party agent list's refresh at `now_ms` (ADR-0142 Amendment B): asks the hub for this node's channel and
    /// takes the list it carries ([`Self::take_agent_list`]), and the detection-rule list under `manifests.updates` (ADR-0117
    /// Amendment A step S4, [`Self::take_rules_list`]). Returns how long until the next round: [`AUTO_RETRY`] while the hub cannot be
    /// reached, [`AGENT_LIST_EVERY`] otherwise (also when the hub keeps no releases).
    pub fn agent_list_round(&self, now_ms: u64) -> Duration {
        let Some(source) = self
            .source
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        else {
            return AUTO_RETRY;
        };
        let channel = if self.preview { "preview" } else { "stable" };
        match source.list(channel) {
            Ok(listed) => {
                let _ = self.take_agent_list(&listed, now_ms);
                let _ = self.take_agent_list_2(&listed, now_ms);
                let _ = self.take_rules_list(&listed, now_ms);
                AGENT_LIST_EVERY
            }
            Err(e) if e.code == ErrorCode::ProtocolCapabilityMissing => AGENT_LIST_EVERY,
            Err(_) => AUTO_RETRY,
        }
    }

    /// Runs [`Self::agent_list_round`] on a thread of its own, [`AGENT_LIST_FIRST`] after the start and then as each round says, each
    /// wait lengthened by this node's own offset ([`agent_list_offset`]).
    pub fn spawn_agent_list(self: &Arc<Self>) {
        let u = Arc::clone(self);
        let _ = std::thread::Builder::new()
            .name("agora-agent-list".into())
            .spawn(move || {
                let offset = agent_list_offset(&u.node_id);
                std::thread::sleep(AGENT_LIST_FIRST + offset);
                loop {
                    let now = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
                    crate::steady_clock::pause(u.agent_list_round(now) + offset);
                }
            });
    }

    /// The hub link the releases come from, set when it is up.
    pub fn set_link(&self, link: Arc<crate::uplink_client::MeshOut>) {
        self.set_source(Arc::new(link));
    }

    /// Where the releases come from (the hub link; a fake hub in tests).
    pub fn set_source(&self, source: Arc<dyn ReleaseSource + Send + Sync>) {
        *self.source.lock().unwrap_or_else(|e| e.into_inner()) = Some(source);
    }

    /// The release key this node pins (`<AGORA_HOME>/release-key`, else the one the program carries).
    pub fn set_key_file(&self, path: PathBuf) {
        *self.key_file.lock().unwrap_or_else(|e| e.into_inner()) = path;
    }

    /// The step that puts a checked release in place (the supervisor's part).
    pub fn set_apply(&self, apply: Arc<dyn Apply>) {
        *self.apply.lock().unwrap_or_else(|e| e.into_inner()) = Some(apply);
    }

    /// The policy file `update.auto` is read from (t-645 step 4).
    pub fn set_policy_file(&self, path: PathBuf) {
        *self.policy_file.lock().unwrap_or_else(|e| e.into_inner()) = Some(path);
    }

    /// ADR-0019 Amendment A decision 4 (t-645 step 4): one round of `update.auto`'s schedule at `now_ms`, and what comes next. It reads
    /// the policy again (set off, or inactive for a reason [`auto_words`] names: nothing, another look in [`AUTO_IDLE`]), asks the hub
    /// for its releases of this node's channel (unreachable: again in [`AUTO_RETRY`]) and chooses one ([`choose_by_policy`]). A chosen
    /// release is first waited for by `jitter` ([`AutoNext::Jitter`]; the next round, with `jittered`, reads and chooses again) so a
    /// fleet does not restart at once; then it is asked for once ([`Updates::start_by_policy`]). Then again in [`AUTO_EVERY`].
    pub fn auto_round(&self, now_ms: u64, jittered: bool, jitter: Duration) -> AutoNext {
        let Some(file) = self
            .policy_file
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        else {
            return AutoNext::In(AUTO_IDLE);
        };
        let policy = crate::daemon::read_policy(&file);
        let unreadable = policy.problems.iter().any(|p| p == "unreadable");
        let (auto, off) = auto_words(
            policy.update_auto,
            self.preview,
            unreadable,
            self.supervisor,
        );
        if auto == "off" || !off.is_empty() {
            return AutoNext::In(AUTO_IDLE);
        }
        let (Some(target), Some(source)) = (
            self.target.clone(),
            self.source
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone(),
        ) else {
            return AutoNext::In(AUTO_RETRY);
        };
        let channel = if self.preview { "preview" } else { "stable" };
        let Ok(listed) = source.list(channel) else {
            return AutoNext::In(AUTO_RETRY);
        };
        // ADR-0142 Amendment B: the agent list the answer carries, taken whatever the policy then chooses; and ADR-0117 Amendment A
        // step S4: the detection-rule list, taken only under `manifests.updates`.
        let _ = self.take_agent_list(&listed, now_ms);
        let _ = self.take_agent_list_2(&listed, now_ms);
        let _ = self.take_rules_list(&listed, now_ms);
        let key_file = self
            .key_file
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let Ok(key) = release::pinned_key(&key_file) else {
            return AutoNext::In(AUTO_EVERY);
        };
        let w = match choose_by_policy(
            &listed,
            &key,
            &self.current,
            channel,
            &target,
            now_ms,
            &self.data_dir,
        ) {
            Choice::Nothing => return AutoNext::In(AUTO_EVERY),
            Choice::Wait { until_ms } => {
                let left = Duration::from_millis(until_ms.saturating_sub(now_ms))
                    + Duration::from_secs(60);
                return AutoNext::In(left.min(AUTO_EVERY));
            }
            Choice::Apply(w) => w,
        };
        if self
            .tried
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(&w.version)
        {
            return AutoNext::In(AUTO_EVERY);
        }
        if !jittered {
            return AutoNext::Jitter(jitter);
        }
        self.tried
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(w.version.clone());
        match self.start_by_policy(&w) {
            Ok(()) => AutoNext::In(AUTO_EVERY),
            // A person's update runs: looked at again soon.
            Err(e) if e.code == ErrorCode::UpdateBusy => {
                self.tried
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&w.version);
                AutoNext::In(AUTO_RETRY)
            }
            // Refused before anything was fetched (no supervisor that restarts into it, a release that failed here): said once.
            Err(e) => {
                progress(
                    self.events.as_deref(),
                    &self.node_id,
                    &w.version,
                    "refused",
                    e.code.as_str(),
                    true,
                );
                AutoNext::In(AUTO_EVERY)
            }
        }
    }

    /// Runs `update.auto`'s schedule on a thread of its own, from a minute after the start: [`Updates::auto_round`] again and again,
    /// with a random wait of up to [`AUTO_JITTER_MAX`] before a release is asked for. Started only when the policy sets `update.auto`
    /// at the node's start; switched off in the file, it does nothing from its next round on.
    pub fn spawn_auto(self: &Arc<Self>) {
        let u = Arc::clone(self);
        let _ = std::thread::Builder::new()
            .name("agora-update-auto".into())
            .spawn(move || {
                std::thread::sleep(Duration::from_secs(60));
                let mut jittered = false;
                loop {
                    match u.auto_round(crate::grants::now_ms(), jittered, random_jitter()) {
                        AutoNext::Jitter(d) => {
                            jittered = true;
                            std::thread::sleep(d);
                        }
                        AutoNext::In(d) => {
                            jittered = false;
                            crate::steady_clock::pause(d);
                        }
                    }
                }
            });
    }

    #[cfg(test)]
    fn with_versions(mut self, current: &str, target: &str, supervisor: bool) -> Self {
        self.current = current.into();
        self.target = Some(target.to_string());
        self.supervisor = supervisor;
        self
    }

    #[cfg(test)]
    fn started_at(mut self, ms: u64) -> Self {
        self.started_ms = ms;
        self
    }

    /// Says how the update the previous node handed over went (`done` or `put_back`, [`previous_outcome`]), once this node is up on
    /// the machine; the event waits in the buffer until the hub is reached. What that update fetched goes with it
    /// ([`clear_staging`]).
    pub fn report_previous(&self) {
        clear_staging(&self.data_dir);
        if let Some((version, stage, by_policy)) = previous_outcome(&self.data_dir, &self.current) {
            progress(
                self.events.as_deref(),
                &self.node_id,
                &version,
                stage,
                "",
                by_policy,
            );
            // For `agora status`: the last update the policy asked for, and how it went.
            if by_policy {
                let _ = agora_platform::write_private(
                    &self.data_dir.join(AUTO_LAST_FILE),
                    format!("{version} {stage} {}\n", crate::grants::now_ms()).as_bytes(),
                );
            }
        }
    }

    /// `NodeUpdate`, from the hub or the local socket alike: a person's signed decision ([`crate::grants::Grants::node_update_action`],
    /// the nonce spent), a supervisor that can restart into it, a version newer than this node's, of this node's channel and target,
    /// that never failed here; one at a time. Then fetched and checked on a thread of its own ([`fetch_release`]) and applied; how it
    /// goes is said in `NodeUpdateProgress` events. `Ok` once it started.
    pub fn start(&self, u: &v1::NodeUpdate, now: u64) -> Result<(), Error> {
        self.grants.node_update_action(u, now)?;
        self.begin(&Wanted::from(u), false).map(drop)
    }

    /// ADR-0019 Amendment D (t-6297): `NodeRestart`, from the hub or the local socket alike: a person's signed decision
    /// ([`crate::grants::Grants::node_restart_action`], the nonce spent); this machine's policy allows it (`node.restart`, read now:
    /// `node.policy_denied`, `rule` `restart_off`); a supervisor that restarts this node (`update.supervisor_too_old`); at least
    /// [`RESTART_AFTER_START_MS`] since this process started (`node.restart_too_soon`, `retry_after_s`); no update or restart under way
    /// (`update.busy`, the same slot as an update's). Then the restart marker and the clean stop ([`Apply::restart`]); `Ok` once the
    /// stop was asked. No progress event: the window sees the link drop and the machine come back with a new run.
    pub fn restart(&self, r: &v1::NodeRestart, now: u64) -> Result<(), Error> {
        self.grants.node_restart_action(r, now)?;
        if crate::daemon::read_policy(&self.data_dir.join(crate::daemon::POLICY_FILE)).restart_off {
            return Err(Error::new(ErrorCode::NodePolicyDenied)
                .with("rule", "restart_off")
                .with("node_id", self.node_id.as_str()));
        }
        let apply = self.apply.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let (Some(apply), true) = (apply, self.supervisor) else {
            return Err(Error::new(ErrorCode::UpdateSupervisorTooOld));
        };
        let ready_at = self.started_ms.saturating_add(RESTART_AFTER_START_MS);
        if now < ready_at {
            return Err(Error::new(ErrorCode::NodeRestartTooSoon).with(
                "retry_after_s",
                i64::try_from((ready_at - now).div_ceil(1000)).unwrap_or(i64::MAX),
            ));
        }
        if self.busy.swap(true, Ordering::AcqRel) {
            return Err(Error::new(ErrorCode::UpdateBusy));
        }
        // The slot stays taken once the stop was asked: the process is about to end, and nothing else may start meanwhile.
        apply
            .restart()
            .inspect_err(|_| self.busy.store(false, Ordering::Release))
    }

    /// ADR-0019 Amendment A decision 4 (t-645 step 4): the release this node's own `update.auto` chose ([`choose_by_policy`], the
    /// manifest verified under its own pin), with the same checks and the same fetch, check and apply as a person's decision; only
    /// the authorization differs. Reached only from this node's own schedule ([`Updates::auto_round`]), never from a command.
    fn start_by_policy(&self, w: &Wanted) -> Result<(), Error> {
        self.begin(w, true).map(drop)
    }

    /// What follows the authorization, for a person's decision and the policy alike.
    fn begin(&self, u: &Wanted, by_policy: bool) -> Result<std::thread::JoinHandle<()>, Error> {
        let apply = self.apply.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let (Some(apply), true) = (apply, self.supervisor) else {
            return Err(Error::new(ErrorCode::UpdateSupervisorTooOld));
        };
        if !agora_protocol::release::newer(&u.version, &self.current) {
            return Err(Error::new(ErrorCode::UpdateNotNewer)
                .with("version", u.version.as_str())
                .with("current", self.current.as_str()));
        }
        let channel = if self.preview { "preview" } else { "stable" };
        if u.channel != channel {
            return Err(Error::new(ErrorCode::UpdateChannel).with("channel", u.channel.as_str()));
        }
        if self.target.as_deref() != Some(u.target.as_str()) {
            return Err(Error::new(ErrorCode::UpdateManifest).with("field", "target"));
        }
        if failed_before(&self.data_dir, &u.version, &u.binary_sha256) {
            return Err(
                Error::new(ErrorCode::UpdateFailedBefore).with("version", u.version.as_str())
            );
        }
        let source = self
            .source
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .ok_or_else(|| Error::new(ErrorCode::NodeOffline))?;
        if self.busy.swap(true, Ordering::AcqRel) {
            return Err(Error::new(ErrorCode::UpdateBusy));
        }
        let free = Free(Some(Arc::clone(&self.busy)));
        let wanted = u.clone();
        let key_file = self
            .key_file
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let (data_dir, events, node_id, tried) = (
            self.data_dir.clone(),
            self.events.clone(),
            self.node_id.clone(),
            Arc::clone(&self.tried),
        );
        let spawned = std::thread::Builder::new()
            .name("agora-node-update".into())
            .spawn(move || {
                let mut free = free;
                let say = |stage: &str, code: &str| {
                    progress(
                        events.as_deref(),
                        &node_id,
                        &wanted.version,
                        stage,
                        code,
                        by_policy,
                    )
                };
                say("downloading", "");
                match fetch_and_apply(
                    source.as_ref(),
                    apply.as_ref(),
                    &key_file,
                    &wanted,
                    &data_dir,
                    &say,
                    by_policy,
                ) {
                    Ok(()) => free.keep(),
                    Err(e) => {
                        // The hub could not be reached or let the download end early: the policy may ask for it again later.
                        if matches!(
                            e.code,
                            ErrorCode::NodeOffline
                                | ErrorCode::NodeTimeout
                                | ErrorCode::UpdateNotAvailable
                        ) {
                            tried
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .remove(&wanted.version);
                        }
                        say("refused", e.code.as_str())
                    }
                }
            });
        spawned.map_err(|_| Error::new(ErrorCode::Internal).with("incident_id", "update.thread"))
    }
}

/// How long `update.auto`'s schedule waits between two looks at the hub's releases (t-645 step 4).
pub const AUTO_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
/// ...when the hub could not be reached, or a person's update was running.
pub const AUTO_RETRY: Duration = Duration::from_secs(5 * 60);
/// ...when `update.auto` is off or does nothing (it reads the policy file again then).
pub const AUTO_IDLE: Duration = Duration::from_secs(30 * 60);
/// The most it waits, at random, before asking for a release it chose, so a fleet does not restart at once.
pub const AUTO_JITTER_MAX: Duration = Duration::from_secs(30 * 60);
/// How old a release must be, by its signed manifest's `published_ms`, before the policy applies it (a person can at once).
pub const SOAK_MS: u64 = 60 * 60 * 1000;

/// `<data>/update-auto`: `update.auto` and why it does nothing ([`auto_words`]), as this node found them at its start, for
/// `agora status` (another process, which cannot see the node's supervisor).
pub const AUTO_STATE_FILE: &str = "update-auto";
/// `<data>/update-auto-last`: the last release the policy asked for and how it went (`version done|put_back at_ms`).
pub const AUTO_LAST_FILE: &str = "update-auto-last";

/// Writes what [`auto_words`] said at this node's start (`-` for no reason).
pub fn write_auto_state(data_dir: &Path, auto: &str, off: &str) -> std::io::Result<()> {
    let off = if off.is_empty() { "-" } else { off };
    agora_platform::write_private(
        &data_dir.join(AUTO_STATE_FILE),
        format!("{auto} {off}\n").as_bytes(),
    )
}

/// The words [`write_auto_state`] wrote, when they are known ones.
pub fn read_auto_state(data_dir: &Path) -> Option<(String, String)> {
    let bytes =
        agora_platform::read_small_regular_file_no_follow(&data_dir.join(AUTO_STATE_FILE), 256)
            .ok()?;
    let text = std::str::from_utf8(&bytes).ok()?;
    let mut words = text.split_whitespace();
    let (auto, off) = (words.next()?, words.next()?);
    let known = words.next().is_none()
        && matches!(auto, "off" | "stable" | "preview")
        && matches!(off, "-" | "channel" | "supervisor" | "unreadable");
    known.then(|| {
        (
            auto.to_string(),
            if off == "-" {
                String::new()
            } else {
                off.to_string()
            },
        )
    })
}

/// The last release the policy asked for, how it went and when ([`AUTO_LAST_FILE`]), when it is whole.
pub fn read_auto_last(data_dir: &Path) -> Option<(String, String, u64)> {
    let bytes =
        agora_platform::read_small_regular_file_no_follow(&data_dir.join(AUTO_LAST_FILE), 256)
            .ok()?;
    let text = std::str::from_utf8(&bytes).ok()?;
    let mut words = text.split_whitespace();
    let (version, stage, at) = (words.next()?, words.next()?, words.next()?.parse().ok()?);
    let whole = words.next().is_none()
        && agora_protocol::release::version_shape(version)
        && matches!(stage, "done" | "put_back");
    whole.then(|| (version.to_string(), stage.to_string(), at))
}

/// What `update.auto`'s schedule does next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoNext {
    /// Another round after this long.
    In(Duration),
    /// A release was chosen: wait this long, then a round that reads, chooses and asks for it.
    Jitter(Duration),
}

/// What the policy chose from the hub's list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    /// Ask for this release.
    Apply(Wanted),
    /// The newest one that fits is not old enough yet: look again at `until_ms` (an older one is not taken meanwhile, which would
    /// restart the machine twice).
    Wait {
        until_ms: u64,
    },
    Nothing,
}

/// ADR-0019 Amendment A decisions 4 and 9 (t-645 step 4): the release `update.auto` takes from the hub's list. Only what verifies under
/// this node's own pin counts, and only the signed manifest's word (its version, channel, publication time and this target's entry),
/// never the hub's: the newest of `channel` newer than `current` and not newer than the hub's own version, with a binary for `target`
/// within the size a node takes, that never failed here (one that did is passed over for the next), once [`SOAK_MS`] old.
pub fn choose_by_policy(
    listed: &v1::ReleaseListResult,
    key: &agora_protocol::sshsig::PublicKey,
    current: &str,
    channel: &str,
    target: &str,
    now_ms: u64,
    data_dir: &Path,
) -> Choice {
    use agora_protocol::release::{newer, order, version_shape};
    if !version_shape(&listed.hub_version) {
        return Choice::Nothing;
    }
    let mut fits: Vec<(release::Manifest, &v1::ReleaseEntry)> = listed
        .releases
        .iter()
        .filter(|e| e.manifest.len() <= release::MAX_MANIFEST_BYTES)
        .filter_map(|e| {
            release::verify_manifest(&e.manifest, &e.manifest_sig, key)
                .ok()
                .map(|m| (m, e))
        })
        .filter(|(m, _)| {
            m.channel == channel
                && newer(&m.version, current)
                && !newer(&m.version, &listed.hub_version)
        })
        .collect();
    fits.sort_by(|(a, _), (b, _)| order(&b.version, &a.version));
    for (m, e) in &fits {
        let Ok(t) = release::entry(m, &m.version, channel, target) else {
            continue;
        };
        if t.size > release::MAX_PROGRAM_BYTES || failed_before(data_dir, &m.version, &t.sha256) {
            continue;
        }
        let until_ms = m.published_ms.saturating_add(SOAK_MS);
        if until_ms > now_ms {
            return Choice::Wait { until_ms };
        }
        return Choice::Apply(Wanted {
            version: m.version.clone(),
            channel: channel.to_string(),
            target: target.to_string(),
            manifest_sha256: sha256_hex(&e.manifest),
            binary_sha256: t.sha256.clone(),
        });
    }
    Choice::Nothing
}

/// Lowers [`AUTO_JITTER_MAX`] for a rehearsal (`scripts/e2e-node-update.mjs`): seconds, never more than the default.
pub const AUTO_JITTER_ENV: &str = "AGORA_UPDATE_AUTO_JITTER_MAX_SECS";

/// The most `update.auto` waits at random before asking for a release: [`AUTO_JITTER_MAX`], or less when [`AUTO_JITTER_ENV`] says so.
pub fn jitter_max(env: Option<&str>) -> Duration {
    let most = AUTO_JITTER_MAX.as_secs();
    Duration::from_secs(
        env.and_then(|v| v.trim().parse::<u64>().ok())
            .map_or(most, |s| s.min(most)),
    )
}

/// A random wait of up to [`jitter_max`] (at least none).
fn random_jitter() -> Duration {
    let most = jitter_max(std::env::var(AUTO_JITTER_ENV).ok().as_deref()).as_secs();
    if most == 0 {
        return Duration::ZERO;
    }
    let mut b = [0u8; 4];
    let _ = ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut b);
    Duration::from_secs(u64::from(u32::from_le_bytes(b)) % (most + 1))
}

/// Says how an update goes (`NodeUpdateProgress`, Event 114).
fn progress(
    events: Option<&crate::daemon::EventSink>,
    node_id: &str,
    version: &str,
    stage: &str,
    code: &str,
    by_policy: bool,
) {
    if let Some(ev) = events {
        ev.record_bodies(vec![v1::event::Body::NodeUpdateProgress(
            v1::NodeUpdateProgress {
                node_id: node_id.to_string(),
                version: version.to_string(),
                stage: stage.to_string(),
                code: code.to_string(),
                at_ms: crate::grants::now_ms(),
                by_policy,
            },
        )]);
    }
}

/// Removes the release file an earlier update fetched (`<data>/update-staging`, some 40 MB): the update's end hands over to the next
/// node and cannot remove it itself. Only at a node's start, before it takes an update ([`Updates::set_apply`] comes after). Nothing
/// else reads the folder then: a second node does not get this data folder (`data.lock`); an update runs on a thread of the node that
/// fetched it, so it ended with that node, also in a crash; the supervisor reads the two files beside the program; `agora update` and
/// the protected copy's root step have folders of their own. Three files take part in an update, and only the first goes here:
/// - the fetched file in this folder, copied beside the program as `<program>.new` and checked again there;
/// - `<program>.new`, renamed over the program;
/// - `<program>.previous`, the copy of the program before, which the way back needs: it is beside the program, never in this folder.
fn clear_staging(data_dir: &Path) {
    if let Err(e) = std::fs::remove_dir_all(data_dir.join(STAGING_DIR)) {
        if e.kind() != std::io::ErrorKind::NotFound {
            crate::log_line!("update: the fetched file of an earlier update stays: {e}");
        }
    }
}

/// A fresh private folder for one update, under `<data>/update-staging` (whatever an earlier update left there is removed first:
/// one update runs at a time).
fn fresh_staging(data_dir: &Path) -> Result<PathBuf, Error> {
    let fail = || Error::new(ErrorCode::Internal).with("incident_id", "update.staging");
    let base = data_dir.join(STAGING_DIR);
    let _ = std::fs::remove_dir_all(&base);
    agora_platform::ensure_private_dir(&base).map_err(|_| fail())?;
    let mut rand = [0u8; 16];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut rand)
        .map_err(|_| fail())?;
    let dir = base.join(rand.iter().map(|b| format!("{b:02x}")).collect::<String>());
    agora_platform::ensure_private_dir(&dir).map_err(|_| fail())?;
    Ok(dir)
}

fn fetch_and_apply(
    source: &(dyn ReleaseSource + Send + Sync),
    apply: &dyn Apply,
    key_file: &Path,
    wanted: &Wanted,
    data_dir: &Path,
    say: &dyn Fn(&str, &str),
    by_policy: bool,
) -> Result<(), Error> {
    let key = release::pinned_key(key_file)?;
    let staging = fresh_staging(data_dir)?;
    let result = fetch_release(source, &key, wanted, &staging).and_then(|(file, target)| {
        say("restarting", "");
        // Read by the node that starts next, to say whether this release started or was put back.
        record_pending(data_dir, &wanted.version, &target.sha256, by_policy)
            .map_err(|_| Error::new(ErrorCode::Internal).with("incident_id", "update.pending"))?;
        apply.apply(&file, &target, &wanted.version)
    });
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&staging);
        let _ = std::fs::remove_file(data_dir.join(PENDING_FILE));
    }
    result
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::release::tests::{manifest, sha_hex, Key};
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    const VERSION: &str = "0.3.50";
    const TARGET: &str = "x86_64-unknown-linux-gnu";
    const CHUNK: usize = 16 * 1024;

    /// What the fake hub saw of the node.
    #[derive(Default)]
    struct Seen {
        fetched: bool,
        credits: Vec<u32>,
        /// The most data the hub was ever allowed to send beyond what it sent.
        most_outstanding: u64,
    }

    /// A hub as the node meets it: one release, its manifest signed by `signer`, the binary streamed as the node's credit allows
    /// (`flip` changes one byte of it on the way; `greedy` sends without waiting for credit, past the entry too).
    struct Hub {
        manifest: Vec<u8>,
        sig: String,
        program: Vec<u8>,
        flip: Option<usize>,
        greedy: bool,
        seen: Arc<Mutex<Seen>>,
    }

    impl Hub {
        fn new(signer: &Key, program: &[u8]) -> Self {
            let text = manifest(VERSION, "stable", program);
            Self {
                sig: signer.sign(release::MANIFEST_NAMESPACE, text.as_bytes()),
                manifest: text.into_bytes(),
                program: program.to_vec(),
                flip: None,
                greedy: false,
                seen: Arc::default(),
            }
        }
    }

    struct Stream {
        data: VecDeque<u8>,
        credit: u64,
        greedy: bool,
        seen: Arc<Mutex<Seen>>,
        ended: bool,
    }

    impl ReleaseStream for Stream {
        fn recv(&mut self, _wait: Duration) -> Received {
            if self.data.is_empty() {
                if self.ended {
                    return Received::Ended;
                }
                self.ended = true;
                return Received::Frame(RELEASE_END, Vec::new());
            }
            if self.greedy {
                let n = self.data.len().min(CHUNK);
                return Received::Frame(RELEASE_DATA, self.data.drain(..n).collect());
            }
            if self.credit == 0 {
                return Received::TimedOut;
            }
            let n = self.data.len().min(CHUNK).min(self.credit as usize);
            self.credit -= n as u64;
            Received::Frame(RELEASE_DATA, self.data.drain(..n).collect())
        }
        fn send(&mut self, kind: u8, payload: Vec<u8>) -> bool {
            if kind == RELEASE_CREDIT {
                let c = v1::PreviewCredit::decode(payload.as_slice()).unwrap();
                self.credit += u64::from(c.bytes);
                let mut s = self.seen.lock().unwrap();
                s.credits.push(c.bytes);
                s.most_outstanding = s.most_outstanding.max(self.credit);
            }
            true
        }
    }

    impl ReleaseSource for Hub {
        fn list(&self, channel: &str) -> Result<v1::ReleaseListResult, Error> {
            assert_eq!(channel, "stable");
            Ok(v1::ReleaseListResult {
                releases: vec![v1::ReleaseEntry {
                    version: VERSION.into(),
                    channel: "stable".into(),
                    manifest: self.manifest.clone(),
                    manifest_sig: self.sig.clone(),
                    ..Default::default()
                }],
                hub_version: VERSION.into(),
                available: Vec::new(),
            })
        }
        fn fetch(
            &self,
            version: &str,
            target: &str,
        ) -> Result<(v1::ReleaseFetchResult, Box<dyn ReleaseStream>), Error> {
            assert_eq!((version, target), (VERSION, TARGET));
            self.seen.lock().unwrap().fetched = true;
            let mut data = self.program.clone();
            if let Some(i) = self.flip {
                data[i] ^= 1;
            }
            if self.greedy {
                data.extend([9u8; 10]);
            }
            let answer = v1::ReleaseFetchResult {
                stream: 7,
                size: self.program.len() as u64,
                sha256: sha_hex(&self.program),
            };
            Ok((
                answer,
                Box::new(Stream {
                    data: data.into(),
                    credit: 0,
                    greedy: self.greedy,
                    seen: Arc::clone(&self.seen),
                    ended: false,
                }),
            ))
        }
    }

    #[test]
    fn each_node_asks_for_the_agent_list_at_its_own_offset() {
        let a = agent_list_offset("node-a");
        assert_eq!(a, agent_list_offset("node-a"), "the same at every start");
        let all: std::collections::HashSet<Duration> = (0..50)
            .map(|i| agent_list_offset(&format!("node-{i}")))
            .collect();
        assert!(all.iter().all(|d| *d < AGENT_LIST_SPREAD));
        assert!(all.len() > 25, "spread: {}", all.len());
    }

    /// A hub that answers `ReleaseList` with `listed`, or the error `code`.
    struct Lists(Result<v1::ReleaseListResult, ErrorCode>);
    impl ReleaseSource for Lists {
        fn list(&self, _channel: &str) -> Result<v1::ReleaseListResult, Error> {
            self.0.clone().map_err(Error::new)
        }
        fn fetch(
            &self,
            _version: &str,
            _target: &str,
        ) -> Result<(v1::ReleaseFetchResult, Box<dyn ReleaseStream>), Error> {
            Err(Error::new(ErrorCode::UpdateNotAvailable))
        }
    }

    /// ADR-0142 Amendment C: the second list a hub hands on (`agent_list_2`) is kept in its own file, only when it opens as the second
    /// (its namespace and `"format": 2`); the first list's bytes or signature never pass for it, and the round takes both.
    #[test]
    fn the_second_list_a_hub_hands_on_is_kept_on_its_own() {
        use agora_adapters::agent_install::FirstParty;
        use agora_protocol::release::{AGENT_LIST_2_NAMESPACE, AGENT_LIST_NAMESPACE};
        let one =
            include_str!("../../agora-adapters/tests/fixtures/agent-list/fake-first-party-v1.json");
        let mut two: serde_json::Value = serde_json::from_str(one).unwrap();
        two["format"] = serde_json::json!(2);
        let two = two.to_string();
        let key = Key::new();
        let home = staging("agent-list-2");
        let data = home.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(home.join("release-key"), key.public_text()).unwrap();
        let u = Updates::new("node-a", grants(&device()), &data, false, None);
        u.set_key_file(home.join("release-key"));
        u.set_agent_home(home.clone());
        let answer = |payload: &str, sig: String| v1::ReleaseListResult {
            releases: vec![v1::ReleaseEntry {
                version: "0.3.71".into(),
                agent_list_2: payload.as_bytes().to_vec(),
                agent_list_2_sig: sig,
                ..Default::default()
            }],
            hub_version: "0.3.71".into(),
            available: Vec::new(),
        };
        assert_eq!(
            u.take_agent_list_2(&v1::ReleaseListResult::default(), 1),
            None
        );
        // The first list's payload, or the first's namespace: never the second list.
        assert!(matches!(
            u.take_agent_list_2(
                &answer(one, key.sign(AGENT_LIST_2_NAMESPACE, one.as_bytes())),
                1
            ),
            Some(Err(_))
        ));
        assert!(matches!(
            u.take_agent_list_2(
                &answer(&two, key.sign(AGENT_LIST_NAMESPACE, two.as_bytes())),
                1
            ),
            Some(Err(_))
        ));
        assert!(!FirstParty::Two.path(&home).exists());
        let good = answer(&two, key.sign(AGENT_LIST_2_NAMESPACE, two.as_bytes()));
        assert_eq!(u.take_agent_list(&good, 1), None, "no first list in it");
        assert_eq!(u.take_agent_list_2(&good, 1), Some(Ok(7)));
        assert!(FirstParty::Two.path(&home).is_file());
        assert!(!agora_adapters::agent_install::first_party_path(&home).exists());
        // The round takes it as it takes the first.
        std::fs::remove_file(FirstParty::Two.path(&home)).unwrap();
        u.set_source(Arc::new(Lists(Ok(good))));
        assert_eq!(u.agent_list_round(1), AGENT_LIST_EVERY);
        assert!(FirstParty::Two.path(&home).is_file());
        let _ = std::fs::remove_dir_all(&home);
    }

    /// ADR-0142 Amendment B: the first-party agent list a hub hands on is kept only when it opens under the node's pinned release key
    /// and its namespace; a refused one leaves the kept list as it was, and nothing here touches an update.
    #[test]
    fn the_agent_list_a_hub_hands_on_is_kept_only_when_it_opens() {
        use agora_protocol::release::AGENT_LIST_NAMESPACE;
        let payload =
            include_str!("../../agora-adapters/tests/fixtures/agent-list/fake-first-party-v1.json");
        let key = Key::new();
        let home = staging("agent-list");
        let data = home.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(home.join("release-key"), key.public_text()).unwrap();
        let u = Updates::new("node-a", grants(&device()), &data, false, None);
        u.set_key_file(home.join("release-key"));
        let answer = |sig: String| v1::ReleaseListResult {
            releases: vec![
                v1::ReleaseEntry {
                    version: "0.3.55".into(),
                    ..Default::default()
                },
                v1::ReleaseEntry {
                    version: "0.3.54".into(),
                    agent_list: payload.as_bytes().to_vec(),
                    agent_list_sig: sig,
                    ..Default::default()
                },
            ],
            hub_version: "0.3.55".into(),
            available: Vec::new(),
        };
        let good = answer(key.sign(AGENT_LIST_NAMESPACE, payload.as_bytes()));
        // No folder to keep it in: nothing taken.
        assert_eq!(u.take_agent_list(&good, 1), None);
        u.set_agent_home(home.clone());
        // No list in the answer: nothing taken.
        assert_eq!(
            u.take_agent_list(&v1::ReleaseListResult::default(), 1),
            None
        );
        assert_eq!(u.take_agent_list(&good, 1), Some(Ok(7)));
        let kept_path = agora_adapters::agent_install::first_party_path(&home);
        let kept = std::fs::read(&kept_path).unwrap();
        // Signed for another use, or by another key: refused, the kept list as it was.
        for sig in [
            key.sign(release::MANIFEST_NAMESPACE, payload.as_bytes()),
            Key::new().sign(AGENT_LIST_NAMESPACE, payload.as_bytes()),
        ] {
            assert_eq!(
                u.take_agent_list(&answer(sig), 1),
                Some(Err("signature".into()))
            );
            assert_eq!(std::fs::read(&kept_path).unwrap(), kept);
        }
        // The round: no hub yet, a hub that cannot be reached, one that keeps no releases, one that answers.
        assert_eq!(u.agent_list_round(1), AUTO_RETRY);
        u.set_source(Arc::new(Lists(Err(ErrorCode::NodeOffline))));
        assert_eq!(u.agent_list_round(1), AUTO_RETRY);
        u.set_source(Arc::new(Lists(Err(ErrorCode::ProtocolCapabilityMissing))));
        assert_eq!(u.agent_list_round(1), AGENT_LIST_EVERY);
        std::fs::remove_file(&kept_path).unwrap();
        u.set_source(Arc::new(Lists(Ok(good))));
        assert_eq!(u.agent_list_round(1), AGENT_LIST_EVERY);
        assert_eq!(std::fs::read(&kept_path).unwrap(), kept);
        let _ = std::fs::remove_dir_all(&home);
    }

    /// ADR-0117 Amendment A step S4: the detection-rule list a hub hands on is kept only under the node's own `manifests.updates`
    /// (read again each time; off, nothing is read or written, not even the record), and only when it opens under the node's pinned
    /// release key, its namespace and its own record; a refused one leaves the kept list as it was, and the same list again is kept.
    #[test]
    fn the_rule_list_a_hub_hands_on_is_kept_only_under_the_policy_and_when_it_opens() {
        use agora_protocol::release::{AGENT_LIST_NAMESPACE, RULES_LIST_NAMESPACE};
        const NOW: u64 = 1_800_000_000_000;
        const DAY: u64 = 24 * 60 * 60 * 1000;
        let list = |version: u64| {
            serde_json::json!({ "version": version, "expires_ms": NOW + 30 * DAY, "kinds": [] })
                .to_string()
        };
        let key = Key::new();
        let home = staging("rules-list");
        let data = home.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(home.join("release-key"), key.public_text()).unwrap();
        let u = Updates::new("node-a", grants(&device()), &data, false, None);
        u.set_key_file(home.join("release-key"));
        let answer = |payload: &str, sig: String| v1::ReleaseListResult {
            releases: vec![
                v1::ReleaseEntry {
                    version: "0.3.60".into(),
                    ..Default::default()
                },
                v1::ReleaseEntry {
                    version: "0.3.59".into(),
                    detection_rules: payload.as_bytes().to_vec(),
                    detection_rules_sig: sig,
                    ..Default::default()
                },
            ],
            hub_version: "0.3.60".into(),
            available: Vec::new(),
        };
        let newer = list(NOW - DAY);
        let good = answer(&newer, key.sign(RULES_LIST_NAMESPACE, newer.as_bytes()));
        let kept_path = agora_adapters::agent_install::rules_list_path(&home);
        let record = agora_adapters::agent_install::rules_list_state_path(&home);
        // No folder to keep it in, or no policy file: nothing taken.
        assert_eq!(u.take_rules_list(&good, NOW), None);
        u.set_agent_home(home.clone());
        assert_eq!(u.take_rules_list(&good, NOW), None);
        // The policy off (no file, then a file without the line, then a word that is not `on`): nothing read or written.
        let policy = data.join("policy");
        u.set_policy_file(policy.clone());
        for text in [
            None,
            Some("update.auto = off\n"),
            Some("manifests.updates = yes\n"),
        ] {
            if let Some(text) = text {
                std::fs::write(&policy, text).unwrap();
            }
            assert_eq!(u.take_rules_list(&good, NOW), None);
            assert!(std::fs::symlink_metadata(&kept_path).is_err());
            assert!(std::fs::symlink_metadata(&record).is_err());
        }
        std::fs::write(&policy, "manifests.updates = on\n").unwrap();
        // No list in the answer, or an empty pair: nothing taken.
        assert_eq!(
            u.take_rules_list(&v1::ReleaseListResult::default(), NOW),
            None
        );
        assert_eq!(u.take_rules_list(&answer("", String::new()), NOW), None);
        assert_eq!(u.take_rules_list(&good, NOW), Some(Ok(NOW - DAY)));
        let kept = std::fs::read(&kept_path).unwrap();
        // The same list again (the next day's round): kept, not a rollback.
        assert_eq!(u.take_rules_list(&good, NOW), Some(Ok(NOW - DAY)));
        // Signed under the agent list's namespace, or by another key: refused, the kept list as it was.
        for sig in [
            key.sign(AGENT_LIST_NAMESPACE, newer.as_bytes()),
            Key::new().sign(RULES_LIST_NAMESPACE, newer.as_bytes()),
        ] {
            assert_eq!(
                u.take_rules_list(&answer(&newer, sig), NOW),
                Some(Err("signature".into()))
            );
            assert_eq!(std::fs::read(&kept_path).unwrap(), kept);
        }
        // Older than the one kept (below this machine's record): refused, the kept list as it was.
        let older = list(NOW - 2 * DAY);
        assert_eq!(
            u.take_rules_list(
                &answer(&older, key.sign(RULES_LIST_NAMESPACE, older.as_bytes())),
                NOW
            ),
            Some(Err("rollback".into()))
        );
        assert_eq!(std::fs::read(&kept_path).unwrap(), kept);
        // The round takes it too.
        std::fs::remove_file(&kept_path).unwrap();
        u.set_source(Arc::new(Lists(Ok(good))));
        assert_eq!(u.agent_list_round(NOW), AGENT_LIST_EVERY);
        assert_eq!(std::fs::read(&kept_path).unwrap(), kept);
        let _ = std::fs::remove_dir_all(&home);
    }

    fn wanted(hub: &Hub) -> Wanted {
        Wanted {
            version: VERSION.into(),
            channel: "stable".into(),
            target: TARGET.into(),
            manifest_sha256: sha_hex(&hub.manifest),
            binary_sha256: sha_hex(&hub.program),
        }
    }

    fn staging(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("agora-updates-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn program() -> Vec<u8> {
        (0..700_000u32).map(|i| (i * 31 % 253) as u8).collect()
    }

    #[test]
    fn the_signed_release_is_fetched_under_the_nodes_credit_and_checked() {
        let key = Key::new();
        let hub = Hub::new(&key, &program());
        let dir = staging("good");
        let (file, t) = fetch_release(&hub, &key.public(), &wanted(&hub), &dir).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), program());
        assert_eq!((t.target.as_str(), t.size), (TARGET, 700_000));
        let seen = hub.seen.lock().unwrap();
        assert!(
            seen.credits.len() > 2,
            "credit is granted as the file is written: {:?}",
            seen.credits
        );
        assert!(
            seen.most_outstanding <= u64::from(WINDOW),
            "never more than the window at once"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// agora-ac's required test: the hub hands over a manifest signed by another key: refused before anything is fetched.
    #[test]
    fn a_manifest_signed_by_another_key_is_refused_before_any_fetch() {
        let pinned = Key::new();
        let hub = Hub::new(&Key::new(), &program());
        let dir = staging("other-key");
        let e = fetch_release(&hub, &pinned.public(), &wanted(&hub), &dir).unwrap_err();
        assert_eq!(e.code, ErrorCode::UpdateSignature);
        assert!(!hub.seen.lock().unwrap().fetched);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// agora-ac's required test: the streamed bytes differ from the entry by one byte: refused, and nothing is left.
    #[test]
    fn a_binary_one_byte_off_is_refused_and_removed() {
        let key = Key::new();
        let mut hub = Hub::new(&key, &program());
        hub.flip = Some(123_456);
        let dir = staging("one-byte");
        let e = fetch_release(&hub, &key.public(), &wanted(&hub), &dir).unwrap_err();
        assert_eq!(e.code, ErrorCode::UpdateSignature);
        assert!(
            matches!(e.params.get("what"), Some(agora_protocol::ParamValue::Str(w)) if w == "binary")
        );
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_the_person_did_not_sign_is_refused() {
        let key = Key::new();
        let hub = Hub::new(&key, &program());
        let dir = staging("unsigned");
        // A manifest other than the one signed (its hash), a binary other than the one signed: nothing is fetched.
        for f in 0..2 {
            let mut w = wanted(&hub);
            match f {
                0 => w.manifest_sha256 = "0".repeat(64),
                _ => w.binary_sha256 = "0".repeat(64),
            }
            let e = fetch_release(&hub, &key.public(), &w, &dir).unwrap_err();
            assert_eq!(e.code, ErrorCode::UpdateSignature, "case {f}");
        }
        assert!(!hub.seen.lock().unwrap().fetched);
        // A version the hub does not keep; a target the manifest does not name.
        let mut w = wanted(&hub);
        w.version = "0.3.51".into();
        assert_eq!(
            fetch_release(&hub, &key.public(), &w, &dir)
                .unwrap_err()
                .code,
            ErrorCode::UpdateNotAvailable
        );
        let mut w = wanted(&hub);
        w.target = "riscv64gc-unknown-linux-gnu".into();
        assert_eq!(
            fetch_release(&hub, &key.public(), &w, &dir)
                .unwrap_err()
                .code,
            ErrorCode::UpdateManifest
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// t-633 O1: a hub that keeps sending within the credit but never finishes (here one byte a millisecond) holds the node's one
    /// update slot no longer than the node's own deadline: the stream is ended as expired and the update refused (`node.timeout`).
    #[test]
    fn a_hub_that_trickles_forever_is_cut_off_at_the_nodes_deadline() {
        struct Trickle {
            sent: usize,
            limit: usize,
            ends: Vec<i32>,
        }
        impl ReleaseStream for Trickle {
            fn recv(&mut self, _wait: Duration) -> Received {
                if self.sent >= self.limit {
                    return Received::Ended;
                }
                std::thread::sleep(Duration::from_millis(1));
                self.sent += 1;
                Received::Frame(RELEASE_DATA, vec![7])
            }
            fn send(&mut self, kind: u8, payload: Vec<u8>) -> bool {
                if kind == RELEASE_END {
                    self.ends
                        .push(v1::PreviewEnd::decode(payload.as_slice()).unwrap().reason);
                }
                true
            }
        }
        let dir = staging("trickle");
        let mut s = Trickle {
            sent: 0,
            limit: 3000,
            ends: Vec::new(),
        };
        let e = receive_within(
            &mut s,
            &dir.join("agora-x"),
            1_000_000,
            Duration::from_millis(100),
        )
        .unwrap_err();
        assert_eq!(
            e.code,
            ErrorCode::NodeTimeout,
            "cut off at the deadline, not when the hub gave up"
        );
        assert!(
            s.sent < s.limit,
            "the node stopped taking frames: {}",
            s.sent
        );
        assert_eq!(s.ends, [v1::PreviewCloseReason::Expired as i32]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A hub that sends past the node's credit (and past the entry) loses the stream: refused, nothing left.
    #[test]
    fn a_stream_past_the_nodes_credit_is_refused() {
        let key = Key::new();
        let mut hub = Hub::new(&key, &program());
        hub.greedy = true;
        let dir = staging("greedy");
        let e = fetch_release(&hub, &key.public(), &wanted(&hub), &dir).unwrap_err();
        assert_eq!(e.code, ErrorCode::UpdateSignature);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ---- Updates ----

    use agora_protocol::v1::NodeUpdate;
    use ring::signature::{self as sig, KeyPair};

    fn device() -> sig::EcdsaKeyPair {
        let rng = ring::rand::SystemRandom::new();
        let pk =
            sig::EcdsaKeyPair::generate_pkcs8(&sig::ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        sig::EcdsaKeyPair::from_pkcs8(&sig::ECDSA_P256_SHA256_FIXED_SIGNING, pk.as_ref(), &rng)
            .unwrap()
    }

    fn grants(device: &sig::EcdsaKeyPair) -> Arc<crate::grants::Grants> {
        let mut v = crate::approvals::P256Verifier::new();
        assert!(v.trust("browser", device.public_key().as_ref()));
        Arc::new(crate::grants::Grants::new(
            "node-a",
            Arc::new(crate::approvals::NodeApprovals::new("node-a", Box::new(v))),
            crate::grants::SignedCommands::default(),
        ))
    }

    /// The person's signed decision for `w`, with its own nonce.
    fn decision(device: &sig::EcdsaKeyPair, w: &Wanted, n: u8) -> NodeUpdate {
        let expires = crate::grants::now_ms() + 60_000;
        let nonce = format!("{:032x}", u128::from(n) + 1);
        let message = agora_protocol::node_update::signed_message(
            "node-a",
            &w.version,
            &w.channel,
            &w.target,
            &w.manifest_sha256,
            &w.binary_sha256,
            expires,
            &nonce,
        );
        NodeUpdate {
            version: w.version.clone(),
            channel: w.channel.clone(),
            target: w.target.clone(),
            manifest_sha256: w.manifest_sha256.clone(),
            binary_sha256: w.binary_sha256.clone(),
            expires_at_ms: expires,
            nonce,
            signer_device_id: "browser".into(),
            signature: device
                .sign(&ring::rand::SystemRandom::new(), &message)
                .unwrap()
                .as_ref()
                .to_vec(),
        }
    }

    /// The apply step, as a test sees it: what it was handed, and (when `hold`) waiting until the test lets it go.
    struct Applied {
        got: Mutex<Vec<(Vec<u8>, String)>>,
        hold: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
        done: Mutex<Option<std::sync::mpsc::Sender<()>>>,
    }

    impl Apply for Applied {
        fn apply(&self, staged: &Path, _t: &release::Target, version: &str) -> Result<(), Error> {
            if let Some(rx) = self.hold.lock().unwrap().take() {
                let _ = rx.recv_timeout(Duration::from_secs(10));
            }
            self.got
                .lock()
                .unwrap()
                .push((std::fs::read(staged).unwrap(), version.to_string()));
            if let Some(tx) = self.done.lock().unwrap().take() {
                let _ = tx.send(());
            }
            Ok(())
        }
    }

    /// A node of 0.3.49 on TARGET following stable, with the fake hub, the release key pinned in its home and `apply`.
    fn node(
        name: &str,
        hub: Hub,
        key: &Key,
        device: &sig::EcdsaKeyPair,
        apply: Arc<Applied>,
    ) -> (Updates, PathBuf) {
        let home = staging(name);
        let data = home.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(home.join("release-key"), key.public_text()).unwrap();
        let u = Updates::new("node-a", grants(device), &data, false, None)
            .with_versions("0.3.49", TARGET, true);
        u.set_key_file(home.join("release-key"));
        u.set_source(Arc::new(hub));
        u.set_apply(apply);
        (u, home)
    }

    fn applied() -> (Arc<Applied>, std::sync::mpsc::Receiver<()>) {
        let (tx, rx) = std::sync::mpsc::channel();
        (
            Arc::new(Applied {
                got: Mutex::default(),
                hold: Mutex::default(),
                done: Mutex::new(Some(tx)),
            }),
            rx,
        )
    }

    #[test]
    fn a_signed_update_is_fetched_checked_and_handed_to_apply_in_a_fresh_private_folder() {
        let (key, person) = (Key::new(), device());
        let hub = Hub::new(&key, &program());
        let w = wanted(&hub);
        let (apply, done) = applied();
        let (u, home) = node("start", hub, &key, &person, Arc::clone(&apply));
        // What an earlier update left (a crash) does not stand in the way.
        std::fs::create_dir_all(home.join("data").join(STAGING_DIR).join("old")).unwrap();
        std::fs::write(
            home.join("data")
                .join(STAGING_DIR)
                .join("old")
                .join(format!("agora-{TARGET}")),
            b"x",
        )
        .unwrap();
        u.start(&decision(&person, &w, 1), crate::grants::now_ms())
            .unwrap();
        done.recv_timeout(Duration::from_secs(20)).unwrap();
        let got = apply.got.lock().unwrap();
        assert_eq!(
            (got[0].0.as_slice(), got[0].1.as_str()),
            (program().as_slice(), VERSION)
        );
        assert!(!home.join("data").join(STAGING_DIR).join("old").exists());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn an_update_is_refused_before_anything_is_fetched_unless_every_rule_holds() {
        let (key, person) = (Key::new(), device());
        let hub = Hub::new(&key, &program());
        let w = wanted(&hub);
        let seen = Arc::clone(&hub.seen);
        let (apply, _done) = applied();
        let (u, home) = node("refused", hub, &key, &person, apply);
        let now = crate::grants::now_ms();
        let code = |u: &Updates, d: NodeUpdate| u.start(&d, now).unwrap_err().code;
        // Unsigned (another device), then each rule after a valid signature.
        assert_eq!(
            code(&u, decision(&device(), &w, 1)),
            ErrorCode::UpdateSignature
        );
        let old = Updates::new("node-a", grants(&person), &home.join("data"), false, None)
            .with_versions("0.3.50", TARGET, true);
        old.set_apply(Arc::new(Applied {
            got: Mutex::default(),
            hold: Mutex::default(),
            done: Mutex::default(),
        }));
        assert_eq!(
            code(&old, decision(&person, &w, 2)),
            ErrorCode::UpdateNotNewer
        );
        let preview = Updates::new("node-a", grants(&person), &home.join("data"), true, None)
            .with_versions("0.3.49", TARGET, true);
        preview.set_apply(Arc::new(Applied {
            got: Mutex::default(),
            hold: Mutex::default(),
            done: Mutex::default(),
        }));
        assert_eq!(
            code(&preview, decision(&person, &w, 3)),
            ErrorCode::UpdateChannel
        );
        let mac = Updates::new("node-a", grants(&person), &home.join("data"), false, None)
            .with_versions("0.3.49", "aarch64-apple-darwin", true);
        mac.set_apply(Arc::new(Applied {
            got: Mutex::default(),
            hold: Mutex::default(),
            done: Mutex::default(),
        }));
        assert_eq!(
            code(&mac, decision(&person, &w, 4)),
            ErrorCode::UpdateManifest
        );
        let unsupervised = Updates::new("node-a", grants(&person), &home.join("data"), false, None)
            .with_versions("0.3.49", TARGET, false);
        assert_eq!(
            code(&unsupervised, decision(&person, &w, 5)),
            ErrorCode::UpdateSupervisorTooOld
        );
        record_failed(&home.join("data"), &w.version, &w.binary_sha256).unwrap();
        assert_eq!(
            code(&u, decision(&person, &w, 6)),
            ErrorCode::UpdateFailedBefore
        );
        assert!(!seen.lock().unwrap().fetched);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn one_update_at_a_time() {
        let (key, person) = (Key::new(), device());
        let hub = Hub::new(&key, &program());
        let w = wanted(&hub);
        let (hold_tx, hold_rx) = std::sync::mpsc::channel();
        let (done_tx, done) = std::sync::mpsc::channel();
        let apply = Arc::new(Applied {
            got: Mutex::default(),
            hold: Mutex::new(Some(hold_rx)),
            done: Mutex::new(Some(done_tx)),
        });
        let (u, home) = node("busy", hub, &key, &person, apply);
        u.start(&decision(&person, &w, 1), crate::grants::now_ms())
            .unwrap();
        assert_eq!(
            u.start(&decision(&person, &w, 2), crate::grants::now_ms())
                .unwrap_err()
                .code,
            ErrorCode::UpdateBusy
        );
        hold_tx.send(()).unwrap();
        done.recv_timeout(Duration::from_secs(20)).unwrap();
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_release_that_does_not_check_out_is_never_applied_and_lets_the_next_one_go() {
        let (key, person) = (Key::new(), device());
        let mut hub = Hub::new(&key, &program());
        hub.flip = Some(42);
        let w = wanted(&hub);
        let (apply, done) = applied();
        let (u, home) = node("bad", hub, &key, &person, Arc::clone(&apply));
        u.start(&decision(&person, &w, 1), crate::grants::now_ms())
            .unwrap();
        assert!(
            done.recv_timeout(Duration::from_millis(1500)).is_err(),
            "never applied"
        );
        assert!(apply.got.lock().unwrap().is_empty());
        // Its slot is free again, and nothing of it is left in staging.
        let up = std::time::Instant::now() + Duration::from_secs(10);
        while u.busy.load(Ordering::Acquire) && std::time::Instant::now() < up {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!u.busy.load(Ordering::Acquire));
        let left: Vec<_> = std::fs::read_dir(home.join("data").join(STAGING_DIR))
            .unwrap()
            .flatten()
            .collect();
        assert!(left.is_empty(), "{left:?}");
        let _ = std::fs::remove_dir_all(&home);
    }

    // ---- the swap ----

    fn target_of(program: &[u8]) -> release::Target {
        release::Target {
            target: TARGET.into(),
            file: format!("agora-{TARGET}"),
            size: program.len() as u64,
            sha256: sha_hex(program),
        }
    }

    /// t-601's check across a stop: the update left unchecked is written private, taken once, and taken only when it is private to
    /// this user and not a link; a file that is not is ignored and removed (a link removed as itself).
    #[test]
    fn an_unchecked_update_is_private_taken_once_and_ignored_when_it_is_not() {
        let dir = staging("unchecked");
        let h = Handoff {
            version: VERSION.into(),
            sha256: "e".repeat(64),
            previous: dir.join("agora.previous"),
            data_dir: dir.join("data"),
        };
        h.keep_unchecked(&dir).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.join(UNCHECKED_FILE))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        assert_eq!(Handoff::take_unchecked(&dir), Some(h.clone()));
        assert_eq!(Handoff::take_unchecked(&dir), None, "taken once");
        assert!(!dir.join(UNCHECKED_FILE).exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            h.keep_unchecked(&dir).unwrap();
            std::fs::set_permissions(
                dir.join(UNCHECKED_FILE),
                std::fs::Permissions::from_mode(0o644),
            )
            .unwrap();
            assert_eq!(Handoff::take_unchecked(&dir), None, "others can read it");
            assert!(!dir.join(UNCHECKED_FILE).exists());
            let elsewhere = staging("unchecked-elsewhere");
            h.keep_unchecked(&elsewhere).unwrap();
            std::os::unix::fs::symlink(elsewhere.join(UNCHECKED_FILE), dir.join(UNCHECKED_FILE))
                .unwrap();
            assert_eq!(
                Handoff::take_unchecked(&dir),
                None,
                "a link is not followed"
            );
            assert!(std::fs::symlink_metadata(dir.join(UNCHECKED_FILE)).is_err());
            assert!(
                elsewhere.join(UNCHECKED_FILE).exists(),
                "its target is left alone"
            );
            let _ = std::fs::remove_dir_all(elsewhere);
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_swap_puts_the_release_in_place_keeps_the_previous_and_hands_over() {
        let dir = staging("swap");
        let (program, run, data) = (dir.join("agora"), dir.join("run"), dir.join("data"));
        std::fs::create_dir_all(&run).unwrap();
        std::fs::write(&program, b"old program").unwrap();
        // ADR-0188 (S3): Windows' second name, a hard link to the program: it is the new program too afterwards.
        let wing = dir.join(format!("wing{}", std::env::consts::EXE_SUFFIX));
        std::fs::hard_link(&program, &wing).unwrap();
        let staged = dir.join("staged");
        std::fs::write(&staged, b"new program").unwrap();
        let stopped = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stopped);
        let swap = Swap::new(
            program.clone(),
            run.clone(),
            data.clone(),
            Box::new(move || flag.store(true, Ordering::Release)),
        );
        swap.apply(&staged, &target_of(b"new program"), "0.3.50")
            .unwrap();
        assert_eq!(std::fs::read(&program).unwrap(), b"new program");
        assert_eq!(std::fs::read(&wing).unwrap(), b"new program");
        assert_eq!(
            std::fs::read(beside(&program, ".previous")).unwrap(),
            b"old program"
        );
        assert!(!beside(&program, ".new").exists());
        assert!(
            stopped.load(Ordering::Acquire),
            "the node is asked to stop and hand over"
        );
        assert_eq!(
            Handoff::read(&run),
            Some(Handoff {
                version: "0.3.50".into(),
                sha256: sha_hex(b"new program"),
                previous: beside(&program, ".previous"),
                data_dir: data,
            })
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_swap_that_cannot_be_prepared_changes_nothing() {
        let dir = staging("swap-fails");
        let (program, run) = (dir.join("agora"), dir.join("run"));
        std::fs::create_dir_all(&run).unwrap();
        std::fs::write(&program, b"old program").unwrap();
        let stopped = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stopped);
        let swap = Swap::new(
            program.clone(),
            run.clone(),
            dir.join("data"),
            Box::new(move || flag.store(true, Ordering::Release)),
        );
        let e = swap
            .apply(
                &dir.join("no-such-file"),
                &target_of(b"new program"),
                "0.3.50",
            )
            .unwrap_err();
        assert_eq!(e.code, ErrorCode::Internal);
        // A copy that is not the checked release (here the staged file changed after its check) replaces nothing.
        let staged = dir.join("staged");
        std::fs::write(&staged, b"new programX").unwrap();
        let e = swap
            .apply(&staged, &target_of(b"new program"), "0.3.50")
            .unwrap_err();
        assert_eq!(e.code, ErrorCode::UpdateSignature);
        assert_eq!(std::fs::read(&program).unwrap(), b"old program");
        assert!(!beside(&program, ".new").exists() && Handoff::read(&run).is_none());
        assert!(!stopped.load(Ordering::Acquire));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_started_and_handoff_records_read_back_and_refuse_what_is_not_whole() {
        let dir = staging("records");
        assert_eq!(read_started(&dir), None);
        write_started(&dir, "0.3.50", 4242).unwrap();
        assert_eq!(read_started(&dir), Some(("0.3.50".into(), 4242)));
        std::fs::write(dir.join(VERSION_FILE), "../x 1\n").unwrap();
        assert_eq!(read_started(&dir), None);
        std::fs::write(dir.join(HANDOFF_FILE), "version=0.3.50\nsha256=aa\n").unwrap();
        assert_eq!(Handoff::read(&dir), None, "no previous, no data folder");
        Handoff::clear(&dir);
        assert!(!dir.join(HANDOFF_FILE).exists());
        // A failed release is recorded once and found again.
        assert!(!failed_before(&dir, "0.3.50", "aa"));
        record_failed(&dir, "0.3.50", "aa").unwrap();
        record_failed(&dir, "0.3.50", "aa").unwrap();
        assert!(failed_before(&dir, "0.3.50", "aa") && !failed_before(&dir, "0.3.50", "bb"));
        assert_eq!(
            std::fs::read_to_string(dir.join(FAILED_FILE))
                .unwrap()
                .lines()
                .count(),
            1
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Takes every right off `path`, or gives the owner's back.
    #[cfg(unix)]
    fn seal(path: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    }

    /// F517896: while the list of failed releases cannot be read, one on it may have failed, and the list is not written over.
    #[cfg(unix)]
    #[test]
    fn a_list_of_failed_releases_that_cannot_be_read_is_not_an_empty_one() {
        let dir = std::env::temp_dir().join(format!("agora-failed-sealed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (one, two) = ("a".repeat(64), "b".repeat(64));
        record_failed(&dir, "0.3.51", &one).unwrap();
        let list = dir.join(FAILED_FILE);
        seal(&list, 0o000);
        let failed = failed_before(&dir, "0.3.51", &one);
        let recorded = record_failed(&dir, "0.3.52", &two);
        seal(&list, 0o600);
        assert!(failed);
        assert!(
            failed_before(&dir, "0.3.51", &one),
            "the list was written over"
        );
        assert!(recorded.is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0019 Amendment A (review of t-645 step 3): the node that starts next says how the update its predecessor handed over went.
    #[test]
    fn the_next_node_says_whether_the_handed_over_release_is_done_or_was_put_back_and_nothing_else()
    {
        let data = staging("pending");
        let sha = "a".repeat(64);
        let outcome = |current: &str| previous_outcome(&data, current);
        // The new release started: done, said once.
        record_pending(&data, "0.3.50", &sha, false).unwrap();
        assert_eq!(outcome("0.3.50"), Some(("0.3.50".into(), "done", false)));
        assert!(!data.join(PENDING_FILE).exists());
        assert_eq!(outcome("0.3.50"), None);
        // The supervisor put the previous program back and recorded exactly that release: put back, by the policy here.
        record_pending(&data, "0.3.51", &sha, true).unwrap();
        record_failed(&data, "0.3.51", &sha).unwrap();
        assert_eq!(outcome("0.3.50"), Some(("0.3.51".into(), "put_back", true)));
        // Another binary of that version failed, or none did (it ended before the swap): nothing, and the record is gone.
        record_pending(&data, "0.3.51", &"b".repeat(64), false).unwrap();
        assert_eq!(outcome("0.3.50"), None);
        record_pending(&data, "0.3.52", &sha, false).unwrap();
        assert_eq!(outcome("0.3.50"), None);
        assert!(!data.join(PENDING_FILE).exists());
        // A garbled record says nothing and is removed.
        for garbled in [
            "",
            "0.3.50",
            "0.3.50 xyz person",
            "../0.3.50 aaaa person",
            "0.3.50 aa person extra",
        ] {
            std::fs::write(data.join(PENDING_FILE), garbled).unwrap();
            assert_eq!(outcome("0.3.50"), None, "{garbled:?}");
            assert!(!data.join(PENDING_FILE).exists());
        }
        std::fs::write(data.join(PENDING_FILE), format!("0.3.50 {sha} someone")).unwrap();
        assert_eq!(outcome("0.3.50"), None);
        let _ = std::fs::remove_dir_all(&data);
    }

    /// The record is written only once the release passed every check, just before the swap, and removed when the swap fails.
    #[test]
    fn the_pending_record_is_there_for_the_swap_and_gone_when_the_swap_fails() {
        struct Sees(PathBuf, Mutex<Option<bool>>, bool);
        impl Apply for Sees {
            fn apply(&self, _: &Path, _: &release::Target, _: &str) -> Result<(), Error> {
                *self.1.lock().unwrap() = Some(self.0.join(PENDING_FILE).exists());
                if self.2 {
                    Err(Error::new(ErrorCode::Internal).with("incident_id", "update.swap"))
                } else {
                    Ok(())
                }
            }
        }
        for fails in [false, true] {
            let key = Key::new();
            let hub = Hub::new(&key, &program());
            let w = wanted(&hub);
            let home = staging(if fails { "pending-fail" } else { "pending-ok" });
            let data = home.join("data");
            std::fs::create_dir_all(&data).unwrap();
            std::fs::write(home.join("release-key"), key.public_text()).unwrap();
            let sees = Sees(data.clone(), Mutex::default(), fails);
            let said = Mutex::new(Vec::new());
            let say = |stage: &str, code: &str| {
                said.lock()
                    .unwrap()
                    .push((stage.to_string(), code.to_string()))
            };
            let got = fetch_and_apply(
                &hub,
                &sees,
                &home.join("release-key"),
                &w,
                &data,
                &say,
                false,
            );
            assert_eq!(*sees.1.lock().unwrap(), Some(true), "fails: {fails}");
            assert_eq!(got.is_err(), fails);
            assert_eq!(data.join(PENDING_FILE).exists(), !fails);
            if !fails {
                assert_eq!(
                    previous_outcome(&data, VERSION),
                    Some((VERSION.into(), "done", false))
                );
            }
            let _ = std::fs::remove_dir_all(&home);
        }
        // A release that does not check out never gets a record.
        let key = Key::new();
        let mut hub = Hub::new(&key, &program());
        hub.flip = Some(10);
        let w = wanted(&hub);
        let home = staging("pending-bad");
        let data = home.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(home.join("release-key"), key.public_text()).unwrap();
        let sees = Sees(data.clone(), Mutex::default(), false);
        assert!(fetch_and_apply(
            &hub,
            &sees,
            &home.join("release-key"),
            &w,
            &data,
            &|_, _| {},
            false
        )
        .is_err());
        assert_eq!(*sees.1.lock().unwrap(), None);
        assert!(!data.join(PENDING_FILE).exists());
        let _ = std::fs::remove_dir_all(&home);
    }

    /// The node that starts says it in its buffer, after anything a window saw before the update, until the hub is reached.
    #[test]
    fn the_done_word_waits_in_the_buffer_with_a_time_after_the_update() {
        let home = staging("pending-sink");
        let data = home.join("data");
        std::fs::create_dir_all(&data).unwrap();
        let sink =
            Arc::new(crate::daemon::EventSink::open(&home.join("events"), "node-a").unwrap());
        let before = crate::grants::now_ms();
        record_pending(&data, VERSION, &"a".repeat(64), false).unwrap();
        let u = Updates::new(
            "node-a",
            grants(&device()),
            &data,
            false,
            Some(Arc::clone(&sink)),
        )
        .with_versions(VERSION, TARGET, true);
        u.report_previous();
        let said: Vec<_> = sink
            .events_after(0)
            .into_iter()
            .filter_map(|e| match e.body {
                Some(v1::event::Body::NodeUpdateProgress(p)) => Some(p),
                _ => None,
            })
            .collect();
        assert_eq!(said.len(), 1);
        assert_eq!(
            (
                said[0].version.as_str(),
                said[0].stage.as_str(),
                said[0].node_id.as_str()
            ),
            (VERSION, "done", "node-a")
        );
        assert!(said[0].at_ms >= before);
        let _ = std::fs::remove_dir_all(&home);
    }

    // ---- update.auto (t-645 step 4) ----

    #[test]
    fn a_supervisor_word_alone_is_not_enough_to_take_updates() {
        let prog = std::ffi::OsStr::new("/usr/local/bin/agora");
        assert!(supervised_by(Some(SUPERVISOR_UPDATE), Some(prog)));
        assert!(!supervised_by(Some(SUPERVISOR_UPDATE), None));
        assert!(!supervised_by(
            Some(SUPERVISOR_UPDATE),
            Some(std::ffi::OsStr::new(""))
        ));
        assert!(!supervised_by(None, Some(prog)));
        assert!(!supervised_by(Some("update-v2"), Some(prog)));
    }

    #[test]
    fn update_auto_says_its_value_and_why_it_does_nothing() {
        use crate::daemon::UpdateAuto::{Off, Preview, Stable};
        assert_eq!(auto_words(Off, false, false, true), ("off", ""));
        assert_eq!(auto_words(Stable, false, false, true), ("stable", ""));
        assert_eq!(auto_words(Preview, true, false, true), ("preview", ""));
        assert_eq!(
            auto_words(Preview, false, false, true),
            ("preview", "channel")
        );
        assert_eq!(auto_words(Stable, true, false, true), ("stable", "channel"));
        assert_eq!(
            auto_words(Stable, false, false, false),
            ("stable", "supervisor")
        );
        // An unreadable file is off, whatever it said; the channel is told before the supervisor.
        assert_eq!(auto_words(Stable, false, true, true), ("off", "unreadable"));
        assert_eq!(
            auto_words(Preview, false, false, false),
            ("preview", "channel")
        );
    }

    /// A release as the hub lists it: its manifest (published at `published_ms`) signed by `key`.
    fn listed(
        key: &Key,
        version: &str,
        channel: &str,
        published_ms: u64,
        program: &[u8],
    ) -> v1::ReleaseEntry {
        let text = manifest(version, channel, program).replace(
            "\"published_ms\":5",
            &format!("\"published_ms\":{published_ms}"),
        );
        v1::ReleaseEntry {
            version: version.into(),
            channel: channel.into(),
            manifest_sig: key.sign(release::MANIFEST_NAMESPACE, text.as_bytes()),
            manifest: text.into_bytes(),
            ..Default::default()
        }
    }

    #[test]
    fn the_policy_takes_the_newest_signed_release_of_its_channel_that_fits_once_it_is_an_hour_old()
    {
        let key = Key::new();
        let data = staging("choose");
        let now = 10 * SOAK_MS;
        let old = now - SOAK_MS;
        let list = |releases: Vec<v1::ReleaseEntry>, hub: &str| v1::ReleaseListResult {
            releases,
            hub_version: hub.into(),
            available: Vec::new(),
        };
        let choose = |l: &v1::ReleaseListResult| {
            choose_by_policy(l, &key.public(), "0.3.49", "stable", TARGET, now, &data)
        };
        let version = |c: Choice| match c {
            Choice::Apply(w) => w.version,
            other => format!("{other:?}"),
        };
        let p = program();
        // The newest that fits, never newer than the hub's own version, never another channel.
        let all = list(
            vec![
                listed(&key, "0.3.50", "stable", old, &p),
                listed(&key, "0.3.52", "stable", old, &p),
                listed(&key, "0.3.51", "stable", old, &p),
                listed(&key, "0.3.53-preview.1", "preview", old, &p),
            ],
            "0.3.51",
        );
        assert_eq!(version(choose(&all)), "0.3.51");
        let Choice::Apply(w) = choose(&all) else {
            panic!()
        };
        assert_eq!(w.binary_sha256, sha_hex(&p));
        assert_eq!(w.manifest_sha256, sha_hex(&all.releases[2].manifest));
        // Nothing newer than what runs, a hub that names no version, or one signed by another key: nothing.
        assert_eq!(
            choose(&list(
                vec![listed(&key, "0.3.49", "stable", old, &p)],
                "0.3.51"
            )),
            Choice::Nothing
        );
        assert_eq!(
            choose(&list(vec![listed(&key, "0.3.50", "stable", old, &p)], "")),
            Choice::Nothing
        );
        assert_eq!(
            choose(&list(
                vec![listed(&Key::new(), "0.3.50", "stable", old, &p)],
                "0.3.51"
            )),
            Choice::Nothing
        );
        // The hub's own word about a release counts for nothing: a stable entry whose signed manifest says preview is not taken.
        let mut lying = listed(&key, "0.3.50-preview.1", "preview", old, &p);
        lying.channel = "stable".into();
        assert_eq!(choose(&list(vec![lying], "0.3.51")), Choice::Nothing);
        // Too young: wait for it, and do not take an older one meanwhile.
        let young = list(
            vec![
                listed(&key, "0.3.51", "stable", now - 5, &p),
                listed(&key, "0.3.50", "stable", old, &p),
            ],
            "0.3.51",
        );
        assert_eq!(
            choose(&young),
            Choice::Wait {
                until_ms: now - 5 + SOAK_MS
            }
        );
        // Published in the future: wait, never an overflow.
        assert_eq!(
            choose(&list(
                vec![listed(&key, "0.3.51", "stable", u64::MAX, &p)],
                "0.3.51"
            )),
            Choice::Wait { until_ms: u64::MAX }
        );
        // One that failed here is passed over for the next.
        record_failed(&data, "0.3.51", &sha_hex(&p)).unwrap();
        assert_eq!(version(choose(&all)), "0.3.50");
        let _ = std::fs::remove_dir_all(&data);
    }

    /// What [`auto_node`] gives: the node, its home, its apply step, the signal that it applied, what the fake hub saw.
    type AutoNode = (
        Arc<Updates>,
        PathBuf,
        Arc<Applied>,
        std::sync::mpsc::Receiver<()>,
        Arc<Mutex<Seen>>,
    );

    /// A node on TARGET at 0.3.49 following stable, with the fake hub and `apply`, its policy file saying `policy`.
    fn auto_node(
        name: &str,
        policy: &str,
        supervised: bool,
        sink: Option<Arc<crate::daemon::EventSink>>,
    ) -> AutoNode {
        let key = Key::new();
        let hub = Hub::new(&key, &program());
        let seen = Arc::clone(&hub.seen);
        let home = staging(name);
        let data = home.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(home.join("release-key"), key.public_text()).unwrap();
        std::fs::write(data.join("policy"), policy).unwrap();
        let (apply, done) = applied();
        let u = Arc::new(
            Updates::new("node-a", grants(&device()), &data, false, sink)
                .with_versions("0.3.49", TARGET, supervised),
        );
        u.set_key_file(home.join("release-key"));
        u.set_source(Arc::new(hub));
        u.set_apply(Arc::clone(&apply) as Arc<dyn Apply>);
        u.set_policy_file(data.join("policy"));
        (u, home, apply, done, seen)
    }

    #[test]
    fn the_policy_waits_a_random_while_then_asks_for_the_release_once_by_policy() {
        let home_events = staging("auto-events");
        let sink = Arc::new(crate::daemon::EventSink::open(&home_events, "node-a").unwrap());
        let (u, home, apply, done, _) = auto_node(
            "auto",
            "update.auto = stable\n",
            true,
            Some(Arc::clone(&sink)),
        );
        let now = crate::grants::now_ms();
        let jitter = Duration::from_secs(7);
        assert_eq!(u.auto_round(now, false, jitter), AutoNext::Jitter(jitter));
        assert!(apply.got.lock().unwrap().is_empty());
        assert_eq!(u.auto_round(now, true, jitter), AutoNext::In(AUTO_EVERY));
        done.recv_timeout(Duration::from_secs(20)).unwrap();
        assert_eq!(apply.got.lock().unwrap()[0].1, VERSION);
        // Said as the policy's, and so is what the next node says of it.
        let said: Vec<_> = sink
            .events_after(0)
            .into_iter()
            .filter_map(|e| match e.body {
                Some(v1::event::Body::NodeUpdateProgress(p)) => Some((p.stage, p.by_policy)),
                _ => None,
            })
            .collect();
        assert!(
            said.contains(&("downloading".to_string(), true)),
            "{said:?}"
        );
        // The node that starts next on that release says it was done by the policy, and remembers it for `agora status`.
        let next = Updates::new(
            "node-a",
            grants(&device()),
            &home.join("data"),
            false,
            Some(Arc::clone(&sink)),
        )
        .with_versions(VERSION, TARGET, true);
        // What was fetched is still there when the program that fetched it hands over, and goes with the next start.
        let staged = home.join("data").join(STAGING_DIR);
        assert_eq!(std::fs::read_dir(&staged).unwrap().count(), 1);
        next.report_previous();
        assert!(!staged.exists());
        let last = sink
            .events_after(0)
            .into_iter()
            .rev()
            .find_map(|e| match e.body {
                Some(v1::event::Body::NodeUpdateProgress(p)) => Some((p.stage, p.by_policy)),
                _ => None,
            });
        assert_eq!(last, Some(("done".to_string(), true)));
        assert_eq!(
            read_auto_last(&home.join("data")).map(|(v, s, _)| (v, s)),
            Some((VERSION.to_string(), "done".to_string()))
        );
        // Never asked for twice by the policy in this process.
        assert_eq!(u.auto_round(now, true, jitter), AutoNext::In(AUTO_EVERY));
        assert_eq!(apply.got.lock().unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(&home);
        let _ = std::fs::remove_dir_all(&home_events);
    }

    #[test]
    fn the_policy_does_nothing_when_off_on_another_channel_or_without_a_supervisor() {
        for (name, policy, supervised) in [
            ("auto-off", "update.auto = off\n", true),
            ("auto-none", "", true),
            ("auto-channel", "update.auto = preview\n", true),
            ("auto-unsupervised", "update.auto = stable\n", false),
        ] {
            let (u, home, apply, _done, seen) = auto_node(name, policy, supervised, None);
            assert_eq!(
                u.auto_round(crate::grants::now_ms(), true, Duration::ZERO),
                AutoNext::In(AUTO_IDLE),
                "{name}"
            );
            assert!(apply.got.lock().unwrap().is_empty());
            assert!(!seen.lock().unwrap().fetched);
            let _ = std::fs::remove_dir_all(&home);
        }
    }

    #[test]
    fn a_rehearsal_can_only_shorten_the_random_wait() {
        assert_eq!(jitter_max(None), AUTO_JITTER_MAX);
        assert_eq!(jitter_max(Some("5")), Duration::from_secs(5));
        assert_eq!(jitter_max(Some("0")), Duration::ZERO);
        assert_eq!(jitter_max(Some("99999")), AUTO_JITTER_MAX);
        assert_eq!(jitter_max(Some("soon")), AUTO_JITTER_MAX);
    }

    // ---- ADR-0019 Amendment D (t-6297): a restart without an update ----

    /// The person's signed restart of node-a, expiring a minute after `now`, with its own nonce.
    fn restart_decision(device: &sig::EcdsaKeyPair, now: u64, n: u8) -> v1::NodeRestart {
        let expires = now + 60_000;
        let nonce = format!("{:032x}", u128::from(n) + 1);
        let message = agora_protocol::node_restart::signed_message("node-a", expires, &nonce);
        v1::NodeRestart {
            expires_at_ms: expires,
            nonce,
            signer_device_id: "browser".into(),
            signature: device
                .sign(&ring::rand::SystemRandom::new(), &message)
                .unwrap()
                .as_ref()
                .to_vec(),
        }
    }

    /// The restart step as a test sees it: how often it was asked, and whether it fails.
    #[derive(Default)]
    struct Restarted {
        asked: std::sync::atomic::AtomicU32,
        fails: bool,
    }

    impl Apply for Restarted {
        fn apply(&self, _: &Path, _: &release::Target, _: &str) -> Result<(), Error> {
            unreachable!("a restart never swaps")
        }
        fn restart(&self) -> Result<(), Error> {
            self.asked.fetch_add(1, Ordering::SeqCst);
            if self.fails {
                return Err(Error::new(ErrorCode::Internal).with("incident_id", "node.restart"));
            }
            Ok(())
        }
    }

    const STARTED: u64 = 1_000_000_000;
    const LATER: u64 = STARTED + RESTART_AFTER_START_MS;

    fn restarter(
        name: &str,
        person: &sig::EcdsaKeyPair,
        supervised: bool,
    ) -> (Updates, Arc<Restarted>, PathBuf) {
        let home = staging(name);
        let data = home.join("data");
        std::fs::create_dir_all(&data).unwrap();
        let step = Arc::new(Restarted::default());
        let u = Updates::new("node-a", grants(person), &data, false, None)
            .with_versions("0.3.49", TARGET, supervised)
            .started_at(STARTED);
        u.set_apply(Arc::clone(&step) as Arc<dyn Apply>);
        (u, step, home)
    }

    #[test]
    fn a_signed_restart_asks_the_supervisor_once_and_keeps_the_slot() {
        let person = device();
        let (u, step, home) = restarter("restart-ok", &person, true);
        u.restart(&restart_decision(&person, LATER, 1), LATER)
            .unwrap();
        assert_eq!(step.asked.load(Ordering::SeqCst), 1);
        // The process is about to end: neither another restart nor an update starts meanwhile.
        assert_eq!(
            u.restart(&restart_decision(&person, LATER, 2), LATER)
                .unwrap_err()
                .code,
            ErrorCode::UpdateBusy
        );
        assert_eq!(step.asked.load(Ordering::SeqCst), 1);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_restart_is_refused_by_policy_supervisor_time_and_a_running_update() {
        let person = device();
        // Another device's signature: nothing else is looked at.
        let (u, step, home) = restarter("restart-refused", &person, true);
        assert_eq!(
            u.restart(&restart_decision(&device(), LATER, 1), LATER)
                .unwrap_err()
                .code,
            ErrorCode::UpdateSignature
        );
        // Within 2 minutes of the start: how long to wait, rounded up.
        let early = u
            .restart(&restart_decision(&person, LATER - 1_500, 2), LATER - 1_500)
            .unwrap_err();
        assert_eq!(early.code, ErrorCode::NodeRestartTooSoon);
        assert!(
            matches!(
                early.params.get("retry_after_s"),
                Some(agora_protocol::ParamValue::Int(2))
            ),
            "{early:?}"
        );
        // The policy says off, or says something it does not understand.
        for (n, line) in [
            (3, "node.restart = off\n"),
            (4, "node.restart = sometimes\n"),
        ] {
            std::fs::write(home.join("data").join(crate::daemon::POLICY_FILE), line).unwrap();
            let off = u
                .restart(&restart_decision(&person, LATER, n), LATER)
                .unwrap_err();
            assert_eq!(off.code, ErrorCode::NodePolicyDenied, "{line}");
            assert!(
                matches!(off.params.get("rule"), Some(agora_protocol::ParamValue::Str(r)) if r == "restart_off")
            );
            assert!(!restart_offered_for(Some(&home.join("data"))));
        }
        std::fs::write(
            home.join("data").join(crate::daemon::POLICY_FILE),
            "node.restart = on\n",
        )
        .unwrap();
        // An update under way holds the slot.
        u.busy.store(true, Ordering::Release);
        assert_eq!(
            u.restart(&restart_decision(&person, LATER, 5), LATER)
                .unwrap_err()
                .code,
            ErrorCode::UpdateBusy
        );
        u.busy.store(false, Ordering::Release);
        assert_eq!(step.asked.load(Ordering::SeqCst), 0);
        // No supervisor that restarts it, or no restart step.
        let (bare, bare_step, bare_home) = restarter("restart-bare", &person, false);
        assert_eq!(
            bare.restart(&restart_decision(&person, LATER, 6), LATER)
                .unwrap_err()
                .code,
            ErrorCode::UpdateSupervisorTooOld
        );
        assert_eq!(bare_step.asked.load(Ordering::SeqCst), 0);
        let none = Updates::new("node-a", grants(&person), &home.join("data"), false, None)
            .with_versions("0.3.49", TARGET, true)
            .started_at(STARTED);
        assert_eq!(
            none.restart(&restart_decision(&person, LATER, 7), LATER)
                .unwrap_err()
                .code,
            ErrorCode::UpdateSupervisorTooOld
        );
        let _ = std::fs::remove_dir_all(&home);
        let _ = std::fs::remove_dir_all(&bare_home);
    }

    #[test]
    fn a_restart_step_that_fails_gives_the_slot_back() {
        let person = device();
        let home = staging("restart-fails");
        let data = home.join("data");
        std::fs::create_dir_all(&data).unwrap();
        let step = Arc::new(Restarted {
            fails: true,
            ..Default::default()
        });
        let u = Updates::new("node-a", grants(&person), &data, false, None)
            .with_versions("0.3.49", TARGET, true)
            .started_at(STARTED);
        u.set_apply(Arc::clone(&step) as Arc<dyn Apply>);
        assert_eq!(
            u.restart(&restart_decision(&person, LATER, 1), LATER)
                .unwrap_err()
                .code,
            ErrorCode::Internal
        );
        assert!(!u.busy.load(Ordering::Acquire));
        let _ = std::fs::remove_dir_all(&home);
    }

    /// D3's marker: written for a pid, taken only by that pid; removed in any case, so a stale one is never read twice.
    #[test]
    fn the_restart_marker_names_one_pid_and_is_removed_in_any_case() {
        let run = staging("restart-marker");
        assert!(!take_restart(&run, 41));
        mark_restart(&run, 41).unwrap();
        assert_eq!(
            std::fs::read_to_string(run.join(RESTART_FILE)).unwrap(),
            "41\n"
        );
        assert!(take_restart(&run, 41));
        assert!(!run.join(RESTART_FILE).exists());
        // Another pid's marker: ignored and removed.
        mark_restart(&run, 41).unwrap();
        assert!(!take_restart(&run, 42));
        assert!(!run.join(RESTART_FILE).exists());
        assert!(!take_restart(&run, 41));
        // Not a pid at all.
        std::fs::write(run.join(RESTART_FILE), "node\n").unwrap();
        assert!(!take_restart(&run, 41));
        assert!(!run.join(RESTART_FILE).exists());
        let _ = std::fs::remove_dir_all(&run);
    }

    /// D3: the hub's marker is read the same way, and the one parser gives the words before the pid only for that pid; a stale file
    /// goes whatever it holds, and a node's marker is never taken for the hub's.
    #[test]
    fn the_hub_marker_and_the_shared_reader_take_only_their_own_pid() {
        let run = staging("restart-hub-marker");
        mark_hub_restart(&run, 51).unwrap();
        assert_eq!(
            std::fs::read_to_string(run.join(HUB_RESTART_FILE)).unwrap(),
            "51\n"
        );
        assert!(!take_restart(&run, 51), "the node's marker is another file");
        assert!(take_hub_restart(&run, 51));
        assert!(!run.join(HUB_RESTART_FILE).exists());
        mark_hub_restart(&run, 51).unwrap();
        assert!(!take_hub_restart(&run, 52));
        assert!(!run.join(HUB_RESTART_FILE).exists());
        let back = run.join("node.back");
        std::fs::write(&back, "0.3.70 43\n").unwrap();
        assert_eq!(take_pid_marker(&back, 43).as_deref(), Some("0.3.70"));
        assert!(!back.exists());
        for (text, pid) in [
            ("0.3.70 43\n", 44),
            ("0.3.70\n", 43),
            ("", 43),
            ("43 0.3.70\n", 43),
        ] {
            std::fs::write(&back, text).unwrap();
            assert_eq!(take_pid_marker(&back, pid), None, "{text:?}");
            assert!(!back.exists(), "{text:?}");
        }
        assert_eq!(take_pid_marker(&back, 43), None, "no file");
        // A marker with words is not a plain restart.
        std::fs::write(run.join(RESTART_FILE), "0.3.70 41\n").unwrap();
        assert!(!take_restart(&run, 41));
        let _ = std::fs::remove_dir_all(&run);
    }

    /// The real step: the marker holds this process's pid, then the stop is asked once.
    #[test]
    fn the_swap_restarts_with_the_marker_then_the_stop() {
        let run = staging("restart-swap");
        let stopped = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let seen = Arc::clone(&stopped);
        let marker = run.join(RESTART_FILE);
        let swap = Swap::new(
            run.join("agora"),
            run.clone(),
            run.join("data"),
            Box::new(move || {
                assert!(marker.exists(), "the marker is written before the stop");
                seen.fetch_add(1, Ordering::SeqCst);
            }),
        );
        swap.restart().unwrap();
        assert_eq!(stopped.load(Ordering::SeqCst), 1);
        assert!(take_restart(&run, std::process::id()));
        let _ = std::fs::remove_dir_all(&run);
    }

    #[test]
    fn successful_update_apply_keeps_busy_slot_taken_f2758() {
        struct DoneApply(Arc<std::sync::atomic::AtomicUsize>);

        impl Apply for DoneApply {
            fn apply(&self, _: &Path, _: &release::Target, _: &str) -> Result<(), Error> {
                self.0.fetch_add(1, Ordering::SeqCst);
                Ok(())
            }
        }

        let dir = staging("busy-kept-f2758");
        let signer = Key::new();
        let key_file = dir.join("release-key");
        std::fs::write(&key_file, signer.public_text()).unwrap();
        let hub = Arc::new(Hub::new(&signer, b"fake-binary"));
        let wanted = wanted(&hub);
        let applied = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let approvals = Arc::new(crate::approvals::NodeApprovals::new(
            "node-a",
            Box::new(crate::approvals::DenyAll),
        ));
        let grants = Arc::new(crate::grants::Grants::new(
            "node-a",
            approvals,
            crate::grants::SignedCommands::default(),
        ));
        let updates =
            Updates::new("node-a", grants, &dir, false, None).with_versions("0.3.1", TARGET, true);
        updates.set_key_file(key_file);
        updates.set_source(hub);
        updates.set_apply(Arc::new(DoneApply(Arc::clone(&applied))));

        updates.begin(&wanted, false).unwrap().join().unwrap();
        assert_eq!(applied.load(Ordering::SeqCst), 1);
        let second = match updates.begin(&wanted, false) {
            Ok(worker) => {
                worker.join().unwrap();
                None
            }
            Err(error) => Some(error.code),
        };
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(second, Some(ErrorCode::UpdateBusy));
    }
}
