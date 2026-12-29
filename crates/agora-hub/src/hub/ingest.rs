//! Taking events in from nodes: ingesting, reconciling, forgetting agents and nodes, node links, and writing to the store.

use super::*;

/// ADR-0073 Amendment A (t-6196): the most characters a machine's display name has.
pub const MAX_DISPLAY_NAME: usize = 64;

/// What became of the front of a node's batch ([`Hub::ingest_run`]).
pub(crate) enum IngestRun {
    Stored {
        acked: u64,
        pos: u64,
        count: u32,
    },
    /// The first event goes through [`Hub::ingest`]; the ones after it may be a run.
    Alone,
    /// So do all of them: the store is not at the number before them.
    NotNext,
}

impl Hub {
    /// Passes one payload from a node's session through the store, the view and the subscribers.
    pub fn ingest(
        &self,
        session: &mut NodeSession<impl Deref<Target = SqliteStore>>,
        payload: &[u8],
    ) -> Result<Ingest, SessionError> {
        let asked = std::time::Instant::now();
        let mut g = self.lock();
        let held = std::time::Instant::now();
        self.metrics.lock_wait.observe(held - asked);
        let outcome = self.ingest_locked(&mut g, session, payload);
        self.metrics.ingest.observe(held.elapsed());
        outcome
    }

    /// Stores the quiet events at the front of `batch` in one commit and takes them out of it (t-13731). The lock is held from before
    /// the commit until the last one is shown, so nothing the hub writes itself lands between them and no window sees one before it is
    /// stored. Nothing follows a quiet event here ([`crate::event_run::quiet`]), which is why publishing it is all there is to do.
    pub(crate) fn ingest_run(
        &self,
        session: &NodeSession<impl Deref<Target = SqliteStore>>,
        batch: &mut std::collections::VecDeque<Vec<u8>>,
    ) -> Result<IngestRun, SessionError> {
        let Some(run) = session.front_run(batch.iter()) else {
            return Ok(IngestRun::Alone);
        };
        let asked = std::time::Instant::now();
        let mut g = self.lock();
        let held = std::time::Instant::now();
        let Some(stored) = session.store_run(run)? else {
            return Ok(IngestRun::NotNext);
        };
        self.metrics.lock_wait.observe(held - asked);
        let count = stored.len();
        batch.drain(..count);
        crate::metrics::saturating_add(
            &self.metrics.events_ingested,
            u64::try_from(count).unwrap_or(u64::MAX),
        );
        let (mut acked, mut last) = (0, 0);
        for (pos, event) in stored {
            (acked, last) = (event.seq, pos);
            Self::publish(
                &mut g,
                Delivered {
                    pos,
                    event: Arc::new(event),
                },
            );
        }
        self.metrics.ingest.observe(held.elapsed());
        Ok(IngestRun::Stored {
            acked,
            pos: last,
            count: u32::try_from(count).unwrap_or(u32::MAX),
        })
    }

