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
use agora_platform::ProcessInfo;

/// How often a round runs while agents run.
pub const EVERY: Duration = crate::preview_notice::EVERY;
/// The most browsers one agent shows; any more are not looked at.
pub const PER_AGENT: usize = 4;
/// How often a browser still running is said again under its own id. The hub keeps no view of browsers, so a window opened after one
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

/// ADR-0196 D3: gives a browser that chose its own DevTools port (`--remote-debugging-port=0`) the one port its own process listens on,
/// from `listening`; a process that listens on none or on several gets none (never a guess).
pub fn fill_chosen_ports(found: &mut [Found], listening: &[agora_platform::Listener]) {
    for f in found
        .iter_mut()
        .filter(|f| f.root.auto_port && f.root.devtools_port == 0)
    {
        let mut mine = listening.iter().filter(|l| l.pid == f.pid).map(|l| l.port);
        if let (Some(port), None) = (mine.next(), mine.next()) {
            f.root.devtools_port = port;
        }
    }
}

/// Rounds the node asks for one browser's chosen port before it stops: a process that listens on several ports, or none, never
/// resolves, and the scan reads its descriptors each time (about a minute at [`EVERY`]).
pub const PORT_ASKS: u32 = 12;

/// How many rounds each browser process has been asked about for its chosen port.
#[derive(Debug, Default)]
pub struct PortAsks {
    tries: HashMap<u32, u32>,
}

impl PortAsks {
    /// The processes of `wanted` still worth asking about this round (each [`PORT_ASKS`] times at most), counting the ask; a process no
    /// longer wanted (it has its port, or ended) is forgotten, so a pid the system reuses starts again.
    pub fn pids(&mut self, wanted: &[u32]) -> Vec<u32> {
        self.tries.retain(|pid, _| wanted.contains(pid));
        wanted
            .iter()
            .copied()
            .filter(|pid| {
                let n = self.tries.entry(*pid).or_default();
                *n += 1;
                *n <= PORT_ASKS
            })
            .collect()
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
    pub fn round(&mut self, mut found: Vec<Found>, now: Instant) -> Changes {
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
                Some(t) if t.root == f.root && now.duration_since(t.said) < RENEW => {}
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

    #[test]
    fn a_browser_that_never_resolves_is_asked_a_bounded_number_of_times() {
        let mut asks = PortAsks::default();
        for _ in 0..PORT_ASKS {
            assert_eq!(asks.pids(&[10, 11]), [10, 11]);
        }
        assert_eq!(asks.pids(&[10, 11]), [] as [u32; 0], "stopped asking");
        // One that resolved (no longer wanted) is forgotten, so a reused pid is asked again; another is not cut short.
        assert_eq!(asks.pids(&[]), [] as [u32; 0]);
        assert_eq!(asks.pids(&[11, 12]), [11, 12]);
    }

    #[test]
    fn a_chosen_port_is_the_one_port_the_browser_listens_on() {
        use agora_platform::Listener;
        let chosen = |pid| {
            let mut f = found(1, pid, 1);
            f.root.auto_port = true;
            f
        };
        let mut all = vec![chosen(10), chosen(11), chosen(12), found(1, 13, 1)];
        let listening = [
            Listener {
                pid: 10,
                port: 41000,
                socket: 0,
            },
            Listener {
                pid: 11,
                port: 41001,
                socket: 0,
            },
            Listener {
                pid: 11,
                port: 41002,
                socket: 0,
            },
            Listener {
                pid: 13,
                port: 41003,
                socket: 0,
            },
        ];
        fill_chosen_ports(&mut all, &listening);
        let ports: Vec<u16> = all.iter().map(|f| f.root.devtools_port).collect();
        // 10: its one port; 11: two ports, none; 12: none; 13: asked no port (it did not choose one).
        assert_eq!(ports, [41000, 0, 0, 0]);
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
        let c = b.round(vec![found(1, 100, 5)], t0());
        assert_eq!(c.seen.len(), 1);
        assert_eq!(c.seen[0].browser_id, "b-1");
        assert!(c.gone.is_empty());
        assert_eq!(b.round(vec![found(1, 100, 5)], t0()), Changes::default());
        let c = b.round(vec![], t0());
        assert_eq!(c.gone, [(a(1), "b-1".to_string())]);
        // The next one is a new browser, with a new id.
        assert_eq!(
            b.round(vec![found(1, 101, 9)], t0()).seen[0].browser_id,
            "b-2"
        );
    }

    #[test]
    fn a_browser_still_running_is_said_again_under_its_id_after_the_renew_time() {
        let mut b = Browsers::default();
        b.round(vec![found(1, 100, 5)], t0());
        let soon = t0() + RENEW - Duration::from_secs(1);
        assert_eq!(b.round(vec![found(1, 100, 5)], soon), Changes::default());
        let later = t0() + RENEW;
        let c = b.round(vec![found(1, 100, 5)], later);
        assert_eq!(c.seen.len(), 1);
        assert_eq!(c.seen[0].browser_id, "b-1");
        // The renewal restarts the wait.
        assert_eq!(
            b.round(vec![found(1, 100, 5)], later + Duration::from_secs(5)),
            Changes::default()
        );
    }

    #[test]
    fn a_pid_the_system_gave_to_another_program_is_a_new_browser() {
        let mut b = Browsers::default();
        b.round(vec![found(1, 100, 5)], t0());
        let c = b.round(vec![found(1, 100, 77)], t0());
        assert_eq!(c.gone.len(), 1);
        assert_eq!(c.seen.len(), 1);
        assert_eq!(c.seen[0].browser_id, "b-2");
    }

    #[test]
    fn a_devtools_port_that_appears_later_is_said_again_under_the_same_id() {
        let mut b = Browsers::default();
        b.round(vec![found(1, 100, 5)], t0());
        let mut f = found(1, 100, 5);
        f.root = root(9222);
        let c = b.round(vec![f], t0());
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
        let c = b.round(all.clone(), t0());
        assert_eq!(c.seen.len(), PER_AGENT);
        assert!(c.seen.iter().all(|s| s.agent == a(1)));
        // Another agent has its own four.
        let mut more = all;
        more.extend((0..2).map(|i| found(2, 200 + i, 1)));
        assert_eq!(b.round(more, t0()).seen.len(), 2);
    }

    #[test]
    fn a_lookup_finds_the_process_a_browser_was_said_as() {
        let mut b = Browsers::default();
        b.round(vec![found(1, 100, 5)], t0());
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
        assert_eq!(end(me, pid, started), Ok(()));
        assert!(child.wait().is_ok());
        // It is gone now.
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
