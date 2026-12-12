//! ADR-0175 decision 6 (t-6332 node step): how mail reaches each running agent, as the node tells the hub (`AgentReachChanged`).
//!
//! The node looks at its running agents' reach (the broker's word: `waiting`, `wake`, `unread` or `none`, and why for `none`) about
//! once a second. A change is passed on at most once every [`EVERY`] per agent, carrying the newest value; the first value of an
//! agent the hub was not told about is passed on at once (the hub's own is empty). Each run of an agent starts afresh: its
//! `AgentStarted` cleared the hub's. Words only: never a message, sender or count.
//! Pure state, no clock or I/O of its own (the caller passes `now`), so it is deterministic to test.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use agora_core::AgentId;

pub use crate::unread_feed::Run;

/// At most one change per agent this often.
pub const EVERY: Duration = Duration::from_secs(5);

/// An agent's reach as the hub is told it: the mesh's word and, for `none`, why (empty otherwise).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reach {
    pub reach: &'static str,
    pub reason: &'static str,
}

#[derive(Debug)]
struct Told {
    /// The run this was told for.
    run: Run,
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

    /// One look at the running agents (each with its run): the changes to tell the hub now, in the order given. An agent that is no
    /// longer given is forgotten (the hub clears its reach when the agent ends), and so is one given with another run (its new
    /// `AgentStarted` cleared it), so either starts afresh.
    pub fn look(
        &mut self,
        now: Instant,
        agents: &[(AgentId, Run, Reach)],
    ) -> Vec<(AgentId, Reach)> {
        self.told
            .retain(|id, told| agents.iter().any(|(a, run, _)| a == id && *run == told.run));
        let mut out = Vec::new();
        for (id, run, value) in agents {
            let told = self.told.entry(id.clone()).or_insert(Told {
                run: *run,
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
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    const S: Duration = Duration::from_secs(1);
    const R: Run = (Some([1; 16]), 0);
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
            f.look(t0, &[(a("x"), R, UNREAD), (a("y"), R, NONE)]),
            [(a("x"), UNREAD), (a("y"), NONE)]
        );
        assert!(f
            .look(t0 + 10 * S, &[(a("x"), R, UNREAD), (a("y"), R, NONE)])
            .is_empty());
    }

    #[test]
    fn a_change_waits_five_seconds_and_then_says_the_newest() {
        let mut f = ReachFeed::new();
        let t0 = Instant::now();
        f.look(t0, &[(a("x"), R, UNREAD)]);
        // An agent that opens and closes `inbox_wait` within 5 s is told once, with where it ended.
        assert!(f.look(t0 + S, &[(a("x"), R, WAITING)]).is_empty());
        assert!(f.look(t0 + 2 * S, &[(a("x"), R, NONE)]).is_empty());
        assert_eq!(
            f.look(t0 + 5 * S, &[(a("x"), R, WAITING)]),
            [(a("x"), WAITING)]
        );
        // The same word again: nothing to tell.
        assert!(f.look(t0 + 6 * S, &[(a("x"), R, WAITING)]).is_empty());
        // A change that settles back within the 5 s is never told.
        assert!(f.look(t0 + 7 * S, &[(a("x"), R, UNREAD)]).is_empty());
        assert!(f.look(t0 + 10 * S, &[(a("x"), R, WAITING)]).is_empty());
    }

    #[test]
    fn a_new_run_an_agent_gone_and_a_new_link_start_afresh() {
        let mut f = ReachFeed::new();
        let t0 = Instant::now();
        f.look(t0, &[(a("x"), R, UNREAD)]);
        // A restart under the same id: its `AgentStarted` cleared the hub's, so the same word is told again at once.
        let restarted: Run = (Some([1; 16]), 1);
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
}
