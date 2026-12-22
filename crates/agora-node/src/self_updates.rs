//! ADR-0166: running an agent kind's own updater (`claude update`, `codex update`, `wstack update`, `agy update`) for a program the
//! owner installed outside `<AGORA_HOME>/agents/`, at the owner's signed word.
//!
//! - `AgentSelfUpdatePlan`: what the node would run, from its own manifest (`[update]`) and its own program lookup, with the version
//!   it reads now and the hash the owner signs. The hub, a window or a message never names the program or its words.
//! - `AgentSelfUpdate`: the run, on the owner's signed word (verified where the hub's command entered, `grants::agent_self_update_action`;
//!   the local socket is the owner). Answered at once; on a thread, under the machine's install lock and the node's one install slot,
//!   the plan is made again and must hash to exactly what was signed, the mid-turn guard is checked again, and only then the updater
//!   runs: the resolved program itself (a `.cmd` shim through the system's own safe quoting), a neutral folder, no input, the node's
//!   environment without `AGORA_*` and without any credential name or stored secret's name, a time limit, its whole process tree
//!   ended at the limit. Each output line goes out bounded and redacted; `AgentSelfUpdateFinished` says how it ended.
//!
//! A durable marker is written before the updater starts and removed when it ends; a node that stopped in between records the run as
//! `agent.update.failed` (`interrupted`) at its next start. Running agents are never stopped or restarted: they keep their program.
//!
//! t-6307: an update npm would install without the program's install scripts is refused at plan time (`npm`), and after every run
//! the version is read again: a program that read it before and does not start now ends the run with `no_longer_starts`, never
//! as updated.

mod npm;

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use agora_adapters::agent_install::Code;
use agora_adapters::manifest::UpdateSpec;
use agora_protocol::agent_self_update::{action_bytes, Action};
use agora_protocol::v1::{self, event::Body};
use agora_protocol::{Error, ErrorCode};

/// The capability a node offers while its policy allows self-updates (named in the schema step; the hub agrees on it in its own
/// step, so until then nothing reaches this from a window).
pub const CAPABILITY: &str = agora_protocol::handshake::AGENT_SELF_UPDATE_V1;
/// Longest an updater may run before its whole tree is ended.
pub const RUN_LIMIT: Duration = Duration::from_secs(600);
/// Longest a version probe may run.
pub const PROBE_LIMIT: Duration = Duration::from_secs(5);
/// Most output lines sent for one run (later ones are read and dropped, so the updater never blocks on a full pipe).
pub const MAX_LINES: u64 = 400;
/// Longest output line sent, in bytes (cut on a character boundary, `cut` set).
pub const MAX_LINE: usize = 512;
/// Longest stretch of output without a line end that is kept before it is cut.
const MAX_PENDING: usize = 4096;
/// The folder below the node's data folder where a running update's marker lives.
const MARKERS: &str = "self-updates";

/// What the node knows of a kind when it plans a self-update (`Supervisor::self_update_view`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KindView {
    pub spec: UpdateSpec,
    /// `[process] launch`'s first word, which every `[update]` argv starts with.
    pub program: String,
    pub install_dirs: Vec<PathBuf>,
    /// The agents of the kind this node has.
    pub running: Vec<String>,
    /// Every kind's declared credential names.
    pub credential_env: Vec<String>,
}

pub type ViewFn = dyn Fn(&str) -> Option<KindView> + Send + Sync;
pub type LocateFn = dyn Fn(&str, &[PathBuf]) -> Option<PathBuf> + Send + Sync;
pub type TextFn = dyn Fn(&str) -> String + Send + Sync;
/// The stored secrets' names; `None` when they cannot be told, and then no program is run.
pub type NamesFn = dyn Fn() -> Option<Vec<String>> + Send + Sync;
pub type OutputFn = dyn Fn(v1::AgentSelfUpdateOutput) + Send + Sync;

/// Lines waiting for the hub link (step 3): at most this many; a line past it is dropped, never waited for.
pub const QUEUED_LINES: usize = 256;

/// ADR-0166 step 3: the running updaters' output lines on their way to the hub link. The runner's reader threads push without
/// waiting (a full queue drops the line); the link takes them on its own loop, after events, so they never delay a keystroke's
/// answer. Memory only: a line no link takes is lost, the run's outcome (`AgentSelfUpdateFinished`) is an event.
#[derive(Default)]
pub struct OutputQueue {
    lines: std::sync::Mutex<std::collections::VecDeque<v1::AgentSelfUpdateOutput>>,
}

