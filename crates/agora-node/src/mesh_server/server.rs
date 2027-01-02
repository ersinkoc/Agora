//! The mesh server: its socket, agents' endpoints, handoffs, dispatch and shutdown.

use super::*;

/// t-10672: how long a durable record's write may hold its agent's newer items back before the node's log says so.
const SLOW_DURABLE_WRITE_MS: u64 = 10_000;

/// What the first call to the hub did when `board_route_checked` returned `BoardRoute::Local`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum BoardAsk {
    /// The hub was not asked (negative cache, durable local board, or no remote link).
    NotAsked,
    /// The hub was asked and freshly answered `shared: false`.
    NotShared,
    /// The hub was asked and timed out or returned a link error.
    NoAnswer,
}

impl MeshServer {
    /// `dir` holds the per-agent sockets. Keep its path short: Unix socket paths are limited to about 100 bytes.
    pub fn new(dir: &Path, limits: Limits) -> io::Result<Self> {
        std::fs::create_dir_all(dir)?;
        let mesh = Arc::new(Mutex::new(Mesh::new(limits)));
        let stop = Arc::new(AtomicBool::new(false));
        let ids_file: Arc<Mutex<Option<PathBuf>>> = Arc::new(Mutex::new(None));
        let remote: Arc<RemoteSlot> = Arc::new(Mutex::new(None));
        let renewals = Arc::new(LeaseRenewals::default());
        let shares = Arc::new(Shares::default());
        let kept_tasks: Arc<Mutex<Option<kept_tasks::KeptTasks>>> = Arc::new(Mutex::new(None));
        // Leases expire on a clock, not on a call: sweep so a path frees up even if nobody asks about it. The same pass renews the
        // shared-board leases of running agents that are due (ADR-0039), without waiting for the hub.
        let ticker = {
            let (mesh, stop, ids_file, remote, renewals, shares, kept_tasks) = (
                Arc::clone(&mesh),
                Arc::clone(&stop),
                Arc::clone(&ids_file),
                Arc::clone(&remote),
                Arc::clone(&renewals),
                Arc::clone(&shares),
                Arc::clone(&kept_tasks),
            );
            std::thread::Builder::new()
                .name("agora-mesh-tick".into())
                .spawn(move || {
                    while !stop.load(Ordering::Acquire) {
                        let left = {
                            let mut m = mesh.lock().unwrap_or_else(|e| e.into_inner());
                            m.expire_leases(now_ms());
                            m.message_ids_left()
                        };
                        renew_due(&renewals, &remote);
                        tell_lost(&renewals, &mesh);
                        if let Some(store) = kept_tasks
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .as_mut()
                        {
                            store.flush(&mesh, &shares, false);
                        }
                        // Off the message path: a range near its end, or none had, is reserved here (file I/O, not under the lock).
                        if left.is_some_and(|n| n < IDS_PER_RESERVATION / 2) {
                            let file = ids_file.lock().unwrap_or_else(|e| e.into_inner()).clone();
                            if let Some(file) = file {
                                reserve_ids(&mesh, &file);
                            }
                        }
                        std::thread::sleep(Duration::from_millis(500));
                    }
                })?
        };
        let inbox_wakes = Arc::new(inbox_wakes::InboxWakes::default());
        let inbox_wake = Arc::new((Mutex::new(false), Condvar::new()));
        let inbox_flush_passes = Arc::new(std::sync::atomic::AtomicU64::new(0));
        {
            let wakes = Arc::clone(&inbox_wakes);
            let flush_wake = Arc::clone(&inbox_wake);
            mesh.lock()
                .unwrap_or_else(|e| e.into_inner())
                .on_arrival(Arc::new(move |agent| {
                    wakes.wake(agent);
                    *flush_wake.0.lock().unwrap_or_else(|e| e.into_inner()) = true;
                    flush_wake.1.notify_one();
                }));
        }
        Ok(Self {
            inbox_wakes,
            inbox_wake,
            inbox_flush_passes,
            helpers: Arc::new(Mutex::new(None)),
            shared_launch: Arc::new(Mutex::new(None)),
            state_reports: Arc::new(Mutex::new(None)),
            preview_suggest: Arc::new(Mutex::new(None)),
            identities: Arc::new(Mutex::new(None)),
            leader_gives: Arc::new(Mutex::new(None)),
            task_prompts: Mutex::new(None),
            remote_allowed: Arc::new(AtomicBool::new(true)),
            remote,
            subtasks_agreed: Arc::new(AtomicBool::new(false)),
            stands_open: Arc::new(AtomicUsize::new(0)),
            notice_link: Arc::new(AtomicBool::new(false)),
            wake_notice_link: Arc::new(AtomicBool::new(false)),
            wake_turn_link: AtomicBool::new(false),
            untold_gone: Arc::default(),
            lost_mail: Arc::default(),
            kept_mail: Arc::default(),
            team_hub: Arc::new(std::sync::atomic::AtomicU8::new(HUB_TEAM_OFF)),
            hub_leaders: Arc::default(),
            first_seen: Mutex::default(),
            take_next: Arc::new(TakeNext::default()),
            fleet: Arc::new(Fleet {
                allowed: AtomicBool::new(true),
                hub: AtomicBool::new(false),
                quota: AtomicBool::new(false),
                notices: AtomicBool::new(false),
                checkpoint: AtomicBool::new(false),
                give: AtomicBool::new(false),
                transfer: AtomicBool::new(false),
            }),
            shares,
            renewals,
            mesh,
            local_boards: Arc::new(Mutex::new(None)),
            kept_tasks,
            board_gate: Arc::default(),
            join_overflow: Mutex::new(HashMap::new()),
            local_review_available: AtomicBool::new(false),
            local_board_records: AtomicBool::new(false),
            team_writer: Arc::new(AtomicBool::new(local_board::TEAM_WRITER)),
            hub_teams: Arc::new(AtomicBool::new(false)),
            hub_statements: Arc::new(std::sync::OnceLock::new()),
            local_board_at: Mutex::new(None),
            local_board_refused: Arc::new(Mutex::new(Default::default())),
            local_board_events: Mutex::new(None),
            dir: dir.to_path_buf(),
            handoffs: Mutex::new(None),
            acceptance_notices: Mutex::new(None),
            durable_writes: DurableWrites::default(),
            carried: Mutex::new(CarriedRuns::default()),
            inbox_store: Arc::new(Mutex::new(None)),
            inbox_writer: Mutex::new(None),
            unread_salt: std::sync::OnceLock::new(),
            agents: Mutex::new(HashMap::new()),
            leaving: Mutex::new(HashMap::new()),
            left: Condvar::new(),
            #[cfg(test)]
            pause_leaving: Mutex::new(None),
            stop,
            flow_guard: std::sync::OnceLock::new(),
            flow_gives: std::sync::OnceLock::new(),
            flow_answers: Arc::new(Mutex::new(Vec::new())),
            ticker: Some(ticker),
            renewal_writer: Mutex::new(None),
            ids_file,
            dispatches: Arc::default(),
            failed_dispatches: Arc::default(),
            unanswered_claims: Arc::default(),
            release_link: AtomicBool::new(false),
            unreleased: Mutex::new(Vec::new()),
            host_notices: Arc::default(),
            machine_load: Arc::default(),
            jobs: Arc::default(),
            notices: Arc::new(crate::mesh_notice::Notices::default()),
            flow_checks: std::sync::OnceLock::new(),
            aside_claims: Mutex::new(Vec::new()),
        })
    }

    /// Startup only: called before the daemon registers any agent or opens
    /// its MCP endpoints. The ticker has no leases or messages yet.
    pub(crate) fn open_local_boards(
        &self,
        data: &Path,
        node: &str,
        projects: &std::collections::BTreeSet<String>,
    ) {
        *self
            .local_board_at
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some((data.to_path_buf(), node.to_owned()));
        let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        let mut candidate = self.mesh.lock().unwrap_or_else(|e| e.into_inner()).clone();
        match local_board::LocalBoards::open(data, node, projects, &mut candidate) {
            Ok(mut opened) => {
                // t-6454: one line for each card the store held that could not be read; it is kept beside the store.
                let aside = opened
                    .as_mut()
                    .map(local_board::LocalBoards::take_set_aside)
                    .unwrap_or_default();
                let mut claims = self.aside_claims.lock().unwrap_or_else(|e| e.into_inner());
                for card in aside {
                    crate::log_line!(
                        "local board: set aside card {} of project {} ({}), kept in {}",
                        card.id,
                        card.project,
                        card.reason,
                        local_board::rows_aside::FILE
                    );
                    if let Some(holder) = card.holder {
                        claims.push((AgentId::new(holder), card.id));
                    }
                }
                drop(claims);
                let records = opened.is_some();
                let available = opened.as_ref().is_some_and(|b| b.offers_review());
                if let Some(board) = &opened {
                    for project in board.promoted_projects() {
                        self.shares
                            .promote(project, board.promoted_lease_ids(project));
                    }
                }
                *boards = opened;
                *self.mesh.lock().unwrap_or_else(|e| e.into_inner()) = candidate;
                self.local_review_available
                    .store(available, Ordering::Release);
                self.local_board_records.store(records, Ordering::Release);
            }
            Err(error) => {
                crate::log_line!("local board: unavailable at startup: {error}");
                // t-6599: a store that is not set aside is never answered by an empty board in memory, whose tasks the next start
                // would not have: its board refuses for this run, and the store stays where it is for a start that can read it.
                let refused = match local_board::AsideNotKept::of(&error) {
                    // Its cards could not be kept beside it: the projects it holds, and those the policy names.
                    Some(refused) => Some(refused.projects.clone()),
                    // Damaged: set aside whole, and the next start opens an empty board (as before).
                    None if error.kind() == io::ErrorKind::InvalidData => {
                        match local_board::LocalBoards::quarantine(data) {
                            Ok(()) => None,
                            Err(error) => {
                                crate::log_line!(
                                    "local board: could not quarantine damaged store: {error}"
                                );
                                Some(projects.clone())
                            }
                        }
                    }
                    // Not read (an I/O error): the projects the policy names.
                    None => Some(projects.clone()),
                };
                if let Some(refused) = refused {
                    *self
                        .local_board_refused
                        .lock()
                        .unwrap_or_else(|e| e.into_inner()) = refused;
                }
            }
        }
        drop(boards);
        if !self
            .local_board_refused
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty()
        {
            crate::log_line!("kept task board: plain cards not kept in this run because a local board was refused");
            return;
        }
        let mut mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
        match kept_tasks::KeptTasks::open(data, node, &mut mesh) {
            Ok(store) => {
                // The writer's order is kept_tasks -> broker. Never acquire kept_tasks while
                // holding the broker: the 500 ms writer uses the opposite order.
                drop(mesh);
                *self.kept_tasks.lock().unwrap_or_else(|e| e.into_inner()) = Some(store);
            }
            Err(error) => crate::log_line!("kept task board: unavailable at startup: {error}"),
        }
    }

    /// ADR-0155 decision 8: from now on the project's tasks are written on the node's durable board, its Review left off, because its
    /// team needs a writer. A node without a board starts one; on any failure nothing changes and the broker keeps the project alone.
    pub(crate) fn adopt_local_board_without_review(&self, project: &str) -> io::Result<()> {
        let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        let started = boards.is_none();
        if started {
            let at = self
                .local_board_at
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            let Some((dir, node)) = at else {
                return Err(io::ErrorKind::NotFound.into());
            };
            *boards = Some(local_board::LocalBoards::start_empty(&dir, &node)?);
        }
        // Asked under the mesh lock, as `board_join` decides a legacy share there: one of the two wins, never both.
        let shared = || {
            self.shares.is_promoted(project)
                || self.shares.get(project).is_some_and(|(shared, _)| shared)
        };
        let result = match boards.as_mut() {
            Some(board) => board.adopt_without_review(project, &self.mesh, shared),
            None => Err(io::ErrorKind::NotFound.into()),
        };
        if result.is_err() && started {
            *boards = None;
        }
        if result.is_ok() {
            // Its changes are recorded from now on; the Review offer stays as it was.
            self.local_board_records.store(true, Ordering::Release);
        }
        result
    }

    /// Gives back the claims of agents that did not come back, on each board this machine keeps. How many boards could not be settled.
    pub(crate) fn release_unadopted_local_board_claims(&self) -> usize {
        let mut unsettled = 0;
        if let Some(boards) = self
            .local_boards
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_mut()
        {
            // One that moved to the shared board is settled there and takes no change here.
            let projects: Vec<_> = boards
                .projects()
                .filter(|project| {
                    boards.board_state(project) != agora_protocol::v1::LocalTaskBoardState::Promoted
                })
                .map(str::to_owned)
                .collect();
            for project in projects {
                if let Err(error) = boards.mutate(&self.mesh, &project, |mesh| {
                    mesh.release_orphans();
                    Ok(())
                }) {
                    unsettled += 1;
                    crate::log_line!(
                        "local board: could not settle orphaned claims: {}",
                        error.code.as_str()
                    );
                }
            }
        }
        self.mesh
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .release_plain_orphans();
        unsettled
    }

    pub(crate) fn has_local_boards(&self) -> bool {
        self.local_review_available.load(Ordering::Acquire)
    }

    pub(crate) fn prepare_local_promotion(
        &self,
        command: &agora_protocol::v1::BoardJoinV2,
        authority: [u8; 32],
        redact: impl Fn(&mut String, usize),
    ) -> Result<agora_protocol::v1::BoardJoinV2Result, agora_protocol::Error> {
        let project = &command.project_id;
        if !self.remote_allowed() {
            return Err(board_unavailable(project));
        }
        // t-15709: while the board is still this node's to write, no give starts for the project (the mark) and every give there not
        // yet typed is taken back, its card released, with no lock held (the take-back takes the supervisor's, the dispatches' and
        // this board's own). The mark ends with this prepare, whatever its outcome: past it the frozen board keeps gives out.
        let writable = {
            let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
            boards.as_mut().is_some_and(|b| {
                let writable = b.has_project(project)
                    && b.board_state(project) == agora_protocol::v1::LocalTaskBoardState::Writable;
                if writable {
                    b.set_handing_over(project, true);
                }
                writable
            })
        };
        if writable {
            let gives = self
                .leader_gives
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            if let Some(gives) = gives {
                gives.take_back_project(project);
            }
        }
        let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        let Some(board) = boards.as_mut() else {
            return Err(board_unavailable(project));
        };
        board.set_handing_over(project, false);
        // A give made in between (a person's, which the mark does not stop): the board is not frozen with its card claimed; the hub
        // asks again.
        if writable && self.dispatches().has_project_gives(project) {
            crate::log_line!(
                "hand-over: {project}: a give made while it was prepared; asked again later"
            );
            return Err(board_unavailable(project));
        }
        board
            .prepare_transfer(
                command,
                authority,
                self.hub_teams.load(Ordering::Acquire),
                &self.mesh,
                |agent| match self.take_next.reporting_run(agent) {
                    Ok(run) => Ok(Some(run)),
                    Err("supervisor_busy") => Err(io::Error::from(io::ErrorKind::WouldBlock)),
                    Err(_) => Ok(None),
                },
                redact,
                now_ms(),
            )
            .map_err(|_| board_unavailable(project))
    }

    pub(crate) fn commit_local_promotion(
        &self,
        commit: &agora_protocol::v1::BoardJoinCommit,
        authority: [u8; 32],
    ) -> Result<(), agora_protocol::Error> {
        use agora_protocol::v1::BoardJoinOutcome;
        let project = &commit.project_id;
        if !self.remote_allowed() {
            return Err(board_unavailable(project));
        }
        let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        let board = boards.as_mut().ok_or_else(|| board_unavailable(project))?;
        // t-15709: the flows the hand-over takes off this board, if the hub accepts it.
        let flows = board.flow_hashes(project);
        let completed = board
            .commit_transfer(commit, authority, &self.mesh)
            .map_err(|_| board_unavailable(project))?;
        drop(boards);
        if completed.is_some()
            && commit.outcome() == BoardJoinOutcome::Accepted
            && !flows.is_empty()
        {
            self.hand_over_ends_flows(project, &flows);
        }
        if let Some(completed) =
            completed.filter(|_| commit.outcome() == BoardJoinOutcome::Accepted)
        {
            self.shares.promote(project, completed.lease_ids(commit));
            self.mesh
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .retire_review_board(project);
            let moved: Vec<_> = completed
                .snapshot
                .leases
                .iter()
                .flat_map(|batch| {
                    batch
                        .paths
                        .iter()
                        .map(|path| (path.clone(), AgentId::new(&batch.agent_id)))
                })
                .collect();
            self.renewals
                .lock()
                .moved_to_board(project, &moved, mono_ms());
            self.renewals.changed();
            for entry in &completed.snapshot.tasks {
                if entry.owner_agent_id.is_empty()
                    || entry.state() == agora_protocol::v1::BoardJoinTaskState::Done
                {
                    continue;
                }
                if let Some(id) = commit
                    .task_ids
                    .iter()
                    .find(|pair| pair.source_task_id == entry.task_id)
                {
                    let _ = self.deliver_remote("hub", "board", &AgentId::new(&entry.owner_agent_id),
                        &json!({"board":"task_moved","from": id.source_task_id, "to": id.shared_task_id}).to_string(), &[]);
                }
            }
        }
        Ok(())
    }

    /// t-15709 (ADR-0169 decision 7): the board went to the hub, and with it its flows: their checks running here are ended (their answers
    /// dropped; the cards they would name are the hub's now) and any give of theirs still waiting is taken back, as at a Stop. Nothing
    /// is ended while a hand-over may still be refused: a refused one leaves the flow this board's.
    fn hand_over_ends_flows(&self, project: &str, flows: &[[u8; 32]]) {
        if let Some(checks) = self.flow_checks() {
            for sha256 in flows {
                checks.end(project, sha256, None);
            }
        }
        let gives = self
            .leader_gives
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if let Some(gives) = gives {
            for sha256 in flows {
                gives.flow_ended(project, sha256);
            }
        }
        crate::log_line!(
            "hand-over: {project}: its {} flow(s) here ended with the board, their checks and waiting gives with them",
            flows.len()
        );
    }

    /// ADR-0212: the ids of the finished cards and flows of the boards kept on this machine.
    pub(crate) fn finished_local_cards(&self) -> Vec<String> {
        let boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        boards.as_ref().map(|b| b.finished()).unwrap_or_default()
    }

    /// Full restatements and live deltas use the same event-log writer order.
    /// Release the board lock before touching the buffer.
    pub(crate) fn record_local_board_events(
        &self,
        full: bool,
        record: impl FnOnce(Vec<Body>) -> io::Result<()>,
    ) {
        use std::sync::TryLockError;
        if !self.local_board_records.load(Ordering::Acquire) {
            return;
        }
        let mut retry = if full {
            self.local_board_events
                .lock()
                .unwrap_or_else(|e| e.into_inner())
        } else {
            match self.local_board_events.try_lock() {
                Ok(guard) => guard,
                Err(TryLockError::Poisoned(err)) => err.into_inner(),
                Err(TryLockError::WouldBlock) => return,
            }
        };
        if !full && retry.is_some_and(|at| Instant::now() < at) {
            return;
        }
        let events = {
            let mut boards = if full {
                self.local_boards.lock().unwrap_or_else(|e| e.into_inner())
            } else {
                match self.local_boards.try_lock() {
                    Ok(guard) => guard,
                    Err(TryLockError::Poisoned(err)) => err.into_inner(),
                    Err(TryLockError::WouldBlock) => return,
                }
            };
            boards
                .as_mut()
                .map(|boards| boards.take_public_events(full || retry.is_some()))
        };
        if let Some(events) = events {
            *retry = record(events)
                .is_err()
                .then(|| Instant::now() + Duration::from_secs(1));
        }
    }

    pub(crate) fn local_review_report(
        &self,
        req: &agora_protocol::v1::LocalTaskReviewRead,
    ) -> Result<agora_protocol::v1::TaskReviewReport, agora_protocol::Error> {
        let mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
        let project = agora_core::fold_project_id(&req.project_id);
        if !mesh.review_enabled(&project) {
            return Err(board_unavailable(&project));
        }
        mesh.review_report(&project, &req.task_id, req.report_revision)
            .map_err(|e| e.to_error(&mesh.limits()))
    }

    pub(crate) fn local_review_decide(
        &self,
        req: &agora_protocol::v1::LocalTaskReviewDecide,
        reviewer: &str,
        at: u64,
    ) -> Result<(), agora_protocol::Error> {
        use agora_protocol::v1::TaskReviewDecision;
        let project = agora_core::fold_project_id(&req.project_id);
        if !self
            .mesh
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .review_enabled(&project)
        {
            return Err(board_unavailable(&project));
        }
        let accept = match req.decision() {
            TaskReviewDecision::Accept => true,
            TaskReviewDecision::Return => false,
            TaskReviewDecision::Unspecified => {
                return Err(agora_protocol::Error::new(
                    agora_protocol::ErrorCode::ProtocolInvalidMessage,
                )
                .with("field", "decision"));
            }
        };
        let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        let boards = boards.as_mut().ok_or_else(|| board_unavailable(&project))?;
        let kept = !accept && boards.flow_keeps_returned(&project, &req.task_id);
        let answer = match accept {
            true => agora_mesh::broker::ReviewAnswer::Accept,
            false => agora_mesh::broker::ReviewAnswer::Return {
                note: &req.return_note,
            },
        };
        // t-6485 (F2700): a decision the store could not read back is refused, never written.
        boards.mutate_readable(&self.mesh, &project, |candidate| {
            candidate
                .review_decide_kept(
                    &project,
                    &req.task_id,
                    req.report_revision,
                    reviewer,
                    answer,
                    at,
                    kept,
                )
                .map_err(|e| e.to_error(&candidate.limits()))
        })
    }

    /// ADR-0122 Amendment A: who answers the launcher of a shared server that names a secret. Connections made after this ask it.
    pub fn set_shared_launch(&self, launcher: Arc<dyn SharedLaunch>) {
        *self.shared_launch.lock().unwrap_or_else(|e| e.into_inner()) = Some(launcher);
    }

    /// ADR-0118: who takes the agents' own state reports ([`REPORT_STATE_METHOD`]). Without it every report is refused (`disabled`).
    pub fn set_state_reports(&self, reports: Arc<dyn StateReports>) {
        *self.state_reports.lock().unwrap_or_else(|e| e.into_inner()) = Some(reports);
    }

    /// ADR-0088: who raises an agent's preview suggestions. Connections made after this list `preview_suggest`.
    pub fn set_preview_suggest(&self, suggest: Arc<dyn PreviewSuggest>) {
        *self
            .preview_suggest
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(suggest);
    }

    /// ADR-0155: the node's record of who each agent is (its ledger). The team tools answer an agent's own role only by it; without it
    /// they still list the team, and say the caller's identity is not known.
    pub fn set_agent_identities(&self, identities: Arc<dyn AgentIdentities>) {
        *self.identities.lock().unwrap_or_else(|e| e.into_inner()) = Some(identities);
    }

    /// ADR-0155 slice 2: who carries out a leader's `task_give` (the node's control layer). Connections made after this list it for the
    /// leader a grant in force names.
    pub fn set_leader_gives(&self, gives: Arc<dyn LeaderGives>) {
        *self.leader_gives.lock().unwrap_or_else(|e| e.into_inner()) = Some(gives);
    }

    /// ADR-0155 slice 2 (t-2128 S8): the hub's dispatch of a leader's give on a shared project, to whoever carries out gives here
    /// ([`LeaderGives::receive`]); without one it is refused as a missing capability.
    pub(crate) fn receive_leader_give(
        &self,
        dispatch: &agora_protocol::v1::TaskDispatch,
    ) -> Result<agora_protocol::v1::CommandOk, agora_protocol::Error> {
        let gives = self
            .leader_gives
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .ok_or_else(|| {
                agora_protocol::Error::new(agora_protocol::ErrorCode::ProtocolCapabilityMissing)
                    .with(
                        "capability",
                        agora_protocol::handshake::TEAM_LEADER_GIVE_TARGET_V1,
                    )
            })?;
        gives.receive(dispatch)
    }

    /// ADR-0169 Amendment A decision 2 (t-6269 S3d-3a): the hub's dispatch of a flow's give on a shared project, to whoever carries out
    /// gives here ([`LeaderGives::receive_flow`]); without one it is refused as a missing capability.
    pub(crate) fn receive_flow_give(
        &self,
        dispatch: &agora_protocol::v1::TaskDispatch,
    ) -> Result<agora_protocol::v1::CommandOk, agora_protocol::Error> {
        let gives = self
            .leader_gives
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .ok_or_else(|| {
                agora_protocol::Error::new(agora_protocol::ErrorCode::ProtocolCapabilityMissing)
                    .with("capability", agora_protocol::handshake::FLOW_SHARED_V1)
            })?;
        gives.receive_flow(dispatch)
    }

    /// t-3205 S11a: the hub's probe and dispatch of a leader's hand-on on a shared project, to whoever carries out gives here
    /// ([`LeaderGives::probe_transfer`], [`LeaderGives::receive_transfer`]); without one it is refused as a missing capability.
    pub(crate) fn receive_leader_transfer(
        &self,
        cmd: &agora_protocol::v1::command_request::Command,
    ) -> Result<agora_protocol::v1::CommandOk, agora_protocol::Error> {
        use agora_protocol::v1::command_request::Command;
        let missing = || {
            agora_protocol::Error::new(agora_protocol::ErrorCode::ProtocolCapabilityMissing).with(
                "capability",
                agora_protocol::handshake::TEAM_MOVE_ON_QUOTA_TARGET_V1,
            )
        };
        let gives = self
            .leader_gives
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .ok_or_else(missing)?;
        match cmd {
            Command::TaskCheckpointProbe(p) => gives.probe_transfer(p),
            Command::TaskDispatch(d) => gives.receive_transfer(d),
            _ => Err(missing()),
        }
    }

    /// t-3205 S11a: whether this node offers `team.move_on_quota.target.v1`: its mesh writes teams and its policy lets leaders give at
    /// all (`team.leader_give` is not `off`). Each probe and dispatch checks the policy again (the one the node started with); having
    /// offered it is never trusted.
    pub(crate) fn leader_transfer_target_offered(&self) -> bool {
        self.team_writer()
            && self
                .leader_gives
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
                .is_some_and(|g| g.gives_from_here())
    }

    /// ADR-0156 slice 3 (t-3205 S8b step 2c-2): who drops the prompts of a task the hub's board handed on from an agent here.
    pub fn set_task_prompts(&self, prompts: Arc<dyn TaskPrompts>) {
        *self.task_prompts.lock().unwrap_or_else(|e| e.into_inner()) = Some(prompts);
    }

    /// ADR-0057: who answers the spawn tools. Connections made after this list them.
    pub fn set_helpers(&self, helpers: Arc<dyn Helpers>) {
        *self.helpers.lock().unwrap_or_else(|e| e.into_inner()) = Some(helpers);
    }

    /// Where messages for agents on other nodes go (the hub uplink). Without one they fail with `node.offline`.
    pub fn set_remote(&self, link: Arc<dyn RemoteLink>) {
        if !self.remote_allowed.load(Ordering::Acquire) {
            return;
        }
        *self.remote.lock().unwrap_or_else(|e| e.into_inner()) = Some(link);
    }

    /// Node policy `mesh.remote`: when false, messages to other nodes fail with `node.policy_denied` and messages from
    /// them are refused. Local messages are not affected.
    pub fn set_remote_allowed(&self, allowed: bool) {
        self.remote_allowed.store(allowed, Ordering::Release);
        if !allowed {
            *self.remote.lock().unwrap_or_else(|e| e.into_inner()) = None;
            // Its mesh no longer reaches the hub, so no shared board either: nothing is renewed, the board's leases end at their TTL.
            self.renewals.lock().clear();
            self.renewals.changed();
        }
    }

    /// ADR-0112: node policy `mesh.fleet`. With false the node neither offers `machines_list` nor asks the hub for its view, whatever
    /// the hub offers; `agents_list {scope: "hub"}` then lists this node's agents, `partial: true`.
    pub fn set_fleet_allowed(&self, allowed: bool) {
        self.fleet.allowed.store(allowed, Ordering::Release);
    }

    /// Whether the policy allows the hub-wide view (`mesh.fleet`, and `mesh.remote`: a node whose messages stay here asks the hub
    /// nothing): the node offers `mesh.fleet_status.v1` to the hub only then.
    pub fn fleet_allowed(&self) -> bool {
        self.fleet.allowed.load(Ordering::Acquire) && self.remote_allowed.load(Ordering::Acquire)
    }

    /// The ordinary board can answer a repeat only while its local writer opened successfully.
    pub(crate) fn kept_tasks_available(&self) -> bool {
        self.remote_allowed()
            && self
                .kept_tasks
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_some()
    }

    /// The capabilities the hub agreed on in its `Welcome` (each connection): the view is offered while they include
    /// `mesh.fleet_status.v1`, so a reconnect to an older hub withdraws it.
    pub fn hub_welcomed(&self, capabilities: &[String]) {
        let has = capabilities
            .iter()
            .any(|c| c == agora_protocol::handshake::FLEET_STATUS_V1);
        self.fleet.hub.store(has, Ordering::Release);
        self.fleet.quota.store(
            capabilities
                .iter()
                .any(|c| c == agora_protocol::handshake::QUOTA_VIEW_V1),
            Ordering::Release,
        );
        self.fleet.notices.store(
            capabilities
                .iter()
                .any(|c| c == agora_protocol::handshake::BOARD_PROJECT_NOTICES_V1),
            Ordering::Release,
        );
        self.hub_teams.store(
            self.team_writer()
                && capabilities
                    .iter()
                    .any(|c| c == agora_protocol::handshake::TEAM_V1),
            Ordering::Release,
        );
        self.subtasks_agreed.store(
            capabilities
                .iter()
                .any(|c| c == agora_protocol::handshake::BOARD_SUBTASKS_V1),
            Ordering::Release,
        );
        self.wake_notice_link.store(
            capabilities
                .iter()
                .any(|c| c == agora_protocol::handshake::MESH_WAKE_NOTICE_V1),
            Ordering::Release,
        );
        self.wake_turn_link.store(
            capabilities
                .iter()
                .any(|c| c == agora_protocol::handshake::MESH_WAKE_TURN_V1),
            Ordering::Release,
        );
        self.notice_link.store(
            capabilities
                .iter()
                .any(|c| c == agora_protocol::handshake::MESH_NOTICE_V1),
            Ordering::Release,
        );
        self.fleet.checkpoint.store(
            capabilities
                .iter()
                .any(|c| c == agora_protocol::handshake::TASK_CHECKPOINT_SHARED_V1),
            Ordering::Release,
        );
        self.take_next.agreed.store(
            capabilities
                .iter()
                .any(|c| c == agora_protocol::handshake::BOARD_TAKE_NEXT_V1),
            Ordering::Release,
        );
        self.fleet.give.store(
            capabilities
                .iter()
                .any(|c| c == agora_protocol::handshake::TEAM_LEADER_GIVE_TARGET_V1),
            Ordering::Release,
        );
        self.fleet.transfer.store(
            capabilities
                .iter()
                .any(|c| c == agora_protocol::handshake::TEAM_MOVE_ON_QUOTA_TARGET_V1),
            Ordering::Release,
        );
        self.team_hub.store(
            if capabilities
                .iter()
                .any(|c| c == agora_protocol::handshake::TEAM_V1)
            {
                HUB_TEAM_UNKNOWN
            } else {
                HUB_TEAM_OFF
            },
            Ordering::Release,
        );
        self.release_link.store(
            capabilities
                .iter()
                .any(|c| c == agora_protocol::handshake::BOARD_HISTORY_V1),
            Ordering::Release,
        );
        self.retry_shared_releases();
    }

