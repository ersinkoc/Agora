//! t-17126: what a person does to a card, at every kind of step, in flows people draw themselves too. Each test is a sentence of
//! docs/specs/flows.md.
use super::*;
use crate::broker::{AgentInfo, Limits};
use crate::flow_runs::FlowRuns;
use agora_protocol::v1::{
    board_edit::Edit, BoardTaskArchive, BoardTaskChange, BoardTaskCreate, BoardTaskFinish,
    BoardTaskReopen, TaskFinishTarget, TaskStage,
};

struct Table {
    mesh: Mesh,
    flow: Flow,
    statement: v1::FlowStatement,
    team: TeamState,
    rt: FlowRuntime,
    review_on: bool,
    now: u64,
    /// What the flow did, in order.
    did: Vec<String>,
}

const TODO: i32 = TaskStage::Todo as i32;

impl Table {
    /// One To do card, `steps` after a take, the slots `d` (agent a), `e` (agent b) and `r` (agent c).
    fn new(review_on: bool, steps: &str) -> Self {
        let text = format!(
            "format = 1\nname = \"f\"\nslots = [\"d\", \"e\", \"r\"]\n[[steps]]\nid = \"take\"\nkind = \"take\"\nnext = \"give\"\n{steps}"
        );
        let mut text = text;
        for slot in ["d", "e", "r"] {
            if !text.contains(&format!("slot = \"{slot}\"")) {
                text = text
                    .replace(&format!("\"{slot}\", "), "")
                    .replace(&format!(", \"{slot}\"]"), "]");
            }
        }
        let flow = agora_core::flow::parse(text.as_bytes()).unwrap_or_else(|e| panic!("{e:?}"));
        agora_core::flow_run::runnable(&flow, review_on).unwrap();
        let mut mesh = Mesh::new(Limits::default());
        if review_on {
            mesh.enable_review("p");
        }
        let mut team = TeamState::default();
        let mut bindings = Vec::new();
        for (at, (name, slot)) in [("a", "d"), ("b", "e"), ("c", "r")].into_iter().enumerate() {
            mesh.register(AgentInfo {
                id: AgentId::new(name),
                kind: "fixture".into(),
                node: "n".into(),
                project: "p".into(),
                label: name.into(),
                worktree: String::new(),
                state: "idle".into(),
            });
            let identity = AgentIdentity {
                node: NodeId::new("n"),
                agent: AgentId::new(name),
                first_run: RunId::new([at as u8 + 1; 16]),
            };
            let role = [Role::Developer, Role::Reviewer, Role::Communications][at];
            crate::broker::team::set_role(&mut team, at as u64, &identity, Some(role), None)
                .unwrap();
            let role = [
                v1::TeamRole::Developer,
                v1::TeamRole::Reviewer,
                v1::TeamRole::Communications,
            ][at];
            bindings.push(v1::FlowRoleBinding {
                slot: slot.into(),
                to: Some(To::Role(role as i32)),
            });
        }
        let leader = AgentIdentity {
            node: NodeId::new("n"),
            agent: AgentId::new("lead"),
            first_run: RunId::new([9; 16]),
        };
        let run = crate::broker::team::ProvenRun {
            identity: leader.clone(),
            run: RunId::new([8; 16]),
        };
        crate::broker::team::set_role(&mut team, 3, &leader, Some(Role::Leader), Some(&run))
            .unwrap();
        let create = Edit::Create(BoardTaskCreate {
            title: "work".into(),
            stage: TODO,
            ..Default::default()
        });
        mesh.edit_board("p", "owner", create, 1).unwrap();
        let statement = v1::FlowStatement {
            name: "f".into(),
            bindings,
            // As a signed one has it: what a card shows is read from the text.
            flow: text.into_bytes(),
            ..Default::default()
        };
        let rt = FlowRuntime::enabled([1; 32]);
        Self {
            mesh,
            flow,
            statement,
            team,
            rt,
            review_on,
            now: 1000,
            did: Vec::new(),
        }
    }

    /// What a board has after the step to `after`: it keeps [`FlowRuns`], which with one card in hand must change nothing of it.
    fn kept(&self, after: FlowRuntime) -> FlowRuntime {
        let runs = FlowRuns::from(self.rt.clone());
        let kept = runs.step(&self.rt, &after).unwrap().rows();
        assert_eq!(kept, [after]);
        kept.into_iter().next().unwrap()
    }

    /// `change` of the runtime, and `same` of what a board keeps, must say one thing.
    fn both<T>(
        &mut self,
        change: impl FnOnce(&mut FlowRuntime) -> T,
        same: impl FnOnce(&mut FlowRuns),
    ) -> T {
        let mut runs = FlowRuns::from(self.rt.clone());
        same(&mut runs);
        let out = change(&mut self.rt);
        assert_eq!(runs.rows(), std::slice::from_ref(&self.rt));
        out
    }

    fn pass(&mut self) -> bool {
        self.now += 1000;
        let entry = self
            .rt
            .task
            .as_deref()
            .and_then(|t| self.mesh.board_task("p", t).ok());
        let step = StepIn {
            project: "p",
            flow: &self.flow,
            statement: &self.statement,
            sha256: [1; 32],
            expires_at_ms: u64::MAX,
            team: &self.team,
            review_on: self.review_on,
            reopen_reported: entry.as_ref().is_some_and(reported),
            claim_revision: entry.filter(|e| e.owner.is_some()).map(|_| 7),
            reach: Reach::Machine("n"),
            now_ms: self.now,
            held_elsewhere: &[],
            away_ms: 0,
            hands: None,
        };
        let decided = decide(
            &step,
            &self.rt,
            &self.mesh,
            &mut || Some([5; 16]),
            &mut Vec::new(),
        );
        match decided {
            Decision::Wait => return false,
            Decision::Write(w) => {
                if let Some((task, reason)) = &w.set_aside {
                    self.mesh.flow_set_aside("p", task, *reason).unwrap();
                }
                for t in &w.taken {
                    self.did.push(format!(
                        "{} {}",
                        t.step_id,
                        t.history_text().split(" · ").nth(1).unwrap_or("")
                    ));
                }
                self.did
                    .extend(w.notices.iter().map(|n| format!("told: {}", n.text)));
                self.rt = self.kept(w.runtime);
            }
            Decision::MakeReview { mut made, task, .. } => {
                let id = self.mesh.flow_create_review("p", &task, self.now).unwrap();
                self.did.push(format!("made review {}", id.as_str()));
                made.review_task = Some(id.as_str().into());
                self.rt = self.kept(made);
            }
            Decision::Give(g) => {
                let to = g.candidates[0].agent.clone();
                if g.reopen {
                    self.reopen(&g.task);
                }
                self.rt = self.kept(g.after);
                match self.mesh.flow_dispatch("p", &to, &g.task, None, None, None) {
                    Ok(_) => self.did.push(format!("gave {} to {}", g.task, to.as_str())),
                    Err(e) => {
                        self.did.push(format!("give of {} refused: {e:?}", g.task));
                        self.rt.run.as_mut().unwrap().paused = Some(Pause::Refused);
                    }
                }
                self.rt.given_agent = Some(to.as_str().into());
            }
            Decision::Check(c) => {
                self.did.push(format!("check for {}", c.request.agent_id));
                self.rt = self.kept(c.after);
            }
        }
        true
    }

    /// Reported work the flow sends back is open again, as both boards write it in the commit of the give.
    fn reopen(&mut self, task: &str) {
        if self.review_on {
            let report = self.rt.run.as_ref().unwrap().report;
            return self
                .mesh
                .flow_send_back("p", task, report, "f", self.now)
                .unwrap();
        }
        let reopen = Edit::Reopen(BoardTaskReopen {
            task_id: task.into(),
            stage: TODO,
        });
        self.mesh
            .edit_board("p", Mesh::FLOW_RELEASER, reopen, self.now)
            .unwrap();
    }

    fn drive(&mut self) -> &mut Self {
        for _ in 0..40 {
            if !self.pass() {
                break;
            }
        }
        self
    }

    fn answer(&mut self, outcome: bool) {
        let card = self.mesh.board_task("p", "t-1").ok();
        let answer = Checked::Ran {
            outcome,
            tail: None,
        };
        let mut after = self.rt.clone();
        let taken = check_answered(
            &mut after,
            &self.flow,
            &self.statement,
            u64::MAX,
            [5; 16],
            answer,
            card.as_ref(),
            self.now,
        );
        assert!(taken.is_some());
        self.rt = self.kept(after);
    }

    fn at(&self) -> String {
        self.rt.run.as_ref().map_or("-".into(), |r| {
            let paused = r.paused.map_or(String::new(), |p| format!(" paused {p:?}"));
            format!("{}{paused}", self.flow.steps[r.step].id)
        })
    }

    fn card(&self, id: &str) -> (TaskStatus, i32, String) {
        let e = self.mesh.board_task("p", id).unwrap();
        let f = e.fields.unwrap_or_default();
        (e.status, f.stage, f.release_reason)
    }

    fn holder(&self, id: &str) -> Option<AgentId> {
        self.mesh.board_task("p", id).unwrap().owner
    }

    // What the person does, as both boards do it.
    fn take_back(&mut self, id: &str) {
        let kept = keeps_taken_back(&self.flow, &self.rt, id);
        let holder = self.holder(id).unwrap();
        self.mesh.take_back("p", id, &holder).unwrap();
        if !kept {
            self.mesh.to_backlog(&agora_core::TaskId::new(id));
        }
    }

    fn decide(&mut self, id: &str, accept: bool) {
        self.now += 1;
        let kept = !accept && keeps_returned(&self.flow, &self.rt, id);
        let rev = self
            .mesh
            .board_task("p", id)
            .unwrap()
            .review
            .unwrap()
            .metadata
            .report_revision;
        let answer = match accept {
            true => crate::broker::ReviewAnswer::Accept,
            false => crate::broker::ReviewAnswer::Return { note: "" },
        };
        self.mesh
            .review_decide_kept("p", id, rev, "owner", answer, self.now, kept)
            .unwrap();
    }

    fn finish(&mut self, id: &str, target: TaskFinishTarget) {
        if let Some(holder) = self.holder(id) {
            self.mesh.task_release(&holder, id);
        }
        let finish = BoardTaskFinish {
            task_id: id.into(),
            target: target as i32,
            ..Default::default()
        };
        self.mesh
            .edit_board("p", "owner", Edit::Finish(finish), self.now)
            .unwrap();
    }