impl OutputQueue {
    /// Adds a line, or drops it when [`QUEUED_LINES`] are waiting already.
    pub fn push(&self, line: v1::AgentSelfUpdateOutput) {
        let mut q = self
            .lines
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if q.len() < QUEUED_LINES {
            q.push_back(line);
        }
    }

    /// Takes up to `max` lines, oldest first.
    pub fn take(&self, max: usize) -> Vec<v1::AgentSelfUpdateOutput> {
        let mut q = self
            .lines
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let n = q.len().min(max);
        q.drain(..n).collect()
    }

    /// Drops every waiting line (a link that did not agree).
    pub fn clear(&self) {
        self.lines
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear();
    }
}
pub type FinishedFn = dyn Fn(&v1::AgentSelfUpdateFinished, Option<&Path>) + Send + Sync;

/// Whether this machine offers self-updates now: its policy allows installs and self-updates. Read again at each dial.
pub fn offered(policy: &crate::daemon::Policy) -> bool {
    !policy.install_off && !policy.self_update_off
}

/// [`offered`] for the node whose data folder is `data`. `None` (a link without a data folder, tests): not offered.
pub fn offered_for(data: Option<&Path>) -> bool {
    data.is_some_and(|d| {
        offered(&crate::daemon::read_policy(
            &d.join(crate::daemon::POLICY_FILE),
        ))
    })
}

/// The owner's own program for `program`: found on the node's `PATH` or the kind's install folders, and not one Agora installed
/// (`<AGORA_HOME>/agents/`), which keeps its own update path (ADR-0142).
pub fn locate_yours(program: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    match crate::doctor::locate_with(&agora_adapters::package::agora_home(), program, dirs)? {
        crate::doctor::Found::You(p) => Some(p),
        crate::doctor::Found::Agora(..) => None,
    }
}

/// A plan: what would run, and its hash.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Planned {
    kind: String,
    check: bool,
    executable: String,
    argv: Vec<String>,
    from_version: String,
    allow_while_running: bool,
    running: Vec<String>,
    hash: Vec<u8>,
}

/// How a run ended, before it is recorded.
struct Ended {
    code: Option<ErrorCode>,
    detail: &'static str,
    exit_code: i32,
}

/// The self-updates of one node.
pub struct SelfUpdates {
    node_id: String,
    /// `<AGORA_HOME>`: where the machine's install lock lives.
    home: PathBuf,
    /// The node's data folder: the markers, and the folder an updater runs in.
    data_dir: PathBuf,
    /// The node's policy file, read again at each plan and run. `None` (tests): `off` decides.
    policy: Option<PathBuf>,
    off: bool,
    /// The one slot an install or a self-update holds while it runs (shared with `Installs`).
    busy: Arc<AtomicBool>,
    runs: AtomicU64,
    events: Option<Arc<crate::daemon::EventSink>>,
    view: Arc<ViewFn>,
    locate: Arc<LocateFn>,
    redact: Arc<TextFn>,
    secret_names: Arc<NamesFn>,
    output: Arc<OutputFn>,
    finished: Arc<FinishedFn>,
    run_limit: Duration,
}

