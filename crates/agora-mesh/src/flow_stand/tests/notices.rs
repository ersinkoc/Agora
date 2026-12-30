//! t-17350: what the leader is told of a flow, and when, found by breaking [`super::super`] on purpose: each test here is a break no
//! other test of the engine noticed.
use super::*;

fn paused(why: Pause) -> (Flow, FlowRuntime) {
    let (flow, mut rt) = standing_at_a_give();
    rt.run.as_mut().unwrap().paused = Some(why);
    (flow, rt)
}

fn word(text: &str, task: Option<&str>) -> Owed {
    let notice = Notice {
        to: AgentId::new("lead"),
        node: NodeId::new("n"),
        flow: "f".into(),
        task: task.map(str::to_string),
        text: text.into(),
    };
    Owed::new(notice, 0)
}

fn texts(owed: &[Owed]) -> Vec<&str> {
    owed.iter().map(|o| o.notice.text.as_str()).collect()
}

#[test]
fn five_seconds_apart_are_a_sleep() {
    let s = std::time::Duration::from_secs;
    let mut a = Awake::default();
    a.parted(1_000_000, s(10));
    assert_eq!(a.parted(1_006_000, s(11)), Some(5_000));
    assert_eq!(a.parted(1_011_999, s(12)), None);
}

#[test]
fn a_review_left_starts_its_wait_again_for_another_card_and_after_one_that_was_done() {
    use agora_core::flow_run::EdgeKey;
    let (_, mut rt) = standing_at_a_give();
    let mut s = Spaced::default();
    let left = |rt: &mut FlowRuntime, times| {
        let run = rt.run.as_mut().unwrap();
        run.step = 1;
        run.loops.clear();
        if times > 0 {
            run.loops.insert((1, EdgeKey::GivenBack), times);
        }
    };
    left(&mut rt, 1);
    assert!(s.holds(P, SHA, &rt, 10_000));
    assert!(!s.holds(P, SHA, &rt, 20_000));
    rt.task = Some("t-2".into());
    assert!(s.holds(P, SHA, &rt, 20_000), "another card");
    left(&mut rt, 0);
    assert!(!s.holds(P, SHA, &rt, 30_000));
    left(&mut rt, 1);
    assert!(s.holds(P, SHA, &rt, 40_000), "left once more, later");
}

/// The machine's refusal is told in its own words, only while the run is refused, and not of the next refusal, which may have another
/// cause. The run itself keeps the words (t-17556).
#[test]
fn why_a_machine_refused_is_told_of_that_refusal_alone() {
    use crate::flow_drive::CheckRefusal;
    let kinds = [
        (CheckRefusal::Untaken, "did not take the flow"),
        (CheckRefusal::NotAllowed, "no longer lets the flow"),
    ];
    let (flow, refused) = paused(Pause::Refused);
    let (_, checks) = paused(Pause::ChecksSpent);
    let nothing = FlowRuntime::enabled(SHA);
    let plain = "refused its next step";
    for (why, own) in kinds {
        let mut now = 1_000;
        let mut due = |s: &mut Standing, rt: &FlowRuntime| {
            now += 100_000;
            s.due(P, SHA, &flow, &by(1), rt, now).unwrap_or_default()
        };
        let mut said = refused.clone();
        said.refused_why = Some(why);
        // Another cause, or none, comes between the two refusals.
        for between in [&checks, &nothing] {
            let mut s = Standing::default();
            let first = due(&mut s, &said);
            assert!(first.contains(own), "{first}");
            let other = due(&mut s, between);
            assert_eq!(other.contains("checks for this hour"), between == &checks);
            let next = due(&mut s, &refused);
            assert!(next.contains(plain), "{next}");
        }
        // The next refusal right after it is another cause, so it is told too.
        let mut s = Standing::default();
        assert!(due(&mut s, &said).contains(own));
        s.told(P, SHA, said.task.as_deref());
        assert_eq!(due(&mut s, &said), "", "told");
        assert!(due(&mut s, &refused).contains(plain));
    }
}

/// A flow that went on and stands still again for the same cause at the same step is told again.
#[test]
fn the_same_pause_after_the_flow_went_on_is_told_again() {
    let (flow, rt) = paused(Pause::StepsSpent);
    type Between = fn(&mut Standing, &Flow);
    let between: [(&str, Between); 3] = [
        ("went on", |s, flow| {
            // The same card without its pause.
            let (_, on) = standing_at_a_give();
            assert_eq!(s.due(P, SHA, flow, &by(1), &on, 50_000), None);
        }),
        ("no card", |s, _| {
            s.retain_flows(|_, _, card| card.is_empty())
        }),
        ("out of force", |s, _| s.retain_flows(|_, _, _| false)),
    ];
    for (how, between) in between {
        let mut s = Standing::default();
        assert!(s.due(P, SHA, &flow, &by(1), &rt, 1_000).is_some());
        s.told(P, SHA, rt.task.as_deref());
        assert_eq!(s.due(P, SHA, &flow, &by(1), &rt, 40_000), None, "told");
        between(&mut s, &flow);
        assert!(s.due(P, SHA, &flow, &by(1), &rt, 60_000).is_some(), "{how}");
    }
}

