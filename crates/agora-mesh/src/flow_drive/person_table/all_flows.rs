//! t-17192: every small flow against every order of presses, checked by a few plain rules.
//!
//! The rules are sentences of docs/specs/flows.md. What a drawing allows is told here by a walk of the test's own over the steps, not by the
//! runner's helpers, so that a fault in those is seen. From every state at rest each press that is possible there is tried, and a state seen
//! before with as many presses left is not looked at again: all orders up to a length, no sample, no seed. A fault is printed with the
//! smallest flow and the shortest order that show it.
//!
//! A change of `flow_run.rs` or `flow_drive.rs` is ready when this test, with `AGORA_FLOW_STEPS=3`, was run on it and on the release before,
//! with every fault of both written out and compared one by one, and the change shows none that the release does not have.
//!
//! `AGORA_FLOW_STEPS` and `AGORA_FLOW_PRESSES` set a larger bound, `AGORA_FLOW_THREADS` the threads.
//!
//! Not seen here: what a node and a hub do around a pass (carrying a give, a prompt that does not arrive, rates, restarts between two writes),
//! labels, two cards at once, and a flow that takes from Blocked.
use super::*;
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

fn name(at: usize) -> String {
    match at {
        0 => "take".into(),
        1 => "give".into(),
        n => format!("s{n}"),
    }
}

fn text_of(d: &Drawing) -> String {
    let mut out = String::new();
    for (i, s) in d.iter().enumerate() {
        let at = i + 1;
        // A way back is gone once, so that what comes after the last time is reached too.
        let to = |to: usize| {
            if to != 0 && to <= at {
                format!("{{ to = \"{}\", max = 1 }}", name(to))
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
}
use P::*;

/// Why nobody may be given the work, or `None`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Held {
    TakenBack,
    Returned,
    PutAside,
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
    faults: Vec<(&'static str, String)>,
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
        let id = self.table.flow.steps[run.step].id.trim_end_matches('b');
        (0..=self.drawing.len()).find(|n| name(*n) == id)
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

    fn presses(&self) -> Vec<P> {
        let mut out = Vec::new();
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
                    let kept = keeps_for_its_give(&t.flow, &t.rt, "t-1", || true);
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

    /// The step whose message the press must send, when the drawing leads there at once and nobody else had a word since the give.
    fn must_tell(&self, press: P) -> Option<usize> {
        let returned = self
            .entry(WORK)
            .is_some_and(|e| e.status == TaskStatus::Open);
        if self.paused()
            || self.held.is_some()
            || (returned && matches!(press, Passes | Fails | TimeGoes))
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
            (Reported(_, _, Some(t)) | GivenBack(_, Some(t)), TimeGoes) => t,
            (Check(t, _), Passes) => t,
            (Check(_, f), Fails) => f,
            (Ask(n, _), Accepts) if waits => n,
            (Ask(_, Some(r)), Returns) if waits => r,
            _ => return None,
        };
        // A way back may be used up; then the drawing's `exhausted` counts.
        (to > at && matches!(self.drawing[to - 1], Tell(_))).then_some(to)
    }

    fn press(&mut self, press: P) {
        let drawn = self.way_for(press);
        let review = matches!(
            press,
            Reports(REVIEW)
                | SaysNo(REVIEW)
                | Leaves(REVIEW)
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
            self.own = press == Takes;
        }
        match press {
            Reports(_) => {
                t.mesh.task_complete(&by.unwrap(), &id, "done").unwrap();
            }
            SaysNo(_) => t.mesh.give_back(&by.unwrap(), &id, "cannot").unwrap(),
            Leaves(_) => assert!(t.mesh.task_release(&by.unwrap(), &id)),
            Takes => {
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
                    t.rt.take_again("t-1");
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
                    t.rt.take_again("t-1");
                }
            }
            Passes | Fails => t.answer(press == Passes),
            TimeGoes => t.now += 120_000,
            StopsFlow => t.rt.move_to(FlowState::Stopped),
            StartsFlow => {
                let mut rt = FlowRuntime::enabled_again([1; 32], Some(&t.rt));
                rt.give_again(&t.flow, &t.mesh, "p");
                t.rt = rt;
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
            reopen_reported: !t.review_on
                && entry
                    .as_ref()
                    .is_some_and(|e| e.status == TaskStatus::Done && e.owner.is_some()),
            claim_revision: entry.filter(|e| e.owner.is_some()).map(|_| 7),
            reach: Reach::Machine("n"),
            now_ms: t.now,
            held_elsewhere: &[],
            away_ms: 0,
        };
        let decided = decide(
            &step,
            &t.rt,
            &t.mesh,
            &mut || Some([5; 16]),
            &mut Vec::new(),
        );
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
                    self.fault(
                        "9 read as the person's Return, and they returned nothing",
                        String::new(),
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
                self.table.rt = w.runtime;
            }
            Decision::MakeReview { mut made, task, .. } => {
                let now = self.table.now;
                let id = self.table.mesh.flow_create_review("p", &task, now).unwrap();
                made.review_task = Some(id.as_str().into());
                self.table.rt = made;
            }
            Decision::Give(g) => {
                let to = g.candidates[0].agent.clone();
                let work = g.task == "t-1";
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
                let theirs = work && decided_by_person(self);
                self.fresh &= !work;
                self.own &= !work;
                // What was sent before says nothing of this give.
                let what = if work { "run: given" } else { "run: review" };
                self.table.did.push(what.into());
                let t = &mut self.table;
                if g.reopen {
                    let reopen = Edit::Reopen(BoardTaskReopen {
                        task_id: g.task.clone(),
                        stage: TODO,
                    });
                    t.mesh
                        .edit_board("p", Mesh::FLOW_RELEASER, reopen, t.now)
                        .unwrap();
                }
                let refused =
                    t.rt.review_task
                        .clone()
                        .filter(|r| t.mesh.flow_refused_review("p", r, &g.task).is_some());
                t.rt = g.after;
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
            }
            Decision::Check(c) => {
                if self.held.is_some() {
                    self.fault("1 held back, checked", String::new());
                }
                self.table.rt = c.after;
            }
        }
        true
    }

    /// Passes until nothing changes, then the rules on a state at rest.
    fn rest(&mut self, must_tell: Option<usize>) {
        self.table.did.clear();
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
        if gives.max().unwrap_or(0) > ways {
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
            if matches!(s, Tell(_)) && told(self, i + 1) > ways {
                self.fault("4 a message sent twice", name(i + 1));
            }
        }
        if let Some(s) = must_tell {
            if told(self, s) == 0 {
                self.fault("4 a drawn message not sent", name(s));
            }
        }
        self.at_rest();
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
        if crate::flow_store::restore_runtime([1; 32], self.table.rt.state, stored) != Some(kept) {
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
            (self.held, self.fresh, self.own),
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
                    "{}{}{}",
                    m.state,
                    m.reported_by_user_id,
                    m.decided_at_ms >= since
                )
                .unwrap();
            }
        }
        out
    }
}