    /// Gives back again what the hub did not take yet, at the same claims, while a link is up that takes them. A second arrival changes
    /// nothing: the claim is over by then.
    fn retry_shared_releases(&self) {
        if !self.release_link.load(Ordering::Acquire) {
            return;
        }
        let pending = std::mem::take(
            &mut *self
                .failed_dispatches
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
        );
        for failed in &pending {
            self.give_back_again(&failed.given, failed.reason, failed.lost, None);
        }
        let unanswered = std::mem::take(
            &mut *self
                .unanswered_claims
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
        );
        for claim in unanswered {
            self.give_back_unanswered(claim);
        }
    }

    /// t-18337: watches the claim of the give of `task` to `agent` under `flow`, made with `reference`. When this node gave up on it and
    /// the hub did not refuse it, it is given back. t-18528: the same for a person's or a leader's give, which has a reference and no
    /// flow; the hub finds its claim by the record the claim wrote beside its provenance.
    pub(super) fn watch_claim(
        &self,
        project: &str,
        agent: &AgentId,
        task: &str,
        flow: Option<[u8; 32]>,
        reference: &[u8],
    ) -> Arc<ClaimWatch> {
        let claim = UnansweredClaim {
            given: crate::task_dispatch::Given {
                agent: agent.clone(),
                task_id: task.to_owned(),
                shared: true,
                anchor: Some(crate::task_dispatch::DispatchAnchor {
                    project: project.to_owned(),
                    revision: 0,
                    previous: None,
                }),
                leader: flow.map(|flow| crate::task_dispatch::LeaderTag {
                    with_skips: false,
                    flow_ends: 0,
                    project: project.to_owned(),
                    grant_version: 0,
                    expires_at_ms: 0,
                    flow: Some(flow),
                    run: None,
                }),
            },
            digest: crate::device_trust::hex(
                ring::digest::digest(&ring::digest::SHA256, reference).as_ref(),
            ),
            noted: flow.and_then(|_| {
                self.hub_statements()
                    .and_then(|teams| teams.noted_give(project, task))
            }),
            lost: None,
        };
        let (queue, dispatches) = (
            Arc::clone(&self.unanswered_claims),
            Arc::clone(&self.dispatches),
        );
        Arc::new(ClaimWatch {
            asked: (claim.given.clone(), claim.digest.clone()),
            dispatches: Arc::clone(&dispatches),
            state: Mutex::default(),
            settle: Box::new(move |said| {
                let asked = claim.clone();
                let mut claim = claim.clone();
                match (said, claim.given.anchor.as_mut()) {
                    (ClaimSaid::Refused, _) => asked.settled(&dispatches),
                    (ClaimSaid::Made(revision), Some(anchor)) => {
                        anchor.revision = revision;
                        claim.wait_for_the_hub(&queue, &dispatches);
                        // Named by its revision now.
                        asked.settled(&dispatches);
                    }
                    _ => claim.wait_for_the_hub(&queue, &dispatches),
                }
            }),
        })
    }

    /// Gives back a claim that got no answer. Nothing of it runs or waits here, so only its row and the give's record go.
    fn give_back_unanswered(&self, mut claim: UnansweredClaim) {
        let (queue, dispatches) = (
            Arc::clone(&self.unanswered_claims),
            Arc::clone(&self.dispatches),
        );
        let link = self
            .remote
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let (Some(link), Some(anchor)) = (link, claim.given.anchor.clone()) else {
            return claim.wait_for_the_hub(&queue, &dispatches);
        };
        let (agent, task) = (claim.given.agent.clone(), claim.given.task_id.clone());
        let args = if anchor.revision == 0 {
            json!({"task_id": task, "dispatch_digest": claim.digest})
        } else {
            json!({"task_id": task, "claim_revision": anchor.revision.to_string()})
        };
        let teams = self.hub_statements().map(Arc::clone);
        let project = anchor.project;
        let of = project.clone();
        link.release_dispatch(
            agent.as_str(),
            &project,
            &args.to_string(),
            agora_protocol::v1::DispatchFailureReason::Refused,
            Box::new(move |result| match released(&result) {
                Released::Yes => {
                    crate::log_line!(
                        "task {}: its claim for {} got no answer in time; given back",
                        claim.given.task_id,
                        claim.given.agent.as_str()
                    );
                    let flow = claim.given.leader.as_ref().and_then(|t| t.flow);
                    if let (Some(teams), Some(flow)) = (teams, flow) {
                        let task = &claim.given.task_id;
                        if teams.noted_give(&of, task) == claim.noted {
                            let agent = claim.given.agent.as_str();
                            teams.forget_flow_give(&of, &flow, task, agent, Default::default());
                        }
                    }
                    claim.settled(&dispatches);
                }
                Released::No => claim.settled(&dispatches),
                Released::NotFound => {
                    let lost = NotFound::once_more(claim.lost, std::time::Instant::now());
                    if lost.for_good() {
                        claim.settled(&dispatches);
                    } else {
                        claim.lost = Some(lost);
                        claim.wait_for_the_hub(&queue, &dispatches);
                    }
                }
                Released::Unknown => claim.wait_for_the_hub(&queue, &dispatches),
            }),
        );
    }

    pub(crate) fn hub_disconnected(&self) {
        self.hub_teams.store(false, Ordering::Release);
        self.subtasks_agreed.store(false, Ordering::Release);
        self.notice_link.store(false, Ordering::Release);
        self.release_link.store(false, Ordering::Release);
        self.wake_notice_link.store(false, Ordering::Release);
        self.wake_turn_link.store(false, Ordering::Release);
        self.team_hub.store(HUB_TEAM_OFF, Ordering::Release);
        self.take_next.agreed.store(false, Ordering::Release);
        self.fleet.hub.store(false, Ordering::Release);
        self.fleet.quota.store(false, Ordering::Release);
        self.fleet.notices.store(false, Ordering::Release);
        self.fleet.checkpoint.store(false, Ordering::Release);
        self.fleet.give.store(false, Ordering::Release);
        self.fleet.transfer.store(false, Ordering::Release);
    }

    /// ADR-0156 slice 2 (t-2155): whether this node offers its agents the plan-limit tools at all: only while its messages may cross
    /// nodes (`mesh.remote`), since it answers them by asking the hub. The node offers `usage.quota_view.v1` only then.
    pub fn quota_tools_allowed(&self) -> bool {
        self.remote_allowed.load(Ordering::Acquire)
    }

    /// ADR-0131: node policy `mesh.take_next` (default off).
    pub fn set_take_next_allowed(&self, allowed: bool) {
        self.take_next.allowed.store(allowed, Ordering::Release);
    }

    /// ADR-0131: who names an agent's run and says whether it may ask.
    pub fn set_take_next_gate(&self, gate: Arc<dyn TakeNextGate>) {
        *self
            .take_next
            .gate
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = RunSources {
            live: Some(gate),
            ..RunSources::default()
        };
    }

    /// ADR-0131: whether the node offers `board.take_next.v1` to the hub.
    pub(crate) fn take_next_offered(&self) -> bool {
        self.take_next.may_offer(&self.remote_allowed)
    }

    pub(crate) fn remote_allowed(&self) -> bool {
        self.remote_allowed.load(Ordering::Acquire)
    }

    /// Opens the node-local inbox before agents are taken up or the hub connects.
    /// ADR-0039: keeps the shared-board leases this node renews in `<data_dir>/sessions/lease-renewals.json` (owner-only, replaced
    /// whole by a rename), so that an agent taken up again after a node restart keeps having its leases renewed. Reads what the last
    /// run kept (rows wait for their agent to join the mesh again; the ones whose end passed are dropped) and starts the writer, which
    /// writes off the ticker and off the hub's answers whenever the table changed. Called before agents are taken up. A file that is
    /// not a renewals file is set aside (renamed, never deleted); one that cannot be read is left as it is and nothing is restored.
    pub fn open_lease_renewals(&self, data_dir: &Path) -> io::Result<()> {
        use std::io::Read as _;
        let dir = data_dir.join(crate::ledger::LEDGER_DIR);
        std::fs::create_dir_all(&dir)?;
        agora_platform::restrict_to_owner(&dir)?;
        let file = dir.join(LEASE_RENEWALS_FILE);
        let set_aside = || {
            let mut aside = file.as_os_str().to_owned();
            aside.push(format!(".unreadable-{}", now_ms()));
            std::fs::rename(&file, PathBuf::from(aside))
        };
        match std::fs::File::open(&file) {
            Ok(f) => {
                let mut bytes = Vec::new();
                f.take(lease_renewal::MAX_FILE_BYTES + 1)
                    .read_to_end(&mut bytes)?;
                match lease_renewal::decode(&bytes, mono_ms(), now_ms()) {
                    Ok(rows) => self.renewals.lock().restore(rows),
                    Err(lease_renewal::FormatError) => set_aside()?,
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        *self.renewals.file.lock().unwrap_or_else(|e| e.into_inner()) = Some(file);
        let mut writer = self
            .renewal_writer
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if writer.is_none() {
            let (renewals, stop) = (Arc::clone(&self.renewals), Arc::clone(&self.stop));
            *writer = Some(
                std::thread::Builder::new()
                    .name("agora-lease-keep".into())
                    .spawn(move || loop {
                        {
                            let t = renewals.lock();
                            let _ = renewals
                                .wake
                                .wait_timeout(t, Duration::from_secs(1))
                                .unwrap_or_else(|e| e.into_inner());
                        }
                        renewals.persist();
                        if stop.load(Ordering::Acquire) {
                            break;
                        }
                    })?,
            );
        }
        Ok(())
    }

    /// ADR-0039: the agents the holder kept have all been taken up again: rows the last run kept for any other agent are dropped
    /// (an agent resumed later is a new run, whose leases the hub gave back when it saw the old one end).
    pub fn forget_unadopted_lease_renewals(&self) {
        self.renewals.lock().drop_pending();
        self.renewals.changed();
    }

    /// ADR-0039: the node stops: the renewal table is written as it is now and not again, so agents leaving the mesh as the node
    /// stops do not take their rows with them (the holder keeps those agents running, and the next run takes them up).
    pub fn freeze_lease_renewals(&self) {
        self.renewals.stop_keeping();
    }

    /// ADR-0039: how the node renews (a test shortens it; the node uses [`lease_renewal::Policy::default`]).
    pub fn set_lease_renewal_policy(&self, policy: lease_renewal::Policy) {
        self.renewals.lock().set_policy(policy);
    }

    /// ADR-0039: how many of `agent`'s shared-board leases this node renews.
    pub fn renewing(&self, agent: &AgentId) -> usize {
        self.renewals.lock().renewing(agent)
    }

    pub(crate) fn open_handoffs(&self, data_dir: &Path) -> io::Result<()> {
        let store = crate::handoff_store::Store::open(&data_dir.join("handoffs"))?;
        if let Some(last) = store.records().map(|record| record.number).max() {
            // A restored record must never collide with a new message. The normal
            // reservation, after startup, extends this floor on disk.
            let next = last + 1;
            self.mesh
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .reserve_ids(next, next);
        }
        *self.handoffs.lock().unwrap_or_else(|e| e.into_inner()) = Some(Handoffs {
            store,
            runs: HashMap::new(),
        });
        // t-6322 (step 2b-2b): the runs agents carry since a resume for mail.
        *self.carried.lock().unwrap_or_else(|e| e.into_inner()) =
            CarriedRuns::load(data_dir.join("handoff-carried-runs"));
        Ok(())
    }

    /// ADR-0079: opens the durable copy of the runs' ordinary inboxes in `<data>/inboxes` and starts its writer. The broker's ids are
    /// kept above every number a file holds, as for the handoff records. Called before agents are taken up.
    pub(crate) fn open_inboxes(&self, data_dir: &Path) -> io::Result<()> {
        let capacity = self
            .mesh
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .inbox_capacity();
        let (store, highest) =
            crate::inbox_store::InboxStore::open(&data_dir.join("inboxes"), capacity)?;
        if highest > 0 {
            let next = highest + 1;
            self.mesh
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .reserve_ids(next, next);
        }
        *self.inbox_store.lock().unwrap_or_else(|e| e.into_inner()) = Some(store);
        let (mesh, store, kept, stop, wake, passes) = (
            Arc::clone(&self.mesh),
            Arc::clone(&self.inbox_store),
            Arc::clone(&self.kept_mail),
            Arc::clone(&self.stop),
            Arc::clone(&self.inbox_wake),
            Arc::clone(&self.inbox_flush_passes),
        );
        let writer = std::thread::Builder::new()
            .name("agora-mesh-inboxes".into())
            .spawn(move || {
                const INBOX_IDLE_CAP: Duration = Duration::from_secs(1);
                let mut backed_off = false;
                while !stop.load(Ordering::Acquire) {
                    {
                        let mut dirty = wake.0.lock().unwrap_or_else(|e| e.into_inner());
                        if !*dirty && !stop.load(Ordering::Acquire) {
                            let (guard, _) = wake
                                .1
                                .wait_timeout(dirty, INBOX_IDLE_CAP)
                                .unwrap_or_else(|e| e.into_inner());
                            dirty = guard;
                        }
                        if stop.load(Ordering::Acquire) {
                            break;
                        }
                        *dirty = false;
                    }
                    // Gather bursts for INBOX_FLUSH_EVERY once something is unwritten (or cap elapsed).
                    std::thread::sleep(INBOX_FLUSH_EVERY);
                    passes.fetch_add(1, Ordering::Relaxed);
                    let owes = flush_inboxes(&mesh, &store, &kept);
                    if owes && !backed_off {
                        // Failed or bounded write: retry once after 50 ms, then back off to the 1 s cap.
                        *wake.0.lock().unwrap_or_else(|e| e.into_inner()) = true;
                        backed_off = true;
                    } else if !owes {
                        backed_off = false;
                    }
                }
            })?;
        *self.inbox_writer.lock().unwrap_or_else(|e| e.into_inner()) = Some(writer);
        Ok(())
    }

    /// ADR-0147 Amendment B: reads (or makes, at the first start) the salt of the unread items' keys in `data_dir`. Without it only
    /// the posts from the hub are keyed.
    pub(crate) fn open_unread_salt(&self, data_dir: &Path) -> io::Result<()> {
        let salt = crate::unread_keys::open_salt(data_dir)?;
        let _ = self.unread_salt.set(salt);
        Ok(())
    }

    /// ADR-0079: after the holder's agents were taken up, the inbox files of runs none of them runs as go (their runs ended while no
    /// node was there). t-13655: but those of an interrupted agent whose process is not surely gone stay: when the holder did not answer
    /// at this start its agents run on (t-13472), and the start that takes them up again finds their mail and read marks. The ledger
    /// bounds how many (it forgets an interrupted agent in time), and a later sweep takes the rest.
    pub(crate) fn sweep_inboxes(&self, ledger: &crate::ledger::Ledger) {
        let spare = self.spare_with_kept(ledger);
        if let Some(store) = self
            .inbox_store
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            store.sweep(&spare);
        }
    }

    /// The runs a start's sweep leaves: [`spare_runs`] and, ADR-0211, those kept for a resume of the same conversation. t-19518: and,
    /// while the ledger may have forgotten an agent that runs, every run it does not name.
    fn spare_with_kept(&self, ledger: &crate::ledger::Ledger) -> Vec<[u8; 16]> {
        let mut spare = spare_runs(ledger);
        spare.extend(
            self.kept_mail
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .runs(),
        );
        if ledger.may_forget() {
            let named: Vec<_> = ledger.entries().iter().filter_map(|e| e.run).collect();
            let store = self.inbox_store.lock().unwrap_or_else(|e| e.into_inner());
            let there = store.as_ref().map(|s| s.runs()).unwrap_or_default();
            spare.extend(there.into_iter().filter(|r| !named.contains(r)));
        }
        spare
    }

    /// t-13886: before [`Self::sweep_inboxes`] at a start: the unread mail in the files the sweep removes, as one notice per
    /// recipient and sender ([`crate::lost_mail`], [`agora_mesh::broker::Mesh::senders_of_lost`]), written with what an earlier start
    /// left into `data_dir`'s list before any file goes. `Err` when the list cannot be written: the caller then sweeps nothing this
    /// time (the files wait for the next start), so no deleted mail goes untold. Returns how many notices were planned.
    ///
    /// ADR-0211: first, the files kept for agents that may resume the same conversation (`resumable` says which kinds can resume one)
    /// are listed in `data_dir`'s kept list, written before anything goes; those files are neither told of nor swept.
    pub(crate) fn plan_lost_mail(
        &self,
        ledger: &crate::ledger::Ledger,
        node_id: &str,
        data_dir: &Path,
        now_ms: u64,
        resumable: &dyn Fn(&str) -> bool,
    ) -> io::Result<usize> {
        {
            let path = crate::inbox_kept::path(data_dir);
            let mut kept = self.kept_mail.lock().unwrap_or_else(|e| e.into_inner());
            kept.path = Some(path.clone());
            let now: Vec<crate::inbox_kept::Keepable> = ledger
                .interrupted()
                .iter()
                .filter(|e| crate::inbox_kept::keeps(e, resumable))
                .filter_map(crate::inbox_kept::Keepable::of)
                .collect();
            let inboxes = data_dir.join("inboxes");
            let there = |run: &[u8; 16]| inboxes.join(crate::ledger::run_hex(run)).exists();
            // A list that cannot be read keeps nothing: the files it named are swept and told of below.
            kept.list = crate::inbox_kept::load(&path)
                .map(|earlier| crate::inbox_kept::merged(&earlier, &now, now_ms, &there))
                .unwrap_or_default();
            crate::inbox_kept::save(&path, &kept.list)?;
        }
        self.lost_mail
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .path = Some(crate::lost_mail::path(data_dir));
        // Worked out before the store's lock is taken: the kept list's lock is never taken under it.
        let spare = self.spare_with_kept(ledger);
        let unread = self
            .inbox_store
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|s| s.unread_of_swept(&spare))
            .unwrap_or_default();
        self.plan_lost(unread, ledger, node_id, now_ms, false)
    }

    /// ADR-0211: a resume that continues `agent`'s conversation (never a new session) begins. When a file is kept for it, the one token
    /// of this launch: only [`Self::adopt_kept`] with it gives the kept mail to the run the launch starts, once. Another resume of it under
    /// way has a token of its own (t-17901); the first of them to adopt (its start went through) spends both. `None` when nothing is kept.
    pub(crate) fn begin_kept_resume(&self, agent: &AgentId) -> Option<u64> {
        let mut kept = self.kept_mail.lock().unwrap_or_else(|e| e.into_inner());
        if kept.runs_of(agent).is_empty() {
            return None;
        }
        // t-17901: a launch beside another is armed too. Which of them starts the agent is decided later, under the supervisor's lock,
        // and that one takes the mail ([`Self::adopt_kept`]): the first to ask is not always the one that starts it.
        kept.next_token += 1;
        let token = kept.next_token;
        kept.resuming
            .entry(agent.clone())
            .or_default()
            .insert(token);
        Some(token)
    }

    /// ADR-0211: the launch of `token` ended without giving the kept mail (it failed, or [`Self::adopt_kept`] took it already): the
    /// token is spent. The file stays kept.
    pub(crate) fn end_kept_resume(&self, agent: &AgentId, token: u64) {
        let mut kept = self.kept_mail.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(tokens) = kept.resuming.get_mut(agent) {
            tokens.remove(&token);
            if tokens.is_empty() {
                kept.resuming.remove(agent);
            }
        }
    }

    /// ADR-0211: the launch of `token` started `agent` as `run`: `run` takes the kept inbox and read mark (the store binds them to it,
    /// and the kept files go once `run`'s own file holds them). What reached the agent since its start stays, numbered above the kept
    /// items, and the kept read mark never marks it read (marks only rise). Spends the token; `false` when nothing was given.
    pub(crate) fn adopt_kept(&self, agent: &AgentId, token: u64, run: [u8; 16]) -> bool {
        let mut kept = self.kept_mail.lock().unwrap_or_else(|e| e.into_inner());
        if !kept.resuming.get(agent).is_some_and(|t| t.contains(&token)) {
            return false;
        }
        // Every launch's token is spent: one beside it that is refused later takes nothing.
        kept.resuming.remove(agent);
        let from = kept.runs_of(agent);
        // The store's lock is held until the items are in the ring: the writer's pass takes the store and then the ring, so it never
        // sees the run bound to the kept files (and about to remove them) with a ring that does not hold their items yet. The kept files
        // are read here under the supervisor's lock (at most their bounds, as `bind` does); the run was started a moment ago, so it has
        // read nothing that the kept read mark could fall below.
        let mut store = self.inbox_store.lock().unwrap_or_else(|e| e.into_inner());
        let Some(restored) = store.as_mut().and_then(|s| s.adopt(agent, run, &from)) else {
            return false;
        };
        self.wake_inboxes();
        #[cfg(test)]
        tests_hook::during_adopt(&self.mesh, &self.inbox_store);
        let mut mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
        let newest = newest_of(&restored.messages);
        mesh.restore_inbox(agent, restored.messages);
        // The kept mark only rises, and wins here: the run's own mark is still what its join set, the newest of an inbox that held
        // nothing (a run minted a moment ago can have been handed no durable record: `bind_handoff_run` gives a new run only records sent
        // to it or to a run it carries, and an interrupted run is carried by none).
        if let Some(n) = restored.mark {
            mesh.restore_read_mark(agent, n);
            restore_above(&mut mesh, agent, restored.above.as_ref(), newest);
        }
        drop(mesh);
        drop(store);
        drop(kept);
        crate::log_line!(
            "mesh: {} resumed its conversation with its kept inbox",
            agent.as_str()
        );
        true
    }

    /// ADR-0211: the kept inboxes that no resume of the same conversation can take any more go, each sender told (t-13886): its agent's
    /// entry is no longer interrupted (a stop, a forget, a run that took nothing) or is on another conversation, and no run is taking the
    /// file; or the file is past
    /// [`crate::inbox_kept::kept_until`]. Never one whose resume is under way: decided under the kept list's lock, as the arm is. Run at
    /// each round of the resume for mail, before [`Self::tell_lost`]. Returns how many went.
    pub(crate) fn drop_kept(
        &self,
        ledger: &crate::ledger::Ledger,
        node_id: &str,
        now_ms: u64,
    ) -> usize {
        let mut kept = self.kept_mail.lock().unwrap_or_else(|e| e.into_inner());
        if kept.list.is_empty() {
            return 0;
        }
        let gone: Vec<crate::inbox_kept::Kept> = {
            let store = self.inbox_store.lock().unwrap_or_else(|e| e.into_inner());
            kept.list
                .iter()
                .filter(|k| {
                    let agent = AgentId::new(k.agent.clone());
                    if kept.resuming.contains_key(&agent) {
                        return false;
                    }
                    let adopting = store
                        .as_ref()
                        .is_some_and(|s| k.run().is_some_and(|r| s.adopting(&agent).contains(&r)));
                    if adopting {
                        return false;
                    }
                    !kept_waits(ledger, k) || now_ms >= crate::inbox_kept::kept_until(k.kept_at_ms)
                })
                .cloned()
                .collect()
        };
        // A file that cannot be read now cannot say whom to tell: it stays, on the disk and on the list, for the next round; past its
        // day it goes, its senders untold, said in the log.
        let gone: Vec<crate::inbox_kept::Kept> = {
            let store = self.inbox_store.lock().unwrap_or_else(|e| e.into_inner());
            gone.into_iter()
                .filter(|k| {
                    let readable = k
                        .run()
                        .is_some_and(|r| store.as_ref().is_some_and(|s| s.readable(&r)));
                    if readable {
                        return true;
                    }
                    let past = now_ms >= crate::inbox_kept::kept_until(k.kept_at_ms);
                    if past {
                        crate::log_line!(
                            "mesh: the inbox kept for {} cannot be read; it goes after its day and its senders could not be told",
                            k.agent
                        );
                    }
                    past
                })
                .collect()
        };
        if gone.is_empty() {
            return 0;
        }
        let unread: Vec<agora_mesh::broker::Message> = {
            let store = self.inbox_store.lock().unwrap_or_else(|e| e.into_inner());
            gone.iter()
                .filter_map(|k| k.run().map(|run| (run, AgentId::new(k.agent.clone()))))
                .flat_map(|(run, agent)| {
                    store
                        .as_ref()
                        .map(|s| s.unread_of_run(&run, &agent))
                        .unwrap_or_default()
                })
                .collect()
        };
        // Told before any file goes: a list that cannot be written keeps the files for the next round.
        if let Err(e) = self.plan_lost(unread, ledger, node_id, now_ms, false) {
            crate::log_line!("mesh: unread mail of kept inboxes not planned ({e}); they stay");
            return 0;
        }
        if let Some(s) = self
            .inbox_store
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            for run in gone.iter().filter_map(crate::inbox_kept::Kept::run) {
                s.remove_run(&run);
            }
        }
        kept.list.retain(|k| !gone.contains(k));
        kept.save();
        gone.len()
    }

    /// ADR-0211 point 5: kept mail that has waited unread [`crate::inbox_kept::UNREAD_NOTICE_MS`] since its first keep tells each sender
    /// once, `notice=unread route=resume reason=interrupted`, while it still waits for a resume (never past its day, never during a
    /// resume or a hand-over). A later drop tells "deleted" once more; nothing is said twice. A file that cannot be read now is asked
    /// again at the next round. Run at each round of the resume for mail, before [`Self::drop_kept`]. Returns how many notices were
    /// planned.
    pub(crate) fn tell_kept_unread(
        &self,
        ledger: &crate::ledger::Ledger,
        node_id: &str,
        now_ms: u64,
    ) -> usize {
        let mut kept = self.kept_mail.lock().unwrap_or_else(|e| e.into_inner());
        let due: Vec<crate::inbox_kept::Kept> = {
            let store = self.inbox_store.lock().unwrap_or_else(|e| e.into_inner());
            kept.list
                .iter()
                .filter(|k| {
                    let agent = AgentId::new(k.agent.clone());
                    !k.told_unread
                        && now_ms
                            >= k.kept_at_ms
                                .saturating_add(crate::inbox_kept::UNREAD_NOTICE_MS)
                        && now_ms < crate::inbox_kept::kept_until(k.kept_at_ms)
                        && !kept.resuming.contains_key(&agent)
                        && kept_waits(ledger, k)
                        && k.run().is_some_and(|r| {
                            store
                                .as_ref()
                                .is_some_and(|s| s.readable(&r) && !s.adopting(&agent).contains(&r))
                        })
                })
                .cloned()
                .collect()
        };
        if due.is_empty() {
            return 0;
        }
        let unread: Vec<agora_mesh::broker::Message> = {
            let store = self.inbox_store.lock().unwrap_or_else(|e| e.into_inner());
            due.iter()
                .filter_map(|k| k.run().map(|run| (run, AgentId::new(k.agent.clone()))))
                .flat_map(|(run, agent)| {
                    store
                        .as_ref()
                        .map(|s| s.unread_of_run(&run, &agent))
                        .unwrap_or_default()
                })
                .collect()
        };
        // Marked told first: a crash before the notice is planned loses it rather than telling it twice.
        let mark = |kept: &mut KeptMail, told: bool| {
            for k in kept.list.iter_mut().filter(|k| due.contains(k)) {
                k.told_unread = told;
            }
            kept.save();
        };
        mark(&mut kept, true);
        let planned = match self.plan_lost(unread, ledger, node_id, now_ms, true) {
            Ok(n) => n,
            Err(e) => {
                crate::log_line!(
                    "mesh: unread mail of kept inboxes not planned ({e}); asked again"
                );
                mark(&mut kept, false);
                return 0;
            }
        };
        planned
    }

    /// t-13886: `unread`, the items of files about to go, as one notice per recipient and sender, added to the list and written before
    /// the caller removes any file. Returns how many notices were planned.
    fn plan_lost(
        &self,
        unread: Vec<agora_mesh::broker::Message>,
        ledger: &crate::ledger::Ledger,
        node_id: &str,
        now_ms: u64,
        still_kept: bool,
    ) -> io::Result<usize> {
        let mut state = self.lost_mail.lock().unwrap_or_else(|e| e.into_inner());
        let Some(path) = state.path.clone() else {
            return Err(io::Error::other("no list"));
        };
        let mut by_recipient: std::collections::BTreeMap<String, Vec<agora_mesh::broker::Message>> =
            std::collections::BTreeMap::new();
        for m in unread {
            by_recipient.entry(m.to.clone()).or_default().push(m);
        }
        let planned: Vec<crate::lost_mail::Lost> = {
            let m = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
            by_recipient
                .iter()
                .flat_map(|(recipient, items)| {
                    let (kind, project) = ledger
                        .get(recipient)
                        .map(|e| (e.kind, e.project_id))
                        .unwrap_or_default();
                    m.senders_of_lost(&AgentId::new(recipient.clone()), items)
                        .into_iter()
                        .map(move |o| crate::lost_mail::Lost {
                            unread: still_kept,
                            ..crate::lost_mail::Lost::of(&o, node_id, &kind, &project, now_ms)
                        })
                        .collect::<Vec<_>>()
                })
                .collect()
        };
        let planned_count = planned.len();
        let mut list = crate::lost_mail::load(&path);
        list.extend(planned);
        let list = crate::lost_mail::bounded(list, now_ms);
        crate::lost_mail::save(&path, &list)?;
        state.writes += 1;
        state.list = list;
        Ok(planned_count)
    }

