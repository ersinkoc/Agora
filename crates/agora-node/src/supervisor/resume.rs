//! t-6088 B3: a resume in three steps, as a start (B1, B2): [`Supervisor::prepare_resume`] judges it and prepares its launch under the
//! supervisor's lock, [`ResumeStep::spawn`] starts the process (a terminal agent's program, or an adapter with its handshake, seconds
//! for a real agent) without it, and [`Supervisor::put_back_resume`] gives the process to the agent's entry under the lock again.
//!
//! Unlike a start's, a resumed agent's entry is listed all along (`restore` put it back, interrupted). While its process starts:
//! - a second resume of it is refused (`agent.still_running`): no second process on its session;
//! - its mesh connections and hook reports wait for the put-back, as a start's (B1);
//! - a stop of it waits for the put-back (`control::execute`, bounded) and then stops it as any running agent, so the session ledger
//!   records it ended only once its process is collected (t-6088 A). A stop that came past that bound marks the resume cancelled
//!   ([`Supervisor::cancel_starting`]) and answers; the put-back then ends the new process instead of giving it to the entry.
//!
//! If the node dies between the spawn and the put-back, the new process is what a node killed mid-start leaves today: an adapter ends
//! with its input; an agent in the holder is ended through the holder at the next start unless the ledger holds it as interrupted
//! there (ADR-0079 decision 9, `take_up_held`); a terminal agent the node ran itself is recorded by the ledger from the first tick
//! after its put-back (`record_new_processes`), as every start's is.

use super::start::{FailedStart, Spawned, SpawnedWhat, StartSlot, StartingMark};
use super::*;

/// t-6088 B3: a resume judged and prepared ([`Supervisor::prepare_resume`]), its process to start without the lock.
pub(crate) struct ResumeStep {
    id: AgentId,
    what: ResumeWhat,
    spawning: Arc<std::sync::atomic::AtomicUsize>,
    hook: Option<Arc<dyn Fn() + Send + Sync>>,
    _starting: StartingMark,
    /// Its place among the node's limits until the put-back (its entry counts as running only then).
    _slot: StartSlot,
}

enum ResumeWhat {
    Terminal {
        plan: Option<SpawnPlan>,
        /// The selected folder it is held in (F1021), where its process is started.
        folder: Option<agora_platform::HeldFolder>,
        extras: Box<Extras>,
        native: bool,
        next: NextSession,
        carried: bool,
    },
    Adapter {
        plan: Option<AdapterPlan>,
        mesh: Option<agora_adapters::inject::Endpoint>,
        native: bool,
    },
}

impl ResumeStep {
    /// Starts the resumed agent's process, without the supervisor's lock. [`Supervisor::shutdown`] waits for it, as for a start's.
    pub(crate) fn spawn(&mut self) -> Result<Spawned, SupervisorError> {
        let _spawning = StartSlot::take(&self.spawning);
        let twice = || SupervisorError::Spawn("spawned twice".into());
        let spawned = match &mut self.what {
            ResumeWhat::Terminal { plan, folder, .. } => plan
                .take()
                .ok_or_else(twice)
                .and_then(|p| p.spawn(folder.as_ref()))
                .map(|t| Spawned(SpawnedWhat::Terminal(Box::new(t)))),
            ResumeWhat::Adapter { plan, .. } => plan
                .take()
                .ok_or_else(twice)
                .and_then(|p| p.start(&self._starting))
                .map(|l| Spawned(SpawnedWhat::Adapter(Box::new(l)))),
        };
        if let Some(hook) = &self.hook {
            hook();
        }
        spawned
    }
}

