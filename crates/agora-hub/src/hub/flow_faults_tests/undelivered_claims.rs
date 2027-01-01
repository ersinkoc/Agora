//! t-18985: distinguish an unreceived claim from a card already handed to its agent.

use super::*;

fn digest(reference: &[u8]) -> String {
    crate::board::teams::hex(ring::digest::digest(&ring::digest::SHA256, reference).as_ref())
}

/// A real issued give, still awaiting its node's claim. No prompt is delivered by this fixture.
fn issued(tag: &str) -> (Stand, String, String, v::TaskDispatch) {
    let mut s = Stand::new(tag, &format!("{HOLD}take\"\n"), D2, false);
    let task = s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    s.drive(0);
    let (mut gives, _) = s.sent();
    assert_eq!(gives.len(), 1, "one real issued give");
    let (node, given) = gives.remove(0);
    assert!(!given.dispatch_ref.is_empty());
    (s, task, node, given)
}

fn claim(s: &Stand, node: &str, given: &v::TaskDispatch) {
    let args = format!(r#"{{"task_id":"{}"}}"#, given.task_id);
    // Stand::call_with includes the actual live claiming run; provenance is not bypassed by an incomplete mock.
    let answer = s.call_with(
        node,
        &given.agent_id,
        "task_claim",
        &args,
        &given.dispatch_ref,
    );
    assert!(done(&answer), "claim committed: {:?}", answer.verdict);
    assert_eq!(s.status(&given.task_id), TaskStatus::Claimed);
}

/// The node gave up before its claim reached the hub; the routed refusal forgets the issued reference.
fn stop_before_claim(s: &Stand, given: &v::TaskDispatch) {
    let before = s.run();
    stop(s, &before.sha256);
    s.hub.flow_give_answered(
        "p",
        &given.dispatch_ref,
        &before,
        GiveAnswer::Unclaimed,
        s.now + 10_000,
    );
}

fn late_claim_is_released(restart: bool) {
    let (mut s, task, node, given) = issued(if restart {
        "t18985-late-restart"
    } else {
        "t18985-late"
    });
    stop_before_claim(&s, &given);
    claim(&s, &node, &given);
    assert!(
        s.hub
            .claim_of_give("p", &task, &digest(&given.dispatch_ref))
            .is_none(),
        "there is no flow delivery to name this late legacy claim"
    );
    assert!(
        crate::dispatch_ref::get(s.hub.store(), "p", &task)
            .unwrap()
            .is_none(),
        "an unknown reference creates no provenance or owner's attribution"
    );
    if restart {
        again(&mut s, None);
    }
    let answer = never_claimed(&s, &node, &given, 11_000);
    assert!(
        done(&answer),
        "the node's never-received claim must be releasable: {:?}",
        answer.verdict
    );
    assert_eq!(s.status(&task), TaskStatus::Open);
    s.end();
}

#[test]
fn a_late_claim_with_a_forgotten_flow_reference_is_released_by_its_digest() {
    late_claim_is_released(false);
}

#[test]
fn a_late_claim_with_a_forgotten_flow_reference_is_released_after_hub_restart() {
    late_claim_is_released(true);
}

fn forgotten_delivery_is_released(replace: bool) {
    let (mut s, task, node, given) = issued(if replace {
        "t18985-replaced"
    } else {
        "t18985-task-stopped"
    });
    let before = s.run();
    claim(&s, &node, &given);
    if replace {
        s.flow.extend_from_slice(b"# another version\n");
        s.enable().unwrap();
    } else {
        s.hub
            .shared_flow_command(
                &v::CommandRequest {
                    command: Some(Cmd::FlowStop(v::FlowStop {
                        project_id: "p".into(),
                        flow_sha256: before.sha256.to_vec(),
                        task_id: task.clone(),
                    })),
                    ..Default::default()
                },
                "owner",
                s.now,
            )
            .unwrap()
            .unwrap();
    }
    s.hub.flow_give_answered(
        "p",
        &given.dispatch_ref,
        &before,
        GiveAnswer::Unclaimed,
        s.now + 10_000,
    );
    assert!(
        s.hub
            .claim_of_give("p", &task, &digest(&given.dispatch_ref))
            .is_none(),
        "the regression control must exercise the independent durable claim record"
    );
    assert_eq!(
        s.status(&task),
        TaskStatus::Claimed,
        "no answer alone is proof of no delivery"
    );
    again(&mut s, None);
    let answer = never_claimed(&s, &node, &given, 11_000);
    assert!(
        done(&answer),
        "t-18528 must recover a claim even without its flow delivery: {:?}",
        answer.verdict
    );
    assert_eq!(s.status(&task), TaskStatus::Open);
    s.end();
}

#[test]
fn a_committed_claim_is_released_after_its_task_run_was_stopped() {
    forgotten_delivery_is_released(false);
}

#[test]
fn a_committed_claim_is_released_after_its_flow_was_replaced() {
    forgotten_delivery_is_released(true);
}

#[test]
fn a_stopped_flow_with_a_still_known_reference_cannot_claim() {
    let (s, task, node, given) = issued("t18985-known-stop");
    stop(&s, &s.run().sha256);
    let args = format!(r#"{{"task_id":"{task}"}}"#);
    let answer = s.call_with(
        &node,
        &given.agent_id,
        "task_claim",
        &args,
        &given.dispatch_ref,
    );
    assert!(
        !done(&answer),
        "a known stopped flow's claim must stay refused"
    );
    assert_eq!(s.status(&task), TaskStatus::Open);
    s.end();
}

#[test]
fn an_unreceived_claim_never_releases_the_same_agents_later_claim() {
    let (s, task, node, given) = issued("t18985-later-claim");
    stop_before_claim(&s, &given);
    claim(&s, &node, &given);
    let first = claim_of(&s, &task);
    s.hub
        .task_take_back(
            "owner",
            &v::TaskTakeBack {
                project_id: "p".into(),
                task_id: task.clone(),
                claim_revision: first,
                ..Default::default()
            },
            s.now + 11_000,
        )
        .unwrap();
    let answer = s.call(
        &node,
        &given.agent_id,
        "task_claim",
        &format!(r#"{{"task_id":"{task}"}}"#),
    );
    assert!(done(&answer), "the same agent takes a new claim");
    let later = claim_of(&s, &task);
    assert_ne!(first, later);
    assert!(!done(&never_claimed(&s, &node, &given, 12_000)));
    assert_eq!(s.status(&task), TaskStatus::Claimed);
    assert_eq!(claim_of(&s, &task), later);
    s.end();
}

#[test]
fn a_late_claim_removes_stale_provenance_but_keeps_its_own_release_record() {
    let (s, task, node, given) = issued("t18985-separate-cleanup");
    stop_before_claim(&s, &given);
    // A previous cleanup may have failed after the board commit. Such advisory provenance must not survive the next claim.
    let (key, bytes) = crate::dispatch_ref::bound_row(
        "p",
        &task,
        &crate::dispatch_ref::Provenance {
            user: "earlier-owner".into(),
            agent: "n1/d1".into(),
            run: [103; 16],
            verified: true,
            by_leader: false,
        },
        &[8; crate::dispatch_ref::REF_LEN],
    );
    s.hub.store().set_setting(&key, &bytes).unwrap();
    claim(&s, &node, &given);
    assert!(crate::dispatch_ref::get(s.hub.store(), "p", &task).unwrap().is_none(),
        "another agent's earlier provenance must go without deleting the newly committed identity record");
    let holder = format!("{node}/{}", given.agent_id);
    assert_eq!(
        crate::dispatch_ref::unanswered_claim(
            s.hub.store(),
            "p",
            &task,
            &digest(&given.dispatch_ref),
            &holder,
        )
        .unwrap(),
        Some(claim_of(&s, &task)),
        "the exact new claim remains identifiable after cleanup"
    );
    assert!(done(&never_claimed(&s, &node, &given, 11_000)));
    assert_eq!(s.status(&task), TaskStatus::Open);
    s.end();
}

#[test]
fn a_known_reference_with_a_lapsed_leader_grant_still_names_its_legacy_claim() {
    let s = Stand::new("t18985-lapsed-grant", &format!("{HOLD}take\"\n"), D2, false);
    let task = s.add("First", v::TaskStage::Todo);
    // A reference remains known after its leader's grant ceased to be in force. No flow is enabled for this legacy claim.
    let reference = s
        .hub
        .dispatch_refs
        .issue_give(
            "owner",
            "p",
            &task,
            "n2",
            "d2",
            crate::dispatch_ref::TransferLeader {
                key: "n2/lead".into(),
                grant_version: s.hub.boards.team("p").version(),
            },
            std::time::Instant::now(),
        )
        .unwrap();
    assert!(s
        .hub
        .dispatch_refs
        .give(&reference, "n2", "p", &task, "d2")
        .is_some());
    let given = v::TaskDispatch {
        task_id: task.clone(),
        agent_id: "d2".into(),
        dispatch_ref: reference,
        ..Default::default()
    };
    claim(&s, "n2", &given);
    assert!(
        crate::dispatch_ref::get(s.hub.store(), "p", &task)
            .unwrap()
            .is_none(),
        "the lapsed grant must not create provenance"
    );
    assert!(
        done(&never_claimed(&s, "n2", &given, 11_000)),
        "a known reference without a valid grant names the same legacy claim for release only"
    );
    assert_eq!(s.status(&task), TaskStatus::Open);
    s.end();
}

#[test]
fn a_legacy_claim_with_a_wrong_length_reference_gets_no_digest_release_record() {
    let (s, task, node, mut given) = issued("t18985-reference-length");
    stop_before_claim(&s, &given);
    given.dispatch_ref.pop();
    assert_eq!(given.dispatch_ref.len(), crate::dispatch_ref::REF_LEN - 1);
    claim(&s, &node, &given);
    let holder = format!("{node}/{}", given.agent_id);
    assert_eq!(
        crate::dispatch_ref::unanswered_claim(
            s.hub.store(),
            "p",
            &task,
            &digest(&given.dispatch_ref),
            &holder,
        )
        .unwrap(),
        None
    );
    assert!(!done(&never_claimed(&s, &node, &given, 11_000)));
    assert_eq!(s.status(&task), TaskStatus::Claimed);
    s.end();
}

#[test]
fn a_plain_new_claim_removes_the_same_agents_earlier_provenance_and_claim_record() {
    let s = Stand::new(
        "t18985-same-agent-stale",
        &format!("{HOLD}take\"\n"),
        D2,
        false,
    );
    let task = s.add("First", v::TaskStage::Todo);
    // Both rows are advisory leftovers from a cleanup that failed after its board change committed. They belong to the previous claim.
    let reference = [9; crate::dispatch_ref::REF_LEN];
    let (key, bytes) = crate::dispatch_ref::bound_row(
        "p",
        &task,
        &crate::dispatch_ref::Provenance {
            user: "owner".into(),
            agent: "n2/d2".into(),
            run: [105; 16],
            verified: true,
            by_leader: false,
        },
        &reference,
    );
    s.hub.store().set_setting(&key, &bytes).unwrap();
    let (key, bytes) = crate::dispatch_ref::claim_row("p", &task, "n2/d2", &reference, 7);
    s.hub.store().set_setting(&key, &bytes).unwrap();
    let answer = s.call(
        "n2",
        "d2",
        "task_claim",
        &format!(r#"{{"task_id":"{task}"}}"#),
    );
    assert!(done(&answer), "a plain claim remains accepted");
    assert_eq!(s.status(&task), TaskStatus::Claimed);
    assert!(
        crate::dispatch_ref::get(s.hub.store(), "p", &task)
            .unwrap()
            .is_none(),
        "a new claim is not the owner's earlier give, even for the same agent and run"
    );
    assert_eq!(
        crate::dispatch_ref::unanswered_claim(
            s.hub.store(),
            "p",
            &task,
            &digest(&reference),
            "n2/d2",
        )
        .unwrap(),
        None,
        "no identity record of the earlier claim survives either"
    );
    s.end();
}
