//! An agent's life: spawning terminals, held agents, the tick, restart, stop, restore and resume.

use super::*;
use crate::session_list::SessionLook;

/// ADR-0160 Amendment A (t-6584 step 4): what [`Supervisor::launch_held_confined`] did.
pub(super) enum HeldConfined {
    /// The holder runs it and keeps it: the node checked it. Boxed: the handle is far larger than the other variants (clippy's
    /// `large_enum_variant` on Windows).
    Kept(Box<TerminalHandle>),
    /// The node started it in the same start (the holder could not), or the start failed: the node's own start's result.
    Here(std::io::Result<Box<dyn agora_platform::Pty>>),
    /// Not asked: the caller starts it as before.
    NotTried,
}

/// t-11636 slice 5b: how [`Supervisor::terminal_profile`] assembles a terminal agent's confinement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ProfileMode<'a> {
    /// A launch, with what it makes: the agent's private temp folder (`Sandboxes::files`), its job-log and attachment folders, and a
    /// new Git file for this launch ([`crate::gitconfig::write_for`]).
    Launch,
    /// A look at what a launch of this agent is given, for the take-up of a kept agent (ADR-0160 Amendment C decision 5): nothing is
    /// written. The private temp folder its profile makes is the caller's to take back (`TempBefore`); the job-log and attachment
    /// folders are granted only when they are there; the Git file only when `git_config` (the launch's record) names a file of this
    /// node's own launch files that is there ([`crate::sandbox::SandboxPolicy::launch_git_config`]).
    Look { git_config: Option<&'a Path> },
}

/// t-12031: the writes of terminal modes one supervision tick makes at most.
const MODES_PER_TICK: usize = 8;
/// ADR-0201: how long a terminal is left alone after its modes were written.
const MODES_REST: Duration = Duration::from_secs(1);

impl Supervisor {
    pub(super) fn terminal_argv(&self, kind: &str, argv: &[String], confined: bool) -> Vec<String> {
        self.kinds
            .get(kind)
            .filter(|k| k.built_in_shell)
            .and_then(|_| agora_platform::preferred_interactive_shell(confined))
            .unwrap_or_else(|| argv.to_vec())
    }

    /// The program a terminal agent of `kind` is started with. ADR-0087 item 3: a program `agora agent install` made is found first,
    /// then the user's PATH (the node's own, as before), then (#1262) the kind's own install folders.
    pub(super) fn launch_program(&self, kind: &str, program: &str) -> String {
        let dirs = self
            .kinds
            .get(kind)
            .map(|k| crate::manifests::install_dirs(&k.manifest, &self.sandbox.node_paths()))
            .unwrap_or_default();
        crate::doctor::start_program_with(&agora_adapters::package::agora_home(), program, &dirs)
    }

    /// ADR-0190 decision 1 (slice 2): whether a launch of `kind` runs in host mode: the kind has `[host]`, this run has its own mesh socket
    /// and self reporting is on, and the tool's program says it speaks a protocol version the node does. Never waits (it is under the
    /// supervisor's lock; a start waits before it, [`crate::host_probe::HostAsk::ready`]): a program whose probe has no answer yet is
    /// [`HostPlan::Unasked`], probed on a thread of its own once the launch is planned, and this launch runs as the screen kinds do.
    fn host_launch(&self, kind: &str, program: Option<&str>, extras: &Extras) -> HostPlan {
        let Some(spec) = self.kinds.get(kind).and_then(|k| k.manifest.host.as_ref()) else {
            return HostPlan::Screen;
        };
        let (Some(socket), Some(program)) = (extras.socket.as_deref(), program) else {
            return HostPlan::Screen;
        };
        if self.self_report_off {
            return HostPlan::Screen;
        }
        let Some(program) = self.host_program(kind, program) else {
            return HostPlan::Screen;
        };
        match self.host_probes.cached(&program, spec) {
            Some(crate::host_probe::Choice::Host { protocol, .. }) => {
                match super::host_launch::prepare(
                    socket,
                    protocol,
                    || new_report_token().ok(),
                    || agora_platform::own_program().ok(),
                ) {
                    Some((token, vars)) => HostPlan::Host(HostLaunch {
                        args: spec.args.clone(),
                        protocol,
                        token,
                        vars,
                    }),
                    None => HostPlan::Screen,
                }
            }
            Some(_) => HostPlan::Screen,
            None => HostPlan::Unasked(program),
        }
    }

    /// The file a `[host]` kind's program is, as the probe must see it: the launch's program found as `agora doctor` finds it (installed
    /// by Agora, the node's `PATH`, the kind's install folders). A bare name the launch would find on the `PATH` is the found file here.
    pub(super) fn host_program(&self, kind: &str, program: &str) -> Option<std::path::PathBuf> {
        let dirs = self
            .kinds
            .get(kind)
            .map(|k| crate::manifests::install_dirs(&k.manifest, &self.sandbox.node_paths()))
            .unwrap_or_default();
        crate::doctor::locate_with(&agora_adapters::package::agora_home(), program, &dirs)
            .map(|found| found.path().to_path_buf())
    }

    /// t-12549: what asks for `kind`'s program without this supervisor's lock ([`crate::host_probe::HostAsk`]): `None` for a kind that
    /// is never a host here, and for one from the ACP registry (ADR-0190 Security: never probed for a kind the owner may have turned
    /// off; such a kind is probed after a launch of it was planned). Reads no disk.
    pub fn host_ask(&self, kind: &str) -> Option<crate::host_probe::HostAsk> {
        if self.self_report_off || self.registry_kinds.contains(kind) {
            return None;
        }
        let manifest = &self.kinds.get(kind)?.manifest;
        Some(crate::host_probe::HostAsk {
            probes: Arc::clone(&self.host_probes),
            spec: manifest.host.clone()?,
            first: manifest.process.launch.first()?.clone(),
            dirs: crate::manifests::install_dirs(manifest, &self.sandbox.node_paths()),
        })
    }

    /// [`Self::host_ask`] of every kind: warmed at the node's start and looked at again while it runs, so a program that changed has
    /// its answer before its next launch.
    pub fn host_asks(&self) -> Vec<crate::host_probe::HostAsk> {
        self.kinds.keys().filter_map(|k| self.host_ask(k)).collect()
    }

    /// ADR-0047 decision 1: a terminal agent's confinement, by its project and kind (`None`: not confined), with what its launch gives
    /// it, refused as every launch's is ([`Self::refuse_reachable`]). `mode` says whether it is a launch's (which makes the folders
    /// and the Git file it grants) or a look at one ([`ProfileMode::Look`], which makes nothing but the private temp folder its caller
    /// takes back). Every other step is the same in both: the account's folder (ADR-0134 Amendment A), the launch's files for the
    /// agent, the node's own launcher files when it has a socket, the hooks file, the socket.
    #[allow(clippy::too_many_arguments)] // each is one part of the launch
    pub(super) fn terminal_profile(
        &self,
        id: &AgentId,
        project: &str,
        kind: &str,
        worktree: &std::path::Path,
        program: Option<&str>,
        account: Option<&super::config::AccountLaunch>,
        extras: &Extras,
        mode: ProfileMode<'_>,
    ) -> Result<Option<agora_platform::Sandbox>, SupervisorError> {
        let Some(mut profile) = program.and_then(|p| self.sandbox_for(project, kind, worktree, p))
        else {
            return Ok(None);
        };
        // ADR-0134 Amendment A: a confined agent with an account gets that account's folder (checked below as every grant is).
        super::config::grant_account(&mut profile, account);
        match mode {
            ProfileMode::Launch => {
                self.grant_attachments(id, &mut profile);
                self.grant_job_logs(id, &mut profile);
            }
            ProfileMode::Look { .. } => {
                self.grant_attachments_there(id, &mut profile);
                self.grant_job_logs_there(id, &mut profile);
            }
        }
        profile.read.extend(extras.read.iter().cloned());
        // Only the node's executable and its own launcher files, never the home or bin directory.
        if let Some(browser) = self.browser.as_ref().filter(|_| extras.socket.is_some()) {
            profile.read.extend(browser.files.iter().cloned());
            profile.node_reads.extend(browser.files.iter().cloned());
        }
        // Every one is the node's own choice for this launch (its files for the agent, its program), never the agent's: macOS
        // reopens those below the node's closed folders (`Sandbox::node_reads`).
        profile.node_reads.extend(extras.read.iter().cloned());
        // ADR-0050 Amendment D: the confined run's hooks file, granted by handle for as long as it lives (Windows).
        profile.hook_settings = extras.hook_settings.clone();
        own_socket(&mut profile, extras.socket.as_deref());
        // Check the final ordinary grants before writing the file for this launch (ADR-0098).
        self.refuse_reachable(project, kind, &mut profile)?;
        let sb = self.sandbox.for_agent(project, kind);
        profile.git_config = match mode {
            ProfileMode::Launch => sb.git_config(&profile),
            ProfileMode::Look { git_config } => {
                git_config.and_then(|recorded| sb.launch_git_config(&profile, recorded))
            }
        };
        crate::gitconfig::grant_companions(&mut profile);
        Ok(Some(profile))
    }

    /// t-3447: the refusals of [`Self::refuse_reachable`] for the profile a terminal agent of `kind` will get in `worktree` (which
    /// need not exist yet), checked before the start writes anything (its worktree, its injected files). A node home the start cannot
    /// write (a full /tmp) then still gets its refusal, not a write's failure. The launch adds grants (its account, its files, its
    /// socket) and never takes one away, so whatever this refuses, the check of the final profile in [`Self::spawn_terminal`]
    /// (which still runs) would refuse too. This profile is smaller still where the worktree is not made yet: with no `.git` there it
    /// has none of the git folders' grants. A launch that came to remove a grant would break this assumption.
    pub(super) fn refuse_reachable_before_writing(
        &self,
        project: &str,
        kind: &str,
        worktree: &std::path::Path,
        argv: &[String],
    ) -> Result<(), SupervisorError> {
        let Some(first) = argv.first() else {
            return Ok(());
        };
        let program = self.launch_program(kind, first);
        // Only a check: the agent's private temp folder its profile made is taken back whatever the answer (the launch makes it again),
        // so a start refused here or failing before its launch leaves none behind.
        let temp = crate::sandbox::TempBefore::of(worktree);
        let checked = match self.sandbox_for(project, kind, worktree, &program) {
            Some(mut profile) => self.refuse_reachable(project, kind, &mut profile),
            None => Ok(()),
        };
        temp.take_back();
        checked
    }

    /// A terminal's launch planned and spawned at once (tests; a launch plans under the lock and spawns without it).
    #[cfg(test)]
    #[allow(clippy::too_many_arguments)] // each is one part of the launch
    pub(super) fn spawn_terminal(
        &self,
        id: &AgentId,
        project: &str,
        kind: &str,
        argv: &[String],
        worktree: &std::path::Path,
        extras: &Extras,
        folder: Option<&agora_platform::HeldFolder>,
    ) -> Result<TerminalHandle, SupervisorError> {
        self.plan_terminal(id, project, kind, argv, worktree, extras)?
            .spawn(folder)
    }

    /// t-6088 B: a terminal agent's launch, judged and prepared under the supervisor's lock: every check of a launch (the policy, the
    /// account, the confinement's grants, the logins) runs here; [`SpawnPlan::spawn`] then starts the process and needs no lock.
    #[allow(clippy::too_many_arguments)] // each is one part of the launch
    pub(super) fn plan_terminal(
        &self,
        id: &AgentId,
        project: &str,
        kind: &str,
        argv: &[String],
        worktree: &std::path::Path,
        extras: &Extras,
    ) -> Result<SpawnPlan, SupervisorError> {
        // A launch that is refused or fails takes back the agent's private temp folder its profile made, never one that was there (the
        // plan's own, if it is refused at its spawn).
        let temp = crate::sandbox::TempBefore::of(worktree);
        match self.plan_terminal_once(id, project, kind, argv, worktree, extras) {
            Ok(planned) => Ok(SpawnPlan::new(planned, temp)),
            Err(e) => {
                temp.take_back();
                Err(e)
            }
        }
    }

