//! ADR-0167 Amendment B (t-6322): when the node resumes a dormant agent for its mail. Plain state, no I/O: the node's resume thread
//! feeds it what the broker noted ([`agora_mesh::broker::DormantArrivals`]) and asks it which agents are due, whether the machine's
//! line covers their items, and whether the bounds let a resume go; it runs the resume itself and says how it went.
//!
//! - **Grace** ([`GRACE`]): an agent's first item waits that long, so several items bring one resume.
//! - **The line** (`mesh.wake_resume`): `any` covers every direct item; `leader` only those from the project's bound leader, as
//!   Amendment A's wake reads it (`<id>` from the leader's node, or `<node>/<id>` carried over the hub).
//! - **Bounds** (point 5): at most [`PER_AGENT`] resumes per agent and [`PER_MACHINE`] per machine in [`WINDOW`]; a resume that failed
//!   is not tried again for the same items (only a newer item tries again).

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use agora_core::AgentId;
use agora_mesh::broker::DormantArrivals;

use crate::mesh_notice::WakeTerminal;

/// How long an agent's first item waits before it is resumed.
pub const GRACE: Duration = Duration::from_secs(20);
/// The window of the bounds.
pub const WINDOW: Duration = Duration::from_secs(60 * 60);
/// Resumes per agent in [`WINDOW`].
pub const PER_AGENT: usize = 3;
/// Resumes per machine in [`WINDOW`].
pub const PER_MACHINE: usize = 10;

/// What came for a dormant agent and waits for its resume.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Due {
    pub agent: AgentId,
    pub count: usize,
    pub newest: u64,
    pub senders: Vec<(String, String)>,
}

#[derive(Debug)]
struct Pending {
    since: Instant,
    due: Due,
}

/// The resume thread's state.
#[derive(Debug)]
pub struct MailResume {
    grace: Duration,
    pending: HashMap<AgentId, Pending>,
    /// The newest item a failed resume was tried for, per agent.
    failed: HashMap<AgentId, u64>,
    per_agent: HashMap<AgentId, VecDeque<Instant>>,
    machine: VecDeque<Instant>,
}

impl Default for MailResume {
    fn default() -> Self {
        Self::with_grace(GRACE)
    }
}

impl MailResume {
    /// With another grace (tests).
    pub fn with_grace(grace: Duration) -> Self {
        Self {
            grace,
            pending: HashMap::new(),
            failed: HashMap::new(),
            per_agent: HashMap::new(),
            machine: VecDeque::new(),
        }
    }

    /// t-6413 (F2650): the resumes the node made within the bounds' window before it started, from the session ledger (wall-clock
    /// times, `now_ms` being now), so a restart does not reset the bounds. A time older than the window is left out. t-6472 (F2691):
    /// a time in the future (the clock was set back) or one this clock cannot place (older than the machine's uptime, on Windows)
    /// counts as now, as a start grant's kept starts do: it holds its place for the window at most, and never opens the bounds.
    pub fn seed(&mut self, resumes: &[(AgentId, Vec<u64>)], now: Instant, now_ms: u64) {
        let window = u64::try_from(WINDOW.as_millis()).unwrap_or(u64::MAX);
        let mut machine: Vec<Instant> = Vec::new();
        for (agent, times) in resumes {
            let mut at: Vec<Instant> = times
                .iter()
                .filter(|t| now_ms.saturating_sub(**t) < window)
                .map(|t| {
                    now.checked_sub(Duration::from_millis(now_ms.saturating_sub(*t)))
                        .unwrap_or(now)
                })
                .collect();
            at.sort_unstable();
            let over = at.len().saturating_sub(PER_AGENT);
            at.drain(..over);
            machine.extend(at.iter().copied());
            if !at.is_empty() {
                self.per_agent
                    .insert(agent.clone(), at.into_iter().collect());
            }
        }
        machine.sort_unstable();
        let over = machine.len().saturating_sub(PER_MACHINE);
        machine.drain(..over);
        self.machine = machine.into_iter().collect();
    }

