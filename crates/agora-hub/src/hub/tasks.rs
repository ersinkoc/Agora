//! Task notices, handoffs, reviews, project notices and task pickup.

use super::*;

impl Hub {
    pub(crate) fn helper_notice_parent(
        &self,
        node: &str,
        agent: &str,
        run: &[u8],
    ) -> Option<agora_mesh::broker::ReviewParent> {
        let g = self.lock();
        let parent = g
            .view
            .agents
            .get(&crate::projection::qualified(node, agent))?;
        let run_id = parent.run_id?;
        if !parent.running || parent.forgotten || run_id.as_slice() != run {
            return None;
        }
        Some(agora_mesh::broker::ReviewParent {
            node_id: node.into(),
            agent_id: agent.into(),
            run_id,
            project_id: parent.project_id.clone(),
        })
    }

    pub(crate) fn remember_task_notice_parent(
        &self,
        verified: Option<crate::helpers::VerifiedParent>,
    ) {
        if let Some(parent) = verified {
            if let Err(error) = crate::task_notice::remember(self.store(), &parent) {
                crate::log_line!("task notice parent binding: {error}");
            }
        }
    }

    pub(super) fn bind_parent_for_report(
        &self,
        g: &Inner,
        node: &str,
        call: &v1::BoardCall,
        events: &[Body],
    ) -> Result<(), StoreError> {
        if !matches!(
            call.tool.as_str(),
            "task_complete" | agora_mesh::mcp::GITHUB_REPORT_TOOL
        ) {
            return Ok(());
        }
        let Some(change) = events.iter().find_map(|body| match body {
            Body::TaskReviewChanged(change) => Some(change),
            _ => None,
        }) else {
            return Ok(());
        };
        let Some(revision) = change
            .review
            .as_ref()
            .filter(|report| {
                report.state() == v1::TaskReviewState::Pending
                    && report.reporting_agent_id
                        == crate::projection::qualified(node, &call.from_agent)
            })
            .map(|report| report.report_revision)
        else {
            return Ok(());
        };
        let agent_key = crate::projection::qualified(node, &call.from_agent);
        let Some(run) = g
            .view
            .agents
            .get(&agent_key)
            .filter(|agent| agent.running && agent.project_id == change.project_id)
            .and_then(|agent| agent.run_id)
        else {
            return Ok(());
        };
        if let Some(parent) =
            crate::task_notice::verified_parent(self.store(), node, &call.from_agent, run)?
                .filter(|parent| parent.project_id == change.project_id && parent.node_id != node)
        {
            self.boards
                .bind_review_parent(&change.project_id, &change.task_id, revision, parent);
        }
        Ok(())
    }

    pub(crate) fn task_notice_pending(&self, id: &[u8]) -> bool {
        self.lock().task_notices.contains_key(id)
    }

    pub(crate) fn task_notice_batch(
        &self,
        now: u64,
        receipts: &std::collections::BTreeSet<Vec<u8>>,
        retry: &std::collections::BTreeMap<Vec<u8>, (u64, u64)>,
    ) -> Result<Vec<crate::task_notice::Pending>, StoreError> {
        let mut g = self.lock();
        let expired: Vec<_> = g
            .task_notices
            .values()
            .filter(|p| {
                p.notice.valid_until_ms <= now
                    || receipts.contains(&p.notice.delivery_id)
                    || p.receiver(&g.view) == Some(false)
            })
            .map(|p| (p.notice.delivery_id.clone(), p.key()))
            .collect();
        for (id, key) in expired {
            self.store.remove_setting(&key)?;
            g.task_notices.remove(&id);
        }
        let mut nodes = std::collections::BTreeSet::new();
        Ok(g.task_notices
            .values()
            .filter(|p| {
                p.ready(&g.view)
                    && retry
                        .get(&p.notice.delivery_id)
                        .is_none_or(|(at, _)| now >= *at)
                    && self.router.has_capability(
                        &p.node,
                        agora_protocol::handshake::TASK_ACCEPTANCE_NOTICE_V1,
                    )
                    && nodes.insert(p.node.clone())
            })
            .take(16)
            .cloned()
            .collect())
    }

