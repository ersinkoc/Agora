//! The fleet view, keeping boards in the store, and publishing, replaying and subscribing to events.

use super::*;
use agora_protocol::{Error, ErrorCode};

impl Hub {
    /// ADR-0112: `fleet_status`, answered for a solo hub, or a team hub whose owner turned it on; refused `board.not_allowed`
    /// otherwise. It names no project and takes no arguments. Only a node whose own latest link agreed on `mesh.fleet_status.v1` is
    /// answered (Amendment A: one that did not is not in the view either); another gets `protocol.capability_missing`, and answers its
    /// agents from itself alone.
    pub(super) fn fleet_call(
        &self,
        view: &crate::projection::View,
        agreed: &std::collections::BTreeSet<String>,
        node: &str,
        call: &agora_protocol::v1::BoardCall,
    ) -> crate::board::Answer {
        let invalid = |field: &str| crate::board::Answer {
            verdict: crate::board::Verdict::Invalid(
                agora_protocol::Error::new(agora_protocol::ErrorCode::ProtocolInvalidMessage)
                    .with("field", field),
            ),
            events: Vec::new(),
            handoff: None,
            give: None,
            transfer: None,
            fanout: None,
            notices: Vec::new(),
        };
        if !call.project_id.is_empty() {
            return invalid("project_id");
        }
        if !serde_json::from_str::<serde_json::Value>(&call.arguments_json)
            .is_ok_and(|v| v.is_object())
        {
            return invalid("arguments_json");
        }
        if !agreed.contains(node) {
            let cap = agora_protocol::handshake::FLEET_STATUS_V1;
            return crate::board::answer(crate::board::Verdict::Done {
                result: crate::board::tool_error(
                    agora_protocol::ErrorCode::ProtocolCapabilityMissing,
                    "capability",
                    cap,
                ),
                is_error: true,
            });
        }
        if !crate::users::fleet_allowed(&self.store) {
            return crate::board::fleet_refused();
        }
        crate::board::fleet_answer(view, agreed)
    }

    /// Restores an uninitialized board and returns its storage key, with the notices the restore owes agents. Callers hold the hub
    /// lock so calls and joins cannot reload over one another's newer in-memory work. A board loaded here, by any first call (a read
    /// too), has its team swept for runs that ended while it was only stored, and the change stored (t-3156).
    pub(super) fn restore_board(
        &self,
        g: &mut Inner,
        project: &str,
        now_ms: u64,
    ) -> Result<(String, Vec<crate::board::Notice>), Error> {
        let loaded = self.boards.has(project);
        let restored = self.load_stored_board(g, project, now_ms)?;
        if !loaded && self.boards.has(project) {
            self.sweep_restored_team(g, project, now_ms);
        }
        Ok(restored)
    }

