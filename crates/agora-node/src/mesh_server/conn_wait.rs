//! t-17716: what a new connection on an agent's mesh socket waits for before its first line is answered. It may wait without end (for
//! the supervisor, for its agent's process) and its client hears nothing meanwhile; the node's log then names what it waits for.

use super::*;

/// How long one wait may last before the log says so.
#[cfg(not(test))]
const SAID_AFTER: Duration = Duration::from_secs(5);
#[cfg(test)]
const SAID_AFTER: Duration = Duration::from_millis(400);

/// The longest pause between two looks at a taken lock ([`ConnWait::for_locks`]).
const LOCK_LOOK: Duration = Duration::from_millis(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum WaitsFor {
    /// The supervisor's lock is taken.
    Supervisor,
    /// Its agent has no process just now, or the caller is not one the agent's start named.
    Process,
    /// The mesh's lock is taken.
    Mesh,
    /// The lock of this machine's boards is taken.
    Boards,
}

impl WaitsFor {
    fn as_str(self) -> &'static str {
        match self {
            Self::Supervisor => "supervisor",
            Self::Process => "agent_process",
            Self::Mesh => "mesh",
            Self::Boards => "boards",
        }
    }
}

/// One connection's waits. At most one line in the log for each connection, whatever it waits for and however long.
pub(super) struct ConnWait {
    since: Instant,
    said: bool,
}

impl Default for ConnWait {
    fn default() -> Self {
        Self {
            since: Instant::now(),
            said: false,
        }
    }
}

impl ConnWait {
    /// A wait starts here: what went before it (a client that took its time to write) does not count.
    pub(super) fn begin(&mut self) {
        self.since = Instant::now();
    }

    /// `agent`'s connection still waits for `what`. The line holds the agent's id and that word, nothing the client wrote.
    pub(super) fn still(&mut self, agent: &AgentId, what: WaitsFor) {
        if self.said || self.since.elapsed() < SAID_AFTER {
            return;
        }
        self.said = true;
        crate::log_line!(
            "mesh connection of {}: no answer yet, waits_for={} waited_ms={}",
            agent.as_str(),
            what.as_str(),
            self.since.elapsed().as_millis()
        );
        #[cfg(test)]
        tests::SAID
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((agent.as_str().to_owned(), what));
    }

    /// Looks at the two locks the first line is served under, so that one held long is named. It takes neither: the line then takes them
    /// as every line does. Two free locks cost two looks; once the line in the log is written (or `stop`) it waits here no more.
    pub(super) fn for_locks(
        &mut self,
        agent: &AgentId,
        mesh: &Mutex<Mesh>,
        boards: &Mutex<Option<local_board::LocalBoards>>,
        stop: &AtomicBool,
    ) {
        self.for_lock(agent, mesh, WaitsFor::Mesh, stop);
        self.for_lock(agent, boards, WaitsFor::Boards, stop);
    }

    fn for_lock<T>(&mut self, agent: &AgentId, lock: &Mutex<T>, what: WaitsFor, stop: &AtomicBool) {
        self.begin();
        let mut pause = Duration::from_millis(1);
        while !self.said
            && !stop.load(Ordering::Acquire)
            && matches!(lock.try_lock(), Err(std::sync::TryLockError::WouldBlock))
        {
            self.still(agent, what);
            std::thread::sleep(pause);
            pause = (pause * 2).min(LOCK_LOOK);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// Every line written, with its agent: each test has an agent of its own.
    pub(super) static SAID: Mutex<Vec<(String, WaitsFor)>> = Mutex::new(Vec::new());

    fn said(agent: &str) -> Vec<WaitsFor> {
        let all = SAID.lock().unwrap();
        all.iter()
            .filter(|(a, _)| a == agent)
            .map(|(_, w)| *w)
            .collect()
    }

    /// The node behind the socket: whether its supervisor is busy, and whether the agent's process is there.
    #[derive(Default)]
    struct Node {
        busy: AtomicBool,
        gone: AtomicBool,
    }

    impl TakeNextGate for Node {
        fn run(&self, _: &AgentId) -> Result<[u8; 16], &'static str> {
            if self.busy.load(Ordering::Acquire) {
                return Err("supervisor_busy");
            }
            Ok([7; 16])
        }
    }

    impl StateReports for Node {
        fn report(
            &self,
            _: &AgentId,
            _: Option<u32>,
            _: &str,
            _: &str,
            _: u64,
            _: Option<&str>,
        ) -> Result<(), &'static str> {
            Err("disabled")
        }
        fn door(&self, _: &AgentId, _: Option<u32>) -> Door {
            if self.busy.load(Ordering::Acquire) {
                Door::Busy
            } else if self.gone.load(Ordering::Acquire) {
                Door::Wait
            } else {
                Door::Judged(true)
            }
        }
    }

