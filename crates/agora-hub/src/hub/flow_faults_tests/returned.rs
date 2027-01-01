//! ADR-0125 Amendment E: what the person writes with a Return is kept with the report and reaches the next agent.

use super::*;

const NOTE: &str = "The empty cart still shows a total.\nPlease add a test for it.";

fn decide(s: &Stand, task: &str, report: u64, accept: bool, note: &str) -> Result<(), String> {
    let decision = match accept {
        true => v::TaskReviewDecision::Accept,
        false => v::TaskReviewDecision::Return,
    };
    let decide = v::TaskReviewDecide {
        project_id: "p".into(),
        task_id: task.into(),
        report_revision: report,
        decision: decision as i32,
        return_note: note.into(),
    };
    let made = s.hub.task_review_decide("owner", &decide, s.now);
    made.map_err(|e| format!("{} {:?}", e.code.as_str(), e.params.get("field")))
}

/// The machines say that they read a Return's words in a claim's answer.
fn that_know_it(s: &mut Stand) {
    let words = [
        "task.dispatch",
        agora_protocol::handshake::FLOW_SHARED_V1,
        agora_protocol::handshake::BOARD_REVIEW_NOTE_V1,
    ];
    for (at, node) in ["n1", "n2"].into_iter().enumerate() {
        let caps = words.map(str::to_string).to_vec();
        s.links[at] = s.hub.router().register_with_capabilities(node, caps);
    }
}

fn answer(a: &crate::board::Answer) -> serde_json::Value {
    let crate::board::Verdict::Done { result, is_error } = &a.verdict else {
        panic!("{:?}", a.verdict);
    };
    assert!(!is_error, "{result}");
    serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap()
}