    #[allow(clippy::too_many_arguments)] // each is one part of the launch
    fn plan_terminal_once(
        &self,
        id: &AgentId,
        project: &str,
        kind: &str,
        argv: &[String],
        worktree: &std::path::Path,
        extras: &Extras,
    ) -> Result<super::spawn_plan::Planned, SupervisorError> {
        // ADR-0047 decision 1: every launch, a restart after a crash included, while the policy file cannot be read.
        if self.sandbox.is_unreadable() {
            return Err(SupervisorError::PolicyUnreadable(kind.to_string()));
        }
        // ADR-0134: the account chosen for the kind, checked again at every launch (a restart after a crash included).
        let account = self.launch_account(id, project, kind)?;
        // Use the effective policy at each launch. A folder manifest owns its own command line.
        let sb = self.sandbox.for_agent(project, kind);
        let mut argv = self.terminal_argv(kind, argv, sb.level != crate::sandbox::Level::Off);
        if let Some(first) = argv.first_mut() {
            *first = self.launch_program(kind, first);
        }
        // ADR-0190 decision 1: a kind with `[host]` whose tool says it speaks the protocol is started in host mode: the manifest's flag
        // right after the program, and the host variables below. Anything else (an older tool, a probe not answered yet) is the screen.
        let (host, unasked) = match self.host_launch(kind, argv.first().map(String::as_str), extras)
        {
            HostPlan::Host(h) => (Some(h), None),
            HostPlan::Screen => (None, None),
            HostPlan::Unasked(program) => (None, Some(program)),
        };
        if let Some(h) = &host {
            argv.splice(1..1, h.args.iter().cloned());
        }
        argv.extend(extras.options.iter().cloned());
        // t-12586: what the person did not choose is off, also where the tool's own saved settings turn it on (WrongStack's default is
        // auto-approve): ADR-0059, asking is the default. A resume has put the same arguments among its options already.
        // A sign-in (the only launch that is `not_held`) runs the tool's sign-in command, which is no agent and has no such option.
        if let Some(k) = self.kinds.get(kind).filter(|_| !extras.not_held) {
            argv.extend(crate::launch_options::unchosen_off_args(
                &k.manifest,
                &extras.options,
            ));
        }
        if let Some(text) = &extras.prompt {
            if !self.accepts_prompt(kind) {
                return Err(SupervisorError::UnknownKind(kind.into()));
            }
            argv.extend(["--append-system-prompt".to_string(), text.clone()]);
        }
        argv.extend(extras.argv.iter().cloned());
        argv.extend(extras.servers.iter().cloned());
        let program = argv.first().cloned();
        let mut cfg = PtyConfig::new(argv);
        cfg.cwd = Some(worktree.to_path_buf());
        cfg.cols = self.cfg.terminal.size.cols;
        cfg.rows = self.cfg.terminal.size.rows;
        cfg.identity = extras.identity.clone();
        cfg.env_remove = inherited_session_markers(std::env::vars_os().map(|(k, _)| k));
        // ADR-0118: a report token is this run's only; one the node itself inherited is never handed on.
        cfg.env_remove
            .extend(super::host_launch::HOST_ENV.map(String::from));
        cfg.env_remove.extend(REPORT_ENV.map(String::from));
        // ADR-0047 decision 1: this agent's confinement, by its project and kind, refused before the file for this launch is written.
        cfg.sandbox = self.terminal_profile(
            id,
            project,
            kind,
            worktree,
            program.as_deref(),
            account.as_ref(),
            extras,
            ProfileMode::Launch,
        )?;
        if cfg.sandbox.is_some() {
            // ADR-0083: what points at a socket the user's session offers is not inherited by a confined agent.
            cfg.env_remove.extend(sb.scrubbed_env());
        }
        // #933: the file lives exactly as long as the launch: a start that fails below drops (removes) it, a started one hands it to the
        // terminal's handle.
        let launch_file = cfg
            .sandbox
            .as_ref()
            .and_then(|p| p.git_config.clone())
            .map(crate::gitconfig::LaunchFile::new);
        if let Some(k) = self.kinds.get(kind) {
            cfg.env = k
                .manifest
                .process
                .env
                .iter()
                .map(|(a, b)| (a.clone(), b.clone()))
                .collect();
        }
        cfg.env.extend(extras.env.iter().cloned());
        // ADR-0084: this kind's listed secrets are set (last, so nothing else sets them), and the other kinds' credential names
        // are left out of what the node inherited. Environment only: never an argument, never a file in the worktree.
        let plan = self.credential_plan(kind);
        cfg.env_remove.extend(plan.scrub);
        match &account {
            None => {
                // ADR-0162 (b): a login the kind reads from a descriptor goes into a pipe where this start can pass one; its own name
                // is then set nowhere (not even from what the node inherited), only the descriptor's variable.
                let fd_vars = self.credential_fd_vars(kind);
                let held = cfg.sandbox.is_none() && !extras.not_held;
                let descriptor =
                    self.login_route(id, held) == crate::holder::LoginRoute::Descriptor;
                // t-6741: a start passes one descriptor: the login the kind's tool itself takes when it has several
                // (`credential_fd_first`), else the first in its own `credential_env` order, never the policy's
                // ([`agora_adapters::manifest::Accounts::descriptor_login`]).
                let listed: Vec<&str> = plan.set.iter().map(|(n, _)| n.as_str()).collect();
                let on_pipe = self
                    .kinds
                    .get(kind)
                    .and_then(|k| k.manifest.accounts.as_ref())
                    .and_then(|a| a.descriptor_login(&listed))
                    .map(str::to_owned);
                for (name, value) in plan.set {
                    cfg.env.retain(|(k, _)| k != &name);
                    match fd_vars.get(&name) {
                        // Another login the kind reads from a descriptor, listed too, is set nowhere (neither its name nor its
                        // descriptor's variable): the tool gets the one on the pipe, never one in the environment beside it.
                        Some(var) if descriptor && on_pipe.as_deref() != Some(name.as_str()) => {
                            cfg.env.retain(|(k, _)| k != var);
                            cfg.env_remove.push(name);
                        }
                        Some(var) if descriptor && cfg.pass.is_none() => {
                            let pass =
                                agora_platform::pass_bytes(var, value.expose().as_bytes().to_vec())
                                    .map_err(|e| SupervisorError::at_start(&e))?;
                            cfg.env.retain(|(k, _)| k != var);
                            cfg.env_remove.push(name);
                            cfg.pass = Some(pass);
                        }
                        _ => cfg.env.push((name, value.expose().to_string())),
                    }
                }
            }
            // ADR-0134: the account's folder and nothing that could stand in for its login: the kind's own credential names are
            // left out whatever the store, the policy or the node's environment holds.
            Some((env, root, _)) => {
                let own = self.own_credential_names(kind);
                cfg.env.retain(|(k, _)| !own.contains(k) && k != env);
                cfg.env_remove.extend(own);
                cfg.env_remove.retain(|k| k != env);
                cfg.env.push((env.clone(), root.display().to_string()));
            }
        }
        // ADR-0118 decision 2: a kind with hooks reports its own state over the agent's mesh socket, with a token of this run only;
        // ADR-0091 step 4: so does a kind with a status line reporter, for its plan limits.
        let hooks = self
            .kinds
            .get(kind)
            .is_some_and(|k| k.manifest.hooks.is_some() || k.manifest.status_line.is_some());
        let report_token = match extras.socket.as_deref() {
            // ADR-0190 decision 5: a host-mode run gets the four host variables (a new token for this process, the protocol version
            // spoken, the node's own program), the socket as the host connects to it.
            _ if host.is_some() => host.as_ref().map(|h| {
                cfg.env
                    .retain(|(k, _)| !super::host_launch::HOST_ENV.contains(&k.as_str()));
                cfg.env.extend(h.vars.iter().cloned());
                h.token.clone()
            }),
            Some(socket) if hooks && !self.self_report_off => {
                new_report_token().ok().inspect(|token| {
                    cfg.env.retain(|(k, _)| !REPORT_ENV.contains(&k.as_str()));
                    cfg.env
                        .push((REPORT_SOCKET_ENV.into(), socket.display().to_string()));
                    cfg.env.push((REPORT_TOKEN_ENV.into(), token.clone()));
                    // ADR-0161 Amendment B: what the hook's command reads of a call, beside its token.
                    let spec = self.kinds.get(kind).and_then(|k| k.manifest.hooks.as_ref());
                    for (name, path) in [
                        (HOOK_TOOL_ENV, spec.and_then(|h| h.tool.as_ref())),
                        (HOOK_CALL_ENV, spec.and_then(|h| h.call.as_ref())),
                    ] {
                        cfg.env
                            .extend(path.map(|path| (name.to_string(), path.clone())));
                    }
                })
            }
            _ => None,
        };
        // A host can remove its reporting credentials before starting a tool. Give each run
        // a separate open-only pair. Neither an inherited pair nor a manifest chooses it.
        let open_vars = [OPEN_URL_SOCKET_ENV, OPEN_URL_TOKEN_ENV];
        cfg.env_remove.extend(open_vars.map(String::from));
        cfg.env
            .retain(|(name, _)| !open_vars.iter().any(|key| name.eq_ignore_ascii_case(key)));
        let open_only = match (&self.browser, extras.socket.as_deref()) {
            (Some(browser), Some(socket)) => new_report_token().ok().inspect(|token| {
                cfg.env
                    .push((OPEN_URL_SOCKET_ENV.into(), socket.display().to_string()));
                cfg.env.push((OPEN_URL_TOKEN_ENV.into(), token.clone()));
                crate::open_url::launch_env(browser, &mut cfg.env);
            }),
            _ => None,
        };
        let temp = super::launch_temp(cfg.sandbox.as_ref(), worktree);
        super::launch::log_missing_temp(cfg.sandbox.is_some(), temp.as_deref(), worktree);
        if let Some(temp) = temp {
            cfg.env.push(("TMPDIR".into(), temp.clone()));
            cfg.env.push(("TEMP".into(), temp.clone()));
            cfg.env.push(("TMP".into(), temp));
        }
        // ADR-0197 (t-11275): what a job of this run gets, by provenance: the kind's own variables and a confined run's own temp, never
        // what the node set for the run (its credentials, an account, the report and open-url tokens, the host's variables, the mesh's).
        let manifest: Vec<(String, String)> = self
            .kinds
            .get(kind)
            .map(|k| {
                k.manifest
                    .process
                    .env
                    .iter()
                    .map(|(a, b)| (a.clone(), b.clone()))
                    .collect()
            })
            .unwrap_or_default();
        self.note_job_env(
            id,
            crate::jobs::env::Recipe::of_launch(
                &manifest,
                cfg.sandbox.is_some(),
                &cfg.env,
                &cfg.env_remove,
            ),
        );
        // ADR-0079: an agent the node does not confine is started through the holder when this node has one, and run here when it
        // cannot be (no holder built, it cannot start, the link fails): exactly as before.
        let holder = if cfg.sandbox.is_none() && !extras.not_held {
            self.holder.clone()
        } else {
            None
        };
        // ADR-0160 Amendment A (t-6584 step 4): a confined agent asks the holder to run its step when the owner's policy says
        // `sandbox.hold = on`; it is started by the node when the holder cannot (an older one, a full one, another system).
        let confined_holder = if cfg.sandbox.is_some() && self.sandbox.hold() && !extras.not_held {
            self.holder.clone()
        } else {
            None
        };
        // t-4575: whether this start gives the agent namespaces of its own (ADR-0151), what an update under the running node can break.
        let namespaced = cfg.sandbox.is_some()
            && agora_platform::agent_namespaces() == agora_platform::NamespaceSupport::Yes;
        // ADR-0190 decision 1: the probe of a `[host]` kind's program with no answer yet, once its launch passed every check above.
        if let (Some(program), Some(spec)) = (
            unasked,
            self.kinds.get(kind).and_then(|k| k.manifest.host.as_ref()),
        ) {
            self.host_probes.warm(&program, spec);
        }
        // Memory pressure ends this agent alone, never the node and the others (its own scope where the system offers one). Not for a
        // confined agent: its confinement would keep the scope's helper from the user manager it needs. Decided last, with the
        // environment made (t-11894's terminal half): an agent whose own environment (its kind's, its start's, its logins) already names
        // the way to the user's manager is not put in one either, since whether that way reaches the manager is not known and the
        // node's check of the scopes goes its own way, so a start failing there would be restarted in a scope again and again.
        let own_way = cfg
            .env
            .iter()
            .any(|(k, _)| agora_platform::OWN_SCOPE_VARIABLES.contains(&k.as_str()));
        if cfg.sandbox.is_none() && !own_way {
            let nanos = SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            cfg.argv = agora_platform::in_own_scope(
                std::mem::take(&mut cfg.argv),
                &own_scope_name(id.as_str(), nanos),
            );
        }
        let scoped = cfg
            .argv
            .first()
            .is_some_and(|p| agora_platform::is_scope_helper(p));
        // t-10581 S3: the arguments a run whose hooks file cannot be granted starts without.
        let hook_fallback = cfg
            .sandbox
            .as_ref()
            .is_some_and(|p| p.hook_settings.is_some())
            .then(|| extras.hook_args.clone());
        Ok(super::spawn_plan::Planned {
            id: id.clone(),
            kind: kind.to_string(),
            level: sb.level.name(),
            cfg,
            holder,
            confined_holder,
            keepers: self.holder.clone(),
            terminal: self.cfg.terminal,
            launch_file,
            scoped,
            report_token,
            open_only,
            host_protocol: host.as_ref().map(|h| h.protocol),
            native_claude_hooks: (!self.self_report_off && sb.level == crate::sandbox::Level::Off)
                .then(|| extras.native_claude_hooks.clone())
                .flatten(),
            namespaced,
            hook_fallback,
            program: self.program_of(kind),
            stamp: false,
            spawned: self.process_hook.clone(),
            fork: None,
            fork_hook: self.fork_hook.clone(),
            owed: None,
            recorded_as: None,
        })
    }

    /// ADR-0162 (b): where a login of this start goes. A descriptor where one can be passed: to the holder that will start it (`held`:
    /// one not confined, which the holder starts when it can) only if that holder takes one ([`crate::holder::login_route`]), else to
    /// the node's own start. Asked before the pipe is made, so a login for an older holder makes none; a holder replaced by an older
    /// one between this and the start fails the start ([`Self::launch_held`]).
    fn login_route(&self, id: &AgentId, held: bool) -> crate::holder::LoginRoute {
        use crate::holder::LoginRoute;
        if !agora_platform::PASSES_DESCRIPTORS {
            return LoginRoute::Environment;
        }
        let session = self
            .holder
            .as_ref()
            .filter(|_| held && crate::holder_link::agent_id_fits(id.as_str()))
            .and_then(|hub| hub.session());
        match session {
            Some(s) if !s.passing => {
                log_pass_by_env_once(s.pid);
                LoginRoute::Environment
            }
            _ => LoginRoute::Descriptor,
        }
    }