    /// Items the broker filed for `agent` while it was dormant. The grace runs from the first of them.
    pub fn note(&mut self, agent: AgentId, arrivals: DormantArrivals, now: Instant) {
        let p = self
            .pending
            .entry(agent.clone())
            .or_insert_with(|| Pending {
                since: now,
                due: Due {
                    agent,
                    count: 0,
                    newest: 0,
                    senders: Vec::new(),
                },
            });
        p.due.count += arrivals.count;
        p.due.newest = p.due.newest.max(arrivals.newest);
        for s in arrivals.senders {
            if p.due.senders.len() < agora_mesh::broker::DORMANT_SENDERS_KEPT
                && !p.due.senders.contains(&s)
            {
                p.due.senders.push(s);
            }
        }
    }

    /// The agents whose grace is over, taken out (oldest first). One already tried and failed for these same items is left out. One
    /// that is `held` stays in (ADR-0210): a resume refused for a pause would count as failed, and the agent and its mail would go.
    pub fn take_due(&mut self, now: Instant, held: impl Fn(&AgentId) -> bool) -> Vec<Due> {
        let ready: Vec<AgentId> = self
            .pending
            .iter()
            .filter(|(id, p)| now.saturating_duration_since(p.since) >= self.grace && !held(id))
            .map(|(id, _)| id.clone())
            .collect();
        let mut out: Vec<(Instant, Due)> = ready
            .into_iter()
            .filter_map(|id| self.pending.remove(&id))
            .filter(|p| {
                self.failed
                    .get(&p.due.agent)
                    .is_none_or(|n| p.due.newest > *n)
            })
            .map(|p| (p.since, p.due))
            .collect();
        out.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.agent.cmp(&b.1.agent)));
        out.into_iter().map(|(_, d)| d).collect()
    }

    /// ADR-0210: a pause opened after [`Self::take_due`] and refused the resume of `due`. It waits again, as one that was held.
    pub fn put_back(&mut self, due: Due, now: Instant) {
        let agent = due.agent.clone();
        self.pending
            .entry(agent)
            .or_insert(Pending { since: now, due });
    }

    /// Whether the bounds let `agent` be resumed now: `Err` with the audit word when not.
    pub fn bounds(&mut self, agent: &AgentId, now: Instant) -> Result<(), &'static str> {
        let fresh = |q: &mut VecDeque<Instant>| {
            while q
                .front()
                .is_some_and(|at| now.saturating_duration_since(*at) >= WINDOW)
            {
                q.pop_front();
            }
        };
        fresh(&mut self.machine);
        if let Some(q) = self.per_agent.get_mut(agent) {
            fresh(q);
            if q.len() >= PER_AGENT {
                return Err("resume_budget");
            }
        }
        if self.machine.len() >= PER_MACHINE {
            return Err("machine_budget");
        }
        Ok(())
    }

    /// A resume of `due` was tried: counted against the bounds when it went, remembered so it is not tried again when it failed.
    pub fn tried(&mut self, due: &Due, went: bool, now: Instant) {
        if went {
            self.per_agent
                .entry(due.agent.clone())
                .or_default()
                .push_back(now);
            self.machine.push_back(now);
            self.failed.remove(&due.agent);
        } else {
            self.failed.insert(due.agent.clone(), due.newest);
        }
    }

    /// The agent is no longer dormant (resumed by hand, forgotten, past its time): nothing waits for it.
    pub fn forget(&mut self, agent: &AgentId) {
        self.pending.remove(agent);
        self.failed.remove(agent);
    }
}

