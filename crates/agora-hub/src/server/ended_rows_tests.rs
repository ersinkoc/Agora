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
        audit: Some(id),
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
        audit_missing: None,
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
