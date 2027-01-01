//! Agents that start agents (ADR-0057): the node's side of `agent_start`, `agent_wait` and `agent_output`.
//!
//! What is enforced here, before and after the user decides:
//! - every start needs the user's decision, signed by a trusted device and verified on this node (ADR-0020); the decision covers a
//!   hash of the request as announced, so what starts is what the user read (`approvals::start_signed_message`);
//! - a signed grant may cover more starts of the same kind in the same folder for the asking agent; it ends when that agent exits
//!   or is stopped, or when the device that signed it no longer vouches for it (audit F290), and is never given for a folder outside
//!   the asking agent's own;
//! - the helper is never wider than the asking agent: its folder is the asker's folder, below it or a worktree of it (any other
//!   folder only by a decision that names it), and on a node that confines agents a helper of another kind may not bring a manifest
//!   the owner trusts to widen its confinement;
//! - a helper cannot start helpers unless the decision that started it allowed it, and a helper's helper never can;
//! - at most [`MAX_HELPERS`] running helpers per agent, one start in progress or waiting for the user per agent at a time (a slot
//!   reserved from the first check to the end of the start, so concurrent calls cannot pass the limits together),
//!   [`STARTS_PER_MINUTE`] attempts a minute, the node's own agent limit, and a first prompt of at most [`MAX_PROMPT`] bytes with
//!   no control characters, no bidirectional or zero-width characters and no leading `!`, `/` or `#` (shell escapes, slash and
//!   memory commands in common agents);
//! - the first prompt is typed only into a helper whose screen is idle, and Enter only while it is not blocked: a trust or
//!   permission dialog is never answered by it. Unless typed within [`PROMPT_WAIT`] it is left for the user (`agent.blocked`);
//! - `agent_wait` and `agent_output` answer only for helpers the caller started; output is the bottom of the live screen (never
//!   scrollback, ADR detection rule) or the end of a chat agent's transcript, size-limited.
//!
//! Every refusal before asking is an `AgentStartRefused` event (one per minute for rate refusals, agent-written fields cut to
//! [`MAX_FIELD`]), every helper's first prompt is a `MessagePosted` from its parent (the text, or its hash when long), and every
//! request, decision and start is in the event log.
//! Prompts, kinds and folders come from an agent: they are untrusted data and are only shown, never interpreted.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use agora_adapters::manifest::WaitScreen;
use agora_core::{AgentId, AgentState};
use agora_protocol::v1;
use agora_protocol::{Error, ErrorCode};
use serde_json::{json, Value};

use crate::approvals::{start_signed_message, HelperGrant, NodeApprovals, Pending};
use crate::daemon::EventSink;
use crate::launch_options::Requested;
use crate::mesh_server::{Helpers, StartArgs, StartOutcome};
use crate::supervisor::{AgentView, ScreenCheck, StartRequest, Supervisor, SupervisorError};

mod granted;
mod remote;
pub use remote::{
    CARDS_PER_ORIGIN, GRANT_STARTS_PER_HOUR, MAX_REMOTE_DEPTH, RUNNING_PER_ORIGIN, RUNNING_PER_RUN,
};

/// Running helpers one agent may have at once.
pub const MAX_HELPERS: usize = 3;
/// `agent_start` calls one agent may make in a minute (refused ones count).
pub const STARTS_PER_MINUTE: usize = 6;
/// The longest first prompt, in bytes; it is shown in full, so a longer one is refused rather than cut.
pub const MAX_PROMPT: usize = 16 * 1024;
/// The most starts one grant may cover.
pub const MAX_GRANT: u32 = 10;
/// The deepest helper: a user-started agent is 0, its helper 1, a helper's helper 2.
pub const MAX_DEPTH: u8 = 2;
/// Most bytes `agent_output` returns.
pub const MAX_OUTPUT_BYTES: usize = 16 * 1024;
/// The longest agent-written text (kind, folder) an `AgentStartRefused` event carries.
pub const MAX_FIELD: usize = 256;
/// A prompt up to this size is recorded as it is; a longer one by its hash.
pub const MAX_RECORDED_PROMPT: usize = 4 * 1024;
/// How long a new helper's screen may take to become idle before its first prompt is left for the user.
pub const PROMPT_WAIT: Duration = Duration::from_secs(120);
/// Between the prompt text and its Enter (a program that reads both at once takes them for a paste).
const ENTER_AFTER: Duration = Duration::from_millis(150);
/// t-6193: how long a helper's first prompt waits once a screen that waits for the person (a first-run screen, the tool's own update
/// offer: the kind's `[waits]`) was seen, so it is typed when the person has answered that screen.
const WAITS_WAIT: Duration = Duration::from_secs(600);
/// t-6193: after a helper's first prompt got its Enter, how long before a box that still holds it gets Enter again, how far apart the two
/// looks that see it held must be, and how many times.
const RESEND_AFTER: Duration = Duration::from_secs(1);
const HELD_APART: Duration = Duration::from_millis(500);
const MAX_RESENDS: u8 = 2;

/// Who started a helper, and what the decision allowed it.
#[derive(Debug, Clone)]
struct Lineage {
    parent: AgentId,
    depth: u8,
    may_start: bool,
}

/// A request waiting for the user.
#[derive(Debug, Clone)]
struct Request {
    caller: AgentId,
    kind: String,
    folder: String,
    inside: bool,
    worktree: bool,
    prompt: String,
    /// ADR-0066: `(id, label, value)` in the manifest's order, as shown on the card and signed; empty when none were asked for.
    settings: Vec<(String, String, String)>,
    /// ADR-0059 decision 5: `(id, label, skips_permissions)` in the manifest's order, as shown on the card and signed; empty when none
    /// were asked for.
    options: Vec<(String, String, bool)>,
    depth: u8,
    /// A scoped grant may cover this kind (not a shell or a plain terminal program, see `Supervisor::grantable`).
    grantable: bool,
    ticket: u64,
    /// ADR-0170: the start grant that let this start through without a card, and the project it is the grant of (the asker's); empty
    /// for every other start.
    grant_id: String,
    grant_project: String,
}

struct Prompt {
    agent: AgentId,
    parent: AgentId,
    kind: String,
    text: String,
    since: Instant,
    /// When the text's first characters went out on their own, and how many bytes they are ([`first_piece`]).
    first: Option<(Instant, usize)>,
    /// When all of the text had been sent on its way.
    typed: Option<Instant>,
    /// The state of the last write (on the terminal's input line, never on the tick): Enter waits for it.
    written: Option<Arc<Queued>>,
    /// Since when every try to write found the terminal's writer busy or its input changed.
    refused: Option<Instant>,
    agreed: Agreed,
    /// t-6193: when the last Enter was sent, and how many were sent again ([`after_enter`]).
    entered: Option<(Instant, u8)>,
    /// What became of that Enter (t-18749).
    enter: Option<Arc<Queued>>,
    /// How many times the first characters were taken for lost and typed again ([`LOST_AFTER`]).
    retyped: u8,
}

impl Prompt {
    /// Says in the node's log why it is given up ([`unsent_line`]), then what [`Self::gave_up`] gives.
    fn unsent(&self, seen: Seen) -> (AgentId, String, AgentId, &'static str) {
        let last = match seen {
            Seen::Screen(c) => Some(c),
            Seen::Gone | Seen::Reported(_) => None,
        };
        let step = match (self.first, self.typed) {
            _ if last.is_some_and(|c| c.state == Some(AgentState::Blocked)) => "dialog",
            (_, Some(_)) => "whole_text",
            (Some(_), None) => "first_characters",
            (None, None) => "never_ready",
        };
        let after = self
            .typed
            .or(self.first.map(|(at, _)| at))
            .unwrap_or(self.since);
        unsent_line(&self.agent, step, after.elapsed(), last, &self.text);
        self.gave_up()
    }

    /// The text as it is typed: in a terminal a line break would be Enter mid-prompt, so it is a space and the prompt goes as one request.
    fn line(&self) -> String {
        self.text.replace(['\n', '\t'], " ")
    }

    /// What is said of one given up: its parent, kind and agent, and the screen that waited for the person, if one did.
    fn gave_up(&self) -> (AgentId, String, AgentId, &'static str) {
        (
            self.parent.clone(),
            self.kind.clone(),
            self.agent.clone(),
            self.agreed.waits.map_or("", WaitScreen::reason),
        )
    }
}

/// What to do with a helper's first prompt now (see [`prompt_step`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Wait,
    Type,
    Enter,
    /// It never became idle, or turned blocked after the text was typed: leave it for the user.
    GiveUp,
    /// The helper is gone.
    Drop,
}

/// What the node knows of a new helper right now, for [`prompt_step`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Seen {
    /// It ended.
    Gone,
    /// A terminal agent: a fresh look at its live screen (`Supervisor::screen_check`).
    Screen(ScreenCheck),
    /// An agent without a terminal (a chat agent), by the state it reported.
    Reported(AgentState),
}

/// Consecutive fresh looks that agreed, for [`prompt_step`]; and (t-6193) the last screen seen that waits for the person.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Agreed {
    ready: u8,
    typed: u8,
    waits: Option<WaitScreen>,
    /// t-6193: after an Enter, when (since it) the first look saw the box still holding the text ([`after_enter`]).
    held: Option<Duration>,
    /// How long typed text may take to show in the box.
    settle: Duration,
}

impl Default for Agreed {
    fn default() -> Self {
        Self::within(TYPE_SETTLE)
    }
}

impl Agreed {
    fn within(settle: Duration) -> Self {
        Self {
            ready: 0,
            typed: 0,
            waits: None,
            held: None,
            settle,
        }
    }
}

/// t-6193: the fresh looks in a row that must show the empty box before the node types into it: [`LOOKS`], or as many as cover the
/// kind's `ready_after` (one look every [`LOOK_EVERY`]), so a screen the program puts over its box just after showing it is seen first.
fn ready_looks(after: Duration) -> u8 {
    let more = after.as_millis().div_ceil(LOOK_EVERY.as_millis());
    u8::try_from(more.saturating_add(1))
        .unwrap_or(u8::MAX)
        .max(LOOKS)
}

/// Fresh looks in a row that must agree before the node types, and again before it presses Enter.
const LOOKS: u8 = 2;
/// How long typed text may take to show in the box before the node gives up on sending it.
const TYPE_SETTLE: Duration = Duration::from_secs(1);
/// t-15390: the same for a prompt in an agent's startup window ([`deliver_at_startup`]) and for a helper's first one: a program that has
/// just drawn its box may still load its tools for many seconds and read nothing meanwhile. Waiting sends no key, and Enter still needs
/// [`LOOKS`] looks at exactly the text. A prompt's caller waits for the answer (the hub for 30 s), a helper's asker does not.
const START_SETTLE: Duration = Duration::from_secs(10);
const HELPER_SETTLE: Duration = Duration::from_secs(60);
/// t-15390: a helper's box that is still empty this long after the first characters went out: the program threw them away. They are typed
/// again, at most [`MAX_RETYPES`] times, and only when nothing else was written to the terminal since.
const LOST_AFTER: Duration = Duration::from_secs(15);
const MAX_RETYPES: u8 = 2;

/// The first prompt is typed only when [`LOOKS`] fresh looks in a row at the screen show the kind's empty input box (`[[ready]]`) and
/// an idle state. Enter follows only when [`LOOKS`] later fresh looks in a row show the box holding exactly the typed text with no
/// dialog or menu on screen (`[[typed]]`, `input_box`); a blocked screen, keys someone else typed, or text that did not arrive within
/// `agreed.settle` leave it for the user. A chat agent gets it when it reports idle. Pure, so the rule is tested without a terminal.
///
/// t-6193: a kind whose `[waits] ready_after_ms` is set needs the empty box for that long ([`ready_looks`]). Once a screen that waits for
/// the person was seen ([`ScreenCheck::waits`]), the prompt waits up to [`WAITS_WAIT`] instead of [`PROMPT_WAIT`], and a give-up says
/// which screen it was (`agreed.waits`).
fn prompt_step(seen: Seen, typed: Option<Duration>, waited: Duration, agreed: &mut Agreed) -> Step {
    if let Seen::Screen(ScreenCheck { waits: Some(w), .. }) = seen {
        agreed.waits = Some(w);
    }
    match (seen, typed) {
        (Seen::Gone, _) => Step::Drop,
        (Seen::Screen(_), Some(after)) if after < ENTER_AFTER => Step::Wait,
        (Seen::Screen(c), Some(after)) => {
            if c.state == Some(AgentState::Blocked) {
                return Step::GiveUp;
            }
            // t-3275: a box scrolled past its prompt row may leave the state rules nothing to read; only that box may go on unknown.
            let idle = c.state == Some(AgentState::Idle) || (c.state.is_none() && c.scrolled);
            if idle && c.shows {
                agreed.typed += 1;
                return if agreed.typed >= LOOKS {
                    Step::Enter
                } else {
                    Step::Wait
                };
            }
            agreed.typed = 0;
            if after < agreed.settle {
                Step::Wait
            } else {
                Step::GiveUp
            }
        }
        (Seen::Screen(c), None) => {
            if c.state == Some(AgentState::Idle) && c.ready {
                agreed.ready = agreed.ready.saturating_add(1);
                if agreed.ready >= ready_looks(c.ready_after) {
                    return Step::Type;
                }
                return Step::Wait;
            }
            agreed.ready = 0;
            let limit = if agreed.waits.is_some() {
                WAITS_WAIT
            } else {
                PROMPT_WAIT
            };
            if waited >= limit {
                Step::GiveUp
            } else {
                Step::Wait
            }
        }
        (Seen::Reported(AgentState::Idle), None) => Step::Type,
        (Seen::Reported(_), Some(_)) => Step::Drop,
        (Seen::Reported(_), None) if waited >= PROMPT_WAIT => Step::GiveUp,
        (Seen::Reported(_), None) => Step::Wait,
    }
}

/// t-6193: what to do on a look after a helper's first prompt got its Enter ([`after_enter`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AfterEnter {
    Wait,
    /// The box still holds exactly the text: Enter again.
    Resend,
    /// The box no longer holds it (sent), or something else is on screen, or it was sent again enough: nothing more.
    Done,
}

/// t-6193: after a helper's first prompt got its Enter (`since` then, `resent` times again), a box that still holds exactly the text with
/// an idle screen ([`ScreenCheck::shows`], a paste placeholder the program did not submit) gets Enter again when two looks at least
/// [`HELD_APART`] apart, the later one at least [`RESEND_AFTER`] after the Enter, both show it, at most [`MAX_RESENDS`] times. A look that
/// no longer shows it (the text was sent, or a slow render showed an empty box), a screen that is not idle (working, a dialog) or a helper
/// that ended ends it at once, for good: no key is ever sent after that. Pure, as [`prompt_step`].
fn after_enter(seen: Seen, since: Duration, resent: u8, agreed: &mut Agreed) -> AfterEnter {
    let Seen::Screen(c) = seen else {
        return AfterEnter::Done;
    };
    let idle = c.state == Some(AgentState::Idle) || (c.state.is_none() && c.scrolled);
    if !(idle && c.shows) || resent >= MAX_RESENDS {
        return AfterEnter::Done;
    }
    let first = *agreed.held.get_or_insert(since);
    if since >= RESEND_AFTER && since.saturating_sub(first) >= HELD_APART {
        agreed.held = None;
        AfterEnter::Resend
    } else {
        AfterEnter::Wait
    }
}

/// The states of a text (or its first characters) that [`send_text`] queued on the terminal's input line.
const TEXT_PENDING: u8 = 0;
const TEXT_WRITING: u8 = 1;
const TEXT_ABANDONED: u8 = 2;
/// All of it was written.
const TEXT_WRITTEN: u8 = 3;
/// Something else was written to the terminal since the look it rests on: nothing of it was written.
const TEXT_REFUSED: u8 = 4;

/// A write [`send_text`] or [`send_enter`] queued on a terminal's input line: what became of it (`TEXT_*`) and, once it was written, its
/// number there.
#[derive(Default)]
struct Queued {
    state: AtomicU8,
    at: AtomicU64,
}

impl std::ops::Deref for Queued {
    type Target = AtomicU8;

    fn deref(&self) -> &AtomicU8 {
        &self.state
    }
}

impl Queued {
    fn written(&self, at: u64) {
        self.at.store(at, Ordering::Release);
        self.state.store(TEXT_WRITTEN, Ordering::Release);
    }

    fn at(&self) -> u64 {
        self.at.load(Ordering::Acquire)
    }
}

/// How much of `line` goes out first, on its own (in bytes). A program may still be busy when its empty box shows, and open a dialog
/// before it reads its input: a whole text sent then would be that dialog's keys (`t` trusts a hook in Codex's review). So only the
/// first character goes out, and the rest after the box shows it ([`first_step`]). A text that starts with a sign sends its first word,
/// because one sign alone can be a shortcut (`?`, `@`); `[` is none, and the node's own notices start with it.
pub(crate) fn first_piece(line: &str) -> usize {
    let lead = line.len() - line.trim_start().len();
    let Some(c) = line[lead..].chars().next() else {
        return line.len();
    };
    if c.is_alphanumeric() || c == '[' {
        return lead + c.len_utf8();
    }
    line[lead..]
        .find(char::is_whitespace)
        .map_or(line.len(), |word| lead + word + 1)
}

/// The bytes of `line`'s first `len` bytes: as a paste where the program takes pastes and one character goes out alone, since a dialog
/// that knows pastes takes no key from it. A longer first piece stays typed: a program may read a pasted word as a file's path.
fn first_bytes(line: &str, len: usize, pastes: bool) -> Vec<u8> {
    let first = &line[..len];
    if pastes && len < line.len() && first.trim_start().chars().count() == 1 {
        crate::task_dispatch::paste_bytes(first)
    } else {
        first.as_bytes().to_vec()
    }
}

/// What to do while a text's first characters are on their way to the box ([`first_step`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum First {
    Wait,
    /// The box shows exactly them: the program reads into its box, the rest may go out.
    Rest,
    /// They did not arrive, or something else is on screen: nothing more is typed.
    GiveUp,
    Drop,
}

/// A look for a text's first characters (`head`): `shows` also when the kind's `[[typed]]` rules do not know the frame but its
/// `input_box` reads exactly them, as [`confirm_own_box`] does. Without that, a frame the rules miss would keep a stray character for
/// good, where a whole notice in the box still gets its Enter later.
fn first_look(sup: &Supervisor, agent: &AgentId, head: &str) -> Seen {
    let Some(mut check) = sup.screen_check(agent, head) else {
        return Seen::Gone;
    };
    check.shows = check.shows
        || sup.inspect_input_box(agent, |held| held.trim() == head.trim()) == Some(true);
    Seen::Screen(check)
}

/// The rest of a text goes out only when a fresh look for the first characters ([`first_look`]) shows an idle screen whose box holds
/// exactly them, within `settle`. Pure, as [`prompt_step`].
fn first_step(seen: Seen, after: Duration, settle: Duration) -> First {
    let Seen::Screen(c) = seen else {
        return First::Drop;
    };
    match c.state {
        Some(AgentState::Blocked) => First::GiveUp,
        Some(AgentState::Idle) if c.shows => First::Rest,
        _ if after < settle => First::Wait,
        _ => First::GiveUp,
    }
}

/// Whether a look shows an idle screen with the kind's empty box.
fn empty_box(c: ScreenCheck) -> bool {
    c.state == Some(AgentState::Idle) && c.ready
}

/// Queues `bytes` on the terminal's input line if a last look (`still`) agrees; `None`: it did not, and nothing was queued. They are
/// written only if nothing else was written to the terminal since just before that look, so a text never waits behind another write and
/// lands on a screen nobody looked at. `piece`: what the box holds of a text once they are written, if its rest is still to come
/// ([`take_back`]). The state says what became of them (`TEXT_*`); an abandoned one is never written.
fn send_text(
    control: &crate::terminal::InputHandle,
    bytes: Vec<u8>,
    piece: Option<String>,
    still: impl FnOnce() -> bool,
) -> Option<Result<Arc<Queued>, crate::terminal::LineError>> {
    let generation = control.try_write_generation();
    if !still() {
        return None;
    }
    let state = Arc::new(Queued::default());
    let turn = Arc::clone(&state);
    let queued = control.then(bytes.len(), move |c| {
        if !move_on(&turn, TEXT_WRITING) {
            return;
        }
        let wrote = generation.map(|g| c.write_if_unchanged(g, &bytes, || true));
        match wrote {
            Some(Ok(Some(at))) => {
                if let Some(piece) = piece {
                    c.keep_piece(at, piece);
                }
                turn.written(at);
            }
            // The terminal is gone, and may have taken some of it.
            Some(Err(_)) => {}
            Some(Ok(None)) | None => turn.store(TEXT_REFUSED, Ordering::Release),
        }
    });
    Some(queued.map(|()| state))
}

