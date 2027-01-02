//! ADR-0079 W2 step 2: the node's use of its terminal holder (`agora hold`), so that agents outlive the node (Unix).
//!
//! The holder is the agent's parent and keeps its terminal; the node reads and writes the terminal itself, through the master the holder
//! handed over (`agora_platform::held_pty`), so no byte passes through the holder while the node is attached. What only a parent knows
//! (how the agent ended, a signal to its group) goes over the link ([`crate::holder_link`]). `docs/specs/holder-link.md` is the
//! specification.
//!
//! Everything here is behind a safe fallback: where there is no holder (not built, it cannot start, the link fails), [`HolderHub`]
//! says so and the supervisor runs the agent itself exactly as before. A holder is started by the first agent that needs one, never at
//! the node's start, so a node that never starts an agent never leaves an idle holder behind.

use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use agora_platform::{ExitStatus, HeldControl, HeldSignal, ProcessWatch, TerminalHandle};

use crate::holder_note::Place;

use crate::holder_link::{
    socket_in, AgentInfo, AgentState, Client, Held, LinkError, Refusal, LINK_VERSION_PIPES,
    MAX_FRAME,
};
pub use crate::holder_link::{HeldPipe, StartPipeRequest, StartRequest};

/// How long a start waits for a holder it started to listen. Together with [`BUSY_WAIT`] and [`ENDING_WAIT`] (a start whose holder
/// closed the link waits that long for it to end, #951) this bounds what a start can hold the supervisor for, once per [`BACKOFF`]
/// when the holder cannot be had.
const START_WAIT: Duration = Duration::from_secs(3);
/// How long a connection retries `Busy` (the holder has not noticed that the node before this one is gone).
const BUSY_WAIT: Duration = Duration::from_secs(1);
/// How long ending an agent through the holder waits for it to be collected.
const END_WAIT: Duration = Duration::from_secs(3);
/// How long a start that found the holder closing waits for its process to end (it ends right after it answered the release of its last
/// agent; a few milliseconds in practice).
const ENDING_WAIT: Duration = Duration::from_secs(1);
/// After a holder could not be started or reached, new agents run in the node for this long before it is tried again.
const BACKOFF: Duration = Duration::from_secs(30);
/// t-13472: how long a node's start waits in all for a holder that does not answer, while an agent of its own runs in it. Asked beside
/// Git's answers about the projects ([`crate::git::CHECKOUTS_WAIT`]), never after them, so the two together take no longer than one.
pub(crate) const START_ANSWER_WAIT: Duration = Duration::from_secs(30);
/// And never past this long after the node began: a new release that does not say it is up within 60 s is put back.
pub(crate) const START_ANSWER_END: Duration = Duration::from_secs(40);
/// An answer that took this long is noted in the log (t-13472).
const SLOW_ANSWER: Duration = Duration::from_secs(3);

/// Where the node's holder lives and how to start it.
#[derive(Debug, Clone)]
pub struct HolderSetup {
    /// The Agora home (the holder's socket is `<home>/run/hold.sock`).
    pub home: PathBuf,
    /// The `agora` binary: `agora hold --home <home>` is the holder.
    pub exe: PathBuf,
}

/// The function that asked, out of its closure's type name (`..::AgentLink::resize::{{closure}}`): for the log only.
fn request_name(closure: &'static str) -> &'static str {
    closure
        .rsplit("::")
        .find(|part| !part.starts_with('{'))
        .unwrap_or("?")
}

/// t-13472: the log line for a holder that was slow to answer (its agents are all lost once it is slower than the link waits), or
/// `None`. Never an agent's name or anything of the request.
fn late_line(what: &str, took: Duration, failed: Option<&LinkError>) -> Option<String> {
    let secs = took.as_secs_f32();
    match failed {
        Some(LinkError::Late(true)) => Some(format!(
            "holder: no answer to {what} within {secs:.1} s, its agents go on and the answer is waited for"
        )),
        Some(LinkError::Io(e))
            if matches!(
                e.kind(),
                io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
            ) =>
        {
            Some(format!(
                "holder: no answer to {what} within {secs:.1} s, the link is given up"
            ))
        }
        _ if took >= SLOW_ANSWER => Some(format!("holder: slow, {what} took {secs:.1} s")),
        _ => None,
    }
}

/// ADR-0202 decision 1: the link, or what is kept while the holder owes an answer. One lock owns both, so a request that waited for
/// the link finds it away and never becomes a second owed answer.
#[derive(Default)]
struct Link {
    /// `None` while [`HolderSession::wait_out`] has it (the holder is late), and once the link failed then.
    client: Option<Client>,
    /// Agents to end, or whose end is to be released, first thing when it answers: a cleanup that could not be asked.
    ends: Vec<String>,
    /// Lines the owed answer to a pipe read brought: the holder counts them as given.
    lines: std::collections::HashMap<String, crate::holder_link::PipeData>,
    /// Whether the holder took the line the owed answer was about.
    written: std::collections::HashMap<String, bool>,
    /// The last size asked for (Windows: only the holder can resize), sent when it answers.
    sizes: std::collections::HashMap<String, (u16, u16)>,
}

impl Link {
    fn owe_end(&mut self, agent: &str) {
        if !self.ends.iter().any(|a| a == agent) {
            self.ends.push(agent.to_owned());
        }
    }

    /// Drops what an owed answer brought for a run of `agent` that is over: its next run has the same id.
    fn forget_late(&mut self, agent: &str) {
        self.lines.remove(agent);
        self.written.remove(agent);
    }
}

/// How long the thread that waits for an owed answer waits at a time: after each it looks whether the node still uses the session.
const LATE_SLICE: Duration = Duration::from_millis(200);
/// The wait between two looks of a pipe agent's reader or writer while the holder is late.
const LATE_LOOK: Duration = Duration::from_millis(40);
/// How often one owed end is tried before it is left to the log.
const LATE_ENDS: u32 = 3;

/// One connection to the holder. Every call goes through one lock, and a failed link marks it broken for good: [`Self::gone`]. An
/// answer that is late is not a failed link (ADR-0202 decision 1): [`Self::late`].
pub struct HolderSession {
    link: Mutex<Link>,
    /// Since when the holder is late: written only by who holds `link`, and readable while a request still waits there.
    late_since: Mutex<Option<Instant>>,
    /// This session, for the thread that waits for an owed answer: it never keeps the session, and so the link, open by itself.
    me: std::sync::Weak<HolderSession>,
    checks: Arc<EndQueue>,
    watch: ProcessWatch,
    broken: AtomicBool,
    /// Test hook ([`HolderHub::lose_next_start_reply`]): the next start is made but its answer is lost.
    lose_reply: Arc<AtomicBool>,
    /// The holder's process, as the ledger records it (ADR-0079 decision 9).
    pub pid: u32,
    pub start: u64,
    /// ADR-0093: the holder keeps structured agents on pipes (it spoke link version 2 or later). An older holder does not, and is
    /// never sent what it cannot read.
    pub pipes: bool,
    /// ADR-0162 (b): the holder takes a login on a descriptor (it spoke link version 4 or later; [`login_route`]). An older one is
    /// sent a plain `Start` with the login in the environment instead.
    pub passing: bool,
    /// The link version agreed with the holder.
    pub link_version: u16,
    /// ADR-0160 Amendment A (t-6584 step 7): whether a macOS holder runs `StartConfined`, asked once ([`Client::runs_confined_start`]).
    runs_confined: std::sync::OnceLock<bool>,
    /// ADR-0160 Amendment B decision 2: this session has kept a confined terminal agent: a `StartConfined` it answered, or a held confined
    /// agent the node took up from its record after the fresh check. The evidence belongs to the session: a new session has none.
    confined_kept: AtomicBool,
    /// ADR-0079 Amendment B: the agents this node talks to through this session, each with when it began to (a count, all sessions
    /// together): [`HolderHub::holding`].
    mine: Mutex<std::collections::HashMap<String, u64>>,
    /// The agents a start of which was asked here, whatever was answered: when the link fails first, the holder may run one all the same
    /// ([`HolderHub::make_free`]).
    asked: Mutex<std::collections::HashSet<String>>,
    /// The holder kept no agent when this session began and none went to it yet: it ends only with a last agent, so the next one is its,
    /// whatever link version it speaks.
    unused: AtomicBool,
    /// Which of the home's two places the holder is in.
    place: Place,
    /// The node's home, where the keeper's note for `agora doctor` is left ([`crate::holder_note::note_no_confined_start`]).
    home: PathBuf,
}

/// ADR-0162 (b): how a login reaches an agent the holder starts, chosen from the link version agreed with the holder before any pipe
/// is made, so none is made only to be read back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginRoute {
    /// On an inherited descriptor ([`agora_platform::pass_bytes`] with the kind's descriptor variable, [`HolderSession::start_passing`]).
    Descriptor,
    /// In the agent's environment under the kind's own variable, as before ADR-0162: a holder from before link version 4 (one an update
    /// left running for its agents) takes no descriptor, and the agent stays held rather than move onto the node (ADR-0079). The start
    /// that takes this route logs `holder.pass_by_env` (step 2, no value), and `agora doctor` says it (`holder-link-legacy`) until
    /// that holder restarts (T29).
    Environment,
}

/// [`LoginRoute`] for a holder that agreed on `link_version`: a descriptor only where one can travel to the holder
/// ([`agora_platform::PASSES_DESCRIPTORS`]; a Windows holder of this build speaks version 4 too) and the holder takes one.
pub fn login_route(link_version: u16) -> LoginRoute {
    if agora_platform::PASSES_DESCRIPTORS && link_version >= crate::holder_link::LINK_VERSION_PASS {
        LoginRoute::Descriptor
    } else {
        LoginRoute::Environment
    }
}

/// A test seam, compiled into a debug build only (a release build has neither the variable's name nor the code that reads it):
/// with `AGORA_TEST_LOSE_KEEP_REPLY` set, every `Keep` the holder made is answered as a link that failed
/// (`crates/agora/tests/node_start_step.rs`).
#[cfg(debug_assertions)]
fn test_lose_keep_reply() -> bool {
    std::env::var_os("AGORA_TEST_LOSE_KEEP_REPLY").is_some()
}

/// The seam described above: never in a release build.
#[cfg(not(debug_assertions))]
fn test_lose_keep_reply() -> bool {
    false
}

/// What a late holder is as an [`io::Error`]: nothing else on the link gives this kind.
const LATE: io::ErrorKind = io::ErrorKind::ResourceBusy;

/// ADR-0202 decision 1: ends `agent` on the link that just answered, whatever became of it: still starting (in no list), running or
/// ended. `false` when it did not end in time.
fn end_owed(client: &mut Client, agent: &str) -> Result<bool, LinkError> {
    let settled = |r: Result<(), LinkError>| match r {
        Err(LinkError::Refused(..)) => Ok(()),
        other => other,
    };
    settled(client.stop(agent, true))?;
    let end = Instant::now() + END_WAIT;
    loop {
        match client.list()?.into_iter().find(|a| a.agent == agent) {
            None => return Ok(true),
            Some(AgentInfo {
                state: AgentState::Exited { .. },
                ..
            }) => return settled(client.release(agent)).map(|()| true),
            Some(_) if Instant::now() >= end => return Ok(false),
            Some(_) => std::thread::sleep(Duration::from_millis(30)),
        }
    }
}

fn to_io(e: LinkError) -> io::Error {
    match e {
        LinkError::Io(e) => e,
        LinkError::Late(_) => io::Error::from(LATE),
        other => io::Error::other(other.to_string()),
    }
}

impl HolderSession {
    /// Whether the holder is gone (its process ended or the link failed): nothing more can be asked of it (decision 8).
    /// The holder's process, pinned by its start time (t-11636 slice 4b: the kept start opens the holder's token through it).
    pub(crate) fn watch(&self) -> &ProcessWatch {
        &self.watch
    }

    pub fn gone(&self) -> bool {
        self.broken.load(Ordering::Acquire) || self.watch.ended()
    }

    fn link(&self) -> MutexGuard<'_, Link> {
        self.link.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// ADR-0202 decision 1: how long the holder has owed an answer; `None` while it answers. Its agents run on.
    pub fn late(&self) -> Option<Duration> {
        if self.gone() {
            return None;
        }
        self.late_since().map(|since| since.elapsed())
    }

    /// Asks the holder something small, so that one that does not answer is known to be late ([`Self::late`]). Waits for up to the link's
    /// 10 s then, and not at all once it is known. Never under the supervisor's lock.
    pub(crate) fn ask(&self) {
        let _ = self.call(|c| c.list());
    }

    fn late_since(&self) -> MutexGuard<'_, Option<Instant>> {
        self.late_since.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn call<R>(&self, f: impl FnOnce(&mut Client) -> Result<R, LinkError>) -> Result<R, LinkError> {
        self.call_on(&mut self.link(), f)
    }

