//! ADR-0088 Amendment B: the node suggests a port an agent's processes start listening on.
//!
//! Every [`EVERY`], while agents run, the node's own thread asks the system which of the agents' processes listen on a TCP port a
//! forward reaches ([`agora_platform::ListenerScan`]). A port newly held by a process in an agent's tree is suggested for that agent
//! (`PreviewSuggested`, through the same limits as the mesh tool `preview_suggest`) once its port passes the checks an open runs
//! ([`crate::preview::Previews::refusal`]). [`Notice`] is the plain part: which (agent, port) pairs are new.
//!
//! A listener is handed out only once it listened at two rounds in a row, held by the same process through the same sockets (t-12092,
//! t-12344: [`Listener::socket`]): a server that lives shorter than the wait between rounds, such as one a test starts and stops, is
//! never connected to nor suggested, even when the same process opens the same port again before the next round. A first sighting
//! is only remembered, within [`PENDING_PER_AGENT`] and [`PENDING`]. On macOS the kernel may give a new socket the number of one
//! that is gone, Windows' clock may give two sockets made within one tick (about 16 ms) the same time, and a socket the system did
//! not name (0, at either round) leaves the process and port to tell listeners apart.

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

/// First sightings remembered for one agent at a time ([`Notice`]'s `pending`); more in one round are dropped, and wait for a later one.
pub const PENDING_PER_AGENT: usize = 32;
/// First sightings remembered in all.
pub const PENDING: usize = 256;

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
    /// Listeners first seen at the last round and not handled yet: (agent, port, the process that held it, its sockets). One still
    /// held by the same process through the same sockets at the next round is handed out; the others are dropped.
    pending: BTreeSet<(AgentId, u16, u32, u64)>,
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
    /// last round. The trees are walked again when the running agents changed, and whenever `scan` asks. A pair is new only once it
    /// listened at two rounds in a row, held by the same process through the same sockets; a failed scan forgets every first sighting.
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
        let listening = match listening {
            Ok(l) => l,
            Err(e) => {
                self.pending.clear();
                return Err(e);
            }
        };
        let held: BTreeSet<(AgentId, u16, u32, u64)> = listening
            .iter()
            .filter_map(|l| {
                self.owners
                    .get(&l.pid)
                    .and_then(Option::as_ref)
                    .map(|a| (a.clone(), l.port, l.pid, l.socket))
            })
            .collect();
        let now: BTreeSet<(AgentId, u16)> = held
            .iter()
            .map(|(a, port, _, _)| (a.clone(), *port))
            .collect();
        self.gone = self.handled.difference(&now).cloned().collect();
        self.handled.retain(|k| now.contains(k));
        // Not handled yet: new when the last round saw it held by the same process through the same sockets, else a first sighting.
        let mut new: Vec<(AgentId, u16)> = Vec::new();
        let mut first: BTreeSet<(AgentId, u16, u32, u64)> = BTreeSet::new();
        let mut per_agent: HashMap<AgentId, usize> = HashMap::new();
        for (agent, port, pid, socket) in held {
            let pair = (agent, port);
            if self.handled.contains(&pair) || new.contains(&pair) {
                continue;
            }
            let key = (pair.0, pair.1, pid, socket);
            if self.seen_last_round(&key) {
                new.push((key.0, key.1));
                continue;
            }
            let count = per_agent.entry(key.0.clone()).or_insert(0);
            if *count < PENDING_PER_AGENT && first.len() < PENDING {
                *count += 1;
                first.insert(key);
            }
        }
        self.pending = first;
        self.handled.extend(new.iter().cloned());
        Ok(new)
    }
}

