//! ADR-0147 Amendment A point 2: which agents' unread counts the node tells the hub about now.
//!
//! The node looks at its running agents' unread mesh messages (count and the oldest one's time) about once a second. A change is
//! passed on at most once every [`EVERY`] per agent, carrying the newest values; a drop to 0 is passed on at once and is never held
//! back. The first value of an agent the hub has not been told about is passed on only when it is not 0 (the hub's own is 0).
//! Each run of an agent starts afresh: its `AgentStarted` cleared the hub's count, while its inbox (kept by its id) may still hold
//! the same count.
//! Content-free: a count, a time and opaque keys (ADR-0147 Amendment B, [`crate::unread_keys`]), never a message id, sender, body or
//! path.
//! Pure state, no clock or I/O of its own (the caller passes `now`), so it is deterministic to test.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use agora_core::AgentId;

/// At most one change per agent this often (a drop to 0 excepted).
pub const EVERY: Duration = Duration::from_secs(5);

/// An agent's unread messages as the hub is told them: how many, when the oldest arrived (0 with a count of 0) and the keys of the
/// newest (ADR-0147 Amendment B; none with a count of 0, and none on a link that did not agree on `mesh.unread_keys.v1`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UnreadNow {
    pub count: u32,
    pub oldest_at_ms: u64,
    pub keys: Vec<u64>,
    pub wake_outcome: agora_protocol::v1::UnreadWakeOutcome,
    pub wake_reason: agora_protocol::v1::UnreadWakeReason,
    /// ADR-0190 Amendment E: the newest direct item's notice began a turn.
    pub wake_turn: agora_protocol::v1::UnreadWakeTurn,
    /// t-14604: what keeps the node from writing to this idle agent that messages wait.
    pub in_the_way: agora_protocol::v1::UnreadBox,
}

impl UnreadNow {
    /// `count` saturated to `u32`; a count of 0 carries no time.
    pub fn new(count: usize, oldest_at_ms: u64) -> Self {
        let count = u32::try_from(count).unwrap_or(u32::MAX);
        Self {
            count,
            oldest_at_ms: if count == 0 { 0 } else { oldest_at_ms },
            keys: Vec::new(),
            wake_reason: Default::default(),
            wake_outcome: Default::default(),
            wake_turn: Default::default(),
            in_the_way: Default::default(),
        }
    }

    /// With the keys of the newest items, at most the count's and [`agora_protocol::MAX_UNREAD_KEYS`].
    pub fn with_keys(mut self, keys: Vec<u64>) -> Self {
        self.keys = agora_protocol::unread_keys_kept(self.count, &keys);
        self
    }
}

/// Which run of an agent a value belongs to: its node run identity and how often its supervisor restarted it. A new run (a restart,
/// a resume under the same id) starts afresh.
pub type Run = (Option<[u8; 16]>, u32);

#[derive(Debug, Default)]
struct Told {
    /// The run this was told for.
    run: Run,
    /// What the hub was told last (`None`: nothing yet, so it holds 0).
    value: Option<UnreadNow>,
    /// When that was.
    at: Option<Instant>,
}

/// The values the hub was told, per agent. Fed once per look with every running agent's values ([`Self::look`]).
#[derive(Debug, Default)]
pub struct UnreadFeed {
    told: HashMap<AgentId, Told>,
}

impl UnreadFeed {
    pub fn new() -> Self {
        Self::default()
    }

    /// One look at the running agents (each with its run): the changes to tell the hub now, in the order given. An agent that is no
    /// longer given is forgotten (the hub clears its count when the agent ends), and so is one given with another run (its new
    /// `AgentStarted` cleared it), so either starts afresh.
    pub fn look(
        &mut self,
        now: Instant,
        agents: &[(AgentId, Run, UnreadNow)],
    ) -> Vec<(AgentId, UnreadNow)> {
        self.told
            .retain(|id, told| agents.iter().any(|(a, run, _)| a == id && *run == told.run));
        let mut out = Vec::new();
        for (id, run, value) in agents {
            let told = self.told.entry(id.clone()).or_insert_with(|| Told {
                run: *run,
                ..Told::default()
            });
            if told.value.as_ref().unwrap_or(&UnreadNow::default()) == value {
                continue;
            }
            let due = value.count == 0
                || told
                    .at
                    .is_none_or(|at| now.saturating_duration_since(at) >= EVERY);
            if due {
                told.value = Some(value.clone());
                told.at = Some(now);
                out.push((id.clone(), value.clone()));
            }
        }
        out
    }

