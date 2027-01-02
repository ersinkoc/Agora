//! Project boards on the hub: membership, owed notices, board calls, dispatch provenance and take-next.

use super::board_join_repeat::RepeatMap;
use super::*;
use agora_protocol::v1::{
    BoardJoinCommit, BoardJoinOutcome, BoardJoinV2, BoardJoinV2Result, LocalTaskBoardState,
};

use agora_protocol::handshake::BOARD_JOIN_V2;

const PROMOTION_REFUSAL_BACKOFF_MS: u64 = 60_000;

/// A claim's identity and its provenance are independent: replacing one never cleans up the other just written in the transaction.
pub(super) struct DispatchForget {
    task: String,
    provenance: bool,
    claim: bool,
}

struct PromotionRecord {
    transfer_id: [u8; 16],
    prepared_revision: u64,
    result: Option<Vec<u8>>,
}

fn promotion_error() -> StoreError {
    StoreError("invalid local board promotion record".into())
}

fn promotion_key(node: &str, project: &str) -> String {
    // Both names can contain punctuation; their length keeps distinct pairs disjoint.
    format!("board_join_v2.{}:{node}{project}", node.len())
}

fn promotion_receipt_key(key: &str, id: &[u8]) -> String {
    let id: String = id.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("board_join_receipt.{id}.{key}")
}

fn promotion_refusal_key(key: &str) -> String {
    format!("board_join_refusal.{key}")
}

impl PromotionRecord {
    fn read(store: &dyn EventStore, key: &str) -> Result<Option<Self>, StoreError> {
        let Some(record) = store.setting(key)? else {
            return Ok(None);
        };
        let [1, id @ ..] = record.as_slice() else {
            return Err(promotion_error());
        };
        let Some((id, tail)) = id.split_first_chunk::<16>() else {
            return Err(promotion_error());
        };
        let Some((revision, result)) = tail.split_first_chunk::<8>() else {
            return Err(promotion_error());
        };
        Ok(Some(Self {
            transfer_id: *id,
            prepared_revision: u64::from_be_bytes(*revision),
            result: (!result.is_empty()).then(|| result.to_vec()),
        }))
    }

    fn bytes(&self) -> Vec<u8> {
        let mut bytes = vec![1];
        bytes.extend(self.transfer_id);
        bytes.extend(self.prepared_revision.to_be_bytes());
        bytes.extend_from_slice(self.result.as_deref().unwrap_or_default());
        bytes
    }

    fn outcome(&self, project: &str) -> Result<Option<BoardJoinCommit>, StoreError> {
        self.result
            .as_deref()
            .map(|bytes| {
                let result = BoardJoinCommit::decode(bytes).map_err(|_| promotion_error())?;
                if result.project_id != project
                    || result.transfer_id != self.transfer_id
                    || result.outcome() == BoardJoinOutcome::Unspecified
                {
                    return Err(promotion_error());
                }
                Ok(result)
            })
            .transpose()
    }
}

impl Hub {
    /// Only opted-in Review boards with a negotiated, connected writer can
    /// promote. The scheduler retries the same durable attempt after a lost reply.
    pub(crate) fn local_promotion_candidates(&self) -> Vec<(String, String)> {
        if self.superseded().is_some() {
            return Vec::new();
        }
        let g = self.lock();
        g.view
            .local_boards
            .iter()
            .filter(|((node, project), board)| {
                g.view.review_projects.contains(project)
                    && matches!(
                        board.state,
                        LocalTaskBoardState::Writable | LocalTaskBoardState::Frozen
                    )
                    && self.router.has_capability(node, BOARD_JOIN_V2)
            })
            .map(|((node, project), _)| (node.clone(), project.clone()))
            .collect()
    }

    pub(crate) fn begin_local_promotion(
        &self,
        node: &str,
        project: &str,
        now_ms: u64,
    ) -> Result<Option<Result<BoardJoinV2, BoardJoinCommit>>, StoreError> {
        use ring::rand::{SecureRandom, SystemRandom};
        let g = self.lock();
        if self.superseded().is_some() {
            return Ok(None);
        }
        let Some(board) = g
            .view
            .local_boards
            .get(&(node.to_owned(), project.to_owned()))
        else {
            return Ok(None);
        };
        if !matches!(
            board.state,
            LocalTaskBoardState::Writable | LocalTaskBoardState::Frozen
        ) || !self.router.has_capability(node, BOARD_JOIN_V2)
        {
            return Ok(None);
        }
        let key = promotion_key(node, project);
        if let Some(record) = PromotionRecord::read(self.store(), &key)? {
            if let Some(outcome) = record.outcome(project)? {
                if outcome.outcome() == BoardJoinOutcome::Accepted
                    || board.state == LocalTaskBoardState::Frozen
                {
                    return Ok(Some(Err(outcome)));
                }
                // Refusal itself advances the node's revision by one. Try a
                // new transfer only when the source board subsequently changes,
                // or (t-13635) when it was refused for its team alone and that
                // team changed since (the node's team version moves; the board's
                // revision does not). A hub that restarted since the refusal does
                // not know why it was refused, and tries once more. The back-off
                // holds either way, so a changing team cannot make it loop.
                let board_moved = board.revision > record.prepared_revision.saturating_add(1);
                let team_moved = match g
                    .promotion_refusals
                    .get(&(node.to_owned(), project.to_owned()))
                {
                    Some(super::PromotionRefusal::Team(sent)) => g
                        .view
                        .teams
                        .get(&(node.to_owned(), project.to_owned()))
                        .is_some_and(|team| team.version != *sent),
                    Some(super::PromotionRefusal::Other) => false,
                    None => true,
                };
                if !(board_moved || team_moved)
                    || now_ms.saturating_sub(outcome.decided_at_ms) < PROMOTION_REFUSAL_BACKOFF_MS
                {
                    return Ok(None);
                }
            } else {
                return Ok(Some(Ok(BoardJoinV2 {
                    project_id: project.to_owned(),
                    transfer_id: record.transfer_id.to_vec(),
                })));
            }
        }
        let nodes = crate::board::nodes_with(&g.view, project);
        if board.state != LocalTaskBoardState::Writable
            || !g.view.review_projects.contains(project)
            || nodes.len() < 2
            || !nodes.iter().any(|member| member == node)
        {
            return Ok(None);
        }
        let mut transfer_id = [0; 16];
        SystemRandom::new()
            .fill(&mut transfer_id)
            .map_err(|_| StoreError("could not create board transfer id".into()))?;
        let record = PromotionRecord {
            transfer_id,
            prepared_revision: board.revision,
            result: None,
        };
        self.store.set_setting(&key, &record.bytes())?;
        Ok(Some(Ok(BoardJoinV2 {
            project_id: project.to_owned(),
            transfer_id: transfer_id.to_vec(),
        })))
    }

    /// Store the outcome, imported board and events before sending Commit.
    /// On transactional failure the earlier phase is still pending.
    pub(crate) fn record_local_promotion(
        &self,
        source: &str,
        project: &str,
        snapshot: &BoardJoinV2Result,
        now_ms: u64,
    ) -> Result<BoardJoinCommit, StoreError> {
        let mut g = self.lock();
        if self.superseded().is_some() {
            return Err(StoreError("hub stepped down during board promotion".into()));
        }
        let key = promotion_key(source, project);
        if snapshot.transfer_id.len() != 16 {
            return Err(promotion_error());
        }
        let receipt_key = promotion_receipt_key(&key, &snapshot.transfer_id);
        let refusal_key = promotion_refusal_key(&key);
        if let Some(record) = PromotionRecord::read(self.store(), &receipt_key)? {
            return record.outcome(project)?.ok_or_else(promotion_error);
        }
        if let Some(record) = PromotionRecord::read(self.store(), &refusal_key)?
            .filter(|record| snapshot.transfer_id == record.transfer_id)
        {
            return record.outcome(project)?.ok_or_else(promotion_error);
        }
        let mut record = PromotionRecord::read(self.store(), &key)?.ok_or_else(promotion_error)?;
        if snapshot.transfer_id != record.transfer_id {
            return Err(promotion_error());
        }
        if let Some(outcome) = record.outcome(project)? {
            return Ok(outcome);
        }
        let mut outcome = BoardJoinCommit {
            project_id: project.to_owned(),
            transfer_id: record.transfer_id.to_vec(),
            outcome: BoardJoinOutcome::Refused as i32,
            task_ids: Vec::new(),
            lease_ids: Vec::new(),
            decided_at_ms: now_ms,
        };
        record.prepared_revision = record.prepared_revision.max(snapshot.board_revision);
        let mut refused_for = super::PromotionRefusal::Other;
        let nodes = crate::board::nodes_with(&g.view, project);
        if nodes.len() >= 2
            && nodes.iter().any(|member| member == source)
            && g.view.review_projects.contains(project)
            && self.router.has_capability(source, BOARD_JOIN_V2)
        {
            let (board_key, notices) = self
                .restore_board(&mut g, project, now_ms)
                .map_err(|error| StoreError(error.code.as_str().into()))?;
            for notice in &notices {
                crate::server::board_notice(self, notice);
            }
            self.reconcile_board_runs(&mut g, project, &board_key, now_ms)?;
            let checkpoint = self.boards.checkpoint(project);
            if let Some(import) = self
                .boards
                .stage_promotion(&g.view, source, project, snapshot, now_ms)
            {
                outcome.outcome = BoardJoinOutcome::Accepted as i32;
                outcome.task_ids = import.task_ids;
                outcome.lease_ids = import.lease_ids;
                record.result = Some(outcome.encode_to_vec());
                let bytes = record.bytes();
                let result = self.store_board(
                    &mut g,
                    project,
                    &board_key,
                    import.events,
                    (&[(key, bytes.clone()), (receipt_key, bytes)], None),
                    now_ms,
                );
                if let Err(error) = result {
                    self.boards.restore(project, checkpoint);
                    return Err(error);
                }
                // ADR-0155 (t-2931 slice 3d-2): a joined team's binding to a run that ended during the freeze is unbound now.
                self.sweep_joined_team(&mut g, project, now_ms);
                g.promotion_refusals
                    .remove(&(source.to_owned(), project.to_owned()));
                return Ok(outcome);
            }
            self.boards.restore(project, checkpoint);
            // t-13635: whether its team alone refused it: the same board without its roles would join. Asked only of a refusal that
            // brought roles, and undone like the refused one.
            let team_alone = snapshot
                .team
                .as_ref()
                .is_some_and(|team| !team.members.is_empty())
                && {
                    let checkpoint = self.boards.checkpoint(project);
                    let bare = BoardJoinV2Result {
                        team: None,
                        ..snapshot.clone()
                    };
                    let joins = self
                        .boards
                        .stage_promotion(&g.view, source, project, &bare, now_ms)
                        .is_some();
                    self.boards.restore(project, checkpoint);
                    joins
                };
            refused_for = if team_alone {
                snapshot
                    .team
                    .as_ref()
                    .map_or(super::PromotionRefusal::Other, |team| {
                        super::PromotionRefusal::Team(team.team_version)
                    })
            } else {
                super::PromotionRefusal::Other
            };
        }
        record.result = Some(outcome.encode_to_vec());
        let bytes = record.bytes();
        self.store_hub_events(
            &mut g,
            Vec::new(),
            &[(&key, &bytes), (&refusal_key, &bytes)],
            None,
            now_ms,
        )?;
        // Kept only once the refusal is.
        g.promotion_refusals
            .insert((source.to_owned(), project.to_owned()), refused_for);
        Ok(outcome)
    }

