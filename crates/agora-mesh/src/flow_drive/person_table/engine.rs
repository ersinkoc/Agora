//! t-17350: what the driver decides, found by breaking it on purpose: each test here is a break no other test of the engine noticed.
use super::*;

const RESULT: &str =
    "if_true = \"take\"\nif_false = { to = \"give\", max = 2, note = \"again\", tail = true }";

fn check_flow() -> String {
    give("give", "d", "wait")
        + &wait("wait", "next = \"tests\"")
        + &step("tests", "check", "argv = [\"true\"]\nnext = \"result\"")
        + &step("result", "branch", RESULT)
}

/// The work was reported, and its check is out.
fn at_the_check(review_on: bool) -> Table {
    let mut t = Table::new(review_on, &check_flow());
    t.drive();
    t.report("a", "t-1");
    t.drive();
    assert!(waits_on_check(&t.rt), "{} {:?}", t.at(), t.did);
    t.since();
    t
}

fn reviewed(ways: &str, ask: &str) -> String {
    give("give", "d", "wait")
        + &wait("wait", "next = \"review\"")
        + &give("review", "r", "wait-review")
        + &wait("wait-review", &format!("next = \"ask\"\n{ways}"))
        + &step(
            "ask",
            "ask",
            &format!("for = \"review\"\nnext = \"take\"\n{ask}"),
        )
}

/// The reviewer has the review of the reported work.
fn under_review(ways: &str, ask: &str) -> Table {
    let mut t = Table::new(true, &reviewed(ways, ask));
    t.drive();
    t.report("a", "t-1");
    t.drive();
    assert_eq!(t.holder("t-2"), Some(AgentId::new("c")), "{:?}", t.did);
    t.since();
    t
}

impl Table {
    /// What the driver decides now, nothing written.
    fn look(&self, expires_at_ms: u64, held_elsewhere: &[String]) -> Decision {
        let entry = self.mesh.board_task("p", "t-1").ok();
        let current = !self.review_on
            && entry.is_some_and(|e| e.status == TaskStatus::Done && e.owner.is_some());
        self.look_at(expires_at_ms, held_elsewhere, current)
    }

    /// `reopen_reported`: the board says that the report is the one of this run.
    fn look_at(
        &self,
        expires_at_ms: u64,
        held_elsewhere: &[String],
        reopen_reported: bool,
    ) -> Decision {
        let step = StepIn {
            project: "p",
            flow: &self.flow,
            statement: &self.statement,
            sha256: [1; 32],
            expires_at_ms,
            team: &self.team,
            review_on: self.review_on,
            reopen_reported,
            claim_revision: Some(7),
            reach: Reach::Machine("n"),
            now_ms: self.now,
            held_elsewhere,
            away_ms: 0,
            hands: None,
        };
        decide(
            &step,
            &self.rt,
            &self.mesh,
            &mut || Some([5; 16]),
            &mut Vec::new(),
        )
    }

    fn answered(&mut self, run_id: [u8; 16], answer: Checked) -> Option<Vec<Taken>> {
        let card = self.mesh.board_task("p", "t-1").ok();
        check_answered(
            &mut self.rt,
            &self.flow,
            &self.statement,
            u64::MAX,
            run_id,
            answer,
            card.as_ref(),
            self.now,
        )
    }

    /// One more agent of `role`, after the others.
    fn join(&mut self, name: &str, role: Role, node: &str) {
        self.mesh.register(AgentInfo {
            id: AgentId::new(name),
            kind: "fixture".into(),
            node: node.into(),
            project: "p".into(),
            label: name.into(),
            worktree: String::new(),
            state: "idle".into(),
        });
        let identity = AgentIdentity {
            node: NodeId::new(node),
            agent: AgentId::new(name),
            first_run: RunId::new([40; 16]),
        };
        let at = self.team.members().count() as u64;
        crate::broker::team::set_role(&mut self.team, at, &identity, Some(role), None).unwrap();
    }

    /// Another card, which `who` works on.
    fn busy(&mut self, who: &str) {
        let create = Edit::Create(BoardTaskCreate {
            title: "other".into(),
            ..Default::default()
        });
        let id = self
            .mesh
            .edit_board("p", "owner", create, self.now)
            .unwrap();
        self.mesh
            .task_claim(&AgentId::new(who), id.as_str())
            .unwrap();
    }