impl Notice {
    /// Whether the last round saw this listener first: the same agent, port and process, through the same sockets. A socket of 0 (the
    /// system named none, at either round) is unknown, never a change, so a row that only sometimes has it still comes out.
    fn seen_last_round(&self, (agent, port, pid, socket): &(AgentId, u16, u32, u64)) -> bool {
        let from = (agent.clone(), *port, *pid, 0);
        let to = (agent.clone(), *port, *pid, u64::MAX);
        self.pending
            .range(from..=to)
            .any(|(_, _, _, was)| *was == *socket || *was == 0 || *socket == 0)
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
        Listener {
            pid,
            port,
            socket: 1,
            reach: Default::default(),
        }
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

    /// A port is new once while it listens (at its second round); another process's port is no agent's; a port that stops and
    /// listens again is new again.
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
        for want in [vec![], vec![(a(1), 3000), (a(2), 5173)]] {
            assert_eq!(
                n.round(
                    roots(),
                    scan(vec![l(11, 3000), l(99, 5432), l(21, 5173)]),
                    trees
                )
                .unwrap(),
                want
            );
        }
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
        for want in [vec![], vec![(a(1), 3000)]] {
            assert_eq!(
                n.round(roots(), scan(vec![l(12, 3000), l(21, 5173)]), trees)
                    .unwrap(),
                want
            );
        }
        // The same port on IPv4 and IPv6 is one.
        for want in [vec![], vec![(a(2), 8080)]] {
            assert_eq!(
                n.round(
                    roots(),
                    scan(vec![l(12, 3000), l(12, 3000), l(21, 5173), l(21, 8080)]),
                    trees
                )
                .unwrap(),
                want
            );
        }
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
        for want in [vec![], vec![(a(1), 3000), (a(2), 5173)]] {
            assert_eq!(
                n.round(roots(), quiet(vec![l(11, 3000), l(21, 5173)]), counted)
                    .unwrap(),
                want
            );
        }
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
        for want in [vec![], vec![(a(2), 5173)]] {
            assert_eq!(
                m.round(roots(), quiet(vec![l(11, 3000), l(21, 5173)]), shared)
                    .unwrap(),
                want
            );
        }
    }

    /// A scan that fails leaves what was handled as it was, and forgets the first sightings: two rounds in a row means two that read.
    #[test]
    fn a_failed_scan_keeps_what_was_handled_and_forgets_first_sightings() {
        let mut n = Notice::default();
        let ok = |found: Vec<Listener>| move |_: &mut dyn FnMut() -> Vec<u32>| Ok(found);
        let failed = |_: &mut dyn FnMut() -> Vec<u32>| Err(io::Error::other("no table"));
        for want in [vec![], vec![(a(1), 3000)]] {
            assert_eq!(
                n.round(roots(), ok(vec![l(11, 3000)]), trees).unwrap(),
                want
            );
        }
        assert!(n.round(roots(), failed, trees).is_err());
        assert_eq!(n.round(roots(), ok(vec![l(11, 3000)]), trees).unwrap(), []);
        assert_eq!(n.take_gone(), []);
        // 4000 is first seen, a scan fails, and it is seen again: a first sighting once more.
        let both = || ok(vec![l(11, 3000), l(11, 4000)]);
        assert_eq!(n.round(roots(), both(), trees).unwrap(), []);
        assert!(n.round(roots(), failed, trees).is_err());
        assert_eq!(n.round(roots(), both(), trees).unwrap(), []);
        assert_eq!(n.round(roots(), both(), trees).unwrap(), [(a(1), 4000)]);
    }

    /// t-12092: a listener seen at one round only (a test's server, between two rounds) is never handed out, so it is neither
    /// connected to nor suggested; nothing is said gone for it either.
    #[test]
    fn a_listener_seen_at_one_round_only_is_never_handed_out() {
        let mut n = Notice::default();
        let ok = |found: Vec<Listener>| move |_: &mut dyn FnMut() -> Vec<u32>| Ok(found);
        for found in [
            vec![l(11, 3000)],
            vec![],
            vec![l(11, 4000)],
            vec![l(12, 4001)],
            vec![],
        ] {
            assert_eq!(n.round(roots(), ok(found), trees).unwrap(), []);
            assert_eq!(n.take_gone(), []);
        }
        assert!(n.handled.is_empty());
        // Seen, gone, seen again: it starts over.
        for (found, want) in [
            (vec![l(11, 3000)], vec![]),
            (vec![], vec![]),
            (vec![l(11, 3000)], vec![]),
            (vec![l(11, 3000)], vec![(a(1), 3000)]),
        ] {
            assert_eq!(n.round(roots(), ok(found), trees).unwrap(), want);
        }
    }

    /// t-12092: two rounds in a row by the same process; another process of the agent on the same port starts over.
    #[test]
    fn another_process_on_the_same_port_starts_over() {
        let mut n = Notice::default();
        let ok = |found: Vec<Listener>| move |_: &mut dyn FnMut() -> Vec<u32>| Ok(found);
        assert_eq!(n.round(roots(), ok(vec![l(11, 3000)]), trees).unwrap(), []);
        assert_eq!(n.round(roots(), ok(vec![l(12, 3000)]), trees).unwrap(), []);
        assert_eq!(
            n.round(roots(), ok(vec![l(12, 3000)]), trees).unwrap(),
            [(a(1), 3000)]
        );
        // Once handled, the pair stays handled while the port listens, whichever of the agent's processes holds it.
        assert_eq!(n.round(roots(), ok(vec![l(11, 3000)]), trees).unwrap(), []);
        assert_eq!(n.take_gone(), []);
    }