    /// A step added here for a kind that [`crate::event_run::quiet`] names is skipped when several of them wait together
    /// ([`Self::ingest_run`]): take the kind off that list in the same change.
    pub(super) fn ingest_locked(
        &self,
        g: &mut MutexGuard<'_, Inner>,
        session: &mut NodeSession<impl Deref<Target = SqliteStore>>,
        payload: &[u8],
    ) -> Result<Ingest, SessionError> {
        let (outcome, stored) = session.event_stored(payload, |writer, change| {
            g.view.accepts_local_board_change(writer, change)
        })?;
        if let Ingest::Applied { pos, .. } | Ingest::Resynced { pos, .. } = outcome {
            crate::metrics::saturating_add(&self.metrics.events_ingested, 1);
            // The session already decoded it successfully, so this cannot fail; stay defensive anyway.
            if let Ok(event) = Event::decode(stored.as_deref().unwrap_or(payload)) {
                let at_ms = event.at_ms;
                let (restarted, changed_agent) = match &event.body {
                    Some(Body::NodeOnline(_)) => (Some(event.producer_id.clone()), None),
                    Some(Body::AgentStarted(a)) => (
                        None,
                        Some(crate::projection::qualified(
                            &event.producer_id,
                            &a.agent_id,
                        )),
                    ),
                    Some(Body::AgentExited(a)) => (
                        None,
                        Some(crate::projection::qualified(
                            &event.producer_id,
                            &a.agent_id,
                        )),
                    ),
                    Some(Body::AgentInterrupted(a)) => (
                        None,
                        Some(crate::projection::qualified(
                            &event.producer_id,
                            &a.agent_id,
                        )),
                    ),
                    _ => (None, None),
                };
                // ADR-0210: an agent a pause stopped just now, not one said again.
                let paused_now = match &event.body {
                    Some(Body::AgentExited(a)) if a.paused => changed_agent
                        .as_ref()
                        .filter(|k| g.view.agents.get(*k).is_some_and(|v| v.paused.is_none()))
                        .cloned(),
                    _ => None,
                };
                // Read before the event is folded in: whether an agent is new, and what a decision was about.
                let audit = spawn_audit(&g.view, &event);
                let reported = super::reported_decision(&g.view, &event);
                // ADR-0088 Amendment A: a forward opened or ended; one that ended takes its port, tokens and connections with it.
                if let Some(Body::PreviewChanged(c)) = &event.body {
                    if let Some(f) = &c.forward {
                        self.previews.changed(&event.producer_id, f);
                    }
                }
                // ADR-0171 (t-5890 step 2b): a clone that ended sends no more lines to the window that asked for it.
                if let Some(Body::RepoCloneFinished(f)) = &event.body {
                    self.clone_watch.finished(&event.producer_id, &f.clone_id);
                }
                // ADR-0122: a machine that will not give a shared item to its agents says so; kept against that item's version.
                if let Some(Body::ShareItemRefused(r)) = &event.body {
                    if r.node_id == event.producer_id {
                        if let Err(e) = crate::shares::Shares::new(&self.store).refusal(
                            &event.producer_id,
                            r,
                            at_ms,
                        ) {
                            crate::log_line!(
                                "share: refusal from {} not kept: {e:?}",
                                event.producer_id
                            );
                        }
                    }
                }
                // ADR-0119 (review of step 3, finding 2): a helper with a parent on another machine joins that machine's chain only when
                // the hub sees it start new here under exactly the parent a carried start named.
                if let Some(Body::AgentStarted(st)) = &event.body {
                    if !st.parent_node_id.is_empty() {
                        let new = !g
                            .view
                            .agents
                            .contains_key(&format!("{}/{}", event.producer_id, st.agent_id));
                        let verified = self.helpers().agent_started(
                            &event.producer_id,
                            &st.agent_id,
                            &st.parent_node_id,
                            &st.parent_node_agent_id,
                            (new, &st.run_id, &st.project_id),
                            crate::server::now_ms(),
                        );
                        self.remember_task_notice_parent(verified);
                    }
                }
                // t-2128 S7b: a machine that starts an agent of a project, or finds a checkout of it, now keeps the shared team's statement.
                let keeps_statement: Option<(String, String)> = match &event.body {
                    Some(Body::AgentStarted(a)) => {
                        Some((event.producer_id.clone(), a.project_id.clone()))
                    }
                    Some(Body::CheckoutDiscovered(c)) => {
                        Some((event.producer_id.clone(), c.project_id.clone()))
                    }
                    _ => None,
                };
                // ADR-0155 (t-2931 slice 3c): the facts after which a run may have ended, and whose.
                let run_fact: Option<(String, Option<String>)> = match &event.body {
                    Some(Body::AgentStarted(a)) => {
                        Some((event.producer_id.clone(), Some(a.agent_id.clone())))
                    }
                    Some(Body::AgentExited(a)) => {
                        Some((event.producer_id.clone(), Some(a.agent_id.clone())))
                    }
                    Some(Body::AgentInterrupted(a)) => {
                        Some((event.producer_id.clone(), Some(a.agent_id.clone())))
                    }
                    Some(Body::NodeOnline(_)) => Some((event.producer_id.clone(), None)),
                    _ => None,
                };
                // ADR-0155 (the slice 2a-2 supplement's second line): a node's full statement that changed the hub's copy of a team is
                // stated again by the hub, as its own, for the windows that understand it (`send_window_event`).
                let team_before = match &event.body {
                    Some(Body::TeamChanged(c)) if c.full => {
                        let key = (
                            event.producer_id.clone(),
                            agora_core::fold_project_id(&c.project_id).into_owned(),
                        );
                        let before = g.view.teams.get(&key).cloned();
                        Some((key, c.project_id.clone(), before))
                    }
                    _ => None,
                };
                // ADR-0169 Amendment B (t-6526): a machine's flow message to the person, kept from the owner's signed statement.
                let person_message = match &event.body {
                    Some(Body::FlowPersonMessage(m)) => {
                        Some((event.producer_id.clone(), m.clone()))
                    }
                    _ => None,
                };
                Self::publish(
                    g,
                    Delivered {
                        pos,
                        event: Arc::new(event),
                    },
                );
                if let Some((producer, m)) = person_message {
                    let _ = self.node_flow_person_message(
                        &g.view,
                        &producer,
                        &m,
                        crate::server::now_ms(),
                    );
                }
                if let Some((key, project_id, before)) = team_before {
                    if let Some(after) = g.view.teams.get(&key).cloned() {
                        if Some(&after) != before.as_ref() {
                            let team = after.wire(&key.0, &project_id);
                            let restated = Body::TeamChanged(agora_protocol::v1::TeamChanged {
                                project_id,
                                local_board_node_id: key.0.clone(),
                                team_version: team.team_version,
                                upserted: team.members,
                                full: true,
                                // t-2128 S7a: with the grant in force (the owner's window alone sees it: `redact_account`).
                                grant: team.grant,
                                ..Default::default()
                            });
                            if let Err(e) = self.emit(g, restated, at_ms) {
                                crate::log_line!(
                                    "team: restatement for {} not recorded: {e:?}",
                                    key.0
                                );
                            }
                        }
                    }
                }
                // ADR-0155 (t-2931 slice 3c): a run that ended unbinds its role on a shared board's team.
                if let Some((node, agent)) = run_fact.as_ref() {
                    self.sweep_shared_runs(g, node, agent.as_deref(), at_ms);
                }
                if let Some((node, project)) = keeps_statement {
                    let project = agora_core::fold_project_id(&project).into_owned();
                    self.carry_team_statement(g, &project, Some(&node));
                }
                if let Some((who, action, node, outcome, at_ms)) = audit {
                    if crate::audit::Audit::new(self.store())
                        .record(at_ms, &who, &action, &node, &outcome)
                        .is_err()
                    {
                        self.note_lost_audit("node.event", "row_missing");
                    }
                }
                // K18: a signed decision the hub did not see through gets its marked row.
                if let Some((key, report)) = reported {
                    if crate::audit::Audit::new(self.store())
                        .reported(&key, report)
                        .is_err()
                    {
                        self.note_lost_audit("node.report", "report_missing");
                    }
                }
                if let Some(node) = restarted.as_deref() {
                    self.boards.note_restart(node);
                    for project in self.boards.loaded_projects() {
                        g.board_restarts
                            .entry(project.clone())
                            .or_default()
                            .insert(node.to_string());
                        self.reconcile_after_agent_event(g, &project, at_ms);
                    }
                } else if let Some(agent) = changed_agent {
                    if let Some(agent) = &paused_now {
                        self.keep_leases_through_pause(g, agent, crate::server::now_ms());
                    }
                    // The boards where this agent waits for a handoff, holds a claim or has its leases kept: a claim or lease kept across
                    // a restart is given back once the agent's events say that run ended (ADR-0124 decision 3, Amendments A and B).
                    let projects: std::collections::BTreeSet<_> = g
                        .handoffs
                        .values()
                        .filter(|pending| {
                            pending.receiver() == agent && self.boards.has(&pending.board_project)
                        })
                        .map(|pending| pending.board_project.clone())
                        .chain(
                            g.view
                                .agents
                                .get(&agent)
                                .map(|a| a.project_id.clone())
                                .filter(|project| {
                                    self.boards.has(project) && {
                                        let prefix = format!("{project}/");
                                        g.view
                                            .tasks
                                            .range(prefix.clone()..)
                                            .take_while(|(k, _)| k.starts_with(&prefix))
                                            .any(|(_, t)| t.owner == agent && !t.done)
                                    }
                                }),
                        )
                        // ADR-0124 Amendment B: and those that keep its leases while it is off them.
                        .chain(self.boards.keeping_leases_of(&agent))
                        .collect();
                    for project in projects {
                        self.reconcile_after_agent_event(g, &project, at_ms);
                    }
                }
            }
        }
        Ok(outcome)
    }