    pub(super) fn prepare_handoff(
        &self,
        g: &Inner,
        handoff: Option<&crate::board::Handoff>,
        events: &[Body],
        now_ms: u64,
    ) -> Result<Option<crate::handoff::Pending>, agora_protocol::Error> {
        use agora_protocol::{Error, ErrorCode};
        let Some(h) = handoff.filter(|h| h.task_id.is_some() && h.to_node != h.from_node) else {
            return Ok(None);
        };
        if !self.router.is_connected(&h.to_node) {
            return Err(Error::new(ErrorCode::NodeOffline).with("node_id", h.to_node.as_str()));
        }
        if !self
            .router
            .has_capability(&h.to_node, agora_protocol::handshake::TASK_HANDOFF_V1)
        {
            return Ok(None);
        }

        let receiver = format!("{}/{}", h.to_node, h.to_agent);
        // t-6322 (step 2b-2b): a dormant receiver (its node said `resume` for it) takes it for its last run, on its own node only.
        let run = g
            .view
            .agents
            .get(&receiver)
            .filter(|agent| (agent.running || agent.dormant()) && agent.project_id == h.project_id)
            .and_then(|agent| agent.run_id)
            .ok_or_else(|| {
                Error::new(ErrorCode::MeshRecipientUnknown).with("to", receiver.as_str())
            })?;
        let internal = || Error::new(ErrorCode::Internal).with("incident_id", "board.handoff");
        let (revision, task) = events
            .iter()
            .enumerate()
            .rev()
            .find_map(|(index, body)| {
                if let Body::TaskChanged(task) = body {
                    if task.project_id == h.project_id && task.claimed_by_agent_id == receiver {
                        return Some((g.hub_seq + index as u64 + 1, task.task_id.clone()));
                    }
                }
                None
            })
            .ok_or_else(internal)?;
        let mut delivery_id = vec![0; 16];
        getrandom::getrandom(&mut delivery_id).map_err(|_| internal())?;
        if g.handoffs.contains_key(&delivery_id) {
            return Err(internal());
        }
        let giver = g
            .view
            .agents
            .get(&format!("{}/{}", h.from_node, h.from_agent));
        let giver_run = giver
            .and_then(|agent| agent.run_id)
            .map_or_else(Vec::new, |run| run.to_vec());
        let giver_started_seq = giver.map_or(0, |agent| agent.started_seq);
        let pending = crate::handoff::Pending {
            delivery: agora_protocol::v1::DeliverTaskHandoff {
                delivery_id,
                receiver_run_id: run.to_vec(),
                agent_id: h.to_agent.clone(),
                project_id: g.view.spelled_for(&h.to_node, &h.project_id).to_string(),
                task_id: task,
                summary: h.body.clone(),
                refs: h.refs.clone(),
                valid_until_ms: now_ms.saturating_add(crate::handoff::WINDOW_MS),
                sender_node: h.from_node.clone(),
                sender_agent_id: h.from_agent.clone(),
            },
            receiver_node: h.to_node.clone(),
            board_project: h.project_id.clone(),
            task_revision: revision,
            giver_run,
            giver_started_seq,
            attempted: false,
            acknowledged_while_reattaching: false,
            anchor_before: h.anchor_before.clone(),
        };
        crate::handoff::reserve(&g.handoffs, &pending)?;
        Ok(Some(pending))
    }

    pub(crate) fn pending_handoffs(
        &self,
        now_ms: u64,
        mut ready: impl FnMut(&crate::handoff::Pending) -> bool,
        limit: usize,
    ) -> Vec<crate::handoff::Pending> {
        let g = self.lock();
        g.handoffs
            .values()
            .filter(|p| Self::handoff_can_send(&g.view, p, now_ms) && ready(p))
            .take(limit)
            .cloned()
            .collect()
    }

    pub(crate) fn handoff_is_pending(&self, id: &[u8], now_ms: u64) -> bool {
        let g = self.lock();
        g.handoffs
            .get(id)
            .is_some_and(|p| Self::handoff_can_send(&g.view, p, now_ms))
    }

    pub(super) fn handoff_can_send(
        view: &View,
        pending: &crate::handoff::Pending,
        now_ms: u64,
    ) -> bool {
        pending.delivery.valid_until_ms > now_ms
            && !pending.acknowledged_while_reattaching
            && !pending.awaiting_restart_start(view)
            && view
                .handoff_deliveries
                .get(&pending.id())
                .is_some_and(|(_, status)| status.state() == DeliveryState::Pending)
    }

    /// What ends when a person takes `task` from its holder (Take back, Mark done, Send to review, a give or a transfer to another
    /// agent): every kept hand-over of it that would still be sent, with its new line. One that was never sent did not arrive; one that
    /// was may have, so its line says that it could not be confirmed and its record stays for a receipt on its way, or for the person.
    pub(super) fn kept_handoffs_ended(
        &self,
        g: &Inner,
        project: &str,
        task: &str,
        now_ms: u64,
    ) -> (Vec<Body>, Vec<crate::handoff::Pending>) {
        let (mut lines, mut never_sent) = (Vec::new(), Vec::new());
        for pending in g.handoffs.values().filter(|p| {
            p.board_project == project
                && p.delivery.task_id == task
                && g.view
                    .handoff_deliveries
                    .get(&p.id())
                    .is_some_and(|(_, status)| status.state() == DeliveryState::Pending)
        }) {
            if pending.attempted {
                lines.push(pending.status(DeliveryState::Unresolved, now_ms, ""));
            } else {
                let code = agora_protocol::ErrorCode::TaskNotOwner;
                lines.push(pending.status(DeliveryState::Failed, now_ms, code.as_str()));
                never_sent.push(pending.clone());
            }
        }
        (lines, never_sent)
    }

    /// The records of hand-overs that were never sent, in the commit that says so. The store removes one key with a commit, so the
    /// first one's goes and every other one is written as closed: should the hub stop before [`Self::drop_never_sent`], it is never sent,
    /// and the hub's next look drops it.
    pub(super) fn never_sent_closed(
        never_sent: &[crate::handoff::Pending],
    ) -> (Option<String>, Vec<(String, Vec<u8>)>) {
        let mut records = never_sent.iter();
        let removed = records.next().map(crate::handoff::Pending::key);
        let closed = records
            .map(|pending| {
                let mut closed = pending.clone();
                closed.acknowledged_while_reattaching = true;
                (closed.key(), closed.encode_to_vec())
            })
            .collect();
        (removed, closed)
    }

