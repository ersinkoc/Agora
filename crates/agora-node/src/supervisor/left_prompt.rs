//! t-17908: a prompt typed into a terminal agent whose Enter the program did not take as one.
//!
//! A program that is just ending its turn may read the text and the Enter behind it in one go. It then takes them for one paste, and the
//! Enter becomes a line break in its input box: the text stands there unsent and the agent sits idle. So the node keeps what it typed and
//! looks at the live bottom on its tick. While the box holds exactly that text on an idle screen, and nothing else was written to the
//! terminal since, it presses Enter once more, a bounded number of times. Everything else ends the watch or only waits: a person's key, a
//! changed letter, a question, a turn that runs. Nothing is ever typed here but that Enter.

use std::sync::{Arc, Mutex, PoisonError, TryLockError};
use std::time::{Duration, Instant};

use agora_core::{AgentId, AgentState};

use super::Supervisor;
use crate::terminal::InputHandle;

/// How long after an Enter the next one may come, how far apart the two looks before it are, and how many come at most: a helper's first
/// prompt has the same ([`crate::spawn`]).
const AGAIN_AFTER: Duration = Duration::from_secs(1);
const HELD_APART: Duration = Duration::from_millis(500);
const MAX_AGAIN: u8 = 2;
/// How long a text that was never seen in the box is looked for: a program at the end of a turn may read nothing for a while.
const UNSEEN: Duration = Duration::from_secs(30);
/// How long a text in the box is watched in all: a turn may run for a while before the screen is idle. Later, a message that goes by
/// itself would surprise more than it helps.
const WATCH_FOR: Duration = Duration::from_secs(10 * 60);
/// The most prompts one below the other that are read as one text.
const MAX_TEXTS: usize = 8;
/// How long the prompt's sender waits for the box to let its text go. A program that reads nothing yet shows the text late, so one that
/// was not seen at all is waited for as long.
const ANSWER_WITHIN: Duration = Duration::from_secs(3);
/// Stop when the node is still acting on this text or waiting for its last Enter to land
/// (the watch itself normally ends about 2.5 s after the text was first seen).
const ANSWER_WITHIN_RETRY: Duration = Duration::from_secs(6);
/// How often, and how far apart, the last look before an Enter is tried while someone else has the supervisor.
const LAST_LOOKS: u8 = 40;
const LAST_LOOK_EVERY: Duration = Duration::from_millis(5);
/// How long the sender waits after the Enter for a box that cannot be read at all: nobody can know more by waiting longer.
pub(crate) const NO_BOX: Duration = Duration::from_millis(500);
/// How far apart the sender's looks are: close at first, since most programs take a prompt at once.
pub(crate) const LOOK_EVERY: Duration = Duration::from_millis(25);
const LOOK_LATER: Duration = Duration::from_millis(100);

/// What the node typed into an agent's box and still looks after.
pub(super) struct LeftPrompt {
    /// The process it was typed into ([`crate::terminal::TerminalHandle::launch`]).
    launch: u64,
    /// The prompts, oldest first: a later one lands below one that still stands in the box.
    texts: Vec<String>,
    /// The terminal's write that was the last Enter ([`InputHandle::try_typed_generation`]): another number, and someone else wrote.
    generation: u64,
    began: Instant,
    entered: Instant,
    /// Since when every look saw the text on an idle screen.
    held: Option<Instant>,
    again: u8,
    /// The box was seen to hold the text.
    seen: bool,
    /// An Enter is on its way on the terminal's input line.
    entering: bool,
    /// Someone else wrote to the terminal since: the box is theirs, and nothing is typed or looked for any more.
    foreign: bool,
}

/// One look at the box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Look {
    idle: bool,
    /// `None`: no box can be read now (a dialog over it, a screen the rule does not know).
    holds: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Next {
    Wait,
    Enter,
    /// The box let the text go, or it is no longer the node's.
    Over,
    /// The text still stands there and gets no more keys.
    Left,
}

impl LeftPrompt {
    /// Whether the node is still about to press Enter for `text` on `launch`, or waiting for what its last Enter did.
    /// Depends on `now` and `self.held`, so callers must read it outside any screen-keyed cache.
    fn is_acting(&self, launch: u64, text: &str, wrote_else: bool, now: Instant) -> bool {
        self.launch == launch
            && !self.foreign
            && !wrote_else
            && self.texts.iter().any(|t| t == text)
            && (self.entering
                || self.held.is_some()
                || now.saturating_duration_since(self.entered) < AGAIN_AFTER + HELD_APART)
    }