    fn call_on<R>(
        &self,
        link: &mut Link,
        f: impl FnOnce(&mut Client) -> Result<R, LinkError>,
    ) -> Result<R, LinkError> {
        if self.gone() {
            return Err(LinkError::Closed);
        }
        let what = request_name(std::any::type_name_of_val(&f));
        let Some(client) = link.client.as_mut() else {
            return Err(LinkError::Late(false));
        };
        let asked = Instant::now();
        let r = f(client);
        if let Some(line) = late_line(what, asked.elapsed(), r.as_ref().err()) {
            crate::log_line!("{line}, holder_pid={}", self.pid);
        }
        match &r {
            Err(LinkError::Late(true)) => self.hand_over(link),
            Err(
                LinkError::Io(_)
                | LinkError::Closed
                | LinkError::Malformed(_)
                | LinkError::NotSent(_),
            ) => {
                // ADR-0160 Amendment A (agent-246's read of t-6584 step 4): the link is closed at once, not when the last holder of
                // this session lets go, so the holder sees its node gone (it ends what was starting) and the node's next session can
                // attach and end what it no longer tracks ([`HolderHub::session`]).
                self.broken.store(true, Ordering::Release);
                let _ = client.shutdown();
                // On Windows `shutdown` ends only this side: the holder sees the end, and takes the node's next link, when the handle closes.
                link.client = None;
            }
            _ => {}
        }
        r
    }

    /// ADR-0202 decision 1: the link goes to a thread of its own, which waits for the owed answer. Without a thread the link is given
    /// up, as it was for every late answer before.
    fn hand_over(&self, link: &mut Link) {
        let Some(client) = link.client.take() else {
            return;
        };
        *self.late_since() = Some(Instant::now());
        let me = self.me.clone();
        if std::thread::Builder::new()
            .name("held-late".into())
            .spawn(move || Self::wait_out(&me, client))
            .is_err()
        {
            // The closure, and the link in it, was dropped: closed.
            self.broken.store(true, Ordering::Release);
        }
    }

    /// Waits for the owed answer and settles it, then gives the link back. Ends, closing the link, when the holder ended, the link
    /// failed, or nobody uses the session any more.
    fn wait_out(me: &std::sync::Weak<Self>, mut client: Client) {
        let mut tries = 0;
        loop {
            let answer = client.read_owed(LATE_SLICE);
            let Some(session) = me.upgrade() else {
                return;
            };
            let failed = |e: LinkError| {
                crate::log_line!("holder: late, then {e}, holder_pid={}", session.pid);
                session.broken.store(true, Ordering::Release);
            };
            match answer {
                Ok(None) if session.watch.ended() => return failed(LinkError::Closed),
                Ok(None) => continue,
                Ok(Some(answer)) => {
                    let mut link = session.link();
                    match answer {
                        crate::holder_link::Late::Started(agent) => link.owe_end(&agent),
                        crate::holder_link::Late::Lines(agent, lines) => {
                            link.lines.insert(agent, lines);
                        }
                        crate::holder_link::Late::Written(agent, took) => {
                            link.written.insert(agent, took);
                        }
                        crate::holder_link::Late::Nothing => {}
                    }
                }
                Err(e) => return failed(e),
            }
            // Named, so the lock it may hold goes before the session does.
            let settled = session.settle(&mut client, &mut tries);
            match settled {
                // The link is given back under the same lock that saw nothing left to do.
                Ok(mut link) => {
                    let since = session.late_since().take();
                    let took = since.map_or(0.0, |s| s.elapsed().as_secs_f32());
                    link.client = Some(client);
                    drop(link);
                    crate::log_line!(
                        "holder: it answers again after {took:.1} s, holder_pid={}",
                        session.pid
                    );
                    return;
                }
                // Late again, over one of the ends: its answer is owed now.
                Err(LinkError::Late(_)) => {}
                Err(e) => return failed(e),
            }
        }
    }