    /// The hub link was made anew: the hub may not hold what it was told, so every agent's value is told again at the next look
    /// (a count of 0 is not, as the hub starts from 0).
    pub fn relinked(&mut self) {
        self.told.clear();
    }

    /// t-10646: `id`'s `AgentStarted` was logged after what this feed told of it, and cleared it on the hub: its count is told again
    /// at the next look (a count of 0 is not, as the hub starts from 0).
    pub fn forget(&mut self, id: &AgentId) {
        self.told.remove(id);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn a(n: &str) -> AgentId {
        AgentId::new(n)
    }

    fn u(count: usize, oldest: u64) -> UnreadNow {
        UnreadNow::new(count, oldest)
    }

    const S: Duration = Duration::from_secs(1);
    const R: Run = (Some([1; 16]), 0);

    #[test]
    fn a_first_count_is_told_at_once_and_a_first_zero_never() {
        let t0 = Instant::now();
        let mut f = UnreadFeed::new();
        assert_eq!(f.look(t0, &[(a("a-1"), R, u(0, 0))]), vec![]);
        assert_eq!(
            f.look(t0 + S, &[(a("a-1"), R, u(2, 100)), (a("a-2"), R, u(0, 0))]),
            vec![(a("a-1"), u(2, 100))]
        );
    }

    #[test]
    fn changes_are_told_at_most_every_five_seconds_with_the_newest_values() {
        let t0 = Instant::now();
        let mut f = UnreadFeed::new();
        assert_eq!(f.look(t0, &[(a("a-1"), R, u(1, 100))]).len(), 1);
        // Held: within 5 s of the last.
        assert_eq!(f.look(t0 + S, &[(a("a-1"), R, u(2, 100))]), vec![]);
        assert_eq!(f.look(t0 + 3 * S, &[(a("a-1"), R, u(3, 100))]), vec![]);
        // Due: the newest values, once.
        assert_eq!(
            f.look(t0 + 5 * S, &[(a("a-1"), R, u(4, 100))]),
            vec![(a("a-1"), u(4, 100))]
        );
        assert_eq!(f.look(t0 + 6 * S, &[(a("a-1"), R, u(4, 100))]), vec![]);
        // The oldest time alone moving is a change too.
        assert_eq!(
            f.look(t0 + 10 * S, &[(a("a-1"), R, u(4, 250))]),
            vec![(a("a-1"), u(4, 250))]
        );
    }

    #[test]
    fn outcome_alone_is_rate_limited_and_a_read_clears_it_immediately() {
        let t = Instant::now();
        let mut feed = UnreadFeed::new();
        let mut now = u(1, 100);
        feed.look(t, &[(a("a"), R, now.clone())]);
        now.wake_outcome = agora_protocol::v1::UnreadWakeOutcome::Started;
        assert!(feed.look(t + S, &[(a("a"), R, now.clone())]).is_empty());
        assert_eq!(
            feed.look(t + 5 * S, &[(a("a"), R, now.clone())]),
            vec![(a("a"), now)]
        );
        assert_eq!(
            feed.look(t + 6 * S, &[(a("a"), R, u(0, 0))]),
            vec![(a("a"), UnreadNow::default())]
        );
    }

    #[test]
    fn a_drop_to_zero_is_told_at_once() {
        let t0 = Instant::now();
        let mut f = UnreadFeed::new();
        f.look(t0, &[(a("a-1"), R, u(3, 100))]);
        assert_eq!(
            f.look(t0 + S, &[(a("a-1"), R, u(0, 0))]),
            vec![(a("a-1"), u(0, 0))]
        );
        // A new count right after it waits its 5 s from the drop.
        assert_eq!(f.look(t0 + 2 * S, &[(a("a-1"), R, u(1, 900))]), vec![]);
        assert_eq!(
            f.look(t0 + 6 * S, &[(a("a-1"), R, u(1, 900))]),
            vec![(a("a-1"), u(1, 900))]
        );
    }

    #[test]
    fn a_change_that_goes_back_before_it_is_due_is_not_told() {
        let t0 = Instant::now();
        let mut f = UnreadFeed::new();
        f.look(t0, &[(a("a-1"), R, u(2, 100))]);
        assert_eq!(f.look(t0 + S, &[(a("a-1"), R, u(3, 100))]), vec![]);
        assert_eq!(f.look(t0 + 6 * S, &[(a("a-1"), R, u(2, 100))]), vec![]);
    }

    #[test]
    fn agents_are_limited_each_on_their_own() {
        let t0 = Instant::now();
        let mut f = UnreadFeed::new();
        f.look(t0, &[(a("a-1"), R, u(1, 100))]);
        assert_eq!(
            f.look(
                t0 + S,
                &[(a("a-1"), R, u(2, 100)), (a("a-2"), R, u(1, 200))]
            ),
            vec![(a("a-2"), u(1, 200))]
        );
    }

    #[test]
    fn an_agent_gone_and_back_and_a_new_link_start_afresh() {
        let t0 = Instant::now();
        let mut f = UnreadFeed::new();
        f.look(t0, &[(a("a-1"), R, u(2, 100))]);
        // Gone (the hub clears it on its end), back with the same count: told again at once.
        assert_eq!(f.look(t0 + S, &[]), vec![]);
        assert_eq!(
            f.look(t0 + 2 * S, &[(a("a-1"), R, u(2, 100))]),
            vec![(a("a-1"), u(2, 100))]
        );
        // A new hub link: every count that is not 0 is told again, at once.
        f.relinked();
        assert_eq!(
            f.look(
                t0 + 3 * S,
                &[(a("a-1"), R, u(2, 100)), (a("a-2"), R, u(0, 0))]
            ),
            vec![(a("a-1"), u(2, 100))]
        );
    }

    /// A new run of the same agent (a restart, or a resume under the same id) is told its count again, even an unchanged one: its
    /// `AgentStarted` cleared the hub's.
    #[test]
    fn a_new_run_of_the_same_agent_is_told_again() {
        let t0 = Instant::now();
        let mut f = UnreadFeed::new();
        assert_eq!(f.look(t0, &[(a("a-1"), R, u(2, 100))]).len(), 1);
        assert_eq!(f.look(t0 + S, &[(a("a-1"), R, u(2, 100))]), vec![]);
        for run in [(Some([2; 16]), 0), (Some([2; 16]), 1), (None, 1)] {
            assert_eq!(
                f.look(t0 + 2 * S, &[(a("a-1"), run, u(2, 100))]),
                vec![(a("a-1"), u(2, 100))],
                "{run:?}"
            );
        }
    }

    #[test]
    fn a_count_too_big_saturates_and_zero_carries_no_time() {
        assert_eq!(UnreadNow::new(usize::MAX, 5).count, u32::MAX);
        assert_eq!(UnreadNow::new(0, 5), UnreadNow::default());
        assert_eq!(
            UnreadNow::new(0, 5).with_keys(vec![1, 2]),
            UnreadNow::default()
        );
    }

    /// ADR-0147 Amendment B: the keys are kept up to the count (and 64), and a change of the keys alone is a change, told within the
    /// same 5 s as a count's.
    #[test]
    fn the_keys_are_cut_to_the_count_and_a_change_of_them_is_told() {
        let k = |count: usize, keys: &[u64]| UnreadNow::new(count, 100).with_keys(keys.to_vec());
        assert_eq!(k(2, &[7, 8, 9]).keys, vec![7, 8]);
        assert_eq!(k(70, &(0..70).collect::<Vec<_>>()).keys.len(), 64);
        let t0 = Instant::now();
        let mut f = UnreadFeed::new();
        assert_eq!(
            f.look(t0, &[(a("a-1"), R, k(2, &[7, 8]))]),
            vec![(a("a-1"), k(2, &[7, 8]))]
        );
        assert_eq!(f.look(t0 + S, &[(a("a-1"), R, k(2, &[9, 8]))]), vec![]);
        assert_eq!(
            f.look(t0 + 5 * S, &[(a("a-1"), R, k(2, &[9, 8]))]),
            vec![(a("a-1"), k(2, &[9, 8]))]
        );
        assert_eq!(f.look(t0 + 11 * S, &[(a("a-1"), R, k(2, &[9, 8]))]), vec![]);
    }
}