    /// What to do on a look at `now`. Pure, so the rule is tested without a terminal.
    fn next(&mut self, look: Look, now: Instant) -> Next {
        if self.entering {
            return Next::Wait;
        }
        let late = now.saturating_duration_since(self.began) >= WATCH_FOR;
        match look.holds {
            None if late => return Next::Over,
            None => {
                self.held = None;
                return Next::Wait;
            }
            Some(false) => {
                let unseen = now.saturating_duration_since(self.entered) < UNSEEN;
                return if !self.seen && unseen {
                    Next::Wait
                } else {
                    Next::Over
                };
            }
            Some(true) => self.seen = true,
        }
        if late {
            return Next::Left;
        }
        if !look.idle {
            self.held = None;
            return Next::Wait;
        }
        let first = *self.held.get_or_insert(now);
        if now.saturating_duration_since(self.entered) < AGAIN_AFTER
            || now.saturating_duration_since(first) < HELD_APART
        {
            return Next::Wait;
        }
        if self.again >= MAX_AGAIN {
            return Next::Left;
        }
        self.again += 1;
        self.held = None;
        Next::Enter
    }
}

impl Supervisor {
    /// The node typed `text` into `id`: `before` is the terminal's last typed write before the text and `after` the Enter's. `None`: no
    /// Enter was pressed, since someone else typed behind the text.
    pub(crate) fn prompt_typed(
        &mut self,
        id: &AgentId,
        text: &str,
        before: u64,
        after: Option<u64>,
    ) {
        let Some(e) = self.agents.get_mut(id) else {
            return;
        };
        let Some(launch) = e.terminal.as_ref().map(|t| t.launch()) else {
            return;
        };
        let now = Instant::now();
        let mut texts = e
            .left
            .take()
            .filter(|w| !w.foreign && w.launch == launch && w.generation == before)
            .map(|w| w.texts)
            .unwrap_or_default();
        texts.push(text.to_owned());
        if texts.len() > MAX_TEXTS {
            texts.remove(0);
        }
        e.left = Some(LeftPrompt {
            launch,
            texts,
            generation: after.unwrap_or_default(),
            began: now,
            entered: now,
            held: None,
            again: 0,
            seen: false,
            entering: false,
            foreign: after.is_none(),
        });
    }

    /// Whether the live box of `id` holds exactly `text`, line breaks aside; `None` when no box can be read.
    fn box_holds(&self, id: &AgentId, text: &str) -> Option<bool> {
        self.look_at(id, text)?.holds
    }

    /// The box and the state of `id` from one read of the screen, so an idle look is never one of a box that a question covers.
    fn look_at(&self, id: &AgentId, text: &str) -> Option<Look> {
        let (check, held) = self.look(id, text, true)?;
        let own = held.map(|t| crate::notice_box::is_own_notice(&t, text));
        Some(Look {
            idle: check.state == Some(AgentState::Idle),
            holds: if check.shows { Some(true) } else { own },
        })
    }

    /// Whether the prompt `text` still stands in the live box of `id`: alone, with the node's other prompts, or, when someone else wrote
    /// there since, among what they typed. Only then: a program without a box of its own on the screen may show a sent text under it.
    fn stands(&self, id: &AgentId, text: &str) -> bool {
        if self.box_holds(id, text) == Some(true) {
            return true;
        }
        let Some(e) = self.agents.get(id) else {
            return false;
        };
        let Some(w) = &e.left else {
            return false;
        };
        // Checked even while `prompts_typing > 0` so a foreign key typed behind A keeps A standing (note: while another prompt B is
        // being typed, `wrote_else` also sees B's write as someone else's until B's Enter lands).
        if w.foreign || wrote_else(e, w) {
            let squash = |s: &str| s.split_whitespace().collect::<String>();
            return self.screen_check(id, text).is_some_and(|c| c.holds)
                && self.inspect_input_box(id, |t| squash(t).contains(&squash(text))) == Some(true);
        }
        w.texts.iter().any(|t| t == text)
            && self.left_look(id, &w.texts).and_then(|l| l.holds) == Some(true)
    }

