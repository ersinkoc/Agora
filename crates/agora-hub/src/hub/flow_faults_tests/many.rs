//! t-15782 (ADR-0169 Amendment G, build step c): a shared flow with several cards in hand.

use super::*;
use std::collections::{BTreeMap, BTreeSet};

/// A developer works, a reviewer reads it; a refusal goes back to a developer.
const REVIEWED: &str = "slots = [\"developer\", \"reviewer\"]\n\n\
    [[steps]]\nid = \"take\"\nkind = \"take\"\nnext = \"work\"\n\n\
    [[steps]]\nid = \"work\"\nkind = \"give\"\nslot = \"developer\"\nnext = \"worked\"\n\n\
    [[steps]]\nid = \"worked\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"look\"\ngiven_back = \"work\"\n\n\
    [[steps]]\nid = \"look\"\nkind = \"give\"\nslot = \"reviewer\"\nnext = \"looked\"\n\n\
    [[steps]]\nid = \"looked\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"take\"\n\
    given_back = { to = \"work\", note = \"Read the review.\", max = 9 }\n";
const HELD: &str = "slots = [\"developer\"]\n\n\
    [[steps]]\nid = \"take\"\nkind = \"take\"\nnext = \"work\"\n\n\
    [[steps]]\nid = \"work\"\nkind = \"give\"\nslot = \"developer\"\nnext = \"worked\"\n\n\
    [[steps]]\nid = \"worked\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"take\"\n";
const THREE: &[(&str, &str, u8)] = &[("n1", "d1", 3), ("n1", "d3", 7), ("n2", "d2", 5)];

/// A give the hub sent: its machine, what it says, and the run it was made from.
struct Out {
    node: String,
    give: v::TaskDispatch,
    before: agora_mesh::flow_drive::FlowRuntime,
}

/// A stand whose flow `steps` may have `at_once` cards, with `developers` and, for its slot, `reviewers`; enabled.
fn many(
    tag: &str,
    at_once: u8,
    steps: &str,
    developers: &[(&str, &str, u8)],
    reviewers: &[(&'static str, &'static str, u8)],
    budget: Option<v::FlowBudget>,
) -> Stand {
    many_with(tag, at_once, steps, developers, reviewers, budget, false)
}

/// [`many`], on a board with Review or without.
fn many_with(
    tag: &str,
    at_once: u8,
    steps: &str,
    developers: &[(&str, &str, u8)],
    reviewers: &[(&'static str, &'static str, u8)],
    budget: Option<v::FlowBudget>,
    review_on: bool,
) -> Stand {
    let mut s = Stand::new(tag, "take\"\n", developers, review_on);
    s.flow = format!("format = 1\nname = \"triage\"\nat_once = {at_once}\n{steps}").into_bytes();
    s.budget = budget;
    s.reviewers = reviewers.to_vec();
    s.links.clear();
    s.connect();
    for (node, agent, first) in reviewers {
        let set = v::TeamRoleSet {
            project_id: "p".into(),
            expected_team_version: s.hub.boards.team("p").version(),
            agent: Some(v::TeamAgentIdentity {
                node_id: node.to_string(),
                agent_id: agent.to_string(),
                first_run_id: vec![*first; 16],
            }),
            expected_run_id: vec![first + 100; 16],
            change: Some(v::team_role_set::Change::Role(v::TeamRole::Reviewer as i32)),
        };
        let set = v::CommandRequest {
            command: Some(Cmd::TeamRoleSet(set)),
            ..Default::default()
        };
        let made = s.hub.shared_team_command(&set, "owner", s.now);
        made.unwrap().unwrap();
    }
    s
}

impl Stand {
    fn runs(&self) -> agora_mesh::flow_runs::FlowRuns {
        let sha256 = self.hub.boards.flow("p").unwrap().0.sha256;
        self.hub.boards.runs_by("p", &sha256).unwrap().runs
    }

    /// A pass a second later, and the gives it sent.
    fn pass(&mut self) -> Vec<Out> {
        self.now += 1_000;
        self.drive(0);
        let mut sends = self.hub.take_flow_sends();
        let gives = self.sent().0.into_iter();
        gives
            .filter_map(|(node, give)| {
                let of = |s: &flows::FlowSend| s.reference == give.dispatch_ref;
                let at = sends.iter().position(of)?;
                let before = sends.remove(at).before;
                Some(Out { node, give, before })
            })
            .collect()
    }

    fn answer(&self, out: &Out, answer: GiveAnswer) {
        let reference = &out.give.dispatch_ref;
        self.hub
            .flow_give_answered("p", reference, &out.before, answer, self.now);
    }

