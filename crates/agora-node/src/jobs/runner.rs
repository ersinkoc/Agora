//! ADR-0197 section 5 step 3, slice b3a (t-11275): the runner behind [`super::Runner`], in memory. It takes jobs in through the one
//! boundary every caller passes ([`Inner::submit`]: the published limits, the variables a job may be given, a live agent with its
//! run), decides with [`crate::job_queue`] when each starts, runs it on a thread of its own with [`super::run::run`], and tells each
//! change, in the order it happened, to every handler on a dispatching thread of its own, outside every lock.
//!
//! Nothing here touches the agent's source of truth (the supervisor) or the machine's reading directly: both come through [`Sources`],
//! called without the runner's lock, and so do the thread start and the run itself (seams the tests fill in).

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex, Weak};
use std::time::Duration;

use agora_core::AgentId;
use agora_mesh::mcp::jobs as limits;

use super::run::{self, Job, Outcome, Place};
use super::{left, store};
use super::{
    By, CancelRefused, Class, Ended, JobId, JobRequest, JobView, OnChange, SubmitRefused,
    Submitted, Unknown, DEFAULT_TIMEOUT_S, ENDED_KEPT, MAX_NOTE, MAX_WAITING_NODE,
};
use crate::job_queue::{self, Found, Machine, Queue, Slots};

/// An agent as the runner needs it, from the supervisor: `None` when it does not run on this node.
#[derive(Debug, Clone)]
pub struct AgentPlace {
    /// Its checkout (worktree), the root a job's folder is taken in.
    pub checkout: PathBuf,
    /// Its confinement, when it runs confined.
    pub sandbox: Option<agora_platform::Sandbox>,
    /// Its confinement cannot be put on a job here (the level it was launched with is not known, or is not the node's now): its jobs
    /// are refused `confinement`, never run unconfined in its place.
    pub sandbox_refused: bool,
    /// The names its confinement takes away (exact, or a prefix ending in `*`).
    pub scrubbed: Vec<String>,
    /// Its own environment, as its launch made it, without the node's control, account and login variables; `None` for a run whose
    /// launch this node did not see (one taken up after a node restart): its jobs wait for it to be started again.
    pub env: Option<Vec<(String, String)>>,
    /// Its run in the ledger; a job is its agent's only while this is the same.
    pub first_run: Option<[u8; 16]>,
}

/// What the runner is set up with.
#[derive(Debug, Clone)]
pub struct Config {
    /// The node's data folder (`jobs/<agent>/<id>.log` go below it).
    pub data: PathBuf,
    /// The most the build and test target folders (`<data>/jobs/target/<key>`) may take together; the least lately used go first
    /// beyond it, never one a job uses.
    pub target_budget: u64,
    pub slots: Slots,
    /// Each class's memory cap; `None`: no cap.
    pub caps: Caps,
    /// The system can hold no job to `caps` (macOS): the runner watches each job's memory and ends it over its class's (t-12690). A job's
    /// view then says no cap, since none is in force.
    pub watched: bool,
    /// This node's process id, in each job's scope name.
    pub node_pid: u32,
    /// At start, end the job scopes a node that is gone left behind (never in a test that shares the machine with a node).
    pub sweep_orphans: bool,
}

/// The memory cap of each class.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Caps {
    pub build: Option<u64>,
    pub test: Option<u64>,
    pub browser: Option<u64>,
    pub bench: Option<u64>,
}

impl Caps {
    /// The defaults: a share of the machine's memory for each build and test slot (80 % of it over those slots), never under the
    /// class's start reserve; a browser the same rule with its own reserve; a bench none (it runs alone).
    pub fn defaults(total_bytes: u64, slots: Slots) -> Self {
        let share = total_bytes / 10 * 8 / u64::from((slots.build + slots.test).max(1));
        let cap = |class: Class| Some(share.max(class.reserve_bytes()));
        Self {
            build: cap(Class::Build),
            test: cap(Class::Test),
            browser: cap(Class::Browser),
            bench: None,
        }
    }

    fn of(self, class: Class) -> Option<u64> {
        match class {
            Class::Build => self.build,
            Class::Test => self.test,
            Class::Browser => self.browser,
            Class::Bench => self.bench,
        }
    }
}

/// Runs a job (the seam the tests fill in; [`run::run`] otherwise).
pub type RunFn = Arc<
    dyn Fn(&Job, &Place, std::fs::File, &dyn Fn(&str) -> String, &AtomicBool) -> Outcome
        + Send
        + Sync,
>;
/// Starts a thread (the seam that lets a test refuse one).
pub type SpawnFn = Box<dyn Fn(Box<dyn FnOnce() + Send>) -> std::io::Result<()> + Send + Sync>;

/// Looks an agent up (the supervisor).
pub type AgentFn = Box<dyn Fn(&AgentId) -> Option<AgentPlace> + Send + Sync>;

/// What the runner asks of the rest of the node, never under its own lock.
pub struct Sources {
    pub agent: AgentFn,
    /// t-13863: whether the agent's folder is still its own ([`crate::folder_place`]).
    pub its_folder: Box<dyn Fn(&AgentId) -> bool + Send + Sync>,
    pub machine: Box<dyn Fn() -> Machine + Send + Sync>,
    pub redact: Arc<dyn Fn(&str) -> String + Send + Sync>,
    pub now_ms: Box<dyn Fn() -> u64 + Send + Sync>,
    pub spawn: SpawnFn,
    pub run: RunFn,
}

impl Sources {
    /// The real thread start and run.
    pub fn threads() -> (SpawnFn, RunFn) {
        let spawn: SpawnFn = Box::new(|f| {
            std::thread::Builder::new()
                .name("agora-job".into())
                .spawn(f)
                .map(|_| ())
        });
        (spawn, Arc::new(run::run))
    }
}

/// One job the runner knows.
struct Entry {
    view: JobView,
    job: Job,
    place: PlaceParts,
    stop: Arc<AtomicBool>,
    /// Its first process while it runs (t-12903).
    first: Option<left::First>,
    /// What it uses, as its thread last read it, while it runs (t-12005).
    used: Option<run::Used>,
    /// Whether the node makes its scope ([`Place::makes_scope`]), decided with the cap its row shows.
    makes_scope: bool,
}

/// What [`Place`] is made of for this job.
#[derive(Clone)]
struct PlaceParts {
    checkout: PathBuf,
    sandbox: Option<agora_platform::Sandbox>,
    /// The target folder's name under `<data>/jobs/target`, made by the node ([`target_key`]), never taken from a request.
    target_key: String,
}

struct State {
    queue: Queue,
    jobs: BTreeMap<JobId, Entry>,
    ended: VecDeque<JobId>,
    /// Ended jobs whose end is not yet told to the handlers: they stay in the kept file until it is.
    untold: BTreeSet<JobId>,
    /// Counts each change of what the kept file holds, so an older write never lands over a newer one.
    generation: u64,
    /// Running jobs stopped because their agent went: they end as [`Ended::AgentGone`], not as cancelled.
    gone: BTreeSet<JobId>,
    /// t-12903: running jobs ended by the node's own stop, not by a cancel before it: this node records no end for them.
    with_node: BTreeSet<JobId>,
    /// How many running jobs use each target folder: never swept while it is used, marked before its job starts.
    targets: BTreeMap<String, usize>,
}

/// The runner's shared part, behind [`super::Runner`].
pub struct Inner {
    cfg: Config,
    sources: Sources,
    state: Mutex<State>,
    /// Woken on every end, for [`Inner::wait`].
    ended: Condvar,
    /// Each change, in the order it happened, to the dispatching thread.
    tell: Mutex<mpsc::Sender<Tell>>,
    handlers: Arc<Handlers>,
    /// The jobs that waited or ran when the node last ended, ended with it: told once to each handler as it is added.
    recovered: Vec<JobView>,
    /// Whether the first handler has been told the recovered jobs (they then leave the kept file).
    recovered_told: AtomicBool,
    /// The generation the kept file was last written at.
    written: Mutex<u64>,
    /// When the logs are swept, and whether by age (F517953).
    sweep: Mutex<crate::steady_clock::AgedSweep>,
    /// Whether a sweep of the logs and the target folders runs now (one at a time, on a thread of its own, never the tick's).
    sweeping: AtomicBool,
    /// Whether a job started since the target folders were last measured, and what they took then: with neither a start nor a total
    /// over the budget, nothing can be over it, and no folder is walked.
    started_since_sweep: AtomicBool,
    last_targets_total: Mutex<u64>,
    /// t-12903: the node is stopping: no job starts any more, and a running one that ends because of it is not recorded as ended here.
    stopping: AtomicBool,
    /// How many started jobs' threads have not come back yet, for [`Inner::stop_all`].
    threads: Mutex<usize>,
    thread_back: Condvar,
    /// The running jobs' first processes, each with the moment it was last seen alive.
    seen: Mutex<BTreeMap<JobId, left::Seen>>,
}

/// What the dispatching thread does next.
enum Tell {
    /// Tell every handler of this change.
    Change(Box<JobView>),
    /// Tell this one handler, just added, the jobs recovered at start.
    Replay(Arc<OnChange>),
}

/// How long the first change waits for a handler before the node says so (once).
const NO_HANDLER_SAY: Duration = Duration::from_secs(30);
/// How often the logs are swept beyond each job's start.
const SWEEP_EVERY: Duration = Duration::from_secs(3600);

/// The handlers each change is told to; the dispatching thread waits for the first before it tells anything.
#[derive(Default)]
struct Handlers {
    list: Mutex<Vec<Arc<OnChange>>>,
    added: Condvar,
}