    /// What the live screen says about `id`'s input box right now (t-18075): `Holds` when `[[typed]]` matched, `Readable` when `[[ready]]`
    /// matched or `input_box` captured a box (whatever placeholder stands in it), and `Unreadable` when none of the three read a box.
    fn read_box(&self, id: &AgentId, text: &str) -> BoxRead {
        let Some(e) = self.agents.get(id) else {
            return BoxRead::Unreadable;
        };
        let has_input_box = self
            .kinds
            .get(&e.agent.kind)
            .is_some_and(|k| k.manifest.input_box.is_some());
        let Some(check) = self.screen_check(id, text) else {
            return BoxRead::Unreadable;
        };
        if check.holds {
            return BoxRead::Holds;
        }
        if check.ready || (has_input_box && self.inspect_input_box(id, |_| ()).is_some()) {
            return BoxRead::Readable;
        }
        BoxRead::Unreadable
    }

    /// t-18075: whether a draft key is known on `id` (with `prompts_typing == 0` and an `input_box` manifest rule) and no box can be
    /// read right now (e.g. a cleared / half-drawn screen).
    pub(crate) fn box_unreadable_with_draft(&self, id: &AgentId, text: &str) -> bool {
        self.agents.get(id).is_some_and(|e| {
            let has_input_box = self
                .kinds
                .get(&e.agent.kind)
                .is_some_and(|k| k.manifest.input_box.is_some());
            e.prompts_typing == 0
                && has_input_box
                && e.terminal
                    .as_ref()
                    .is_some_and(|t| t.draft_snap(false).at.is_some())
                && self.read_box(id, text) == BoxRead::Unreadable
        })
    }

    /// t-18075: checks whether `id`'s live box holds somebody's unsent draft at look time, returning a [`crate::terminal::DraftSnap`]
    /// to be re-checked under `InputLine::writer` right before writing.
    /// When `prompts_typing > 0`, returns `Ok(Some(snap))` so the late check catches any key typed after the previous node write (`A+x+B`).
    /// Refuses only on `check.holds` (as in 72); a readable box with `holds` false (even with a placeholder while working) goes through.
    pub(crate) fn check_box_for_prompt(
        &self,
        id: &AgentId,
        text: &str,
    ) -> Result<Option<crate::terminal::DraftSnap>, ()> {
        let Some(e) = self.agents.get(id) else {
            return Ok(None);
        };
        let Some(term) = e.terminal.as_ref() else {
            return Ok(None);
        };
        let typing = e.prompts_typing > 0;
        let snap = term.draft_snap(typing);
        if typing || snap.at.is_none() {
            return Ok(Some(snap));
        }
        let has_input_box = self
            .kinds
            .get(&e.agent.kind)
            .is_some_and(|k| k.manifest.input_box.is_some());
        if !has_input_box {
            return Ok(Some(snap));
        }
        if self.read_box(id, text) != BoxRead::Holds {
            return Ok(Some(snap));
        }
        if let Some(w) = &e.left {
            let same_launch = term.launch() == w.launch;
            if !w.foreign
                && same_launch
                && !wrote_else(e, w)
                && self.left_look(id, &w.texts).and_then(|l| l.holds) == Some(true)
            {
                return Ok(Some(snap));
            }
        }
        Err(())
    }

    /// t-18075 part 2 (small form): whether a dispatched task should wait rather than be pasted into `id`'s box now.
    /// True while a window prompt is being typed (`prompts_typing > 0`), a person left an unsent draft matching `[[typed]]`,
    /// or the node's own standing prompt still holds in the box (`left_look` holds — never `left.is_some()`), or a task's text stands
    /// there with someone's letters behind it ([`Self::box_left_behind`]).
    pub(crate) fn box_holds_task(&self, id: &AgentId) -> bool {
        let Some(e) = self.agents.get(id) else {
            return false;
        };
        if e.prompts_typing > 0
            || self.box_left_behind(id)
            || self.check_box_for_prompt(id, "x").is_err()
        {
            return true;
        }
        if let Some(w) = &e.left {
            if self.left_look(id, &w.texts).and_then(|l| l.holds) == Some(true) {
                return true;
            }
        }
        false
    }