    fn report(&mut self, by: &str, id: &str) {
        self.mesh
            .task_complete(&AgentId::new(by), id, "done")
            .unwrap();
    }

    fn since(&mut self) {
        self.did.clear();
    }
}

/// Whether an agent reported the card: the writer matched it to the run's assignment.
fn reported(e: &crate::broker::TaskEntry) -> bool {
    matches!(e.status, TaskStatus::Done | TaskStatus::Review) && e.owner.is_some()
}

fn step(id: &str, kind: &str, rest: &str) -> String {
    format!("[[steps]]\nid = \"{id}\"\nkind = \"{kind}\"\n{rest}\n")
}
fn give(id: &str, slot: &str, next: &str) -> String {
    step(id, "give", &format!("slot = \"{slot}\"\nnext = \"{next}\""))
}
fn wait(id: &str, rest: &str) -> String {
    step(id, "wait", &format!("for = \"reported\"\n{rest}"))
}
const LAST: &str = "[[steps]]\nid = \"tell\"\nkind = \"message\"\nto = \"d\"\ntext = \"passed\"\nnext = \"take\"\n";

/// The person's take-back at a plain wait: theirs, in the Backlog.
#[test]
fn a_plain_take_back() {
    let mut t = Table::new(
        true,
        &(give("give", "d", "wait") + &wait("wait", "next = \"take\"")),
    );
    t.drive();
    t.take_back("t-1");
    t.drive();
    assert_eq!(
        (t.card("t-1"), t.at()),
        ((TaskStatus::Open, 0, String::new()), "-".into()),
        "{:?}",
        t.did
    );
}

fn asks(steps: &str) -> String {
    give("give", "d", "wait") + &wait("wait", "next = \"ask\"") + steps
}

/// "ask: Accepted takes `next`": also when the person sent the card to Review themselves.
fn accepted(by_hand: bool) -> Table {
    let mut t = Table::new(
        true,
        &(asks(&step("ask", "ask", "for = \"review\"\nnext = \"tell\"")) + LAST),
    );
    t.drive();
    if by_hand {
        t.finish("t-1", TaskFinishTarget::Review);
    } else {
        t.report("a", "t-1");
    }
    t.drive();
    assert_eq!(t.at(), "ask", "{:?}", t.did);
    t.decide("t-1", true);
    t.drive();
    t
}
#[test]
fn an_accept_takes_next() {
    assert!(accepted(false).did.iter().any(|d| d == "tell messaged"));
}
#[test]
fn an_accept_of_work_the_person_sent_to_review_takes_next() {
    let t = accepted(true);
    assert!(t.did.iter().any(|d| d == "tell messaged"), "{:?}", t.did);
}

/// "No flow takes a returned card until the person puts it in To do": a failed check that sends the work to a step of its own.
fn returned_while_checked(own_step: bool, reopen: bool) -> Table {
    let review_on = !reopen;
    let back = if own_step { "fix" } else { "give" };
    let mut steps = String::new();
    if own_step {
        // Earlier in the text, so that the way to it is a back edge.
        steps += &give("fix", "d", "wait-fix");
        steps += &wait("wait-fix", "next = \"tests\"");
    }
    steps += &give("give", "d", "wait");
    steps += &wait("wait", "next = \"tests\"");
    steps += &step("tests", "check", "argv = [\"true\"]\nnext = \"result\"");
    steps += &step(
        "result",
        "branch",
        &format!("if_true = \"take\"\nif_false = \"{back}\""),
    );
    let mut t = Table::new(review_on, &steps);
    t.drive();
    t.report("a", "t-1");
    t.drive();
    assert_eq!(t.at(), "tests", "{:?}", t.did);
    if reopen {
        let edit = Edit::Reopen(BoardTaskReopen {
            task_id: "t-1".into(),
            stage: 0,
        });
        t.mesh.edit_board("p", "owner", edit, t.now).unwrap();
    } else {
        t.decide("t-1", false);
    }
    t.since();
    t.answer(false);
    t.drive();
    t
}
#[test]
fn t18437_decision_while_checked_survives_restart() {
    let steps = format!(
        "{}{}{}{}",
        give("give", "d", "wait"),
        wait("wait", "next = \"tests\""),
        step("tests", "check", "argv = [\"true\"]\nnext = \"result\""),
        step(
            "result",
            "branch",
            "if_true = \"take\"\nif_false = \"give\""
        ),
    );
    for accept in [false, true] {
        let mut t = Table::new(true, &steps);
        t.drive();
        t.report("a", "t-1");
        t.drive();
        assert_eq!(t.at(), "tests", "{:?}", t.did);
        t.decide("t-1", accept);
        let stored = crate::flow_store::store_runtime(&t.rt);
        t.rt =
            crate::flow_store::restore_runtime_keeping_check([1; 32], t.rt.state, stored).unwrap();
        let (_, tasks) = t.mesh.export_tasks();
        let card = tasks
            .iter()
            .find(|c| c.project == "p" && c.id.as_str() == "t-1");
        let taken = settle_restored_check(
            &mut t.rt,
            Some((&t.statement, &t.flow, u64::MAX)),
            card,
            t.now,
        );
        assert_eq!(taken.len(), 1, "accept={accept}");
        assert_eq!(taken[0].why, StepWord::DecidedBefore, "accept={accept}");
        assert_eq!(t.rt.run.as_ref().unwrap().paused, None, "accept={accept}");
    }
    // Without a stored decision, the run still pauses as CheckLost.
    let mut t = Table::new(true, &steps);
    t.drive();
    t.report("a", "t-1");
    t.drive();
    assert_eq!(t.at(), "tests", "{:?}", t.did);
    let stored = crate::flow_store::store_runtime(&t.rt);
    t.rt = crate::flow_store::restore_runtime_keeping_check([1; 32], t.rt.state, stored).unwrap();
    let (_, tasks) = t.mesh.export_tasks();
    let card = tasks
        .iter()
        .find(|c| c.project == "p" && c.id.as_str() == "t-1");
    let taken = settle_restored_check(
        &mut t.rt,
        Some((&t.statement, &t.flow, u64::MAX)),
        card,
        t.now,
    );
    assert!(taken.is_empty());
    let run = t.rt.run.as_ref().unwrap();
    assert_eq!(
        (&run.phase, run.paused),
        (&Phase::At, Some(agora_core::flow_run::Pause::CheckLost))
    );
}

#[test]
fn returned_while_checked_in_a_shipped_flow() {
    for reopen in [false, true] {
        let t = returned_while_checked(false, reopen);
        assert_eq!((t.holder("t-1"), t.card("t-1").1), (None, 0), "{:?}", t.did);
    }
}
#[test]
fn a_card_returned_while_it_is_checked_is_given_to_nobody() {
    let t = returned_while_checked(true, false);
    assert_eq!((t.holder("t-1"), t.card("t-1").1), (None, 0), "{:?}", t.did);
}
#[test]
fn a_done_card_reopened_to_the_backlog_while_it_is_checked_is_given_to_nobody() {
    let t = returned_while_checked(true, true);
    assert_eq!((t.holder("t-1"), t.card("t-1").1), (None, 0), "{:?}", t.did);
}

/// Sent to Review by hand while the agent holds it, and a check comes next: whose folder is looked at.
#[test]
fn no_check_in_the_folder_of_an_agent_that_did_not_report() {
    let steps = give("give", "d", "wait")
        + &wait("wait", "next = \"tests\"")
        + &step("tests", "check", "argv = [\"true\"]\nnext = \"result\"")
        + &step("result", "branch", "if_true = \"ask\"\nif_false = \"give\"")
        + &step("ask", "ask", "for = \"review\"\nnext = \"take\"");
    let mut t = Table::new(true, &steps);
    t.drive();
    t.finish("t-1", TaskFinishTarget::Review);
    t.since();
    t.drive();
    assert!(
        !t.did.iter().any(|d| d.starts_with("check for")),
        "{} {:?}",
        t.at(),
        t.did
    );
}

/// moved out of To do while the card waits for its give, in a step of its own after a return.
#[test]
fn moved_to_the_backlog_before_its_give() {
    let mut t = Table::new(
        true,
        &(give("give", "d", "wait") + &wait("wait", "next = \"take\"")),
    );
    assert!(t.pass());
    assert_eq!(t.at(), "give");
    let edit = Edit::Change(BoardTaskChange {
        task_id: "t-1".into(),
        stage: Some(0),
        ..Default::default()
    });
    t.mesh.edit_board("p", "owner", edit, t.now).unwrap();
    t.drive();
    assert_eq!((t.holder("t-1"), t.at()), (None, "-".into()), "{:?}", t.did);
}

/// Marked done by hand while its agent holds it: the run ends and nobody is told; it never reads as a report.
#[test]
fn marked_done_by_hand_ends_the_run() {
    let steps = give("give", "d", "wait")
        + &wait("wait", "next = \"tests\"")
        + &step("tests", "check", "argv = [\"true\"]\nnext = \"result\"")
        + &step(
            "result",
            "branch",
            "if_true = \"take\"\nif_false = \"take\"",
        );
    for review_on in [true, false] {
        let mut t = Table::new(review_on, &steps);
        t.drive();
        t.finish("t-1", TaskFinishTarget::Done);
        t.since();
        t.drive();
        assert_eq!(
            (t.at().as_str(), t.did.join("; ").as_str()),
            ("-", "wait task_gone")
        );
    }
}

/// Sent to Review by hand before its first give: nobody is asked for a review, and with no `ask` ahead the run ends.
#[test]
fn sent_to_review_before_its_give_goes_to_nobody() {
    let ask = step("ask", "ask", "for = \"review\"\nnext = \"take\"");
    for (next, last, at) in [("take", "", "-"), ("ask", ask.as_str(), "ask")] {
        let steps = give("give", "r", "wait") + &wait("wait", &format!("next = \"{next}\"")) + last;
        let mut t = Table::new(true, &steps);
        assert!(t.pass());
        t.finish("t-1", TaskFinishTarget::Review);
        t.since();
        t.drive();
        assert_eq!(t.at(), at, "{:?}", t.did);
        assert_eq!(
            (t.card("t-1").0, t.holder("t-1")),
            (TaskStatus::Review, None)
        );
        assert!(
            !t.did
                .iter()
                .any(|d| d.contains("gave") || d.contains("made")),
            "{:?}",
            t.did
        );
    }
}