    fn delete(&mut self, id: &str) {
        let edit = Edit::Archive(BoardTaskArchive {
            task_id: id.into(),
            archived: true,
        });
        self.mesh.edit_board("p", "owner", edit, self.now).unwrap();
    }

    fn bind(&mut self, slot: &str, to: To) {
        for b in &mut self.statement.bindings {
            if b.slot == slot {
                b.to = Some(to.clone());
            }
        }
    }

    fn told(&self, text: &str) -> usize {
        self.did
            .iter()
            .filter(|d| d.starts_with("told: ") && d.contains(text))
            .count()
    }
}

fn named(who: &str, run: u8) -> To {
    To::Agent(v1::TeamAgentIdentity {
        node_id: "n".into(),
        agent_id: who.into(),
        first_run_id: vec![run; 16],
    })
}

// What the run keeps, over a Stop and a new start.

#[test]
fn a_task_stopped_twice_is_kept_once_and_taken_again_when_it_is_put_in_to_do() {
    let mut t = Table::new(
        true,
        &(give("give", "d", "wait") + &wait("wait", "next = \"take\"")),
    );
    for _ in 0..2 {
        t.pass();
        assert_eq!(t.rt.task.as_deref(), Some("t-1"));
        t.rt.stop_task("t-1").unwrap();
        assert_eq!(t.rt.stopped, ["t-1"]);
        assert!(!t.pass(), "a stopped card is taken by nobody");
        assert!(t.rt.take_again("t-1"));
        assert!(!t.rt.take_again("t-1"));
        // Stopped once more while it is still passed over.
        t.rt.stopped.push("t-1".into());
        t.rt.task = Some("t-1".into());
        t.rt.stop_task("t-1").unwrap();
        assert_eq!(t.rt.stopped, ["t-1"]);
        t.rt.take_again("t-1");
    }
}

#[test]
fn a_flow_started_again_keeps_its_place_and_its_review() {
    let mut t = under_review("", "");
    t.rt.used.next_take = 3;
    let again = FlowRuntime::enabled_again([1; 32], Some(&t.rt));
    assert_eq!(again.review_task.as_deref(), Some("t-2"));
    assert_eq!(again.used.next_take, 3);
}

#[test]
fn a_flow_that_stops_leaves_its_paused_run_its_own_reason() {
    let run = |t: &Table| t.rt.run.as_ref().unwrap().paused;
    let mut t = at_the_check(true);
    t.rt.run.as_mut().unwrap().paused = Some(Pause::ChecksSpent);
    t.rt.move_to(FlowState::Stopped);
    assert_eq!(run(&t), Some(Pause::ChecksSpent));
    let mut t = at_the_check(true);
    t.rt.move_to(FlowState::Expired);
    assert_eq!(run(&t), Some(Pause::Expired));
    let mut spent = FlowRuntime::enabled([1; 32]);
    spent.move_to(FlowState::BudgetSpent);
    assert_eq!(spent.paused_why(), "tasks");
}

#[test]
fn a_card_shows_a_stopped_flow_and_a_paused_run_as_paused_and_says_the_checks_output() {
    let state = |t: &Table| t.rt.card(&t.statement).state();
    let mut t = at_the_check(true);
    assert_eq!(state(&t), TaskFlowRunState::Running);
    t.rt.run.as_mut().unwrap().paused = Some(Pause::ChecksSpent);
    assert_eq!(state(&t), TaskFlowRunState::Paused);
    let mut t = at_the_check(true);
    t.rt.state = FlowState::Stopped;
    assert_eq!(state(&t), TaskFlowRunState::Paused);
    let mut t = at_the_check(false);
    let ran = Checked::Ran {
        outcome: false,
        tail: Some("two failed".into()),
    };
    t.answered([5; 16], ran).unwrap();
    while t.rt.run.as_ref().unwrap().carried.is_none() {
        assert!(t.pass(), "{} {:?}", t.at(), t.did);
    }
    let card = t.rt.card(&t.statement);
    assert_eq!(
        (card.note.as_str(), card.check_output.as_str()),
        ("again", "two failed")
    );
}

