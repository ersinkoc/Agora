use super::*;
use crate::approvals::{always_signed_message, signed_message, Decide, Pending, Verifier};
use agora_protocol::v1::{ApprovalResolve, ApprovalScope};
use std::collections::VecDeque;
use std::io::ErrorKind;

/// A device "signs" by prefixing `key` to the message.
struct Fake;

impl Verifier for Fake {
    fn verify(&self, device: &str, message: &[u8], signature: &[u8]) -> bool {
        device == "phone" && signature.strip_prefix(b"key".as_slice()) == Some(message)
    }
}

#[derive(Default)]
struct Told(Mutex<Vec<String>>, Mutex<Vec<Pending>>);

impl CardEvents for Told {
    fn raised(&self, p: &Pending) {
        self.0.lock().unwrap().push(format!("raised {}", p.id));
        self.1.lock().unwrap().push(p.clone());
    }
    fn withdrawn(&self, approval_id: &str) {
        self.0
            .lock()
            .unwrap()
            .push(format!("withdrawn {approval_id}"));
    }
}

impl Told {
    fn said(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }
    fn card(&self, id: &str) -> Pending {
        self.1
            .lock()
            .unwrap()
            .iter()
            .find(|p| p.id == id)
            .cloned()
            .unwrap()
    }
}

fn asks() -> (HostAsks, Arc<NodeApprovals>, Arc<Told>) {
    let approvals = Arc::new(NodeApprovals::new("node-1", Box::new(Fake)));
    let told = Arc::new(Told::default());
    (
        HostAsks::new(
            Arc::clone(&approvals),
            Arc::clone(&told) as Arc<dyn CardEvents>,
        ),
        approvals,
        told,
    )
}

fn agent(n: u32) -> AgentId {
    AgentId::new(format!("agent-{n}"))
}

/// Opens `who`'s card for request `req` and gives its id and its connection's side.
fn open(a: &HostAsks, who: &AgentId, req: &str, session: bool) -> (String, Held) {
    let held = a.open(who, req, "Bash", "ls", session, 0, 60_000).unwrap();
    let id = a
        .lock()
        .open
        .get(who)
        .map(|c| c.approval_id.clone())
        .unwrap();
    (id, held)
}

fn decision(id: &str, approved: bool) -> ApprovalResolve {
    let mut signature = b"key".to_vec();
    signature.extend(signed_message("node-1", id, approved));
    ApprovalResolve {
        approval_id: id.into(),
        approved,
        signer_device_id: "phone".into(),
        signature,
        scope: ApprovalScope::Once as i32,
        ..Default::default()
    }
}

fn always(p: &Pending) -> ApprovalResolve {
    let mut signature = b"key".to_vec();
    signature.extend(always_signed_message("node-1", &p.id, p));
    ApprovalResolve {
        approval_id: p.id.clone(),
        approved: true,
        signer_device_id: "phone".into(),
        signature,
        scope: ApprovalScope::Always as i32,
        ..Default::default()
    }
}

fn begin(
    a: &HostAsks,
    r: &ApprovalResolve,
    session_permitted: bool,
) -> Result<Answering, NotAnswered> {
    a.begin_answer(&r.approval_id, |q| {
        q.resolve_decided(
            r,
            1_000,
            Decide {
                always: session_permitted,
                once: true,
            },
        )
    })
}

fn good() -> Value {
    json!({
        "id": "req-1",
        "kind": "approval",
        "title": "Run a command",
        "tool": "Bash",
        "input": {"command": "ls -la"},
        "allow_note": true,
        "scopes": ["once", "session"],
        "expires_ms": 120000
    })
}

fn plain(t: &str) -> String {
    t.to_string()
}