    /// After that commit: they leave the queue. `instead` is the key that would have been removed with it and goes now. A dispatch's
    /// record left by a crash in between says nothing: it counts only for the agent run that holds the card by it, and the next give of
    /// the card writes over it.
    pub(super) fn drop_never_sent(
        &self,
        g: &mut Inner,
        never_sent: &[crate::handoff::Pending],
        instead: Option<&str>,
    ) {
        for (index, pending) in never_sent.iter().enumerate() {
            g.handoffs.remove(&pending.delivery.delivery_id);
            let key = match (index, instead) {
                (0, Some(key)) => key.to_owned(),
                (0, None) => continue,
                _ => pending.key(),
            };
            if let Err(e) = self.store.remove_setting(&key) {
                crate::log_line!("task handoff: a record was not removed: {e}");
            }
        }
    }

    /// ADR-0131: drops the outcome rows of runs that are not running any more, in every project (called from the hub's periodic work).
    pub(crate) fn prune_pickup_outcomes(&self) -> Result<(), StoreError> {
        let g = self.lock();
        crate::task_pickup::prune_all(self.store(), |project, node, agent, run| {
            g.view
                .agents
                .get(&crate::projection::qualified(node, agent))
                .is_some_and(|a| {
                    a.running
                        && a.node_id == node
                        && a.run_id == Some(*run)
                        && agora_core::fold_project_id(&a.project_id) == project
                })
        })
    }

    pub(crate) fn expire_handoffs(
        &self,
        now_ms: u64,
        settling: impl Fn(&[u8]) -> bool,
    ) -> Result<(), StoreError> {
        self.refresh_handoff_statuses(now_ms, false, settling)
    }

    pub(super) fn refresh_handoff_statuses(
        &self,
        now_ms: u64,
        initialize: bool,
        settling: impl Fn(&[u8]) -> bool,
    ) -> Result<(), StoreError> {
        let mut g = self.lock();
        // An owner can acknowledge in the reannouncement gap. The queue entry still protects the
        // claim until the node confirms the run or its loss, even if the status has been evicted.
        let acknowledged: Vec<_> = g
            .handoffs
            .values()
            .filter(|p| p.acknowledged_while_reattaching && !p.awaiting_restart_start(&g.view))
            .cloned()
            .collect();
        for pending in acknowledged {
            let board_key = self.reconcile_handoff_board(&mut g, &pending, now_ms)?;
            self.store_handoff_result(&mut g, &pending, board_key.as_deref(), Vec::new(), now_ms)?;
            g.handoffs.remove(&pending.delivery.delivery_id);
        }
        let events: Vec<_> = g
            .handoffs
            .values()
            .filter_map(|pending| {
                let deadline = pending.delivery.valid_until_ms;
                if pending.acknowledged_while_reattaching
                    || (!initialize
                        && (deadline > now_ms || settling(&pending.delivery.delivery_id)))
                {
                    return None;
                }
                let existing = g.view.handoff_deliveries.get(&pending.id());
                if deadline <= now_ms {
                    if existing
                        .is_some_and(|(_, status)| status.state() == DeliveryState::Unresolved)
                    {
                        return None;
                    }
                    Some(pending.status(DeliveryState::Unresolved, deadline, ""))
                } else if initialize && existing.is_none() {
                    Some(pending.status(
                        DeliveryState::Pending,
                        deadline.saturating_sub(crate::handoff::WINDOW_MS),
                        "",
                    ))
                } else {
                    None
                }
            })
            .collect();
        if events.is_empty() {
            return Ok(());
        }
        self.write_unrecorded(&mut g)?;
        self.store_hub_events(&mut g, events, &[], None, now_ms)
    }