    /// t-13886: tells the senders on [`Self::plan_lost_mail`]'s list, `notice=gone count=<n> route=none reason=deleted_at_restart`: one
    /// of this node in its inbox at once while it runs (one whose run ended reads no ring and is not told), one on another machine
    /// through its machine while the hub link carries notices. Each leaves the list once filed, or once the hub took it or refused it
    /// for good; one the hub could not take now is handed again [`super::UNTOLD_GONE_AGAIN_MS`] later. A local sender's notice is in its
    /// ring when it leaves the list, which its inbox writer saves within 50 ms: a crash inside that window loses it, as any mail (the
    /// mesh's at-most-once). Run after the start's sweep and at each round of the resume for mail; with nothing on the list it touches no
    /// file, and it writes the file only when the list changed. Returns how many were filed or handed on.
    pub(crate) fn tell_lost(&self, now_ms: u64) -> usize {
        let mut state = self.lost_mail.lock().unwrap_or_else(|e| e.into_inner());
        if state.list.is_empty() {
            return 0;
        }
        let link = self.notice_remote();
        let before = state.list.len();
        let list = crate::lost_mail::bounded(std::mem::take(&mut state.list), now_ms);
        let mut changed = list.len() != before;
        let (mut keep, mut post, mut filed) = (Vec::new(), Vec::new(), 0);
        {
            let mut m = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
            for l in list {
                let Some(notice) = l.notice() else {
                    changed = true;
                    continue;
                };
                if l.local {
                    let sender = AgentId::new(l.sender.clone());
                    if m.agent_info(&sender).is_some() {
                        let about = agora_mesh::broker::Provenance {
                            from: AgentId::new(l.recipient.clone()),
                            kind: l.recipient_kind.clone(),
                            node: l.recipient_node.clone(),
                            project: l.project.clone(),
                            name: String::new(),
                        };
                        m.delivery_waiting(
                            &sender,
                            about,
                            &notice,
                            Some(l.newest_id.clone()),
                            now_ms,
                        );
                        filed += 1;
                    }
                    changed = true;
                    continue;
                }
                let key = l.key();
                let due = state.next_try.get(&key).is_none_or(|at| *at <= now_ms);
                if link.is_some() && due && !state.in_flight.contains(&key) {
                    state.in_flight.insert(key);
                    post.push((l.clone(), notice));
                }
                keep.push(l);
            }
        }
        state.list = keep;
        if changed {
            state.save();
        }
        drop(state);
        let posted = post.len();
        if let Some(link) = &link {
            for (l, notice) in post {
                self.post_lost(link, l, notice);
            }
        }
        filed + posted
    }

    /// t-13886: hands the hub one notice of [`Self::tell_lost`] for a sender on another machine. Taken or refused for good, it leaves
    /// the list; one the hub could not take now (`node.offline`, `node.timeout`, `node.resource_limit`) is handed again later.
    fn post_lost(
        &self,
        link: &Arc<dyn RemoteLink>,
        l: crate::lost_mail::Lost,
        notice: agora_mesh::broker::WaitNotice,
    ) {
        let o = l.overdue();
        let key = l.key();
        let state = Arc::clone(&self.lost_mail);
        let answered = move |state: &Mutex<LostMail>, again: bool| {
            let mut st = state.lock().unwrap_or_else(|e| e.into_inner());
            st.in_flight.remove(&key);
            if again {
                st.next_try
                    .insert(key, now_ms() + super::UNTOLD_GONE_AGAIN_MS);
                return;
            }
            st.next_try.remove(&key);
            let before = st.list.len();
            st.list.retain(|x| x.key() != key);
            if st.list.len() != before {
                st.save();
            }
        };
        let Some((_, agent)) = o.sender.as_str().split_once('/') else {
            answered(&state, false);
            return;
        };
        let (reply_to, reply_to_node) = o
            .newest_remote
            .as_ref()
            .map_or(("", ""), |named| (named.id.as_str(), named.node.as_str()));
        let to = format!("{}/{agent}", o.sender_node);
        link.post_notice(
            o.recipient.as_str(),
            &to,
            notice.word().post_word(),
            &notice.post_body(),
            &agora_mesh::broker::PostLink {
                message_id: "",
                reply_to,
                reply_to_node,
                post_id: "",
            },
            Box::new(move |r| {
                let again = matches!(&r, Err(code) if matches!(code.as_str(), "node.offline" | "node.timeout" | "node.resource_limit"));
                answered(&state, again);
            }),
        );
    }

    /// Writes what entered the runs' inboxes since the last pass (the node stops: nothing waits for the writer's next pass).
    pub(crate) fn flush_inboxes(&self) {
        let _ = flush_inboxes(&self.mesh, &self.inbox_store, &self.kept_mail);
    }

    /// t-17166: [`Self::flush_inboxes`], returning `true` when anything could not be written and should be retried.
    pub(crate) fn flush_inboxes_checked(&self) -> bool {
        flush_inboxes(&self.mesh, &self.inbox_store, &self.kept_mail)
    }

    pub(crate) fn wake_inboxes(&self) {
        *self.inbox_wake.0.lock().unwrap_or_else(|e| e.into_inner()) = true;
        self.inbox_wake.1.notify_one();
    }

    #[cfg(test)]
    pub(crate) fn inbox_flush_passes(&self) -> u64 {
        self.inbox_flush_passes.load(Ordering::Relaxed)
    }

    /// Writes the one-machine board as it is now (`kept-tasks.json`), when a store is open and something changed. For the stops that end
    /// the process with its agents running: nothing drops the mesh there, so the write in its `Drop` does not come.
    pub(crate) fn flush_kept_tasks(&self) {
        // The writer's order: kept_tasks -> broker.
        if let Some(store) = self
            .kept_tasks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_mut()
        {
            store.flush(&self.mesh, &self.shares, true);
        }
    }

    /// The last write of the one-machine board before the process ends: from here on a call that would change it is refused, so no
    /// change is answered as made and then missing from the file. One that runs now ends first and is written.
    pub(crate) fn close_board(&self) {
        self.board_gate.close();
        self.flush_kept_tasks();
    }

    /// The check that says an OS shutdown is announced and not called off: the one-machine board takes no change while it is true.
    pub(crate) fn board_closed_while(&self, coming: fn() -> bool) {
        self.board_gate.closed_while(coming);
    }

    pub(crate) fn has_handoffs(&self) -> bool {
        self.handoffs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
    }

    pub(crate) fn open_acceptance_notices(&self, data_dir: &Path) -> io::Result<()> {
        let mut store = crate::handoff_store::Store::<AcceptanceNotice>::open(
            &data_dir.join("task-acceptance-notices"),
        )?;
        store.prune(now_ms(), |_| false);
        if let Some(last) = store.records().map(|record| record.number).max() {
            let next = last + 1;
            self.mesh
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .reserve_ids(next, next);
        }
        *self
            .acceptance_notices
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(Handoffs {
            store,
            runs: HashMap::new(),
        });
        Ok(())
    }

    pub(crate) fn has_acceptance_notices(&self) -> bool {
        self.remote_allowed()
            && self
                .acceptance_notices
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_some()
    }

    pub(crate) fn bind_handoff_run(
        &self,
        agent: &AgentId,
        project: &str,
        run: Option<crate::handoff_store::Id>,
    ) {
        self.take_next.starting_run(agent, run);
        // ADR-0079: the run's durable inbox, read (or removed when the run ended) before the broker's lock is taken.
        let restored = {
            let mut store = self.inbox_store.lock().unwrap_or_else(|e| e.into_inner());
            match (store.as_mut(), run) {
                (Some(s), Some(run)) => s.bind(agent, run),
                (Some(s), None) => {
                    s.unbind(agent);
                    None
                }
                (None, _) => None,
            }
        };
        let mut mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
        let restored_any = restored.is_some();
        if let Some(restored) = restored {
            // ADR-0147: the read mark kept with the run comes back with its inbox. An inbox kept by a node from before read marks has
            // none: what it holds is taken as read (as a fresh start begins at its inbox's newest), so no notice is about old items.
            let newest = newest_of(&restored.messages);
            let mark = restored.mark.or(newest);
            mesh.restore_inbox(agent, restored.messages);
            if restored.known {
                mesh.run_taken_up(agent);
            }
            if let Some(n) = mark {
                mesh.restore_read_mark(agent, n);
                restore_above(&mut mesh, agent, restored.above.as_ref(), newest);
            }
        }
        let mut handoffs = self.handoffs.lock().unwrap_or_else(|e| e.into_inner());
        let mut notices = self
            .acceptance_notices
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut carried = self.carried.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(run) = run {
            // t-6322 (step 2b-2b): a run resumed for mail carries the run that ended, and with it its records.
            carried.resumed(agent, run);
            let same = |previous: Option<&(String, [u8; 16])>| {
                previous.is_some_and(|(p, r)| p == project && *r == run)
            };
            if handoffs
                .as_ref()
                .is_none_or(|inbox| same(inbox.runs.get(agent)))
                && notices
                    .as_ref()
                    .is_none_or(|inbox| same(inbox.runs.get(agent)))
            {
                drop((carried, notices, handoffs, mesh));
                self.wake_inboxes();
                return;
            }
            let mut messages = Vec::new();
            let matches = |id: &str, incoming_project: &str, incoming_run: &[u8]| {
                id == agent.as_str()
                    && agora_core::same_project(incoming_project, project)
                    && (incoming_run == run || carried.holds(agent, incoming_run))
            };
            if let Some(inbox) = handoffs.as_mut() {
                inbox.runs.insert(agent.clone(), (project.into(), run));
                messages.extend(
                    inbox
                        .store
                        .records()
                        .filter(|r| {
                            let d = &r.delivery;
                            matches(&d.agent_id, &d.project_id, &d.receiver_run_id)
                        })
                        .map(|r| (r.number, handoff_message(r))),
                );
            }
            if let Some(inbox) = notices.as_mut() {
                inbox.runs.insert(agent.clone(), (project.into(), run));
                messages.extend(
                    inbox
                        .store
                        .records()
                        .filter(|r| {
                            let d = &r.delivery;
                            matches(&d.agent_id, &d.project_id, &d.receiver_run_id)
                        })
                        .map(|r| (r.number, acceptance_message(r))),
                );
            }
            mesh.restore_handoff_inbox(agent, messages.into_iter());
        } else {
            if let Some(inbox) = handoffs.as_mut() {
                inbox.runs.remove(agent);
            }
            if let Some(inbox) = notices.as_mut() {
                inbox.runs.remove(agent);
            }
            mesh.restore_handoff_inbox(agent, std::iter::empty());
        }
        drop((carried, notices, handoffs, mesh));
        if restored_any || run.is_some() {
            self.wake_inboxes();
        }
    }

    pub(crate) fn stored_acceptance_notice(
        &self,
        delivery: &AcceptanceNotice,
    ) -> Result<Option<AcceptanceReceipt>, agora_protocol::Error> {
        use agora_protocol::{Error, ErrorCode};
        let Ok(id) = <crate::handoff_store::Id>::try_from(delivery.delivery_id.as_slice()) else {
            return Ok(None);
        };
        let guard = self
            .acceptance_notices
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let Some(inbox) = guard.as_ref() else {
            return Ok(None);
        };
        if let Some(record) = inbox.store.get(&id) {
            return Ok((record.delivery == *delivery).then(|| AcceptanceReceipt {
                delivery_id: delivery.delivery_id.clone(),
                receiver_run_id: delivery.receiver_run_id.clone(),
            }));
        }
        inbox
            .store
            .present(&id)
            .map_err(|_| Error::new(ErrorCode::MeshUnavailable))?;
        Ok(None)
    }

    pub(crate) fn deliver_acceptance_notice(
        &self,
        delivery: AcceptanceNotice,
        now: u64,
    ) -> Result<AcceptanceReceipt, agora_protocol::Error> {
        // t-10672: as [`Self::deliver_handoff`], a retry of a notice being written waits for that write.
        let deadline = Instant::now() + DURABLE_RETRY_WAIT;
        loop {
            let seen = self.durable_writes.seen();
            let mut written_now = false;
            let answer =
                self.deliver_acceptance_notice_once(delivery.clone(), now, &mut written_now);
            if !written_now || !self.durable_writes.wait_past(seen, deadline) {
                return answer;
            }
        }
    }

