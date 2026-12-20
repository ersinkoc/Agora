//! ADR-0197 section 2 and section 5 step 3: the job runner's interface, as the mesh tools (`job_submit`, `job_status`, `job_wait`,
//! `job_cancel`), the node's events (`JobChanged`, the `job_done` notice) and the owner's commands (`JobCancel`, `JobTailRead`) use it.
//! The queue that decides is [`crate::job_queue`]; running a job and the runner behind this interface are the next slices. Until then
//! [`Runner`] is off: [`Runner::enabled`] is false and every submit is refused [`SubmitRefused::Off`], so the node offers no `job.v1`.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use agora_core::AgentId;
use agora_protocol::v1;

pub use crate::job_queue::{Class, JobId, WaitsFor};

pub mod run;

/// At most this many jobs wait on one node in all, whatever the number of agents (`job.limit`, as an agent's own limit).
pub const MAX_WAITING_NODE: usize = 64;
/// How many ended jobs a node keeps to show (with the waiting and running ones, in [`Runner::snapshot`]).
pub const ENDED_KEPT: usize = 20;
/// A job's time limit when its agent gives none, and the longest one it may give.
pub const DEFAULT_TIMEOUT_S: u32 = 3600;
pub const MAX_TIMEOUT_S: u32 = 7200;
/// A job's command line: at least one word (the program), at most this many.
pub const MAX_ARGV: usize = 64;
/// The longest note an agent gives a job (bytes); the schema's `JobChanged.note`.
pub const MAX_NOTE: usize = 200;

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
        }
    }
}

/// What is told of each change: called after the runner's locks are let go, on the runner's own thread.
pub type OnChange = Box<dyn Fn(&JobView) + Send + Sync>;

/// One node's job runner. Off until the slice that runs jobs: everything below answers as a runner with no jobs.
#[derive(Default)]
pub struct Runner {
    // Kept for the slice that runs jobs, which tells each change through it.
    #[allow(dead_code)]
    on_change: Mutex<Option<OnChange>>,
}

impl Runner {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether this node runs jobs (and so offers `job.v1`).
    pub fn enabled(&self) -> bool {
        false
    }

    /// Takes `req` into the queue for `agent`.
    pub fn submit(&self, agent: &AgentId, req: JobRequest) -> Result<Submitted, SubmitRefused> {
        let _ = (agent, req);
        Err(SubmitRefused::Off)
    }

    /// `agent`'s jobs, or the one asked for; never another agent's.
    pub fn status(&self, agent: &AgentId, job: Option<JobId>) -> Vec<JobView> {
        let _ = (agent, job);
        Vec::new()
    }

    /// Blocks the caller's thread until `agent`'s job `job` has ended (its view) or `timeout` passes (`None`).
    pub fn wait(
        &self,
        agent: &AgentId,
        job: JobId,
        timeout: Duration,
    ) -> Result<Option<JobView>, Unknown> {
        let _ = (agent, job, timeout);
        Err(Unknown)
    }

    /// Ends a waiting or running job.
    pub fn cancel(&self, by: By, job: JobId) -> Result<(), CancelRefused> {
        let _ = (by, job);
        Err(CancelRefused::Unknown)
    }

    /// The job's output tail (at most 4 KiB, redacted) and whether more came before it (`JobTailRead`).
    pub fn tail(&self, job: JobId) -> Option<(String, bool)> {
        let _ = job;
        None
    }

    /// Every waiting and running job and the last [`ENDED_KEPT`] ended ones (`NodeSnapshot.jobs`).
    pub fn snapshot(&self) -> Vec<v1::JobChanged> {
        Vec::new()
    }

    /// Sets what is told of each change (replacing any earlier one).
    pub fn on_change(&self, f: OnChange) {
        *self
            .on_change
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(f);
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
        for (ended, state, exit) in [
            (Ended::Exit(3), v1::JobState::Done, 3),
            (Ended::Exit(-9), v1::JobState::Done, -9),
            (Ended::Cancelled, v1::JobState::Cancelled, 0),
            (Ended::Timeout { limit_s: 60 }, v1::JobState::Ended, 0),
            (Ended::MemoryCap, v1::JobState::Ended, 0),
            (Ended::NodeRestart, v1::JobState::Ended, 0),
            (Ended::AgentGone, v1::JobState::Ended, 0),
            (Ended::Refused("checkout"), v1::JobState::Ended, 0),
        ] {
            j.ended = Some(ended.clone());
            j.ended_ms = Some(30);
            j.memory_peak_bytes = Some(5);
            j.cpu_ms = Some(6);
            let e = v1::JobChanged::from(&j);
            assert_eq!((e.state, e.exit), (state as i32, exit), "{ended:?}");
            assert_eq!((e.ended_ms, e.memory_peak_bytes, e.cpu_ms), (30, 5, 6));
        }
        // A job refused before it started is ended, never waiting.
        j.started_ms = None;
        j.ended = Some(Ended::Refused("start"));
        assert_eq!(j.state(), v1::JobState::Ended);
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
