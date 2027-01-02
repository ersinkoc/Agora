//! t-6088 B: a terminal agent's launch in two steps. [`Supervisor::plan_terminal`] judges and prepares it under the supervisor's lock
//! (every check a launch makes); [`SpawnPlan::spawn`] starts its process (the node's own spawn, or the holder's over its link) and
//! needs no lock, so a start no longer holds every other command for the length of a spawn.

use super::lifecycle::{program_missing_from, restart_needed};
use super::*;

/// Where [`NativeClaudeHooks`] reads the version of the program a start selected.
#[derive(Debug, Clone)]
pub(super) enum VersionFrom {
    /// Asked of the program (`--version`), where the tool runs its hooks in PowerShell.
    Program,
    /// The program file's own version information, when it names this product (t-19338), where the tool has its Git Bash.
    File { product: String },
}

/// Other settings for a tool new enough, considered again for each new Windows process: the PowerShell hooks (t-6723), or the hooks the
/// tool starts without a shell (t-19338).
#[derive(Debug, Clone)]
pub(super) struct NativeClaudeHooks {
    pub(super) floor: [u32; 3],
    pub(super) version: VersionFrom,
    pub(super) bash_env: String,
    pub(super) base_args: Vec<String>,
    pub(super) native_args: Vec<String>,
    pub(super) path: PathBuf,
    pub(super) settings: String,
    pub(super) session_commands: Vec<String>,
}

impl NativeClaudeHooks {
    fn for_spawn(&self, cfg: &mut PtyConfig) -> Option<Vec<String>> {
        if launch_env(cfg, "PATH") != std::env::var_os("PATH") {
            return None;
        }
        let bash = launch_env(cfg, &self.bash_env);
        use agora_platform::StatusLineShell::{GitBash, PowerShell};
        let shell = agora_platform::status_line_shell(true, bash.as_deref());
        if !matches!(
            (&self.version, shell),
            (VersionFrom::Program, Some(PowerShell(_)))
                | (VersionFrom::File { .. }, Some(GitBash(_)))
        ) {
            return None;
        }
        let program = cfg.argv.first()?;
        let path = Path::new(program);
        let executable = if path.is_absolute() {
            path.to_path_buf()
        } else if path.file_name()? == path.as_os_str() {
            crate::doctor::locate(program)?
        } else {
            return None;
        };
        // A wrapper may select a different binary when the actual arguments are used.
        if !executable.is_absolute()
            || !executable
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        {
            return None;
        }
        let selected = executable.to_str()?.to_owned();
        let commands = self.select(&mut cfg.argv, || match &self.version {
            VersionFrom::Program => self.probe(&executable),
            VersionFrom::File { product } => agora_platform::program_version(&executable)
                .filter(|said| said.product == *product)
                .map(|said| said.version),
        })?;
        cfg.argv[0] = selected;
        Some(commands)
    }

    fn probe(&self, executable: &Path) -> Option<[u32; 3]> {
        let mut cmd = std::process::Command::new(executable);
        cmd.arg("--version")
            .env_clear()
            .current_dir(self.path.parent()?);
        // Keep Windows runtime discovery without handing the probe a launch's logins or report token.
        if let Some(root) = std::env::var_os("SystemRoot") {
            cmd.env("SystemRoot", root);
        }
        agora_platform::no_console_window(&mut cmd);
        let (status, bytes) =
            crate::doctor::output_within(cmd, Duration::from_secs(2), 256).ok()?;
        if !status.success() || bytes.len() == 256 {
            return None;
        }
        claude_version(&bytes)
    }

    fn select(
        &self,
        argv: &mut [String],
        version: impl FnOnce() -> Option<[u32; 3]>,
    ) -> Option<Vec<String>> {
        let len = self.base_args.len();
        if len == 0 || len != self.native_args.len() {
            return None;
        }
        let mut matches = argv
            .get(1..)?
            .windows(len)
            .enumerate()
            .filter(|(_, args)| *args == self.base_args);
        let (index, _) = matches.next()?;
        if matches.next().is_some() || version()? < self.floor {
            return None;
        }
        agora_platform::write_private(&self.path, self.settings.as_bytes()).ok()?;
        argv[index + 1..index + 1 + len].clone_from_slice(&self.native_args);
        Some(self.session_commands.clone())
    }
}