#[test]
fn a_well_formed_approval_is_read_and_anything_else_is_bad() {
    let r = approval_request_of(&good()).unwrap();
    assert_eq!((r.id.as_str(), r.tool.as_str()), ("req-1", "Bash"));
    assert_eq!(r.input, json!({"command": "ls -la"}));
    assert!(r.session);
    assert_eq!(r.expires_ms, 120_000);
    assert!(!r.truncated);
    assert!(r.shown.is_empty());
    // Only `once`, or no scopes at all: no session.
    let mut once = good();
    once["scopes"] = json!(["once"]);
    assert!(!approval_request_of(&once).unwrap().session);
    let mut none = good();
    none.as_object_mut().unwrap().remove("scopes");
    assert!(!approval_request_of(&none).unwrap().session);
    // A key it does not know is ignored; the optional fields are kept for the card.
    let mut more = good();
    more["something_new"] = json!({"x": 1});
    more["context"] = json!("in /w");
    more["diff"] = json!("+a\n-b");
    more["risk"] = json!("medium");
    more["source"] = json!({"name": "model"});
    more["write_targets"] = json!(["/w/a.txt"]);
    more["truncated"] = json!(true);
    let r = approval_request_of(&more).unwrap();
    assert!(r.truncated);
    assert_eq!(
        r.shown.keys().map(String::as_str).collect::<Vec<_>>(),
        ["context", "diff", "risk", "source", "write_targets"]
    );
    let bad = |change: &dyn Fn(&mut Value)| {
        let mut v = good();
        change(&mut v);
        approval_request_of(&v)
    };
    type Break = Box<dyn Fn(&mut Value)>;
    let cases: Vec<(&str, Break)> = vec![
        ("not an object", Box::new(|v| *v = json!([1]))),
        ("kind", Box::new(|v| v["kind"] = json!("choice"))),
        (
            "no kind",
            Box::new(|v| {
                v.as_object_mut().unwrap().remove("kind");
            }),
        ),
        ("id number", Box::new(|v| v["id"] = json!(7))),
        ("id empty", Box::new(|v| v["id"] = json!(""))),
        ("id long", Box::new(|v| v["id"] = json!("x".repeat(129)))),
        ("id control", Box::new(|v| v["id"] = json!("a\u{7}b"))),
        ("tool", Box::new(|v| v["tool"] = json!("rm -rf"))),
        (
            "no tool",
            Box::new(|v| {
                v.as_object_mut().unwrap().remove("tool");
            }),
        ),
        ("input string", Box::new(|v| v["input"] = json!("ls"))),
        (
            "input big",
            Box::new(|v| v["input"] = json!({"c": "x".repeat(MAX_HOST_INPUT)})),
        ),
        (
            "scopes always",
            Box::new(|v| v["scopes"] = json!(["once", "always"])),
        ),
        (
            "scopes string",
            Box::new(|v| v["scopes"] = json!("session")),
        ),
        ("scopes number", Box::new(|v| v["scopes"] = json!([1]))),
        ("truncated", Box::new(|v| v["truncated"] = json!("yes"))),
        ("allow_note", Box::new(|v| v["allow_note"] = json!(1))),
        ("expires", Box::new(|v| v["expires_ms"] = json!(-1))),
        ("expires text", Box::new(|v| v["expires_ms"] = json!("5"))),
        (
            "title",
            Box::new(|v| v["title"] = json!("t".repeat(MAX_TITLE + 1))),
        ),
        (
            "context",
            Box::new(|v| v["context"] = json!("c".repeat(MAX_CONTEXT + 1))),
        ),
        (
            "diff",
            Box::new(|v| v["diff"] = json!("d".repeat(MAX_DIFF + 1))),
        ),
        ("diff number", Box::new(|v| v["diff"] = json!(1))),
        (
            "risk",
            Box::new(|v| v["risk"] = json!("r".repeat(MAX_SMALL_VALUE))),
        ),
        ("targets", Box::new(|v| v["write_targets"] = json!([1]))),
        (
            "targets many",
            Box::new(|v| v["write_targets"] = json!(vec!["a"; MAX_WRITE_TARGETS + 1])),
        ),
        (
            "target long",
            Box::new(|v| v["write_targets"] = json!(["a".repeat(MAX_WRITE_TARGET + 1)])),
        ),
    ];
    for (what, change) in &cases {
        assert_eq!(bad(change.as_ref()).err(), Some(NoCard::Bad), "{what}");
    }
    // The bounds themselves are taken.
    let edge = bad(&|v| {
        v["id"] = json!("x".repeat(128));
        v["context"] = json!("c".repeat(MAX_CONTEXT));
        v["input"] = json!({"c": "x".repeat(MAX_HOST_INPUT - 8)});
    });
    assert!(edge.is_ok(), "{edge:?}");
}

#[test]
fn the_card_shows_the_input_as_layer_1_does_and_what_the_request_shows_beside_it() {
    let r = approval_request_of(&good()).unwrap();
    assert_eq!(
        render(&r, plain),
        Rendered::Card {
            action: "Bash".into(),
            detail: "ls -la".into()
        }
    );
    let mut v = good();
    v["tool"] = json!("write_file");
    v["input"] = json!({"path": "/w/a.txt", "content": "hi"});
    v["write_targets"] = json!(["/w/a.txt"]);
    v["risk"] = json!("low");
    let r = approval_request_of(&v).unwrap();
    assert_eq!(
        render(&r, plain),
        Rendered::Card {
            action: "write_file".into(),
            detail: "{\"content\":\"hi\",\"path\":\"/w/a.txt\"}\n\n{\"risk\":\"low\",\"write_targets\":[\"/w/a.txt\"]}"
                .into()
        }
    );
    // Over 4 KiB in all (a diff the card cannot show whole): no card (D2, D4).
    let mut v = good();
    v["diff"] = json!("d".repeat(5000));
    assert_eq!(
        render(&approval_request_of(&v).unwrap(), plain),
        Rendered::Cut
    );
    // A text the node's redaction changes, in the input or beside it: no card (D5).
    let redact = |t: &str| t.replace("hunter2", "[secret]");
    let mut v = good();
    v["input"] = json!({"command": "echo hunter2"});
    assert_eq!(
        render(&approval_request_of(&v).unwrap(), redact),
        Rendered::Secret
    );
    let mut v = good();
    v["context"] = json!("pw hunter2");
    assert_eq!(
        render(&approval_request_of(&v).unwrap(), redact),
        Rendered::Secret
    );
}