impl SelfUpdates {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        node_id: String,
        home: PathBuf,
        data_dir: PathBuf,
        busy: Arc<AtomicBool>,
        events: Option<Arc<crate::daemon::EventSink>>,
        view: Arc<ViewFn>,
        redact: Arc<TextFn>,
        secret_names: Arc<NamesFn>,
    ) -> Self {
        Self {
            node_id,
            home,
            data_dir,
            policy: None,
            off: false,
            busy,
            runs: AtomicU64::new(0),
            events,
            view,
            locate: Arc::new(locate_yours),
            redact,
            secret_names,
            output: Arc::new(|_| {}),
            finished: Arc::new(|_, _| {}),
            run_limit: RUN_LIMIT,
        }
    }

    /// Reads `agents.install` and `agents.self_update` from the node's policy file at each plan and run.
    #[must_use]
    pub fn with_policy_file(mut self, path: PathBuf) -> Self {
        self.policy = Some(path);
        self
    }

    /// Where each output line goes (the uplink, once the hub agrees on the capability; none until then).
    #[must_use]
    pub fn with_output(mut self, output: Arc<OutputFn>) -> Self {
        self.output = output;
        self
    }

    /// Also told each outcome as it is recorded, with the selected program when the update or check ran.
    #[must_use]
    pub fn with_finished(mut self, finished: Arc<FinishedFn>) -> Self {
        self.finished = finished;
        self
    }

    /// Tests: refused as by the policy, without a policy file.
    #[must_use]
    pub fn with_off(mut self, off: bool) -> Self {
        self.off = off;
        self
    }

    /// Tests: how the owner's program is found, and the run's time limit.
    #[must_use]
    pub fn with_locate(mut self, locate: Arc<LocateFn>, run_limit: Duration) -> Self {
        self.locate = locate;
        self.run_limit = run_limit;
        self
    }

    fn is_off(&self) -> bool {
        self.policy.as_deref().map_or(self.off, |p| {
            let p = crate::daemon::read_policy(p);
            p.install_off || p.self_update_off
        })
    }

    fn markers(&self) -> PathBuf {
        self.data_dir.join(MARKERS)
    }

    /// `AgentSelfUpdatePlan`: the exact run and its hash. Reading the version runs the owner's program, so it takes the install slot
    /// for that moment and is refused while an install or update runs.
    pub fn plan_result(
        &self,
        req: &v1::AgentSelfUpdatePlan,
    ) -> Result<v1::AgentSelfUpdatePlanResult, Error> {
        if self.is_off() {
            return Err(coded(ErrorCode::AgentUpdatePolicyOff, &req.kind));
        }
        if self.busy.swap(true, Ordering::AcqRel) {
            return Err(coded(ErrorCode::AgentUpdateInProgress, &req.kind));
        }
        let _release = Release(Arc::clone(&self.busy));
        let p = self.plan(&req.kind, req.check, req.allow_while_running)?;
        Ok(v1::AgentSelfUpdatePlanResult {
            node_id: self.node_id.clone(),
            kind: p.kind,
            check: p.check,
            executable: p.executable,
            argv: p.argv,
            from_version: p.from_version,
            allow_while_running: p.allow_while_running,
            running_agent_ids: p.running,
            action_hash: p.hash,
        })
    }

    /// The node's own plan for `kind`, reading the version now.
    fn plan(&self, kind: &str, check: bool, allow: bool) -> Result<Planned, Error> {
        let no = || coded(ErrorCode::AgentUpdateNoUpdater, kind);
        if kind.is_empty() || kind.len() > 64 {
            return Err(no());
        }
        let v = (self.view)(kind).ok_or_else(no)?;
        let argv = if check {
            v.spec.check.clone()
        } else {
            v.spec.command.clone()
        };
        if argv.first() != Some(&v.program) {
            return Err(no());
        }
        let exe = (self.locate)(&v.program, &v.install_dirs).ok_or_else(no)?;
        // A program whose path is not text cannot be shown or signed as it is: not offered.
        let executable = exe.to_str().ok_or_else(no)?.to_string();
        let scrub = self
            .scrub_names(&v)
            .ok_or_else(|| no().with("detail", "secrets_unreadable"))?;
        // t-6307: npm would install the update without the program's install scripts, which leaves it unable to start.
        if !check {
            if let Some(package) = npm::scripted_package(&exe) {
                let skips = (self.locate)("npm", &[]).and_then(|npm_exe| {
                    npm::skips_scripts(&package.name, |args| {
                        let argv: Vec<String> = std::iter::once("npm")
                            .chain(args.iter().copied())
                            .map(str::to_string)
                            .collect();
                        probe(&npm_exe, &argv, &self.data_dir, &scrub, PROBE_LIMIT)
                    })
                });
                if let Some(skips) = skips {
                    let refused = no()
                        .with("detail", "npm_scripts")
                        .with("package", package.name.as_str());
                    return Err(match skips.allowed {
                        Some(allowed) => refused.with("allowed", allowed.as_str()),
                        None => refused,
                    });
                }
            }
        }
        let from_version = probe(
            &exe,
            &v.spec.version_argv(&v.program),
            &self.data_dir,
            &scrub,
            PROBE_LIMIT,
        )
        .and_then(|out| v.spec.read_version(&out))
        .unwrap_or_default();
        let hash = ring::digest::digest(
            &ring::digest::SHA256,
            &action_bytes(&Action {
                node_id: &self.node_id,
                kind,
                check,
                executable: &executable,
                argv: &argv,
                from_version: &from_version,
                allow_while_running: allow,
            }),
        )
        .as_ref()
        .to_vec();
        Ok(Planned {
            kind: kind.to_string(),
            check,
            executable,
            argv,
            from_version,
            allow_while_running: allow,
            running: v.running.into_iter().take(16).collect(),
            hash,
        })
    }

    /// The names kept out of an updater's environment; `None` when they cannot be told.
    fn scrub_names(&self, v: &KindView) -> Option<Vec<String>> {
        let mut names = v.credential_env.clone();
        names.extend((self.secret_names)()?);
        Some(names)
    }

    /// `AgentSelfUpdate`, its signature already verified. Refused at once when the policy is off, the kind has no updater here, or
    /// another install or update runs; otherwise answered with the run's id and done on a thread, which plans again under the
    /// install lock and records how it ended (a plan that differs from the signed one, or agents the plan did not allow, end it there
    /// with nothing run).
    pub fn start(&self, req: &v1::AgentSelfUpdate) -> Result<v1::AgentSelfUpdateStarted, Error> {
        if self.is_off() {
            return Err(coded(ErrorCode::AgentUpdatePolicyOff, &req.kind));
        }
        if req.kind.is_empty() || req.kind.len() > 64 || (self.view)(&req.kind).is_none() {
            return Err(coded(ErrorCode::AgentUpdateNoUpdater, &req.kind));
        }
        if self.busy.swap(true, Ordering::AcqRel) {
            return Err(coded(ErrorCode::AgentUpdateInProgress, &req.kind));
        }
        let update_id = format!(
            "su-{}-{}",
            crate::daemon::now_ms(),
            self.runs.fetch_add(1, Ordering::Relaxed)
        );
        let me = Runner {
            node_id: self.node_id.clone(),
            home: self.home.clone(),
            data_dir: self.data_dir.clone(),
            markers: self.markers(),
            events: self.events.clone(),
            finished: Arc::clone(&self.finished),
            output: Arc::clone(&self.output),
            redact: Arc::clone(&self.redact),
            run_limit: self.run_limit,
        };
        let planner = Planner {
            node_id: self.node_id.clone(),
            data_dir: self.data_dir.clone(),
            view: Arc::clone(&self.view),
            locate: Arc::clone(&self.locate),
            secret_names: Arc::clone(&self.secret_names),
        };
        let (busy, kind, check, hash, id) = (
            Arc::clone(&self.busy),
            req.kind.clone(),
            req.check,
            req.action_hash.clone(),
            update_id.clone(),
        );
        let spawned = std::thread::Builder::new()
            .name("agora-self-update".into())
            .spawn(move || {
                let _release = Release(busy);
                me.run(&planner, &id, &kind, check, &hash);
            });
        if spawned.is_err() {
            self.busy.store(false, Ordering::Release);
            return Err(
                Error::new(ErrorCode::Internal).with("incident_id", "agent_self_update_thread")
            );
        }
        Ok(v1::AgentSelfUpdateStarted { update_id })
    }

    /// At the node's start: every run a marker says started and nothing says ended was cut off by the node's own stop; each is
    /// recorded as `agent.update.failed` (`interrupted`) and its marker removed.
    pub fn finish_interrupted(&self) {
        let Ok(entries) = std::fs::read_dir(self.markers()) else {
            return;
        };
        for e in entries.flatten() {
            let path = e.path();
            let id = e.file_name().to_string_lossy().into_owned();
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            let mut words = text.split_whitespace();
            let kind = words
                .next()
                .unwrap_or("")
                .chars()
                .take(64)
                .collect::<String>();
            let check = words.next() == Some("check");
            if valid_id(&id) {
                record(
                    self.events.as_deref(),
                    &*self.finished,
                    v1::AgentSelfUpdateFinished {
                        update_id: id,
                        node_id: self.node_id.clone(),
                        kind,
                        check,
                        error_code: ErrorCode::AgentUpdateFailed.as_str().to_string(),
                        detail: "interrupted".into(),
                        ..Default::default()
                    },
                    None,
                );
            }
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// What the run's thread needs to plan again.
struct Planner {
    node_id: String,
    data_dir: PathBuf,
    view: Arc<ViewFn>,
    locate: Arc<LocateFn>,
    secret_names: Arc<NamesFn>,
}

impl Planner {
    fn as_updates(&self) -> SelfUpdates {
        SelfUpdates {
            node_id: self.node_id.clone(),
            home: PathBuf::new(),
            data_dir: self.data_dir.clone(),
            policy: None,
            off: false,
            busy: Arc::new(AtomicBool::new(false)),
            runs: AtomicU64::new(0),
            events: None,
            view: Arc::clone(&self.view),
            locate: Arc::clone(&self.locate),
            redact: Arc::new(str::to_string),
            secret_names: Arc::clone(&self.secret_names),
            output: Arc::new(|_| {}),
            finished: Arc::new(|_, _| {}),
            run_limit: RUN_LIMIT,
        }
    }
}

/// What the run's thread needs to run and record.
struct Runner {
    node_id: String,
    home: PathBuf,
    data_dir: PathBuf,
    markers: PathBuf,
    events: Option<Arc<crate::daemon::EventSink>>,
    finished: Arc<FinishedFn>,
    output: Arc<OutputFn>,
    redact: Arc<TextFn>,
    run_limit: Duration,
}

impl Runner {
    fn run(&self, planner: &Planner, id: &str, kind: &str, check: bool, hash: &[u8]) {
        let base = v1::AgentSelfUpdateFinished {
            update_id: id.to_string(),
            node_id: self.node_id.clone(),
            kind: kind.to_string(),
            check,
            ..Default::default()
        };
        let finish = |f: v1::AgentSelfUpdateFinished, executable: Option<&Path>| {
            record(self.events.as_deref(), &*self.finished, f, executable);
        };
        let fail = |code: ErrorCode, detail: &str, from: &str| {
            finish(
                v1::AgentSelfUpdateFinished {
                    error_code: code.as_str().to_string(),
                    detail: detail.to_string(),
                    from_version: from.to_string(),
                    ..base.clone()
                },
                None,
            );
        };
        // The machine's install lock first: no install and no other update while this one is checked and runs.
        let _lock = match agora_adapters::agent_install::hold_install_lock(&self.home) {
            Ok(l) => l,
            Err(e) if e.code == Code::InProgress => {
                return fail(ErrorCode::AgentUpdateInProgress, "locked", "");
            }
            Err(_) => return fail(ErrorCode::AgentUpdateFailed, "lock", ""),
        };
        // Planned again under the lock: exactly what was signed (the allowance is part of the hash, so both readings are tried).
        let updates = planner.as_updates();
        let plan = [false, true]
            .into_iter()
            .filter_map(|allow| updates.plan(kind, check, allow).ok())
            .find(|p| p.hash.as_slice() == hash);
        let Some(plan) = plan else {
            return fail(ErrorCode::AgentUpdateApprovalMismatch, "plan", "");
        };
        if !plan.allow_while_running && !plan.running.is_empty() {
            return fail(ErrorCode::AgentUpdateRunning, "agents", &plan.from_version);
        }
        let Some(view) = (planner.view)(kind) else {
            return fail(ErrorCode::AgentUpdateNoUpdater, "kind", &plan.from_version);
        };
        let Some(scrub) = updates.scrub_names(&view) else {
            return fail(
                ErrorCode::AgentUpdateNoUpdater,
                "secrets_unreadable",
                &plan.from_version,
            );
        };
        let marker = self.markers.join(id);
        let wrote = std::fs::create_dir_all(&self.markers).and_then(|()| {
            agora_platform::write_private(
                &marker,
                format!("{kind} {}\n", if check { "check" } else { "update" }).as_bytes(),
            )
        });
        if wrote.is_err() {
            return fail(ErrorCode::AgentUpdateFailed, "marker", &plan.from_version);
        }
        let mut latest = None;
        let ended = self.exec(id, &plan, &scrub, &view.spec, &mut latest);
        // t-6307: after every run that started, failed or not, the version is read again. A program that read it before and does
        // not start now is said so (`no_longer_starts`), never called updated.
        let after = (ended.detail != "start")
            .then(|| {
                probe(
                    Path::new(&plan.executable),
                    &view.spec.version_argv(&view.program),
                    &self.data_dir,
                    &scrub,
                    PROBE_LIMIT,
                )
            })
            .flatten();
        let broke = ended.detail != "start" && after.is_none() && !plan.from_version.is_empty();
        let to_version = if ended.code.is_none() {
            after.and_then(|out| view.spec.read_version(&out))
        } else {
            None
        };
        let (code, detail) = match (ended.code, &to_version) {
            (Some(c), _) if broke => (c.as_str().to_string(), "no_longer_starts".to_string()),
            (Some(c), _) => (c.as_str().to_string(), ended.detail.to_string()),
            (None, None) => (
                ErrorCode::AgentUpdateProbeFailed.as_str().to_string(),
                if broke { "no_longer_starts" } else { "version" }.to_string(),
            ),
            (None, Some(_)) => (String::new(), String::new()),
        };
        let verified = latest.filter(|_| {
            check && code.is_empty() && to_version.as_ref() == Some(&plan.from_version)
        });
        finish(
            v1::AgentSelfUpdateFinished {
                from_version: plan.from_version.clone(),
                checked_program_sha256: if verified.is_some() {
                    crate::device_trust::hex(
                        ring::digest::digest(&ring::digest::SHA256, plan.executable.as_bytes())
                            .as_ref(),
                    )
                } else {
                    String::new()
                },
                latest_version: verified.unwrap_or_default(),
                to_version: to_version.unwrap_or_default(),
                error_code: code,
                detail,
                exit_code: ended.exit_code,
                ..base.clone()
            },
            Some(Path::new(&plan.executable)),
        );
        let _ = std::fs::remove_file(&marker);
    }

    /// Runs the planned argv on the resolved program and streams its output.
    fn exec(
        &self,
        id: &str,
        plan: &Planned,
        scrub: &[String],
        spec: &UpdateSpec,
        latest: &mut Option<String>,
    ) -> Ended {
        let failed = |detail| Ended {
            code: Some(ErrorCode::AgentUpdateFailed),
            detail,
            exit_code: 0,
        };
        let mut cmd = command(
            Path::new(&plan.executable),
            &plan.argv[1..],
            &self.data_dir,
            scrub,
        );
        cmd.stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        let Ok((mut child, tree)) = agora_platform::spawn_bounded_child(&mut cmd) else {
            return failed("start");
        };
        let (tx, rx) = mpsc::channel::<(bool, Vec<u8>, bool)>();
        for (stderr, stream) in [
            (
                false,
                child
                    .stdout
                    .take()
                    .map(|s| Box::new(s) as Box<dyn Read + Send>),
            ),
            (
                true,
                child
                    .stderr
                    .take()
                    .map(|s| Box::new(s) as Box<dyn Read + Send>),
            ),
        ] {
            if let Some(stream) = stream {
                let tx = tx.clone();
                let _ = std::thread::Builder::new()
                    .name("agora-self-update-out".into())
                    .spawn(move || read_lines(stream, stderr, &tx));
            }
        }
        drop(tx);
        let mut seq = 0u64;
        let mut stdout_seen = false;
        let mut send = |(stderr, bytes, cut): (bool, Vec<u8>, bool)| {
            seq += 1;
            if seq > MAX_LINES {
                *latest = None;
                return;
            }
            let (line, was_cut) = bound_line(&(self.redact)(&String::from_utf8_lossy(&bytes)));
            // ADR-0181. A single complete, unchanged stdout line is evidence. Never parse a log fragment.
            if plan.check && !stderr {
                *latest = if !stdout_seen && !cut && !was_cut && line.as_bytes() == bytes {
                    spec.checked_latest(&plan.from_version, &line)
                } else {
                    None
                };
                stdout_seen = true;
            }
            (self.output)(v1::AgentSelfUpdateOutput {
                update_id: id.to_string(),
                node_id: self.node_id.clone(),
                seq,
                stderr,
                line,
                cut: cut || was_cut,
            });
        };
        let start = Instant::now();
        let status = loop {
            while let Ok(l) = rx.try_recv() {
                send(l);
            }
            match agora_platform::try_wait_tree(&mut child, &tree) {
                Ok(Some(s)) => break Some(s),
                Ok(None) if start.elapsed() >= self.run_limit => {
                    agora_platform::kill_tree(&mut child, &tree);
                    break None;
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(50)),
                Err(_) => {
                    agora_platform::kill_tree(&mut child, &tree);
                    return failed("wait");
                }
            }
        };
        // What the readers still hold comes for a moment, never waiting on a pipe a grandchild may keep open.
        let until = Instant::now() + Duration::from_millis(500);
        loop {
            match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(l) => send(l),
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    *latest = None;
                    break;
                }
            }
        }
        match status {
            None => Ended {
                code: Some(ErrorCode::AgentUpdateTimeout),
                detail: "limit",
                exit_code: 0,
            },
            Some(s) if s.success() => Ended {
                code: None,
                detail: "",
                exit_code: 0,
            },
            Some(s) => Ended {
                code: Some(ErrorCode::AgentUpdateFailed),
                detail: "exit_status",
                exit_code: s.code().unwrap_or(-1),
            },
        }
    }
}