    /// ADR-0210 section 7: the locks of an agent a pause stopped at `now_ms` stay its own for two hours. Its node cannot renew them while it
    /// is down, so they get that end here. If it cannot be stored they end as they would have.
    fn keep_leases_through_pause(&self, g: &mut Inner, agent: &str, now_ms: u64) {
        let until = now_ms.saturating_add(crate::projection::pauses::LOCKS_KEPT_MS);
        for project in self.boards.keeping_leases_of(agent) {
            let before = self.boards.checkpoint(&project);
            let events = self.boards.end_leases_at(&project, agent, until, now_ms);
            let key = format!("board.{project}");
            let stored = events.is_empty()
                || self
                    .store_board(g, &project, &key, events, (&[], None), now_ms)
                    .is_ok();
            if !stored {
                self.boards.restore(&project, before);
                crate::log_line!("board: the locks of a paused agent in {project} not stored");
            }
        }
    }

    pub(super) fn reconcile_after_agent_event(&self, g: &mut Inner, project: &str, now_ms: u64) {
        if let Err(error) =
            self.reconcile_board_runs(g, project, &format!("board.{project}"), now_ms)
        {
            crate::log_line!("board restart reconciliation: {project}: {error}");
        }
    }

    pub(super) fn reconcile_board_runs(
        &self,
        g: &mut Inner,
        project: &str,
        key: &str,
        now_ms: u64,
    ) -> Result<(), StoreError> {
        let runs = BoardRuns::for_project(g, project, crate::server::now_ms());
        // A claim kept until now that is kept no more may be given back here, which changes the board too.
        let may_change = g.board_restarts.contains_key(project)
            || !runs.lost.is_empty()
            || self.boards.has_events(project)
            || self.boards.retain_would_drop(project, &runs.retained)
            || self
                .boards
                .lease_retention_would_drop(project, &runs.kept_leases);
        let before = may_change.then(|| self.boards.checkpoint(project));
        let events = self.board_run_changes(g, project, runs, now_ms);
        if !events.is_empty() {
            if let Err(error) = self.store_board(g, project, key, events, (&[], None), now_ms) {
                if let Some(before) = before {
                    self.boards.restore(project, before);
                }
                return Err(error);
            }
        }
        g.board_restarts.remove(project);
        Ok(())
    }