/// Sent to Review by hand with a check and a reviewer ahead: neither is asked. The run stands at the `ask`; an Accept takes its `next`, a
/// Return its `returned` way, and without one the run ends and the card waits in the Backlog.
#[test]
fn work_sent_to_review_waits_at_the_ask_for_the_persons_word() {
    for (returned, accept) in [(true, true), (true, false), (false, false)] {
        let way = if returned {
            "\nreturned = { to = \"give\", max = 3 }"
        } else {
            ""
        };
        let steps = give("give", "d", "wait")
            + &wait("wait", "next = \"tests\"")
            + &step("tests", "check", "argv = [\"true\"]\nnext = \"result\"")
            + &step(
                "result",
                "branch",
                "if_true = \"review\"\nif_false = \"give\"",
            )
            + &give("review", "r", "wait-review")
            + &wait("wait-review", "next = \"ask\"")
            + &step(
                "ask",
                "ask",
                &format!("for = \"review\"\nnext = \"tell\"{way}"),
            )
            + LAST;
        let mut t = Table::new(true, &steps);
        t.drive();
        t.finish("t-1", TaskFinishTarget::Review);
        t.since();
        t.drive();
        assert_eq!(t.at(), "ask", "{:?}", t.did);
        assert_eq!(t.did, ["wait sent_to_review", "tests sent_to_review"]);
        t.since();
        t.decide("t-1", accept);
        t.drive();
        let said = t.did.join("; ");
        match (returned, accept) {
            (_, true) => assert!(said.contains("tell messaged"), "{said}"),
            (true, false) => assert_eq!(t.holder("t-1"), Some(AgentId::new("a")), "{said}"),
            (false, false) => {
                assert_eq!((t.at().as_str(), t.card("t-1").1), ("-", 0), "{said}");
            }
        }
    }
}

/// A report the person returned says nothing of the next round: sent to Review by hand in it, the card is checked nowhere.
#[test]
fn an_older_report_does_not_count_for_a_card_sent_to_review_later() {
    let steps = give("give", "d", "wait")
        + &wait("wait", "next = \"tests\"")
        + &step("tests", "check", "argv = [\"true\"]\nnext = \"result\"")
        + &step("result", "branch", "if_true = \"ask\"\nif_false = \"ask\"")
        + &step(
            "ask",
            "ask",
            "for = \"review\"\nnext = \"take\"\nreturned = { to = \"give\", max = 3 }",
        );
    let mut t = Table::new(true, &steps);
    t.drive();
    t.report("a", "t-1");
    t.drive();
    t.answer(true);
    t.drive();
    t.decide("t-1", false);
    t.drive();
    assert_eq!(t.holder("t-1"), Some(AgentId::new("a")), "{:?}", t.did);
    t.finish("t-1", TaskFinishTarget::Review);
    t.since();
    t.drive();
    assert_eq!(t.did, ["wait sent_to_review", "tests sent_to_review"]);
    assert_eq!(
        (t.at().as_str(), t.card("t-1").0),
        ("ask", TaskStatus::Review)
    );
}

/// The check is on its way for the agent that still holds the card (a wait's time ran out) when the person sends the card to Review:
/// whatever it answers, the card stays in Review for the person.
#[test]
fn a_check_on_its_way_leaves_a_card_sent_to_review_alone() {
    let steps = give("give", "d", "wait")
        + &wait(
            "wait",
            "next = \"tests\"\nseconds = 60\ntimeout = \"tests\"",
        )
        + &step("tests", "check", "argv = [\"true\"]\nnext = \"result\"")
        + &step("result", "branch", "if_true = \"ask\"\nif_false = \"give\"")
        + &step("ask", "ask", "for = \"review\"\nnext = \"take\"");
    for outcome in [true, false] {
        let mut t = Table::new(true, &steps);
        t.drive();
        t.now += 61_000;
        t.drive();
        assert_eq!(t.at(), "tests", "{:?}", t.did);
        t.finish("t-1", TaskFinishTarget::Review);
        t.since();
        t.answer(outcome);
        t.drive();
        // Failed or not: the card is with the person, so it is not sent back to an agent.
        assert_eq!(t.at(), "ask", "{:?}", t.did);
        assert_eq!(
            (t.card("t-1").0, t.holder("t-1")),
            (TaskStatus::Review, None)
        );
    }
}

/// The flow's review card sent to Review by hand while its reviewer holds it: no check runs in that reviewer's folder either.
#[test]
fn a_review_card_sent_to_review_is_not_checked_in_its_reviewers_folder() {
    let steps = give("give", "d", "wait")
        + &wait("wait", "next = \"review\"")
        + &give("review", "r", "wait-review")
        + &wait("wait-review", "next = \"tests\"")
        + &step("tests", "check", "argv = [\"true\"]\nnext = \"result\"")
        + &step(
            "result",
            "branch",
            "if_true = \"take\"\nif_false = \"take\"",
        );
    for by_hand in [false, true] {
        let mut t = Table::new(true, &steps);
        t.drive();
        t.report("a", "t-1");
        t.drive();
        assert_eq!(t.holder("t-2"), Some(AgentId::new("c")), "{:?}", t.did);
        t.since();
        if by_hand {
            t.finish("t-2", TaskFinishTarget::Review);
        } else {
            t.report("c", "t-2");
        }
        t.drive();
        assert_eq!(
            t.did.iter().any(|d| d == "check for c"),
            !by_hand,
            "{:?}",
            t.did
        );
        assert_eq!(t.card("t-1").0, TaskStatus::Review);
    }
}

/// Returned while it is checked, and a way is drawn for a card given back at the step the failed check leads to: that way is not one for a
/// Return.
#[test]
fn a_returned_card_takes_no_way_drawn_for_a_give_back() {
    let steps = give("fix", "d", "wait-fix")
        + &wait("wait-fix", "next = \"tests\"\ngiven_back = \"take\"")
        + &give("give", "d", "wait")
        + &wait("wait", "next = \"tests\"")
        + &step("tests", "check", "argv = [\"true\"]\nnext = \"result\"")
        + &step("result", "branch", "if_true = \"take\"\nif_false = \"fix\"");
    let mut t = Table::new(true, &steps);
    t.drive();
    t.report("a", "t-1");
    t.drive();
    t.decide("t-1", false);
    let stage = t.card("t-1").1;
    t.since();
    t.answer(false);
    t.drive();
    assert_eq!((stage, t.holder("t-1")), (0, None), "{:?}", t.did);
}

/// "It goes to the next step ahead that waits for that decision and takes its way there": a return while the check is out, the
/// check fails, and the flow draws `returned` to another agent.
#[test]
fn a_return_while_the_check_is_out_takes_the_returned_way() {
    let steps = give("give", "d", "wait")
        + &wait("wait", "next = \"tests\"")
        + &step("tests", "check", "argv = [\"true\"]\nnext = \"result\"")
        + &step("result", "branch", "if_true = \"ask\"\nif_false = \"give\"")
        + &step(
            "ask",
            "ask",
            "for = \"review\"\nnext = \"take\"\nreturned = \"other\"",
        )
        + &give("other", "e", "wait-other")
        + &wait("wait-other", "next = \"take\"");
    let mut t = Table::new(true, &steps);
    t.drive();
    t.report("a", "t-1");
    t.drive();
    t.decide("t-1", false);
    t.since();
    t.answer(false);
    t.drive();
    assert_eq!(t.holder("t-1"), Some(AgentId::new("b")), "{:?}", t.did);
}

/// The `next` of a wait for a give-back is a way drawn for one: a card the person takes back goes it when it gives the card on, and then never
/// stood in the Backlog. When it leads to the next take the card is theirs.
#[test]
fn a_take_back_at_a_wait_for_a_give_back() {
    for (next, holder, stage) in [("other", Some(AgentId::new("b")), TODO), ("take", None, 0)] {
        let mut steps = give("give", "d", "wait")
            + &step(
                "wait",
                "wait",
                &format!(
                    "for = \"given_back\"
next = \"{next}\""
                ),
            );
        if next == "other" {
            steps += &give("other", "e", "wait-other");
            steps += &wait("wait-other", "next = \"take\"");
        }
        let mut t = Table::new(true, &steps);
        t.drive();
        t.take_back("t-1");
        assert_eq!(t.card("t-1").1, stage);
        t.drive();
        assert_eq!(t.holder("t-1"), holder, "{:?}", t.did);
    }
}

/// A take-back is no Return: at an ask reached because the time ran out, with the card still at its agent.
fn at_an_ask_by_timeout(returned: &str) -> Table {
    let steps = give("give", "d", "wait")
        + &wait("wait", "seconds = 60\ntimeout = \"ask\"\nnext = \"ask\"")
        + &step(
            "ask",
            "ask",
            &format!("for = \"review\"\nnext = \"take\"{returned}"),
        );
    let mut t = Table::new(true, &steps);
    t.drive();
    t.now += 100_000;
    t.drive();
    assert_eq!(
        (t.at().as_str(), t.holder("t-1")),
        ("ask", Some(AgentId::new("a"))),
        "{:?}",
        t.did
    );
    t.since();
    t.take_back("t-1");
    t.drive();
    t
}

#[test]
fn a_take_back_at_an_ask_is_not_given_again() {
    let t = at_an_ask_by_timeout("\nreturned = \"give\"");
    assert_eq!((t.holder("t-1"), t.card("t-1").1), (None, 0), "{:?}", t.did);
}

#[test]
fn a_take_back_at_an_ask_is_not_called_a_return() {
    let t = at_an_ask_by_timeout("");
    assert!(!t.did.iter().any(|d| d.contains("returned")), "{:?}", t.did);
}

