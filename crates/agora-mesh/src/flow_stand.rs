//! t-15681: a flow that stands still says so. Every pause of a run that is not the owner's own Stop, and a card the flow could give to
//! nobody for [`UNGIVEN_MS`], is told to the project's leader once for its cause; and a flow's notice whose agent could not be reached is
//! kept and sent again for [`OWED_MS`]. Both boards' writers use it ([`Standing`]), so a machine's own flow and a shared one say the same.
//!
//! Kept in memory, never in the board: after a restart what still stands still is told once more, which is true then too.

use std::collections::BTreeMap;

use agora_core::flow::{Flow, Kind};
use agora_core::flow_run::Phase;
use agora_protocol::v1::{FlowState, FlowStatement};

use crate::flow_drive::{FlowRuntime, Notice};
use crate::flow_runs::FlowRuns;

/// How long a card waits for an agent before the leader is told.
pub const UNGIVEN_MS: u64 = 10 * 60 * 1000;
/// How long a notice that reached nobody is tried again, and how often.
pub const OWED_MS: u64 = 60 * 60 * 1000;
const RETRY_MS: u64 = 10 * 1000;
/// The most notices kept; the oldest goes first.
const MAX_OWED: usize = 256;
/// t-16565: how long a post may be out before the next one to its agent goes without its answer. An answer comes, or is given up, long
/// before.
const OUT_MS: u64 = 2 * 60 * 1000;
/// The most text of one post that gathers several notices; a machine takes 16 KiB.
const MAX_POST: usize = 12 * 1024;

/// The least the two clocks of [`Awake`] must part for it to count: passes are a second apart, and a busy machine is late by less.
const SLEPT_MS: u64 = 5_000;

/// t-15681: tells the time a machine slept, or its clock was set, between two passes of its flows, so that a wait's seconds count only
/// while it is awake (as t-14364 for a check's limit).
#[derive(Debug, Default)]
pub struct Awake {
    last: Option<(u64, std::time::Duration)>,
}

impl Awake {
    /// How much further the wall clock went than the time awake since the last pass, in milliseconds: a sleep or a clock set forward is
    /// positive, a clock set back negative; `None` for less than [`SLEPT_MS`] and at the first pass.
    pub fn parted(&mut self, now_ms: u64, awake: std::time::Duration) -> Option<i64> {
        let (wall, up) = self.last.replace((now_ms, awake))?;
        let went = i64::try_from(now_ms)
            .ok()?
            .checked_sub(i64::try_from(wall).ok()?)?;
        let ran = i64::try_from(awake.saturating_sub(up).as_millis()).ok()?;
        let parted = went.checked_sub(ran)?;
        (parted.unsigned_abs() >= SLEPT_MS).then_some(parted)
    }
}

/// t-15895: how long the machine of the agent a run waits for could not be reached. In memory: after a restart the count starts again.
#[derive(Debug, Default)]
pub struct Away {
    cards: BTreeMap<Key, (String, u64, u64)>,
}

impl Away {
    /// How long, at `now_ms`, the machine of the agent that has `review` was away since the run of `task` in `project`'s flow began to wait
    /// for it; `here`: whether it can be reached now.
    pub fn count(
        &mut self,
        project: &str,
        sha256: [u8; 32],
        (task, review): (&str, &str),
        here: bool,
        now_ms: u64,
    ) -> u64 {
        let seen = self
            .cards
            .entry(key(project, sha256, Some(task)))
            .or_insert_with(|| (review.to_string(), now_ms, 0));
        if seen.0 != review {
            *seen = (review.to_string(), now_ms, 0);
        }
        let went = now_ms.saturating_sub(std::mem::replace(&mut seen.1, now_ms));
        if !here {
            seen.2 = seen.2.saturating_add(went);
        }
        seen.2
    }

    /// Keeps only the cards of the flows in force that are still in hand (`""` for a flow alone).
    pub fn retain_flows(&mut self, mut in_force: impl FnMut(&str, &[u8; 32], &str) -> bool) {
        self.cards
            .retain(|(project, sha256, card), _| in_force(project, sha256, card));
    }
}

/// The first wait of [`Spaced`]; twice as long each time.
pub const AGAIN_MS: u64 = 5_000;

/// t-15712: a review its agent left without a word goes to that same agent again only after a while, twice as long each time, so that a
/// machine that cannot type for a moment does not use up the tries. Another agent of the slot is asked at once. In memory: after a
/// restart the wait starts again.
#[derive(Debug, Default)]
pub struct Spaced {
    waits: BTreeMap<Key, Again>,
}

#[derive(Debug)]
struct Again {
    task: String,
    times: u32,
    at_ms: u64,
}

impl Spaced {
    /// Whether the give that makes the run `rt` (the board's own run may still stand at the wait before it) waits at `now_ms` before it
    /// may go to the agent that left it.
    pub fn holds(
        &mut self,
        project: &str,
        sha256: [u8; 32],
        rt: &FlowRuntime,
        now_ms: u64,
    ) -> bool {
        let key = key(project, sha256, rt.task.as_deref());
        let times = rt.run.as_ref().map_or(0, |run| run.times_left());
        let (Some(task), 1..) = (rt.task.as_deref(), times) else {
            self.waits.remove(&key);
            return false;
        };
        let fresh = || Again {
            task: task.to_string(),
            times,
            at_ms: now_ms,
        };
        let wait = self.waits.entry(key).or_insert_with(fresh);
        if wait.task != task || wait.times != times {
            *wait = fresh();
        }
        let long = AGAIN_MS << (times - 1).min(5);
        // A clock set back never makes it longer.
        now_ms >= wait.at_ms && now_ms < wait.at_ms.saturating_add(long)
    }
}

