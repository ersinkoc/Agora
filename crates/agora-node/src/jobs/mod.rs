//! ADR-0197 section 2 and section 5 step 3: the job runner's interface, as the mesh tools (`job_submit`, `job_status`, `job_wait`,
//! `job_cancel`), the node's events (`JobChanged`, the `job_done` notice) and the owner's commands (`JobCancel`, `JobTailRead`) use it.
//! The queue that decides is [`crate::job_queue`], one job runs with [`run::run`], and [`runner`] is the runner behind this interface.
//! [`Runner::new`] is a runner that is off ([`Runner::enabled`] false, every submit refused [`SubmitRefused::Off`], so the node offers
//! no `job.v1`); [`Runner::start`] is one that runs jobs.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use agora_core::AgentId;
use agora_protocol::v1;

pub use crate::job_queue::{Class, JobId, WaitsFor};

pub mod env;
pub mod left;
pub mod probe;
pub mod run;
pub mod runner;
pub mod store;

/// At most this many jobs wait on one node in all, whatever the number of agents (`job.limit`, as an agent's own limit).
pub const MAX_WAITING_NODE: usize = 64;
/// How many ended jobs a node keeps to show (with the waiting and running ones, in [`Runner::snapshot`]).
pub const ENDED_KEPT: usize = 20;
/// A job's time limit when its agent gives none.
pub const DEFAULT_TIMEOUT_S: u32 = 3600;
/// The published limits (`job_submit`, docs/specs/mesh-tools.md), from the one place the tool's parser takes them: the longest time
/// limit, the most words in a command line, the longest note.
pub use agora_mesh::mcp::jobs::{MAX_ARGV, MAX_NOTE, TIMEOUT_MAX_S as MAX_TIMEOUT_S};

/// What an agent asks to run (`job_submit`'s arguments, already read from the tool's JSON).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobRequest {
    /// The program and its arguments, no shell.
    pub argv: Vec<String>,
    /// A folder of the agent's checkout, relative to it; its root when `None`.
    pub cwd: Option<String>,
    pub class: Class,
    pub exclusive: bool,
    /// Seconds; [`DEFAULT_TIMEOUT_S`] when `None`, never more than [`MAX_TIMEOUT_S`].
    pub timeout_s: Option<u32>,
    /// Variables the agent sets on top of its own environment.
    pub env: Vec<(String, String)>,
    /// What the job is, for people to read; untrusted.
    pub note: String,
}

/// A job taken into the queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Submitted {
    pub job_id: JobId,
    /// Its place in the machine's queue, 1 being next.
    pub position: u32,
    /// Why it does not start at once, when it does not.
    pub waits_for: Option<WaitsFor>,
}

/// Why a job was not taken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubmitRefused {
    /// The runner is off on this node (not built yet, or the owner's policy turns it off).
    Off,
    /// Too many jobs wait: the agent's own ([`crate::job_queue::MAX_WAITING`]) or the node's ([`MAX_WAITING_NODE`]).
    Limit(usize),
    /// The owner's policy gives the class no slot.
    Disabled(Class),
    /// An argument that cannot be: the field's name (`argv`, `cwd`, `timeout_s`, `env`, `note`).
    Invalid(&'static str),
    /// A variable the agent may not set on a job: its name.
    EnvRefused(String),
    /// `cwd` is not a folder of the agent's checkout.
    Checkout,
    /// The agent is confined and its confinement cannot be put on the job here.
    Confinement,
    /// The agent is not running on this node.
    AgentNotRunning,
    /// The agent runs, but this node did not launch its run (it was taken up after a node restart): how its jobs get their environment
    /// is known once it is started again.
    AgentRestartNeeded,
}

/// How a job ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ended {
    /// It ran to its end: its exit code, or minus the signal that ended it.
    Exit(i32),
    /// Past its time limit; its whole tree was ended.
    Timeout { limit_s: u64 },
    /// The system ended it at its memory cap.
    MemoryCap,
    /// Its agent or the owner cancelled it.
    Cancelled,
    /// Its node ended while it ran.
    NodeRestart,
    /// Its agent stopped while it waited or ran.
    AgentGone,
    /// It could not start: `checkout`, `confinement` or `start`.
    Refused(&'static str),
}