/// A give drawn after the person's Accept can never be made: refused at enable with its step, never for a flow in force.
#[test]
fn a_give_after_an_accept_is_refused_at_enable() {
    use agora_core::flow_run::{give_after_accept, runnable_on_node_board, Unrunnable};
    let ask = |next: &str, more: &str| {
        let rest = format!("for = \"review\"\nnext = \"{next}\"{more}");
        asks(&step("ask", "ask", &rest))
    };
    let after = give("after", "e", "wait-after") + &wait("wait-after", "next = \"take\"");
    let refused = [
        ask("after", "") + &after,
        ask("say", "")
            + "[[steps]]\nid = \"say\"\nkind = \"message\"\nto = \"d\"\ntext = \"x\"\nnext = \"after\"\n"
            + &after,
    ];
    for steps in refused {
        let t = Table::new(true, &steps);
        let step = "after".to_string();
        assert_eq!(
            runnable_on_node_board(&t.flow, true),
            Err(Unrunnable::GiveAccepted { step })
        );
    }
    for steps in [
        ask("take", ""),
        ask("take", "\nreturned = \"after\"") + &after,
    ] {
        assert_eq!(give_after_accept(&Table::new(true, &steps).flow), None);
    }
}

/// The same give where the Accept's `next` is a loop, and the give comes once that is used up. `flowPaths.test.ts` has this flow too.
#[test]
fn a_give_after_an_accept_whose_loop_is_used_up_is_refused_too() {
    let text = "format = 1\nname = \"f\"\nslots = [\"d\"]\n\
        [[steps]]\nid = \"take\"\nkind = \"take\"\nnext = \"msg\"\n\
        [[steps]]\nid = \"msg\"\nkind = \"message\"\nto = \"leader\"\ntext = \"x\"\nnext = \"ask\"\n\
        [[steps]]\nid = \"ask\"\nkind = \"ask\"\nfor = \"review\"\nnext = { to = \"msg\", max = 1, exhausted = \"give\" }\n\
        [[steps]]\nid = \"give\"\nkind = \"give\"\nslot = \"d\"\nnext = \"take\"\n";
    let flow = agora_core::flow::parse(text.as_bytes()).unwrap();
    assert_eq!(agora_core::flow_run::give_after_accept(&flow), Some(3));
}

/// t-17325: a `move` drawn right behind a `give` takes the card from the agent that was just given it, and is refused at enable, with its
/// step's name. One behind a `wait` is not. A flow in force that has one goes on as drawn. `flowPaths.test.ts` has these flows too.
#[test]
fn a_move_right_behind_a_give_is_refused_at_enable() {
    use agora_core::flow_run::{runnable_on_node_board, Unrunnable};
    let aside = |next: &str| {
        let rest = format!("column = \"blocked\"\nnext = \"{next}\"");
        step("aside", "move", &rest)
    };
    let say = "[[steps]]\nid = \"say\"\nkind = \"message\"\nto = \"leader\"\ntext = \"x\"\nnext = \"aside\"\n";
    let refused = [
        give("give", "d", "aside") + &aside("take"),
        give("give", "d", "say") + say + &aside("take"),
        // Also where the give's own way back is used up.
        give("give", "d", "wait")
            + &wait("wait", "next = \"again\"")
            + &step(
                "again",
                "give",
                "slot = \"d\"\nnext = { to = \"give\", max = 1, exhausted = \"aside\" }",
            )
            + &aside("take"),
    ];
    for steps in refused {
        let step = "aside".to_string();
        for review_on in [true, false] {
            assert_eq!(
                runnable_on_node_board(&Table::new(review_on, &steps).flow, review_on),
                Err(Unrunnable::MoveGiven { step: step.clone() })
            );
        }
    }
    let waited = give("give", "d", "wait") + &wait("wait", "next = \"aside\"") + &aside("take");
    let t = Table::new(true, &waited);
    assert_eq!(runnable_on_node_board(&t.flow, true), Ok(()));

    let mut t = Table::new(false, &(give("give", "d", "aside") + &aside("take")));
    t.drive();
    assert_eq!(t.at(), "-", "{:?}", t.did);
    let (status, _, reason) = t.card("t-1");
    assert_eq!((status, reason.as_str()), (TaskStatus::Open, "blocked"));
}

/// "The run goes on in the same pass": a decision at a wait for a give-back that also waits for its time.
#[test]
fn an_accept_at_a_wait_for_a_give_back_is_read_at_once() {
    let steps = give("give", "d", "wait")
        + &step(
            "wait",
            "wait",
            "for = \"given_back\"\nseconds = 3600\ntimeout = \"ask\"\nnext = \"take\"",
        )
        + &step("ask", "ask", "for = \"review\"\nnext = \"tell\"")
        + LAST;
    let mut t = Table::new(true, &steps);
    t.drive();
    t.report("a", "t-1");
    t.decide("t-1", true);
    t.drive();
    assert_eq!(t.at(), "-", "{:?}", t.did);
    assert!(t.did.iter().any(|d| d == "tell messaged"), "{:?}", t.did);
}

fn at_the_reviewer() -> Table {
    let steps = give("give", "d", "wait")
        + &wait("wait", "next = \"review\"")
        + &give("review", "r", "wait-review")
        + &wait("wait-review", "next = \"ask\"")
        + &step("ask", "ask", "for = \"review\"\nnext = \"take\"");
    let mut t = Table::new(true, &steps);
    t.drive();
    t.report("a", "t-1");
    t.drive();
    assert_eq!(
        (t.at().as_str(), t.holder("t-2")),
        ("wait-review", Some(AgentId::new("c"))),
        "{:?}",
        t.did
    );
    t.since();
    t
}

/// The person takes the flow's review card from its reviewer, marks it done, or deletes it: they look at the work themselves. No reviewer is
/// asked again, the leader is told, and the run stands at the `ask`, where their Accept takes `next`.
#[test]
fn the_person_takes_over_the_review() {
    for how in ["take back", "done", "delete"] {
        let mut t = at_the_reviewer();
        match how {
            "done" => t.finish("t-2", TaskFinishTarget::Done),
            _ => t.take_back("t-2"),
        }
        if how == "delete" {
            let edit = Edit::Archive(BoardTaskArchive {
                task_id: "t-2".into(),
                archived: true,
            });
            t.mesh.edit_board("p", "owner", edit, t.now).unwrap();
        }
        t.drive();
        assert_eq!(t.at(), "ask", "{how} {:?}", t.did);
        assert_eq!(
            (t.holder("t-2"), t.card("t-1").0),
            (None, TaskStatus::Review),
            "{how}"
        );
        assert_eq!(t.did[0], "wait-review review_withdrawn", "{how}");
        assert!(
            t.did[1].starts_with("told: The person took over the review"),
            "{how} {:?}",
            t.did
        );
        assert_eq!(t.did.len(), 2, "{how} {:?}", t.did);
        t.decide("t-1", true);
        t.drive();
        assert_eq!(t.at(), "-", "{how} {:?}", t.did);
    }
}

/// A reviewer whose session ends lets the review go without a word: that is no person's take-back, and another give follows.
#[test]
fn a_review_its_agent_left_is_given_again() {
    let mut t = at_the_reviewer();
    assert!(t.mesh.task_release(&AgentId::new("c"), "t-2"));
    t.drive();
    assert_eq!(t.holder("t-2"), Some(AgentId::new("c")), "{:?}", t.did);
}

/// A way that only tells of a take-back or a Return is followed whole, each message of it, and the card stays in the Backlog for the person.
#[test]
fn a_way_of_messages_is_followed_whole_and_the_card_stays_theirs() {
    let say = |id: &str, next: &str| {
        let rest = format!("to = \"leader\"\ntext = \"{id}\"\nnext = \"{next}\"");
        step(id, "message", &rest)
    };
    let steps = give("give", "d", "wait")
        + &wait("wait", "next = \"ask\"\ngiven_back = \"one\"")
        + &step(
            "ask",
            "ask",
            "for = \"review\"\nnext = \"take\"\nreturned = \"one\"",
        )
        + &say("one", "two")
        + &say("two", "take");
    for returned in [false, true] {
        let mut t = Table::new(true, &steps);
        t.drive();
        if returned {
            t.report("a", "t-1");
            t.drive();
            t.since();
            t.decide("t-1", false);
        } else {
            t.since();
            t.take_back("t-1");
        }
        t.drive();
        for said in ["one messaged", "two messaged"] {
            let times = t.did.iter().filter(|d| *d == said).count();
            assert_eq!(times, 1, "{returned} {said} {:?}", t.did);
        }
        assert_eq!(
            (t.at().as_str(), t.holder("t-1")),
            ("-", None),
            "{returned}"
        );
        assert_eq!(
            t.card("t-1"),
            (TaskStatus::Open, 0, String::new()),
            "{returned}"
        );
    }
}

/// The reviewer's session ended without a word, and the person decides the WORK before the flow looks: the board closes the review card with
/// that decision, and nobody took the review over.
#[test]
fn a_decision_on_the_work_is_not_a_review_taken_over() {
    for (ask, accept) in [(false, true), (false, false), (true, true), (true, false)] {
        let steps = give("give", "d", "wait")
            + &wait("wait", "next = \"review\"")
            + &give("review", "r", "wait-review")
            + &if ask {
                wait("wait-review", "next = \"ask\"")
                    + &step("ask", "ask", "for = \"review\"\nnext = \"take\"")
            } else {
                wait("wait-review", "next = \"take\"")
            };
        let mut t = Table::new(true, &steps);
        t.drive();
        t.report("a", "t-1");
        t.drive();
        t.since();
        assert!(t.mesh.task_release(&AgentId::new("c"), "t-2"));
        t.decide("t-1", accept);
        t.drive();
        let word = if accept {
            "review_accepted"
        } else {
            "review_returned"
        };
        let what = format!("ask {ask} accept {accept}: {:?}", t.did);
        assert_eq!(t.did[0], format!("wait-review {word}"), "{what}");
        assert!(!t.did.iter().any(|d| d.contains("took over")), "{what}");
        assert_eq!(t.at(), "-", "{what}");
    }
}

