//! The rows of commands whose window has left, with the store held by another writer (`crate::ended_rows`).
#![allow(clippy::unwrap_used, clippy::expect_used)]
use super::*;
use crate::store::SqliteStore;
use std::time::Instant;

fn hub() -> Arc<Hub> {
    Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap())
}

fn sent(hub: &Hub, who: &str) -> i64 {
    let target = crate::audit::Target::of_node("machine");
    crate::audit::Audit::new(hub.store())
        .record_target("abc123", 10, who, "AgentStop", "sent", &target)
        .unwrap()
}

fn outcome(hub: &Hub, id: i64) -> Option<String> {
    crate::audit::Audit::new(hub.store()).outcome(id)
}

/// A command that is on its way with the row `id`; the sender answers it.
fn on_its_way(id: i64) -> (tokio::sync::oneshot::Sender<v1::CommandResponse>, Inflight) {
    let (send, reply) = tokio::sync::oneshot::channel();
    let item = Inflight {
        client_request_id: String::new(),
        node: "machine".into(),
        relay: None,
        audit: Record::Sent(id),
        fresh_command: true,
        approval_decision: None,
        reply,
        answered: None,
        deadline: tokio::time::Instant::now() + Duration::from_secs(20),
        confined: None,
        dispatch_ref: None,
        starter: None,
        clone_session: None,
        quota_word: None,
        github_prepare: None,
        rollup: None,
        grant_check: None,
        image_read: false,
    };
    (send, item)
}

fn answered(id: i64) -> Inflight {
    let (send, item) = on_its_way(id);
    let ok = v1::CommandResponse {
        result: Some(command_response::Result::Ok(v1::CommandOk::default())),
        ..Default::default()
    };
    assert!(send.send(ok).is_ok());
    item
}

/// Holds the store's connection until the returned sender is used or dropped, at most `at_most`.
fn hold(
    hub: &Arc<Hub>,
    at_most: Duration,
) -> (std::sync::mpsc::Sender<()>, std::thread::JoinHandle<()>) {
    let (release, wait) = std::sync::mpsc::channel::<()>();
    let (held, is_held) = std::sync::mpsc::channel();
    let hub = Arc::clone(hub);
    let holder = std::thread::spawn(move || {
        let guard = hub.store().lock().unwrap();
        held.send(()).unwrap();
        let _ = wait.recv_timeout(at_most);
        drop(guard);
    });
    is_held.recv().unwrap();
    (release, holder)
}

/// One runtime worker: a window that left must not stop the heartbeat of another one while the store is held.
#[tokio::test(flavor = "current_thread")]
async fn a_window_that_left_leaves_another_heartbeat_live_while_the_store_is_held() {
    let hub = hub();
    let id = sent(&hub, "eda");
    let (client, server) = tokio::io::duplex(64 * 1024);
    let serving = tokio::spawn({
        let hub = Arc::clone(&hub);
        async move {
            let (conn, _) = agora_protocol::ws::accept_with_token(server).await.unwrap();
            let subscribe = frame(
                STREAM_EVENTS,
                kinds::SUBSCRIBE,
                v1::Subscribe::default().encode_to_vec(),
            );
            serve_client(conn, &hub, subscribe).await
        }
    });
    let mut window = agora_protocol::ws::connect(client, "ws://localhost/")
        .await
        .unwrap();
    ping(&mut window).await;

    let (release, holder) = hold(&hub, Duration::from_millis(500));
    let leaving = tokio::spawn({
        let hub = Arc::clone(&hub);
        async move { finish_unanswered(&hub, vec![answered(id)]).await }
    });
    // The clean-up runs first, then the heartbeat, on the same worker.
    let asked = Instant::now();
    tokio::task::yield_now().await;
    ping(&mut window).await;
    let took = asked.elapsed();
    println!("another window's heartbeat: {took:?}");
    assert!(
        took < Duration::from_millis(250),
        "the heartbeat waited for the store: {took:?}"
    );
    drop(release);
    holder.join().unwrap();
    leaving.await.unwrap();
    assert_eq!(outcome(&hub, id).as_deref(), Some("ok"));
    serving.abort();
}

