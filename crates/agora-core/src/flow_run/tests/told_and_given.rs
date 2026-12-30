//! t-17350: rules of a run whose loss a person or an agent would see, each found by taking the rule out with every other test still green.
use super::*;

fn flow(steps: &str) -> Flow {
    parse(format!("format = 1\nname = \"f\"\nslots = [\"dev\", \"rev\"]\n{steps}").as_bytes())
        .unwrap()
}

fn step(id: &str, rest: &str) -> String {
    format!("[[steps]]\nid = \"{id}\"\n{rest}\n")
}

/// Take, the developer's give and the wait for its report, which leads to `next`.
fn work(next: &str) -> String {
    step(
        "take",
        "kind = \"take\"\ncolumn = \"todo\"\nnext = \"give\"",
    ) + &step("give", "kind = \"give\"\nslot = \"dev\"\nnext = \"wait\"")
        + &step(
            "wait",
            &format!("kind = \"wait\"\nfor = \"reported\"\nnext = \"{next}\""),
        )
}

fn index(flow: &Flow, id: &str) -> usize {
    flow.steps.iter().position(|s| s.id == id).unwrap()
}

/// A run that stands at step `id`, what it waits for being with `given_to`.
fn run_at(flow: &Flow, id: &str, phase: Phase, given_to: Holder) -> RunState {
    RunState {
        phase,
        given_to,
        ..RunState::at(index(flow, id))
    }
}

const WAITING: Phase = Phase::Waiting { since_ms: NOW };

fn under_review(task: TaskFact, review: TaskFact) -> Facts {
    Facts {
        review: Some(review),
        ..Facts::task(task)
    }
}

#[test]
fn the_leader_hears_of_a_late_review_once_a_round_and_of_nothing_else() {
    let flow = template();
    let late = NOW + LATE_REVIEW_MS;
    let mut run = run_at(&flow, "wait-reviewer", WAITING, Holder::Review);
    assert!(!run.tell_late_review(&flow, late - 1, 0));
    assert!(
        !run.tell_late_review(&flow, late, 5),
        "its machine was away"
    );
    assert!(run.tell_late_review(&flow, late + 5, 5));
    assert!(!run.tell_late_review(&flow, late + HOUR_MS, 5), "told");
    // The next round waits anew.
    run.phase = Phase::At;
    let mut used = FlowUse::default();
    let facts = under_review(TaskFact::Reported, TaskFact::Held);
    let wait = Action::Wait { until_ms: None };
    assert_eq!(
        runner(&flow).advance(&mut run, facts, &mut used, late),
        wait
    );
    assert!(!run.tell_late_review(&flow, late + 1, 0));
    assert!(run.tell_late_review(&flow, late + LATE_REVIEW_MS, 0));

    let mut asks = run_at(&flow, "review", WAITING, Holder::Review);
    assert!(!asks.tell_late_review(&flow, late, 0), "the person decides");
    let mut works = run_at(&flow, "wait-developer", WAITING, Holder::Task);
    assert!(!works.tell_late_review(&flow, late, 0), "no review");
}

#[test]
fn a_check_that_never_began_costs_nothing_and_one_the_machine_ended_is_made_again() {
    let flow = template();
    let r = runner(&flow);
    let sent = Phase::CheckSent {
        run_id: ID,
        at_ms: NOW,
    };
    let check = Action::Check {
        step_id: "tests".into(),
    };
    for (begun, counted) in [(false, 1), (true, 2)] {
        let mut run = run_at(&flow, "tests", sent.clone(), Holder::Task);
        let mut used = FlowUse {
            checks: vec![NOW - 1, NOW],
            ..Default::default()
        };
        if begun {
            run.check_ended();
        } else {
            run.check_not_begun(&mut used);
        }
        assert_eq!(used.checks.len(), counted);
        let now = r.advance(&mut run, task(TaskFact::Reported), &mut used, NOW);
        assert_eq!(now, check, "begun: {begun}");
    }
}

#[test]
fn a_flow_enabled_again_goes_on() {
    let flow = template();
    let r = runner(&flow);
    let mut used = FlowUse::default();
    // Its steps were spent.
    let mut run = run_at(&flow, "give-developer", Phase::At, Holder::Task);
    run.steps_used = r.budget.steps_per_task + 1;
    let spent = r.advance(&mut run, task(TaskFact::Open), &mut used, NOW);
    assert_eq!(spent, Action::Paused(Pause::StepsSpent));
    run.resume();
    let next = r.advance(&mut run, task(TaskFact::Open), &mut used, NOW);
    assert!(matches!(next, Action::Give { .. }), "{next:?}");
    // It stood at a branch, the check's result lost: the check is made again.
    let mut run = run_at(&flow, "tests-passed", Phase::At, Holder::Task);
    let lost = r.advance(&mut run, task(TaskFact::Reported), &mut used, NOW);
    assert_eq!(lost, Action::Paused(Pause::CheckLost));
    run.resume();
    let next = r.advance(&mut run, task(TaskFact::Reported), &mut used, NOW);
    assert!(matches!(next, Action::Check { .. }), "{next:?}");
}