    /// t-12344: a process that closes its port and opens it again between two rounds holds it through another socket, so it starts
    /// over, as another process would; the same socket at the next round is handed out, and so is one whose system names no socket.
    #[test]
    fn a_port_opened_again_by_the_same_process_starts_over() {
        let mut n = Notice::default();
        let ok = |found: Vec<Listener>| move |_: &mut dyn FnMut() -> Vec<u32>| Ok(found);
        let at = |socket| Listener {
            pid: 11,
            port: 3000,
            socket,
            reach: Default::default(),
        };
        assert_eq!(n.round(roots(), ok(vec![at(7)]), trees).unwrap(), []);
        // A test's short-lived servers on one fixed port: a new socket at every round, never handed out.
        for socket in [8, 9, 10] {
            assert_eq!(n.round(roots(), ok(vec![at(socket)]), trees).unwrap(), []);
        }
        assert_eq!(
            n.round(roots(), ok(vec![at(10)]), trees).unwrap(),
            [(a(1), 3000)]
        );
        // No socket named: the process and the port decide, as before; a 0 at either round is unknown, never a change.
        for (first, second) in [(0, 0), (0, 5), (5, 0)] {
            let mut m = Notice::default();
            assert_eq!(m.round(roots(), ok(vec![at(first)]), trees).unwrap(), []);
            assert_eq!(
                m.round(roots(), ok(vec![at(second)]), trees).unwrap(),
                [(a(1), 3000)],
                "{first} then {second}"
            );
        }
    }

    /// t-12092: first sightings are bounded per agent and in all; the ones left out wait for a later round, a handed-out pair is
    /// never dropped for them, and an ended agent's first sightings go.
    #[test]
    fn first_sightings_are_bounded_and_an_ended_agents_go() {
        // Nine agents, roots 100..=108, each its own only process, and 40 ports each.
        let nine: Vec<(AgentId, u32)> = (1..=9).map(|i| (a(i), 99 + i)).collect();
        let own = |roots: &[u32]| roots.iter().map(|r| vec![*r]).collect::<Vec<_>>();
        let all: Vec<Listener> = (100..=108)
            .flat_map(|pid| (0..40).map(move |i| l(pid, 10_000 + (pid as u16 - 100) * 100 + i)))
            .collect();
        let ok = |found: Vec<Listener>| move |_: &mut dyn FnMut() -> Vec<u32>| Ok(found);
        let mut n = Notice::default();
        assert_eq!(n.round(nine.clone(), ok(all.clone()), own).unwrap(), []);
        assert_eq!(n.pending.len(), PENDING);
        for (agent, _) in &nine {
            let mine = n.pending.iter().filter(|(x, _, _, _)| x == agent).count();
            assert!(mine <= PENDING_PER_AGENT, "{agent:?}: {mine}");
        }
        let second = n.round(nine.clone(), ok(all.clone()), own).unwrap();
        assert_eq!(second.len(), PENDING);
        assert_eq!(n.handled.len(), PENDING);
        // What was left out is first seen now (8 of each of the first eight agents, 32 of the ninth), then handed out; the ninth's
        // last 8 a round later.
        assert_eq!(n.pending.len(), 96);
        assert_eq!(
            n.round(nine.clone(), ok(all.clone()), own).unwrap().len(),
            96
        );
        assert_eq!(n.pending.len(), 8);
        assert_eq!(
            n.round(nine.clone(), ok(all.clone()), own).unwrap().len(),
            8
        );
        assert_eq!(n.handled.len(), 9 * 40);
        assert!(n.pending.is_empty());

        // An agent that ends takes its first sightings with it; back again, its port starts over.
        let mut m = Notice::default();
        assert_eq!(m.round(roots(), ok(vec![l(11, 3000)]), trees).unwrap(), []);
        assert_eq!(
            m.round(vec![(a(2), 20)], ok(vec![l(11, 3000)]), trees)
                .unwrap(),
            []
        );
        assert!(m.pending.is_empty());
        assert_eq!(m.round(roots(), ok(vec![l(11, 3000)]), trees).unwrap(), []);
        assert_eq!(
            m.round(roots(), ok(vec![l(11, 3000)]), trees).unwrap(),
            [(a(1), 3000)]
        );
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