    fn deliver_acceptance_notice_once(
        &self,
        delivery: AcceptanceNotice,
        now: u64,
        written_now: &mut bool,
    ) -> Result<AcceptanceReceipt, agora_protocol::Error> {
        use crate::handoff_store::{Id, InsertError, Record};
        use agora_protocol::{Error, ErrorCode};
        let invalid =
            |field: &str| Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field);
        let unavailable = || Error::new(ErrorCode::MeshUnavailable);
        let id =
            Id::try_from(delivery.delivery_id.as_slice()).map_err(|_| invalid("delivery_id"))?;
        let run = Id::try_from(delivery.receiver_run_id.as_slice())
            .map_err(|_| invalid("receiver_run_id"))?;
        let receipt = AcceptanceReceipt {
            delivery_id: id.to_vec(),
            receiver_run_id: run.to_vec(),
        };
        let agent = AgentId::new(&delivery.agent_id);
        // Before the locks: dropped after them, it removes what the prune below takes out on every way out (t-10672).
        let mut pruned = Pruned::new(&self.acceptance_notices);
        let mut mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
        let mut notices = self
            .acceptance_notices
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let inbox = notices.as_mut().ok_or_else(unavailable)?;
        if let Some(stored) = inbox.store.get(&id) {
            return if stored.delivery == delivery {
                Ok(receipt)
            } else {
                Err(invalid("delivery_id"))
            };
        }
        if !self.remote_allowed() {
            return Err(Error::new(ErrorCode::NodePolicyDenied)
                .with("node_id", "")
                .with("rule", "mesh.remote"));
        }
        if delivery.valid_until_ms <= now {
            return Err(unavailable());
        }
        if delivery.valid_until_ms - now > crate::handoff_store::MAX_VALIDITY_MS
            || delivery.accepted_at_ms == 0
            || delivery
                .valid_until_ms
                .saturating_sub(delivery.accepted_at_ms)
                != 24 * 60 * 60 * 1000
        {
            return Err(invalid("valid_until_ms"));
        }
        if delivery.report_revision == 0 {
            return Err(invalid("report_revision"));
        }
        if !delivery
            .task_id
            .strip_prefix("t-")
            .and_then(|id| id.parse::<u64>().ok())
            .is_some_and(|id| id > 0)
            || delivery.task_id.len() > 22
        {
            return Err(invalid("task_id"));
        }
        let same_run = |d: &AcceptanceNotice| {
            inbox
                .runs
                .get(&AgentId::new(&d.agent_id))
                .is_some_and(|(project, run)| {
                    agora_core::same_project(project, &d.project_id)
                        && d.receiver_run_id.as_slice() == *run
                })
        };
        // t-6322 (step 2b-2b): a dormant agent of this node takes it for the run that ended (its `runs` entry while dormant).
        let dormant = mesh.dormant_info(&agent, now);
        if !same_run(&delivery)
            || !mesh
                .agent_info(&agent)
                .or(dormant.as_ref())
                .is_some_and(|info| agora_core::same_project(&info.project, &delivery.project_id))
        {
            return Err(Error::new(ErrorCode::MeshRecipientUnknown).with("to", agent.as_str()));
        }
        // t-10672: the files of what this takes out are removed after the locks are let go, whatever the answer (`pruned`), or at once
        // when the store has no room without them.
        let doomed = inbox.store.take_expired(now, |_| false);
        pruned.take(inbox.store.root(), doomed);
        mesh.retain_task_acceptances(&inbox.store.records().map(|record| record.number).collect());
        let refused = |error| match error {
            InsertError::Full { resource, limit } => Error::new(ErrorCode::NodeResourceLimit)
                .with("resource", resource)
                .with("limit", limit as i64),
            InsertError::Storage(error) => {
                crate::log_line!(
                    "mesh: durable task acceptance notice could not be written: {error}"
                );
                unavailable()
            }
        };
        // t-10672: the same delivery being written now: the caller waits for it.
        if inbox.store.is_pending(&id) {
            *written_now = true;
            return Err(unavailable());
        }
        inbox.store.present(&id).map_err(refused)?;
        inbox
            .store
            .room_for_pruned(&delivery, &mut pruned.ids)
            .map_err(refused)?;
        let number = mesh
            .next_handoff_number(&AgentId::new("hub/board"), now)
            .map_err(|error| error.to_error(&mesh.limits()))?;
        let project = delivery.project_id.clone();
        let record = Record {
            number,
            accepted_at_ms: now,
            delivery,
        };
        mesh.hold_durable(&agent, number, now);
        let reservation = match inbox.store.reserve(record) {
            Ok(reservation) => reservation,
            Err(e) => {
                mesh.release_durable(&agent, number);
                return Err(refused(e));
            }
        };
        drop(notices);
        drop(mesh);
        let stored = self.write_durable(
            &self.acceptance_notices,
            &agent,
            (&project, run),
            reservation,
            |mesh, record| {
                mesh.publish_task_acceptance(&agent, record.number, acceptance_message(record))
            },
            "task acceptance notice",
        );
        self.durable_writes.done();
        if stored {
            Ok(receipt)
        } else {
            Err(unavailable())
        }
    }

    /// ADR-0109 decisions 3 and 4: the receipt of a delivery this node already stored, for an identical retry (the same delivery id
    /// and the same content, as [`Self::deliver_handoff`] compares them). Read only: it stores, prunes and publishes nothing and takes
    /// only the store's lock, so it is answered before the grant check without letting a hub that has no grant do more than learn
    /// that its own earlier delivery was accepted.
    pub(crate) fn stored_handoff_receipt(
        &self,
        delivery: &agora_protocol::v1::DeliverTaskHandoff,
    ) -> Result<Option<agora_protocol::v1::TaskHandoffReceipt>, agora_protocol::Error> {
        let Ok(id) = <crate::handoff_store::Id>::try_from(delivery.delivery_id.as_slice()) else {
            return Ok(None);
        };
        let handoffs = self.handoffs.lock().unwrap_or_else(|e| e.into_inner());
        let Some(handoffs) = handoffs.as_ref() else {
            return Ok(None);
        };
        if let Some(stored) = handoffs.store.get(&id) {
            return Ok((stored.delivery == *delivery).then(|| {
                agora_protocol::v1::TaskHandoffReceipt {
                    delivery_id: delivery.delivery_id.clone(),
                    receiver_run_id: delivery.receiver_run_id.clone(),
                }
            }));
        }
        // An existing file that could not be loaded may represent an accepted delivery.
        // Keep its outcome pending even if the grant used on the first attempt has ended.
        handoffs
            .store
            .present(&id)
            .map_err(|_| agora_protocol::Error::new(agora_protocol::ErrorCode::MeshUnavailable))?;
        Ok(None)
    }

    /// Answers only after the addressed run owns the entry on disk and in its inbox.
    pub(crate) fn deliver_handoff(
        &self,
        delivery: agora_protocol::v1::DeliverTaskHandoff,
        now: u64,
    ) -> Result<agora_protocol::v1::TaskHandoffReceipt, agora_protocol::Error> {
        // t-10672: the same delivery being written by another call (the hub's retry) waits for that write and is then answered as
        // the stored one is.
        let deadline = Instant::now() + DURABLE_RETRY_WAIT;
        loop {
            let seen = self.durable_writes.seen();
            let mut written_now = false;
            let answer = self.deliver_handoff_once(delivery.clone(), now, &mut written_now);
            if !written_now || !self.durable_writes.wait_past(seen, deadline) {
                return answer;
            }
        }
    }

    fn deliver_handoff_once(
        &self,
        delivery: agora_protocol::v1::DeliverTaskHandoff,
        now: u64,
        written_now: &mut bool,
    ) -> Result<agora_protocol::v1::TaskHandoffReceipt, agora_protocol::Error> {
        use crate::handoff_store::{Id, Record};
        use agora_protocol::{v1::TaskHandoffReceipt, Error, ErrorCode};

        let invalid =
            |field: &str| Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field);
        let unavailable = || Error::new(ErrorCode::MeshUnavailable);
        let id: Id = delivery
            .delivery_id
            .as_slice()
            .try_into()
            .map_err(|_| invalid("delivery_id"))?;
        let run: Id = delivery
            .receiver_run_id
            .as_slice()
            .try_into()
            .map_err(|_| invalid("receiver_run_id"))?;
        let receipt = TaskHandoffReceipt {
            delivery_id: id.to_vec(),
            receiver_run_id: run.to_vec(),
        };
        let agent = AgentId::new(&delivery.agent_id);
        // Before the locks: dropped after them, it removes what the prune below takes out on every way out (t-10672).
        let mut pruned = Pruned::new(&self.handoffs);
        let mut mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
        let mut held = self.handoffs.lock().unwrap_or_else(|e| e.into_inner());
        let handoffs = held.as_mut().ok_or_else(unavailable)?;
        if let Some(stored) = handoffs.store.get(&id) {
            return if stored.delivery == delivery {
                Ok(receipt)
            } else {
                Err(invalid("delivery_id"))
            };
        }
        if !self.remote_allowed.load(Ordering::Acquire) {
            return Err(Error::new(ErrorCode::NodePolicyDenied)
                .with("node_id", "")
                .with("rule", "mesh.remote"));
        }
        // Past its deadline the hub no longer retries it, and its outcome stays unresolved.
        if delivery.valid_until_ms <= now {
            return Err(unavailable());
        }
        if delivery.valid_until_ms - now > crate::handoff_store::MAX_VALIDITY_MS {
            return Err(invalid("valid_until_ms"));
        }
        let id_ok = |s: &str| !s.is_empty() && s.len() <= MAX_HANDOFF_ID_BYTES;
        if !id_ok(&delivery.sender_node) || delivery.sender_node.contains('/') {
            return Err(invalid("sender_node"));
        }
        if !id_ok(&delivery.sender_agent_id) || delivery.sender_agent_id.contains('/') {
            return Err(invalid("sender_agent_id"));
        }
        if !id_ok(&delivery.task_id) {
            return Err(invalid("task_id"));
        }
        let limits = mesh.limits();
        limits
            .check_content(&delivery.summary, &delivery.refs)
            .map_err(|e| e.to_error(&limits))?;
        let recipient_unknown =
            || Error::new(ErrorCode::MeshRecipientUnknown).with("to", agent.as_str());
        // t-6322 (step 2b-2b): a dormant agent of this node takes it for the run that ended (its `runs` entry while dormant).
        let dormant = mesh.dormant_info(&agent, now);
        if !handoffs
            .runs
            .get(&agent)
            .is_some_and(|(p, r)| agora_core::same_project(p, &delivery.project_id) && *r == run)
            || !mesh
                .agent_info(&agent)
                .or(dormant.as_ref())
                .is_some_and(|info| agora_core::same_project(&info.project, &delivery.project_id))
        {
            return Err(recipient_unknown());
        }
        let runs = &handoffs.runs;
        let carried = self.carried.lock().unwrap_or_else(|e| e.into_inner());
        // t-10672: the files of what this takes out are removed after the locks are let go, whatever the answer (`pruned`), or at once
        // when the store has no room without them.
        let doomed = handoffs.store.take_expired(now, |record| {
            let d = &record.delivery;
            let agent = AgentId::new(&d.agent_id);
            // A run's records stay while it is the agent's (its current run, or the run that ended while it is dormant: at most the
            // dormancy). A carried run's (step 2b-2b) stay no longer than their acceptance and `MAX_VALIDITY_MS`, whatever their
            // deadline says: never longer than any unanswered record may live.
            runs.get(&agent).is_some_and(|(p, r)| {
                agora_core::same_project(p, &d.project_id) && d.receiver_run_id.as_slice() == *r
            }) || (carried.holds(&agent, &d.receiver_run_id)
                && now
                    < record
                        .accepted_at_ms
                        .saturating_add(crate::handoff_store::MAX_VALIDITY_MS))
        });
        pruned.take(handoffs.store.root(), doomed);
        drop(carried);
        let refused = |e| match e {
            crate::handoff_store::InsertError::Full { resource, limit } => {
                Error::new(ErrorCode::NodeResourceLimit)
                    .with("resource", resource)
                    .with("limit", limit as i64)
            }
            crate::handoff_store::InsertError::Storage(error) => {
                crate::log_line!("mesh: durable handoff could not be written: {error}");
                unavailable()
            }
        };
        // t-10672: the same delivery being written now: the caller waits for it.
        if handoffs.store.is_pending(&id) {
            *written_now = true;
            return Err(unavailable());
        }
        // A full store, or a record of this delivery on disk that was not loaded, refuses before a number or a rate slot is used up.
        handoffs.store.present(&id).map_err(refused)?;
        handoffs
            .store
            .room_for_pruned(&delivery, &mut pruned.ids)
            .map_err(refused)?;
        let sender = AgentId::new(format!(
            "{}/{}",
            delivery.sender_node, delivery.sender_agent_id
        ));
        let number = mesh
            .next_handoff_number(&sender, now)
            .map_err(|e| e.to_error(&limits))?;
        let project = delivery.project_id.clone();
        let record = Record {
            number,
            accepted_at_ms: now,
            delivery,
        };
        mesh.hold_durable(&agent, number, now);
        let reservation = match handoffs.store.reserve(record) {
            Ok(reservation) => reservation,
            Err(e) => {
                mesh.release_durable(&agent, number);
                return Err(refused(e));
            }
        };
        drop(held);
        drop(mesh);
        let stored = self.write_durable(
            &self.handoffs,
            &agent,
            (&project, run),
            reservation,
            |mesh, record| mesh.publish_handoff(&agent, record.number, handoff_message(record)),
            "handoff",
        );
        self.durable_writes.done();
        if stored {
            Ok(receipt)
        } else {
            Err(unavailable())
        }
    }

    /// t-10672 (ADR-0109's durable records): the second half of a delivery, with no lock held while the record's file is written and
    /// synced; then, under the broker's lock and the store's (in that order, then the carried runs'), the record is committed, or
    /// abandoned when the write failed or the store was closed meanwhile. It is shown to `agent` when its run (or a run it carries) is
    /// still the one the record names. When the run changed during the write it is stored but not shown, and no dormant arrival is
    /// noted: as for a delivery just before the run changed, whose record the new run does not take up either. The broker's hold on
    /// its number ([`agora_mesh::broker::Mesh::hold_durable`]) ends in every case, also when this panics (the guard). Whether it was
    /// stored.
    #[allow(clippy::too_many_arguments)]
    fn write_durable<D: crate::handoff_store::Delivery>(
        &self,
        slot: &Mutex<Option<Handoffs<D>>>,
        agent: &AgentId,
        (project, run): (&str, crate::handoff_store::Id),
        reservation: crate::handoff_store::Reservation<D>,
        publish: impl FnOnce(&mut agora_mesh::broker::Mesh, &crate::handoff_store::Record<D>),
        what: &str,
    ) -> bool {
        let number = reservation.record().number;
        let mut guard = DurableWrite {
            server: self,
            slot,
            agent,
            number,
            id: reservation.id(),
            armed: true,
        };
        let written = reservation.write();
        let mut mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
        let mut held = slot.lock().unwrap_or_else(|e| e.into_inner());
        let carried = self.carried.lock().unwrap_or_else(|e| e.into_inner());
        guard.armed = false;
        let Some(store) = held.as_mut() else {
            mesh.release_durable(agent, number);
            return false;
        };
        if let Err(error) = written {
            crate::log_line!("mesh: durable {what} could not be written: {error}");
            store.store.abandon(&reservation.id());
            mesh.release_durable(agent, number);
            return false;
        }
        let shown = store.runs.get(agent).is_some_and(|(p, r)| {
            agora_core::same_project(p, project) && (*r == run || carried.holds(agent, &run))
        });
        if shown {
            publish(&mut mesh, reservation.record());
        } else {
            mesh.release_durable(agent, number);
        }
        store.store.commit(reservation);
        true
    }

    /// A message from an agent on another node, as the hub vouched for it (ADR-0031), saying nothing about itself (an older node).
    pub fn deliver_remote(
        &self,
        origin: &str,
        from_agent: &str,
        to: &AgentId,
        body: &str,
        refs: &[String],
    ) -> Result<(), agora_protocol::Error> {
        self.deliver_remote_linked(origin, from_agent, to, body, refs, &Default::default(), "")
    }

    /// [`Self::deliver_remote`] with what the post says about itself and the message it answers (ADR-0074; `here` is this node's id).
    #[allow(clippy::too_many_arguments)]
    pub fn deliver_remote_linked(
        &self,
        origin: &str,
        from_agent: &str,
        to: &AgentId,
        body: &str,
        refs: &[String],
        link: &agora_mesh::broker::PostLink<'_>,
        here: &str,
    ) -> Result<(), agora_protocol::Error> {
        let delivered = if self.remote_allowed.load(Ordering::Acquire) {
            let mut m = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
            let limits = m.limits();
            m.deliver_remote_linked(origin, from_agent, to, body, refs, link, here, now_ms())
                .map(|_| ())
                .map_err(|e| e.to_error(&limits))
        } else {
            Err(
                agora_protocol::Error::new(agora_protocol::ErrorCode::NodePolicyDenied)
                    .with("node_id", "")
                    .with("rule", "mesh.remote"),
            )
        };
        // ADR-0156 slice 3 (t-3205 S8b step 2c-2): the hub's shared board handed a task on from this agent and said so with its fixed
        // notice (over the hub link only the hub names `hub` as origin). Its prompts for that task that have not reached it are
        // dropped, outside the broker's lock, whether or not the notice could be filed (`mesh.remote` off, a full inbox, a rate
        // limit): it only ever drops a prompt (agora-ac F1). Only the exact notice does it, so no other post can.
        if let Some(task) = hub_task_moved(origin, from_agent, body, refs) {
            let prompts = self
                .task_prompts
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            if let Some(prompts) = prompts {
                prompts.moved(to, task);
            }
        }
        delivered
    }

    /// t-17708: the hub's shared board said with one of its two fixed notices, on the link only the hub names itself on, that an agent of
    /// this node has a card no longer: the person took it back, or it was handed on. This node's records of that card for that agent go
    /// ([`super::hub_team::HubTeams::forget_let_go`]); `seen` was read as the notice came in. Any other post changes nothing.
    pub(crate) fn card_let_go(
        &self,
        post: &agora_protocol::v1::MeshPost,
        seen: &super::hub_team::GivesSeen,
    ) {
        use agora_mesh::broker::{task_moved_body, task_taken_back_body};
        let says = |words| {
            hub_says(
                &post.origin,
                &post.from_agent,
                &post.body,
                &post.refs,
                words,
            )
        };
        let moved = says(task_moved_body);
        let Some(task) = moved.or_else(|| says(task_taken_back_body)) else {
            return;
        };
        if let Some(teams) = self.hub_statements() {
            teams.forget_let_go(None, task, &post.to, moved.is_some(), seen);
        }
    }

    /// ADR-0175 decision 6 (t-6332 B3): another machine's notice about its agent (`MeshPost.node_notice`), handed on by the hub with the
    /// `origin` it wrote. Taken only on a link whose hub agreed `mesh.notice.v1` while messages may cross nodes, never from the hub
    /// itself, with no refs, post id or person, and only in the exact words of a notice ([`agora_mesh::broker::WaitNotice::parse`]);
    /// it is filed as a `delivery_waiting` or `delivery_outcome` notice, never as a message.
    pub fn deliver_remote_notice(
        &self,
        post: &agora_protocol::v1::MeshPost,
        here: &str,
    ) -> Result<(), agora_protocol::Error> {
        use agora_protocol::{Error, ErrorCode};
        let invalid =
            |field: &str| Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field);
        if !self.remote_allowed.load(Ordering::Acquire) {
            return Err(Error::new(ErrorCode::NodePolicyDenied)
                .with("node_id", "")
                .with("rule", "mesh.remote"));
        }
        let (link, capability) = if post.node_notice == "outcome" {
            (
                &self.wake_notice_link,
                agora_protocol::handshake::MESH_WAKE_NOTICE_V1,
            )
        } else {
            (&self.notice_link, agora_protocol::handshake::MESH_NOTICE_V1)
        };
        if !link.load(Ordering::Acquire) {
            return Err(
                Error::new(ErrorCode::ProtocolCapabilityMissing).with("capability", capability)
            );
        }
        if post.origin == "hub" {
            return Err(invalid("origin"));
        }
        if !post.refs.is_empty() {
            return Err(invalid("refs"));
        }
        if !post.post_id.is_empty() {
            return Err(invalid("post_id"));
        }
        let Some(notice) = agora_mesh::broker::WaitNotice::parse(&post.node_notice, &post.body)
        else {
            return Err(invalid("node_notice"));
        };
        let turn = agora_protocol::handshake::MESH_WAKE_TURN_V1;
        if notice.of_the_runs_own_word() && !self.wake_turn_link.load(Ordering::Acquire) {
            return Err(Error::new(ErrorCode::ProtocolCapabilityMissing).with("capability", turn));
        }
        let mut m = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
        let limits = m.limits();
        m.deliver_remote_notice(
            &post.origin,
            &post.from_agent,
            &AgentId::new(&post.to),
            &notice,
            &agora_mesh::broker::PostLink {
                message_id: &post.message_id,
                reply_to: &post.reply_to,
                reply_to_node: &post.reply_to_node,
                post_id: "",
            },
            here,
            now_ms(),
        )
        .map_err(|e| e.to_error(&limits))
    }

    /// t-3741: a person's Team chat message the hub handed on, checked by the caller (`uplink_client::mesh_post_answer`): only on a
    /// hub link that agreed `team_chat.post.v1`. Under `mesh.remote = false` it is refused as a post from another node is. The hub's
    /// `post_id` of a post to everyone is kept with the inbox item (ADR-0147 Amendment B).
    pub fn deliver_person(
        &self,
        person: &str,
        name: &str,
        to: &AgentId,
        body: &str,
        post_id: &str,
    ) -> Result<(), agora_protocol::Error> {
        if !self.remote_allowed.load(Ordering::Acquire) {
            return Err(
                agora_protocol::Error::new(agora_protocol::ErrorCode::NodePolicyDenied)
                    .with("node_id", "")
                    .with("rule", "mesh.remote"),
            );
        }
        let mut m = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
        let limits = m.limits();
        m.deliver_person_post(person, name, to, body, post_id, now_ms())
            .map(|_| ())
            .map_err(|e| e.to_error(&limits))
    }

    /// ADR-0192: a copy of the owner's message to every agent the hub handed on with its mark, checked by the caller
    /// (`uplink_client::mesh_post_answer`): only on a hub link that agreed `mesh.broadcast.v1`, and as a person's post. Refused under
    /// `mesh.remote = false` as a person's post is. A copy this agent was given already (within a day) is taken and not filed again.
    pub fn deliver_broadcast(
        &self,
        person: &str,
        name: &str,
        to: &AgentId,
        body: &str,
        post_id: &str,
        mark: agora_mesh::broker::BroadcastMark,
    ) -> Result<(), agora_protocol::Error> {
        if !self.remote_allowed.load(Ordering::Acquire) {
            return Err(
                agora_protocol::Error::new(agora_protocol::ErrorCode::NodePolicyDenied)
                    .with("node_id", "")
                    .with("rule", "mesh.remote"),
            );
        }
        let mut m = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
        let limits = m.limits();
        m.deliver_broadcast(person, name, to, body, post_id, mark, now_ms())
            .map(|_| ())
            .map_err(|e| e.to_error(&limits))
    }

    /// ADR-0039 amendment B: the hub says `project` became shared. Hands over this node's unfinished work for it (it is no longer
    /// kept here) and from now on asks the hub for the project's board calls instead of trusting an older "not shared".
    /// A local Review board requires a durable transfer and refuses this legacy call.
    pub fn board_join(
        &self,
        project: &str,
        repeat: bool,
    ) -> Result<agora_protocol::v1::BoardJoinResult, agora_protocol::Error> {
        use agora_protocol::v1::{BoardJoinLease, BoardJoinResult, BoardJoinTask};
        // `mesh.remote = false`: this node's mesh does not reach other nodes, so its work does not go to a shared board either.
        if !self.remote_allowed.load(Ordering::Acquire) {
            return Err(
                agora_protocol::Error::new(agora_protocol::ErrorCode::NodePolicyDenied)
                    .with("node_id", "")
                    .with("rule", "mesh.remote"),
            );
        }
        let now = now_ms();
        let mut kept = self.kept_tasks.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(store) = kept.as_mut() {
            // The kept writer takes its lock before the broker lock. A join follows the
            // same order so it cannot race a background file replacement.
            let mut mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
            if mesh.durable_board(project) || self.shares.is_promoted(project) {
                return Err(board_unavailable(project));
            }
            let unfinished = mesh.unfinished_task_count(project)
                + if repeat {
                    store.repeatable_count(project)
                } else {
                    0
                };
            if unfinished > agora_mesh::broker::MAX_HANDOVER_TASKS {
                drop(mesh);
                let mut last = self.join_overflow.lock().unwrap_or_else(|e| e.into_inner());
                if last.insert(project.to_owned(), unfinished) != Some(unfinished) {
                    crate::log_line!(
                        "ordinary board join for {project}: {unfinished} unfinished cards exceed the 500-card handover limit"
                    );
                }
                return Err(board_unavailable(project));
            }
            let result = store.mark_and_take(&mut mesh, &self.shares, project, repeat, now);
            let (answer, moved) = match result {
                Ok(result) => result,
                Err(_) => return Err(board_unavailable(project)),
            };
            self.join_overflow
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(project);
            self.shares.set(project, true);
            drop(mesh);
            drop(kept);
            self.renewals
                .lock()
                .moved_to_board(project, &moved, mono_ms());
            self.renewals.changed();
            return Ok(answer);
        }
        drop(kept);
        let (tasks, leases, any_agent) = {
            let mut mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
            // ADR-0125 Amendment A: a durable board (with or without Review, ADR-0155) needs a durable handover that can carry its reports and links.
            if mesh.durable_board(project) || self.shares.is_promoted(project) {
                return Err(board_unavailable(project));
            }
            let unfinished = mesh.unfinished_task_count(project);
            if unfinished > agora_mesh::broker::MAX_HANDOVER_TASKS {
                drop(mesh);
                let mut last = self.join_overflow.lock().unwrap_or_else(|e| e.into_inner());
                if last.insert(project.to_owned(), unfinished) != Some(unfinished) {
                    crate::log_line!(
                        "ordinary board join for {project}: {unfinished} unfinished cards exceed the 500-card handover limit"
                    );
                }
                return Err(board_unavailable(project));
            }
            self.join_overflow
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(project);
            // Shared first: a board call from now on goes to the hub.
            self.shares.set(project, true);
            let (tasks, leases) = mesh.take_unfinished(project, now);
            // The board records a creator for every task; the original one is not kept, so any agent of the project stands in.
            let any_agent = mesh
                .agents_list(Some(project))
                .first()
                .map(|a| a.id.as_str().to_string())
                .unwrap_or_default();
            (tasks, leases, any_agent)
        };
        // ADR-0039: the leases handed over are the board's now, for the same agents: renewed from here on (at once, to learn the
        // board's id; the agent keeps its local one).
        {
            let moved: Vec<(String, AgentId)> = leases
                .iter()
                .map(|(p, h, _)| (p.clone(), h.clone()))
                .collect();
            self.renewals
                .lock()
                .moved_to_board(project, &moved, mono_ms());
            self.renewals.changed();
        }
        Ok(BoardJoinResult {
            leases: leases
                .into_iter()
                .map(|(path, holder, expires_at_ms)| BoardJoinLease {
                    agent_id: holder.as_str().to_string(),
                    path,
                    expires_at_ms,
                })
                .collect(),
            tasks: tasks
                .into_iter()
                .map(|t| {
                    let owner = t.owner.map(|o| o.as_str().to_string()).unwrap_or_default();
                    BoardJoinTask {
                        fields: t.fields,
                        task_id: t.id.as_str().to_string(),
                        title: t.title,
                        detail: t.detail,
                        creator_agent_id: if owner.is_empty() {
                            any_agent.clone()
                        } else {
                            owner.clone()
                        },
                        owner_agent_id: owner,
                    }
                })
                .collect(),
        })
    }

    /// Reserves this node's broker ids in `<data_dir>/sessions/mesh-ids` (see [`reserve_ids`]); called before any agent joins. When
    /// that fails, agents keep running and their mesh answers, but no id is handed out (sends, tasks, leases and handoffs are
    /// refused with `mesh.unavailable`) until the ticker's next try, every half second, succeeds. Returns whether ids were reserved.
    pub fn reserve_ids(&self, data_dir: &Path) -> bool {
        let file = data_dir.join(crate::ledger::LEDGER_DIR).join(MESH_IDS_FILE);
        *self.ids_file.lock().unwrap_or_else(|e| e.into_inner()) = Some(file.clone());
        reserve_ids(&self.mesh, &file)
    }

    pub fn mesh(&self) -> Arc<Mutex<Mesh>> {
        Arc::clone(&self.mesh)
    }

    /// ADR-0095: the dispatches that have not reached their agent yet.
    pub fn dispatches(&self) -> &crate::task_dispatch::Dispatches {
        &self.dispatches
    }

    /// ADR-0190 decision 3 (slice 4): the host-mode runs' wakes waiting to be written and answered.
    pub fn host_notices(&self) -> &Arc<crate::host_notice::HostNotices> {
        &self.host_notices
    }

    /// ADR-0197 (t-11275): where the node's supervision tick writes what `machine_load` answers from.
    pub fn machine_load(&self) -> &Arc<Mutex<crate::agent_resources::LoadView>> {
        &self.machine_load
    }

    /// ADR-0147: the rule that tells an idle agent that messages wait for it (its policy, its sizes and its audit file).
    pub fn notices(&self) -> &Arc<crate::mesh_notice::Notices> {
        &self.notices
    }

    /// ADR-0147: for each of `agents`, whether it waits in an `inbox_wait` now and what of its inbox is unread (one look under the
    /// broker's lock).
    pub fn unread_of(&self, agents: &[AgentId]) -> Vec<(bool, Option<agora_mesh::broker::Unread>)> {
        let m = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
        agents
            .iter()
            .map(|a| (m.in_inbox_wait(a), m.unread(a)))
            .collect()
    }

    /// ADR-0167 Amendment A: whether any of `agents` has an unread item addressed to it (one look under the broker's lock, never the
    /// supervisor's): with none, the machine's `mesh.wake_terminal` has nothing to wake.
    /// t-6331 S4: a stand of `agent` in its `Stop` hook parked or ended ([`agora_mesh::broker::Mesh::stand_changed`]).
    pub fn stand_changed(&self, agent: &AgentId, began: bool) {
        self.mesh
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .stand_changed(agent, began);
    }

    /// ADR-0175 decision 6 (t-6332): the node's hook gave `agent`'s model the fixed mail line for its items up to `newest`
    /// ([`agora_mesh::broker::Mesh::told`]).
    pub fn told(&self, agent: &AgentId, newest: u64) {
        self.mesh
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .told(agent, newest);
    }

    /// ADR-0175 decision 6 (t-6332): tells each sender of this node whose direct items wait unread for an agent here past ten minutes,
    /// once ([`agora_mesh::broker::Mesh::overdue`]): a `delivery_waiting` notice with how many wait, the route tried and why it did
    /// not reach. `resume` / `ended` for a dormant agent (t-6459: its run ended by itself; the mail is kept for a resume); `hook` /
    /// `not_read` when the agent's hook gave it the mail line for them (delivered, not read); else the notice
    /// rule's last try of the run; else `none` and why nothing wakes it ([`agora_mesh::broker::Mesh::unwoken_reason`]; `not_tried` when
    /// that is not known). `none` / `different_leader` or `no_leader` goes before a hook's or a try's word: those spoke of the leader's items. A sender on
    /// another machine is told through its machine (B3: `MeshPost.node_notice`, only while messages may cross nodes and the hub agreed
    /// on `mesh.notice.v1`; one the hub could not take now is told again at a later look). Returns how many were told or handed on.
    pub fn tell_overdue(&self, now_ms: u64) -> usize {
        use agora_mesh::broker::{WaitNotice, WaitWord};
        let link = self.notice_remote();
        // The broker's lock is let go before the notice rule's is taken, as everywhere else.
        let found: Vec<_> = {
            let mut m = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
            let found = m.overdue(now_ms, link.is_some());
            found
                .into_iter()
                .map(|o| {
                    // t-6459 (F2682): a dormant agent's run ended; its kept mail waits for a resume.
                    let why = m.unwoken_reason(&o);
                    let how = if m.waits_in_a_pause(&o.recipient) {
                        Some(("none", agora_mesh::broker::REASON_PAUSED))
                    } else if m.is_dormant(&o.recipient, now_ms) {
                        Some(("resume", "ended"))
                    } else if let Some(w @ ("different_leader" | "no_leader")) = why {
                        Some(("none", w))
                    } else if m.told_upto(&o.recipient) >= o.newest {
                        Some(("hook", "not_read"))
                    } else if m.blank_screens().contains(&o.recipient) {
                        // t-13437: whatever the last try said, this is what keeps it from being told now.
                        Some(("typed", agora_mesh::broker::REASON_SCREEN_BLANK))
                    } else {
                        None
                    };
                    (o, how, why)
                })
                .collect()
        };
        if found.is_empty() {
            return 0;
        }
        let told: Vec<(agora_mesh::broker::Overdue, WaitNotice)> = found
            .into_iter()
            .filter_map(|(o, how, why)| {
                let (route, reason) = how.unwrap_or_else(|| {
                    self.notices
                        .tried(&o.recipient)
                        .unwrap_or(("none", why.unwrap_or("not_tried")))
                });
                let notice = WaitNotice::new(WaitWord::Unread, o.count, route, reason)?;
                Some((o, notice))
            })
            .collect();
        let (local, remote): (Vec<_>, Vec<_>) = told.into_iter().partition(|(o, _)| o.local);
        {
            let mut m = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
            for (o, notice) in &local {
                m.notice_overdue(o, notice, now_ms);
            }
        }
        if let Some(link) = &link {
            for (o, notice) in &remote {
                self.post_notice(link, o, notice, None);
            }
        }
        local.len() + remote.len()
    }

    /// t-6322 (ADR-0167 Amendment B point 6): the node did not resume dormant `agent` for what came (`reason`, the audit's word): each
    /// of those items' senders is told once, as [`Self::tell_overdue`] tells (an agent of this node in its inbox, one on another
    /// machine through its machine), with `notice=gone route=resume reason=<reason>` and the count. Returns how many were told. t-6452:
    /// one on another machine while the hub link carries no notices is kept untold, and told by [`Self::retell_gone`] once it does.
    pub fn tell_gone(&self, agent: &AgentId, reason: &str) -> usize {
        self.tell_senders(agent, agora_mesh::broker::WaitWord::Gone, "resume", reason)
    }

    /// ADR-0210: each sender of mail that waits for paused `agent` is told once, at once, that it is paused: its mail is kept.
    pub fn tell_paused(&self, agent: &AgentId) -> usize {
        use agora_mesh::broker::{WaitWord, REASON_PAUSED};
        self.tell_senders(agent, WaitWord::Unread, "none", REASON_PAUSED)
    }

    fn tell_senders(
        &self,
        agent: &AgentId,
        word: agora_mesh::broker::WaitWord,
        route: &str,
        reason: &str,
    ) -> usize {
        use agora_mesh::broker::WaitNotice;
        let link = self.notice_remote();
        let now_ms = now_ms();
        // t-6452: senders on other machines are found also while the link carries no notices: theirs are kept untold for then.
        let found = self
            .mesh
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .dormant_overdue(agent, now_ms, true);
        let told: Vec<_> = found
            .into_iter()
            .filter_map(|o| {
                let notice = WaitNotice::new(word, o.count, route, reason)?;
                Some((o, notice))
            })
            .collect();
        let (local, remote): (Vec<_>, Vec<_>) = told.into_iter().partition(|(o, _)| o.local);
        {
            let mut m = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
            for (o, notice) in &local {
                m.notice_overdue(o, notice, now_ms);
            }
        }
        match &link {
            Some(link) => {
                for (o, notice) in &remote {
                    self.post_notice(link, o, notice, Some(now_ms));
                }
            }
            None => {
                for (o, notice) in &remote {
                    let item = (o.clone(), notice.clone(), now_ms, 0);
                    super::keep_untold_gone(&self.untold_gone, item);
                }
            }
        }
        local.len() + remote.len()
    }

    /// t-6452: posts again the "gone" notices kept untold for senders on other machines ([`super::UntoldGone`]), while the hub link
    /// carries notices, each once its time to be posted again came; one kept for [`super::UNTOLD_GONE_FOR_MS`] goes untold. Run each
    /// round of the resume for mail. Returns how many were posted (one the hub cannot take is kept again).
    pub fn retell_gone(&self) -> usize {
        self.retell_gone_at(now_ms())
    }

    /// [`Self::retell_gone`] at `now_ms`.
    pub(crate) fn retell_gone_at(&self, now_ms: u64) -> usize {
        let Some(link) = self.notice_remote() else {
            return 0;
        };
        let due: super::UntoldGone = {
            let mut b = self.untold_gone.lock().unwrap_or_else(|e| e.into_inner());
            b.retain(|(_, _, at_ms, _)| now_ms.saturating_sub(*at_ms) < super::UNTOLD_GONE_FOR_MS);
            // t-6571: an agent that came back (registered again, so no longer dormant) runs and has its mail: its kept notices go
            // untold. One dropped meanwhile (neither registered nor dormant) is still told.
            {
                let m = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
                b.retain(|(o, ..)| {
                    m.agent_info(&o.recipient).is_none()
                        || m.dormant_project(&o.recipient).is_some()
                });
            }
            let (due, later): (super::UntoldGone, super::UntoldGone) = std::mem::take(&mut *b)
                .into_iter()
                .partition(|(_, _, _, again)| *again <= now_ms);
            *b = later;
            due
        };
        for (o, notice, at_ms, _) in &due {
            self.post_notice(&link, o, notice, Some(*at_ms));
        }
        due.len()
    }

    /// B3: the hub link, while it carries notices to other machines: messages may cross nodes (`mesh.remote`) and the hub agreed on
    /// `mesh.notice.v1`.
    fn notice_remote(&self) -> Option<Arc<dyn RemoteLink>> {
        self.notice_link_for(&self.notice_link)
    }

    pub(crate) fn wake_senders(
        &self,
        agent: &AgentId,
        newest: u64,
        leader: Option<&(String, String)>,
    ) -> Vec<agora_mesh::broker::Overdue> {
        let remote = self.notice_link_for(&self.wake_notice_link).is_some();
        let mut senders = self
            .mesh
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .wake_senders(agent, newest, remote);
        if let Some((node, id)) = leader {
            let full = format!("{node}/{id}");
            senders.retain(|o| {
                o.sender_node == *node && (o.sender.as_str() == id || o.sender.as_str() == full)
            });
        }
        senders
    }

    /// ADR-0190 Amendment E: the senders to tell should this notice, about to be typed or prompted, begin a turn: those of
    /// [`Self::wake_senders`], and of other machines only while the hub agreed on `mesh.wake_turn.v1`.
    pub(crate) fn turn_senders(
        &self,
        agent: &AgentId,
        newest: u64,
        leader: Option<&(String, String)>,
    ) -> Vec<agora_mesh::broker::Overdue> {
        let mut senders = self.wake_senders(agent, newest, leader);
        let remote = self.wake_turn_link.load(Ordering::Acquire);
        senders.retain(|o| o.local || remote);
        senders
    }

    pub(crate) fn tell_wake_senders(
        &self,
        senders: &[agora_mesh::broker::Overdue],
        outcome: crate::mesh_notice::HostOutcome,
    ) {
        use crate::mesh_notice::HostOutcome;
        use agora_mesh::broker::WaitWord;
        let (word, reason) = match outcome {
            HostOutcome::Accepted {
                turn_started,
                reason,
            } => (
                if turn_started {
                    WaitWord::Started
                } else {
                    WaitWord::AcceptedWaiting
                },
                reason.word(),
            ),
            HostOutcome::Declined(reason) => (WaitWord::Declined, reason.word()),
            HostOutcome::NoReader => (WaitWord::Unreached, "no_reader"),
            HostOutcome::Unanswered => (WaitWord::Unreached, "unanswered"),
            HostOutcome::Cleared => return,
        };
        self.tell_outcome(senders, word, "host", reason);
    }

    /// ADR-0190 Amendment E: tells the senders of a notice typed (`typed`) or prompted (`prompt`) that it began a turn.
    pub(crate) fn tell_started(&self, senders: &[agora_mesh::broker::Overdue], route: &str) {
        self.tell_outcome(senders, agora_mesh::broker::WaitWord::Started, route, "ok");
    }

    fn tell_outcome(
        &self,
        senders: &[agora_mesh::broker::Overdue],
        word: agora_mesh::broker::WaitWord,
        route: &str,
        reason: &str,
    ) {
        use agora_mesh::broker::WaitNotice;
        // The hub may be another one than when the senders were counted.
        let link = self
            .notice_link_for(&self.wake_notice_link)
            .filter(|_| route == "host" || self.wake_turn_link.load(Ordering::Acquire));
        for o in senders {
            let Some(notice) = WaitNotice::new(word, o.count, route, reason) else {
                continue;
            };
            if o.local {
                self.mesh
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .notice_overdue(o, &notice, now_ms());
            } else if let Some(link) = &link {
                self.post_notice(link, o, &notice, None);
            }
        }
    }

    fn notice_link_for(&self, agreed: &AtomicBool) -> Option<Arc<dyn RemoteLink>> {
        if !self.remote_allowed.load(Ordering::Acquire) || !agreed.load(Ordering::Acquire) {
            return None;
        }
        self.remote
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// B3: hands `o`'s notice to the hub for the sender's machine, from the recipient, answering the newest item by the sender's own
    /// id for it. When the hub or that machine could not be reached, or the link's open posts were full, the sender is left untold for a
    /// later look; any other refusal
    /// (the machine does not take notices, the sender left) ends it. t-6452: a "gone" notice (`gone`: when it was first left untold) is
    /// kept untold instead, for [`Self::retell_gone`]: nothing looks at its dormant recipient again.
    fn post_notice(
        &self,
        link: &Arc<dyn RemoteLink>,
        o: &agora_mesh::broker::Overdue,
        notice: &agora_mesh::broker::WaitNotice,
        gone: Option<u64>,
    ) {
        // t-6322 (step 2b-2b): a durable record's sender (a cross-machine handoff) is named by no id of its own: the notice answers
        // nothing then.
        let (reply_to, reply_to_node) = o
            .newest_remote
            .as_ref()
            .map_or(("", ""), |named| (named.id.as_str(), named.node.as_str()));
        let Some((_, agent)) = o.sender.as_str().split_once('/') else {
            return;
        };
        let to = format!("{}/{agent}", o.sender_node);
        let mesh = Arc::clone(&self.mesh);
        let untold = Arc::clone(&self.untold_gone);
        let (unsent, again) = (o.clone(), notice.clone());
        link.post_notice(
            o.recipient.as_str(),
            &to,
            notice.word().post_word(),
            &notice.post_body(),
            &agora_mesh::broker::PostLink {
                message_id: "",
                reply_to,
                reply_to_node,
                post_id: "",
            },
            Box::new(move |r| {
                // A wake outcome never owns an overdue mark. A failed post cannot undo one.
                if again.word().is_outcome() {
                    return;
                }
                if let Err(code) = r {
                    // t-6571: a link whose open posts were full (`node.resource_limit`, the hub's 64 per machine) is tried again too.
                    if matches!(
                        code.as_str(),
                        "node.offline" | "node.timeout" | "node.resource_limit"
                    ) {
                        match gone {
                            Some(at_ms) => super::keep_untold_gone(
                                &untold,
                                (unsent, again, at_ms, now_ms() + super::UNTOLD_GONE_AGAIN_MS),
                            ),
                            None => mesh
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .notice_unsent(&unsent),
                        }
                    }
                }
            }),
        );
    }

    pub fn notice_look_due(&self, agents: &[AgentId]) -> bool {
        let m = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
        (!agents.is_empty() && m.wake_refresh_due())
            || agents
                .iter()
                .any(|a| m.unread(a).is_some_and(|u| u.direct > 0))
    }

    /// ADR-0167 Amendment A: the project each of `agents` registered with (empty when unknown), and that project's bound leader
    /// (`(node, agent)`), read before the broker's lock is taken for [`Self::unread_from_leader`].
    pub fn leaders_of(&self, agents: &[AgentId]) -> Vec<Option<(String, String)>> {
        let projects: Vec<String> = {
            let m = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
            agents
                .iter()
                .map(|a| {
                    m.agent_info(a)
                        .map(|i| i.project.clone())
                        .unwrap_or_default()
                })
                .collect()
        };
        projects
            .iter()
            .zip(agents)
            .map(|(p, asker)| {
                if p.is_empty() {
                    return None;
                }
                self.bound_leader_of(p)
                    .or_else(|| self.hub_leader_of(asker, p))
            })
            .collect()
    }

    /// t-6321: `project`'s bound leader as the hub's board last said it (`team_status`, asked as `asker`, one of its agents), for a
    /// node that keeps no statement of that team (one without a board of its own never gets one). The ask is never waited for: the
    /// look that finds the kept answer older than [`HUB_LEADER_FOR`] (or none) sends it and goes on with what was known, and the
    /// answer, a "none" too (a project not shared, a refusal), is kept for the next look. t-15390: no answer (the link was away) is not
    /// a "none": what was known stays, and the hub is asked again after [`HUB_LEADER_AGAIN`].
    fn hub_leader_of(&self, asker: &AgentId, project: &str) -> Option<(String, String)> {
        let kept = {
            let mut leaders = self.hub_leaders.lock().unwrap_or_else(|e| e.into_inner());
            match leaders.get(project) {
                Some(known) if known.fresh() => return known.leader.clone(),
                found => {
                    // Asked again now; what was known stays the answer until the hub's comes (and for as long if none comes).
                    let ask = match found {
                        None => HubAsk::First,
                        Some(_) => HubAsk::Unanswered,
                    };
                    let kept = found.and_then(|k| k.leader.clone());
                    leaders.insert(
                        project.to_string(),
                        HubLeader {
                            asked: Instant::now(),
                            leader: kept.clone(),
                            ask,
                        },
                    );
                    kept
                }
            }
        };
        // Never waited for here: this runs in the node's supervision loop, and a slow hub must not hold it (nor any lock: none is
        // held now). The link answers on its own thread, within its own deadline, and the answer is kept for the next look.
        let durable = self
            .mesh
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .durable_board(project);
        let link = self
            .remote
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if let (false, Some(link)) = (durable, link) {
            let leaders = Arc::clone(&self.hub_leaders);
            let key = project.to_string();
            link.board(
                asker.as_str(),
                project,
                agora_mesh::mcp::TEAM_STATUS_TOOL,
                "{}",
                Box::new(move |answer| {
                    if matches!(answer, Err(BoardError::Link(_))) {
                        let mut leaders = leaders.lock().unwrap_or_else(|e| e.into_inner());
                        if let Some(k) = leaders.get_mut(&key).filter(|k| k.ask == HubAsk::First) {
                            k.ask = HubAsk::Unanswered;
                        }
                        return;
                    }
                    let leader = answer
                        .ok()
                        .filter(|r| r.shared)
                        .and_then(|r| serde_json::from_str::<Value>(&r.result_json).ok())
                        .filter(|v| v.get("isError").and_then(Value::as_bool) != Some(true))
                        .and_then(|v| agora_mesh::mcp::tool_result_value(&v))
                        .and_then(|status| bound_leader(&status));
                    // A refusal or a project not shared: none, kept as long, so a look never asks at every tick.
                    leaders.lock().unwrap_or_else(|e| e.into_inner()).insert(
                        key,
                        HubLeader {
                            asked: Instant::now(),
                            leader,
                            ask: HubAsk::Answered,
                        },
                    );
                }),
            );
        }
        kept
    }

    /// t-15390: whether the hub was only just asked for the first time who leads `agent`'s project, so "no leader" cannot be said yet.
    pub fn leader_just_asked(&self, agent: &AgentId) -> bool {
        let project = {
            let m = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
            m.agent_info(agent).map(|i| i.project.clone())
        };
        project.is_some_and(|p| {
            self.hub_leaders
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(&p)
                .is_some_and(|k| k.ask == HubAsk::First && k.fresh())
        })
    }

    /// t-6321 (ADR-0175 decision 6): marks the running agents no mail can reach: a kind given no mesh tools (`[mcp]`) and nothing that
    /// finished MCP `initialize` on the agent's socket within [`NO_ROUTE_AFTER`] of when this look first saw it. `runs` are the running
    /// agents with whether their kind has the tools. The broker says `reach = none` (`no_mesh_tool`) for them; one that connects
    /// later is never marked. The broker is told only when the set changes.
    pub fn look_for_no_route(&self, runs: &[(AgentId, bool)], now: Instant) {
        let mut first = self.first_seen.lock().unwrap_or_else(|e| e.into_inner());
        first.retain(|id, _| runs.iter().any(|(r, _)| r == id));
        let mut marked = std::collections::BTreeMap::new();
        let mut m = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
        for (id, tools) in runs {
            let since = *first.entry(id.clone()).or_insert(now);
            if !tools
                && !m.has_connected(id)
                && now.saturating_duration_since(since) >= NO_ROUTE_AFTER
            {
                marked.insert(id.clone(), agora_mesh::broker::REASON_NO_MESH_TOOL);
            }
        }
        let current: std::collections::BTreeMap<AgentId, &'static str> = runs
            .iter()
            .filter_map(|(id, _)| m.reach_reason(id).map(|r| (id.clone(), r)))
            .collect();
        if current != marked {
            m.set_no_route(marked);
        }
    }

    /// t-12464: the running agents this node cannot wake since it restarted: told to the broker when they change, and kept in a file for
    /// `agora doctor` ([`crate::mesh_standby::read_host_restarted`]).
    pub fn note_host_restarted(&self, agents: std::collections::BTreeSet<AgentId>) {
        {
            let mut m = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
            if *m.host_restarted() != agents {
                m.set_host_restarted(agents.clone());
            }
        }
        self.notices().note_host_restarted(agents);
    }

    /// t-13437: the running agents whose screen is blank ([`agora_mesh::broker::REASON_SCREEN_BLANK`]), told to the broker when they
    /// change.
    pub fn note_blank_screens(&self, agents: std::collections::BTreeSet<AgentId>) {
        let mut m = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
        if *m.blank_screens() != agents {
            m.set_blank_screens(agents);
        }
    }

    /// ADR-0167 Amendment A: of `agent`'s unread items addressed to it, those its project's leader `(node, agent)` sent (an agent of
    /// this node writes as `agent`, one carried by the hub as `node/agent`; the node is the provenance's either way).
    pub fn unread_from_leader(
        &self,
        agent: &AgentId,
        leader: &(String, String),
    ) -> (usize, u64, u64) {
        let (node, id) = leader;
        let carried = format!("{node}/{id}");
        let m = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
        m.unread_direct_from(agent, |p| {
            p.node == *node && (p.from.as_str() == id || p.from.as_str() == carried)
        })
    }

    /// ADR-0192: of `agent`'s unread items, the person's messages to every agent that asked to wake: what `leader` mode counts when no
    /// leader is known (the owner's own message outranks the leader's).
    /// t-10672: says once in the node's log each durable record write that has held its agent's newer items back for 10 s or more (a
    /// slow or stuck disk); the items wait for the write, nothing is lost. Called from the node's notice tick.
    pub fn log_slow_durable_writes(&self) {
        let slow = self
            .mesh
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .slow_durable_holds(now_ms(), SLOW_DURABLE_WRITE_MS);
        for (agent, number, age) in slow {
            crate::log_line!(
                "mesh: durable record {number} for {} still being written after {} ms; its newer items wait for it",
                agent.as_str(),
                age
            );
        }
    }

    pub fn unread_wake_broadcasts(&self, agent: &AgentId) -> (usize, u64, u64) {
        let m = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
        m.unread_direct_from(agent, |_| false)
    }

    pub(crate) fn set_wake_rules(
        &self,
        rules: std::collections::BTreeMap<AgentId, agora_mesh::broker::WakeRule>,
    ) {
        self.mesh
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .set_wake_rules(rules);
    }

    /// ADR-0167 point 4: tells the broker which agents' runs are enrolled in standby.
    pub fn set_standby(&self, agents: std::collections::BTreeSet<AgentId>) {
        self.mesh
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .set_standby(agents);
    }

    /// ADR-0167 point 4: how each of `agents` the broker knows is reached now ([`agora_mesh::broker::Mesh::reach`]).
    pub fn reach_of(
        &self,
        agents: &[AgentId],
    ) -> std::collections::BTreeMap<AgentId, &'static str> {
        let m = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
        agents
            .iter()
            .filter(|a| m.agent_info(a).is_some())
            .map(|a| (a.clone(), m.reach(a)))
            .collect()
    }

    /// ADR-0175 decision 6 (t-6332 node step): how each of the running `agents` the broker knows is reached now and, for `none`, why,
    /// in the order given, and (t-6402) the agents dormant now, each with the time it is kept until; one look under the broker's
    /// lock. A running agent the broker does not know (it never joined the mesh) is left out.
    pub fn reach_words_of(&self, agents: &[AgentId]) -> crate::reach_feed::ReachNow {
        let m = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
        let running = agents
            .iter()
            .filter(|a| m.agent_info(a).is_some())
            .map(|a| {
                let reach = crate::reach_feed::Reach {
                    reach: m.reach(a),
                    reason: m.reach_reason(a).unwrap_or(""),
                };
                (a.clone(), reach)
            })
            .collect();
        crate::reach_feed::ReachNow {
            running,
            dormant: m.dormant_now(now_ms()),
        }
    }

    /// ADR-0147 Amendment B: the keys of what [`Self::unread_of`] gave for one agent, newest first.
    pub fn unread_keys(&self, unread: &agora_mesh::broker::Unread) -> Vec<u64> {
        crate::unread_keys::keys(self.unread_salt.get(), &unread.items)
    }

    #[cfg(test)]
    pub(crate) fn paste_given(
        self: &Arc<Self>,
        c: &crate::terminal::InputHandle,
        held: &crate::task_dispatch::Held,
    ) {
        self.paste_given_if(c, held, &Default::default());
    }

    /// Pastes `held`'s prompt, on its terminal's input line. Its row on disk goes once the text and the Enter are written (t-15701): with
    /// less than that the agent was not told, so the node's next start gives the card back, unless the agent runs another run by then.
    pub(crate) fn paste_given_if(
        self: &Arc<Self>,
        c: &crate::terminal::InputHandle,
        held: &crate::task_dispatch::Held,
        start: &crate::task_dispatch::PasteStart,
    ) {
        let shared_noted = held.given.shared.then(|| {
            held.given.leader.as_ref().and_then(|t| {
                self.hub_statements()?
                    .noted_give(&t.project, &held.given.task_id)
            })
        });
        let outcome = crate::task_dispatch::paste_prompt(c, held, start);
        let exited = if matches!(
            outcome,
            Ok(crate::task_dispatch::PasteOutcome::EnterPipeClosed)
        ) && !self.dispatches().pastes_cut_off()
        {
            c.held_child_exited()
        } else {
            None
        };
        let retry = self.paste_given_outcome(held, outcome, exited);
        if retry {
            let mesh = Arc::clone(self);
            let given = held.given.clone();
            let c = c.clone();
            if let Err(e) = std::thread::Builder::new()
                .name("paste-exit-check".into())
                .spawn(move || {
                    let _ = mesh.watch_paste_exit_and_give_back(
                        &given,
                        shared_noted.flatten(),
                        move || c.held_child_exited(),
                        Duration::from_millis(250),
                        Duration::from_secs(3),
                    );
                })
            {
                crate::log_line!(
                    "task {}: could not start paste exit check for {} ({e}); keeping task",
                    held.given.task_id,
                    held.given.agent.as_str()
                );
            }
        }
    }

    /// Whether this exact claim still stands according to what the node holds:
    /// - Own board: `local_boards::assignment_is_current(task_id, anchor.revision)`.
    /// - Shared board: the `noted_give` counter recorded when the paste began has not changed.
    pub(crate) fn given_claim_is_current(
        &self,
        given: &crate::task_dispatch::Given,
        shared_noted: Option<u64>,
    ) -> bool {
        if !given.shared {
            if let Some(anchor) = given.anchor.as_ref() {
                if let Some(boards) = self
                    .local_boards
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .as_ref()
                {
                    return boards.assignment_is_current(&given.task_id, anchor.revision);
                }
            }
            return true;
        }
        if let (Some(t), Some(teams)) = (given.leader.as_ref(), self.hub_statements()) {
            return teams.noted_give(&t.project, &given.task_id) == shared_noted;
        }
        true
    }

    /// Handles the outcome of `paste_prompt`. Returns `true` when the caller should spawn a background
    /// retry thread (`EnterPipeClosed` on a held terminal where the holder has not yet confirmed exit).
    ///
    /// Note on held terminals: they write to the node's own copy (`conpty.rs:2058 write_all_to`,
    /// `unixhold.rs:1128 slot.write`), so a lost keeper link does not itself give `BrokenPipe` there;
    /// on Unix it can come indirectly when `exit_status` fails -> `LOST` -> `slot.end()` -> `BrokenPipe`
    /// with the end unknown (`unixhold.rs:1065-1071`). That is the case that requires `is_exited()`.
    pub(crate) fn paste_given_outcome(
        &self,
        held: &crate::task_dispatch::Held,
        outcome: io::Result<crate::task_dispatch::PasteOutcome>,
        held_child_exited: Option<bool>,
    ) -> bool {
        match outcome {
            Ok(crate::task_dispatch::PasteOutcome::Entered) => {
                self.dispatches().kept.settled(&held.given);
                false
            }
            Ok(crate::task_dispatch::PasteOutcome::HeldBack) => {
                self.give_back_held_back(&held.given);
                false
            }
            Ok(
                crate::task_dispatch::PasteOutcome::EnterMissed
                | crate::task_dispatch::PasteOutcome::Withdrawn,
            ) => false,
            Ok(crate::task_dispatch::PasteOutcome::EnterPipeClosed) => {
                if self.dispatches().pastes_cut_off() {
                    return false;
                }
                match held_child_exited {
                    None => {
                        self.give_back(&held.given);
                        false
                    }
                    Some(true) => {
                        crate::log_line!(
                            "task {}: {} exited (ask 1), giving task back after Enter pipe closed",
                            held.given.task_id,
                            held.given.agent.as_str()
                        );
                        self.give_back(&held.given);
                        false
                    }
                    Some(false) => true,
                }
            }
            Err(e) => {
                self.paste_failed(&held.given, &e);
                false
            }
        }
    }

    /// Polls `check` off `InputLine` (with no broker or dispatch lock held) after `EnterPipeClosed`
    /// on a held terminal, in case the holder had not yet collected the child on ask 1. Checks that
    /// this exact claim still stands before each ask and again before giving back, so a late call
    /// never wipes a newer claim's `runs_dispatched` or `progress` entry for the same agent and task.
    /// Returns the ask number (2-based) that confirmed exit and gave the task back, or `None` if it
    /// stayed alive, unreachable, the claim ended or changed, or the node began stopping.
    pub(crate) fn watch_paste_exit_and_give_back(
        &self,
        given: &crate::task_dispatch::Given,
        shared_noted: Option<u64>,
        mut check: impl FnMut() -> Option<bool>,
        poll: Duration,
        max_wait: Duration,
    ) -> Option<u32> {
        let started = std::time::Instant::now();
        let mut attempt = 1u32;
        while started.elapsed() < max_wait {
            std::thread::sleep(poll);
            if self.dispatches().pastes_cut_off()
                || !self.given_claim_is_current(given, shared_noted)
            {
                return None;
            }
            attempt += 1;
            if check() == Some(true) {
                if self.dispatches().pastes_cut_off()
                    || !self.given_claim_is_current(given, shared_noted)
                {
                    return None;
                }
                crate::log_line!(
                    "task {}: {} exited (ask {}), giving task back after Enter pipe closed",
                    given.task_id,
                    given.agent.as_str(),
                    attempt
                );
                self.give_back(given);
                return Some(attempt);
            }
        }
        crate::log_line!(
            "task {}: {} did not confirm exit after Enter pipe closed ({} asks); keeping task",
            given.task_id,
            given.agent.as_str(),
            attempt
        );
        None
    }

    /// t-18749: someone typed behind `given`'s text before its Enter, so none was pressed: the agent was not told, and its box holds the
    /// text with their letters. The card is open again at once, and no other task is pasted there until the box let them go
    /// ([`crate::supervisor::Supervisor::box_left_behind`]). Nobody said no to the card: a flow's run stands at that very give again.
    /// The leader is told of the text in that box for every card of this node's own board; a shared board's history says it.
    fn give_back_held_back(&self, given: &crate::task_dispatch::Given) {
        crate::log_line!(
            "task {}: someone typed in the input box of {} before its Enter; not sent, its text stays there",
            given.task_id,
            given.agent.as_str()
        );
        self.dispatches().kept.left_in_box(given);
        if !self.put_back_at_its_give(given, "someone typed behind it", true) {
            self.give_back_with_reason(given, agora_protocol::v1::DispatchFailureReason::Refused);
        }
        if given.shared {
            return;
        }
        if given.leader.as_ref().is_some_and(|tag| tag.flow.is_some()) {
            self.tell_leader(given, |mesh, to, task_id, now| {
                mesh.flow_task_held_back_notice(to, task_id, &given.agent, now)
            });
        } else {
            self.tell_leader(given, agora_mesh::broker::Mesh::task_held_back_notice);
        }
    }

    /// The node's start: an agent taken up with its terminal still has in its box what stood there ([`Self::give_back_held_back`]).
    pub(crate) fn restore_held_back(&self, sup: &crate::supervisor::Supervisor) {
        let kept = &self.dispatches().kept;
        for (agent, same) in kept.boxes_left(|a| sup.live_run_id(a)) {
            match sup.terminal(&agent).filter(|_| same) {
                Some(t) => t.set_held_back(true),
                None => kept.box_let_go(&agent),
            }
        }
    }

    /// The node's tick: forgets the boxes that let their text go.
    pub(crate) fn look_at_held_back(
        &self,
        sup: &std::sync::Mutex<crate::supervisor::Supervisor>,
        state_of: impl Fn(&AgentId) -> Option<agora_core::AgentState>,
    ) {
        let kept = &self.dispatches().kept;
        for (agent, _) in kept.boxes_left(|_| None) {
            let stands = state_of(&agent).is_some_and(|state| {
                sup.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .still_held_back(&agent, state)
            });
            if !stands {
                kept.box_let_go(&agent);
            }
        }
    }

    /// The paste of `given`'s prompt failed: its terminal is gone, and the card is given back. A node that stops cuts off a paste its
    /// program did not read ([`crate::task_dispatch::Dispatches::cut_pastes_off`]): the agent runs on with its holder, perhaps with part of
    /// the text, so the card, its record and its row on disk stay, for the next start (t-15678, t-15701).
    pub(crate) fn paste_failed(&self, given: &crate::task_dispatch::Given, e: &io::Error) {
        let stays = self.dispatches().pastes_cut_off();
        crate::log_line!(
            "task {}: its prompt was not taken whole by {} ({e}); {}",
            given.task_id,
            given.agent.as_str(),
            if stays {
                "the node stops, so its next start gives the task back"
            } else {
                "the task is given back"
            }
        );
        if !stays {
            self.give_back(given);
        }
    }

    /// Give back the exact claim of a failed dispatch. Shared failures are retried on reconnection.
    pub fn give_back(&self, given: &crate::task_dispatch::Given) {
        self.give_back_with_reason(
            given,
            agora_protocol::v1::DispatchFailureReason::Unspecified,
        );
    }

    pub(crate) fn give_back_with_reason(
        &self,
        given: &crate::task_dispatch::Given,
        reason: agora_protocol::v1::DispatchFailureReason,
    ) {
        self.give_back_again(given, reason, None, None);
    }

    #[cfg(test)]
    pub(crate) fn fail_next_board_write(&self) {
        let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        let Some(board) = boards.as_mut() else {
            panic!("test needs a local board");
        };
        board.fail_next_write = true;
    }

    /// t-18489: from now on the node is taken to stop right after each write of the board's store, before the file of the runs' reports.
    #[cfg(test)]
    pub(crate) fn stop_after_store_for_test(&self) {
        let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        let Some(board) = boards.as_mut() else {
            panic!("test needs a local board");
        };
        board.stop_after_store = true;
    }

    /// t-18489: each write of the board's store fails (`on`), after the file of the runs' reports was written ahead of it.
    #[cfg(test)]
    pub(crate) fn fail_store_write_for_test(&self, on: bool) {
        let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        let Some(board) = boards.as_mut() else {
            panic!("test needs a local board");
        };
        board.fail_store_write = on;
    }

    /// The agent stopped with these prompts still in its queue. A shared flow can try another
    /// agent (t-17752). On this node's own board the give's history says it never arrived.
    pub(crate) fn give_back_dropped(&self, agent: &AgentId, tags: &[u64]) {
        for g in self.dispatches().dropped(agent, tags) {
            let flow = g.leader.as_ref().and_then(|tag| tag.flow);
            self.give_back_again(
                &g,
                agora_protocol::v1::DispatchFailureReason::Refused,
                None,
                flow,
            );
        }
    }

    /// [`Self::give_back_with_reason`]; `lost`: the hub answered before that it does not find the card or its agent.
    fn give_back_again(
        &self,
        given: &crate::task_dispatch::Given,
        reason: agora_protocol::v1::DispatchFailureReason,
        lost: Option<NotFound>,
        dropped_flow: Option<[u8; 32]>,
    ) {
        crate::log_line!(
            "task {}: given back from {}, claim {} ({reason:?})",
            given.task_id,
            given.agent.as_str(),
            given.anchor.as_ref().map_or(0, |a| a.revision)
        );
        self.dispatches()
            .progress
            .forget(&given.agent, &given.task_id);
        self.dispatches().task_over(&given.agent, &given.task_id);
        if !given.shared {
            self.dispatch_release_for(
                &given.agent,
                &given.task_id,
                given.anchor.as_ref(),
                reason,
                dropped_flow,
            );
            return;
        }
        let Some(claim) = &given.anchor else { return };
        // t-15678: the give came to nothing, so no check of the card runs here for this agent; but only once the hub has taken the card
        // back: until then it is claimed there for this agent, and asks for its checks here. A give of the card made meanwhile stays.
        let forget = {
            let give = given.leader.as_ref().and_then(|t| {
                let teams = Arc::clone(self.hub_statements()?);
                let noted = teams.noted_give(&t.project, &given.task_id);
                Some((teams, t.project.clone(), t.flow?, noted))
            });
            let (task, agent) = (given.task_id.clone(), given.agent.clone());
            move || {
                if let Some((teams, project, sha256, noted)) = give {
                    if teams.noted_give(&project, &task) == noted {
                        let none = Default::default();
                        teams.forget_flow_give(&project, &sha256, &task, agent.as_str(), none);
                    }
                }
            }
        };
        let queue = Arc::clone(&self.failed_dispatches);
        let (dispatches, settled) = (Arc::clone(&self.dispatches), given.clone());
        let pending = given.clone();
        let kept = Arc::clone(&self.dispatches);
        let defer = move |lost| {
            let pending = FailedDispatch {
                given: pending,
                reason,
                lost,
            };
            kept.kept.not_taken(&pending.given, reason);
            const MAX_FAILED_DISPATCHES: usize = 128;
            let mut rows = queue.lock().unwrap_or_else(|e| e.into_inner());
            if !rows.iter().any(|row| row.given == pending.given) {
                if rows.len() == MAX_FAILED_DISPATCHES {
                    // Its row on disk stays: the node's next start tries it again.
                    let oldest = rows.remove(0);
                    crate::log_line!(
                        "task {}: its give-back waits for the node's next start, too many wait for the hub",
                        oldest.given.task_id
                    );
                }
                rows.push(pending);
            }
        };
        let link = self
            .remote
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if let Some(link) = link {
            let args =
                json!({"task_id": given.task_id, "claim_revision": claim.revision.to_string()});
            link.release_dispatch(
                given.agent.as_str(),
                &claim.project,
                &args.to_string(),
                reason,
                Box::new(move |result| match released(&result) {
                    Released::Yes => {
                        forget();
                        dispatches.kept.settled(&settled);
                    }
                    Released::No => dispatches.kept.settled(&settled),
                    // A card that is gone is told apart from an agent not known yet only by its staying so.
                    Released::NotFound => {
                        let lost = NotFound::once_more(lost, std::time::Instant::now());
                        if lost.for_good() {
                            dispatches.kept.settled(&settled);
                        } else {
                            defer(Some(lost));
                        }
                    }
                    Released::Unknown => defer(lost),
                }),
            );
        } else {
            defer(lost);
        }
    }

    /// t-15701: the node's start, once the agents that go on are taken up: the cards whose prompts still waited when the last run of the
    /// node ended are given back at those very claims, with the give-backs their boards could not take. `run_of`: the run an agent
    /// runs now. A row of another run is dropped (that claim ended with its run). From here on both are kept in `data`.
    pub(crate) fn give_back_untyped_of_last_run(
        &self,
        data: &Path,
        run_of: impl Fn(&AgentId) -> Option<[u8; 16]>,
    ) {
        for row in self.dispatches().kept.open(data) {
            let (given, reason) = row.given();
            if let Some(digest) = row.digest() {
                let claim = UnansweredClaim {
                    given,
                    digest: digest.to_owned(),
                    noted: None,
                    lost: None,
                };
                claim.wait_for_the_hub(&self.unanswered_claims, &self.dispatches);
                continue;
            }
            if !row.stands_for(run_of(&given.agent)) {
                self.dispatches().kept.settled(&given);
                continue;
            }
            crate::log_line!(
                "task {}: its prompt had not reached {} when the node ended; given back",
                given.task_id,
                given.agent.as_str()
            );
            if row
                .step()
                .is_some_and(|at| self.undo_untyped_give(&given, at, true))
            {
                self.dispatches().kept.settled(&given);
                continue;
            }
            // t-17734: on this node's own board the card's history says why it is open again.
            let reason = if !given.shared && row.waited() {
                agora_protocol::v1::DispatchFailureReason::NotDelivered
            } else {
                reason
            };
            if given.shared || given.leader.is_some() || !row.waited() {
                // A failed local give-back retries the same history edit as an in-memory retry.
                let dropped_flow = if !given.shared
                    && !row.waited()
                    && reason == agora_protocol::v1::DispatchFailureReason::Refused
                {
                    given.leader.as_ref().and_then(|tag| tag.flow)
                } else {
                    None
                };
                self.give_back_again(&given, reason, None, dropped_flow);
                continue;
            }
            // Given by the leader or a person, on this node's own board: nobody else gives it again, so the leader hears of it.
            if self.dispatch_release_for(
                &given.agent,
                &given.task_id,
                given.anchor.as_ref(),
                reason,
                None,
            ) {
                self.tell_leader_untyped(&given);
            }
        }
        let in_hand: Vec<(String, String)> = {
            let boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
            let flows = boards.iter().flat_map(|b| {
                let projects = b.flow_projects().into_iter();
                projects.flat_map(|p| b.flows_of(&p))
            });
            flows
                .flat_map(|(kept, rt)| {
                    let hash = crate::device_trust::hex(&kept.sha256);
                    let cards = [rt.task, rt.review_task].into_iter().flatten();
                    cards.map(move |task| (hash.clone(), task))
                })
                .collect()
        };
        self.dispatches()
            .kept
            .forget_counts(|flow, task| in_hand.iter().any(|(f, t)| f == flow && t == task));
    }

    /// t-16050: `given` may not reach its agent, which acts without asking now: nobody said no to the card. A flow's give on this node's own
    /// board is put back at that very give, so the flow gives the card to another agent of the slot, or pauses there with none (`counted`:
    /// at most as often as after a restart). So is one whose flow's time ended before its prompt went out (t-16103, `Expired`): the run waits
    /// at that give for the driver to end the flow. Any other card, one whose flow moved on too, is given back with `reason`.
    pub(crate) fn give_back_at_its_give(
        &self,
        given: &crate::task_dispatch::Given,
        reason: agora_protocol::v1::DispatchFailureReason,
        counted: bool,
    ) {
        use agora_protocol::v1::DispatchFailureReason::{Expired, FlowStopped};
        let why = match reason {
            FlowStopped => "flow.policy_off",
            Expired => "its time is over",
            _ => return self.give_back_with_reason(given, reason),
        };
        if !self.put_back_at_its_give(given, why, counted) {
            self.give_back_with_reason(given, reason);
        }
    }

    /// Puts a flow's give on this node's own board back at that very give; `false`, with nothing done, for any other.
    fn put_back_at_its_give(
        &self,
        given: &crate::task_dispatch::Given,
        why: &str,
        counted: bool,
    ) -> bool {
        let kept = &self.dispatches().kept;
        let undone = !given.shared
            && kept
                .step_of(given)
                .is_some_and(|at| self.undo_untyped_give(given, &at, counted));
        if !undone {
            return false;
        }
        crate::log_line!(
            "task {}: not given to {} ({why}): back at the flow's give",
            given.task_id,
            given.agent.as_str()
        );
        self.dispatches()
            .progress
            .forget(&given.agent, &given.task_id);
        self.dispatches().task_over(&given.agent, &given.task_id);
        kept.settled(given);
        true
    }

    /// t-15709: `given`, a give on this node's own board of a project being handed to the hub, never reached its agent and was taken back.
    /// A flow's give is put back at that very give on this board, not counted (the board leaving is no failed delivery): the flow does not
    /// go along to the hub, so it gives the card again only if the hand-over is refused. Any other card is given back, and for a person's
    /// give the leader hears of it, as at a start.
    /// Its row on disk goes either way: there is nothing left to give back at the node's next start.
    pub(crate) fn give_back_at_hand_over(&self, given: &crate::task_dispatch::Given) {
        let undone = self
            .dispatches()
            .kept
            .step_of(given)
            .is_some_and(|at| self.undo_untyped_give(given, &at, false));
        if !undone {
            self.give_back_with_reason(
                given,
                agora_protocol::v1::DispatchFailureReason::Unspecified,
            );
            if given.leader.is_none() && !given.shared {
                self.tell_leader_untyped(given);
            }
        }
        self.dispatches().kept.settled(given);
    }

    fn tell_leader_untyped(&self, given: &crate::task_dispatch::Given) {
        self.tell_leader(given, agora_mesh::broker::Mesh::task_untyped_notice);
    }

    fn tell_leader(
        &self,
        given: &crate::task_dispatch::Given,
        notice: impl FnOnce(&mut agora_mesh::broker::Mesh, &AgentId, &str, u64) -> bool,
    ) {
        let Some(anchor) = &given.anchor else { return };
        let team = self.local_team(&anchor.project);
        let Some((leader, _)) = team.leader() else {
            return;
        };
        let mut mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
        if mesh
            .agent_info(&leader.agent)
            .is_some_and(|a| a.node == leader.node.as_str())
        {
            notice(&mut mesh, &leader.agent, &given.task_id, now_ms());
        }
    }

    /// One board tool call as `agent`, routed as the agent's own call would be (`board_reply`): the hub's board for a project it says
    /// is shared, the node's broker otherwise. Waits for the hub at most [`BOARD_WAIT`]; never called on the supervision thread.
    pub(super) fn board_call(
        &self,
        agent: &AgentId,
        project: &str,
        tool: &str,
        args: &Value,
    ) -> BoardRoute {
        let args = args.to_string();
        self.board_route(project, |link, done| {
            link.board(agent.as_str(), project, tool, &args, done)
        })
    }

    /// [`Self::board_call`] with the call the link makes given by `ask` (the plain `board`, or a dispatch's claim with its reference).
    pub(super) fn board_route(
        &self,
        project: &str,
        ask: impl FnOnce(&Arc<dyn RemoteLink>, Box<dyn FnOnce(Result<BoardReply, BoardError>) + Send>),
    ) -> BoardRoute {
        self.board_route_checked(project, false, ask).0
    }

    /// [`Self::board_route`] asking the hub even while `LOCAL_FOR` caches "not shared", and
    /// returning [`BoardRoute::Unavailable`] instead of [`BoardRoute::Local`] on timeout or link
    /// error (t-19503).
    pub(super) fn board_route_fresh(
        &self,
        project: &str,
        ask: impl FnOnce(&Arc<dyn RemoteLink>, Box<dyn FnOnce(Result<BoardReply, BoardError>) + Send>),
    ) -> BoardRoute {
        self.board_route_checked(project, true, ask).0
    }

    /// What the first call to the hub did when [`Self::board_route_checked`] returned `BoardRoute::Local`.
    fn board_route_checked(
        &self,
        project: &str,
        fresh: bool,
        ask: impl FnOnce(&Arc<dyn RemoteLink>, Box<dyn FnOnce(Result<BoardReply, BoardError>) + Send>),
    ) -> (BoardRoute, BoardAsk) {
        if self
            .mesh
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .durable_board(project)
        {
            return (BoardRoute::Local, BoardAsk::NotAsked);
        }
        if self
            .local_board_refused
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(project)
        {
            return (BoardRoute::Unavailable, BoardAsk::NotAsked);
        }
        let known = self.shares.get(project);
        let Some(link) = self
            .remote
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        else {
            return (
                if matches!(known, Some((true, _))) {
                    BoardRoute::Unavailable
                } else {
                    BoardRoute::Local
                },
                BoardAsk::NotAsked,
            );
        };
        if !fresh && matches!(known, Some((false, at)) if at.elapsed() < LOCAL_FOR) {
            return (BoardRoute::Local, BoardAsk::NotAsked);
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let asked = Instant::now();
        ask(
            &link,
            Box::new(move |r| {
                let _ = tx.send(r);
            }),
        );
        match rx.recv_timeout(BOARD_WAIT) {
            Ok(Ok(r)) if r.shared => {
                self.shares.set(project, true);
                (
                    serde_json::from_str(&r.result_json)
                        .map_or(BoardRoute::Unavailable, BoardRoute::Shared),
                    BoardAsk::NotShared,
                )
            }
            Ok(Ok(_)) => {
                if self.shares.is_promoted(project) {
                    return (BoardRoute::Unavailable, BoardAsk::NotShared);
                }
                self.shares.set_not_shared_since(project, asked);
                (BoardRoute::Local, BoardAsk::NotShared)
            }
            _ if fresh || matches!(known, Some((true, _))) => {
                (BoardRoute::Unavailable, BoardAsk::NoAnswer)
            }
            _ => (BoardRoute::Local, BoardAsk::NoAnswer),
        }
    }

    /// ADR-0095 decision 3 (a) and (b): claim open task `task_id` of `project` for `agent` and build the one prompt that gives it the
    /// task. `agent` must be registered here in `project` (`mesh.recipient_unknown`). On the node's own broker this is
    /// `Mesh::dispatch`; on a shared project the agent's own board calls do it (`task_list` for the task's text, then `task_claim`),
    /// with the board's refusals passed on, and the prompt is still built here, never by the hub. Nothing moves on a refusal.
    /// `dispatch`: the hub's reference of this dispatch and the agent's run (ADR-0130 Amendment B), carried into the shared board's claim
    /// only, never into the prompt or an event.
    pub fn dispatch_claim(
        &self,
        project: &str,
        agent: &AgentId,
        task_id: &str,
        dispatch: Option<(&[u8], [u8; 16])>,
    ) -> Result<DispatchClaim, agora_protocol::Error> {
        self.dispatch_claim_at(project, agent, task_id, dispatch, 0, None)
    }

    /// ADR-0095 Amendment A (t-2315): claim open task `task_id` on this node's own durable board of `project`, written by `writer`, and
    /// on nothing else: the dispatch was bound to that board's card. Refused (`board.unavailable`) unless this node writes that board
    /// and it is writable now (not frozen, promoted or missing), checked again under the board lock as the claim is written; never
    /// resolved against the hub's shared board, which may hold another card with the same ID. `mesh.recipient_unknown` as
    /// [`Self::dispatch_claim`] for an agent not registered here in `project`.
    pub(crate) fn dispatch_claim_bound(
        &self,
        project: &str,
        agent: &AgentId,
        task_id: &str,
        writer: &str,
    ) -> Result<DispatchClaim, agora_protocol::Error> {
        let project = agora_core::fold_project_id(project);
        let project = project.as_ref();
        let limits = {
            let m = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
            if m.agent_info(agent).is_none_or(|a| a.project != project) {
                return Err(agora_mesh::broker::MeshError::RecipientUnknown(
                    agent.as_str().to_string(),
                )
                .to_error(&m.limits()));
            }
            if !m.durable_board(project) {
                return Err(board_unavailable(project));
            }
            m.limits()
        };
        self.dispatch_claim_durable(project, agent, task_id, Some(writer), &limits)
    }

    /// A claim on this node's durable board of `project` (already folded), with its anchor; `writer`, when given, must be the board's
    /// writer and the board writable, both read under the board lock.
    fn dispatch_claim_durable(
        &self,
        project: &str,
        agent: &AgentId,
        task_id: &str,
        writer: Option<&str>,
        limits: &agora_mesh::broker::Limits,
    ) -> Result<DispatchClaim, agora_protocol::Error> {
        let claim = |m: &mut Mesh| {
            m.dispatch(project, agent, task_id)
                .map(|prompt| DispatchClaim {
                    prompt,
                    shared: false,
                    anchor: None,
                    asked: None,
                })
                .map_err(|e| e.to_error(limits))
        };
        self.mesh
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .check_task_claim(agent, task_id)
            .map_err(|error| error.to_error(limits))?;
        let anchor = self.take_next.capture_task_anchor(agent, project);
        let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        let Some(boards) = boards.as_mut() else {
            return Err(board_unavailable(project));
        };
        if writer.is_some_and(|w| w != boards.writer() || !boards.project_writable(project)) {
            return Err(board_unavailable(project));
        }
        // t-15677: nor by a person's or a leader's give, as on the hub's board.
        boards.free_of_a_flows_give(&self.mesh, project, task_id)?;
        let anchor = anchor.filter(|a| self.take_next.task_anchor_is_current(agent, a));
        let edit = local_board::AnchorEdit::Assign {
            task: task_id.to_owned(),
            owner: agent.clone(),
            anchor,
        };
        let (revision, previous) = boards.previous_assignment(task_id);
        let mut result = boards.mutate_with_anchor(&self.mesh, project, Some(&edit), claim)?;
        result.anchor = Some(crate::task_dispatch::DispatchAnchor {
            project: project.to_owned(),
            revision,
            previous,
        });
        Ok(result)
    }

    /// ADR-0156 slice 3 (t-3205 S5): hands card `t.task` of this node's own board of `t.project` on to `t.target` at its holder's
    /// checkpoint, as one store commit: the holder's claim ends, the target claims it, and the card keeps the transfer's record and
    /// receipt. Before anything moves:
    /// - a transfer id seen with this same request replays its first result, and with another is `task.transfer_reused`;
    /// - the claim revision must be the card's (`protocol.invalid_message field=claim_revision`);
    /// - the holder's checkpoint must be current (`task.checkpoint_missing`), and the holder agent must hold no live lease in the project
    ///   (`task.leases_held`);
    /// - `reach` looks the checkpoint up in the target's checkout (git, so outside the board lock); the card is read again under the lock
    ///   and must not have changed meanwhile.
    ///
    /// The answer carries the prompt for the target (its checkpoint in its own untrusted block) and the claim's anchor, for the caller to
    /// deliver as a dispatch is delivered.
    pub(crate) fn transfer_bound(
        &self,
        t: &BoundTransfer<'_>,
        reach: impl FnOnce(
            &agora_core::task_transfer::TaskCheckpoint,
        ) -> Result<Option<String>, agora_protocol::Error>,
    ) -> Result<TransferDone, agora_protocol::Error> {
        use agora_core::task_transfer::{Receipt, TransferRequest};
        use agora_protocol::{Error, ErrorCode};
        let project = agora_core::fold_project_id(t.project);
        let project = project.as_ref();
        if t.id == [0; 16] {
            return Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "transfer_id"));
        }
        {
            let m = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
            if m.agent_info(t.target).is_none_or(|a| a.project != project) {
                return Err(agora_mesh::broker::MeshError::RecipientUnknown(
                    t.target.as_str().to_string(),
                )
                .to_error(&m.limits()));
            }
            if !m.durable_board(project) {
                return Err(board_unavailable(project));
            }
        }
        let request = TransferRequest {
            task_id: t.task.to_owned(),
            claim_revision: t.claim_revision,
            target: t.target_identity.clone(),
            target_run: t.target_run,
        };
        // Everything a transfer needs, read under the board lock; `None` once it is a replay.
        let ready =
            |boards: &local_board::LocalBoards| -> Result<Result<Ready, TransferDone>, Error> {
                let view = boards.transfer_view(project, t.task)?;
                match view.receipts.lookup(&t.id, &request) {
                    Receipt::Replay(outcome) => {
                        return Ok(Err(TransferDone {
                            claim_revision: outcome.claim_revision,
                            replayed: true,
                            checkpoint: None,
                            holder: None,
                            prompt: String::new(),
                            anchor: None,
                        }))
                    }
                    Receipt::Reused => {
                        return Err(
                            Error::new(ErrorCode::TaskTransferReused).with("task_id", t.task)
                        )
                    }
                    Receipt::New => {}
                }
                let (Some(holder), Some(revision)) = (view.holder, view.claim_revision) else {
                    return Err(Error::new(ErrorCode::ProtocolInvalidMessage)
                        .with("field", "claim_revision"));
                };
                if revision != t.claim_revision {
                    return Err(Error::new(ErrorCode::ProtocolInvalidMessage)
                        .with("field", "claim_revision"));
                }
                if holder == *t.target {
                    return Err(agora_mesh::broker::MeshError::RecipientUnknown(
                        t.target.as_str().to_string(),
                    )
                    .to_error(&agora_mesh::broker::Limits::default()));
                }
                let checkpoint = view
                    .checkpoint
                    .filter(|c| c.is_current(revision, &holder))
                    .ok_or_else(|| {
                        Error::new(ErrorCode::TaskCheckpointMissing).with("task_id", t.task)
                    })?;
                let held: Vec<String> = self
                    .mesh
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .live_leases(project, t.now_ms)
                    .into_iter()
                    .filter(|(_, by, _)| *by == holder)
                    .map(|(path, _, _)| path)
                    .collect();
                if !held.is_empty() {
                    let mut paths = held.join(", ");
                    paths.truncate(paths.floor_char_boundary(512));
                    return Err(Error::new(ErrorCode::TaskLeasesHeld)
                        .with("task_id", t.task)
                        .with("paths", paths.as_str()));
                }
                Ok(Ok(Ready { holder, checkpoint }))
            };
        let first = {
            let boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
            let boards = boards.as_ref().ok_or_else(|| board_unavailable(project))?;
            match ready(boards)? {
                Ok(ready) => ready,
                Err(replayed) => return Ok(replayed),
            }
        };
        // t-3933: the private ref the look's own fetch wrote the branch into, when that is the only place the checkout holds it.
        let fetched = reach(&first.checkpoint)?;
        let anchor = self.take_next.capture_task_anchor(t.target, project);
        let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        let boards = boards.as_mut().ok_or_else(|| board_unavailable(project))?;
        let again = match ready(boards)? {
            Ok(ready) => ready,
            Err(replayed) => return Ok(replayed),
        };
        // The card moved on while its checkpoint was looked up: the caller reads it again.
        if again.holder != first.holder || again.checkpoint != first.checkpoint {
            return Err(
                Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "claim_revision")
            );
        }
        let anchor = anchor.filter(|a| self.take_next.task_anchor_is_current(t.target, a));
        let edit = local_board::AnchorEdit::Transfer {
            task: t.task.to_owned(),
            owner: t.target.clone(),
            anchor,
            stamp: Box::new(local_board::TransferStamp {
                by: t.by.clone(),
                for_owner: t.for_owner.clone(),
                from: again.holder.clone(),
                at_ms: t.now_ms,
                id: t.id,
                request,
            }),
        };
        let note = checkpoint_note(&again.checkpoint);
        let limits = self.mesh.lock().unwrap_or_else(|e| e.into_inner()).limits();
        // agora-ac F2: the card was claimed, so the anchor on it is the holder's take-next anchor. A transfer given back restores
        // none: the open card must not steer work back to the agent just told to stop.
        let (revision, _) = boards.previous_assignment(t.task);
        // agora-ac N2: a lease the holder takes between the check above and this commit survives the move. That gap is small, the
        // lease expires, and it is the dispatch path's order.
        let prompt = boards.mutate_with_anchor(&self.mesh, project, Some(&edit), |m| {
            m.dispatch_transfer(
                project,
                &again.holder,
                t.target,
                t.task,
                &note,
                agora_mesh::dispatch::TransferLines {
                    same_checkout: t.same_checkout,
                    fetched_branch: fetched.as_deref(),
                },
            )
            .map_err(|e| e.to_error(&limits))
        })?;
        Ok(TransferDone {
            claim_revision: revision,
            replayed: false,
            checkpoint: Some(again.checkpoint),
            holder: Some(again.holder),
            prompt,
            anchor: Some(crate::task_dispatch::DispatchAnchor {
                project: project.to_owned(),
                revision,
                previous: None,
            }),
        })
    }

    /// ADR-0156 slice 3 (t-3205 S5): card `task` of this node's own board as a transfer starts from: its holder now, and the claim
    /// revision a transfer id already answered with this request (a replay, which moves nothing).
    pub(crate) fn transfer_preview(
        &self,
        t: &BoundTransfer<'_>,
    ) -> Result<(Option<AgentId>, Option<u64>), agora_protocol::Error> {
        use agora_core::task_transfer::{Receipt, TransferRequest};
        let project = agora_core::fold_project_id(t.project);
        let boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        let boards = boards
            .as_ref()
            .ok_or_else(|| board_unavailable(project.as_ref()))?;
        let view = boards.transfer_view(project.as_ref(), t.task)?;
        let request = TransferRequest {
            task_id: t.task.to_owned(),
            claim_revision: t.claim_revision,
            target: t.target_identity.clone(),
            target_run: t.target_run,
        };
        let replayed = match view.receipts.lookup(&t.id, &request) {
            Receipt::Replay(outcome) => Some(outcome.claim_revision),
            Receipt::Reused => {
                return Err(agora_protocol::Error::new(
                    agora_protocol::ErrorCode::TaskTransferReused,
                )
                .with("task_id", t.task))
            }
            Receipt::New => None,
        };
        Ok((view.holder, replayed))
    }

    /// ADR-0156 slice 3 (t-3205 S7): card `task` of this node's own board of `project`: its claim revision now, `None` when it is not
    /// claimed (or was claimed before revisions were kept).
    pub(crate) fn claim_revision_of(
        &self,
        project: &str,
        task: &str,
    ) -> Result<Option<u64>, agora_protocol::Error> {
        let project = agora_core::fold_project_id(project);
        let boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        let boards = boards
            .as_ref()
            .ok_or_else(|| board_unavailable(project.as_ref()))?;
        Ok(boards.transfer_view(project.as_ref(), task)?.claim_revision)
    }

    /// ADR-0156 slice 3 (agora-ac P2): the fixed notice to the agent a transfer took a task from.
    pub(crate) fn notify_task_moved(&self, to: &AgentId, task: &str, now_ms: u64) {
        self.dispatches.progress.forget(to, task);
        self.mesh
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .task_moved_notice(to, task, now_ms);
    }

    /// ADR-0156 slice 3 (t-3205 S6): the owner's Take back of card `task` of this node's own board of `project` at `claim_revision`
    /// (the card's `assignment_revision`), the recovery from a holder that cannot yield: the holder's claim ends and the card is open
    /// again, with no anchor and no checkpoint (both were the claim's), in one store commit. The card's last transfer and its receipts
    /// stay. The card must be claimed now (`protocol.invalid_message field=task_state` when it is open, in Review or done) at that
    /// revision (`field=claim_revision` when it moved on, is 0, or was claimed before revisions were kept). Leases are not looked at:
    /// they end with the holder's run or the owner's release. The answer is the agent that held it, for its notice.
    pub(crate) fn take_back_bound(
        &self,
        project: &str,
        task: &str,
        claim_revision: u64,
    ) -> Result<AgentId, agora_protocol::Error> {
        use agora_protocol::{Error, ErrorCode};
        let project = agora_core::fold_project_id(project);
        let project = project.as_ref();
        let invalid =
            |field: &str| Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field);
        if claim_revision == 0 {
            return Err(invalid("claim_revision"));
        }
        if !self
            .mesh
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .durable_board(project)
        {
            return Err(board_unavailable(project));
        }
        // Read and compared under the one board lock the release commits under, so nothing claims the card in between.
        let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        let boards = boards.as_mut().ok_or_else(|| board_unavailable(project))?;
        let view = boards.transfer_view(project, task)?;
        let Some(holder) = view.holder else {
            return Err(invalid("task_state"));
        };
        if view.claim_revision != Some(claim_revision) {
            return Err(invalid("claim_revision"));
        }
        let kept = boards.flow_keeps_taken_back(project, task);
        // `mutate` answers Ok when nothing changed, so a release that did not happen is an error here.
        boards.mutate(&self.mesh, project, |m| {
            if m.task_release(&holder, task) {
                if !kept {
                    m.to_backlog(&agora_core::TaskId::new(task));
                }
                Ok(())
            } else {
                Err(invalid("task_state"))
            }
        })?;
        Ok(holder)
    }

    /// ADR-0163 (t-6186, t-6360): the owner's edit of a card on this node's own board, as the hub's board takes it on the shared board: a
    /// new card (with its stage; it names no creator, since the forwarded command names no person), a change of its text, labels,
    /// priority or stage, its place among the open cards, a reopen, and (t-6360) a person's Mark done or Send to review (`Edit::Finish`,
    /// releasing any active claim at `claim_revision` in the same durable commit). A machine's board keeps no archive (it trims its done
    /// cards), so Archive is refused. A new card past the shared board's bound is `board.full`: nothing is archived to make room. Made
    /// under the one board lock the flow driver reads, so a flow sees the change at its next pass.
    #[cfg(test)]
    pub(crate) fn edit_own_board(
        &self,
        project: &str,
        edit: agora_protocol::v1::board_edit::Edit,
        now_ms: u64,
    ) -> Result<String, agora_protocol::Error> {
        self.edit_own_board_with_release(project, edit, now_ms)
            .map(|(task_id, _)| task_id)
    }

    /// Same as [`Self::edit_own_board`], also returning any holder whose claim was released by `Edit::Finish`.
    pub(crate) fn edit_own_board_with_release(
        &self,
        project: &str,
        edit: agora_protocol::v1::board_edit::Edit,
        now_ms: u64,
    ) -> Result<(String, Option<AgentId>), agora_protocol::Error> {
        use agora_protocol::v1::board_edit::Edit;
        use agora_protocol::{Error, ErrorCode};
        let project = agora_core::fold_project_id(project);
        let project = project.as_ref();
        if matches!(edit, Edit::Archive(_)) {
            return Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "edit"));
        }
        if !self
            .mesh
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .durable_board(project)
        {
            return Err(board_unavailable(project));
        }
        let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        let boards = boards.as_mut().ok_or_else(|| board_unavailable(project))?;
        let release = if let Edit::Finish(ref finish) = edit {
            if finish.task_id.is_empty() || finish.task_id.len() > 128 {
                return Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "task_id"));
            }
            let stale =
                || Error::new(ErrorCode::TaskFinishStale).with("task_id", finish.task_id.as_str());
            let view = boards.transfer_view(project, &finish.task_id)?;
            match view.holder {
                Some(holder) => {
                    if finish.claim_revision == 0
                        || view.claim_revision != Some(finish.claim_revision)
                    {
                        return Err(stale());
                    }
                    Some(holder)
                }
                None => {
                    if finish.claim_revision != 0 {
                        return Err(stale());
                    }
                    None
                }
            }
        } else {
            None
        };
        let to_do = agora_mesh::flow_drive::put_in_to_do(&edit).map(str::to_owned);
        boards.mutate_by_person(&self.mesh, project, to_do.as_deref(), |m| {
            let actor = match &edit {
                Edit::Create(_) => {
                    m.check_shared_task_capacity(project, 1)?;
                    ""
                }
                Edit::Finish(finish) => {
                    if let Some(ref holder) = release {
                        if !m.task_release(holder, &finish.task_id) {
                            return Err(Error::new(ErrorCode::TaskFinishStale)
                                .with("task_id", finish.task_id.as_str()));
                        }
                    }
                    // Role marker (not a person id): CommandRequest / BoardEdit carries no acting user id.
                    "owner"
                }
                _ => "",
            };
            let task_id = m
                .edit_board(project, actor, edit, now_ms)?
                .as_str()
                .to_owned();
            Ok((task_id, release))
        })
    }

    /// ADR-0208: a new card on this node's own board for the request with idempotency key `key`, or the card that request already made.
    pub(crate) fn create_on_own_board_once(
        &self,
        project: &str,
        create: agora_protocol::v1::BoardTaskCreate,
        key: &str,
        now_ms: u64,
    ) -> Result<String, agora_protocol::Error> {
        use super::local_board::request_keys;
        if key.len() > request_keys::MAX_KEY {
            return Err(agora_protocol::Error::new(
                agora_protocol::ErrorCode::ProtocolInvalidMessage,
            )
            .with("field", "idempotency_key"));
        }
        let project = agora_core::fold_project_id(project);
        let project = project.as_ref();
        if !self
            .mesh
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .durable_board(project)
        {
            return Err(board_unavailable(project));
        }
        let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        let boards = boards.as_mut().ok_or_else(|| board_unavailable(project))?;
        let request = request_keys::request_of(project, key);
        boards.create_once(&self.mesh, project, &request, now_ms, |m| {
            m.check_shared_task_capacity(project, 1)?;
            let edit = agora_protocol::v1::board_edit::Edit::Create(create);
            Ok(m.edit_board(project, "", edit, now_ms)?.as_str().to_owned())
        })
    }

    /// ADR-0163 (t-6381, #1279): card `task` of `project` on this node's own board, as a window's `TaskRead` reads it
    /// ([`super::local_board::LocalBoards::own_task_read`]). `board.unavailable` for a project this board does not hold.
    pub(crate) fn read_own_board(
        &self,
        project: &str,
        task: &str,
    ) -> Result<agora_protocol::v1::TaskReadResult, agora_protocol::Error> {
        let project = agora_core::fold_project_id(project);
        let project = project.as_ref();
        let boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        boards
            .as_ref()
            .ok_or_else(|| board_unavailable(project))?
            .own_task_read(project, task)
    }

    /// ADR-0156 slice 3 (t-3205 S6): the fixed notice to the agent the owner took a task back from.
    pub(crate) fn notify_task_taken_back(&self, to: &AgentId, task: &str, now_ms: u64) {
        self.dispatches.progress.forget(to, task);
        self.mesh
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .task_taken_back_notice(to, task, now_ms);
    }

    pub(crate) fn dispatch_claim_at(
        &self,
        project: &str,
        agent: &AgentId,
        task_id: &str,
        dispatch: Option<(&[u8], [u8; 16])>,
        replace_revision: u64,
        flow: Option<[u8; 32]>,
    ) -> Result<DispatchClaim, agora_protocol::Error> {
        let project = agora_core::fold_project_id(project);
        let project = project.as_ref();
        let limits = {
            let m = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
            if m.agent_info(agent).is_none_or(|a| a.project != project) {
                return Err(agora_mesh::broker::MeshError::RecipientUnknown(
                    agent.as_str().to_string(),
                )
                .to_error(&m.limits()));
            }
            m.limits()
        };
        let local = || {
            if replace_revision != 0 || flow.is_some() {
                return Err(board_unavailable(project));
            }

            let claim = |m: &mut Mesh| {
                m.dispatch(project, agent, task_id)
                    .map(|prompt| DispatchClaim {
                        prompt,
                        shared: false,
                        anchor: None,
                        asked: None,
                    })
                    .map_err(|e| e.to_error(&limits))
            };
            let persistent = self
                .mesh
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .durable_board(project);
            if persistent {
                return self.dispatch_claim_durable(project, agent, task_id, None, &limits);
            }
            claim(&mut self.mesh.lock().unwrap_or_else(|e| e.into_inner()))
        };
        // A result from the board: its text, or the board's own refusal.
        let answer = |v: &Value| -> Result<String, agora_protocol::Error> {
            let (text, is_error) = tool_text(v).ok_or_else(|| board_unavailable(project))?;
            if is_error {
                return Err(tool_error(text).unwrap_or_else(|| board_unavailable(project)));
            }
            Ok(text.to_string())
        };
        // Only the one task (an older hub ignores `task_id` and answers the whole board; the task is found in it the same way).
        let list_args = json!({ "task_id": task_id }).to_string();
        let (route, ask_state) = self.board_route_checked(project, false, |link, done| {
            link.board(agent.as_str(), project, "task_list", &list_args, done)
        });
        let list = match route {
            BoardRoute::Local => match local() {
                Err(e)
                    if e.code == agora_protocol::ErrorCode::TaskNotFound
                        && ask_state == BoardAsk::NoAnswer =>
                {
                    return Err(board_unavailable(project));
                }
                Err(e)
                    if e.code == agora_protocol::ErrorCode::TaskNotFound
                        && ask_state == BoardAsk::NotAsked
                        && self
                            .remote
                            .lock()
                            .unwrap_or_else(|l| l.into_inner())
                            .is_some()
                        && !self
                            .mesh
                            .lock()
                            .unwrap_or_else(|l| l.into_inner())
                            .durable_board(project) =>
                {
                    match self.board_route_fresh(project, |link, done| {
                        link.board(agent.as_str(), project, "task_list", &list_args, done)
                    }) {
                        BoardRoute::Local => return Err(e),
                        BoardRoute::Unavailable => return Err(board_unavailable(project)),
                        BoardRoute::Shared(v) => answer(&v)?,
                    }
                }
                other => return other,
            },
            BoardRoute::Unavailable => return Err(board_unavailable(project)),
            BoardRoute::Shared(v) => answer(&v)?,
        };
        let tasks: Value = serde_json::from_str(&list).map_err(|_| board_unavailable(project))?;
        let task = tasks
            .as_array()
            .and_then(|ts| {
                ts.iter()
                    .find(|t| t.get("task_id").and_then(Value::as_str) == Some(task_id))
            })
            .ok_or_else(|| {
                agora_mesh::broker::MeshError::TaskUnknown(task_id.to_string()).to_error(&limits)
            })?;
        let wanted = if replace_revision == 0 {
            "open"
        } else {
            "claimed"
        };
        let status = task.get("status").and_then(Value::as_str);
        // Only a signed shared flow's referenced claim may ask the hub to reopen a reported card. The hub rechecks its ownership.
        let reported = matches!(status, Some("done" | "review"));
        let retry = flow.is_some() && dispatch.is_some() && reported;
        if status != Some(wanted) && !retry {
            return Err(
                agora_mesh::broker::MeshError::TaskNotOpen(task_id.to_string()).to_error(&limits),
            );
        }
        let text = |k: &str| {
            task.get(k)
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string()
        };
        let (title, detail) = (text("title"), text("detail"));
        let mut args = json!({ "task_id": task_id });
        // t-4725: a claim with no reference (a leader's give) asks the hub for its claim revision as a dispatched claim gets it, so a
        // give dropped later (its grant ended, its prompt never delivered) is given back on the hub's board, not left claimed there.
        if dispatch.is_none() {
            args["claim_revision_wanted"] = json!(true);
        }
        if replace_revision != 0 {
            if dispatch.is_none() {
                return Err(board_unavailable(project));
            }
            args["replace_claim_revision"] = json!(replace_revision.to_string());
        }
        let claim_args = args.to_string();
        let mut asked = None;
        let claimed = match dispatch {
            Some((reference, run)) => {
                // t-18528: a person's or a leader's give is watched as a flow's is; a transfer's claim (it replaces one) is not.
                let watch = (replace_revision == 0)
                    .then(|| self.watch_claim(project, agent, task_id, flow, reference));
                let told = watch.clone();
                let route = self.board_route(project, |link, done| {
                    if let Some(watch) = &told {
                        watch.asking();
                    }
                    let done: Box<dyn FnOnce(Result<BoardReply, BoardError>) + Send> = match told {
                        Some(watch) => Box::new(move |answer| {
                            let said = ClaimSaid::of(&answer);
                            done(answer);
                            watch.answered(said);
                        }),
                        None => done,
                    };
                    link.claim_dispatched(
                        agent.as_str(),
                        project,
                        &claim_args,
                        run,
                        reference,
                        done,
                    )
                });
                let heard = matches!(&route, BoardRoute::Shared(v) if tool_text(v).is_some());
                match watch {
                    Some(watch) if heard => asked = Some(watch.heard()),
                    Some(watch) => watch.given_up(),
                    None => {}
                }
                route
            }
            None => self.board_route(project, |link, done| {
                link.board(agent.as_str(), project, "task_claim", &claim_args, done)
            }),
        };
        let (anchor, reply, handed_on) = match claimed {
            BoardRoute::Shared(v) => {
                let reply: Value = serde_json::from_str(&answer(&v)?).unwrap_or_default();
                // ADR-0156 slice 3 (t-3205 S8b): the hub hands the task on at its last holder's checkpoint (the owner's transfer); only
                // a claim under the hub's transfer reference is answered with one.
                let handed_on = (replace_revision != 0)
                    .then(|| shared_checkpoint(&reply["checkpoint"]))
                    .flatten();
                let anchor = reply["claim_revision"]
                    .as_str()
                    .and_then(|revision| revision.parse().ok())
                    .map(|revision| crate::task_dispatch::DispatchAnchor {
                        project: project.to_owned(),
                        revision,
                        previous: None,
                    });
                (anchor, reply, handed_on)
            }
            // The hub said the project is no longer shared between the two calls: the node's broker holds it now.
            BoardRoute::Local => return local(),
            BoardRoute::Unavailable => return Err(board_unavailable(project)),
        };
        // The checkpoint goes into its own untrusted block, as on a node's own board; whether the target works in the last holder's
        // checkout is not known here, so the prompt never says it does.
        let prompt = match handed_on {
            Some(checkpoint) => agora_mesh::dispatch::build_transfer_prompt(
                project,
                task_id,
                &title,
                &detail,
                &checkpoint_note(&checkpoint),
                agora_mesh::dispatch::TransferLines::default(),
                limits.max_body_bytes,
            ),
            // Every give of a signed flow, with or without a note: a review's prompt must say that it is one (t-15676).
            None if flow.is_some() => flow_give_prompt(
                project,
                task_id,
                (&title, &detail),
                &reply,
                flow.as_ref()
                    .and_then(|hash| self.hub_statements()?.give_statement(project, hash))
                    .and_then(|statement| agora_core::flow::parse(&statement.flow).ok())
                    .as_ref(),
                limits.max_body_bytes,
            ),
            None => agora_mesh::dispatch::build_prompt_with_note(
                project,
                task_id,
                &title,
                &detail,
                reply["earlier_note"].as_str().unwrap_or_default(),
                limits.max_body_bytes,
            ),
        };
        Ok(DispatchClaim {
            prompt,
            shared: true,
            anchor,
            asked,
        })
    }

    /// ADR-0095: give back a task claimed on the node's own broker whose prompt was not sent (open again if `agent` still holds it).
    pub fn dispatch_release(&self, agent: &AgentId, task_id: &str) -> bool {
        let reason = agora_protocol::v1::DispatchFailureReason::Unspecified;
        self.dispatch_release_for(agent, task_id, None, reason, None)
    }

    /// t-15677: tries again the give-backs the board could not take (its disk full, its file held). One whose card was claimed anew,
    /// reported or moved since is forgotten; one that fails again is kept. The shared board's too (t-15782): its hub may have failed to write
    /// one, or its answer may never have come, on a link that stays up for days.
    pub(crate) fn retry_releases(&self) {
        let left = std::mem::take(&mut *self.unreleased.lock().unwrap_or_else(|e| e.into_inner()));
        for (agent, task, anchor, reason, flow) in left {
            self.dispatch_release_for(&agent, &task, Some(&anchor), reason, flow);
        }
        self.retry_shared_releases();
    }

    /// Opens the card on this node's board. With `NotDelivered` (a restart undid the give) the card's history says so, in the same commit
    /// (t-17734); a plain board in memory keeps no history.
    fn dispatch_release_for(
        &self,
        agent: &AgentId,
        task_id: &str,
        anchor: Option<&crate::task_dispatch::DispatchAnchor>,
        reason: agora_protocol::v1::DispatchFailureReason,
        dropped_flow: Option<[u8; 32]>,
    ) -> bool {
        // t-15701: what the node's next start knows of this claim.
        let given = crate::task_dispatch::Given {
            agent: agent.clone(),
            task_id: task_id.to_owned(),
            shared: false,
            anchor: anchor.cloned(),
            leader: None,
        };
        let kept = &self.dispatches().kept;
        let project = anchor.map(|a| a.project.clone()).or_else(|| {
            let mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
            mesh.agent_info(agent)
                .map(|a| a.project.clone())
                .filter(|p| mesh.durable_board(p))
        });
        if let Some(project) = project {
            if let Some(boards) = self
                .local_boards
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_mut()
            {
                if anchor
                    .is_some_and(|anchor| !boards.assignment_is_current(task_id, anchor.revision))
                {
                    kept.settled(&given);
                    return false;
                }
                let edit = anchor.map(|anchor| local_board::AnchorEdit::Restore {
                    task: task_id.to_owned(),
                    previous: anchor.previous.clone(),
                });
                let said = if reason == agora_protocol::v1::DispatchFailureReason::NotDelivered {
                    Some(boards.record_not_delivered(task_id, agent.as_str(), now_ms()))
                } else {
                    dropped_flow
                        .and_then(|flow| boards.record_dropped_give(task_id, &flow, now_ms()))
                };
                let released =
                    boards.mutate_with_anchor(&self.mesh, &project, edit.as_ref(), |m| {
                        Ok(m.task_release(agent, task_id))
                    });
                if let Some(said) = said.filter(|_| !matches!(released, Ok(true))) {
                    boards.undo_history(said);
                }
                match released {
                    Ok(released) => {
                        kept.settled(&given);
                        return released;
                    }
                    Err(error) => {
                        kept.not_taken_with_flow(&given, reason, dropped_flow);
                        crate::log_line!(
                            "local board: could not commit dispatch release: {}",
                            error.code.as_str()
                        );
                        // t-15677: its prompt is gone, so a card left claimed would wait for good: tried again, at its very claim only.
                        if let Some(anchor) = anchor {
                            let row = (
                                agent.clone(),
                                task_id.to_owned(),
                                anchor.clone(),
                                reason,
                                dropped_flow,
                            );
                            let mut left =
                                self.unreleased.lock().unwrap_or_else(|e| e.into_inner());
                            if !left.contains(&row) {
                                left.push(row);
                            }
                        }
                    }
                }
            }
            return false;
        }
        kept.settled(&given);
        self.mesh
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .task_release(agent, task_id)
    }

    /// t-12834: before a start of `agent` (never for one taken up, which keeps the path it was given): whether its socket gets a
    /// folder of its own. [`Self::register`] then serves it there.
    pub fn place_socket(&self, agent: &AgentId, own_folder: bool) -> io::Result<()> {
        crate::agent_socket::prepare(&self.dir, agent, own_folder)
    }

    /// t-12834: at the node's start: the socket folders of the agents that `ended` says ended while no node ran go.
    pub fn sweep_socket_folders(&self, ended: impl Fn(&str) -> bool) {
        crate::agent_socket::sweep(&self.dir, ended);
    }

    pub fn socket_path(&self, agent: &AgentId) -> PathBuf {
        crate::agent_socket::path(&self.dir, agent)
    }

    /// Adds the agent to the mesh and starts serving its endpoint. Returns the socket path to put in its MCP
    /// configuration.
    pub fn register(&self, info: AgentInfo) -> io::Result<PathBuf> {
        self.register_confined(info, None)
    }

    /// Like [`Self::register`] for an agent that will run confined with `identity` (ADR-0050 Amendment B on Windows): its endpoint
    /// admits exactly that identity among confined processes, so one agent cannot speak on another's connection.
    pub fn register_confined(
        &self,
        mut info: AgentInfo,
        identity: Option<&str>,
    ) -> io::Result<PathBuf> {
        info.project = agora_core::fold_project_id(&info.project).into_owned();
        let id = info.id.clone();
        let path = self.socket_path(&id);
        let until = Instant::now() + RELISTEN_WAIT;
        // #1093: an endpoint of the agent that is still closing is waited for (within the same bound): its socket file and broker
        // entry go at the end of the closing, and must not take this registration's with them.
        let serving = {
            let mut leaving = self.leaving.lock().unwrap_or_else(|e| e.into_inner());
            while leaving.contains_key(&id) {
                let rest = until.saturating_duration_since(Instant::now());
                if rest.is_zero() {
                    return Err(io::Error::new(
                        io::ErrorKind::AddrInUse,
                        "the agent's previous endpoint is still closing",
                    ));
                }
                leaving = self
                    .left
                    .wait_timeout(leaving, rest)
                    .unwrap_or_else(|e| e.into_inner())
                    .0;
            }
            // An endpoint this server still serves for the agent is in use for good; any other holder only for a moment.
            self.agents
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .contains_key(&id)
        };
        let listener = loop {
            match local_listen_agent(&path, identity) {
                Err(e)
                    if e.kind() == io::ErrorKind::AddrInUse
                        && !serving
                        && Instant::now() < until =>
                {
                    std::thread::sleep(Duration::from_millis(5));
                }
                other => break other?,
            }
        };
        listener.set_nonblocking(true)?;
        let accept_stop = listener.accept_stop()?;
        let project = info.project.clone();
        {
            let mut mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
            mesh.join(info, now_ms());
            if let Some(owner) = self.job_identity(&id) {
                mesh.bind_job_inbox(owner);
            }
            // t-6454: a card it held that the board set aside at start is its no longer.
            let mut claims = self.aside_claims.lock().unwrap_or_else(|e| e.into_inner());
            claims.retain(|(holder, task)| {
                *holder != id || {
                    mesh.task_set_aside_notice(&id, task, now_ms());
                    false
                }
            });
        }
        // ADR-0039: an agent taken up again after a node restart gets back the shared-board leases the last run renewed for it.
        self.renewals.lock().adopt(&id, &project);
        self.renewals.changed();
        let stop = Arc::new(AtomicBool::new(false));
        let typed = Arc::new(AtomicU64::new(0));
        let stands = Arc::new(AtomicU64::new(0));
        let typed_at = Arc::new(AtomicU64::new(0));
        let thread = {
            let accept_stop = accept_stop.clone();
            let typed = Arc::clone(&typed);
            let stands = Arc::clone(&stands);
            let typed_at = Arc::clone(&typed_at);
            let subtasks_agreed = Arc::clone(&self.subtasks_agreed);
            let stands_open = Arc::clone(&self.stands_open);
            let team_hub = Arc::clone(&self.team_hub);
            let take_next = Arc::clone(&self.take_next);
            let local_boards = Arc::clone(&self.local_boards);
            let board_gate = Arc::clone(&self.board_gate);
            let board_refused = Arc::clone(&self.local_board_refused);
            let launch_slot = Arc::clone(&self.shared_launch);
            let report_slot = Arc::clone(&self.state_reports);
            let suggest_slot = Arc::clone(&self.preview_suggest);
            let identities_slot = Arc::clone(&self.identities);
            let gives_slot = Arc::clone(&self.leader_gives);
            let statements_slot = Arc::clone(&self.hub_statements);
            let team_writer = Arc::clone(&self.team_writer);
            let dispatches = Arc::clone(&self.dispatches);
            let host_notices = Arc::clone(&self.host_notices);
            let machine_load = Arc::clone(&self.machine_load);
            let jobs = Arc::clone(&self.jobs);
            let inbox_wakes = Arc::clone(&self.inbox_wakes);
            let inbox_wake = Arc::clone(&self.inbox_wake);
            let (mesh, stop, agent, remote, allowed, shares, helpers, fleet, renewals) = (
                Arc::clone(&self.mesh),
                Arc::clone(&stop),
                id.clone(),
                Arc::clone(&self.remote),
                Arc::clone(&self.remote_allowed),
                Arc::clone(&self.shares),
                Arc::clone(&self.helpers),
                Arc::clone(&self.fleet),
                Arc::clone(&self.renewals),
            );
            std::thread::Builder::new()
                .name("agora-mesh-agent".into())
                .spawn(move || {
                    // Each connection with a handle to close it (F1041): a client that stops reading parks its thread in a write,
                    // where the stop flag is never looked at; closing the stream ends that write, so leaving never waits on a client.
                    let closers = Arc::new(Closers::default());
                    let mut threads: Vec<JoinHandle<()>> = Vec::new();
                    while !stop.load(Ordering::Acquire) {
                        threads.retain(|h| !h.is_finished());
                        // A connection gives its closer back itself when it ends, so open ones need no look either (t-13368): only
                        // a stop or a new connection needs attention.
                        let next = if let Some(signal) = &accept_stop {
                            listener.accept_until_stop(Duration::from_secs(5), signal)
                        } else {
                            listener.accept().map(Some)
                        };
                        match next {
                            Ok(None) => continue,
                            Ok(Some(_)) if stop.load(Ordering::Acquire) => break,
                            Ok(Some(stream)) => {
                                // ADR-0158 follow-up (agent-192's review of t-2445): at most `MAX_AGENT_CONNECTIONS` at once on
                                // one agent's socket. A connection waiting for its agent's root holds a thread until the endpoint
                                // stops, so a process could otherwise park any number of them; one past the cap is closed with
                                // nothing said, so a bridge retries it as after any drop. Not `mesh.outside_agent`: on that the
                                // agent's own bridge would stop for good, and the cap says nothing of who connected. An outsider
                                // cannot hold the slots while the agent runs (it is judged and refused at its first line); ones
                                // parked between runs are refused within a `POLL` once it runs again, and the bridge redials.
                                if closers.len() >= MAX_AGENT_CONNECTIONS {
                                    let _ = stream.shutdown();
                                    continue;
                                }
                                // No worker without a way to close it: when the handle cannot be had (no descriptors left), the
                                // connection is refused (closed at once) rather than served by a thread leaving could wait on.
                                let Ok(closer) = stream.try_clone() else {
                                    let _ = stream.shutdown();
                                    std::thread::sleep(POLL);
                                    continue;
                                };
                                // Goes with the thread, also when it panics or cannot be started.
                                let open = Closers::keep(&closers, closer);
                                let typed = Arc::clone(&typed);
                                let stands = Arc::clone(&stands);
                                let typed_at = Arc::clone(&typed_at);
                                let subtasks_agreed = Arc::clone(&subtasks_agreed);
                                let stands_open = Arc::clone(&stands_open);
                                let team_hub = Arc::clone(&team_hub);
                                let take_next = Arc::clone(&take_next);
                                let local_boards = Arc::clone(&local_boards);
                                let board_gate = Arc::clone(&board_gate);
                                let board_refused = Arc::clone(&board_refused);
                                let (mesh, stop, agent, remote, allowed, shares, fleet, renewals) = (
                                    Arc::clone(&mesh),
                                    Arc::clone(&stop),
                                    agent.clone(),
                                    Arc::clone(&remote),
                                    Arc::clone(&allowed),
                                    Arc::clone(&shares),
                                    Arc::clone(&fleet),
                                    Arc::clone(&renewals),
                                );
                                let helpers =
                                    helpers.lock().unwrap_or_else(|e| e.into_inner()).clone();
                                let launch = launch_slot
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .clone();
                                let preview = suggest_slot
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .clone();
                                let reports = report_slot
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .clone();
                                let identities = identities_slot
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .clone();
                                let team_writer = Arc::clone(&team_writer);
                                let dispatches = Arc::clone(&dispatches);
                                let host_notices = Arc::clone(&host_notices);
                                let machine_load = Arc::clone(&machine_load);
                                let jobs = Arc::clone(&jobs);
                                let inbox_wakes = Arc::clone(&inbox_wakes);
                                let inbox_wake = Arc::clone(&inbox_wake);
                                let hub_statements = statements_slot.get().cloned();
                                let leader_gives = gives_slot
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .clone();
                                if let Ok(h) = std::thread::Builder::new()
                                    .name("agora-mesh-conn".into())
                                    .spawn(move || {
                                        let _open = open;
                                        serve(
                                            stream,
                                            &agent,
                                            &mesh,
                                            &Links {
                                                remote: &remote,
                                                allowed: &allowed,
                                                shares: &shares,
                                                renewals: &renewals,
                                                fleet: &fleet,
                                                subtasks_agreed: &subtasks_agreed,
                                                team_hub: &team_hub,
                                                take_next: &take_next,
                                                local_boards: &local_boards,
                                                board_gate: &board_gate,
                                                board_refused: &board_refused,
                                                helpers,
                                                launch,
                                                reports,
                                                preview,
                                                typed: &typed,
                                                inbox_wakes: &inbox_wakes,
                                                inbox_wake: &inbox_wake,
                                                stands: &stands,
                                                typed_at: &typed_at,
                                                stands_open: &stands_open,
                                                team_writer: &team_writer,
                                                identities,
                                                leader_gives,
                                                hub_statements,
                                                dispatches: &dispatches,
                                                host_notices: &host_notices,
                                                machine_load: &machine_load,
                                                jobs: &jobs,
                                            },
                                            &stop,
                                        )
                                    })
                                {
                                    threads.push(h);
                                }
                            }
                            Err(_) => std::thread::sleep(POLL),
                        }
                    }
                    closers.close_all();
                    for h in threads {
                        let _ = h.join();
                    }
                })?
        };
        self.agents
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(
                id,
                AgentServer {
                    stop,
                    accept_stop,
                    thread: Some(thread),
                    path: path.clone(),
                    typed,
                    typed_at,
                },
            );
        Ok(path)
    }

    /// Date a person's write before a closing key can end the program (t-19343, t-19363). Only the time moves here:
    /// the count and inbox wake remain in `person_input`, after the existing write/enqueue boundary.
    pub(crate) fn person_writes(&self, agent: &AgentId) {
        if let Some(a) = self
            .agents
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(agent)
        {
            a.typed_at.store(now_ms().max(1), Ordering::Release);
        }
    }

    /// A person typed into the agent's terminal or prompted it (a window's or the terminal client's `TerminalInput` or `AgentPrompt`,
    /// never a mesh-typed prompt): every `inbox_wait` its connections have open ends at once, with what its inbox holds (`[]` when
    /// nothing), so the agent's turn ends and it reads what the person wrote (the maintainer's decision, 2026-11-27).
    pub fn person_input(&self, agent: &AgentId) {
        self.dispatches.progress.person_input(agent);
        if let Some(a) = self
            .agents
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(agent)
        {
            a.typed.fetch_add(1, Ordering::AcqRel);
            a.typed_at.store(now_ms().max(1), Ordering::Release);
            // After the count moved: a wait woken before it would find nothing and sleep on.
            self.inbox_wakes.wake(agent);
        }
    }

    /// The agent ended: it leaves the mesh (its tasks, leases and asks are given back) and its endpoint closes.
    pub fn unregister(&self, agent: &AgentId) {
        self.unregister_because(agent, "left");
    }

    /// [`Self::unregister`] saying why, for the `presence` notice the other agents of its project get: a fixed word (`finished`,
    /// `stopped`, `crashed`, `left`).
    pub fn unregister_because(&self, agent: &AgentId, reason: &'static str) {
        self.leave_as(agent, reason, None, &[]);
    }

    pub(crate) fn unregister_stopped(
        &self,
        agent: &AgentId,
        events: &[crate::supervisor::SupervisorEvent],
    ) {
        self.leave_as(agent, "stopped", None, events);
    }

    /// t-6322 (ADR-0167 Amendment B): [`Self::unregister_because`] for a run that ended by itself and may be resumed for mail: its
    /// inbox and read mark are kept until `until_ms` (`agora_mesh::broker::Mesh::leave_dormant`), and its durable copy is that of
    /// `run`, the run that ended, so it is still there after a restart of the node ([`Self::restore_dormant`]).
    pub fn go_dormant(&self, agent: &AgentId, reason: &'static str, run: [u8; 16], until_ms: u64) {
        self.leave_as(agent, reason, Some(until_ms), &[]);
        self.keep_dormant_run(agent, run);
    }

    fn keep_dormant_run(&self, agent: &AgentId, run: [u8; 16]) {
        let dormant = self
            .mesh
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_dormant(agent, now_ms());
        if !dormant {
            return;
        }
        // The run's end unbound its durable inbox (its files went, `publish_run` before the exit reaches here); bound again, the
        // writer's next pass writes the whole kept ring and its read mark.
        if let Some(store) = self
            .inbox_store
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_mut()
        {
            let _ = store.bind(agent, run);
        }
        self.hold_ended_run(agent, run);
    }

    /// t-6322 (step 2b-2b): dormant `agent`'s ADR-0109 records stay its own for `run`, the run that ended: a cross-machine handoff or
    /// task acceptance sent to that run is taken while it is dormant, and what it holds is in its kept inbox. Its end took them away
    /// (`bind_handoff_run(None)` before the exit reaches the node's loop); this puts them back.
    fn hold_ended_run(&self, agent: &AgentId, run: crate::handoff_store::Id) {
        let mut mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
        let Some(project) = mesh.dormant_project(agent) else {
            return;
        };
        let mut handoffs = self.handoffs.lock().unwrap_or_else(|e| e.into_inner());
        let mut notices = self
            .acceptance_notices
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut carried = self.carried.lock().unwrap_or_else(|e| e.into_inner());
        carried.dormant.insert(agent.clone(), run);
        let matches = |id: &str, incoming_project: &str, incoming_run: &[u8]| {
            id == agent.as_str()
                && agora_core::same_project(incoming_project, &project)
                && carried.holds(agent, incoming_run)
        };
        let mut messages = Vec::new();
        if let Some(inbox) = handoffs.as_mut() {
            inbox.runs.insert(agent.clone(), (project.clone(), run));
            messages.extend(
                inbox
                    .store
                    .records()
                    .filter(|r| {
                        let d = &r.delivery;
                        matches(&d.agent_id, &d.project_id, &d.receiver_run_id)
                    })
                    .map(|r| (r.number, handoff_message(r))),
            );
        }
        if let Some(inbox) = notices.as_mut() {
            inbox.runs.insert(agent.clone(), (project.clone(), run));
            messages.extend(
                inbox
                    .store
                    .records()
                    .filter(|r| {
                        let d = &r.delivery;
                        matches(&d.agent_id, &d.project_id, &d.receiver_run_id)
                    })
                    .map(|r| (r.number, acceptance_message(r))),
            );
        }
        mesh.restore_handoff_inbox(agent, messages.into_iter());
    }

    /// A departure without a batch of supervisor events.
    pub fn leave_ended(
        &self,
        agent: &AgentId,
        reason: &'static str,
        ledger: &crate::ledger::Ledger,
    ) {
        self.leave_ended_with_events(agent, reason, ledger, &[]);
    }

    /// t-6322 (ADR-0167 Amendment B): `agent`'s run ended (`reason`, the presence word): it goes dormant when the machine's
    /// `mesh.wake_resume` is not off, the ledger says the run ended by itself and which run it was, and the owner did not decline
    /// standby for that run; otherwise it leaves the mesh as before. The ledger has learned the end already (the exit's event is
    /// written before the supervision loop gets here). t-11462 (Amendment C point 2): a run that ended within [`PERSON_CLOSE_MS`] of
    /// the person's last input to it (a typed `exit`, `/exit` or Ctrl-D) is the person's close: the ledger keeps it as asked for,
    /// whatever the line, so it is never resumed for mail, not even after the node starts again with the line turned on.
    pub(crate) fn leave_ended_with_events(
        &self,
        agent: &AgentId,
        reason: &'static str,
        ledger: &crate::ledger::Ledger,
        events: &[crate::supervisor::SupervisorEvent],
    ) {
        let now = now_ms();
        if self.leave_paused(agent, reason, ledger) {
            return;
        }
        let typed_at = self
            .agents
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(agent)
            .map_or(0, |a| a.typed_at.load(Ordering::Acquire));
        if closed_by_person(typed_at, now)
            && ledger
                .get(agent.as_str())
                .is_some_and(|e| e.ended && e.end == crate::ledger::END_SELF)
        {
            ledger.end_by_request(agent.as_str(), now);
        }
        let notices = self.notices();
        let ended_by_itself = (notices.wake_resume() != crate::mesh_notice::WakeTerminal::Off)
            .then(|| ledger.get(agent.as_str()))
            .flatten()
            .filter(|e| e.ended && e.end == crate::ledger::END_SELF)
            .and_then(|e| e.run);
        let keep = ended_by_itself.filter(|run| !notices.standby_declined(agent, Some(*run)));
        // t-6413 (F2b): the owner turned standby off for this run, and the decline goes once the run is no longer live: the ledger
        // keeps the no, so a node's restart does not make it dormant after all.
        if ended_by_itself.is_some() && keep.is_none() {
            ledger.end_by_request(agent.as_str(), now);
        }
        self.leave_as(
            agent,
            reason,
            keep.map(|_| now.saturating_add(DORMANT_KEEP_MS)),
            events,
        );
        if let Some(run) = keep {
            self.keep_dormant_run(agent, run);
        }
    }

    /// t-6322: the dormant agents that got direct items since the last call (the resume thread's input).
    pub fn take_dormant_arrivals(&self) -> Vec<(AgentId, agora_mesh::broker::DormantArrivals)> {
        self.mesh
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take_dormant_arrivals()
    }

    /// t-6322: whether `agent` is dormant now.
    pub fn is_dormant(&self, agent: &AgentId) -> bool {
        self.mesh
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_dormant(agent, now_ms())
    }

    /// t-6322: a dormant agent's kind.
    pub fn dormant_kind(&self, agent: &AgentId) -> Option<String> {
        self.mesh
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .dormant_info(agent, now_ms())
            .map(|i| i.kind)
    }

    /// ADR-0210: files the message of a pause for `to` as the person's and gives the item's id; `None` when the agent has not joined
    /// or the person's rate is used up. It stays on this machine, so `mesh.remote` does not matter.
    pub fn pause_tell(&self, person: &str, name: &str, to: &AgentId, text: &str) -> Option<String> {
        let mut m = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
        m.deliver_person(person, name, to, text, now_ms()).ok()
    }

    /// ADR-0210: [`agora_mesh::broker::Mesh::waits_unread`].
    pub fn pause_unread(&self, agent: &AgentId, id: &str) -> bool {
        let m = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
        m.waits_unread(agent, id)
    }

    /// ADR-0210: [`agora_mesh::broker::Mesh::take_back_message`].
    pub fn pause_take_back(&self, agent: &AgentId, id: &str) -> bool {
        let mut m = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
        m.take_back_message(agent, id)
    }

    /// ADR-0210: the project of a dormant agent.
    pub fn dormant_project(&self, agent: &AgentId) -> Option<String> {
        self.mesh
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .dormant_info(agent, now_ms())
            .map(|i| i.project)
    }

    /// t-6322: the bound leader of a dormant agent's project, read as Amendment A reads a running agent's ([`Self::leaders_of`]).
    pub fn leader_of_dormant(&self, agent: &AgentId) -> Option<(String, String)> {
        let project = self
            .mesh
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .dormant_info(agent, now_ms())?
            .project;
        self.bound_leader_of(&project)
            .or_else(|| self.hub_leader_of(agent, &project))
    }

    /// t-6322: `agent` is forgotten or closed: what was kept for it while dormant goes, its durable copy too. Whether it was dormant.
    pub fn forget_dormant(&self, agent: &AgentId) -> bool {
        let Some(project) = self
            .mesh
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .dormant_project(agent)
        else {
            return false;
        };
        // Step 2b-2a: what it was handed (a task, mail) is not left waiting for nothing: its senders are told it is gone, and the tasks
        // held for it go back to the board, through the board where the board is written (as an agent's leave gives them back).
        self.tell_gone(agent, "ended");
        let was = {
            let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
            let durable = self
                .mesh
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .durable_board(&project);
            if let (Some(boards), true) = (boards.as_mut(), durable) {
                if let Err(error) = boards.mutate(&self.mesh, &project, |m| {
                    m.release_agent_claims(agent);
                    Ok(())
                }) {
                    crate::log_line!(
                        "local board: could not settle a dormant agent's claims: {}",
                        error.code.as_str()
                    );
                }
            }
            let mut mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
            mesh.release_agent_claims(agent);
            let was = mesh.forget_dormant(agent);
            mesh.restore_handoff_inbox(agent, std::iter::empty());
            // Step 2b-2b: its run that ended takes no more cross-machine records, and it carries none.
            if let Some(inbox) = self
                .handoffs
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_mut()
            {
                inbox.runs.remove(agent);
            }
            if let Some(inbox) = self
                .acceptance_notices
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_mut()
            {
                inbox.runs.remove(agent);
            }
            self.carried
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .forget(agent);
            drop(boards);
            was
        };
        if was {
            if let Some(store) = self
                .inbox_store
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_mut()
            {
                store.unbind(agent);
            }
        }
        was
    }

    /// ADR-0210 section 7: `agent`, when a pause stops it, leaves the mesh and keeps its cards on this machine's boards, its locks
    /// ([`Mesh::keep_paused`]) and its mail, that of the run that ended ([`Self::go_dormant`]). So does one whose resume from the
    /// pause failed after it had joined. `false`, and nothing done, for an agent its ledger entry names no pause of.
    pub fn leave_paused(
        &self,
        agent: &AgentId,
        reason: &'static str,
        ledger: &crate::ledger::Ledger,
    ) -> bool {
        let Some(entry) = ledger.get(agent.as_str()).filter(|e| e.pause.is_some()) else {
            return false;
        };
        let left = {
            let mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
            mesh.waits_in_a_pause(agent) && mesh.dormant_project(agent).is_some()
        };
        // The stop and the exit it caused both come here: the second one finds it done.
        if left {
            return true;
        }
        self.keep_paused(&entry);
        match entry.run {
            Some(run) => {
                let until = entry.updated_at_ms.saturating_add(DORMANT_KEEP_MS);
                self.go_dormant(agent, reason, run, until);
            }
            None => self.unregister_because(agent, reason),
        }
        true
    }

    /// A start of `agent` failed after it had joined: it leaves the mesh. One that was to go on from a pause waits in it as before.
    pub fn start_failed(&self, agent: &AgentId, ledger: &crate::ledger::Ledger) {
        if !self.leave_paused(agent, "left", ledger) {
            self.unregister(agent);
        }
    }

    /// Whether `agent` waits in a pause ([`agora_mesh::broker::Mesh::waits_in_a_pause`]).
    pub fn waits_in_a_pause(&self, agent: &AgentId) -> bool {
        let mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
        mesh.waits_in_a_pause(agent)
    }

    fn keep_paused(&self, e: &crate::ledger::Entry) {
        let project = agora_core::fold_project_id(&e.project_id);
        self.mesh
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .keep_paused(
                &AgentId::new(&e.agent_id),
                &project,
                e.updated_at_ms.saturating_add(DORMANT_KEEP_MS),
                e.updated_at_ms.saturating_add(PAUSED_LOCKS_MS),
                now_ms(),
            );
    }

    /// ADR-0210: at the node's start, before the boards settle the claims of agents that are gone: every agent that waits in a pause
    /// keeps its cards and its mail, whatever `mesh.wake_resume` says. Its locks went with the process before this one.
    pub fn restore_paused(&self, ledger: &crate::ledger::Ledger, node: &str) {
        for entry in ledger.paused() {
            self.keep_paused(&entry);
            if let Some(run) = entry.run {
                let until = entry.updated_at_ms.saturating_add(DORMANT_KEEP_MS);
                self.restore_dormant(ended_info(&entry, node), run, until);
            }
        }
    }

    /// ADR-0210: `agent` waits in no pause any more and does not run (a person stopped or forgot it, or its cards were kept long
    /// enough): what it held goes back, through the board where the board is written, and its mail goes ([`Self::forget_dormant`]).
    pub fn forget_paused(&self, agent: &AgentId) {
        if self.waits_in_a_pause(agent) {
            self.forget_dormant(agent);
        }
        let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        let (project, durable) = {
            let mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
            let Some(project) = mesh.paused_project(agent) else {
                return;
            };
            let durable = mesh.durable_board(&project);
            (project, durable)
        };
        let now = now_ms();
        if let (Some(boards), true) = (boards.as_mut(), durable) {
            if let Err(error) = boards.mutate(&self.mesh, &project, |m| {
                m.forget_paused(agent, now);
                Ok(())
            }) {
                crate::log_line!(
                    "local board: could not settle a paused agent's claims: {}",
                    error.code.as_str()
                );
            }
        }
        self.mesh
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .forget_paused(agent, now);
    }

    /// ADR-0210: gives back the cards of agents that were paused seven days ago; they stay paused.
    pub fn sweep_paused(&self) {
        let mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
        let over = mesh.expired_paused(now_ms());
        drop(mesh);
        for agent in &over {
            self.forget_paused(agent);
        }
    }

    /// t-6322 (step 2b-2a): drops each dormant agent kept past its time as [`Self::forget_dormant`] does (its senders told, what it
    /// held given back through the board). Returns how many.
    pub fn sweep_dormants(&self) -> usize {
        let expired = self
            .mesh
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .expired_dormant(now_ms());
        expired
            .iter()
            .filter(|(agent, _)| self.forget_dormant(agent))
            .count()
    }

    /// t-6322: at the node's start, before [`Self::sweep_inboxes`], with the machine's `mesh.wake_resume` not off: every agent whose
    /// last run ended by itself less than [`DORMANT_KEEP_MS`] ago (and is not running now) is dormant again ([`Self::restore_dormant`]).
    pub fn restore_dormants(&self, ledger: &crate::ledger::Ledger, node: &str, running: &[&str]) {
        let notices = self.notices();
        if notices.wake_resume() == crate::mesh_notice::WakeTerminal::Off {
            return;
        }
        let now = now_ms();
        for e in ledger.ended_by_itself(now.saturating_sub(DORMANT_KEEP_MS)) {
            let (Some(run), false) = (e.run, running.contains(&e.agent_id.as_str())) else {
                continue;
            };
            let id = AgentId::new(&e.agent_id);
            if notices.standby_declined(&id, Some(run)) {
                continue;
            }
            self.restore_dormant(
                ended_info(&e, node),
                run,
                e.updated_at_ms.saturating_add(DORMANT_KEEP_MS),
            );
        }
    }

    /// F518769: at the node's start, before [`Self::sweep_inboxes`], once the agents still running were taken up (`running`): an agent
    /// that ran when the node went and ended since was said gone to nobody, so the agents of its project that go on are told now. Only
    /// one whose run was in the mesh (its inbox file is there; the sweep takes it, so it is said once), and only when its recorded
    /// process is gone: an agent whose keeper was silent at this start (t-13472) runs on, and one with no process recorded may.
    /// `stopped`: those whose stop this start finished (t-14149); the ledger has them as ended by now, and their processes are gone.
    pub(crate) fn say_gone_while_away(
        &self,
        ledger: &crate::ledger::Ledger,
        node: &str,
        running: &[&str],
        stopped: &[crate::ledger::Entry],
    ) {
        let gone = ledger
            .interrupted()
            .into_iter()
            .filter(crate::ledger::Entry::process_gone);
        for e in gone.chain(stopped.iter().cloned()) {
            let was_in_mesh = e.run.is_some_and(|run| {
                self.inbox_store
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .as_ref()
                    .is_some_and(|s| s.knows(&run))
            });
            if running.contains(&e.agent_id.as_str()) || !was_in_mesh {
                continue;
            }
            let info = AgentInfo {
                id: AgentId::new(&e.agent_id),
                kind: e.kind.clone(),
                node: node.to_string(),
                project: agora_core::fold_project_id(&e.project_id).into_owned(),
                label: e.agent_id.clone(),
                worktree: e.folder.clone(),
                state: "idle".into(),
            };
            self.mesh
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .ended_while_away(&info, now_ms());
        }
    }

    /// t-6322: at the node's start, before [`Self::sweep_inboxes`]: `info`'s agent, whose last run `run` ended by itself, is dormant
    /// again until `until_ms` with what that run's durable inbox and read mark hold.
    pub fn restore_dormant(&self, mut info: AgentInfo, run: [u8; 16], until_ms: u64) {
        // Past its time it is not put back: unbound, its files go at the sweep.
        if until_ms <= now_ms() {
            return;
        }
        info.project = agora_core::fold_project_id(&info.project).into_owned();
        let restored = self
            .inbox_store
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_mut()
            .and_then(|s| s.bind(&info.id, run));
        let agent = info.id.clone();
        {
            let mut mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
            mesh.keep_dormant(info, until_ms);
            if let Some(restored) = restored {
                // As for a run taken up (ADR-0147): an inbox kept with no mark is taken as read.
                let newest = newest_of(&restored.messages);
                let mark = restored.mark.or(newest);
                mesh.restore_inbox(&agent, restored.messages);
                if let Some(n) = mark {
                    mesh.restore_read_mark(&agent, n);
                    restore_above(&mut mesh, &agent, restored.above.as_ref(), newest);
                }
            }
        }
        self.hold_ended_run(&agent, run);
    }

    fn leave_as(
        &self,
        agent: &AgentId,
        reason: &'static str,
        dormant_until: Option<u64>,
        events: &[crate::supervisor::SupervisorEvent],
    ) {
        self.take_next.starting_run(agent, None);
        // ADR-0039: closing the endpoint can take a while (its connections are joined); nothing of the agent is renewed meanwhile.
        self.renewals.lock().agent_leaving(agent);
        // #1093: marked as closing in the same step that takes it out of `agents`, so a registration that no longer finds it waits
        // for the end of this closing.
        let server = {
            let mut leaving = self.leaving.lock().unwrap_or_else(|e| e.into_inner());
            *leaving.entry(agent.clone()).or_insert(0) += 1;
            self.agents
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(agent)
        };
        if let Some(mut s) = server {
            s.stop.store(true, Ordering::Release);
            if let Some(signal) = &s.accept_stop {
                signal.signal();
            }
            if let Some(t) = s.thread.take() {
                let _ = t.join();
            }
            #[cfg(test)]
            {
                let pause = self
                    .pause_leaving
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .take();
                if let Some((reached, go)) = pause {
                    let _ = reached.send(());
                    let _ = go.recv();
                }
            }
            let _ = std::fs::remove_file(&s.path);
            // t-12834: the node stopping is not the agent's end: one that keeps running has rules that name this very folder.
            if !self.stop.load(Ordering::Acquire) {
                crate::agent_socket::forget(&s.path);
            }
        }
        // t-18156: only look up the local gives the supervisor says were dropped. Leave their
        // tags alone: chat_event needs them in event order, after the agent's last words.
        let mut dropped = std::collections::BTreeMap::new();
        for e in events {
            if let crate::supervisor::SupervisorEvent::PromptsDropped { agent: who, tags } = e {
                if who != agent {
                    continue;
                }
                for tag in tags {
                    if let Some(g) = self
                        .dispatches()
                        .queued_as(agent, *tag)
                        .filter(|g| !g.shared)
                    {
                        if let (Some(anchor), Some(flow)) =
                            (g.anchor, g.leader.and_then(|l| l.flow))
                        {
                            dropped.insert(g.task_id, (anchor, flow));
                        }
                    }
                }
            }
        }
        {
            let mut boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
            let project = {
                let mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
                mesh.agent_info(agent)
                    .map(|a| a.project.clone())
                    .filter(|p| mesh.durable_board(p))
            };
            if let (Some(boards), Some(project)) = (boards.as_mut(), project) {
                if let Err(error) = boards.release_ending(&self.mesh, &project, agent, &dropped) {
                    crate::log_line!(
                        "local board: could not settle an agent's claims: {}",
                        error.code.as_str()
                    );
                }
            }
            let mut mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
            match dormant_until {
                Some(until) => mesh.leave_dormant(agent, reason, now_ms(), until),
                None => mesh.leave(agent, reason, now_ms()),
            }
            drop(boards);
            if let Some(handoffs) = self
                .handoffs
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_mut()
            {
                handoffs.runs.remove(agent);
            }
            if let Some(notices) = self
                .acceptance_notices
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_mut()
            {
                notices.runs.remove(agent);
            }
            // t-6322 (step 2b-2b): an agent that leaves for good carries no run any more; a dormant one keeps them.
            if dormant_until.is_none() {
                self.carried
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .forget(agent);
            }
        }
        // ADR-0039: an agent that ended no longer has its shared-board leases renewed; the hub gives them back when it sees the
        // agent end, and at the latest they end at their TTL.
        self.renewals.lock().agent_left(agent);
        self.renewals.changed();
        let mut leaving = self.leaving.lock().unwrap_or_else(|e| e.into_inner());
        match leaving.get_mut(agent) {
            Some(n) if *n > 1 => *n -= 1,
            _ => {
                leaving.remove(agent);
            }
        }
        drop(leaving);
        self.left.notify_all();
    }

    pub fn set_state(&self, agent: &AgentId, state: &str) {
        self.mesh
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .set_state(agent, state);
    }

    /// The agent's state in UI words and who started it (ADR-0057), as the supervisor sees them now.
    pub fn observe(&self, agent: &AgentId, state: &str, parent: Option<&AgentId>) {
        let mut m = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
        m.set_state(agent, state);
        m.set_parent(agent, parent);
    }

    /// The kind of a chat agent's latest item in fixed words (`agora_mesh::awareness`), never the item's text.
    pub fn set_activity(&self, agent: &AgentId, latest: &'static str) {
        self.mesh
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .set_activity(agent, Some(latest));
    }

    /// How many files are changed in `worktree`, from the node's git status.
    pub fn set_files_changed(&self, worktree: &Path, n: u32) {
        self.mesh
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .set_files_changed(&worktree.to_string_lossy(), n);
    }

    /// ADR-0173 (t-5974): the live lease paths of `project` that may cover `changed` (paths relative to the folder looked at), asked as
    /// `agent` (an agent of this node in it) the way that agent's own `workspace_status` is routed: from this node's broker for a
    /// project that lives on this machine only (`false`; every live lease then), from the hub's board for a shared one (`true`). A
    /// shared project's leases come from the hub's `leases_covering` (t-6692: every lease covering a path asked, however many leases
    /// the project holds). A hub that does not know that tool, or one that cannot be asked it, is asked `workspace_status` as before.
    /// `None` when that cannot be told: the hub could not be asked, its answer was cut or it lists as many leases as `workspace_status`
    /// ever lists ([`agora_mesh::awareness::MAX_LEASES`]) or one it may have cut, so a path it left out may be leased. Waits for the
    /// hub at most [`BOARD_WAIT`] a call; never called on the supervision thread.
    pub fn held_leases(
        &self,
        agent: &AgentId,
        project: &str,
        changed: &[String],
        now_ms: u64,
    ) -> Option<(Vec<String>, bool)> {
        use agora_mesh::awareness::{COVER_PATHS_MAX, COVER_PATH_BYTES, LEASES_COVERING_TOOL};
        // A path the tool cannot be asked, or more paths than a few calls carry, goes the old way.
        let askable = changed.len() <= COVER_PATHS_MAX * HELD_COVER_CALLS
            && changed
                .iter()
                .all(|p| !p.is_empty() && p.len() <= COVER_PATH_BYTES && !p.contains('\0'));
        let mut covering: Option<Vec<String>> = askable.then(Vec::new);
        if let Some(found) = covering.as_mut() {
            // No changed path still asks once (an empty list), so the answer says whether the project is the hub's.
            let chunks: Vec<&[String]> = if changed.is_empty() {
                vec![changed]
            } else {
                changed.chunks(COVER_PATHS_MAX).collect()
            };
            for chunk in chunks {
                match self.board_call(
                    agent,
                    project,
                    LEASES_COVERING_TOOL,
                    &json!({"paths": chunk}),
                ) {
                    BoardRoute::Local => {
                        covering = None;
                        break;
                    }
                    BoardRoute::Shared(v) => {
                        let ok = v.get("isError").and_then(Value::as_bool) != Some(true);
                        let body = agora_mesh::mcp::tool_result_value(&v).filter(|_| ok);
                        let rows = body
                            .as_ref()
                            .filter(|b| b.get("truncated").and_then(Value::as_bool) == Some(false))
                            .and_then(|b| b.get("leases")?.as_array());
                        let Some(rows) = rows else {
                            // Cut or not understood: a path left out may be leased.
                            return None;
                        };
                        for l in rows {
                            found.push(l.get("path")?.as_str()?.to_string());
                        }
                    }
                    // An older hub refuses the tool; so does one out of reach. Today's rule asks the plain way.
                    BoardRoute::Unavailable => {
                        covering = None;
                        break;
                    }
                }
            }
        }
        if let Some(paths) = covering {
            return Some((paths, true));
        }
        match self.board_call(agent, project, "workspace_status", &json!({})) {
            BoardRoute::Local => {
                let m = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
                let paths = m
                    .live_leases(project, now_ms)
                    .into_iter()
                    .map(|(path, _, _)| path)
                    .collect();
                Some((paths, false))
            }
            BoardRoute::Shared(v) => {
                if v.get("isError").and_then(Value::as_bool) == Some(true) {
                    return None;
                }
                let v = agora_mesh::mcp::tool_result_value(&v)?;
                let leases = v.get("leases")?.as_array()?;
                if leases.len() >= agora_mesh::awareness::MAX_LEASES {
                    return None;
                }
                let mut paths = Vec::with_capacity(leases.len());
                for l in leases {
                    let path = l.get("path")?.as_str()?;
                    // The hub's view cuts a path to 512 bytes (on a character boundary): one that long may be cut.
                    if path.len() > HUB_LEASE_PATH_BYTES - 4 {
                        return None;
                    }
                    paths.push(path.to_string());
                }
                Some((paths, true))
            }
            BoardRoute::Unavailable => None,
        }
    }

    /// Audit events produced by mesh activity since the last call.
    pub fn take_events(&self) -> Vec<Body> {
        let mut mesh = self.mesh.lock().unwrap_or_else(|e| e.into_inner());
        let mut events = mesh.take_events();
        // These variants are reserved for the shared writer. Local metadata
        // is exposed through its own projection rather than forging hub events.
        events.retain(|event| match event {
            Body::TaskFieldsChanged(_) => false,
            Body::TaskChanged(task) => !mesh.durable_board(&task.project_id),
            Body::TaskReviewChanged(review) => !mesh.durable_board(&review.project_id),
            Body::TaskParentLinked(link) => !mesh.durable_board(&link.project_id),
            _ => true,
        });
        events
    }

    pub fn is_registered(&self, agent: &AgentId) -> bool {
        self.agents
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(agent)
    }
}