/// The rest of a text, whose first characters (typed at `sent`) were just seen in the box. A screen that changed at the last look is
/// waited for again, within the same `settle` time (t-17913): a program may draw a moment's work right behind the first character.
fn send_rest(
    control: &crate::terminal::InputHandle,
    rest: &[u8],
    look: impl Fn() -> Seen,
    sent: Instant,
    settle: Duration,
) -> Result<Arc<Queued>, StartupRefusal> {
    loop {
        let step = std::cell::Cell::new(First::Wait);
        let shown = || {
            step.set(first_step(look(), sent.elapsed(), settle));
            step.get() == First::Rest
        };
        match (send_text(control, rest.to_vec(), None, shown), step.get()) {
            (Some(queued), _) => return queued.map_err(|_| StartupRefusal::Typed),
            (None, First::Wait) => std::thread::sleep(LOOK_EVERY),
            (None, First::Drop) => return Err(StartupRefusal::Gone),
            (None, _) => return Err(StartupRefusal::Typed),
        }
    }
}

/// The first characters of an earlier text of the node are still in the box when its rest was given up (the agent was busy for longer
/// than [`TYPE_SETTLE`]). They would keep the box from ever being empty, and the agent from every later text. So the next try deletes
/// them first, one backspace for each: only while nothing else was written to the terminal since ([`InputHandle::own_piece`]) and
/// [`LOOKS`] looks and a last one show an idle screen whose box holds exactly them.
///
/// t-15390: a program that still loads may not have read them yet, and shows its empty box. They are then given back, not typed again:
/// both would arrive.
///
/// [`InputHandle::own_piece`]: crate::terminal::InputHandle::own_piece
fn take_back<'a>(
    sup: impl Fn() -> MutexGuard<'a, Supervisor>,
    agent: &AgentId,
    control: &crate::terminal::InputHandle,
    empty: impl Fn() -> bool,
) -> Option<String> {
    let piece = control.own_piece()?;
    let holds = || {
        first_step(
            first_look(&sup(), agent, &piece),
            Duration::ZERO,
            TYPE_SETTLE,
        ) == First::Rest
    };
    for look in 0..LOOKS {
        if look > 0 {
            std::thread::sleep(LOOK_EVERY);
        }
        if !holds() {
            return empty().then_some(piece);
        }
    }
    let keys = vec![0x7f; piece.chars().count()];
    // Kept on: a program that took no backspace still has it in the box.
    let Some(Ok(state)) = send_text(control, keys, Some(piece.clone()), holds) else {
        return None;
    };
    let sent = Instant::now();
    while sent.elapsed() < TYPE_SETTLE && !empty() {
        std::thread::sleep(LOOK_EVERY);
    }
    let _ = move_on(&state, TEXT_ABANDONED);
    None
}

/// Moves a queued text on from [`TEXT_PENDING`], once: whether it was still pending.
fn move_on(state: &AtomicU8, to: u8) -> bool {
    state
        .compare_exchange(TEXT_PENDING, to, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
}

/// ADR-0145: how far apart the startup rule's looks are (the supervision tick, as for a helper's first prompt).
const LOOK_EVERY: Duration = Duration::from_millis(100);
/// How far apart the looks for a text's first characters in the box are; they add to every prompt's delivery.
const FIRST_EVERY: Duration = Duration::from_millis(20);
/// For how long they are that close: a program that reads shows them well within it, and each look takes the supervisor's lock.
const FIRST_SOON: Duration = Duration::from_millis(300);

/// ADR-0145: why a prompt in an agent's startup window was not entered (the `reason` of its `agent.blocked`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartupRefusal {
    /// Its screen was not ready: nothing was typed; it may be sent again.
    NotReady,
    /// It was typed but not confirmed in the box (a dialog came up, someone else typed): no Enter; the text stays for the person.
    Typed,
    /// The agent ended meanwhile.
    Gone,
    /// ADR-0147 (review F2): the box reads one line only and the text is longer than that line has room for now: nothing was typed (it
    /// would wrap and never be seen whole, so it would stay in the box unsent). Only [`deliver_by_rule`] with `one_line` says so.
    Narrow,
    /// t-6193: nothing was typed because a screen waits for the person (a first-run screen, the tool's own update offer: the kind's
    /// `[waits]`); it may be sent again once they have answered it.
    Waits(WaitScreen),
    /// t-6447: nothing was typed because the agent's input box already holds text (a paste placeholder, keys a person typed, an earlier
    /// try's text) on an idle screen: the person finishes or clears it there, then it may be sent again. Only [`deliver_at_startup`]
    /// says so ([`box_refusal`]); a notice of waiting messages keeps `NotReady` and its own handling of a box it filled.
    BoxNotEmpty,
}

impl StartupRefusal {
    /// The `reason` of its `agent.blocked`.
    fn reason(self) -> &'static str {
        match self {
            Self::Typed => "typed",
            Self::Waits(w) => w.reason(),
            Self::BoxNotEmpty => "box_not_empty",
            Self::NotReady | Self::Narrow | Self::Gone => "not_ready",
        }
    }

    /// The error the asker gets.
    pub fn error(self, agent: &AgentId) -> Error {
        match self {
            Self::Gone => Error::new(ErrorCode::AgentNotFound).with("agent_id", agent.as_str()),
            Self::NotReady | Self::Typed | Self::Narrow | Self::Waits(_) | Self::BoxNotEmpty => {
                Error::new(ErrorCode::AgentBlocked)
                    .with("agent_id", agent.as_str())
                    .with("reason", self.reason())
            }
        }
    }
}

/// ADR-0145: a prompt for a terminal agent in its startup window ([`Supervisor::startup_gate`] gave `Gated`), delivered by the rule a
/// helper's first prompt follows ([`prompt_step`]), now: typed only when [`LOOKS`] fresh looks show its empty input box and an idle
/// state, entered only when [`LOOKS`] more show exactly the text in the box and nothing else. `Ok(())` once Enter was sent. A look that
/// is not ready ends it at once (nothing typed, `NotReady`); typed text that does not show within the rule's settle time gets no Enter
/// (`Typed`). Takes about half a second; the supervisor's lock is held only for each look. The text and its Enter are written on the
/// terminal's input line, so a program that shows its box but does not read never holds the caller: a text whose write had not begun
/// within the settle time is never written (`NotReady`, it may be sent again); one being written is `Typed`. `typing` is called once
/// the text's write began, when the rule is over (never for a prompt nothing of which was typed). Calls [`Supervisor::startup_done`]
/// whatever the outcome. `before_enter` dates a person's already typed text before Enter can end the program;
/// it does not wake the inbox and is not called when the rule never reaches Enter.
pub fn deliver_at_startup(
    supervisor: &Mutex<Supervisor>,
    agent: &AgentId,
    text: &str,
    before_enter: impl FnOnce(),
    typing: impl FnOnce(),
) -> Result<(), StartupRefusal> {
    let (outcome, last, after) = deliver_traced(
        supervisor,
        agent,
        text,
        false,
        START_SETTLE,
        before_enter,
        typing,
    );
    let outcome = outcome.map_err(|refusal| box_refusal(refusal, last));
    // t-15390: only the text's first characters went out, no dialog came up and nobody wrote since: the next try takes them back first
    // ([`take_back`]), so the asker may send the text again.
    let first_only = outcome == Err(StartupRefusal::Typed)
        && last.is_some_and(|c| c.state != Some(AgentState::Blocked))
        && supervisor
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .terminal(agent)
            .and_then(|t| t.input_handle().ok())
            .is_some_and(|c| c.own_piece().is_some());
    let outcome = if first_only {
        Err(StartupRefusal::NotReady)
    } else {
        outcome
    };
    // t-6520: a prompt typed but not entered says, in counts only, how far its text had come in the box and when it was last looked
    // at, so a report of one brings its own evidence (never the text, the screen or the agent's words).
    if outcome == Err(StartupRefusal::Typed) || first_only {
        let step = if last.is_some_and(|c| c.state == Some(AgentState::Blocked)) {
            "dialog"
        } else if first_only {
            "first_characters"
        } else {
            "whole_text"
        };
        unsent_line(agent, step, after.unwrap_or_default(), last, text);
    }
    // One that is typed but not entered has its line above, and its text is in the box for the person to enter.
    let refused = outcome
        .err()
        .filter(|r| !matches!(r, StartupRefusal::Typed | StartupRefusal::Gone))
        .map(|r| (r.reason(), last));
    supervisor
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .startup_done(agent, outcome.is_ok(), refused);
    outcome
}

/// t-6520, t-15390: a first message that was not entered, in counts and rule names only: which step it stopped at, how long after the
/// step began, and what the last look saw.
fn unsent_line(
    agent: &AgentId,
    step: &str,
    after: Duration,
    last: Option<ScreenCheck>,
    text: &str,
) {
    crate::log_line!(
        "agent prompt not entered: agent={} step={step} after_ms={} state={:?} ready={} shows={} shown={} of={}",
        agent.as_str(),
        after.as_millis(),
        last.and_then(|c| c.state),
        last.is_some_and(|c| c.ready),
        last.is_some_and(|c| c.shows),
        last.map_or(0, |c| c.shown),
        text.chars().filter(|c| !c.is_whitespace()).count()
    );
}

/// t-6447: a prompt refused as not ready whose rule's last look saw an idle screen with no empty box (`[[ready]]` does not match) and a
/// box holding typed text (`[[typed]]` matches) was refused because the box is not empty, not because the agent is still starting: the
/// person finishes or clears what is there. Any other refusal, and a look that saw anything else, stays as it is. Pure.
fn box_refusal(refusal: StartupRefusal, last: Option<ScreenCheck>) -> StartupRefusal {
    match (refusal, last) {
        (StartupRefusal::NotReady, Some(c))
            if c.state == Some(AgentState::Idle) && !c.ready && c.holds =>
        {
            StartupRefusal::BoxNotEmpty
        }
        (refusal, _) => refusal,
    }
}

/// The startup rule of [`deliver_at_startup`] on its own, for any moment (ADR-0147: a notice of waiting mesh messages is typed by it
/// too): typed only when [`LOOKS`] fresh looks show the kind's empty input box and an idle state, entered only when [`LOOKS`] more show
/// exactly `text` in the box. Leaves the agent's startup window as it is. With `one_line` (ADR-0147 review F2), nothing is typed into a
/// box that reads one line only when `text` is longer than the room it has now ([`Supervisor::box_room`], measured once the screen is
/// ready): `Narrow`.
pub fn deliver_by_rule(
    supervisor: &Mutex<Supervisor>,
    agent: &AgentId,
    text: &str,
    one_line: bool,
    typing: impl FnOnce(),
) -> Result<(), StartupRefusal> {
    deliver_by_rule_seen(supervisor, agent, text, one_line, typing).0
}

/// [`deliver_by_rule`], with the last look it took (`None`: none, or the agent was gone), so a caller can record why it refused
/// (ADR-0147's audit, t-2311). Only for that record: the look decides nothing more.
pub fn deliver_by_rule_seen(
    supervisor: &Mutex<Supervisor>,
    agent: &AgentId,
    text: &str,
    one_line: bool,
    typing: impl FnOnce(),
) -> (Result<(), StartupRefusal>, Option<ScreenCheck>) {
    let (outcome, last, _) = deliver_traced(
        supervisor,
        agent,
        text,
        one_line,
        TYPE_SETTLE,
        || {},
        typing,
    );
    (outcome, last)
}

/// [`deliver_by_rule_seen`], with how long after the text's typing its last look was taken (`None`: nothing was typed).
fn deliver_traced(
    supervisor: &Mutex<Supervisor>,
    agent: &AgentId,
    text: &str,
    one_line: bool,
    settle: Duration,
    before_enter: impl FnOnce(),
    typing: impl FnOnce(),
) -> (
    Result<(), StartupRefusal>,
    Option<ScreenCheck>,
    Option<Duration>,
) {
    let sup = || {
        supervisor
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    };
    let last = std::cell::Cell::new(None);
    let after = std::cell::Cell::new(None);
    // ADR-0190 Amendment E: the terminal's count of writes at the last look.
    let writes = std::cell::Cell::new(None);
    let look = |text: &str| {
        let sup = sup();
        writes.set(sup.terminal_writes(agent));
        let check = sup.screen_check(agent, text);
        drop(sup);
        last.set(check);
        match check {
            Some(c) => Seen::Screen(c),
            None => Seen::Gone,
        }
    };
    let input = || sup().terminal(agent).and_then(|t| t.input_handle().ok());
    // What was sent, by the state of each write. A write still waiting on the terminal's input line when the rule gives up (behind a
    // program that does not read) is never written later, and the rule knows whether anything it gave up on may be in the box (`Typed`)
    // or nothing was typed (`NotReady`).
    let first_state: std::cell::RefCell<Option<Arc<Queued>>> = std::cell::RefCell::new(None);
    let rest_state: std::cell::RefCell<Option<Arc<Queued>>> = std::cell::RefCell::new(None);
    let outcome = (|| {
        let mut agreed = Agreed::within(settle);
        // Ready: waited is zero, so a look that is not ready never waits for a better one (the asker may send it again).
        let not_ready = || match last.get().and_then(|c| c.waits) {
            // t-6193: a screen that waits for the person is said as such, never as "still starting".
            Some(w) => StartupRefusal::Waits(w),
            None => StartupRefusal::NotReady,
        };
        let unread = input().and_then(|control| {
            take_back(
                sup,
                agent,
                &control,
                || matches!(look(text), Seen::Screen(c) if empty_box(c)),
            )
        });
        loop {
            match prompt_step(look(text), None, Duration::ZERO, &mut agreed) {
                Step::Type => break,
                Step::Wait if agreed.ready > 0 => std::thread::sleep(LOOK_EVERY),
                Step::Drop => return Err(StartupRefusal::Gone),
                Step::Wait | Step::GiveUp | Step::Enter => return Err(not_ready()),
            }
        }
        // As a helper's first prompt is typed, a line break becomes a space below: the width is the text's characters.
        if one_line
            && sup()
                .box_room(agent)
                .is_some_and(|room| text.chars().count() > room)
        {
            return Err(StartupRefusal::Narrow);
        }
        // As a helper's first prompt is typed: a line break would be Enter mid-prompt.
        let line = text.replace(['\n', '\t'], " ");
        let (first, pastes) = sup()
            .typing_start(agent, &line)
            .ok_or(StartupRefusal::Gone)?;
        let control = input().ok_or(StartupRefusal::Gone)?;
        // A full line takes nothing: not typed, so it may be sent again (`NotReady`).
        let refused = |e| match e {
            crate::terminal::LineError::Full => StartupRefusal::NotReady,
            crate::terminal::LineError::NoThread(_) => StartupRefusal::Gone,
        };
        let empty = || matches!(look(text), Seen::Screen(c) if empty_box(c));
        let piece = (first < line.len()).then(|| line[..first].to_string());
        let resumed = unread.is_some();
        let mut written = match unread {
            // Already on their way: only waited for.
            Some(unread) if piece.as_ref() == Some(&unread) => {
                let on_the_way = Queued::default();
                on_the_way.store(TEXT_WRITTEN, Ordering::Release);
                Arc::new(on_the_way)
            }
            // Another text's: not mixed with this one. The next try finds them in the box and deletes them; never read, they are lost.
            Some(_) => {
                let since = Instant::now();
                while empty() {
                    if since.elapsed() >= settle {
                        control.forget_piece();
                        break;
                    }
                    std::thread::sleep(LOOK_EVERY);
                }
                return Err(StartupRefusal::NotReady);
            }
            None => send_text(&control, first_bytes(&line, first, pastes), piece, empty)
                .ok_or_else(not_ready)?
                .map_err(refused)?,
        };
        *first_state.borrow_mut() = Some(Arc::clone(&written));
        if first < line.len() {
            let (head, sent) = (&line[..first], Instant::now());
            let look = || {
                let seen = first_look(&sup(), agent, head);
                if let Seen::Screen(c) = seen {
                    last.set(Some(c));
                }
                seen
            };
            loop {
                std::thread::sleep(if sent.elapsed() < FIRST_SOON {
                    FIRST_EVERY
                } else {
                    LOOK_EVERY
                });
                if written.load(Ordering::Acquire) == TEXT_REFUSED {
                    return Err(StartupRefusal::NotReady);
                }
                let step = first_step(look(), sent.elapsed(), settle);
                after.set(Some(sent.elapsed()));
                match step {
                    First::Wait => {}
                    First::Rest => break,
                    // Waited for twice and still not in the box: the program lost them.
                    First::GiveUp if resumed && last.get().is_some_and(empty_box) => {
                        control.forget_piece();
                        return Err(StartupRefusal::NotReady);
                    }
                    First::GiveUp => return Err(StartupRefusal::Typed),
                    First::Drop => return Err(StartupRefusal::Gone),
                }
            }
            // From here the first characters are in the box, whatever becomes of the rest.
            written = send_rest(&control, &line.as_bytes()[first..], look, sent, settle)?;
            *rest_state.borrow_mut() = Some(Arc::clone(&written));
        }
        let typed = Instant::now();
        loop {
            std::thread::sleep(LOOK_EVERY);
            let seen = look(text);
            after.set(Some(typed.elapsed()));
            if written.load(Ordering::Acquire) == TEXT_REFUSED {
                return Err(if rest_state.borrow().is_some() {
                    StartupRefusal::Typed
                } else {
                    StartupRefusal::NotReady
                });
            }
            match prompt_step(seen, Some(typed.elapsed()), Duration::ZERO, &mut agreed) {
                Step::Wait => {}
                // The box shows the text while its write may still be on its way; Enter only after it ended, and a write that never
                // ends within the settle time leaves the text for the person, as text that never showed does.
                Step::Enter if written.load(Ordering::Acquire) != TEXT_WRITTEN => {
                    if typed.elapsed() >= settle {
                        return Err(StartupRefusal::Typed);
                    }
                }
                Step::Enter => break,
                Step::Drop => return Err(StartupRefusal::Gone),
                Step::GiveUp | Step::Type => return Err(StartupRefusal::Typed),
            }
        }
        let control = input().ok_or(StartupRefusal::Gone)?;
        // The text was typed. Date the person's input before Enter can end the program; the after-write
        // callback still owns the inbox wake. Notices of waiting mail pass no person's callback.
        before_enter();
        // A full line takes no Enter, and none follows what someone typed behind the text: it stays in the box for the person (`Typed`).
        enter(sup, agent, &control, writes.get(), written.at()).map_err(|e| match e {
            NoEnter::HeldBack => StartupRefusal::Typed,
            NoEnter::NoThread => StartupRefusal::Gone,
        })
    })();
    // Given up: what still waits on the line is never written. If that is the text's beginning, nothing was typed.
    if let Some(rest) = &*rest_state.borrow() {
        let _ = move_on(rest, TEXT_ABANDONED);
    }
    let mut outcome = outcome;
    if let Some(first) = &*first_state.borrow() {
        if move_on(first, TEXT_ABANDONED) && outcome == Err(StartupRefusal::Typed) {
            outcome = Err(StartupRefusal::NotReady);
        }
        // `typing` only for a text of which something was typed (it is said once a write began).
        if matches!(first.load(Ordering::Acquire), TEXT_WRITING | TEXT_WRITTEN) {
            typing();
        }
    }
    (outcome, last.get(), after.get())
}

/// Why [`enter`] pressed no Enter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NoEnter {
    /// Someone typed since the text, or the terminal's line did not take it in time.
    HeldBack,
    /// No thread could be started for it.
    NoThread,
}

/// How long [`enter`] waits for its turn on the terminal's input line.
const ENTER_WITHIN: Duration = Duration::from_secs(1);

/// Queues an Enter on the terminal's input line, written only if nobody typed since its write `typed` (t-18749); `state` says what
/// became of it. A report the window's terminal sends by itself is no typing.
fn send_enter(
    control: &crate::terminal::InputHandle,
    typed: u64,
    state: Arc<Queued>,
) -> Result<(), crate::terminal::LineError> {
    control.then(1, move |c| {
        if !move_on(&state, TEXT_WRITING) {
            return;
        }
        match c.write_behind(typed, b"\r") {
            Ok(Some(at)) => state.written(at),
            Ok(None) | Err(_) => state.store(TEXT_REFUSED, Ordering::Release),
        }
    })
}

