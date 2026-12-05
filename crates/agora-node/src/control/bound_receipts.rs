//! ADR-0153: bounded, device-owned receipts. Terminal records never contain the reviewed text.

use super::*;
use std::sync::Weak;
use v1::agent_prompt_bound_receipt::State;

const PER_RUN: usize = 8;
const PER_NODE: usize = 32;
const MAX_RECORDS: usize = 256;
const RETAIN_MS: u64 = 10 * 60 * 1000;

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(super) struct Key {
    pub device: String,
    pub input: [u8; 16],
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Binding {
    pub agent: AgentId,
    pub run: [u8; 16],
    pub digest: [u8; 32],
    pub source: Option<v1::PreviewPromptSource>,
    pub deadline: u64,
}

#[derive(Debug)]
pub(super) enum Nonce {
    Spent,
    Used,
    Unavailable,
}

#[derive(Debug)]
pub(super) enum Admission {
    New(v1::AgentPromptBoundReceipt, Ticket),
    Existing(v1::AgentPromptBoundReceipt),
    Lost,
}

#[derive(Clone, Debug)]
pub(super) struct Ticket {
    key: Key,
    // A worker holding this ticket cannot act on a later receipt that reused a now-forgotten key.
    order: u64,
    // Delivery owns a ticket until it has released the request. This also covers a worker that unwinds.
    _work: Arc<()>,
}

#[derive(Clone)]
pub(super) enum Outcome {
    Delivered,
    Cancelled(Error),
    Unconfirmed(Error),
}

enum Phase {
    Waiting,
    Executing,
    Finished { outcome: Outcome, keep_until: u64 },
}

struct Record {
    order: u64,
    binding: Binding,
    phase: Phase,
    work: Weak<()>,
}

#[derive(Default)]
pub(super) struct Receipts {
    records: Mutex<HashMap<Key, Record>>,
    next_order: AtomicU64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Turn {
    Ready,
    Wait,
    Gone,
}

fn exhausted(limit: usize) -> Error {
    Error::new(ErrorCode::AgentQueueFull).with("limit", limit as i64)
}

fn expired() -> Error {
    Error::new(ErrorCode::ApprovalExpired).with("approval_id", "agent.prompt_bound")
}

fn unknown() -> Error {
    Error::new(ErrorCode::AgentInputUnknown)
}

impl Record {
    fn active(&self) -> bool {
        !matches!(self.phase, Phase::Finished { .. }) || self.work.strong_count() > 0
    }

    fn finish(&mut self, outcome: Outcome, now: u64) {
        self.phase = Phase::Finished {
            outcome,
            keep_until: now.saturating_add(RETAIN_MS),
        };
    }

    fn wire(&self, key: &Key, queue_len: usize, now: u64) -> v1::AgentPromptBoundReceipt {
        let (state, error) = match &self.phase {
            Phase::Executing if self.binding.deadline <= now => {
                (State::Unconfirmed, Some(unknown().to_info()))
            }
            Phase::Waiting | Phase::Executing => (State::Queued, None),
            Phase::Finished { outcome, .. } => match outcome {
                Outcome::Delivered => (State::Delivered, None),
                Outcome::Cancelled(error) => (State::Cancelled, Some(error.to_info())),
                Outcome::Unconfirmed(error) => (State::Unconfirmed, Some(error.to_info())),
            },
        };
        v1::AgentPromptBoundReceipt {
            input_id: key.input.to_vec(),
            agent_id: self.binding.agent.as_str().to_string(),
            run_id: self.binding.run.to_vec(),
            state: state.into(),
            queue_len: if state == State::Queued {
                queue_len as u32
            } else {
                0
            },
            error,
        }
    }
}

impl Receipts {
    fn locked(&self, now: u64) -> MutexGuard<'_, HashMap<Key, Record>> {
        let mut records = self
            .records
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        records.retain(|_, record| {
            if matches!(record.phase, Phase::Waiting) && record.binding.deadline <= now {
                record.finish(Outcome::Cancelled(expired()), now);
            }
            !matches!(record.phase, Phase::Finished { keep_until, .. } if keep_until <= now && !record.active())
        });
        records
    }

    fn run_queued(records: &HashMap<Key, Record>, agent: &AgentId, run: [u8; 16]) -> usize {
        records
            .values()
            .filter(|record| {
                record.active() && record.binding.agent == *agent && record.binding.run == run
            })
            .count()
    }

    /// The caller has verified the signer and applicable policy. Check exact retries under the same lock as nonce spend and
    /// receipt admission. Each active entry reserves one terminal record slot, so a completion never evicts another receipt.
    pub(super) fn reserve(
        &self,
        key: Key,
        binding: Binding,
        now: u64,
        spend: impl FnOnce() -> Nonce,
    ) -> Result<Admission, Error> {
        let mut records = self.locked(now);
        let run_queued = Self::run_queued(&records, &binding.agent, binding.run);
        if let Some(record) = records.get(&key) {
            if record.binding != binding {
                return Err(Error::new(ErrorCode::AgentInputConflict));
            }
            return Ok(Admission::Existing(record.wire(&key, run_queued, now)));
        }
        if binding.deadline <= now {
            return Err(expired());
        }
        if run_queued >= PER_RUN {
            return Err(exhausted(PER_RUN));
        }
        if records.values().filter(|record| record.active()).count() >= PER_NODE {
            return Err(exhausted(PER_NODE));
        }
        if records.len() >= MAX_RECORDS {
            return Err(exhausted(MAX_RECORDS));
        }
        let order = self
            .next_order
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |order| {
                order.checked_add(1)
            })
            .map_err(|_| {
                Error::new(ErrorCode::Internal).with("incident_id", "agent.prompt_bound.order")
            })?;
        match spend() {
            Nonce::Used => return Ok(Admission::Lost),
            Nonce::Unavailable => {
                return Err(
                    Error::new(ErrorCode::Internal).with("incident_id", "agent.prompt_bound.nonce")
                )
            }
            Nonce::Spent => {}
        }
        let work = Arc::new(());
        let ticket = Ticket {
            key: key.clone(),
            order,
            _work: Arc::clone(&work),
        };
        let record = Record {
            order,
            binding,
            phase: Phase::Waiting,
            work: Arc::downgrade(&work),
        };
        let receipt = record.wire(&key, run_queued + 1, now);
        records.insert(key, record);
        Ok(Admission::New(receipt, ticket))
    }

    pub(super) fn retry(
        &self,
        key: &Key,
        binding: &Binding,
        now: u64,
    ) -> Result<Option<v1::AgentPromptBoundReceipt>, Error> {
        let records = self.locked(now);
        let Some(record) = records.get(key) else {
            return Ok(None);
        };
        if record.binding != *binding {
            return Err(Error::new(ErrorCode::AgentInputConflict));
        }
        Ok(Some(record.wire(
            key,
            Self::run_queued(&records, &binding.agent, binding.run),
            now,
        )))
    }

    pub(super) fn read(
        &self,
        key: &Key,
        agent: &AgentId,
        run: [u8; 16],
        now: u64,
    ) -> Result<Option<v1::AgentPromptBoundReceipt>, Error> {
        let records = self.locked(now);
        let Some(record) = records.get(key) else {
            return Ok(None);
        };
        if record.binding.agent != *agent || record.binding.run != run {
            return Err(Error::new(ErrorCode::AgentInputConflict));
        }
        Ok(Some(record.wire(
            key,
            Self::run_queued(&records, agent, run),
            now,
        )))
    }

    fn turn_locked(records: &HashMap<Key, Record>, ticket: &Ticket) -> Turn {
        let Some(record) = records.get(&ticket.key) else {
            return Turn::Gone;
        };
        if record.order != ticket.order || !matches!(record.phase, Phase::Waiting) {
            return Turn::Gone;
        }
        if records.values().any(|other| {
            other.active()
                && other.order < record.order
                && other.binding.agent == record.binding.agent
                && other.binding.run == record.binding.run
        }) {
            Turn::Wait
        } else {
            Turn::Ready
        }
    }

    pub(super) fn turn(&self, ticket: &Ticket, now: u64) -> Turn {
        Self::turn_locked(&self.locked(now), ticket)
    }

    /// Transition just before anything can be written. A pre-write expiry and a late delivery callback cannot race into a send.
    pub(super) fn begin(&self, ticket: &Ticket, now: u64) -> bool {
        let mut records = self.locked(now);
        if Self::turn_locked(&records, ticket) != Turn::Ready {
            return false;
        }
        let Some(record) = records.get_mut(&ticket.key) else {
            return false;
        };
        record.phase = Phase::Executing;
        true
    }

    pub(super) fn finish(&self, ticket: &Ticket, outcome: Outcome, now: u64) {
        if let Some(record) = self
            .locked(now)
            .get_mut(&ticket.key)
            .filter(|record| record.order == ticket.order)
        {
            record.work = Weak::new();
            if !matches!(record.phase, Phase::Finished { .. }) {
                record.finish(outcome, now);
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn key(n: u16) -> Key {
        let mut input = [0; 16];
        input[..2].copy_from_slice(&n.to_le_bytes());
        Key {
            device: "fixture".into(),
            input,
        }
    }

    fn binding(run: u8, deadline: u64) -> Binding {
        Binding {
            agent: AgentId::new("fixture"),
            run: [run; 16],
            digest: [42; 32],
            source: None,
            deadline,
        }
    }

    fn admit(receipts: &Receipts, k: Key, b: Binding, now: u64) -> Ticket {
        let Admission::New(receipt, ticket) = receipts.reserve(k, b, now, || Nonce::Spent).unwrap()
        else {
            panic!("expected a new reservation");
        };
        assert_eq!(receipt.state(), State::Queued);
        ticket
    }

    #[test]
    fn exact_read_and_retry_keep_original_input_and_other_bindings_conflict() {
        let receipts = Receipts::default();
        let k = key(1);
        let b = binding(1, 200);
        let ticket = admit(&receipts, k.clone(), b.clone(), 100);
        assert_eq!(
            receipts.retry(&k, &b, 100).unwrap().unwrap().state(),
            State::Queued
        );
        assert!(receipts.begin(&ticket, 101));
        assert!(!receipts.begin(&ticket, 102));
        receipts.finish(&ticket, Outcome::Delivered, 103);
        assert!(
            matches!(receipts.reserve(k.clone(), b.clone(), 104, || panic!("exact retry spends no nonce")).unwrap(), Admission::Existing(r) if r.state() == State::Delivered)
        );
        for change in [
            Binding {
                digest: [43; 32],
                ..b.clone()
            },
            Binding {
                run: [2; 16],
                ..b.clone()
            },
            Binding {
                deadline: 201,
                ..b.clone()
            },
            Binding {
                source: Some(v1::PreviewPromptSource {
                    node_id: "n".into(),
                    forward_id: "f".into(),
                }),
                ..b.clone()
            },
        ] {
            assert_eq!(
                receipts
                    .reserve(k.clone(), change, 104, || panic!(
                        "conflict spends no nonce"
                    ))
                    .unwrap_err()
                    .code,
                ErrorCode::AgentInputConflict
            );
        }
        assert_eq!(
            receipts
                .read(&k, &b.agent, b.run, 104)
                .unwrap()
                .unwrap()
                .state(),
            State::Delivered
        );
    }

    #[test]
    fn only_a_known_spent_nonce_without_a_receipt_is_lost() {
        let receipts = Receipts::default();
        assert_eq!(
            receipts
                .reserve(key(1), binding(1, 200), 100, || Nonce::Unavailable)
                .unwrap_err()
                .code,
            ErrorCode::Internal
        );
        assert!(matches!(
            receipts
                .reserve(key(1), binding(1, 200), 100, || Nonce::Used)
                .unwrap(),
            Admission::Lost
        ));
        assert!(receipts
            .read(&key(1), &binding(1, 200).agent, [1; 16], 100)
            .unwrap()
            .is_none());
    }

    #[test]
    fn expiration_blocks_the_first_write_and_a_late_callback_cannot_replace_the_receipt() {
        let receipts = Receipts::default();
        let k = key(1);
        let b = binding(1, 200);
        let ticket = admit(&receipts, k.clone(), b.clone(), 100);
        assert!(!receipts.begin(&ticket, 200));
        receipts.finish(&ticket, Outcome::Delivered, 201);
        assert_eq!(
            receipts
                .read(&k, &b.agent, b.run, 202)
                .unwrap()
                .unwrap()
                .state(),
            State::Cancelled
        );
        assert!(receipts
            .read(&k, &b.agent, b.run, 200 + RETAIN_MS)
            .unwrap()
            .is_none());
    }

    #[test]
    fn expired_work_counts_until_its_worker_releases_it_even_after_receipt_retention() {
        let receipts = Receipts::default();
        let tickets = (0..PER_NODE as u16)
            .map(|n| admit(&receipts, key(n), binding(n as u8, 200), 100))
            .collect::<Vec<_>>();
        let now = 200 + RETAIN_MS;
        let first = binding(0, 200);
        assert_eq!(
            receipts
                .read(&key(0), &first.agent, first.run, 200)
                .unwrap()
                .unwrap()
                .state(),
            State::Cancelled
        );
        assert_eq!(
            receipts
                .read(&key(0), &first.agent, first.run, now)
                .unwrap()
                .unwrap()
                .state(),
            State::Cancelled
        );
        assert!(!receipts.begin(&tickets[0], now));
        assert_eq!(
            receipts
                .reserve(key(100), binding(100, now + 10), now, || panic!(
                    "retained work still fills the node"
                ))
                .unwrap_err()
                .code,
            ErrorCode::AgentQueueFull
        );
        receipts.finish(&tickets[0], Outcome::Delivered, now);
        assert!(receipts
            .read(&key(0), &first.agent, first.run, now)
            .unwrap()
            .is_none());
        admit(&receipts, key(100), binding(100, now + 10), now);
        drop(tickets);
        assert!(receipts
            .read(&key(1), &first.agent, [1; 16], now + RETAIN_MS)
            .unwrap()
            .is_none());
    }

    #[test]
    fn one_runs_input_waits_in_admission_order_without_delaying_other_runs() {
        let receipts = Receipts::default();
        let b = binding(1, 200);
        let first = admit(&receipts, key(9), b.clone(), 100);
        let second = admit(&receipts, key(3), b, 100);
        let other = admit(&receipts, key(5), binding(2, 200), 100);
        assert!(receipts.turn(&second, 101) == Turn::Wait);
        assert!(receipts.begin(&first, 101));
        assert!(!receipts.begin(&second, 101));
        assert!(receipts.begin(&other, 101));
        receipts.finish(&first, Outcome::Delivered, 102);
        assert!(receipts.turn(&first, 103) == Turn::Gone);
        assert!(receipts.begin(&second, 103));
    }

    #[test]
    fn obsolete_tickets_cannot_change_a_later_record_with_the_same_key() {
        let receipts = Receipts::default();
        let k = key(1);
        let old = admit(&receipts, k.clone(), binding(1, 110), 100);
        receipts.finish(&old, Outcome::Delivered, 105);
        let now = 105 + RETAIN_MS;
        let new = admit(&receipts, k, binding(2, now + 10), now);
        assert!(!receipts.begin(&old, now));
        receipts.finish(&old, Outcome::Delivered, now);
        assert!(receipts.begin(&new, now));
    }

    #[test]
    fn admission_reserves_capacity_without_evicting_an_unexpired_receipt() {
        let receipts = Receipts::default();
        let k = |n| key(n as u16);
        let mut tickets = Vec::new();
        for n in 0..PER_RUN {
            tickets.push(admit(&receipts, k(n), binding(1, 200), 100));
        }
        assert_eq!(
            receipts
                .reserve(k(PER_RUN), binding(1, 200), 100, || panic!(
                    "a full run spends no nonce"
                ))
                .unwrap_err()
                .code,
            ErrorCode::AgentQueueFull
        );
        for n in PER_RUN..PER_NODE {
            tickets.push(admit(&receipts, k(n), binding(n as u8, 200), 100));
        }
        assert_eq!(
            receipts
                .reserve(k(PER_NODE), binding(254, 200), 100, || panic!(
                    "a full node spends no nonce"
                ))
                .unwrap_err()
                .code,
            ErrorCode::AgentQueueFull
        );
        for ticket in tickets {
            receipts.finish(&ticket, Outcome::Unconfirmed(unknown()), 101);
        }
        for n in PER_NODE..MAX_RECORDS {
            let ticket = admit(&receipts, k(n), binding(1, 200), 102);
            receipts.finish(&ticket, Outcome::Delivered, 103);
        }
        assert_eq!(
            receipts
                .reserve(k(MAX_RECORDS), binding(1, 200), 104, || panic!(
                    "full receipts spend no nonce"
                ))
                .unwrap_err()
                .code,
            ErrorCode::AgentQueueFull
        );
        assert_eq!(
            receipts
                .read(&k(0), &binding(1, 200).agent, [1; 16], 104)
                .unwrap()
                .unwrap()
                .state(),
            State::Unconfirmed
        );
    }
}
