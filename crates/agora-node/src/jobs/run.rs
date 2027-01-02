//! ADR-0197 section 2 (slice b2, t-11275): running one job, the agent's own command, to its end. The runner (the next slice) decides
//! when; this runs it, as a flow check runs (`crate::flow_checks`), with what section 2 sets on every job:
//!
//! - The `argv` alone, no shell, in a folder of the agent's checkout that never leads out of it, through a link either.
//! - The environment the caller gives (the agent's own, rebuilt from its launch), with the runner's `CARGO_TARGET_DIR` for a build or a
//!   test unless the agent names one; no input.
//! - The agent's own confinement when it is confined, refused where it cannot be put on the job.
//! - The lowest CPU and I/O priority (`PipedStart::background`), and, where the system offers scopes, a
//!   scope of its own capped in memory; the cap is read back once the job is in its scope, and a job whose cap is not in force is ended
//!   rather than run uncapped.
//! - A time limit, past which the whole tree and what is left in its scope are ended; the same on a cancel.
//! - All output is read: the first [`LOG_HEAD`] bytes go to the log as they come, then a line saying output was cut, then the last
//!   [`KEPT_OUTPUT`] bytes once it ends. The tail the agent and the window see is the end of those, with the node's secret values
//!   replaced before it is cut.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use super::{Class, Ended};
use crate::spawn_record::{end_as_it_is, same_process, still_runs, Ending};

/// How much of a job's output its log holds from the start.
pub const LOG_HEAD: u64 = 32 << 20;
/// How much of its end is kept to finish the log and to read the tail from.
pub const KEPT_OUTPUT: usize = 64 * 1024;
/// What a job's helpers that left its process group get to end by themselves after a timeout or a cancel, before its scope is ended.
pub const SCOPE_GRACE: Duration = Duration::from_secs(2);
/// How long the system is asked whether a job a signal ended went over its memory cap.
const MEMORY_SETTLE: Duration = Duration::from_secs(2);
/// How long a job's program may take to be in its scope before its cap is taken as not in force.
const SCOPE_FOUND_WITHIN: Duration = Duration::from_secs(5);
/// How often a running job's scope is read for its figures.
const FIGURES_EVERY: Duration = Duration::from_secs(1);
/// What a job's helpers that left its process group get after it ended by itself, before what is left in its scope is ended.
const LEFT_GRACE: Duration = Duration::from_millis(500);
/// How many chunks of output wait between the readers and the job's loop; a job that writes faster waits on its own pipe.
const CHUNKS_WAITING: usize = 16;
/// How often a job's memory is read where the runner watches it itself ([`Place::memory_watch`]): a program can pass its limit by what it
/// takes in this time.
const WATCH_EVERY: Duration = Duration::from_millis(500);
/// How many chunks one turn of the job's loop takes before it looks at a cancel, the time limit and the scope again.
const CHUNKS_PER_TURN: usize = 64;

/// One job to run, its request already checked (sizes, the variables it may set).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    pub argv: Vec<String>,
    /// Relative to the checkout; never leaves it.
    pub dir: String,
    pub class: Class,
    pub timeout: Duration,
    /// The agent's own variables, then the ones it gave the job (those win).
    pub env: Vec<(String, String)>,
}

/// Where and how a job runs.
pub struct Place<'a> {
    pub checkout: &'a Path,
    /// The agent's confinement, when it runs confined.
    pub sandbox: Option<&'a agora_platform::Sandbox>,
    /// A build's or a test's own target folder (one per worktree), set unless the job's variables name one.
    pub target_dir: Option<PathBuf>,
    /// The memory cap of its scope; `None`: no cap.
    pub memory_cap: Option<u64>,
    /// The memory its tree may hold where the system can hold it to no cap (macOS, t-12690): read every [`WATCH_EVERY`], and the job is
    /// ended over it. A bound by monitoring, so never said as a cap ([`Outcome::memory_cap_bytes`]); `None`: not watched.
    pub memory_watch: Option<u64>,
    /// Whether this process makes the scope, for a confined job on Linux (ADR-0197 Amendment A), decided when the job was admitted, with
    /// the cap its row shows ([`agora_platform::confined_job_scopes`]). A scope that then cannot be made refuses the job.
    pub makes_scope: bool,
    /// The scope's name (`agora-job-<agent>-<job>-<node pid>`), made into its unit by the platform.
    pub scope_name: String,
    /// Told the job's first process once, right after its start (t-12903: kept, so the next node can end what a killed one left).
    pub on_first: Option<&'a dyn Fn(&agora_platform::ProcessIdentity)>,
    /// Told now and then ([`super::left::SEEN_EVERY`]), on the job's own thread, a moment ([`agora_platform::process_clock`]) at which its
    /// first process had not ended, with the job's processes that made a session of their own ([`super::left::Apart`]).
    pub on_alive: Option<&'a OnAlive<'a>>,
    /// Told what the job uses each time its thread read it (its scope, its capped tree, the tree it watches, or, with none
    /// of these, the tree it looks at for [`Place::on_alive`]), at most every [`FIGURES_EVERY`].
    pub on_used: Option<&'a dyn Fn(Used)>,
}

/// What [`Place::on_alive`] is told.
pub type OnAlive<'a> = dyn Fn(u64, &[super::left::LastSeen]) + 'a;

/// What a running job uses, as its own thread last read it. Zero: not measured.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Used {
    pub cpu_ms: u64,
    pub memory_bytes: u64,
    pub memory_peak_bytes: u64,
}

/// How a job ran.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub ended: Ended,
    pub duration: Duration,
    /// Where its scope or its tree could be read.
    pub memory_peak_bytes: Option<u64>,
    pub cpu_ms: Option<u64>,
    /// The cap it ran under, read back from its scope; `None`: no cap.
    pub memory_cap_bytes: Option<u64>,
    /// How many processes were still in its scope when it ended (helpers that left its process group) and were ended with it.
    pub left_ended: u32,
    /// Whether its I/O priority was lowered, where that can be read.
    pub io_lowered: Option<bool>,
    /// The end of its output, redacted, without control characters but newlines and tabs: at most 4 KiB. Untrusted.
    pub tail: String,
}

/// Why a variable is not one a job may be given; `None` when it may. A job is its agent's own command, so it may set what the agent
/// could set in its own terminal, `PATH` included for an agent that is not confined; never a name the node owns (`AGORA_*`), one that
/// changes how programs load or start (`LD_*`, `DYLD_*`, `BASH_ENV`, `ENV`), and for a confined agent, never `PATH` or a name its
/// confinement takes away (`scrubbed`).
pub fn env_refused(name: &str, confined: bool, scrubbed: &[String]) -> bool {
    let malformed = name.is_empty() || name.contains('=') || name.contains('\0');
    let owned = name.starts_with("AGORA_");
    let loader =
        name.starts_with("LD_") || name.starts_with("DYLD_") || matches!(name, "BASH_ENV" | "ENV");
    let narrowed = confined
        && (name == "PATH"
            || scrubbed.iter().any(|s| match s.strip_suffix('*') {
                Some(prefix) => name.starts_with(prefix),
                None => s == name,
            }));
    malformed || owned || loader || narrowed
}

/// The variables a job starts with: the job's own (`job.env`, the agent's then the job's), and a build's or a test's target folder
/// unless they name one.
fn environment(job: &Job, place: &Place) -> Vec<(std::ffi::OsString, std::ffi::OsString)> {
    let mut env: Vec<(std::ffi::OsString, std::ffi::OsString)> =
        job.env.iter().map(|(k, v)| (k.into(), v.into())).collect();
    let builds = matches!(job.class, Class::Build | Class::Test);
    if let Some(dir) = place.target_dir.as_ref().filter(|_| builds) {
        if !job.env.iter().any(|(k, _)| k == "CARGO_TARGET_DIR") {
            env.push(("CARGO_TARGET_DIR".into(), dir.into()));
        }
    }
    env
}

/// The log a job writes: its first [`LOG_HEAD`] bytes as they come, then one line saying the middle was cut, then its kept end.
struct Log {
    file: std::fs::File,
    written: u64,
    cut: bool,
}

impl Log {
    fn push(&mut self, chunk: &[u8]) {
        if self.cut {
            return;
        }
        let room = LOG_HEAD.saturating_sub(self.written);
        let take = chunk.len().min(usize::try_from(room).unwrap_or(usize::MAX));
        // A log that cannot be written loses its text, never the job.
        let _ = self.file.write_all(&chunk[..take]);
        self.written += take as u64;
        if take < chunk.len() {
            self.cut = true;
        }
    }

    fn finish(&mut self, kept: &[u8]) {
        if self.cut {
            let _ = self
                .file
                .write_all(b"\n[agora: output cut here; its last 64 KiB follow]\n");
            let _ = self.file.write_all(kept);
        }
        let _ = self.file.flush();
    }
}

/// The last `cap` bytes of a stream, kept as it comes.
struct Kept {
    buf: Vec<u8>,
    cap: usize,
}

impl Kept {
    fn push(&mut self, chunk: &[u8]) {
        self.buf.extend_from_slice(chunk);
        if self.buf.len() > 2 * self.cap {
            let cut = self.buf.len() - self.cap;
            self.buf.drain(..cut);
        }
    }

    fn last(&self) -> &[u8] {
        &self.buf[self.buf.len().saturating_sub(self.cap)..]
    }
}

/// Takes at most `max` chunks of output that wait in `rx` into the log and the kept end; how many it took. The rest wait for the next
/// turn, so the job's loop looks at a cancel, the time limit and the scope however fast the job writes.
fn drain(rx: &mpsc::Receiver<Vec<u8>>, log: &mut Log, kept: &mut Kept, max: usize) -> usize {
    let mut n = 0;
    for chunk in rx.try_iter().take(max) {
        log.push(&chunk);
        kept.push(&chunk);
        n += 1;
    }
    n
}

/// The job's scope while it runs: found once its program is in it, its cap checked, its figures read.
struct Scope {
    unit: String,
    found: Option<agora_platform::AgentScope>,
    /// The memory in use at the last reading.
    memory: u64,
    peak: u64,
    cpu_usec: u64,
    /// The memory controller's count of processes it ended at the cap (`memory.events` `oom_kill`), a child's included.
    oom_kills: u64,
    read_at: Option<Instant>,
}

