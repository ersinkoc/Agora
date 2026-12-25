//! ADR-0196 D2: the node says when a real browser runs in an agent's process tree, and ends one the person closes.
//!
//! Every [`EVERY`], while agents run, the node's own thread walks each agent's tree ([`Scanner`]). A process whose short name is a
//! browser's ([`agora_platform::browsers::kind_of_name`]) is the only one whose arguments are read, once for its life, and only
//! the arguments: never its environment. [`Browsers`] turns what the scan finds into `BrowserSeen` and `BrowserGone`, with at most
//! [`PER_AGENT`] shown for an agent. [`end`] is the person's Close: it checks that the browser is still in that agent's tree with
//! the start time it was seen with, and ends the browser's own process tree, never the agent.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io;
use std::time::{Duration, Instant};

use agora_core::AgentId;
use agora_platform::browsers::{classify, kind_of_name, BrowserRoot};
use agora_platform::{Listener, ProcessInfo, Reach};

/// How often a round runs while agents run.
pub const EVERY: Duration = crate::preview_notice::EVERY;
/// The most browsers one agent shows; any more are not looked at.
pub const PER_AGENT: usize = 4;
/// How often a browser still running is said again under its own id, to a hub that does not keep them (t-11594). Such a hub keeps no view of browsers, so a window opened after one
/// started learns of it from this, within this long. Every event is written to the node's log and the hub's store, so it is rare: at
/// most 288 a day for each browser, and 4 browsers for each agent.
pub const RENEW: Duration = Duration::from_secs(300);

/// One browser root the scan found: whose tree it is in, and which process it is (the pid with its start time, so a pid the system
/// gave to another program since is never mistaken for it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub agent: AgentId,
    pub pid: u32,
    pub started: u64,
    pub root: BrowserRoot,
}

/// Rounds the node looks for one browser's DevTools port before it stops: one that never listens where its arguments say, or a process
/// that listens on several ports or none, never resolves, and each look costs a read of listeners (about a minute at [`EVERY`]).
pub const PORT_ASKS: u32 = 12;

/// ADR-0196 D3: the DevTools port of each browser, said only while it is seen to listen there (t-12639). A port the browser chose
/// (`--remote-debugging-port=0`) is the one port its own process listens on; a port its arguments name (`=<N>`) is taken when the
/// browser, or a process it started (a `google-chrome` script starts the program), listens on it. Either way a preview must reach that
/// listener and not another program on the same port ([`reached`]). What is known belongs to one process (its pid and start time), and
/// goes as soon as that listener does.
#[derive(Debug, Default)]
pub struct Ports {
    known: HashMap<(u32, u64), Port>,
    listeners: agora_platform::ListenerScan,
    /// The processes the last look asked about.
    asked: Vec<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Port {
    /// Not seen, after this many looks.
    Asked(u32),
    /// Process `by`, the browser's or one it started, listens on `port`.
    Seen { port: u16, by: u32 },
}

/// Whether a preview of `port` reaches the listener on `mine`: it takes the first loopback address that answers
/// ([`crate::preview::loopback_order`]). Chrome goes to `::1` when another program holds the port on `127.0.0.1`, so an address before
/// the browser's own is tried here, and one that answers is another program's.
fn reached(port: u16, mine: Reach) -> bool {
    for addr in crate::preview::loopback_order(port) {
        if (addr.is_ipv4() && mine.v4) || (addr.is_ipv6() && mine.v6) {
            return true;
        }
        if std::net::TcpStream::connect_timeout(&addr, crate::preview::PROBE).is_ok() {
            return false;
        }
    }
    false
}

impl Ports {
    /// One round: sets the port of every browser in `found`, asking the system what listens only when there is a browser with a port to
    /// find or to check again. `below(pid)` is a browser's process and every one under it.
    pub fn look(&mut self, found: &mut [Found], below: impl Fn(u32) -> Vec<u32>) {
        let mut pids = self.wanted(found, &below);
        pids.sort_unstable();
        pids.dedup();
        if pids != self.asked {
            // A process that started after its socket was first seen would otherwise stay without it.
            self.listeners.forget_unowned();
            self.asked.clone_from(&pids);
        }
        let listening = if pids.is_empty() {
            Ok(Vec::new())
        } else {
            self.listeners.round(|| pids)
        };
        self.settle(found, listening.ok().as_deref(), below, reached);
    }

    /// The processes whose listeners this round needs: for a browser whose port is not known, itself and all it started, [`PORT_ASKS`]
    /// times at most (this counts the look); for one that is, the process that listens. What is known of a browser no longer found is
    /// forgotten.
    fn wanted(&mut self, found: &[Found], below: impl Fn(u32) -> Vec<u32>) -> Vec<u32> {
        let now: HashSet<(u32, u64)> = found.iter().map(|f| (f.pid, f.started)).collect();
        self.known.retain(|k, _| now.contains(k));
        let mut pids = Vec::new();
        for f in found
            .iter()
            .filter(|f| f.root.auto_port || f.root.devtools_port != 0)
        {
            match self
                .known
                .entry((f.pid, f.started))
                .or_insert(Port::Asked(0))
            {
                Port::Asked(n) if *n < PORT_ASKS => {
                    *n += 1;
                    pids.push(f.pid);
                    pids.extend(below(f.pid));
                }
                Port::Asked(_) => {}
                Port::Seen { by, .. } => pids.push(*by),
            }
        }
        pids
    }