fn claude_version(output: &[u8]) -> Option<[u32; 3]> {
    let version = std::str::from_utf8(output).ok()?.trim();
    let version = version.strip_suffix(" (Claude Code)").unwrap_or(version);
    let mut parts = version.split('.');
    let mut number = || {
        let part = parts.next()?;
        if !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        part.parse::<u32>().ok()
    };
    let version = [number()?, number()?, number()?];
    parts.next().is_none().then_some(version)
}

fn launch_env(cfg: &PtyConfig, name: &str) -> Option<std::ffi::OsString> {
    cfg.env
        .iter()
        .rev()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| std::ffi::OsString::from(value))
        .or_else(|| {
            (!cfg.env_remove.iter().any(|key| {
                if let Some(prefix) = key.strip_suffix('*') {
                    name.get(..prefix.len())
                        .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
                } else {
                    key.eq_ignore_ascii_case(name)
                }
            }))
            .then(|| std::env::var_os(name))
            .flatten()
        })
}

/// What [`Supervisor::plan_terminal`] found, for [`SpawnPlan::spawn`].
pub(super) struct Planned {
    pub(super) id: AgentId,
    pub(super) kind: String,
    /// The confinement's level, for a refusal.
    pub(super) level: &'static str,
    /// The process's whole configuration. Its environment holds the kind's logins (ADR-0084), and its descriptor a login passed on
    /// one (ADR-0162 (b)): never printed ([`SpawnPlan`]'s `Debug`), and dropped with the plan, the descriptor closed with it.
    pub(super) cfg: PtyConfig,
    /// The holder to start it through (ADR-0079), when it may run there.
    pub(super) holder: Option<Arc<HolderHub>>,
    /// ADR-0160 Amendment A (t-6584 step 4): the holder to ask to run a confined terminal agent's step (`sandbox.hold = on`), so it
    /// outlives the node; it is started by the node when the holder cannot.
    pub(super) confined_holder: Option<Arc<HolderHub>>,
    /// This node's holders, wherever this start runs: none may still have a copy of the agent.
    pub(super) keepers: Option<Arc<HolderHub>>,
    pub(super) terminal: TerminalOptions,
    pub(super) launch_file: Option<crate::gitconfig::LaunchFile>,
    pub(super) scoped: bool,
    pub(super) report_token: Option<String>,
    pub(super) open_only: Option<String>,
    /// ADR-0190: the protocol version this launch speaks as a host.
    pub(super) host_protocol: Option<u32>,
    pub(super) native_claude_hooks: Option<NativeClaudeHooks>,
    pub(super) namespaced: bool,
    /// ADR-0050 Amendment D (t-10581 S3): the arguments naming a confined run's hooks file granted by handle (Windows). A start whose
    /// grant is refused ([`agora_platform::hook_grant_refused`]) is made once more without them and without the grant, with the same
    /// identity and confinement otherwise, and without its report token: its state is read from its screen.
    pub(super) hook_fallback: Option<Vec<String>>,
    /// The kind's program and where it may be installed, for a start that failed (`agent.program_missing`).
    pub(super) program: Option<(String, Vec<PathBuf>)>,
    /// Whether the terminal records when its process started (#925, [`TerminalHandle::started_after`]).
    pub(super) stamp: bool,
    /// t-6465: told of the process as it is spawned.
    pub(super) spawned: Option<ProcessHook>,
    /// t-10311: a forked resume or restart, `(the id the node chose, the id it forks)`, and the hook told of it before the spawn.
    pub(super) fork: Option<(String, String)>,
    pub(super) fork_hook: Option<ForkHook>,
    /// t-13884: the files its command line names that a take-up still owes the agent's folder.
    pub(super) owed: Option<Arc<super::helpers::OwedFiles>>,
    /// t-10842: the id its process is written down under ([`Self::spawned`]) when it is not the agent's: a terminal sign-in's own
    /// (`signin-agent-N`), so its process is never taken for the waiting agent's.
    pub(super) recorded_as: Option<AgentId>,
}

/// t-6088 B: a terminal agent's launch judged and prepared under the supervisor's lock, to spawn without it. Dropped without being
/// spawned (a start refused or abandoned in between), it takes back the private temp folder its profile made and drops its
/// configuration: the launch's Git file is removed and a login's descriptor closed.
#[must_use]
pub(crate) struct SpawnPlan {
    planned: Option<Box<Planned>>,
    temp: crate::sandbox::TempBefore,
}