impl Inner {
    pub fn start(cfg: Config, sources: Sources) -> Arc<Self> {
        let now = (sources.now_ms)();
        // What the last node did not tell the end of: it ended with that node, never to run again (its command and variables were
        // never kept), and is told once.
        let kept = store::read(&cfg.data);
        // t-12903: ended before it is told as ended, and before this node starts jobs of its own.
        left::end_left(&cfg.data, kept.iter().filter_map(|r| r.first.as_ref()));
        let recovered: Vec<JobView> = kept.iter().filter_map(|r| r.ended(now)).collect();
        let (tx, rx) = mpsc::channel::<Tell>();
        let handlers = Arc::new(Handlers::default());
        let dispatch = Arc::clone(&handlers);
        let inner = Arc::new_cyclic(|weak: &Weak<Self>| {
            let weak = weak.clone();
            // A start that fails leaves the changes untold, never the runner stuck: nothing waits on the channel's other end.
            let _ = std::thread::Builder::new()
                .name("agora-job-tell".into())
                .spawn(move || tell_all(&rx, &dispatch, &weak));
            let mut state = State {
                queue: Queue::new(cfg.slots),
                jobs: BTreeMap::new(),
                ended: VecDeque::new(),
                untold: BTreeSet::new(),
                generation: 0,
                gone: BTreeSet::new(),
                with_node: BTreeSet::new(),
                targets: BTreeMap::new(),
            };
            for v in &recovered {
                state.jobs.insert(
                    v.id,
                    Entry {
                        view: v.clone(),
                        job: Job {
                            argv: Vec::new(),
                            dir: String::new(),
                            class: v.class,
                            timeout: Duration::ZERO,
                            env: Vec::new(),
                        },
                        place: PlaceParts {
                            checkout: PathBuf::new(),
                            sandbox: None,
                            target_key: String::new(),
                        },
                        stop: Arc::new(AtomicBool::new(true)),
                        first: None,
                        used: None,
                        makes_scope: false,
                    },
                );
                keep_ended(&mut state, v.id);
            }
            Self {
                state: Mutex::new(state),
                cfg,
                sources,
                ended: Condvar::new(),
                tell: Mutex::new(tx),
                handlers,
                recovered,
                recovered_told: AtomicBool::new(false),
                written: Mutex::new(0),
                sweep: Mutex::default(),
                sweeping: AtomicBool::new(false),
                started_since_sweep: AtomicBool::new(true),
                last_targets_total: Mutex::new(u64::MAX),
                stopping: AtomicBool::new(false),
                threads: Mutex::new(0),
                thread_back: Condvar::new(),
                seen: Mutex::new(BTreeMap::new()),
            }
        });
        // The kept file now holds only what is recovered, until the first handler is told it.
        inner.persist();
        let (runner, sweep) = (Arc::downgrade(&inner), inner.cfg.sweep_orphans);
        let aged = inner.sweeps().now(crate::daemon::now_ms());
        let _ = std::thread::Builder::new()
            .name("agora-job-sweep".into())
            .spawn(move || {
                if sweep {
                    agora_platform::end_orphan_job_scopes();
                }
                // Through the runner, which leaves the logs of jobs running by then alone; the target folders too, and what a sweep
                // a node's end cut short left aside.
                if let Some(r) = runner.upgrade() {
                    r.sweep_logs(aged);
                    r.sweep_targets();
                }
            });
        inner
    }