impl Ended {
    /// The word for an end that is not the job's own (`job_status`, `JobChanged.reason`). Nothing of a job that was `not_started_*` ran,
    /// nor of a confined one that was `memory_cap_not_set`.
    pub fn reason(&self) -> Option<&'static str> {
        Some(match self {
            Self::Exit(_) | Self::Cancelled => return None,
            Self::Timeout { .. } => "time_limit",
            Self::MemoryCap => "memory_cap",
            Self::NodeRestart => "node_restart",
            Self::AgentGone => "agent_gone",
            Self::Refused("memory_cap") => "memory_cap_not_set",
            Self::Refused("checkout") => "not_started_checkout",
            Self::Refused("confinement") => "not_started_confinement",
            Self::Refused(_) => "not_started_start",
        })
    }
}

/// Who cancels a job: its own agent, or the owner (`JobCancel`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum By {
    Agent(AgentId),
    Owner,
}

/// Why a cancel did nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CancelRefused {
    /// No such job here, or it has ended (`job.unknown`).
    Unknown,
    /// Another agent's job.
    NotYours,
}

/// No such job of this agent here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unknown;

/// One job as the runner knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobView {
    pub id: JobId,
    pub agent: AgentId,
    /// The agent's run this job belongs to (the ledger's `first_run`, taken at submit and kept across a node restart): a job is its
    /// agent's only while the agent's current run is this one, so an agent name reused after it was forgotten never gets an old job's
    /// result. `None`: the agent had no such run.
    pub first_run: Option<[u8; 16]>,
    pub class: Class,
    pub exclusive: bool,
    /// While waiting: its place in the queue (1 is next), else 0.
    pub position: u32,
    /// While waiting: why.
    pub waits_for: Option<WaitsFor>,
    /// ms since the epoch.
    pub submitted_ms: u64,
    pub started_ms: Option<u64>,
    pub ended_ms: Option<u64>,
    /// Once it ended: how.
    pub ended: Option<Ended>,
    /// Once it ended, where they could be read.
    pub memory_peak_bytes: Option<u64>,
    pub cpu_ms: Option<u64>,
    /// The memory cap it runs under; `None`: no cap (no scope on this system, or a confined agent's job).
    pub memory_cap_bytes: Option<u64>,
    /// Whether its I/O priority was lowered; `None` where that is not known.
    pub io_lowered: Option<bool>,
    /// The agent's note, at most [`MAX_NOTE`] bytes; untrusted.
    pub note: String,
    /// Once it ended: the last 4 KiB of its output, the node's secret values replaced; untrusted.
    pub tail: Option<String>,
    /// Its whole output, kept 24 hours.
    pub log: Option<PathBuf>,
}

impl JobView {
    /// The schema's state: done when it ran to its end, cancelled, ended by the runner otherwise; running once started; else waiting.
    pub fn state(&self) -> v1::JobState {
        match (&self.ended, self.started_ms) {
            (Some(Ended::Exit(_)), _) => v1::JobState::Done,
            (Some(Ended::Cancelled), _) => v1::JobState::Cancelled,
            (Some(_), _) => v1::JobState::Ended,
            (None, Some(_)) => v1::JobState::Running,
            (None, None) => v1::JobState::Waiting,
        }
    }
}

impl From<&JobView> for v1::JobChanged {
    /// Never the command line or the output (the schema's rule): those stay with the agent and with a person who asks.
    fn from(j: &JobView) -> Self {
        let waiting = j.state() == v1::JobState::Waiting;
        v1::JobChanged {
            job_id: j.id.to_vec(),
            agent_id: j.agent.as_str().to_owned(),
            job_class: v1::JobClass::from(j.class) as i32,
            exclusive: j.exclusive,
            state: j.state() as i32,
            position: if waiting { j.position } else { 0 },
            waits_for: j
                .waits_for
                .filter(|_| waiting)
                .map_or(v1::JobWaitsFor::Unspecified, v1::JobWaitsFor::from)
                as i32,
            submitted_ms: j.submitted_ms,
            started_ms: j.started_ms.unwrap_or(0),
            ended_ms: j.ended_ms.unwrap_or(0),
            exit: match j.ended {
                Some(Ended::Exit(code)) => code,
                _ => 0,
            },
            memory_peak_bytes: j.memory_peak_bytes.unwrap_or(0),
            cpu_ms: j.cpu_ms.unwrap_or(0),
            note: j.note.clone(),
            // t-13310: as `job_status` tells the agent. A job that never started has no cap to tell.
            reason: j
                .ended
                .as_ref()
                .and_then(Ended::reason)
                .unwrap_or_default()
                .to_owned(),
            memory_cap_bytes: j.memory_cap_bytes.filter(|_| j.started_ms.is_some()),
            // The hub's to fill, in a snapshot.
            resources: None,
        }
    }
}