/// The review is taken over before the flow has looked at its give, also with a message drawn between the give and the wait.
#[test]
fn a_review_taken_over_right_after_its_give_is_said_too() {
    let between = [
        give("review", "r", "wait-review"),
        give("review", "r", "say")
            + &step(
                "say",
                "message",
                "to = \"d\"\ntext = \"x\"\nnext = \"wait-review\"",
            ),
    ];
    for (at, review) in between.into_iter().enumerate() {
        let steps = give("give", "d", "wait")
            + &wait("wait", "next = \"review\"")
            + &review
            + &wait("wait-review", "next = \"ask\"")
            + &step("ask", "ask", "for = \"review\"\nnext = \"take\"");
        let mut t = Table::new(true, &steps);
        t.drive();
        t.report("a", "t-1");
        while t.did.last().is_none_or(|d| d != "gave t-2 to c") {
            assert!(t.pass(), "{at} {:?}", t.did);
        }
        t.since();
        if at == 1 {
            let mut before = t.rt.clone();
            t.pass();
            assert_eq!(t.did[0], "review reported", "with no take-back");
            std::mem::swap(&mut before, &mut t.rt);
            t.since();
        }
        t.take_back("t-2");
        t.drive();
        let told = t.did.iter().filter(|d| d.contains("took over")).count();
        assert_eq!((t.at().as_str(), told), ("ask", 1), "{at} {:?}", t.did);
        // A run that leaves a give for a step before the wait says what the work was then, "reported", also with nobody taking anything over.
        assert!(
            at == 1 || !t.did.iter().any(|d| d.contains("reported")),
            "{at} {:?}",
            t.did
        );
        assert!(
            t.did.iter().any(|d| d.ends_with("review_withdrawn")),
            "{at} {:?}",
            t.did
        );
        assert_eq!(
            (t.holder("t-2"), t.rt.review_task.clone()),
            (None, None),
            "{at}"
        );
    }
}

impl Table {
    /// The person puts the open card in the Backlog.
    fn put_aside(&mut self) {
        let edit = Edit::Change(BoardTaskChange {
            task_id: "t-1".into(),
            stage: Some(0),
            ..Default::default()
        });
        self.mesh.edit_board("p", "owner", edit, self.now).unwrap();
    }

    /// The owner starts the stopped or paused flow again, as both boards do it.
    fn start_again(&mut self) {
        self.both(
            |rt| *rt = FlowRuntime::enabled_again([1; 32], Some(rt)),
            |runs| *runs = FlowRuns::enabled_again([1; 32], Some(runs)),
        );
        self.rt.give_again(&self.flow, &self.mesh, "p");
    }

    fn says_no(&mut self, by: &str, id: &str) {
        self.mesh
            .give_back(&AgentId::new(by), id, "cannot")
            .unwrap();
    }
}

/// t-17210 (A): "An open card that a flow took from To do and that stands there no more is the person's", also with an agent's reason on it.
#[test]
fn a_card_an_agent_gave_back_and_the_person_put_in_the_backlog_is_theirs() {
    for way in ["next = \"take\"", "next = \"take\"\ngiven_back = \"give\""] {
        let mut t = Table::new(true, &(give("give", "d", "wait") + &wait("wait", way)));
        t.drive();
        t.rt.move_to(FlowState::Stopped);
        t.says_no("a", "t-1");
        t.put_aside();
        t.since();
        t.start_again();
        t.drive();
        let theirs = (TaskStatus::Open, 0, "cannot".to_string());
        assert_eq!((t.card("t-1"), t.at()), (theirs, "-".into()), "{:?}", t.did);
        assert!(
            t.did.iter().any(|d| d.ends_with("task_gone")),
            "{:?}",
            t.did
        );
    }
}

/// The same with no Stop: the agent says no while its check is out, and the person moves the card before the check fails.
#[test]
fn a_card_put_in_the_backlog_while_a_check_is_out_is_theirs() {
    let steps = give("give", "d", "tests")
        + &step("tests", "check", "argv = [\"true\"]\nnext = \"result\"")
        + &step(
            "result",
            "branch",
            "if_true = \"take\"\nif_false = \"give\"",
        );
    let mut t = Table::new(true, &steps);
    t.drive();
    t.says_no("a", "t-1");
    t.put_aside();
    t.answer(false);
    t.drive();
    assert_eq!((t.holder("t-1"), t.card("t-1").1), (None, 0), "{:?}", t.did);
    assert_eq!(t.at(), "-");
}

/// t-17210 (D): a move the board refused, as the card is in Review, moves nothing once the person returned the card and started the flow.
#[test]
fn a_refused_move_leaves_a_returned_card_in_the_backlog() {
    let steps = give("give", "d", "wait")
        + &wait("wait", "next = \"move\"")
        + &step("move", "move", "column = \"todo\"\nnext = \"take\"");
    let mut t = Table::new(true, &steps);
    t.drive();
    // Reported and returned while the flow stood, so that the run is still before its move.
    t.rt.move_to(FlowState::Stopped);
    t.report("a", "t-1");
    t.decide("t-1", false);
    t.since();
    t.start_again();
    t.drive();
    let theirs = (TaskStatus::Open, 0, String::new());
    assert_eq!((t.card("t-1"), t.at()), (theirs, "-".into()), "{:?}", t.did);
    assert!(t.did.iter().any(|d| d.ends_with("returned")), "{:?}", t.did);
}

const SAY: &str = "[[steps]]\nid = \"say\"\nkind = \"message\"\nto = \"leader\"\ntext = \"look\"\nnext = \"ask\"\n";

/// t-17210 (B): an agent's no is not the person's Return: at an `ask`, or a `wait` for the decision, the card goes to Blocked and the leader
/// is told, and the way drawn for a Return is not taken.
#[test]
fn an_agents_no_is_not_read_as_the_persons_return() {
    for ask in [
        step(
            "ask",
            "ask",
            "for = \"review\"\nnext = \"take\"\nreturned = \"give\"",
        ),
        step("ask", "ask", "for = \"review\"\nnext = \"take\""),
        step("ask", "wait", "for = \"review_decided\"\nnext = \"give\""),
    ] {
        let steps = give("give", "d", "wait")
            + &wait("wait", "next = \"ask\"\ngiven_back = \"say\"")
            + SAY
            + &ask;
        let mut t = Table::new(true, &steps);
        t.drive();
        t.since();
        t.says_no("a", "t-1");
        t.drive();
        let blocked = (TaskStatus::Open, TODO, BLOCKED_REASON.to_string());
        assert_eq!(
            (t.card("t-1"), t.at()),
            (blocked, "-".into()),
            "{:?}",
            t.did
        );
        let told = |text: &str| t.did.iter().filter(|d| d.contains(text)).count();
        assert_eq!(
            (told("look (task"), told(BLOCKED_NOTICE)),
            (1, 1),
            "{:?}",
            t.did
        );
        assert_eq!(told("returned"), 0, "{:?}", t.did);
    }
}

/// t-17210: an agent's reason that was still on the card when its work was reported is no agent's no any more: the person's Return after it
/// takes the way drawn for a Return, at an `ask` and at a `wait`.
#[test]
fn a_return_counts_also_with_an_old_reason_on_the_card() {
    for ask in [
        step(
            "ask",
            "ask",
            "for = \"review\"\nnext = \"take\"\nreturned = \"give\"",
        ),
        step("ask", "wait", "for = \"review_decided\"\nnext = \"give\""),
    ] {
        let mut t = Table::new(true, &(give("give", "d", "ask") + &ask));
        t.drive();
        t.says_no("a", "t-1");
        t.mesh.task_claim(&AgentId::new("a"), "t-1").unwrap();
        t.report("a", "t-1");
        t.drive();
        t.since();
        t.decide("t-1", false);
        t.drive();
        let given = (TaskStatus::Claimed, TODO, String::new());
        assert_eq!(
            (t.card("t-1"), t.at()),
            (given, "ask".into()),
            "{:?}",
            t.did
        );
        assert!(!t.did.iter().any(|d| d.contains(BLOCKED_NOTICE)));
    }
}

/// t-17210 (C): one Return is read once: a message that leads back to the same `ask` is sent once, and the card stays in the Backlog.
#[test]
fn one_return_is_read_once() {
    let ask = |rest: &str| step("ask", "ask", rest);
    let mut steps = give("give", "d", "wait") + &wait("wait", "next = \"say\"") + SAY;
    steps += &ask("for = \"review\"\nnext = \"take\"\nreturned = \"say\"");
    let mut t = Table::new(true, &steps);
    t.drive();
    t.report("a", "t-1");
    t.drive();
    assert_eq!(t.at(), "ask", "{:?}", t.did);
    t.since();
    t.decide("t-1", false);
    t.drive();
    let theirs = (TaskStatus::Open, 0, String::new());
    assert_eq!((t.card("t-1"), t.at()), (theirs, "-".into()), "{:?}", t.did);
    let told = t.did.iter().filter(|d| d.starts_with("told:")).count();
    assert_eq!(told, 1, "{:?}", t.did);
}

/// The same for a card given back at a `wait`: the message goes out once. Taken back, the card is the person's; given back by its agent, or
/// left without a word, it goes to Blocked with the leader told, so that no run takes it again by itself. A new give is read anew.
#[test]
fn one_card_given_back_is_read_once() {
    let say = SAY.replace("\"ask\"", "\"wait\"");
    let steps =
        give("give", "d", "wait") + &wait("wait", "next = \"take\"\ngiven_back = \"say\"") + &say;
    for how in ["taken back", "said no", "left"] {
        let mut t = Table::new(true, &steps);
        t.drive();
        t.since();
        match how {
            "taken back" => t.take_back("t-1"),
            "said no" => t.says_no("a", "t-1"),
            _ => assert!(t.mesh.task_release(&AgentId::new("a"), "t-1")),
        }
        t.drive();
        let said = t.did.iter().filter(|d| d.contains("look (task")).count();
        assert_eq!((said, t.at().as_str()), (1, "-"), "{how} {:?}", t.did);
        let (stage, reason) = match how {
            "taken back" => (0, ""),
            _ => (TODO, BLOCKED_REASON),
        };
        assert_eq!(
            t.card("t-1"),
            (TaskStatus::Open, stage, reason.into()),
            "{how}"
        );
    }
}

