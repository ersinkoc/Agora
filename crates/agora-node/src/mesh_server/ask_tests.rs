//! ADR-0200 layer 1 (t-12291): a permission hook waiting on its own connection ([`ask_wait`]), with a scripted taker.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use crate::hook_ask::{AskDecision, AskEnd};
use std::sync::mpsc::{sync_channel, SyncSender};

/// A taker that opens one question (or refuses it), keeps its channel as the node's questions do, and records each close.
struct Taker {
    refuse: Option<AskNot>,
    wait: Duration,
    pending: AtomicBool,
    sender: Mutex<Option<SyncSender<AskDecision>>>,
    closed: Mutex<Vec<(String, AskEnd)>>,
}

impl Taker {
    fn new(wait: Duration) -> Self {
        Self {
            refuse: None,
            wait,
            pending: AtomicBool::new(true),
            sender: Mutex::new(None),
            closed: Mutex::new(Vec::new()),
        }
    }

    fn closes(&self) -> Vec<(String, AskEnd)> {
        self.closed.lock().unwrap().clone()
    }
}

impl StateReports for Taker {
    fn report(
        &self,
        _agent: &AgentId,
        _peer: Option<u32>,
        _token: &str,
        _state: &str,
        _seq: u64,
        _session: Option<&str>,
    ) -> Result<(), &'static str> {
        Ok(())
    }

    fn ask_permission(
        &self,
        _agent: &AgentId,
        _peer: Option<u32>,
        _ask: &PermissionAsk<'_>,
    ) -> Result<AskTicket, AskNot> {
        if let Some(not) = self.refuse {
            return Err(not);
        }
        let (sender, answer) = sync_channel(1);
        *self.sender.lock().unwrap() = Some(sender);
        Ok(AskTicket {
            approval_id: "ap-1".into(),
            answer,
            wake: None,
            wait: self.wait,
        })
    }

    fn ask_pending(&self, _approval_id: &str) -> bool {
        self.pending.load(Ordering::Acquire)
    }

    fn ask_close(&self, approval_id: &str, end: AskEnd) {
        self.closed
            .lock()
            .unwrap()
            .push((approval_id.to_string(), end));
        if let Some(s) = self.sender.lock().unwrap().take() {
            let _ = s.try_send(AskDecision::Ended(end));
        }
    }
}

fn input() -> Value {
    json!({"command": "ls"})
}

fn ask(input: &Value) -> PermissionAsk<'_> {
    PermissionAsk {
        token: "t",
        seq: 1,
        binding: "b",
        tool: "Bash",
        input,
        session: None,
        held: Duration::ZERO,
    }
}

fn wait(taker: &Taker, stop: &AtomicBool, hung_up: &mut dyn FnMut() -> bool) -> Message {
    let input = input();
    ask_wait(
        json!(7),
        &AgentId::new("agent-1"),
        Some(1),
        taker,
        &ask(&input),
        stop,
        &mut |_, d| {
            std::thread::sleep(d.min(Duration::from_millis(20)));
            hung_up()
        },
    )
}