/// The command for the resolved program: its words, a neutral folder, no input, and the node's environment without `AGORA_*` and
/// without the names in `scrub` (compared ignoring ASCII case, as Windows does). A `.bat`/`.cmd` shim is run by the system's own
/// launcher, which quotes each word safely and refuses one it cannot carry.
fn command(exe: &Path, args: &[String], cwd: &Path, scrub: &[String]) -> std::process::Command {
    let mut cmd = std::process::Command::new(exe);
    cmd.args(args)
        .current_dir(cwd)
        .stdin(std::process::Stdio::null())
        .env_clear();
    for (k, v) in std::env::vars_os() {
        let name = k.to_string_lossy();
        let agora = name
            .get(..6)
            .is_some_and(|p| p.eq_ignore_ascii_case("AGORA_"));
        if agora || scrub.iter().any(|s| s.eq_ignore_ascii_case(&name)) {
            continue;
        }
        cmd.env(k, v);
    }
    cmd
}

/// Runs a version probe and returns the first 4096 bytes of its output, or `None` when it cannot start, fails or runs past `limit`
/// (its tree is ended then).
pub(crate) fn probe(
    exe: &Path,
    argv: &[String],
    cwd: &Path,
    scrub: &[String],
    limit: Duration,
) -> Option<String> {
    let mut cmd = command(exe, argv.get(1..).unwrap_or(&[]), cwd, scrub);
    cmd.stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    let (mut child, tree) = agora_platform::spawn_bounded_child(&mut cmd).ok()?;
    let (tx, rx) = mpsc::channel();
    if let Some(out) = child.stdout.take() {
        let _ = std::thread::Builder::new()
            .name("agora-self-update-probe".into())
            .spawn(move || {
                let mut head = Vec::new();
                let mut out = out;
                let _ = (&mut out).take(4096).read_to_end(&mut head);
                let _ = tx.send(head);
                let _ = std::io::copy(&mut out, &mut std::io::sink());
            });
    }
    let start = Instant::now();
    let status = loop {
        match agora_platform::try_wait_tree(&mut child, &tree) {
            Ok(Some(s)) => break s,
            Ok(None) if start.elapsed() < limit => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                agora_platform::kill_tree(&mut child, &tree);
                return None;
            }
        }
    };
    let head = rx
        .recv_timeout(Duration::from_millis(500))
        .unwrap_or_default();
    status
        .success()
        .then(|| String::from_utf8_lossy(&head).into_owned())
}

