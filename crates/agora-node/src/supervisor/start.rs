//! Registering kinds and starting agents: checks, worktrees, the mesh, injected configuration and adapters.

use super::config::{give_back_worktree, make_start_worktree};
use super::*;

impl Supervisor {
    /// Make an agent kind available. Replaces a previous manifest of the same kind.
    pub fn register(&mut self, manifest: Manifest) {
        // A hand-made description of a kind replaces a registry one of the same name: it is no longer the registry's (#1133 F5).
        self.registry_kinds.remove(&manifest.kind);
        self.register_kind(manifest, false);
    }

    /// [`Self::register`] for a kind converted from the ACP registry (ADR-0092, `manifests::Source::Registry`): the owner's
    /// `agents.registry` policy and the signed-start rule apply to it, by its origin, never by its name alone.
    pub fn register_from_registry(&mut self, manifest: Manifest) {
        self.registry_kinds.insert(manifest.kind.clone());
        self.register_kind(manifest, false);
    }

    /// [`Self::register`] or [`Self::register_from_registry`], by where the description came from.
    pub fn register_loaded(&mut self, loaded: crate::manifests::Loaded) {
        self.register_prepared(PreparedKind::new(loaded));
    }

    /// [`Self::register_loaded`] of a kind whose detectors were built before the lock was taken (t-10929).
    pub fn register_prepared(&mut self, prepared: PreparedKind) {
        let PreparedKind {
            entry,
            from_registry,
        } = prepared;
        if from_registry {
            self.registry_kinds.insert(entry.manifest.kind.clone());
        } else {
            self.registry_kinds.remove(&entry.manifest.kind);
        }
        self.kinds.insert(entry.manifest.kind.clone(), entry);
    }

    fn register_kind(&mut self, manifest: Manifest, built_in_shell: bool) {
        self.kinds.insert(
            manifest.kind.clone(),
            KindEntry::new(manifest, built_in_shell),
        );
    }

    /// ADR-0108: an agent can be running, waiting to restart, or between steps of a start or stop. A forget must leave it alone.
    pub fn live(&self, id: &AgentId) -> bool {
        self.agents
            .get(id)
            .is_some_and(|e| e.terminal.is_some() || e.restart_at.is_some())
            || self
                .adapters
                .get(id)
                .is_some_and(|a| a.running || a.restart_at.is_some())
            || self.still_starting(id)
            || self.still_ending(id)
    }

    /// Agents that are running or waiting for a restart.
    pub(super) fn active(&self) -> usize {
        self.agents
            .values()
            .filter(|e| e.terminal.is_some() || e.restart_at.is_some())
            .count()
    }

    /// ADR-0210: the machine's pauses.
    pub fn pauses(&self) -> &Arc<crate::pause_run::PauseRun> {
        &self.pauses
    }

    /// Whether another agent may run in `project` now: no pause covers it (ADR-0210), and the node's limits leave room. A restart
    /// after a crash is no new work and does not ask.
    pub(super) fn check_room(&self, project: &str) -> Result<(), SupervisorError> {
        if self.pauses.holds_project(project) {
            return Err(SupervisorError::Pausing);
        }
        self.check_limits()
    }

    fn check_limits(&self) -> Result<(), SupervisorError> {
        // t-5903: and the starts making their worktree now, without the lock.
        let active = self.active()
            + self
                .pending_starts
                .load(std::sync::atomic::Ordering::SeqCst)
            + self
                .adapters
                .values()
                .filter(|a| a.running || a.restart_at.is_some())
                .count();
        for (resource, max) in [
            ("agents", self.cfg.limits.max_agents),
            ("terminals", self.cfg.limits.max_terminals),
        ] {
            if let Some(max) = max {
                if active >= max {
                    return Err(SupervisorError::ResourceLimit {
                        resource,
                        limit: max as u64,
                    });
                }
            }
        }
        Ok(())
    }

    /// Disk used by an agent's worktree.
    pub fn disk_usage(&self, id: &AgentId) -> Result<crate::files::DiskUsage, SupervisorError> {
        let e = self
            .agents
            .get(id)
            .ok_or_else(|| SupervisorError::NotFound(id.clone()))?;
        crate::files::disk_usage(&e.worktree).map_err(|e| SupervisorError::Spawn(e.to_string()))
    }

    /// An agent that cannot be confined is not started unconfined (ADR-0047), and is refused before anything (a worktree) is created.
    /// #897: an agent of a kind started as a plain process (an adapter or ACP bridge) also needs the platform to confine a command,
    /// which Windows cannot yet; before, it failed only at spawn, after its worktree was made, as an internal error.
    pub(super) fn refuse_unconfinable(
        &self,
        project: &str,
        kind: &str,
    ) -> Result<(), SupervisorError> {
        // Every start path checks this first, so the owner's registry policy is checked with it, and the account chosen for the
        // kind (ADR-0134).
        self.refuse_registry(kind)?;
        self.account_launch(project, kind, &self.account_choice(None))?;
        let structured = self
            .kinds
            .get(kind)
            .is_some_and(|k| k.manifest.driver(&bridge_program()).is_some());
        let sb = self.sandbox.for_agent(project, kind);
        let confinable = if structured {
            sb.enforceable_for_commands()
        } else {
            sb.enforceable()
        };
        if confinable {
            Ok(())
        } else {
            Err(SupervisorError::SandboxUnavailable(
                kind.to_string(),
                sb.level.name(),
            ))
        }
    }

    /// Create the agent's own worktree and start it there.
    pub fn start(&mut self, req: &StartRequest, now: Instant) -> Result<AgentId, SupervisorError> {
        self.start_with_options(req, &Requested::default(), now)
    }

    /// [`Self::start`] with the launch options a person chose (ADR-0059). Only the person's own start passes options: a helper an agent
    /// starts (ADR-0057) goes through [`Self::start`] and never gets one.
    pub fn start_with_options(
        &mut self,
        req: &StartRequest,
        options: &Requested,
        now: Instant,
    ) -> Result<AgentId, SupervisorError> {
        let checkout = start_checkout(&req.checkout);
        let p = self.prepare_start(req, checkout, options)?;
        let made = p.make_worktree();
        self.finish_start(p, made, now).map_err(FailedStart::undo)
    }

    /// t-5903, the first of a start's three steps, under the supervisor's lock: everything that judges the start, before anything is
    /// written. The agent is given a place among the node's limits ([`StartSlot`]) and its worktree is made next without the lock
    /// ([`PreparedStart::make_worktree`], `git worktree add`, half of a start's time), then [`Self::finish_start`] launches it (t-6088 B2:
    /// an adapter agent too, which was started here whole, under the lock). `checkout` is [`start_checkout`] of `req.checkout`, found before
    /// the lock (it runs git too).
    pub(crate) fn prepare_start(
        &mut self,
        req: &StartRequest,
        checkout: Result<git::CheckoutInfo, GitError>,
        options: &Requested,
    ) -> Result<Box<PreparedStart>, SupervisorError> {
        // ADR-0047 decision 1: the project decides the agent's level with its kind, so it is known before anything is judged. A folder
        // that is no checkout fails the start below, as before; until then it is judged without a project, which lines only raise, so
        // never less strictly than with one.
        let pid = checkout
            .as_ref()
            .map(|c| c.project.to_string())
            .unwrap_or_default();
        // Checked first: a refused start must not leave a worktree behind.
        self.check_room(&pid)?;
        let choice = self.launch_choice(&pid, &req.kind, options)?;
        let kind = self
            .kinds
            .get(&req.kind)
            .ok_or_else(|| SupervisorError::UnknownKind(req.kind.clone()))?;
        let driver = driver_of(&kind.manifest, &self.sandbox.node_paths());
        self.refuse_unconfinable(&pid, &req.kind)?;
        let argv = kind.manifest.process.launch.clone();
        let adapter = match driver {
            Some(mut spec) => {
                if let Some(p) = spec.command.first().and_then(|c| {
                    agora_adapters::package::revoked_publisher_of(
                        &agora_adapters::package::agora_home(),
                        c,
                    )
                }) {
                    return Err(SupervisorError::PublisherRevoked(req.kind.clone(), p));
                }
                if spec.command.is_empty() {
                    return Err(SupervisorError::UnknownKind(req.kind.clone()));
                }
                spec.command.extend(choice.args.iter().cloned());
                Some(spec)
            }
            None if argv.is_empty() => return Err(SupervisorError::UnknownKind(req.kind.clone())),
            None => None,
        };
        let checkout = checkout?;
        let worktree = req.worktree_root.join(&req.name);
        let branch = format!("agent/{}", req.name);
        // t-3447: a terminal agent's refusals before its worktree is made (an adapter's are checked as it is launched).
        if adapter.is_none() {
            self.refuse_reachable_before_writing(&pid, &req.kind, &worktree, &argv)?;
        }
        Ok(Box::new(PreparedStart {
            kind: req.kind.clone(),
            pid,
            choice,
            adapter,
            argv,
            checkout,
            worktree,
            branch,
            base: req.base.clone(),
            workspaces: self.workspaces.clone(),
            hook: self.worktree_hook.clone(),
            _slot: StartSlot::take(&self.pending_starts),
        }))
    }