/// The cause a flow stands still for: the task, the step and the word (a pause's [`FlowRuntime::paused_why`], or `ungiven`).
type Cause = (String, usize, &'static str);

impl Seen {
    /// Whether it is to be told now; if so it is tried again after a while, until [`Standing::told`].
    fn is_due(&mut self, now_ms: u64) -> bool {
        // A clock set back starts the waits again rather than making them longer.
        self.since_ms = self.since_ms.min(now_ms);
        self.again_ms = self.again_ms.min(now_ms.saturating_add(RETRY_MS));
        let ungiven = self.cause.2 == "ungiven";
        let waited = !ungiven || now_ms >= self.since_ms.saturating_add(UNGIVEN_MS);
        let due = !self.told && waited && now_ms >= self.again_ms;
        if due {
            self.again_ms = now_ms.saturating_add(RETRY_MS);
        }
        due
    }
}

/// A project, a flow's hash and one card it has in hand (Amendment G: each stands still for itself); no card for the flow alone.
type Key = (String, [u8; 32], String);

fn key(project: &str, sha256: [u8; 32], card: Option<&str>) -> Key {
    let card = card.unwrap_or_default().to_string();
    (project.to_string(), sha256, card)
}

#[derive(Debug)]
struct Seen {
    cause: Cause,
    /// The statement's nonce: each time the owner enables the flow is told anew, also when it stands still at once for the same cause.
    enable: String,
    since_ms: u64,
    told: bool,
    /// The cards a notice about all of them names, each with its cause: told with it.
    names: Vec<Cause>,
    /// Tried and not sent: not before this.
    again_ms: u64,
}

/// A notice that reached nobody yet, as far as its writer knows.
#[derive(Debug, Clone)]
pub struct Owed {
    pub notice: Notice,
    /// t-15842, the hub's: the project it is about.
    pub project: String,
    /// It is for the project's leader, so for whoever leads when it goes.
    pub to_leader: bool,
    /// It was sent twice, the first time without an answer: it may have arrived, so it is not sent a third time.
    pub resent: bool,
    /// t-16565: it says that this flow stands still, which [`Standing::due`] gave: it is true only for as long as the flow does.
    pub stands: Option<[u8; 32]>,
    /// t-17238: persisted hub outbox id for this notice (`None` for local/in-memory-only notices).
    pub id: Option<u64>,
    /// t-17238: exact persisted ids of earlier notices dropped when [`Standing::posts`] coalesced them into this one.
    pub superseded_ids: Vec<u64>,
    /// Its place among the notices of its board's writer.
    seq: u64,
    until_ms: u64,
    again_ms: u64,
}

impl Owed {
    /// `notice` to send now; it is owed for [`OWED_MS`] from `now_ms`, however often it is sent.
    pub fn new(notice: Notice, now_ms: u64) -> Self {
        Self {
            notice,
            project: String::new(),
            to_leader: false,
            resent: false,
            stands: None,
            id: None,
            superseded_ids: Vec::new(),
            seq: 0,
            until_ms: now_ms.saturating_add(OWED_MS),
            again_ms: now_ms,
        }
    }

    /// t-17238: every persisted outbox id satisfied when this notice is acknowledged or given up.
    pub fn acked_ids(&self) -> impl Iterator<Item = u64> + '_ {
        self.id
            .into_iter()
            .chain(self.superseded_ids.iter().copied())
    }
}

/// How long a machine that answers that it does not have the flow is asked to run its check, how soon first, and at most how seldom.
const TAKES_MS: u64 = 5 * 60 * 1000;
const TAKES_FIRST_MS: u64 = 1_000;
const TAKES_MAX_MS: u64 = 30_000;

/// t-15829: a check can reach its machine before the flow its owner just started does. It is asked again, soon at first and twice as long
/// each time, for [`TAKES_MS`]; a machine that never takes the flow pauses the run then. In memory: after a restart the time starts again.
#[derive(Debug, Default)]
pub struct Untaken {
    waits: BTreeMap<Key, Waits>,
}

#[derive(Debug)]
struct Waits {
    task: Option<String>,
    enable: String,
    times: u32,
    since_ms: u64,
    last_ms: u64,
}

impl Untaken {
    /// The machine of the check of `rt`'s run answered at `now_ms` that it does not have the flow: how long to wait before it is asked
    /// again, or `None` when it was asked long enough.
    pub fn again(
        &mut self,
        project: &str,
        statement: &FlowStatement,
        rt: &FlowRuntime,
        now_ms: u64,
    ) -> Option<u64> {
        let key = key(project, rt.sha256, rt.task.as_deref());
        let fresh = || Waits {
            task: rt.task.clone(),
            enable: statement.nonce.clone(),
            times: 0,
            since_ms: now_ms,
            last_ms: now_ms,
        };
        let wait = self.waits.entry(key).or_insert_with(fresh);
        // Not heard of for longer than it is ever left alone (its link was down, this computer slept): the time starts again. So it does
        // for a clock set back.
        let unheard = now_ms < wait.last_ms || now_ms - wait.last_ms > 3 * TAKES_MAX_MS;
        if wait.task != rt.task || wait.enable != statement.nonce || unheard {
            *wait = fresh();
        }
        if now_ms - wait.since_ms >= TAKES_MS {
            return None;
        }
        let long = (TAKES_FIRST_MS << wait.times.min(8)).min(TAKES_MAX_MS);
        wait.times = wait.times.saturating_add(1);
        wait.last_ms = now_ms;
        Some(long)
    }

    /// The machine has the flow, or nothing is asked of it any more.
    pub fn clear(&mut self, project: &str, sha256: [u8; 32], card: Option<&str>) {
        self.waits.remove(&key(project, sha256, card));
    }

    /// Keeps only the cards of the flows in force that are still in hand (`""` for a flow alone).
    pub fn retain_flows(&mut self, mut in_force: impl FnMut(&str, &[u8; 32], &str) -> bool) {
        self.waits
            .retain(|(project, sha256, card), _| in_force(project, sha256, card));
    }
}

/// What a board's writer last saw and told of its flows that stand still, and the notices it still owes.
#[derive(Debug, Default)]
pub struct Standing {
    seen: BTreeMap<Key, Seen>,
    owed: Vec<Owed>,
    /// t-16565: the agents a post is out to, and since when: what is said meanwhile goes in one post after it.
    out: BTreeMap<Reader, u64>,
    last_seq: u64,
    /// When what is owed was last looked at ([`Self::clock`]).
    looked_ms: u64,
}

/// Who a post goes to: the project, the machine and the agent.
type Reader = (String, String, String);

fn reader(o: &Owed) -> Reader {
    let n = &o.notice;
    (
        o.project.clone(),
        n.node.as_str().to_string(),
        n.to.as_str().to_string(),
    )
}

/// The words of one post that says all of `owed`.
pub fn post_text(owed: &[Owed]) -> String {
    let lines: Vec<String> = owed
        .iter()
        .map(|o| format!("[flow {}] {}", o.notice.flow, o.notice.text))
        .collect();
    lines.join("\n")
}