    /// ADR-0160 Amendment A (t-6584 step 4): a confined terminal agent's start that asks `hub`'s holder to run its step. The holder
    /// keeps it once the node checked it ([`HeldConfined::Kept`]); a holder that cannot (`NotHere`) has the node start it in the same
    /// start ([`HeldConfined::Here`], with the node's own start's result); a holder below link version 7, an id the link cannot carry
    /// or a node that does not start terminals through the step are [`HeldConfined::NotTried`]. A start the holder ran that the node
    /// does not keep (its step refused, the check failed, the link failed) is ended there (`Stop` and `Release`), and its start
    /// fails: a spawn the holder made is never followed by a second start.
    pub(super) fn launch_held_confined(
        hub: &HolderHub,
        terminal_options: TerminalOptions,
        id: &AgentId,
        cfg: &PtyConfig,
        folder: Option<&agora_platform::HeldFolder>,
    ) -> HeldConfined {
        if !crate::holder_link::agent_id_fits(id.as_str()) {
            return HeldConfined::NotTried;
        }
        let Some(session) = hub.session() else {
            return HeldConfined::NotTried;
        };
        if !session.confined() {
            return HeldConfined::NotTried;
        }
        let mut asked = false;
        let mut spawned = None;
        let mut link_failed = false;
        let started = {
            let mut retried = false;
            let mut ask = |beside: &[&agora_platform::TerminalHandle],
                           plan: Option<&agora_platform::HeldStartPlan>|
             -> std::io::Result<agora_platform::HeldSpawn> {
                asked = true;
                loop {
                    // macOS (step 7): the holder runs the node's own argv; Linux: it runs the confining step.
                    let answer = match plan {
                        Some(plan) => session.start_confined(id.as_str(), plan, beside),
                        None => session.start_step(id.as_str(), cfg.cols, cfg.rows, beside),
                    };
                    match answer {
                        Ok(pid) => {
                            spawned = Some(pid);
                            return Ok(agora_platform::HeldSpawn::Spawned(pid));
                        }
                        Err(LinkError::Refused(HolderRefusal::NotHere, _)) => {
                            return Ok(agora_platform::HeldSpawn::NotHere)
                        }
                        // An earlier run of this id is still in the holder: ended, and asked once more only after its `Stop` and
                        // `Release` were answered, so two copies never run.
                        Err(LinkError::Refused(HolderRefusal::AgentExists, _)) if !retried => {
                            retried = true;
                            // agent-246 (t-6584 step 6): an end that failed leaves the earlier run unresolved: no second
                            // start, and the same reconciliation below as for an answer that was lost (a broken session is
                            // left to the new one).
                            if let Err(e) = session.end_starting(id.as_str()) {
                                link_failed = true;
                                return Err(std::io::Error::other(e.to_string()));
                            }
                        }
                        // `Failed` (its spawn failed: never a second start), `BadRequest` and the rest: the start fails.
                        Err(LinkError::Refused(code, _)) => {
                            return Err(std::io::Error::other(format!(
                                "the holder refused the confined start: {code:?}"
                            )))
                        }
                        // The frame may have reached it: whatever it started is ended below.
                        Err(e) => {
                            link_failed = true;
                            return Err(std::io::Error::other(e.to_string()));
                        }
                    }
                }
            };
            agora_platform::spawn_confined_through_holder(cfg, folder, &mut ask)
        };
        // What the holder may have started and the node will not keep is ended there. On a session that broke (its link is closed at
        // once, `HolderSession::call`) the holder ended what was starting when it saw the link go; a new session ends what it kept that
        // this node no longer tracks, a `Keep` whose answer was lost (`HolderHub::session`, `end_unadopted_all`).
        // A live session is asked first; one that broke, before or during that, leaves it to the new session (agent-246's read).
        let end = || {
            if !session.gone() && session.end_starting(id.as_str()).is_ok() {
                return;
            }
            if session.gone() {
                hub.reopen(&session);
            }
        };
        let failed = |why: &str| HeldConfined::Here(Err(std::io::Error::other(why.to_string())));
        match started {
            Err(e) if !asked && e.kind() == std::io::ErrorKind::Unsupported => {
                HeldConfined::NotTried
            }
            Err(e) => {
                if spawned.is_some() || link_failed {
                    end();
                }
                HeldConfined::Here(Err(e))
            }
            Ok(agora_platform::ConfinedStart::Here(pty)) => HeldConfined::Here(Ok(pty)),
            Ok(agora_platform::ConfinedStart::Held { pid, master }) => {
                // The process the holder answered for, checked before anything trusts it: its parent is this holder, `NoNewPrivs`
                // is set, the namespaces planned are its own, and it is the same process throughout (its start time).
                if spawned != Some(pid)
                    || !agora_platform::confined_as_planned(
                        pid,
                        session.pid,
                        agora_platform::namespaces_planned(cfg),
                    )
                {
                    end();
                    return failed("the agent the holder started is not confined as planned");
                }
                // The holder gets its own copy beside the frame; this one stays the node's, for the agent's output.
                let kept = session.keep(id.as_str(), &master);
                if kept.is_err() {
                    end();
                    return failed("the holder did not keep the confined agent");
                }
                let made = agora_platform::held_pty(master, pid, session.control_of(id.as_str()))
                    .and_then(|pty| {
                        TerminalHandle::start_held(
                            pty,
                            terminal_options,
                            &[],
                            None,
                            session.supports_vt(),
                            None,
                        )
                    });
                match made {
                    Ok(t) => HeldConfined::Kept(Box::new(t)),
                    Err(_) => {
                        end();
                        failed("the confined agent's terminal could not be read")
                    }
                }
            }
        }
    }

    /// The request a held start of `cfg` sends: the node's environment without `env_remove`, then `cfg.env`, then `extra` (t-11636
    /// slice 4b: a kept start's Git file variables, as the node's own confined start adds them last). `None` when it cannot travel: no
    /// working folder as text, or a variable that is not UTF-8 (leaving it out would start the agent with a smaller environment than
    /// the node's own start gives it: such an agent is run by the node).
    pub(super) fn held_request(
        id: &AgentId,
        cfg: &PtyConfig,
        extra: &[(String, String)],
    ) -> Option<crate::holder::StartRequest> {
        let cwd = cfg.cwd.as_ref()?.to_str()?.to_string();
        let mut env: Vec<(String, String)> = Vec::new();
        for (k, v) in std::env::vars_os() {
            if agora_platform::env_removed(&k, &cfg.env_remove) {
                continue;
            }
            env.push((k.into_string().ok()?, v.into_string().ok()?));
        }
        for (k, v) in cfg.env.iter().chain(extra) {
            env.retain(|(a, _)| a != k);
            env.push((k.clone(), v.clone()));
        }
        Some(crate::holder::StartRequest {
            agent: id.as_str().to_string(),
            argv: cfg.argv.clone(),
            cwd: Some(cwd),
            env,
            env_remove: Vec::new(),
            cols: cfg.cols,
            rows: cfg.rows,
            cpu_seconds: cfg.limits.cpu_seconds,
            memory_bytes: cfg.limits.memory_bytes,
        })
    }

    /// Starts `cfg` through the holder (ADR-0079). `None` means "not through the holder": the caller runs it itself. The environment is
    /// complete (the holder passes nothing of its own); a selected folder is checked to be in place right before and right after the
    /// start (the holder changes into the path, not into the handle the node holds: weaker than the node's own start, see
    /// `docs/specs/holder-link.md`).
    pub(super) fn launch_held(
        hub: &HolderHub,
        terminal_options: TerminalOptions,
        id: &AgentId,
        terminal_agent: bool,
        cfg: &PtyConfig,
        folder: Option<&agora_platform::HeldFolder>,
    ) -> Option<Result<TerminalHandle, SupervisorError>> {
        // An id the holder would refuse (longer than the link carries, #929) is run by the node, never refused: the node's own ids
        // always fit, an id from an older ledger may not.
        if !crate::holder_link::agent_id_fits(id.as_str()) {
            return None;
        }
        // A folder that moved is the node path's to report (`FolderMoved`).
        if folder.is_some_and(|f| !f.in_place()) {
            return None;
        }
        let request = Self::held_request(id, cfg, &[])?;
        // ADR-0162 (b): a login on a descriptor. The holder is sent a copy; the node's own stays until the agent runs, so a start the
        // holder refuses can still pass it on the node's own start.
        let pass = cfg.pass.as_ref();
        // A second try with a fresh session: the holder may have ended between the check and the start (it ends with its last agent).
        for _ in 0..2 {
            let session = hub.session()?;
            let attempt = match pass {
                None => session.start_terminal(&request, terminal_agent, None),
                Some(p) if session.passing => {
                    session.start_terminal(&request, terminal_agent, Some(p))
                }
                // The route is chosen from the holder's link version before a pipe is made (`holder::login_route`): a login for an older
                // holder goes in the environment and makes none. One that meets such a holder all the same (it was replaced between the
                // choice and here) fails the start: never run without its login, never moved out of the holder for it.
                Some(p) => {
                    p.close();
                    return Some(Err(SupervisorError::Spawn(
                        agora_platform::PassRefused::Unsupported.to_string(),
                    )));
                }
            };
            let (pid, master) = match attempt {
                Ok(started) => {
                    // The agent runs with its login: the node's copy is closed, and no other start passes it.
                    if let Some(p) = pass {
                        p.close();
                    }
                    started
                }
                // ADR-0162 (b): a login is passed once at most. Whether the holder may have started the agent decides what follows.
                Err(e) if pass.is_some() => match after_passing_try(&e) {
                    PassingTry::Again => continue,
                    PassingTry::Node => return None,
                    PassingTry::Fail => {
                        let _ = session.end_agent(id.as_str());
                        if let Some(p) = pass {
                            p.close();
                        }
                        return Some(Err(SupervisorError::Spawn("holder link failed".into())));
                    }
                },
                // It does not know how to start this (a program that is not there, an id in use) or keeps all the agents it can
                // (`MAX_HELD_AGENTS`, #983): the node's own start runs it or says why.
                Err(LinkError::Refused(HolderRefusal::Failed | HolderRefusal::AgentExists, _)) => {
                    return None
                }
                // Refused for another reason: nothing was started.
                Err(LinkError::Refused(..)) => continue,
                // The link failed: the holder may have started the agent all the same. Ask before anything else is done: an agent it
                // has is ended (the node never got its terminal) and only then is another start made, so two copies never run. When
                // that cannot be settled the start fails rather than run a second copy, unless the holder itself is gone.
                Err(e) => {
                    if session.end_agent(id.as_str()).is_ok() || session.ended_after(&e) {
                        continue;
                    }
                    return Some(Err(SupervisorError::Spawn("holder link failed".into())));
                }
            };
            let made = agora_platform::held_pty(master, pid, session.control_of(id.as_str()))
                .and_then(|pty| {
                    TerminalHandle::start_held(
                        pty,
                        terminal_options,
                        &[],
                        None,
                        session.supports_vt(),
                        None,
                    )
                });
            let terminal = match made {
                Ok(t) => t,
                Err(_) => {
                    // ADR-0162 (b): one that was passed a login may have read it, and the node's copy is closed already (above). It is
                    // ended for good (stopped, waited for and released, so the holder keeps nothing of it) and the start fails.
                    if pass.is_some() {
                        let _ = session.end_agent(id.as_str());
                        return Some(Err(SupervisorError::Spawn("holder terminal failed".into())));
                    }
                    // The agent runs in the holder but the node cannot hold its terminal: ended, and the node runs it itself.
                    let _ = session.stop(id.as_str(), true);
                    return None;
                }
            };
            if folder.is_some_and(|f| !f.in_place()) {
                // Dropping the terminal ends the agent (a swapped folder is never the agent's).
                drop(terminal);
                return Some(Err(SupervisorError::FolderMoved));
            }
            return Some(Ok(terminal));
        }
        None
    }

    /// Drive detection, exits, and restarts. Call regularly (a few times per second is plenty); the
    /// per-agent pacer decides when a screen is actually inspected. Returns the events since the last call.
    pub fn tick(&mut self, now: Instant) -> Vec<SupervisorEvent> {
        let mut events = Vec::new();
        // ADR-0118 Amendment D: this tick's first look for a forked session's conversation starts their time.
        self.fork_look_until = None;
        // ADR-0094: every plain terminal that is due is looked at in this one tick.
        self.front_round = (now >= self.front_next).then(|| {
            self.front_next = now + FOREGROUND_EVERY;
            self.front_rounds += 1;
            self.front_rounds
        });
        let ids: Vec<AgentId> = self.agents.keys().cloned().collect();
        for id in ids {
            self.tick_agent(&id, now, &mut events);
        }
        // ADR-0100 Amendment C: an ended agent's last screen is shown once no restart may follow.
        self.terminals.settle_ended(|id| {
            self.agents
                .get(&AgentId::new(id))
                .is_some_and(|e| e.restart_at.is_some())
        });
        for line in self.startup_unsent(now) {
            crate::log_line!("{line}");
        }
        self.poll_adapters(now, &mut events, false);
        self.drop_old_looks();
        self.keep_terminal_modes(now);
        // t-11636 slice 4b: kept agents that ended have their grants taken back once their jobs are over (an empty list costs a lock).
        if let Some(hub) = &self.holder {
            let (left, gone) = hub.kept_ends().settle();
            for kind in left {
                super::kept::log_kept_left_once(kind);
            }
            super::kept::drop_away(gone);
        }
        for event in &events {
            // t-12146: a process seen ended by itself ends its run for good (a restart's launch keeps its own run's recipe). Not while
            // the node stops: its held agents' runs go on in the holder.
            if let SupervisorEvent::Exited { agent, .. } = event {
                if !self.shut_down && !crate::stop_or_shutdown() {
                    self.end_job_env(agent);
                }
            }
            if let SupervisorEvent::Exited { agent, .. }
            | SupervisorEvent::Restarting { agent, .. }
            | SupervisorEvent::MayRestart { agent } = event
            {
                self.publish_run(agent);
            }
        }
        events
    }

    /// t-12031, ADR-0201: on every tick, writes the modes each held terminal's program has set when they changed since the last write (at
    /// most [`MODES_PER_TICK`] writes a tick, the rest on the next ones), and takes the file of a terminal that is gone away. A terminal
    /// just written for is not looked at for [`MODES_REST`], so it costs at most one write in that time and then the newest modes are
    /// kept. Nothing here touches the PTY path: the emulator already follows the bytes, and this reads its flags (one short lock a tick
    /// for each terminal). A node that ends without a clean handoff leaves these files for the next one ([`crate::terminal_modes`]). A
    /// file is taken away only for a run this node saw with modes and then without them; one it could not read at a take-up stays for a
    /// second unclean end. A minute after the first look, the files of agents that are not held terminals (ended while the node was
    /// down) are swept.
    pub(super) fn keep_terminal_modes(&mut self, now: Instant) {
        const SWEEP_AFTER: Duration = Duration::from_secs(60);
        let Some(data) = self.account_ledger.as_deref() else {
            return;
        };
        let first = *self.modes_first.get_or_insert(now);
        let mut writes = 0;
        for (id, entry) in &self.agents {
            let Some(term) = entry.terminal.as_ref().filter(|t| t.is_held()) else {
                continue;
            };
            let pid = term.pid();
            if self.modes_rest.get(id).is_some_and(|(p, since)| {
                *p == pid && now.saturating_duration_since(*since) < MODES_REST
            }) {
                continue;
            }
            let last = self.modes_kept.get(id).filter(|(p, ..)| *p == pid);
            let kept = term.kept_modes();
            if last.is_some_and(|(_, _, k)| *k == kept) {
                continue;
            }
            let before_quiet = last.is_none_or(|(_, _, k)| k.is_quiet());
            let write = !(kept.is_quiet() && before_quiet);
            if write && writes >= MODES_PER_TICK {
                continue;
            }
            let run = match last {
                Some((_, run, _)) => *run,
                None => match process_run_id(pid, true) {
                    Some(run) => run,
                    None => {
                        // Asked again after the rest, not on every tick: a process that has ended has no run to read.
                        self.modes_rest.insert(id.clone(), (pid, now));
                        continue;
                    }
                },
            };
            let done = if !write {
                // Quiet, and never seen otherwise by this node: a file it could not use at a take-up is left alone.
                true
            } else {
                writes += 1;
                // One that failed rests too: a full disk is not asked ten times a second.
                self.modes_rest.insert(id.clone(), (pid, now));
                if kept.is_quiet() {
                    crate::terminal_modes::forget(data, id.as_str()).is_ok()
                } else {
                    crate::terminal_modes::keep(data, id.as_str(), &run, &kept).is_ok()
                }
            };
            if done {
                self.modes_kept.insert(id.clone(), (pid, run, kept));
            }
        }
        let agents = &self.agents;
        let held = |id: &AgentId| {
            agents
                .get(id)
                .and_then(|e| e.terminal.as_ref())
                .is_some_and(TerminalHandle::is_held)
        };
        self.modes_kept.retain(|id, _| {
            let live = held(id);
            if !live {
                let _ = crate::terminal_modes::forget(data, id.as_str());
            }
            live
        });
        self.modes_rest.retain(|id, _| held(id));
        if !self.modes_swept && now.saturating_duration_since(first) >= SWEEP_AFTER {
            self.modes_swept = true;
            let live = agents
                .keys()
                .filter(|id| held(id))
                .map(|id| id.as_str().to_string())
                .chain(self.left_running.iter().cloned())
                .collect();
            crate::terminal_modes::sweep(data, &live);
        }
    }