/// Splits a stream into lines on `\n` or `\r` (a progress bar's redraw is a line too), skipping empty ones; a stretch longer than
/// [`MAX_PENDING`] without a line end is sent cut, and the rest of it up to the next line end is dropped.
fn read_lines(
    mut stream: Box<dyn Read + Send>,
    stderr: bool,
    tx: &mpsc::Sender<(bool, Vec<u8>, bool)>,
) {
    let mut buf = [0u8; 4096];
    let mut line = Vec::new();
    let mut skipping = false;
    loop {
        let n = match stream.read(&mut buf) {
            Ok(0) => break,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => {
                // Invalidate a prior result too when the rest of stdout could not be read.
                let _ = tx.send((stderr, line, true));
                return;
            }
            Ok(n) => n,
        };
        for &b in &buf[..n] {
            if b == b'\n' || b == b'\r' {
                if !skipping && !line.iter().all(u8::is_ascii_whitespace) {
                    let _ = tx.send((stderr, std::mem::take(&mut line), false));
                }
                line.clear();
                skipping = false;
            } else if !skipping {
                line.push(b);
                if line.len() > MAX_PENDING {
                    let _ = tx.send((stderr, std::mem::take(&mut line), true));
                    skipping = true;
                }
            }
        }
    }
    if !skipping && !line.iter().all(u8::is_ascii_whitespace) {
        let _ = tx.send((stderr, line, false));
    }
}