impl Supervisor {
    /// t-6088 B3: a resume's first step, under the lock: everything [`Self::resume_in`] judges before it launches (the agent is not
    /// running, ending or starting; its folder is not being removed; the limits, the registry, the account, the confinement), and its
    /// launch prepared: a terminal agent's `SpawnPlan` with its resume command, or an adapter's `AdapterPlan` with the session it
    /// continues. A failure here gives back what was given (the abort hook), as before.
    pub(crate) fn prepare_resume(
        &mut self,
        id: &AgentId,
        checked: Option<agora_platform::HeldFolder>,
    ) -> Result<Box<ResumeStep>, SupervisorError> {
        // t-6088: a stop's ending may still be ending its old process (its session, up to 6 s), and (B3) a resume may be starting its
        // new one: no second process on the same session until it is done.
        if self.still_ending(id) || self.still_starting(id) {
            return Err(SupervisorError::StillRunning(id.clone()));
        }
        // ADR-0064: never into a workspace a clean-up is removing.
        if let Some(folder) = self
            .adapters
            .get(id)
            .map(|a| a.worktree.clone())
            .or_else(|| self.agents.get(id).map(|e| e.worktree.clone()))
        {
            self.refuse_removing(&folder)?;
        }
        // ADR-0154 Amendment A: a chat agent whose conversation a person may pick resumes it only while no other agent holds it or
        // is loading it (a start that picked it, off the lock); the start that picks one refuses this agent's the same way.
        if let Some((kind, session)) = self
            .adapters
            .get(id)
            .and_then(|a| Some((a.agent.kind.clone(), a.agent.session.clone()?)))
        {
            if self.keeps_sessions(&kind) {
                if let Some((other, _)) = self
                    .running_sessions()
                    .into_iter()
                    .find(|(other, s)| *s == session && other != id.as_str())
                {
                    return Err(SupervisorError::SessionInUse(other));
                }
            }
        }
        let what = if self.adapters.contains_key(id) {
            self.prepare_adapter_resume(id, checked)?
        } else {
            self.prepare_terminal_resume(id, checked)?
        };
        Ok(Box::new(ResumeStep {
            // Marked before the lock is let go: a second resume is refused, its mesh connections and reports wait, a stop waits.
            _starting: StartingMark::take(&self.starting_agents, id),
            _slot: StartSlot::take(&self.pending_starts),
            id: id.clone(),
            what,
            spawning: Arc::clone(&self.spawning),
            hook: self.spawn_hook.clone(),
        }))
    }

