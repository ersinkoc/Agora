//! Token usage read from the files an agent writes itself (ADR-0042). The manifest says where the file is and how to read its
//! lines (`agora-adapters::usage`); this module finds the files that belong to a running agent, follows their growth and returns
//! what each new line added. A file belongs to an agent when it was touched after the agent started and the working directory it
//! records is the agent's worktree, so another session of the same tool is never counted.
//!
//! Two agents can share a folder (ADR-0052) and the same files (one kind, or kinds with one glob): there the folder says nothing about
//! which session is whose, and both used to count both. So:
//! - a file whose tokens one agent counted is that agent's for good: no other agent counts it, also after its owner ended;
//! - an agent with such a peer counts the tokens of a file only when the file's name holds its own native session id (`<id>.jsonl` for
//!   Claude Code, `rollout-…-<id>.jsonl` for Codex; ADR-0042 point 2). Without its id it reads such files for the tool's plan windows
//!   only (ADR-0091: per tool, not per session) and counts no tokens: a session counted for nobody rather than for two.
//! - t-12333: a kind whose lines record their session ([`UsageFile::session`]) also has a file not named after the agent's id counted
//!   for it, when the newest line there that names a session names the agent's: Claude Code 2.1.352 moved running conversations into
//!   new files and kept the process's own id on every line. Only the lines that name it count from such a file, and lines copied from
//!   an earlier session ([`UsageFile::copy`]) count nowhere.
//!
//! Known limits: peers are agents with the same glob and the same folder as written (no file system lookup on the supervision
//! thread), so two kinds whose different globs match the same files, or one folder spelled two ways, are not seen as peers; for a kind
//! without `session` the id is found in the file's name, not read from its lines; an agent that ends in the same second a new peer
//! starts can still take that peer's first file in its last read.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use agora_adapters::manifest::{QuotaSpec, UsageFile};
use agora_adapters::usage::{FileReader, QuotaRaw, Sample, MAX_LINE};
use agora_core::AgentId;

/// Files followed per agent.
const MAX_FILES: usize = 4;
/// Most bytes read for one agent in one step (steps are one second apart).
const READ_BUDGET: u64 = 1024 * 1024;
const READ_EVERY: Duration = Duration::from_secs(1);
const SCAN_EVERY: Duration = Duration::from_secs(5);
/// Usage lines held back while a file's directory is not known yet.
const MAX_PENDING: usize = 1000;
/// Files looked at, and entries read per directory, when expanding a glob.
const MAX_MATCHES: usize = 2000;
const MAX_ENTRIES: usize = 5000;
/// Plan windows held back while a file's directory is not known yet.
const MAX_PENDING_QUOTA: usize = 16;
/// A file may have been created this long before the agent's process started (or, when that is not known, the node noticed it).
const SLACK: Duration = Duration::from_secs(2);

/// A running agent whose kind says where its usage file is.
pub struct Target {
    pub agent: AgentId,
    pub worktree: PathBuf,
    pub spec: UsageFile,
    /// ADR-0091: the agent kind the plan windows of this file belong to, and how to read them (`[quota]`).
    pub tool: String,
    pub quota: Option<QuotaSpec>,
    /// The agent's own session id, when the node knows it (chosen at start, or found by `session_files`).
    pub session: Option<String>,
    /// ADR-0021: the kind's `[usage.model_map]`, applied to the model of every sample read for this agent.
    pub model_map: BTreeMap<String, String>,
    /// A time before the agent's current process started ([`TerminalHandle::started`](crate::terminal::TerminalHandle::started)):
    /// a file counts as its own when written at most [`SLACK`] before this, not before the watcher first looked at the agent, which a
    /// slow supervision loop does seconds later (an agent that wrote its file at once lost it). `None`: from that first look.
    pub started: Option<SystemTime>,
    /// F519060 (t-13705): this process was taken up from the holder after a node restart
    /// ([`TerminalHandle::taken_up`](crate::terminal::TerminalHandle::taken_up)): what its files held then was read by the node before.
    pub taken_up: bool,
}

/// F519060 (t-13705): what the node has read of one of an agent's usage files, kept across a node restart in a private file of its own
/// (`usage-read.json` in the node's data folder), so an agent taken up after the restart goes on from where the node stopped instead of
/// counting its whole file again. `offset` is the end of the last whole line read; `prefix` tells the same file from one written anew
/// under its name (the files are only ever appended to): a hash of its first `prefix_len` bytes.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct KeptFile {
    pub path: PathBuf,
    pub offset: u64,
    pub prefix_len: u64,
    pub prefix: u64,
    pub tokens: bool,
    pub counted: bool,
    #[serde(default)]
    pub by_lines: Option<String>,
}

/// F519060: one agent's kept reads. They are taken only by the process a node restart takes up (the one they were read for); a later
/// process of the same agent (a restart) starts afresh.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct KeptAgent {
    pub files: Vec<KeptFile>,
}

/// F519060: the file's name in the node's data folder.
pub const KEPT_FILE: &str = "usage-read.json";
/// Bytes hashed to tell a kept file from a new one under the same name.
const PREFIX_MAX: u64 = 4096;
/// At most this many agents are kept (more than a node runs).
const MAX_KEPT_AGENTS: usize = 1024;

/// F519060: how often what was read is kept, at most (when a read counted something since).
pub const KEEP_EVERY: Duration = Duration::from_secs(5);
/// The largest kept file read back.
const KEPT_MAX_BYTES: u64 = 1024 * 1024;

/// F519060: the kept reads at `path`; nothing when there are none, or the file is too large or not one this version reads.
pub fn read_kept(path: &Path) -> BTreeMap<String, KeptAgent> {
    let Ok(file) = std::fs::File::open(path) else {
        return BTreeMap::new();
    };
    let mut text = String::new();
    if file.take(KEPT_MAX_BYTES).read_to_string(&mut text).is_err() {
        return BTreeMap::new();
    }
    serde_json::from_str(&text).unwrap_or_default()
}

/// F519060: logs what is being gathered for the agents whose reads are kept, then keeps the reads at `path` (private, replaced whole) of
/// the agents `alive` still knows. Called outside the supervisor's lock; nothing is synced. Whether it kept: not while the log waits
/// for room, or when the file could not be written (the caller tries again later).
pub fn keep(
    ev: &crate::daemon::EventSink,
    usage: &UsageWatcher,
    path: &Path,
    alive: &dyn Fn(&AgentId) -> bool,
) -> bool {
    let kept = usage.kept(alive);
    let agents: Vec<String> = kept.keys().cloned().collect();
    ev.flush_usage_of(&agents);
    // Not synced (agent-305): a killed process loses no written bytes, and after a power loss no agent is taken up. But usage the log
    // could not take yet (a full disk) is not kept as read.
    if ev.unwritten_events() > 0 {
        return false;
    }
    match serde_json::to_vec(&kept) {
        Ok(bytes) => match agora_platform::write_private_quick(path, &bytes) {
            Ok(()) => true,
            Err(e) => {
                crate::log_line!("usage: what was read could not be kept: {e}");
                false
            }
        },
        Err(e) => {
            crate::log_line!("usage: what was read could not be kept: {e}");
            false
        }
    }
}