    fn load_stored_board(
        &self,
        g: &mut Inner,
        project: &str,
        now_ms: u64,
    ) -> Result<(String, Vec<crate::board::Notice>), Error> {
        let unavailable = || Error::new(ErrorCode::BoardUnavailable).with("project_id", project);
        let key = format!("board.{project}");
        if self.boards.has(project) {
            return Ok((key, Vec::new()));
        }
        let mut parts = Vec::new();
        if let Some(bytes) = self.store.setting(&key).map_err(|_| unavailable())? {
            parts.push(bytes);
        }
        let has_own = !parts.is_empty();
        // ADR-0115: boards an older hub stored under the project's spellings in another case (one per spelling it saw). Each is
        // merged into the folded project's board once (`board-merged.<spelling>` remembers it, so a restart does not add it twice)
        // and the result is stored under the folded id; the old records are left for a downgrade.
        // F2420: a spelling's board that the restore would refuse on its own is left out, kept as stored, and remembered as
        // skipped (`board-skipped.<spelling>`), so one damaged old record never makes the folded board unavailable, a restart
        // does not read it again, and a recovery can still find it.
        let spellings: std::collections::BTreeSet<String> = g
            .view
            .spellings_of(project)
            .filter(|s| *s != project)
            .map(str::to_string)
            .collect();
        let mut merged = Vec::new();
        let mut skipped = Vec::new();
        for spelling in spellings {
            let marker = format!("board-merged.{spelling}");
            let skip_marker = format!("board-skipped.{spelling}");
            if self
                .store
                .setting(&marker)
                .map_err(|_| unavailable())?
                .is_some()
                || self
                    .store
                    .setting(&skip_marker)
                    .map_err(|_| unavailable())?
                    .is_some()
            {
                continue;
            }
            if let Some(bytes) = self
                .store
                .setting(&format!("board.{spelling}"))
                .map_err(|_| unavailable())?
            {
                match refused_spelling(project, &bytes, now_ms, &g.view.node_starts) {
                    None => {
                        parts.push(bytes);
                        merged.push(marker);
                    }
                    Some(reason) => {
                        // Operational log, not UI text; it names no task.
                        crate::log_line!(
                            "board merge: {project}: the board stored under {spelling} is left out: {reason}"
                        );
                        skipped.push(skip_marker);
                    }
                }
            }
        }
        if !skipped.is_empty() {
            let rows: Vec<(&str, &[u8])> = skipped
                .iter()
                .map(|marker| (marker.as_str(), project.as_bytes()))
                .collect();
            // Not written: the part is still left out now, and checked again at the next restore.
            if let Err(error) = self.store_hub_events(g, Vec::new(), &rows, None, now_ms) {
                crate::log_line!("board merge: {project}: skipped markers not stored: {error}");
            }
        }
        let runs = BoardRuns::for_project(g, project, crate::server::now_ms());
        let Some(first) = parts.first() else {
            return Ok((key, Vec::new()));
        };
        // t-19456: parse the canonical stored board once (without cloning its bytes) and hand it to all three readers.
        let own_value = has_own
            .then(|| serde_json::from_slice::<serde_json::Value>(first).ok())
            .flatten();
        // Merging may skip a damaged legacy spelling. It must not replace the canonical board
        // when even that board's header could not be read.
        if !merged.is_empty() && has_own {
            let header = own_value.as_ref().ok_or_else(unavailable)?;
            if header["next"].as_u64().is_none()
                || !header["tasks"].is_array()
                || !header["leases"].is_array()
            {
                return Err(unavailable());
            }
        }
        let mut merged_board = (!merged.is_empty()).then(|| {
            self.boards
                .merge_snapshots(&parts, now_ms, |a| runs_in(&g.view, a, project))
        });
        let mut did_merge = merged_board.is_some();
        let checkpoint = self.boards.checkpoint(project);
        let mut restore_notices = match &merged_board {
            Some(m) => self.boards.load_retaining(
                project,
                &m.bytes,
                now_ms,
                runs.retained.clone(),
                runs.kept_leases.clone(),
                &g.view.node_starts,
            ),
            None if has_own => own_value
                .as_ref()
                .map(|v| {
                    self.boards.load_retaining_value(
                        project,
                        v,
                        now_ms,
                        runs.retained.clone(),
                        runs.kept_leases.clone(),
                        &g.view.node_starts,
                    )
                })
                .unwrap_or_default(),
            None => self.boards.load_retaining(
                project,
                first,
                now_ms,
                runs.retained.clone(),
                runs.kept_leases.clone(),
                &g.view.node_starts,
            ),
        };
        // F2420: boards that each load alone can still be refused together (two live leases under one id, which the merge
        // keeps). The folded board is then used alone, as before the merge, and no merged marker is written, so the merge is
        // tried again at the next restore. With no folded board there is nothing to fall back to.
        if did_merge && !self.boards.has(project) {
            // Operational log, not UI text; it names no task.
            crate::log_line!(
                "board merge: {project}: the merged board is refused; the folded board is used alone until the next restore"
            );
            if let Some(v) = own_value.as_ref() {
                restore_notices = self.boards.load_retaining_value(
                    project,
                    v,
                    now_ms,
                    runs.retained.clone(),
                    runs.kept_leases.clone(),
                    &g.view.node_starts,
                );
            }
            merged_board = None;
            merged.clear();
            did_merge = false;
        }
        if !self.boards.has(project) {
            return Err(unavailable());
        }
        // Before anything stores the board: what it was stored with is then no longer known.
        let logged = self.logged_flows_value(g, project, own_value.as_ref());
        // t-18379: the cards the log knows more of than the board as it was stored, held until their agent or a person acts.
        let behind = crate::board::behind_cards_value(&g.view, project, own_value.as_ref());
        drop(own_value);
        if !behind.is_empty() {
            // Operational log, not UI text.
            crate::log_line!("board: {project}: held behind the log: {behind:?}");
        }
        self.boards.hold_behind(&g.view, project, &behind);
        self.boards.adopt_given_back(&g.view, project, |task| {
            g.task_history.agents_of(project, task)
        });
        let mut settled = self.judge_loaded_flows(g, project, &logged);
        if !behind.is_empty() {
            settled.store_again();
        }
        if !did_merge && restore_notices.is_empty() {
            self.finish_settled(g, project, settled, false, now_ms);
            return Ok((key, Vec::new()));
        }
        let (restated, linked, merge_notices) = merged_board
            .map(|m| (m.restated, m.linked, m.notices))
            .unwrap_or_default();
        // #1150: the window learns what the merge changed (a task with a new id, and the one that kept the id it had), and
        // the merged board is stored with its markers and those events in one transaction. A board stored without its
        // markers would be merged again at the next start and its tasks added twice; so if the store refuses, the folded
        // board is used alone, as it was stored, and the merge is tried again at the next start.
        let mut restated = restated;
        // Publish a base row if this is the first time a linked task appears in this view.
        restated.extend(linked.into_iter().filter(|id| {
            !g.view
                .tasks
                .get(&format!("{project}/{id}"))
                .is_some_and(|task| task.board_revision.is_some())
        }));
        let mut changes = self.boards.task_changes(project, &restated);
        changes.extend(self.boards.reconcile_runs(
            project,
            runs.retained.clone(),
            runs.kept_leases.clone(),
            &runs.lost,
            std::iter::empty::<&str>(),
            now_ms,
        ));
        // As after a join, only an agent running in the project is told (a node that started again lost its agents). One
        // whose machine is not connected now (after a hub start, before it is back) is told when it connects: the markers
        // are stored, so this merge will not run again to tell it, and its notices are stored with them (#1150).
        let mut notices = Vec::new();
        let mut owed = std::collections::BTreeMap::<String, Vec<crate::board::Notice>>::new();
        for n in restore_notices.into_iter().chain(merge_notices) {
            if !runs_in(&g.view, &format!("{}/{}", n.to_node, n.to_agent), project) {
                continue;
            }
            if self.router.is_connected(&n.to_node) {
                notices.push(n);
            } else {
                let list = match owed.entry(n.to_node.clone()) {
                    std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
                    std::collections::btree_map::Entry::Vacant(e) => {
                        e.insert(self.owed_notices(&n.to_node))
                    }
                };
                if list.len() < OWED_NOTICES {
                    list.push(n);
                }
            }
        }
        let settings: Vec<(String, Vec<u8>)> = merged
            .into_iter()
            .map(|marker| (marker, project.as_bytes().to_vec()))
            .chain(
                owed.iter()
                    .map(|(node, list)| (format!("{OWED_NOTICES_KEY}{node}"), owed_bytes(list))),
            )
            .collect();
        changes.extend(settled.bodies.iter().cloned());
        let stored = self.write_unrecorded(g).is_ok()
            && self
                .store_board(g, project, &key, changes, (&settings, None), now_ms)
                .is_ok();
        if !stored {
            self.boards.restore(project, checkpoint);
            if did_merge && has_own {
                let before_fallback = self.boards.checkpoint(project);
                let retry = self.boards.load_retaining(
                    project,
                    first,
                    now_ms,
                    runs.retained,
                    runs.kept_leases,
                    &g.view.node_starts,
                );
                if !retry.is_empty() {
                    self.boards.restore(project, before_fallback);
                }
            }
            if !self.boards.has(project) {
                return Err(unavailable());
            }
            // The folded board alone, read again: judged again too, and its cards the log knows more of held again.
            self.boards.hold_behind(&g.view, project, &behind);
            self.boards.adopt_given_back(&g.view, project, |task| {
                g.task_history.agents_of(project, task)
            });
            let mut settled = self.judge_loaded_flows(g, project, &logged);
            if !behind.is_empty() {
                settled.store_again();
            }
            self.finish_settled(g, project, settled, false, now_ms);
            return Ok((key, Vec::new()));
        }
        self.finish_settled(g, project, settled, true, now_ms);
        Ok((key, notices))
    }