    fn prepare_adapter_resume(
        &mut self,
        id: &AgentId,
        checked: Option<agora_platform::HeldFolder>,
    ) -> Result<ResumeWhat, SupervisorError> {
        let entry = self
            .adapters
            .get(id)
            .ok_or_else(|| SupervisorError::NotFound(id.clone()))?;
        if entry.running || entry.restart_at.is_some() {
            return Err(SupervisorError::StillRunning(id.clone()));
        }
        self.check_room(&entry.agent.project.to_string())?;
        self.refuse_registry(&entry.agent.kind)?;
        self.account_launch(
            &entry.agent.project.to_string(),
            &entry.agent.kind,
            &self.account_choice(Some(id)),
        )?;
        // An adapter is a plain process: it needs the platform to confine a command (#897).
        let sb = self
            .sandbox
            .for_agent(&entry.agent.project.to_string(), &entry.agent.kind);
        if !sb.enforceable_for_commands() {
            return Err(SupervisorError::SandboxUnavailable(
                entry.agent.kind.clone(),
                sb.level.name(),
            ));
        }
        if let Some(p) = entry.spec.command.first().and_then(|p| {
            agora_adapters::package::revoked_publisher_of(&agora_adapters::package::agora_home(), p)
        }) {
            return Err(SupervisorError::PublisherRevoked(
                entry.agent.kind.clone(),
                p,
            ));
        }
        // F1021 for adapters (Codex review): a selected folder is held before anything is started for it (the mesh endpoint
        // included) and must be where it was held right before the adapter starts and after (`launch_adapter`).
        let folder = entry
            .folder
            .as_deref()
            .map(|p| held_again(checked, p))
            .transpose()?;
        // ADR-0134: the account, decided once for this resume: its folder (Amendment A) and its variable come from it.
        let account =
            self.launch_account(id, &entry.agent.project.to_string(), &entry.agent.kind)?;
        // M8.4 (ADR-0122): a resume is a launch: the shared skills are given anew, as a terminal agent's resume gives them.
        let skills = self.adapter_skills(
            id,
            &entry.agent.project.to_string(),
            &entry.agent.kind,
            config::SharedLaunch::Fresh,
        );
        // A resume that fails takes back the agent's private temp folder its profile made (agora-ac F1), never one there before.
        let temp = crate::sandbox::TempBefore::of(&entry.worktree);
        // #933: the launch's Git file goes with a resume that fails (dropped with the plan), and stays with the adapter it starts.
        let prepared = match entry.spec.command.first() {
            Some(p) => self.adapter_sandbox_with(
                Some(id),
                &entry.agent.project.to_string(),
                &entry.agent.kind,
                &entry.worktree,
                p,
                account.as_ref(),
                skills.as_ref(),
            ),
            None => Ok((None, None)),
        }
        .and_then(|sandbox| Ok((sandbox, self.runner_folder(&entry.agent.kind, id)?)));
        let ((sandbox, git_config), runner) = match prepared {
            Ok(p) => p,
            Err(e) => {
                temp.take_back();
                // What was just given goes with the resume that failed.
                if let (Some(hook), true) = (&self.abort_hook, skills.is_some()) {
                    hook(id);
                }
                return Err(e);
            }
        };
        let native = entry.agent.session.is_some();
        // A stopped (or given-up) agent left the mesh; resuming joins again with a fresh endpoint, given back if the start fails.
        let mesh = self.adapter_mesh(
            id,
            &entry.agent.kind,
            &entry.agent.project.to_string(),
            &entry.worktree,
        );
        let planned = AdapterPlanned {
            id: id.clone(),
            kind: entry.agent.kind.clone(),
            holder: self.holder.clone(),
            spec: entry.spec.clone(),
            checkout_root: entry.checkout_root.clone(),
            worktree: entry.worktree.clone(),
            resume: entry.agent.session.clone(),
            folder,
            sandbox,
            mesh: mesh.clone(),
            credentials: config::AdapterSkills::add_to(
                skills.as_ref(),
                self.credential_vars(&entry.agent.kind, account.as_ref()),
            ),
            git_config,
            runner,
            enforceable: sb.enforceable(),
            hold: self.sandbox.hold(),
            program: self.program_of(&entry.agent.kind),
        };
        Ok(ResumeWhat::Adapter {
            plan: Some(self.adapter_plan(planned, temp)),
            mesh,
            native,
        })
    }

    fn prepare_terminal_resume(
        &mut self,
        id: &AgentId,
        checked: Option<agora_platform::HeldFolder>,
    ) -> Result<ResumeWhat, SupervisorError> {
        let entry = self
            .agents
            .get(id)
            .ok_or_else(|| SupervisorError::NotFound(id.clone()))?;
        if entry.terminal.is_some() || entry.restart_at.is_some() {
            return Err(SupervisorError::StillRunning(id.clone()));
        }
        self.check_room(&entry.agent.project.to_string())?;
        self.refuse_registry(&entry.agent.kind)?;
        self.account_launch(
            &entry.agent.project.to_string(),
            &entry.agent.kind,
            &self.account_choice(Some(id)),
        )?;
        let (kind, worktree, session, project) = (
            entry.agent.kind.clone(),
            entry.worktree.clone(),
            entry.agent.session.clone(),
            entry.agent.project.to_string(),
        );
        // F1021: held before anything is started for it (the mesh endpoint included).
        let folder = entry
            .folder
            .as_deref()
            .map(|p| held_again(checked, p))
            .transpose()?;
        let carry = entry.carry_on;
        // t-12337: a resume of the held conversation continues the one it moved to.
        let session = entry.resume_id(session);
        let (argv, native, next, carried) =
            self.argv_for_resume(&kind, session.as_deref(), carry, false);
        // A stopped agent left the mesh and its endpoint closed; resuming joins again with a fresh one.
        let config = self.agents.get(id).and_then(|e| e.private_config.clone());
        // ADR-0059: a resumed agent keeps the options it was started with.
        let (options, prompt) = self
            .agents
            .get(id)
            .map(|e| (e.extras.options.clone(), e.extras.prompt.clone()))
            .unwrap_or_default();
        // A resume that fails after the hook ran gives the endpoint back, as a failed start does.
        let planned = self
            .inject(id, &kind, &project, &worktree, config.as_deref())
            .map(|extras| Extras {
                options,
                prompt,
                ..extras
            })
            .and_then(|extras| {
                let plan = self
                    .plan_terminal(id, &project, &kind, &argv, &worktree, &extras)?
                    .stamped()
                    .forked(&next);
                Ok((plan, extras))
            });
        let (plan, extras) = match planned {
            Ok(p) => p,
            Err(e) => {
                if let Some(hook) = &self.abort_hook {
                    hook(id);
                }
                return Err(e);
            }
        };
        Ok(ResumeWhat::Terminal {
            plan: Some(plan),
            folder,
            extras: Box::new(extras),
            native,
            next,
            carried,
        })
    }

