//! K18 (decided 2026-12-03): a signed decision the hub did not see through to its end still gets its Activity row, as the signer
//! device's, marked. Plain data (no store; the clock is passed in), so every order of events is tested without a hub.
//!
//! The node's `ApprovalResolved` says who signed and what, never how the node got the decision, so only the hub can tell:
//! - **Late:** the hub forwarded a signed `ApprovalResolve` for that request and it never reached an answer (`node.timeout`, or
//!   `node.offline` whether the send failed or the machine went away), then the machine reported the decision anyway (or had
//!   already, while the command was still waiting).
//! - **From the machine:** the hub forwarded nothing for that request that it still remembers, or what it forwarded was refused
//!   (by the hub, or by the machine with another code): decided at the machine, or answered after Agora started again (its memory
//!   is gone). The wording stays neutral for that reason (agent-113's ruling).
//! - **Nothing:** the forwarded command ended `ok`; its own decision row is the record.
//!
//! A report the hub knows nothing about is held for [`HOLD_MS`] before it is written "from the machine" (agent-113's review: the
//! hub sends a command before it writes its row, so a fast machine's report can come in between). At most one row per request
//! (whatever order the answers and report come in), at most [`MAX_TRACKED`] requests and in-flight rows remembered, and at most
//! [`REPORTS_PER_MINUTE`] reports taken from one machine a minute.
use std::collections::{BTreeSet, HashMap, VecDeque};

/// The cap on remembered requests and forwarded rows. Past either limit, the oldest requests are forgotten.
pub const MAX_TRACKED: usize = 4096;
/// How long a report the hub knows nothing about waits for the hub's own row of a command it may have just sent.
pub const HOLD_MS: u64 = 2_000;
/// The most reports one machine has taken a minute; past it they are dropped, and one log line says so.
pub const REPORTS_PER_MINUTE: u32 = 60;
const MINUTE_MS: u64 = 60_000;

/// How a reported decision's row is marked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Late,
    Machine,
}

impl Mark {
    /// The outcome's suffix (`allowed_once:late`), after the colon style of other rows.
    pub fn suffix(self) -> &'static str {
        match self {
            Self::Late => ":late",
            Self::Machine => ":machine",
        }
    }
}

/// How a forwarded command (or one the hub refused before sending) ended, for this purpose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    /// `ok`: the command's own row records the decision.
    Ok,
    /// It never reached an answer (`node.timeout`, `node.offline`): a report after it is late.
    Lost,
    /// Refused with any other code (`auth.forbidden`, `approval.signature_invalid`, `approval.already_decided`, ...): the hub's
    /// command decided nothing, so a report is the machine's own.
    Refused,
}

impl Ending {
    pub fn of(outcome: &str) -> Self {
        match outcome {
            "ok" => Self::Ok,
            "node.timeout" | "node.offline" => Self::Lost,
            _ => Self::Refused,
        }
    }
}

#[derive(Debug)]
enum State<T> {
    /// A report the hub knows nothing about, since `since` (hub clock), waiting [`HOLD_MS`] for a row of a command just sent.
    Held { report: T, since: u64 },
    /// Forwarded rows are on their way. A report waits until one succeeds or every row has settled.
    Pending {
        rows: BTreeSet<i64>,
        report: Option<T>,
        lost: bool,
    },
    /// The forwarded command never reached an answer and nothing was reported yet.
    Lost,
    /// Recorded (by the command's own row or a marked one): nothing more for this request.
    Done,
}

/// What [`Tracker::reported`] did with a report.
#[derive(Debug, PartialEq, Eq)]
pub enum Taken<T> {
    /// Write this row now.
    Write(Mark, T),
    /// Kept (held, or waiting for a command's answer) or already recorded: nothing to write now.
    Kept,
    /// The machine's reports for this minute are used up; `log` on the first one dropped.
    Capped { log: bool },
}

/// The requests the hub forwarded a signed decision for, by `<node>/<approval id>`, and the audit row of each forwarded command.
#[derive(Debug)]
pub struct Tracker<T> {
    states: HashMap<String, State<T>>,
    rows: HashMap<i64, String>,
    order: VecDeque<String>,
    rates: HashMap<String, (u64, u32)>,
    held: usize,
    cap: usize,
}