    /// t-5903, a start's last step, under the supervisor's lock again, in one go: [`Self::prepare_launch`], its spawn and
    /// [`Self::put_back`] (t-6088 B, a caller that may let the lock go between them runs the three itself).
    pub(crate) fn finish_start(
        &mut self,
        p: Box<PreparedStart>,
        made: Result<git::StartWorktree, SupervisorError>,
        now: Instant,
    ) -> Result<AgentId, FailedStart> {
        let mut launch = self.prepare_launch(p, made)?;
        let spawned = launch.spawn();
        self.put_back(launch, spawned, now)
    }

    /// t-5903 and t-6088 B, a start's third step, under the supervisor's lock again: the agent is given its id and its launch is judged
    /// and prepared in the worktree `made` (the second step's result), every check of a launch included ([`Self::plan_first_launch`]).
    /// What may have changed while the lock was let go is judged again: the node is not stopping, the checkout is not being removed (a
    /// workspace's removal claim), the kind is still known. On a refusal or a failure the worktree is handed back in the error, to be
    /// given back after the lock is let go ([`FailedStart`]). Its process is started next, without the lock ([`LaunchStep::spawn`]).
    pub(crate) fn prepare_launch(
        &mut self,
        p: Box<PreparedStart>,
        made: Result<git::StartWorktree, SupervisorError>,
    ) -> Result<Box<LaunchStep>, FailedStart> {
        let PreparedStart {
            kind,
            pid,
            choice,
            adapter,
            argv,
            checkout,
            worktree,
            branch,
            workspaces,
            _slot,
            ..
        } = *p;
        let created = made.map_err(|error| FailedStart {
            error,
            undo: None,
            process: None,
        })?;
        let fail = |error, created| FailedStart {
            error,
            undo: Some(Box::new((workspaces.clone(), created))),
            process: None,
        };
        if self.shut_down {
            return Err(fail(
                SupervisorError::ShuttingDown(self.cfg.node.as_str().to_string()),
                created,
            ));
        }
        if let Err(e) = self.refuse_removing(&checkout.root) {
            return Err(fail(e, created));
        }
        if !self.kinds.contains_key(&kind) {
            return Err(fail(SupervisorError::UnknownKind(kind), created));
        }
        let id = self.new_agent_id();
        if let Some(spec) = adapter {
            let project = checkout.project.to_string();
            let mesh = self.adapter_mesh(&id, &kind, &project, &worktree);
            let enforceable = self.sandbox.for_agent(&project, &kind).enforceable();
            // A start that fails takes back the agent's private temp folder its profile made (agora-ac F1), and the worktree it made.
            let temp = crate::sandbox::TempBefore::of(&worktree);
            let planned = self
                .launch_account(&id, &project, &kind)
                .and_then(|account| {
                    // M8.4: given here, so a start that fails below drops them with the rest (the abort hook).
                    let skills =
                        self.adapter_skills(&id, &project, &kind, config::SharedLaunch::Fresh);
                    let (sandbox, git_config) = self.adapter_sandbox_with(
                        Some(&id),
                        &project,
                        &kind,
                        &worktree,
                        &spec.command[0],
                        account.as_ref(),
                        skills.as_ref(),
                    )?;
                    let runner = self.runner_folder(&kind, &id)?;
                    Ok(AdapterPlanned {
                        id: id.clone(),
                        kind: kind.clone(),
                        holder: self.holder.clone(),
                        spec: spec.clone(),
                        checkout_root: Some(checkout.root.clone()),
                        worktree: worktree.clone(),
                        resume: None,
                        folder: None,
                        sandbox,
                        mesh: mesh.clone(),
                        credentials: config::AdapterSkills::add_to(
                            skills.as_ref(),
                            self.credential_vars(&kind, account.as_ref()),
                        ),
                        git_config,
                        runner,
                        enforceable,
                        hold: self.sandbox.hold(),
                        program: self.program_of(&kind),
                    })
                })
                .map_err(|e| self.program_missing(&kind, e));
            let plan = match planned {
                Ok(planned) => self.adapter_plan(planned, temp),
                Err(e) => {
                    temp.take_back();
                    self.abort_start(&id);
                    return Err(fail(e, created));
                }
            };
            let agent = Agent::new(
                id.clone(),
                checkout.project,
                self.cfg.node.clone(),
                Some(WorktreeId::new(worktree.to_string_lossy())),
                kind.clone(),
                IntegrationLevel::L3Adapter,
            );
            return Ok(Box::new(LaunchStep {
                _starting: StartingMark::take(&self.starting_agents, &id),
                _picked: None,
                id,
                agent,
                kind,
                what: LaunchWhat::Adapter {
                    plan: Some(plan),
                    spec,
                    mesh,
                    picked: false,
                },
                choice,
                worktree,
                branch,
                checkout_root: checkout.root,
                folder: None,
                undo: Some(Box::new((workspaces, created))),
                spawning: Arc::clone(&self.spawning),
                hook: self.spawn_hook.clone(),
                _slot,
            }));
        }
        let extras = match self.inject(&id, &kind, &checkout.project.to_string(), &worktree, None) {
            Ok(x) => Extras {
                options: choice.args.clone(),
                ..x
            },
            Err(e) => {
                self.abort_start(&id);
                return Err(fail(e, created));
            }
        };
        let mut agent = Agent::new(
            id.clone(),
            checkout.project,
            self.cfg.node.clone(),
            Some(WorktreeId::new(worktree.to_string_lossy())),
            kind.clone(),
            IntegrationLevel::L1Manifest,
        );
        let plan = match self.plan_first_launch(&id, &pid, &kind, &argv, &worktree, &extras) {
            Ok((plan, session)) => {
                agent.session = session;
                plan
            }
            Err(e) => {
                self.abort_start(&id);
                return Err(fail(e, created));
            }
        };
        Ok(Box::new(LaunchStep {
            // Marked before the lock is let go: its mesh connections and reports wait for the put-back (`still_starting`).
            _starting: StartingMark::take(&self.starting_agents, &id),
            _picked: None,
            id,
            agent,
            kind,
            what: LaunchWhat::Terminal {
                plan: Some(plan),
                extras: Box::new(extras),
            },
            choice,
            worktree,
            branch,
            checkout_root: checkout.root,
            folder: None,
            undo: Some(Box::new((workspaces, created))),
            spawning: Arc::clone(&self.spawning),
            hook: self.spawn_hook.clone(),
            _slot,
        }))
    }