/// A line as it is sent: control characters other than tabs removed, at most [`MAX_LINE`] bytes (cut on a character boundary), and
/// whether it was cut.
fn bound_line(text: &str) -> (String, bool) {
    let clean: String = text
        .chars()
        .filter(|c| *c == '\t' || !c.is_control())
        .collect();
    if clean.len() <= MAX_LINE {
        return (clean, false);
    }
    let mut end = MAX_LINE;
    while !clean.is_char_boundary(end) {
        end -= 1;
    }
    (clean[..end].to_string(), true)
}

fn record(
    events: Option<&crate::daemon::EventSink>,
    hook: &FinishedFn,
    f: v1::AgentSelfUpdateFinished,
    executable: Option<&Path>,
) {
    hook(&f, executable);
    if let Some(events) = events {
        events.record_bodies(vec![Body::AgentSelfUpdateFinished(f)]);
    }
}

fn coded(code: ErrorCode, kind: &str) -> Error {
    Error::new(code).with("kind", kind.chars().take(64).collect::<String>().as_str())
}

/// An update id this node makes (`su-<ms>-<n>`), so a marker's file name is never taken as anything else.
fn valid_id(id: &str) -> bool {
    id.len() <= 64
        && id.strip_prefix("su-").is_some_and(|rest| {
            rest.bytes().next().is_some_and(|b| b.is_ascii_digit())
                && rest.bytes().all(|b| b.is_ascii_digit() || b == b'-')
        })
}