async fn ping(window: &mut Conn<tokio::io::DuplexStream>) {
    window
        .send(&frame(STREAM_CONTROL, kinds::PING, vec![7]))
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let f = window.recv().await.unwrap().unwrap();
            if (f.stream_id, f.kind) == (STREAM_CONTROL, kinds::PONG) {
                break;
            }
        }
    })
    .await
    .expect("the window's heartbeat");
}

/// The task that cleans up is dropped while the store is held: every ending it had reached still gets its row.
#[tokio::test(flavor = "current_thread")]
async fn a_dropped_clean_up_still_writes_every_ending_it_knew() {
    let hub = hub();
    let ids: Vec<i64> = ["a", "b", "c"].iter().map(|w| sent(&hub, w)).collect();
    let (release, holder) = hold(&hub, Duration::from_secs(20));
    let leaving = tokio::spawn({
        let (hub, ids) = (Arc::clone(&hub), ids.clone());
        async move { finish_unanswered(&hub, ids.into_iter().map(answered).collect()).await }
    });
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!leaving.is_finished(), "it says it is done before the rows");
    leaving.abort();
    assert!(leaving.await.unwrap_err().is_cancelled());
    drop(release);
    holder.join().unwrap();
    hub.ended_rows().settled().await;
    for id in ids {
        assert_eq!(outcome(&hub, id).as_deref(), Some("ok"));
    }
    assert_eq!(hub.audit_rows_lost(), 0);
}

/// A stop writes the endings still queued once the store is free in time; past its limit it counts them.
#[tokio::test(flavor = "current_thread")]
async fn a_stop_writes_the_queued_endings_or_counts_them() {
    for free_in_time in [true, false] {
        let hub = hub();
        let ids: Vec<i64> = ["a", "b", "c"].iter().map(|w| sent(&hub, w)).collect();
        let (release, holder) = hold(&hub, Duration::from_secs(20));
        let leaving = tokio::spawn({
            let (hub, ids) = (Arc::clone(&hub), ids.clone());
            async move { finish_unanswered(&hub, ids.into_iter().map(answered).collect()).await }
        });
        tokio::time::sleep(Duration::from_millis(100)).await;
        leaving.abort();
        let within = if free_in_time { 10_000 } else { 200 };
        let stop = tokio::spawn(flush_audit_rollups_at_stop(
            Arc::clone(&hub),
            Duration::from_millis(within),
        ));
        tokio::time::sleep(Duration::from_millis(50)).await;
        if free_in_time {
            drop(release);
            assert!(stop.await.unwrap().is_some());
            for id in ids {
                assert_eq!(outcome(&hub, id).as_deref(), Some("ok"));
            }
            assert_eq!(hub.audit_rows_lost(), 0);
        } else {
            assert_eq!(stop.await.unwrap(), None);
            // The first is in the writer's hand and is still written when the store comes back; the two behind it are counted.
            assert_eq!(hub.audit_rows_lost(), 2);
            drop(release);
            hub.ended_rows().settled().await;
            let written: Vec<_> = ids.iter().map(|id| outcome(&hub, *id).unwrap()).collect();
            assert_eq!(written, ["ok", "sent", "sent"]);
        }
        holder.join().unwrap();
    }
}

/// A row whose write panics is counted; the ones behind it are written.
#[tokio::test(flavor = "current_thread")]
async fn a_panic_in_one_row_does_not_stop_the_next() {
    let hub = hub();
    let id = sent(&hub, "eda");
    hub.ended_rows().push(crate::ended_rows::Row::Panics);
    finish_unanswered(&hub, vec![answered(id)]).await;
    assert_eq!(outcome(&hub, id).as_deref(), Some("ok"));
    assert_eq!(hub.audit_rows_lost(), 1);
}

/// What a window and a machine say to each other through one hub, on one runtime worker.
struct Stand {
    hub: Arc<Hub>,
    _machine: crate::router::Registration,
    routed: tokio::sync::mpsc::UnboundedReceiver<crate::router::ToNode>,
    windows: Vec<tokio::task::JoinHandle<Result<(), ServeError>>>,
}

