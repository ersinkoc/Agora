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
/// [`REVIEWED`] with a check after the review (t-18585).
const CHECKED_AFTER_REVIEW: &str = "slots = [\"developer\", \"reviewer\"]\n\n\
    [[steps]]\nid = \"take\"\nkind = \"take\"\nnext = \"work\"\n\n\
    [[steps]]\nid = \"work\"\nkind = \"give\"\nslot = \"developer\"\nnext = \"worked\"\n\n\
    [[steps]]\nid = \"worked\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"look\"\n\n\
    [[steps]]\nid = \"look\"\nkind = \"give\"\nslot = \"reviewer\"\nnext = \"looked\"\n\n\
    [[steps]]\nid = \"looked\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"tests\"\n\n\
    [[steps]]\nid = \"tests\"\nkind = \"check\"\nargv = [\"true\"]\ntimeout_s = 30\nnext = \"passed\"\n\n\
    [[steps]]\nid = \"passed\"\nkind = \"branch\"\nif_true = \"take\"\nif_false = \"take\"\n";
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

// ---- t-18379: a board taken over from a copy older than the log (paper 3's table, one test a row) ----

const X: &str = "n1/d1";
const Y: &str = "n2/d2";
const Z: &str = "n1/d3";

/// The hub started again ([`again`]), and the board loaded at once: a hub loads a board whose flow is not enabled only at its first use.
fn again_loaded(s: &mut Stand, rows: Option<Vec<(String, Vec<u8>)>>) {
    again(s, rows);
    let mut g = s.hub.lock();
    s.hub.restore_board(&mut g, "p", s.now).unwrap();
}

/// A stand with one card, `before` done to it before the copy of the board and `after` after it; the hub then taken over from that copy.
fn copied(
    tag: &str,
    review_on: bool,
    before: fn(&Stand, &str),
    after: fn(&mut Stand, &str),
) -> (Stand, String) {
    let mut s = many_with(tag, 2, HELD, THREE, &[], None, review_on);
    let card = s.add("Card", v::TaskStage::Todo);
    before(&s, &card);
    let rows = board_rows(&s);
    after(&mut s, &card);
    again_loaded(&mut s, Some(rows));
    s.now += 3_000;
    (s, card)
}