impl<T> Default for Tracker<T> {
    fn default() -> Self {
        Self::with_cap(MAX_TRACKED)
    }
}

impl<T> Tracker<T> {
    pub fn with_cap(cap: usize) -> Self {
        Self {
            states: HashMap::new(),
            rows: HashMap::new(),
            order: VecDeque::new(),
            rates: HashMap::new(),
            held: 0,
            cap,
        }
    }

    /// Whether any report waits for [`Self::due`].
    pub fn holds(&self) -> bool {
        self.held > 0
    }

    /// A new key's first state (the key is not in the table).
    fn set(&mut self, key: &str, state: State<T>) {
        if matches!(state, State::Held { .. }) {
            self.held += 1;
        }
        self.states.insert(key.to_string(), state);
        self.order.push_back(key.to_string());
        self.evict();
    }

    /// Past the cap, the oldest keys go. A key forgotten and remembered again may sit twice in the order and go at its first place:
    /// a little early, never more than the cap.
    fn evict(&mut self) {
        while self.order.len() > self.cap || self.rows.len() > self.cap {
            let Some(old) = self.order.pop_front() else {
                break;
            };
            match self.states.remove(&old) {
                Some(State::Held { .. }) => self.held -= 1,
                Some(State::Pending { rows, .. }) => {
                    for row in rows {
                        self.rows.remove(&row);
                    }
                }
                _ => {}
            }
        }
    }

    /// The hub forwarded a signed decision for `key`, recorded as audit row `row` (outcome `sent`).
    pub fn sent(&mut self, key: &str, row: i64) {
        let (mut rows, report, lost) = match self.states.remove(key) {
            Some(State::Done) => {
                self.states.insert(key.to_string(), State::Done);
                return;
            }
            Some(State::Held { report, .. }) => {
                self.held -= 1;
                (BTreeSet::new(), Some(report), false)
            }
            Some(State::Pending { rows, report, lost }) => (rows, report, lost),
            Some(State::Lost) => (BTreeSet::new(), None, false),
            None => {
                self.order.push_back(key.to_string());
                (BTreeSet::new(), None, false)
            }
        };
        rows.insert(row);
        self.rows.insert(row, key.to_string());
        self.states
            .insert(key.to_string(), State::Pending { rows, report, lost });
        self.evict();
    }

    /// A failed sent-row insert held a report under a temporary negative id.
    /// Replace it once the real audit row was appended at answer time.
    pub fn replace_row(&mut self, temporary: i64, row: i64) {
        let Some(key) = self.rows.remove(&temporary) else {
            return;
        };
        if let Some(State::Pending { rows, .. }) = self.states.get_mut(&key) {
            if rows.remove(&temporary) {
                rows.insert(row);
                self.rows.insert(row, key);
            }
        }
    }

    /// The hub refused or could not send a signed decision for `key` before forwarding it (a row that never was `sent`).
    pub fn not_sent(&mut self, key: &str, ending: Ending) -> Option<(Mark, T)> {
        match ending {
            // The send failed: lost as a command that went unanswered.
            Ending::Lost => self.lost(key),
            // Refused here: nothing changes; a report stays the machine's own.
            Ending::Ok | Ending::Refused => None,
        }
    }

    fn lost(&mut self, key: &str) -> Option<(Mark, T)> {
        match self.states.remove(key) {
            Some(State::Held { report, .. }) => {
                self.held -= 1;
                self.states.insert(key.to_string(), State::Done);
                Some((Mark::Late, report))
            }
            Some(State::Pending { rows, report, .. }) => {
                self.states.insert(
                    key.to_string(),
                    State::Pending {
                        rows,
                        report,
                        lost: true,
                    },
                );
                None
            }
            Some(State::Done) => {
                self.states.insert(key.to_string(), State::Done);
                None
            }
            Some(State::Lost) => {
                self.states.insert(key.to_string(), State::Lost);
                None
            }
            None => {
                self.set(key, State::Lost);
                None
            }
        }
    }