    /// Asks what could not be asked while the holder was late: ends, then sizes. Returns the lock once nothing is left.
    fn settle(
        &self,
        client: &mut Client,
        tries: &mut u32,
    ) -> Result<MutexGuard<'_, Link>, LinkError> {
        loop {
            let mut link = self.link();
            if let Some(agent) = link.ends.first().cloned() {
                drop(link);
                let ended = end_owed(client, &agent);
                let late = matches!(ended, Err(LinkError::Late(_)));
                *tries += 1;
                match ended {
                    Ok(true) => {}
                    Err(e) if !late => return Err(e),
                    // Asked again: at once, or after the answer that is owed now.
                    _ if *tries < LATE_ENDS && late => return Err(LinkError::Late(true)),
                    _ if *tries < LATE_ENDS => continue,
                    // Named here, since nothing else follows it.
                    _ => crate::log_line!(
                        "holder: agent {agent} could not be ended after a late answer, holder_pid={}",
                        self.pid
                    ),
                }
                *tries = 0;
                let mut link = self.link();
                link.ends.retain(|a| *a != agent);
                link.forget_late(&agent);
                drop(link);
                if late {
                    return Err(LinkError::Late(true));
                }
                continue;
            }
            let Some(agent) = link.sizes.keys().next().cloned() else {
                return Ok(link);
            };
            let size = link.sizes.remove(&agent);
            drop(link);
            if let Some((cols, rows)) = size {
                match client.resize(&agent, cols, rows) {
                    // An agent that ended meanwhile has no size.
                    Ok(()) | Err(LinkError::Refused(..)) => {}
                    Err(e) => return Err(e),
                }
            }
        }
    }

    /// ADR-0202 decision 1: `agent` is to be ended (or its end released) when the late holder answers. `false` when it is not late:
    /// the caller asks it then.
    fn owe_end(&self, agent: &str) -> bool {
        let mut link = self.link();
        let late = link.client.is_none() && !self.gone();
        if late {
            link.owe_end(agent);
        }
        late
    }

    /// Notes the end of `agent` for later when `r` says that the holder is late.
    fn or_owe_end<R>(&self, agent: &str, r: Result<R, LinkError>) -> Result<R, LinkError> {
        if matches!(r, Err(LinkError::Late(_))) {
            self.owe_end(agent);
        }
        r
    }

    /// ADR-0160 Amendment A (t-6584 step 4): the holder runs a confined start's step: it spoke link version 7, on a system whose
    /// holder starts it.
    ///
    /// On macOS link version 7 alone proves nothing (agent-246's review of step 7): a holder from before step 7, kept running for its
    /// agents across a node update, negotiates 7 and answers every `StartConfined` `NotHere`. It is asked once, harmlessly
    /// ([`Client::runs_confined_start`]), and this is true only when it runs the start, so nothing that says confined agents are kept
    /// (the window's capability, the doctor) rests on the version.
    pub(crate) fn confined(&self) -> bool {
        self.link_version >= crate::holder_link::LINK_VERSION_CONFINED
            && agora_platform::CONFINED_START_THROUGH_HOLDER
            && (agora_platform::HOLDER_RUNS_STEP || self.runs_confined_start())
    }

    /// Whether a macOS holder runs `StartConfined` ([`Client::runs_confined_start`]), asked once. A modern holder answers the probe before
    /// it looks at its room, so even a full one says yes; only a definite answer is kept, and a link that failed is not cached as no.
    fn runs_confined_start(&self) -> bool {
        if let Some(known) = self.runs_confined.get() {
            return *known;
        }
        match self.call(|c| c.runs_confined_start()) {
            Ok(answer) => {
                let _ = self.runs_confined.set(answer);
                if !answer && self.link_version >= crate::holder_link::LINK_VERSION_CONFINED {
                    // A keeper from before step 7: its link version passes the doctor's check, so the doctor reads this note instead.
                    crate::holder_note::note_no_confined_start(
                        &self.home, self.place, self.pid, self.start,
                    );
                }
                answer
            }
            Err(_) => false,
        }
    }

    /// ADR-0160 Amendment A (t-6584 step 6): the holder runs a confined adapter's step (Linux's `StartStep` in pipes mode). A
    /// confined start of a terminal agent may go through a macOS holder ([`Self::confined`]); an adapter never does.
    pub(crate) fn runs_step(&self) -> bool {
        self.confined() && agora_platform::HOLDER_RUNS_STEP
    }

    /// ADR-0160 Amendment A (t-6584 step 7): see [`Client::start_confined`].
    pub(crate) fn start_confined(
        &self,
        agent: &str,
        plan: &agora_platform::HeldStartPlan,
        beside: &[&TerminalHandle],
    ) -> Result<u32, LinkError> {
        self.note_asked(agent);
        let pid = self.call(|c| c.start_confined(agent, plan, beside))?;
        self.confined_kept.store(true, Ordering::Release);
        Ok(pid)
    }

    /// ADR-0160 Amendments C and D (t-11636 slice 4a, Windows): pushes `token` into the holder through the handle this session pinned
    /// by the holder's start time, then [`Client::start_kept`]. A token that cannot be pushed (the holder ended) is `NotSent`: nothing
    /// was asked. Called by the kept start (slice 4b), dormant.
    pub(crate) fn start_kept(
        &self,
        request: &StartRequest,
        pass_env: Option<String>,
        token: &agora_platform::HolderToken,
    ) -> Result<crate::holder_link::KeptSpawn, LinkError> {
        self.note_asked(&request.agent);
        self.call(|c| {
            let pushed = token
                .push(&self.watch, self.start)
                .map_err(LinkError::NotSent)?;
            c.start_kept(request, pass_env, pushed)
        })
    }

    /// ADR-0160 Amendment D (t-11636 slice 4a): see [`Client::keep_kept`]. Called by the kept start (slice 4b), dormant.
    pub(crate) fn keep_kept(&self, agent: &str) -> Result<(), LinkError> {
        self.lose_keep_reply(self.call(|c| c.keep_kept(agent)))
    }

    /// ADR-0160 Amendment B decision 2: a held confined terminal agent was taken up from the node's record and the fresh check passed.
    pub(crate) fn note_confined_kept(&self) {
        self.confined_kept.store(true, Ordering::Release);
    }

    /// ADR-0160 Amendment A: see [`Client::start_step`].
    pub(crate) fn start_step(
        &self,
        agent: &str,
        cols: u16,
        rows: u16,
        beside: &[&TerminalHandle],
    ) -> Result<u32, LinkError> {
        self.note_asked(agent);
        self.call(|c| c.start_step(agent, cols, rows, beside))
    }

    /// ADR-0160 Amendment A (t-6584 step 6): see [`Client::start_step_pipes`].
    pub(crate) fn start_step_pipes(
        &self,
        agent: &str,
        beside: &[&TerminalHandle],
    ) -> Result<u32, LinkError> {
        self.note_asked(agent);
        self.call(|c| c.start_step_pipes(agent, beside))
    }

    /// ADR-0160 Amendment A: see [`Client::keep`].
    pub(crate) fn keep(&self, agent: &str, master: &TerminalHandle) -> Result<(), LinkError> {
        self.lose_keep_reply(self.call(|c| c.keep(agent, master)))
    }

    /// ADR-0160 Amendment A (t-6584 step 6): see [`Client::keep_pipes`].
    pub(crate) fn keep_pipes(&self, agent: &str) -> Result<(), LinkError> {
        self.lose_keep_reply(self.call(|c| c.keep_pipes(agent)))
    }

    fn lose_keep_reply(&self, kept: Result<(), LinkError>) -> Result<(), LinkError> {
        if kept.is_ok() && test_lose_keep_reply() {
            #[cfg(debug_assertions)]
            crate::log_line!("AGORA_TEST_LOSE_KEEP_REPLY: dropped");
            // What a link that fails after the holder kept the agent looks like: the session breaks and its link is closed.
            self.break_link();
            return Err(LinkError::Io(io::Error::from(io::ErrorKind::TimedOut)));
        }
        kept
    }

    /// Test hook: the holder answers, and the node cannot read the answer: the link fails as any does ([`Self::call_on`]) while the holder
    /// and its agents live on.
    #[doc(hidden)]
    pub fn break_link(&self) {
        let _ = self.call(|c| {
            c.list().and(Err::<(), _>(LinkError::Malformed(
                "test: unreadable answer",
            )))
        });
    }

    /// ADR-0160 Amendment A: ends a confined start the node did not keep, whether it is still starting (in no list, so
    /// [`Self::end_agent`] would not see it) or was kept: `Stop` and `Release`, where `UnknownAgent` means there is nothing of it.
    pub(crate) fn end_starting(&self, agent: &str) -> Result<(), LinkError> {
        let gone = |r: Result<(), LinkError>| match r {
            Err(LinkError::Refused(crate::holder_link::Refusal::UnknownAgent, _)) => Ok(()),
            other => other,
        };
        let ended = gone(self.stop(agent, true)).and_then(|()| {
            // A kept agent's end is collected before it can be released; a starting one is forgotten by the `Stop` already.
            self.end_agent_on(agent)?;
            gone(self.release(agent))
        });
        self.or_owe_end(agent, ended)
    }

    /// ADR-0118 Amendment E: see [`Client::run_token`].
    pub(crate) fn run_token(
        &self,
        agent: &str,
        pid: u32,
        token: &crate::holder_link::ReportToken,
    ) -> Result<bool, LinkError> {
        self.call(|c| c.run_token(agent, pid, token))
    }

    pub(crate) fn supports_vt(&self) -> bool {
        self.link_version >= crate::holder_link::LINK_VERSION_VT
    }

    /// Starts an agent in the holder: its pid and its terminal, ready to read (the master is close-on-exec).
    pub fn start(&self, request: &StartRequest) -> Result<(u32, TerminalHandle), LinkError> {
        self.start_terminal(request, false, None)
    }

    /// ADR-0162 (b): [`Self::start`] with a descriptor for the agent to read. The caller retains its own descriptor.
    pub fn start_passing(
        &self,
        request: &StartRequest,
        pass: &agora_platform::PassedFd,
    ) -> Result<(u32, TerminalHandle), LinkError> {
        self.start_terminal(request, false, Some(pass))
    }

    pub(crate) fn start_terminal(
        &self,
        request: &StartRequest,
        terminal_agent: bool,
        pass: Option<&agora_platform::PassedFd>,
    ) -> Result<(u32, TerminalHandle), LinkError> {
        if pass.is_some() && !self.passing {
            return Err(LinkError::Refused(Refusal::BadRequest, 0));
        }
        self.note_asked(&request.agent);
        let started = self.call(|c| c.start_terminal(request, terminal_agent, pass));
        if started.is_ok() && self.lose_reply.swap(false, Ordering::AcqRel) {
            // The agent runs in the holder; the node never learns it (what a link that fails after the start looks like).
            return Err(LinkError::Io(io::Error::from(io::ErrorKind::TimedOut)));
        }
        started
    }

    /// ADR-0162 (b): [`Self::start_pipe`] whose program reads `pass` from a descriptor, as [`Self::start_passing`].
    pub fn start_pipe_passing(
        &self,
        request: &StartPipeRequest,
        pass: &agora_platform::PassedFd,
    ) -> Result<u32, LinkError> {
        if !self.pipes || !self.passing {
            return Err(LinkError::Refused(Refusal::BadRequest, 0));
        }
        self.note_asked(&request.agent);
        self.call(|c| c.start_pipe_passing(request, pass))
    }

    /// ADR-0093: starts a program on pipes in the holder; its pid.
    pub fn start_pipe(&self, request: &StartPipeRequest) -> Result<u32, LinkError> {
        if !self.pipes {
            return Err(LinkError::Refused(Refusal::BadRequest, 0));
        }
        self.note_asked(&request.agent);
        self.call(|c| c.start_pipe(request))
    }

    /// The lines no node had. What the owed answer to an earlier read brought comes first (ADR-0202 decision 1), under the one lock, so
    /// no later line is read before it.
    fn pipe_read(&self, agent: &str) -> Result<crate::holder_link::PipeData, LinkError> {
        let mut link = self.link();
        if let Some(lines) = link.lines.remove(agent) {
            return Ok(lines);
        }
        self.call_on(&mut link, |c| c.pipe_read(agent))
    }

    /// Gives the holder one line, waiting while it is late (ADR-0202 decision 1: the lines are one ordered stream, and a hole would
    /// break it) until `stop`: a line whose answer is owed is not sent again.
    fn pipe_write(&self, agent: &str, line: &[u8], stop: &AtomicBool) -> Result<(), LinkError> {
        let mut asked = false;
        loop {
            {
                let mut link = self.link();
                match link.written.remove(agent) {
                    Some(true) if asked => return Ok(()),
                    Some(false) if asked => {
                        return Err(LinkError::Refused(Refusal::Failed, self.link_version))
                    }
                    _ if asked && link.client.is_some() => {
                        // Its answer came and said nothing of a line.
                        return Err(LinkError::Malformed("late answer to write (pipe)"));
                    }
                    _ => {}
                }
                if !asked {
                    match self.call_on(&mut link, |c| c.pipe_write(agent, line)) {
                        Err(LinkError::Late(sent)) => asked = sent,
                        other => return other,
                    }
                }
            }
            if self.gone() || stop.load(Ordering::Acquire) {
                return Err(LinkError::Closed);
            }
            std::thread::sleep(LATE_LOOK);
        }
    }

    /// ADR-0093: the two ends of a pipe agent the holder runs, as the adapter host reads and writes them. `fresh` and `dropped` are what
    /// `AttachPipes` said no node had: the output starts with those lines.
    pub fn pipe_io(
        self: &Arc<Self>,
        agent: &str,
        fresh: Vec<Vec<u8>>,
        dropped: u64,
        pid: u32,
    ) -> agora_adapters::host::HeldIo {
        // A new run: nothing of it was read or written yet, so what is kept under its id is an earlier run's.
        self.link().forget_late(agent);
        let stop = Arc::new(AtomicBool::new(false));
        let dropped = Arc::new(AtomicU64::new(dropped));
        let ready = Arc::new(AtomicBool::new(false));
        let exit = Arc::new(std::sync::Mutex::new(None));
        let pace = Arc::<Pace>::default();
        let mut first = Vec::new();
        for l in fresh {
            first.extend_from_slice(&l);
            first.push(b'\n');
        }
        agora_adapters::host::HeldIo {
            pid,
            input: Box::new(PipeWriter {
                session: Arc::clone(self),
                agent: agent.to_string(),
                line: Vec::new(),
                stop: Arc::clone(&stop),
                pace: Written(Arc::clone(&pace)),
            }),
            output: Box::new(PipeReader {
                session: Arc::clone(self),
                agent: agent.to_string(),
                buf: first,
                pos: 0,
                stop: Arc::clone(&stop),
                dropped: Arc::clone(&dropped),
                ready: Arc::clone(&ready),
                exit: Arc::clone(&exit),
                ended_reads: 0,
                pace,
                exited_idle: None,
                failures: 0,
            }),
            control: self.control_of(agent),
            stop,
            dropped,
            ready,
            exit,
        }
    }

    /// Ends `agent` for good: stops its group, waits until the holder reports it ended, and releases it (so the holder forgets it,
    /// and ends when that was its last). `Ok` also when the holder does not know it. `Err` when that could not be settled (the link
    /// failed, or it did not end in time): nothing is known of it then.
    pub fn end_agent(&self, agent: &str) -> io::Result<()> {
        self.or_owe_end(agent, self.end_agent_on(agent))
            .map_err(to_io)
    }

    fn end_agent_on(&self, agent: &str) -> Result<(), LinkError> {
        let end = Instant::now() + END_WAIT;
        let mut stopped = false;
        loop {
            let list = self.call(|c| c.list())?;
            match list.into_iter().find(|a| a.agent == agent) {
                None => return Ok(()),
                Some(AgentInfo {
                    state: AgentState::Exited { .. },
                    ..
                }) => return self.release(agent),
                Some(_) => {}
            }
            if !stopped {
                self.stop(agent, true)?;
                stopped = true;
            }
            if Instant::now() >= end {
                return Err(LinkError::Io(io::Error::from(io::ErrorKind::TimedOut)));
            }
            std::thread::sleep(Duration::from_millis(30));
        }
    }

    /// Whether the holder is gone after a start failed with `e` (its process, not only the link, so an agent it started is not running on
    /// its account): its process has ended, or the link failed with anything but a time-out and its process ends within
    /// [`ENDING_WAIT`]. A holder ends right after the node releases its last agent (an agent that crashed, collected before its restart),
    /// so the restart's start can meet a holder that is closing but whose process has not ended yet (#951): that holder started nothing,
    /// and waiting for its end lets the restart start a new one instead of failing. A reply that did not come in time is not waited for
    /// (that holder is alive and may have started the agent).
    pub fn ended_after(&self, e: &LinkError) -> bool {
        // Any I/O error but a time-out may be a holder that is ending: besides end of stream, a broken pipe or a reset, macOS can
        // answer a send to a Unix socket whose peer is closing with `EPROTOTYPE`, which has no `ErrorKind` of its own. Waiting is still
        // bounded, and the start goes on only once the process has really ended.
        let closed = match e {
            LinkError::Closed => true,
            LinkError::Io(e) => !matches!(
                e.kind(),
                io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
            ),
            _ => false,
        };
        self.watch.ended() || (closed && self.watch.wait(ENDING_WAIT))
    }

    /// Stops an agent's process group through the holder (`SIGKILL` when `force`).
    pub fn stop(&self, agent: &str, force: bool) -> Result<(), LinkError> {
        self.call(|c| c.stop(agent, force))
    }

    /// Tells the holder an ended agent's status and output were taken (it forgets it, and ends when that was its last agent).
    pub fn release(&self, agent: &str) -> Result<(), LinkError> {
        self.call(|c| c.release(agent))?;
        self.forget(agent);
        Ok(())
    }

    fn asked(&self) -> MutexGuard<'_, std::collections::HashSet<String>> {
        self.asked.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn note_asked(&self, agent: &str) {
        self.asked().insert(agent.to_owned());
    }

    /// The holder may still run `agent`, which this node does not track: a start of that id ends it first.
    fn note_unsettled(&self, agent: &str) {
        self.mine().entry(agent.to_owned()).or_insert(0);
    }

    /// The holder has nothing of `agent` any more.
    fn forget(&self, agent: &str) {
        self.mine().remove(agent);
        self.asked().remove(agent);
    }

    /// Whether the holder may still run `agent` when nothing more can be asked of it through this session.
    fn may_have(&self, agent: &str) -> bool {
        self.mine().contains_key(agent) || self.asked().contains(agent)
    }

    fn mine(&self) -> MutexGuard<'_, std::collections::HashMap<String, u64>> {
        self.mine.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether a new agent goes to this holder rather than to another one that could be started.
    fn takes_new(&self, newest: u16) -> bool {
        self.link_version >= newest || self.unused.load(Ordering::Acquire)
    }

    /// When this node began to talk to `agent` through this session; `None`: it does not.
    fn began(&self, agent: &str) -> Option<u64> {
        self.mine().get(agent).copied()
    }

    /// The control a held agent's terminal asks the holder through.
    pub fn control_of(self: &Arc<Self>, agent: &str) -> Arc<dyn HeldControl> {
        static BEGAN: AtomicU64 = AtomicU64::new(0);
        let now = BEGAN.fetch_add(1, Ordering::Relaxed);
        self.mine().insert(agent.to_owned(), now);
        self.unused.store(false, Ordering::Release);
        Arc::new(AgentLink {
            session: Arc::clone(self),
            agent: agent.to_string(),
            end: Arc::default(),
            released: AtomicBool::new(false),
            let_go: AtomicBool::new(false),
        })
    }
}

/// The shortest and the longest wait between two reads of a pipe agent's output that bring nothing.
const PIPE_POLL_MIN: Duration = Duration::from_millis(2);
const PIPE_POLL_MAX: Duration = Duration::from_millis(40);
/// t-19402: the longest wait once the agent has written nothing, and was written nothing, for [`PIPE_QUIET_AFTER`]. Each read wakes the
/// holder too, and most agents wait for a person most of the time. A line it then writes by itself comes this much later at most; a line
/// written to it ends the quiet at once ([`Pace::written`]), so no answer does. A question or a request for permission after a quiet time is
/// such a first line, and so is the agent's end; what follows it comes at the old pace.
const PIPE_POLL_QUIET: Duration = Duration::from_millis(250);
const PIPE_QUIET_AFTER: Duration = Duration::from_secs(60);

/// How long a pipe agent's reader waits before it asks the holder again.
struct Pace {
    /// The next wait, and since when there was nothing.
    state: Mutex<(Duration, Instant)>,
    woken: Condvar,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            state: Mutex::new((PIPE_POLL_MIN, Instant::now())),
            woken: Condvar::new(),
        }
    }
}

impl Pace {
    fn state(&self) -> MutexGuard<'_, (Duration, Instant)> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Lines came: the next ones are likely near.
    fn came(&self) {
        *self.state() = (PIPE_POLL_MIN, Instant::now());
    }

    /// A line was written to the agent: its answer is looked for now, and a wait under way ends.
    fn written(&self) {
        self.came();
        self.woken.notify_all();
    }

    /// The wait after a read at `now` that brought nothing; the next one is twice as long, up to the longest.
    fn next(state: &mut (Duration, Instant), now: Instant) -> Duration {
        let (wait, since) = *state;
        let most = if now.saturating_duration_since(since) >= PIPE_QUIET_AFTER {
            PIPE_POLL_QUIET
        } else {
            PIPE_POLL_MAX
        };
        state.0 = (wait * 2).min(most);
        wait
    }

    fn wait(&self) {
        let mut state = self.state();
        let wait = Self::next(&mut state, Instant::now());
        let since = state.1;
        let _ = self
            .woken
            .wait_timeout_while(state, wait, |s| s.1 == since)
            .unwrap_or_else(|e| e.into_inner());
    }
}
/// An agent that ended and whose output stays open (something it started holds it) is over after this long without a line.
const PIPE_EXIT_GRACE: Duration = Duration::from_millis(500);
/// Reads after the output ended while the holder still says the agent runs, to hear how it ended (#902).
const PIPE_EOF_READS: u32 = 5;

