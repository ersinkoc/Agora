use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use agora_i18n::Catalog;
use agora_protocol::handshake::Support;
use agora_protocol::v1::{self, event::Body};
use prost::Message;

use super::*;
use crate::session::NodeSession;
use crate::store::SqliteStore;

// ---- the list, as plain data ----

fn at(s: u64) -> Now {
    Now {
        mono: s * 1000,
        wall: 1_000_000 + s * 1000,
    }
}

fn news(trigger: Trigger, subject: &str) -> News {
    News {
        about: About::Event {
            trigger,
            subject: subject.into(),
            expires_at_ms: 0,
        },
        text: subject.into(),
        priority: trigger.priority(),
    }
}

fn not_told(list: &mut List, n: News, since: Now) {
    let id = list.sending(&n.about);
    list.put(id, n, since, Sent::NotTold);
}

fn subjects(list: &List) -> Vec<&str> {
    list.entries.iter().map(|e| e.news.text.as_str()).collect()
}

#[test]
fn what_asks_goes_first_then_the_oldest_and_what_is_not_true_now_is_passed_by() {
    let mut list = List::default();
    not_told(&mut list, news(Trigger::NodeOffline, "n1"), at(0));
    not_told(&mut list, news(Trigger::AgentDone, "n1/a"), at(1));
    not_told(&mut list, news(Trigger::ApprovalRequested, "n1/p"), at(2));
    let join = News {
        about: About::Join,
        text: "1".into(),
        priority: Priority::High,
    };
    not_told(&mut list, join, at(3));
    let next = |list: &mut List, look: &dyn Fn(&About) -> Look| {
        list.next(at(10), look).map(|(id, n)| (id, n.text))
    };
    let (id, text) = next(&mut list, &|_| Look::True).unwrap();
    assert_eq!(text, "n1/p");
    assert!(list.answered(id, Sent::Told));
    let (_, text) = next(&mut list, &|a| match a {
        About::Join => Look::Says("2 now".into()),
        About::Event { .. } => Look::True,
    })
    .unwrap();
    assert_eq!(text, "2 now");
    // Nothing is true now: nothing is sent, and nothing is lost.
    assert_eq!(next(&mut list, &|_| Look::NotNow), None);
    assert_eq!(subjects(&list), ["n1", "n1/a", "1"]);
    let over = |a: &About| {
        if *a == About::Join {
            Look::Over
        } else {
            Look::True
        }
    };
    assert_eq!(next(&mut list, &over).unwrap().1, "n1");
    assert_eq!(subjects(&list), ["n1", "n1/a"]);
}

#[test]
fn a_notice_is_tried_for_ten_minutes_by_either_clock() {
    let mut list = List::default();
    not_told(&mut list, news(Trigger::NodeOffline, "n1"), at(0));
    // Every try fails: when they come.
    let (mut now, mut tries) = (0, Vec::new());
    loop {
        now += list.wait(&WAITS).as_secs();
        let Some((id, _)) = list.next(at(now), |_| Look::True) else {
            break;
        };
        assert!(!list.answered(id, Sent::NotTold));
        tries.push(now);
    }
    assert_eq!(tries, [15, 45, 105, 225, 345, 465, 585]);
    assert!(list.entries.is_empty());
    // A computer that slept for an hour: its clock that never goes back may not have counted it.
    not_told(&mut list, news(Trigger::NodeOffline, "n1"), at(0));
    let woke = Now {
        mono: 15_000,
        ..at(3600)
    };
    assert_eq!(list.next(woke, |_| Look::True), None);
}

#[test]
fn one_notice_of_each_waits_and_a_newer_send_ends_the_older_one() {
    let mut list = List::default();
    let blocked = || news(Trigger::AgentBlocked, "n1/a");
    not_told(&mut list, blocked(), at(0));
    not_told(&mut list, blocked(), at(70));
    assert_eq!(list.entries.len(), 1);
    assert_eq!(list.entries[0].since.mono, 70_000);
    // The newer one arrives: nothing waits, also when the older one fails only after it.
    let older = list.sending(&blocked().about);
    let newer = list.sending(&blocked().about);
    list.put(newer, blocked(), at(140), Sent::Told);
    list.put(older, blocked(), at(139), Sent::NotTold);
    assert!(list.entries.is_empty() && list.sending.is_empty());
    // What may have arrived, or never will, does not wait.
    for sent in [Sent::Told, Sent::Perhaps, Sent::Refused] {
        let id = list.sending(&blocked().about);
        list.put(id, blocked(), at(0), sent);
        assert!(list.entries.is_empty(), "{sent:?}");
    }
}

