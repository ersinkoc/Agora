//! ADR-0019 Amendment A decision 3 (t-601): the releases a hub keeps for its nodes, in `<hub dir>/releases/<version>/` as
//! `agora hub releases add` left them (the published manifest, its signature, every binary it lists, and `added-ms`), the newest
//! [`KEEP_PER_CHANNEL`] of each channel. The owner's command checked each against the release key before keeping it; what is read here
//! is only shown and handed on: every node checks the manifest under its own pin and each binary against its own copy of the entry,
//! whatever the hub says. A folder whose manifest does not name its own version and channel is left out. Beside them, `known/` holds the
//! manifests the hub's own check found (Amendment C, [`KNOWN_DIR`]); its name is not a version, so it is never listed as a kept release.

use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use agora_protocol::release::{
    channel_of, order, version_shape, AGENT_LIST_2_FILE, AGENT_LIST_FILE, MANIFEST_FILE,
    MAX_MANIFEST_BYTES, RULES_LIST_FILE,
};
use agora_protocol::v1;
use agora_protocol::{Error, ErrorCode};

use crate::router::PreviewLink;

/// How a kept release's file is opened: `rel` (the version's folder, then the file) beneath the releases folder `dir`. The hub's
/// command passes `agora_platform::open_read_beneath_no_follow`, which follows no link at any component of `rel` (a junction too, on
/// Windows); this crate has no platform code of its own.
pub type Opener = fn(&Path, &Path) -> std::io::Result<std::fs::File>;

/// The folder of the releases, in the hub's folder.
pub const DIR: &str = "releases";
/// How many releases of each channel are kept.
pub const KEEP_PER_CHANNEL: usize = 3;
/// The file that says when a release was added (milliseconds), beside its manifest.
pub const ADDED_FILE: &str = "added-ms";

/// `<hub dir>/releases`.
pub fn dir_in(hub: &Path) -> PathBuf {
    hub.join(DIR)
}

/// The versions kept in `dir`, older first: folders (never a link) named as a release version.
pub fn kept(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|v| version_shape(v))
        .collect();
    out.sort_by(|a, b| order(a, b));
    out
}

/// Removes staging folders a keep left behind once they are older than [`KEEP_WAIT`], so one still running is never swept. `now`
/// is passed in so the age rule is tested without moving file times.
fn sweep_staging(dir: &Path, now: SystemTime) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if !e.file_name().to_string_lossy().starts_with("agora-update-")
            || !e.file_type().is_ok_and(|t| t.is_dir())
        {
            continue;
        }
        let old = e
            .metadata()
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|at| now.duration_since(at).ok())
            .is_some_and(|age| age >= KEEP_WAIT);
        if old {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// Keeps the newest [`KEEP_PER_CHANNEL`] of each channel in `dir`; the older ones are removed. A staging folder a keep left behind
/// (a stop, a crash) is removed once it is older than [`KEEP_WAIT`], so one still running is never swept.
pub fn prune(dir: &Path) {
    sweep_staging(dir, SystemTime::now());
    for channel in ["stable", "preview"] {
        let of: Vec<String> = kept(dir)
            .into_iter()
            .filter(|v| channel_of(v) == channel)
            .collect();
        for old in of.iter().take(of.len().saturating_sub(KEEP_PER_CHANNEL)) {
            let _ = std::fs::remove_dir_all(dir.join(old));
        }
    }
}

/// At most `max` bytes of `rel` beneath `dir`; `None` when it is longer or cannot be read, and when it is not a regular file of its
/// own: a link is never followed (looked at without following it first, then opened with `open`, which in a running hub follows no
/// link at any component of `rel`, so a file or folder swapped for a link in between is not followed either) and the opened handle
/// must itself be a regular file, so a FIFO is never waited on.
fn read_bounded(dir: &Path, rel: &Path, max: usize, open: Opener) -> Option<Vec<u8>> {
    if !std::fs::symlink_metadata(dir.join(rel))
        .ok()?
        .file_type()
        .is_file()
    {
        return None;
    }
    let file = open(dir, rel).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut out = Vec::new();
    file.take(u64::try_from(max).ok()?.saturating_add(1))
        .read_to_end(&mut out)
        .ok()?;
    (out.len() <= max).then_some(out)
}

/// The targets a manifest lists, when it names `version` and its channel; read only to show and hand on (the node checks it whole).
fn targets_of(manifest: &[u8], version: &str) -> Option<Vec<v1::ReleaseTarget>> {
    let m: serde_json::Value = serde_json::from_slice(manifest).ok()?;
    if m.get("version")?.as_str()? != version || m.get("channel")?.as_str()? != channel_of(version)
    {
        return None;
    }
    m.get("targets")?
        .as_array()?
        .iter()
        .map(|t| {
            Some(v1::ReleaseTarget {
                target: t.get("target")?.as_str()?.to_string(),
                file: t.get("file")?.as_str()?.to_string(),
                size: t.get("size")?.as_u64()?,
                sha256: t.get("sha256")?.as_str()?.to_string(),
            })
        })
        .collect()
}

/// The kept release `version`, as `ReleaseList` hands it on, its files opened with `open` ([`read_bounded`]); `None` when it is not
/// kept whole.
pub fn entry(dir: &Path, version: &str, open: Opener) -> Option<v1::ReleaseEntry> {
    if !version_shape(version) {
        return None;
    }
    let at = dir.join(version);
    // The release's own folder, never a link, as [`kept`] lists them (a node names the version it fetches, which skips `kept`). The
    // folders above it are not checked at the open: see the follow-up on intermediate links.
    if !std::fs::symlink_metadata(&at).ok()?.is_dir() {
        return None;
    }
    let manifest = read_bounded(
        dir,
        &Path::new(version).join(MANIFEST_FILE),
        MAX_MANIFEST_BYTES,
        open,
    )?;
    let sig = read_bounded(
        dir,
        &Path::new(version).join(format!("{MANIFEST_FILE}.sig")),
        agora_protocol::sshsig::MAX_SIGNATURE_TEXT,
        open,
    )?;
    let manifest_sig = String::from_utf8(sig).ok()?;
    let targets = targets_of(&manifest, version)?;
    let published_ms = serde_json::from_slice::<serde_json::Value>(&manifest)
        .ok()?
        .get("published_ms")?
        .as_u64()?;
    let added_ms = read_bounded(dir, &Path::new(version).join(ADDED_FILE), 32, open)
        .and_then(|b| String::from_utf8(b).ok())
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0);
    Some(v1::ReleaseEntry {
        version: version.to_string(),
        channel: channel_of(version).to_string(),
        published_ms,
        added_ms,
        targets,
        manifest,
        manifest_sig,
        ..Default::default()
    })
}

/// The releases kept in `dir`, newest first, of `channel` (`""`: every channel), their files opened with `open`.
pub fn list(dir: &Path, channel: &str, open: Opener) -> Vec<v1::ReleaseEntry> {
    kept(dir)
        .iter()
        .rev()
        .filter(|v| channel.is_empty() || channel_of(v) == channel)
        .filter_map(|v| entry(dir, v, open))
        .collect()
}

/// The most of a first-party agent list a hub hands on (the node's own cap, `agent_packages::MAX_LIST_BYTES`).
const MAX_AGENT_LIST_BYTES: usize = 1 << 20;
/// The most a node's `ReleaseListResult` with an agent list may encode to: a frame's payload, less room for the response around it.
pub const NODE_ANSWER_BUDGET: usize = agora_protocol::frame::DEFAULT_MAX_PAYLOAD - 64 * 1024;

/// The most of a detection-rule list a hub hands on (the node's own cap, `rules_update::MAX_RULES_LIST_BYTES`).
const MAX_RULES_LIST_BYTES: usize = 256 * 1024;

/// A signed file `name` and its `.sig` as `agora hub releases add` kept them for the release `version` in `dir`: both regular files
/// of their own (never reached through a link), the file at most `max` bytes and the signature text UTF-8; `None` when either is
/// missing or not so.
fn kept_signed_pair(
    dir: &Path,
    version: &str,
    name: &str,
    max: usize,
    open: Opener,
) -> Option<(Vec<u8>, String)> {
    let at = Path::new(version);
    let payload = read_bounded(dir, &at.join(name), max, open)?;
    let sig = read_bounded(
        dir,
        &at.join(format!("{name}.sig")),
        agora_protocol::sshsig::MAX_SIGNATURE_TEXT,
        open,
    )
    .and_then(|b| String::from_utf8(b).ok())?;
    Some((payload, sig))
}