type Window = Conn<tokio::io::DuplexStream>;
type Reply = tokio::sync::oneshot::Sender<v1::CommandResponse>;

impl Stand {
    fn new(hub: Arc<Hub>) -> Self {
        let support = Support {
            generations: vec![1],
            capabilities: vec![],
            required: vec![],
        };
        let mut session = crate::session::NodeSession::new(hub.store(), "machine", &support);
        let hello = v1::Hello {
            role: v1::Role::Node as i32,
            protocol_generations: vec![1],
            ..Default::default()
        };
        session.hello(&hello, 0).unwrap();
        session.resume(&v1::Resume::default()).unwrap();
        let online = v1::Event {
            producer_id: "machine".into(),
            seq: 1,
            at_ms: 1,
            body: Some(v1::event::Body::NodeOnline(v1::NodeOnline {
                node_id: "machine".into(),
                ..Default::default()
            })),
        };
        hub.ingest(&mut session, &online.encode_to_vec()).unwrap();
        drop(session);
        let (machine, routed) = hub.router().register("machine");
        Self {
            hub,
            _machine: machine,
            routed,
            windows: Vec::new(),
        }
    }

    async fn window(&mut self) -> Window {
        let (client, server) = tokio::io::duplex(64 * 1024);
        let hub = Arc::clone(&self.hub);
        self.windows.push(tokio::spawn(async move {
            let (conn, _) = agora_protocol::ws::accept_with_token(server).await.unwrap();
            let subscribe = frame(
                STREAM_EVENTS,
                kinds::SUBSCRIBE,
                v1::Subscribe::default().encode_to_vec(),
            );
            serve_client(conn, &hub, subscribe).await
        }));
        let mut window = agora_protocol::ws::connect(client, "ws://localhost/")
            .await
            .unwrap();
        ping(&mut window).await;
        window
    }

    /// The next command that reaches the machine; the sender answers it.
    async fn reached(&mut self) -> Reply {
        let next = tokio::time::timeout(Duration::from_secs(10), self.routed.recv());
        match next.await.expect("the command reaches the machine") {
            Some(crate::router::ToNode::Command { reply, .. }) => reply,
            _ => panic!("something else than a command"),
        }
    }

    fn rows(&self) -> Vec<crate::audit::Entry> {
        let mut rows = crate::audit::Audit::new(self.hub.store())
            .list(0, None, 100)
            .unwrap();
        rows.retain(|row| row.action == "TerminalInput");
        rows.sort_by_key(|row| row.id);
        rows
    }
}

impl Drop for Stand {
    fn drop(&mut self) {
        self.windows.iter().for_each(|w| w.abort());
    }
}

/// Keys typed into a terminal the hub knows no agent of, so they do not roll up and get a row of their own.
async fn type_into(window: &mut Window, request_id: &str) {
    type_at(window, "machine", request_id).await;
}

async fn type_at(window: &mut Window, node: &str, request_id: &str) {
    let ask = v1::CommandRequest {
        request_id: request_id.into(),
        target_node: node.into(),
        command: Some(command_request::Command::TerminalInput(v1::TerminalInput {
            terminal_id: "t".into(),
            data: vec![b'x'],
        })),
        ..Default::default()
    };
    window
        .send(&frame(STREAM_COMMANDS, 0, ask.encode_to_vec()))
        .await
        .unwrap();
}

fn done() -> v1::CommandResponse {
    v1::CommandResponse {
        result: Some(command_response::Result::Ok(v1::CommandOk::default())),
        ..Default::default()
    }
}

fn refused(code: &str) -> v1::CommandResponse {
    v1::CommandResponse {
        result: Some(command_response::Result::Err(v1::ErrorInfo {
            code: code.into(),
            ..Default::default()
        })),
        ..Default::default()
    }
}