fn cause(flow: &Flow, rt: &FlowRuntime) -> Option<Cause> {
    // Between two cards, the tasks or the time its owner allowed used up: it takes no more.
    if rt.task.is_none() {
        let why = match rt.state {
            FlowState::BudgetSpent => "tasks",
            FlowState::Expired => "expired",
            _ => return None,
        };
        return Some((String::new(), 0, why));
    }
    let task = rt.task.clone()?;
    let run = rt.run.as_ref()?;
    match rt.paused_why() {
        "stopped" => None,
        "" if rt.state == FlowState::Enabled
            && matches!(run.phase, Phase::At)
            && matches!(
                flow.steps.get(run.step).map(|s| &s.kind),
                Some(Kind::Give { .. })
            ) =>
        {
            Some((task, run.step, "ungiven"))
        }
        "" => None,
        why => Some((task, run.step, why)),
    }
}

/// The [`Cause`] word of a flow whose every card stands still; its task is then the list of them ([`all_still`]).
const ALL: &str = "all";

/// Whether a flow with cards in hand can take another one at `now_ms`: it has room, and tasks and time of those its owner allowed are left.
fn may_take_more(flow: &Flow, statement: &FlowStatement, runs: &FlowRuns, now_ms: u64) -> bool {
    let allowed = statement.budget.as_ref().map_or(0, |b| b.tasks);
    let tasks = agora_core::flow_run::Budget::resolve(allowed, 0, 0).map_or(0, |b| b.tasks);
    runs.cards() < usize::from(flow.at_once)
        && runs.state() == FlowState::Enabled
        && runs.used().tasks_taken < tasks
        && now_ms < statement.expires_at_ms
}

/// Amendment G decision 6: the cards of a flow that stands still as a whole, though each paused for itself: it has several, all paused, and
/// can take no more.
fn stands_whole(flow: &Flow, statement: &FlowStatement, runs: &FlowRuns, now_ms: u64) -> bool {
    runs.cards() > 1
        && !may_take_more(flow, statement, runs, now_ms)
        && runs
            .rows()
            .iter()
            .all(|rt| !matches!(rt.paused_why(), "" | "stopped"))
}

/// Why a run is paused, in a few words, for the list of a flow's cards.
fn in_short(why: &str) -> &'static str {
    match why {
        "tasks" => "the tasks its owner allowed are used up",
        "steps" => "it has used up the steps its owner allowed",
        "checks" => "the checks for this hour are used up",
        "expired" => "the time its owner allowed is over",
        "lost" => "the result of a check was lost",
        "checkout" => "the machine could not tell which folder a check belongs to",
        "confinement" => "the machine cannot run a check with this agent's restrictions",
        "start" => "a check could not be started",
        "timeout" => "a check ran past its time limit and was ended",
        "inconsistent" => "its state does not fit its steps",
        "untaken" => "the machine of a check did not take the flow",
        "not_allowed" => "its agent's machine no longer lets the flow give it",
        "earlier" => "its agent's machine did not take the work back from Review",
        _ => "the machine or the board refused its next step",
    }
}

/// What the leader is told: why, and what goes on from there. The leader is an agent, so the words are fixed English, as every text a
/// flow sends to agents is.
fn text(cause: &Cause) -> String {
    let (task, _, why) = cause;
    if *why == ALL {
        return format!(
            "The flow stands still: every task it has in hand has paused, and it takes no more until one of them goes on. The person returns \
             a task that waits in Review, stops the flow for one task, or starts the flow again, which lets them all go on. {task}"
        );
    }
    if task.is_empty() && *why == "expired" {
        return "The time the owner allowed the flow is over, and it takes no more tasks. It goes on when the person who started it starts \
                it again."
            .to_string();
    }
    if task.is_empty() {
        return "The flow has done all the tasks its owner allowed and takes no more. It goes on when the person who started it starts it \
                again."
            .to_string();
    }
    let because = match *why {
        "ungiven" => {
            return format!(
                "The flow has waited ten minutes to give a task, and no agent it may give it to is free or running. It goes on by itself \
                 when one is: {task}"
            )
        }
        "checks" => {
            return format!(
                "The flow has paused at a task, because it has used up its checks for this hour. It goes on when the person who started it \
                 starts it again, but only once an hour has passed since those checks; before that it pauses again: {task}"
            )
        }
        // t-15843: a card handed on to an agent on another machine is refused there each time the flow asks.
        "checkout" => {
            return format!(
                "The flow has paused at a task, because the machine could not tell which folder a check belongs to. If the task was handed \
                 on to another agent, starting the flow again does not help by itself: the person first accepts or returns the task in \
                 Review and then starts the flow again, or stops the flow for this task and then moves the task to To do. Otherwise it \
                 goes on when the person who started it starts it again: {task}"
            )
        }
        "earlier" => {
            return format!(
                "The flow has paused at a task that waits in Review: its check or its review failed, but its agent's machine did not take \
                 the work back from there. It may run an earlier version of {name}. The person updates {name} on that machine, or returns \
                 the task themselves. Then the person who started the flow starts it again: {task}",
                name = agora_core::brand::NAME
            )
        }
        "tasks" => "it has used up the tasks its owner allowed",
        "steps" => "this task has used up the steps its owner allowed",
        "expired" => "the time its owner allowed is over",
        "lost" => "the result of a check was lost",
        "confinement" => "the machine cannot run a check with this agent's restrictions",
        "start" => "a check could not be started",
        "timeout" => "a check ran past its time limit and was ended",
        "inconsistent" => "its state does not fit its steps",
        "untaken" => {
            "the machine of a check did not take the flow as it was started; it may not trust the device the flow was started on"
        }
        "not_allowed" => {
            "the machine of its agent no longer lets the flow give the task there; its settings may not allow flows now"
        }
        _ => "the machine or the board refused its next step",
    };
    format!(
        "The flow has paused at a task, because {because}. It goes on when the person who started it starts it again: {task}"
    )
}