/// How large a node's answer with `releases` encodes to.
fn node_answer_size(releases: &[v1::ReleaseEntry]) -> usize {
    use prost::Message;
    v1::ReleaseListResult {
        releases: releases.to_vec(),
        hub_version: env!("CARGO_PKG_VERSION").to_string(),
        available: Vec::new(),
    }
    .encoded_len()
}

/// ADR-0142 Amendment B and ADR-0117 Amendment A (S4): the releases kept in `dir` for a node of `channel` ([`list`]), with the
/// first-party agent list (`agora-agent-list.json` and its `.sig`) on the newest entry that has one, and the signed detection-rule list
/// (`agora-detection-rules.json` and its `.sig`) on the newest entry that has one, as `agora hub releases add` kept them. Each is left
/// out when the answer with it would encode to more than [`NODE_ANSWER_BUDGET`], so a list never costs a node its releases; the agent
/// list takes the room first, then the rule list. The node then gets them from `agora update`. Only handed on: the node checks each
/// under its own pin and record, and takes the rule list only under its own `manifests.updates`.
pub fn list_for_node(dir: &Path, channel: &str, open: Opener) -> Vec<v1::ReleaseEntry> {
    let mut all = list(dir, channel, open);
    let newest_with = |all: &[v1::ReleaseEntry], name: &str| {
        all.iter()
            .position(|e| dir.join(&e.version).join(name).is_file())
    };
    if let Some(i) = newest_with(&all, AGENT_LIST_FILE) {
        if let Some((payload, sig)) = kept_signed_pair(
            dir,
            &all[i].version,
            AGENT_LIST_FILE,
            MAX_AGENT_LIST_BYTES,
            open,
        ) {
            all[i].agent_list = payload;
            all[i].agent_list_sig = sig;
            if node_answer_size(&all) > NODE_ANSWER_BUDGET {
                all[i].agent_list = Vec::new();
                all[i].agent_list_sig = String::new();
            }
        }
    }
    // ADR-0142 Amendment C: the second list after the first and before the rule list, under the same rule.
    if let Some(i) = newest_with(&all, AGENT_LIST_2_FILE) {
        if let Some((payload, sig)) = kept_signed_pair(
            dir,
            &all[i].version,
            AGENT_LIST_2_FILE,
            MAX_AGENT_LIST_BYTES,
            open,
        ) {
            all[i].agent_list_2 = payload;
            all[i].agent_list_2_sig = sig;
            if node_answer_size(&all) > NODE_ANSWER_BUDGET {
                all[i].agent_list_2 = Vec::new();
                all[i].agent_list_2_sig = String::new();
            }
        }
    }
    if let Some(i) = newest_with(&all, RULES_LIST_FILE) {
        if let Some((payload, sig)) = kept_signed_pair(
            dir,
            &all[i].version,
            RULES_LIST_FILE,
            MAX_RULES_LIST_BYTES,
            open,
        ) {
            all[i].detection_rules = payload;
            all[i].detection_rules_sig = sig;
            if node_answer_size(&all) > NODE_ANSWER_BUDGET {
                all[i].detection_rules = Vec::new();
                all[i].detection_rules_sig = String::new();
            }
        }
    }
    all
}

// ---- ReleaseFetch -------------------------------------------------------------------------------------------------------

/// The largest `RELEASE_DATA` payload (as a preview's default chunk).
pub const CHUNK: usize = 16 * 1024;
/// How much of the binary is read from disk at a time, at most (and never more than the node's credit allows).
pub const READ_AHEAD: u64 = 256 * 1024;
/// A stream the node grants no credit for this long, once it granted its first, is ended (`PREVIEW_CLOSE_REASON_EXPIRED`).
pub const IDLE: Duration = Duration::from_secs(60);
/// How long the hub waits for a node's first credit on a release stream before it ends it (`EXPIRED`, nothing sent) and gives the node's
/// place back. Coupled with the node's wait for the hub's answer (`agora_node::updates::ANSWER_WAIT`, 30 s): it must not be longer, or a
/// node that gave up on its `ReleaseFetch` has no stream to grant on and its place stays taken, so its retry gets `update.busy` (t-633
/// O2; `crates/agora/tests/release_waits.rs` checks the two).
pub const FIRST_CREDIT: Duration = Duration::from_secs(30);
/// One binary is on the link this long at most.
pub const MAX_STREAM: Duration = Duration::from_secs(30 * 60);
/// Release streams the hub keeps open at once, every node together (each node one at a time).
pub const MAX_FETCHING: usize = 8;

/// The nodes with a release stream open; one each, [`MAX_FETCHING`] together.
#[derive(Debug, Default)]
pub struct Fetching(Mutex<HashSet<String>>);

/// A node's place in [`Fetching`], given back when its stream ends however it ends.
#[derive(Debug)]
pub struct FetchSlot {
    of: Arc<Fetching>,
    node: String,
}

impl Fetching {
    /// A place for `node`, unless it already streams a binary (`update.busy`) or the hub streams [`MAX_FETCHING`]
    /// (`node.resource_limit`).
    pub fn begin(self: &Arc<Self>, node: &str) -> Result<FetchSlot, Error> {
        let mut g = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if g.contains(node) {
            return Err(Error::new(ErrorCode::UpdateBusy));
        }
        if g.len() >= MAX_FETCHING {
            return Err(Error::new(ErrorCode::NodeResourceLimit)
                .with("resource", "release_streams")
                .with("limit", MAX_FETCHING as i64));
        }
        g.insert(node.to_string());
        Ok(FetchSlot {
            of: Arc::clone(self),
            node: node.to_string(),
        })
    }
}

impl Drop for FetchSlot {
    fn drop(&mut self) {
        self.of
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.node);
    }
}

/// The kept binary of `target` in release `version` (its path beneath `dir`), and its entry: a plain file (never a link) of exactly
/// the entry's size, named as the release workflow names it. `update.not_available` when the hub keeps no such release or its file is
/// not whole; `update.manifest` (`field`) when the release has no such target. The release's own files are opened with `open`.
pub fn file_for(
    dir: &Path,
    version: &str,
    target: &str,
    open: Opener,
) -> Result<(PathBuf, v1::ReleaseTarget), Error> {
    let not_available = || Error::new(ErrorCode::UpdateNotAvailable).with("version", version);
    if !version_shape(version) {
        return Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "version"));
    }
    let entry = entry(dir, version, open).ok_or_else(not_available)?;
    let t = entry
        .targets
        .into_iter()
        .find(|t| t.target == target)
        .ok_or_else(|| Error::new(ErrorCode::UpdateManifest).with("field", "target"))?;
    let plain = !t.target.is_empty()
        && t.target
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    if !plain || (t.file != format!("agora-{target}") && t.file != format!("agora-{target}.exe")) {
        return Err(Error::new(ErrorCode::UpdateManifest).with("field", "file"));
    }
    let rel = Path::new(version).join(&t.file);
    match std::fs::symlink_metadata(dir.join(&rel)) {
        Ok(m) if m.is_file() && m.len() == t.size => Ok((rel, t)),
        _ => Err(not_available()),
    }
}

/// Up to `want` bytes of `file` (fewer only at its end), off the async threads.
async fn read_some(file: std::fs::File, want: usize) -> Option<(std::fs::File, Vec<u8>)> {
    tokio::task::spawn_blocking(move || {
        let mut file = file;
        let mut buf = vec![0u8; want];
        let mut n = 0;
        while n < want {
            match file.read(&mut buf[n..]) {
                Ok(0) => break,
                Ok(k) => n += k,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => return None,
            }
        }
        buf.truncate(n);
        Some((file, buf))
    })
    .await
    .ok()
    .flatten()
}