impl MeshServer {
    /// ADR-0169 decision 4 (t-6004 S4b-2): gives the mesh this machine's flow checks, once (a second call is ignored).
    pub fn set_flow_checks(&self, checks: Arc<crate::flow_checks::FlowChecks>) {
        let _ = self.flow_checks.set(checks);
    }

    /// This machine's flow checks, once the node set them.
    pub fn flow_checks(&self) -> Option<&Arc<crate::flow_checks::FlowChecks>> {
        self.flow_checks.get()
    }
}

impl Drop for MeshServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        // A failed startup can drop the server before set_take_next_gate.
        self.take_next
            .gate
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .starting
            .clear();
        // ADR-0169 (t-6004 S4b-2): a check still running is ended with the node, never left to run on unwatched.
        if let Some(checks) = self.flow_checks.get() {
            checks.end_all();
        }
        if let Some(t) = self.ticker.take() {
            let _ = t.join();
        }
        // The last ordinary board snapshot precedes `unregister`: a kept agent's claim survives
        // this node process even though its old broker entry is about to leave.
        self.close_board();
        // ADR-0079: what entered the inboxes since the writer's last pass is written before the agents leave the broker below.
        {
            *self.inbox_wake.0.lock().unwrap_or_else(|e| e.into_inner()) = true;
            self.inbox_wake.1.notify_all();
        }
        let writer = self
            .inbox_writer
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(w) = writer {
            let _ = w.join();
        }
        self.flush_inboxes();
        // ADR-0039: the renewal table is kept as it is now, before the agents leave below: an agent the holder keeps running is
        // taken up by the next run with its leases (the agents that really ended are told to the hub, which gives theirs back).
        self.renewals.wake.notify_all();
        let writer = self
            .renewal_writer
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(w) = writer {
            let _ = w.join();
        }
        let ids: Vec<AgentId> = self
            .agents
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .keys()
            .cloned()
            .collect();
        for id in ids {
            self.unregister(&id);
        }
    }
}