    /// Stores `project`'s board under `key` with the hub's events `bodies` and the further `settings`, in one transaction, and
    /// publishes the events once stored.
    /// ADR-0169 Amendment A: every change of a card of `project`'s shared flow in `bodies` carries the card's run as it stands, and a
    /// card whose run shows otherwise than the board last stated (or that left the run) and is not in `bodies` is stated again at their
    /// end, a restatement that moves the run only (`View`'s `TaskChanged`). Returns what each card shows now, to keep once stored.
    pub(super) fn state_flow_runs(
        &self,
        g: &Inner,
        project: &str,
        bodies: &mut Vec<Body>,
    ) -> std::collections::BTreeMap<String, agora_protocol::v1::TaskFlowRun> {
        let runs = self.boards.flow_runs_now(project);
        let mut stated = std::collections::BTreeSet::new();
        for body in bodies.iter_mut() {
            if let Body::TaskChanged(c) = body {
                if c.project_id == project {
                    c.flow_run = runs.get(&c.task_id).cloned();
                    stated.insert(c.task_id.clone());
                }
            }
        }
        // What the board last stated, read from the view once per hub run (rebuilt from the log, so a restart states nothing again).
        let seeded;
        let before = match g.flow_runs.get(project) {
            Some(kept) => kept,
            None => {
                let prefix = format!("{project}/");
                seeded = g
                    .view
                    .tasks
                    .range(prefix.clone()..)
                    .take_while(|(key, _)| key.starts_with(&prefix))
                    .filter(|(_, row)| row.project_id == project)
                    .filter_map(|(key, row)| {
                        let run = row.flow_run.clone()?;
                        Some((key[prefix.len()..].to_string(), run))
                    })
                    .collect::<std::collections::BTreeMap<_, _>>();
                &seeded
            }
        };
        let moved: std::collections::BTreeSet<String> = runs
            .iter()
            .filter(|(task, view)| before.get(*task) != Some(*view))
            .map(|(task, _)| task)
            .chain(before.keys().filter(|task| !runs.contains_key(*task)))
            .filter(|task| !stated.contains(*task))
            // Never a card the hub's view holds no row of.
            .filter(|task| g.view.tasks.contains_key(&format!("{project}/{task}")))
            .cloned()
            .collect();
        if !moved.is_empty() {
            for body in self.boards.task_changes(project, &moved) {
                if let Body::TaskChanged(mut c) = body {
                    c.flow_run = runs.get(&c.task_id).cloned();
                    bodies.push(Body::TaskChanged(c));
                }
            }
        }
        runs
    }