/// Sends the `size` bytes of `file` on `link` as the node's credit allows: nothing before its first `RELEASE_CREDIT`, then
/// `RELEASE_DATA` frames of at most [`CHUNK`] on the link's low-priority queue (a full queue makes this wait: back-pressure), and
/// `RELEASE_END` with the bytes sent (`bytes_from_target`) and why it ended: `CLOSED` when all went, `EXPIRED` when the node granted
/// nothing for `first_credit` ([`FIRST_CREDIT`]) from the start or for `idle` ([`IDLE`]) after its first credit, or the stream ran
/// [`MAX_STREAM`], `TARGET_GONE` when the file could not be read whole. A node's `RELEASE_END`
/// or the stream's close ends it before the next read (at most one read, [`READ_AHEAD`], was on its way); [`MAX_STREAM`] is checked
/// between reads, so a link that stops taking frames but stays open holds the node's place until it drops. The bytes never pass through the event store.
/// `file` is the binary as [`begin_fetch`] opened it with the hub's opener (a file or folder swapped for a link after [`file_for`]
/// looked is not followed: the platform's no-follow walk in a running hub). It is sent only when it opened and is a regular file,
/// so a FIFO is not waited on; otherwise the end is `TARGET_GONE`.
pub async fn send_binary(
    mut link: PreviewLink,
    file: std::io::Result<std::fs::File>,
    size: u64,
    slot: FetchSlot,
    first_credit: Duration,
    idle: Duration,
) {
    use agora_protocol::frame::kinds::{RELEASE_CREDIT, RELEASE_DATA, RELEASE_END};
    use prost::Message;
    use v1::PreviewCloseReason as Why;
    let _slot = slot;
    let started = tokio::time::Instant::now();
    let mut credit: u64 = 0;
    // The node's first credit: until it comes the wait is `first_credit`, after it `idle`.
    let mut granted = false;
    let mut sent: u64 = 0;
    let mut why = Why::Closed;
    let mut ended_by_node = false;
    let mut file = match file {
        Ok(f) if f.metadata().is_ok_and(|m| m.is_file()) => Some(f),
        _ => {
            why = Why::TargetGone;
            None
        }
    };
    // Nothing goes before the node's first credit, an end included: until then the node may not hold the stream yet (it takes it
    // after the answer), so an early end would be lost. The loop below waits for it; a file that could not be opened waits here.
    if file.is_none() {
        match tokio::time::timeout(first_credit, link.recv()).await {
            Ok(Some(f)) if f.kind == RELEASE_END => ended_by_node = true,
            Ok(None) => ended_by_node = true,
            Ok(Some(_)) => {}
            Err(_) => why = Why::Expired,
        }
    }
    'stream: while sent < size && !ended_by_node {
        // What the node sent meanwhile, without waiting: more credit, or its end (then nothing more goes, even within the credit
        // already granted; at most one read's worth was on its way).
        loop {
            match link.try_recv() {
                Ok(None) => break,
                Ok(Some(f)) if f.kind == RELEASE_CREDIT => {
                    if let Ok(c) = v1::PreviewCredit::decode(f.payload.as_slice()) {
                        credit = credit.saturating_add(u64::from(c.bytes));
                        granted = true;
                    }
                }
                Ok(Some(f)) if f.kind == RELEASE_END => {
                    ended_by_node = true;
                    break 'stream;
                }
                Ok(Some(_)) => {}
                Err(()) => {
                    ended_by_node = true;
                    break 'stream;
                }
            }
        }
        let Some(open) = file.take() else { break };
        if started.elapsed() >= MAX_STREAM {
            why = Why::Expired;
            break;
        }
        if credit > 0 {
            let want = credit.min(size - sent).min(READ_AHEAD);
            let Some((f, buf)) = read_some(open, usize::try_from(want).unwrap_or(CHUNK)).await
            else {
                why = Why::TargetGone;
                break;
            };
            if buf.is_empty() {
                why = Why::TargetGone;
                break;
            }
            for part in buf.chunks(CHUNK) {
                if !link.send(RELEASE_DATA, part.to_vec()).await {
                    ended_by_node = true;
                    break 'stream;
                }
            }
            sent += buf.len() as u64;
            credit -= buf.len() as u64;
            file = Some(f);
            continue;
        }
        file = Some(open);
        let wait = if granted { idle } else { first_credit }
            .min(MAX_STREAM.saturating_sub(started.elapsed()));
        match tokio::time::timeout(wait, link.recv()).await {
            Err(_) => {
                why = Why::Expired;
                break;
            }
            Ok(None) => {
                ended_by_node = true;
                break;
            }
            Ok(Some(f)) if f.kind == RELEASE_CREDIT => {
                if let Ok(c) = v1::PreviewCredit::decode(f.payload.as_slice()) {
                    credit = credit.saturating_add(u64::from(c.bytes));
                    granted = true;
                }
            }
            Ok(Some(f)) if f.kind == RELEASE_END => {
                ended_by_node = true;
                break;
            }
            Ok(Some(_)) => {}
        }
    }
    if !ended_by_node {
        let end = v1::PreviewEnd {
            reason: why as i32,
            bytes_to_target: 0,
            bytes_from_target: sent,
        };
        let _ = link.send(RELEASE_END, end.encode_to_vec()).await;
    }
    drop(link);
}

/// A node's `ReleaseFetch`: the kept binary of its target, on a dynamic stream of its link opened for it, answered with that stream,
/// the size and the SHA-256 of the entry (the node checks the bytes against its own copy of the manifest). Refused with
/// `protocol.capability_missing` when the hub keeps no releases, and as [`file_for`] and [`Fetching::begin`] say.
pub fn begin_fetch(
    hub: &crate::hub::Hub,
    node: &str,
    f: &v1::ReleaseFetch,
) -> Result<v1::ReleaseFetchResult, Error> {
    let (dir, open) = hub.kept_releases().ok_or_else(|| {
        Error::new(ErrorCode::ProtocolCapabilityMissing)
            .with("capability", agora_protocol::handshake::HUB_RELEASES_V1)
    })?;
    let (rel, t) = file_for(dir, &f.version, &f.target, open)?;
    let slot = hub.release_fetches().begin(node)?;
    let link = hub.router().open_release_stream(node)?;
    let result = v1::ReleaseFetchResult {
        stream: link.stream(),
        size: t.size,
        sha256: t.sha256,
    };
    // Opened here, once: `send_binary` reads only this handle.
    let file = open(dir, &rel);
    tokio::spawn(send_binary(link, file, t.size, slot, FIRST_CREDIT, IDLE));
    Ok(result)
}

/// ADR-0019 Amendment C, C1 (t-5509): the releases the hub knows of from its own check of the release host, in
/// `<hub dir>/releases/known/<version>/` (the published manifest and its signature only, verified under the hub's pin; never a program),
/// the newest of each channel. The name is not a version, so [`kept`] never lists it as a kept release.
pub const KNOWN_DIR: &str = "known";

/// `<hub dir>/releases/known`.
pub fn known_dir(dir: &Path) -> PathBuf {
    dir.join(KNOWN_DIR)
}

/// Keeps the newest known release of each channel in `known`; the older ones are removed.
pub fn prune_known(known: &Path) {
    for channel in ["stable", "preview"] {
        let of: Vec<String> = kept(known)
            .into_iter()
            .filter(|v| channel_of(v) == channel)
            .collect();
        for old in of.iter().take(of.len().saturating_sub(1)) {
            let _ = std::fs::remove_dir_all(known.join(old));
        }
    }
}

/// ADR-0019 Amendment C, C2: `ReleaseListResult.available`, the known releases newer than every release kept of their channel and newer
/// than `hub_version` (the hub's own), newest first, one per channel, of `channel` (`""`: every channel); their files opened with `open`
/// as the kept ones are. The second bound is the replay guard: a signature binds the manifest's bytes, not that it is the newest, so a
/// release host could serve an older signed manifest as the latest; on a hub that keeps none it would otherwise be offered.
pub fn available(
    dir: &Path,
    channel: &str,
    hub_version: &str,
    open: Opener,
) -> Vec<v1::ReleaseEntry> {
    let kept_now = kept(dir);
    let known = known_dir(dir);
    let mut out: Vec<v1::ReleaseEntry> = Vec::new();
    for v in kept(&known).iter().rev() {
        let of = channel_of(v);
        if !(channel.is_empty() || of == channel) || out.iter().any(|e| e.channel == of) {
            continue;
        }
        let newer = agora_protocol::release::newer(v, hub_version)
            && kept_now
                .iter()
                .filter(|k| channel_of(k) == of)
                .all(|k| order(v, k) == std::cmp::Ordering::Greater);
        if newer {
            out.extend(entry(&known, v, open));
        }
    }
    out
}

