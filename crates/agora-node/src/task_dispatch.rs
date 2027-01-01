//! ADR-0095 decision 5 on the node: a task's prompt is not typed over a running turn, as far as the node can tell (see
//! [`between_turns`]). A structured agent queues it like any prompt (ADR-0090); a terminal agent has no queue of its own, so the node
//! holds at most one dispatch prompt per terminal agent here and pastes it once the agent is between turns again. Plain data and a
//! clock; the pasting itself is [`paste_prompt`].
//!
//! Every dispatch that has not reached its agent yet is remembered here with its task, so a prompt that never arrives (the agent
//! stopped, ended or crashed, the queued send failed or was dropped, the paste failed) gives its task back to the board that holds it.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use agora_core::{AgentId, AgentState};
use agora_protocol::{Error, ErrorCode};

/// How long after a prompt was pasted into a terminal agent its detected state is not trusted to say "between turns": detection reads
/// the screen and may not have seen the new turn begin yet.
pub const SETTLE: Duration = Duration::from_secs(5);

/// How many dispatch prompts the node holds for one terminal agent.
pub const MAX_HELD: usize = 1;

/// How long a terminal agent's dispatch prompt is held at most. An agent that stays in a turn, waits for an answer or shows a screen
/// no rule names for longer gets it dropped, and a task on the node's broker back, so a stuck agent does not keep a task and its slot
/// for good.
pub const HOLD_FOR: Duration = Duration::from_secs(15 * 60);

/// Identifies one reservation ([`Dispatches::reserve`]): a late call of an older dispatch to an agent of the same id never acts on a
/// newer dispatch's reservation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Token(u64);

/// The task a dispatch claimed, to give back if its prompt never reaches the agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Given {
    pub agent: AgentId,
    pub task_id: String,
    /// The task is on the hub's shared board.
    pub shared: bool,
    pub(crate) anchor: Option<DispatchAnchor>,
    /// ADR-0155 slice 2: the leader's grant this give was made under (`None` for a person's dispatch).
    pub(crate) leader: Option<LeaderTag>,
}

/// ADR-0155 slice 2 (t-2128 S4): the grant a leader's give was made under. A give not yet typed into its agent when that grant ends (a
/// leader change, unbind, Remove, a renewal) or expires is dropped, and its task returns to open ("leader changed", ADR-0155 point 4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LeaderTag {
    pub(crate) project: String,
    pub(crate) grant_version: u64,
    pub(crate) expires_at_ms: u64,
    /// ADR-0169 (t-6003 S3b-3b): a flow's give, by the hash of the flow it was made under (`grant_version` is then the flow's team
    /// version): dropped when that flow is stopped, replaced or expires, never by a leader's grant ending.
    pub(crate) flow: Option<[u8; 32]>,
    /// ADR-0185 step 09c-2: a pinned flow's give names the run the owner pinned for its agent. It is typed only into that run: a give
    /// held for it is dropped and its task given back when the agent runs another one (a restart under the same id), and a give is not
    /// started for another run at all. `None` for every other give.
    pub(crate) run: Option<[u8; 16]>,
    /// Whether the grant or the flow's statement includes agents that act without asking (`include_skip_permissions`). Asked again until
    /// the prompt goes out: a structured agent's mode may change while the give waits (t-15769).
    /// A flow's give asks the statement in force instead ([`crate::mesh_server::MeshServer::flow_statement_kept`]), as it does for its end.
    pub(crate) with_skips: bool,
    /// t-15866: how often this node had ended the flow when the give began ([`Dispatches::flow_ends`]). A Stop ends the give for good, also
    /// when the same flow is in force again before anybody looks. 0 for a leader's.
    pub(crate) flow_ends: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DispatchAnchor {
    pub(crate) project: String,
    pub(crate) revision: u64,
    pub(crate) previous: Option<Vec<u8>>,
}

/// A dispatch prompt waiting for its terminal agent to be between turns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Held {
    pub prompt: String,
    pub given: Given,
}

/// What [`Dispatches::decide`] decided for a terminal agent, after its task was claimed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    /// Between turns and settled: paste now. The reservation is let go and the paste counted at once, so another dispatch at the
    /// same moment is held.
    PasteNow,
    /// Not between turns: the reservation stays; fill it with [`Dispatches::fill`].
    Hold,
}

/// One agent as the supervision loop listed it, for [`Dispatches::tick`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seen {
    pub id: AgentId,
    pub running: bool,
    pub terminal: bool,
    /// The run the agent's process runs (ADR-0185 step 09c-2), if it runs: a held give pinned to another run is dropped.
    pub run_id: Option<[u8; 16]>,
}

/// Whether a terminal agent in `state` is between turns, so a prompt may be pasted: idle, or finished and not yet seen. `Unknown`
/// counts only for a kind with no rule that says idle or done (`detects` false), which never reaches either: without that its held
/// prompts would never arrive. A kind with rules that is `unknown` (starting up, or a screen no rule names, such as a dialog) is
/// waited for: the paste ends with Enter, which could answer a dialog nobody recognised.
pub fn between_turns(state: AgentState, detects: bool) -> bool {
    !state.in_a_turn() && (state != AgentState::Unknown || !detects)
}

/// Lowercase hex SHA-256 of the prompt's UTF-8 bytes (`TaskDispatched.prompt_sha256`).
pub fn prompt_sha256(prompt: &str) -> String {
    let d = ring::digest::digest(&ring::digest::SHA256, prompt.as_bytes());
    crate::device_trust::hex(d.as_ref())
}

/// The bytes that paste `prompt` into a terminal program that turned on bracketed paste (DECSET 2004): its lines arrive as one paste,
/// so a line break does not submit part of it. The prompt holds no ESC (`agora_mesh::dispatch::build_prompt` removes every control
/// character but line break and tab, C1 included), so nothing in it can end the paste; any ESC is removed here as well.
pub fn paste_bytes(prompt: &str) -> Vec<u8> {
    let body: String = prompt.chars().filter(|&c| c != '\u{1b}').collect();
    format!("\x1b[200~{body}\x1b[201~").into_bytes()
}

/// Types `text` into a terminal agent the way a window's prompt is typed: the text, a short pause, then Enter. Two writes: a terminal
/// program that reads both in one go takes them for a paste and keeps the Enter as a newline in its input box. Blocks for the pause.
///
/// No Enter once someone else typed after the text: a person's half-written words are never sent by the node (t-17908). Gives the last write that was typed before the text, and the Enter's, or `None` when it was not pressed, also when the
/// terminal refused it. `Err`: the text itself was not written.
pub(crate) fn type_prompt_counted(
    control: &crate::terminal::InputHandle,
    text: &str,
    seen_draft: Option<crate::terminal::DraftSnap>,
    start: Option<&crate::terminal::PromptStart>,
) -> io::Result<Option<(u64, Option<u64>)>> {
    let Some((before, typed)) = control.write_typed_checked(text.as_bytes(), seen_draft, start)?
    else {
        return Ok(None);
    };
    std::thread::sleep(Duration::from_millis(150));
    Ok(Some((
        before,
        control.write_behind(typed, b"\r").unwrap_or(None),
    )))
}

/// Result of pasting a dispatch prompt and pressing Enter (t-17217).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PasteOutcome {
    /// Stop took this give back before its first write. The caller of Stop owns its release.
    Withdrawn,
    /// Both the prompt text and Enter were written.
    Entered,
    /// t-18749: the prompt text was written and someone typed behind it, so the node pressed no Enter: both stand in the box.
    HeldBack,
    /// The prompt text was written, then Enter failed for a reason other than a closed input pipe (the agent may still be alive).
    EnterMissed,
    /// The prompt text was written, then Enter failed with `BrokenPipe` (`ERROR_NO_DATA` on Windows maps to `BrokenPipe` in `std`).
    EnterPipeClosed,
}

/// True when `e` means the input pipe itself is closed (`std::io::ErrorKind::BrokenPipe`, which also covers Windows `ERROR_NO_DATA`).
pub(crate) fn is_input_pipe_closed(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::BrokenPipe
}

