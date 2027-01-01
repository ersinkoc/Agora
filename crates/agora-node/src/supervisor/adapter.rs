//! Structured agents: polling adapters, restarting them, and the calls a client makes to one (prompt, cancel, options, approvals).

use super::*;

impl Supervisor {
    /// Drains what adapters said since the last call: states are applied (a report always wins over anything
    /// else), the rest is passed on as events. A dead adapter ends its agent as `unknown`. `letting_go` ([`Self::let_go_held`]): only
    /// the adapters the holder runs, with no restart and no queued prompt sent.
    pub(super) fn poll_adapters(
        &mut self,
        now: Instant,
        events: &mut Vec<SupervisorEvent>,
        letting_go: bool,
    ) {
        let policy = self.cfg.restart;
        // ADR-0202 decision 1: a restart waits for a holder that is late, and spends no attempt on it.
        let due: Vec<AgentId> = self
            .adapters
            .iter()
            .filter(|(id, e)| {
                !letting_go && e.restart_at.is_some_and(|t| now >= t) && !self.keeper_is_late(id)
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in due {
            if crate::stop_or_shutdown() {
                break;
            }
            // t-6430: a process whose status was not known when its output ended is asked again (no wait) before its restart: one
            // that ended by itself with status 0 is finished instead.
            if let Some(e) = self.adapters.get_mut(&id) {
                let status = e
                    .adapter
                    .as_mut()
                    .and_then(|a| a.exit_status(Duration::ZERO));
                if let Some(clean) = status.filter(clean_end) {
                    finish_adapter(&id, e, clean, events);
                    continue;
                }
                // t-6571: its restart budget was spent when its output ended, and this was the one more look at its status: given up.
                if e.restarts >= policy.max_restarts {
                    e.restart_at = None;
                    schedule_adapter_restart(&id, e, now, &policy, status, events);
                    continue;
                }
            }
            // t-13901: as for a terminal agent (`restart_when_its_folder_answers`).
            if !self.defer_restarts {
                self.restart_adapter(&id, now, events);
                continue;
            }
            let Some((path, selected, project)) = self.adapters.get(&id).map(|e| {
                (
                    e.worktree.clone(),
                    e.folder.clone(),
                    e.agent.project.to_string(),
                )
            }) else {
                continue;
            };
            match self.look_at_folder(
                &id,
                selected.as_deref().unwrap_or(&path),
                selected.is_some(),
                &project,
            ) {
                Looked::Answered(folder) => self.restart_adapter_in(&id, now, events, Some(folder)),
                Looked::NotYet => {}
                Looked::Silent => {
                    if let Some(e) = self.adapters.get_mut(&id) {
                        e.restart_at = None;
                        e.restarts += 1;
                        schedule_adapter_restart(&id, e, now, &policy, None, events);
                    }
                }
            }
        }
        let sent = Arc::clone(&self.sent);
        // P2-16 (security review of #1244, F3): the queued prompts that are due go out after every adapter's reports of this tick were
        // judged, so none goes to an agent the same tick stops for what it has in use.
        let mut sends: Vec<(AgentId, Next)> = Vec::new();
        // ADR-0090: a queued prompt that could not be sent is dropped (its entry says so) and the next one goes.
        let done: Vec<(AgentId, u64, SendOutcome, u64)> =
            std::mem::take(&mut *sent.lock().unwrap_or_else(|e| e.into_inner()));
        for (id, tag, outcome, generation) in done {
            // Each tag is reported once, when its send ended: sent, or not (its entry then leaves with a notice), or not confirmed
            // (ADR-0110: its entry stays, marked).
            // t-17018: the node stops and lets the agent live on: the prompt waits again, for the next node.
            if letting_go && outcome == SendOutcome::NotGiven {
                let kept = self.kept_prompts.as_ref();
                if kept.is_some_and(|k| k.not_given(&id, tag)) {
                    continue;
                }
            }
            let ok = outcome == SendOutcome::Sent;
            let (was_sent, next) = match self.adapters.get_mut(&id) {
                Some(e) => e.rich.send_result(ok, generation, now),
                None => (ok, None),
            };
            let refused = matches!(outcome, SendOutcome::Refused | SendOutcome::NotGiven);
            events.push(match outcome {
                SendOutcome::NoAnswer { kind, waited_ms } => SupervisorEvent::PromptUnconfirmed {
                    agent: id.clone(),
                    tag,
                    kind,
                    waited_ms,
                },
                _ => SupervisorEvent::PromptDequeued {
                    agent: id.clone(),
                    tag,
                    sent: was_sent,
                    refused: !was_sent && refused,
                },
            });
            if let Some(next) = next.filter(|_| !letting_go) {
                sends.push((id.clone(), next));
            }
        }
        // P2-16: the agents stopped because what they have in use skips permissions under a policy that refuses it.
        let skip_policy = self.skip_permissions;
        let mut ended = Vec::new();
        for (id, e) in &mut self.adapters {
            if letting_go && !e.adapter.as_ref().is_some_and(Adapter::is_held) {
                continue;
            }
            // Audit F2020: the prompt that became the turn when a prompt sent at once failed.
            if !letting_go {
                if let Some(next) = e.rich.due.take() {
                    sends.push((id.clone(), next));
                }
            }
            // ADR-0090: a cancelled turn the adapter never ended is over after the grace.
            // A prompt still waiting for TURN_SETTLE has not been sent yet and must not be expired.
            if e.settling.is_none() {
                if let Some(next) = e.rich.expire(now).filter(|_| !letting_go) {
                    sends.push((id.clone(), next));
                }
            }
            // #933: an adapter whose output ended keeps its launch's Git file until its process is collected (a look that never waits;
            // only an ended adapter that still has a file is asked).
            if !e.running
                && e.git_config.is_some()
                && e.adapter
                    .as_mut()
                    .is_none_or(|a| a.exit_status(Duration::ZERO).is_some())
            {
                e.git_config = None;
            }
            // t-5326 (review): an adapter whose output a process it started keeps open never reaches the end of its output, which is
            // how its end is noticed. A look that never waits ends what is left in its group (Unix) once it has ended, and so closes the
            // output; the end then comes in as usual.
            if e.running {
                if let Some(adapter) = e.adapter.as_mut() {
                    let _ = adapter.exit_status(Duration::ZERO);
                }
            }
            let polled = match &e.adapter {
                Some(adapter) if e.running => {
                    // A resumed session's replay first: its chat as one event, the rest as if it had just arrived.
                    let early = std::mem::take(&mut e.replayed);
                    let mut items = Vec::new();
                    let mut rest = Vec::new();
                    for ev in early {
                        match ev {
                            AdapterEvent::Chat {
                                item,
                                cuts,
                                cuts_ignored,
                                ..
                            } => items.push((
                                item,
                                AdapterEntry::reported_cuts(
                                    &e.capabilities,
                                    &mut e.cuts_logged,
                                    id,
                                    cuts,
                                    cuts_ignored,
                                ),
                            )),
                            other => rest.push(other),
                        }
                    }
                    if !items.is_empty() {
                        events.push(SupervisorEvent::ReplayedChat {
                            agent: id.clone(),
                            items,
                        });
                    }
                    rest.extend(adapter.poll());
                    rest
                }
                _ => continue,
            };
            // ADR-0093: the holder kept only the newest of what the adapter wrote while no node read it: the person is told.
            let lost = e.adapter.as_ref().map_or(0, Adapter::take_dropped);
            // P2-16: every report of the mode or the config options in this batch is judged first, on the report as sent and in order,
            // before anything in the batch is acted on (security review of #1244, F2, F3); a verdict the take-up left (`adopt_held_pipe`)
            // stands. A refused agent's reports are neither kept nor passed on, no queued prompt goes to it, and it is stopped below.
            let refused = if letting_go {
                None
            } else {
                e.verdict.take().or_else(|| {
                    let (mut options, mut config) = (None, None);
                    polled.iter().find_map(|ev| {
                        match ev {
                            AdapterEvent::Options { options: o, .. } => {
                                e.awaiting.0 = false;
                                options = Some(o);
                            }
                            AdapterEvent::Config { options: o, .. } => {
                                e.awaiting.1 = false;
                                config = Some(o);
                            }
                            _ => return None,
                        }
                        skip_in_use_refused(
                            e.skip_policy(skip_policy),
                            e.confinement,
                            options.unwrap_or(&e.options),
                            config.map_or(e.rich.config.as_slice(), Vec::as_slice),
                        )
                    })
                })
            };
            let refusing = refused.is_some();
            for ev in polled {
                match ev {
                    AdapterEvent::State { state, message, .. } => {
                        // ADR-0090: an adapter that reports its turns (`turns`) tells when one is open; the next queued prompt goes
                        // out when it ends, one per end. While an unsent prompt is held for TURN_SETTLE, state transitions from the
                        // adapter are not about that prompt: Working/Blocked returns it to the front of the queue so the adapter's
                        // own turn runs first, and Idle/other states never finish it before it is sent.
                        if e.capabilities.iter().any(|c| c == "turns") {
                            let observe_state = if e.settling.is_some() {
                                if !letting_go
                                    && matches!(state, AgentState::Working | AgentState::Blocked)
                                {
                                    if let Some(((queued, _), _)) = e.settling.take() {
                                        e.rich.queue.push_front(queued);
                                        e.rich.turn = Turn::Idle;
                                        e.rich.images.clear();
                                    }
                                    true
                                } else {
                                    false
                                }
                            } else {
                                true
                            };
                            if observe_state {
                                let files = e.rich.read_images(state, &message);
                                if !files.is_empty() {
                                    events.push(SupervisorEvent::ImagesRead {
                                        agent: id.clone(),
                                        files,
                                    });
                                }
                                if let Some(next) =
                                    e.rich.observe(state, now).filter(|_| !letting_go)
                                {
                                    // P2-16: held for TURN_SETTLE, so what the agent reports in the same burst is judged first.
                                    e.settling = Some((next, now + TURN_SETTLE));
                                }
                            }
                        }
                        apply_state(
                            &mut e.agent,
                            &mut e.state_reported,
                            state,
                            Origin::Agent,
                            events,
                        );
                    }
                    AdapterEvent::Options { .. } | AdapterEvent::Config { .. } if refusing => {}
                    AdapterEvent::Options { options, .. } => {
                        let options = bounded_options(options);
                        if options != e.options {
                            e.options = options.clone();
                            events.push(SupervisorEvent::Adapter {
                                agent: id.clone(),
                                event: AdapterEvent::Options {
                                    session_id: e.session_id.clone(),
                                    options,
                                },
                            });
                        }
                    }
                    AdapterEvent::Config { options, .. } => {
                        let options = bounded_config(options);
                        if options != e.rich.config {
                            e.rich.config = options.clone();
                            events.push(SupervisorEvent::Adapter {
                                agent: id.clone(),
                                event: AdapterEvent::Config {
                                    session_id: e.session_id.clone(),
                                    options,
                                },
                            });
                        }
                    }
                    AdapterEvent::Commands { commands, .. } => {
                        let commands = bounded_commands(commands);
                        if commands != e.rich.commands {
                            e.rich.commands = commands.clone();
                            events.push(SupervisorEvent::Adapter {
                                agent: id.clone(),
                                event: AdapterEvent::Commands {
                                    session_id: e.session_id.clone(),
                                    commands,
                                },
                            });
                        }
                    }
                    AdapterEvent::SessionReported {
                        native_session_id, ..
                    } => {
                        e.agent.session = Some(native_session_id.clone());
                        events.push(SupervisorEvent::Adapter {
                            agent: id.clone(),
                            event: AdapterEvent::SessionReported {
                                session_id: e.session_id.clone(),
                                native_session_id,
                            },
                        });
                    }
                    AdapterEvent::Exited => {
                        // The node's stop and its final drain keep the inbox bound through the checkpoint.
                        if letting_go || crate::stop_or_shutdown() {
                            // An early shutdown notice can be cancelled. Then the next poll can process this exit.
                            if !letting_go && !agora_platform::stop_requested() {
                                e.replayed.push(AdapterEvent::Exited);
                            }
                            continue;
                        }
                        e.running = false;
                        e.options = SessionOptions::default();
                        e.forget_turns(events);
                        // #902: how its process ended, for the end the node reports if it gives up on it now, and (t-6430) whether it
                        // ended by itself: at most 50 ms under this lock; a held adapter's is what its output's reader heard from the
                        // holder, never a question.
                        let status = e
                            .adapter
                            .as_mut()
                            .and_then(|a| a.exit_status(Duration::from_millis(50)));
                        // #933: `Exited` is the end of its output, not of its process: the launch's Git file goes once the process is
                        // collected (here, or by a later poll, or when a restart, a stop or the node's end lets it go).
                        if status.is_some() {
                            e.git_config = None;
                        }
                        // t-6430: status 0 is the session's own end (the person's `/exit`, or the agent's): its agent is finished, never
                        // restarted (the adapter protocol says so). A crash, a signal, or a status not known yet goes on below.
                        if let Some(clean) = status.filter(clean_end) {
                            finish_adapter(id, e, clean, events);
                            continue;
                        }
                        apply_state(
                            &mut e.agent,
                            &mut e.state_reported,
                            AgentState::Unknown,
                            Origin::Node,
                            events,
                        );
                        events.push(SupervisorEvent::AdapterCrashed { agent: id.clone() });
                        // t-6571: with its restart budget spent and its status not known yet, it is looked at once more (no wait) a moment
                        // later, so a process that ends with 0 a little after its output is finished, not given up on.
                        if status.is_none() && e.restarts >= policy.max_restarts {
                            e.restart_at = Some(now + LATE_STATUS_LOOK);
                        } else {
                            schedule_adapter_restart(id, e, now, &policy, status, events);
                        }
                    }
                    AdapterEvent::Chat {
                        session_id,
                        item,
                        cuts,
                        cuts_ignored,
                    } => {
                        let cuts = AdapterEntry::reported_cuts(
                            &e.capabilities,
                            &mut e.cuts_logged,
                            id,
                            cuts,
                            cuts_ignored,
                        );
                        if let agora_adapters::host::ChatItem::Notice { code, .. } = &item {
                            e.rich.noticed(code);
                        }
                        events.push(SupervisorEvent::Adapter {
                            agent: id.clone(),
                            event: AdapterEvent::Chat {
                                session_id,
                                item,
                                cuts,
                                cuts_ignored,
                            },
                        });
                    }
                    mut other => {
                        // ADR-0021: usage names the price catalog's model id when the kind's `[usage.model_map]` lists the one the
                        // agent reported (never the ids of its session options, which `AgentSetModel` takes back).
                        if let AdapterEvent::Usage { model, .. } = &mut other {
                            if let Some(id) = self
                                .kinds
                                .get(&e.agent.kind)
                                .and_then(|k| k.manifest.usage.as_ref())
                                .and_then(|u| u.model_map.get(model.as_str()))
                            {
                                model.clone_from(id);
                            }
                        }
                        events.push(SupervisorEvent::Adapter {
                            agent: id.clone(),
                            event: other,
                        });
                    }
                }
            }
            // After what the adapter said, so the notice is the newest entry and a long reply cannot push it out of the conversation.
            if lost > 0 {
                events.push(SupervisorEvent::OutputDropped {
                    agent: id.clone(),
                    bytes: lost,
                });
            }
            if let Some(verdict) = refused.filter(|_| e.running) {
                refuse_skipping(id, e, verdict, events);
                ended.push(id.clone());
            }
        }
        for id in ended {
            // t-12146: an adapter refused while the node runs ends its run for good; while it lets go, the start's sweep decides.
            if !letting_go {
                self.end_job_env(&id);
            }
            self.notify_run(&id, "", None);
        }
        // P2-16: a held prompt goes once its settle has passed, after this tick's reports were judged; one whose agent was refused, stopped
        // or ended meanwhile goes to the check below and is dropped there.
        // Never sent while the node lets go of its agents (`letting_go`): a held prompt then ends as not sent, with its notice, as it
        // would otherwise belong to no queue.
        if letting_go {
            for (id, e) in &mut self.adapters {
                let kept = |tag| {
                    let kept = self.kept_prompts.as_ref();
                    kept.is_some_and(|k| k.holds(id, tag))
                };
                // t-17018: one the next node finds in the file waits on for it.
                if let Some((next, _)) = e.settling.take().filter(|(n, _)| !kept(n.0.tag)) {
                    events.push(SupervisorEvent::PromptsDropped {
                        agent: id.clone(),
                        tags: vec![next.0.tag],
                    });
                }
            }
        }
        for (id, e) in self.adapters.iter_mut().filter(|_| !letting_go) {
            let due = e
                .settling
                .as_ref()
                .is_some_and(|(_, at)| now >= *at || !e.running || e.adapter.is_none());
            if due {
                if let Some((next, _)) = e.settling.take() {
                    sends.push((id.clone(), next));
                }
            }
        }
        // The prompts due this tick, to agents still running; one whose agent was stopped or ended meanwhile is dropped (its entry
        // leaves with a notice), never sent.
        for (id, next) in sends {
            let held = self.held_prompts.contains(&(id.clone(), next.0.tag))
                || (self.adapters.get(&id)).is_some_and(|e| e.dropping.contains_key(&next.0.tag));
            match self.adapters.get_mut(&id) {
                // t-15678: its turn has come and it may not go yet: it settles on, and is looked at again by the next tick.
                Some(e) if held && e.running && e.adapter.is_some() => {
                    if let Turn::Busy { since, .. } = &mut e.rich.turn {
                        *since = now;
                    }
                    e.settling = Some((next, now));
                }
                Some(e) if e.running && e.adapter.is_some() => {
                    let kept = self.kept_prompts.clone();
                    begin_send(
                        e,
                        &id,
                        next,
                        &sent,
                        self.supervise_wake.clone(),
                        kept,
                        events,
                    );
                }
                _ => events.push(SupervisorEvent::PromptsDropped {
                    agent: id,
                    tags: vec![next.0.tag],
                }),
            }
        }
    }

    /// Starts a crashed adapter again and resumes its session where the adapter supports it. A failed attempt
    /// counts and backs off like a crash.
    pub(super) fn restart_adapter(
        &mut self,
        id: &AgentId,
        now: Instant,
        events: &mut Vec<SupervisorEvent>,
    ) {
        self.restart_adapter_in(id, now, events, None);
    }

    /// [`Self::restart_adapter`]; `looked`: its selected folder as it was found before ([`Self::look_at_folder`]), else it is held here.
    fn restart_adapter_in(
        &mut self,
        id: &AgentId,
        now: Instant,
        events: &mut Vec<SupervisorEvent>,
        looked: Option<Result<Option<agora_platform::HeldFolder>, SupervisorError>>,
    ) {
        let policy = self.cfg.restart;
        // F1023: a selected folder is held again; an adapter is started, and given its folder, by path, so the folder must be where
        // it was held right before the start and after it (as at its first start, F1012; `launch_adapter`).
        let held = looked.unwrap_or_else(|| {
            self.adapters
                .get(id)
                .and_then(|e| e.folder.as_deref())
                .map(|p| held_again(None, p))
                .transpose()
        });
        // ADR-0134: the account is decided once for this attempt; one that cannot be used fails it, which counts and backs off like a
        // crash (never a start with the agent's ordinary configuration). Its folder (Amendment A) and its variable come from it.
        let account = self
            .adapters
            .get(id)
            .map(|e| self.launch_account(id, &e.agent.project.to_string(), &e.agent.kind))
            .transpose()
            .map(Option::flatten);
        // M8.4 (ADR-0122): a restart keeps what the agent was given, pruned and written again; never given anew.
        let skills = self.adapters.get(id).and_then(|e| {
            self.adapter_skills(
                id,
                &e.agent.project.to_string(),
                &e.agent.kind,
                config::SharedLaunch::Kept,
            )
        });
        // #933: the new launch's Git file is removed with the attempt when it fails (`launched` is dropped).
        let Some(profile) = self.adapters.get(id).and_then(|e| {
            let program = e.spec.command.first()?;
            Some(account.as_ref().map_err(Clone::clone).and_then(|a| {
                self.adapter_sandbox_with(
                    Some(id),
                    &e.agent.project.to_string(),
                    &e.agent.kind,
                    &e.worktree,
                    program,
                    a.as_ref(),
                    skills.as_ref(),
                )
            }))
        }) else {
            return;
        };
        let creds = match (&account, self.adapters.get(id)) {
            (Ok(a), Some(e)) => Ok(config::AdapterSkills::add_to(
                skills.as_ref(),
                self.credential_vars(&e.agent.kind, a.as_ref()),
            )),
            (Ok(_), None) => Ok(Vec::new()),
            (Err(e), _) => Err(e.clone()),
        };
        // #1150: a new folder for this start, as at the first (the one the process that ended used is removed off this thread).
        let runner = self
            .adapters
            .get(id)
            .map(|e| self.runner_folder(&e.agent.kind, id))
            .transpose()
            .map(Option::flatten);
        let holder = self.holder.clone();
        let hold = self.sandbox.hold();
        let kept_launch = self.kept_launch.contains(id);
        // ADR-0047 decision 1: an unreadable policy file restarts nothing, as if it could not be confined.
        let Some(enforceable) = self.adapters.get(id).map(|e| {
            !self.sandbox.is_unreadable()
                && self
                    .sandbox
                    .for_agent(&e.agent.project.to_string(), &e.agent.kind)
                    .enforceable()
        }) else {
            return;
        };
        let skip_policy = self.skip_permissions;
        let program = self
            .adapters
            .get(id)
            .and_then(|e| self.program_of(&e.agent.kind));
        self.notify_run(id, "", None);
        let Some(e) = self.adapters.get_mut(id) else {
            return;
        };
        e.restart_at = None;
        e.restarts += 1;
        // The process that ended is let go before the next starts: a held one is collected from the holder, which frees its id.
        e.adapter = None;
        e.git_config = None;
        // A crash keeps the agent in the mesh: the restarted session gets the same endpoint.
        let planned = held.and_then(|held| {
            let (sandbox, git_config) = profile?;
            Ok(AdapterPlanned {
                id: id.clone(),
                kind: e.agent.kind.clone(),
                holder,
                spec: e.spec.clone(),
                checkout_root: e.checkout_root.clone(),
                worktree: e.worktree.clone(),
                resume: e.agent.session.clone(),
                folder: held,
                sandbox,
                mesh: e.mesh.clone(),
                credentials: creds?,
                git_config,
                runner: runner?,
                enforceable,
                hold,
                program,
            })
        });
        let temp = crate::sandbox::TempBefore::of(&e.worktree);
        let plan = match planned {
            Ok(planned) => self.adapter_plan(planned, temp),
            Err(_) => {
                schedule_adapter_restart(id, e, now, &policy, None, events);
                return;
            }
        };
        // t-6088 B3b: started without the lock by the node's loop, or here (a `tick` of its own, as tests run it).
        let step = self.restart_step(
            id,
            RestartWhat::Adapter {
                plan: Some(plan),
                kept_launch,
                skip_policy,
            },
        );
        self.restart_now_or_later(step, now, events);
    }

    /// t-6088 B3b: what follows an adapter agent's restart, its adapter started (`launched`), as [`Self::restart_adapter`] did.
    pub(super) fn restarted_adapter(
        &mut self,
        id: &AgentId,
        launched: Result<Launched, SupervisorError>,
        kept_launch: bool,
        skip_policy: SkipPermissions,
        now: Instant,
        events: &mut Vec<SupervisorEvent>,
    ) {
        let policy = self.cfg.restart;
        let Some(e) = self.adapters.get_mut(id) else {
            return;
        };
        match launched {
            Ok((adapter, session_id, capabilities, git_config, confinement, replayed)) => {
                // P2-16 (security review of #1244, F1): judged by its first reports, read by a later tick (never waited for here),
                // before it can take a prompt.
                e.awaiting = first_awaited(&capabilities, e.skip_policy(skip_policy), confinement);
                e.verdict = None;
                e.refusal = Arc::default();
                e.run_id = process_run_id(adapter.pid(), adapter.is_held());
                if let Some(wake) = &self.supervise_wake {
                    let w = Arc::clone(wake);
                    adapter.set_on_event(Arc::new(move || w.notify_paced()));
                }
                e.adapter = Some(adapter);
                // Review of #1103 (B1): what a resumed session replayed before it answered, read before anything newer.
                e.replayed = replayed;
                e.confinement = confinement;
                e.git_config = git_config;
                e.session_id = session_id;
                e.capabilities = capabilities;
                // What the old process reported does not carry over: a mode that skips permissions is checked against what the new
                // one reports.
                e.options = SessionOptions::default();
                e.forget_turns(events);
                e.running = true;
                e.agent.process_restarted();
                e.state_reported = false;
                // As for a terminal agent (`restart`): one taken up from the holder restarts without its options' arguments.
                if kept_launch {
                    e.launch = LaunchChoice::default();
                    self.kept_launch.remove(id);
                }
                events.push(SupervisorEvent::Started { agent: id.clone() });
                events.extend(session_report(&e.agent));
                self.publish_run(id);
            }
            // As for a terminal agent (`restarted_terminal`): tried again when the holder answers, and not counted.
            Err(SupervisorError::KeeperLate(_)) => {
                e.restarts = e.restarts.saturating_sub(1);
                e.restart_at = Some(now);
            }
            Err(_) => schedule_adapter_restart(id, e, now, &policy, None, events),
        }
    }

    pub(super) fn adapter_of(&self, id: &AgentId) -> Result<&AdapterEntry, SupervisorError> {
        self.adapters
            .get(id)
            .filter(|e| e.running && e.adapter.is_some())
            .ok_or_else(|| SupervisorError::NotFound(id.clone()))
    }

    pub(super) fn call_of(&self, id: &AgentId, op: CallOp) -> Result<AdapterCall, SupervisorError> {
        let e = self.adapter_of(id)?;
        Ok(AdapterCall {
            caller: e
                .adapter
                .as_ref()
                .ok_or_else(|| SupervisorError::NotFound(id.clone()))?
                .caller(),
            kind: e.agent.kind.clone(),
            session: e.session_id.clone(),
            op,
            generation: e.rich.generation,
            epoch: e.rich.epoch,
            refusal: Arc::clone(&e.refusal),
        })
    }

    /// The `skip_permissions` policy's refusal of a MODEL that makes an agent act without asking (modes and config options are asked
    /// about instead, [`skip_ask`](Self::skip_ask)).
    ///
    /// A launch option needs the user's confirmation (`Requested::confirmed`, signed). A model has no approval card (ADR-0090
    /// Amendment A names modes and config options), so a model that skips is refused with `agent.option_unconfirmed`, after the policy
    /// (`agent.option_forbidden`) has had its say: by the agent's own launch ([`policy_refusal`], #1009), never the node's sandbox
    /// setting now.
    pub(super) fn skip_refusal(&self, e: &AdapterEntry, option: &str) -> SupervisorError {
        let kind = e.agent.kind.clone();
        match policy_refusal(e.skip_policy(self.skip_permissions), e.confinement) {
            Some(policy) => SupervisorError::OptionForbidden(kind, option.to_string(), policy),
            None => SupervisorError::OptionUnconfirmed(kind, option.to_string()),
        }
    }

    /// P2-16: where the judgement of an adapter agent's first reports after its launch stands ([`await_first_reports`]).
    pub fn first_report_state(&self, id: &AgentId) -> FirstReport {
        let Some(e) = self.adapters.get(id) else {
            return FirstReport::Done;
        };
        if let Some(v) = e.refusal.get() {
            return FirstReport::Refused(e.agent.kind.clone(), v.clone());
        }
        if e.running && (e.awaiting.0 || e.awaiting.1 || e.verdict.is_some()) {
            return FirstReport::Pending;
        }
        FirstReport::Done
    }

    /// P2-16 (security review of #1244, F1): under a policy that refuses skipping, no prompt reaches an agent whose mode, model or
    /// config option in use skips (`agent.option_forbidden`), one the node is about to stop for it, or one whose first report after
    /// its launch has not been judged (`adapter.no_answer`, call `session`). Any other policy: nothing to check.
    pub(super) fn prompt_gate(&self, e: &AdapterEntry) -> Result<(), SupervisorError> {
        let skip_policy = e.skip_policy(self.skip_permissions);
        if policy_refusal(skip_policy, e.confinement).is_none() {
            return Ok(());
        }
        let verdict = e
            .verdict
            .clone()
            .or_else(|| e.refusal.get().cloned())
            .or_else(|| {
                skip_in_use_refused(skip_policy, e.confinement, &e.options, &e.rich.config)
            });
        if let Some(v) = verdict {
            return Err(SupervisorError::OptionForbidden(
                e.agent.kind.clone(),
                v.option,
                v.policy,
            ));
        }
        if e.awaiting.0 || e.awaiting.1 {
            return Err(SupervisorError::NoAnswer {
                kind: e.agent.kind.clone(),
                call: "session",
                waited_ms: u64::try_from(FIRST_REPORT_WAIT.as_millis()).unwrap_or(u64::MAX),
                given: false,
            });
        }
        Ok(())
    }

    pub(crate) fn check_adapter_prompt(&self, id: &AgentId) -> Result<(), SupervisorError> {
        self.prompt_gate(self.adapter_of(id)?)
    }

    /// A prompt to an adapter agent without the queue (mesh content uses `from_mesh`). The call is made by [`AdapterCall::run`],
    /// after the lock is let go.
    pub fn prepare_prompt(
        &self,
        id: &AgentId,
        text: &str,
        from_mesh: bool,
    ) -> Result<AdapterCall, SupervisorError> {
        self.check_adapter_prompt(id)?;
        self.call_of(
            id,
            CallOp::Prompt {
                text: text.to_string(),
                from_mesh,
                images: Vec::new(),
            },
        )
    }

    /// [`prepare_prompt`](Self::prepare_prompt) and run, under the caller's lock: for callers without one to let go (tests).
    pub fn adapter_prompt(
        &self,
        id: &AgentId,
        text: &str,
        from_mesh: bool,
    ) -> Result<(), SupervisorError> {
        self.prepare_prompt(id, text, from_mesh)?.run()
    }

    /// ADR-0090: a user's prompt to an adapter agent: to be sent now ([`Submit::Send`], made outside the lock), or queued behind the
    /// turn that runs (an adapter that reports its turns declares `turns`; one that does not is sent to at once, as before). `tag` is
    /// called only for a prompt that is queued and returns what identifies it later (the id of its chat entry).
    pub fn adapter_submit(
        &mut self,
        id: &AgentId,
        text: &str,
        tag: impl FnOnce(usize) -> u64,
    ) -> Result<Submit, SupervisorError> {
        self.adapter_submit_images(id, text, Vec::new(), tag)
    }

    pub(crate) fn adapter_submit_images(
        &mut self,
        id: &AgentId,
        text: &str,
        images: Vec<crate::attachments::Image>,
        tag: impl FnOnce(usize) -> u64,
    ) -> Result<Submit, SupervisorError> {
        // P2-16: nothing is sent or queued for an agent the policy refuses for what it has in use.
        self.check_adapter_prompt(id)?;
        let Some(e) = self.adapters.get_mut(id) else {
            return Err(SupervisorError::NotFound(id.clone()));
        };
        let turns = e.capabilities.iter().any(|c| c == "turns");
        let (text, images) = delivered(&e.capabilities, text.to_owned(), images);
        match e.rich.route(turns, &text, &images, Instant::now(), tag)? {
            Route::Queued(queue_len) => {
                if let Some(w) = &self.supervise_wake {
                    w.notify();
                }
                Ok(Submit::Queued { queue_len })
            }
            Route::Send(generation) => match self.call_of(
                id,
                CallOp::Prompt {
                    text,
                    images,
                    from_mesh: false,
                },
            ) {
                Ok(call) => Ok(Submit::Send(call)),
                Err(err) => {
                    // The prompt will not go out: the turn that was just marked busy never began.
                    self.adapter_send_failed(id, generation);
                    Err(err)
                }
            },
        }
    }

    /// ADR-0147: a notice of waiting mesh messages for an adapter agent, only between turns: the call to make outside the lock, or
    /// `None` when a turn runs or prompts wait behind one (nothing is queued: the notice is for an agent at rest). `from_mesh`
    /// marks text the node sends for the mesh (ADR-0167: the Inbox notice goes as `INPUT_SOURCE_MESH`, never as the person's
    /// prompt); a person's signed prompt (ADR-0153) passes `false`.
    pub fn adapter_submit_between_turns(
        &mut self,
        id: &AgentId,
        text: &str,
        from_mesh: bool,
    ) -> Result<Option<AdapterCall>, SupervisorError> {
        let Some(e) = self.adapters.get(id) else {
            return Err(SupervisorError::NotFound(id.clone()));
        };
        if !e.running || e.rich.turn != Turn::Idle || !e.rich.queue.is_empty() {
            return Ok(None);
        }
        // Prepare the call directly. This path can reserve a turn but never puts text in the ordinary prompt queue.
        let turns = e.capabilities.iter().any(|c| c == "turns");
        let mut call = self.prepare_prompt(id, text, from_mesh)?;
        if turns {
            let e = self
                .adapters
                .get_mut(id)
                .ok_or_else(|| SupervisorError::NotFound(id.clone()))?;
            e.rich.busy(Instant::now(), false);
            call.generation = e.rich.generation;
        }
        Ok(Some(call))
    }

    /// ADR-0190 Amendment E: `call`, just prepared for `id` under this lock, carries a mesh notice: the adapter's next `working` in the
    /// turn it was given says that the notice began it. An adapter that does not report its turns never says so.
    pub(crate) fn adapter_wake(&mut self, id: &AgentId, call: &AdapterCall) {
        if let Some(e) = self.adapters.get_mut(id) {
            e.rich.wake = (e.rich.turn != Turn::Idle && e.rich.generation == call.generation)
                .then_some((call.generation, false));
        }
    }

    /// ADR-0210: whether a turn of the structured agent `id` runs, and whether prompts wait behind it; `None` for any other agent.
    pub fn adapter_turn(&self, id: &AgentId) -> Option<(bool, bool)> {
        let rich = &self.adapters.get(id)?.rich;
        let waits = !rich.queue.is_empty() || rich.due.is_some();
        Some((rich.turn != Turn::Idle, waits))
    }

    /// ADR-0090: the call of a [`Submit::Send`] failed: its turn never began, so the agent is free, and a prompt queued behind it while
    /// the call was made becomes the turn and is sent by the next poll (audit F2020).
    /// `generation` is the call's ([`AdapterCall::generation`]): a failure that comes back after the adapter restarted, or after
    /// another turn began, changes nothing.
    pub fn adapter_send_failed(&mut self, id: &AgentId, generation: u64) {
        if let Some(e) = self.adapters.get_mut(id) {
            // ADR-0190 Amendment E: a notice that failed or got no answer began nothing that is known.
            e.rich.wake = e.rich.wake.filter(|(turn, _)| *turn != generation);
            if let (_, Some(next)) = e.rich.send_result(false, generation, Instant::now()) {
                e.rich.due = Some(next);
                if let Some(w) = &self.supervise_wake {
                    w.notify();
                }
            }
        }
    }

    /// ADR-0090: ends an adapter agent's current turn (the adapter's `session/cancel`); the agent and its process live on. Only an
    /// adapter that declared `cancel` has this; a terminal agent has no turn to cancel. Run the call outside the lock, then
    /// [`adapter_turn_cancelled`](Self::adapter_turn_cancelled).
    ///
    /// With `drop_queue` the second value names what waits now, which is what the person throws away: none of it goes out until
    /// [`adapter_turn_cancelled`](Self::adapter_turn_cancelled) or [`adapter_cancel_failed`](Self::adapter_cancel_failed) is told, one of
    /// which every caller does (t-17692).
    pub fn prepare_cancel_turn(
        &mut self,
        id: &AgentId,
        drop_queue: bool,
    ) -> Result<(AdapterCall, Vec<u64>), SupervisorError> {
        const CAPABILITY: &str = "agent.cancel_turn";
        let Some(e) = self.adapters.get_mut(id) else {
            return Err(if self.agents.contains_key(id) {
                SupervisorError::OptionUnsupported(CAPABILITY)
            } else {
                SupervisorError::NotFound(id.clone())
            });
        };
        if !e.running {
            return Err(SupervisorError::NotFound(id.clone()));
        }
        if !e.capabilities.iter().any(|c| c == "cancel") {
            return Err(SupervisorError::OptionUnsupported(CAPABILITY));
        }
        // t-15494: from here on the turn's end may be the cancel's, and that can be reported before the cancel's own answer is.
        e.rich.images.clear();
        let waiting = if drop_queue { e.waiting() } else { Vec::new() };
        let call = self.call_of(id, CallOp::Cancel)?;
        if let Some(e) = self.adapters.get_mut(id) {
            for tag in &waiting {
                *e.dropping.entry(*tag).or_default() += 1;
            }
        }
        Ok((call, waiting))
    }

    /// t-17692: the cancel was not made or failed, so nothing is thrown away: `waiting` ([`Self::prepare_cancel_turn`]) may go again.
    pub fn adapter_cancel_failed(&mut self, id: &AgentId, waiting: &[u64]) {
        if let Some(e) = self.adapters.get_mut(id) {
            e.drop_over(waiting);
        }
    }

    /// ADR-0155 slice 2 (t-2128 S4): takes a prompt that waits behind `id`'s turn out of its queue (a leader's give whose grant ended),
    /// or one whose turn has come and that is not sent yet (it settles, is held by [`Self::hold_prompts`] or is due; the next one waiting
    /// follows). `false` when it no longer waits: then it reached the agent and stays.
    pub fn adapter_unqueue(&mut self, id: &AgentId, tag: u64) -> bool {
        let Some(e) = self.adapters.get_mut(id) else {
            return false;
        };
        e.unqueue(tag, Instant::now())
    }

    /// t-15678: whether the prompt with `tag` has its turn and goes out with the next tick. Not one a cancel on its way holds (t-17692).
    pub(crate) fn adapter_sends_next(&self, id: &AgentId, tag: u64) -> bool {
        self.adapters
            .get(id)
            .is_some_and(|e| e.has_its_turn(tag) && !e.dropping.contains_key(&tag))
    }

    /// A hold names a live prompt only until it has left the queue. Dispatch bookkeeping can
    /// outlive it, so a tag alone cannot prove that the adapter has not taken it.
    pub(crate) fn adapter_still_waits(&self, id: &AgentId, tag: u64) -> bool {
        self.adapters
            .get(id)
            .is_some_and(|e| e.has_its_turn(tag) || e.rich.queue.iter().any(|q| q.tag == tag))
    }

    /// A failed cancel must not let a prompt with a restored record go unchecked.
    pub(crate) fn hold_for_cancel(&mut self, id: &AgentId, tag: u64) {
        self.held_prompts.insert((id.clone(), tag));
    }

    /// t-15678: the queued prompts, by agent and tag, that are not sent while they are named here; each stays where it waits, and what
    /// waits behind it stays behind it. Every call replaces the last one's.
    pub(crate) fn hold_prompts(&mut self, these: std::collections::BTreeSet<(AgentId, u64)>) {
        self.held_prompts = these;
    }

    /// t-15677: whether a prompt sent to structured agent `id` now would begin its turn at once: no turn runs and none waits.
    pub(crate) fn adapter_free(&self, id: &AgentId) -> bool {
        self.adapters
            .get(id)
            .is_some_and(|e| e.rich.turn == super::Turn::Idle && self.adapter_queue(id) == 0)
    }

    /// How many prompts wait for a structured agent's turn.
    pub fn adapter_queue(&self, id: &AgentId) -> usize {
        self.adapters.get(id).map_or(0, |e| {
            e.rich.queue.len() + usize::from(e.rich.due.is_some())
        })
    }

    /// ADR-0090: the adapter took the cancel. The prompts named in `waiting` ([`Self::prepare_cancel_turn`]) that wait still are thrown away
    /// and their tags returned, whatever turn it is by now (t-17692); the others are kept and sent in order as the turns end. The turn is
    /// read as over after [`CANCEL_GRACE`] if the adapter does not say so.
    ///
    /// `generation` is the cancel call's ([`AdapterCall::generation`]): one that comes back after the adapter restarted, or after
    /// the turn it was for ended and another began, sets no clock on the newer turn.
    pub fn adapter_turn_cancelled(
        &mut self,
        id: &AgentId,
        generation: u64,
        waiting: &[u64],
    ) -> Vec<u64> {
        let now = Instant::now();
        self.adapters
            .get_mut(id)
            .map(|e| {
                let current = generation == e.rich.generation;
                let mut dropped = Vec::new();
                e.rich.cancelled(generation, now);
                // P2-16: a prompt held for its settle (TURN_SETTLE) is the turn this cancel stops, and nothing of it reached the adapter:
                // it never goes, and the next waiting prompt (if any) becomes the turn instead of leaving the queue stranded on Idle.
                if current {
                    if let Some((next, _)) = e.settling.take() {
                        dropped.push(next.0.tag);
                        if let Some(after) = e.rich.finish(now) {
                            e.settling = Some((after, now + TURN_SETTLE));
                        }
                    }
                }
                e.drop_over(waiting);
                for tag in waiting {
                    if e.unqueue(*tag, now) {
                        dropped.push(*tag);
                    }
                }
                dropped
            })
            .unwrap_or_default()
    }

    /// ADR-0090: sets one of the config options an adapter agent reported (the reasoning effort is one). The id and the value are
    /// checked against the last report. Whether the choice makes the agent act without asking is the node's own judgement
    /// (`perm`, on top of what the adapter said); one that does is refused by the owner's `skip_permissions` policy
    /// (`agent.option_forbidden`) and otherwise NOT applied: it becomes an approval the owner signs ([`Prepared::Ask`], ADR-0090
    /// Amendment A), whatever the window or the hub said. A change to the value that keeps protection (turning an `auto_approve`
    /// off) is never asked about. The call is made by [`AdapterCall::run`] after the lock is let go.
    pub fn prepare_set_config(
        &self,
        id: &AgentId,
        config_id: &str,
        value: &str,
    ) -> Result<Prepared, SupervisorError> {
        const CAPABILITY: &str = "agent.set_config";
        let Some(e) = self.adapters.get(id) else {
            return Err(if self.agents.contains_key(id) {
                SupervisorError::OptionUnsupported(CAPABILITY)
            } else {
                SupervisorError::NotFound(id.clone())
            });
        };
        if !e.running {
            return Err(SupervisorError::NotFound(id.clone()));
        }
        if !e.capabilities.iter().any(|c| c == "config") {
            return Err(SupervisorError::OptionUnsupported(CAPABILITY));
        }
        let Some(option) = e
            .rich
            .config
            .iter()
            .find(|o| !config_id.is_empty() && o.id == config_id)
        else {
            return Err(SupervisorError::ConfigUnknown(config_id.to_string()));
        };
        let (skips, value_name) = if option.boolean {
            let on = match value {
                "true" => true,
                "false" => false,
                _ => return Err(SupervisorError::ConfigUnknown(value.to_string())),
            };
            let skips = perm::boolean_value_skips(
                Category::from_acp(Some(option.category.as_str())),
                (&option.id, &option.name),
                &option.description,
                option.skips_permissions,
                on,
            );
            (skips, String::new())
        } else {
            let Some(choice) = option
                .choices
                .iter()
                .find(|c| !value.is_empty() && c.id == value)
            else {
                return Err(SupervisorError::ConfigUnknown(value.to_string()));
            };
            (choice.skips_permissions, choice.name.clone())
        };
        if skips {
            return self.skip_ask(
                e,
                SkipKind::Config,
                (config_id, &option.name),
                (value, &value_name),
            );
        }
        self.call_of(
            id,
            CallOp::SetConfig {
                id: config_id.to_string(),
                value: value.to_string(),
            },
        )
        .map(Prepared::Call)
    }

    /// ADR-0090 Amendment A: the choice skips permissions. Under a policy that does not allow it the answer is the refusal of the policy
    /// (`agent.option_forbidden`, nothing is asked); under one that does, the node does not apply it and does not refuse it: it
    /// describes it for the owner's approval ([`Prepared::Ask`]), with the agent, folder, option and value as the node knows them.
    /// The policy reads the agent's own launch ([`policy_refusal`], #1009): an agent the holder runs is never confined, also under a
    /// node that confines now, and one with nothing recorded fails closed.
    pub(super) fn skip_ask(
        &self,
        e: &AdapterEntry,
        kind: SkipKind,
        option: (&str, &str),
        value: (&str, &str),
    ) -> Result<Prepared, SupervisorError> {
        let (option_id, option_name) = option;
        let (value_id, value_name) = value;
        // A mode's id is the value, as before; a config option's is its own.
        let refused = match kind {
            SkipKind::Mode => value_id,
            SkipKind::Config => option_id,
        };
        if let Some(policy) = policy_refusal(e.skip_policy(self.skip_permissions), e.confinement) {
            return Err(SupervisorError::OptionForbidden(
                e.agent.kind.clone(),
                refused.to_string(),
                policy,
            ));
        }
        Ok(Prepared::Ask(SkipAsk {
            agent: e.agent.id.clone(),
            agent_kind: e.agent.kind.clone(),
            folder: e
                .folder
                .as_deref()
                .unwrap_or(&e.worktree)
                .to_string_lossy()
                .into_owned(),
            kind,
            option_id: option_id.to_string(),
            option_name: option_name.to_string(),
            value: value_id.to_string(),
            value_name: value_name.to_string(),
            epoch: e.rich.epoch,
        }))
    }

    /// ADR-0090 Amendment A: applies a switch the owner approved, exactly as the node rendered it (`ask` is the node's own record, never
    /// anything the decision carried). Everything that could have changed while the card waited is checked again: the agent still runs
    /// in the run the card named, the agent still offers that option and value, and the policy still allows it. The call is made by
    /// [`AdapterCall::run`] after the lock is let go.
    pub fn prepare_skip_apply(&self, ask: &SkipAsk) -> Result<AdapterCall, SupervisorError> {
        let id = &ask.agent;
        let Some(e) = self.adapters.get(id) else {
            return Err(SupervisorError::NotFound(id.clone()));
        };
        if !e.running || e.rich.epoch != ask.epoch {
            return Err(SupervisorError::NotFound(id.clone()));
        }
        // The policy by the agent's launch as it is now (#1009): a card raised for a run that was confined is not applied to one that
        // is not (a replaced run has another epoch and is refused above).
        if let Some(policy) = policy_refusal(e.skip_policy(self.skip_permissions), e.confinement) {
            return Err(SupervisorError::OptionForbidden(
                e.agent.kind.clone(),
                // The id `skip_ask` names (#1033): a mode's is the value, a config option's its own.
                match ask.kind {
                    SkipKind::Mode => ask.value.clone(),
                    SkipKind::Config => ask.option_id.clone(),
                },
                policy,
            ));
        }
        match ask.kind {
            SkipKind::Mode => {
                if !e
                    .capabilities
                    .iter()
                    .any(|c| c == OptionKind::Mode.capability())
                {
                    return Err(SupervisorError::OptionUnsupported("agent.set_mode"));
                }
                if !e.options.modes.iter().any(|o| o.id == ask.value) {
                    return Err(SupervisorError::OptionUnknown("mode"));
                }
                self.call_of(
                    id,
                    CallOp::SetOption {
                        kind: OptionKind::Mode,
                        value: ask.value.clone(),
                    },
                )
            }
            SkipKind::Config => {
                if !e.capabilities.iter().any(|c| c == "config") {
                    return Err(SupervisorError::OptionUnsupported("agent.set_config"));
                }
                let offered = e.rich.config.iter().any(|o| {
                    o.id == ask.option_id
                        && if o.boolean {
                            ask.value == "true" || ask.value == "false"
                        } else {
                            o.choices.iter().any(|c| c.id == ask.value)
                        }
                });
                if !offered {
                    return Err(SupervisorError::ConfigUnknown(ask.option_id.clone()));
                }
                self.call_of(
                    id,
                    CallOp::SetConfig {
                        id: ask.option_id.clone(),
                        value: ask.value.clone(),
                    },
                )
            }
        }
    }

    /// ADR-0090 Amendment A: the ids of the select config options of category `mode` an adapter agent reported. An agent that gives its
    /// mode as such an option (ACP config options: the bridge builds the mode list from it and sets a mode through it) has ONE setting
    /// behind `AgentSetMode` and `AgentSetConfig` of that id, so a switch through either settles the waiting cards of both (F1322).
    pub fn mode_config_ids(&self, id: &AgentId) -> Vec<String> {
        self.adapters
            .get(id)
            .map(|e| {
                e.rich
                    .config
                    .iter()
                    .filter(|o| !o.boolean && o.category == "mode")
                    .map(|o| o.id.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// [`prepare_set_config`](Self::prepare_set_config) and run, under the caller's lock (tests).
    ///
    /// `Ok(Some(ask))`: the choice skips permissions and waits for the owner's approval; nothing was applied.
    pub fn adapter_set_config(
        &self,
        id: &AgentId,
        config_id: &str,
        value: &str,
    ) -> Result<Option<SkipAsk>, SupervisorError> {
        match self.prepare_set_config(id, config_id, value)? {
            Prepared::Call(call) => call.run().map(|()| None),
            Prepared::Ask(ask) => Ok(Some(ask)),
        }
    }

    /// ADR-0058: switches an adapter agent to one of the modes or models it reported. Only the user's own command reaches this (an
    /// agent has no mesh tool for it); a terminal agent, an adapter that did not declare the switch, and an id the agent did not offer
    /// are refused before the adapter hears of it. A mode that skips permissions is refused as a config option is (see
    /// [`prepare_set_config`](Self::prepare_set_config)). The call is made by [`AdapterCall::run`] after the lock is let go.
    pub fn prepare_set_option(
        &self,
        id: &AgentId,
        kind: OptionKind,
        value: &str,
    ) -> Result<Prepared, SupervisorError> {
        let (capability, field) = match kind {
            OptionKind::Mode => ("agent.set_mode", "mode"),
            OptionKind::Model => ("agent.set_model", "model"),
        };
        let Some(e) = self.adapters.get(id) else {
            return Err(if self.agents.contains_key(id) {
                SupervisorError::OptionUnsupported(capability)
            } else {
                SupervisorError::NotFound(id.clone())
            });
        };
        // A stopped agent keeps the modes it last reported, but it has no session to switch: nothing is applied or asked about for
        // it (F1320: a mode that skips would otherwise raise a card for an agent that ended).
        if !e.running {
            return Err(SupervisorError::NotFound(id.clone()));
        }
        if !e.capabilities.iter().any(|c| c == kind.capability()) {
            return Err(SupervisorError::OptionUnsupported(capability));
        }
        let offered = match kind {
            OptionKind::Mode => &e.options.modes,
            OptionKind::Model => &e.options.models,
        };
        let Some(chosen) = offered.iter().find(|o| !value.is_empty() && o.id == value) else {
            return Err(SupervisorError::OptionUnknown(field));
        };
        // A mode that makes the agent act without asking is a launch option's twin (ADR-0059): the owner's `skip_permissions` policy
        // decides it here, on the node, whatever the window or the hub said, and it needs the user's confirmation too.
        if chosen.skips_permissions {
            // ADR-0090 Amendment A: a mode is asked about (the owner's signed approval applies it); a model that skips stays refused.
            if kind == OptionKind::Mode {
                return self.skip_ask(e, SkipKind::Mode, ("mode", ""), (&chosen.id, &chosen.name));
            }
            return Err(self.skip_refusal(e, &chosen.id));
        }
        self.call_of(
            id,
            CallOp::SetOption {
                kind,
                value: value.to_string(),
            },
        )
        .map(Prepared::Call)
    }

    /// [`prepare_set_option`](Self::prepare_set_option) and run, under the caller's lock (tests).
    ///
    /// `Ok(Some(ask))`: the mode skips permissions and waits for the owner's approval; nothing was applied.
    pub fn adapter_set_option(
        &self,
        id: &AgentId,
        kind: OptionKind,
        value: &str,
    ) -> Result<Option<SkipAsk>, SupervisorError> {
        match self.prepare_set_option(id, kind, value)? {
            Prepared::Call(call) => call.run().map(|()| None),
            Prepared::Ask(ask) => Ok(Some(ask)),
        }
    }

    /// Delivers a decision the node has already verified (ADR-0020) to the adapter that asked: the call to make after the lock is
    /// let go.
    pub fn prepare_resolve_approval(
        &self,
        id: &AgentId,
        approval_id: &str,
        approved: bool,
    ) -> Result<AdapterCall, SupervisorError> {
        self.prepare_resolve_approval_scoped(id, approval_id, approved, false)
    }

    /// ADR-0101: [`prepare_resolve_approval`](Self::prepare_resolve_approval) with the scope the person signed (`always`). An adapter
    /// that declared `approval_scopes` is told ONCE or ALWAYS; any other is told nothing new and is never sent ALWAYS (refused here,
    /// although the node never offers it one).
    pub fn prepare_resolve_approval_scoped(
        &self,
        id: &AgentId,
        approval_id: &str,
        approved: bool,
        always: bool,
    ) -> Result<AdapterCall, SupervisorError> {
        use agora_protocol::v1::ApprovalScope;
        let strict = self.adapter_of(id)?.strict_scopes();
        let scope = match (strict, always) {
            (true, true) => Some(ApprovalScope::Always),
            (true, false) => Some(ApprovalScope::Once),
            (false, false) => None,
            (false, true) => return Err(SupervisorError::NotFound(id.clone())),
        };
        self.call_of(
            id,
            CallOp::Resolve {
                approval: approval_id.to_string(),
                approved,
                scope,
            },
        )
    }

    /// ADR-0101: whether "always" may be offered for (and given to) this agent now: the node's `skip_permissions` policy (`forbid`
    /// never, `confined_only` only for an agent whose process was launched confined, [`always_by_policy`]) and the kind's manifest
    /// (`[structured] allow_always = false`). Codex review of PR #1007: the agent's own launch is read ([`Confinement`]), never the
    /// node's sandbox setting, so a process the holder runs (unconfined) never counts as confined after a node that confines took it
    /// up, and a launch with nothing recorded fails closed.
    pub(super) fn always_permitted(&self, e: &AdapterEntry) -> bool {
        always_by_policy(e.skip_policy(self.skip_permissions), e.confinement)
            && self
                .kinds
                .get(&e.agent.kind)
                .and_then(|k| k.manifest.structured.as_ref())
                .is_none_or(agora_adapters::manifest::Structured::offers_always)
    }

    /// ADR-0101: how the node raises a card for this adapter agent's request: whether its adapter declared `approval_scopes`, and
    /// whether "always" may be offered (see [`always_permitted`](Self::always_permitted)). `None` for an agent without an adapter.
    pub fn approval_raise_terms(&self, id: &AgentId) -> Option<(bool, bool)> {
        let e = self.adapters.get(id)?;
        Some((e.strict_scopes(), self.always_permitted(e)))
    }

    /// ADR-0101: the policy a decision on this agent's request is checked under, when the decision arrives: the `skip_permissions`
    /// line the node read from its policy file at start (a change to the file applies from the next node start, as for every policy
    /// line) and the agent's recorded launch ([`Confinement`]). The caller binds the call it then makes to the same run
    /// ([`adapter_epoch`](Self::adapter_epoch)). A single Allow is
    /// refused (Codex review of ADR-0101) only for an agent behind an ACP bridge that did not declare `approval_scopes` (one from
    /// before ADR-0101, kept across a node update, which may answer it with a remembered option) while "always" is not permitted.
    /// ADR-0041 Amendment A: whether this agent runs behind an adapter (its prompts go through the adapter's protocol, not a terminal).
    pub fn is_adapter_agent(&self, id: &AgentId) -> bool {
        self.adapters.contains_key(id)
    }

    pub fn approval_decide(&self, id: &AgentId) -> crate::approvals::Decide {
        let Some(e) = self.adapters.get(id) else {
            return crate::approvals::Decide::default();
        };
        crate::approvals::Decide::for_adapter(
            self.always_permitted(e),
            e.strict_scopes(),
            e.behind_acp_bridge(),
        )
    }

    /// ADR-0101 (Codex review of PR #1007): the run of this adapter agent's process now (`None` for an agent without an adapter). A
    /// decision checked against the agent's launch is made only to the same run ([`AdapterCall::epoch`]).
    pub fn adapter_epoch(&self, id: &AgentId) -> Option<u64> {
        self.adapters.get(id).map(|e| e.rich.epoch)
    }

    /// ADR-0101 (Codex review of PR #1007): whether the adapter process the call of `epoch` was made to still runs as this agent. A
    /// result about the agent's process (an always answer it now holds) is recorded only while this holds, under the supervisor's
    /// lock, so it is ordered before any replacement: a restart, resume, exit or stop begins another run, and the late result of a
    /// former process never marks its replacement.
    pub fn runs(&self, id: &AgentId, epoch: u64) -> bool {
        self.adapters
            .get(id)
            .is_some_and(|e| e.running && e.rich.epoch == epoch)
    }

    /// The launch recorded for this adapter agent's process (ADR-0101), `None` for an agent without an adapter.
    pub fn confinement(&self, id: &AgentId) -> Option<Confinement> {
        self.adapters.get(id).map(|e| e.confinement)
    }

    /// [`prepare_resolve_approval`](Self::prepare_resolve_approval) and run, under the caller's lock (tests).
    pub fn adapter_resolve_approval(
        &self,
        id: &AgentId,
        approval_id: &str,
        approved: bool,
    ) -> Result<(), SupervisorError> {
        self.prepare_resolve_approval(id, approval_id, approved)?
            .run()
    }

    /// ADR-0060: an agent's first launch. A kind whose manifest has `[session] id_args` gets a session id the node chooses (a random
    /// v4 UUID), returned so the caller reports it before anything else of the agent; restarts and resumes use `[resume]` with it.
    #[allow(clippy::too_many_arguments)] // each is one part of the launch
    pub(super) fn first_launch(
        &self,
        id: &AgentId,
        project: &str,
        kind: &str,
        argv: &[String],
        worktree: &Path,
        extras: &Extras,
        folder: Option<&agora_platform::HeldFolder>,
    ) -> Result<(TerminalHandle, Option<String>), SupervisorError> {
        let (plan, session) = self.plan_first_launch(id, project, kind, argv, worktree, extras)?;
        Ok((plan.spawn(folder)?, session))
    }

    /// t-6088 B: [`Self::first_launch`] judged and prepared under the lock, its process started by [`SpawnPlan::spawn`].
    #[allow(clippy::too_many_arguments)] // each is one part of the launch
    pub(super) fn plan_first_launch(
        &self,
        id: &AgentId,
        project: &str,
        kind: &str,
        argv: &[String],
        worktree: &Path,
        extras: &Extras,
    ) -> Result<(SpawnPlan, Option<String>), SupervisorError> {
        let id_args = self
            .kinds
            .get(kind)
            .and_then(|k| k.manifest.session.as_ref())
            .map(|s| s.id_args.clone())
            .unwrap_or_default();
        if id_args.is_empty() {
            return Ok((
                self.plan_terminal(id, project, kind, argv, worktree, extras)?
                    .stamped(),
                None,
            ));
        }
        let session = new_session_id().map_err(|e| SupervisorError::Spawn(e.to_string()))?;
        let mut argv = argv.to_vec();
        argv.extend(id_args.iter().map(|a| a.replace("{session_id}", &session)));
        Ok((
            self.plan_terminal(id, project, kind, &argv, worktree, extras)?
                .stamped(),
            Some(session),
        ))
    }

    /// A terminal agent's own session id, as chosen at its launch or reported (ADR-0060). `None` for an adapter agent: what it holds
    /// right after its start is the adapter's session, not the agent's own, which its adapter reports itself (`session/reported`).
    pub fn session_of(&self, id: &AgentId) -> Option<String> {
        self.agents.get(id).and_then(|e| e.agent.session.clone())
    }

    /// An adapter agent's own session id once its adapter reported it (`session/reported`); `None` before, and for a terminal agent
    /// ([`Self::session_of`]).
    pub fn reported_session_of(&self, id: &AgentId) -> Option<String> {
        self.adapters.get(id).and_then(|e| e.agent.session.clone())
    }

    /// Every session id the node's agents have (ADR-0060): a session file naming one of these is never another agent's.
    pub fn known_sessions(&self) -> std::collections::HashSet<String> {
        self.agents
            .values()
            .map(|e| &e.agent)
            .chain(self.adapters.values().map(|e| &e.agent))
            .filter_map(|a| a.session.clone())
            .collect()
    }

    /// Terminal agents that run without a known session id and whose kind says which file names it (`[session.file]`, ADR-0060).
    pub fn session_file_targets(&self) -> Vec<crate::session_files::Target> {
        self.agents
            .iter()
            .filter(|(_, e)| e.agent.session.is_none())
            .filter_map(|(id, e)| {
                let terminal = e.terminal.as_ref()?;
                let (launch, started) = (terminal.launch(), terminal.started());
                let manifest = &self.kinds.get(&e.agent.kind)?.manifest;
                let mut spec = manifest.session.as_ref()?.file.clone()?;
                // ADR-0134 (t-6641): a run in an account folder writes its session there.
                spec.glob =
                    manifest.run_glob(&spec.glob, self.run_account_dir(id).ok()?.as_deref());
                Some(crate::session_files::Target {
                    agent: id.clone(),
                    launch,
                    started,
                    kind: e.agent.kind.clone(),
                    folder: e.worktree.clone(),
                    spec,
                })
            })
            .collect()
    }

    /// Starts a terminal agent's process, in `folder` when it is given (F1012): `worktree` is that folder's path.
    #[allow(clippy::too_many_arguments)] // each is one part of the launch
    pub(super) fn launch_in(
        &self,
        id: &AgentId,
        project: &str,
        kind: &str,
        argv: &[String],
        worktree: &std::path::Path,
        extras: &Extras,
        folder: Option<&agora_platform::HeldFolder>,
    ) -> Result<TerminalHandle, SupervisorError> {
        // #925: the time is taken right before the spawn, so a file written after it may be this process's and one written before
        // never is.
        self.plan_terminal(id, project, kind, argv, worktree, extras)?
            .stamped()
            .spawn(folder)
    }
}

/// t-6571: how long after an adapter's output ended, its restart budget spent and its status not known, its status is looked at once more
/// before the node gives up on it.
const LATE_STATUS_LOOK: Duration = Duration::from_secs(1);

/// t-6430: an adapter's process status that is its session's own end: status 0, no signal (the adapter protocol: Agora does not
/// restart it).
fn clean_end(status: &agora_platform::ExitStatus) -> bool {
    status.code == Some(0) && status.signal.is_none()
}

/// t-6430: `e`'s agent ended by itself (its adapter's process ended with `status` 0): finished, as a terminal agent whose process
/// ends with 0 is ([`SupervisorEvent::Exited`]; the node records the end as the run's own and the mesh may keep it dormant), never
/// restarted. What its process held goes as at a restart: no restart is pending, the launch's Git file goes, and the ended process is
/// let go (a held one is collected from the holder).
fn finish_adapter(
    id: &AgentId,
    e: &mut AdapterEntry,
    status: agora_platform::ExitStatus,
    events: &mut Vec<SupervisorEvent>,
) {
    e.restart_at = None;
    e.git_config = None;
    e.adapter = None;
    apply_state(
        &mut e.agent,
        &mut e.state_reported,
        AgentState::Done,
        Origin::Node,
        events,
    );
    events.push(SupervisorEvent::Exited {
        agent: id.clone(),
        status,
    });
}