    /// Adds a handler every later change is told to.
    pub fn on_change(&self, f: OnChange) {
        let f = Arc::new(f);
        {
            let mut list = self.handlers.list.lock().unwrap_or_else(|e| e.into_inner());
            list.push(Arc::clone(&f));
            self.handlers.added.notify_all();
        }
        if !self.recovered.is_empty() {
            let _ = self
                .tell
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .send(Tell::Replay(f));
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Queues one change to be told; called with the state lock held, so changes are told in the order they happened.
    fn told(&self, view: &JobView) {
        let _ = self
            .tell
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .send(Tell::Change(Box::new(view.clone())));
    }

    /// Writes the kept file: every job not yet ended, every ended one whose end is not yet told, and the recovered ones until the
    /// first handler is told them. Records of the state are taken under its lock; the file is written outside it, never an older
    /// generation over a newer one. A file that cannot be written loses its jobs' telling after a node restart, never a job.
    fn persist(&self) {
        let (generation, records) = {
            let mut st = self.lock();
            st.generation += 1;
            let keep_recovered = !self.recovered_told.load(Ordering::SeqCst);
            let records: Vec<store::Record> = st
                .jobs
                .values()
                .filter(|e| {
                    let recovered = self.recovered.iter().any(|v| v.id == e.view.id);
                    if recovered {
                        keep_recovered
                    } else {
                        e.view.ended.is_none() || st.untold.contains(&e.view.id)
                    }
                })
                .filter_map(|e| {
                    let mut r = store::Record::of(&e.view)?;
                    r.first = e.first.clone().filter(|_| e.view.ended.is_none());
                    Some(r)
                })
                .collect();
            (st.generation, records)
        };
        let mut written = self.written.lock().unwrap_or_else(|e| e.into_inner());
        if generation > *written {
            if store::write(&self.cfg.data, &records).is_err() {
                crate::log_line!("jobs: the kept file could not be written");
            }
            *written = generation;
        }
    }

    /// An ended job's end has been told to every handler: it leaves the kept file.
    fn told_end(&self, id: &JobId) {
        let removed = self.lock().untold.remove(id);
        if removed {
            self.persist();
        }
    }

    /// Every job whose agent no longer runs on the run it was submitted on (stopped, or started again as a new run) ends as gone: its
    /// waiting jobs at once, its running ones through their runs. The agents are looked up without the runner's lock.
    fn retain_agents(self: &Arc<Self>) {
        let live: Vec<(AgentId, Option<[u8; 16]>)> = {
            let st = self.lock();
            let mut seen: Vec<(AgentId, Option<[u8; 16]>)> = Vec::new();
            for e in st.jobs.values().filter(|e| e.view.ended.is_none()) {
                if !seen
                    .iter()
                    .any(|(a, r)| a == &e.view.agent && r == &e.view.first_run)
                {
                    seen.push((e.view.agent.clone(), e.view.first_run));
                }
            }
            seen
        };
        for (agent, run) in live {
            if self.current_run(&agent) != run {
                self.forget_agent(&agent);
            }
        }
    }

    /// Sweeps the build and test target folders down to the budget, the least lately used first, never one a job uses: each is
    /// checked and renamed aside under the runner's lock (a job's start marks its folder under the same lock first), then removed
    /// outside it. Only 16-hex names are looked at; a link is removed as a link.
    fn sweep_targets(&self) {
        self.sweep_targets_within(self.cfg.target_budget);
    }

    fn sweep_targets_within(&self, budget: u64) {
        let root = self.cfg.data.join("jobs").join("target");
        // Nothing can be over the budget when no job started since the last walk and that walk found it under: no walk.
        let last = *self
            .last_targets_total
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if !self.started_since_sweep.swap(false, Ordering::SeqCst) && last <= budget {
            return;
        }
        let Ok(entries) = std::fs::read_dir(&root) else {
            return;
        };
        let mut dirs: Vec<(std::time::SystemTime, u64, String)> = Vec::new();
        for e in entries.filter_map(Result::ok).take(4096) {
            let name = e.file_name().to_string_lossy().into_owned();
            // A folder set aside by a sweep a node's end cut short: only sweeps set folders aside, and one runs at a time.
            if name.starts_with(".gone-") {
                let _ = std::fs::remove_dir_all(e.path());
                continue;
            }
            let hex = name.len() == 16
                && name
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase());
            let Ok(m) = std::fs::symlink_metadata(e.path()) else {
                continue;
            };
            if hex && m.is_dir() {
                dirs.push((
                    m.modified().unwrap_or(std::time::UNIX_EPOCH),
                    tree_size(&e.path()),
                    name,
                ));
            }
        }
        let mut total: u64 = dirs.iter().map(|(_, n, _)| n).sum();
        dirs.sort();
        for (_, size, name) in dirs {
            if total <= budget {
                break;
            }
            let aside = root.join(format!(".gone-{name}"));
            let moved = {
                let st = self.lock();
                !st.targets.contains_key(&name) && std::fs::rename(root.join(&name), &aside).is_ok()
            };
            if moved {
                let _ = std::fs::remove_dir_all(&aside);
                total = total.saturating_sub(size);
            }
        }
        *self
            .last_targets_total
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = total;
    }

    fn sweeps(&self) -> std::sync::MutexGuard<'_, crate::steady_clock::AgedSweep> {
        self.sweep.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Sweeps the logs (24 hours when `aged`, 1 GiB in all), never a running job's.
    fn sweep_logs(&self, aged: bool) {
        let running: Vec<JobId> = {
            let st = self.lock();
            st.jobs
                .values()
                .filter(|e| e.view.started_ms.is_some() && e.view.ended.is_none())
                .map(|e| e.view.id)
                .collect()
        };
        store::sweep_logs(&self.cfg.data, &running, std::time::SystemTime::now(), aged);
    }

    pub fn submit(
        self: &Arc<Self>,
        agent: &AgentId,
        req: JobRequest,
    ) -> Result<Submitted, SubmitRefused> {
        check(&req)?;
        let place = (self.sources.agent)(agent).ok_or(SubmitRefused::AgentNotRunning)?;
        let first_run = place.first_run.ok_or(SubmitRefused::AgentNotRunning)?;
        if place.sandbox_refused {
            return Err(SubmitRefused::Confinement);
        }
        let Some(agent_env) = place.env else {
            return Err(SubmitRefused::AgentRestartNeeded);
        };
        let confined = place.sandbox.is_some();
        if let Some((name, _)) = req
            .env
            .iter()
            .find(|(k, _)| run::env_refused(k, confined, &place.scrubbed))
        {
            return Err(SubmitRefused::EnvRefused(name.clone()));
        }
        let dir = req.cwd.clone().unwrap_or_else(|| ".".into());
        crate::flow_checks::folder(&place.checkout, &dir).map_err(|_| SubmitRefused::Checkout)?;
        if !(self.sources.its_folder)(agent) {
            return Err(SubmitRefused::Checkout);
        }
        let mut env = agent_env;
        for (k, v) in &req.env {
            env.retain(|(n, _)| !super::env::same_name(n, k));
            env.push((k.clone(), v.clone()));
        }
        let mut id = [0u8; 16];
        getrandom::getrandom(&mut id).map_err(|_| SubmitRefused::Invalid("job_id"))?;
        let now = (self.sources.now_ms)();
        let job = Job {
            argv: req.argv,
            dir,
            class: req.class,
            timeout: Duration::from_secs(u64::from(req.timeout_s.unwrap_or(DEFAULT_TIMEOUT_S))),
            env,
        };
        let parts = PlaceParts {
            target_key: target_key(&first_run, &place.checkout, confined),
            checkout: place.checkout,
            sandbox: place.sandbox,
        };
        {
            let mut st = self.lock();
            let waiting = st
                .jobs
                .values()
                .filter(|e| e.view.started_ms.is_none() && e.view.ended.is_none())
                .count();
            if waiting >= MAX_WAITING_NODE {
                return Err(SubmitRefused::Limit(MAX_WAITING_NODE));
            }
            st.queue
                .submit(id, agent.as_str(), req.class, req.exclusive, now)
                .map_err(|r| match r {
                    job_queue::Refused::Limit(n) => SubmitRefused::Limit(n),
                    job_queue::Refused::Disabled(c) => SubmitRefused::Disabled(c),
                    job_queue::Refused::Duplicate => SubmitRefused::Invalid("job_id"),
                })?;
            let view = JobView {
                id,
                agent: agent.clone(),
                first_run: Some(first_run),
                class: req.class,
                exclusive: req.exclusive || req.class == Class::Bench,
                position: 0,
                waits_for: None,
                submitted_ms: now,
                started_ms: None,
                ended_ms: None,
                ended: None,
                memory_peak_bytes: None,
                cpu_ms: None,
                memory_cap_bytes: None,
                io_lowered: None,
                note: req.note,
                tail: None,
                log: None,
            };
            st.jobs.insert(
                id,
                Entry {
                    view,
                    job,
                    place: parts,
                    stop: Arc::new(AtomicBool::new(false)),
                    first: None,
                    used: None,
                    makes_scope: false,
                },
            );
        }
        self.persist();
        self.admit();
        let st = self.lock();
        let view = &st
            .jobs
            .get(&id)
            .ok_or(SubmitRefused::Invalid("job_id"))?
            .view;
        Ok(Submitted {
            job_id: id,
            position: view.position,
            waits_for: view.waits_for,
        })
    }

    /// t-12903: job `id`'s first process was seen alive at `moment` (`None`: the job is over). Called on the job's own thread, never on
    /// the node's tick: it writes a file.
    fn seen(&self, id: &JobId, alive: Option<left::Seen>) {
        let mut seen = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        let Some(alive) = alive else {
            seen.remove(id);
            return;
        };
        seen.insert(*id, alive);
        if let Err(e) = left::write_seen(&self.cfg.data, seen.values()) {
            crate::log_line!(
                "jobs: the time they were last seen could not be written: {:?}",
                e.kind()
            );
        }
    }

    /// The node's supervision tick: an admission pass, and the logs swept once an hour.
    pub fn tick(self: &Arc<Self>) {
        let due = (!self.sweeping.load(Ordering::SeqCst))
            .then(|| self.sweeps().due(crate::daemon::now_ms(), SWEEP_EVERY))
            .flatten();
        // The sweeps walk folders: never on the tick's own thread (it feeds the machine's readings and the admission passes), one at
        // a time, the runner held weakly so a node's end is never kept waiting for it.
        if let Some(aged) = due {
            self.sweeping.store(true, Ordering::SeqCst);
            let runner = Arc::downgrade(self);
            let spawned = std::thread::Builder::new()
                .name("agora-job-sweep".into())
                .spawn(move || {
                    if let Some(r) = runner.upgrade() {
                        // Let go of the flag however the sweep ends, a panic included, or no sweep would ever run again.
                        struct Done<'a>(&'a AtomicBool);
                        impl Drop for Done<'_> {
                            fn drop(&mut self) {
                                self.0.store(false, Ordering::SeqCst);
                            }
                        }
                        let _done = Done(&r.sweeping);
                        r.sweep_logs(aged);
                        r.sweep_targets();
                    }
                });
            if spawned.is_err() {
                self.sweeping.store(false, Ordering::SeqCst);
            }
        }
        self.retain_agents();
        self.admit();
    }

    /// One admission pass: decides under the lock, starts outside it. A start that cannot get its thread ends at once, its slot freed.
    pub fn admit(self: &Arc<Self>) {
        let machine = (self.sources.machine)();
        let now = (self.sources.now_ms)();
        let starts: Vec<(JobId, Entry)> = {
            let mut st = self.lock();
            // Read under the lock `stop_all` takes after setting it: a job is either stopped by it or never started.
            if self.stopping.load(Ordering::SeqCst) {
                return;
            }
            let ids = st.queue.admit(machine, now);
            let mut starts = Vec::new();
            for id in ids {
                let Some(e) = st.jobs.get_mut(&id) else {
                    continue;
                };
                e.view.started_ms = Some(now);
                e.view.position = 0;
                e.view.waits_for = None;
                // Asked once, so the row and the run never differ.
                let makes_scope =
                    e.place.sandbox.is_some() && agora_platform::confined_job_scopes();
                // A cap shown is one in force: a scope's, or the platform's on a job's whole tree (Windows); a confined job where neither
                // can hold it runs with none and says so, running and ended (the outcome says the same).
                e.view.memory_cap_bytes = self
                    .cfg
                    .caps
                    .of(e.view.class)
                    .filter(|_| !self.cfg.watched)
                    .filter(|_| {
                        e.place.sandbox.is_none() || agora_platform::TREE_CAPS_MEMORY || makes_scope
                    });
                let key = e.place.target_key.clone();
                let view = e.view.clone();
                let entry = Entry {
                    view: view.clone(),
                    job: e.job.clone(),
                    place: e.place.clone(),
                    stop: Arc::clone(&e.stop),
                    first: None,
                    used: None,
                    makes_scope,
                };
                // Marked in use before the job starts, under the lock the target sweep takes too.
                *st.targets.entry(key).or_insert(0) += 1;
                starts.push((id, entry));
                *self.threads.lock().unwrap_or_else(|e| e.into_inner()) += 1;
                self.told(&view);
            }
            // Each waiting job's place and reason, told when they change.
            let waiting: Vec<JobId> = st
                .jobs
                .iter()
                .filter(|(_, e)| e.view.started_ms.is_none() && e.view.ended.is_none())
                .map(|(id, _)| *id)
                .collect();
            for id in waiting {
                let position = st
                    .queue
                    .position(&id)
                    .and_then(|p| u32::try_from(p).ok())
                    .unwrap_or(0);
                let waits_for = st.queue.waits_for(&id);
                if let Some(e) = st.jobs.get_mut(&id) {
                    if (e.view.position, e.view.waits_for) != (position, waits_for) {
                        e.view.position = position;
                        e.view.waits_for = waits_for;
                        let view = e.view.clone();
                        self.told(&view);
                    }
                }
            }
            starts
        };
        // A job that runs is kept with its start, so one the node's end catches is told as having run.
        if !starts.is_empty() {
            self.started_since_sweep.store(true, Ordering::SeqCst);
            self.persist();
        }
        for (id, entry) in starts {
            let me = Arc::clone(self);
            let started = (self.sources.spawn)(Box::new(move || {
                let _back = ThreadBack(Arc::clone(&me));
                me.run_one(id, entry);
            }));
            // A start that gets no thread ends here, and its end runs an admission pass of its own: a thread start that keeps failing
            // ends every waiting job in one cascade, at most as deep as the jobs that wait (64).
            if started.is_err() {
                self.thread_back();
                self.end(&id, finished(Ended::Refused("start")));
            }
        }
    }

    /// A job's thread: its log, its run, its end.
    fn run_one(self: Arc<Self>, id: JobId, entry: Entry) {
        // It may have waited for hours: the folder may have been made again as another project since.
        if !(self.sources.its_folder)(&entry.view.agent) {
            self.end(&id, finished(Ended::Refused("checkout")));
            return;
        }
        // A burst of jobs never passes the logs' budget before the hourly sweep.
        let aged = self.sweeps().now(crate::daemon::now_ms());
        self.sweep_logs(aged);
        let opened = run::open_log(&self.cfg.data, entry.view.agent.as_str(), &id);
        let (log, file) = match opened {
            Ok(opened) => opened,
            Err(_) => {
                self.end(&id, finished(Ended::Refused("start")));
                return;
            }
        };
        let hex: String = id.iter().map(|b| format!("{b:02x}")).collect();
        // Its target folder, made by the node (0700, never through a link) and marked as lately used; a confined job may write it and
        // nothing beside it.
        let target_dir = run::target_folder(&self.cfg.data, &entry.place.target_key);
        if let Err(e) = &target_dir {
            // A confined build then has nowhere to write its target: its permission errors have this cause.
            crate::log_line!("job target folder not made: {:?}", e.kind());
        }
        let mut sandbox = entry.place.sandbox.clone();
        if let (Some(sb), Ok(dir)) = (sandbox.as_mut(), target_dir.as_ref()) {
            sb.write.push(dir.clone());
        }
        let kept = std::cell::OnceCell::new();
        let keep = |first: &agora_platform::ProcessIdentity| {
            let first = left::First::of(first);
            if let Some(e) = self.lock().jobs.get_mut(&id) {
                e.first = Some(first.clone());
            }
            self.persist();
            let _ = kept.set(first);
        };
        let alive = |moment: u64, apart: &[left::LastSeen]| {
            if let Some(first) = kept.get() {
                let (first, apart) = (first.clone(), apart.to_vec());
                self.seen(
                    &id,
                    Some(left::Seen {
                        first,
                        moment,
                        apart,
                    }),
                );
            }
        };
        let uses = |used: run::Used| {
            if let Some(e) = self.lock().jobs.get_mut(&id) {
                e.used = Some(used);
            }
        };
        let place = Place {
            on_first: Some(&keep),
            on_alive: Some(&alive),
            on_used: Some(&uses),
            checkout: &entry.place.checkout,
            sandbox: sandbox.as_ref(),
            target_dir: target_dir.ok(),
            memory_cap: entry.view.memory_cap_bytes,
            memory_watch: self
                .cfg
                .watched
                .then(|| self.cfg.caps.of(entry.view.class))
                .flatten(),
            makes_scope: entry.makes_scope,
            scope_name: format!(
                "agora-job-{}-{hex}-{}",
                entry.view.agent.as_str(),
                self.cfg.node_pid
            ),
        };
        let redact = Arc::clone(&self.sources.redact);
        let mut outcome =
            (self.sources.run)(&entry.job, &place, file, &|s: &str| redact(s), &entry.stop);
        self.seen(&id, None);
        // t-12903: ended because the node stops: its record stays in the kept file as it is, and the next node tells its end once
        // ([`Ended::NodeRestart`]). One cancelled before, or that ended by itself in that moment, is recorded as it ended.
        if outcome.ended == Ended::Cancelled && self.lock().with_node.contains(&id) {
            return;
        }
        // A stop set by `forget_agent` is the agent's going, not a cancel.
        if outcome.ended == Ended::Cancelled && self.gone(&id) {
            outcome.ended = Ended::AgentGone;
        }
        self.end_with(&id, outcome, Some(log));
    }

    fn thread_back(&self) {
        let mut n = self.threads.lock().unwrap_or_else(|e| e.into_inner());
        *n = n.saturating_sub(1);
        self.thread_back.notify_all();
    }

    /// t-12903: the node is stopping. No waiting job starts any more, and each running one is ended by its own thread with all it
    /// started, as a cancel does it. Returns at once; [`Inner::wait_stopped`] waits for it.
    pub fn stop_all(&self) {
        self.stopping.store(true, Ordering::SeqCst);
        let mut st = self.lock();
        let mut ended = BTreeSet::new();
        for (id, e) in &st.jobs {
            if e.view.started_ms.is_some()
                && e.view.ended.is_none()
                && !e.stop.swap(true, Ordering::SeqCst)
            {
                ended.insert(*id);
            }
        }
        st.with_node = ended;
    }

    /// Waits until every running job's thread is back, until `until` at most; whether all are.
    pub fn wait_stopped(&self, until: std::time::Instant) -> bool {
        let mut n = self.threads.lock().unwrap_or_else(|e| e.into_inner());
        while *n > 0 {
            let left = until.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                return false;
            }
            n = self
                .thread_back
                .wait_timeout(n, left)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
        true
    }

    fn gone(&self, id: &JobId) -> bool {
        self.lock().gone.contains(id)
    }

    fn end(self: &Arc<Self>, id: &JobId, outcome: Outcome) {
        self.end_with(id, outcome, None);
    }

    /// A job's end: out of the queue, its view finished and kept among the last ended, told, and an admission pass for what waits.
    fn end_with(self: &Arc<Self>, id: &JobId, outcome: Outcome, log: Option<PathBuf>) {
        let now = (self.sources.now_ms)();
        {
            let mut st = self.lock();
            let started = st.queue.finished(id).is_some();
            st.gone.remove(id);
            if started {
                let key = st.jobs.get(id).map(|e| e.place.target_key.clone());
                if let Some(n) = key.as_ref().and_then(|k| st.targets.get_mut(k)) {
                    *n = n.saturating_sub(1);
                }
                if key.as_ref().is_some_and(|k| st.targets.get(k) == Some(&0)) {
                    if let Some(k) = key {
                        st.targets.remove(&k);
                    }
                }
            }
            let Some(e) = st.jobs.get_mut(id) else {
                return;
            };
            e.used = None;
            e.view.ended = Some(outcome.ended);
            e.view.ended_ms = Some(now);
            e.view.memory_peak_bytes = outcome.memory_peak_bytes;
            e.view.cpu_ms = outcome.cpu_ms;
            e.view.memory_cap_bytes = outcome.memory_cap_bytes;
            e.view.io_lowered = outcome.io_lowered;
            e.view.tail = Some(outcome.tail);
            e.view.log = log;
            e.view.position = 0;
            e.view.waits_for = None;
            // An ended job keeps its view only: never its command line or its variables (values a caller passed among them).
            e.job.argv = Vec::new();
            e.job.env = Vec::new();
            let view = e.view.clone();
            self.told(&view);
            st.untold.insert(*id);
            keep_ended(&mut st, *id);
        }
        self.persist();
        self.ended.notify_all();
        self.admit();
    }

    /// What each running job uses, of those its thread could read (t-12005).
    pub fn used(&self) -> Vec<(JobId, AgentId, run::Used)> {
        self.lock()
            .jobs
            .values()
            .filter(|e| e.view.state() == agora_protocol::v1::JobState::Running)
            .filter_map(|e| Some((e.view.id, e.view.agent.clone(), e.used?)))
            .collect()
    }

    pub fn status(&self, agent: &AgentId, job: Option<JobId>) -> Vec<JobView> {
        let run = self.current_run(agent);
        self.lock()
            .jobs
            .values()
            .filter(|e| mine(&e.view, agent, run) && job.is_none_or(|j| e.view.id == j))
            .map(|e| e.view.clone())
            .collect()
    }

    pub fn wait(
        &self,
        agent: &AgentId,
        job: JobId,
        timeout: Duration,
    ) -> Result<Option<JobView>, Unknown> {
        let run = self.current_run(agent);
        let until = std::time::Instant::now() + timeout;
        let mut st = self.lock();
        loop {
            let e = st
                .jobs
                .get(&job)
                .filter(|e| mine(&e.view, agent, run))
                .ok_or(Unknown)?;
            if e.view.ended.is_some() {
                return Ok(Some(e.view.clone()));
            }
            let left = until.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                return Ok(None);
            }
            st = self
                .ended
                .wait_timeout(st, left)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }

    pub fn cancel(self: &Arc<Self>, by: By, job: JobId) -> Result<(), CancelRefused> {
        let run = match &by {
            By::Agent(a) => Some(self.current_run(a)),
            By::Owner => None,
        };
        let waiting_ended = {
            let mut st = self.lock();
            let e = st.jobs.get(&job).ok_or(CancelRefused::Unknown)?;
            if e.view.ended.is_some() {
                return Err(CancelRefused::Unknown);
            }
            if let (By::Agent(a), Some(run)) = (&by, run) {
                if !mine(&e.view, a, run) {
                    return Err(CancelRefused::NotYours);
                }
            }
            match st.queue.cancel(&job) {
                Found::Waiting => true,
                Found::Running(_) => {
                    if let Some(e) = st.jobs.get(&job) {
                        e.stop.store(true, Ordering::SeqCst);
                    }
                    false
                }
                Found::Unknown => return Err(CancelRefused::Unknown),
            }
        };
        if waiting_ended {
            self.end(&job, finished(Ended::Cancelled));
        }
        Ok(())
    }

    /// An agent that stopped: its waiting jobs end as gone at once, its running ones are stopped and end as gone with their threads.
    pub fn forget_agent(self: &Arc<Self>, agent: &AgentId) {
        let waiting = {
            let mut st = self.lock();
            let (waiting, running) = st.queue.forget_agent(agent.as_str());
            for id in running {
                if let Some(e) = st.jobs.get(&id) {
                    e.stop.store(true, Ordering::SeqCst);
                }
                st.gone.insert(id);
            }
            waiting
        };
        for id in waiting {
            self.end(&id, finished(Ended::AgentGone));
        }
    }

    pub fn tail(&self, job: JobId) -> Option<(String, bool)> {
        let st = self.lock();
        let e = st.jobs.get(&job)?;
        let tail = e.view.tail.clone()?;
        let cut = tail.len() >= 4096;
        Some((tail, cut))
    }

    /// Every waiting and running job and the last ended ones, of agents still on their run.
    pub fn snapshot(&self) -> Vec<agora_protocol::v1::JobChanged> {
        let views: Vec<JobView> = self.lock().jobs.values().map(|e| e.view.clone()).collect();
        views
            .iter()
            .filter(|v| {
                let run = self.current_run(&v.agent);
                v.first_run.is_some() && v.first_run == run
            })
            .map(agora_protocol::v1::JobChanged::from)
            .collect()
    }

    fn current_run(&self, agent: &AgentId) -> Option<[u8; 16]> {
        (self.sources.agent)(agent).and_then(|p| p.first_run)
    }
}

