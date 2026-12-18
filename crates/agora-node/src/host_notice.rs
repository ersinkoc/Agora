//! ADR-0190 decision 3 (slice 4): the wake of a host-mode run. The node does not type a notice into such a run: it posts a
//! `notifications/agora/unread` line here, the run's MCP connections (the ones `agora mesh stdio` holds, past `initialize`) each take
//! it once and write it, and the host answers with `agora/notify_ack` on the report socket. The delivery waits for that answer:
//! [`ACK_WAIT`] from the moment a connection wrote the line (not from when it was posted), and [`WRITE_WAIT`] for a connection to take
//! it at all. A retry posts the same `notice_id` again. Entries are kept per agent and run, so an acknowledgement from a later run of
//! the same agent never answers an earlier run's notice.

use std::collections::HashMap;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use agora_core::AgentId;

/// How long the host has to acknowledge a notice once a connection wrote it (ADR-0190 decision 3: 5 s).
pub const ACK_WAIT: Duration = Duration::from_secs(5);
/// How long a posted notice may wait for one of the run's connections to take it before the run counts as having no reader.
pub const WRITE_WAIT: Duration = Duration::from_secs(2);

/// The host's word for what it did with a wake (`agora/notify_ack`'s `reason`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    Ok,
    Busy,
    ApprovalPending,
    Disabled,
    RateLimited,
}

impl Reason {
    pub fn parse(word: &str) -> Option<Self> {
        Some(match word {
            "ok" => Self::Ok,
            "busy" => Self::Busy,
            "approval_pending" => Self::ApprovalPending,
            "disabled" => Self::Disabled,
            "rate_limited" => Self::RateLimited,
            _ => return None,
        })
    }

    pub fn word(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Busy => "busy",
            Self::ApprovalPending => "approval_pending",
            Self::Disabled => "disabled",
            Self::RateLimited => "rate_limited",
        }
    }
}

/// An acknowledgement as the host sent it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ack {
    pub accepted: bool,
    pub turn_started: bool,
    pub reason: Reason,
}

/// What came of waiting for a notice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Waited {
    /// The host answered.
    Acked(Ack),
    /// No connection of the run took the notice in [`WRITE_WAIT`]: nothing reached the host.
    NoReader,
    /// A connection wrote it, and no answer came in [`ACK_WAIT`].
    Unanswered,
    /// Another notice took its place, or the run's entry was dropped (it ended).
    Replaced,
}

/// An acknowledgement that matches no notice waiting for one: another run's, an old `notice_id`, or one already answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stale;

struct Pending {
    run: Option<[u8; 16]>,
    notice_id: String,
    line: String,
    generation: u64,
    posted_at: Instant,
    written_at: Option<Instant>,
    /// Whether this notice waits for an answer (`unread: 0` does not).
    answered_by_host: bool,
    ack: Option<Ack>,
}

#[derive(Default)]
struct State {
    pending: HashMap<AgentId, Pending>,
    generation: u64,
    /// Acknowledgements per agent in the current second: (its start, how many), for [`HostNotices::admit_ack`].
    acks: HashMap<AgentId, (Instant, u32)>,
}

/// The most acknowledgements of one agent taken in a second (as plan-limit reports), counted only for lines from the run's own process
/// with its token; more are refused `rate`.
pub const ACKS_PER_SECOND: u32 = 5;

/// The host-mode runs' notices waiting to be written and answered.
#[derive(Default)]
pub struct HostNotices {
    state: Mutex<State>,
    changed: Condvar,
}

impl HostNotices {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Posts `line` (a whole `notifications/agora/unread` message) for `agent`'s `run`, replacing what was there; returns its
    /// generation, which [`Self::wait`] takes. `answered` is false for `unread: 0`, which the host never acknowledges.
    pub fn post(
        &self,
        agent: &AgentId,
        run: Option<[u8; 16]>,
        notice_id: &str,
        line: String,
        answered: bool,
        now: Instant,
    ) -> u64 {
        let mut state = self.lock();
        state.generation += 1;
        let generation = state.generation;
        // The same wake posted again (its retry): an answer to the first try that came in meanwhile is kept, so the retry ends at once.
        let kept = state
            .pending
            .get(agent)
            .filter(|p| p.run == run && p.notice_id == notice_id)
            .and_then(|p| p.ack);
        state.pending.insert(
            agent.clone(),
            Pending {
                run,
                notice_id: notice_id.to_owned(),
                line,
                generation,
                posted_at: now,
                written_at: None,
                answered_by_host: answered,
                ack: kept,
            },
        );
        self.changed.notify_all();
        generation
    }