    /// t-6088 B, a start's last step, under the supervisor's lock again: the process `spawned` without the lock is put in the agent's
    /// place. What may have changed meanwhile is judged again, as [`Self::prepare_launch`] did: the node is not stopping, the checkout
    /// is not being removed, the kind is still known. What else a launch judged (the policy, the confinement, the accounts, the logins,
    /// the holder) is set when the node starts and never changes while it runs (daemon/node.rs), so it is not judged again: a login or
    /// an account changed during the spawn is one changed just after the start, which the running agent keeps either way. On a refusal
    /// the process is handed out in the error with the worktree, both ended once the lock is let go ([`FailedStart::undo`]).
    ///
    /// Until the put-back the agent is in no list of the supervisor's: a stop for its id answers `agent.not_found`, as it did while the
    /// whole start held the lock (the caller had no id yet), and the start puts it in afterwards.
    pub(crate) fn put_back(
        &mut self,
        mut launch: Box<LaunchStep>,
        spawned: Result<Spawned, SupervisorError>,
        now: Instant,
    ) -> Result<AgentId, FailedStart> {
        let id = launch.id.clone();
        let (error, process) = match spawned {
            Err(e) => (e, None),
            Ok(spawned) => {
                let refusal = if self.shut_down {
                    Some(SupervisorError::ShuttingDown(
                        self.cfg.node.as_str().to_string(),
                    ))
                } else if let Err(e) = self.refuse_removing(&launch.checkout_root) {
                    Some(e)
                } else if !self.kinds.contains_key(&launch.kind) {
                    Some(SupervisorError::UnknownKind(launch.kind.clone()))
                } else {
                    None
                };
                if let Some(e) = refusal {
                    (e, Some(Box::new(spawned)))
                } else {
                    let LaunchStep {
                        agent,
                        what,
                        choice,
                        worktree,
                        branch,
                        checkout_root,
                        folder,
                        _slot,
                        _starting,
                        ..
                    } = *launch;
                    match (what, spawned.0) {
                        (LaunchWhat::Terminal { extras, .. }, SpawnedWhat::Terminal(t)) => {
                            self.put_terminal(
                                &id, agent, *t, *extras, choice, worktree, branch, now,
                            );
                        }
                        (
                            LaunchWhat::Adapter {
                                spec, mesh, picked, ..
                            },
                            SpawnedWhat::Adapter(l),
                        ) => {
                            let (adapter, session_id, capabilities, git_config, confinement, _) =
                                *l;
                            // P2-16: judged by its first reports before it takes a prompt (by the tick; the caller waits for that
                            // off the lock).
                            let awaiting =
                                first_awaited(&capabilities, self.skip_permissions, confinement);
                            let mut agent = agent;
                            agent.session = Some(session_id.clone());
                            self.attach_adapter_wake(&adapter);
                            self.adapters.insert(
                                id.clone(),
                                AdapterEntry {
                                    agent,
                                    state_reported: false,
                                    run_id: process_run_id(adapter.pid(), adapter.is_held()),
                                    adapter: Some(adapter),
                                    session_id,
                                    worktree,
                                    branch,
                                    running: true,
                                    spec,
                                    checkout_root: Some(checkout_root),
                                    restarts: 0,
                                    restart_at: None,
                                    capabilities,
                                    options: SessionOptions::default(),
                                    rich: AdapterRich::default(),
                                    cuts_logged: false,
                                    mesh,
                                    launch: choice,
                                    folder,
                                    git_config,
                                    confinement,
                                    replayed: Vec::new(),
                                    awaiting,
                                    verdict: None,
                                    refusal: Arc::default(),
                                    settling: None,
                                    dropping: BTreeMap::new(),
                                    picked,
                                },
                            );
                        }
                        // A step spawns what it planned: a terminal for a terminal agent, an adapter for an adapter agent.
                        (_, other) => {
                            Spawned(other).end();
                            self.abort_start(&id);
                            return Err(FailedStart {
                                error: SupervisorError::Spawn("put back".into()),
                                undo: None,
                                process: None,
                            });
                        }
                    }
                    // The agent counts among the limits now, and is in the lists: its slot and its mark are let go (under this lock:
                    // no start in between counts it twice or not, no report finds it in neither).
                    drop(_slot);
                    drop(_starting);
                    self.publish_run(&id);
                    return Ok(id);
                }
            }
        };
        self.abort_start(&id);
        Err(FailedStart {
            error,
            undo: launch.undo.take(),
            process,
        })
    }

    /// t-6088 B1c: a launch its caller refuses at its put-back, for what the caller judges again there (a helper's parent no longer
    /// runs, its start grant ended): what `put_back` does with a refusal of its own. The process and the worktree are handed out in the
    /// error, ended once the lock is let go ([`FailedStart::undo`]); `error` is the error to hand back with them.
    pub(crate) fn refuse_launch(
        &mut self,
        mut launch: Box<LaunchStep>,
        spawned: Result<Spawned, SupervisorError>,
        error: SupervisorError,
    ) -> FailedStart {
        self.abort_start(&launch.id);
        self.cancelled_starts.remove(&launch.id);
        FailedStart {
            error,
            undo: launch.undo.take(),
            process: spawned.ok().map(Box::new),
        }
    }

    /// A terminal agent's entry, its process put in its place ([`Self::put_back`]).
    #[allow(clippy::too_many_arguments)] // each is one part of the entry
    fn put_terminal(
        &mut self,
        id: &AgentId,
        agent: Agent,
        t: TerminalHandle,
        extras: Extras,
        choice: LaunchChoice,
        worktree: PathBuf,
        branch: String,
        now: Instant,
    ) {
        let terminal = self.listed(id, t);
        self.agents.insert(
            id.clone(),
            Entry {
                unspoken: agent.session.clone().map(|sid| (sid, now)),
                agent,
                state_reported: false,
                run_id: process_run_id(terminal.pid(), terminal.is_held()),
                worktree,
                branch,
                terminal: Some(terminal),
                pacer: Pacer::default(),
                gate: agora_adapters::Gate::default(),
                inputs_seen: 0,
                report_run: ReportRun::default(),
                calls: Default::default(),
                next_check: now,
                inside: None,
                front: FrontLook::default(),
                blank_since: None,
                blank: false,
                nudge: None,
                restarts: 0,
                restart_at: None,
                scope_doubt: None,
                gave_up: false,
                extras,
                private_config: None,
                carry_on: false,
                carried_on: false,
                startup: Some(now),
                refused: None,
                startup_prompt: false,
                entered: false,
                notice_typing: false,
                wake_turn: Default::default(),
                prompts_typing: 0,
                left: None,
                native_since: None,
                fresh_next: false,
                fork_wait: None,
                picked: false,
                fork: None,
                moved: None,
                launch_fork: None,
                launch: choice,
                folder: None,
            },
        );
    }

    /// Explicit directory/worktree launch. Only a worktree created here is rolled back after a failed start.
    pub fn start_selected(
        &mut self,
        req: &StartRequest,
        project: agora_core::ProjectId,
        git_root: &Path,
        separate: bool,
        now: Instant,
    ) -> Result<AgentId, SupervisorError> {
        self.start_selected_with_options(
            req,
            project,
            git_root,
            separate,
            &Requested::default(),
            now,
            None,
        )
    }

    /// [`Self::start_selected`] with the launch options a person chose (ADR-0059); see [`Self::start_with_options`]. `checked` is
    /// the folder `req.checkout` names, held by the caller from before it checked that folder until after (F1012); it is held here
    /// when not given. The agent starts in that folder, never in whatever the path names by then.
    #[allow(clippy::too_many_arguments)] // each is one part of the launch the caller checked
    pub fn start_selected_with_options(
        &mut self,
        req: &StartRequest,
        project: agora_core::ProjectId,
        git_root: &Path,
        separate: bool,
        options: &Requested,
        now: Instant,
        checked: Option<agora_platform::HeldFolder>,
    ) -> Result<AgentId, SupervisorError> {
        let step =
            self.prepare_selected(req, project, git_root, separate, options, now, checked)?;
        self.finish_selected(step, now)
    }

    /// t-6088 B1b: [`Self::start_selected_with_options`] up to an adapter agent's launch, which the caller starts without the lock
    /// ([`DirectoryStep::Launch`], then [`Self::put_back`]); a terminal agent is started here whole ([`DirectoryStep::Started`]). In a
    /// separate worktree, up to that worktree, which the caller makes without the lock (t-10623, [`DirectoryStep::Worktree`], then
    /// [`Self::continue_selected`]).
    #[allow(clippy::too_many_arguments)] // each is one part of the launch the caller checked
    pub(crate) fn prepare_selected(
        &mut self,
        req: &StartRequest,
        project: agora_core::ProjectId,
        git_root: &Path,
        separate: bool,
        options: &Requested,
        now: Instant,
        checked: Option<agora_platform::HeldFolder>,
    ) -> Result<DirectoryStep, SupervisorError> {
        // Refused before anything is created.
        let pid = project.to_string();
        self.launch_choice(&pid, &req.kind, options)?;
        // ADR-0154: an earlier conversation continues in the folder it was held in, which a separate worktree is not.
        if separate && self.next_session.is_some() {
            return Err(SupervisorError::SessionNotFound(req.kind.clone()));
        }
        if !separate {
            self.refuse_protected(&pid, &req.kind, &req.checkout, &req.worktree_root)?;
            let folder = held(checked, &req.checkout)?;
            return self.prepare_directory(req, project, now, true, options, Some(folder), None);
        }
        self.check_room(&pid)?;
        self.refuse_unconfinable(&pid, &req.kind)?;
        let target = req.worktree_root.join(&req.name);
        let relative = req
            .checkout
            .strip_prefix(git_root)
            .map_err(|e| SupervisorError::Spawn(e.to_string()))?;
        let branch = format!("agent/{}", req.name);
        let folder = held(checked, &req.checkout)?;
        if !folder.in_place() {
            return Err(SupervisorError::FolderMoved);
        }
        // t-3447: a terminal agent's refusals before its worktree is made (an adapter's are checked before it is launched).
        if let Some(k) = self.kinds.get(&req.kind) {
            if driver_of(&k.manifest, &self.sandbox.node_paths()).is_none() {
                let argv = k.manifest.process.launch.clone();
                self.refuse_reachable_before_writing(
                    &pid,
                    &req.kind,
                    &target.join(relative),
                    &argv,
                )?;
            }
        }
        // t-10623: its worktree (`git worktree add`, about 25 ms) is made without the lock, as a start's is (t-5903): the caller makes
        // it ([`SelectedWorktree::make_worktree`]) and goes on under the lock again ([`Self::continue_selected`]). What the start took
        // for itself under this lock (its prompt, its account, a reused id) goes with it, and it keeps its place among the limits.
        Ok(DirectoryStep::Worktree(Box::new(SelectedWorktree {
            req: req.clone(),
            project,
            git_root: git_root.to_path_buf(),
            target,
            branch,
            relative: relative.to_path_buf(),
            folder,
            options: options.clone(),
            prompt: self.next_prompt.take(),
            account: self.next_account.take(),
            reuse_id: self.reuse_id.take(),
            workspaces: self.workspaces.clone(),
            hook: self.worktree_hook.clone(),
            _slot: StartSlot::take(&self.pending_starts),
        })))
    }