/// The Enter of a text the box was just seen to hold, pressed only if nobody typed since the write `typed` (t-18749: between the last
/// look and the key a person's letter would go out with the text). Waits for its turn on the input line, at most [`ENTER_WITHIN`], with
/// no lock held. For a mesh notice the supervisor is told first (ADR-0190 Amendment E), with the
/// terminal's count of writes at that look, so its own report can say whether this Enter began a turn.
fn enter<'a>(
    sup: impl Fn() -> std::sync::MutexGuard<'a, Supervisor>,
    agent: &AgentId,
    control: &crate::terminal::InputHandle,
    writes: Option<u64>,
    typed: u64,
) -> Result<(), NoEnter> {
    sup().notice_entering(agent, writes);
    let state = Arc::new(Queued::default());
    let sent = match send_enter(control, typed, Arc::clone(&state)) {
        Ok(()) => {
            let since = Instant::now();
            while matches!(state.load(Ordering::Acquire), TEXT_PENDING | TEXT_WRITING)
                && since.elapsed() < ENTER_WITHIN
            {
                std::thread::sleep(Duration::from_millis(5));
            }
            // Its turn did not come: it is never written later. One being written is on its way.
            let missed =
                move_on(&state, TEXT_ABANDONED) || state.load(Ordering::Acquire) == TEXT_REFUSED;
            if missed {
                Err(NoEnter::HeldBack)
            } else {
                Ok(())
            }
        }
        Err(crate::terminal::LineError::Full) => Err(NoEnter::HeldBack),
        Err(crate::terminal::LineError::NoThread(_)) => Err(NoEnter::NoThread),
    };
    if sent.is_err() {
        sup().notice_not_entered(agent);
    }
    sent
}

/// The terminal of `agent` to type into, with its last typed write, read before the first look at a box that already holds the text.
fn typed_before_look(
    sup: &Supervisor,
    agent: &AgentId,
) -> Result<(crate::terminal::InputHandle, u64), StartupRefusal> {
    let control = sup
        .terminal(agent)
        .and_then(|t| t.input_handle().ok())
        .ok_or(StartupRefusal::Gone)?;
    // Someone writes right now.
    let typed = control
        .try_typed_generation()
        .ok_or(StartupRefusal::NotReady)?;
    Ok((control, typed))
}

/// t-2542: the box already holds exactly `text` (typed by the node on an earlier try that got no Enter): its Enter, by the rule's own
/// second half ([`prompt_step`] with the text in the box): only when [`LOOKS`] fresh looks in a row show an idle screen whose box holds
/// exactly `text` and nothing else (`[[typed]]`, `input_box`). Nothing is typed. A look that does not show it ends it at once with no
/// key sent (`NotReady`); so does an input line too full to take the Enter, and a key typed since the first look (t-18749). Returns the last look, as [`deliver_by_rule_seen`] does.
pub fn confirm_by_rule_seen(
    supervisor: &Mutex<Supervisor>,
    agent: &AgentId,
    text: &str,
) -> (Result<(), StartupRefusal>, Option<ScreenCheck>) {
    let sup = || {
        supervisor
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    };
    let mut last = None;
    let outcome = (|| {
        let mut agreed = Agreed::default();
        // As if the text had been typed long enough ago: a look that does not show it gives up at once, never waits.
        let after = Some(ENTER_AFTER.max(TYPE_SETTLE));
        let mut writes;
        let (control, typed) = typed_before_look(&sup(), agent)?;
        loop {
            {
                let s = sup();
                writes = s.terminal_writes(agent);
                last = s.screen_check(agent, text);
            }
            let seen = last.map_or(Seen::Gone, Seen::Screen);
            match prompt_step(seen, after, Duration::ZERO, &mut agreed) {
                Step::Enter => break,
                Step::Wait => std::thread::sleep(LOOK_EVERY),
                Step::Drop => return Err(StartupRefusal::Gone),
                Step::GiveUp | Step::Type => return Err(StartupRefusal::NotReady),
            }
        }
        enter(sup, agent, &control, writes, typed).map_err(|e| match e {
            NoEnter::HeldBack => StartupRefusal::NotReady,
            NoEnter::NoThread => StartupRefusal::Gone,
        })
    })();
    (outcome, last)
}

/// t-6321: the box holds exactly `text`, the node's own notice an earlier try typed, but the kind's `[[typed]]` rules do not see it
/// there (a frame or a status line they do not know): its Enter, only when [`LOOKS`] fresh looks in a row show an idle screen whose
/// box, as the kind's `input_box` reads it, is exactly `text` and nothing else ([`crate::notice_box::is_own_notice`]). Nothing is
/// typed. Without it one unconfirmed try left the notice in the box for good: every later try found the box not empty.
pub fn confirm_own_box(
    supervisor: &Mutex<Supervisor>,
    agent: &AgentId,
    text: &str,
) -> Result<(), StartupRefusal> {
    let sup = || {
        supervisor
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    };
    let mut writes = None;
    let (control, typed) = typed_before_look(&sup(), agent)?;
    for look in 0..LOOKS {
        if look > 0 {
            std::thread::sleep(LOOK_EVERY);
        }
        let s = sup();
        writes = s.terminal_writes(agent);
        let idle = s
            .screen_check(agent, text)
            .is_some_and(|c| c.state == Some(AgentState::Idle));
        let own =
            s.inspect_input_box(agent, |t| crate::notice_box::is_own_notice(t, text)) == Some(true);
        if !(idle && own) {
            return Err(StartupRefusal::NotReady);
        }
    }
    enter(sup, agent, &control, writes, typed).map_err(|e| match e {
        NoEnter::HeldBack => StartupRefusal::NotReady,
        NoEnter::NoThread => StartupRefusal::Gone,
    })
}

#[derive(Default)]
struct State {
    requests: HashMap<String, Request>,
    tickets: HashMap<u64, Option<StartOutcome>>,
    next_ticket: u64,
    lineage: HashMap<AgentId, Lineage>,
    attempts: HashMap<AgentId, VecDeque<Instant>>,
    /// ADR-0170: an asker's refused starts under a start grant in the last minute, which [`STARTS_PER_MINUTE`] bounds (a covered start
    /// is bounded by the grant's own rate): a looping agent neither fills the log nor has the grant checked again on every call.
    granted_refused: HashMap<AgentId, VecDeque<Instant>>,
    /// When a rate refusal of each agent was last recorded.
    rate_noted: HashMap<AgentId, Instant>,
    /// ADR-0170: helpers a grant started, and whether they skip permissions, until the asker's `agent_start` reply says so
    /// (agent-224's note 3; [`Helpers::skips_permissions`]).
    granted_skips: HashMap<String, bool>,
    /// Agents with a start in progress or waiting for the user: the slot is reserved before the limits are checked and kept until
    /// the start ends, so two calls cannot both pass them.
    busy: HashSet<AgentId>,
    /// t-6088 B1c: helpers whose adapter starts without the supervisor's lock, by their parent, until they are put in their place and
    /// in `lineage`: a parent's stop finds them ([`Spawner::running_helpers`]) and waits for them.
    starting: HashMap<AgentId, AgentId>,
    prompts: Vec<Prompt>,
    /// ADR-0119: starts other machines ask for (`remote`).
    remote: remote::RemoteState,
}

pub struct Spawner {
    node_id: String,
    worktree_root: PathBuf,
    sup: Arc<Mutex<Supervisor>>,
    approvals: Arc<NodeApprovals>,
    events: Option<Arc<EventSink>>,
    chat: Arc<crate::chat::ChatBoard>,
    local_anchor_git: Mutex<()>,
    git_wake: Option<Arc<crate::nudge::Nudge>>,
    /// #1119 item 3: the node's stop flag; once it is set no helper is started (`node.offline`).
    stopping: Option<Arc<AtomicBool>>,
    names: AtomicU64,
    state: Mutex<State>,
    /// Test hook (#1150, [`Self::pause_next_filing`]): where the next start says it reached, and what it waits for to go on.
    pause_filing: Mutex<Option<FilingPause>>,
    /// Test hook ([`Self::pause_after_launch`]): where the next helper's launch says it reached, and what it waits for to go on.
    pause_launch: Mutex<Option<FilingPause>>,
    /// ADR-0119: what the hub link answered, applied by [`Self::tick`] (its callbacks run on the link's thread).
    from_link: Arc<Mutex<Vec<remote::FromLink>>>,
    /// ADR-0119: `agent_output` calls for helpers on other machines, waiting for the answer ([`Self::remote_output_begin`]).
    outputs: Arc<Mutex<remote::Outputs>>,
    /// ADR-0170 (t-5861): this machine's start grants, set by the node ([`Self::with_start_grants`]); `None` keeps every start as it
    /// was (a card).
    granting: Option<Granting>,
}

/// ADR-0170: what a granted start needs besides the spawner's own state.
///
/// Lock order: `grants` before the supervisor, never the reverse (a granted start, `StartGrantSet` and `GrantList` read the running
/// agents while holding `grants`; nothing holds the supervisor and then takes `grants`). `plans` is taken alone.
pub struct Granting {
    pub grants: Arc<Mutex<crate::start_grants::StartGrants>>,
    /// The owner's signature check (`Grants::owner_signed`), done again before every start a grant covers.
    pub owner: Arc<crate::grants::Grants>,
    pub plans: Arc<Mutex<crate::start_grants::PlanReadings>>,
    /// Whether an agent, running as a run, is its project's bound leader run (ADR-0155), for a grant's `who = leader`.
    pub leader: LeaderCheck,
}

/// `(project, node, agent, run)` → the agent of that machine is the project's leader, bound to that run now.
pub type LeaderCheck = Box<dyn Fn(&str, &str, &AgentId, [u8; 16]) -> bool + Send + Sync>;

/// See [`Spawner::pause_next_filing`].
type FilingPause = (
    std::sync::mpsc::Sender<String>,
    std::sync::mpsc::Receiver<()>,
);

fn helper_limit(rule: &str, limit: usize) -> Error {
    Error::new(ErrorCode::MeshHelperLimit)
        .with("rule", rule)
        .with("limit", i64::try_from(limit).unwrap_or(i64::MAX))
}

fn not_found(agent: &str) -> Error {
    Error::new(ErrorCode::AgentNotFound).with("agent_id", agent)
}

fn invalid(field: &str) -> Error {
    Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field)
}

fn state_word(v: &AgentView) -> &'static str {
    if !v.running {
        return "exited";
    }
    match v.state {
        AgentState::Working => "working",
        AgentState::Blocked => "blocked",
        AgentState::Idle => "idle",
        AgentState::Done => "done",
        AgentState::Unknown => "unknown",
    }
}

/// `child` is `parent` or below it, both canonical.
fn within(child: &Path, parent: &Path) -> bool {
    child.starts_with(parent)
}

/// Whether the folder as inspected (the path that is shown, signed and launched) is the asker's folder or below it.
fn placed_inside(inspected: &str, mine: &Path) -> bool {
    within(Path::new(inspected), mine)
}

/// See `agora_core::text::is_hidden`: invisible characters could make the approval card show something other than what would run.
fn invisible(c: char) -> bool {
    agora_core::text::is_hidden(c)
}

/// The prompt rules that need nothing but the text.
fn check_prompt(prompt: &str) -> Result<(), Error> {
    if prompt.len() > MAX_PROMPT {
        return Err(helper_limit("prompt", MAX_PROMPT));
    }
    // Control characters would be keys the user never saw (escape sequences, Enter in the middle, Ctrl-C) when typed into a
    // terminal: only line breaks and tabs are allowed. Invisible characters could make the card lie.
    if prompt
        .chars()
        .any(|c| (c.is_control() && c != '\n' && c != '\t') || invisible(c))
    {
        return Err(invalid("prompt"));
    }
    // Common agents read a leading `!` as a shell command, `/` as one of their own commands, `#` as a memory edit, `&` as a background
    // send, `$` as a skill or shell form and `?` (in an empty box) as the shortcuts key.
    if matches!(
        prompt.trim_start().chars().next(),
        Some('!' | '/' | '#' | '&' | '$' | '?')
    ) {
        return Err(invalid("prompt"));
    }
    // A last word starting with `@` opens a file picker in common agents, which would take the Enter meant to send the prompt.
    if prompt
        .split_whitespace()
        .last()
        .is_some_and(|w| w.starts_with('@'))
    {
        return Err(invalid("prompt"));
    }
    Ok(())
}

/// `s` cut to at most `max` bytes at a character boundary.
fn cut(s: &str, max: usize) -> &str {
    let mut end = s.len().min(max);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// How a prompt is recorded: as it is when small, else by its hash.
fn recorded(prompt: &str) -> String {
    if prompt.len() <= MAX_RECORDED_PROMPT {
        return prompt.to_string();
    }
    let d = ring::digest::digest(&ring::digest::SHA256, prompt.as_bytes());
    let hex: String = d.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    format!("sha256:{hex}")
}

/// The caller's reserved slot: released when dropped (also on a panic) unless handed on to a waiting request.
struct Slot<'a> {
    spawner: &'a Spawner,
    caller: AgentId,
    kept: bool,
}

impl Drop for Slot<'_> {
    fn drop(&mut self) {
        if !self.kept {
            self.spawner.release(&self.caller);
        }
    }
}

impl Spawner {
    pub(crate) fn task_owner_context(
        &self,
        agent: &str,
        project: &str,
    ) -> Option<v1::TaskOwnerContext> {
        let agent = match agent.split_once('/') {
            Some((node, id)) if node == self.node_id => id,
            Some(_) => return None,
            None => agent,
        };
        let id = AgentId::new(agent);
        let view = self
            .sup
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .list()
            .into_iter()
            .find(|a| a.id == id && a.running && a.project == project)?;
        let context = self.observed_task_context(&view, task_place(&id, &view.worktree))?;
        (self
            .sup
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .live_run_id(&id)
            == view.run_id)
            .then_some(context)
    }

    fn observed_task_context(
        &self,
        view: &AgentView,
        (branch, head): (String, String),
    ) -> Option<v1::TaskOwnerContext> {
        let conversation_id = if view.terminal {
            Vec::new()
        } else {
            self.chat
                .task_conversation(&view.id)
                .map_or_else(Vec::new, |id| id.to_vec())
        };
        Some(v1::TaskOwnerContext {
            run_id: view.run_id?.to_vec(),
            conversation_id,
            workspace_id: String::new(),
            branch,
            head,
        })
    }

    pub(crate) fn local_owner_anchor(
        &self,
        agent: &AgentId,
        project: &str,
    ) -> Option<v1::TaskAnchor> {
        let view = self.sup.try_lock().ok()?.list().into_iter().find(|view| {
            view.id == *agent && view.running && agora_core::same_project(&view.project, project)
        })?;
        let position = if let Ok(_capture) = self.local_anchor_git.try_lock() {
            task_place(agent, &view.worktree)
        } else {
            crate::log_line!(
                "local board: Git context omitted while another assignment captures it"
            );
            (String::new(), String::new())
        };
        let mut context = self.observed_task_context(&view, position)?;
        if self.sup.try_lock().ok()?.live_run_id(agent) != view.run_id {
            return None;
        }
        if let Some(events) = &self.events {
            context.workspace_id = events.task_workspace_digest(&view);
        }
        if context.branch.len() > 256 || context.branch.chars().any(char::is_control) {
            context.branch.clear();
        }
        Some(v1::TaskAnchor {
            agent_id: format!("{}/{}", self.node_id, agent.as_str()),
            captured_at_ms: crate::grants::now_ms(),
            context: Some(context),
        })
    }

    pub fn new(
        node_id: &str,
        worktree_root: &Path,
        sup: Arc<Mutex<Supervisor>>,
        approvals: Arc<NodeApprovals>,
        events: Option<Arc<EventSink>>,
        chat: Arc<crate::chat::ChatBoard>,
    ) -> Self {
        Self {
            node_id: node_id.to_string(),
            worktree_root: worktree_root.to_path_buf(),
            sup,
            approvals,
            events,
            chat,
            local_anchor_git: Mutex::new(()),
            git_wake: None,
            stopping: None,
            names: AtomicU64::new(0),
            state: Mutex::new(State::default()),
            pause_filing: Mutex::new(None),
            pause_launch: Mutex::new(None),
            from_link: Arc::new(Mutex::new(Vec::new())),
            outputs: Arc::new(Mutex::new(HashMap::new())),
            granting: None,
        }
    }

    /// ADR-0170: starts covered by this machine's start grants need no card; one not covered while its project has a grant is refused.
    #[must_use]
    pub fn with_start_grants(mut self, granting: Granting) -> Self {
        self.granting = Some(granting);
        self
    }

    /// ADR-0170: the grants this spawner checks, for the control commands and the node's tick.
    pub fn granting(&self) -> Option<&Granting> {
        self.granting.as_ref()
    }

    /// Test hook (#1150): the next start that asks the user stops just after its request enters the approval queue, sends the
    /// request's id on the first channel, and goes on when the second one is sent to (or dropped). It waits holding the spawner's
    /// lock, as the start does there, so a decision, an expiry or the asker's end that comes meanwhile waits for the filing.
    #[doc(hidden)]
    pub fn pause_next_filing(
        &self,
    ) -> (
        std::sync::mpsc::Receiver<String>,
        std::sync::mpsc::Sender<()>,
    ) {
        let (reached_tx, reached_rx) = std::sync::mpsc::channel();
        let (go_tx, go_rx) = std::sync::mpsc::channel();
        *self.pause_filing.lock().unwrap_or_else(|e| e.into_inner()) = Some((reached_tx, go_rx));
        (reached_rx, go_tx)
    }

    /// Test hook (t-4229): the next helper that starts stops right after its launch, once the supervisor's lock is released and before
    /// its start is recorded, sends its agent id on the first channel, and goes on when the second one is sent to (or dropped). Meanwhile
    /// the node's tick may record the helper's first reports, as it can on its own in that window.
    #[doc(hidden)]
    pub fn pause_after_launch(
        &self,
    ) -> (
        std::sync::mpsc::Receiver<String>,
        std::sync::mpsc::Sender<()>,
    ) {
        let (reached_tx, reached_rx) = std::sync::mpsc::channel();
        let (go_tx, go_rx) = std::sync::mpsc::channel();
        *self.pause_launch.lock().unwrap_or_else(|e| e.into_inner()) = Some((reached_tx, go_rx));
        (reached_rx, go_tx)
    }

    /// Wakes the node's Git watcher after a helper starts (as `ControlContext::with_git_wake`).
    #[must_use]
    pub fn with_git_wake(mut self, wake: Arc<crate::nudge::Nudge>) -> Self {
        self.git_wake = Some(wake);
        self
    }

    /// #1119 item 3: the node's stop flag (see [`Self::stopping`]).
    #[must_use]
    pub fn with_stopping(mut self, stopping: Arc<AtomicBool>) -> Self {
        self.stopping = Some(stopping);
        self
    }

    /// `node.offline` once the node is stopping (ADR-0104 O2): it starts nothing more, as its commands do not.
    fn stopping(&self) -> Result<(), Error> {
        if self
            .stopping
            .as_ref()
            .is_some_and(|s| s.load(Ordering::Acquire))
        {
            return Err(Error::new(ErrorCode::NodeOffline).with("node_id", self.node_id.as_str()));
        }
        Ok(())
    }