#[test]
fn the_answer_frames_are_exactly_the_three_of_this_step() {
    assert_eq!(
        answer_frame(7, "req-1", Choice::Once),
        r#"{"id":7,"jsonrpc":"2.0","method":"agora/answer","params":{"decision":"allow","id":"req-1","scope":"once"}}"#
    );
    assert_eq!(
        answer_frame(8, "req-1", Choice::Session),
        r#"{"id":8,"jsonrpc":"2.0","method":"agora/answer","params":{"decision":"allow","id":"req-1","scope":"session"}}"#
    );
    assert_eq!(
        answer_frame(9, "req-\"x\"", Choice::Deny),
        r#"{"id":9,"jsonrpc":"2.0","method":"agora/answer","params":{"decision":"deny","id":"req-\"x\""}}"#
    );
}

#[test]
fn a_reply_maps_to_a_closed_outcome_and_nothing_else_is_taken() {
    let reply = |result: Value| json!({"jsonrpc": "2.0", "id": 4, "result": result}).to_string();
    let of = |line: &str| reply_outcome(line.as_bytes(), 4);
    assert_eq!(of(&reply(json!({"status": "accepted"}))), Outcome::Accepted);
    assert_eq!(of(&reply(json!({"status": "stale"}))), Outcome::Stale);
    for (reason, code) in [
        ("invalid request id", Refusal::Id),
        ("invalid answer or option", Refusal::Answer),
        ("invalid decision or fields", Refusal::Fields),
        ("unsupported scope", Refusal::Scope),
        ("invalid or unsupported note", Refusal::Note),
        ("review complete input in terminal", Refusal::Truncated),
    ] {
        assert_eq!(
            of(&reply(json!({"status": "refused", "reason": reason}))),
            Outcome::Refused(Some(code)),
            "{reason}"
        );
    }
    // An unknown reason, or none: refused with no code; its text is never kept.
    assert_eq!(
        of(&reply(
            json!({"status": "refused", "reason": "Unsupported Scope"})
        )),
        Outcome::Refused(None)
    );
    assert_eq!(
        of(&reply(json!({"status": "refused"}))),
        Outcome::Refused(None)
    );
    let bad = Outcome::Unconfirmed(Unconfirmed::Bad);
    for line in [
        String::new(),
        "not json".into(),
        "[]".into(),
        reply(json!({"status": "ok"})),
        reply(json!({"status": 1})),
        reply(json!("accepted")),
        json!({"jsonrpc": "2.0", "id": 5, "result": {"status": "accepted"}}).to_string(),
        json!({"jsonrpc": "2.0", "id": "4", "result": {"status": "accepted"}}).to_string(),
        json!({"jsonrpc": "1.0", "id": 4, "result": {"status": "accepted"}}).to_string(),
        json!({"id": 4, "result": {"status": "accepted"}}).to_string(),
        json!({"jsonrpc": "2.0", "id": 4, "error": {"code": 1}, "result": {"status": "accepted"}})
            .to_string(),
        json!({"jsonrpc": "2.0", "id": 4, "method": "x", "result": {"status": "accepted"}})
            .to_string(),
        json!({"jsonrpc": "2.0", "id": 4, "error": {"code": -32600}}).to_string(),
    ] {
        assert_eq!(of(&line), bad, "{line}");
    }
    assert_eq!(Outcome::Refused(None).words(), ("refused", "unknown"));
    assert_eq!(
        Outcome::Unconfirmed(Unconfirmed::Timeout).words(),
        ("unconfirmed", "timeout")
    );
}

/// A reader that gives its chunks in order (an error kind stands for a read that failed so), then `then` for ever (`None`: end).
struct Script {
    chunks: VecDeque<Result<Vec<u8>, ErrorKind>>,
    then: Option<ErrorKind>,
}

impl Script {
    fn new(chunks: Vec<Result<&[u8], ErrorKind>>, then: Option<ErrorKind>) -> BufReader<Self> {
        BufReader::new(Self {
            chunks: chunks.into_iter().map(|c| c.map(<[u8]>::to_vec)).collect(),
            then,
        })
    }
}