    /// t-10623, a separate worktree's AgentLaunch after its worktree was made without the lock ([`DirectoryStep::Worktree`]), under
    /// the lock again: what may have changed meanwhile is judged again (the node is not stopping, the checkout is not being removed,
    /// the kind is still known, the selected folder is where it was held), then the start goes on as in the folder, with what it took
    /// for itself at its first step. A refusal gives the worktree back.
    pub(crate) fn continue_selected(
        &mut self,
        step: Box<SelectedWorktree>,
        made: Result<git::StartWorktree, SupervisorError>,
        now: Instant,
    ) -> Result<DirectoryStep, SupervisorError> {
        let SelectedWorktree {
            req,
            project,
            target,
            relative,
            folder,
            options,
            prompt,
            account,
            reuse_id,
            workspaces,
            _slot,
            ..
        } = *step;
        let created = made?;
        let refusal = if self.shut_down {
            Some(SupervisorError::ShuttingDown(
                self.cfg.node.as_str().to_string(),
            ))
        } else if let Err(e) = self.refuse_removing(&req.checkout) {
            Some(e)
        } else if !self.kinds.contains_key(&req.kind) {
            Some(SupervisorError::UnknownKind(req.kind.clone()))
        } else {
            None
        };
        // F1012: the new worktree is made from the checkout by its path; one that moved meanwhile may have been another project's.
        let cwd = match refusal {
            Some(e) => Err(e),
            None if folder.in_place() => selected_worktree_directory(&target, &relative)
                .map_err(|e| SupervisorError::Spawn(e.to_string())),
            None => Err(SupervisorError::FolderMoved),
        };
        let cwd = match cwd {
            Ok(cwd) => cwd,
            Err(e) => {
                give_back_worktree(workspaces.as_deref(), created);
                return Err(e);
            }
        };
        let mut direct = req;
        direct.checkout = cwd;
        // Under this lock from here on: the start counts itself among the limits again (no other start comes in between).
        drop(_slot);
        self.next_prompt = prompt;
        self.next_account = account;
        self.reuse_id = reuse_id;
        // The worktree goes with a start refused or failed, now or at its put-back.
        let made = Box::new((workspaces, created));
        let step = self.prepare_directory(&direct, project, now, false, &options, None, Some(made));
        // Taken by that step, or left by a refusal: none of them reaches another start.
        self.next_prompt = None;
        self.next_account = None;
        self.reuse_id = None;
        step
    }

    /// [`DirectoryStep`] run to its end under the caller's lock: a separate worktree made and an adapter's launch started with the
    /// lock held, as before t-6088 B1b and t-10623 (tests and the callers that do not let it go).
    fn finish_selected(
        &mut self,
        step: DirectoryStep,
        now: Instant,
    ) -> Result<AgentId, SupervisorError> {
        let step = match step {
            DirectoryStep::Worktree(w) => {
                let made = w.make_worktree();
                self.continue_selected(w, made, now)?
            }
            other => other,
        };
        match step {
            DirectoryStep::Started(id) => Ok(id),
            DirectoryStep::Launch(mut launch) => {
                let spawned = launch.spawn();
                self.put_back(launch, spawned, now)
                    .map_err(FailedStart::undo)
            }
            // `continue_selected` goes on in the worktree's folder, never to another worktree.
            DirectoryStep::Worktree(_) => Err(SupervisorError::Spawn("worktree twice".into())),
        }
    }

    /// Start in a user-owned directory, without creating, resetting or removing Git state.
    pub fn start_in_directory(
        &mut self,
        req: &StartRequest,
        project: agora_core::ProjectId,
        now: Instant,
    ) -> Result<AgentId, SupervisorError> {
        self.start_directory_impl(req, project, now, true, &Requested::default(), None)
    }

    /// `folder`: the selected folder, held since it was checked (F1012); the agent is started in it.
    pub(super) fn start_directory_impl(
        &mut self,
        req: &StartRequest,
        project: agora_core::ProjectId,
        now: Instant,
        private: bool,
        options: &Requested,
        folder: Option<agora_platform::HeldFolder>,
    ) -> Result<AgentId, SupervisorError> {
        let step = self.prepare_directory(req, project, now, private, options, folder, None)?;
        self.finish_selected(step, now)
    }

    /// t-6088 B1b: [`Self::start_directory_impl`] up to an adapter agent's launch: a terminal agent is started here whole, as before
    /// ([`DirectoryStep::Started`]); an adapter agent's launch is judged and prepared ([`DirectoryStep::Launch`]: its adapter and its
    /// handshake, seconds for a real agent, to start without the lock, then [`Self::put_back`]). `made`: the separate worktree the
    /// caller made for it, given back with a launch that fails or is refused.
    #[allow(clippy::too_many_arguments)] // each is one part of the launch the caller checked
    pub(super) fn prepare_directory(
        &mut self,
        req: &StartRequest,
        project: agora_core::ProjectId,
        now: Instant,
        private: bool,
        options: &Requested,
        folder: Option<agora_platform::HeldFolder>,
        made: Option<WorktreeUndo>,
    ) -> Result<DirectoryStep, SupervisorError> {
        match self.prepare_directory_once(req, project, now, private, options, folder) {
            Ok(DirectoryStep::Launch(mut launch)) => {
                launch.undo = made;
                Ok(DirectoryStep::Launch(launch))
            }
            // Started: the worktree is the agent's now.
            Ok(started) => Ok(started),
            Err(e) => {
                if let Some(made) = made {
                    let (workspaces, created) = *made;
                    give_back_worktree(workspaces.as_deref(), created);
                }
                Err(e)
            }
        }
    }