    /// t-18749: whether a task's text whose Enter was held back may still stand in `id`'s box with what someone typed behind it. Judged by
    /// the writes, so a kind whose box cannot be read is no exception; a box seen empty on an idle screen is free whatever they say.
    pub(crate) fn box_left_behind(&self, id: &AgentId) -> bool {
        self.terminal(id).is_some_and(|t| t.held_back())
            && !self
                .screen_check(id, "x")
                .is_some_and(|c| c.state == Some(AgentState::Idle) && c.ready)
    }

    /// The node's tick: whether that mark of `id` still stands. A turn that began took what was in the box, and ends it.
    pub(crate) fn still_held_back(&self, id: &AgentId, state: AgentState) -> bool {
        let Some(t) = self.terminal(id).filter(|t| t.held_back()) else {
            return false;
        };
        if state == AgentState::Working {
            t.set_held_back(false);
            return false;
        }
        true
    }

    fn left_look(&self, id: &AgentId, texts: &[String]) -> Option<Look> {
        // The box may have let the first ones go before the last was typed.
        let mut last = None;
        for from in 0..texts.len() {
            let look = self.look_at(id, &texts[from..].join("\n"))?;
            if look.holds == Some(true) {
                return Some(look);
            }
            last = Some(look);
        }
        last
    }

    /// Looks after every prompt that may still stand in its box. The Enters to send, each only while the terminal's writes are at the
    /// number given with it.
    fn left_prompts(&mut self) -> Vec<(AgentId, InputHandle, u64)> {
        let watched: Vec<(AgentId, Vec<String>)> = self
            .agents
            .iter()
            // The node types its next prompt there right now: that one joins these when its Enter was written.
            .filter(|(_, e)| e.prompts_typing == 0 && e.left.as_ref().is_some_and(|w| !w.foreign))
            .filter_map(|(id, e)| Some((id.clone(), e.left.as_ref()?.texts.clone())))
            .collect();
        let mut enter = Vec::new();
        for (id, texts) in watched {
            let look = self.left_look(&id, &texts);
            let Some(e) = self.agents.get_mut(&id) else {
                continue;
            };
            if e.left.as_ref().is_some_and(|w| wrote_else(e, w)) {
                if let Some(w) = e.left.as_mut() {
                    w.foreign = true;
                }
                continue;
            }
            let control = e
                .terminal
                .as_ref()
                .and_then(|t| Some((t.launch(), t.input_handle().ok()?)));
            let (Some(w), Some(look), Some((launch, control))) = (e.left.as_mut(), look, control)
            else {
                e.left = None;
                continue;
            };
            if launch != w.launch {
                e.left = None;
                continue;
            }
            match w.next(look, Instant::now()) {
                Next::Wait => {}
                Next::Enter => {
                    w.entering = true;
                    enter.push((id, control, w.generation));
                }
                Next::Over => e.left = None,
                Next::Left => {
                    crate::log_line!(
                        "agent {}: a prompt still stands in its input box: prompts={} enters={} after_s={}",
                        id.as_str(),
                        w.texts.len(),
                        u32::from(w.again) + 1,
                        w.began.elapsed().as_secs()
                    );
                    e.left = None;
                }
            }
        }
        enter
    }

    /// The last look before the Enter: the box still holds the text on an idle screen. The writer keeps a person's keys out until the
    /// Enter is written, but not the program: a question it draws in the moment between this read and the key would still get it.
    fn left_still(&self, id: &AgentId, generation: u64) -> bool {
        self.agents
            .get(id)
            .and_then(|e| e.left.as_ref())
            .filter(|w| w.generation == generation)
            .and_then(|w| self.left_look(id, &w.texts))
            .is_some_and(|l| l.idle && l.holds == Some(true))
    }

    /// The Enter [`Self::left_prompts`] asked for was written as the terminal's write `after`, or it was not: then the watch goes on
    /// without a key, and its next look says whether the box is still the node's.
    fn left_entered(&mut self, id: &AgentId, before: u64, after: Option<u64>) {
        let Some(w) = self
            .agents
            .get_mut(id)
            .and_then(|e| e.left.as_mut())
            .filter(|w| w.generation == before)
        else {
            return;
        };
        w.entering = false;
        match after {
            Some(after) => {
                w.generation = after;
                w.entered = Instant::now();
            }
            None => w.again = w.again.saturating_sub(1),
        }
    }
}

