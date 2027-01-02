//! `agora hold`: the terminal holder (ADR-0079), the process that owns the agents' terminals so they outlive their node.
//!
//! The holder never decides anything. It starts, resizes, signals and stops an agent only when its node asks, keeps the terminals,
//! reads them into a bounded buffer while no node is attached, and keeps the exit status and unread output of agents that ended with
//! no node there until a node takes them. It serves one node at a time, and only the process that holds this home's node lock, by
//! pid and start time (ADR-0062 item 8). The link is `agora_node::holder_link`; `docs/specs/holder-link.md` describes it.
//!
//! One thread serves the node and starts every agent (a thread of its own per pipe agent only reads its output and writes its input,
//! ADR-0093; none of them decides anything), so the process that starts each agent lives as long as the holder (on Linux the agent's first process
//! gets `SIGHUP` when it ends, which the kernel ties to the thread that forked). The node starts it and starts its agents through it
//! (W2 step 2, `agora_node::holder`). It writes `run/hold.pid` (its pid, start time and how many agents run), which `agora down` and
//! `agora status` read, and on `SIGTERM` (`agora down --agents`) it ends its agents and itself.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use agora_i18n::key;
use agora_node::holder_link::{
    agent_id_fits, holder_proof, key_path, proof_asked, read_frame, read_frame_beside, socket_in,
    write_frame, AgentInfo, AgentState, KeptStart, PipeData, Refusal, Reply, ReportToken, Request,
    StartPipeRequest, StartRequest, StepMode, TerminalInfo, VtPart, LINK_VERSION,
    LINK_VERSION_PASS, LINK_VERSION_PIPES, LINK_VERSION_TERMINAL_AGENT, LINK_VERSION_TOKEN,
    LINK_VERSION_VT, MAX_FRAME, MAX_HELD_AGENTS, PROOF_KEY_LEN, WRITE_SLICE,
};
pub(crate) use agora_node::holder_note::read_identity;
use agora_node::holder_note::{info_path, Place};
use agora_platform::{
    ExitStatus, HeldBuffer, HeldProcess, HeldSignal, HeldTerminal, LineWriter, LocalListener,
    LocalStream, PassedFd, Peer, PipeLines, ProcessWatch, PtyConfig, QueueError, TerminalHandle,
    TerminalReader,
};

use crate::frontdoor::{read_lock, Role};
use crate::{home, Opts, Say};

/// How often the holder looks for a node's end, an ended agent and a new connection.
const TICK: Duration = Duration::from_millis(50);

/// The same while a node is connected and nothing is under way ([`Holder::look_every`]). A request and the node's end wake the holder at
/// once, as they come on the link it waits at; an agent that ended, a stop and a new connection are seen at the next look.
const REST: Duration = Duration::from_millis(250);

/// How long a peer that passed the pid check may take to begin its hello. One that begins a frame and stalls holds the holder for up
/// to [`FRAME_TIMEOUT`] (5 s); only the process that holds the node lock can be that peer.
const HELLO_WAIT: Duration = Duration::from_secs(1);

/// Connections taken in one pass. The node is served first in every pass, so a flood of connections (each is checked and closed at
/// once) slows the node by at most this many checks and can never starve it, a reap or a watch.
const MAX_ACCEPTS: usize = 16;

/// M2.6: the frame that carries a terminal inside it in place of `reply`: `StartedRef` for `Started`, `TerminalRef` for `Terminal`.
/// `None` for any other reply, which never carries a terminal.
fn with_terminal(reply: &Reply, terminal: &[u8]) -> Option<Reply> {
    match reply {
        Reply::Started { agent, pid } => Some(Reply::StartedRef {
            agent: agent.clone(),
            pid: *pid,
            terminal: terminal.to_vec(),
        }),
        Reply::Terminal(info) => Some(Reply::TerminalRef {
            info: info.clone(),
            terminal: terminal.to_vec(),
        }),
        _ => None,
    }
}

/// `agora hold link-version`: the newest link version this program speaks (t-15499).
pub(crate) const LINK_VERSION_ARG: &str = "link-version";

/// `agora hold`.
pub(crate) fn hold(say: &Say, opts: &Opts) -> ExitCode {
    hold_in(say, opts, Place::First)
}

/// `agora hold second`: a holder beside one from an earlier version (ADR-0079 Amendment B).
pub(crate) fn hold_second(say: &Say, opts: &Opts) -> ExitCode {
    hold_in(say, opts, Place::Second)
}

fn hold_in(say: &Say, opts: &Opts, place: Place) -> ExitCode {
    // First of all: what the starter handed this process (its pipes, its logs) is nobody's business here, and an agent must never get it.
    agora_platform::close_inherited_descriptors();
    crate::raise_open_files("hold");
    let home = opts.home.clone().unwrap_or_else(home);
    // Its own session: not ended with the terminal or the process group that started it (decision 2). A process that leads a group
    // cannot, and a holder left in its starter's session would end with it: it refuses to start (the starter must detach it).
    if let Err(e) = agora_platform::start_new_session() {
        say.err(key!("hold-failed"), &[("message", e.to_string().into())]);
        return ExitCode::from(1);
    }
    // `agora down --agents` asks it to end by `SIGTERM`: its agents end first (a holder killed outright would leave them the kernel's
    // hangup only). Not being able to catch it is not a reason not to hold anything.
    let _ = agora_platform::catch_stop_requests();
    let lock = Role::Node.lock(&home);
    let admit: Admit = Box::new(move |peer| admit_by_lock(&lock, peer));
    match Holder::open_in(&home, place, admit).map(Holder::run) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            say.err(key!("hold-failed"), &[("message", e.to_string().into())]);
            ExitCode::from(1)
        }
    }
}

/// Whether `peer` is the node holding the role lock now. Returns the peer's start time.
///
/// The lock names the process that holds the role: a supervisor, which runs the node as its child (ADR-0062 item 8), or the front door
/// for the moment it hands the lock to the supervisor it starts; `agora node run` never takes it (only a test writes its own pid there).
/// So a peer is admitted when it is that process (its pid and its start time, read now, are the lock's: a pid another process got after
/// the node ended is not admitted) or its direct child, an `agora` process, while the lock holder is alive (the supervisor's node).
pub(crate) fn admit_by_lock(lock: &Path, peer: &Peer) -> Option<u64> {
    if !peer.same_user {
        return None;
    }
    let l = read_lock(lock)?;
    let start = agora_platform::process_start_time(peer.pid)?;
    if l.pid == peer.pid {
        return (l.start == start).then_some(start);
    }
    // The supervisor's one child is the node, an `agora` process. The name is the process's own to set, so it is not what makes this
    // safe: a supervisor starts nothing but its node, and an agent (a confined one too) is the node's or the holder's child, never a
    // direct child of the lock holder. The name only keeps a lock a test holds from admitting whatever it started.
    // The parent is read from the peer's own entry, never by listing the lock holder's children: that lists every process of the machine,
    // and a same-user process that connects over and over made the holder pay it for each connection (a node's request waited behind
    // sixteen of them each tick).
    let child = l.alive()
        && agora_platform::descends_from(peer.pid, l.pid, 1)
        && agora_platform::process_name(peer.pid)
            .is_ok_and(|n| n.to_lowercase().starts_with("agora"));
    child.then_some(start)
}

/// ADR-0079 W2 step 2: where this node's holder lives and how to start it, or `None` when it must not use one: no holder on this
/// system, or this process is not the one the role lock admits (its pid, or a child of the supervisor that holds the lock), in which
/// case a holder it started would refuse it and idle. The node then runs its agents itself, as before.
pub(crate) fn setup_for_node(home: &Path) -> Option<agora_node::holder::HolderSetup> {
    if !agora_platform::HOLDER_BUILT {
        return None;
    }
    let me = Peer {
        pid: std::process::id(),
        same_user: true,
    };
    admit_by_lock(&Role::Node.lock(home), &me)?;
    Some(agora_node::holder::HolderSetup {
        home: home.to_path_buf(),
        exe: agora_platform::own_program().ok()?,
    })
}

/// The running holder in `place` of `home` and how many agents it keeps running; `None` when there is none (the file is stale, or
/// missing).
pub(crate) fn read_info(home: &Path, place: Place) -> Option<(u32, usize)> {
    read_identity(home, place).map(|(pid, _, agents)| (pid, agents))
}

/// Decides, from the kernel's record of who connected, whether a peer may use the holder: the verified start time, or `None`.
pub(crate) type Admit = Box<dyn Fn(&Peer) -> Option<u64>>;

struct Agent {
    id: String,
    term: HeldTerminal,
    /// Reading the terminal into `held`: only while no node is attached.
    reader: Option<TerminalReader>,
    /// Output read and not yet taken (a running agent's is taken at attach; an ended agent's stays until released).
    held: HeldBuffer,
    snapshot: Option<VtPart>,
    exit: Option<ExitStatus>,
    /// The terminal ended: every process closed its side, and nothing more can be read.
    eof: bool,
    /// When the node asked to end it (`Stop`): an ending agent that is still not reaped a moment later has nobody reading its terminal.
    ending: Option<Instant>,
    /// ADR-0118 Amendment E: the report token the node gave for this process (`RunToken`), in memory only, until the process ends, a
    /// `Stop` or `Release` names it, or the agent is forgotten (its bytes are overwritten as it is dropped).
    token: Option<ReportToken>,
}

/// ADR-0160 Amendment A (t-6584 step 2): a confined start the holder ran (`StartStep`) that the node has not checked yet. It is in no
/// `List` or `Attach`; `Keep` makes it a held agent, and a `Stop`, a `Release`, the link closing or its own end forgets it.
struct Starting {
    id: String,
    /// The step's process, which becomes the agent once the step `exec`s it.
    child: std::process::Child,
    terminal: bool,
    /// Pipes mode: the holder's ends of the agent's stdin, stdout and stderr (a terminal's master comes with `Keep`).
    pipes: Vec<TerminalHandle>,
}

/// ADR-0160 Amendment D (t-11636 slice 3, Windows): a kept start the holder made (`StartKept`) and answered `SpawnedKept`, its agent
/// still suspended in its kept job until the node's `Keep`. Like a [`Starting`] it is in no `List` or `Attach`, counts toward the
/// holder's room and its id, and is ended (its job ended) by a `Stop`, a `Release`, the link closing or [`KEPT_START_TIMEOUT`]. Once
/// kept it is an ordinary held agent, which a closed link leaves running: that is what the amendment is for.
struct KeptStarting {
    id: String,
    start: agora_platform::SuspendedStart,
    /// When `SpawnedKept` went out.
    since: Instant,
}

/// Amendment C decision 3: how long a kept start waits for the node's `Keep` before the holder ends it with its job. The amendment says
/// only "a short timeout"; the node's check is local and quick, so this is generous. A `Keep` is served on the holder's one thread, so
/// a tick never ends a start whose `Keep` is being served.
const KEPT_START_TIMEOUT: Duration = Duration::from_secs(30);

/// How long an ending agent gets to leave by itself before the holder reads its terminal for it.
const ENDING_GRACE: Duration = Duration::from_millis(200);

impl Agent {
    /// Whether the holder must read this agent's terminal so that it can exit: it is being ended, has not been reaped for
    /// [`ENDING_GRACE`] (a node that reads its terminal would have let it go), no reader of ours runs, and no live node may read it
    /// (`node_may_read`: a node whose link dropped still holds its copy). macOS keeps a process that exits with unread terminal
    /// output in the exiting state until that output is read (at the last close of the terminal's program side, by the XNU source, for
    /// 0.6 s only: then the output is discarded; `docs/specs/holder-link.md` decision 5).
    fn must_drain_to_end(&self, now: Instant, node_may_read: bool) -> bool {
        !node_may_read
            && self.exit.is_none()
            && !self.eof
            && self.reader.is_none()
            && self
                .ending
                .is_some_and(|t| now.saturating_duration_since(t) >= ENDING_GRACE)
    }

    /// Reads what waits in the terminal into the buffer, when [`Self::must_drain_to_end`]; `true` when it did.
    fn drain_to_end(&mut self, now: Instant, node_may_read: bool) -> bool {
        if !self.must_drain_to_end(now, node_may_read) {
            return false;
        }
        self.eof = self.term.drain(&mut self.held).unwrap_or(true);
        true
    }

    fn state(&self) -> AgentState {
        match self.exit {
            None => AgentState::Running,
            Some(s) => AgentState::Exited {
                code: s.code,
                signal: s.signal,
            },
        }
    }

    fn info(&self) -> AgentInfo {
        AgentInfo {
            agent: self.id.clone(),
            pid: self.term.pid(),
            state: self.state(),
        }
    }

    /// Ends the read (waiting for it, so no byte is in flight) and keeps what it read.
    fn end_read(&mut self) {
        if let Some(r) = self.reader.take() {
            let c = r.end();
            self.eof |= c.ended;
            self.held.append(c.buffer);
        }
    }
}

/// ADR-0093: a structured agent on a pair of pipes. The holder never reads what it writes beyond cutting it into lines (its output is
/// read by a thread of its own into a bounded buffer, whether or not a node is there), and never parses a line: they are ACP's or an
/// adapter's own JSON-RPC, the node's to understand.
struct PipeAgent {
    id: String,
    proc: HeldProcess,
    lines: PipeLines,
    /// `None` once its input could not be taken or closed.
    input: Option<LineWriter>,
    exit: Option<ExitStatus>,
}

impl PipeAgent {
    fn state(&self) -> AgentState {
        match self.exit {
            None => AgentState::Running,
            Some(s) => AgentState::Exited {
                code: s.code,
                signal: s.signal,
            },
        }
    }

    fn info(&self) -> AgentInfo {
        AgentInfo {
            agent: self.id.clone(),
            pid: self.proc.pid(),
            state: self.state(),
        }
    }
}

struct Node {
    stream: LocalStream,
    /// The link version this node speaks (ADR-0093: version 2 may use pipe agents; a node of version 1 is never sent them).
    version: u16,
    watch: ProcessWatch,
    attached: bool,
    /// ADR-0118 Amendment E: the terminal agents this link started and the holder keeps (agent and pid): only for one of them is a
    /// `RunToken` taken, so no link plants a token for a run another link started.
    made: Vec<(String, u32)>,
}

pub(crate) struct Holder {
    listener: LocalListener,
    admit: Admit,
    agents: Vec<Agent>,
    /// ADR-0160 Amendment A: confined starts the node has not kept yet.
    starting: Vec<Starting>,
    /// ADR-0160 Amendment D: kept starts (Windows) the node has not kept yet.
    kept: Vec<KeptStarting>,
    /// ADR-0093: the structured agents.
    pipes: Vec<PipeAgent>,
    node: Option<Node>,
    /// The nodes whose links dropped while their processes run: each still holds its copies of the terminals and reads them itself, so
    /// the holder reads none until every one of those processes has ended (a read of a terminal two processes read blocks, and ending
    /// it would never return). `docs/specs/holder-link.md`.
    departed: Vec<ProcessWatch>,
    /// An agent was ever started: a holder that never had one waits for its first, while a node is there ([`ALONE_END`]).
    had_agents: bool,
    /// When this holder, which never had an agent, last had a node; and how long it stays without one ([`ALONE_END`]; less in tests).
    alone_since: Instant,
    alone_end: Duration,
    pid: u32,
    start: u64,
    /// The home, for `run/hold.pid`, and the count it last said.
    home: PathBuf,
    /// Which of the home's two places this holder has (ADR-0079 Amendment B).
    place: Place,
    published: Option<usize>,
    /// The most agents it keeps (#983): [`MAX_HELD_AGENTS`], as many as one `List` reply can name; lower only in tests.
    capacity: usize,
    /// Test hook: the step after the spawn of every start fails (the terminal cannot be handed over, the pipes cannot be wired).
    #[cfg(test)]
    fail_after_spawn: bool,
    /// ADR-0137: the key this holder proves it holds; also in `run/hold.key`, where only this user's unconfined processes can read it.
    key: [u8; PROOF_KEY_LEN],
}

/// F518965: how long a new holder waits for its socket. A process forked from a holder that just ended keeps that holder's lock on it
/// until it runs its own program (a moment); a holder that serves keeps it for good.
const LISTEN_WAIT: Duration = Duration::from_secs(1);

/// F518966: how long a holder that never had an agent stays with no node. The node that started it connects within its few seconds, or
/// ends it; one whose node went meanwhile (`agora down` at that moment) would stay for good, and nobody would name it.
const ALONE_END: Duration = Duration::from_secs(60);

fn listen(socket: &Path) -> std::io::Result<LocalListener> {
    let until = Instant::now() + LISTEN_WAIT;
    loop {
        match agora_platform::local_listen(socket) {
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse && Instant::now() < until => {
                std::thread::sleep(Duration::from_millis(10));
            }
            other => return other,
        }
    }
}

impl Holder {
    #[cfg(test)]
    pub(crate) fn open(home: &Path, admit: Admit) -> std::io::Result<Self> {
        Self::open_in(home, Place::First, admit)
    }

    /// Makes the home's `run` folder (owner-only) and listens on its socket.
    pub(crate) fn open_in(home: &Path, place: Place, admit: Admit) -> std::io::Result<Self> {
        let socket: PathBuf = socket_in(home, place);
        for dir in [Place::First.dir(home), place.dir(home)] {
            agora_platform::ensure_private_dir(&dir)?;
        }
        let listener = listen(&socket)?;
        listener.set_nonblocking(true)?;
        // ADR-0137: the key only once the endpoint is this holder's, so a second holder of the home, which fails to listen, never
        // replaces the key of the one that serves. A node that connects meanwhile waits for its answer, which comes after this. Made
        // anew by every holder (one left by an earlier holder is replaced), owner-only in the owner-only folder.
        let mut key = [0u8; PROOF_KEY_LEN];
        getrandom::getrandom(&mut key).map_err(std::io::Error::other)?;
        agora_platform::write_private(&key_path(&socket), &key)?;
        let pid = std::process::id();
        let start = agora_platform::process_start_time(pid).unwrap_or(0);
        Ok(Self {
            listener,
            admit,
            agents: Vec::new(),
            starting: Vec::new(),
            kept: Vec::new(),
            pipes: Vec::new(),
            node: None,
            departed: Vec::new(),
            had_agents: false,
            alone_since: Instant::now(),
            alone_end: ALONE_END,
            pid,
            start,
            home: home.to_path_buf(),
            place,
            published: None,
            capacity: MAX_HELD_AGENTS,
            #[cfg(test)]
            fail_after_spawn: false,
            key,
        })
    }

    /// Serves until nothing is left to keep: a holder that held agents and has none left, after a node took the last.
    pub(crate) fn run(mut self) {
        while self.tick() {}
        let _ = std::fs::remove_file(info_path(&self.home, self.place));
        let _ = std::fs::remove_file(key_path(&socket_in(&self.home, self.place)));
    }

    /// Says (in `run/hold.pid`) how many agents run, when that changed. A failed write is only a stale count.
    fn publish(&mut self) {
        let running = self.agents.iter().filter(|a| a.exit.is_none()).count()
            + self.pipes.iter().filter(|a| a.exit.is_none()).count();
        if self.published != Some(running) {
            let text = format!("{} {} {running}\n", self.pid, self.start);
            if agora_platform::write_private(&info_path(&self.home, self.place), text.as_bytes())
                .is_ok()
            {
                self.published = Some(running);
            }
        }
    }