    #[cfg(test)]
    pub(crate) fn board_edit(
        &self,
        actor: &str,
        request: agora_protocol::v1::BoardEdit,
        now_ms: u64,
    ) -> Result<String, agora_protocol::Error> {
        self.board_edit_once(actor, request, "", now_ms)
            .map(|(task_id, _)| task_id)
    }

    /// `actor`'s edit of a project's board: the task's id, and whether an earlier request already made it. ADR-0208: a new task sent
    /// again under its idempotency `key` (empty: none) after a lost answer is the one already made ([`super::board_keys`]).
    pub(crate) fn board_edit_once(
        &self,
        actor: &str,
        request: agora_protocol::v1::BoardEdit,
        key: &str,
        now_ms: u64,
    ) -> Result<(String, bool), agora_protocol::Error> {
        use agora_protocol::{Error, ErrorCode};
        let invalid =
            |field: &str| Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field);
        if request.project_id.is_empty() {
            return Err(invalid("project_id"));
        }
        let edit = request.edit.ok_or_else(|| invalid("edit"))?;
        let project = agora_core::fold_project_id(&request.project_id);
        let made_at = match &edit {
            agora_protocol::v1::board_edit::Edit::Create(_) if !key.is_empty() => {
                if key.len() > super::board_keys::MAX_KEY {
                    return Err(invalid("idempotency_key"));
                }
                Some(super::board_keys::setting(actor, &project, key))
            }
            _ => None,
        };
        let mut g = self.lock();
        let unavailable =
            || Error::new(ErrorCode::BoardUnavailable).with("project_id", project.as_ref());
        if self.superseded().is_some() {
            return Err(unavailable());
        }
        if let Some(at) = &made_at {
            if let Some(task_id) = self.board_task_made(at, now_ms)? {
                return Ok((task_id, true));
            }
        }
        let (key, notices) = self.restore_board(&mut g, &project, now_ms)?;
        for notice in &notices {
            crate::server::board_notice(self, notice);
        }
        if !self.boards.github_board_ready(&g.view, &project, now_ms) {
            return Err(unavailable());
        }
        use agora_protocol::v1::{board_edit::Edit, TaskHistoryKind as Kind};
        // t-18379: a card the log knows more of is the person's to decide (laid in first, in memory, at the claim revision the window
        // read), checked as any against the log's row and stored with it; an edit of its text or place waits until then, as the board would
        // state it from what it shows.
        let (named, decides) = match &edit {
            Edit::Create(_) => (None, false),
            Edit::Change(c) => (Some(c.task_id.clone()), false),
            Edit::Place(p) => (Some(p.task_id.clone()), false),
            Edit::Archive(a) => (Some(a.task_id.clone()), true),
            Edit::Reopen(r) => (Some(r.task_id.clone()), true),
            Edit::Finish(f) => (Some(f.task_id.clone()), true),
        };
        let held = named.filter(|task| self.boards.is_behind(&project, task));
        if held.is_some() && !decides {
            return Err(Error::new(ErrorCode::TaskNotOpen)
                .with("task_id", held.as_deref().unwrap_or_default())
                .with("reason", "behind"));
        }
        let history_kind = match &edit {
            Edit::Create(_) => Kind::Created,
            // ADR-0163: a change that only moves the task between the Backlog and To do.
            Edit::Change(change)
                if change.stage.is_some()
                    && change.title.is_none()
                    && change.detail.is_none()
                    && change.priority.is_none()
                    && !change.set_labels =>
            {
                Kind::Staged
            }
            Edit::Change(_) | Edit::Place(_) => Kind::Edited,
            Edit::Archive(edit) if edit.archived => Kind::Archived,
            Edit::Archive(_) => Kind::Restored,
            Edit::Reopen(_) => Kind::Reopened,
            Edit::Finish(finish)
                if finish.target() == agora_protocol::v1::TaskFinishTarget::Review =>
            {
                Kind::SentToReview
            }
            Edit::Finish(_) => Kind::MarkedDone,
        };
        let restored = match &edit {
            agora_protocol::v1::board_edit::Edit::Archive(request) if !request.archived => g
                .view
                .archived_tasks
                .get(&format!("{project}/{}", request.task_id))
                .cloned(),
            _ => None,
        };
        // ADR-0163 Amendment A: the reason of a Mark done or Send to review goes into its history row.
        let finish_revision = match &edit {
            Edit::Finish(finish) => finish.claim_revision,
            _ => 0,
        };
        let finish_reason = match &edit {
            Edit::Finish(finish) => finish.reason.clone(),
            _ => String::new(),
        };
        // This owner command clones and persists a whole board. Keep it off agent and terminal hot paths.
        let before = self.boards.checkpoint(&project);
        // t-18379: the card takes the log's word first, in memory; the step below is checked against it and stored with it, or the board
        // is put back from `before`.
        if let Some(task) = &held {
            let history = g.task_history.agents_of(&project, task);
            if !self.boards.adopt(&g.view, &project, task, history) {
                self.boards.restore(&project, before);
                return Err(Error::new(ErrorCode::TaskNotOpen)
                    .with("task_id", task.as_str())
                    .with("reason", "behind"));
            }
        }
        // ADR-0163 Amendment A: a claimed task's claim ends first, as on Take back, in the same transaction as the move.
        let released = match &edit {
            Edit::Finish(finish) => self.finish_releases(&g, &project, finish),
            _ => Ok(None),
        };
        let released = match released {
            Ok(released) => released,
            Err(e) => {
                self.boards.restore(&project, before);
                return Err(e);
            }
        };
        let (mut prior, dispatch_ref, released_holder) = match released {
            Some((prior, dispatch_ref, holder)) => (Some(prior), Some(dispatch_ref), Some(holder)),
            None => (None, None, None),
        };
        let result = self
            .boards
            .edit_board(&g.view, &project, actor, edit, now_ms)
            .and_then(|(id, events)| {
                let mut events = match prior.take() {
                    Some(mut prior) => {
                        prior.extend(events);
                        prior
                    }
                    None => events,
                };
                if let Some(row) = restored {
                    if let Some(anchor) = row.anchor.clone() {
                        events.push(crate::task_anchor::change(&project, &id, Some(anchor)));
                    }
                    if row.pickup_eligible {
                        events.push(Body::TaskPickupEligible(
                            agora_protocol::v1::TaskPickupEligible {
                                project_id: project.to_string(),
                                task_id: id.clone(),
                                eligible: true,
                            },
                        ));
                    }
                    if let Some(picked) = row.picked_up.clone() {
                        events.push(Body::TaskPickedUp(picked));
                    }
                }
                if !events.is_empty() {
                    events.push(super::task_history::history(
                        &project,
                        &id,
                        history_kind,
                        now_ms,
                        actor,
                        "",
                        "",
                        &finish_reason,
                    ));
                }
                // ADR-0208: in the card's own transaction, so neither is ever there without the other.
                let mut made: Vec<(String, Vec<u8>)> = made_at
                    .iter()
                    .map(|at| (at.clone(), super::board_keys::record(now_ms, &id)))
                    .collect();
                let mut never_sent = Vec::new();
                if let Some(holder) = &released_holder {
                    if let Some(setting) = self
                        .take_back_setting(holder, &project, &id, finish_revision, false)
                        .map_err(|_| {
                            Error::new(ErrorCode::Internal).with("incident_id", "board.store")
                        })?
                    {
                        made.push(setting);
                    }
                    let (lines, ended) = self.kept_handoffs_ended(&g, &project, &id, now_ms);
                    events.extend(lines);
                    never_sent = ended;
                }
                let (removed, mut closed) = Self::never_sent_closed(&never_sent);
                made.append(&mut closed);
                self.store_board(
                    &mut g,
                    &project,
                    &key,
                    events,
                    (&made, removed.as_deref().or(dispatch_ref.as_deref())),
                    now_ms,
                )
                .map_err(|_| Error::new(ErrorCode::Internal).with("incident_id", "board.store"))?;
                self.drop_never_sent(&mut g, &never_sent, dispatch_ref.as_deref());
                Ok(id)
            });
        if result.is_err() {
            self.boards.restore(&project, before);
        }
        if let (Ok(task_id), Some(holder)) = (&result, &released_holder) {
            self.send_take_back(&mut g, holder, (&project, task_id), now_ms);
            // t-18528: the record of a give's claim goes with the claim; one left behind could release nothing (its revision is gone).
            if let Err(e) = crate::dispatch_ref::forget_claim(self.store(), &project, task_id) {
                crate::log_line!("dispatch claim record not forgotten: {e:?}");
            }
        }
        drop(g);
        if made_at.is_some() && result.is_ok() {
            self.forget_old_board_keys(now_ms);
        }
        result.map(|task_id| (task_id, false))
    }

    /// ADR-0163 Amendment A: what a Mark done or Send to review ends before it moves the task. The window names the claim revision it
    /// read (0 for a task no agent held); a task claimed, taken back or reported since is refused as stale. A claimed task's claim
    /// ends as on Take back: its events (the holder learns it the same way), the dispatch reference to drop, and the holder to tell.
    /// `None`: it was open.
    fn finish_releases(
        &self,
        g: &Inner,
        project: &str,
        finish: &agora_protocol::v1::BoardTaskFinish,
    ) -> Result<Option<(Vec<Body>, String, String)>, agora_protocol::Error> {
        use agora_protocol::{Error, ErrorCode};
        let stale =
            || Error::new(ErrorCode::TaskFinishStale).with("task_id", finish.task_id.as_str());
        if finish.task_id.is_empty() || finish.task_id.len() > 128 {
            return Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "task_id"));
        }
        let row = g
            .view
            .tasks
            .get(&format!("{project}/{}", finish.task_id))
            .filter(|row| row.board_revision.is_some())
            .ok_or_else(|| {
                Error::new(ErrorCode::TaskNotFound).with("task_id", finish.task_id.as_str())
            })?;
        if row.owner.is_empty() {
            return if finish.claim_revision == 0 {
                Ok(None)
            } else {
                Err(stale())
            };
        }
        if row.done
            || finish.claim_revision == 0
            || row.board_revision != Some(finish.claim_revision)
        {
            return Err(stale());
        }
        // Refused unless the task is still claimed by that agent (not reported to Review meanwhile).
        let mut events = self
            .boards
            .take_back(project, &finish.task_id, &row.owner)
            .map_err(|_| stale())?;
        events.push(crate::task_anchor::change(project, &finish.task_id, None));
        // ADR-0189: the row as it is kept, under a moved project's former id when that is where it is.
        let kept = crate::dispatch_ref::kept_key(self.store(), project, &finish.task_id)
            .map_err(|_| Error::new(ErrorCode::Internal).with("incident_id", "board.store"))?;
        Ok(Some((events, kept, row.owner.clone())))
    }

    /// ADR-0039 amendment B: the `(node, project)` pairs that must hand over their local work now (see `Boards::membership`).
    ///
    /// #1036: a node the log took offline since the last look is no longer a remembered member, even if it is online again now
    /// (its end and its next `up` written in one step), so it is asked as after any other return.
    pub fn board_membership(&self, now_ms: u64) -> Vec<(String, String)> {
        let mut g = self.lock();
        let left = std::mem::take(&mut g.left);
        self.boards.forget_members(&left);
        self.boards.membership(&g.view, now_ms)
    }

    /// #1150: whether `producer`'s approval `approval_id` was already decided (see [`View::approval_decided`]).
    pub fn approval_decided(&self, producer: &str, approval_id: &str) -> bool {
        self.lock().view.approval_decided(producer, approval_id)
    }

    /// t-18934: whether a notice that waits to be sent again is true now.
    pub(crate) fn look_at_notice(
        &self,
        trigger: crate::notify::Trigger,
        subject: &str,
        expires_at_ms: u64,
        wall_ms: u64,
    ) -> crate::notify_again::Look {
        let view = &self.lock().view;
        crate::notify_again::look(view, trigger, subject, expires_at_ms, wall_ms)
    }

    /// #1150: the board notices kept for `node` while it was not connected (see [`OWED_NOTICES_KEY`]), for the connection that
    /// just opened to send; each is given once. If the store refuses to remove them they are still given (a notice given twice is
    /// better than one never given), and may be given again at the next connection.
    pub fn take_owed_notices(&self, node: &str) -> Vec<crate::board::Notice> {
        let _g = self.lock();
        let owed = self.owed_notices(node);
        if !owed.is_empty() {
            if let Err(e) = self
                .store
                .remove_setting(&format!("{OWED_NOTICES_KEY}{node}"))
            {
                // Operational log, not UI text.
                crate::log_line!("board notices: {node}: given but still stored: {e}");
            }
        }
        owed
    }

    /// The board notices stored for `node` (see [`OWED_NOTICES_KEY`]). Callers hold the hub lock, so no merge adds to them meanwhile.
    pub(super) fn owed_notices(&self, node: &str) -> Vec<crate::board::Notice> {
        match self.store.setting(&format!("{OWED_NOTICES_KEY}{node}")) {
            Ok(Some(bytes)) => owed_from(node, &bytes),
            _ => Vec::new(),
        }
    }

    pub(crate) fn reserve_legacy_join(&self, node: &str, project: &str, now_ms: u64) -> bool {
        let mut g = self.lock();
        let refusal = match self.restore_board(&mut g, project, now_ms) {
            Ok((_, notices)) => {
                for notice in &notices {
                    crate::server::board_notice(self, notice);
                }
                if self.boards.reserve_legacy_join(project) {
                    return true;
                }
                "board.full"
            }
            Err(_) => "board.unavailable",
        };
        if crate::audit::Audit::new(&self.store)
            .record_target(
                "",
                now_ms,
                crate::ca::RESERVED_HUB_ID,
                "board.join",
                refusal,
                &crate::audit::Target::of_agent(node, "", project),
            )
            .is_err()
        {
            self.note_lost_audit("board.join", "row_missing");
        }
        self.boards.join_settled(node, project);
        false
    }

    pub(crate) fn cancel_legacy_join(&self, node: &str, project: &str) {
        self.boards.release_legacy_join(project);
        self.boards.join_settled(node, project);
    }

    /// A node will not answer its `BoardJoin`: board calls stop waiting for it.
    pub fn board_join_settled(&self, node: &str, project: &str) {
        self.boards.join_settled(node, project);
    }

    /// Puts what `node` handed over for `project` on the board, publishes the board's events and returns the notices for agents.
    pub fn board_joined(
        &self,
        node: &str,
        project: &str,
        work: &agora_protocol::v1::BoardJoinResult,
        repeat: Option<bool>,
        now_ms: u64,
    ) -> Vec<crate::board::Notice> {
        let mut g = self.lock();
        self.boards.release_legacy_join(project);
        let Some(repeat) = repeat else {
            self.boards.join_settled(node, project);
            return Vec::new();
        };
        let Ok((key, mut notices)) = self.restore_board(&mut g, project, now_ms) else {
            return Vec::new();
        };
        if !repeat {
            let mut changes = self.board_run_changes(
                &g,
                project,
                BoardRuns::for_project(&g, project, crate::server::now_ms()),
                now_ms,
            );
            g.board_restarts.remove(project);
            let (events, joined) = self.boards.joined(&g.view, node, project, work, now_ms);
            changes.extend(events);
            self.record_accepted_board_changes(&mut g, project, &key, changes, now_ms);
            notices.extend(joined);
            return notices;
        }
        // The node and project are chosen by the authenticated hub connection and its shared
        // project record, not from fields in the node's answer.
        let mut repeated = match RepeatMap::read(self.store(), node, project, now_ms) {
            Ok(map) if map.has_room(work) => map,
            Ok(_) => {
                crate::log_line!("board: ordinary join map full for {node}/{project}");
                self.boards.join_settled(node, project);
                return Vec::new();
            }
            Err(error) => {
                crate::log_line!(
                    "board: ordinary join map unavailable for {node}/{project}: {error:?}"
                );
                self.boards.join_settled(node, project);
                return Vec::new();
            }
        };
        let before = self.boards.checkpoint(project);
        let mut changes = self.board_run_changes(
            &g,
            project,
            BoardRuns::for_project(&g, project, crate::server::now_ms()),
            now_ms,
        );
        let restarts = g.board_restarts.remove(project);
        let (events, joined) =
            self.boards
                .joined_with_known(&g.view, node, project, work, &repeated.known(), now_ms);
        repeated.accepted(node, project, work, &events, now_ms);
        changes.extend(events);
        let setting = RepeatMap::key(node, project);
        let stored = repeated.bytes().and_then(|bytes| {
            self.store_board(
                &mut g,
                project,
                &key,
                changes,
                (&[(setting, bytes)], None),
                now_ms,
            )
        });
        if let Err(error) = stored {
            crate::log_line!("board: ordinary join not stored for {node}/{project}: {error:?}");
            self.boards.restore(project, before);
            if let Some(restarts) = restarts {
                g.board_restarts.insert(project.to_owned(), restarts);
            }
            return Vec::new();
        }
        notices.extend(joined);
        notices
    }

    /// A handoff could not be delivered after the board accepted it: give the task back to the giver.
    pub fn board_revert(&self, h: &crate::board::Handoff, now_ms: u64) {
        let mut g = self.lock();
        let project = &h.project_id;
        let key = format!("board.{project}");
        let mut changes = self.board_run_changes(
            &g,
            project,
            BoardRuns::for_project(&g, project, crate::server::now_ms()),
            now_ms,
        );
        g.board_restarts.remove(project);
        let reverted = self.boards.revert_handoff(h);
        let anchor = h
            .task_id
            .as_deref()
            .filter(|_| !reverted.is_empty())
            .and_then(|task| {
                let current = g.view.tasks.get(&format!("{project}/{task}"));
                (h.anchor_revision.is_some()
                    && current.and_then(|t| t.board_revision) == h.anchor_revision)
                    .then(|| crate::task_anchor::change(project, task, h.anchor_before.clone()))
            });
        changes.extend(reverted);
        changes.extend(anchor);
        self.record_accepted_board_changes(&mut g, project, &key, changes, now_ms);
    }

    fn board_owner_context<'a>(
        &self,
        node: &'a str,
        call: &'a agora_protocol::v1::BoardCall,
    ) -> Option<(&'a str, &'a agora_protocol::v1::TaskOwnerContext)> {
        call.owner_context
            .as_ref()
            .filter(|_| {
                self.router
                    .has_capability(node, agora_protocol::handshake::BOARD_TASK_ANCHORS_V1)
            })
            .map(|context| (node, context))
    }

    /// A board tool call from `node` (ADR-0039). The caller's identity is the connection's, never the call's. Events the
    /// board produced are published here; a handoff to pass on to another node is returned for the caller to forward.
    pub fn board_call(
        &self,
        node: &str,
        call: &agora_protocol::v1::BoardCall,
        now_ms: u64,
    ) -> crate::board::Answer {
        let refused = || crate::board::Answer {
            verdict: crate::board::Verdict::Invalid(
                agora_protocol::Error::new(agora_protocol::ErrorCode::Internal)
                    .with("incident_id", "board.store"),
            ),
            events: Vec::new(),
            handoff: None,
            give: None,
            transfer: None,
            fanout: None,
            notices: Vec::new(),
        };
        // F2452: an agent id of another shape (too long, or with a `/`) is refused before anything is read, used or recorded: the board
        // would write it into rows its saved copy can no longer be read back with.
        if !crate::projection::plain_agent_id(&call.from_agent) {
            return crate::board::Answer {
                verdict: crate::board::Verdict::Invalid(
                    agora_protocol::Error::new(agora_protocol::ErrorCode::ProtocolInvalidMessage)
                        .with("field", "from_agent"),
                ),
                events: Vec::new(),
                handoff: None,
                give: None,
                transfer: None,
                fanout: None,
                notices: Vec::new(),
            };
        }
        // ADR-0156 slice 2 (t-2155): the plan-limit view and route advice read the hub's view and settings and belong to no board;
        // answered before the lock is taken (they take the view themselves).
        if call.tool == super::quota_view::QUOTA_STATUS_TOOL
            || call.tool == super::quota_view::TASK_ROUTE_ADVICE_TOOL
        {
            return self.quota_call(node, call, now_ms);
        }
        // ADR-0130 Amendment C (t-6547): an agent's read of its project's channel notices belongs to no board; it takes the lock itself.
        if call.tool == agora_mesh::mcp::PROJECT_NOTICES_TOOL {
            return self.project_notices_call(node, call, now_ms);
        }
        let mut g = self.lock();
        // #996: a machine that left while the store refused the record is offline before the board decides anything (a handoff
        // to it is refused), and the board's events come after that record in the log.
        if self.write_unrecorded(&mut g).is_err() {
            return refused();
        }
        // ADR-0112: the hub-wide view for agents is read only and belongs to no project's board.
        if call.tool == "fleet_status" {
            return self.fleet_call(&g.view, &g.fleet_agreed, node, call);
        }
        // ADR-0115: an older node names a repository on a case-insensitive host in its own case; the board is the folded project's.
        let project = agora_core::fold_project_id(&call.project_id);
        let project = project.as_ref();
        let subtask = call.tool == agora_mesh::mcp::SUBTASK_TOOL;
        if subtask
            && (!g.view.review_projects.contains(project)
                || !self
                    .router
                    .has_capability(node, agora_protocol::handshake::BOARD_SUBTASKS_V1))
        {
            return crate::board::subtasks_unavailable(project);
        }
        let (key, notices) = match self.restore_board(&mut g, project, now_ms) {
            Ok(restored) => restored,
            Err(error) => {
                let mut answer = refused();
                answer.verdict = crate::board::Verdict::Invalid(error);
                return answer;
            }
        };
        if self
            .reconcile_board_runs(&mut g, project, &key, now_ms)
            .is_err()
        {
            let mut answer = refused();
            answer.notices = notices;
            return answer;
        }
        // t-18379: a card the log knows more of than the board (a board taken over from an older copy) is held until a person decides it:
        // every agent's call naming it is refused (`reason` `behind`), its holder's too, a checkpoint as well: one rule.
        if let Some(task) = (call.tool != "task_list")
            .then(|| named_task(&call.arguments_json))
            .flatten()
            .filter(|task| self.boards.is_behind(project, task))
        {
            // A claim (a pickup's or a give's too) finds the card taken; any other call is not the holder's on this board.
            let error = agora_protocol::Error::new(if call.tool == "task_claim" {
                agora_protocol::ErrorCode::TaskNotOpen
            } else {
                agora_protocol::ErrorCode::TaskNotOwner
            })
            .with("task_id", task.as_str())
            .with("reason", "behind");
            let mut answer = crate::board::answer(crate::board::Verdict::Done {
                result: agora_mesh::mcp::protocol_error_result(&error),
                is_error: true,
            });
            answer.notices = notices;
            return answer;
        }
        // ADR-0156 slice 3 (t-3205 S8): the holder's checkpoint, kept by the hub as its own event (the board record is not rewritten).
        if call.tool == super::task_checkpoint::TOOL {
            let mut answer = self.checkpoint_call(&mut g, node, call, project, now_ms);
            answer.notices.extend(notices);
            return answer;
        }
        // ADR-0156 slice 3 (t-3205 S11b): a leader's hand-on, decided here and carried outside the lock (`server::node_calls`).
        if call.tool == super::leader_transfer::TOOL {
            let mut answer = self.leader_transfer_call(&g, node, call, project, now_ms);
            answer.notices.extend(notices);
            return answer;
        }
        // ADR-0155 slice 2 (t-2128 S7c): a leader's give, decided here and carried outside the lock (`server::node_calls`).
        if call.tool == super::task_give::TOOL {
            let mut answer = self.give_call(&g, node, call, project, now_ms);
            answer.notices.extend(notices);
            return answer;
        }
        if call.tool == "task_dispatch_release" {
            let mut answer =
                self.release_failed_dispatch(&mut g, node, call, project, &key, now_ms);
            answer.notices.extend(notices);
            return answer;
        }
        // ADR-0131: an idle agent's automatic pickup, answered by the hub alone (never by a node's own board).
        if call.tool == crate::task_pickup::TOOL {
            let mut a = self.take_next(&mut g, node, call, project, &key, now_ms);
            a.notices.extend(notices);
            return a;
        }
        let github_report = call.tool == agora_mesh::mcp::GITHUB_REPORT_TOOL;
        let (report_args, draft) = if github_report {
            let prepared = super::github_drafts::InvestigationReport::parse(&call.arguments_json)
                .and_then(|report| {
                    let draft =
                        self.github_investigation_draft(&g.view, node, project, call, &report)?;
                    Ok((Some(report.completion_args), draft))
                });
            match prepared {
                Ok(prepared) => prepared,
                Err(error) => {
                    let mut answer = refused();
                    answer.notices = notices;
                    answer.verdict = crate::board::Verdict::Done {
                        result: agora_mesh::mcp::protocol_error_result(&error),
                        is_error: true,
                    };
                    return answer;
                }
            }
        } else {
            (None, None)
        };
        let tool = if github_report {
            "task_complete"
        } else {
            &call.tool
        };
        let args = report_args.as_deref().unwrap_or(&call.arguments_json);
        // A change is answered as done only once it is stored, and the board with its audit events is stored in one transaction:
        // all of it or none (#517 review: a partly written change published one grant of a refused lease batch, and a failed undo
        // brought a refused claim back after a restart). Until then the board as it was is kept aside, to be put back.
        let before = crate::board::changes_board(tool).then(|| self.boards.checkpoint(project));
        let dispatch_claim = (tool == "task_claim")
            .then(|| serde_json::from_str::<serde_json::Value>(args).ok())
            .flatten();
        let task = dispatch_claim
            .as_ref()
            .and_then(|args| args["task_id"].as_str());
        // t-6239 (decision 13 a): a leader's give carries a reference bound to the grant it was made under. At the claim, under the
        // lock, that grant must still be the one in force for that leader, unexpired and carrying `give`; otherwise the reference
        // counts for nothing (no line names the owner, no provenance is recorded) and the claim stands as a legacy dispatch's.
        let give_leader = task.and_then(|task| {
            self.dispatch_refs
                .give(&call.dispatch_ref, node, project, task, &call.from_agent)
        });
        let give_holds = give_leader.as_ref().is_none_or(|leader| {
            self.leader_grant_allows(project, leader, agora_core::team::GrantAction::Give, now_ms)
                .is_ok()
        });
        // ADR-0169 Amendment A decision 2 (t-6269 S3d-3b): a flow's give carries a reference bound to the run it was given from. At
        // the claim, under the lock, the flow must still be the one enabled and its run that very run; otherwise nothing moves.
        let flow_give = task.and_then(|task| {
            self.dispatch_refs
                .flow(&call.dispatch_ref, node, project, task, &call.from_agent)
        });
        // t-6269 S3b-3: and a card the flow is about to give is claimed only through that give (`reason` `giving`), so a claim carrying a
        // reference a hub restart lost, or an agent's or a person's own claim in the gap, cannot take it from the flow.
        let giving = flow_give.is_none()
            && task.is_some_and(|task| self.flow_gives_next(&g.view, project, task));
        if giving
            || flow_give
                .as_ref()
                .is_some_and(|bound| !self.flow_claim_holds(&g, project, bound, now_ms))
        {
            let mut refused = agora_protocol::Error::new(agora_protocol::ErrorCode::FlowNotEnabled);
            if giving {
                refused = refused.with("reason", "giving");
            }
            let mut answer = crate::board::answer(crate::board::Verdict::Done {
                result: agora_mesh::mcp::protocol_error_result(&refused),
                is_error: true,
            });
            answer.notices = notices;
            return answer;
        }
        let replacement = task.filter(|_| give_holds).and_then(|task| {
            self.dispatch_refs.replacement(
                &call.dispatch_ref,
                node,
                project,
                task,
                &call.from_agent,
            )
        });
        // ADR-0156 slice 3 (t-3205 S8b): a claim carrying the reference the hub minted for the owner's transfer replaces the holder's
        // claim only while the transfer can still go on, read again here under the lock (the probe ran outside it): a failed check
        // moves nothing and records nothing.
        let mut transferring = None;
        if let Some((task, (revision, bound))) = task.zip(task.and_then(|task| {
            self.dispatch_refs
                .transfer(&call.dispatch_ref, node, project, task, &call.from_agent)
        })) {
            let request =
                super::task_transfer::request(task, revision, node, &call.from_agent, &bound);
            // t-3205 S11b: a leader's hand-on is kept in the leader's book, and its grant is checked again here, under the lock (the
            // expiry sweep or the owner's Remove can have ended it since the leader's call).
            let book = match &bound.leader {
                None => super::task_transfer::Book::Owner,
                Some(leader) => super::task_transfer::Book::Leader {
                    grant_version: leader.grant_version,
                },
            };
            let ready = if call.from_run_id.as_slice() != bound.run {
                Err(
                    agora_protocol::Error::new(agora_protocol::ErrorCode::ProtocolInvalidMessage)
                        .with("field", "target_run_id"),
                )
            } else if let Some(Err(e)) = bound
                .leader
                .as_ref()
                .map(|leader| self.leader_grant_holds(project, leader, now_ms))
            {
                Err(e)
            } else {
                self.transfer_ready(&g, project, &bound.id, &request, book, now_ms)
            };
            let error = match ready {
                Ok(super::task_transfer::Ready::Go {
                    holder,
                    checkpoint,
                    receipts,
                }) => {
                    transferring = Some((
                        bound.id,
                        request,
                        holder,
                        checkpoint,
                        receipts,
                        book,
                        bound.leader.clone(),
                    ));
                    None
                }
                // The transfer went through meanwhile (its reference is single-use): nothing more moves.
                Ok(super::task_transfer::Ready::Replay(_)) => Some(
                    agora_protocol::Error::new(agora_protocol::ErrorCode::ProtocolInvalidMessage)
                        .with("field", "claim_revision"),
                ),
                Err(error) => Some(error),
            };
            if let Some(error) = error {
                let mut answer = crate::board::answer(crate::board::Verdict::Done {
                    result: agora_mesh::mcp::protocol_error_result(&error),
                    is_error: true,
                });
                answer.notices = notices;
                return answer;
            }
        }
        let replace_argument = dispatch_claim
            .as_ref()
            .and_then(|args| args.get("replace_claim_revision"));
        let mut replaced = None;
        let mut replacement_events = Vec::new();
        let mut never_sent = Vec::new();
        if replace_argument.is_some()
            || replacement
                .as_ref()
                .is_some_and(|(revision, _)| *revision != 0)
        {
            let checked = (|| {
                let task = task?;
                let (expected, _) = replacement.as_ref()?;
                let asked: u64 = replace_argument?.as_str()?.parse().ok()?;
                if asked == 0 || asked != *expected {
                    return None;
                }
                let row = g.view.tasks.get(&format!("{project}/{task}"))?;
                let target = crate::projection::qualified(node, &call.from_agent);
                let run = <[u8; 16]>::try_from(call.from_run_id.as_slice()).ok()?;
                if row.board_revision != Some(*expected)
                    || row.owner.is_empty()
                    || row.owner == target
                    || !g.view.agents.get(&target).is_some_and(|agent| {
                        agent.running && agent.project_id == project && agent.run_id == Some(run)
                    })
                {
                    return None;
                }
                let events = self.boards.take_back(project, task, &row.owner).ok()?;
                Some((row.owner.clone(), events))
            })();
            let Some((owner, kept)) = checked else {
                let mut answer = crate::board::answer(crate::board::Verdict::Done {
                    result: crate::board::tool_error(
                        agora_protocol::ErrorCode::ProtocolInvalidMessage,
                        "field",
                        "replace_claim_revision",
                    ),
                    is_error: true,
                });
                answer.notices = notices;
                return answer;
            };
            replaced = task.map(|task| (task, owner));
            replacement_events = kept;
        }
        let reopening = task.zip(flow_give.as_ref().filter(|bound| bound.reopen));
        if let Some((task, bound)) = reopening {
            let reopened = if !self.flow_report_is_current(&g.view, project, task, &bound.before) {
                Err(
                    agora_protocol::Error::new(agora_protocol::ErrorCode::TaskNotOpen)
                        .with("task_id", task),
                )
            } else if g.view.review_projects.contains(project) {
                let report = bound.before.run.as_ref().map_or(0, |run| run.report);
                let name = self.flow_name(project, bound).unwrap_or_default();
                self.boards
                    .flow_send_back(project, task, report, &name, now_ms)
            } else {
                self.boards
                    .edit_board(
                        &g.view,
                        project,
                        "flow",
                        v1::board_edit::Edit::Reopen(v1::BoardTaskReopen {
                            task_id: task.to_owned(),
                            stage: v1::TaskStage::Todo as i32,
                        }),
                        now_ms,
                    )
                    .map(|(_, events)| events)
            };
            match reopened {
                Ok(mut events) => replacement_events.append(&mut events),
                Err(error) => {
                    if let Some(board) = before {
                        self.boards.restore(project, board);
                    }
                    let mut answer = crate::board::answer(crate::board::Verdict::Done {
                        result: agora_mesh::mcp::protocol_error_result(&error),
                        is_error: true,
                    });
                    answer.notices = notices;
                    return answer;
                }
            }
        }
        let mut a = self
            .boards
            .call(&g.view, node, &call.from_agent, project, tool, args, now_ms);
        a.notices.extend(notices);
        if (subtask || github_report || replaced.is_some() || reopening.is_some())
            && !matches!(
                a.verdict,
                crate::board::Verdict::Done {
                    is_error: false,
                    ..
                }
            )
        {
            if let Some(board) = before {
                self.boards.restore(project, board);
            }
            a.events.clear();
            return a;
        }
        if a.events.is_empty() {
            if !matches!(
                a.verdict,
                crate::board::Verdict::Done {
                    is_error: false,
                    ..
                }
            ) {
                if let Some(board) = before {
                    self.boards.restore(project, board);
                }
            }
            return a;
        }
        replacement_events.append(&mut a.events);
        let mut events = replacement_events;
        let mut transfer_noted = false;
        if let (Some(task), Some((_, user))) = (task, replacement) {
            let agent = crate::projection::qualified(node, &call.from_agent);
            let current_run = g
                .view
                .agents
                .get(&agent)
                .filter(|view| view.running && view.project_id == project)
                .and_then(|view| view.run_id);
            let dispatch_run = <[u8; 16]>::try_from(call.from_run_id.as_slice()).ok();
            if current_run.is_some()
                && current_run == dispatch_run
                && events.iter().any(|e| {
                    matches!(e, Body::TaskChanged(change)
                if change.task_id == task && change.claimed_by_agent_id == agent && !change.done)
                })
            {
                if let Some((_, _, holder, _, _, _, leader)) = &transferring {
                    transfer_noted = true;
                    // t-3205 S11b (agora-ac's Q2): a leader's move names the leader in the line's text, only the hub writes it, and
                    // its person is the owner it acted for (the reference's); the owner's own line keeps an empty text.
                    let by = leader
                        .as_ref()
                        .map(|l| super::task_transfer::leader_line(&l.key))
                        .unwrap_or_default();
                    events.push(super::task_history::history(
                        project,
                        task,
                        agora_protocol::v1::TaskHistoryKind::Transferred,
                        now_ms,
                        &user,
                        holder,
                        &agent,
                        &by,
                    ));
                } else if let Some((_, displaced)) = &replaced {
                    events.push(super::task_history::history(
                        project,
                        task,
                        agora_protocol::v1::TaskHistoryKind::TakenBack,
                        now_ms,
                        &user,
                        "",
                        displaced,
                        "",
                    ));
                }
                if transferring.is_some() || replaced.is_some() {
                    // The one it is taken from hears of it no more, now that another has it.
                    let (lines, ended) = self.kept_handoffs_ended(&g, project, task, now_ms);
                    events.extend(lines);
                    never_sent = ended;
                }
                if transferring.is_none() {
                    // t-6239: a leader's give names the leader in the line's text, as a leader's hand-on does, and the owner it acted
                    // for as its person.
                    let by = give_leader
                        .as_ref()
                        .map(|l| super::task_transfer::leader_line(&l.key))
                        .unwrap_or_default();
                    events.push(super::task_history::history(
                        project,
                        task,
                        agora_protocol::v1::TaskHistoryKind::Dispatched,
                        now_ms,
                        &user,
                        "",
                        &agent,
                        &by,
                    ));
                }
            }
        }

        if self
            .bind_parent_for_report(&g, node, call, &events)
            .is_err()
        {
            if let Some(board) = before {
                self.boards.restore(project, board);
            }
            let mut answer = refused();
            answer.notices = a.notices;
            return answer;
        }
        let earlier_note = replaced.as_ref().and_then(|(task, _)| {
            g.task_history
                .for_task(project, task)
                .rev()
                .find_map(|entry| {
                    (!entry.text.is_empty()
                        && matches!(
                            entry.kind(),
                            agora_protocol::v1::TaskHistoryKind::HandedOff
                                | agora_protocol::v1::TaskHistoryKind::Released
                        ))
                    .then(|| entry.text.clone())
                })
        });
        let mut claim_revision = None;
        if matches!(
            a.verdict,
            crate::board::Verdict::Done {
                is_error: false,
                ..
            }
        ) && matches!(tool, "task_claim" | "handoff")
        {
            let parsed = serde_json::from_str::<serde_json::Value>(args).ok();
            // t-4725: a node's claim for a give it carries out (a leader's give has no reference) asks for its claim revision too, so
            // the node can give the task back here when it drops the give (`task_dispatch_release`).
            let revision_wanted = parsed
                .as_ref()
                .is_some_and(|v| v["claim_revision_wanted"] == true);
            if let Some(task_id) = parsed
                .as_ref()
                .and_then(|v| v["task_id"].as_str().map(str::to_owned))
            {
                let key = format!("{project}/{task_id}");
                let old = g.view.tasks.get(&key);
                let mut assignment = events.iter().enumerate().rev().find_map(|(i, event)| {
                    let Body::TaskChanged(task) = event else {
                        return None;
                    };
                    (task.task_id == task_id && !task.claimed_by_agent_id.is_empty() && !task.done)
                        .then_some((i, task.claimed_by_agent_id.as_str()))
                });
                if tool == "handoff"
                    && assignment.is_some_and(|(_, owner)| old.is_some_and(|t| t.owner == owner))
                {
                    assignment = None;
                }
                if let Some((index, owner)) = assignment {
                    if tool == "task_claim" && (!call.dispatch_ref.is_empty() || revision_wanted) {
                        claim_revision = Some(g.hub_seq + index as u64 + 1);
                    }

                    let previous = old.and_then(|t| t.anchor.clone());
                    let event = crate::task_anchor::capture(
                        &g.view,
                        self.board_owner_context(node, call),
                        project,
                        &task_id,
                        owner,
                        now_ms,
                    )
                    .or_else(|| {
                        previous
                            .as_ref()
                            .map(|_| crate::task_anchor::change(project, &task_id, None))
                    });
                    if let Some(event) = event {
                        events.push(event);
                        if let Some(handoff) = a.handoff.as_mut() {
                            handoff.anchor_before = previous;
                            handoff.anchor_revision = Some(g.hub_seq + index as u64 + 1);
                        }
                    }
                }
            }
        }
        let pending = match self.prepare_handoff(&g, a.handoff.as_ref(), &events, now_ms) {
            Ok(pending) => pending,
            Err(error) => {
                if let Some(board) = before {
                    self.boards.restore(project, board);
                }
                let mut r = refused();
                r.verdict = crate::board::Verdict::Invalid(error);
                r.notices = a.notices;
                return r;
            }
        };
        let mut settings: Vec<(String, Vec<u8>)> = pending
            .as_ref()
            .map(|p| {
                events.push(p.status(DeliveryState::Pending, now_ms, ""));
                (p.key(), p.encode_to_vec())
            })
            .into_iter()
            .collect();
        // ADR-0130 Amendment B: a dispatch's claim records who gave the task, in the claim's own transaction; a task that changes hands
        // (another owner, or none: back to Backlog, a handoff) loses what an earlier claim recorded.
        let (provenance, forgotten) = self.dispatch_provenance(
            &g,
            node,
            call,
            project,
            &a,
            &events,
            give_leader.as_ref().map(|_| give_holds),
            claim_revision,
        );
        settings.extend(provenance);
        // ADR-0156 slice 3 (t-3205 S8b): the transfer's receipt, with the move it records and its history line, in the same
        // transaction; never a receipt without its line (agora-ac N2).
        let mut handed_on = None;
        let mut moved_from = None;
        if let Some((id, request, holder, checkpoint, mut receipts, book, _)) = transferring {
            let (Some(revision), Some(task), true) = (claim_revision, task, transfer_noted) else {
                if let Some(board) = before {
                    self.boards.restore(project, board);
                }
                let mut r = refused();
                r.notices = a.notices;
                return r;
            };
            receipts.record(
                id,
                request,
                agora_core::task_transfer::TransferOutcome {
                    claim_revision: revision,
                },
                book,
            );
            settings.push(super::task_transfer::kept_row(
                project, task, &receipts, book,
            ));
            // t-17688: kept with the move until the old holder's machine answers.
            match self.take_back_setting(&holder, project, task, checkpoint.claim_revision, true) {
                Ok(owed) => settings.extend(owed),
                Err(_) => {
                    if let Some(board) = before {
                        self.boards.restore(project, board);
                    }
                    let mut r = refused();
                    r.notices = a.notices;
                    return r;
                }
            }
            handed_on = Some(super::task_transfer::checkpoint_json(&checkpoint));
            moved_from = Some((holder, task.to_owned()));
        }
        settings.extend(draft);
        // Only an action on this card confirms delivery. A queued prompt may still come back untyped.
        if matches!(tool, "task_release" | "task_complete" | "handoff")
            && matches!(
                a.verdict,
                crate::board::Verdict::Done {
                    is_error: false,
                    ..
                }
            )
        {
            if let Some(task) = serde_json::from_str::<serde_json::Value>(args)
                .ok()
                .as_ref()
                .and_then(|v| v["task_id"].as_str())
                .filter(|id| {
                    events
                        .iter()
                        .any(|e| matches!(e, Body::TaskChanged(c) if c.task_id == *id))
                })
            {
                self.boards.forget_delivery_reason(project, task);
            }
        }
        // t-15676: what the give's prompt says of a review: the task the card reviews, for a review a flow made, and the refused
        // review's task and its reviewer's reason, for work sent back.
        let (mut flow_reviews, mut refused_review, mut given_back) = (None, None, None);
        // S3d-3b: the claim a flow's give made stores the run with the give in it, and the steps it took, in its own transaction.
        if let (Some(bound), Some(task)) = (&flow_give, task) {
            let agent = crate::projection::qualified(node, &call.from_agent);
            let claimed = matches!(
                a.verdict,
                crate::board::Verdict::Done {
                    is_error: false,
                    ..
                }
            ) && events.iter().any(|e| {
                matches!(e, Body::TaskChanged(c)
                    if c.task_id == task && c.claimed_by_agent_id == agent && !c.done)
            });
            // Only a claim that stands: at a refused one the review keeps its card and its reason for the next give.
            if claimed {
                flow_reviews = self.boards.board_task(project, task).ok().and_then(|t| {
                    let by_flow =
                        t.fields.as_ref()?.created_by == agora_mesh::broker::Mesh::FLOW_RELEASER;
                    t.reviews
                        .filter(|_| by_flow)
                        .map(|id| id.as_str().to_owned())
                });
                events.append(&mut self.boards.flow_marks_review(project, task));
                let (reason, mut cleared) = self.boards.flow_take_given_back(project, task);
                given_back = reason;
                events.append(&mut cleared);
                // t-17069: work the person returned after its review was refused begins a new run, which knows no review yet.
                let review = bound.before.review_task.clone().or_else(|| {
                    let review = self.boards.flow_left_review(project, task)?;
                    let lines = g.task_history.for_task(project, task).rev();
                    self.flow_had_it_last(project, bound, lines)
                        .then_some(review)
                });
                refused_review = review.and_then(|review| {
                    let reason = self.boards.flow_refused_review(project, &review, task)?;
                    Some((review, reason))
                });
                // Closed in the same commit: the next report gets a review task of its own.
                let mut closed_review = None;
                if let Some((review, _)) = &refused_review {
                    match self.boards.edit_board(
                        &g.view,
                        project,
                        agora_mesh::broker::Mesh::FLOW_RELEASER,
                        v1::board_edit::Edit::Archive(v1::BoardTaskArchive {
                            task_id: review.clone(),
                            archived: true,
                        }),
                        now_ms,
                    ) {
                        Ok((_, mut closed)) => {
                            events.append(&mut closed);
                            closed_review = Some(review.as_str());
                        }
                        // The work goes back all the same; the refused review stays on the board.
                        Err(e) => crate::log_line!(
                            "flow: {project}: review {review} not closed ({:?})",
                            e.code
                        ),
                    }
                }
                events.extend(self.flow_claimed(
                    project,
                    bound,
                    (claim_revision, &call.dispatch_ref),
                    closed_review,
                    &mut given_back,
                    now_ms,
                ));
            }
        }
        // Only once stored does anyone hear of it: the view, the windows and the nodes.
        let (removed, mut closed) = Self::never_sent_closed(&never_sent);
        settings.append(&mut closed);
        match self.store_board(
            &mut g,
            project,
            &key,
            events,
            (settings.as_slice(), removed.as_deref()),
            now_ms,
        ) {
            Ok(()) => {
                self.drop_never_sent(&mut g, &never_sent, None);
                for old in forgotten {
                    if old.provenance {
                        if let Err(e) =
                            crate::dispatch_ref::forget_provenance(self.store(), project, &old.task)
                        {
                            crate::log_line!("dispatch provenance not forgotten: {e:?}");
                        }
                    }
                    if old.claim {
                        if let Err(e) =
                            crate::dispatch_ref::forget_claim(self.store(), project, &old.task)
                        {
                            crate::log_line!("dispatch claim not forgotten: {e:?}");
                        }
                    }
                }
                if let Some(pending) = pending {
                    g.handoffs
                        .insert(pending.delivery.delivery_id.clone(), pending);
                    // The durable queue owns delivery from now on, including if the giver disconnects.
                    a.handoff = None;
                }
                // The old holder hears of the move from its commit: once for each move, whichever way the owner's answer goes
                // (agora-ac F1).
                if let Some((holder, task)) = moved_from {
                    self.send_take_back(&mut g, &holder, (project, &task), now_ms);
                }
                if let (
                    Some(revision),
                    crate::board::Verdict::Done {
                        result,
                        is_error: false,
                    },
                ) = (claim_revision, &mut a.verdict)
                {
                    let mut answer = serde_json::json!({
                        "ok": true, "claim_revision": revision.to_string(), "earlier_note": earlier_note,
                    });
                    if let Some(checkpoint) = handed_on {
                        answer["checkpoint"] = checkpoint;
                    }
                    // ADR-0125 Amendment E: what the person wrote with the Return. A machine that does not know the key leaves it out of a
                    // give's prompt, so for one it also goes where that prompt already shows why a card came back, unless a newer reason
                    // stands there.
                    if let Some(note) = task.and_then(|t| self.boards.returned_note(project, t)) {
                        answer["returned_note"] = serde_json::json!(note);
                        let known = agora_protocol::handshake::BOARD_REVIEW_NOTE_V1;
                        let older = !self.router.has_capability(node, known);
                        if older && flow_give.is_some() {
                            given_back.get_or_insert(note);
                        } else if older && earlier_note.is_none() {
                            answer["earlier_note"] = serde_json::json!(note);
                        }
                    }
                    if let Some(note) = flow_give.as_ref().and_then(|bound| bound.note.as_ref()) {
                        answer["flow_note"] = serde_json::json!(note.text);
                        answer["flow_check_tail"] = serde_json::json!(note.tail);
                    }
                    if let Some((review, reason)) = &refused_review {
                        answer["flow_review_task"] = serde_json::json!(review);
                        answer["flow_review_note"] = serde_json::json!(reason);
                    }
                    if let Some(reason) = &given_back {
                        answer["flow_given_back"] = serde_json::json!(reason);
                    }
                    if let Some(reviews) = &flow_reviews {
                        answer["flow_reviews"] = serde_json::json!(reviews);
                    }
                    *result = agora_mesh::mcp::ok_tool_result(&answer);
                }
                a
            }
            Err(_) => {
                if let Some(board) = before {
                    self.boards.restore(project, board);
                }
                let mut r = refused();
                r.notices = a.notices;
                r
            }
        }
    }

    /// ADR-0130 Amendment B: the person to tell that `task` of `project` was accepted: the owner turned the dispatcher's notices on,
    /// and the task's provenance is verified and names the task's owner now and that agent's current run; with whether the person's
    /// leader gave it (t-6239).
    pub(super) fn dispatcher_of(
        &self,
        g: &Inner,
        project: &str,
        task: &str,
    ) -> Option<(String, bool)> {
        let on = crate::project_notice::settings(self.store(), project)
            .ok()?
            .dispatcher;
        let p = crate::dispatch_ref::get(self.store(), project, task)
            .ok()
            .flatten()?;
        let owner = g
            .view
            .tasks
            .get(&format!("{project}/{task}"))?
            .owner
            .clone();
        let run_now = g.view.agents.get(&p.agent).and_then(|a| a.run_id);
        (on && p.verified && owner == p.agent && run_now == Some(p.run))
            .then_some((p.user, p.by_leader))
    }

    /// ADR-0130 Amendment B: what this board call does to dispatch provenance: the row to keep when it is a successful `task_claim`
    /// carrying a reference that fits (issued for this person's dispatch of this task to this agent of this node, and the run is the
    /// agent's current one in the hub's view: the node's word alone never names it). A new claim clears an earlier claim's provenance
    /// and identity independently, even for the same agent; other `TaskChanged` events clear them when the card changes hands. A matching
    /// live run and a full-length reference also keep the exact claim's identity without provenance when that reference was forgotten
    /// or its leader's grant no longer holds; the claim stands as a legacy dispatch's. `give` is `Some` for a leader's give's reference
    /// (t-6239): whether its grant still holds; provenance then says the leader gave the task (`by_leader`).
    #[allow(clippy::too_many_arguments)] // the board call's parts, its answer and events, and the one check made earlier under the lock
    pub(super) fn dispatch_provenance(
        &self,
        g: &Inner,
        node: &str,
        call: &agora_protocol::v1::BoardCall,
        project: &str,
        answer: &crate::board::Answer,
        events: &[Body],
        give: Option<bool>,
        claim: Option<u64>,
    ) -> (Vec<(String, Vec<u8>)>, Vec<DispatchForget>) {
        let caller = crate::projection::qualified(node, &call.from_agent);
        let claimed = (call.tool == "task_claim"
            && matches!(
                answer.verdict,
                crate::board::Verdict::Done {
                    is_error: false,
                    ..
                }
            ))
        .then(|| serde_json::from_str::<serde_json::Value>(&call.arguments_json).ok())
        .flatten()
        .and_then(|v| v["task_id"].as_str().map(str::to_string));
        let mut row = None;
        let mut claim_row = None;
        if let (Some(task), true) = (
            &claimed,
            call.dispatch_ref.len() == crate::dispatch_ref::REF_LEN,
        ) {
            let run = <[u8; 16]>::try_from(call.from_run_id.as_slice())
                .ok()
                .filter(|run| {
                    g.view.agents.get(&caller).is_some_and(|a| {
                        a.running && !a.forgotten && a.node_id == node && a.run_id == Some(*run)
                    })
                });
            let user = run.filter(|_| give != Some(false)).and_then(|_| {
                self.dispatch_refs.consume(
                    &call.dispatch_ref,
                    node,
                    project,
                    task,
                    &call.from_agent,
                    std::time::Instant::now(),
                )
            });
            if let (Some(run), Some(user)) = (run, user) {
                row = Some(crate::dispatch_ref::bound_row(
                    project,
                    task,
                    &crate::dispatch_ref::Provenance {
                        user,
                        agent: caller.clone(),
                        run,
                        verified: false,
                        by_leader: give.is_some(),
                    },
                    &call.dispatch_ref,
                ));
            }
            // t-18985: even a forgotten reference or lapsed grant may make a legacy claim. Its identity grants no provenance or rights:
            // it only lets this node release the exact claim whose answer it never heard. Keep the live-run check and the original length.
            if run.is_some() {
                if let Some(claim) = claim {
                    claim_row = Some(crate::dispatch_ref::claim_row(
                        project,
                        task,
                        &caller,
                        &call.dispatch_ref,
                        claim,
                    ));
                }
            }
        }
        let forgotten = events
            .iter()
            .filter_map(|b| match b {
                Body::TaskChanged(e) if e.project_id == project => Some(e),
                _ => None,
            })
            .filter_map(|e| {
                let new_claim = claimed.as_deref() == Some(e.task_id.as_str());
                let other = |agent: &str| agent != e.claimed_by_agent_id;
                let provenance = !(new_claim && row.is_some())
                    && crate::dispatch_ref::get(self.store(), project, &e.task_id)
                        .ok()
                        .flatten()
                        .is_some_and(|p| new_claim || other(&p.agent));
                let claim = !(new_claim && claim_row.is_some())
                    && crate::dispatch_ref::claim_agent(self.store(), project, &e.task_id)
                        .ok()
                        .flatten()
                        .is_some_and(|agent| new_claim || other(&agent));
                (provenance || claim).then(|| DispatchForget {
                    task: e.task_id.clone(),
                    provenance,
                    claim,
                })
            })
            .collect();
        (row.into_iter().chain(claim_row).collect(), forgotten)
    }

    /// ADR-0131 Amendment A: `task_take_next` for the run `call.from_run_id` of agent `call.from_agent` of `node`, under the hub's
    /// lock (the board, the view's marks and the outcome rows cannot move meanwhile). In order: the link's capability, the limits, the
    /// run (running on this node, in this project), the owner's settings and allow-lists, the board's join; then the run's sequence
    /// (0 recovers, an older one is stale, the same one is answered again); then a claim the run already holds; then the first marked
    /// open task the board lets it claim, ordered by rank, then priority, then creation order. A claim, its `TaskPickedUp` and the outcome row
    /// are stored in one transaction.
    pub(super) fn take_next(
        &self,
        g: &mut Inner,
        node: &str,
        call: &agora_protocol::v1::BoardCall,
        project: &str,
        key: &str,
        now_ms: u64,
    ) -> crate::board::Answer {
        use crate::board::{answer, tool_error, Verdict};
        use crate::task_pickup as tp;
        use agora_protocol::ErrorCode;
        use serde_json::json;
        let fail = |code: ErrorCode, k: &str, v: &str| {
            answer(Verdict::Done {
                result: tool_error(code, k, v),
                is_error: true,
            })
        };
        let off = |reason: &str| fail(ErrorCode::TaskPickupOff, "reason", reason);
        let internal = || fail(ErrorCode::Internal, "incident_id", "task_pickup.take");
        let ok = |v: &serde_json::Value| {
            answer(Verdict::Done {
                result: json!({"content": [{"type": "text", "text": v.to_string()}], "isError": false}),
                is_error: false,
            })
        };
        let cap = agora_protocol::handshake::BOARD_TAKE_NEXT_V1;
        if !self.router.has_capability(node, cap) {
            return fail(ErrorCode::ProtocolCapabilityMissing, "capability", cap);
        }
        if let Err(limit) = g.pickup_rate.admit_node(now_ms, node) {
            return fail(ErrorCode::RateLimited, "limit", &limit.to_string());
        }
        let Ok(run) = <[u8; 16]>::try_from(call.from_run_id.as_slice()) else {
            return off("unknown_run");
        };
        let caller = crate::projection::qualified(node, &call.from_agent);
        let Some(agent) = g.view.agents.get(&caller).filter(|a| {
            a.running
                && !a.forgotten
                && !a.awaiting_restart_start
                && a.node_id == node
                && a.run_id == Some(run)
                && agora_core::fold_project_id(&a.project_id) == project
        }) else {
            return off("unknown_run");
        };
        let (kind, skips) = (agent.kind.clone(), agent.skips_permissions);
        // A recovery (sequence 0) claims nothing and is followed at once by the node's real request, so only the node's limit counts it.
        if call.request_seq != 0 {
            if let Err(limit) = g
                .pickup_rate
                .admit_run(now_ms, project, node, &tp_hex(&run))
            {
                return fail(ErrorCode::RateLimited, "limit", &limit.to_string());
            }
        }
        let Ok(settings) = tp::settings(self.store(), project) else {
            return internal();
        };
        if !settings.enabled {
            return off("owner_off");
        }
        if !g.view.review_projects.contains(project) {
            return off("review_off");
        }
        if crate::board::nodes_with(&g.view, project).len() < 2 {
            return off("not_shared");
        }
        if !settings.node_ids.iter().any(|n| n == node) {
            return off("node");
        }
        if !settings.agent_kinds.contains(&kind) {
            return off("kind");
        }
        // The node says this before it asks; the hub, which recorded the run's start, says it too.
        if skips {
            return off("skips_permissions");
        }
        if self.boards.joining(project, now_ms) {
            return fail(ErrorCode::BoardUnavailable, "project_id", project);
        }
        // Rows of runs that ended go first, so the rows are bounded by the running runs.
        let view = &g.view;
        if tp::prune(self.store(), project, |n, a, r| {
            view.agents
                .get(&crate::projection::qualified(n, a))
                .is_some_and(|x| x.running && x.node_id == n && x.run_id == Some(*r))
        })
        .is_err()
        {
            return internal();
        }
        let row_key = tp::outcome_key(project, node, &run);
        let Ok(stored) = tp::outcome(self.store(), &row_key) else {
            return internal();
        };
        let seq = call.request_seq;
        match &stored {
            _ if seq == 0 => {
                return ok(&stored.map_or_else(
                    || json!({"outcome": "empty", "request_seq": 0}),
                    |o| o.result,
                ));
            }
            Some(o) if seq < o.seq => {
                return fail(
                    ErrorCode::TaskPickupStale,
                    "committed_seq",
                    &o.seq.to_string(),
                );
            }
            Some(o) if seq == o.seq => return ok(&o.result),
            _ => {}
        }
        let row = |result: serde_json::Value| tp::Outcome {
            project: project.to_string(),
            node: node.to_string(),
            agent: call.from_agent.clone(),
            run,
            seq,
            result,
        };
        // Every board call's own events (a released orphan's claim, say) are kept and stored with the answer, as for any board call.
        let mut kept: Vec<Body> = Vec::new();
        let mut board = |tool: &str, args: serde_json::Value| {
            let a = self.boards.call(
                &g.view,
                node,
                &call.from_agent,
                project,
                tool,
                &args.to_string(),
                now_ms,
            );
            kept.extend(a.events);
            match a.verdict {
                Verdict::Done {
                    result,
                    is_error: false,
                } => Some(agora_mesh::mcp::tool_result_value(&result)),
                _ => None,
            }
        };
        let before = self.boards.checkpoint(project);
        // A claim the run already holds is answered as it is; nothing new is claimed. A task in Review holds no slot.
        let Some(Some(claimed)) = board("task_list", json!({"status": "claimed"})) else {
            self.boards.restore(project, before);
            return internal();
        };
        let mut result = None;
        let mut picked = None;
        if let Some(task) = claimed.as_array().and_then(|ts| {
            ts.iter()
                .find(|t| t["owner"].as_str() == Some(caller.as_str()))
        }) {
            result = Some(json!({"outcome": "existing", "request_seq": seq, "task": task}));
        } else {
            let mut candidates: Vec<_> = g
                .view
                .tasks
                .iter()
                .filter(|(_, t)| {
                    t.project_id == project && t.pickup_eligible && !t.done && t.owner.is_empty()
                })
                .filter_map(|(k, t)| {
                    k.strip_prefix(&format!("{project}/"))
                        // t-6451 F2671 (ADR-0169 Amendment A): a card the shared flow is about to give is claimed only through that
                        // give, never by automatic pickup.
                        .filter(|id| !self.flow_gives_next(&g.view, project, id))
                        .map(|id| {
                            (
                                agora_mesh::broker::backlog_order(t.fields.as_ref()),
                                t.board_position,
                                id.to_owned(),
                            )
                        })
                })
                .collect();
            candidates.sort();
            for (_, _, task_id) in candidates {
                if board("task_claim", json!({"task_id": task_id})).is_none() {
                    continue;
                }
                let task = board("task_list", json!({"task_id": task_id}))
                    .flatten()
                    .and_then(|v| v.as_array().and_then(|ts| ts.first().cloned()))
                    .unwrap_or_else(|| json!({"task_id": task_id}));
                result = Some(json!({"outcome": "claimed", "request_seq": seq, "task": task}));
                picked = Some(task_id);
                break;
            }
        }
        let result = result.unwrap_or_else(|| json!({"outcome": "empty", "request_seq": seq}));
        let mut bodies = kept;
        if let Some(task_id) = picked {
            if let Some(anchor) = crate::task_anchor::capture(
                &g.view,
                self.board_owner_context(node, call),
                project,
                &task_id,
                &caller,
                now_ms,
            ) {
                bodies.push(anchor);
            }
            bodies.push(Body::TaskPickedUp(agora_protocol::v1::TaskPickedUp {
                project_id: project.to_string(),
                task_id,
                node_id: node.to_string(),
                agent_id: caller.clone(),
                run_id: run.to_vec(),
                at_ms: now_ms,
                rule: tp::RULE.into(),
            }));
        }
        let settings = [(row_key, row(result.clone()).encode())];
        let stored = if bodies.is_empty() {
            self.store().set_setting(&settings[0].0, &settings[0].1)
        } else {
            self.store_board(g, project, key, bodies, (&settings, None), now_ms)
        };
        match stored {
            Ok(()) => ok(&result),
            Err(_) => {
                self.boards.restore(project, before);
                internal()
            }
        }
    }
}