/// The output of a pipe agent in the holder, as a stream of lines for the adapter host's reader: what the holder kept first, then what
/// it writes. A holder or a link that cannot be asked is the end of the stream (the adapter then counts as ended).
struct PipeReader {
    session: Arc<HolderSession>,
    agent: String,
    buf: Vec<u8>,
    pos: usize,
    stop: Arc<AtomicBool>,
    dropped: Arc<AtomicU64>,
    /// Set once what the holder kept has been handed to the reader.
    ready: Arc<AtomicBool>,
    /// #902: how the agent ended, as the holder says with its output; published before the output ends, read by the node without a
    /// question of its own (`Adapter::exit_status`).
    exit: Arc<std::sync::Mutex<Option<agora_platform::ExitStatus>>>,
    /// Reads since the output ended while the holder still said the agent ran (it closes its output a moment before it exits).
    ended_reads: u32,
    pace: Arc<Pace>,
    exited_idle: Option<Instant>,
    /// Reads in a row the holder refused for a passing reason.
    failures: u32,
}

/// How many times in a row a refusal that may pass (the holder could not do it just now) is tried again before the agent counts as gone,
/// and the wait between them: a hiccup must not end an agent and have it restarted.
const PIPE_RETRIES: u32 = 20;
const PIPE_RETRY_WAIT: Duration = Duration::from_millis(50);

/// Whether a failed read of a pipe agent's output is its end. A link that failed, a holder that no longer knows the agent or does not
/// serve this node are final (the session is broken for good, or there is nothing to read); any other refusal is retried.
fn read_error_ends(e: &LinkError, failures: u32) -> bool {
    match e {
        LinkError::Refused(Refusal::Failed | Refusal::Busy, _) => failures > PIPE_RETRIES,
        _ => true,
    }
}

impl Read for PipeReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        loop {
            if self.pos < self.buf.len() {
                let n = out.len().min(self.buf.len() - self.pos);
                out[..n].copy_from_slice(&self.buf[self.pos..self.pos + n]);
                self.pos += n;
                if self.pos == self.buf.len() {
                    self.buf.clear();
                    self.pos = 0;
                }
                return Ok(n);
            }
            self.ready.store(true, Ordering::Release);
            if self.stop.load(Ordering::Acquire) {
                return Ok(0);
            }
            let data = match self.session.pipe_read(&self.agent) {
                Ok(d) => {
                    self.failures = 0;
                    d
                }
                // ADR-0202 decision 1: late is not an end. Looked again until it answers, the holder ends or the node lets go.
                Err(LinkError::Late(_)) => {
                    std::thread::sleep(LATE_LOOK);
                    continue;
                }
                Err(e) => {
                    self.failures += 1;
                    if read_error_ends(&e, self.failures) {
                        return Ok(0);
                    }
                    std::thread::sleep(PIPE_RETRY_WAIT);
                    continue;
                }
            };
            if let AgentState::Exited { code, signal } = data.info.state {
                if let Ok(mut exit) = self.exit.lock() {
                    *exit = Some(agora_platform::ExitStatus { code, signal });
                }
            }
            if data.dropped > 0 {
                self.dropped.fetch_add(data.dropped, Ordering::AcqRel);
            }
            if !data.fresh.is_empty() {
                for l in &data.fresh {
                    self.buf.extend_from_slice(l);
                    self.buf.push(b'\n');
                }
                self.pace.came();
                self.exited_idle = None;
                continue;
            }
            // The output ended: over once the holder says how the agent ended, or after a few more reads (off any lock of the node's;
            // at most `PIPE_EOF_READS` times `PIPE_POLL_MAX`) when it still says it runs; its status is then not known.
            if data.eof {
                if matches!(data.info.state, AgentState::Exited { .. })
                    || self.ended_reads >= PIPE_EOF_READS
                {
                    return Ok(0);
                }
                self.ended_reads += 1;
                std::thread::sleep(PIPE_POLL_MAX);
                continue;
            }
            if matches!(data.info.state, AgentState::Exited { .. }) {
                if self.exited_idle.is_none() {
                    // Its last lines are near: the grace is not made longer by the quiet pace.
                    self.pace.came();
                }
                if self.exited_idle.get_or_insert_with(Instant::now).elapsed() >= PIPE_EXIT_GRACE {
                    return Ok(0);
                }
            }
            self.pace.wait();
        }
    }
}

/// The writing side of a [`Pace`]. Its end wakes the reader too: the node lets go of the agent and then waits for its reader, which sees
/// the stop at once, not after a long wait. A node that stops waits so for one agent after the other.
struct Written(Arc<Pace>);

impl Drop for Written {
    fn drop(&mut self) {
        self.0.written();
    }
}

/// The input of a pipe agent in the holder: each complete line is one frame. A line too large for a frame fails that write only, never
/// the link.
struct PipeWriter {
    session: Arc<HolderSession>,
    agent: String,
    line: Vec<u8>,
    /// The node lets go of the agent: a line that waits for a late holder is not sent any more.
    stop: Arc<AtomicBool>,
    pace: Written,
}

impl Write for PipeWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.line.extend_from_slice(buf);
        while let Some(i) = self.line.iter().position(|b| *b == b'\n') {
            let rest = self.line.split_off(i + 1);
            let mut line = std::mem::replace(&mut self.line, rest);
            line.pop();
            if line.len() >= MAX_FRAME - 4096 {
                self.line.clear();
                return Err(io::Error::from(io::ErrorKind::InvalidInput));
            }
            if self
                .session
                .pipe_write(&self.agent, &line, &self.stop)
                .is_err()
            {
                return Err(io::Error::from(io::ErrorKind::BrokenPipe));
            }
            self.pace.0.written();
        }
        if self.line.len() >= MAX_FRAME - 4096 {
            self.line.clear();
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// [`HeldControl`] of one agent: signals and its end, asked of the holder.
struct AgentLink {
    session: Arc<HolderSession>,
    agent: String,
    end: Arc<EndCheck>,
    /// The agent was given back to the holder (sent once, after its end was handed to the terminal).
    released: AtomicBool,
    /// ADR-0202 decision 1: the agent was told to end while the holder was late, and is ended when it answers
    /// ([`HolderSession::owe_end`]). Nothing waits for that: its end is then not known here.
    let_go: AtomicBool,
}

/// How long the terminal's actor waits for the holder's answer to "has it ended?" before it goes on with the output and takes the
/// answer at its next check. A holder answers in well under a millisecond; one that hangs no longer stalls the terminal (it used to,
/// for up to the link's 10 s).
const END_CHECK_WAIT: Duration = Duration::from_millis(50);

/// Asks the holder whether a held agent ended on a thread of its own, at most one question at a time, so the terminal's actor (which
/// asks at most once a second while output flows) never waits on a holder that hangs for longer than [`END_CHECK_WAIT`].
#[derive(Default)]
struct EndCheck {
    state: Mutex<EndState>,
    answered: Condvar,
}

#[derive(Default)]
enum EndState {
    /// Nothing asked, or the last answer was "still running".
    #[default]
    Idle,
    Asking,
    Ended(ExitStatus),
    /// The holder could not say (it ended, or no longer knows the agent): final.
    Unknown(io::ErrorKind),
}

/// A List describes every agent. Detach the waiters before asking, so nobody can
/// receive an answer from before they asked, even if a name is used again.
#[derive(Default)]
struct EndQueue(Mutex<Vec<(String, Arc<EndCheck>)>>);

impl EndQueue {
    fn enqueue(
        self: &Arc<Self>,
        agent: &str,
        check: &Arc<EndCheck>,
        list: impl FnOnce() -> io::Result<Vec<AgentInfo>> + Send + 'static,
    ) -> bool {
        let mut pending = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if pending.is_empty() {
            let queue = Arc::clone(self);
            // Until the first waiter is in the queue, the worker cannot detach it.
            if std::thread::Builder::new()
                .name("held-end".into())
                .spawn(move || {
                    let batch =
                        std::mem::take(&mut *queue.0.lock().unwrap_or_else(|e| e.into_inner()));
                    Self::answer(batch, list);
                })
                .is_err()
            {
                return false;
            }
        }
        pending.push((agent.to_owned(), Arc::clone(check)));
        true
    }

    fn answer(
        batch: Vec<(String, Arc<EndCheck>)>,
        list: impl FnOnce() -> io::Result<Vec<AgentInfo>>,
    ) {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(list))
            .unwrap_or_else(|_| Err(io::Error::other("the end check panicked")))
            .map(|rows| {
                // The holder refuses a second start under an existing id (AgentExists).
                // Its List therefore has one state per agent, including those awaiting release.
                rows.into_iter()
                    .map(|r| (r.agent, r.state))
                    .collect::<std::collections::HashMap<_, _>>()
            });
        for (agent, check) in batch {
            *check.lock() = match &result {
                // Late: asked again at the next check.
                Err(e) if e.kind() == LATE => EndState::Idle,
                Err(e) => EndState::Unknown(e.kind()),
                Ok(states) => match states.get(&agent) {
                    Some(AgentState::Running) => EndState::Idle,
                    Some(AgentState::Exited { code, signal }) => EndState::Ended(ExitStatus {
                        code: *code,
                        signal: *signal,
                    }),
                    None => EndState::Unknown(io::ErrorKind::NotFound),
                },
            };
            check.answered.notify_all();
        }
    }
}

impl EndCheck {
    fn lock(&self) -> MutexGuard<'_, EndState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[cfg(test)]
    fn check(
        self: &Arc<Self>,
        ask: impl FnOnce() -> io::Result<Option<ExitStatus>> + Send + 'static,
    ) -> io::Result<Option<ExitStatus>> {
        self.check_list(&Arc::default(), "test", move || {
            let state = match ask()? {
                Some(ExitStatus { code, signal }) => AgentState::Exited { code, signal },
                None => AgentState::Running,
            };
            Ok(vec![AgentInfo {
                agent: "test".into(),
                pid: 1,
                state,
            }])
        })
    }

    /// Returns what is known after at most
    /// [`END_CHECK_WAIT`]: `Ok(None)` while it runs or the answer is still out, the status or the error once one came.
    fn check_list(
        self: &Arc<Self>,
        queue: &Arc<EndQueue>,
        agent: &str,
        list: impl FnOnce() -> io::Result<Vec<AgentInfo>> + Send + 'static,
    ) -> io::Result<Option<ExitStatus>> {
        self.check_list_with(queue, agent, false, list)
    }

    /// Same as [`Self::check_list`], but when `wait_asking` is true also waits up to [`END_CHECK_WAIT`] for an
    /// exit check that is already in flight (`EndState::Asking`). Used by [`HeldControl::is_exited`] so a
    /// concurrent terminal-actor query does not immediately turn into a false "still running".
    fn check_list_with(
        self: &Arc<Self>,
        queue: &Arc<EndQueue>,
        agent: &str,
        wait_asking: bool,
        list: impl FnOnce() -> io::Result<Vec<AgentInfo>> + Send + 'static,
    ) -> io::Result<Option<ExitStatus>> {
        let mut st = self.lock();
        let should_wait = if matches!(*st, EndState::Idle) {
            *st = EndState::Asking;
            if !queue.enqueue(agent, self, list) {
                // No thread now: asked again at the next check.
                *st = EndState::Idle;
                return Ok(None);
            }
            true
        } else {
            wait_asking && matches!(*st, EndState::Asking)
        };
        if should_wait {
            st = self
                .answered
                .wait_timeout_while(st, END_CHECK_WAIT, |s| matches!(s, EndState::Asking))
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
        match &*st {
            EndState::Ended(s) => Ok(Some(*s)),
            EndState::Unknown(k) => Err(io::Error::from(*k)),
            EndState::Idle | EndState::Asking => Ok(None),
        }
    }
}

impl HeldControl for AgentLink {
    fn signal(&self, signal: HeldSignal) -> io::Result<()> {
        let sent = self.session.call(|c| c.signal(&self.agent, signal));
        // Its terminal is being let go of, so nobody would collect or release it later: that is owed too.
        if signal == HeldSignal::Kill
            && matches!(sent, Err(LinkError::Late(_)))
            && self.session.owe_end(&self.agent)
        {
            self.let_go.store(true, Ordering::Release);
            return Ok(());
        }
        sent.map_err(to_io)
    }

    fn resize(&self, cols: u16, rows: u16) -> io::Result<()> {
        let mut link = self.session.link();
        match self
            .session
            .call_on(&mut link, |c| c.resize(&self.agent, cols, rows))
        {
            Err(LinkError::Late(_)) => {
                link.sizes.insert(self.agent.clone(), (cols, rows));
                Ok(())
            }
            other => other.map_err(to_io),
        }
    }