    struct There {
        dir: PathBuf,
        server: MeshServer,
        node: Arc<Node>,
        sock: PathBuf,
    }

    /// `agent`'s endpoint; `gate`: the node names runs too, so a connection asks the supervisor before its first line is read.
    fn there(agent: &str, gate: bool) -> There {
        let dir = std::env::temp_dir().join(format!("cw-{agent}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let server = MeshServer::new(&dir, Limits::default()).unwrap();
        let node = Arc::new(Node::default());
        if gate {
            server.set_take_next_gate(Arc::clone(&node) as Arc<dyn TakeNextGate>);
        }
        server.set_state_reports(Arc::clone(&node) as Arc<dyn StateReports>);
        let sock = server
            .register(AgentInfo {
                id: AgentId::new(agent),
                node: "n".into(),
                project: "p".into(),
                kind: "fixture".into(),
                label: "a".into(),
                worktree: String::new(),
                state: "idle".into(),
            })
            .unwrap();
        There {
            dir,
            server,
            node,
            sock,
        }
    }

    /// Connects, says `initialize` while the node holds it up, lets go once the log named the wait and some more time passed, and gives back what
    /// the log said when the answer came.
    fn first_line(t: There, agent: &str, let_go: impl FnOnce(&There)) -> Vec<WaitsFor> {
        let mut w = agora_platform::local_connect(&t.sock).unwrap();
        w.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        w.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{}}\n")
            .unwrap();
        let until = Instant::now() + Duration::from_secs(20);
        while said(agent).is_empty() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
        // Long enough for a second line, were there one.
        std::thread::sleep(SAID_AFTER * 2);
        let_go(&t);
        let mut line = String::new();
        BufReader::new(w).read_line(&mut line).unwrap();
        let v: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(v["id"], 1, "answered once let go: {line}");
        let said = said(agent);
        drop(t.server);
        let _ = std::fs::remove_dir_all(t.dir);
        said
    }

    #[test]
    fn a_busy_supervisor_is_named_once_though_both_looks_wait_for_it() {
        if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
            return;
        }
        for (agent, gate) in [("cw-run", true), ("cw-door", false)] {
            let t = there(agent, gate);
            t.node.busy.store(true, Ordering::Release);
            let said = first_line(t, agent, |t| t.node.busy.store(false, Ordering::Release));
            assert_eq!(said, [WaitsFor::Supervisor], "{agent}");
        }
    }

    #[test]
    fn an_agent_with_no_process_is_named() {
        if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
            return;
        }
        let t = there("cw-gone", true);
        t.node.gone.store(true, Ordering::Release);
        let said = first_line(t, "cw-gone", |t| {
            t.node.gone.store(false, Ordering::Release);
        });
        assert_eq!(said, [WaitsFor::Process]);
    }

    #[test]
    fn a_taken_mesh_or_board_lock_is_named() {
        if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
            return;
        }
        let t = there("cw-mesh", true);
        let mesh = Arc::clone(&t.server.mesh);
        let held = mesh.lock().unwrap();
        assert_eq!(first_line(t, "cw-mesh", |_| drop(held)), [WaitsFor::Mesh]);
        let t = there("cw-boards", true);
        let boards = Arc::clone(&t.server.local_boards);
        let held = boards.lock().unwrap();
        assert_eq!(
            first_line(t, "cw-boards", |_| drop(held)),
            [WaitsFor::Boards]
        );
    }

    #[test]
    fn a_connection_that_does_not_wait_says_nothing_however_late_its_client_writes() {
        if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
            return;
        }
        let t = there("cw-idle", true);
        let mut w = agora_platform::local_connect(&t.sock).unwrap();
        w.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        std::thread::sleep(SAID_AFTER * 2);
        w.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{}}\n")
            .unwrap();
        let mut line = String::new();
        BufReader::new(w).read_line(&mut line).unwrap();
        assert!(line.contains("\"id\":1"), "{line}");
        assert_eq!(said("cw-idle"), []);
        drop(t.server);
        let _ = std::fs::remove_dir_all(t.dir);
    }
}