async fn answer(window: &mut Window) -> v1::CommandResponse {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let f = window.recv().await.unwrap().unwrap();
            if (f.stream_id, f.kind) == (STREAM_COMMANDS, 1) {
                return v1::CommandResponse::decode(f.payload.as_slice()).unwrap();
            }
        }
    })
    .await
    .expect("the answer")
}

/// How long the hold lasts when nobody lets go: a worker that waits for the store waits this long.
const HELD: Duration = Duration::from_secs(3);

async fn heartbeat_goes_on(other: &mut Window) {
    let asked = Instant::now();
    ping(other).await;
    let took = asked.elapsed();
    assert!(took < HELD / 2, "another window waited: {took:?}");
}

/// The store is taken when the machine's answer comes: another window goes on, and the answer comes after its row.
#[tokio::test(flavor = "current_thread")]
async fn an_answer_waits_for_its_row_and_no_other_window_does() {
    let mut stand = Stand::new(hub());
    let (mut window, mut other) = (stand.window().await, stand.window().await);
    type_into(&mut window, "k").await;
    let reply = stand.reached().await;
    ping(&mut window).await;
    let (release, holder) = hold(&stand.hub, HELD);
    reply.send(done()).unwrap();
    heartbeat_goes_on(&mut other).await;
    heartbeat_goes_on(&mut other).await;
    let early = tokio::time::timeout(Duration::from_millis(50), answer(&mut window)).await;
    assert!(early.is_err(), "the answer came before its row");
    drop(release);
    assert_eq!(answer(&mut window).await.request_id, "k");
    let rows = stand.rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].outcome, "ok");
    holder.join().unwrap();
}

/// The store is taken when the command is sent: it still reaches the machine, and its one row says when it was sent and how it ended.
#[tokio::test(flavor = "current_thread")]
async fn a_command_goes_out_while_its_first_row_waits() {
    let mut stand = Stand::new(hub());
    let (mut window, mut other) = (stand.window().await, stand.window().await);
    let (release, holder) = hold(&stand.hub, HELD);
    let asked = Instant::now();
    type_into(&mut window, "k").await;
    let reply = stand.reached().await;
    reply.send(refused("terminal.not_found")).unwrap();
    heartbeat_goes_on(&mut other).await;
    assert!(asked.elapsed() < HELD / 2, "the command waited");
    drop(release);
    assert_eq!(answer(&mut window).await.request_id, "k");
    let rows = stand.rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].outcome, "terminal.not_found");
    assert_eq!(
        (stand.hub.audit_rows_lost(), stand.hub.audit_rows_delayed()),
        (0, 0)
    );
    holder.join().unwrap();
}

/// A command the hub answers itself (the machine is not there), with the store taken: another window goes on, and the answer comes after
/// its one row.
#[tokio::test(flavor = "current_thread")]
async fn the_hubs_own_answer_waits_for_its_row_and_no_other_window_does() {
    let mut stand = Stand::new(hub());
    let (mut window, mut other) = (stand.window().await, stand.window().await);
    let (release, holder) = hold(&stand.hub, HELD);
    type_at(&mut window, "nobody", "k").await;
    heartbeat_goes_on(&mut other).await;
    heartbeat_goes_on(&mut other).await;
    let early = tokio::time::timeout(Duration::from_millis(50), answer(&mut window)).await;
    assert!(early.is_err(), "the answer came before its row");
    drop(release);
    let got = answer(&mut window).await;
    let Some(command_response::Result::Err(refused)) = got.result else {
        panic!("a machine that is not there took the command");
    };
    let rows = stand.rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (&*rows[0].node, &rows[0].outcome),
        ("nobody", &refused.code)
    );
    assert_eq!(stand.hub.audit_rows_lost(), 0);
    holder.join().unwrap();
}

struct File(std::path::PathBuf);

impl File {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("agora-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn store(&self) -> SqliteStore {
        SqliteStore::open(&self.0.join("hub.db")).unwrap()
    }

    /// Another process's write lock.
    fn taken(&self) -> rusqlite::Connection {
        let conn = rusqlite::Connection::open(self.0.join("hub.db")).unwrap();
        conn.execute_batch("BEGIN IMMEDIATE").unwrap();
        conn
    }
}

