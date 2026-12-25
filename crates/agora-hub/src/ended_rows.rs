//! The activity log rows of commands whose window has left (`server::client::finish_unanswered`), written off the runtime's workers: a
//! store held by another writer must not hold up the other windows of the same worker.
//!
//! One queue for the whole hub, written in order by one blocking job at a time. Taking a row in is not an `await`: a task dropped in the
//! middle of a clean-up leaves no row behind that it already knew the end of. A stop writes what is queued
//! (`server::flush_audit_rollups_at_stop`); a row the process still ends without writing is counted as lost, like any other.
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use agora_protocol::v1::{self, command_ok, command_response, CommandResponse};
use agora_protocol::ErrorCode;

use crate::audit::{ApprovalDecision, Audit, MissingAnswer, MissingRow, RollupKey};
use crate::hub::AuditLoss;
use crate::store::SqliteStore;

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
        response: CommandResponse,
        fresh: bool,
        decision: Option<ApprovalDecision>,
        at_ms: u64,
    ) -> Self {
        let result = response.result.map(|result| match result {
            command_response::Result::Ok(v1::CommandOk {
                result: Some(command_ok::Result::AgentPromptBound(receipt)),
            }) => command_response::Result::Ok(v1::CommandOk {
                result: Some(command_ok::Result::AgentPromptBound(receipt)),
            }),
            command_response::Result::Ok(_) => {
                command_response::Result::Ok(v1::CommandOk::default())
            }
            refused => refused,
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

    /// Takes `row` in and sees that it is written. Called on the runtime.
    pub(crate) fn push(self: &Arc<Self>, row: Row) {
        let first = {
            let mut queue = locked(&self.queue);
            queue.push_back(row);
            queue.len() == 1
        };
        // With rows in front of it, the job that writes those has not looked for the last time yet.
        if first {
            let rows = Arc::clone(self);
            drop(tokio::task::spawn_blocking(move || rows.write_queued()));
        }
    }

    /// Everything pushed so far is written, or counted as lost.
    pub(crate) async fn settled(self: &Arc<Self>) {
        let (done, wait) = tokio::sync::oneshot::channel();
        self.push(Row::Settled(done));
        let _ = wait.await;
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
            // Its sender goes with it, so whoever waited goes on.
            if !matches!(row, Row::Settled(_)) {
                self.loss.note(row.log_action(), "finish_or_report_missing");
            }
        }
    }

    fn write(&self, row: Row) {
        let audit = Audit::new(&self.store);
        match row {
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
            Row::Missing { row, end } => {
                let answer = match &end {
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
}

impl Row {
    fn log_action(&self) -> &str {
        match self {
            Self::Missing { row, .. } => row.log_action(),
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