    /// For one of `agent`'s connections, past MCP `initialize`: the posted line it has not written yet (`seen` is the generation it
    /// wrote last, kept by the connection), marked written now when it is the first connection to take it. A connection stays tied to
    /// the run it was opened by (`conn_run`, when the node knew it): it never writes another run's wake.
    pub fn unwritten(
        &self,
        agent: &AgentId,
        conn_run: Option<[u8; 16]>,
        seen: &mut u64,
        now: Instant,
    ) -> Option<String> {
        let mut state = self.lock();
        let pending = state.pending.get_mut(agent)?;
        if conn_run.is_some() && pending.run.is_some() && conn_run != pending.run {
            return None;
        }
        if pending.generation <= *seen {
            return None;
        }
        *seen = pending.generation;
        pending.written_at.get_or_insert(now);
        let line = pending.line.clone();
        self.changed.notify_all();
        Some(line)
    }

    /// The host's acknowledgement of `notice_id` from `agent`'s `run`: taken once, for the notice waiting now.
    pub fn ack(
        &self,
        agent: &AgentId,
        run: Option<[u8; 16]>,
        notice_id: &str,
        ack: Ack,
    ) -> Result<(), Stale> {
        let mut state = self.lock();
        let pending = state.pending.get_mut(agent).ok_or(Stale)?;
        if pending.run != run
            || pending.notice_id != notice_id
            || !pending.answered_by_host
            || pending.ack.is_some()
        {
            return Err(Stale);
        }
        pending.ack = Some(ack);
        self.changed.notify_all();
        Ok(())
    }

    /// Whether one more acknowledgement line from `agent` is read now: at most [`ACKS_PER_SECOND`] in a second.
    pub fn admit_ack(&self, agent: &AgentId, now: Instant) -> bool {
        let mut state = self.lock();
        // Only agents that sent one in the last second are kept.
        state
            .acks
            .retain(|_, (since, _)| now.saturating_duration_since(*since) < Duration::from_secs(1));
        let (_, count) = state.acks.entry(agent.clone()).or_insert((now, 0));
        *count += 1;
        *count <= ACKS_PER_SECOND
    }

    /// Waits for what becomes of the notice of `generation` (see [`Waited`]), with [`WRITE_WAIT`] and [`ACK_WAIT`] as given.
    pub fn wait(
        &self,
        agent: &AgentId,
        generation: u64,
        write_wait: Duration,
        ack_wait: Duration,
    ) -> Waited {
        let mut state = self.lock();
        loop {
            let Some(pending) = state
                .pending
                .get(agent)
                .filter(|p| p.generation == generation)
            else {
                return Waited::Replaced;
            };
            if let Some(ack) = pending.ack {
                return Waited::Acked(ack);
            }
            let now = Instant::now();
            let until = match pending.written_at {
                None => pending.posted_at + write_wait,
                Some(at) => at + ack_wait,
            };
            if now >= until {
                return if pending.written_at.is_none() {
                    Waited::NoReader
                } else {
                    Waited::Unanswered
                };
            }
            state = self
                .changed
                .wait_timeout(state, until - now)
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
        }
    }

    /// Drops `agent`'s entry (its run ended, or the notice is settled), when it is still the one of `generation` (any, for `None`).
    pub fn clear(&self, agent: &AgentId, generation: Option<u64>) {
        let mut state = self.lock();
        if state
            .pending
            .get(agent)
            .is_some_and(|p| generation.is_none_or(|g| p.generation == g))
        {
            state.pending.remove(agent);
            self.changed.notify_all();
        }
    }
}

