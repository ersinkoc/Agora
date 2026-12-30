//! t-17192: every small flow against every order of presses, checked by a few plain rules.
//!
//! The rules are sentences of docs/specs/flows.md. What a drawing allows is told here by a walk of the test's own over the steps, not by the
//! runner's helpers, so that a fault in those is seen. From every state at rest each press that is possible there is tried, and a state seen
//! before with as many presses left is not looked at again: all orders up to a length, no sample, no seed. A fault is printed with the
//! smallest flow and the shortest order that show it.
//!
//! A change of `flow_run.rs` or `flow_drive.rs` is ready when this test, with `AGORA_FLOW_STEPS=3`, was run on it and on the release before,
//! with every fault of both written out and compared one by one, and the change shows none that the release does not have:
//! `node scripts/flow-compare.mjs <release>`.
//!
//! `AGORA_FLOW_STEPS` and `AGORA_FLOW_PRESSES` set a larger bound, `AGORA_FLOW_THREADS` the threads. `AGORA_FLOW_OUT` names a file that gets
//! every fault, one a line; `AGORA_FLOW_PLAY` one with such lines, which [`faults_of_a_file_are_there`] plays.
//!
//! A press can also come between two looks of the flow, before it is at rest: that is [`P::Once`], on by default; `AGORA_FLOW_GAPS=0` leaves it
//! out.
//!
//! A prompt whose machine ended before it reached its agent ([`P::Lost`]) comes back where the node or the hub would put the run at its give
//! again, also before the flow looked at the press before it ([`P::Unseen`]). In every other case the card is given back as by
//! [`P::Leaves`]. That it is given three times more at most, and the claim it names, are the node's and the hub's.
//!
//! Not judged or not seen here, so that nobody reads this test as more than it is:
//! - a card handed on, or taken by an agent the flow never gave it to, is not played;
//! - a step's `exhausted`, `go_on`, labels, a flow that takes from Blocked, and two cards at once are not drawn;
//! - what a node or a hub does around a pass: carrying a give, a prompt that does not arrive, rates, restarts between two writes.
use super::*;
use agora_core::flow_run::EdgeKey;
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;

/// A step; an edge is the number of a step, counted from 1, and 0 is the take.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum S {
    Give(char, usize),
    Reported(usize, Option<usize>, Option<usize>),
    GivenBack(usize, Option<usize>),
    Decided(usize),
    /// A check with its branch: passed, failed.
    Check(usize, usize),
    Move(bool, usize),
    Tell(usize),
    Ask(usize, Option<usize>),
}
use S::*;

impl S {
    fn edges(self) -> Vec<usize> {
        match self {
            Give(_, n) | Decided(n) | Move(_, n) | Tell(n) => vec![n],
            Reported(n, b, t) => [Some(n), b, t].into_iter().flatten().collect(),
            GivenBack(n, t) => [Some(n), t].into_iter().flatten().collect(),
            Check(t, f) => vec![t, f],
            Ask(n, r) => [Some(n), r].into_iter().flatten().collect(),
        }
    }
}

type Drawing = Vec<S>;

/// The rule that was broken, and what more there is to say.
type Fault = (&'static str, String);

const READ_AS_RETURN: &str = "9 read as the person's Return, and they returned nothing";

fn name(at: usize) -> String {
    match at {
        0 => "take".into(),
        1 => "give".into(),
        n => format!("s{n}"),
    }
}

fn text_of(d: &Drawing, times: u8) -> String {
    let mut out = String::new();
    for (i, s) in d.iter().enumerate() {
        let at = i + 1;
        // A way back is gone `times` times: once, so that what comes after the last time is reached too, and twice, since a word that is
        // read again and again is not seen where a way back ends after one.
        let to = |to: usize| {
            if to != 0 && to <= at {
                format!("{{ to = \"{}\", max = {times} }}", name(to))
            } else {
                format!("\"{}\"", name(to))
            }
        };
        let id = name(at);
        let (kind, rest) = match *s {
            Give(slot, n) => ("give", format!("slot = \"{slot}\"\nnext = {}", to(n))),
            Reported(n, back, late) => {
                let mut r = format!("for = \"reported\"\nnext = {}", to(n));
                if let Some(b) = back {
                    write!(r, "\ngiven_back = {}", to(b)).unwrap();
                }
                if let Some(t) = late {
                    write!(r, "\nseconds = 60\ntimeout = {}", to(t)).unwrap();
                }
                ("wait", r)
            }
            GivenBack(n, late) => {
                let mut r = format!("for = \"given_back\"\nnext = {}", to(n));
                if let Some(t) = late {
                    write!(r, "\nseconds = 60\ntimeout = {}", to(t)).unwrap();
                }
                ("wait", r)
            }
            Decided(n) => (
                "wait",
                format!("for = \"review_decided\"\nnext = {}", to(n)),
            ),
            Check(t, f) => {
                out += &step(
                    &id,
                    "check",
                    &format!("argv = [\"true\"]\nnext = \"{id}b\""),
                );
                out += &step(
                    &format!("{id}b"),
                    "branch",
                    &format!("if_true = {}\nif_false = {}", to(t), to(f)),
                );
                continue;
            }
            Move(blocked, n) => (
                "move",
                format!(
                    "column = \"{}\"\nnext = {}",
                    if blocked { "blocked" } else { "todo" },
                    to(n)
                ),
            ),
            Tell(n) => (
                "message",
                format!("to = \"leader\"\ntext = \"{id}\"\nnext = {}", to(n)),
            ),
            Ask(n, r) => {
                let mut t = format!("for = \"review\"\nnext = {}", to(n));
                if let Some(r) = r {
                    write!(t, "\nreturned = {}", to(r)).unwrap();
                }
                ("ask", t)
            }
        };
        out += &step(&id, kind, &rest);
    }
    out
}

/// What can happen between two passes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum P {
    // The agent that has the work, or the review.
    Reports(bool),
    SaysNo(bool),
    Leaves(bool),
    /// Its machine ended before the prompt reached it, and gives the card back at that very claim (t-15701, t-17357).
    Lost(bool),
    /// The agent that had the work takes it from To do itself, outside the flow.
    Takes,
    // The person, to the work or the review card.
    TakesBack(bool),
    MarksDone(bool),
    Deletes(bool),
    SendsToReview,
    Accepts,
    Returns,
    ReopensToBacklog,
    ReopensToDo,
    ToDo,
    Backlog,
    // The world.
    Passes,
    Fails,
    TimeGoes,
    StopsFlow,
    StartsFlow,
    /// No press: the flow looked once only since the press before, and the next comes at once.
    Once,
    /// No press: the flow has not looked at all since the press before, and a prompt that never arrived comes back now.
    Unseen,
}
use P::*;

/// Why nobody may be given the work, or `None`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Held {
    TakenBack,
    Returned,
    PutAside,
}

/// What the rules ask of a press that has no way drawn for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Owed {
    /// An agent gave the work back, and no way is drawn for that: Blocked, the leader told.
    Blocked,
    /// The time of a wait ran out: reported work stays where it is, in Review or, on a board without it, done.
    Kept(TaskStatus),
    /// The prompt never reached its agent: the card is given once more, and nobody is told.
    Again(bool, usize),
    /// The person closed the flow's review: the leader is told, the work stays in Review.
    Review,
    /// The person took the work back, or it is done or deleted: the leader hears nothing.
    Silence,
}

struct World<'a> {
    drawing: &'a Drawing,
    table: Table,
    held: Option<Held>,
    /// The person put the work in To do, and no agent and no check answered since.
    fresh: bool,
    /// The agent that has the work took it by itself.
    own: bool,
    /// A give waits: every agent of its slot has a card.
    busy: bool,
    /// The steps that did something since the last press, in their order; 0 is the end of the run.
    acted: Vec<usize>,
    /// Where the work stood when its run ended, if that was the first thing since the last press: a flow that ends a run may take the card
    /// again at once.
    ended_at: Option<(TaskStatus, i32)>,
    /// Whether the flow's own `move` was the last to put the work where it stands.
    flow_moved: bool,
    /// The person opened the card again from Done: their word for more work, as a Return is (t-17210).
    reopened: bool,
    /// The person looks at the work themselves: they sent it to Review, or closed the review the flow asked for.
    looks: bool,
    /// What the leader or the board must hear of the press, once the flow is at rest again.
    owed: Option<Owed>,
    /// The step of the last give of the work and of the review, and what its note carried: the text, a check's output.
    gave: [Option<(usize, bool, bool)>; 2],
    /// The flow has not looked since the last press.
    unseen: bool,
    /// The presses since the flow was at rest: each is a word, and what is drawn for it may be done once.
    words: usize,
    faults: Vec<Fault>,
}