/// A run a release before t-17210 stored, with no mark of what it read, in the middle of such a way: it is read, and the way ends there.
#[test]
fn a_stored_run_of_an_older_release_ends_that_way_too() {
    let steps = give("give", "d", "wait")
        + &wait("wait", "next = \"say\"")
        + SAY
        + &step(
            "ask",
            "ask",
            "for = \"review\"\nnext = \"take\"\nreturned = \"say\"",
        );
    let mut t = Table::new(true, &steps);
    t.drive();
    t.report("a", "t-1");
    t.drive();
    t.decide("t-1", false);
    let run = t.rt.run.as_ref().unwrap();
    let mut old = serde_json::to_value(crate::flow_store::store(run)).unwrap();
    // The Return was read once: the older run took the way back and counted it.
    let say = t.flow.steps.iter().position(|s| s.id == "say").unwrap();
    old["step"] = say.into();
    old["phase"] = serde_json::to_value(crate::flow_store::store(&RunState {
        phase: Phase::At,
        ..run.clone()
    }))
    .unwrap()["phase"]
        .clone();
    old["loops"] = serde_json::json!([[say + 1, "returned", 1]]);
    t.rt.run = crate::flow_store::restore(serde_json::from_value(old).unwrap());
    assert!(t.rt.run.is_some());
    t.since();
    t.drive();
    assert_eq!((t.card("t-1").1, t.at().as_str()), (0, "-"), "{:?}", t.did);
    let told = t.did.iter().filter(|d| d.starts_with("told:")).count();
    assert!(told <= 2, "{:?}", t.did);
}

/// t-17210: a Return was read and its way of messages is on its way back to the same `ask` when the person puts the card in To do, an agent
/// takes it outside the flow and reports, and the person accepts, with the flow running or stopped meanwhile. That Accept is a word of its
/// own: the step after it is done.
#[test]
fn a_new_word_after_a_read_one_is_read_too() {
    let steps = give("give", "d", "wait")
        + &wait("wait", "next = \"ask\"")
        + SAY
        + &step(
            "ask",
            "ask",
            "for = \"review\"\nnext = \"after\"\nreturned = \"say\"",
        )
        + &step(
            "after",
            "message",
            "to = \"leader\"\ntext = \"accepted\"\nnext = \"take\"",
        );
    for stopped in [false, true] {
        let mut t = Table::new(true, &steps);
        t.drive();
        t.report("a", "t-1");
        t.drive();
        t.decide("t-1", false);
        t.pass();
        assert_eq!(t.at(), "ask", "on its way back: {:?}", t.did);
        if stopped {
            t.rt.move_to(FlowState::Stopped);
        }
        let edit = Edit::Change(BoardTaskChange {
            task_id: "t-1".into(),
            stage: Some(TODO),
            ..Default::default()
        });
        t.mesh.edit_board("p", "owner", edit, t.now).unwrap();
        t.rt.take_again("t-1");
        t.mesh.task_claim(&AgentId::new("a"), "t-1").unwrap();
        t.report("a", "t-1");
        t.decide("t-1", true);
        t.since();
        if stopped {
            t.start_again();
        }
        t.drive();
        let accepted = t
            .did
            .iter()
            .filter(|d| d.contains("accepted (task"))
            .count();
        assert_eq!(
            (accepted, t.at().as_str()),
            (1, "-"),
            "{stopped} {:?}",
            t.did
        );
    }
}

/// t-17210: a word read a second time ends the run where nothing takes the card again by itself: accepted work is done, and a returned card
/// that the person put in To do goes to Blocked with the leader told. Before, the flow gave that card until its tasks were used up.
#[test]
fn a_word_read_again_never_starts_the_card_anew() {
    for accept in [true, false] {
        let (next, returned) = if accept {
            ("say", "take")
        } else {
            ("take", "say")
        };
        let ask = format!("for = \"review\"\nnext = \"{next}\"\nreturned = \"{returned}\"");
        let steps = give("give", "d", "say")
            + &SAY.replace("\"ask\"", if accept { "\"ask\"" } else { "\"move\"" })
            + &if accept {
                String::new()
            } else {
                step("move", "move", "column = \"todo\"\nnext = \"ask\"")
            }
            + &step("ask", "ask", &ask);
        let mut t = Table::new(true, &steps);
        t.drive();
        if !accept {
            // The move took the card from its agent, which goes on with it by itself.
            t.mesh.task_claim(&AgentId::new("a"), "t-1").unwrap();
        }
        t.report("a", "t-1");
        t.decide("t-1", accept);
        t.since();
        if !accept {
            let edit = Edit::Change(BoardTaskChange {
                task_id: "t-1".into(),
                stage: Some(TODO),
                ..Default::default()
            });
            t.mesh.edit_board("p", "owner", edit, t.now).unwrap();
            t.rt.take_again("t-1");
        }
        t.drive();
        let gives = t.did.iter().filter(|d| d.starts_with("gave")).count();
        let blocked = t.did.iter().filter(|d| d.contains(BLOCKED_NOTICE)).count();
        let (status, _, reason) = t.card("t-1");
        let now = (status, reason.as_str(), gives, blocked, t.at());
        let wanted = if accept {
            (TaskStatus::Done, "", 0, 0, "-".into())
        } else {
            (TaskStatus::Open, BLOCKED_REASON, 1, 1, "-".into())
        };
        assert_eq!(now, wanted, "{:?}", t.did);
    }
}

/// t-17210: an agent that took the card again by itself and says no once more says something new.
#[test]
fn a_second_no_of_the_agent_is_a_new_word() {
    let mut steps = give("give", "d", "wait");
    steps += &step("wait", "wait", "for = \"given_back\"\nnext = \"say\"");
    steps += SAY;
    let back = "{ to = \"wait\", max = 3 }";
    let mut t = Table::new(true, &steps.replace("\"ask\"", back));
    t.drive();
    t.says_no("a", "t-1");
    t.pass();
    let told = |t: &Table| t.did.iter().filter(|d| d.contains(" (task")).count();
    assert_eq!(told(&t), 1, "{:?}", t.did);
    t.mesh.task_claim(&AgentId::new("a"), "t-1").unwrap();
    t.drive();
    t.says_no("a", "t-1");
    t.pass();
    assert_eq!(told(&t), 2, "{:?}", t.did);
}

/// t-17210: what an `ask` or a `wait` read is forgotten when an agent has the card again; how often a branch went back is not.
#[test]
fn a_branch_that_goes_back_when_it_is_true_does_so_max_times() {
    let mut steps = give("give", "d", "wait") + &wait("wait", "next = \"check\"");
    steps += &step("check", "check", "argv = [\"true\"]\nnext = \"br\"");
    let back = "if_true = { to = \"give\", max = 1 }\nif_false = \"take\"";
    steps += &step("br", "branch", back);
    let mut t = Table::new(false, &steps);
    t.drive();
    for round in 0..2 {
        assert_eq!(t.holder("t-1"), Some(AgentId::new("a")), "round {round}");
        t.drive();
        t.report("a", "t-1");
        t.drive();
        t.answer(true);
        t.drive();
    }
    let gives = t.did.iter().filter(|d| d.starts_with("gave ")).count();
    assert_eq!((gives, t.at()), (2, "-".into()), "{:?}", t.did);
}

/// t-17210: the flow read the person's Return and told of it, and before it looks again the person puts the card in To do. That is their
/// newest word: the card is taken anew, not blocked.
#[test]
fn a_card_put_in_to_do_after_a_read_return_is_taken_anew() {
    let ask = "for = \"review\"\nnext = \"take\"\nreturned = \"say\"";
    let mut steps = give("give", "d", "wait") + &wait("wait", "next = \"say\"") + SAY;
    steps += &step("ask", "ask", ask);
    let mut t = Table::new(true, &steps);
    t.drive();
    t.report("a", "t-1");
    t.drive();
    t.decide("t-1", false);
    t.since();
    while !t.did.iter().any(|d| d.starts_with("told:")) {
        assert!(t.pass(), "{:?}", t.did);
    }
    assert_ne!(t.at(), "-", "in the middle of it");
    let to_do = Edit::Change(BoardTaskChange {
        task_id: "t-1".into(),
        stage: Some(TODO),
        ..Default::default()
    });
    t.mesh.edit_board("p", "owner", to_do, t.now).unwrap();
    t.rt.take_again("t-1");
    t.drive();
    let given = (TaskStatus::Claimed, TODO, String::new());
    assert_eq!(t.card("t-1"), given, "{:?}", t.did);
}

/// The table after its board and its program started again: the run as it is stored, with the words its board keeps beside it, or without them,
/// as a run an earlier release stored has none.
fn started_again(t: &mut Table, with_words: bool) {
    let said = t.rt.said_of_report();
    let stored = crate::flow_store::store_runtime(&t.rt);
    t.rt = crate::flow_store::restore_runtime([1; 32], t.rt.state, stored).unwrap();
    if let (true, Some(said)) = (with_words, said) {
        t.rt.read_of_report(&said);
    }
}

/// The three steps that read the person's decision, each with a way for a Return that gives the work again.
fn asks_with_a_way_back() -> [String; 3] {
    let back = "{ to = \"give\", max = 2 }";
    [
        step(
            "ask",
            "ask",
            &format!("for = \"review\"\nnext = \"take\"\nreturned = {back}"),
        ),
        step(
            "ask",
            "wait",
            &format!("for = \"review_decided\"\nnext = {back}"),
        ),
        step(
            "ask",
            "ask",
            &format!("for = \"review\"\nnext = \"say\"\nreturned = {back}"),
        ) + &step(
            "say",
            "message",
            "to = \"leader\"\ntext = \"done\"\nnext = \"take\"",
        ),
    ]
}

/// t-17325: a card its agent left at a step that waits for the person's decision is not one they returned: the way drawn for a Return is not
/// taken, the card goes to Blocked and the leader is told. Nor is it returned when the person did return the report before this give.
#[test]
fn a_card_its_agent_left_is_not_read_as_the_persons_return() {
    for ask in asks_with_a_way_back() {
        for returned_before in [false, true] {
            let mut t = Table::new(true, &(give("give", "d", "ask") + &ask));
            t.drive();
            if returned_before {
                t.report("a", "t-1");
                t.drive();
                t.decide("t-1", false);
                t.drive();
                assert_eq!(t.holder("t-1"), Some(AgentId::new("a")), "{:?}", t.did);
            }
            started_again(&mut t, true);
            t.since();
            assert!(t.mesh.task_release(&AgentId::new("a"), "t-1"));
            t.drive();
            let blocked = (TaskStatus::Open, TODO, BLOCKED_REASON.to_string());
            assert_eq!(t.card("t-1"), blocked, "{returned_before}: {:?}", t.did);
            let told = |text: &str| t.did.iter().filter(|d| d.contains(text)).count();
            assert_eq!(told(BLOCKED_NOTICE), 1, "{:?}", t.did);
            let given = t.did.iter().any(|d| d.starts_with("gave "));
            assert_eq!((told("returned"), given), (0, false), "{:?}", t.did);
        }
    }
}