#[test]
fn a_clock_set_back_starts_the_ten_minutes_again_and_adds_nothing() {
    let (flow, rt) = standing_at_a_give();
    let mut s = Standing::default();
    let mut due = |now| s.due(P, SHA, &flow, &by(1), &rt, now).is_some();
    assert!(!due(90_000_000));
    assert!(!due(5_000));
    assert!(!due(4_999 + UNGIVEN_MS));
    assert!(due(5_000 + UNGIVEN_MS));
}

#[test]
fn an_agent_away_for_long_is_owed_the_newest_words_only_and_for_an_hour() {
    let mut s = Standing::default();
    for n in 0..=MAX_OWED {
        s.owe_after(word(&n.to_string(), None), 0, 0);
    }
    assert_eq!(s.owed.len(), MAX_OWED);
    assert_eq!(s.owed[0].notice.text, "1", "the oldest went");
    assert_eq!(s.take_owed(OWED_MS - 1).len(), MAX_OWED);
    s.owe_after(word("late", None), 0, 0);
    assert!(s.take_owed(OWED_MS).is_empty(), "its hour is over");
}

#[test]
fn words_reach_an_agent_in_the_order_they_were_said() {
    let mut s = Standing::default();
    s.owe_after(word("first", None), 0, 0);
    let first = s.take_owed(0);
    s.owe_after(word("second", None), 1, 0);
    // The first comes back from a machine that did not answer, and is to wait; the second is due.
    for owed in first {
        s.owe_after(owed, 2, RETRY_MS);
    }
    let taken = s.take_owed(3);
    assert_eq!(texts(&taken), ["first", "second"]);
    let posts = s.posts(taken, 3);
    assert_eq!(posts.len(), 1);
    assert_eq!(texts(&posts[0]), ["first", "second"]);
}

#[test]
fn a_standstill_told_too_late_is_not_said_when_the_flow_stands_for_another_cause() {
    let (flow, steps) = paused(Pause::StepsSpent);
    let (_, checks) = paused(Pause::ChecksSpent);
    let mut s = Standing::default();
    let said = s.due(P, SHA, &flow, &by(1), &steps, 1_000).unwrap();
    let mut owed = word(&said, Some("t-1"));
    owed.project = P.into();
    owed.stands = Some(SHA);
    s.owe_after(owed.clone(), 1_000, 0);
    assert_eq!(texts(&s.take_owed(1_001)), [said.as_str()], "still true");
    s.owe_after(owed, 1_002, 0);
    s.due(P, SHA, &flow, &by(1), &checks, 2_000);
    assert!(s.take_owed(2_001).is_empty());
}

#[test]
fn a_post_without_an_answer_holds_the_next_one_for_two_minutes_only() {
    let mut s = Standing::default();
    assert_eq!(s.posts(vec![word("one", None)], 0).len(), 1);
    assert!(s.posts(vec![word("two", None)], OUT_MS - 1).is_empty());
    let kept = s.take_owed(OUT_MS);
    let posts = s.posts(kept, OUT_MS);
    assert_eq!(posts.len(), 1);
    assert_eq!(texts(&posts[0]), ["two"]);
}

#[test]
fn what_one_post_has_no_room_for_goes_in_the_next() {
    let mut s = Standing::default();
    let long = |c: char| c.to_string().repeat(MAX_POST / 2 - 100);
    let huge = "h".repeat(MAX_POST + 1);
    let all = [long('a'), long('b'), long('c'), huge, "end".into()];
    let mut taken: Vec<Owed> = all.iter().map(|t| word(t, None)).collect();
    let mut said = Vec::new();
    let mut now = 0;
    while !taken.is_empty() {
        let posts = s.posts(taken, now);
        let [post] = posts.as_slice() else {
            panic!("one post for the agent, not {}", posts.len());
        };
        assert!(post.len() == 1 || post_text(post).len() <= MAX_POST);
        said.push(post.len());
        assert_eq!(
            texts(post),
            all[said.iter().sum::<usize>() - post.len()..][..post.len()]
        );
        s.answered(post);
        now += 1;
        taken = s.take_owed(now);
    }
    assert_eq!(said, [2, 1, 1, 1]);
}

/// t-17238: a notice that says also what older ones said carries their numbers, however often it was itself replaced.
#[test]
fn the_answer_to_a_notice_is_the_answer_to_all_it_took_the_place_of() {
    let numbered = |id| {
        let mut o = word(&format!("word {id}"), Some("t-1"));
        o.id = Some(id);
        o
    };
    let mut s = Standing::default();
    let first = s.posts(vec![numbered(1), numbered(2)], 0).remove(0);
    s.answered(&first);
    for owed in first {
        s.owe_after(owed, 1, 0);
    }
    s.owe_after(numbered(3), 2, 0);
    let taken = s.take_owed(3);
    let posts = s.posts(taken, 3);
    assert_eq!(texts(&posts[0]), ["word 3"]);
    let mut ids: Vec<u64> = posts[0][0].acked_ids().collect();
    ids.sort_unstable();
    assert_eq!(ids, [1, 2, 3]);
}

#[test]
fn a_flow_out_of_force_is_asked_for_anew() {
    let (_, rt) = standing_at_a_give();
    let mut u = Untaken::default();
    assert_eq!(u.again(P, &by(1), &rt, 1_000), Some(1_000));
    assert_eq!(u.again(P, &by(1), &rt, 2_000), Some(2_000));
    u.retain_flows(|_, _, _| false);
    assert_eq!(u.again(P, &by(1), &rt, 3_000), Some(1_000));
}