    pub(super) fn board_run_changes(
        &self,
        g: &Inner,
        project: &str,
        runs: BoardRuns,
        now_ms: u64,
    ) -> Vec<Body> {
        self.boards.reconcile_runs(
            project,
            runs.retained,
            runs.kept_leases,
            &runs.lost,
            g.board_restarts.get(project).into_iter().flatten(),
            now_ms,
        )
    }

    // Join results and legacy reverts have already happened on the node. Keep accepting them in
    // memory if the store refuses, and retry their events with the board on the next operation.
    pub(super) fn record_accepted_board_changes(
        &self,
        g: &mut Inner,
        project: &str,
        key: &str,
        events: Vec<Body>,
        now_ms: u64,
    ) {
        if !events.is_empty()
            && self
                .store_board(g, project, key, events.clone(), (&[], None), now_ms)
                .is_err()
        {
            self.boards.defer_events(project, events);
        }
    }

    /// ADR-0053: the hub stops listing a closed agent. `agent` is the hub-wide key. Refused while it runs; its earlier events stay in
    /// the store, and its tokens and cost still count.
    ///
    /// ADR-0108: the forget is then owed to the agent's node (also for an agent forgotten before, so a forget the node refused while
    /// the agent still ran there can be made again), which removes the saved conversation and the Resume offer once it hears of it
    /// (`server.rs` sends it). Returns the node and the node's own id of the agent.
    pub fn forget_agent(
        &self,
        agent: &str,
        now_ms: u64,
    ) -> Result<(String, String), agora_protocol::Error> {
        use agora_protocol::{Error, ErrorCode};
        let mut g = self.lock();
        let forgotten = match g.view.agents.get(agent) {
            None => return Err(Error::new(ErrorCode::AgentNotFound).with("agent_id", agent)),
            Some(a) if a.running => {
                return Err(Error::new(ErrorCode::AgentRunning).with("agent_id", agent))
            }
            Some(a) => a.forgotten,
        };
        if !forgotten {
            self.emit(
                &mut g,
                Body::AgentForgotten(agora_protocol::v1::AgentForgotten {
                    agent_id: agent.to_string(),
                }),
                now_ms,
            )
            .map_err(|_| Error::new(ErrorCode::Internal))?;
        }
        drop(g);
        // A node can give the id again once it forgets the agent: whoever started this one is not the next one's starter.
        self.forget_starters(|key| key == agent);
        let (node, local) = agent.split_once('/').unwrap_or((agent, ""));
        if !local.is_empty() {
            if let Err(e) = self.forgets.add(node, local) {
                // Operational log, not UI text: the hub has forgotten the agent; its node keeps the file until retention removes it.
                crate::log_line!("agent.forget: {agent}: not owed to its node: {e}");
            }
        }
        Ok((node.to_string(), local.to_string()))
    }