/// ADR-0095: pastes a dispatch prompt ([`paste_bytes`]), then, after a short pause, Enter. Blocks for the pause. An error: the text was
/// not taken whole. [`PasteOutcome::HeldBack`]: no Enter, since someone typed in the pause. [`PasteOutcome::EnterMissed`]: the text was written, Enter failed for a reason other than `BrokenPipe`.
/// [`PasteOutcome::EnterPipeClosed`]: the text was written, then Enter hit `BrokenPipe` (t-17217): on a direct (non-kept) terminal
/// when the node is not stopping (`!pastes_cut_off()`), the task is given back at once instead of waiting for `leave_as`.
pub(crate) fn paste_prompt(
    control: &crate::terminal::InputHandle,
    given: &Held,
    start: &PasteStart,
) -> io::Result<PasteOutcome> {
    let Some(paste) = control.write_paste_if(&paste_bytes(&given.prompt), || start.take())? else {
        return Ok(PasteOutcome::Withdrawn);
    };
    std::thread::sleep(Duration::from_millis(150));
    match control.enter_behind_paste(paste) {
        Ok(true) => Ok(PasteOutcome::Entered),
        Ok(false) => Ok(PasteOutcome::HeldBack),
        Err(e) => {
            crate::log_line!(
                "task {}: its prompt is in the input box of {}, but Enter was not taken ({e})",
                given.given.task_id,
                given.given.agent.as_str()
            );
            if is_input_pipe_closed(&e) {
                Ok(PasteOutcome::EnterPipeClosed)
            } else {
                Ok(PasteOutcome::EnterMissed)
            }
        }
    }
}

/// A terminal agent's hold slot.
struct Slotted {
    /// `None` while a dispatch reserved it and is claiming its task.
    held: Option<Held>,
    /// When it was reserved: a supervision round drops it only with a view of the agents taken after this, and it expires
    /// [`HOLD_FOR`] after.
    since: Instant,
    token: Token,
    /// When the live screen may be looked at again for this held prompt (paced like the agent's own detection).
    next_look: Instant,
}

/// Stop and the first write race for this one permission. Do not take the
/// dispatch lock under the terminal writer, or hold either while releasing a card.
#[derive(Clone, Default)]
pub(crate) struct PasteStart(Option<Arc<AtomicBool>>);

impl PasteStart {
    /// False means Stop already took the card back. Only an error still
    /// owned by the caller may reach the ordinary refusal path.
    pub(crate) fn enqueue<E>(self, send: impl FnOnce(Self) -> Result<(), E>) -> Result<bool, E> {
        match send(self.clone()) {
            Ok(()) => Ok(true),
            Err(_) if !self.take() => Ok(false),
            Err(e) => Err(e),
        }
    }

    pub(crate) fn take(&self) -> bool {
        self.0
            .as_ref()
            .is_none_or(|open| open.swap(false, Ordering::AcqRel))
    }
}

#[derive(Default)]
struct State {
    // Weak: a failed enqueue, a dropped job or a completed write needs no callback.
    due: Vec<(Given, Weak<AtomicBool>)>,
    held: HashMap<AgentId, Slotted>,
    /// The last reservation token given.
    tokens: u64,
    /// When a prompt was last pasted into each terminal agent (kept for [`SETTLE`]).
    pasted: HashMap<AgentId, Instant>,
    /// Dispatch prompts queued behind a structured agent's turn, by the tag the queue gave them. Forgotten only by the queue's own
    /// events ([`Dispatches::dequeued`], [`Dispatches::dropped`]): every way a queue ends (a stop, an exit, a crash, a cancel that drops
    /// it) reports its prompts, and a prompt reported sent must keep its claim even if the agent ended in the same round.
    queued: HashMap<(AgentId, u64), Given>,
    /// ADR-0147 Amendment C point 2: the tasks a dispatch claimed for each agent (`(task id, shared)`), until the task is given back,
    /// taken back, or the agent completes, releases or hands it on. An agent running one may be told of waiting messages: no person
    /// sits at its prompt for that work.
    running: HashMap<AgentId, BTreeSet<(String, bool)>>,
    /// How often each flow (project, hash) was stopped or replaced here since this node started.
    flow_ends: HashMap<(String, [u8; 32]), u64>,
    /// ADR-0169 Amendment H (t-17356): how often one card of a flow was stopped here since this node started,
    /// bounded to `MAX_FLOW_TASK_ENDS` entries with a fail-safe epoch bump when cleared.
    flow_task_ends: HashMap<(String, [u8; 32], String), u64>,
    flow_task_ends_epoch: u64,
}

impl State {
    fn untyped(&self) -> impl Iterator<Item = &Given> {
        let held = self.held.values().filter_map(|s| s.held.as_ref());
        held.map(|h| &h.given)
            .chain(self.queued.values())
            .chain(self.due.iter().filter_map(|(given, token)| {
                token
                    .upgrade()
                    .filter(|open| open.load(Ordering::Acquire))
                    .map(|_| given)
            }))
    }

    fn track_paste(&mut self, given: &Given) -> PasteStart {
        if given.leader.as_ref().and_then(|tag| tag.flow).is_none() {
            return PasteStart::default();
        }
        self.due.retain(|(_, token)| token.strong_count() != 0);
        let token = Arc::new(AtomicBool::new(true));
        self.due.push((given.clone(), Arc::downgrade(&token)));
        PasteStart(Some(token))
    }
}

/// Cap on per-card stop counters kept in memory (fail-safe epoch bump on overflow).
const MAX_FLOW_TASK_ENDS: usize = 256;

/// The node's dispatches that have not reached their agent yet.
#[derive(Default)]
pub struct Dispatches {
    state: Mutex<State>,
    pub(crate) progress: progress::Progress,
    /// The pastes on their way to a terminal, from their place in its input line until their Enter.
    pastes: Arc<()>,
    /// The node stops and waits for no paste any more: one that fails from here on was cut off by it.
    cut_off: std::sync::atomic::AtomicBool,
    /// Those that have not reached their agent, on disk (t-15701).
    pub(crate) kept: kept::Kept,
    /// The dispatches between the start of their claim and their prompt held, queued or given back (t-15709): a hand-over waits for them.
    claiming: Arc<()>,
    /// Optional supervision loop wake signal (t-16620 step 2).
    wake: std::sync::OnceLock<Arc<crate::wake::SuperviseWake>>,
}

pub(crate) mod kept;
mod progress;

fn queue_full() -> Error {
    Error::new(ErrorCode::AgentQueueFull).with("limit", MAX_HELD as i64)
}

impl Dispatches {
    pub(crate) fn track_direct(&self, given: &Given) -> PasteStart {
        self.st().track_paste(given)
    }

    pub(crate) fn set_wake(&self, wake: Arc<crate::wake::SuperviseWake>) {
        if self.wake.set(Arc::clone(&wake)).is_ok() && !self.is_empty() {
            wake.notify();
        }
    }

    fn notify_wake(&self) {
        if let Some(wake) = self.wake.get() {
            wake.notify();
        }
    }