    /// t-6088 B3: a resume (or a start) still starting is cancelled: its put-back ends the new process instead of giving it to the
    /// agent. For a stop that came while it started and did not wait for its put-back (see the module's comment).
    pub(crate) fn cancel_starting(&mut self, id: &AgentId) {
        if self.still_starting(id) {
            self.cancelled_starts.insert(id.clone());
        }
    }

    /// t-6088 B3, a resume's last step, under the lock again: the process `spawned` without it is given to the agent's entry, as
    /// [`Self::resume_in`] did. What may have changed meanwhile is judged again: the node is not stopping, the resume was not cancelled
    /// (a stop, [`Self::cancel_starting`]), the entry is still there and not running, its folder is not being removed. On a refusal the
    /// process is handed out in the error, ended once the lock is let go ([`FailedStart::undo`]).
    pub(crate) fn put_back_resume(
        &mut self,
        step: ResumeStep,
        spawned: Result<Spawned, SupervisorError>,
        now: Instant,
    ) -> Result<Vec<SupervisorEvent>, FailedStart> {
        let ResumeStep {
            id,
            what,
            _starting,
            _slot,
            ..
        } = step;
        let cancelled = self.cancelled_starts.remove(&id);
        let spawned = match spawned {
            Ok(s) => s,
            Err(e) => {
                if let Some(hook) = &self.abort_hook {
                    hook(&id);
                }
                return Err(FailedStart::ended(e, None));
            }
        };
        let worktree = self
            .adapters
            .get(&id)
            .filter(|a| !a.running && a.restart_at.is_none())
            .map(|a| a.worktree.clone())
            .or_else(|| {
                self.agents
                    .get(&id)
                    .filter(|e| e.terminal.is_none() && e.restart_at.is_none())
                    .map(|e| e.worktree.clone())
            });
        let refusal = if self.shut_down {
            Some(SupervisorError::ShuttingDown(
                self.cfg.node.as_str().to_string(),
            ))
        } else if cancelled {
            Some(SupervisorError::NotFound(id.clone()))
        } else {
            match &worktree {
                None => Some(SupervisorError::NotFound(id.clone())),
                Some(w) => self.refuse_removing(w).err(),
            }
        };
        if let Some(error) = refusal {
            if let Some(hook) = &self.abort_hook {
                hook(&id);
            }
            return Err(FailedStart::ended(error, Some(spawned)));
        }
        let events = match (what, spawned.0) {
            (ResumeWhat::Adapter { mesh, native, .. }, SpawnedWhat::Adapter(l)) => {
                self.put_adapter_back(&id, *l, mesh, native)
            }
            (
                ResumeWhat::Terminal {
                    extras,
                    native,
                    next,
                    carried,
                    ..
                },
                SpawnedWhat::Terminal(t),
            ) => self.put_terminal_back(&id, *t, *extras, native, next, carried, now),
            // A step spawns what it planned: a terminal for a terminal agent, an adapter for an adapter agent.
            (_, other) => {
                if let Some(hook) = &self.abort_hook {
                    hook(&id);
                }
                return Err(FailedStart::ended(
                    SupervisorError::Spawn("put back".into()),
                    Some(Spawned(other)),
                ));
            }
        };
        // The agent runs now: its slot and its mark are let go under this lock.
        drop(_slot);
        drop(_starting);
        self.publish_run(&id);
        Ok(events)
    }