    /// Forwarded command `row` ended. Returns a report that waited for it, to write now: late after a lost command, the machine's own
    /// after a refused one.
    pub fn answered(&mut self, row: i64, ending: Ending) -> Option<(Mark, T)> {
        let key = self.rows.remove(&row)?;
        let (mut rows, report, lost) = match self.states.remove(&key)? {
            State::Pending { rows, report, lost } => (rows, report, lost),
            state => {
                self.states.insert(key, state);
                return None;
            }
        };
        rows.remove(&row);
        if ending == Ending::Ok {
            for other in rows {
                self.rows.remove(&other);
            }
            self.states.insert(key, State::Done);
            return None;
        }
        let lost = lost || ending == Ending::Lost;
        if !rows.is_empty() {
            self.states
                .insert(key, State::Pending { rows, report, lost });
            return None;
        }
        if let Some(report) = report {
            self.states.insert(key, State::Done);
            return Some((if lost { Mark::Late } else { Mark::Machine }, report));
        }
        if lost {
            self.states.insert(key, State::Lost);
        }
        None
    }

    /// The machine `node` reported a signed decision for `key` at `now_ms` (hub clock).
    pub fn reported(&mut self, key: &str, node: &str, report: T, now_ms: u64) -> Taken<T> {
        let rate = self.rates.entry(node.to_string()).or_insert((now_ms, 0));
        if now_ms.saturating_sub(rate.0) >= MINUTE_MS {
            *rate = (now_ms, 0);
        }
        if rate.1 >= REPORTS_PER_MINUTE {
            rate.1 = rate.1.saturating_add(1);
            return Taken::Capped {
                log: rate.1 == REPORTS_PER_MINUTE + 1,
            };
        }
        rate.1 += 1;
        match self.states.get_mut(key) {
            Some(State::Done) | Some(State::Held { .. }) => Taken::Kept,
            Some(State::Pending {
                report: waiting, ..
            }) => {
                // The first report waits; a second for the same request adds nothing.
                if waiting.is_none() {
                    *waiting = Some(report);
                }
                Taken::Kept
            }
            Some(State::Lost) => {
                self.states.insert(key.to_string(), State::Done);
                Taken::Write(Mark::Late, report)
            }
            None => {
                self.set(
                    key,
                    State::Held {
                        report,
                        since: now_ms,
                    },
                );
                Taken::Kept
            }
        }
    }