    pub(crate) fn acknowledge_task_handoff(
        &self,
        id: &str,
        now_ms: u64,
    ) -> Result<(), agora_protocol::Error> {
        use agora_protocol::{Error, ErrorCode};
        let invalid = || Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "delivery_id");
        let mut g = self.lock();
        let Some((_, status)) = g.view.handoff_deliveries.get(id) else {
            return Err(invalid());
        };
        if status.state() != DeliveryState::Unresolved {
            return Err(invalid());
        }
        if status.acknowledged {
            return Ok(());
        }
        let mut updated = status.clone();
        updated.acknowledged = true;
        updated.changed_at_ms = now_ms;
        let mut delivery_id = Vec::with_capacity(16);
        let (pairs, remainder) = id.as_bytes().as_chunks::<2>();
        if !remainder.is_empty() || pairs.len() != 16 {
            return Err(invalid());
        }
        for chunk in pairs {
            let text = std::str::from_utf8(chunk).map_err(|_| invalid())?;
            delivery_id.push(u8::from_str_radix(text, 16).map_err(|_| invalid())?);
        }
        let internal = || Error::new(ErrorCode::Internal).with("incident_id", "board.handoff");
        let mut pending = g.handoffs.get(&delivery_id).cloned().ok_or_else(invalid)?;
        let key = pending.key();
        self.write_unrecorded(&mut g).map_err(|_| internal())?;
        let deferred = pending.awaiting_restart_start(&g.view);
        let events = vec![Body::TaskHandoffDeliveryChanged(updated)];
        if deferred {
            pending.acknowledged_while_reattaching = true;
            self.store_hub_events(
                &mut g,
                events,
                &[(key.as_str(), &pending.encode_to_vec())],
                None,
                now_ms,
            )
            .map_err(|_| internal())?;
        } else {
            let board_key = self
                .reconcile_handoff_board(&mut g, &pending, now_ms)
                .map_err(|_| internal())?;
            self.store_handoff_result(&mut g, &pending, board_key.as_deref(), events, now_ms)
                .map_err(|_| internal())?;
        }
        if deferred {
            g.handoffs.insert(delivery_id, pending);
        } else {
            g.handoffs.remove(&delivery_id);
        }
        Ok(())
    }

    /// Persist intent before the wire write. After a lost response or a restart, a later error can
    /// be less trustworthy than a receipt (an older receiver may fail to read its receipt file).
    pub(crate) fn begin_handoff_attempt(
        &self,
        pending: &crate::handoff::Pending,
        now_ms: u64,
    ) -> Result<bool, StoreError> {
        let mut g = self.lock();
        let record = g
            .handoffs
            .get(&pending.delivery.delivery_id)
            .filter(|record| Self::handoff_can_send(&g.view, record, now_ms))
            .ok_or_else(|| StoreError("task handoff is no longer pending".into()))?;
        if record.attempted {
            return Ok(true);
        }
        let mut started = record.clone();
        started.attempted = true;
        self.store
            .set_setting(&started.key(), &started.encode_to_vec())?;
        g.handoffs
            .insert(started.delivery.delivery_id.clone(), started);
        Ok(false)
    }

    pub(crate) fn settle_handoff(
        &self,
        pending: &crate::handoff::Pending,
        outcome: &crate::handoff::Attempt,
        now_ms: u64,
    ) -> Result<bool, StoreError> {
        use crate::handoff::Attempt;
        let id = &pending.delivery.delivery_id;
        let mut g = self.lock();
        if *outcome == Attempt::Retry
            || g.handoffs
                .get(id)
                .is_none_or(|p| p.acknowledged_while_reattaching)
        {
            return Ok(true);
        }
        if pending.awaiting_restart_start(&g.view) {
            return Ok(false);
        }
        self.write_unrecorded(&mut g)?;
        let board_key = self.reconcile_handoff_board(&mut g, pending, now_ms)?;
        let key = pending.key();
        let status = match outcome {
            Attempt::Delivered => pending.status(DeliveryState::Delivered, now_ms, ""),
            Attempt::Rejected(code) => pending.status(DeliveryState::Failed, now_ms, code.as_str()),
            Attempt::Retry => return Ok(true),
        };
        if let (Attempt::Rejected(_), Some(board_key)) = (outcome, board_key.as_deref()) {
            let project = &pending.board_project;
            let before = self.boards.checkpoint(project);
            let mut events = self.boards.revert_tracked(pending, &g.view, now_ms);
            if !events.is_empty() {
                events.push(crate::task_anchor::change(
                    project,
                    &pending.delivery.task_id,
                    pending.anchor_before.clone(),
                ));
                events.push(status);
                if let Err(error) = self.store_board(
                    &mut g,
                    project,
                    board_key,
                    events,
                    (&[], Some(&key)),
                    now_ms,
                ) {
                    self.boards.restore(project, before);
                    return Err(error);
                }
                g.handoffs.remove(id);
                return Ok(true);
            }
        }
        self.store_handoff_result(&mut g, pending, board_key.as_deref(), vec![status], now_ms)?;
        g.handoffs.remove(id);
        Ok(true)
    }

    /// A removed reservation no longer protects a retained claim during replay. Store the board
    /// through this startup together with the result, even if reconciliation produced no events.
    pub(super) fn store_handoff_result(
        &self,
        g: &mut Inner,
        pending: &crate::handoff::Pending,
        board_key: Option<&str>,
        bodies: Vec<Body>,
        now_ms: u64,
    ) -> Result<(), StoreError> {
        let key = pending.key();
        match board_key {
            Some(board_key) => self.store_board(
                g,
                &pending.board_project,
                board_key,
                bodies,
                (&[], Some(&key)),
                now_ms,
            ),
            None => self.store_hub_events(g, bodies, &[], Some(&key), now_ms),
        }
    }

    // A receipt or acknowledgement can remove the only record that identifies the recipient run.
    // Reconcile that claim while the record is still available, including when the board is unloaded.
    pub(super) fn reconcile_handoff_board(
        &self,
        g: &mut Inner,
        pending: &crate::handoff::Pending,
        now_ms: u64,
    ) -> Result<Option<String>, StoreError> {
        let project = &pending.board_project;
        let task = format!("{project}/{}", pending.delivery.task_id);
        let still_current = |g: &Inner| {
            g.view
                .tasks
                .get(&task)
                .is_some_and(|t| t.board_revision == Some(pending.task_revision))
        };
        if !still_current(g) {
            return Ok(None);
        }
        let (key, notices) = self
            .restore_board(g, project, now_ms)
            .map_err(|error| StoreError(error.code.as_str().into()))?;
        for notice in &notices {
            crate::server::board_notice(self, notice);
        }
        self.reconcile_board_runs(g, project, &key, now_ms)?;
        Ok((still_current(g) && self.boards.has(project)).then_some(key))
    }

    /// ADR-0125 Amendment C (t-6479): the unscoped owner's switch of a shared board's Review (`TaskReviewSet`). On is what
    /// `agora hub task-review enable` does: the request is kept, and `TaskReviewEnabled` is recorded at once when the project is shared
    /// (else the hub's look records it when it becomes shared). Off removes the request and records `TaskReviewDisabled`, refused
    /// `task.review_pending` while a task of the board waits in Review and `flow.needs_review` while a flow in force asks for one: the reports and the write are judged under the hub's lock, so a
    /// report that lands meanwhile is seen. Turning on a board with Review, or off one without, changes nothing. A `folder:` id is one
    /// machine's board, whose Review is its node's policy (`board.local_review`).
    pub(crate) fn task_review_set(
        &self,
        req: &v1::TaskReviewSet,
        now_ms: u64,
    ) -> Result<(), agora_protocol::Error> {
        use agora_protocol::{Error, ErrorCode};
        let invalid = || Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "project_id");
        let raw = req.project_id.as_str();
        if raw.is_empty() || raw.len() > 4096 || raw.chars().any(char::is_control) {
            return Err(invalid());
        }
        let project = agora_core::fold_project_id(raw).into_owned();
        if project.starts_with("folder:") {
            return Err(invalid());
        }
        let internal = || Error::new(ErrorCode::Internal).with("incident_id", "task_review.set");
        let mut g = self.lock();
        let on = g.view.review_projects.contains(&project);
        if req.enabled {
            self.store
                .enable_task_review(&project)
                .map_err(|_| internal())?;
            if !on && crate::board::nodes_with(&g.view, &project).len() >= 2 {
                let body = Body::TaskReviewEnabled(v1::TaskReviewEnabled {
                    project_id: project,
                });
                self.emit(&mut g, body, now_ms).map_err(|_| internal())?;
            }
            return Ok(());
        }
        if on {
            let prefix = format!("{project}/");
            let waiting = g.view.task_reviews.iter().find_map(|(key, review)| {
                (review.state() == v1::TaskReviewState::Pending)
                    .then(|| key.strip_prefix(&prefix))
                    .flatten()
            });
            if let Some(task) = waiting {
                return Err(Error::new(ErrorCode::TaskReviewPending).with("task_id", task));
            }
            // t-15684: nor while a flow in force asks for one: its run would wait for a decision nobody can make.
            if let Some((flow, step)) = self.flow_that_needs_review(&mut g, &project, now_ms)? {
                return Err(Error::new(ErrorCode::FlowNeedsReview)
                    .with("flow", flow.as_str())
                    .with("step", step.as_str()));
            }
        }
        // The request goes first, so a failed record leaves nothing for the hub's look to turn on again.
        self.store
            .disable_task_review(&project)
            .map_err(|_| internal())?;
        if on {
            let body = Body::TaskReviewDisabled(v1::TaskReviewDisabled {
                project_id: project,
            });
            self.emit(&mut g, body, now_ms).map_err(|_| internal())?;
        }
        Ok(())
    }

    /// Publishes local administrative opt-ins once a project has a shared board.
    pub(crate) fn refresh_task_review_projects(&self, now_ms: u64) -> Result<(), StoreError> {
        let projects = self.store.requested_review_projects()?;
        if projects.is_empty() {
            return Ok(());
        }
        let mut g = self.lock();
        for project in projects {
            // ADR-0189 (and ADR-0115): a request stored under an id the view folds is the folded project's.
            let project = agora_core::fold_project_id(&project).into_owned();
            if g.view.review_projects.contains(&project) {
                continue;
            }
            if crate::board::nodes_with(&g.view, &project).len() >= 2 {
                self.emit(
                    &mut g,
                    Body::TaskReviewEnabled(agora_protocol::v1::TaskReviewEnabled {
                        project_id: project,
                    }),
                    now_ms,
                )?;
            }
        }
        Ok(())
    }

    pub(crate) fn task_review_read(
        &self,
        read: &agora_protocol::v1::TaskReviewRead,
        scope: Option<&crate::scope::Scope>,
        now_ms: u64,
    ) -> Result<agora_protocol::v1::TaskReviewReport, agora_protocol::Error> {
        use agora_protocol::{Error, ErrorCode};
        let project = agora_core::fold_project_id(&read.project_id);
        if scope.is_some_and(|scope| !scope.has_shared_project(&project)) {
            return Err(Error::new(ErrorCode::AuthForbidden).with("action", "TaskReviewRead"));
        }
        let mut g = self.lock();
        Self::review_available(&g, &project, &read.task_id, read.report_revision)?;
        let (_, notices) = self.restore_board(&mut g, &project, now_ms)?;
        for notice in &notices {
            crate::server::board_notice(self, notice);
        }
        let report = self
            .boards
            .review_report(&project, &read.task_id, read.report_revision)?;
        // A returned report can outlive its claim. Authorize its reporter, even if another agent owns the task now.
        if let Some(scope) = scope {
            let key = format!("{project}/{}", read.task_id);
            let visible = g.view.task_reviews.get(&key).is_some_and(|review| {
                review.report_revision == read.report_revision
                    && scope.shared_agent_visible(&review.reporting_agent_id, &project)
            });
            if !visible {
                return Ok(agora_protocol::v1::TaskReviewReport::default());
            }
        }
        Ok(report)
    }

    pub(crate) fn task_review_decide(
        &self,
        reviewer: &str,
        decision: &agora_protocol::v1::TaskReviewDecide,
        now_ms: u64,
    ) -> Result<(), agora_protocol::Error> {
        use agora_protocol::v1::TaskReviewDecision;
        use agora_protocol::{Error, ErrorCode};
        let accept = match decision.decision() {
            TaskReviewDecision::Accept => true,
            TaskReviewDecision::Return => false,
            TaskReviewDecision::Unspecified => {
                return Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "decision"))
            }
        };
        // ADR-0125 Amendment E: the words of a Return are kept with the report, within their bounds or not at all.
        let note = decision.return_note.as_str();
        if !agora_protocol::local_review::return_note_ok(note, decision.decision()) {
            return Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "return_note"));
        }
        let answer = match accept {
            true => agora_mesh::broker::ReviewAnswer::Accept,
            false => agora_mesh::broker::ReviewAnswer::Return { note },
        };
        let project = agora_core::fold_project_id(&decision.project_id);
        let mut g = self.lock();
        Self::review_available(&g, &project, &decision.task_id, decision.report_revision)?;
        let internal = || Error::new(ErrorCode::Internal).with("incident_id", "board.review");
        self.write_unrecorded(&mut g).map_err(|_| internal())?;
        let (key, notices) = self.restore_board(&mut g, &project, now_ms)?;
        for notice in &notices {
            crate::server::board_notice(self, notice);
        }
        self.reconcile_board_runs(&mut g, &project, &key, now_ms)
            .map_err(|_| internal())?;
        let notify = accept
            && crate::task_notice::enabled(self.store(), &project).map_err(|_| internal())?;
        // ADR-0130 Amendment B: who gave the task, when the owner turned the dispatcher's notices on and the claim's provenance is
        // verified and still names the task's owner and that agent's current run (read before the decision moves the task).
        let dispatcher = if accept {
            self.dispatcher_of(&g, &project, &decision.task_id)
        } else {
            None
        };
        let before = self.boards.checkpoint(&project);
        // t-18379: a card held behind takes the log's word first, in memory; the decision is checked against it and stored with it, and a
        // refused or empty one puts the board back.
        let behind = self.boards.is_behind(&project, &decision.task_id);
        let history = g.task_history.agents_of(&project, &decision.task_id);
        let held = behind
            && self
                .boards
                .adopt(&g.view, &project, &decision.task_id, history);
        if behind && !held {
            self.boards.restore(&project, before);
            return Err(Error::new(ErrorCode::TaskNotOpen)
                .with("task_id", decision.task_id.as_str())
                .with("reason", "behind"));
        }
        let decided = self.boards.review_decide(
            &project,
            &decision.task_id,
            decision.report_revision,
            reviewer,
            answer,
            now_ms,
            !accept && self.flow_keeps_returned(&project, &decision.task_id),
        );
        let events = match decided {
            Ok(events) if !events.is_empty() => events,
            Ok(_) => {
                if held {
                    self.boards.restore(&project, before);
                }
                return Ok(());
            }
            Err(e) => {
                if held {
                    self.boards.restore(&project, before);
                }
                return Err(e);
            }
        };
        let mut pending = notify
            .then(|| {
                let parent = self.boards.review_parent(
                    &project,
                    &decision.task_id,
                    decision.report_revision,
                )?;
                let pending = crate::task_notice::Pending::new(
                    &parent,
                    &decision.task_id,
                    decision.report_revision,
                    now_ms,
                );
                (parent.project_id == project && pending.receiver(&g.view) == Some(true))
                    .then_some(pending)
            })
            .flatten();
        if pending
            .as_ref()
            .is_some_and(|notice| !crate::task_notice::room_for(&g.task_notices, notice))
        {
            crate::log_line!("task acceptance notice skipped: queue full");
            pending = None;
        }
        let mut settings: Vec<(String, Vec<u8>)> = pending
            .as_ref()
            .map(|queued| (queued.key(), queued.encode_to_vec()))
            .into_iter()
            .collect();
        // ADR-0130: the channel notice, kept in the acceptance's own transaction with a hint for windows to read again.
        let mut events = events;
        // Review, once on, stays on: the project must still be shared (on two machines or more) for a notice.
        let shared = crate::board::nodes_with(&g.view, &project).len() >= 2;
        let channel = if accept && shared {
            match crate::project_notice::pending(
                self.store(),
                &project,
                &decision.task_id,
                decision.report_revision,
                now_ms,
            ) {
                Ok(channel) => channel,
                Err(_) => {
                    self.boards.restore(&project, before);
                    return Err(internal());
                }
            }
        } else {
            None
        };
        let personal = dispatcher.filter(|_| shared).map(|(user, by_leader)| {
            let row = crate::project_notice::personal_pending(
                &project,
                &decision.task_id,
                decision.report_revision,
                now_ms,
                &user,
                by_leader,
            );
            (user, row)
        });
        if let Some((_, row)) = personal.clone() {
            settings.push(row);
        }
        if let Some(notice) = channel.clone() {
            settings.push(notice);
            events.push(Body::ProjectNoticesChanged(
                agora_protocol::v1::ProjectNoticesChanged {
                    project_id: project.to_string(),
                },
            ));
        }
        if self
            .store_board(
                &mut g,
                &project,
                &key,
                events,
                (settings.as_slice(), None),
                now_ms,
            )
            .is_err()
        {
            self.boards.restore(&project, before);
            return Err(internal());
        }
        let aged_ms = self.notices_aged_ms(now_ms);
        if channel.is_some() {
            if let Err(e) = crate::project_notice::prune(self.store(), &project, aged_ms) {
                crate::log_line!("project notices not pruned: {e:?}");
            }
        }
        // ADR-0130 Amendment B: the claim's provenance is spent (accepted) or no longer the task's (returned to the Backlog).
        if let Err(e) = crate::dispatch_ref::forget(self.store(), &project, &decision.task_id) {
            crate::log_line!("dispatch provenance not forgotten: {e:?}");
        }
        if let Some((user, _)) = personal {
            if let Err(e) = crate::project_notice::personal_prune(self.store(), &user, aged_ms) {
                crate::log_line!("personal notices not pruned: {e:?}");
            }
            self.raise_personal_hint(&user);
        }
        if let Some(pending) = pending {
            g.task_notices
                .insert(pending.notice.delivery_id.clone(), pending);
        }
        Ok(())
    }

    /// One active shared-board task per stable GitHub item. The association and the task commit together.
    pub(crate) fn github_investigate(
        &self,
        req: &agora_protocol::v1::ProjectGitHubInvestigate,
        now_ms: u64,
    ) -> Result<String, agora_protocol::Error> {
        use agora_protocol::v1::GitHubItemKind;
        use agora_protocol::{Error, ErrorCode};
        use sha2::{Digest, Sha256};
        let invalid =
            |field: &str| Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field);
        if req.project_id.is_empty()
            || req.project_id.len() > 512
            || req.repository_id == 0
            || req.number == 0
        {
            return Err(invalid("item"));
        }
        let project = agora_core::fold_project_id(&req.project_id);
        let mut guard = self.lock();
        let bound = guard.view.github_project(&project, |_| true);
        let summary = bound
            .summary
            .filter(|s| s.repository_id == req.repository_id && !s.repository.is_empty())
            .ok_or_else(|| {
                Error::new(ErrorCode::BoardUnavailable).with("project_id", project.as_ref())
            })?;
        let (items, suffix) = match req.kind() {
            GitHubItemKind::PullRequest => (summary.pull_requests, "pull"),
            GitHubItemKind::Issue => (summary.issues, "issues"),
            GitHubItemKind::Unspecified => return Err(invalid("kind")),
        };
        if !items.iter().any(|entry| entry.number == req.number) {
            return Err(invalid("number"));
        }
        let association_of = |id: &str| {
            let digest = Sha256::digest(format!(
                "{}\0{}\0{suffix}\0{}",
                id, req.repository_id, req.number
            ));
            format!(
                "github.investigation.{}",
                crate::sshsig::base64_encode(&digest)
            )
        };
        let association = association_of(&project);
        let internal =
            || Error::new(ErrorCode::Internal).with("incident_id", "github.investigation");
        let (board_key, notices) = self.restore_board(&mut guard, &project, now_ms)?;
        for notice in &notices {
            crate::server::board_notice(self, notice);
        }
        if !self
            .boards
            .github_board_ready(&guard.view, &project, now_ms)
        {
            return Err(
                Error::new(ErrorCode::BoardUnavailable).with("project_id", project.as_ref())
            );
        }
        self.reconcile_board_runs(&mut guard, &project, &board_key, now_ms)
            .map_err(|_| internal())?;
        if let Some(id) = self.store.setting(&association).map_err(|_| internal())? {
            let id = String::from_utf8(id).map_err(|_| internal())?;
            if guard
                .view
                .tasks
                .get(&format!("{project}/{id}"))
                .is_some_and(|task| !task.done)
            {
                return Ok(id);
            }
        }
        // ADR-0189: an item's task opened before the project's repository moved is associated under a former id. It is the item's
        // task under the project's id while it is open and its kept source names this item (a merged board may number tasks anew).
        for former in agora_core::former_ids(&project) {
            let Some(id) = self
                .store
                .setting(&association_of(&former))
                .map_err(|_| internal())?
            else {
                continue;
            };
            let id = String::from_utf8(id).map_err(|_| internal())?;
            let same_item = self
                .github_investigation_source(&project, &id)
                .map_err(|_| internal())?
                .is_some_and(|s| {
                    s.repository_id == req.repository_id
                        && s.number == req.number
                        && s.kind == req.kind
                });
            if same_item
                && guard
                    .view
                    .tasks
                    .get(&format!("{project}/{id}"))
                    .is_some_and(|task| !task.done)
            {
                return Ok(id);
            }
        }
        let before = self.boards.checkpoint(&project);
        let reference = format!("{}#{}", summary.repository, req.number);
        let url = format!(
            "https://github.com/{}/{suffix}/{}",
            summary.repository, req.number
        );
        let task = self
            .boards
            .github_investigation(&guard.view, &project, &reference, &url);
        let (id, events) = match task {
            Ok(task) => task,
            Err(e) => {
                self.boards.restore(&project, before);
                return Err(e);
            }
        };
        let source = agora_protocol::v1::ProjectGitHubInvestigate {
            project_id: project.to_string(),
            ..req.clone()
        };
        let settings = [
            (association, id.as_bytes().to_vec()),
            (
                format!("github.investigation.source.{project}/{id}"),
                source.encode_to_vec(),
            ),
        ];
        if self
            .store_board(
                &mut guard,
                &project,
                &board_key,
                events,
                (&settings, None),
                now_ms,
            )
            .is_err()
        {
            self.boards.restore(&project, before);
            return Err(internal());
        }
        Ok(id)
    }

    /// ADR-0130: the owner saves a project's channel-notice settings. A channel that is not one is refused (`protocol.invalid_message`,
    /// field `channel`).
    pub(crate) fn project_notices_set(
        &self,
        set: &agora_protocol::v1::ProjectNoticesSettingsSet,
    ) -> Result<(), agora_protocol::Error> {
        use agora_protocol::{Error, ErrorCode};
        let project = agora_core::fold_project_id(&set.project_id).into_owned();
        if project.is_empty() {
            return Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "project_id"));
        }
        match crate::project_notice::set_settings(self.store(), set, &project) {
            Ok(Ok(())) => Ok(()),
            Ok(Err(field)) => {
                Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field))
            }
            Err(_) => {
                Err(Error::new(ErrorCode::Internal).with("incident_id", "project_notices.set"))
            }
        }
    }

    /// ADR-0130: a project's channel-notice settings, and whether notices are written now (`review_off` while Review is off there).
    pub(crate) fn project_notices_get(
        &self,
        project_id: &str,
    ) -> Result<agora_protocol::v1::ProjectNoticesSettings, agora_protocol::Error> {
        use agora_protocol::{Error, ErrorCode};
        let project = agora_core::fold_project_id(project_id).into_owned();
        let mut s = crate::project_notice::settings(self.store(), &project).map_err(|_| {
            Error::new(ErrorCode::Internal).with("incident_id", "project_notices.get")
        })?;
        let (review, shared) = {
            let g = self.lock();
            (
                g.view.review_projects.contains(&project),
                crate::board::nodes_with(&g.view, &project).len() >= 2,
            )
        };
        s.active = review && shared && !s.channel.is_empty();
        if !review {
            s.inactive_reason = "review_off".into();
        } else if !shared {
            s.inactive_reason = "not_shared".into();
        }
        Ok(s)
    }

    /// ADR-0131: the owner saves a project's automatic-pickup settings. A list that is too long or holds an entry that is not a node id
    /// or kind is refused (`protocol.invalid_message`, field `node_ids` or `agent_kinds`).
    pub fn task_pickup_set(
        &self,
        set: &agora_protocol::v1::TaskPickupSettingsSet,
    ) -> Result<(), agora_protocol::Error> {
        use agora_protocol::{Error, ErrorCode};
        let project = agora_core::fold_project_id(&set.project_id).into_owned();
        if project.is_empty() {
            return Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "project_id"));
        }
        match crate::task_pickup::set_settings(self.store(), set, &project) {
            Ok(Ok(())) => Ok(()),
            Ok(Err(field)) => {
                Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field))
            }
            Err(_) => Err(Error::new(ErrorCode::Internal).with("incident_id", "task_pickup.set")),
        }
    }

    /// ADR-0131: a project's automatic-pickup settings, and whether pickups happen now (`review_off`, `not_shared`).
    pub fn task_pickup_get(
        &self,
        project_id: &str,
    ) -> Result<agora_protocol::v1::TaskPickupSettings, agora_protocol::Error> {
        use agora_protocol::{Error, ErrorCode};
        let project = agora_core::fold_project_id(project_id).into_owned();
        let mut s = crate::task_pickup::settings(self.store(), &project)
            .map_err(|_| Error::new(ErrorCode::Internal).with("incident_id", "task_pickup.get"))?;
        let (review, shared) = {
            let g = self.lock();
            (
                g.view.review_projects.contains(&project),
                crate::board::nodes_with(&g.view, &project).len() >= 2,
            )
        };
        s.active = review && shared && s.enabled;
        if !review {
            s.inactive_reason = "review_off".into();
        } else if !shared {
            s.inactive_reason = "not_shared".into();
        }
        Ok(s)
    }

    /// ADR-0131: the owner marks an open task of a Review-enabled project as one the rule may take, or clears the mark (any task the
    /// board holds). The mark is the hub's fact `TaskPickupEligible`; asking for what is already so records nothing.
    pub fn task_pickup_eligible_set(
        &self,
        req: &agora_protocol::v1::TaskPickupEligibleSet,
        now_ms: u64,
    ) -> Result<(), agora_protocol::Error> {
        use agora_protocol::{Error, ErrorCode};
        let project = agora_core::fold_project_id(&req.project_id).into_owned();
        let mut g = self.lock();
        let key = format!("{project}/{}", req.task_id);
        let Some(task) = g
            .view
            .tasks
            .get(&key)
            .filter(|_| g.view.review_projects.contains(&project))
        else {
            return Err(Error::new(ErrorCode::TaskNotFound).with("task_id", req.task_id.as_str()));
        };
        if task.pickup_eligible == req.eligible {
            return Ok(());
        }
        if req.eligible && (task.done || !task.owner.is_empty()) {
            return Err(Error::new(ErrorCode::TaskNotOpen).with("task_id", req.task_id.as_str()));
        }
        self.emit(
            &mut g,
            Body::TaskPickupEligible(agora_protocol::v1::TaskPickupEligible {
                project_id: project,
                task_id: req.task_id.clone(),
                eligible: req.eligible,
            }),
            now_ms,
        )
        .map_err(|_| Error::new(ErrorCode::Internal).with("incident_id", "task_pickup.mark"))
    }

    /// ADR-0130: one page of a project's channel notices (the owner's, in this step).
    pub(crate) fn project_notices_page(
        &self,
        req: &agora_protocol::v1::ProjectNoticesPage,
        now_ms: u64,
    ) -> Result<agora_protocol::v1::ProjectNoticesPageResult, agora_protocol::Error> {
        use agora_protocol::{Error, ErrorCode};
        let project = agora_core::fold_project_id(&req.project_id).into_owned();
        crate::project_notice::page(self.store(), &project, req, now_ms).map_err(|_| {
            Error::new(ErrorCode::Internal).with("incident_id", "project_notices.page")
        })
    }

    pub(super) fn review_available(
        g: &Inner,
        project: &str,
        task: &str,
        revision: u64,
    ) -> Result<(), agora_protocol::Error> {
        use agora_protocol::{Error, ErrorCode};
        if !g.view.review_projects.contains(project)
            || !g.view.tasks.contains_key(&format!("{project}/{task}"))
        {
            return Err(Error::new(ErrorCode::TaskNotFound).with("task_id", task));
        }
        if revision == 0 {
            return Err(
                Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "report_revision")
            );
        }
        Ok(())
    }
}