/// Lets go of the node's one install slot when dropped.
struct Release(Arc<AtomicBool>);

impl Drop for Release {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_cleaned_and_bounded_on_a_character_boundary() {
        assert_eq!(
            bound_line("a\tb\u{1b}[31mc\u{7}"),
            ("a\tb[31mc".to_string(), false)
        );
        let long = "é".repeat(400);
        let (cut, was) = bound_line(&long);
        assert!(was && cut.len() <= MAX_LINE && cut.chars().all(|c| c == 'é'));
    }

    #[test]
    fn a_read_error_marks_an_incomplete_check_even_after_a_complete_line() {
        struct Broken;
        impl Read for Broken {
            fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
                Err(std::io::ErrorKind::BrokenPipe.into())
            }
        }
        for bytes in [b"current".as_slice(), b"current\n".as_slice()] {
            let (tx, rx) = mpsc::channel();
            read_lines(Box::new(bytes.chain(Broken)), false, &tx);
            drop(tx);
            assert!(rx.into_iter().last().is_some_and(|(_, _, cut)| cut));
        }
    }

    #[test]
    fn lines_end_at_either_line_end_and_an_endless_one_is_cut_once() {
        let (tx, rx) = mpsc::channel();
        let mut input = b"one\r\ntwo\rthree\n\n  \n".to_vec();
        input.extend(std::iter::repeat_n(b'x', MAX_PENDING + 100));
        input.extend(b"\nlast");
        read_lines(Box::new(std::io::Cursor::new(input)), true, &tx);
        drop(tx);
        let got: Vec<_> = rx.into_iter().collect();
        let texts: Vec<_> = got.iter().map(|(_, l, _)| l.len()).collect();
        assert_eq!(&got[0].1, b"one");
        assert_eq!(&got[1].1, b"two");
        assert_eq!(&got[2].1, b"three");
        assert_eq!(texts[3], MAX_PENDING + 1);
        assert!(got[3].2, "the endless line is cut");
        assert_eq!(&got[4].1, b"last");
        assert_eq!(got.len(), 5);
        assert!(got.iter().all(|(stderr, _, _)| *stderr));
    }

    /// `agents.self_update = on | off`, default on; `agents.install = off` and a typo switch it off too (a typo never widens).
    #[test]
    fn the_machine_policy_decides_whether_self_updates_are_offered() {
        let dir =
            std::env::temp_dir().join(format!("agora-self-update-policy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(crate::daemon::POLICY_FILE);
        let _ = std::fs::remove_file(&file);
        assert!(offered_for(Some(&dir)), "no policy file: on");
        for (text, on) in [
            ("agents.self_update = on\n", true),
            ("agents.self_update = off\n", false),
            ("agents.self_update = maybe\n", false),
            ("agents.install = off\n", false),
        ] {
            std::fs::write(&file, text).unwrap();
            assert_eq!(offered_for(Some(&dir)), on, "{text}");
        }
        assert!(!offered_for(None));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_output_queue_drops_past_its_bound_and_hands_out_oldest_first() {
        let q = OutputQueue::default();
        for seq in 1..=(QUEUED_LINES as u64 + 10) {
            q.push(v1::AgentSelfUpdateOutput {
                seq,
                ..Default::default()
            });
        }
        let first = q.take(3);
        assert_eq!(first.iter().map(|l| l.seq).collect::<Vec<_>>(), [1, 2, 3]);
        let rest = q.take(usize::MAX);
        assert_eq!(rest.len(), QUEUED_LINES - 3);
        assert_eq!(rest.last().map(|l| l.seq), Some(QUEUED_LINES as u64));
        q.push(v1::AgentSelfUpdateOutput::default());
        q.clear();
        assert!(q.take(10).is_empty());
    }

    #[test]
    fn only_the_node_own_update_ids_are_taken_from_markers() {
        assert!(valid_id("su-1796888100000-3"));
        for bad in [
            "",
            "su-",
            "x-1",
            "su-1/../x",
            "su-1 2",
            &format!("su-{}", "1".repeat(70)),
        ] {
            assert!(!valid_id(bad), "{bad}");
        }
    }
}