impl Scope {
    /// Looks for the scope (until it is found) and reads its figures at most every [`FIGURES_EVERY`]; `Err` when the cap asked for is
    /// not the one in force.
    fn tick(&mut self, pid: u32, cap: Option<u64>) -> Result<(), ()> {
        if self.read_at.is_some_and(|t| t.elapsed() < FIGURES_EVERY) {
            return Ok(());
        }
        if self.found.is_none() {
            self.found = agora_platform::job_scope_named(pid, &self.unit);
            if let (Some(scope), Some(cap)) = (&self.found, cap) {
                if !cap_in_force(&scope.dir, cap) {
                    return Err(());
                }
            }
        }
        if let Some(usage) = self.found.as_ref().and_then(agora_platform::scope_usage) {
            self.memory = usage.memory_bytes;
            self.peak = self
                .peak
                .max(usage.memory_peak_bytes)
                .max(usage.memory_bytes);
            self.cpu_usec = self.cpu_usec.max(usage.cpu_usec);
            self.read_at = Some(Instant::now());
        }
        if let Some(events) = self
            .found
            .as_ref()
            .and_then(|s| std::fs::read_to_string(s.dir.join("memory.events")).ok())
        {
            let kills = events
                .lines()
                .find_map(|l| l.strip_prefix("oom_kill "))
                .and_then(|n| n.trim().parse::<u64>().ok())
                .unwrap_or(0);
            self.oom_kills = self.oom_kills.max(kills);
        }
        Ok(())
    }
}

/// A job's memory and CPU time where the runner has to watch it itself ([`Place::memory_watch`]).
struct Watched {
    /// The last read.
    now: Option<u64>,
    /// The most read so far.
    peak: Option<u64>,
    /// The most CPU time read so far: what ended apart from the tree leaves a later reading.
    cpu_usec: u64,
    read_at: Option<Instant>,
    /// The tree of the last read, for [`super::left::Apart`]: one reading of the process table serves both.
    tree: Option<super::left::Tree>,
}

impl Watched {
    /// Reads what the tree of `pid` holds, at most every [`WATCH_EVERY`], on the job's own thread; whether it is over `max`. A tree that
    /// is gone, or cannot be read this time, is not over.
    fn over(&mut self, pid: u32, max: u64) -> bool {
        if self.read_at.is_some_and(|t| t.elapsed() < WATCH_EVERY) {
            return false;
        }
        self.read_at = Some(Instant::now());
        self.tree = super::left::Tree::read(pid);
        let tree = self.tree.take();
        self.reads(tree.as_ref());
        self.tree = tree;
        self.now.is_some_and(|n| n > max)
    }

    /// What `tree`, just read, uses.
    fn reads(&mut self, tree: Option<&super::left::Tree>) {
        let used = tree.and_then(|t| agora_platform::used_by(&t.processes).ok());
        // What has ended and is not waited for yet is still in the tree and holds nothing: that is no figure of the job.
        self.now = used.map(|u| u.memory_bytes).filter(|n| *n > 0);
        self.peak = self.peak.max(self.now);
        self.cpu_usec = self.cpu_usec.max(used.map_or(0, |u| u.cpu_usec));
    }

    /// The job's own process with all that ended below it, read before each look whether it ended: then it is asked for the last time,
    /// and by then it has taken over what the others used. A job shorter than [`WATCH_EVERY`] is told by this alone.
    fn own_cpu(&mut self, pid: u32) {
        self.cpu_usec = self
            .cpu_usec
            .max(agora_platform::process_cpu_usec(pid).unwrap_or(0));
    }
}

/// The processes at or below `root` that are not in process group `job`, which the job's first process leads (a shell's job control, a
/// `setsid`).
///
/// `spare_agora`: what [`super::left::without_agora`] leaves out is passed over.
fn in_groups_of_their_own(
    root: u32,
    job: u32,
    spare_agora: bool,
) -> Vec<agora_platform::ProcessIdentity> {
    let tree = |root| {
        let all = agora_platform::process_tree(root).unwrap_or_default();
        if spare_agora {
            super::left::without_agora(all)
        } else {
            all
        }
    };
    let mut members: Vec<agora_platform::ProcessIdentity> = tree(root)
        .iter()
        .filter_map(|p| agora_platform::process_identity(p.pid).ok())
        .filter(|id| id.pid != job && id.group != job)
        .collect();
    if !members.is_empty() {
        // A pid in the tree before and after its identity was read is that member; one that ended in between and was given to another
        // process is under `root` no more.
        let still = tree(root);
        members.retain(|id| still.iter().any(|p| p.pid == id.pid));
    }
    members
}

/// Runs `end`, which ends process group `job` or more, and then ends what the processes `roots` had below them outside that group: named
/// before `end`, while their tree still stands, and each ended only while its pid and start time still name it. `still`: whether a root's
/// pid is still the process the caller means, asked after the look below it; when not, what was found there is a stranger's and is
/// passed over. How many of these were ended.
pub(super) fn end_with_apart(
    roots: &[u32],
    job: u32,
    spare_agora: bool,
    still: impl Fn(u32) -> bool,
    end: impl FnOnce(),
) -> usize {
    let mut apart = Vec::new();
    for root in roots {
        let below = in_groups_of_their_own(*root, job, spare_agora);
        if !still(*root) {
            continue;
        }
        for m in below {
            keep_once(&mut apart, m);
        }
    }
    end();
    // And what those started in between.
    for i in 0..apart.len() {
        let since = in_groups_of_their_own(apart[i].pid, job, spare_agora);
        // Asked after the look: a pid given to another process since names a stranger, and so does all below it.
        if !still_runs(&apart[i]) {
            continue;
        }
        for new in since {
            keep_once(&mut apart, new);
        }
    }
    apart
        .iter()
        .filter(|m| matches!(end_now(m), Ending::Ended))
        .count()
}

/// Adds `m`, or puts it in the place of the older reading of the same process, whose name or group may have changed since.
fn keep_once(apart: &mut Vec<agora_platform::ProcessIdentity>, m: agora_platform::ProcessIdentity) {
    match apart.iter_mut().find(|a| same_process(a, &m)) {
        Some(older) => *older = m,
        None => apart.push(m),
    }
}

/// Ends the process `m` names, read moments ago, also when it replaced its program since ([`crate::spawn_record::end_as_it_is`]).
pub(super) fn end_now(m: &agora_platform::ProcessIdentity) -> Ending {
    end_as_it_is(
        m.clone(),
        &agora_platform::process_identity,
        &agora_platform::kill_process_if_same,
    )
}

/// Whether the scope at `dir` holds exactly the cap `cap` (Linux `memory.max`): never "about" it, so a cap that did not apply is caught.
/// The kernel keeps it in whole pages, so the caps the runner asks for are whole MiB (`probe::CAP_GRAIN`).
fn cap_in_force(dir: &Path, cap: u64) -> bool {
    let max = std::fs::read_to_string(dir.join("memory.max")).ok();
    max.as_deref().map(str::trim) == Some(cap.to_string().as_str())
}

/// Runs `job` at `place` to its end, its time limit, or `stop`; its output goes to `log` as said above, and `redact` replaces the node's
/// known secret values in its tail. Blocks: the caller runs it on a thread of its own, never on an async executor.
pub fn run(
    job: &Job,
    place: &Place,
    log: std::fs::File,
    redact: &dyn Fn(&str) -> String,
    stop: &AtomicBool,
) -> Outcome {
    run_timed(job, place, log, redact, stop, &agora_platform::awake)
}