fn copy(t: &Table) -> Table {
    Table {
        mesh: t.mesh.clone(),
        flow: t.flow.clone(),
        statement: t.statement.clone(),
        team: t.team.clone(),
        rt: t.rt.clone(),
        review_on: t.review_on,
        now: t.now,
        did: Vec::new(),
    }
}

/// The steps of a drawing reached from `from`, itself too, before the next take.
fn ahead(d: &Drawing, from: usize) -> Vec<usize> {
    let mut seen = Vec::new();
    let mut todo = vec![from];
    while let Some(at) = todo.pop() {
        if at == 0 || seen.contains(&at) {
            continue;
        }
        seen.push(at);
        todo.extend(d[at - 1].edges());
    }
    seen
}

/// Where a run that goes on to `to` may do something first: at `to`, or, when that waits or is `left_out`, there or at the first step after
/// it that acts.
fn firsts(d: &Drawing, to: usize, left_out: impl Fn(S) -> bool) -> Vec<usize> {
    let mut seen = Vec::new();
    let mut todo = vec![to];
    while let Some(at) = todo.pop() {
        if seen.contains(&at) {
            continue;
        }
        seen.push(at);
        let waits = |s: S| matches!(s, Reported(..) | GivenBack(..) | Decided(_) | Ask(..));
        if at > 0 && (waits(d[at - 1]) || left_out(d[at - 1])) {
            todo.extend(d[at - 1].edges());
        }
    }
    seen
}

/// Whether the way that begins at `from` gives or moves the card before the next take.
fn acts(d: &Drawing, from: Option<usize>) -> bool {
    from.is_some_and(|from| {
        ahead(d, from)
            .iter()
            .any(|at| matches!(d[at - 1], Give(..) | Move(..)))
    })
}

const REVIEW: bool = true;
const WORK: bool = false;