#[test]
fn a_time_or_task_limit_met_in_a_run_ends_the_whole_flow() {
    let t = at_the_check(true);
    let Decision::Write(w) = t.look(t.now, &[]) else {
        panic!("an expired flow is written");
    };
    assert_eq!(w.runtime.state, FlowState::Expired);
    assert_eq!(
        flow_state_of(Pause::TasksSpent),
        Some(FlowState::BudgetSpent)
    );
    assert_eq!(flow_state_of(Pause::StepsSpent), None);
}

// The answer to a check.

#[test]
fn only_the_answer_to_the_check_that_is_out_is_taken() {
    let ran = || Checked::Ran {
        outcome: true,
        tail: None,
    };
    let mut t = at_the_check(true);
    assert_eq!(t.answered([6; 16], ran()), None, "of another check");
    assert!(waits_on_check(&t.rt));
    assert!(t.rt.checks_work_of("t-1").is_some());
    let mut stopped = at_the_check(true);
    stopped.rt.state = FlowState::Stopped;
    let mut paused = at_the_check(true);
    paused.rt.run.as_mut().unwrap().paused = Some(Pause::StepsSpent);
    for mut t in [stopped, paused] {
        assert!(!waits_on_check(&t.rt));
        assert_eq!(t.rt.checks_work_of("t-1"), None);
        assert_eq!(t.answered([5; 16], ran()), None);
    }
}

#[test]
fn the_history_and_the_card_say_what_became_of_a_check() {
    for (outcome, word) in [(true, "passed"), (false, "failed")] {
        let mut t = at_the_check(true);
        let said = t.answered(
            [5; 16],
            Checked::Ran {
                outcome,
                tail: None,
            },
        );
        assert_eq!(said.unwrap()[0].why.as_str(), word);
    }
    let mut t = at_the_check(true);
    t.answered([5; 16], Checked::refused(Some("checkout")))
        .unwrap();
    assert_eq!(t.rt.paused_why(), "checkout");
    let mut t = at_the_check(true);
    t.answered([5; 16], Checked::refused(Some("busy"))).unwrap();
    assert_eq!(t.rt.paused_why(), "", "a busy machine is asked again");
}

// Who is named, and where.