/// [`run`], with its time limit and the duration it reports measured on `awake` (t-14364: time asleep is not time worked, so on
/// Windows, where `Instant` counts a sleep, a job is not ended at the wake as having run out of time). A test gives it a clock of its
/// own.
fn run_timed(
    job: &Job,
    place: &Place,
    log: std::fs::File,
    redact: &dyn Fn(&str) -> String,
    stop: &AtomicBool,
    awake: &dyn Fn() -> Duration,
) -> Outcome {
    let started = Instant::now();
    let began = awake();
    let worked = || awake().saturating_sub(began);
    let done = |ended: Ended, tail: String| Outcome {
        ended,
        duration: worked(),
        memory_peak_bytes: None,
        cpu_ms: None,
        memory_cap_bytes: None,
        left_ended: 0,
        io_lowered: None,
        tail,
    };
    let dir = match crate::flow_checks::folder(place.checkout, &job.dir) {
        Ok(d) => d,
        Err(_) => return done(Ended::Refused("checkout"), String::new()),
    };
    if job.argv.is_empty() {
        return done(Ended::Refused("start"), String::new());
    }
    // A scope where the system offers one, as an agent's own. A confined job's is made by this process, before the job's first step
    // (Amendment A): its confinement would keep the scope's helper from the user manager.
    let made = place
        .makes_scope
        .then(|| agora_platform::confined_job_scope(&place.scope_name, place.memory_cap))
        .flatten();
    if place.makes_scope && made.is_none() {
        return done(Ended::Refused("memory_cap"), String::new());
    }
    let (argv, unit) = if place.sandbox.is_none() {
        agora_platform::in_job_scope(job.argv.clone(), &place.scope_name, place.memory_cap)
    } else {
        (
            job.argv.clone(),
            made.as_ref().map(|s| s.unit().to_string()),
        )
    };
    let Some((program, args)) = argv.split_first() else {
        return done(Ended::Refused("start"), String::new());
    };
    // Without a scope, the tree's own cap where the system gives one (Windows: its job object, t-11956).
    let tree_cap = if unit.is_none() && agora_platform::TREE_CAPS_MEMORY {
        place.memory_cap
    } else {
        None
    };
    let mut env = environment(job, place);
    // What reaches the user's service manager, for the scope's helper (the job's environment need not hold it); a confined job
    // has no helper and gets none of it.
    if unit.is_some() && made.is_none() {
        for (k, v) in agora_platform::own_scope_env() {
            if !env
                .iter()
                .any(|(n, _)| n.as_os_str() == std::ffi::OsStr::new(&k))
            {
                env.push((k.into(), v.into()));
            }
        }
    }
    let piped = agora_platform::PipedStart {
        program: program.into(),
        args: args.iter().map(Into::into).collect(),
        env,
        cwd: Some(dir),
        sandbox: place.sandbox.cloned(),
        pass: None,
        pipe_stderr: true,
        // A job ends with its node, however the node ends (section 2: restarts).
        end_with_parent: true,
        background: true,
        scope: made,
        memory_max: tree_cap,
    };
    let (mut child, tree) = match agora_platform::start_piped_tree(&piped) {
        Ok(started) => started,
        Err(e) if piped.sandbox.is_some() && e.kind() == std::io::ErrorKind::Unsupported => {
            return done(Ended::Refused("confinement"), String::new())
        }
        Err(e) if agora_platform::scope_not_made(&e) => {
            // Never on without the cap its row shows. A user bus that went away since it was last asked is asked again, so the
            // next job finds the truth; what the manager may still keep of this scope is cleared.
            crate::log_line!("job scope not made: {e}");
            agora_platform::recheck_confined_job_scopes();
            if let Some(u) = &unit {
                agora_platform::job_scope_ended_by_memory(u, Duration::ZERO);
            }
            let ended = if stop.load(Ordering::SeqCst) {
                Ended::Cancelled
            } else {
                Ended::Refused("memory_cap")
            };
            return done(ended, String::new());
        }
        Err(e) => {
            // The kind of error only, for whoever reads the node's log: never a path, never the job's words.
            crate::log_line!("job start failed: {:?}", e.kind());
            return done(Ended::Refused("start"), String::new());
        }
    };
    // The tree's cap read back from the system: a cap asked for and not in force never runs on uncapped.
    if tree_cap.is_some() && tree.memory_cap() != tree_cap {
        agora_platform::kill_tree(&mut child, &tree);
        return done(Ended::Refused("memory_cap"), String::new());
    }
    let pid = child.id();
    if let Some(told) = place.on_first {
        if let Ok(first) = agora_platform::process_identity(pid) {
            told(&first);
        }
    }
    let io_lowered = agora_platform::io_priority_idle(pid);
    drop(child.stdin.take());
    // Bounded: a job that writes faster than its output is taken waits on its own pipe, and the node's memory stays bounded.
    let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(CHUNKS_WAITING);
    let streams: [Option<Box<dyn Read + Send>>; 2] = [
        child
            .stdout
            .take()
            .map(|s| Box::new(s) as Box<dyn Read + Send>),
        child
            .stderr
            .take()
            .map(|s| Box::new(s) as Box<dyn Read + Send>),
    ];
    for mut stream in streams.into_iter().flatten() {
        let tx = tx.clone();
        let _ = std::thread::Builder::new()
            .name("agora-job-out".into())
            .spawn(move || {
                let mut chunk = [0u8; 8192];
                while let Ok(n) = stream.read(&mut chunk) {
                    if n == 0 || tx.send(chunk[..n].to_vec()).is_err() {
                        break;
                    }
                }
            });
    }
    drop(tx);
    let mut log = Log {
        file: log,
        written: 0,
        cut: false,
    };
    let mut kept = Kept {
        buf: Vec::new(),
        cap: KEPT_OUTPUT,
    };
    let mut scope = Scope {
        unit: unit.clone().unwrap_or_default(),
        found: None,
        memory: 0,
        peak: 0,
        cpu_usec: 0,
        oom_kills: 0,
        read_at: None,
    };
    let limit = job.timeout;
    let mut told_alive: Option<Instant> = None;
    let mut tree_usage: Option<agora_platform::ScopeUsage> = None;
    let mut tree_read: Option<Instant> = None;
    let mut used_told: Option<Instant> = None;
    let mut watched = Watched {
        now: None,
        peak: None,
        cpu_usec: 0,
        read_at: None,
        tree: None,
    };
    // Only where neither a scope nor a job object holds what the job starts.
    let mut apart = (unit.is_none() && !agora_platform::TREE_CAPS_MEMORY)
        .then(|| super::left::Apart::new(pid, place.scope_name.clone()));
    // Ends the tree and then what is left in the scope (helpers that left the job's group), as a stop ends an agent's.
    let mut left_ended = 0usize;
    let mut end_all =
        |child: &mut std::process::Child, scope: &Scope, apart: Option<&super::left::Apart>| {
            // A signal to the job's process group does not reach what it started in a group of its own; where no scope or job object holds
            // those either (macOS; on Linux a job on a machine with no user manager), they are named before the tree
            // falls apart and ended one by one. Those in a session of their own whose parent is gone are below it no more: kept while they were.
            let roots: &[u32] = if scope.found.is_none() && !agora_platform::TREE_CAPS_MEMORY {
                &[pid]
            } else {
                &[]
            };
            // This process's own child, not collected before `kill_tree`: its pid is no other's.
            left_ended += end_with_apart(
                roots,
                pid,
                false,
                |_| true,
                || agora_platform::kill_tree(child, &tree),
            );
            if let Some(apart) = apart {
                left_ended += super::left::end_kept(apart.kept());
            }
            if let Some(s) = &scope.found {
                left_ended += agora_platform::end_agent_scope(s, SCOPE_GRACE);
            }
        };
    let ended = loop {
        // A bounded share of output each turn, so a cancel, the time limit and the scope are looked at however fast the job writes.
        drain(&rx, &mut log, &mut kept, CHUNKS_PER_TURN);
        if unit.is_some() {
            let looking = scope.found.is_none();
            if scope.tick(pid, place.memory_cap).is_err() {
                end_all(&mut child, &scope, apart.as_ref());
                break Ended::Refused("memory_cap");
            }
            if looking && scope.found.is_none() && started.elapsed() > SCOPE_FOUND_WITHIN {
                // The cap is not known to be in force: never run on uncapped.
                end_all(&mut child, &scope, apart.as_ref());
                break Ended::Refused("memory_cap");
            }
        }
        // A capped tree's figures are read now and then, which also keeps the system's queue of its job's messages short.
        if tree_cap.is_some() && tree_read.is_none_or(|t| t.elapsed() >= FIGURES_EVERY) {
            tree_usage = tree.usage().or(tree_usage);
            tree_read = Some(Instant::now());
        }
        if stop.load(Ordering::SeqCst) {
            end_all(&mut child, &scope, apart.as_ref());
            break Ended::Cancelled;
        }
        if place.memory_watch.is_some_and(|max| watched.over(pid, max)) {
            end_all(&mut child, &scope, apart.as_ref());
            break Ended::MemoryCap;
        }
        if let Some(told) = place
            .on_used
            .filter(|_| used_told.is_none_or(|t| t.elapsed() >= FIGURES_EVERY))
        {
            let used = if scope.read_at.is_some() {
                Some(Used {
                    cpu_ms: scope.cpu_usec / 1000,
                    memory_bytes: scope.memory,
                    memory_peak_bytes: scope.peak,
                })
            } else if let Some(u) = &tree_usage {
                Some(Used {
                    cpu_ms: u.cpu_usec / 1000,
                    memory_bytes: u.memory_bytes,
                    memory_peak_bytes: u.memory_peak_bytes,
                })
            } else {
                watched.now.map(|memory_bytes| Used {
                    cpu_ms: watched.cpu_usec / 1000,
                    memory_bytes,
                    memory_peak_bytes: watched.peak.unwrap_or(0),
                })
            };
            if let Some(used) = used {
                used_told = Some(Instant::now());
                told(used);
            }
        }
        // The clock before the look: what has not ended when looked at had not ended then.
        let moment = if place.on_alive.is_some()
            && told_alive.is_none_or(|t| t.elapsed() >= super::left::SEEN_EVERY)
        {
            agora_platform::process_clock()
        } else {
            None
        };
        // Wherever its thread reads the tree itself, and beside a scope: that one is gone with the job's last process, so its last figure
        // is from while the job still worked.
        if place.memory_watch.is_some() || apart.is_some() || unit.is_some() {
            watched.own_cpu(pid);
        }
        let looked = agora_platform::try_wait_tree(&mut child, &tree);
        if let (Ok(None), Some(moment), Some(told)) = (&looked, moment, place.on_alive) {
            told_alive = Some(Instant::now());
            if let Some(apart) = &mut apart {
                let mut tree = watched.tree.take();
                // No limit to watch (a benchmark): this look reads the tree, so it tells what the job uses too.
                if place.memory_watch.is_none() {
                    tree = super::left::Tree::read(pid);
                    watched.reads(tree.as_ref());
                }
                apart.look(tree);
            }
            told(moment, apart.as_ref().map_or(&[], |a| a.kept()));
        }
        match looked {
            Ok(Some(status)) => {
                let code = status
                    .code()
                    .or_else(|| agora_platform::exit_signal(&status).map(|s| -s))
                    .unwrap_or(-1);
                break Ended::Exit(code);
            }
            Ok(None) if worked() >= limit => {
                end_all(&mut child, &scope, apart.as_ref());
                break Ended::Timeout {
                    limit_s: limit.as_secs(),
                };
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(_) => {
                end_all(&mut child, &scope, apart.as_ref());
                break Ended::Refused("start");
            }
        }
    };
    // What the readers still hold comes for a moment, never waiting on a pipe something the job started may keep open.
    let until = Instant::now() + Duration::from_millis(500);
    while let Ok(chunk) = rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
        log.push(&chunk);
        kept.push(&chunk);
    }
    log.finish(kept.last());
    // The last figures before the scope goes; then what is left in it after a job that ended by itself (helpers that left its group:
    // a job's tree ends with it), after a moment of its own.
    scope.read_at = None;
    let _ = scope.tick(pid, None);
    if let (Ended::Exit(_), Some(s)) = (&ended, &scope.found) {
        left_ended += agora_platform::end_agent_scope(s, LEFT_GRACE);
    }
    // Its record read and cleared on every end. Whether it ended at its cap: the controller counted a process it ended there (a child,
    // such as a compiler under a build that then exits with an error of its own), or a job that failed near its cap is asked of the
    // system for a moment; any other end only clears the record, with no wait.
    let near_cap = place
        .memory_cap
        .is_some_and(|cap| scope.peak.saturating_mul(10) >= cap.saturating_mul(9));
    // A capped tree: its last figures, and whether the system said it reached its cap. Windows ends nothing there (an allocation
    // over the cap fails), so only a job that then ended with an error ended at its cap; one that handled the failure and ended well
    // did not.
    if tree_cap.is_some() {
        tree_usage = tree.usage().or(tree_usage);
    }
    let tree_over = tree_cap.is_some() && tree.ended_by_memory();
    let ended = match (&unit, ended) {
        (Some(u), Ended::Exit(code)) if code != 0 => {
            let settle = if scope.oom_kills > 0 || near_cap {
                MEMORY_SETTLE
            } else {
                Duration::ZERO
            };
            if agora_platform::job_scope_ended_by_memory(u, settle) || scope.oom_kills > 0 {
                Ended::MemoryCap
            } else {
                Ended::Exit(code)
            }
        }
        (Some(u), other) => {
            agora_platform::job_scope_ended_by_memory(u, Duration::ZERO);
            other
        }
        (None, Ended::Exit(code)) if code != 0 && tree_over => Ended::MemoryCap,
        (None, other) => other,
    };
    let found = scope.found.is_some();
    // One ended at its cap had that much, whatever was read before: it may have grown and ended since the last look.
    let reached = place
        .memory_cap
        .filter(|_| matches!(ended, Ended::MemoryCap));
    Outcome {
        ended,
        duration: worked(),
        memory_peak_bytes: found
            .then_some(scope.peak)
            .or(tree_usage.as_ref().map(|u| u.memory_peak_bytes))
            .or(watched.peak)
            .max(reached),
        cpu_ms: found
            .then_some(scope.cpu_usec.max(watched.cpu_usec) / 1000)
            .or(tree_usage.as_ref().map(|u| u.cpu_usec / 1000))
            .or((place.memory_watch.is_some() || apart.is_some())
                .then_some(watched.cpu_usec / 1000)),
        // A scope this process made was proved before the job ran, also for a job over before the first look.
        memory_cap_bytes: place
            .memory_cap
            .filter(|_| found || place.makes_scope)
            .or(tree_cap),
        left_ended: u32::try_from(left_ended).unwrap_or(u32::MAX),
        io_lowered,
        tail: crate::flow_checks::tail(kept.last(), redact),
    }
}

