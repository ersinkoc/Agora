//! ADR-0169 Amendment G (t-15782): what a board keeps of one flow, its shared part and a run for each card it has in hand.
//!
//! [`FlowRuntime`] is the runtime of ONE card, as the runner decides on it: the card's own run beside the flow's shared part. A board keeps
//! [`FlowRuns`], hands out one card's runtime at a time ([`FlowRuns::lane`], [`FlowRuns::rows`]) and takes a step back only through
//! [`FlowRuns::step`], which finds the card by its id and puts the shared part in as a difference. So no caller holds the list, and none can
//! store it in another order, without a card, or with another card's use of the budget written over.
//!
//! With several cards in hand (`at_once` in the owner's signed file, build step c):
//! - [`FlowState`] is the flow's. The look for a next card moves it only when no card is in hand (`flow_drive::decide`), so one that finds
//!   the tasks used up never stops the cards still in work.
//! - A give or a check on its way is compared with the run it left from by [`FlowRuns::stands`], never with the whole runtime: another
//!   card's step changes the shared part meanwhile.

use agora_core::flow_run::{FlowUse, RunState};
use agora_protocol::v1::FlowState;

use crate::flow_drive::{CheckRefusal, FlowRuntime, StoppedRun, MAX_STOPPED};

/// The most cards a flow may have in hand, whatever the owner's file says (Amendment G decision 1), and the most a store may name.
pub const MAX_AT_ONCE: usize = agora_core::flow::MAX_AT_ONCE as usize;

/// One card of a flow and what its run has now.
#[derive(Debug, Clone, PartialEq, Eq)]
struct CardRun {
    task: String,
    /// With its own pause in it ([`RunState::paused`]).
    run: Option<RunState>,
    given_agent: Option<String>,
    review_task: Option<String>,
    refused_why: Option<CheckRefusal>,
}

impl CardRun {
    /// The card part of `rt`; `None` when it has no card.
    fn of(rt: &FlowRuntime) -> Option<Self> {
        Some(Self {
            task: rt.task.clone()?,
            run: rt.run.clone(),
            given_agent: rt.given_agent.clone(),
            review_task: rt.review_task.clone(),
            refused_why: rt.refused_why,
        })
    }
}

impl FlowRuntime {
    /// Whether `other` is this very run at the very same place, in a flow of the same state. What the flow used and which cards it passes over
    /// are not compared: another card's step changes them.
    pub fn same_run(&self, other: &Self) -> bool {
        self.sha256 == other.sha256
            && self.state == other.state
            && CardRun::of(self) == CardRun::of(other)
    }
}

/// A flow in force and the cards it has in hand, oldest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowRuns {
    sha256: [u8; 32],
    state: FlowState,
    used: FlowUse,
    stopped: Vec<String>,
    cards: Vec<CardRun>,
}

/// Why [`FlowRuns::step`] did not take a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotTaken {
    /// The card's run, or the flow, is no longer what the step was decided from.
    Moved,
    /// The flow has as many cards in hand as it may.
    Full,
}

impl FlowRuns {
    /// A flow just enabled: nothing used, no card in hand.
    pub fn enabled(sha256: [u8; 32]) -> Self {
        Self::from(FlowRuntime::enabled(sha256))
    }

    /// A flow read back from a store: `oldest`, its runtime with its oldest card, and one for each of its `others`, in their order. `None` for
    /// one no flow could have had: more cards than [`MAX_AT_ONCE`], others with no oldest, or a card in two runs.
    pub fn of_cards(oldest: FlowRuntime, others: &[FlowRuntime]) -> Option<Self> {
        let mut runs = Self::from(oldest);
        for rt in others {
            let card = CardRun::of(rt)?;
            let twice = |id: &String| runs.position(id).is_some();
            if runs.cards.is_empty()
                || runs.cards.len() == MAX_AT_ONCE
                || twice(&card.task)
                || card.review_task.as_ref().is_some_and(twice)
            {
                return None;
            }
            runs.cards.push(card);
        }
        Some(runs)
    }

    pub fn sha256(&self) -> [u8; 32] {
        self.sha256
    }

    pub fn state(&self) -> FlowState {
        self.state
    }

    pub fn used(&self) -> &FlowUse {
        &self.used
    }

    /// How many cards the flow has in hand.
    pub fn cards(&self) -> usize {
        self.cards.len()
    }