    /// Sets every browser's port to the one seen, or none, with what the asked processes listen on now (`None` when the system did not
    /// say: what is known stays). `reached` as [`reached`].
    fn settle(
        &mut self,
        found: &mut [Found],
        listening: Option<&[Listener]>,
        below: impl Fn(u32) -> Vec<u32>,
        reached: impl Fn(u16, Reach) -> bool,
    ) {
        for f in found {
            let said = std::mem::take(&mut f.root.devtools_port);
            let Some(state) = self.known.get_mut(&(f.pid, f.started)) else {
                continue;
            };
            if let Some(listening) = listening {
                match *state {
                    // Closed, or the process is no longer one of the browser's: looked for anew from the next round.
                    Port::Seen { port, by } => {
                        let still = listening.iter().any(|l| l.pid == by && l.port == port)
                            && (by == f.pid || below(f.pid).contains(&by));
                        if !still {
                            *state = Port::Asked(0);
                        }
                    }
                    Port::Asked(_) if listening.is_empty() => {}
                    Port::Asked(_) => {
                        let mine = if f.root.auto_port {
                            // Several ports: which one is not said, so none (never a guess).
                            let mut own = listening.iter().filter(|l| l.pid == f.pid);
                            own.next().filter(|_| own.next().is_none())
                        } else {
                            let own = below(f.pid);
                            listening.iter().find(|l| {
                                l.port == said && (l.pid == f.pid || own.contains(&l.pid))
                            })
                        };
                        if let Some(l) = mine.filter(|l| reached(l.port, l.reach)) {
                            *state = Port::Seen {
                                port: l.port,
                                by: l.pid,
                            };
                        }
                    }
                }
            }
            if let Port::Seen { port, .. } = *state {
                f.root.devtools_port = port;
            }
        }
    }
}

/// A browser to say: new, or one whose arguments' reading changed (the same `browser_id`, sent again).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seen {
    pub agent: AgentId,
    pub browser_id: String,
    pub root: BrowserRoot,
}

/// What a round changed.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Changes {
    pub seen: Vec<Seen>,
    /// `(agent, browser_id)` of the browsers that ended.
    pub gone: Vec<(AgentId, String)>,
}

/// When a browser that did not change is said again ([`Browsers::round`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Renew {
    /// After [`RENEW`]: the hub keeps no browsers.
    Late,
    Never,
    Now,
}

impl Renew {
    fn due(self, since: Duration) -> bool {
        match self {
            Renew::Late => since >= RENEW,
            Renew::Never => false,
            Renew::Now => true,
        }
    }
}

struct Tracked {
    id: String,
    root: BrowserRoot,
    said: Instant,
}

/// Which browsers the node has said, and which process each one is.
#[derive(Default)]
pub struct Browsers {
    next: u64,
    live: BTreeMap<(AgentId, u32, u64), Tracked>,
}

impl Browsers {
    /// One round over what the scan found: a browser not said yet is [`Seen`] under a new id (`b-N`, never a process id), one that
    /// is no longer found is gone, and one said [`RENEW`] ago or more is said again under its id. At most [`PER_AGENT`] per agent, the
    /// oldest first.
    ///
    /// t-11594: a hub that keeps them (`browser.seen.kept.v1`) needs no renewal (`renew`: [`Renew::Never`]); it hears each again when what
    /// it kept may be gone ([`Renew::Now`]).
    pub fn round(&mut self, mut found: Vec<Found>, now: Instant, renew: Renew) -> Changes {
        found.sort_by(|a, b| (&a.agent, a.started, a.pid).cmp(&(&b.agent, b.started, b.pid)));
        let mut shown: HashMap<AgentId, usize> = HashMap::new();
        found.retain(|f| {
            let n = shown.entry(f.agent.clone()).or_default();
            *n += 1;
            *n <= PER_AGENT
        });
        let mut out = Changes::default();
        let present: HashSet<(AgentId, u32, u64)> = found
            .iter()
            .map(|f| (f.agent.clone(), f.pid, f.started))
            .collect();
        let ended: Vec<(AgentId, u32, u64)> = self
            .live
            .keys()
            .filter(|k| !present.contains(*k))
            .cloned()
            .collect();
        for k in ended {
            if let Some(t) = self.live.remove(&k) {
                out.gone.push((k.0, t.id));
            }
        }
        for f in found {
            let key = (f.agent.clone(), f.pid, f.started);
            match self.live.get_mut(&key) {
                Some(t) if t.root == f.root && !renew.due(now.duration_since(t.said)) => {}
                Some(t) => {
                    t.root = f.root.clone();
                    t.said = now;
                    out.seen.push(Seen {
                        agent: f.agent,
                        browser_id: t.id.clone(),
                        root: f.root.clone(),
                    });
                }
                None => {
                    self.next += 1;
                    let id = format!("b-{}", self.next);
                    out.seen.push(Seen {
                        agent: f.agent,
                        browser_id: id.clone(),
                        root: f.root.clone(),
                    });
                    self.live.insert(
                        key,
                        Tracked {
                            id,
                            root: f.root.clone(),
                            said: now,
                        },
                    );
                }
            }
        }
        out
    }