impl World<'_> {
    /// The same world once more, with nothing noted yet.
    fn again(&self) -> Self {
        World {
            drawing: self.drawing,
            table: copy(&self.table),
            held: self.held,
            fresh: self.fresh,
            own: self.own,
            flow_moved: self.flow_moved,
            reopened: self.reopened,
            looks: self.looks,
            gave: self.gave,
            unseen: self.unseen,
            owed: None,
            busy: false,
            acted: Vec::new(),
            ended_at: None,
            words: self.words,
            faults: Vec::new(),
        }
    }

    fn card_id(&self, review: bool) -> Option<String> {
        if !review {
            return Some("t-1".into());
        }
        // The newest review of the work.
        let mut found = None;
        for n in 2..12 {
            let id = format!("t-{n}");
            match self.table.mesh.board_task("p", &id) {
                Ok(e) if e.fields.as_ref().is_none_or(|f| !f.archived) => found = Some(id),
                Ok(_) => {}
                Err(_) => break,
            }
        }
        found
    }

    fn entry(&self, review: bool) -> Option<crate::broker::TaskEntry> {
        let e = self
            .table
            .mesh
            .board_task("p", &self.card_id(review)?)
            .ok()?;
        e.fields.as_ref().is_none_or(|f| !f.archived).then_some(e)
    }

    /// The drawing's step the run stands at (a branch counts as its check).
    fn at(&self) -> Option<usize> {
        let run = self.table.rt.run.as_ref()?;
        self.step_of(&self.table.flow.steps[run.step].id)
    }

    fn step_of(&self, id: &str) -> Option<usize> {
        let id = id.trim_end_matches('b');
        (0..=self.drawing.len()).find(|n| name(*n) == id)
    }

    /// The person sent the work to Review, or closed its review: no agent's folder is there to check.
    fn by_hand(&self) -> bool {
        let of_the_run = self.table.rt.review_task.as_deref().map(str::to_owned);
        let cards = [self.card_id(WORK), self.card_id(REVIEW), of_the_run];
        cards.into_iter().flatten().any(|card| {
            let e = self.table.mesh.board_task("p", &card).ok();
            e.is_some_and(|e| match e.review {
                Some(r) => !r.metadata.reported_by_user_id.is_empty(),
                // A review card no agent ever had, marked done.
                None => e.status == TaskStatus::Done && e.owner.is_none(),
            })
        })
    }

    fn paused(&self) -> bool {
        self.table.rt.state != FlowState::Enabled
            || self
                .table
                .rt
                .run
                .as_ref()
                .is_some_and(|r| r.paused.is_some())
    }

    fn fault(&mut self, rule: &'static str, what: String) {
        self.faults.push((rule, what));
    }

    /// "One case stays as it was": a flow with the card in hand that draws a way for returned work, or for a card given back when the
    /// person takes it back, that gives or moves the card before the next take.
    fn way_for(&self, press: P) -> bool {
        let Some(at) = self.at() else { return false };
        let d = self.drawing;
        match press {
            Returns => ahead(d, at).iter().any(|s| match d[s - 1] {
                Ask(_, returned) => acts(d, returned),
                Decided(next) => acts(d, Some(next)),
                _ => false,
            }),
            TakesBack(WORK) => {
                // From the give, or from where it waits.
                let mut at = at;
                for _ in 0..=d.len() {
                    if at == 0 {
                        return false;
                    }
                    match d[at - 1] {
                        Give(_, n) | Move(_, n) | Tell(n) => at = n,
                        Reported(_, back, _) => return acts(d, back),
                        GivenBack(next, _) => return acts(d, Some(next)),
                        _ => return false,
                    }
                }
                false
            }
            _ => false,
        }
    }

    /// The run at its last give again, when the prompt of that give can still wait. In every other case the card is given back as [`Leaves`]
    /// does.
    fn never_arrived(&self, review: bool) -> Option<agora_core::flow_run::RunState> {
        let (step, text, tail) = self.gave[usize::from(review)]?;
        let held = self.entry(review)?.status == TaskStatus::Claimed;
        let mut run = self.table.rt.run.clone()?;
        let of = (run.given_to == Holder::Review) == review;
        (held && of && !self.paused() && !(self.own && !review))
            .then(|| run.undelivered(&self.table.flow, step, text, tail))
            .filter(|undone| *undone)
            .map(|_| run)
    }

    fn presses(&self) -> Vec<P> {
        let mut out = Vec::new();
        if self.unseen {
            let lost = [WORK, REVIEW].into_iter();
            return lost
                .filter(|r| self.never_arrived(*r).is_some())
                .map(Lost)
                .collect();
        }
        let work = self.entry(WORK);
        if let Some(e) = &work {
            match (&e.status, e.owner.is_some()) {
                (TaskStatus::Claimed, _) => {
                    out.extend([Reports(WORK), SaysNo(WORK), Leaves(WORK), TakesBack(WORK)]);
                    if self.table.review_on {
                        out.push(SendsToReview);
                    }
                }
                (TaskStatus::Review, _) => out.extend([Accepts, Returns]),
                (TaskStatus::Done, _) => out.extend([ReopensToBacklog, ReopensToDo]),
                (TaskStatus::Open, _) => {
                    out.extend([ToDo, Backlog]);
                    let t = &self.table;
                    let kept = keeps_for_its_give(&t.flow, &t.rt, &t.mesh, "p", t.review_on, "t-1");
                    if !kept && t.mesh.check_task_claim(&AgentId::new("a"), "t-1").is_ok() {
                        out.push(Takes);
                    }
                }
            }
            // A card in Review is accepted, not marked done.
            if matches!(e.status, TaskStatus::Open | TaskStatus::Claimed) {
                out.push(MarksDone(WORK));
            }
            if matches!(e.status, TaskStatus::Open | TaskStatus::Done) {
                out.push(Deletes(WORK));
            }
        }
        if let Some(e) = self.entry(REVIEW) {
            if e.status == TaskStatus::Claimed {
                out.extend([
                    Reports(REVIEW),
                    SaysNo(REVIEW),
                    Leaves(REVIEW),
                    TakesBack(REVIEW),
                ]);
            }
            if matches!(e.status, TaskStatus::Open | TaskStatus::Claimed) {
                out.push(MarksDone(REVIEW));
            }
            if matches!(e.status, TaskStatus::Open | TaskStatus::Done) {
                out.push(Deletes(REVIEW));
            }
        }
        for review in [WORK, REVIEW] {
            if self.never_arrived(review).is_some() {
                out.push(Lost(review));
            }
        }
        if waits_on_check(&self.table.rt) {
            out.extend([Passes, Fails]);
        }
        if let (false, Some(at), Some(run)) = (self.paused(), self.at(), &self.table.rt.run) {
            if matches!(run.phase, Phase::Waiting { .. })
                && at > 0
                && matches!(
                    self.drawing[at - 1],
                    Reported(_, _, Some(_)) | GivenBack(_, Some(_))
                )
            {
                out.push(TimeGoes);
            }
        }
        if self.table.rt.state == FlowState::Enabled {
            out.push(StopsFlow);
        }
        if self.paused() {
            out.push(StartsFlow);
        }
        out
    }

    /// The step the press must lead to, when the drawing leads there at once and nobody else had a word since the give.
    fn drawn_way(&self, press: P) -> Option<(P, usize)> {
        let decided = self.entry(WORK).is_none_or(|e| {
            let theirs = |r: &crate::broker::ReviewReport| {
                r.metadata.state() != v1::TaskReviewState::Pending
            };
            // A check of work the person sent to Review sends the card back to nobody.
            e.status == TaskStatus::Open || e.review.as_ref().is_some_and(theirs) || self.by_hand()
        });
        // Work an agent took by itself from outside To do goes back to where it was, the person's: no way of the flow is owed for it.
        let theirs = self.own
            && matches!(press, SaysNo(WORK) | Leaves(WORK))
            && self.table.card("t-1").1 != TODO;
        if self.paused()
            || self.held.is_some()
            || theirs
            || (decided && matches!(press, Passes | Fails | TimeGoes))
        {
            return None;
        }
        let run = self.table.rt.run.as_ref()?;
        let on_work = run.given_to == Holder::Task;
        let at = self.at().filter(|at| *at > 0)?;
        let waits = matches!(run.phase, Phase::Waiting { .. });
        let to = match (self.drawing[at - 1], press) {
            (Reported(n, ..), Reports(r)) if waits && r != on_work => n,
            (Reported(_, Some(b), _), SaysNo(r)) if waits && r != on_work => b,
            (GivenBack(n, _), SaysNo(r)) if waits && r != on_work => n,
            // A review its agent left is given again first.
            (Reported(_, Some(b), _), Leaves(WORK)) if waits && on_work => b,
            (GivenBack(n, _), Leaves(WORK)) if waits && on_work => n,
            (Reported(_, _, Some(t)) | GivenBack(_, Some(t)), TimeGoes) => t,
            (Check(t, _), Passes) => t,
            (Check(_, f), Fails) => f,
            (Ask(n, _), Accepts) if waits => n,
            (Ask(_, Some(r)), Returns) if waits => r,
            _ => return None,
        };
        // A way back may be used up; then the drawing's `exhausted` counts.
        let went_back = run
            .loops
            .iter()
            // A mark the run keeps beside its ways back is none of them.
            .filter(|((from, key), n)| **n < 0x80 && self.max_of(*from, *key).is_some())
            .any(|((from, _), _)| self.step_of(&self.table.flow.steps[*from].id) == Some(at));
        (to == 0 || to > at || !went_back).then_some((press, to))
    }

    /// How often the way `key` of the flow's step `from` may be gone; `None` when the step draws no such way.
    fn max_of(&self, from: usize, key: EdgeKey) -> Option<u8> {
        let way = match key {
            EdgeKey::Next => "next",
            EdgeKey::GivenBack => "given_back",
            EdgeKey::Timeout => "timeout",
            EdgeKey::IfTrue => "if_true",
            EdgeKey::IfFalse => "if_false",
            EdgeKey::Returned => "returned",
            EdgeKey::Exhausted => return None,
        };
        let edges = self.table.flow.steps[from].kind.edges();
        let edge = edges.iter().find(|(name, _)| name == way)?.1;
        Some(edge.max.unwrap_or(u8::MAX))
    }

    /// Whether the way back `press` takes from here is used up.
    fn used_up(&self, press: P) -> bool {
        let (Some(run), Some(at)) = (&self.table.rt.run, self.at().filter(|at| *at > 0)) else {
            return false;
        };
        let key = match (self.drawing[at - 1], press) {
            (Reported(_, Some(_), _), SaysNo(WORK) | Leaves(WORK)) => EdgeKey::GivenBack,
            (GivenBack(..), SaysNo(WORK) | Leaves(WORK)) => EdgeKey::Next,
            (Reported(_, _, Some(_)) | GivenBack(_, Some(_)), TimeGoes) => EdgeKey::Timeout,
            _ => return false,
        };
        let gone = run.loops.get(&(run.step, key)).copied().unwrap_or(0);
        self.max_of(run.step, key).is_some_and(|max| gone >= max)
    }

    /// Rules 8 and 9: no way back is gone more often than drawn, or forgotten, and a review its agent left is given again three times at most.
    fn counts(&mut self, before: &BTreeMap<(usize, EdgeKey), u8>) {
        let Some(run) = self.table.rt.run.as_ref() else {
            return;
        };
        let steps = &self.table.flow.steps;
        let over = run.loops.iter().any(|((from, key), n)| {
            let left = matches!(steps[*from].kind, agora_core::flow::Kind::Give { .. });
            match self.max_of(*from, *key) {
                Some(max) => *n < 0x80 && *n > max,
                None => left && *key == EdgeKey::GivenBack && *n > 3,
            }
        });
        let lost = before.iter().any(|(way, n)| {
            *n < 0x80
                && self.max_of(way.0, way.1).is_some()
                && run.loops.get(way).is_none_or(|now| now < n)
        });
        if over || lost {
            let what = format!("over {over}, lost {lost}");
            self.fault("9 a way back gone more often than drawn", what);
        }
    }

    /// Rule 11: a word of the history is what the board said when it was written.
    fn true_word(&self, why: StepWord) -> bool {
        let work = self.table.mesh.board_task("p", "t-1").ok();
        let review = self.table.rt.review_task.as_deref();
        let review = review.and_then(|r| self.table.mesh.board_task("p", r).ok());
        let state = |e: &crate::broker::TaskEntry| e.review.as_ref().map(|r| r.metadata.state());
        let cards = || [&work, &review].into_iter().flatten();
        match why {
            StepWord::ReviewAccepted => {
                cards().any(|e| state(e) == Some(v1::TaskReviewState::Accepted))
            }
            StepWord::ReviewReturned => {
                self.reopened || cards().any(|e| state(e) == Some(v1::TaskReviewState::Returned))
            }
            StepWord::SentToReview => work.is_some_and(|e| {
                let by =
                    |r: &crate::broker::ReviewReport| !r.metadata.reported_by_user_id.is_empty();
                e.review.as_ref().is_some_and(by)
            }),
            StepWord::GivenBack | StepWord::Left | StepWord::Open => {
                cards().any(|e| e.status == TaskStatus::Open)
            }
            StepWord::Reported => {
                cards().any(|e| matches!(e.status, TaskStatus::Review | TaskStatus::Done))
            }
            StepWord::ReviewWithdrawn => {
                review.is_none_or(|e| e.owner.is_none() || e.fields.is_some_and(|f| f.archived))
            }
            StepWord::DecidedBefore => work.is_none_or(|e| {
                state(&e).is_some_and(|s| s != v1::TaskReviewState::Pending)
                    || !matches!(e.status, TaskStatus::Claimed)
            }),
            _ => true,
        }
    }

    /// Whether the wait the run stands at, or comes to from here, has a way for a card given back.
    fn draws_a_way_back(&self) -> bool {
        let mut at = self.at().unwrap_or(0);
        for _ in 0..=self.drawing.len() {
            match at.checked_sub(1).map(|i| self.drawing[i]) {
                Some(Give(_, n) | Move(_, n) | Tell(n)) => at = n,
                Some(Reported(_, back, _)) => return back.is_some(),
                Some(GivenBack(..)) => return true,
                _ => return false,
            }
        }
        false
    }

    /// What the press owes, from where the run stands before it.
    fn owes(&self, press: P) -> Option<Owed> {
        let run = self.table.rt.run.as_ref().filter(|_| !self.paused())?;
        let step = self.drawing[self.at()?.checked_sub(1)?];
        let waits = matches!(run.phase, Phase::Waiting { .. });
        match press {
            // The press before may have its own word for the card.
            Lost(_) if self.unseen => None,
            // Nobody needs a review of work the person opened again or decided.
            Lost(REVIEW)
                if self.entry(WORK).is_none_or(|e| {
                    let decided = |r: &crate::broker::ReviewReport| {
                        r.metadata.state() != v1::TaskReviewState::Pending
                    };
                    e.status == TaskStatus::Open || e.review.as_ref().is_some_and(decided)
                }) =>
            {
                None
            }
            Lost(review) => {
                let (step, ..) = self.gave[usize::from(review)]?;
                Some(Owed::Again(
                    review,
                    self.step_of(&self.table.flow.steps[step].id)?,
                ))
            }
            // Work an agent took by itself is not in To do: it was the person's before, and is again.
            SaysNo(WORK) | Leaves(WORK) if waits && !self.own && run.given_to == Holder::Task => {
                (matches!(step, Reported(_, None, _)) || self.used_up(press))
                    .then_some(Owed::Blocked)
            }
            TimeGoes => {
                let work = self.entry(WORK)?.status;
                matches!(work, TaskStatus::Review | TaskStatus::Done).then_some(Owed::Kept(work))
            }
            TakesBack(REVIEW) | MarksDone(REVIEW) | Deletes(REVIEW) => {
                let asked = self.table.rt.review_task == self.card_id(REVIEW);
                let work = self.entry(WORK).map(|e| e.status);
                let reviewer = matches!(step, Reported(..) | GivenBack(..));
                (waits
                    && reviewer
                    && asked
                    && run.given_to == Holder::Review
                    && work == Some(TaskStatus::Review))
                .then_some(Owed::Review)
            }
            // What the flow had still to say of the word before is no answer to this one.
            TakesBack(WORK) | MarksDone(WORK) | Deletes(WORK) if self.words > 1 => None,
            // A way drawn for a card given back is gone whole, as signed, and may end in Blocked.
            TakesBack(WORK) => (!self.draws_a_way_back()).then_some(Owed::Silence),
            MarksDone(WORK) | Deletes(WORK) => Some(Owed::Silence),
            _ => None,
        }
    }

    /// The rules on what [`Self::owes`] said, at rest.
    fn paid(&mut self, owed: Owed) {
        let messages: Vec<String> = (1..=self.drawing.len())
            .map(|s| format!("{} (task", name(s)))
            .collect();
        let ours = |d: &&String| {
            !d.starts_with("run: ") && !messages.iter().any(|m| d.starts_with(m.as_str()))
        };
        let words: Vec<String> = self.table.did.iter().filter(ours).cloned().collect();
        let told = words.len();
        let (status, _, reason) = self.table.card("t-1");
        match owed {
            Owed::Blocked if status != TaskStatus::Open || reason.is_empty() || told != 1 => {
                self.fault(
                    "3 a no with no way drawn",
                    format!("{status:?} {reason:?}, told {told}"),
                );
            }
            Owed::Review if status != TaskStatus::Review || told != 1 => {
                self.fault(
                    "7 its review closed by the person",
                    format!("{status:?}, told {told}"),
                );
            }
            Owed::Kept(was) if status != was => {
                self.fault("10 time took reported work back", format!("{status:?}"));
            }
            Owed::Again(review, step) if !self.paused() && !self.busy => {
                let held = self.entry(review).map(|e| e.status) == Some(TaskStatus::Claimed);
                let first = self.acted.first().copied();
                if !held || told != 0 || first != Some(step) {
                    self.fault(
                        "12 a prompt that never arrived is not given again",
                        format!("held {held}, told {told}, first {first:?}"),
                    );
                }
            }
            Owed::Silence if told != 0 => {
                self.fault(
                    "5 the leader told of the person's own press",
                    words.join(" / "),
                );
            }
            _ => {}
        }
    }

    fn press(&mut self, press: P) {
        self.owed = self.owes(press);
        self.unseen = false;
        let undone = match press {
            Lost(review) => self.never_arrived(review),
            _ => None,
        };
        let drawn = self.way_for(press);
        let review = matches!(
            press,
            Reports(REVIEW)
                | SaysNo(REVIEW)
                | Leaves(REVIEW)
                | Lost(REVIEW)
                | TakesBack(REVIEW)
                | MarksDone(REVIEW)
                | Deletes(REVIEW)
        );
        let id = self.card_id(review).unwrap_or_default();
        let t = &mut self.table;
        t.now += 1000;
        let by = t.mesh.board_task("p", &id).ok().and_then(|e| e.owner);
        let holds = |held| (!drawn).then_some(held);
        if !review && !matches!(press, StopsFlow | StartsFlow | TimeGoes) {
            // Opened again from Done the card keeps an agent's reason, and no flow takes it.
            let silent =
                |e: crate::broker::TaskEntry| e.fields.is_none_or(|f| f.release_reason.is_empty());
            self.fresh = press == ToDo
                || press == ReopensToDo && t.mesh.board_task("p", "t-1").is_ok_and(silent);
            let gap = matches!(press, Passes | Fails | Once | Unseen | Lost(_));
            self.own = press == Takes || self.own && gap;
            self.flow_moved &= gap;
            self.reopened = matches!(press, ReopensToDo | ReopensToBacklog)
                || self.reopened && (gap || matches!(press, ToDo | Backlog));
            self.looks &= gap;
        }
        self.looks |= press == SendsToReview || self.owed == Some(Owed::Review);
        match press {
            Reports(_) => {
                t.mesh.task_complete(&by.unwrap(), &id, "done").unwrap();
            }
            SaysNo(_) => t.mesh.give_back(&by.unwrap(), &id, "cannot").unwrap(),
            Leaves(_) => assert!(t.mesh.task_release(&by.unwrap(), &id)),
            Lost(_) => {
                t.rt.run = undone;
                assert!(t.mesh.task_release(&by.unwrap(), &id));
            }
            Takes => {
                self.gave[0] = None;
                t.mesh.task_claim(&AgentId::new("a"), &id).unwrap();
                self.held = None;
            }
            TakesBack(_) => {
                t.take_back(&id);
                if !review {
                    self.held = holds(Held::TakenBack);
                }
            }
            MarksDone(_) => {
                // A review of decided work is closed as its agent lets it go: nothing is left to mark.
                if let Some(by) = by {
                    t.mesh.task_release(&by, &id);
                }
                let e = t.mesh.board_task("p", &id).unwrap();
                if !e.fields.is_some_and(|f| f.archived) {
                    t.finish(&id, TaskFinishTarget::Done);
                }
                if !review {
                    self.held = None;
                }
            }
            SendsToReview => t.finish(&id, TaskFinishTarget::Review),
            Deletes(_) => {
                let edit = Edit::Archive(BoardTaskArchive {
                    task_id: id,
                    archived: true,
                });
                t.mesh.edit_board("p", "owner", edit, t.now).unwrap();
            }
            Accepts => {
                t.decide(&id, true);
                self.held = None;
            }
            Returns => {
                t.decide(&id, false);
                self.held = holds(Held::Returned);
            }
            ReopensToBacklog | ReopensToDo => {
                let stage = if press == ReopensToDo { TODO } else { 0 };
                let edit = Edit::Reopen(BoardTaskReopen { task_id: id, stage });
                t.mesh.edit_board("p", "owner", edit, t.now).unwrap();
                self.held = (press == ReopensToBacklog).then_some(Held::PutAside);
                if press == ReopensToDo {
                    t.both(
                        |rt| rt.take_again("t-1"),
                        |runs| {
                            runs.take_again("t-1");
                        },
                    );
                }
            }
            ToDo | Backlog => {
                let stage = if press == ToDo { TODO } else { 0 };
                let edit = Edit::Change(BoardTaskChange {
                    task_id: id,
                    stage: Some(stage),
                    ..Default::default()
                });
                t.mesh.edit_board("p", "owner", edit, t.now).unwrap();
                self.held = (press == Backlog).then_some(Held::PutAside);
                if press == ToDo {
                    t.both(
                        |rt| rt.take_again("t-1"),
                        |runs| {
                            runs.take_again("t-1");
                        },
                    );
                }
            }
            Passes | Fails => t.answer(press == Passes),
            TimeGoes => t.now += 120_000,
            StopsFlow => t.both(
                |rt| rt.move_to(FlowState::Stopped),
                |runs| runs.move_to(FlowState::Stopped),
            ),
            StartsFlow => {
                t.start_again();
            }
            Once | Unseen => {}
        }
    }

    /// Rule 13: a card this run gave that is open again is kept from everybody else exactly while the next pass goes on with it, or a
    /// check of it is out. One the run lets go of in that pass, or goes on with only because its time is over, may be free before.
    /// A second drawing of the engine's decision by hand passed this with two steps and failed it with three: ask the engine.
    fn gap(&mut self, decided: &Decision) {
        let t = &self.table;
        let Some(run) = t.rt.run.as_ref().filter(|r| r.paused.is_none()) else {
            return;
        };
        let checks = matches!(run.phase, agora_core::flow_run::Phase::CheckSent { .. });
        let moves = checks || !matches!(decided, Decision::Wait);
        let (at, holder) = (self.at().map(name), run.given_to);
        let over = match (&t.flow.steps[run.step].kind, &run.phase) {
            (
                agora_core::flow::Kind::Wait {
                    seconds: Some(s), ..
                },
                Phase::Waiting { since_ms },
            ) => t.now >= since_ms + u64::from(*s) * 1000,
            _ => false,
        };
        for review in [WORK, REVIEW] {
            // The work is the run's also while its review is out.
            let handed = (holder == Holder::Review || !review) && t.rt.given_agent.is_some();
            let ours = if review {
                t.rt.review_task.clone()
            } else {
                t.rt.task.clone()
            };
            let id = self.card_id(review).filter(|id| Some(id) == ours.as_ref());
            let open = |e: &crate::broker::TaskEntry| handed && e.status == TaskStatus::Open;
            let Some(id) = id.filter(|_| self.entry(review).is_some_and(|e| open(&e))) else {
                continue;
            };
            let kept = keeps_for_its_give(&t.flow, &t.rt, &t.mesh, "p", t.review_on, &id);
            let ends = matches!(decided, Decision::Write(w) if w.runtime.run.is_none());
            if kept != moves && !(moves && (over || ends)) {
                let what = format!("review {review}, kept {kept}, moves {moves}, at {at:?}");
                self.faults.push(("13 a gap in what the flow keeps", what));
            }
        }
    }

    /// One pass, with the rules on what the flow does to the card.
    fn pass(&mut self) -> bool {
        self.table.now += 1000;
        let entry = self
            .table
            .rt
            .task
            .as_deref()
            .and_then(|t| self.table.mesh.board_task("p", t).ok());
        if self.table.rt.state != FlowState::Enabled {
            return false;
        }
        let t = &self.table;
        let step = StepIn {
            project: "p",
            flow: &t.flow,
            statement: &t.statement,
            sha256: [1; 32],
            expires_at_ms: u64::MAX,
            team: &t.team,
            review_on: t.review_on,
            reopen_reported: entry.as_ref().is_some_and(super::reported),
            claim_revision: entry.filter(|e| e.owner.is_some()).map(|_| 7),
            reach: Reach::Machine("n"),
            now_ms: t.now,
            held_elsewhere: &[],
            away_ms: 0,
            hands: None,
        };
        let decided = decide(
            &step,
            &t.rt,
            &t.mesh,
            &mut || Some([5; 16]),
            &mut Vec::new(),
        );
        self.gap(&decided);
        // Rule 2: what the person accepted, or an agent finished on a board without Review, is not the flow's to move.
        let decided_by_person = |w: &Self| {
            w.table.mesh.board_task("p", "t-1").is_ok_and(|e| {
                e.fields.as_ref().is_some_and(|f| f.archived)
                    || match e.status {
                        TaskStatus::Review => true,
                        TaskStatus::Done => w.table.review_on || e.owner.is_none(),
                        _ => false,
                    }
            })
        };
        match decided {
            Decision::Wait => return false,
            Decision::Write(w) => {
                let returned = self.table.mesh.board_task("p", "t-1").is_ok_and(|e| {
                    e.review
                        .is_some_and(|r| r.metadata.state() != v1::TaskReviewState::Pending)
                });
                if self.table.review_on
                    && !returned
                    && w.taken.iter().any(|t| t.why == StepWord::Returned)
                {
                    self.fault(READ_AS_RETURN, String::new());
                }
                if let Some(t) = w.taken.iter().find(|t| !self.true_word(t.why)) {
                    self.fault(
                        "11 a word of the history that is not so",
                        format!("{:?}", t.why),
                    );
                }
                if let Some((task, reason)) = &w.set_aside {
                    if let Some(held) = self.held {
                        self.fault("1 held back, moved", format!("{held:?} {reason:?}"));
                    }
                    let before = self.table.card("t-1").0;
                    let theirs = decided_by_person(self);
                    // A reported card is the person's: the board refuses, and the run pauses where it stood.
                    if self.table.mesh.flow_set_aside("p", task, *reason).is_err() {
                        self.table.rt.run.as_mut().unwrap().paused = Some(Pause::Refused);
                        return true;
                    }
                    // A `move` that is drawn, not the Blocked of a run that ends.
                    self.fresh &= w.taken.iter().any(|t| t.why == StepWord::Blocked);
                    if theirs && self.table.card("t-1").0 != before {
                        self.fault("2 decided, moved", String::new());
                    }
                }
                if w.taken.iter().any(|t| t.why == StepWord::Taken) {
                    let e = self.table.mesh.board_task("p", "t-1").ok();
                    let fields = e.and_then(|e| e.fields);
                    if fields.is_some_and(|f| f.released_by == Mesh::FLOW_RELEASER) {
                        self.fault("4 a card the flow blocked is taken", String::new());
                    }
                    // As a give, below.
                    self.table.did.push("run: taken".into());
                }
                for n in &w.notices {
                    self.table.did.push(n.text.clone());
                }
                let blocked = w.taken.iter().any(|t| t.why == StepWord::Blocked);
                if blocked && self.fresh {
                    self.fault(
                        "1 blocked, and the person had just put it in To do",
                        String::new(),
                    );
                }
                if blocked && w.notices.len() != 1 {
                    self.fault(
                        "5 blocked, leader not told once",
                        w.notices.len().to_string(),
                    );
                }
                for t in &w.taken {
                    if matches!(
                        t.why,
                        StepWord::Moved
                            | StepWord::SetAside
                            | StepWord::Messaged
                            | StepWord::Blocked
                    ) {
                        let step = self.step_of(&t.step_id);
                        self.flow_moved |= matches!(step, Some(at) if at > 0 && matches!(self.drawing[at - 1], Move(..)));
                        self.acted.extend(step);
                    }
                }
                let before = self
                    .table
                    .rt
                    .run
                    .take()
                    .map(|run| run.loops)
                    .unwrap_or_default();
                self.table.rt = w.runtime;
                self.counts(&before);
                if self.table.rt.run.is_none() {
                    if self.acted.is_empty() {
                        let (status, stage, _) = self.table.card("t-1");
                        self.ended_at = Some((status, stage));
                    }
                    self.acted.push(0);
                }
            }
            Decision::MakeReview { mut made, task, .. } => {
                if self.looks {
                    self.fault("6 the person looks, a review asked", String::new());
                }
                let now = self.table.now;
                let id = self.table.mesh.flow_create_review("p", &task, now).unwrap();
                made.review_task = Some(id.as_str().into());
                self.table.rt = made;
            }
            Decision::Give(g) => {
                let run = g.after.run.as_ref().unwrap();
                self.acted
                    .extend(self.step_of(&self.table.flow.steps[run.step].id));
                let to = g.candidates[0].agent.clone();
                let work = g.task == "t-1";
                let (text, tail) = g
                    .note
                    .as_ref()
                    .map_or((false, false), |n| (n.text.is_some(), n.tail.is_some()));
                let gave = Some((run.step, text, tail));
                if self.looks && !work {
                    self.fault("6 the person looks, a review given", String::new());
                }
                if work {
                    if let Some(held) = self.held {
                        self.fault("1 held back, given", format!("{held:?} to {}", to.as_str()));
                    }
                }
                // Every one of the slot busy: the give waits.
                if self.table.mesh.claimed_task(&to).is_some() {
                    self.busy = true;
                    return false;
                }
                // A report nobody decided goes back after a no to it (Amendment F); the board refuses to take any other.
                let sent_back = g.reopen && self.table.review_on;
                let theirs = work && !sent_back && decided_by_person(self);
                self.fresh &= !work;
                self.own &= !work;
                // What was sent before says nothing of this give.
                let what = if work { "run: given" } else { "run: review" };
                self.table.did.push(what.into());
                let t = &mut self.table;
                if g.reopen {
                    t.reopen(&g.task);
                }
                let refused =
                    t.rt.review_task
                        .clone()
                        .filter(|r| t.mesh.flow_refused_review("p", r, &g.task).is_some());
                t.rt = t.kept(g.after);
                if t.mesh
                    .flow_dispatch("p", &to, &g.task, None, None, None)
                    .is_err()
                {
                    // A card somebody has, a decided one, or a reviewer that had the work: the board refuses, and the run says so.
                    t.rt.run.as_mut().unwrap().paused = Some(Pause::Refused);
                } else if theirs {
                    self.fault("2 decided, given", String::new());
                } else if let Some(review) = refused {
                    let edit = Edit::Archive(BoardTaskArchive {
                        task_id: review,
                        archived: true,
                    });
                    t.mesh
                        .edit_board("p", Mesh::FLOW_RELEASER, edit, t.now)
                        .unwrap();
                }
                self.table.rt.given_agent = Some(to.as_str().into());
                self.gave[usize::from(!work)] = gave;
            }
            Decision::Check(c) => {
                if self.looks {
                    self.fault("6 the person looks, a check sent", String::new());
                }
                if self.held.is_some() {
                    self.fault("1 held back, checked", String::new());
                }
                self.table.rt = c.after;
                self.acted.extend(self.at());
            }
        }
        true
    }

    /// Passes until nothing changes, then the rules on a state at rest.
    fn rest(&mut self, drawn: Option<(P, usize)>) {
        self.table.did.clear();
        self.acted.clear();
        self.ended_at = None;
        let mut passes = 0;
        while self.pass() {
            passes += 1;
            if passes > 60 {
                return self.fault("4 never comes to rest", String::new());
            }
        }
        // The same card again with no new word of a person or an agent: a flow that does so goes on until its tasks are used up.
        let taken = self.table.did.iter().filter(|d| *d == "run: taken").count();
        if taken > 1 {
            self.fault("1 taken twice for one word", String::new());
        }
        let ways = self.drawing.iter().flat_map(|s| s.edges());
        let ways = 1 + ways
            .filter(|to| *to > 0 && matches!(self.drawing[to - 1], Give(..)))
            .count();
        let gives = self.table.did.split(|d| d == "run: taken");
        let gives = gives.map(|run| run.iter().filter(|d| *d == "run: given").count());
        if gives.max().unwrap_or(0) > ways * self.words {
            self.fault("1 given more often than drawn", String::new());
        }
        // The most between two gives: once for each way drawn to it.
        let told = |w: &Self, s: usize| {
            let text = format!("{} (task", name(s));
            let runs = w.table.did.split(|d| d.starts_with("run: "));
            let sent = |run: &[String]| run.iter().filter(|d| d.starts_with(&text)).count();
            runs.map(sent).max().unwrap_or(0)
        };
        for (i, s) in self.drawing.iter().enumerate() {
            let ways = self.drawing.iter().flat_map(|s| s.edges());
            let ways = ways.filter(|to| *to == i + 1).count();
            if matches!(s, Tell(_)) && told(self, i + 1) > ways * self.words {
                self.fault("4 a message sent twice", name(i + 1));
            }
        }
        // Rule 4: a press takes the way that is drawn for it.
        if let Some((press, to)) = drawn {
            // Work the person sent to Review gets no check and no reviewer, and a give of the card its agent holds changes nothing.
            let work = self.entry(WORK);
            let by_hand = self.by_hand();
            let held = work
                .as_ref()
                .is_some_and(|e| e.status == TaskStatus::Claimed);
            // An open card is the flow's to go on with while it stands in To do, where the flow took it; out of there it is the person's.
            let in_to_do = self.ended_at == Some((TaskStatus::Open, TODO));
            let put_out = matches!(self.ended_at, Some((TaskStatus::Open, _)))
                && !in_to_do
                && !self.flow_moved;
            let left_out = |s| match s {
                Check(..) => by_hand,
                Give(..) => by_hand || held,
                _ => false,
            };
            let first = self.acted.first().copied().or(self.at());
            let drawn = first.is_some_and(|f| firsts(self.drawing, to, left_out).contains(&f));
            // Paused it stands for all to see. Returned with no way that gives or moves the card, it is the person's in the Backlog.
            let theirs = first == Some(0)
                && (self.held.is_some() || put_out)
                && !matches!(to.checked_sub(1).map(|i| self.drawing[i]), Some(Tell(_)));
            let left = first == Some(0)
                && in_to_do
                && matches!(press, Leaves(WORK) | SaysNo(WORK) | TimeGoes)
                && firsts(self.drawing, to, left_out)
                    .iter()
                    .any(|at| *at > 0 && matches!(self.drawing[at - 1], Ask(..) | Decided(_)));
            if left && self.held.is_none() {
                self.fault(READ_AS_RETURN, String::new());
            } else if !(drawn || theirs || self.paused()) {
                let first = first.map_or("nothing".into(), name);
                self.fault(
                    "4 the drawn way is not taken",
                    format!("to {}, but {first}", name(to)),
                );
            }
        }
        if let Some(owed) = self.owed.take() {
            self.paid(owed);
        }
        self.at_rest();
        // A flow that is stopped has read none of them yet.
        self.words = if self.table.rt.state == FlowState::Enabled {
            1
        } else {
            self.words + 1
        };
    }

    fn at_rest(&mut self) {
        let work = self.table.mesh.board_task("p", "t-1").ok();
        let archived = |e: &crate::broker::TaskEntry| e.fields.as_ref().is_some_and(|f| f.archived);
        let status = work.as_ref().filter(|e| !archived(e)).map(|e| e.status);
        let review = self
            .table
            .rt
            .review_task
            .clone()
            .and_then(|r| self.table.mesh.board_task("p", &r).ok());
        let review_held = review
            .as_ref()
            .is_some_and(|e| e.status == TaskStatus::Claimed);
        // Rule 3. On a board without Review a reviewer keeps the card while the person opens the work again; an agent may take it by itself.
        if self.table.review_on && !self.own && status == Some(TaskStatus::Claimed) && review_held {
            self.fault("3 the work and its review both out", String::new());
        }
        // Rule 5.
        if !self.paused() {
            if let Some(run) = self.table.rt.run.clone() {
                let at = self.at().unwrap_or(0);
                let timed = matches!(
                    (at.checked_sub(1).map(|i| self.drawing[i]), &run.phase),
                    (
                        Some(Reported(_, _, Some(_)) | GivenBack(_, Some(_))),
                        Phase::Waiting { .. }
                    )
                );
                let held = match run.given_to {
                    Holder::Task => status == Some(TaskStatus::Claimed),
                    Holder::Review => review_held,
                };
                let decides = at > 0
                    && matches!(self.drawing[at - 1], Ask(..) | Decided(_))
                    && matches!(status, Some(TaskStatus::Review | TaskStatus::Claimed));
                let gives = at > 0 && matches!(self.drawing[at - 1], Give(..));
                let checks = matches!(run.phase, Phase::CheckSent { .. });
                if !(timed || held || decides || gives || checks || self.busy) {
                    self.fault(
                        "5 stands still with no cause",
                        format!(
                            "{:?} at {}, for {:?}: the work is {status:?}, its review {:?}",
                            at.checked_sub(1).map(|i| self.drawing[i]),
                            name(at),
                            run.given_to,
                            review.map(|e| e.status)
                        ),
                    );
                }
            } else if status == Some(TaskStatus::Open) {
                let (_, stage, reason) = self.table.card("t-1");
                let skipped = self.table.rt.stopped.iter().any(|t| t == "t-1");
                if stage == TODO && reason.is_empty() && !skipped {
                    self.fault("5 a To do card is not taken", String::new());
                }
            }
        }
        // A review card nobody holds is closed once the person decided the work.
        let decided = work.as_ref().is_some_and(|e| {
            e.review
                .as_ref()
                .is_some_and(|r| r.metadata.state() != v1::TaskReviewState::Pending)
        });
        if decided {
            if let Some(e) = self.entry(REVIEW) {
                let silent = e
                    .fields
                    .as_ref()
                    .is_none_or(|f| f.release_reason.is_empty());
                if e.status == TaskStatus::Open && silent {
                    self.fault("8 a review nobody needs lies open", String::new());
                }
            }
        }
        // Rule 6.
        let mut kept = self.table.rt.clone();
        if let Some(run) = kept.run.as_mut() {
            run.lose_check();
        }
        let stored = crate::flow_store::store_runtime(&self.table.rt);
        let mut read = crate::flow_store::restore_runtime([1; 32], self.table.rt.state, stored);
        // What the board keeps beside it.
        if let (Some(rt), Some(said)) = (&mut read, self.table.rt.said_of_report()) {
            rt.read_of_report(&said);
        }
        if read != Some(kept) {
            self.fault("6 read back otherwise", String::new());
        }
    }

    /// What tells two states apart: all but numbers that only grow.
    fn key(&self) -> String {
        let mut out = String::new();
        let rt = &self.table.rt;
        write!(
            out,
            "{:?}{:?}{:?}{:?}",
            (
                self.held,
                self.fresh,
                self.own,
                self.flow_moved,
                self.looks,
                self.reopened,
                self.gave,
                self.unseen
            ),
            rt.state,
            rt.task,
            rt.stopped
        )
        .unwrap();
        write!(
            out,
            "{:?}{:?}{}",
            rt.given_agent, rt.review_task, rt.used.next_take
        )
        .unwrap();
        let mut since = 0;
        let seen = rt.run.as_ref().map_or(0, |r| r.seen);
        if let Some(r) = &rt.run {
            let phase = match &r.phase {
                Phase::At => 0,
                Phase::Given { at_ms, .. } => {
                    since = *at_ms;
                    1
                }
                Phase::CheckSent { at_ms, .. } => {
                    since = *at_ms;
                    2
                }
                Phase::Waiting { since_ms } => {
                    since = *since_ms;
                    3
                }
                Phase::Blocking => 4,
                Phase::Ended(_) => 5,
            };
            write!(
                out,
                "{}/{phase}{:?}{:?}{}{:?}",
                r.step, r.paused, r.loops, r.sent_back, r.given_to
            )
            .unwrap();
        }
        for n in 1..12 {
            let Ok(e) = self.table.mesh.board_task("p", &format!("t-{n}")) else {
                break;
            };
            write!(out, "|{:?}{:?}", e.status, e.owner).unwrap();
            if let Some(f) = &e.fields {
                write!(
                    out,
                    "{}{}{}{}",
                    f.stage, f.archived, f.release_reason, f.released_by
                )
                .unwrap();
            }
            if let Some(r) = &e.review {
                let m = &r.metadata;
                write!(
                    out,
                    "{}{}{}{}",
                    m.state,
                    m.reported_by_user_id,
                    m.decided_at_ms >= since,
                    // Whether the run knows this report: a decision on one it does not know is no word to it.
                    m.report_revision > seen
                )
                .unwrap();
            }
        }
        out
    }
}