impl Drop for File {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The same with the lock of another process on the store's file.
#[tokio::test(flavor = "current_thread")]
async fn another_process_that_writes_holds_up_no_other_window() {
    let file = File::new("ended-rows-other-process");
    let mut stand = Stand::new(Arc::new(Hub::open(file.store()).unwrap()));
    let (mut window, mut other) = (stand.window().await, stand.window().await);
    type_into(&mut window, "k").await;
    let reply = stand.reached().await;
    ping(&mut window).await;
    let writer = file.taken();
    reply.send(done()).unwrap();
    heartbeat_goes_on(&mut other).await;
    heartbeat_goes_on(&mut other).await;
    writer.execute_batch("COMMIT").unwrap();
    assert_eq!(answer(&mut window).await.request_id, "k");
    let rows = stand.rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].outcome, "ok");
}

/// "Busy" to a read before the write's own lock is no loss either: the row is handed over and written once the other process lets go.
#[tokio::test(flavor = "current_thread")]
async fn a_busy_answer_before_the_write_lock_loses_no_row() {
    let file = File::new("ended-rows-busy-read");
    let hub = Arc::new(Hub::open(file.store()).unwrap());
    let id = sent(&hub, "eda");
    // Without the write-ahead log another process's lock stops a read too.
    let mode: String = hub
        .store()
        .lock()
        .unwrap()
        .query_row("PRAGMA journal_mode = DELETE", [], |r| r.get(0))
        .unwrap();
    assert_eq!(mode, "delete");
    let writer = rusqlite::Connection::open(file.0.join("hub.db")).unwrap();
    writer.execute_batch("BEGIN EXCLUSIVE").unwrap();
    let audit = crate::audit::Audit::at_once(hub.store());
    assert!(audit.finish_response(id, &done(), true, None, 30).is_err());
    assert!(!audit.missed(), "the read is what was refused");
    assert!(hub
        .ended_rows()
        .answered(Record::Sent(id), &done(), true, None, 30));
    writer.execute_batch("COMMIT").unwrap();
    hub.ended_rows().settled().await;
    assert_eq!(outcome(&hub, id).as_deref(), Some("ok"));
    assert_eq!(hub.audit_rows_lost(), 0);
}

/// A write that waits for nobody leaves the connection as it was: the next ordinary one waits for the other process again.
#[test]
fn a_refused_direct_write_leaves_the_stores_wait_as_it_was() {
    let file = File::new("ended-rows-busy");
    let store = file.store();
    let waits = || -> u32 {
        let conn = store.lock().unwrap();
        conn.query_row("PRAGMA busy_timeout", [], |r| r.get(0))
            .unwrap()
    };
    let before = waits();
    assert!(before > 0);
    let target = crate::audit::Target::of_node("machine");
    let writer = file.taken();
    let audit = crate::audit::Audit::at_once(&store);
    let asked = Instant::now();
    assert!(audit
        .record(1, "eda", "AgentStop", "machine", "sent")
        .is_err());
    assert!(audit.missed());
    assert!(asked.elapsed() < Duration::from_millis(before.into()) / 2);
    assert_eq!(waits(), before);
    std::thread::scope(|s| {
        s.spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            writer.execute_batch("COMMIT").unwrap();
        });
        crate::audit::Audit::new(&store)
            .record_target("abc123", 10, "eda", "AgentStop", "sent", &target)
            .unwrap();
    });
}

/// The window leaves while its answer waits for the row: the row is written once.
#[tokio::test(flavor = "current_thread")]
async fn a_window_that_leaves_while_its_answer_waits_loses_no_row() {
    let mut stand = Stand::new(hub());
    let mut window = stand.window().await;
    type_into(&mut window, "a").await;
    let first = stand.reached().await;
    type_into(&mut window, "b").await;
    let second = stand.reached().await;
    ping(&mut window).await;
    let (release, holder) = hold(&stand.hub, HELD);
    first.send(done()).unwrap();
    second.send(refused("terminal.not_found")).unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    drop(window);
    tokio::time::sleep(Duration::from_millis(50)).await;
    drop(release);
    holder.join().unwrap();
    let serving = stand.windows.pop().unwrap();
    let _ = tokio::time::timeout(Duration::from_secs(10), serving)
        .await
        .unwrap();
    let ends: Vec<_> = stand.rows().into_iter().map(|r| r.outcome).collect();
    assert_eq!(ends, ["ok", "terminal.not_found"]);
}