impl Standing {
    /// [`Self::due`] for a flow with all its cards: what to tell and the card it is about, `None` for the one notice about them all when the
    /// flow stands still as a whole ([`stands_whole`]). Each is confirmed with [`Self::told`].
    pub fn due_of(
        &mut self,
        project: &str,
        flow: &Flow,
        statement: &FlowStatement,
        runs: &FlowRuns,
        now_ms: u64,
        left: impl Fn(&str, &str) -> bool,
    ) -> Vec<(Option<String>, String)> {
        let sha256 = runs.sha256();
        let whole = key(project, sha256, None);
        if !stands_whole(flow, statement, runs, now_ms) {
            if runs.cards() > 0 {
                self.seen.remove(&whole);
            }
            let rows = runs.rows().into_iter();
            return rows
                .filter_map(|mut rt| {
                    // rows() returns private copies. Like every ungiven card the clock
                    // starts on first sight, clears on a claim and restarts after a restart.
                    if let Some(step) = rt.review_give(flow, &left) {
                        if let Some(run) = &mut rt.run {
                            run.step = step;
                            run.phase = Phase::At;
                        }
                    }
                    let text = self.due(project, sha256, flow, statement, &rt, now_ms)?;
                    Some((rt.task, text))
                })
                .collect();
        }
        let names: Vec<Cause> = runs
            .rows()
            .iter()
            .filter_map(|rt| cause(flow, rt))
            .collect();
        let list: Vec<String> = names
            .iter()
            .map(|(task, _, why)| format!("{task}: {}", in_short(why)))
            .collect();
        let cause = (list.join("; "), 0, ALL);
        let seen = self.told_now(whole, cause.clone(), statement, now_ms);
        seen.names = names;
        let due = seen.is_due(now_ms);
        due.then(|| (None, text(&cause))).into_iter().collect()
    }

    /// What is kept of `key`, begun anew when it stands still for another cause or under another enable.
    fn told_now(
        &mut self,
        key: Key,
        cause: Cause,
        statement: &FlowStatement,
        now_ms: u64,
    ) -> &mut Seen {
        let fresh = || Seen {
            cause: cause.clone(),
            enable: statement.nonce.clone(),
            since_ms: now_ms,
            told: false,
            names: Vec::new(),
            again_ms: 0,
        };
        let seen = self.seen.entry(key).or_insert_with(fresh);
        if seen.cause != cause || seen.enable != statement.nonce {
            *seen = fresh();
        }
        seen
    }

    /// The text to tell the leader about `project`'s flow `sha256` now, if it stands still for a cause not told yet. The caller sends it
    /// and says so with [`Self::told`]; one not sent is due again after a while.
    pub fn due(
        &mut self,
        project: &str,
        sha256: [u8; 32],
        flow: &Flow,
        statement: &FlowStatement,
        rt: &FlowRuntime,
        now_ms: u64,
    ) -> Option<String> {
        let key = key(project, sha256, rt.task.as_deref());
        let Some(cause) = cause(flow, rt) else {
            self.seen.remove(&key);
            return None;
        };
        let seen = self.told_now(key, cause.clone(), statement, now_ms);
        seen.is_due(now_ms).then(|| text(&cause))
    }

    /// What [`Self::due`] gave for this run, or [`Self::due_of`] for all of the flow (no `card`), was sent (or there is no leader to send it
    /// to).
    pub fn told(&mut self, project: &str, sha256: [u8; 32], card: Option<&str>) {
        let Some(seen) = self.seen.get_mut(&key(project, sha256, card)) else {
            return;
        };
        seen.told = true;
        // Each card it named is told of with it: when one of them goes on, the others are not said again one by one.
        let (enable, since_ms) = (seen.enable.clone(), seen.since_ms);
        for cause in std::mem::take(&mut seen.names) {
            let key = key(project, sha256, Some(&cause.0));
            let told = Seen {
                cause,
                enable: enable.clone(),
                since_ms,
                told: true,
                names: Vec::new(),
                again_ms: 0,
            };
            self.seen.insert(key, told);
        }
    }

    /// The machine slept or its clock was set ([`Awake::parted`]): a card nobody takes waits its ten minutes awake.
    pub fn slept(&mut self, parted_ms: i64) {
        for seen in self.seen.values_mut() {
            seen.since_ms = seen.since_ms.saturating_add_signed(parted_ms);
        }
    }

    /// This flow is enabled and waits for its next card, so the flow alone stands still for nothing.
    pub fn clear(&mut self, project: &str, sha256: [u8; 32]) {
        let key = key(project, sha256, None);
        self.seen.remove(&key);
    }

    /// Keeps only the cards of the flows in force that are still in hand (`""` for a flow alone).
    pub fn retain_flows(&mut self, mut in_force: impl FnMut(&str, &[u8; 32], &str) -> bool) {
        self.seen
            .retain(|(project, sha256, card), _| in_force(project, sha256, card));
    }

    /// A clock set back moves the times of what is owed and of the posts that are out back with it, so that nothing waits longer.
    fn clock(&mut self, now_ms: u64) {
        let back = std::mem::replace(&mut self.looked_ms, now_ms).saturating_sub(now_ms);
        if back == 0 {
            return;
        }
        for owed in &mut self.owed {
            owed.until_ms = owed.until_ms.saturating_sub(back);
            owed.again_ms = owed.again_ms.saturating_sub(back);
        }
        for since in self.out.values_mut() {
            *since = since.saturating_sub(back);
        }
    }

    /// Keeps a notice that reached nobody.
    pub fn owe(&mut self, notice: Notice, now_ms: u64) {
        self.owe_after(Owed::new(notice, now_ms), now_ms, RETRY_MS);
    }

    /// Keeps `owed` for the time it has left, to be sent again `wait_ms` from now at the soonest.
    pub fn owe_after(&mut self, mut owed: Owed, now_ms: u64, wait_ms: u64) {
        self.clock(now_ms);
        // One taken before the clock was set back lives no longer for it.
        owed.until_ms = owed.until_ms.min(now_ms.saturating_add(OWED_MS));
        if owed.seq == 0 {
            self.last_seq += 1;
            owed.seq = self.last_seq;
        }
        if self.owed.len() == MAX_OWED {
            self.owed.remove(0);
        }
        owed.again_ms = now_ms.saturating_add(wait_ms);
        // One that comes back from its machine stands before those said since.
        let at = self.owed.partition_point(|o| o.seq < owed.seq);
        self.owed.insert(at, owed);
    }

    /// t-15842: takes out what may be sent now, oldest first: all that waits for an agent once one word for it is due, so that a new word
    /// takes the older ones along and never overtakes them. What it says of a flow that stands still no more is dropped (t-16565).
    /// [`Self::posts`] makes the posts of it.
    pub fn take_owed(&mut self, now_ms: u64) -> Vec<Owed> {
        self.clock(now_ms);
        let seen = &self.seen;
        self.owed.retain(|o| {
            now_ms < o.until_ms
                && o.stands.is_none_or(|sha256| {
                    seen.get(&key(&o.project, sha256, o.notice.task.as_deref()))
                        .is_some_and(|s| text(&s.cause) == o.notice.text)
                })
        });
        let due: std::collections::BTreeSet<Reader> = self
            .owed
            .iter()
            .filter(|o| now_ms >= o.again_ms)
            .map(reader)
            .collect();
        let (now, later) = std::mem::take(&mut self.owed)
            .into_iter()
            .partition(|o| due.contains(&reader(o)));
        self.owed = later;
        now
    }

