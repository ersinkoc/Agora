//! Running the node: start, the control loop, commands from clients, and shutdown.

use super::*;
use crate::folder_place::Place;
use crate::ledger::NotBroughtBack;

fn startup_project_identity(info: &git::CheckoutInfo) -> agora_core::ProjectId {
    #[cfg(test)]
    super::startup_drive_tests::before_identity(&info.root);
    crate::directory::checkout_project(info)
}

fn startup_project_found(info: git::CheckoutInfo) -> ProjectEntry {
    let id = startup_project_identity(&info);
    if id != info.project {
        crate::log_line!(
            "project {}: the id of its .agent-project.json, {id}, in place of its checkout id {}",
            info.root.display(),
            info.project
        );
    }
    let name = info.root.file_name().map_or_else(
        || "project".to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    ProjectEntry {
        id: id.to_string(),
        name,
        root: info.root,
    }
}

fn startup_project(path: &Path) -> Result<ProjectEntry, git::GitError> {
    #[cfg(test)]
    if let Some(info) = super::startup_drive_tests::checkout(path) {
        return Ok(startup_project_found(info));
    }
    git::discover_checkout(path).map(startup_project_found)
}

fn startup_projects(paths: &[PathBuf]) -> Vec<Result<ProjectEntry, git::GitError>> {
    let wait = git::CHECKOUTS_WAIT;
    #[cfg(test)]
    let wait = super::startup_drive_tests::checkout_limit(paths).unwrap_or(wait);
    // The portable identity file is on the same drive as Git: no part of its identity is read after the bounded look.
    git::asked_within(paths, wait, startup_project)
}

impl Node {
    /// The hub of this node's terminal holders, when it may use one.
    pub fn holder_hub(&self) -> Option<Arc<crate::holder::HolderHub>> {
        self.supervisor
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .holder_hub()
    }

    pub fn start(cfg: &NodeConfig) -> Result<Self, NodeError> {
        Self::start_with_event_cap(cfg, EVENT_BUFFER_BYTES)
    }

    /// Like [`start`](Self::start) with an explicit size cap for the event buffer, in bytes (tests use a small one to lose events
    /// the way a long offline burst does).
    pub fn start_with_event_cap(cfg: &NodeConfig, max_bytes: u64) -> Result<Self, NodeError> {
        Self::start_inner(
            cfg,
            max_bytes,
            None,
            crate::mail_resume::MailResume::default,
        )
    }

    /// [`start`](Self::start) with a terminal holder (ADR-0079): agents are started through it, and the ones it kept running while no
    /// node was there are taken up again. `None` is [`start`](Self::start) (and what a node on a system without the holder does).
    pub fn start_with_holder(
        cfg: &NodeConfig,
        holder: Option<crate::holder::HolderSetup>,
    ) -> Result<Self, NodeError> {
        Self::start_inner(
            cfg,
            EVENT_BUFFER_BYTES,
            holder,
            crate::mail_resume::MailResume::default,
        )
    }

    /// Audit F347: an approval's answer to an adapter (a refusal) runs on a thread of its own, so the supervisor's ticker never waits
    /// on an adapter. Refusals are rare, so one thread each. Off the ticker, the answer may reach the adapter after a later call to the
    /// same agent: adapter calls are not ordered per agent here.
    pub(super) fn spawn_approval_resolution(
        thread_name: &'static str,
        context: &'static str,
        agent: agora_core::AgentId,
        call: Result<crate::supervisor::AdapterCall, crate::supervisor::SupervisorError>,
    ) {
        match call {
            Ok(c) => {
                if let Err(e) =
                    std::thread::Builder::new()
                        .name(thread_name.into())
                        .spawn(move || {
                            if let Err(e) = c.run() {
                                crate::supervisor::log_call_failure(context, &agent, &e);
                            }
                        })
                {
                    crate::log_line!("daemon: {thread_name}: spawn failed: {e}");
                }
            }
            Err(e) => crate::supervisor::log_call_failure(context, &agent, &e),
        }
    }

    /// Exercise the real mail worker without waiting for its batching window.
    #[cfg(any(test, feature = "test-clock"))]
    #[doc(hidden)]
    pub fn start_without_mail_grace(cfg: &NodeConfig) -> Result<Self, NodeError> {
        Self::start_inner(cfg, EVENT_BUFFER_BYTES, None, || {
            crate::mail_resume::MailResume::with_grace(Duration::ZERO)
        })
    }

    pub(super) fn start_inner(
        cfg: &NodeConfig,
        max_bytes: u64,
        holder: Option<crate::holder::HolderSetup>,
        new_mail_resume: fn() -> crate::mail_resume::MailResume,
    ) -> Result<Self, NodeError> {
        let began = Instant::now();
        let mut taking_up = Duration::ZERO;
        private_node_dir(&cfg.data_dir)?;
        // F2040: this node owns its data folder before it reads or writes anything in it (the ledger, the event log, the mesh's files)
        // or brings an agent back: a second node on the same home fails here, never after it acted for the running one.
        let home_lock = own_data_dir(&cfg.data_dir)?;
        // G019: index copies a killed run of this node (or a command-line process) left behind; only once the folder is this node's.
        crate::git::sweep_index_copies(&cfg.data_dir);
        crate::git::sweep_fetch_snapshots(&cfg.data_dir);
        // ADR-0151: whether confined agents get a user and mount namespace of their own here, probed once before any agent starts.
        let namespaces = agora_platform::prepare_agent_namespaces();
        crate::log_line!("confinement: agents' own namespaces: {}", namespaces.code());
        // t-5219 F2560: the agents' worktrees hold copies of the person's projects, a private one included: the folder is the person's
        // only (0700, made so or closed at each start, never through a link), so a copy is never more open than its project. A folder
        // that is a link or another user's is said in the log; a worktree is then refused in another user's (`make_worktree`).
        if let Err(e) = agora_platform::ensure_private_dir(&cfg.worktree_root) {
            crate::log_line!(
                "{}: not closed to other users: {e}",
                cfg.worktree_root.display()
            );
            std::fs::create_dir_all(&cfg.worktree_root)?;
        }
        let events = Arc::new(EventSink::open_with_cap(
            &cfg.data_dir.join("events"),
            &cfg.node_id,
            max_bytes,
        )?);
        // ADR-0060: what this node knows of its agents across its own restarts; learns from every event recorded from here on.
        let ledger = Arc::new(crate::ledger::Ledger::open(&cfg.data_dir, now_ms())?);
        // Shutdown safety: an agent's end seen once a stop request reached this process (an OS shutdown signals the agents too) is not an end.
        // Only a process that catches stop requests (`agora node`) ever has one.
        ledger.stops_when(crate::stop_or_shutdown);
        events.set_ledger(Arc::clone(&ledger));
        // t-19518: a keeper that runs and keeps agents, by the note it wrote of itself, says that a home without a ledger is not a new one.
        let keeper_home =
            (holder.as_ref().map(|setup| setup.home.clone())).or_else(|| super::node_home(cfg));
        if keeper_home.is_some_and(|home| {
            (crate::holder_note::Place::ALL.into_iter()).any(|place| {
                crate::holder_note::read_identity(&home, place)
                    .is_some_and(|(_, _, agents)| agents > 0)
            })
        }) {
            ledger.keeper_runs_here(now_ms());
        }
        // ADR-0079: hello to the agents' holders, answered while the start goes on; what they keep is taken up further down.
        let holder = holder.map(|setup| {
            let hub = Arc::new(crate::holder::HolderHub::new(setup));
            let until = (Instant::now() + crate::holder::START_ANSWER_WAIT)
                .min(began + crate::holder::START_ANSWER_END);
            // t-13472: by the ledger, the holder and the process (its pid and start time).
            let known = Arc::clone(&ledger);
            let greeting = hub.greet_existing(until, move |holder| {
                known.entries().iter().any(|e| e.left_in(holder, e.pid))
            });
            (hub, greeting)
        });
        // ADR-0089, #1147: the store of chat transcripts, and the node's secret values it reads, which every event that carries the
        // agent's own words has replaced (from the first event recorded, the agents taken up included).
        let policy = read_policy(&cfg.data_dir.join(POLICY_FILE));
        let transcripts = Arc::new(
            crate::transcript::Store::new(
                &cfg.data_dir,
                policy.history,
                Some(crate::credentials::SecretStore::in_data(&cfg.data_dir)),
            )
            .with_env_secrets(policy.credentials.values().flatten().map(String::as_str)),
        );
        events.set_secrets(Arc::clone(&transcripts));

        // Short path on purpose: Unix socket paths are limited to about 100 bytes.
        let mesh_dir = cfg
            .socket
            .parent()
            .map_or_else(|| PathBuf::from("m"), |p| p.join("m"));
        private_node_dir(&mesh_dir)?;
        let mesh = Arc::new(crate::mesh_server::MeshServer::new(
            &mesh_dir,
            agora_mesh::broker::Limits::default(),
        )?);
        mesh.open_local_boards(&cfg.data_dir, &cfg.node_id, &policy.local_review_projects);
        // ADR-0155: the team tools answer an agent's own role by who the ledger says it is (this node, its id, its first run).
        mesh.set_agent_identities(Arc::new(LedgerIdentities {
            node: NodeId::new(cfg.node_id.clone()),
            ledger: Arc::clone(&ledger),
        }));
        mesh.set_remote_allowed(policy.mesh_remote);
        mesh.set_fleet_allowed(policy.mesh_fleet);
        mesh.set_take_next_allowed(policy.take_next);
        // ADR-0147: whether idle agents here are told of waiting messages, and the record of each notice.
        mesh.notices().set_policy(policy.tell_idle.clone());
        mesh.notices().set_wake_terminal(policy.wake_terminal);
        mesh.notices().set_wake_quiet(policy.wake_quiet);
        mesh.notices().set_wakes_per_hour(policy.wakes_per_hour);
        mesh.notices().set_peer_mail(policy.peer_mail);
        mesh.dispatches().progress.configure(&policy.stop_progress);
        mesh.notices().set_wake_resume(policy.wake_resume);
        mesh.notices().set_audit_dir(&cfg.data_dir);
        // t-6413: the plan windows kept before this start hold the resume for mail's plan gate until a new reading.
        mesh.notices().set_plan_file(&cfg.data_dir);
        // ADR-0167: whether the owner may enroll agents here in standby, and where the requests and bound runs are kept.
        mesh.notices()
            .set_standby(policy.mesh_standby, Some(&cfg.data_dir));
        // ADR-0109: the durable inbox opens first, so the reservation below starts above every restored record's number.
        if let Err(e) = mesh.open_handoffs(&cfg.data_dir) {
            crate::log_line!("mesh: durable handoffs unavailable: {e}");
        }
        if let Err(error) = mesh.open_acceptance_notices(&cfg.data_dir) {
            crate::log_line!("mesh: durable task acceptance notices unavailable: {error}");
        }
        // ADR-0079: each run's ordinary inbox is kept on disk, so an agent the holder keeps across a restart keeps its unread messages;
        // opened before the reservation below, which then starts above every kept number.
        if let Err(e) = mesh.open_inboxes(&cfg.data_dir) {
            crate::log_line!("mesh: inboxes are not kept across a restart: {e}");
        }
        // ADR-0147 Amendment B: the salt of the unread items' keys; without it only the hub's channel posts are keyed.
        if let Err(e) = mesh.open_unread_salt(&cfg.data_dir) {
            crate::log_line!("mesh: unread items other than channel posts get no key: {e}");
        }
        // ADR-0039: before agents are taken up, so each gets back the shared-board leases the last run renewed for it.
        if let Err(e) = mesh.open_lease_renewals(&cfg.data_dir) {
            crate::log_line!("mesh: lease renewals are not kept across a restart: {e}");
        }
        // #965: ids never start over below what an agent kept across this restart still holds (its `inbox` cursor). A failed
        // reservation does not stop the node: its agents run on, and messages are refused until the mesh's ticker reserves.
        mesh.reserve_ids(&cfg.data_dir);

        // t-14531: before any agent starts, a launcher that an install ended half-way had set aside comes back.
        agora_adapters::agent_install::mend_launchers(&agora_adapters::package::agora_home());

        let mut sup = Supervisor::new(SupervisorConfig {
            node: NodeId::new(cfg.node_id.clone()),
            restart: RestartPolicy::default(),
            terminal: TerminalOptions::default(),
            limits: cfg.limits,
        });
        let mut sandbox = read_policy(&cfg.data_dir.join(POLICY_FILE)).sandbox;
        let any_confined = sandbox.any_confined();
        let settings = sandbox.settings_mut();
        settings.protect = node_private_paths(cfg);
        settings.data_dir = Some(cfg.data_dir.clone());
        // #1146: what a user may link to in the node's home (its installed agents, its worktrees); the rest is refused through a link.
        settings.link_ok = vec![
            agora_adapters::agent_install::agents_dir(&agora_adapters::package::agora_home()),
            std::path::absolute(&cfg.worktree_root).unwrap_or_else(|_| cfg.worktree_root.clone()),
        ];
        // ADR-0082: where a confined agent could otherwise connect to the control socket (Linux), the socket needs a token the agent's
        // profile must not reach. Made here, written when the socket is bound: whenever any agent may be confined (by default, or by
        // a project's or kind's line, ADR-0047 decision 1), since one confined agent beside unconfined ones still must not reach it.
        let control_token = if agora_platform::CONTROL_TOKEN_REQUIRED && any_confined {
            let file = std::path::absolute(crate::control_token::token_path(&cfg.socket))
                .unwrap_or_else(|_| crate::control_token::token_path(&cfg.socket));
            settings.control_token = Some(file.clone());
            Some((crate::control_token::ControlToken::generate()?, file))
        } else {
            None
        };
        // ADR-0160 Amendment A decision 7: whether this node keeps its confined agents is the value it starts with, as its supervisor
        // reads it (a policy file changed later counts from the next node).
        let hold_confined = sandbox.hold();
        sup.set_sandbox(sandbox);
        // t-6088 B3b: a restart after a crash is started by the supervision loop below with the lock let go.
        sup.set_defer_restarts(true);
        // #1150: registry kinds that start through a package runner (`npx`, `uvx`) start it in an empty folder of their own here, not
        // in the project, whose package-manager configuration it would otherwise read.
        sup.set_runner_root(cfg.data_dir.join(crate::runner_folders::ROOT_NAME));
        sup.set_hooks_root(cfg.data_dir.join("hooks"));
        sup.attachments_data = Some(cfg.data_dir.clone());
        // ADR-0197 (t-11275): with the owner's `jobs = on`, a confined agent may read its own jobs' logs.
        if policy.jobs.on {
            sup.jobs_data = Some(cfg.data_dir.clone());
        }
        // ADR-0050 Amendment D (t-10581 S3): before any agent starts, the hooks files' grants of runs an ended node left (Windows).
        let hooks_root = std::path::absolute(cfg.data_dir.join("hooks"))
            .unwrap_or_else(|_| cfg.data_dir.join("hooks"));
        if let Err(e) = agora_platform::sweep_hook_grants(
            &hooks_root,
            &crate::supervisor::hook_journal(&hooks_root),
        ) {
            // Operational log, not UI text: a grant it could not read stays, and its agent's SID gets no new one.
            crate::log_line!("hooks: the grant journal could not be swept: {e}");
        }
        events.set_hooks_dir(cfg.data_dir.join("hooks"));
        // ADR-0064: the worktrees this node makes are recorded, capped and cleaned up after their agents.
        let workspaces = Arc::new(crate::workspaces::Workspaces::open(
            &cfg.data_dir,
            &cfg.worktree_root,
        )?);
        workspaces.set_settings(read_policy(&cfg.data_dir.join(POLICY_FILE)).workspaces);
        sup.set_workspaces(Arc::clone(&workspaces));
        // ADR-0084: the secrets this node holds, and which kind may receive which (the node's own policy; the hub cannot set it).
        // ADR-0134: the accounts the owner made here (`agora node account`), read again at each launch. Amendment A: their folders
        // live beside the data folder when the node has a home of its own, and those still inside it are moved now, except an
        // account a run the ledger keeps (held or interrupted) may use: it moves at a later start.
        let accounts =
            crate::accounts::AccountStore::in_node(&cfg.data_dir, super::node_home(cfg).as_deref());
        accounts.finish_removals();
        accounts.migrate(&|a| crate::accounts::kept_run_uses(&cfg.data_dir, a));
        sup.set_accounts(accounts);
        sup.set_account_ledger(cfg.data_dir.clone());
        sup.set_credentials(crate::credentials::Credentials::new(
            crate::credentials::SecretStore::in_data(&cfg.data_dir),
            read_policy(&cfg.data_dir.join(POLICY_FILE)).credentials,
        ));
        sup.reserve_ids(ledger.next_id());
        sup.set_places(crate::folder_place::Places::new(
            &cfg.node_id,
            Some(Arc::clone(&ledger)),
        ));
        let owner = read_policy(&cfg.data_dir.join(POLICY_FILE));
        sup.set_skip_permissions(owner.skip_permissions);
        sup.set_self_report(owner.self_report);
        // ADR-0213: followed below, with the policy's other lines.
        let mut unasked = crate::unasked::Follow::new(&cfg.data_dir);
        sup.set_unasked_tools(
            unasked.flag(),
            cfg.data_dir.join(crate::mesh_notice::AUDIT_FILE),
        );
        // ADR-0196: write no helpers when the owner wants the local opener. A setup failure
        // leaves PATH and BROWSER alone and never prevents a terminal from starting.
        if owner.open_in_window {
            let home = super::node_home(cfg).unwrap_or_else(|| cfg.data_dir.clone());
            match agora_platform::own_program()
                .and_then(|exe| agora_platform::BrowserLauncher::install(&home, &exe))
            {
                Ok(launcher) => sup.browser = Some(launcher),
                Err(e) => crate::log_line!("open-url: cannot prepare the browser launcher: {e}"),
            }
        }
        sup.set_registry_policy(read_policy(&cfg.data_dir.join(POLICY_FILE)).registry);
        // ADR-0117 Amendment A: the signed detection-rule list, read only under the owner's `manifests.updates`; one that is refused
        // is said once here and leaves the built-in rules.
        let rule_home = agora_adapters::package::agora_home();
        let rules = crate::manifests::rule_updates::kept(
            owner.manifest_updates,
            &rule_home,
            crate::grants::now_ms(),
        );
        crate::manifests::rule_updates::log_refused(&rules);
        let (found, manifest_problems) = load_manifests(&cfg.manifests_dir, rules.list());
        // ADR-0093 decision 5: the structured kinds stand in for a `resume.kinds` line the owner did not write.
        let structured_kinds: Vec<String> = found
            .iter()
            .filter(|l| {
                l.manifest
                    .structured
                    .as_ref()
                    .is_some_and(|s| s.acp.is_some())
            })
            .map(|l| l.manifest.kind.clone())
            .collect();
        for l in found {
            sup.register_loaded(l);
        }
        // ADR-0190: a kind with `[host]` is probed ahead, so its first launch can run in host mode.
        for ask in sup.host_asks() {
            ask.warm();
        }

        let mut projects = Vec::new();
        let mut missing_projects = Vec::new();
        for (p, found) in cfg.projects.iter().zip(startup_projects(&cfg.projects)) {
            // A project folder that is not a checkout the node can open any more (moved, deleted, its `.git` gone, or no commit yet),
            // or one Git does not answer for, does not stop the node: the others keep working, and the node says which one is missing
            // (t-3228 follow-up, agent-191's decision). It is left out of the node's projects, so no agent starts in it (`project.not_found`).
            let entry = match found {
                Ok(entry) => entry,
                Err(e) => {
                    let why = match e {
                        git::GitError::TimedOut => "git did not answer in time",
                        _ => "not a git checkout this node can open",
                    };
                    crate::log_line!("project {}: {why}; the node runs without it", p.display());
                    missing_projects.push(p.clone());
                    continue;
                }
            };
            projects.push(entry);
        }
        // t-5325: the checkpoints' private refs in the projects that were not written for 14 days, removed through held folders, off
        // the start's path.
        {
            let roots: Vec<PathBuf> = projects.iter().map(|p| p.root.clone()).collect();
            let _ = std::thread::Builder::new()
                .name("checkpoint-refs".into())
                .spawn(move || git::sweep_private_refs(&roots, std::time::SystemTime::now()));
        }

        // Every agent that launches joins the mesh and, if its manifest has `[mcp]`, is handed its own endpoint. Set before the holder's
        // agents are taken up: each joins the mesh again at the same path through this hook, so its running bridge reconnects (#906).
        // ADR-0133: the shared items are made further down; each run an agent starts as binds its launches from then on.
        let shared_runs: Arc<std::sync::OnceLock<Arc<crate::shared_items::SharedItems>>> =
            Arc::new(std::sync::OnceLock::new());
        {
            let for_abort = Arc::clone(&mesh);
            let for_runs = Arc::clone(&mesh);
            let mesh = Arc::clone(&mesh);
            let shared_runs = Arc::clone(&shared_runs);
            sup.set_run_hook(Box::new(move |id, project, run| {
                // Called under the supervisor's lock; binding a run takes only the shared items' own lock.
                if let (Some(shared), Some(run)) = (shared_runs.get(), run) {
                    shared.bind_run(id.as_str(), run);
                }
                // A stop can arrive after the supervisor observes an exit. Keep the inbox bound until the shutdown flush.
                if run.is_some() || !crate::stop_or_shutdown() {
                    for_runs.bind_handoff_run(id, project, run);
                }
            }));
            sup.set_launch_hook(Box::new(move |l| {
                // t-12834: where a confined agent's rules name the socket's file, its socket gets a folder they can name instead.
                if let Some(confined) = l.starts_confined {
                    let own = confined && agora_platform::socket_rule_names_file();
                    if let Err(e) = mesh.place_socket(&l.id, own) {
                        crate::log_line!(
                            "mesh: {} gets no folder for its endpoint and runs outside the mesh: {e}",
                            l.id.as_str()
                        );
                        return None;
                    }
                }
                let socket = mesh
                    .register_confined(
                        agora_mesh::broker::AgentInfo {
                            id: l.id.clone(),
                            kind: l.kind.clone(),
                            node: l.node.clone(),
                            project: l.project.clone(),
                            label: l.id.as_str().to_string(),
                            worktree: l.worktree.to_string_lossy().into_owned(),
                            state: "idle".into(),
                        },
                        l.identity.as_deref(),
                    )
                    // #1093: the agent still starts, outside the mesh; the node's log says so (operational log, not UI text).
                    .inspect_err(|e| {
                        crate::log_line!(
                            "mesh: {} could not get its endpoint and runs outside the mesh: {e}",
                            l.id.as_str()
                        );
                    })
                    .ok()?;
                let command = agora_platform::own_program()
                    .inspect_err(|e| {
                        crate::log_line!(
                            "mesh: {} gets no endpoint (this program's path is unknown): {e}",
                            l.id.as_str()
                        );
                    })
                    .ok()?;
                Some(agora_adapters::inject::Endpoint { command, socket })
            }));
            let abort_ledger = Arc::clone(&ledger);
            sup.set_abort_hook(Box::new(move |id| {
                for_abort.start_failed(id, &abort_ledger)
            }));
        }

        // ADR-0079: agents the holder kept running while no node was there are this node's again, before anything is called
        // interrupted. A holder that cannot be had changes nothing: every agent runs in the node.
        let mut taken_up = Vec::new();
        // t-6465: opened first, so the holder's take-up finds a held agent started just before the node went (t-6472 follow-up).
        let spawn_record = Arc::new(crate::spawn_record::SpawnRecord::open(&cfg.data_dir));
        let mut holder_confined = crate::holder::HolderConfined::new(hold_confined, None);
        if let Some((hub, greeting)) = holder {
            let from = Instant::now();
            taken_up = take_up_held(
                &hub,
                greeting,
                &mut sup,
                &ledger,
                cfg,
                &spawn_record.rows_now(),
            );
            taking_up = from.elapsed();
            holder_confined =
                crate::holder::HolderConfined::new(hold_confined, Some(Arc::clone(&hub)));
            // t-13472: by the ledger, this keeper and the process (its pid and start time), never by the name alone.
            let known = Arc::clone(&ledger);
            hub.spare(Box::new(move |id, pid, holder| {
                known.get(id).is_some_and(|e| e.left_in(holder, pid))
            }));
            sup.set_holder(hub);
        }
        // t-6465: the processes an earlier node spawned but had not yet written to the ledger when it ended (killed between a spawn and
        // its next tick): the interrupted agent's is adopted (listed as still running), one whose agent was ended, forgotten or runs as
        // another process is ended. From here on every terminal spawn is written down before it returns.
        {
            let keep: Vec<&str> = taken_up.iter().map(|(id, _)| id.as_str()).collect();
            // t-15661: the rows of agents taken up here stay until a written second copy names their process (the next ticks), so a
            // second stop and a damaged list before that do not end them; one whose process is gone goes at the first tick.
            let (taken, rows): (Vec<_>, Vec<_>) = spawn_record
                .take_all()
                .into_iter()
                .partition(|row| keep.contains(&row.agent.as_str()));
            let (done, left) = crate::spawn_record::reconcile(
                rows,
                &ledger,
                &keep,
                agora_platform::process_identity,
                agora_platform::kill_process_if_same,
                now_ms(),
            );
            for (agent, what) in done {
                use crate::spawn_record::Reconciled;
                // Operational log, not UI text.
                let why = match what {
                    Reconciled::Adopted => "outlived the node before it was recorded: recorded now",
                    Reconciled::EndedStopped => {
                        "ended: its agent's stop or end was already recorded"
                    }
                    Reconciled::EndedForgotten => "ended: the ledger holds no such agent",
                    Reconciled::EndedSignIn => {
                        "ended: a sign-in's terminal, which no node shows any more"
                    }
                    Reconciled::EndedDuplicate => "ended: its agent runs as another process",
                };
                crate::log_line!(
                    "start: a process {} started for {agent} {why}",
                    agora_core::brand::NAME
                );
            }
            // t-6472 (F2694): one that still runs but could not be handled now is kept for the next start.
            for row in &left {
                crate::log_line!(
                    "start: a process {} started for {} still runs and is kept for the next start: it could not be handled now",
                    agora_core::brand::NAME,
                    row.agent
                );
            }
            spawn_record.keep(left);
            spawn_record.keep(taken);
            let record = Arc::clone(&spawn_record);
            sup.set_process_hook(Arc::new(move |id, pid, before_ms| {
                if let Ok(p) = agora_platform::process_identity(pid) {
                    record.note(id, p, before_ms);
                }
            }));
            // t-10311: a forked resume or restart's id, in the ledger before its process exists.
            let forks = Arc::clone(&ledger);
            sup.set_fork_hook(Arc::new(move |id, launch| match launch {
                crate::supervisor::ForkLaunch::Starting { session, from } => {
                    forks.set_launch_fork(id.as_str(), session, from, now_ms());
                }
                crate::supervisor::ForkLaunch::Failed { session } => {
                    forks.clear_launch_fork(id.as_str(), session, now_ms());
                }
            }));
        }
        // t-14149: before anything below calls them interrupted.
        let stopped = super::workers::finish_stops_left(&ledger);
        // #932: only an agent just taken up has a session to show again; every other kept session is an earlier process's (also when
        // there is no holder to attach to). t-18809: or an agent that runs on in a keeper that did not answer: the sweeps spare it, so
        // the start that takes it up finds what its run had.
        let runs_on = ledger.left_running();
        {
            let keep: Vec<&str> = (taken_up.iter().map(|(id, _)| id.as_str()))
                .chain(runs_on.iter().map(String::as_str))
                .collect();
            ledger.forget_kept_except(&keep);
            // ADR-0118 step 4: a hooks file left by a node that ended without its agents' ends (a crash, a kill) goes now; the agents
            // taken up keep theirs (they were started naming it).
            // t-19518: and those of an agent the ledger may have forgotten, here and in every sweep below.
            sweep_hooks_files(&cfg.data_dir.join("hooks"), |id| {
                keep.contains(&id) || ledger.may_have_forgotten(id)
            });
            // Only in this node's own home: a worktree folder chosen by the person may be another node's too, whose agents have the
            // same names. And only by a whole ledger: one that could not be read knows nobody, also not the agents that can be resumed.
            if ledger.knows_all() && cfg.worktree_root.parent() == cfg.data_dir.parent() {
                sweep_session_folders(&cfg.worktree_root.join(".sessions"), |id| {
                    keep.contains(&id) || ledger.get(id).is_some()
                });
            }
            // ADR-0197: the runs taken up above (the holder's take-up is the only path that gives the supervisor a run at a start; the
            // t-6465 adoption only records a process in the ledger) have their kept job recipes; every other agent's kept recipe goes.
            let forgotten = Arc::clone(&ledger);
            sup.spare_left(
                runs_on.clone(),
                Arc::new(move |id: &str| forgotten.may_have_forgotten(id)),
            );
            sup.sweep_job_envs();
        }
        // t-6322 (ADR-0167 Amendment B): runs that ended by itself are dormant for mail again, their kept inboxes put back first; before
        // the board settles orphaned claims, so a task held for a dormant agent (step 2b-2a) stays its own.
        {
            let running: Vec<&str> = taken_up.iter().map(|(id, _)| id.as_str()).collect();
            mesh.restore_dormants(&ledger, &cfg.node_id, &running);
            mesh.restore_paused(&ledger, &cfg.node_id);
            // F518769: who ran when the node went and does not now is said gone to those that do.
            mesh.say_gone_while_away(&ledger, &cfg.node_id, &running, &stopped);
        }
        // ADR-0039: every agent the holder kept has joined the mesh again and got its renewed leases back; the rest are not taken up.
        mesh.forget_unadopted_lease_renewals();
        // t-15701: before the board opens the cards of agents that did not come back, which a flow reads as given back.
        {
            let views = sup.list();
            mesh.give_back_untyped_of_last_run(&cfg.data_dir, |agent| {
                let running = views.iter().find(|v| v.id == *agent && v.running);
                running.and_then(|v| v.run_id)
            });
            mesh.restore_held_back(&sup);
        }
        mesh.release_unadopted_local_board_claims();
        // ADR-0079: the inboxes of runs no agent taken up runs as (they ended while no node was there) go. t-13886: what in them was
        // never read is told to its senders, planned onto the disk before any file goes; a plan that cannot be kept keeps the files.
        // ADR-0211: an interrupted agent's inbox is kept for a resume of the same conversation, for a kind that can resume one.
        match mesh.plan_lost_mail(&ledger, &cfg.node_id, &cfg.data_dir, now_ms(), &|kind| {
            sup.resumable(kind)
        }) {
            Ok(_) => {
                mesh.sweep_inboxes(&ledger);
                mesh.tell_lost(now_ms());
            }
            // Operational log, not UI text.
            Err(e) => crate::log_line!(
                "mesh: unread mail of ended runs not planned ({e}); their inboxes stay"
            ),
        }
        // t-12834: after the take-up above, so an agent that kept running keeps the folder its rules name.
        mesh.sweep_socket_folders(|id| ledger.get(id).is_none_or(|e| e.ended));
        let views = sup.list();
        let kept: Vec<_> = taken_up
            .iter()
            .filter_map(|(id, session)| {
                views
                    .iter()
                    .find(|v| v.id == *id && v.running)
                    .map(|v| (id, session, v))
            })
            .collect();
        // ADR-0157 Amendment A: the project folders it could not open, said from its start's `NodeOnline` on.
        events.set_missing_projects(&missing_projects);
        // ADR-0151 Amendment A (t-6046): the root step left after an update, as the program's start configured where to read it.
        if let Some(source) = crate::root_step::configured() {
            events.set_root_step(source.clone());
        }
        // ADR-0019 Amendment A (t-645): the channel it follows, said only when it takes updates from its hub.
        events.set_update_channel(if !crate::updates::supervised_for_updates() {
            ""
        } else if policy.update_preview {
            "preview"
        } else {
            "stable"
        });
        // ADR-0019 Amendment A decision 4 (t-645 step 4): `update.auto`, and why it does nothing when set.
        let (auto, off) = crate::updates::auto_words(
            policy.update_auto,
            policy.update_preview,
            policy.problems.iter().any(|p| p == "unreadable"),
            crate::updates::supervised_for_updates(),
        );
        events.set_update_auto(auto, off);
        let _ = crate::updates::write_auto_state(&cfg.data_dir, auto, off);
        events.node_online_with_runs(&cfg.node_id, kept.iter().map(|(_, _, v)| *v));
        for p in &projects {
            events.checkout_discovered(&cfg.node_id, &p.id, &p.root);
        }
        // `NodeOnline` tells the hub that whatever this node ran before is gone; the agents taken up from the holder are not, so each is
        // said up again after it, as an announcement does (#907).
        for (id, session, v) in kept {
            events.agent_taken_up(v, session.as_ref());
            // #932: its modes, settings and commands as the supervisor holds them, judged again as a report is, so what the
            // window shows matches `skips_permissions_now`.
            events.supervisor_events(&sup.session_events(id), &views);
            let kept_session = ledger.kept_session(id.as_str());
            // ADR-0190 Amendment A (t-11892): a terminal run that said its provider, model and effort in host mode says them again only
            // when they change, or never when its mode was not kept (Amendment D); the hub cleared them on the `AgentStarted` above, and
            // they are said from the ledger: its kept options, config and commands (none is ever recorded for a terminal). An adapter's come from the
            // supervisor (above).
            if !sup.is_adapter_agent(id) {
                for b in kept_session.bodies() {
                    if !matches!(b, Body::AgentAlwaysAllowed(_)) {
                        events.restate(b);
                    }
                }
            }
            // ADR-0101: the kept process still holds its always answers; the hub cleared them on the `AgentStarted` above.
            for a in kept_session.always {
                events.restate(Body::AgentAlwaysAllowed(a));
            }
        }
        // ADR-0060: `resume = auto` brings back, without anyone asking, the interrupted agents of the kinds and folders the owner listed
        // that can continue their own session. In id order, so a helper comes after its parent (a helper whose parent did not come
        // back waits for it, t-13898: [`crate::parked_helpers`]). A refusal leaves the agent offered as before.
        // ADR-0062 item 4: `agora node run --resume auto` brings back every such agent, whatever its kind and folder, unless the
        // policy file has a `resume` line, which always wins (the stricter one). At most AUTO_RESUME_TOTAL at a start, none brought
        // back by itself in the last AUTO_RESUME_COOLDOWN_MS, and AUTO_RESUME_MAX at a time so a machine coming back does not start
        // everything at once: the final worker starts the first round without delaying the socket, then waits AUTO_RESUME_GAP
        // between rounds (each still offered until then; one resumed or started again by hand meanwhile is refused and skipped).
        // ADR-0205: chosen before they are announced, so the announcement says why each other one is not brought back.
        let resume = read_policy(&cfg.data_dir.join(POLICY_FILE)).resume;
        let carry_on = !resume.no_carry_on;
        let interrupted = ledger.interrupted();
        let super::workers::BringBack {
            waiting,
            left,
            late,
            session,
        } = super::workers::bring_back(
            &interrupted,
            &resume,
            cfg.resume_all,
            &structured_kinds,
            now_ms(),
        );
        // Operational log: counts only (a reboot that brought nothing back left no trace of why, 2026-12-10).
        let count = |why: NotBroughtBack| left.iter().filter(|(_, w)| *w == why).count();
        crate::log_line!(
            "resume: {} interrupted at start, {} to bring back (not covered {}, no session {}, in cooldown {}, over the limit {})",
            interrupted.len(),
            waiting.len(),
            count(NotBroughtBack::NotCovered),
            count(NotBroughtBack::NoSession),
            count(NotBroughtBack::Cooldown),
            count(NotBroughtBack::OverLimit)
        );
        if !late.is_empty() {
            crate::log_line!(
                "resume: not brought back, the list of agents could not be written when they ran last: {}",
                late.join(", ")
            );
        }
        if !session.is_empty() {
            crate::log_line!(
                "resume: not brought back, they ended in the moments before the session's end: {}",
                session.join(", ")
            );
        }
        for (id, why) in left {
            ledger.set_not_brought_back(&id, why);
        }
        // ADR-0060: what was running when the node last stopped, offered again (Resume, or Start again in the same folder).
        for e in ledger.interrupted() {
            events.agent_interrupted(&e, sup.offers_resume(&e));
        }
        // t-14149: what a person had stopped is said stopped, as the node that was asked would have said.
        for e in &stopped {
            events.record_exit(
                &AgentId::new(&e.agent_id),
                crate::ledger::STOPPED_ON_REQUEST,
                sup.adapter_kind(&e.kind) == Some(false),
                sup.resumable(&e.kind),
                false,
            );
        }
        mesh.record_local_board_events(true, |bodies| events.record_local_board_bodies(bodies));
        let known_checkouts: Vec<(String, PathBuf)> = projects
            .iter()
            .map(|p| (p.id.clone(), p.root.clone()))
            .collect();

        // Only devices the owner listed in `<data>/trusted-devices` (`agora node trust`) can answer an approval; with
        // none listed every request waits and expires as denied.
        let (verifier, _skipped) = crate::approvals::P256Verifier::load(
            &cfg.data_dir.join(crate::approvals::TRUSTED_DEVICES_FILE),
        );
        let approvals = Arc::new(crate::approvals::NodeApprovals::new(
            &cfg.node_id,
            Box::new(verifier),
        ));
        approvals.follow_trust_file(&cfg.data_dir.join(crate::approvals::TRUSTED_DEVICES_FILE));
        let devices = Arc::new(crate::device_trust::DeviceTrust::new(
            &cfg.node_id,
            &cfg.data_dir.join(crate::approvals::TRUSTED_DEVICES_FILE),
        ));
        approvals.set_device_trust(Arc::clone(&devices));
        let policy_now = read_policy(&cfg.data_dir.join(POLICY_FILE));
        let signed = policy_now.effective_signed_commands();
        // ADR-0041 Amendment C (t-3922): how that set gates typing, said at the start.
        let typing_now = crate::typing::typing_of(&policy_now);
        // The step after t-3740: a `signed_commands` line the node cannot read gates everything that changes something; said once here
        // with its reason code (`agora node typing status` and `agora doctor` say it in words).
        if let Some(unread) = policy_now.signed_unread {
            crate::log_line!(
                "policy: signed_commands cannot be read ({}), gated now: [{}]",
                unread.code(),
                signed.shown().join(", ")
            );
        }
        devices.set_policy_limits(policy_now.device_projects.clone());
        let limits = Arc::new(crate::limits::DeviceLimits::new(policy_now.device_projects));
        // ADR-0061: a device endorsed by a limited device is limited the same way (kept in the trusted-devices file).
        limits.follow_trust_file(&cfg.data_dir.join(crate::approvals::TRUSTED_DEVICES_FILE));
        approvals.set_limits(Arc::clone(&limits));
        // ADR-0028 Amendment A: under `approvals.signed_detail = required` a single decision must name what the person read.
        approvals.require_signed_detail(policy_now.signed_detail_required);
        let grants = Arc::new(
            crate::grants::Grants::new(&cfg.node_id, Arc::clone(&approvals), signed)
                .with_limits(Arc::clone(&limits))
                .with_directory_nonce_file(cfg.data_dir.join("directory-nonces.json"))
                .with_owner_file(cfg.data_dir.join(crate::approvals::TRUSTED_DEVICES_FILE))
                // ADR-0041 Amendment B, A2 (t-3740): `agora node typing ask|free` applies with no restart.
                .with_policy_file(cfg.data_dir.join(POLICY_FILE))
                .with_typing(typing_now),
        );
        // t-15677: one look at the `flow` policy for the steps and the gives, so both say off at the same moment.
        let flows_here = {
            let policy_file = cfg.data_dir.join(POLICY_FILE);
            Arc::new(super::leader_give::SettledFlowPolicy::new(
                Box::new(move || read_policy(&policy_file).flow),
                super::leader_give::FLOW_OFF_FOR,
            ))
        };
        // ADR-0169 (t-6003): before each step of a flow on this node's own board, the owner's statement is checked again (its device
        // still trusted, by this clock) and the machine's `flow` policy is read again; either failing pauses the flow's run.
        {
            let grants = Arc::clone(&grants);
            let policy = Arc::clone(&flows_here);
            mesh.set_flow_guard(Box::new(move |statement, pinned, now| {
                use crate::mesh_server::flow_driver::FlowHalt;
                match policy.look() {
                    super::leader_give::FlowsHere::On(_) => {}
                    super::leader_give::FlowsHere::Unsure => return Err(FlowHalt::PolicyUnsure),
                    super::leader_give::FlowsHere::Off => return Err(FlowHalt::PolicyOff),
                }
                match pinned {
                    None => grants.flow_statement_vouched(statement, now),
                    Some(enable) => grants.flow_specialist_vouched(enable, now),
                }
                .map_err(|_| FlowHalt::Signature)
            }));
            // The flows the owner enabled on this node's own board go on from where the store left them, now that each step is checked.
            if let Err(e) = mesh.spawn_flow_driver() {
                crate::log_line!("flow: the driver did not start: {e}");
            }
        }

        let supervisor = Arc::new(Mutex::new(sup));
        {
            // #1133: a registry kind started through a package runner is started from the hub only by a signed launch.
            let sup = Arc::clone(&supervisor);
            let sup2 = Arc::clone(&sup);
            // ADR-0041 Amendment A: a prompt to an adapter agent does not type into a terminal, so it is gated by its own name.
            grants.set_adapter_check(Box::new(move |agent| {
                sup2.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .is_adapter_agent(&agora_core::AgentId::new(agent))
            }));
            grants.set_signed_start_check(Box::new(move |kind| {
                sup.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .start_needs_signature(kind)
            }));
        }
        {
            let sup = Arc::clone(&supervisor);
            let sup2 = Arc::clone(&sup);
            grants.set_project_resolver(Box::new(move |agent| {
                let s = sup.lock().unwrap_or_else(|e| e.into_inner());
                s.list()
                    .into_iter()
                    .find(|v| v.id.as_str() == agent)
                    .map(|v| v.project)
            }));
            limits.set_project_resolver(Box::new(move |agent| {
                let s = sup2.lock().unwrap_or_else(|e| e.into_inner());
                s.list()
                    .into_iter()
                    .find(|v| v.id.as_str() == agent)
                    .map(|v| v.project)
            }));
        }
        {
            // ADR-0049/0053: where a directory action of a device limited to some projects lands, by the node's own records only: the
            // folders launches confirmed (the same file the launch writes), the registered checkouts, and the ledger for a resume.
            let bindings = cfg.worktree_root.join(crate::directory::BINDINGS_FILE);
            let known: Vec<(String, String, PathBuf)> = projects
                .iter()
                .map(|p| (p.id.clone(), p.name.clone(), p.root.clone()))
                .collect();
            let ledger = Arc::clone(&ledger);
            grants.set_place_resolver(Box::new(move |place| match place {
                crate::grants::Place::Folder(path) => {
                    crate::directory::known_project(&bindings, &known, path)
                }
                crate::grants::Place::Opened(path) => {
                    crate::directory::known_project_at(&bindings, &known, path)
                }
                crate::grants::Place::Agent(agent) => ledger.get(agent).map(|e| e.project_id),
            }));
        }
        // ADR-0212: the cards and flows another hub never hears of, asked for when this machine's log becomes that hub's.
        let board = Arc::downgrade(&mesh);
        events.set_finished_cards(Box::new(move || {
            board
                .upgrade()
                .map(|m| m.finished_local_cards())
                .unwrap_or_default()
        }));
        // What this node says when the hub's record of it cannot be continued (ADR-0054, ADR-0055): see `node_announcer`.
        events.set_announcer(node_announcer(
            cfg.node_id.clone(),
            Arc::clone(&supervisor),
            Arc::clone(&approvals),
            Arc::clone(&ledger),
            known_checkouts,
            Some(Arc::downgrade(&mesh)),
            Box::new(|| {}),
        ));
        // ADR-0089, ADR-0104 C1: the chat history of structured agents on this node's disk; the agents taken up from the holder get
        // theirs back before anything they wrote meanwhile is read (that happens in the supervision tick, which starts below).
        let chat = Arc::new(crate::chat::ChatBoard::saving(transcripts));
        // ADR-0197. The runner is local even when no hub is connected. It stays off unless the owner's policy says `jobs = on` (off by
        // default: the maintainer's word, 2026-12-20), and then until the machine is known to cap a job's memory (or the owner said
        // `jobs.uncapped = on`): that probe runs on a thread of its own, so the node never waits on it to start.
        let runner = Arc::new(crate::jobs::Runner::new());
        mesh.set_jobs(Arc::clone(&runner), Arc::clone(&chat), &events);
        let jobs_runner = Arc::clone(&runner);
        let node_jobs = Arc::clone(&runner);
        // The policy as read once at the start (S2): the supervisor's grant above and the runner here agree.
        let jobs_policy = policy.jobs.clone();
        if !jobs_policy.on {
            runner.stay_off(cfg.data_dir.clone());
        }
        if jobs_policy.on {
            let (sup, chat, data) = (
                Arc::clone(&supervisor),
                Arc::clone(&chat),
                cfg.data_dir.clone(),
            );
            let load = Arc::downgrade(&mesh);
            let identities = LedgerIdentities {
                node: NodeId::new(cfg.node_id.clone()),
                ledger: Arc::clone(&ledger),
            };
            let _ = std::thread::Builder::new()
                .name("agora-jobs-on".into())
                .spawn(move || {
                    let capped =
                        crate::jobs::probe::answer(crate::jobs::probe::can_cap, crate::jobs::probe::PROBE_LIMIT);
                    if !capped && !jobs_policy.uncapped {
                        crate::log_line!("jobs: this machine cannot cap a job's memory; jobs stay off (jobs.uncapped = on runs them)");
                        runner.stay_off(data);
                        return;
                    }
                    let Ok(machine) = agora_platform::machine_stats() else {
                        crate::log_line!("jobs: the machine's figures cannot be read; jobs stay off");
                        runner.stay_off(data);
                        return;
                    };
                    let config = crate::jobs::probe::config(&jobs_policy, &machine, capped, data);
                    let (spawn, run) = crate::jobs::runner::Sources::threads();
                    let place_sup = Arc::clone(&sup);
                    let sources = crate::jobs::runner::Sources {
                        // t-13863: asked before a job is taken and again before it runs, both on threads that may wait.
                        its_folder: Box::new(move |id: &AgentId| {
                            let (view, places) = {
                                let s = place_sup.lock().unwrap_or_else(|e| e.into_inner());
                                (s.list().into_iter().find(|v| &v.id == id && v.running), s.places())
                            };
                            view.is_none_or(|v| {
                                !matches!(places.look(&v.worktree, &v.project), Place::Another | Place::NoAnswer)
                            })
                        }),
                        // The agent as it runs here now: its checkout, its confinement (refused where the level changed since its
                        // launch, as a flow check's), its launch's recipe and its run in the ledger. The supervisor's lock is let go
                        // before the ledger is asked.
                        agent: Box::new(move |id: &AgentId| {
                            // A run taken up from the holder: the level it was launched with, as the session ledger keeps it, asked before
                            // the supervisor's lock is taken.
                            let ledger_level = identities.ledger.launched_level(id.as_str());
                            let (checkout, sandbox, sandbox_refused, recipe) = {
                                let s = sup.lock().unwrap_or_else(|e| e.into_inner());
                                let v = s.list().into_iter().find(|v| &v.id == id && v.running)?;
                                let (sandbox, refused) =
                                    match s.check_confinement(&v.id, &v.project, &v.kind, &v.worktree, ledger_level) {
                                        crate::supervisor::CheckConfinement::Confined(profile, _) => (Some(*profile), false),
                                        crate::supervisor::CheckConfinement::Unconfined => (None, false),
                                        crate::supervisor::CheckConfinement::Refused => (None, true),
                                    };
                                (v.worktree, sandbox, refused, s.job_env(&v.id))
                            };
                            let first_run = crate::mesh_server::AgentIdentities::identity(&identities, id)
                                .filter(|i| &i.agent == id)
                                .map(|i| *i.first_run.as_bytes());
                            Some(crate::jobs::runner::AgentPlace {
                                checkout,
                                sandbox,
                                sandbox_refused,
                                env: recipe.as_ref().map(|r| r.compose(std::env::vars_os())),
                                scrubbed: recipe.map(|r| r.remove).unwrap_or_default(),
                                first_run,
                            })
                        }),
                        // The machine's last reading as the supervision tick wrote it: none, or one too old, holds reserving jobs.
                        machine: Box::new(move || {
                            let reading = load.upgrade().and_then(|m| {
                                m.machine_load().lock().unwrap_or_else(|e| e.into_inner()).machine.clone()
                            });
                            match reading {
                                Some(m) if m.cpus > 0 => crate::job_queue::Machine::Reading {
                                    cpus: m.cpus,
                                    cpu_busy_permille: m.cpu_busy_permille,
                                    available_bytes: m.memory_available_bytes,
                                    at_ms: m.at_ms,
                                },
                                _ => crate::job_queue::Machine::NoReading,
                            }
                        }),
                        redact: Arc::new(move |s: &str| chat.redact_text(s)),
                        now_ms: Box::new(now_ms),
                        spawn,
                        run,
                    };
                    runner.turn_on(config, sources);
                    crate::log_line!("jobs: on");
                });
        }
        // ADR-0161 Amendment B: held weakly, since the supervisor's own threads hold the events that hold this.
        let tools_of = Arc::downgrade(&supervisor);
        events.set_activity(Arc::new(
            crate::activity::Activity::new(Arc::clone(&chat)).with_tools(move || {
                let sup = tools_of.upgrade()?;
                let lines = match sup.try_lock() {
                    Ok(sup) => Some(sup.tool_lines(std::time::Instant::now())),
                    Err(std::sync::TryLockError::Poisoned(p)) => {
                        Some(p.into_inner().tool_lines(std::time::Instant::now()))
                    }
                    Err(std::sync::TryLockError::WouldBlock) => None,
                };
                lines
            }),
        ));
        {
            let mut sup = supervisor.lock().unwrap_or_else(|e| e.into_inner());
            for (id, _) in &taken_up {
                // t-17018: what waited behind its turn waits there again, before a client can queue anything after it.
                let waiting = chat.take_up(id, sup.live_run_id(id), now_ms());
                sup.restore_prompts(id, waiting);
            }
            sup.set_kept_prompts(chat.kept());
        }
        // F519170 (t-13857): an agent this start found interrupted is not taken up, so its conversation was not read, and what waited
        // in it for the person (an open question, a prompt in the queue) waits for nothing now: ended, so the window's pages say so.
        // t-17901: before its prompts' file goes, which says what of it went. The file of one closed now stays until a later start: the
        // closed conversation is written by the writer, which starts after this, and a node that ends before it wrote must find the
        // evidence again (that later start closes nothing more, so its file goes then).
        let mut closed = std::collections::BTreeSet::new();
        for e in ledger.interrupted().into_iter().chain(stopped) {
            if chat.close_waiting(
                &agora_core::AgentId::new(e.agent_id.clone()),
                e.run,
                now_ms(),
            ) {
                closed.insert(e.agent_id);
            }
        }
        if let Some(kept) = chat.kept() {
            kept.sweep(|agent| {
                closed.contains(agent)
                    || taken_up.iter().any(|(id, _)| id.as_str() == agent)
                    || ledger.may_have_forgotten(agent)
            });
        }
        let git_wake = Arc::new(crate::nudge::Nudge::default());
        let git_asked = Arc::new(crate::git_rest::Asked::default());
        // The node's stop flag: its threads end on it, and its control commands and helper starts are refused once it is set (ADR-0104
        // O2).
        let stop = Arc::new(AtomicBool::new(false));
        let list_held = Arc::new(std::sync::atomic::AtomicU8::new(0));
        let supervision_held =
            Arc::new((AtomicBool::new(false), std::sync::atomic::AtomicU64::new(0)));
        let supervise_wake = Arc::new(crate::wake::SuperviseWake::new());
        supervisor
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .set_exit_wake(Arc::clone(&supervise_wake));
        mesh.dispatches().set_wake(Arc::clone(&supervise_wake));
        approvals.set_wake(Arc::clone(&supervise_wake));
        events.set_wake(Arc::clone(&supervise_wake));
        // ADR-0170 (t-5861): this machine's start grants, read back and checked again (fail-closed: a file that does not read drops
        // them all), and the plan readings a granted start is held to.
        let start_grants = {
            let owner = Arc::clone(&grants);
            let verify = move |g: &agora_protocol::v1::StartGrant, at: u64| {
                owner.owner_signed(
                    &g.signer_device_id,
                    &agora_protocol::start_grant::message_of(g),
                    &g.signature,
                    at,
                )
            };
            let (kept, dropped) = crate::start_grants::StartGrants::load(
                &cfg.node_id,
                &cfg.data_dir,
                now_ms(),
                &verify,
            );
            for d in dropped {
                // t-6456: the grants' starts of the last hour could not be read back: each grant's hour counts as full from now.
                if d.reason == "starts_file" {
                    crate::log_line!(
                        "start grants: starts of the last hour unreadable: each hour counted full"
                    );
                    continue;
                }
                crate::log_line!(
                    "start grants: dropped {}: {}",
                    if d.project_id.is_empty() {
                        "every grant"
                    } else {
                        d.project_id.as_str()
                    },
                    d.reason
                );
            }
            Arc::new(Mutex::new(kept))
        };
        let plan_readings = Arc::new(Mutex::new(crate::start_grants::PlanReadings::default()));
        // ADR-0057: agents may ask to start helpers; every start needs a decision a trusted device signed, or (ADR-0170) the owner's
        // start grant for the asker's project.
        let spawner = Arc::new(
            crate::spawn::Spawner::new(
                &cfg.node_id,
                &cfg.worktree_root,
                Arc::clone(&supervisor),
                Arc::clone(&approvals),
                Some(Arc::clone(&events)),
                Arc::clone(&chat),
            )
            .with_git_wake(Arc::clone(&git_wake))
            .with_stopping(Arc::clone(&stop))
            .with_start_grants(crate::spawn::Granting {
                grants: Arc::clone(&start_grants),
                owner: Arc::clone(&grants),
                plans: Arc::clone(&plan_readings),
                // The mesh server holds the spawner (`set_helpers`), so the spawner holds it weakly.
                leader: {
                    let mesh = Arc::downgrade(&mesh);
                    Box::new(
                        move |project: &str, node: &str, agent: &AgentId, run: [u8; 16]| {
                            mesh.upgrade()
                                .is_some_and(|m| m.is_bound_leader(project, node, agent, run))
                        },
                    )
                },
            }),
        );
        // ADR-0119: starts other machines ask for, as the owner's policy allows.
        spawner.set_remote_helpers(policy.remote_helpers && policy.mesh_remote);
        // t-3777 (agora-ac): a typing or command grant never takes the id of a live standing grant for another machine's starts.
        {
            let spawner = Arc::downgrade(&spawner);
            grants.set_remote_grant_check(Box::new(move |id| {
                spawner
                    .upgrade()
                    .is_some_and(|s| s.holds_remote_grant(id, crate::grants::now_ms()))
            }));
        }
        // ADR-0169 decision 4 (t-6004 S4b-2): this machine's flow checks, which its broker's runner (S3b) and the hub (S3d) start. The
        // mesh keeps them, so what they read of the mesh is held weakly; each source is read again at every request.
        {
            let policy = Arc::clone(&flows_here);
            let holder_mesh = Arc::downgrade(&mesh);
            let vouch_mesh = Arc::downgrade(&mesh);
            let node_id = cfg.node_id.clone();
            let (holds_mesh, holds_sup, holds_node) = (
                Arc::downgrade(&mesh),
                Arc::clone(&supervisor),
                cfg.node_id.clone(),
            );
            let (vouching, spending) = (Arc::clone(&grants), Arc::clone(&grants));
            let sup = Arc::clone(&supervisor);
            let check_ledger = Arc::clone(&ledger);
            let board = Arc::clone(&chat);
            let checks = crate::flow_checks::FlowChecks::new(
                crate::flow_checks::Sources {
                    policy: Box::new(move || match policy.look() {
                        super::leader_give::FlowsHere::Unsure => crate::flow_checks::UNSURE,
                        super::leader_give::FlowsHere::On(on) if on.checks() => "give_and_check",
                        super::leader_give::FlowsHere::On(_) => "give",
                        super::leader_give::FlowsHere::Off => "off",
                    }),
                    in_force: mesh.flows_in_force(),
                    vouched: Box::new(move |s, now| match vouch_mesh.upgrade() {
                        Some(m) => m.vouch_flow(&vouching, s, now),
                        None => vouching.flow_statement_vouched(s, now),
                    }),
                    holder: Box::new(move |agent, project, task, flow| {
                        // The board's holder first (ADR-0169 Amendment K: or, on a shared board, the agent that reported the card itself
                        // while the check's very flow binds it), with the mesh's lock let go before the supervisor's is taken.
                        if !holder_mesh
                            .upgrade()
                            .is_some_and(|m| m.flow_holder_is(project, task, agent, flow))
                        {
                            return Err("checkout");
                        }
                        let held = agora_core::AgentId::new(agent);
                        // Amendment E: a run taken up from the holder has its level in the session ledger, asked before the
                        // supervisor's lock is taken.
                        let ledger_level = check_ledger.launched_level(held.as_str());
                        let s = sup.lock().unwrap_or_else(|e| e.into_inner());
                        let v = s
                            .list()
                            .into_iter()
                            .find(|v| {
                                v.id == held
                                    && v.running
                                    && agora_core::same_project(&v.project, project)
                            })
                            .ok_or("checkout")?;
                        // A holder the owner pinned runs exactly the pinned run (ADR-0185 step 09b).
                        if !holder_mesh.upgrade().is_none_or(|m| {
                            m.holds_pinned_run(project, &node_id, held.as_str(), v.run_id)
                        }) {
                            return Err("checkout");
                        }
                        let (sandbox, git_file) = match s.check_confinement(
                            &v.id,
                            &v.project,
                            &v.kind,
                            &v.worktree,
                            ledger_level,
                        ) {
                            crate::supervisor::CheckConfinement::Confined(profile, file) => {
                                (Some(*profile), file)
                            }
                            crate::supervisor::CheckConfinement::Unconfined => (None, None),
                            crate::supervisor::CheckConfinement::Refused => {
                                return Err("confinement")
                            }
                        };
                        let places = s.places();
                        drop(s);
                        // t-13863: no check runs in a folder that is another project's by now.
                        if matches!(
                            places.look(&v.worktree, &v.project),
                            Place::Another | Place::NoAnswer
                        ) {
                            return Err("checkout");
                        }
                        Ok(crate::flow_checks::Holder {
                            checkout: v.worktree,
                            sandbox,
                            git_file,
                            run: v.run_id,
                        })
                    }),
                    // t-10412: the same look as `holder`, asked again while a check runs: the board's holder is still this agent, running in
                    // the project, and (for a pinned flow) still on the pinned run. An unpinned flow, another agent and another machine always pass the pin
                    // (`holds_pinned_run`, tested in mesh_server/hub_team.rs), so the common case is never ended here. The supervisor's lock is held
                    // for the `list()` clone only, never across the mesh's looks. The watcher ends a check after several misses in a row. A project
                    // whose board changes hands during a check (`flow_task_holder` reads the other board) may also end it: that is a new writer.
                    holds: Box::new(move |agent, project, task, flow| {
                        let Some(m) = holds_mesh.upgrade() else {
                            return false;
                        };
                        if !m.flow_holder_is(project, task, agent, flow) {
                            return false;
                        }
                        let held = agora_core::AgentId::new(agent);
                        let run = holds_sup
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .list()
                            .into_iter()
                            .find(|v| {
                                v.id == held
                                    && v.running
                                    && agora_core::same_project(&v.project, project)
                            })
                            .map(|v| v.run_id);
                        run.is_some()
                            && m.holds_pinned_run(
                                project,
                                &holds_node,
                                held.as_str(),
                                run.flatten(),
                            )
                    }),
                    spend: Box::new(move |run_id, until| {
                        spending.spend_flow_run(run_id, until, crate::grants::now_ms())
                    }),
                    redact: Box::new(move |text| board.redact_text(text)),
                    path: std::env::var_os("PATH"),
                    home: crate::usage_files::home_dir().map(PathBuf::into_os_string),
                },
                crate::grants::now_ms,
            );
            mesh.set_flow_checks(Arc::new(checks));
        }
        // ADR-0122: shared items, verified here with this node's own trust before any is used.
        // ADR-0088: a suggested port becomes `PreviewSuggested`, bounded per agent, whether the agent said it (`preview_suggest`) or
        // the node noticed it (Amendment B).
        let suggestions = {
            let say = Arc::clone(&events);
            Arc::new(crate::preview::Suggestions::new(Box::new(
                move |agent, port, note| {
                    say.preview_suggested(agent, port, note);
                },
            )))
        };
        let shared = Arc::new(crate::shared_items::SharedItems::open(
            &cfg.data_dir,
            &cfg.node_id,
            Arc::clone(&approvals),
            policy.share.clone(),
        ));
        // ADR-0122 Amendment B: Codex agents read their shared skills from a plugin of theirs in the Codex home they see.
        shared.set_codex_home(crate::shared_items::codex_home(
            std::env::var_os("CODEX_HOME"),
            crate::usage_files::home_dir(),
        ));
        {
            // ADR-0133 decision 2: the holder's agents were taken up above; a binding kept on disk comes back only for the same run
            // (the supervisor's list is read and let go before the shared items' lock is taken).
            let agents = supervisor.lock().unwrap_or_else(|e| e.into_inner()).list();
            // ADR-0199: only the agents taken up from the holder keep their image files, and those left in it (t-18809).
            let attachments = crate::attachments::Store::new(cfg.data_dir.clone());
            attachments.sweep(|id| {
                runs_on.contains(id)
                    || agents.iter().any(|a| a.running && a.id.as_str() == id)
                    || ledger.may_have_forgotten(id)
            });
            let _ = events.attachments.set(attachments);
            // ADR-0122 Amendment B decision 6: a Codex plugin folder this node wrote for an agent it no longer has goes.
            shared.sweep_codex_plugins(|id| {
                runs_on.contains(id)
                    || agents.iter().any(|v| v.id.as_str() == id)
                    || ledger.may_have_forgotten(id)
            });
            let running: Vec<(String, [u8; 16], String, String)> = agents
                .into_iter()
                .filter(|v| v.running)
                .filter_map(|v| Some((v.id.as_str().to_string(), v.run_id?, v.project, v.kind)))
                .collect();
            shared.recover(&running);
            // ADR-0122 decision 7: a run the holder kept was given what its start said, and not given what it said it was not
            // (Amendment B decision 7; the ledger kept both), so the announcements from now on say it too.
            for (id, ..) in &running {
                if taken_up.iter().any(|(t, _)| t.as_str() == id) {
                    if let Some(e) = ledger.get(id) {
                        shared.restore_given(id, shared_refs(&e.shared_items));
                        shared.restore_not_given(id, not_given_refs(&e.shared_not_given));
                    }
                }
            }
            let _ = shared_runs.set(Arc::clone(&shared));
        }
        {
            // ADR-0122 step 3b: each launch gets the shared MCP servers in its scope, judged again and with this node's own secrets.
            let for_hook = Arc::clone(&shared);
            // Weak: the supervisor keeps this hook, and a strong mesh here would keep the mesh (and every agent's socket) alive
            // after the node is dropped.
            let mesh_for_hook = Arc::downgrade(&mesh);
            supervisor
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                // Called under the supervisor's lock; it takes the approvals' trust lock under it (re-judging), and nothing in
                // approvals ever calls back into the supervisor, so the order holds.
                .set_shared_hook(Box::new(move |id, project, kind, servers, skills| {
                    let agent = id.as_str();
                    // What an earlier launch was given never stays: this launch says its own.
                    for_hook.forget_given(agent);
                    let servers = if servers {
                        let socket = mesh_for_hook.upgrade()?.socket_path(id);
                        for_hook.servers_for(agent, project, kind, &socket)
                    } else {
                        Vec::new()
                    };
                    let layout = skills.as_ref().map(|s| s.layout);
                    // ADR-0134 (t-6641): a Codex run in an account folder takes its skills in that folder's plugin cache.
                    if let Some(s) = &skills {
                        for_hook.set_launch_codex_home(agent, s.home.clone());
                    }
                    let given_skills = match &skills {
                        Some(s) => for_hook.skills_for(agent, project, kind, s.layout, s.loads),
                        // ADR-0155 point 11 (t-2983): a kind in the mesh that takes no skills names those of its scope as not given.
                        None => {
                            for_hook.skills_not_taken(agent, project, kind);
                            Vec::new()
                        }
                    };
                    Some(crate::supervisor::SharedGiven {
                        servers_file: for_hook.agent_file(agent),
                        servers,
                        skills_dir: layout
                            .and_then(|l| for_hook.skills_dir_for(agent, l))
                            .unwrap_or_else(|| for_hook.skills_dir(agent)),
                        skills: given_skills,
                    })
                }));
            // ADR-0122 Amendment B decision 5: a Codex version is probed once before its agents get skills from its plugin cache.
            let for_probe = Arc::clone(&shared);
            supervisor
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .set_skills_probe(Box::new(move |program, flag| {
                    for_probe.codex_skills_load(program, flag)
                }));
            // ADR-0133 decision 2: a restart of an agent taken up from the holder is pointed at the servers' file and skills kept for
            // it, whose launch ids `recover` brought back, instead of being given new ones.
            let for_kept = Arc::clone(&shared);
            supervisor
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .set_kept_shared_hook(Box::new(move |id, layout| {
                    (
                        for_kept.kept_servers_file(id.as_str()),
                        layout
                            .and_then(|l| for_kept.skills_dir_for(id.as_str(), l))
                            .unwrap_or_else(|| for_kept.skills_dir(id.as_str())),
                    )
                }));
            // ADR-0122: a restart after a crash reuses the first launch's arguments; what was revoked since is taken out first, and the
            // skills folder is written again with only what is still given (M8.4).
            let for_restart = Arc::clone(&shared);
            supervisor
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .set_restart_shared_hook(Box::new(move |id, project, kind, layout| {
                    for_restart.prune_for_restart(id.as_str(), project, kind, layout);
                }));
            // The holder preserves the process but not its launch arguments. Revalidate the original
            // revision before each automatic restart, including the first after a handoff.
            let pins = Arc::clone(&shared);
            let records = Arc::clone(&ledger);
            let owners = Arc::clone(&grants);
            supervisor
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .restart_prompt_hook = Some(Box::new(move |id, project, kind| {
                let Some(e) = records
                    .get(id.as_str())
                    .filter(|e| !e.prompt_revision.is_empty())
                else {
                    return Ok(None);
                };
                pins.pinned_prompt(&owners, &e.prompt_revision, project, kind)
                    .map(Some)
                    .ok_or_else(|| crate::supervisor::SupervisorError::UnknownKind(kind.into()))
            }));
            events.set_shared(Arc::clone(&shared));
            // ADR-0133 decision 4: the bridge reaches the network from the agent's own process, so not for an agent kept off it.
            shared.set_sandboxes(policy.sandbox.clone());
            // A start that fails after the launch hook ran also drops what it was given: its servers' file, its skills, its launch ids.
            let for_abort = Arc::clone(&mesh);
            let shared_abort = Arc::clone(&shared);
            let abort_ledger = Arc::clone(&ledger);
            supervisor
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .set_abort_hook(Box::new(move |id| {
                    for_abort.start_failed(id, &abort_ledger);
                    shared_abort.agent_ended(id.as_str());
                }));
            // ADR-0088: an agent's `preview_suggest` becomes `PreviewSuggested`, bounded per agent; the node's own notice
            // (Amendment B) goes through the same limits.
            mesh.set_preview_suggest(
                Arc::clone(&suggestions) as Arc<dyn crate::mesh_server::PreviewSuggest>
            );
            // ADR-0122 Amendment A: a shared server that names a secret gets it from this node's store, through its launcher.
            let store = crate::credentials::SecretStore::in_data(&cfg.data_dir);
            shared.set_secrets(Box::new(move |name| {
                store.get(name).map(|s| s.expose().to_string())
            }));
            mesh.set_shared_launch(Arc::clone(&shared) as Arc<dyn crate::mesh_server::SharedLaunch>);
        }
        mesh.set_helpers(Arc::clone(&spawner) as Arc<dyn crate::mesh_server::Helpers>);
        mesh.set_take_next_gate(Arc::new(RunGate {
            supervisor: Arc::clone(&supervisor),
            spawner: Arc::downgrade(&spawner),
        }));
        // ADR-0196 (B): the agents' open offers, made on their sockets and taken by the person through the hub.
        let open_urls = Arc::new(Mutex::new(crate::open_url::Offers::default()));
        // ADR-0200 layer 1: the agents' open permission questions, answered from the window through their waiting hooks.
        let hook_asks = Arc::new(crate::hook_ask::HookAsks::new(
            Arc::clone(&approvals),
            Arc::clone(&events) as Arc<dyn crate::hook_ask::CardEvents>,
        ));
        // t-12337: `session-switches.log`, written by the hooks' verified switches and by the loop's moved conversations.
        let switch_audit = Arc::new(Mutex::new(()));
        // ADR-0190 Amendment C: the version 3 hosts' approval cards, answered over their prompts' held connections.
        let host_asks = Arc::new(crate::host_ask::HostAsks::new(
            Arc::clone(&approvals),
            Arc::clone(&events) as Arc<dyn crate::hook_ask::CardEvents>,
        ));
        // ADR-0118: a terminal agent's hooks report its state over its own socket; the supervisor judges each report.
        mesh.set_state_reports(Arc::new(HookReports {
            chat: Arc::clone(&chat),
            data_dir: cfg.data_dir.clone(),
            switch_audit: Arc::clone(&switch_audit),
            supervisor: Arc::clone(&supervisor),
            events: Arc::clone(&events),
            // ADR-0175 decision 1: the run's mail, asked by its hooks (weak: the server holds this taker).
            mesh: Arc::downgrade(&mesh),
            host_words: Mutex::default(),
            refusals: Mutex::default(),
            open_urls: Arc::clone(&open_urls),
            approvals: Arc::clone(&approvals),
            asks: Arc::clone(&hook_asks),
            host_asks: Arc::clone(&host_asks),
        }));
        // ADR-0088: the node's own ports, where a home laid out the default way writes them (`<home>/hub/listen`, `<home>/link/url`,
        // `<home>/link/panel-port`, home being the data folder's parent).
        let previews = Arc::new(crate::preview::Previews::new(
            cfg.data_dir
                .parent()
                .map(crate::preview::default_sources)
                .unwrap_or_default(),
        ));
        previews.set_port_policy(policy.preview_ports.clone());
        // ADR-0088 Amendment B: the ports agents start listening on, suggested by the node itself while the owner leaves it on.
        let preview_notice = if previews.notices_ports() {
            let (sup, previews, suggestions, events, stop) = (
                Arc::clone(&supervisor),
                Arc::clone(&previews),
                Arc::clone(&suggestions),
                Arc::clone(&events),
                Arc::clone(&stop),
            );
            Some(
                std::thread::Builder::new()
                    .name("agora-preview-notice".into())
                    .spawn(move || notice_ports(&sup, &previews, &suggestions, &events, &stop))?,
            )
        } else {
            None
        };
        // ADR-0196 (D2): the real browsers in the agents' trees, said as they start and end (never their pages or environment).
        let browsers = Arc::new(Mutex::new(crate::browser_notice::Browsers::default()));
        let browser_notice = if agora_platform::BROWSERS_SUPPORTED {
            let (sup, browsers, events, stop) = (
                Arc::clone(&supervisor),
                Arc::clone(&browsers),
                Arc::clone(&events),
                Arc::clone(&stop),
            );
            Some(
                std::thread::Builder::new()
                    .name("agora-browser-notice".into())
                    .spawn(move || notice_browsers(&sup, &browsers, &events, &stop))?,
            )
        } else {
            None
        };
        let updates = Arc::new(crate::updates::Updates::new(
            &cfg.node_id,
            Arc::clone(&grants),
            &cfg.data_dir,
            policy.update_preview,
            Some(Arc::clone(&events)),
        ));
        updates.set_key_file(agora_adapters::package::agora_home().join("release-key"));
        // ADR-0142 Amendment B: the first-party agent list the hub hands on, asked for once a day and kept beside the release key.
        updates.set_agent_home(agora_adapters::package::agora_home());
        updates.spawn_agent_list();
        // ADR-0019 Amendment A decision 4 (t-645 step 4): `update.auto`'s schedule, when the policy sets it at this start.
        updates.set_policy_file(cfg.data_dir.join(POLICY_FILE));
        if policy.update_auto != UpdateAuto::Off {
            updates.spawn_auto();
        }
        // ADR-0150: each live agent's own session files, kept by the supervision thread for `AgentLastReply`.
        let reply_files = Arc::new(crate::last_reply::ReplyFiles::default());
        // ADR-0142: installs from the owner's signed list in `<AGORA_HOME>`, as `agora agent install` keeps them.
        let installs = Arc::new(
            crate::agent_installs::Installs::new(
                agora_adapters::package::agora_home(),
                cfg.node_id.clone(),
                policy.install_off,
                Some(Arc::clone(&events)),
            )
            .with_policy_file(cfg.data_dir.join(POLICY_FILE)),
        );
        let agent_versions = {
            let sup = Arc::clone(&supervisor);
            let store = crate::credentials::SecretStore::in_data(&cfg.data_dir);
            let board = Arc::clone(&chat);
            Arc::new(crate::agent_versions::AgentVersions::new(
                agora_adapters::package::agora_home(),
                cfg.data_dir.clone(),
                installs.busy_slot(),
                Arc::new(move || {
                    let (mut candidates, mut scrub) = sup
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .version_candidates();
                    match store.stored().names() {
                        Some(names) => scrub.extend(names),
                        // Which names to keep from a program is not known: none is run for its version now.
                        None => candidates.iter_mut().for_each(|c| c.update = None),
                    }
                    (candidates, scrub)
                }),
                Arc::new(move |text| board.redact_text(text)),
            ))
        };
        // ADR-0166: an agent's own updater, sharing the installs' one slot and the machine's install lock. Its output lines wait in the
        // event sink for a hub link that agreed `agent.self_update.v1` (step 3).
        let self_updates = {
            let sup = Arc::clone(&supervisor);
            let lines = Arc::clone(&events);
            let board = Arc::clone(&chat);
            let store = crate::credentials::SecretStore::in_data(&cfg.data_dir);
            let versions = Arc::clone(&agent_versions);
            Arc::new(
                crate::self_updates::SelfUpdates::new(
                    cfg.node_id.clone(),
                    agora_adapters::package::agora_home(),
                    cfg.data_dir.clone(),
                    installs.busy_slot(),
                    Some(Arc::clone(&events)),
                    Arc::new(move |kind: &str| {
                        sup.lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .self_update_view(kind)
                    }),
                    Arc::new(move |text: &str| board.redact_text(text)),
                    Arc::new(move || store.stored().names()),
                )
                .with_policy_file(cfg.data_dir.join(POLICY_FILE))
                .with_finished(Arc::new(move |event, path| versions.record(event, path)))
                .with_output(Arc::new(move |line| lines.push_self_update_line(line))),
            )
        };
        self_updates.finish_interrupted();
        // ADR-0171: new folders and clones from the Start an agent dialog, kept out of the node's own folders as a folder listing is.
        // Their progress lines go to the hub link while it agreed on `git.clone.v1`, else nowhere.
        let clones = {
            let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
            let worktree_root = canon(&cfg.worktree_root);
            let protected = crate::clones::Protected {
                home: crate::usage_files::home_dir().map(|h| canon(&h)),
                node_home: worktree_root
                    .parent()
                    .map_or_else(|| worktree_root.clone(), Path::to_path_buf),
                worktree_root,
            };
            Arc::new(
                crate::clones::Clones::new(
                    cfg.node_id.clone(),
                    cfg.data_dir.clone(),
                    protected,
                    Some(Arc::clone(&events)),
                )
                .with_policy_file(cfg.data_dir.join(POLICY_FILE))
                .with_output({
                    // Kept for the hub link only while it agreed on `git.clone.v1` (step 2b).
                    let events = Arc::clone(&events);
                    Arc::new(move |line| events.push_clone_line(line))
                })
                // t-5890 step 3: a member's device acts only in a folder of its projects, judged again by the parent's open handle.
                .with_opened_check({
                    let grants = Arc::clone(&grants);
                    Arc::new(move |authorization, real| {
                        grants.opened_folder_allowed(authorization, real)
                    })
                }),
            )
        };
        clones.finish_interrupted();
        // ADR-0146 (t-6185): whether the connected hub agreed on `github.action-receipts.v1`, recorded by the hub link and read by the
        // GitHub preparation.
        let receipts_hub = Arc::new(crate::quota_routes::HubAgreement::default());
        events.set_github_receipts(Arc::clone(&receipts_hub));
        // t-13898: the helpers the start refused for their parent wait for it, for an hour from the start.
        let parked_helpers = Arc::new(crate::parked_helpers::ParkedHelpers::new(
            began,
            crate::parked_helpers::WAIT,
        ));
        let mut ctx = ControlContext::new(
            Arc::clone(&supervisor),
            projects,
            cfg.worktree_root.clone(),
            cfg.node_id.clone(),
            Some(Arc::clone(&events)),
            Some(Arc::clone(&mesh)),
            Some(Arc::clone(&approvals)),
            Arc::clone(&chat),
        )
        .with_hook_asks(Arc::clone(&hook_asks))
        .with_host_asks(Arc::clone(&host_asks))
        .with_manifests_dir(cfg.manifests_dir.clone())
        .with_rule_updates(
            policy
                .manifest_updates
                .then(agora_adapters::package::agora_home),
        )
        .with_default_login(cfg.data_dir.clone(), Arc::clone(&grants))
        .with_local_review_grants(Arc::clone(&grants))
        .with_message_keys(&cfg.data_dir)
        .with_reply_files(Arc::clone(&reply_files))
        .with_git_wake(Arc::clone(&git_wake))
        .with_git_asked(Arc::clone(&git_asked))
        .with_spawner(Arc::clone(&spawner))
        .with_ledger(Arc::clone(&ledger))
        .with_parked_helpers(Arc::clone(&parked_helpers))
        .with_show_secret(read_policy(&cfg.data_dir.join(POLICY_FILE)).show_secret)
        // ADR-0156 slice 3 (t-3205 S4b): a task handed on here fetches its checkpoint only under the machine's own policy.
        .with_checkpoint_fetch(policy.checkpoint_fetch, cfg.data_dir.clone())
        .with_previews(Arc::clone(&previews))
        .with_open_urls(open_urls, cfg.data_dir.clone())
        .with_browsers(Arc::clone(&browsers))
        .with_github_actions(
            cfg.data_dir.clone(),
            Arc::clone(&stop),
            Arc::clone(&receipts_hub),
        )
        .with_installs(installs)
        .with_self_updates(self_updates)
        .with_agent_versions(agent_versions)
        // ADR-0067 Amendment A3: answers only while the program installed a runner (`remote_access::install`) and the policy allows it.
        .with_remote_access(Arc::new(crate::remote_access::Service::new(
            Arc::clone(&grants),
            cfg.data_dir.clone(),
            cfg.node_id.clone(),
        )))
        // ADR-0067 Amendment B: the public name of a proxy, likewise only with an installed runner (`remote_proxy::install`).
        .with_remote_proxy(Arc::new(crate::remote_proxy::Service::new(
            Arc::clone(&grants),
            cfg.data_dir.clone(),
            cfg.node_id.clone(),
        )))
        .with_clones(clones)
        .with_pauses(&cfg.data_dir)
        .with_gh_connect(&cfg.data_dir, cfg.data_dir.join(POLICY_FILE))
        .with_stopping(Arc::clone(&stop))
        // ADR-0019 Amendment A (t-601): updates from the hub, at a person's signature, from the channel the policy follows.
        .with_updates(Arc::clone(&updates))
        // t-606: an ACP agent nobody signed in waits for the owner's sign-in from the window.
        .with_sign_ins(Arc::new(crate::sign_ins::SignIns::new(Some(Arc::clone(
            &events,
        )))));
        if let Some((token, file)) = control_token {
            ctx = ctx.with_control_token(token, file);
        }
        // ADR-0156 decision 1 (t-2154): the owner's quota groups only on a machine whose own policy shares its plan limits.
        let quota_groups = policy.quota_share_to_projects.then(|| {
            Arc::new(crate::quota_groups::QuotaGroups::open(
                &cfg.data_dir,
                Arc::clone(&grants),
            ))
        });
        if let Some(g) = &quota_groups {
            ctx = ctx.with_quota_groups(Arc::clone(g));
        }
        // ADR-0155 slice 2 (t-2128 S7b): the hub's team statements of shared projects, kept in the data folder across restarts and
        // taken only on the hub link (the uplink answers them through the mesh).
        // The projects it is started with first, then those the owner confirmed a folder of by a start (t-19118), up to the limit.
        let teams = crate::mesh_server::hub_team::HubTeams::open(
            &cfg.data_dir,
            Arc::clone(&grants),
            ctx.projects.iter().map(|p| p.id.as_str()),
        );
        for project in ctx.confirmed_projects() {
            teams.met(&project);
        }
        mesh.set_hub_statements(Arc::new(teams));
        // ADR-0156 slice 1: whether the connected hub agreed on `usage.quota_routes.v1`. The hub link offers the capability and records
        // the hub's answer only on a machine that shares its plan limits; elsewhere it stays 0 and no route row goes out.
        let quota_routes_hub = Arc::new(crate::quota_routes::HubAgreement::default());
        if quota_groups.is_some() {
            events.set_quota_routes(Arc::clone(&quota_routes_hub));
        }
        // ADR-0173 (t-5974): whether the connected hub agreed on `workspace.held_notice.v1`. The hub link offers it and records the
        // answer only while the machine's `workspace.held_notice` is on; elsewhere nothing is looked at.
        let held_hub = Arc::new(crate::quota_routes::HubAgreement::default());
        if policy.held_notice {
            events.set_held_notice(Arc::clone(&held_hub));
        }
        let ctx = ctx.shared();
        let git_paused = Arc::clone(&ctx.git_paused);
        // ADR-0155 slice 2 (t-2128): a leader's `task_give` is carried out through this control context, under `team.leader_give`.
        // ADR-0169 (t-6003 S3b-3b): a flow's give on this node's own board goes through it too, under `flow` and the same rates.
        let gives = Arc::new(super::leader_give::ControlGives {
            ctx: Arc::downgrade(&ctx),
            policy: policy.leader_give,
            rates: std::sync::Mutex::new(super::leader_give::Rates::default()),
            flow_policy: flows_here,
            rounds: Default::default(),
        });
        mesh.set_leader_gives(Arc::clone(&gives) as Arc<dyn crate::mesh_server::LeaderGives>);
        mesh.set_flow_gives(gives);
        // ADR-0156 slice 3 (t-3205 S8b step 2c-2): the hub's board handed a task on from an agent here: its prompts are dropped.
        mesh.set_task_prompts(Arc::new(crate::control::ControlPrompts {
            ctx: Arc::downgrade(&ctx),
        }));
        // t-606 review: pending sign-ins whose time is over end on the supervision tick, not on a sleeping thread each.
        let sign_ins_tick = ctx.sign_ins.clone();
        // The interrupted agents chosen at the announcement above; the final worker starts their first round once startup succeeds.
        let waiting = Arc::new(Mutex::new(waiting));
        let none_waits = |waiting: &super::workers::Waiting| {
            waiting.lock().unwrap_or_else(|e| e.into_inner()).is_empty()
        };
        let resume_ctx = Arc::clone(&ctx);
        let mail_ctx = Arc::clone(&ctx);
        let commands = Arc::clone(&ctx);
        let server = ControlServer::start(&cfg.socket, ctx)?;
        // t-13820: an update that keeps a machine away for long says here where the time went.
        crate::log_line!(
            "start: {:.1} s until the control socket, {:.1} s of it for {} kept agents",
            began.elapsed().as_secs_f32(),
            taking_up.as_secs_f32(),
            taken_up.len()
        );

        let ticker = {
            let (sup, ev, stop, node_id, mesh, approvals, chat, spawner) = (
                Arc::clone(&supervisor),
                Arc::clone(&events),
                Arc::clone(&stop),
                cfg.node_id.clone(),
                Arc::clone(&mesh),
                Arc::clone(&approvals),
                Arc::clone(&chat),
                Arc::clone(&spawner),
            );
            let shared_tick = Arc::clone(&shared);
            // ADR-0200 layer 1: the agents' open permission questions, ended by what the agents do and by their cards' time.
            let hook_asks_tick = Arc::clone(&hook_asks);
            // ADR-0190 Amendment C: the hosts' approval cards, ended by their runs, the hub link and their time.
            let host_asks_tick = Arc::clone(&host_asks);
            let ledger_tick = Arc::clone(&ledger);
            let pauses = Arc::clone(sup.lock().unwrap_or_else(|e| e.into_inner()).pauses());
            let audit_tick = crate::moved_sessions::MoveAudit::new(
                cfg.data_dir.clone(),
                Arc::clone(&switch_audit),
            );
            let spawned_tick = Arc::clone(&spawn_record);
            let held_tick = Arc::clone(&supervision_held);
            let wake_tick = Arc::clone(&supervise_wake);
            let list_held_tick = Arc::clone(&list_held);
            // ADR-0136: what the machine's figures need: the node's data folder and worktree folder (to mark their disks), and the
            // workspaces' size.
            let workspaces_tick = Arc::clone(&workspaces);
            let data_dir_tick = cfg.data_dir.clone();
            // ADR-0156 slice 1: route rows only while the machine's key is on (the groups exist only then) and the hub agreed.
            let route_groups = quota_groups.clone();
            let route_hub = Arc::clone(&quota_routes_hub);
            let plans_tick = Arc::clone(&plan_readings);
            let start_grants_tick = Arc::clone(&start_grants);
            std::thread::Builder::new()
                .name("agora-supervise".into())
                .spawn(move || {
                    let mut reported = (u32::MAX, u32::MAX);
                    let mut reported_memory = 0u64;
                    let mut idle_memory = IdleMemory::default();
                    let mut memory_checked = Instant::now();
                    let mut machine = crate::machine::MachineGate::default();
                    // ADR-0197 (t-11275): what each running agent uses, read every `READ_EVERY_MS`; said to the hub only while it agreed on
                    // it, and kept for `machine_load` (with the machine's last reading) either way.
                    let mut resources = crate::agent_resources::Sampler::default();
                    let mut machine_at_ms = 0u64;
                    let mut told = false;
                    let mut job_resources = crate::agent_resources::Sampler::default();
                    let mut jobs_told = false;
                    let mut resources_read: Option<Instant> = None;
                    let mut scope_memos = std::collections::HashMap::new();
                    // F519060 (t-13705): what the node before read of each running agent's usage files, so an agent taken up goes on
                    // from there instead of counting them again; kept again below each time usage counted is logged.
                    let kept_path = data_dir_tick.join(crate::usage_files::KEPT_FILE);
                    let mut usage = crate::usage_files::UsageWatcher::default().with_kept(
                        crate::usage_files::read_kept(&kept_path),
                        crate::usage_files::file_time_ms(&kept_path).unwrap_or(0),
                    );
                    let mut kept_at = Instant::now();
                    // The agents the supervisor knew at the last tick; `None` before the first, when every kept read stays (a stop
                    // before it keeps them all).
                    let mut alive_usage: Option<std::collections::HashSet<agora_core::AgentId>> =
                        None;
                    let mut reply_known = std::collections::HashMap::new();
                    // ADR-0091: the plan windows a tool reports in the same files, sent when they change.
                    let mut quota = crate::usage_quota::QuotaGate::new(node_id.as_str());
                    // ADR-0091 Amendment A: the tools' own commands that print their plan windows, run off this loop.
                    let quota_commands =
                        crate::quota_command::QuotaCommands::new(crate::usage_files::home_dir());
                    // ADR-0156 slice 1 (notes 8, 9): the same readings resolved to owner routes when observed, and which agreeing
                    // Welcome was last told the rows.
                    let mut routes = crate::quota_routes::RouteGate::new();
                    let mut routes_told = 0u64;
                    // ADR-0156 note 9 (t-10725): the node's own sight of its default logins (keyed hashes, kept on this node).
                    let logins = crate::login_identity::LoginIdentities::new(
                        &data_dir_tick,
                        crate::usage_files::home_dir(),
                    );
                    let accounts = sup
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .account_store();
                    let mut sessions = crate::session_files::SessionWatcher::default();
                    // ADR-0060: the process each agent runs as, as last written to the ledger.
                    let mut processes = std::collections::HashMap::new();
                    // ADR-0147: when the running agents' unread messages were last looked at.
                    let mut notices_looked = Instant::now();
                    // ADR-0175 decision 6: when senders whose mail waits unread were last looked for.
                    let mut overdue_looked = Instant::now();
                    // ADR-0155 (t-2125 slice 2a-3): when the team bindings of ended runs were last cleared.
                    let mut teams_swept = Instant::now();
                    // ADR-0147 Amendment A: what the hub was told of each running agent's unread count.
                    let mut unread_feed = crate::unread_feed::UnreadFeed::new();
                    // ADR-0175 decision 6 (t-6332 node step): what the hub was told of how mail reaches each running agent.
                    let mut reach_feed = crate::reach_feed::ReachFeed::new();
                    let mut start_grants_write_failed = false;
                    let mut start_grants_looked: Option<Instant> = None;
                    let mut restarting = crate::supervisor::Restarts::new();
                    let mut last_wake_pass: Option<Instant> = None;
                    wake_tick.register(std::thread::current());
                    while !stop.load(Ordering::Acquire) {
                        // A seven-to-thirty-day grant needs a steady-end check only every ten seconds; each start checks its own
                        // steady end. Between looks this is one Instant comparison, no grant lock or disk work on the 100 ms tick.
                        let grant_look_at = Instant::now();
                        if start_grants_looked.is_none_or(|last| {
                            grant_look_at.saturating_duration_since(last) >= Duration::from_secs(10)
                        }) {
                            start_grants_looked = Some(grant_look_at);
                            let expired = start_grants_tick
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .expire_steady();
                            match expired {
                                Ok(saved) if saved > 0 => start_grants_write_failed = false,
                                Ok(_) => {}
                                Err(e) if !start_grants_write_failed => {
                                    crate::log_line!(
                                        "start grants: ended grant could not be saved ({})",
                                        e.code.as_str()
                                    );
                                    start_grants_write_failed = true;
                                }
                                Err(_) => {}
                            }
                        }
                        // t-15678: right before a prompt may go out below (the tick sends a structured agent's queued one, the dispatch
                        // round pastes a held one): a flow's give is asked again whether it still stands.
                        let kept_back = if mesh.dispatches().is_empty() {
                            Vec::new()
                        } else {
                            mesh.drop_lapsed_flow_gives()
                        };
                        // ADR-0095: when the list below is taken (under the lock, after the tick): a dispatch made after this is not
                        // dropped by a list that predates it.
                        let views_at = Instant::now();
                        let Some((
                            mut events,
                            mut views,
                            usage_targets,
                            ended,
                            mut session_targets,
                            mut pids,
                            mut held,
                            adapter_states,
                            status_quota,
                            restarts,
                            grant_projects,
                            host_runs,
                            command_kinds,
                            login_kinds,
                        )) = ({
                            let mut s = sup.lock().unwrap_or_else(|e| e.into_inner());
                            // ADR-0104 O2: once the node is stopping, what the adapters said is the stop's to take (`Node::drop`), all
                            // of it and in one place, never half by a last tick.
                            if stop.load(Ordering::Acquire) {
                                None
                            } else if held_tick.0.load(Ordering::Acquire) {
                                // t-9709, tests only (`Node::hold_supervision`): read under the lock its setter takes.
                                held_tick.1.fetch_add(1, Ordering::AcqRel);
                                drop(s);
                                wake_tick.wait_timeout(TICK, &mut last_wake_pass);
                                continue;
                            } else {
                                let events = s.tick(Instant::now());
                                Some((
                                    events,
                                    s.list(),
                                    s.usage_targets(),
                                    s.take_ended_usage_targets(),
                                    s.session_file_targets(),
                                    s.agent_pids(),
                                    s.held_agents(),
                                    s.held_adapter_states(),
                                    s.take_quota_reports(),
                                    s.take_restarts(),
                                    s.start_grant_projects(),
                                    s.host_runs(),
                                    s.quota_commands(),
                                    s.login_identities(),
                                ))
                            }
                        })
                        else {
                            break;
                        };
                        // F519060: the agents this node knows (a kept read of any other is let go), the supervisor's whole list: an
                        // agent whose terminal is taken up late has no usage target yet but keeps its reads.
                        alive_usage = Some(views.iter().map(|v| v.id.clone()).collect());
                        // t-13632, tests only ([`Node::hold_after_list`]).
                        while list_held_tick.load(Ordering::Acquire) != 0
                            && !stop.load(Ordering::Acquire)
                        {
                            let _ = list_held_tick.compare_exchange(
                                1,
                                2,
                                Ordering::AcqRel,
                                Ordering::Acquire,
                            );
                            wake_tick.wait_timeout(TICK, &mut last_wake_pass);
                        }
                        // t-6088 B3b: the restarts the tick planned, their processes started with the lock let go (an adapter's
                        // handshake takes seconds), each put back under it; what a put-back refuses is ended once it is let go.
                        // t-13901: each on a thread of its own, so one that takes long holds up neither the others nor this loop; one
                        // that starts at once is put back in this pass, the others in a later one.
                        let wait = if restarts.is_empty() {
                            Duration::ZERO
                        } else {
                            RESTART_WAIT
                        };
                        restarting.begin(restarts);
                        let begun = restarting.take(wait);
                        if !begun.is_empty() {
                            let mut left = Vec::new();
                            for (step, spawned) in begun {
                                let mut s = sup.lock().unwrap_or_else(|e| e.into_inner());
                                left.extend(s.put_back_restart(
                                    step,
                                    spawned,
                                    Instant::now(),
                                    &mut events,
                                ));
                                // t-9709 (agent-246): which agents the holder runs, from the same pass as the list, so another
                                // agent started while the lock was let go is never written as the node's own.
                                views = s.list();
                                held = s.held_agents();
                                // t-13637: and the processes, so each is written for its own run.
                                pids = s.agent_pids();
                                session_targets = s.session_file_targets();
                            }
                            for process in left {
                                process.end();
                            }
                        }
                        // ADR-0079 decision 9 and more: what this pass saw of each running agent, for the next node.
                        for v in views.iter().filter(|v| v.running) {
                            super::workers::record_running(&ledger_tick, v, &held, now_ms());
                        }
                        // ADR-0170 (t-6180 F1): the project of the start grant each agent was started under, so the stop of what a
                        // project's grant started still finds it after a restart when its asker is no longer in the ledger.
                        for (agent, project) in &grant_projects {
                            ledger_tick.set_start_grant_project(agent.as_str(), project, now_ms());
                        }
                        // ADR-0093: what a later node needs to take up an adapter agent the holder runs (it cannot ask the adapter again).
                        // t-9709: each for the run it was read for (taken in the same pass as the session).
                        for (agent, run, session, capabilities) in &adapter_states {
                            ledger_tick.set_adapter_state(
                                agent.as_str(),
                                *run,
                                session,
                                capabilities,
                                now_ms(),
                            );
                        }
                        // t-9709 (agent-246): a start's record whose write failed is still in memory, and the writes above change
                        // nothing when it holds the same: the file is written again here (nothing is done when nothing waits).
                        if !adapter_states.is_empty() {
                            let _ = ledger_tick.flush();
                        }
                        // ADR-0060: a new process (a start, a restart, a resume) is written to the ledger with its start time, so one
                        // that outlives a crashed node is recognised at the next start. Read only when the pid changed.
                        // #925: with when each process discovery waits for was spawned, so a node that takes it up from the holder later
                        // reads its files from the same start.
                        let starts: std::collections::HashMap<AgentId, u64> = session_targets
                            .iter()
                            .filter_map(|t| Some((t.agent.clone(), ms_after(t.started?))))
                            .collect();
                        record_new_processes(
                            &ledger_tick,
                            &mut processes,
                            &pids,
                            &starts,
                            |agent| views.iter().find(|v| v.id == *agent)?.run_id,
                            agora_platform::process_identity,
                            now_ms(),
                        );
                        // ADR-0190 Amendment D (t-12464): beside its process, the mode a host run was started in, so the node that takes
                        // it up from the holder can still wake it.
                        for (agent, pid, protocol) in &host_runs {
                            ledger_tick.set_run_host(agent.as_str(), *pid, *protocol, now_ms());
                        }
                        // t-6465: a spawn's row goes once a written second copy names its process (t-15661: not the ledger in
                        // memory, which a full disk may never get onto disk), or once the process is gone (nothing to do but one look
                        // while none is recorded, which is nearly always).
                        if !spawned_tick.is_empty() {
                            let named = |agent: &str, p: &_| ledger_tick.copy_names(agent, p);
                            spawned_tick.settle(named, &pids, |p| {
                                agora_platform::process_identity(p.pid)
                                    .is_ok_and(|now| crate::spawn_record::same_process(p, &now))
                            });
                        }
                        // ADR-0060: the session ids terminal agents write to their own files (`[session.file]`), read outside the lock.
                        // Polled with no targets too, so what was kept for a process that ended is let go at once (#925).
                        let known = if session_targets.is_empty() {
                            Default::default()
                        } else {
                            sup.lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .known_sessions()
                        };
                        for (agent, id) in sessions.poll(Instant::now(), &session_targets, &known) {
                            // #925: set only for the process it was found for (the lock was let go meanwhile; a restart or a resume
                            // may have replaced it).
                            let Some(launch) = session_targets
                                .iter()
                                .find(|t| t.agent == agent)
                                .map(|t| t.launch)
                            else {
                                continue;
                            };
                            let set = sup
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .report_found_session(&agent, launch, &id);
                            if matches!(set, Ok(true)) {
                                ev.session_reported(&agent, &id);
                            }
                        }
                        // Usage that terminal agents wrote to their own files (ADR-0042); the files are read outside the lock.
                        let mut used = usage.finish(Instant::now(), &ended);
                        used.extend(usage.poll(Instant::now(), &usage_targets));
                        // ADR-0150: which session files are each agent's own, for `AgentLastReply` (handed over only when they changed).
                        let replies = usage.reply_files();
                        if replies != reply_known {
                            reply_files.set(replies.clone());
                            reply_known = replies;
                        }
                        // t-12337: conversations an agent's own tool moved in place (Claude Code's fork into a new file at a login
                        // change), from what the reads above saw (`crate::moved_sessions`).
                        crate::moved_sessions::moved_tick(
                            &usage,
                            &sup,
                            &ledger_tick,
                            &audit_tick,
                            now_ms(),
                        );
                        if !used.is_empty() {
                            ev.record_bodies(
                                used.into_iter()
                                    .map(|(agent, s)| {
                                        Body::AgentUsageReported(v1::AgentUsageReported {
                                            agent_id: agent.as_str().to_string(),
                                            model: s.model,
                                            input_tokens: s.input,
                                            output_tokens: s.output,
                                            ..Default::default()
                                        })
                                    })
                                    .collect(),
                            );
                        }
                        // F519060: at most every few seconds, and only when a read counted something: the usage gathered for those
                        // agents is logged first, then what was read is kept (nothing synced). A node ended between the two counts at most
                        // that one gathering again at its next start; a clean stop keeps it once more after its last read (below).
                        if kept_at.elapsed() >= crate::usage_files::KEEP_EVERY && usage.take_dirty()
                        {
                            kept_at = Instant::now();
                            if !crate::usage_files::keep(&ev, &usage, &kept_path, &|a| {
                                alive_usage.as_ref().is_none_or(|alive| alive.contains(a))
                            }) {
                                usage.mark_dirty();
                            }
                        }
                        let (at, at_ms) = (Instant::now(), now_ms());
                        let file_quota = usage.take_quota();
                        // ADR-0091 Amendment A: a kind's command runs at most every 5 minutes while one of its agents runs; what an
                        // earlier run read is taken now.
                        quota_commands.look(at, &command_kinds);
                        let command_quota = quota_commands.take();
                        // ADR-0170 decision 5 (D1): what a granted start's plan check reads, from the same readings.
                        {
                            let mut plans = plans_tick.lock().unwrap_or_else(|e| e.into_inner());
                            plans.clock(at_ms);
                            for (kind, raw) in &file_quota {
                                plans.offer_raw(kind, raw, at_ms);
                            }
                            for r in &status_quota {
                                plans.offer_raw(&r.kind, &r.raw, at_ms);
                            }
                            for (kind, raw) in &command_quota {
                                plans.offer_raw(kind, raw, at_ms);
                            }
                            // agent-224: only working time makes a reading stale (an idle agent writes none).
                            plans.working_now(
                                views
                                    .iter()
                                    .filter(|v| {
                                        v.running && v.state == agora_core::AgentState::Working
                                    })
                                    .map(|v| v.kind.as_str()),
                                at_ms,
                            );
                        }
                        let mut limits: Vec<_> = file_quota
                            .iter()
                            .filter_map(|(tool, raw)| quota.offer(at, at_ms, tool, raw))
                            .collect();
                        // ADR-0091 step 4: what the agents' status line reporters said, with each agent's kind as the tool.
                        limits.extend(status_quota.iter().filter_map(|r| {
                            quota.offer_from(
                                at,
                                at_ms,
                                &r.kind,
                                &r.raw,
                                crate::usage_quota::SOURCE_STATUS_LINE,
                            )
                        }));
                        limits.extend(command_quota.iter().filter_map(|(tool, raw)| {
                            quota.offer_from(
                                at,
                                at_ms,
                                tool,
                                raw,
                                crate::usage_quota::SOURCE_COMMAND,
                            )
                        }));
                        limits.extend(quota.due(at));
                        // t-15855: what a flow's give on this machine's own board reads.
                        mesh.notices().note_plans_read(
                            &file_quota,
                            &command_quota,
                            &status_quota,
                            at_ms,
                        );
                        // t-6322: a window's numbers sent changed; the resume for mail's plan-limit gate reads them.
                        if !limits.is_empty() {
                            mesh.notices().set_plan_windows(quota.sent());
                        }
                        if !limits.is_empty() {
                            ev.record_bodies(
                                limits.into_iter().map(Body::AgentQuotaObserved).collect(),
                            );
                        }
                        if let Some(groups) = &route_groups {
                            logins.look(at, at_ms, &login_kinds);
                            let rows = crate::quota_routes::tick(
                                &mut routes,
                                &mut routes_told,
                                route_hub.current(),
                                (at, at_ms),
                                &file_quota,
                                &status_quota,
                                accounts.as_ref(),
                                &|k: &str| logins.since(k),
                                &|k: &str, a: &str| groups.group_of(k, a),
                            );
                            if !rows.is_empty() {
                                ev.record_bodies(
                                    rows.into_iter().map(Body::QuotaRouteObserved).collect(),
                                );
                            }
                        }
                        if !events.is_empty() {
                            ev.supervisor_events(&events, &views);
                            // t-13637: what this turn saw of a run it started itself waited for the `AgentStarted` just recorded: written
                            // now, so a node that ends before the next turn leaves the run as it was started, confined or not.
                            let started = |id: &AgentId| {
                                events.iter().any(|e| {
                                    matches!(e, SupervisorEvent::Started { agent }
                                        | SupervisorEvent::Resumed { agent, .. } if agent == id)
                                })
                            };
                            let mut any = false;
                            for v in views.iter().filter(|v| v.running && started(&v.id)) {
                                any = true;
                                super::workers::record_running(&ledger_tick, v, &held, now_ms());
                            }
                            if any {
                                record_new_processes(
                                    &ledger_tick,
                                    &mut processes,
                                    &pids,
                                    &starts,
                                    |agent| views.iter().find(|v| v.id == *agent)?.run_id,
                                    agora_platform::process_identity,
                                    now_ms(),
                                );
                            }
                            // t-9709: a held adapter this tick restarted is recorded right after its `AgentStarted`, as a start is
                            // (`say_session_after_start`), so a node that goes before the next tick leaves it to be taken up.
                            for e in &events {
                                if let SupervisorEvent::Started { agent } = e {
                                    let snap = sup
                                        .lock()
                                        .unwrap_or_else(|e| e.into_inner())
                                        .held_adapter_snapshot(agent);
                                    if let Some(snap) = snap {
                                        super::workers::record_held_adapter(
                                            &ledger_tick,
                                            agent,
                                            snap,
                                        );
                                    }
                                }
                            }
                        }
                        // Agents that ended on their own leave the mesh; the others keep their state current.
                        // An agent that will be restarted keeps its endpoint (the config it was launched with still
                        // points at it); one that finished or was given up on leaves the mesh.
                        for e in &events {
                            match e {
                                SupervisorEvent::Exited { agent, status }
                                    if status.success() && !crate::stop_or_shutdown() =>
                                {
                                    mesh.leave_ended_with_events(
                                        agent,
                                        "finished",
                                        &ledger_tick,
                                        &events,
                                    );
                                }
                                SupervisorEvent::GaveUp { agent, .. }
                                    if !crate::stop_or_shutdown() =>
                                {
                                    mesh.leave_ended_with_events(
                                        agent,
                                        "crashed",
                                        &ledger_tick,
                                        &events,
                                    );
                                }
                                _ => {}
                            }
                            // ADR-0057: an agent's helper grants and waiting start end when it exits or is stopped.
                            if let SupervisorEvent::Exited { agent, .. }
                            | SupervisorEvent::GaveUp { agent, .. }
                            | SupervisorEvent::Stopped { agent, .. } = e
                            {
                                spawner.agent_ended(agent);
                            }
                            // ADR-0090 Amendment A: a card to switch an agent to a mode that skips permission questions names this agent's
                            // session; when it ends, crashes or is stopped (P2-16: also for what it had in use), no decision may apply it
                            // later.
                            if let SupervisorEvent::Exited { agent, .. }
                            | SupervisorEvent::GaveUp { agent, .. }
                            | SupervisorEvent::Stopped { agent, .. }
                            | SupervisorEvent::SkipRefused { agent, .. }
                            | SupervisorEvent::AdapterCrashed { agent } = e
                            {
                                for id in approvals.withdraw_skips(agent, None) {
                                    ev.approval_resolved(&id, false, "");
                                }
                            }
                        }
                        // t-18749: whose box let go a task's text that was held back; before the gives below.
                        mesh.look_at_held_back(&sup, |a| {
                            views
                                .iter()
                                .find(|v| v.id == *a && v.running)
                                .map(|v| v.state)
                        });
                        // ADR-0095: every dispatch of an agent no longer running (stopped by a person or its parent, ended, crashed)
                        // is dropped and its task on this node's broker given back; a held prompt of a terminal agent between turns
                        // is pasted on a thread of its own (the paste pauses). A paste that cannot start, or that fails, gives the task
                        // back too (the shared board has no release).
                        if !mesh.dispatches().is_empty() {
                            // ADR-0155 slice 2 (t-2128 S4): a leader's give not typed yet whose grant expired is dropped first.
                            mesh.expire_leader_gives(now_ms());
                            let seen: Vec<crate::task_dispatch::Seen> = views
                                .iter()
                                .map(|v| crate::task_dispatch::Seen {
                                    id: v.id.clone(),
                                    running: v.running,
                                    terminal: v.terminal,
                                    run_id: v.run_id,
                                })
                                .collect();
                            let back = mesh.dispatches().tick_with_pastes(
                                &seen,
                                views_at,
                                Instant::now(),
                                // ADR-0095: the live screen of an agent with a held prompt, read now, and paced like the agent's own
                                // detection, so a held prompt adds no screen reads beyond it.
                                |a| {
                                    let s = sup.lock().unwrap_or_else(|e| e.into_inner());
                                    let ready = super::takes_held(&s, a);
                                    let interval =
                                        s.detection_interval(a).unwrap_or(Duration::ZERO);
                                    drop(s);
                                    // t-15678: a flow's give that was not asked in this round whether it stands is not typed in it.
                                    if ready && kept_back.contains(a) {
                                        mesh.flow_give_ready(a);
                                        return (false, Duration::ZERO);
                                    }
                                    (ready, interval)
                                },
                                |h, start| deliver_held(&sup, &mesh, h, start),
                            );
                            for g in &back {
                                // t-17766: never typed; Refused puts a shared flow back at its give (leader told after 10 min, 1 try/min).
                                mesh.give_back_with_reason(
                                    g,
                                    agora_protocol::v1::DispatchFailureReason::Refused,
                                );
                            }
                        }
                        // ADR-0147: an idle agent with unread mesh messages is told so, once a second at most; the notice is
                        // delivered on a thread of its own.
                        if notices_looked.elapsed() >= NOTICE_LOOK_EVERY {
                            notices_looked = Instant::now();
                            for (id, phase, _) in pausing::look_for_pauses(
                                &pauses,
                                &sup,
                                &mesh,
                                &approvals,
                                &ledger_tick,
                                notices_looked,
                            ) {
                                // Operational log: the id and where it is, never a word of the message.
                                crate::log_line!("pause {id}: {}", phase.name());
                            }
                            pausing::say_changes(&pauses, &ledger_tick, &ev, &stop, notices_looked);
                            look_for_notices(&sup, &mesh, &chat, &views, &ledger_tick, &pauses);
                            forget_started(&ev, &mut unread_feed, &mut reach_feed);
                            look_for_unread(&mut unread_feed, &mesh, &ev, &views, notices_looked);
                            look_for_reach(&mut reach_feed, &mesh, &ev, &views, notices_looked);
                            // t-10672: a durable record write that holds its agent's newer items back for long is said in the log.
                            mesh.log_slow_durable_writes();
                        }
                        // ADR-0175 decision 6 (t-6332): a sender whose direct items wait unread ten minutes is told once.
                        if overdue_looked.elapsed() >= OVERDUE_LOOK_EVERY {
                            overdue_looked = Instant::now();
                            mesh.tell_overdue(now_ms());
                            mesh.retry_releases();
                            // t-12549: a `[host]` program that changed meanwhile (a tool that updates itself) is asked again. The
                            // lock is let go before the disk is read.
                            let asks = sup.lock().unwrap_or_else(|e| e.into_inner()).host_asks();
                            for ask in asks {
                                ask.warm();
                            }
                        }
                        spawner.tick();
                        // ADR-0122: the hub's shared items, asked for and verified; what this node refused is said.
                        shared_tick.tick(Instant::now());
                        ev.record_bodies(shared_tick.take_events());
                        // ADR-0090: versions of chat entries held back to keep to one per 150 ms go out once they are due.
                        let chat_held = chat.flush_due(now_ms());
                        if let Some(s) = &sign_ins_tick {
                            s.expire_due(now_ms());
                        }
                        for v in views.iter().filter(|v| v.running) {
                            mesh.observe(&v.id, state_word(v.state), v.parent.as_ref());
                        }
                        ev.record_bodies(mesh.take_events());
                        // ADR-0155 (t-2125 slice 2a-3): a team role bound to a run that ended is unbound; this loop starts after
                        // the agents kept by the holder were taken up, so a run taken up is never taken for one that ended.
                        if teams_swept.elapsed() >= TEAM_SWEEP_EVERY {
                            teams_swept = Instant::now();
                            mesh.sweep_ended_runs(
                                |a| sup.lock().unwrap_or_else(|e| e.into_inner()).live_run_id(a),
                                |i| {
                                    ledger_tick.get(i.agent.as_str()).is_some_and(|e| {
                                        e.first_run == Some(*i.first_run.as_bytes())
                                    })
                                },
                            );
                        }
                        mesh.record_local_board_events(false, |bodies| {
                            ev.record_local_board_bodies(bodies)
                        });
                        // Adapter approval requests enter the queue and are announced; stopped or dead agents leave
                        // nothing waiting; requests that ran out of time are answered as denied.
                        let now = now_ms();
                        for e in &events {
                            // ADR-0200 layer 1: an agent that moved on from waiting (answered at its terminal), or stopped, ended or
                            // was restarted, leaves no permission question open; its hook is told and its card withdrawn.
                            if let Some((agent, end)) = crate::hook_ask::ends_ask(e) {
                                hook_asks_tick.close_agent(agent, end);
                            }
                            // ADR-0190 Amendment C: a run that ended leaves no host card open (its held connection is closed).
                            if let Some(agent) = crate::host_ask::ends_run(e) {
                                host_asks_tick.close_agent(agent);
                            }
                            match e {
                                SupervisorEvent::Adapter {
                                    agent,
                                    event:
                                        AdapterEvent::ApprovalRequest {
                                            approval_id,
                                            action,
                                            detail,
                                            scopes,
                                            always_label,
                                            always_option_id,
                                            ..
                                        },
                                } => {
                                    mesh.set_activity(agent, "asking the user");
                                    // G020 follow-up: what the card keeps of the agent's words, secrets replaced first and then
                                    // bounded, so no pending card can outgrow a window's snapshot.
                                    let mut agent_words = (
                                        crate::approvals::agent_card_words(
                                            chat.redact_text(action),
                                            crate::approvals::MAX_AGENT_ACTION_BYTES,
                                        ),
                                        crate::approvals::agent_card_words(
                                            chat.redact_text(detail),
                                            crate::approvals::MAX_AGENT_DETAIL_BYTES,
                                        ),
                                    );
                                    // ADR-0101: which answers the card offers, after the policy (read under the supervisor's lock,
                                    // let go before the queue's is taken).
                                    let terms = sup
                                        .lock()
                                        .unwrap_or_else(|e| e.into_inner())
                                        .approval_raise_terms(agent);
                                    let (strict, permitted) = terms.unwrap_or((false, false));
                                    // #1147 (audit of #1157): the agent's name for its "always" option, as the card (and the always
                                    // signature over it) shows it, with the node's secret values replaced; its id is kept.
                                    let raise = crate::approvals::raise_for(
                                        strict,
                                        scopes,
                                        &chat.redact_text(always_label),
                                        always_option_id,
                                        permitted,
                                    );
                                    // K13: a request whose words were cut offers only a single answer (never "always").
                                    let raise = crate::approvals::raise_cut(
                                        raise,
                                        &agent_words.0,
                                        &mut agent_words.1,
                                    );
                                    let offer = match raise {
                                        crate::approvals::Raise::Card(offer) => Some(offer),
                                        refused => {
                                            // No card a person could allow: the request is said and withdrawn at once (as one the
                                            // agent stopped waiting for), the adapter is answered denied, and the person is told why.
                                            if let Some(p) = approvals.request(
                                                agent,
                                                approval_id,
                                                &agent_words.0,
                                                &agent_words.1,
                                                now,
                                            ) {
                                                ev.approval_requested(&p);
                                                approvals.withdraw(&p.id);
                                                ev.approval_resolved(&p.id, false, "");
                                            }
                                            let call = sup
                                                .lock()
                                                .unwrap_or_else(|e| e.into_inner())
                                                .prepare_resolve_approval(
                                                    agent,
                                                    approval_id,
                                                    false,
                                                );
                                            Node::spawn_approval_resolution(
                                                "agora-approval-refusal",
                                                "approval refusal",
                                                agent.clone(),
                                                call,
                                            );
                                            let code = if refused
                                                == crate::approvals::Raise::AlwaysOnlyForbidden
                                            {
                                                "approval.always_only_forbidden"
                                            } else {
                                                "adapter.permission_unanswerable"
                                            };
                                            chat.refused_request(agent, code, action, now);
                                            None
                                        }
                                    };
                                    let Some(offer) = offer else {
                                        continue;
                                    };
                                    // #1147 (audit of #1157): the card (the queue, its event, the window) shows the agent's action and
                                    // detail with the node's secret values replaced; the always signature binds those words.
                                    if let Some(p) = approvals.request_offered(
                                        agent,
                                        approval_id,
                                        &agent_words.0,
                                        &agent_words.1,
                                        now,
                                        offer,
                                    ) {
                                        // ADR-0090: the request also appears in the conversation. The entry points at the id the node
                                        // minted (`p.id`), never at the adapter's own.
                                        chat.push_permission(agent, &p.id, action, now);
                                        ev.approval_requested(&p);
                                    } else {
                                        // No safe id: refuse rather than let the action through.
                                        // The adapter's answer is waited for after the lock is let go.
                                        let call = sup
                                            .lock()
                                            .unwrap_or_else(|e| e.into_inner())
                                            .prepare_resolve_approval(agent, approval_id, false);
                                        Node::spawn_approval_resolution(
                                            "agora-approval-refusal",
                                            "approval refusal",
                                            agent.clone(),
                                            call,
                                        );
                                    }
                                }
                                SupervisorEvent::Restarting { .. }
                                | SupervisorEvent::GaveUp { .. } => {
                                    if let SupervisorEvent::GaveUp { agent, .. } = e {
                                        chat.set_working(agent, false);
                                    }
                                    restart_notice(&chat, e, &views, now);
                                }
                                // P2-16: the node stopped an agent whose mode or config option in use skips permissions under a
                                // policy that refuses it. As a stop asked for (`AgentStop`): it leaves the mesh and what its adapter
                                // asked is withdrawn (the `Stopped` that follows does the rest); its conversation says why.
                                SupervisorEvent::SkipRefused {
                                    agent,
                                    policy,
                                    setting,
                                } => {
                                    mesh.unregister_because(agent, "stopped");
                                    for approval in approvals.cancel_adapter_requests(agent) {
                                        chat.set_permission(
                                            agent,
                                            &approval,
                                            v1::PermissionOutcome::Cancelled,
                                            now,
                                        );
                                        ev.approval_resolved(&approval, false, "");
                                    }
                                    chat.skip_refused(agent, policy, setting, now);
                                }
                                SupervisorEvent::Stopped { agent, .. }
                                | SupervisorEvent::AdapterCrashed { agent } => {
                                    chat.set_working(agent, false);
                                    // The spawner first: a start the agent waited for is withdrawn and its slot released, before
                                    // the queue drops the request.
                                    spawner.agent_ended(agent);
                                    // ADR-0090: what was still waiting for a decision is shown as cancelled, from the queue's own state.
                                    for id in approvals.cancel_agent(agent) {
                                        chat.set_permission(
                                            agent,
                                            &id,
                                            v1::PermissionOutcome::Cancelled,
                                            now,
                                        );
                                    }
                                }
                                // t-6430: an adapter agent that ended by itself (status 0) leaves nothing waiting for a decision either,
                                // as one that crashed or was stopped.
                                SupervisorEvent::Exited { agent, .. } => {
                                    for id in approvals.cancel_agent(agent) {
                                        chat.set_permission(
                                            agent,
                                            &id,
                                            v1::PermissionOutcome::Cancelled,
                                            now,
                                        );
                                    }
                                    chat_event(&chat, &mesh, e, now);
                                }
                                other => chat_event(&chat, &mesh, other, now),
                            }
                        }
                        // Review of #1103, round 3: the state each agent is in, as a backstop for a change no event carried (the
                        // transcript writer holds an agent's newest words only while it works).
                        for v in &views {
                            chat.set_working_if_known(
                                &v.id,
                                v.running && v.state == agora_core::AgentState::Working,
                            );
                        }
                        // ADR-0200 layer 1: the hub link went down while a permission card was open: no one can answer it from
                        // the window now, so each open question ends `no_one` and the tool's own dialog decides (its hook is told,
                        // its card withdrawn). Off the terminal's path: one atomic load while none is open.
                        if hook_asks_tick.open_count() > 0
                            && ev.hub_link() != crate::daemon::HubLinkState::Up
                        {
                            hook_asks_tick.close_all(crate::hook_ask::AskEnd::NoOne);
                        }
                        // ADR-0190 Amendment C decision 3: the same for a host's card (its held connection is closed; the terminal's
                        // own dialog stays usable all along).
                        if host_asks_tick.open_count() > 0
                            && ev.hub_link() != crate::daemon::HubLinkState::Up
                        {
                            host_asks_tick.close_all();
                        }
                        for (node_approval, agent, adapter_id) in approvals.expire(now) {
                            // ADR-0200 layer 1: a permission hook's card ran out of its own time: its hook is told `expired` and
                            // the card said withdrawn, once; no adapter asked it, so none is told.
                            if hook_asks_tick.expired(&node_approval, &adapter_id) {
                                continue;
                            }
                            // ADR-0190 Amendment C: a host's card ran out of its time: withdrawn once, its connection closed.
                            if host_asks_tick.expired(&node_approval, &adapter_id) {
                                continue;
                            }
                            // ADR-0090 Amendment A: nobody decided a switch in time: nothing is applied, and no adapter asked.
                            if approvals.forget_skip(&node_approval) {
                                ev.approval_resolved(&node_approval, false, "");
                                continue;
                            }
                            if spawner.expired(&node_approval) {
                                continue;
                            }
                            // ADR-0119: a card for another machine's start; its asker hears `approval.expired`.
                            if spawner.remote_expired(&node_approval) {
                                continue;
                            }
                            let call = sup
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .prepare_resolve_approval(&agent, &adapter_id, false);
                            // Security review of PR #1190, N3: the agent is told on a thread of its own, so an adapter that does not
                            // answer never holds the tick (and every other agent's events) for its wait.
                            if let Ok(call) = call {
                                let refused = agent.clone();
                                let told = std::thread::Builder::new()
                                    .name("agora-approval-expired".into())
                                    .spawn(move || {
                                        if let Err(e) = call.run() {
                                            crate::supervisor::log_call_failure(
                                                "approval refusal",
                                                &refused,
                                                &e,
                                            );
                                        }
                                    });
                                if let Err(e) = told {
                                    crate::log_line!(
                                        "approval refusal not sent: {}: {e}",
                                        agent.as_str()
                                    );
                                }
                            }
                            // ADR-0090: nobody decided in time. ADR-0110 (S2): unless an answer call of it still runs; that call
                            // records it (with the answer, if it reached the agent).
                            if approvals.flight_ended(&node_approval) {
                                chat.set_permission(
                                    &agent,
                                    &node_approval,
                                    v1::PermissionOutcome::Cancelled,
                                    now,
                                );
                                ev.approval_resolved(&node_approval, false, "");
                            }
                        }
                        // Resources are reported when they change, not on a timer, so an idle node is silent: when the number of
                        // running agents changes, and when their memory moved a lot since the last report (checked every
                        // `MEMORY_CHECK`, only while agents run).
                        // ADR-0136: the machine's CPU, memory and disks, read every 30 s; said when they moved past a step (at most once
                        // a minute), and with every other report.
                        let now_i = Instant::now();
                        let mut machine_due = false;
                        if machine.due(now_i) {
                            let root = workspaces_tick.worktree_root();
                            let marks: [&Path; 2] = [data_dir_tick.as_path(), root];
                            let disks = agora_platform::disks(&marks).unwrap_or_default();
                            machine.read(
                                now_i,
                                agora_platform::machine_stats().ok(),
                                &disks,
                                0,
                                1,
                                workspaces_tick.used_bytes(),
                            );
                            machine_due = machine.should_say(now_i);
                            machine_at_ms = crate::grants::now_ms();
                        }
                        let running = u32::try_from(views.iter().filter(|v| v.running).count())
                            .unwrap_or(u32::MAX);
                        if idle_memory.due(now_i, running) {
                            agora_platform::release_idle_memory();
                        }
                        let count_changed = (running, running) != reported;
                        let mut say = machine_due;
                        if count_changed
                            || (running > 0 && memory_checked.elapsed() >= MEMORY_CHECK)
                        {
                            memory_checked = Instant::now();
                            let pids = sup.lock().unwrap_or_else(|e| e.into_inner()).running_pids();
                            let memory = agents_memory(&pids);
                            if count_changed || memory_moved(reported_memory, memory) {
                                reported = (running, running);
                                reported_memory = memory;
                                say = true;
                            }
                        }
                        if say {
                            if !machine_due {
                                machine.said_with_other(now_i);
                            }
                            ev.node_resources_with(
                                &node_id,
                                running,
                                running,
                                reported_memory,
                                &machine.latest,
                            );
                        }
                        // Not before the machine's first reading: a share needs its number of CPUs.
                        if machine.latest.cpu_count > 0
                            && resources_read.is_none_or(|at| {
                                at.elapsed()
                                    >= Duration::from_millis(crate::agent_resources::READ_EVERY_MS)
                            })
                        {
                            resources_read = Some(Instant::now());
                            let roots = sup
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .running_roots();
                            let cpus = machine.latest.cpu_count;
                            let now_ms = crate::grants::now_ms();
                            let tell = ev.resources_link();
                            if tell && !told {
                                resources.unsay();
                            }
                            told = tell;
                            for (agent, reading, children) in
                                agent_readings(&roots, &mut scope_memos, &mut resources, now_ms)
                            {
                                if let Some(said) =
                                    resources.read(agent.as_str(), cpus, reading, children, now_ms)
                                {
                                    if tell {
                                        ev.agent_resources(said);
                                    }
                                }
                            }
                            let running: Vec<&str> =
                                roots.iter().map(|(a, _)| a.as_str()).collect();
                            resources.keep_only(&running);
                            // t-12005: the jobs' figures on the same round, from what each job's own thread read already.
                            let tell = ev.job_resources_link();
                            if tell && !jobs_told {
                                job_resources.unsay();
                            }
                            jobs_told = tell;
                            for said in job_resources.read_jobs(cpus, &jobs_runner.used(), now_ms) {
                                if tell {
                                    ev.job_resources(said);
                                }
                            }
                            let m = &machine.latest;
                            *mesh
                                .machine_load()
                                .lock()
                                .unwrap_or_else(|e| e.into_inner()) =
                                crate::agent_resources::LoadView {
                                    machine: Some(crate::agent_resources::MachineLoad {
                                        cpus: m.cpu_count,
                                        cpu_busy_permille: m.cpu_busy_permille,
                                        memory_total_bytes: m.memory_total_bytes,
                                        memory_available_bytes: m.memory_available_bytes,
                                        load_avg_1m: agora_platform::load_average_1m(),
                                        at_ms: machine_at_ms,
                                    }),
                                    agents: resources.latest().cloned().collect(),
                                };
                        }
                        // ADR-0197: an admission pass with the reading just written, an agent's ended or new run noticed, the logs and
                        // target folders swept once an hour; with no supervisor lock held here (the runner asks for it itself), and nothing
                        // at all while jobs are off.
                        jobs_runner.tick();
                        ledger_tick.tick(now_ms());
                        let events_waiting = ev.write_waiting();
                        ev.flush_usage();
                        ev.flush_host_values();
                        let has_working = views
                            .iter()
                            .any(|v| v.running && v.state == agora_core::AgentState::Working);
                        let busy = has_working
                            || chat_held
                            || !mesh.dispatches().is_empty()
                            || approvals.pending_count() > 0
                            || hook_asks_tick.open_count() > 0
                            || host_asks_tick.open_count() > 0
                            || events_waiting
                            || restarting.has_pending();
                        let now_w = Instant::now();
                        let mut max_wait = if busy {
                            TICK
                        } else {
                            Duration::from_millis(250)
                        };
                        max_wait = max_wait
                            .min(NOTICE_LOOK_EVERY.saturating_sub(notices_looked.elapsed()))
                            .min(TEAM_SWEEP_EVERY.saturating_sub(teams_swept.elapsed()))
                            .min(OVERDUE_LOOK_EVERY.saturating_sub(overdue_looked.elapsed()));
                        if let Some(last_grant) = start_grants_looked {
                            max_wait = max_wait
                                .min(Duration::from_secs(10).saturating_sub(last_grant.elapsed()));
                        }
                        let wait = sup
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .next_wait(now_w, max_wait);
                        wake_tick.wait_timeout(wait, &mut last_wake_pass);
                    }
                    // F519060: a clean stop keeps what was read with everything gathered logged, so its next start counts nothing again.
                    let _ = crate::usage_files::keep(&ev, &usage, &kept_path, &|a| {
                        alive_usage.as_ref().is_none_or(|alive| alive.contains(a))
                    });
                })?
        };
        let workspace_clean = {
            let (sup, ev, stop, ledger, workspaces) = (
                Arc::clone(&supervisor),
                Arc::clone(&events),
                Arc::clone(&stop),
                Arc::clone(&ledger),
                Arc::clone(&workspaces),
            );
            let root = cfg.worktree_root.clone();
            std::thread::Builder::new()
                .name("agora-workspaces".into())
                .spawn(move || clean_workspaces(&sup, &ev, &ledger, &workspaces, &root, &stop))?
        };
        let git_watch = {
            let (sup, ev, stop, mesh) = (
                Arc::clone(&supervisor),
                Arc::clone(&events),
                Arc::clone(&stop),
                Arc::clone(&mesh),
            );
            let post_commit = crate::github::post_commit::Wake::enabled(&cfg.data_dir);
            std::thread::Builder::new()
                .name("agora-git".into())
                .spawn(move || {
                    watch_git(
                        &sup,
                        &ev,
                        &mesh,
                        &stop,
                        &git_wake,
                        &git_asked,
                        git_paused,
                        post_commit,
                    )
                })?
        };
        let held_watch = if policy.held_notice {
            let (sup, ev, stop, mesh, hub) = (
                Arc::clone(&supervisor),
                Arc::clone(&events),
                Arc::clone(&stop),
                Arc::clone(&mesh),
                Arc::clone(&held_hub),
            );
            let (node, threshold_ms) = (cfg.node_id.clone(), policy.held_after_ms);
            Some(
                std::thread::Builder::new()
                    .name("agora-held".into())
                    .spawn(move || {
                        watch_held(&sup, &ev, &mesh, &stop, &node, threshold_ms, &hub)
                    })?,
            )
        } else {
            None
        };
        // ADR-0061: what this machine trusts, said at start and whenever it changes (the owner's CLI, an endorsement, a revocation, an
        // expiry), so a window can tell whether this machine trusts its device. The file is small and read every 2 s off every hot path.
        // t-3740: the policy file's `signed_commands` line is followed the same way (`agora node typing ask|free`), one log line a change.
        // ADR-0041 Amendment C (t-3922): how typing is gated is said at the start and again when the mode in force changes, at most
        // once a pass (2 s).
        let devices_watch = {
            let (ev, stop, devices, grants) = (
                Arc::clone(&events),
                Arc::clone(&stop),
                Arc::clone(&devices),
                Arc::clone(&grants),
            );
            std::thread::Builder::new()
                .name("agora-devices".into())
                .spawn(move || {
                    let mut said: Option<Vec<String>> = None;
                    let mut typing_said: Option<agora_protocol::v1::NodeTyping> = None;
                    let mut standby = crate::standby_ready::Watch::default();
                    while !stop.load(Ordering::Acquire) {
                        let now = devices.trusted_ids(crate::grants::now_ms());
                        if said.as_ref() != Some(&now) {
                            ev.node_trusted_devices(now.clone());
                            said = Some(now);
                        }
                        unasked.look();
                        if let Some(signed) = grants.follow_policy() {
                            crate::log_line!(
                                "policy: signed_commands changed, gated now: [{}]",
                                signed.shown().join(", ")
                            );
                        }
                        if let Some(typing) = grants.typing().map(crate::typing::report) {
                            if typing_said.as_ref() != Some(&typing) {
                                ev.node_typing(typing.clone());
                                typing_said = Some(typing);
                            }
                        }
                        // t-13685: whether this machine, a standby, could take the hub over.
                        if let Some(ready) = standby.due(crate::grants::now_ms()) {
                            ev.standby_ready(ready);
                        }
                        rest(Duration::from_secs(2), &stop);
                    }
                })?
        };
        // ADR-0088: a forward ends at its expiry even when nobody asks about it; the window's indicator learns it from the event.
        let preview_watch = {
            let (ev, stop, previews) = (
                Arc::clone(&events),
                Arc::clone(&stop),
                Arc::clone(&previews),
            );
            std::thread::Builder::new()
                .name("agora-preview".into())
                .spawn(move || {
                    while !stop.load(Ordering::Acquire) {
                        for f in previews.sweep(now_ms()) {
                            ev.preview_changed(f);
                        }
                        rest(Duration::from_secs(1), &stop);
                    }
                })?
        };
        // ADR-0089: the transcript writer. A node that cannot start it runs its agents all the same; their history is then not saved.
        let transcript_writer = {
            let (sup, ledger, stopping) = (
                Arc::clone(&supervisor),
                Arc::clone(&ledger),
                Arc::clone(&stop),
            );
            crate::transcript::spawn_writer(
                Arc::clone(&chat),
                // ADR-0089 decision 2 (review of #1103, N6): a running agent's file and one offered for Resume are kept; an ended one
                // ages from when it ended (the ledger's last write for it), one the ledger no longer knows from its file.
                Box::new(move |names: &[String]| {
                    use crate::transcript::Kept;
                    // #1119 item 2: a launch holds the supervisor for up to 30 s, and the stop joins this writer: once the node is
                    // stopping the lock is not waited for, and every file is kept (this sweep removes nothing).
                    let Some(sup) = lock_unless(&sup, &stopping) else {
                        return names.iter().map(|n| (n.clone(), Kept::Keep)).collect();
                    };
                    let running: std::collections::HashSet<String> = sup
                        .list()
                        .into_iter()
                        .filter(|v| v.running)
                        .map(|v| v.id.as_str().to_string())
                        .collect();
                    drop(sup);
                    names
                        .iter()
                        .filter_map(|n| {
                            if running.contains(n) {
                                return Some((n.clone(), Kept::Keep));
                            }
                            let e = ledger.get(n)?;
                            // Kept: interrupted (offered for Resume), paused, or still running as far as the ledger knows.
                            let kept = e.ended_for_good().map_or(Kept::Keep, Kept::EndedAt);
                            Some((n.clone(), kept))
                        })
                        .collect()
                }),
                Arc::clone(&stop),
            )
            .unwrap_or_else(|e| {
                // Operational log, not UI text.
                crate::log_line!("transcripts: the writer did not start: {e}");
                None
            })
        };
        // t-6322 (ADR-0167 Amendment B): the resume for mail, a look a second. Started with the other resumes, after every step that
        // can fail.
        let mail_resume = {
            let (mesh, stop) = (Arc::clone(&mesh), Arc::clone(&stop));
            let pauses = Arc::clone(mail_ctx.sup().pauses());
            // ADR-0210: who waits in a pause goes on waiting. Only a person brings them back, or that person's word given in advance
            // once the machine was restarted.
            let paused = ledger.paused();
            pauses.restore(
                paused.iter().filter_map(|e| {
                    let p = e.paused()?;
                    Some((p.id.as_str(), e.agent_id.as_str(), p.go_on))
                }),
                Instant::now(),
            );
            let boot = agora_platform::boot_id();
            for pause in
                crate::control::pausing::go_on_by_themselves(&paused, boot.as_deref(), &policy)
            {
                // Operational log, not UI text.
                crate::log_line!("pause {pause}: the machine was restarted, its agents go on");
                let _ = pauses.ask(crate::pause_run::Resume {
                    pause,
                    project: None,
                    by_itself: true,
                });
            }
            let policy_file = cfg.data_dir.join(POLICY_FILE);
            Some(
                std::thread::Builder::new()
                    .name("agora-mail-resume".into())
                    .spawn(move || {
                        let mut state = new_mail_resume();
                        // t-6413 (F2650): the resumes of the last hour, as the ledger kept them, count against the bounds again.
                        if let Some(ledger) = mail_ctx.ledger() {
                            let now = now_ms();
                            let window = u64::try_from(crate::mail_resume::WINDOW.as_millis())
                                .unwrap_or(u64::MAX);
                            state.seed(
                                &ledger
                                    .mail_resumes_since(now.saturating_sub(window))
                                    .into_iter()
                                    .map(|(id, times)| (AgentId::new(id), times))
                                    .collect::<Vec<_>>(),
                                Instant::now(),
                                now,
                            );
                        }
                        while !stop.load(Ordering::Acquire) {
                            mail_resume_round(&mail_ctx, &mesh, &mut state, &pauses);
                            pausing::begin_work(&mail_ctx, &pauses, &policy_file);
                            rest(MAIL_RESUME_EVERY, &stop);
                        }
                    })?,
            )
        };
        // Started last, after every step that can fail: a node that did not start leaves nothing resuming behind it.
        // t-13898: it also stays while a helper refused for its parent waits for it (at most `parked_helpers::WAIT` after the start).
        let resume_wait = if none_waits(&waiting) && !parked_helpers.any() {
            None
        } else {
            let first_round = !none_waits(&waiting);
            let (ledger, stop, parked) = (
                Arc::clone(&ledger),
                Arc::clone(&stop),
                Arc::clone(&parked_helpers),
            );
            let (policy_file, resume_all) = (cfg.data_dir.join(POLICY_FILE), cfg.resume_all);
            let structured = structured_kinds.clone();
            Some(
                std::thread::Builder::new()
                    .name("agora-resume".into())
                    .spawn(move || {
                        let mut carry_on = carry_on;
                        let mut first_round = first_round;
                        loop {
                            while !none_waits(&waiting) {
                                let limit = if first_round {
                                    first_round = false;
                                    FIRST_ROUND_WAIT
                                } else {
                                    let until = Instant::now() + AUTO_RESUME_GAP;
                                    while Instant::now() < until {
                                        if stop.load(Ordering::Acquire) {
                                            return;
                                        }
                                        std::thread::sleep(TICK);
                                    }
                                    LATER_ROUND_WAIT
                                };
                                if stop.load(Ordering::Acquire) {
                                    return;
                                }
                                resume_round_within(
                                    &resume_ctx,
                                    &ledger,
                                    &waiting,
                                    carry_on,
                                    limit,
                                    &stop,
                                );
                            }
                            // t-13898: then the helpers whose parent was put back, at the next round, under the owner's resume
                            // setting as it reads now. Nothing is looked at meanwhile: a put-back wakes this.
                            let Some(ready) = parked.wait_ready() else {
                                return;
                            };
                            let resume = read_policy(&policy_file).resume;
                            carry_on = !resume.no_carry_on;
                            let wanted = super::workers::still_wanted(
                                &ledger,
                                ready,
                                &resume,
                                resume_all,
                                &structured,
                                now_ms(),
                            );
                            waiting
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .extend(wanted);
                        }
                    })?,
            )
        };
        let github_watch = crate::github::start(
            cfg.data_dir.clone(),
            Arc::clone(&events),
            Arc::clone(&stop),
            !policy.gh_read_off,
        )
        .unwrap_or_else(|_| {
            crate::log_line!("github.worker_unavailable");
            None
        });
        let github_webhook =
            crate::github::start_webhooks(&cfg.data_dir, Arc::clone(&events), Arc::clone(&stop))
                .unwrap_or_else(|_| {
                    crate::log_line!("github.webhook_start_failed");
                    None
                });
        let events_set_aside = events.set_aside().cloned();
        let startup_policy = read_policy(&cfg.data_dir.join(POLICY_FILE));
        Ok(Self {
            server: Some(server),
            stop,
            supervision_held,
            supervise_wake,
            list_held,
            spawn_record,
            ticker: Some(ticker),
            resume_wait,
            parked_helpers,
            mail_resume,
            git_watch: Some(git_watch),
            held_watch,
            github_watch,
            github_webhook,
            workspace_clean: Some(workspace_clean),
            preview_notice,
            browser_notice,
            supervisor,
            events,
            mesh,
            approvals,
            grants,
            spawner,
            shared,
            holder_confined: Arc::new(holder_confined),
            updates,
            chat: Arc::clone(&chat),
            devices,
            devices_watch: Some(devices_watch),
            previews,
            jobs: node_jobs,
            preview_watch: Some(preview_watch),
            transcript_writer,
            node_id: cfg.node_id.clone(),
            manifest_problems,
            missing_projects,
            policy_problems: startup_policy.problems,
            policy_problem_locs: startup_policy.problem_locs,
            events_set_aside,
            ledger,
            crashed: false,
            keep_agents: false,
            commands,
            _home_lock: home_lock,
        })
    }

    /// What a node killed without warning (`kill -9`) leaves behind, for tests (ADR-0060): it stops serving and supervising and
    /// records nothing more, and its agents' processes are not stopped (on Unix a terminal agent leads its own process group and
    /// outlives the node that way). They are left running for good.
    pub fn crash(mut self) {
        self.crashed = true;
    }

    /// ADR-0104 O2: the stop of `agora node` on a stop request. As dropping the node (what the held adapters said is recorded, the
    /// conversation, the usage and the ledger are written, the held adapters are let go), but no agent is ended and nothing more is
    /// said: the agents the node runs itself are left as a node ended from outside leaves them (ADR-0060: a terminal agent in its own
    /// session runs on and is found still running at the next start; an adapter sees its input end), and the hub learns that the
    /// node went from its connection, as before. Only the drop of a node in-process (tests, an embedding) ends its own agents.
    pub fn stop_keeping_agents(mut self) {
        self.keep_agents = true;
    }

    /// Tells the node's threads that it is stopping, as dropping it does first: the supervision loop takes nothing more from the
    /// agents, and the stop that follows ([`Drop`]) records what they said since (ADR-0104 O2). For a test that holds the supervisor
    /// while it stops the node, so the loop cannot take what is waiting before the stop does.
    pub fn begin_stop(&self) {
        self.stop.store(true, Ordering::Release);
        self.supervise_wake.notify();
    }

    /// t-9709, for a test only: while `on`, the supervision loop takes nothing from the agents and writes nothing for them (no tick),
    /// from the moment this returns (it is set under the supervisor's lock, which the loop reads it under). Returns how many of the
    /// loop's turns it held off so far.
    #[doc(hidden)]
    pub fn hold_supervision(&self, on: bool) -> u64 {
        let _s = self.supervisor.lock().unwrap_or_else(|e| e.into_inner());
        self.supervision_held.0.store(on, Ordering::Release);
        self.supervise_wake.notify();
        self.supervision_held.1.load(Ordering::Acquire)
    }

    /// t-13632, for a test only: while `on`, the supervision loop stops where it has let the supervisor's lock go and has written nothing of
    /// its list yet. Turned on, this returns once the loop stands there.
    #[doc(hidden)]
    pub fn hold_after_list(&self, on: bool) {
        self.list_held.store(u8::from(on), Ordering::Release);
        self.supervise_wake.notify();
        while on && self.list_held.load(Ordering::Acquire) != 2 {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// t-10692, for a test only: while `on`, the spawn record writes nothing to its file, so a start whose answer waits for its row
    /// on disk is not answered until it is let go.
    #[doc(hidden)]
    pub fn hold_spawn_writes(&self, on: bool) {
        self.spawn_record.hold_writes(on);
    }

    #[doc(hidden)]
    pub fn supervise_passes(&self) -> u64 {
        self.supervise_wake.passes()
    }

    pub fn socket(&self) -> Option<&Path> {
        self.server.as_ref().map(ControlServer::path)
    }
}

/// ADR-0155: an agent's identity from this node's ledger: an entry with the run of its first start, never one inferred from a later run.
struct LedgerIdentities {
    node: NodeId,
    ledger: Arc<crate::ledger::Ledger>,
}

impl crate::mesh_server::AgentIdentities for LedgerIdentities {
    fn identity(&self, agent: &AgentId) -> Option<agora_core::team::AgentIdentity> {
        let first = self.ledger.first_run(agent.as_str())?;
        Some(agora_core::team::AgentIdentity {
            node: self.node.clone(),
            agent: agent.clone(),
            first_run: agora_core::RunId::new(first),
        })
    }
}