/// A review given again because its time was over: nobody judged the work, so it is not the developer's again.
#[test]
fn time_running_out_on_a_review_does_not_reopen_the_work() {
    let steps = work("give-rev")
        + &step("give-rev", "kind = \"give\"\nslot = \"rev\"\nnext = \"wait-rev\"")
        + &step("wait-rev", "kind = \"wait\"\nfor = \"reported\"\nnext = \"ask\"\nseconds = 60\ntimeout = { to = \"give-rev\", max = 2 }")
        + &step("ask", "kind = \"ask\"\nfor = \"review\"\nnext = \"take\"");
    let flow = flow(&steps);
    let r = runner(&flow);
    let mut used = FlowUse::default();
    let mut run = run_at(&flow, "wait-rev", WAITING, Holder::Review);
    // As an earlier release stored it.
    run.sent_back = true;
    let facts = under_review(TaskFact::Reported, TaskFact::Held);
    let next = r.advance(&mut run, facts, &mut used, NOW + 60_000);
    assert_eq!(next, give("rev", GiveTarget::Review, None));
}

#[test]
fn what_the_flow_draws_after_the_accept_is_done() {
    let steps = work("ask")
        + &step("ask", "kind = \"ask\"\nfor = \"review\"\nnext = \"tests\"")
        + &step(
            "tests",
            "kind = \"check\"\nargv = [\"true\"]\ntimeout_s = 60\nnext = \"passed\"",
        )
        + &step(
            "passed",
            "kind = \"branch\"\nif_true = \"take\"\nif_false = \"tell\"",
        )
        + &step(
            "tell",
            "kind = \"message\"\nto = \"leader\"\ntext = \"It failed.\"\nnext = \"take\"",
        );
    let flow = flow(&steps);
    let mut run = run_at(&flow, "ask", WAITING, Holder::Task);
    let mut used = FlowUse::default();
    let next = runner(&flow).advance(&mut run, task(TaskFact::ReviewAccepted), &mut used, NOW);
    let tests = Action::Check {
        step_id: "tests".into(),
    };
    assert_eq!(next, tests);
}

/// The person decides while the review is still out and the flow waits for just that decision.
#[test]
fn a_decision_waited_for_is_read_while_the_review_is_out() {
    let steps = work("give-rev")
        + &step(
            "give-rev",
            "kind = \"give\"\nslot = \"rev\"\nnext = \"decided\"",
        )
        + &step(
            "decided",
            "kind = \"wait\"\nfor = \"review_decided\"\nnext = \"take\"",
        );
    let flow = flow(&steps);
    for review in [TaskFact::Open, TaskFact::Held] {
        let mut run = run_at(&flow, "decided", WAITING, Holder::Review);
        let facts = under_review(TaskFact::ReviewAccepted, review);
        let next = runner(&flow).advance(&mut run, facts, &mut FlowUse::default(), NOW);
        assert_eq!(next, Action::End(EndWhy::Next), "{review:?}");
    }
}

#[test]
fn a_run_that_ends_at_another_take_looks_there_next() {
    let steps = step(
        "take",
        "kind = \"take\"\ncolumn = \"todo\"\nnext = \"tell\"",
    ) + &step(
        "tell",
        "kind = \"message\"\nto = \"leader\"\ntext = \"One.\"\nnext = \"second\"",
    ) + &step(
        "second",
        "kind = \"take\"\ncolumn = \"blocked\"\nnext = \"tell\"",
    );
    let flow = flow(&steps);
    let r = runner(&flow);
    let mut used = FlowUse::default();
    let mut run = r.start(&mut used);
    r.complete(&mut run, Done::Messaged, &mut used, NOW);
    assert_eq!(run.phase, Phase::Ended(EndWhy::Next));
    let second = Idle::Take {
        column: TakeColumn::Blocked,
        label: None,
    };
    assert_eq!(r.idle(&used, NOW), second);
}

#[test]
fn a_review_that_is_out_is_not_given_again() {
    let flow = template();
    let given = Phase::Given {
        claim_revision: 1,
        at_ms: NOW,
    };
    for (id, phase) in [("give-reviewer", given), ("wait-reviewer", WAITING)] {
        let before = run_at(&flow, id, phase, Holder::Review);
        let mut run = before.clone();
        assert!(!give_again(&flow, &mut run), "{id}");
        assert_eq!(run, before);
    }
}

/// Two gives lead to one wait: which agent had the work is not known there, so the flow gives it to neither by itself.
#[test]
fn of_two_gives_none_is_taken_for_the_one_that_was_made() {
    let steps = step("take", "kind = \"take\"\ncolumn = \"todo\"\nnext = \"one\"")
        + &step("one", "kind = \"give\"\nslot = \"dev\"\nnext = \"wait\"")
        + &step("two", "kind = \"give\"\nslot = \"rev\"\nnext = \"wait\"")
        + &step("wait", "kind = \"wait\"\nfor = \"reported\"\nnext = \"take\"\ngiven_back = { to = \"two\", max = 2 }");
    let flow = flow(&steps);
    let mut run = run_at(&flow, "wait", WAITING, Holder::Task);
    assert!(!give_again(&flow, &mut run));
    assert_eq!(step_id(&flow, &run), "wait");
    // A review left there goes the way the flow draws.
    let mut run = run_at(&flow, "wait", WAITING, Holder::Review);
    let facts = under_review(TaskFact::Reported, TaskFact::Left);
    runner(&flow).advance(&mut run, facts, &mut FlowUse::default(), NOW);
    assert_eq!(step_id(&flow, &run), "two");
}