    pub(super) fn store_board(
        &self,
        g: &mut Inner,
        project: &str,
        key: &str,
        mut bodies: Vec<Body>,
        (settings, remove): (&[(String, Vec<u8>)], Option<&str>),
        now_ms: u64,
    ) -> Result<(), StoreError> {
        self.write_unrecorded(g)?;
        bodies.extend(self.board_history(&g.view, project, &bodies, now_ms));
        let runs = self.state_flow_runs(g, project, &mut bodies);
        let hub_seq = g.hub_seq + bodies.len() as u64;
        let settings: Vec<(&str, &[u8])> = settings
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_slice()))
            .collect();
        // ADR-0156 slice 3 (t-3205 S8b): a task archive retention purges takes its transfer receipts along, once the purge is stored:
        // the store's batch removes one key only. A crash in between leaves an orphan row, harmless, since a lookup is keyed by a
        // random transfer id (agora-ac N1).
        let purged: Vec<String> = bodies
            .iter()
            .filter_map(|body| match body {
                Body::TaskFieldsChanged(e) if e.purged => Some(e.task_id.clone()),
                _ => None,
            })
            .collect();
        let pos = g.pos;
        let (events, payloads) = Self::hub_events(g, bodies, now_ms);
        // Put back only once this write is committed: after one that failed the next is a whole one.
        let rows = g.board_rows.remove(key);
        let by_change = rows.and_then(|rows| {
            let boards = &self.boards;
            let now = boards.record_changes(project, now_ms, pos, Some(hub_seq), &rows.cards)?;
            Some((rows, now))
        });
        let mut stored = None;
        if let Some((BoardRows { stamp, mut cards }, now)) = by_change {
            let texts = now.cards.iter().filter_map(|(_, card)| card.as_ref());
            self.large_record(now.head.len() + texts.map(Vec::len).sum::<usize>());
            let changes = crate::store::BoardWrite::Changes {
                last: stamp,
                head: &now.head,
                cards: &now.cards,
            };
            let taken = self.store.append_batch_with_board(
                RESERVED_HUB_ID,
                g.hub_seq + 1,
                &payloads,
                Some((key, changes)),
                &settings,
                remove,
            )?;
            match taken {
                Ok((positions, stamp)) => {
                    cards.bring_up(now.changes);
                    stored = Some((positions, stamp, cards));
                }
                Err(why) => Self::say_written_whole(g, why, now_ms),
            }
        }
        #[cfg(test)]
        {
            let (whole, by_change) = &mut g.board_writes;
            *if stored.is_some() { by_change } else { whole } += 1;
        }
        let (positions, stamp, cards) = match stored {
            Some(stored) => stored,
            None => {
                let none = || StoreError(format!("no board for {project}"));
                let (record, cards) = self
                    .boards
                    .snapshot_and_cards(project, now_ms, pos, Some(hub_seq))
                    .ok_or_else(none)?;
                self.large_record(record.len());
                let (positions, stamp) = self
                    .store
                    .append_batch_with_board(
                        RESERVED_HUB_ID,
                        g.hub_seq + 1,
                        &payloads,
                        Some((key, crate::store::BoardWrite::Whole(&record))),
                        &settings,
                        remove,
                    )?
                    .map_err(|_| none())?;
                (positions, stamp, cards)
            }
        };
        if let Some(stamp) = stamp {
            g.board_rows
                .insert(key.to_owned(), BoardRows { stamp, cards });
        }
        Self::publish_stored(g, positions, events);
        #[cfg(test)]
        self.assert_board_rows(project, key, now_ms, pos, hub_seq);
        #[cfg(test)]
        self.assert_board_keeps_up(g, project);
        if runs.is_empty() {
            g.flow_runs.remove(project);
        } else {
            g.flow_runs.insert(project.to_string(), runs);
        }
        for task in purged {
            // t-3205 S11b: the leader's receipts go with the owner's.
            for key in [
                super::task_transfer::receipts_key(project, &task),
                super::task_transfer::leader_receipts_key(project, &task),
            ] {
                if let Err(e) = self.store.remove_setting(&key) {
                    crate::log_line!("transfer receipts not removed: {e:?}");
                }
            }
        }
        Ok(())
    }

    pub(super) fn store_hub_events(
        &self,
        g: &mut Inner,
        bodies: Vec<Body>,
        settings: &[(&str, &[u8])],
        remove: Option<&str>,
        now_ms: u64,
    ) -> Result<(), StoreError> {
        let (events, payloads) = Self::hub_events(g, bodies, now_ms);
        let positions = self.store.append_batch_with_setting_changes(
            RESERVED_HUB_ID,
            g.hub_seq + 1,
            &payloads,
            settings,
            remove,
        )?;
        Self::publish_stored(g, positions, events);
        Ok(())
    }

    /// A board's record of `bytes`, whole or its changes, was built and is let go of.
    fn large_record(&self, bytes: usize) {
        if bytes >= crate::spare_memory::LARGE {
            self.spare_memory.used(std::time::Instant::now());
        }
    }

    /// At most once an hour: a board whose rows the hub knew is written whole, which is slow on a large one. Something else writes them.
    fn say_written_whole(g: &mut Inner, why: crate::board_cards::NotTaken, now_ms: u64) {
        let said = g.board_whole_said_ms;
        if said.is_some_and(|at| at.abs_diff(now_ms) < 60 * 60 * 1000) {
            return;
        }
        g.board_whole_said_ms = Some(now_ms);
        #[cfg(test)]
        g.board_whole_logs.push(why);
        crate::log_line!("store.board_written_whole[reason={why:?}]");
    }

    /// In every test of this crate: a board's rows, written card by card, are the very record the whole of it is (t-19419).
    #[cfg(test)]
    #[allow(clippy::unwrap_used)]
    fn assert_board_rows(&self, project: &str, key: &str, now_ms: u64, pos: u64, hub_seq: u64) {
        let rows = self.store.setting(key).unwrap().unwrap();
        let whole = self
            .boards
            .snapshot_at(project, now_ms, pos, Some(hub_seq))
            .unwrap();
        assert!(
            rows == whole,
            "the rows of {project} are not its board:\n{}\n{}",
            String::from_utf8_lossy(&rows),
            String::from_utf8_lossy(&whole)
        );
    }

    /// The hub's own next events with `bodies`, and each as it is stored.
    #[allow(clippy::type_complexity)]
    fn hub_events(g: &Inner, bodies: Vec<Body>, now_ms: u64) -> (Vec<Event>, Vec<(u64, Vec<u8>)>) {
        let first = g.hub_seq + 1;
        let events: Vec<Event> = bodies
            .into_iter()
            .zip(first..)
            .map(|(body, seq)| Event {
                producer_id: RESERVED_HUB_ID.to_string(),
                seq,
                at_ms: now_ms,
                body: Some(body),
            })
            .collect();
        let payloads: Vec<(u64, Vec<u8>)> =
            events.iter().map(|e| (now_ms, e.encode_to_vec())).collect();
        (events, payloads)
    }

    fn publish_stored(g: &mut Inner, positions: Vec<u64>, events: Vec<Event>) {
        g.hub_seq += events.len() as u64;
        for (pos, event) in positions.into_iter().zip(events) {
            Self::publish(
                g,
                Delivered {
                    pos,
                    event: Arc::new(event),
                },
            );
        }
    }

    /// ADR-0115: `req` as `node` should get it: a project it names in the spelling that node last reported for it (an older node
    /// spells a repository on a case-insensitive host in its own case and knows it only so). Commands that name no project, and every
    /// command to a node that spells it folded, are unchanged. A launch keeps its project as signed (the node answered it itself).
    pub fn spelled_for(
        &self,
        node: &str,
        mut req: agora_protocol::v1::CommandRequest,
    ) -> agora_protocol::v1::CommandRequest {
        use agora_protocol::v1::command_request::Command as C;
        let project = match req.command.as_mut() {
            Some(C::AgentStart(c)) => &mut c.project_id,
            Some(C::TaskUpdate(c)) => &mut c.project_id,
            Some(C::TaskDispatch(c)) => &mut c.project_id,
            Some(C::BoardJoin(c)) => &mut c.project_id,
            Some(C::DeliverTaskHandoff(c)) => &mut c.project_id,
            Some(C::DeliverTaskAcceptanceNotice(c)) => &mut c.project_id,
            // ADR-0170 (t-5861 step 3): a start grant on the target is kept under the target's own spelling of the project.
            Some(C::HelperStart(c)) => &mut c.from_project_id,
            _ => return req,
        };
        let g = self.lock();
        let spelled = g.view.spelled_for(node, project);
        if spelled != project.as_str() {
            *project = spelled.to_string();
        }
        req
    }

    pub(super) fn publish(g: &mut Inner, d: Delivered) {
        // An answer to a waiting approval: how long the agent waited, both times on the asking machine's clock.
        if let Some(Body::ApprovalResolved(r)) = &d.event.body {
            let key = crate::projection::qualified(&d.event.producer_id, &r.approval_id);
            if let Some(a) = g.view.approvals.get(&key) {
                let waited = d.event.at_ms.saturating_sub(a.requested_at_ms);
                g.approval_wait
                    .observe(std::time::Duration::from_millis(waited));
            }
        }
        let retired = g.view.is_retired_legacy_event(&d.event);
        let back = g.view.brings_back(&d.event);
        // #1036: whether this fact takes a node offline, for board membership's next look.
        let presence = presence_of(&d.event).map(|node| {
            let online = g.view.nodes.get(node).is_some_and(|n| n.online);
            (node.to_string(), online)
        });
        // K14: an agent whose state this fact changes (or whose run it starts) has its change's position noted for the audit roll-up.
        // Every body that moves an agent to another state is listed: an end the roll-up does not see would count an input answered
        // after it in the minute, though the agent's state changed meanwhile. One agent per fact, without allocating on this path...
        let one = match &d.event.body {
            Some(Body::AgentStateChanged(c)) => Some(c.agent_id.as_str()),
            Some(Body::AgentStarted(c)) => Some(c.agent_id.as_str()),
            Some(Body::AgentInterrupted(c)) => Some(c.agent_id.as_str()),
            Some(Body::AgentExited(c)) => Some(c.agent_id.as_str()),
            _ => None,
        }
        .map(|a| {
            let key = crate::projection::qualified(&d.event.producer_id, a);
            let before = g.view.agents.get(&key).map(|a| (a.state, a.started_seq));
            (key, before)
        });
        // ... except a node's start, which moves every agent it still runs to Done (rare: once per connection of a node).
        let all: Vec<_> = if matches!(&d.event.body, Some(Body::NodeOnline(_))) {
            g.view
                .agents
                .iter()
                .filter(|(_, a)| a.node_id == d.event.producer_id)
                .map(|(key, a)| (key.clone(), Some((a.state, a.started_seq))))
                .collect()
        } else {
            Vec::new()
        };
        g.view.apply_at(d.pos, &d.event);
        // t-4538: published before any subscriber gets `d`, so a window that reads it has the adoption `d` made, without the lock. The
        // order comes from the subscriber's channel: this store happens before the `try_send` of `d` below, and the window loads the
        // value after its `try_recv` of `d`. Keep the store before the sends. The value only grows (each adoption is at a later position).
        g.local_board_adopted_at.store(
            g.view.local_board_adopted_at,
            std::sync::atomic::Ordering::Release,
        );
        // ADR-0161: a start, an end or a node's start may have dropped an activity line.
        super::activity::ring(g);
        g.task_history.apply(&d.event);
        for (key, before) in one.into_iter().chain(all) {
            let after = g.view.agents.get(&key).map(|a| (a.state, a.started_seq));
            if after != before {
                g.state_moved.insert(key, d.pos);
            }
        }
        if let Some((node, true)) = presence {
            if !g.view.nodes.get(&node).is_some_and(|n| n.online) {
                g.left.insert(node);
            }
        }
        g.pos = d.pos;
        if retired {
            // Keep the stored position for replay, but never queue a retired source row to a live window.
            return;
        }
        // ADR-0073: a forgotten machine came back. A client that joined while it was hidden holds none of its folders or agents, and
        // no event will say them again; every client is let go, reconnects from its position and, being before this one, gets a
        // snapshot (see `subscribe_within`).
        if back {
            g.view.remembered_at = d.pos;
            g.subs.clear();
            return;
        }
        // `try_send`: a full queue means the subscriber is too slow; drop it rather than stall every other node.
        let before = g.subs.len();
        g.subs.retain(|s| match s.try_send(d.clone()) {
            Ok(()) => true,
            Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => false,
        });
        g.subs_dropped = g
            .subs_dropped
            .saturating_add(u64::try_from(before - g.subs.len()).unwrap_or(u64::MAX));
    }

    /// Subscribes from `after` (the last position the subscriber saw), or from the start with `None`. If `after`
    /// is ahead of the log (the hub was restored from an older backup), or further behind than [`MAX_REPLAY_EVENTS`] or
    /// [`MAX_REPLAY_BYTES`] of replay, the subscriber gets a snapshot instead.
    pub fn subscribe(&self, after: Option<u64>) -> Result<Subscription, StoreError> {
        self.subscribe_within(after, MAX_REPLAY_EVENTS, MAX_REPLAY_BYTES)
    }

    pub(crate) fn has_local_review_projection(&self) -> bool {
        !self.lock().view.local_boards.is_empty()
    }

    pub(crate) fn has_open_legacy_tasks(&self) -> bool {
        self.lock()
            .view
            .tasks
            .values()
            .any(|row| row.legacy_writer.is_some() && !row.done)
    }

    pub(crate) fn local_board_adopted_after(
        &self,
        writer: &str,
        project: &str,
        snapshot_pos: u64,
    ) -> bool {
        // t-4538: no board adopted since the window's snapshot, which is nearly always, is answered without the hub's lock: every
        // window asks for every board event, and the lock is ingest's most of the time under load.
        if self
            .local_board_adopted_at
            .load(std::sync::atomic::Ordering::Acquire)
            <= snapshot_pos
        {
            return false;
        }
        let g = self.lock();
        if g.view.local_board_adopted_at <= snapshot_pos {
            return false;
        }
        let project = agora_core::fold_project_id(project);
        g.view
            .local_boards
            .get(&(writer.to_owned(), project.into_owned()))
            .is_some_and(|board| board.adopted_at > snapshot_pos)
    }

    pub(super) fn subscribe_within(
        &self,
        after: Option<u64>,
        max_events: u64,
        max_bytes: usize,
    ) -> Result<Subscription, StoreError> {
        let mut g = self.lock();
        let (tx, rx) = sync_channel(SUBSCRIBER_BUFFER);
        // Positions only grow (one per stored event), so `pos - n` bounds the number of events to replay before any is read.
        let backlog = match after {
            Some(n)
                if n <= g.pos
                    && g.pos - n <= max_events
                    && n >= g.view.remembered_at
                    && n >= g.view.local_board_adopted_at
                    && (g.view.distrusted_until == 0 || n > g.view.distrusted_until)
                    // The size is asked of the store, so a replay over budget reads no payload at all (#519 review).
                    && self.store.payload_bytes_after(n)?
                        <= u64::try_from(max_bytes).unwrap_or(u64::MAX) =>
            {
                Some(Backlog::new(&self.store, n, g.pos))
            }
            _ => None,
        };
        let sub = match backlog {
            Some(backlog) => Subscription {
                snapshot: None,
                backlog,
                live: rx,
            },
            None => {
                self.spare_memory.used(std::time::Instant::now());
                Subscription {
                    snapshot: Some((g.view.clone(), g.pos)),
                    backlog: Backlog::new(&self.store, g.pos, g.pos),
                    live: rx,
                }
            }
        };
        g.subs.push(tx);
        Ok(sub)
    }

    pub fn subscriber_count(&self) -> usize {
        self.lock().subs.len()
    }
}

/// F2420: why the restore would refuse `bytes`, a board an older hub stored under another spelling of `project`, on its own, or
/// `None` when it would take it. It is judged by the restore itself, on a scratch board, so the rules are the same.
pub(super) fn refused_spelling(
    project: &str,
    bytes: &[u8],
    now_ms: u64,
    node_starts: &std::collections::BTreeMap<String, u64>,
) -> Option<&'static str> {
    if !serde_json::from_slice::<serde_json::Value>(bytes).is_ok_and(|v| v.is_object()) {
        return Some("unreadable");
    }
    let probe = crate::board::Boards::new();
    probe.load_retaining(
        project,
        bytes,
        now_ms,
        std::collections::BTreeMap::new(),
        std::collections::BTreeMap::new(),
        node_starts,
    );
    (!probe.has(project)).then_some("refused")
}