#[test]
fn a_server_that_says_its_own_failure_gets_it_three_times_in_all() {
    let mut list = List::default();
    let id = list.sending(&news(Trigger::NodeOffline, "n1").about);
    list.put(id, news(Trigger::NodeOffline, "n1"), at(0), Sent::Failed);
    // Tries that did not reach it do not count.
    for sent in [Sent::NotTold, Sent::Failed, Sent::NotTold, Sent::Failed] {
        assert_eq!(subjects(&list), ["n1"], "{sent:?}");
        assert!(!list.answered(id, sent));
    }
    assert!(list.entries.is_empty());
}

#[test]
fn a_full_list_lets_the_oldest_news_go_before_a_request() {
    let mut list = List::default();
    not_told(&mut list, news(Trigger::ApprovalRequested, "n1/p"), at(0));
    for i in 1..=MOST as u64 {
        not_told(
            &mut list,
            news(Trigger::AgentDone, &format!("n1/{i}")),
            at(i),
        );
    }
    assert_eq!(list.entries.len(), MOST);
    assert_eq!(subjects(&list)[..2], ["n1/p", "n1/2"]);
}

#[test]
fn a_list_full_of_requests_keeps_them_all_when_news_comes() {
    let mut list = List::default();
    for i in 0..MOST as u64 {
        let ask = news(Trigger::ApprovalRequested, &format!("n1/{i}"));
        not_told(&mut list, ask, at(i));
    }
    not_told(&mut list, news(Trigger::AgentDone, "n1/a"), at(99));
    assert_eq!(list.entries.len(), MOST);
    assert!(list.entries.iter().all(|e| e.news.about.asks()));
    // One more request takes the oldest one's place.
    let ask = news(Trigger::ApprovalRequested, "n1/new");
    not_told(&mut list, ask, at(100));
    assert_eq!(list.entries.len(), MOST);
    assert_eq!(subjects(&list)[0], "n1/1");
    assert_eq!(subjects(&list)[MOST - 1], "n1/new");
}

// ---- the hub and a target ----

/// A target that answers each post to its hook with the next of `answers` (the last one stays), and keeps what it was posted. Only the
/// first `answered` posts get their answer; the others wait for it ([`Hook::answers_only`]).
struct Hook {
    target: Target,
    seen: Arc<Mutex<Vec<(u16, String)>>>,
    answers: Arc<Mutex<Vec<u16>>>,
    answered: Arc<AtomicUsize>,
}