/// t-17325: the person's Return is read as one when the program started again before the flow looked, and also in a run an earlier release
/// stored, which does not say which report the card had at its give.
#[test]
fn a_return_is_read_after_a_restart_and_in_a_run_stored_before() {
    for ask in asks_with_a_way_back() {
        for with_words in [true, false] {
            let mut t = Table::new(true, &(give("give", "d", "ask") + &ask));
            t.drive();
            for round in 0..2 {
                t.report("a", "t-1");
                t.drive();
                t.decide("t-1", false);
                started_again(&mut t, with_words);
                t.since();
                t.drive();
                let given = (TaskStatus::Claimed, TODO, String::new());
                assert_eq!(t.card("t-1"), given, "{with_words} {round}: {:?}", t.did);
                assert!(!t.did.iter().any(|d| d.contains(BLOCKED_NOTICE)));
            }
        }
    }
}

/// t-17325: the person puts the card in To do while the run is on the way that ends in Blocked, for what was before. That is their newest word:
/// the card is taken anew. With Review off it is work reported done that they open again.
#[test]
fn a_card_put_in_to_do_is_not_blocked_for_what_was_before() {
    let edit = |t: &mut Table, edit: Edit| {
        t.mesh.edit_board("p", "owner", edit, t.now).unwrap();
        t.rt.take_again("t-1");
        t.since();
        t.drive();
        let given = (TaskStatus::Claimed, TODO, String::new());
        assert_eq!(t.card("t-1"), given, "{:?}", t.did);
        assert!(t.did.iter().any(|d| d.starts_with("take ")), "{:?}", t.did);
        assert!(!t.did.iter().any(|d| d.contains(BLOCKED_NOTICE)));
    };
    let steps = give("give", "d", "wait")
        + &step(
            "wait",
            "wait",
            "for = \"given_back\"\nnext = \"hold\"\nseconds = 60\ntimeout = \"take\"",
        )
        + &wait("hold", "next = \"take\"");
    let mut t = Table::new(false, &steps);
    t.drive();
    t.report("a", "t-1");
    let reopen = BoardTaskReopen {
        task_id: "t-1".into(),
        stage: TODO,
    };
    edit(&mut t, Edit::Reopen(reopen));
}

/// t-17325: the person takes over the work's review, and accepts the work: a `wait` drawn after that decision has no review card to hear of
/// any more, so it reads the work. The run ends there and the leader is told; it does not stand still for good.
#[test]
fn a_wait_after_the_decision_does_not_stand_still_without_its_review() {
    let steps = give("give", "d", "back")
        + &step(
            "back",
            "wait",
            "for = \"given_back\"\nnext = \"ask\"\nseconds = 60\ntimeout = { to = \"give\", max = 1 }",
        )
        + &step("ask", "ask", "for = \"review\"\nnext = \"last\"")
        + &step("last", "wait", "for = \"given_back\"\nnext = \"take\"");
    let mut t = Table::new(true, &steps);
    t.drive();
    t.report("a", "t-1");
    t.drive();
    t.now += 120_000;
    t.drive();
    // The work's own agent cannot review it: the run waits for the owner, who starts the flow again.
    t.start_again();
    t.drive();
    assert_eq!(t.at(), "ask", "{:?}", t.did);
    t.since();
    t.decide("t-1", true);
    t.drive();
    assert_eq!(t.at(), "-", "{:?}", t.did);
    assert_eq!(t.card("t-1").0, TaskStatus::Done);
    let told = |text: &str| t.did.iter().filter(|d| d.contains(text)).count();
    assert_eq!(told(NO_WAY_ON_NOTICE), 1, "{:?}", t.did);
}

/// t-17325: the person accepted work they had sent to Review themselves, opened it again to To do, and the flow gave it anew. Then they mark
/// it done: that ends the run, and the leader hears nothing. Their Accept was for the round before.
#[test]
fn work_marked_done_after_an_earlier_accept_is_not_read_as_accepted_again() {
    let steps = give("give", "d", "ask")
        + &step("ask", "ask", "for = \"review\"\nnext = \"last\"")
        + &step("last", "wait", "for = \"given_back\"\nnext = \"take\"");
    let mut t = Table::new(true, &steps);
    t.drive();
    t.finish("t-1", TaskFinishTarget::Review);
    t.decide("t-1", true);
    t.drive();
    let reopen = Edit::Reopen(BoardTaskReopen {
        task_id: "t-1".into(),
        stage: TODO,
    });
    t.mesh.edit_board("p", "owner", reopen, t.now).unwrap();
    t.rt.take_again("t-1");
    t.drive();
    assert_eq!(
        (t.card("t-1").0, t.at()),
        (TaskStatus::Claimed, "ask".into())
    );
    t.since();
    t.mesh.task_release(&AgentId::new("a"), "t-1");
    t.finish("t-1", TaskFinishTarget::Done);
    t.drive();
    assert_eq!((t.at().as_str(), t.card("t-1").0), ("-", TaskStatus::Done));
    assert!(
        !t.did.iter().any(|d| d.contains(NO_WAY_ON_NOTICE)),
        "{:?}",
        t.did
    );
}

/// t-17325: the same twice over: in the second round the person sends the work to Review by hand again, and accepts it there. That report has a
/// number of its own, so this Accept is a new word and the way drawn for it is taken, also when the run was stored in between.
#[test]
fn a_second_accept_of_work_sent_to_review_by_hand_counts() {
    let steps = give("give", "d", "ask")
        + &step("ask", "ask", "for = \"review\"\nnext = \"say\"")
        + "[[steps]]\nid = \"say\"\nkind = \"message\"\nto = \"leader\"\ntext = \"look\"\nnext = \"take\"\n";
    let mut t = Table::new(true, &steps);
    t.drive();
    for round in 1..=3 {
        assert_eq!(
            (t.card("t-1").0, t.at()),
            (TaskStatus::Claimed, "ask".into())
        );
        t.since();
        t.finish("t-1", TaskFinishTarget::Review);
        if round == 2 {
            t.drive();
        }
        t.decide("t-1", true);
        t.drive();
        let told = t.did.iter().filter(|d| d.starts_with("told:")).count();
        assert_eq!(
            (told, t.at().as_str()),
            (1, "-"),
            "round {round}: {:?}",
            t.did
        );
        let reopen = Edit::Reopen(BoardTaskReopen {
            task_id: "t-1".into(),
            stage: TODO,
        });
        t.mesh.edit_board("p", "owner", reopen, t.now).unwrap();
        t.rt.take_again("t-1");
        t.drive();
    }
}

mod all_flows;
mod engine;

/// Amendment F, on a board with Review: a card whose work the flow has checked, and, with `reviewed`, reviewed, before it asks the person.
fn checked(reviewed: bool) -> Table {
    let back = "{ to = \"give\", max = 2, note = \"again\" }";
    let mut steps = give("give", "d", "wait") + &wait("wait", "next = \"tests\"");
    steps += &step("tests", "check", "argv = [\"true\"]\nnext = \"result\"");
    let passed = if reviewed { "look" } else { "ask" };
    steps += &step(
        "result",
        "branch",
        &format!("if_true = \"{passed}\"\nif_false = {back}"),
    );
    if reviewed {
        steps += &give("look", "r", "read");
        steps += &wait("read", &format!("next = \"ask\"\ngiven_back = {back}"));
    }
    steps += &step("ask", "ask", "for = \"review\"\nnext = \"tell\"");
    let mut t = Table::new(true, &(steps + LAST));
    t.drive();
    t.report("a", "t-1");
    t.drive();
    assert_eq!(
        (t.at(), t.rt.run.as_ref().unwrap().report),
        ("tests".into(), 1)
    );
    t
}

fn decided(t: &Table, id: &str) -> (u64, v1::TaskReviewState, String) {
    let review = t.mesh.board_task("p", id).unwrap().review.unwrap().metadata;
    (review.report_revision, review.state(), review.reviewer_id)
}

#[test]
fn a_failed_check_sends_the_report_back_until_the_loop_is_used_up() {
    let mut t = checked(false);
    for round in 1..=2 {
        t.since();
        t.answer(false);
        t.drive();
        assert!(t.did.contains(&"gave t-1 to a".into()), "{:?}", t.did);
        assert_eq!(t.card("t-1").0, TaskStatus::Claimed);
        let by_flow = (round, v1::TaskReviewState::Returned, "flow:f".to_owned());
        assert_eq!(decided(&t, "t-1"), by_flow);
        t.report("a", "t-1");
        t.drive();
        assert_eq!(t.rt.run.as_ref().unwrap().report, round + 1);
    }
    // The third no: the last report stays for the person, and the leader hears it once.
    t.since();
    t.answer(false);
    t.drive();
    assert_eq!((t.card("t-1").0, t.at()), (TaskStatus::Review, "-".into()));
    assert_eq!(decided(&t, "t-1").1, v1::TaskReviewState::Pending);
    let told = t.did.iter().filter(|d| d.starts_with("told")).count();
    assert_eq!(told, 1, "{:?}", t.did);
}

#[test]
fn a_reviewers_no_sends_the_report_back_and_its_silence_does_not() {
    let mut t = checked(true);
    t.answer(true);
    t.drive();
    let reviewer = t.holder("t-2").unwrap();
    t.since();
    t.mesh
        .give_back(&reviewer, "t-2", "a test is missing")
        .unwrap();
    t.drive();
    assert!(t.did.contains(&"gave t-1 to a".into()), "{:?}", t.did);
    assert_eq!(decided(&t, "t-1").2, "flow:f");
    // The next report has the next number, a check and a review of its own, and the person is asked once.
    t.report("a", "t-1");
    t.drive();
    t.answer(true);
    t.drive();
    let review = t.rt.review_task.clone().unwrap();
    assert_ne!(review, "t-2");
    let reviewer = t.holder(&review).unwrap();
    t.report(reviewer.as_str(), &review);
    t.drive();
    assert_eq!(
        (t.at(), t.card("t-1").0),
        ("ask".into(), TaskStatus::Review)
    );
    assert_eq!(decided(&t, "t-1").0, 2);

    // Its session ended: the review is given again, and the work stays where it is.
    let mut t = checked(true);
    t.answer(true);
    t.drive();
    t.mesh.task_release(&reviewer, "t-2");
    t.drive();
    assert_eq!(
        (t.at(), t.card("t-1").0),
        ("read".into(), TaskStatus::Review)
    );
    assert_eq!(decided(&t, "t-1").1, v1::TaskReviewState::Pending);
}

