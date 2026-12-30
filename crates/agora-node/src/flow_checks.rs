//! ADR-0169 decision 4 (t-6004 S4a): running one of an enabled flow's checks on this machine. This is the part after the node took
//! the request (S4b: its policy, the owner's statement it keeps, the step read from the signed TOML, the task's holder and checkout, a
//! run id once, one check per agent); it never sees the request, only the check the signed flow declares and where to run it.
//!
//! - The `argv` alone, no shell, in a folder of the agent's checkout that never leads out of it, through a link either.
//! - A clean environment: `PATH` and `HOME` as the node has them, what the system itself needs ([`agora_platform::system_env`]),
//!   on Windows the few variables programs find their own files by ([`agora_platform::check_env`]) and the flow's own variables.
//!   No input.
//! - The agent's own confinement when the agent is confined; where that cannot be enforced, the check does not run.
//! - A time limit: past it the output is dropped. Exit, timeout and Stop end the check's group or job, and on Linux all in the scope
//!   it runs in. On macOS, and on Linux without a scope, the node also ends descendants it observed and can still identify. A child
//!   reparented before observation may be missed.
//! - All output is read (a full pipe never stops the check), and the last [`KEPT_OUTPUT`] bytes are kept: the declared metric is
//!   read from them, and their last [`MAX_TAIL`] bytes, with the node's known secret values replaced first, are the untrusted tail.

use std::collections::{BTreeMap, VecDeque};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use agora_protocol::{v1, Error, ErrorCode};

/// How much of a check's output is kept (ADR-0169 decision 4: output capped at 64 KiB). Older output is dropped as more comes.
pub const KEPT_OUTPUT: usize = 64 * 1024;
/// The longest tail a result carries (`FlowCheckResult.output_tail`).
pub const MAX_TAIL: usize = 4 * 1024;
/// The longest a check may run (docs/specs/flows.md: `timeout_s` at most 3600).
pub const MAX_TIMEOUT: Duration = Duration::from_secs(3600);

/// How a declared metric is compared (`metric = { after = "...", at_least = N }` or `at_most`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Bound {
    AtLeast(f64),
    AtMost(f64),
}

/// A metric the flow declares: the number that follows the last `after` text in the output, within `bound`.
#[derive(Debug, Clone, PartialEq)]
pub struct Metric {
    pub after: String,
    pub bound: Bound,
}

/// One `check` step as the signed flow declares it (docs/specs/flows.md), already validated by the flow's parser.
#[derive(Debug, Clone, PartialEq)]
pub struct Check {
    /// The program and its arguments: 1 to 64 strings, no shell.
    pub argv: Vec<String>,
    /// Relative to the checkout; never leaves it.
    pub dir: String,
    pub timeout: Duration,
    /// The flow's own variables, added to the clean environment.
    pub env: Vec<(String, String)>,
    pub metric: Option<Metric>,
}

/// Where a check runs: the task holder's checkout, the agent's own confinement when it has one, and the node's `PATH` and `HOME`.
pub struct Place<'a> {
    pub checkout: &'a Path,
    pub sandbox: Option<&'a agora_platform::Sandbox>,
    pub path: Option<std::ffi::OsString>,
    pub home: Option<std::ffi::OsString>,
}

/// A check that ran to its end.
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    /// Exit status 0 or, with a metric, the metric within its bound.
    pub outcome: bool,
    /// The metric as read, when the flow declares one and the output had it.
    pub metric: Option<f64>,
    /// The exit code, or minus the signal that ended it.
    pub exit_status: i32,
    /// At most [`MAX_TAIL`] bytes of the output's end, redacted, without control characters but newlines and tabs. Untrusted text.
    pub tail: String,
}

/// Why a check did not run (`flow.check_refused` `reason`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// The folder is not one of the checkout's (outside it, through a link, or missing).
    Checkout,
    /// The agent is confined and this machine cannot confine the check the same way.
    Confinement,
    /// The program could not be started (not found, not runnable).
    Start,
}

impl Refused {
    pub fn reason(self) -> &'static str {
        match self {
            Refused::Checkout => "checkout",
            Refused::Confinement => "confinement",
            Refused::Start => "start",
        }
    }
}

/// ADR-0169 Amendment E decision 6: the reason of a check's refusal; `None` for any other.
pub(crate) fn why_refused(e: &Error) -> Option<&str> {
    if e.code != ErrorCode::FlowCheckRefused {
        return None;
    }
    e.params.iter().find_map(|(k, v)| match v {
        agora_protocol::ParamValue::Str(s) if k == "reason" => Some(s.as_str()),
        _ => None,
    })
}

/// How a check ended.
#[derive(Debug, Clone, PartialEq)]
pub enum Ended {
    Ran(Outcome),
    Refused(Refused),
    /// Past its time limit; ended, its output dropped (`flow.check_timeout` `limit_s`).
    Timeout {
        limit_s: u64,
    },
    /// Ended because its flow was stopped, replaced or expired; nothing is answered.
    Stopped,
}

/// The folder a check runs in: `dir` below the checkout, both with their links resolved, and still inside the checkout.
pub fn folder(checkout: &Path, dir: &str) -> Result<PathBuf, Refused> {
    let rel = Path::new(dir);
    if rel.is_absolute() || rel.has_root() {
        return Err(Refused::Checkout);
    }
    let root = checkout.canonicalize().map_err(|_| Refused::Checkout)?;
    let at = root
        .join(rel)
        .canonicalize()
        .map_err(|_| Refused::Checkout)?;
    // Compared as the system compares names (on Windows a verbatim and a plain spelling of one folder are the same).
    if !agora_platform::path_within(&at, &root) || !at.is_dir() {
        return Err(Refused::Checkout);
    }
    Ok(at)
}