/// The `notifications/agora/unread` line for `unread` items, `direct` of them not channel posts, of these `kinds` (sorted, unique),
/// under `notice_id` (ADR-0190 decision 3: counts and words only, never text; no `from` in version 1).
pub fn unread_line(unread: usize, direct: usize, kinds: &[&str], notice_id: &str) -> String {
    let mut kinds: Vec<&str> = kinds.to_vec();
    kinds.sort_unstable();
    kinds.dedup();
    serde_json::json!({
        "jsonrpc": "2.0",
        "method": "notifications/agora/unread",
        "params": {"unread": unread, "direct": direct, "kinds": kinds, "notice_id": notice_id},
    })
    .to_string()
}

/// A new `notice_id`: 16 random bytes in hex (a retry reuses the one it was given).
pub fn new_notice_id() -> String {
    let mut bytes = [0u8; 16];
    if getrandom(&mut bytes).is_err() {
        // A clock-based id still differs between notices; it is an id, not a secret.
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        bytes = nanos.to_le_bytes();
    }
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn getrandom(bytes: &mut [u8]) -> Result<(), ring::error::Unspecified> {
    use ring::rand::SecureRandom;
    ring::rand::SystemRandom::new().fill(bytes)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::sync::Arc;

    const RUN: Option<[u8; 16]> = Some([1; 16]);
    const OK: Ack = Ack {
        accepted: true,
        turn_started: true,
        reason: Reason::Ok,
    };

    /// The line holds counts, sorted kinds and the notice id, nothing else.
    #[test]
    fn the_unread_line_says_counts_and_words_only() {
        let line = unread_line(3, 2, &["message", "ask", "message"], "n1");
        let v: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert_eq!(v["method"], "notifications/agora/unread");
        assert_eq!(
            v["params"],
            serde_json::json!({"unread": 3, "direct": 2, "kinds": ["ask", "message"], "notice_id": "n1"})
        );
        assert_ne!(new_notice_id(), new_notice_id());
        assert_eq!(new_notice_id().len(), 32);
    }

    /// At most [`ACKS_PER_SECOND`] acknowledgement lines of one agent a second; another agent's are counted apart.
    #[test]
    fn acknowledgements_are_bounded_per_agent_and_second() {
        let n = HostNotices::default();
        let (a, b) = (AgentId::new("agent-1"), AgentId::new("agent-2"));
        let t0 = Instant::now();
        for _ in 0..ACKS_PER_SECOND {
            assert!(n.admit_ack(&a, t0));
        }
        assert!(!n.admit_ack(&a, t0));
        assert!(n.admit_ack(&b, t0));
        assert!(n.admit_ack(&a, t0 + Duration::from_secs(1)));
    }

    /// Each connection writes a notice once; the first write starts the answer's clock; an answer ends the wait.
    #[test]
    fn a_written_notice_is_answered_once() {
        let n = Arc::new(HostNotices::default());
        let a = AgentId::new("agent-1");
        let generation = n.post(&a, RUN, "n1", "LINE".into(), true, Instant::now());
        let (mut first, mut second) = (0, 0);
        assert_eq!(
            n.unwritten(&a, RUN, &mut first, Instant::now()).as_deref(),
            Some("LINE")
        );
        assert_eq!(
            n.unwritten(&a, RUN, &mut first, Instant::now()),
            None,
            "once per connection"
        );
        assert_eq!(
            n.unwritten(&a, Some([9; 16]), &mut second, Instant::now()),
            None,
            "a connection of another run of the agent"
        );
        assert_eq!(
            n.unwritten(&a, RUN, &mut second, Instant::now()).as_deref(),
            Some("LINE")
        );
        let waiter = {
            let (n, a) = (n.clone(), a.clone());
            std::thread::spawn(move || n.wait(&a, generation, WRITE_WAIT, ACK_WAIT))
        };
        std::thread::sleep(Duration::from_millis(50));
        // Another run's answer, another notice's, and a second answer are stale.
        assert_eq!(n.ack(&a, Some([2; 16]), "n1", OK), Err(Stale));
        assert_eq!(n.ack(&a, RUN, "n0", OK), Err(Stale));
        assert_eq!(n.ack(&a, RUN, "n1", OK), Ok(()));
        assert_eq!(n.ack(&a, RUN, "n1", OK), Err(Stale));
        assert_eq!(waiter.join().unwrap(), Waited::Acked(OK));
    }

    /// No connection took it: no reader; written and never answered: unanswered after the answer's wait, counted from the write.
    #[test]
    fn an_untaken_or_unanswered_notice_ends_its_wait() {
        let n = HostNotices::default();
        let a = AgentId::new("agent-1");
        let short = Duration::from_millis(100);
        let generation = n.post(&a, RUN, "n1", "L".into(), true, Instant::now());
        assert_eq!(n.wait(&a, generation, short, short), Waited::NoReader);
        let generation = n.post(&a, RUN, "n1", "L".into(), true, Instant::now());
        std::thread::sleep(Duration::from_millis(60));
        let mut seen = 0;
        let written = Instant::now();
        n.unwritten(&a, RUN, &mut seen, written).unwrap();
        assert_eq!(n.wait(&a, generation, short, short), Waited::Unanswered);
        assert!(written.elapsed() >= short, "the clock starts at the write");
        // A retry posts the same id again: every connection writes it once more.
        let retry = n.post(&a, RUN, "n1", "L".into(), true, Instant::now());
        assert_eq!(
            n.unwritten(&a, RUN, &mut seen, Instant::now()).as_deref(),
            Some("L")
        );
        assert_eq!(n.ack(&a, RUN, "n1", OK), Ok(()));
        assert_eq!(n.wait(&a, retry, short, short), Waited::Acked(OK));
    }

    /// An answer to the first try that comes in before the retry is posted is kept by the retry (which then ends at once); a wake of
    /// another `notice_id` keeps nothing of it.
    #[test]
    fn a_late_answer_is_kept_across_the_retry_and_dropped_for_a_new_wake() {
        let n = HostNotices::default();
        let a = AgentId::new("agent-1");
        let short = Duration::from_millis(100);
        let first = n.post(&a, RUN, "n1", "L".into(), true, Instant::now());
        let mut seen = 0;
        n.unwritten(&a, RUN, &mut seen, Instant::now()).unwrap();
        assert_eq!(n.wait(&a, first, short, short), Waited::Unanswered);
        // Late: after the first wait ended, before the retry is posted.
        assert_eq!(n.ack(&a, RUN, "n1", OK), Ok(()));
        let retry = n.post(&a, RUN, "n1", "L".into(), true, Instant::now());
        assert_eq!(n.wait(&a, retry, ACK_WAIT, ACK_WAIT), Waited::Acked(OK));
        // A new wake: the kept answer is not its own.
        let next = n.post(&a, RUN, "n2", "L".into(), true, Instant::now());
        assert_eq!(n.wait(&a, next, short, short), Waited::NoReader);
        // Nor is another run's wake of the same id.
        assert_eq!(n.ack(&a, RUN, "n2", OK), Ok(()));
        let other = n.post(&a, Some([2; 16]), "n2", "L".into(), true, Instant::now());
        assert_eq!(n.wait(&a, other, short, short), Waited::NoReader);
    }

    /// `unread: 0` is never answered; a notice replaced or cleared ends the wait of the earlier one.
    #[test]
    fn a_quiet_notice_takes_no_answer_and_a_replaced_one_ends_its_wait() {
        let n = HostNotices::default();
        let a = AgentId::new("agent-1");
        let first = n.post(&a, RUN, "n1", "L".into(), true, Instant::now());
        let _quiet = n.post(&a, RUN, "n2", "Q".into(), false, Instant::now());
        assert_eq!(n.ack(&a, RUN, "n2", OK), Err(Stale));
        assert_eq!(n.wait(&a, first, ACK_WAIT, ACK_WAIT), Waited::Replaced);
        n.clear(&a, None);
        let mut seen = 0;
        assert_eq!(n.unwritten(&a, RUN, &mut seen, Instant::now()), None);
    }

    #[test]
    fn the_reasons_are_the_adrs_words() {
        for word in ["ok", "busy", "approval_pending", "disabled", "rate_limited"] {
            assert_eq!(Reason::parse(word).unwrap().word(), word);
        }
        assert_eq!(Reason::parse("OK"), None);
    }
}