impl std::fmt::Debug for SpawnPlan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The configuration's environment holds logins: only what names the launch is shown.
        let mut d = f.debug_struct("SpawnPlan");
        if let Some(p) = &self.planned {
            d.field("id", &p.id)
                .field("kind", &p.kind)
                .field("held", &p.holder.is_some());
        }
        d.finish_non_exhaustive()
    }
}

impl SpawnPlan {
    pub(super) fn new(planned: Planned, temp: crate::sandbox::TempBefore) -> Self {
        Self {
            planned: Some(Box::new(planned)),
            temp,
        }
    }

    /// The environment names the launch takes out of what the node inherited (a test reads them).
    #[cfg(all(test, unix))]
    pub(super) fn env_removed(&self) -> Vec<String> {
        self.planned
            .as_ref()
            .map(|p| p.cfg.env_remove.clone())
            .unwrap_or_default()
    }

    /// The command line of the launch (a test reads it).
    #[cfg(all(test, unix))]
    pub(super) fn argv(&self) -> Vec<String> {
        self.planned
            .as_ref()
            .map(|p| p.cfg.argv.clone())
            .unwrap_or_default()
    }

    /// Whether the launch goes through its own scope's helper, and the program it starts (a test reads them).
    #[cfg(test)]
    pub(super) fn scoped_start(&self) -> Option<(bool, String)> {
        self.planned
            .as_ref()
            .map(|p| (p.scoped, p.cfg.argv.first().cloned().unwrap_or_default()))
    }

    /// The terminal records when its process started ([`TerminalHandle::started_after`], taken right before the spawn).
    pub(super) fn stamped(mut self) -> Self {
        if let Some(p) = &mut self.planned {
            p.stamp = true;
        }
        self
    }

    /// t-10842: its process is written down under `id` (a terminal sign-in's own), not the agent's it was planned for.
    pub(super) fn recorded_as(mut self, id: AgentId) -> Self {
        if let Some(p) = &mut self.planned {
            p.recorded_as = Some(id);
        }
        self
    }

    /// t-10311: the run is a forked resume or restart ([`NextSession::Forked`]): its id is written down before the spawn.
    pub(super) fn forked(mut self, next: &NextSession) -> Self {
        if let (Some(p), NextSession::Forked { session, from }) = (&mut self.planned, next) {
            p.fork = Some((session.clone(), from.clone()));
        }
        self
    }

    /// t-13884: a restart of an agent taken up starts only once the files its command line names are written.
    pub(super) fn owing(mut self, owed: Option<Arc<super::helpers::OwedFiles>>) -> Self {
        if let Some(p) = &mut self.planned {
            p.owed = owed;
        }
        self
    }

    /// Starts the process, without the supervisor's lock: through the holder when the plan says so and it can (ADR-0079), else by the
    /// node itself. A start that fails takes back the private temp folder its profile made.
    pub(crate) fn spawn(
        mut self,
        folder: Option<&agora_platform::HeldFolder>,
    ) -> Result<TerminalHandle, SupervisorError> {
        // Refused while the plan is whole, so its drop takes back what it made.
        if let Some(p) = &self.planned {
            if let Some(owed) = &p.owed {
                owed.settled(&p.id)?;
            }
        }
        let Some(mut planned) = self.planned.take() else {
            // A plan is spawned once: `spawn` takes it by value.
            return Err(SupervisorError::Spawn("spawned twice".into()));
        };
        let native_session_hooks = if planned.report_token.is_some() {
            planned
                .native_claude_hooks
                .take()
                .and_then(|native| native.for_spawn(&mut planned.cfg))
        } else {
            None
        };
        let before = SystemTime::now();
        let before_ms = before
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
        let stamp = planned.stamp;
        // t-6465: the process is written down before the spawn returns (so before any answer), whoever started it.
        let told = planned.spawned.clone().map(|hook| {
            let id = planned.recorded_as.clone();
            (hook, id.unwrap_or_else(|| planned.id.clone()))
        });
        // t-10976: where the start can say the pid before the agent's program runs (Linux, through the start step), it is written
        // down then, and on disk before the program runs: a node killed in between leaves a step that ends, never an agent of no
        // record. Elsewhere the spawn's return below writes it, as before.
        let noted_early = Arc::new(std::sync::atomic::AtomicBool::new(false));
        if let Some((hook, id)) = &told {
            let (hook, id, noted) = (Arc::clone(hook), id.clone(), Arc::clone(&noted_early));
            planned.cfg.spawned = Some(agora_platform::SpawnedHook(Arc::new(move |pid| {
                hook(&id, pid, before_ms);
                crate::spawn_record::flush_noted();
                noted.store(true, std::sync::atomic::Ordering::SeqCst);
            })));
        }
        // t-10311: a forked run's id is written down before its process exists, so a node that ends before its tick records the run
        // still left it for the node that takes the run up.
        let fork =
            planned
                .fork_hook
                .clone()
                .zip(planned.fork.clone())
                .map(|(hook, (session, from))| {
                    hook(
                        &planned.id,
                        ForkLaunch::Starting {
                            session: &session,
                            from: &from,
                        },
                    );
                    (hook, planned.id.clone(), session)
                });
        let started = spawn_planned(*planned, folder);
        if started.is_err() {
            self.temp.take_back();
            if let Some((hook, id, session)) = &fork {
                hook(id, ForkLaunch::Failed { session });
            }
        }
        if let (Ok(t), Some((hook, id))) = (&started, told) {
            if !noted_early.load(std::sync::atomic::Ordering::SeqCst) {
                hook(&id, t.pid(), before_ms);
            }
        }
        started.map(|t| {
            let t = t.with_native_session_hooks(native_session_hooks);
            if stamp {
                t.started_after(before)
            } else {
                t
            }
        })
    }
}