    fn st(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn sup(&self) -> MutexGuard<'_, Supervisor> {
        self.sup.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Records a refusal (agent-written fields cut short) and hands it back.
    /// ADR-0170: the project of `caller`'s run, and the run, when a start grant is in force there.
    fn granted_project(&self, caller: &AgentId) -> Option<(String, Option<[u8; 16]>)> {
        let g = self.granting.as_ref()?;
        let view = self
            .sup()
            .list()
            .into_iter()
            .find(|v| v.id == *caller && v.running)?;
        g.grants
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .in_force(&view.project, crate::daemon::now_ms())
            .then_some((view.project, view.run_id))
    }

    /// ADR-0170: a start the project's grant decides. Covered: started at once, no card, with the kind's skip-permissions option when
    /// the grant says so and the machine's policy allows it (decision 4). Not covered: refused with the grant's code, never a card.
    fn start_granted(
        &self,
        caller: &AgentId,
        a: &StartArgs,
        project: &str,
        run: Option<[u8; 16]>,
    ) -> Result<u64, Error> {
        let folder_shown = a.folder.clone().unwrap_or_default();
        let Some(g) = self.granting.as_ref() else {
            return Err(Error::new(ErrorCode::Internal).with("incident_id", "start-grant"));
        };
        let slot = self.granted_slot(caller, &a.kind, &folder_shown)?;
        let refuse = |e: Error| self.granted_refusal(caller, &a.kind, &folder_shown, e);
        let mut req = check_prompt(&a.prompt)
            .and_then(|()| self.check(caller, a, true))
            .map_err(refuse)?;
        // A run not known yet (its first report not in) is no leader's.
        let leader = run.is_some_and(|run| (g.leader)(project, &self.node_id, caller, run));
        let skips = self
            .grant_decides(g, project, caller.as_str(), leader, &mut req)
            .map_err(refuse)?;
        // Not `may_start`: once the grant ends, a helper it started asks under the old rules, as a helper with no such decision.
        let outcome = self.launch(&req, false);
        self.granted_launched(g, &req, skips, &outcome);
        drop(slot);
        Ok(Self::new_ticket(&mut self.st(), Some(outcome)))
    }

    /// The gate before a granted start's decision: the asker's refused starts a minute (the grant's own rate replaces the attempts a
    /// minute, agent-224's Q4; past six, `mesh.rate_limited`, recorded once a minute), then the one-start-at-a-time slot of `reserve`.
    /// `caller` is the asker as this machine names it (`<origin>/<agent>` for an asker on another machine).
    fn granted_slot(&self, caller: &AgentId, kind: &str, folder: &str) -> Result<Slot<'_>, Error> {
        let mut st = self.st();
        let now = Instant::now();
        let seen = st.granted_refused.entry(caller.clone()).or_default();
        while seen
            .front()
            .is_some_and(|t| now.duration_since(*t) >= Duration::from_secs(60))
        {
            seen.pop_front();
        }
        if seen.len() >= STARTS_PER_MINUTE {
            // One record per minute, as for the attempts of `reserve`.
            let record = st
                .rate_noted
                .get(caller)
                .is_none_or(|t| now.duration_since(*t) >= Duration::from_secs(60));
            drop(st);
            let e = Error::new(ErrorCode::MeshRateLimited);
            if !record {
                return Err(e);
            }
            self.st().rate_noted.insert(caller.clone(), now);
            return Err(self.refused(caller, kind, folder, e));
        }
        if !st.busy.insert(caller.clone()) {
            drop(st);
            return Err(self.granted_refusal(caller, kind, folder, helper_limit("pending", 1)));
        }
        Ok(Slot {
            spawner: self,
            caller: caller.clone(),
            kept: false,
        })
    }

    /// The grant's decision on a checked start of `project` asked by `asker` (`leader`: the project's bound leader run): the asked
    /// options (agent-224's Q3), the plan, the machine's policy and every agent running here (decision 5). Covered: `req` carries the
    /// grant and, when the grant skips and the kind has the option, the option that skips permissions; answers whether it skips.
    fn grant_decides(
        &self,
        g: &Granting,
        project: &str,
        asker: &str,
        leader: bool,
        req: &mut Request,
    ) -> Result<bool, Error> {
        let (_, helper_project) = crate::directory::inspect(&req.folder, &self.node_id, false)?;
        let (skip, reads_plan) = {
            let sup = self.sup();
            (
                sup.skip_option(&helper_project.to_string(), &req.kind),
                sup.reads_plan(&req.kind),
            )
        };
        let now = crate::daemon::now_ms();
        let grant_skips = g
            .grants
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .skips(project)
            .unwrap_or(false);
        // agent-224's Q3: an asked option that skips permissions is the grant's to give; a grant that does not skip refuses it.
        if !grant_skips && req.options.iter().any(|(_, _, skips)| *skips) {
            return Err(Error::new(ErrorCode::AgentStartNotGranted).with("reason", "option"));
        }
        let plan = g
            .plans
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .plan(&req.kind, reads_plan, now);
        let skip_refused_by = skip.as_ref().and_then(|(_, _, refused)| *refused);
        let ask = crate::start_grants::Ask {
            asker,
            leader,
            kind: &req.kind,
            folder: Path::new(&req.folder),
        };
        let owner = Arc::clone(&g.owner);
        let verify = move |gr: &v1::StartGrant, at: u64| {
            owner.owner_signed(
                &gr.signer_device_id,
                &agora_protocol::start_grant::message_of(gr),
                &gr.signature,
                at,
            )
        };
        let granted = {
            // Every agent running on the machine counts (agent-224's note 2), read under the grants' lock, so a start counted as
            // launching by another asker (`inflight`) or already running is never missed (lock order: grants, then supervisor).
            let mut grants = g.grants.lock().unwrap_or_else(|e| e.into_inner());
            let running = self.sup().list().iter().filter(|v| v.running).count();
            let machine = crate::start_grants::Machine {
                running: u32::try_from(running).unwrap_or(u32::MAX),
                kind_skips: skip.is_some(),
                skip_refused_by,
            };
            grants.decide(project, &ask, plan, machine, now, &verify)
        }?;
        req.grant_id = granted.grant_id.clone();
        req.grant_project = project.to_string();
        if granted.skip_permissions {
            if let Some((id, label, _)) = skip {
                if !req.options.iter().any(|(o, _, _)| *o == id) {
                    req.options.push((id, label, true));
                }
            }
        }
        Ok(granted.skip_permissions)
    }

    /// After a granted launch: the grant's in-flight count goes down, and a started agent's skip is kept; a failed launch is recorded
    /// as the asker's refused start.
    fn granted_launched(&self, g: &Granting, req: &Request, skips: bool, outcome: &StartOutcome) {
        g.grants
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .launched();
        match outcome {
            Ok(agent) => {
                self.st().granted_skips.insert(agent.clone(), skips);
            }
            Err(e) => {
                self.refused(&req.caller, &req.kind, &req.folder, e.clone());
            }
        }
    }

    /// [`Self::refused`] for a granted start's refusal, counted against the asker's refused starts a minute.
    fn granted_refusal(&self, caller: &AgentId, kind: &str, folder: &str, e: Error) -> Error {
        self.st()
            .granted_refused
            .entry(caller.clone())
            .or_default()
            .push_back(Instant::now());
        if e.code == ErrorCode::AgentStartNotGranted
            && e.params.get("reason") == Some(&agora_protocol::ParamValue::Str("ended".into()))
        {
            crate::log_line!(
                "start grants: {}'s project's grant ended at a start",
                caller.as_str()
            );
        }
        self.refused(caller, kind, folder, e)
    }

    fn refused(&self, caller: &AgentId, kind: &str, folder: &str, e: Error) -> Error {
        if let Some(ev) = &self.events {
            ev.agent_start_refused(
                caller,
                cut(kind, MAX_FIELD),
                cut(folder, MAX_FIELD),
                e.code.as_str(),
                deciding_param(&e),
            );
        }
        e
    }

    fn release(&self, caller: &AgentId) {
        self.st().busy.remove(caller);
    }

    fn new_ticket(st: &mut State, outcome: Option<StartOutcome>) -> u64 {
        st.next_ticket += 1;
        let t = st.next_ticket;
        st.tickets.insert(t, outcome);
        t
    }

    /// The rate, then the slot. `Ok(())` reserves the caller's slot; `Err((error, record))` says whether to record the refusal.
    fn reserve(&self, caller: &AgentId) -> Result<(), (Error, bool)> {
        let mut st = self.st();
        let now = Instant::now();
        let seen = st.attempts.entry(caller.clone()).or_default();
        while seen
            .front()
            .is_some_and(|t| now.duration_since(*t) >= Duration::from_secs(60))
        {
            seen.pop_front();
        }
        if seen.len() >= STARTS_PER_MINUTE {
            // One record per minute: a looping agent must not fill the event log with refusals.
            let record = st
                .rate_noted
                .get(caller)
                .is_none_or(|t| now.duration_since(*t) >= Duration::from_secs(60));
            if record {
                st.rate_noted.insert(caller.clone(), now);
            }
            return Err((Error::new(ErrorCode::MeshRateLimited), record));
        }
        seen.push_back(now);
        if !st.busy.insert(caller.clone()) {
            return Err((helper_limit("pending", 1), true));
        }
        Ok(())
    }

    /// Everything decided before the user is asked, with the caller's slot reserved. Returns the request (without its ticket).
    ///
    /// `granted`: a start a start grant decides (ADR-0170): the grant's limits replace the helper limits here (the depth, what the
    /// decision that started the asker allowed, the helpers per agent, and the folder outside the asker's for a helper's helper; agent-224's
    /// Q4); every other rule stands.
    fn check(&self, caller: &AgentId, a: &StartArgs, granted: bool) -> Result<Request, Error> {
        let (views, known, sandboxes, grantable, markers) = {
            let sup = self.sup();
            (
                sup.list(),
                sup.offers_kind(&a.kind),
                sup.sandboxes().clone(),
                sup.grantable(&a.kind),
                sup.typed_markers(&a.kind),
            )
        };
        // The texts the kind's screen must show around typed text (its footer): a prompt that contains one could stand in for it when
        // a menu replaced the real one, so it is refused.
        if carries_marker(&a.prompt, &markers) {
            return Err(invalid("prompt"));
        }
        let me = views
            .iter()
            .find(|v| v.id == *caller && v.running)
            .ok_or_else(|| not_found(caller.as_str()))?;
        let depth = {
            let st = self.st();
            let mine = st.lineage.get(caller);
            if granted {
                // No depth limit under a grant (decision 5): counted only, never past its top.
            } else if let Some(l) = mine {
                // A helper asks only if the decision that started it allowed it, and a helper's helper never does.
                if !l.may_start || l.depth >= MAX_DEPTH {
                    return Err(helper_limit("depth", usize::from(MAX_DEPTH)));
                }
            } else if me.parent.is_some() {
                // The supervisor knows it as a helper but this record of what its decision allowed is gone: it may not ask.
                return Err(helper_limit("depth", usize::from(MAX_DEPTH)));
            }
            // The slot is held, so no other start of this caller can add a helper before this one ends.
            if !granted && Self::running_children(&st, &views, caller) >= MAX_HELPERS {
                return Err(helper_limit("helpers", MAX_HELPERS));
            }
            mine.map_or(1, |l| l.depth.saturating_add(1))
        };
        if !known {
            return Err(
                Error::new(ErrorCode::AgentKindUnknown).with("kind", cut(&a.kind, MAX_FIELD))
            );
        }
        // ADR-0047 decision 1: the asker's own confinement, by its project and kind.
        let asker = sandboxes.for_agent(&me.project, &me.kind);
        // The ceiling on confinement, the same on every platform: with the asker confined, a helper of another kind gets the node's
        // profile plus what its manifest asks only if the owner trusts that manifest, which would make it wider than the asker.
        if asker.level != crate::sandbox::Level::Off
            && a.kind != me.kind
            && asker.trusted_kinds.contains(&a.kind)
        {
            return Err(Error::new(ErrorCode::NodePolicyDenied)
                .with("node_id", self.node_id.as_str())
                .with("rule", "sandbox.trust_manifest"));
        }
        let mine = agora_platform::canonicalize_plain(&me.worktree)
            .map_err(|_| not_found(caller.as_str()))?;
        let folder_refused =
            |f: &str| Error::new(ErrorCode::MeshFolderNotAllowed).with("folder", cut(f, MAX_FIELD));
        let wanted = match a.folder.as_deref().filter(|f| !f.is_empty()) {
            None => mine.clone(),
            Some(f) if f.chars().any(|c| c.is_control() || invisible(c)) => {
                return Err(folder_refused(f))
            }
            // A relative folder is below the asker's own, never below the node's working folder.
            Some(f) => mine.join(f),
        };
        let folder = agora_platform::canonicalize_plain(&wanted)
            .map_err(|_| folder_refused(&wanted.to_string_lossy()))?;
        // The folder rules of ADR-0052 (refused folders, identity) apply as to any launch.
        // A real path that is not UTF-8 would be spelled as another folder (F980): refused, never passed on lossily.
        let text = folder
            .to_str()
            .ok_or_else(|| folder_refused(&folder.to_string_lossy()))?;
        let (info, project) = crate::directory::inspect(text, &self.node_id, false)?;
        // The resolved path is what is shown, signed and launched: it must be as plain as the one asked for.
        if info.path.chars().any(|c| c.is_control() || invisible(c)) {
            return Err(folder_refused(&info.path));
        }
        let project = project.to_string();
        // ADR-0047 decision 1: a helper is never less confined than its asker (its folder may be another project, its kind another
        // kind, either with a laxer line): a confined agent could otherwise have an unconfined one act for it.
        if below_asker(&sandboxes, asker.level, &project, &a.kind) {
            return Err(sandbox_denied(&self.node_id));
        }
        // ADR-0066: the settings are checked against this node's manifest before anyone is asked: an unknown, repeated or invalid one
        // refuses the start (`agent.setting_unknown`, `agent.setting_invalid`), so the card never shows what could not be applied.
        let settings = self
            .sup()
            .checked_settings(&project, &a.kind, &a.settings)
            .map_err(|e| e.to_protocol())?;
        // ADR-0059 decision 5: the launch options too, against the manifest and the owner's `skip_permissions` policy (`forbid`, or
        // `confined_only` while this helper's confinement is not active), so a start the node would refuse is never put to the user.
        let options = self
            .sup()
            .checked_options(&project, &a.kind, &a.options)
            .map_err(|e| e.to_protocol())?;
        if a.worktree && info.git_root.is_empty() {
            return Err(invalid("directory.git_root"));
        }
        // From the one resolution that is shown, signed and launched (`info.path`), never from an earlier one: a folder swapped for a
        // link between two resolutions cannot carry `inside` to somewhere else.
        let inside = placed_inside(&info.path, &mine);
        // A helper below the user's agent may go outside the asker's folder only by a decision naming it; a helper's helper, whose
        // decision the user gave to its parent's chain, stays inside.
        if !granted && !inside && depth > 1 {
            return Err(folder_refused(&info.path));
        }
        Ok(Request {
            caller: caller.clone(),
            kind: a.kind.clone(),
            folder: info.path,
            inside,
            worktree: a.worktree,
            prompt: a.prompt.clone(),
            settings,
            options,
            depth,
            grantable,
            ticket: 0,
            grant_id: String::new(),
            grant_project: String::new(),
        })
    }

    /// Whether a scoped grant may cover this start, and the helpers it starts may ask in turn: inside the asker's folder, a kind that is
    /// not a shell or a plain terminal program, and neither settings (ADR-0066) nor launch options (ADR-0059 decision 5), which are
    /// always asked: a grant approved a start as shown, never a model, an effort or "act without asking".
    fn grantable_start(r: &Request) -> bool {
        r.inside && r.grantable && r.settings.is_empty() && r.options.is_empty()
    }

    /// Running helpers of `caller`, by the supervisor's parent links (which every view carries) or this record.
    fn running_children(st: &State, views: &[AgentView], caller: &AgentId) -> usize {
        views
            .iter()
            .filter(|v| {
                v.running
                    && (v.parent.as_ref() == Some(caller)
                        || st.lineage.get(&v.id).is_some_and(|l| l.parent == *caller))
            })
            .count()
    }

    fn detail(&self, r: &Request, caller_kind: &str) -> String {
        let mut detail = json!({
            "node": self.node_id,
            "agent": r.caller.as_str(),
            "agent_kind": caller_kind,
            "kind": r.kind,
            // #1147 (audit of #1157): the caller's own words (its prompt) and its folder, with the node's secret values replaced: the
            // card, the hub's event and the start signature hold these words; the start itself uses the node's own request.
            "folder": self.chat.redact_text(&r.folder),
            "inside": r.inside,
            "worktree": r.worktree,
            "depth": r.depth,
            // A scoped grant covers starts as they were approved here, and a later start never carries settings under a grant
            // (it is always asked), so a request with settings offers none: what the user approves is exactly this start.
            "grant_allowed": Self::grantable_start(r),
            "prompt": self.chat.redact_text(&r.prompt),
        });
        // ADR-0066: shown on the card (`label` is the manifest's Fluent id, the window's own text names it) and signed with the request
        // (`agora-approval-start-v2`). Only present when there are some, so a request without settings is byte for byte what it was.
        if !r.settings.is_empty() {
            detail["settings"] = r
                .settings
                .iter()
                .map(|(id, label, value)| json!({"id": id, "label": label, "value": value}))
                .collect();
        }
        // ADR-0059 decision 5: shown on the card with whether each makes the helper act without asking (this manifest's word), and
        // signed with the request (`agora-approval-start-v3`). Only present when there are some.
        if !r.options.is_empty() {
            detail["launch_options"] = r
                .options
                .iter()
                .map(|(id, label, skips)| json!({"id": id, "label": label, "skips_permissions": skips}))
                .collect();
        }
        detail.to_string()
    }

    /// Starts the helper the user (or a grant) allowed. Called with the caller's slot held; limits are checked again, since things
    /// changed while the user read.
    fn launch(&self, r: &Request, may_start: bool) -> StartOutcome {
        self.launch_as(r, may_start, None)
    }

    /// [`Self::launch`], or for a helper another machine asked for (ADR-0119, `remote`): then `r.caller` names the asker there
    /// (`<origin>/<agent>`), which this node cannot see, its limits were checked by the caller, and the helper has no local parent.
    /// t-10692: a terminal helper is in the node's spawn record on disk before this returns, so before its asker hears of it; waited for
    /// without the supervisor's lock.
    fn launch_as(
        &self,
        r: &Request,
        may_start: bool,
        remote: Option<&crate::daemon::RemoteParent>,
    ) -> StartOutcome {
        let outcome = self.launch_once(r, may_start, remote);
        crate::spawn_record::flush_noted();
        outcome
    }