/// How often a fault was seen, and the smallest drawing (with Review or without, and how often a way back is gone) and
/// order that show it.
type Example = (usize, Drawing, (bool, u8), Vec<P>);

#[derive(Default)]
struct Seen {
    flows: usize,
    states: usize,
    presses: usize,
    /// By rule and what it says.
    faults: BTreeMap<(&'static str, String), Example>,
    /// The lines for `AGORA_FLOW_OUT`, when it is set.
    write_out: bool,
    out: String,
}

/// How unlike a flow somebody would draw: a step that leads to itself, a give nothing waits for, a wait with no give before it.
fn odd(d: &Drawing) -> usize {
    let mut n = 0;
    for (i, s) in d.iter().enumerate() {
        n += s.edges().iter().filter(|to| **to == i + 1).count();
        n += usize::from(
            matches!(s, Give(_, to) if *to == 0 || !matches!(d[to - 1], Reported(..) | GivenBack(..) | Tell(..))),
        );
        n += usize::from(matches!(
            s,
            Reported(_, Some(0), _) | Reported(_, _, Some(0))
        ));
        // Work sent back to a wait, with no give on the way.
        let back = match *s {
            Reported(_, back, _) => back,
            GivenBack(to, _) | Decided(to) | Check(_, to) => Some(to),
            Ask(_, returned) => returned,
            _ => None,
        };
        n += usize::from(back.is_some_and(|to| {
            to != 0 && matches!(d[to - 1], Reported(..) | GivenBack(..) | Check(..))
        }));
    }
    n
}

impl Seen {
    /// Every fault as a line of `AGORA_FLOW_OUT`.
    fn write(&mut self, d: &Drawing, on: (bool, u8), order: &[P], faults: &[Fault]) {
        if self.write_out {
            for (rule, what) in faults {
                writeln!(self.out, "{rule}|{what}|{}|{}|{d:?}|{order:?}", on.0, on.1).unwrap();
            }
        }
    }