    /// Everything said so far is gone (no agent runs): the ends to say.
    pub fn clear(&mut self) -> Vec<(AgentId, String)> {
        std::mem::take(&mut self.live)
            .into_iter()
            .map(|(k, t)| (k.0, t.id))
            .collect()
    }

    /// The process `browser_id` of `agent` named when it was said: `(pid, start time)`.
    pub fn lookup(&self, agent: &AgentId, browser_id: &str) -> Option<(u32, u64)> {
        self.live
            .iter()
            .find(|(k, t)| &k.0 == agent && t.id == browser_id)
            .map(|(k, _)| (k.1, k.2))
    }
}

/// What a scan reads about each browser-named process, kept for the process's life (its arguments never change).
#[derive(Default)]
pub struct Scanner {
    known: HashMap<(u32, u64), Option<BrowserRoot>>,
}

impl Scanner {
    /// The browser roots in the agents' trees. `tree(root)` is every process at or below an agent's own process, `start(pid)` a
    /// process's start time and `args(pid)` its arguments ([`agora_platform::browsers::arguments`]); the last is asked only for a
    /// browser-named process not read before. A process in more than one agent's tree is no agent's, and a browser whose parent is
    /// itself a browser process of the same tree (a distribution's `google-chrome` script and the program it starts) is not a second
    /// root. An error of `args` other than the process having ended is the answer (`Unsupported`: this system cannot tell).
    pub fn scan(
        &mut self,
        roots: &[(AgentId, u32)],
        tree: impl Fn(u32) -> Vec<ProcessInfo>,
        start: impl Fn(u32) -> Option<u64>,
        args: impl Fn(u32) -> io::Result<Vec<String>>,
    ) -> io::Result<Vec<Found>> {
        // The browser-named processes of every tree, with each owner.
        let mut cands: HashMap<u32, (Vec<AgentId>, u32, String)> = HashMap::new();
        for (agent, root) in roots {
            for p in tree(*root) {
                // The agent's own process is never a browser here, whatever its program is called: Close must never end the agent.
                if p.pid == *root || kind_of_name(&p.name).is_none() {
                    continue;
                }
                let e = cands
                    .entry(p.pid)
                    .or_insert_with(|| (Vec::new(), p.ppid, p.name.clone()));
                if !e.0.contains(agent) {
                    e.0.push(agent.clone());
                }
            }
        }
        let mut seen_now: HashSet<(u32, u64)> = HashSet::new();
        let mut roots_found: HashMap<u32, (AgentId, u64, BrowserRoot, u32)> = HashMap::new();
        for (pid, (owners, ppid, name)) in &cands {
            let [owner] = owners.as_slice() else { continue };
            let Some(started) = start(*pid) else { continue };
            seen_now.insert((*pid, started));
            let classified = match self.known.get(&(*pid, started)) {
                Some(c) => c.clone(),
                None => match args(*pid) {
                    Ok(a) => {
                        let c = classify(name, &a);
                        self.known.insert((*pid, started), c.clone());
                        c
                    }
                    Err(e) if e.kind() == io::ErrorKind::Unsupported => return Err(e),
                    // It ended, or cannot be read: not looked at now, tried again at the next round.
                    Err(_) => continue,
                },
            };
            if let Some(root) = classified {
                roots_found.insert(*pid, (owner.clone(), started, root, *ppid));
            }
        }
        self.known.retain(|k, _| seen_now.contains(k));
        let mut out: Vec<Found> = roots_found
            .iter()
            .filter(|(_, (_, _, _, ppid))| !roots_found.contains_key(ppid))
            .map(|(pid, (agent, started, root, _))| Found {
                agent: agent.clone(),
                pid: *pid,
                started: *started,
                root: root.clone(),
            })
            .collect();
        out.sort_by(|a, b| (&a.agent, a.started, a.pid).cmp(&(&b.agent, b.started, b.pid)));
        Ok(out)
    }
}

/// Why a close did nothing.
#[derive(Debug, PartialEq, Eq)]
pub enum CloseError {
    /// The browser ended, or is not the process it was said to be, or is no longer in the agent's tree.
    Gone,
    /// The system would not end it.
    Failed,
}

