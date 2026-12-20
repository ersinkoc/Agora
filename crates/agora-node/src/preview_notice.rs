//! ADR-0088 Amendment B: the node suggests a port an agent's processes start listening on.
//!
//! Every [`EVERY`], while agents run, the node's own thread asks the system which of the agents' processes listen on a TCP port a
//! forward reaches ([`agora_platform::ListenerScan`]). A port newly held by a process in an agent's tree is suggested for that agent
//! (`PreviewSuggested`, through the same limits as the mesh tool `preview_suggest`) once its port passes the checks an open runs
//! ([`crate::preview::Previews::refusal`]). [`Notice`] is the plain part: which (agent, port) pairs are new.

use std::collections::{BTreeSet, HashMap};
use std::io;
use std::time::Duration;

use agora_core::AgentId;
use agora_platform::Listener;

/// How often a round runs while agents run.
pub const EVERY: Duration = Duration::from_secs(5);
/// The longest wait between rounds: a round over [`SLOW`] doubles the wait, up to this.
pub const LONGEST: Duration = Duration::from_secs(60);
/// A round that takes longer than this is slow for the machine: the wait doubles. Only rounds that found no new listening socket
/// count (one that did reads the agents' processes' descriptors to find its owner).
pub const SLOW: Duration = Duration::from_millis(5);

/// The wait before the next round, after one that took `took`: back to [`EVERY`] when it was quick, doubled (at most [`LONGEST`])
/// when it was over [`SLOW`].
pub fn next_wait(wait: Duration, took: Duration) -> Duration {
    if took > SLOW {
        (wait * 2).min(LONGEST)
    } else {
        EVERY
    }
}

/// Which listening ports the node has already handled, and whose processes are whose.
#[derive(Debug, Default)]
pub struct Notice {
    /// The running agents' own processes the last walk started from.
    roots: Vec<(AgentId, u32)>,
    /// Every process of those agents' trees, with its agent; `None` for a process in more than one agent's tree, whose ports are
    /// never suggested (whose they are is not clear, and a card goes to the people of one agent).
    owners: HashMap<u32, Option<AgentId>>,
    /// The (agent, port) pairs listening at the last round, each handled once (suggested, or refused by the port checks).
    handled: BTreeSet<(AgentId, u16)>,
    /// The pairs handled at the round before that no longer listen (or whose agent is no longer running), for [`Notice::take_gone`].
    gone: Vec<(AgentId, u16)>,
}

impl Notice {
    /// The pairs the last successful [`round`](Self::round) found no longer listening, once (a failed scan leaves the last answer, and
    /// a later round replaces it, so call this after each round).
    pub fn take_gone(&mut self) -> Vec<(AgentId, u16)> {
        std::mem::take(&mut self.gone)
    }

    /// One round. `roots` are the running agents' own processes; `scan(pids)` is the system's answer
    /// ([`agora_platform::ListenerScan::round`]), which asks `pids` for the agents' processes only when it found something new;
    /// `trees(roots)` is every process at or below each of `roots`, in their order, all from one reading of the process table
    /// (t-11228). The answer is the (agent, port) pairs that listen now and did not at the
    /// last round. The trees are walked again when the running agents changed, and whenever `scan` asks.
    pub fn round(
        &mut self,
        roots: Vec<(AgentId, u32)>,
        scan: impl FnOnce(&mut dyn FnMut() -> Vec<u32>) -> io::Result<Vec<Listener>>,
        trees: impl Fn(&[u32]) -> Vec<Vec<u32>>,
    ) -> io::Result<Vec<(AgentId, u16)>> {
        if roots != self.roots {
            self.owners = walk(&roots, &trees);
            self.roots = roots;
        }
        let mut owners = std::mem::take(&mut self.owners);
        let listening = {
            let roots = &self.roots;
            let mut pids = || {
                owners = walk(roots, &trees);
                owners.keys().copied().collect()
            };
            scan(&mut pids)
        };
        self.owners = owners;
        let now: BTreeSet<(AgentId, u16)> = listening?
            .iter()
            .filter_map(|l| {
                self.owners
                    .get(&l.pid)
                    .and_then(Option::as_ref)
                    .map(|a| (a.clone(), l.port))
            })
            .collect();
        self.gone = self.handled.difference(&now).cloned().collect();
        self.handled.retain(|k| now.contains(k));
        let new: Vec<(AgentId, u16)> = now.difference(&self.handled).cloned().collect();
        self.handled.extend(new.iter().cloned());
        Ok(new)
    }
}

