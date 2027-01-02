//! Hook reports, and what the supervisor answers about its agents: pids, detection, lists, usage and kinds.

use super::*;

/// ADR-0158: what a connection on an agent's mesh socket is judged by ([`Supervisor::mesh_root`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MeshRoot {
    /// No agent of this supervisor's has the endpoint: any process is served (ADR-0158 point 2).
    Any,
    /// The agent's own process: only it, or a process below it, is served.
    Process(u32),
    /// An agent held here whose process is not there just now: not judged until it is.
    NotNow,
    /// t-15569: an adapter agent whose session is being opened by this process: it, or a process below it, may shake hands only.
    Starting(agora_platform::ProcessIdentity),
}

/// t-6088 B: how long [`Supervisor::shutdown`] waits for a start spawning its process without the lock (a spawn through the holder,
/// its link's two tries included, takes well under it).
pub(super) const SPAWN_WAIT: Duration = Duration::from_secs(5);

impl Supervisor {
    /// A state the agent itself reported (hook, ACP, adapter). Outranks screen detection.
    pub fn report_state(
        &mut self,
        id: &AgentId,
        state: AgentState,
    ) -> Result<Vec<SupervisorEvent>, SupervisorError> {
        let entry = self
            .agents
            .get_mut(id)
            .ok_or_else(|| SupervisorError::NotFound(id.clone()))?;
        let mut events = Vec::new();
        set_state(entry, state, Origin::Agent, &mut events);
        if !events.is_empty() {
            if let Some(w) = &self.supervise_wake {
                w.notify();
            }
        }
        Ok(events)
    }

    /// ADR-0118: the report token the agent's current process was given (its `AGORA_REPORT_TOKEN`), if any. For tests and diagnostics
    /// on this node; it is never sent to the hub or written anywhere.
    pub fn report_token(&self, id: &AgentId) -> Option<String> {
        self.agents
            .get(id)?
            .terminal
            .as_ref()?
            .report_token()
            .map(str::to_string)
    }

    /// ADR-0200 layer 1: the binding of the permission hook entry the node installed with the agent's hooks file, if its kind has one.
    /// For the writer's tests and diagnostics on this node; it is no secret, and never sent to the hub.
    pub fn ask_binding(&self, id: &AgentId) -> Option<String> {
        self.agents.get(id)?.extras.ask_binding.clone()
    }

    /// ADR-0200 layer 1: whether a hook report of `event` from `id` ends its open permission question: its kind's manifest marks the
    /// event `ask = "end"` (Claude Code's `PostToolUse` and `Stop`). Never for a run in host mode, which reports by the host's table.
    pub fn ask_ends_on(&self, id: &AgentId, event: &str) -> bool {
        let Some(e) = self.agents.get(id) else {
            return false;
        };
        if e.terminal
            .as_ref()
            .is_some_and(|t| t.host_protocol().is_some())
        {
            return false;
        }
        self.kinds
            .get(&e.agent.kind)
            .and_then(|k| k.manifest.hooks.as_ref())
            .and_then(|h| h.ask_of(event))
            == Some(agora_adapters::manifest::HookAsk::End)
    }