    /// ADR-0122: announces a shared item's change (written by the hub, no content) to every subscriber the scope lets see it.
    pub fn share_item_changed(
        &self,
        changed: agora_protocol::v1::ShareItemChanged,
        now_ms: u64,
    ) -> Result<(), agora_protocol::Error> {
        let mut g = self.lock();
        self.emit(&mut g, Body::ShareItemChanged(changed), now_ms)
            .map_err(|_| agora_protocol::Error::new(agora_protocol::ErrorCode::Internal))
    }

    /// ADR-0073: the hub stops listing an offline machine and what it ran. With `refuse_return`, every certificate enrolled under it
    /// is revoked first, so its next connection is refused until it enrolls again. History stays, and usage still counts.
    pub fn forget_node(
        &self,
        node: &str,
        refuse_return: bool,
        now_ms: u64,
    ) -> Result<(), agora_protocol::Error> {
        use agora_protocol::{Error, ErrorCode};
        let mut g = self.lock();
        // #996: a machine that left while the store refused the record is offline; it is written first so the check sees it.
        self.write_unrecorded(&mut g)
            .map_err(|_| Error::new(ErrorCode::Internal).with("incident_id", "node.forget"))?;
        match g.view.nodes.get(node) {
            None => return Err(Error::new(ErrorCode::NodeUnknown).with("node_id", node)),
            Some(n) if n.online => {
                return Err(Error::new(ErrorCode::NodeOnline).with("node_id", node))
            }
            Some(n) if n.forgotten && !refuse_return => return Ok(()),
            Some(_) => {}
        }
        if refuse_return {
            crate::enroll::Enrollment::new(self.store())
                .revoke(node, now_ms)
                .map_err(|_| Error::new(ErrorCode::Internal).with("incident_id", "node.forget"))?;
        }
        self.emit(
            &mut g,
            Body::NodeForgotten(agora_protocol::v1::NodeForgotten {
                node_id: node.to_string(),
                refused_return: refuse_return,
            }),
            now_ms,
        )
        .map_err(|_| Error::new(ErrorCode::Internal).with("incident_id", "node.forget"))?;
        // ADR-0174: nor does it refuse a team any more.
        self.clear_forgotten_refusals(&mut g, node, now_ms);
        self.forget_take_backs(&mut g, node);
        // #1150: nor are its board notices.
        if let Err(e) = self
            .store
            .remove_setting(&format!("{OWED_NOTICES_KEY}{node}"))
        {
            // Operational log, not UI text.
            crate::log_line!("node.forget: {node}: its board notices stay: {e}");
        }
        drop(g);
        self.previews.end_node(node);
        // ADR-0119 decision 12: its standing grants end; no chain is rooted at it any more (t-832 F2230).
        self.helpers().forget_node(node);
        let prefix = format!("{node}/");
        self.forget_starters(|key| key.starts_with(&prefix));
        // ADR-0108: nothing is owed to a machine the owner forgot (its files go by retention, as before).
        if let Err(e) = self.forgets.drop_node(node) {
            // Operational log, not UI text.
            crate::log_line!("node.forget: {node}: its pending forgets stay: {e}");
        }
        Ok(())
    }