fn claim(s: &Stand, node: &str, agent: &str, task: &str, give: &[u8]) -> serde_json::Value {
    let task = format!(r#"{{"task_id":"{task}"}}"#);
    answer(&s.call_with(node, agent, "task_claim", &task, give))
}

fn report(s: &Stand, node: &str, agent: &str, task: &str) {
    let report = format!(r#"{{"task_id":"{task}","summary":"done"}}"#);
    assert!(done(&s.call(node, agent, "task_complete", &report)));
}

/// A give's claim takes the release reason off the card. Only the next prompt that gets through should consume it.
fn lost_reason(tag: &str, why: v::DispatchFailureReason) {
    reason_retry(tag, why, false);
}

fn reason_retry(tag: &str, why: v::DispatchFailureReason, first_give: bool) {
    let rest =
        format!("{HOLD}take\"\ngiven_back = {{ to = \"give\", max = 2, note = \"Try again\" }}\n");
    let mut s = Stand::new(tag, &rest, D2, false);
    let task = s.add("First", v::TaskStage::Todo);
    let no = format!(r#"{{"task_id":"{task}","reason":"Missing input"}}"#);
    if first_give {
        // The reason predates this run: its very first give takes a card from Blocked.
        s.flow = String::from_utf8(s.flow)
            .unwrap()
            .replacen(
                "kind = \"take\"\n",
                "kind = \"take\"\ncolumn = \"blocked\"\n",
                1,
            )
            .into_bytes();
        claim(&s, "n1", "d1", &task, &[]);
        assert!(done(&s.call("n1", "d1", "task_release", &no)));
        assert_eq!(s.status(&task), TaskStatus::Open);
        let fields = s.hub.boards.board_task("p", &task).unwrap().fields.unwrap();
        assert_eq!(fields.stage, v::TaskStage::Todo as i32);
        assert_eq!(fields.release_reason, "Missing input");
        s.enable().unwrap();
        assert!(s.run().task.is_none(), "the new flow has taken no card");
    } else {
        s.enable().unwrap();
        s.drive(0);
        assert_eq!(s.claimed(), task);
        s.drive(1_000);
        assert!(done(&s.call("n2", "d2", "task_release", &no)));
    }
    let next = |s: &mut Stand| {
        for _ in 0..60 {
            s.now += 1_000;
            s.drive(0);
            if let Some((node, give)) = s.sent().0.pop() {
                let before = s.run();
                let said = claim(s, &node, &give.agent_id, &give.task_id, &give.dispatch_ref);
                return (give, before, said);
            }
        }
        panic!("no give");
    };
    let (give, before, first) = next(&mut s);
    assert_eq!(give.task_id, task);
    assert_eq!(first["flow_given_back"], "Missing input", "{first}");
    assert_eq!(why_given_back(&s, &task), "");
    let revision = claim_of(&s, &task);
    let restart = why == v::DispatchFailureReason::NotDelivered;
    if restart {
        // A successful answer can mean only queued. The hub restarts before the node returns the untyped claim.
        s.hub
            .flow_give_answered("p", &give.dispatch_ref, &before, GiveAnswer::Done, s.now);
        s.drive(1_000);
        again(&mut s, None);
        s.now += 4_000;
    }
    assert!(done(&given_back_untyped(&s, &task, revision, why)));
    if !restart {
        let reply = if why == v::DispatchFailureReason::Refused {
            GiveAnswer::Wait
        } else {
            GiveAnswer::Done
        };
        s.hub
            .flow_give_answered("p", &give.dispatch_ref, &before, reply, s.now + 1_500);
    }
    s.now += 20_000;
    let (give, before, retry) = next(&mut s);
    assert_eq!(give.task_id, task);
    if first_give {
        assert_eq!(retry["flow_note"], serde_json::Value::Null, "{retry}");
    } else {
        assert_eq!(retry["flow_note"], "Try again", "{retry}");
    }
    assert_eq!(retry["flow_given_back"], "Missing input", "{retry}");
    assert_eq!(why_given_back(&s, &task), "");
    s.hub
        .flow_give_answered("p", &give.dispatch_ref, &before, GiveAnswer::Done, s.now);
    assert!(
        !done(&given_back_untyped(&s, &task, revision, why)),
        "stale claim"
    );
    s.drive(1_000);
    let saved = |s: &Stand| {
        s.hub
            .boards
            .runs_by("p", &before.sha256)
            .unwrap()
            .deliveries[&task]
            .reason
            .clone()
    };
    assert_eq!(saved(&s).as_deref(), Some("Missing input"));
    // A real release consumes the previous reason. Only the new words go round the same edge.
    let no = format!(r#"{{"task_id":"{task}","reason":"New reason"}}"#);
    assert!(done(&s.call("n2", "d2", "task_release", &no)));
    assert_eq!(saved(&s), None);
    if restart {
        again(&mut s, None);
        assert_eq!(saved(&s), None, "release cleared the stored receipt");
        s.now += 4_000;
    }
    let (give, _, later) = next(&mut s);
    assert_eq!(give.task_id, task);
    assert_eq!(later["flow_given_back"], "New reason", "{later}");
    report(&s, "n2", "d2", &task);
    assert_eq!(saved(&s), None);
    if restart {
        again(&mut s, None);
        assert_eq!(saved(&s), None, "report cleared the stored receipt");
    }
    s.end();
}

#[test]
fn release_reason_after_refusal() {
    lost_reason("reason-refused", v::DispatchFailureReason::Refused);
}

#[test]
fn release_reason_after_expiry() {
    lost_reason("reason-expired", v::DispatchFailureReason::Expired);
}

#[test]
fn release_reason_after_restart_before_delivery() {
    lost_reason("reason-restart", v::DispatchFailureReason::NotDelivered);
}

/// t-18804: the first give in a new run must keep the pre-existing reason if its prompt is refused.
#[test]
fn first_give_keeps_the_reason_after_refusal() {
    reason_retry(
        "first-reason-refused",
        v::DispatchFailureReason::Refused,
        true,
    );
}

#[test]
fn first_give_keeps_the_reason_after_expiry() {
    reason_retry(
        "first-reason-expired",
        v::DispatchFailureReason::Expired,
        true,
    );
}

#[test]
fn first_give_keeps_the_reason_after_restart_before_delivery() {
    reason_retry(
        "first-reason-restart",
        v::DispatchFailureReason::NotDelivered,
        true,
    );
}

/// The flow's next give carries the words to the machine that gives it, also over a restart of the hub and when a prompt was lost: under their
/// own key to one that knows it, and where the prompt already shows why a card came back to one that does not. A newer report ends them.
#[test]
fn the_next_give_carries_what_the_person_wrote() {
    for knows in [true, false] {
        let rest = format!(
            "{HOLD}review\"\n\n[[steps]]\nid = \"review\"\nkind = \"ask\"\nfor = \"review\"\nnext = \"take\"\n\
             returned = {{ to = \"give\", max = 2 }}\n"
        );
        let mut s = Stand::new(&format!("words-{knows}"), &rest, D2, true);
        let card = s.add("First", v::TaskStage::Todo);
        s.enable().unwrap();
        s.drive(0);
        assert_eq!(s.claimed(), card);
        report(&s, "n2", "d2", &card);
        s.drive(1_000);
        decide(&s, &card, 1, false, NOTE).unwrap();
        again(&mut s, None);
        if knows {
            that_know_it(&mut s);
        }
        let want = match knows {
            true => [Some(NOTE), None],
            false => [Some(NOTE), Some(NOTE)],
        };
        // The second time the machine started again before its agent was told (t-17357): the prompt that never went out loses no word.
        for lost in [false, true] {
            if lost {
                let why = v::DispatchFailureReason::NotDelivered;
                assert!(done(&given_back_untyped(
                    &s,
                    &card,
                    claim_of(&s, &card),
                    why
                )));
            }
            let mut give = None;
            for _ in 0..30 {
                s.now += 1_000;
                s.drive(0);
                give = give.or_else(|| s.sent().0.pop());
            }
            let (node, give) = give.expect("given again");
            let said = claim(&s, &node, &give.agent_id, &card, &give.dispatch_ref);
            let keys = ["returned_note", "flow_given_back"].map(|k| said[k].as_str());
            assert_eq!(keys, want, "lost={lost}: {said}");
            // An older machine sees the Return in the reason slot only in the reply.
            let runs = s.hub.boards.runs_by("p", &s.run().sha256).unwrap();
            assert!(runs.deliveries[&card].reason.is_none());
        }

        report(&s, "n2", "d2", &card);
        let review = s.hub.boards.board_task("p", &card).unwrap().review.unwrap();
        assert_eq!(review.metadata.return_note, "", "a newer report");
        s.end();
    }
}

/// An agent that takes the card by itself reads the words in the claim's answer, and the card's history has them with the person's name.
#[test]
fn a_claim_by_hand_and_the_history_say_what_the_person_wrote() {
    let mut s = Stand::new("words-hand", &format!("{HOLD}take\"\n"), D2, true);
    let card = s.add("First", v::TaskStage::Unspecified);
    assert_eq!(
        claim(&s, "n2", "d2", &card, &[])["returned_note"],
        serde_json::Value::Null
    );
    report(&s, "n2", "d2", &card);
    decide(&s, &card, 1, false, NOTE).unwrap();
    s.now += 1_000;
    let said = claim(&s, "n1", "d1", &card, &[]);
    assert_eq!(said["returned_note"].as_str(), Some(NOTE), "{said}");
    let g = s.hub.lock();
    let line = g
        .task_history
        .for_task("p", &card)
        .find(|line| line.kind() == v::TaskHistoryKind::Returned)
        .unwrap();
    assert_eq!(
        (line.actor_user_id.as_str(), line.text.as_str()),
        ("owner", NOTE)
    );
    drop(g);
    // Reported again and returned without words: the third agent is told no old ones.
    report(&s, "n1", "d1", &card);
    decide(&s, &card, 2, false, "").unwrap();
    s.now += 1_000;
    let said = claim(&s, "n2", "d2", &card, &[]);
    assert_eq!(said["returned_note"], serde_json::Value::Null, "{said}");
    s.end();
}

/// Words go with a Return only, within their bounds; others are refused and the report still waits. The same answer again is no error, one with
/// other words is.
#[test]
fn words_past_their_bounds_are_refused_and_the_report_still_waits() {
    let s = Stand::new("words-bounds", &format!("{HOLD}take\"\n"), D2, true);
    let card = s.add("First", v::TaskStage::Unspecified);
    claim(&s, "n2", "d2", &card, &[]);
    report(&s, "n2", "d2", &card);
    let long = "n".repeat(1025);
    for (accept, note) in [(true, "fine"), (false, "a\u{1b}[2J"), (false, &long)] {
        let no = decide(&s, &card, 1, accept, note).unwrap_err();
        assert!(no.contains("return_note"), "{no}");
        assert_eq!(s.status(&card), TaskStatus::Review);
    }
    decide(&s, &card, 1, false, &long[1..]).unwrap();
    decide(&s, &card, 1, false, &long[1..]).unwrap();
    assert!(decide(&s, &card, 1, false, "other").is_err());
    s.end();
}