    /// `SIGTERM` (`agora down --agents`): every agent's group is asked to end, and killed when it has not within a few seconds.
    fn end_agents(&mut self) {
        for mut s in std::mem::take(&mut self.starting) {
            agora_platform::end_started_step(&mut s.child);
        }
        // Unkept starts never ran: ended with their jobs.
        self.kept.clear();
        for a in &mut self.agents {
            let _ = a.term.signal(HeldSignal::Terminate);
            // F517804: so that `reap` reads a terminal nobody else reads; macOS does not let the agent go before.
            a.ending.get_or_insert_with(Instant::now);
        }
        for a in &self.pipes {
            let _ = a.proc.signal(HeldSignal::Terminate);
        }
        let end = Instant::now() + Duration::from_secs(3);
        while Instant::now() < end {
            self.reap();
            if self.agents.iter().all(|a| a.exit.is_some())
                && self.pipes.iter().all(|a| a.exit.is_some())
            {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        for a in &self.agents {
            let _ = a.term.signal(HeldSignal::Kill);
        }
        for a in &self.pipes {
            let _ = a.proc.signal(HeldSignal::Kill);
        }
        // What is left is killed and collected as the agents are dropped.
    }

    /// One pass; `false` when the holder is done. The node first, then the bounded rest.
    pub(crate) fn tick(&mut self) -> bool {
        if agora_platform::stop_requested() {
            self.end_agents();
            return false;
        }
        self.reap();
        self.publish();
        if !self.departed.is_empty() {
            self.departed.retain(|w| !w.ended());
            // A node that is connected reads its terminals itself: the readers start when its link drops (`detach`).
            if self.departed.is_empty() && self.node.is_none() {
                self.start_readers();
            }
        }
        let served = self.serve_node();
        if served == Some(true) {
            return false;
        }
        let accepted = self.accept();
        if self.node.is_some() || self.had_agents || accepted > 0 {
            self.alone_since = Instant::now();
        } else if self.alone_since.elapsed() >= self.alone_end {
            return false;
        }
        // Idle (no node, nothing new): wait a tick. A node's read already waited one.
        if served.is_none() && accepted == 0 {
            std::thread::sleep(TICK);
        }
        true
    }

    /// Notes agents that ended, and keeps what an ended agent's terminal still holds. A starting agent (ADR-0160 Amendment A) that
    /// ended by itself (its step refused the plan, or failed before the agent's `exec`) is reaped and forgotten: no zombie is left,
    /// and the node learns why from the step on its own socket.
    fn reap(&mut self) {
        // Only an end that was collected forgets it: on an error it stays, so `Stop`, `Release` or the link closing still ends it.
        self.starting
            .retain_mut(|s| !matches!(s.child.try_wait(), Ok(Some(_))));
        // A kept start the node did not keep in time is ended with its job (dropped).
        self.kept.retain(|k| k.since.elapsed() < KEPT_START_TIMEOUT);
        for a in &mut self.pipes {
            if a.exit.is_none() {
                a.exit = a.proc.try_wait().unwrap_or(None);
                if a.exit.is_some() {
                    // Its input is closed with it: a line written to an ended agent is `Failed`, never queued and lost.
                    a.input = None;
                }
            }
        }
        let now = Instant::now();
        let node_may_read = !self.departed.is_empty();
        for a in &mut self.agents {
            if a.exit.is_none() {
                a.exit = a.term.try_wait().unwrap_or(None);
                if a.exit.is_none() && a.drain_to_end(now, node_may_read) {
                    a.exit = a.term.try_wait().unwrap_or(None);
                }
            }
            if a.exit.is_some() {
                // ADR-0118 Amendment E: an ended run's token is forgotten.
                a.token = None;
            }
            if a.exit.is_some() && !a.eof {
                // Reading goes on until the terminal ends; with a reader that has seen the end, take what it kept.
                if a.reader.as_ref().is_some_and(TerminalReader::ended) {
                    a.end_read();
                }
            }
        }
    }

    /// Takes at most [`MAX_ACCEPTS`] waiting connections; returns how many.
    fn accept(&mut self) -> usize {
        let mut n = 0;
        while n < MAX_ACCEPTS {
            match self.listener.accept() {
                Ok(stream) => {
                    n += 1;
                    self.admit_connection(stream);
                }
                Err(_) => break,
            }
        }
        n
    }

    /// The first rule on a new connection is who it is: before anything is read from it, a peer that is not the node holding the lock
    /// is closed without an answer.
    fn admit_connection(&mut self, mut stream: LocalStream) {
        let Ok(peer) = stream.peer() else { return };
        let Some(start) = (self.admit)(&peer) else {
            return;
        };
        if stream.set_read_timeout(Some(HELLO_WAIT)).is_err() {
            return;
        }
        let Ok(Some((payload, _))) = read_frame(&mut stream, HELLO_WAIT) else {
            return;
        };
        let Ok(Request::Hello { version }) = Request::decode(&payload) else {
            return;
        };
        // ADR-0137: a node of version 3 or later sends its nonce right after `Hello`.
        let nonce = if proof_asked(version) {
            let Ok(Some((payload, _))) = read_frame(&mut stream, HELLO_WAIT) else {
                return;
            };
            let Ok(Request::Challenge { nonce }) = Request::decode(&payload) else {
                return;
            };
            Some(nonce)
        } else {
            None
        };
        // A node already attached keeps its place; one whose process ended has lost it.
        if let Some(n) = &self.node {
            if !n.watch.ended() {
                refuse(&mut stream, Refusal::Busy);
                return;
            }
            self.detach();
        }
        if !speaks(version) {
            refuse(&mut stream, Refusal::VersionMismatch);
            return;
        }
        let Ok(watch) = ProcessWatch::open(peer.pid, start) else {
            return;
        };
        let hello = match nonce {
            Some(nonce) => Reply::HelloOkProof {
                version,
                holder_pid: self.pid,
                holder_start: self.start,
                proof: holder_proof(&self.key, &nonce, self.pid, self.start),
            },
            None => Reply::HelloOk {
                version,
                holder_pid: self.pid,
                holder_start: self.start,
            },
        };
        if write_frame(&mut stream, &hello.encode(), None).is_err()
            || stream.set_read_timeout(Some(TICK)).is_err()
        {
            return;
        }
        if stream.set_write_timeout(Some(WRITE_SLICE)).is_err() {
            return;
        }
        // A node that comes back takes over the terminals from the one before it: the holder reads none for it. One before it whose
        // process still runs stays watched: it may still read them, and the holder reads none until it has ended too.
        self.departed.retain(|w| !w.ended());
        self.node = Some(Node {
            version,
            stream,
            watch,
            attached: false,
            made: Vec::new(),
        });
    }

    /// How long to wait for the connected node's next request before the next look: [`REST`], or [`TICK`] while something may change that
    /// no request tells of: a start the node has not kept, a node that left and may still read the terminals, a terminal agent that was asked
    /// to end (its terminal may have to be read for it; a pipe agent needs nothing), an ended one whose output is still read.
    fn look_every(&self) -> Duration {
        let under_way = !self.starting.is_empty()
            || !self.kept.is_empty()
            || !self.departed.is_empty()
            || self.agents.iter().any(|a| match a.exit {
                None => a.ending.is_some(),
                Some(_) => !a.eof && a.reader.is_some(),
            });
        if under_way {
            TICK
        } else {
            REST
        }
    }

    /// Serves the node's next request. `None` when no node is connected; `Some(true)` when the holder is done.
    fn serve_node(&mut self) -> Option<bool> {
        let wait = self.look_every();
        let node = self.node.as_mut()?;
        if node.watch.ended() {
            self.detach();
            return Some(false);
        }
        // A descriptor beside the frame is taken only by a passing start (ADR-0162 (b)); with any other frame it is closed when the
        // request has been handled. ADR-0160 Amendment A: a confined start takes several, counted in `handle_confined`; every other
        // request keeps the first, as before, and the rest are closed here.
        // `wait` is for a frame to begin. Within one, a receive returns with what came, and never waits past the frame's own time.
        let (payload, beside) = match read_frame_beside(&mut node.stream, wait) {
            Ok(Some(f)) => f,
            Ok(None) => return Some(false),
            Err(_) => {
                self.detach();
                return Some(false);
            }
        };
        // After a rest the last look may be that long ago: the answer is about now. Only then: `REST` means no start was waiting to be
        // kept, and one whose process just ended must still be there for its `Keep`, which makes it an agent that ended with its code.
        if wait == REST {
            self.reap();
        }
        let Ok(request) = Request::decode(&payload) else {
            // A node that sends what this version cannot read is not served.
            self.detach();
            return Some(false);
        };
        if request.confined() {
            return Some(self.handle_confined(request, beside));
        }
        Some(self.handle(request, beside.into_iter().next()))
    }

    /// ADR-0160 Amendment A, link version 7: a confined start (`StartStep`, `StartConfined`) or its `Keep`. Every refusal closes every
    /// descriptor that came (they are dropped with `beside`) and starts nothing, and the link stays usable for the next request.
    /// The starts themselves are steps 2 (Linux) and 7 (macOS) of t-6584: until then this holder answers [`Refusal::NotHere`],
    /// which promises the node that nothing ran.
    fn handle_confined(&mut self, request: Request, beside: Vec<TerminalHandle>) -> bool {
        let (version, attached) = self
            .node
            .as_ref()
            .map_or((0, false), |n| (n.version, n.attached));
        // `StartKept` needs link version 8 (ADR-0160 Amendment D), the others 7.
        if version < request.version_needed() {
            self.refuse(Refusal::BadRequest);
        } else if !attached {
            self.refuse(Refusal::NotAttached);
        } else if request.beside_expected().is_some_and(|n| n != beside.len()) {
            eprintln!(
                "hold: confined start refused (BadRequest): {} descriptors came",
                beside.len()
            );
            self.refuse(Refusal::BadRequest);
        } else {
            match request {
                Request::StartStep { agent, mode, .. } if agora_platform::HOLDER_RUNS_STEP => {
                    self.start_step(agent, mode == StepMode::Terminal, beside);
                    return false;
                }
                Request::StartConfined { start, pass_env }
                    if agora_platform::CONFINED_START_THROUGH_HOLDER
                        && !agora_platform::HOLDER_RUNS_STEP =>
                {
                    self.start_confined(start, pass_env, beside);
                    return false;
                }
                Request::Keep { agent } => {
                    self.keep(agent, beside);
                    return false;
                }
                Request::StartKept { start, token } if agora_platform::HOLDER_KEEPS_START => {
                    self.start_kept(start, token);
                    return false;
                }
                // Another system's start is never done here.
                _ => self.refuse(Refusal::NotHere),
            }
        }
        drop(beside);
        false
    }

    /// ADR-0160 Amendment A (t-6584 step 2, Linux): runs the node's image as `agora start-step` with the step's socket as its standard
    /// input, and keeps the agent starting until the node's `Keep`. Every descriptor is checked before anything runs; nothing is kept
    /// on any refusal. A full holder answers `NotHere` (nothing ran: the node starts the agent itself), a failed start `Failed`.
    fn start_step(&mut self, agent: String, terminal: bool, beside: Vec<TerminalHandle>) {
        // Full first: nothing would run whatever came, so the node is told at once to start the agent itself.
        if !self.has_room() {
            self.log_full("start-step", &agent);
            return self.refuse(Refusal::NotHere);
        }
        if !agora_platform::step_descriptors_fit(terminal, &beside) {
            eprintln!("hold: start-step {agent:?} refused (BadRequest): its descriptors are not what the mode needs");
            return self.refuse(Refusal::BadRequest);
        }
        if self.taken(&agent) {
            return self.refuse(Refusal::AgentExists);
        }
        let mut beside = beside.into_iter();
        let (Some(image), Some(socket)) = (beside.next(), beside.next()) else {
            return self.refuse(Refusal::BadRequest);
        };
        // A terminal's master is the node's: the agent's final one comes with `Keep`, so this copy is closed here.
        let pipes: Vec<TerminalHandle> = if terminal {
            Vec::new()
        } else {
            beside.collect()
        };
        let child = match agora_platform::start_step_from_image(&image, socket) {
            Ok(c) => c,
            Err(e) => {
                eprintln!(
                    "hold: start-step {agent:?} refused (Failed): the step did not start: {e}"
                );
                return self.refuse(Refusal::Failed);
            }
        };
        drop(image);
        let pid = child.id();
        self.starting.push(Starting {
            id: agent.clone(),
            child,
            terminal,
            pipes,
        });
        self.send(&Reply::Spawned { agent, pid }, None);
    }

    /// ADR-0160 Amendment A decision 3 (t-6584 step 7, macOS): runs the node's argv (the Seatbelt profile is in it) in the held folder
    /// on the slave the node made, and keeps the agent starting until the node's `Keep`. The descriptors are checked before anything runs;
    /// nothing is kept on any refusal. A full holder answers `NotHere` (nothing ran: the node starts the agent itself), a failed start
    /// `Failed`. The holder applies only what it applies to every terminal agent: no environment of its own, a session of its own with
    /// the slave as its terminal, the limits; the confinement is the argv's, which the node checks before it reports `Confined`.
    fn start_confined(
        &mut self,
        start: StartRequest,
        pass_env: Option<String>,
        beside: Vec<TerminalHandle>,
    ) {
        // The node's probe of whether this holder runs `StartConfined` at all (an empty agent id and an empty argv, never a start): it is
        // known before the room is looked at, so a full holder that does run the start is not taken for one that does not (which answers
        // every such request `NotHere`). A real start keeps its order: room first, then the checks.
        if start.agent.is_empty() && start.argv.is_empty() {
            return self.refuse(Refusal::BadRequest);
        }
        if !self.has_room() {
            self.log_full("start-confined", &start.agent);
            return self.refuse(Refusal::NotHere);
        }
        if !agent_id_fits(&start.agent) || start.argv.is_empty() || start.cwd.is_some() {
            return self.refuse(Refusal::BadRequest);
        }
        if !agora_platform::confined_descriptors_fit(&beside, pass_env.is_some()) {
            eprintln!(
                "hold: start-confined {:?} refused (BadRequest): its descriptors are not what it needs",
                start.agent
            );
            return self.refuse(Refusal::BadRequest);
        }
        if self.taken(&start.agent) {
            return self.refuse(Refusal::AgentExists);
        }
        let limits = agora_platform::ProcessLimits {
            cpu_seconds: start.cpu_seconds,
            memory_bytes: start.memory_bytes,
        };
        let child = match agora_platform::start_confined_in_holder(
            &start.argv,
            &start.env,
            limits,
            beside,
            pass_env.as_deref(),
        ) {
            Ok(c) => c,
            Err(e) => {
                eprintln!(
                    "{}",
                    start_failure(
                        "start-confined",
                        &start.agent,
                        "the program did not start",
                        &start.argv,
                        None,
                        &e
                    )
                );
                return self.refuse(Refusal::Failed);
            }
        };
        let pid = child.id();
        // A terminal's master is the node's: the agent's final one comes with `Keep`.
        self.starting.push(Starting {
            id: start.agent.clone(),
            child,
            terminal: true,
            pipes: Vec::new(),
        });
        self.send(
            &Reply::Spawned {
                agent: start.agent,
                pid,
            },
            None,
        );
    }

    /// ADR-0160 Amendment A: the node checked a starting agent; the holder keeps it from now on. A terminal agent's final master comes
    /// beside the frame (exactly one, a pseudo-terminal master); a pipe agent's comes with none. Any other descriptor leaves it
    /// starting and is `BadRequest`.
    fn keep(&mut self, agent: String, beside: Vec<TerminalHandle>) {
        if let Some(i) = self.kept.iter().position(|k| k.id == agent) {
            return self.keep_kept(i, beside);
        }
        let Some(i) = self.starting.iter().position(|s| s.id == agent) else {
            return self.refuse(Refusal::UnknownAgent);
        };
        let terminal = self.starting[i].terminal;
        let fits = if terminal {
            beside.len() == 1 && agora_platform::is_pty_master(&beside[0])
        } else {
            beside.is_empty()
        };
        if !fits {
            return self.refuse(Refusal::BadRequest);
        }
        let s = self.starting.swap_remove(i);
        self.had_agents = true;
        if terminal {
            let Some(master) = beside.into_iter().next() else {
                return self.refuse(Refusal::BadRequest);
            };
            let term = match agora_platform::keep_step_terminal(master, s.child) {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("hold: keep {agent:?} refused (Failed): {e}");
                    return self.refuse(Refusal::Failed);
                }
            };
            self.made_here(&agent, term.pid());
            self.agents.push(Agent {
                id: agent,
                term,
                reader: None,
                held: HeldBuffer::default(),
                snapshot: None,
                exit: None,
                eof: false,
                ending: None,
                token: None,
            });
            self.send(&Reply::Ok, None);
            return;
        }
        let mut ends = s.pipes.into_iter();
        let (Some(stdin), Some(stdout), Some(stderr)) = (ends.next(), ends.next(), ends.next())
        else {
            return self.refuse(Refusal::BadRequest);
        };
        let proc = match agora_platform::keep_step_pipes(s.child, stdin, stdout, stderr) {
            Ok(p) => p,
            Err(e) => {
                eprintln!("hold: keep {agent:?} refused (Failed): {e}");
                return self.refuse(Refusal::Failed);
            }
        };
        self.keep_pipe_agent(agent, proc);
    }

    /// A pipe agent the node kept: its output read from now on and its input written, then `Ok`; `Failed` (and the agent ended) when
    /// either cannot start.
    fn keep_pipe_agent(&mut self, agent: String, mut proc: HeldProcess) {
        let lines = PipeLines::default();
        let wired = proc.take_io().and_then(|(stdin, stdout)| {
            lines.spawn_reader(stdout).ok()?;
            LineWriter::spawn(stdin).ok()
        });
        let Some(input) = wired else {
            eprintln!("hold: keep {agent:?} refused (Failed): its output reader or input writer did not start");
            proc.kill_and_reap();
            return self.refuse(Refusal::Failed);
        };
        self.pipes.push(PipeAgent {
            id: agent,
            proc,
            lines,
            input: Some(input),
            exit: None,
        });
        self.send(&Reply::Ok, None);
    }

    /// ADR-0160 Amendment D (t-11636 slice 3, Windows): `StartKept`. In order: the token's kind (decision 6: a value that is not a
    /// primary token of this process closes the link, and nothing it names is closed); then, with the token ours and closed once on
    /// every way out, the id and argv (`BadRequest`), the id free (`AgentExists`), room (`Failed`), a login to pass (`BadRequest`: none
    /// can come beside a frame here). Then the agent is created suspended in a new kept job, its process and job (and terminal) are
    /// duplicated into the node with the least access, and `SpawnedKept` names them. A start that cannot be exported is `Failed`; a
    /// `SpawnedKept` that cannot be written closes the node's copies, ends the start and drops the link.
    fn start_kept(&mut self, start: KeptStart, token: u64) {
        let token = match agora_platform::KeptToken::import(token) {
            Ok(t) => t,
            Err(_) => {
                eprintln!(
                    "hold: start-kept refused (Malformed): its token is not a primary token here"
                );
                self.detach();
                return;
            }
        };
        let (agent, argv, pass) = match &start {
            KeptStart::Terminal { start, pass_env } => {
                (start.agent.clone(), &start.argv, pass_env.is_some())
            }
            KeptStart::Pipes(s) => (s.agent.clone(), &s.argv, false),
        };
        if !agent_id_fits(&agent) || argv.is_empty() || pass {
            return self.refuse(Refusal::BadRequest);
        }
        if self.taken(&agent) {
            return self.refuse(Refusal::AgentExists);
        }
        if !self.has_room() {
            self.log_full("start-kept", &agent);
            return self.refuse(Refusal::Failed);
        }
        let started = match &start {
            KeptStart::Terminal { start, .. } => {
                agora_platform::SuspendedStart::terminal(&pty_config(start, None), token)
            }
            KeptStart::Pipes(s) => {
                let cwd = s.cwd.as_ref().map(PathBuf::from);
                agora_platform::SuspendedStart::pipes(&s.argv, cwd.as_deref(), &s.env, token)
            }
        };
        let started = match started {
            Ok(s) => s,
            Err(e) => {
                eprintln!("hold: start-kept {agent:?} refused (Failed): {e}");
                return self.refuse(Refusal::Failed);
            }
        };
        let sent = match self.node.as_mut() {
            Some(n) => send_spawned_kept(&mut n.stream, &n.watch, &agent, &started),
            None => return,
        };
        match sent {
            Err(e) => {
                eprintln!("hold: start-kept {agent:?} refused (Failed): its handles could not reach the node: {e}");
                drop(started);
                self.refuse(Refusal::Failed);
            }
            // agent-249's point 2: the node's copies were closed (the export's drop), the start ends (its drop), and the link goes.
            Ok(false) => {
                drop(started);
                self.detach();
            }
            Ok(true) => self.kept.push(KeptStarting {
                id: agent,
                start: started,
                since: Instant::now(),
            }),
        }
    }

    /// `Keep` of a kept start: resume, then a held agent, then `Ok` (agent-249's point 3). Nothing comes beside a frame here; a resume
    /// that fails (its thread was not suspended exactly once) ends the start and is `Failed`, and the agent is in no list.
    fn keep_kept(&mut self, i: usize, beside: Vec<TerminalHandle>) {
        if !beside.is_empty() {
            return self.refuse(Refusal::BadRequest);
        }
        let k = self.kept.swap_remove(i);
        let agent = k.id;
        match k.start.resume() {
            Ok(agora_platform::Resumed::Terminal(term)) => {
                self.had_agents = true;
                self.made_here(&agent, term.pid());
                self.agents.push(Agent {
                    id: agent,
                    term,
                    reader: None,
                    held: HeldBuffer::default(),
                    snapshot: None,
                    exit: None,
                    eof: false,
                    ending: None,
                    token: None,
                });
                self.send(&Reply::Ok, None);
            }
            Ok(agora_platform::Resumed::Process(proc)) => {
                self.had_agents = true;
                self.keep_pipe_agent(agent, proc);
            }
            Err(e) => {
                eprintln!("hold: keep {agent:?} refused (Failed): {e}");
                self.refuse(Refusal::Failed);
            }
        }
    }

    /// The node's link is gone. If its process ended too, every terminal is read into its buffer, so no agent blocks on a full
    /// terminal (decision 4). If it runs, it still has its copies of the terminals: it is watched, and the reads start when it ends.
    fn detach(&mut self) {
        let Some(node) = self.node.take() else {
            return;
        };
        // ADR-0160 Amendment A: nothing the node did not check is kept.
        for mut s in std::mem::take(&mut self.starting) {
            agora_platform::end_started_step(&mut s.child);
        }
        // Amendment D: an unkept start ends with its job. A kept one is a held agent by now and runs on (agent-249's point 1).
        self.kept.clear();
        if !node.watch.ended() {
            self.departed.push(node.watch);
        }
        self.departed.retain(|w| !w.ended());
        if self.departed.is_empty() {
            self.start_readers();
        }
    }

    fn start_readers(&mut self) {
        for a in &mut self.agents {
            if a.reader.is_none() && !a.eof {
                a.reader = a.term.start_reader().ok();
            }
        }
    }

    fn send(&mut self, reply: &Reply, terminal: Option<&agora_platform::TerminalHandle>) -> bool {
        let Some(n) = self.node.as_mut() else {
            return false;
        };
        let sent = match terminal {
            // M2.6 (Windows): the terminal goes inside the frame, duplicated into the node this holder admitted and watches. The
            // duplicates are the node's only once the frame went out; a frame that did not go closes them there again.
            Some(t) if agora_platform::TERMINAL_IN_BAND => match t.export_to(&n.watch) {
                // Only `Started` and `Terminal` carry a terminal; for anything else the export is dropped, which closes its duplicates.
                Ok(export) => match with_terminal(reply, export.bytes()) {
                    Some(framed) => {
                        let ok = write_frame(&mut n.stream, &framed.encode(), None).is_ok();
                        if ok {
                            export.delivered();
                        }
                        ok
                    }
                    None => false,
                },
                Err(_) => false,
            },
            _ => write_frame(&mut n.stream, &reply.encode(), terminal).is_ok(),
        };
        if !sent {
            self.detach();
            return false;
        }
        true
    }

    fn refuse(&mut self, code: Refusal) {
        self.send(
            &Reply::Refused {
                code,
                holder_version: LINK_VERSION,
            },
            None,
        );
    }

    /// A start whose program already ran failed at a later step, and the program was ended. Without a login it is `Failed`, and the
    /// node runs the agent itself. With one (ADR-0162 (b)) the program may have read it, and the node's own start would pass what is
    /// left of the pipe: the link is ended instead, which the node takes as a start it cannot settle, so it fails the start and never
    /// passes that login again. Before the spawn every refusal still means nothing touched the pipe.
    fn failed_after_spawn(&mut self, passed: bool) {
        if passed {
            eprintln!("hold: a start with a login failed after its program ran: the link is ended");
            self.detach();
        } else {
            self.refuse(Refusal::Failed);
        }
    }

    /// `step`, the step after a spawn, or its failure in a test that asks for one ([`Holder::fail_after_spawn`]).
    fn after_spawn<T>(&self, step: T) -> std::io::Result<T> {
        #[cfg(test)]
        if self.fail_after_spawn {
            return Err(std::io::Error::other(
                "test: the step after the spawn fails",
            ));
        }
        Ok(step)
    }

    /// Whether one more agent may be kept (#983): every agent it keeps, terminal or pipe, running or ended and not yet released, is an
    /// entry of the one `List` reply, which must fit a frame. A start past it is `Failed`, and the node runs that agent itself.
    fn has_room(&self) -> bool {
        self.agents.len() + self.pipes.len() + self.starting.len() + self.kept.len() < self.capacity
    }

    /// Whether `id` names an agent the holder keeps or is starting.
    fn taken(&self, id: &str) -> bool {
        self.agents.iter().any(|a| a.id == id)
            || self.pipes.iter().any(|p| p.id == id)
            || self.starting.iter().any(|s| s.id == id)
            || self.kept.iter().any(|k| k.id == id)
    }

    /// Ends and forgets the starting agent `id`, if there is one (ADR-0160 Amendment A).
    fn end_starting(&mut self, id: &str) -> bool {
        // Amendment D: an unkept start ends with its job when dropped.
        if let Some(i) = self.kept.iter().position(|k| k.id == id) {
            self.kept.swap_remove(i);
            return true;
        }
        let Some(i) = self.starting.iter().position(|s| s.id == id) else {
            return false;
        };
        let mut s = self.starting.swap_remove(i);
        agora_platform::end_started_step(&mut s.child);
        true
    }

    /// The operational log (stderr: `run/hold.log` when the node started the holder) of a start refused because the holder is full.
    fn log_full(&self, request: &str, agent: &str) {
        eprintln!(
            "hold: {request} {agent:?} refused (Failed): the holder keeps {} agents, its most",
            self.agents.len() + self.pipes.len()
        );
    }

    fn agent(&mut self, id: &str) -> Option<&mut Agent> {
        self.agents.iter_mut().find(|a| a.id == id)
    }

    /// ADR-0118 Amendment E: notes that the attached link started terminal agent `id` as process `pid`, the only run it may give a
    /// report token for. Bounded by the agents the holder keeps: an entry whose agent is gone is dropped first.
    fn made_here(&mut self, id: &str, pid: u32) {
        let agents = &self.agents;
        if let Some(n) = self.node.as_mut() {
            n.made
                .retain(|(a, p)| agents.iter().any(|x| x.id == *a && x.term.pid() == *p));
            n.made.push((id.to_string(), pid));
        }
    }

    /// ADR-0118 Amendment E: keeps the report token of a run this link started, bound to that agent's current process. Refused
    /// (`BadRequest`, nothing kept) below link version 9, for a run another link started, an agent that is not held or has ended, a
    /// pid that is not its process, and a second token for the same process: the first one wins.
    fn run_token(&mut self, agent: &str, pid: u32, token: ReportToken) {
        let made = self.node.as_ref().is_some_and(|n| {
            n.version >= LINK_VERSION_TOKEN && n.made.iter().any(|(a, p)| a == agent && *p == pid)
        });
        let kept = made
            && match self.agent(agent) {
                Some(a) if a.term.pid() == pid && a.exit.is_none() && a.token.is_none() => {
                    // ADR-0118 Amendment E: from the first token on, no core of the holder holds one (Linux; it stays so). Not in this
                    // crate's unit tests, where the holder is the test process itself.
                    #[cfg(not(test))]
                    let _ = agora_platform::forbid_core_dumps();
                    a.token = Some(token);
                    true
                }
                _ => false,
            };
        if kept {
            if let Some(n) = self.node.as_mut() {
                n.made.retain(|(a, p)| !(a == agent && *p == pid));
            }
            self.send(&Reply::Ok, None);
        } else {
            self.refuse(Refusal::BadRequest);
        }
    }

    /// Answers one request; `true` when the holder is done.
    fn handle(&mut self, request: Request, beside: Option<TerminalHandle>) -> bool {
        let attached = self.node.as_ref().is_some_and(|n| n.attached);
        match request {
            Request::Hello { .. } | Request::Challenge { .. } => self.refuse(Refusal::BadRequest),
            // `serve_node` gives these to `handle_confined`; one here is not answered as a start.
            Request::StartStep { .. }
            | Request::StartConfined { .. }
            | Request::Keep { .. }
            | Request::StartKept { .. } => self.refuse(Refusal::BadRequest),
            Request::List => {
                let list = self
                    .agents
                    .iter()
                    .map(Agent::info)
                    .chain(self.pipes.iter().map(PipeAgent::info))
                    .collect();
                self.send(&Reply::Agents(list), None);
            }
            _ if !attached && !matches!(request, Request::Attach) => {
                self.refuse(Refusal::NotAttached);
            }
            Request::Attach if attached => self.refuse(Refusal::BadRequest),
            Request::Attach => return self.attach(),
            Request::SaveVt(part) => {
                if self
                    .node
                    .as_ref()
                    .is_none_or(|n| n.version < LINK_VERSION_VT)
                    || beside.is_some()
                {
                    self.refuse(Refusal::BadRequest);
                } else if let Some(a) = self
                    .agent(&part.agent)
                    .filter(|a| a.term.pid() == part.pid && a.exit.is_none())
                {
                    match VtPart::receive(&mut a.snapshot, part) {
                        Ok(true) => {
                            self.send(&Reply::Ok, None);
                        }
                        Ok(false) => {}
                        Err(_) => self.detach(),
                    }
                } else {
                    // Ignore a disappearing run's prefix. Only the last part expects an answer.
                    if part.offset as usize + part.data.len() == part.total as usize {
                        self.refuse(Refusal::BadRequest);
                    }
                }
            }
            Request::Start(s) => self.start(&s, None, false),
            // ADR-0162 (b): only on a link of version 4, and only with the read end of a pipe beside the frame under a variable's name.
            // Every refusal closes the descriptor (it is dropped with `beside`) and starts nothing.
            Request::StartPassing { .. } | Request::StartPipePassing { .. }
                if self
                    .node
                    .as_ref()
                    .is_none_or(|n| n.version < LINK_VERSION_PASS) =>
            {
                self.refuse(Refusal::BadRequest);
            }
            Request::StartPassing { start, pass_env } => {
                match received(&start.agent, &pass_env, beside) {
                    Some(pass) => self.start(&start, Some(&pass), false),
                    None => self.refuse(Refusal::BadRequest),
                }
            }
            Request::StartAgent { .. }
                if self
                    .node
                    .as_ref()
                    .is_none_or(|n| n.version < LINK_VERSION_TERMINAL_AGENT) =>
            {
                self.refuse(Refusal::BadRequest);
            }
            Request::StartAgent { start, pass_env } => match (pass_env, beside) {
                (Some(env), beside) => match received(&start.agent, &env, beside) {
                    Some(pass) => self.start(&start, Some(&pass), true),
                    None => self.refuse(Refusal::BadRequest),
                },
                (None, None) => self.start(&start, None, true),
                (None, Some(_)) => self.refuse(Refusal::BadRequest),
            },
            Request::StartPipePassing { start, pass_env } => {
                match received(&start.agent, &pass_env, beside) {
                    Some(pass) => self.start_pipe(&start, Some(&pass)),
                    None => self.refuse(Refusal::BadRequest),
                }
            }
            Request::StartPipe(_)
            | Request::AttachPipes
            | Request::PipeRead { .. }
            | Request::PipeWrite { .. }
                if self
                    .node
                    .as_ref()
                    .is_none_or(|n| n.version < LINK_VERSION_PIPES) =>
            {
                self.refuse(Refusal::BadRequest);
            }
            Request::StartPipe(s) => self.start_pipe(&s, None),
            Request::AttachPipes => return self.attach_pipes(),
            Request::PipeRead { agent } => self.pipe_read(&agent),
            Request::PipeWrite { agent, line } => self.pipe_write(&agent, line),
            Request::Resize { agent, cols, rows } => {
                // A pipe agent has no window to resize.
                if self.pipes.iter().any(|p| p.id == agent) {
                    self.refuse(Refusal::BadRequest);
                } else {
                    match self.agent(&agent) {
                        None => self.refuse(Refusal::UnknownAgent),
                        Some(a) => {
                            let r = a.term.resize(cols, rows);
                            self.answer(r);
                        }
                    }
                }
            }
            Request::Signal { agent, signal } => self.signal(&agent, signal),
            Request::Stop { agent, .. } if self.end_starting(&agent) => {
                self.send(&Reply::Ok, None);
            }
            Request::Stop { agent, force } => self.signal(
                &agent,
                if force {
                    HeldSignal::Kill
                } else {
                    HeldSignal::Terminate
                },
            ),
            Request::Release { agent } if self.end_starting(&agent) => {
                self.send(&Reply::Ok, None);
            }
            Request::Release { agent } => return self.release(&agent),
            Request::RunToken { agent, pid, token } => self.run_token(&agent, pid, token),
        }
        false
    }

    fn answer(&mut self, r: std::io::Result<()>) {
        match r {
            Ok(()) => {
                self.send(&Reply::Ok, None);
            }
            Err(_) => self.refuse(Refusal::Failed),
        }
    }

    fn pipe(&mut self, id: &str) -> Option<&mut PipeAgent> {
        self.pipes.iter_mut().find(|a| a.id == id)
    }

    fn signal(&mut self, agent: &str, signal: HeldSignal) {
        if let Some(p) = self.pipe(agent) {
            let r = p.proc.signal(signal);
            return self.answer(r);
        }
        match self.agent(agent) {
            None => self.refuse(Refusal::UnknownAgent),
            Some(a) => {
                let r = a.term.signal(signal);
                if matches!(signal, HeldSignal::Kill | HeldSignal::Terminate) {
                    // ADR-0118 Amendment E: a run being ended keeps no token, whether or not the signal went.
                    a.token = None;
                    if r.is_ok() {
                        a.ending.get_or_insert_with(Instant::now);
                    }
                }
                self.answer(r);
            }
        }
    }

    fn start(&mut self, s: &StartRequest, pass: Option<&PassedFd>, terminal_agent: bool) {
        // An id longer than `MAX_AGENT_ID` would make every later reply that names it (`Attach`, `List`) larger than a frame (#929).
        if !agent_id_fits(&s.agent) || s.argv.is_empty() {
            return self.refuse(Refusal::BadRequest);
        }
        if self.taken(&s.agent) {
            return self.refuse(Refusal::AgentExists);
        }
        if !self.has_room() {
            self.log_full("start", &s.agent);
            return self.refuse(Refusal::Failed);
        }
        let config = pty_config(s, pass);
        let started = if terminal_agent {
            HeldTerminal::start_agent(&config)
        } else {
            HeldTerminal::start(&config)
        };
        let term = match started {
            Ok(t) => t,
            Err(e) => {
                eprintln!(
                    "{}",
                    start_failure(
                        "start",
                        &s.agent,
                        "the terminal or the program did not start",
                        &s.argv,
                        s.cwd.as_deref(),
                        &e
                    )
                );
                return self.refuse(Refusal::Failed);
            }
        };
        let mut term = term;
        let handle = match term.handle().and_then(|h| self.after_spawn(h)) {
            Ok(h) => h,
            Err(e) => {
                eprintln!(
                    "{}",
                    start_failure(
                        "start",
                        &s.agent,
                        "no copy of the terminal for the node",
                        &s.argv,
                        s.cwd.as_deref(),
                        &e
                    )
                );
                // Never handed to the node: ended and reaped, so no process and no zombie is left behind.
                term.kill_and_reap();
                return self.failed_after_spawn(pass.is_some());
            }
        };
        let pid = term.pid();
        self.had_agents = true;
        self.made_here(&s.agent, pid);
        self.agents.push(Agent {
            id: s.agent.clone(),
            term,
            reader: None,
            held: HeldBuffer::default(),
            snapshot: None,
            exit: None,
            eof: false,
            ending: None,
            token: None,
        });
        self.send(
            &Reply::Started {
                agent: s.agent.clone(),
                pid,
            },
            Some(&handle),
        );
    }

    /// Hands every terminal and its buffer over: first each read is ended, and only then is anything sent (decision 4). A running
    /// agent's buffer is forgotten only once its frame was sent, so a link that breaks mid-way loses nothing.
    fn attach(&mut self) -> bool {
        for a in &mut self.agents {
            a.end_read();
            a.exit = a.exit.or_else(|| a.term.try_wait().unwrap_or(None));
            if a.exit.is_some() {
                a.token = None;
            }
            if a.exit.is_some() && !a.eof {
                // Nobody reads any more: what an ended agent left in its terminal is taken now.
                a.eof = a.term.drain(&mut a.held).unwrap_or(true);
            }
        }
        if let Some(n) = self.node.as_mut() {
            n.attached = true;
        }
        let count = self.agents.len();
        for i in 0..count {
            let saved = self.agents[i].snapshot.take();
            let a = &self.agents[i];
            if let Some(saved) = saved.filter(|p| {
                self.node
                    .as_ref()
                    .is_some_and(|n| n.version >= LINK_VERSION_VT)
                    && a.exit.is_none()
                    && !a.held.dropped()
                    && p.complete_for(&a.id, a.term.pid())
            }) {
                for part in VtPart::split(&saved.agent, saved.pid, &saved.data) {
                    if !self.send(&Reply::LoadVt(part), None) {
                        return false;
                    }
                }
            }
            let a = &self.agents[i];
            let ended = a.exit.is_some();
            let terminal = if ended { None } else { a.term.handle().ok() };
            // ADR-0118 Amendment E: a running agent's kept token goes right before its terminal, on a link of version 9; it stays
            // kept for the next take-up. Never for an ended agent, or one whose terminal cannot be handed over.
            let token = a
                .token
                .clone()
                .filter(|_| {
                    terminal.is_some()
                        && self
                            .node
                            .as_ref()
                            .is_some_and(|n| n.version >= LINK_VERSION_TOKEN)
                })
                .map(|token| Reply::TerminalToken {
                    agent: a.id.clone(),
                    pid: a.term.pid(),
                    token,
                });
            if let Some(reply) = token {
                if !self.send(&reply, None) {
                    return false;
                }
            }
            let a = &self.agents[i];
            let reply = Reply::Terminal(TerminalInfo {
                info: a.info(),
                buffer_dropped: a.held.dropped(),
                buffer: a.held.clone().into_vec(),
            });
            if !self.send(&reply, terminal.as_ref()) {
                return false;
            }
            // Sent: a running agent's buffer is the node's now. An ended agent's stays until the node releases it.
            if !ended {
                self.agents[i].held = HeldBuffer::default();
            }
        }
        if !self.send(
            &Reply::AttachDone {
                count: count as u32,
            },
            None,
        ) {
            return false;
        }
        // A node that attaches and finds nothing left of what the holder held ends it (decision 2).
        self.had_agents && self.agents.is_empty() && self.pipes.is_empty()
    }

    /// ADR-0093: starts a program on pipes. Its output is read from now on, by a thread of its own, into a bounded buffer.
    fn start_pipe(&mut self, s: &StartPipeRequest, pass: Option<&PassedFd>) {
        if !agent_id_fits(&s.agent) || s.argv.is_empty() {
            return self.refuse(Refusal::BadRequest);
        }
        if self.taken(&s.agent) {
            return self.refuse(Refusal::AgentExists);
        }
        if !self.has_room() {
            self.log_full("start-pipe", &s.agent);
            return self.refuse(Refusal::Failed);
        }
        let cwd = s.cwd.as_ref().map(PathBuf::from);
        let mut proc = match HeldProcess::start_with(&s.argv, cwd.as_deref(), &s.env, pass) {
            Ok(p) => p,
            Err(e) => {
                eprintln!(
                    "{}",
                    start_failure(
                        "start-pipe",
                        &s.agent,
                        "the program did not start",
                        &s.argv,
                        s.cwd.as_deref(),
                        &e
                    )
                );
                return self.refuse(Refusal::Failed);
            }
        };
        let lines = PipeLines::default();
        let wired = proc
            .take_io()
            .and_then(|(stdin, stdout)| {
                lines.spawn_reader(stdout).ok()?;
                LineWriter::spawn(stdin).ok()
            })
            .and_then(|w| self.after_spawn(w).ok());
        let Some(input) = wired else {
            eprintln!(
                "hold: start-pipe {:?} refused (Failed): its output reader or input writer did not start",
                s.agent
            );
            // Never handed to the node: ended and reaped, so no process and no zombie is left behind.
            proc.kill_and_reap();
            return self.failed_after_spawn(pass.is_some());
        };
        let pid = proc.pid();
        self.had_agents = true;
        self.pipes.push(PipeAgent {
            id: s.agent.clone(),
            proc,
            lines,
            input: Some(input),
            exit: None,
        });
        self.send(
            &Reply::PipeStarted {
                agent: s.agent.clone(),
                pid,
            },
            None,
        );
    }

    /// ADR-0093: hands over every pipe agent with all it kept (what an earlier node had and what no node had).
    fn attach_pipes(&mut self) -> bool {
        let count = self.pipes.len();
        for i in 0..count {
            let a = &self.pipes[i];
            let (chunk, eof) = a.lines.replay();
            let data = PipeData {
                info: a.info(),
                dropped: chunk.dropped,
                eof,
                seen: chunk.seen,
                fresh: chunk.fresh,
            };
            if !self.send(&Reply::PipeData(data), None) {
                return false;
            }
        }
        self.send(
            &Reply::AttachDone {
                count: count as u32,
            },
            None,
        );
        false
    }

    /// ADR-0093: the output no node had. A reply that never reaches the node loses what it carried, as a terminal's does.
    fn pipe_read(&mut self, agent: &str) {
        let Some(a) = self.pipe(agent) else {
            return self.refuse(Refusal::UnknownAgent);
        };
        let (chunk, eof) = a.lines.take_fresh();
        let data = PipeData {
            info: a.info(),
            dropped: chunk.dropped,
            eof,
            seen: Vec::new(),
            fresh: chunk.fresh,
        };
        self.send(&Reply::PipeData(data), None);
    }

    /// ADR-0093: queues one line for the agent's input; a thread of its own writes it, so an agent that does not read never holds the
    /// holder. A full queue or a closed input is `Failed`.
    fn pipe_write(&mut self, agent: &str, line: Vec<u8>) {
        if line.len() >= MAX_FRAME {
            return self.refuse(Refusal::BadRequest);
        }
        let Some(a) = self.pipe(agent) else {
            return self.refuse(Refusal::UnknownAgent);
        };
        let queued = match &a.input {
            Some(w) => w.queue(line),
            None => Err(QueueError::Closed),
        };
        match queued {
            Ok(()) => {
                self.send(&Reply::Ok, None);
            }
            Err(_) => self.refuse(Refusal::Failed),
        }
    }

    /// The node took an ended agent: it is forgotten. The holder ends when that was its last.
    fn release(&mut self, agent: &str) -> bool {
        if let Some(i) = self.pipes.iter().position(|a| a.id == agent) {
            if self.pipes[i].exit.is_none() {
                self.refuse(Refusal::BadRequest);
                return false;
            }
            self.pipes.remove(i);
            self.send(&Reply::Ok, None);
            return self.agents.is_empty() && self.pipes.is_empty();
        }
        match self.agents.iter().position(|a| a.id == agent) {
            None => self.refuse(Refusal::UnknownAgent),
            Some(i) if self.agents[i].exit.is_none() => self.refuse(Refusal::BadRequest),
            Some(i) => {
                self.agents.remove(i);
                self.send(&Reply::Ok, None);
                return self.agents.is_empty() && self.pipes.is_empty();
            }
        }
        false
    }
}

/// Amendment D: duplicates a kept start's handles into the node `watch` and writes `SpawnedKept` naming them. `Err`: they could not be
/// duplicated (nothing was sent). `Ok(false)`: the frame could not be written, and the node's copies are closed again (the export's
/// drop). `Ok(true)`: sent, and the copies are the node's.
fn send_spawned_kept(
    stream: &mut LocalStream,
    watch: &ProcessWatch,
    agent: &str,
    started: &agora_platform::SuspendedStart,
) -> std::io::Result<bool> {
    let export = started.export_to(watch)?;
    let reply = Reply::SpawnedKept {
        agent: agent.to_string(),
        pid: started.pid(),
        process: export.process(),
        job: export.job(),
        job_name: started.job_name().into(),
        terminal: export.terminal(),
    };
    if write_frame(stream, &reply.encode(), None).is_err() {
        return Ok(false);
    }
    export.delivered();
    Ok(true)
}

/// The terminal a held start asks for: its argv, folder, environment, size and limits as the request gives them. Every terminal start of
/// the holder builds it here, a kept start's too (agent-249's point 7).
fn pty_config(s: &StartRequest, pass: Option<&PassedFd>) -> PtyConfig {
    PtyConfig {
        argv: s.argv.clone(),
        cwd: s.cwd.as_ref().map(PathBuf::from),
        env: s.env.clone(),
        cols: s.cols,
        rows: s.rows,
        limits: agora_platform::ProcessLimits {
            cpu_seconds: s.cpu_seconds,
            memory_bytes: s.memory_bytes,
        },
        sandbox: None,
        identity: None,
        env_remove: s.env_remove.clone(),
        pass: pass.cloned(),
        spawned: None,
    }
}

/// The operational log line (stderr, `run/hold.log` when the node started the holder; not shown to a person) of a start refused with
/// `Failed` at `step` (what failed), with `e`. The refusal on the link is frozen (`code`, `holder_version`) and cannot carry the reason,
/// so it is said here: the error's kind and number, and whether the program and the folder exist now (a program missing for a moment,
/// as when it is being replaced, is `NotFound` and exists again by the time this is read). The program's arguments and the
/// environment are never written: they may hold secrets.
fn start_failure(
    request: &str,
    agent: &str,
    step: &str,
    argv: &[String],
    cwd: Option<&str>,
    e: &std::io::Error,
) -> String {
    let program = argv.first().map(String::as_str).unwrap_or_default();
    let mut line = format!(
        "hold: {request} {agent:?} refused (Failed): {step}: {:?}, os error {}, {e}; program {program:?} exists now: {}",
        e.kind(),
        e.raw_os_error()
            .map_or_else(|| "none".to_string(), |n| n.to_string()),
        Path::new(program).exists(),
    );
    if let Some(cwd) = cwd {
        line.push_str(&format!(
            "; folder {cwd:?} exists now: {}",
            Path::new(cwd).exists()
        ));
    }
    line
}

/// ADR-0162 (b): the descriptor beside a passing start, when it is the read end of a pipe and `env` a variable's name. A refusal is
/// logged by its code only (never a byte of what the pipe holds) and closes the descriptor.
fn received(agent: &str, env: &str, beside: Option<TerminalHandle>) -> Option<PassedFd> {
    let Some(handle) = beside else {
        eprintln!("hold: start-passing {agent:?} refused (BadRequest): no descriptor came with it");
        return None;
    };
    match agora_platform::pass_received(env, handle) {
        Ok(pass) => Some(pass),
        Err(e) => {
            eprintln!("hold: start-passing {agent:?} refused (BadRequest): {e}");
            None
        }
    }
}

/// Whether this holder speaks link `version`; a test's one, in a debug build, no more than it is told ([`agora_node::holder::TEST_SPEAKING_ENV`]).
fn speaks(version: u16) -> bool {
    let told = std::env::var(agora_node::holder::TEST_SPEAKING_ENV)
        .ok()
        .filter(|_| cfg!(debug_assertions))
        .and_then(|v| v.parse::<u16>().ok());
    agora_node::holder_link::version_spoken(version) && told.is_none_or(|newest| version <= newest)
}

fn refuse(stream: &mut LocalStream, code: Refusal) {
    let reply = Reply::Refused {
        code,
        holder_version: LINK_VERSION,
    };
    let _ = write_frame(stream, &reply.encode(), None);
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use agora_node::holder_link::socket_path;
    use agora_node::holder_link::LINK_VERSION_PROOF;
    use agora_node::holder_link::{LINK_VERSION_CONFINED, LINK_VERSION_KEPT};

    fn agent_with_output() -> Agent {
        let config = PtyConfig {
            argv: vec!["sh".into(), "-c".into(), "echo up; sleep 600".into()],
            cwd: None,
            env: Vec::new(),
            cols: 80,
            rows: 24,
            limits: agora_platform::ProcessLimits {
                cpu_seconds: None,
                memory_bytes: None,
            },
            sandbox: None,
            identity: None,
            env_remove: Vec::new(),
            pass: None,
            spawned: None,
        };
        let term = HeldTerminal::start(&config).unwrap();
        Agent {
            id: "a".into(),
            term,
            reader: None,
            held: HeldBuffer::default(),
            snapshot: None,
            exit: None,
            eof: false,
            ending: None,
            token: None,
        }
    }

    /// F518966: a holder that never had an agent ends when no node comes. One that had an agent stays until a node took its end.
    #[test]
    fn a_holder_nobody_needs_ends_and_one_that_had_an_agent_stays() {
        if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
            return;
        }
        let home = std::env::temp_dir().join(format!("agora-ha-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        for had_agents in [false, true] {
            let mut holder = Holder::open(&home, Box::new(|_| None))
                .map_err(|e| e.to_string())
                .unwrap();
            assert!(holder.tick(), "it waits for its node first");
            holder.had_agents = had_agents;
            holder.alone_end = Duration::from_millis(200);
            let until = Instant::now() + Duration::from_secs(1);
            let mut runs = true;
            while runs && Instant::now() < until {
                runs = holder.tick();
            }
            assert_eq!(runs, had_agents);
        }
        let _ = std::fs::remove_dir_all(&home);
    }

    /// F518965: a socket whose holder is gone but whose lock a starting child still has is waited for; one that is served is refused
    /// after [`LISTEN_WAIT`], and any other error ends the start at once.
    #[test]
    fn a_new_holder_waits_a_moment_for_its_socket_and_no_longer() {
        if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
            return;
        }
        let home = std::env::temp_dir().join(format!("agora-hl-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let socket = socket_path(&home);
        agora_platform::ensure_private_dir(socket.parent().unwrap()).unwrap();
        let open = || Holder::open(&home, Box::new(|_| None));

        let last = agora_platform::local_listen(&socket).unwrap();
        let gone = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            drop(last);
        });
        let holder = open().map_err(|e| e.to_string()).unwrap();
        gone.join().unwrap();

        let from = Instant::now();
        let second = open().err().map(|e| e.kind());
        assert_eq!(second, Some(std::io::ErrorKind::AddrInUse));
        assert!(from.elapsed() >= LISTEN_WAIT, "{:?}", from.elapsed());
        drop(holder);

        #[cfg(unix)]
        {
            let _ = std::fs::remove_file(&socket);
            std::fs::write(&socket, b"mine").unwrap();
            let from = Instant::now();
            let kind = open().err().map(|e| e.kind());
            assert_eq!(kind, Some(std::io::ErrorKind::AlreadyExists));
            assert!(from.elapsed() < LISTEN_WAIT, "{:?}", from.elapsed());
        }
        let _ = std::fs::remove_dir_all(&home);
    }