    /// The flow with no card: what a `take` is decided from.
    pub fn free_lane(&self) -> FlowRuntime {
        FlowRuntime {
            state: self.state,
            used: self.used.clone(),
            stopped: self.stopped.clone(),
            ..FlowRuntime::enabled(self.sha256)
        }
    }

    fn lane_of_card(&self, card: &CardRun) -> FlowRuntime {
        FlowRuntime {
            task: Some(card.task.clone()),
            run: card.run.clone(),
            given_agent: card.given_agent.clone(),
            review_task: card.review_task.clone(),
            refused_why: card.refused_why,
            ..self.free_lane()
        }
    }

    /// What a pass of the runner steps, in this order: each card in hand, oldest first, so one that waits is not overtaken for ever, then the
    /// take of a next one (`None`) while the flow has fewer than the `at_once` cards its owner signed.
    pub fn lanes(&self, at_once: u8) -> Vec<Option<String>> {
        let cards = self.cards.iter().map(|c| Some(c.task.clone()));
        let room = self.cards.len() < usize::from(at_once).min(MAX_AT_ONCE);
        cards.chain(room.then_some(None)).collect()
    }

    /// The runtime of the lane `card` ([`Self::lanes`]); `None` when the flow no longer has that card in hand.
    pub fn lane_named(&self, card: Option<&str>) -> Option<FlowRuntime> {
        match card {
            Some(card) => self
                .cards
                .iter()
                .find(|c| c.task == card)
                .map(|c| self.lane_of_card(c)),
            None => Some(self.free_lane()),
        }
    }

    /// The runtime now of the run `before` was read from, while that run has not moved and the flow is in the state it was in; what the
    /// flow's other cards did meanwhile is in it, and no hindrance.
    pub fn stands(&self, before: &FlowRuntime) -> Option<FlowRuntime> {
        if before.sha256 != self.sha256 || before.state != self.state {
            return None;
        }
        let Some(old) = CardRun::of(before) else {
            return Some(self.free_lane());
        };
        self.cards
            .iter()
            .find(|c| **c == old)
            .map(|c| self.lane_of_card(c))
    }

    /// The runtime of the oldest card, or the one without a card.
    pub fn oldest(&self) -> FlowRuntime {
        self.lane(0).unwrap_or_else(|| self.free_lane())
    }

    /// The runtime of the `k`-th oldest card.
    pub fn lane(&self, k: usize) -> Option<FlowRuntime> {
        self.cards.get(k).map(|c| self.lane_of_card(c))
    }

    /// A runtime for each card in hand, oldest first; the one without a card when there is none. So a flow always has a row, and a question
    /// about one card is asked of each.
    pub fn rows(&self) -> Vec<FlowRuntime> {
        if self.cards.is_empty() {
            return vec![self.free_lane()];
        }
        self.cards.iter().map(|c| self.lane_of_card(c)).collect()
    }

    /// The runtime of the run that holds `card`: the task in hand, or the review task the flow made for it.
    pub fn lane_of(&self, card: &str) -> Option<FlowRuntime> {
        self.position(card).and_then(|k| self.lane(k))
    }

    fn position(&self, card: &str) -> Option<usize> {
        self.cards
            .iter()
            .position(|c| c.task == card || c.review_task.as_deref() == Some(card))
    }

    /// Every card the flow holds: the tasks in hand and the review tasks made for them. No other flow takes one of them.
    pub fn held(&self) -> impl Iterator<Item = &String> {
        self.cards
            .iter()
            .flat_map(|c| std::iter::once(&c.task).chain(&c.review_task))
    }