/// How often a fault was seen, and the smallest drawing (with Review or without) and order that show it.
type Example = (usize, Drawing, bool, Vec<P>);

#[derive(Default)]
struct Seen {
    flows: usize,
    states: usize,
    presses: usize,
    /// By rule and what it says.
    faults: BTreeMap<(&'static str, String), Example>,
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
    fn found(&mut self, d: &Drawing, on: bool, order: &[P], faults: &[(&'static str, String)]) {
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
fn table(d: &Drawing, review_on: bool) -> Option<Table> {
    let text = text_of(d);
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

fn explore(d: &Drawing, review_on: bool, length: usize, out: &mut Seen) {
    let Some(table) = table(d, review_on) else {
        return;
    };
    out.flows += 1;
    let mut start = World {
        drawing: d,
        table,
        held: None,
        fresh: false,
        own: false,
        busy: false,
        faults: Vec::new(),
    };
    start.rest(None);
    start.faults.retain(|(rule, _)| !known(d, rule));
    out.found(d, review_on, &[], &start.faults);
    // The least presses a state was reached with.
    let mut seen = HashMap::from([(start.key(), 0)]);
    let mut todo = std::collections::VecDeque::from([(start, Vec::new())]);
    while let Some((world, order)) = todo.pop_front() {
        out.states += 1;
        if order.len() == length {
            continue;
        }
        for press in world.presses() {
            out.presses += 1;
            let mut next = World {
                drawing: d,
                table: copy(&world.table),
                held: world.held,
                fresh: world.fresh,
                own: world.own,
                busy: false,
                faults: Vec::new(),
            };
            let tell = next.must_tell(press);
            next.press(press);
            next.rest(tell);
            let mut order = order.clone();
            order.push(press);
            next.faults.retain(|(rule, _)| !known(d, rule));
            if !next.faults.is_empty() {
                // What comes after a fault says nothing new.
                out.found(d, review_on, &order, &next.faults);
                continue;
            }
            if seen.insert(next.key(), order.len()).is_none() {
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

/// The kinds that are known and stand in docs/backlog/follow-ups.md, for flows nobody ships (t-17210). Any other fault is red, and one of these
/// kinds in a flow without the steps named here too.
fn known(d: &Drawing, rule: &str) -> bool {
    let asks = d.iter().any(|s| matches!(s, Ask(..) | Decided(_)));
    // A `timeout` that leads to a later wait: started again there, the run stands at a give that only reported work reaches.
    let waits = |to: usize| to > 0 && matches!(d[to - 1], Reported(..) | GivenBack(..));
    let late = d
        .iter()
        .any(|s| matches!(s, Reported(_, _, Some(to)) if waits(*to)));
    match rule {
        "9 read as the person's Return, and they returned nothing" => asks || late,
        "1 blocked, and the person had just put it in To do" => true,
        "1 taken twice for one word" => d.iter().any(|s| matches!(s, Move(false, _))),
        "5 stands still with no cause" => asks,
        _ => false,
    }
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
    let mut all = Seen::default();
    std::thread::scope(|s| {
        let hands: Vec<_> = (0..threads)
            .map(|_| {
                s.spawn(|| {
                    let mut seen = Seen::default();
                    loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(d) = drawings.get(i) else {
                            return seen;
                        };
                        for review_on in [true, false] {
                            explore(d, review_on, length, &mut seen);
                        }
                    }
                })
            })
            .collect();
        for h in hands {
            all.join(h.join().unwrap());
        }
    });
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
            "{rule}: {what} ({n} times)\n   review {on} odd {} {d:?}\n   {order:?}",
            odd(d)
        );
    }
    assert!(all.faults.is_empty(), "{} kinds of fault", all.faults.len());
}