    fn put_adapter_back(
        &mut self,
        id: &AgentId,
        launched: Launched,
        mesh: Option<agora_adapters::inject::Endpoint>,
        native: bool,
    ) -> Vec<SupervisorEvent> {
        let (adapter, session_id, capabilities, git_config, confinement, replayed) = launched;
        // P2-16 (security review of #1244, F1): judged by its first reports before it takes a prompt (by the tick; the caller waits
        // for that off the lock). What the last run reported does not stand for this one.
        let Some(entry) = self.adapters.get_mut(id) else {
            // Checked by the caller, under this lock.
            return Vec::new();
        };
        entry.run_id = process_run_id(adapter.pid(), adapter.is_held());
        if let Some(wake) = &self.supervise_wake {
            let w = Arc::clone(wake);
            adapter.set_on_event(Arc::new(move || w.notify_paced()));
        }
        entry.adapter = Some(adapter);
        entry.replayed = replayed;
        entry.options = SessionOptions::default();
        entry.rich.config.clear();
        let skip_policy = entry.skip_policy(self.skip_permissions);
        entry.awaiting = first_awaited(&capabilities, skip_policy, confinement);
        entry.verdict = None;
        entry.refusal = Arc::default();
        entry.confinement = confinement;
        entry.git_config = git_config;
        entry.session_id = session_id;
        entry.capabilities = capabilities;
        entry.mesh = mesh;
        entry.running = true;
        entry.restart_at = None;
        entry.restarts = 0;
        // A resume is a new run: nothing approved for the last one carries over (ADR-0090 Amendment A).
        entry.rich.epoch += 1;
        entry.rich.turned = false;
        entry.agent.process_restarted();
        entry.state_reported = false;
        let mut events = vec![SupervisorEvent::Resumed {
            agent: id.clone(),
            native,
        }];
        events.extend(session_report(&entry.agent));
        events
    }

    #[allow(clippy::too_many_arguments)] // each is one part of the resumed run
    fn put_terminal_back(
        &mut self,
        id: &AgentId,
        terminal: TerminalHandle,
        extras: Extras,
        native: bool,
        next: NextSession,
        carried: bool,
        now: Instant,
    ) -> Vec<SupervisorEvent> {
        let terminal = self.listed(id, terminal);
        // A resume gives it its shared items anew (`inject`); nothing kept from a take-up is added after it.
        self.kept_shared.remove(id);
        let Some(entry) = self.agents.get_mut(id) else {
            // Checked by the caller, under this lock.
            return Vec::new();
        };
        entry.extras = extras;
        entry.run_id = process_run_id(terminal.pid(), terminal.is_held());
        entry.terminal = Some(terminal);
        entry.startup = Some(now);
        entry.entered = false;
        entry.pacer = Pacer::default();
        // ADR-0117: a new process has a new terminal: its input count starts again, and nothing of the old screen waits.
        entry.inputs_seen = 0;
        entry.gate.clear();
        entry.next_check = now;
        // ADR-0094: a new process; its `AgentStarted` clears the hub's mark, and the lookup starts again.
        entry.inside = None;
        entry.front = FrontLook::default();
        entry.restarts = 0;
        entry.scope_doubt = None;
        entry.gave_up = false;
        // Used once: a later restart of its process (a crash) never carries the message again.
        entry.carry_on = false;
        entry.carried_on = carried;
        entry.unspoken = None;
        entry.fresh_next = false;
        entry.native_since = native.then_some(now);
        // A new session when its own could not be continued (ADR-0060), or the one the node forked its own into (ADR-0118 Amendment D).
        next.apply(entry);
        let mut events = vec![SupervisorEvent::Resumed {
            agent: id.clone(),
            native,
        }];
        // A resumed agent starts from an unknown screen; clear the "done" left by the stop.
        let was_reported = std::mem::take(&mut entry.state_reported);
        entry.blank_since = None;
        entry.blank = false;
        if entry.agent.process_restarted() || was_reported {
            events.push(SupervisorEvent::StateChanged {
                agent: id.clone(),
                state: AgentState::Unknown,
                reported: false,
            });
        }
        events.extend(session_report(&entry.agent));
        events
    }
}