/// ADR-0019 Amendment C, C3 step 1 (t-5509): keeps the known release `version` as `agora hub releases add` does (its manifest fetched and
/// checked again, every program downloaded and checked against it, then put in place in one rename). It blocks; its error is a protocol
/// error only, with no person's words (a URL or curl's own reason stays out of the answer).
pub type Keeper = Arc<dyn Fn(&str) -> Result<(), Error> + Send + Sync>;

/// ADR-0019 Amendment C, C3 step 3 (t-5509): checks that the program on the hub's machine is a kept, verified release newer than the
/// hub and readies its restart into it (the hub's command passes it only under `agora supervise hub`, which restarts into it and puts the
/// previous program back). The version it restarts into, or a protocol error only (`update.hub_not_newer`). It blocks: it reads the
/// program whole.
pub type Restarter = Arc<dyn Fn() -> Result<String, Error> + Send + Sync>;

/// The longest the owner's `HubRestart` waits for [`Restarter`]'s check before it is answered `internal`.
pub const RESTART_CHECK_WAIT: Duration = Duration::from_secs(60);

/// The longest a keep may take before the owner is answered (`update.feed_unreachable`, `status` `timeout`); its download still ends on
/// its own time (each file is bounded by `curl`'s), and no other keep starts until it has.
pub const KEEP_WAIT: Duration = Duration::from_secs(45 * 60);

/// ADR-0019 Amendment C, C1: how often the owner's `ReleaseList` may start a check of its own ("Check now"): at most once in 10 minutes.
pub const REFRESH_AFTER_MS: u64 = 10 * 60 * 1000;

/// ADR-0019 Amendment C, C1: the hub's own check of the release host, as the hub sees it. The check runs in the hub's command
/// (`agora hub run`), which turns this on when it starts it; the owner's `ReleaseList` wakes it when the last check (or the last ask)
/// is older than [`REFRESH_AFTER_MS`].
#[derive(Default)]
pub struct Check {
    on: std::sync::atomic::AtomicBool,
    /// When the last check ended, or the last ask woke it (milliseconds); 0: never.
    last_ms: std::sync::atomic::AtomicU64,
    wake: tokio::sync::Notify,
}