    fn launch_once(
        &self,
        r: &Request,
        may_start: bool,
        remote: Option<&crate::daemon::RemoteParent>,
    ) -> StartOutcome {
        // t-5916: the run that asked, said in the helper's `AgentStarted`; not known for an asker on another machine.
        let mut asker_run = None;
        if remote.is_none() {
            let views = self.sup().list();
            // The asker may have ended while the user read: a helper is never started for an agent that is gone.
            let Some(asker) = views.iter().find(|v| v.id == r.caller && v.running) else {
                return Err(not_found(r.caller.as_str()));
            };
            asker_run = asker.run_id;
            // ADR-0047 decision 1: judged again on the folder as it is now (below), never less confined than its asker.
            let (_, project) = crate::directory::inspect(&r.folder, &self.node_id, false)?;
            let sandboxes = self.sup().sandboxes().clone();
            let asker_level = sandboxes.level_for(&asker.project, &asker.kind);
            if below_asker(&sandboxes, asker_level, &project.to_string(), &r.kind) {
                return Err(sandbox_denied(&self.node_id));
            }
            // ADR-0170: a granted start's limits are the grant's (checked by `StartGrants::decide`).
            if r.grant_id.is_empty()
                && Self::running_children(&self.st(), &views, &r.caller) >= MAX_HELPERS
            {
                return Err(helper_limit("helpers", MAX_HELPERS));
            }
        }
        // F1012: held from before the check until the start, which goes into the held folder.
        let held = agora_platform::HeldFolder::open(Path::new(&r.folder));
        let (info, project) = crate::directory::inspect(&r.folder, &self.node_id, false)?;
        // The folder that was shown is the folder used: a path that now resolves elsewhere is not followed.
        let folder = held.ok().filter(agora_platform::HeldFolder::in_place);
        let Some(folder) = folder.filter(|_| info.path == r.folder) else {
            return Err(Error::new(ErrorCode::MeshFolderNotAllowed)
                .with("folder", cut(&r.folder, MAX_FIELD)));
        };
        let n = self.names.fetch_add(1, Ordering::SeqCst);
        let stamp = crate::grants::now_ms();
        let req = StartRequest {
            kind: r.kind.clone(),
            checkout: PathBuf::from(&info.path),
            worktree_root: self.worktree_root.clone(),
            name: format!("{}-{stamp:x}h{n}", r.kind),
            base: None,
        };
        // t-12549: asked and waited for a short time with no lock held.
        let ask = self.sup().host_ask(&r.kind);
        if let Some(ask) = ask {
            ask.ready();
        }
        let mut sup = self.sup();
        // Read under the lock the stop takes before it lets the agents go: a start either comes before it or not at all.
        self.stopping()?;
        // ADR-0066: the settings the user approved, exactly, and ADR-0059 decision 5: the launch options the user's signed decision
        // named (that decision is the confirmation of each; a helper never inherits its parent's). Checked again against the manifest
        // and the owner's policy as they are now.
        let ids: Vec<String> = r.options.iter().map(|(id, _, _)| id.clone()).collect();
        let chosen = Requested {
            confirmed: r
                .options
                .iter()
                .filter(|(_, _, skips)| *skips)
                .map(|(id, _, _)| id.clone())
                .collect(),
            ids,
            settings: r
                .settings
                .iter()
                .map(|(id, _, value)| (id.clone(), value.clone()))
                .collect(),
        };
        let prepared = sup
            .prepare_selected(
                &req,
                project,
                Path::new(&info.git_root),
                r.worktree,
                &chosen,
                Instant::now(),
                Some(folder),
            )
            .map_err(|e| e.to_protocol())?;
        // t-10623: a separate worktree (`git worktree add`) is made without the lock; judged again under it for what may have
        // changed meanwhile: the node stops, the asker ended (the supervisor judges the rest in `continue_selected`).
        let prepared = match prepared {
            crate::supervisor::DirectoryStep::Worktree(step) => {
                drop(sup);
                let made = step.make_worktree();
                sup = self.sup();
                let refusal = if let Err(e) = self.stopping() {
                    Some(e)
                } else if remote.is_none()
                    && !sup.list().iter().any(|v| v.id == r.caller && v.running)
                {
                    Some(not_found(r.caller.as_str()))
                } else {
                    None
                };
                if let Some(why) = refusal {
                    drop(sup);
                    if let Ok(created) = made {
                        step.give_back(created);
                    }
                    return Err(why);
                }
                sup.continue_selected(step, made, Instant::now())
                    .map_err(|e| e.to_protocol())?
            }
            other => other,
        };
        // t-6088 B1c: an adapter helper's adapter and its handshake (seconds for a real agent) start without the supervisor's lock.
        // The grants' lock, when the start was granted, is held from the put-back's check until the helper is marked as the grant's
        // (lock order: grants, then supervisor, as `decide` takes them).
        let mut granted_lock = None;
        let id = match prepared {
            crate::supervisor::DirectoryStep::Started(id) => id,
            // t-10623: `continue_selected` goes on in the worktree's folder, never to another worktree.
            crate::supervisor::DirectoryStep::Worktree(_) => {
                return Err(SupervisorError::Spawn("worktree twice".into()).to_protocol())
            }
            crate::supervisor::DirectoryStep::Launch(mut launch) => {
                let id = launch.id().clone();
                // Recorded as starting under the lock that prepared it: its parent's stop finds it and waits for it.
                self.st().starting.insert(id.clone(), r.caller.clone());
                drop(sup);
                let spawned = launch.spawn();
                granted_lock = self
                    .granting
                    .as_ref()
                    .filter(|_| !r.grant_id.is_empty())
                    .map(|g| g.grants.lock().unwrap_or_else(|e| e.into_inner()));
                let in_force = granted_lock.as_ref().is_none_or(|grants| {
                    grants.in_force(&r.grant_project, crate::grants::now_ms())
                        && grants.grant_id(&r.grant_project) == Some(r.grant_id.as_str())
                });
                sup = self.sup();
                // Judged again for what may have changed while it started: the node stops, its parent ended, its grant ended.
                let refusal = if let Err(e) = self.stopping() {
                    Some(e)
                } else if remote.is_none()
                    && !sup.list().iter().any(|v| v.id == r.caller && v.running)
                {
                    Some(not_found(r.caller.as_str()))
                } else if !in_force {
                    Some(Error::new(ErrorCode::AgentStartNotGranted).with("reason", "ended"))
                } else {
                    None
                };
                let put = match refusal {
                    None => sup
                        .put_back(launch, spawned, Instant::now())
                        .map_err(|failed| (failed, None)),
                    Some(why) => Err((
                        sup.refuse_launch(launch, spawned, SupervisorError::NotFound(id.clone())),
                        Some(why),
                    )),
                };
                match put {
                    Ok(id) => id,
                    Err((failed, why)) => {
                        drop(sup);
                        drop(granted_lock);
                        self.st().starting.remove(&id);
                        // Its adapter (and a worktree made for it) ended with the lock let go.
                        let e = failed.undo();
                        return Err(why.unwrap_or_else(|| e.to_protocol()));
                    }
                }
            }
        };
        if remote.is_none() {
            sup.set_parent(&id, &r.caller);
        }
        // ADR-0170: the grant it started under, for the grant's `running` and the stop (decision 6); its `AgentStarted` says it too
        // (`LaunchChoice::start_grant`, below), which the ledger keeps across a restart.
        sup.set_start_grant(&id, &r.grant_id, &r.grant_project);
        drop(granted_lock);
        let view = sup.list().into_iter().find(|v| v.id == id);
        let has_terminal = sup.terminal(&id).is_some();
        let session = sup.session_of(&id);
        drop(sup);
        let pause = self
            .pause_launch
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some((reached, go)) = pause {
            let _ = reached.send(id.as_str().to_string());
            let _ = go.recv();
        }
        {
            let mut st = self.st();
            st.lineage.insert(
                id.clone(),
                Lineage {
                    parent: r.caller.clone(),
                    depth: r.depth,
                    // ADR-0170: a granted helper is kept as any helper is: while the grant is in force it decides every start (`check`
                    // skips this), and once the grant ends the old rules hold again.
                    may_start: may_start && r.depth < MAX_DEPTH,
                },
            );
            // t-6088 B1c: in `lineage` now, in the same hold: never in neither.
            st.starting.remove(&id);
        }
        let path = view
            .as_ref()
            .map(|v| v.worktree.to_string_lossy().into_owned())
            .unwrap_or_default();
        if let Some(ev) = &self.events {
            let git_root = if r.worktree {
                let root = req.worktree_root.join(&req.name);
                agora_platform::canonicalize_plain(&root)
                    .unwrap_or(root)
                    .to_string_lossy()
                    .into_owned()
            } else {
                info.git_root.clone()
            };
            let workspace = v1::WorkspaceRegistered {
                workspace_id: format!("directory:{path}"),
                node_id: self.node_id.clone(),
                project_id: info.project_id.clone(),
                path,
                git_root,
                branch: if r.worktree {
                    format!("agent/{}", req.name)
                } else {
                    info.branch.clone()
                },
                managed_worktree: r.worktree,
                files_changed: 0,
            };
            let launch = crate::launch_options::LaunchChoice {
                start_grant: r.grant_id.clone(),
                parent_run: asker_run.map(Vec::from).unwrap_or_default(),
                ids: view
                    .as_ref()
                    .map(|v| v.launch_options.clone())
                    .unwrap_or_default(),
                args: Vec::new(),
                skips_permissions: view.as_ref().is_some_and(|v| v.skips_permissions),
                settings: view
                    .as_ref()
                    .map(|v| v.launch_settings.clone())
                    .unwrap_or_default(),
                ..view
                    .as_ref()
                    .map(|v| {
                        let (confinement, confinement_on_restart) =
                            crate::launch_options::confinement_words(
                                v.confinement,
                                v.confinement_next,
                            );
                        crate::launch_options::LaunchChoice {
                            confinement,
                            confinement_on_restart,
                            kept: v.running.then_some(v.held),
                            // ADR-0134 decision 4 (M3.10): a helper's account, as its start resolved it.
                            account: v.account.clone().unwrap_or_default(),
                            ..Default::default()
                        }
                    })
                    .unwrap_or_default()
            };
            let run_id = view.as_ref().and_then(|v| v.run_id);
            ev.held_at_start(&self.sup, &id);
            match remote {
                Some(parent) => ev.remote_helper_launched(
                    &id,
                    &workspace,
                    &r.kind,
                    has_terminal,
                    parent,
                    &launch,
                    run_id,
                ),
                None => ev.helper_launched(
                    &id,
                    &workspace,
                    &r.kind,
                    has_terminal,
                    r.caller.as_str(),
                    &launch,
                    run_id,
                ),
            }
            // ADR-0060: a session id the node chose at launch, or one the helper's adapter reported since, and the modes, models and
            // config it reported: the tick may have recorded them before the start above, where the hub and the window drop them.
            ev.say_session_after_start(&self.sup, &id, session.as_ref());
            // The helper's task, from its parent, in the log: every start's prompt, granted ones included (which nobody was shown).
            if !r.prompt.is_empty() {
                ev.record_bodies(vec![v1::event::Body::MessagePosted(v1::MessagePosted {
                    message_id: format!("start-{}", id.as_str()),
                    from_agent_id: r.caller.as_str().to_string(),
                    to: id.as_str().to_string(),
                    body: recorded(&r.prompt),
                })]);
            }
        }
        if let Some(w) = &self.git_wake {
            w.give();
        }
        if !r.prompt.is_empty() {
            self.st().prompts.push(Prompt {
                agent: id.clone(),
                parent: r.caller.clone(),
                kind: r.kind.clone(),
                text: r.prompt.clone(),
                since: Instant::now(),
                first: None,
                typed: None,
                written: None,
                refused: None,
                agreed: Agreed::within(HELPER_SETTLE),
                entered: None,
                enter: None,
                retyped: 0,
            });
        }
        Ok(id.as_str().to_string())
    }

    /// The user's verified decision on an `agent.start` request (called after `NodeApprovals::resolve_request` succeeded). An error
    /// means the request was no longer waiting (its agent stopped waiting): nothing starts, and the asker was already told.
    pub fn decided(&self, request: &Pending, r: &v1::ApprovalResolve) -> Result<(), Error> {
        let Some(req) = self.st().requests.remove(&request.id) else {
            return Err(
                Error::new(ErrorCode::MeshStartDenied).with("approval_id", request.id.as_str())
            );
        };
        // The request's slot is released however this ends (a panic included).
        let _slot = Slot {
            spawner: self,
            caller: req.caller.clone(),
            kept: false,
        };
        let (outcome, grant, nested) = if r.approved {
            // A grant and permission to go deeper are honoured only inside the asker's own folder, and a grant never for a shell or
            // a plain terminal program (it would mean "run any N programs without asking").
            // ADR-0066 and ADR-0059 decision 5: nor for a request with settings or launch options, whatever the signed decision says
            // (such a start is always asked).
            let grant = if Self::grantable_start(&req) {
                r.helper_grant.min(MAX_GRANT)
            } else {
                0
            };
            let nested = Self::grantable_start(&req) && r.helpers_may_start;
            let outcome = self.launch(&req, nested);
            if outcome.is_ok() {
                (outcome, grant, nested)
            } else {
                // Approved but not started: no grant was given, and the failure is on record.
                (outcome, 0, false)
            }
        } else {
            (
                Err(Error::new(ErrorCode::MeshStartDenied).with("approval_id", request.id.as_str())),
                0,
                false,
            )
        };
        if grant > 1 {
            // With the decision as signed, so each later use checks again that its signer still vouches for it (audit F290).
            let signed = start_signed_message(
                &self.node_id,
                &request.id,
                r.approved,
                r.helper_grant,
                r.helpers_may_start,
                &request.detail,
            );
            self.approvals.add_helper_grant(
                HelperGrant {
                    id: request.id.clone(),
                    agent: req.caller.clone(),
                    kind: req.kind.clone(),
                    folder: req.folder.clone(),
                    worktree: req.worktree,
                    remaining: grant - 1,
                    helpers_may_start: nested,
                    signer_device_id: r.signer_device_id.clone(),
                },
                signed,
                r.signature.clone(),
            );
        }
        if let Some(ev) = &self.events {
            ev.start_resolved(&request.id, r.approved, &r.signer_device_id, grant, nested);
        }
        if let (true, Err(e)) = (r.approved, &outcome) {
            self.refused(&req.caller, &req.kind, &req.folder, e.clone());
        }
        if let Some(t) = self.st().tickets.get_mut(&req.ticket) {
            *t = Some(outcome);
        }
        Ok(())
    }

    /// A request that ran out of time; `false` if it was not a start request.
    pub fn expired(&self, approval_id: &str) -> bool {
        let Some(req) = self.st().requests.remove(approval_id) else {
            return false;
        };
        if let Some(ev) = &self.events {
            ev.approval_resolved(approval_id, false, "");
        }
        let mut st = self.st();
        st.busy.remove(&req.caller);
        if let Some(t) = st.tickets.get_mut(&req.ticket) {
            *t = Some(Err(
                Error::new(ErrorCode::ApprovalExpired).with("approval_id", approval_id)
            ));
        }
        true
    }

    /// The agent exited (a crash the supervisor restarts included) or was stopped: its grants end and a start it was waiting for is
    /// withdrawn. What it is (a helper of whom, how deep, what its decision allowed) is kept: an agent can run again under the same id
    /// (a restart, a resume), and the supervisor, which never forgets an agent while the node runs, keeps its parent link too.
    pub fn agent_ended(&self, agent: &AgentId) {
        self.approvals.end_helper_grants(agent);
        // ADR-0119 decision 8: the machines it asked hear that it is gone.
        self.release_remote(agent, false);
        let withdrawn: Vec<String> = {
            let mut st = self.st();
            let ids: Vec<String> = st
                .requests
                .iter()
                .filter(|(_, r)| r.caller == *agent)
                .map(|(id, _)| id.clone())
                .collect();
            for id in &ids {
                if let Some(r) = st.requests.remove(id) {
                    st.tickets.remove(&r.ticket);
                }
            }
            st.busy.remove(agent);
            st.prompts.retain(|p| p.agent != *agent);
            // Old attempt times leave the rate window by themselves; an agent that crashes and restarts keeps its count.
            ids
        };
        for id in withdrawn {
            self.approvals.withdraw(&id);
            if let Some(ev) = &self.events {
                ev.approval_resolved(&id, false, "");
            }
        }
    }

    /// ADR-0060: `helper` was resumed under `parent` after the node restarted. It is `parent`'s helper again (stopped with it, listed
    /// as its own), but the decision that started it is not restored: it may not ask to start helpers, and no grant of its parent's
    /// covers anything until a new decision is signed.
    pub fn resumed_helper(&self, helper: &AgentId, parent: &AgentId) {
        self.st().lineage.insert(
            helper.clone(),
            Lineage {
                parent: parent.clone(),
                depth: MAX_DEPTH,
                may_start: false,
            },
        );
    }

    /// The helpers `agent` started, and theirs, that still run (for "stop its helpers too").
    pub fn running_helpers(&self, agent: &AgentId) -> Vec<AgentId> {
        let views = self.sup().list();
        let st = self.st();
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        let mut todo = vec![agent.clone()];
        while let Some(p) = todo.pop() {
            for (child, l) in &st.lineage {
                if l.parent == p && seen.insert(child.clone()) {
                    todo.push(child.clone());
                    if views.iter().any(|v| v.id == *child && v.running) {
                        out.push(child.clone());
                    }
                }
            }
            // t-6088 B1c: a helper whose adapter is starting just now counts: its parent's stop waits for it, then stops it.
            for (child, parent) in &st.starting {
                if *parent == p && seen.insert(child.clone()) {
                    out.push(child.clone());
                }
            }
        }
        out
    }