    fn found(&mut self, d: &Drawing, on: (bool, u8), order: &[P], faults: &[Fault]) {
        for (rule, what) in faults {
            let new = (1, d.clone(), on, order.to_vec());
            let e = self.faults.entry((rule, what.clone()));
            e.and_modify(|(n, old, o, p)| {
                *n += 1;
                if (odd(d), d.len(), order.len()) < (odd(old), old.len(), p.len()) {
                    (*old, *o, *p) = (d.clone(), on, order.to_vec());
                }
            })
            .or_insert(new);
        }
    }

    fn join(&mut self, other: Seen) {
        self.out += &other.out;
        self.flows += other.flows;
        self.states += other.states;
        self.presses += other.presses;
        for ((rule, what), (n, d, on, order)) in other.faults {
            self.found(&d, on, &order, &[(rule, what.clone())]);
            if let Some(e) = self.faults.get_mut(&(rule, what)) {
                e.0 += n - 1;
            }
        }
    }
}

/// The table of a drawing, or `None` when a board refuses it.
fn table(d: &Drawing, review_on: bool, times: u8) -> Option<Table> {
    let text = text_of(d, times);
    let head = |s: &str| {
        let slots: Vec<String> = ["d", "e", "r"]
            .iter()
            .filter(|slot| s.contains(&format!("slot = \"{slot}\"")))
            .map(|slot| format!("\"{slot}\""))
            .collect();
        format!(
            "format = 1\nname = \"f\"\nslots = [{}]\n[[steps]]\nid = \"take\"\nkind = \"take\"\nnext = \"give\"\n{s}",
            slots.join(", ")
        )
    };
    let flow = agora_core::flow::parse(head(&text).as_bytes()).ok()?;
    agora_core::flow_run::runnable_on_node_board(&flow, review_on).ok()?;
    Some(Table::new(review_on, &text))
}

/// Whether a drawing has a way back to a step.
fn goes_back(d: &Drawing) -> bool {
    let back = |(i, s): (usize, &S)| s.edges().iter().any(|to| *to != 0 && *to <= i + 1);
    d.iter().enumerate().any(back)
}

fn explore(d: &Drawing, review_on: bool, times: u8, length: usize, gaps: bool, out: &mut Seen) {
    let Some(table) = table(d, review_on, times) else {
        return;
    };
    out.flows += 1;
    let mut start = World {
        drawing: d,
        table,
        held: None,
        fresh: false,
        own: false,
        flow_moved: false,
        reopened: false,
        looks: false,
        gave: [None; 2],
        unseen: false,
        owed: None,
        busy: false,
        acted: Vec::new(),
        ended_at: None,
        words: 1,
        faults: Vec::new(),
    };
    start.rest(None);
    out.write(d, (review_on, times), &[], &start.faults);
    out.found(d, (review_on, times), &[], &start.faults);
    // The least presses a state was reached with.
    let mut seen = HashMap::from([(start.key(), 0)]);
    let mut todo = std::collections::VecDeque::from([(start, Vec::new())]);
    while let Some((world, order)) = todo.pop_front() {
        out.states += 1;
        let pressed = |order: &[P]| order.iter().filter(|p| !matches!(p, Once | Unseen)).count();
        if pressed(&order) == length {
            continue;
        }
        for press in world.presses() {
            out.presses += 1;
            let mut next = world.again();
            let way = next.drawn_way(press);
            next.press(press);
            let mut order = order.clone();
            order.push(press);
            if gaps && pressed(&order) < length {
                let mut unseen = next.again();
                unseen.unseen = true;
                unseen.words += 1;
                if !unseen.presses().is_empty() {
                    let mut order = order.clone();
                    order.push(Unseen);
                    if seen.insert(unseen.key(), pressed(&order)).is_none() {
                        todo.push_back((unseen, order));
                    }
                }
                let mut once = next.again();
                once.unseen = false;
                once.table.did.clear();
                once.acted.clear();
                // What it says of this one look the way to rest says too.
                once.words += 1;
                if once.pass() && once.faults.is_empty() {
                    let mut order = order.clone();
                    order.push(Once);
                    if seen.insert(once.key(), pressed(&order)).is_none() {
                        todo.push_back((once, order));
                    }
                }
            }
            next.rest(way);
            out.write(d, (review_on, times), &order, &next.faults);
            if !next.faults.is_empty() {
                // What comes after a fault says nothing new.
                out.found(d, (review_on, times), &order, &next.faults);
                continue;
            }
            if seen.insert(next.key(), pressed(&order)).is_none() {
                todo.push_back((next, order));
            }
        }
    }
}

/// Every text of a give and up to `more` steps: each kind, a way on to the step after or to the take, every other way to every step.
fn all_texts(more: usize) -> Vec<Drawing> {
    let mut out = Vec::new();
    for len in 1..=more {
        let n = len + 1;
        let mut drawn: Vec<Drawing> = vec![vec![Give('d', if n > 1 { 2 } else { 0 })]];
        for at in 2..=n {
            let mut nexts = vec![0];
            if at < n {
                nexts.push(at + 1);
            }
            let ways = || (0..=n).map(Some).chain([None]);
            let mut kinds = Vec::new();
            for &next in &nexts {
                kinds.extend([
                    Give('d', next),
                    Give('r', next),
                    Decided(next),
                    Tell(next),
                    Move(false, next),
                    Move(true, next),
                ]);
                for a in ways() {
                    kinds.push(GivenBack(next, a));
                    kinds.push(Ask(next, a));
                    if let Some(a) = a {
                        kinds.push(Check(next, a));
                    }
                    kinds.extend(ways().map(|b| Reported(next, a, b)));
                }
            }
            drawn = drawn
                .iter()
                .flat_map(|d| {
                    kinds.iter().map(move |k| {
                        let mut d = d.clone();
                        d.push(*k);
                        d
                    })
                })
                .collect();
        }
        // All steps reached; the parser says so too, but later.
        out.extend(drawn.into_iter().filter(|d| ahead(d, 1).len() == d.len()));
    }
    out
}

/// Flows longer than the ordinary bound's, looked at each time: what is shipped, and what faults were found in (t-17137, t-17210).
fn drawn_by_hand() -> Vec<Drawing> {
    vec![
        // The shipped one: work, tests, a review, the person.
        vec![
            Give('d', 2),
            Reported(3, None, None),
            Check(4, 1),
            Give('r', 5),
            Reported(6, Some(1), None),
            Ask(0, Some(1)),
        ],
        // Shipped too: a reviewer's no is the leader's, with and without the tests.
        vec![
            Give('d', 2),
            Reported(3, None, None),
            Check(4, 1),
            Give('r', 5),
            Reported(6, None, None),
            Ask(0, Some(1)),
        ],
        vec![
            Give('d', 2),
            Reported(3, None, None),
            Give('r', 4),
            Reported(5, None, None),
            Ask(0, Some(1)),
        ],
        // A check that sends back when it passes, on purpose.
        vec![Give('d', 2), Reported(3, None, None), Check(1, 0)],
        vec![
            Give('d', 2),
            Reported(3, Some(4), None),
            Ask(0, Some(1)),
            Tell(3),
        ],
        vec![
            Give('d', 2),
            Reported(3, None, Some(4)),
            Ask(0, None),
            Tell(2),
        ],
        vec![
            Give('d', 2),
            GivenBack(3, Some(4)),
            Move(true, 0),
            Decided(1),
        ],
    ]
}

#[test]
fn every_small_flow_keeps_the_rules() {
    let number = |key: &str, or: usize| {
        std::env::var(key)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(or)
    };
    let (steps, length) = (
        number("AGORA_FLOW_STEPS", 2),
        number("AGORA_FLOW_PRESSES", 4),
    );
    // Two steps after the give in every way; a third (AGORA_FLOW_STEPS=3, under a minute on eight cores) only as somebody might draw it.
    let mut drawings = all_texts(steps);
    drawings.retain(|d| {
        odd(d)
            <= if steps > 2 && d.len() <= 3 {
                9
            } else {
                usize::from(d.len() <= 3)
            }
    });
    drawings.extend(drawn_by_hand());
    let began = std::time::Instant::now();
    let threads = number("AGORA_FLOW_THREADS", 4);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let out = std::env::var_os("AGORA_FLOW_OUT");
    let gaps = number("AGORA_FLOW_GAPS", 1) > 0;
    let mut all = Seen::default();
    std::thread::scope(|s| {
        let hands: Vec<_> = (0..threads)
            .map(|_| {
                s.spawn(|| {
                    let mut seen = Seen {
                        write_out: out.is_some(),
                        ..Seen::default()
                    };
                    loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(d) = drawings.get(i) else {
                            return seen;
                        };
                        for review_on in [true, false] {
                            explore(d, review_on, 1, length, gaps, &mut seen);
                            if goes_back(d) {
                                explore(d, review_on, 2, length, gaps, &mut seen);
                            }
                        }
                    }
                })
            })
            .collect();
        for h in hands {
            all.join(h.join().unwrap());
        }
    });
    if let Some(out) = &out {
        std::fs::write(out, &all.out).unwrap();
    }
    println!(
        "{} texts, {} flows, {} states, {} presses, {:?}",
        drawings.len(),
        all.flows,
        all.states,
        all.presses,
        began.elapsed()
    );
    for ((rule, what), (n, d, on, order)) in &all.faults {
        println!(
            "{rule}: {what} ({n} times)\n   review {} max {} odd {} {d:?}\n   {order:?}",
            on.0,
            on.1,
            odd(d)
        );
    }
    assert!(all.faults.is_empty(), "{} kinds of fault", all.faults.len());
}