    /// ADR-0200 layer 1: whether `id`'s permission question may go to the window (`agora/request_permission`), by the rules of its
    /// reports (ADR-0118: a terminal agent of a kind with a `permission` hook event, self reports on, the run's token) and the binding
    /// the node wrote into that hook entry for this launch (compared as the token is), a tool named by a plain word, the session rule
    /// of decision 6 (only the agent's own conversation; a question never sets the agent's session), then at most [`ASK_RATE`] in
    /// each [`ASK_WINDOW`] of the run. `Err` is the stable reason of `agent.ask_refused`. The caller checks the process (T80) first.
    pub fn ask_check(
        &mut self,
        id: &AgentId,
        token: &str,
        binding: &str,
        tool: &str,
        session: Option<&str>,
        now: Instant,
    ) -> Result<AskTerms, &'static str> {
        if self.adapters.contains_key(id) {
            return Err("not_terminal");
        }
        if self.self_report_off {
            return Err("disabled");
        }
        let others = session
            .map(|_| {
                self.agents
                    .iter()
                    .filter(|(other, _)| *other != id)
                    .filter_map(|(_, e)| e.agent.session.clone())
                    .collect::<std::collections::HashSet<String>>()
            })
            .unwrap_or_default();
        let entry = self.agents.get_mut(id).ok_or("token")?;
        let manifest = self.kinds.get(&entry.agent.kind).map(|k| &k.manifest);
        let ask_max_s = manifest
            .and_then(|m| m.hooks.as_ref())
            .and_then(agora_adapters::manifest::HooksSpec::permission_ask)
            .map(|(_, secs)| secs)
            .ok_or("disabled")?;
        let node_chooses = manifest
            .and_then(|m| m.session.as_ref())
            .is_some_and(|s| !s.id_args.is_empty());
        let term = entry.terminal.as_ref().ok_or("token")?;
        // A run in host mode reports by the host's own table and has no hooks file.
        if term.host_protocol().is_some() {
            return Err("disabled");
        }
        let expected = term.report_token().ok_or("disabled")?;
        if !same_token(expected, token) {
            return Err("token");
        }
        let installed = entry.extras.ask_binding.as_deref().ok_or("disabled")?;
        if !same_token(installed, binding) {
            return Err("binding");
        }
        if !crate::hook_ask::tool_word(tool) {
            return Err("tool");
        }
        if let Some(sid) = session {
            let own = crate::session_files::argv_safe(sid)
                && match entry.agent.session.as_deref() {
                    Some(held) => held == sid,
                    None => !node_chooses && !others.contains(sid),
                };
            if !own {
                return Err("session");
            }
        }
        let launch = term.launch();
        let run = &mut entry.report_run;
        if run.launch != Some(launch) {
            *run = ReportRun {
                launch: Some(launch),
                ..ReportRun::default()
            };
        }
        match run.ask_window {
            Some((at, n)) if now.saturating_duration_since(at) < ASK_WINDOW => {
                if n >= ASK_RATE {
                    return Err("rate");
                }
                run.ask_window = Some((at, n + 1));
            }
            _ => run.ask_window = Some((now, 1)),
        }
        Ok(AskTerms { ask_max_s })
    }

    /// ADR-0190 Amendment C decision 4: whether a version 3 host's approval prompt from `id` may raise a card now: the run speaks
    /// version 3 (`disabled` otherwise), then at most [`ASK_RATE`] in each [`ASK_WINDOW`] of the run (`rate`), counted with the run's
    /// permission questions. `Ok` says whether "Allow for this session" may be offered ([`Self::host_session_permitted`]). The
    /// report that carried it was taken first (its process, token and session).
    pub fn host_ask_check(&mut self, id: &AgentId, now: Instant) -> Result<bool, &'static str> {
        if self.host_protocol(id) != Some(crate::host_probe::HOST_PROTOCOL_ANSWERS) {
            return Err("disabled");
        }
        let session = self.host_session_permitted();
        let entry = self.agents.get_mut(id).ok_or("disabled")?;
        let launch = entry.terminal.as_ref().ok_or("disabled")?.launch();
        let run = &mut entry.report_run;
        if run.launch != Some(launch) {
            *run = ReportRun {
                launch: Some(launch),
                ..ReportRun::default()
            };
        }
        match run.ask_window {
            Some((at, n)) if now.saturating_duration_since(at) < ASK_WINDOW => {
                if n >= ASK_RATE {
                    return Err("rate");
                }
                run.ask_window = Some((at, n + 1));
            }
            _ => run.ask_window = Some((now, 1)),
        }
        Ok(session)
    }

    /// ADR-0190 Amendment C decision 5 and ADR-0200 "Allow always" (c): whether the node's `skip_permissions` policy lets a host's
    /// "Allow for this session" be offered and taken, checked when the card is raised and again when the decision arrives. A terminal
    /// host's confinement is not recorded for this check, so it counts as not confined: `allow` permits it, `confined_only` and
    /// `forbid` do not (fail closed).
    pub fn host_session_permitted(&self) -> bool {
        always_by_policy(self.skip_permissions, Confinement::Unknown)
    }

    /// Tests: marks `id`'s current process as started in host mode speaking `protocol` (a real version 3 launch needs a probe). Its
    /// one caller is in the daemon's Unix-only hook tests, so it is Unix-only too (a dead-code error on Windows otherwise).
    #[cfg(all(test, unix))]
    pub(crate) fn set_host_protocol_for_test(&mut self, id: &AgentId, protocol: Option<u32>) {
        if let Some(entry) = self.agents.get_mut(id) {
            if let Some(terminal) = entry.terminal.take() {
                entry.terminal = Some(
                    terminal
                        .with_host_protocol(protocol)
                        .with_run_tokens(Some("t".repeat(64)), None),
                );
            }
        }
    }

    /// Only this exact run of a known terminal of a known non-host kind, or of a structured agent (t-19509): an adapter's run is never
    /// in host mode ([`Self::host_protocol`]), so nothing is ever written to its connection unasked.
    /// The launch (spawn_plan) or take-up (taken_up_mode) fixes the terminal's
    /// host protocol. A later probe cannot enable it on a running terminal.
    pub(crate) fn plain_mesh_run(&self, id: &AgentId, run: [u8; 16]) -> bool {
        let structured = self.adapters.get(id);
        if structured.is_some_and(|entry| entry.running && entry.run_id == Some(run)) {
            return true;
        }
        self.agents.get(id).is_some_and(|entry| {
            entry.run_id == Some(run)
                && entry.terminal.is_some()
                && self.host_protocol(id).is_none()
                && self
                    .kinds
                    .get(&entry.agent.kind)
                    .is_some_and(|k| k.manifest.host.is_none())
        })
    }

    /// ADR-0190: the host protocol version the agent's current process was started to speak, `None` when it was not started in host
    /// mode. Fixed at the launch: the wake of a run reads the mode of that run, not the probe's cache as it is by then.
    pub fn host_protocol(&self, id: &AgentId) -> Option<u32> {
        self.agents.get(id)?.terminal.as_ref()?.host_protocol()
    }

    /// ADR-0190 decision 2 (slice 3): what `event` means for `id`'s run: `None` when the run is not in host mode, `Some(None)` for a
    /// word of no meaning to the run's protocol version (a plain state report; counted, [`Self::host_unknown_events`]).
    pub fn host_report_of(
        &self,
        id: &AgentId,
        event: Option<&str>,
    ) -> Option<Option<crate::host_events::HostEvent>> {
        let protocol = self.host_protocol(id)?;
        let meaning = event.and_then(|e| crate::host_events::of(e, protocol));
        // Only a report that named an event counts: a connection's first line that is no report names none.
        if event.is_some() && meaning.is_none() {
            self.host_unknown_events
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        Some(meaning)
    }

    /// ADR-0190 decision 3 (slice 4): whether `token` is the token of `id`'s run in host mode, and that run's id (the key its wakes are
    /// kept under). `disabled`: not a run in host mode now; `token`: not this run's token.
    pub fn host_ack_check(
        &self,
        id: &AgentId,
        token: &str,
    ) -> Result<Option<[u8; 16]>, &'static str> {
        if self.host_protocol(id).is_none() {
            return Err("disabled");
        }
        let expected = self.report_token(id).ok_or("disabled")?;
        if !same_token(&expected, token) {
            return Err("token");
        }
        Ok(self.live_run_id(id))
    }

    /// ADR-0190 decision 2: how many host reports named no event this node knows, since it started (for `agora doctor`).
    pub fn host_unknown_events(&self) -> u64 {
        self.host_unknown_events
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    /// ADR-0118 T80: the process a terminal agent's reports must come from inside of: its terminal's process (the program, kept through
    /// a scope of its own or a confinement that runs it in place). `None` for an adapter or ACP agent, or one with no process here.
    pub fn report_root(&self, id: &AgentId) -> Option<u32> {
        if self.adapters.contains_key(id) {
            return None;
        }
        Some(self.agents.get(id)?.terminal.as_ref()?.pid())
    }

    /// ADR-0158: whose processes may speak as this agent on its mesh socket. A terminal agent's terminal process, as for its reports
    /// ([`report_root`](Self::report_root)); an adapter or ACP agent's adapter process (step 2: the agent and its MCP servers run below
    /// it), kept by its pid when the agent was taken up from the holder. An agent this supervisor holds with no such process just now
    /// (a terminal between runs, an adapter that ended or was stopped and waits for a restart or a resume, a kept agent before its
    /// take-up) is [`MeshRoot::NotNow`]; an endpoint for an agent it does not hold is [`MeshRoot::Any`] (ADR-0158 point 2).
    pub fn mesh_root(&self, id: &AgentId) -> MeshRoot {
        // t-6088 B: an agent whose process runs before its put-back is held, and not yet judged.
        // t-15569: an adapter that already runs is named, for the handshake alone.
        if let Some(runs) = self
            .starting_agents
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
        {
            return runs.clone().map_or(MeshRoot::NotNow, MeshRoot::Starting);
        }
        if let Some(e) = self.adapters.get(id) {
            return match &e.adapter {
                Some(adapter) if e.running => MeshRoot::Process(adapter.pid()),
                _ => MeshRoot::NotNow,
            };
        }
        match self.agents.get(id) {
            None => MeshRoot::Any,
            Some(e) => e
                .terminal
                .as_ref()
                .map_or(MeshRoot::NotNow, |t| MeshRoot::Process(t.pid())),
        }
    }

    /// ADR-0118: a terminal agent's own report of its state through its mesh socket (`agora/report_state`). `Err` is the stable reason
    /// of `agent.report_refused`: `not_terminal` (an adapter or ACP agent), `disabled` (policy off, or this process was given no token),
    /// `token`, `rate` (more than [`REPORT_RATE`] a second), `state`, `session` (another conversation's id, decision 6) or `stale` (a
    /// `seq` not above the last one taken). A report taken that changes nothing is `Ok` with no events.
    pub fn report_hook(
        &mut self,
        id: &AgentId,
        report: &HookReport<'_>,
        now: Instant,
    ) -> Result<Vec<SupervisorEvent>, &'static str> {
        self.report_hook_inner(id, report, now, None)
    }

    /// Attribute the report to the primary Claude hook and require the worktree
    /// this run opened. No paths supplied by the reporter are followed.
    pub(crate) fn session_switch_candidate(
        &self,
        id: &AgentId,
        report: &HookReport<'_>,
        peer: Option<u32>,
        cwd: &std::path::Path,
    ) -> Result<(String, std::path::PathBuf, crate::session_list::Owned), &'static str> {
        let entry = self.agents.get(id).ok_or("token")?;
        let terminal = entry.terminal.as_ref().ok_or("token")?;
        let expected = terminal.report_token().ok_or("disabled")?;
        if self.self_report_off || !same_token(expected, report.token) {
            return Err("token");
        }
        let root = terminal.pid();
        let commands = terminal
            .native_session_hooks()
            .unwrap_or(&entry.extras.session_hook_commands);
        if !peer.is_some_and(|pid| agora_platform::primary_session_hook(pid, root, commands)) {
            return Err("process");
        }
        let kind = &entry.agent.kind;
        let hook = self
            .kinds
            .get(kind)
            .and_then(|kind| kind.manifest.hooks.as_ref());
        if !hook.is_some_and(|hook| hook.format == "claude_settings_json")
            || !self
                .kinds
                .get(kind)
                .and_then(|kind| kind.manifest.session.as_ref())
                .is_some_and(|spec| !spec.id_args.is_empty())
            || entry.extras.not_held
            || !agora_platform::same_path_text(cwd, &entry.worktree)
            || !report.session.is_some_and(crate::session_files::is_uuid)
        {
            return Err("session");
        }
        if report.state != "idle" || report.seq <= entry.report_run.last_seq {
            return Err("stale");
        }
        if report
            .session
            .is_some_and(|session| self.session_held_elsewhere(id, session))
        {
            return Err("session");
        }
        let previous = entry.agent.session.clone().ok_or("session")?;
        let source = self
            .sessions_source(kind, &self.account_choice(Some(id)))
            .ok()
            .flatten()
            .filter(|source| source.spec.id_filename)
            .ok_or("session")?;
        Ok((previous, entry.worktree.clone(), source))
    }

    /// ADR-0190 Amendment F: the change of conversation `report`, a `session_start` of `id`'s run in host mode, asks for: the id held now,
    /// the agent's folder and where its kind keeps its sessions. `None` when it asks for none, or may not: only the process the node
    /// started changes it (`peer`), with the run's token, to an id no other agent holds. The caller looks for the session's folder without
    /// the supervisor and asks again before it takes the report.
    pub(crate) fn host_switch(
        &self,
        id: &AgentId,
        report: &HookReport<'_>,
        peer: Option<u32>,
    ) -> Option<HostSwitch> {
        let entry = self.agents.get(id)?;
        let terminal = entry.terminal.as_ref()?;
        terminal.host_protocol()?;
        let previous = entry.agent.session.clone()?;
        let session = report.session.filter(|s| *s != previous)?;
        let run = &entry.report_run;
        if self.self_report_off
            || !same_token(terminal.report_token()?, report.token)
            || peer != Some(terminal.pid())
            || !crate::session_files::argv_safe(session)
            || (run.launch == Some(terminal.launch()) && report.seq <= run.last_seq)
            || self.session_held_elsewhere(id, session)
        {
            return None;
        }
        let store = self
            .sessions_source(&entry.agent.kind, &self.account_choice(Some(id)))
            .ok()?;
        Some(HostSwitch {
            previous,
            folder: entry.worktree.clone(),
            store,
        })
    }

    /// t-10311: `id`, just taken up from the holder, may run under `session`, the id the node before launched it under (forked from
    /// the session the ledger holds) and ended before it recorded ([`crate::ledger::Entry::launch_fork_of_held`]). Bound to the
    /// terminal taken up: the run's own report naming it moves the held id there ([`Self::report_hook`]); a later run of the agent
    /// never takes it.
    pub fn take_launch_fork(&mut self, id: &AgentId, session: &str) {
        let Some(entry) = self.agents.get_mut(id) else {
            return;
        };
        let Some(launch) = entry.terminal.as_ref().map(TerminalHandle::launch) else {
            return;
        };
        if crate::session_files::is_uuid(session) && entry.agent.session.as_deref() != Some(session)
        {
            entry.launch_fork = Some((session.to_string(), launch));
        }
    }

    pub(super) fn session_held_elsewhere(&self, id: &AgentId, session: &str) -> bool {
        let owns =
            |known: Option<&str>| known.is_some_and(|known| known.eq_ignore_ascii_case(session));
        self.agents
            .iter()
            .any(|(other, entry)| other != id && owns(entry.agent.session.as_deref()))
            || self
                .adapters
                .values()
                .any(|entry| owns(entry.agent.session.as_deref()))
    }

    pub(crate) fn report_verified_session_switch(
        &mut self,
        id: &AgentId,
        report: &HookReport<'_>,
        now: Instant,
        previous: &str,
    ) -> Result<Vec<SupervisorEvent>, &'static str> {
        self.report_hook_inner(id, report, now, Some(previous))
    }

    fn report_hook_inner(
        &mut self,
        id: &AgentId,
        report: &HookReport<'_>,
        now: Instant,
        switch_from: Option<&str>,
    ) -> Result<Vec<SupervisorEvent>, &'static str> {
        if self.adapters.contains_key(id) {
            return Err("not_terminal");
        }
        if self.self_report_off {
            return Err("disabled");
        }
        let others = report
            .session
            .map(|_| {
                self.agents
                    .iter()
                    .filter(|(other, _)| *other != id)
                    .filter_map(|(_, e)| e.agent.session.clone())
                    .collect::<std::collections::HashSet<String>>()
            })
            .unwrap_or_default();
        let another_holds = switch_from.is_some()
            && report
                .session
                .is_some_and(|session| self.session_held_elsewhere(id, session));
        // t-10311: the id the node before launched this run under (taken up before its tick recorded it), held by no other agent.
        let launched_fork = report.session.is_some_and(|session| {
            self.agents
                .get(id)
                .and_then(|e| e.launch_fork.as_ref())
                .is_some_and(|(fork, _)| fork == session)
                && !self.session_held_elsewhere(id, session)
        });
        let entry = self.agents.get_mut(id).ok_or("token")?;
        let kind = self.kinds.get(&entry.agent.kind);
        // The token is also given for a status line reporter (ADR-0091 step 4): only a kind with `[hooks]`, or a run in host mode
        // (ADR-0190), says its state with it.
        let host = entry
            .terminal
            .as_ref()
            .is_some_and(|t| t.host_protocol().is_some());
        if !host && !kind.is_some_and(|k| k.manifest.hooks.is_some()) {
            return Err("disabled");
        }
        let node_chooses = kind
            .and_then(|k| k.manifest.session.as_ref())
            .is_some_and(|s| !s.id_args.is_empty());
        let trust = kind
            .and_then(|k| k.manifest.hooks.as_ref())
            .map(|h| h.trust_ms);
        let term = entry.terminal.as_ref().ok_or("token")?;
        let expected = term.report_token().ok_or("disabled")?;
        if !same_token(expected, report.token) {
            return Err("token");
        }
        let launch = term.launch();
        let run = &mut entry.report_run;
        if run.launch != Some(term.launch()) {
            *run = ReportRun {
                launch: Some(term.launch()),
                ..ReportRun::default()
            };
        }
        match run.window {
            Some((at, n)) if now.saturating_duration_since(at) < Duration::from_secs(1) => {
                if n >= REPORT_RATE {
                    return Err("rate");
                }
                run.window = Some((at, n + 1));
            }
            _ => run.window = Some((now, 1)),
        }
        let state = match report.state {
            "working" => AgentState::Working,
            "blocked" => AgentState::Blocked,
            "idle" => AgentState::Idle,
            "done" => AgentState::Done,
            _ => return Err("state"),
        };
        // Decision 6: only the agent's own conversation. A kind whose node chose the id takes only that id; a kind that learns it takes
        // the first one no other agent holds, and never another.
        let mut new_session = None;
        let mut fork_from = None;
        if let Some(sid) = report.session {
            let held = entry.agent.session.as_deref();
            let own = crate::session_files::argv_safe(sid)
                && match held {
                    Some(h) => h == sid,
                    None => !node_chooses && !others.contains(sid),
                };
            let switch = switch_from.is_some_and(|old| {
                held == Some(old)
                    && old != sid
                    && !another_holds
                    // ADR-0190 Amendment F: a host names its own id, whatever its form (checked by [`Self::host_switch`]).
                    && (host && crate::session_files::argv_safe(sid)
                        || node_chooses && crate::session_files::is_uuid(sid))
            });
            // t-10311: the run's own report names the id it was launched under, forked from the held one, by a node that ended before
            // it recorded the run: the held id moves there with the pair, as that node's tick would have written it. The node chose that
            // id (`[resume] fork_args`), so it needs no `[session] id_args` of its kind.
            let forked = launched_fork
                && crate::session_files::is_uuid(sid)
                && entry
                    .launch_fork
                    .as_ref()
                    .is_some_and(|(fork, at)| fork == sid && *at == launch);
            if !own && !switch && !forked {
                return Err("session");
            }
            if held.is_none() || switch || forked {
                new_session = Some(sid.to_string());
            }
            if forked {
                fork_from = held.map(str::to_string);
            }
        }
        if report.seq <= run.last_seq {
            if !run.stale_told {
                run.stale_told = true;
                // Operational log, not UI text: no token, no sequence, no session.
                crate::log_line!(
                    "report: {} refused as stale (the first of this run)",
                    id.as_str()
                );
            }
            return Err("stale");
        }
        run.last_seq = report.seq;
        let mut events = Vec::new();
        if let Some(sid) = new_session {
            if let Some(from) = fork_from {
                entry.fork = Some((sid.clone(), from));
                entry.launch_fork = None;
            }
            entry.agent.session = Some(sid);
            events.extend(session_report(&entry.agent));
        }
        if let Some(ms) = trust {
            entry.agent.set_hook_trust_ms(ms);
        }
        // ADR-0190 decision 3 (slice 4): a run in host mode is never typed into, so its own `working` report is how its first turn
        // begins: the turn ADR-0147 Amendment C waits for before the run is ever woken. It also closes the startup window
        // (ADR-0145), as an entered first prompt does ([`Self::startup_done`]); a startup prompt being typed is left as it is.
        if state == AgentState::Working
            && entry
                .terminal
                .as_ref()
                .is_some_and(|t| t.host_protocol().is_some())
        {
            entry.entered = true;
            entry.startup = None;
        }
        // t-13437: the agent just spoke, so a screen that was blank before starts its minute anew.
        entry.blank_since = None;
        set_state(entry, state, Origin::Hook, &mut events);
        if !events.is_empty() {
            if let Some(w) = &self.supervise_wake {
                w.notify();
            }
        }
        Ok(events)
    }

    /// ADR-0190 Amendment E: a report just taken from `id` ([`Self::report_hook`], under the same lock) says whether the notice typed
    /// into it began a turn. Which `event` says that a prompt was submitted is the kind's manifest's to say.
    pub fn note_wake_report(&mut self, id: &AgentId, event: Option<&str>) {
        let Some(entry) = self.agents.get_mut(id) else {
            return;
        };
        if let Some(t) = &entry.terminal {
            let prompt = event.is_some_and(|event| {
                self.kinds
                    .get(&entry.agent.kind)
                    .and_then(|k| k.manifest.hooks.as_ref())
                    .is_some_and(|h| h.is_prompt(event))
            });
            entry.wake_turn.reported(t.launch(), t.inputs(), prompt);
        }
    }

    /// ADR-0161 Amendment B: what a report just taken from `id` ([`Self::report_hook`], under the same lock) says of its tool calls. The
    /// kind's manifest says which event is before a call and which is after it; any other report (a new prompt, a question, the turn's
    /// end) ends every call, and so does any state but working. Never for a run in host mode.
    pub fn note_tool_call(
        &mut self,
        id: &AgentId,
        event: Option<&str>,
        said: crate::tool_calls::Said<'_>,
        now: Instant,
        now_ms: u64,
    ) {
        use agora_adapters::manifest::HookCall;
        let Some(entry) = self.agents.get_mut(id) else {
            return;
        };
        let part = entry
            .terminal
            .as_ref()
            .filter(|t| t.host_protocol().is_none())
            .zip(event)
            .and_then(|(t, event)| {
                let hooks = self.kinds.get(&entry.agent.kind)?.manifest.hooks.as_ref()?;
                Some((hooks.call_of(event)?, t.launch(), hooks))
            })
            .filter(|_| entry.agent.state() == AgentState::Working);
        match part {
            Some((HookCall::Start, launch, hooks)) => {
                // A kind that leaves some ends unsaid: whatever began before is over, and only a call whose end is said is named.
                if hooks.ended_tools.is_some() {
                    entry.calls.clear();
                }
                if said.tool.is_some_and(|t| hooks.says_end_of(t)) {
                    entry.calls.start(launch, said, now, now_ms);
                }
            }
            Some((HookCall::End, launch, _)) => entry.calls.end(launch, said),
            None => entry.calls.clear(),
        }
    }

    /// ADR-0161 Amendment B: each working terminal agent whose tool has run for a while: the tool, and since when (the node's clock).
    pub fn tool_lines(&self, now: Instant) -> Vec<crate::tool_calls::Line> {
        self.agents
            .iter()
            .filter(|(_, e)| e.agent.state() == AgentState::Working)
            .filter_map(|(id, e)| {
                let (tool, since_ms) = e.calls.line(e.terminal.as_ref()?.launch(), now)?;
                Some(crate::tool_calls::Line {
                    agent: id.clone(),
                    tool: tool.to_string(),
                    since_ms,
                })
            })
            .collect()
    }

    /// Called only on a verified report or initial stand refused for its session. A malformed,
    /// stale or unbound id is not evidence that the conversation changed.
    pub(crate) fn mismatched_run(
        &self,
        id: &AgentId,
        session: Option<&str>,
        seq: Option<u64>,
    ) -> Option<[u8; 16]> {
        let entry = self.agents.get(id)?;
        let current = entry.agent.session.as_deref()?;
        let reported = session?;
        if !crate::session_files::argv_safe(reported)
            || current == reported
            || seq.is_some_and(|s| s <= entry.report_run.last_seq)
        {
            return None;
        }
        self.live_run_id(id)
    }

    /// ADR-0175 decision 1 (t-6330): what the mail step of a hook's report needs of `id`: the part its kind's manifest gives the hook
    /// event `event`, its run, whether another agent started it, and when input last reached its terminal. `None` when the event has
    /// no part, the agent is not a running terminal agent of a kind given the mesh tools (it could not read what the line is about),
    /// or self reports are off.
    pub fn hook_mail_facts(&self, id: &AgentId, event: &str) -> Option<HookMailFacts> {
        if self.adapters.contains_key(id) || self.self_report_off {
            return None;
        }
        let e = self.agents.get(id)?;
        let term = e.terminal.as_ref()?;
        let manifest = &self.kinds.get(&e.agent.kind)?.manifest;
        manifest.mcp.as_ref()?;
        // ADR-0190 decision 2: a run in host mode says its mail by the host's event table, never by the kind's hooks.
        let role = match term.host_protocol() {
            Some(protocol) => crate::host_events::of(event, protocol)?.mail?,
            None => manifest.hooks.as_ref()?.mail_of(event)?,
        };
        Some(HookMailFacts {
            role,
            host: term.host_protocol().is_some(),
            run: e.run_id,
            started_by_agent: self.parents.contains_key(id),
            last_input: self.terminal_last_input(id),
        })
    }

    /// t-6331: what a stand of `id` in its `Stop` hook needs: [`Self::hook_mail_facts`] for its event, which must be a stop, and the
    /// last hook report the run's process sent (its `seq`) with whether it said the agent works. `check`, a stand's first look, takes
    /// it only with the run's own report token and, when it names one, the agent's own session, as a report is. The refusals are a
    /// report's words (`not_terminal`, `disabled`, `token`, `session`), and `event` for an event that is not a stop.
    pub fn stand_facts(
        &self,
        id: &AgentId,
        check: Option<(&str, Option<&str>)>,
        event: &str,
    ) -> Result<StandFacts, &'static str> {
        if self.adapters.contains_key(id) {
            return Err("not_terminal");
        }
        if self.self_report_off {
            return Err("disabled");
        }
        let entry = self.agents.get(id).ok_or("token")?;
        let term = entry.terminal.as_ref().ok_or("token")?;
        // ADR-0190 decision 2: a host has no stop hook to stand in; standing by is its wake.
        if term.host_protocol().is_some() {
            return Err("event");
        }
        if let Some((token, session)) = check {
            let expected = term.report_token().ok_or("disabled")?;
            if !same_token(expected, token) {
                return Err("token");
            }
            if let Some(sid) = session {
                // t-10311: a run taken up from the holder before its first report may still speak for the id the earlier node
                // launched under, as its state report does ([`Self::report_hook_inner`]); accept that id only for this launch
                // and only while no other agent holds it.
                let held = entry.agent.session.as_deref() == Some(sid);
                let forked = entry
                    .launch_fork
                    .as_ref()
                    .is_some_and(|(fork, at)| fork == sid && *at == term.launch())
                    && !self.session_held_elsewhere(id, sid);
                if !held && !forked {
                    return Err("session");
                }
            }
        }
        let mail = match self.hook_mail_facts(id, event) {
            Some(f) if f.role == crate::hook_mail::Role::Stop => f,
            _ => return Err("event"),
        };
        let run = &entry.report_run;
        let seq = if run.launch == Some(term.launch()) {
            run.last_seq
        } else {
            0
        };
        Ok(StandFacts {
            mail,
            seq,
            hook_working: entry.agent.state() == AgentState::Working
                && entry.agent.state_source() == StateSource::Hook,
        })
    }

    /// t-6331: a stand blocked `id`'s stop with its mail line: its turn goes on, so it works (as a stop its report blocks).
    pub fn stand_blocked(&mut self, id: &AgentId) -> Vec<SupervisorEvent> {
        let mut events = Vec::new();
        if let Some(entry) = self.agents.get_mut(id) {
            set_state(entry, AgentState::Working, Origin::Hook, &mut events);
        }
        events
    }

    /// ADR-0196 (B): whether `token` is the token of `id`'s run now, for an open its program asks for (`agora open-url`). `Err` is the
    /// reason of `open_url.refused`: `token` for an agent with no terminal here, no token, or another one.
    pub fn open_url_token(&self, id: &AgentId, token: &str) -> Result<(), &'static str> {
        let term = self
            .agents
            .get(id)
            .and_then(|entry| entry.terminal.as_ref())
            .ok_or("token")?;
        // Keep accepting existing reporters. No reporting check ever consults the open-only token.
        if [term.open_url_token(), term.report_token()]
            .into_iter()
            .flatten()
            .any(|expected| same_token(expected, token))
        {
            Ok(())
        } else {
            Err("token")
        }
    }

    /// ADR-0091 step 4: the plan windows a terminal agent's status line reporter said (`agora/report_quota`), judged as a state report
    /// is: `not_terminal`, `disabled` (`agents.self_report = off`, a kind without `[status_line]`, or no token for this process), `token`, `rate` (more than
    /// [`QUOTA_REPORT_RATE`] a second, counted apart from state reports). Taken ones wait, with the agent's kind as the tool (never
    /// anything the report says), for the node's tick ([`Self::take_quota_reports`]), which bounds them and sends what changed.
    pub fn report_quota(
        &mut self,
        id: &AgentId,
        token: &str,
        windows: &[agora_adapters::usage::QuotaRaw],
        now: Instant,
    ) -> Result<(), &'static str> {
        if self.adapters.contains_key(id) {
            return Err("not_terminal");
        }
        if self.self_report_off {
            return Err("disabled");
        }
        let entry = self.agents.get_mut(id).ok_or("token")?;
        // The token is also given for hooks (ADR-0118): only a kind with `[status_line]` reports plan limits with it.
        if !self
            .kinds
            .get(&entry.agent.kind)
            .is_some_and(|k| k.manifest.status_line.is_some())
        {
            return Err("disabled");
        }
        let term = entry.terminal.as_ref().ok_or("token")?;
        let expected = term.report_token().ok_or("disabled")?;
        if !same_token(expected, token) {
            return Err("token");
        }
        let run = &mut entry.report_run;
        if run.launch != Some(term.launch()) {
            *run = ReportRun {
                launch: Some(term.launch()),
                ..ReportRun::default()
            };
        }
        match run.quota_window {
            Some((at, n)) if now.saturating_duration_since(at) < Duration::from_secs(1) => {
                if n >= QUOTA_REPORT_RATE {
                    return Err("rate");
                }
                run.quota_window = Some((at, n + 1));
            }
            _ => run.quota_window = Some((now, 1)),
        }
        let kind = entry.agent.kind.clone();
        // ADR-0156 note 9: the run's launch account, pinned now.
        let account = self
            .launched_accounts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(id)
            .cloned();
        for w in windows {
            if self.quota_reports.len() >= MAX_QUOTA_REPORTS {
                self.quota_reports.remove(0);
            }
            self.quota_reports.push(QuotaReport {
                kind: kind.clone(),
                raw: *w,
                account: account.clone(),
            });
        }
        Ok(())
    }

    /// ADR-0091 step 4: the plan windows reported since the last call, with the kind of the agent that reported each and the account its
    /// run was launched with (ADR-0156 note 9).
    pub fn take_quota_reports(&mut self) -> Vec<QuotaReport> {
        std::mem::take(&mut self.quota_reports)
    }

    /// The agent's own session id, used by [`resume`](Self::resume).
    ///
    /// ADR-0060: a terminal agent's id goes on its command line at a restart (`[resume]`), so only an id
    /// [`argv_safe`](crate::session_files::argv_safe) allows is taken (`protocol.invalid_message`, `session_id`, otherwise).
    pub fn report_session(&mut self, id: &AgentId, session: &str) -> Result<(), SupervisorError> {
        if !crate::session_files::argv_safe(session) {
            return Err(SupervisorError::OptionUnknown("session_id"));
        }
        let entry = self
            .agents
            .get_mut(id)
            .ok_or_else(|| SupervisorError::NotFound(id.clone()))?;
        entry.agent.session = Some(session.to_string());
        Ok(())
    }

    /// ADR-0060: the session id found in a session file for the agent's process `launch` ([`session_files::Target`]). Set only while
    /// that process still runs and the agent has no session yet: one found for a process that has since been restarted, resumed or
    /// stopped is dropped (the file is that process's conversation, never the next one's, #925), and so is an id another agent holds
    /// now (one reported while the files were read). Returns whether it was set.
    ///
    /// [`session_files::Target`]: crate::session_files::Target
    pub fn report_found_session(
        &mut self,
        id: &AgentId,
        launch: u64,
        session: &str,
    ) -> Result<bool, SupervisorError> {
        if !crate::session_files::argv_safe(session) {
            return Err(SupervisorError::OptionUnknown("session_id"));
        }
        if !self.agents.contains_key(id) {
            return Err(SupervisorError::NotFound(id.clone()));
        }
        if self.known_sessions().contains(session) {
            return Ok(false);
        }
        let entry = self
            .agents
            .get_mut(id)
            .ok_or_else(|| SupervisorError::NotFound(id.clone()))?;
        let same = entry.terminal.as_ref().map(TerminalHandle::launch) == Some(launch);
        if !same || entry.agent.session.is_some() {
            return Ok(false);
        }
        entry.agent.session = Some(session.to_string());
        Ok(true)
    }

    pub fn terminal(&self, id: &AgentId) -> Option<&TerminalHandle> {
        self.agents.get(id)?.terminal.as_ref()
    }

    /// t-5867: this node's terminals, agents' and sign-ins', for input and size without this supervisor's lock. The same terminals as
    /// [`Self::terminal`] and [`Self::sign_in_terminal`] give: each is listed when it is kept and taken out when it is dropped.
    pub fn terminals(&self) -> std::sync::Arc<crate::terminal::Terminals> {
        std::sync::Arc::clone(&self.terminals)
    }

    /// t-5867: `t`, listed in [`Self::terminals`] as `id`'s, before it is kept as that agent's terminal.
    pub(super) fn listed(&self, id: &AgentId, mut t: TerminalHandle) -> TerminalHandle {
        t.list_in(
            &self.terminals,
            crate::terminal::TerminalKey::Agent(id.as_str().to_string()),
        );
        t
    }

    /// ADR-0050: the node stops and keeps its agents in the holder (ADR-0104 O2), which never runs a confined one: an agent confined on
    /// Windows runs in the node and ends with its process, which then takes nothing back. Its terminal is ended here instead, so the
    /// permissions it was given are taken back now and not left for the next start's recovery. Nothing is restarted; elsewhere (no
    /// confinement identity) nothing changes.
    pub fn end_confined(&mut self) {
        for e in self.agents.values_mut() {
            if e.extras.identity.is_some() && e.terminal.as_ref().is_some_and(|t| !t.is_held()) {
                e.restart_at = None;
                // Dropping the handle kills the process group and joins the actor; the confinement goes with it.
                e.terminal = None;
            }
        }
    }

    /// The node is stopping: every agent's process ends now (terminal process groups killed, adapters shut down; an agent in the holder
    /// is let go and runs on, ADR-0079), without an end
    /// recorded anywhere, so the session ledger finds them interrupted at the next start (ADR-0060). Nothing is restarted.
    pub fn shutdown(&mut self) {
        self.shut_down = true;
        // t-6088: a stop's ending that runs without the lock (an adapter's session stop and end, at most 6 s, or a terminal's) ends
        // before the node does, so no process is left behind; waited for no longer than one ending takes.
        let open_until = Instant::now() + Duration::from_secs(7);
        while self.endings.load(std::sync::atomic::Ordering::SeqCst) > 0
            && Instant::now() < open_until
        {
            std::thread::sleep(Duration::from_millis(10));
        }
        // t-6088 B: a start spawning its process without the lock finishes its spawn first (a spawn needs no lock), so its put-back,
        // which comes once this lock is let go, finds the node stopped and ends the process rather than leave it unrecorded.
        let spawned_until = Instant::now() + SPAWN_WAIT;
        while self.spawning.load(std::sync::atomic::Ordering::SeqCst) > 0
            && Instant::now() < spawned_until
        {
            std::thread::sleep(Duration::from_millis(10));
        }
        for e in self.agents.values_mut() {
            e.restart_at = None;
            // ADR-0079: an agent in the holder keeps running (its terminal is let go, not ended); any other ends with the handle.
            if let Some(t) = &e.terminal {
                t.detach();
            }
            // Dropping the handle kills the process group and joins the actor.
            e.terminal = None;
        }
        // ADR-0079: the link to the holder closes with the node, so that the next node (or this process, in a test) can attach: the
        // holder serves one node at a time. Every terminal's copy of it is gone with its handle above.
        self.holder = None;
        for e in self.adapters.values_mut() {
            e.restart_at = None;
            e.running = false;
            if let Some(mut adapter) = e.adapter.take() {
                // ADR-0093: an adapter's process in the holder keeps running (it is let go, not ended); any other ends.
                if !adapter.detach() {
                    adapter.shutdown(Duration::from_secs(1));
                }
            }
            // #933: an ended adapter's Git file goes with it. One the holder keeps running has none: it is never confined.
            e.git_config = None;
        }
    }

    /// ADR-0060: each running agent's top process (its terminal's program, or its adapter), for the session ledger.
    pub fn agent_pids(&self) -> Vec<(AgentId, u32)> {
        self.agents
            .iter()
            .filter_map(|(id, e)| Some((id.clone(), e.terminal.as_ref()?.pid())))
            .chain(
                self.adapters
                    .iter()
                    .filter(|(_, e)| e.running)
                    .filter_map(|(id, e)| Some((id.clone(), e.adapter.as_ref()?.pid()))),
            )
            .collect()
    }

    /// The process ids at the top of each running agent: its terminal's process, or its adapter process.
    /// ADR-0088 Amendment B: each running agent's own process (a terminal agent's program, a structured agent's adapter), with
    /// its agent: where the node looks for the ports an agent starts listening on.
    pub fn running_roots(&self) -> Vec<(AgentId, u32)> {
        self.agents
            .iter()
            .filter_map(|(id, e)| e.terminal.as_ref().map(|t| (id.clone(), t.pid())))
            .chain(
                self.adapters
                    .iter()
                    .filter(|(_, e)| e.running)
                    .filter_map(|(id, e)| e.adapter.as_ref().map(|a| (id.clone(), a.pid()))),
            )
            .collect()
    }

    /// ADR-0190 Amendment D (t-12464): the running terminal agents in host mode, each with its process and the version it speaks, for the
    /// ledger ([`crate::ledger::Ledger::set_run_host`]).
    pub fn host_runs(&self) -> Vec<(AgentId, u32, u32)> {
        self.agents
            .iter()
            .filter_map(|(id, e)| {
                let t = e.terminal.as_ref()?;
                Some((id.clone(), t.pid(), t.host_protocol()?))
            })
            .collect()
    }

    pub fn running_pids(&self) -> Vec<u32> {
        self.agents
            .values()
            .filter_map(|e| e.terminal.as_ref().map(TerminalHandle::pid))
            .chain(
                self.adapters
                    .values()
                    .filter(|e| e.running)
                    .filter_map(|e| e.adapter.as_ref().map(Adapter::pid)),
            )
            .collect()
    }

    /// ADR-0095: whether the agent acts without asking for permission now: a launch option that skips it (ADR-0059), or, for a
    /// structured agent, the mode or a config option in use that does (ADR-0058, ADR-0090 Amendment A; the node's own judgement
    /// added to the adapter's word). See [`skips_now`].
    pub fn skips_permissions_now(&self, id: &AgentId) -> bool {
        if let Some(e) = self.agents.get(id) {
            return e.launch.skips_permissions;
        }
        self.adapters
            .get(id)
            .is_some_and(|e| skips_now(e.launch.skips_permissions, &e.options, &e.rich.config))
    }

    /// As if structured agent `id` had switched to a mode that acts without asking.
    #[cfg(test)]
    pub(crate) fn skip_permissions_for_test(&mut self, id: &AgentId) {
        if let Some(e) = self.adapters.get_mut(id) {
            e.launch.skips_permissions = true;
        }
    }

    /// ADR-0094: the kind a person runs by hand in this plain terminal now (found by its foreground program), if any.
    pub fn runs_inside(&self, id: &AgentId) -> Option<String> {
        self.agents.get(id).and_then(|e| e.inside.clone())
    }

    /// ADR-0095: whether a running terminal agent's kind has a screen-detection rule that says idle or done (a kind without one never
    /// reaches a state the node pastes in, so `unknown` is all it can say). `None` for an agent that is not a running terminal agent.
    pub fn terminal_detects(&self, id: &AgentId) -> Option<bool> {
        let e = self.agents.get(id).filter(|e| e.terminal.is_some())?;
        Some(
            self.kinds
                .get(&e.agent.kind)
                .is_some_and(|k| detects_rest(&k.manifest)),
        )
    }

    /// ADR-0095: a fresh look at a running terminal agent's screen, for a dispatch: its rules run now on the live bottom of the buffer
    /// (never the user-visible viewport, and never the paced detection's last result, which an unmatched screen such as a dialog leaves
    /// as it was): the state they detect (`unknown` when none matches), and [`Self::terminal_detects`]. `None` for an agent that is
    /// not a running terminal agent.
    /// ADR-0095: how long until the agent's screen is looked at again by its own detection pacing (`tick_agent`): a held dispatch
    /// prompt's look at the live screen ([`Self::terminal_readiness`]) waits as long, so it adds no screen reads beyond normal
    /// detection. `None` for an agent that is not a running terminal agent.
    pub fn detection_interval(&self, id: &AgentId) -> Option<Duration> {
        let e = self.agents.get(id).filter(|e| e.terminal.is_some())?;
        Some(e.pacer.interval())
    }

    pub fn terminal_readiness(&self, id: &AgentId) -> Option<(AgentState, bool)> {
        let detects = self.terminal_detects(id)?;
        let e = self.agents.get(id)?;
        let term = e.terminal.as_ref()?;
        let kind = self.kinds.get(&e.agent.kind)?;
        let read = term.inspect(|t| kind.detector.read(t));
        let state = kind
            .detector
            .decide(&read)
            .map_or(AgentState::Unknown, |d| d.state);
        Some((state, detects))
    }

    /// ADR-0175 (t-6520): a stand of `id`'s `Stop` hook began or ended. While one is open, the screen's `working` (the tool showing
    /// its hook running) does not replace the hook's `idle` ([`agora_core::Agent::stand_changed`]).
    pub fn stand_changed(&mut self, id: &AgentId, began: bool) {
        if let Some(e) = self.agents.get_mut(id) {
            e.agent.stand_changed(began);
        }
    }

    /// ADR-0167 Amendment A: when input last reached `id`'s terminal (`None`: no terminal agent, or no input since the node took
    /// it up).
    pub(crate) fn terminal_last_input(&self, id: &AgentId) -> Option<std::time::Instant> {
        self.agents
            .get(id)
            .and_then(|e| e.terminal.as_ref())
            .and_then(|t| t.last_input())
    }

    pub(crate) fn live_run_id(&self, id: &AgentId) -> Option<[u8; 16]> {
        self.agents
            .get(id)
            .filter(|entry| entry.terminal.is_some())
            .and_then(|entry| entry.run_id)
            .or_else(|| {
                self.adapters
                    .get(id)
                    .filter(|entry| entry.running)
                    .and_then(|entry| entry.run_id)
            })
    }

    pub fn list(&self) -> Vec<AgentView> {
        // An agent the node no longer has does not keep its entry. One still starting keeps it: its launch noted it under the lock,
        // and its process starts without the lock (t-6088 B) before it is put in its place, while a `list` may run (t-6003 S3b-3c-3:
        // a lost level refused every flow check of that agent as `confinement`, and a lost account let its removal through).
        let starting = self
            .starting_agents
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let kept = |id: &AgentId| {
            self.agents.contains_key(id)
                || self.adapters.contains_key(id)
                || starting.contains_key(id)
        };
        let mut launched = self
            .launched_accounts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        launched.retain(|id, _| kept(id));
        let mut levels = self
            .launched_levels
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        levels.retain(|id, _| kept(id));
        let mut out: Vec<AgentView> = self
            .agents
            .iter()
            .map(|(id, e)| AgentView {
                resumable_kind: self.resumable(&e.agent.kind),
                directory: e.agent.worktree.is_none(),
                terminal: e.terminal.is_some(),
                level: e.agent.level,
                id: id.clone(),
                kind: e.agent.kind.clone(),
                state: e.agent.state(),
                reported: e.state_reported,
                worktree: e.worktree.clone(),
                branch: e.branch.clone(),
                project: e.agent.project.to_string(),
                running: e.terminal.is_some(),
                wake_started: e
                    .terminal
                    .as_ref()
                    .is_some_and(|t| e.wake_turn.started(t.launch())),
                restarts: e.restarts,
                run_id: e.run_id.filter(|_| e.terminal.is_some()),
                parent: self.parents.get(id).cloned(),
                launch_options: e.launch.ids.clone(),
                skips_permissions: e.launch.skips_permissions,
                resume_permission_reason: e.launch.resume_permission_reason,
                launch_settings: e.launch.settings.clone(),
                runs_inside: e.inside.clone(),
                account: launched.get(id).cloned(),
                confinement: levels.get(id).copied(),
                confinement_next: self
                    .sandbox
                    .level_for(&e.agent.project.to_string(), &e.agent.kind)
                    .name(),
                held: e.terminal.as_ref().is_some_and(|t| t.is_held()),
                held_confined: e
                    .terminal
                    .as_ref()
                    .and_then(|t| t.held_confinement())
                    .map(|(ns, git)| (ns, git.map(Path::to_path_buf))),
                kept_job: e.terminal.as_ref().and_then(|t| t.kept_job()).cloned(),
                unconfined_kept_job: e
                    .terminal
                    .as_ref()
                    .and_then(|t| t.unconfined_kept_job())
                    .cloned(),
                picked: e.picked,
                fork: e
                    .fork_of()
                    .zip(e.agent.session.as_deref())
                    .map(|(from, session)| (session.to_string(), from.to_string())),
                moved: e
                    .moved_of_held()
                    .zip(e.agent.session.as_deref())
                    .map(|(moved, from)| (moved.to_string(), from.to_string())),
                mesh_tools: self
                    .kinds
                    .get(&e.agent.kind)
                    .is_some_and(|k| k.manifest.mcp.is_some()),
                host_restarted: self.host_restarted(e),
                blank: e.blank,
            })
            .collect();
        out.extend(self.adapters.iter().map(|(id, e)| {
            AgentView {
                resumable_kind: self.resumable(&e.agent.kind),
                directory: e.agent.worktree.is_none(),
                terminal: false,
                level: e.agent.level,
                id: id.clone(),
                kind: e.agent.kind.clone(),
                state: e.agent.state(),
                reported: e.state_reported,
                worktree: e.worktree.clone(),
                branch: e.branch.clone(),
                project: e.agent.project.to_string(),
                running: e.running,
                wake_started: e.running && e.rich.wake.is_some_and(|(_, began)| began),
                restarts: e.restarts,
                run_id: e.run_id.filter(|_| e.running),
                parent: self.parents.get(id).cloned(),
                launch_options: e.launch.ids.clone(),
                skips_permissions: e.launch.skips_permissions,
                resume_permission_reason: e.launch.resume_permission_reason,
                launch_settings: e.launch.settings.clone(),
                runs_inside: None,
                account: launched.get(id).cloned(),
                confinement: levels.get(id).copied(),
                confinement_next: self
                    .sandbox
                    .level_for(&e.agent.project.to_string(), &e.agent.kind)
                    .name(),
                // t-6584 step 6: an adapter the holder runs confined, as checked at its start or its take-up (the holder runs one
                // unconfined only without a sandbox, which is never `Confined`); it gets no namespaces of its own.
                held: e.running && e.adapter.as_ref().is_some_and(|a| a.is_held()),
                held_confined: (e.confinement == Confinement::Confined
                    && e.adapter.as_ref().is_some_and(Adapter::is_held))
                .then(|| (false, e.git_config.as_ref().map(|g| g.path().to_path_buf()))),
                kept_job: None,
                unconfined_kept_job: None,
                picked: e.picked,
                fork: None,
                moved: None,
                mesh_tools: true,
                host_restarted: false,
                blank: false,
            }
        }));
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }

    /// `started`: when its current process started ([`TerminalHandle::started`](crate::terminal::TerminalHandle::started)).
    pub(super) fn usage_target(
        &self,
        id: &AgentId,
        started: Option<std::time::SystemTime>,
    ) -> Option<crate::usage_files::Target> {
        let e = self.agents.get(id)?;
        let manifest = &self.kinds.get(&e.agent.kind)?.manifest;
        let mut spec = manifest.usage.as_ref()?.file.clone()?;
        // ADR-0134 (t-6641): a run in an account folder writes its usage there.
        spec.glob = manifest.run_glob(&spec.glob, self.run_account_dir(id).ok()?.as_deref());
        Some(crate::usage_files::Target {
            agent: id.clone(),
            worktree: e.worktree.clone(),
            spec,
            tool: manifest.kind.clone(),
            quota: manifest.quota.clone(),
            session: e.agent.session.clone(),
            model_map: manifest
                .usage
                .as_ref()
                .map(|u| u.model_map.clone())
                .unwrap_or_default(),
            started,
            taken_up: false,
        })
    }

    /// ADR-0091 Amendment A and B: the `[quota.command]` of each kind that has an agent running now that has a program of its own to ask
    /// (a terminal agent, or an adapter or structured agent whose process runs), once per kind. A stopped or given-up adapter agent does
    /// not count. Kinds that name the same command are run once by the node ([`crate::quota_command::QuotaCommands::look`]).
    pub fn quota_commands(&self) -> Vec<(String, agora_adapters::manifest::QuotaCommand)> {
        let mut out: Vec<(String, agora_adapters::manifest::QuotaCommand)> = Vec::new();
        let kinds = self
            .agents
            .values()
            .filter(|e| e.terminal.is_some())
            .map(|e| &e.agent.kind)
            .chain(
                self.adapters
                    .values()
                    .filter(|e| e.running)
                    .map(|e| &e.agent.kind),
            );
        for kind in kinds {
            if out.iter().any(|(k, _)| k == kind) {
                continue;
            }
            if let Some(c) = self
                .kinds
                .get(kind)
                .and_then(|k| k.manifest.quota.as_ref()?.command.clone())
            {
                out.push((kind.clone(), c));
            }
        }
        out
    }

    /// ADR-0156 note 9 (t-10725): the kinds whose manifest names where their default login's account is (`[login_identity]`).
    pub fn login_identities(&self) -> Vec<(String, agora_adapters::manifest::LoginIdentity)> {
        let mut out: Vec<_> = self
            .kinds
            .iter()
            .filter_map(|(kind, k)| Some((kind.clone(), k.manifest.login_identity.clone()?)))
            .collect();
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    /// Running terminal agents whose kind names a usage file (ADR-0042), for the node's usage watcher.
    pub fn usage_targets(&self) -> Vec<crate::usage_files::Target> {
        self.agents
            .iter()
            .filter_map(|(id, e)| {
                let terminal = e.terminal.as_ref()?;
                let mut t = self.usage_target(id, terminal.started())?;
                // F519060: a process taken up from the holder goes on from what the node before read of its files.
                t.taken_up = terminal.taken_up();
                Some(t)
            })
            .collect()
    }

    /// Agents that ended since the last call, for one final read of their usage file (what they wrote in their last second).
    pub fn take_ended_usage_targets(&mut self) -> Vec<crate::usage_files::Target> {
        std::mem::take(&mut self.ended_usage)
            .iter()
            .filter_map(|(id, started)| self.usage_target(id, *started))
            .collect()
    }

    /// The agents this node can start (ADR-0030): kind, name, level and whether the program is installed. Sorted by kind. It looks for
    /// every kind's program on the disk: a caller that shares the supervisor's lock takes [`Self::kinds_unlooked`] and looks after
    /// letting the lock go (t-17716).
    pub fn kinds(&self) -> Vec<KindInfo> {
        self.kinds_unlooked().look()
    }

    /// Whether [`Self::kinds`] has `kind`, asked without the disk.
    pub(crate) fn offers_kind(&self, kind: &str) -> bool {
        self.kinds.contains_key(kind) && self.registry_refusal(kind).is_none()
    }

    /// t-17716: [`Self::kinds`] as far as it is known without the disk. The search for the programs (each folder of the `PATH` and the
    /// kind's install folders, for every kind) grows with both and every window asks for it as it opens; under the supervisor's lock it
    /// would hold up the tick, every other command and every agent's new mesh connection.
    pub(crate) fn kinds_unlooked(&self) -> UnlookedKinds {
        let kinds = self
            .kinds
            .values()
            // #1133: a registry kind the owner's policy switches off is not offered.
            .filter(|k| self.registry_refusal(&k.manifest.kind).is_none())
            .map(|k| {
                let m = &k.manifest;
                let acp = m.structured.as_ref().and_then(|s| s.acp.as_ref());
                let level = match (&m.adapter, acp) {
                    (Some(_), _) => IntegrationLevel::L3Adapter,
                    (None, Some(_)) => IntegrationLevel::L2Acp,
                    (None, None) => IntegrationLevel::L1Manifest,
                };
                let program = crate::manifests::program(m);
                let (self_update, update_check) = if self.registry_kinds.contains(&m.kind) {
                    (false, false)
                } else {
                    update_flags(m)
                };
                let info = KindInfo {
                    kind: m.kind.clone(),
                    display_name: m.display_name.clone(),
                    level,
                    // Told by [`UnlookedKinds::look`].
                    installed: false,
                    program: program.unwrap_or_default().to_string(),
                    launch_options: m.launch.option.clone(),
                    settings: m.launch.setting.clone(),
                    provider: m.provider.clone(),
                    accounts: m
                        .accounts
                        .as_ref()
                        .is_some_and(|a| a.config_dir_env.is_some()),
                    last_reply: m.reply.is_some(),
                    transcript: transcript_of(m).is_some(),
                    self_update,
                    update_check,
                    paste_image: paste_image_of(m, level),
                    paste_image_prefix: m
                        .paste
                        .as_ref()
                        .map(|p| p.image_prefix.clone())
                        .unwrap_or_default(),
                };
                (info, m.clone())
            })
            .collect();
        UnlookedKinds {
            kinds,
            node_paths: self.sandbox.node_paths(),
        }
    }

    /// ADR-0181: snapshot manifest inputs without resolving or executing a program under the supervisor lock.
    pub(crate) fn version_candidates(
        &self,
    ) -> (Vec<crate::agent_versions::Candidate>, Vec<String>) {
        let paths = self.sandbox.node_paths();
        let candidates = self
            .kinds
            .values()
            .filter_map(|entry| {
                let manifest = &entry.manifest;
                let program = crate::manifests::program(manifest)?;
                if self.registry_refusal(&manifest.kind).is_some() {
                    return None;
                }
                let update = manifest.update.as_ref().filter(|_| {
                    !self.registry_kinds.contains(&manifest.kind)
                        && manifest
                            .process
                            .launch
                            .first()
                            .is_some_and(|p| p == program)
                });
                Some(crate::agent_versions::Candidate {
                    kind: manifest.kind.clone(),
                    program: program.to_string(),
                    install_dirs: crate::manifests::install_dirs(manifest, &paths),
                    update: update.cloned(),
                })
            })
            .take(crate::agent_versions::MAX_KINDS)
            .collect();
        (candidates, self.update_credential_names())
    }

    fn update_credential_names(&self) -> Vec<String> {
        self.kinds
            .values()
            .filter_map(|k| k.manifest.accounts.as_ref())
            .flat_map(|a| a.credential_env.iter().cloned())
            .collect()
    }

    /// ADR-0166: what a self-update of `kind` needs from this node's kinds as they are now: its `[update]`, its program (`[process]
    /// launch`'s first word, the one `[update]` names), the folders its installer uses, every agent of the kind this node has (the
    /// mid-turn guard counts each, whatever its state) and every kind's declared credential names (kept out of the updater's
    /// environment). `None` for a registry kind, which is never updated this way, and for a kind without `[update]`.
    pub fn self_update_view(&self, kind: &str) -> Option<crate::self_updates::KindView> {
        if self.registry_kinds.contains(kind) {
            return None;
        }
        let k = self.kinds.get(kind)?;
        let spec = k.manifest.update.clone()?;
        let program = k.manifest.process.launch.first()?.clone();
        let install_dirs = crate::manifests::install_dirs(&k.manifest, &self.sandbox.node_paths());
        let running = self
            .list()
            .into_iter()
            .filter(|a| a.kind == kind)
            .map(|a| a.id.as_str().to_string())
            .collect();
        let credential_env = self.update_credential_names();
        Some(crate::self_updates::KindView {
            spec,
            program,
            install_dirs,
            running,
            credential_env,
        })
    }

    /// ADR-0150: how to read the replies of an agent of `kind` (its manifest's `[reply]`), if it says.
    pub fn reply_spec(&self, kind: &str) -> Option<agora_adapters::manifest::ReplySpec> {
        self.kinds.get(kind).and_then(|k| k.manifest.reply.clone())
    }

    /// ADR-0168: how a terminal agent of `kind` has its conversation read from its session file: the format its manifest names and
    /// the `[reply]` rules that tell the person's turns. `None` for a kind without `[transcript]`. `agent`: the run whose file it is,
    /// so a run in an account folder is read there (ADR-0134, t-6641).
    pub fn transcript_spec(
        &self,
        kind: &str,
        agent: &AgentId,
    ) -> Option<crate::terminal_chat::Source> {
        let manifest = &self.kinds.get(kind)?.manifest;
        let mut source = transcript_of(manifest)?;
        source.glob = manifest.run_glob(&source.glob, self.run_account_dir(agent).ok()?.as_deref());
        Some(source)
    }

    /// Whether agents of `kind` run without a terminal, behind an adapter or the ACP bridge (what a start asks too). `None` for a kind
    /// this node does not have (its manifest was removed).
    pub(crate) fn adapter_kind(&self, kind: &str) -> Option<bool> {
        let manifest = &self.kinds.get(kind)?.manifest;
        // Only whether there is one is asked: the bridge's own path does not matter.
        Some(manifest.driver(Path::new("")).is_some())
    }

    /// ADR-0093 decision 5: whether the resume policy covers `kind` where the owner wrote no `resume.kinds` line.
    pub(crate) fn structured_acp(&self, kind: &str) -> bool {
        self.kinds
            .get(kind)
            .and_then(|k| k.manifest.structured.as_ref())
            .is_some_and(|s| s.acp.is_some())
    }

    /// ADR-0149: discover the node's opted-in kinds without probing their logins.
    pub(crate) fn default_login_tools(&self) -> Vec<agora_protocol::v1::AgentDefaultLoginTool> {
        self.kinds
            .values()
            .map(|entry| &entry.manifest)
            .filter(|m| {
                m.accounts
                    .as_ref()
                    .is_some_and(|a| a.default_login.is_some())
                    && self.registry_refusal(&m.kind).is_none()
            })
            .take(crate::accounts::MAX_ACCOUNTS)
            .map(|m| agora_protocol::v1::AgentDefaultLoginTool {
                kind: m.kind.clone(),
                display_name: m.display_name.clone(),
            })
            .collect()
    }

    /// ADR-0134 decision 4 (M3.10): the kind's `[accounts]` section, for a window's list of accounts.
    pub fn account_spec(&self, kind: &str) -> Option<agora_adapters::manifest::Accounts> {
        self.kinds.get(kind)?.manifest.accounts.clone()
    }

    /// Terminal size used for new agents (for callers that attach clients).
    pub fn terminal_size(&self) -> Size {
        self.cfg.terminal.size
    }
}