    /// ADR-0104 O2: the node is stopping cleanly. Every adapter the holder runs is let go (it runs on for the next node), each reader
    /// is waited for until `until` at most, and what they had read and the node had not taken yet is taken as a tick takes it (states,
    /// options, config and commands applied; chat, usage and the rest passed on), for the node to record before it ends. Nothing is
    /// restarted and no queued prompt is sent. A reader still running at `until` is left (a holder that does not answer): lines the
    /// holder hands it after that are counted as given and lost, as with a kill, and the next node rebuilds only waiting requests and the
    /// newest options, config and commands from them (ADR-0093, ADR-0104 O1). Adapters the node runs itself are left as they are.
    pub fn let_go_held(&mut self, until: Instant) -> Vec<SupervisorEvent> {
        // A service stop keeps the supervisor alive and never calls shutdown. Drain the terminals
        // here alongside the adapters. One shared deadline bounds all panes, including holder I/O.
        let jobs: Vec<_> = self
            .agents
            .iter_mut()
            .filter_map(|(id, e)| {
                let term = e.terminal.as_mut()?;
                // A take-up's nudge cut short: the program goes on at its own size, not a row less.
                if e.nudge.take().is_some() {
                    super::Nudge::give_back(term);
                }
                Some((id.clone(), term.pid(), term.handoff_job()?))
            })
            .collect();
        let handoff = if jobs.is_empty() {
            None
        } else {
            let holder = self.holder.clone();
            std::thread::Builder::new()
                .name("terminal-handoff".into())
                .spawn(move || {
                    for (id, pid, drain) in jobs {
                        let bytes = drain();
                        if Instant::now() < until {
                            if let (Some(holder), Some(bytes)) = (&holder, bytes) {
                                holder.save_vt(id.as_str(), pid, &bytes);
                            }
                        }
                    }
                })
                .ok()
        };
        for e in self.adapters.values_mut() {
            e.restart_at = None;
            if let Some(a) = e.adapter.as_mut().filter(|a| a.is_held()) {
                a.let_go();
            }
        }
        for e in self.adapters.values_mut() {
            if let Some(a) = e.adapter.as_mut().filter(|a| a.is_held()) {
                a.reader_ended_by(until);
            }
        }
        // A queued prompt whose send was waiting for its answer has just been told it was given (`HostError::Detached`): its result
        // is taken below with the rest. Each send's thread holds a handle on the results until it has put its own there.
        while (Arc::strong_count(&self.sent) > 1
            || handoff.as_ref().is_some_and(|job| !job.is_finished()))
            && Instant::now() < until
        {
            std::thread::sleep(Duration::from_millis(2));
        }
        let mut events = Vec::new();
        self.poll_adapters(Instant::now(), &mut events, true);
        events
    }

    /// ADR-0104 O2: how many events the reader of `id`'s adapter has handed over (0 for none), so a test can tell a line was read.
    pub fn adapter_events_read(&self, id: &AgentId) -> usize {
        self.adapters
            .get(id)
            .and_then(|e| e.adapter.as_ref())
            .map_or(0, Adapter::events_read)
    }

    /// #1150: how many lines the writer of `id`'s adapter has written to its input (0 for none), so a test can tell a call's line was
    /// given before the node stops.
    pub fn adapter_lines_written(&self, id: &AgentId) -> usize {
        self.adapters
            .get(id)
            .and_then(|e| e.adapter.as_ref())
            .map_or(0, Adapter::lines_written)
    }

    pub(super) fn tick_agent(
        &mut self,
        id: &AgentId,
        now: Instant,
        events: &mut Vec<SupervisorEvent>,
    ) {
        // Pending restart.
        let due = self
            .agents
            .get(id)
            .is_some_and(|e| e.restart_at.is_some_and(|t| now >= t));
        if due {
            // ADR-0202 decision 1: it waits for a holder that is late, and spends no attempt on it.
            if !crate::stop_or_shutdown()
                && !self.keeper_is_late(id)
                && self.scopes_answered(id, events)
            {
                self.restart_when_its_folder_answers(id, now, events);
            }
            return;
        }
        let Some(entry) = self.agents.get_mut(id) else {
            return;
        };
        let Some(term) = entry.terminal.as_ref() else {
            return;
        };

        if entry.nudge.is_some_and(|n| n.back(now, term.seq())) {
            entry.nudge = None;
            super::Nudge::give_back(term);
        }

        let exit = term.exit_status();
        if let Some(status) = exit {
            if crate::stop_or_shutdown() {
                return;
            }
            // A start through systemd-run that ends at once and in failure may be systemd-run failing before it ran the agent (the
            // user manager went away since the node checked): the scopes are checked again, and it starts again only once the check
            // has answered, so it spends one restart on it and not all of them.
            let at_once = term.scoped_at().is_some_and(|t| {
                Instant::now().saturating_duration_since(t) < SCOPED_FAILS_AT_ONCE
            });
            let failed_at_once = at_once && !status.success();
            if failed_at_once && agora_platform::recheck_own_scopes() {
                crate::log_line!(
                    "agent {} ended at once in its own scope; checking the user manager again",
                    id.as_str()
                );
            }
            events.push(SupervisorEvent::Exited {
                agent: id.clone(),
                status,
            });
            // ADR-0179: only the original, unspoken launch can justify a fresh retry of a listable id.
            // Input counts exclude failed and in-flight writes. Either can already have delivered bytes.
            let window = Duration::from_secs(agora_adapters::manifest::FRESH_WINDOW_SECS);
            let unspoken = entry.unspoken.as_ref().is_some_and(|(sid, at)| {
                entry.agent.session.as_ref() == Some(sid)
                    && now.saturating_duration_since(*at) < window
                    && !entry.entered
                    && !status.success()
                    && term.inputs() == 0
                    && term
                        .input_handle()
                        .ok()
                        .and_then(|h| h.try_write_generation())
                        == Some(0)
            });
            if !unspoken || entry.native_since.is_some() {
                entry.unspoken = None;
            }
            let ended = entry.terminal.take();
            if let Some(t) = &ended {
                // ADR-0100 Amendment C: shown once no restart is planned ([`Self::tick`]).
                self.terminals.hold_ended(id.as_str(), t, false).keep_soon();
            }
            let started = ended.and_then(|t| t.started());
            self.ended_usage.push((id.clone(), started));
            // A resume that fails within moments, for a kind that can start its session from nothing: there was nothing to resume
            // (the tool writes no session until it is spoken to), so the next start is a fresh one under the same id.
            let quick = entry
                .native_since
                .take()
                .is_some_and(|t| now.saturating_duration_since(t) < window);
            entry.fresh_next = quick
                && !status.success()
                && !entry.picked
                // ADR-0118 Amendment D: a forked session that failed at once has a conversation it was forked from; never an empty one.
                && entry.fork_of().is_none()
                && self
                    .kinds
                    .get(&entry.agent.kind)
                    .filter(|k| k.manifest.sessions.is_none() || unspoken)
                    .and_then(|k| k.manifest.resume.as_ref())
                    .is_some_and(|r| !r.fresh_argv.is_empty());
            if status.success() {
                set_state(entry, AgentState::Done, Origin::Node, events);
            } else if entry.restarts < self.cfg.restart.max_restarts {
                let after = self.cfg.restart.delay(entry.restarts);
                set_state(entry, AgentState::Unknown, Origin::Node, events);
                entry.restart_at = Some(now + after);
                entry.scope_doubt = failed_at_once.then_some(ScopeDoubt::Restarts);
                events.push(SupervisorEvent::Restarting {
                    agent: id.clone(),
                    attempt: entry.restarts + 1,
                    after,
                });
            } else {
                let exit_code = status.code.or_else(|| status.signal.map(|s| -s));
                set_state(entry, AgentState::Unknown, Origin::Node, events);
                if failed_at_once {
                    entry.restart_at = Some(now);
                    entry.scope_doubt = Some(ScopeDoubt::GivenUp(exit_code));
                    events.push(SupervisorEvent::MayRestart { agent: id.clone() });
                } else {
                    entry.gave_up = true;
                    events.push(SupervisorEvent::GaveUp {
                        agent: id.clone(),
                        exit_code,
                    });
                }
            }
            return;
        }

        // ADR-0094: what a person runs by hand in a plain terminal, from the terminal's foreground process group (never its screen).
        // Every few seconds while someone watches it, it works, something runs inside or something was just typed or drawn in it; otherwise
        // less often, never not at all, so an agent started in a terminal nobody looks at is still listed as itself (the macOS check of
        // 0.3.41). A program a manifest names marks the terminal as running that kind, whose screen rules then read it; when the program
        // ends the mark ends and so does what its rules said.
        let look = entry.agent.kind == crate::manifests::SHELL_KIND
            && entry.terminal.as_ref().is_some_and(|t| {
                let busy = entry.inside.is_some()
                    || !matches!(entry.agent.state(), AgentState::Idle | AgentState::Unknown);
                entry.front.due(self.front_round, || {
                    let (watched, seq) = t.watched_and_seq();
                    (watched || busy, (seq, t.inputs()))
                })
            });
        if look {
            #[cfg(test)]
            self.front_looks.insert(now);
            let front = entry
                .terminal
                .as_ref()
                .and_then(|t| t.foreground_program().ok().flatten());
            let inside = front.as_deref().and_then(|name| {
                self.kinds
                    .iter()
                    .find(|(kind, k)| {
                        kind.as_str() != crate::manifests::SHELL_KIND
                            && k.names
                                .iter()
                                .any(|n| agora_platform::same_program_name(name, n))
                    })
                    .map(|(kind, _)| kind.clone())
            });
            if inside != entry.inside {
                let ended = entry.inside.is_some();
                events.push(SupervisorEvent::RunsInside {
                    agent: entry.agent.id.clone(),
                    kind: inside.clone(),
                });
                entry.inside = inside;
                entry.next_check = now;
                // What the program's rules said ends with it, and the screen speaks again. Not as a fact of the node's own: no screen
                // reading replaces one, so the next program run by hand in this terminal was never read (M8.7 on Linux).
                if ended && !entry.state_reported {
                    entry.gate.clear();
                    if entry.agent.screen_starts_again() {
                        events.push(SupervisorEvent::StateChanged {
                            agent: entry.agent.id.clone(),
                            state: AgentState::Unknown,
                            reported: false,
                        });
                    }
                }
            }
        }
        if now < entry.next_check {
            return;
        }
        let Some(kind) = self
            .kinds
            .get(entry.inside.as_ref().unwrap_or(&entry.agent.kind))
        else {
            return;
        };
        let Some(term) = entry.terminal.as_ref() else {
            return;
        };
        // ADR-0117 step 4: only the reading holds the terminal's lock; the rules are matched after it is let go.
        let read = term.inspect(|t| kind.detector.read(t));
        let detected = kind.detector.decide(&read).map(|d| d.state);
        // ADR-0117: the person's input since the last check ends a blocked hold; the gate decides when a reading changes the state.
        let inputs = term.inputs();
        // ADR-0118: the state is the agent's hook report; the screen corrects it by the rules of `Agent::observe_at`, outside the gate.
        let hooked = entry.agent.state_source() == StateSource::Hook;
        if inputs != entry.inputs_seen {
            entry.inputs_seen = inputs;
            // When the key was pressed, not when this check saw it: the grace of a release means what it says.
            entry.gate.input(term.last_input().unwrap_or(now).min(now));
            entry.agent.input_written();
        }
        // t-13437: a screen that is blank from top to bottom says nothing, and no rule can match it. The state last known is kept for a
        // while (a program clears its screen and draws again); after that an `idle` is not known any more, rather than said for hours.
        // Kept: a `done` (work finished stays finished until a person looks), a hook's `working` or `blocked` (the agent's own word), and
        // an agent that stands by in its `Stop` hook (mail reaches it there). A run in host mode is woken without its screen: not looked
        // at. The next hook or the next screen a rule knows speaks at once.
        let all_blank =
            detected.is_none() && read.blank() && term.host_protocol().is_none() && term.blank();
        entry.blank_since = all_blank.then(|| entry.blank_since.unwrap_or(now));
        entry.blank = entry
            .blank_since
            .is_some_and(|t| now.saturating_duration_since(t) >= super::BLANK_AFTER);
        let gives_way = match entry.agent.state() {
            AgentState::Idle => !entry.agent.standing() && (hooked || !entry.state_reported),
            AgentState::Working | AgentState::Blocked => !hooked && !entry.state_reported,
            AgentState::Done | AgentState::Unknown => false,
        };
        if entry.blank && gives_way {
            entry.gate.clear();
            entry.state_reported = false;
            entry.agent.screen_starts_again();
            events.push(SupervisorEvent::StateChanged {
                agent: entry.agent.id.clone(),
                state: AgentState::Unknown,
                reported: false,
            });
            entry.next_check = now + entry.pacer.interval();
            return;
        }
        let current = entry.agent.state();
        // While the state is the agent's own report, a screen reading changes nothing (`Agent::observe`): the gate is not asked, so
        // nothing waits and the pacer backs off as before.
        let applied = match detected {
            // A check with no opinion is a reading too: it breaks the screen's run of one other state.
            _ if hooked => Some(detected.unwrap_or(AgentState::Unknown)),
            _ if entry.state_reported => detected,
            Some(r) => entry.gate.offer(current, r, now, &kind.timing),
            None => {
                entry.gate.no_opinion();
                None
            }
        };
        let changed = applied.is_some_and(|state| set_state(entry, state, Origin::Screen, events));
        entry.pacer.record(changed);
        // While a change waits, the next check is due at the minimum interval, without the back-off.
        entry.next_check = now
            + if entry.gate.waiting() {
                entry.pacer.min
            } else {
                entry.pacer.interval()
            };
    }

    /// Whether `id`, due to start again, may: one whose last run ended at once in its own scope waits (over the ticks, never in one) for the
    /// check of the scopes, and one with no restarts left starts once more only when that says no: then it never ran.
    fn scopes_answered(&mut self, id: &AgentId, events: &mut Vec<SupervisorEvent>) -> bool {
        let Some(entry) = self.agents.get_mut(id) else {
            return false;
        };
        if entry.scope_doubt.is_some() && agora_platform::own_scopes_checked_again() {
            return false;
        }
        match entry.scope_doubt.take() {
            Some(ScopeDoubt::GivenUp(exit_code)) if agora_platform::own_scopes() => {
                entry.restart_at = None;
                entry.gave_up = true;
                events.push(SupervisorEvent::GaveUp {
                    agent: id.clone(),
                    exit_code,
                });
                false
            }
            _ => true,
        }
    }