    fn prepare_directory_once(
        &mut self,
        req: &StartRequest,
        project: agora_core::ProjectId,
        now: Instant,
        private: bool,
        options: &Requested,
        folder: Option<agora_platform::HeldFolder>,
    ) -> Result<DirectoryStep, SupervisorError> {
        self.check_room(&project.to_string())?;
        self.refuse_removing(&req.checkout)?;
        let choice = self.launch_choice(&project.to_string(), &req.kind, options)?;
        let prompt = self.next_prompt.take();
        self.refuse_unconfinable(&project.to_string(), &req.kind)?;
        let kind = self
            .kinds
            .get(&req.kind)
            .ok_or_else(|| SupervisorError::UnknownKind(req.kind.clone()))?;
        let driver = driver_of(&kind.manifest, &self.sandbox.node_paths()).map(|mut spec| {
            spec.command.extend(choice.args.iter().cloned());
            spec
        });
        let argv = kind.manifest.process.launch.clone();
        // ADR-0154: an earlier conversation the start picked, continued with the kind's `[resume] argv` (checked before anything is
        // made). Amendment A: a chat kind whose sessions are JSON documents run by the node's own bridge (`keeps_sessions`) loads it
        // (`resumeSessionId`, the bridge started `--strict-resume`); any other structured kind never takes one.
        let mut adapter_pick = None;
        let picked = match self.next_session.clone() {
            Some(session) if driver.is_none() => Some((
                self.picked_session_argv(&req.kind, &session)
                    .ok_or_else(|| SupervisorError::SessionNotFound(req.kind.clone()))?,
                session,
            )),
            Some(session) if self.keeps_sessions(&req.kind) => {
                adapter_pick = Some(session);
                None
            }
            Some(_) => return Err(SupervisorError::SessionNotFound(req.kind.clone())),
            None => None,
        };
        let id = self.new_agent_id();
        // ADR-0154 Amendment A: reserved here, under the lock, before anything is made; the load runs without it.
        let picked_mark = match &adapter_pick {
            Some(session) => Some(PickMark::take(&self.picks, session, &id)?),
            None => None,
        };
        let worktree = req.checkout.clone();
        if let Some(spec) = driver {
            if spec.command.is_empty() {
                return Err(SupervisorError::UnknownKind(req.kind.clone()));
            }
            if let Some(p) = agora_adapters::package::revoked_publisher_of(
                &agora_adapters::package::agora_home(),
                &spec.command[0],
            ) {
                return Err(SupervisorError::PublisherRevoked(req.kind.clone(), p));
            }
            let root = adapter_root(&worktree);
            let mesh = self.adapter_mesh(&id, &req.kind, &project.to_string(), &worktree);
            let enforceable = self
                .sandbox
                .for_agent(&project.to_string(), &req.kind)
                .enforceable();
            // A start that fails takes back the agent's private temp folder its profile made (agora-ac F1): the folder stays.
            let temp = crate::sandbox::TempBefore::of(&worktree);
            let folder_path = folder.as_ref().map(|f| f.path().to_path_buf());
            // F1012: an adapter is started, and given its folder, by path; the folder must be where it was held before and after
            // (checked in `launch_adapter`, which the plan runs without the lock).
            let planned = self
                .launch_account(&id, &project.to_string(), &req.kind)
                .and_then(|account| {
                    // M8.4: given here, so a start that fails below drops them with the rest (the abort hook).
                    let skills = self.adapter_skills(
                        &id,
                        &project.to_string(),
                        &req.kind,
                        config::SharedLaunch::Fresh,
                    );
                    let (sandbox, git_config) = self.adapter_sandbox_with(
                        Some(&id),
                        &project.to_string(),
                        &req.kind,
                        &worktree,
                        &spec.command[0],
                        account.as_ref(),
                        skills.as_ref(),
                    )?;
                    let runner = self.runner_folder(&req.kind, &id)?;
                    Ok(AdapterPlanned {
                        id: id.clone(),
                        kind: req.kind.clone(),
                        holder: self.holder.clone(),
                        spec: spec.clone(),
                        checkout_root: Some(root.clone()),
                        worktree: worktree.clone(),
                        resume: adapter_pick.clone(),
                        folder,
                        sandbox,
                        mesh: mesh.clone(),
                        credentials: config::AdapterSkills::add_to(
                            skills.as_ref(),
                            self.credential_vars(&req.kind, account.as_ref()),
                        ),
                        git_config,
                        runner,
                        enforceable,
                        hold: self.sandbox.hold(),
                        program: self.program_of(&req.kind),
                    })
                })
                .map_err(|e| self.program_missing(&req.kind, e));
            let plan = match planned {
                Ok(planned) => self.adapter_plan(planned, temp),
                Err(e) => {
                    temp.take_back();
                    if let Some(hook) = &self.abort_hook {
                        hook(&id);
                    }
                    return Err(e);
                }
            };
            let agent = Agent::new(
                id.clone(),
                project,
                self.cfg.node.clone(),
                None,
                req.kind.clone(),
                IntegrationLevel::L3Adapter,
            );
            return Ok(DirectoryStep::Launch(Box::new(LaunchStep {
                // Marked before the lock is let go: its mesh connections and reports wait for the put-back (`still_starting`).
                _starting: StartingMark::take(&self.starting_agents, &id),
                _picked: picked_mark,
                id,
                agent,
                kind: req.kind.clone(),
                what: LaunchWhat::Adapter {
                    plan: Some(plan),
                    spec,
                    mesh,
                    picked: adapter_pick.is_some(),
                },
                choice,
                worktree,
                branch: String::new(),
                checkout_root: root,
                folder: folder_path,
                undo: None,
                spawning: Arc::clone(&self.spawning),
                hook: self.spawn_hook.clone(),
                _slot: StartSlot::take(&self.pending_starts),
            })));
        } else {
            if argv.is_empty() {
                return Err(SupervisorError::UnknownKind(req.kind.clone()));
            }
            let planned = picked.as_ref().map_or(&argv, |((resume, _), _)| resume);
            self.refuse_reachable_before_writing(
                &project.to_string(),
                &req.kind,
                &worktree,
                planned,
            )?;
            // Named with the agent too, so the node knows whose it is once the agent is forgotten (`daemon::sweep_session_folders`).
            let private_config = private.then(|| {
                let own = format!("{}.{}", req.name, id.as_str());
                req.worktree_root.join(".sessions").join(own)
            });
            // ADR-0154 (`[sessions] launch_args`): a continued conversation keeps the chosen options and settings only where its kind
            // takes them with its resume.
            let keeps_options = picked.is_none() || self.picked_session_keeps_options(&req.kind);
            let extras = match self.inject(
                &id,
                &req.kind,
                &project.to_string(),
                &worktree,
                private_config.as_deref(),
            ) {
                Ok(e) => Extras {
                    prompt,
                    options: if keeps_options {
                        choice.args.clone()
                    } else {
                        Vec::new()
                    },
                    ..e
                },
                Err(e) => {
                    if let Some(hook) = &self.abort_hook {
                        hook(&id);
                    }
                    return Err(e);
                }
            };
            // ADR-0154: a picked conversation runs its resume command (never `[session] id_args`, which a resume refuses) and is the
            // agent's session from the start, so the node's own Resume continues it later.
            let launched = match &picked {
                Some(((resume, _), session)) => self
                    .launch_in(
                        &id,
                        &project.to_string(),
                        &req.kind,
                        resume,
                        &worktree,
                        &extras,
                        folder.as_ref(),
                    )
                    .map(|t| (t, Some(session.clone()))),
                None => self.first_launch(
                    &id,
                    &project.to_string(),
                    &req.kind,
                    &argv,
                    &worktree,
                    &extras,
                    folder.as_ref(),
                ),
            };
            let (terminal, session) = match launched {
                Ok(t) => t,
                Err(e) => {
                    if let Some(hook) = &self.abort_hook {
                        hook(&id);
                    }
                    return Err(e);
                }
            };
            let terminal = self.listed(&id, terminal);
            let mut agent = Agent::new(
                id.clone(),
                project,
                self.cfg.node.clone(),
                None,
                req.kind.clone(),
                IntegrationLevel::L1Manifest,
            );
            agent.session = session;
            // ADR-0118 Amendment D: a picked conversation the node forked runs under the id it chose.
            let fork = match picked.as_ref().map(|((_, next), _)| next.clone()) {
                Some(NextSession::Forked { session, from }) => {
                    agent.session = Some(session.clone());
                    Some((session, from))
                }
                _ => None,
            };
            self.agents.insert(
                id.clone(),
                Entry {
                    unspoken: agent
                        .session
                        .as_ref()
                        .filter(|_| picked.is_none())
                        .map(|sid| (sid.clone(), now)),
                    agent,
                    state_reported: false,
                    run_id: process_run_id(terminal.pid(), terminal.is_held()),
                    worktree,
                    branch: String::new(),
                    terminal: Some(terminal),
                    pacer: Pacer::default(),
                    gate: agora_adapters::Gate::default(),
                    inputs_seen: 0,
                    report_run: ReportRun::default(),
                    calls: Default::default(),
                    next_check: now,
                    inside: None,
                    front: FrontLook::default(),
                    blank_since: None,
                    blank: false,
                    nudge: None,
                    restarts: 0,
                    restart_at: None,
                    scope_doubt: None,
                    gave_up: false,
                    extras,
                    private_config,
                    carry_on: false,
                    carried_on: false,
                    startup: Some(now),
                    refused: None,
                    startup_prompt: false,
                    entered: false,
                    notice_typing: false,
                    wake_turn: Default::default(),
                    prompts_typing: 0,
                    left: None,
                    native_since: None,
                    fresh_next: false,
                    fork_wait: None,
                    picked: picked.is_some(),
                    fork,
                    moved: None,
                    launch_fork: None,
                    launch: choice,
                    folder: folder.map(|f| f.path().to_path_buf()),
                },
            );
        }
        self.publish_run(&id);
        Ok(DirectoryStep::Started(id))
    }