/// Two commands sent and answered in the other order while the store is held: each end goes to its own row.
#[tokio::test(flavor = "current_thread")]
async fn each_end_goes_to_its_own_row() {
    let mut stand = Stand::new(hub());
    let mut window = stand.window().await;
    let (release, holder) = hold(&stand.hub, HELD);
    type_into(&mut window, "a").await;
    let first = stand.reached().await;
    type_into(&mut window, "b").await;
    let second = stand.reached().await;
    second.send(refused("terminal.not_found")).unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    first.send(done()).unwrap();
    drop(release);
    let mut ids = [
        answer(&mut window).await.request_id,
        answer(&mut window).await.request_id,
    ];
    ids.sort();
    assert_eq!(ids, ["a", "b"]);
    let ends: Vec<_> = stand.rows().into_iter().map(|r| r.outcome).collect();
    assert_eq!(ends, ["ok", "terminal.not_found"]);
    holder.join().unwrap();
}

/// Two answered commands whose time runs out while the first one's row waits: both answers are the machine's, none is `node.timeout`.
#[tokio::test(flavor = "current_thread")]
async fn a_wait_for_the_row_never_turns_an_answer_into_a_timeout() {
    let hub = hub();
    let ids = [sent(&hub, "a"), sent(&hub, "b")];
    let (client, server) = tokio::io::duplex(64 * 1024);
    let serving = tokio::spawn(agora_protocol::ws::accept_with_token(server));
    let mut window = agora_protocol::ws::connect(client, "ws://localhost/")
        .await
        .unwrap();
    let (mut conn, _) = serving.await.unwrap().unwrap();
    let mut inflight: Vec<Inflight> = ids.into_iter().map(answered).collect();
    // The second one's answer comes while the first one waits.
    let (late, reply) = tokio::sync::oneshot::channel();
    inflight[1].reply = reply;
    for item in &mut inflight {
        item.deadline = tokio::time::Instant::now() + Duration::from_millis(40);
    }
    let (release, holder) = hold(&hub, HELD);
    let sending = async {
        while !inflight.is_empty() {
            answer_ready(&mut conn, &mut inflight, &hub, None, &|| None)
                .await
                .unwrap();
        }
    };
    let letting_go = async {
        late.send(done()).unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        drop(release);
    };
    tokio::join!(biased; sending, letting_go);
    for id in ids {
        let got = answer(&mut window).await;
        assert!(matches!(got.result, Some(command_response::Result::Ok(_))));
        assert_eq!(outcome(&hub, id).as_deref(), Some("ok"));
    }
    holder.join().unwrap();
}

/// With nothing in the way both rows are written on the spot, and nothing is handed over.
#[test]
fn nothing_competes_nothing_is_handed_over() {
    // No runtime here: a row handed over would have no worker to go to.
    let hub = hub();
    let target = crate::audit::Target::of_node("machine");
    let row = hub.ended_rows().sent(
        |audit| audit.record_target("abc123", 10, "eda", "AgentStop", "sent", &target),
        || panic!("the first row was handed over"),
        || panic!("the first row was handed over"),
    );
    let Record::Sent(id) = row else {
        panic!("the first row was handed over");
    };
    assert!(!hub.ended_rows().answered(row, &done(), true, None, 30));
    assert_eq!(outcome(&hub, id).as_deref(), Some("ok"));
}