/// Every process of every root's tree, with the agent it belongs to; `None` when two agents' trees reach it.
fn walk(
    roots: &[(AgentId, u32)],
    trees: &impl Fn(&[u32]) -> Vec<Vec<u32>>,
) -> HashMap<u32, Option<AgentId>> {
    let mut out: HashMap<u32, Option<AgentId>> = HashMap::new();
    let pids: Vec<u32> = roots.iter().map(|(_, root)| *root).collect();
    for ((agent, _), tree) in roots.iter().zip(trees(&pids)) {
        for pid in tree {
            out.entry(pid)
                .and_modify(|a| {
                    if a.as_ref() != Some(agent) {
                        *a = None;
                    }
                })
                .or_insert_with(|| Some(agent.clone()));
        }
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn a(n: u32) -> AgentId {
        AgentId::new(format!("agent-{n}"))
    }

    fn l(pid: u32, port: u16) -> Listener {
        Listener { pid, port }
    }

    /// The trees of two agents: agent-1 (10 → 11, 12), agent-2 (20 → 21); 99 is no agent's.
    fn tree(root: u32) -> Vec<u32> {
        match root {
            10 => vec![10, 11, 12],
            20 => vec![20, 21],
            _ => vec![root],
        }
    }

    fn trees(roots: &[u32]) -> Vec<Vec<u32>> {
        roots.iter().map(|root| tree(*root)).collect()
    }

    fn roots() -> Vec<(AgentId, u32)> {
        vec![(a(1), 10), (a(2), 20)]
    }

    /// A port is new once while it listens; another process's port is no agent's; a port that stops and listens again is new again.
    #[test]
    fn a_port_is_new_once_while_it_listens_and_again_after_it_stopped() {
        let mut n = Notice::default();
        let scan = |found: Vec<Listener>| {
            move |pids: &mut dyn FnMut() -> Vec<u32>| {
                let mut p = pids();
                p.sort();
                assert_eq!(p, [10, 11, 12, 20, 21]);
                Ok(found)
            }
        };
        assert_eq!(
            n.round(
                roots(),
                scan(vec![l(11, 3000), l(99, 5432), l(21, 5173)]),
                trees
            )
            .unwrap(),
            [(a(1), 3000), (a(2), 5173)]
        );
        assert_eq!(
            n.round(roots(), scan(vec![l(11, 3000), l(21, 5173)]), trees)
                .unwrap(),
            []
        );
        assert_eq!(n.take_gone(), []);
        // 3000 stopped, then listens again.
        assert_eq!(
            n.round(roots(), scan(vec![l(21, 5173)]), trees).unwrap(),
            []
        );
        assert_eq!(n.take_gone(), [(a(1), 3000)]);
        assert_eq!(
            n.round(roots(), scan(vec![l(12, 3000), l(21, 5173)]), trees)
                .unwrap(),
            [(a(1), 3000)]
        );
        // The same port on IPv4 and IPv6 is one.
        assert_eq!(
            n.round(
                roots(),
                scan(vec![l(12, 3000), l(12, 3000), l(21, 5173), l(21, 8080)]),
                trees
            )
            .unwrap(),
            [(a(2), 8080)]
        );
    }

    /// When an agent ends, its processes are no longer its: its server, still listening (an orphan), is not suggested, and what
    /// was remembered for it goes; trees are walked again only when the agents change or the scan asks.
    #[test]
    fn an_ended_agents_ports_are_forgotten_and_trees_are_walked_only_when_needed() {
        let mut n = Notice::default();
        let walks = std::cell::Cell::new(0);
        let counted = |roots: &[u32]| {
            walks.set(walks.get() + 1);
            trees(roots)
        };
        let quiet = |found: Vec<Listener>| move |_: &mut dyn FnMut() -> Vec<u32>| Ok(found);
        assert_eq!(
            n.round(roots(), quiet(vec![l(11, 3000), l(21, 5173)]), counted)
                .unwrap(),
            [(a(1), 3000), (a(2), 5173)]
        );
        assert_eq!(
            walks.get(),
            1,
            "one walk of every root when the agents change"
        );
        assert_eq!(
            n.round(roots(), quiet(vec![l(11, 3000), l(21, 5173)]), counted)
                .unwrap(),
            []
        );
        assert_eq!(walks.get(), 1, "the same agents, nothing asked: no walk");
        // agent-1 ended; its server 11 still listens.
        assert_eq!(
            n.round(
                vec![(a(2), 20)],
                quiet(vec![l(11, 3000), l(21, 5173)]),
                counted
            )
            .unwrap(),
            []
        );
        assert_eq!(walks.get(), 2);
        assert!(!n.handled.contains(&(a(1), 3000)));
        // What the ended agent's port was is said gone once (the node's caller drops it for an agent no longer running).
        assert_eq!(n.take_gone(), [(a(1), 3000)]);
        assert_eq!(n.take_gone(), []);
        // A process in two agents' trees: whose its port is, is not clear, so it is never suggested; the other agent's still is.
        let shared = |roots: &[u32]| {
            roots
                .iter()
                .map(|root| {
                    if *root == 20 {
                        vec![20, 11, 21]
                    } else {
                        tree(*root)
                    }
                })
                .collect()
        };
        let mut m = Notice::default();
        assert_eq!(
            m.round(roots(), quiet(vec![l(11, 3000), l(21, 5173)]), shared)
                .unwrap(),
            [(a(2), 5173)]
        );
    }

    /// A scan that fails leaves what was handled as it was.
    #[test]
    fn a_failed_scan_changes_nothing() {
        let mut n = Notice::default();
        let ok = |found: Vec<Listener>| move |_: &mut dyn FnMut() -> Vec<u32>| Ok(found);
        assert_eq!(
            n.round(roots(), ok(vec![l(11, 3000)]), trees).unwrap(),
            [(a(1), 3000)]
        );
        let failed = |_: &mut dyn FnMut() -> Vec<u32>| Err(io::Error::other("no table"));
        assert!(n.round(roots(), failed, trees).is_err());
        assert_eq!(n.round(roots(), ok(vec![l(11, 3000)]), trees).unwrap(), []);
    }

    #[test]
    fn a_slow_round_doubles_the_wait_up_to_a_minute() {
        let quick = Duration::from_millis(1);
        let slow = Duration::from_millis(9);
        assert_eq!(next_wait(EVERY, quick), EVERY);
        assert_eq!(next_wait(EVERY, slow), Duration::from_secs(10));
        assert_eq!(next_wait(Duration::from_secs(40), slow), LONGEST);
        assert_eq!(next_wait(LONGEST, quick), EVERY);
    }
}