    /// t-13901: the restart of a terminal agent that is due. In the node (its loop starts what the tick plans) its folder is looked at
    /// first, without waiting for a drive that does not answer: such an attempt failed, and the next comes with the usual backoff.
    fn restart_when_its_folder_answers(
        &mut self,
        id: &AgentId,
        now: Instant,
        events: &mut Vec<SupervisorEvent>,
    ) {
        if !self.fork_look_answers(id, now) {
            return;
        }
        if !self.defer_restarts {
            return self.restart(id, now, events);
        }
        let Some((path, selected, project)) = self.agents.get(id).map(|e| {
            (
                e.worktree.clone(),
                e.folder.clone(),
                e.agent.project.to_string(),
            )
        }) else {
            return;
        };
        let looked = self.look_at_folder(
            id,
            selected.as_deref().unwrap_or(&path),
            selected.is_some(),
            &project,
        );
        match looked {
            Looked::Answered(folder) => self.restart_in(id, now, events, Some(folder)),
            Looked::NotYet => {}
            Looked::Silent => {
                if let Some(entry) = self.agents.get_mut(id) {
                    entry.restart_at = None;
                    entry.restarts += 1;
                    could_not_start(id, entry, &self.cfg.restart, now, events);
                }
            }
        }
    }

    pub(super) fn restart(
        &mut self,
        id: &AgentId,
        now: Instant,
        events: &mut Vec<SupervisorEvent>,
    ) {
        self.restart_in(id, now, events, None);
    }

    /// [`Self::restart`]; `looked`: its selected folder as it was found before ([`Self::look_at_folder`]), else it is held here.
    fn restart_in(
        &mut self,
        id: &AgentId,
        now: Instant,
        events: &mut Vec<SupervisorEvent>,
        looked: Option<Result<Option<agora_platform::HeldFolder>, SupervisorError>>,
    ) {
        let Some(entry) = self.agents.get(id) else {
            return;
        };
        let (kind, worktree, session, mut extras, folder) = (
            entry.agent.kind.clone(),
            entry.worktree.clone(),
            entry.agent.session.clone(),
            entry.extras.clone(),
            entry.folder.clone(),
        );
        // ADR-0122: the restart is handed the first launch's shared servers' file and skills; what was removed, replaced or no longer
        // allowed since is taken out of them first (a restart is not a launch: nothing new is added).
        let project = entry.agent.project.to_string();
        // M8.4: the skills folder is written again with only the skills still given, so it holds nothing else.
        if let Some(hook) = &self.restart_shared_hook {
            let layout = self
                .kinds
                .get(&kind)
                .and_then(|k| k.manifest.skills.as_ref())
                .map(|s| s.layout);
            hook(id, &project, &kind, layout);
        }
        // A kind that takes the servers as flags is given them again from the file just pruned (never the first launch's flags).
        if !extras.servers.is_empty() {
            extras.servers = self.server_flags_from_file(id, &kind);
        }
        // A restart of a process that died is never a resume by the node after its own stop: no "carry on" message here.
        let fresh_next = entry.fresh_next;
        let kept_launch = self.kept_launch.contains(id);
        // Taken up from the holder: the first restart gets the shared items kept for it; later restarts reuse what it got.
        let kept_shared = self.kept_shared.contains(id);
        if kept_shared {
            let (argv, read) = self.kept_shared_extras(id, &kind);
            extras.argv.extend(argv);
            extras.read.extend(read);
            extras.servers = self.server_flags_from_file(id, &kind);
        }
        // ADR-0122 Amendment C: a kind that takes one MCP file names the one file while it is there, else the worktree file.
        self.relaunch_one_file(id, &kind, &worktree, &mut extras, kept_shared);
        // ADR-0118 Amendment D: a forked session never spoken to is resumed from the one it was forked from (a start from nothing,
        // `fresh_next`, is never one of those: see the exit above).
        let source = if fresh_next {
            session
        } else {
            self.restart_source(id)
        };
        let (argv, native, next, _) =
            self.argv_for_resume(&kind, source.as_deref(), false, fresh_next);
        self.notify_run(id, "", None);
        // F1020: a selected folder is held again, so a restart never follows a link swapped in for it since the agent started.
        let planned = looked
            .unwrap_or_else(|| folder.as_deref().map(|p| held_again(None, p)).transpose())
            .and_then(|held| {
                if let Some(hook) = &self.restart_prompt_hook {
                    let pinned = hook(id, &project, &kind)?;
                    if extras.prompt.is_some() && pinned.is_none() {
                        return Err(SupervisorError::UnknownKind(kind.clone()));
                    }
                    extras.prompt = pinned;
                }
                let plan = self
                    .plan_terminal(id, &project, &kind, &argv, &worktree, &extras)?
                    .stamped()
                    .forked(&next)
                    .owing(extras.owed.clone());
                Ok((plan, held))
            });
        let Some(entry) = self.agents.get_mut(id) else {
            return;
        };
        entry.restart_at = None;
        entry.restarts += 1;
        let from_nothing = std::mem::take(&mut entry.fresh_next);
        let after = RestartedTerminal {
            extras: Box::new(extras),
            native,
            next,
            kept_launch,
            kept_shared,
            from_nothing,
        };
        let (plan, held) = match planned {
            Ok(p) => p,
            Err(e) => {
                self.restarted_terminal(id, Err(e), after, now, events);
                return;
            }
        };
        // t-6088 B3b: spawned without the lock by the node's loop, or here (a `tick` of its own, as tests run it).
        let step = self.restart_step(
            id,
            RestartWhat::Terminal {
                plan: Some(plan),
                folder: held,
                after,
            },
        );
        self.restart_now_or_later(step, now, events);
    }

    /// t-6088 B3b: what follows a terminal agent's restart, its process started (`result`), as [`Self::restart`] did after its launch.
    pub(super) fn restarted_terminal(
        &mut self,
        id: &AgentId,
        result: Result<TerminalHandle, SupervisorError>,
        after: RestartedTerminal,
        now: Instant,
        events: &mut Vec<SupervisorEvent>,
    ) {
        let RestartedTerminal {
            extras,
            native,
            next,
            kept_launch,
            kept_shared,
            from_nothing,
        } = after;
        let extras = *extras;
        let result = result.map(|t| self.listed(id, t));
        let Some(entry) = self.agents.get_mut(id) else {
            return;
        };
        match result {
            Ok(t) => {
                entry.run_id = process_run_id(t.pid(), t.is_held());
                entry.terminal = Some(t);
                entry.startup = Some(now);
                entry.entered = false;
                entry.native_since = (native && !from_nothing).then_some(now);
                entry.pacer = Pacer::default();
                // ADR-0117: a new process has a new terminal: its input count starts again, and nothing of the old screen waits.
                entry.inputs_seen = 0;
                entry.gate.clear();
                entry.next_check = now;
                // ADR-0094: a new process; its `AgentStarted` clears the hub's mark, and the lookup starts again.
                entry.inside = None;
                entry.front = FrontLook::default();
                entry.agent.process_restarted();
                entry.blank_since = None;
                entry.blank = false;
                entry.state_reported = false;
                // An agent taken up from the holder knows its launch options but not their arguments (`set_kept_launch`): the
                // restarted process runs without them, so it is not shown with them any more.
                if kept_launch {
                    entry.launch = LaunchChoice::default();
                    self.kept_launch.remove(id);
                }
                if kept_shared {
                    entry.extras = extras;
                    self.kept_shared.remove(id);
                }
                // A new session when its own could not be continued (ADR-0060), or the one the node forked its own into (ADR-0118
                // Amendment D): that one is its session now.
                next.apply(entry);
                events.push(SupervisorEvent::Started { agent: id.clone() });
                events.extend(session_report(&entry.agent));
                self.publish_run(id);
            }
            // The holder became late while it was asked: tried again when it answers, and not counted.
            Err(SupervisorError::KeeperLate(_)) => {
                entry.restarts = entry.restarts.saturating_sub(1);
                entry.restart_at = Some(now);
            }
            Err(_) => could_not_start(id, entry, &self.cfg.restart, now, events),
        }
    }

    /// Native resume when the manifest has a resume command and the agent reported a session id; otherwise
    /// the plain launch command (layout-only fallback). The bool is true for the native case.
    ///
    /// ADR-0060: only an id [`argv_safe`](crate::session_files::argv_safe) allows goes on the command line (whatever reported it, an id
    /// that could be read as an option never does). Without one, a kind with `[session] id_args` gets a new id the node chooses, as at a
    /// first launch, so it can be resumed later; that new id is the agent's session from then on ([`NextSession::Replaced`]).
    ///
    /// ADR-0118 Amendment D: a native resume of a kind with `[resume] fork_args` continues under a new id the node chooses, forked from
    /// `session` ([`NextSession::Forked`]); never a start from nothing (`fresh_argv`), whose id never existed.
    pub(super) fn argv_for_resume(
        &self,
        kind: &str,
        session: Option<&str>,
        carry_on: bool,
        fresh_start: bool,
    ) -> (Vec<String>, bool, NextSession, bool) {
        let Some(k) = self.kinds.get(kind) else {
            return (Vec::new(), false, NextSession::Replaced(None), false);
        };
        let safe = session.filter(|s| crate::session_files::argv_safe(s));
        if let (Some(r), Some(sid)) = (&k.manifest.resume, safe) {
            // `[resume] fresh_argv`: the session did not exist yet; it is started under the id it was meant to have (still native).
            if fresh_start && !r.fresh_argv.is_empty() {
                let argv = r
                    .fresh_argv
                    .iter()
                    .map(|a| a.replace("{session_id}", sid))
                    .collect();
                return (argv, true, NextSession::Kept, false);
            }
            // ADR-0118 Amendment D: the new id, and the arguments that say it (`[resume] fork_args`, checked by the manifest: one
            // placeholder, nothing else to fill in). Without a new id the resume goes on as before, under whatever id the program says.
            let fork = (!r.fork_args.is_empty())
                .then(new_session_id)
                .and_then(Result::ok)
                .map(|new| {
                    let args: Vec<String> = r
                        .fork_args
                        .iter()
                        .map(|a| a.replace(agora_adapters::manifest::NEW_SESSION_ID, &new))
                        .collect();
                    (new, args)
                });
            let next = |fork: Option<(String, Vec<String>)>| match fork {
                Some((new, _)) => NextSession::Forked {
                    session: new,
                    from: sid.to_string(),
                },
                None => NextSession::Kept,
            };
            // ADR-0060 Amendment A: the node's own resume of a working agent uses the resume command that carries the kind's "carry on"
            // sentence (from its manifest, which checked it: one plain line, no placeholder, not an option) as one argument.
            if let (true, false, Some(text)) = (
                carry_on,
                r.continue_argv.is_empty(),
                r.continue_text.as_deref(),
            ) {
                let mut argv: Vec<String> = Vec::with_capacity(r.continue_argv.len() + 3);
                let mut forked = fork.as_ref().map(|(_, args)| args);
                for a in &r.continue_argv {
                    // The fork's options go before the message, so the message stays where the manifest put it.
                    if a.contains("{continue}") {
                        argv.extend(forked.take().into_iter().flatten().cloned());
                    }
                    argv.push(a.replace("{session_id}", sid).replace("{continue}", text));
                }
                // A command with no message argument (the manifest requires one) still says the id the node records.
                argv.extend(forked.into_iter().flatten().cloned());
                return (argv, true, next(fork), true);
            }
            let mut argv: Vec<String> = r
                .argv
                .iter()
                .map(|a| a.replace("{session_id}", sid))
                .collect();
            if let Some((_, args)) = &fork {
                argv.extend(args.iter().cloned());
            }
            return (argv, true, next(fork), false);
        }
        let mut argv = k.manifest.process.launch.clone();
        let id_args = k
            .manifest
            .session
            .as_ref()
            .map(|s| s.id_args.clone())
            .unwrap_or_default();
        if id_args.is_empty() {
            return (argv, false, NextSession::Replaced(None), false);
        }
        match new_session_id() {
            Ok(new) => {
                argv.extend(id_args.iter().map(|a| a.replace("{session_id}", &new)));
                (argv, false, NextSession::Replaced(Some(new)), false)
            }
            Err(_) => (argv, false, NextSession::Replaced(None), false),
        }
    }

    /// ADR-0118 Amendment D: the next resume of `id` continues `from`, the session its held one was forked from (the program wrote no
    /// conversation under the held one: see `resume_agent_as`). Nothing changes when `from` is not that.
    pub(crate) fn resume_from_fork(&mut self, id: &AgentId, from: &str) {
        if let Some(entry) = self.agents.get_mut(id) {
            if entry.fork_of() == Some(from) {
                entry.agent.session = Some(from.to_string());
            }
        }
    }

    /// ADR-0060 Amendment A: whether the next resume of `id`, which the supervisor still holds, carries the kind's "carry on" message.
    pub(crate) fn resume_carrying_on(&mut self, id: &AgentId, carry_on: bool) {
        if let Some(entry) = self.agents.get_mut(id) {
            entry.carry_on = carry_on;
        }
    }

    /// ADR-0118 Amendment D: whether the due restart of `id` may go: at once unless its session is one the node forked. Then its program may
    /// have written no conversation under it yet (it was never spoken to), and the kind's session files in the run's account are asked.
    /// The looks run under the supervisor's lock, [`FORK_LOOK`] in all per tick. A look that ran out of time says nothing, so the restart
    /// stays due and the next tick looks again: no attempt is used up, and a stop or a resume by hand ends the wait as it ends any due
    /// restart. After [`FORK_LOOKS`] looks that ran out, or [`FORK_WAIT`], it goes without an answer.
    fn fork_look_answers(&mut self, id: &AgentId, now: Instant) -> bool {
        let Some(entry) = self.agents.get(id) else {
            return true;
        };
        let (Some(due), Some(session)) = (entry.restart_at, entry.agent.session.clone()) else {
            return true;
        };
        if entry.fresh_next || entry.moved_of_held().is_some() || entry.fork_of().is_none() {
            return true;
        }
        let mut wait = match &entry.fork_wait {
            Some(w) if w.due == due && w.session == session => w.clone(),
            _ => ForkWait {
                due,
                session,
                since: now,
                ran_out: 0,
                missing: None,
            },
        };
        if wait.missing.is_some() {
            return true;
        }
        let kind = entry.agent.kind.clone();
        let first = self.fork_look_until.is_none();
        let until = *self
            .fork_look_until
            .get_or_insert_with(|| Instant::now() + self.fork_look);
        let left = until.saturating_duration_since(Instant::now());
        // The first of a tick always looks, so each tick answers one or counts one.
        if first || !left.is_zero() {
            match self.look_for_fork(id, &kind, &wait.session, left) {
                SessionLook::Missing => wait.missing = Some(true),
                SessionLook::NotMissing => wait.missing = Some(false),
                SessionLook::RanOut => wait.ran_out += 1,
            }
        }
        if wait.missing.is_none()
            && (wait.ran_out >= FORK_LOOKS
                || now.saturating_duration_since(wait.since) >= FORK_WAIT)
        {
            crate::log_line!(
                "restart: {}: not known in time whether its forked conversation was written; its own session is resumed",
                id.as_str()
            );
            wait.missing = Some(false);
        }
        let answered = wait.missing.is_some();
        if let Some(entry) = self.agents.get_mut(id) {
            entry.fork_wait = Some(wait);
        }
        answered
    }