#[test]
fn a_machines_own_board_reaches_its_own_agents_only() {
    let mut t = Table::new(true, &give("give", "d", "take"));
    t.join("far", Role::Developer, "m");
    let who = |reach| {
        let all = slot_agents(&t.team, &t.statement, "d", reach);
        all.iter()
            .map(|i| i.agent.as_str().to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(who(Reach::Machine("n")), ["a"]);
    assert_eq!(who(Reach::Anywhere), ["far", "a"]);
    assert_eq!(who(Reach::Machine("m")), ["far"]);
    let leader = |reach| recipients(&t.team, &t.statement, &MessageTo::Leader, reach).len();
    assert_eq!(
        (leader(Reach::Machine("n")), leader(Reach::Machine("m"))),
        (1, 0)
    );
    // One named by the owner who is in the team no more.
    t.bind("d", named("gone", 77));
    assert!(slot_agents(&t.team, &t.statement, "d", Reach::Anywhere).is_empty());
}

/// ADR-0185: the owner confirms the flow with fresh pins.
#[test]
fn a_run_goes_on_after_new_pins_only_with_an_agent_they_name() {
    let mut t = Table::new(
        true,
        &(give("give", "d", "wait") + &wait("wait", "next = \"take\"")),
    );
    t.join("a2", Role::Developer, "n");
    t.bind("d", named("a", 1));
    t.drive();
    let confirmed = |t: &Table, old: &v1::FlowStatement, new: &v1::FlowStatement| {
        t.rt.confirmed_by(old, new, &t.team, Reach::Machine("n"), &t.mesh, "p")
    };
    let mut to_a = t.statement.clone();
    let mut to_other = t.statement.clone();
    for (s, to) in [(&mut to_a, named("a", 1)), (&mut to_other, named("a2", 40))] {
        s.bindings.iter_mut().for_each(|b| b.to = Some(to.clone()));
    }
    assert!(confirmed(&t, &to_a, &to_a));
    assert!(
        !confirmed(&t, &to_a, &to_other),
        "its agent is named no more"
    );
    assert!(
        !confirmed(&t, &to_other, &to_a),
        "its agent was never named"
    );
    t.mesh.task_release(&AgentId::new("a"), "t-1");
    assert!(confirmed(&t, &to_a, &to_other), "nobody has the card");
}

// Whose card it is.

#[test]
fn a_card_the_person_took_out_of_to_do_is_let_go_when_the_flow_starts_again() {
    for given in [false, true] {
        let mut t = Table::new(
            true,
            &(give("give", "d", "wait") + &wait("wait", "next = \"take\"")),
        );
        t.pass();
        if given {
            t.drive();
            t.mesh.task_release(&AgentId::new("a"), "t-1");
        }
        t.rt.move_to(FlowState::Stopped);
        t.put_aside();
        t.start_again();
        assert_eq!((&t.rt.task, &t.rt.run), (&None, &None), "given {given}");
        assert_eq!((&t.rt.given_agent, &t.rt.review_task), (&None, &None));
        assert!(!t.pass(), "and it waits for a card in To do");
    }
}

#[test]
fn the_time_asleep_counts_only_for_a_run_that_waits_for_its_agent() {
    let mut t = Table::new(
        true,
        &(give("give", "d", "wait") + &wait("wait", "next = \"take\"")),
    );
    t.drive();
    assert!(t.rt.slept(500, &t.mesh, "p").is_some());
    let mut paused = t.rt.clone();
    paused.run.as_mut().unwrap().paused = Some(Pause::StepsSpent);
    assert!(paused.slept(500, &t.mesh, "p").is_none());
    t.mesh.task_release(&AgentId::new("a"), "t-1");
    assert!(t.rt.slept(500, &t.mesh, "p").is_none(), "nobody holds it");
}

/// t-15677, t-15921, t-17708: while the flow is about to give a card, or goes on with one it gave that is open again, nobody else may claim
/// it, and at any other time anybody may. That the next pass moves every card kept so is rule 13 of `all_flows`.
#[test]
fn a_card_is_kept_for_the_flow_only_while_its_next_pass_gives_it() {
    let keeps = |t: &Table, rt: &FlowRuntime, id: &str| {
        keeps_for_its_give(&t.flow, rt, &t.mesh, "p", t.review_on, id)
    };
    // Its agent has the card no longer.
    let leaves = |t: &mut Table, by: &str, id: &str| {
        assert!(!keeps(t, &t.rt, id), "held: no claim to refuse");
        assert!(t.mesh.task_release(&AgentId::new(by), id));
    };
    let ways = |first: &str| {
        Table::new(
            true,
            &(give("give", "d", "wait") + &step("wait", "wait", first)),
        )
    };
    let mut t = ways("for = \"reported\"\nnext = \"take\"");
    t.pass();
    assert!(keeps(&t, &t.rt, "t-1"), "it waits for its give");
    let mut stopped = t.rt.clone();
    stopped.state = FlowState::Stopped;
    let mut paused = t.rt.clone();
    paused.run.as_mut().unwrap().paused = Some(Pause::Refused);
    assert!(!keeps(&t, &stopped, "t-1") && !keeps(&t, &paused, "t-1"));
    // Right after the give.
    while t.rt.given_agent.is_none() {
        assert!(t.pass());
    }
    assert!(matches!(
        t.rt.run.as_ref().unwrap().phase,
        Phase::Given { .. }
    ));
    leaves(&mut t, "a", "t-1");
    assert!(keeps(&t, &t.rt, "t-1"));
    let mut t = ways("for = \"reported\"\nnext = \"take\"");
    t.drive();
    leaves(&mut t, "a", "t-1");
    assert!(keeps(&t, &t.rt, "t-1"), "at the wait");
    let mut never = t.rt.clone();
    never.given_agent = None;
    assert!(!keeps(&t, &never, "t-1"), "the flow gave it to nobody");
    // t-17708: at every wait, also one that has a time as well or waits for the person's decision.
    for on in [
        "for = \"given_back\"\nnext = \"take\"",
        "for = \"given_back\"\nseconds = 600\nnext = \"take\"\ntimeout = \"take\"",
        "for = \"review_decided\"\nnext = \"take\"",
    ] {
        let mut t = ways(on);
        t.drive();
        leaves(&mut t, "a", "t-1");
        assert!(keeps(&t, &t.rt, "t-1"), "{on}");
    }
    // The review is out: it, or the work once the person returns that, but no other card.
    let mut t = under_review("", "returned = \"give\"");
    leaves(&mut t, "c", "t-2");
    assert!(keeps(&t, &t.rt, "t-2") && !keeps(&t, &t.rt, "t-9"));
    let mut t = under_review("", "returned = \"give\"");
    t.decide("t-1", false);
    assert!(keeps(&t, &t.rt, "t-1") && !keeps(&t, &t.rt, "t-2"));
    // At the ask, the card it gave.
    let mut asked = Table::new(
        true,
        &(give("give", "d", "ask") + &step("ask", "ask", "for = \"review\"\nnext = \"take\"")),
    );
    asked.drive();
    leaves(&mut asked, "a", "t-1");
    assert!(keeps(&asked, &asked.rt, "t-1"));
    let mut t = under_review("", "returned = \"give\"");
    // Returned or taken back, a card stays in To do only when it is this flow's own.
    t.report("c", "t-2");
    t.drive();
    assert_eq!(t.at(), "ask");
    assert!(keeps_returned(&t.flow, &t.rt, "t-1") && !keeps_returned(&t.flow, &t.rt, "t-9"));
    let mut t = ways("for = \"reported\"\nnext = \"take\"\ngiven_back = \"give\"");
    t.drive();
    assert!(keeps_taken_back(&t.flow, &t.rt, "t-1") && !keeps_taken_back(&t.flow, &t.rt, "t-9"));
}

#[test]
fn what_a_card_is_to_the_run() {
    let steps = give("give", "d", "wait") + &wait("wait", "next = \"take\"");
    let fact = |t: &Table, given, asking| fact_of(&t.mesh, "p", "t-1", Some(given), asking, true);
    let mut t = Table::new(true, &steps);
    t.drive();
    assert_eq!(fact(&t, "a", false), TaskFact::Held);
    assert_eq!(fact(&t, "b", false), TaskFact::Gone, "held by another");
    t.mesh.task_release(&AgentId::new("a"), "t-1");
    t.mesh
        .flow_set_aside("p", "t-1", Some(BLOCKED_REASON))
        .unwrap();
    assert_eq!(
        fact(&t, "a", true),
        TaskFact::ReviewReturned,
        "no agent's no"
    );
    t.delete("t-1");
    assert_eq!(fact(&t, "a", false), TaskFact::Gone);
    // Marked done by the person, who never accepted a report of it.
    let mut t = Table::new(true, &steps);
    t.drive();
    t.finish("t-1", TaskFinishTarget::Done);
    assert_eq!(fact(&t, "a", false), TaskFact::Gone);
}

#[test]
fn a_return_counts_from_the_moment_the_wait_began() {
    let mut t = under_review("", "returned = \"give\"");
    t.decide("t-1", false);
    let since = |t: &Table, at| returned_since(&t.mesh, "p", "t-1", at);
    assert!(since(&t, t.now), "in the very millisecond");
    assert!(!since(&t, t.now + 1), "of an earlier round");
    t.mesh.task_claim(&AgentId::new("a"), "t-1").unwrap();
    t.says_no("a", "t-1");
    assert!(!since(&t, 0), "an agent gave it back since");
}

#[test]
fn a_review_is_given_only_while_it_is_open_and_of_this_work() {
    let made = || {
        let mut t = Table::new(true, &reviewed("", ""));
        t.drive();
        t.report("a", "t-1");
        while t.rt.review_task.is_none() {
            assert!(t.pass(), "{:?}", t.did);
        }
        t
    };
    let ready = |t: &Table, of| ready_review(&t.mesh, "p", "t-2", of);
    let mut t = made();
    assert!(ready(&t, "t-1") && !ready(&t, "t-9"));
    t.delete("t-2");
    assert!(!ready(&t, "t-1"));
    let mut t = made();
    t.mesh.task_claim(&AgentId::new("c"), "t-2").unwrap();
    t.says_no("c", "t-2");
    assert!(!ready(&t, "t-1"));
}

#[test]
fn a_give_decided_before_the_person_moved_or_the_agent_reported_again_is_not_written() {
    let mut t = Table::new(
        true,
        &(give("give", "d", "wait") + &wait("wait", "next = \"take\"")),
    );
    t.pass();
    let stood = Stood::here(&t.mesh, "p", "t-1");
    assert!(stood.still(&t.mesh, "p", &t.rt));
    t.put_aside();
    assert!(!stood.still(&t.mesh, "p", &t.rt), "out of To do");
    let mut t = under_review("", "");
    let stood = Stood::here(&t.mesh, "p", "t-1");
    t.decide("t-1", false);
    t.mesh.task_claim(&AgentId::new("a"), "t-1").unwrap();
    t.report("a", "t-1");
    assert!(!stood.still(&t.mesh, "p", &t.rt), "a newer report");
}

// What a pass does.

#[test]
fn a_take_passes_over_a_card_another_flow_has() {
    let t = Table::new(true, &give("give", "d", "take"));
    let elsewhere = |held: &[String]| matches!(t.look(u64::MAX, held), Decision::Wait);
    assert!(!elsewhere(&[]));
    assert!(elsewhere(&["t-1".into()]));
}

#[test]
fn a_free_agent_is_asked_before_a_busy_one() {
    let mut t = Table::new(
        true,
        &(give("give", "d", "wait") + &wait("wait", "next = \"take\"")),
    );
    t.join("a2", Role::Developer, "n");
    t.busy("a");
    t.drive();
    assert_eq!(t.holder("t-1"), Some(AgentId::new("a2")), "{:?}", t.did);
}

#[test]
fn a_review_goes_first_to_who_did_not_do_the_work_did_not_leave_it_and_is_free() {
    let at_the_give = |set: &dyn Fn(&mut Table)| {
        let mut t = Table::new(true, &reviewed("", ""));
        set(&mut t);
        t.drive();
        t.report("a", "t-1");
        t.drive();
        t
    };
    let t = at_the_give(&|t| {
        t.join("a2", Role::Developer, "n");
        t.bind("r", To::Role(v1::TeamRole::Developer as i32));
    });
    assert_eq!(t.holder("t-2"), Some(AgentId::new("a2")), "{:?}", t.did);
    let t = at_the_give(&|t| {
        t.join("c2", Role::Reviewer, "n");
        t.bind("r", To::Role(v1::TeamRole::Reviewer as i32));
        t.busy("b");
    });
    // t-2 is the other card of b.
    assert_eq!(t.holder("t-3"), Some(AgentId::new("c2")), "{:?}", t.did);
    let mut t = at_the_give(&|t| {
        t.join("c2", Role::Reviewer, "n");
        t.bind("r", To::Role(v1::TeamRole::Reviewer as i32));
    });
    assert_eq!(t.holder("t-2"), Some(AgentId::new("b")), "{:?}", t.did);
    t.mesh.task_release(&AgentId::new("b"), "t-2");
    t.drive();
    assert_eq!(t.holder("t-2"), Some(AgentId::new("c2")), "{:?}", t.did);
}

#[test]
fn a_paused_run_does_not_follow_a_card_that_is_handed_on() {
    let mut t = Table::new(
        true,
        &(give("give", "d", "wait") + &wait("wait", "next = \"take\"")),
    );
    t.join("a2", Role::Developer, "n");
    t.drive();
    t.rt.run.as_mut().unwrap().paused = Some(Pause::StepsSpent);
    t.mesh
        .handoff(&AgentId::new("a"), "a2", Some("t-1"), "s", &[], 0)
        .unwrap();
    t.since();
    t.drive();
    assert_eq!(t.rt.given_agent.as_deref(), Some("a"), "{:?}", t.did);
}

#[test]
fn a_card_handed_outside_the_flow_is_told_and_the_run_keeps_nothing_of_it() {
    let mut t = Table::new(
        true,
        &(give("give", "d", "wait") + &wait("wait", "next = \"take\"")),
    );
    t.drive();
    t.mesh
        .handoff(&AgentId::new("a"), "b", Some("t-1"), "s", &[], 0)
        .unwrap();
    t.since();
    t.drive();
    assert_eq!(
        (t.at().as_str(), t.told(HANDED_ON_NOTICE)),
        ("-", 1),
        "{:?}",
        t.did
    );
    assert_eq!((&t.rt.given_agent, &t.rt.review_task), (&None, &None));
}

#[test]
fn a_run_that_ended_keeps_no_agent_and_no_review() {
    let mut t = under_review("", "");
    t.report("c", "t-2");
    t.drive();
    t.decide("t-1", true);
    t.drive();
    assert_eq!(t.at(), "-");
    assert_eq!((&t.rt.given_agent, &t.rt.review_task), (&None, &None));
}

/// The second round asks for a review of its own; the first round's is not given again and is taken over by nobody.
#[test]
fn each_round_has_its_own_review() {
    let mut t = under_review("", "returned = \"give\"");
    t.report("c", "t-2");
    t.drive();
    assert_eq!(t.at(), "ask", "{:?}", t.did);
    t.decide("t-1", false);
    t.drive();
    t.report("a", "t-1");
    t.drive();
    assert!(
        t.did.iter().any(|d| d.starts_with("gave t-3 to ")),
        "{:?}",
        t.did
    );
    assert_eq!(t.told("took over"), 0, "{:?}", t.did);
}

#[test]
fn a_reviewers_no_goes_the_way_drawn_for_it_and_is_named_in_the_history() {
    let mut t = under_review("given_back = \"ask\"", "");
    t.says_no("c", "t-2");
    t.drive();
    assert_eq!(t.did[0], "wait-review given_back", "{:?}", t.did);
    assert_eq!(t.told("took over"), 0, "{:?}", t.did);
    assert_eq!(t.at(), "ask", "{:?}", t.did);
}

#[test]
fn a_review_the_person_sends_to_review_is_done() {
    let mut t = under_review("", "");
    t.finish("t-2", TaskFinishTarget::Review);
    t.drive();
    assert_eq!(t.at(), "ask", "{:?}", t.did);
    assert_eq!(t.did, ["wait-review reported"]);
}

/// Reported work stays where it is when the flow has no way on, and the leader hears which of the reasons it was.
#[test]
fn a_review_that_came_to_nothing_leaves_the_work_in_review_and_says_why() {
    let mut t = under_review("", "");
    t.says_no("c", "t-2");
    t.drive();
    assert_eq!(
        (t.at().as_str(), t.told(REVIEW_BACK_NOTICE)),
        ("-", 1),
        "{:?}",
        t.did
    );
    assert_eq!(t.card("t-1").0, TaskStatus::Review);
    let blocked = t.did.iter().filter(|d| d.ends_with(" blocked")).count();
    assert_eq!(blocked, 1, "said once: {:?}", t.did);
    let mut t = under_review("", "");
    for _ in 0..12 {
        if let Some(who) = t.holder("t-2") {
            t.mesh.task_release(&who, "t-2");
        }
        t.drive();
    }
    assert_eq!(
        (t.at().as_str(), t.told(REVIEW_LOST_NOTICE)),
        ("-", 1),
        "{:?}",
        t.did
    );
    assert_eq!(t.card("t-1").0, TaskStatus::Review);
}

#[test]
fn a_review_out_for_two_hours_is_told_once() {
    let mut t = under_review("", "");
    t.now += agora_core::flow_run::LATE_REVIEW_MS;
    t.drive();
    t.now += agora_core::flow_run::LATE_REVIEW_MS;
    t.drive();
    assert_eq!(t.told("for two hours"), 1, "{:?}", t.did);
}

#[test]
fn a_move_to_blocked_says_who_put_the_card_there() {
    let steps = give("give", "d", "wait")
        + &wait("wait", "next = \"take\"\ngiven_back = \"move\"")
        + &step("move", "move", "column = \"blocked\"\nnext = \"take\"");
    let mut t = Table::new(true, &steps);
    t.drive();
    t.mesh.task_release(&AgentId::new("a"), "t-1");
    t.drive();
    assert_eq!(t.card("t-1").2, BLOCKED_REASON, "{:?}", t.did);
}

/// ADR-0169 Amendment B.
#[test]
fn a_message_to_the_person_is_sent_with_its_step_and_its_words() {
    let steps = give("give", "d", "say")
        + &step(
            "say",
            "message",
            "to = \"person\"\ntext = \"look\"\nnext = \"take\"",
        );
    let mut t = Table::new(true, &steps);
    while t.rt.given_agent.is_none() {
        assert!(t.pass());
    }
    let sent = loop {
        let Decision::Write(w) = t.look(u64::MAX, &[]) else {
            panic!("{} {:?}", t.at(), t.did);
        };
        if !w.to_person.is_empty() {
            break w.to_person;
        }
        assert!(t.pass());
    };
    assert_eq!(sent.len(), 1);
    assert_eq!(
        (
            sent[0].task.as_str(),
            sent[0].step_id.as_str(),
            sent[0].text.as_str()
        ),
        ("t-1", "say", "look")
    );
}

#[test]
fn work_opened_again_for_a_failed_check_is_said_so_in_the_history() {
    let mut t = at_the_check(false);
    t.answer(false);
    let given = loop {
        match t.look(u64::MAX, &[]) {
            Decision::Give(g) => break g,
            _ => assert!(t.pass(), "{} {:?}", t.at(), t.did),
        }
    };
    let words: Vec<_> = given.taken.iter().map(|s| s.why.as_str()).collect();
    assert!(given.reopen);
    assert_eq!(words[words.len() - 2..], ["reopened", "given"], "{words:?}");
}

/// Reported work goes back to its developer by the flow alone only when the report is this run's, with Review off and on (Amendment F).
#[test]
fn reported_work_is_opened_again_only_when_the_report_is_this_runs() {
    for (review_on, current) in [(false, true), (false, false), (true, true), (true, false)] {
        let mut t = at_the_check(review_on);
        t.answer(false);
        let decided = t.look_at(u64::MAX, &[], current);
        let paused = matches!(&decided, Decision::Write(w)
            if w.runtime.run.as_ref().and_then(|r| r.paused) == Some(Pause::Refused));
        let given = matches!(&decided, Decision::Give(g) if g.reopen && g.task == "t-1");
        assert_eq!(
            (given, paused),
            (current, !current),
            "review {review_on}, current {current}: {decided:?}"
        );
    }
}

/// A deleted review card is the person's word that they look themselves: the work goes on to their decision.
#[test]
fn a_review_card_the_person_deletes_leaves_the_work_to_them() {
    let mut t = under_review("", "");
    // The board deletes no card an agent holds: the reviewer's session ended first.
    t.mesh.task_release(&AgentId::new("c"), "t-2");
    t.delete("t-2");
    t.drive();
    assert_eq!(
        (t.at().as_str(), t.told(REVIEW_WITHDRAWN_NOTICE)),
        ("ask", 1),
        "{:?}",
        t.did
    );
    t.decide("t-1", true);
    t.drive();
    assert_eq!((t.at().as_str(), t.card("t-1").0), ("-", TaskStatus::Done));
}

/// Nothing comes any more where the flow waits after the Accept: the leader is told, the accepted card stays done and the flow goes on.
#[test]
fn an_accepted_card_is_not_set_aside() {
    let steps = give("give", "d", "wait")
        + &wait("wait", "next = \"ask\"")
        + &step("ask", "ask", "for = \"review\"\nnext = \"back\"")
        + &step("back", "wait", "for = \"given_back\"\nnext = \"take\"");
    let mut t = Table::new(true, &steps);
    t.drive();
    t.report("a", "t-1");
    t.drive();
    t.decide("t-1", true);
    t.drive();
    assert_eq!(
        (t.at().as_str(), t.told(NO_WAY_ON_NOTICE), t.card("t-1").0),
        ("-", 1, TaskStatus::Done),
        "{:?}",
        t.did
    );
}

/// Work the person sent to Review themselves, returned and then moved to Done was accepted by nobody: the flow does nothing more with it.
#[test]
fn a_returned_card_the_person_then_moves_to_done_is_not_accepted() {
    let steps = asks(&step("ask", "ask", "for = \"review\"\nnext = \"tell\"")) + LAST;
    let mut t = Table::new(true, &steps);
    t.drive();
    t.finish("t-1", TaskFinishTarget::Review);
    t.drive();
    assert_eq!(t.at(), "ask", "{:?}", t.did);
    t.decide("t-1", false);
    t.finish("t-1", TaskFinishTarget::Done);
    t.drive();
    assert_eq!(t.at(), "-", "{:?}", t.did);
    assert!(!t.did.iter().any(|d| d == "tell messaged"), "{:?}", t.did);
}