/// A held store and 100 answers that come meanwhile: another window's heartbeat, then the window's own round trips with nothing in the way.
#[tokio::test(flavor = "current_thread")]
#[ignore = "measurement"]
async fn heartbeats_while_answers_wait_for_a_held_store() {
    fn say(what: &str, mut took: Vec<u128>) {
        took.sort_unstable();
        let at = |part: usize| took[(took.len() * part / 100).min(took.len() - 1)];
        let (p50, p95, max) = (at(50), at(95), at(100));
        println!(
            "{what} n={} p50={p50} us p95={p95} us max={max} us",
            took.len()
        );
    }
    for (name, busy, period) in [("20 of 25 ms", 20, 25), ("500 ms once", 500, 0)] {
        let mut stand = Stand::new(hub());
        let (mut window, mut other) = (stand.window().await, stand.window().await);
        let mut replies = Vec::new();
        for i in 0..100 {
            type_into(&mut window, &i.to_string()).await;
            replies.push(stand.reached().await);
        }
        ping(&mut window).await;
        let (held, is_held) = std::sync::mpsc::channel();
        let holder = std::thread::spawn({
            let hub = Arc::clone(&stand.hub);
            move || {
                let until = Instant::now() + Duration::from_secs(1);
                while Instant::now() < until {
                    let guard = hub.store().lock().unwrap();
                    let _ = held.send(());
                    std::thread::sleep(Duration::from_millis(busy));
                    drop(guard);
                    if period == 0 {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(period - busy));
                }
            }
        });
        is_held.recv().unwrap();
        for reply in replies {
            reply.send(done()).unwrap();
        }
        let mut took = Vec::new();
        for _ in 0..50 {
            let asked = Instant::now();
            ping(&mut other).await;
            took.push(asked.elapsed().as_micros());
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        say(&format!("{name}: heartbeat"), took);
        for _ in 0..100 {
            answer(&mut window).await;
        }
        holder.join().unwrap();
    }
    // A new window for every 100: one may not send more without a pause.
    let mut took = Vec::new();
    for _ in 0..20 {
        let mut stand = Stand::new(hub());
        let mut window = stand.window().await;
        for i in 0..100 {
            let asked = Instant::now();
            type_into(&mut window, &i.to_string()).await;
            stand.reached().await.send(done()).unwrap();
            answer(&mut window).await;
            took.push(asked.elapsed().as_micros());
        }
    }
    say("free store: round trip", took);
}

/// A row written from a thread outside the runtime while the store is in use: there is no job to hand it to, so that thread waits.
#[test]
fn a_row_from_a_thread_outside_the_runtime_is_written_before_it_goes_on() {
    let hub = hub();
    let who = crate::users::Access {
        role: crate::users::Role::Owner,
        user: "owner".into(),
        projects: None,
        session: "fixture".into(),
        session_key: None,
    };
    let (_release, holder) = hold(&hub, Duration::from_millis(100));
    let target = crate::audit::Target::default();
    super::settings::audit_target_immediate(&hub, &who, "TerminalInput", "ok", &target);
    let rows = crate::audit::Audit::new(hub.store()).list(0, None, 100);
    let rows = rows.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].outcome, "ok");
    assert_eq!(hub.audit_rows_lost(), 0);
    holder.join().unwrap();
}

/// Access given over HTTP (a sign-in, a device paired) does not go through a window's answers, so nothing there would wait for the queue:
/// its row is in the log when the call returns, also with the store in use.
#[tokio::test(flavor = "current_thread")]
async fn a_row_of_access_given_is_written_before_its_caller_goes_on() {
    let hub = hub();
    let (_release, holder) = hold(&hub, Duration::from_millis(100));
    let asked = Arc::clone(&hub);
    let rows = tokio::task::spawn_blocking(move || {
        let ok = crate::hub::AuditDisposition::Retry("ok");
        let target = crate::audit::Target::default();
        asked.record_access_audit("s", 1, "owner", "sign_in", ok, &target);
        crate::audit::Audit::new(asked.store()).list(0, None, 100)
    });
    let rows = rows.await.unwrap().unwrap();
    assert_eq!((rows.len(), &*rows[0].outcome), (1, "ok"));
    assert_eq!(hub.audit_rows_lost(), 0);
    holder.join().unwrap();
}