    fn st(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// ADR-0147 Amendment C point 2: a dispatch claimed task `task_id` (of the hub's shared board when `shared`) for `agent`.
    pub fn claimed(&self, agent: &AgentId, task_id: &str, shared: bool) {
        self.st()
            .running
            .entry(agent.clone())
            .or_default()
            .insert((task_id.to_owned(), shared));
    }

    /// The dispatched task `task_id` of `agent` is over for it (given back, taken back, completed, released or handed on), on either
    /// board.
    pub fn task_over(&self, agent: &AgentId, task_id: &str) {
        let mut st = self.st();
        if let Some(tasks) = st.running.get_mut(agent) {
            tasks.retain(|(t, _)| t != task_id);
            if tasks.is_empty() {
                st.running.remove(agent);
            }
        }
    }

    /// Amendment C point 2: `agent` is running a task a dispatch claimed for it.
    pub fn runs_dispatched(&self, agent: &AgentId) -> bool {
        self.st().running.contains_key(agent)
    }

    /// t-18075 part 2 (small form): whether `(task_id, shared)` is still in `running` for `agent`.
    /// Every give of a terminal agent goes through `task_dispatch_claiming`, which calls `claimed` (actions.rs:276) before the prompt
    /// can be pasted or held; only `task_over` clears it (release/complete/handoff, transfer/take-back, or give-back). A late give-back
    /// of an older give of the same card to the same agent can clear the newer one's mark too; then nothing is typed and the newer give
    /// goes back as `Refused` (a delay, no loss).
    pub(crate) fn is_running(&self, agent: &AgentId, task_id: &str, shared: bool) -> bool {
        self.st()
            .running
            .get(agent)
            .is_some_and(|tasks| tasks.contains(&(task_id.to_owned(), shared)))
    }

    /// The tasks of the hub's shared boards that a dispatch claimed for an agent here and that are not over ([`Self::task_over`]), with it.
    pub(crate) fn shared_running(&self) -> Vec<(AgentId, String)> {
        let st = self.st();
        let shared = |(agent, tasks): (&AgentId, &BTreeSet<(String, bool)>)| {
            let tasks = tasks.iter().filter(|(_, shared)| *shared);
            tasks
                .map(|(task, _)| (agent.clone(), task.clone()))
                .collect::<Vec<_>>()
        };
        st.running.iter().flat_map(shared).collect()
    }

    /// Whether nothing is reserved, held or queued (the supervision loop then has nothing to do for dispatches).
    pub fn is_empty(&self) -> bool {
        let st = self.st();
        st.held.is_empty() && st.queued.is_empty()
    }

    /// ADR-0147: a dispatch prompt is held for `agent`, or was pasted into it within [`SETTLE`]: a notice of waiting messages waits.
    pub fn busy_with(&self, agent: &AgentId, now: Instant) -> bool {
        let st = self.st();
        st.held.contains_key(agent)
            || st
                .pasted
                .get(agent)
                .is_some_and(|t| now.saturating_duration_since(*t) < SETTLE)
    }

    /// Reserves terminal agent `agent`'s one hold slot before its task is claimed, so a second dispatch meanwhile is refused with
    /// `agent.queue_full` (`limit` 1) and claims nothing. After the claim, [`Self::decide`]; on a refused claim, [`Self::cancel`].
    pub fn reserve(&self, agent: &AgentId, now: Instant) -> Result<Token, Error> {
        let mut st = self.st();
        if st.held.contains_key(agent) {
            return Err(queue_full());
        }
        st.tokens += 1;
        let token = Token(st.tokens);
        st.held.insert(
            agent.clone(),
            Slotted {
                held: None,
                since: now,
                token,
                next_look: now,
            },
        );
        Ok(token)
    }

    /// After the claim, with the agent's state read again (`state`, `detects`): paste now when it is between turns and nothing was
    /// pasted into it in the last [`SETTLE`] (the reservation goes and the paste is counted at once), else hold. `None` when the
    /// reservation is gone (the agent stopped meanwhile: the caller gives the task back).
    pub fn decide(
        &self,
        agent: &AgentId,
        token: Token,
        state: AgentState,
        detects: bool,
        now: Instant,
    ) -> Option<Slot> {
        let mut st = self.st();
        if !matches!(st.held.get(agent), Some(Slotted { held: None, token: t, .. }) if *t == token)
        {
            return None;
        }
        let settled = st
            .pasted
            .get(agent)
            .is_none_or(|t| now.saturating_duration_since(*t) >= SETTLE);
        if between_turns(state, detects) && settled {
            st.held.remove(agent);
            st.pasted.insert(agent.clone(), now);
            Some(Slot::PasteNow)
        } else {
            Some(Slot::Hold)
        }
    }

    /// Fills the slot reserved for `held.given.agent`; false when it is gone (the agent stopped meanwhile: the caller gives the task
    /// back).
    pub fn fill(&self, token: Token, held: Held) -> bool {
        let filled = {
            let mut st = self.st();
            match st.held.get_mut(&held.given.agent) {
                Some(slot @ Slotted { held: None, .. }) if slot.token == token => {
                    slot.held = Some(held);
                    true
                }
                _ => false,
            }
        };
        if filled {
            self.notify_wake();
        }
        filled
    }

    /// Lets go of a reservation never filled (the claim was refused).
    pub fn cancel(&self, agent: &AgentId, token: Token) {
        let mut st = self.st();
        if matches!(st.held.get(agent), Some(Slotted { held: None, token: t, .. }) if *t == token) {
            st.held.remove(agent);
        }
    }

    /// Remembers a dispatch prompt queued behind a structured agent's turn under the queue's `tag`.
    pub fn queued(&self, tag: u64, given: Given) {
        {
            self.st().queued.insert((given.agent.clone(), tag), given);
        }
        self.notify_wake();
    }

    /// ADR-0155 slice 2: the leader gives `ended` says no longer stand, that have not reached their agents: a terminal agent's held prompt
    /// is taken (the slot is freed); a structured agent's queued prompt is only named, with its queue tag, and stays here: the caller takes
    /// it out of the agent's queue first and then forgets it here ([`Self::dropped`]); one the queue is sending meanwhile is left to the
    /// queue's own report (agora-ac's F1). A slot still claiming its task is left: its give checks the grant again after the claim.
    pub(crate) fn take_leader_gives(
        &self,
        ended: impl Fn(&LeaderTag) -> bool,
    ) -> (Vec<Given>, Vec<(u64, Given)>) {
        self.take_untyped(|g| g.leader.as_ref().is_some_and(&ended))
    }

    /// t-6653 (ADR-0169 decision 7): the prompts of the flow `sha256`'s gives of task `task_id` of `project` on this node's own board
    /// that have not reached their agents, taken as [`Self::take_leader_gives`] takes them: the owner stopped that task's run.
    pub(crate) fn take_flow_task_gives(
        &self,
        project: &str,
        sha256: &[u8],
        task_id: &str,
    ) -> (Vec<Given>, Vec<(u64, Given)>) {
        self.take_untyped(|g| {
            !g.shared
                && g.task_id == task_id
                && g.leader.as_ref().is_some_and(|t| {
                    t.project == project && t.flow.is_some_and(|f| f.as_slice() == sha256)
                })
        })
    }

    /// t-15678: whether a flow's give waits here, held or queued.
    pub(crate) fn waits_for_a_flow(&self) -> bool {
        !self.untyped_flow_gives().is_empty()
    }

    /// Every dispatch in the structured agents' queues, with its tag there.
    pub(crate) fn queued_gives(&self) -> Vec<(u64, Given)> {
        let st = self.st();
        st.queued.iter().map(|(k, g)| (k.1, g.clone())).collect()
    }

    /// t-15678: the flows' gives in structured agents' queues, named with their tags as [`Self::take_leader_gives`] names them.
    pub(crate) fn queued_flow_gives(&self) -> Vec<(u64, Given)> {
        self.st()
            .queued
            .iter()
            .filter(|(_, g)| g.leader.as_ref().is_some_and(|t| t.flow.is_some()))
            .map(|(k, g)| (k.1, g.clone()))
            .collect()
    }

    /// t-15866: how often the flow `sha256` of `project` was ended here ([`Self::flow_ended`]).
    pub(crate) fn flow_ends(&self, project: &str, sha256: &[u8; 32]) -> u64 {
        let st = self.st();
        let key = (project.to_owned(), *sha256);
        st.flow_ends.get(&key).copied().unwrap_or_default()
    }

    /// The flow `sha256` of `project` was stopped or replaced: no give made before now stands any more.
    pub(crate) fn flow_ended(&self, project: &str, sha256: &[u8; 32]) {
        let mut st = self.st();
        *st.flow_ends
            .entry((project.to_owned(), *sha256))
            .or_default() += 1;
        st.flow_task_ends
            .retain(|(p, s, _), _| p != project || s != sha256);
    }

    /// ADR-0169 Amendment H decision 6 (t-17356): `(epoch, count)` for `(project, sha256, task_id)`.
    /// Returning the pair avoids collision when an overflow clears `count` and increments `epoch`.
    pub(crate) fn flow_task_ends(
        &self,
        project: &str,
        sha256: &[u8; 32],
        task_id: &str,
    ) -> (u64, u64) {
        let st = self.st();
        let key = (project.to_owned(), *sha256, task_id.to_owned());
        (
            st.flow_task_ends_epoch,
            st.flow_task_ends.get(&key).copied().unwrap_or_default(),
        )
    }

    /// ADR-0169 Amendment H decision 6 (t-17356): records a one-card Stop for `(project, sha256, task_id)`.
    /// Strictly bounded to [`MAX_FLOW_TASK_ENDS`] entries; on overflow clears the map and bumps the
    /// fail-safe epoch so an in-flight give never misses a stop.
    pub(crate) fn flow_task_ended(&self, project: &str, sha256: &[u8; 32], task_id: &str) {
        let mut st = self.st();
        let key = (project.to_owned(), *sha256, task_id.to_owned());
        if !st.flow_task_ends.contains_key(&key) && st.flow_task_ends.len() >= MAX_FLOW_TASK_ENDS {
            st.flow_task_ends.clear();
            st.flow_task_ends_epoch = st.flow_task_ends_epoch.wrapping_add(1);
        }
        *st.flow_task_ends.entry(key).or_default() += 1;
    }

    /// ADR-0169 Amendment H decision 3 (t-17356): withdraws only untyped prompts for `task_id`
    /// given under a shared flow `sha256` of `project`, leaving the flow and all other cards untouched.
    pub(crate) fn take_shared_flow_task_gives(
        &self,
        project: &str,
        sha256: &[u8],
        task_id: &str,
    ) -> (Vec<Given>, Vec<(u64, Given)>) {
        self.take_untyped(|g| {
            g.shared
                && g.task_id == task_id
                && g.leader.as_ref().is_some_and(|t| {
                    t.project == project && t.flow.is_some_and(|f| f.as_slice() == sha256)
                })
        })
    }

    /// t-15769: the gives in structured agents' queues made under a leader's grant that does not include an agent that acts without
    /// asking. (A terminal agent's launch says it for the whole run.)
    pub(crate) fn queued_for_asking(&self) -> Vec<Given> {
        let st = self.st();
        let queued = st.queued.values();
        queued
            .filter(|g| {
                g.leader
                    .as_ref()
                    .is_some_and(|t| t.flow.is_none() && !t.with_skips)
            })
            .cloned()
            .collect()
    }

    /// t-15678: the flows' gives that have not reached their agents, including pastes still waiting for the writer.
    pub(crate) fn untyped_flow_gives(&self) -> Vec<Given> {
        let st = self.st();
        st.untyped()
            .filter(|g| g.leader.as_ref().is_some_and(|t| t.flow.is_some()))
            .cloned()
            .collect()
    }

    /// t-15678: exactly these gives, those that have still not reached their agents, taken as [`Self::take_leader_gives`] takes them.
    pub(crate) fn take_gives(&self, these: &[Given]) -> (Vec<Given>, Vec<(u64, Given)>) {
        self.take_untyped(|g| these.contains(g))
    }

    /// ADR-0156 slice 3 (t-3205 S6, agora-ac F1): the prompts for task `task_id` that have not reached `agent`, of the hub's shared
    /// board when `shared` and of a node's own board otherwise, taken as [`Self::take_leader_gives`] takes them: the agent no longer
    /// holds the task (the owner took it back, or it was handed on), so none may be typed into it.
    pub(crate) fn take_task_prompts(
        &self,
        agent: &AgentId,
        task_id: &str,
        shared: bool,
    ) -> (Vec<Given>, Vec<(u64, Given)>) {
        self.take_untyped(|g| g.agent == *agent && g.task_id == task_id && g.shared == shared)
    }

    /// t-15709: the gives of `project` on this node's own board that have not reached their agents (a flow's, a leader's, a person's),
    /// taken as [`Self::take_leader_gives`] takes them: the board is about to be handed over to the hub.
    pub(crate) fn take_project_gives(&self, project: &str) -> (Vec<Given>, Vec<(u64, Given)>) {
        self.take_untyped(|g| own_board_give(g, project))
    }

    /// t-15709: whether any give of `project` on this node's own board has not reached its agent. A dispatch still between its claim and
    /// its prompt counts too, of any project: until then it names no project here, and the hub asks again.
    pub(crate) fn has_project_gives(&self, project: &str) -> bool {
        if Arc::strong_count(&self.claiming) > 1 {
            return true;
        }
        self.st().untyped().any(|g| own_board_give(g, project))
    }

    /// The prompts `matches` picks that have not reached their agents: a terminal agent's held prompt is taken (its slot is freed); a
    /// structured agent's queued prompt is only named, with its queue tag. A slot still claiming its task is left.
    fn take_untyped(&self, matches: impl Fn(&Given) -> bool) -> (Vec<Given>, Vec<(u64, Given)>) {
        let mut st = self.st();
        let held: Vec<AgentId> = st
            .held
            .iter()
            .filter(|(_, s)| s.held.as_ref().is_some_and(|h| matches(&h.given)))
            .map(|(a, _)| a.clone())
            .collect();
        let mut held: Vec<_> = held
            .into_iter()
            .filter_map(|a| st.held.remove(&a).and_then(|s| s.held).map(|h| h.given))
            .collect();
        st.due.retain(|(given, token)| {
            let Some(open) = token.upgrade() else {
                return false;
            };
            if !matches(given) {
                return open.load(Ordering::Acquire);
            }
            if open.swap(false, Ordering::AcqRel) {
                held.push(given.clone());
            }
            false
        });
        let queued = st
            .queued
            .iter()
            .filter(|(_, g)| matches(g))
            .map(|(k, g)| (k.1, g.clone()))
            .collect();
        (held, queued)
    }

    /// Whether the prompt queued for `agent` under `tag` is a dispatch (its task goes back to the board when it is not sent). F519067:
    /// such a prompt keeps no words in the notice that drops it, so nobody is offered to send the task again.
    pub fn is_queued(&self, agent: &AgentId, tag: u64) -> bool {
        self.st().queued.contains_key(&(agent.clone(), tag))
    }

    /// The dispatch whose prompt waits in `agent`'s queue under `tag`.
    pub(crate) fn queued_as(&self, agent: &AgentId, tag: u64) -> Option<Given> {
        self.st().queued.get(&(agent.clone(), tag)).cloned()
    }

    /// A queued prompt left the queue: sent (forgotten) or not (its task, to give back).
    pub fn dequeued(&self, agent: &AgentId, tag: u64, sent: bool) -> Option<Given> {
        let g = self.st().queued.remove(&(agent.clone(), tag));
        g.filter(|_| !sent)
    }

    /// Queued prompts that will never be sent: their tasks, to give back.
    pub fn dropped(&self, agent: &AgentId, tags: &[u64]) -> Vec<Given> {
        let mut st = self.st();
        tags.iter()
            .filter_map(|t| st.queued.remove(&(agent.clone(), *t)))
            .collect()
    }

    /// A dispatch claims its task, and holds or queues its prompt, while the result lives (t-15709).
    pub(crate) fn claiming(&self) -> Arc<()> {
        Arc::clone(&self.claiming)
    }

    /// A paste that is on its way while the result lives.
    pub(crate) fn paste(&self) -> Arc<()> {
        Arc::clone(&self.pastes)
    }

    /// Whether a paste is on its way: a node that stops lets go of no terminal in between its text and its Enter.
    pub(crate) fn pasting(&self) -> bool {
        Arc::strong_count(&self.pastes) > 1
    }

    /// The node that stops waited long enough and lets go of the terminals now.
    pub(crate) fn cut_pastes_off(&self) {
        self.cut_off
            .store(true, std::sync::atomic::Ordering::Release);
    }

    pub(crate) fn pastes_cut_off(&self) -> bool {
        self.cut_off.load(std::sync::atomic::Ordering::Acquire)
    }

    /// One round of the supervision loop, with `agents` as the supervisor listed them at `seen_at`. A terminal agent's held or reserved
    /// dispatch made before `seen_at` whose agent that list shows not running (stopped by a person or its parent, ended, crashed, gone)
    /// is dropped and never pasted; one made after it is left for the next round (the list may predate a just-started agent). One held
    /// longer than [`HOLD_FOR`] is dropped too. Queued prompts of structured agents are left to the queue's events.
    ///
    /// Then, for each running terminal agent with a held prompt, nothing pasted in the last [`SETTLE`] and its next look due, `ready`
    /// is asked (outside this lock) whether its live screen says it is between turns now and how long until the agent's own detection
    /// looks again (`(between_turns, interval)`); a held prompt whose agent is not ready is not looked at again before that interval,
    /// so holding adds no screen reads beyond normal detection. Those that are ready get their prompt handed to `deliver` (which
    /// pastes it, off this thread, and says whether it could start). Returns the tasks to give back: the dropped ones and those `deliver`
    /// could not start.
    pub fn tick(
        &self,
        agents: &[Seen],
        seen_at: Instant,
        now: Instant,
        ready: impl FnMut(&AgentId) -> (bool, Duration),
        mut deliver: impl FnMut(&Held) -> bool,
    ) -> Vec<Given> {
        self.tick_with_pastes(agents, seen_at, now, ready, |h, _| deliver(h))
    }

    pub(crate) fn tick_with_pastes(
        &self,
        agents: &[Seen],
        seen_at: Instant,
        now: Instant,
        mut ready: impl FnMut(&AgentId) -> (bool, Duration),
        mut deliver: impl FnMut(&Held, PasteStart) -> bool,
    ) -> Vec<Given> {
        let running: HashSet<&AgentId> =
            agents.iter().filter(|a| a.running).map(|a| &a.id).collect();
        let mut back = Vec::new();
        let candidates: Vec<(AgentId, Token)> = {
            let mut st = self.st();
            st.pasted
                .retain(|_, t| now.saturating_duration_since(*t) < SETTLE);
            // ADR-0185 step 09c-2: a give pinned to a run is dropped, as one for a stopped agent is, once the list taken after it was held
            // shows the agent running another run (a restart under the same id): it is never pasted into a run it was not given for.
            let other_run = |a: &AgentId, s: &Slotted| {
                s.held
                    .as_ref()
                    .and_then(|h| h.given.leader.as_ref()?.run)
                    .is_some_and(|pinned| {
                        agents
                            .iter()
                            .find(|seen| &seen.id == a)
                            .is_none_or(|seen| seen.run_id != Some(pinned))
                    })
            };
            let gone: Vec<AgentId> = st
                .held
                .iter()
                .filter(|(a, s)| {
                    ((!running.contains(a) || other_run(a, s)) && s.since < seen_at)
                        || now.saturating_duration_since(s.since) >= HOLD_FOR
                })
                .map(|(a, _)| a.clone())
                .collect();
            for a in gone {
                if let Some(Slotted { held: Some(h), .. }) = st.held.remove(&a) {
                    back.push(h.given);
                }
            }
            agents
                .iter()
                .filter(|a| a.running && a.terminal && !st.pasted.contains_key(&a.id))
                .filter_map(|a| match st.held.get(&a.id) {
                    Some(Slotted {
                        held: Some(_),
                        token,
                        next_look,
                        ..
                    }) if now >= *next_look => Some((a.id.clone(), *token)),
                    _ => None,
                })
                .collect()
        };
        // The live screen is read with the supervisor's lock, never with this one held.
        let looked: Vec<(AgentId, Token, bool, Duration)> = candidates
            .into_iter()
            .map(|(a, t)| {
                let (r, interval) = ready(&a);
                let shared = if r {
                    self.st()
                        .held
                        .get(&a)
                        .filter(|s| s.token == t)
                        .and_then(|s| s.held.as_ref())
                        .map(|h| &h.given)
                        .filter(|g| g.shared)
                        .cloned()
                } else {
                    None
                };
                let cleared = shared.as_ref().is_none_or(|g| self.kept.before_send(g));
                (a, t, r && cleared, interval)
            })
            .collect();
        let due: Vec<(Held, PasteStart)> = {
            let mut st = self.st();
            let mut due = Vec::new();
            let mut ready = Vec::new();
            for (a, token, r, interval) in looked {
                if r {
                    ready.push((a, token));
                } else if let Some(s) = st.held.get_mut(&a).filter(|s| s.token == token) {
                    s.next_look = now + interval;
                }
            }
            for (a, token) in ready {
                let same = matches!(st.held.get(&a), Some(Slotted { held: Some(_), token: t, .. }) if *t == token);
                if same && !st.pasted.contains_key(&a) {
                    if let Some(Slotted { held: Some(h), .. }) = st.held.remove(&a) {
                        st.pasted.insert(a, now);
                        let start = st.track_paste(&h.given);
                        due.push((h, start));
                    }
                }
            }
            due
        };
        for (h, start) in due {
            if !deliver(&h, start.clone()) && start.take() {
                back.push(h.given);
            }
        }
        back
    }
}

/// t-15709: a give of `project` (by its claim, or the grant it was made under) on this node's own board.
fn own_board_give(g: &Given, project: &str) -> bool {
    let project = agora_core::fold_project_id(project);
    let of = |p: &str| agora_core::fold_project_id(p) == project;
    !g.shared
        && (g.anchor.as_ref().is_some_and(|a| of(&a.project))
            || g.leader.as_ref().is_some_and(|t| of(&t.project)))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn given(agent: &str, task: &str) -> Given {
        Given {
            leader: None,
            agent: AgentId::new(agent),
            task_id: task.into(),
            shared: false,
            anchor: None,
        }
    }

    /// ADR-0147 Amendment C point 2: an agent runs a dispatched task from its claim until the task is over for it; another agent's
    /// or another task's end leaves it running.
    #[test]
    fn a_dispatched_task_runs_until_it_is_over_for_its_agent() {
        let d = Dispatches::default();
        let a = AgentId::new("a");
        assert!(!d.runs_dispatched(&a));
        d.claimed(&a, "t-1", false);
        d.claimed(&a, "t-2", true);
        assert!(d.runs_dispatched(&a));
        d.task_over(&AgentId::new("b"), "t-1");
        d.task_over(&a, "t-9");
        d.task_over(&a, "t-1");
        assert!(d.runs_dispatched(&a));
        d.task_over(&a, "t-2");
        assert!(!d.runs_dispatched(&a));
        assert!(d.is_empty());
    }

    #[test]
    fn t18338_t18371_stop_and_first_write_exclude_each_other() {
        let d = Dispatches::default();
        let mut g = given("b", "t-1");
        g.leader = Some(LeaderTag {
            project: "p".into(),
            grant_version: 1,
            expires_at_ms: u64::MAX,
            flow: Some([7; 32]),
            run: None,
            with_skips: false,
            flow_ends: 0,
        });
        let stop = || d.take_flow_task_gives("p", &[7; 32], "t-1").0;
        let old = d.track_direct(&g);
        assert_eq!(d.untyped_flow_gives(), [g.clone()]);
        assert!(d.has_project_gives("p"));
        assert_eq!(stop(), [g.clone()]);
        let next = d.track_direct(&g);
        assert!(!old.take());
        assert!(next.take());
        assert!(d.untyped_flow_gives().is_empty());
        assert!(!d.has_project_gives("p"));
        assert!(stop().is_empty());
    }

    #[test]
    fn t18338_stop_and_queue_refusal_return_the_card_once() {
        use crate::terminal::LineError;
        for stop_first in [true, false] {
            let start = PasteStart(Some(Arc::new(AtomicBool::new(true))));
            let stop = start.clone();
            let refused = start.enqueue(|_| {
                if stop_first {
                    assert!(stop.take());
                }
                Err(LineError::Full)
            });
            if stop_first {
                assert!(matches!(refused, Ok(false)));
            } else {
                assert!(matches!(refused, Err(LineError::Full)));
                assert!(!stop.take());
            }
        }
    }

    fn held(agent: &str, task: &str) -> Held {
        Held {
            prompt: format!("prompt {task}"),
            given: given(agent, task),
        }
    }

    fn seen(id: &str, running: bool) -> Seen {
        Seen {
            id: AgentId::new(id),
            running,
            terminal: true,
            run_id: None,
        }
    }

    /// A live screen that says `state` (for a kind that can say idle or done), looked at again after no wait.
    fn live(state: AgentState) -> impl FnMut(&AgentId) -> (bool, Duration) {
        move |_| (between_turns(state, true), Duration::ZERO)
    }

    /// Reserves, decides `Hold` and fills: a prompt held for `agent`.
    fn hold(d: &Dispatches, agent: &str, task: &str, now: Instant) {
        let a = AgentId::new(agent);
        let t = d.reserve(&a, now).unwrap();
        assert_eq!(
            d.decide(&a, t, AgentState::Working, true, now),
            Some(Slot::Hold)
        );
        assert!(d.fill(t, held(agent, task)));
    }

    #[test]
    fn unknown_is_between_turns_only_for_a_kind_that_cannot_say_idle() {
        assert!(between_turns(AgentState::Idle, true));
        assert!(between_turns(AgentState::Done, true));
        assert!(!between_turns(AgentState::Unknown, true));
        assert!(between_turns(AgentState::Unknown, false));
        assert!(!between_turns(AgentState::Working, false));
        assert!(!between_turns(AgentState::Blocked, false));
    }

    #[test]
    fn the_slot_is_reserved_before_the_claim_and_decided_again_after_it() {
        let d = Dispatches::default();
        let a = AgentId::new("a");
        let t0 = Instant::now();
        assert!(d.is_empty());
        let t = d.reserve(&a, t0).unwrap();
        // While the first claims, a second is refused and claims nothing.
        let e = d.reserve(&a, t0).unwrap_err();
        assert_eq!(e.code, ErrorCode::AgentQueueFull);
        assert_eq!(
            e.params.get("limit"),
            Some(&agora_protocol::ParamValue::Int(1))
        );
        // Decided after the claim with the state read again: a turn began meanwhile, so it is held, not pasted over it.
        assert_eq!(
            d.decide(&a, t, AgentState::Working, true, t0),
            Some(Slot::Hold)
        );
        assert!(d.fill(t, held("a", "t1")));
        assert!(d.reserve(&a, t0).is_err());
        // A refused claim lets a reservation go; a filled slot stays.
        d.cancel(&a, t);
        assert!(!d.is_empty());
        let b = AgentId::new("b");
        let tb = d.reserve(&b, t0).unwrap();
        d.cancel(&b, tb);
        let tb = d.reserve(&b, t0).unwrap();
        // Between turns at decision time: pasted, the reservation goes and the paste counts at once.
        assert_eq!(
            d.decide(&b, tb, AgentState::Idle, true, t0),
            Some(Slot::PasteNow)
        );
        assert_eq!(d.decide(&b, tb, AgentState::Idle, true, t0), None);
        let tb = d.reserve(&b, t0).unwrap();
        // Within SETTLE of that paste a second is held even though the screen still looks idle.
        assert_eq!(
            d.decide(&b, tb, AgentState::Idle, true, t0 + Duration::from_secs(1)),
            Some(Slot::Hold)
        );
    }

    #[test]
    fn an_older_dispatch_never_touches_a_newer_reservation_of_the_same_agent() {
        let d = Dispatches::default();
        let a = AgentId::new("a");
        let t0 = Instant::now();
        let old = d.reserve(&a, t0).unwrap();
        // The agent stops (the round drops the reservation) and is resumed under the same id; a new dispatch reserves.
        let later = t0 + Duration::from_millis(5);
        d.tick(
            &[seen("a", false)],
            later,
            later,
            live(AgentState::Idle),
            |_| true,
        );
        let new = d.reserve(&a, later).unwrap();
        // The old dispatch's late calls do nothing to it.
        d.cancel(&a, old);
        assert_eq!(d.decide(&a, old, AgentState::Idle, true, later), None);
        assert!(!d.fill(old, held("a", "old")));
        assert_eq!(
            d.decide(&a, new, AgentState::Working, true, later),
            Some(Slot::Hold)
        );
        assert!(d.fill(new, held("a", "new")));
    }

    #[test]
    fn the_supervision_round_pastes_a_held_prompt_only_when_the_live_screen_is_between_turns() {
        let d = Dispatches::default();
        let a = AgentId::new("a");
        let t0 = Instant::now();
        hold(&d, "a", "t1", t0);
        let later = t0 + Duration::from_millis(10);
        let mut pasted = Vec::new();
        // The live screen in a turn, waiting for an answer, or showing nothing a rule names (a dialog): nothing, whatever the list said.
        for state in [
            AgentState::Working,
            AgentState::Blocked,
            AgentState::Unknown,
        ] {
            let back = d.tick(&[seen("a", true)], later, later, live(state), |h| {
                pasted.push(h.clone());
                true
            });
            assert!(back.is_empty() && pasted.is_empty(), "{state:?}");
        }
        // Only agents with a held prompt are looked at.
        let mut asked = Vec::new();
        d.tick(
            &[seen("a", true), seen("b", true)],
            later,
            later,
            |x| {
                asked.push(x.clone());
                (false, Duration::ZERO)
            },
            |_| true,
        );
        assert_eq!(asked, vec![a.clone()]);
        // Idle on the live screen: pasted once.
        let back = d.tick(
            &[seen("a", true)],
            later,
            later,
            live(AgentState::Idle),
            |h| {
                pasted.push(h.clone());
                true
            },
        );
        assert!(back.is_empty());
        assert_eq!(pasted, vec![held("a", "t1")]);
        // A new dispatch right after is held, and not pasted until SETTLE has passed.
        let t = d.reserve(&a, later).unwrap();
        assert_eq!(
            d.decide(&a, t, AgentState::Idle, true, later),
            Some(Slot::Hold)
        );
        assert!(d.fill(t, held("a", "t2")));
        let mut next = Vec::new();
        let t1 = later + Duration::from_secs(1);
        d.tick(&[seen("a", true)], t1, t1, live(AgentState::Idle), |h| {
            next.push(h.clone());
            true
        });
        assert!(next.is_empty());
        let t2 = later + SETTLE;
        d.tick(&[seen("a", true)], t2, t2, live(AgentState::Idle), |h| {
            next.push(h.clone());
            true
        });
        assert_eq!(next, vec![held("a", "t2")]);
        // A paste that cannot start gives its task back.
        hold(&d, "a", "t3", t2);
        let t3 = t2 + SETTLE;
        let back = d.tick(&[seen("a", true)], t3, t3, live(AgentState::Idle), |_| {
            false
        });
        assert_eq!(back, vec![given("a", "t3")]);
    }

    /// A held prompt's look at the live screen follows the agent's own detection pacing: after a look that says "not yet", the next
    /// one waits the interval the agent's detection would wait.
    #[test]
    fn a_held_prompt_looks_at_the_screen_no_more_often_than_detection() {
        let d = Dispatches::default();
        let t0 = Instant::now();
        hold(&d, "a", "t1", t0);
        let interval = Duration::from_millis(800);
        let mut looks = 0;
        let mut round = |at: Instant, busy: bool| {
            let back = d.tick(
                &[seen("a", true)],
                at,
                at,
                |_| {
                    looks += 1;
                    (!busy, interval)
                },
                |_| true,
            );
            assert!(back.is_empty());
        };
        // Busy: looked at once, then not again for the interval, however many 100 ms rounds run.
        round(t0, true);
        for i in 1..8 {
            round(t0 + Duration::from_millis(100 * i), true);
        }
        round(t0 + interval, false);
        assert_eq!(looks, 2);
        assert!(
            d.is_empty(),
            "the second look found it between turns and pasted it"
        );
    }

    #[test]
    fn a_held_prompt_expires_and_its_task_comes_back() {
        let d = Dispatches::default();
        let t0 = Instant::now();
        hold(&d, "a", "t1", t0);
        let stuck = [seen("a", true)];
        let almost = t0 + HOLD_FOR - Duration::from_secs(1);
        assert!(d
            .tick(&stuck, almost, almost, live(AgentState::Blocked), |_| true)
            .is_empty());
        let over = t0 + HOLD_FOR;
        assert_eq!(
            d.tick(&stuck, over, over, live(AgentState::Blocked), |_| true),
            vec![given("a", "t1")]
        );
        assert!(d.is_empty());
    }

    /// ADR-0185 step 09c-2: a give pinned to a run is held for that run only. The agent restarting under the same id (running again, in
    /// another run) drops it as a stopped agent's is, and its task comes back; the same run, or a give with no pin, is pasted as ever.
    #[test]
    fn a_held_give_pinned_to_a_run_is_dropped_when_the_agent_runs_another_run() {
        let pinned = |agent: &str, task: &str, run: Option<[u8; 16]>| Held {
            prompt: format!("prompt {task}"),
            given: Given {
                leader: Some(LeaderTag {
                    with_skips: true,
                    flow_ends: 0,
                    project: "p".into(),
                    grant_version: 1,
                    expires_at_ms: u64::MAX,
                    flow: Some([7; 32]),
                    run,
                }),
                ..given(agent, task)
            },
        };
        let running = |id: &str, run: u8| Seen {
            run_id: Some([run; 16]),
            ..seen(id, true)
        };
        let t0 = Instant::now();
        let fill = |d: &Dispatches, h: Held| {
            let a = h.given.agent.clone();
            let t = d.reserve(&a, t0).unwrap();
            assert_eq!(
                d.decide(&a, t, AgentState::Working, true, t0),
                Some(Slot::Hold)
            );
            assert!(d.fill(t, h));
        };
        let seen_at = t0 + Duration::from_millis(5);
        // Pinned to run 1, the agent now runs run 2: dropped, task back, nothing pasted.
        let d = Dispatches::default();
        fill(&d, pinned("a", "t1", Some([1; 16])));
        let back = d.tick(
            &[running("a", 2)],
            seen_at,
            seen_at,
            live(AgentState::Idle),
            |_| panic!("pasted into another run"),
        );
        assert_eq!(back, vec![pinned("a", "t1", Some([1; 16])).given]);
        assert!(d.is_empty());
        // The agent missing from the list, or with no run known, is no longer the pinned run either.
        for list in [vec![], vec![seen("a", true)]] {
            let d = Dispatches::default();
            fill(&d, pinned("a", "t1", Some([1; 16])));
            let back = d.tick(&list, seen_at, seen_at, live(AgentState::Idle), |_| {
                panic!("pasted without the pinned run")
            });
            assert_eq!(back.len(), 1);
        }
        // The same run: pasted. A give with no pin is pasted whatever run the agent runs.
        for (held, run) in [
            (pinned("a", "t1", Some([1; 16])), 1),
            (pinned("a", "t2", None), 2),
        ] {
            let d = Dispatches::default();
            fill(&d, held.clone());
            let mut pasted = Vec::new();
            let back = d.tick(
                &[running("a", run)],
                seen_at,
                seen_at,
                live(AgentState::Idle),
                |h| {
                    pasted.push(h.clone());
                    true
                },
            );
            assert!(back.is_empty());
            assert_eq!(pasted, vec![held]);
        }
        // A list older than the hold never drops it (the list may predate a just-started agent).
        let d = Dispatches::default();
        fill(&d, pinned("a", "t1", Some([1; 16])));
        let back = d.tick(
            &[running("a", 2)],
            t0 - Duration::from_millis(1),
            seen_at,
            live(AgentState::Working),
            |_| true,
        );
        assert!(back.is_empty() && !d.is_empty());
    }

    #[test]
    fn a_stopped_agents_held_dispatches_are_dropped_and_their_tasks_come_back() {
        let d = Dispatches::default();
        let t0 = Instant::now();
        hold(&d, "a", "t1", t0);
        // A reservation of an agent that stops while its dispatch claims: dropped, so the late decision finds nothing (the caller
        // gives back).
        let c = AgentId::new("c");
        let tc = d.reserve(&c, t0).unwrap();
        let seen_at = t0 + Duration::from_millis(5);
        let back = d.tick(
            &[seen("a", false)],
            seen_at,
            seen_at,
            live(AgentState::Idle),
            |_| panic!("a stopped agent's prompt was pasted"),
        );
        assert_eq!(back, vec![given("a", "t1")]);
        assert_eq!(d.decide(&c, tc, AgentState::Idle, true, seen_at), None);
        assert!(!d.fill(tc, held("c", "t3")));
        assert!(d.is_empty());
    }

    #[test]
    fn a_queued_prompt_sent_just_before_its_agent_ended_keeps_its_claim() {
        // In one round an adapter reports the queued dispatch prompt sent and then exits: the round's list shows the agent gone, but
        // only the queue's events decide; sent means the agent has the task.
        let d = Dispatches::default();
        let a = AgentId::new("a");
        let t0 = Instant::now();
        d.queued(1, given("a", "t1"));
        d.queued(2, given("a", "t2"));
        let later = t0 + Duration::from_millis(5);
        let back = d.tick(
            &[seen("a", false)],
            later,
            later,
            live(AgentState::Idle),
            |_| true,
        );
        assert!(
            back.is_empty(),
            "the round gave back a queued task: {back:?}"
        );
        assert_eq!(d.dequeued(&a, 1, true), None);
        // The exit reports what was still queued.
        assert_eq!(d.dropped(&a, &[2]), vec![given("a", "t2")]);
        assert!(d.is_empty());
    }

    #[test]
    fn a_list_older_than_a_dispatch_does_not_drop_it() {
        // The supervision round's list was taken before a just-started agent existed; the dispatch to it came after.
        let d = Dispatches::default();
        let a = AgentId::new("new");
        let seen_at = Instant::now();
        let t0 = seen_at + Duration::from_millis(5);
        let t = d.reserve(&a, t0).unwrap();
        assert!(d
            .tick(&[], seen_at, t0, live(AgentState::Idle), |_| true)
            .is_empty());
        assert_eq!(
            d.decide(&a, t, AgentState::Idle, true, t0),
            Some(Slot::PasteNow)
        );
        // Its paste mark survives a round with an old list, so a second dispatch is still held.
        d.tick(&[], seen_at, t0, live(AgentState::Idle), |_| true);
        let t = d.reserve(&a, t0).unwrap();
        assert_eq!(
            d.decide(&a, t, AgentState::Idle, true, t0),
            Some(Slot::Hold)
        );
        assert!(d.fill(t, held("new", "t9")));
        // A newer list that shows it gone drops it.
        let after = t0 + Duration::from_millis(5);
        assert_eq!(
            d.tick(&[], after, after, live(AgentState::Idle), |_| true),
            vec![given("new", "t9")]
        );
    }

    #[test]
    fn a_queued_prompt_that_is_not_sent_gives_its_task_back() {
        let d = Dispatches::default();
        let a = AgentId::new("a");
        d.queued(1, given("a", "t1"));
        d.queued(2, given("a", "t2"));
        d.queued(3, given("a", "t3"));
        assert_eq!(d.dequeued(&a, 1, true), None);
        assert_eq!(d.dequeued(&a, 2, false), Some(given("a", "t2")));
        assert_eq!(d.dropped(&a, &[3, 99]), vec![given("a", "t3")]);
        assert_eq!(d.dequeued(&a, 1, false), None);
        assert!(d.is_empty());
    }

    #[test]
    fn a_paste_cannot_be_ended_by_the_task_text() {
        let prompt = agora_mesh::dispatch::build_prompt(
            "p",
            "t1",
            "x\u{1b}[201~ title",
            "a\u{1b}[201~\nrm -rf /\r\n\u{9b}201~ end",
            16384,
        );
        assert!(!prompt.contains('\u{1b}') && !prompt.contains('\u{9b}'));
        let text = String::from_utf8(paste_bytes(&prompt)).unwrap();
        assert!(text.starts_with("\u{1b}[200~"));
        assert_eq!(text.matches("\u{1b}[201~").count(), 1);
        assert!(text.ends_with("\u{1b}[201~"));
        assert_eq!(paste_bytes("a\u{1b}b"), b"\x1b[200~ab\x1b[201~".to_vec());
    }

    #[test]
    fn the_prompt_hash_is_lowercase_hex_sha256() {
        assert_eq!(
            prompt_sha256("test"),
            "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08"
        );
    }

    /// ADR-0155 slice 2 (t-2128 S4): a grant's gives that have not reached their agents are taken (a held prompt frees its slot, a queued
    /// one comes with its queue tag); a person's dispatch, another grant's give, and a slot still claiming its task are left.
    #[test]
    fn a_grants_untyped_gives_are_taken_and_nothing_else() {
        let d = Dispatches::default();
        let now = Instant::now();
        let tag = |version: u64| LeaderTag {
            with_skips: true,
            flow_ends: 0,
            project: "p".into(),
            grant_version: version,
            expires_at_ms: 1_000,
            flow: None,
            run: None,
        };
        let led = |agent: &str, task: &str, version: u64| Given {
            leader: Some(tag(version)),
            ..given(agent, task)
        };
        let hold = |agent: &str, g: Given| {
            let t = d.reserve(&AgentId::new(agent), now).unwrap();
            assert!(d.fill(
                t,
                Held {
                    prompt: "p".into(),
                    given: g
                }
            ));
        };
        hold("a", led("a", "t-1", 3));
        hold("b", led("b", "t-2", 2));
        hold("c", given("c", "t-3"));
        let _claiming = d.reserve(&AgentId::new("e"), now).unwrap();
        d.queued(7, led("q", "t-4", 3));
        d.queued(8, given("q", "t-5"));
        let (held, queued) = d.take_leader_gives(|t| t.project == "p" && t.grant_version == 3);
        assert_eq!(held, vec![led("a", "t-1", 3)]);
        assert_eq!(queued, vec![(7, led("q", "t-4", 3))]);
        // A queued one is only named: it stays until the caller forgets it (once out of the agent's queue) or the queue reports it.
        assert_eq!(
            d.dropped(&AgentId::new("q"), &[7]),
            vec![led("q", "t-4", 3)]
        );
        // a's slot is free again; the others stay.
        assert!(d.reserve(&AgentId::new("a"), now).is_ok());
        assert!(d.reserve(&AgentId::new("b"), now).is_err());
        assert!(d.reserve(&AgentId::new("c"), now).is_err());
        assert!(d.reserve(&AgentId::new("e"), now).is_err());
        assert_eq!(
            d.dequeued(&AgentId::new("q"), 8, false),
            Some(given("q", "t-5"))
        );
        // Expired by its time: b's give.
        let (held, _) = d.take_leader_gives(|t| t.expires_at_ms <= 1_000);
        assert_eq!(held, vec![led("b", "t-2", 2)]);
    }

    /// ADR-0156 slice 3 (t-3205 S6, agora-ac F1): an agent's untyped prompts for one task of a node's board are taken; another task's,
    /// another agent's, a shared board's and a slot still claiming are left.
    #[test]
    fn an_agents_untyped_prompts_for_one_task_are_taken_and_nothing_else() {
        let d = Dispatches::default();
        let now = Instant::now();
        let fill = |agent: &str, g: Given| {
            let t = d.reserve(&AgentId::new(agent), now).unwrap();
            assert!(d.fill(
                t,
                Held {
                    prompt: "p".into(),
                    given: g
                }
            ));
        };
        fill("a", given("a", "t-1"));
        fill("b", given("b", "t-1"));
        fill(
            "c",
            Given {
                shared: true,
                ..given("c", "t-1")
            },
        );
        let _claiming = d.reserve(&AgentId::new("e"), now).unwrap();
        d.queued(7, given("q", "t-1"));
        d.queued(8, given("q", "t-2"));
        let a = AgentId::new("a");
        assert_eq!(
            d.take_task_prompts(&a, "t-1", false),
            (vec![given("a", "t-1")], vec![])
        );
        assert!(d.reserve(&a, now).is_ok(), "a's slot is free again");
        assert!(d.reserve(&AgentId::new("b"), now).is_err());
        assert!(d.reserve(&AgentId::new("c"), now).is_err());
        assert_eq!(
            d.take_task_prompts(&AgentId::new("q"), "t-1", false),
            (vec![], vec![(7, given("q", "t-1"))])
        );
        assert_eq!(
            d.take_task_prompts(&AgentId::new("e"), "t-1", false),
            (vec![], vec![])
        );
        // t-3205 S8b: a shared-board prompt is taken only as one, and frees its slot.
        let c = AgentId::new("c");
        assert_eq!(d.take_task_prompts(&c, "t-1", false), (vec![], vec![]));
        assert_eq!(
            d.take_task_prompts(&c, "t-1", true),
            (
                vec![Given {
                    shared: true,
                    ..given("c", "t-1")
                }],
                vec![]
            )
        );
        assert!(d.reserve(&c, now).is_ok(), "c's slot is free again");
    }

    #[test]
    fn fill_and_queued_wake_supervise_under_100ms() {
        let wake = Arc::new(crate::wake::SuperviseWake::new());
        wake.register(std::thread::current());
        let d = Arc::new(Dispatches::default());
        d.set_wake(Arc::clone(&wake));

        // 1. fill() wakes immediately against a 1000 ms fallback.
        let d1 = Arc::clone(&d);
        let a = AgentId::new("w-fill");
        let tok = d1.reserve(&a, Instant::now()).unwrap();
        let h = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(10));
            assert!(d1.fill(
                tok,
                Held {
                    given: given("w-fill", "t-fill"),
                    prompt: "hi".into(),
                }
            ));
        });
        let mut last = None;
        let t0 = Instant::now();
        assert!(wake.wait_timeout(Duration::from_millis(1000), &mut last));
        assert!(t0.elapsed() < Duration::from_millis(500));
        h.join().unwrap();

        // 2. queued() wakes immediately against a 1000 ms fallback.
        let d2 = Arc::clone(&d);
        let h = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(15));
            d2.queued(42, given("w-q", "t-q"));
        });
        let t1 = Instant::now();
        assert!(wake.wait_timeout(Duration::from_millis(1000), &mut last));
        assert!(t1.elapsed() < Duration::from_millis(500));
        h.join().unwrap();
    }

    #[test]
    fn is_input_pipe_closed_matches_broken_pipe_only() {
        assert!(is_input_pipe_closed(&io::Error::from(
            io::ErrorKind::BrokenPipe
        )));
        assert!(!is_input_pipe_closed(&io::Error::from(
            io::ErrorKind::WouldBlock
        )));
        assert!(!is_input_pipe_closed(&io::Error::from(
            io::ErrorKind::TimedOut
        )));
        assert!(!is_input_pipe_closed(&io::Error::from(
            io::ErrorKind::Interrupted
        )));
    }

    #[test]
    fn take_shared_flow_task_gives_only_drops_that_shared_card_and_flow_task_ends_resets() {
        let d = Dispatches::default();
        let sha = [9u8; 32];
        let tag = LeaderTag {
            project: "p".into(),
            grant_version: 1,
            expires_at_ms: u64::MAX,
            with_skips: false,
            flow: Some(sha),
            flow_ends: 0,
            run: None,
        };
        let mk = |agent: &str, task: &str, shared: bool| Given {
            leader: Some(tag.clone()),
            agent: AgentId::new(agent),
            task_id: task.into(),
            shared,
            anchor: None,
        };
        d.queued(1, mk("a1", "t-1", true));
        d.queued(2, mk("a2", "t-2", true));
        d.queued(3, mk("a3", "t-1", false));

        assert_eq!(d.flow_task_ends("p", &sha, "t-1"), (0, 0));
        d.flow_task_ended("p", &sha, "t-1");
        assert_eq!(d.flow_task_ends("p", &sha, "t-1"), (0, 1));

        let (_held, queued) = d.take_shared_flow_task_gives("p", &sha, "t-1");
        assert_eq!(queued.len(), 1);
        assert_eq!(queued[0].1.agent, AgentId::new("a1"));
        assert!(d.runs_dispatched(&AgentId::new("a2")) || !d.is_empty());

        d.flow_ended("p", &sha);
        assert_eq!(d.flow_task_ends("p", &sha, "t-1"), (0, 0));

        // Exact collision order (agent-304): card stopped once, give begins, stop arrives,
        // then 256+ others overflow and clear the map. Returning `(epoch, count)` must NOT
        // collide `(E+1, 0)` with `(E, 1)`.
        d.flow_task_ended("p", &sha, "watched");
        let at_give_start = d.flow_task_ends("p", &sha, "watched");
        assert_eq!(at_give_start, (0, 1));
        d.flow_task_ended("p", &sha, "watched");
        assert_eq!(d.flow_task_ends("p", &sha, "watched"), (0, 2));
        for i in 0..300 {
            d.flow_task_ended("p", &sha, &format!("flood-{i}"));
        }
        assert!(d.st().flow_task_ends.len() <= MAX_FLOW_TASK_ENDS);
        assert_ne!(
            d.flow_task_ends("p", &sha, "watched"),
            at_give_start,
            "pair (epoch, count) must never collide with (E, 1) after overflow"
        );
    }

    #[test]
    fn is_running_tracks_claim_and_task_over_by_board() {
        let d = Dispatches::default();
        let a = AgentId::new("a1");
        let b = AgentId::new("a2");
        assert!(!d.is_running(&a, "t-1", false));
        d.claimed(&a, "t-1", false);
        assert!(d.is_running(&a, "t-1", false));
        assert!(!d.is_running(&a, "t-1", true));
        assert!(!d.is_running(&b, "t-1", false));
        // Agent releases card -> removed from `running`; a new claim by another agent is untouched.
        d.claimed(&b, "t-1", false);
        d.task_over(&a, "t-1");
        assert!(!d.is_running(&a, "t-1", false));
        assert!(d.is_running(&b, "t-1", false));
    }
}