    /// The held reports whose wait is over at `now_ms` (all of them when `all`, at a stop), to write "from the machine".
    pub fn due(&mut self, now_ms: u64, all: bool) -> Vec<T> {
        if self.held == 0 {
            return Vec::new();
        }
        let keys: Vec<String> = self
            .states
            .iter()
            .filter(|(_, s)| {
                matches!(s, State::Held { since, .. } if all || now_ms.saturating_sub(*since) >= HOLD_MS)
            })
            .map(|(k, _)| k.clone())
            .collect();
        let mut out = Vec::with_capacity(keys.len());
        for key in keys {
            if let Some(State::Held { report, .. }) = self.states.remove(&key) {
                self.held -= 1;
                self.states.insert(key, State::Done);
                out.push(report);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T0: u64 = 1_000_000;

    fn write<T>(t: Taken<T>) -> Option<(Mark, T)> {
        match t {
            Taken::Write(m, r) => Some((m, r)),
            _ => None,
        }
    }

    #[test]
    fn a_command_that_ends_ok_is_its_own_record_whatever_the_order() {
        let mut t = Tracker::default();
        t.sent("n/a", 1);
        assert_eq!(t.answered(1, Ending::Ok), None);
        assert_eq!(t.reported("n/a", "n", "r", T0), Taken::Kept);
        assert!(t.due(T0 + HOLD_MS, true).is_empty());
        // The report first, then the answer.
        t.sent("n/b", 2);
        assert_eq!(t.reported("n/b", "n", "r", T0), Taken::Kept);
        assert_eq!(t.answered(2, Ending::Ok), None);
        assert!(t.due(T0 + HOLD_MS, true).is_empty());
    }

    #[test]
    fn a_successful_attempt_records_the_decision_even_with_a_second_refusal() {
        for refusal_first in [false, true] {
            let mut t = Tracker::default();
            t.sent("n/a", 1);
            t.sent("n/a", 2);
            if refusal_first {
                assert_eq!(t.answered(2, Ending::Refused), None);
            }
            assert_eq!(t.reported("n/a", "n", "r", T0), Taken::Kept);
            assert_eq!(t.answered(1, Ending::Ok), None);
            if !refusal_first {
                assert_eq!(t.answered(2, Ending::Refused), None);
            }
            assert!(t.due(T0 + HOLD_MS, true).is_empty());
            assert!(t.rows.is_empty());
            t.rows.insert(2, "n/a".into());
            assert_eq!(t.answered(2, Ending::Refused), None);
            assert!(matches!(t.states.get("n/a"), Some(State::Done)));
        }
    }

    #[test]
    fn a_lost_attempt_waits_for_other_attempts_before_marking_a_report() {
        let mut t = Tracker::default();
        t.sent("n/a", 1);
        t.sent("n/a", 2);
        assert_eq!(t.reported("n/a", "n", "r", T0), Taken::Kept);
        assert_eq!(t.answered(1, Ending::Lost), None);
        assert_eq!(t.answered(2, Ending::Refused), Some((Mark::Late, "r")));

        t.sent("n/b", 3);
        assert_eq!(t.reported("n/b", "n", "s", T0), Taken::Kept);
        assert_eq!(t.not_sent("n/b", Ending::Lost), None);
        assert_eq!(t.answered(3, Ending::Ok), None);
        assert!(t.due(T0 + HOLD_MS, true).is_empty());
        assert!(t.rows.is_empty());
    }

    #[test]
    fn duplicate_attempts_share_the_tracker_row_budget() {
        let mut t = Tracker::<()>::with_cap(2);
        t.sent("n/a", 1);
        t.sent("n/a", 2);
        assert_eq!(t.rows.len(), 2);
        t.sent("n/b", 3);
        assert!(!t.states.contains_key("n/a"));
        assert!(!t.rows.contains_key(&1));
        assert!(!t.rows.contains_key(&2));
        assert!(t.rows.contains_key(&3));
    }

    // Review finding 2: the hub sends before it writes its row; a report in between waits and is no row of its own.
    #[test]
    fn a_report_before_the_hubs_own_row_is_held_and_then_recorded_by_the_command() {
        let mut t = Tracker::default();
        assert_eq!(t.reported("n/a", "n", "r", T0), Taken::Kept);
        assert!(t.holds());
        t.sent("n/a", 1);
        assert!(!t.holds());
        assert_eq!(t.answered(1, Ending::Ok), None);
        assert!(t.due(T0 + 10 * HOLD_MS, true).is_empty());
        // The same, and the command is then lost: late.
        assert_eq!(t.reported("n/b", "n", "r", T0), Taken::Kept);
        t.sent("n/b", 2);
        assert_eq!(t.answered(2, Ending::Lost), Some((Mark::Late, "r")));
    }

    #[test]
    fn a_held_report_is_written_from_the_machine_after_its_wait() {
        let mut t = Tracker::default();
        assert_eq!(t.reported("n/a", "n", "r", T0), Taken::Kept);
        assert!(t.due(T0 + HOLD_MS - 1, false).is_empty());
        assert_eq!(t.due(T0 + HOLD_MS, false), ["r"]);
        assert!(!t.holds());
        assert_eq!(t.reported("n/a", "n", "again", T0 + HOLD_MS), Taken::Kept);
        assert!(
            t.due(T0 + 10 * HOLD_MS, true).is_empty(),
            "one row per request"
        );
        // At a stop, everything held goes at once.
        t.reported("n/b", "n", "s", T0);
        assert_eq!(t.due(T0, true), ["s"]);
    }

    #[test]
    fn a_report_after_a_lost_command_is_late_once() {
        let mut t = Tracker::default();
        t.sent("n/a", 1);
        assert_eq!(t.answered(1, Ending::Lost), None);
        assert_eq!(
            write(t.reported("n/a", "n", "r", T0)),
            Some((Mark::Late, "r"))
        );
        assert_eq!(t.reported("n/a", "n", "r2", T0), Taken::Kept);
        // The report waited for the command, which is then lost.
        t.sent("n/b", 2);
        assert_eq!(t.reported("n/b", "n", "r", T0), Taken::Kept);
        assert_eq!(t.answered(2, Ending::Lost), Some((Mark::Late, "r")));
        assert_eq!(t.reported("n/b", "n", "r3", T0), Taken::Kept);
    }

    // Review finding 1: a send that failed offline arms "late"; a refusal by the hub changes nothing.
    #[test]
    fn a_send_that_failed_is_lost_and_a_refusal_here_is_nothing() {
        let mut t = Tracker::default();
        assert_eq!(t.not_sent("n/a", Ending::Lost), None);
        assert_eq!(
            write(t.reported("n/a", "n", "r", T0)),
            Some((Mark::Late, "r"))
        );
        // A held report and then the failed send: late at once.
        assert_eq!(t.reported("n/b", "n", "r", T0), Taken::Kept);
        assert_eq!(t.not_sent("n/b", Ending::Lost), Some((Mark::Late, "r")));
        // Refused by the hub (a viewer's resolve): the machine's report is its own.
        assert_eq!(t.not_sent("n/c", Ending::Refused), None);
        assert_eq!(t.reported("n/c", "n", "r", T0), Taken::Kept);
        assert_eq!(t.due(T0 + HOLD_MS, false), ["r"]);
    }

    // Review finding 3: only an unanswered command arms "late"; any other refusal by the machine makes a report its own.
    #[test]
    fn a_command_the_machine_refused_leaves_the_report_the_machines() {
        assert_eq!(Ending::of("ok"), Ending::Ok);
        assert_eq!(Ending::of("node.timeout"), Ending::Lost);
        assert_eq!(Ending::of("node.offline"), Ending::Lost);
        assert_eq!(Ending::of("approval.signature_invalid"), Ending::Refused);
        assert_eq!(Ending::of("approval.already_decided"), Ending::Refused);
        let mut t = Tracker::default();
        t.sent("n/a", 1);
        assert_eq!(t.answered(1, Ending::Refused), None);
        assert_eq!(t.reported("n/a", "n", "r", T0), Taken::Kept);
        assert_eq!(t.due(T0 + HOLD_MS, false), ["r"]);
        // The report waited for the refused command: the machine's, now.
        t.sent("n/b", 2);
        assert_eq!(t.reported("n/b", "n", "r", T0), Taken::Kept);
        assert_eq!(t.answered(2, Ending::Refused), Some((Mark::Machine, "r")));
    }

    #[test]
    fn a_second_try_after_a_lost_one_waits_for_its_own_answer() {
        let mut t = Tracker::default();
        t.sent("n/a", 1);
        assert_eq!(t.answered(1, Ending::Lost), None);
        t.sent("n/a", 2);
        assert_eq!(t.reported("n/a", "n", "r", T0), Taken::Kept);
        assert_eq!(
            t.answered(2, Ending::Ok),
            None,
            "the second try's own row records it"
        );
        assert_eq!(
            t.answered(1, Ending::Lost),
            None,
            "the first row is answered once"
        );
    }

    #[test]
    fn one_machine_is_capped_at_its_reports_a_minute() {
        let mut t: Tracker<u32> = Tracker::default();
        for i in 0..REPORTS_PER_MINUTE {
            assert_eq!(t.reported(&format!("n/{i}"), "n", i, T0), Taken::Kept);
        }
        assert_eq!(t.reported("n/x", "n", 0, T0), Taken::Capped { log: true });
        assert_eq!(t.reported("n/y", "n", 0, T0), Taken::Capped { log: false });
        // Another machine has its own count; a minute later this one has a new one.
        assert_eq!(t.reported("m/x", "m", 0, T0), Taken::Kept);
        assert_eq!(t.reported("n/z", "n", 0, T0 + MINUTE_MS), Taken::Kept);
    }

    #[test]
    fn the_oldest_requests_are_forgotten_past_the_cap() {
        let mut t = Tracker::with_cap(2);
        t.sent("n/a", 1);
        t.sent("n/b", 2);
        t.sent("n/c", 3);
        // n/a and its row are gone: its answer does nothing and its report reads "from the machine".
        assert_eq!(t.answered(1, Ending::Lost), None);
        assert_eq!(t.reported("n/a", "n", "r", T0), Taken::Kept);
        assert_eq!(t.due(T0 + HOLD_MS, false), ["r"]);
        assert!(t.states.len() <= 2 && t.rows.len() <= 2);
        assert!(!t.holds());
    }
}
