//! t-17126: what a person does to a card, at every kind of step, in flows people draw themselves too. Each test is a sentence of
//! docs/specs/flows.md.
use super::*;
use crate::broker::{AgentInfo, Limits};
use agora_protocol::v1::{
    board_edit::Edit, BoardTaskChange, BoardTaskCreate, BoardTaskFinish, BoardTaskReopen,
    TaskFinishTarget, TaskStage,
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
        let create = Edit::Create(BoardTaskCreate {
            title: "work".into(),
            stage: TODO,
            ..Default::default()
        });
        mesh.edit_board("p", "owner", create, 1).unwrap();
        let statement = v1::FlowStatement {
            name: "f".into(),
            bindings,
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
            reopen_reported: !self.review_on
                && entry
                    .as_ref()
                    .is_some_and(|e| e.status == TaskStatus::Done && e.owner.is_some()),
            claim_revision: entry.filter(|e| e.owner.is_some()).map(|_| 7),
            reach: Reach::Machine("n"),
            now_ms: self.now,
            held_elsewhere: &[],
            away_ms: 0,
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
                self.rt = w.runtime;
            }
            Decision::MakeReview { mut made, task, .. } => {
                let id = self.mesh.flow_create_review("p", &task, self.now).unwrap();
                self.did.push(format!("made review {}", id.as_str()));
                made.review_task = Some(id.as_str().into());
                self.rt = made;
            }
            Decision::Give(g) => {
                let to = g.candidates[0].agent.clone();
                if g.reopen {
                    let reopen = Edit::Reopen(BoardTaskReopen {
                        task_id: g.task.clone(),
                        stage: TODO,
                    });
                    self.mesh
                        .edit_board("p", Mesh::FLOW_RELEASER, reopen, self.now)
                        .unwrap();
                }
                self.rt = g.after;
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
                self.rt = c.after;
            }
        }
        true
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
        let b = Budget::resolve(0, 0, 0).unwrap();
        let runner = Runner {
            flow: &self.flow,
            budget: b,
            expires_at_ms: u64::MAX,
            sends_reported_back: !self.review_on,
        };
        let run = self.rt.run.as_mut().unwrap();
        assert!(runner.check_result(run, [5; 16], outcome, None, &mut self.rt.used));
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
        self.mesh
            .review_decide_kept("p", id, rev, "owner", accept, self.now, kept)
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