impl Drop for SpawnPlan {
    fn drop(&mut self) {
        // Never spawned: what its profile made is taken back (its configuration drops with it).
        if self.planned.take().is_some() {
            self.temp.take_back();
        }
    }
}

/// t-10581 S3: `cfg` made into the same launch without its hooks file: its arguments out ([`without_args`]), no grant, and (`reports`,
/// not a host-mode run) no report socket or token, so a run without hooks reports nothing. False, `cfg` unchanged, when the arguments
/// are not in it.
fn without_hooks_file(cfg: &mut PtyConfig, args: &[String], reports: bool) -> bool {
    if !without_args(&mut cfg.argv, args) {
        return false;
    }
    if let Some(profile) = &mut cfg.sandbox {
        profile.hook_settings = None;
    }
    if reports {
        cfg.env
            .retain(|(k, _)| !super::REPORT_ENV.contains(&k.as_str()));
    }
    true
}

/// t-10581 S3: takes `args` (the hooks file's arguments, as the launch added them, in one run) out of `argv`; false, with `argv` as it
/// was, when they are not there as one run.
fn without_args(argv: &mut Vec<String>, args: &[String]) -> bool {
    if args.is_empty() {
        return false;
    }
    match argv.windows(args.len()).position(|w| w == args) {
        Some(at) => {
            argv.drain(at..at + args.len());
            true
        }
        None => false,
    }
}

fn spawn_planned(
    p: Planned,
    folder: Option<&agora_platform::HeldFolder>,
) -> Result<TerminalHandle, SupervisorError> {
    let asked = p.kind != crate::manifests::SHELL_KIND;
    let hub = p
        .holder
        .clone()
        .or_else(|| p.confined_holder.clone().filter(|_| asked));
    // ADR-0202 decision 1: refused before a route is chosen, so the agent never runs in the node only because its holder is slow.
    super::launch::keeper_answers(hub.as_ref())?;
    super::launch::no_copy_in_a_keeper(p.keepers.as_ref(), &p.id)?;
    spawn_routed(p, folder, hub.as_ref()).map_err(|e| super::launch::unless_late(hub.as_ref(), e))
}