/// Counts a job's thread back however it ends (a panic too).
struct ThreadBack(Arc<Inner>);

impl Drop for ThreadBack {
    fn drop(&mut self) {
        self.0.thread_back();
    }
}

/// The dispatching thread: each change to every handler, in order, outside every lock, a handler's panic passed over; the jobs
/// recovered at start to each handler as it is added; and, once an ended job's end has been told, its record out of the kept file.
fn tell_all(rx: &mpsc::Receiver<Tell>, handlers: &Handlers, runner: &Weak<Inner>) {
    let call = |n: usize, f: &OnChange, view: &JobView| {
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(view))).is_err() {
            crate::log_line!("job change handler {n} panicked");
        }
    };
    let mut said = false;
    for tell in rx {
        match tell {
            Tell::Replay(f) => {
                if let Some(r) = runner.upgrade() {
                    for v in &r.recovered {
                        call(0, &f, v);
                    }
                    if !r.recovered_told.swap(true, Ordering::SeqCst) {
                        r.persist();
                    }
                }
            }
            Tell::Change(view) => {
                let list = {
                    let mut list = handlers.list.lock().unwrap_or_else(|e| e.into_inner());
                    while list.is_empty() {
                        let (l, waited) = handlers
                            .added
                            .wait_timeout(list, NO_HANDLER_SAY)
                            .unwrap_or_else(|e| e.into_inner());
                        list = l;
                        if waited.timed_out() && list.is_empty() && !said {
                            crate::log_line!("job changes wait for a handler");
                            said = true;
                        }
                    }
                    list.clone()
                };
                for (n, f) in list.iter().enumerate() {
                    call(n, f, &view);
                }
                if view.ended.is_some() {
                    if let Some(r) = runner.upgrade() {
                        r.told_end(&view.id);
                    }
                }
            }
        }
    }
}

/// A job's view is its agent's while that agent is on the run the job was submitted on; never without a run.
fn mine(view: &JobView, agent: &AgentId, run: Option<[u8; 16]>) -> bool {
    &view.agent == agent && view.first_run.is_some() && view.first_run == run
}

/// An outcome for a job that ended without running.
fn finished(ended: Ended) -> Outcome {
    Outcome {
        ended,
        duration: Duration::ZERO,
        memory_peak_bytes: None,
        cpu_ms: None,
        memory_cap_bytes: None,
        left_ended: 0,
        io_lowered: None,
        tail: String::new(),
    }
}

/// Keeps `id` among the last [`ENDED_KEPT`] ended jobs, forgetting the oldest beyond them.
fn keep_ended(st: &mut State, id: JobId) {
    st.ended.push_back(id);
    while st.ended.len() > ENDED_KEPT {
        if let Some(old) = st.ended.pop_front() {
            st.jobs.remove(&old);
            // Forgotten before its end was told (more ended than kept before the handlers caught up): it leaves the kept file with
            // its view, and is told from the queue of changes all the same.
            st.untold.remove(&old);
        }
    }
}

/// The bytes the files below `dir` take, never following a link.
fn tree_size(dir: &std::path::Path) -> u64 {
    let mut total = 0u64;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in entries.filter_map(Result::ok) {
            let Ok(m) = std::fs::symlink_metadata(e.path()) else {
                continue;
            };
            if m.is_dir() {
                stack.push(e.path());
            } else {
                total = total.saturating_add(m.len());
            }
        }
    }
    total
}

/// A build's or a test's target folder name: one per agent run, worktree and confinement (a confined agent never shares a target an
/// unconfined one runs code from), 16 hex characters.
fn target_key(first_run: &[u8; 16], checkout: &std::path::Path, confined: bool) -> String {
    let real =
        agora_platform::canonicalize_plain(checkout).unwrap_or_else(|_| checkout.to_path_buf());
    let mut d = ring::digest::Context::new(&ring::digest::SHA256);
    d.update(b"agora-job-target-v1\0");
    d.update(first_run);
    d.update(real.as_os_str().as_encoded_bytes());
    d.update(&[u8::from(confined)]);
    d.finish().as_ref()[..8]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// A variable's name as the tool takes it: a letter or `_`, then letters, digits and `_` (never a space, a line end, `;`, `-`).
fn env_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .enumerate()
            .all(|(i, b)| b == b'_' || b.is_ascii_alphabetic() || (i > 0 && b.is_ascii_digit()))
}