fn result(m: Message) -> Value {
    match m {
        Message::Response { id, result } => {
            assert_eq!(id, json!(7));
            result
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn an_answer_reaches_the_hook_as_its_word_and_closes_nothing() {
    for (decision, word) in [(AskDecision::Allow, "allow"), (AskDecision::Deny, "deny")] {
        let taker = Taker::new(Duration::from_secs(30));
        let stop = AtomicBool::new(false);
        let answered = std::thread::scope(|s| {
            s.spawn(|| {
                while taker.sender.lock().unwrap().is_none() {
                    std::thread::sleep(Duration::from_millis(5));
                }
                std::thread::sleep(Duration::from_millis(150));
                let sender = taker.sender.lock().unwrap().take().unwrap();
                sender.try_send(decision).unwrap();
            });
            wait(&taker, &stop, &mut || false)
        });
        assert_eq!(result(answered), json!({"decision": word}));
        assert!(taker.closes().is_empty());
    }
}

#[test]
fn a_hook_that_hangs_up_closes_its_question() {
    let taker = Taker::new(Duration::from_secs(30));
    let stop = AtomicBool::new(false);
    let mut polls = 0;
    let out = wait(&taker, &stop, &mut || {
        polls += 1;
        polls > 2
    });
    assert_eq!(result(out), json!({"decision": null, "ended": "closed"}));
    assert_eq!(taker.closes(), [("ap-1".to_string(), AskEnd::Closed)]);
}

#[test]
fn the_endpoint_closing_closes_the_question() {
    let taker = Taker::new(Duration::from_secs(30));
    let stop = AtomicBool::new(true);
    let out = wait(&taker, &stop, &mut || false);
    assert_eq!(result(out), json!({"decision": null, "ended": "closed"}));
    assert_eq!(taker.closes(), [("ap-1".to_string(), AskEnd::Closed)]);
}

#[test]
fn the_hooks_time_running_out_is_expired() {
    let taker = Taker::new(Duration::from_millis(300));
    let stop = AtomicBool::new(false);
    let started = Instant::now();
    let out = wait(&taker, &stop, &mut || false);
    assert!(started.elapsed() >= Duration::from_millis(300));
    assert_eq!(result(out), json!({"decision": null, "ended": "expired"}));
    assert_eq!(taker.closes(), [("ap-1".to_string(), AskEnd::Expired)]);
}

#[test]
fn a_card_no_longer_waiting_ends_the_wait() {
    let taker = Taker::new(Duration::from_secs(30));
    taker.pending.store(false, Ordering::Release);
    let stop = AtomicBool::new(false);
    let out = wait(&taker, &stop, &mut || false);
    assert_eq!(result(out), json!({"decision": null, "ended": "closed"}));
    assert_eq!(taker.closes(), [("ap-1".to_string(), AskEnd::Closed)]);
}

#[test]
fn a_question_closed_elsewhere_is_told_its_word() {
    let taker = Taker::new(Duration::from_secs(30));
    let stop = AtomicBool::new(false);
    let out = std::thread::scope(|s| {
        s.spawn(|| {
            while taker.sender.lock().unwrap().is_none() {
                std::thread::sleep(Duration::from_millis(5));
            }
            let sender = taker.sender.lock().unwrap().take().unwrap();
            sender
                .try_send(AskDecision::Ended(AskEnd::Elsewhere))
                .unwrap();
        });
        wait(&taker, &stop, &mut || false)
    });
    assert_eq!(result(out), json!({"decision": null, "ended": "elsewhere"}));
    assert!(taker.closes().is_empty(), "the closer told it already");
}

#[test]
fn a_question_not_opened_is_refused_or_ended_at_once() {
    let mut taker = Taker::new(Duration::from_secs(30));
    taker.refuse = Some(AskNot::Refused("binding"));
    let stop = AtomicBool::new(false);
    match wait(&taker, &stop, &mut || false) {
        Message::ErrorResponse { id, code, data } => {
            assert_eq!((id, code), (json!(7), -32001));
            assert_eq!(
                data,
                Some(json!({"code": "agent.ask_refused", "reason": "binding"}))
            );
        }
        other => panic!("{other:?}"),
    }
    for end in [AskEnd::NoOne, AskEnd::Busy, AskEnd::Cut, AskEnd::Secret] {
        taker.refuse = Some(AskNot::Ended(end));
        let out = wait(&taker, &stop, &mut || false);
        assert_eq!(result(out), json!({"decision": null, "ended": end.word()}));
    }
    assert!(taker.closes().is_empty());
}

#[test]
fn a_question_line_is_read_whole_and_its_input_bounded() {
    let p = json!({"token": "t", "seq": 9, "hook": "b", "tool": "Bash", "input": {"command": "ls"}, "session_id": "s"});
    let ask = permission_ask_of(Some(&p)).unwrap();
    assert_eq!(
        (ask.token, ask.seq, ask.binding, ask.tool, ask.session),
        ("t", 9, "b", "Bash", Some("s"))
    );
    assert_eq!(ask.input, &json!({"command": "ls"}));
    for bad in [
        json!({"input": "ls"}),
        json!({"input": ["ls"]}),
        json!({"tool": "Bash"}),
    ] {
        assert_eq!(permission_ask_of(Some(&bad)).err(), Some("input"), "{bad}");
    }
    assert_eq!(permission_ask_of(None).err(), Some("input"));
    let big = json!({"input": {"content": "x".repeat(crate::hook_ask::MAX_ASK_INPUT)}});
    assert_eq!(permission_ask_of(Some(&big)).err(), Some("input"));
    // Missing words are empty, refused where they are checked.
    let bare = json!({"input": {}});
    let ask = permission_ask_of(Some(&bare)).unwrap();
    assert_eq!(
        (ask.token, ask.binding, ask.tool, ask.session),
        ("", "", "", None)
    );
}