fn spawn_routed(
    p: Planned,
    folder: Option<&agora_platform::HeldFolder>,
    asked: Option<&Arc<crate::holder::HolderHub>>,
) -> Result<TerminalHandle, SupervisorError> {
    let Planned {
        id,
        kind,
        level,
        mut cfg,
        holder,
        confined_holder,
        keepers: _,
        terminal,
        launch_file,
        scoped,
        mut report_token,
        open_only,
        host_protocol,
        native_claude_hooks: _,
        namespaced,
        hook_fallback,
        program,
        stamp: _,
        spawned: _,
        fork: _,
        fork_hook: _,
        owed: _,
        recorded_as: _,
    } = p;
    if let Some(hub) = &holder {
        let terminal_agent = kind != crate::manifests::SHELL_KIND;
        if let Some(started) =
            Supervisor::launch_held(hub, terminal, &id, terminal_agent, &cfg, folder)
        {
            return started.map(|t| {
                give_token(hub, &id, &t, report_token.as_deref());
                t.scoped(scoped)
                    .with_run_tokens(report_token, open_only)
                    .with_host_protocol(host_protocol)
            });
        }
    }
    // ADR-0160 Amendment A: a confined terminal agent asks the holder to run its step first; the holder keeps it (it outlives the
    // node), or it cannot (`NotHere`) and the node started it itself in the same start, or the start failed.
    let mut here = None;
    // ADR-0160 Amendments C and D (t-11636 slice 4b, on since step D behind Windows confinement): on Windows the holder keeps a confined agent
    // it started under the node's token. `NotTried` (not asked, or confirmed gone) goes on as before.
    if let Some(hub) = confined_holder
        .as_ref()
        .filter(|_| kind != crate::manifests::SHELL_KIND)
    {
        match Supervisor::launch_kept_confined(hub, terminal, &id, &cfg, folder) {
            super::lifecycle::HeldConfined::Kept(t) => {
                give_token(hub, &id, &t, report_token.as_deref());
                return Ok((*t)
                    .with_launch_file(launch_file)
                    .scoped(scoped)
                    .with_run_tokens(report_token, open_only)
                    .with_host_protocol(host_protocol));
            }
            super::lifecycle::HeldConfined::Here(started) => here = Some(started),
            super::lifecycle::HeldConfined::NotTried => {}
        }
    }
    if let Some(hub) = confined_holder
        .as_ref()
        .filter(|_| here.is_none() && kind != crate::manifests::SHELL_KIND)
    {
        match Supervisor::launch_held_confined(hub, terminal, &id, &cfg, folder) {
            super::lifecycle::HeldConfined::Kept(t) => {
                give_token(hub, &id, &t, report_token.as_deref());
                // t-6584 step 5: recorded as checked (`launch_held_confined` checked these namespaces), for the next node's take-up.
                return Ok((*t)
                    .confined_in_holder(agora_platform::namespaces_planned(&cfg))
                    .with_launch_file(launch_file)
                    .scoped(scoped)
                    .with_run_tokens(report_token, open_only)
                    .with_host_protocol(host_protocol));
            }
            super::lifecycle::HeldConfined::Here(started) => here = Some(started),
            super::lifecycle::HeldConfined::NotTried => {}
        }
    }
    // A route not taken because the holder did not answer its question is no reason to start the agent here.
    if here.is_none() {
        super::launch::keeper_answers(asked)?;
    }
    let mut started = match (here, folder) {
        (Some(started), _) => started,
        (None, Some(f)) => agora_platform::spawn_in(&cfg, f),
        (None, None) => spawn(&cfg),
    };
    // ADR-0050 Amendment D: "the launch uses screen detection without the settings argument". Nothing of the refused start ran.
    if let (Err(e), Some(args)) = (&started, &hook_fallback) {
        if agora_platform::hook_grant_refused(e)
            && without_hooks_file(&mut cfg, args, host_protocol.is_none())
        {
            let why = e
                .get_ref()
                .and_then(|inner| inner.downcast_ref::<agora_platform::HookGrantRefused>())
                .map_or(e.kind(), |r| r.0.kind());
            // Operational log, not UI text.
            crate::log_line!(
                "hooks: {} starts without its hooks file, on its screen: its grant was refused ({why:?}: {e})",
                id.as_str()
            );
            if host_protocol.is_none() {
                // The independent browser token remains open-only.
                report_token = None;
            }
            started = match folder {
                Some(f) => agora_platform::spawn_in(&cfg, f),
                None => spawn(&cfg),
            };
        }
    }
    // t-12416: the agent's own folder (the one its launch was made with), to say where a refused start's file or folder lies.
    let own_folder = cfg.cwd.clone();
    // The process has its configuration (or failed to start): the logins in it are dropped now, not when the caller lets go.
    drop(cfg);
    let pty = started.map_err(|e| {
        if agora_platform::folder_moved(&e) {
            return SupervisorError::FolderMoved;
        }
        if agora_platform::batch_argument_refused(&e) {
            return SupervisorError::BatchArgumentRefused;
        }
        if agora_platform::out_of_terminals(&e) {
            crate::log_line!("agent start failed: {:?}", e.to_string());
            return SupervisorError::ResourceLimit {
                resource: "terminals",
                limit: agora_platform::terminals_limit().unwrap_or_default(),
            };
        }
        // A folder the confinement cannot keep closed (a broad write grant, ADR-0050 Amendment B, 4) or whose label cannot be set
        // (2) is refused before the agent starts: `agent.sandbox_unavailable` with the reason, not an internal error.
        match agora_platform::sandbox_refusal(&e) {
            Some(why) => match agora_platform::sandbox_refusal_path(&e) {
                Some(at) => {
                    let place = super::RefusedPlace::of(at, at.is_file(), own_folder.as_deref());
                    SupervisorError::SandboxRefusedAt(kind.clone(), level, why.token(), place)
                }
                None => SupervisorError::SandboxRefused(kind.clone(), level, why.token()),
            },
            None => restart_needed(
                &kind,
                namespaced && agora_platform::program_replaced(std::process::id()),
                program_missing_from(
                    &kind,
                    program.as_ref(),
                    SupervisorError::spawn_in_folder(&e, own_folder.as_deref()),
                ),
            ),
        }
    })?;
    TerminalHandle::start(pty, terminal)
        .map(|t| {
            t.with_launch_file(launch_file)
                .scoped(scoped)
                .with_run_tokens(report_token, open_only)
                .with_host_protocol(host_protocol)
        })
        .map_err(|e| SupervisorError::at_start(&e))
}