    /// Types each new helper's first prompt when a fresh look at its screen allows it (see [`prompt_step`]). Called on the node's tick,
    /// which never waits for a helper: the text and its Enter are written on the terminal's input line, and a chat helper's request is
    /// made on a thread of its own. A helper that does not read its input (macOS's input queue takes about 1 KiB, and a first prompt
    /// may be 16 KiB) would otherwise hold the supervision of every agent. Enter waits until the text was written; text that did not
    /// show in time is given up, as before.
    pub fn tick(&self) {
        self.remote_tick();
        crate::supervisor::left_prompt::tick(&self.sup);
        let mut type_now: Vec<(AgentId, String)> = Vec::new();
        let mut enter_now: Vec<(AgentId, u64, Arc<Queued>)> = Vec::new();
        let mut gave_up: Vec<(AgentId, String, AgentId, &'static str)> = Vec::new();
        {
            let mut st = self.st();
            if st.prompts.is_empty() {
                return;
            }
            let sup = self.sup();
            let views = sup.list();
            st.prompts.retain_mut(|p| {
                let view = views.iter().find(|v| v.id == p.agent && v.running);
                let seen = match view {
                    None => Seen::Gone,
                    Some(v) if v.terminal => match sup.screen_check(&p.agent, &p.text) {
                        Some(c) => Seen::Screen(c),
                        None => Seen::Gone,
                    },
                    Some(v) => Seen::Reported(v.state),
                };
                // t-6193: Enter was sent; a box that still holds the text gets it again, bounded (`after_enter`).
                if let Some((at, resent)) = p.entered {
                    // t-18749: the Enter was not pressed, since someone typed behind the text or the line never took it. One sent again
                    // needs no word: the first went out.
                    let late = at.elapsed() >= p.agreed.settle;
                    let state = p.enter.as_ref().map(|e| {
                        if late {
                            let _ = move_on(e, TEXT_ABANDONED);
                        }
                        e.load(Ordering::Acquire)
                    });
                    match state {
                        Some(TEXT_REFUSED | TEXT_ABANDONED) if !matches!(seen, Seen::Gone) => {
                            if resent == 0 {
                                gave_up.push(p.unsent(seen));
                            }
                            return false;
                        }
                        Some(TEXT_PENDING | TEXT_WRITING) if !late => return true,
                        _ => {}
                    }
                    return match after_enter(seen, at.elapsed(), resent, &mut p.agreed) {
                        AfterEnter::Wait => true,
                        AfterEnter::Resend => {
                            let typed = p.enter.as_ref().map_or(0, |e| e.at());
                            let state = Arc::new(Queued::default());
                            p.enter = Some(Arc::clone(&state));
                            enter_now.push((p.agent.clone(), typed, state));
                            p.entered = Some((Instant::now(), resent.saturating_add(1)));
                            true
                        }
                        AfterEnter::Done => false,
                    };
                }
                // Something else was written meanwhile, so nothing of this write was. If it was the beginning, the empty box is waited for
                // again, for as long as the settle time in all; if it was the rest, the box that holds just the beginning (t-15390).
                if p.written
                    .as_ref()
                    .is_some_and(|w| w.load(Ordering::Acquire) == TEXT_REFUSED)
                {
                    let began = p.first.is_some() && p.typed.is_some();
                    if began {
                        (p.typed, p.written, p.agreed.typed) = (None, None, 0);
                        return true;
                    }
                    let since = *p.refused.get_or_insert_with(Instant::now);
                    if since.elapsed() >= TYPE_SETTLE {
                        gave_up.push(p.unsent(seen));
                        return false;
                    }
                    (p.first, p.typed, p.written) = (None, None, None);
                    (p.agreed.ready, p.agreed.typed) = (0, 0);
                    return true;
                }
                if let (Some((at, len)), None) = (p.first, p.typed) {
                    let line = p.line();
                    let looked = std::cell::Cell::new(seen);
                    let look = || {
                        looked.set(match view {
                            Some(_) => first_look(&sup, &p.agent, &line[..len]),
                            None => Seen::Gone,
                        });
                        looked.get()
                    };
                    return match first_step(look(), at.elapsed(), p.agreed.settle) {
                        First::Wait => {
                            let empty = matches!(looked.get(), Seen::Screen(c) if empty_box(c));
                            let control =
                                sup.terminal(&p.agent).and_then(|t| t.input_handle().ok());
                            if let Some(control) = control.filter(|c| {
                                empty
                                    && at.elapsed() >= LOST_AFTER
                                    && p.retyped < MAX_RETYPES
                                    && c.own_piece().is_some()
                            }) {
                                control.forget_piece();
                                (p.first, p.written) = (None, None);
                                p.agreed.ready = 0;
                                p.retyped += 1;
                            }
                            true
                        }
                        First::Drop => false,
                        First::Rest => {
                            let shown =
                                || first_step(look(), Duration::ZERO, TYPE_SETTLE) == First::Rest;
                            let control =
                                sup.terminal(&p.agent).and_then(|t| t.input_handle().ok());
                            let rest = line.as_bytes()[len..].to_vec();
                            match control.and_then(|c| send_text(&c, rest, None, shown)) {
                                // The screen changed at the last look: the next tick decides.
                                None => true,
                                Some(Ok(state)) => {
                                    p.typed = Some(Instant::now());
                                    p.written = Some(state);
                                    true
                                }
                                Some(Err(_)) => {
                                    gave_up.push(p.unsent(seen));
                                    false
                                }
                            }
                        }
                        First::GiveUp => {
                            if let Some(w) = &p.written {
                                let _ = move_on(w, TEXT_ABANDONED);
                            }
                            gave_up.push(p.unsent(looked.get()));
                            false
                        }
                    };
                }
                let step = match prompt_step(
                    seen,
                    p.typed.map(|t| t.elapsed()),
                    p.since.elapsed(),
                    &mut p.agreed,
                ) {
                    // The box shows the text while its write may still be on its way; Enter only after it ended, and a write that
                    // never ends within the settle time is given up, as text that never showed is.
                    Step::Enter
                        if p.written
                            .as_ref()
                            .is_some_and(|w| w.load(Ordering::Acquire) != TEXT_WRITTEN) =>
                    {
                        if p.typed.is_some_and(|t| t.elapsed() >= p.agreed.settle) {
                            Step::GiveUp
                        } else {
                            Step::Wait
                        }
                    }
                    step => step,
                };
                match step {
                    Step::Wait => {
                        if p.typed.is_none() && p.agreed.ready == 0 {
                            p.refused = None;
                        }
                        true
                    }
                    Step::Drop => false,
                    Step::GiveUp => {
                        // What still waits on the terminal's line behind a program that does not read is never written later.
                        if let Some(w) = &p.written {
                            let _ = move_on(w, TEXT_ABANDONED);
                        }
                        gave_up.push(p.unsent(seen));
                        false
                    }
                    Step::Enter => {
                        let typed = p.written.as_ref().map_or(0, |w| w.at());
                        let state = Arc::new(Queued::default());
                        p.enter = Some(Arc::clone(&state));
                        enter_now.push((p.agent.clone(), typed, state));
                        p.entered = Some((Instant::now(), 0));
                        p.agreed.held = None;
                        true
                    }
                    Step::Type => {
                        // A chat agent takes the whole request at once. A terminal gets the text's first characters, the rest once
                        // its box shows them, and Enter after more looks ([`first_step`], [`prompt_step`]), each on a later tick.
                        if matches!(seen, Seen::Screen(_)) {
                            let line = p.line();
                            let start = sup.typing_start(&p.agent, &line);
                            let control =
                                sup.terminal(&p.agent).and_then(|t| t.input_handle().ok());
                            let (Some((len, pastes)), Some(control)) = (start, control) else {
                                return true;
                            };
                            let empty =
                                || sup.screen_check(&p.agent, &p.text).is_some_and(empty_box);
                            let piece = (len < line.len()).then(|| line[..len].to_string());
                            let bytes = first_bytes(&line, len, pastes);
                            return match send_text(&control, bytes, piece, empty) {
                                None => {
                                    p.agreed.ready = 0;
                                    true
                                }
                                Some(Ok(state)) => {
                                    let now = Instant::now();
                                    p.written = Some(state);
                                    if len < line.len() {
                                        p.first = Some((now, len));
                                    } else {
                                        p.typed = Some(now);
                                    }
                                    true
                                }
                                // A line that is full or cannot start takes nothing: given up, nothing typed.
                                Some(Err(_)) => {
                                    gave_up.push(p.unsent(seen));
                                    false
                                }
                            };
                        }
                        type_now.push((p.agent.clone(), p.text.clone()));
                        false
                    }
                }
            });
        }
        for (agent, text) in type_now {
            let sup = self.sup();
            // A chat agent: it has no terminal.
            match sup.terminal(&agent) {
                Some(_) => {}
                None => {
                    // The adapter's answer is waited for after the lock is let go, on a thread of its own (up to the node's wait for
                    // an adapter, which the tick must not spend).
                    let call = sup.prepare_prompt(&agent, &text, false);
                    drop(sup);
                    let call = match call {
                        Ok(call) => call,
                        Err(e) => {
                            crate::supervisor::log_call_failure("prompt", &agent, &e);
                            continue;
                        }
                    };
                    let chat = Arc::clone(&self.chat);
                    let started = std::thread::Builder::new()
                        .name("agora-helper-prompt".into())
                        .spawn(move || match call.run() {
                            Ok(()) => chat.push(
                                &agent,
                                v1::ChatRole::User,
                                v1::ChatKind::Text,
                                text,
                                String::new(),
                                crate::daemon::now_ms(),
                            ),
                            // #1150: nobody is answered with this error, so the node's log says it (never the prompt's text).
                            Err(e) => crate::supervisor::log_call_failure("prompt", &agent, &e),
                        });
                    if started.is_err() {
                        // Operational log, not UI text.
                        crate::log_line!("helper prompt: no thread could be started; the first prompt is not sent");
                    }
                }
            }
        }
        for (agent, typed, state) in enter_now {
            let control = self
                .sup()
                .terminal(&agent)
                .and_then(|t| t.input_handle().ok());
            let sent = control.is_some_and(|c| send_enter(&c, typed, Arc::clone(&state)).is_ok());
            if !sent {
                state.store(TEXT_REFUSED, Ordering::Release);
            }
        }
        // Not typed (or typed but not sent): the user finds it on the helper's screen; the log says why.
        // t-6193: `detail` names a screen that waited for the person (`first_run`, `update`), as `agent.blocked`'s `reason` does.
        for (parent, kind, helper, waits) in gave_up {
            if let Some(ev) = &self.events {
                ev.agent_start_refused(
                    &parent,
                    cut(&kind, MAX_FIELD),
                    helper.as_str(),
                    ErrorCode::AgentBlocked.as_str(),
                    waits,
                );
            }
        }
    }

    fn helper_of(st: &State, caller: &AgentId, helper: &str) -> Result<AgentId, Error> {
        let id = AgentId::new(helper);
        match st.lineage.get(&id) {
            Some(l) if l.parent == *caller => Ok(id),
            // Another agent's helper, or no agent at all: the same answer, so a caller learns nothing about agents it did not start.
            _ => Err(not_found(cut(helper, MAX_FIELD))),
        }
    }
}

/// t-5916: the longest deciding param an `AgentStartRefused` event carries (`detail`).
const MAX_DETAIL: usize = 32;

/// t-5916: the param that decided a start grant's refusal, as the asking agent received it (`reason`, `limit` or `policy`), for the
/// log; empty for every other code.
fn deciding_param(e: &Error) -> &str {
    let key = match e.code {
        ErrorCode::AgentStartNotGranted => "reason",
        ErrorCode::AgentStartQuota => "limit",
        ErrorCode::AgentStartPolicy => "policy",
        _ => return "",
    };
    match e.params.get(key) {
        Some(agora_protocol::ParamValue::Str(s)) => cut(s, MAX_DETAIL),
        _ => "",
    }
}

/// The last `max` bytes of `lines` joined, cut at a line boundary.
fn tail_within(lines: Vec<String>, max: usize) -> Vec<String> {
    let mut out = VecDeque::new();
    let mut size = 0;
    for l in lines.into_iter().rev() {
        size += l.len() + 1;
        if size > max {
            break;
        }
        out.push_front(l);
    }
    out.into()
}

impl Helpers for Spawner {
    fn start(&self, caller: &AgentId, a: &StartArgs) -> Result<u64, Error> {
        let folder_shown = a.folder.clone().unwrap_or_default();
        let refuse = |e: Error| self.refused(caller, &a.kind, &folder_shown, e);
        // Recorded as every refusal is (`agent_start_refused`).
        self.stopping().map_err(refuse)?;
        if let Some(target) = a
            .node
            .as_deref()
            .filter(|n| !n.is_empty() && *n != self.node_id)
        {
            // ADR-0119: another machine decides (its own card, or a standing grant there); the hub carries the ask.
            return self.remote_ask(caller, a, target).map_err(refuse);
        }
        // ADR-0170: a project with a start grant in force decides its agents' starts by the grant alone, never by a card (agent-224's
        // note 1); chosen once, before any check (the advisor's review).
        if let Some((project, run)) = self.granted_project(caller) {
            return self.start_granted(caller, a, &project, run);
        }
        if let Err((e, record)) = self.reserve(caller) {
            return Err(if record { refuse(e) } else { e });
        }
        // From here the caller's slot is held: every way out (a panic included) releases it, or hands it to the waiting request.
        let mut slot = Slot {
            spawner: self,
            caller: caller.clone(),
            kept: false,
        };
        let mut req = match check_prompt(&a.prompt).and_then(|()| self.check(caller, a, false)) {
            Ok(r) => r,
            Err(e) => return Err(refuse(e)),
        };
        // A grant covers this start without asking: same asker, kind, folder and worktree choice, inside its own folder.
        // ADR-0066 and ADR-0059 decision 5: not one with settings or launch options, which are always asked (a grant approved a start
        // as shown, not a model, an effort or "act without asking").
        if Self::grantable_start(&req) {
            if let Some(nested) =
                self.approvals
                    .use_helper_grant(caller, &req.kind, &req.folder, req.worktree)
            {
                let outcome = self.launch(&req, nested);
                if let Err(e) = &outcome {
                    self.refused(caller, &req.kind, &req.folder, e.clone());
                }
                drop(slot);
                return Ok(Self::new_ticket(&mut self.st(), Some(outcome)));
            }
        }
        let caller_kind = self
            .sup()
            .list()
            .into_iter()
            .find(|v| v.id == *caller)
            .map(|v| v.kind)
            .unwrap_or_default();
        let detail = self.detail(&req, &caller_kind);
        // #1150: the request enters the approval queue, is filed here and is announced under this lock. The queue can be read the
        // moment the request is in it (the node announces what waits whenever the hub needs it said again), but a decision
        // (`decided`), an expiry (`expired`) or the asker's end (`agent_ended`) that comes at once waits for this lock: it always
        // finds the request, so it frees the caller's slot, and it is recorded after the request. Taken before the supervisor's
        // and the approvals' locks, as `tick` does, never under them (neither calls the spawner); recording takes only the event
        // sink's own locks.
        let mut st = self.st();
        // Review of #1216, N1: the asker may have ended since `check` looked. Its end (`agent_ended`, after the supervisor marked it
        // ended) found nothing to withdraw then, and its approvals could have been cancelled with the request still to come: the
        // request would be filed outside the queue, where no decision or expiry ends it. Looked at again under this lock, an end
        // seen now is refused here, and one that comes later waits for the filing and withdraws it.
        if !self
            .sup()
            .list()
            .iter()
            .any(|v| v.id == *caller && v.running)
        {
            drop(st);
            return Err(refuse(not_found(caller.as_str())));
        }
        let Some(p) = self
            .approvals
            .request_start(caller, &detail, crate::daemon::now_ms())
        else {
            // Before the slot is dropped: it releases itself under this lock.
            drop(st);
            return Err(Error::new(ErrorCode::Internal).with("incident_id", "approval-id"));
        };
        let pause = self
            .pause_filing
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some((reached, go)) = pause {
            let _ = reached.send(p.id.clone());
            let _ = go.recv();
        }
        req.ticket = Self::new_ticket(&mut st, None);
        let ticket = req.ticket;
        st.requests.insert(p.id.clone(), req);
        // The waiting request holds the slot now; its decision, expiry or withdrawal releases it.
        slot.kept = true;
        if let Some(ev) = &self.events {
            ev.approval_requested(&p);
        }
        drop(st);
        Ok(ticket)
    }

    fn started(&self, ticket: u64) -> Option<StartOutcome> {
        let mut st = self.st();
        match st.tickets.get(&ticket) {
            Some(Some(_)) => st.tickets.remove(&ticket).flatten(),
            Some(None) => None,
            // Withdrawn (its agent ended): nothing will come.
            None => Some(Err(
                Error::new(ErrorCode::MeshStartDenied).with("approval_id", "")
            )),
        }
    }

    fn skips_permissions(&self, agent: &str) -> Option<bool> {
        self.st().granted_skips.remove(agent)
    }

    fn abandon(&self, ticket: u64) {
        let gone: Option<String> = {
            let mut st = self.st();
            st.tickets.remove(&ticket);
            let found = st
                .requests
                .iter()
                .find(|(_, r)| r.ticket == ticket)
                .map(|(id, r)| (id.clone(), r.caller.clone()));
            if let Some((id, caller)) = &found {
                st.requests.remove(id);
                st.busy.remove(caller);
            }
            found.map(|(id, _)| id)
        };
        // Nobody will read the answer: the request leaves the queue and is recorded as withdrawn. A decision that raced it finds no
        // request and is answered with `mesh.start_denied` (nothing starts).
        if let Some(id) = gone {
            self.approvals.withdraw(&id);
            if let Some(ev) = &self.events {
                ev.approval_resolved(&id, false, "");
            }
        } else {
            self.abandon_remote(ticket);
        }
    }

    fn states(&self, caller: &AgentId, helpers: &[String]) -> Vec<Result<String, Error>> {
        // ADR-0119: a helper on another machine, as last heard from there.
        if helpers.iter().any(|h| self.remote_id(h).is_some()) {
            return helpers
                .iter()
                .map(|h| {
                    self.remote_state(caller, h).unwrap_or_else(|| {
                        self.states(caller, std::slice::from_ref(h))
                            .pop()
                            .unwrap_or_else(|| Err(not_found(h)))
                    })
                })
                .collect();
        }
        let ids: Vec<Result<AgentId, Error>> = {
            let st = self.st();
            helpers
                .iter()
                .map(|h| Self::helper_of(&st, caller, h))
                .collect()
        };
        // One view of the node for all of them.
        let views = self.sup().list();
        ids.into_iter()
            .map(|id| {
                id.map(|id| {
                    views
                        .iter()
                        .find(|v| v.id == id)
                        .map_or("exited", state_word)
                        .to_string()
                })
            })
            .collect()
    }

    fn output_begin(
        &self,
        caller: &AgentId,
        helper: &str,
        lines: usize,
    ) -> Option<Result<u64, Error>> {
        self.remote_output_begin(caller, helper, lines)
    }

    fn output_ready(&self, ticket: u64) -> Option<Result<Value, Error>> {
        self.remote_output_ready(ticket)
    }

    fn output_abandon(&self, ticket: u64) {
        self.remote_output_abandon(ticket);
    }