    /// An agent being ended whose terminal nobody reads is read by the holder (so macOS lets it exit); one a node may read, one that is
    /// not being ended, and one still within its grace are not.
    #[test]
    fn an_ending_agent_nobody_reads_is_drained_and_no_other_is() {
        let mut a = agent_with_output();
        std::thread::sleep(Duration::from_millis(300));
        let t0 = Instant::now();
        let later = t0 + ENDING_GRACE * 2;
        // Not being ended: never read (the node reads it).
        assert!(!a.drain_to_end(later, false));
        a.ending = Some(t0);
        // Within the grace: the node may still read it.
        assert!(!a.drain_to_end(t0, false));
        // A node whose link dropped still holds a copy.
        assert!(!a.drain_to_end(later, true));
        assert!(a.held.clone().into_vec().is_empty(), "output was taken");
        // Ending, past the grace, nobody to read: read.
        assert!(a.drain_to_end(later, false));
        let end = Instant::now() + Duration::from_secs(20);
        while !String::from_utf8_lossy(&a.held.clone().into_vec()).contains("up") {
            assert!(Instant::now() < end, "its output was not read");
            std::thread::sleep(Duration::from_millis(10));
            a.drain_to_end(later, false);
        }
        // A reaped agent is left alone.
        let _ = a.term.signal(HeldSignal::Kill);
        let end = Instant::now() + Duration::from_secs(20);
        while a.exit.is_none() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
            a.exit = a.term.try_wait().unwrap_or(None);
        }
        assert!(a.exit.is_some());
        assert!(!a.drain_to_end(later, false));
    }

    /// #983: a holder keeps no more agents than one `List` reply can name. A `Start` or `StartPipe` past its capacity (terminal and
    /// pipe agents together) is refused with `Failed`, which the node takes as "run it yourself", and nothing is started; `List`
    /// still answers with what it keeps.
    /// ADR-0019 Amendment A (t-601, white's note): after a put-back the node is older than a holder the newer node may have started.
    /// A holder takes up a node that speaks any link version a released node used, the first one included, so the agents held stay
    /// reachable after a rollback; dropping an old version must break this test first.
    #[test]
    fn a_holder_takes_up_a_node_of_every_older_link_version() {
        let me = std::process::id();
        let mine = agora_platform::process_start_time(me).unwrap();
        for version in [
            LINK_VERSION,
            LINK_VERSION_PIPES,
            LINK_VERSION_PROOF,
            LINK_VERSION_PASS,
            LINK_VERSION_TERMINAL_AGENT,
            LINK_VERSION_VT,
            LINK_VERSION_CONFINED,
            LINK_VERSION_KEPT,
            LINK_VERSION_TOKEN,
        ] {
            let home = std::env::temp_dir().join(format!("agora-hold-v{version}-{me}"));
            let _ = std::fs::remove_dir_all(&home);
            std::fs::create_dir_all(&home).unwrap();
            let mut holder = Holder::open(&home, Box::new(move |_| Some(mine))).unwrap();
            let socket = socket_path(&home);
            // The link stays open until the holder holds the node: a node that hangs up at once makes the holder's last steps (a socket
            // option on a closed peer fails on macOS) end the take-up before it is done, which is the node's doing, not the holder's.
            let node = std::thread::spawn(move || {
                agora_node::holder_link::Client::connect_with_version(&socket, version)
            });
            let until = std::time::Instant::now() + Duration::from_secs(10);
            // `accept` answering non-zero is a connection taken, not yet the node taken up: the handshake can need another turn of it
            // on a slow runner (CI run 49092607765, macOS), so go on until the holder holds the node, or the time is up.
            while holder.node.is_none() && std::time::Instant::now() < until {
                holder.accept();
                std::thread::sleep(Duration::from_millis(10));
            }
            let got = node.join().unwrap();
            assert!(got.is_ok(), "version {version}: {:?}", got.err());
            assert_eq!(holder.node.as_ref().map(|n| n.version), Some(version));
            drop(holder);
            let _ = std::fs::remove_dir_all(&home);
        }
    }

    /// ADR-0160 Amendment A (t-6584 step 1): until its confined start is built, a holder of version 7 answers a confined start with
    /// the right descriptors `NotHere` (nothing ran); one with any other number of descriptors, six included, `BadRequest`; one on a
    /// link of version 6 `BadRequest`; and after each refusal every descriptor that came is closed and the link serves the next
    /// request.
    #[cfg(unix)]
    #[test]
    fn a_confined_start_is_refused_with_its_descriptors_closed_and_the_link_kept() {
        use agora_node::holder_link::{write_frame_beside, StepMode};
        let home = std::env::temp_dir().join(format!("agora-confined-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        let mut holder = Holder::open(&home, Box::new(|_| None)).unwrap();
        let mut node = agora_platform::local_connect(&socket_path(&home)).unwrap();
        let stream = holder.listener.accept().unwrap();
        let me = std::process::id();
        holder.node = Some(Node {
            stream,
            version: LINK_VERSION_CONFINED,
            watch: ProcessWatch::open(me, agora_platform::process_start_time(me).unwrap()).unwrap(),
            attached: true,
            made: Vec::new(),
        });
        fn answer(holder: &mut Holder, node: &mut LocalStream) -> Reply {
            assert_eq!(holder.serve_node(), Some(false));
            let (payload, _) = read_frame(node, Duration::from_secs(5)).unwrap().unwrap();
            Reply::decode(&payload).unwrap()
        }
        fn list_is_empty(holder: &mut Holder, node: &mut LocalStream) {
            write_frame(node, &Request::List.encode(), None).unwrap();
            assert_eq!(
                answer(holder, node),
                Reply::Agents(Vec::new()),
                "the link serves the next request"
            );
        }
        let refused = |code| Reply::Refused {
            code,
            holder_version: LINK_VERSION,
        };
        let handles = |n: usize| -> Vec<TerminalHandle> {
            (0..n)
                .map(|_| {
                    agora_platform::pass_bytes("X", b"x".to_vec())
                        .unwrap()
                        .share()
                        .unwrap()
                })
                .collect()
        };
        let step = Request::StartStep {
            agent: "c1".into(),
            mode: StepMode::Terminal,
            cols: 80,
            rows: 24,
        }
        .encode();
        // The right count for a `StartConfined` whose descriptors are not of their kind: NotHere where this system's holder does not do
        // it (Linux's starts steps), BadRequest where it does (macOS's, step 7), and nothing kept.
        let three = handles(3);
        let confined = Request::StartConfined {
            start: StartRequest {
                agent: "c1".into(),
                argv: vec!["true".into()],
                ..StartRequest::default()
            },
            pass_env: None,
        }
        .encode();
        write_frame_beside(&mut node, &confined, &three.iter().collect::<Vec<_>>()).unwrap();
        let expected =
            if agora_platform::CONFINED_START_THROUGH_HOLDER && !agora_platform::HOLDER_RUNS_STEP {
                Refusal::BadRequest
            } else {
                Refusal::NotHere
            };
        assert_eq!(answer(&mut holder, &mut node), refused(expected));
        list_is_empty(&mut holder, &mut node);
        // The node's probe of whether the holder runs `StartConfined` at all (an empty id, descriptors of no use): BadRequest from a
        // holder that does, NotHere from one that does not (one from before step 7 answers every such request so), nothing ever runs.
        let probe = Request::StartConfined {
            start: StartRequest::default(),
            pass_env: None,
        }
        .encode();
        write_frame_beside(&mut node, &probe, &three.iter().collect::<Vec<_>>()).unwrap();
        let probe_expected = expected;
        assert_eq!(answer(&mut holder, &mut node), refused(probe_expected));
        list_is_empty(&mut holder, &mut node);
        // A step start whose descriptors are of the right count but not of their kind (pipes, here) starts nothing: BadRequest where
        // the holder starts steps (Linux), NotHere everywhere else.
        write_frame_beside(&mut node, &step, &three.iter().collect::<Vec<_>>()).unwrap();
        let expected = if agora_platform::HOLDER_RUNS_STEP {
            Refusal::BadRequest
        } else {
            Refusal::NotHere
        };
        assert_eq!(answer(&mut holder, &mut node), refused(expected));
        list_is_empty(&mut holder, &mut node);
        // A full holder: NotHere before anything is looked at, so the node starts the agent itself (either start).
        holder.capacity = 0;
        write_frame_beside(&mut node, &step, &three.iter().collect::<Vec<_>>()).unwrap();
        assert_eq!(answer(&mut holder, &mut node), refused(Refusal::NotHere));
        write_frame_beside(&mut node, &confined, &three.iter().collect::<Vec<_>>()).unwrap();
        assert_eq!(answer(&mut holder, &mut node), refused(Refusal::NotHere));
        // The probe is still known when the holder is full: BadRequest from a holder that runs the start (not NotHere, which an older
        // holder answers: a full modern one is not taken for it).
        write_frame_beside(&mut node, &probe, &three.iter().collect::<Vec<_>>()).unwrap();
        assert_eq!(answer(&mut holder, &mut node), refused(probe_expected));
        holder.capacity = MAX_HELD_AGENTS;
        list_is_empty(&mut holder, &mut node);
        // Too few.
        let two = handles(2);
        write_frame_beside(&mut node, &step, &two.iter().collect::<Vec<_>>()).unwrap();
        assert_eq!(answer(&mut holder, &mut node), refused(Refusal::BadRequest));
        list_is_empty(&mut holder, &mut node);
        // Six, in two receives (no one message carries more than five).
        let mut frame = (step.len() as u32).to_be_bytes().to_vec();
        frame.extend_from_slice(&step);
        let five = handles(5);
        let one = handles(1);
        assert_eq!(
            node.send_with_descriptors(&frame[..1], &five.iter().collect::<Vec<_>>())
                .unwrap(),
            1
        );
        node.send_with_descriptors(&frame[1..], &one.iter().collect::<Vec<_>>())
            .unwrap();
        assert_eq!(answer(&mut holder, &mut node), refused(Refusal::BadRequest));
        list_is_empty(&mut holder, &mut node);
        // `Keep` with nothing starting.
        write_frame(
            &mut node,
            &Request::Keep { agent: "c1".into() }.encode(),
            None,
        )
        .unwrap();
        assert_eq!(
            answer(&mut holder, &mut node),
            refused(Refusal::UnknownAgent)
        );
        // On a link of version 6 the tags are not spoken.
        if let Some(n) = holder.node.as_mut() {
            n.version = LINK_VERSION_VT;
        }
        write_frame_beside(&mut node, &step, &three.iter().collect::<Vec<_>>()).unwrap();
        assert_eq!(answer(&mut holder, &mut node), refused(Refusal::BadRequest));
        list_is_empty(&mut holder, &mut node);
        drop(holder);
        let _ = std::fs::remove_dir_all(&home);
    }

    /// ADR-0160 Amendment D (t-11636 slice 2): `StartKept` needs link version 8 (`BadRequest` on 7), then `Attach` (`NotAttached`),
    /// and until the holder's start is built (slice 3) it is answered `NotHere`, which promises that nothing ran. The link serves the
    /// next request after each, and no build agrees version 8 yet.
    #[test]
    fn a_kept_start_is_refused_in_order_and_the_link_kept() {
        use agora_node::holder_link::version_spoken;
        assert!(
            version_spoken(LINK_VERSION_KEPT),
            "every holder speaks 8 from slice 3"
        );
        let home = std::env::temp_dir().join(format!("agora-kept-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        let mut holder = Holder::open(&home, Box::new(|_| None)).unwrap();
        let mut node = agora_platform::local_connect(&socket_path(&home)).unwrap();
        let stream = holder.listener.accept().unwrap();
        let me = std::process::id();
        holder.node = Some(Node {
            stream,
            version: LINK_VERSION_CONFINED,
            watch: ProcessWatch::open(me, agora_platform::process_start_time(me).unwrap()).unwrap(),
            attached: false,
            made: Vec::new(),
        });
        fn answer(holder: &mut Holder, node: &mut LocalStream) -> Reply {
            assert_eq!(holder.serve_node(), Some(false));
            let (payload, _) = read_frame(node, Duration::from_secs(5)).unwrap().unwrap();
            Reply::decode(&payload).unwrap()
        }
        let refused = |code| Reply::Refused {
            code,
            holder_version: LINK_VERSION,
        };
        let kept = |start| {
            Request::StartKept {
                start,
                token: 0x1234,
            }
            .encode()
        };
        let terminal = kept(KeptStart::Terminal {
            start: StartRequest {
                agent: "k1".into(),
                argv: vec!["cmd.exe".into()],
                ..StartRequest::default()
            },
            pass_env: None,
        });
        let pipes = kept(KeptStart::Pipes(StartPipeRequest {
            agent: "k2".into(),
            argv: vec!["cmd.exe".into()],
            cwd: None,
            env: Vec::new(),
        }));
        let set = |holder: &mut Holder, version, attached| {
            if let Some(n) = holder.node.as_mut() {
                n.version = version;
                n.attached = attached;
            }
        };
        for (version, attached, code) in [
            (LINK_VERSION_CONFINED, true, Refusal::BadRequest),
            (LINK_VERSION_CONFINED, false, Refusal::BadRequest),
            (LINK_VERSION_KEPT, false, Refusal::NotAttached),
            (LINK_VERSION_KEPT, true, Refusal::NotHere),
        ] {
            set(&mut holder, version, attached);
            for frame in [&terminal, &pipes] {
                write_frame(&mut node, frame, None).unwrap();
                assert_eq!(
                    answer(&mut holder, &mut node),
                    refused(code),
                    "version {version}, attached {attached}"
                );
                write_frame(&mut node, &Request::List.encode(), None).unwrap();
                assert!(
                    matches!(answer(&mut holder, &mut node), Reply::Agents(l) if l.is_empty()),
                    "the link serves the next request and nothing started"
                );
            }
        }
        drop(holder);
        let _ = std::fs::remove_dir_all(&home);
    }

    /// F517804: `agora down --agents` with output in the agents' terminals that nobody has read: they leave when asked. On macOS they stayed
    /// in the exiting state, the holder waited out its three seconds, and then waited for good for the killed agent.
    #[test]
    fn agents_asked_to_end_leave_though_nobody_reads_their_terminals() {
        let home = std::env::temp_dir().join(format!("agora-unread-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        let mut holder = Holder::open(&home, Box::new(|_| None)).unwrap();
        holder.agents.push(agent_with_output());
        std::thread::sleep(Duration::from_millis(500));
        let began = Instant::now();
        holder.end_agents();
        let (took, exit) = (began.elapsed(), holder.agents[0].exit);
        // Read here, so that dropping it ends the test on every version.
        while holder.agents[0].exit.is_none() {
            let a = &mut holder.agents[0];
            let _ = a.term.drain(&mut a.held);
            a.exit = a.term.try_wait().unwrap();
        }
        drop(holder);
        let _ = std::fs::remove_dir_all(&home);
        assert!(exit.is_some(), "not collected after {took:?}");
        assert!(took < Duration::from_millis(2500), "{took:?}");
    }

    #[test]
    fn a_full_holder_refuses_another_start_and_its_list_still_fits() {
        let home = std::env::temp_dir().join(format!("agora-full-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        let mut holder = Holder::open(&home, Box::new(|_| None)).unwrap();
        let mut node = agora_platform::local_connect(&socket_path(&home)).unwrap();
        let stream = holder.listener.accept().unwrap();
        let me = std::process::id();
        holder.node = Some(Node {
            stream,
            version: LINK_VERSION_PIPES,
            watch: ProcessWatch::open(me, agora_platform::process_start_time(me).unwrap()).unwrap(),
            attached: true,
            made: Vec::new(),
        });
        holder.capacity = 2;
        let wait = Duration::from_secs(5);
        let reply = |node: &mut LocalStream| {
            let (payload, _) = read_frame(node, wait).unwrap().unwrap();
            Reply::decode(&payload).unwrap()
        };
        let argv = || vec!["sleep".to_string(), "600".to_string()];
        let start = |agent: &str| {
            Request::Start(StartRequest {
                agent: agent.into(),
                argv: argv(),
                cols: 80,
                rows: 24,
                ..StartRequest::default()
            })
        };
        let start_pipe = |agent: &str| {
            Request::StartPipe(StartPipeRequest {
                agent: agent.into(),
                argv: argv(),
                cwd: None,
                env: Vec::new(),
            })
        };
        holder.handle(start("t1"), None);
        assert!(matches!(reply(&mut node), Reply::Started { .. }));
        holder.handle(start_pipe("p1"), None);
        assert!(matches!(reply(&mut node), Reply::PipeStarted { .. }));
        for full in [start("t2"), start_pipe("p2")] {
            holder.handle(full, None);
            assert!(
                matches!(
                    reply(&mut node),
                    Reply::Refused {
                        code: Refusal::Failed,
                        ..
                    }
                ),
                "a start past the capacity was not refused"
            );
        }
        assert_eq!((holder.agents.len(), holder.pipes.len()), (1, 1));
        holder.handle(Request::List, None);
        let Reply::Agents(list) = reply(&mut node) else {
            panic!("no list")
        };
        let ids: Vec<&str> = list.iter().map(|a| a.agent.as_str()).collect();
        assert_eq!(ids, ["t1", "p1"]);
        // An id already held is still `AgentExists`, not "full": the node ends that earlier run and starts again.
        holder.handle(start("t1"), None);
        assert!(matches!(
            reply(&mut node),
            Reply::Refused {
                code: Refusal::AgentExists,
                ..
            }
        ));
        for a in &mut holder.agents {
            a.term.kill_and_reap();
        }
        for p in &mut holder.pipes {
            p.proc.kill_and_reap();
        }
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_holder_identity_note_is_ignored_through_links() {
        let dir = std::env::temp_dir().join(format!("agora-hold-info-{}", std::process::id()));
        let own = dir.join("own");
        let linked_run = dir.join("linked-run");
        let linked_note = dir.join("linked-note");
        for folder in [&own.join("run"), &linked_run, &linked_note.join("run")] {
            agora_platform::ensure_private_dir(folder).unwrap();
        }
        let pid = std::process::id();
        let start = agora_platform::process_start_time(pid).unwrap();
        let note = info_path(&own, Place::First);
        agora_platform::write_private(&note, format!("{pid} {start} 1\n").as_bytes()).unwrap();
        agora_platform::link_dir(&own.join("run"), &linked_run.join("run")).unwrap();
        std::os::unix::fs::symlink(&note, info_path(&linked_note, Place::First)).unwrap();

        let direct = read_identity(&own, Place::First);
        let via_links = (
            read_identity(&linked_run, Place::First),
            read_identity(&linked_note, Place::First),
        );
        let stale = format!("{pid} {} 1\n", start + 1);
        agora_platform::write_private(&note, stale.as_bytes()).unwrap();
        let mismatched_start = read_identity(&own, Place::First);
        std::fs::remove_dir_all(&dir).unwrap();

        assert_eq!(direct, Some((pid, start, 1)));
        assert_eq!(mismatched_start, None);
        assert_eq!(via_links, (None, None), "a linked holder note was accepted");
    }

    /// The lock names a supervisor, which runs the node as its child (ADR-0062 item 8): the node is admitted, the supervisor itself is,
    /// and neither a stranger nor the node's own child (an agent, a confined one included) is.
    #[test]
    fn the_lock_holder_and_its_direct_child_are_admitted_and_no_one_else() {
        let dir = std::env::temp_dir().join(format!("agora-admit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let lock = dir.join("node.lock");
        let me = std::process::id();
        let mine = crate::frontdoor::LockInfo::of(me).unwrap();
        std::fs::write(&lock, mine.text()).unwrap();
        let peer = |pid: u32| Peer {
            pid,
            same_user: true,
        };

        // This process stands for the supervisor. Its node is an `agora` process (here `sleep` under that name); a stranger it started
        // is not named so, and what the node started is the node's child, never the lock holder's.
        let node_exe = dir.join("agora-admit-node");
        // #1150: written by a shell, not by this process. A program another test thread starts holds a copy of every descriptor of
        // this process from its fork until it runs its program, and while any copy of a descriptor open for writing is left, starting
        // the script fails with "Text file busy" (Linux). The shell's own descriptor is closed when its `printf` ends.
        let wrote = std::process::Command::new("sh")
            .arg("-c")
            .arg("printf \"$1\" > \"$2\"")
            .arg("sh")
            .arg("#!/bin/sh\\nsleep 5\\n")
            .arg(&node_exe)
            .status()
            .unwrap();
        assert!(wrote.success());
        std::fs::set_permissions(
            &node_exe,
            std::os::unix::fs::PermissionsExt::from_mode(0o755),
        )
        .unwrap();
        let mut node = std::process::Command::new(&node_exe)
            .arg("5")
            .spawn()
            .unwrap();
        let mut stranger = std::process::Command::new("sleep")
            .arg("5")
            .spawn()
            .unwrap();
        let mut grandchild = std::process::Command::new("sh")
            .arg("-c")
            .arg(format!("{} 5 & wait", node_exe.display()))
            .spawn()
            .unwrap();
        let node_start = agora_platform::process_start_time(node.id()).unwrap();
        assert_eq!(admit_by_lock(&lock, &peer(me)), Some(mine.start));
        // Where a script is named after its interpreter (macOS) the stand-in cannot be named `agora`: the positive case is then
        // only covered on Linux, and the refusals below hold either way.
        std::thread::sleep(std::time::Duration::from_millis(200));
        if agora_platform::process_name(node.id()).is_ok_and(|n| n.starts_with("agora")) {
            assert_eq!(admit_by_lock(&lock, &peer(node.id())), Some(node_start));
        }
        assert_eq!(
            admit_by_lock(&lock, &peer(stranger.id())),
            None,
            "a child of the lock holder that is not the node was admitted"
        );
        let children = || agora_platform::process_children(grandchild.id()).unwrap();
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while children().is_empty() && std::time::Instant::now() < end {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let agents = children();
        assert!(!agents.is_empty(), "the shell started nothing");
        for agent in agents {
            assert_eq!(
                admit_by_lock(&lock, &peer(agent)),
                None,
                "a grandchild of the lock holder was admitted"
            );
        }
        // Another user, however it is related.
        let other_user = Peer {
            pid: node.id(),
            same_user: false,
        };
        assert_eq!(admit_by_lock(&lock, &other_user), None);
        // A process that is not related to the lock holder at all (pid 1 is nobody's child but its own parent's).
        assert_eq!(admit_by_lock(&lock, &peer(1)), None);
        // A lock that names a process that is gone admits no child of it.
        std::fs::write(&lock, format!("{} {} test\n", me, mine.start + 1)).unwrap();
        assert_eq!(admit_by_lock(&lock, &peer(node.id())), None);
        for child in [&mut node, &mut stranger, &mut grandchild] {
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// ADR-0162 (b) step 1b: a holder at link version 4 attached to a node that is this test, as `a_full_holder…` builds one.
    #[cfg(unix)]
    fn passing_holder(tag: &str, version: u16) -> (Holder, LocalStream, PathBuf) {
        let me = std::process::id();
        let home = std::env::temp_dir().join(format!("agora-pass-{tag}-{me}"));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        let mut holder = Holder::open(&home, Box::new(|_| None)).unwrap();
        let node = agora_platform::local_connect(&socket_path(&home)).unwrap();
        let stream = holder.listener.accept().unwrap();
        holder.node = Some(Node {
            stream,
            version,
            watch: ProcessWatch::open(me, agora_platform::process_start_time(me).unwrap()).unwrap(),
            attached: true,
            made: Vec::new(),
        });
        (holder, node, home)
    }

    /// Sends `request` with `beside` next to it, lets the holder serve it, and returns its answer.
    #[cfg(unix)]
    fn served(
        holder: &mut Holder,
        node: &mut LocalStream,
        request: &Request,
        beside: Option<TerminalHandle>,
    ) -> Reply {
        write_frame(node, &request.encode(), beside.as_ref()).unwrap();
        drop(beside);
        assert_eq!(holder.serve_node(), Some(false));
        let (payload, _) = read_frame(node, Duration::from_secs(10)).unwrap().unwrap();
        Reply::decode(&payload).unwrap()
    }

    /// The pipe a `PassedFd` holds, by its device and inode: what tells every descriptor of it in this process from any other.
    #[cfg(unix)]
    fn pipe_of(pass: &PassedFd) -> (u64, u64) {
        use std::os::unix::fs::MetadataExt;
        let m = pass
            .share()
            .unwrap()
            .into_file()
            .unwrap()
            .metadata()
            .unwrap();
        (m.dev(), m.ino())
    }

    /// This process's descriptors on `pipe`: what is left of it on the holder's side and the node's (both are this test).
    #[cfg(unix)]
    fn open_on(pipe: (u64, u64)) -> Vec<String> {
        use std::os::unix::fs::MetadataExt;
        std::fs::read_dir("/dev/fd")
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| {
                std::fs::metadata(format!("/dev/fd/{n}")).is_ok_and(|m| (m.dev(), m.ino()) == pipe)
            })
            .collect()
    }

    #[cfg(unix)]
    fn wait_for(path: &Path) -> String {
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            let got = std::fs::read_to_string(path).unwrap_or_default();
            if got.ends_with(".\n") || Instant::now() > end {
                return got;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// A passing start, terminal and pipe: the agent reads exactly the bytes from the descriptor its variable names, and once the node
    /// has closed its own copy no descriptor of that pipe is left in the holder.
    #[cfg(unix)]
    #[test]
    fn a_passing_start_hands_the_agent_its_bytes_and_keeps_no_copy() {
        let (mut holder, mut node, home) = passing_holder("ok", LINK_VERSION_TERMINAL_AGENT);
        let script = |out: &Path| {
            vec![
                "sh".to_string(),
                "-c".to_string(),
                format!(
                    "cat /dev/fd/$LOGIN_FD > {o}.tmp; echo . >> {o}.tmp; mv {o}.tmp {o}",
                    o = out.display()
                ),
            ]
        };
        let path = vec![("PATH".to_string(), "/usr/bin:/bin".to_string())];
        let (term_out, pipe_out) = (home.join("term"), home.join("pipe"));
        let pass = agora_platform::pass_bytes("LOGIN_FD", b"login-123".to_vec()).unwrap();
        let pipe = pipe_of(&pass);
        let request = Request::StartAgent {
            start: StartRequest {
                agent: "t1".into(),
                argv: script(&term_out),
                env: path.clone(),
                cols: 80,
                rows: 24,
                ..StartRequest::default()
            },
            pass_env: Some("LOGIN_FD".into()),
        };
        let reply = served(
            &mut holder,
            &mut node,
            &request,
            Some(pass.share().unwrap()),
        );
        assert!(matches!(reply, Reply::Started { .. }), "{reply:?}");
        pass.close();
        assert_eq!(wait_for(&term_out), "login-123.\n");
        assert_eq!(open_on(pipe), Vec::<String>::new());

        let pass = agora_platform::pass_bytes("LOGIN_FD", b"pipe-456".to_vec()).unwrap();
        let pipe = pipe_of(&pass);
        let request = Request::StartPipePassing {
            start: StartPipeRequest {
                agent: "p1".into(),
                argv: script(&pipe_out),
                cwd: None,
                env: path,
            },
            pass_env: "LOGIN_FD".into(),
        };
        let reply = served(
            &mut holder,
            &mut node,
            &request,
            Some(pass.share().unwrap()),
        );
        assert!(matches!(reply, Reply::PipeStarted { .. }), "{reply:?}");
        pass.close();
        assert_eq!(wait_for(&pipe_out), "pipe-456.\n");
        assert_eq!(open_on(pipe), Vec::<String>::new());
        drop(holder);
        let _ = std::fs::remove_dir_all(&home);
    }

    /// Every passing start the holder refuses starts nothing and leaves no descriptor of the pipe: a write end, a name that is no
    /// variable's, no descriptor at all, a link below version 4. A plain `Start` that comes with a descriptor starts as before and
    /// closes the descriptor.
    #[cfg(unix)]
    #[test]
    fn a_refused_passing_start_starts_nothing_and_keeps_no_copy() {
        let start = |agent: &str| StartRequest {
            agent: agent.into(),
            argv: vec!["sleep".into(), "600".into()],
            cols: 80,
            rows: 24,
            ..StartRequest::default()
        };
        let passing = |agent: &str, name: &str| Request::StartPassing {
            start: start(agent),
            pass_env: name.into(),
        };
        let write_end = |pass: &PassedFd| {
            // The pipe's other end, reopened by its name: the write end of the same pipe.
            let n = pass.share().unwrap().into_file().unwrap();
            use std::os::fd::AsRawFd;
            let w = std::fs::OpenOptions::new()
                .write(true)
                .open(format!("/dev/fd/{}", n.as_raw_fd()));
            w.ok().map(|f| TerminalHandle::from_owned_fd(f.into()))
        };
        for (version, case) in [
            (LINK_VERSION_PASS, "write-end"),
            (LINK_VERSION_PASS, "name"),
            (LINK_VERSION_PASS, "none"),
            (LINK_VERSION_PROOF, "old-link"),
        ] {
            let (mut holder, mut node, home) = passing_holder(case, version);
            let pass = agora_platform::pass_bytes("LOGIN_FD", b"x".to_vec()).unwrap();
            let pipe = pipe_of(&pass);
            let (request, beside) = match case {
                "write-end" => match write_end(&pass) {
                    Some(w) => (passing("a", "LOGIN_FD"), Some(w)),
                    // A system that cannot reopen a pipe by its name: the case is the name one's.
                    None => (passing("a", "A=B"), Some(pass.share().unwrap())),
                },
                "name" => (passing("a", "A=B"), Some(pass.share().unwrap())),
                "none" => (passing("a", "LOGIN_FD"), None),
                _ => (passing("a", "LOGIN_FD"), Some(pass.share().unwrap())),
            };
            let reply = served(&mut holder, &mut node, &request, beside);
            assert!(
                matches!(
                    reply,
                    Reply::Refused {
                        code: Refusal::BadRequest,
                        ..
                    }
                ),
                "{case}: {reply:?}"
            );
            assert!(holder.agents.is_empty(), "{case}: an agent was started");
            pass.close();
            assert_eq!(open_on(pipe), Vec::<String>::new(), "{case}");
            drop(holder);
            let _ = std::fs::remove_dir_all(&home);
        }
        let (mut holder, mut node, home) = passing_holder("plain", LINK_VERSION_PASS);
        let pass = agora_platform::pass_bytes("LOGIN_FD", b"x".to_vec()).unwrap();
        let pipe = pipe_of(&pass);
        let reply = served(
            &mut holder,
            &mut node,
            &Request::Start(start("b")),
            Some(pass.share().unwrap()),
        );
        assert!(matches!(reply, Reply::Started { .. }), "{reply:?}");
        pass.close();
        assert_eq!(open_on(pipe), Vec::<String>::new());
        for a in &holder.agents {
            let _ = a.term.signal(HeldSignal::Kill);
        }
        drop(holder);
        let _ = std::fs::remove_dir_all(&home);
    }

    /// agent-204's review of t-5136 1b: a start whose program ran and then failed (its terminal could not be handed over, its pipes not
    /// wired) is `Failed` without a login, and the node runs that agent itself. With a login the program may have read it, so the holder
    /// ends the link instead of answering: the node then cannot tell whether one ran, fails the start and never passes that pipe on.
    #[cfg(unix)]
    #[test]
    fn a_start_with_a_login_that_fails_after_its_spawn_ends_the_link() {
        let start = StartRequest {
            agent: "a".into(),
            argv: vec!["sleep".into(), "600".into()],
            cols: 80,
            rows: 24,
            ..StartRequest::default()
        };
        let pipe_start = StartPipeRequest {
            agent: "p".into(),
            argv: vec!["sleep".into(), "600".into()],
            cwd: None,
            env: Vec::new(),
        };
        for (tag, request) in [
            ("plain-term", Request::Start(start.clone())),
            ("plain-pipe", Request::StartPipe(pipe_start.clone())),
        ] {
            let (mut holder, mut node, home) = passing_holder(tag, LINK_VERSION_PASS);
            holder.fail_after_spawn = true;
            let reply = served(&mut holder, &mut node, &request, None);
            assert!(
                matches!(
                    reply,
                    Reply::Refused {
                        code: Refusal::Failed,
                        ..
                    }
                ),
                "{tag}: {reply:?}"
            );
            assert!(holder.node.is_some(), "{tag}: the link stays");
            assert!(holder.agents.is_empty() && holder.pipes.is_empty(), "{tag}");
            drop(holder);
            let _ = std::fs::remove_dir_all(&home);
        }
        for (tag, request) in [
            (
                "pass-term",
                Request::StartPassing {
                    start,
                    pass_env: "LOGIN_FD".into(),
                },
            ),
            (
                "pass-pipe",
                Request::StartPipePassing {
                    start: pipe_start,
                    pass_env: "LOGIN_FD".into(),
                },
            ),
        ] {
            let (mut holder, mut node, home) = passing_holder(tag, LINK_VERSION_PASS);
            holder.fail_after_spawn = true;
            let pass = agora_platform::pass_bytes("LOGIN_FD", b"x".to_vec()).unwrap();
            let pipe = pipe_of(&pass);
            write_frame(&mut node, &request.encode(), Some(&pass.share().unwrap())).unwrap();
            assert_eq!(holder.serve_node(), Some(false));
            assert!(holder.node.is_none(), "{tag}: the link is ended");
            assert!(holder.agents.is_empty() && holder.pipes.is_empty(), "{tag}");
            // The node reads the end of the link, never an answer it could take as "start it yourself".
            let got = read_frame(&mut node, Duration::from_secs(10));
            assert!(!matches!(got, Ok(Some(_))), "{tag}: an answer came");
            pass.close();
            assert_eq!(open_on(pipe), Vec::<String>::new(), "{tag}");
            drop(holder);
            let _ = std::fs::remove_dir_all(&home);
        }
    }

    /// ADR-0118 Amendment E: a terminal agent the test starts on `node` (`sleep 30`), and its pid.
    #[cfg(unix)]
    fn token_run(holder: &mut Holder, node: &mut LocalStream, home: &Path, id: &str) -> u32 {
        let req = StartRequest {
            agent: id.into(),
            argv: vec!["/bin/sh".into(), "-c".into(), "sleep 30".into()],
            cwd: Some(home.to_string_lossy().into_owned()),
            cols: 80,
            rows: 24,
            ..StartRequest::default()
        };
        write_frame(node, &Request::Start(req).encode(), None).expect("start");
        assert_eq!(holder.serve_node(), Some(false));
        let (payload, _) = read_frame(node, Duration::from_secs(5))
            .expect("read")
            .expect("started");
        match Reply::decode(&payload).expect("decode") {
            Reply::Started { pid, .. } => pid,
            other => panic!("{other:?}"),
        }
    }

    #[cfg(unix)]
    fn give(
        holder: &mut Holder,
        node: &mut LocalStream,
        id: &str,
        pid: u32,
        t: &ReportToken,
    ) -> Reply {
        let request = Request::RunToken {
            agent: id.into(),
            pid,
            token: t.clone(),
        };
        write_frame(node, &request.encode(), None).expect("write");
        assert_eq!(holder.serve_node(), Some(false));
        let (payload, _) = read_frame(node, Duration::from_secs(5))
            .expect("read")
            .expect("answer");
        Reply::decode(&payload).expect("decode")
    }

    /// A second node's link of `version`, not attached yet (the first one's link is gone).
    #[cfg(unix)]
    fn next_node(holder: &mut Holder, home: &Path, version: u16) -> LocalStream {
        holder.detach();
        let me = std::process::id();
        let node = agora_platform::local_connect(&socket_path(home)).expect("connect");
        let stream = holder.listener.accept().expect("accept");
        holder.node = Some(Node {
            stream,
            version,
            watch: ProcessWatch::open(me, agora_platform::process_start_time(me).unwrap()).unwrap(),
            attached: false,
            made: Vec::new(),
        });
        node
    }

    /// Every frame of the answer to `Attach`, `AttachDone` last.
    #[cfg(unix)]
    fn attach_frames(holder: &mut Holder, node: &mut LocalStream) -> Vec<Reply> {
        write_frame(node, &Request::Attach.encode(), None).expect("attach");
        let _ = holder.serve_node();
        let mut frames = Vec::new();
        loop {
            let (payload, _) = read_frame(node, Duration::from_secs(5))
                .expect("read")
                .expect("frame");
            let reply = Reply::decode(&payload).expect("decode");
            let done = matches!(reply, Reply::AttachDone { .. });
            frames.push(reply);
            if done {
                return frames;
            }
        }
    }

    #[cfg(unix)]
    fn bad_request() -> Reply {
        Reply::Refused {
            code: Refusal::BadRequest,
            holder_version: LINK_VERSION,
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_run_token_is_kept_only_for_a_run_this_link_started_and_goes_back_right_before_its_terminal(
    ) {
        let (mut holder, mut a, home) = passing_holder("token-kept", LINK_VERSION_TOKEN);
        let pid = token_run(&mut holder, &mut a, &home, "t-1");
        // A second run this link starts and gives no token: no later link may give it one.
        let other = token_run(&mut holder, &mut a, &home, "t-3");
        let first = ReportToken::from_bytes([7; 32]);
        assert_eq!(
            give(&mut holder, &mut a, "t-1", pid + 1, &first),
            bad_request(),
            "another pid"
        );
        assert_eq!(
            give(&mut holder, &mut a, "t-2", pid, &first),
            bad_request(),
            "an agent not held"
        );
        assert_eq!(give(&mut holder, &mut a, "t-1", pid, &first), Reply::Ok);
        let second = ReportToken::from_bytes([8; 32]);
        assert_eq!(
            give(&mut holder, &mut a, "t-1", pid, &second),
            bad_request(),
            "the first one wins"
        );

        // The next node takes the run up: the token comes right before its terminal, and stays kept for the take-up after it.
        for round in 0..2 {
            let mut b = next_node(&mut holder, &home, LINK_VERSION_TOKEN);
            let frames = attach_frames(&mut holder, &mut b);
            assert_eq!(frames.len(), 4, "round {round}: {frames:?}");
            assert_eq!(
                frames[0],
                Reply::TerminalToken {
                    agent: "t-1".into(),
                    pid,
                    token: first.clone()
                },
                "round {round}"
            );
            assert!(
                matches!(&frames[1], Reply::Terminal(info) if info.info.agent == "t-1" && info.info.pid == pid)
            );
            assert!(
                matches!(&frames[2], Reply::Terminal(info) if info.info.agent == "t-3"),
                "the run without a token has no token frame: {frames:?}"
            );
            assert_eq!(
                give(&mut holder, &mut b, "t-3", other, &second),
                bad_request(),
                "round {round}: a run another link started"
            );
            // A link that did not start the run cannot give it a token.
            assert_eq!(
                give(&mut holder, &mut b, "t-1", pid, &second),
                bad_request(),
                "round {round}"
            );
            a = b;
        }
        // `Stop` forgets it.
        assert_eq!(
            ask_unix(
                &mut holder,
                &mut a,
                &Request::Stop {
                    agent: "t-1".into(),
                    force: true
                }
            ),
            Reply::Ok
        );
        assert!(
            holder.agents[0].token.is_none(),
            "a run being ended keeps no token"
        );
        holder.end_agents();
        drop(holder);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_below_version_9_neither_gives_nor_gets_a_token_and_an_ended_run_keeps_none() {
        let (mut holder, mut a, home) = passing_holder("token-old", LINK_VERSION_KEPT);
        let pid = token_run(&mut holder, &mut a, &home, "t-1");
        let t = ReportToken::from_bytes([9; 32]);
        assert_eq!(
            give(&mut holder, &mut a, "t-1", pid, &t),
            bad_request(),
            "link version 8"
        );
        // A token kept from a link of version 9 never goes to one of 8.
        holder.agents[0].token = Some(t.clone());
        let mut b = next_node(&mut holder, &home, LINK_VERSION_KEPT);
        let frames = attach_frames(&mut holder, &mut b);
        assert_eq!(frames.len(), 2, "{frames:?}");
        assert!(matches!(&frames[0], Reply::Terminal(_)));
        assert!(
            holder.agents[0].token.is_some(),
            "kept for a later node of version 9"
        );

        // The run ends by itself (not through `Stop`): its token is forgotten, and no later take-up gets one.
        let _ = holder.agents[0].term.signal(HeldSignal::Kill);
        let end = Instant::now() + Duration::from_secs(5);
        while holder.agents[0].exit.is_none() && Instant::now() < end {
            holder.reap();
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(holder.agents[0].exit.is_some(), "the run ended");
        assert!(
            holder.agents[0].token.is_none(),
            "an ended run keeps no token"
        );
        let mut c = next_node(&mut holder, &home, LINK_VERSION_TOKEN);
        let frames = attach_frames(&mut holder, &mut c);
        assert!(
            !frames
                .iter()
                .any(|f| matches!(f, Reply::TerminalToken { .. })),
            "{frames:?}"
        );
        holder.end_agents();
        drop(holder);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[cfg(unix)]
    fn ask_unix(holder: &mut Holder, node: &mut LocalStream, request: &Request) -> Reply {
        write_frame(node, &request.encode(), None).expect("write");
        assert_eq!(holder.serve_node(), Some(false));
        let (payload, _) = read_frame(node, Duration::from_secs(5))
            .expect("read")
            .expect("answer");
        Reply::decode(&payload).expect("decode")
    }

    /// t-19229: the holder looks rarely only while a node is connected and nothing is under way.
    #[cfg(unix)]
    #[test]
    fn the_holder_rests_only_while_nothing_is_under_way() {
        let (mut holder, node, home) = passing_holder("rests", LINK_VERSION);
        let child = |end: &str| {
            std::process::Command::new("/bin/sh")
                .args(["-c", end])
                .spawn()
                .unwrap()
        };
        assert_eq!(holder.look_every(), REST, "no agent");
        holder.agents.push(agent_with_output());
        assert_eq!(holder.look_every(), REST, "an agent at work");

        holder.agents[0].ending = Some(Instant::now());
        assert_eq!(holder.look_every(), TICK, "an agent asked to end");
        holder.agents[0].ending = None;

        holder.starting.push(Starting {
            id: "s".into(),
            child: child("sleep 30"),
            terminal: true,
            pipes: Vec::new(),
        });
        assert_eq!(holder.look_every(), TICK, "a start not kept yet");
        let mut started = holder.starting.pop().unwrap().child;
        let _ = started.kill();
        let _ = started.wait();

        let me = std::process::id();
        let mine = agora_platform::process_start_time(me).unwrap();
        holder.departed.push(ProcessWatch::open(me, mine).unwrap());
        assert_eq!(
            holder.look_every(),
            TICK,
            "a node that left and still reads"
        );
        holder.departed.clear();
        assert_eq!(holder.look_every(), REST);

        // And the wait is that long: with nothing sent, one pass takes a rest, and a tick while something is under way.
        let pass = |holder: &mut Holder| {
            let began = Instant::now();
            assert_eq!(holder.serve_node(), Some(false));
            began.elapsed()
        };
        assert!(pass(&mut holder) >= Duration::from_millis(200));
        holder.agents[0].ending = Some(Instant::now());
        let shortest = (0..5).map(|_| pass(&mut holder)).min().unwrap();
        assert!(shortest < Duration::from_millis(200), "{shortest:?}");
        holder.end_agents();
        drop((holder, node));
        let _ = std::fs::remove_dir_all(&home);
    }

    /// Asks for the list 40 ms from now while the holder waits (after `before`); the list, and how long its answer took.
    fn list_in_a_rest(
        holder: &mut Holder,
        node: &mut LocalStream,
        before: &dyn Fn(),
    ) -> (Vec<AgentInfo>, Duration) {
        std::thread::scope(|s| {
            let asked = s.spawn(move || {
                std::thread::sleep(Duration::from_millis(40));
                let began = Instant::now();
                write_frame(node, &Request::List.encode(), None).unwrap();
                let (payload, _) = read_frame(node, Duration::from_secs(5)).unwrap().unwrap();
                let took = began.elapsed();
                let Reply::Agents(list) = Reply::decode(&payload).unwrap() else {
                    panic!("no list");
                };
                (list, took)
            });
            before();
            assert_eq!(holder.serve_node(), Some(false));
            asked.join().unwrap()
        })
    }

    /// t-19229: a request and the end of the node's link do not wait for the next look.
    #[test]
    fn a_resting_holder_answers_at_once_and_sees_its_node_go() {
        if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
            return;
        }
        let me = std::process::id();
        let home = std::env::temp_dir().join(format!("agora-rest-answers-{me}"));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        let mine = agora_platform::process_start_time(me).unwrap();
        let mut holder = Holder::open(&home, Box::new(move |_| Some(mine))).unwrap();
        let mut node = agora_platform::local_connect(&socket_path(&home)).unwrap();
        let until = Instant::now() + Duration::from_secs(5);
        let stream = loop {
            match holder.listener.accept() {
                Ok(s) => break s,
                Err(e) => assert!(Instant::now() < until, "{e}"),
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        holder.node = Some(Node {
            stream,
            version: LINK_VERSION,
            watch: ProcessWatch::open(me, mine).unwrap(),
            attached: true,
            made: Vec::new(),
        });
        // The shortest of five: a loaded machine may hold up any one of them.
        let shortest = (0..5)
            .map(|_| list_in_a_rest(&mut holder, &mut node, &|| {}).1)
            .min()
            .unwrap();
        assert!(shortest < Duration::from_millis(100), "{shortest:?}");

        let gone = std::thread::scope(|s| {
            let gone = s.spawn(move || {
                std::thread::sleep(Duration::from_millis(40));
                drop(node);
                Instant::now()
            });
            assert_eq!(holder.serve_node(), Some(false));
            gone.join().unwrap()
        });
        assert!(holder.node.is_none(), "the end of the link was not seen");
        assert!(gone.elapsed() < Duration::from_millis(200));
        drop(holder);
        let _ = std::fs::remove_dir_all(&home);
    }

    /// t-19229: an answer never says that an agent runs which ended while the holder rested.
    #[cfg(unix)]
    #[test]
    fn a_resting_holder_knows_of_an_agent_that_just_ended() {
        let (mut holder, mut node, home) = passing_holder("rest-ended", LINK_VERSION);
        holder.agents.push(agent_with_output());
        // The agent ends after the last look, which still saw it run.
        let pid = holder.agents[0].info().pid;
        assert_eq!(holder.agents[0].state(), AgentState::Running);
        let end = || {
            let _ = std::process::Command::new("/bin/kill")
                .args(["-KILL", &pid.to_string()])
                .status();
            std::thread::sleep(Duration::from_millis(20));
        };
        // Its terminal is the node's to read; nobody here does, so its output is taken first.
        {
            let a = &mut holder.agents[0];
            std::thread::sleep(Duration::from_millis(300));
            a.eof = a.term.drain(&mut a.held).unwrap();
        }
        let (list, _) = list_in_a_rest(&mut holder, &mut node, &end);
        assert!(
            matches!(list[0].state, AgentState::Exited { .. }),
            "{:?}",
            list[0].state
        );

        drop((holder, node));
        let _ = std::fs::remove_dir_all(&home);
    }

    /// A start whose process ends before the node keeps it is kept all the same, and ends with its code: a wrong option or a missing
    /// sign-in is an agent that ended, never a start that failed (agent-305's review of t-19229).
    #[cfg(unix)]
    #[test]
    fn a_start_that_ended_before_its_keep_is_kept_with_its_code() {
        let (mut holder, mut node, home) = passing_holder("keep-ended", LINK_VERSION_CONFINED);
        let other = agent_with_output();
        let master = other.term.handle().unwrap();
        let child = std::process::Command::new("/bin/sh")
            .args(["-c", "sleep 0.1; exit 7"])
            .spawn()
            .unwrap();
        holder.starting.push(Starting {
            id: "k".into(),
            child,
            terminal: true,
            pipes: Vec::new(),
        });
        // The last look saw it run; it ends before the request comes.
        holder.reap();
        assert_eq!(holder.starting.len(), 1);
        std::thread::sleep(Duration::from_millis(400));
        let keep = Request::Keep { agent: "k".into() };
        assert_eq!(
            served(&mut holder, &mut node, &keep, Some(master)),
            Reply::Ok
        );
        // The next pass's look.
        holder.reap();
        let Reply::Agents(list) = served(&mut holder, &mut node, &Request::List, None) else {
            panic!("no list");
        };
        assert_eq!(list.len(), 1);
        assert!(
            matches!(list[0].state, AgentState::Exited { code: Some(7), .. }),
            "{:?}",
            list[0].state
        );
        holder.agents.clear();
        drop((holder, node, other));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[cfg(unix)]
    #[test]
    fn a_node_that_ends_does_not_start_readers_while_an_earlier_departed_node_still_runs() {
        let (mut holder, node_a, home) = passing_holder("departed-two", LINK_VERSION);
        let req = StartRequest {
            agent: "a-1".into(),
            argv: vec!["/bin/sh".into(), "-c".into(), "sleep 10".into()],
            cwd: Some(home.to_string_lossy().into_owned()),
            env: Vec::new(),
            env_remove: Vec::new(),
            cols: 80,
            rows: 24,
            cpu_seconds: None,
            memory_bytes: None,
        };
        let mut node_a = node_a;
        write_frame(&mut node_a, &Request::Start(req).encode(), None).expect("start");
        assert_eq!(holder.serve_node(), Some(false));
        let _ = read_frame(&mut node_a, Duration::from_secs(5)).expect("started");
        // Node A's link drops while its process (this test process) runs: it still holds its copy of the terminal.
        drop(node_a);
        holder.detach();
        assert!(holder.agents[0].reader.is_none(), "node A may still read");

        // Node B connects and its process has ended; its link then drops through the real `detach`.
        let mut child = std::process::Command::new("/bin/sh")
            .args(["-c", "sleep 5"])
            .spawn()
            .expect("spawn");
        let child_pid = child.id();
        let child_start = agora_platform::process_start_time(child_pid).expect("start time");
        let child_watch = ProcessWatch::open(child_pid, child_start).expect("watch");
        let _ = child.kill();
        let _ = child.wait();
        let _b = agora_platform::local_connect(&socket_path(&home)).expect("connect");
        let stream = holder.listener.accept().expect("accept");
        holder.node = Some(Node {
            stream,
            version: LINK_VERSION,
            watch: child_watch,
            attached: false,
            made: Vec::new(),
        });
        holder.detach();
        assert!(
            holder.agents[0].reader.is_none(),
            "a reader started although node A still runs and may read the same terminal"
        );
        holder.end_agents();
        drop(holder);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[cfg(unix)]
    #[test]
    fn an_ended_departed_node_does_not_start_readers_while_another_node_is_connected() {
        let (mut holder, node, home) = passing_holder("departed-ends-connected", LINK_VERSION);
        let req = StartRequest {
            agent: "a-1".into(),
            argv: vec!["/bin/sh".into(), "-c".into(), "sleep 10".into()],
            cwd: Some(home.to_string_lossy().into_owned()),
            env: Vec::new(),
            env_remove: Vec::new(),
            cols: 80,
            rows: 24,
            cpu_seconds: None,
            memory_bytes: None,
        };
        let mut node = node;
        write_frame(&mut node, &Request::Start(req).encode(), None).expect("start");
        assert_eq!(holder.serve_node(), Some(false));
        let _ = read_frame(&mut node, Duration::from_secs(5)).expect("started");
        // An earlier node whose link dropped and whose process has now ended, while the connected node holds the terminal.
        let mut child = std::process::Command::new("/bin/sh")
            .args(["-c", "sleep 5"])
            .spawn()
            .expect("spawn");
        let child_start = agora_platform::process_start_time(child.id()).expect("start time");
        let earlier = ProcessWatch::open(child.id(), child_start).expect("watch");
        let _ = child.kill();
        let _ = child.wait();
        holder.departed.push(earlier);
        assert!(holder.node.is_some());
        let _ = holder.tick();
        assert!(
            holder.agents[0].reader.is_none(),
            "the holder started a reader beside the node that is connected and reads the terminal itself"
        );
        holder.end_agents();
        drop(holder);
        let _ = std::fs::remove_dir_all(&home);
    }

    /// A node that connects takes over from the one before it, but a node that left while its process still runs stays watched (it may
    /// still read the terminals), and one whose process has ended is let go: the holder reads none until every watched process has ended
    /// (F2762). Through the real `admit_connection`, which the other tests of this kind do not reach (their `admit` hook admits no one).
    #[cfg(unix)]
    #[test]
    fn a_node_that_connects_keeps_the_departed_nodes_that_still_run_and_drops_those_that_ended() {
        let me = std::process::id();
        let mine = agora_platform::process_start_time(me).unwrap();
        let home = std::env::temp_dir().join(format!("agora-hold-departed-connect-{me}"));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        let mut holder = Holder::open(&home, Box::new(move |_| Some(mine))).unwrap();
        // One departed node whose process runs (this one), and one whose process has ended.
        holder.departed.push(ProcessWatch::open(me, mine).unwrap());
        let mut child = std::process::Command::new("/bin/sh")
            .args(["-c", "sleep 5"])
            .spawn()
            .unwrap();
        let child_start = agora_platform::process_start_time(child.id()).unwrap();
        holder
            .departed
            .push(ProcessWatch::open(child.id(), child_start).unwrap());
        let _ = child.kill();
        let _ = child.wait();
        assert_eq!(holder.departed.len(), 2);

        let socket = socket_path(&home);
        let node = std::thread::spawn(move || {
            agora_node::holder_link::Client::connect_with_version(&socket, LINK_VERSION)
        });
        let until = std::time::Instant::now() + Duration::from_secs(10);
        while holder.node.is_none() && std::time::Instant::now() < until {
            holder.accept();
            std::thread::sleep(Duration::from_millis(10));
        }
        let got = node.join().unwrap();
        assert!(got.is_ok(), "{:?}", got.err());
        assert!(holder.node.is_some(), "the node was not taken up");
        assert_eq!(
            holder.departed.len(),
            1,
            "the ended node is let go and the running one stays watched"
        );
        assert!(!holder.departed[0].ended());
        drop(holder);
        let _ = std::fs::remove_dir_all(&home);
    }
}

/// ADR-0160 Amendment D (t-11636 slice 3): the Windows holder's kept start, in one process (this test is the node; its token comes
/// from `agora_platform::token_for_tests`, restricted as the node makes one). agent-249's points are named where they are tested.
#[cfg(all(test, windows))]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod kept_tests {
    use super::*;
    use agora_node::holder_link::{socket_path, LINK_VERSION_KEPT};

    /// Only this module is serialized. Other threads can reuse a closed handle number immediately.
    static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// A separate reference to the original object, held only for the test's comparison.
    struct Witness(u64, std::os::windows::io::OwnedHandle);

    impl Witness {
        fn new(value: u64) -> Self {
            use std::os::windows::io::BorrowedHandle;
            // SAFETY: each call borrows a live handle created by this test before handing it off.
            let original = unsafe { BorrowedHandle::borrow_raw(value as usize as _) };
            let witness = Self(value, original.try_clone_to_owned().unwrap());
            assert!(witness.still_open());
            witness
        }

        fn still_open(&self) -> bool {
            use std::os::windows::io::AsRawHandle;
            agora_platform::same_object_for_tests(self.0, self.1.as_raw_handle() as u64)
        }
    }

    fn one_at_a_time() -> std::sync::MutexGuard<'static, ()> {
        ONE_AT_A_TIME
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn home(tag: &str) -> PathBuf {
        let home = std::env::temp_dir().join(format!("agora-kept-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        home
    }

    /// A node connects, of link version 8, attached.
    fn connect(holder: &mut Holder, home: &Path) -> LocalStream {
        let node = agora_platform::local_connect(&socket_path(home)).unwrap();
        let end = Instant::now() + Duration::from_secs(5);
        let stream = loop {
            match holder.listener.accept() {
                Ok(s) => break s,
                Err(_) if Instant::now() < end => std::thread::sleep(Duration::from_millis(10)),
                Err(e) => panic!("accept: {e}"),
            }
        };
        let me = std::process::id();
        holder.node = Some(Node {
            stream,
            version: LINK_VERSION_KEPT,
            watch: ProcessWatch::open(me, agora_platform::process_start_time(me).unwrap()).unwrap(),
            attached: true,
            made: Vec::new(),
        });
        node
    }

    fn ask(holder: &mut Holder, node: &mut LocalStream, request: &Request) -> Reply {
        write_frame(node, &request.encode(), None).unwrap();
        assert_eq!(holder.serve_node(), Some(false));
        let (payload, _) = read_frame(node, Duration::from_secs(10)).unwrap().unwrap();
        Reply::decode(&payload).unwrap()
    }

    fn env() -> Vec<(String, String)> {
        std::env::vars().collect()
    }

    fn on_pipes(id: &str, script: &str) -> Request {
        Request::StartKept {
            start: KeptStart::Pipes(StartPipeRequest {
                agent: id.into(),
                argv: vec!["cmd.exe".into(), "/d".into(), "/c".into(), script.into()],
                cwd: None,
                env: env(),
            }),
            token: agora_platform::token_for_tests().unwrap(),
        }
    }

    fn on_terminal(id: &str, script: &str) -> Request {
        Request::StartKept {
            start: KeptStart::Terminal {
                start: StartRequest {
                    agent: id.into(),
                    argv: vec!["cmd.exe".into(), "/d".into(), "/c".into(), script.into()],
                    env: env(),
                    cols: 80,
                    rows: 24,
                    ..StartRequest::default()
                },
                pass_env: None,
            },
            token: agora_platform::token_for_tests().unwrap(),
        }
    }

    /// The pid a `SpawnedKept` names, checked to be one, with the reference it carries.
    fn spawned(reply: Reply, id: &str) -> (u32, Vec<u8>) {
        match reply {
            Reply::SpawnedKept {
                agent,
                pid,
                job_name,
                terminal,
                ..
            } => {
                assert_eq!(agent, id);
                assert!(
                    agora_node::holder_link::kept_job_name_fits(job_name.as_str()),
                    "{}",
                    job_name.as_str()
                );
                (pid, terminal)
            }
            other => panic!("not SpawnedKept: {other:?}"),
        }
    }

    /// Whether the process `pid` ends within `ms`.
    fn ends(pid: u32, ms: u64) -> bool {
        let Some(start) = agora_platform::process_start_time(pid) else {
            return true;
        };
        ProcessWatch::open(pid, start).map_or(true, |w| w.wait(Duration::from_millis(ms)))
    }

    /// Points 1 and 8: a kept agent on pipes runs once kept, its output comes through the pipe frames, and a link that closes then
    /// leaves it running and held.
    #[test]
    fn a_kept_agent_on_pipes_runs_and_outlives_its_link() {
        let _one = one_at_a_time();
        let home = home("pipes");
        let mut holder = Holder::open(&home, Box::new(|_| None)).unwrap();
        let mut node = connect(&mut holder, &home);
        let (pid, terminal) = spawned(
            ask(
                &mut holder,
                &mut node,
                &on_pipes("k1", "echo kept& ping -n 30 127.0.0.1 >nul"),
            ),
            "k1",
        );
        assert!(terminal.is_empty());
        assert_eq!(
            ask(&mut holder, &mut node, &Request::List),
            Reply::Agents(Vec::new()),
            "a start is in no list"
        );
        assert!(!ends(pid, 300), "suspended, not ended");
        assert_eq!(
            ask(
                &mut holder,
                &mut node,
                &Request::Keep { agent: "k1".into() }
            ),
            Reply::Ok
        );
        let end = Instant::now() + Duration::from_secs(15);
        let mut out: Vec<Vec<u8>> = Vec::new();
        while !String::from_utf8_lossy(&out.concat()).contains("kept") {
            assert!(Instant::now() < end, "its output came");
            if let Reply::PipeData(d) = ask(
                &mut holder,
                &mut node,
                &Request::PipeRead { agent: "k1".into() },
            ) {
                out.extend(d.fresh);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        holder.detach();
        assert!(!ends(pid, 500), "a kept agent outlives its node's link");
        assert!(holder.pipes.iter().any(|p| p.id == "k1"));
        let _ = holder.pipes[0].proc.signal(HeldSignal::Kill);
        assert!(ends(pid, 10_000));
        drop(holder);
        let _ = std::fs::remove_dir_all(&home);
    }

    /// N5: a kept terminal agent on a real pseudo-console carries a reference, runs once kept, and its exit code is listed.
    #[test]
    fn a_kept_terminal_agent_runs_on_its_console_once_kept() {
        let _one = one_at_a_time();
        let home = home("term");
        let mut holder = Holder::open(&home, Box::new(|_| None)).unwrap();
        let mut node = connect(&mut holder, &home);
        let (_pid, terminal) = spawned(
            ask(
                &mut holder,
                &mut node,
                &on_terminal("t1", "echo hi& exit 3"),
            ),
            "t1",
        );
        assert_eq!(terminal.len(), 17, "a terminal reference");
        // The node's copies of the terminal's two ends: imported once, so they are closed with it.
        drop(agora_platform::TerminalHandle::import(&terminal).unwrap());
        assert_eq!(
            ask(
                &mut holder,
                &mut node,
                &Request::Keep { agent: "t1".into() }
            ),
            Reply::Ok
        );
        let end = Instant::now() + Duration::from_secs(15);
        loop {
            holder.reap();
            let a = &holder.agents[0];
            if let AgentState::Exited { code, .. } = a.state() {
                assert_eq!(code, Some(3));
                break;
            }
            assert!(Instant::now() < end, "it ends");
            std::thread::sleep(Duration::from_millis(50));
        }
        drop(holder);
        let _ = std::fs::remove_dir_all(&home);
    }

    /// Points 1, 4 and 9: an unkept start ends when its link closes, on `Stop`, and at the timeout; each time its id and its room are
    /// free again.
    #[test]
    fn an_unkept_start_ends_on_link_close_stop_and_timeout_and_frees_its_id() {
        let _one = one_at_a_time();
        let home = home("unkept");
        let mut holder = Holder::open(&home, Box::new(|_| None)).unwrap();
        let mut node = connect(&mut holder, &home);
        let script = "ping -n 30 127.0.0.1 >nul";
        let (pid, _) = spawned(ask(&mut holder, &mut node, &on_pipes("u1", script)), "u1");
        holder.detach();
        assert!(ends(pid, 10_000), "the link closed before Keep");
        assert!(holder.kept.is_empty() && !holder.taken("u1"));
        let mut node = connect(&mut holder, &home);
        let (pid, _) = spawned(ask(&mut holder, &mut node, &on_pipes("u1", script)), "u1");
        let stopped = ask(
            &mut holder,
            &mut node,
            &Request::Stop {
                agent: "u1".into(),
                force: false,
            },
        );
        assert_eq!(stopped, Reply::Ok);
        assert!(ends(pid, 10_000), "stopped before Keep");
        let (pid, _) = spawned(ask(&mut holder, &mut node, &on_pipes("u1", script)), "u1");
        holder.kept[0].since = Instant::now() - KEPT_START_TIMEOUT - Duration::from_secs(1);
        holder.reap();
        assert!(ends(pid, 10_000), "the timeout passed");
        assert!(holder.kept.is_empty() && holder.has_room());
        // agent-249's Q3: a `Keep` that comes after the timeout is answered as for an id nobody knows.
        assert_eq!(
            ask(
                &mut holder,
                &mut node,
                &Request::Keep { agent: "u1".into() }
            ),
            Reply::Refused {
                code: Refusal::UnknownAgent,
                holder_version: LINK_VERSION
            }
        );
        let (pid, _) = spawned(ask(&mut holder, &mut node, &on_pipes("u1", script)), "u1");
        assert_eq!(
            ask(&mut holder, &mut node, &on_pipes("u1", script)),
            Reply::Refused {
                code: Refusal::AgentExists,
                holder_version: LINK_VERSION
            },
            "a starting id is taken"
        );
        drop(holder);
        assert!(
            ends(pid, 10_000),
            "a holder that goes ends what it did not keep"
        );
        let _ = std::fs::remove_dir_all(&home);
    }

    /// Point 5 and Q4: the token is closed once on every way out of a start that took it (a start made, `AgentExists`, room), and a
    /// value that is no token is never closed (it may be a handle the holder holds for something else).
    #[test]
    fn the_token_is_closed_on_every_path_that_took_it_and_never_otherwise() {
        let _one = one_at_a_time();
        use std::os::windows::io::AsRawHandle;
        let home = home("tokens");
        let mut holder = Holder::open(&home, Box::new(|_| None)).unwrap();
        let mut node = connect(&mut holder, &home);
        let with = |id: &str, token: u64| {
            let Request::StartKept { start, .. } = on_pipes(id, "ping -n 30 127.0.0.1 >nul") else {
                unreachable!()
            };
            Request::StartKept { start, token }
        };
        let t = agora_platform::token_for_tests().unwrap();
        let token = Witness::new(t);
        let (pid, _) = spawned(ask(&mut holder, &mut node, &with("c1", t)), "c1");
        assert!(!token.still_open(), "closed once the process exists");
        let t = agora_platform::token_for_tests().unwrap();
        let token = Witness::new(t);
        assert!(matches!(
            ask(&mut holder, &mut node, &with("c1", t)),
            Reply::Refused {
                code: Refusal::AgentExists,
                ..
            }
        ));
        assert!(!token.still_open(), "closed on AgentExists");
        holder.capacity = holder.kept.len();
        let t = agora_platform::token_for_tests().unwrap();
        let token = Witness::new(t);
        assert!(matches!(
            ask(&mut holder, &mut node, &with("c2", t)),
            Reply::Refused {
                code: Refusal::Failed,
                ..
            }
        ));
        assert!(!token.still_open(), "closed when there is no room");
        holder.capacity = MAX_HELD_AGENTS;
        let file = std::fs::File::create(home.join("not-a-token")).unwrap();
        let v = file.as_raw_handle() as u64;
        write_frame(&mut node, &with("c3", v).encode(), None).unwrap();
        assert_eq!(holder.serve_node(), Some(false));
        assert!(holder.node.is_none(), "the link closed");
        assert!(
            agora_platform::handle_is_open_for_tests(v),
            "a value that is no token is never closed"
        );
        drop(file);
        assert!(ends(pid, 10_000), "the closed link ended the unkept start");
        drop(holder);
        let _ = std::fs::remove_dir_all(&home);
    }

    /// Decision 6: a token value that is not a primary token closes the link, and nothing starts.
    #[test]
    fn a_kept_start_with_no_token_closes_the_link() {
        let _one = one_at_a_time();
        let home = home("token");
        let mut holder = Holder::open(&home, Box::new(|_| None)).unwrap();
        let mut node = connect(&mut holder, &home);
        let Request::StartKept { start, .. } = on_pipes("b1", "exit 0") else {
            unreachable!()
        };
        write_frame(
            &mut node,
            &Request::StartKept {
                start,
                token: 0x1234,
            }
            .encode(),
            None,
        )
        .unwrap();
        assert_eq!(holder.serve_node(), Some(false));
        assert!(holder.node.is_none() && holder.kept.is_empty());
        drop(holder);
        let _ = std::fs::remove_dir_all(&home);
    }

    /// Point 2: a `SpawnedKept` that cannot be written ends the start (and closes the node's copies) and drops the link.
    #[test]
    fn a_kept_start_whose_answer_cannot_go_ends() {
        let _one = one_at_a_time();
        let home = home("lost");
        let mut holder = Holder::open(&home, Box::new(|_| None)).unwrap();
        let node = connect(&mut holder, &home);
        drop(node);
        let Request::StartKept { start, token } = on_pipes("l1", "ping -n 30 127.0.0.1 >nul")
        else {
            unreachable!()
        };
        holder.start_kept(start, token);
        assert!(holder.node.is_none() && holder.kept.is_empty());
        drop(holder);
        let _ = std::fs::remove_dir_all(&home);
    }

    // ----- t-11636 slice 4a: the node's half, through `agora_node::holder_link::Client` -----

    use agora_node::holder_link::{Client, KeptSpawn, LinkError, LINK_VERSION_CONFINED};

    /// The node's start request for agent `id`, a terminal agent running `script`.
    fn kept_request(id: &str, script: &str) -> StartRequest {
        StartRequest {
            agent: id.into(),
            argv: vec!["cmd.exe".into(), "/d".into(), "/c".into(), script.into()],
            env: env(),
            cols: 80,
            rows: 24,
            ..StartRequest::default()
        }
    }

    /// Runs `node` on a thread of its own, as a node connected at link `version` with the holder's process pinned (`ProcessWatch`
    /// and its start time, as a `HolderSession` has them), while this thread is the holder, serving until `node` returns.
    fn with_node<R: Send + 'static>(
        tag: &str,
        version: u16,
        node: impl FnOnce(&mut Client, &ProcessWatch, u64) -> R + Send + 'static,
    ) -> R {
        let home = home(tag);
        let me = std::process::id();
        let mine = agora_platform::process_start_time(me).unwrap();
        let mut holder = Holder::open(&home, Box::new(move |_| Some(mine))).unwrap();
        let socket = socket_path(&home);
        let run = std::thread::spawn(move || {
            let mut c = Client::connect_with_version(&socket, version).unwrap();
            assert!(c.attach().unwrap().is_empty());
            let watch = ProcessWatch::open(c.holder_pid, c.holder_start).unwrap();
            let start = c.holder_start;
            node(&mut c, &watch, start)
        });
        while !run.is_finished() {
            holder.tick();
        }
        let r = run.join().unwrap();
        drop(holder);
        let _ = std::fs::remove_dir_all(&home);
        r
    }

    /// Whether the holder's list shows `id` ended with `code`, within 15 s.
    fn ends_with(c: &mut Client, id: &str, code: i32) -> bool {
        let end = Instant::now() + Duration::from_secs(15);
        while Instant::now() < end {
            let listed = c.list().unwrap();
            if let Some(a) = listed.iter().find(|a| a.agent == id) {
                if let AgentState::Exited { code: got, .. } = a.state {
                    return got == Some(code);
                }
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    }

    /// Slice 4a: a kept terminal start, all the way through the node's client: the token pushed with the least rights an agent can
    /// start with (agent-249's S4a point 1: a real start, not a mask test), the answer's process and job imported by kind, decision 2's
    /// check passing on them, both copies closed right after it, then `Keep`, and the agent runs on its console (its exit code listed).
    #[test]
    fn the_node_starts_checks_and_keeps_a_kept_terminal_agent() {
        let _one = one_at_a_time();
        let (closed, kept_ended) = with_node("node-keeps", LINK_VERSION_KEPT, |c, watch, start| {
            let token = agora_platform::HolderToken::for_tests(watch).unwrap();
            let pushed = token.push(watch, start).unwrap();
            let request = kept_request("n1", "exit 3");
            let spawn: KeptSpawn = c.start_kept(&request, None, pushed).unwrap();
            assert!(spawn.pid != 0);
            assert!(agora_node::holder_link::kept_job_name_fits(&spawn.job_name));
            spawn.copies.check(token.planned()).unwrap();
            let (p, j) = spawn.copies.values_for_tests();
            let copies = (Witness::new(p), Witness::new(j));
            drop(spawn.copies);
            let closed = !copies.0.still_open() && !copies.1.still_open();
            drop(copies);
            c.keep_kept("n1").unwrap();
            drop(spawn.terminal);
            (closed, ends_with(c, "n1", 3))
        });
        assert!(
            closed,
            "the process and job copies are closed right after the check"
        );
        assert!(kept_ended, "the kept agent ran and its exit code is listed");
    }

    /// Slice 4a: a start whose check fails is ended by the node (`Stop`): its process ends, and a `Keep` for it afterwards is
    /// `UnknownAgent` (agent-249's S4b point 5 rests on this).
    #[test]
    fn a_kept_start_the_node_refuses_is_ended_and_cannot_be_kept() {
        let _one = one_at_a_time();
        with_node("node-refuses", LINK_VERSION_KEPT, |c, watch, start| {
            let token = agora_platform::HolderToken::for_tests(watch).unwrap();
            let request = kept_request("n2", "ping -n 30 127.0.0.1 >nul");
            let spawn = c
                .start_kept(&request, None, token.push(watch, start).unwrap())
                .unwrap();
            let other = ["S-1-5-21-1-2-3-4".to_string(), "S-1-1-0".into()];
            let refused = spawn.copies.check(&other).unwrap_err();
            assert_eq!(refused.kind(), std::io::ErrorKind::PermissionDenied);
            assert_eq!(refused.to_string(), "RestrictingSids");
            let pid = spawn.pid;
            drop(spawn);
            c.stop("n2", true).unwrap();
            assert!(ends(pid, 10_000), "the refused start ends");
            let keep = c.keep_kept("n2");
            assert!(
                matches!(keep, Err(LinkError::Refused(Refusal::UnknownAgent, _))),
                "{keep:?}"
            );
        });
    }

    /// Slice 4a, Amendment D decision 7 (the node's side): a token whose frame never went out (a link below version 8 is sent none) is
    /// closed in the holder again; the node sends nothing.
    #[test]
    fn a_token_whose_frame_never_goes_is_closed_in_the_holder() {
        let _one = one_at_a_time();
        let (refused, open) = with_node("node-unsent", LINK_VERSION_CONFINED, |c, watch, start| {
            let token = agora_platform::HolderToken::for_tests(watch).unwrap();
            let pushed = token.push(watch, start).unwrap();
            let value = pushed.value();
            // This process is the holder here: the copy is in its own table until the refusal closes it.
            assert!(agora_platform::handle_is_open_for_tests(value));
            let r = c.start_kept(&kept_request("n3", "exit 0"), None, pushed);
            (
                matches!(r, Err(LinkError::Refused(Refusal::BadRequest, _))),
                agora_platform::handle_is_open_for_tests(value),
            )
        });
        assert!(refused, "a link below version 8 is refused without a frame");
        assert!(!open, "the copy is closed in the holder again");
    }

    /// A holder for one start, faked on the link a real holder took up (its hello and proof): this thread reads the `StartKept`, makes
    /// the real suspended start, and answers what `answer` makes of a true `SpawnedKept`. It then answers a `Stop` for the agent `Ok`
    /// if one comes. Returns the node's result, the values the export put in the node's table, the token value the frame named, and
    /// whether a `Stop` came.
    struct Faked {
        result: Result<(u32, (u64, u64)), String>,
        copies: Option<(Witness, Witness)>,
        process: u64,
        job: u64,
        token: u64,
        stopped: bool,
    }

    fn fake_holder(
        tag: &str,
        refusal: Option<Refusal>,
        answer: impl FnOnce(Reply) -> Reply,
    ) -> Faked {
        let home = home(tag);
        let me = std::process::id();
        let mine = agora_platform::process_start_time(me).unwrap();
        let mut holder = Holder::open(&home, Box::new(move |_| Some(mine))).unwrap();
        let socket = socket_path(&home);
        let run = std::thread::spawn(move || {
            let mut c = Client::connect_with_version(&socket, LINK_VERSION_KEPT).unwrap();
            let watch = ProcessWatch::open(c.holder_pid, c.holder_start).unwrap();
            let token = agora_platform::HolderToken::for_tests(&watch).unwrap();
            let pushed = token.push(&watch, c.holder_start).unwrap();
            c.start_kept(
                &kept_request("f1", "ping -n 30 127.0.0.1 >nul"),
                None,
                pushed,
            )
            .map(|s| (s.pid, s.copies.values_for_tests()))
            .map_err(|e| format!("{e:?}"))
        });
        let until = Instant::now() + Duration::from_secs(10);
        while holder.node.is_none() && Instant::now() < until {
            holder.accept();
            std::thread::sleep(Duration::from_millis(10));
        }
        let mut node = holder.node.take().unwrap();
        let stream = &mut node.stream;
        let (payload, _) = read_frame(stream, Duration::from_secs(10))
            .unwrap()
            .unwrap();
        let Ok(Request::StartKept {
            start: KeptStart::Terminal { start, .. },
            token,
        }) = Request::decode(&payload)
        else {
            panic!("not a StartKept");
        };
        let mut faked = Faked {
            result: Err(String::new()),
            copies: None,
            process: 0,
            job: 0,
            token,
            stopped: false,
        };
        let suspended;
        if let Some(code) = refusal {
            suspended = None;
            refuse(stream, code);
        } else {
            let s = agora_platform::SuspendedStart::terminal(
                &pty_config(&start, None),
                agora_platform::KeptToken::import(token).unwrap(),
            )
            .unwrap();
            let export = s.export_to(&node.watch).unwrap();
            faked.process = export.process();
            faked.job = export.job();
            faked.copies = Some((Witness::new(faked.process), Witness::new(faked.job)));
            let true_answer = Reply::SpawnedKept {
                agent: start.agent.clone(),
                pid: s.pid(),
                process: export.process(),
                job: export.job(),
                job_name: s.job_name().into(),
                terminal: export.terminal(),
            };
            write_frame(stream, &answer(true_answer).encode(), None).unwrap();
            export.delivered();
            suspended = Some(s);
            if let Ok(Some((payload, _))) = read_frame(stream, Duration::from_secs(10)) {
                if let Ok(Request::Stop { agent, .. }) = Request::decode(&payload) {
                    faked.stopped = agent == "f1";
                    write_frame(stream, &Reply::Ok.encode(), None).unwrap();
                }
            }
        }
        faked.result = run.join().unwrap();
        drop(suspended);
        drop(node);
        drop(holder);
        let _ = std::fs::remove_dir_all(&home);
        faked
    }

    fn spawned_parts(
        reply: Reply,
    ) -> (
        String,
        u32,
        u64,
        u64,
        agora_node::holder_link::LinkJobName,
        Vec<u8>,
    ) {
        match reply {
            Reply::SpawnedKept {
                agent,
                pid,
                process,
                job,
                job_name,
                terminal,
            } => (agent, pid, process, job, job_name, terminal),
            other => panic!("{other:?}"),
        }
    }

    /// Slice 4a (agent-249's S4a point 3, and S2 N1): an answer for another agent, without a terminal reference, or with one that does
    /// not import is `Malformed`; the node closes the copies it verified and ends the start it asked for with `Stop` first. One with a
    /// job name that is not a kept job's does not decode: `Malformed` before any value is read, so nothing is closed and no `Stop` is
    /// sent (the link closes, which ends the start in a real holder).
    #[test]
    fn a_kept_answer_that_does_not_fit_closes_the_copies_and_ends_the_start() {
        let _one = one_at_a_time();
        type Change = fn(Reply) -> Reply;
        let changes: [(&str, Change); 3] = [
            ("another agent", |r| {
                let (_, pid, process, job, job_name, terminal) = spawned_parts(r);
                Reply::SpawnedKept {
                    agent: "f2".into(),
                    pid,
                    process,
                    job,
                    job_name,
                    terminal,
                }
            }),
            ("no terminal for a terminal agent", |r| {
                let (agent, pid, process, job, job_name, _) = spawned_parts(r);
                Reply::SpawnedKept {
                    agent,
                    pid,
                    process,
                    job,
                    job_name,
                    terminal: Vec::new(),
                }
            }),
            ("a terminal that does not import", |r| {
                let (agent, pid, process, job, job_name, _) = spawned_parts(r);
                Reply::SpawnedKept {
                    agent,
                    pid,
                    process,
                    job,
                    job_name,
                    terminal: vec![0; 17],
                }
            }),
        ];
        let f = fake_holder("misfit-name", None, |r| {
            let (agent, pid, process, job, _, terminal) = spawned_parts(r);
            Reply::SpawnedKept {
                agent,
                pid,
                process,
                job,
                job_name: "Local\\agora-keep-0".into(),
                terminal,
            }
        });
        assert!(
            f.result.as_ref().is_err_and(|e| e.contains("Malformed")),
            "{:?}",
            f.result
        );
        assert!(!f.stopped);
        assert!(
            agora_platform::handle_is_open_for_tests(f.process)
                && agora_platform::handle_is_open_for_tests(f.job),
            "values of a frame that did not decode are never closed"
        );
        close_for_test(f.process);
        close_for_test(f.job);
        for (what, change) in changes {
            let f = fake_holder("misfit", None, change);
            assert!(
                f.result.as_ref().is_err_and(|e| e.contains("Malformed")),
                "{what}: {:?}",
                f.result
            );
            assert!(f.stopped, "{what}: the start is ended with Stop");
            let (process, job) = f.copies.unwrap();
            assert!(
                !process.still_open() && !job.still_open(),
                "{what}: the verified copies are closed"
            );
        }
    }

    /// Slice 4a (agent-249's decision-6 rule): close exactly what was verified. A job value that is no job the process is in (here a
    /// file the node holds) is refused, the process value closed, and the file still open; with a bad process value nothing is
    /// closed. No `Stop` follows: the link is closed (`Malformed`), which ends the start in a real holder.
    #[test]
    fn kept_handles_that_fail_their_kind_close_only_what_was_verified() {
        let _one = one_at_a_time();
        let file = std::fs::File::open(std::env::current_exe().unwrap()).unwrap();
        let other = {
            use std::os::windows::io::AsRawHandle;
            file.as_raw_handle() as u64
        };
        let f = fake_holder("kind-job", None, move |r| {
            let (agent, pid, process, _, job_name, terminal) = spawned_parts(r);
            Reply::SpawnedKept {
                agent,
                pid,
                process,
                job: other,
                job_name,
                terminal,
            }
        });
        assert!(
            f.result.as_ref().is_err_and(|e| e.contains("kept handles")),
            "{:?}",
            f.result
        );
        assert!(
            !f.copies.as_ref().unwrap().0.still_open(),
            "the verified process copy is closed"
        );
        assert!(
            agora_platform::handle_is_open_for_tests(other),
            "a value that failed is never closed"
        );
        // The real job copy was never named, so it stays (one leaked handle, accepted); closed here by the test.
        assert!(agora_platform::handle_is_open_for_tests(f.job));
        close_for_test(f.job);
        let f = fake_holder("kind-process", None, move |r| {
            let (agent, pid, _, job, job_name, terminal) = spawned_parts(r);
            Reply::SpawnedKept {
                agent,
                pid,
                process: other,
                job,
                job_name,
                terminal,
            }
        });
        assert!(
            f.result.as_ref().is_err_and(|e| e.contains("kept handles")),
            "{:?}",
            f.result
        );
        assert!(
            agora_platform::handle_is_open_for_tests(other),
            "a value that failed is never closed"
        );
        assert!(
            agora_platform::handle_is_open_for_tests(f.job),
            "an unverified job value is not closed"
        );
        close_for_test(f.job);
        close_for_test(f.process);
        drop(file);
    }

    /// Slice 4a, decision 7 (agent-249's S4a point 2): once the frame is out the token copy is the holder's; a holder that refuses
    /// closes it itself (slice 3's tests), so the node never closes it again. Here the faked holder refuses without closing it: the
    /// value stays open (the node did not touch it), and the test closes it.
    #[test]
    fn a_token_whose_frame_went_out_is_never_closed_by_the_node() {
        let _one = one_at_a_time();
        let f = fake_holder("sent", Some(Refusal::AgentExists), |r| r);
        assert!(
            f.result.as_ref().is_err_and(|e| e.contains("AgentExists")),
            "{:?}",
            f.result
        );
        assert!(agora_platform::handle_is_open_for_tests(f.token));
        close_for_test(f.token);
    }

    fn close_for_test(value: u64) {
        use std::os::windows::io::{FromRawHandle, OwnedHandle};
        // SAFETY: test only: a value this test knows to name a handle nothing else uses any more, closed once, here.
        drop(unsafe { OwnedHandle::from_raw_handle(value as usize as _) });
    }
}