/// The open connections of one agent's socket, each with a handle to close it.
#[derive(Default)]
pub(super) struct Closers {
    next: AtomicU64,
    open: Mutex<HashMap<u64, LocalStream>>,
}

impl Closers {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<u64, LocalStream>> {
        self.open.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(super) fn keep(this: &Arc<Self>, closer: LocalStream) -> OpenConnection {
        let id = this.next.fetch_add(1, Ordering::Relaxed);
        this.lock().insert(id, closer);
        OpenConnection {
            id,
            of: Arc::clone(this),
        }
    }

    pub(super) fn len(&self) -> usize {
        self.lock().len()
    }

    pub(super) fn close_all(&self) {
        for closer in self.lock().values() {
            let _ = closer.shutdown();
        }
    }
}

/// One open connection's place in [`Closers`]: its closer, a descriptor, is given back when this is dropped.
pub(super) struct OpenConnection {
    id: u64,
    of: Arc<Closers>,
}

impl Drop for OpenConnection {
    fn drop(&mut self) {
        let _closer = self.of.lock().remove(&self.id);
    }
}

/// How often the inbox writer copies new items out of the broker and writes them.
/// ADR-0158 follow-up: the most connections served or waiting at once on one agent's mesh socket. An agent uses a few (its MCP
/// client's bridge, a hook's short report, a status-line reading); far below the threads and descriptors a node can spare per agent.
pub(super) const MAX_AGENT_CONNECTIONS: usize = 32;

const INBOX_FLUSH_EVERY: Duration = Duration::from_millis(50);

/// t-6322 (ADR-0167 Amendment B point 3): how long a run that ended by itself is kept dormant for mail after it ended.
pub const DORMANT_KEEP_MS: u64 = 7 * 24 * 60 * 60 * 1000;
/// ADR-0210 section 7: how long a paused agent's locks stay its own.
const PAUSED_LOCKS_MS: u64 = 2 * 60 * 60 * 1000;

/// t-11462 (ADR-0167 Amendment C point 2): a run that ends by itself this soon after the person's last input to it (a typed `exit`,
/// `/exit` or Ctrl-D) is the person's close, never resumed for mail.
pub const PERSON_CLOSE_MS: u64 = 10_000;

/// Whether a run that ended at `ended_ms` was closed by the person, who last typed into it or prompted it at `typed_at_ms` (0: never).
pub fn closed_by_person(typed_at_ms: u64, ended_ms: u64) -> bool {
    typed_at_ms > 0 && ended_ms.saturating_sub(typed_at_ms) <= PERSON_CLOSE_MS
}

/// The number of the newest of `messages`.
fn newest_of(messages: &[agora_mesh::broker::Message]) -> Option<u64> {
    let numbers = messages
        .iter()
        .map(|m| m.id.strip_prefix("m-")?.parse().ok());
    numbers.flatten().max()
}

/// t-15601: what was kept beside `agent`'s read mark, put back after it; with nothing kept, an older node kept the mark alone for items up
/// to `newest`.
fn restore_above(
    mesh: &mut Mesh,
    agent: &AgentId,
    above: Option<&agora_mesh::broker::Above>,
    newest: Option<u64>,
) {
    match (above, newest) {
        (Some(above), _) => mesh.restore_read_above(agent, above),
        (None, Some(newest)) => mesh.restore_mark_alone(agent, newest),
        (None, None) => {}
    }
}

/// One pass of the inbox writer: under the store's lock, the new items of each bound run are copied out of the broker (under its lock,
/// briefly, no file I/O) and then written.
/// Returns `true` when anything could not be written and should be retried on the next pass.
fn flush_inboxes(
    mesh: &Mutex<Mesh>,
    store: &Mutex<Option<crate::inbox_store::InboxStore>>,
    kept: &Mutex<KeptMail>,
) -> bool {
    // ADR-0211: the kept runs whose files went once their adopting run's whole file was written leave the kept list; taken out of the
    // store and let go of it first, so the kept list's lock is never taken under the store's.
    let (done, retry) = flush_store(mesh, store);
    if !done.is_empty() {
        let mut kept = kept.lock().unwrap_or_else(|e| e.into_inner());
        let before = kept.list.len();
        kept.list.retain(|k| {
            !done
                .iter()
                .any(|(agent, run)| k.agent == agent.as_str() && k.run() == Some(*run))
        });
        if kept.list.len() != before {
            kept.save();
        }
    }
    retry
}

/// [`flush_inboxes`] under the store's lock; gives the kept runs whose files went in this pass and whether a retry is owed.
fn flush_store(
    mesh: &Mutex<Mesh>,
    store: &Mutex<Option<crate::inbox_store::InboxStore>>,
) -> (Vec<(AgentId, [u8; 16])>, bool) {
    let mut store = store.lock().unwrap_or_else(|e| e.into_inner());
    match store.as_mut() {
        Some(s) => flush_locked(mesh, s),
        None => (Vec::new(), false),
    }
}

/// [`flush_store`] with the store's lock held.
fn flush_locked(
    mesh: &Mutex<Mesh>,
    s: &mut crate::inbox_store::InboxStore,
) -> (Vec<(AgentId, [u8; 16])>, bool) {
    let wants = s.wants();
    if wants.is_empty() {
        return (s.take_adopted_done(), false);
    }
    let (got, marks, above, passed_over) = {
        let mut m = mesh.lock().unwrap_or_else(|e| e.into_inner());
        // t-15593: with the mark, what was read above it.
        let above: Vec<_> = wants
            .iter()
            .filter_map(|w| Some((w.agent.clone(), m.read_above(&w.agent)?)))
            .collect();
        let passed_over = m.take_passed_over();
        let (got, marks): (Vec<_>, Vec<_>) = wants
            .into_iter()
            .map(|w| {
                let items = m.ordinary_after(&w.agent, if w.whole { 0 } else { w.after });
                // ADR-0147: the run's read mark, written beside its inbox (none yet for an agent not on the mesh yet).
                let mark = m.read_mark(&w.agent).map(|n| (w.agent.clone(), n));
                ((w, items), mark)
            })
            .unzip();
        (got, marks, above, passed_over)
    };
    for (agent, count) in passed_over {
        crate::log_line!(
            "mesh: {}: {count} older messages, not known to have been read, count as read; its inbox answer said so",
            agent.as_str()
        );
    }
    // ADR-0147 (verification 4): the marks first, so a crash between the two never leaves a run's inbox written without its mark (read
    // after a restart as one from before read marks: every item taken as read). A mark without the newest items is harmless.
    let marks_back = s.write_marks(marks.into_iter().flatten().collect());
    let above_back = s.write_above(above);
    #[cfg(test)]
    if CRASH_BETWEEN_MARK_AND_INBOX.with(std::cell::Cell::get) {
        panic!("a crash between the mark and the inbox");
    }
    let back = s.write(got);
    let back_any = !marks_back.is_empty() || !above_back.is_empty() || !back.is_empty();
    if back_any {
        // Files that could not be read when their runs were bound, as `bind_handoff_run` puts them back.
        let mut m = mesh.lock().unwrap_or_else(|e| e.into_inner());
        for (agent, messages) in back {
            m.restore_inbox(&agent, messages);
        }
        for (agent, n) in marks_back {
            m.restore_read_mark(&agent, n);
        }
        for (agent, above) in above_back {
            m.restore_read_above(&agent, &above);
        }
    }
    (s.take_adopted_done(), s.owes())
}

/// ADR-0211: a test's writer pass at the one moment of [`MeshServer::adopt_kept`] between the store's hand-over and the ring's: it runs
/// only if it can take the store's lock, which adoption holds (so it never runs; without that lock it would, and lose the kept items).
#[cfg(test)]
pub(crate) mod tests_hook {
    use super::*;