    /// t-16565: the posts that say `taken`, at most one for each agent, each with the notices it says, oldest first. Of several about one
    /// task by the flow itself the newest is said alone. An agent whose last post is not answered yet ([`Self::answered`]) gets the next
    /// one after it, and what one post has no room for waits too.
    pub fn posts(&mut self, taken: Vec<Owed>, now_ms: u64) -> Vec<Vec<Owed>> {
        self.clock(now_ms);
        self.out
            .retain(|_, since| now_ms.saturating_sub(*since) < OUT_MS);
        let mut by: BTreeMap<Reader, Vec<Owed>> = BTreeMap::new();
        for owed in taken {
            by.entry(reader(&owed)).or_default().push(owed);
        }
        let mut posts = Vec::new();
        for (to, all) in by {
            // Nothing goes to it now, so nothing takes another's place yet: the newer word may be no longer true when its turn comes.
            if self.out.contains_key(&to) {
                for owed in all {
                    self.owe_after(owed, now_ms, 0);
                }
                continue;
            }
            let mut newest: BTreeMap<(String, String, bool), usize> = BTreeMap::new();
            let mut left: Vec<Owed> = Vec::new();
            for o in all.into_iter().rev() {
                if let Some(task) = &o.notice.task {
                    let key = (o.notice.flow.clone(), task.clone(), o.to_leader);
                    if let Some(&idx) = newest.get(&key) {
                        if let Some(old_id) = o.id {
                            left[idx].superseded_ids.push(old_id);
                        }
                        left[idx].superseded_ids.extend(o.superseded_ids);
                        continue;
                    }
                    newest.insert(key, left.len());
                }
                left.push(o);
            }
            left.reverse();
            let mut room = MAX_POST;
            let fit = left
                .iter()
                .take_while(|o| {
                    let long = o.notice.flow.len() + o.notice.text.len() + 16;
                    let fits = long <= room;
                    room = room.saturating_sub(long);
                    fits
                })
                .count()
                .max(1);
            let rest = left.split_off(fit.min(left.len()));
            self.out.insert(to, now_ms);
            posts.push(std::mem::replace(&mut left, rest));
            for owed in left {
                self.owe_after(owed, now_ms, 0);
            }
        }
        posts
    }

    /// The post that said `owed` was answered, was given up, or never left: the agent's next one may go.
    pub fn answered(&mut self, owed: &[Owed]) {
        if let Some(first) = owed.first() {
            self.out.remove(&reader(first));
        }
    }