/// What is told of each change: called after the runner's locks are let go, on the runner's own thread, in the order the changes
/// happened.
pub type OnChange = Box<dyn Fn(&JobView) + Send + Sync>;

/// Ends what is left of the jobs `data`'s kept file names, which it only reads; whether it names any.
fn end_left_in(data: &std::path::Path) -> bool {
    let kept = store::read(data);
    left::end_left(data, kept.iter().filter_map(|r| r.first.as_ref()));
    !kept.is_empty()
}

/// One node's job runner: off ([`Runner::new`]) until it is turned on ([`Runner::turn_on`], once the node knows it may run jobs), or
/// running jobs from the start ([`Runner::start`]).
#[derive(Default)]
pub struct Runner {
    inner: std::sync::OnceLock<Arc<runner::Inner>>,
    /// Handlers added while the runner was off, given to it when it is turned on.
    waiting: std::sync::Mutex<Vec<OnChange>>,
    /// Whether it is known yet whether this node runs jobs: turned on, or left off for good ([`Runner::decide_off`]).
    decided: std::sync::atomic::AtomicBool,
}

impl Runner {
    /// A runner that is off.
    pub fn new() -> Self {
        Self::default()
    }

    /// A runner that runs jobs.
    pub fn start(cfg: runner::Config, sources: runner::Sources) -> Self {
        let r = Self::new();
        r.turn_on(cfg, sources);
        r
    }