    thread_local! {
        pub(crate) static FLUSH_DURING_ADOPT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    pub(crate) fn during_adopt(
        mesh: &Mutex<Mesh>,
        store: &Mutex<Option<crate::inbox_store::InboxStore>>,
    ) {
        if !FLUSH_DURING_ADOPT.with(std::cell::Cell::get) {
            return;
        }
        if let Ok(mut s) = store.try_lock() {
            if let Some(s) = s.as_mut() {
                let _ = flush_locked(mesh, s);
            }
        }
    }
}

/// ADR-0156 slice 3 (t-3205 S5): a transfer on this node's own board, as its caller checked it (the target's identity and live run are
/// the caller's to prove, from the supervisor and the ledger).
pub(crate) struct BoundTransfer<'a> {
    pub(crate) project: &'a str,
    pub(crate) task: &'a str,
    pub(crate) id: [u8; 16],
    pub(crate) claim_revision: u64,
    pub(crate) target: &'a AgentId,
    pub(crate) target_identity: agora_core::team::AgentIdentity,
    pub(crate) target_run: agora_core::RunId,
    /// `owner`, or `leader:<agent>`.
    pub(crate) by: String,
    /// The owner's user id a leader acted for; empty for the owner's own transfer.
    pub(crate) for_owner: String,
    pub(crate) now_ms: u64,
    /// The target works in the holder's checkout (its prompt says the holder's uncommitted files are there).
    pub(crate) same_checkout: bool,
}

/// What a transfer did. A replay carries only the first result's claim revision.
pub(crate) struct TransferDone {
    pub(crate) claim_revision: u64,
    pub(crate) replayed: bool,
    pub(crate) checkpoint: Option<agora_core::task_transfer::TaskCheckpoint>,
    pub(crate) holder: Option<AgentId>,
    pub(crate) prompt: String,
    pub(crate) anchor: Option<crate::task_dispatch::DispatchAnchor>,
}

/// ADR-0156 slice 3 (t-3205 S8b step 2c-2): the task the hub's fixed task-moved notice names (`MeshPost` from the hub's `board`, the
/// task as its one ref, the S5 words for it), or `None` for any other post.
fn hub_task_moved<'a>(
    origin: &str,
    from_agent: &str,
    body: &str,
    refs: &'a [String],
) -> Option<&'a str> {
    hub_says(
        origin,
        from_agent,
        body,
        refs,
        agora_mesh::broker::task_moved_body,
    )
}

