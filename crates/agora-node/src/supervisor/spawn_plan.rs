//! t-6088 B: a terminal agent's launch in two steps. [`Supervisor::plan_terminal`] judges and prepares it under the supervisor's lock
//! (every check a launch makes); [`SpawnPlan::spawn`] starts its process (the node's own spawn, or the holder's over its link) and
//! needs no lock, so a start no longer holds every other command for the length of a spawn.

use super::lifecycle::{program_missing_from, restart_needed};
use super::*;

/// The native settings considered again for each new Windows process.
#[derive(Debug, Clone)]
pub(super) struct NativeClaudeHooks {
    pub(super) floor: [u32; 3],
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
        if !matches!(
            agora_platform::status_line_shell(true, bash.as_deref()),
            Some(agora_platform::StatusLineShell::PowerShell(_))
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
        let commands = self.select(&mut cfg.argv, || self.probe(&executable))?;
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
    pub(super) terminal: TerminalOptions,
    pub(super) launch_file: Option<crate::gitconfig::LaunchFile>,
    pub(super) scoped: bool,
    pub(super) report_token: Option<String>,
    /// ADR-0190: the protocol version this launch speaks as a host.
    pub(super) host_protocol: Option<u32>,
    pub(super) native_claude_hooks: Option<NativeClaudeHooks>,
    pub(super) namespaced: bool,
    /// The kind's program and where it may be installed, for a start that failed (`agent.program_missing`).
    pub(super) program: Option<(String, Vec<PathBuf>)>,
    /// Whether the terminal records when its process started (#925, [`TerminalHandle::started_after`]).
    pub(super) stamp: bool,
    /// t-6465: told of the process as it is spawned.
    pub(super) spawned: Option<ProcessHook>,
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

    /// The terminal records when its process started ([`TerminalHandle::started_after`], taken right before the spawn).
    pub(super) fn stamped(mut self) -> Self {
        if let Some(p) = &mut self.planned {
            p.stamp = true;
        }
        self
    }

    /// Starts the process, without the supervisor's lock: through the holder when the plan says so and it can (ADR-0079), else by the
    /// node itself. A start that fails takes back the private temp folder its profile made.
    pub(crate) fn spawn(
        mut self,
        folder: Option<&agora_platform::HeldFolder>,
    ) -> Result<TerminalHandle, SupervisorError> {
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
        let stamp = planned.stamp;
        // t-6465: the process is written down before the spawn returns (so before any answer), whoever started it.
        let told = planned
            .spawned
            .clone()
            .map(|hook| (hook, planned.id.clone()));
        let started = spawn_planned(*planned, folder);
        if started.is_err() {
            self.temp.take_back();
        }
        if let (Ok(t), Some((hook, id))) = (&started, told) {
            let before_ms = before
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
            hook(&id, t.pid(), before_ms);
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

fn spawn_planned(
    p: Planned,
    folder: Option<&agora_platform::HeldFolder>,
) -> Result<TerminalHandle, SupervisorError> {
    let Planned {
        id,
        kind,
        level,
        cfg,
        holder,
        confined_holder,
        terminal,
        launch_file,
        scoped,
        report_token,
        host_protocol,
        native_claude_hooks: _,
        namespaced,
        program,
        stamp: _,
        spawned: _,
    } = p;
    if let Some(hub) = &holder {
        let terminal_agent = kind != crate::manifests::SHELL_KIND;
        if let Some(started) =
            Supervisor::launch_held(hub, terminal, &id, terminal_agent, &cfg, folder)
        {
            return started.map(|t| {
                t.scoped(scoped)
                    .with_report_token(report_token)
                    .with_host_protocol(host_protocol)
            });
        }
    }
    // ADR-0160 Amendment A: a confined terminal agent asks the holder to run its step first; the holder keeps it (it outlives the
    // node), or it cannot (`NotHere`) and the node started it itself in the same start, or the start failed.
    let mut here = None;
    if let Some(hub) = confined_holder
        .as_ref()
        .filter(|_| kind != crate::manifests::SHELL_KIND)
    {
        match Supervisor::launch_held_confined(hub, terminal, &id, &cfg, folder) {
            super::lifecycle::HeldConfined::Kept(t) => {
                // t-6584 step 5: recorded as checked (`launch_held_confined` checked these namespaces), for the next node's take-up.
                return Ok((*t)
                    .confined_in_holder(agora_platform::namespaces_planned(&cfg))
                    .with_launch_file(launch_file)
                    .scoped(scoped)
                    .with_report_token(report_token)
                    .with_host_protocol(host_protocol));
            }
            super::lifecycle::HeldConfined::Here(started) => here = Some(started),
            super::lifecycle::HeldConfined::NotTried => {}
        }
    }
    let started = match (here, folder) {
        (Some(started), _) => started,
        (None, Some(f)) => agora_platform::spawn_in(&cfg, f),
        (None, None) => spawn(&cfg),
    };
    // The process has its configuration (or failed to start): the logins in it are dropped now, not when the caller lets go.
    drop(cfg);
    let pty = started.map_err(|e| {
        if agora_platform::folder_moved(&e) {
            return SupervisorError::FolderMoved;
        }
        if agora_platform::batch_argument_refused(&e) {
            return SupervisorError::BatchArgumentRefused;
        }
        // A folder the confinement cannot keep closed (a broad write grant, ADR-0050 Amendment B, 4) or whose label cannot be set
        // (2) is refused before the agent starts: `agent.sandbox_unavailable` with the reason, not an internal error.
        match agora_platform::sandbox_refusal(&e) {
            Some(why) => SupervisorError::SandboxRefused(kind.clone(), level, why.token()),
            None => restart_needed(
                &kind,
                namespaced && agora_platform::program_replaced(std::process::id()),
                program_missing_from(
                    &kind,
                    program.as_ref(),
                    SupervisorError::Spawn(e.to_string()),
                ),
            ),
        }
    })?;
    TerminalHandle::start(pty, terminal)
        .map(|t| {
            t.with_launch_file(launch_file)
                .scoped(scoped)
                .with_report_token(report_token)
                .with_host_protocol(host_protocol)
        })
        .map_err(|e| SupervisorError::Spawn(e.to_string()))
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
    pub(super) checkout_root: PathBuf,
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
    pub(crate) fn start(mut self) -> Result<super::launch::Launched, SupervisorError> {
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

    #[test]
    fn a_restart_with_an_older_claude_leaves_the_native_settings_unused() {
        let path = std::env::temp_dir().join(format!(
            "agora-native-claude-restart-{}.json",
            std::process::id()
        ));
        let advance = || NativeClaudeHooks {
            floor: [2, 1, 309],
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
