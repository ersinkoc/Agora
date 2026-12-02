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
use std::sync::{Arc, Mutex};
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
/// How long the node waits for the hub's answer to `ReleaseList` or `ReleaseFetch`.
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

/// The release a person's signed decision names (`NodeUpdate`, checked by `Grants::node_update_action`).
#[derive(Debug, Clone)]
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
/// Whether this process runs under a supervisor that restarts into an update ([`SUPERVISOR_ENV`]) and names the program it runs
/// ([`PROGRAM_ENV`]): only then does the node offer [`CAPABILITY`].
pub fn supervised_for_updates() -> bool {
    std::env::var(SUPERVISOR_ENV).is_ok_and(|v| v == SUPERVISOR_UPDATE)
        && std::env::var_os(PROGRAM_ENV).is_some_and(|p| !p.is_empty())
}

/// `<data>/update-failed`: the releases that failed here (`version sha256` per line), never applied again.
pub const FAILED_FILE: &str = "update-failed";
/// `<data>/update-staging`: each update's own private folder, under it; what an earlier update left (a crash) is removed first.
pub const STAGING_DIR: &str = "update-staging";

/// The step that puts a fetched and checked release in place and restarts into it (the supervisor's part, ADR-0019 Amendment A
/// decisions 5 and 6). `Ok` only when it handed over (the process is about to end).
pub trait Apply: Send + Sync {
    fn apply(&self, staged: &Path, target: &release::Target, version: &str) -> Result<(), Error>;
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
        let text = format!(
            "version={}\nsha256={}\nprevious={}\ndata={}\n",
            self.version,
            self.sha256,
            self.previous.display(),
            self.data_dir.display()
        );
        agora_platform::write_private(&run_dir.join(HANDOFF_FILE), text.as_bytes())
    }

    /// The one in `run_dir`, when it is whole.
    pub fn read(run_dir: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(run_dir.join(HANDOFF_FILE)).ok()?;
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
/// program ([`agora_platform::replace_executable`]: Windows moves the running one aside first). Then the node is asked to stop cleanly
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
        if agora_platform::replace_executable(&new, &self.program).is_err() {
            undo();
            return Err(fail());
        }
        (self.stop)();
        Ok(())
    }
}

/// Whether `version` with binary `sha256` failed here before (`<data>/update-failed`).
pub fn failed_before(data_dir: &Path, version: &str, sha256: &str) -> bool {
    std::fs::read_to_string(data_dir.join(FAILED_FILE))
        .unwrap_or_default()
        .lines()
        .any(|l| l.split_whitespace().eq([version, sha256]))
}

/// Records that `version` with binary `sha256` failed here: it is never applied again, by a decision or by policy.
pub fn record_failed(data_dir: &Path, version: &str, sha256: &str) -> std::io::Result<()> {
    if failed_before(data_dir, version, sha256) {
        return Ok(());
    }
    let path = data_dir.join(FAILED_FILE);
    let mut text = std::fs::read_to_string(&path).unwrap_or_default();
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
    } else if failed_before(data_dir, version, sha256) {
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
}

/// Lets the slot go however the update's thread ends.
struct Free(Arc<AtomicBool>);

impl Drop for Free {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl Updates {
    /// This node's updates: its id and grants (the signature check), its data folder, the channel its policy follows. The release key
    /// is `<data>/../release-key` until told otherwise ([`Self::set_key_file`]); the supervisor's support is read from the environment.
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
            supervisor: std::env::var(SUPERVISOR_ENV).is_ok_and(|v| v == SUPERVISOR_UPDATE),
            current: env!("CARGO_PKG_VERSION").to_string(),
            target: agora_protocol::release::this_target().map(|(t, _)| t.to_string()),
            source: Mutex::new(None),
            apply: Mutex::new(None),
            events,
            busy: Arc::default(),
        }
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

    #[cfg(test)]
    fn with_versions(mut self, current: &str, target: &str, supervisor: bool) -> Self {
        self.current = current.into();
        self.target = Some(target.to_string());
        self.supervisor = supervisor;
        self
    }

    /// Says how the update the previous node handed over went (`done` or `put_back`, [`previous_outcome`]), once this node is up on
    /// the machine; the event waits in the buffer until the hub is reached.
    pub fn report_previous(&self) {
        if let Some((version, stage, _by_policy)) = previous_outcome(&self.data_dir, &self.current)
        {
            progress(self.events.as_deref(), &self.node_id, &version, stage, "");
        }
    }

    /// `NodeUpdate`, from the hub or the local socket alike: a person's signed decision ([`crate::grants::Grants::node_update_action`],
    /// the nonce spent), a supervisor that can restart into it, a version newer than this node's, of this node's channel and target,
    /// that never failed here; one at a time. Then fetched and checked on a thread of its own ([`fetch_release`]) and applied; how it
    /// goes is said in `NodeUpdateProgress` events. `Ok` once it started.
    pub fn start(&self, u: &v1::NodeUpdate, now: u64) -> Result<(), Error> {
        self.grants.node_update_action(u, now)?;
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
        let free = Free(Arc::clone(&self.busy));
        let wanted = Wanted::from(u);
        let key_file = self
            .key_file
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let (data_dir, events, node_id) = (
            self.data_dir.clone(),
            self.events.clone(),
            self.node_id.clone(),
        );
        let spawned = std::thread::Builder::new()
            .name("agora-node-update".into())
            .spawn(move || {
                let _free = free;
                let say = |stage: &str, code: &str| {
                    progress(events.as_deref(), &node_id, &wanted.version, stage, code)
                };
                say("downloading", "");
                match fetch_and_apply(
                    source.as_ref(),
                    apply.as_ref(),
                    &key_file,
                    &wanted,
                    &data_dir,
                    &say,
                ) {
                    Ok(()) => {}
                    Err(e) => say("refused", e.code.as_str()),
                }
            });
        spawned
            .map(|_| ())
            .map_err(|_| Error::new(ErrorCode::Internal).with("incident_id", "update.thread"))
    }
}

/// Says how an update goes (`NodeUpdateProgress`, Event 114).
fn progress(
    events: Option<&crate::daemon::EventSink>,
    node_id: &str,
    version: &str,
    stage: &str,
    code: &str,
) {
    if let Some(ev) = events {
        ev.record_bodies(vec![v1::event::Body::NodeUpdateProgress(
            v1::NodeUpdateProgress {
                node_id: node_id.to_string(),
                version: version.to_string(),
                stage: stage.to_string(),
                code: code.to_string(),
                at_ms: crate::grants::now_ms(),
            },
        )]);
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
) -> Result<(), Error> {
    let key = release::pinned_key(key_file)?;
    let staging = fresh_staging(data_dir)?;
    let result = fetch_release(source, &key, wanted, &staging).and_then(|(file, target)| {
        say("restarting", "");
        // Read by the node that starts next, to say whether this release started or was put back.
        record_pending(data_dir, &wanted.version, &target.sha256, false)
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

    #[test]
    fn the_swap_puts_the_release_in_place_keeps_the_previous_and_hands_over() {
        let dir = staging("swap");
        let (program, run, data) = (dir.join("agora"), dir.join("run"), dir.join("data"));
        std::fs::create_dir_all(&run).unwrap();
        std::fs::write(&program, b"old program").unwrap();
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
            let got = fetch_and_apply(&hub, &sees, &home.join("release-key"), &w, &data, &say);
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
            &|_, _| {}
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
}