    fn output(&self, caller: &AgentId, helper: &str, lines: usize) -> Result<Value, Error> {
        if let Some(r) = self.remote_output(caller, helper, lines) {
            return r;
        }
        let id = Self::helper_of(&self.st(), caller, helper)?;
        let screen = {
            let sup = self.sup();
            sup.terminal(&id)
                .map(|t| t.inspect(|term| term.bottom_non_empty_lines(lines)))
        };
        let (source, text) = match screen {
            Some(text) => ("screen", text),
            None => (
                "transcript",
                self.chat
                    .snapshot(&id)
                    .into_iter()
                    .rev()
                    .take(lines)
                    .rev()
                    .flat_map(|e| e.text.lines().map(str::to_string).collect::<Vec<_>>())
                    .collect::<Vec<_>>(),
            ),
        };
        let start = text.len().saturating_sub(lines);
        let text = tail_within(text[start..].to_vec(), MAX_OUTPUT_BYTES);
        Ok(json!({"agent_id": helper, "source": source, "lines": text}))
    }
}

/// Whether `prompt` holds one of a kind's `[[typed]]` marker texts, ignoring case and whitespace as the screen rules do: they find a
/// phrase with its runs of whitespace (line breaks included) as one space, so a prompt that only spaces a marker differently could
/// still stand in for it once typed (ADR-0057). Not covered here: a word the input box breaks in its middle reads as two words to the
/// rules (`Entersend` wrapped after `Enter`), and a marker given only as a regex. For the first, manifest validation makes every
/// `[[typed]]` rule need a regex (#1150), which sees the rows as they are; the shipped ones need their footer whole on one row.
pub(crate) fn carries_marker(prompt: &str, markers: &[String]) -> bool {
    let words = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    // Both with case as written and lowercased: lowercasing is not the same letter by letter everywhere (a final sigma), so the
    // case-kept comparison keeps every match the case-sensitive screen rules can make.
    let (kept, lower) = (words(prompt), words(&prompt.to_lowercase()));
    markers.iter().any(|m| {
        let (m_kept, m_lower) = (words(m), words(&m.to_lowercase()));
        !m_kept.is_empty() && (kept.contains(&m_kept) || lower.contains(&m_lower))
    })
}

/// ADR-0047 decision 1: whether a helper of `kind` in `project` would be less confined than its asker (whose level is `asker`).
fn below_asker(
    sandboxes: &crate::sandbox::Sandboxes,
    asker: crate::sandbox::Level,
    project: &str,
    kind: &str,
) -> bool {
    let helper = sandboxes.level_for(project, kind);
    helper.strictest(asker) != helper
}

/// A helper refused by the node's confinement policy (`sandbox`): it would be less confined than the agent asking for it.
fn sandbox_denied(node: &str) -> Error {
    Error::new(ErrorCode::NodePolicyDenied)
        .with("node_id", node)
        .with("rule", "sandbox")
}

/// t-15605: the branch and commit of `agent`'s folder for a task's place. A Git look that ran out of time leaves both empty, and the
/// log names that look and the agent (never the folder's path).
fn task_place(agent: &AgentId, worktree: &std::path::Path) -> (String, String) {
    let place = crate::git::task_position(worktree);
    if let Some(look) = place.timed_out {
        crate::log_line!(
            "task anchor: Git {look} did not answer in time for {}; its place stays empty",
            agent.as_str()
        );
    }
    (place.branch, place.head)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // unwrap and expect are allowed in tests
mod tests {
    use super::*;

    /// A text whose last look does not agree, or with something else written during that look, leaves nothing in the terminal.
    #[cfg(unix)]
    #[test]
    fn a_text_refused_at_its_last_look_leaves_nothing_behind() {
        let config = agora_platform::PtyConfig::new(vec!["cat".into()]);
        let terminal = crate::terminal::TerminalHandle::start(
            agora_platform::spawn(&config).unwrap(),
            crate::terminal::TerminalOptions::default(),
        )
        .unwrap();
        let control = terminal.input_handle().unwrap();
        assert!(send_text(&control, b"HEAD".to_vec(), None, || false).is_none());
        let state = send_text(&control, b"HEAD".to_vec(), None, || {
            control.write_input(b"mine\n").is_ok()
        })
        .unwrap()
        .unwrap();
        let end = Instant::now() + Duration::from_secs(5);
        let shown = || terminal.snapshot().lines.join("\n");
        while Instant::now() < end
            && (state.load(Ordering::Acquire) == TEXT_PENDING || !shown().contains("mine"))
        {
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(state.load(Ordering::Acquire), TEXT_REFUSED);
        assert!(shown().contains("mine") && !shown().contains("HEAD"));
    }

    /// t-17913: the program's screen turns to working between the look that saw the first character and the last one before the rest
    /// goes out. The rest waits for the box to be calm again; a dialog there, or a time that ran out, still sends nothing.
    #[cfg(unix)]
    #[test]
    fn the_rest_waits_out_a_screen_that_changed_at_the_last_look() {
        let config = agora_platform::PtyConfig::new(vec!["cat".into()]);
        let terminal = crate::terminal::TerminalHandle::start(
            agora_platform::spawn(&config).unwrap(),
            crate::terminal::TerminalOptions::default(),
        )
        .unwrap();
        let control = terminal.input_handle().unwrap();
        let seen = |state, shows| {
            Seen::Screen(ScreenCheck {
                state: Some(state),
                ready: false,
                shows,
                scrolled: false,
                waits: None,
                ready_after: Duration::ZERO,
                holds: shows,
                shown: 1,
            })
        };
        let send = |looks: Vec<Seen>, settle| {
            let left = std::cell::RefCell::new(looks);
            let look = || {
                let more = left.borrow().len() > 1;
                if more {
                    left.borrow_mut().remove(0)
                } else {
                    left.borrow()[0]
                }
            };
            send_rest(&control, b"REST", look, Instant::now(), settle).map(|_| ())
        };
        let (works, holds) = (
            seen(AgentState::Working, true),
            seen(AgentState::Idle, true),
        );
        assert_eq!(send(vec![works, works, holds], START_SETTLE), Ok(()));
        assert_eq!(
            send(vec![works, seen(AgentState::Blocked, false)], START_SETTLE),
            Err(StartupRefusal::Typed)
        );
        assert_eq!(
            send(vec![works], Duration::from_millis(150)),
            Err(StartupRefusal::Typed)
        );
        assert_eq!(
            send(vec![works, Seen::Gone], START_SETTLE),
            Err(StartupRefusal::Gone)
        );
    }

    /// ADR-0047 decision 1: a helper is never less confined than its asker, whether its kind or its folder's project has the laxer
    /// line; as confined or more is fine.
    #[test]
    fn a_helper_is_never_less_confined_than_its_asker() {
        use crate::sandbox::{Level, Sandboxes};
        let mut s = Sandboxes::default();
        s.set_kind("claude-code", Level::Worktree);
        s.set_project("secret", Level::WorktreeOffline);
        let asker = s.level_for("app", "claude-code");
        assert_eq!(asker, Level::Worktree);
        assert!(
            below_asker(&s, asker, "app", "codex"),
            "another kind, no line"
        );
        assert!(
            !below_asker(&s, asker, "app", "claude-code"),
            "its own kind"
        );
        assert!(!below_asker(&s, asker, "secret", "codex"), "stricter");
        let offline = s.level_for("secret", "codex");
        assert!(
            below_asker(&s, offline, "app", "claude-code"),
            "out of an offline project"
        );
        assert!(
            !below_asker(&s, Level::Off, "app", "codex"),
            "an unconfined asker"
        );
        assert_eq!(sandbox_denied("n").code, ErrorCode::NodePolicyDenied);
    }

    /// ADR-0057: a prompt that spaces a marker differently (two spaces, a line break, a tab) is refused as the marker itself is, since
    /// the screen rules find it either way; case does not matter, and a marker of only whitespace refuses nothing.
    #[test]
    fn a_marker_spaced_differently_is_still_found_in_a_prompt() {
        let markers = vec!["Enter send".to_string(), "? for shortcuts".to_string()];
        for prompt in [
            "then press Enter send",
            "then press enter  send",
            "then press Enter\nsend",
            "then press ENTER\t send now",
            "type ?   for\r\nshortcuts",
        ] {
            assert!(carries_marker(prompt, &markers), "{prompt:?}");
        }
        for prompt in ["Enter, then send", "entersend", "? for short cuts"] {
            assert!(!carries_marker(prompt, &markers), "{prompt:?}");
        }
        assert!(!carries_marker(
            "any prompt",
            &[" \n ".to_string(), String::new()]
        ));
        // A marker whose lowercase form differs letter by letter (final sigma) is still found as written.
        assert!(carries_marker("ΑΣΒ", &["ΑΣ".to_string()]));
    }

    fn spawner() -> Spawner {
        use crate::supervisor::{NodeLimits, RestartPolicy, SupervisorConfig};
        let sup = Supervisor::new(SupervisorConfig {
            node: agora_core::NodeId::new("n"),
            restart: RestartPolicy::default(),
            terminal: crate::terminal::TerminalOptions::default(),
            limits: NodeLimits::default(),
        });
        Spawner::new(
            "n",
            Path::new("/nowhere"),
            Arc::new(Mutex::new(sup)),
            Arc::new(NodeApprovals::new("n", Box::new(crate::approvals::DenyAll))),
            None,
            Arc::new(crate::chat::ChatBoard::default()),
        )
    }

    /// Review of the audit rounds (follow-ups, "A helper's start no longer marked busy after a failed stop"): the people's stop with
    /// helpers lets the machines an agent asked go before the stop itself, which may fail and leave the agent running. Its own start
    /// that is still waiting here keeps its mark, so a second one is refused as before; only a start waiting on another machine, which
    /// this withdraws, gives the mark back (the one who settles a start gives its mark back).
    #[test]
    fn letting_the_asked_machines_go_keeps_a_start_still_waiting_here_marked() {
        let s = spawner();
        let caller = AgentId::new("agent-1");
        assert!(s.reserve(&caller).is_ok());
        s.release_remote(&caller, true);
        let again = s.reserve(&caller).unwrap_err().0;
        assert_eq!(again, helper_limit("pending", 1));
        // The agent ends: its mark goes.
        s.agent_ended(&caller);
        assert!(s.reserve(&caller).is_ok());
        // A start waiting on another machine is withdrawn by the release, and its mark with it.
        let ticket = s.ask_for_test(&caller, "beta");
        s.release_remote(&caller, true);
        assert!(matches!(s.st().tickets.get(&ticket), Some(Some(Err(_)))));
        assert!(
            s.reserve(&caller).is_ok(),
            "the withdrawn start gave its mark back"
        );
    }

    /// A supervisor with one agent of the kind `manifest` says, started in a folder of its own; `None` where that cannot be.
    fn started(tag: &str, manifest: &str) -> Option<(PathBuf, Supervisor, AgentId)> {
        if !agora_platform::PTY_SUPPORTED {
            return None;
        }
        let on_path = |p: &str| {
            std::env::var_os("PATH").is_some_and(|path| {
                std::env::split_paths(&path)
                    .any(|d| d.join(p).is_file() || d.join(format!("{p}.exe")).is_file())
            })
        };
        if !on_path("sh") || !on_path("git") {
            crate::log_line!("skipped: no `sh` or `git` on PATH");
            return None;
        }
        use crate::supervisor::{NodeLimits, RestartPolicy, StartRequest, SupervisorConfig};
        let dir = std::env::temp_dir().join(format!("agora-spawn-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let repo = dir.join("proj");
        std::fs::create_dir_all(&repo).unwrap();
        for args in [
            &["init", "-q", "-b", "main"][..],
            &["commit", "-q", "--allow-empty", "-m", "init"][..],
        ] {
            let ok = std::process::Command::new("git")
                .arg("-C")
                .arg(&repo)
                .args(args)
                .env("GIT_AUTHOR_NAME", "t")
                .env("GIT_AUTHOR_EMAIL", "t@example.com")
                .env("GIT_COMMITTER_NAME", "t")
                .env("GIT_COMMITTER_EMAIL", "t@example.com")
                .status()
                .is_ok_and(|s| s.success());
            assert!(ok, "git {args:?}");
        }
        let mut sup = Supervisor::new(SupervisorConfig {
            node: agora_core::NodeId::new("n"),
            restart: RestartPolicy::default(),
            terminal: crate::terminal::TerminalOptions::default(),
            limits: NodeLimits::default(),
        });
        sup.register(agora_adapters::Manifest::parse(manifest).unwrap());
        let id = sup
            .start(
                &StartRequest {
                    kind: tag.into(),
                    checkout: repo,
                    worktree_root: dir.join("worktrees"),
                    name: tag.into(),
                    base: None,
                },
                Instant::now(),
            )
            .unwrap();
        Some((dir, sup, id))
    }

    /// A kind whose program shows the empty box, reads exactly `text` without showing what it reads, then shows it in the box and reads
    /// no more: a key typed behind the text is on no screen.
    fn blind_to_keys(tag: &str, text: &str) -> String {
        format!(
            concat!(
                "kind = \"{tag}\"\ndisplay_name = \"B\"\nversion = \"1\"\nmin_engine = 52\none_write = true\n",
                "input_box = '^>[^\\S\\n]*([^\\n]*?)[^\\S\\n]*$'\n",
                "[[rules]]\nid = \"idle\"\nstate = \"idle\"\npriority = 1\nregion = \"bottom_non_empty_lines(4)\"\nregex = '^>'\n",
                "[[ready]]\nid = \"empty\"\nstate = \"idle\"\npriority = 1\nregion = \"bottom_non_empty_lines(4)\"\nregex = '^>[^\\S\\n]*$'\n",
                "[[typed]]\nid = \"typed\"\nstate = \"idle\"\npriority = 1\nregion = \"bottom_non_empty_lines(4)\"\nregex = '^>[^\\S\\n]+\\S'\n",
                "[process]\nlaunch = [\"sh\", \"-c\", \"stty raw -echo; printf '> '; dd bs=1 count={n} of=/dev/null 2>/dev/null; ",
                "printf '{text}'; exec sleep 600\"]\n",
            ),
            tag = tag,
            n = text.len(),
            text = text
        )
    }

    fn wait_for(what: &str, f: impl Fn() -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while !f() {
            assert!(Instant::now() < end, "{what}");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// t-18749: a key typed behind the node's text that its looks do not show keeps the Enter back, in a notice's rule and in a helper's
    /// first prompt. With no key, or only a report of the window's terminal, the Enter goes out as ever.
    #[test]
    fn a_key_behind_the_nodes_text_keeps_its_enter_back() {
        let text = "look here";
        for (tag, key, entered) in [
            ("gap-key", Some(&b"x"[..]), false),
            ("gap-none", None, true),
            ("gap-focus", Some(&b"\x1b[I"[..]), true),
        ] {
            let Some((dir, sup, id)) = started(tag, &blind_to_keys(tag, text)) else {
                return;
            };
            let sup = Arc::new(Mutex::new(sup));
            let lock = || sup.lock().unwrap_or_else(|e| e.into_inner());
            let control = lock().terminal(&id).unwrap().input_handle().unwrap();
            let writes = || lock().terminal_writes(&id).unwrap();
            wait_for("the empty box", || {
                lock().screen_check(&id, text).is_some_and(|c| c.ready)
            });
            let typed = std::thread::scope(|s| {
                let rule = s.spawn(|| deliver_by_rule(&sup, &id, text, false, || {}));
                if let Some(key) = key {
                    wait_for("the text written", || writes() == 1);
                    control.write_input(key).unwrap();
                }
                rule.join().unwrap()
            });
            let keys = u64::from(key.is_some());
            let want = if entered {
                Ok(())
            } else {
                Err(StartupRefusal::Typed)
            };
            assert_eq!(typed, want, "{tag}");
            assert_eq!(writes(), 1 + keys + u64::from(entered), "{tag}");

            // The ticker's own Enter, for a helper's prompt whose text was the last thing typed when it was written.
            let text_at = control.try_typed_generation().unwrap();
            let before = writes();
            if let Some(key) = key {
                control.write_input(key).unwrap();
            }
            let written = Queued::default();
            written.written(text_at);
            let s = Spawner::new(
                "n",
                &dir,
                Arc::clone(&sup),
                Arc::new(NodeApprovals::new("n", Box::new(crate::approvals::DenyAll))),
                None,
                Arc::new(crate::chat::ChatBoard::default()),
            );
            s.st().prompts.push(Prompt {
                agent: id.clone(),
                parent: AgentId::new("agent-parent"),
                kind: tag.into(),
                text: text.into(),
                since: Instant::now(),
                first: None,
                typed: Some(Instant::now()),
                written: Some(Arc::new(written)),
                refused: None,
                agreed: Agreed::default(),
                entered: None,
                enter: None,
                retyped: 0,
            });
            wait_for("the helper's prompt is over", || {
                s.tick();
                std::thread::sleep(LOOK_EVERY);
                s.st().prompts.is_empty()
            });
            // This program never lets the text go, so an Enter that went out is sent again as often as the rule allows.
            let enters = if entered {
                1 + u64::from(MAX_RESENDS)
            } else {
                0
            };
            assert_eq!(writes() - before, keys + enters, "{tag}");

            // The Enter of a text an earlier try left: counted from before its first look.
            let (control, typed) = typed_before_look(&lock(), &id).unwrap();
            if let Some(key) = key {
                control.write_input(key).unwrap();
            }
            let before = writes();
            let sent = enter(lock, &id, &control, None, typed);
            assert_eq!(sent.is_ok(), entered, "{tag}: {sent:?}");
            assert_eq!(writes() - before, u64::from(entered), "{tag}");
            let _ = lock().stop(&id);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// The follow-up "Long prompts written on a shared thread" (review of 94d663035): a helper's first prompt (up to 16 KiB) was
    /// written on the node's supervision tick, so one helper not reading its input held the supervision of every agent (macOS's input
    /// queue takes about 1 KiB). Here the helper shows its empty box and never reads, and its input queue is already full; every tick
    /// still returns at once: the text goes on the terminal's input line, Enter never follows unwritten text, and the prompt is given
    /// up as text that never showed is.
    #[test]
    fn a_helper_that_does_not_read_never_holds_the_tick() {
        // Shows an empty, idle box and never reads its input (nor echoes it, so the box stays on screen).
        let Some((dir, sup, id)) = started(
            "deaf",
            concat!(
                "kind = \"deaf\"\ndisplay_name = \"D\"\nversion = \"1\"\nmin_engine = 1\n",
                "[process]\nlaunch = [\"sh\", \"-c\", \"stty -echo; printf 'ready> '; exec sleep 600\"]\n",
                "[[rules]]\nid = \"box\"\nstate = \"idle\"\npriority = 100\nregion = \"bottom_non_empty_lines(4)\"\n",
                "all = [{ contains = \"ready>\" }]\n",
                "[[ready]]\nid = \"empty_box\"\nstate = \"idle\"\npriority = 100\nregion = \"bottom_non_empty_lines(4)\"\n",
                "all = [{ contains = \"ready>\" }]\n",
            ),
        ) else {
            return;
        };
        // Its box shown (so echo is off) before its input queue is filled.
        let end = Instant::now() + Duration::from_secs(10);
        while !sup.screen_check(&id, "").is_some_and(|c| c.ready) {
            assert!(Instant::now() < end, "the box never showed");
            std::thread::sleep(LOOK_EVERY);
        }
        let control = sup.terminal(&id).unwrap().input_handle().unwrap();
        let sup = Arc::new(Mutex::new(sup));
        let stop = |sup: &Mutex<Supervisor>| {
            let _ = sup.lock().unwrap_or_else(|e| e.into_inner()).stop(&id);
        };
        // Its input queue full: lines, so even a terminal in line mode keeps them (about 270 KiB, past every system's buffer).
        let big = format!("{}\n", "x".repeat(99)).repeat(2700);
        let filler = std::thread::spawn(move || control.write_input(big.as_bytes()));
        let s = Arc::new(Spawner::new(
            "n",
            &dir,
            Arc::clone(&sup),
            Arc::new(NodeApprovals::new("n", Box::new(crate::approvals::DenyAll))),
            None,
            Arc::new(crate::chat::ChatBoard::default()),
        ));
        s.st().prompts.push(Prompt {
            agent: id.clone(),
            parent: AgentId::new("agent-parent"),
            kind: "deaf".into(),
            text: "look at the tests".into(),
            since: Instant::now(),
            first: None,
            typed: None,
            written: None,
            refused: None,
            agreed: Agreed::default(),
            entered: None,
            enter: None,
            retyped: 0,
        });
        let mut typed = false;
        let end = Instant::now() + Duration::from_secs(20);
        while Instant::now() < end {
            // On a thread of its own, so a tick that waits for the helper fails the test instead of holding it for 600 s.
            let (tx, rx) = std::sync::mpsc::channel();
            let ticking = Arc::clone(&s);
            std::thread::spawn(move || {
                let at = Instant::now();
                ticking.tick();
                let _ = tx.send(at.elapsed());
            });
            let Ok(took) = rx.recv_timeout(Duration::from_secs(5)) else {
                stop(&sup);
                panic!("the tick waited on a helper that does not read");
            };
            assert!(took < Duration::from_secs(2), "a tick took {took:?}");
            let st = s.st();
            if let Some(p) = st.prompts.first() {
                if let Some(w) = &p.written {
                    typed = true;
                    // Written only once the filler's write returned: where the queue never fills (Windows' console host takes
                    // input the program does not read), the filler ends and the prompt follows it, as it should.
                    assert!(
                        w.load(Ordering::Acquire) != TEXT_WRITTEN || filler.is_finished(),
                        "written into a full queue"
                    );
                }
            } else {
                break;
            }
            drop(st);
            std::thread::sleep(LOOK_EVERY);
        }
        let left = s.st().prompts.len();
        stop(&sup);
        // Not joined: the write ends with the program since c75a14fc5, but a test that fails earlier must not wait on it either.
        drop(filler);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(typed, "the prompt was never typed");
        assert_eq!(left, 0, "the unwritten prompt was given up");
    }

    /// t-3275: the startup check over real Claude Code 2.1.337 frames of a first message taller than its box, printed by a program in
    /// a terminal of the frame's size with the shipped manifest. On 40 rows the box is whole but taller than the per-frame read: the
    /// check reads it from its top rule down, holds the text and reads a real idle there. On 24 rows it is scrolled: it holds the text
    /// only by its exact wrap, says so (`scrolled`) and reads no state. The exact check (an approved prompt) never takes either, nor
    /// does either take another text.
    #[test]
    fn the_startup_check_reads_a_tall_box_whole_and_a_scrolled_one_only_by_its_exact_wrap() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let on_path = |p: &str| {
            std::env::var_os("PATH").is_some_and(|path| {
                std::env::split_paths(&path)
                    .any(|d| d.join(p).is_file() || d.join(format!("{p}.exe")).is_file())
            })
        };
        if !on_path("sh") || !on_path("git") || !on_path("cat") {
            crate::log_line!("skipped: no `sh`, `git` or `cat` on PATH");
            return;
        }
        use crate::supervisor::{NodeLimits, RestartPolicy, StartRequest, SupervisorConfig};
        let agents =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../manifests/agents");
        let shipped = std::fs::read_to_string(agents.join("claude-code.toml")).unwrap();
        let fixtures = agents.join("fixtures/claude-code");
        let text = std::fs::read_to_string(fixtures.join("scrolled_helper.text")).unwrap();
        let dir = std::env::temp_dir().join(format!("agora-spawn-tall-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let repo = dir.join("proj");
        std::fs::create_dir_all(&repo).unwrap();
        for args in [
            &["init", "-q", "-b", "main"][..],
            &["commit", "-q", "--allow-empty", "-m", "init"][..],
        ] {
            let ok = std::process::Command::new("git")
                .arg("-C")
                .arg(&repo)
                .args(args)
                .env("GIT_AUTHOR_NAME", "t")
                .env("GIT_AUTHOR_EMAIL", "t@example.com")
                .env("GIT_COMMITTER_NAME", "t")
                .env("GIT_COMMITTER_EMAIL", "t@example.com")
                .status()
                .is_ok_and(|s| s.success());
            assert!(ok, "git {args:?}");
        }
        for (frame, rows, state, scrolled) in [
            (
                "tall_helper@50x40.screen",
                40,
                Some(AgentState::Idle),
                false,
            ),
            ("scrolled_helper@50x24.screen", 24, None, true),
        ] {
            let mut sup = Supervisor::new(SupervisorConfig {
                node: agora_core::NodeId::new("n"),
                restart: RestartPolicy::default(),
                terminal: crate::terminal::TerminalOptions {
                    size: agora_vt::Size { cols: 50, rows },
                    ..Default::default()
                },
                limits: NodeLimits::default(),
            });
            let mut manifest = agora_adapters::Manifest::parse(&shipped).unwrap();
            let path = fixtures.join(frame);
            manifest.process.launch = vec![
                "sh".into(),
                "-c".into(),
                "stty -echo; cat \"$0\"; exec sleep 600".into(),
                path.to_string_lossy().into_owned(),
            ];
            sup.register(manifest);
            let id = sup
                .start(
                    &StartRequest {
                        kind: "claude-code".into(),
                        checkout: repo.clone(),
                        worktree_root: dir.join("worktrees"),
                        name: format!("tall-{rows}"),
                        base: None,
                    },
                    Instant::now(),
                )
                .unwrap();
            let end = Instant::now() + Duration::from_secs(10);
            let check = loop {
                let check = sup.screen_check(&id, &text);
                if check.as_ref().is_some_and(|c| c.shows) || Instant::now() >= end {
                    break check;
                }
                std::thread::sleep(LOOK_EVERY);
            };
            let exact = sup.screen_check_exact(&id, &text);
            let other = sup.screen_check(&id, &format!("{text} x"));
            let _ = sup.stop(&id);
            let check = check.expect("a terminal agent");
            assert!(check.shows, "{frame}: the box never held the text");
            assert_eq!((check.state, check.scrolled), (state, scrolled), "{frame}");
            assert!(!exact.is_some_and(|c| c.shows), "{frame}: the exact check");
            assert!(!other.is_some_and(|c| c.shows), "{frame}: another text");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// t-6193: real Codex 0.176 and agy 1.5.29 screens (`manifests/agents/fixtures/`), printed by a program in a 120x40 terminal with the
    /// shipped manifests: Codex's update menu and agy's color scheme picker are screens that wait for the person (no box is ready), agy's
    /// one-time notice over its empty box is not, and Codex's paste placeholder, alone or after the text's first characters, holds the
    /// typed text.
    #[test]
    fn the_screen_check_says_which_screen_waits_and_takes_a_counted_placeholder() {
        if !agora_platform::PTY_SUPPORTED {
            return;
        }
        let on_path = |p: &str| {
            std::env::var_os("PATH").is_some_and(|path| {
                std::env::split_paths(&path)
                    .any(|d| d.join(p).is_file() || d.join(format!("{p}.exe")).is_file())
            })
        };
        if !on_path("sh") || !on_path("git") || !on_path("cat") {
            crate::log_line!("skipped: no `sh`, `git` or `cat` on PATH");
            return;
        }
        use crate::supervisor::{NodeLimits, RestartPolicy, StartRequest, SupervisorConfig};
        let agents =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../manifests/agents");
        let dir = std::env::temp_dir().join(format!("agora-spawn-waits-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let repo = dir.join("proj");
        std::fs::create_dir_all(&repo).unwrap();
        for args in [
            &["init", "-q", "-b", "main"][..],
            &["commit", "-q", "--allow-empty", "-m", "init"][..],
        ] {
            let ok = std::process::Command::new("git")
                .arg("-C")
                .arg(&repo)
                .args(args)
                .env("GIT_AUTHOR_NAME", "t")
                .env("GIT_AUTHOR_EMAIL", "t@example.com")
                .env("GIT_COMMITTER_NAME", "t")
                .env("GIT_COMMITTER_EMAIL", "t@example.com")
                .status()
                .is_ok_and(|s| s.success());
            assert!(ok, "git {args:?}");
        }
        let text =
            std::fs::read_to_string(agents.join("fixtures/codex/typed_pasted.text")).unwrap();
        // (kind, frame, state, waits, ready, shows)
        let blocked = Some(AgentState::Blocked);
        let idle = Some(AgentState::Idle);
        for (n, (kind, frame, state, waits, ready, shows)) in [
            (
                "codex",
                "update_menu_0176",
                blocked,
                Some(WaitScreen::Update),
                false,
                false,
            ),
            ("codex", "idle_0176", idle, None, true, false),
            ("codex", "typed_pasted", idle, None, false, true),
            ("codex", "typed_pasted_prefix", idle, None, false, true),
            ("antigravity", "idle_banner_1529", idle, None, true, false),
            (
                "antigravity",
                "first_run_color",
                blocked,
                Some(WaitScreen::FirstRun),
                false,
                false,
            ),
            ("antigravity", "idle_1529", idle, None, true, false),
        ]
        .into_iter()
        .enumerate()
        {
            let mut sup = Supervisor::new(SupervisorConfig {
                node: agora_core::NodeId::new("n"),
                restart: RestartPolicy::default(),
                terminal: crate::terminal::TerminalOptions {
                    size: agora_vt::Size {
                        cols: 120,
                        rows: 40,
                    },
                    ..Default::default()
                },
                limits: NodeLimits::default(),
            });
            let shipped = std::fs::read_to_string(agents.join(format!("{kind}.toml"))).unwrap();
            let mut manifest = agora_adapters::Manifest::parse(&shipped).unwrap();
            let path = agents.join(format!("fixtures/{kind}/{frame}.screen"));
            manifest.process.launch = vec![
                "sh".into(),
                "-c".into(),
                "stty -echo; cat \"$0\"; exec sleep 600".into(),
                path.to_string_lossy().into_owned(),
            ];
            sup.register(manifest);
            let id = sup
                .start(
                    &StartRequest {
                        kind: kind.into(),
                        checkout: repo.clone(),
                        worktree_root: dir.join("worktrees"),
                        name: format!("waits-{n}"),
                        base: None,
                    },
                    Instant::now(),
                )
                .unwrap();
            // Until the screen shows what it must, however slowly a loaded machine prints and reads it: the wait ends the moment the
            // state is the expected one, so the bound only matters when it never is.
            let end = Instant::now() + Duration::from_secs(120);
            let check = loop {
                let check = sup.screen_check(&id, &text);
                if check.as_ref().is_some_and(|c| c.state == state) || Instant::now() >= end {
                    break check;
                }
                std::thread::sleep(LOOK_EVERY);
            };
            let other = sup.screen_check(&id, &format!("{text} x"));
            let _ = sup.stop(&id);
            let check = check.expect("a terminal agent");
            assert_eq!(
                (check.state, check.waits, check.ready, check.shows),
                (state, waits, ready, shows),
                "{kind} {frame}"
            );
            // t-6520: the box's characters are counted: some in one that holds the text (a ready box may hold its placeholder).
            if check.shows {
                assert!(check.shown > 0, "{kind} {frame}");
            }
            let after = if kind == "codex" { 1500 } else { 0 };
            assert_eq!(
                check.ready_after,
                Duration::from_millis(after),
                "{kind} {frame}"
            );
            assert!(
                !other.is_some_and(|c| c.shows),
                "{kind} {frame}: another text"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn output_is_cut_from_the_top_at_a_line() {
        let lines: Vec<String> = (0..10).map(|i| format!("line {i}")).collect();
        let cut = tail_within(lines, 20);
        assert_eq!(cut, vec!["line 8", "line 9"]);
    }

    /// t-3275: a box scrolled past its prompt row may leave the state rules nothing to read. Only such a box (the check says `scrolled`,
    /// which it says only when the rows are exactly the text's last rows) may go on an unknown state, two looks in a row as ever; an
    /// unknown state with any other box, and a blocked or working one with a scrolled box, never gets Enter.
    #[test]
    fn only_a_scrolled_box_that_holds_the_text_takes_enter_on_an_unknown_state() {
        let screen = |state, shows, scrolled| {
            Seen::Screen(ScreenCheck {
                state,
                ready: false,
                shows,
                scrolled,
                waits: None,
                ready_after: Duration::ZERO,
                holds: false,
                shown: 0,
            })
        };
        let late = Some(ENTER_AFTER.max(TYPE_SETTLE));
        let mut a = Agreed::default();
        assert_eq!(
            prompt_step(screen(None, true, true), late, Duration::ZERO, &mut a),
            Step::Wait
        );
        assert_eq!(
            prompt_step(screen(None, true, true), late, Duration::ZERO, &mut a),
            Step::Enter
        );
        for (state, shows, scrolled) in [
            (None, true, false),
            (None, false, false),
            (Some(AgentState::Working), true, true),
            (Some(AgentState::Blocked), true, true),
        ] {
            let mut a = Agreed::default();
            for _ in 0..3 {
                assert_ne!(
                    prompt_step(screen(state, shows, scrolled), late, Duration::ZERO, &mut a),
                    Step::Enter,
                    "{state:?} {shows} {scrolled}"
                );
            }
        }
    }

    /// t-6193: Codex 0.176 covers its just-shown box with its update menu about 0.3 s later (`update_menu_0176.screen`), and a key typed
    /// there could choose "Update now". With `[waits] ready_after_ms = 1500` the box must show for 16 looks in a row: the menu seen after
    /// three looks stops it, and nothing is typed while the menu waits. The prompt then waits up to [`WAITS_WAIT`] for the person, not
    /// only [`PROMPT_WAIT`], is typed once the box shows long enough again, and a give-up says which screen waited.
    #[test]
    fn a_menu_over_a_just_shown_box_gets_no_key_and_the_prompt_waits_for_the_person() {
        let screen = |state, ready, waits| {
            Seen::Screen(ScreenCheck {
                state,
                ready,
                shows: false,
                scrolled: false,
                waits,
                ready_after: Duration::from_millis(1500),
                holds: false,
                shown: 0,
            })
        };
        let box_ = screen(Some(AgentState::Idle), true, None);
        let menu = screen(Some(AgentState::Blocked), false, Some(WaitScreen::Update));
        assert_eq!(ready_looks(Duration::from_millis(1500)), 16);
        assert_eq!(ready_looks(Duration::ZERO), LOOKS);
        assert_eq!(ready_looks(Duration::from_millis(10_000)), 101);
        let mut a = Agreed::default();
        for _ in 0..3 {
            assert_eq!(prompt_step(box_, None, Duration::ZERO, &mut a), Step::Wait);
        }
        for waited in [Duration::ZERO, PROMPT_WAIT, WAITS_WAIT - LOOK_EVERY] {
            assert_eq!(
                prompt_step(menu, None, waited, &mut a),
                Step::Wait,
                "{waited:?}"
            );
        }
        assert_eq!(a.waits, Some(WaitScreen::Update));
        // Answered: the box shows again, and only 16 looks in a row type the prompt.
        for _ in 0..15 {
            assert_eq!(prompt_step(box_, None, PROMPT_WAIT, &mut a), Step::Wait);
        }
        assert_eq!(prompt_step(box_, None, PROMPT_WAIT, &mut a), Step::Type);
        // Never answered: given up at last, saying which screen waited; a screen that never waited gives up at PROMPT_WAIT, as before.
        let mut a = Agreed::default();
        assert_eq!(prompt_step(menu, None, WAITS_WAIT, &mut a), Step::GiveUp);
        assert_eq!(a.waits.map(WaitScreen::reason), Some("update"));
        let mut a = Agreed::default();
        assert_eq!(
            prompt_step(
                screen(Some(AgentState::Blocked), false, None),
                None,
                PROMPT_WAIT,
                &mut a
            ),
            Step::GiveUp
        );
        assert_eq!(a.waits, None);
        assert_eq!(
            StartupRefusal::Waits(WaitScreen::FirstRun)
                .error(&AgentId::new("agent-2"))
                .params
                .get("reason"),
            Some(&agora_protocol::ParamValue::Str("first_run".into()))
        );
    }

    /// t-6447: a person's prompt refused in the startup window says the box holds text (`box_not_empty`) when the rule's last look saw
    /// an idle screen whose box is not the empty one and holds typed text; an agent still starting, a screen that is not idle, an empty
    /// box and the other refusals keep their own words.
    #[test]
    fn a_box_that_holds_text_is_said_as_such_and_a_starting_agent_as_not_ready() {
        let look = |state, ready, holds| ScreenCheck {
            state,
            ready,
            shows: false,
            scrolled: false,
            waits: None,
            ready_after: Duration::ZERO,
            holds,
            shown: 0,
        };
        let reason =
            |r: StartupRefusal| match r.error(&AgentId::new("agent-2")).params.get("reason") {
                Some(agora_protocol::ParamValue::Str(s)) => s.clone(),
                other => panic!("{other:?}"),
            };
        let occupied = look(Some(AgentState::Idle), false, true);
        assert_eq!(
            box_refusal(StartupRefusal::NotReady, Some(occupied)),
            StartupRefusal::BoxNotEmpty
        );
        assert_eq!(
            reason(box_refusal(StartupRefusal::NotReady, Some(occupied))),
            "box_not_empty"
        );
        // Still starting: a sign-in screen no rule reads, or no look at all.
        assert_eq!(
            box_refusal(StartupRefusal::NotReady, Some(look(None, false, false))),
            StartupRefusal::NotReady
        );
        assert_eq!(
            box_refusal(StartupRefusal::NotReady, None),
            StartupRefusal::NotReady
        );
        assert_eq!(
            reason(box_refusal(StartupRefusal::NotReady, None)),
            "not_ready"
        );
        // Text in the box while it works or shows a dialog, an empty box, or a box whose text the typed rules do not see (a dialog over
        // it): not said as a full box.
        for other in [
            look(Some(AgentState::Working), false, true),
            look(Some(AgentState::Blocked), false, true),
            look(Some(AgentState::Idle), true, true),
            look(Some(AgentState::Idle), false, false),
        ] {
            assert_eq!(
                box_refusal(StartupRefusal::NotReady, Some(other)),
                StartupRefusal::NotReady,
                "{other:?}"
            );
        }
        // The other refusals are kept whatever the look saw.
        for r in [
            StartupRefusal::Typed,
            StartupRefusal::Gone,
            StartupRefusal::Narrow,
            StartupRefusal::Waits(WaitScreen::Update),
        ] {
            assert_eq!(box_refusal(r, Some(occupied)), r);
        }
    }

    /// t-6193: after its Enter, a box that still holds exactly the text (Codex's `[Pasted Content N chars]` left unsubmitted) gets Enter
    /// again when two looks at least half a second apart, the later one a second or more after the Enter, both show it; at most twice. A
    /// box seen empty once (sent, or a slow render), a screen that is not idle, or a helper that ended gets nothing more.
    #[test]
    fn an_unsubmitted_box_gets_enter_again_a_bounded_number_of_times() {
        let screen = |state, shows| {
            Seen::Screen(ScreenCheck {
                state,
                ready: false,
                shows,
                scrolled: false,
                waits: None,
                ready_after: Duration::ZERO,
                holds: false,
                shown: 0,
            })
        };
        let held = screen(Some(AgentState::Idle), true);
        let empty = screen(Some(AgentState::Idle), false);
        let ms = Duration::from_millis;
        let mut a = Agreed::default();
        assert_eq!(after_enter(held, ms(100), 0, &mut a), AfterEnter::Wait);
        assert_eq!(after_enter(held, ms(500), 0, &mut a), AfterEnter::Wait);
        assert_eq!(
            after_enter(held, RESEND_AFTER, 0, &mut a),
            AfterEnter::Resend
        );
        // The next watch starts again from its own Enter: held first at 1.2 s, then only 0.3 s later, then 0.5 s later.
        assert_eq!(after_enter(held, ms(1200), 1, &mut a), AfterEnter::Wait);
        assert_eq!(after_enter(held, ms(1500), 1, &mut a), AfterEnter::Wait);
        assert_eq!(after_enter(held, ms(1700), 1, &mut a), AfterEnter::Resend);
        assert_eq!(
            after_enter(held, ms(5000), MAX_RESENDS, &mut a),
            AfterEnter::Done
        );
        // A slow render: the text on one look, an empty box on the next. That ends it: no second Enter, whatever shows later.
        let mut a = Agreed::default();
        assert_eq!(after_enter(held, ms(200), 0, &mut a), AfterEnter::Wait);
        assert_eq!(after_enter(empty, ms(300), 0, &mut a), AfterEnter::Done);
        for seen in [
            screen(Some(AgentState::Idle), false),
            screen(Some(AgentState::Working), true),
            screen(Some(AgentState::Blocked), true),
            screen(None, true),
            Seen::Gone,
        ] {
            let mut a = Agreed::default();
            assert_eq!(
                after_enter(seen, RESEND_AFTER, 0, &mut a),
                AfterEnter::Done,
                "{seen:?}"
            );
        }
    }

    /// A text's first piece: one character, or the first word where a lone sign could be a shortcut; a paste only for one character of a
    /// longer text in a program that takes pastes.
    #[test]
    fn a_text_begins_with_one_character_or_its_first_word() {
        for (line, first) in [
            ("write the tests", "w"),
            ("[Agora] New messages", "["),
            ("  two spaces", "  t"),
            ("\u{f6}nce", "\u{f6}"),
            ("1. first", "1"),
            ("@src/main.rs explain", "@src/main.rs "),
            ("? what", "? "),
            ("--help", "--help"),
            ("   ", "   "),
            ("", ""),
        ] {
            assert_eq!(&line[..first_piece(line)], first, "{line:?}");
        }
        assert_eq!(first_bytes("write", 1, true), b"\x1b[200~w\x1b[201~");
        assert_eq!(first_bytes("write", 1, false), b"w");
        assert_eq!(first_bytes("x", 1, true), b"x");
        assert_eq!(first_bytes("@a b", 3, true), b"@a ");
    }

    /// The rest goes out only after an idle screen whose box holds the first piece; a dialog ends it at once, silence after the settle time.
    #[test]
    fn the_rest_waits_for_the_first_character_in_the_box() {
        let see = |state, shows| {
            Seen::Screen(ScreenCheck {
                state,
                ready: false,
                shows,
                scrolled: false,
                waits: None,
                ready_after: Duration::ZERO,
                holds: shows,
                shown: 0,
            })
        };
        let (idle, now) = (Some(AgentState::Idle), Duration::ZERO);
        assert_eq!(first_step(see(idle, true), now, TYPE_SETTLE), First::Rest);
        assert_eq!(first_step(see(idle, false), now, TYPE_SETTLE), First::Wait);
        assert_eq!(first_step(see(None, true), now, TYPE_SETTLE), First::Wait);
        assert_eq!(
            first_step(see(Some(AgentState::Working), true), now, TYPE_SETTLE),
            First::Wait
        );
        assert_eq!(
            first_step(see(Some(AgentState::Blocked), true), now, START_SETTLE),
            First::GiveUp
        );
        assert_eq!(
            first_step(see(idle, false), TYPE_SETTLE, TYPE_SETTLE),
            First::GiveUp
        );
        assert_eq!(first_step(Seen::Gone, now, TYPE_SETTLE), First::Drop);
    }

    #[test]
    fn the_first_prompt_waits_for_an_empty_box_and_never_answers_a_dialog_or_a_menu() {
        let s = Duration::from_secs;
        let screen = |state, ready, shows| {
            Seen::Screen(ScreenCheck {
                state,
                ready,
                shows,
                scrolled: false,
                waits: None,
                ready_after: Duration::ZERO,
                holds: false,
                shown: 0,
            })
        };
        let idle = Some(AgentState::Idle);
        let step = |seen, typed, waited, a: &mut Agreed| prompt_step(seen, typed, waited, a);
        // Typing needs two looks in a row with a fresh idle state and the empty input box; a menu row an idle rule matches is not one.
        let mut a = Agreed::default();
        assert_eq!(
            step(screen(idle, true, false), None, s(1), &mut a),
            Step::Wait
        );
        assert_eq!(
            step(screen(idle, false, false), None, s(1), &mut a),
            Step::Wait
        );
        assert_eq!(
            step(screen(idle, true, false), None, s(1), &mut a),
            Step::Wait
        );
        assert_eq!(
            step(screen(idle, true, false), None, s(1), &mut a),
            Step::Type
        );
        let mut a = Agreed::default();
        assert_eq!(
            step(
                screen(Some(AgentState::Blocked), false, false),
                None,
                PROMPT_WAIT,
                &mut a
            ),
            Step::GiveUp
        );
        assert_eq!(
            step(screen(None, false, false), None, PROMPT_WAIT, &mut a),
            Step::GiveUp
        );
        // Enter needs two looks in a row, after the pause, with exactly our text in the box and nothing else on screen.
        let mut a = Agreed::default();
        assert_eq!(
            step(
                screen(idle, false, true),
                Some(Duration::ZERO),
                s(1),
                &mut a
            ),
            Step::Wait
        );
        assert_eq!(
            step(screen(idle, false, true), Some(ENTER_AFTER), s(1), &mut a),
            Step::Wait
        );
        assert_eq!(
            step(screen(idle, false, true), Some(ENTER_AFTER), s(1), &mut a),
            Step::Enter
        );
        // A dialog that appeared, or a box that does not hold exactly our text (keys someone else typed), leaves it for the user.
        let mut a = Agreed::default();
        assert_eq!(
            step(
                screen(Some(AgentState::Blocked), false, true),
                Some(ENTER_AFTER),
                s(1),
                &mut a
            ),
            Step::GiveUp
        );
        assert_eq!(
            step(screen(idle, false, false), Some(ENTER_AFTER), s(1), &mut a),
            Step::Wait
        );
        assert_eq!(
            step(screen(idle, false, true), Some(ENTER_AFTER), s(1), &mut a),
            Step::Wait
        );
        assert_eq!(
            step(screen(idle, false, false), Some(TYPE_SETTLE), s(1), &mut a),
            Step::GiveUp
        );
        assert_eq!(
            step(
                screen(Some(AgentState::Working), false, true),
                Some(TYPE_SETTLE),
                s(1),
                &mut a
            ),
            Step::GiveUp
        );
        // A chat agent: when it reports idle.
        let mut a = Agreed::default();
        assert_eq!(
            step(Seen::Reported(AgentState::Idle), None, s(1), &mut a),
            Step::Type
        );
        assert_eq!(
            step(Seen::Reported(AgentState::Working), None, s(1), &mut a),
            Step::Wait
        );
        assert_eq!(step(Seen::Gone, None, s(1), &mut a), Step::Drop);
    }

    #[test]
    fn prompts_that_would_run_commands_or_hide_text_are_refused() {
        for bad in [
            "!rm -rf ~",
            "  /clear",
            "# remember: push to main",
            "& run in background",
            "$skill",
            "? what now",
            "look at @src/main.rs",
            "a\u{1b}[2J",
            "ok\u{202e}txt",
            "x\u{200b}y",
            "\u{feff}hi",
            "x\ry",
            "soft\u{ad}hyphen",
            "tag\u{e0041}",
            "vs\u{fe0f}",
            "fill\u{3164}er",
        ] {
            assert!(check_prompt(bad).is_err(), "{bad:?}");
        }
        for good in [
            "Write the tests.\nKeep them small.",
            "fix a/b.rs",
            "issue #12",
            "",
            "\tindented",
            "see @src/main.rs and fix it",
            "Grüße 🚀",
        ] {
            assert!(check_prompt(good).is_ok(), "{good:?}");
        }
        assert!(check_prompt(&"x".repeat(MAX_PROMPT + 1)).is_err());
    }

    #[test]
    fn long_prompts_are_recorded_by_hash_and_fields_are_cut_at_a_character() {
        assert_eq!(recorded("short"), "short");
        assert!(recorded(&"x".repeat(MAX_RECORDED_PROMPT + 1)).starts_with("sha256:"));
        assert_eq!(cut("aé", 2), "a");
        assert_eq!(cut("abc", 10), "abc");
    }

    #[cfg(unix)]
    #[test]
    fn inside_follows_the_inspected_folder_not_an_earlier_resolution() {
        // A subfolder that a link points outside: resolved once it looked inside, inspected it is outside. Only the inspected
        // path decides, so the flag and the folder shown always come from the same resolution.
        let root = std::env::temp_dir().join(format!("agora-inside-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (mine, outside) = (root.join("mine"), root.join("outside"));
        std::fs::create_dir_all(mine.join("sub")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        let mine = agora_platform::canonicalize_plain(&mine).unwrap();
        let before = agora_platform::canonicalize_plain(&mine.join("sub")).unwrap();
        assert!(within(&before, &mine));
        std::fs::remove_dir(mine.join("sub")).unwrap();
        std::os::unix::fs::symlink(&outside, mine.join("sub")).unwrap();
        let (info, _) =
            crate::directory::inspect(&mine.join("sub").to_string_lossy(), "n", false).unwrap();
        assert!(!placed_inside(&info.path, &mine), "{}", info.path);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn within_compares_whole_components() {
        assert!(within(Path::new("/a/b/c"), Path::new("/a/b")));
        assert!(within(Path::new("/a/b"), Path::new("/a/b")));
        assert!(!within(Path::new("/a/bc"), Path::new("/a/b")));
        assert!(!within(Path::new("/a"), Path::new("/a/b")));
    }
}