    /// Whether `id`'s forked `session` has a conversation in the run's account, looked for no longer than `budget`.
    fn look_for_fork(
        &self,
        id: &AgentId,
        kind: &str,
        session: &str,
        budget: Duration,
    ) -> SessionLook {
        if !self.check_before_resume(kind) {
            return SessionLook::NotMissing;
        }
        self.sessions_source(kind, &self.account_choice(Some(id)))
            .ok()
            .flatten()
            .map_or(SessionLook::NotMissing, |src| {
                crate::session_list::look_within(&src.glob, session, budget)
            })
    }

    /// ADR-0118 Amendment D: the id a restart of `id` resumes. Its own session, unless that is one the node forked and proved never
    /// written ([`Self::fork_look_answers`]): then the id it was forked from, which holds the conversation.
    pub(super) fn restart_source(&self, id: &AgentId) -> Option<String> {
        let entry = self.agents.get(id)?;
        // t-12337: a restart of the held conversation continues the one it moved to. The move holds only while the usage reader still
        // finds that file ([`Self::note_moved_sessions`]), so a pruned one is never resumed (agent-249's M5).
        if let Some(moved) = entry.moved_of_held() {
            return Some(moved.to_string());
        }
        let held = entry.agent.session.clone();
        let missing = entry.fork_wait.as_ref().is_some_and(|w| {
            w.missing == Some(true)
                && entry.restart_at == Some(w.due)
                && held.as_deref() == Some(w.session.as_str())
        });
        match entry.fork_of() {
            Some(from) if missing => Some(from.to_string()),
            _ => held,
        }
    }

    /// Stop an agent for good: kill its process group and cancel any pending restart. The worktree and its
    /// branch are kept (the work is the user's).
    pub fn stop(&mut self, id: &AgentId) -> Result<Vec<SupervisorEvent>, SupervisorError> {
        let (events, ending) = self.stop_detached(id)?;
        ending.finish();
        Ok(events)
    }

    /// t-6088: whether an open `Ending` is still ending `id`'s old process.
    pub fn still_ending(&self, id: &AgentId) -> bool {
        self.ending_agents
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(id)
    }

    /// t-6088 B: whether `id`'s process is started, or being started, without the lock and not yet put in its place (its mesh
    /// connections and reports wait for that).
    pub fn still_starting(&self, id: &AgentId) -> bool {
        self.starting_agents
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(id)
    }

    /// t-6088 B (tests): the agents [`Self::still_starting`] holds.
    #[doc(hidden)]
    pub fn starting(&self) -> Vec<AgentId> {
        self.starting_agents
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .keys()
            .cloned()
            .collect()
    }

    /// ADR-0202 decision 1: [`Self::stop_detached`] for a request that says what became of the agent. While the agent's keeper owes an
    /// answer it is refused under the same guard, before anything of the agent is taken apart: its end would only be owed.
    pub fn stop_unless_late(
        &mut self,
        id: &AgentId,
    ) -> Result<(Vec<SupervisorEvent>, Ending), SupervisorError> {
        match self.keeper_late(id) {
            Some(late) => Err(late),
            None => self.stop_detached(id),
        }
    }

    /// t-6088: [`Self::stop`] with what ends the agent's process left to its caller: an adapter's session stop and its end (up to 6 s),
    /// or a terminal's handle. They are taken out here, under the lock, so a second stop of the same agent finds nothing to end and
    /// answers as for an agent already ended; the caller calls [`Ending::finish`] once it has let the lock go, so no other command waits
    /// behind them. [`Self::shutdown`] waits for the endings still running (bounded).
    pub fn stop_detached(
        &mut self,
        id: &AgentId,
    ) -> Result<(Vec<SupervisorEvent>, Ending), SupervisorError> {
        // t-6088 B3: a resume of this agent still starting its process, which the caller did not wait for (its bound passed): its
        // put-back ends that process instead of giving it to the agent this stop ends. The stop's events record the agent ended before
        // that: a node killed in between leaves the process with the ledger saying ended (follow-ups.md, "A process a node killed
        // mid-start").
        if self.agents.contains_key(id) || self.adapters.contains_key(id) {
            self.cancel_starting(id);
        }
        // Counted and marked for each ending taken below (an open ending: see `Self::still_ending`, `Self::shutdown`).
        let (endings, ending_agents) = (Arc::clone(&self.endings), Arc::clone(&self.ending_agents));
        // t-12146: a stop is a run's real end (a node letting its held agents go never stops them).
        self.end_job_env(id);
        self.notify_run(id, "", None);
        if let Some(e) = self.adapters.get_mut(id) {
            let mut events = Vec::new();
            e.restart_at = None;
            let already_ended = !e.running;
            let mut ending = Ending::none();
            if e.running {
                // A stop ends the adapter process too (`shutdown`, then kill), as it ends a terminal agent's process.
                if let Some(adapter) = e.adapter.take() {
                    // t-11732: the adapter's own scope, read now while its process lives, as a terminal agent's (t-11702).
                    let scope = scope_to_end(id, adapter.pid(), self.kinds.get(&e.agent.kind));
                    // #933: this launch's Git file goes once its process is ended and collected: it goes with the ending. F2590: what
                    // the adapter started is read by the ending too, before its session is asked to stop (see `end_adapter`).
                    ending = Ending::adapter(
                        OpenEnding::take(&endings, &ending_agents, id),
                        adapter,
                        e.session_id.clone(),
                        e.git_config.take(),
                        scope,
                    );
                }
                e.running = false;
            }
            // #933: an adapter whose output ended earlier but whose process has not been collected keeps its Git file until a later
            // poll sees the process gone.
            if e.adapter
                .as_mut()
                .is_none_or(|a| a.exit_status(Duration::ZERO).is_some())
            {
                e.git_config = None;
            }
            apply_state(
                &mut e.agent,
                &mut e.state_reported,
                AgentState::Done,
                Origin::Node,
                &mut events,
            );
            // ADR-0090: the prompts that waited for its turn will never be sent.
            e.forget_turns(&mut events);
            events.push(SupervisorEvent::Stopped {
                agent: id.clone(),
                already_ended,
            });
            return Ok((events, ending));
        }
        let entry = self
            .agents
            .get_mut(id)
            .ok_or_else(|| SupervisorError::NotFound(id.clone()))?;
        let mut events = Vec::new();
        entry.restart_at = None;
        // No terminal: its process exited and a restart was pending (the exit and the terminal's close were said then).
        let already_ended = entry.terminal.is_none();
        let started = entry.terminal.as_ref().and_then(|t| t.started());
        // The handle's drop kills the process and joins the actor: done by the ending, after the lock.
        // t-11702: the agent's own scope, read now while its process lives: what left its process group is ended there too.
        let scope = entry
            .terminal
            .as_ref()
            .and_then(|t| scope_to_end(id, t.pid(), self.kinds.get(&entry.agent.kind)));
        let terminals = &self.terminals;
        let ending = entry.terminal.take().map_or_else(Ending::none, |t| {
            // ADR-0100 Amendment C: copied by the ending once the process is gone, so its last output is in it.
            let output = terminals.hold_ended(id.as_str(), &t, true);
            let open = OpenEnding::take(&endings, &ending_agents, id);
            Ending::terminal(open, t, scope, output)
        });
        self.ended_usage.push((id.clone(), started));
        set_state(entry, AgentState::Done, Origin::Node, &mut events);
        events.push(SupervisorEvent::Stopped {
            agent: id.clone(),
            already_ended,
        });
        Ok((events, ending))
    }

    /// ADR-0060: whether an agent of `kind` can continue its own session: its manifest has a `[resume]` argv, or it runs through an
    /// adapter (an ACP bridge loads the session when the agent offers `loadSession`, and opens a new one otherwise).
    pub fn resumable(&self, kind: &str) -> bool {
        self.kinds.get(kind).is_some_and(|k| {
            k.manifest.resume.is_some() || k.manifest.driver(&bridge_program()).is_some()
        })
    }

    /// ADR-0060: whether Resume is offered for an agent the ledger holds as interrupted: the node has the agent's own session id and
    /// its kind can continue one. What `AgentInterrupted.resumable` says, wherever the node says it (ADR-0107: also `agent.list`).
    pub fn offers_resume(&self, e: &crate::ledger::Entry) -> bool {
        !e.session_id.is_empty() && self.resumable(&e.kind)
    }

    /// ADR-0060: puts an agent the node's session ledger holds as interrupted back as a stopped agent, so [`resume`](Self::resume)
    /// starts it under the same id, in the same folder and project. Nothing runs yet. `session` is the agent's own session id to
    /// continue, `None` for a new session.
    pub fn restore(&mut self, r: Restore) -> Result<(), SupervisorError> {
        if self.agents.contains_key(&r.id) || self.adapters.contains_key(&r.id) {
            return Err(SupervisorError::StillRunning(r.id));
        }
        // ADR-0134 decision 5 (M3.10): the resume launches with the account the run started with, or is refused (`removed`).
        if let Some(account) = &r.account {
            self.recall_account(&r.id, account);
        }
        let kind = self
            .kinds
            .get(&r.kind)
            .ok_or_else(|| SupervisorError::UnknownKind(r.kind.clone()))?;
        let worktree = (!r.directory).then(|| WorktreeId::new(r.folder.to_string_lossy()));
        if let Some(spec) = driver_of(&kind.manifest, &self.sandbox.node_paths()) {
            let mut agent = Agent::new(
                r.id.clone(),
                r.project,
                self.cfg.node.clone(),
                worktree,
                r.kind.clone(),
                IntegrationLevel::L3Adapter,
            );
            agent.session = r.session;
            self.adapters.insert(
                r.id,
                AdapterEntry {
                    agent,
                    // ADR-0154 Amendment A: a picked conversation stays one across a node's restart.
                    picked: r.picked,
                    state_reported: false,
                    run_id: None,
                    folder: r.directory.then(|| r.folder.clone()),
                    adapter: None,
                    session_id: String::new(),
                    worktree: r.folder,
                    branch: r.branch,
                    running: false,
                    spec,
                    checkout_root: None,
                    restarts: 0,
                    restart_at: None,
                    capabilities: Vec::new(),
                    options: SessionOptions::default(),
                    rich: AdapterRich::default(),
                    cuts_logged: false,
                    mesh: None,
                    // ADR-0060: a resumed agent gets none of its launch options back (a resumed agent asks before acting again).
                    launch: LaunchChoice::default(),
                    git_config: None,
                    // ADR-0101: no process yet; the launch (or the take-up) that follows records how it runs.
                    confinement: Confinement::Unknown,
                    replayed: Vec::new(),
                    awaiting: (false, false),
                    verdict: None,
                    refusal: Arc::default(),
                    settling: None,
                    dropping: BTreeMap::new(),
                },
            );
            return Ok(());
        }
        if kind.manifest.process.launch.is_empty() {
            return Err(SupervisorError::UnknownKind(r.kind));
        }
        let mut agent = Agent::new(
            r.id.clone(),
            r.project,
            self.cfg.node.clone(),
            worktree,
            r.kind,
            IntegrationLevel::L1Manifest,
        );
        // ADR-0118 Amendment D: the pair holds while its session is still the agent's.
        let fork = r
            .session
            .clone()
            .zip(r.fork_of)
            .filter(|(session, from)| session != from);
        // t-12337: likewise the conversation the held one moved to.
        let moved = r
            .moved
            .zip(r.session.clone())
            .filter(|(moved, from)| moved != from);
        agent.session = r.session;
        self.agents.insert(
            r.id,
            Entry {
                agent,
                state_reported: false,
                run_id: None,
                folder: r.directory.then(|| r.folder.clone()),
                worktree: r.folder,
                branch: r.branch,
                terminal: None,
                pacer: Pacer::default(),
                gate: agora_adapters::Gate::default(),
                inputs_seen: 0,
                report_run: ReportRun::default(),
                calls: Default::default(),
                next_check: Instant::now(),
                inside: None,
                front: FrontLook::default(),
                blank_since: None,
                blank: false,
                nudge: None,
                restarts: 0,
                restart_at: None,
                scope_doubt: None,
                gave_up: false,
                extras: Extras::default(),
                private_config: r.private_config,
                carry_on: r.carry_on,
                carried_on: false,
                // Restored without a process: a take-up from the holder (`adopt_held`) is long past its start; a resume opens it.
                startup: None,
                refused: None,
                startup_prompt: false,
                entered: true,
                notice_typing: false,
                wake_turn: Default::default(),
                prompts_typing: 0,
                left: None,
                native_since: None,
                unspoken: None,
                fresh_next: false,
                fork_wait: None,
                // ADR-0154: a picked conversation stays one, so its resume never falls back to a new conversation.
                picked: r.picked,
                // ADR-0118 Amendment D: the pair holds while its session is still the agent's.
                fork,
                moved,
                launch_fork: None,
                // A cold resume revalidates the ledger's options before spawning.
                launch: LaunchChoice::default(),
            },
        );
        Ok(())
    }

    /// ADR-0060 Amendment A: whether the agent's last resume carried the kind's "carry on" message.
    pub fn carried_on(&self, id: &AgentId) -> bool {
        self.agents.get(id).is_some_and(|e| e.carried_on)
    }

    /// ADR-0060 Amendment A, item 4: the sentence the chat agent `id`, resumed just now, gets as a prompt: its kind's, and only when the
    /// conversation asked for was loaded. A new one, which a bridge opens for an agent that cannot load, has nothing to carry on.
    pub(crate) fn carry_on_prompt(&self, id: &AgentId) -> Option<String> {
        let e = self.adapters.get(id)?;
        let loaded = e.agent.session.as_deref() == Some(e.session_id.as_str());
        let resume = self.kinds.get(&e.agent.kind)?.manifest.resume.as_ref()?;
        resume.continue_text.clone().filter(|_| loaded)
    }