    /// Sends what is owed with `send`, which says whether it went; what did not is tried again until its time is over.
    pub fn pay(&mut self, now_ms: u64, mut send: impl FnMut(&Notice) -> bool) {
        self.clock(now_ms);
        self.owed.retain_mut(|o| {
            if now_ms >= o.until_ms {
                return false;
            }
            if now_ms < o.again_ms {
                return true;
            }
            o.again_ms = now_ms.saturating_add(RETRY_MS);
            !send(&o.notice)
        });
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use agora_core::flow_run::{Budget, FlowUse, Pause, Runner};
    use agora_core::{AgentId, NodeId};

    const P: &str = "p";
    const SHA: [u8; 32] = [3; 32];

    fn standing_at_a_give() -> (Flow, FlowRuntime) {
        let flow = agora_core::flow::parse(
            b"format = 1\nname = \"f\"\nslots = [\"d\"]\n[[steps]]\nid = \"take\"\nkind = \"take\"\nnext = \"give\"\n[[steps]]\nid = \"give\"\nkind = \"give\"\nslot = \"d\"\nnext = \"take\"\n",
        )
        .unwrap();
        let run = Runner {
            flow: &flow,
            budget: Budget::resolve(0, 0, 0).unwrap(),
            expires_at_ms: u64::MAX,
            sends_reported_back: false,
            takes_report_back: false,
        }
        .start(&mut FlowUse::default());
        let mut rt = FlowRuntime::enabled(SHA);
        rt.task = Some("t-1".into());
        rt.run = Some(run);
        (flow, rt)
    }

    /// The owner's statement of the `n`th enable.
    fn by(n: u8) -> FlowStatement {
        FlowStatement {
            nonce: n.to_string(),
            expires_at_ms: u64::MAX,
            ..Default::default()
        }
    }

    #[test]
    fn a_sleep_and_a_clock_that_was_set_are_told_from_time_that_passed() {
        let s = std::time::Duration::from_secs;
        let mut a = Awake::default();
        assert_eq!(a.parted(1_000_000, s(10)), None, "the first pass");
        assert_eq!(a.parted(1_001_000, s(11)), None);
        assert_eq!(a.parted(1_005_000, s(12)), None, "a late pass is no sleep");
        assert_eq!(
            a.parted(8_206_000, s(13)),
            Some(7_200_000),
            "two hours asleep"
        );
        assert_eq!(a.parted(8_207_000, s(14)), None, "counted once");
        assert_eq!(
            a.parted(4_608_000, s(15)),
            Some(-3_600_000),
            "set back an hour"
        );
    }

    /// t-15829: the time a machine without the flow is asked for starts again for another card, another start, a link that was away and a
    /// clock set back.
    #[test]
    fn a_machine_without_the_flow_is_asked_for_a_while() {
        let (_, mut rt) = standing_at_a_give();
        let mut u = Untaken::default();
        let mut now = 1_000_000;
        let mut long = |u: &mut Untaken, rt: &FlowRuntime, enable: u8| {
            let mut waits = Vec::new();
            while let Some(ms) = u.again(P, &by(enable), rt, now) {
                waits.push(ms);
                now += ms;
            }
            waits
        };
        let first = long(&mut u, &rt, 1);
        assert_eq!(first[..6], [1_000, 2_000, 4_000, 8_000, 16_000, 30_000]);
        assert!((TAKES_MS..TAKES_MS + TAKES_MAX_MS).contains(&first.iter().sum()));
        assert_eq!(long(&mut u, &rt, 1), [0; 0], "asked long enough");
        assert_eq!(long(&mut u, &rt, 2), first, "started again");
        rt.task = Some("t-2".into());
        assert_eq!(long(&mut u, &rt, 2), first, "another card");
        let mut at = |ms| u.again(P, &by(2), &rt, ms);
        assert_eq!(at(9_000_000), Some(1_000), "away for long");
        assert_eq!(at(9_001_000), Some(2_000));
        assert_eq!(at(5_000), Some(1_000), "a clock set back");
        u.clear(P, SHA, rt.task.as_deref());
        assert_eq!(u.again(P, &by(2), &rt, 6_000), Some(1_000));
    }

    #[test]
    fn a_review_left_without_a_word_waits_longer_each_time_for_the_same_agent() {
        use agora_core::flow_run::EdgeKey;
        let (_, mut rt) = standing_at_a_give();
        let mut s = Spaced::default();
        assert!(!s.holds(P, SHA, &rt, 1_000), "never left");
        let mut now = 10_000;
        for (times, long) in [(1, 5_000), (2, 10_000), (3, 20_000)] {
            let run = rt.run.as_mut().unwrap();
            run.step = 1;
            run.loops.insert((1, EdgeKey::GivenBack), times);
            assert!(s.holds(P, SHA, &rt, now));
            assert!(s.holds(P, SHA, &rt, now + long - 1));
            assert!(!s.holds(P, SHA, &rt, now + long));
            assert!(!s.holds(P, SHA, &rt, now - 1), "the clock was set back");
            now += 100_000;
        }
    }

    #[test]
    fn a_pause_is_told_once_for_each_cause_and_never_the_owners_own_stop() {
        let (flow, mut rt) = standing_at_a_give();
        let mut s = Standing::default();
        for (n, why) in [
            Pause::StepsSpent,
            Pause::ChecksSpent,
            Pause::CheckLost,
            Pause::Refused,
            Pause::Inconsistent,
        ]
        .into_iter()
        .enumerate()
        {
            let now = 1_000_000 * (n as u64 + 1);
            rt.run.as_mut().unwrap().paused = Some(why);
            let text = s.due(P, SHA, &flow, &by(1), &rt, now).unwrap();
            assert!(text.ends_with(": t-1"), "{text}");
            assert_eq!(
                s.due(P, SHA, &flow, &by(1), &rt, now + 1),
                None,
                "not in every pass"
            );
            assert!(
                s.due(P, SHA, &flow, &by(1), &rt, now + RETRY_MS).is_some(),
                "not sent: tried again"
            );
            s.told(P, SHA, rt.task.as_deref());
            assert_eq!(
                s.due(P, SHA, &flow, &by(1), &rt, now + 100_000),
                None,
                "{why:?}"
            );
        }
        let mut done = FlowRuntime::enabled(SHA);
        assert_eq!(
            s.due(P, SHA, &flow, &by(1), &done, 8_000_000),
            None,
            "it waits for a card"
        );
        done.move_to(FlowState::BudgetSpent);
        assert!(s.due(P, SHA, &flow, &by(1), &done, 8_000_001).is_some());
        rt.move_to(FlowState::Stopped);
        assert_eq!(s.due(P, SHA, &flow, &by(1), &rt, 9_000_000), None);
    }

    /// Amendment G: two cards of one flow that stand still are told one by one, and neither starts the other's telling again.
    #[test]
    fn two_cards_of_a_flow_stand_still_each_for_itself() {
        let (flow, mut one) = standing_at_a_give();
        one.run.as_mut().unwrap().paused = Some(Pause::Refused);
        let mut two = one.clone();
        two.task = Some("t-2".into());
        let mut s = Standing::default();
        for (rt, card) in [(&one, "t-1"), (&two, "t-2")] {
            let text = s.due(P, SHA, &flow, &by(1), rt, 1000).unwrap();
            assert!(text.ends_with(card), "{text}");
            s.told(P, SHA, Some(card));
        }
        for rt in [&one, &two, &one] {
            assert_eq!(s.due(P, SHA, &flow, &by(1), rt, 900_000), None);
        }
        // The first ended: its card is told anew should it stand still in a later run.
        s.retain_flows(|_, _, card| card == "t-2");
        assert!(s.due(P, SHA, &flow, &by(1), &one, 900_000).is_some());
        assert_eq!(s.due(P, SHA, &flow, &by(1), &two, 900_000), None);
    }

    /// Amendment G decision 6: when the last card that went on pauses too, one notice names each card and why, and no card is told of again
    /// by itself, also after one of them went on. A flow that may still take another card has not stopped as a whole.
    #[test]
    fn a_flow_whose_every_card_paused_is_told_of_once_with_each_card() {
        let (mut flow, mut one) = standing_at_a_give();
        flow.at_once = 2;
        let mut two = one.clone();
        two.task = Some("t-2".into());
        let mut s = Standing::default();
        let due = |s: &mut Standing, flow: &Flow, rows: [&FlowRuntime; 2], now_ms| {
            let runs = FlowRuns::of_cards(rows[0].clone(), &[rows[1].clone()]).unwrap();
            s.due_of(P, flow, &by(1), &runs, now_ms, |_, _| false)
        };

        one.run.as_mut().unwrap().paused = Some(Pause::StepsSpent);
        let told = due(&mut s, &flow, [&one, &two], 1000);
        assert_eq!(told.len(), 1, "{told:?}");
        assert_eq!(told[0].0.as_deref(), Some("t-1"));
        s.told(P, SHA, Some("t-1"));

        two.run.as_mut().unwrap().paused = Some(Pause::Refused);
        let mut wider = flow.clone();
        wider.at_once = 3;
        let apart = due(&mut Standing::default(), &wider, [&one, &two], 2000);
        assert_eq!(apart.len(), 2, "room for a third card: {apart:?}");

        let told = due(&mut s, &flow, [&one, &two], 2000);
        let [(None, text)] = told.as_slice() else {
            panic!("one notice about all: {told:?}");
        };
        assert!(text.contains("t-1: it has used up the steps"), "{text}");
        assert!(text.contains("t-2: the machine or the board"), "{text}");
        s.told(P, SHA, None);
        assert_eq!(due(&mut s, &flow, [&one, &two], 900_000), []);

        let mut on = one.clone();
        on.run.as_mut().unwrap().paused = None;
        assert_eq!(
            due(&mut s, &flow, [&on, &two], 900_001),
            [],
            "t-2 was named"
        );
        // It pauses again: the flow stands still anew.
        assert_eq!(due(&mut s, &flow, [&one, &two], 900_002).len(), 1);
    }

    /// Two of three cards in hand, both paused, and the owner's tasks used up: no third one comes, so the flow stands still as a whole.
    #[test]
    fn a_flow_with_room_and_no_tasks_left_stands_still_as_a_whole() {
        let (mut flow, mut one) = standing_at_a_give();
        flow.at_once = 3;
        one.run.as_mut().unwrap().paused = Some(Pause::Refused);
        one.used.tasks_taken = 2;
        let mut two = one.clone();
        two.task = Some("t-2".into());
        let runs = FlowRuns::of_cards(one, &[two]).unwrap();
        let mut by = by(1);
        by.budget = Some(agora_protocol::v1::FlowBudget {
            tasks: 2,
            ..Default::default()
        });
        let told = Standing::default().due_of(P, &flow, &by, &runs, 1000, |_, _| false);
        assert!(matches!(told.as_slice(), [(None, _)]), "{told:?}");
        // A task left, and its time over.
        by.budget = None;
        by.expires_at_ms = 1000;
        let told = Standing::default().due_of(P, &flow, &by, &runs, 1000, |_, _| false);
        assert!(matches!(told.as_slice(), [(None, _)]), "{told:?}");
        // Neither: a third card may still come, so each is told of for itself.
        let told = Standing::default().due_of(P, &flow, &by, &runs, 999, |_, _| false);
        assert_eq!(told.len(), 2, "{told:?}");
    }

    /// The checks of the last hour still count when the owner enables the flow again at once: it pauses again, and that is told again.
    #[test]
    fn a_flow_enabled_again_that_pauses_again_at_once_is_told_again() {
        let (flow, mut rt) = standing_at_a_give();
        let mut s = Standing::default();
        rt.run.as_mut().unwrap().paused = Some(Pause::ChecksSpent);
        let text = s.due(P, SHA, &flow, &by(1), &rt, 1000).unwrap();
        assert!(text.contains("only once an hour has passed"), "{text}");
        s.told(P, SHA, rt.task.as_deref());
        assert_eq!(s.due(P, SHA, &flow, &by(1), &rt, 900_000), None);
        assert!(s.due(P, SHA, &flow, &by(2), &rt, 900_001).is_some());
    }

    /// A flow whose time ends between two cards says so, once.
    #[test]
    fn a_flow_that_ends_with_no_card_in_hand_is_told_once() {
        let (flow, _) = standing_at_a_give();
        let mut rt = FlowRuntime::enabled(SHA);
        let mut s = Standing::default();
        assert_eq!(s.due(P, SHA, &flow, &by(1), &rt, 1000), None);
        rt.move_to(FlowState::Expired);
        let text = s.due(P, SHA, &flow, &by(1), &rt, 2000).unwrap();
        assert!(text.starts_with("The time the owner allowed"), "{text}");
        s.told(P, SHA, rt.task.as_deref());
        assert_eq!(s.due(P, SHA, &flow, &by(1), &rt, 900_000), None);
        rt.move_to(FlowState::Stopped);
        assert_eq!(s.due(P, SHA, &flow, &by(1), &rt, 900_001), None);
    }

    #[test]
    fn a_night_asleep_is_not_ten_minutes_waited() {
        let (flow, rt) = standing_at_a_give();
        let mut s = Standing::default();
        assert_eq!(s.due(P, SHA, &flow, &by(1), &rt, 1000), None);
        let night = 8 * 60 * 60 * 1000;
        s.slept(night as i64);
        assert_eq!(s.due(P, SHA, &flow, &by(1), &rt, 1000 + night), None);
        let waited = 1000 + night + UNGIVEN_MS;
        assert!(s.due(P, SHA, &flow, &by(1), &rt, waited).is_some());
    }

    #[test]
    fn the_time_a_reviewers_machine_is_away_is_counted_for_each_review_on_its_own() {
        let mut a = Away::default();
        assert_eq!(a.count(P, SHA, ("t-1", "t-2"), true, 1000), 0);
        assert_eq!(a.count(P, SHA, ("t-1", "t-2"), false, 3000), 2000);
        assert_eq!(a.count(P, SHA, ("t-1", "t-2"), true, 9000), 2000);
        assert_eq!(a.count(P, SHA, ("t-1", "t-2"), false, 9500), 2500);
        // A clock set back counts nothing; the next review starts from none.
        assert_eq!(a.count(P, SHA, ("t-1", "t-2"), false, 100), 2500);
        assert_eq!(a.count(P, SHA, ("t-1", "t-3"), false, 9900), 0);
        // Amendment G: another card's review of the same flow counts for itself.
        assert_eq!(a.count(P, SHA, ("t-7", "t-8"), false, 9900), 0);
        assert_eq!(a.count(P, SHA, ("t-1", "t-3"), false, 10_000), 100);
        a.retain_flows(|_, _, _| false);
        assert_eq!(a.count(P, SHA, ("t-1", "t-3"), false, 99_000), 0);
    }

    #[test]
    fn a_card_nobody_takes_is_told_after_ten_minutes_and_again_only_after_it_went_on() {
        let (flow, mut rt) = standing_at_a_give();
        let mut s = Standing::default();
        assert_eq!(s.due(P, SHA, &flow, &by(1), &rt, 1000), None);
        assert_eq!(s.due(P, SHA, &flow, &by(1), &rt, 999 + UNGIVEN_MS), None);
        assert!(s
            .due(P, SHA, &flow, &by(1), &rt, 1000 + UNGIVEN_MS)
            .is_some());
        s.told(P, SHA, rt.task.as_deref());
        assert_eq!(s.due(P, SHA, &flow, &by(1), &rt, 9 * UNGIVEN_MS), None);
        // Given, then the next card waits: its own ten minutes.
        rt.task = Some("t-2".into());
        assert_eq!(s.due(P, SHA, &flow, &by(1), &rt, 9 * UNGIVEN_MS), None);
        assert!(s.due(P, SHA, &flow, &by(1), &rt, 10 * UNGIVEN_MS).is_some());
    }

    #[test]
    fn a_notice_that_reached_nobody_is_sent_once_when_its_agent_is_back_and_not_kept_for_ever() {
        let notice = Notice {
            to: AgentId::new("lead"),
            node: NodeId::new("n"),
            flow: "f".into(),
            task: None,
            text: "t".into(),
        };
        let mut s = Standing::default();
        s.owe(notice.clone(), 0);
        let mut sent = Vec::new();
        s.pay(1, |_| panic!("too soon"));
        s.pay(RETRY_MS, |_| false);
        s.pay(2 * RETRY_MS, |n| {
            sent.push(n.clone());
            true
        });
        s.pay(3 * RETRY_MS, |_| panic!("once"));
        assert_eq!(sent, std::slice::from_ref(&notice));
        s.owe(notice, 0);
        s.pay(OWED_MS, |_| panic!("its time is over"));
        assert!(s.owed.is_empty());
    }

    /// A clock set back an hour: what is tried again after ten seconds is not tried an hour later, and an agent whose last post is still
    /// out does not wait an hour longer for the next one.
    #[test]
    fn a_clock_set_back_does_not_put_off_what_is_tried_again() {
        const HOUR: u64 = 60 * 60 * 1000;
        let (then, now) = (5 * HOUR, 4 * HOUR);
        let notice = |text: &str| Notice {
            to: AgentId::new("lead"),
            node: NodeId::new("n"),
            flow: "f".into(),
            task: None,
            text: text.into(),
        };
        let (flow, mut rt) = standing_at_a_give();
        rt.run.as_mut().unwrap().paused = Some(Pause::StepsSpent);
        let mut s = Standing::default();
        let mut due = |now| s.due(P, SHA, &flow, &by(1), &rt, now).is_some();
        assert!(due(then), "told, but the leader could not be reached");
        assert!(!due(now));
        assert!(due(now + RETRY_MS), "the leader is told again");

        let mut s = Standing::default();
        s.owe(notice("paid"), then);
        s.pay(now, |_| panic!("not at once"));
        let mut sent = 0;
        s.pay(now + RETRY_MS, |_| {
            sent += 1;
            false
        });
        assert_eq!(sent, 1, "a notice a machine keeps");
        s.pay(now + OWED_MS, |_| panic!("its hour is over"));

        let mut s = Standing::default();
        s.owe(notice("owed"), then);
        assert!(s.take_owed(now).is_empty());
        assert_eq!(s.take_owed(now + RETRY_MS).len(), 1, "one the hub keeps");

        let mut s = Standing::default();
        assert_eq!(s.posts(vec![Owed::new(notice("one"), then)], then).len(), 1);
        assert!(s.posts(vec![Owed::new(notice("two"), now)], now).is_empty());
        let kept = s.take_owed(now + OUT_MS);
        assert_eq!(s.posts(kept, now + OUT_MS).len(), 1, "the next post");

        // One that was taken, not sent, and given back after the clock was set back.
        let mut s = Standing::default();
        s.owe_after(Owed::new(notice("in hand"), then), now, 0);
        assert!(s.take_owed(now + OWED_MS).is_empty(), "its hour is over");

        // A longer wait asked for stays as long as it was.
        let mut s = Standing::default();
        s.owe_after(Owed::new(notice("later"), then), then, 6 * RETRY_MS);
        for at in 0..6 {
            assert!(s.take_owed(now + at * RETRY_MS).is_empty(), "{at}");
        }
        assert_eq!(s.take_owed(now + 6 * RETRY_MS).len(), 1);
    }

    #[test]
    fn a_word_is_not_lost_with_the_one_that_took_its_place() {
        let of = |text: &str, stands| {
            let mut o = Owed::new(
                Notice {
                    to: AgentId::new("lead"),
                    node: NodeId::new("n"),
                    flow: "f".into(),
                    task: Some("t-1".into()),
                    text: text.into(),
                },
                0,
            );
            o.stands = stands;
            o
        };
        let mut s = Standing::default();
        // A post to the leader is out.
        s.owe_after(of("first", None), 0, 0);
        let taken = s.take_owed(0);
        let first = s.posts(taken, 0);
        assert_eq!(first.len(), 1);
        // Meanwhile: the card was handed on, then the flow stood still, then it went on.
        s.owe_after(of("handed on", None), 1, 0);
        let cause: Cause = ("t-1".into(), Default::default(), "blocked");
        let stands = text(&cause);
        s.seen.insert(
            key("", [1; 32], Some("t-1")),
            Seen {
                cause,
                enable: String::new(),
                since_ms: 0,
                told: true,
                names: Vec::new(),
                again_ms: 0,
            },
        );
        s.owe_after(of(&stands, Some([1; 32])), 2, 0);
        let taken = s.take_owed(3);
        assert!(s.posts(taken, 3).is_empty());
        s.seen.clear();
        s.answered(&first[0]);
        let taken = s.take_owed(4);
        let said = s.posts(taken, 4);
        assert_eq!(said.len(), 1, "what happened to the card is still said");
        assert_eq!(said[0][0].notice.text, "handed on");
    }

    #[test]
    fn posts_coalesces_aba_with_ids_and_keeps_to_leader_and_task_none_distinct() {
        let mk = |id: u64, task: Option<&str>, to_leader: bool, text: &str| {
            let mut o = Owed::new(
                Notice {
                    to: AgentId::new("a"),
                    node: NodeId::new("n1"),
                    flow: "f".into(),
                    task: task.map(str::to_string),
                    text: text.into(),
                },
                id,
            );
            o.project = "p".into();
            o.to_leader = to_leader;
            o.id = Some(id);
            o
        };
        let mut s = Standing::default();
        // Direct row (to_leader = false) + ABA leader rows (to_leader = true) for same flow/task/reader.
        let taken = vec![
            mk(1, Some("t-1"), false, "direct"),
            mk(2, Some("t-1"), true, "A"),
            mk(3, Some("t-1"), true, "B"),
            mk(4, Some("t-1"), true, "A"),
            mk(5, None, true, "same"),
            mk(6, None, true, "same"),
        ];
        let posts = s.posts(taken, 10);
        assert_eq!(posts.len(), 1);
        let sent = &posts[0];
        let Some(direct) = sent.iter().find(|o| o.id == Some(1)) else {
            panic!("direct kept");
        };
        assert!(direct.superseded_ids.is_empty());
        let Some(leader) = sent.iter().find(|o| o.id == Some(4)) else {
            panic!("newest A kept");
        };
        assert_eq!(leader.superseded_ids, vec![3, 2]);
        assert!(sent.iter().any(|o| o.id == Some(5)));
        assert!(sent.iter().any(|o| o.id == Some(6)));
    }

    mod notices;
}
