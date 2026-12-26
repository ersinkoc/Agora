//! ADR-0167: the owner enrolls a running agent in Mesh standby, bound to its current run. Enrollment is node-local and needs no wire
//! message: the owner's `agora agent standby ID on|off` writes a request file in the node's data folder, and the node's notice look
//! takes it up, binds it to the agent's live run and answers in a result file. No wire message enrolls an agent: the hub and agents on
//! other machines have no route to it, and a confined agent cannot reach the node's data folder. On this machine an unconfined agent
//! acts with the owner's own rights, as for every owner-local command (ADR-0142), so it could write the request as the owner can.
//!
//! - `<data>/mesh-standby/requests/<ID>.request`: `on <ms>` or `off <ms>` (the owner's clock, this machine). Taken and removed by
//!   the node at its next look.
//! - `<data>/mesh-standby/bound`: `ID RUNHEX` lines, written only by the node. A line whose run is no longer live is dropped, so an
//!   agent that restarts is never enrolled again by an old line, and a stopped agent stays stopped.
//! - `<data>/mesh-standby/results/<ID>`: the node's answer to the last request, `bound RUNHEX <ms>`, `off <ms>` or
//!   `refused <reason> <ms>`, for the command to read.
//!
//! - `<data>/mesh-standby/declined`: `ID RUNHEX` lines, written only by the node (ADR-0167 Amendment A): runs the owner turned off
//!   (`agora agent standby ID off`), which the machine's `mesh.wake_terminal` then does not cover. Kept and dropped as `bound` is.
//!
//! An `on` binds only a run that was already live when the owner asked (the request is not older than [`STALE`] and not older than
//! the node's first look at that run), only a structured agent or (Amendment A) a terminal agent the node can type a notice into,
//! and only while the node's policy `mesh.standby` allows it. Any other terminal agent keeps `inbox_wait` and the unread count. Plain
//! data and the files above; the wake itself is the notice rule's.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use agora_core::AgentId;

/// The folder in the node's data folder.
pub const DIR: &str = "mesh-standby";
const REQUESTS: &str = "requests";
const RESULTS: &str = "results";
const BOUND: &str = "bound";
const DECLINED: &str = "declined";
/// ADR-0167 point 4: `<ID> waiting|wake|unread` for each agent of this node the broker knows, while any run is enrolled.
const REACH: &str = "reach";
/// t-12464: the agents no wake reaches since the node started, one id a line ([`read_host_restarted`]).
const HOST_RESTARTED: &str = "host-restarted";
const REQUEST_SUFFIX: &str = ".request";
/// A request older than this when the node reads it is refused (`stale`): it never binds whatever runs much later.
pub const STALE_MS: u64 = 60_000;
/// Most requests taken in one look; the rest wait for the next.
const MAX_REQUESTS: usize = 32;
/// How long after its last change the requests folder counts as settled (read again only when its time changes).
const SETTLED: std::time::Duration = std::time::Duration::from_secs(2);
/// How long after the node's first look bindings read from its file are kept while their agent is not seen running (ADR-0079: an
/// agent the holder kept is taken up at the node's start).
pub const LOADED_GRACE_MS: u64 = 30_000;
/// Largest request file read.
const MAX_REQUEST_BYTES: u64 = 64;

/// What the node knows of a running agent at a look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Live {
    pub run: [u8; 16],
    /// A structured agent (ACP or adapter): one that can take a turn without terminal input.
    pub structured: bool,
    /// ADR-0167 Amendment A: a terminal agent of a kind the node can type a notice into (`[mcp]`, `[[ready]]`, `[[typed]]` and an
    /// input box).
    pub terminal: bool,
}

impl Live {
    /// Whether a run of this agent can be woken at all.
    fn wakeable(self) -> bool {
        self.structured || self.terminal
    }
}

/// Why an `on` was not bound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The node's policy `mesh.standby` is off.
    Policy,
    /// No such agent runs here.
    NotRunning,
    /// An agent the node cannot wake (a terminal agent of a kind without the rules to type a notice): it keeps `inbox_wait` and
    /// the unread count.
    Unsupported,
    /// The request is older than [`STALE_MS`], or than the agent's current run.
    Stale,
    /// The request file was not `on <ms>` or `off <ms>`.
    Unreadable,
}

impl Refusal {
    pub fn word(self) -> &'static str {
        match self {
            Self::Policy => "policy",
            Self::NotRunning => "not_running",
            Self::Unsupported => "unsupported",
            Self::Stale => "stale",
            Self::Unreadable => "unreadable",
        }
    }
}

/// What a look did with one request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Bound([u8; 16]),
    Off,
    Refused(Refusal),
}

impl Outcome {
    /// What was done, in the result file's words (`bound RUNHEX`, `off`, `refused REASON`).
    pub fn words(self) -> String {
        match self {
            Self::Bound(run) => format!("bound {}", hex(&run)),
            Self::Off => "off".into(),
            Self::Refused(why) => format!("refused {}", why.word()),
        }
    }

    /// The result file's line.
    pub fn line(self, now_ms: u64) -> String {
        format!("{} {now_ms}\n", self.words())
    }

    /// Reads a result line back (the command's side): the outcome and when the node wrote it.
    pub fn parse(line: &str) -> Option<(Self, u64)> {
        let mut w = line.split_ascii_whitespace();
        let outcome = match w.next()? {
            "bound" => Self::Bound(unhex(w.next()?)?),
            "off" => Self::Off,
            "refused" => Self::Refused(match w.next()? {
                "policy" => Refusal::Policy,
                "not_running" => Refusal::NotRunning,
                "unsupported" => Refusal::Unsupported,
                "stale" => Refusal::Stale,
                "unreadable" => Refusal::Unreadable,
                _ => return None,
            }),
            _ => return None,
        };
        let at = w.next()?.parse().ok()?;
        w.next().is_none().then_some((outcome, at))
    }
}

/// A request the owner wrote.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    On(u64),
    Off(u64),
}

impl Request {
    pub fn parse(text: &str) -> Option<Self> {
        let mut w = text.split_ascii_whitespace();
        let on = match w.next()? {
            "on" => true,
            "off" => false,
            _ => return None,
        };
        let at: u64 = w.next()?.parse().ok()?;
        if w.next().is_some() {
            return None;
        }
        Some(if on { Self::On(at) } else { Self::Off(at) })
    }