    /// ADR-0060: takes back a [`restore`](Self::restore) whose resume failed, so the agent stays only in the ledger. Also
    /// lets go of an agent's ended run: for a new session of it, and when the person forgets it. A running one is left as it is.
    pub fn unrestore(&mut self, id: &AgentId) {
        if self.agents.get(id).is_some_and(|e| e.terminal.is_none()) {
            self.agents.remove(id);
        }
        if self.adapters.get(id).is_some_and(|e| !e.running) {
            self.adapters.remove(id);
        }
        self.parents.remove(id);
        self.kept_shared.remove(id);
    }

    /// RM-19 (#903): a start that failed without a stable reason of its own (its process could not be started, or an adapter or the
    /// ACP bridge ended before it answered) for a kind whose program this machine cannot find is said as that
    /// (`agent.program_missing`), by the same check that marks the kind "not installed" ([`Self::kinds`]), instead of as an internal
    /// error. The cause still goes to the node's log.
    pub(super) fn program_missing(&self, kind: &str, e: SupervisorError) -> SupervisorError {
        program_missing_from(kind, self.program_of(kind).as_ref(), e)
    }

    /// The kind's program and where it may be installed, for [`program_missing_from`] (t-6088 B: taken under the lock, judged without).
    pub(super) fn program_of(&self, kind: &str) -> Option<(String, Vec<PathBuf>)> {
        self.kinds.get(kind).and_then(|k| {
            crate::manifests::program(&k.manifest).map(|p| {
                (
                    p.to_string(),
                    crate::manifests::install_dirs(&k.manifest, &self.sandbox.node_paths()),
                )
            })
        })
    }

    /// Start a stopped (or given-up) agent again in its worktree.
    pub fn resume(
        &mut self,
        id: &AgentId,
        now: Instant,
    ) -> Result<Vec<SupervisorEvent>, SupervisorError> {
        self.resume_in(id, now, None)
    }

    /// [`Self::resume`]; `checked` is the agent's selected folder, held by the caller from before it checked that folder (F1021). A
    /// selected folder is held here when not given. A terminal agent starts in that folder, never in whatever the path names by then.
    pub fn resume_in(
        &mut self,
        id: &AgentId,
        now: Instant,
        checked: Option<agora_platform::HeldFolder>,
    ) -> Result<Vec<SupervisorEvent>, SupervisorError> {
        // t-6088 B3: the three steps in one go, under the caller's lock (a caller that may let it go runs them itself).
        let mut step = self.prepare_resume(id, checked)?;
        let spawned = step.spawn();
        self.put_back_resume(*step, spawned, now)
            .map_err(super::start::FailedStart::undo)
    }
}

#[cfg(test)]
mod shell_launch_tests {
    use super::*;
    use crate::manifests::{shell_manifest, Loaded, Source, SHELL_KIND};

    #[test]
    fn a_confined_builtin_shell_and_a_folder_override_keep_their_program(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let mut supervisor = Supervisor::new(SupervisorConfig {
            node: NodeId::new("shell-launch-test"),
            restart: RestartPolicy::default(),
            terminal: TerminalOptions::default(),
            limits: NodeLimits::default(),
        });
        supervisor.register_loaded(Loaded {
            manifest: shell_manifest()?,
            source: Source::BuiltIn,
        });
        let ordinary = vec![agora_platform::default_shell()];
        assert_eq!(
            supervisor.terminal_argv(SHELL_KIND, &ordinary, true),
            ordinary
        );

        let custom = Manifest::parse(
            "kind = 'shell'\ndisplay_name = 'Shell'\nversion = '1'\nmin_engine = 1\n[process]\nlaunch = ['custom-shell', '--custom']\n",
        )?;
        let argv = custom.process.launch.clone();
        supervisor.register_loaded(Loaded {
            manifest: custom,
            source: Source::Folder(PathBuf::from("shell.toml")),
        });
        assert_eq!(supervisor.terminal_argv(SHELL_KIND, &argv, false), argv);
        Ok(())
    }
}

/// The name of an agent's own scope, `agora-<agent id>-<start in ns since the epoch>-<process id>-<start number>`: unique among the
/// user manager's units, or systemd-run refuses the start ("already loaded") and the agent ends at once. The time alone is not: two
/// supervisors in one process (the tests' fixtures, each with its own `agent-1`) or two nodes of one user can start an agent of one
/// id in the same nanosecond (t-3936). The prefix stays `agora-agent-…` for the platform's sweep of empty agent scopes.
pub(super) fn own_scope_name(agent: &str, nanos: u128) -> String {
    static STARTS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = STARTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("agora-{agent}-{nanos}-{}-{n}", std::process::id())
}

#[cfg(test)]
mod own_scope_tests {
    /// t-3936: two supervisors in one process (the tests' fixtures, each with its own `agent-1`) can start an agent in the same
    /// nanosecond; the second scope's name must differ, or systemd-run refuses it and the agent never draws a screen.
    #[test]
    fn two_starts_of_one_agent_id_in_the_same_nanosecond_get_two_scopes() {
        let (a, b) = (
            super::own_scope_name("agent-1", 7),
            super::own_scope_name("agent-1", 7),
        );
        assert_ne!(a, b);
        assert!(a.starts_with("agora-agent-1-") && b.starts_with("agora-agent-1-"));
    }
}

/// t-4575: a confined start with namespaces that failed with no stable reason of its own (its program is there) while this node's own
/// program file was replaced since it started is said as `agent.node_restart_needed`: the start step is the node's own image (ADR-0160
/// step 3), which the AppArmor profile naming that path may no longer cover, so the namespace's setup is refused until the node
/// restarts. `replaced_under_namespaces`: the start was namespaced and the image replaced. The cause still goes to the node's log.
/// [`Supervisor::program_missing`] with the kind's program found before ([`Supervisor::program_of`]).
pub(super) fn program_missing_from(
    kind: &str,
    program: Option<&(String, Vec<PathBuf>)>,
    e: SupervisorError,
) -> SupervisorError {
    let SupervisorError::Spawn(text) = &e else {
        return e;
    };
    let Some((program, dirs)) = program else {
        return e;
    };
    if crate::doctor::locate_with(&agora_adapters::package::agora_home(), program, dirs).is_some() {
        return e;
    }
    crate::log_line!("agent start failed: {text:?}");
    SupervisorError::ProgramMissing(kind.to_string(), program.clone())
}

pub(super) fn restart_needed(
    kind: &str,
    replaced_under_namespaces: bool,
    e: SupervisorError,
) -> SupervisorError {
    let SupervisorError::Spawn(text) = &e else {
        return e;
    };
    if !replaced_under_namespaces {
        return e;
    }
    crate::log_line!("agent start failed after this node's program was replaced: {text:?}");
    SupervisorError::NodeRestartNeeded(kind.to_string())
}

#[cfg(test)]
mod restart_needed_tests {
    use super::*;

    #[test]
    fn a_failed_namespaced_start_under_a_replaced_program_asks_for_the_nodes_restart_and_nothing_else_does(
    ) {
        let spawn = || SupervisorError::Spawn("Operation not permitted (os error 1)".into());
        assert!(matches!(
            restart_needed("shell", true, spawn()),
            SupervisorError::NodeRestartNeeded(k) if k == "shell"
        ));
        // Not namespaced, or the program not replaced: the failure stays as it was.
        assert!(matches!(
            restart_needed("shell", false, spawn()),
            SupervisorError::Spawn(_)
        ));
        // A failure with a reason of its own keeps it (a program this machine cannot find is that, first).
        assert!(matches!(
            restart_needed(
                "shell",
                true,
                SupervisorError::ProgramMissing("shell".into(), "sh".into())
            ),
            SupervisorError::ProgramMissing(..)
        ));
        let wire = SupervisorError::NodeRestartNeeded("shell".into()).to_protocol();
        assert_eq!(wire.code, agora_protocol::ErrorCode::AgentNodeRestartNeeded);
    }
}

/// ADR-0162 (b): the first login that goes into an agent's environment because the holder is older than link version 4 (one an update
/// left running): one log line with a stable code, so a person can see why a login a kind reads from a descriptor is in its
/// environment until that holder ends (T29).
fn log_pass_by_env_once(holder_pid: u32) {
    static LOGGED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if !LOGGED.swap(true, std::sync::atomic::Ordering::Relaxed) {
        crate::log_line!("holder.pass_by_env: login in the environment, holder_pid={holder_pid} holder_link_version_below=4");
    }
}

/// ADR-0162 (b): what a held start that passes a login does after a try the holder answered with an error. The login is passed once
/// at most: only a try that provably started nothing leaves the pipe for another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PassingTry {
    /// Nothing reached the holder whole (`NotSent`), or it refused the request before starting anything (any refusal but the two
    /// below): try again with a fresh session; after the last try the node's own start passes the same pipe.
    Again,
    /// The holder refused to start it (`Failed`, `AgentExists`) before anything ran (a holder that fails after the spawn of a start
    /// with a login ends the link instead): the node's own start passes the same pipe.
    Node,
    /// The holder may have started it, so it may have read the login: whatever the holder has is ended and the start fails.
    Fail,
}

fn after_passing_try(e: &LinkError) -> PassingTry {
    match e {
        LinkError::NotSent(_) => PassingTry::Again,
        LinkError::Refused(HolderRefusal::Failed | HolderRefusal::AgentExists, _) => {
            PassingTry::Node
        }
        // t-6783: a holder too old to take is refused at its hello, before anything is sent, so nothing started.
        LinkError::Refused(..) | LinkError::TooOld(_) => PassingTry::Again,
        // ADR-0202 decision 1: nothing was sent (`false`), or the answer is owed; the caller says which it is (`SupervisorError::KeeperLate`).
        LinkError::Late(_)
        | LinkError::Io(_)
        | LinkError::Closed
        | LinkError::Malformed(_)
        | LinkError::NotHolder => PassingTry::Fail,
    }
}

#[cfg(test)]
mod passing_try_tests {
    use super::*;

    /// agent-204's review of t-5136 1b: a passing start that never reached the holder is tried again with the pipe untouched; one the
    /// holder refused before its spawn is the node's; every answer that leaves the start unknown fails it.
    #[test]
    fn a_passing_start_is_tried_again_only_when_nothing_can_have_started() {
        use std::io;
        let not_sent = LinkError::NotSent(io::Error::from(io::ErrorKind::BrokenPipe));
        assert_eq!(after_passing_try(&not_sent), PassingTry::Again);
        for code in [
            HolderRefusal::BadRequest,
            HolderRefusal::Busy,
            HolderRefusal::NotAttached,
        ] {
            assert_eq!(
                after_passing_try(&LinkError::Refused(code, 4)),
                PassingTry::Again,
                "{code:?}"
            );
        }
        for code in [HolderRefusal::Failed, HolderRefusal::AgentExists] {
            assert_eq!(
                after_passing_try(&LinkError::Refused(code, 4)),
                PassingTry::Node,
                "{code:?}"
            );
        }
        for e in [
            LinkError::Io(io::Error::from(io::ErrorKind::TimedOut)),
            LinkError::Closed,
            LinkError::Malformed("x"),
            LinkError::NotHolder,
        ] {
            assert_eq!(after_passing_try(&e), PassingTry::Fail, "{e}");
        }
    }
}

/// t-6088: what a stop leaves to end once the supervisor's lock is let go (see [`Supervisor::stop_detached`]): an adapter's session
/// stop and its end with what it started, then its launch's Git file; or a terminal's handle, whose drop kills its process group and
/// joins its actor. Ended by [`Ending::finish`], or when dropped. Counted while it runs, so the node's shutdown can wait for it.
#[must_use = "an ending runs when finished or dropped: let the supervisor's lock go first"]
pub struct Ending {
    what: EndingWhat,
    /// Counted in the supervisor's endings while this one is open; let go after the ending ran.
    _open: Option<OpenEnding>,
}

enum EndingWhat {
    Nothing,
    /// t-11732: with the agent's own scope on Linux too, as a terminal's.
    Adapter {
        adapter: Adapter,
        session: String,
        git: Option<crate::gitconfig::LaunchFile>,
        scope: Option<(AgentId, agora_platform::AgentScope)>,
    },
    /// t-11702: with the agent's own scope on Linux (found before the kill), whose leftovers end after [`SCOPE_GRACE`].
    /// ADR-0100 Amendment C: with its screen, copied after the kill.
    Terminal(
        TerminalHandle,
        Option<(AgentId, agora_platform::AgentScope)>,
        crate::terminal::EndedOutput,
    ),
}

/// t-11702: how long a stopped agent's own scope gets to empty by itself (helpers that end on the hangup) before what is left in it is
/// ended.
pub(super) const SCOPE_GRACE: Duration = Duration::from_secs(2);

/// Only the extra Linux scope cleanup is optional. The process group or Windows job
/// still ends through the normal terminal or adapter stop.
///
/// t-19510: the name alone does not make a scope the agent's. A node that an agent runs has an agent of the same id too, and where that one
/// got no scope it stands in the outer agent's: ending that would end the outer agent and all it runs. But so do that node and what
/// started the agent, so a scope either of them stands in is never ended, nor one where that cannot be told. Both may have gone or stand
/// elsewhere by now (a node started again); the outer agent is still older than this one, so the agent must be the oldest there too.
pub(super) fn scope_to_end(
    id: &AgentId,
    pid: u32,
    kind: Option<&KindEntry>,
) -> Option<(AgentId, agora_platform::AgentScope)> {
    let scope = agora_platform::agent_scope_named(pid, id.as_str())?;
    let apart = agora_platform::stands_in_scope(std::process::id(), &scope.unit) == Some(false)
        && agora_platform::starter_stands_in_scope(pid, &scope.unit) == Some(false)
        && agora_platform::oldest_in_scope(pid, &scope) == Some(true);
    if !apart {
        crate::log_line!(
            "agent stop: {} skipped scope cleanup: {} is not known to be its own",
            id.as_str(),
            scope.unit
        );
        return None;
    }
    if kind.and_then(|k| k.manifest.process.end_own_scope) == Some(false) {
        crate::log_line!(
            "agent stop: {} skipped scope cleanup for shared helpers (end_own_scope=false)",
            id.as_str()
        );
        return None;
    }
    Some((id.clone(), scope))
}

