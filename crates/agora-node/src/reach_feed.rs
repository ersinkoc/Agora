//! ADR-0175 decision 6 (t-6332 node step): how mail reaches each running agent, as the node tells the hub (`AgentReachChanged`).
//!
//! The node looks at its running agents' reach (the broker's word: `waiting`, `wake`, `unread` or `none`, and why for `none`) about
//! once a second. A change is passed on at most once every [`EVERY`] per agent, carrying the newest value; the first value of an
//! agent the hub was not told about is passed on at once (the hub's own is empty). Each run of an agent starts afresh: its
//! `AgentStarted` cleared the hub's. Words only: never a message, sender or count.
//!
//! t-6402: a dormant agent (its run ended by itself and mail may resume it, t-6322) is told `resume` once per time it went dormant,
//! after its `AgentExited` cleared the hub's, and the hub keeps it while the agent is stopped. When it is no longer dormant without
//! running again (its time passed, or it was forgotten, closed or stopped), an empty reach clears the hub's at once.
//! Pure state, no clock or I/O of its own (the caller passes `now`), so it is deterministic to test.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use agora_core::AgentId;

pub use crate::unread_feed::Run;

/// What a value belongs to: a run of a running agent, or one time an agent went dormant (the time its inbox is kept until). A new
/// one starts afresh.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Running(Run),
    Dormant(u64),
}

/// At most one change per agent this often.
pub const EVERY: Duration = Duration::from_secs(5);

/// An agent's reach as the hub is told it: the mesh's word and, for `none`, why (empty otherwise).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reach {
    pub reach: &'static str,
    pub reason: &'static str,
}

/// A dormant agent's reach (t-6402): a direct item may resume it.
pub const RESUME: Reach = Reach {
    reach: agora_mesh::broker::REACH_RESUME,
    reason: "",
};

/// No reach: what clears the hub's for a stopped agent.
pub const CLEARED: Reach = Reach {
    reach: "",
    reason: "",
};

/// One look at the broker ([`crate::mesh_server::MeshServer::reach_words_of`]): the running agents' reach, and the agents dormant now
/// with the time each is kept until.
#[derive(Debug, Default)]
pub struct ReachNow {
    pub running: Vec<(AgentId, Reach)>,
    pub dormant: Vec<(AgentId, u64)>,
}

#[derive(Debug)]
struct Told {
    /// The run or dormant time this was told for.
    phase: Phase,
    /// What the hub was told last (`None`: nothing yet, so it holds none).
    value: Option<Reach>,
    /// When that was.
    at: Option<Instant>,
}

/// The reach the hub was told, per agent. Fed once per look with every running agent's reach ([`Self::look`]).
#[derive(Debug, Default)]
pub struct ReachFeed {
    told: HashMap<AgentId, Told>,
}

impl ReachFeed {
    pub fn new() -> Self {
        Self::default()
    }

    /// One look at the running and dormant agents (each with its phase): the changes to tell the hub now, in the order given. An
    /// agent that is no longer given is forgotten, and so is one given with another phase, so either starts afresh: the hub clears a
    /// running agent's reach when it ends and at its new `AgentStarted`. One told `resume` that is gone without running again is told
    /// [`CLEARED`] first, at once, since nothing else clears the hub's for a stopped agent.
    pub fn look(
        &mut self,
        now: Instant,
        agents: &[(AgentId, Phase, Reach)],
    ) -> Vec<(AgentId, Reach)> {
        self.look_during_resume(now, agents, None)
    }

    /// A mail resume rejoins the broker before its process is put back and AgentStarted is recorded.
    /// Neither a missing view nor the new run's reach may replace the old run's resume in that gap.
    pub(crate) fn look_during_resume(
        &mut self,
        now: Instant,
        agents: &[(AgentId, Phase, Reach)],
        resuming: Option<&AgentId>,
    ) -> Vec<(AgentId, Reach)> {
        let mut out = Vec::new();
        self.told.retain(|id, told| {
            if Some(id) == resuming {
                return true;
            }
            if agents
                .iter()
                .any(|(a, phase, _)| a == id && *phase == told.phase)
            {
                return true;
            }
            let runs_again = agents
                .iter()
                .any(|(a, phase, _)| a == id && matches!(phase, Phase::Running(_)));
            if matches!(told.phase, Phase::Dormant(_)) && told.value == Some(RESUME) && !runs_again
            {
                out.push((id.clone(), CLEARED));
            }
            false
        });
        for (id, phase, value) in agents {
            if Some(id) == resuming {
                continue;
            }
            let told = self.told.entry(id.clone()).or_insert(Told {
                phase: *phase,
                value: None,
                at: None,
            });
            if told.value == Some(*value) {
                continue;
            }
            if told
                .at
                .is_none_or(|at| now.saturating_duration_since(at) >= EVERY)
            {
                told.value = Some(*value);
                told.at = Some(now);
                out.push((id.clone(), *value));
            }
        }
        out
    }

    /// The hub link was made anew, or it no longer agrees: the hub may not hold what it was told, so every agent's reach is told
    /// again at the next look that may tell it.
    pub fn relinked(&mut self) {
        self.told.clear();
    }