    pub fn line(self) -> String {
        match self {
            Self::On(at) => format!("on {at}\n"),
            Self::Off(at) => format!("off {at}\n"),
        }
    }
}

/// An agent id as a file name: a local id's letters only (no `/`, no `..`), at most 64 bytes.
pub fn file_name_ok(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && !id.starts_with('.')
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// t-15520: how long the node tries to write one look's answers while another program holds a result file (on Windows a virus
/// scanner, an indexer, a backup): one time for all of them, well inside the command's own wait.
pub const ANSWER_PATIENCE: Duration = Duration::from_secs(2);

/// t-15520: the answers of one look, each a result file and its line, written after the standby lock is let go.
#[derive(Debug, Clone, Default)]
pub struct Answers {
    at_ms: u64,
    files: Vec<(AgentId, PathBuf, String)>,
}

impl Answers {
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// Writes every answer by one time, `patience` from when the writing begins, while another program holds a result file
    /// ([`agora_platform::write_private_patient`]). `answered` is the look time of the newest answer written for each agent, held
    /// over the writing: an answer older than one written already (a later look's, written first) is left out, so it never takes
    /// the newer one's place. One that cannot be written is said in the log, without its content, and the command says it had none.
    pub fn write(&self, answered: &Mutex<BTreeMap<AgentId, u64>>, patience: Duration) {
        if self.files.is_empty() {
            return;
        }
        let mut answered = answered.lock().unwrap_or_else(|e| e.into_inner());
        self.write_locked(&mut answered, std::time::Instant::now() + patience);
    }

    /// One try each, now, and only if no other round is writing (`answered` free): for a caller that may not wait (no thread could
    /// be started for [`Self::write`]). Otherwise the answers are left out and said in the log.
    pub fn try_write(&self, answered: &Mutex<BTreeMap<AgentId, u64>>) {
        match answered.try_lock() {
            Ok(mut answered) => self.write_locked(&mut answered, std::time::Instant::now()),
            Err(std::sync::TryLockError::Poisoned(e)) => {
                self.write_locked(&mut e.into_inner(), std::time::Instant::now());
            }
            Err(std::sync::TryLockError::WouldBlock) => {
                for (id, _, _) in &self.files {
                    crate::log_line!(
                        "mesh standby: the answer to {} could not be written (busy)",
                        id.as_str()
                    );
                }
            }
        }
    }

    fn write_locked(&self, answered: &mut BTreeMap<AgentId, u64>, until: std::time::Instant) {
        for (id, path, line) in &self.files {
            if answered.get(id).is_some_and(|newer| *newer > self.at_ms) {
                continue;
            }
            let written = path
                .parent()
                .map_or(Ok(()), agora_platform::ensure_private_dir)
                .and_then(|()| agora_platform::write_private_patient(path, line.as_bytes(), until));
            match written {
                Ok(()) => {
                    answered.insert(id.clone(), self.at_ms);
                }
                Err(e) => crate::log_line!(
                    "mesh standby: the answer to {} could not be written ({:?})",
                    id.as_str(),
                    e.kind()
                ),
            }
        }
        // Only a look within these ten minutes can still be in flight.
        let at_ms = self.at_ms;
        answered.retain(|_, t| t.saturating_add(600_000) > at_ms);
    }
}

/// The request file for `id` in the data folder `data` (the command writes it with `agora_platform::write_private`).
pub fn request_path(data: &Path, id: &str) -> PathBuf {
    data.join(DIR)
        .join(REQUESTS)
        .join(format!("{id}{REQUEST_SUFFIX}"))
}

/// The result file for `id` in the data folder `data`.
pub fn result_path(data: &Path, id: &str) -> PathBuf {
    data.join(DIR).join(RESULTS).join(id)
}

/// The requests folder, made private (the command calls it before writing a request).
pub fn prepare(data: &Path) -> std::io::Result<()> {
    agora_platform::ensure_private_dir(&data.join(DIR))?;
    agora_platform::ensure_private_dir(&data.join(DIR).join(REQUESTS))?;
    agora_platform::ensure_private_dir(&data.join(DIR).join(RESULTS))
}

/// The enrolled agents' ids, as the node last wrote them in `data`'s folder (for `agora agent standby show` and `agora doctor`;
/// empty when there is no file). A line the node would not write is left out.
pub fn read_bound(data: &Path) -> Vec<String> {
    std::fs::read_to_string(data.join(DIR).join(BOUND))
        .map(|text| {
            parse_bound(&text)
                .into_keys()
                .map(|id| id.as_str().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// ADR-0167 point 4: the reach file as the node last wrote it: `(agent id, waiting|wake|unread)`, sorted; empty when no run is
/// enrolled (or no node runs).
pub fn read_reach(data: &Path) -> Vec<(String, String)> {
    std::fs::read_to_string(data.join(DIR).join(REACH))
        .map(|text| {
            text.lines()
                .filter_map(|line| {
                    let (id, word) = line.split_once(' ')?;
                    (file_name_ok(id) && matches!(word, "waiting" | "wake" | "unread"))
                        .then(|| (id.to_string(), word.to_string()))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// t-12464, for `agora doctor`: the running agents of a host kind this node took up at its start and cannot wake until they are started
/// again, as the node last wrote them, sorted.
pub fn read_host_restarted(data: &Path) -> Vec<String> {
    std::fs::read_to_string(data.join(DIR).join(HOST_RESTARTED))
        .map(|text| {
            text.lines()
                .filter(|id| file_name_ok(id))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// The node's standby enrollments, bound to runs.
#[derive(Debug, Default)]
pub struct Standby {
    dir: Option<PathBuf>,
    bound: BTreeMap<AgentId, [u8; 16]>,
    /// ADR-0167 Amendment A: runs the owner turned off, kept from the machine's `mesh.wake_terminal`.
    declined: BTreeMap<AgentId, [u8; 16]>,
    /// The bound file, or the declined file, could not be read yet: it is read again at each look and not written over before.
    unread_bound: bool,
    unread_declined: bool,
    /// When the node first saw each live run (its clock), so a request older than the run is refused.
    first_seen: HashMap<[u8; 16], u64>,
    /// The requests folder's modification time at the last read: unchanged, it is not read again.
    requests_seen: Option<SystemTime>,
    /// The bound and declined files need writing.
    dirty: bool,
    /// Bindings read from the file at the node's start, kept unseen until the node's first look at or after this time (its clock):
    /// an agent the holder kept may be taken up a moment after the first look. A binding names one run, so keeping it a while
    /// enrolls nothing else.
    loaded_until: Option<u64>,
    /// The bindings (and declines) read from the files and not yet seen running.
    loaded: std::collections::BTreeSet<AgentId>,
    /// What the reach file says now (empty: there is none).
    reach: BTreeMap<AgentId, &'static str>,
    /// What the [`HOST_RESTARTED`] file says now (empty: there is none).
    host_restarted: std::collections::BTreeSet<AgentId>,
}

impl Standby {
    /// Enrollments kept in `data`'s folder (`None`: in memory only, for tests). A line whose run is not live is dropped once
    /// [`LOADED_GRACE_MS`] passed from the first look, or at once when its agent runs with another run.
    pub fn open(data: Option<&Path>) -> Self {
        let dir = data.map(|d| d.join(DIR));
        let read = |name: &str| {
            dir.as_ref()
                .map_or(Some(BTreeMap::new()), |d| read_runs(d, name, false))
        };
        let (bound, declined) = (read(BOUND), read(DECLINED));
        let (unread_bound, unread_declined) = (bound.is_none(), declined.is_none());
        let (bound, declined) = (bound.unwrap_or_default(), declined.unwrap_or_default());
        // The files of an earlier run say nothing of this one.
        if let Some(d) = &dir {
            let _ = std::fs::remove_file(d.join(REACH));
            let _ = std::fs::remove_file(d.join(HOST_RESTARTED));
        }
        Self {
            dir,
            loaded: bound.keys().chain(declined.keys()).cloned().collect(),
            bound,
            declined,
            unread_bound,
            unread_declined,
            ..Self::default()
        }
    }

    /// Reads a file that could not be read at the start; what the owner asked for since stands.
    fn read_again(&mut self) {
        let Some(dir) = &self.dir else {
            return;
        };
        if self.unread_bound {
            if let Some(read) = read_runs(dir, BOUND, true) {
                self.unread_bound = false;
                for (id, run) in read {
                    if !self.declined.contains_key(&id) {
                        self.loaded.insert(id.clone());
                        self.bound.entry(id).or_insert(run);
                    }
                }
            }
        }
        if self.unread_declined {
            if let Some(read) = read_runs(dir, DECLINED, true) {
                self.unread_declined = false;
                for (id, run) in read {
                    if !self.bound.contains_key(&id) {
                        self.loaded.insert(id.clone());
                        self.declined.entry(id).or_insert(run);
                    }
                }
            }
        }
        self.dirty = true;
    }

    /// ADR-0167 point 4: how each agent of this node is reached now (`reach`: empty while no run is enrolled). Writes the reach file
    /// when it changed (removes it once empty) and returns the enrolled agents whose reach changed, for the log.
    pub fn note_reach(
        &mut self,
        reach: BTreeMap<AgentId, &'static str>,
    ) -> Vec<(AgentId, &'static str)> {
        if reach == self.reach {
            return Vec::new();
        }
        let changed = reach
            .iter()
            .filter(|(id, word)| self.bound.contains_key(*id) && self.reach.get(*id) != Some(*word))
            .map(|(id, word)| (id.clone(), *word))
            .collect();
        if let Some(dir) = &self.dir {
            let path = dir.join(REACH);
            let written = if reach.is_empty() {
                std::fs::remove_file(&path).is_ok() || !path.exists()
            } else {
                let text: String = reach
                    .iter()
                    .map(|(id, word)| format!("{} {word}\n", id.as_str()))
                    .collect();
                agora_platform::ensure_private_dir(dir).is_ok()
                    && agora_platform::write_private(&path, text.as_bytes()).is_ok()
            };
            if !written {
                // Tried again at the next look.
                return changed;
            }
        }
        self.reach = reach;
        changed
    }

    /// t-12464: the running agents no wake reaches since the node started. Writes their file when they changed (removes it once there are
    /// none); a write that failed is tried again at the next look.
    pub fn note_host_restarted(&mut self, agents: std::collections::BTreeSet<AgentId>) {
        if agents == self.host_restarted {
            return;
        }
        if let Some(dir) = &self.dir {
            let path = dir.join(HOST_RESTARTED);
            let written = if agents.is_empty() {
                std::fs::remove_file(&path).is_ok() || !path.exists()
            } else {
                let text: String = agents
                    .iter()
                    .map(|id| format!("{}\n", id.as_str()))
                    .collect();
                agora_platform::ensure_private_dir(dir).is_ok()
                    && agora_platform::write_private(&path, text.as_bytes()).is_ok()
            };
            if !written {
                return;
            }
        }
        self.host_restarted = agents;
    }

    /// Notes when the node first saw each live run (at every look, also one with nothing else to do: a request is checked against
    /// it) and forgets runs that ended. Needs only the run ids the node already has, never the supervisor.
    pub fn note_runs(&mut self, runs: impl Iterator<Item = [u8; 16]> + Clone, now_ms: u64) {
        self.first_seen
            .retain(|run, _| runs.clone().any(|r| r == *run));
        for run in runs {
            self.first_seen.entry(run).or_insert(now_ms);
        }
    }

    /// Whether a look has anything to do: a binding to keep or drop, or a requests folder that changed since it was last read (one
    /// `stat`). When it has not, the caller need not ask the supervisor anything.
    pub fn wanted(&self) -> bool {
        !self.bound.is_empty()
            || !self.declined.is_empty()
            || self.unread_bound
            || self.unread_declined
            || self.requests_changed().is_some()
    }

    /// The requests folder's time, when it changed since the last read or changed only moments ago; `None` otherwise (or with no
    /// folder).
    fn requests_changed(&self) -> Option<SystemTime> {
        let dir = self.dir.as_ref()?.join(REQUESTS);
        let modified = std::fs::metadata(dir).and_then(|m| m.modified()).ok()?;
        // A folder's time has the file system's coarse grain: one that changed within the last moments is read again at each look,
        // so a request written in the same tick as the last read is never missed.
        let settled = SystemTime::now()
            .duration_since(modified)
            .is_ok_and(|age| age >= SETTLED);
        (!settled || Some(modified) != self.requests_seen).then_some(modified)
    }

    /// Whether `id`'s run `run` is enrolled.
    pub fn enrolled(&self, id: &AgentId, run: Option<[u8; 16]>) -> bool {
        run.is_some() && self.bound.get(id).copied() == run
    }

    /// ADR-0167 Amendment A: whether the owner turned standby off for `id`'s run `run`, or may have (their file cannot be read yet).
    pub fn declined(&self, id: &AgentId, run: Option<[u8; 16]>) -> bool {
        run.is_some()
            && (self.declined.get(id).copied() == run
                || (self.unread_declined && !self.enrolled(id, run)))
    }

    /// The enrolled agents and their runs.
    pub fn bound(&self) -> impl Iterator<Item = (&AgentId, &[u8; 16])> {
        self.bound.iter()
    }

    /// One look: notes the live runs, drops bindings whose run ended (or all, when `allowed` is false), and takes up the owner's
    /// requests. Returns what it did with each request.
    pub fn look(
        &mut self,
        allowed: bool,
        live: &BTreeMap<AgentId, Live>,
        now_ms: u64,
    ) -> Vec<(AgentId, Outcome)> {
        let (done, answers) = self.look_unanswered(allowed, live, now_ms);
        // One try each, as before t-15520: the node itself writes them with patience ([`Answers::write`]).
        answers.write(&Mutex::default(), Duration::ZERO);
        done
    }

    /// t-15520: [`Self::look`] without writing the answers: they are returned, for the caller to write once it has let go of its lock
    /// ([`Answers::write`]). The bindings are written before (here), so a command that has read its answer finds `show` saying the
    /// same, never the state before it.
    pub fn look_unanswered(
        &mut self,
        allowed: bool,
        live: &BTreeMap<AgentId, Live>,
        now_ms: u64,
    ) -> (Vec<(AgentId, Outcome)>, Answers) {
        self.note_runs(live.values().map(|l| l.run), now_ms);
        if self.unread_bound || self.unread_declined {
            self.read_again();
        }
        let loaded_until = *self
            .loaded_until
            .get_or_insert(now_ms.saturating_add(LOADED_GRACE_MS));
        let loading = now_ms < loaded_until;
        let loaded = &mut self.loaded;
        loaded.retain(|id| loading && !live.contains_key(id));
        let before = (self.bound.len(), self.declined.len());
        let keep = |id: &AgentId, run: &[u8; 16]| match live.get(id) {
            Some(l) => l.run == *run && l.wakeable(),
            None => loaded.contains(id),
        };
        self.bound.retain(|id, run| allowed && keep(id, run));
        // A decline outlives `mesh.standby = off`: it only ever narrows.
        self.declined.retain(|id, run| keep(id, run));
        self.dirty |= (self.bound.len(), self.declined.len()) != before;
        let requests = self.read_requests();
        let mut done = Vec::with_capacity(requests.len());
        for (id, request) in requests {
            let outcome = self.decide(allowed, live, &id, request, now_ms);
            done.push((id, outcome));
        }
        // The bindings are written before any answer says them: a command that has read its answer finds `show` (the bound file)
        // saying the same, never the state before it.
        if self.dirty {
            self.write_bound();
        }
        let files = match &self.dir {
            Some(dir) => done
                .iter()
                .map(|(id, outcome)| {
                    (
                        id.clone(),
                        dir.join(RESULTS).join(id.as_str()),
                        outcome.line(now_ms),
                    )
                })
                .collect(),
            None => Vec::new(),
        };
        (
            done,
            Answers {
                at_ms: now_ms,
                files,
            },
        )
    }

    /// What a request does, applied to the bindings.
    pub fn decide(
        &mut self,
        allowed: bool,
        live: &BTreeMap<AgentId, Live>,
        id: &AgentId,
        request: Option<Request>,
        now_ms: u64,
    ) -> Outcome {
        let at = match request {
            None => return Outcome::Refused(Refusal::Unreadable),
            Some(Request::Off(_)) => {
                self.dirty |= self.bound.remove(id).is_some();
                // Amendment A: the live run is kept from the machine's line too, until it ends or the owner turns it on again.
                if let Some(l) = live.get(id).filter(|l| l.wakeable()) {
                    if self.declined.insert(id.clone(), l.run) != Some(l.run) {
                        self.dirty = true;
                    }
                }
                return Outcome::Off;
            }
            Some(Request::On(at)) => at,
        };
        if !allowed {
            return Outcome::Refused(Refusal::Policy);
        }
        let Some(l) = live.get(id) else {
            return Outcome::Refused(Refusal::NotRunning);
        };
        if !l.wakeable() {
            return Outcome::Refused(Refusal::Unsupported);
        }
        let first = self.first_seen.get(&l.run).copied().unwrap_or(now_ms);
        if at.saturating_add(STALE_MS) < now_ms || at < first {
            return Outcome::Refused(Refusal::Stale);
        }
        if self.bound.insert(id.clone(), l.run) != Some(l.run) {
            self.dirty = true;
        }
        self.dirty |= self.declined.remove(id).is_some();
        Outcome::Bound(l.run)
    }

    /// The requests waiting in the folder, each removed once read: only when the folder changed since the last read.
    fn read_requests(&mut self) -> Vec<(AgentId, Option<Request>)> {
        let Some(modified) = self.requests_changed() else {
            return Vec::new();
        };
        let Some(dir) = self.dir.as_ref().map(|d| d.join(REQUESTS)) else {
            return Vec::new();
        };
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut more = false;
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(id) = name
                .to_str()
                .and_then(|n| n.strip_suffix(REQUEST_SUFFIX))
                .filter(|id| file_name_ok(id))
            else {
                continue;
            };
            if out.len() == MAX_REQUESTS {
                more = true;
                break;
            }
            let path = entry.path();
            // Only a plain file of the owner's size is read; a link or anything else is refused as unreadable and removed.
            let text = std::fs::symlink_metadata(&path)
                .ok()
                .filter(|m| m.is_file() && m.len() <= MAX_REQUEST_BYTES)
                .and_then(|_| std::fs::read_to_string(&path).ok());
            let _ = std::fs::remove_file(&path);
            out.push((AgentId::new(id), text.as_deref().and_then(Request::parse)));
        }
        // With requests left for the next look, the folder is read again then whatever its time says.
        self.requests_seen = if more { None } else { Some(modified) };
        out
    }

    fn write_bound(&mut self) {
        self.dirty = false;
        let Some(dir) = &self.dir else {
            return;
        };
        let text = |m: &BTreeMap<AgentId, [u8; 16]>| -> String {
            m.iter()
                .map(|(id, run)| format!("{} {}\n", id.as_str(), hex(run)))
                .collect()
        };
        if agora_platform::ensure_private_dir(dir).is_err() {
            // Tried again at the next look.
            self.dirty = true;
            return;
        }
        let bound_written = !self.unread_bound
            && agora_platform::write_private(&dir.join(BOUND), text(&self.bound).as_bytes())
                .is_ok();
        let declined = dir.join(DECLINED);
        // No declined run: no file.
        let declined_written = if self.unread_declined {
            false
        } else if self.declined.is_empty() {
            std::fs::remove_file(&declined).is_ok() || !declined.exists()
        } else {
            agora_platform::write_private(&declined, text(&self.declined).as_bytes()).is_ok()
        };
        if !(bound_written && declined_written) {
            // Tried again at the next look.
            self.dirty = true;
        }
    }
}

/// The runs in the file `name` of `dir` (none when there is no file); `None` while it cannot be read.
/// Said in the node's log when it begins (`again` false) and when it ends, not at each look.
fn read_runs(dir: &Path, name: &str, again: bool) -> Option<BTreeMap<AgentId, [u8; 16]>> {
    match crate::if_there::text(&dir.join(name)) {
        Ok(text) => {
            if again {
                crate::log_line!("mesh standby: {name} can be read again");
            }
            Some(parse_bound(&text.unwrap_or_default()))
        }
        Err(e) => {
            if !again {
                crate::log_line!("mesh standby: {name} cannot be read ({e}); it is left as it is");
            }
            None
        }
    }
}

fn parse_bound(text: &str) -> BTreeMap<AgentId, [u8; 16]> {
    text.lines()
        .filter_map(|line| {
            let mut w = line.split_ascii_whitespace();
            let id = w.next().filter(|id| file_name_ok(id))?;
            let run = unhex(w.next()?)?;
            w.next().is_none().then(|| (AgentId::new(id), run))
        })
        .collect()
}

pub fn hex(run: &[u8; 16]) -> String {
    run.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn unhex(s: &str) -> Option<[u8; 16]> {
    if s.len() != 32 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut run = [0; 16];
    for (i, b) in run.iter_mut().enumerate() {
        *b = u8::from_str_radix(s.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    Some(run)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    const RUN: [u8; 16] = [7; 16];
    const OTHER: [u8; 16] = [9; 16];

    fn live(entries: &[(&str, [u8; 16], bool)]) -> BTreeMap<AgentId, Live> {
        entries
            .iter()
            .map(|(id, run, structured)| {
                (
                    AgentId::new(*id),
                    Live {
                        run: *run,
                        structured: *structured,
                        terminal: false,
                    },
                )
            })
            .collect()
    }

    fn id(s: &str) -> AgentId {
        AgentId::new(s)
    }

    /// A data folder with `agent-1` (structured, run [`RUN`]) seen, and its request `request` taken up by a look at `at`: the
    /// outcome and the answers not written yet.
    fn looked(name: &str, request: Request, at: u64) -> (PathBuf, Standby, Answers) {
        let tmp = std::env::temp_dir().join(format!("agora-standby-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let l = live(&[("agent-1", RUN, true)]);
        let mut s = Standby::open(Some(&tmp));
        s.look(true, &l, at - 200);
        prepare(&tmp).unwrap();
        agora_platform::write_private(&request_path(&tmp, "agent-1"), request.line().as_bytes())
            .unwrap();
        let (done, answers) = s.look_unanswered(true, &l, at);
        assert_eq!(done.len(), 1);
        (tmp, s, answers)
    }

    /// t-15520: `path` held as a virus scanner or an indexer may: shared for read only, so it cannot be replaced meanwhile (a plain
    /// `std::fs::File` shares delete and keeps nobody out). Windows only: elsewhere an open file keeps nobody out anyway.
    #[cfg(windows)]
    fn hold_unshared(path: &Path) -> std::fs::File {
        use std::os::windows::fs::OpenOptionsExt;
        std::fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(path)
            .unwrap()
    }

    fn answer_of(tmp: &Path) -> (Outcome, u64) {
        Outcome::parse(&std::fs::read_to_string(result_path(tmp, "agent-1")).unwrap()).unwrap()
    }

    /// t-15520: an answer whose result file another program holds for a moment (on Windows a virus scanner, an indexer, a backup) is
    /// written once it is let go, not dropped. Windows only: elsewhere nothing holds a file.
    #[cfg(windows)]
    #[test]
    fn an_answer_whose_file_is_held_for_a_moment_is_written_once_it_is_let_go() {
        let (tmp, _s, answers) = looked("held", Request::On(1_000), 1_200);
        agora_platform::write_private(
            &result_path(&tmp, "agent-1"),
            Outcome::Off.line(500).as_bytes(),
        )
        .unwrap();
        let held = hold_unshared(&result_path(&tmp, "agent-1"));
        let letting_go = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            drop(held);
        });
        // Far more than the moment it is held: the test is about waiting, not about the constant.
        answers.write(&Mutex::default(), Duration::from_secs(30));
        letting_go.join().unwrap();
        assert_eq!(answer_of(&tmp), (Outcome::Bound(RUN), 1_200));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// t-15520: a later look's answer written first is not replaced by an earlier look's written after it.
    #[test]
    fn an_older_answer_never_takes_a_newer_ones_place() {
        let (tmp, mut s, older) = looked("order", Request::On(1_000), 1_200);
        agora_platform::write_private(
            &request_path(&tmp, "agent-1"),
            Request::Off(1_300).line().as_bytes(),
        )
        .unwrap();
        let (done, newer) = s.look_unanswered(true, &live(&[("agent-1", RUN, true)]), 1_400);
        assert_eq!(done, [(id("agent-1"), Outcome::Off)]);
        let answered = Mutex::default();
        newer.write(&answered, Duration::ZERO);
        older.write(&answered, Duration::ZERO);
        assert_eq!(answer_of(&tmp), (Outcome::Off, 1_400));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// ADR-0167 point 4: the reach file holds what the node last said, is written only when that changes, names only the enrolled
    /// agents whose reach changed, and is gone once no run is enrolled (or at the node's next start).
    #[test]
    fn the_reach_file_follows_what_the_node_says() {
        let tmp = std::env::temp_dir().join(format!("agora-standby-reach-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let mut s = Standby::open(Some(&tmp));
        let id = |n: &str| AgentId::new(n);
        s.bound.insert(id("agent-1"), [1; 16]);
        let said = |pairs: &[(&str, &'static str)]| -> BTreeMap<AgentId, &'static str> {
            pairs.iter().map(|(a, w)| (AgentId::new(*a), *w)).collect()
        };
        assert_eq!(
            s.note_reach(said(&[("agent-1", "wake"), ("agent-2", "unread")])),
            [(id("agent-1"), "wake")]
        );
        assert_eq!(
            read_reach(&tmp),
            [
                ("agent-1".to_string(), "wake".to_string()),
                ("agent-2".to_string(), "unread".to_string())
            ]
        );
        assert!(s
            .note_reach(said(&[("agent-1", "wake"), ("agent-2", "unread")]))
            .is_empty());
        // Only an enrolled agent's change is for the log; the file says every agent's.
        assert!(s
            .note_reach(said(&[("agent-1", "wake"), ("agent-2", "waiting")]))
            .is_empty());
        assert_eq!(read_reach(&tmp)[1].1, "waiting");
        assert_eq!(
            s.note_reach(said(&[("agent-1", "waiting"), ("agent-2", "waiting")])),
            [(id("agent-1"), "waiting")]
        );
        assert!(s.note_reach(BTreeMap::new()).is_empty());
        assert!(read_reach(&tmp).is_empty());
        assert!(!tmp.join(DIR).join(REACH).exists());
        // A file left by an earlier node is removed at the start, and lines that are not the node's are not read.
        prepare(&tmp).unwrap();
        std::fs::write(
            tmp.join(DIR).join(REACH),
            "agent-1 wake\nbad id\nagent-2 maybe\n",
        )
        .unwrap();
        assert_eq!(
            read_reach(&tmp),
            [("agent-1".to_string(), "wake".to_string())]
        );
        // t-12464: the file of agents no wake reaches is the earlier node's too.
        std::fs::write(tmp.join(DIR).join(HOST_RESTARTED), "agent-1\nbad id\n").unwrap();
        assert_eq!(read_host_restarted(&tmp), ["agent-1"]);
        let _ = Standby::open(Some(&tmp));
        assert!(read_reach(&tmp).is_empty());
        assert!(read_host_restarted(&tmp).is_empty());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// Takes every right off `path`, or gives the owner's back.
    #[cfg(unix)]
    fn seal(path: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    }

    /// F517900: what the owner turned off stays off while its file cannot be read, and the file is not written over.
    #[cfg(unix)]
    #[test]
    fn a_decline_that_cannot_be_read_is_not_forgotten() {
        let dir = std::env::temp_dir().join(format!("standby-sealed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        prepare(&dir).unwrap();
        let mut l = live(&[("agent-1", RUN, false), ("agent-3", OTHER, false)]);
        for a in ["agent-1", "agent-3"] {
            l.get_mut(&id(a)).unwrap().terminal = true;
        }
        let mut s = Standby::open(Some(&dir));
        s.decide(true, &l, &id("agent-1"), Some(Request::Off(1_600)), 1_600);
        s.look(true, &l, 1_700);
        let file = dir.join(DIR).join(DECLINED);
        seal(&file, 0o000);
        let mut s = Standby::open(Some(&dir));
        let declined = s.declined(&id("agent-1"), Some(RUN));
        s.look(true, &l, 1_800);
        s.decide(true, &l, &id("agent-3"), Some(Request::On(1_900)), 1_900);
        s.look(true, &l, 2_000);
        let there = file.exists();
        if there {
            seal(&file, 0o600);
        }
        assert!(there, "the file was removed");
        assert!(declined);
        let mut s = Standby::open(Some(&dir));
        s.look(true, &l, 3_000);
        assert!(s.declined(&id("agent-1"), Some(RUN)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0167 Amendment A: a terminal agent the node can type a notice into is bound like a structured one; the owner's `off`
    /// for a live run declines it (the machine's line then does not cover it) until an `on`, and the decline ends with its run and
    /// is read back at the node's next start. One that cannot be woken is not declined either.
    #[test]
    fn a_terminal_run_is_bound_and_an_off_declines_the_run_until_it_ends() {
        let dir = std::env::temp_dir().join(format!("standby-declined-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        prepare(&dir).unwrap();
        let mut s = Standby::open(Some(&dir));
        let mut l = live(&[("agent-1", RUN, false), ("agent-2", OTHER, false)]);
        l.get_mut(&id("agent-1")).unwrap().terminal = true;
        s.look(true, &l, 1_000);
        assert_eq!(
            s.decide(true, &l, &id("agent-1"), Some(Request::On(1_000)), 1_500),
            Outcome::Bound(RUN)
        );
        assert!(s.enrolled(&id("agent-1"), Some(RUN)));
        assert_eq!(
            s.decide(true, &l, &id("agent-1"), Some(Request::Off(1_600)), 1_600),
            Outcome::Off
        );
        assert!(!s.enrolled(&id("agent-1"), Some(RUN)));
        assert!(s.declined(&id("agent-1"), Some(RUN)));
        assert!(!s.declined(&id("agent-1"), Some(OTHER)));
        // An agent that cannot be woken: off as before, nothing declined.
        s.decide(true, &l, &id("agent-2"), Some(Request::Off(1_600)), 1_600);
        assert!(!s.declined(&id("agent-2"), Some(OTHER)));
        s.look(true, &l, 1_700);
        assert_eq!(
            std::fs::read_to_string(dir.join(DIR).join(DECLINED)).unwrap(),
            format!("agent-1 {}\n", hex(&RUN))
        );
        // Kept through a restart and through `mesh.standby = off` (a decline only narrows).
        let mut s = Standby::open(Some(&dir));
        s.look(false, &l, 2_000);
        assert!(s.declined(&id("agent-1"), Some(RUN)));
        // An `on` takes it back.
        s.decide(true, &l, &id("agent-1"), Some(Request::On(2_100)), 2_100);
        assert!(!s.declined(&id("agent-1"), Some(RUN)));
        s.decide(true, &l, &id("agent-1"), Some(Request::Off(2_200)), 2_200);
        // Its run ends: the decline goes, and so does the file.
        let mut ended = l.clone();
        ended.get_mut(&id("agent-1")).unwrap().run = OTHER;
        s.look(true, &ended, 40_000);
        assert!(!s.declined(&id("agent-1"), Some(RUN)));
        assert!(!dir.join(DIR).join(DECLINED).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_on_binds_the_live_run_of_a_structured_agent_only() {
        let mut s = Standby::open(None);
        let l = live(&[("agent-1", RUN, true), ("agent-2", OTHER, false)]);
        s.look(true, &l, 1_000);
        let on = Some(Request::On(1_000));
        assert_eq!(
            s.decide(true, &l, &id("agent-1"), on, 1_500),
            Outcome::Bound(RUN)
        );
        assert!(s.enrolled(&id("agent-1"), Some(RUN)));
        assert!(!s.enrolled(&id("agent-1"), Some(OTHER)));
        assert!(!s.enrolled(&id("agent-1"), None));
        assert_eq!(
            s.decide(true, &l, &id("agent-2"), on, 1_500),
            Outcome::Refused(Refusal::Unsupported)
        );
        assert_eq!(
            s.decide(true, &l, &id("agent-3"), on, 1_500),
            Outcome::Refused(Refusal::NotRunning)
        );
        assert_eq!(
            s.decide(false, &l, &id("agent-1"), on, 1_500),
            Outcome::Refused(Refusal::Policy)
        );
        assert_eq!(
            s.decide(true, &l, &id("agent-1"), None, 1_500),
            Outcome::Refused(Refusal::Unreadable)
        );
    }

    #[test]
    fn a_request_older_than_the_run_or_than_a_minute_is_stale() {
        let mut s = Standby::open(None);
        let l = live(&[("agent-1", RUN, true)]);
        s.look(true, &l, 10_000);
        // Asked before the node first saw this run: it may have been meant for an earlier one.
        assert_eq!(
            s.decide(true, &l, &id("agent-1"), Some(Request::On(9_999)), 10_001),
            Outcome::Refused(Refusal::Stale)
        );
        assert_eq!(
            s.decide(
                true,
                &l,
                &id("agent-1"),
                Some(Request::On(10_000)),
                10_000 + STALE_MS + 1
            ),
            Outcome::Refused(Refusal::Stale)
        );
        assert!(!s.enrolled(&id("agent-1"), Some(RUN)));

        // Runs are noted at every look, also one that does nothing else (review of S3a): a request made after the run was noted is
        // taken even when this is the first full look.
        let mut quiet = Standby::open(None);
        quiet.note_runs([RUN].into_iter(), 1_000);
        assert_eq!(
            quiet.decide(true, &l, &id("agent-1"), Some(Request::On(2_000)), 5_000),
            Outcome::Bound(RUN)
        );
    }

    #[test]
    fn a_binding_ends_with_its_run_and_never_moves_to_a_new_one() {
        let mut s = Standby::open(None);
        let l = live(&[("agent-1", RUN, true)]);
        s.look(true, &l, 1_000);
        s.decide(true, &l, &id("agent-1"), Some(Request::On(1_000)), 1_000);
        s.look(true, &l, 2_000);
        assert!(s.enrolled(&id("agent-1"), Some(RUN)));
        // The agent restarted: a new run under the same id is not enrolled, and the old binding is gone.
        let restarted = live(&[("agent-1", OTHER, true)]);
        s.look(true, &restarted, 3_000);
        assert!(!s.enrolled(&id("agent-1"), Some(OTHER)));
        s.look(true, &l, 4_000);
        assert!(!s.enrolled(&id("agent-1"), Some(RUN)));
        assert_eq!(s.bound().count(), 0);
    }

    #[test]
    fn a_binding_read_at_the_start_waits_a_moment_for_its_agent_to_be_taken_up() {
        let tmp = std::env::temp_dir().join(format!("agora-standby-grace-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join(DIR)).unwrap();
        let file = format!(
            "agent-1 {}\nagent-2 {}\nagent-3 {}\n",
            hex(&RUN),
            hex(&OTHER),
            hex(&RUN)
        );
        std::fs::write(tmp.join(DIR).join(BOUND), file).unwrap();
        let mut s = Standby::open(Some(&tmp));
        // First look: agent-1 not taken up yet (kept), agent-2 runs with another run (dropped at once).
        s.look(true, &live(&[("agent-2", RUN, true)]), 1_000);
        assert_eq!(
            s.bound().map(|(id, _)| id.as_str()).collect::<Vec<_>>(),
            ["agent-1", "agent-3"]
        );
        // agent-1 is taken up with its run: kept for good. agent-3 never shows up: dropped when the moment is over.
        let up = live(&[("agent-1", RUN, true)]);
        s.look(true, &up, 2_000);
        assert!(s.enrolled(&id("agent-1"), Some(RUN)));
        s.look(true, &up, 1_000 + LOADED_GRACE_MS);
        assert_eq!(
            s.bound().map(|(id, _)| id.as_str()).collect::<Vec<_>>(),
            ["agent-1"]
        );
        // Seen once, agent-1 is an ordinary binding: its run ending ends it, even within the moment.
        let mut again = Standby::open(Some(&tmp));
        again.look(true, &up, 5_000);
        again.look(true, &BTreeMap::new(), 6_000);
        assert_eq!(again.bound().count(), 0);
        // A binding made by a request after the start is never kept unseen.
        let mut fresh = Standby::open(None);
        fresh.look(true, &up, 1_000);
        fresh.decide(true, &up, &id("agent-1"), Some(Request::On(1_000)), 1_000);
        fresh.look(true, &BTreeMap::new(), 1_100);
        assert_eq!(fresh.bound().count(), 0);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn nothing_bound_and_no_new_request_wants_no_look() {
        let tmp = std::env::temp_dir().join(format!("agora-standby-want-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        assert!(!Standby::open(None).wanted());
        assert!(!Standby::open(Some(&tmp)).wanted(), "no folder yet");
        prepare(&tmp).unwrap();
        let mut s = Standby::open(Some(&tmp));
        let l = live(&[("agent-1", RUN, true)]);
        // The folder just changed: wanted until a look read it and it settled.
        assert!(s.wanted());
        std::thread::sleep(SETTLED + std::time::Duration::from_millis(100));
        s.look(true, &l, 1_000);
        assert!(!s.wanted());
        agora_platform::write_private(
            &request_path(&tmp, "agent-1"),
            Request::On(1_000).line().as_bytes(),
        )
        .unwrap();
        assert!(s.wanted());
        s.look(true, &l, 1_200);
        assert!(s.wanted(), "a binding is kept up at each look");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn the_policy_off_drops_every_binding_and_off_drops_one() {
        let mut s = Standby::open(None);
        let l = live(&[("agent-1", RUN, true), ("agent-2", OTHER, true)]);
        s.look(true, &l, 1_000);
        for a in ["agent-1", "agent-2"] {
            s.decide(true, &l, &id(a), Some(Request::On(1_000)), 1_000);
        }
        assert_eq!(
            s.decide(true, &l, &id("agent-2"), Some(Request::Off(1_100)), 1_100),
            Outcome::Off
        );
        assert!(s.enrolled(&id("agent-1"), Some(RUN)));
        assert!(!s.enrolled(&id("agent-2"), Some(OTHER)));
        s.look(false, &l, 2_000);
        assert_eq!(s.bound().count(), 0);
    }

    #[test]
    fn requests_and_results_go_through_the_owners_files() {
        let tmp = std::env::temp_dir().join(format!("agora-standby-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        prepare(&tmp).unwrap();
        let l = live(&[("agent-1", RUN, true), ("agent-2", OTHER, false)]);
        let mut s = Standby::open(Some(&tmp));
        s.look(true, &l, 1_000);
        agora_platform::write_private(
            &request_path(&tmp, "agent-1"),
            Request::On(1_000).line().as_bytes(),
        )
        .unwrap();
        agora_platform::write_private(
            &request_path(&tmp, "agent-2"),
            Request::On(1_000).line().as_bytes(),
        )
        .unwrap();
        // A name that is not a request, and a request for a name that is not an agent id, are left alone / ignored.
        std::fs::write(tmp.join(DIR).join(REQUESTS).join("notes.txt"), "on 1").unwrap();
        let mut done = s.look(true, &l, 1_200);
        done.sort_by(|a, b| a.0.as_str().cmp(b.0.as_str()));
        assert_eq!(
            done,
            [
                (id("agent-1"), Outcome::Bound(RUN)),
                (id("agent-2"), Outcome::Refused(Refusal::Unsupported))
            ]
        );
        assert!(!request_path(&tmp, "agent-1").exists());
        let read = |a: &str| {
            Outcome::parse(&std::fs::read_to_string(result_path(&tmp, a)).unwrap()).unwrap()
        };
        assert_eq!(read("agent-1"), (Outcome::Bound(RUN), 1_200));
        assert_eq!(
            read("agent-2"),
            (Outcome::Refused(Refusal::Unsupported), 1_200)
        );
        assert_eq!(read_bound(&tmp), ["agent-1"]);
        // Nothing new in the folder: nothing taken.
        assert!(s.look(true, &l, 1_300).is_empty());

        // The node starts again with the same run live: still enrolled. With the run gone: dropped from the file too.
        let mut again = Standby::open(Some(&tmp));
        again.look(true, &l, 2_000);
        assert!(again.enrolled(&id("agent-1"), Some(RUN)));
        let mut gone = Standby::open(Some(&tmp));
        gone.look(true, &BTreeMap::new(), 3_000);
        gone.look(true, &BTreeMap::new(), 3_000 + LOADED_GRACE_MS);
        assert!(!gone.enrolled(&id("agent-1"), Some(RUN)));
        assert_eq!(
            std::fs::read_to_string(tmp.join(DIR).join(BOUND)).unwrap(),
            ""
        );
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn lines_and_names_are_read_strictly() {
        assert_eq!(Request::parse("on 12\n"), Some(Request::On(12)));
        assert_eq!(Request::parse("off 3"), Some(Request::Off(3)));
        for bad in ["", "on", "on x", "on 1 2", "yes 1", "ON 1"] {
            assert_eq!(Request::parse(bad), None, "{bad}");
        }
        for ok in ["agent-1", "a.b_c"] {
            assert!(file_name_ok(ok), "{ok}");
        }
        for bad in ["", "..", ".x", "a/b", "a b", &"a".repeat(65)] {
            assert!(!file_name_ok(bad), "{bad}");
        }
        assert_eq!(unhex(&hex(&RUN)), Some(RUN));
        assert_eq!(unhex("zz"), None);
        let bound = parse_bound(&format!(
            "agent-1 {}\nbad\n../x {}\nagent-2 {} extra\n",
            hex(&RUN),
            hex(&RUN),
            hex(&OTHER)
        ));
        assert_eq!(bound.len(), 1);
        for o in [
            Outcome::Bound(RUN),
            Outcome::Off,
            Outcome::Refused(Refusal::Stale),
        ] {
            assert_eq!(Outcome::parse(&o.line(5)), Some((o, 5)));
        }
    }
}