impl Check {
    /// The hub's command runs a check (until then [`Check::ask`] wakes nothing).
    pub fn enable(&self) {
        self.on.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    /// What the checker waits on, beside its own schedule.
    pub fn woken(&self) -> &tokio::sync::Notify {
        &self.wake
    }

    /// A check ended at `at_ms`.
    pub fn checked(&self, at_ms: u64) {
        self.last_ms
            .store(at_ms, std::sync::atomic::Ordering::Relaxed);
    }

    /// The owner looked at the releases at `now_ms`: wakes the check when it runs and its last check or ask is older than
    /// [`REFRESH_AFTER_MS`]. Whether it did.
    pub fn ask(&self, now_ms: u64) -> bool {
        use std::sync::atomic::Ordering;
        if !self.on.load(Ordering::Relaxed) {
            return false;
        }
        let last = self.last_ms.load(Ordering::Relaxed);
        if last != 0 && now_ms.saturating_sub(last) < REFRESH_AFTER_MS {
            return false;
        }
        // One ask per window, however many windows look at once.
        if self
            .last_ms
            .compare_exchange(last, now_ms, Ordering::Relaxed, Ordering::Relaxed)
            .is_err()
        {
            return false;
        }
        self.wake.notify_one();
        true
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// A plain open (it follows a link): the look before it is all that refuses one here.
    const PLAIN: Opener = |dir, rel| std::fs::File::open(dir.join(rel));

    fn manifest(version: &str, channel: &str) -> String {
        format!(
            "{{\"format\":1,\"version\":\"{version}\",\"channel\":\"{channel}\",\"published_ms\":7,\"targets\":[{{\"target\":\"x86_64-unknown-linux-gnu\",\"file\":\"agora-x86_64-unknown-linux-gnu\",\"size\":3,\"sha256\":\"{}\"}}]}}\n",
            "a".repeat(64)
        )
    }

    fn keep(dir: &Path, version: &str, text: &str) {
        let at = dir.join(version);
        std::fs::create_dir_all(&at).unwrap();
        std::fs::write(at.join(MANIFEST_FILE), text).unwrap();
        std::fs::write(
            at.join(format!("{MANIFEST_FILE}.sig")),
            "-----BEGIN SSH SIGNATURE-----\n",
        )
        .unwrap();
        std::fs::write(at.join(ADDED_FILE), "42").unwrap();
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("agora-hub-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// t-5509: a crash or stop between making a staging folder and renaming it into the version folder leaves it behind. Only one
    /// older than `KEEP_WAIT` may be swept; a keep that is still running must not lose its download.
    #[cfg(unix)]
    #[test]
    fn stale_staging_folders_are_swept_but_fresh_ones_are_not() {
        use std::fs::FileTimes;

        let dir = temp("releases-staging");
        let stale = dir.join("agora-update-0123456789abcdef");
        let fresh = dir.join("agora-update-abcdef0123456789");
        for at in [&stale, &fresh] {
            std::fs::create_dir_all(at).unwrap();
            std::fs::write(at.join("partial"), b"downloaded part").unwrap();
        }
        let older = SystemTime::now()
            .checked_sub(KEEP_WAIT + Duration::from_secs(60))
            .unwrap();
        std::fs::File::open(&stale)
            .unwrap()
            .set_times(FileTimes::new().set_modified(older))
            .unwrap();

        prune(&dir);

        assert!(!stale.exists(), "the stale staging folder was not swept");
        assert!(fresh.exists(), "a staging folder still in use was swept");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_kept_releases_are_listed_newest_first_by_channel() {
        let dir = temp("releases-list");
        for v in ["0.3.50", "0.3.51", "0.3.52-preview.1"] {
            keep(&dir, v, &manifest(v, channel_of(v)));
        }
        // Left out: a manifest of another version, one of the wrong channel, a folder without a signature, a staging folder.
        keep(&dir, "0.3.49", &manifest("0.3.48", "stable"));
        keep(&dir, "0.3.47", &manifest("0.3.47", "preview"));
        std::fs::create_dir_all(dir.join("0.3.46")).unwrap();
        std::fs::write(
            dir.join("0.3.46").join(MANIFEST_FILE),
            manifest("0.3.46", "stable"),
        )
        .unwrap();
        keep(&dir, "agora-update-0123", &manifest("0.3.53", "stable"));
        let all: Vec<String> = list(&dir, "", PLAIN)
            .into_iter()
            .map(|e| e.version)
            .collect();
        assert_eq!(all, ["0.3.52-preview.1", "0.3.51", "0.3.50"]);
        let stable = list(&dir, "stable", PLAIN);
        assert_eq!(stable.len(), 2);
        let e = &stable[0];
        assert_eq!(
            (
                e.version.as_str(),
                e.channel.as_str(),
                e.published_ms,
                e.added_ms
            ),
            ("0.3.51", "stable", 7, 42)
        );
        assert_eq!(e.targets.len(), 1);
        assert_eq!(e.targets[0].size, 3);
        assert_eq!(e.manifest, manifest("0.3.51", "stable").into_bytes());
        assert!(e.manifest_sig.starts_with("-----BEGIN SSH SIGNATURE-----"));
        assert_eq!(list(&dir, "preview", PLAIN).len(), 1);
        // No folder at all: nothing kept.
        assert!(list(&dir.join("none"), "", PLAIN).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0142 Amendment B: a node's answer carries the first-party agent list on the newest entry that has one, never the window's,
    /// and leaves it out when it would not fit a frame (the releases always go).
    #[test]
    fn a_nodes_answer_carries_the_newest_agent_list_when_it_fits() {
        let dir = temp("releases-agent-list");
        for v in ["0.3.50", "0.3.51", "0.3.52"] {
            keep(&dir, v, &manifest(v, "stable"));
        }
        let put = |v: &str, payload: &[u8], sig: Option<&str>| {
            std::fs::write(dir.join(v).join(AGENT_LIST_FILE), payload).unwrap();
            if let Some(sig) = sig {
                std::fs::write(dir.join(v).join(format!("{AGENT_LIST_FILE}.sig")), sig).unwrap();
            }
        };
        // No release has one: nothing carried.
        assert!(list_for_node(&dir, "stable", PLAIN)
            .iter()
            .all(|e| e.agent_list.is_empty() && e.agent_list_sig.is_empty()));
        // 0.3.52 has a list without its signature, 0.3.51 a whole one, 0.3.50 an older one: the newest with a list is 0.3.52, which is
        // not whole, so nothing is carried (never an older list in its place).
        put("0.3.52", b"{\"v\":52}", None);
        put("0.3.51", b"{\"v\":51}", Some("SIG51"));
        put("0.3.50", b"{\"v\":50}", Some("SIG50"));
        let got = list_for_node(&dir, "stable", PLAIN);
        assert_eq!(got.len(), 3);
        assert!(got.iter().all(|e| e.agent_list.is_empty()));
        // Whole on the newest: carried there only.
        put("0.3.52", b"{\"v\":52}", Some("SIG52"));
        let got = list_for_node(&dir, "stable", PLAIN);
        assert_eq!(
            (got[0].agent_list.as_slice(), got[0].agent_list_sig.as_str()),
            (&b"{\"v\":52}"[..], "SIG52")
        );
        assert!(got[1..].iter().all(|e| e.agent_list.is_empty()));
        // The window's list never carries it.
        assert!(list(&dir, "", PLAIN)
            .iter()
            .all(|e| e.agent_list.is_empty()));
        // A list that is a link (to a file the hub's folder does not hold) is never read: nothing carried.
        #[cfg(unix)]
        {
            let elsewhere = dir.join("elsewhere.json");
            std::fs::write(&elsewhere, b"{\"v\":0}").unwrap();
            std::fs::remove_file(dir.join("0.3.52").join(AGENT_LIST_FILE)).unwrap();
            std::os::unix::fs::symlink(&elsewhere, dir.join("0.3.52").join(AGENT_LIST_FILE))
                .unwrap();
            assert!(list_for_node(&dir, "stable", PLAIN)
                .iter()
                .all(|e| e.agent_list.is_empty()));
            std::fs::remove_file(dir.join("0.3.52").join(AGENT_LIST_FILE)).unwrap();
        }
        // Too large for a frame with the rest of the answer: left out, the releases still listed.
        put("0.3.52", &vec![b' '; NODE_ANSWER_BUDGET], Some("SIG52"));
        let got = list_for_node(&dir, "stable", PLAIN);
        assert_eq!(got.len(), 3);
        assert!(got.iter().all(|e| e.agent_list.is_empty()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0117 Amendment A step S4: a node's answer carries the signed detection-rule list on the newest entry that has one (which
    /// need not be the agent list's), never the window's, never through a link, and only in the room the agent list leaves.
    /// ADR-0142 Amendment C: the second agent list rides on its own newest entry, to a node only, after the first and before the rule
    /// list: the first keeps its room, and the second is left out (never the releases) when the answer would grow too large.
    #[test]
    fn a_nodes_answer_carries_the_second_list_after_the_first_and_before_the_rules() {
        let dir = temp("releases-agent-list-2");
        for v in ["0.3.70", "0.3.71"] {
            keep(&dir, v, &manifest(v, "stable"));
        }
        let put = |v: &str, name: &str, payload: &[u8], sig: &str| {
            std::fs::write(dir.join(v).join(name), payload).unwrap();
            std::fs::write(dir.join(v).join(format!("{name}.sig")), sig).unwrap();
        };
        let second = |got: &[v1::ReleaseEntry]| -> Vec<(String, Vec<u8>, String)> {
            got.iter()
                .filter(|e| !e.agent_list_2.is_empty() || !e.agent_list_2_sig.is_empty())
                .map(|e| {
                    (
                        e.version.clone(),
                        e.agent_list_2.clone(),
                        e.agent_list_2_sig.clone(),
                    )
                })
                .collect()
        };
        assert!(second(&list_for_node(&dir, "stable", PLAIN)).is_empty());
        put("0.3.70", AGENT_LIST_2_FILE, b"{\"b\":70}", "BSIG70");
        put("0.3.71", AGENT_LIST_FILE, b"{\"a\":71}", "ASIG71");
        let got = list_for_node(&dir, "stable", PLAIN);
        assert_eq!(
            second(&got),
            [(
                "0.3.70".to_string(),
                b"{\"b\":70}".to_vec(),
                "BSIG70".to_string()
            )]
        );
        assert_eq!(got[0].agent_list, b"{\"a\":71}");
        // Never in the window's list.
        assert!(second(&list(&dir, "", PLAIN)).is_empty());
        // Room: the first list fits, the second would not beside it: the first stays and the second is left out; the rules after it
        // too.
        put("0.3.71", AGENT_LIST_FILE, &vec![b' '; 800 * 1024], "ASIG71");
        put(
            "0.3.71",
            AGENT_LIST_2_FILE,
            &vec![b' '; 300 * 1024],
            "BSIG71",
        );
        put("0.3.71", RULES_LIST_FILE, b"{\"r\":71}", "RSIG71");
        let got = list_for_node(&dir, "stable", PLAIN);
        assert_eq!(got[0].agent_list.len(), 800 * 1024);
        assert!(second(&got).is_empty());
        assert!(node_answer_size(&got) <= NODE_ANSWER_BUDGET);
        // A smaller second list fits, and goes before the rule list.
        put(
            "0.3.71",
            AGENT_LIST_2_FILE,
            &vec![b' '; 100 * 1024],
            "BSIG71",
        );
        let got = list_for_node(&dir, "stable", PLAIN);
        assert_eq!(got[0].agent_list_2.len(), 100 * 1024);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_nodes_answer_carries_the_newest_rule_list_after_the_agent_list() {
        let dir = temp("releases-rules-list");
        for v in ["0.3.57", "0.3.58", "0.3.59"] {
            keep(&dir, v, &manifest(v, "stable"));
        }
        let put = |v: &str, name: &str, payload: &[u8], sig: Option<&str>| {
            std::fs::write(dir.join(v).join(name), payload).unwrap();
            let sig_file = dir.join(v).join(format!("{name}.sig"));
            match sig {
                Some(sig) => std::fs::write(sig_file, sig).unwrap(),
                None => {
                    let _ = std::fs::remove_file(sig_file);
                }
            }
        };
        let rules = |got: &[v1::ReleaseEntry]| -> Vec<(String, Vec<u8>, String)> {
            got.iter()
                .filter(|e| !e.detection_rules.is_empty() || !e.detection_rules_sig.is_empty())
                .map(|e| {
                    (
                        e.version.clone(),
                        e.detection_rules.clone(),
                        e.detection_rules_sig.clone(),
                    )
                })
                .collect()
        };
        // No release has one: nothing carried.
        assert!(rules(&list_for_node(&dir, "stable", PLAIN)).is_empty());
        // The rule list is on 0.3.58, the agent list on 0.3.59: each goes on its own newest entry.
        put("0.3.58", RULES_LIST_FILE, b"{\"r\":58}", Some("RSIG58"));
        put("0.3.57", RULES_LIST_FILE, b"{\"r\":57}", Some("RSIG57"));
        put("0.3.59", AGENT_LIST_FILE, b"{\"a\":59}", Some("ASIG59"));
        let got = list_for_node(&dir, "stable", PLAIN);
        assert_eq!(got.len(), 3);
        assert_eq!(
            rules(&got),
            [(
                "0.3.58".to_string(),
                b"{\"r\":58}".to_vec(),
                "RSIG58".to_string()
            )]
        );
        assert_eq!(got[0].agent_list, b"{\"a\":59}");
        // The window's list never carries it.
        assert!(rules(&list(&dir, "", PLAIN)).is_empty());
        // The newest with a list has no signature: nothing carried, never an older list in its place.
        put("0.3.59", RULES_LIST_FILE, b"{\"r\":59}", None);
        assert!(rules(&list_for_node(&dir, "stable", PLAIN)).is_empty());
        put("0.3.59", RULES_LIST_FILE, b"{\"r\":59}", Some("RSIG59"));
        assert_eq!(
            rules(&list_for_node(&dir, "stable", PLAIN)),
            [(
                "0.3.59".to_string(),
                b"{\"r\":59}".to_vec(),
                "RSIG59".to_string()
            )]
        );
        // A list that is a link is never read.
        #[cfg(unix)]
        {
            let elsewhere = dir.join("elsewhere.json");
            std::fs::write(&elsewhere, b"{\"r\":0}").unwrap();
            std::fs::remove_file(dir.join("0.3.59").join(RULES_LIST_FILE)).unwrap();
            std::os::unix::fs::symlink(&elsewhere, dir.join("0.3.59").join(RULES_LIST_FILE))
                .unwrap();
            assert!(rules(&list_for_node(&dir, "stable", PLAIN)).is_empty());
            std::fs::remove_file(dir.join("0.3.59").join(RULES_LIST_FILE)).unwrap();
        }
        // Over the rule list's own cap: not read.
        put(
            "0.3.59",
            RULES_LIST_FILE,
            &vec![b' '; MAX_RULES_LIST_BYTES + 1],
            Some("RSIG59"),
        );
        assert!(rules(&list_for_node(&dir, "stable", PLAIN)).is_empty());
        // The agent list fits alone, but not with the rule list too: the agent list stays, the rule list is left out, the releases
        // are all listed.
        put(
            "0.3.59",
            RULES_LIST_FILE,
            &vec![b' '; 200 * 1024],
            Some("RSIG59"),
        );
        assert_eq!(rules(&list_for_node(&dir, "stable", PLAIN)).len(), 1);
        put(
            "0.3.59",
            AGENT_LIST_FILE,
            &vec![b' '; 800 * 1024],
            Some("ASIG59"),
        );
        let got = list_for_node(&dir, "stable", PLAIN);
        assert_eq!(got.len(), 3);
        assert_eq!(got[0].agent_list.len(), 800 * 1024);
        assert!(rules(&got).is_empty());
        assert!(node_answer_size(&got) <= NODE_ANSWER_BUDGET);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_manifest_over_the_limit_is_left_out() {
        let dir = temp("releases-large");
        let mut big = manifest("0.3.50", "stable");
        big.push_str(&" ".repeat(MAX_MANIFEST_BYTES));
        keep(&dir, "0.3.50", &big);
        assert!(list(&dir, "", PLAIN).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_the_newest_three_of_each_channel_are_kept() {
        let dir = temp("releases-prune");
        for v in [
            "0.3.47",
            "0.3.48",
            "0.3.49",
            "0.3.50",
            "0.3.51-preview.1",
            "0.3.51-preview.2",
            "not-a-version",
        ] {
            std::fs::create_dir_all(dir.join(v)).unwrap();
        }
        prune(&dir);
        assert_eq!(
            kept(&dir),
            [
                "0.3.48",
                "0.3.49",
                "0.3.50",
                "0.3.51-preview.1",
                "0.3.51-preview.2"
            ]
        );
        assert!(dir.join("not-a-version").is_dir());
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ---- ReleaseFetch ----

    use agora_protocol::frame::kinds::{RELEASE_CREDIT, RELEASE_DATA, RELEASE_END};
    use prost::Message;

    const TARGET: &str = "x86_64-unknown-linux-gnu";

    /// A kept release `version` whose one binary is `program`.
    fn keep_binary(dir: &Path, version: &str, program: &[u8]) {
        let text = format!(
            "{{\"format\":1,\"version\":\"{version}\",\"channel\":\"{}\",\"published_ms\":7,\"targets\":[{{\"target\":\"{TARGET}\",\"file\":\"agora-{TARGET}\",\"size\":{},\"sha256\":\"{}\"}}]}}\n",
            channel_of(version),
            program.len(),
            "c".repeat(64)
        );
        keep(dir, version, &text);
        std::fs::write(dir.join(version).join(format!("agora-{TARGET}")), program).unwrap();
    }

    fn fetch(version: &str, target: &str) -> v1::ReleaseFetch {
        v1::ReleaseFetch {
            version: version.into(),
            target: target.into(),
        }
    }

    fn credit(hub: &crate::hub::Hub, stream: u32, bytes: u32) {
        hub.router().relay_frame(
            "n",
            stream,
            RELEASE_CREDIT,
            v1::PreviewCredit { bytes }.encode_to_vec(),
        );
    }

    /// The next frame the hub writes for the node, or `None` when nothing comes for a moment.
    async fn next(
        q: &mut tokio::sync::mpsc::Receiver<crate::router::PreviewOut>,
    ) -> Option<crate::router::PreviewOut> {
        tokio::time::timeout(Duration::from_millis(300), q.recv())
            .await
            .ok()
            .flatten()
    }

    /// The data frames up to `bytes`, each at most a chunk, all on `stream`.
    async fn data(
        q: &mut tokio::sync::mpsc::Receiver<crate::router::PreviewOut>,
        stream: u32,
        bytes: usize,
    ) -> Vec<u8> {
        let mut got = Vec::new();
        while got.len() < bytes {
            let f = next(q).await.expect("data within the credit");
            assert_eq!((f.stream, f.kind), (stream, RELEASE_DATA));
            assert!(f.payload.len() <= CHUNK);
            got.extend_from_slice(&f.payload);
        }
        assert_eq!(got.len(), bytes, "never more than the credit");
        got
    }

    /// ADR-0019 Amendment A (t-601): a node's binary goes only as its credit allows, nothing before the first, in chunks on the
    /// link's preview queue (never an event), then `RELEASE_END` (`CLOSED`, every byte) and the stream's close; one stream per node.
    #[tokio::test]
    async fn a_binary_goes_to_the_node_as_its_credit_allows() {
        let dir = temp("releases-fetch");
        let program: Vec<u8> = (0..100_000u32).map(|i| (i * 7 % 251) as u8).collect();
        keep_binary(&dir, "0.3.50", &program);
        let hub =
            crate::hub::Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap();
        hub.keep_releases_in(dir.clone(), PLAIN);
        let (reg, _commands) = hub.router().register_with_capabilities("n", vec![]);
        let mut q = reg.preview_queue().unwrap();

        let r = begin_fetch(&hub, "n", &fetch("0.3.50", TARGET)).unwrap();
        assert_eq!(
            (r.size, r.sha256.as_str()),
            (100_000, "c".repeat(64).as_str())
        );
        // One stream per node at a time.
        assert_eq!(
            begin_fetch(&hub, "n", &fetch("0.3.50", TARGET))
                .unwrap_err()
                .code,
            ErrorCode::UpdateBusy
        );
        // Nothing before the node's first credit.
        assert!(next(&mut q).await.is_none());
        credit(&hub, r.stream, 40_000);
        let mut got = data(&mut q, r.stream, 40_000).await;
        assert!(next(&mut q).await.is_none(), "nothing beyond the credit");
        credit(&hub, r.stream, 70_000);
        got.extend(data(&mut q, r.stream, 60_000).await);
        assert_eq!(got, program);
        let end = next(&mut q).await.unwrap();
        assert_eq!((end.stream, end.kind), (r.stream, RELEASE_END));
        let end = v1::PreviewEnd::decode(end.payload.as_slice()).unwrap();
        assert_eq!(
            (end.reason(), end.bytes_from_target),
            (v1::PreviewCloseReason::Closed, 100_000)
        );
        let close = next(&mut q).await.unwrap();
        assert_eq!(
            (close.stream, close.kind),
            (r.stream, agora_protocol::frame::STREAM_CLOSE)
        );
        // The node's place is given back: it may fetch again.
        let again = begin_fetch(&hub, "n", &fetch("0.3.50", TARGET)).unwrap();
        // The node ends it: the hub stops at once and says nothing more than the stream's close.
        hub.router().relay_frame(
            "n",
            again.stream,
            RELEASE_END,
            v1::PreviewEnd::default().encode_to_vec(),
        );
        let close = next(&mut q).await.unwrap();
        assert_eq!(
            (close.stream, close.kind),
            (again.stream, agora_protocol::frame::STREAM_CLOSE)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A node that ends the stream while it still granted a lot stops it before the next read: far less than the credit goes, and
    /// the hub says no `RELEASE_END` of its own.
    #[tokio::test]
    async fn a_node_that_ends_the_stream_stops_it_within_its_credit() {
        let dir = temp("releases-node-end");
        let program = vec![7u8; 4 * 1024 * 1024];
        keep_binary(&dir, "0.3.50", &program);
        let hub =
            crate::hub::Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap();
        hub.keep_releases_in(dir.clone(), PLAIN);
        let (reg, _commands) = hub.router().register_with_capabilities("n", vec![]);
        let mut q = reg.preview_queue().unwrap();
        let r = begin_fetch(&hub, "n", &fetch("0.3.50", TARGET)).unwrap();
        credit(&hub, r.stream, 4 * 1024 * 1024);
        let first = next(&mut q).await.unwrap();
        assert_eq!(first.kind, RELEASE_DATA);
        hub.router().relay_frame(
            "n",
            r.stream,
            RELEASE_END,
            v1::PreviewEnd::default().encode_to_vec(),
        );
        let mut bytes = first.payload.len();
        loop {
            let f = next(&mut q).await.expect("the stream's close");
            match f.kind {
                RELEASE_DATA => bytes += f.payload.len(),
                agora_protocol::frame::STREAM_CLOSE => break,
                other => panic!("the hub said {other} after the node's end"),
            }
        }
        // The queue (32 frames), the read in hand and one more at most: never the 4 MiB granted.
        assert!(
            bytes <= 1024 * 1024,
            "{bytes} bytes went after the node's end"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A node that grants nothing does not hold the stream: it ends as `EXPIRED` after the first-credit wait (not the longer idle one:
    /// a node that gave up on its answer would otherwise keep its place, t-633 O2), with nothing sent, and the place is given back.
    #[tokio::test]
    async fn a_stream_the_node_grants_nothing_for_ends() {
        let dir = temp("releases-idle");
        keep_binary(&dir, "0.3.50", b"abc");
        let hub =
            crate::hub::Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap();
        let (reg, _commands) = hub.router().register_with_capabilities("n", vec![]);
        let mut q = reg.preview_queue().unwrap();
        let (rel, t) = file_for(&dir, "0.3.50", TARGET, PLAIN).unwrap();
        let slot = hub.release_fetches().begin("n").unwrap();
        let link = hub.router().open_release_stream("n").unwrap();
        let stream = link.stream();
        let began = std::time::Instant::now();
        send_binary(
            link,
            PLAIN(&dir, &rel),
            t.size,
            slot,
            Duration::from_millis(50),
            Duration::from_secs(30),
        )
        .await;
        assert!(
            began.elapsed() < Duration::from_secs(5),
            "ended by the first-credit wait, not the idle one: {:?}",
            began.elapsed()
        );
        let end = next(&mut q).await.unwrap();
        assert_eq!((end.stream, end.kind), (stream, RELEASE_END));
        let end = v1::PreviewEnd::decode(end.payload.as_slice()).unwrap();
        assert_eq!(
            (end.reason(), end.bytes_from_target),
            (v1::PreviewCloseReason::Expired, 0)
        );
        assert!(
            hub.release_fetches().begin("n").is_ok(),
            "its place was given back"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A file that is gone by the time it is sent: nothing before the node's first credit (it may not hold the stream yet), then the
    /// end (`TARGET_GONE`, nothing sent) and the close.
    #[tokio::test]
    async fn a_file_gone_before_sending_ends_only_after_the_first_credit() {
        let dir = temp("releases-gone");
        keep_binary(&dir, "0.3.50", b"abc");
        let hub =
            crate::hub::Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap();
        let (reg, _commands) = hub.router().register_with_capabilities("n", vec![]);
        let mut q = reg.preview_queue().unwrap();
        let (rel, t) = file_for(&dir, "0.3.50", TARGET, PLAIN).unwrap();
        std::fs::remove_file(dir.join(&rel)).unwrap();
        let slot = hub.release_fetches().begin("n").unwrap();
        let link = hub.router().open_release_stream("n").unwrap();
        let stream = link.stream();
        let task = tokio::spawn(send_binary(
            link,
            PLAIN(&dir, &rel),
            t.size,
            slot,
            FIRST_CREDIT,
            IDLE,
        ));
        assert!(
            next(&mut q).await.is_none(),
            "nothing before the first credit"
        );
        credit(&hub, stream, 1024);
        let end = next(&mut q).await.unwrap();
        assert_eq!((end.stream, end.kind), (stream, RELEASE_END));
        let end = v1::PreviewEnd::decode(end.payload.as_slice()).unwrap();
        assert_eq!(
            (end.reason(), end.bytes_from_target),
            (v1::PreviewCloseReason::TargetGone, 0)
        );
        let close = next(&mut q).await.unwrap();
        assert_eq!(close.kind, agora_protocol::frame::STREAM_CLOSE);
        task.await.unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What a node may ask for: only a kept release's listed target, whole on disk; nothing is opened otherwise.
    #[tokio::test]
    async fn only_a_kept_whole_binary_is_fetched() {
        let dir = temp("releases-refused");
        keep_binary(&dir, "0.3.50", b"abc");
        keep_binary(&dir, "0.3.51", b"abc");
        std::fs::write(dir.join("0.3.51").join(format!("agora-{TARGET}")), b"abcd").unwrap();
        let hub =
            crate::hub::Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap();
        let (_reg, _commands) = hub.router().register_with_capabilities("n", vec![]);
        let code = |v: &str, t: &str| begin_fetch(&hub, "n", &fetch(v, t)).unwrap_err().code;
        assert_eq!(code("0.3.50", TARGET), ErrorCode::ProtocolCapabilityMissing);
        hub.keep_releases_in(dir.clone(), PLAIN);
        assert_eq!(code("0.3.49", TARGET), ErrorCode::UpdateNotAvailable);
        assert_eq!(code("../0.3.50", TARGET), ErrorCode::ProtocolInvalidMessage);
        assert_eq!(
            code("0.3.50", "aarch64-apple-darwin"),
            ErrorCode::UpdateManifest
        );
        // Its file is not the size the manifest names.
        assert_eq!(code("0.3.51", TARGET), ErrorCode::UpdateNotAvailable);
        // A node that is not connected.
        assert_eq!(
            begin_fetch(&hub, "elsewhere", &fetch("0.3.50", TARGET))
                .unwrap_err()
                .code,
            ErrorCode::NodeOffline
        );
        assert!(
            hub.release_fetches().begin("elsewhere").is_ok(),
            "a refused fetch keeps no place"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The file `rel` beneath `dir` becomes a link to `outside` (beside the release folders) just before it is opened: what a swap
    /// between the look and the open does. Only `added-ms` and the binary are swapped.
    #[cfg(unix)]
    fn swap_for_a_link(dir: &Path, rel: &Path) {
        let name = rel.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if name == ADDED_FILE || name == format!("agora-{TARGET}") {
            std::fs::remove_file(dir.join(rel)).unwrap();
            std::os::unix::fs::symlink(dir.join("outside"), dir.join(rel)).unwrap();
        }
    }

    /// Opens `rel` beneath `dir` refusing a link at any of its components, as the platform's no-follow walk does (here by looking
    /// first, which the test's own swaps never race).
    #[cfg(unix)]
    fn open_refusing_links(dir: &Path, rel: &Path) -> std::io::Result<std::fs::File> {
        let mut at = dir.to_path_buf();
        for name in rel {
            at.push(name);
            if std::fs::symlink_metadata(&at)?.file_type().is_symlink() {
                return Err(std::io::Error::other("a link"));
            }
        }
        std::fs::File::open(at)
    }

    /// The swap, then an open that follows the link: what a plain open did.
    #[cfg(unix)]
    const SWAP_THEN_FOLLOW: Opener = |dir, rel| {
        swap_for_a_link(dir, rel);
        std::fs::File::open(dir.join(rel))
    };

    /// The swap, then an open that refuses a link, as the platform's no-follow walk does.
    #[cfg(unix)]
    const SWAP_THEN_REFUSE: Opener = |dir, rel| {
        swap_for_a_link(dir, rel);
        open_refusing_links(dir, rel)
    };

    /// Just before `added-ms` is opened, its version folder becomes a link to a copy kept in `elsewhere` (whose `added-ms` says
    /// 424242): a folder swapped between the look and the open. The opener is handed the releases folder and the path beneath it.
    #[cfg(unix)]
    fn swap_the_folder(dir: &Path, rel: &Path) {
        assert_eq!(
            rel.components().count(),
            2,
            "the version's folder, then the file"
        );
        if rel.ends_with(ADDED_FILE) {
            let version = rel.parent().unwrap();
            std::fs::rename(dir.join(version), dir.join("moved")).unwrap();
            std::os::unix::fs::symlink(dir.join("elsewhere").join(version), dir.join(version))
                .unwrap();
        }
    }

    #[cfg(unix)]
    const SWAP_FOLDER_THEN_FOLLOW: Opener = |dir, rel| {
        swap_the_folder(dir, rel);
        std::fs::File::open(dir.join(rel))
    };

    #[cfg(unix)]
    const SWAP_FOLDER_THEN_REFUSE: Opener = |dir, rel| {
        swap_the_folder(dir, rel);
        open_refusing_links(dir, rel)
    };

    /// ADR-0142 Amendment B: a version folder swapped for a link after the look is not followed by the hub's opener, which is
    /// handed the releases folder and the path beneath it; an open of the joined path would read the release kept outside.
    #[cfg(unix)]
    #[test]
    fn a_version_folder_swapped_for_a_link_at_the_open_is_not_followed() {
        for (open, added) in [
            (SWAP_FOLDER_THEN_FOLLOW, 424242),
            (SWAP_FOLDER_THEN_REFUSE, 0),
        ] {
            let dir = temp("releases-swap-folder");
            keep(&dir, "0.3.50", &manifest("0.3.50", "stable"));
            keep(
                &dir.join("elsewhere"),
                "0.3.50",
                &manifest("0.3.50", "stable"),
            );
            std::fs::write(
                dir.join("elsewhere").join("0.3.50").join(ADDED_FILE),
                "424242",
            )
            .unwrap();
            assert_eq!(entry(&dir, "0.3.50", open).unwrap().added_ms, added);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// ADR-0142 Amendment B: a kept release's files are opened with the hub's opener, after the look, so a link swapped in between
    /// the two is refused by it; a plain open would read the file outside.
    #[cfg(unix)]
    #[test]
    fn a_link_swapped_in_at_the_open_is_not_followed() {
        let dir = temp("releases-swap");
        std::fs::write(dir.join("outside"), "424242").unwrap();
        keep(&dir, "0.3.50", &manifest("0.3.50", "stable"));
        assert_eq!(
            entry(&dir, "0.3.50", SWAP_THEN_FOLLOW).unwrap().added_ms,
            424242
        );
        std::fs::remove_file(dir.join("0.3.50").join(ADDED_FILE)).unwrap();
        std::fs::write(dir.join("0.3.50").join(ADDED_FILE), "42").unwrap();
        let e = entry(&dir, "0.3.50", SWAP_THEN_REFUSE).unwrap();
        assert_eq!(e.added_ms, 0, "the file outside is never read");
        // A version folder that is a link (to a release kept outside) is not read through, as `kept` never lists one.
        keep(
            &dir.join("elsewhere"),
            "0.3.51",
            &manifest("0.3.51", "stable"),
        );
        std::os::unix::fs::symlink(dir.join("elsewhere").join("0.3.51"), dir.join("0.3.51"))
            .unwrap();
        assert!(entry(&dir.join("elsewhere"), "0.3.51", PLAIN).is_some());
        assert!(entry(&dir, "0.3.51", PLAIN).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A binary swapped for a link after [`file_for`] looked, or opened as something other than a regular file, is not sent: the
    /// node gets `TARGET_GONE` (after its first credit) and none of the bytes outside.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_binary_swapped_for_a_link_is_not_sent() {
        // The binary opens as its folder: a handle that is not a regular file.
        const OPEN_THE_FOLDER: Opener = |dir, rel| {
            if rel.ends_with(format!("agora-{TARGET}")) {
                return std::fs::File::open(dir.join(rel).parent().unwrap());
            }
            std::fs::File::open(dir.join(rel))
        };
        for open in [SWAP_THEN_REFUSE, OPEN_THE_FOLDER] {
            let dir = temp("releases-swap-binary");
            std::fs::write(dir.join("outside"), "xyz").unwrap();
            keep_binary(&dir, "0.3.50", b"abc");
            let hub = crate::hub::Hub::open(crate::store::SqliteStore::open_in_memory().unwrap())
                .unwrap();
            hub.keep_releases_in(dir.clone(), open);
            let (reg, _commands) = hub.router().register_with_capabilities("n", vec![]);
            let mut q = reg.preview_queue().unwrap();
            let stream = begin_fetch(&hub, "n", &fetch("0.3.50", TARGET))
                .unwrap()
                .stream;
            credit(&hub, stream, 1024);
            let end = next(&mut q).await.unwrap();
            assert_eq!((end.stream, end.kind), (stream, RELEASE_END));
            let end = v1::PreviewEnd::decode(end.payload.as_slice()).unwrap();
            assert_eq!(
                (end.reason(), end.bytes_from_target),
                (v1::PreviewCloseReason::TargetGone, 0)
            );
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn at_most_a_few_streams_at_once() {
        let f = Arc::new(Fetching::default());
        let slots: Vec<FetchSlot> = (0..MAX_FETCHING)
            .map(|i| f.begin(&format!("n{i}")).unwrap())
            .collect();
        assert_eq!(
            f.begin("one-more").unwrap_err().code,
            ErrorCode::NodeResourceLimit
        );
        drop(slots);
        assert!(f.begin("one-more").is_ok());
    }

    /// ADR-0019 Amendment C, C2 (t-5509): `available` is the known release newer than every one kept of its channel, one per channel,
    /// read from `known/` only; an older or equal known one, and anything in `known/` that is not a release folder, is left out.
    #[test]
    fn available_is_the_known_release_newer_than_every_kept_one() {
        let dir = temp("releases-available");
        for v in ["0.3.64", "0.3.65"] {
            keep(&dir, v, &manifest(v, "stable"));
        }
        let known = known_dir(&dir);
        assert!(available(&dir, "", "0.3.60", PLAIN).is_empty());
        for v in ["0.3.66", "0.3.67-preview.1"] {
            keep(&known, v, &manifest(v, channel_of(v)));
        }
        // Never listed as a kept release.
        assert_eq!(kept(&dir), vec!["0.3.64".to_string(), "0.3.65".into()]);
        let versions = |c: &str| -> Vec<String> {
            available(&dir, c, "0.3.60", PLAIN)
                .into_iter()
                .map(|e| e.version)
                .collect()
        };
        assert_eq!(versions(""), vec!["0.3.67-preview.1", "0.3.66"]);
        assert_eq!(versions("stable"), vec!["0.3.66"]);
        // Kept now (the owner updated): no longer available.
        keep(&dir, "0.3.66", &manifest("0.3.66", "stable"));
        assert_eq!(versions("stable"), Vec::<String>::new());
        // A known release older than a kept one is not offered either.
        std::fs::remove_dir_all(known.join("0.3.66")).unwrap();
        keep(&known, "0.3.63", &manifest("0.3.63", "stable"));
        assert_eq!(versions("stable"), Vec::<String>::new());
        // Pruning keeps the newest known of each channel.
        keep(&known, "0.3.70", &manifest("0.3.70", "stable"));
        prune_known(&known);
        assert_eq!(
            kept(&known),
            vec!["0.3.67-preview.1".to_string(), "0.3.70".into()]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The replay guard: on a hub that keeps no release, a known one not newer than the hub's own version (an older signed manifest a
    /// release host served as the latest) is not offered.
    #[test]
    fn available_is_never_older_than_the_hub_even_when_nothing_is_kept() {
        let dir = temp("releases-available-replay");
        let known = known_dir(&dir);
        keep(&known, "0.3.60", &manifest("0.3.60", "stable"));
        assert!(available(&dir, "", "0.3.60", PLAIN).is_empty());
        assert!(available(&dir, "", "0.3.61", PLAIN).is_empty());
        assert_eq!(available(&dir, "", "0.3.59", PLAIN).len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0019 Amendment C, C1 ("Check now"): the owner's look wakes the check only while it runs, and at most once in 10 minutes.
    #[test]
    fn the_owners_look_wakes_the_check_at_most_every_ten_minutes() {
        let check = Check::default();
        assert!(!check.ask(1_000), "nothing runs a check yet");
        check.enable();
        assert!(check.ask(1_000));
        assert!(!check.ask(1_000 + REFRESH_AFTER_MS - 1));
        assert!(check.ask(1_000 + REFRESH_AFTER_MS));
        check.checked(5 * REFRESH_AFTER_MS);
        assert!(!check.ask(5 * REFRESH_AFTER_MS + 1));
        assert!(check.ask(6 * REFRESH_AFTER_MS));
    }
}