/// The report the check judged is not there any more, or the run does not know which it was: the card stays, and the run waits.
#[test]
fn a_no_takes_back_no_report_but_its_own() {
    let mut newer = checked(false);
    newer.decide("t-1", false);
    newer.mesh.task_claim(&AgentId::new("a"), "t-1").unwrap();
    newer.report("a", "t-1");
    let mut unknown = checked(false);
    unknown.rt.run.as_mut().unwrap().report = 0;
    for (what, mut t) in [("newer", newer), ("unknown", unknown)] {
        t.answer(false);
        t.drive();
        assert_eq!(t.at(), "give paused Refused", "{what}");
        assert_eq!(t.card("t-1").0, TaskStatus::Review, "{what}");
        assert_eq!(decided(&t, "t-1").1, v1::TaskReviewState::Pending, "{what}");
    }
    // The person's own word, just before the check answers, stands.
    for accept in [true, false] {
        let mut t = checked(false);
        t.decide("t-1", accept);
        t.answer(false);
        t.drive();
        assert_eq!(decided(&t, "t-1").2, "owner");
    }
}

/// A check that sends the work back `max` times, and an ask whose `returned` way gives the work to agent b.
fn sent_back_or_asked(max: u8, returned: &str) -> String {
    give("give", "d", "wait")
        + &wait("wait", "next = \"tests\"")
        + &step("tests", "check", "argv = [\"true\"]\nnext = \"result\"")
        + &step(
            "result",
            "branch",
            &format!("if_true = \"ask\"\nif_false = {{ to = \"give\", max = {max} }}"),
        )
        + &step(
            "ask",
            "ask",
            &format!("for = \"review\"\nnext = \"take\"{returned}"),
        )
        + &if returned == TO_OTHER {
            give("other", "e", "wait-other") + &wait("wait-other", "next = \"take\"")
        } else {
            String::new()
        }
}

const TO_OTHER: &str = "\nreturned = \"other\"";

/// The run of `steps` after `rounds` failed checks, the last answer written and nothing done with it yet.
fn failed(steps: &str, rounds: u8) -> Table {
    let mut t = Table::new(true, steps);
    for _ in 0..rounds {
        t.drive();
        t.report("a", "t-1");
        t.drive();
        t.answer(false);
    }
    t
}

/// t-17882: "An Accept or a Return of the work that comes before the run reaches its `ask` stands", also one that comes when a failed check
/// already sent the work back and the give is not made yet: the Return goes the way the flow draws for it, not to the agent of the check.
#[test]
fn a_return_between_a_failed_check_and_its_give_takes_the_returned_way() {
    let mut t = failed(&sent_back_or_asked(1, TO_OTHER), 1);
    t.decide("t-1", false);
    t.since();
    t.drive();
    assert_eq!(t.holder("t-1"), Some(AgentId::new("b")), "{:?}", t.did);
    // Read once: what b does with it is new.
    t.report("b", "t-1");
    t.drive();
    assert_eq!(t.rt.run, None, "{:?}", t.did);

    // An Accept there ends the run, as before.
    let mut t = failed(&sent_back_or_asked(1, TO_OTHER), 1);
    t.decide("t-1", true);
    t.drive();
    assert_eq!(
        (t.rt.run.clone(), t.card("t-1").0),
        (None, TaskStatus::Done)
    );

    // A Return back to the same agent goes there once, and its next report is checked as any other.
    let mut t = failed(&sent_back_or_asked(2, "\nreturned = \"give\""), 1);
    t.decide("t-1", false);
    t.since();
    t.drive();
    assert_eq!(t.holder("t-1"), Some(AgentId::new("a")), "{:?}", t.did);
    assert_eq!(t.did.iter().filter(|d| d.starts_with("gave")).count(), 1);
    t.report("a", "t-1");
    t.drive();
    assert_eq!(t.at(), "tests", "{:?}", t.did);

    // The flow draws nothing for it: the card is the person's.
    let mut t = failed(&sent_back_or_asked(1, ""), 1);
    t.decide("t-1", false);
    t.since();
    t.drive();
    let card = t.card("t-1");
    assert_eq!((t.rt.run.clone(), t.holder("t-1")), (None, None));
    assert_eq!((card.0, card.1), (TaskStatus::Open, 0), "{:?}", t.did);
    assert!(!t.did.iter().any(|d| d.starts_with("gave")), "{:?}", t.did);
}

/// t-17882: the same when that check failed for the last time the flow allows, before the flow says so: the person's word stands. With no
/// word the card stays in Review and the leader is told.
#[test]
fn a_decision_right_after_the_last_failed_check_is_read_before_the_block() {
    let last = || failed(&sent_back_or_asked(1, TO_OTHER), 2);
    let told = |t: &Table| t.did.iter().any(|d| d.starts_with("told"));

    let mut t = last();
    t.since();
    t.drive();
    assert!(told(&t), "{:?}", t.did);
    assert_eq!(t.card("t-1").0, TaskStatus::Review);

    let mut t = last();
    t.decide("t-1", false);
    t.since();
    t.drive();
    assert_eq!(t.holder("t-1"), Some(AgentId::new("b")), "{:?}", t.did);
    assert!(!told(&t), "{:?}", t.did);

    // The Accept comes while the last check is still out, or after its answer.
    for early in [true, false] {
        let mut t = failed(&sent_back_or_asked(1, TO_OTHER), 1);
        t.drive();
        t.report("a", "t-1");
        t.drive();
        if early {
            t.decide("t-1", true);
        }
        t.answer(false);
        if !early {
            t.decide("t-1", true);
        }
        t.since();
        t.drive();
        assert_eq!(
            (t.rt.run.clone(), t.card("t-1").0),
            (None, TaskStatus::Done)
        );
        assert!(!told(&t), "{early}: {:?}", t.did);
        assert!(!t.did.iter().any(|d| d.contains("blocked")), "{:?}", t.did);
    }

    // Nothing drawn for a Return: the card is the person's, and not blocked.
    let mut t = failed(&sent_back_or_asked(1, ""), 2);
    t.decide("t-1", false);
    t.since();
    t.drive();
    let card = t.card("t-1");
    assert_eq!((card.0, card.1, card.2.as_str()), (TaskStatus::Open, 0, ""));
    assert!(!told(&t), "{:?}", t.did);
}

/// t-18489 (row t-17325): the person returns the work and the flow reads it. From that pass until the run has gone the way drawn for a
/// Return, the card is the flow's: no agent may take it by itself (both boards refuse the claim), so no second Return can come between two
/// looks. Once the run is over, the card is the person's, in the Backlog, and anybody may take it.
#[test]
fn no_second_return_can_come_while_the_first_is_followed() {
    let steps = give("give", "d", "ask")
        + &step(
            "ask",
            "ask",
            "for = \"review\"\nnext = \"take\"\nreturned = \"say\"",
        )
        + "[[steps]]\nid = \"say\"\nkind = \"message\"\nto = \"leader\"\ntext = \"came back\"\nnext = \"take\"\n";
    let mut t = Table::new(true, &steps);
    t.drive();
    t.report("a", "t-1");
    t.drive();
    assert_eq!(t.at(), "ask", "{:?}", t.did);
    t.decide("t-1", false);
    t.since();
    let keeps = |t: &Table| keeps_for_its_give(&t.flow, &t.rt, &t.mesh, "p", true, "t-1");
    let mut passes = 0;
    while t.rt.run.is_some() {
        assert!(keeps(&t), "pass {passes}, at {}: {:?}", t.at(), t.did);
        assert!(t.pass(), "the run goes on: {:?}", t.did);
        passes += 1;
        assert!(passes < 10, "{:?}", t.did);
    }
    let told = t.did.iter().filter(|d| d.contains("came back")).count();
    assert_eq!(told, 1, "{:?}", t.did);
    assert!(!keeps(&t));
    let (status, stage, _) = t.card("t-1");
    assert_eq!((status, stage), (TaskStatus::Open, 0), "{:?}", t.did);
    assert!(t.mesh.check_task_claim(&AgentId::new("a"), "t-1").is_ok());
}

/// t-19234: check the same claim guard the two boards use at every pass, including
/// the first one after restoring a saved run. Stop only when the drawn give owns the card.
fn follow_return_to_give(t: &mut Table, agent: &str) {
    for pass in 0..10 {
        started_again(t, true);
        assert_eq!(t.card("t-1").0, TaskStatus::Open);
        assert!(
            keeps_for_its_give(&t.flow, &t.rt, &t.mesh, "p", true, "t-1"),
            "pass {pass} at {}: {:?}",
            t.at(),
            t.did
        );
        assert!(t.pass(), "pass {pass}: {:?}", t.did);
        if let Some(owner) = t.holder("t-1") {
            assert_eq!(owner, AgentId::new(agent), "{:?}", t.did);
            assert_eq!(t.card("t-1").0, TaskStatus::Claimed);
            return;
        }
    }
    panic!("no give: {:?}", t.did);
}

#[test]
fn no_second_return_between_review_and_a_give_back_to_the_same_agent() {
    for ask in asks_with_a_way_back() {
        let mut t = Table::new(true, &(give("give", "d", "ask") + &ask));
        t.drive();
        // A second Return is possible only on a fresh report after the give.
        for _ in 0..2 {
            t.report("a", "t-1");
            t.drive();
            t.decide("t-1", false);
            follow_return_to_give(&mut t, "a");
        }
    }
}

#[test]
fn no_second_return_either_side_of_a_failed_check_before_a_give_to_another_agent() {
    for answered in [true, false] {
        let mut t = Table::new(true, &sent_back_or_asked(1, TO_OTHER));
        t.drive();
        t.report("a", "t-1");
        t.drive();
        if answered {
            t.answer(false);
        }
        t.decide("t-1", false);
        if !answered {
            assert!(keeps_for_its_give(
                &t.flow, &t.rt, &t.mesh, "p", true, "t-1"
            ));
            t.answer(false);
        }
        follow_return_to_give(&mut t, "b");
    }
}