/// The number that follows the last `after` in `output`, after spaces and tabs: an optional sign, digits, and an optional fraction.
/// `None` when `after` is empty or not there, or no such number follows it.
pub fn read_metric(output: &[u8], after: &str) -> Option<f64> {
    let needle = after.as_bytes();
    if needle.is_empty() || needle.len() > output.len() {
        return None;
    }
    let at = output.windows(needle.len()).rposition(|w| w == needle)? + needle.len();
    let rest = &output[at..];
    let start = rest.iter().position(|b| *b != b' ' && *b != b'\t')?;
    let rest = &rest[start..];
    let mut end = usize::from(matches!(rest.first(), Some(b'+' | b'-')));
    let digits = |from: usize| {
        rest[from..]
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .count()
    };
    let whole = digits(end);
    if whole == 0 {
        return None;
    }
    end += whole;
    if rest.get(end) == Some(&b'.') {
        let frac = digits(end + 1);
        if frac > 0 {
            end += 1 + frac;
        }
    }
    let text = std::str::from_utf8(&rest[..end]).ok()?;
    text.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// Whether `value` is within `bound`.
pub fn within(value: f64, bound: Bound) -> bool {
    match bound {
        Bound::AtLeast(b) => value >= b,
        Bound::AtMost(b) => value <= b,
    }
}

/// The tail of what was kept: redacted as a whole first (so a secret that straddles the cut is never half shown), control characters
/// dropped but newlines and tabs, then at most [`MAX_TAIL`] bytes of its end, starting on a character.
pub fn tail(kept: &[u8], redact: &dyn Fn(&str) -> String) -> String {
    let text = redact(&String::from_utf8_lossy(kept));
    let clean: String = text
        .chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .collect();
    let from = clean.ceil_char_boundary(clean.len().saturating_sub(MAX_TAIL));
    clean[from..].to_string()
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

/// The start for `check` in `dir`: its words, a clean environment, its output and error piped, bound to this node; confined as the
/// agent is when `place.sandbox` says so. Its input is a pipe [`run`] closes at once (no input).
fn start(check: &Check, place: &Place, dir: &Path) -> Result<agora_platform::PipedStart, Refused> {
    let (program, args) = check.argv.split_first().ok_or(Refused::Start)?;
    let mut env: Vec<(std::ffi::OsString, std::ffi::OsString)> = Vec::new();
    env.extend(
        agora_platform::system_env()
            .into_iter()
            .map(|(k, v)| (k.into(), v.into())),
    );
    env.extend(
        agora_platform::check_env(place.sandbox.is_some())
            .into_iter()
            .map(|(k, v)| (k.into(), v)),
    );
    if let Some(p) = &place.path {
        env.push(("PATH".into(), p.clone()));
    }
    if let Some(h) = &place.home {
        env.push(("HOME".into(), h.clone()));
    }
    env.extend(check.env.iter().map(|(k, v)| (k.into(), v.into())));
    Ok(agora_platform::PipedStart {
        program: program.into(),
        args: args.iter().map(Into::into).collect(),
        env,
        cwd: Some(dir.to_path_buf()),
        sandbox: place.sandbox.cloned(),
        pass: None,
        pipe_stderr: true,
        // t-10418: the check and what it started end when this node ends, however it ends (a stop, a kill, a crash): a node that
        // has no clean-up of its own never leaves a check's shell running on unwatched. t-10811: on Linux the start step binds it, so
        // the node forks nothing for it (a fork here held every descriptor of the node for 15 ms at the median, measured on gmktec);
        // elsewhere the fork path does, as before. `run` starts and waits on the same thread: the parent-death signal follows the
        // starting thread, so it must live as long as the check does.
        end_with_parent: true,
        background: false,
        // t-15710: a scope of its own where the user's manager gives one, so what leaves its process group is found at its end.
        scope: agora_platform::flow_check_scope(),
        memory_max: None,
    })
}

/// Runs `check` at `place` until it ends, its time limit passes or `stop` is set; `redact` replaces the node's known secret values.
/// Blocks: the caller runs it on a thread of its own.
pub fn run(
    check: &Check,
    place: &Place,
    redact: &dyn Fn(&str) -> String,
    stop: &AtomicBool,
) -> Ended {
    run_timed(check, place, redact, stop, &agora_platform::awake)
}

/// [`run`], with its time limit measured on `awake` (t-14364: time asleep is not time worked, so on Windows, where `Instant` counts a
/// sleep, a check is not ended at the wake as having run out of time). A test gives it a clock of its own.
fn run_timed(
    check: &Check,
    place: &Place,
    redact: &dyn Fn(&str) -> String,
    stop: &AtomicBool,
    awake: &dyn Fn() -> Duration,
) -> Ended {
    let dir = match folder(place.checkout, &check.dir) {
        Ok(d) => d,
        Err(r) => return Ended::Refused(r),
    };
    let mut piped = match start(check, place, &dir) {
        Ok(c) => c,
        Err(r) => return Ended::Refused(r),
    };
    let mut started = agora_platform::start_piped_tree(&piped);
    // No scope after all: nothing of the check ran, and it runs without one, as on a machine that has none.
    if let Err(e) = &started {
        if agora_platform::scope_not_made(e) {
            crate::log_line!("flow check scope not made: {e}");
            agora_platform::recheck_confined_job_scopes();
            piped.scope = None;
            started = agora_platform::start_piped_tree(&piped);
        }
    }
    let (mut child, tree) = match started {
        Ok(started) => started,
        // Where the agent's confinement cannot be put on the check (`confine_command`'s refusal), it does not run (fails closed).
        Err(e) if piped.sandbox.is_some() && e.kind() == std::io::ErrorKind::Unsupported => {
            return Ended::Refused(Refused::Confinement)
        }
        Err(_) => return Ended::Refused(Refused::Start),
    };
    // No input: the check reads the end at once.
    drop(child.stdin.take());
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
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
            .name("agora-flow-check-out".into())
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
    let mut kept = Kept {
        buf: Vec::new(),
        cap: KEPT_OUTPUT,
    };
    let limit = check.timeout.min(MAX_TIMEOUT);
    let began = awake();
    let mut children = agora_platform::CheckChildren::new(&child);
    let mut next_look = Duration::from_millis(500);
    let status = loop {
        while let Ok(chunk) = rx.try_recv() {
            kept.push(&chunk);
        }
        if stop.load(Ordering::SeqCst) {
            break Err(Ended::Stopped);
        }
        match agora_platform::try_wait_tree(&mut child, &tree) {
            Ok(Some(s)) => break Ok(s),
            Ok(None) => {
                let elapsed = awake().saturating_sub(began);
                if elapsed >= limit {
                    break Err(Ended::Timeout {
                        limit_s: limit.as_secs(),
                    });
                }
                if elapsed >= next_look {
                    children.observe();
                    next_look = elapsed.saturating_add(Duration::from_secs(2));
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(_) => break Err(Ended::Refused(Refused::Start)),
        }
    };
    // After a normal exit the root is gone, but known children may have started
    // more of their own. Otherwise read the tree before ending the group.
    children.observe();
    if status.is_err() {
        agora_platform::kill_tree(&mut child, &tree);
    }
    children.end();
    let status = match status {
        Ok(s) => s,
        Err(ended) => return ended,
    };
    // What the readers still hold comes for a moment, never waiting on a pipe something the check started may keep open.
    let until = Instant::now() + Duration::from_millis(500);
    while let Ok(chunk) = rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
        kept.push(&chunk);
    }
    let exit_status = status
        .code()
        .or_else(|| agora_platform::exit_signal(&status).map(|s| -s))
        .unwrap_or(-1);
    let output = kept.last();
    let (outcome, metric) = match &check.metric {
        Some(m) => {
            let value = read_metric(output, &m.after);
            (value.is_some_and(|v| within(v, m.bound)), value)
        }
        None => (status.success(), None),
    };
    Ended::Ran(Outcome {
        outcome,
        metric,
        exit_status,
        tail: tail(output, redact),
    })
}

/// Where the task's holder runs a check (S4b): its checkout and, when it runs confined, its confinement.
pub struct Holder {
    pub checkout: PathBuf,
    pub sandbox: Option<agora_platform::Sandbox>,
    /// The Git file of the confinement's profile, removed when the check's thread ends.
    pub git_file: Option<crate::gitconfig::LaunchFile>,
    /// ADR-0169 Amendment E: the run the agent runs, which this was judged for. The holder is asked again right before the check starts,
    /// and another run then is refused. `None`, a run that cannot be told from another, is refused too.
    pub run: Option<[u8; 16]>,
}

/// The flow in force for a project of a hash (ADR-0169 Amendment D: one of several): (team version, the owner's statement).
pub type InForce = Box<dyn Fn(&str, &[u8]) -> Option<(u64, v1::FlowStatement)> + Send + Sync>;
/// Whether the owner's device still vouches for a kept statement at a time.
pub type Vouched = Box<dyn Fn(&v1::FlowStatement, u64) -> Result<(), Error> + Send + Sync>;
/// The task's holder: (agent, project, task, the check's flow by its hash), or the reason it is not one (`checkout`, `confinement`).
/// ADR-0169 Amendment K: the flow, since an agent's own report of a card counts only when the check's very flow binds it.
pub type HolderOf =
    Box<dyn Fn(&str, &str, &str, &[u8]) -> Result<Holder, &'static str> + Send + Sync>;
/// Whether the task's holder still holds it: (agent, project, task, the check's flow by its hash).
pub type HoldsOf = Box<dyn Fn(&str, &str, &str, &[u8]) -> bool + Send + Sync>;
/// Spends a run id until a time: its refusal when it was spent before (`replayed`) or cannot be kept (`node.resource_limit`).
pub type Spend = Box<dyn Fn(&[u8], u64) -> Result<(), Error> + Send + Sync>;

/// The policy word while the machine's `flow` policy has read as off only for a moment (t-15677): a check waits for a sure one.
pub(crate) const UNSURE: &str = "unsure";
/// How often it is asked again, and at most how many times (longer than the policy takes to settle).
const SURE_EVERY: Duration = Duration::from_millis(100);
const SURE_LOOKS: u32 = 100;

/// What [`FlowChecks`] reads, each when a request comes (so a policy edited or a flow stopped since is seen at once). Given by the
/// node when it starts the service; none of them waits on the hub.
pub struct Sources {
    /// This machine's `flow` policy word: `off`, `give` or `give_and_check`, or [`UNSURE`].
    pub policy: Box<dyn Fn() -> &'static str + Send + Sync>,
    /// The flow in force on this node for a project: the team version it was kept at and the owner's statement, as the node took it
    /// while it was fresh (`None`: none in force, or stopped, spent or expired).
    pub in_force: InForce,
    /// The owner's device still vouches for a kept statement now (no issue window, no renewal; `grants::flow_statement_vouched`).
    pub vouched: Vouched,
    /// The task's holder on this machine: `agent_id` a running agent of `project_id` here holding `task_id` (or having reported it, with
    /// no decision yet), with the confinement its own launch got (`confinement` when that is not known or cannot be built now).
    pub holder: HolderOf,
    /// Whether that holder still holds the task now (the same look as `holder`, without building a confinement): asked again every
    /// [`HOLDS_EVERY`] while its check runs. A check whose holder stopped holding the task (its run changed, its pin was cleared or
    /// went stale, it ended) is ended with no answer, as a stopped flow's is: the check belonged to that run of that agent.
    pub holds: HoldsOf,
    /// Spends a run id once, kept until `until_ms` across a restart.
    pub spend: Spend,
    /// Replaces the node's known secret values.
    pub redact: Box<dyn Fn(&str) -> String + Send + Sync>,
    pub path: Option<std::ffi::OsString>,
    pub home: Option<std::ffi::OsString>,
}

/// A check that runs: whose, and how to end it.
struct Running {
    project_id: String,
    flow_sha256: Vec<u8>,
    task_id: String,
    /// ADR-0191: the writer's run id, so its `FlowCheckEnd` ends exactly this check.
    run_id: Vec<u8>,
    stop: Arc<AtomicBool>,
}

/// The answer to one check, called once on the check's own thread, never for a stopped one.
pub type Done = Box<dyn FnOnce(Result<v1::FlowCheckResult, Error>) + Send>;

/// A flow of a project: its folded id and the flow's hash.
type FlowOf = (String, Vec<u8>);

/// ADR-0169 decision 4 (t-6004 S4b): the node's flow checks. `start` takes a writer's `FlowCheckRun` (its own broker's, or the hub's for
/// a shared project) and runs the check on a thread of its own; `end` ends a flow's checks when it is stopped, replaced or expires.
pub struct FlowChecks {
    sources: Arc<Sources>,
    running: Arc<Mutex<BTreeMap<String, Running>>>,
    /// When each flow's checks started in the last hour, by project and flow (ADR-0169 Amendment D: each flow counts against its own
    /// allowance), taken under `running`'s lock, after it.
    started: Mutex<BTreeMap<FlowOf, VecDeque<u64>>>,
    /// F2640: the ends so far, counted under `running`'s lock (taken after it, or alone), so a check taken after an end of its flow
    /// that came since its read of the flow in force is refused. The flow in force cannot be read again under `running`'s lock: a
    /// node's runner ends a flow's checks while it holds the board that read takes.
    ends: Mutex<Ends>,
    now: fn() -> u64,
}

/// How many times checks were ended: every one (`end_all`), and per flow (project, `flow_sha256`) and task (`None`: all its tasks).
#[derive(Default)]
struct Ends {
    all: u64,
    flows: BTreeMap<(String, Vec<u8>, Option<String>), u64>,
    /// ADR-0191: the run ids the writer ended (project folded, flow, run id), the latest [`ENDED_RUNS`]: a check of one that is taken
    /// after its end (the two requests are answered on threads of their own) is refused, so an end is never overtaken by its start.
    runs: VecDeque<(String, Vec<u8>, Vec<u8>)>,
}

/// ADR-0191: how many ended run ids are kept. A writer ends a check it asked for moments before; far more than are ever in flight.
const ENDED_RUNS: usize = 256;

impl Ends {
    /// The ends a check of `task_id` of that flow is ended by, so far. ADR-0189: kept by the project's folded id, so an end named
    /// under a former id of the project ends its checks too.
    fn of(&self, project_id: &str, flow_sha256: &[u8], task_id: &str) -> [u64; 3] {
        let project = agora_core::fold_project_id(project_id);
        let count = |task: Option<&str>| {
            self.flows
                .get(&(
                    project.to_string(),
                    flow_sha256.to_vec(),
                    task.map(str::to_string),
                ))
                .copied()
                .unwrap_or(0)
        };
        [self.all, count(None), count(Some(task_id))]
    }
}

/// How often a running check's holder is asked whether it still holds the task ([`Sources::holds`]).
const HOLDS_EVERY: Duration = Duration::from_millis(200);
/// t-15866: how often the statement that gives a running check more time than the one it began under is vouched for again.
const VOUCHED_AGAIN: Duration = Duration::from_secs(1);
/// How many looks in a row must say it does not before the check is ended (a run turning over or a state flipping for a moment is not
/// the holder letting go): 3 looks, 600 ms. Any look that says it does starts the count again.
const HOLDS_MISSES: u32 = 3;

/// Why the holder watcher stopped a running check (t-15906): written under one lock with `stop.swap(true)` so the check thread never
/// sees `stop` before the reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WatchStop {
    Policy(&'static str),
    LetGo,
}

/// Records `reason` as the watcher's stop cause while holding `why` across `stop.swap(true)` (t-15906).
fn stop_by_watch(stop: &AtomicBool, why: &Mutex<Option<WatchStop>>, reason: WatchStop) {
    let mut slot = why.lock().unwrap_or_else(|e| e.into_inner());
    if !stop.swap(true, Ordering::SeqCst) {
        *slot = Some(reason);
    }
}

/// Ends with the check's thread, also when it panics: the watcher of its holder then stops.
struct Finished(Arc<AtomicBool>);

impl Drop for Finished {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// t-15677: the `reason` of a check that began and has no outcome, though nobody ended it: the agent stopped holding the task (it
/// restarted or ended, the card was moved), or the check's thread failed. Never a pass. The writer that waits is told, so its run does
/// not wait for good; a check its own writer ended is still answered nothing.
pub(crate) const LOST: &str = "lost";

/// Whether a check's answer says that it was lost while it ran ([`LOST`]).
pub(crate) fn is_lost(e: &Error) -> bool {
    e.code == ErrorCode::FlowCheckRefused
        && matches!(e.params.get("reason"), Some(agora_protocol::ParamValue::Str(s)) if s == LOST)
}

/// A check's answer, given once: dropped without one (its thread panicked) it says [`LOST`].
struct Answer(Option<Done>);

impl Answer {
    fn give(mut self, result: Result<v1::FlowCheckResult, Error>) {
        if let Some(done) = self.0.take() {
            done(result);
        }
    }

    /// The writer ended the check itself: nothing to say.
    fn say_nothing(mut self) {
        self.0 = None;
    }
}

impl Drop for Answer {
    fn drop(&mut self) {
        if let Some(done) = self.0.take() {
            done(Err(refused(LOST)));
        }
    }
}

/// The default and the most of a statement's `checks_per_hour` (protocol.md "Flows").
const CHECKS_PER_HOUR: u32 = 20;
const MAX_CHECKS_PER_HOUR: u32 = 120;
const HOUR_MS: u64 = 3_600_000;

/// Takes an agent's check off the running ones when its thread ends, also when it panics, so the agent is never left `busy`.
struct Leave {
    running: Arc<Mutex<BTreeMap<String, Running>>>,
    agent: String,
}

impl Drop for Leave {
    fn drop(&mut self) {
        self.running
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.agent);
    }
}

pub(crate) fn refused(reason: &str) -> Error {
    Error::new(ErrorCode::FlowCheckRefused).with("reason", reason)
}

impl FlowChecks {
    pub fn new(sources: Sources, now: fn() -> u64) -> Self {
        Self {
            sources: Arc::new(sources),
            running: Arc::new(Mutex::new(BTreeMap::new())),
            started: Mutex::new(BTreeMap::new()),
            ends: Mutex::new(Ends::default()),
            now,
        }
    }

    /// Takes the request, or refuses it at once: this machine's policy (`flow.policy_off`), the request's shape, the flow in force here
    /// being exactly the statement the request carries, so its flow and the team version it was enabled at (`flow.stale_version`; none
    /// in force: `flow.not_enabled`), not expired by this machine's clock, the owner's device still vouching for it and its flow hashing
    /// to its version (`signature`), a `check` step of that id in the signed TOML (`step`), the task's holder here (`checkout`), no other
    /// check of that agent (`busy`), the statement's checks per hour for the project not spent on this machine (`flow.budget_spent`
    /// `limit` `checks`: the writer counts them too, but a node does not take the writer's word for it), and the run id new (`replayed`). The
    /// check then runs on its own thread and `done` gets its answer.
    pub fn start(&self, req: &v1::FlowCheckRun, done: Done) -> Result<(), Error> {
        self.start_since(req, self.ends_of(req), done)
    }

    /// Whether a check of `agent` runs now: another of its checks would be refused as `busy`.
    pub(crate) fn agent_busy(&self, agent: &str) -> bool {
        self.running
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(agent)
    }

    /// Stands in for another check of `agent` that runs (`on`), or ends it.
    #[cfg(test)]
    pub(crate) fn occupy_for_test(&self, agent: &str, on: bool) {
        let mut running = self.running.lock().unwrap_or_else(|e| e.into_inner());
        if on {
            let other = Running {
                project_id: "other".into(),
                flow_sha256: vec![0; 32],
                task_id: "t-0".into(),
                run_id: vec![0; 16],
                stop: Arc::new(AtomicBool::new(false)),
            };
            running.insert(agent.into(), other);
        } else {
            running.remove(agent);
        }
    }

    /// [`Self::start`], for a writer that read [`Self::ends_of`] before it wrote the check as sent: a Stop between that commit and this
    /// call refuses the check (t-15677).
    pub(crate) fn start_since(
        &self,
        req: &v1::FlowCheckRun,
        ends_before: [u64; 3],
        done: Done,
    ) -> Result<(), Error> {
        let src = &self.sources;
        // Asked with no lock held; an end or a Stop that comes meanwhile is seen below.
        let mut policy = (src.policy)();
        for _ in 0..SURE_LOOKS {
            if policy != UNSURE {
                break;
            }
            std::thread::sleep(SURE_EVERY);
            policy = (src.policy)();
        }
        if policy == UNSURE {
            policy = "off";
        }
        if policy != "give_and_check" {
            return Err(Error::new(ErrorCode::FlowPolicyOff).with("policy", policy));
        }
        if req.run_id.len() != 16 || req.flow_sha256.len() != 32 || req.statement.is_none() {
            return Err(
                Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "flow_check_run")
            );
        }
        let now = (self.now)();
        // F2640: the stoppers drop the flow, then end its checks; an end since `ends_before` is seen when the check is taken below.
        let Some((_, kept)) = (src.in_force)(&req.project_id, &req.flow_sha256) else {
            return Err(
                Error::new(ErrorCode::FlowNotEnabled).with("project_id", req.project_id.as_str())
            );
        };
        let wire = req.statement.as_ref().map(prost::Message::encode_to_vec);
        // ADR-0189 (A): a flow the owner signed under a former id of the project (a repository that moved) is the project's.
        if !agora_core::same_project(&kept.project_id, &req.project_id)
            || kept.flow_sha256 != req.flow_sha256
            || wire.as_deref() != Some(prost::Message::encode_to_vec(&kept).as_slice())
        {
            return Err(Error::new(ErrorCode::FlowStaleVersion));
        }
        if kept.expires_at_ms <= now {
            return Err(refused("expired"));
        }
        let hash = ring::digest::digest(&ring::digest::SHA256, &kept.flow);
        if hash.as_ref() != kept.flow_sha256.as_slice() || (src.vouched)(&kept, now).is_err() {
            return Err(refused("signature"));
        }
        let check = agora_core::flow::parse(&kept.flow)
            .ok()
            .and_then(|f| f.check(&req.step_id).cloned())
            .ok_or_else(|| refused("step"))?;
        let holder = (src.holder)(
            &req.agent_id,
            &req.project_id,
            &req.task_id,
            &req.flow_sha256,
        )
        .map_err(refused)?;
        let stop = Arc::new(AtomicBool::new(false));
        {
            let mut running = self.running.lock().unwrap_or_else(|e| e.into_inner());
            if running.contains_key(&req.agent_id) {
                return Err(refused("busy"));
            }
            // ADR-0191: the writer ended this run before its check was taken here: its run id is spent.
            if self.run_was_ended(req) {
                return Err(refused("replayed"));
            }
            // F2640: its flow was stopped or replaced (its checks ended) after the read above: as if it had not been in force then.
            if self.ends_of(req) != ends_before {
                return Err(Error::new(ErrorCode::FlowNotEnabled)
                    .with("project_id", req.project_id.as_str()));
            }
            let limit = match kept.budget.as_ref().map_or(0, |b| b.checks_per_hour) {
                0 => CHECKS_PER_HOUR,
                n => n.min(MAX_CHECKS_PER_HOUR),
            };
            let mut started = self.started.lock().unwrap_or_else(|e| e.into_inner());
            started.retain(|_, times| {
                while times
                    .front()
                    .is_some_and(|t| t.saturating_add(HOUR_MS) <= now)
                {
                    times.pop_front();
                }
                !times.is_empty()
            });
            let times = started
                .entry((
                    agora_core::fold_project_id(&req.project_id).into_owned(),
                    req.flow_sha256.clone(),
                ))
                .or_default();
            if times.len() >= limit as usize {
                return Err(Error::new(ErrorCode::FlowBudgetSpent).with("limit", "checks"));
            }
            // Spent only once everything else passed, so a refused request leaves its run id for a corrected one.
            (src.spend)(&req.run_id, kept.expires_at_ms)?;
            times.push_back(now);
            running.insert(
                req.agent_id.clone(),
                Running {
                    project_id: req.project_id.clone(),
                    flow_sha256: req.flow_sha256.clone(),
                    task_id: req.task_id.clone(),
                    run_id: req.run_id.clone(),
                    stop: stop.clone(),
                },
            );
        }
        let (sources, running) = (self.sources.clone(), self.running.clone());
        let (agent, run_id) = (req.agent_id.clone(), req.run_id.clone());
        let (project, task) = (req.project_id.clone(), req.task_id.clone());
        let flow = req.flow_sha256.clone();
        let clock = self.now;
        let (flow_project, flow_sha256) = (req.project_id.clone(), req.flow_sha256.clone());
        let started = std::thread::Builder::new()
            .name("agora-flow-check".into())
            .spawn(move || {
                let answer = Answer(Some(done));
                let finished = Finished(Arc::new(AtomicBool::new(false)));
                let stopped_why = Arc::new(Mutex::new(None::<WatchStop>));
                {
                    // The holder asked again while the check runs (t-10412): the hub pauses a run whose pin went stale and says nothing
                    // to this machine, and a restarted agent is a new run, so the check ends here, said as lost (t-15677): a run that
                    // no longer waits for it drops that word.
                    let (sources, stop, over) = (sources.clone(), stop.clone(), finished.0.clone());
                    let stopped_why = stopped_why.clone();
                    let (agent, project, task) = (agent.clone(), project.clone(), task.clone());
                    let flow = flow.clone();
                    // A watcher that cannot start leaves the check as it was before: it runs to its end or its limit.
                    let _ = std::thread::Builder::new()
                        .name("agora-flow-check-holder".into())
                        .spawn(move || {
                            let mut misses = 0;
                            let (mut said, mut ends_at) = (None, kept.expires_at_ms);
                            let mut asked = Instant::now();
                            loop {
                                std::thread::sleep(HOLDS_EVERY);
                                if over.load(Ordering::SeqCst) {
                                    break;
                                }
                                // t-15678: past the statement's end by this machine's own clock, whatever the hub says or cannot say:
                                // the owner allowed no more than that. Its run has expired, so nothing is answered. t-15866: the end is
                                // the one the owner signed last for this very flow; one not vouched for here gives no more time.
                                let now_signed = (sources.in_force)(&flow_project, &flow_sha256)
                                    .map(|(_, s)| s)
                                    .filter(|s| {
                                        agora_core::same_project(&s.project_id, &flow_project)
                                            && s.flow_sha256 == flow_sha256
                                    });
                                // More time holds only while its signer is trusted: past the first end that is asked again and again.
                                if let Some(s) = now_signed.filter(|s| *s != kept) {
                                    let again = clock() >= kept.expires_at_ms
                                        && asked.elapsed() >= VOUCHED_AGAIN;
                                    if again || said.as_ref() != Some(&s) {
                                        asked = Instant::now();
                                        if (sources.vouched)(&s, clock()).is_ok() {
                                            ends_at = s.expires_at_ms;
                                            said = Some(s);
                                        } else {
                                            let most = kept.expires_at_ms.min(s.expires_at_ms);
                                            ends_at = ends_at.min(most);
                                            said = None;
                                        }
                                    }
                                }
                                if clock() >= ends_at {
                                    stop.store(true, Ordering::SeqCst);
                                    break;
                                }
                                // And once this machine no longer runs checks (its policy, sure of it), on a shared board too: the
                                // person here has the narrower word. Said as the refusal it is, so the writer does not wait.
                                let policy = (sources.policy)();
                                if policy != "give_and_check" && policy != UNSURE {
                                    stop_by_watch(&stop, &stopped_why, WatchStop::Policy(policy));
                                    break;
                                }
                                misses = if (sources.holds)(&agent, &project, &task, &flow) {
                                    0
                                } else {
                                    misses + 1
                                };
                                if misses >= HOLDS_MISSES {
                                    // Its writer's own end, already asked for, stays the reason.
                                    stop_by_watch(&stop, &stopped_why, WatchStop::LetGo);
                                    break;
                                }
                            }
                        });
                }
                // Amendment E: the holder is judged once more right before the start, and the check starts with that answer, never the
                // one from when the request came: the owner may have tightened the confinement in between. Another run of the agent
                // than the one the request was taken for gets no check, nor does a run with no id, which cannot be told from another. No
                // lock is held over the start itself: it would hold every terminal of this node while a process starts, and a restart
                // right after the start is no different.
                let leave = Leave {
                    running,
                    agent: agent.clone(),
                };
                let ended = match (sources.holder)(&agent, &project, &task, &flow) {
                    // Its flow was stopped or replaced meanwhile: nothing is answered.
                    _ if stop.load(Ordering::SeqCst) => Ended::Stopped,
                    Ok(now) if now.run.is_some() && now.run == holder.run => {
                        let place = Place {
                            checkout: &now.checkout,
                            sandbox: now.sandbox.as_ref(),
                            path: sources.path.clone(),
                            home: sources.home.clone(),
                        };
                        run(&of_step(&check), &place, &*sources.redact, &stop)
                    }
                    Err("checkout") => Ended::Refused(Refused::Checkout),
                    Ok(_) | Err(_) => Ended::Refused(Refused::Confinement),
                };
                drop(finished);
                drop(leave);
                let stopped_why = *stopped_why.lock().unwrap_or_else(|e| e.into_inner());
                match (ended, stopped_why) {
                    (Ended::Stopped, Some(WatchStop::Policy(policy))) => {
                        answer.give(Err(
                            Error::new(ErrorCode::FlowPolicyOff).with("policy", policy)
                        ));
                    }
                    // Dropped with its answer in it, which then says it was lost.
                    (Ended::Stopped, Some(WatchStop::LetGo)) => drop(answer),
                    (Ended::Ran(o), _) => answer.give(Ok(v1::FlowCheckResult {
                        run_id,
                        outcome: o.outcome,
                        has_metric: o.metric.is_some(),
                        metric: o.metric.unwrap_or_default(),
                        exit_status: o.exit_status,
                        output_tail: o.tail,
                    })),
                    (Ended::Refused(r), _) => answer.give(Err(refused(r.reason()))),
                    (Ended::Timeout { limit_s }, _) => answer
                        .give(Err(Error::new(ErrorCode::FlowCheckTimeout)
                            .with("limit_s", i64::try_from(limit_s).unwrap_or(i64::MAX)))),
                    (Ended::Stopped, None) => answer.say_nothing(),
                }
            });
        if started.is_err() {
            self.running
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&req.agent_id);
            return Err(refused("start"));
        }
        Ok(())
    }

    /// Ends the running checks of a flow (one task's with `task_id`): stopped, replaced or expired. They answer nothing. ADR-0189: an
    /// end that names the project under a former id (a repository that moved) ends them too, failing toward stopping.
    pub fn end(&self, project_id: &str, flow_sha256: &[u8], task_id: Option<&str>) {
        let running = self.running.lock().unwrap_or_else(|e| e.into_inner());
        *self
            .ends
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .flows
            .entry((
                agora_core::fold_project_id(project_id).into_owned(),
                flow_sha256.to_vec(),
                task_id.map(str::to_string),
            ))
            .or_default() += 1;
        for r in running.values() {
            if agora_core::same_project(&r.project_id, project_id)
                && r.flow_sha256 == flow_sha256
                && task_id.is_none_or(|t| t == r.task_id)
            {
                r.stop.store(true, Ordering::SeqCst);
            }
        }
    }

    /// ADR-0191: the writer no longer waits for the check it asked for with `run_id` (its run paused, was stopped or replaced, or the
    /// check was counted lost): ends exactly that check, if it runs here for that project and flow, with no answer, so it is never a
    /// pass. Taken only under this machine's policy (`flow = give_and_check`, else `flow.policy_off`); an unknown or finished run id is
    /// a no-op, and one ended before its check is taken refuses that check. Says whether a check was running.
    pub fn end_run(
        &self,
        project_id: &str,
        flow_sha256: &[u8],
        run_id: &[u8],
    ) -> Result<bool, Error> {
        let policy = (self.sources.policy)();
        // While it is unsure an end still ends the check: that only narrows.
        if policy != "give_and_check" && policy != UNSURE {
            return Err(Error::new(ErrorCode::FlowPolicyOff).with("policy", policy));
        }
        if run_id.len() != 16 || flow_sha256.len() != 32 {
            return Err(
                Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "flow_check_end")
            );
        }
        let running = self.running.lock().unwrap_or_else(|e| e.into_inner());
        {
            let mut ends = self.ends.lock().unwrap_or_else(|e| e.into_inner());
            if ends.runs.len() >= ENDED_RUNS {
                ends.runs.pop_front();
            }
            ends.runs.push_back((
                agora_core::fold_project_id(project_id).into_owned(),
                flow_sha256.to_vec(),
                run_id.to_vec(),
            ));
        }
        let mut ended = false;
        for r in running.values() {
            if agora_core::same_project(&r.project_id, project_id)
                && r.flow_sha256 == flow_sha256
                && r.run_id == run_id
            {
                r.stop.store(true, Ordering::SeqCst);
                ended = true;
            }
        }
        Ok(ended)
    }

    /// ADR-0191: whether the writer ended `req`'s run already.
    fn run_was_ended(&self, req: &v1::FlowCheckRun) -> bool {
        let project = agora_core::fold_project_id(&req.project_id);
        self.ends
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .runs
            .iter()
            .any(|(p, f, r)| *p == project && *f == req.flow_sha256 && *r == req.run_id)
    }

    /// Ends every running check (the node stops). They answer nothing.
    pub fn end_all(&self) {
        let running = self.running.lock().unwrap_or_else(|e| e.into_inner());
        self.ends.lock().unwrap_or_else(|e| e.into_inner()).all += 1;
        for r in running.values() {
            r.stop.store(true, Ordering::SeqCst);
        }
    }

    /// F2640: the ends that would end `req`'s check, so far.
    pub(crate) fn ends_of(&self, req: &v1::FlowCheckRun) -> [u64; 3] {
        self.ends.lock().unwrap_or_else(|e| e.into_inner()).of(
            &req.project_id,
            &req.flow_sha256,
            &req.task_id,
        )
    }

    /// How many checks run now (for a test or a status line).
    pub fn running(&self) -> usize {
        self.running.lock().unwrap_or_else(|e| e.into_inner()).len()
    }
}