/// Opens a new log for job `id` of `agent` in the node's data folder `data`: `jobs/<agent>/<id>.log`, the folders the node's own,
/// `0700`, and the file created new, `0600`; never through a link (as an agent's attachments, ADR-0199). The agent's folder is the
/// one a confined agent is later granted to read, never another agent's.
pub fn open_log(
    data: &Path,
    agent: &str,
    id: &super::JobId,
) -> std::io::Result<(PathBuf, std::fs::File)> {
    let folder = agent_folder(data, agent)?;
    let hex: String = id.iter().map(|b| format!("{b:02x}")).collect();
    let name = format!("{hex}.log");
    let file = folder.create_new(std::ffi::OsStr::new(&name), 0o600)?;
    Ok((folder.real_path()?.join(name), file))
}

/// `data`'s `jobs/target/<key>`, a build's or a test's target folder: made by the node and kept to its owner (`0700`, never through a
/// link), and marked as lately used (its time set to now) for the budget's sweep. `key` is the node's own name for it (16 hex
/// characters, never one a request gives); any other is refused.
pub(crate) fn target_folder(data: &Path, key: &str) -> std::io::Result<PathBuf> {
    let hex = key.len() == 16
        && key
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase());
    if !hex {
        return Err(std::io::Error::from(std::io::ErrorKind::InvalidInput));
    }
    let jobs = private_folder(&agora_platform::ConfinedDir::open_root(data)?, "jobs")?;
    let dir = private_folder(&private_folder(&jobs, "target")?, key)?.real_path()?;
    if let Ok(f) = std::fs::File::open(&dir) {
        let _ = f.set_times(std::fs::FileTimes::new().set_modified(std::time::SystemTime::now()));
    }
    Ok(dir)
}

/// `data`'s `jobs/<agent>/`, made by the node and kept to its owner (`0700`), never through a link; the folder a confined agent is
/// granted to read. `agent` must be an agent id (`agent-<digits>`); any other name is refused.
pub(crate) fn agent_folder(
    data: &Path,
    agent: &str,
) -> std::io::Result<agora_platform::ConfinedDir> {
    if !agent_name_ok(agent) {
        return Err(std::io::Error::from(std::io::ErrorKind::InvalidInput));
    }
    let jobs = private_folder(&agora_platform::ConfinedDir::open_root(data)?, "jobs")?;
    private_folder(&jobs, agent)
}

/// t-11636 slice 5b: [`agent_folder`] as it is now, made by nothing: `NotFound` when it (or the jobs folder) is not there. For a look at
/// what a launch grants ([`crate::supervisor`]'s `ProfileMode::Look`), which writes nothing.
pub(crate) fn existing_agent_folder(
    data: &Path,
    agent: &str,
) -> std::io::Result<agora_platform::ConfinedDir> {
    if !agent_name_ok(agent) {
        return Err(std::io::Error::from(std::io::ErrorKind::InvalidInput));
    }
    agora_platform::ConfinedDir::open_root(data)?
        .subdir("jobs".as_ref(), false)?
        .subdir(agent.as_ref(), false)
}

/// ADR-0197: `<data>/jobs/env`, where each run's job recipe is kept across a node restart ([`super::env::keep`]), made by the node and
/// kept to its owner as the jobs' own folders are.
pub(crate) fn kept_folder(data: &Path) -> std::io::Result<PathBuf> {
    let jobs = private_folder(&agora_platform::ConfinedDir::open_root(data)?, "jobs")?;
    private_folder(&jobs, "env")?.real_path()
}