/// t-11702, t-11732: ends what is left in a stopped agent's own scope after [`SCOPE_GRACE`], on a thread of its own (see the ending of a
/// terminal agent in [`Ending`]'s drop).
fn end_scope_later(scope: Option<(AgentId, agora_platform::AgentScope)>) {
    if let Some((agent, scope)) = scope {
        let end = move || {
            let left = agora_platform::end_agent_scope(&scope, SCOPE_GRACE);
            if left > 0 {
                crate::log_line!(
                    "agent stop: {} ended {left} processes left in its own scope",
                    agent.as_str()
                );
            }
        };
        // Shared, so a thread that cannot be had leaves it here to be done at once.
        let slot = Arc::new(Mutex::new(Some(end)));
        let take = |slot: &Mutex<Option<_>>| slot.lock().unwrap_or_else(|e| e.into_inner()).take();
        let theirs = Arc::clone(&slot);
        let spawned = std::thread::Builder::new()
            .name("agora-scope-end".into())
            .spawn(move || {
                if let Some(end) = take(&theirs) {
                    end();
                }
            });
        if spawned.is_err() {
            if let Some(end) = take(&slot) {
                end();
            }
        }
    }
}

/// One open ending: counted in the supervisor's endings, and its agent marked as still ending, until the ending ran.
struct OpenEnding {
    count: Arc<std::sync::atomic::AtomicUsize>,
    agents: Arc<Mutex<BTreeSet<AgentId>>>,
    agent: AgentId,
}

impl OpenEnding {
    fn take(
        count: &Arc<std::sync::atomic::AtomicUsize>,
        agents: &Arc<Mutex<BTreeSet<AgentId>>>,
        agent: &AgentId,
    ) -> Self {
        count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        agents
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(agent.clone());
        Self {
            count: Arc::clone(count),
            agents: Arc::clone(agents),
            agent: agent.clone(),
        }
    }
}

impl Drop for OpenEnding {
    fn drop(&mut self) {
        self.agents
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.agent);
        self.count.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

impl Ending {
    pub(crate) fn none() -> Self {
        Self {
            what: EndingWhat::Nothing,
            _open: None,
        }
    }

    fn adapter(
        open: OpenEnding,
        adapter: Adapter,
        session: String,
        git: Option<crate::gitconfig::LaunchFile>,
        scope: Option<(AgentId, agora_platform::AgentScope)>,
    ) -> Self {
        Self {
            what: EndingWhat::Adapter {
                adapter,
                session,
                git,
                scope,
            },
            _open: Some(open),
        }
    }

    fn terminal(
        open: OpenEnding,
        t: TerminalHandle,
        scope: Option<(AgentId, agora_platform::AgentScope)>,
        output: crate::terminal::EndedOutput,
    ) -> Self {
        Self {
            what: EndingWhat::Terminal(t, scope, output),
            _open: Some(open),
        }
    }

    /// Whether there is anything to end (an agent already ended has nothing).
    pub fn is_empty(&self) -> bool {
        matches!(self.what, EndingWhat::Nothing)
    }

    /// Ends it now: call with the supervisor's lock let go.
    pub fn finish(self) {
        drop(self);
    }
}

impl Drop for Ending {
    fn drop(&mut self) {
        match std::mem::replace(&mut self.what, EndingWhat::Nothing) {
            EndingWhat::Nothing => {}
            EndingWhat::Adapter {
                adapter,
                session,
                git,
                scope,
            } => {
                // F2590: what it started, read before its session is asked to stop (an adapter that ends meanwhile leaves its
                // children out of its tree).
                let before = processes_below(&adapter);
                let _ = adapter.stop_session(&session, "stop", Duration::from_secs(5));
                end_adapter(adapter, before, Duration::from_secs(1));
                // #933: the launch's Git file once its process is ended and collected.
                drop(git);
                // t-11732: what left the adapter's process group is still in its own scope, as for a terminal agent.
                end_scope_later(scope);
            }
            EndingWhat::Terminal(t, scope, output) => {
                drop(t);
                output.keep();
                // t-11702: helpers that left the agent's process group (setsid, a double fork) are still in its own scope: after a
                // grace, they end with it. Only the count is written, never a program's name or arguments. The grace runs on a thread
                // of its own, so it never holds up the stop's caller (the stop command's own thread, after the supervisor's lock is let
                // go: control/execute.rs), and several stops (a parent and its helpers) wait in parallel, not one after another. A held
                // agent's kill is asked of its holder and may not have ended the agent's own process yet: that process is then among
                // what is left, and the scope's end ends it too. The node's shutdown takes no part here: it detaches its held agents
                // and ends the others through their handles, never through an `Ending` with a scope.
                end_scope_later(scope);
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod profile_tests {
    //! t-11636 slice 5b (agent-249's condition 2): the launch's profile is assembled by [`Supervisor::terminal_profile`] exactly as the
    //! lines it replaced did, and a look at it ([`ProfileMode::Look`]) gives the same profile and makes nothing.
    use super::*;
    use crate::sandbox::{Level, SandboxPolicy};

    struct Rig {
        root: std::path::PathBuf,
        worktree: std::path::PathBuf,
        data: std::path::PathBuf,
        sup: Supervisor,
    }

    impl Drop for Rig {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    /// The rig's root is in the cargo target folder (the test binary's), never under the temp folder: a profile grants the temp
    /// folder itself on Linux (`/tmp`), which would reach the rig's data folder, a path of the node's own, and refuse the launch
    /// (`protected_path_reachable`), as it must. A node's data folder is never under it. `None` (the test says it did not run) when the
    /// test binary has no such folder above it.
    fn rig(name: &str) -> Option<Rig> {
        let Some(target) = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.ancestors().nth(3).map(std::path::Path::to_path_buf))
        else {
            eprintln!("skipped: no cargo target folder above the test binary");
            return None;
        };
        let root = target.join(format!("agora-profile-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let worktree = root.join("wt");
        let data = root.join("data");
        for d in [
            &worktree,
            &data,
            &root.join("shared"),
            &root.join("account"),
        ] {
            std::fs::create_dir_all(d).unwrap();
        }
        let data = std::fs::canonicalize(&data).unwrap();
        let mut sup = Supervisor::new(SupervisorConfig {
            node: NodeId::new("n"),
            restart: RestartPolicy::default(),
            terminal: TerminalOptions::default(),
            limits: NodeLimits::default(),
        });
        sup.set_sandbox(SandboxPolicy {
            level: Level::Worktree,
            data_dir: Some(data.clone()),
            ..Default::default()
        });
        sup.jobs_data = Some(data.clone());
        sup.attachments_data = Some(data.clone());
        sup.browser = Some(agora_platform::BrowserLauncher {
            browser: root.join("browser"),
            shims: None,
            files: vec![root.join("browser-file")],
        });
        Some(Rig {
            root,
            worktree,
            data,
            sup,
        })
    }

    fn extras(root: &std::path::Path) -> Extras {
        Extras {
            read: vec![root.join("shared")],
            socket: Some(root.join("agent.sock")),
            hook_settings: Some(agora_platform::HookSettings {
                root: root.join("hooks"),
                names: vec!["agent-1.json".into()],
                journal: root.join("journal"),
            }),
            ..Extras::default()
        }
    }

    /// The lines of `plan_terminal_once` that [`Supervisor::terminal_profile`] replaced, copied as they were (2026-12-21, de4dc5f15).
    #[allow(clippy::too_many_arguments)]
    fn inline(
        sup: &Supervisor,
        id: &AgentId,
        project: &str,
        kind: &str,
        worktree: &std::path::Path,
        program: Option<String>,
        account: Option<super::super::config::AccountLaunch>,
        extras: &Extras,
    ) -> Result<Option<agora_platform::Sandbox>, SupervisorError> {
        let sb = sup.sandbox.for_agent(project, kind);
        let mut sandbox = program.and_then(|p| sup.sandbox_for(project, kind, worktree, &p));
        if let Some(profile) = &mut sandbox {
            super::super::config::grant_account(profile, account.as_ref());
        }
        if let Some(profile) = &mut sandbox {
            sup.grant_attachments(id, profile);
            sup.grant_job_logs(id, profile);
            profile.read.extend(extras.read.iter().cloned());
            if let Some(browser) = sup.browser.as_ref().filter(|_| extras.socket.is_some()) {
                profile.read.extend(browser.files.iter().cloned());
                profile.node_reads.extend(browser.files.iter().cloned());
            }
            profile.node_reads.extend(extras.read.iter().cloned());
            profile.hook_settings = extras.hook_settings.clone();
            own_socket(profile, extras.socket.as_deref());
        }
        if let Some(profile) = &mut sandbox {
            sup.refuse_reachable(project, kind, profile)?;
            profile.git_config = sb.git_config(profile);
            crate::gitconfig::grant_companions(profile);
        }
        Ok(sandbox)
    }

    /// Each launch writes a Git file of its own: `new`'s name is read as `old`'s, so the rest is compared as it is.
    fn renamed(mut p: agora_platform::Sandbox, new: &str, old: &str) -> agora_platform::Sandbox {
        let swap = |q: &std::path::PathBuf| {
            std::path::PathBuf::from(q.to_string_lossy().replace(new, old))
        };
        p.read = p.read.iter().map(swap).collect();
        p.node_reads = p.node_reads.iter().map(swap).collect();
        p.git_config = p.git_config.as_ref().map(swap);
        p
    }

    fn file_name(p: &agora_platform::Sandbox) -> String {
        p.git_config
            .as_ref()
            .and_then(|g| g.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .expect("a launch's Git file")
    }

    fn program() -> String {
        std::env::current_exe()
            .unwrap()
            .to_string_lossy()
            .into_owned()
    }

    fn account(root: &std::path::Path) -> super::super::config::AccountLaunch {
        ("ACCOUNT_DIR".into(), root.join("account"), "acc-1".into())
    }

    /// The oracle: every field of the launch's profile is what the replaced lines gave (with an account, the node's launcher files, a
    /// hooks file and a socket), and neither confines anything without a program.
    #[test]
    fn a_launchs_profile_is_assembled_as_the_lines_it_replaced() {
        let Some(r) = rig("oracle") else {
            return;
        };
        let id = AgentId::new("agent-11636");
        let x = extras(&r.root);
        let old = inline(
            &r.sup,
            &id,
            "p",
            "k",
            &r.worktree,
            Some(program()),
            Some(account(&r.root)),
            &x,
        )
        .unwrap()
        .expect("confined");
        let new = r
            .sup
            .terminal_profile(
                &id,
                "p",
                "k",
                &r.worktree,
                Some(&program()),
                Some(&account(&r.root)),
                &x,
                ProfileMode::Launch,
            )
            .unwrap()
            .expect("confined");
        assert!(crate::gitconfig::launch_file_name(std::ffi::OsStr::new(
            &file_name(&new)
        )));
        assert_eq!(
            new.git_config.as_ref().and_then(|g| g.parent()),
            old.git_config.as_ref().and_then(|g| g.parent())
        );
        let (new_name, old_name) = (file_name(&new), file_name(&old));
        let new = renamed(new, &new_name, &old_name);
        assert_eq!(new, old);
        // Every field this slice's check reads is there, so equality above is not of two empty profiles.
        assert!(new.write.iter().any(|w| w.ends_with("account")));
        assert!(new.read.iter().any(|p| p.ends_with("shared")));
        assert!(new.read.iter().any(|p| p.ends_with("browser-file")));
        assert!(new.sockets.iter().any(|p| p.ends_with("agent.sock")));
        assert!(new.hook_settings.is_some());
        assert!(!new.programs.is_empty() || !cfg!(windows));
        assert!(
            new.read.iter().filter(|p| p.starts_with(&r.data)).count() >= 2,
            "the job-log and attachment folders: {:?}",
            new.read
        );
        assert_eq!(
            r.sup
                .terminal_profile(
                    &id,
                    "p",
                    "k",
                    &r.worktree,
                    None,
                    None,
                    &x,
                    ProfileMode::Launch
                )
                .unwrap(),
            inline(&r.sup, &id, "p", "k", &r.worktree, None, None, &x).unwrap()
        );
    }

    /// A look at a launched agent's profile, with the launch's Git file as its record, gives the launch's profile; a look makes no
    /// folder and writes no Git file; a record that is not a launch file of this node's names none.
    #[test]
    fn a_look_gives_the_launchs_profile_and_makes_nothing() {
        let Some(r) = rig("look") else {
            return;
        };
        let id = AgentId::new("agent-11637");
        let x = extras(&r.root);
        let git_dir = crate::gitconfig::directory(&r.data);
        let look = |sup: &Supervisor, recorded: Option<&std::path::Path>| {
            let temp = crate::sandbox::TempBefore::of(&r.worktree);
            let got = sup
                .terminal_profile(
                    &id,
                    "p",
                    "k",
                    &r.worktree,
                    Some(&program()),
                    Some(&account(&r.root)),
                    &x,
                    ProfileMode::Look {
                        git_config: recorded,
                    },
                )
                .unwrap()
                .expect("confined");
            temp.take_back();
            got
        };
        let before = look(&r.sup, None);
        assert!(before.git_config.is_none());
        assert!(!r.data.join("jobs").exists() && !r.data.join("attachments").exists());
        assert!(
            !git_dir.exists() || std::fs::read_dir(&git_dir).unwrap().next().is_none(),
            "no Git file written"
        );
        let launched = r
            .sup
            .terminal_profile(
                &id,
                "p",
                "k",
                &r.worktree,
                Some(&program()),
                Some(&account(&r.root)),
                &x,
                ProfileMode::Launch,
            )
            .unwrap()
            .expect("confined");
        let file = launched.git_config.clone().expect("the launch's Git file");
        let files = || std::fs::read_dir(&git_dir).unwrap().count();
        let written = files();
        assert_eq!(look(&r.sup, Some(&file)), launched);
        assert_eq!(files(), written, "a look writes no Git file");
        // Not the launch's file: another name in the folder, the right name elsewhere, a name that is gone.
        let other = git_dir.join("agent-not-a-launch-file");
        std::fs::write(&other, "x").unwrap();
        let elsewhere = r.root.join(file.file_name().unwrap());
        std::fs::write(&elsewhere, "x").unwrap();
        let gone = git_dir.join(format!("agent-{:032x}", 0u128));
        for wrong in [&other, &elsewhere, &gone] {
            let got = look(&r.sup, Some(wrong));
            assert!(got.git_config.is_none(), "{wrong:?}");
        }
    }
}

/// A terminal agent's restart whose process could not even start: a failed attempt, tried again after the backoff or given up.
fn could_not_start(
    id: &AgentId,
    entry: &mut Entry,
    policy: &RestartPolicy,
    now: Instant,
    events: &mut Vec<SupervisorEvent>,
) {
    if entry.restarts < policy.max_restarts {
        let after = policy.delay(entry.restarts);
        entry.restart_at = Some(now + after);
        events.push(SupervisorEvent::Restarting {
            agent: id.clone(),
            attempt: entry.restarts + 1,
            after,
        });
    } else {
        entry.gave_up = true;
        events.push(SupervisorEvent::GaveUp {
            agent: id.clone(),
            exit_code: None,
        });
    }
}