/// ADR-0118 Amendment E: gives the holder that just started (and kept) `id` its run's report token, so the next node's take-up of
/// the run keeps it. Only a holder of link version 9 is sent one; on the session that made the start, or the holder refuses it and
/// the run is read from its screen after a take-up, as before. A host-mode run's token is given too: the ledger keeps the mode beside
/// it (ADR-0190 Amendment D). Nothing of the token is logged.
fn give_token(
    hub: &crate::holder::HolderHub,
    id: &AgentId,
    t: &TerminalHandle,
    token: Option<&str>,
) {
    let Some(token) = token.and_then(crate::holder_link::ReportToken::from_hex) else {
        return;
    };
    let Some(session) = hub.holding(id.as_str()) else {
        return;
    };
    if let Err(e) = session.run_token(id.as_str(), t.pid(), &token) {
        // Operational log, not UI text: the refusal, never the token.
        crate::log_line!("holder: {} keeps no report token ({e})", id.as_str());
    }
}

/// t-6088 B2: an adapter agent's launch judged and prepared under the supervisor's lock ([`Supervisor::prepare_launch`]): everything
/// [`launch_adapter`] needs, to run without it ([`Self::start`]: the adapter's process, its `initialize` and its session's start,
/// seconds for a real agent). Dropped without being started, it takes back the private temp folder its profile made, and its Git file
/// and logins go with it.
#[must_use]
pub(crate) struct AdapterPlan {
    planned: Option<Box<AdapterPlanned>>,
    temp: crate::sandbox::TempBefore,
}

pub(super) struct AdapterPlanned {
    pub(super) id: AgentId,
    pub(super) kind: String,
    pub(super) holder: Option<Arc<HolderHub>>,
    pub(super) spec: agora_adapters::manifest::AdapterSpec,
    /// `None`: looked for when the plan is started, without the supervisor's lock.
    pub(super) checkout_root: Option<PathBuf>,
    pub(super) worktree: PathBuf,
    /// The session a resume continues (t-6088 B3); `None` for a start.
    pub(super) resume: Option<String>,
    /// The selected folder a resume holds (F1021): where its path must lead before and after the adapter starts.
    pub(super) folder: Option<agora_platform::HeldFolder>,
    pub(super) sandbox: Option<agora_platform::Sandbox>,
    pub(super) mesh: Option<agora_adapters::inject::Endpoint>,
    /// The adapter's logins and its account's folder (ADR-0084, ADR-0134): never printed ([`AdapterPlan`]'s `Debug`).
    pub(super) credentials: Vec<(String, String)>,
    pub(super) git_config: Option<crate::gitconfig::LaunchFile>,
    pub(super) runner: Option<PathBuf>,
    pub(super) enforceable: bool,
    /// ADR-0160 Amendment A (t-6584 step 6): the owner's `sandbox.hold`: a confined adapter asks the holder to run its start step.
    pub(super) hold: bool,
    /// The kind's program and where it may be installed, for a start that failed (`agent.program_missing`).
    pub(super) program: Option<(String, Vec<PathBuf>)>,
}

impl std::fmt::Debug for AdapterPlan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Its logins are in `credentials`: only what names the launch is shown.
        let mut d = f.debug_struct("AdapterPlan");
        if let Some(p) = &self.planned {
            d.field("id", &p.id)
                .field("kind", &p.kind)
                .field("held", &p.holder.is_some());
        }
        d.finish_non_exhaustive()
    }
}