/// The published limits (`job_submit`, docs/specs/mesh-tools.md), checked again here, the boundary every caller passes.
fn check(req: &JobRequest) -> Result<(), SubmitRefused> {
    let bad = SubmitRefused::Invalid;
    if req.argv.is_empty()
        || req.argv.len() > limits::MAX_ARGV
        || req
            .argv
            .iter()
            .any(|a| a.len() > limits::MAX_ARG || a.contains('\0'))
        || req.argv[0].is_empty()
    {
        return Err(bad("argv"));
    }
    if req
        .cwd
        .as_ref()
        .is_some_and(|c| c.len() > limits::MAX_CWD || c.contains('\0'))
    {
        return Err(bad("cwd"));
    }
    if req.env.len() > limits::MAX_FIELDS
        || req.env.iter().any(|(k, v)| {
            !env_name(k)
                || k.len() > limits::MAX_KEY
                || v.len() > limits::MAX_VALUE
                || v.contains('\0')
        })
    {
        return Err(bad("env"));
    }
    let bytes: usize = req.argv.iter().map(String::len).sum::<usize>()
        + req
            .env
            .iter()
            .map(|(k, v)| k.len() + v.len())
            .sum::<usize>();
    if bytes > limits::MAX_BYTES {
        return Err(bad("argv"));
    }
    if req
        .timeout_s
        .is_some_and(|t| t == 0 || t > limits::TIMEOUT_MAX_S)
    {
        return Err(bad("timeout_s"));
    }
    if req.note.len() > MAX_NOTE || agora_core::text::visible(&req.note) != req.note {
        return Err(bad("note"));
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU64;

    /// A scratch folder removed when dropped.
    struct Dir(PathBuf);
    impl Dir {
        fn new(tag: &str) -> Self {
            static N: AtomicU64 = AtomicU64::new(0);
            let nonce = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let p = std::env::temp_dir().join(format!(
                "agora-runner-{tag}-{}-{}-{nonce}",
                std::process::id(),
                N.fetch_add(1, Ordering::SeqCst)
            ));
            std::fs::create_dir(&p).unwrap();
            std::fs::create_dir_all(p.join("checkout/sub")).unwrap();
            std::fs::create_dir_all(p.join("data")).unwrap();
            Self(p.canonicalize().unwrap())
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            // The change dispatcher can finish a write just as a test ends.
            // Retry if it added a file while remove_dir_all was walking.
            for _ in 0..20 {
                match std::fs::remove_dir_all(&self.0) {
                    Ok(()) => return,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
                    Err(_) => std::thread::sleep(Duration::from_millis(10)),
                }
            }
        }
    }

    /// The agents the fake supervisor knows: id → its run (no entry: not running).
    type Runs = Arc<Mutex<BTreeMap<String, [u8; 16]>>>;

    /// A fake run steered by the job's first word: `ok` ends at once with 0, `fail` with 3, `block` until its stop flag is set (then
    /// cancelled) or `release` is set (then 0).
    fn fake_run(release: Arc<AtomicBool>) -> RunFn {
        Arc::new(
            move |job: &Job,
                  place: &Place,
                  _log: std::fs::File,
                  _redact: &dyn Fn(&str) -> String,
                  stop: &AtomicBool| {
                if let Some(told) = place.on_used {
                    told(run::Used {
                        cpu_ms: 5,
                        memory_bytes: 6,
                        memory_peak_bytes: 7,
                    });
                }
                let ended = match job.argv[0].as_str() {
                    "ok" => Ended::Exit(0),
                    "fail" => Ended::Exit(3),
                    "env" => Ended::Exit(0),
                    _ => loop {
                        if stop.load(Ordering::SeqCst) {
                            break Ended::Cancelled;
                        }
                        if release.load(Ordering::SeqCst) {
                            break Ended::Exit(0);
                        }
                        std::thread::sleep(Duration::from_millis(5));
                    },
                };
                Outcome {
                    ended,
                    duration: Duration::ZERO,
                    memory_peak_bytes: None,
                    cpu_ms: None,
                    memory_cap_bytes: None,
                    left_ended: 0,
                    io_lowered: None,
                    tail: if job.argv[0] == "env" {
                        job.env.iter().map(|(k, v)| format!("{k}={v}\n")).collect()
                    } else {
                        format!("tail of {}", job.argv[0])
                    },
                }
            },
        )
    }

    struct Rig {
        runner: Arc<Inner>,
        runs: Runs,
        told: Arc<Mutex<Vec<JobView>>>,
        release: Arc<AtomicBool>,
        refuse_spawn: Arc<AtomicBool>,
        /// Agents launched confined from now on.
        confined: Arc<AtomicBool>,
        /// The agents' folder is another project's from now on.
        elsewhere: Arc<AtomicBool>,
        // Drop the runner before removing the folder its workers may still use.
        _dir: Dir,
    }

    impl Drop for Rig {
        fn drop(&mut self) {
            // A job may still be writing its log when the test ends. Let its thread
            // finish before Dir removes the checkout and data folders.
            self.runner.stop_all();
            let until = std::time::Instant::now() + Duration::from_secs(10);
            let _ = self.runner.wait_stopped(until);
            while Arc::strong_count(&self.runner) > 1 && std::time::Instant::now() < until {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }

    fn rig(slots: Slots, real: bool) -> Rig {
        rig_capped(slots, real, Caps::default())
    }

    fn rig_capped(slots: Slots, real: bool, caps: Caps) -> Rig {
        rig_with(slots, real, caps, false)
    }

    fn rig_with(slots: Slots, real: bool, caps: Caps, watched: bool) -> Rig {
        let dir = Dir::new("rig");
        let runs: Runs = Arc::new(Mutex::new(BTreeMap::new()));
        runs.lock().unwrap().insert("agent-1".into(), [1; 16]);
        runs.lock().unwrap().insert("agent-2".into(), [2; 16]);
        // agent-7 runs, but taken up after a node restart: no recipe for its jobs; agent-8's confinement cannot be put on a job.
        runs.lock().unwrap().insert("agent-7".into(), [7; 16]);
        runs.lock().unwrap().insert("agent-8".into(), [8; 16]);
        let release = Arc::new(AtomicBool::new(false));
        let refuse_spawn = Arc::new(AtomicBool::new(false));
        let (threads, real_run) = Sources::threads();
        let refuse = Arc::clone(&refuse_spawn);
        let spawn: SpawnFn = Box::new(move |f| {
            if refuse.load(Ordering::SeqCst) {
                return Err(std::io::Error::other("no thread"));
            }
            threads(f)
        });
        let (known, checkout) = (Arc::clone(&runs), dir.0.join("checkout"));
        let confined = Arc::new(AtomicBool::new(false));
        let confining = Arc::clone(&confined);
        let elsewhere = Arc::new(AtomicBool::new(false));
        let away = Arc::clone(&elsewhere);
        let sources = Sources {
            its_folder: Box::new(move |_| !away.load(Ordering::SeqCst)),
            agent: Box::new(move |a: &AgentId| {
                let run = known.lock().unwrap().get(a.as_str()).copied()?;
                Some(AgentPlace {
                    sandbox_refused: a.as_str() == "agent-8",
                    checkout: checkout.clone(),
                    sandbox: confining
                        .load(Ordering::SeqCst)
                        .then(agora_platform::Sandbox::default),
                    scrubbed: Vec::new(),
                    env: (a.as_str() != "agent-7").then(|| {
                        vec![
                            ("PATH".into(), "/usr/bin:/bin".into()),
                            ("FROM_AGENT".into(), "1".into()),
                        ]
                    }),
                    first_run: Some(run),
                })
            }),
            machine: Box::new(|| Machine::Unmeasured),
            redact: Arc::new(|s: &str| s.replace("SECRET", "[redacted]")),
            now_ms: Box::new(|| 1_000),
            spawn,
            run: if real {
                real_run
            } else {
                fake_run(Arc::clone(&release))
            },
        };
        let runner = Inner::start(
            Config {
                data: dir.0.join("data"),
                target_budget: u64::MAX,
                slots,
                caps,
                watched,
                node_pid: std::process::id(),
                sweep_orphans: false,
            },
            sources,
        );
        let told = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&told);
        runner.on_change(Box::new(move |v| sink.lock().unwrap().push(v.clone())));
        Rig {
            runner,
            runs,
            told,
            release,
            refuse_spawn,
            confined,
            elsewhere,
            _dir: dir,
        }
    }

    fn slots(build: u32, test: u32) -> Slots {
        Slots {
            build,
            test,
            browser: 1,
            bench: 1,
        }
    }

    fn req(word: &str) -> JobRequest {
        JobRequest {
            argv: vec![word.into()],
            cwd: None,
            class: Class::Test,
            exclusive: false,
            timeout_s: None,
            env: Vec::new(),
            note: String::new(),
        }
    }

    fn a(n: u8) -> AgentId {
        AgentId::new(format!("agent-{n}"))
    }

    fn ended(r: &Rig, agent: &AgentId, id: JobId) -> JobView {
        // Well beyond what a loaded machine takes: the wait ends with the job.
        r.runner
            .wait(agent, id, Duration::from_secs(60))
            .unwrap()
            .expect("ended")
    }

    /// What was told of one job, as the schema's states, in order.
    fn states_of(r: &Rig, id: JobId) -> Vec<agora_protocol::v1::JobState> {
        let until = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            let states: Vec<_> = r
                .told
                .lock()
                .unwrap()
                .iter()
                .filter(|v| v.id == id)
                .map(JobView::state)
                .collect();
            let done = states.last().is_some_and(|s| {
                *s != agora_protocol::v1::JobState::Waiting
                    && *s != agora_protocol::v1::JobState::Running
            });
            if done || std::time::Instant::now() > until {
                return states;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Every published limit is checked here too, whoever calls; one field over gives `Invalid` with its name.
    #[test]
    fn submit_checks_the_published_limits() {
        let r = rig(slots(1, 1), false);
        let over = |f: &dyn Fn(&mut JobRequest), field: &'static str| {
            let mut q = req("ok");
            f(&mut q);
            assert_eq!(
                r.runner.submit(&a(1), q),
                Err(SubmitRefused::Invalid(field)),
                "{field}"
            );
        };
        over(&|q| q.argv.clear(), "argv");
        over(&|q| q.argv = vec!["x".into(); limits::MAX_ARGV + 1], "argv");
        over(&|q| q.argv = vec!["x".repeat(limits::MAX_ARG + 1)], "argv");
        over(&|q| q.argv = vec!["a\0b".into()], "argv");
        over(&|q| q.cwd = Some("x".repeat(limits::MAX_CWD + 1)), "cwd");
        over(
            &|q| {
                q.env = (0..=limits::MAX_FIELDS)
                    .map(|i| (format!("V{i}"), String::new()))
                    .collect()
            },
            "env",
        );
        over(
            &|q| q.env = vec![("K".repeat(limits::MAX_KEY + 1), String::new())],
            "env",
        );
        over(
            &|q| q.env = vec![("K".into(), "v".repeat(limits::MAX_VALUE + 1))],
            "env",
        );
        over(&|q| q.argv = vec!["x".repeat(limits::MAX_ARG); 5], "argv");
        for name in ["A B", "A\nB", "1A", "A-B", "A;B", ""] {
            over(&|q| q.env = vec![(name.into(), "v".into())], "env");
        }
        over(&|q| q.timeout_s = Some(0), "timeout_s");
        over(
            &|q| q.timeout_s = Some(limits::TIMEOUT_MAX_S + 1),
            "timeout_s",
        );
        over(&|q| q.note = "x".repeat(MAX_NOTE + 1), "note");
        over(&|q| q.note = "a\u{7}b".into(), "note");
        // At the limits it is taken.
        let mut q = req("ok");
        q.argv = vec!["x".repeat(limits::MAX_ARG); 3];
        q.timeout_s = Some(limits::TIMEOUT_MAX_S);
        q.note = "ü".repeat(100);
        assert!(r.runner.submit(&a(1), q).is_ok());
    }

    /// A variable the node owns or that changes loading, an agent not running (or with no run), one whose run this node did not launch,
    /// and a folder out of its checkout are refused before anything waits.
    #[test]
    fn submit_refuses_what_the_agent_may_not_ask() {
        let r = rig(slots(1, 1), false);
        let mut q = req("ok");
        q.env = vec![("LD_PRELOAD".into(), "x".into())];
        assert_eq!(
            r.runner.submit(&a(1), q),
            Err(SubmitRefused::EnvRefused("LD_PRELOAD".into()))
        );
        assert_eq!(
            r.runner.submit(&a(9), req("ok")),
            Err(SubmitRefused::AgentNotRunning)
        );
        // Running, but not launched by this node: it is to be started again, not "not running".
        assert_eq!(
            r.runner.submit(&a(7), req("ok")),
            Err(SubmitRefused::AgentRestartNeeded)
        );
        // Running, but its confinement cannot be put on a job: refused as that, never "not running", never run unconfined.
        assert_eq!(
            r.runner.submit(&a(8), req("ok")),
            Err(SubmitRefused::Confinement)
        );
        for cwd in ["..", "/tmp", "missing"] {
            let mut q = req("ok");
            q.cwd = Some(cwd.into());
            assert_eq!(
                r.runner.submit(&a(1), q),
                Err(SubmitRefused::Checkout),
                "{cwd}"
            );
        }
        let mut q = req("ok");
        q.cwd = Some("sub".into());
        assert!(r.runner.submit(&a(1), q).is_ok());
    }

    /// t-13863: no job runs in a folder that was made again as another project: a new one is refused, one that waited ends.
    #[test]
    fn no_job_runs_in_another_projects_folder() {
        let r = rig(slots(1, 1), false);
        let first = r.runner.submit(&a(1), req("block")).unwrap();
        // Admission sets started_ms before the worker checks the folder. The fake's usage report
        // proves it entered the run after that check; only then may the project change.
        let until = std::time::Instant::now() + Duration::from_secs(60);
        while !r.runner.used().iter().any(|(id, _, _)| *id == first.job_id) {
            assert!(std::time::Instant::now() < until, "the first job never ran");
            std::thread::yield_now();
        }
        let second = r.runner.submit(&a(2), req("ok")).unwrap();
        r.elsewhere.store(true, Ordering::SeqCst);
        assert_eq!(
            r.runner.submit(&a(1), req("ok")),
            Err(SubmitRefused::Checkout)
        );
        r.release.store(true, Ordering::SeqCst);
        assert_eq!(ended(&r, &a(1), first.job_id).ended, Some(Ended::Exit(0)));
        assert_eq!(
            ended(&r, &a(2), second.job_id).ended,
            Some(Ended::Refused("checkout"))
        );
    }

    /// A job is told waiting (when it waits), running and done, in that order; one beyond the class's slots waits for the slot and
    /// starts when the first ends.
    #[test]
    fn a_job_beyond_its_slots_waits_and_starts_when_one_ends() {
        let r = rig(slots(1, 1), false);
        let first = r.runner.submit(&a(1), req("block")).unwrap();
        assert_eq!((first.position, first.waits_for), (0, None));
        let second = r.runner.submit(&a(2), req("ok")).unwrap();
        assert_eq!(
            (second.position, second.waits_for),
            (1, Some(job_queue::WaitsFor::Slot))
        );
        r.release.store(true, Ordering::SeqCst);
        assert_eq!(ended(&r, &a(1), first.job_id).ended, Some(Ended::Exit(0)));
        let done = ended(&r, &a(2), second.job_id);
        assert_eq!(done.ended, Some(Ended::Exit(0)));
        assert_eq!(done.tail.as_deref(), Some("tail of ok"));
        use agora_protocol::v1::JobState as S;
        assert_eq!(states_of(&r, first.job_id), [S::Running, S::Done]);
        assert_eq!(
            states_of(&r, second.job_id),
            [S::Waiting, S::Running, S::Done]
        );
    }

    /// A start that gets no thread ends at once as not started, and frees its slot for the next.
    #[test]
    fn a_start_with_no_thread_ends_and_frees_its_slot() {
        let r = rig(slots(1, 1), false);
        r.refuse_spawn.store(true, Ordering::SeqCst);
        let lost = r.runner.submit(&a(1), req("ok")).unwrap();
        assert_eq!(
            ended(&r, &a(1), lost.job_id).ended,
            Some(Ended::Refused("start"))
        );
        r.refuse_spawn.store(false, Ordering::SeqCst);
        let next = r.runner.submit(&a(1), req("ok")).unwrap();
        assert_eq!((next.position, next.waits_for), (0, None));
        assert_eq!(ended(&r, &a(1), next.job_id).ended, Some(Ended::Exit(0)));
    }

    /// A waiting job is cancelled at once, a running one when its run ends it; another agent's job is not theirs to cancel, the owner's
    /// cancel reaches any; an ended job is unknown.
    #[test]
    fn cancels_reach_waiting_and_running_jobs_of_their_own() {
        let r = rig(slots(1, 1), false);
        let running = r.runner.submit(&a(1), req("block")).unwrap();
        let waiting = r.runner.submit(&a(1), req("ok")).unwrap();
        assert_eq!(
            r.runner.cancel(By::Agent(a(2)), waiting.job_id),
            Err(CancelRefused::NotYours)
        );
        r.runner.cancel(By::Agent(a(1)), waiting.job_id).unwrap();
        assert_eq!(
            ended(&r, &a(1), waiting.job_id).ended,
            Some(Ended::Cancelled)
        );
        r.runner.cancel(By::Owner, running.job_id).unwrap();
        assert_eq!(
            ended(&r, &a(1), running.job_id).ended,
            Some(Ended::Cancelled)
        );
        assert_eq!(
            r.runner.cancel(By::Owner, running.job_id),
            Err(CancelRefused::Unknown)
        );
    }

    /// An agent that stops: its waiting and running jobs end as gone, never as cancelled.
    #[test]
    fn a_gone_agents_jobs_end_as_gone() {
        let r = rig(slots(1, 1), false);
        let running = r.runner.submit(&a(1), req("block")).unwrap();
        let waiting = r.runner.submit(&a(1), req("ok")).unwrap();
        r.runner.forget_agent(&a(1));
        assert_eq!(
            ended(&r, &a(1), waiting.job_id).ended,
            Some(Ended::AgentGone)
        );
        assert_eq!(
            ended(&r, &a(1), running.job_id).ended,
            Some(Ended::AgentGone)
        );
    }

    /// A job is its agent's only on the run it was submitted on: after the agent's run changes (a name used again), its status, wait,
    /// cancel and the snapshot no longer give it.
    #[test]
    fn a_new_run_of_the_same_name_never_gets_an_old_job() {
        let r = rig(slots(1, 1), false);
        let job = r.runner.submit(&a(1), req("ok")).unwrap();
        ended(&r, &a(1), job.job_id);
        assert_eq!(r.runner.status(&a(1), None).len(), 1);
        assert_eq!(r.runner.snapshot().len(), 1);
        r.runs.lock().unwrap().insert("agent-1".into(), [7; 16]);
        assert!(r.runner.status(&a(1), None).is_empty());
        assert_eq!(
            r.runner.wait(&a(1), job.job_id, Duration::ZERO),
            Err(Unknown)
        );
        assert!(r.runner.snapshot().is_empty());
        // Another agent never sees it either.
        assert!(r.runner.status(&a(2), Some(job.job_id)).is_empty());
    }

    /// The last 20 ended jobs are kept, the oldest forgotten; at most 64 wait on the node in all.
    #[test]
    fn ended_jobs_and_waiting_jobs_are_bounded() {
        let r = rig(slots(1, 1), false);
        let mut ids = Vec::new();
        for _ in 0..(ENDED_KEPT + 3) {
            let j = r.runner.submit(&a(1), req("ok")).unwrap();
            ended(&r, &a(1), j.job_id);
            ids.push(j.job_id);
        }
        let kept = r.runner.status(&a(1), None);
        assert_eq!(kept.len(), ENDED_KEPT);
        assert!(kept.iter().all(|v| !ids[..3].contains(&v.id)));
        // 64 waiting across agents (each agent keeps its own 4), then the node's limit.
        let blocker = r.runner.submit(&a(1), req("block")).unwrap();
        let mut n = 0;
        for agent in 10..30u8 {
            r.runs
                .lock()
                .unwrap()
                .insert(format!("agent-{agent}"), [agent; 16]);
            for _ in 0..4 {
                match r.runner.submit(&a(agent), req("ok")) {
                    Ok(_) => n += 1,
                    Err(e) => {
                        assert_eq!(e, SubmitRefused::Limit(MAX_WAITING_NODE));
                        assert_eq!(n, MAX_WAITING_NODE);
                        r.runner.cancel(By::Owner, blocker.job_id).unwrap();
                        return;
                    }
                }
            }
        }
        panic!("never refused at {n}");
    }

    /// Nothing is told before the first handler; then every change, in order, to every handler.
    #[test]
    fn changes_wait_for_a_handler_and_reach_each_in_order() {
        let r = rig(slots(1, 1), false);
        let late = Arc::new(Mutex::new(Vec::<JobView>::new()));
        let job = r.runner.submit(&a(1), req("ok")).unwrap();
        ended(&r, &a(1), job.job_id);
        // Its changes told to the first handler before the second is added.
        states_of(&r, job.job_id);
        let sink = Arc::clone(&late);
        r.runner
            .on_change(Box::new(move |v| sink.lock().unwrap().push(v.clone())));
        let second = r.runner.submit(&a(1), req("ok")).unwrap();
        ended(&r, &a(1), second.job_id);
        let until = std::time::Instant::now() + Duration::from_secs(5);
        while late.lock().unwrap().len() < 2 && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        use agora_protocol::v1::JobState as S;
        let late: Vec<_> = late
            .lock()
            .unwrap()
            .iter()
            .map(|v| (v.id, v.state()))
            .collect();
        assert_eq!(
            late,
            [(second.job_id, S::Running), (second.job_id, S::Done)]
        );
        // A runner whose first handler comes late tells it everything before, in order.
        let quiet = {
            let dir = Dir::new("quiet");
            let (spawn, _) = Sources::threads();
            let inner = Inner::start(
                Config {
                    data: dir.0.join("data"),
                    target_budget: u64::MAX,
                    slots: slots(1, 1),
                    caps: Caps::default(),
                    watched: false,
                    node_pid: 1,
                    sweep_orphans: false,
                },
                Sources {
                    its_folder: Box::new(|_| true),
                    agent: Box::new(move |_| {
                        Some(AgentPlace {
                            sandbox_refused: false,
                            checkout: dir.0.join("checkout"),
                            sandbox: None,
                            scrubbed: Vec::new(),
                            env: Some(Vec::new()),
                            first_run: Some([1; 16]),
                        })
                    }),
                    machine: Box::new(|| Machine::Unmeasured),
                    redact: Arc::new(|s: &str| s.to_owned()),
                    now_ms: Box::new(|| 1),
                    spawn,
                    run: fake_run(Arc::new(AtomicBool::new(false))),
                },
            );
            let j = inner.submit(&a(1), req("ok")).unwrap();
            inner
                .wait(&a(1), j.job_id, Duration::from_secs(10))
                .unwrap()
                .unwrap();
            let seen = Arc::new(Mutex::new(Vec::new()));
            let sink = Arc::clone(&seen);
            inner.on_change(Box::new(move |v| sink.lock().unwrap().push(v.state())));
            let until = std::time::Instant::now() + Duration::from_secs(5);
            while seen.lock().unwrap().len() < 2 && std::time::Instant::now() < until {
                std::thread::sleep(Duration::from_millis(5));
            }
            let seen = seen.lock().unwrap().clone();
            seen
        };
        assert_eq!(quiet, [S::Running, S::Done]);
    }

    /// A job gets its agent's variables, and one it gives itself replaces the agent's of the same name, once.
    #[test]
    fn a_jobs_variables_are_its_agents_with_its_own_on_top() {
        let r = rig(slots(1, 1), false);
        let mut q = req("env");
        q.env = vec![
            ("FROM_AGENT".into(), "mine".into()),
            ("ONLY_MINE".into(), "x".into()),
        ];
        let j = r.runner.submit(&a(1), q).unwrap();
        let tail = ended(&r, &a(1), j.job_id).tail.unwrap();
        let lines: Vec<&str> = tail.lines().collect();
        assert!(lines.contains(&"PATH=/usr/bin:/bin"), "{tail}");
        assert!(lines.contains(&"ONLY_MINE=x"), "{tail}");
        assert_eq!(
            lines
                .iter()
                .filter(|l| l.starts_with("FROM_AGENT="))
                .collect::<Vec<_>>(),
            [&"FROM_AGENT=mine"],
            "{tail}"
        );
    }

    /// A target folder's name is 16 hex characters, the same for the same run, worktree and confinement, and another for any other.
    #[test]
    fn a_target_folder_is_one_per_run_worktree_and_confinement() {
        let d = Dir::new("key");
        let (one, two) = (d.0.join("checkout"), d.0.join("data"));
        let k = target_key(&[1; 16], &one, false);
        assert_eq!(k.len(), 16);
        assert!(k
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
        assert_eq!(k, target_key(&[1; 16], &one, false));
        for other in [
            target_key(&[2; 16], &one, false),
            target_key(&[1; 16], &two, false),
            target_key(&[1; 16], &one, true),
        ] {
            assert_ne!(k, other);
        }
    }

    /// A handler that panics is passed over: the next handler is told the same change, and both are told the next one.
    #[test]
    fn a_panicking_handler_silences_nothing() {
        let d = Dir::new("panic");
        let (spawn, _) = Sources::threads();
        let checkout = d.0.join("checkout");
        let inner = Inner::start(
            Config {
                data: d.0.join("data"),
                target_budget: u64::MAX,
                slots: slots(1, 1),
                caps: Caps::default(),
                watched: false,
                node_pid: 1,
                sweep_orphans: false,
            },
            Sources {
                its_folder: Box::new(|_| true),
                agent: Box::new(move |_| {
                    Some(AgentPlace {
                        sandbox_refused: false,
                        checkout: checkout.clone(),
                        sandbox: None,
                        scrubbed: Vec::new(),
                        env: Some(Vec::new()),
                        first_run: Some([1; 16]),
                    })
                }),
                machine: Box::new(|| Machine::Unmeasured),
                redact: Arc::new(|s: &str| s.to_owned()),
                now_ms: Box::new(|| 1),
                spawn,
                run: fake_run(Arc::new(AtomicBool::new(false))),
            },
        );
        let (first, second) = (Arc::new(Mutex::new(0usize)), Arc::new(Mutex::new(0usize)));
        let f = Arc::clone(&first);
        inner.on_change(Box::new(move |_| {
            let n = {
                let mut n = f.lock().unwrap();
                *n += 1;
                *n
            };
            assert!(n != 1, "the first change makes this handler panic");
        }));
        let g = Arc::clone(&second);
        inner.on_change(Box::new(move |_| *g.lock().unwrap() += 1));
        let j = inner.submit(&a(1), req("ok")).unwrap();
        inner
            .wait(&a(1), j.job_id, Duration::from_secs(10))
            .unwrap()
            .unwrap();
        let until = std::time::Instant::now() + Duration::from_secs(5);
        while *second.lock().unwrap() < 2 && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!((*first.lock().unwrap(), *second.lock().unwrap()), (2, 2));
    }

    /// A runner on `dir`'s data, its agent-1 on run `[1; 16]`, telling `seen` (when given).
    fn runner_at(
        dir: &Dir,
        release: &Arc<AtomicBool>,
        seen: Option<Arc<Mutex<Vec<JobView>>>>,
    ) -> Arc<Inner> {
        let (spawn, _) = Sources::threads();
        let checkout = dir.0.join("checkout");
        let inner = Inner::start(
            Config {
                data: dir.0.join("data"),
                target_budget: u64::MAX,
                slots: slots(1, 1),
                caps: Caps::default(),
                watched: false,
                node_pid: 1,
                sweep_orphans: false,
            },
            Sources {
                its_folder: Box::new(|_| true),
                agent: Box::new(move |_| {
                    Some(AgentPlace {
                        sandbox_refused: false,
                        checkout: checkout.clone(),
                        sandbox: None,
                        scrubbed: Vec::new(),
                        env: Some(Vec::new()),
                        first_run: Some([1; 16]),
                    })
                }),
                machine: Box::new(|| Machine::Unmeasured),
                redact: Arc::new(|s: &str| s.to_owned()),
                now_ms: Box::new(|| 50),
                spawn,
                run: fake_run(Arc::clone(release)),
            },
        );
        if let Some(seen) = seen {
            inner.on_change(Box::new(move |v| seen.lock().unwrap().push(v.clone())));
        }
        inner
    }

    /// The jobs that waited or ran when a node ended are told once, as ended with it, to the next node's handler, never run again,
    /// and never told by the node after that; the kept file never holds a command or a variable.
    #[test]
    fn a_restart_tells_each_lost_job_once_and_runs_none_again() {
        let dir = Dir::new("restart");
        let release = Arc::new(AtomicBool::new(false));
        let first = runner_at(&dir, &release, Some(Arc::new(Mutex::new(Vec::new()))));
        let mut q = req("block");
        q.env = vec![("TOKEN".into(), "s3cret-value".into())];
        let running = first.submit(&a(1), q).unwrap();
        let waiting = first.submit(&a(1), req("ok")).unwrap();
        let kept = std::fs::read_to_string(dir.0.join("data/jobs").join(store::FILE)).unwrap();
        assert!(
            !kept.contains("s3cret") && !kept.contains("TOKEN") && !kept.contains("block"),
            "{kept}"
        );
        // The node ends here. Two nodes with jobs off start on its data (t-13894): they tell nobody and leave the file as it is.
        for _ in 0..2 {
            assert!(super::super::end_left_in(&dir.0.join("data")));
            let now = std::fs::read_to_string(dir.0.join("data/jobs").join(store::FILE)).unwrap();
            assert_eq!(now, kept);
        }
        // Then one that runs jobs.
        let seen = Arc::new(Mutex::new(Vec::new()));
        let second = runner_at(&dir, &release, Some(Arc::clone(&seen)));
        let until = std::time::Instant::now() + Duration::from_secs(5);
        while seen.lock().unwrap().len() < 2 && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        let told: Vec<(JobId, Option<Ended>)> = seen
            .lock()
            .unwrap()
            .iter()
            .map(|v| (v.id, v.ended.clone()))
            .collect();
        assert_eq!(told.len(), 2, "{told:?}");
        for id in [running.job_id, waiting.job_id] {
            assert!(told.contains(&(id, Some(Ended::NodeRestart))), "{told:?}");
        }
        assert_eq!(
            second.status(&a(1), Some(waiting.job_id))[0].ended,
            Some(Ended::NodeRestart)
        );
        // A handler added later is told them too, once.
        let late = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&late);
        second.on_change(Box::new(move |v| sink.lock().unwrap().push(v.id)));
        let until = std::time::Instant::now() + Duration::from_secs(5);
        while late.lock().unwrap().len() < 2 && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(late.lock().unwrap().len(), 2);
        // Out of the kept file once told (written just after the handler was called).
        let id_hex: String = waiting.job_id.iter().map(|b| format!("{b:02x}")).collect();
        let until = std::time::Instant::now() + Duration::from_secs(5);
        while std::fs::read_to_string(dir.0.join("data/jobs").join(store::FILE))
            .unwrap()
            .contains(&id_hex)
            && std::time::Instant::now() < until
        {
            std::thread::sleep(Duration::from_millis(5));
        }
        // The node after that tells nothing of them.
        let third_seen = Arc::new(Mutex::new(Vec::new()));
        let third = runner_at(&dir, &release, Some(Arc::clone(&third_seen)));
        std::thread::sleep(Duration::from_millis(200));
        assert!(third_seen.lock().unwrap().is_empty());
        assert!(third.status(&a(1), None).is_empty());
        release.store(true, Ordering::SeqCst);
    }

    /// t-12903: a node that stops ends its running job through the job's own thread and starts no waiting one; neither is told as cancelled
    /// or run by it, and the next node tells both once, as ended with the node.
    #[test]
    fn a_stopping_node_ends_its_jobs_and_the_next_one_tells_them() {
        let dir = Dir::new("stopping");
        let release = Arc::new(AtomicBool::new(false));
        let told = Arc::new(Mutex::new(Vec::new()));
        let first = runner_at(&dir, &release, Some(Arc::clone(&told)));
        let running = first.submit(&a(1), req("block")).unwrap().job_id;
        let waiting = first.submit(&a(1), req("ok")).unwrap().job_id;
        assert!(
            !first.wait_stopped(std::time::Instant::now()),
            "one job's thread is out"
        );
        first.stop_all();
        assert!(first.wait_stopped(std::time::Instant::now() + Duration::from_secs(10)));
        // What still comes before the process ends starts nothing.
        first.admit();
        let late = first.submit(&a(1), req("ok")).unwrap().job_id;
        assert!(first.wait_stopped(std::time::Instant::now()));
        std::thread::sleep(Duration::from_millis(100));
        assert!(
            told.lock().unwrap().iter().all(|v| v.ended.is_none()),
            "an end was told by the stopping node"
        );
        let seen = Arc::new(Mutex::new(Vec::new()));
        let _second = runner_at(&dir, &release, Some(Arc::clone(&seen)));
        let until = std::time::Instant::now() + Duration::from_secs(5);
        while seen.lock().unwrap().len() < 3 && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        let seen: Vec<_> = seen
            .lock()
            .unwrap()
            .iter()
            .map(|v| (v.id, v.started_ms.is_some(), v.ended.clone()))
            .collect();
        for (id, ran) in [(running, true), (waiting, false), (late, false)] {
            assert!(
                seen.contains(&(id, ran, Some(Ended::NodeRestart))),
                "{seen:?}"
            );
        }
    }

    /// t-12903: a job cancelled just before the node stops is recorded as cancelled, not as ended with the node.
    #[test]
    fn a_cancel_before_the_stop_keeps_its_reason() {
        let dir = Dir::new("cancel-first");
        let release = Arc::new(AtomicBool::new(false));
        let told = Arc::new(Mutex::new(Vec::new()));
        let first = runner_at(&dir, &release, Some(Arc::clone(&told)));
        let id = first.submit(&a(1), req("block")).unwrap().job_id;
        first.lock().jobs[&id].stop.store(true, Ordering::SeqCst);
        first.stop_all();
        assert!(first.wait_stopped(std::time::Instant::now() + Duration::from_secs(10)));
        assert_eq!(
            first.status(&a(1), Some(id))[0].ended,
            Some(Ended::Cancelled)
        );
    }

    /// A cap is shown only where it is in force: an unconfined job (its scope) shows its class's cap while it runs; a confined one
    /// (no scope, where the platform caps no tree) shows none, running and ended; a machine that cannot cap shows none on any job.
    #[test]
    fn a_cap_shown_is_one_in_force() {
        let caps = Caps {
            test: Some(1 << 30),
            ..Caps::default()
        };
        let r = rig_capped(slots(2, 2), false, caps);
        let open = r.runner.submit(&a(1), req("block")).unwrap();
        r.confined.store(true, Ordering::SeqCst);
        let shut = r.runner.submit(&a(2), req("block")).unwrap();
        let running = |id| {
            r.runner
                .status(&a(1), Some(id))
                .into_iter()
                .chain(r.runner.status(&a(2), Some(id)))
                .next()
                .unwrap()
        };
        assert_eq!(running(open.job_id).memory_cap_bytes, Some(1 << 30));
        let confined_running = running(shut.job_id).memory_cap_bytes;
        assert_eq!(
            confined_running,
            (agora_platform::TREE_CAPS_MEMORY).then_some(1 << 30)
        );
        let told: Vec<JobView> = r
            .told
            .lock()
            .unwrap()
            .iter()
            .filter(|v| v.id == shut.job_id)
            .cloned()
            .collect();
        assert!(
            told.iter().all(|v| v.memory_cap_bytes == confined_running),
            "{told:?}"
        );
        r.release.store(true, Ordering::SeqCst);
        ended(&r, &a(1), open.job_id);
        ended(&r, &a(2), shut.job_id);
        // A machine that cannot cap (`jobs.uncapped = on`): no class has a cap, so no job shows one.
        let none = rig(slots(1, 1), false);
        let j = none.runner.submit(&a(1), req("block")).unwrap();
        assert_eq!(
            none.runner.status(&a(1), Some(j.job_id))[0].memory_cap_bytes,
            None
        );
        none.release.store(true, Ordering::SeqCst);
    }

    /// t-12690: where the runner watches a job's memory itself (macOS), its class's limit reaches the job, a confined agent's too, and no
    /// view ever says a cap.
    #[test]
    fn a_watched_jobs_limit_ends_it_and_is_never_shown_as_a_cap() {
        if !agora_platform::TREE_MEMORY_WATCHED {
            return;
        }
        let caps = Caps {
            test: Some(64 << 20),
            ..Caps::default()
        };
        let r = rig_with(slots(1, 1), true, caps, true);
        let mut big = req("sh");
        big.class = Class::Test;
        big.argv = [
            "/bin/sh",
            "-c",
            "x=$(head -c 200000000 /dev/zero | tr '\\0' a); sleep 20; echo ${#x}",
        ]
        .map(String::from)
        .into();
        let j = r.runner.submit(&a(1), big).unwrap();
        let v = ended(&r, &a(1), j.job_id);
        assert_eq!(v.ended, Some(Ended::MemoryCap), "{v:?}");
        assert!(v.memory_peak_bytes.is_some_and(|b| b > 64 << 20), "{v:?}");
        let told = r.told.lock().unwrap();
        assert!(
            told.iter().all(|v| v.memory_cap_bytes.is_none()),
            "{told:?}"
        );
    }

    /// t-12005: a running job's use is there for the tick as its thread told it, never a waiting or an ended job's.
    #[test]
    fn what_a_running_job_uses_is_there_until_it_ends() {
        let r = rig(slots(1, 1), false);
        let running = r.runner.submit(&a(1), req("block")).unwrap();
        r.runner.submit(&a(1), req("block")).unwrap();
        let until = std::time::Instant::now() + Duration::from_secs(5);
        while r.runner.used().is_empty() && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        let used = r.runner.used();
        assert_eq!(used.len(), 1, "{used:?}");
        assert_eq!((used[0].0, &used[0].1), (running.job_id, &a(1)));
        assert_eq!((used[0].2.cpu_ms, used[0].2.memory_bytes), (5, 6));
        r.release.store(true, Ordering::SeqCst);
        ended(&r, &a(1), running.job_id);
        assert!(r.runner.used().iter().all(|u| u.0 != running.job_id));
    }

    /// An agent started again as a new run, or stopped, has its jobs end as gone at the next tick.
    #[test]
    fn a_new_run_of_an_agent_ends_its_old_runs_jobs_at_the_tick() {
        let r = rig(slots(1, 1), false);
        let running = r.runner.submit(&a(1), req("block")).unwrap();
        let waiting = r.runner.submit(&a(1), req("ok")).unwrap();
        r.runs.lock().unwrap().insert("agent-1".into(), [8; 16]);
        r.runner.tick();
        let gone = |id| {
            let until = std::time::Instant::now() + Duration::from_secs(5);
            loop {
                let v = r
                    .told
                    .lock()
                    .unwrap()
                    .iter()
                    .rev()
                    .find(|v| v.id == id)
                    .cloned();
                if let Some(v) = v.filter(|v| v.ended.is_some()) {
                    return v.ended;
                }
                assert!(std::time::Instant::now() < until, "never ended");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        assert_eq!(gone(waiting.job_id), Some(Ended::AgentGone));
        assert_eq!(gone(running.job_id), Some(Ended::AgentGone));
    }

    /// The target folders are swept down to the budget, least lately used first, never one a job uses; a name the node did not make is
    /// never touched, and what a link points at stays.
    #[cfg(unix)]
    #[test]
    fn target_folders_are_swept_by_budget_never_one_in_use() {
        let r = rig(slots(1, 1), false);
        let held = r.runner.submit(&a(1), req("block")).unwrap();
        let key = r
            .runner
            .lock()
            .jobs
            .get(&held.job_id)
            .unwrap()
            .place
            .target_key
            .clone();
        let root = r.runner.cfg.data.join("jobs").join("target");
        let until = std::time::Instant::now() + Duration::from_secs(5);
        while !root.join(&key).exists() && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        std::fs::write(root.join(&key).join("big"), vec![0u8; 4096]).unwrap();
        let old = root.join("0123456789abcdef");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("big"), vec![0u8; 4096]).unwrap();
        let f = std::fs::File::open(&old).unwrap();
        f.set_times(
            std::fs::FileTimes::new()
                .set_modified(std::time::UNIX_EPOCH + Duration::from_secs(1_000)),
        )
        .unwrap();
        std::fs::create_dir_all(root.join("not-a-key")).unwrap();
        let outside = r.runner.cfg.data.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, root.join("fedcba9876543210")).unwrap();
        r.runner.sweep_targets_within(0);
        assert!(!old.exists(), "the least lately used goes");
        assert!(
            root.join(&key).exists(),
            "a job's folder stays while it runs"
        );
        assert!(root.join("not-a-key").exists());
        assert!(outside.exists());
        r.release.store(true, Ordering::SeqCst);
        ended(&r, &a(1), held.job_id);
    }

    /// A request never names its target folder: the node makes the name from the agent's run, checkout and confinement, and a
    /// variable that tries to name one is the job's own `CARGO_TARGET_DIR`, which the agent could set in its terminal anyway.
    #[test]
    fn the_target_folder_name_is_the_nodes_own() {
        let r = rig(slots(1, 1), false);
        let mut q = req("ok");
        q.cwd = Some("sub".into());
        let j = r.runner.submit(&a(1), q).unwrap();
        let key = r
            .runner
            .lock()
            .jobs
            .get(&j.job_id)
            .unwrap()
            .place
            .target_key
            .clone();
        let checkout = r.runner.cfg.data.parent().unwrap().join("checkout");
        assert_eq!(key, target_key(&[1; 16], &checkout, false));
    }

    /// A runner left off says so at once to whoever waits for its decision; one never decided is waited for only up to the limit.
    #[test]
    fn a_runner_left_off_is_known_off_at_once() {
        let off = super::super::Runner::new();
        assert!(!off.decided(), "not known until the node says");
        off.decide_off();
        assert!(off.decided() && !off.enabled());
        let late = super::super::Runner::new();
        late.stop_waiting();
        assert!(
            late.decided() && !late.enabled(),
            "no answer in time: taken as off"
        );
    }

    /// Handlers added while the runner is off are told once it is turned on.
    #[test]
    fn a_handler_added_while_off_is_told_once_on() {
        let d = Dir::new("later");
        let outer = Arc::new(super::super::Runner::new());
        // A connection made before the runner is turned on waits for that and offers jobs (ADR-0197 M1, agent-249).
        let asked = Arc::clone(&outer);
        let early = std::thread::spawn(move || {
            let until = std::time::Instant::now() + Duration::from_secs(10);
            while !asked.decided() && std::time::Instant::now() < until {
                std::thread::sleep(Duration::from_millis(20));
            }
            asked.enabled()
        });
        std::thread::sleep(Duration::from_millis(200));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&seen);
        outer.on_change(Box::new(move |v| sink.lock().unwrap().push(v.state())));
        assert!(!outer.enabled());
        let (spawn, _) = Sources::threads();
        let checkout = d.0.join("checkout");
        outer.turn_on(
            Config {
                data: d.0.join("data"),
                target_budget: u64::MAX,
                slots: slots(1, 1),
                caps: Caps::default(),
                watched: false,
                node_pid: 1,
                sweep_orphans: false,
            },
            Sources {
                its_folder: Box::new(|_| true),
                agent: Box::new(move |_| {
                    Some(AgentPlace {
                        sandbox_refused: false,
                        checkout: checkout.clone(),
                        sandbox: None,
                        scrubbed: Vec::new(),
                        env: Some(Vec::new()),
                        first_run: Some([1; 16]),
                    })
                }),
                machine: Box::new(|| Machine::Unmeasured),
                redact: Arc::new(|s: &str| s.to_owned()),
                now_ms: Box::new(|| 1),
                spawn,
                run: fake_run(Arc::new(AtomicBool::new(false))),
            },
        );
        assert!(outer.enabled());
        assert!(
            early.join().unwrap(),
            "a connection made before the runner turned on offers jobs"
        );
        let j = outer.submit(&a(1), req("ok")).unwrap();
        outer
            .wait(&a(1), j.job_id, Duration::from_secs(10))
            .unwrap()
            .unwrap();
        let until = std::time::Instant::now() + Duration::from_secs(5);
        while seen.lock().unwrap().len() < 2 && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        use agora_protocol::v1::JobState as S;
        assert_eq!(*seen.lock().unwrap(), [S::Running, S::Done]);
        outer.stop_all();
        assert!(outer.wait_stopped(std::time::Instant::now() + Duration::from_secs(10)));
    }

    /// End to end with the real run: the agent's environment and the job's own variables, its folder, its log and its redacted tail.
    #[cfg(unix)]
    #[test]
    fn a_real_job_runs_in_its_folder_with_its_agents_variables() {
        let r = rig(slots(1, 1), true);
        let mut q = req("/bin/sh");
        q.argv = vec![
            "/bin/sh".into(),
            "-c".into(),
            "pwd; echo \"agent=$FROM_AGENT mine=$MINE target=${CARGO_TARGET_DIR:+set}\"; echo SECRET; exit 4".into(),
        ];
        q.cwd = Some("sub".into());
        q.env = vec![("MINE".into(), "x y".into())];
        let job = r.runner.submit(&a(1), q).unwrap();
        let v = ended(&r, &a(1), job.job_id);
        assert_eq!(v.ended, Some(Ended::Exit(4)));
        let tail = v.tail.clone().unwrap();
        assert!(tail.contains("/checkout/sub\n"), "{tail}");
        assert!(tail.contains("agent=1 mine=x y target=set"), "{tail}");
        assert!(
            tail.contains("[redacted]") && !tail.contains("SECRET"),
            "{tail}"
        );
        let log = std::fs::read_to_string(v.log.unwrap()).unwrap();
        assert!(
            log.contains("SECRET"),
            "the log is the agent's own, whole: {log}"
        );
    }
}