    /// Registers the agent with the mesh through the launch hook and returns the endpoint it is to be given; `None` without a hook or
    /// when the mesh could not serve it (the mesh is an addition: an agent never fails to start because of it).
    pub(super) fn join_mesh(
        &self,
        id: &AgentId,
        kind: &str,
        project: &str,
        worktree: &Path,
        identity: Option<String>,
        taken_up: bool,
    ) -> Option<agora_adapters::inject::Endpoint> {
        let hook = self.hook.as_ref()?;
        hook(&Launching {
            id: id.clone(),
            kind: kind.to_string(),
            project: project.to_string(),
            node: self.cfg.node.as_str().to_string(),
            worktree: worktree.to_path_buf(),
            identity,
            starts_confined: (!taken_up)
                .then(|| self.sandbox.level_for(project, kind) != crate::sandbox::Level::Off),
        })
    }

    /// The mesh endpoint of an adapter agent, passed to it in `session/start`. No confined identity: the adapter process is not
    /// started with one (on Windows, the only system that has them, a confined adapter cannot be started at all yet).
    pub(super) fn adapter_mesh(
        &self,
        id: &AgentId,
        kind: &str,
        project: &str,
        worktree: &Path,
    ) -> Option<agora_adapters::inject::Endpoint> {
        self.join_mesh(id, kind, project, worktree, None, false)
    }

    /// Gives the agent its mesh MCP server as its manifest says (`[mcp]`): asks the hook for an endpoint, writes
    /// the config file inside the worktree, and returns the arguments and variables to add at every launch.
    pub(super) fn inject(
        &self,
        id: &AgentId,
        kind: &str,
        project: &str,
        worktree: &std::path::Path,
        private_config: Option<&Path>,
    ) -> Result<Extras, SupervisorError> {
        // Made before the endpoint, so the endpoint can admit exactly the process that will hold it.
        let identity = if self.sandbox.level_for(project, kind) == crate::sandbox::Level::Off {
            None
        } else {
            agora_platform::new_agent_identity()
        };
        if self.hook.is_none() {
            return Ok(Extras {
                identity,
                ..Extras::default()
            });
        }
        // The hook registers the agent with the mesh even when its manifest has no `[mcp]` (it may reach the mesh
        // some other way); only a manifest with `[mcp]` gets anything injected.
        let endpoint = self.join_mesh(id, kind, project, worktree, identity.clone(), false);
        self.extras_for(
            id,
            kind,
            project,
            worktree,
            private_config,
            endpoint,
            identity,
            true,
        )
    }

    /// What [`Self::inject`] gives a launch for an `endpoint` the mesh already serves for the agent: the `[mcp]` configuration (its
    /// files written), the hooks file, and the owner's shared servers and skills. An agent taken up from the holder gets these for
    /// the endpoint made again for it, so a restart of its process launches with them as its first launch did. `fresh_shared`: the
    /// owner's shared servers and skills are given anew (new launch ids); never for a take-up, whose kept ones come back instead
    /// (`kept_shared_extras`).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn extras_for(
        &self,
        id: &AgentId,
        kind: &str,
        project: &str,
        worktree: &std::path::Path,
        private_config: Option<&Path>,
        endpoint: Option<agora_adapters::inject::Endpoint>,
        identity: Option<String>,
        fresh_shared: bool,
    ) -> Result<Extras, SupervisorError> {
        let none = || Extras {
            identity: identity.clone(),
            ..Extras::default()
        };
        let socket = endpoint.as_ref().map(|e| e.socket.clone());
        // t-12359: a take-up rewrites the hooks file for the process the holder kept, which read its launch's ask binding; keep that
        // binding so its first permission question still reaches the window. A launch mints a new one; a restart of its process has the
        // file and the binding of the run it follows, as before.
        let existing_binding = (!fresh_shared)
            .then_some(self.hooks_root.as_deref())
            .flatten()
            .and_then(|root| super::config::saved_ask_binding(root, id.as_str()));
        // ADR-0118 step 4: the hooks that report the agent's state, for a kind with `[hooks]`, with or without `[mcp]`.
        let hooks = self.hooks_for(
            id,
            project,
            kind,
            endpoint.as_ref(),
            existing_binding.as_deref(),
        )?;
        let hook_args = if hooks.hook_settings.is_some() {
            hooks.args.clone()
        } else {
            Vec::new()
        };
        let (Some(endpoint), Some(spec)) = (
            endpoint,
            self.kinds.get(kind).and_then(|k| k.manifest.mcp.clone()),
        ) else {
            // ADR-0122 step 5: skills need no mesh, so a kind with `[skills]` and no `[mcp]` (or no endpoint) gets them too.
            let (mut argv, mut read) = (Vec::new(), Vec::new());
            if fresh_shared {
                let skills_spec = self.kinds.get(kind).and_then(|k| k.manifest.skills.clone());
                if let Some(sk) = skills_spec {
                    if let Some(given) = self
                        .shared_hook
                        .as_ref()
                        .and_then(|h| h(id, project, kind, false, self.skills_ask(id, kind)))
                    {
                        if !given.skills.is_empty() {
                            argv.extend(
                                crate::shared_items::skills_flag(
                                    &sk,
                                    &given.skills_dir,
                                    id.as_str(),
                                )
                                .map_err(|e| SupervisorError::Spawn(format!("skills: {e}")))?,
                            );
                            read.push(given.skills_dir);
                        }
                    }
                }
            }
            argv.extend(hooks.args);
            read.extend(hooks.read);
            return Ok(Extras {
                socket,
                argv,
                read,
                session_hook_commands: hooks.session_commands,
                native_claude_hooks: hooks.native_claude_hooks,
                hook_settings: hooks.hook_settings,
                hook_args,
                ask_binding: hooks.ask_binding,
                ..none()
            });
        };
        let mut owed = None;
        let mut plan = agora_adapters::inject::plan(&spec, worktree, &endpoint)
            .map_err(|e| SupervisorError::Spawn(format!("mcp injection: {e}")))?;
        if let Some(config_root) = private_config {
            if !plan.files.is_empty()
                && spec.method == agora_adapters::manifest::McpMethod::ConfigFile
            {
                return Err(SupervisorError::DirectoryUnsupported(kind.to_string()));
            }
            std::fs::create_dir_all(config_root)
                .map_err(|e| SupervisorError::Spawn(e.to_string()))?;
            for (path, contents) in &plan.files {
                let relative = path
                    .strip_prefix(worktree)
                    .map_err(|e| SupervisorError::Spawn(e.to_string()))?;
                let target = config_root.join(relative);
                write_in_worktree(config_root, &target, contents)
                    .map_err(|e| SupervisorError::Spawn(e.to_string()))?;
                let (old, new) = (path.to_string_lossy(), target.to_string_lossy());
                for arg in &mut plan.argv_extra {
                    *arg = arg.replace(old.as_ref(), new.as_ref());
                }
                for (_, value) in &mut plan.env {
                    *value = value.replace(old.as_ref(), new.as_ref());
                }
            }
        } else if fresh_shared {
            for (path, contents) in &plan.files {
                write_in_worktree(worktree, path, contents)
                    .map_err(|e| SupervisorError::Spawn(e.to_string()))?;
            }
        } else if !plan.files.is_empty() {
            // t-13884: a take-up is on the path of the node's start, and a folder on a drive that does not answer would hold up every
            // agent. The process that runs has read its files; they are written again beside the start, for its next one.
            owed = Some(OwedFiles::beside(
                id,
                worktree,
                (self.places.clone(), project.to_string()),
                std::mem::take(&mut plan.files),
            ));
        }
        // #896: the mesh bridge the agent is told to run is the node's own executable, which may sit in a folder only the user may
        // open (on Windows `%LOCALAPPDATA%\Programs\Agora`). A confined agent may read and run that one file, nothing beside it.
        let mut read: Vec<PathBuf> = private_config
            .map(Path::to_path_buf)
            .into_iter()
            .chain(std::iter::once(endpoint.command.clone()))
            .collect();
        // ADR-0122 Amendment C: a kind that takes one MCP file keeps the flag naming the worktree file, so a relaunch can go back to
        // it when the one file outside the worktree is gone.
        let mut one_file = spec.shared_in_config.then(|| OneFile {
            endpoint: endpoint.clone(),
            worktree_args: plan.argv_extra.clone(),
            file: None,
        });
        let mut argv = plan.argv_extra;
        // ADR-0122 step 3b: the owner's shared MCP servers, in a file of the node's own outside the worktree (they may hold secrets),
        // only for a kind that says how it takes a second file. Step 5: the shared skills, in a folder of the node's own laid out as
        // the kind's `[skills]` says, only for a kind that says how it loads one.
        let skills_spec = self.kinds.get(kind).and_then(|k| k.manifest.skills.clone());
        // ADR-0122 decision 5: or, for a kind that takes them as flags, its `server_flag` (the file is then the node's record only).
        // Amendment C: or, for a kind that takes one file, that file holding the mesh server too.
        let takes_servers =
            !spec.shared_flag.is_empty() || !spec.server_flag.is_empty() || spec.shared_in_config;
        let mut servers = Vec::new();
        // ADR-0155 point 11 (t-2983): asked for every kind in the mesh, so one that takes no skills (`None`) says which skills in its
        // scope it was not given; with neither servers nor skills the hook gives nothing.
        if fresh_shared {
            if let Some(given) = self
                .shared_hook
                .as_ref()
                .and_then(|h| h(id, project, kind, takes_servers, self.skills_ask(id, kind)))
            {
                if !given.servers.is_empty() {
                    let file = given.servers_file;
                    if let Some(dir) = file.parent() {
                        std::fs::create_dir_all(dir)
                            .map_err(|e| SupervisorError::Spawn(e.to_string()))?;
                    }
                    let text = if spec.shared_in_config {
                        agora_adapters::inject::config_json(&endpoint, &given.servers)
                    } else {
                        agora_adapters::inject::shared_json(&given.servers)
                    };
                    agora_platform::write_private(&file, text.as_bytes())
                        .map_err(|e| SupervisorError::Spawn(e.to_string()))?;
                    if let Some(one) = one_file.as_mut() {
                        // The one file in place of the worktree file: the flag is given once (a second would replace the first).
                        let args = agora_adapters::inject::config_file_args(
                            &spec, worktree, &endpoint, &file,
                        )
                        .map_err(|e| SupervisorError::Spawn(format!("mcp injection: {e}")))?;
                        // Both forms expand the same `flag`, so they are as long; a form that is not keeps the worktree file
                        // rather than eat or leave a word of the arguments after it.
                        if args.len() == one.worktree_args.len() && argv.len() >= args.len() {
                            argv.splice(..args.len(), args.iter().cloned());
                            one.file = Some((file.clone(), args));
                            read.push(file);
                        } else {
                            // Operational log, not UI text.
                            crate::log_line!(
                                "shared items: {} starts without its shared servers: its MCP flag did not fit",
                                id.as_str()
                            );
                        }
                    } else if spec.shared_flag.is_empty() {
                        servers = agora_adapters::inject::server_args(&spec, &given.servers)
                            .map_err(|e| SupervisorError::Spawn(format!("mcp injection: {e}")))?;
                    } else {
                        argv.extend(
                            agora_adapters::inject::shared_args(&spec, &file).map_err(|e| {
                                SupervisorError::Spawn(format!("mcp injection: {e}"))
                            })?,
                        );
                        read.push(file);
                    }
                }
                // Written by the hook already; one it could not write gives no skill, and the agent starts without them.
                if let (Some(sk), false) = (&skills_spec, given.skills.is_empty()) {
                    argv.extend(
                        crate::shared_items::skills_flag(sk, &given.skills_dir, id.as_str())
                            .map_err(|e| SupervisorError::Spawn(format!("skills: {e}")))?,
                    );
                    read.push(given.skills_dir);
                }
            }
        }
        argv.extend(hooks.args);
        read.extend(hooks.read);
        Ok(Extras {
            prompt: None,
            read,
            argv,
            env: plan.env,
            identity,
            socket,
            options: Vec::new(),
            servers,
            not_held: false,
            one_file,
            session_hook_commands: hooks.session_commands,
            native_claude_hooks: hooks.native_claude_hooks,
            hook_settings: hooks.hook_settings,
            hook_args,
            ask_binding: hooks.ask_binding,
            owed,
        })
    }
}