/// A stable hash (FNV-1a, 64 bits): the same in every release, unlike the standard library's.
fn fnv(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// The first `len` bytes of `path`, hashed; `None` when the file is shorter or cannot be read.
fn prefix_of(path: &Path, len: u64) -> Option<u64> {
    let mut file = std::fs::File::open(path).ok()?;
    let mut buf = Vec::new();
    file.by_ref().take(len).read_to_end(&mut buf).ok()?;
    (buf.len() as u64 == len).then(|| fnv(&buf))
}

fn ms_of(t: SystemTime) -> u64 {
    t.duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// ADR-0021: the samples just read for `t` carry the price catalog's id of their model (`[usage.model_map]`), so the hub prices them;
/// a model the map does not list keeps the id the agent wrote.
fn catalog_models(samples: &mut [(AgentId, Sample)], t: &Target) {
    if t.model_map.is_empty() {
        return;
    }
    for (_, s) in samples {
        if let Some(id) = t.model_map.get(&s.model) {
            s.model.clone_from(id);
        }
    }
}

/// What a scan needs to know of every live agent to tell whether another shares this one's folder and files.
#[derive(Clone)]
struct Peer {
    agent: AgentId,
    glob: String,
    worktree: PathBuf,
}

impl Peer {
    fn of(t: &Target) -> Self {
        Self {
            agent: t.agent.clone(),
            glob: t.spec.glob.clone(),
            worktree: t.worktree.clone(),
        }
    }
}

/// Who counted a file, and once that agent has ended, which agents its claim still holds against.
struct Claim {
    owner: AgentId,
    glob: String,
    worktree: PathBuf,
    /// `None` while the owner is live; then the peers it had when it ended.
    guards: Option<HashSet<AgentId>>,
}

impl Claim {
    /// Whether this claim keeps `agent` from counting the file.
    fn bars(&self, agent: &AgentId) -> bool {
        &self.owner != agent && self.guards.as_ref().is_none_or(|g| g.contains(agent))
    }
}

/// A session id short enough to be found by chance inside another file's name is not used to tell files apart.
const MIN_SESSION_ID: usize = 8;

struct FileState {
    reader: FileReader,
    offset: u64,
    /// `None` until a line has said which directory the file belongs to.
    owned: Option<bool>,
    pending: Vec<Sample>,
    /// Plan windows read before the directory was known (at most [`MAX_PENDING_QUOTA`]: the newest).
    pending_quota: Vec<QuotaRaw>,
    /// Whether this file's tokens count for the agent; `false` for a file read only for the tool's plan windows (a peer shares the
    /// folder and this agent's session id is not known).
    tokens: bool,
    /// Set once the file was read while nobody could say whose it is: from then on only a file named after this agent's own session
    /// counts its tokens, also when the peer has gone (its exit does not say which session wrote the file).
    ambiguous: bool,
    /// Whether this agent has counted tokens from this file: a file it counts again later goes on from where it is, never from its
    /// start (that would count the same lines twice).
    counted: bool,
    /// Set once a read has reached the end of the file. Until then the file is being replayed from its start: its plan windows are
    /// old news, so only the newest of each is sent and it is stamped with the line's (or the file's) time, not the read time.
    caught_up: bool,
    /// The end of the file when it has no newline yet.
    partial: Vec<u8>,
    /// t-12333: the agent's by what its newest line says ([`UsageFile::session`]), not by its name: a tool that moved its conversation
    /// into a new file keeps its own id on every line. The session it was taken for; only the lines that name it count from it.
    by_lines: Option<String>,
    /// t-12337: when the file was last written, as its last read saw it (ms since the epoch; 0 before a read).
    written_ms: u64,
    /// t-12337: the last read found the file gone: it is let go.
    vanished: bool,
    /// F519060: lines ending at or before this were counted by the node before this one: read again for whose they are, not counted.
    skip_until: u64,
}

impl FileState {
    fn new(
        t: &Target,
        tokens: bool,
        ambiguous: bool,
        counted: bool,
        by_lines: Option<&str>,
    ) -> Self {
        let mut reader = FileReader::new(t.spec.clone()).with_quota(t.quota.clone());
        if let Some(id) = by_lines {
            reader = reader.only_session(id);
        }
        Self {
            reader,
            offset: 0,
            owned: None,
            pending: Vec::new(),
            pending_quota: Vec::new(),
            tokens,
            ambiguous,
            counted,
            caught_up: false,
            partial: Vec::new(),
            by_lines: by_lines.map(str::to_string),
            written_ms: 0,
            vanished: false,
            skip_until: 0,
        }
    }

    /// F519060: goes on from where a node before this one stopped reading `path` ([`Resume`]), when it is the same file; one written
    /// anew under its name is read from its start when it was written after the note, else from its end (it holds nothing new).
    fn resume(&mut self, path: &Path, r: Resume) {
        // Shorter than what was read of it (or noted): written anew, so read from its start (agent-305).
        if std::fs::metadata(path).map_or(0, |m| m.len()) < r.offset {
            return;
        }
        let Some((tokens, counted, by_lines)) = r.kept else {
            // A noted length: lines ending past it count (a half line at the end too, once whole).
            self.skip_until = r.offset;
            return;
        };
        if prefix_of(path, r.prefix_len) == Some(r.prefix) {
            self.skip_until = r.offset;
            self.tokens = tokens;
            self.counted = counted;
            if let Some(id) = by_lines {
                self.reader.set_only_session(&id);
                self.by_lines = Some(id);
            }
            return;
        }
        if file_time_ms(path).is_some_and(|m| m > r.at_ms) {
            return;
        }
        self.skip_until = std::fs::metadata(path).map_or(0, |m| m.len());
    }
}

struct AgentUsage {
    first_seen: SystemTime,
    next_scan: Instant,
    next_read: Instant,
    files: BTreeMap<PathBuf, FileState>,
    ignored: HashSet<PathBuf>,
    /// t-12333: files whose newest lines named no session yet, with the length they had then: looked at again once they grew.
    unnamed: HashMap<PathBuf, u64>,
    /// t-12337: the agent's held session id at the last poll.
    session: Option<String>,
    /// F519060: where a file goes on from when it is taken (by path): what a node before this one read of it, or, for an agent taken up
    /// with nothing kept, where each of its files ended when this node first looked.
    resume: HashMap<PathBuf, Resume>,
}

/// F519060: where a file is taken up from.
#[derive(Clone)]
struct Resume {
    offset: u64,
    prefix_len: u64,
    prefix: u64,
    /// `None`: only a length noted (a taken-up agent with nothing kept): lines ending past it count, as for any file of the agent's.
    kept: Option<(bool, bool, Option<String>)>,
    /// When it was noted: a file written anew under the same name after this is read from its start.
    at_ms: u64,
}

pub struct UsageWatcher {
    home: Option<PathBuf>,
    agents: HashMap<AgentId, AgentUsage>,
    /// ADR-0091: plan windows read from files that are an agent's own, as `(tool, window)` in file order, for [`Self::take_quota`].
    quota_out: Vec<(String, QuotaRaw)>,
    /// The agents of the last [`Self::poll`], so the last read of an ended agent ([`Self::finish`]) still knows its peers.
    peers: Vec<Peer>,
    /// Which agent counted the tokens of a file: no other agent counts that file. After its owner ended, the claim holds against the
    /// agents that were its peers then (they could take the file up), and goes when the last of them has ended: an agent started later
    /// may use the same path for a session of its own.
    owners: HashMap<PathBuf, Claim>,
    /// F519060: what the node before this one read, by agent, until each agent is first looked at.
    kept: HashMap<AgentId, (KeptAgent, u64)>,
    /// Whether a read counted something since [`Self::take_dirty`].
    dirty: bool,
}

pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

impl Default for UsageWatcher {
    fn default() -> Self {
        Self::new(home_dir())
    }
}

fn same_dir(a: &str, b: &Path) -> bool {
    let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    canon(Path::new(a)) == canon(b)
}

/// The files a glob matches: `*` stands for any one path component's characters, nothing else is special. When a level has more
/// than [`MAX_MATCHES`], the most recently modified are kept.
pub fn expand(pattern: &Path) -> Vec<PathBuf> {
    let mut level: Vec<PathBuf> = vec![PathBuf::new()];
    for comp in pattern.components() {
        let name = comp.as_os_str().to_string_lossy().into_owned();
        let mut next = Vec::new();
        for base in &level {
            if !name.contains('*') {
                let p = base.join(&name);
                if p.exists() || base.as_os_str().is_empty() {
                    next.push(p);
                }
                continue;
            }
            let Ok(rd) = std::fs::read_dir(if base.as_os_str().is_empty() {
                Path::new(".")
            } else {
                base
            }) else {
                continue;
            };
            for e in rd.flatten().take(MAX_ENTRIES) {
                if wild(&name, &e.file_name().to_string_lossy()) {
                    next.push(e.path());
                }
            }
        }
        if next.len() > MAX_MATCHES {
            // More matches than are followed: keep the most recently written (a running agent's file is among them), not
            // whichever the directory happened to list first (audit F1380).
            let mut timed: Vec<_> = next
                .into_iter()
                .map(|p| (std::fs::metadata(&p).and_then(|m| m.modified()).ok(), p))
                .collect();
            timed.sort_by_key(|(t, _)| std::cmp::Reverse(*t));
            next = timed
                .into_iter()
                .take(MAX_MATCHES)
                .map(|(_, p)| p)
                .collect();
        }
        level = next;
    }
    level.retain(|p| p.is_file());
    level
}

/// `*` matches any run of characters (including none) within a name.
fn wild(pattern: &str, name: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    let (first, last) = (parts[0], parts[parts.len() - 1]);
    if parts.len() == 1 {
        return pattern == name;
    }
    if !name.starts_with(first) || !name.ends_with(last) || name.len() < first.len() + last.len() {
        return false;
    }
    let mut rest = &name[first.len()..name.len() - last.len()];
    for mid in &parts[1..parts.len() - 1] {
        match rest.find(mid) {
            Some(i) => rest = &rest[i + mid.len()..],
            None => return false,
        }
    }
    true
}

impl UsageWatcher {
    pub fn new(home: Option<PathBuf>) -> Self {
        Self {
            home,
            agents: HashMap::new(),
            quota_out: Vec::new(),
            peers: Vec::new(),
            owners: HashMap::new(),
            kept: HashMap::new(),
            dirty: false,
        }
    }

    /// F519060: what the node before this one read (`kept`, as [`Self::kept`] gave it), saved at `saved_ms`.
    #[must_use]
    pub fn with_kept(mut self, kept: BTreeMap<String, KeptAgent>, saved_ms: u64) -> Self {
        self.kept = kept
            .into_iter()
            .take(MAX_KEPT_AGENTS)
            .map(|(agent, k)| (AgentId::new(agent), (k, saved_ms)))
            .collect();
        self
    }

    /// F519060: whether a read counted tokens since the last call.
    pub fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    /// F519060: what was read is still to be kept (a keep that could not keep, [`keep`]).
    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    /// F519060: what this node has read of each agent's own files whose tokens count, to keep across a restart: the end of the last whole
    /// line read, and the hash of the file's first bytes. A file whose directory is not known yet is left out (its lines wait unread),
    /// and so is one that cannot be read now. Reads at most [`PREFIX_MAX`] bytes of each file.
    pub fn kept(&self, alive: &dyn Fn(&AgentId) -> bool) -> BTreeMap<String, KeptAgent> {
        let mut out = BTreeMap::new();
        for (id, a) in &self.agents {
            if !alive(id) {
                continue;
            }
            let mut files = Vec::new();
            for (path, f) in &a.files {
                if f.owned != Some(true) || !f.tokens {
                    continue;
                }
                // While a resumed file is read again, the point the node before reached is still the one counted to (agent-69).
                let offset = f
                    .offset
                    .saturating_sub(f.partial.len() as u64)
                    .max(f.skip_until);
                let prefix_len = offset.min(PREFIX_MAX);
                let Some(prefix) = prefix_of(path, prefix_len) else {
                    continue;
                };
                files.push(KeptFile {
                    path: path.clone(),
                    offset,
                    prefix_len,
                    prefix,
                    tokens: f.tokens,
                    counted: f.counted,
                    by_lines: f.by_lines.clone(),
                });
            }
            // A kept read this node has not taken yet (its file not written to since): kept on as it was (agent-305's MUST 3). Lengths
            // only noted are not: the next node notes them again.
            for (path, r) in &a.resume {
                let Some((tokens, counted, by_lines)) = r.kept.clone() else {
                    continue;
                };
                files.push(KeptFile {
                    path: path.clone(),
                    offset: r.offset,
                    prefix_len: r.prefix_len,
                    prefix: r.prefix,
                    tokens,
                    counted,
                    by_lines,
                });
            }
            if !files.is_empty() {
                out.insert(id.as_str().to_string(), KeptAgent { files });
            }
        }
        // An agent this node has not looked at yet: its kept reads as they came.
        for (id, (k, _)) in &self.kept {
            if alive(id) && !out.contains_key(id.as_str()) {
                out.insert(id.as_str().to_string(), k.clone());
            }
        }
        out
    }

    /// t-12337: the conversations the agents' own tool moved in place, as facts for [`crate::supervisor::Supervisor::note_moved_sessions`],
    /// with the agents looked at (an agent missing from them keeps what it had). A fact is a file read as the agent's own (its lines
    /// name the agent's folder), not named after its held id, whose newest own line (not a copy) names that id, named after another
    /// id (its stem). No file is looked at here: what the last reads saw.
    pub fn moved_files(&self) -> (Vec<AgentId>, Vec<crate::supervisor::MovedFact>) {
        let mut looked = Vec::new();
        let mut facts = Vec::new();
        for (id, a) in &self.agents {
            looked.push(id.clone());
            let Some(held) = a.session.as_deref().filter(|s| s.len() >= MIN_SESSION_ID) else {
                continue;
            };
            for (path, f) in &a.files {
                let Some(stem) = path.file_stem().map(|s| s.to_string_lossy().into_owned()) else {
                    continue;
                };
                if f.owned == Some(true)
                    && !stem.contains(held)
                    && f.reader.last_named() == Some(held)
                {
                    facts.push(crate::supervisor::MovedFact {
                        agent: id.clone(),
                        held: held.to_string(),
                        moved: stem,
                        modified_ms: f.written_ms,
                    });
                }
            }
        }
        looked.sort();
        (looked, facts)
    }

    /// ADR-0150: the files that are each live agent's own session (the directory its lines record is the agent's, and its tokens count
    /// for this agent: never a peer's file in a shared folder). What `AgentLastReply` reads; no file is looked at here (this runs on the
    /// supervision thread), the reader picks the newest.
    pub fn reply_files(&self) -> HashMap<AgentId, Vec<PathBuf>> {
        self.agents
            .iter()
            .map(|(id, a)| {
                let files: Vec<PathBuf> = a
                    .files
                    .iter()
                    .filter(|(_, f)| f.owned == Some(true) && f.tokens)
                    .map(|(p, _)| p.clone())
                    .collect();
                (id.clone(), files)
            })
            .filter(|(_, files)| !files.is_empty())
            .collect()
    }

    /// The plan windows the last steps read, oldest first (ADR-0091). Only files that are an agent's own count, as for tokens.
    pub fn take_quota(&mut self) -> Vec<(String, QuotaRaw)> {
        std::mem::take(&mut self.quota_out)
    }

    /// One step: follows the targets and returns what new lines added, per agent. Cheap when nothing is due.
    pub fn poll(&mut self, now: Instant, targets: &[Target]) -> Vec<(AgentId, Sample)> {
        let live: HashSet<&AgentId> = targets.iter().map(|t| &t.agent).collect();
        self.agents.retain(|id, _| live.contains(id));
        self.peers = targets.iter().map(Peer::of).collect();
        // A claim whose owner just ended holds against the peers it had then; one with no live guard left is let go.
        for c in self.owners.values_mut() {
            if c.guards.is_none() && !live.contains(&c.owner) {
                c.guards = Some(
                    targets
                        .iter()
                        .filter(|t| t.spec.glob == c.glob && t.worktree == c.worktree)
                        .map(|t| t.agent.clone())
                        .collect(),
                );
            }
        }
        self.owners.retain(|_, c| match &c.guards {
            None => true,
            Some(g) => g.iter().any(|a| live.contains(a)),
        });
        if self.owners.len() > MAX_MATCHES {
            self.owners.retain(|_, c| c.guards.is_none());
        }
        let mut out = Vec::new();
        let Some(home) = self.home.clone() else {
            return out;
        };
        let peers = self.peers.clone();
        for t in targets {
            let from = out.len();
            self.step(now, t, &peers, &home, &mut out);
            catalog_models(&mut out[from..], t);
        }
        out
    }

    /// One last read of agents that just ended, so what they wrote in their final second is not lost. Their state is dropped after.
    pub fn finish(&mut self, now: Instant, targets: &[Target]) -> Vec<(AgentId, Sample)> {
        let mut out = Vec::new();
        let Some(home) = self.home.clone() else {
            return out;
        };
        let peers = self.peers.clone();
        for t in targets {
            if let Some(a) = self.agents.get_mut(&t.agent) {
                a.next_scan = now;
                a.next_read = now;
            }
            let from = out.len();
            self.step(now, t, &peers, &home, &mut out);
            catalog_models(&mut out[from..], t);
            self.agents.remove(&t.agent);
        }
        out
    }

    /// F519060: where `t`'s files go on from when it is first looked at. What the node before kept for this agent, when it is the process
    /// taken up; else, for a
    /// process taken up with nothing kept (the first restart into this version, or a kept record that could not be read), where each
    /// file its glob matches ends now: the node before read what they hold, and starting at 0 would count it all again. A process this
    /// node started reads its files from their start, as before.
    fn resume_of(&mut self, t: &Target, home: &Path) -> HashMap<PathBuf, Resume> {
        let kept = self.kept.remove(&t.agent);
        if !t.taken_up {
            return HashMap::new();
        }
        // Each file its glob matches goes on from its length now, from its metadata (nothing of its content is read here): lines
        // ending past it count. A file the node before kept goes on from what it read instead (lines written meanwhile count once).
        let at_ms = ms_of(SystemTime::now());
        let glob = t.spec.glob.replacen("{home}", &home.to_string_lossy(), 1);
        // With kept reads, a file made after they were kept is a conversation begun while the node was away: not noted, so it
        // counts from its start (agent-69). Where the file system cannot say when a file was made, it is noted.
        let saved_ms = kept.as_ref().map(|(_, saved)| *saved);
        let mut out: HashMap<PathBuf, Resume> = expand(Path::new(&glob))
            .into_iter()
            .filter_map(|path| {
                let meta = std::fs::metadata(&path).ok()?;
                if let (Some(saved), Ok(made)) = (saved_ms, meta.created()) {
                    if ms_of(made) > saved {
                        return None;
                    }
                }
                let len = meta.len();
                let r = Resume {
                    offset: len,
                    prefix_len: 0,
                    prefix: fnv(&[]),
                    kept: None,
                    at_ms,
                };
                Some((path, r))
            })
            .collect();
        // Taken up: the process the node before ran and kept these reads for (a take-up's start bound may not be known, so the agent
        // is what ties them). A process this node started is a new run and reads its files as one.
        if let Some((k, saved_ms)) = kept {
            for f in k.files.into_iter().take(MAX_FILES * 4) {
                let r = Resume {
                    offset: f.offset,
                    prefix_len: f.prefix_len,
                    prefix: f.prefix,
                    kept: Some((f.tokens, f.counted, f.by_lines)),
                    at_ms: saved_ms,
                };
                out.insert(f.path, r);
            }
        }
        out
    }

    fn step(
        &mut self,
        now: Instant,
        t: &Target,
        peers: &[Peer],
        home: &Path,
        out: &mut Vec<(AgentId, Sample)>,
    ) {
        if !self.agents.contains_key(&t.agent) {
            let resume = self.resume_of(t, home);
            self.agents.insert(
                t.agent.clone(),
                AgentUsage {
                    // Its process's start when the supervisor knows it: the watcher may first look seconds later (a slow loop).
                    first_seen: t.started.unwrap_or_else(SystemTime::now),
                    next_scan: now,
                    next_read: now,
                    files: BTreeMap::new(),
                    ignored: HashSet::new(),
                    unnamed: HashMap::new(),
                    session: None,
                    resume,
                },
            );
        }
        let Some(a) = self.agents.get_mut(&t.agent) else {
            return;
        };
        a.session.clone_from(&t.session);
        let peered = has_peer(t, peers);
        let id = t.session.as_deref().filter(|s| s.len() >= MIN_SESSION_ID);
        let named = |path: &Path, id: &str| {
            path.file_name()
                .is_some_and(|n| n.to_string_lossy().contains(id))
        };
        // Whether a file's tokens may count for this agent: always alone in its folder (the directory decides, as before); with a
        // peer only a file named after its own session.
        let counts = |path: &Path| !peered || id.is_some_and(|id| named(path, id));
        if now >= a.next_scan {
            a.next_scan = now + SCAN_EVERY;
            let mut tails = 0;
            let glob = t.spec.glob.replacen("{home}", &home.to_string_lossy(), 1);
            for path in expand(Path::new(&glob)) {
                if a.files.len() >= MAX_FILES {
                    break;
                }
                if a.files.contains_key(&path) || a.ignored.contains(&path) {
                    continue;
                }
                if self.owners.get(&path).is_some_and(|c| c.bars(&t.agent)) {
                    continue;
                }
                // With its id known, a peer's file is not even opened, unless its newest line says it is this agent's (t-12333).
                let unnamed_own = id.filter(|_| peered && !counts(&path));
                if unnamed_own.is_some() && t.spec.session.is_none() {
                    continue;
                }
                let meta = std::fs::metadata(&path).ok();
                let fresh = meta
                    .as_ref()
                    .and_then(|m| m.modified().ok())
                    .is_some_and(|m| m + SLACK >= a.first_seen);
                if let Some(own) = unnamed_own {
                    if !fresh {
                        continue;
                    }
                    let len = meta.as_ref().map_or(0, std::fs::Metadata::len);
                    // At most MAX_TAILS files' ends are read a scan; the others wait for the next one.
                    if a.unnamed.get(&path) == Some(&len) || tails >= MAX_TAILS {
                        continue;
                    }
                    tails += 1;
                    match last_session(&path, &t.spec) {
                        Some(named) if named == own => {
                            a.unnamed.remove(&path);
                            let mut f = FileState::new(t, true, true, false, Some(own));
                            if let Some(r) = a.resume.remove(&path) {
                                f.resume(&path, r);
                            }
                            a.files.insert(path, f);
                        }
                        Some(_) => {
                            a.unnamed.remove(&path);
                            if a.ignored.len() < MAX_MATCHES {
                                a.ignored.insert(path);
                            }
                        }
                        None if a.unnamed.len() < MAX_FILES * 4
                            || a.unnamed.contains_key(&path) =>
                        {
                            a.unnamed.insert(path, len);
                        }
                        None => {}
                    }
                    continue;
                }
                if fresh {
                    let tokens = counts(&path);
                    let mut f = FileState::new(t, tokens, !tokens, false, None);
                    if let Some(r) = a.resume.remove(&path) {
                        f.resume(&path, r);
                    }
                    a.files.insert(path, f);
                }
            }
        }
        if now < a.next_read {
            return;
        }
        a.next_read = now + READ_EVERY;
        let mut drop_files = Vec::new();
        // A file taken while this agent was alone is looked at again once a peer is there, and a file another agent counted is let go.
        for (path, f) in &mut a.files {
            let own_name = id.is_some_and(|id| named(path, id));
            if self.owners.get(path).is_some_and(|c| c.bars(&t.agent)) {
                drop_files.push(path.clone());
            } else if let Some(taken) = &f.by_lines {
                // Its lines say whose it is (t-12333), and only the lines that name the session it was taken for count: an agent that
                // runs under another id now (a resume) lets it go.
                if id != Some(taken.as_str()) {
                    drop_files.push(path.clone());
                }
            } else if f.tokens && !counts(path) {
                if let Some(own) = id {
                    // t-12333: a file taken while the agent was alone whose newest line names its session (a conversation the tool
                    // moved into a new file) stays its own when a peer comes, read on from where it is: nothing is counted twice.
                    if t.spec.session.is_some()
                        && last_session(path, &t.spec).as_deref() == Some(own)
                    {
                        f.by_lines = Some(own.to_string());
                        f.reader.set_only_session(own);
                    } else {
                        drop_files.push(path.clone());
                    }
                } else {
                    f.tokens = false;
                    f.ambiguous = true;
                    f.pending.clear();
                }
            } else if !f.tokens && id.is_some() && !own_name {
                // Its id is known now and this is not its file: the slot goes to its own.
                drop_files.push(path.clone());
            } else if !f.tokens && own_name {
                // Named after its own session: its tokens count. Nobody counted them while it was unclear whose the file is (an agent
                // with its id skips another's file; one without counts none), so a file this agent never counted is read again from
                // its start; one it counted before goes on from where it is.
                if f.counted {
                    f.tokens = true;
                } else {
                    // F519060: what a node before counted of it stays counted (agent-69).
                    let skip_until = f.skip_until;
                    *f = FileState::new(t, true, true, false, None);
                    f.skip_until = skip_until;
                }
            } else if !f.tokens && !f.ambiguous && counts(path) {
                f.tokens = true;
            }
        }
        let mut budget = READ_BUDGET;
        for (path, f) in &mut a.files {
            if budget == 0 {
                break;
            }
            if drop_files.contains(path) {
                continue;
            }
            let mut quota = Vec::new();
            let samples = read_new(path, f, &mut budget, t, &mut quota);
            self.quota_out
                .extend(quota.into_iter().map(|q| (t.tool.clone(), q)));
            if f.owned == Some(false) || f.vanished {
                drop_files.push(path.clone());
            }
            if f.tokens {
                f.counted |= !samples.is_empty();
                if f.owned == Some(true) {
                    self.owners.entry(path.clone()).or_insert_with(|| Claim {
                        owner: t.agent.clone(),
                        glob: t.spec.glob.clone(),
                        worktree: t.worktree.clone(),
                        guards: None,
                    });
                }
                self.dirty |= !samples.is_empty();
                out.extend(samples.into_iter().map(|s| (t.agent.clone(), s)));
            }
        }
        for p in drop_files {
            a.files.remove(&p);
            if a.ignored.len() < MAX_MATCHES {
                a.ignored.insert(p);
            }
        }
    }
}

/// Whether another live agent reads the same files in the same folder, so the folder alone cannot say which session is whose.
/// Compared as written: no file system lookup here, on the node's supervision thread (see the module's known limits).
fn has_peer(t: &Target, peers: &[Peer]) -> bool {
    peers
        .iter()
        .any(|p| p.agent != t.agent && p.glob == t.spec.glob && p.worktree == t.worktree)
}

/// Reads what was appended to one file and returns the samples that are the agent's.
fn read_new(
    path: &Path,
    f: &mut FileState,
    budget: &mut u64,
    target: &Target,
    quota_out: &mut Vec<QuotaRaw>,
) -> Vec<Sample> {
    let worktree = &target.worktree;
    let mut file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(e) => {
            // t-12337 (agent-249): a file the tool removed is let go, so nothing read from it before is offered again.
            f.vanished = e.kind() == std::io::ErrorKind::NotFound;
            return Vec::new();
        }
    };
    let len = file.metadata().map_or(0, |m| m.len());
    // Shorter than what a node before counted of it (or noted): written anew since, so nothing of it was counted (agent-69).
    if len < f.skip_until {
        f.skip_until = 0;
    }
    if len < f.offset {
        // Truncated or replaced: start over.
        let taken = f.by_lines.clone();
        *f = FileState::new(target, f.tokens, f.ambiguous, f.counted, taken.as_deref());
    }
    let want = (len - f.offset).min(*budget);
    if want == 0 || file.seek(SeekFrom::Start(f.offset)).is_err() {
        return Vec::new();
    }
    let mut buf = Vec::new();
    if file.take(want).read_to_end(&mut buf).is_err() {
        return Vec::new();
    }
    f.offset += buf.len() as u64;
    let replaying = !f.caught_up;
    f.caught_up = f.offset >= len;
    let first_window = quota_out.len();
    let now_ms = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    let file_ms = file_time_ms(path).unwrap_or(now_ms).min(now_ms);
    f.written_ms = file_ms;
    *budget = budget.saturating_sub(buf.len() as u64);
    let mut data = std::mem::take(&mut f.partial);
    // Where `data` starts in the file (F519060: a line ending at or before `skip_until` is not counted again).
    let data_at = f.offset - buf.len() as u64 - data.len() as u64;
    data.extend_from_slice(&buf);
    let mut out = Vec::new();
    let mut start = 0;
    while let Some(nl) = data[start..].iter().position(|b| *b == b'\n') {
        let line = &data[start..start + nl];
        start += nl + 1;
        let counted_before = data_at + start as u64 <= f.skip_until;
        let Ok(line) = std::str::from_utf8(line) else {
            continue;
        };
        let sample = f.reader.line(line);
        // Stamped when read: a replayed line with the time it says (or the file's), a live line with now; never later than now.
        let windows: Vec<QuotaRaw> = f
            .reader
            .take_quota()
            .into_iter()
            .map(|mut w| {
                w.line_ms = Some(if replaying {
                    w.line_ms.unwrap_or(file_ms).min(now_ms)
                } else {
                    now_ms
                });
                w
            })
            .collect();
        if f.owned.is_none() {
            if let Some(cwd) = f.reader.cwd() {
                f.owned = Some(same_dir(cwd, worktree));
                if f.owned == Some(true) {
                    out.append(&mut f.pending);
                    quota_out.append(&mut f.pending_quota);
                }
            }
        }
        match f.owned {
            Some(true) => quota_out.extend(windows),
            None => {
                f.pending_quota.extend(windows);
                let extra = f.pending_quota.len().saturating_sub(MAX_PENDING_QUOTA);
                f.pending_quota.drain(..extra);
            }
            Some(false) => {}
        }
        match (f.owned, sample) {
            (Some(false), _) => return Vec::new(),
            (_, Some(_)) if counted_before => {}
            (Some(true), Some(s)) => out.push(s),
            (None, Some(s)) if f.pending.len() < MAX_PENDING => f.pending.push(s),
            _ => {}
        }
    }
    // What follows the last newline waits for the rest of its line (a line longer than the limit is dropped).
    if data.len() - start <= MAX_LINE {
        f.partial = data[start..].to_vec();
    }
    if replaying {
        // Only the last report of each window is news; the ones before it were superseded in the file.
        let mut last: Vec<QuotaRaw> = Vec::new();
        for w in quota_out.drain(first_window..) {
            match last.iter_mut().find(|l| l.minutes == w.minutes) {
                Some(l) => *l = w,
                None => last.push(w),
            }
        }
        quota_out.extend(last);
    }
    out
}

/// Bytes read from a file's end to find the session its newest line names (t-12333).
const TAIL_BYTES: u64 = 512 * 1024;
/// Files whose ends are read in one scan of one agent (t-12333): at most 2 MiB every [`SCAN_EVERY`].
const MAX_TAILS: usize = 4;

/// t-12333: the session the newest line of `path` that names one says it was written for ([`UsageFile::session`]; a copy of an
/// earlier session's line says nothing). Reads at most [`TAIL_BYTES`] from the end; `None` when no whole line there names one.
fn last_session(path: &Path, spec: &UsageFile) -> Option<String> {
    let mut file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let from = len.saturating_sub(TAIL_BYTES);
    file.seek(SeekFrom::Start(from)).ok()?;
    let mut buf = Vec::new();
    file.take(len - from).read_to_end(&mut buf).ok()?;
    let mut lines: Vec<&[u8]> = buf.split(|b| *b == b'\n').collect();
    // A read that did not start at the file's start begins inside a line.
    if from > 0 && !lines.is_empty() {
        lines.remove(0);
    }
    lines
        .into_iter()
        .rev()
        .filter_map(|l| std::str::from_utf8(l).ok())
        .find_map(|l| FileReader::session_of(spec, l))
}

/// When the file was last written, in milliseconds since the Unix epoch.
pub fn file_time_ms(path: &Path) -> Option<u64> {
    let t = std::fs::metadata(path).ok()?.modified().ok()?;
    Some(t.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_millis() as u64)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use agora_adapters::manifest::{UsageMode, UsageSelect};
    use std::io::Write;

    fn spec() -> UsageFile {
        UsageFile {
            glob: "{home}/logs/*/*.jsonl".into(),
            format: Some("jsonl".into()),
            select: Some(UsageSelect {
                path: "type".into(),
                equals: "assistant".into(),
            }),
            cwd: "cwd".into(),
            model: "model".into(),
            input: "in".into(),
            output: "out".into(),
            cache_read: None,
            cache_write: None,
            dedupe: Some("id".into()),
            mode: UsageMode::Delta,
            session: None,
            copy: None,
        }
    }

    /// Built with serde_json: a Windows path has backslashes that a hand-written JSON string would not escape.
    fn line(cwd: &str, id: &str, i: u64, o: u64) -> String {
        serde_json::json!({"type":"assistant","cwd":cwd,"model":"m","id":id,"in":i,"out":o})
            .to_string()
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("agora-usage-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("logs/p")).unwrap();
        d
    }

    fn target(agent: &str, worktree: &Path) -> Target {
        Target {
            agent: AgentId::new(agent),
            worktree: worktree.to_path_buf(),
            spec: spec(),
            tool: "t".into(),
            quota: None,
            session: None,
            model_map: BTreeMap::new(),
            started: None,
            taken_up: false,
        }
    }

    /// Polls far enough apart in (fake) time that every step is due.
    fn step(w: &mut UsageWatcher, t: &[Target], n: u64) -> Vec<(AgentId, Sample)> {
        w.poll(Instant::now() + Duration::from_secs(10 * n), t)
    }

    #[test]
    fn globs_match_within_one_component() {
        assert!(wild("*.jsonl", "a.jsonl"));
        assert!(wild("rollout-*-x.jsonl", "rollout-2026-x.jsonl"));
        assert!(!wild("*.jsonl", "a.json"));
        assert!(!wild("a*b*c", "ac"));
        assert!(wild("*", "anything"));
        let d = tmp("glob");
        std::fs::write(d.join("logs/p/a.jsonl"), "").unwrap();
        std::fs::write(d.join("logs/p/a.txt"), "").unwrap();
        let found = expand(&d.join("logs/*/*.jsonl"));
        assert_eq!(found, vec![d.join("logs/p/a.jsonl")]);
        let _ = std::fs::remove_dir_all(d);
    }

    /// F519060 (t-13705): the process a node restart takes up, with its start bound as the ledger kept it.
    fn taken_up(agent: &str, worktree: &Path, started: SystemTime) -> Target {
        Target {
            started: Some(started),
            taken_up: true,
            ..target(agent, worktree)
        }
    }

    fn tokens(samples: &[(AgentId, Sample)]) -> (u64, u64) {
        samples
            .iter()
            .fold((0, 0), |(i, o), (_, s)| (i + s.input, o + s.output))
    }

    fn append(path: &Path, text: &str) {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .unwrap();
        f.write_all(text.as_bytes()).unwrap();
    }

    /// F519060: a node that restarts under a running agent goes on from what the node before kept of its file, counts the lines
    /// written while it was away, and counts none twice.
    #[test]
    fn a_taken_up_agent_goes_on_from_what_was_kept_and_counts_no_line_twice() {
        let d = tmp("kept");
        let work = d.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let cwd = work.to_string_lossy().into_owned();
        let file = d.join("logs/p/own.jsonl");
        let started = SystemTime::now() - Duration::from_secs(60);
        append(
            &file,
            &format!("{}\n{}\n", line(&cwd, "m1", 7, 3), line(&cwd, "m2", 1, 1)),
        );
        let first = Target {
            started: Some(started),
            ..target("a1", &work)
        };
        let mut w = UsageWatcher::new(Some(d.clone()));
        assert_eq!(
            tokens(&step(&mut w, std::slice::from_ref(&first), 0)),
            (8, 4)
        );
        assert!(w.take_dirty());
        let kept = w.kept(&|_| true);
        assert_eq!(
            kept["a1"].files[0].offset,
            std::fs::metadata(&file).unwrap().len()
        );
        // The node is away: the tool writes a line meanwhile; then the next node takes the agent up.
        append(&file, &format!("{}\n", line(&cwd, "m3", 5, 5)));
        let mut w = UsageWatcher::new(Some(d.clone())).with_kept(kept, ms_of(SystemTime::now()));
        let t = [taken_up("a1", &work, started)];
        let mut got = tokens(&step(&mut w, &t, 0));
        append(&file, &format!("{}\n", line(&cwd, "m4", 2, 2)));
        let more = tokens(&step(&mut w, &t, 1));
        got = (got.0 + more.0, got.1 + more.1);
        assert_eq!(
            got,
            (7, 7),
            "only the lines written since the last read count, each once"
        );
        let _ = std::fs::remove_dir_all(d);
    }

    /// F519060 (agent-305's MUST 3): two restarts in a row. An agent idle since the first restart (its file waiting to be written to)
    /// keeps its kept read through the second, while another agent counts; its line written during the second pause counts once.
    #[test]
    fn two_restarts_in_a_row_keep_an_idle_agents_read() {
        let d = tmp("twice");
        let work = d.join("work");
        std::fs::create_dir_all(d.join("logs/q")).unwrap();
        std::fs::create_dir_all(&work).unwrap();
        let cwd = work.to_string_lossy().into_owned();
        let (busy, idle) = (d.join("logs/p/busy.jsonl"), d.join("logs/q/idle.jsonl"));
        let started = SystemTime::now() - Duration::from_secs(60);
        append(&busy, &format!("{}\n", line(&cwd, "b1", 1, 1)));
        append(&idle, &format!("{}\n", line(&cwd, "i1", 2, 2)));
        let own = |agent: &str, glob: &str| Target {
            spec: UsageFile {
                glob: glob.into(),
                ..spec()
            },
            started: Some(started),
            ..target(agent, &work)
        };
        let up = |agent: &str, glob: &str| Target {
            taken_up: true,
            started: None,
            ..own(agent, glob)
        };
        let mut w = UsageWatcher::new(Some(d.clone()));
        let first = [
            own("busy", "{home}/logs/p/*.jsonl"),
            own("idle", "{home}/logs/q/*.jsonl"),
        ];
        assert_eq!(tokens(&step(&mut w, &first, 0)), (3, 3));
        let kept = w.kept(&|_| true);
        // First restart, a while later (past the watcher's slack): the idle agent's file is not written to; the busy one's is.
        std::thread::sleep(SLACK + Duration::from_millis(500));
        let mut w = UsageWatcher::new(Some(d.clone())).with_kept(kept, ms_of(SystemTime::now()));
        let again = [
            up("busy", "{home}/logs/p/*.jsonl"),
            up("idle", "{home}/logs/q/*.jsonl"),
        ];
        assert_eq!(tokens(&step(&mut w, &again, 0)), (0, 0));
        append(&busy, &format!("{}\n", line(&cwd, "b2", 4, 4)));
        assert_eq!(tokens(&step(&mut w, &again, 1)), (4, 4));
        let kept = w.kept(&|_| true);
        // Second pause: the idle agent writes; second restart.
        append(&idle, &format!("{}\n", line(&cwd, "i2", 8, 8)));
        let mut w = UsageWatcher::new(Some(d.clone())).with_kept(kept, ms_of(SystemTime::now()));
        let mut got = tokens(&step(&mut w, &again, 0));
        let more = tokens(&step(&mut w, &again, 1));
        got = (got.0 + more.0, got.1 + more.1);
        assert_eq!(
            got,
            (8, 8),
            "the idle agent's line written in the second pause counts once"
        );
        let _ = std::fs::remove_dir_all(d);
    }

    /// F519060 (agent-305): the first look after the first restart into this version, measured: 160 session files of about 256 KB and
    /// ten taken-up agents with nothing kept, then what one keep reads and writes, then the look that takes up the files written to.
    #[test]
    #[ignore = "a measurement: run by hand with --ignored --nocapture"]
    fn measure_first_look_and_keep() {
        let d = tmp("measure");
        // Ten agents, each in a folder of its own; 160 sessions under the tool's one folder, ten of them the agents' own.
        let works: Vec<PathBuf> = (0..10).map(|i| d.join(format!("work{i}"))).collect();
        for w in &works {
            std::fs::create_dir_all(w).unwrap();
        }
        let body = |cwd: &str| -> String {
            (0..2400)
                .map(|i| format!("{}\n", line(cwd, &format!("m{i}"), 1, 1)))
                .collect()
        };
        // The sessions of days before: written an hour ago, so the first look notes their lengths and reads none of them.
        let old = SystemTime::now() - Duration::from_secs(3600);
        for n in 0..160 {
            let cwd = works
                .get(n)
                .map_or_else(|| d.join("elsewhere"), Clone::clone)
                .to_string_lossy()
                .into_owned();
            let path = d.join(format!("logs/p/s{n:03}.jsonl"));
            std::fs::write(&path, body(&cwd)).unwrap();
            std::fs::File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(old)
                .unwrap();
        }
        let size = std::fs::metadata(d.join("logs/p/s000.jsonl"))
            .unwrap()
            .len();
        let agents: Vec<Target> = (0..10)
            .map(|i| Target {
                taken_up: true,
                ..target(&format!("a{i}"), &works[i])
            })
            .collect();
        let mut w = UsageWatcher::new(Some(d.clone()));
        let start = Instant::now();
        let _ = step(&mut w, &agents, 0);
        let first = start.elapsed();
        let start = Instant::now();
        let kept = w.kept(&|_| true);
        let bytes = serde_json::to_vec(&kept).unwrap();
        agora_platform::write_private_quick(&d.join(KEPT_FILE), &bytes).unwrap();
        let keep = start.elapsed();
        eprintln!(
            "MEASURE 160 files of {size} bytes, 10 taken-up agents with nothing kept: first look {first:?}; one keep {keep:?} ({} bytes)",
            bytes.len()
        );
        // Then each agent's tool writes a line to its own file: the next looks take those files up, read them to their noted length
        // (not counted; at most 1 MiB a second per agent) and count the new line once.
        for (i, work) in works.iter().enumerate() {
            append(
                &d.join(format!("logs/p/s{i:03}.jsonl")),
                &format!(
                    "{}\n",
                    line(&work.to_string_lossy(), &format!("n{i}"), 1, 1)
                ),
            );
        }
        let start = Instant::now();
        let mut counted = tokens(&step(&mut w, &agents, 1));
        let next = start.elapsed();
        // Each agent follows 4 files at a time: with all ten written at once it takes its own up once the others' are let go.
        for n in 2..6 {
            let more = tokens(&step(&mut w, &agents, n));
            counted = (counted.0 + more.0, counted.1 + more.1);
        }
        eprintln!("MEASURE the next look, ten files written to: {next:?}; counted in five looks {counted:?}");
        assert_eq!(
            counted,
            (10, 10),
            "each agent's new line once, nothing of before"
        );
        let _ = std::fs::remove_dir_all(d);
    }

    /// agent-69's PROOF 1 (F519060 review): an agent idle over two restarts; the second node counts another agent and keeps, then a
    /// third takes both up.
    #[test]
    fn proof_kept_survives_a_second_restart_while_idle() {
        let d = tmp("proof-idle");
        let work = d.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let cwd = work.to_string_lossy().into_owned();
        let file = d.join("logs/p/own.jsonl");
        append(&file, &format!("{}\n", line(&cwd, "m1", 7, 3)));
        let mut w = UsageWatcher::new(Some(d.clone()));
        let first = target("a1", &work);
        assert_eq!(
            tokens(&step(&mut w, std::slice::from_ref(&first), 0)),
            (7, 3)
        );
        let k1 = w.kept(&|_| true);
        assert_eq!(k1.len(), 1);
        std::fs::File::options()
            .append(true)
            .open(&file)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(60))
            .unwrap();
        let t = [Target {
            taken_up: true,
            ..target("a1", &work)
        }];
        let mut w =
            UsageWatcher::new(Some(d.clone())).with_kept(k1.clone(), ms_of(SystemTime::now()));
        assert_eq!(tokens(&step(&mut w, &t, 0)), (0, 0));
        assert_eq!(
            w.kept(&|_| true).keys().collect::<Vec<_>>(),
            k1.keys().collect::<Vec<_>>(),
            "PROOF1 kept lost while idle"
        );
        let _ = std::fs::remove_dir_all(d);
    }

    /// agent-69's PROOF 2 (F519060 review): two files of one agent, only one written after the first restart; the other after the
    /// second.
    #[test]
    fn proof_a_second_file_is_not_counted_again_after_two_restarts() {
        let d = tmp("proof-two");
        let work = d.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let cwd = work.to_string_lossy().into_owned();
        let (a, b) = (d.join("logs/p/a.jsonl"), d.join("logs/p/b.jsonl"));
        append(&a, &format!("{}\n", line(&cwd, "m1", 7, 3)));
        append(&b, &format!("{}\n", line(&cwd, "n1", 100, 100)));
        let mut w = UsageWatcher::new(Some(d.clone()));
        assert_eq!(tokens(&step(&mut w, &[target("a1", &work)], 0)), (107, 103));
        let k = w.kept(&|_| true);
        assert_eq!(k["a1"].files.len(), 2);
        let old = |p: &Path| {
            std::fs::File::options()
                .append(true)
                .open(p)
                .unwrap()
                .set_modified(SystemTime::now() - Duration::from_secs(60))
                .unwrap()
        };
        old(&a);
        old(&b);
        let t = [Target {
            taken_up: true,
            ..target("a1", &work)
        }];
        append(&a, &format!("{}\n", line(&cwd, "m2", 1, 1)));
        let mut w = UsageWatcher::new(Some(d.clone())).with_kept(k, ms_of(SystemTime::now()));
        assert_eq!(tokens(&step(&mut w, &t, 0)), (1, 1));
        let k = w.kept(&|_| true);
        old(&a);
        append(&b, &format!("{}\n", line(&cwd, "n2", 1, 1)));
        let mut w = UsageWatcher::new(Some(d.clone())).with_kept(k, ms_of(SystemTime::now()));
        assert_eq!(tokens(&step(&mut w, &t, 0)), (1, 1), "PROOF2 counted again");
        let _ = std::fs::remove_dir_all(d);
    }

    /// agent-69's MUST 2 (F519060 review): a kept file larger than one round's read budget is read again over several rounds; kept
    /// meanwhile, it keeps the point the node before reached, not the point the reading again has come to.
    #[test]
    fn a_file_kept_while_read_again_keeps_the_point_reached_before() {
        let d = tmp("reread");
        let work = d.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let cwd = work.to_string_lossy().into_owned();
        let file = d.join("logs/p/own.jsonl");
        let big: String = (0..30_000)
            .map(|i| format!("{}\n", line(&cwd, &format!("m{i}"), 1, 0)))
            .collect();
        append(&file, &big);
        assert!(std::fs::metadata(&file).unwrap().len() > 2 * READ_BUDGET);
        let mut w = UsageWatcher::new(Some(d.clone()));
        let first = [target("a1", &work)];
        let mut n = 0;
        while tokens(&step(&mut w, &first, n)) != (0, 0) || n == 0 {
            n += 1;
        }
        let k = w.kept(&|_| true);
        let t = [Target {
            taken_up: true,
            ..target("a1", &work)
        }];
        append(&file, &format!("{}\n", line(&cwd, "new1", 5, 5)));
        let mut w =
            UsageWatcher::new(Some(d.clone())).with_kept(k.clone(), ms_of(SystemTime::now()));
        let _ = step(&mut w, &t, 0);
        let again = w.kept(&|_| true);
        assert!(
            again["a1"].files[0].offset >= k["a1"].files[0].offset,
            "kept below the point reached before"
        );
        // A restart now: only what came after counts, once.
        append(&file, &format!("{}\n", line(&cwd, "new2", 7, 7)));
        let mut w = UsageWatcher::new(Some(d.clone())).with_kept(again, ms_of(SystemTime::now()));
        let mut got = (0, 0);
        for n in 0..8 {
            let more = tokens(&step(&mut w, &t, n));
            got = (got.0 + more.0, got.1 + more.1);
        }
        assert!(got == (12, 12) || got == (7, 7), "counted again: {got:?}");
        let _ = std::fs::remove_dir_all(d);
    }

    /// agent-69's SHOULD 2 (F519060 review): two taken-up agents in one folder, nothing kept; one's session becomes known only later. Its
    /// file is then read from its start for whose lines are whose, but what the node before counted of it stays counted.
    #[test]
    fn a_session_known_later_does_not_count_a_taken_up_file_again() {
        let d = tmp("known-later");
        let work = d.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let cwd = work.to_string_lossy().into_owned();
        let file = d.join("logs/p/sessionaaaa1.jsonl");
        append(
            &file,
            &format!("{}\n{}\n", line(&cwd, "m1", 7, 3), line(&cwd, "m2", 9, 9)),
        );
        let up = |agent: &str, session: Option<&str>| Target {
            taken_up: true,
            session: session.map(str::to_string),
            ..target(agent, &work)
        };
        let mut w = UsageWatcher::new(Some(d.clone()));
        let both = [up("a1", None), up("a2", None)];
        assert_eq!(tokens(&step(&mut w, &both, 0)), (0, 0));
        append(&file, &format!("{}\n", line(&cwd, "new1", 5, 5)));
        assert_eq!(
            tokens(&step(&mut w, &both, 1)),
            (0, 0),
            "nobody's while it is unclear whose"
        );
        let known = [up("a1", Some("sessionaaaa1")), up("a2", None)];
        let mut got = (0, 0);
        for n in 2..5 {
            let more = tokens(&step(&mut w, &known, n));
            got = (got.0 + more.0, got.1 + more.1);
        }
        assert_eq!(
            got,
            (5, 5),
            "only the line written after the restart counts"
        );
        let _ = std::fs::remove_dir_all(d);
    }

    /// agent-305 (F519060 v2): a kept file that is now shorter than what was read of it was written anew: its new lines count at once.
    #[test]
    fn a_kept_file_now_shorter_counts_its_new_lines_at_once() {
        let d = tmp("shorter");
        let work = d.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let cwd = work.to_string_lossy().into_owned();
        let file = d.join("logs/p/own.jsonl");
        append(
            &file,
            &format!(
                "{}\n{}\n{}\n",
                line(&cwd, "m1", 7, 3),
                line(&cwd, "m2", 7, 3),
                line(&cwd, "m3", 7, 3)
            ),
        );
        let mut w = UsageWatcher::new(Some(d.clone()));
        assert_eq!(tokens(&step(&mut w, &[target("a1", &work)], 0)), (21, 9));
        let kept = w.kept(&|_| true);
        let saved = ms_of(SystemTime::now());
        // Written anew under its name, shorter, with a time not later than the keep (a clock that moved back, or the same second).
        std::fs::write(&file, format!("{}\n", line(&cwd, "n1", 4, 4))).unwrap();
        std::fs::File::options()
            .append(true)
            .open(&file)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(60))
            .unwrap();
        let t = [Target {
            taken_up: true,
            ..target("a1", &work)
        }];
        let mut w = UsageWatcher::new(Some(d.clone())).with_kept(kept, saved);
        append(&file, &format!("{}\n", line(&cwd, "n2", 1, 1)));
        let mut got = (0, 0);
        for n in 0..3 {
            let more = tokens(&step(&mut w, &t, n));
            got = (got.0 + more.0, got.1 + more.1);
        }
        assert_eq!(got, (5, 5), "the file written anew counts from its start");
        let _ = std::fs::remove_dir_all(d);
    }

    /// agent-69's proof 3 (F519060 v2): a conversation begun while the node was away counts from its start.
    #[test]
    fn proof3_a_session_begun_while_the_node_was_away_counts() {
        let d = tmp("proof3");
        let work = d.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let cwd = work.to_string_lossy().into_owned();
        append(
            &d.join("logs/p/a.jsonl"),
            &format!("{}\n", line(&cwd, "m1", 7, 3)),
        );
        let mut w = UsageWatcher::new(Some(d.clone()));
        assert_eq!(tokens(&step(&mut w, &[target("a1", &work)], 0)), (7, 3));
        let k = w.kept(&|_| true);
        let saved = ms_of(SystemTime::now());
        std::thread::sleep(Duration::from_millis(50));
        append(
            &d.join("logs/p/b.jsonl"),
            &format!("{}\n", line(&cwd, "n1", 5, 5)),
        );
        let mut w = UsageWatcher::new(Some(d.clone())).with_kept(k, saved);
        let t = [Target {
            taken_up: true,
            ..target("a1", &work)
        }];
        assert_eq!(
            tokens(&step(&mut w, &t, 0)),
            (5, 5),
            "proof3: the new session's line"
        );
        let _ = std::fs::remove_dir_all(d);
    }

    /// agent-69's proof 4 (F519060 v2): a file whose length was only noted, then written anew shorter, counts from its start.
    #[test]
    fn proof4_a_noted_file_written_anew_shorter_counts() {
        let d = tmp("proof4");
        let work = d.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let cwd = work.to_string_lossy().into_owned();
        let file = d.join("logs/p/a.jsonl");
        let lines: String = (0..20)
            .map(|i| format!("{}\n", line(&cwd, &format!("m{i}"), 1, 1)))
            .collect();
        append(&file, &lines);
        std::fs::File::options()
            .append(true)
            .open(&file)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(60))
            .unwrap();
        let mut w = UsageWatcher::new(Some(d.clone()));
        let t = [Target {
            taken_up: true,
            ..target("a1", &work)
        }];
        assert_eq!(tokens(&step(&mut w, &t, 0)), (0, 0));
        std::fs::write(&file, format!("{}\n", line(&cwd, "z1", 4, 4))).unwrap();
        let mut got = (0, 0);
        for n in 1..4 {
            let more = tokens(&step(&mut w, &t, n));
            got = (got.0 + more.0, got.1 + more.1);
        }
        assert_eq!(got, (4, 4), "proof4: the file written anew");
        let _ = std::fs::remove_dir_all(d);
    }

    /// F519060: with nothing kept (the first restart into this version), a taken-up agent's files go on from where they end when this
    /// node first looks, never from their start; a last line still being written counts once it is whole.
    #[test]
    fn a_taken_up_agent_with_nothing_kept_starts_at_its_files_end() {
        let d = tmp("at-end");
        let work = d.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let cwd = work.to_string_lossy().into_owned();
        let file = d.join("logs/p/own.jsonl");
        let started = SystemTime::now() - Duration::from_secs(60);
        let half = line(&cwd, "m3", 5, 5);
        let (head, tail) = half.split_at(10);
        append(
            &file,
            &format!(
                "{}\n{}\n{head}",
                line(&cwd, "m1", 7, 3),
                line(&cwd, "m2", 1, 1)
            ),
        );
        let mut w = UsageWatcher::new(Some(d.clone()));
        let t = [taken_up("a1", &work, started)];
        assert_eq!(
            tokens(&step(&mut w, &t, 0)),
            (0, 0),
            "what the node before read is not counted again"
        );
        append(&file, &format!("{tail}\n{}\n", line(&cwd, "m4", 2, 2)));
        assert_eq!(tokens(&step(&mut w, &t, 1)), (7, 7));
        // A process this node started reads its file from the start, as before.
        let mut fresh = UsageWatcher::new(Some(d.clone()));
        let started_here = [Target {
            started: Some(started),
            ..target("a2", &work)
        }];
        assert_eq!(tokens(&step(&mut fresh, &started_here, 0)), (15, 11));
        let _ = std::fs::remove_dir_all(d);
    }

    /// F519060: a kept file written anew under its name counts from its start when written after it was kept; a new process of the agent
    /// (another start bound) does not take the kept reads of the one before.
    #[test]
    fn kept_reads_hold_for_the_same_file_and_the_same_process_only() {
        let d = tmp("kept-anew");
        let work = d.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let cwd = work.to_string_lossy().into_owned();
        let file = d.join("logs/p/own.jsonl");
        let started = SystemTime::now() - Duration::from_secs(60);
        append(&file, &format!("{}\n", line(&cwd, "m1", 7, 3)));
        let mut w = UsageWatcher::new(Some(d.clone()));
        assert_eq!(
            tokens(&step(
                &mut w,
                &[Target {
                    started: Some(started),
                    ..target("a1", &work)
                }],
                0
            )),
            (7, 3)
        );
        let kept = w.kept(&|_| true);
        let saved = ms_of(SystemTime::now()) - 1000;
        // Written anew (another first line), after it was kept: counted from its start.
        std::fs::write(&file, format!("{}\n", line(&cwd, "n1", 4, 4))).unwrap();
        let mut w = UsageWatcher::new(Some(d.clone())).with_kept(kept.clone(), saved);
        assert_eq!(
            tokens(&step(&mut w, &[taken_up("a1", &work, started)], 0)),
            (4, 4)
        );
        // Another process of the agent (a restart): its file is read as one of a new run.
        let mut w = UsageWatcher::new(Some(d.clone())).with_kept(kept, saved);
        let later = Target {
            started: Some(started + Duration::from_secs(30)),
            ..target("a1", &work)
        };
        assert_eq!(tokens(&step(&mut w, &[later], 0)), (4, 4));
        let _ = std::fs::remove_dir_all(d);
    }

    /// Audit F1380: past the cap of matches the newest files are kept, so a running agent's file is never cut because the directory
    /// happened to list it last (a user with thousands of old sessions).
    #[test]
    fn past_the_cap_of_matches_the_newest_files_are_kept() {
        let d = tmp("cap");
        let base = SystemTime::UNIX_EPOCH + Duration::from_secs(1_577_836_800);
        let mut i = 0;
        for dir in 0..30 {
            std::fs::create_dir_all(d.join(format!("logs/d{dir:02}"))).unwrap();
            for k in 0..70 {
                let f = std::fs::File::create(d.join(format!("logs/d{dir:02}/old-{k:02}.jsonl")))
                    .unwrap();
                f.set_modified(base + Duration::from_secs(i)).unwrap();
                i += 1;
            }
        }
        // The folder listed last, so without a choice its files are the ones past the cap.
        let last = std::fs::read_dir(d.join("logs"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .last()
            .unwrap();
        let work = d.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let mut w = UsageWatcher::new(Some(d.clone()));
        let t = [target("a1", &work)];
        step(&mut w, &t, 0);
        std::fs::write(
            last.join("own.jsonl"),
            format!("{}\n", line(&work.to_string_lossy(), "m1", 7, 3)),
        )
        .unwrap();
        let found = expand(&d.join("logs/*/*.jsonl"));
        assert_eq!(found.len(), MAX_MATCHES);
        assert!(found.contains(&last.join("own.jsonl")));
        // The oldest are the ones left out.
        assert!(!found.contains(&d.join("logs/d00/old-00.jsonl")));
        let got = step(&mut w, &t, 1);
        assert_eq!(got.len(), 1, "{got:?}");
        assert_eq!(got[0].1.input, 7);
        let _ = std::fs::remove_dir_all(d);
    }

    /// Load-flake pass: a file the agent wrote at once counts for it when the watcher first looks seconds later (a slow supervision
    /// loop), by the start the supervisor gives: in a poll, and in the last read of an agent that ended before any poll.
    #[test]
    fn a_file_written_at_the_start_counts_when_the_watcher_first_looks_late() {
        let d = tmp("late");
        let work = d.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let started = SystemTime::now() - Duration::from_secs(6);
        let write = |name: &str| {
            let path = d.join(format!("logs/p/{name}.jsonl"));
            std::fs::write(
                &path,
                format!("{}\n", line(&work.to_string_lossy(), name, 7, 3)),
            )
            .unwrap();
            std::fs::File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(started + Duration::from_secs(1))
                .unwrap();
        };
        write("polled");
        let mut w = UsageWatcher::new(Some(d.clone()));
        let t = [Target {
            started: Some(started),
            taken_up: false,
            ..target("a1", &work)
        }];
        let got = step(&mut w, &t, 0);
        assert_eq!(got.iter().map(|(_, s)| s.input).sum::<u64>(), 7, "{got:?}");

        std::fs::remove_file(d.join("logs/p/polled.jsonl")).unwrap();
        write("ended");
        let mut w = UsageWatcher::new(Some(d.clone()));
        let t = [Target {
            started: Some(started),
            taken_up: false,
            ..target("a2", &work)
        }];
        let got = w.finish(Instant::now(), &t);
        assert_eq!(got.iter().map(|(_, s)| s.input).sum::<u64>(), 7, "{got:?}");
        let _ = std::fs::remove_dir_all(d);
    }

    /// A resumed agent's session file is older than its new process: the start does not bind it while the tool is silent, and binds it
    /// once the tool writes to it again, read as without a known start (from its start, ADR-0091 decision 4).
    #[test]
    fn a_resumed_session_file_older_than_the_process_binds_once_written_as_before() {
        let run = |started: Option<SystemTime>, name: &str| {
            let d = tmp(name);
            let work = d.join("work");
            std::fs::create_dir_all(&work).unwrap();
            let path = d.join("logs/p/session.jsonl");
            std::fs::write(
                &path,
                format!("{}\n", line(&work.to_string_lossy(), "m1", 4, 1)),
            )
            .unwrap();
            std::fs::File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(SystemTime::now() - Duration::from_secs(3600))
                .unwrap();
            let mut w = UsageWatcher::new(Some(d.clone()));
            let t = [Target {
                started,
                ..target("a1", &work)
            }];
            let silent = step(&mut w, &t, 0);
            assert!(silent.is_empty(), "{silent:?}");
            let mut f = std::fs::OpenOptions::new()
                .append(true)
                .open(&path)
                .unwrap();
            std::io::Write::write_all(
                &mut f,
                format!("{}\n", line(&work.to_string_lossy(), "m2", 7, 3)).as_bytes(),
            )
            .unwrap();
            drop(f);
            let got: Vec<u64> = step(&mut w, &t, 1).iter().map(|(_, s)| s.input).collect();
            let _ = std::fs::remove_dir_all(d);
            got
        };
        let known = run(
            Some(SystemTime::now() - Duration::from_secs(1)),
            "resumed-known",
        );
        assert!(known.contains(&7), "{known:?}");
        assert_eq!(known, run(None, "resumed-unknown"));
    }

    /// ADR-0021: a model the kind's `[usage.model_map]` lists is reported by the catalog's id, also in an ended agent's last read; one
    /// it does not list keeps the agent's id.
    #[test]
    fn the_kinds_model_map_names_the_catalog_model() {
        let d = tmp("model-map");
        let work = d.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let mut w = UsageWatcher::new(Some(d.clone()));
        let mut a = target("a1", &work);
        a.model_map
            .insert("m".to_string(), "example/m-2026".to_string());
        let t = [a];
        assert!(step(&mut w, &t, 0).is_empty());
        let file = d.join("logs/p/s.jsonl");
        let mut f = std::fs::File::create(&file).unwrap();
        writeln!(f, "{}", line(&work.to_string_lossy(), "x1", 4, 1)).unwrap();
        let got = step(&mut w, &t, 1);
        assert_eq!(got.len(), 1, "{got:?}");
        assert_eq!(got[0].1.model, "example/m-2026");
        let other = serde_json::json!({"type":"assistant","cwd":work.to_string_lossy(),"model":"z","id":"x2","in":1,"out":1});
        writeln!(f, "{other}").unwrap();
        let got = w.finish(Instant::now() + Duration::from_secs(100), &t);
        assert_eq!(got.len(), 1, "{got:?}");
        assert_eq!(got[0].1.model, "z", "not in the map: as the agent wrote it");
        // Negative control: without the map the same line keeps its own id.
        let mut w = UsageWatcher::new(Some(d.clone()));
        let plain = [target("a2", &work)];
        let _ = std::fs::remove_file(&file);
        assert!(step(&mut w, &plain, 0).is_empty());
        std::fs::write(
            &file,
            format!("{}\n", line(&work.to_string_lossy(), "x3", 4, 1)),
        )
        .unwrap();
        let got = step(&mut w, &plain, 1);
        assert_eq!(got[0].1.model, "m");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn follows_the_agents_own_file_and_reports_only_new_lines_once() {
        let d = tmp("own");
        let work = d.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let mut w = UsageWatcher::new(Some(d.clone()));
        let t = [target("a1", &work)];
        assert!(step(&mut w, &t, 0).is_empty(), "no file yet");
        let file = d.join("logs/p/s.jsonl");
        let mut f = std::fs::File::create(&file).unwrap();
        writeln!(f, "{}", line(&work.to_string_lossy(), "m1", 10, 2)).unwrap();
        writeln!(f, "{}", line(&work.to_string_lossy(), "m1", 10, 2)).unwrap();
        let got = step(&mut w, &t, 1);
        assert_eq!(got.len(), 1, "{got:?}");
        assert_eq!((got[0].1.input, got[0].1.output), (10, 2));
        assert!(step(&mut w, &t, 2).is_empty(), "nothing new");
        // A line is reported when it is complete, not before.
        let more = line(&work.to_string_lossy(), "m2", 5, 1);
        write!(f, "{}", &more[..20]).unwrap();
        assert!(step(&mut w, &t, 3).is_empty());
        writeln!(f, "{}", &more[20..]).unwrap();
        let got = step(&mut w, &t, 4);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].1.input, 5);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn two_agents_in_one_folder_each_count_only_their_own_session() {
        // ADR-0052: agents run in the selected folder, so two agents of one kind can share it; each writes its own session file.
        let d = tmp("shared");
        let work = d.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let mut w = UsageWatcher::new(Some(d.clone()));
        let one = "11111111-aaaa-4bbb-8ccc-000000000001";
        let two = "22222222-aaaa-4bbb-8ccc-000000000002";
        let with = |agent: &str, id: Option<&str>| Target {
            session: id.map(str::to_string),
            model_map: BTreeMap::new(),
            ..target(agent, &work)
        };
        // The second agent's id is not known yet (Codex: found later, or never when its folder is shared).
        let mut t = [with("a1", Some(one)), with("a2", None)];
        step(&mut w, &t, 0);
        let cwd = work.to_string_lossy();
        std::fs::write(
            d.join(format!("logs/p/{one}.jsonl")),
            format!("{}\n", line(&cwd, "m1", 10, 1)),
        )
        .unwrap();
        std::fs::write(
            d.join(format!("logs/p/rollout-2026-11-21-{two}.jsonl")),
            format!("{}\n", line(&cwd, "m2", 20, 2)),
        )
        .unwrap();
        let got = step(&mut w, &t, 1);
        let total: u64 = got.iter().map(|(_, s)| s.input).sum();
        assert_eq!(
            total, 10,
            "each session counted once at most, and only for its own agent: {got:?}"
        );
        assert!(
            got.iter().all(|(a, s)| a.as_str() == "a1" && s.input == 10),
            "{got:?}"
        );
        // Once its id is known, the second agent counts its own session, and still not the first one's.
        t[1] = with("a2", Some(two));
        let got = step(&mut w, &t, 2);
        assert_eq!(got.len(), 1, "{got:?}");
        assert_eq!((got[0].0.as_str(), got[0].1.input), ("a2", 20));
        // An agent alone in its folder needs no id (unchanged).
        let alone = d.join("alone");
        std::fs::create_dir_all(&alone).unwrap();
        let mut w2 = UsageWatcher::new(Some(d.clone()));
        let t2 = [target("a3", &alone)];
        step(&mut w2, &t2, 0);
        std::fs::write(
            d.join("logs/p/x.jsonl"),
            format!("{}\n", line(&alone.to_string_lossy(), "m3", 5, 1)),
        )
        .unwrap();
        let got = step(&mut w2, &t2, 1);
        assert_eq!(got.iter().map(|(_, s)| s.input).sum::<u64>(), 5, "{got:?}");
        let _ = std::fs::remove_dir_all(d);
    }

    /// t-12333: a running tool moved its conversation into a new file (Claude Code 2.1.352 did at a login change): the new file's
    /// name is a new id, its first lines are copies of the old file's, and its own lines keep the process's id. With a peer in the
    /// folder, the agent counts that file's own lines (with the model they name), the copies count nowhere, and the peer counts none.
    #[test]
    fn a_conversation_moved_into_a_new_file_still_counts_for_its_agent_once() {
        let d = tmp("moved");
        let work = d.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let mut w = UsageWatcher::new(Some(d.clone()));
        let one = "11111111-aaaa-4bbb-8ccc-000000000001";
        let two = "22222222-aaaa-4bbb-8ccc-000000000002";
        let moved = "33333333-aaaa-4bbb-8ccc-000000000003";
        let with = |agent: &str, id: &str| Target {
            session: Some(id.to_string()),
            spec: UsageFile {
                session: Some("sid".into()),
                copy: Some("fork".into()),
                ..spec()
            },
            ..target(agent, &work)
        };
        let t = [with("a1", one), with("a2", two)];
        let cwd = work.to_string_lossy().into_owned();
        let row = |sid: &str, model: &str, id: &str, i: u64, copy: bool| {
            let mut v = serde_json::json!({"type":"assistant","cwd":cwd,"model":model,"id":id,"in":i,"out":1,"sid":sid});
            if copy {
                v["fork"] = serde_json::json!({"sessionId": one, "messageUuid": id});
            }
            format!("{v}\n")
        };
        step(&mut w, &t, 0);
        std::fs::write(
            d.join(format!("logs/p/{one}.jsonl")),
            row(one, "old", "m1", 10, false),
        )
        .unwrap();
        std::fs::write(
            d.join(format!("logs/p/{two}.jsonl")),
            row(two, "peer", "p1", 5, false),
        )
        .unwrap();
        let got = step(&mut w, &t, 1);
        let of = |got: &[(AgentId, Sample)], a: &str| -> Vec<(String, u64)> {
            got.iter()
                .filter(|(x, _)| x.as_str() == a)
                .map(|(_, s)| (s.model.clone(), s.input))
                .collect()
        };
        assert_eq!(of(&got, "a1"), [("old".to_string(), 10)], "{got:?}");
        assert_eq!(of(&got, "a2"), [("peer".to_string(), 5)], "{got:?}");
        // The move: the old line copied, then the agent's own lines under its own id, after a model switch. A line that names another
        // session does not count for it either.
        let mut f = std::fs::File::create(d.join(format!("logs/p/{moved}.jsonl"))).unwrap();
        write!(
            f,
            "{}{}{}",
            row(one, "old", "m1", 10, true),
            row(two, "peer", "x1", 99, false),
            row(one, "new", "m2", 7, false)
        )
        .unwrap();
        drop(f);
        let mut all = Vec::new();
        for n in 2..6 {
            all.extend(step(&mut w, &t, n));
        }
        assert_eq!(
            of(&all, "a1"),
            [("new".to_string(), 7)],
            "only its own new line, with the model it names: {all:?}"
        );
        assert!(
            of(&all, "a2").is_empty(),
            "the peer counts nothing of the moved file: {all:?}"
        );
        // t-12337: the move is a fact for the agent whose held id its own lines name, and for no one else.
        let (looked, facts) = w.moved_files();
        assert_eq!(looked, [AgentId::new("a1"), AgentId::new("a2")]);
        assert_eq!(facts.len(), 1, "{facts:?}");
        let fact = &facts[0];
        assert_eq!(
            (fact.agent.as_str(), fact.held.as_str(), fact.moved.as_str()),
            ("a1", one, moved)
        );
        assert!(fact.modified_ms > 0);
        let _ = std::fs::remove_dir_all(d);
    }

    /// t-12337: an agent alone in its folder: a file of copies only (a node-chosen fork's start, or a move not yet spoken in) and a file
    /// named after its own id are no moves; the moved file whose newest own line names the held id is.
    #[test]
    fn only_a_file_whose_own_lines_name_the_held_id_is_a_move() {
        let d = tmp("moved-alone");
        let work = d.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let mut w = UsageWatcher::new(Some(d.clone()));
        let one = "11111111-aaaa-4bbb-8ccc-000000000001";
        let copies = "44444444-aaaa-4bbb-8ccc-000000000004";
        let moved = "55555555-aaaa-4bbb-8ccc-000000000005";
        let t = [Target {
            session: Some(one.to_string()),
            spec: UsageFile {
                session: Some("sid".into()),
                copy: Some("fork".into()),
                ..spec()
            },
            ..target("a1", &work)
        }];
        let cwd = work.to_string_lossy().into_owned();
        let row = |sid: &str, id: &str, copy: bool| {
            let mut v = serde_json::json!({"type":"assistant","cwd":cwd,"model":"m","id":id,"in":1,"out":1,"sid":sid});
            if copy {
                v["fork"] = serde_json::json!({"sessionId": one, "messageUuid": id});
            }
            format!("{v}\n")
        };
        step(&mut w, &t, 0);
        std::fs::write(d.join(format!("logs/p/{one}.jsonl")), row(one, "a", false)).unwrap();
        std::fs::write(
            d.join(format!("logs/p/{copies}.jsonl")),
            row(one, "b", true),
        )
        .unwrap();
        for n in 1..4 {
            step(&mut w, &t, n);
        }
        assert!(w.moved_files().1.is_empty(), "{:?}", w.moved_files().1);
        std::fs::write(
            d.join(format!("logs/p/{moved}.jsonl")),
            format!("{}{}", row(one, "c", true), row(one, "d", false)),
        )
        .unwrap();
        for n in 4..8 {
            step(&mut w, &t, n);
        }
        let facts = w.moved_files().1;
        assert_eq!(
            facts.iter().map(|f| f.moved.as_str()).collect::<Vec<_>>(),
            [moved],
            "{facts:?}"
        );
        let _ = std::fs::remove_dir_all(d);
    }

    /// t-12333 (agent-249 M1): an agent alone counts its moved file as any file of its folder; when a peer comes, that file stays its
    /// own (its newest line names its session) and is read on from where it is: the lines counted before are not counted again.
    #[test]
    fn a_moved_file_taken_while_alone_stays_its_own_when_a_peer_comes_and_counts_nothing_twice() {
        let d = tmp("moved-alone-peer");
        let work = d.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let mut w = UsageWatcher::new(Some(d.clone()));
        let one = "11111111-aaaa-4bbb-8ccc-000000000001";
        let two = "22222222-aaaa-4bbb-8ccc-000000000002";
        let moved = "33333333-aaaa-4bbb-8ccc-000000000003";
        let with = |agent: &str, id: &str| Target {
            session: Some(id.to_string()),
            spec: UsageFile {
                session: Some("sid".into()),
                copy: Some("fork".into()),
                ..spec()
            },
            ..target(agent, &work)
        };
        let cwd = work.to_string_lossy().into_owned();
        let row = |sid: &str, id: &str, i: u64, copy: bool| {
            let mut v = serde_json::json!({"type":"assistant","cwd":cwd,"model":"m","id":id,"in":i,"out":0,"sid":sid});
            if copy {
                v["fork"] = serde_json::json!({"sessionId": one});
            }
            format!("{v}\n")
        };
        let path = d.join(format!("logs/p/{moved}.jsonl"));
        let of = |got: &[(AgentId, Sample)], a: &str| -> u64 {
            got.iter()
                .filter(|(x, _)| x.as_str() == a)
                .map(|(_, s)| s.input)
                .sum()
        };
        step(&mut w, &[with("a1", one)], 0);
        std::fs::write(
            &path,
            format!("{}{}", row(one, "m1", 10, true), row(one, "m2", 7, false)),
        )
        .unwrap();
        let mut alone = Vec::new();
        for n in 1..3 {
            alone.extend(step(&mut w, &[with("a1", one)], n));
        }
        assert_eq!(
            of(&alone, "a1"),
            7,
            "alone, its own line once and the copy never: {alone:?}"
        );
        // A peer comes; the moved file grows by one line of its own.
        let t = [with("a1", one), with("a2", two)];
        std::fs::write(
            d.join(format!("logs/p/{two}.jsonl")),
            row(two, "p1", 100, false),
        )
        .unwrap();
        let mut both = step(&mut w, &t, 3);
        std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap()
            .write_all(row(one, "m3", 5, false).as_bytes())
            .unwrap();
        for n in 4..8 {
            both.extend(step(&mut w, &t, n));
        }
        assert_eq!(
            of(&both, "a1"),
            5,
            "only the new line, not the ones counted while alone: {both:?}"
        );
        assert_eq!(
            of(&both, "a2"),
            100,
            "the peer counts its own file only: {both:?}"
        );
        let _ = std::fs::remove_dir_all(d);
    }

    /// Codex review of #881: a survivor never counts a stopped peer's file, a file taken while alone is looked at again when a peer
    /// comes, and a peer without its id still gives the tool's plan windows (no tokens).
    #[test]
    fn a_peers_file_stays_the_peers_and_plan_windows_still_come_without_an_id() {
        let d = tmp("peer-edges");
        let work = d.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let cwd = work.to_string_lossy().into_owned();
        let one = "11111111-aaaa-4bbb-8ccc-000000000001";
        let two = "22222222-aaaa-4bbb-8ccc-000000000002";
        let with = |agent: &str, id: Option<&str>| Target {
            session: id.map(str::to_string),
            model_map: BTreeMap::new(),
            ..target(agent, &work)
        };
        // a1 alone takes its file; then a2 comes, writes its own, then stops: a1 never counts a2's file.
        let mut w = UsageWatcher::new(Some(d.clone()));
        step(&mut w, &[with("a1", Some(one))], 0);
        std::fs::write(
            d.join(format!("logs/p/{one}.jsonl")),
            format!("{}\n", line(&cwd, "m1", 1, 1)),
        )
        .unwrap();
        assert_eq!(step(&mut w, &[with("a1", Some(one))], 1).len(), 1);
        let both = [with("a1", Some(one)), with("a2", Some(two))];
        step(&mut w, &both, 2);
        std::fs::write(
            d.join(format!("logs/p/{two}.jsonl")),
            format!("{}\n", line(&cwd, "m2", 20, 2)),
        )
        .unwrap();
        let got = step(&mut w, &both, 3);
        assert_eq!(
            got.iter()
                .map(|(a, s)| (a.as_str(), s.input))
                .collect::<Vec<_>>(),
            [("a2", 20)]
        );
        for n in 4..7 {
            let got = step(&mut w, &[with("a1", Some(one))], n);
            assert!(
                got.is_empty(),
                "the survivor counted its stopped peer's file: {got:?}"
            );
        }
        // A file taken while alone and without an id stops counting tokens once a peer is there.
        let mut w = UsageWatcher::new(Some(d.clone()));
        let solo = d.join("logs/p/solo.jsonl");
        step(&mut w, &[with("b1", None)], 0);
        std::fs::write(&solo, format!("{}\n", line(&cwd, "s1", 3, 3))).unwrap();
        assert_eq!(step(&mut w, &[with("b1", None)], 1).len(), 1);
        let pair = [with("b1", None), with("b2", None)];
        step(&mut w, &pair, 2);
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&solo)
            .unwrap();
        writeln!(f, "{}", line(&cwd, "s2", 4, 4)).unwrap();
        assert!(
            step(&mut w, &pair, 3).is_empty(),
            "no tokens are counted while nobody knows whose the session is"
        );
        // Plan windows are per tool: a peer without its id still reads them.
        let mut w = UsageWatcher::new(Some(d.clone()));
        let pair = [
            Target {
                session: None,
                model_map: BTreeMap::new(),
                ..quota_target("c1", &work)
            },
            Target {
                session: None,
                model_map: BTreeMap::new(),
                ..quota_target("c2", &work)
            },
        ];
        step(&mut w, &pair, 0);
        std::fs::write(
            d.join("logs/p/q.jsonl"),
            format!("{}\n", qline(Some(&cwd), 42)),
        )
        .unwrap();
        assert!(step(&mut w, &pair, 1).is_empty(), "no tokens");
        let seen: Vec<_> = w
            .take_quota()
            .iter()
            .map(|(t, q)| (t.clone(), q.percent))
            .collect();
        assert!(seen.contains(&("tool-x".to_string(), 42.0)), "{seen:?}");
        let _ = std::fs::remove_dir_all(d);
    }

    /// Codex review 2 of #881: peers coming and going never make a file count twice, a known id frees the slots of others' files, and
    /// a path an ended agent used is free for an agent started after it.
    #[test]
    fn peers_coming_and_going_never_count_a_line_twice() {
        let d = tmp("peer-transitions");
        let work = d.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let cwd = work.to_string_lossy().into_owned();
        let with = |agent: &str, id: Option<&str>| Target {
            session: id.map(str::to_string),
            model_map: BTreeMap::new(),
            ..target(agent, &work)
        };
        let total = |got: &[(AgentId, Sample)], agent: &str| -> u64 {
            got.iter()
                .filter(|(a, _)| a.as_str() == agent)
                .map(|(_, s)| s.input)
                .sum()
        };
        // b1 (no id) counts its file alone; a peer comes and goes; b1 never counts those lines again.
        let mut w = UsageWatcher::new(Some(d.clone()));
        let solo = d.join("logs/p/solo.jsonl");
        step(&mut w, &[with("b1", None)], 0);
        std::fs::write(&solo, format!("{}\n", line(&cwd, "s1", 3, 3))).unwrap();
        let mut counted = total(&step(&mut w, &[with("b1", None)], 1), "b1");
        counted += total(
            &step(&mut w, &[with("b1", None), with("b2", None)], 2),
            "b1",
        );
        for n in 3..6 {
            counted += total(&step(&mut w, &[with("b1", None)], n), "b1");
        }
        assert_eq!(counted, 3, "a line counted twice");
        // Two agents without ids: when one ends, the survivor still counts neither file (the exit says nothing about whose it is).
        let mut w = UsageWatcher::new(Some(d.clone()));
        let pair = [with("c1", None), with("c2", None)];
        step(&mut w, &pair, 0);
        std::fs::write(
            d.join("logs/p/c-x.jsonl"),
            format!("{}\n", line(&cwd, "x1", 5, 5)),
        )
        .unwrap();
        std::fs::write(
            d.join("logs/p/c-y.jsonl"),
            format!("{}\n", line(&cwd, "y1", 6, 6)),
        )
        .unwrap();
        assert!(step(&mut w, &pair, 1).is_empty());
        w.finish(
            Instant::now() + Duration::from_secs(25),
            &[with("c2", None)],
        );
        for n in 3..6 {
            assert!(
                step(&mut w, &[with("c1", None)], n).is_empty(),
                "the survivor took an unclear file"
            );
        }
        let _ = std::fs::remove_dir_all(&d);
        // An agent whose slots are full of others' files reaches its own once its id is known.
        let d = tmp("peer-slots");
        let work2 = d.join("work");
        std::fs::create_dir_all(&work2).unwrap();
        let cwd2 = work2.to_string_lossy().into_owned();
        let with2 = |agent: &str, id: Option<&str>| Target {
            session: id.map(str::to_string),
            model_map: BTreeMap::new(),
            ..target(agent, &work2)
        };
        let own = "33333333-aaaa-4bbb-8ccc-000000000003";
        let mut w = UsageWatcher::new(Some(d.clone()));
        step(&mut w, &[with2("e1", None), with2("e2", None)], 0);
        for i in 0..MAX_FILES {
            std::fs::write(
                d.join(format!("logs/p/other-{i}.jsonl")),
                format!("{}\n", line(&cwd2, &format!("o{i}"), 1, 1)),
            )
            .unwrap();
        }
        step(&mut w, &[with2("e1", None), with2("e2", None)], 1);
        std::fs::write(
            d.join(format!("logs/p/{own}.jsonl")),
            format!("{}\n", line(&cwd2, "own", 9, 9)),
        )
        .unwrap();
        let mut got = 0;
        for n in 2..5 {
            got += total(
                &step(&mut w, &[with2("e1", Some(own)), with2("e2", None)], n),
                "e1",
            );
        }
        assert_eq!(got, 9, "the agent never reached its own file");
        let _ = std::fs::remove_dir_all(&d);
        // A path an ended agent counted is free for an agent started after it (a tool that reuses one log path per session).
        let d = tmp("path-reuse");
        let work3 = d.join("work");
        std::fs::create_dir_all(&work3).unwrap();
        let cwd3 = work3.to_string_lossy().into_owned();
        let fixed = d.join("logs/p/fixed.jsonl");
        let mut w = UsageWatcher::new(Some(d.clone()));
        step(&mut w, &[target("f1", &work3)], 0);
        std::fs::write(&fixed, format!("{}\n", line(&cwd3, "f1", 2, 2))).unwrap();
        assert_eq!(total(&step(&mut w, &[target("f1", &work3)], 1), "f1"), 2);
        w.finish(
            Instant::now() + Duration::from_secs(15),
            &[target("f1", &work3)],
        );
        w.poll(Instant::now() + Duration::from_secs(20), &[]);
        // The tool starts the next session in the same file before the node sees the new agent.
        std::fs::write(&fixed, format!("{}\n", line(&cwd3, "f2", 70, 70))).unwrap();
        let mut got = 0;
        for n in 3..6 {
            got += total(&step(&mut w, &[target("f2", &work3)], n), "f2");
        }
        assert_eq!(got, 70, "a later agent lost the reused path");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn another_sessions_file_in_another_directory_is_never_counted() {
        let d = tmp("foreign");
        let (mine, other) = (d.join("mine"), d.join("other"));
        std::fs::create_dir_all(&mine).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        let mut w = UsageWatcher::new(Some(d.clone()));
        let t = [target("a1", &mine)];
        step(&mut w, &t, 0);
        std::fs::write(
            d.join("logs/p/other.jsonl"),
            format!("{}\n", line(&other.to_string_lossy(), "x1", 99, 99)),
        )
        .unwrap();
        std::fs::write(
            d.join("logs/p/mine.jsonl"),
            format!("{}\n", line(&mine.to_string_lossy(), "y1", 1, 1)),
        )
        .unwrap();
        let got = step(&mut w, &t, 1);
        assert_eq!(got.len(), 1, "{got:?}");
        assert_eq!(got[0].1.input, 1);
        assert!(
            step(&mut w, &t, 2).is_empty(),
            "the foreign file stays ignored"
        );
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_file_older_than_the_agent_is_not_its_own_and_a_gone_agent_is_forgotten() {
        let d = tmp("old");
        let work = d.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let old = d.join("logs/p/old.jsonl");
        std::fs::write(
            &old,
            format!("{}\n", line(&work.to_string_lossy(), "o1", 7, 7)),
        )
        .unwrap();
        let past = SystemTime::now() - Duration::from_secs(3600);
        std::fs::File::options()
            .write(true)
            .open(&old)
            .unwrap()
            .set_modified(past)
            .unwrap();
        let mut w = UsageWatcher::new(Some(d.clone()));
        let t = [target("a1", &work)];
        assert!(step(&mut w, &t, 0).is_empty());
        assert!(
            step(&mut w, &t, 1).is_empty(),
            "stale file: a different, earlier session"
        );
        w.poll(Instant::now(), &[]);
        assert!(w.agents.is_empty());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn lines_before_the_directory_is_known_wait_and_are_counted_once_it_matches() {
        let d = tmp("pending");
        let work = d.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let mut w = UsageWatcher::new(Some(d.clone()));
        let t = [target("a1", &work)];
        step(&mut w, &t, 0);
        // The first usage line has no `cwd` of its own; a later line says it.
        let first = r#"{"type":"assistant","model":"m","id":"p1","in":3,"out":1}"#;
        let later = serde_json::json!({"type":"user","cwd":work.to_string_lossy()}).to_string();
        std::fs::write(d.join("logs/p/s.jsonl"), format!("{first}\n{later}\n")).unwrap();
        let got = step(&mut w, &t, 1);
        assert_eq!(got.len(), 1, "{got:?}");
        assert_eq!(got[0].1.input, 3);
        let _ = std::fs::remove_dir_all(d);
    }

    fn quota_target(agent: &str, worktree: &Path) -> Target {
        let mut t = target(agent, worktree);
        t.tool = "tool-x".into();
        t.quota = Some(QuotaSpec {
            at: Some("ts".into()),
            window: vec![agora_adapters::manifest::QuotaWindow {
                percent: "q.p".into(),
                minutes: "q.m".into(),
                resets: "q.r".into(),
            }],
            command: None,
        });
        t
    }

    fn qline(cwd: Option<&str>, p: u64) -> String {
        let mut v = serde_json::json!({"type":"assistant","q":{"p":p,"m":300,"r":1795000000u64}});
        if let Some(c) = cwd {
            v["cwd"] = c.into();
        }
        v.to_string()
    }

    /// ADR-0091: plan windows come only from the agent's own file, also when the line that says the directory comes later, and a file
    /// of another directory never gives one.
    #[test]
    fn plan_windows_are_read_from_the_agents_own_file_only() {
        let d = tmp("quota");
        let (mine, other) = (d.join("mine"), d.join("other"));
        std::fs::create_dir_all(&mine).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        let mut w = UsageWatcher::new(Some(d.clone()));
        let t = [quota_target("a1", &mine)];
        step(&mut w, &t, 0);
        // The first window is read before any line says the directory; the later line does.
        let own = format!(
            "{}\n{}\n{}\n",
            qline(None, 10),
            qline(Some(&mine.to_string_lossy()), 11),
            qline(Some(&mine.to_string_lossy()), 12)
        );
        std::fs::write(d.join("logs/p/mine.jsonl"), own).unwrap();
        std::fs::write(
            d.join("logs/p/other.jsonl"),
            format!("{}\n", qline(Some(&other.to_string_lossy()), 99)),
        )
        .unwrap();
        step(&mut w, &t, 1);
        let got = w.take_quota();
        let seen: Vec<_> = got.iter().map(|(t, q)| (t.as_str(), q.percent)).collect();
        // The file is read from its start: only the newest report of the window is news.
        assert_eq!(seen, [("tool-x", 12.0)]);
        assert!(w.take_quota().is_empty());
        // Lines appended after that are live: each is reported, stamped with the read time.
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(d.join("logs/p/mine.jsonl"))
            .unwrap();
        writeln!(f, "{}", qline(Some(&mine.to_string_lossy()), 13)).unwrap();
        writeln!(f, "{}", qline(Some(&mine.to_string_lossy()), 14)).unwrap();
        step(&mut w, &t, 2);
        let seen: Vec<_> = w.take_quota().iter().map(|(_, q)| q.percent).collect();
        assert_eq!(seen, [13.0, 14.0]);
        // A manifest without `[quota]` reads none.
        let mut w = UsageWatcher::new(Some(d.clone()));
        let t = [target("a1", &mine)];
        step(&mut w, &t, 0);
        step(&mut w, &t, 1);
        assert!(w.take_quota().is_empty());
        let _ = std::fs::remove_dir_all(d);
    }

    /// ADR-0091 decision 4: a resumed session's file is read from its start, and what it said hours ago is not "observed now".
    #[test]
    fn an_old_file_replays_one_report_per_window_with_its_old_time() {
        let d = tmp("replay");
        let work = d.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let cwd = work.to_string_lossy().into_owned();
        let now_ms = || {
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_millis() as u64
        };
        let mut w = UsageWatcher::new(Some(d.clone()));
        let t = [quota_target("a1", &work)];
        step(&mut w, &t, 0);
        let hours = |h: u64| h * 3600 * 1000;
        let rfc = |ms: u64| {
            // Whole seconds; the days come from the standard formula the reader inverts.
            let secs = ms / 1000;
            let (days, rem) = (secs / 86_400, secs % 86_400);
            let (y, m, d) = civil(days as i64);
            format!(
                "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
                rem / 3600,
                rem % 3600 / 60,
                rem % 60
            )
        };
        let (old, older) = (now_ms() - hours(20), now_ms() - hours(21));
        let line = |ts: Option<&str>, p: u64| {
            let mut v = serde_json::json!({"type":"assistant","cwd":cwd,"q":{"p":p,"m":300,"r":(now_ms()/1000)+3600}});
            if let Some(ts) = ts {
                v["ts"] = ts.into();
            }
            v.to_string()
        };
        // A file whose lines carry their time: the last line's time is the stamp.
        let file = d.join("logs/p/old.jsonl");
        std::fs::write(
            &file,
            format!(
                "{}\n{}\n",
                line(Some(&rfc(older)), 20),
                line(Some(&rfc(old)), 21)
            ),
        )
        .unwrap();
        step(&mut w, &t, 1);
        let got = w.take_quota();
        assert_eq!(got.len(), 1, "{got:?}");
        assert_eq!(got[0].1.percent, 21.0);
        let stamp = got[0].1.line_ms.unwrap();
        assert!(
            stamp.abs_diff(old) < 1000,
            "the line's own time, not now: {stamp} vs {old}"
        );
        let _ = std::fs::remove_dir_all(d);
    }

    /// Civil date from days since 1970-01-01 (the inverse of the reader's formula), for building test timestamps.
    fn civil(z: i64) -> (i64, i64, i64) {
        let z = z + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        (yoe + era * 400 + i64::from(m <= 2), m, d)
    }
}