    fn exit_status(&self) -> io::Result<Option<ExitStatus>> {
        if self.let_go.load(Ordering::Acquire) {
            return Err(io::Error::from(LATE));
        }
        let session = Arc::clone(&self.session);
        let status = self
            .end
            .check_list(&self.session.checks, &self.agent, move || {
                session.call(|c| c.list()).map_err(to_io)
            })?;
        // Taken only once the end is handed to the terminal (which keeps it at once): the holder then forgets it, and ends when that
        // was its last agent. A node that detaches or ends between the answer and this point leaves the end with the holder for the
        // next node to read. Sent here, before the terminal reports the end, so a restart under the same id finds the holder free of
        // it; the terminal's output is over by then, so a holder that hangs on it holds only the end (as before), not the output.
        if status.is_some() && !self.released.swap(true, Ordering::AcqRel) {
            let _ = self
                .session
                .or_owe_end(&self.agent, self.session.release(&self.agent));
        }
        Ok(status)
    }

    fn is_exited(&self) -> io::Result<bool> {
        if self.let_go.load(Ordering::Acquire) {
            return Err(io::Error::from(LATE));
        }
        let session = Arc::clone(&self.session);
        // Never release here: EndCheck caches `Ended` so the terminal actor's later `exit_status()`
        // still reads the exit status and performs the single release.
        let status =
            self.end
                .check_list_with(&self.session.checks, &self.agent, true, move || {
                    session.call(|c| c.list()).map_err(to_io)
                })?;
        Ok(status.is_some())
    }
}

/// Says of a running agent the holder `(pid, start time)` lists, by its id and process, that it is not this node's to end
/// ([`HolderHub::spare`]).
pub type Spare = dyn Fn(&str, u32, (u32, u64)) -> bool + Send + Sync;

/// Why a connection did not come about.
enum Why {
    /// Nothing listens: no holder runs.
    NoHolder,
    /// It keeps an agent the node's start could not take up ([`HolderHub::spare`]): left untouched.
    Spared,
    Other,
}

/// The holders a node's start said hello to ([`HolderHub::greet_existing`]). Dropped unused (the start failed): nothing waits on.
///
/// Until the attach a holder reads its agents' output for the node, but not when a node before this one had left it and its process
/// still ended at the hello. A supervisor waits for that end, so it takes a new supervisor beside a node stuck at its end; the output
/// then waits for the attach.
#[derive(Default)]
pub struct Greeting {
    asked: Vec<(Place, std::thread::JoinHandle<Result<Client, Why>>)>,
    over: Arc<AtomicBool>,
}

impl Drop for Greeting {
    fn drop(&mut self) {
        self.over.store(true, Ordering::Release);
    }
}

/// What a new connection handed over: terminals and (ADR-0093) pipe agents.
struct Opened {
    session: Arc<HolderSession>,
    held: Vec<Held>,
    pipes: Vec<HeldPipe>,
}

/// Connects to the holder in `place` and has its answer to hello; nothing is handed over yet. `more`: [`Client::connect_while`].
fn greet(
    setup: &HolderSetup,
    place: Place,
    below_passing: bool,
    more: &mut dyn FnMut() -> bool,
) -> Result<Client, Why> {
    let socket = socket_in(&setup.home, place);
    // From the first `Busy` on: the answer itself may have taken long.
    let mut end = None;
    // `Busy` is "try again" (the holder has not noticed that the node before this one is gone yet), never "a second node exists".
    loop {
        let connected = if below_passing {
            Client::connect_below_passing_while(&socket, more)
        } else {
            Client::connect_while(&socket, more)
        };
        match connected {
            Ok(c) => return Ok(c),
            Err(LinkError::Refused(Refusal::Busy, _))
                if Instant::now() < *end.get_or_insert_with(|| Instant::now() + BUSY_WAIT) =>
            {
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(LinkError::Io(e))
                if matches!(
                    e.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
                ) =>
            {
                return Err(Why::NoHolder)
            }
            // t-6783: a holder of link version 1 or 2 is not taken. It and its agents run on unseen; the note names it for
            // `agora doctor` and `agora status`, which say how to end it. Said in the log once per holder.
            Err(LinkError::TooOld(version)) => {
                if crate::holder_note::note_refused(&setup.home, place, version) {
                    crate::log_line!(
                        "holder: refused this home's agent keeper: it speaks only link version {version}; it and its agents run on \
                         until `agora down --agents`"
                    );
                }
                return Err(Why::Other);
            }
            Err(_) => return Err(Why::Other),
        }
    }
}

/// Takes what the greeted holder in `place` keeps.
fn open(
    setup: &HolderSetup,
    place: Place,
    lose_reply: &Arc<AtomicBool>,
    mut client: Client,
    spare: Option<&Spare>,
) -> Result<Opened, Why> {
    let (pid, start) = (client.holder_pid, client.holder_start);
    let watch = ProcessWatch::open(pid, start).map_err(|_| Why::Other)?;
    // t-13472: asked before the attach, which would take their terminals and buffered output.
    if let Some(spare) = spare {
        let listed = client.list().map_err(|_| Why::Other)?;
        if listed
            .iter()
            .any(|a| matches!(a.state, AgentState::Running) && spare(&a.agent, a.pid, (pid, start)))
        {
            return Err(Why::Spared);
        }
    }
    // Everything but `List` waits for `Attach`; a new holder has nothing to hand over.
    let held = client.attach().map_err(|_| Why::Other)?;
    // An older holder is never sent what it cannot read (it would close the link): it has no pipe agents either.
    let pipes_ok = client.version >= LINK_VERSION_PIPES;
    let link_version = client.version;
    let client_passing = login_route(link_version) == LoginRoute::Descriptor;
    // What `agora doctor` and `agora status` cannot ask (the holder admits only the node): the version agreed, as a note.
    crate::holder_note::write(&setup.home, place, client.version, pid, start);
    let pipes = if pipes_ok {
        client.attach_pipes().map_err(|_| Why::Other)?
    } else {
        Vec::new()
    };
    let session = Arc::new_cyclic(|me| HolderSession {
        link: Mutex::new(Link {
            client: Some(client),
            ..Link::default()
        }),
        late_since: Mutex::new(None),
        me: me.clone(),
        checks: Arc::default(),
        watch,
        broken: AtomicBool::new(false),
        lose_reply: Arc::clone(lose_reply),
        pid,
        start,
        pipes: pipes_ok,
        passing: client_passing,
        link_version,
        runs_confined: std::sync::OnceLock::new(),
        confined_kept: AtomicBool::new(false),
        mine: Mutex::default(),
        asked: Mutex::default(),
        unused: AtomicBool::new(held.is_empty() && pipes.is_empty()),
        place,
        home: setup.home.clone(),
    });
    Ok(Opened {
        session,
        held,
        pipes,
    })
}

/// Starts `agora hold` detached, in a session of its own: never bound to its starter (a holder that died with the node would defeat
/// it). `Err` when it cannot be started that way (`setsid` refused; on Windows a job that refuses the breakaway: never a holder inside
/// the supervisor's kill-on-close job, ADR-0079 decision 2), which is "no holder here".
fn start_holder(setup: &HolderSetup, place: Place, speaking: u16) -> io::Result<u32> {
    agora_platform::ensure_private_dir(&Place::First.dir(&setup.home))?;
    let run = place.dir(&setup.home);
    agora_platform::ensure_private_dir(&run)?;
    let mut cmd = std::process::Command::new(&setup.exe);
    cmd.arg("hold");
    if place == Place::Second {
        cmd.arg(SECOND_ARG);
    }
    cmd.arg("--home").arg(&setup.home);
    if speaking != 0 {
        cmd.env(TEST_SPEAKING_ENV, speaking.to_string());
    }
    Ok(agora_platform::spawn_detached_unbound(&mut cmd, &run.join("hold.log"))?.pid)
}

/// Tests, in debug builds only: the newest link version a holder speaks ([`HolderHub::start_speaking`]).
#[doc(hidden)]
pub const TEST_SPEAKING_ENV: &str = "AGORA_TEST_HOLD_SPEAKS";

/// `agora hold second`: the holder takes the home's second place (ADR-0079 Amendment B).
pub const SECOND_ARG: &str = "second";

/// How long after this node said that it started ([`HolderHub::allow_beside`]) a holder may be started beside an older one: its
/// supervisor, which looks ten times a second, no longer puts the previous program back by then.
const BESIDE_AFTER: Duration = Duration::from_secs(2);

/// How long a start waits for a holder whose link failed to be taken again ([`HolderHub::make_free`]).
const FREE_WAIT: Duration = Duration::from_secs(3);

/// Why an agent cannot start yet ([`HolderHub::make_free`]).
pub(crate) enum NotFree {
    /// The holder that may have it has not answered for this long.
    Late(Duration),
    /// The holder that has it did not end it.
    Refused,
}

/// One place's holder, as this node uses it.
#[derive(Default)]
struct Seat {
    session: Option<Arc<HolderSession>>,
    /// No new attempt before this (a holder that could not be reached).
    unavailable_until: Option<Instant>,
}

#[derive(Default)]
struct HubState {
    seats: [Seat; 2],
}

/// What can be read without waiting for a start in progress.
#[derive(Default)]
struct Current {
    sessions: [Option<Arc<HolderSession>>; 2],
    /// Sessions whose link failed, each since when, while their holder's process runs on: it may still run their agents
    /// ([`HolderHub::make_free`]).
    lost: Vec<(Arc<HolderSession>, Instant)>,
    /// No holder is started before this: one could not be, or could not be used.
    no_start_until: Option<Instant>,
}

impl Current {
    fn live(&self) -> impl Iterator<Item = &Arc<HolderSession>> {
        self.sessions.iter().flatten().filter(|s| !s.gone())
    }

    /// Puts the sessions that failed out of use.
    fn drop_gone(&mut self) {
        for at in &mut self.sessions {
            if let Some(s) = at.take_if(|s| s.gone()) {
                self.lost.push((s, Instant::now()));
            }
        }
        self.lost.retain(|(s, _)| !s.watch.ended());
    }

    fn may_start(&self) -> bool {
        self.no_start_until.is_none_or(|t| Instant::now() >= t)
    }
}

/// The node's holders: finds the running ones, or starts one when an agent needs it, and says "none" when it cannot. ADR-0079
/// Amendment B: a new agent goes to a holder of the newest link version, started beside an older one that keeps its agents until their end.
pub struct HolderHub {
    setup: HolderSetup,
    state: Mutex<HubState>,
    /// The sessions in use, readable without waiting for a start in progress (the supervision tick asks which holder agents are in).
    current: Mutex<Current>,
    /// When this node said that it started ([`Self::allow_beside`]).
    up_since: std::sync::OnceLock<Instant>,
    /// A thread takes the holders whose link failed again ([`Self::settle`]).
    settling: AtomicBool,
    lose_reply: Arc<AtomicBool>,
    /// Test hook ([`HolderHub::speak_below_passing`]): connect as a node of link version 3 at most.
    below_passing: AtomicBool,
    /// Test hook ([`HolderHub::start_speaking`]), 0: off.
    start_speaking: std::sync::atomic::AtomicU16,
    /// t-11636 slice 4b: kept agents' grants waiting for their job to end (the supervision tick asks, [`Self::kept_ends`]).
    kept_ends: crate::kept::KeptEnds,
    /// t-13472 ([`Self::spare`]).
    spare: std::sync::OnceLock<Box<Spare>>,
}

/// Whether a second holder can be started beside an older one here: its socket's path fits this system's limit.
pub fn room_beside(home: &std::path::Path) -> bool {
    agora_platform::HOLDER_BUILT
        && agora_platform::local_socket_fits(&socket_in(home, Place::Second))
}

impl HolderHub {
    pub fn new(setup: HolderSetup) -> Self {
        Self {
            setup,
            state: Mutex::new(HubState::default()),
            current: Mutex::default(),
            up_since: std::sync::OnceLock::new(),
            settling: AtomicBool::new(false),
            lose_reply: Arc::new(AtomicBool::new(false)),
            below_passing: AtomicBool::new(false),
            start_speaking: std::sync::atomic::AtomicU16::new(0),
            kept_ends: crate::kept::KeptEnds::default(),
            spare: std::sync::OnceLock::new(),
        }
    }

    /// t-11636 slice 4b: the kept agents' grants this node takes back once their jobs are over.
    pub fn kept_ends(&self) -> &crate::kept::KeptEnds {
        &self.kept_ends
    }

    /// t-13472: set once the node's start is over. A holder that was silent then handed nothing over; when it answers later, the
    /// agents `spare` names are still the ledger's interrupted ones and alive. [`Self::session`] then leaves that holder as it is
    /// (ending them was what it did before) and has no session to give: new agents run in the node, and the node's next start takes
    /// the spared ones up.
    pub fn spare(&self, spare: Box<Spare>) {
        let _ = self.spare.set(spare);
    }

    /// Test hook: the next connections speak link version 3 at most, as a holder from before ADR-0162 (b) would make them.
    #[doc(hidden)]
    pub fn speak_below_passing(&self) {
        self.below_passing.store(true, Ordering::Release);
    }

    /// Test hook: the holders this hub starts speak link version `newest` at most, as an earlier release's (debug builds only).
    #[doc(hidden)]
    pub fn start_speaking(&self, newest: u16) {
        self.start_speaking.store(newest, Ordering::Release);
    }

    /// An agent `session` handed over could not be settled. One whose link failed is not to be used any more: the next start tries its
    /// holder again after [`BACKOFF`], ending whatever that still holds that this node does not track. One whose link is whole goes on:
    /// this node's other agents run through it, and a second link would be refused while it is open. What was not ended there is ended
    /// when a late holder answers, or before an agent of that id starts ([`Self::make_free`]).
    pub fn retire_session(&self, session: &HolderSession) {
        if !session.gone() {
            return;
        }
        let mut st = self.st();
        self.drop_gone(&mut st);
        let seat = &mut st.seats[session.place as usize];
        if seat.session.is_none() {
            seat.unavailable_until = Some(Instant::now() + BACKOFF);
        }
    }

    /// ADR-0079 Amendment B decision 3: this node said that it started, so its supervisor keeps the release: from [`BESIDE_AFTER`] on a
    /// holder may be started beside an older one. Never called: agents go to the holder that runs, whatever it speaks.
    pub fn allow_beside(&self) {
        let _ = self.up_since.set(Instant::now());
    }

    fn beside_allowed(&self) -> bool {
        self.up_since
            .get()
            .is_some_and(|t| t.elapsed() >= BESIDE_AFTER)
            && room_beside(&self.setup.home)
    }

    /// The link version a holder has to speak to get a new agent.
    fn newest(&self) -> u16 {
        if self.below_passing.load(Ordering::Acquire) {
            crate::holder_link::LINK_VERSION_PROOF
        } else {
            crate::holder_link::LINK_VERSION_NEWEST
        }
    }

    /// Test hook: the next agent the holder starts for this node is started but its answer is lost.
    #[doc(hidden)]
    pub fn lose_next_start_reply(&self) {
        self.lose_reply.store(true, Ordering::Release);
    }

    /// Never start a holder for a shutdown. Only the existing authenticated link can accept this run.
    pub(crate) fn save_vt(&self, agent: &str, pid: u32, data: &[u8]) {
        if let Some(session) = self.holding(agent) {
            let _ = session.call(|c| c.save_vt(agent, pid, data));
        }
    }

    fn current(&self) -> MutexGuard<'_, Current> {
        self.current.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The live session `agent` is in; the latest when it was in both.
    pub fn holding(&self, agent: &str) -> Option<Arc<HolderSession>> {
        let current = self.current();
        let mut found: Option<(u64, &Arc<HolderSession>)> = None;
        for s in current.live() {
            if let Some(at) = s
                .began(agent)
                .filter(|at| found.is_none_or(|(f, _)| *at > f))
            {
                found = Some((at, s));
            }
        }
        found.map(|(_, s)| Arc::clone(s))
    }

    /// Ends every agent a new attach handed over that this node does not track (ending a running one, releasing an ended one), so none
    /// is left attached and unread: the holder stopped reading it at the attach, and the node drops the master. `false` when one could
    /// not be settled; the session is then not to be used.
    pub fn end_unadopted(session: &HolderSession, held: Vec<Held>) -> bool {
        Self::end_unadopted_all(session, held, Vec::new())
    }

    /// [`Self::end_unadopted`] with the pipe agents (ADR-0093) a new attach handed over and this node does not track: ended too, since
    /// an agent nobody reads is an agent nobody answers.
    pub fn end_unadopted_all(
        session: &HolderSession,
        held: Vec<Held>,
        pipes: Vec<HeldPipe>,
    ) -> bool {
        let mut all = true;
        for p in pipes {
            let id = p.info.agent.clone();
            let settled = match p.info.state {
                AgentState::Running => session.end_agent(&id),
                AgentState::Exited { .. } => session.release(&id).map_err(to_io),
            };
            if settled.is_err() {
                session.note_unsettled(&id);
                all = false;
            }
        }
        for h in held {
            let id = h.info.info.agent.clone();
            let settled = match h.info.info.state {
                AgentState::Running => session.end_agent(&id),
                AgentState::Exited { .. } => session.release(&id).map_err(to_io),
            };
            if settled.is_err() {
                session.note_unsettled(&id);
                all = false;
            }
        }
        all
    }

    fn st(&self) -> MutexGuard<'_, HubState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn open(&self, place: Place, spare: Option<&Spare>) -> Result<Opened, Why> {
        let below_passing = self.below_passing.load(Ordering::Acquire);
        let client = greet(&self.setup, place, below_passing, &mut || false)?;
        open(&self.setup, place, &self.lose_reply, client, spare)
    }

    fn take(&self, st: &mut HubState, session: &Arc<HolderSession>) {
        let at = session.place as usize;
        st.seats[at] = Seat {
            session: Some(Arc::clone(session)),
            unavailable_until: None,
        };
        self.current().sessions[at] = Some(Arc::clone(session));
    }

    /// At the node's start: says hello to the holders that run (what a node before this one left), each on a thread of its own, so the
    /// start goes on meanwhile. One that does not answer is waited for until `until` while it lives and `keeps` says that an agent of
    /// this node runs in it (pid, start time): what is not taken up now waits for the node's next start.
    pub fn greet_existing(
        &self,
        until: Instant,
        keeps: impl Fn((u32, u64)) -> bool + Clone + Send + 'static,
    ) -> Greeting {
        let mut greeting = Greeting::default();
        if !agora_platform::HOLDER_BUILT {
            return greeting;
        }
        for place in Place::ALL {
            let setup = self.setup.clone();
            let below_passing = self.below_passing.load(Ordering::Acquire);
            let (over, keeps) = (Arc::clone(&greeting.over), keeps.clone());
            let ask = move || {
                let mut kept = None;
                let mut waited = false;
                let from = Instant::now();
                let greeted = greet(&setup, place, below_passing, &mut || {
                    let on = !over.load(Ordering::Acquire)
                        && !crate::stop_or_shutdown()
                        && Instant::now() < until
                        && crate::holder_note::read_identity(&setup.home, place).is_some_and(
                            |(pid, start, _)| *kept.get_or_insert_with(|| keeps((pid, start))),
                        );
                    waited |= on;
                    on
                });
                if waited {
                    // Operational log, not UI text.
                    crate::log_line!(
                        "holder: it was slow to answer this start and keeps agents: waited {:.0} s, {}",
                        from.elapsed().as_secs_f32(),
                        if greeted.is_ok() {
                            "it answered"
                        } else {
                            "no answer: this start goes on without them"
                        }
                    );
                }
                greeted
            };
            // One that cannot be asked now is left to the first agent's start, as one that did not answer.
            if let Ok(asked) = std::thread::Builder::new()
                .name("holder-hello".into())
                .spawn(ask)
            {
                greeting.asked.push((place, asked));
            }
        }
        greeting
    }

    /// Attaches to the holders that answered, each with the terminals and output it holds. Empty when none runs or none can be used (then
    /// agents run in the node).
    pub fn attach_greeted(
        &self,
        mut greeting: Greeting,
    ) -> Vec<(Arc<HolderSession>, Vec<Held>, Vec<HeldPipe>)> {
        let asked = std::mem::take(&mut greeting.asked);
        let answered: Vec<_> = asked
            .into_iter()
            .filter_map(|(place, asked)| Some((place, asked.join().ok()?.ok()?)))
            .collect();
        let mut st = self.st();
        answered
            .into_iter()
            .filter_map(|(place, client)| {
                let opened = open(&self.setup, place, &self.lose_reply, client, None).ok()?;
                self.take(&mut st, &opened.session);
                Some((opened.session, opened.held, opened.pipes))
            })
            .collect()
    }

    /// Both at once, waiting for no late answer.
    pub fn attach_existing(&self) -> Vec<(Arc<HolderSession>, Vec<Held>, Vec<HeldPipe>)> {
        self.attach_greeted(self.greet_existing(Instant::now(), |_| false))
    }

    /// A live session for a new agent: of a holder with the newest link version, started when none runs and a place is free; else of an
    /// older one that runs. `None` when there is no holder to be had, which makes the caller run the agent itself.
    pub fn session(&self) -> Option<Arc<HolderSession>> {
        if !agora_platform::HOLDER_BUILT {
            return None;
        }
        let newest = self.newest();
        // Not behind the lock below, under which a holder that does not answer may be asked (decision 5).
        if let Some(s) = self.current().live().find(|s| s.takes_new(newest)) {
            return Some(Arc::clone(s));
        }
        // Chosen under one lock, so two starts at once make one holder.
        let mut st = self.st();
        self.drop_gone(&mut st);
        let current = |st: &HubState| {
            st.seats
                .iter()
                .filter_map(|s| s.session.clone())
                .find(|s| s.takes_new(newest))
        };
        if let Some(s) = current(&st) {
            return Some(s);
        }
        let mut free = None;
        for place in Place::ALL {
            if st.seats[place as usize].session.is_some() {
                continue;
            }
            match self.reopen_in(&mut st, place) {
                Ok(Some(s)) if s.link_version >= newest => return Some(s),
                Err(Why::NoHolder) => free = free.or(Some(place)),
                _ => {}
            }
        }
        let older = st
            .seats
            .iter()
            .filter_map(|s| s.session.clone())
            .max_by_key(|s| s.link_version);
        // The second place is only for a holder beside one that has the first.
        let free = free.filter(|p| {
            self.current().may_start()
                && ((*p == Place::First && older.is_none()) || self.beside_allowed())
        });
        let Some(place) = free else {
            return older;
        };
        match self.start_and_open(place) {
            Some(s) => {
                self.take(&mut st, &s);
                Some(s)
            }
            None => {
                self.current().no_start_until = Some(Instant::now() + BACKOFF);
                older
            }
        }
    }

    fn drop_gone(&self, st: &mut HubState) {
        for seat in &mut st.seats {
            seat.session.take_if(|s| s.gone());
        }
        self.current().drop_gone();
    }

    /// Before `agent` starts anywhere: no holder runs a copy of it from before. One that has it ends it; one whose link failed while its
    /// process runs on is taken again first ([`Self::settle`]), and only a start of an agent it may have waits for that. An error when
    /// that could not be settled: the start is then not made, so two copies never run.
    pub(crate) fn make_free(self: &Arc<Self>, agent: &str) -> Result<(), NotFree> {
        let end = Instant::now() + FREE_WAIT;
        loop {
            if let Some(since) = self.unsettled(agent) {
                if Instant::now() >= end {
                    return Err(NotFree::Late(since));
                }
                std::thread::sleep(Duration::from_millis(20));
                continue;
            }
            let Some(had) = self.holding(agent) else {
                return Ok(());
            };
            if let Some(late) = had.late() {
                return Err(NotFree::Late(late));
            }
            if had.end_agent(agent).is_ok() {
                had.forget(agent);
                return Ok(());
            }
            // Its link failed or it ended meanwhile: looked at again above. One that lives and did not end the agent has it still.
            if !had.gone() {
                return Err(had.late().map_or(NotFree::Refused, NotFree::Late));
            }
        }
    }

    /// Since when a holder that may run `agent` could not be asked, its process running on. Starts [`Self::settle`] for any such holder.
    pub(crate) fn unsettled(self: &Arc<Self>, agent: &str) -> Option<Duration> {
        let (any, since) = {
            let mut current = self.current();
            current.drop_gone();
            let since = current
                .lost
                .iter()
                .find(|(s, _)| s.may_have(agent))
                .map(|(_, since)| since.elapsed());
            (!current.lost.is_empty(), since)
        };
        if any {
            self.settle();
        }
        since
    }

    /// Takes the holders whose link failed again, on a thread of its own, until none is left: one that does not answer holds up nobody
    /// who does not need it.
    fn settle(self: &Arc<Self>) {
        if self.settling.swap(true, Ordering::AcqRel) {
            return;
        }
        let me = Arc::downgrade(self);
        let run = move || loop {
            let Some(hub) = me.upgrade() else {
                return;
            };
            if crate::stop_or_shutdown() || !hub.settle_once() {
                hub.settling.store(false, Ordering::Release);
                return;
            }
            drop(hub);
            std::thread::sleep(Duration::from_millis(200));
        };
        if std::thread::Builder::new()
            .name("held-settle".into())
            .spawn(run)
            .is_err()
        {
            self.settling.store(false, Ordering::Release);
        }
    }

    /// `true` while a holder is still to be taken again.
    fn settle_once(&self) -> bool {
        let mut st = self.st();
        self.drop_gone(&mut st);
        let places: Vec<Place> = self.current().lost.iter().map(|(s, _)| s.place).collect();
        for place in places {
            if st.seats[place as usize].session.is_none() {
                let _ = self.reopen_in(&mut st, place);
            }
        }
        !self.current().lost.is_empty()
    }

    /// After `broken` failed: takes its holder again, when it still runs, which ends what it keeps that this node does not track.
    /// `true` once a holder can have none of it: it was taken again, or no holder runs there.
    pub(crate) fn reopen(&self, broken: &HolderSession) -> bool {
        let mut st = self.st();
        self.drop_gone(&mut st);
        if st.seats[broken.place as usize].session.is_some() {
            return true;
        }
        matches!(
            self.reopen_in(&mut st, broken.place),
            Ok(Some(_)) | Err(Why::NoHolder)
        )
    }

    /// Takes the holder that runs in `place`, which has no session. `Ok(None)`: it is not asked again yet, or keeps what could not be
    /// ended.
    fn reopen_in(
        &self,
        st: &mut HubState,
        place: Place,
    ) -> Result<Option<Arc<HolderSession>>, Why> {
        if st.seats[place as usize]
            .unavailable_until
            .is_some_and(|t| Instant::now() < t)
        {
            return Ok(None);
        }
        let taken = match self.open(place, self.spare.get().map(|s| s.as_ref())) {
            // A holder that still holds agents this node does not track (its own link broke while the holder lived: the node
            // already counts them ended): they are ended, not left attached and unread, and the session is used only if all were.
            Ok(o) => Ok(Self::end_unadopted_all(&o.session, o.held, o.pipes).then_some(o.session)),
            Err(why) => Err(why),
        };
        match &taken {
            Ok(Some(s)) => {
                self.take(st, s);
                // What it had of an earlier session's agents was ended.
                self.current()
                    .lost
                    .retain(|(l, _)| (l.pid, l.start) != (s.pid, s.start));
            }
            Err(Why::NoHolder) => {}
            _ => st.seats[place as usize].unavailable_until = Some(Instant::now() + BACKOFF),
        }
        if matches!(taken, Err(Why::Spared)) {
            // Operational log, not UI text.
            crate::log_line!(
                "holder: it keeps agents this node could not take up at its start (it did not answer then): they run on and are \
                 taken up at the next start"
            );
        }
        taken
    }

    fn start_and_open(&self, place: Place) -> Option<Arc<HolderSession>> {
        let pid = start_holder(
            &self.setup,
            place,
            self.start_speaking.load(Ordering::Acquire),
        )
        .ok()?;
        let end = Instant::now() + START_WAIT;
        loop {
            match self.open(place, None) {
                Ok(Opened {
                    session: s,
                    held,
                    pipes,
                }) if held.is_empty() && pipes.is_empty() => {
                    return Some(s);
                }
                Err(Why::NoHolder) if Instant::now() < end => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                _ => {
                    // It started but cannot be used (it does not admit this node, a different version): never left idle.
                    let _ = agora_platform::terminate_process(pid);
                    return None;
                }
            }
        }
    }

    /// The link version agreed with the holder, while a live session exists; the lower one of two, so nothing is said of all this
    /// node's agents that is true of the newer holder's only.
    pub fn link_version(&self) -> Option<u16> {
        self.current().live().map(|s| s.link_version).min()
    }

    /// ADR-0160 Amendment B decision 2: whether a live session has kept a confined terminal agent ([`HolderSession::start_confined`] or
    /// [`HolderSession::note_confined_kept`]). `false` with no live session.
    pub fn confined_kept(&self) -> bool {
        self.current()
            .live()
            .any(|s| s.confined_kept.load(Ordering::Acquire))
    }

    /// ADR-0202 decision 1: how long the holder a new agent would go to has owed an answer; `None` while it answers, there is none, or
    /// another can be started beside it (ADR-0079 Amendment B decision 5).
    pub fn late(&self) -> Option<Duration> {
        let newest = self.newest();
        let beside = self.beside_allowed();
        let current = self.current();
        let new = current.live().find(|s| s.takes_new(newest)).cloned();
        if let Some(s) = new {
            drop(current);
            return s.late();
        }
        if beside && current.may_start() && current.live().count() < Place::ALL.len() {
            return None;
        }
        let older = current.live().max_by_key(|s| s.link_version).cloned();
        drop(current);
        older.and_then(|s| s.late())
    }

    /// The process of the holder `agent` is in, as the ledger records it, while that has a live session.
    pub fn identity_for(&self, agent: &str) -> Option<(u32, u64)> {
        self.holding(agent).map(|s| (s.pid, s.start))
    }
}

/// ADR-0160 Amendment A decision 7 (t-6584 step 8): whether a node offers `node.holder.confined.v1`, so the window counts its confined
/// agents as kept through a restart or an update: its `sandbox.hold` is on (as the node started with it), its holder runs the
/// confining step for terminals and adapters alike (`through_holder`: [`agora_platform::HOLDER_RUNS_STEP`]), and it has a live
/// session with a holder that speaks link version 7 or later (`live_session_version`; `None`: no live session, a holder gone or never
/// had, which never counts: agent-246's read). A node with no session yet offers it once its first held start opens one (the offers
/// are read again while a link is up, which redials once). Per machine, as the window counts: an agent that live holder could not
/// take (full, an environment that is not UTF-8) still ends with the node. Linux only (`os`, the leader's decision): a macOS holder
/// from before step 7 also speaks link version 7 and answers every confined start `NotHere`, and a macOS holder never takes a
/// confined adapter, so there the word waits for macOS's real-run proof and a holder-capability distinction.
pub fn holder_confined_offered(
    os: &str,
    hold: bool,
    through_holder: bool,
    live_session_version: Option<u16>,
) -> bool {
    os == "linux"
        && hold
        && through_holder
        && live_session_version.is_some_and(|v| v >= crate::holder_link::LINK_VERSION_CONFINED)
}

/// ADR-0160 Amendment B decisions 1 and 2: whether a node offers `node.holder.confined_terminals.v1`, so the window counts its confined
/// terminal agents as kept and its confined adapters as stopping. macOS only (Linux's word says both, and the two are never offered
/// together): its `sandbox.hold` is on, it has a live keeper session of link version 7 or later, and that session has kept a confined
/// terminal agent (`kept`: a `StartConfined` it answered, or a take-up whose check passed). The link version alone cannot tell a keeper
/// from before step 7 (it answers every `StartConfined` `NotHere`) from one that runs it; a keeper that has done neither yet does not
/// count, and the window then says what it says today.
pub fn holder_confined_terminals_offered(
    os: &str,
    hold: bool,
    live_session_version: Option<u16>,
    kept: bool,
) -> bool {
    os == "macos"
        && hold
        && kept
        && live_session_version.is_some_and(|v| v >= crate::holder_link::LINK_VERSION_CONFINED)
}

/// [`holder_confined_offered`] for a running node: read at each dial and while a link is up (`offers_changed`), from the value the
/// node started with and its holder's current session (no supervisor lock).
pub struct HolderConfined {
    hold: bool,
    hub: Option<Arc<HolderHub>>,
}

impl HolderConfined {
    pub fn new(hold: bool, hub: Option<Arc<HolderHub>>) -> Self {
        Self { hold, hub }
    }

