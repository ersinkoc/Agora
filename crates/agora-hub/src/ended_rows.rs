//! The activity log rows of routed commands, written off the runtime's workers: a store held by another writer must not hold up the other
//! windows of the same worker. A window that left (`server::client::finish_unanswered`) hands every row over; a live one
//! (`server::commands::answer_ready`) only when the store is in use, and its answer waits for its row ([`EndedRows::settled`]).
//! Nothing is ever left out for want of room: a waiting command counts among its window's `MAX_INFLIGHT`, which bounds the queue.
//!
//! One queue for the whole hub, written in order by one blocking job at a time. Taking a row in is not an `await`: a task dropped in the
//! middle of a clean-up leaves no row behind that it already knew the end of. A stop writes what is queued
//! (`server::flush_audit_rollups_at_stop`); a row the process still ends without writing is counted as lost, like any other.
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, TryLockError};

use agora_protocol::v1::{self, command_ok, command_response, CommandResponse};
use agora_protocol::ErrorCode;

use crate::audit::{
    ApprovalDecision, Audit, ImmediateAuditWrite, MissingAnswer, MissingRow, RollupKey,
};
use crate::hub::AuditLoss;
use crate::store::{SqliteStore, StoreError};

/// Where a routed command's row stands (ADR-0049).
pub(crate) enum Record {
    /// It has none: not written down, or terminal input that may roll up.
    None,
    /// The row that says `sent`.
    Sent(i64),
    /// That row could not be written; the whole one is written with the answer.
    Missing(Box<MissingRow>),
    /// That row is in the queue. The command's end goes there too, behind it.
    Queued(Arc<First>),
}

/// A `sent` row in the queue and, once its turn came, its id (`None`: it could not be written).
pub(crate) struct First {
    row: MissingRow,
    id: OnceLock<Option<i64>>,
}

impl First {
    fn id(&self) -> Option<i64> {
        self.id.get().copied().flatten()
    }
}

/// How a command ended, for its row.
pub(crate) enum End {
    Answer {
        response: Box<CommandResponse>,
        fresh: bool,
        decision: Option<ApprovalDecision>,
        at_ms: u64,
    },
    /// No answer: the error's stable code.
    Without(ErrorCode),
}

impl End {
    /// `response` without the parts no row reads (a file's content can be megabytes, and the store can be held for seconds).
    pub(crate) fn answer(
        response: &CommandResponse,
        fresh: bool,
        decision: Option<ApprovalDecision>,
        at_ms: u64,
    ) -> Self {
        let result = response.result.as_ref().map(|result| match result {
            command_response::Result::Ok(v1::CommandOk {
                result: Some(command_ok::Result::AgentPromptBound(receipt)),
            }) => command_response::Result::Ok(v1::CommandOk {
                result: Some(command_ok::Result::AgentPromptBound(receipt.clone())),
            }),
            command_response::Result::Ok(_) => {
                command_response::Result::Ok(v1::CommandOk::default())
            }
            refused => refused.clone(),
        });
        Self::Answer {
            response: Box::new(CommandResponse {
                request_id: String::new(),
                result,
            }),
            fresh,
            decision,
            at_ms,
        }
    }
}

pub(crate) enum Row {
    /// The row that said `sent` gets its end.
    Sent { id: i64, end: End },
    /// The row that could not be written when the command was sent.
    Missing { row: Box<MissingRow>, end: End },
    /// A row that says `sent`.
    First(Arc<First>),
    /// The end of a command whose `sent` row was queued before it.
    Queued { first: Arc<First>, end: End },
    /// The one row of a command the hub answered itself.
    Whole {
        row: Box<MissingRow>,
        outcome: String,
    },
    /// Whatever else of an answer needs the store, in its place among the rows.
    Then(Box<dyn FnOnce() + Send>),
    /// Terminal input that does not count into its minute.
    Unrolled {
        key: RollupKey,
        at_ms: u64,
        outcome: String,
    },
    /// Everything queued before it is settled.
    Settled(tokio::sync::oneshot::Sender<()>),
    #[cfg(test)]
    Panics,
}

pub(crate) struct EndedRows {
    store: Arc<SqliteStore>,
    loss: Arc<AuditLoss>,
    queue: Mutex<VecDeque<Row>>,
    /// Held while the queue is written, so rows are written in order and a stop waits for the row in hand.
    writing: Mutex<()>,
}

fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl EndedRows {
    pub(crate) fn new(store: Arc<SqliteStore>, loss: Arc<AuditLoss>) -> Arc<Self> {
        Arc::new(Self {
            store,
            loss,
            queue: Mutex::default(),
            writing: Mutex::default(),
        })
    }

    /// Takes `row` in and sees that it is written: by a job of its own on the runtime, else before this returns, since a thread outside it
    /// holds up no window.
    pub(crate) fn push(self: &Arc<Self>, row: Row) {
        let first = {
            let mut queue = locked(&self.queue);
            queue.push_back(row);
            queue.len() == 1
        };
        // With rows in front of it, the job that writes those has not looked for the last time yet.
        if first {
            let rows = Arc::clone(self);
            match tokio::runtime::Handle::try_current() {
                Ok(runtime) => drop(runtime.spawn_blocking(move || rows.write_queued())),
                Err(_) => rows.write_queued(),
            }
        }
    }

    /// Resolves once everything pushed so far is written, or counted as lost.
    pub(crate) async fn settled(self: &Arc<Self>) {
        let (done, wait) = tokio::sync::oneshot::channel();
        self.push(Row::Settled(done));
        let _ = wait.await;
    }

    /// Writes with `write` on this worker when nothing competes: no row waits and the store is free. `None`: the store is in use.
    ///
    /// An error is no loss yet, whatever it says: with no wait, SQLite can answer "busy" to any statement (a read, the commit), not only
    /// to the first lock. `write` is one transaction, rolled back by its drop when it fails, so nothing of it is in the store and the
    /// row is handed over (or kept for its answer): the queue writes it with the usual wait, and counts it when that fails too.
    fn at_once<T>(
        &self,
        write: impl FnOnce(&Audit<'_>) -> Result<T, StoreError>,
    ) -> Option<Result<T, StoreError>> {
        let _one = match self.writing.try_lock() {
            Ok(one) => one,
            Err(TryLockError::Poisoned(one)) => one.into_inner(),
            Err(TryLockError::WouldBlock) => return None,
        };
        if !locked(&self.queue).is_empty() {
            return None;
        }
        let audit = Audit::at_once(&self.store);
        let wrote = write(&audit);
        (wrote.is_ok() || !audit.missed()).then_some(wrote)
    }

    /// The row that a command of `who` is on its way. `row` makes the one to hand over or keep; its `held` id stands for it meanwhile.
    pub(crate) fn sent(
        self: &Arc<Self>,
        write: impl FnOnce(&Audit<'_>) -> Result<i64, StoreError>,
        row: impl FnOnce() -> MissingRow,
        held: impl FnOnce() -> i64,
    ) -> Record {
        let wrote = self.at_once(write);
        if let Some(Ok(id)) = wrote {
            return Record::Sent(id);
        }
        let mut row = row();
        row.hold_report(&self.store, held());
        if wrote.is_some() {
            self.loss.note_delayed(row.log_action());
            return Record::Missing(Box::new(row));
        }
        let first = Arc::new(First {
            row,
            id: OnceLock::new(),
        });
        self.push(Row::First(Arc::clone(&first)));
        Record::Queued(first)
    }

    /// Whether rows wait or are being written.
    pub(crate) fn waits(&self) -> bool {
        !locked(&self.queue).is_empty()
            || matches!(self.writing.try_lock(), Err(TryLockError::WouldBlock))
    }

    /// The one row of a command the hub answered itself, with its id when it was written on the spot. A person's `decision` is always
    /// handed over: a machine's report can come with it, a second row.
    pub(crate) fn whole(
        self: &Arc<Self>,
        action: &str,
        decision: bool,
        write: impl FnOnce(&Audit<'_>) -> ImmediateAuditWrite,
        row: impl FnOnce() -> MissingRow,
        outcome: &str,
    ) -> Option<i64> {
        if !decision {
            let wrote = self.at_once(|audit| {
                let wrote = write(audit);
                match wrote.id {
                    Some(id) => Ok((id, wrote.delayed)),
                    None => Err(StoreError("not written yet".into())),
                }
            });
            match wrote {
                Some(Ok((id, delayed))) => {
                    if delayed {
                        self.loss.note_delayed(action);
                    }
                    return Some(id);
                }
                Some(Err(_)) => self.loss.note_delayed(action),
                None => {}
            }
        }
        self.push(Row::Whole {
            row: Box::new(row()),
            outcome: outcome.to_owned(),
        });
        None
    }

    /// How a live window's command ended. `true`: handed over, so the answer waits for [`Self::settled`]. A person's decision always is:
    /// its end can bring a machine's report with it, a second row.
    pub(crate) fn answered(
        self: &Arc<Self>,
        record: Record,
        response: &CommandResponse,
        fresh: bool,
        decision: Option<ApprovalDecision>,
        at_ms: u64,
    ) -> bool {
        let id = match &record {
            Record::None => return false,
            Record::Sent(id) => Some(*id),
            Record::Queued(first) => first.id(),
            Record::Missing(_) => None,
        };
        if let Some(id) = id.filter(|_| decision.is_none()) {
            let wrote =
                self.at_once(|audit| audit.finish_response(id, response, fresh, None, at_ms));
            if matches!(wrote, Some(Ok(()))) {
                return false;
            }
        }
        self.ended(record, End::answer(response, fresh, decision, at_ms));
        true
    }

    /// Hands over how a command ended.
    pub(crate) fn ended(self: &Arc<Self>, record: Record, end: End) {
        self.push(match record {
            Record::None => return,
            Record::Sent(id) => Row::Sent { id, end },
            Record::Missing(row) => Row::Missing { row, end },
            Record::Queued(first) => Row::Queued { first, end },
        });
    }

    /// Terminal input that does not count into its minute, from a live window. `true`: handed over.
    pub(crate) fn unrolled(self: &Arc<Self>, key: RollupKey, at_ms: u64, outcome: String) -> bool {
        let wrote = self.at_once(|audit| audit.record_unrolled(&key, at_ms, &outcome));
        if matches!(wrote, Some(Ok(_))) {
            return false;
        }
        self.push(Row::Unrolled {
            key,
            at_ms,
            outcome,
        });
        true
    }

    /// Writes what is queued, in order. Blocks on the store.
    pub(crate) fn write_queued(&self) {
        let _one = locked(&self.writing);
        loop {
            let next = locked(&self.queue).pop_front();
            let Some(row) = next else { return };
            let action = row.log_action().to_owned();
            // A panic in one row must not leave the ones behind it waiting for a job that is gone.
            let wrote = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.write(row)));
            if wrote.is_err() {
                self.loss.note(&action, "finish_or_report_missing");
            }
        }
    }

    /// Counts what is still queued as lost: the store is held longer than a stop waits. The row in hand may still be written.
    pub(crate) fn give_up(&self) {
        let left = std::mem::take(&mut *locked(&self.queue));
        self.lost(left);
    }

    fn lost(&self, left: VecDeque<Row>) {
        for row in left {
            match &row {
                // Its sender goes with it, so whoever waited goes on.
                Row::Settled(_) | Row::Then(_) => continue,
                // One command is one loss, by its `sent` row.
                Row::First(first) => drop(first.id.set(None)),
                Row::Queued { first, .. } if first.id.get() == Some(&None) => continue,
                _ => {}
            }
            self.loss.note(row.log_action(), "finish_or_report_missing");
        }
    }

    fn write(&self, row: Row) {
        let audit = Audit::new(&self.store);
        let row = match row {
            Row::Queued { first, end } => match first.id() {
                Some(id) => Row::Sent { id, end },
                None => return self.write_missing(&first.row, &end),
            },
            row => row,
        };
        match row {
            Row::First(first) => {
                let id = first.row.record_sent(&self.store).ok();
                if id.is_none() {
                    self.loss.note_delayed(first.row.log_action());
                }
                let _ = first.id.set(id);
            }
            Row::Whole { row, outcome } => {
                let wrote = row.record_whole(&self.store, &outcome);
                if wrote.delayed {
                    self.loss.note_delayed(row.log_action());
                }
                if let Some(part) = wrote.missing {
                    self.loss.note(row.log_action(), part);
                }
            }
            // Turned into one of the two others above.
            Row::Queued { .. } => {}
            Row::Then(then) => then(),
            Row::Sent { id, end } => {
                let finished = match &end {
                    End::Answer {
                        response,
                        fresh,
                        decision,
                        at_ms,
                    } => audit.finish_response(id, response, *fresh, *decision, *at_ms),
                    End::Without(code) => audit.finish(id, code.as_str()),
                };
                if finished.is_err() {
                    self.loss.note("routed", "finish_or_report_missing");
                }
            }
            Row::Missing { row, end } => self.write_missing(&row, &end),
            Row::Unrolled {
                key,
                at_ms,
                outcome,
            } => {
                if audit.record_unrolled(&key, at_ms, &outcome).is_err() {
                    self.loss.note("TerminalInput", "row_missing");
                }
            }
            Row::Settled(done) => {
                let _ = done.send(());
            }
            #[cfg(test)]
            Row::Panics => std::panic::resume_unwind(Box::new("a row that panics")),
        }
    }

    fn write_missing(&self, row: &MissingRow, end: &End) {
        let answer = match end {
            End::Answer {
                response,
                fresh,
                decision,
                at_ms,
            } => MissingAnswer::Response {
                response,
                fresh: *fresh,
                decision: *decision,
                at_ms: *at_ms,
            },
            End::Without(code) => MissingAnswer::Error(code.as_str()),
        };
        row.record_or_note(&self.store, answer, &self.loss);
    }
}

impl Row {
    fn log_action(&self) -> &str {
        match self {
            Self::Missing { row, .. } | Self::Whole { row, .. } => row.log_action(),
            Self::First(first) | Self::Queued { first, .. } => first.row.log_action(),
            Self::Unrolled { .. } => "TerminalInput",
            _ => "routed",
        }
    }
}

/// The process ends with rows that no job got to (a store held past the stop's own limits).
impl Drop for EndedRows {
    fn drop(&mut self) {
        self.give_up();
    }
}