impl Hook {
    fn new(answers: &[u16]) -> Self {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let answers = Arc::new(Mutex::new(answers.to_vec()));
        let answered = Arc::new(AtomicUsize::new(usize::MAX));
        let (log, next) = (Arc::clone(&seen), Arc::clone(&answers));
        let gate = Arc::clone(&answered);
        std::thread::spawn(move || {
            for s in l.incoming() {
                let (mut s, log, next) = (s.unwrap(), Arc::clone(&log), Arc::clone(&next));
                let gate = Arc::clone(&gate);
                // t-12058: something else on the machine may connect, and say nothing.
                std::thread::spawn(move || {
                    let _ = s.set_read_timeout(Some(Duration::from_millis(300)));
                    let (mut got, mut buf) = (Vec::new(), [0u8; 2048]);
                    while !got.ends_with(b"}") {
                        match s.read(&mut buf) {
                            Ok(n) if n > 0 => got.extend_from_slice(&buf[..n]),
                            _ => break,
                        }
                    }
                    let text = String::from_utf8_lossy(&got).to_string();
                    if !text.starts_with("POST /hook") {
                        return;
                    }
                    let status = {
                        let mut next = next.lock().unwrap();
                        if next.len() > 1 {
                            next.remove(0)
                        } else {
                            next[0]
                        }
                    };
                    let nth = {
                        let mut log = log.lock().unwrap();
                        log.push((status, text));
                        log.len()
                    };
                    while nth > gate.load(Ordering::SeqCst) {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    let _ = write!(s, "HTTP/1.1 {status} X\r\nContent-Length: 0\r\n\r\n");
                });
            }
        });
        let (mut targets, _) =
            deliver::parse_targets(&format!("webhook http://127.0.0.1:{port}/hook"));
        Self {
            target: targets.remove(0),
            seen,
            answers,
            answered,
        }
    }

    fn answers(&self) -> Vec<u16> {
        self.seen.lock().unwrap().iter().map(|(s, _)| *s).collect()
    }

    fn now_answers(&self, status: u16) {
        *self.answers.lock().unwrap() = vec![status];
    }

    /// Posts after the first `n` get no answer until [`Self::answers_all`]. Nothing is tried again before its answer came, so what the
    /// test changes meanwhile is changed for certain before the next try is decided, however slow this machine is (t-19549).
    fn answers_only(&self, n: usize) {
        self.answered.store(n, Ordering::SeqCst);
    }

    fn answers_all(&self) {
        self.answers_only(usize::MAX);
    }

    /// Waits for `n` posts, then a little for what the sender does with the answer.
    fn until(&self, n: usize) {
        let t0 = Instant::now();
        while self.answers().len() < n {
            assert!(
                t0.elapsed() < Duration::from_secs(10),
                "{n} posts: {:?}",
                self.answers()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The hub's store for a session that owns its way to it.
struct Store(Arc<Hub>);

impl std::ops::Deref for Store {
    type Target = SqliteStore;

    fn deref(&self) -> &SqliteStore {
        self.0.store()
    }
}

const MINUTE: u64 = 60_000;

/// A hub with one machine, `n1`, whose agent `a` runs, and its notifier with the waits given (none without a target).
struct Rig {
    hub: Arc<Hub>,
    node: NodeSession<Store>,
    seq: u64,
}

impl Rig {
    fn new(targets: Vec<Target>, wait_ms: u64) -> Self {
        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        let support = Support {
            generations: vec![1],
            capabilities: Vec::new(),
            required: Vec::new(),
        };
        let mut node = NodeSession::new(Store(Arc::clone(&hub)), "n1", &support);
        let hello = v1::Hello {
            role: v1::Role::Node as i32,
            protocol_generations: vec![1],
            ..Default::default()
        };
        node.hello(&hello, 0).unwrap();
        node.resume(&v1::Resume::default()).unwrap();
        let mut rig = Self { hub, node, seq: 0 };
        rig.online();
        rig.say(
            1,
            Body::AgentStarted(v1::AgentStarted {
                agent_id: "a".into(),
                node_id: "n1".into(),
                run_id: vec![1; 16],
                ..Default::default()
            }),
        );
        let listens = !targets.is_empty();
        let waits = [Duration::from_millis(wait_ms)];
        crate::notifier::spawn_with(
            Arc::clone(&rig.hub),
            targets,
            Catalog::english(),
            None,
            &waits,
        );
        let t0 = Instant::now();
        while listens && rig.hub.subscriber_count() == 0 {
            assert!(t0.elapsed() < Duration::from_secs(5), "never subscribed");
            std::thread::sleep(Duration::from_millis(5));
        }
        rig
    }

    fn say(&mut self, at_ms: u64, body: Body) {
        self.seq += 1;
        let event = v1::Event {
            producer_id: "n1".into(),
            seq: self.seq,
            at_ms,
            body: Some(body),
        };
        self.hub
            .ingest(&mut self.node, &event.encode_to_vec())
            .unwrap();
    }

    fn online(&mut self) {
        self.say(
            1,
            Body::NodeOnline(v1::NodeOnline {
                node_id: "n1".into(),
                ..Default::default()
            }),
        );
    }

    fn request(&mut self) {
        self.say(
            5,
            Body::ApprovalRequested(v1::ApprovalRequested {
                approval_id: "p".into(),
                agent_id: "a".into(),
                ..Default::default()
            }),
        );
    }

    fn state(&mut self, at_ms: u64, state: AgentState) {
        self.say(
            at_ms,
            Body::AgentStateChanged(v1::AgentStateChanged {
                agent_id: "a".into(),
                state: state as i32,
                reported: true,
            }),
        );
    }
}

/// Long enough for several tries at the waits used here.
fn several_waits() {
    std::thread::sleep(Duration::from_millis(600));
}

#[test]
fn a_request_reaches_a_target_that_was_down_once() {
    let hook = Hook::new(&[503, 429, 200]);
    let mut rig = Rig::new(vec![hook.target.clone()], 100);
    rig.request();
    hook.until(3);
    several_waits();
    assert_eq!(hook.answers(), [503, 429, 200]);
}

#[test]
fn an_answered_request_is_not_told_late() {
    let hook = Hook::new(&[503]);
    let mut rig = Rig::new(vec![hook.target.clone()], 300);
    hook.answers_only(0);
    rig.request();
    hook.until(1);
    rig.say(
        6,
        Body::ApprovalResolved(v1::ApprovalResolved {
            approval_id: "p".into(),
            approved: true,
            ..Default::default()
        }),
    );
    hook.now_answers(200);
    hook.answers_all();
    several_waits();
    assert_eq!(hook.answers(), [503]);
}

/// A bad network takes the machine and the target together: for a moment the view holds no request, and the one said again is a repeat.
#[test]
fn a_request_said_again_after_its_machine_connected_anew_is_still_told_once() {
    let hook = Hook::new(&[503]);
    let mut rig = Rig::new(vec![hook.target.clone()], 100);
    hook.answers_only(0);
    rig.request();
    hook.until(1);
    rig.online();
    assert!(rig.hub.view().0.approvals.is_empty());
    hook.now_answers(200);
    hook.answers_all();
    several_waits();
    assert_eq!(hook.answers(), [503], "told of what the view did not hold");
    rig.request();
    hook.until(2);
    several_waits();
    assert_eq!(hook.answers(), [503, 200]);
}

#[test]
fn an_agent_blocked_twice_rings_once_when_the_second_notice_goes_through() {
    let hook = Hook::new(&[503, 200]);
    let mut rig = Rig::new(vec![hook.target.clone()], 400);
    hook.answers_only(0);
    rig.state(10, AgentState::Blocked);
    hook.until(1);
    rig.state(20, AgentState::Working);
    hook.answers_all();
    rig.state(2 * MINUTE, AgentState::Blocked);
    hook.until(2);
    several_waits();
    assert_eq!(hook.answers(), [503, 200]);
}

#[test]
fn a_server_that_always_fails_is_sent_one_notice_three_times() {
    let hook = Hook::new(&[500]);
    let mut rig = Rig::new(vec![hook.target.clone()], 60);
    rig.request();
    hook.until(3);
    several_waits();
    assert_eq!(hook.answers(), [500; 3]);
}

#[test]
fn a_machine_offline_online_and_offline_within_a_minute_is_told_once() {
    let hook = Hook::new(&[503]);
    let mut rig = Rig::new(vec![hook.target.clone()], 100);
    hook.answers_only(0);
    rig.hub.node_disconnected("n1", 1_000).unwrap();
    hook.until(1);
    rig.online();
    hook.now_answers(200);
    hook.answers_all();
    several_waits();
    assert_eq!(hook.answers(), [503], "said offline while online");
    rig.hub.node_disconnected("n1", 2_000).unwrap();
    hook.until(2);
    several_waits();
    assert_eq!(hook.answers(), [503, 200]);
}

#[test]
fn a_dead_target_holds_up_no_other() {
    let (dead, well) = (Hook::new(&[503]), Hook::new(&[503, 200]));
    let rig = Rig::new(Vec::new(), 0);
    rig.hub.node_disconnected("n1", 1_000).unwrap();
    let line = |hook: &Hook| {
        let waits = [Duration::from_millis(100)];
        let target = hook.target.clone();
        Line::new(target, "t".into(), &waits, |_| String::new(), &rig.hub)
    };
    // The dead one's list is being worked when the other one's notice has to wait too.
    line(&dead).send(news(Trigger::NodeOffline, "n1"));
    dead.until(2);
    line(&well).send(news(Trigger::NodeOffline, "n1"));
    well.until(2);
    assert_eq!(well.answers(), [503, 200]);
    assert!(dead.answers().iter().all(|s| *s == 503));
}

#[test]
fn a_hub_that_is_gone_sends_nothing_more() {
    let hook = Hook::new(&[503]);
    let Rig { hub, node, .. } = Rig::new(Vec::new(), 0);
    drop(node);
    hub.node_disconnected("n1", 1_000).unwrap();
    let waits = [Duration::from_millis(200)];
    let line = Line::new(
        hook.target.clone(),
        "t".into(),
        &waits,
        |_| String::new(),
        &hub,
    );
    hook.answers_only(1);
    line.send(news(Trigger::NodeOffline, "n1"));
    // It is tried again while the hub is there.
    hook.until(2);
    assert_eq!(Arc::strong_count(&hub), 1);
    drop(hub);
    hook.answers_all();
    several_waits();
    assert_eq!(hook.answers(), [503; 2]);
}

#[test]
fn the_look_at_each_kind_of_notice() {
    let hook = Hook::new(&[200]);
    let mut rig = Rig::new(vec![hook.target.clone()], 60_000);
    let of = |rig: &Rig, trigger, subject: &str, expires, wall| {
        rig.hub.look_at_notice(trigger, subject, expires, wall)
    };
    use Trigger::{AgentBlocked, AgentDone, ApprovalRequested, NodeOffline};
    assert_eq!(of(&rig, ApprovalRequested, "n1/p", 0, 9), Look::NotNow);
    rig.request();
    assert_eq!(of(&rig, ApprovalRequested, "n1/p", 0, 9), Look::True);
    assert_eq!(of(&rig, ApprovalRequested, "n1/p", 10, 9), Look::True);
    assert_eq!(of(&rig, ApprovalRequested, "n1/p", 10, 10), Look::Over);
    rig.state(10, AgentState::Blocked);
    assert_eq!(of(&rig, AgentBlocked, "n1/a", 0, 9), Look::True);
    assert_eq!(of(&rig, AgentDone, "n1/a", 0, 9), Look::NotNow);
    assert_eq!(of(&rig, AgentBlocked, "n1/b", 0, 9), Look::NotNow);
    assert_eq!(of(&rig, NodeOffline, "n1", 0, 9), Look::NotNow);
    rig.hub.node_disconnected("n1", 1_000).unwrap();
    assert_eq!(of(&rig, NodeOffline, "n1", 0, 9), Look::True);
}