/// Plays the lines `AGORA_FLOW_OUT` wrote, for `scripts/flow-compare.mjs`: a state is reached by many orders and kept once, so a fault of a
/// change that its release seems not to have may be one it has by another order.
#[test]
#[ignore = "needs AGORA_FLOW_PLAY"]
fn faults_of_a_file_are_there() {
    let lines = std::fs::read_to_string(std::env::var_os("AGORA_FLOW_PLAY").unwrap()).unwrap();
    let steps = std::env::var("AGORA_FLOW_STEPS").map_or(2, |v| v.parse().unwrap());
    let drawings: HashMap<String, Drawing> = all_texts(steps)
        .into_iter()
        .chain(drawn_by_hand())
        .map(|d| (format!("{d:?}"), d))
        .collect();
    for line in lines.lines() {
        let part: Vec<&str> = line.split('|').collect();
        let d = &drawings[part[4]];
        let mut w = World {
            drawing: d,
            table: table(d, part[2] == "true", part[3].parse().unwrap()).unwrap(),
            held: None,
            fresh: false,
            own: false,
            flow_moved: false,
            reopened: false,
            looks: false,
            gave: [None; 2],
            unseen: false,
            owed: None,
            busy: false,
            acted: Vec::new(),
            ended_at: None,
            words: 1,
            faults: Vec::new(),
        };
        w.rest(None);
        let order = part[5].trim_matches(['[', ']']);
        let names: Vec<&str> = order.split(", ").filter(|p| !p.is_empty()).collect();
        let all = names.iter().enumerate().all(|(i, name)| {
            if matches!(*name, "Once" | "Unseen") {
                return true;
            }
            let mut presses = w.presses().into_iter();
            let Some(press) = presses.find(|p| format!("{p:?}") == *name) else {
                return false;
            };
            w.faults.clear();
            w.busy = false;
            let way = w.drawn_way(press);
            w.press(press);
            if names.get(i + 1) == Some(&"Unseen") {
                w.unseen = true;
                w.words += 1;
            } else if names.get(i + 1) == Some(&"Once") {
                w.table.did.clear();
                w.words += 1;
                w.pass();
            } else {
                w.rest(way);
            }
            true
        });
        if !all || !w.faults.iter().any(|(rule, _)| *rule == part[0]) {
            println!("NOT THERE {line}");
        }
    }
}