    pub fn offered(&self) -> bool {
        holder_confined_offered(
            std::env::consts::OS,
            self.hold,
            agora_platform::HOLDER_RUNS_STEP && self.hub.is_some(),
            self.hub.as_ref().and_then(|h| h.link_version()),
        )
    }

    /// t-15499: whether agents run in a holder that speaks an older link than this build, for `node.keeper.older.v1`: read from the
    /// holder's own notes, so a holder this node refuses counts too.
    pub fn older_keeper(&self) -> bool {
        self.hub.as_ref().is_some_and(|h| {
            let newest = crate::holder_link::LINK_VERSION_NEWEST;
            !crate::holder_note::older_keepers(&h.setup.home, newest).is_empty()
        })
    }

    /// [`holder_confined_terminals_offered`], read at each dial and while a link is up, like [`Self::offered`].
    pub fn terminals_offered(&self) -> bool {
        holder_confined_terminals_offered(
            std::env::consts::OS,
            self.hold,
            self.hub.as_ref().and_then(|h| h.link_version()),
            self.hub.as_ref().is_some_and(|h| h.confined_kept()),
        )
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// ADR-0160 Amendment A decision 7 (t-6584 step 8): the word is offered only with `sandbox.hold` on, on a system whose holder starts
    /// confined agents, and with a live holder session of link version 7 or later: never with none (agent-246's read) or an older one.
    #[test]
    fn a_node_says_it_keeps_its_confined_agents_only_when_its_holder_does() {
        use crate::holder_link::LINK_VERSION_CONFINED as V7;
        let linux = |hold, through, v| holder_confined_offered("linux", hold, through, v);
        assert!(linux(true, true, Some(V7)));
        assert!(linux(true, true, Some(V7 + 1)));
        assert!(!linux(true, true, Some(V7 - 1)));
        // No live session (the holder is gone, or none was had yet): never, whatever the policy (agent-246's read).
        assert!(!linux(true, true, None));
        assert!(!linux(false, true, None));
        assert!(!linux(false, true, Some(V7)));
        assert!(!linux(true, false, None));
        assert!(!linux(true, false, Some(V7)));
        // Linux only (the leader's decision): a macOS holder of link version 7 may be one from before step 7, and never takes a
        // confined adapter; Windows has no such start.
        for os in ["macos", "windows"] {
            assert!(
                !holder_confined_offered(os, true, true, Some(V7 + 1)),
                "{os}"
            );
        }
        // No holder set up: never.
        assert!(!HolderConfined::new(true, None).offered());
        assert!(!HolderConfined::new(true, None).terminals_offered());
        // A hub whose holder was never had (no such home): no live session, so not offered either.
        let hub = Arc::new(HolderHub::new(HolderSetup {
            home: std::env::temp_dir().join("agora-no-such-home"),
            exe: PathBuf::from("agora"),
        }));
        assert_eq!(hub.link_version(), None);
        assert!(!HolderConfined::new(true, Some(hub)).offered());
    }

    /// ADR-0160 Amendment B decisions 1 and 2: the terminals word is offered on macOS only, with `sandbox.hold` on, a live keeper session
    /// of link version 7 or later, and evidence that the session kept a confined terminal agent; never on Linux (its word says both)
    /// or Windows, and never on the version alone (a keeper from before step 7 negotiates 7 and answers every start `NotHere`).
    #[test]
    fn a_macos_node_says_it_keeps_its_confined_terminals_only_on_evidence() {
        use crate::holder_link::LINK_VERSION_CONFINED as V7;
        let mac = |hold, v, kept| holder_confined_terminals_offered("macos", hold, v, kept);
        assert!(mac(true, Some(V7), true));
        assert!(mac(true, Some(V7 + 1), true));
        // The version alone proves nothing: no start answered, no take-up checked yet.
        assert!(!mac(true, Some(V7), false));
        assert!(!mac(true, Some(V7 - 1), true));
        assert!(!mac(true, None, true));
        assert!(!mac(false, Some(V7), true));
        for os in ["linux", "windows"] {
            assert!(
                !holder_confined_terminals_offered(os, true, Some(V7), true),
                "{os}"
            );
        }
        // The two words are never offered together, whatever the inputs.
        for os in ["linux", "macos", "windows"] {
            for (hold, through, v, kept) in [
                (true, true, Some(V7), true),
                (true, false, Some(V7), true),
                (true, true, None, true),
            ] {
                assert!(
                    !(holder_confined_offered(os, hold, through, v)
                        && holder_confined_terminals_offered(os, hold, v, kept)),
                    "{os}"
                );
            }
        }
    }

    /// ADR-0202 decision 1: what a late answer brought for one run is never the next run's, and another agent's stays.
    #[test]
    fn late_answers_are_dropped_with_the_run_they_are_of() {
        let data = |pid| crate::holder_link::PipeData {
            info: AgentInfo {
                agent: "a".into(),
                pid,
                state: AgentState::Running,
            },
            dropped: 0,
            eof: false,
            seen: Vec::new(),
            fresh: vec![b"old".to_vec()],
        };
        let mut link = Link::default();
        link.lines.insert("a".into(), data(1));
        link.written.insert("a".into(), true);
        link.lines.insert("b".into(), data(2));
        link.forget_late("a");
        assert!(!link.lines.contains_key("a") && link.written.is_empty());
        assert!(link.lines.contains_key("b"));
    }

    /// ADR-0162 (b) step 1b: a holder of link version 4 or later takes the login on a descriptor; every older one in the environment.
    /// Where no descriptor travels to the holder (Windows, agent-204's review) every version is the environment.
    #[test]
    fn the_login_route_follows_the_holders_link_version() {
        use crate::holder_link::{
            LINK_VERSION, LINK_VERSION_PASS, LINK_VERSION_PIPES, LINK_VERSION_PROOF,
        };
        for v in [LINK_VERSION, LINK_VERSION_PIPES, LINK_VERSION_PROOF] {
            assert_eq!(login_route(v), LoginRoute::Environment, "v{v}");
        }
        let newer = if agora_platform::PASSES_DESCRIPTORS {
            LoginRoute::Descriptor
        } else {
            LoginRoute::Environment
        };
        assert_eq!(login_route(LINK_VERSION_PASS), newer);
        assert_eq!(login_route(LINK_VERSION_PASS + 1), newer);
    }

    /// Waits (up to 10 s) until `end.check` gives something other than "still out", asking with `ask` each time it is idle.
    fn settled(
        end: &Arc<EndCheck>,
        ask: impl Fn() -> io::Result<Option<ExitStatus>> + Send + Sync + Clone + 'static,
        done: impl Fn(&io::Result<Option<ExitStatus>>) -> bool,
    ) -> io::Result<Option<ExitStatus>> {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let a = ask.clone();
            let r = end.check(a);
            if done(&r) {
                return r;
            }
            assert!(Instant::now() < deadline, "the answer never came");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_list_answers_every_waiter_and_a_failed_list_knows_no_ends() {
        let a = Arc::new(EndCheck::default());
        let b = Arc::new(EndCheck::default());
        let c = Arc::new(EndCheck::default());
        let batch = || {
            vec![
                ("a".into(), a.clone()),
                ("b".into(), b.clone()),
                ("c".into(), c.clone()),
            ]
        };
        EndQueue::answer(batch(), || {
            Ok(vec![
                AgentInfo {
                    agent: "a".into(),
                    pid: 1,
                    state: AgentState::Running,
                },
                AgentInfo {
                    agent: "b".into(),
                    pid: 2,
                    state: AgentState::Exited {
                        code: Some(7),
                        signal: None,
                    },
                },
            ])
        });
        assert!(matches!(*a.lock(), EndState::Idle));
        assert!(matches!(
            *b.lock(),
            EndState::Ended(ExitStatus { code: Some(7), .. })
        ));
        assert!(matches!(
            *c.lock(),
            EndState::Unknown(io::ErrorKind::NotFound)
        ));
        let d = Arc::new(EndCheck::default());
        EndQueue::answer(
            vec![("a".into(), a.clone()), ("d".into(), d.clone())],
            || Err(io::ErrorKind::TimedOut.into()),
        );
        for check in [a, d] {
            assert!(matches!(
                *check.lock(),
                EndState::Unknown(io::ErrorKind::TimedOut)
            ));
        }
    }

    #[test]
    fn a_check_at_detach_gets_its_own_list_even_for_the_same_name() {
        let queue = Arc::new(EndQueue::default());
        let old = Arc::new(EndCheck::default());
        let new = Arc::new(EndCheck::default());
        let (taken, detached) = std::sync::mpsc::channel();
        let (go, wait) = std::sync::mpsc::channel();
        let (sent, asked) = std::sync::mpsc::channel();
        // The first worker is between detaching the queue and reading the holder.
        let ask = move || {
            taken.send(()).unwrap();
            wait.recv_timeout(Duration::from_secs(10)).unwrap();
            Ok(vec![AgentInfo {
                agent: "a".into(),
                pid: 1,
                state: AgentState::Exited {
                    code: Some(9),
                    signal: None,
                },
            }])
        };
        assert!(old.check_list(&queue, "a", ask).unwrap().is_none());
        detached.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(new
            .check_list(&queue, "a", move || {
                sent.send(()).unwrap();
                Ok(vec![AgentInfo {
                    agent: "a".into(),
                    pid: 2,
                    state: AgentState::Running,
                }])
            })
            .unwrap()
            .is_none());
        asked.recv_timeout(Duration::from_secs(10)).unwrap();
        go.send(()).unwrap();
        let got = settled(&old, || unreachable!(), |r| matches!(r, Ok(Some(_))));
        assert_eq!(got.unwrap().unwrap().code, Some(9));
        let (state, _) = new
            .answered
            .wait_timeout_while(new.lock(), Duration::from_secs(10), |s| {
                matches!(s, EndState::Asking)
            })
            .unwrap();
        assert!(matches!(*state, EndState::Idle));
    }

    /// The follow-up "held terminal end check": a holder that hangs on the question does not hold the terminal's actor (it goes on
    /// after `END_CHECK_WAIT`), one question is out at a time, and the answer is taken at a later check; an end and an error are
    /// final, and a question that panics ends the check instead of leaving it out for good.
    #[test]
    fn a_hanging_holder_never_stalls_the_end_check_and_its_answer_comes_later() {
        let end = Arc::new(EndCheck::default());
        let (release, gate) = std::sync::mpsc::channel::<()>();
        let (started_tx, started) = std::sync::mpsc::channel::<()>();
        let asked = Arc::new(AtomicU64::new(0));
        let n = Arc::clone(&asked);
        let first = end.check(move || {
            n.fetch_add(1, Ordering::SeqCst);
            let _ = started_tx.send(());
            let _ = gate.recv();
            Ok(Some(ExitStatus {
                code: Some(3),
                signal: None,
            }))
        });
        // It came back although the holder has not answered (the gate is still shut).
        assert!(matches!(first, Ok(None)));
        started.recv_timeout(Duration::from_secs(10)).unwrap();
        // While the first question is out, no second one is put.
        let n = Arc::clone(&asked);
        let again = end.check(move || {
            n.fetch_add(1, Ordering::SeqCst);
            Ok(None)
        });
        assert!(matches!(again, Ok(None)));
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        release.send(()).unwrap();
        let got = settled(&end, || Ok(None), |r| matches!(r, Ok(Some(_))));
        assert_eq!(got.unwrap().unwrap().code, Some(3));
        // Final: not asked again.
        assert_eq!(end.check(|| unreachable!()).unwrap().unwrap().code, Some(3));

        // "Still running" goes back to idle and is asked again; an error is final.
        let end = Arc::new(EndCheck::default());
        let n = Arc::new(AtomicU64::new(0));
        let (a, b) = (Arc::clone(&n), Arc::clone(&n));
        settled(
            &end,
            move || {
                a.fetch_add(1, Ordering::SeqCst);
                Ok(None)
            },
            move |_| b.load(Ordering::SeqCst) >= 2,
        )
        .unwrap();
        let e = settled(
            &end,
            || Err(io::Error::from(io::ErrorKind::NotFound)),
            |r| r.is_err(),
        );
        assert_eq!(e.unwrap_err().kind(), io::ErrorKind::NotFound);
        assert_eq!(
            end.check(|| unreachable!()).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );

        // A question that panics ends the check with an error rather than leaving it out.
        let end = Arc::new(EndCheck::default());
        let e = settled(&end, || panic!("boom"), |r| r.is_err());
        assert!(e.is_err());
    }

    #[test]
    fn is_exited_waits_for_in_flight_asking_without_releasing() {
        let end = Arc::new(EndCheck::default());
        let queue = Arc::new(EndQueue::default());
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        let started = {
            let end = Arc::clone(&end);
            let queue = Arc::clone(&queue);
            std::thread::spawn(move || {
                end.check_list(&queue, "test", move || {
                    rx.recv().unwrap();
                    Ok(vec![AgentInfo {
                        agent: "test".into(),
                        pid: 1,
                        state: AgentState::Exited {
                            code: Some(7),
                            signal: None,
                        },
                    }])
                })
            })
        };
        // Bounded wait until the first question is in flight (`EndState::Asking`).
        let deadline = Instant::now() + Duration::from_secs(2);
        while !matches!(*end.lock(), EndState::Asking) {
            assert!(
                Instant::now() < deadline,
                "first check never entered Asking"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        // Release the in-flight answer right after Entering `Asking` via a signal (no fragile sleep vs 50 ms);
        // `wait_asking = true` must wait and observe Exited.
        let (go_tx, go_rx) = std::sync::mpsc::channel::<()>();
        let releaser = std::thread::spawn(move || {
            go_rx.recv().unwrap();
            tx.send(()).unwrap();
        });
        go_tx.send(()).unwrap();
        let got = end
            .check_list_with(&queue, "test", true, || unreachable!("must not re-ask"))
            .unwrap();
        assert_eq!(got.unwrap().code, Some(7));
        releaser.join().unwrap();
        let _ = started.join().unwrap();
    }

    /// t-19402: a pipe agent is asked every 40 ms at most while anything was written by or to it in the last minute, then every 250 ms,
    /// and a line written to it ends a long wait at once.
    #[test]
    fn a_quiet_pipe_agent_is_asked_less_often_until_something_is_written_to_it() {
        let began = Instant::now();
        let waits = |state: &mut (Duration, Instant), at: Duration| -> Vec<u128> {
            (0..12)
                .map(|_| Pace::next(state, began + at).as_millis())
                .collect()
        };
        let mut state = (PIPE_POLL_MIN, began);
        let first = [2, 4, 8, 16, 32, 40, 40, 40, 40, 40, 40, 40];
        assert_eq!(waits(&mut state, Duration::ZERO), first);
        let almost = PIPE_QUIET_AFTER - Duration::from_millis(1);
        assert_eq!(waits(&mut state, almost), [40; 12]);
        let quiet = waits(&mut state, PIPE_QUIET_AFTER);
        assert_eq!(quiet[..3], [40, 80, 160]);
        assert_eq!(quiet[3..], [250; 9]);

        // The reader waits long; a line written to the agent lets it look now. The shortest of five, as a machine may be busy.
        let pace = Arc::<Pace>::default();
        let shortest = (0..5)
            .map(|_| {
                let quiet = Instant::now().checked_sub(PIPE_QUIET_AFTER).unwrap();
                *pace.state() = (PIPE_POLL_QUIET, quiet);
                let reader = Arc::clone(&pace);
                let waiting = std::thread::spawn(move || {
                    reader.wait();
                    Instant::now()
                });
                std::thread::sleep(Duration::from_millis(50));
                let written = Instant::now();
                pace.written();
                waiting.join().unwrap().saturating_duration_since(written)
            })
            .min()
            .unwrap();
        assert!(shortest < Duration::from_millis(100), "{shortest:?}");
        assert_eq!(
            pace.state().0,
            PIPE_POLL_MIN,
            "and is at the quick pace again"
        );
        // So it is when lines came, or the agent ended.
        *pace.state() = (PIPE_POLL_QUIET, began);
        pace.came();
        assert_eq!(pace.state().0, PIPE_POLL_MIN);
    }

    /// A reader that waits long ends at once when the node lets go of the agent: the stop is set and the writing side goes.
    #[test]
    fn a_resting_reader_ends_when_its_agent_is_let_go() {
        let shortest = (0..5)
            .map(|_| {
                let pace = Arc::<Pace>::default();
                let quiet = Instant::now().checked_sub(PIPE_QUIET_AFTER).unwrap();
                *pace.state() = (PIPE_POLL_QUIET, quiet);
                let stop = Arc::new(AtomicBool::new(false));
                let (writer, reader) = (Written(Arc::clone(&pace)), pace);
                let stopped = Arc::clone(&stop);
                let reading = std::thread::spawn(move || {
                    while !stopped.load(Ordering::Acquire) {
                        reader.wait();
                    }
                });
                std::thread::sleep(Duration::from_millis(50));
                let let_go = Instant::now();
                stop.store(true, Ordering::Release);
                drop(writer);
                reading.join().unwrap();
                let_go.elapsed()
            })
            .min()
            .unwrap();
        assert!(shortest < Duration::from_millis(100), "{shortest:?}");
    }

    #[test]
    fn only_a_final_error_ends_a_pipe_agent_and_a_passing_refusal_is_tried_again_a_while() {
        let io = LinkError::Io(io::Error::from(io::ErrorKind::TimedOut));
        assert!(read_error_ends(&io, 1));
        assert!(read_error_ends(&LinkError::Closed, 1));
        assert!(read_error_ends(&LinkError::Malformed("x"), 1));
        assert!(read_error_ends(
            &LinkError::Refused(Refusal::UnknownAgent, 1),
            1
        ));
        let hiccup = LinkError::Refused(Refusal::Failed, 1);
        assert!(!read_error_ends(&hiccup, 1));
        assert!(!read_error_ends(&hiccup, PIPE_RETRIES));
        assert!(read_error_ends(&hiccup, PIPE_RETRIES + 1));
    }

    /// t-13472: a silent holder is seen in the log with what was asked and how long; a quick answer, or a quick refusal, is not.
    #[test]
    fn a_late_holder_is_named_in_the_log_with_the_time_it_took() {
        fn resize() -> &'static str {
            request_name(std::any::type_name_of_val(&|| ()))
        }
        assert_eq!(resize(), "resize");
        let silent = LinkError::Io(io::Error::from(io::ErrorKind::TimedOut));
        let secs = Duration::from_secs_f32;
        assert_eq!(
            late_line("list", secs(10.04), Some(&silent)).unwrap(),
            "holder: no answer to list within 10.0 s, the link is given up"
        );
        assert_eq!(
            late_line("list", secs(4.0), None).unwrap(),
            "holder: slow, list took 4.0 s"
        );
        assert_eq!(late_line("list", secs(2.9), None), None);
        assert_eq!(late_line("list", secs(0.1), Some(&LinkError::Closed)), None);
    }
}