impl Read for Script {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self.chunks.pop_front() {
            Some(Ok(mut bytes)) => {
                let n = bytes.len().min(buf.len());
                buf[..n].copy_from_slice(&bytes[..n]);
                if n < bytes.len() {
                    self.chunks.push_front(Ok(bytes.split_off(n)));
                }
                Ok(n)
            }
            Some(Err(kind)) => Err(kind.into()),
            None => match self.then {
                Some(kind) => {
                    std::thread::sleep(Duration::from_millis(5));
                    Err(kind.into())
                }
                None => Ok(0),
            },
        }
    }
}

#[test]
fn one_reply_line_is_read_bounded_by_its_size_and_its_time() {
    let soon = || Instant::now() + Duration::from_secs(5);
    let mut r = Script::new(
        vec![Ok(b"{\"a\""), Err(ErrorKind::WouldBlock), Ok(b":1}\nmore")],
        None,
    );
    assert_eq!(read_reply(&mut r, soon()).unwrap(), b"{\"a\":1}");
    assert_eq!(
        read_reply(&mut Script::new(vec![Ok(b"half")], None), soon()),
        Err(Unconfirmed::Closed)
    );
    assert_eq!(
        read_reply(
            &mut Script::new(vec![Err(ErrorKind::BrokenPipe)], None),
            soon()
        ),
        Err(Unconfirmed::Closed)
    );
    let at_limit = vec![b'x'; MAX_REPLY_LINE - 1];
    let mut line = at_limit.clone();
    line.push(b'\n');
    assert_eq!(
        read_reply(&mut Script::new(vec![Ok(&line)], None), soon()).unwrap(),
        at_limit
    );
    let over = vec![b'x'; MAX_REPLY_LINE];
    assert_eq!(
        read_reply(&mut Script::new(vec![Ok(&over), Ok(b"\n")], None), soon()),
        Err(Unconfirmed::Bad)
    );
    let started = Instant::now();
    assert_eq!(
        read_reply(
            &mut Script::new(vec![Ok(b"{")], Some(ErrorKind::TimedOut)),
            Instant::now() + Duration::from_millis(50)
        ),
        Err(Unconfirmed::Timeout)
    );
    assert!(started.elapsed() < Duration::from_secs(2));
}

fn order(rpc_id: u64) -> (AnswerOrder, Receiver<Outcome>) {
    let (reply, outcome) = sync_channel(1);
    (
        AnswerOrder {
            frame: answer_frame(rpc_id, "req-1", Choice::Once),
            rpc_id,
            reply,
        },
        outcome,
    )
}

#[test]
fn a_held_connection_carries_one_answer_and_its_reply_and_nothing_else() {
    let stop = AtomicBool::new(false);
    // The answer: one frame written, one reply read.
    let (tx, rx) = sync_channel(1);
    let held = Held {
        conn: 1,
        orders: rx,
    };
    let (o, outcome) = order(3);
    tx.send(o).unwrap();
    let mut written = Vec::new();
    let mut reader = Script::new(
        vec![Ok(
            b"{\"jsonrpc\":\"2.0\",\"id\":3,\"result\":{\"status\":\"accepted\"}}\n",
        )],
        Some(ErrorKind::WouldBlock),
    );
    assert_eq!(
        serve_held(&held, &mut written, &mut reader, &stop),
        HeldEnd::Answered
    );
    assert_eq!(outcome.try_recv(), Ok(Outcome::Accepted));
    assert_eq!(
        String::from_utf8(written).unwrap(),
        format!("{}\n", answer_frame(3, "req-1", Choice::Once))
    );
    // No reply in time: unconfirmed, never accepted.
    let (tx, rx) = sync_channel(1);
    let held = Held {
        conn: 2,
        orders: rx,
    };
    let (o, outcome) = order(4);
    tx.send(o).unwrap();
    let started = Instant::now();
    let end = serve_held(
        &held,
        &mut Vec::new(),
        &mut Script::new(vec![], Some(ErrorKind::TimedOut)),
        &stop,
    );
    assert_eq!(end, HeldEnd::Answered);
    assert_eq!(
        outcome.try_recv(),
        Ok(Outcome::Unconfirmed(Unconfirmed::Timeout))
    );
    assert!(started.elapsed() >= REPLY_WAIT && started.elapsed() < REPLY_WAIT * 2);
    // The connection ending before an answer, or carrying bytes the node did not ask for: gone.
    for chunks in [vec![], vec![Ok(b"x".as_slice())]] {
        let (_tx, rx) = sync_channel::<AnswerOrder>(1);
        let held = Held {
            conn: 3,
            orders: rx,
        };
        assert_eq!(
            serve_held(
                &held,
                &mut Vec::new(),
                &mut Script::new(chunks, None),
                &stop
            ),
            HeldEnd::Gone
        );
    }
    // The card let it go (closed, or a newer connection took it): released; the endpoint stopping: stopped.
    let (tx, rx) = sync_channel::<AnswerOrder>(1);
    drop(tx);
    let held = Held {
        conn: 4,
        orders: rx,
    };
    let mut idle = Script::new(vec![], Some(ErrorKind::WouldBlock));
    assert_eq!(
        serve_held(&held, &mut Vec::new(), &mut idle, &stop),
        HeldEnd::Released
    );
    let (_tx, rx) = sync_channel::<AnswerOrder>(1);
    let held = Held {
        conn: 5,
        orders: rx,
    };
    stop.store(true, Ordering::Release);
    assert_eq!(
        serve_held(&held, &mut Vec::new(), &mut idle, &stop),
        HeldEnd::Stopped
    );
}