impl AdapterPlan {
    pub(super) fn new(planned: AdapterPlanned, temp: crate::sandbox::TempBefore) -> Self {
        Self {
            planned: Some(Box::new(planned)),
            temp,
        }
    }

    /// Starts the adapter and opens its session, without the supervisor's lock. A start that fails ends what it started
    /// ([`launch_adapter`]) and takes back the private temp folder its profile made.
    ///
    /// t-15569: `starting` is told which process the adapter is as soon as it runs, before its session is asked for.
    pub(crate) fn start(
        mut self,
        starting: &super::start::StartingMark,
    ) -> Result<super::launch::Launched, SupervisorError> {
        let Some(p) = self.planned.take() else {
            return Err(SupervisorError::Spawn("started twice".into()));
        };
        let AdapterPlanned {
            id,
            kind,
            holder,
            spec,
            checkout_root,
            worktree,
            resume,
            folder,
            sandbox,
            mesh,
            credentials,
            git_config,
            runner,
            enforceable,
            hold,
            program,
        } = *p;
        let checkout_root =
            checkout_root.unwrap_or_else(|| super::helpers::adapter_root(&worktree));
        let started = super::launch::launch_adapter(
            &id,
            holder.as_ref(),
            &spec,
            &checkout_root,
            &worktree,
            resume.as_deref(),
            sandbox,
            mesh.as_ref(),
            credentials,
            folder.as_ref(),
            git_config,
            runner.as_deref(),
            enforceable,
            hold,
            &|pid| starting.adapter_runs(pid),
        )
        .map_err(|e| program_missing_from(&kind, program.as_ref(), e));
        if started.is_err() {
            self.temp.take_back();
        }
        started
    }
}