fn claim(s: &Stand, agent: &str, card: &str) {
    s.says(agent, "task_claim", &format!(r#"{{"task_id":"{card}"}}"#));
}

fn release(s: &Stand, agent: &str, card: &str) {
    let args = format!(r#"{{"task_id":"{card}","reason":"stop"}}"#);
    s.says(agent, "task_release", &args);
}

/// The other agent's own claim of `task`, as a person's give by hand ends in it on its machine; whether the board let it.
fn claimed_by(s: &Stand, agent: &str, task: &str) -> bool {
    let (node, agent) = agent.split_once('/').unwrap();
    done(&s.call(
        node,
        agent,
        "task_claim",
        &format!(r#"{{"task_id":"{task}"}}"#),
    ))
}

/// Whether `agent`'s report of `task` is taken.
fn reported_by(s: &Stand, agent: &str, task: &str) -> bool {
    let (node, agent) = agent.split_once('/').unwrap();
    let args = format!(r#"{{"task_id":"{task}","summary":"done"}}"#);
    done(&s.call(node, agent, "task_complete", &args))
}

fn held(s: &Stand) -> Vec<String> {
    s.hub.boards.behind("p")
}

/// After a person decided the card: the board reads back at a start, and nothing is held.
fn starts_clean(s: &mut Stand, tag: &str) {
    again_loaded(s, None);
    s.now += 3_000;
    assert!(s.hub.boards.has("p"), "{tag}: the board did not load");
    assert!(held(s).is_empty(), "{tag}: {:?}", held(s));
}

/// Its holder on the board as it is now.
fn holder(s: &Stand, card: &str) -> Option<String> {
    let task = s.hub.boards.board_task("p", card).unwrap();
    task.owner.map(|o| o.as_str().to_owned())
}

/// The log's row of `card`: its holder and done mark.
fn logged(s: &Stand, card: &str) -> (String, bool) {
    let view = s.hub.view().0;
    let row = view.tasks.get(&format!("p/{card}"));
    row.map_or_else(|| (String::new(), false), |t| (t.owner.clone(), t.done))
}

fn take_back(s: &Stand, card: &str, claim_revision: u64) -> Result<(), agora_protocol::Error> {
    let request = v::TaskTakeBack {
        project_id: "p".into(),
        task_id: card.into(),
        claim_revision,
        ..Default::default()
    };
    s.hub.task_take_back("owner", &request, s.now)
}

/// The owner's Mark done or Send to review of `task`, at the claim it reads.
fn finish(s: &Stand, task: &str, target: v::TaskFinishTarget) {
    let finish = v::BoardTaskFinish {
        task_id: task.into(),
        target: target as i32,
        claim_revision: claim_of(s, task),
        ..Default::default()
    };
    board_edit(s, v::board_edit::Edit::Finish(finish));
}

fn reopen(s: &Stand, card: &str) {
    board_edit(
        s,
        v::board_edit::Edit::Reopen(v::BoardTaskReopen {
            task_id: card.into(),
            stage: v::TaskStage::Todo as i32,
        }),
    );
}

fn decide(
    s: &Stand,
    card: &str,
    revision: u64,
    decision: v::TaskReviewDecision,
) -> Result<(), agora_protocol::Error> {
    let decide = v::TaskReviewDecide {
        project_id: "p".into(),
        task_id: card.into(),
        report_revision: revision,
        decision: decision as i32,
        ..Default::default()
    };
    s.hub.task_review_decide("owner", &decide, s.now)
}

/// Every agent is refused, the holder too, and so is any other give of it.
fn refused_to_all(s: &Stand, card: &str, tag: &str) {
    for agent in [X, Y, Z] {
        assert!(!claimed_by(s, agent, card), "{tag}: claimed by {agent}");
        assert!(!reported_by(s, agent, card), "{tag}: reported by {agent}");
    }
    assert_eq!(held(s), vec![card.to_owned()], "{tag}");
}

/// Row "open | Claimed(X)": nobody takes it, X cannot report it, the flow its owner starts again gives it to nobody, and the leader is told
/// its name and the press that frees it. A person's Take back works at the first press, at the claim the window reads from the log.
#[test]
fn t18379_open_then_claimed() {
    let (mut s, card) = copied(
        "t18379-claimed",
        false,
        |_, _| {},
        |s, card| claim(s, X, card),
    );
    for at in 1..30 {
        s.drive(at * 1_000);
    }
    let told = s.hub.take_notice_sends();
    let _ = told;
    refused_to_all(&s, &card, "claimed");
    // Its checkpoint too: one rule.
    let note = format!(r#"{{"task_id":"{card}","summary":"half way"}}"#);
    let a = s.call("n1", "d1", "task_checkpoint", &note);
    let crate::board::Verdict::Done { result, is_error } = a.verdict else {
        panic!("checkpoint: {:?}", a.verdict)
    };
    assert!(
        is_error && result.to_string().contains("behind"),
        "{result}"
    );
    assert_ne!(claim_of(&s, &card), 0, "the window reads the log's claim");
    s.enable().unwrap();
    for _ in 0..6 {
        for out in s.pass() {
            assert_ne!(out.give.task_id, card, "given again by the flow");
        }
    }
    take_back(&s, &card, claim_of(&s, &card)).unwrap();
    assert_eq!(s.status(&card), TaskStatus::Open);
    assert!(held(&s).is_empty());
    assert!(claimed_by(&s, Y, &card), "an ordinary card again");
    starts_clean(&mut s, "claimed");
    s.end();
}

/// A board copied while X had claimed a card, `after` done to that card before the hub was taken over from the copy; then three cards and
/// the flow started again, with `at_once`: whom the board showed on the card after the load, and whom the flow gave one.
fn given_after(
    tag: &str,
    at_once: u8,
    review_on: bool,
    after: fn(&Stand, &str),
) -> (Option<String>, Vec<String>) {
    let tag = format!("t18548-{tag}-{at_once}");
    let mut s = many_with(&tag, at_once, HELD, THREE, &[], None, review_on);
    let own = s.add("Own", v::TaskStage::Unspecified);
    claim(&s, X, &own);
    let rows = board_rows(&s);
    after(&s, &own);
    again_loaded(&mut s, Some(rows));
    s.now += 3_000;
    assert_eq!(held(&s), vec![own.clone()], "{tag}");
    let shown = holder(&s, &own);
    for n in 0..3 {
        s.add(&format!("Card {n}"), v::TaskStage::Todo);
    }
    s.enable().unwrap();
    s.settle();
    let hands = s.hands().into_keys().collect();
    s.end();
    (shown, hands)
}

/// t-18548: of a card held behind the log's word counts, not the copy's. X, whom the board still shows on a card the log says they reported,
/// has free hands. A card the log says another took since is shown on nobody (the load keeps a claim only with the log's word): X is free, Y
/// is not.
#[test]
fn t18548_a_claim_only_the_copy_knows_is_no_work_in_hand() {
    for (at_once, reported, handed) in [(1, vec![X], vec![X]), (3, vec![X, Z, Y], vec![X, Z])] {
        let (shown, gave) = given_after("reported", at_once, true, |s, own| s.reports(X, own));
        assert_eq!(shown.as_deref(), Some(X), "the copy's word on the board");
        assert_eq!(gave, reported, "reported, {at_once}");
        let (shown, gave) = given_after("handed", at_once, false, |s, own| {
            release(s, X, own);
            claim(s, Y, own);
        });
        assert_eq!(shown, None);
        assert_eq!(gave, handed, "another has it, {at_once}");
    }
}

/// t-18548: the holder of a card held behind has work in hand: a flow with several cards takes none for it, one with a single card goes to
/// another agent first, until a person decided the held card.
#[test]
fn t18548_a_claim_only_the_log_knows_is_work_in_hand() {
    for at_once in [1, 3] {
        let tag = format!("t18548-{at_once}");
        let mut s = many(&tag, at_once, HELD, THREE, &[], None);
        let own = s.add("Own", v::TaskStage::Unspecified);
        let rows = board_rows(&s);
        claim(&s, X, &own);
        again_loaded(&mut s, Some(rows));
        s.now += 3_000;
        assert_eq!(held(&s), vec![own.clone()], "{tag}");
        for n in 0..3 {
            s.add(&format!("Card {n}"), v::TaskStage::Todo);
        }
        s.enable().unwrap();
        s.settle();
        let hands = s.hands();
        assert!(!hands.contains_key(X), "{tag}: a second card: {hands:?}");
        assert_eq!(hands.len(), usize::from(at_once).min(2), "{tag}: {hands:?}");
        assert_eq!(s.runs().cards(), hands.len(), "{tag}: none waits for it");
        take_back(&s, &own, claim_of(&s, &own)).unwrap();
        s.settle();
        let free_again = s.hands().contains_key(X);
        assert_eq!(free_again, at_once == 3, "{tag}: {:?}", s.hands());
        s.end();
    }
}

/// The same, with a Mark done at the first press, and an edit of its text refused while it is held.
#[test]
fn t18379_open_then_claimed_marked_done() {
    let (mut s, card) = copied(
        "t18379-claimed-done",
        false,
        |_, _| {},
        |s, card| claim(s, X, card),
    );
    let change = v::BoardEdit {
        project_id: "p".into(),
        edit: Some(v::board_edit::Edit::Change(v::BoardTaskChange {
            task_id: card.clone(),
            title: Some("Renamed".into()),
            ..Default::default()
        })),
    };
    assert!(s.hub.board_edit("owner", change, s.now).is_err());
    assert_eq!(held(&s), vec![card.clone()]);
    finish(&s, &card, v::TaskFinishTarget::Done);
    assert_eq!(s.status(&card), TaskStatus::Done);
    assert!(held(&s).is_empty());
    starts_clean(&mut s, "claimed-done");
    s.end();
}

/// Row "open | Review(X) pending": held; no Take back, at the window's revision (0: no claim) or at the report's raw revision; held still
/// after a restart; the person's Accept decides it.
#[test]
fn t18379_open_then_review() {
    let (mut s, card) = copied(
        "t18379-review",
        true,
        |_, _| {},
        |s, card| {
            claim(s, X, card);
            s.reports(X, card);
        },
    );
    refused_to_all(&s, &card, "review");
    assert_eq!(claim_of(&s, &card), 0);
    assert!(take_back(&s, &card, 0).is_err());
    let raw = s.hub.view().0.tasks[&format!("p/{card}")]
        .board_revision
        .unwrap();
    assert!(take_back(&s, &card, raw).is_err());
    assert!(
        decide(&s, &card, 9, v::TaskReviewDecision::Accept).is_err(),
        "a wrong revision"
    );
    assert_eq!(held(&s), vec![card.clone()]);
    again_loaded(&mut s, None);
    s.now += 3_000;
    assert_eq!(held(&s), vec![card.clone()]);
    decide(&s, &card, 1, v::TaskReviewDecision::Accept).unwrap();
    assert_eq!(s.status(&card), TaskStatus::Done);
    assert!(held(&s).is_empty());
    starts_clean(&mut s, "review");
    s.end();
}

/// Row "open | Done": nobody takes it, the flow gives it to nobody, a Take back is refused and changes nothing (also after a restart),
/// and the person's Reopen makes it an ordinary card.
#[test]
fn t18379_open_then_done() {
    let (mut s, card) = copied(
        "t18379-done",
        false,
        |_, _| {},
        |s, card| {
            claim(s, X, card);
            s.reports(X, card);
        },
    );
    refused_to_all(&s, &card, "done");
    s.enable().unwrap();
    for _ in 0..6 {
        for out in s.pass() {
            assert_ne!(out.give.task_id, card, "a done card given again");
        }
    }
    assert!(take_back(&s, &card, claim_of(&s, &card)).is_err());
    assert!(logged(&s, &card).1);
    again_loaded(&mut s, None);
    s.now += 3_000;
    assert!(logged(&s, &card).1);
    assert_eq!(held(&s), vec![card.clone()]);
    reopen(&s, &card);
    assert!(held(&s).is_empty());
    assert!(claimed_by(&s, Y, &card));
    starts_clean(&mut s, "done");
    s.end();
}

/// Row "Claimed(X) | open": the log's last word, nobody works on it: open again at the load.
#[test]
fn t18379_claimed_then_given_back() {
    let (mut s, card) = copied(
        "t18379-given-back",
        false,
        |s, card| claim(s, X, card),
        |s, card| release(s, X, card),
    );
    assert!(held(&s).is_empty());
    assert_eq!(s.status(&card), TaskStatus::Open);
    let view = s.hub.view().0;
    let fields = view.tasks[&format!("p/{card}")].fields.clone();
    let task = s.hub.boards.board_task("p", &card).unwrap();
    assert_eq!(task.fields, fields, "the log's fields, its reason too");
    assert!(claimed_by(&s, Y, &card));
    starts_clean(&mut s, "given-back");
    s.end();
}

/// Row "Claimed(X) | Claimed(Y)": held; neither may act; the person's Take back takes it from Y, whom the log names.
#[test]
fn t18379_claimed_then_claimed_by_another() {
    let (mut s, card) = copied(
        "t18379-other",
        false,
        |s, card| claim(s, X, card),
        |s, card| {
            release(s, X, card);
            claim(s, Y, card);
        },
    );
    assert_eq!(logged(&s, &card).0, Y);
    refused_to_all(&s, &card, "other");
    take_back(&s, &card, claim_of(&s, &card)).unwrap();
    assert_eq!(s.status(&card), TaskStatus::Open);
    assert!(held(&s).is_empty());
    starts_clean(&mut s, "other");
    s.end();
}

/// Row "Claimed(X), X's machine started anew | Claimed(Y)": the load gives X's claim back as its run ended, and that is never said; Y stays
/// the log's holder through two starts.
#[test]
fn t18379_claimed_then_restarted_and_claimed_by_another() {
    let (mut s, card) = copied(
        "t18379-restarted",
        false,
        |s, card| claim(s, X, card),
        |s, card| {
            say(s, "n1", vec![online("n1", &[])]);
            claim(s, Y, card);
        },
    );
    again_loaded(&mut s, None);
    s.now += 3_000;
    assert_eq!(logged(&s, &card).0, Y);
    assert_eq!(held(&s), vec![card.clone()]);
    take_back(&s, &card, claim_of(&s, &card)).unwrap();
    assert!(held(&s).is_empty());
    starts_clean(&mut s, "restarted");
    s.end();
}

/// Row "Claimed(X) | Review(X) pending": a report is no claim: held, no Take back.
#[test]
fn t18379_claimed_then_review() {
    let (s, card) = copied(
        "t18379-claimed-review",
        true,
        |s, card| claim(s, X, card),
        |s, card| s.reports(X, card),
    );
    refused_to_all(&s, &card, "claimed-review");
    assert_eq!(claim_of(&s, &card), 0);
    assert!(take_back(&s, &card, 0).is_err());
    assert_eq!(held(&s), vec![card.clone()]);
    s.end();
}

/// Row "Review(X) | Done (accepted)": held; a Reopen decides it.
#[test]
fn t18379_review_then_accepted() {
    let (mut s, card) = copied(
        "t18379-accepted",
        true,
        |s, card| {
            claim(s, X, card);
            s.reports(X, card);
        },
        |s, card| decide(s, card, 1, v::TaskReviewDecision::Accept).unwrap(),
    );
    refused_to_all(&s, &card, "accepted");
    reopen(&s, &card);
    assert!(held(&s).is_empty());
    starts_clean(&mut s, "accepted");
    s.end();
}

/// Row "Done | Claimed(X)" (reopened and taken after the copy): held; the Take back takes it from X.
#[test]
fn t18379_done_then_claimed() {
    let (mut s, card) = copied(
        "t18379-reopened",
        false,
        |s, card| {
            claim(s, X, card);
            s.reports(X, card);
        },
        |s, card| {
            reopen(s, card);
            claim(s, Y, card);
        },
    );
    refused_to_all(&s, &card, "reopened");
    take_back(&s, &card, claim_of(&s, &card)).unwrap();
    assert!(held(&s).is_empty());
    starts_clean(&mut s, "reopened");
    s.end();
}

/// A report waiting for its review in the copy and another one, of a later revision, in the log: not the same card state.
#[test]
fn t18379_review_then_a_later_report() {
    let (s, card) = copied(
        "t18379-r2",
        true,
        |s, card| {
            claim(s, X, card);
            s.reports(X, card);
        },
        |s, card| {
            decide(s, card, 1, v::TaskReviewDecision::Return).unwrap();
            if s.status(card) != TaskStatus::Claimed {
                claim(s, X, card);
            }
            s.reports(X, card);
        },
    );
    assert_eq!(held(&s), vec![card.clone()]);
    refused_to_all(&s, &card, "r2");
    s.end();
}

/// A card archived after the copy is held: the flow and the agents leave it alone.
#[test]
fn t18379_open_then_archived() {
    let (mut s, card) = copied(
        "t18379-archived",
        false,
        |_, _| {},
        |s, card| archive(s, card),
    );
    assert_eq!(held(&s), vec![card.clone()]);
    assert!(!claimed_by(&s, Y, &card));
    s.enable().unwrap();
    for _ in 0..6 {
        for out in s.pass() {
            assert_ne!(out.give.task_id, card, "an archived card given");
        }
    }
    s.end();
}

/// The leader's notice names the card and the press that frees it.
#[test]
fn t18379_the_leader_is_told_which_card() {
    let mut s = many("t18379-notice", 2, HELD, THREE, &[], None);
    s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    s.settle();
    let card = s.add("Card", v::TaskStage::Todo);
    let rows = board_rows(&s);
    claim(&s, Y, &card);
    again_loaded(&mut s, Some(rows));
    for at in 4..30 {
        s.drive(at * 1_000);
    }
    let notices = s.hub.take_notice_sends();
    assert!(
        notices.iter().flat_map(|send| &send.owed).any(|o| {
            o.notice.to.as_str() == "lead"
                && o.notice.text.contains(&card)
                && o.notice.text.contains("Take back")
        }),
        "the leader is not told of {card}"
    );
    s.end();
}

/// A usual restart holds nothing, whatever the cards went through, and an agent that ends after it gives its card back as before.
#[test]
fn t18379_a_usual_restart_holds_no_card_behind() {
    for review_on in [false, true] {
        let tag = format!("t18379-none-{review_on}");
        let mut s = many_with(&tag, 2, HELD, THREE, &[], None, review_on);
        s.add("First", v::TaskStage::Todo);
        s.enable().unwrap();
        s.settle();
        let reported = s.add("Reported", v::TaskStage::Todo);
        claim(&s, Z, &reported);
        s.reports(Z, &reported);
        let released = s.add("Released", v::TaskStage::Todo);
        claim(&s, Z, &released);
        release(&s, Z, &released);
        let archived = s.add("Archived", v::TaskStage::Todo);
        archive(&s, &archived);
        let marked = s.add("Marked", v::TaskStage::Todo);
        claim(&s, Z, &marked);
        finish(&s, &marked, v::TaskFinishTarget::Done);
        let reopened = s.add("Reopened", v::TaskStage::Todo);
        finish(&s, &reopened, v::TaskFinishTarget::Done);
        reopen(&s, &reopened);
        let kept = s.add("Kept", v::TaskStage::Todo);
        claim(&s, Z, &kept);
        let restored = s.add("Restored", v::TaskStage::Todo);
        archive(&s, &restored);
        board_edit(
            &s,
            v::board_edit::Edit::Archive(v::BoardTaskArchive {
                task_id: restored.clone(),
                archived: false,
            }),
        );
        if review_on {
            let again_reported = s.add("Again", v::TaskStage::Todo);
            claim(&s, Z, &again_reported);
            s.reports(Z, &again_reported);
            decide(&s, &again_reported, 1, v::TaskReviewDecision::Return).unwrap();
            if holder(&s, &again_reported).is_none() {
                claim(&s, Z, &again_reported);
            }
            s.reports(Z, &again_reported);
            let returned_released = s.add("Returned released", v::TaskStage::Todo);
            claim(&s, Z, &returned_released);
            s.reports(Z, &returned_released);
            decide(&s, &returned_released, 1, v::TaskReviewDecision::Return).unwrap();
            if let Some(owner) = holder(&s, &returned_released) {
                release(&s, &owner, &returned_released);
            }
            let sent = s.add("Sent", v::TaskStage::Todo);
            finish(&s, &sent, v::TaskFinishTarget::Review);
            decide(&s, &reported, 1, v::TaskReviewDecision::Accept).unwrap();
            let returned = s.add("Returned", v::TaskStage::Todo);
            claim(&s, Z, &returned);
            s.reports(Z, &returned);
            decide(&s, &returned, 1, v::TaskReviewDecision::Return).unwrap();
        }
        again_loaded(&mut s, None);
        s.now += 3_000;
        assert!(s.hub.boards.has("p"), "{tag}: the board did not load");
        assert!(held(&s).is_empty(), "{tag}: {:?}", held(&s));
        again_loaded(&mut s, None);
        assert!(held(&s).is_empty(), "{tag}: second start: {:?}", held(&s));
        say(&s, "n1", vec![ended("d3")]);
        assert!(held(&s).is_empty(), "{tag}");
        assert_eq!(
            s.status(&kept),
            TaskStatus::Open,
            "{tag}: the ended agent's card"
        );
        s.end();
    }
}

/// A held card stays held through a store of the board for another card and a second start.
#[test]
fn t18379_a_held_card_stays_held_through_a_store_and_a_restart() {
    let (mut s, card) = copied(
        "t18379-stored",
        false,
        |_, _| {},
        |s, card| claim(s, X, card),
    );
    s.add("Other", v::TaskStage::Todo);
    again_loaded(&mut s, None);
    s.now += 3_000;
    assert_eq!(held(&s), vec![card.clone()]);
    assert_eq!(logged(&s, &card).0, X);
    refused_to_all(&s, &card, "stored");
    s.end();
}

/// A Mark done of a report waiting for its review is refused at the report's raw revision too, held as a claim or as open in the copy.
#[test]
fn t18379_a_mark_done_of_a_waiting_review_is_refused() {
    type Before = fn(&Stand, &str);
    let cases: [(&str, Before); 2] = [
        ("open", |_, _| {}),
        ("claimed", |s, card| claim(s, X, card)),
    ];
    for (tag, before) in cases {
        let (s, card) = copied(&format!("t18379-mark-{tag}"), true, before, |s, card| {
            if holder(s, card).is_none() {
                claim(s, X, card);
            }
            s.reports(X, card);
        });
        let raw = s.hub.view().0.tasks[&format!("p/{card}")]
            .board_revision
            .unwrap();
        let finish = v::BoardEdit {
            project_id: "p".into(),
            edit: Some(v::board_edit::Edit::Finish(v::BoardTaskFinish {
                task_id: card.clone(),
                target: v::TaskFinishTarget::Done as i32,
                claim_revision: raw,
                ..Default::default()
            })),
        };
        assert!(s.hub.board_edit("owner", finish, s.now).is_err(), "{tag}");
        assert_eq!(held(&s), vec![card.clone()], "{tag}: put back");
        s.end();
    }
}

/// Row "Review(X) | Returned": held; nobody acts on it; the person's Archive decides it.
#[test]
fn t18379_review_then_returned() {
    let (mut s, card) = copied(
        "t18379-returned",
        true,
        |s, card| {
            claim(s, X, card);
            s.reports(X, card);
        },
        |s, card| decide(s, card, 1, v::TaskReviewDecision::Return).unwrap(),
    );
    refused_to_all(&s, &card, "returned");
    archive(&s, &card);
    assert!(held(&s).is_empty());
    starts_clean(&mut s, "returned");
    s.end();
}

/// Row "Review(X) | Claimed(Y) after a Return": a new claim, held; the Take back takes it from Y.
#[test]
fn t18379_review_then_claimed_after_a_return() {
    let (mut s, card) = copied(
        "t18379-return-claimed",
        true,
        |s, card| {
            claim(s, X, card);
            s.reports(X, card);
        },
        |s, card| {
            decide(s, card, 1, v::TaskReviewDecision::Return).unwrap();
            if let Some(owner) = holder(s, card) {
                release(s, &owner, card);
            }
            claim(s, Y, card);
        },
    );
    assert_eq!(logged(&s, &card).0, Y);
    refused_to_all(&s, &card, "return-claimed");
    take_back(&s, &card, claim_of(&s, &card)).unwrap();
    starts_clean(&mut s, "return-claimed");
    s.end();
}

#[test]
fn t18560_a_held_cards_checkpoint_stays_until_the_claim_ends() {
    let (mut s, card) = copied(
        "t18560-checkpoint",
        false,
        |_, _| {},
        |s, id| {
            claim(s, X, id);
            let note = serde_json::json!({"task_id": id, "summary": "half way", "commits": ["1".repeat(40)], "branch": "work"});
            s.says(X, "task_checkpoint", &note.to_string());
        },
    );
    let row = || s.hub.view().0.tasks[&format!("p/{card}")].clone();
    let revision = claim_of(&s, &card);
    let kept = row().checkpoint.clone().unwrap();
    assert_eq!(kept.holder_agent_id, X);
    assert_eq!(kept.claim_revision, revision);
    assert_eq!(kept.summary, "half way");

    assert!(take_back(&s, &card, revision + 1).is_err());
    assert_eq!(held(&s), std::slice::from_ref(&card));
    assert_eq!(claim_of(&s, &card), revision);
    assert_eq!(row().checkpoint.as_ref(), Some(&kept));

    take_back(&s, &card, revision).unwrap();
    let released = row();
    assert!(released.owner.is_empty());
    assert!(released.checkpoint.is_none());
    starts_clean(&mut s, "checkpoint");
    assert!(s.hub.view().0.tasks[&format!("p/{card}")]
        .checkpoint
        .is_none());
    s.end();
}

/// A Take back at a revision the window did not read is refused after the card took the log's word, which is put back: the card stays
/// held; the right revision then works.
#[test]
fn t18379_a_take_back_at_a_wrong_revision_is_put_back() {
    let (mut s, card) = copied(
        "t18379-wrong-rev",
        false,
        |_, _| {},
        |s, card| claim(s, X, card),
    );
    let right = claim_of(&s, &card);
    assert!(take_back(&s, &card, right + 1_000).is_err());
    assert_eq!(held(&s), vec![card.clone()]);
    assert_eq!(
        s.status(&card),
        TaskStatus::Open,
        "the board as the copy had it"
    );
    take_back(&s, &card, right).unwrap();
    starts_clean(&mut s, "wrong-rev");
    s.end();
}

/// agent-205's case: the review card of a flow's run is the one held (its reviewer reported it after the copy). The run pauses once,
/// before it marks, waits on or gives anything, and the leader is told that card's name once.
#[test]
fn t18379_a_held_review_card_pauses_the_run_once() {
    let mut s = many("t18379-review-card", 1, REVIEWED, THREE, &[], None);
    let work = s.add("Work", v::TaskStage::Todo);
    s.enable().unwrap();
    s.settle();
    let author = s.hands().into_keys().next().unwrap();
    s.reports(&author, &work);
    s.settle();
    // The review card the run made, and the agent it was given to.
    let (reviewer, review) = {
        let view = s.hub.view().0;
        let found = view.tasks.iter().find(|(key, t)| {
            key.starts_with("p/")
                && !key.ends_with(&format!("/{work}"))
                && !t.owner.is_empty()
                && !t.done
        });
        let (key, t) = found.expect("a review card in hand");
        (t.owner.clone(), key["p/".len()..].to_owned())
    };
    let rows = board_rows(&s);
    s.reports(&reviewer, &review);
    again_loaded(&mut s, Some(rows));
    for at in 4..30 {
        s.drive(at * 1_000);
    }
    // The load's notices are answered, so the leader's reader is free for the next one.
    take_all(&s.hub, s.now + 29_000);
    assert!(held(&s).contains(&review), "{:?}", held(&s));
    s.enable().unwrap();
    for at in 40..70 {
        s.drive(at * 1_000);
    }
    // In one read of what the machines were sent: no give, and the flow's own word to the leader, its pause about the review card, once.
    take_all(&s.hub, s.now);
    let (mut gives, mut pauses) = (0, 0);
    for (_, rx) in &mut s.links {
        while let Ok(item) = rx.try_recv() {
            if let crate::router::ToNode::Command { request, .. } = item {
                match request.command {
                    Some(Cmd::TaskDispatch(_)) => gives += 1,
                    Some(Cmd::MeshPost(p))
                        if p.from_agent == "flow"
                            && p.body.contains("has paused")
                            && p.body.contains(&review) =>
                    {
                        pauses += 1
                    }
                    _ => {}
                }
            }
        }
    }
    assert_eq!(gives, 0, "given while its review card is held");
    assert_eq!(pauses, 1, "the leader is told once");
    assert_eq!(
        s.run().run.and_then(|r| r.paused),
        Some(agora_core::flow_run::Pause::Refused)
    );
    s.end();
}

/// agent-205's case: the card a flow gave has the flow's own name in its history, which is no agent: deciding the card notes its real
/// holder only, and the board reads back at a start.
#[test]
fn t18379_a_card_the_flow_gave_reads_back_after_it_is_decided() {
    let mut s = many("t18379-flow-history", 2, HELD, THREE, &[], None);
    let card = s.add("Card", v::TaskStage::Todo);
    s.enable().unwrap();
    s.settle();
    let holder = s.hands().into_keys().next().unwrap();
    let rows = board_rows(&s);
    s.reports(&holder, &card);
    again_loaded(&mut s, Some(rows));
    s.now += 3_000;
    assert_eq!(held(&s), vec![card.clone()]);
    reopen(&s, &card);
    starts_clean(&mut s, "flow-history");
    let task = s.hub.boards.board_task("p", &card).unwrap();
    assert!(task.holders.held(&agora_core::AgentId::new(holder.clone())));
    assert!(
        task.holders
            .agents()
            .all(|a| a.as_str().contains('/') && !a.as_str().starts_with("flow")),
        "{:?}",
        task.holders
    );
    s.end();
}

/// agent-205's case: the agent that claimed, reported and got the work back in the gap stays one of its holders once a person decides
/// it, so it never reviews its own work.
#[test]
fn t18379_who_held_the_card_in_the_gap_never_reviews_it() {
    let (s, card) = copied(
        "t18379-authors",
        true,
        |_, _| {},
        |s, card| {
            claim(s, X, card);
            s.reports(X, card);
            decide(s, card, 1, v::TaskReviewDecision::Return).unwrap();
        },
    );
    assert_eq!(held(&s), vec![card.clone()]);
    archive(&s, &card);
    assert!(held(&s).is_empty());
    let task = s.hub.boards.board_task("p", &card).unwrap();
    assert!(
        task.holders.held(&agora_core::AgentId::new(X)),
        "{:?}",
        task.holders
    );
    s.end();
}

#[test]
fn t18549_without_a_flow_the_leader_is_told_of_held_cards_once() {
    let (s, card) = copied("t18549-no-flow", false, |_, _| {}, |s, id| claim(s, Y, id));
    assert!(s.hub.boards.runs_of("p").is_empty());
    held_notice_once(s, &card);
}

#[test]
fn t18549_with_a_stopped_flow_the_leader_is_told_of_held_cards_once() {
    let (s, card) = copied(
        "t18549-stopped",
        false,
        |s, _| {
            s.enable().unwrap();
            stop(s, &s.hub.boards.flow("p").unwrap().0.sha256);
        },
        |s, id| claim(s, Y, id),
    );
    assert_eq!(s.runs().state(), FlowState::Stopped);
    held_notice_once(s, &card);
}

fn held_notice_once(mut s: Stand, card: &str) {
    for expected in [1, 0] {
        assert_eq!(held(&s), [card]);
        s.drive(1_000);
        let sent = posts(&mut s);
        let notices: Vec<_> = sent
            .iter()
            .filter(|(_, to, _)| to == "lead")
            .flat_map(|(_, _, body)| body.lines())
            .filter(|line| line.contains("Take back"))
            .collect();
        assert_eq!(notices.len(), expected, "{sent:?}");
        if expected == 1 {
            let body = notices[0];
            assert!(
                body.contains(card) && !body.contains("flow has stopped"),
                "{body}"
            );
            take_all(&s.hub, s.now + 1_000);
            again_loaded(&mut s, None);
            s.now += 3_000;
        }
    }
    s.end();
}

/// t-18585 (follow-ups row of t-15835): the owner confirms the pinned flow with fresh pins that keep the reviewer and name another
/// developer while the review is out. The run goes on, and the check after the review is asked of the reviewer, in the review card's
/// checkout: never of the developer the pins no longer name.
#[test]
fn the_check_after_a_review_goes_to_the_reviewer_when_fresh_pins_name_another_developer() {
    let developers: &[(&str, &str, u8)] = &[("n1", "d1", 3), ("n2", "d2", 5)];
    let mut s = many(
        "pins-review-check",
        1,
        CHECKED_AFTER_REVIEW,
        developers,
        &[("n1", "r1", 9)],
        None,
    );
    let task = s.add("First", v::TaskStage::Todo);
    s.confirm("n2", "d2", 5);
    s.drive(0);
    assert_eq!(s.claimed(), task);
    s.drive(1_000);
    assert_eq!(s.run().given_agent.as_deref(), Some("n2/d2"));
    let (node, reviewer, card) = reviewer_given(&mut s, &task);
    assert_eq!((node.as_str(), reviewer.as_str()), ("n1", "r1"));
    // Fresh pins: the other developer.
    s.confirm("n1", "d1", 3);
    let goes_on = s.run();
    assert!(goes_on.run.is_some(), "the review goes on: {goes_on:?}");
    assert_eq!(goes_on.given_agent.as_deref(), Some("n1/r1"));
    assert!(s.sent().1.is_empty(), "no check yet");
    let report = format!(r#"{{"task_id":"{card}","summary":"looked"}}"#);
    assert!(done(&s.call(&node, &reviewer, "task_complete", &report)));
    let mut checks = Vec::new();
    for at in 20..30 {
        s.drive(at * 1_000);
        checks.extend(s.sent().1);
        if !checks.is_empty() {
            break;
        }
    }
    let asked: Vec<(&str, &str)> = checks
        .iter()
        .map(|c| (c.agent_id.as_str(), c.task_id.as_str()))
        .collect();
    assert_eq!(
        asked,
        [("r1", card.as_str())],
        // A check names the agent as its machine knows it.
        "the reviewer, in the review card"
    );
    // It goes with the statement signed last: the fresh pins name d1 as the developer.
    let statement = checks[0].statement.as_ref().unwrap();
    let developer = statement.bindings.iter().find(|b| b.slot == "developer");
    let named = match developer.and_then(|b| b.to.as_ref()) {
        Some(v::flow_role_binding::To::Agent(a)) => (a.node_id.as_str(), a.agent_id.as_str()),
        other => panic!("the developer is pinned: {other:?}"),
    };
    assert_eq!(named, ("n1", "d1"), "the fresh pins");
    s.end();
}

/// t-19267: on every pass between Return and the next dispatch, an agent's own
/// claim must fail for the flow's reason. A claim with the dispatch itself succeeds.
fn return_reserved(s: &Stand, task: &str) {
    assert_eq!(s.status(task), TaskStatus::Open);
    let args = format!(r#"{{"task_id":"{task}"}}"#);
    let answer = s.call("n2", "d2", "task_claim", &args);
    let crate::board::Verdict::Done {
        result,
        is_error: true,
    } = answer.verdict
    else {
        panic!("own claim went through: {:?}", answer.verdict);
    };
    let reason = result.to_string();
    assert!(
        reason.contains("flow.not_enabled") && reason.contains("giving"),
        "{reason}"
    );
}

fn returned_give(s: &mut Stand, task: &str, agent: &str) {
    for _ in 0..10 {
        return_reserved(s, task);
        let gives = s.pass();
        if gives.is_empty() {
            continue;
        }
        assert_eq!(gives.len(), 1);
        let out = &gives[0];
        assert_eq!(out.give.task_id, task);
        assert_eq!(out.give.agent_id, agent);
        assert!(s.claims(out));
        s.answer(out, GiveAnswer::Done);
        assert_eq!(s.status(task), TaskStatus::Claimed);
        assert_eq!(s.run().used.tasks_taken, 1);
        return;
    }
    panic!("no dispatch after Return");
}

#[test]
fn t19267_return_to_same_agent() {
    let back = r#"{ to = "give", max = 2 }"#;
    let say = "[[steps]]\nid = \"say\"\nkind = \"message\"\nto = \"leader\"\ntext = \"done\"\nnext = \"take\"\n";
    for (tag, step) in [
        (
            "ask",
            format!("kind = \"ask\"\nfor = \"review\"\nnext = \"take\"\nreturned = {back}\n"),
        ),
        (
            "wait",
            format!("kind = \"wait\"\nfor = \"review_decided\"\nnext = {back}\n"),
        ),
        (
            "say",
            format!("kind = \"ask\"\nfor = \"review\"\nnext = \"say\"\nreturned = {back}\n\n{say}"),
        ),
    ] {
        let rest = format!("ask\"\n\n[[steps]]\nid = \"ask\"\n{step}");
        let mut s = Stand::new(&format!("return-same-{tag}"), &rest, D2, true);
        let task = s.add("First", v::TaskStage::Todo);
        s.enable().unwrap();
        s.drive(0);
        assert_eq!(s.claimed(), task);
        for revision in 1..=2 {
            s.now += 1_000;
            s.drive(0);
            report(&s, &task);
            s.now += 1_000;
            s.drive(0);
            decide(&s, &task, revision, v::TaskReviewDecision::Return).unwrap();
            returned_give(&mut s, &task, "d2");
        }
        s.end();
    }
}

#[test]
fn t19267_return_around_a_failed_check() {
    let steps = r#"slots = ["developer", "reviewer"]
[[steps]]
id = "take"
kind = "take"
next = "give"
[[steps]]
id = "give"
kind = "give"
slot = "developer"
next = "hold"
[[steps]]
id = "hold"
kind = "wait"
for = "reported"
next = "tests"
[[steps]]
id = "tests"
kind = "check"
argv = ["true"]
next = "passed"
[[steps]]
id = "passed"
kind = "branch"
if_true = "ask"
if_false = { to = "give", max = 1 }
[[steps]]
id = "ask"
kind = "ask"
for = "review"
next = "take"
returned = "other"
[[steps]]
id = "other"
kind = "give"
slot = "reviewer"
next = "reported"
[[steps]]
id = "reported"
kind = "wait"
for = "reported"
next = "take"
"#;
    for answered in [true, false] {
        let mut s = many_with(
            &format!("return-check-{answered}"),
            1,
            steps,
            D2,
            &[("n1", "r1", 9)],
            None,
            true,
        );
        let task = s.add("First", v::TaskStage::Todo);
        s.enable().unwrap();
        s.drive(0);
        assert_eq!(s.claimed(), task);
        s.now += 1_000;
        s.drive(0);
        report(&s, &task);
        s.now += 1_000;
        s.drive(0);
        let (_, checks) = s.sent();
        assert_eq!(checks.len(), 1);
        let id = checks[0].run_id.clone().try_into().unwrap();
        let fail = |s: &Stand| {
            s.hub.check_came_back(&id);
            s.hub.flow_check_answered(
                "p",
                id,
                agora_mesh::flow_drive::Checked::Ran {
                    outcome: false,
                    tail: None,
                },
                s.now,
            );
        };
        if answered {
            fail(&s);
        }
        review(&s, &task, v::TaskReviewDecision::Return);
        if !answered {
            return_reserved(&s, &task);
            fail(&s);
        }
        returned_give(&mut s, &task, "r1");
        s.end();
    }
}