#[test]
fn a_card_offers_the_session_only_when_the_host_did() {
    let (a, approvals, _) = asks();
    let (once_only, _h1) = open(&a, &agent(1), "req-1", false);
    let (with_session, _h2) = open(&a, &agent(2), "req-2", true);
    let waiting = approvals.waiting();
    let card = |id: &str| waiting.iter().find(|p| p.id == id).unwrap().clone();
    assert!(card(&once_only).offer.scopes().is_empty());
    let session = card(&with_session);
    assert_eq!(
        session.offer.scopes(),
        vec![ApprovalScope::Once as i32, ApprovalScope::Always as i32]
    );
    let always = session.offer.always.unwrap();
    assert_eq!(
        (always.label.as_str(), always.option_id.as_str()),
        ("session", "session")
    );
}

#[test]
fn a_verified_answer_writes_one_frame_and_a_second_answer_is_refused() {
    let (a, approvals, told) = asks();
    let who = agent(1);
    let (id, held) = open(&a, &who, "req-1", true);
    // A refused decision (a bad signature) leaves the card open and sends nothing.
    let mut forged = decision(&id, true);
    forged.signature = b"nope".to_vec();
    assert_eq!(
        begin(&a, &forged, true).err(),
        Some(NotAnswered::Refused(ApprovalError::BadSignature))
    );
    assert!(held.orders.try_recv().is_err());
    assert!(a.would_wait(&id));
    let answering = begin(&a, &decision(&id, true), true).unwrap();
    assert_eq!(answering.choice, Choice::Once);
    assert_eq!(answering.agent, who);
    assert!(!approvals.is_pending(&id), "taken from the queue");
    assert!(!a.would_wait(&id));
    // A second decision while the first is on its way: answered elsewhere, and no second frame.
    assert_eq!(
        begin(&a, &decision(&id, false), true).err(),
        Some(NotAnswered::Closed)
    );
    let order = held.orders.try_recv().unwrap();
    assert_eq!(
        order.frame,
        answer_frame(order.rpc_id, "req-1", Choice::Once)
    );
    assert!(held.orders.try_recv().is_err(), "one frame only");
    // Closes do not touch a card whose answer is on its way.
    assert!(!a.resolved(&who, "req-1"));
    assert!(!a.close_agent(&who));
    assert!(!a.close_conn(&who, held.conn));
    assert_eq!(a.close_all(), 0);
    order.reply.send(Outcome::Accepted).unwrap();
    assert_eq!(answering.outcome.try_recv(), Ok(Outcome::Accepted));
    a.finish(&id, Outcome::Accepted);
    assert_eq!(a.open_count(), 0);
    assert_eq!(
        told.said(),
        vec![format!("raised {id}")],
        "accepted: not withdrawn"
    );
    // After it: answered elsewhere.
    assert_eq!(
        begin(&a, &decision(&id, true), true).err(),
        Some(NotAnswered::Closed)
    );
    assert!(a.owns(&id));
}