    /// t-10646: `id`'s `AgentStarted` was logged after what this feed told of it, and cleared it on the hub: its reach is told again at
    /// the next look, at once.
    pub fn forget(&mut self, id: &AgentId) {
        self.told.remove(id);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    const S: Duration = Duration::from_secs(1);
    const R: Run = (Some([1; 16]), 0);
    const P: Phase = Phase::Running(R);
    const WAITING: Reach = Reach {
        reach: "waiting",
        reason: "",
    };
    const UNREAD: Reach = Reach {
        reach: "unread",
        reason: "",
    };
    const NONE: Reach = Reach {
        reach: "none",
        reason: "no_mesh_tool",
    };

    fn a(n: &str) -> AgentId {
        AgentId::new(n)
    }

    #[test]
    fn the_first_reach_is_told_at_once_and_a_same_one_never_again() {
        let mut f = ReachFeed::new();
        let t0 = Instant::now();
        assert_eq!(
            f.look(t0, &[(a("x"), P, UNREAD), (a("y"), P, NONE)]),
            [(a("x"), UNREAD), (a("y"), NONE)]
        );
        assert!(f
            .look(t0 + 10 * S, &[(a("x"), P, UNREAD), (a("y"), P, NONE)])
            .is_empty());
    }

    #[test]
    fn a_change_waits_five_seconds_and_then_says_the_newest() {
        let mut f = ReachFeed::new();
        let t0 = Instant::now();
        f.look(t0, &[(a("x"), P, UNREAD)]);
        // An agent that opens and closes `inbox_wait` within 5 s is told once, with where it ended.
        assert!(f.look(t0 + S, &[(a("x"), P, WAITING)]).is_empty());
        assert!(f.look(t0 + 2 * S, &[(a("x"), P, NONE)]).is_empty());
        assert_eq!(
            f.look(t0 + 5 * S, &[(a("x"), P, WAITING)]),
            [(a("x"), WAITING)]
        );
        // The same word again: nothing to tell.
        assert!(f.look(t0 + 6 * S, &[(a("x"), P, WAITING)]).is_empty());
        // A change that settles back within the 5 s is never told.
        assert!(f.look(t0 + 7 * S, &[(a("x"), P, UNREAD)]).is_empty());
        assert!(f.look(t0 + 10 * S, &[(a("x"), P, WAITING)]).is_empty());
    }

    #[test]
    fn a_new_run_an_agent_gone_and_a_new_link_start_afresh() {
        let mut f = ReachFeed::new();
        let t0 = Instant::now();
        f.look(t0, &[(a("x"), P, UNREAD)]);
        // A restart under the same id: its `AgentStarted` cleared the hub's, so the same word is told again at once.
        let restarted = Phase::Running((Some([1; 16]), 1));
        assert_eq!(
            f.look(t0 + S, &[(a("x"), restarted, UNREAD)]),
            [(a("x"), UNREAD)]
        );
        // Gone, then back: told again.
        assert!(f.look(t0 + 2 * S, &[]).is_empty());
        assert_eq!(
            f.look(t0 + 3 * S, &[(a("x"), restarted, UNREAD)]),
            [(a("x"), UNREAD)]
        );
        // A new link: told again at once.
        f.relinked();
        assert_eq!(
            f.look(t0 + 4 * S, &[(a("x"), restarted, UNREAD)]),
            [(a("x"), UNREAD)]
        );
    }

    #[test]
    fn a_dormant_agent_is_told_resume_once_per_time_and_cleared_when_it_is_gone_without_running() {
        let mut f = ReachFeed::new();
        let t0 = Instant::now();
        f.look(t0, &[(a("x"), P, UNREAD)]);
        // Its run ended by itself: its `AgentExited` cleared the hub's, so nothing is said for the end, and `resume` at once.
        let first = Phase::Dormant(1_000);
        assert_eq!(
            f.look(t0 + S, &[(a("x"), first, RESUME)]),
            [(a("x"), RESUME)]
        );
        assert!(f.look(t0 + 2 * S, &[(a("x"), first, RESUME)]).is_empty());
        // Its time passed, or it was forgotten, closed or stopped: cleared at once, then nothing more.
        assert_eq!(f.look(t0 + 3 * S, &[]), [(a("x"), CLEARED)]);
        assert!(f.look(t0 + 4 * S, &[]).is_empty());
        // Dormant again (another time), then resumed by mail: its new run's `AgentStarted` clears the hub's, so no clear is sent.
        let second = Phase::Dormant(2_000);
        assert_eq!(
            f.look(t0 + 5 * S, &[(a("x"), second, RESUME)]),
            [(a("x"), RESUME)]
        );
        let resumed = Phase::Running((Some([2; 16]), 0));
        assert_eq!(
            f.look(t0 + 6 * S, &[(a("x"), resumed, WAITING)]),
            [(a("x"), WAITING)]
        );
        // A running agent that ends and is not dormant: nothing (the hub cleared it at the exit).
        assert!(f.look(t0 + 7 * S, &[]).is_empty());
    }

    #[test]
    fn a_mail_resume_keeps_only_its_own_reach_until_the_start_or_failure() {
        let now = Instant::now();
        let id = a("x");
        let dormant = Phase::Dormant(1_000);
        for success in [true, false] {
            let mut f = ReachFeed::new();
            assert_eq!(
                f.look(now, &[(id.clone(), dormant, RESUME)]),
                [(id.clone(), RESUME)]
            );
            // Rejoined, no process in the view yet. A neighbour still reports its own change.
            assert_eq!(
                f.look_during_resume(now + S, &[(a("y"), P, WAITING)], Some(&id)),
                [(a("y"), WAITING)]
            );
            if success {
                // Even a visible process can precede its AgentStarted.
                let visible = [(id.clone(), P, UNREAD)];
                assert!(f
                    .look_during_resume(now + 2 * S, &visible, Some(&id))
                    .is_empty());
                assert_eq!(f.look(now + 3 * S, &visible), [(id.clone(), UNREAD)]);
            } else {
                assert_eq!(f.look(now + 2 * S, &[]), [(id.clone(), CLEARED)]);
                assert!(f.look(now + 3 * S, &[]).is_empty());
            }
        }
    }
}