/// t-18379: the card a board call names (`task_id`, or the parent of a new subtask), if any.
fn named_task(arguments: &str) -> Option<String> {
    let args = serde_json::from_str::<serde_json::Value>(arguments).ok()?;
    let id = args["task_id"]
        .as_str()
        .or_else(|| args["parent_task_id"].as_str())?;
    Some(id.to_owned())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod authority_tests {
    use super::*;
    use agora_protocol::v1::{board_edit::Edit, BoardEdit, BoardTaskArchive, BoardTaskCreate};

    #[test]
    fn owner_archive_commits_the_row_and_cue_together() {
        let store = SqliteStore::open_in_memory().unwrap();
        for node in ["alpha", "beta"] {
            let checkout = Event {
                producer_id: node.into(),
                seq: 1,
                at_ms: 10,
                body: Some(Body::CheckoutDiscovered(
                    agora_protocol::v1::CheckoutDiscovered {
                        project_id: "p".into(),
                        checkout_id: "c".into(),
                        node_id: node.into(),
                        path: "/p".into(),
                    },
                )),
            };
            store
                .append(node, 1, 10, &checkout.encode_to_vec())
                .unwrap();
        }
        let hub = Hub::open(store).unwrap();
        let _alpha = hub.node_link_opened("alpha", Vec::new(), 20).unwrap();
        let _beta = hub.node_link_opened("beta", Vec::new(), 20).unwrap();
        let apply = |edit| {
            hub.board_edit(
                "owner",
                BoardEdit {
                    project_id: "p".into(),
                    edit: Some(edit),
                },
                21,
            )
        };
        let create = |title: &str, depends_on| {
            apply(Edit::Create(BoardTaskCreate {
                title: title.into(),
                depends_on,
                ..Default::default()
            }))
            .unwrap()
        };
        let prep = create("Prep", Vec::new());
        let work = create("Work", vec![prep.clone()]);
        let archive = |archived| {
            apply(Edit::Archive(BoardTaskArchive {
                task_id: prep.clone(),
                archived,
            }))
        };
        let present = || {
            let (view, pos) = hub.view();
            crate::server::snapshot_of(&view, pos).tasks
        };
        hub.store().lock().unwrap().execute_batch(
            "CREATE TRIGGER refuse_edit BEFORE INSERT ON settings WHEN NEW.key = 'board.p' BEGIN SELECT RAISE(ABORT, 'disk'); END;"
        ).unwrap();
        assert_eq!(
            archive(true).unwrap_err().code,
            agora_protocol::ErrorCode::Internal
        );
        assert_eq!(present().len(), 2);
        hub.store()
            .lock()
            .unwrap()
            .execute_batch("DROP TRIGGER refuse_edit")
            .unwrap();

        assert_eq!(archive(true).unwrap(), prep);
        let tasks = present();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].task_id, work);
        assert!(tasks[0].fields.as_ref().unwrap().waits_on_archived);
        let (rebuilt, pos) = View::rebuild(hub.store()).unwrap();
        assert_eq!(crate::server::snapshot_of(&rebuilt, pos).tasks, tasks);
        assert_eq!(archive(false).unwrap(), prep);
        let tasks = present();
        assert_eq!(tasks.len(), 2);
        assert!(tasks
            .iter()
            .all(|task| !task.fields.as_ref().unwrap().waits_on_archived));
    }
}