#[test]
fn session_is_sent_only_for_a_signed_always_on_a_card_that_offered_it() {
    let (a, _, told) = asks();
    let (id, held) = open(&a, &agent(1), "req-1", true);
    let answering = begin(&a, &always(&told.card(&id)), true).unwrap();
    assert_eq!(answering.choice, Choice::Session);
    assert!(answering.resolution.always);
    let order = held.orders.try_recv().unwrap();
    assert!(order.frame.contains(r#""scope":"session""#));
    // A card that did not offer it: an ALWAYS decision is refused and the card stays open.
    let (id, held) = open(&a, &agent(2), "req-2", false);
    let refused = begin(&a, &always(&told.card(&id)), true).err();
    // Signed correctly for this card (the ALWAYS bytes of a card that offers none): refused for the scope, not the signature.
    assert_eq!(
        refused,
        Some(NotAnswered::Refused(ApprovalError::ScopeUnavailable))
    );
    // Offered, but the node's policy does not permit it now: refused too.
    let (id3, _held3) = open(&a, &agent(3), "req-3", true);
    assert_eq!(
        begin(&a, &always(&told.card(&id3)), false).err(),
        Some(NotAnswered::Refused(ApprovalError::ScopeForbidden))
    );
    assert!(held.orders.try_recv().is_err());
    assert!(a.would_wait(&id));
    // A deny is `deny`.
    let answering = begin(&a, &decision(&id, false), true).unwrap();
    assert_eq!(answering.choice, Choice::Deny);
    assert!(held
        .orders
        .try_recv()
        .unwrap()
        .frame
        .contains(r#""decision":"deny""#));
}

#[test]
fn an_outcome_other_than_accepted_withdraws_the_card() {
    for outcome in [
        Outcome::Stale,
        Outcome::Refused(Some(Refusal::Scope)),
        Outcome::Refused(None),
        Outcome::Unconfirmed(Unconfirmed::Timeout),
        Outcome::Unconfirmed(Unconfirmed::Closed),
        Outcome::Unconfirmed(Unconfirmed::Bad),
    ] {
        let (a, _, told) = asks();
        let (id, _held) = open(&a, &agent(1), "req-1", false);
        let _answering = begin(&a, &decision(&id, true), true).unwrap();
        a.finish(&id, outcome);
        assert_eq!(
            told.said(),
            vec![format!("raised {id}"), format!("withdrawn {id}")],
            "{outcome:?}"
        );
        assert_eq!(a.open_count(), 0);
    }
}

#[test]
fn a_connection_already_gone_gives_no_outcome_and_the_caller_reads_it_as_closed() {
    let (a, _, _) = asks();
    let (id, held) = open(&a, &agent(1), "req-1", false);
    drop(held);
    let answering = begin(&a, &decision(&id, true), true).unwrap();
    assert!(matches!(
        answering.outcome.try_recv(),
        Err(std::sync::mpsc::TryRecvError::Disconnected)
    ));
}

#[test]
fn the_same_request_again_keeps_the_card_and_takes_the_new_connection() {
    let (a, approvals, told) = asks();
    let who = agent(1);
    let (id, first) = open(&a, &who, "req-1", false);
    let (again, second) = open(&a, &who, "req-1", false);
    assert_eq!(again, id, "the same card");
    assert_ne!(second.conn, first.conn);
    assert_eq!(approvals.pending_count(), 1);
    // The older connection is let go; its end withdraws nothing.
    assert!(matches!(
        first.orders.try_recv(),
        Err(std::sync::mpsc::TryRecvError::Disconnected)
    ));
    assert!(!a.close_conn(&who, first.conn));
    assert_eq!(told.said(), vec![format!("raised {id}")]);
    // The newer one's end withdraws it.
    assert!(a.close_conn(&who, second.conn));
    assert_eq!(
        told.said(),
        vec![format!("raised {id}"), format!("withdrawn {id}")]
    );
}

#[test]
fn a_new_request_supersedes_the_open_one() {
    let (a, approvals, told) = asks();
    let who = agent(1);
    let (old, old_held) = open(&a, &who, "req-1", false);
    assert!(
        !a.supersede(&who, Some("req-1")),
        "the same request is kept"
    );
    let (new, _held) = open(&a, &who, "req-2", false);
    assert_ne!(new, old);
    assert!(!approvals.is_pending(&old));
    assert!(matches!(
        old_held.orders.try_recv(),
        Err(std::sync::mpsc::TryRecvError::Disconnected)
    ));
    assert_eq!(
        told.said(),
        vec![
            format!("raised {old}"),
            format!("withdrawn {old}"),
            format!("raised {new}")
        ]
    );
    // A prompt line with no usable request still supersedes it.
    assert!(a.supersede(&who, None));
    assert_eq!(a.open_count(), 0);
    assert_eq!(
        begin(&a, &decision(&new, true), true).err(),
        Some(NotAnswered::Closed)
    );
}

#[test]
fn the_host_s_resolution_closes_only_its_own_request() {
    let (a, _, told) = asks();
    let who = agent(1);
    let (id, held) = open(&a, &who, "req-1", false);
    assert!(!a.resolved(&who, "req-0"));
    assert!(!a.resolved(&agent(2), "req-1"));
    assert!(a.resolved(&who, "req-1"));
    assert!(matches!(
        held.orders.try_recv(),
        Err(std::sync::mpsc::TryRecvError::Disconnected)
    ));
    assert_eq!(
        told.said(),
        vec![format!("raised {id}"), format!("withdrawn {id}")]
    );
    // The late signed answer: answered elsewhere, nothing sent.
    assert_eq!(
        begin(&a, &decision(&id, true), true).err(),
        Some(NotAnswered::Closed)
    );
    assert_eq!(
        begin(&a, &decision("ap-unknown", true), true).err(),
        Some(NotAnswered::NotOurs)
    );
}

#[test]
fn the_run_ending_the_link_down_and_the_expiry_withdraw_it_once() {
    let (a, approvals, told) = asks();
    let (one, _h1) = open(&a, &agent(1), "r", false);
    let (two, _h2) = open(&a, &agent(2), "r", false);
    let (three, _h3) = open(&a, &agent(3), "r", false);
    assert!(a.close_agent(&agent(1)));
    assert!(!a.close_agent(&agent(1)));
    assert_eq!(a.close_all(), 2);
    assert_eq!(a.open_count(), 0);
    let said = told.said();
    for id in [&one, &two, &three] {
        assert_eq!(
            said.iter()
                .filter(|s| **s == format!("withdrawn {id}"))
                .count(),
            1
        );
    }
    // The expiry sweep: a host card is closed and said withdrawn once; any other card is the sweep's.
    let (four, _h4) = open(&a, &agent(4), "r", false);
    let swept = approvals.expire(u64::MAX);
    let (_, _, route) = swept.iter().find(|(id, _, _)| *id == four).unwrap();
    assert_eq!(route, HOST_ROUTE);
    assert!(a.expired(&four, route));
    assert!(!a.expired("ap-other", "adapter-1"));
    assert_eq!(a.open_count(), 0);
    let said = told.said();
    assert_eq!(
        said.iter()
            .filter(|s| **s == format!("withdrawn {four}"))
            .count(),
        1
    );
}

#[test]
fn the_node_holds_at_most_32_cards_and_one_per_agent() {
    let (a, approvals, _) = asks();
    let mut held = Vec::new();
    for n in 0..MAX_OPEN_HOST_ASKS {
        held.push(open(&a, &agent(u32::try_from(n).unwrap()), "r", false));
    }
    assert_eq!(
        a.open(&agent(99), "r", "Bash", "ls", false, 0, 60_000)
            .err(),
        Some(NoCard::Busy)
    );
    assert_eq!(approvals.pending_count(), MAX_OPEN_HOST_ASKS);
    // While an answer is on its way, a new prompt of the same agent raises no second card.
    let (id, _) = &held[0];
    let _answering = begin(&a, &decision(id, true), true).unwrap();
    assert_eq!(
        a.open(&agent(0), "r2", "Bash", "ls", false, 0, 60_000)
            .err(),
        Some(NoCard::Busy)
    );
}

#[test]
fn which_supervisor_events_end_a_run_s_card() {
    let who = agent(1);
    assert_eq!(
        ends_run(&SupervisorEvent::Started { agent: who.clone() }),
        Some(&who)
    );
    assert_eq!(
        ends_run(&SupervisorEvent::AdapterCrashed { agent: who.clone() }),
        Some(&who)
    );
    // A change of state is the host's own business: its `*_resolved` report closes the card.
    assert_eq!(
        ends_run(&SupervisorEvent::StateChanged {
            agent: who.clone(),
            state: agora_core::AgentState::Working,
            reported: true,
        }),
        None
    );
}

#[test]
fn the_no_card_words_and_the_outcomes_are_counted() {
    let (a, _, _) = asks();
    a.note_no_card(&agent(1), NoCard::Cut);
    a.note_no_card(&agent(2), NoCard::Cut);
    a.note_outcome(&agent(1), Outcome::Stale);
    assert_eq!(a.noted(), vec![("cut", 2), ("stale", 1)]);
    let words: Vec<&str> = [
        NoCard::Bad,
        NoCard::Form,
        NoCard::Cut,
        NoCard::Secret,
        NoCard::NoOne,
        NoCard::Rate,
        NoCard::Busy,
    ]
    .iter()
    .map(|w| w.word())
    .collect();
    assert_eq!(
        words,
        ["bad", "form", "cut", "secret", "no_one", "rate", "busy"]
    );
}

/// Agent-249's outcome table, one case each, through the whole answer: the verified decision, the frame handed to the held
/// connection's thread, the host's one reply (or none) read there, the outcome back to the resolver, the card settled, and what the
/// device hears. The host's side is a scripted stand-in: its reply as bytes, or none (time), or the connection's end.
#[test]
fn each_reply_of_the_host_ends_the_answer_as_the_closed_table_says() {
    use ErrorCode::{AgentAskRefused as Refused, ApprovalAnsweredElsewhere as Elsewhere};
    let reply = |status: &str, reason: Option<&str>| {
        let mut result = json!({"status": status});
        if let Some(reason) = reason {
            result["reason"] = json!(reason);
        }
        format!(
            "{}\n",
            json!({"jsonrpc": "2.0", "id": "@ID@", "result": result})
        )
    };
    type Case = (
        String,
        Option<ErrorKind>,
        Outcome,
        Option<(ErrorCode, &'static str)>,
    );
    let mut cases: Vec<Case> = vec![
        (
            reply("accepted", None),
            Some(ErrorKind::WouldBlock),
            Outcome::Accepted,
            None,
        ),
        (
            reply("stale", None),
            Some(ErrorKind::WouldBlock),
            Outcome::Stale,
            Some((Elsewhere, "")),
        ),
        (
            reply("refused", Some("something new")),
            Some(ErrorKind::WouldBlock),
            Outcome::Refused(None),
            Some((Refused, "host")),
        ),
        (
            String::new(),
            Some(ErrorKind::TimedOut),
            Outcome::Unconfirmed(Unconfirmed::Timeout),
            Some((Refused, "host_unconfirmed")),
        ),
        (
            String::new(),
            None,
            Outcome::Unconfirmed(Unconfirmed::Closed),
            Some((Refused, "host_unconfirmed")),
        ),
        (
            "{not json\n".into(),
            Some(ErrorKind::WouldBlock),
            Outcome::Unconfirmed(Unconfirmed::Bad),
            Some((Refused, "host_unconfirmed")),
        ),
    ];
    for (text, refusal) in [
        ("invalid request id", Refusal::Id),
        ("invalid answer or option", Refusal::Answer),
        ("invalid decision or fields", Refusal::Fields),
        ("unsupported scope", Refusal::Scope),
        ("invalid or unsupported note", Refusal::Note),
        ("review complete input in terminal", Refusal::Truncated),
    ] {
        cases.push((
            reply("refused", Some(text)),
            Some(ErrorKind::WouldBlock),
            Outcome::Refused(Some(refusal)),
            Some((Refused, "host")),
        ));
    }
    for (bytes, then, want, device) in cases {
        let (a, _, told) = asks();
        let (id, held) = open(&a, &agent(1), "req-1", true);
        let answering = begin(&a, &decision(&id, true), true).unwrap();
        // The held connection's thread: the one frame, then the reply under its id (a fresh node's first: 1).
        let host = std::thread::spawn(move || {
            let mut written = Vec::new();
            let reply = bytes.replace("\"@ID@\"", "1");
            let chunks = if reply.is_empty() {
                vec![]
            } else {
                vec![Ok(reply.as_bytes())]
            };
            let mut reader = Script::new(chunks, then);
            let stop = AtomicBool::new(false);
            let end = serve_held(&held, &mut written, &mut reader, &stop);
            (end, written)
        });
        let got = answering.outcome.recv_timeout(REPLY_WAIT * 2).unwrap();
        let (end, written) = host.join().unwrap();
        assert_eq!(got, want, "{want:?}");
        assert_eq!(end, HeldEnd::Answered, "{want:?}");
        let frames = String::from_utf8(written).unwrap();
        assert_eq!(
            frames,
            format!("{}\n", answer_frame(1, "req-1", Choice::Once))
        );
        a.finish(&id, got);
        assert_eq!(got.device_error(), device, "{want:?}");
        let withdrawn = told.said().contains(&format!("withdrawn {id}"));
        assert_eq!(withdrawn, want != Outcome::Accepted, "{want:?}");
        assert_eq!(a.open_count(), 0);
        // A second decision after it, whatever the outcome: answered elsewhere, and no second frame.
        assert_eq!(
            begin(&a, &decision(&id, false), true).err(),
            Some(NotAnswered::Closed)
        );
    }
}

/// Agent-249's S1: each word is logged for a run's first and then at its 2nd, 4th, 8th... (a run sending bad lines cannot flood the
/// log), while the node's count stays exact; a new run (the run's end) logs its first again, and another agent's run is its own.
#[test]
fn the_log_says_a_word_at_a_run_s_powers_of_two_and_the_count_stays_exact() {
    let (a, _, _) = asks();
    let logged: Vec<bool> = (0..9)
        .map(|_| a.note_no_card(&agent(1), NoCard::Bad))
        .collect();
    assert_eq!(
        logged,
        [true, true, false, true, false, false, false, true, false]
    );
    assert!(
        a.note_no_card(&agent(2), NoCard::Bad),
        "another run's first"
    );
    assert!(
        a.note_no_card(&agent(1), NoCard::Cut),
        "another word's first"
    );
    assert!(a.note_outcome(&agent(1), Outcome::Stale));
    assert_eq!(a.noted(), vec![("bad", 10), ("cut", 1), ("stale", 1)]);
    a.close_agent(&agent(1));
    assert!(a.note_no_card(&agent(1), NoCard::Bad), "a new run's first");
    assert!(a.note_no_card(&agent(1), NoCard::Bad));
    assert!(!a.note_no_card(&agent(1), NoCard::Bad));
    // Agent 2's run goes on: its second.
    assert!(a.note_no_card(&agent(2), NoCard::Bad));
    assert_eq!(a.noted()[0], ("bad", 14));
}