    /// This flow after the step from `before` to `after`, both one card's runtime ([`Self::lane`], [`Self::rows`]). The card's run must still
    /// be `before`; what the flow's other cards did meanwhile is no hindrance, and what `after` used is added to what the flow has used now.
    /// A flow whose state moved since takes no step decided before: it stays stopped, expired or spent.
    pub fn step(&self, before: &FlowRuntime, after: &FlowRuntime) -> Result<Self, NotTaken> {
        if before.sha256 != self.sha256 || after.sha256 != self.sha256 || before.state != self.state
        {
            return Err(NotTaken::Moved);
        }
        let mut next = self.clone();
        match (CardRun::of(before), CardRun::of(after)) {
            (None, None) => {}
            // A take.
            (None, Some(new)) => {
                if self.position(&new.task).is_some() {
                    return Err(NotTaken::Moved);
                }
                if self.cards.len() >= MAX_AT_ONCE {
                    return Err(NotTaken::Full);
                }
                next.cards.push(new);
            }
            (Some(old), new) => {
                let k = self
                    .cards
                    .iter()
                    .position(|c| *c == old)
                    .ok_or(NotTaken::Moved)?;
                match new {
                    Some(new) if new.task == old.task => next.cards[k] = new,
                    // A run never changes its card; the next one is a take of its own.
                    Some(_) => return Err(NotTaken::Moved),
                    None => {
                        next.cards.remove(k);
                    }
                }
            }
        }
        if after.state != before.state {
            // The end of the flow, met at one card: the others stand still where they are, as at the owner's Stop.
            let of_this = after.task.clone();
            next.each_run(|rt| {
                if rt.task != of_this {
                    rt.move_to(after.state);
                }
            });
        }
        next.state = after.state;
        next.used = used_by_both(&self.used, &before.used, &after.used);
        next.stopped = stopped_by_both(&self.stopped, &before.stopped, &after.stopped);
        Ok(next)
    }

    /// [`FlowRuntime::enabled_again`] for every card in hand.
    pub fn enabled_again(sha256: [u8; 32], same: Option<&Self>) -> Self {
        let Some(old) = same else {
            return Self::enabled(sha256);
        };
        let free = FlowRuntime::enabled_again(sha256, Some(&old.free_lane()));
        let mut next = Self::from(free);
        next.cards = old
            .rows()
            .iter()
            .filter_map(|rt| CardRun::of(&FlowRuntime::enabled_again(sha256, Some(rt))))
            .collect();
        next
    }

    /// Does `change` to every card's run (the shared part it leaves is not taken over).
    pub fn each_run(&mut self, mut change: impl FnMut(&mut FlowRuntime)) {
        let mut cards = Vec::with_capacity(self.cards.len());
        for mut rt in self.cards.iter().map(|c| self.lane_of_card(c)) {
            change(&mut rt);
            cards.extend(CardRun::of(&rt));
        }
        self.cards = cards;
    }

    /// [`FlowRuntime::move_to`]: the flow's state moves, and every run waits where it stands.
    pub fn move_to(&mut self, state: FlowState) {
        self.each_run(|rt| rt.move_to(state));
        self.state = state;
    }

    /// [`FlowRuntime::stop_task`]: the owner's Stop of the one run that holds `card`; the others go on.
    pub fn stop_task(&mut self, card: &str) -> Option<StoppedRun> {
        let before = self.lane_of(card)?;
        let mut after = before.clone();
        let stopped = after.stop_task(card)?;
        *self = self.step(&before, &after).ok()?;
        Some(stopped)
    }

    /// The tasks the owner stopped for this flow (ADR-0169 Amendment H decision 5).
    pub fn stopped(&self) -> &[String] {
        &self.stopped
    }

    /// [`FlowRuntime::take_again`]: the person put `card` in To do. The flow's `take` no longer passes over it, and the run that holds it
    /// reads that too.
    pub fn take_again(&mut self, card: &str) -> bool {
        let mut free = self.free_lane();
        let mut changed = free.take_again(card);
        if let Some(k) = self.position(card) {
            let mut rt = self.lane_of_card(&self.cards[k]);
            changed |= rt.take_again(card);
            if let Some(run) = CardRun::of(&rt) {
                self.cards[k] = run;
            }
        }
        self.stopped = free.stopped;
        changed
    }
}

/// A flow with the one card of `rt`, or with none.
impl From<FlowRuntime> for FlowRuns {
    fn from(rt: FlowRuntime) -> Self {
        Self {
            cards: CardRun::of(&rt).into_iter().collect(),
            sha256: rt.sha256,
            state: rt.state,
            used: rt.used,
            stopped: rt.stopped,
        }
    }
}