/// Whether someone else wrote to the agent's terminal since the node's last Enter there; a report of the window's terminal is no writing. `false` while a write is under way.
fn wrote_else(e: &super::Entry, w: &LeftPrompt) -> bool {
    !w.entering
        && e.terminal
            .as_ref()
            .and_then(|t| t.input_handle().ok()?.try_typed_generation())
            .is_some_and(|now| now != w.generation)
}

/// The node's tick: Enter again for each prompt that still stands in its box. Written on the terminal's input line, never on the tick.
pub(crate) fn tick(supervisor: &Arc<Mutex<Supervisor>>) {
    let enter = supervisor
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .left_prompts();
    for (id, control, generation) in enter {
        let sup = Arc::clone(supervisor);
        let agent = id.clone();
        let queued = control.then(1, move |c| {
            // The write waited its turn: a question that came up meanwhile must not get the key. Looked at with the writer held, so
            // nothing is typed between the look and the key, and never waiting there for the supervisor: a person's key would wait
            // too. While someone else has it, the writer is let go and tried again.
            let mut after = Ok(None);
            for _ in 0..LAST_LOOKS {
                let mut busy = false;
                after = c.write_if_untyped(generation, b"\r", || match sup.try_lock() {
                    Ok(sup) => sup.left_still(&agent, generation),
                    Err(TryLockError::Poisoned(e)) => e.into_inner().left_still(&agent, generation),
                    Err(TryLockError::WouldBlock) => {
                        busy = true;
                        false
                    }
                });
                if !busy {
                    break;
                }
                std::thread::sleep(LAST_LOOK_EVERY);
            }
            sup.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .left_entered(&agent, generation, after.ok().flatten());
        });
        if queued.is_err() {
            supervisor
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .left_entered(&id, generation, None);
        }
    }
}

/// How the typing of a prompt ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TypedIn {
    /// The text and its Enter.
    Entered,
    /// The text without its Enter: someone else typed behind it, or the terminal refused the Enter.
    Kept,
    /// Nothing: the terminal takes no more writes.
    Failed,
    /// t-18075: nothing was written because somebody typed a draft key between the look and the write.
    Draft,
}

/// Result of reading the live input box (t-18075).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BoxRead {
    /// `[[typed]]` matched (box holds text).
    Holds,
    /// `[[ready]]` matched or `input_box` captured a box (whatever placeholder stands in it), with `holds` false.
    Readable,
    /// Neither `[[ready]]`, `[[typed]]`, nor `input_box` could read a box right now.
    Unreadable,
}

/// What the sender of a prompt hears.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BoxAnswer {
    /// Its Enter was pressed and the box does not hold the text, or nobody can know: a kind whose box the node cannot read, a text that
    /// never showed there.
    Went,
    /// The text stands in the box, unsent.
    Stands,
    /// Its turn on the input line has not ended.
    Untyped,
    /// It was not written: the program has ended.
    Gone,
    /// t-18075: it was not written because somebody typed a draft key between the look and the write.
    Draft,
}

/// How long `ask_the_box` waits: longer only when the prompt is already typed, still stands, and this watch is still acting on it.
fn answer_deadline(done: bool, stands: bool, acting: bool) -> Duration {
    if done && stands && acting {
        ANSWER_WITHIN_RETRY
    } else {
        ANSWER_WITHIN
    }
}