/// t-5903: the checkout a start is made from ([`Supervisor::prepare_start`]), found before the supervisor's lock is taken (it runs
/// git). ADR-0052 Amendment A (option A): its project is its `.agent-project.json` id when it has one (`directory::checkout_project`),
/// as the node's own project and the window's folder say.
pub(crate) fn start_checkout(dir: &Path) -> Result<git::CheckoutInfo, GitError> {
    let mut c = git::discover_checkout(dir)?;
    match crate::directory::read_portable(&c.root) {
        Ok(Some(id)) => c.project = id,
        // The file is there but could not be opened for want of room: its id is not known, and the checkout's own is another project.
        Err(e) if e.code == agora_protocol::ErrorCode::NodeResourceLimit => {
            return Err(GitError::NoRoom { files: true })
        }
        Ok(None) | Err(_) => {}
    }
    Ok(c)
}

/// t-5903: a start judged and given its place among the node's limits, whose worktree is made next without the supervisor's lock.
pub(crate) struct PreparedStart {
    kind: String,
    pid: String,
    choice: LaunchChoice,
    /// t-6088 B2: an adapter agent's adapter (its command with the launch's options), launched in the start's last step.
    adapter: Option<agora_adapters::manifest::AdapterSpec>,
    argv: Vec<String>,
    checkout: git::CheckoutInfo,
    worktree: PathBuf,
    branch: String,
    base: Option<String>,
    workspaces: Option<Arc<crate::workspaces::Workspaces>>,
    hook: Option<Arc<dyn Fn() + Send + Sync>>,
    _slot: StartSlot,
}

impl PreparedStart {
    /// The start's worktree, made without the supervisor's lock.
    pub(crate) fn make_worktree(&self) -> Result<git::StartWorktree, SupervisorError> {
        if let Some(hook) = &self.hook {
            hook();
        }
        make_start_worktree(
            self.workspaces.as_deref(),
            &self.checkout.root,
            &self.worktree,
            &self.branch,
            self.base.as_deref(),
            START_CLEAN_WAIT,
        )
    }
}

/// ADR-0064 decision 6 (t-6763): the longest a start over the workspaces' cap waits for the node's clean-up pass before it is refused.
/// Only a start that holds no supervisor lock waits ([`PreparedStart::make_worktree`]); the pass asks the supervisor who is in a workspace.
const START_CLEAN_WAIT: Duration = Duration::from_secs(20);

/// t-5903: a start between its first and its last step, counted by [`Supervisor::check_limits`] until it is dropped, so two starts at
/// once cannot both take the last place. Let go by an atomic, never by a lock: dropped anywhere (an unwinding panic while the worktree is
/// made, the error of a refused start, under the lock or not), it neither waits nor leaks its place.
pub(crate) struct StartSlot(Arc<std::sync::atomic::AtomicUsize>);

impl StartSlot {
    pub(super) fn take(pending: &Arc<std::sync::atomic::AtomicUsize>) -> Self {
        pending.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Self(Arc::clone(pending))
    }
}

impl Drop for StartSlot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

/// t-5903: a start refused or failed in its last step, with the worktree it made, to give back once the supervisor's lock is let go
/// ([`Self::undo`]; `git worktree remove` takes as long as making it).
pub(crate) struct FailedStart {
    pub(crate) error: SupervisorError,
    undo: Option<WorktreeUndo>,
    /// t-6088 B: the process of a start refused at its put-back, ended with the worktree ([`Spawned::end`]).
    process: Option<Box<Spawned>>,
}

/// A start's worktree, with where to give it back.
type WorktreeUndo = Box<(
    Option<Arc<crate::workspaces::Workspaces>>,
    git::StartWorktree,
)>;

impl std::fmt::Debug for FailedStart {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FailedStart")
            .field("error", &self.error)
            .field("worktree", &self.undo.is_some())
            .field("process", &self.process.is_some())
            .finish()
    }
}

impl FailedStart {
    /// t-6088 B3: a resume refused or failed at its put-back, with the process to end once the lock is let go (no worktree of its own).
    pub(super) fn ended(error: SupervisorError, process: Option<Spawned>) -> Self {
        Self {
            error,
            undo: None,
            process: process.map(Box::new),
        }
    }

    /// Gives the worktree back and returns the error.
    pub(crate) fn undo(self) -> SupervisorError {
        // The process first: it may still be writing in the worktree.
        if let Some(p) = self.process {
            p.end();
        }
        if let Some(undo) = self.undo {
            let (workspaces, created) = *undo;
            give_back_worktree(workspaces.as_deref(), created);
        }
        self.error
    }
}