/// ADR-0199: how a kind takes an image, as its node says it. The manifest's `[paste]` word when it has one; else `acp` for a kind
/// with a structured launch (an ACP agent or an adapter, including every kind from the ACP registry), whose bridge sends image content
/// to an agent that advertises it and the file's path as text to one that does not, which is safe by design; else empty for a terminal
/// kind, which a window reads as `none`: typing a path into a TUI is never a guess.
fn paste_image_of(m: &agora_adapters::Manifest, level: IntegrationLevel) -> String {
    match &m.paste {
        Some(p) => p.image.clone(),
        None if matches!(level, IntegrationLevel::L2Acp | IntegrationLevel::L3Adapter) => {
            "acp".to_string()
        }
        None => String::new(),
    }
}

/// ADR-0166 Amendment A: whether this node would plan a kind's own update, and a check of it, from its manifest alone (the caller
/// answers false for a registry kind): `[update]`'s command, and its check, start with the program `[process] launch` starts. The same
/// rule as [`Supervisor::self_update_view`] and the plan's first check (`self_updates`), so a window offers no button the plan refuses.
fn update_flags(m: &agora_adapters::manifest::Manifest) -> (bool, bool) {
    let (Some(u), Some(program)) = (m.update.as_ref(), m.process.launch.first()) else {
        return (false, false);
    };
    let starts = |argv: &[String]| argv.first() == Some(program);
    let update = starts(&u.command);
    (update, update && starts(&u.check))
}

/// ADR-0168: the format a manifest's `[transcript]` names, its `[reply]` rules and its `[usage.file]` glob, when this node reads that
/// format (the manifest's check already refused a format the engine does not know, and a `[transcript]` without the other two).
fn transcript_of(m: &agora_adapters::manifest::Manifest) -> Option<crate::terminal_chat::Source> {
    Some(crate::terminal_chat::Source {
        format: agora_adapters::transcript::Format::named(&m.transcript.as_ref()?.format)?,
        spec: m.reply.clone()?,
        glob: m.usage.as_ref()?.file.as_ref()?.glob.clone(),
    })
}