/// What the flow has used after a step that took it from `before` to `after`, where other cards may have used some meanwhile (`now`). Where
/// the next take starts is a place, not a sum: of two runs that end on edges to different takes, the later one says it.
fn used_by_both(now: &FlowUse, before: &FlowUse, after: &FlowUse) -> FlowUse {
    if now == before {
        return after.clone();
    }
    let added = after.tasks_taken.saturating_sub(before.tasks_taken);
    let taken_back = before.tasks_taken.saturating_sub(after.tasks_taken);
    let mut checks = now.checks.clone();
    let mut fresh = after.checks.clone();
    for at in &before.checks {
        if let Some(i) = fresh.iter().position(|a| a == at) {
            fresh.remove(i);
        } else if let Some(i) = checks.iter().position(|a| a == at) {
            // This step let it go: a check that never began, or one out of the hour.
            checks.remove(i);
        }
    }
    checks.extend(fresh);
    checks.sort_unstable();
    FlowUse {
        tasks_taken: now
            .tasks_taken
            .saturating_add(added)
            .saturating_sub(taken_back),
        checks,
        next_take: if after.next_take == before.next_take {
            now.next_take
        } else {
            after.next_take
        },
    }
}

/// The cards the flow's `take` passes over, after the same.
fn stopped_by_both(now: &[String], before: &[String], after: &[String]) -> Vec<String> {
    if now == before {
        return after.to_vec();
    }
    let mut next: Vec<String> = now
        .iter()
        .filter(|id| after.contains(id) || !before.contains(id))
        .cloned()
        .collect();
    for id in after {
        if !before.contains(id) && !next.contains(id) {
            next.push(id.clone());
        }
    }
    let over = next.len().saturating_sub(MAX_STOPPED);
    next.drain(..over);
    next
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use agora_core::flow_run::{Holder, Pause, Phase};
    use std::collections::BTreeMap;

    const SHA: [u8; 32] = [7; 32];

    fn run(step: usize) -> RunState {
        RunState {
            step,
            phase: Phase::Waiting { since_ms: 5 },
            paused: None,
            loops: BTreeMap::new(),
            loop_count: 0,
            steps_used: 1,
            last_note: None,
            tail: None,
            carried: None,
            sent_back: false,
            given_to: Holder::Task,
            task_claim_revision: None,
            report: 0,
            refused: false,
            seen: 0,
        }
    }

    fn card(task: &str) -> CardRun {
        CardRun {
            task: task.into(),
            run: Some(run(2)),
            given_agent: Some("agent-1".into()),
            review_task: None,
            refused_why: None,
        }
    }

    /// Two cards in hand.
    fn two() -> FlowRuns {
        let mut runs = FlowRuns::enabled(SHA);
        runs.used.tasks_taken = 2;
        runs.used.checks = vec![10];
        runs.cards = vec![card("t-1"), card("t-2")];
        runs.cards[1].review_task = Some("t-9".into());
        runs
    }

    #[test]
    fn one_card_is_the_runtime_it_was() {
        let mut rt = FlowRuntime::enabled(SHA);
        assert_eq!(FlowRuns::from(rt.clone()).rows(), [rt.clone()]);
        rt.task = Some("t-1".into());
        rt.run = Some(run(3));
        rt.used.tasks_taken = 1;
        rt.stopped = vec!["t-4".into()];
        let runs = FlowRuns::from(rt.clone());
        assert_eq!(runs.rows(), [rt.clone()]);
        // A step of the only card gives exactly what the runner wrote.
        let mut after = rt.clone();
        after.run = None;
        after.task = None;
        after.used.checks = vec![1, 9, 4];
        after.state = FlowState::BudgetSpent;
        assert_eq!(runs.step(&rt, &after).unwrap().rows(), [after]);
    }

    /// What one card used is not written over by another whose step was decided before.
    #[test]
    fn two_cards_steps_add_up() {
        let runs = two();
        let (one, other) = (runs.lane(0).unwrap(), runs.lane(1).unwrap());
        let mut a = one.clone();
        a.used.checks.push(20);
        a.run.as_mut().unwrap().step = 4;
        let mut b = other.clone();
        b.used.checks.push(30);
        b.run.as_mut().unwrap().step = 5;
        let both = runs.step(&one, &a).unwrap().step(&other, &b).unwrap();
        assert_eq!(both.used.checks, [10, 20, 30]);
        assert_eq!(both.used.tasks_taken, 2);
        let steps: Vec<_> = both
            .rows()
            .iter()
            .map(|r| r.run.clone().unwrap().step)
            .collect();
        assert_eq!(steps, [4, 5]);
        // One that never began takes back its own count, not the other's.
        let mut back = both.lane(1).unwrap();
        back.used.checks.retain(|c| *c != 30);
        let left = both.step(&both.lane(1).unwrap(), &back).unwrap();
        assert_eq!(left.used.checks, [10, 20]);
        // The same step again: that card moved on.
        assert_eq!(both.step(&one, &a), Err(NotTaken::Moved));
    }

    /// The hour's window drops an old count, and the next take is where the later run that ended says.
    #[test]
    fn what_a_step_lets_go_of_is_gone_and_the_later_take_stands() {
        let runs = two();
        let (one, other) = (runs.lane(0).unwrap(), runs.lane(1).unwrap());
        let mut a = one.clone();
        a.used.checks = vec![40];
        a.used.next_take = 3;
        let mut b = other.clone();
        b.used.checks.push(50);
        let now = runs.step(&one, &a).unwrap().step(&other, &b).unwrap();
        assert_eq!(
            (now.used.checks.as_slice(), now.used.next_take),
            (&[40, 50][..], 3)
        );
        let mut b = other.clone();
        b.used.next_take = 1;
        let now = runs.step(&one, &a).unwrap().step(&other, &b).unwrap();
        assert_eq!(now.used.next_take, 1);
    }

    /// A step decided before the owner's Stop does not set the flow going again, and a card the person put in To do meanwhile is not passed
    /// over again.
    #[test]
    fn a_late_step_takes_nothing_back() {
        let mut runs = two();
        runs.stopped = vec!["t-4".into()];
        let (one, other) = (runs.lane(0).unwrap(), runs.lane(1).unwrap());
        let mut halted = runs.clone();
        halted.move_to(FlowState::Stopped);
        assert_eq!(halted.step(&one, &one), Err(NotTaken::Moved));
        assert!(runs.take_again("t-4"));
        let mut b = other.clone();
        b.stopped.push("t-8".into());
        assert_eq!(runs.step(&other, &b).unwrap().free_lane().stopped, ["t-8"]);
    }

    #[test]
    fn a_card_that_ends_leaves_the_others_in_their_order() {
        let runs = two();
        let before = runs.lane(0).unwrap();
        let mut after = runs.free_lane();
        after.stopped = vec!["t-1".into()];
        let left = runs.step(&before, &after).unwrap();
        assert_eq!(left.cards(), 1);
        assert_eq!(left.lane(0).unwrap().task.as_deref(), Some("t-2"));
        assert_eq!(left.free_lane().stopped, ["t-1"]);
    }

    /// The owner's time ends at the first card that is looked at; the others wait where they stand, and all go on when it is enabled again.
    #[test]
    fn the_end_of_the_flow_met_at_one_card_is_for_all() {
        let runs = two();
        let before = runs.lane(0).unwrap();
        let mut after = before.clone();
        after.move_to(FlowState::Expired);
        let ended = runs.step(&before, &after).unwrap();
        assert_eq!(ended.state(), FlowState::Expired);
        for rt in ended.rows() {
            assert_eq!(rt.run.unwrap().paused, Some(Pause::Expired));
        }
        for rt in FlowRuns::enabled_again(SHA, Some(&ended)).rows() {
            assert_eq!(rt.run.unwrap().paused, None);
        }
    }

    /// Amendment G: a pass steps each card, oldest first, and then takes one more while the owner's number allows it. With one card at once
    /// that is the card, or the take: never both.
    #[test]
    fn a_pass_goes_through_the_cards_and_then_takes_another() {
        let named = |runs: &FlowRuns, at_once| -> Vec<Option<String>> { runs.lanes(at_once) };
        let some = |id: &str| Some(id.to_string());
        assert_eq!(named(&FlowRuns::enabled(SHA), 1), [None]);
        let runs = two();
        assert_eq!(named(&runs, 2), [some("t-1"), some("t-2")]);
        assert_eq!(named(&runs, 3), [some("t-1"), some("t-2"), None]);
        let one = FlowRuns::from(runs.lane(0).unwrap());
        assert_eq!(named(&one, 1), [some("t-1")]);
        assert_eq!(runs.lane_named(Some("t-2")), runs.lane(1));
        assert_eq!(runs.lane_named(Some("t-9")), None, "a review is no lane");
        assert_eq!(runs.lane_named(None), Some(runs.free_lane()));
    }

    /// What was read of a card stands while the card's own run does, whatever the others used meanwhile.
    #[test]
    fn a_card_stands_while_another_moves_on() {
        let runs = two();
        let (one, other) = (runs.lane(0).unwrap(), runs.lane(1).unwrap());
        let mut moved = other.clone();
        moved.run.as_mut().unwrap().step += 1;
        moved.used.checks.push(77);
        moved.stopped.push("t-4".into());
        let next = runs.step(&other, &moved).unwrap();
        assert_ne!(next.lane(0).unwrap(), one, "the shared part went on");
        assert_eq!(next.stands(&one), next.lane(0));
        assert_eq!(next.stands(&other), None);
        let mut halted = next;
        halted.move_to(FlowState::Stopped);
        assert_eq!(halted.stands(&one), None);
    }

    #[test]
    fn a_take_is_refused_while_the_flow_has_all_it_may() {
        let runs = FlowRuns::enabled(SHA);
        let free = runs.free_lane();
        let mut took = free.clone();
        took.task = Some("t-1".into());
        took.run = Some(run(0));
        took.used.tasks_taken = 1;
        let mut runs = runs.step(&free, &took).unwrap();
        assert_eq!(runs.cards(), 1);
        assert_eq!(runs.step(&free, &took), Err(NotTaken::Moved));
        for n in 2..=MAX_AT_ONCE + 1 {
            let free = runs.free_lane();
            took.task = Some(format!("t-{n}"));
            match runs.step(&free, &took) {
                Ok(next) => runs = next,
                Err(why) => assert_eq!((why, n), (NotTaken::Full, MAX_AT_ONCE + 1)),
            }
        }
        assert_eq!(runs.cards(), MAX_AT_ONCE);
        assert_eq!(runs.lanes(u8::MAX).len(), MAX_AT_ONCE, "no more take");
    }

    #[test]
    fn a_pause_is_of_one_run_and_a_stop_of_the_flow_of_all() {
        let mut runs = two();
        let before = runs.lane(0).unwrap();
        let mut after = before.clone();
        after.run.as_mut().unwrap().paused = Some(Pause::Refused);
        runs = runs.step(&before, &after).unwrap();
        let paused = |r: &FlowRuns| -> Vec<Option<Pause>> {
            r.rows()
                .iter()
                .map(|r| r.run.as_ref().unwrap().paused)
                .collect()
        };
        assert_eq!(paused(&runs), [Some(Pause::Refused), None]);
        assert_eq!(runs.state(), FlowState::Enabled);
        runs.move_to(FlowState::Stopped);
        assert_eq!(paused(&runs), [Some(Pause::Refused), Some(Pause::Stopped)]);
        assert_eq!(runs.state(), FlowState::Stopped);
        // The same flow enabled again goes on with every card.
        let again = FlowRuns::enabled_again(SHA, Some(&runs));
        assert_eq!(paused(&again), [None, None]);
        assert_eq!(
            (again.state(), again.used.tasks_taken),
            (FlowState::Enabled, 0)
        );
        assert_eq!(again.used.checks, [10]);
    }

    #[test]
    fn a_stop_for_one_task_finds_its_run_by_the_task_or_its_review() {
        let mut runs = two();
        assert!(runs.stop_task("t-5").is_none());
        let ended = runs.stop_task("t-9").unwrap();
        assert_eq!(
            (ended.task.as_str(), ended.review_task.as_deref()),
            ("t-2", Some("t-9"))
        );
        assert_eq!(runs.held().collect::<Vec<_>>(), ["t-1"]);
        assert_eq!(runs.free_lane().stopped, ["t-2", "t-9"]);
        assert!(runs.take_again("t-2") && !runs.take_again("t-2"));
        assert_eq!(runs.free_lane().stopped, ["t-9"]);
    }

    /// t-17325's mark is the card's own: the person puts one of two cards in To do, and the other's run is as it was.
    #[test]
    fn a_card_put_in_to_do_marks_its_own_run() {
        let mut runs = two();
        let other = runs.lane(0).unwrap();
        assert!(runs.take_again("t-2") && !runs.take_again("t-2"));
        assert!(runs.lane(1).unwrap().run.unwrap().told_to_do());
        assert_eq!(runs.lane(0).unwrap(), other);
    }

    #[test]
    fn every_card_is_found() {
        let runs = two();
        assert_eq!(runs.held().collect::<Vec<_>>(), ["t-1", "t-2", "t-9"]);
        assert_eq!(runs.lane_of("t-9"), runs.lane(1));
        assert_eq!(runs.lane_of("t-3"), None);
    }
}