/// Whether `agent` is an agent's id as the node makes them (`agent-<digits>`): the only names a jobs folder or a kept recipe takes.
pub(crate) fn agent_name_ok(agent: &str) -> bool {
    agent
        .strip_prefix("agent-")
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// `name` below `parent`, made by the node and kept to its owner (an existing folder is restricted only when others could read it).
fn private_folder(
    parent: &agora_platform::ConfinedDir,
    name: &str,
) -> std::io::Result<agora_platform::ConfinedDir> {
    let before = parent.entry(name.as_ref())?;
    let dir = parent.subdir(name.as_ref(), true)?;
    if before.is_none_or(|e| e.mode & 0o077 != 0) {
        dir.restrict_to_owner()?;
    }
    Ok(dir)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    /// The cap read back is the one asked for, exactly: a page more or less, none at all, or "max" (no cap) is not in force.
    #[test]
    fn a_cap_is_in_force_only_when_it_reads_back_exactly() {
        let dir = std::env::temp_dir().join(format!("agora-capback-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let cap = 3u64 << 30;
        assert!(!cap_in_force(&dir, cap), "no file");
        for (text, ok) in [
            (format!("{cap}\n"), true),
            (format!("{}\n", cap - 4096), false),
            (format!("{}\n", cap + 4096), false),
            ("max\n".to_string(), false),
        ] {
            std::fs::write(dir.join("memory.max"), &text).unwrap();
            assert_eq!(cap_in_force(&dir, cap), ok, "{text:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
    use super::*;

    /// A process read again takes the place of its older reading, so the end reaches the group it leads by now; another process with its
    /// number stands beside it.
    #[test]
    fn a_process_read_again_counts_as_it_is_now() {
        let p = |started: u64, group: u32, name: &str| agora_platform::ProcessIdentity {
            pid: 70,
            group,
            started,
            boot: "b".into(),
            name: name.into(),
        };
        let mut apart = vec![p(5, 60, "sh")];
        keep_once(&mut apart, p(5, 70, "sleep"));
        assert_eq!(apart, [p(5, 70, "sleep")]);
        keep_once(&mut apart, p(6, 70, "sleep"));
        assert_eq!(apart, [p(5, 70, "sleep"), p(6, 70, "sleep")]);
    }

    /// t-14062: a helper in a group of its own that replaces its program between the look and the end is ended all the same.
    #[cfg(unix)]
    #[test]
    fn a_helper_that_changes_its_program_as_its_job_ends_is_ended() {
        use std::os::unix::process::CommandExt as _;
        let mut helper = std::process::Command::new("/bin/sh")
            .args(["-c", "read go; exec sleep 60"])
            .stdin(std::process::Stdio::piped())
            .process_group(0)
            .spawn()
            .unwrap();
        let pid = helper.id();
        let name = || agora_platform::process_identity(pid).map(|p| p.name).ok();
        let before = name();
        let mut go = helper.stdin.take().unwrap();
        let mut changed = false;
        let ended = end_with_apart(
            &[pid],
            1,
            false,
            |_| true,
            || {
                go.write_all(b"\n").unwrap();
                let until = Instant::now() + Duration::from_secs(20);
                while name() == before && Instant::now() < until {
                    std::thread::sleep(Duration::from_millis(10));
                }
                changed = name() != before;
            },
        );
        let _ = helper.kill();
        helper.wait().unwrap();
        assert!(changed, "it became another program");
        assert_eq!(ended, 1);
    }

    fn checkout() -> (tempfile_dir::Dir, PathBuf) {
        let d = tempfile_dir::Dir::new();
        let p = d.path().canonicalize().unwrap();
        (d, p)
    }

    /// A scratch folder removed when dropped (no dependency for it).
    mod tempfile_dir {
        pub struct Dir(std::path::PathBuf);
        impl Dir {
            pub fn new() -> Self {
                static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
                let p = std::env::temp_dir().join(format!(
                    "agora-job-test-{}-{}",
                    std::process::id(),
                    N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
                ));
                let _ = std::fs::remove_dir_all(&p);
                std::fs::create_dir_all(&p).unwrap();
                Self(p)
            }
            pub fn path(&self) -> &std::path::Path {
                &self.0
            }
        }
        impl Drop for Dir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
    }

    // Tests that execute this script require Unix. The checkout refusal test returns before spawn.
    fn job(script: &str) -> Job {
        Job {
            argv: vec!["/bin/sh".into(), "-c".into(), script.into()],
            dir: ".".into(),
            class: Class::Test,
            timeout: Duration::from_secs(30),
            env: vec![("PATH".into(), "/usr/bin:/bin".into())],
        }
    }

    fn place<'a>(checkout: &'a Path, tag: &str) -> Place<'a> {
        Place {
            checkout,
            sandbox: None,
            target_dir: Some(checkout.join("target-of-worktree")),
            memory_cap: None,
            memory_watch: None,
            makes_scope: false,
            scope_name: format!("agora-job-test-{tag}-{}", std::process::id()),
            on_first: None,
            on_alive: None,
            on_used: None,
        }
    }

    /// t-14364: a job that is this test program running only [`nap_helper`]: it writes its process id and start time to `mark` (when
    /// given), naps for `ms` and ends with 0. A job that runs the same on Windows.
    fn nap_job(ms: u64, mark: Option<&Path>) -> Job {
        let mut env: Vec<(String, String)> = ["PATH", "SystemRoot", "TEMP", "TMP"]
            .iter()
            .filter_map(|k| std::env::var(k).ok().map(|v| ((*k).to_owned(), v)))
            .collect();
        env.push(("JOB_NAP_MS".into(), ms.to_string()));
        if let Some(mark) = mark {
            env.push(("JOB_NAP_MARK".into(), mark.to_string_lossy().into_owned()));
        }
        Job {
            argv: vec![
                std::env::current_exe()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned(),
                "--ignored".into(),
                "--exact".into(),
                "jobs::run::tests::nap_helper".into(),
            ],
            dir: ".".into(),
            class: Class::Test,
            timeout: Duration::from_secs(30),
            env,
        }
    }

    #[test]
    #[ignore = "started by the jobs' time-awake tests"]
    fn nap_helper() {
        let Ok(ms) = std::env::var("JOB_NAP_MS") else {
            return;
        };
        if let Ok(mark) = std::env::var("JOB_NAP_MARK") {
            let me = std::process::id();
            let start = agora_platform::process_start_time(me).unwrap();
            std::fs::write(mark, format!("{me} {start}")).unwrap();
        }
        std::thread::sleep(Duration::from_millis(ms.parse().unwrap()));
    }

    /// t-14364: time asleep is not time worked. The machine "sleeps" while the job runs: seconds pass by `Instant` (as on Windows,
    /// where it counts a sleep) but almost none awake, so the job ends by itself and is not ended as having run out of time. Red with
    /// a limit measured by `Instant`.
    #[test]
    fn time_asleep_does_not_count_toward_a_jobs_limit() {
        let (_d, root) = checkout();
        let mut j = nap_job(1500, None);
        j.timeout = Duration::from_secs(1);
        let looks = std::sync::atomic::AtomicU64::new(0);
        let awake = || Duration::from_millis(looks.fetch_add(1, Ordering::SeqCst));
        let (_p, file) = log_n(&root, 0xa1);
        let out = run_timed(
            &j,
            &place(&root, "asleep"),
            file,
            &no_secrets,
            &AtomicBool::new(false),
            &awake,
        );
        assert_eq!(out.ended, Ended::Exit(0), "{:?}", out.tail);
        assert!(
            out.duration < j.timeout,
            "the duration is time worked: {:?}",
            out.duration
        );
    }

    /// t-14364: a job that truly runs past its limit awake is still ended there, and its process with it.
    #[test]
    fn a_job_awake_past_its_limit_is_still_ended_there() {
        let (_d, root) = checkout();
        let mark = root.join("late");
        let mut j = nap_job(20_000, Some(&mark));
        j.timeout = Duration::from_secs(5);
        let looks = std::sync::atomic::AtomicU64::new(0);
        // Once the job has started (its mark is there), two seconds awake at each look: past the limit within a few looks.
        let awake = || {
            if mark.exists() {
                Duration::from_secs(2 * looks.fetch_add(1, Ordering::SeqCst))
            } else {
                Duration::ZERO
            }
        };
        let (_p, file) = log_n(&root, 0xa2);
        let at = Instant::now();
        let out = run_timed(
            &j,
            &place(&root, "awake"),
            file,
            &no_secrets,
            &AtomicBool::new(false),
            &awake,
        );
        assert_eq!(out.ended, Ended::Timeout { limit_s: 5 });
        assert!(
            at.elapsed() < Duration::from_secs(15),
            "ended at its limit, not at its end: {:?}",
            at.elapsed()
        );
        let identity = std::fs::read_to_string(&mark).expect("the job started");
        let (pid, start) = identity.split_once(' ').unwrap();
        let (pid, start) = (pid.parse::<u32>().unwrap(), start.parse::<u64>().unwrap());
        let end = Instant::now() + Duration::from_secs(10);
        while agora_platform::process_start_time(pid) == Some(start) {
            assert!(Instant::now() < end, "the job's process {pid} still runs");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn no_secrets(s: &str) -> String {
        s.to_owned()
    }

    #[cfg(unix)]
    fn log_in(dir: &Path) -> (PathBuf, std::fs::File) {
        log_n(dir, 0xab)
    }

    fn log_n(dir: &Path, n: u8) -> (PathBuf, std::fs::File) {
        let data = dir.join("data");
        let _ = std::fs::create_dir(&data);
        open_log(&data, "agent-1", &[n; 16]).unwrap()
    }

    /// A job runs its words in its folder with the variables it is given and the worktree's target folder, at the lowest priority; its
    /// output is its log and its tail.
    #[cfg(unix)]
    #[test]
    fn a_job_runs_its_words_with_its_target_folder_at_the_lowest_priority() {
        let (_d, root) = checkout();
        std::fs::create_dir(root.join("sub")).unwrap();
        let mut j = job(
            r#"pwd; echo "target=$CARGO_TARGET_DIR mark=$MARK"; read -r s < /proc/$$/stat 2>/dev/null && set -- $s && echo "nice=${19}"; exit 3"#,
        );
        j.dir = "sub".into();
        j.env.push(("MARK".into(), "x y".into()));
        let (path, file) = log_in(&root);
        let out = run(
            &j,
            &place(&root, "words"),
            file,
            &no_secrets,
            &AtomicBool::new(false),
        );
        assert_eq!(out.ended, Ended::Exit(3));
        let log = std::fs::read_to_string(&path).unwrap();
        assert!(
            log.contains(&format!("{}\n", root.join("sub").display())),
            "{log}"
        );
        assert!(
            log.contains(&format!(
                "target={} mark=x y",
                root.join("target-of-worktree").display()
            )),
            "{log}"
        );
        if cfg!(target_os = "linux") {
            assert!(log.contains("nice=19"), "{log}");
        }
        assert_eq!(out.tail, log);
        // A target folder the job names wins.
        j.env.push(("CARGO_TARGET_DIR".into(), "/elsewhere".into()));
        let (path, file) = log_n(&root, 0xac);
        run(
            &j,
            &place(&root, "words2"),
            file,
            &no_secrets,
            &AtomicBool::new(false),
        );
        assert!(std::fs::read_to_string(path)
            .unwrap()
            .contains("target=/elsewhere "));
    }

    /// A folder outside the checkout, or through a link out of it, is refused before anything runs.
    #[test]
    fn a_folder_out_of_the_checkout_is_refused() {
        let (_d, root) = checkout();
        #[cfg(unix)]
        let (_o, outside) = checkout();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, root.join("out")).unwrap();
        for dir in ["..", "/tmp", "out", "missing"] {
            let mut j = job("echo ran");
            j.dir = dir.into();
            let (path, file) = log_n(&root, dir.len() as u8);
            let out = run(
                &j,
                &place(&root, "out"),
                file,
                &no_secrets,
                &AtomicBool::new(false),
            );
            assert_eq!(out.ended, Ended::Refused("checkout"), "{dir}");
            assert_eq!(std::fs::read_to_string(path).unwrap(), "");
        }
    }

    /// Whether this machine gives jobs scopes, once its check has answered (it runs off the first caller's thread).
    #[cfg(unix)]
    fn scopes_here() -> bool {
        if !agora_platform::JOB_SCOPES_SUPPORTED {
            return false;
        }
        agora_platform::prepare_own_scopes();
        let until = std::time::Instant::now() + Duration::from_secs(10);
        loop {
            if agora_platform::in_job_scope(vec!["/bin/sh".into()], "agora-job-probe", None)
                .1
                .is_some()
            {
                return true;
            }
            if std::time::Instant::now() > until {
                return false;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// The processes whose command line holds `mark`.
    #[cfg(unix)]
    fn left_with(mark: &str) -> String {
        let out = std::process::Command::new("pgrep")
            .args(["-f", mark])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    /// Past its time limit a job is ended with what it started, helpers that left its group included where it has a scope; a cancel
    /// does the same.
    #[cfg(unix)]
    #[test]
    fn a_job_past_its_limit_or_cancelled_leaves_nothing() {
        let scoped = scopes_here();
        let (_d, root) = checkout();
        // Two helpers in sessions of their own, then a long wait; each part marks its own.
        let script = |mark: &str| {
            format!("setsid -f sh -c 'sleep 60; : {mark}'; setsid -f sh -c 'sleep 60; : {mark}'; sleep 60")
        };
        let limit_mark = format!("agora-job-helper-limit-{}", std::process::id());
        let mut j = job(&script(&limit_mark));
        j.timeout = Duration::from_secs(1);
        let (_p, file) = log_in(&root);
        let out = run(
            &j,
            &place(&root, "limit"),
            file,
            &no_secrets,
            &AtomicBool::new(false),
        );
        assert_eq!(out.ended, Ended::Timeout { limit_s: 1 });
        let cancel_mark = format!("agora-job-helper-cancel-{}", std::process::id());
        let stop = AtomicBool::new(false);
        let (_p, file) = log_n(&root, 0xad);
        let j = job(&script(&cancel_mark));
        let cancelled = std::thread::scope(|s| {
            let h = s.spawn(|| run(&j, &place(&root, "cancel"), file, &no_secrets, &stop));
            std::thread::sleep(Duration::from_millis(700));
            stop.store(true, Ordering::SeqCst);
            h.join().unwrap()
        });
        assert_eq!(cancelled.ended, Ended::Cancelled);
        if scoped {
            // In a scope: the helpers ended with it, by either end.
            assert!(out.memory_peak_bytes.is_some() && cancelled.memory_peak_bytes.is_some());
            assert_eq!(left_with(&limit_mark), "", "after the time limit");
            assert_eq!(left_with(&cancel_mark), "", "after the cancel");
        }
    }

    /// A job that writes as fast as it can is still ended at its time limit and by a cancel, at once. End to end only: on a fast machine
    /// it passes with an unbounded drain too (the loop keeps up), so the bound on what waits of its output is pinned by
    /// `one_turn_takes_a_bounded_share_and_the_queue_never_grows` below, never by this process's memory, which every test running beside
    /// it moves (t-11892's full lib run saw it pass 64 MiB).
    #[cfg(unix)]
    #[test]
    fn a_flooding_job_is_still_ended_on_time() {
        let (_d, root) = checkout();
        let mut j = job("yes 0123456789012345678901234567890123456789");
        j.timeout = Duration::from_secs(1);
        let (_p, file) = log_in(&root);
        let out = run(
            &j,
            &place(&root, "flood"),
            file,
            &no_secrets,
            &AtomicBool::new(false),
        );
        assert_eq!(out.ended, Ended::Timeout { limit_s: 1 });
        assert!(out.duration < Duration::from_secs(4), "{:?}", out.duration);
        let stop = AtomicBool::new(false);
        let j = job("yes 0123456789012345678901234567890123456789");
        let (_p, file) = log_n(&root, 0xae);
        let at = Instant::now();
        let out = std::thread::scope(|s| {
            let h = s.spawn(|| run(&j, &place(&root, "flood2"), file, &no_secrets, &stop));
            std::thread::sleep(Duration::from_millis(300));
            stop.store(true, Ordering::SeqCst);
            h.join().unwrap()
        });
        assert_eq!(out.ended, Ended::Cancelled);
        assert!(at.elapsed() < Duration::from_secs(4), "{:?}", at.elapsed());
    }

    /// A job one of whose children the cap ended is told as ended at its memory cap, even when the job itself then exits with a code
    /// of its own (a build whose compiler was ended); a job that fails far under its cap is its exit, at once.
    #[cfg(unix)]
    #[test]
    fn a_child_ended_at_the_cap_is_told_and_a_plain_failure_is_not() {
        if !scopes_here() {
            return;
        }
        let (_d, root) = checkout();
        let mut p = place(&root, "child");
        p.memory_cap = Some(32 << 20);
        let (_l, file) = log_in(&root);
        let out = run(
            &job("sleep 0.5; sh -c 'x=$(head -c 200000000 /dev/zero | tr \"\\0\" a)'; exit 1"),
            &p,
            file,
            &no_secrets,
            &AtomicBool::new(false),
        );
        assert_eq!(out.ended, Ended::MemoryCap);
        // No wait for the system's record, and none for a scope left empty. Compared on this machine, in this run, with the same job
        // without a cap, and that one with the bare script: a wait put in is there in every turn, a busy machine's is not.
        const SCRIPT: &str = "sleep 0.3; exit 1";
        let fail = |cap: Option<u64>, turn: u8| {
            let mut p = place(&root, &format!("plain-{}-{turn}", cap.is_some()));
            p.memory_cap = cap;
            let (_l, file) = log_n(&root, 0xb0 + 2 * turn + u8::from(cap.is_some()));
            let out = run(&job(SCRIPT), &p, file, &no_secrets, &AtomicBool::new(false));
            assert_eq!(out.ended, Ended::Exit(1));
            out.duration
        };
        let (mut bare, mut plain, mut capped) = (Duration::MAX, Duration::MAX, Duration::MAX);
        let no_wait = (0..16).any(|turn| {
            let at = Instant::now();
            let ended = std::process::Command::new("/bin/sh")
                .args(["-c", SCRIPT])
                .status();
            assert_eq!(ended.unwrap().code(), Some(1));
            bare = bare.min(at.elapsed());
            plain = plain.min(fail(None, turn));
            capped = capped.min(fail(Some(64 << 20), turn));
            plain < bare + LEFT_GRACE && capped < plain + LEFT_GRACE
        });
        assert!(
            no_wait,
            "fastest: bare {bare:?}, without a cap {plain:?}, with one {capped:?}"
        );
    }

    /// A job that ended by itself leaves nothing in its scope: a helper that left its process group is ended with it, and counted.
    #[cfg(unix)]
    #[test]
    fn a_job_that_ends_by_itself_leaves_no_helper() {
        if !scopes_here() {
            return;
        }
        let (_d, root) = checkout();
        let mark = format!("agora-job-helper-done-{}", std::process::id());
        let (_l, file) = log_in(&root);
        let out = run(
            &job(&format!(
                "setsid -f sh -c 'sleep 60; : {mark}'; sleep 0.5; exit 0"
            )),
            &place(&root, "done"),
            file,
            &no_secrets,
            &AtomicBool::new(false),
        );
        assert_eq!(out.ended, Ended::Exit(0));
        assert!(out.left_ended >= 1, "{out:?}");
        assert_eq!(left_with(&mark), "");
    }

    /// One turn of the job's loop takes exactly its share of the output that waits, and leaves the rest; a full queue refuses more
    /// rather than grow (the job then waits on its own pipe).
    #[test]
    fn one_turn_takes_a_bounded_share_and_the_queue_never_grows() {
        let (tx, rx) = mpsc::channel::<Vec<u8>>();
        for _ in 0..1000 {
            tx.send(vec![b'x'; 10]).unwrap();
        }
        let mut log = Log {
            file: tempfile_file("drain"),
            written: 0,
            cut: false,
        };
        let mut kept = Kept {
            buf: Vec::new(),
            cap: KEPT_OUTPUT,
        };
        assert_eq!(drain(&rx, &mut log, &mut kept, CHUNKS_PER_TURN), 64);
        assert_eq!(rx.try_iter().count(), 1000 - 64);
        assert_eq!(kept.last().len(), 640);
        let _ = std::fs::remove_file(log_path("drain"));
        let (tx, _rx) = mpsc::sync_channel::<Vec<u8>>(CHUNKS_WAITING);
        for _ in 0..CHUNKS_WAITING {
            tx.try_send(Vec::new()).unwrap();
        }
        assert!(matches!(
            tx.try_send(Vec::new()),
            Err(mpsc::TrySendError::Full(_))
        ));
    }

    /// A secret is replaced before the tail is cut, also one that straddles the cut; the tail is at most 4 KiB.
    #[cfg(unix)]
    #[test]
    fn a_secret_across_the_tails_edge_is_never_half_shown() {
        let (_d, root) = checkout();
        // 5000 bytes, then the secret, then 4090 bytes: the 4 KiB tail starts inside the secret.
        let script = "head -c 5000 /dev/zero | tr '\\0' a; printf 'TOPSECRETVALUE'; head -c 4090 /dev/zero | tr '\\0' b";
        let (_p, file) = log_in(&root);
        let redact = |s: &str| s.replace("TOPSECRETVALUE", "[redacted]");
        let out = run(
            &job(script),
            &place(&root, "secret"),
            file,
            &redact,
            &AtomicBool::new(false),
        );
        assert_eq!(out.ended, Ended::Exit(0));
        assert_eq!(out.tail.len(), 4096);
        assert!(
            !out.tail.contains("SECRET") && !out.tail.contains("VALUE"),
            "{}",
            &out.tail[..40]
        );
    }

    /// Output past the log's head is cut in the middle: the first part, one line saying so, then the kept end.
    #[test]
    fn a_long_output_keeps_its_head_and_its_end() {
        let mut log = Log {
            file: tempfile_file("long"),
            written: 0,
            cut: false,
        };
        let head = vec![b'h'; usize::try_from(LOG_HEAD).unwrap() - 2];
        log.push(&head);
        log.push(b"xyz");
        log.push(b"more");
        assert!(log.cut);
        log.finish(b"END");
        let text = std::fs::read(log_path("long")).unwrap();
        assert_eq!(
            text.len(),
            head.len() + 2 + b"\n[agora: output cut here; its last 64 KiB follow]\n".len() + 3
        );
        assert!(text.ends_with(b"follow]\nEND"));
        assert_eq!(&text[head.len()..head.len() + 2], b"xy");
        let _ = std::fs::remove_file(log_path("long"));
    }

    fn log_path(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!("agora-job-log-test-{tag}-{}", std::process::id()))
    }

    fn tempfile_file(tag: &str) -> std::fs::File {
        let _ = std::fs::remove_file(log_path(tag));
        std::fs::File::create(log_path(tag)).unwrap()
    }

    /// What a job may be given: the agent's own authority, never what the node owns or what changes how programs load; a confined
    /// agent's job never gets `PATH` or what its confinement takes away.
    #[test]
    fn a_job_gets_no_variable_the_node_owns_or_that_changes_loading() {
        let scrub = vec!["SSH_AUTH_SOCK".to_string(), "DBUS_*".to_string()];
        for name in [
            "CARGO_TARGET_DIR",
            "RUSTFLAGS",
            "PATH",
            "SSH_AUTH_SOCK",
            "DBUS_SESSION_BUS_ADDRESS",
        ] {
            assert!(!env_refused(name, false, &scrub), "{name}");
        }
        for name in [
            "AGORA_AGENT_ID",
            "LD_PRELOAD",
            "LD_LIBRARY_PATH",
            "DYLD_INSERT_LIBRARIES",
            "BASH_ENV",
            "ENV",
            "",
            "A=B",
            "A\0",
        ] {
            assert!(env_refused(name, false, &scrub), "{name:?}");
        }
        for name in ["PATH", "SSH_AUTH_SOCK", "DBUS_SESSION_BUS_ADDRESS"] {
            assert!(env_refused(name, true, &scrub), "{name}");
        }
        assert!(!env_refused("RUSTFLAGS", true, &scrub));
    }

    /// A log is a new file in the agent's own folder of the node's data: never another name, never written through a link, never one
    /// that is there already.
    #[test]
    fn a_log_is_a_new_file_in_the_agents_own_folder() {
        let (_d, root) = checkout();
        let data = root.join("data");
        std::fs::create_dir(&data).unwrap();
        let (path, _f) = open_log(&data, "agent-1", &[1; 16]).unwrap();
        assert_eq!(
            path,
            data.join("jobs")
                .join("agent-1")
                .join("01".repeat(16) + ".log")
        );
        assert!(
            open_log(&data, "agent-1", &[1; 16]).is_err(),
            "never one there already"
        );
        for bad in [
            "",
            ".",
            "..",
            "agent-",
            "agent-x",
            "agent-1/../2",
            "../agent-1",
        ] {
            assert!(open_log(&data, bad, &[2; 16]).is_err(), "{bad}");
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&path), 0o600);
            assert_eq!(mode(&data.join("jobs").join("agent-1")), 0o700);
            assert_eq!(mode(&data.join("jobs")), 0o700);
            std::fs::create_dir(root.join("elsewhere")).unwrap();
            std::os::unix::fs::symlink(root.join("elsewhere"), data.join("jobs").join("agent-2"))
                .unwrap();
            assert!(
                open_log(&data, "agent-2", &[3; 16]).is_err(),
                "never through a link"
            );
            assert_eq!(
                std::fs::read_dir(root.join("elsewhere")).unwrap().count(),
                0
            );
        }
    }

    /// Where the system offers scopes: a job gets its cap, read back, and one that goes over it is told as ended at its memory cap,
    /// with its figures.
    #[cfg(unix)]
    #[test]
    fn a_job_over_its_cap_ends_at_its_memory_cap() {
        if !scopes_here() {
            return;
        }
        // Also one that is over before its figures were read once, as any may be on a busy machine.
        for (name, first) in [("cap", "sleep 0.5; "), ("cap-at-once", "")] {
            let (_d, root) = checkout();
            let mut p = place(&root, name);
            p.memory_cap = Some(32 << 20);
            let (_l, file) = log_in(&root);
            let out = run(
                &job(&format!(
                    "{first}x=$(head -c 200000000 /dev/zero | tr '\\0' a); echo ${{#x}}"
                )),
                &p,
                file,
                &no_secrets,
                &AtomicBool::new(false),
            );
            assert_eq!(out.ended, Ended::MemoryCap);
            assert_eq!(out.memory_cap_bytes, Some(32 << 20));
            assert!(
                out.memory_peak_bytes >= Some(32 << 20),
                "{:?}",
                out.memory_peak_bytes
            );
        }
    }

    /// t-12005: a running job's use is told while it runs, where its thread can read it: from its scope, or (macOS) from the tree it
    /// watches.
    #[cfg(unix)]
    #[test]
    fn a_running_jobs_use_is_told_where_it_can_be_read() {
        let scoped = scopes_here();
        if !scoped && !agora_platform::TREE_MEMORY_WATCHED {
            return;
        }
        let (_d, root) = checkout();
        let told = std::cell::RefCell::new(Vec::new());
        let stop = AtomicBool::new(false);
        let tell = |u: Used| {
            told.borrow_mut().push(u);
            if u.memory_bytes > 0 && u.cpu_ms > 0 {
                stop.store(true, Ordering::SeqCst);
            }
        };
        let mut p = place(&root, "used");
        if scoped {
            p.memory_cap = Some(1 << 30);
        } else {
            p.memory_watch = Some(1 << 30);
        }
        p.on_used = Some(&tell);
        let (_l, file) = log_in(&root);
        // Works until its use was told; its own time limit ends the test otherwise.
        let out = run(&job("while :; do :; done"), &p, file, &no_secrets, &stop);
        assert_eq!(out.ended, Ended::Cancelled, "{:?}", told.borrow());
        let last = *told.borrow().last().unwrap();
        assert!(last.memory_peak_bytes >= last.memory_bytes, "{last:?}");
        assert!(out.cpu_ms >= Some(last.cpu_ms), "{out:?} {last:?}");
    }

    /// A job read in the moment it ended (its process is there until it is waited for, and holds no memory any more) has no memory
    /// figure, as one that ended before the first look has none: never 0.
    #[cfg(unix)]
    #[test]
    fn a_job_that_ended_while_it_was_read_has_no_memory_figure() {
        let mut child = std::process::Command::new("true").spawn().unwrap();
        let mut watched = Watched {
            now: None,
            peak: None,
            cpu_usec: 0,
            read_at: None,
            tree: None,
        };
        let began = Instant::now();
        let ended = loop {
            let tree = super::super::left::Tree::read(child.id());
            let used = tree
                .as_ref()
                .and_then(|t| agora_platform::used_by(&t.processes).ok());
            if used.is_none_or(|u| u.memory_bytes == 0) || began.elapsed() > Duration::from_secs(10)
            {
                break tree;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        watched.reads(ended.as_ref());
        child.wait().unwrap();
        assert_eq!((watched.now, watched.peak), (None, None));
    }

    /// t-15649: a job with neither a scope nor a limit (a benchmark on macOS) tells what it uses too, from the look that keeps its
    /// processes, and at its end.
    #[cfg(unix)]
    #[test]
    fn a_job_with_no_limit_says_what_it_uses() {
        if agora_platform::TREE_CAPS_MEMORY {
            return;
        }
        let (_d, root) = checkout();
        let told = std::cell::RefCell::new(Vec::new());
        let stop = AtomicBool::new(false);
        let tell = |u: Used| {
            told.borrow_mut().push(u);
            if u.memory_bytes > 0 && u.cpu_ms > 0 {
                stop.store(true, Ordering::SeqCst);
            }
        };
        let alive = |_: u64, _: &[super::super::left::LastSeen]| {};
        let mut p = place(&root, "no-limit");
        p.on_used = Some(&tell);
        p.on_alive = Some(&alive);
        let (_l, file) = log_in(&root);
        let out = run(&job("while :; do :; done"), &p, file, &no_secrets, &stop);
        assert_eq!(out.ended, Ended::Cancelled, "{:?}", told.borrow());
        let last = *told.borrow().last().unwrap();
        assert!(last.memory_peak_bytes >= last.memory_bytes, "{last:?}");
        assert!(out.cpu_ms >= Some(last.cpu_ms), "{out:?} {last:?}");
        assert!(out.memory_peak_bytes >= Some(last.memory_bytes), "{out:?}");
        assert_eq!(out.memory_cap_bytes, None, "no cap is claimed");
    }

    /// t-12005: a job its runner reads itself, with a limit to watch or none, says at its end the CPU time of all it ran, also of a child that did the work and ended, and of a
    /// job over before its tree was read a second time.
    #[cfg(unix)]
    #[test]
    fn an_ended_watched_job_says_the_cpu_time_of_all_it_ran() {
        for limit in [Some(1 << 30), None] {
            let (_d, root) = checkout();
            let mut p = place(&root, "cpu");
            p.memory_watch = limit;
            let (_l, file) = log_in(&root);
            let work = "/bin/sh -c 'i=0; while [ $i -lt 100000 ]; do i=$((i+1)); done'; true";
            let out = run(&job(work), &p, file, &no_secrets, &AtomicBool::new(false));
            assert_eq!(out.ended, Ended::Exit(0));
            assert!(out.cpu_ms >= Some(50), "limit {limit:?}: {out:?}");
        }
    }

    /// t-12690: where the system holds a job to no memory cap (macOS), one whose tree passes its limit is ended, a child that grows
    /// included, told with the same word as at a cap; and no cap is claimed for it.
    #[cfg(unix)]
    #[test]
    fn a_watched_job_whose_child_passes_its_limit_is_ended_at_its_memory() {
        if !agora_platform::TREE_MEMORY_WATCHED {
            return;
        }
        let (_d, root) = checkout();
        let mut p = place(&root, "watch");
        p.memory_watch = Some(64 << 20);
        // The child holds about 200 MB (this machine has far more) and stays; it writes its pid, which must be gone afterwards.
        let grow = "/bin/sh -c 'echo $$ > grower; x=$(head -c 200000000 /dev/zero | tr \"\\0\" a); sleep 20; echo ${#x}'";
        // The second time in a process group of its own (`set -m`, a shell's job control), which a signal to the job's group does not
        // reach.
        for (n, script) in [
            (0x21, format!("{grow}; echo after")),
            (0x22, format!("set -m; {grow} & wait; echo after")),
        ] {
            let _ = std::fs::remove_file(root.join("grower"));
            let (_l, file) = log_n(&root, n);
            let out = run(
                &job(&script),
                &p,
                file,
                &no_secrets,
                &AtomicBool::new(false),
            );
            assert_eq!(out.ended, Ended::MemoryCap, "{out:?}");
            assert!(out.memory_peak_bytes.unwrap() > 64 << 20, "{out:?}");
            assert_eq!(out.memory_cap_bytes, None, "watched, never capped");
            assert!(!out.tail.contains("after"), "{out:?}");
            gone(&root.join("grower"));
        }
    }

    /// t-12690: a time limit and a cancel end a child in a group of its own too, where nothing but the runner holds a job's tree (macOS).
    #[cfg(unix)]
    #[test]
    fn a_job_ended_early_leaves_no_child_in_a_group_of_its_own() {
        if !agora_platform::TREE_MEMORY_WATCHED {
            return;
        }
        let (_d, root) = checkout();
        for cancelled in [false, true] {
            let _ = std::fs::remove_file(root.join("apart"));
            let (_l, file) = log_n(&root, 0x31 + u8::from(cancelled));
            let mut j = job("set -m; /bin/sh -c 'echo $$ > apart; sleep 20; :' & wait");
            j.timeout = Duration::from_secs(if cancelled { 30 } else { 1 });
            let stop = AtomicBool::new(false);
            let out = std::thread::scope(|s| {
                if cancelled {
                    s.spawn(|| {
                        std::thread::sleep(Duration::from_secs(1));
                        stop.store(true, Ordering::SeqCst);
                    });
                }
                run(&j, &place(&root, "apart"), file, &no_secrets, &stop)
            });
            let expected = if cancelled {
                Ended::Cancelled
            } else {
                Ended::Timeout { limit_s: 1 }
            };
            assert_eq!(out.ended, expected, "{out:?}");
            gone(&root.join("apart"));
            assert!(out.left_ended >= 1, "{out:?}");
        }
    }

    /// t-15627: a child in a session of its own whose parent ended before the job was cancelled is ended with it.
    #[cfg(unix)]
    #[test]
    fn a_job_ended_early_leaves_no_session_whose_parent_is_gone() {
        let (_d, root) = checkout();
        let (_l, file) = log_n(&root, 0x47);
        let mut j = job(
            "own() { if command -v setsid >/dev/null; then exec setsid \"$@\"; \
             else exec perl -MPOSIX -e 'POSIX::setsid(); exec @ARGV' \"$@\"; fi; }; \
             ( own sleep 60 & echo $! > apart; sleep 3 ); sleep 60",
        );
        j.timeout = Duration::from_secs(5);
        let mut p = place(&root, "apart-gone");
        // A runner always asks to be told; the sessions are looked for then.
        p.on_alive = Some(&|_, _| {});
        let out = run(&j, &p, file, &no_secrets, &AtomicBool::new(false));
        assert_eq!(out.ended, Ended::Timeout { limit_s: 5 }, "{out:?}");
        gone(&root.join("apart"));
        assert!(out.left_ended >= 1, "{out:?}");
    }

    /// t-12743: a confined agent's job has no scope on Linux: a time limit and a cancel end its children in groups of their own there too.
    /// `setsid` and bash's `set -m`: this system's `sh` may turn job control off without a terminal.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_confined_job_ended_early_leaves_no_child_in_a_group_of_its_own() {
        if !agora_platform::sandbox_supported() {
            return;
        }
        let (_d, root) = checkout();
        let system = ["/usr", "/bin", "/lib", "/lib64", "/etc", "/proc", "/dev"];
        let sandbox = agora_platform::Sandbox::new(
            system.iter().map(PathBuf::from).collect(),
            vec![root.clone(), "/dev/null".into()],
        );
        for (n, words) in [
            (
                0x41,
                [
                    "/bin/sh",
                    "setsid /bin/sh -c 'echo $$ > apart; sleep 20; :' & wait",
                ],
            ),
            (
                0x43,
                [
                    "bash",
                    "set -m; /bin/sh -c 'echo $$ > apart; sleep 20; :' & wait",
                ],
            ),
        ] {
            for cancelled in [false, true] {
                let _ = std::fs::remove_file(root.join("apart"));
                let (_l, file) = log_n(&root, n + u8::from(cancelled));
                let mut j = job(words[1]);
                j.argv[0] = words[0].into();
                j.timeout = Duration::from_secs(if cancelled { 30 } else { 1 });
                let mut p = place(&root, "confined-apart");
                p.sandbox = Some(&sandbox);
                let stop = AtomicBool::new(false);
                let out = std::thread::scope(|s| {
                    if cancelled {
                        s.spawn(|| {
                            std::thread::sleep(Duration::from_secs(1));
                            stop.store(true, Ordering::SeqCst);
                        });
                    }
                    run(&j, &p, file, &no_secrets, &stop)
                });
                let expected = if cancelled {
                    Ended::Cancelled
                } else {
                    Ended::Timeout { limit_s: 1 }
                };
                assert_eq!(out.ended, expected, "{out:?}");
                gone(&root.join("apart"));
                assert!(out.left_ended >= 1, "{out:?}");
            }
        }
    }

    /// The process whose pid is in `file` has ended (a killed one is there a moment longer until it is collected).
    #[cfg(unix)]
    fn gone(file: &Path) {
        let pid: u32 = std::fs::read_to_string(file)
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        let ended = (0..100).any(|_| {
            let ended = agora_platform::process_stats(pid).is_err();
            if !ended {
                std::thread::sleep(Duration::from_millis(20));
            }
            ended
        });
        assert!(ended, "process {pid} of {file:?} still runs");
    }

    /// t-12690: a watched job under its limit ends as it ended, with the most it held.
    #[cfg(unix)]
    #[test]
    fn a_watched_job_under_its_limit_ends_as_it_ended() {
        if !agora_platform::TREE_MEMORY_WATCHED {
            return;
        }
        let (_d, root) = checkout();
        let mut p = place(&root, "watch-under");
        p.memory_watch = Some(512 << 20);
        let (_l, file) = log_in(&root);
        let out = run(
            &job("sleep 1; exit 3"),
            &p,
            file,
            &no_secrets,
            &AtomicBool::new(false),
        );
        assert_eq!(out.ended, Ended::Exit(3), "{out:?}");
        let peak = out.memory_peak_bytes.unwrap();
        assert!(peak > 0 && peak < 512 << 20, "{out:?}");
        assert_eq!(out.memory_cap_bytes, None);
    }

    /// t-11956: a PowerShell job, with this process's variables (PowerShell needs the system's own).
    #[cfg(windows)]
    fn powershell(script: &str) -> Job {
        Job {
            argv: vec![
                "powershell.exe".into(),
                "-NoProfile".into(),
                "-NonInteractive".into(),
                "-Command".into(),
                script.into(),
            ],
            dir: ".".into(),
            class: Class::Test,
            timeout: Duration::from_secs(60),
            env: std::env::vars().collect(),
        }
    }

    /// t-11956 (Windows): without a scope, the tree's job object carries the cap. A job that fails over it is told as ended at its
    /// memory cap, with the cap and its figures.
    #[cfg(windows)]
    #[test]
    fn a_job_over_its_trees_cap_ends_at_its_memory_cap() {
        let (_d, root) = checkout();
        let mut p = place(&root, "tree-cap");
        p.memory_cap = Some(512 << 20);
        let (_l, file) = log_n(&root, 0x11);
        let out = run(
            &powershell(
                "$ErrorActionPreference = 'Stop'; $b = [byte[]]::new(1GB); $b[0] = 1; exit 0",
            ),
            &p,
            file,
            &no_secrets,
            &AtomicBool::new(false),
        );
        assert_eq!(out.ended, Ended::MemoryCap, "{out:?}");
        assert_eq!(out.memory_cap_bytes, Some(512 << 20));
        assert!(out.memory_peak_bytes.unwrap() > 0 && out.cpu_ms.is_some());
    }

    /// t-11956 (Windows): a job under its tree's cap ends as it ended, and still says its cap; a job that met the cap and handled it
    /// (ending well) is not told as ended at its cap.
    #[cfg(windows)]
    #[test]
    fn a_job_under_its_trees_cap_or_that_handled_it_ends_as_it_ended() {
        let (_d, root) = checkout();
        let mut p = place(&root, "tree-under");
        p.memory_cap = Some(512 << 20);
        for (n, script, code) in [
            (0x12, "$b = [byte[]]::new(16MB); exit 3", 3),
            (0x13, "try { $b = [byte[]]::new(1GB) } catch { }; exit 0", 0),
        ] {
            let (_l, file) = log_n(&root, n);
            let out = run(
                &powershell(script),
                &p,
                file,
                &no_secrets,
                &AtomicBool::new(false),
            );
            assert_eq!(out.ended, Ended::Exit(code), "{script}: {out:?}");
            assert_eq!(out.memory_cap_bytes, Some(512 << 20));
        }
    }

    /// A PowerShell job that starts two helpers of its own (`ping`, no window), writes each one's pid into a file of its own in the
    /// folder `AGORA_JOB_TEST_PIDS` (under another name first, then renamed, so the test never reads a file being written), then waits.
    #[cfg(windows)]
    fn helpers_job(pids: &Path, limit: Duration) -> Job {
        let mut j = powershell(
            "foreach ($i in 1..2) { \
               $s = [System.Diagnostics.ProcessStartInfo]::new('ping.exe', '-n 60 127.0.0.1'); \
               $s.UseShellExecute = $false; $s.CreateNoWindow = $true; \
               $p = [System.Diagnostics.Process]::Start($s); \
               $f = $env:AGORA_JOB_TEST_PIDS + '\\' + $i; \
               Set-Content -LiteralPath ($f + '.part') -Value $p.Id; \
               Move-Item -LiteralPath ($f + '.part') -Destination $f }; \
             Start-Sleep 60",
        );
        j.env
            .push(("AGORA_JOB_TEST_PIDS".into(), pids.display().to_string()));
        j.timeout = limit;
        j
    }

    /// The helpers a test's job wrote down, each with its start time read while it ran: a number alone may be another program's
    /// by the time it is used.
    #[cfg(windows)]
    #[derive(Default)]
    struct Helpers(std::sync::Mutex<Vec<(u32, u64)>>);

    #[cfg(windows)]
    impl Helpers {
        /// Takes in the pids written so far that it does not know yet, with their start times: one finished file per helper
        /// (`1`, `2`); a `.part` file is still being written and is left alone.
        fn note(&self, dir: &Path) {
            let mut known = self.0.lock().unwrap();
            for i in 1..=2 {
                let text = std::fs::read_to_string(dir.join(i.to_string())).unwrap_or_default();
                let Ok(pid) = text.trim().parse::<u32>() else {
                    continue;
                };
                if known.iter().any(|(p, _)| *p == pid) {
                    continue;
                }
                if let Some(start) = agora_platform::process_start_time(pid) {
                    known.push((pid, start));
                }
            }
        }

        fn seen(&self) -> Vec<(u32, u64)> {
            self.0.lock().unwrap().clone()
        }

        /// Those still running as the very process that was seen.
        fn running(&self) -> Vec<u32> {
            self.seen()
                .into_iter()
                .filter(|&(p, s)| agora_platform::process_start_time(p) == Some(s))
                .map(|(p, _)| p)
                .collect()
        }
    }

    /// Ends what the test's helpers still are, whatever the test found, and only a process that is still the one seen.
    #[cfg(windows)]
    impl Drop for Helpers {
        fn drop(&mut self) {
            for (pid, start) in self.seen() {
                let _ = agora_platform::terminate_if_started(pid, start);
            }
        }
    }

    /// Windows: past its time limit, and at a cancel, a job is ended with the helpers it started (its job object ends its tree),
    /// as on Unix with its group and scope.
    #[cfg(windows)]
    #[test]
    fn a_windows_job_past_its_limit_or_cancelled_leaves_no_helper() {
        let (_d, root) = checkout();
        for (n, cancel) in [(0x15u8, false), (0x16, true)] {
            let pids = root.join(format!("helpers-{n}"));
            std::fs::create_dir_all(&pids).unwrap();
            let helpers = Helpers::default();
            let limit = Duration::from_secs(if cancel { 60 } else { 15 });
            let j = helpers_job(&pids, limit);
            let stop = AtomicBool::new(false);
            let (_l, file) = log_n(&root, n);
            let out = std::thread::scope(|s| {
                let h = s.spawn(|| {
                    run(
                        &j,
                        &place(&root, &format!("helpers-{n}")),
                        file,
                        &no_secrets,
                        &stop,
                    )
                });
                // Each helper is taken in, with its start time, while it runs.
                while !h.is_finished() && helpers.seen().len() < 2 {
                    helpers.note(&pids);
                    std::thread::sleep(Duration::from_millis(50));
                }
                if cancel {
                    stop.store(true, Ordering::SeqCst);
                }
                h.join().unwrap()
            });
            assert_eq!(
                helpers.seen().len(),
                2,
                "both helpers seen running: {out:?}"
            );
            let expected = if cancel {
                Ended::Cancelled
            } else {
                Ended::Timeout { limit_s: 15 }
            };
            assert_eq!(out.ended, expected);
            let at = Instant::now();
            while !helpers.running().is_empty() && at.elapsed() < Duration::from_secs(5) {
                std::thread::sleep(Duration::from_millis(100));
            }
            assert_eq!(
                helpers.running(),
                Vec::<u32>::new(),
                "helpers still running (cancel: {cancel})"
            );
        }
    }

    /// t-11956 (Windows): a job with no cap asked for has none.
    #[cfg(windows)]
    #[test]
    fn a_job_with_no_cap_says_so() {
        let (_d, root) = checkout();
        let p = place(&root, "tree-none");
        let (_l, file) = log_n(&root, 0x14);
        let out = run(
            &powershell("exit 0"),
            &p,
            file,
            &no_secrets,
            &AtomicBool::new(false),
        );
        assert_eq!(out.ended, Ended::Exit(0), "{out:?}");
        assert_eq!(out.memory_cap_bytes, None);
    }
}