impl Drop for AdapterPlan {
    fn drop(&mut self) {
        if self.planned.take().is_some() {
            self.temp.take_back();
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// t-10581 S3: the hooks file's arguments come out as the one run they were added as; anything else leaves the launch as it was.
    #[test]
    fn a_refused_hooks_grant_takes_out_exactly_the_files_arguments() {
        let v = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let mut argv = v(&[
            "claude",
            "--settings",
            "a.json",
            "--model",
            "x",
            "--settings",
            "b.json",
        ]);
        assert!(without_args(&mut argv, &v(&["--settings", "b.json"])));
        assert_eq!(argv, v(&["claude", "--settings", "a.json", "--model", "x"]));
        assert!(!without_args(&mut argv, &v(&["--settings", "c.json"])));
        assert!(!without_args(&mut argv, &[]));
        assert_eq!(argv, v(&["claude", "--settings", "a.json", "--model", "x"]));
    }

    /// t-10581 S3: the launch a refused grant starts instead: the same, without the file's arguments, its grant, and its report socket
    /// and token; the confinement's other parts and the environment are kept.
    #[test]
    fn a_launch_without_its_hooks_file_keeps_everything_else() {
        let v = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let mut cfg = PtyConfig::new(v(&["claude", "--settings", "h.json", "--model", "x"]));
        let mut profile = agora_platform::Sandbox::new(vec!["r".into()], vec!["w".into()]);
        profile.hook_settings = Some(agora_platform::HookSettings::default());
        cfg.sandbox = Some(profile);
        cfg.env = vec![
            (super::super::REPORT_SOCKET_ENV.into(), "s".into()),
            (super::super::REPORT_TOKEN_ENV.into(), "t".into()),
            (super::super::HOOK_TOOL_ENV.into(), "tool_name".into()),
            ("KEEP".into(), "1".into()),
        ];
        let mut planned = cfg.clone();
        assert!(without_hooks_file(
            &mut planned,
            &v(&["--settings", "h.json"]),
            true
        ));
        assert_eq!(planned.argv, v(&["claude", "--model", "x"]));
        let profile = planned.sandbox.as_ref().unwrap();
        assert!(profile.hook_settings.is_none());
        assert_eq!(profile.read, vec![std::path::PathBuf::from("r")]);
        assert_eq!(planned.env, vec![("KEEP".to_string(), "1".to_string())]);
        // A host-mode run keeps its host variables.
        let mut host = cfg.clone();
        assert!(without_hooks_file(
            &mut host,
            &v(&["--settings", "h.json"]),
            false
        ));
        assert_eq!(host.env.len(), 4);
        // Not there as one run: nothing changes.
        let mut other = cfg.clone();
        assert!(!without_hooks_file(
            &mut other,
            &v(&["--settings", "x.json"]),
            true
        ));
        assert_eq!(other.argv, cfg.argv);
        assert!(other.sandbox.unwrap().hook_settings.is_some());
    }

    #[test]
    fn the_native_hook_probe_requires_an_unambiguous_stable_version() {
        assert_eq!(
            claude_version(b"2.1.348 (Claude Code)\r\n"),
            Some([2, 1, 348])
        );
        assert_eq!(claude_version(b"2.1.309\n"), Some([2, 1, 309]));
        for output in [
            "2.1.348-beta",
            "2..348",
            "2.1.348.1",
            "other 2.1.348",
            "2.1.348\nother",
        ] {
            assert_eq!(claude_version(output.as_bytes()), None);
        }
    }

    /// t-19338: the settings without a shell go to the program whose own file names the product in a version not below the floor, and to
    /// no other. Any program with version information stands in for the tool; where there is none (not on Windows) or no Git Bash,
    /// nothing is chosen.
    #[test]
    fn the_direct_settings_are_for_the_named_product_from_its_version_on() {
        let program = std::env::var_os("SystemRoot")
            .map(|root| PathBuf::from(root).join("System32").join("cmd.exe"))
            .unwrap_or_default();
        let bash = agora_platform::status_line_shell(true, None);
        let (Some(said), Some(agora_platform::StatusLineShell::GitBash(_))) =
            (agora_platform::program_version(&program), bash)
        else {
            return;
        };
        let path = std::env::temp_dir().join(format!("agora-direct-{}.json", std::process::id()));
        let args = |file: &str| vec!["--settings".to_string(), file.to_string()];
        let file = path.to_string_lossy().into_owned();
        let chosen = |product: &str, floor: [u32; 3]| {
            let hooks = NativeClaudeHooks {
                floor,
                version: VersionFrom::File {
                    product: product.into(),
                },
                bash_env: "AGORA_TEST_NO_SUCH_BASH".into(),
                base_args: args("first.json"),
                native_args: args(&file),
                path: path.clone(),
                settings: "{}".into(),
                session_commands: vec!["line".into()],
            };
            let mut argv = vec![program.to_string_lossy().into_owned()];
            argv.extend(args("first.json"));
            let mut cfg = PtyConfig::new(argv);
            let commands = hooks.for_spawn(&mut cfg);
            let taken = cfg.argv[1..] == args(&file);
            assert_eq!(commands.is_some(), taken);
            assert!(taken || cfg.argv[1..] == args("first.json"));
            taken
        };
        let [major, minor, patch] = said.version;
        assert!(chosen(&said.product, said.version));
        assert!(!chosen(&said.product, [major, minor, patch + 1]));
        assert!(!chosen("Claude Code", said.version));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_restart_with_an_older_claude_leaves_the_native_settings_unused() {
        let path = std::env::temp_dir().join(format!(
            "agora-native-claude-restart-{}.json",
            std::process::id()
        ));
        let advance = || NativeClaudeHooks {
            floor: [2, 1, 309],
            version: VersionFrom::Program,
            bash_env: "CLAUDE_CODE_GIT_BASH_PATH".into(),
            base_args: vec!["--settings".into(), "status.json".into()],
            native_args: vec!["--settings".into(), path.to_string_lossy().into_owned()],
            path: path.clone(),
            settings: "{}".into(),
            session_commands: vec!["native SessionStart".into()],
        };
        let base = ["claude.exe", "--settings", "status.json"].map(str::to_owned);
        let mut initial = base.clone();
        let commands = advance().select(&mut initial, || Some([2, 1, 348]));
        assert_eq!(commands.unwrap(), ["native SessionStart"]);
        assert_eq!(initial[2], path.to_string_lossy());

        // The native file survives the node, while the new plan starts from the status file.
        assert!(path.is_file());
        let mut restarted = base.clone();
        assert!(advance()
            .select(&mut restarted, || Some([2, 1, 308]))
            .is_none());
        assert_eq!(restarted, base);
        let mut duplicate = base.clone().to_vec();
        duplicate.extend_from_slice(&base[1..]);
        assert!(advance()
            .select(&mut duplicate, || panic!(
                "ambiguous arguments must not probe"
            ))
            .is_none());
        std::fs::remove_file(path).unwrap();
    }
}