/// Whether the machine's line covers what came from `senders`: `Err` with the audit word (`no_leader`) when the line is `leader` and
/// no leader is known; `Ok(false)` when it is not covered (nothing to say: items from others never resume under `leader`).
pub fn covers(
    line: WakeTerminal,
    senders: &[(String, String)],
    leader: Option<&(String, String)>,
) -> Result<bool, &'static str> {
    match line {
        WakeTerminal::Off => Ok(false),
        WakeTerminal::Any => Ok(true),
        WakeTerminal::Leader => {
            let (node, id) = leader.ok_or("no_leader")?;
            let carried = format!("{node}/{id}");
            Ok(senders
                .iter()
                .any(|(n, from)| n == node && (from == id || *from == carried)))
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn arrivals(count: usize, newest: u64, from: &str) -> DormantArrivals {
        DormantArrivals {
            count,
            newest,
            senders: vec![("n1".into(), from.into())],
        }
    }

    fn free(_: &AgentId) -> bool {
        false
    }

    /// ADR-0210: while its project is being paused an agent's mail waits, and brings it back once the pause is over.
    #[test]
    fn mail_for_an_agent_that_is_held_waits_and_is_not_lost() {
        let t0 = Instant::now();
        let mut r = MailResume::with_grace(Duration::ZERO);
        let (a, b) = (AgentId::new("agent-1"), AgentId::new("agent-2"));
        r.note(a.clone(), arrivals(1, 5, "x"), t0);
        r.note(b.clone(), arrivals(1, 6, "x"), t0);
        let due = r.take_due(t0, |id| *id == a);
        assert_eq!(due.iter().map(|d| &d.agent).collect::<Vec<_>>(), [&b]);
        r.note(a.clone(), arrivals(1, 7, "x"), t0);
        let due = r.take_due(t0 + Duration::from_secs(3600), free);
        assert_eq!((due.len(), due[0].count, due[0].newest), (1, 2, 7));
        // The pause opened just after it was taken: it waits again, whole.
        r.put_back(due.into_iter().next().unwrap(), t0);
        assert!(r.take_due(t0, |_| true).is_empty());
        let due = r.take_due(t0, free);
        assert_eq!((due.len(), due[0].count, due[0].newest), (1, 2, 7));
    }

    #[test]
    fn items_wait_out_the_grace_and_bring_one_resume() {
        let t0 = Instant::now();
        let mut r = MailResume::with_grace(Duration::from_secs(20));
        let a = AgentId::new("agent-1");
        r.note(a.clone(), arrivals(1, 5, "lead"), t0);
        r.note(
            a.clone(),
            arrivals(2, 9, "other"),
            t0 + Duration::from_secs(10),
        );
        assert!(r.take_due(t0 + Duration::from_secs(19), free).is_empty());
        let due = r.take_due(t0 + Duration::from_secs(20), free);
        assert_eq!(due.len(), 1);
        assert_eq!(
            (due[0].count, due[0].newest, due[0].senders.len()),
            (3, 9, 2)
        );
        assert!(
            r.take_due(t0 + Duration::from_secs(40), free).is_empty(),
            "taken once"
        );
    }

    #[test]
    fn a_failed_resume_is_not_tried_again_for_the_same_items() {
        let t0 = Instant::now();
        let mut r = MailResume::with_grace(Duration::ZERO);
        let a = AgentId::new("agent-1");
        r.note(a.clone(), arrivals(1, 5, "x"), t0);
        let due = r.take_due(t0, free).pop().unwrap();
        r.tried(&due, false, t0);
        r.note(a.clone(), arrivals(0, 5, "x"), t0);
        assert!(r.take_due(t0, free).is_empty(), "the same newest item");
        r.note(a.clone(), arrivals(1, 6, "x"), t0);
        assert_eq!(r.take_due(t0, free).len(), 1, "a newer item tries again");
    }

    #[test]
    fn the_bounds_hold_per_agent_and_per_machine_within_the_hour() {
        let t0 = Instant::now();
        let mut r = MailResume::with_grace(Duration::ZERO);
        let due = |id: &str| Due {
            agent: AgentId::new(id),
            count: 1,
            newest: 1,
            senders: Vec::new(),
        };
        for _ in 0..PER_AGENT {
            assert_eq!(r.bounds(&AgentId::new("a"), t0), Ok(()));
            r.tried(&due("a"), true, t0);
        }
        assert_eq!(r.bounds(&AgentId::new("a"), t0), Err("resume_budget"));
        for i in PER_AGENT..PER_MACHINE {
            r.tried(&due(&format!("b{i}")), true, t0);
        }
        assert_eq!(r.bounds(&AgentId::new("c"), t0), Err("machine_budget"));
        // The hour rolls.
        let later = t0 + WINDOW;
        assert_eq!(r.bounds(&AgentId::new("a"), later), Ok(()));
        assert_eq!(r.bounds(&AgentId::new("c"), later), Ok(()));
    }

    /// t-6413 (F2650): the bounds hold across a node's restart: the hour's resumes the ledger kept are counted again.
    /// t-6472 (F2691): resumes kept before a restart still count when the wall clock was set back meanwhile (their times read as
    /// future): each counts as now.
    #[test]
    fn a_clock_set_back_keeps_the_resume_bounds_through_a_restart() {
        let t = 10_000_000u64;
        for now_ms in [t, t - 600_000, t - 3_599_000] {
            let now = Instant::now();
            let mut r = MailResume::with_grace(Duration::ZERO);
            r.seed(
                &[(AgentId::new("a"), vec![t - 3_000, t - 2_000, t - 1_000])],
                now,
                now_ms,
            );
            assert_eq!(
                r.bounds(&AgentId::new("a"), now),
                Err("resume_budget"),
                "clock at {now_ms}"
            );
            assert_eq!(
                r.bounds(&AgentId::new("a"), now + WINDOW),
                Ok(()),
                "an hour at most"
            );
        }
    }

    #[test]
    fn seeded_resumes_count_against_the_bounds() {
        let now = Instant::now();
        let now_ms = 10_000_000;
        let mut r = MailResume::with_grace(Duration::ZERO);
        let hour = u64::try_from(WINDOW.as_millis()).unwrap();
        let resumes = vec![
            (
                AgentId::new("a"),
                vec![now_ms - 3_000, now_ms - 2_000, now_ms - 1_000],
            ),
            (AgentId::new("b"), vec![now_ms - hour - 1, now_ms - 500]),
            (AgentId::new("c"), vec![now_ms + 60_000]),
        ];
        r.seed(&resumes, now, now_ms);
        assert_eq!(r.bounds(&AgentId::new("a"), now), Err("resume_budget"));
        assert_eq!(r.bounds(&AgentId::new("b"), now), Ok(()), "one in the hour");
        assert_eq!(
            r.bounds(&AgentId::new("c"), now),
            Ok(()),
            "one in the hour: a future time counts as now (t-6472)"
        );
        // Five in the hour so far (c's among them); five more fill the machine's ten.
        let due = |id: &str| Due {
            agent: AgentId::new(id),
            count: 1,
            newest: 1,
            senders: Vec::new(),
        };
        for i in 0..4 {
            r.tried(&due(&format!("d{i}")), true, now);
        }
        assert_eq!(r.bounds(&AgentId::new("e"), now), Ok(()), "nine");
        r.tried(&due("d4"), true, now);
        assert_eq!(r.bounds(&AgentId::new("e"), now), Err("machine_budget"));
        assert_eq!(
            r.bounds(&AgentId::new("a"), now + WINDOW),
            Ok(()),
            "the hour rolls"
        );
    }

    #[test]
    fn the_line_covers_any_item_or_only_the_leaders() {
        let lead = ("n1".to_string(), "agent-9".to_string());
        let from = |n: &str, f: &str| vec![(n.to_string(), f.to_string())];
        assert_eq!(
            covers(WakeTerminal::Off, &from("n1", "agent-9"), Some(&lead)),
            Ok(false)
        );
        assert_eq!(covers(WakeTerminal::Any, &from("n2", "x"), None), Ok(true));
        assert_eq!(
            covers(WakeTerminal::Leader, &from("n1", "agent-9"), None),
            Err("no_leader")
        );
        assert_eq!(
            covers(WakeTerminal::Leader, &from("n1", "agent-9"), Some(&lead)),
            Ok(true)
        );
        assert_eq!(
            covers(WakeTerminal::Leader, &from("n1", "n1/agent-9"), Some(&lead)),
            Ok(true)
        );
        assert_eq!(
            covers(WakeTerminal::Leader, &from("n2", "agent-9"), Some(&lead)),
            Ok(false)
        );
        assert_eq!(
            covers(WakeTerminal::Leader, &from("n1", "agent-8"), Some(&lead)),
            Ok(false)
        );
    }
}