    /// Turns an off runner on (once; a second call does nothing), handing it the handlers added meanwhile.
    pub fn turn_on(&self, cfg: runner::Config, sources: runner::Sources) {
        if self.inner.get().is_some() {
            return;
        }
        let inner = runner::Inner::start(cfg, sources);
        if self.inner.set(Arc::clone(&inner)).is_err() {
            return;
        }
        self.decided
            .store(true, std::sync::atomic::Ordering::SeqCst);
        let waiting = std::mem::take(
            &mut *self
                .waiting
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        for f in waiting {
            inner.on_change(f);
        }
    }

    /// Whether this node runs jobs (and so offers `job.v1`).
    pub fn enabled(&self) -> bool {
        self.inner.get().is_some()
    }

    /// What each running job uses, of those that could be read (t-12005): [`run::Used`], from the job's own thread, read nowhere else.
    pub fn used(&self) -> Vec<(JobId, AgentId, run::Used)> {
        self.inner.get().map(|r| r.used()).unwrap_or_default()
    }

    /// Says this runner stays off (the policy says so, or the machine cannot cap a job): waiting for its decision ends.
    pub fn decide_off(&self) {
        self.decided
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }

    /// [`Runner::decide_off`] on a node whose data folder is `data`: first, on a thread of its own, what the jobs of a killed node before
    /// it left running ends (t-13894), as [`Runner::turn_on`] does. The kept file stays: whoever turns jobs on again is told those ends.
    /// So each start repeats the look while the file names a job, which is harmless: the proof (pid, start time, boot, last moment seen)
    /// is asked again each time.
    pub fn stay_off(&self, data: std::path::PathBuf) {
        self.decide_off();
        let _ = std::thread::Builder::new()
            .name("agora-jobs-left".into())
            .spawn(move || {
                // A node that never ran a job, the usual one, looks at nothing more.
                if end_left_in(&data) {
                    agora_platform::end_orphan_job_scopes();
                }
            });
    }

    /// Whether it is known yet if this node runs jobs (turned on, or left off for good).
    pub fn decided(&self) -> bool {
        self.decided.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// No answer came in time (the check could not even start): taken as decided from now on, so only one wait is ever paid; a late
    /// `turn_on` still turns the runner on.
    pub fn stop_waiting(&self) {
        if !self.decided.swap(true, std::sync::atomic::Ordering::SeqCst) {
            crate::log_line!(
                "jobs: no answer on whether this machine runs jobs; taken as off for now"
            );
        }
    }

    /// t-12903: the node is stopping: no job starts any more and every running one is told to end, with all it started.
    pub fn stop_all(&self) {
        if let Some(r) = self.inner.get() {
            r.stop_all();
        }
    }

    /// Waits until every running job has ended after [`Runner::stop_all`], until `until` at most; whether all have.
    pub fn wait_stopped(&self, until: std::time::Instant) -> bool {
        self.inner.get().is_none_or(|r| r.wait_stopped(until))
    }

    /// Takes `req` into the queue for `agent`: the published limits, the variables it may set and its folder checked here, whoever calls.
    pub fn submit(&self, agent: &AgentId, req: JobRequest) -> Result<Submitted, SubmitRefused> {
        match self.inner.get() {
            Some(r) => r.submit(agent, req),
            None => Err(SubmitRefused::Off),
        }
    }

    /// `agent`'s jobs on its current run, or the one asked for; never another agent's or an earlier run's.
    pub fn status(&self, agent: &AgentId, job: Option<JobId>) -> Vec<JobView> {
        self.inner
            .get()
            .map_or_else(Vec::new, |r| r.status(agent, job))
    }

    /// Until `agent`'s job `job` has ended (its view) or `timeout` passes (`None`). `Duration::ZERO` never blocks (the mesh's poll); a
    /// longer one blocks the calling thread, so never call it on an async executor.
    pub fn wait(
        &self,
        agent: &AgentId,
        job: JobId,
        timeout: Duration,
    ) -> Result<Option<JobView>, Unknown> {
        match self.inner.get() {
            Some(r) => r.wait(agent, job, timeout),
            None => Err(Unknown),
        }
    }

    /// Ends a waiting or running job.
    pub fn cancel(&self, by: By, job: JobId) -> Result<(), CancelRefused> {
        match self.inner.get() {
            Some(r) => r.cancel(by, job),
            None => Err(CancelRefused::Unknown),
        }
    }

    /// The job's output tail (at most 4 KiB, redacted) and whether more came before it (`JobTailRead`); once it ended.
    pub fn tail(&self, job: JobId) -> Option<(String, bool)> {
        self.inner.get().and_then(|r| r.tail(job))
    }

    /// Every waiting and running job and the last [`ENDED_KEPT`] ended ones (`NodeSnapshot.jobs`), of agents on their current run.
    pub fn snapshot(&self) -> Vec<v1::JobChanged> {
        self.inner.get().map_or_else(Vec::new, |r| r.snapshot())
    }

    /// Adds a handler every later change is told to, in order. Changes made before the first handler wait for it.
    pub fn on_change(&self, f: OnChange) {
        let mut waiting = self
            .waiting
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match self.inner.get() {
            Some(r) => {
                drop(waiting);
                r.on_change(f);
            }
            None => waiting.push(f),
        }
    }

    /// The node's supervision tick: an admission pass with its fresh machine reading, and the logs swept once an hour.
    pub fn tick(&self) {
        if let Some(r) = self.inner.get() {
            r.tick();
        }
    }

    /// An agent that stopped: its waiting jobs end, its running ones are ended.
    pub fn forget_agent(&self, agent: &AgentId) {
        if let Some(r) = self.inner.get() {
            r.forget_agent(agent);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn view() -> JobView {
        JobView {
            id: [7; 16],
            agent: AgentId::new("agent-3"),
            first_run: Some([9; 16]),
            class: Class::Test,
            exclusive: false,
            position: 2,
            waits_for: Some(WaitsFor::Memory),
            submitted_ms: 10,
            started_ms: None,
            ended_ms: None,
            ended: None,
            memory_peak_bytes: None,
            cpu_ms: None,
            memory_cap_bytes: Some(6 << 30),
            io_lowered: None,
            note: "unit tests".into(),
            tail: Some("secret output".into()),
            log: Some("/data/jobs/agent-3/x.log".into()),
        }
    }

    /// A view becomes the schema's event with its state from how far it got, its place and reason only while it waits, its exit only
    /// once it ran to its end, and never its output or log.
    #[test]
    fn a_view_becomes_the_event_without_its_output() {
        let mut j = view();
        let e = v1::JobChanged::from(&j);
        assert_eq!(e.state, v1::JobState::Waiting as i32);
        assert_eq!(
            (e.position, e.waits_for),
            (2, v1::JobWaitsFor::Memory as i32)
        );
        assert_eq!(e.job_class, v1::JobClass::Test as i32);
        assert_eq!(
            (e.agent_id.as_str(), e.job_id.as_slice()),
            ("agent-3", &[7u8; 16][..])
        );
        assert_eq!(e.note, "unit tests");
        j.started_ms = Some(20);
        let e = v1::JobChanged::from(&j);
        assert_eq!(e.state, v1::JobState::Running as i32);
        assert_eq!((e.position, e.waits_for, e.started_ms), (0, 0, 20));
        assert_eq!((e.reason.as_str(), e.memory_cap_bytes), ("", Some(6 << 30)));
        let over = v1::JobState::Ended;
        for (ended, state, exit, reason) in [
            (Ended::Exit(3), v1::JobState::Done, 3, ""),
            (Ended::Exit(-9), v1::JobState::Done, -9, ""),
            (Ended::Cancelled, v1::JobState::Cancelled, 0, ""),
            (Ended::Timeout { limit_s: 60 }, over, 0, "time_limit"),
            (Ended::MemoryCap, over, 0, "memory_cap"),
            (Ended::NodeRestart, over, 0, "node_restart"),
            (Ended::AgentGone, over, 0, "agent_gone"),
            (Ended::Refused("checkout"), over, 0, "not_started_checkout"),
            (
                Ended::Refused("confinement"),
                over,
                0,
                "not_started_confinement",
            ),
            (Ended::Refused("start"), over, 0, "not_started_start"),
            (Ended::Refused("memory_cap"), over, 0, "memory_cap_not_set"),
        ] {
            j.ended = Some(ended.clone());
            j.ended_ms = Some(30);
            j.memory_peak_bytes = Some(5);
            j.cpu_ms = Some(6);
            let e = v1::JobChanged::from(&j);
            assert_eq!((e.state, e.exit), (state as i32, exit), "{ended:?}");
            assert_eq!(e.reason, reason);
            assert!(reason.is_empty() || agora_protocol::JOB_REASONS.contains(&reason));
            assert_eq!((e.ended_ms, e.memory_peak_bytes, e.cpu_ms), (30, 5, 6));
        }
        // A job refused before it started is ended, never waiting.
        j.started_ms = None;
        j.ended = Some(Ended::Refused("start"));
        assert_eq!(j.state(), v1::JobState::Ended);
        // Nothing of it ran, so it had no cap; nor does one that runs without any say one.
        assert_eq!(v1::JobChanged::from(&j).memory_cap_bytes, None);
        (j.started_ms, j.memory_cap_bytes) = (Some(20), None);
        let e = v1::JobChanged::from(&j);
        assert_eq!((e.memory_cap_bytes, e.resources), (None, None));
    }

    /// The runner is off until it can run jobs: no `job.v1`, every submit refused as off, no jobs anywhere.
    #[test]
    fn the_runner_is_off_until_it_runs_jobs() {
        let r = Runner::new();
        assert!(!r.enabled());
        let a = AgentId::new("agent-1");
        let req = JobRequest {
            argv: vec!["cargo".into(), "test".into()],
            cwd: None,
            class: Class::Test,
            exclusive: false,
            timeout_s: None,
            env: Vec::new(),
            note: String::new(),
        };
        assert_eq!(r.submit(&a, req), Err(SubmitRefused::Off));
        assert!(r.status(&a, None).is_empty() && r.snapshot().is_empty());
        assert_eq!(r.wait(&a, [1; 16], Duration::ZERO), Err(Unknown));
        assert_eq!(r.cancel(By::Owner, [1; 16]), Err(CancelRefused::Unknown));
        assert_eq!(r.tail([1; 16]), None);
        r.on_change(Box::new(|_| {}));
    }
}