    /// ADR-0073 Amendment A (t-6196): the owner's display name for `node`, online or not, its id unchanged. The name is trimmed, at most
    /// [`MAX_DISPLAY_NAME`] characters, with no control or hidden characters (`protocol.invalid_message`, `field` `display_name`); empty
    /// clears it. `node.unknown` for a machine the hub never saw, or one forgotten. The same name again writes nothing.
    pub fn rename_node(
        &self,
        node: &str,
        display_name: &str,
        now_ms: u64,
    ) -> Result<(), agora_protocol::Error> {
        use agora_protocol::{Error, ErrorCode};
        let name = display_name.trim();
        if name.chars().count() > MAX_DISPLAY_NAME
            || name
                .chars()
                .any(|c| c.is_control() || agora_core::text::is_hidden(c))
        {
            return Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "display_name"));
        }
        let mut g = self.lock();
        match g.view.nodes.get(node) {
            None => return Err(Error::new(ErrorCode::NodeUnknown).with("node_id", node)),
            Some(n) if n.forgotten => {
                return Err(Error::new(ErrorCode::NodeUnknown).with("node_id", node))
            }
            Some(n) if n.display_name == name => return Ok(()),
            Some(_) => {}
        }
        self.emit(
            &mut g,
            Body::NodeRenamed(agora_protocol::v1::NodeRenamed {
                node_id: node.to_string(),
                display_name: name.to_string(),
            }),
            now_ms,
        )
        .map_err(|_| Error::new(ErrorCode::Internal).with("incident_id", "node.rename"))
    }

    /// ADR-0157 Amendment B: the owner forgets the known folder `path` of `node`: the hub records `KnownFolderForgotten`, and its view
    /// and snapshots leave out that machine's checkouts and workspaces there until the machine announces the folder again. A folder the
    /// hub does not list for that machine is `protocol.invalid_message` with `field=path`, and one a running agent works in adds
    /// `reason=in_use`. The machine may be offline.
    pub fn forget_known_folder(
        &self,
        node: &str,
        path: &str,
        now_ms: u64,
    ) -> Result<(), agora_protocol::Error> {
        use agora_protocol::{Error, ErrorCode};
        let mut g = self.lock();
        self.write_unrecorded(&mut g).map_err(|_| {
            Error::new(ErrorCode::Internal).with("incident_id", "known_folder.forget")
        })?;
        if !g.view.knows_folder(node, path) {
            return Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "path"));
        }
        // An agent runs there: the folder exists, and its agent keeps its workspace.
        if g.view.folder_in_use(node, path) {
            return Err(Error::new(ErrorCode::ProtocolInvalidMessage)
                .with("field", "path")
                .with("reason", "in_use"));
        }
        self.emit(
            &mut g,
            Body::KnownFolderForgotten(agora_protocol::v1::KnownFolderForgotten {
                node_id: node.to_string(),
                path: path.to_string(),
            }),
            now_ms,
        )
        .map_err(|_| Error::new(ErrorCode::Internal).with("incident_id", "known_folder.forget"))?;
        Ok(())
    }

    /// A node's connection ended without it saying goodbye: record that it is offline.
    pub fn node_disconnected(&self, node: &str, now_ms: u64) -> Result<(), StoreError> {
        let mut g = self.lock();
        self.emit(
            &mut g,
            Body::NodeOffline(NodeOffline {
                node_id: node.to_string(),
            }),
            now_ms,
        )
    }

    /// ADR-0070: a node's connection is open after the handshake. Records `NodeLink { up }` and registers it with the router
    /// (commands reach it from now on) under one lock, so the log's order of presence facts is the order the connections really
    /// took turns in. Returns the registration, the node's commands and this connection's generation. Nothing the node runs is
    /// touched: a reconnect is not a process start.
    ///
    /// #957: when the fact cannot be stored, the connection is not registered and the error is returned, so the caller ends it and
    /// the node dials again (within seconds) and is recorded then. Before, the router took the node and the failure was dropped: the
    /// machine stayed connected and healthy but offline in every view, and nothing ever corrected it.
    pub fn node_link_opened(
        &self,
        node: &str,
        capabilities: Vec<String>,
        now_ms: u64,
    ) -> Result<
        (
            crate::router::Registration,
            tokio::sync::mpsc::UnboundedReceiver<crate::router::ToNode>,
            u64,
        ),
        StoreError,
    > {
        let mut g = self.lock();
        let generation = g
            .view
            .nodes
            .get(node)
            .map_or(0, |n| n.link_generation)
            .saturating_add(1);
        // ADR-0112 Amendment A: a machine is in the hub-wide view only while its latest link agreed on it. A link whose opening the
        // store refuses is not registered, and the agreement of the link before it does not stay: the machine is left out until a
        // link is recorded (review of #1205).
        let agreed = capabilities
            .iter()
            .any(|c| c == agora_protocol::handshake::FLEET_STATUS_V1);
        let opened = self.emit(
            &mut g,
            Body::NodeLink(NodeLink {
                node_id: node.to_string(),
                up: true,
                reason: NodeLinkReason::Opened as i32,
                generation,
                last_heard_ms: now_ms,
            }),
            now_ms,
        );
        if agreed && opened.is_ok() {
            g.fleet_agreed.insert(node.to_string());
        } else {
            g.fleet_agreed.remove(node);
        }
        opened?;
        // ADR-0132: what this link negotiated, of the capabilities the hub publishes. A failure to store it leaves the windows not knowing
        // (they keep their behaviour from before), never a past link's word.
        let _published = self.emit(
            &mut g,
            Body::NodeCapabilitiesChanged(agora_protocol::v1::NodeCapabilitiesChanged {
                node_id: node.to_string(),
                generation,
                capabilities: Some(agora_protocol::v1::NodeCapabilities {
                    names: crate::projection::published_capabilities(&capabilities),
                }),
            }),
            now_ms,
        );
        let (registration, commands) = self.router.register_with_capabilities(node, capabilities);
        self.replay_take_backs(&mut g, node, now_ms);
        Ok((registration, commands, generation))
    }

    /// ADR-0070: a node's connection ended (`silent`: the hub closed it after its deadline). Unregisters it and records
    /// `NodeLink { up: false }` under one lock. When a newer connection of the node had already replaced this one, the fact says
    /// `replaced` and the node stays online; otherwise the hub also records `NodeOffline`, which clients from before ADR-0070
    /// understand. `last_heard_ms` is when the hub last received anything on this connection. Returns whether this was the node's
    /// current connection (the node is offline once the facts are stored).
    ///
    /// #996: facts the store refuses are not dropped. They are kept in order and written before any later hub fact (a node that
    /// dials again is recorded down, then up) and by [`Hub::record_unrecorded`], which the server retries until the store works
    /// ([`Hub::has_unrecorded`]). Before, the failure was dropped: the router had let the node go, but every view kept the machine
    /// online until it came back or the hub restarted.
    pub fn node_link_closed(
        &self,
        registration: crate::router::Registration,
        generation: u64,
        silent: bool,
        last_heard_ms: u64,
        now_ms: u64,
    ) -> bool {
        let mut g = self.lock();
        let node = registration.node().to_string();
        let current = registration.end();
        let reason = match (current, silent) {
            (false, _) => NodeLinkReason::Replaced,
            (true, true) => NodeLinkReason::Silent,
            (true, false) => NodeLinkReason::Closed,
        };
        if current {
            g.unrecorded.push_back((
                Body::NodeOffline(NodeOffline {
                    node_id: node.clone(),
                }),
                now_ms,
            ));
        }
        g.unrecorded.push_back((
            Body::NodeLink(NodeLink {
                node_id: node,
                up: false,
                reason: reason as i32,
                generation,
                last_heard_ms,
            }),
            now_ms,
        ));
        // What the store refuses stays in `unrecorded` (see above); the caller checks `has_unrecorded`.
        let _kept = self.write_unrecorded(&mut g);
        current
    }

    /// #996: writes the presence facts the store refused before, oldest first. `Ok` when none is left.
    pub fn record_unrecorded(&self) -> Result<(), StoreError> {
        let mut g = self.lock();
        self.write_unrecorded(&mut g)
    }

    /// #996: whether presence facts the store refused are still waiting to be written.
    pub fn has_unrecorded(&self) -> bool {
        !self.lock().unrecorded.is_empty()
    }

    /// Writes the facts in `unrecorded` in order, stopping at the first the store refuses (it and the ones after it stay).
    ///
    /// A fact the store does not apply (its number is already taken, or is not the next: the hub's count of its own facts no longer
    /// matches the store's) is an error too, never dropped: it stays, the count is read again from the store, and the next
    /// attempt numbers it from there.
    pub(super) fn write_unrecorded(&self, g: &mut Inner) -> Result<(), StoreError> {
        while let Some((body, at_ms)) = g.unrecorded.front().cloned() {
            if !self.write(g, body, at_ms)? {
                let seq = g.hub_seq + 1;
                g.hub_seq = self.store.acked(RESERVED_HUB_ID)?;
                return Err(StoreError(format!(
                    "the hub's fact {seq} was not applied; the store holds {}",
                    g.hub_seq
                )));
            }
            g.unrecorded.pop_front();
        }
        Ok(())
    }

    /// Records an event the hub itself produced (as the reserved hub producer). Facts the store refused before are written first
    /// (#996), so the log keeps the order things happened in: a node's late `NodeOffline` can never land after its next `up`.
    pub(super) fn emit(&self, g: &mut Inner, body: Body, now_ms: u64) -> Result<(), StoreError> {
        self.write_unrecorded(g)?;
        self.write(g, body, now_ms).map(|_| ())
    }

    /// ADR-0086 step 4 (t-947 4d-4): records how standby machine `node_id` follows now, as the hub's own fact (`StandbyFollowingChanged`,
    /// the owner's full windows only). Called off the runtime by the replication conversation, on a change only and within its bound.
    pub(crate) fn record_standby_following(
        &self,
        node_id: &str,
        state: agora_protocol::v1::StandbyFollowing,
        now_ms: u64,
    ) -> Result<(), StoreError> {
        let mut g = self.lock();
        self.emit(
            &mut g,
            Body::StandbyFollowingChanged(agora_protocol::v1::StandbyFollowingChanged {
                node_id: node_id.to_string(),
                state: state as i32,
            }),
            now_ms,
        )
    }

    /// ADR-0086 step 4 (t-947 4d-4): at the start of serving, every standby machine last recorded as following (up to date or behind) is
    /// recorded not connected, once: no conversation survives a hub's stop, and a window replaying the log must not read a stale "up to
    /// date". A hub that stepped down writes nothing new. Returns how many it recorded.
    pub(crate) fn settle_standby_following(&self, now_ms: u64) -> Result<usize, StoreError> {
        if self.superseded().is_some() {
            return Ok(0);
        }
        let mut g = self.lock();
        let following = [
            agora_protocol::v1::StandbyFollowing::UpToDate as i32,
            agora_protocol::v1::StandbyFollowing::Behind as i32,
        ];
        let stale: Vec<String> = g
            .view
            .standby_following
            .iter()
            .filter(|(_, s)| following.contains(&s.0))
            .map(|(n, _)| n.clone())
            .collect();
        for node in &stale {
            self.emit(
                &mut g,
                Body::StandbyFollowingChanged(agora_protocol::v1::StandbyFollowingChanged {
                    node_id: node.clone(),
                    state: agora_protocol::v1::StandbyFollowing::NotConnected as i32,
                }),
                now_ms,
            )?;
        }
        Ok(stale.len())
    }

    /// ADR-0032: the SSH tunnel to machine `name` is down for `cause` and dialed again at `retry_at_ms` (`down`), or it is up (`None`).
    /// Recorded for a machine of that id only, and only when the reason (or the port held) is another one than the last: a tunnel that
    /// fails again and again for the same reason writes one event, so its `retry_at_ms` is that of the first try. A hub that stepped down
    /// writes nothing. Returns whether it recorded.
    pub fn record_ssh_tunnel(
        &self,
        name: &str,
        down: Option<(crate::ssh::Cause, u16, u64)>,
        now_ms: u64,
    ) -> Result<bool, StoreError> {
        if self.superseded().is_some() {
            return Ok(false);
        }
        let mut said = agora_protocol::v1::SshTunnelChanged {
            node_id: name.to_string(),
            ..Default::default()
        };
        if let Some((cause, port, retry_at_ms)) = down {
            said.reason = cause.word().into();
            if cause == crate::ssh::Cause::PortHeld {
                said.port = port.into();
            }
            said.retry_at_ms = retry_at_ms;
        }
        let mut g = self.lock();
        let Some(n) = g.view.nodes.get(name) else {
            return Ok(false);
        };
        let last = n.ssh_tunnel.as_ref();
        if last.map_or(("", 0), |l| (l.reason.as_str(), l.port))
            == (said.reason.as_str(), said.port)
        {
            return Ok(false);
        }
        self.emit(&mut g, Body::SshTunnelChanged(said), now_ms)?;
        Ok(true)
    }

    /// ADR-0032: at the start of serving, a reason kept for a machine this hub holds no tunnel to any more (`held`: those it does) is taken
    /// back.
    pub fn settle_ssh_tunnels(&self, held: &[&str], now_ms: u64) -> Result<(), StoreError> {
        let gone: Vec<String> = {
            let g = self.lock();
            let kept = g.view.nodes.iter().filter(|(_, n)| n.ssh_tunnel.is_some());
            let gone = kept.filter(|(id, _)| !held.contains(&id.as_str()));
            gone.map(|(id, _)| id.clone()).collect()
        };
        for id in &gone {
            self.record_ssh_tunnel(id, None, now_ms)?;
        }
        Ok(())
    }

    /// A test records the hub's own fact as the hub does.
    #[cfg(test)]
    pub(crate) fn emit_for_test(&self, body: Body, now_ms: u64) -> Result<(), StoreError> {
        let mut g = self.lock();
        self.emit(&mut g, body, now_ms)
    }

    /// Appends one hub fact and publishes it. Returns whether the store applied it (not a duplicate or a gap).
    pub(super) fn write(&self, g: &mut Inner, body: Body, now_ms: u64) -> Result<bool, StoreError> {
        let seq = g.hub_seq + 1;
        let event = Event {
            producer_id: RESERVED_HUB_ID.to_string(),
            seq,
            at_ms: now_ms,
            body: Some(body),
        };
        if let Append::Applied { pos } =
            self.store
                .append(RESERVED_HUB_ID, seq, now_ms, &event.encode_to_vec())?
        {
            g.hub_seq = seq;
            Self::publish(
                g,
                Delivered {
                    pos,
                    event: Arc::new(event),
                },
            );
            return Ok(true);
        }
        Ok(false)
    }
}