/// Waits for what the sender of the prompt `text`, queued on the input line of `id`, has to be told. `entered` is set once its typing
/// ended. With no Enter pressed the node did not send it, whatever the box shows by then: what the person who typed behind it did with it
/// (sent, changed, cleared) cannot be told from the box. The supervisor's lock is held for each look only.
pub(crate) fn ask_the_box(
    supervisor: &Mutex<Supervisor>,
    id: &AgentId,
    text: &str,
    entered: &std::sync::OnceLock<TypedIn>,
) -> BoxAnswer {
    // An agent that is no longer there took a text whose Enter was pressed, and no other. Asked when that is seen: the Enter may have come
    // while the lock was waited for, and may be what ended the agent.
    let ended = || match entered.get() {
        Some(TypedIn::Entered) => BoxAnswer::Went,
        _ => BoxAnswer::Gone,
    };
    let began = Instant::now();
    let mut seen = false;
    // t-18075: when the box was first read without `text` after `seen` and `done`, and when it first became unreadable.
    let mut empty_at: Option<Instant> = None;
    let mut unreadable_since: Option<Instant> = None;
    // Since when the Enter is written, and whether any look read a box.
    let (mut since, mut read) = (None, false);
    // The last look and what it was a look at: a screen that stands still is not read again.
    let mut last = None;
    loop {
        let done = match entered.get() {
            Some(TypedIn::Failed) => return BoxAnswer::Gone,
            Some(TypedIn::Draft) => return BoxAnswer::Draft,
            Some(TypedIn::Kept) => return BoxAnswer::Stands,
            Some(TypedIn::Entered) => true,
            None => false,
        };
        let (stands, box_read, foreign, acting) = {
            let sup = supervisor.lock().unwrap_or_else(PoisonError::into_inner);
            let Some(e) = sup.agents.get(id) else {
                return ended();
            };
            let ruled = sup
                .kinds
                .get(&e.agent.kind)
                .is_some_and(|k| k.manifest.input_box.is_some());
            let Some(term) = e.terminal.as_ref() else {
                return ended();
            };
            // Nothing to look at, and the Enter was pressed: nobody can know more.
            if !ruled && done {
                return BoxAnswer::Went;
            }
            if !ruled && began.elapsed() >= ANSWER_WITHIN {
                return BoxAnswer::Untyped;
            }
            // Read outside `last`: depends on time (`entered`) and `held`, not only on screen/write counters.
            let acting = e.left.as_ref().is_some_and(|w| {
                let else_wrote = wrote_else(e, w);
                w.is_acting(term.launch(), text, else_wrote, Instant::now())
            });
            let at = (
                (term.seq(), term.inputs(), e.prompts_typing),
                e.left.as_ref().map(|w| (w.generation, w.foreign)),
            );
            let (stands, box_read, foreign) = match last {
                Some((same, look)) if same == at => look,
                _ => {
                    let stands = sup.stands(id, text);
                    let box_read = stands || sup.read_box(id, text) != BoxRead::Unreadable;
                    let foreign = sup
                        .agents
                        .get(id)
                        .and_then(|e| {
                            let w = e.left.as_ref()?;
                            Some(w.foreign || wrote_else(e, w))
                        })
                        .unwrap_or(false);
                    let look = (stands, box_read, foreign);
                    last = Some((at, look));
                    look
                }
            };
            (stands, box_read, foreign, acting)
        };
        if done && seen {
            if box_read && !stands {
                unreadable_since = None;
                // Confirm the box is really empty on two looks `LOOK_EVERY` apart when someone else wrote; without a foreign key,
                // return `Went` at once as in 72 (0 ms extra on ordinary prompts).
                if !foreign {
                    return BoxAnswer::Went;
                }
                let first = *empty_at.get_or_insert_with(Instant::now);
                if first.elapsed() >= LOOK_EVERY {
                    return BoxAnswer::Went;
                }
            } else if !box_read && foreign {
                // Unreadable screen with a foreign key written: hold back `Went` for up to NO_BOX (half-drawn screen).
                empty_at = None;
                if unreadable_since.get_or_insert_with(Instant::now).elapsed() >= NO_BOX {
                    return BoxAnswer::Went;
                }
            } else if !box_read {
                // Unreadable screen with no foreign key (e.g. a dialog or boxless working screen): `Went` at once as in 72.
                return BoxAnswer::Went;
            } else {
                empty_at = None;
                unreadable_since = None;
            }
        }
        read |= box_read;
        if done && !read && since.get_or_insert_with(Instant::now).elapsed() >= NO_BOX {
            return BoxAnswer::Went;
        }
        seen |= stands;
        if began.elapsed() >= answer_deadline(done, stands, acting && !foreign) {
            return match (done, stands) {
                (false, _) => BoxAnswer::Untyped,
                (true, true) => BoxAnswer::Stands,
                (true, false) => BoxAnswer::Went,
            };
        }
        std::thread::sleep(if began.elapsed() < NO_BOX {
            LOOK_EVERY
        } else {
            LOOK_LATER
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const IN_BOX: Look = Look {
        idle: true,
        holds: Some(true),
    };

    fn watch(now: Instant) -> LeftPrompt {
        LeftPrompt {
            launch: 1,
            texts: vec!["hello".into()],
            generation: 1,
            began: now,
            entered: now,
            held: None,
            again: 0,
            seen: false,
            entering: false,
            foreign: false,
        }
    }

    #[test]
    fn enter_comes_again_only_on_a_calm_screen_that_holds_the_text() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut w = watch(start);
        // A turn runs: no key, however long.
        let works = Look {
            idle: false,
            ..IN_BOX
        };
        assert_eq!(w.next(works, at(60_000)), Next::Wait);
        assert_eq!(w.next(IN_BOX, at(61_000)), Next::Wait);
        assert_eq!(w.next(IN_BOX, at(61_400)), Next::Wait);
        // It worked once more in between: the calm is counted anew.
        assert_eq!(w.next(works, at(61_450)), Next::Wait);
        assert_eq!(w.next(IN_BOX, at(61_600)), Next::Wait);
        assert_eq!(w.next(IN_BOX, at(62_100)), Next::Enter);
        w.entered = at(62_100);
        assert_eq!(w.next(IN_BOX, at(62_700)), Next::Wait);
        assert_eq!(w.next(IN_BOX, at(63_300)), Next::Enter);
        w.entered = at(63_300);
        assert_eq!(w.next(IN_BOX, at(64_400)), Next::Wait);
        assert_eq!(w.next(IN_BOX, at(64_900)), Next::Left);
    }

    #[test]
    fn a_box_that_let_the_text_go_or_shows_a_question_gets_no_key() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let other = Look {
            idle: true,
            holds: Some(false),
        };
        let covered = Look {
            idle: false,
            holds: None,
        };
        let mut w = watch(start);
        assert_eq!(w.next(other, at(100)), Next::Wait, "not read yet");
        assert_eq!(w.next(IN_BOX, at(200)), Next::Wait);
        assert_eq!(w.next(covered, at(5_000)), Next::Wait);
        assert_eq!(w.next(IN_BOX, at(5_100)), Next::Wait, "calm begins again");
        assert_eq!(w.next(other, at(5_200)), Next::Over);
        assert_eq!(watch(start).next(other, at(30_000)), Next::Over);
        let mut long = watch(start);
        assert_eq!(long.next(covered, start + WATCH_FOR), Next::Over);
        assert_eq!(long.next(IN_BOX, start + WATCH_FOR), Next::Left);
    }

    #[test]
    fn ask_the_box_waits_past_answer_within_only_while_watch_is_acting() {
        let start = Instant::now();
        let after = |ms| start + Duration::from_millis(ms);

        assert_eq!(answer_deadline(true, true, true), ANSWER_WITHIN_RETRY);
        assert_eq!(answer_deadline(true, true, false), ANSWER_WITHIN);
        assert_eq!(answer_deadline(false, true, true), ANSWER_WITHIN);
        assert_eq!(answer_deadline(true, false, true), ANSWER_WITHIN);

        // Idle and held (even after the grace window): still acting.
        let mut held = watch(start);
        held.again = MAX_AGAIN;
        held.held = Some(after(1_600));
        assert!(held.is_acting(1, "hello", false, after(2_000)));

        // Busy (not held) past the grace window: not acting, returns Stands at 3 s.
        let busy = watch(start);
        assert!(!busy.is_acting(1, "hello", false, after(2_000)));

        // Last Enter written 200 ms ago: still acting (grace window).
        let mut last = watch(start);
        last.again = MAX_AGAIN;
        assert!(last.is_acting(1, "hello", false, after(200)));

        // Last Enter written 2 s ago with no held box: no longer acting.
        assert!(!last.is_acting(1, "hello", false, after(2_000)));

        // In-flight Enter keeps acting past the grace window.
        last.entering = true;
        assert!(last.is_acting(1, "hello", false, after(2_000)));
        last.entering = false;

        // Foreign key, other write, wrong launch, or different prompt text: never acting.
        assert!(!watch(start).is_acting(1, "hello", true, after(200)));
        assert!(!watch(start).is_acting(2, "hello", false, after(200)));
        assert!(!watch(start).is_acting(1, "other", false, after(200)));
        let mut foreign = watch(start);
        foreign.foreign = true;
        assert!(!foreign.is_acting(1, "hello", false, after(200)));
    }
}