/// The task a fixed notice of the hub's `board` names, when it is the one with these `words`.
fn hub_says<'a>(
    origin: &str,
    from_agent: &str,
    body: &str,
    refs: &'a [String],
    words: fn(&str) -> String,
) -> Option<&'a str> {
    match refs {
        [task] if origin == "hub" && from_agent == "board" && body == words(task) => {
            Some(task.as_str())
        }
        _ => None,
    }
}

/// A transfer's reading of the card: who holds it and the checkpoint it is handed on at.
struct Ready {
    holder: AgentId,
    checkpoint: agora_core::task_transfer::TaskCheckpoint,
}

/// ADR-0156 slice 3 (t-3205 S8b): the checkpoint in the hub's answer to a transfer's claim, read within a checkpoint's bounds; `None`
/// when there is none or it does not read (the claim stands, and the prompt is a dispatch's).
fn shared_checkpoint(v: &Value) -> Option<agora_core::task_transfer::TaskCheckpoint> {
    let strings = |k: &str| -> Option<Vec<String>> {
        v[k].as_array()?
            .iter()
            .map(|s| s.as_str().map(str::to_owned))
            .collect()
    };
    agora_core::task_transfer::TaskCheckpoint::new(
        v["summary"].as_str()?,
        &strings("commits")?,
        v["branch"].as_str()?,
        &strings("paths")?,
        v["claim_revision"].as_str()?.parse().ok()?,
        v["written_at_ms"].as_u64()?,
        AgentId::new(v["holder_agent_id"].as_str()?),
    )
    .ok()
}

/// The prompt of a card a signed shared flow gave (ADR-0169 Amendment A and C, t-10570): the task, then the note of the edge that led to
/// the give and, when that edge keeps it, the failing check's output tail as untrusted data. The hub names them in its claim reply, but
/// the note is shown only if it is one of the owner's signed edge notes of the flow in force (`kept`, the statement this node keeps
/// when it is the very flow the give names), and the tail only if such an edge asks for one: a hub can choose among the owner's notes,
/// never write its own words into the prompt. `flow_reviews` is the task this one reviews, for a review a flow made. A refused review's
/// reason (`flow_review_note`, of `flow_review_task`) is another agent's text and goes in as untrusted data, as the check's output does.
/// So does why the card itself was given back before (`flow_given_back`, t-15894).
pub(crate) fn flow_give_prompt(
    project: &str,
    task_id: &str,
    (title, detail): (&str, &str),
    reply: &Value,
    kept: Option<&agora_core::flow::Flow>,
    max_bytes: usize,
) -> String {
    let said = reply["flow_note"].as_str();
    let edges = || {
        kept.into_iter()
            .flat_map(|flow| flow.steps.iter())
            .flat_map(|step| step.kind.edges())
            .map(|(_, edge)| edge)
    };
    let note = said.filter(|note| edges().any(|edge| edge.note.as_deref() == Some(*note)));
    // A note the hub said and this node refused takes its tail with it: the tail shows only under an edge the note named.
    let tail = reply["flow_check_tail"].as_str().filter(|_| {
        (said.is_none() || note.is_some())
            && edges().any(|edge| edge.tail && edge.note.as_deref() == note)
    });
    let named = |key: &str| reply[key].as_str().filter(|id| !id.is_empty());
    let refused = named("flow_review_task").zip(named("flow_review_note"));
    agora_mesh::dispatch::build_flow_prompt(
        project,
        task_id,
        title,
        detail,
        agora_mesh::dispatch::FlowExtras {
            reviews: named("flow_reviews"),
            note,
            refused,
            given_back: named("flow_given_back"),
            // ADR-0125 Amendment E: the words of the person's Return, which the hub names in its claim reply; untrusted, in a block of
            // their own.
            returned: named("returned_note"),
            tail,
        },
        max_bytes,
    )
}

/// The checkpoint as the target's prompt carries it: all of it the holder's words, put in its own untrusted block.
fn checkpoint_note(c: &agora_core::task_transfer::TaskCheckpoint) -> String {
    let mut note = format!("summary: {}\n", c.summary);
    if !c.commits.is_empty() {
        note.push_str(&format!("commits: {}\n", c.commits.join(" ")));
    }
    if !c.branch.is_empty() {
        note.push_str(&format!("branch: {}\n", c.branch));
    }
    if !c.paths.is_empty() {
        note.push_str(&format!("paths: {}\n", c.paths.join(" ")));
    }
    note
}

#[cfg(test)]
thread_local! {
    /// A test makes the flush stop (panic) between its two writes, as a crash there would.
    pub(super) static CRASH_BETWEEN_MARK_AND_INBOX: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// ADR-0173 (t-5974): the hub's `workspace_status` cuts each lease path to this many bytes.
const HUB_LEASE_PATH_BYTES: usize = 512;
/// t-6692: how many `leases_covering` calls (200 paths each) one held look makes at most.
const HELD_COVER_CALLS: usize = 5;

/// t-6321: the bound leader `(node, agent)` in a hub board's `team_status` answer; `None` when it names none, or one not bound to a run.
fn bound_leader(status: &Value) -> Option<(String, String)> {
    let l = status.get("leader")?;
    if l.get("bound").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    let node = l.get("node")?.as_str()?;
    let agent = l.get("agent")?.as_str()?;
    (!node.is_empty() && !agent.is_empty()).then(|| (node.to_string(), agent.to_string()))
}

/// ADR-0211: whether kept mail `k` still waits for a resume: its agent is interrupted on that conversation (or the node's fork of it),
/// not run by anyone, nor stopped, nor forgotten.
fn kept_waits(ledger: &crate::ledger::Ledger, k: &crate::inbox_kept::Kept) -> bool {
    ledger.get(&k.agent).is_some_and(|e| {
        e.interrupted()
            && !e.stop_asked
            && crate::inbox_kept::Keepable::of(&e).is_some_and(|now| now.same_conversation(k))
    })
}

/// The runs whose inbox files a start keeps for agents it may still take up ([`MeshServer::sweep_inboxes`], t-13655): an interrupted
/// agent's whose process is not surely gone.
fn spare_runs(ledger: &crate::ledger::Ledger) -> Vec<[u8; 16]> {
    ledger
        .interrupted()
        .iter()
        .filter(|e| !e.process_gone())
        .filter_map(|e| e.run)
        .collect()
}

/// Who the agent of an ended ledger entry was, for the mail kept for it.
fn ended_info(e: &crate::ledger::Entry, node: &str) -> AgentInfo {
    AgentInfo {
        id: AgentId::new(&e.agent_id),
        kind: e.kind.clone(),
        node: node.to_string(),
        project: e.project_id.clone(),
        label: e.agent_id.clone(),
        worktree: e.folder.clone(),
        state: "idle".into(),
    }
}