/// t-6088 B: a start whose launch is judged and prepared ([`Supervisor::prepare_launch`]), its process to start without the
/// supervisor's lock ([`Self::spawn`]) and then to put in its place ([`Supervisor::put_back`]). It keeps its place among the node's
/// limits and its mark as starting until then; dropped on the way (a panic), it gives back neither its worktree nor its process, which
/// the plan's own drop and the terminal's end.
pub(crate) struct LaunchStep {
    id: AgentId,
    agent: Agent,
    kind: String,
    what: LaunchWhat,
    choice: LaunchChoice,
    worktree: PathBuf,
    branch: String,
    checkout_root: PathBuf,
    /// The selected folder an AgentLaunch started it in (F1012); `None` for an agent in a worktree of its own.
    folder: Option<PathBuf>,
    undo: Option<WorktreeUndo>,
    spawning: Arc<std::sync::atomic::AtomicUsize>,
    hook: Option<Arc<dyn Fn() + Send + Sync>>,
    _starting: StartingMark,
    /// ADR-0154 Amendment A: the conversation this start picked, reserved until the step goes (put back or given up).
    _picked: Option<PickMark>,
    _slot: StartSlot,
}

impl LaunchStep {
    /// The agent's id, given at [`Supervisor::prepare_launch`].
    pub(crate) fn id(&self) -> &AgentId {
        &self.id
    }

    /// Starts the agent's process, without the supervisor's lock. [`Supervisor::shutdown`] waits for it (at most
    /// [`SPAWN_WAIT`](super::report::SPAWN_WAIT)), so no process is started after the node stopped without its put-back refusing it.
    pub(crate) fn spawn(&mut self) -> Result<Spawned, SupervisorError> {
        let _spawning = StartSlot::take(&self.spawning);
        let spawned = match &mut self.what {
            LaunchWhat::Terminal { plan, .. } => plan
                .take()
                .ok_or_else(|| SupervisorError::Spawn("spawned twice".into()))
                .and_then(|p| p.spawn(None))
                .map(|t| Spawned(SpawnedWhat::Terminal(Box::new(t)))),
            // t-6088 B2: the adapter's process, its `initialize` and its session's start.
            LaunchWhat::Adapter { plan, .. } => plan
                .take()
                .ok_or_else(|| SupervisorError::Spawn("spawned twice".into()))
                .and_then(|p| p.start(&self._starting))
                .map(|l| Spawned(SpawnedWhat::Adapter(Box::new(l)))),
        };
        if let Some(hook) = &self.hook {
            hook();
        }
        spawned
    }
}

/// What a start launches in its last step: a terminal agent's process, or an adapter agent's adapter.
enum LaunchWhat {
    Terminal {
        plan: Option<SpawnPlan>,
        extras: Box<Extras>,
    },
    Adapter {
        plan: Option<AdapterPlan>,
        spec: agora_adapters::manifest::AdapterSpec,
        mesh: Option<agora_adapters::inject::Endpoint>,
        /// ADR-0154 Amendment A: it starts on a conversation the person picked (loaded by `session/load`).
        picked: bool,
    },
}

/// t-6088 B: what [`LaunchStep::spawn`] started without the supervisor's lock, for [`Supervisor::put_back`].
pub(crate) struct Spawned(pub(super) SpawnedWhat);

pub(super) enum SpawnedWhat {
    Terminal(Box<TerminalHandle>),
    Adapter(Box<Launched>),
}

impl Spawned {
    /// The process started: a terminal's, or the adapter's.
    #[cfg(test)]
    pub(crate) fn pid(&self) -> u32 {
        match &self.0 {
            SpawnedWhat::Terminal(t) => t.pid(),
            SpawnedWhat::Adapter(l) => l.0.pid(),
        }
    }

    /// Ends what was started, for a start refused at its put-back: a terminal's process is killed with its handle (a held one too);
    /// an adapter is ended with what it started, its launch's Git file after it ([`discard_adapter`]).
    pub(crate) fn end(self) {
        match self.0 {
            SpawnedWhat::Terminal(t) => drop(t),
            SpawnedWhat::Adapter(l) => {
                let (adapter, _, _, git_config, _, _) = *l;
                discard_adapter(adapter, git_config);
            }
        }
    }
}

/// t-6088 B: an agent marked as starting: its process may run before it is put in its place ([`Supervisor::put_back`]), and its mesh
/// connections and reports wait for that ([`Supervisor::still_starting`]). Let go when dropped, under the lock or with none.
pub(crate) struct StartingMark {
    /// t-15569: with each, the adapter this start runs, once it is started ([`Self::adapter_runs`]).
    set: Arc<Mutex<BTreeMap<AgentId, Option<agora_platform::ProcessIdentity>>>>,
    id: AgentId,
}

impl StartingMark {
    pub(super) fn take(
        set: &Arc<Mutex<BTreeMap<AgentId, Option<agora_platform::ProcessIdentity>>>>,
        id: &AgentId,
    ) -> Self {
        set.lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id.clone(), None);
        Self {
            set: Arc::clone(set),
            id: id.clone(),
        }
    }

    /// t-15569: the adapter this start runs (`None`: it runs none any more), so the agent's own processes can shake hands on its mesh
    /// socket while its session opens ([`super::MeshRoot::Starting`]). It is named by its pid and its start, never by the pid alone.
    pub(super) fn adapter_runs(&self, pid: Option<u32>) {
        let process = pid.and_then(|pid| agora_platform::process_identity(pid).ok());
        if let Some(entry) = self
            .set
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_mut(&self.id)
        {
            *entry = process;
        }
    }
}

/// ADR-0154 Amendment A: a picked conversation reserved for the start that loads it without the supervisor's lock: taken under the
/// lock where the pick is made (refused when another start holds it), given back when dropped, whichever way the start ends.
pub(crate) struct PickMark {
    map: Arc<Mutex<BTreeMap<String, AgentId>>>,
    session: String,
}

impl PickMark {
    pub(super) fn take(
        map: &Arc<Mutex<BTreeMap<String, AgentId>>>,
        session: &str,
        id: &AgentId,
    ) -> Result<Self, SupervisorError> {
        let mut m = map.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(other) = m.get(session) {
            return Err(SupervisorError::SessionInUse(other.as_str().to_string()));
        }
        m.insert(session.to_string(), id.clone());
        Ok(Self {
            map: Arc::clone(map),
            session: session.to_string(),
        })
    }
}

impl Drop for PickMark {
    fn drop(&mut self) {
        self.map
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.session);
    }
}

impl Drop for StartingMark {
    fn drop(&mut self) {
        self.set
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.id);
    }
}

/// t-6088 B1b: what [`Supervisor::prepare_selected`] leaves to do.
pub(crate) enum DirectoryStep {
    /// Started already (a terminal agent).
    Started(AgentId),
    /// An adapter agent's launch, to start without the lock and put back ([`LaunchStep::spawn`], [`Supervisor::put_back`]).
    Launch(Box<LaunchStep>),
    /// t-10623: a separate worktree to make without the lock ([`SelectedWorktree::make_worktree`]), then
    /// [`Supervisor::continue_selected`].
    Worktree(Box<SelectedWorktree>),
}

/// t-10623: an AgentLaunch in a separate worktree, judged under the supervisor's lock ([`Supervisor::prepare_selected`]), its worktree
/// to make without it. It keeps its place among the node's limits until it goes on ([`Supervisor::continue_selected`]); dropped on the
/// way, it leaves nothing (the worktree is made only by [`Self::make_worktree`], and given back by whoever holds its result).
pub(crate) struct SelectedWorktree {
    req: StartRequest,
    project: agora_core::ProjectId,
    git_root: PathBuf,
    target: PathBuf,
    branch: String,
    relative: PathBuf,
    folder: agora_platform::HeldFolder,
    options: Requested,
    prompt: Option<String>,
    account: Option<crate::accounts::AccountChoice>,
    reuse_id: Option<AgentId>,
    workspaces: Option<Arc<crate::workspaces::Workspaces>>,
    hook: Option<Arc<dyn Fn() + Send + Sync>>,
    _slot: StartSlot,
}

impl SelectedWorktree {
    /// The launch's worktree, made without the supervisor's lock (as it was made under it before: no wait for a clean checkout).
    pub(crate) fn make_worktree(&self) -> Result<git::StartWorktree, SupervisorError> {
        if let Some(hook) = &self.hook {
            hook();
        }
        make_start_worktree(
            self.workspaces.as_deref(),
            &self.git_root,
            &self.target,
            &self.branch,
            None,
            Duration::ZERO,
        )
    }
    /// Gives back the worktree [`Self::make_worktree`] made, for a launch its caller refuses before it goes on (without the lock).
    pub(crate) fn give_back(self, created: git::StartWorktree) {
        give_back_worktree(self.workspaces.as_deref(), created);
    }
}