/// A signed `check` step as [`run`] takes it.
fn of_step(c: &agora_core::flow::Check) -> Check {
    use agora_core::flow::Bound as B;
    Check {
        argv: c.argv.clone(),
        dir: c.dir.clone(),
        timeout: Duration::from_secs(u64::from(c.timeout_s)),
        env: c.env.clone(),
        metric: c.metric.as_ref().map(|m| Metric {
            after: m.after.clone(),
            bound: match m.bound {
                B::AtLeast(v) => Bound::AtLeast(v),
                B::AtMost(v) => Bound::AtMost(v),
            },
        }),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::ffi::OsStr;
    use std::ops::Deref;

    fn plain(s: &str) -> String {
        s.to_string()
    }

    struct TempDir(PathBuf);

    impl Deref for TempDir {
        type Target = PathBuf;

        fn deref(&self) -> &PathBuf {
            &self.0
        }
    }

    impl AsRef<Path> for TempDir {
        fn as_ref(&self) -> &Path {
            &self.0
        }
    }

    impl AsRef<OsStr> for TempDir {
        fn as_ref(&self) -> &OsStr {
            self.0.as_os_str()
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn temp(tag: &str) -> TempDir {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let d = std::env::temp_dir().join(format!(
            "agora-flow-check-{tag}-{}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir(&d).unwrap();
        std::fs::create_dir(d.join("sub")).unwrap();
        TempDir(d)
    }

    #[test]
    fn a_checks_folder_stays_inside_the_checkout() {
        let d = temp("folder");
        let root = d.canonicalize().unwrap();
        assert_eq!(folder(&d, ".").unwrap(), root);
        assert_eq!(folder(&d, "sub").unwrap(), root.join("sub"));
        assert_eq!(folder(&d, "sub/..").unwrap(), root);
        assert_eq!(folder(&d, ".."), Err(Refused::Checkout));
        assert_eq!(folder(&d, "sub/../.."), Err(Refused::Checkout));
        assert_eq!(folder(&d, "missing"), Err(Refused::Checkout));
        let abs = std::env::temp_dir().display().to_string();
        assert_eq!(folder(&d, &abs), Err(Refused::Checkout));
        std::fs::write(d.join("file"), b"x").unwrap();
        assert_eq!(
            folder(&d, "file"),
            Err(Refused::Checkout),
            "a file is no folder"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_out_of_the_checkout_is_refused() {
        let d = temp("link");
        let outside = temp("link-outside");
        std::os::unix::fs::symlink(&outside, d.join("out")).unwrap();
        std::os::unix::fs::symlink(d.join("sub"), d.join("in")).unwrap();
        assert_eq!(folder(&d, "out"), Err(Refused::Checkout));
        assert_eq!(
            folder(&d, "in").unwrap(),
            d.canonicalize().unwrap().join("sub")
        );
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&outside);
    }

    #[test]
    fn the_metric_is_the_number_after_the_last_marker() {
        let out = b"coverage: 12.5%\nmore\ncoverage:   81.25% of lines\n";
        assert_eq!(read_metric(out, "coverage:"), Some(81.25));
        assert_eq!(read_metric(b"score=-3 ok", "score="), Some(-3.0));
        assert_eq!(read_metric(b"score=+7", "score="), Some(7.0));
        assert_eq!(
            read_metric(b"n 42.", "n"),
            Some(42.0),
            "a dot without digits ends the number"
        );
        assert_eq!(read_metric(b"n\t9", "n"), Some(9.0));
        assert_eq!(
            read_metric(b"coverage: 80 then coverage: n/a", "coverage:"),
            None,
            "the last marker counts"
        );
        assert_eq!(read_metric(b"coverage: .5", "coverage:"), None);
        assert_eq!(
            read_metric(b"coverage:\n80", "coverage:"),
            None,
            "only spaces and tabs before the number"
        );
        assert_eq!(read_metric(b"no marker 80", "coverage:"), None);
        assert_eq!(read_metric(b"x 1", ""), None);
        assert_eq!(read_metric(b"", "x"), None);
        assert_eq!(read_metric(b"n -", "n"), None);
    }

    #[test]
    fn a_bound_is_inclusive() {
        assert!(within(80.0, Bound::AtLeast(80.0)));
        assert!(!within(79.99, Bound::AtLeast(80.0)));
        assert!(within(3.0, Bound::AtMost(3.0)));
        assert!(!within(3.5, Bound::AtMost(3.0)));
    }

    #[test]
    fn the_tail_is_redacted_before_it_is_cut() {
        let secret = "s3cr3t-value-0123456789";
        let redact = |s: &str| s.replace(secret, "[redacted]");
        // The secret sits across the 4 KiB cut: cut first, its second half would be shown and never match; redacted first, none is.
        let mut out = String::from(secret);
        out.push_str(&"a".repeat(MAX_TAIL - 10));
        let t = tail(out.as_bytes(), &redact);
        assert!(t.len() <= MAX_TAIL);
        assert!(!t.contains("0123456789"), "{}", &t[..30]);
        assert!(t.starts_with("[redacted]"), "{}", &t[..30]);
        // Short output is kept whole.
        assert_eq!(tail(b"ok\n", &plain), "ok\n");
    }

    #[test]
    fn the_tail_starts_on_a_character_and_drops_control_characters() {
        let out = format!("{}\x1b[31mred\x1b[0m\r\nend\t.", "é".repeat(MAX_TAIL));
        let t = tail(out.as_bytes(), &plain);
        assert!(t.len() <= MAX_TAIL);
        assert!(t.ends_with("[31mred[0m\nend\t."), "{}", &t[t.len() - 30..]);
        assert!(!t.contains('\x1b') && !t.contains('\r'));
        // Invalid bytes become replacement characters, never a cut inside one.
        let t = tail(&[0xff, b'a'], &plain);
        assert_eq!(t, "\u{fffd}a");
    }

    #[test]
    fn kept_output_is_the_last_64_kib() {
        let mut k = Kept {
            buf: Vec::new(),
            cap: KEPT_OUTPUT,
        };
        for i in 0..40u8 {
            k.push(&[i; 8192]);
        }
        assert_eq!(k.last().len(), KEPT_OUTPUT);
        assert!(k.buf.len() <= 2 * KEPT_OUTPUT);
        assert_eq!(k.last()[KEPT_OUTPUT - 1], 39);
        assert_eq!(k.last()[0], 32);
    }

    /// A shell line as a check's argv, for the tests only (a flow's own checks never go through a shell).
    fn sh(line: &str) -> Vec<String> {
        if cfg!(windows) {
            vec!["cmd".into(), "/C".into(), line.into()]
        } else {
            vec!["sh".into(), "-c".into(), line.into()]
        }
    }

    fn check(argv: Vec<String>) -> Check {
        Check {
            argv,
            dir: ".".into(),
            timeout: Duration::from_secs(30),
            env: Vec::new(),
            metric: None,
        }
    }

    fn here(d: &Path) -> Place<'_> {
        Place {
            checkout: d,
            sandbox: None,
            path: std::env::var_os("PATH"),
            home: Some(d.as_os_str().to_owned()),
        }
    }

    fn ran(e: Ended) -> Outcome {
        match e {
            Ended::Ran(o) => o,
            other => panic!("not run: {other:?}"),
        }
    }

    #[test]
    fn the_exit_status_decides_without_a_metric() {
        let d = temp("exit");
        let no = AtomicBool::new(false);
        let o = ran(run(&check(sh("echo fine")), &here(&d), &plain, &no));
        assert!(o.outcome);
        assert_eq!(o.exit_status, 0);
        assert!(o.tail.starts_with("fine"), "{:?}", o.tail);
        let o = ran(run(
            &check(sh("echo broke 1>&2 && exit 3")),
            &here(&d),
            &plain,
            &no,
        ));
        assert!(!o.outcome);
        assert_eq!(o.exit_status, 3);
        assert!(o.tail.contains("broke"), "stderr is read too: {:?}", o.tail);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_metric_decides_when_the_flow_declares_one() {
        let d = temp("metric");
        let no = AtomicBool::new(false);
        let mut c = check(sh("echo coverage: 75 && echo coverage: 82.5 && exit 1"));
        c.metric = Some(Metric {
            after: "coverage:".into(),
            bound: Bound::AtLeast(80.0),
        });
        let o = ran(run(&c, &here(&d), &plain, &no));
        assert!(o.outcome, "the metric decides, not the exit status");
        assert_eq!(o.metric, Some(82.5));
        assert_eq!(o.exit_status, 1);
        c.metric = Some(Metric {
            after: "lines:".into(),
            bound: Bound::AtLeast(0.0),
        });
        let o = ran(run(&c, &here(&d), &plain, &no));
        assert!(!o.outcome, "no number is false");
        assert_eq!(o.metric, None);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The folder and the environment are read in two checks, each with output far below [`MAX_TAIL`]: a machine's whole environment
    /// can be longer than the tail (WHITE's PATH, 2026-12-11), which then starts mid-variable.
    #[test]
    fn a_check_runs_in_its_folder_with_a_clean_environment() {
        let d = temp("env");
        let no = AtomicBool::new(false);
        let mut c = check(if cfg!(windows) { sh("cd") } else { sh("pwd") });
        c.dir = "sub".into();
        c.env = vec![("FLOW_LEVEL".into(), "two".into())];
        std::env::set_var("AGORA_FLOW_CHECK_TEST_SECRET", "x");
        let o = ran(run(&c, &here(&d), &plain, &no));
        assert!(o.outcome, "{:?}", o.tail);
        let sub = d.canonicalize().unwrap().join("sub");
        let first = o.tail.lines().next().unwrap_or_default().trim().to_string();
        assert_eq!(
            Path::new(&first).canonicalize().ok(),
            sub.canonicalize().ok(),
            "{first}"
        );
        // Only the two names asked about: the check's own variable is there, the node's secret is not.
        c.argv = if cfg!(windows) {
            sh("set FLOW_LEVEL && (set AGORA_FLOW_CHECK_TEST_SECRET || echo no-secret)")
        } else {
            sh("echo FLOW_LEVEL=$FLOW_LEVEL && (printenv AGORA_FLOW_CHECK_TEST_SECRET || echo no-secret)")
        };
        let o = ran(run(&c, &here(&d), &plain, &no));
        assert!(o.outcome, "{:?}", o.tail);
        assert!(o.tail.contains("FLOW_LEVEL=two"), "{:?}", o.tail);
        assert!(
            o.tail.contains("no-secret") && !o.tail.contains("AGORA_FLOW_CHECK_TEST_SECRET=x"),
            "the node's environment stays out: {:?}",
            o.tail
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// On Windows the clean environment keeps what programs need to find their own files and shims (`cargo`, `rustup`, MSVC, `.cmd`
    /// files): the user's and temporary folders, `PATHEXT`, `COMSPEC`, the Rust homes and the system and program folders, with the
    /// node's own values. A check's own variable of the
    /// same name still wins, and the node's other variables stay out. Names the node does not have are not invented.
    #[cfg(windows)]
    #[test]
    fn a_windows_check_keeps_the_variables_programs_need_to_find_their_files() {
        let d = temp("winenv");
        let no = AtomicBool::new(false);
        let node_has = |n: &str| std::env::var(n).ok().filter(|v| !v.is_empty());
        let mut seen = 0;
        for name in [
            "USERPROFILE",
            "APPDATA",
            "LOCALAPPDATA",
            "TEMP",
            "TMP",
            "PATHEXT",
            "COMSPEC",
            "CARGO_HOME",
            "RUSTUP_HOME",
            "SystemDrive",
            "windir",
            "ProgramData",
            "ProgramFiles",
        ] {
            // One check per name: a whole environment can be longer than the tail.
            let o = ran(run(
                &check(sh(&format!("echo [%{name}%]"))),
                &here(&d),
                &plain,
                &no,
            ));
            let got = o.tail.trim().to_string();
            match node_has(name) {
                Some(v) => {
                    seen += 1;
                    assert_eq!(got, format!("[{v}]"), "{name} must be the node's own");
                }
                None => assert_eq!(got, format!("[%{name}%]"), "{name} is not invented"),
            }
        }
        assert!(seen >= 5, "the test machine has its user folders: {seen}");
        // The check's own variable wins over the node's.
        let mut c = check(sh("echo [%USERPROFILE%]"));
        c.env = vec![("USERPROFILE".into(), "flow-own".into())];
        let o = ran(run(&c, &here(&d), &plain, &no));
        assert_eq!(o.tail.trim(), "[flow-own]");
        // The node's secret stays out of it.
        std::env::set_var("AGORA_FLOW_CHECK_TEST_SECRET2", "x");
        let o = ran(run(
            &check(sh("echo [%AGORA_FLOW_CHECK_TEST_SECRET2%]")),
            &here(&d),
            &plain,
            &no,
        ));
        assert_eq!(o.tail.trim(), "[%AGORA_FLOW_CHECK_TEST_SECRET2%]");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_program_that_is_not_there_does_not_start() {
        let d = temp("start");
        let no = AtomicBool::new(false);
        let c = check(vec!["agora-no-such-program-for-a-flow-check".into()]);
        assert_eq!(
            run(&c, &here(&d), &plain, &no),
            Ended::Refused(Refused::Start)
        );
        assert_eq!(
            run(&check(Vec::new()), &here(&d), &plain, &no),
            Ended::Refused(Refused::Start)
        );
        let mut c = check(sh("echo x"));
        c.dir = "..".into();
        assert_eq!(
            run(&c, &here(&d), &plain, &no),
            Ended::Refused(Refused::Checkout)
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    mod separate_session {
        use super::*;
        const HELPER: &str = "flow_checks::tests::separate_session::separate_session_helper";

        fn spawn_role(role: &str) -> std::process::Child {
            std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--ignored", "--exact", HELPER])
                .env("FLOW_TEST_ROLE", role)
                .spawn()
                .unwrap()
        }

        fn wait_for(marker: &str) {
            let deadline = Instant::now() + Duration::from_secs(3);
            while !Path::new(marker).exists() {
                assert!(Instant::now() < deadline, "missing {marker}");
                std::thread::sleep(Duration::from_millis(10));
            }
        }

        // Some roles deliberately exit before their child. Every sleeper is bounded.
        #[test]
        #[ignore = "started by the separate-session flow check tests"]
        #[allow(clippy::zombie_processes)]
        fn separate_session_helper() {
            let role = std::env::var("FLOW_TEST_ROLE").unwrap();
            match role.as_str() {
                "child" | "a" | "b" => {
                    agora_platform::start_new_session().unwrap();
                    let pid = std::process::id();
                    assert!(agora_platform::leads_session(pid));
                    let started = agora_platform::process_start_time(pid).unwrap();
                    std::fs::write("ready.tmp", format!("{pid} {started}")).unwrap();
                    std::fs::rename("ready.tmp", if role == "b" { "ready-b" } else { "ready" })
                        .unwrap();
                    if role == "a" {
                        wait_for("adopted");
                        spawn_role("b").wait().unwrap();
                    } else {
                        std::thread::sleep(Duration::from_secs(8));
                    }
                }
                "nested" | "last" => {
                    assert!(spawn_role("middle").wait().unwrap().success());
                    std::fs::write("adopted", "").unwrap();
                    wait_for("ready-b");
                    if role == "nested" {
                        std::thread::sleep(Duration::from_millis(2600));
                    }
                }
                "exit" | "late" | "middle" => {
                    if role == "late" {
                        std::thread::sleep(Duration::from_secs(3));
                    }
                    let _child = spawn_role(if role == "middle" { "a" } else { "child" });
                    wait_for("ready");
                    std::thread::sleep(Duration::from_millis(if role == "late" {
                        2600
                    } else {
                        1150
                    }));
                }
                "stop" | "timeout" => {
                    spawn_role("child").wait().unwrap();
                }
                _ => unreachable!(),
            }
        }

        fn separate_session_end(mode: &str) {
            let d = temp(mode);
            let mut c = check(vec![
                std::env::current_exe()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned(),
                "--ignored".into(),
                "--exact".into(),
                HELPER.into(),
            ]);
            c.env.push(("FLOW_TEST_ROLE".into(), mode.into()));
            c.timeout = Duration::from_secs(if matches!(mode, "late" | "nested" | "last") {
                12
            } else {
                4
            });
            let stop = AtomicBool::new(false);
            let result = std::thread::scope(|scope| {
                if mode == "stop" {
                    scope.spawn(|| {
                        let until = Instant::now() + Duration::from_secs(3);
                        while !d.join("ready").exists() && Instant::now() < until {
                            std::thread::sleep(Duration::from_millis(10));
                        }
                        stop.store(true, Ordering::SeqCst);
                    });
                }
                run(&c, &here(&d), &plain, &stop)
            });
            let identity = |marker: &str| {
                let value =
                    std::fs::read_to_string(d.join(marker)).expect("child started its session");
                let (pid, start) = value.split_once(' ').unwrap();
                (pid.parse::<u32>().unwrap(), start.parse::<u64>().unwrap())
            };
            let mut children = vec![identity("ready")];
            if matches!(mode, "nested" | "last") {
                children.push(identity("ready-b"));
            }
            let alive = || {
                children
                    .iter()
                    .any(|&(pid, start)| agora_platform::process_start_time(pid) == Some(start))
            };
            let until = Instant::now() + Duration::from_secs(1);
            while alive() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(20));
            }
            let survived = alive();
            // On a regression let the bounded helper finish, without signalling a PID from a file.
            let until = Instant::now() + Duration::from_secs(9);
            while alive() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(20));
            }
            match mode {
                "exit" | "late" | "nested" | "last" => assert_eq!(ran(result).exit_status, 0),
                "timeout" => assert_eq!(result, Ended::Timeout { limit_s: 4 }),
                "stop" => assert_eq!(result, Ended::Stopped),
                _ => unreachable!(),
            }
            assert!(
                !survived,
                "{mode}: descendant still running after check ended"
            );
        }

        #[test]
        fn separate_session_child_born_just_before_exit_ends_on_the_final_reading() {
            separate_session_end("last");
        }

        #[test]
        fn separate_session_child_born_after_its_parent_was_reparented_ends_on_exit() {
            separate_session_end("nested");
        }

        #[test]
        fn separate_session_child_started_after_three_seconds_ends_on_exit() {
            separate_session_end("late");
        }

        #[test]
        fn separate_session_child_ends_on_exit() {
            separate_session_end("exit");
        }
        #[test]
        fn separate_session_child_ends_on_timeout() {
            separate_session_end("timeout");
        }
        #[test]
        fn separate_session_child_ends_on_stop() {
            separate_session_end("stop");
        }
    }

    // The test executable plays both the check and its descendant. No shell, external
    // process listing or interpreter startup has to fit inside the timeout.
    fn timeout_command() -> Vec<String> {
        vec![
            std::env::current_exe()
                .unwrap()
                .to_string_lossy()
                .into_owned(),
            "--ignored".into(),
            "--exact".into(),
            "flow_checks::tests::timeout_helper".into(),
        ]
    }

    #[test]
    #[ignore = "started by a_check_past_its_limit_is_ended_with_what_it_started"]
    fn timeout_helper() {
        match std::env::var("FLOW_TIMEOUT_ROLE").as_deref() {
            Ok("parent") => {
                let argv = timeout_command();
                assert!(std::process::Command::new(&argv[0])
                    .args(&argv[1..])
                    .env("FLOW_TIMEOUT_ROLE", "child")
                    .status()
                    .unwrap()
                    .success());
            }
            Ok("child") => {
                let pid = std::process::id();
                let start = agora_platform::process_start_time(pid).unwrap();
                std::fs::write("identity.tmp", format!("{pid} {start}")).unwrap();
                std::fs::rename("identity.tmp", "identity").unwrap();
                std::thread::sleep(Duration::from_secs(10));
                std::fs::write("late", b"escaped").unwrap();
            }
            _ => panic!("missing test role"),
        }
    }

    #[test]
    fn a_check_past_its_limit_is_ended_with_what_it_started() {
        let d = temp("timeout");
        let no = AtomicBool::new(false);
        let marker = d.join("late");
        let mut c = check(timeout_command());
        c.env.push(("FLOW_TIMEOUT_ROLE".into(), "parent".into()));
        // Leave room for both starts on a busy runner. The descendant itself waits ten seconds.
        c.timeout = Duration::from_secs(3);
        let started = Instant::now();
        assert_eq!(
            run(&c, &here(&d), &plain, &no),
            Ended::Timeout { limit_s: 3 }
        );
        // The timeout must win well before the descendant writes its marker.
        assert!(started.elapsed() < Duration::from_secs(8));
        let identity =
            std::fs::read_to_string(d.join("identity")).expect("the check started a descendant");
        let (pid, start) = identity.split_once(' ').unwrap();
        let (pid, start) = (pid.parse::<u32>().unwrap(), start.parse::<u64>().unwrap());
        let end = Instant::now() + Duration::from_secs(10);
        while agora_platform::process_start_time(pid) == Some(start) {
            assert!(Instant::now() < end, "descendant {pid} still runs");
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!marker.exists(), "what the check started was ended with it");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// t-14364: a check that is this test program running only [`check_nap_helper`]: it writes its process id and start time to
    /// `mark` (when given), naps for `ms` and ends with 0.
    fn nap_check(ms: u64, mark: Option<&Path>) -> Check {
        let mut c = check(vec![
            std::env::current_exe()
                .unwrap()
                .to_string_lossy()
                .into_owned(),
            "--ignored".into(),
            "--exact".into(),
            "flow_checks::tests::check_nap_helper".into(),
        ]);
        c.env.push(("FLOW_NAP_MS".into(), ms.to_string()));
        if let Some(mark) = mark {
            c.env
                .push(("FLOW_NAP_MARK".into(), mark.to_string_lossy().into_owned()));
        }
        c
    }

    #[test]
    #[ignore = "started by the checks' time-awake tests"]
    fn check_nap_helper() {
        let Ok(ms) = std::env::var("FLOW_NAP_MS") else {
            return;
        };
        if let Ok(mark) = std::env::var("FLOW_NAP_MARK") {
            let me = std::process::id();
            let start = agora_platform::process_start_time(me).unwrap();
            std::fs::write(mark, format!("{me} {start}")).unwrap();
        }
        std::thread::sleep(Duration::from_millis(ms.parse().unwrap()));
    }

    /// t-14364: time asleep is not time worked: seconds pass by `Instant` (as on Windows, where it counts a sleep) but almost none
    /// awake, so the check ends by itself and is not ended as having run out of time. Red with a limit measured by `Instant`.
    #[test]
    fn time_asleep_does_not_count_toward_a_checks_limit() {
        let d = temp("asleep");
        let no = AtomicBool::new(false);
        let mut c = nap_check(1500, None);
        c.timeout = Duration::from_secs(1);
        let looks = std::sync::atomic::AtomicU64::new(0);
        let awake = || Duration::from_millis(looks.fetch_add(1, Ordering::SeqCst));
        let out = ran(run_timed(&c, &here(&d), &plain, &no, &awake));
        assert!(out.outcome && out.exit_status == 0, "{out:?}");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// t-14364: a check that truly runs past its limit awake is still ended there, and its process with it.
    #[test]
    fn a_check_awake_past_its_limit_is_still_ended_there() {
        let d = temp("awake");
        let no = AtomicBool::new(false);
        let mark = d.join("started");
        let mut c = nap_check(20_000, Some(&mark));
        c.timeout = Duration::from_secs(5);
        let looks = std::sync::atomic::AtomicU64::new(0);
        let awake = || {
            if mark.exists() {
                Duration::from_secs(2 * looks.fetch_add(1, Ordering::SeqCst))
            } else {
                Duration::ZERO
            }
        };
        let at = Instant::now();
        assert_eq!(
            run_timed(&c, &here(&d), &plain, &no, &awake),
            Ended::Timeout { limit_s: 5 }
        );
        assert!(at.elapsed() < Duration::from_secs(15), "{:?}", at.elapsed());
        let identity = std::fs::read_to_string(&mark).expect("the check started");
        let (pid, start) = identity.split_once(' ').unwrap();
        let (pid, start) = (pid.parse::<u32>().unwrap(), start.parse::<u64>().unwrap());
        let end = Instant::now() + Duration::from_secs(10);
        while agora_platform::process_start_time(pid) == Some(start) {
            assert!(Instant::now() < end, "the check's process {pid} still runs");
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_stopped_check_is_ended_and_answers_nothing() {
        let d = temp("stop");
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let c = check(sh(if cfg!(windows) {
            "ping -n 30 127.0.0.1 >NUL"
        } else {
            "sleep 30"
        }));
        let s = stop.clone();
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            s.store(true, Ordering::SeqCst);
        });
        let started = Instant::now();
        assert_eq!(run(&c, &here(&d), &plain, &stop), Ended::Stopped);
        assert!(started.elapsed() < Duration::from_secs(10));
        t.join().unwrap();
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_confined_agents_check_is_confined_the_same_way_or_not_run() {
        let d = temp("confined");
        let outside = temp("confined-outside");
        let no = AtomicBool::new(false);
        let sb = agora_platform::Sandbox::new(vec!["/".into()], vec![d.0.clone()]);
        let mut place = here(&d);
        place.sandbox = Some(&sb);
        let line = format!(
            "echo in > '{}' ; echo out > '{}'",
            d.join("in").display(),
            outside.join("out").display()
        );
        let ended = run(&check(sh(&line)), &place, &plain, &no);
        if cfg!(windows) || !agora_platform::sandbox_supported() {
            // Where the agent's confinement cannot be put on the check, it does not run (fails closed).
            assert_eq!(ended, Ended::Refused(Refused::Confinement));
        } else {
            ran(ended);
            assert!(d.join("in").exists(), "the checkout is writable");
            assert!(!outside.join("out").exists(), "nothing outside it is");
        }
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&outside);
    }

    #[test]
    fn a_noisy_check_keeps_only_its_last_output_and_never_blocks() {
        let d = temp("noisy");
        let no = AtomicBool::new(false);
        // About 1 MiB of output, then a last line: far more than a pipe holds.
        let line = if cfg!(windows) {
            "for /L %i in (1,1,20000) do @echo 0123456789012345678901234567890123456789012345678 & echo last line".to_string()
        } else {
            "i=0; while [ $i -lt 20000 ]; do echo 0123456789012345678901234567890123456789012345678; i=$((i+1)); done; echo last line".to_string()
        };
        let o = ran(run(&check(sh(&line)), &here(&d), &plain, &no));
        assert!(o.outcome);
        assert!(o.tail.len() <= MAX_TAIL);
        assert!(
            o.tail.trim_end().ends_with("last line"),
            "{:?}",
            &o.tail[o.tail.len().saturating_sub(40)..]
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A flow whose `tests` step runs `line` through a shell (the tests' own flow; a real flow's check has no shell).
    fn statement(line: &str, timeout_s: u32) -> v1::FlowStatement {
        let argv = sh(line)
            .iter()
            .map(|w| format!("{w:?}"))
            .collect::<Vec<_>>()
            .join(", ");
        let flow = format!(
            "format = 1\nname = \"t\"\nslots = [\"dev\"]\n\n[[steps]]\nid = \"take\"\nkind = \"take\"\nnext = \"give\"\n\n[[steps]]\nid = \"give\"\nkind = \"give\"\nslot = \"dev\"\nnext = \"tests\"\n\n[[steps]]\nid = \"tests\"\nkind = \"check\"\nargv = [{argv}]\ntimeout_s = {timeout_s}\nnext = \"b\"\n\n[[steps]]\nid = \"b\"\nkind = \"branch\"\nif_true = \"take\"\nif_false = \"give\"\n"
        );
        let hash = ring::digest::digest(&ring::digest::SHA256, flow.as_bytes());
        v1::FlowStatement {
            project_id: "p".into(),
            name: "t".into(),
            flow: flow.into_bytes(),
            flow_sha256: hash.as_ref().to_vec(),
            team_version: RIG_TEAM,
            issued_at_ms: 1_000,
            expires_at_ms: 1_000_000,
            ..Default::default()
        }
    }

    fn now() -> u64 {
        2_000
    }

    /// F2640: says the holder lookup came, and lets it go.
    type Gate = Arc<Mutex<Option<(mpsc::Sender<()>, mpsc::Receiver<()>)>>>;

    struct Rig {
        checks: FlowChecks,
        policy: Arc<Mutex<&'static str>>,
        kept: Arc<Mutex<Option<v1::FlowStatement>>>,
        /// t-11855: more flows of the project in force beside `kept`, each found by its hash.
        others: Arc<Mutex<Vec<v1::FlowStatement>>>,
        vouch: Arc<AtomicBool>,
        holder: Arc<AtomicBool>,
        /// Amendment E: what the holder is at each look: its run (0: a run with no id), or why it is refused.
        now: Arc<Mutex<Vec<Result<u8, &'static str>>>>,
        /// t-10412: how many of the next `holds` looks say no (whatever `holder` says), and where each look is reported.
        misses: Arc<std::sync::atomic::AtomicU32>,
        looks: Arc<Mutex<Option<mpsc::Sender<()>>>>,
        /// F2640: when set, the next holder lookup says it came, then waits until it is let go.
        gate: Gate,
        dir: TempDir,
    }

    /// The team version the rig keeps every flow at (`statement`'s), as a node's `in_force` returns it beside the statement.
    const RIG_TEAM: u64 = 4;

    fn rig(tag: &str, s: v1::FlowStatement) -> Rig {
        rig_at(tag, s, now)
    }

    fn rig_at(tag: &str, s: v1::FlowStatement, now: fn() -> u64) -> Rig {
        let dir = temp(tag);
        let policy = Arc::new(Mutex::new("give_and_check"));
        let held_in = s.project_id.clone();
        let holds_in = held_in.clone();
        let kept = Arc::new(Mutex::new(Some(s)));
        let others = Arc::new(Mutex::new(Vec::<v1::FlowStatement>::new()));
        let o = others.clone();
        let vouch = Arc::new(AtomicBool::new(true));
        let holder = Arc::new(AtomicBool::new(true));
        let looked = Arc::new(Mutex::new(Vec::new()));
        let looking = looked.clone();
        let gate: Gate = Arc::new(Mutex::new(None));
        let spent = Arc::new(Mutex::new(Vec::<Vec<u8>>::new()));
        let misses = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let looks: Arc<Mutex<Option<mpsc::Sender<()>>>> = Arc::new(Mutex::new(None));
        let (m2, l2) = (misses.clone(), looks.clone());
        let (p, k, v, h, h2, d, g) = (
            policy.clone(),
            kept.clone(),
            vouch.clone(),
            holder.clone(),
            holder.clone(),
            dir.0.clone(),
            gate.clone(),
        );
        let checks = FlowChecks::new(
            Sources {
                policy: Box::new(move || *p.lock().unwrap()),
                in_force: Box::new(move |project, sha256| {
                    // t-11855: another flow of the project kept beside, found by its hash.
                    let beside = o
                        .lock()
                        .unwrap()
                        .iter()
                        .find(|s| {
                            agora_core::same_project(&s.project_id, project)
                                && s.flow_sha256 == sha256
                        })
                        .cloned();
                    if let Some(s) = beside {
                        return Some((RIG_TEAM, s));
                    }
                    k.lock()
                        .unwrap()
                        .clone()
                        .filter(|s| agora_core::same_project(&s.project_id, project))
                        .map(|s| (RIG_TEAM, s))
                }),
                vouched: Box::new(move |_, _| {
                    if v.load(Ordering::SeqCst) {
                        Ok(())
                    } else {
                        Err(Error::new(ErrorCode::ApprovalSignatureInvalid))
                    }
                }),
                holder: Box::new(move |agent, project, task, _flow| {
                    if let Some((came, go)) = g.lock().unwrap().take() {
                        came.send(()).unwrap();
                        go.recv().unwrap();
                    }
                    // The holder is in the project of the flow kept (`p` in every test but the moved one's).
                    let in_project = agora_core::same_project(&held_in, project);
                    if !(h.load(Ordering::SeqCst) && agent == "a1" && in_project && task == "t-1") {
                        return Err("checkout");
                    }
                    // The next look's answer, when the test set some; else the same run every time.
                    let mut looks = looking.lock().unwrap();
                    let run = if looks.is_empty() {
                        1
                    } else {
                        looks.remove(0)?
                    };
                    Ok(Holder {
                        checkout: d.clone(),
                        sandbox: None,
                        git_file: None,
                        run: (run != 0).then_some([run; 16]),
                    })
                }),
                holds: Box::new(move |agent, project, task, _flow| {
                    let missed = m2
                        .try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
                        .is_ok();
                    let holds = !missed
                        && h2.load(Ordering::SeqCst)
                        && agent == "a1"
                        && agora_core::same_project(&holds_in, project)
                        && task == "t-1";
                    if let Some(tx) = l2.lock().unwrap().as_ref() {
                        let _ = tx.send(());
                    }
                    holds
                }),
                spend: Box::new(move |id, _| {
                    let mut s = spent.lock().unwrap();
                    if s.iter().any(|x| x == id) {
                        return Err(refused("replayed"));
                    }
                    s.push(id.to_vec());
                    Ok(())
                }),
                redact: Box::new(|t| {
                    // A redaction that fails takes the check's thread down with it (the panic test).
                    assert!(!t.contains("PANIC"), "the redaction's own panic");
                    t.replace("hunter2", "[redacted]")
                }),
                path: std::env::var_os("PATH"),
                home: Some(dir.as_os_str().to_owned()),
            },
            now,
        );
        Rig {
            checks,
            policy,
            kept,
            others,
            vouch,
            holder,
            now: looked,
            misses,
            looks,
            gate,
            dir,
        }
    }

    fn request(s: &v1::FlowStatement, run: u8) -> v1::FlowCheckRun {
        v1::FlowCheckRun {
            project_id: "p".into(),
            flow_sha256: s.flow_sha256.clone(),
            step_id: "tests".into(),
            task_id: "t-1".into(),
            agent_id: "a1".into(),
            run_id: vec![run; 16],
            statement: Some(s.clone()),
        }
    }

    fn answer() -> (Done, mpsc::Receiver<Result<v1::FlowCheckResult, Error>>) {
        let (tx, rx) = mpsc::channel();
        (
            Box::new(move |r| {
                let _ = tx.send(r);
            }),
            rx,
        )
    }

    fn code(e: &Error) -> (String, String) {
        let reason = ["reason", "policy", "limit_s"]
            .iter()
            .find_map(|k| e.params.get(*k).map(|v| format!("{v:?}")))
            .unwrap_or_default();
        (e.code.as_str().to_string(), reason)
    }

    /// ADR-0169 Amendment E: the holder is judged once more right before the check starts. Another run by then, a confinement refused by
    /// then (the owner tightened it), or an agent that no longer holds the task starts nothing and says why; the same run goes on.
    #[test]
    fn a_check_starts_only_on_what_its_holder_is_at_the_start() {
        let s = statement("echo x > started", 30);
        let r = rig("judged-again", s.clone());
        for (n, asked, at_the_start, why) in [
            (1, Ok(1), Ok(2), "confinement"),
            (2, Ok(1), Err("confinement"), "confinement"),
            (3, Ok(1), Err("checkout"), "checkout"),
            (5, Ok(0), Ok(0), "confinement"),
        ] {
            *r.now.lock().unwrap() = vec![asked, at_the_start];
            let (done, rx) = answer();
            r.checks.start(&request(&s, n), done).unwrap();
            let e = rx
                .recv_timeout(Duration::from_secs(30))
                .unwrap()
                .unwrap_err();
            let (word, said) = code(&e);
            assert_eq!(word, "flow.check_refused");
            assert!(said.contains(why), "{said}");
            assert!(!r.dir.0.join("started").exists(), "nothing was started");
            assert_eq!(r.checks.running(), 0, "the agent is free");
        }
        // The same run goes on.
        *r.now.lock().unwrap() = vec![Ok(1), Ok(1)];
        let (done, rx) = answer();
        r.checks.start(&request(&s, 4), done).unwrap();
        let ran = rx.recv_timeout(Duration::from_secs(30)).unwrap().unwrap();
        assert!(ran.outcome, "{ran:?}");
        assert!(r.dir.0.join("started").exists());
        let _ = std::fs::remove_dir_all(&r.dir);
    }

    #[test]
    fn a_check_runs_only_when_everything_the_node_keeps_says_so() {
        let s = statement("echo ok", 30);
        let r = rig("admit", s.clone());
        let refuse = |req: &v1::FlowCheckRun| {
            let (done, _rx) = answer();
            code(&r.checks.start(req, done).unwrap_err())
        };
        *r.policy.lock().unwrap() = "give";
        assert_eq!(refuse(&request(&s, 1)).0, "flow.policy_off");
        assert!(refuse(&request(&s, 1)).1.contains("give"));
        *r.policy.lock().unwrap() = "give_and_check";
        let mut bad = request(&s, 1);
        bad.run_id = vec![1; 15];
        assert_eq!(refuse(&bad).0, "protocol.invalid_message");
        // Another statement than the one kept, even for the same flow: stale.
        let mut other = s.clone();
        other.nonce = "f".repeat(32);
        let mut req = request(&s, 1);
        req.statement = Some(other);
        assert_eq!(refuse(&req).0, "flow.stale_version");
        let mut req = request(&s, 1);
        req.flow_sha256 = vec![0; 32];
        assert_eq!(refuse(&req).0, "flow.stale_version");
        // The owner's device no longer vouches for it.
        r.vouch.store(false, Ordering::SeqCst);
        assert!(refuse(&request(&s, 1)).1.contains("signature"));
        r.vouch.store(true, Ordering::SeqCst);
        // Not a check step.
        let mut req = request(&s, 1);
        req.step_id = "give".into();
        assert!(refuse(&req).1.contains("step"));
        // Not the task's holder here.
        r.holder.store(false, Ordering::SeqCst);
        assert!(refuse(&request(&s, 1)).1.contains("checkout"));
        r.holder.store(true, Ordering::SeqCst);
        // None in force any more.
        *r.kept.lock().unwrap() = None;
        assert_eq!(refuse(&request(&s, 1)).0, "flow.not_enabled");
        // None of the refusals spent the run id: the first request that passes runs.
        *r.kept.lock().unwrap() = Some(s.clone());
        let (done, rx) = answer();
        r.checks.start(&request(&s, 1), done).unwrap();
        let result = rx.recv_timeout(Duration::from_secs(30)).unwrap().unwrap();
        assert_eq!(result.run_id, vec![1; 16]);
        assert!(result.outcome && !result.has_metric);
        assert!(
            result.output_tail.starts_with("ok"),
            "{:?}",
            result.output_tail
        );
        // The same run id again: refused, and nothing runs.
        assert!(refuse(&request(&s, 1)).1.contains("replayed"));
        let _ = std::fs::remove_dir_all(&r.dir);
    }

    #[test]
    fn an_expired_or_altered_flow_runs_nothing() {
        let mut s = statement("echo ok", 30);
        s.expires_at_ms = now();
        let r = rig("expired", s.clone());
        let (done, _rx) = answer();
        assert!(code(&r.checks.start(&request(&s, 2), done).unwrap_err())
            .1
            .contains("expired"));
        // Its bytes no longer hash to its version.
        let mut s = statement("echo ok", 30);
        s.flow.push(b'\n');
        let r = rig("altered", s.clone());
        let (done, _rx) = answer();
        assert!(code(&r.checks.start(&request(&s, 3), done).unwrap_err())
            .1
            .contains("signature"));
        let _ = std::fs::remove_dir_all(&r.dir);
    }

    /// ADR-0189 (A): a flow the owner signed under a moved repository's old id runs its checks for the project under the new id; a
    /// request for another repository finds none in force.
    #[test]
    fn a_flow_signed_under_a_moved_projects_old_id_runs_its_checks_under_the_new_one() {
        let root = "0123456789abcdef0123456789abcdef01234567";
        let (old, new) = (
            format!("github.com/ersinkoc/agora#{root}"),
            format!("github.com/agorawing/agora#{root}"),
        );
        let s = v1::FlowStatement {
            project_id: old.clone(),
            ..statement("echo ok", 30)
        };
        let r = rig("moved", s.clone());
        // A1: folding touches the project only: under the new id, a request naming another flow, step or task still fails its checks.
        for (field, change) in [
            (
                "flow.stale_version",
                &(|q: &mut v1::FlowCheckRun| q.flow_sha256 = vec![0; 32])
                    as &dyn Fn(&mut v1::FlowCheckRun),
            ),
            ("flow.stale_version", &|q: &mut v1::FlowCheckRun| {
                q.statement.as_mut().unwrap().nonce = "f".repeat(32)
            }),
            ("flow.check_refused", &|q: &mut v1::FlowCheckRun| {
                q.step_id = "give".into()
            }),
            ("flow.check_refused", &|q: &mut v1::FlowCheckRun| {
                q.task_id = "t-2".into()
            }),
            ("flow.check_refused", &|q: &mut v1::FlowCheckRun| {
                q.agent_id = "a2".into()
            }),
        ] {
            let (done, _rx) = answer();
            let mut req = v1::FlowCheckRun {
                project_id: new.clone(),
                ..request(&s, 3)
            };
            change(&mut req);
            assert_eq!(code(&r.checks.start(&req, done).unwrap_err()).0, field);
        }
        for other in [
            format!("github.com/ersinkoc/agora#{}", "1".repeat(40)),
            format!("github.com/agorawing/other#{root}"),
        ] {
            let (done, _rx) = answer();
            let req = v1::FlowCheckRun {
                project_id: other.clone(),
                ..request(&s, 4)
            };
            assert_eq!(
                code(&r.checks.start(&req, done).unwrap_err()).0,
                "flow.not_enabled",
                "{other}"
            );
        }
        let (done, rx) = answer();
        let req = v1::FlowCheckRun {
            project_id: new.clone(),
            ..request(&s, 5)
        };
        r.checks.start(&req, done).unwrap();
        assert!(
            rx.recv_timeout(Duration::from_secs(30))
                .unwrap()
                .unwrap()
                .outcome
        );
        let _ = std::fs::remove_dir_all(&r.dir);
    }

    #[test]
    fn one_check_per_agent_and_an_ended_flow_answers_nothing() {
        let s = statement(
            if cfg!(windows) {
                "ping -n 30 127.0.0.1 >NUL"
            } else {
                "sleep 30"
            },
            60,
        );
        let r = rig("busy", s.clone());
        let (done, rx) = answer();
        r.checks.start(&request(&s, 4), done).unwrap();
        assert_eq!(r.checks.running(), 1);
        let (done2, _rx2) = answer();
        assert!(code(&r.checks.start(&request(&s, 5), done2).unwrap_err())
            .1
            .contains("busy"));
        // Another flow's end leaves it; its own flow's end (here, its task's) ends it with no answer.
        r.checks.end("p", &[0; 32], None);
        r.checks.end("p", &s.flow_sha256, Some("t-2"));
        assert_eq!(r.checks.running(), 1);
        r.checks.end("p", &s.flow_sha256, Some("t-1"));
        assert!(matches!(
            rx.recv_timeout(Duration::from_secs(15)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
        assert_eq!(r.checks.running(), 0);
        let _ = std::fs::remove_dir_all(&r.dir);
    }

    /// t-10418: the node of a running check ends outright (killed, never running its own clean-up): the check's shell and what it
    /// started end with it. Here the "node" is a copy of this test binary that runs one check; the test kills it outright (SIGKILL;
    /// `TerminateProcess` on Windows, where the check's job closes with the process).
    #[test]
    fn a_check_and_what_it_started_end_when_the_node_is_killed() {
        killed_node(false);
    }

    /// The same, for a check the agent's confinement is put on (the watcher is made before it, unconfined): where the confinement
    /// cannot be put on a check, none runs, so there is nothing to end.
    #[test]
    fn a_confined_check_and_what_it_started_end_when_the_node_is_killed() {
        if cfg!(windows) || !agora_platform::sandbox_supported() {
            return;
        }
        killed_node(true);
    }

    fn killed_node(confined: bool) {
        use std::io::BufRead;
        let mut node = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "flow_checks::tests::starts_a_check_and_waits",
                "--ignored",
                "--nocapture",
            ])
            .env("AGORA_TEST_CONFINED", if confined { "1" } else { "0" })
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut lines = std::io::BufReader::new(node.stdout.take().unwrap()).lines();
        let dir = lines
            .by_ref()
            .map_while(Result::ok)
            .find_map(|l| crate::child_output::after_prefix(&l, "dir ").map(PathBuf::from))
            .expect("the node names the folder its check writes its pids in");
        // What the node says next (how its check ended, if it ended by itself) is kept, to name the cause when the gate fails.
        let (said_tx, said) = std::sync::mpsc::channel::<String>();
        std::thread::spawn(move || {
            for l in lines.map_while(Result::ok) {
                let _ = said_tx.send(l);
            }
        });
        // The gate: the check wrote its pids (each file is moved into place whole). A cold start of the shell on a loaded machine
        // (a hosted Windows runner starts PowerShell in tens of seconds) is slow, never wrong: the gate is long there.
        let gate = Duration::from_secs(if cfg!(windows) { 180 } else { 30 });
        let mut pid = |name: &str| -> u32 {
            let file = dir.join(name);
            let end = Instant::now() + gate;
            loop {
                if let Some(pid) = std::fs::read_to_string(&file)
                    .ok()
                    .and_then(|t| t.trim().trim_start_matches('\u{feff}').parse().ok())
                {
                    return pid;
                }
                if Instant::now() >= end {
                    let said: Vec<String> = said.try_iter().collect();
                    let _ = node.kill();
                    panic!("the check never wrote {name}; the node said {said:?}");
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        // The check's own process, and (where the check starts one) what it started.
        let mut pids = vec![pid("sh")];
        if !cfg!(windows) {
            pids.push(pid("sleep"));
        }
        assert!(pids.iter().all(|p| agora_platform::process_exists(*p)));
        node.kill().unwrap();
        let _ = node.wait();
        let gone = |p: u32| {
            let end = Instant::now() + Duration::from_secs(15);
            while agora_platform::process_exists(p) {
                if Instant::now() > end {
                    return false;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            true
        };
        let ended: Vec<bool> = pids.iter().map(|p| gone(*p)).collect();
        // Never leave the test's own strays behind, whatever the result (only one that is still there: a pid may be given out again).
        for (p, _) in pids.iter().zip(&ended).filter(|(_, gone)| !**gone) {
            let _ = if cfg!(windows) {
                std::process::Command::new("taskkill")
                    .args(["/F", "/PID", &p.to_string()])
                    .output()
            } else {
                std::process::Command::new("kill")
                    .args(["-KILL", &p.to_string()])
                    .output()
            };
        }
        assert!(ended[0], "the check's process outlived the node");
        assert!(
            ended.iter().all(|e| *e),
            "what the check started outlived the node"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The "node" of [`a_check_and_what_it_started_end_when_the_node_is_killed`]: runs one long check that writes its own pid (and, on
    /// Unix, its child's) and waits (killed from outside, never ends by itself).
    #[test]
    #[ignore = "started by a_check_and_what_it_started_end_when_the_node_is_killed"]
    fn starts_a_check_and_waits() {
        let d = temp("node-killed");
        println!("dir {}", d.display());
        let argv = if cfg!(windows) {
            ["powershell.exe", "-NoProfile", "-NonInteractive", "-Command",
             "$PID | Set-Content -NoNewline sh.tmp; Move-Item sh.tmp sh; Start-Sleep -Seconds 300"]
                .map(String::from)
                .to_vec()
        } else {
            sh(
                r#"echo $$ > sh.tmp; mv sh.tmp sh; sleep 120 & echo $! > sleep.tmp; mv sleep.tmp sleep; wait"#,
            )
        };
        let mut c = check(argv);
        c.timeout = Duration::from_secs(300);
        let no = AtomicBool::new(false);
        let sb = agora_platform::Sandbox::new(vec!["/".into()], vec![d.0.clone()]);
        let mut place = here(&d);
        if std::env::var_os("AGORA_TEST_CONFINED").is_some_and(|v| v == "1") {
            place.sandbox = Some(&sb);
        }
        let ended = run(&c, &place, &plain, &no);
        // Only reached when the check ended by itself (it is killed from outside otherwise): say how.
        println!("ended {ended:?}");
    }

    /// t-10412: a check whose holder stops holding its task while it runs (the pinned agent restarted into a new run, or its pin was
    /// cleared: the hub paused the run and told this machine nothing) is ended, and its process tree with it. Its writer is told that it was
    /// lost (t-15677): a run on the machine's own board waited for good otherwise.
    #[test]
    fn a_running_check_is_ended_when_its_holder_no_longer_holds_the_task() {
        let s = statement(
            if cfg!(windows) {
                "ping -n 30 127.0.0.1 >NUL"
            } else {
                "sleep 30"
            },
            60,
        );
        let r = rig("holder-leaves", s.clone());
        let (done, rx) = answer();
        r.checks.start(&request(&s, 4), done).unwrap();
        assert_eq!(r.checks.running(), 1);
        // Control: asked again and still holding, the check goes on (no answer yet, still running after several looks).
        std::thread::sleep(HOLDS_EVERY * 3);
        assert_eq!(r.checks.running(), 1, "a holder that still holds");
        assert!(matches!(rx.try_recv(), Err(mpsc::TryRecvError::Empty)));
        // The holder lets go: ended, and said as lost, never as an outcome.
        r.holder.store(false, Ordering::SeqCst);
        let said = rx.recv_timeout(Duration::from_secs(15)).unwrap();
        assert!(is_lost(&said.unwrap_err()));
        assert_eq!(r.checks.running(), 0);
        let _ = std::fs::remove_dir_all(&r.dir);
    }

    /// ADR-0191: the writer's `FlowCheckEnd` ends exactly the check with its run id, for that project and flow, with no answer: an ended
    /// check is never a pass (agent-249's read). Another flow's hash or an unknown run id leaves it running; this machine's policy off
    /// refuses the end.
    #[test]
    fn a_check_the_writer_ends_is_ended_with_no_answer_so_it_is_never_a_pass() {
        let s = statement(
            if cfg!(windows) {
                "ping -n 30 127.0.0.1 >NUL"
            } else {
                "sleep 30"
            },
            60,
        );
        let r = rig("writer-ends", s.clone());
        let (done, rx) = answer();
        r.checks.start(&request(&s, 4), done).unwrap();
        assert_eq!(r.checks.running(), 1);
        // Not this check: another flow, another run, another project.
        assert_eq!(r.checks.end_run("p", &[9; 32], &[4; 16]), Ok(false));
        assert_eq!(r.checks.end_run("p", &s.flow_sha256, &[5; 16]), Ok(false));
        assert_eq!(r.checks.end_run("q", &s.flow_sha256, &[4; 16]), Ok(false));
        // Malformed: refused, nothing ended.
        assert_eq!(
            r.checks
                .end_run("p", &s.flow_sha256, &[4; 15])
                .map_err(|e| e.code),
            Err(ErrorCode::ProtocolInvalidMessage)
        );
        // This machine's policy no longer runs checks: refused, nothing ended.
        *r.policy.lock().unwrap() = "give";
        assert_eq!(
            r.checks
                .end_run("p", &s.flow_sha256, &[4; 16])
                .map_err(|e| e.code),
            Err(ErrorCode::FlowPolicyOff)
        );
        *r.policy.lock().unwrap() = "give_and_check";
        std::thread::sleep(HOLDS_EVERY * 2);
        assert_eq!(r.checks.running(), 1, "only its own end ends it");
        assert!(matches!(rx.try_recv(), Err(mpsc::TryRecvError::Empty)));
        // Its own: ended, and never answered (the answer's sender is dropped when its thread ends), so never a pass.
        assert_eq!(r.checks.end_run("p", &s.flow_sha256, &[4; 16]), Ok(true));
        assert!(matches!(
            rx.recv_timeout(Duration::from_secs(15)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
        assert_eq!(r.checks.running(), 0);
        // Ending it again, now finished, is a no-op.
        assert_eq!(r.checks.end_run("p", &s.flow_sha256, &[4; 16]), Ok(false));
        let _ = std::fs::remove_dir_all(&r.dir);
    }

    /// t-15678: a check that runs when its flow's time ends is ended by this machine's own clock, with no answer.
    #[test]
    fn a_running_check_ends_with_its_flows_time() {
        static AT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(2_000);
        let mut s = statement(
            if cfg!(windows) {
                "ping -n 30 127.0.0.1 >NUL"
            } else {
                "sleep 30"
            },
            60,
        );
        s.expires_at_ms = 3_000;
        let r = rig_at("flow-time-ends", s.clone(), || AT.load(Ordering::SeqCst));
        let (done, rx) = answer();
        r.checks.start(&request(&s, 4), done).unwrap();
        AT.store(2_999, Ordering::SeqCst);
        std::thread::sleep(HOLDS_EVERY * 3);
        assert_eq!(r.checks.running(), 1, "still within its time");
        AT.store(3_001, Ordering::SeqCst);
        assert!(matches!(
            rx.recv_timeout(Duration::from_secs(15)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
        assert_eq!(r.checks.running(), 0);
        let _ = std::fs::remove_dir_all(&r.dir);
    }

    /// t-15866: the owner starts the flow again while its check runs: the check may run until the end signed last, a nearer one or a later
    /// one. A statement this machine does not vouch for never gives it more time, another flow's does not count, and the check's own
    /// limit stays.
    #[test]
    fn a_running_check_ends_with_the_statement_in_force() {
        static AT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(2_000);
        let line = if cfg!(windows) {
            "ping -n 30 127.0.0.1 >NUL"
        } else {
            "sleep 30"
        };
        // What the owner signed last ends at `ends`; it is this flow's or not, and vouched for or not. The check ends at `over`.
        for (n, name, ends, same, vouched, over) in [
            (31, "nearer", 3_000, true, true, 3_000),
            (32, "later", 9_000, true, true, 9_000),
            (33, "not-vouched", 9_000, true, false, 5_000),
            (34, "another", 9_000, false, true, 5_000),
        ] {
            AT.store(2_000, Ordering::SeqCst);
            let mut s = statement(line, 60);
            s.expires_at_ms = 5_000;
            let r = rig_at(&format!("flow-again-{name}"), s.clone(), || {
                AT.load(Ordering::SeqCst)
            });
            let (done, rx) = answer();
            r.checks.start(&request(&s, n), done).unwrap();
            r.vouch.store(vouched, Ordering::SeqCst);
            let mut again = if same {
                s.clone()
            } else {
                statement("echo other", 60)
            };
            again.expires_at_ms = ends;
            *r.kept.lock().unwrap() = Some(again);
            AT.store(over - 1, Ordering::SeqCst);
            std::thread::sleep(HOLDS_EVERY * 3);
            assert_eq!(r.checks.running(), 1, "{name}: still within its time");
            AT.store(over, Ordering::SeqCst);
            assert!(
                matches!(
                    rx.recv_timeout(Duration::from_secs(5)),
                    Err(mpsc::RecvTimeoutError::Disconnected)
                ),
                "{name}: its time is over"
            );
            assert_eq!(r.checks.running(), 0, "{name}");
            let _ = std::fs::remove_dir_all(&r.dir);
        }
        // More time taken up from a later end is over once its signer is no longer trusted here.
        AT.store(2_000, Ordering::SeqCst);
        let mut s = statement(line, 60);
        s.expires_at_ms = 5_000;
        let r = rig_at("flow-again-revoked", s.clone(), || {
            AT.load(Ordering::SeqCst)
        });
        let (done, rx) = answer();
        r.checks.start(&request(&s, 37), done).unwrap();
        *r.kept.lock().unwrap() = Some(v1::FlowStatement {
            expires_at_ms: 9_000,
            ..s.clone()
        });
        std::thread::sleep(HOLDS_EVERY * 3);
        AT.store(6_000, Ordering::SeqCst);
        std::thread::sleep(VOUCHED_AGAIN + HOLDS_EVERY * 3);
        assert_eq!(r.checks.running(), 1, "the later end holds");
        r.vouch.store(false, Ordering::SeqCst);
        assert!(matches!(
            rx.recv_timeout(Duration::from_secs(5)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
        let _ = std::fs::remove_dir_all(&r.dir);
        // The check's own limit is not the flow's end.
        AT.store(2_000, Ordering::SeqCst);
        let mut s = statement(line, 1);
        s.expires_at_ms = 5_000;
        let r = rig_at("flow-again-limit", s.clone(), || AT.load(Ordering::SeqCst));
        let (done, rx) = answer();
        r.checks.start(&request(&s, 35), done).unwrap();
        *r.kept.lock().unwrap() = Some(v1::FlowStatement {
            expires_at_ms: 9_000,
            ..s.clone()
        });
        let e = rx.recv_timeout(Duration::from_secs(20)).unwrap();
        assert_eq!(e.unwrap_err().code, ErrorCode::FlowCheckTimeout);
        let _ = std::fs::remove_dir_all(&r.dir);
    }

    /// t-15866: a Stop ends a running check for good, also when the same flow runs again before the check's next look; and a check
    /// asked for under the statement before the new start is refused, so its run id cannot be taken a second time that way.
    #[test]
    fn a_new_start_brings_back_no_check_from_before_it() {
        let s = statement(
            if cfg!(windows) {
                "ping -n 30 127.0.0.1 >NUL"
            } else {
                "sleep 30"
            },
            60,
        );
        let r = rig("flow-again-stop", s.clone());
        let (done, rx) = answer();
        r.checks.start(&request(&s, 36), done).unwrap();
        r.checks.end("p", &s.flow_sha256, None);
        *r.kept.lock().unwrap() = Some(v1::FlowStatement {
            expires_at_ms: s.expires_at_ms + 1_000,
            ..s.clone()
        });
        assert!(matches!(
            rx.recv_timeout(Duration::from_secs(15)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
        let (done, _rx) = answer();
        let e = r.checks.start(&request(&s, 36), done).unwrap_err();
        assert_eq!(e.code, ErrorCode::FlowStaleVersion);
        let _ = std::fs::remove_dir_all(&r.dir);
    }

    /// t-15906: `stop_by_watch` holds `why` across `stop.swap(true)` so a caller holding `why` never sees `stop == true` first,
    /// and once `why` is released both `stop` and `why` reflect `LetGo`.
    #[test]
    fn watch_stop_records_let_go_before_the_reader_observes_it() {
        let stop = Arc::new(AtomicBool::new(false));
        let why = Arc::new(Mutex::new(None::<WatchStop>));
        let started = Arc::new(std::sync::Barrier::new(2));
        let guard = why.lock().unwrap();
        let (s2, w2, st2) = (stop.clone(), why.clone(), started.clone());
        let writer = std::thread::spawn(move || {
            st2.wait();
            stop_by_watch(&s2, &w2, WatchStop::LetGo);
        });
        started.wait();
        // While `why` is held, `stop_by_watch` must block before flipping `stop`.
        let until = Instant::now() + Duration::from_millis(50);
        while Instant::now() < until {
            assert!(
                !stop.load(Ordering::SeqCst),
                "stop flipped before why was released"
            );
            std::thread::yield_now();
        }
        drop(guard);
        writer.join().unwrap();
        assert!(stop.load(Ordering::SeqCst));
        assert_eq!(*why.lock().unwrap(), Some(WatchStop::LetGo));

        // When the writer already stopped the check (`stop == true`), `stop_by_watch` leaves `why` empty.
        let already = AtomicBool::new(true);
        let empty = Mutex::new(None::<WatchStop>);
        stop_by_watch(&already, &empty, WatchStop::LetGo);
        assert_eq!(*empty.lock().unwrap(), None);
    }

    /// t-15678: a check that runs is ended once this machine's policy no longer lets flows run checks, and its writer hears the refusal;
    /// a policy that only reads as off for a moment ends nothing.
    #[test]
    fn a_running_check_ends_once_the_policy_no_longer_runs_checks() {
        let s = statement(
            if cfg!(windows) {
                "ping -n 30 127.0.0.1 >NUL"
            } else {
                "sleep 30"
            },
            60,
        );
        for (n, off) in [(5, "off"), (6, "give")] {
            let r = rig(&format!("policy-{off}-while"), s.clone());
            let (done, rx) = answer();
            r.checks.start(&request(&s, n), done).unwrap();
            *r.policy.lock().unwrap() = UNSURE;
            std::thread::sleep(HOLDS_EVERY * 3);
            assert_eq!(r.checks.running(), 1, "not sure yet");
            *r.policy.lock().unwrap() = off;
            let refused = rx
                .recv_timeout(Duration::from_secs(15))
                .unwrap()
                .unwrap_err();
            assert_eq!(refused.code, ErrorCode::FlowPolicyOff);
            assert_eq!(r.checks.running(), 0);
            let _ = std::fs::remove_dir_all(&r.dir);
        }
    }

    /// t-15677: a policy that cannot be read for a moment delays a check, and refuses it only once it is off for sure.
    #[test]
    fn a_check_waits_while_the_policy_is_unsure() {
        let s = statement("exit 0", 60);
        let r = rig("policy-unsure", s.clone());
        *r.policy.lock().unwrap() = UNSURE;
        std::thread::scope(|t| {
            let (done, rx) = answer();
            let starts = t.spawn(|| r.checks.start(&request(&s, 8), done));
            std::thread::sleep(SURE_EVERY * 3);
            assert!(!starts.is_finished(), "neither run nor refused");
            *r.policy.lock().unwrap() = "give_and_check";
            starts.join().unwrap().unwrap();
            assert!(rx.recv_timeout(Duration::from_secs(15)).unwrap().is_ok());
        });
        *r.policy.lock().unwrap() = "off";
        let (done, _rx) = answer();
        let refused = r.checks.start(&request(&s, 9), done).unwrap_err();
        assert_eq!(refused.code, ErrorCode::FlowPolicyOff);
        let _ = std::fs::remove_dir_all(&r.dir);
    }

    /// t-15677: a Stop of the card between the writer's commit (which read the ends first) and the start refuses the check.
    #[test]
    fn a_stop_between_the_writers_commit_and_the_start_refuses_the_check() {
        let s = statement("exit 0", 60);
        let r = rig("stop-between", s.clone());
        let req = request(&s, 7);
        let before = r.checks.ends_of(&req);
        r.checks.end("p", &s.flow_sha256, Some("t-1"));
        let (done, _rx) = answer();
        let refused = r.checks.start_since(&req, before, done).unwrap_err();
        assert_eq!(refused.code, ErrorCode::FlowNotEnabled);
        assert_eq!(r.checks.running(), 0);
        let _ = std::fs::remove_dir_all(&r.dir);
    }

    /// ADR-0191: an end the writer sent before its check was taken here (each request is answered on a thread of its own) refuses that
    /// check as a spent run id, so the end is never overtaken by its start; another run of the same flow is taken as before.
    #[test]
    fn an_end_that_comes_before_its_check_refuses_the_check() {
        let s = statement(
            if cfg!(windows) {
                "ping -n 30 127.0.0.1 >NUL"
            } else {
                "sleep 30"
            },
            60,
        );
        let r = rig("writer-ends-first", s.clone());
        assert_eq!(r.checks.end_run("p", &s.flow_sha256, &[5; 16]), Ok(false));
        let (done, _rx) = answer();
        let (refused, reason) = code(&r.checks.start(&request(&s, 5), done).unwrap_err());
        assert_eq!(refused, "flow.check_refused");
        assert!(reason.contains("replayed"), "{reason}");
        assert_eq!(r.checks.running(), 0);
        let (done, rx) = answer();
        r.checks.start(&request(&s, 6), done).unwrap();
        assert_eq!(r.checks.running(), 1, "another run is taken");
        r.checks.end_all();
        assert!(matches!(
            rx.recv_timeout(Duration::from_secs(15)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
        let _ = std::fs::remove_dir_all(&r.dir);
    }

    /// t-10412: the holder is read from live state that can flicker for a moment, so one look (or two) that says it does not hold the
    /// task leaves the check alone; the count starts again at any look that says it does, and [`HOLDS_MISSES`] in a row end it.
    #[test]
    fn a_look_or_two_that_misses_does_not_end_the_check() {
        let s = statement(
            if cfg!(windows) {
                "ping -n 30 127.0.0.1 >NUL"
            } else {
                "sleep 30"
            },
            60,
        );
        let r = rig("holder-flickers", s.clone());
        let (looked, looks) = mpsc::channel();
        *r.looks.lock().unwrap() = Some(looked);
        let (done, rx) = answer();
        // Two misses, a look that holds, two more misses: never three in a row.
        r.misses.store(2, Ordering::SeqCst);
        r.checks.start(&request(&s, 4), done).unwrap();
        let look = || looks.recv_timeout(Duration::from_secs(15)).unwrap();
        for _ in 0..3 {
            look();
        }
        assert_eq!(r.checks.running(), 1, "two misses, then a look that holds");
        r.misses.store(2, Ordering::SeqCst);
        for _ in 0..3 {
            look();
        }
        assert_eq!(r.checks.running(), 1, "the count started again");
        assert!(matches!(rx.try_recv(), Err(mpsc::TryRecvError::Empty)));
        // Three in a row end it.
        r.misses.store(HOLDS_MISSES, Ordering::SeqCst);
        let said = rx.recv_timeout(Duration::from_secs(15)).unwrap();
        assert!(is_lost(&said.unwrap_err()));
        assert_eq!(r.checks.running(), 0);
        let _ = std::fs::remove_dir_all(&r.dir);
    }

    /// ADR-0189: a stop that names a moved repository's project under its old id ends the project's running check (fail toward
    /// stopping); one naming another repository leaves it.
    #[test]
    fn a_stop_under_a_moved_projects_old_id_ends_its_running_check() {
        let root = "0123456789abcdef0123456789abcdef01234567";
        let (old, new) = (
            format!("github.com/ersinkoc/agora#{root}"),
            format!("github.com/agorawing/agora#{root}"),
        );
        let s = v1::FlowStatement {
            project_id: new.clone(),
            ..statement(
                if cfg!(windows) {
                    "ping -n 30 127.0.0.1 >NUL"
                } else {
                    "sleep 30"
                },
                60,
            )
        };
        let r = rig("moved-stop", s.clone());
        let (done, rx) = answer();
        let req = v1::FlowCheckRun {
            project_id: new.clone(),
            ..request(&s, 6)
        };
        r.checks.start(&req, done).unwrap();
        for other in [
            format!("github.com/ersinkoc/agora#{}", "1".repeat(40)),
            format!("github.com/agorawing/other#{root}"),
        ] {
            r.checks.end(&other, &s.flow_sha256, None);
            assert_eq!(r.checks.running(), 1, "{other}");
        }
        r.checks.end(&old, &s.flow_sha256, None);
        assert!(matches!(
            rx.recv_timeout(Duration::from_secs(15)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
        assert_eq!(r.checks.running(), 0);
        let _ = std::fs::remove_dir_all(&r.dir);
    }

    /// F2640: a Stop (or another flow in its place) drops the flow, then ends its checks. One that lands while `start` is between its
    /// read of the flow in force and taking the check as running (here, held in the holder lookup) still ends it: refused, never run.
    #[test]
    fn a_stop_while_a_check_is_being_taken_ends_it() {
        let s = statement("exit 0", 30);
        let r = Arc::new(rig("stop-during-start", s.clone()));
        let (came_tx, came) = mpsc::channel();
        let (go, go_rx) = mpsc::channel();
        *r.gate.lock().unwrap() = Some((came_tx, go_rx));
        let (done, rx) = answer();
        let (rr, req) = (r.clone(), request(&s, 9));
        let taking = std::thread::spawn(move || rr.checks.start(&req, done));
        came.recv_timeout(Duration::from_secs(15)).unwrap();
        // The stopper's order (control/flow.rs, mesh_server/hub_team.rs): the flow dropped from what the node keeps, then its checks ended.
        *r.kept.lock().unwrap() = None;
        r.checks.end("p", &s.flow_sha256, None);
        go.send(()).unwrap();
        let taken = taking.join().unwrap();
        assert_eq!(code(&taken.unwrap_err()).0, "flow.not_enabled");
        assert!(matches!(
            rx.recv_timeout(Duration::from_secs(5)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
        assert_eq!(r.checks.running(), 0);
        // Another flow's end, or one before the read, leaves a later check of this flow alone.
        *r.kept.lock().unwrap() = Some(s.clone());
        r.checks.end("p", &[0; 32], None);
        let (done, rx) = answer();
        r.checks.start(&request(&s, 10), done).unwrap();
        assert!(
            rx.recv_timeout(Duration::from_secs(15))
                .unwrap()
                .unwrap()
                .outcome
        );
        let _ = std::fs::remove_dir_all(&r.dir);
    }

    #[test]
    fn a_check_past_its_limit_answers_the_timeout_and_its_tail_is_redacted() {
        let s = statement(
            if cfg!(windows) {
                "ping -n 5 127.0.0.1 >NUL"
            } else {
                "sleep 5"
            },
            1,
        );
        let r = rig("limit", s.clone());
        let (done, rx) = answer();
        r.checks.start(&request(&s, 6), done).unwrap();
        let e = rx
            .recv_timeout(Duration::from_secs(30))
            .unwrap()
            .unwrap_err();
        assert_eq!(code(&e).0, "flow.check_timeout");
        assert!(code(&e).1.contains('1'));
        let s = statement("echo token hunter2 && exit 4", 30);
        let r = rig("redact", s.clone());
        let (done, rx) = answer();
        r.checks.start(&request(&s, 7), done).unwrap();
        let result = rx.recv_timeout(Duration::from_secs(30)).unwrap().unwrap();
        assert!(!result.outcome);
        assert_eq!(result.exit_status, 4);
        assert!(
            result.output_tail.contains("[redacted]") && !result.output_tail.contains("hunter2")
        );
        let _ = std::fs::remove_dir_all(&r.dir);
    }

    static CLOCK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(2_000);

    fn clock() -> u64 {
        CLOCK.load(Ordering::SeqCst)
    }

    #[test]
    fn a_project_runs_no_more_checks_an_hour_than_its_statement_allows() {
        let mut s = statement("echo ok", 30);
        s.budget = Some(v1::FlowBudget {
            tasks: 10,
            steps_per_task: 50,
            checks_per_hour: 2,
        });
        s.expires_at_ms = 2 * HOUR_MS;
        let r = rig_at("hourly", s.clone(), clock);
        for run in [10, 11] {
            let (done, rx) = answer();
            r.checks.start(&request(&s, run), done).unwrap();
            assert!(
                rx.recv_timeout(Duration::from_secs(30))
                    .unwrap()
                    .unwrap()
                    .outcome
            );
        }
        let (done, _rx) = answer();
        let e = r.checks.start(&request(&s, 12), done).unwrap_err();
        assert_eq!(code(&e).0, "flow.budget_spent");
        // The refusal spent nothing: an hour on, the same run id runs.
        CLOCK.store(2_000 + HOUR_MS, Ordering::SeqCst);
        let (done, rx) = answer();
        r.checks.start(&request(&s, 12), done).unwrap();
        assert!(
            rx.recv_timeout(Duration::from_secs(30))
                .unwrap()
                .unwrap()
                .outcome
        );
        let _ = std::fs::remove_dir_all(&r.dir);
    }

    /// The hourly allowance is one count for a project whatever spelling of its id asks: a moved repository's old and new ids, or another
    /// letter case, do not each get a fresh allowance.
    #[test]
    fn the_hourly_allowance_is_one_count_across_spellings_of_a_project_id() {
        let root = "0123456789abcdef0123456789abcdef01234567";
        let (old, new) = (
            format!("github.com/ersinkoc/agora#{root}"),
            format!("github.com/agorawing/agora#{root}"),
        );
        let mut s = v1::FlowStatement {
            project_id: old.clone(),
            ..statement("echo ok", 30)
        };
        s.budget = Some(v1::FlowBudget {
            tasks: 10,
            steps_per_task: 50,
            checks_per_hour: 2,
        });
        s.expires_at_ms = 2 * HOUR_MS;
        fn fixed() -> u64 {
            2_000
        }
        let r = rig_at("spellings", s.clone(), fixed);
        for (run, id) in [(30, &old), (31, &new)] {
            let (done, rx) = answer();
            let req = v1::FlowCheckRun {
                project_id: id.clone(),
                ..request(&s, run)
            };
            r.checks.start(&req, done).unwrap();
            assert!(
                rx.recv_timeout(Duration::from_secs(30))
                    .unwrap()
                    .unwrap()
                    .outcome
            );
        }
        let (done, _rx) = answer();
        let req = v1::FlowCheckRun {
            project_id: old.clone(),
            ..request(&s, 32)
        };
        let e = r.checks.start(&req, done).unwrap_err();
        assert_eq!(code(&e).0, "flow.budget_spent");
        let _ = std::fs::remove_dir_all(&r.dir);
    }

    /// ADR-0169 Amendment D (t-11088 b4c, t-11855): each flow of a project counts against its own hourly allowance of checks: one flow
    /// spending its allowance leaves another flow of the same project its whole allowance, and its own stays spent.
    #[test]
    fn one_flow_spending_its_hourly_checks_leaves_another_flows_whole() {
        fn fixed() -> u64 {
            2_000
        }
        let budgeted = |mut s: v1::FlowStatement| {
            s.budget = Some(v1::FlowBudget {
                tasks: 10,
                steps_per_task: 50,
                checks_per_hour: 2,
            });
            s.expires_at_ms = 2 * HOUR_MS;
            s
        };
        let first = budgeted(statement("echo ok", 30));
        let second = budgeted(statement("echo second", 30));
        assert_ne!(first.flow_sha256, second.flow_sha256);
        let r = rig_at("per-flow", first.clone(), fixed);
        r.others.lock().unwrap().push(second.clone());
        let passes = |s: &v1::FlowStatement, run: u8| {
            let (done, rx) = answer();
            r.checks.start(&request(s, run), done).unwrap();
            assert!(
                rx.recv_timeout(Duration::from_secs(30))
                    .unwrap()
                    .unwrap()
                    .outcome
            );
        };
        let spent = |s: &v1::FlowStatement, run: u8| {
            let (done, _rx) = answer();
            let e = r.checks.start(&request(s, run), done).unwrap_err();
            assert_eq!(code(&e).0, "flow.budget_spent");
        };
        passes(&first, 40);
        passes(&first, 41);
        spent(&first, 42);
        // The second flow still has both of its checks.
        passes(&second, 43);
        passes(&second, 44);
        spent(&second, 45);
        spent(&first, 46);
        let _ = std::fs::remove_dir_all(&r.dir);
    }

    #[test]
    fn a_check_whose_thread_panics_leaves_its_agent_free() {
        let s = statement("echo PANIC", 30);
        let r = rig("panic", s.clone());
        let (done, rx) = answer();
        r.checks.start(&request(&s, 20), done).unwrap();
        // Its thread ended without a result: its writer hears that the check is lost and does not wait for it (t-15677).
        let said = rx.recv_timeout(Duration::from_secs(30)).unwrap();
        assert!(is_lost(&said.unwrap_err()));
        let until = Instant::now() + Duration::from_secs(30);
        while r.checks.running() > 0 && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(r.checks.running(), 0);
        // The agent is not left busy: its next check is taken (and goes the same way).
        let (done, _rx) = answer();
        r.checks.start(&request(&s, 21), done).unwrap();
        let _ = std::fs::remove_dir_all(&r.dir);
    }

    #[test]
    fn flow_checks_end_folds_project_id() {
        let s = statement("echo ok", 1);
        let r = rig("f517109", s);
        let exact_stop = Arc::new(AtomicBool::new(false));
        let mixed_stop = Arc::new(AtomicBool::new(false));
        {
            let mut running = r.checks.running.lock().unwrap();
            running.insert(
                "a1".into(),
                Running {
                    project_id: "github.com/acme/repo#root".into(),
                    flow_sha256: vec![1; 32],
                    task_id: "t1".into(),
                    run_id: vec![1; 16],
                    stop: exact_stop.clone(),
                },
            );
            running.insert(
                "a2".into(),
                Running {
                    project_id: "github.com/Acme/Repo#root".into(),
                    flow_sha256: vec![1; 32],
                    task_id: "t2".into(),
                    run_id: vec![2; 16],
                    stop: mixed_stop.clone(),
                },
            );
        }
        r.checks.end("github.com/acme/repo#root", &[1; 32], None);
        // Control: exact-case running check is stopped.
        assert!(exact_stop.load(Ordering::SeqCst));
        // Bug: mixed-case running check and Ends::of miss the folded end_flow.
        assert!(mixed_stop.load(Ordering::SeqCst));
        let ends = r.checks.ends.lock().unwrap();
        assert_eq!(ends.of("github.com/Acme/Repo#root", &[1; 32], "t2")[1], 1);
        let _ = std::fs::remove_dir_all(&r.dir);
    }
}