    /// The agent claims the card it was given; whether the board let it.
    fn claims(&self, out: &Out) -> bool {
        let d = &out.give;
        let claim = format!(r#"{{"task_id":"{}"}}"#, d.task_id);
        let a = self.call_with(
            &out.node,
            &d.agent_id,
            "task_claim",
            &claim,
            &d.dispatch_ref,
        );
        done(&a)
    }

    /// Who holds which card, by the board.
    fn hands(&self) -> BTreeMap<String, Vec<String>> {
        let mut hands = BTreeMap::<String, Vec<String>>::new();
        for id in self.runs().held() {
            let card = self.hub.boards.board_task("p", id).unwrap();
            if let (TaskStatus::Claimed, Some(owner)) = (card.status, card.owner) {
                let of = hands.entry(owner.as_str().to_string()).or_default();
                of.push(id.clone());
            }
        }
        hands
    }

    fn says(&self, holder: &str, tool: &str, args: &str) {
        let (node, agent) = holder.split_once('/').unwrap();
        let a = self.call(node, agent, tool, args);
        assert!(done(&a), "{holder} {tool} {args}: {:?}", a.verdict);
    }

    fn reports(&self, holder: &str, task: &str) {
        let args = format!(r#"{{"task_id":"{task}","summary":"done"}}"#);
        self.says(holder, "task_complete", &args);
    }

    /// Passes until nothing more is given, each give claimed at once.
    fn settle(&mut self) {
        for _ in 0..6 {
            for out in self.pass() {
                assert!(self.claims(&out), "{}", out.give.task_id);
                self.answer(&out, GiveAnswer::Done);
            }
        }
    }
}

/// Decisions 1, 3 and 4: a card is taken for a free hand only, up to the number the owner signed; the others stay in To do, where an agent may
/// take them itself.
#[test]
fn a_card_is_taken_for_a_free_hand_only() {
    for (at_once, developers, taken) in [(1, 3, 1), (2, 3, 2), (5, 3, 3), (5, 2, 2), (5, 1, 1)] {
        let tag = format!("hands-{at_once}-{developers}");
        let mut s = many(&tag, at_once, HELD, &THREE[..developers], &[], None);
        let cards: Vec<String> = (0..5)
            .map(|n| s.add(&format!("Card {n}"), v::TaskStage::Todo))
            .collect();
        s.enable().unwrap();
        s.settle();
        assert_eq!(s.runs().cards(), taken, "{at_once} for {developers}");
        assert_eq!(s.hands().len(), taken, "each with an agent of its own");
        let open = cards.iter().filter(|c| s.status(c) == TaskStatus::Open);
        assert_eq!(open.count(), 5 - taken);
        s.end();
    }
}

/// An agent with a card of its own is no free hand: the flow takes nothing for it, and what it took goes to nobody else.
#[test]
fn an_agent_with_a_card_of_its_own_is_no_free_hand() {
    let mut s = many("own", 3, HELD, &THREE[..2], &[], None);
    let own = s.add("Own", v::TaskStage::Unspecified);
    let claim = format!(r#"{{"task_id":"{own}"}}"#);
    s.says("n1/d1", "task_claim", &claim);
    for n in 0..3 {
        s.add(&format!("Card {n}"), v::TaskStage::Todo);
    }
    s.enable().unwrap();
    s.settle();
    assert_eq!(s.hands().keys().collect::<Vec<_>>(), ["n1/d3"]);
    assert_eq!(s.runs().cards(), 1);
    s.end();
}

/// Decision 6: with the owner's tasks used up no more is taken, and the cards in hand go on; the flow has spent its budget with the last one.
#[test]
fn a_spent_budget_stops_no_card_in_hand() {
    let budget = v::FlowBudget {
        tasks: 2,
        ..Default::default()
    };
    let mut s = many("spent", 3, HELD, THREE, &[], Some(budget));
    for n in 0..3 {
        s.add(&format!("Card {n}"), v::TaskStage::Todo);
    }
    s.enable().unwrap();
    s.settle();
    assert_eq!(
        (s.runs().cards(), s.runs().state()),
        (2, FlowState::Enabled)
    );
    for left in [1, 0] {
        let (holder, cards) = s.hands().pop_first().unwrap();
        s.reports(&holder, &cards[0]);
        s.settle();
        assert_eq!(s.runs().cards(), left);
        let state = match left {
            0 => FlowState::BudgetSpent,
            _ => FlowState::Enabled,
        };
        assert_eq!(s.runs().state(), state, "{left} left");
    }
    s.end();
}

/// Decision 8: a give on its way is waited for by its own card. What another card does meanwhile neither refuses its claim nor sends it
/// a second time.
#[test]
fn a_give_on_its_way_stands_while_another_card_moves_on() {
    let mut s = many("way", 2, HELD, &THREE[..2], &[], None);
    for n in 0..3 {
        s.add(&format!("Card {n}"), v::TaskStage::Todo);
    }
    s.enable().unwrap();
    let mut out = s.pass();
    out.extend(s.pass());
    assert_eq!(out.len(), 2, "two gives at once");
    let (late, first) = (out.pop().unwrap(), out.pop().unwrap());
    assert!(s.claims(&first));
    s.answer(&first, GiveAnswer::Done);
    let holder = format!("{}/{}", first.node, first.give.agent_id);
    s.reports(&holder, &first.give.task_id);
    for third in s.pass().into_iter().chain(s.pass()) {
        assert_ne!(third.give.task_id, late.give.task_id, "sent once");
        assert_eq!(third.give.agent_id, first.give.agent_id, "the free one");
    }
    assert!(s.claims(&late), "its run stands where it stood");
    s.answer(&late, GiveAnswer::Done);
    s.end();
}

/// t-17556 and t-15780 with several cards: each paused card says its own reason and shows its own check's output, also when the hub started
/// again.
#[test]
fn two_paused_cards_each_say_their_own_reason_and_output() {
    let steps = HELD.replace(
        "next = \"take\"\n",
        "next = \"tests\"\n\n\
        [[steps]]\nid = \"tests\"\nkind = \"check\"\nargv = [\"true\"]\ntimeout_s = 30\nnext = \"passed\"\n\n\
        [[steps]]\nid = \"passed\"\nkind = \"branch\"\nif_true = \"take\"\n\
        if_false = { to = \"work\", max = 2, note = \"The tests failed.\", tail = true }\n",
    );
    let two = [THREE[0], THREE[2]];
    let mut s = many("two-paused", 2, &steps, &two, &[], None);
    for n in 0..2 {
        s.add(&format!("Card {n}"), v::TaskStage::Todo);
    }
    s.enable().unwrap();
    s.settle();
    let hands = s.hands();
    assert_eq!(hands.len(), 2, "{hands:?}");
    for (holder, cards) in &hands {
        s.reports(holder, &cards[0]);
    }
    let mut checks = Vec::new();
    for _ in 0..3 {
        s.now += 1_000;
        s.drive(0);
        checks.extend(s.sent().1);
    }
    assert_eq!(checks.len(), 2);
    for check in &checks {
        let id = check.run_id.clone().try_into().unwrap();
        let failed = agora_mesh::flow_drive::Checked::Ran {
            outcome: false,
            tail: Some(format!("{} failed", check.agent_id)),
        };
        s.hub.check_came_back(&id);
        s.hub.flow_check_answered("p", id, failed, s.now);
    }
    // No machine allows a give of the first card any more, one after the other; the second's is refused for another reason.
    let by: BTreeMap<_, _> = hands.iter().map(|(h, c)| (h.as_str(), &c[0])).collect();
    let mut asked = 0;
    for _ in 0..5 {
        for out in s.pass() {
            asked += 1;
            let code = match &out.give.task_id == by["n1/d1"] {
                true => ErrorCode::FlowPolicyOff,
                false => ErrorCode::TaskReviewerIsAuthor,
            };
            s.answer(&out, GiveAnswer::Refused(code, String::new()));
        }
    }
    assert_eq!(asked, 3, "the first card was offered to both");
    let said = |why: &str, output: &str| (why.to_string(), output.to_string());
    let want = BTreeMap::from([
        (by["n1/d1"].clone(), said("not_allowed", "d1 failed")),
        (by["n2/d2"].clone(), said("refused", "d2 failed")),
    ]);
    let shown = |s: &Stand| -> BTreeMap<String, (String, String)> {
        let (kept, _) = s.hub.boards.flow("p").unwrap();
        let (statement, _) = agora_protocol::flow::record_parts(&kept.statement).unwrap();
        let rows = s.runs().rows().into_iter();
        rows.map(|rt| {
            let card = rt.card(&statement);
            (rt.task.unwrap(), (card.paused_why, card.check_output))
        })
        .collect()
    };
    assert_eq!(shown(&s), want);
    again(&mut s, None);
    assert_eq!(shown(&s), want, "after a restart");
    s.end();
}

/// Decision 7: the owner's Stop of one card ends that run only, and only the machine of that card hears of it (Amendment H), at once and
/// when it is connected again. The place is free for the next card.
#[test]
fn a_stop_for_one_card_leaves_the_others() {
    let two = [THREE[0], THREE[2]];
    let mut s = many("stop", 2, HELD, &two, &[], None);
    for n in 0..2 {
        s.add(&format!("Card {n}"), v::TaskStage::Todo);
    }
    s.enable().unwrap();
    s.settle();
    let cards: Vec<String> = s.runs().held().cloned().collect();
    let hands = s.hands();
    let holder_of = |card: &String| hands.iter().find(|(_, c)| c[0] == *card).unwrap().0;
    let (stays, stopped_node) = (holder_of(&cards[0]), holder_of(&cards[1]));
    let node = stopped_node.split('/').next().unwrap();
    let mut links = ["n1", "n2"].map(|name| {
        let words = [
            "task.dispatch",
            agora_protocol::handshake::FLOW_SHARED_V1,
            agora_protocol::handshake::FLOW_STOP_TASK_V1,
        ];
        let words = words.map(str::to_string).to_vec();
        let link = s.hub.router().register_with_capabilities(name, words);
        (name, link)
    });
    let stop = v::CommandRequest {
        command: Some(Cmd::FlowStop(v::FlowStop {
            project_id: "p".into(),
            flow_sha256: s.runs().sha256().to_vec(),
            task_id: cards[1].clone(),
        })),
        ..Default::default()
    };
    let stopped = s.hub.shared_flow_command(&stop, "owner", s.now);
    stopped.unwrap().unwrap();
    for (name, (_, rx)) in &mut links {
        let mut heard = Vec::new();
        while let Ok(item) = rx.try_recv() {
            if let crate::router::ToNode::Command { request, .. } = item {
                if let Some(Cmd::FlowStop(stop)) = request.command {
                    heard.push(stop.task_id);
                }
            }
        }
        let g = s.hub.lock();
        let again = s.hub.flow_stopped_tasks_relay(&g, "p", name);
        drop(g);
        let told = usize::from(*name == node);
        assert_eq!(heard, cards[1..][..told], "{name}");
        assert_eq!(again.len(), told, "{name} connected again");
    }
    s.settle();
    assert_eq!(s.runs().held().collect::<Vec<_>>(), [&cards[0]]);
    assert_eq!(s.runs().state(), FlowState::Enabled);
    assert_eq!(s.hands()[stays], cards[..1], "goes on");
    assert_eq!(
        s.status(&cards[1]),
        TaskStatus::Claimed,
        "stays with its agent"
    );
    s.end();
}

/// A small generator: each seed is one order of events, the same at every run.
struct Dice(u64);

impl Dice {
    fn under(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

/// Three developers, two reviewers and ten cards, in a random order of claims, reports, refusals, answers that come late or never, and
/// restarts of the hub: no card in two runs, no agent with two cards, none forgotten.
#[test]
fn ten_cards_in_any_order_are_each_done_once() {
    let (mut restarts, mut refusals, mut most) = (0, 0, 0);
    for seed in 1..=12u64 {
        let mut dice = Dice(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let reviewers = [("n1", "r1", 9), ("n2", "r2", 11)];
        let mut s = many(
            &format!("ten-{seed}"),
            6,
            REVIEWED,
            THREE,
            &reviewers,
            Some(v::FlowBudget {
                tasks: 20,
                ..Default::default()
            }),
        );
        let cards: Vec<String> = (0..10)
            .map(|n| s.add(&format!("Card {n}"), v::TaskStage::Todo))
            .collect();
        s.enable().unwrap();
        let mut out: Vec<Out> = Vec::new();
        let mut finished = false;
        for _ in 0..900 {
            out.extend(s.pass());
            if dice.under(40) == 0 {
                again(&mut s, None);
                out.clear();
                restarts += 1;
            }
            // Machines answer in any order, some late.
            while !out.is_empty() && dice.under(3) > 0 {
                let one = out.swap_remove(dice.under(out.len() as u64) as usize);
                let answer = match dice.under(8) {
                    0 => GiveAnswer::Wait,
                    // Claimed, and the answer lost.
                    1 => {
                        s.claims(&one);
                        continue;
                    }
                    _ if s.claims(&one) => GiveAnswer::Done,
                    _ => GiveAnswer::Refused(ErrorCode::TaskReviewerIsAuthor, String::new()),
                };
                s.answer(&one, answer);
            }
            for (holder, held) in s.hands() {
                assert_eq!(held.len(), 1, "seed {seed}: {holder} has {held:?}");
                let reviews = holder.contains("/r");
                match dice.under(12) {
                    0..=2 => s.reports(&holder, &held[0]),
                    3 if reviews => {
                        let args = format!(r#"{{"task_id":"{}","reason":"a gap"}}"#, held[0]);
                        s.says(&holder, "task_release", &args);
                        refusals += 1;
                    }
                    _ => {}
                }
            }
            let runs = s.runs();
            let held: Vec<&String> = runs.held().collect();
            let once: BTreeSet<&&String> = held.iter().collect();
            assert_eq!(once.len(), held.len(), "seed {seed}: a card in two runs");
            for rt in runs.rows() {
                let why = rt.run.as_ref().and_then(|r| r.paused);
                assert_eq!(why, None, "seed {seed}: {:?} stands still", rt.task);
            }
            assert_eq!(runs.state(), FlowState::Enabled, "seed {seed}");
            most = most.max(runs.cards());
            if runs.cards() == 0 && cards.iter().all(|c| s.status(c) == TaskStatus::Done) {
                finished = true;
                break;
            }
        }
        let left: Vec<_> = cards.iter().map(|c| (c, s.status(c))).collect();
        assert!(finished, "seed {seed}: {left:?}, {:?}", s.runs());
        assert_eq!(s.runs().used().tasks_taken, 10, "seed {seed}: each once");
        s.end();
    }
    assert!(restarts > 5 && refusals > 5, "{restarts} {refusals}");
    assert!(most > 3, "several at once: {most}");
}

/// Two developers who also review for each other: while the other one is at a card, the only one free is the author. The review waits for
/// the other one; nobody has refused it, and the owner has nothing to mend.
#[test]
fn a_review_waits_for_the_other_agent_and_is_not_refused_by_its_author() {
    let steps = REVIEWED
        .replace(", \"reviewer\"", "")
        .replace("slot = \"reviewer\"", "slot = \"developer\"");
    let mut s = many("each-other", 2, &steps, &THREE[..2], &[], None);
    for n in 0..2 {
        s.add(&format!("Card {n}"), v::TaskStage::Todo);
    }
    s.enable().unwrap();
    s.settle();
    let hands = s.hands();
    assert_eq!(hands.len(), 2, "{hands:?}");
    let (author, card) = hands.iter().next().unwrap();
    s.reports(author, &card[0]);
    for _ in 0..4 {
        for out in s.pass() {
            let answer = match s.claims(&out) {
                true => GiveAnswer::Done,
                false => GiveAnswer::Refused(ErrorCode::TaskReviewerIsAuthor, String::new()),
            };
            s.answer(&out, answer);
        }
    }
    let paused = |s: &Stand| -> Vec<_> {
        let runs = s.runs().rows();
        runs.iter()
            .map(|r| r.run.as_ref().unwrap().paused)
            .collect()
    };
    assert_eq!(paused(&s), [None, None]);
    // The other one is done with its card: the review is theirs.
    let (other, theirs) = hands.iter().nth(1).unwrap();
    s.reports(other, &theirs[0]);
    s.settle();
    assert_eq!(paused(&s), [None, None]);
    assert_eq!(
        s.hands().len(),
        2,
        "each reviews the other's: {:?}",
        s.hands()
    );
    s.end();
}

/// Work a reviewer sends back goes to the agent that wrote it when that one is free, whatever its place in the team; with it at another card,
/// to the next free one.
#[test]
fn work_sent_back_goes_to_its_author_when_free() {
    for author_free in [true, false] {
        let reviewers = [("n1", "r1", 9)];
        let tag = format!("author-{author_free}");
        let mut s = many(&tag, 3, REVIEWED, &THREE[..2], &reviewers, None);
        for n in 0..2 {
            s.add(&format!("Card {n}"), v::TaskStage::Todo);
        }
        s.enable().unwrap();
        s.settle();
        let of = |s: &Stand, who: &str| s.hands().get(who).map(|cards| cards[0].clone());
        let card = of(&s, "n1/d3").unwrap();
        s.reports("n1/d3", &card);
        s.settle();
        let review = of(&s, "n1/r1").unwrap();
        s.reports("n1/d1", &of(&s, "n1/d1").unwrap());
        if !author_free {
            let own = s.add("Own", v::TaskStage::Unspecified);
            let claim = format!(r#"{{"task_id":"{own}"}}"#);
            s.says("n1/d3", "task_claim", &claim);
        }
        let back = format!(r#"{{"task_id":"{review}","reason":"a gap"}}"#);
        s.says("n1/r1", "task_release", &back);
        s.settle();
        let to = if author_free { "n1/d3" } else { "n1/d1" };
        assert_eq!(of(&s, to), Some(card), "{:?}", s.hands());
        s.end();
    }
}

/// The same with work the person returns: its card is open again and names no holder.
#[test]
fn work_the_person_returns_goes_to_its_author_when_free() {
    let steps = HELD.replace(
        "next = \"take\"\n",
        "next = \"look\"\n\n\
        [[steps]]\nid = \"look\"\nkind = \"ask\"\nfor = \"review\"\nnext = \"take\"\n\
        returned = { to = \"work\", max = 2 }\n",
    );
    let mut s = many_with("returned-many", 2, &steps, &THREE[..2], &[], None, true);
    for n in 0..2 {
        s.add(&format!("Card {n}"), v::TaskStage::Todo);
    }
    s.enable().unwrap();
    s.settle();
    for (holder, cards) in s.hands() {
        s.reports(&holder, &cards[0]);
        if holder == "n1/d3" {
            s.settle();
            review(&s, &cards[0], v::TaskReviewDecision::Return);
            s.settle();
            assert_eq!(s.hands().get(&holder), Some(&cards), "{:?}", s.hands());
        }
    }
    assert_eq!(s.hands().len(), 1);
    s.end();
}

/// t-18359: the person returns work while its only developer is at another card. The run is stored at the give it goes to, once, with the note
/// for it, also over a restart of the hub; the leader hears after ten minutes; and the give is made once when the developer is free.
#[test]
fn returned_work_that_waits_for_its_developer_stands_at_its_give() {
    let steps = REVIEWED.replace(
        "for = \"reported\"\nnext = \"take\"\n",
        "for = \"reported\"\nnext = \"ask\"\n",
    )
        + "\n[[steps]]\nid = \"ask\"\nkind = \"ask\"\nfor = \"review\"\nnext = \"take\"\n\
         returned = { to = \"work\", note = \"Changes asked.\", max = 2 }\n";
    for (at_ask, restart) in [(false, false), (true, false), (false, true), (true, true)] {
        let tag = format!("returned-busy-{at_ask}-{restart}");
        let reviewers = [("n2", "r2", 9)];
        let mut s = many_with(&tag, 2, &steps, &THREE[..1], &reviewers, None, true);
        let first = s.add("Card 0", v::TaskStage::Todo);
        s.enable().unwrap();
        s.settle();
        s.reports("n1/d1", &first);
        s.settle();
        let review_card = s.hands()["n2/r2"][0].clone();
        let second = s.add("Card 1", v::TaskStage::Todo);
        s.settle();
        assert_eq!(s.hands()["n1/d1"], std::slice::from_ref(&second), "{tag}");
        if at_ask {
            s.reports("n2/r2", &review_card);
            s.settle();
        }
        let run = |s: &Stand| s.runs().lane_named(Some(&first)).unwrap().run.unwrap();
        assert_eq!(run(&s).step, if at_ask { 5 } else { 4 }, "{tag}");
        review(&s, &first, v::TaskReviewDecision::Return);
        assert!(s.pass().is_empty(), "{tag}: nobody is free");
        let kept = run(&s);
        assert_eq!(
            (kept.step, &kept.phase, kept.loop_count),
            (1, &agora_core::flow_run::Phase::At, 1),
            "{tag}"
        );
        assert_eq!(kept.last_note.as_deref(), Some("Changes asked."), "{tag}");
        let stored = |s: &Stand| {
            crate::store::EventStore::setting(s.hub.store(), "board.p")
                .unwrap()
                .unwrap()
        };
        let once = stored(&s);
        for _ in 0..3 {
            assert!(s.pass().is_empty(), "{tag}: nobody is free");
        }
        assert_eq!(stored(&s), once, "{tag}: written once, not at every look");
        if restart {
            super::again(&mut s, None);
            assert!(s.pass().is_empty(), "{tag}: nobody is free");
            assert_eq!(run(&s), kept, "{tag}");
        } else {
            s.now += 601_000;
            s.drive(0);
            let told = posts(&mut s);
            let waited = told.iter().filter(|(_, _, text)| {
                text.contains("waited ten minutes") && text.contains(first.as_str())
            });
            assert_eq!(waited.count(), 1, "{tag}: {told:?}");
        }
        s.reports("n1/d1", &second);
        let mut given = 0;
        for _ in 0..4 {
            for out in s.pass() {
                given += usize::from(out.give.task_id == first);
                assert!(s.claims(&out), "{tag}: {}", out.give.task_id);
                s.answer(&out, GiveAnswer::Done);
            }
        }
        assert_eq!(given, 1, "{tag}: one prompt");
        assert_eq!(s.hands()["n1/d1"], std::slice::from_ref(&first), "{tag}");
        assert_eq!(run(&s).loop_count, 1, "{tag}: one Return");
        s.end();
    }
}

/// t-18359: the returned work waits at its give, the owner stops the flow, and the developer takes the card by itself. Started again, the flow
/// goes on with that agent: the run does not end or pause, and no second prompt goes out.
#[test]
fn returned_work_taken_while_the_flow_was_stopped_goes_on_with_its_agent() {
    let steps = HELD.replace("next = \"take\"\n", "next = \"ask\"\n")
        + "\n[[steps]]\nid = \"ask\"\nkind = \"ask\"\nfor = \"review\"\nnext = \"take\"\n\
         returned = { to = \"work\", max = 2 }\n";
    let mut s = many_with("returned-taken", 2, &steps, &THREE[..1], &[], None, true);
    let first = s.add("Card 0", v::TaskStage::Todo);
    s.enable().unwrap();
    s.settle();
    s.reports("n1/d1", &first);
    s.settle();
    let second = s.add("Card 1", v::TaskStage::Todo);
    s.settle();
    review(&s, &first, v::TaskReviewDecision::Return);
    assert!(s.pass().is_empty(), "nobody is free");
    let run = |s: &Stand| s.runs().lane_named(Some(&first)).and_then(|rt| rt.run);
    assert_eq!(run(&s).unwrap().step, 1);
    let claim = format!(r#"{{"task_id":"{first}"}}"#);
    let kept = s.call("n1", "d1", "task_claim", &claim);
    assert!(!done(&kept), "the flow's while it runs");
    let sha256 = s.hub.boards.flow("p").unwrap().0.sha256;
    stop(&s, &sha256);
    s.reports("n1/d1", &second);
    s.says("n1/d1", "task_claim", &claim);
    s.enable().unwrap();
    for _ in 0..3 {
        let gives = s.pass();
        assert!(gives.iter().all(|out| out.give.task_id != first));
    }
    let on = run(&s).expect("the run goes on");
    assert_eq!((on.step, on.paused, on.loop_count), (2, None, 1));
    s.reports("n1/d1", &first);
    s.settle();
    assert_eq!(run(&s).unwrap().step, 3, "its next report is read");
    s.end();
}

/// An agent whose own work waits for another one's review is a free hand: the flow takes the next card for it and it does not stand idle.
#[test]
fn an_author_whose_review_waits_gets_the_next_card() {
    let steps = REVIEWED
        .replace(", \"reviewer\"", "")
        .replace("slot = \"reviewer\"", "slot = \"developer\"");
    let mut s = many("idle-author", 3, &steps, &THREE[..2], &[], None);
    let cards: Vec<String> = (0..3)
        .map(|n| s.add(&format!("Card {n}"), v::TaskStage::Todo))
        .collect();
    s.enable().unwrap();
    s.settle();
    let hands = s.hands();
    assert_eq!(hands.len(), 2, "{hands:?}");
    let (author, card) = hands.iter().next().unwrap();
    s.reports(author, &card[0]);
    s.settle();
    assert_eq!(s.hands().get(author), Some(&vec![cards[2].clone()]));
    s.end();
}

/// Two slots of one role: a review that a free agent may do comes before a new card, though the new one is for the other slot.
#[test]
fn a_review_that_waits_comes_before_a_new_card_of_another_slot() {
    let mut s = many("one-role", 3, REVIEWED, &THREE[..2], &[], None);
    let first = s.add("Card 0", v::TaskStage::Todo);
    s.enable().unwrap();
    s.settle();
    let (author, _) = s.hands().pop_first().unwrap();
    s.reports(&author, &first);
    // The other one's machine cannot take the review yet; a new card is put in To do meanwhile.
    let mut put_off = false;
    for _ in 0..3 {
        for out in s.pass() {
            s.answer(&out, GiveAnswer::Wait);
            put_off = true;
        }
    }
    assert!(put_off, "the review was given out");
    let own = s.add("Own", v::TaskStage::Unspecified);
    s.says(&author, "task_claim", &format!(r#"{{"task_id":"{own}"}}"#));
    let second = s.add("Card 1", v::TaskStage::Todo);
    for _ in 0..3 {
        for out in s.pass() {
            s.answer(&out, GiveAnswer::Wait);
        }
    }
    assert!(
        !s.runs().held().any(|id| *id == second),
        "the only free one is for the review"
    );
    s.end();
}

/// t-17357: one machine restarted with its prompt still waiting. Only that card goes out again.
#[test]
fn not_delivered_retries_only_the_card_that_lost_its_prompt() {
    let mut s = many("lost-prompt", 2, HELD, &[THREE[0], THREE[2]], &[], None);
    for title in ["First", "Second"] {
        s.add(title, v::TaskStage::Todo);
    }
    s.enable().unwrap();
    s.settle();
    let hands = s.hands();
    let task = &hands["n2/d2"][0];
    let other = &hands["n1/d1"][0];
    let other_claim = claim_of(&s, other);
    let lost = v::DispatchFailureReason::NotDelivered;
    for attempt in 1..=4 {
        let claim = claim_of(&s, task);
        assert!(done(&given_back_untyped(&s, task, claim, lost)));
        assert!(!done(&given_back_untyped(&s, task, claim, lost)));
        if attempt == 2 {
            again(&mut s, None);
        }
        if attempt <= 3 {
            s.settle();
            assert_eq!(s.hands(), hands, "attempt {attempt}");
            assert!(claim_of(&s, task) > claim);
        } else {
            let mut notices = Vec::new();
            for at in 2..6 {
                s.drive(at * 1_000);
                notices.extend(posts(&mut s));
            }
            assert_eq!(why_given_back(&s, task), "blocked");
            assert!(
                notices
                    .iter()
                    .any(|(_, who, body)| who == "lead" && body.contains(task)),
                "{notices:?}"
            );
        }
        assert_eq!(claim_of(&s, other), other_claim);
    }
    s.end();
}

#[test]
fn t18371_a_stale_board_cannot_give_again_in_a_free_lane() {
    let mut s = many("behind-many", 2, HELD, THREE, &[], None);
    s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    s.settle();
    assert_eq!(s.runs().cards(), 1);
    let second = s.add("Second", v::TaskStage::Todo);
    let rows = board_rows(&s);
    s.settle();
    assert_eq!(s.status(&second), TaskStatus::Claimed);
    again(&mut s, Some(rows));
    s.now += 3_000;
    for _ in 0..6 {
        for out in s.pass() {
            assert_ne!(out.give.task_id, second, "already given before takeover");
        }
    }
    assert_eq!(s.runs().cards(), 1);
    assert_eq!(s.runs().state(), FlowState::Stopped);
    s.end();
}

/// A Return is stored before the developer is free. The first claim's reply never reaches the machine, so it types nothing.
#[test]
fn t18395_a_return_survives_an_unheard_claim() {
    let steps = HELD.replace("next = \"take\"\n", "next = \"ask\"\n")
        + "\n[[steps]]\nid = \"ask\"\nkind = \"ask\"\nfor = \"review\"\nnext = \"take\"\n\
         returned = { to = \"work\", note = \"Changes asked.\", max = 2 }\n";
    for restart in [false, true] {
        let tag = format!("unheard-return-{restart}");
        let mut s = many_with(&tag, 2, &steps, &THREE[..1], &[], None, true);
        let first = s.add("First", v::TaskStage::Todo);
        s.enable().unwrap();
        s.settle();
        s.reports("n1/d1", &first);
        s.settle();
        let second = s.add("Second", v::TaskStage::Todo);
        s.settle();
        assert_eq!(s.hands()["n1/d1"], std::slice::from_ref(&second));
        let decide = v::TaskReviewDecide {
            project_id: "p".into(),
            task_id: first.clone(),
            report_revision: 1,
            decision: v::TaskReviewDecision::Return as i32,
            return_note: "Cover the empty input.".into(),
        };
        s.hub.task_review_decide("owner", &decide, s.now).unwrap();
        assert!(s.pass().is_empty(), "{tag}: no free developer");
        let run = |s: &Stand| s.runs().lane_named(Some(&first)).unwrap().run.unwrap();
        assert_eq!(run(&s).last_note.as_deref(), Some("Changes asked."));
        s.reports("n1/d1", &second);
        let mut sent = s.pass();
        assert_eq!(sent.len(), 1, "{tag}");
        let lost = sent.remove(0);
        assert_eq!(lost.give.task_id, first);
        assert!(s.claims(&lost));
        s.answer(&lost, GiveAnswer::of(None));
        if restart {
            super::again(&mut s, None);
            s.now += 3_000;
        }
        assert!(s.pass().is_empty());
        assert_eq!(s.status(&first), TaskStatus::Claimed);
        assert!(done(&never_claimed(&s, &lost.node, &lost.give, 0)));
        assert_eq!(s.status(&first), TaskStatus::Open);
        let mut prompts = 0;
        for _ in 0..15 {
            for out in s.pass() {
                let d = &out.give;
                assert_eq!(d.task_id, first);
                assert_ne!(d.dispatch_ref, lost.give.dispatch_ref);
                let args = format!(r#"{{"task_id":"{first}"}}"#);
                let a = s.call_with(&out.node, &d.agent_id, "task_claim", &args, &d.dispatch_ref);
                assert!(done(&a), "{tag}: {:?}", a.verdict);
                let crate::board::Verdict::Done { result, .. } = a.verdict else {
                    unreachable!()
                };
                let body: serde_json::Value =
                    serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
                assert_eq!(body["flow_note"], "Changes asked.", "{tag}");
                assert_eq!(body["returned_note"], decide.return_note, "{tag}");
                s.answer(&out, GiveAnswer::Done);
                prompts += 1;
            }
        }
        assert_eq!(prompts, 1, "{tag}");
        assert_eq!(run(&s).loop_count, 1);
        let request = v::TaskRead {
            project_id: "p".into(),
            task_id: first.clone(),
        };
        let history = s.hub.task_read(&request, None, s.now).unwrap().history;
        let decisions = history
            .iter()
            .filter(|e| e.text.contains("· review_returned ·"));
        assert_eq!(decisions.count(), 1, "{tag}: {history:?}");
        s.end();
    }
}

#[test]
fn t18437_on_restart_only_the_card_without_a_decision_loses_its_check() {
    let steps = HELD.replace("next = \"take\"\n", &format!("next = \"{CHECK}"));
    let mut s = many_with(
        "decision-at-restart-two",
        2,
        &steps,
        &THREE[..2],
        &[],
        None,
        true,
    );
    for title in ["first", "second"] {
        s.add(title, v::TaskStage::Todo);
    }
    s.enable().unwrap();
    s.settle();
    let hands = s.hands();
    assert_eq!(hands.len(), 2);
    for (holder, cards) in hands {
        s.reports(&holder, &cards[0]);
    }
    for _ in 0..4 {
        s.pass();
    }
    let mut tasks = Vec::new();
    s.runs().each_run(|rt| {
        assert!(agora_mesh::flow_drive::waits_on_check(rt), "{rt:?}");
        tasks.push(rt.task.clone().unwrap());
    });
    assert_eq!(tasks.len(), 2);
    s.now += 3_000;
    review(&s, &tasks[1], v::TaskReviewDecision::Accept);
    again(&mut s, None);
    let mut seen = 0;
    s.runs().each_run(|rt| {
        let id = rt.task.as_ref().unwrap();
        assert!(!agora_mesh::flow_drive::waits_on_check(rt));
        assert_eq!(rt.paused_why() == "lost", id == &tasks[0], "{id} {rt:?}");
        seen += 1;
    });
    assert_eq!(seen, 2);
    s.end();
}