/// The person's Close: ends browser process `pid`, which started at `started`, and what it started. It first checks that the process
/// is still that one and still in the tree of `agent_root`, the agent's own process; it never ends the agent. The browser's own
/// process is asked to end first (a browser then closes its helpers), and the helpers still running are ended after, each only if it
/// is the process it was read as.
pub fn end(agent_root: u32, pid: u32, started: u64) -> Result<(), CloseError> {
    // Belt and braces with the scan: the agent's own process is never a browser to end, so a Close never stops the agent.
    if pid == agent_root {
        return Err(CloseError::Gone);
    }
    let table = agora_platform::ProcessTable::read().map_err(|_| CloseError::Failed)?;
    let in_agent = table
        .tree(agent_root)
        .map_err(|_| CloseError::Gone)?
        .iter()
        .any(|p| p.pid == pid);
    if !in_agent || agora_platform::process_start_time(pid) != Some(started) {
        return Err(CloseError::Gone);
    }
    // The helpers, with their start times, read before the browser is asked to end.
    let helpers: Vec<(u32, u64)> = table
        .tree(pid)
        .map_err(|_| CloseError::Gone)?
        .iter()
        .filter(|p| p.pid != pid)
        .filter_map(|p| agora_platform::process_start_time(p.pid).map(|s| (p.pid, s)))
        .collect();
    match agora_platform::terminate_if_started(pid, started) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(CloseError::Gone),
        Err(_) => return Err(CloseError::Failed),
    }
    for (helper, at) in helpers {
        // A helper that already ended with its browser is `NotFound`, and is what is expected.
        let _ = agora_platform::terminate_if_started(helper, at);
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use agora_platform::browsers::BrowserKind;

    fn a(n: u32) -> AgentId {
        AgentId::new(format!("agent-{n}"))
    }

    /// One fixed starting instant, so a test moves time by adding to it.
    fn t0() -> Instant {
        thread_local! { static T0: Instant = Instant::now(); }
        T0.with(|t| *t)
    }

    fn root(port: u16) -> BrowserRoot {
        BrowserRoot {
            kind: BrowserKind::Chromium,
            headed: true,
            devtools_port: port,
            auto_port: false,
            allow_origins: String::new(),
        }
    }

    fn on(pid: u32, port: u16) -> Listener {
        Listener {
            pid,
            port,
            socket: 0,
            reach: Reach {
                v4: true,
                v6: false,
            },
        }
    }

    /// Browser `pid` that chose its port (`said` 0) or was told `said`.
    fn asked(pid: u32, said: u16) -> Found {
        let mut f = found(1, pid, 1);
        f.root = root(said);
        f.root.auto_port = said == 0;
        f
    }

    /// One round as [`Ports::look`] runs it, with `listening` as what the system says: the ports said, and the processes asked about.
    fn look(
        ports: &mut Ports,
        browsers: &[Found],
        listening: &[Listener],
        below: impl Fn(u32) -> Vec<u32>,
    ) -> (Vec<u16>, Vec<u32>) {
        let mut found = browsers.to_vec();
        let mut want = ports.wanted(&found, &below);
        want.dedup();
        let of: Vec<Listener> = listening
            .iter()
            .filter(|l| want.contains(&l.pid))
            .copied()
            .collect();
        ports.settle(&mut found, Some(&of), below, |_, _| true);
        (found.iter().map(|f| f.root.devtools_port).collect(), want)
    }

    fn alone(pid: u32) -> Vec<u32> {
        vec![pid]
    }

    /// t-11594: a hub that keeps the browsers hears one again only when it may have lost it, under the same id.
    #[test]
    fn a_hub_that_keeps_browsers_gets_no_renewals() {
        let mut b = Browsers::default();
        b.round(vec![found(1, 100, 5)], t0(), Renew::Never);
        let late = t0() + RENEW * 3;
        let quiet = b.round(vec![found(1, 100, 5)], late, Renew::Never);
        assert_eq!(quiet, Changes::default());
        let c = b.round(vec![found(1, 100, 5)], late, Renew::Now);
        assert_eq!((c.seen.len(), c.gone.len()), (1, 0));
        assert_eq!(c.seen[0].browser_id, "b-1");
    }

    #[test]
    fn a_chosen_port_is_the_one_port_the_browser_listens_on() {
        let all = [asked(10, 0), asked(11, 0), asked(12, 0), found(1, 13, 1)];
        let listening = [on(10, 41000), on(11, 41001), on(11, 41002), on(13, 41003)];
        let (said, want) = look(&mut Ports::default(), &all, &listening, alone);
        // 10: its one port; 11: two ports, none; 12: none; 13 has no DevTools flag and is never looked for.
        assert_eq!(said, [41000, 0, 0, 0]);
        assert_eq!(want, [10, 11, 12]);
    }

    #[test]
    fn a_named_port_is_said_only_when_the_browser_or_what_it_started_listens_there() {
        let all = [
            asked(10, 9222),
            asked(11, 9223),
            asked(12, 9224),
            asked(14, 9225),
        ];
        // 10 listens where it says; 11 on another port; 12's port is another program's (99); 14 is a script whose program (15) listens.
        let listening = [on(10, 9222), on(11, 9333), on(99, 9224), on(15, 9225)];
        let below = |p| if p == 14 { vec![14, 15] } else { vec![p] };
        let (said, _) = look(&mut Ports::default(), &all, &listening, below);
        assert_eq!(said, [9222, 0, 0, 9225]);
    }

    #[test]
    fn a_named_port_that_listens_later_is_said_then_under_the_same_browser() {
        let (mut ports, mut b) = (Ports::default(), Browsers::default());
        let mut said = Vec::new();
        for i in 0..4 {
            let listening = if i < 2 { vec![] } else { vec![on(10, 9222)] };
            let (port, _) = look(&mut ports, &[asked(10, 9222)], &listening, alone);
            for s in b
                .round(vec![asked(10, port[0])], t0() + EVERY * i, Renew::Late)
                .seen
            {
                said.push((i, s.browser_id, s.root.devtools_port));
            }
        }
        // `asked(10, 0)` reads as a browser that chose its port, which changes nothing of what is said here.
        assert_eq!(said, [(0, "b-1".to_string(), 0), (2, "b-1".into(), 9222)]);
    }

    /// Red before t-12639: a chosen port was said, then dropped once the rounds to look for it were used up (about a minute).
    #[test]
    fn a_port_is_kept_while_its_browser_listens_there() {
        for said in [0, 9222] {
            let mut ports = Ports::default();
            for i in 0..PORT_ASKS * 2 {
                let got = look(&mut ports, &[asked(10, said)], &[on(10, 9222)], alone);
                assert_eq!(got, (vec![9222], vec![10]), "round {i}");
            }
        }
    }

    #[test]
    fn a_port_is_dropped_when_its_listener_closes_or_is_another_processs() {
        for said in [0, 9222] {
            let mut ports = Ports::default();
            let b = [asked(10, said)];
            assert_eq!(look(&mut ports, &b, &[on(10, 9222)], alone).0, [9222]);
            // The browser closed it, and another program has the port now.
            assert_eq!(look(&mut ports, &b, &[on(99, 9222)], alone).0, [0]);
            assert_eq!(look(&mut ports, &b, &[on(99, 9222)], alone).0, [0]);
            // Its own again: found again.
            assert_eq!(look(&mut ports, &b, &[on(10, 9222)], alone).0, [9222]);
            // The same pid, another process (another start time): nothing is carried over.
            let mut later = asked(10, said);
            later.started = 7;
            assert_eq!(look(&mut ports, &[later], &[], alone).0, [0]);
        }
        // The program a script started listened, ended, and its pid is a program elsewhere now.
        let mut ports = Ports::default();
        let b = [asked(14, 9225)];
        let on15 = [on(15, 9225)];
        assert_eq!(look(&mut ports, &b, &on15, |_| vec![14, 15]).0, [9225]);
        assert_eq!(look(&mut ports, &b, &on15, |_| vec![14]).0, [0]);
    }

    #[test]
    fn a_round_the_system_did_not_answer_changes_nothing_known() {
        let mut ports = Ports::default();
        let b = [asked(10, 9222)];
        assert_eq!(look(&mut ports, &b, &[on(10, 9222)], alone).0, [9222]);
        let mut found = b.to_vec();
        ports.settle(&mut found, None, alone, |_, _| true);
        assert_eq!(found[0].root.devtools_port, 9222);
    }

    #[test]
    fn a_browser_that_never_resolves_is_looked_for_a_bounded_number_of_times() {
        let mut ports = Ports::default();
        let both = [asked(10, 9222), asked(11, 0)];
        for _ in 0..PORT_ASKS {
            assert_eq!(
                look(&mut ports, &both, &[], alone),
                (vec![0, 0], vec![10, 11])
            );
        }
        assert_eq!(look(&mut ports, &both, &[], alone), (vec![0, 0], vec![]));
        // The pid given to a later browser is another browser: it is looked for, and has its own answer.
        let mut later = asked(10, 9222);
        later.started = 7;
        let got = look(&mut ports, &[later], &[on(10, 9222)], alone);
        assert_eq!(got, (vec![9222], vec![10]));
    }

    /// Through the system's own lookup, on every system: this process listens, as a browser would.
    #[test]
    fn a_named_port_is_checked_with_what_the_system_says_listens() {
        let me = std::process::id();
        let mut ports = Ports::default();
        let mut round = |all: &[Found]| {
            let mut found = all.to_vec();
            ports.look(&mut found, alone);
            found
                .iter()
                .map(|f| f.root.devtools_port)
                .collect::<Vec<_>>()
        };
        let held = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = held.local_addr().unwrap().port();
        // This process has it, and another one that names the same port does not.
        assert_eq!(round(&[asked(me, port), asked(1, port)]), [port, 0]);
        assert_eq!(round(&[asked(me, port), asked(1, port)]), [port, 0]);
        // Closed: gone within a moment (another test of this process may be given the port in between).
        drop(held);
        let gone = (0..40).any(|_| {
            std::thread::sleep(Duration::from_millis(50));
            round(&[asked(me, port)]) == [0]
        });
        assert!(gone, "{port} is still said");
    }

    /// Two programs on one port, each on its own loopback address, as two Chromes told the same port are: a preview reaches one of them.
    #[test]
    fn a_port_shared_with_another_program_is_said_only_for_the_one_a_preview_reaches() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let Ok(_l6) = std::net::TcpListener::bind(("::1", port)) else {
            eprintln!("no IPv6 loopback here, or {port} is taken on it");
            return;
        };
        let v6_first = crate::preview::loopback_order(port)[0].is_ipv6();
        let on_v4 = Reach {
            v4: true,
            v6: false,
        };
        let on_v6 = Reach {
            v4: false,
            v6: true,
        };
        assert_eq!(reached(port, on_v4), !v6_first);
        assert_eq!(reached(port, on_v6), v6_first);
        // Alone on the port, its address does not matter.
        drop(l);
        // Not at once: a child that another test of this process starts right then holds the closed socket too, until its exec (seen on
        // Linux: the `sleep`s of the two Close tests, for a fraction of a millisecond).
        let at = Instant::now();
        let alone = (0..100).any(|_| {
            let alone = reached(port, on_v6);
            if !alone {
                std::thread::sleep(Duration::from_millis(50));
            }
            alone
        });
        eprintln!("{port} was free on 127.0.0.1 after {:?}", at.elapsed());
        assert!(alone, "{port} still answers on 127.0.0.1");
    }

    fn found(agent: u32, pid: u32, started: u64) -> Found {
        Found {
            agent: a(agent),
            pid,
            started,
            root: root(0),
        }
    }

    fn p(pid: u32, ppid: u32, name: &str) -> ProcessInfo {
        ProcessInfo {
            pid,
            ppid,
            name: name.into(),
        }
    }

    #[test]
    fn a_browser_is_seen_once_and_gone_when_it_ends() {
        let mut b = Browsers::default();
        let c = b.round(vec![found(1, 100, 5)], t0(), Renew::Late);
        assert_eq!(c.seen.len(), 1);
        assert_eq!(c.seen[0].browser_id, "b-1");
        assert!(c.gone.is_empty());
        assert_eq!(
            b.round(vec![found(1, 100, 5)], t0(), Renew::Late),
            Changes::default()
        );
        let c = b.round(vec![], t0(), Renew::Late);
        assert_eq!(c.gone, [(a(1), "b-1".to_string())]);
        // The next one is a new browser, with a new id.
        assert_eq!(
            b.round(vec![found(1, 101, 9)], t0(), Renew::Late).seen[0].browser_id,
            "b-2"
        );
    }

    #[test]
    fn a_browser_still_running_is_said_again_under_its_id_after_the_renew_time() {
        let mut b = Browsers::default();
        b.round(vec![found(1, 100, 5)], t0(), Renew::Late);
        let soon = t0() + RENEW - Duration::from_secs(1);
        assert_eq!(
            b.round(vec![found(1, 100, 5)], soon, Renew::Late),
            Changes::default()
        );
        let later = t0() + RENEW;
        let c = b.round(vec![found(1, 100, 5)], later, Renew::Late);
        assert_eq!(c.seen.len(), 1);
        assert_eq!(c.seen[0].browser_id, "b-1");
        // The renewal restarts the wait.
        assert_eq!(
            b.round(
                vec![found(1, 100, 5)],
                later + Duration::from_secs(5),
                Renew::Late
            ),
            Changes::default()
        );
    }

    #[test]
    fn a_pid_the_system_gave_to_another_program_is_a_new_browser() {
        let mut b = Browsers::default();
        b.round(vec![found(1, 100, 5)], t0(), Renew::Late);
        let c = b.round(vec![found(1, 100, 77)], t0(), Renew::Late);
        assert_eq!(c.gone.len(), 1);
        assert_eq!(c.seen.len(), 1);
        assert_eq!(c.seen[0].browser_id, "b-2");
    }

    #[test]
    fn a_devtools_port_that_appears_later_is_said_again_under_the_same_id() {
        let mut b = Browsers::default();
        b.round(vec![found(1, 100, 5)], t0(), Renew::Late);
        let mut f = found(1, 100, 5);
        f.root = root(9222);
        let c = b.round(vec![f], t0(), Renew::Late);
        assert_eq!(c.seen.len(), 1);
        assert_eq!(c.seen[0].browser_id, "b-1");
        assert_eq!(c.seen[0].root.devtools_port, 9222);
    }

    #[test]
    fn an_agent_shows_at_most_four_browsers_the_oldest_first() {
        let mut b = Browsers::default();
        let all: Vec<Found> = (0..6)
            .map(|i| found(1, 100 + i, 10 + u64::from(i)))
            .collect();
        let c = b.round(all.clone(), t0(), Renew::Late);
        assert_eq!(c.seen.len(), PER_AGENT);
        assert!(c.seen.iter().all(|s| s.agent == a(1)));
        // Another agent has its own four.
        let mut more = all;
        more.extend((0..2).map(|i| found(2, 200 + i, 1)));
        assert_eq!(b.round(more, t0(), Renew::Late).seen.len(), 2);
    }

    #[test]
    fn a_lookup_finds_the_process_a_browser_was_said_as() {
        let mut b = Browsers::default();
        b.round(vec![found(1, 100, 5)], t0(), Renew::Late);
        assert_eq!(b.lookup(&a(1), "b-1"), Some((100, 5)));
        assert_eq!(b.lookup(&a(2), "b-1"), None);
        assert_eq!(b.lookup(&a(1), "b-9"), None);
        assert_eq!(b.clear().len(), 1);
        assert_eq!(b.lookup(&a(1), "b-1"), None);
    }

    /// A tree: agent-1's root 10 holds a Chrome 11 with a renderer 12, and a script 13 that started `chrome` 14; agent-2's root 20 holds
    /// a `node` 21 only; process 30 is in both agents' trees.
    fn tree(root: u32) -> Vec<ProcessInfo> {
        match root {
            10 => vec![
                p(10, 1, "claude"),
                p(11, 10, "chrome"),
                p(12, 11, "chrome"),
                p(13, 10, "google-chrome"),
                p(14, 13, "chrome"),
                p(30, 10, "firefox"),
            ],
            20 => vec![p(20, 1, "claude"), p(21, 20, "node"), p(30, 20, "firefox")],
            _ => vec![],
        }
    }

    fn args(pid: u32) -> io::Result<Vec<String>> {
        let v = |a: &[&str]| Ok(a.iter().map(|s| s.to_string()).collect());
        match pid {
            11 | 13 | 14 => v(&["chrome", "--remote-debugging-port=9222"]),
            12 => v(&["chrome", "--type=renderer"]),
            30 => v(&["firefox"]),
            _ => Err(io::Error::from(io::ErrorKind::NotFound)),
        }
    }

    #[test]
    fn the_scan_finds_roots_only_and_reads_arguments_once() {
        let roots = vec![(a(1), 10), (a(2), 20)];
        let reads = std::cell::Cell::new(0);
        let counted = |pid: u32| {
            reads.set(reads.get() + 1);
            args(pid)
        };
        let mut s = Scanner::default();
        let got = s
            .scan(&roots, tree, |pid| Some(u64::from(pid)), counted)
            .unwrap();
        // 11 is a root; 12 is its renderer; 14's parent 13 is a browser root, so only the script is one; 30 is in two trees.
        let pids: Vec<u32> = got.iter().map(|f| f.pid).collect();
        assert_eq!(pids, [11, 13]);
        assert!(got
            .iter()
            .all(|f| f.agent == a(1) && f.root.devtools_port == 9222));
        let first = reads.get();
        assert_eq!(
            first, 4,
            "11, 12, 13 and 14 are read; 30 is shared and never read"
        );
        // A second round reads nothing again.
        s.scan(&roots, tree, |pid| Some(u64::from(pid)), counted)
            .unwrap();
        assert_eq!(reads.get(), first);
    }

    #[test]
    fn an_agents_own_process_is_never_a_browser_even_when_it_is_named_as_one() {
        // A kind whose program is `chrome`: its own process is the root of its tree.
        let own = |root: u32| match root {
            10 => vec![p(10, 1, "chrome"), p(11, 10, "chrome")],
            _ => vec![],
        };
        let mut s = Scanner::default();
        let got = s
            .scan(
                &[(a(1), 10)],
                own,
                |pid| Some(u64::from(pid)),
                |_| Ok(vec!["chrome".to_string()]),
            )
            .unwrap();
        // Only the process under the agent's own one can be a browser; its parent is the agent.
        assert_eq!(got.iter().map(|f| f.pid).collect::<Vec<_>>(), [11]);
    }

    #[cfg(unix)]
    #[test]
    fn close_never_ends_the_agents_own_process() {
        let mut child = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let pid = child.id();
        let started = agora_platform::process_start_time(pid).unwrap();
        // The child is the "agent" here, and its own process is named as the browser: refused, and still running.
        assert_eq!(end(pid, pid, started), Err(CloseError::Gone));
        assert!(child.try_wait().unwrap().is_none());
        let _ = child.kill();
        let _ = child.wait();
    }

    #[test]
    fn a_system_that_cannot_read_arguments_is_the_answer() {
        let mut s = Scanner::default();
        let e = s
            .scan(
                &[(a(1), 10)],
                tree,
                |pid| Some(u64::from(pid)),
                |_| Err(io::Error::from(io::ErrorKind::Unsupported)),
            )
            .unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::Unsupported);
        // A process that ended between the walk and the read is only skipped.
        let got = s
            .scan(
                &[(a(1), 10)],
                tree,
                |pid| Some(u64::from(pid)),
                |_| Err(io::Error::from(io::ErrorKind::NotFound)),
            )
            .unwrap();
        assert!(got.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn close_ends_a_process_that_is_in_the_agents_tree_and_nothing_else() {
        // The test process is the "agent"; a child it started plays the browser.
        let me = std::process::id();
        let mut child = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let pid = child.id();
        let started = agora_platform::process_start_time(pid).unwrap();
        // The wrong start time names another process: nothing is ended.
        assert_eq!(end(me, pid, started + 1), Err(CloseError::Gone));
        assert!(child.try_wait().unwrap().is_none());
        // A process outside the agent's tree is never ended: this process is not under the child.
        assert_eq!(end(pid, me, 1), Err(CloseError::Gone));
        // Not even named with its own start time (the start time alone would let it through).
        let mut other = sleeper();
        let other_pid = other.0.id();
        let other_started = agora_platform::process_start_time(other_pid).unwrap();
        assert_eq!(end(pid, other_pid, other_started), Err(CloseError::Gone));
        assert!(other.0.try_wait().unwrap().is_none());
        assert_eq!(end(me, pid, started), Ok(()));
        assert!(child.wait().is_ok());
        // It is gone now.
        assert_eq!(end(me, pid, started), Err(CloseError::Gone));
    }

    /// A child that waits a minute (no window on Windows), ended when the test ends, also when it fails.
    struct Sleeper(std::process::Child);

    impl Drop for Sleeper {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    #[cfg(unix)]
    fn sleeper() -> Sleeper {
        Sleeper(
            std::process::Command::new("sleep")
                .arg("60")
                .spawn()
                .unwrap(),
        )
    }

    #[cfg(windows)]
    fn sleeper() -> Sleeper {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        Sleeper(
            std::process::Command::new("ping")
                .args(["-n", "60", "127.0.0.1"])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .unwrap(),
        )
    }

    /// Windows, as `close_never_ends_the_agents_own_process`: the agent's own process named as the browser is refused, and runs on.
    #[cfg(windows)]
    #[test]
    fn a_windows_close_never_ends_the_agents_own_process() {
        let mut child = sleeper();
        let pid = child.0.id();
        let started = agora_platform::process_start_time(pid).unwrap();
        assert_eq!(end(pid, pid, started), Err(CloseError::Gone));
        assert!(child.0.try_wait().unwrap().is_none());
    }

    /// Windows, as `close_ends_a_process_that_is_in_the_agents_tree_and_nothing_else`: a process named with another start time, or
    /// outside the agent's tree, is never ended; the one in the tree with its own start time is.
    #[cfg(windows)]
    #[test]
    fn a_windows_close_ends_a_process_in_the_agents_tree_and_nothing_else() {
        let me = std::process::id();
        let mut child = sleeper();
        let pid = child.0.id();
        let started = agora_platform::process_start_time(pid).unwrap();
        assert_eq!(end(me, pid, started + 1), Err(CloseError::Gone));
        assert!(child.0.try_wait().unwrap().is_none());
        assert_eq!(end(pid, me, 1), Err(CloseError::Gone));
        // Outside the agent's tree, named with its own start time: still never ended (the start time alone would let it through).
        let mut other = sleeper();
        let other_pid = other.0.id();
        let other_started = agora_platform::process_start_time(other_pid).unwrap();
        assert_eq!(end(pid, other_pid, other_started), Err(CloseError::Gone));
        assert!(other.0.try_wait().unwrap().is_none());
        assert_eq!(end(me, pid, started), Ok(()));
        assert!(child.0.wait().is_ok());
        assert_eq!(end(me, pid, started), Err(CloseError::Gone));
    }

    /// ADR-0196 D2 on Windows (t-11594), through the system's own readers: a browser-named program under an agent's shell is found as a
    /// root, its arguments read from its command line, and Close ends it and leaves the agent's shell running.
    #[cfg(windows)]
    #[test]
    fn a_windows_browser_under_an_agent_is_found_and_closed() {
        use std::os::windows::process::CommandExt;
        // A copy of cmd.exe named chrome.exe plays the browser: it runs ping, and its own command line carries a browser's flags.
        let dir = std::env::temp_dir().join(format!("agora-t11594-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let chrome = dir.join("chrome.exe");
        let system = std::env::var_os("SystemRoot").unwrap();
        std::fs::copy(
            std::path::Path::new(&system)
                .join("System32")
                .join("cmd.exe"),
            &chrome,
        )
        .unwrap();
        // The agent's shell starts it (the carets keep `>` and `&` for the browser's own line), then waits on a ping of its own, so it
        // still runs after the browser ends.
        let mut shell = std::process::Command::new("cmd")
            .raw_arg(format!(
                "/c \"\"{}\" /c ping -n 60 127.0.0.1 ^>nul ^& rem --headless --remote-debugging-port=9222 & ping -n 60 127.0.0.1 >nul\"",
                chrome.display()
            ))
            .spawn()
            .unwrap();
        let root = shell.id();
        let agent = a(1);
        let table_tree = |r: u32| {
            agora_platform::ProcessTable::read()
                .and_then(|t| t.tree(r))
                .unwrap_or_default()
        };
        let mut s = Scanner::default();
        let deadline = Instant::now() + Duration::from_secs(20);
        let found = loop {
            let got = s
                .scan(
                    &[(agent.clone(), root)],
                    table_tree,
                    agora_platform::process_start_time,
                    agora_platform::browsers::arguments,
                )
                .expect("Windows reads a process's arguments");
            if !got.is_empty() || Instant::now() > deadline {
                break got;
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        assert_eq!(found.len(), 1, "{found:?}");
        let f = &found[0];
        assert_eq!(f.root.kind, BrowserKind::Chromium);
        assert!(!f.root.headed, "--headless was read: {f:?}");
        assert_eq!(f.root.devtools_port, 9222);
        assert_eq!(end(root, f.pid, f.started), Ok(()));
        // The agent's shell is still there; the browser is not.
        let browser_gone = agora_platform::process_start_time(f.pid) != Some(f.started);
        let shell_ran = shell.try_wait().unwrap().is_none();
        let _ = shell.kill();
        let _ = shell.wait();
        let _ = std::fs::remove_file(&chrome);
        let _ = std::fs::remove_dir(&dir);
        assert!(browser_gone, "Close ended the browser");
        assert!(shell_ran, "Close never ends the agent's shell");
    }
}
